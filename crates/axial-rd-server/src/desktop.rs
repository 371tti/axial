use crate::gesture::{Camera, Gesture, Window};
use anyhow::{Context, Result, bail, ensure};
use axial_desktop::{CameraCommand, Input, Seat};
pub use axial_desktop::{View, list};
use axial_rd::protocol::{Control, Open, Reply, Selection};
use rand_core::{OsRng, RngCore};
use tokio::sync::{Semaphore, SemaphorePermit};

pub struct Controller {
    seat: Seat,
    extent: [u32; 2],
    grid: Option<[u32; 2]>,
    gesture: Option<Gesture>,
}

// The stream owns the reservation, including when it has no input seat.
pub fn reserve_greeter<'a>(
    greeter: Option<&'a Semaphore>,
    target: &Selection,
) -> Result<Option<SemaphorePermit<'a>>> {
    let Some(greeter) = greeter else {
        return Ok(None);
    };
    ensure!(
        matches!(target, Selection::Share(_)),
        "select an existing viewport to access the login screen"
    );
    greeter
        .try_acquire()
        .map(Some)
        .context("login screen already in use")
}

pub async fn open(request: Open) -> Result<(View, Option<Controller>)> {
    let owner = format!("remote-{:016x}", OsRng.next_u64());
    let name = owner.clone();
    let view = tokio::task::spawn_blocking(move || match request.target {
        Selection::Create { width, height } => {
            axial_rd::validate_extent([width, height])?;
            View::create(&name, [width, height], axial_desktop::Creator::Remote)
        }
        Selection::Share(name) => View::open(&name),
    })
    .await??;
    ensure!(
        view.extent.iter().all(|n| n % 2 == 0),
        "NV12 requires even viewport dimensions"
    );
    let seat = if request.view_only {
        None
    } else {
        Some(Controller {
            seat: Seat::claim(&owner, &view).await?,
            extent: view.extent,
            grid: None,
            gesture: None,
        })
    };
    Ok((view, seat))
}

impl Controller {
    pub async fn apply(&mut self, event: Control) -> Result<Option<Reply>> {
        let seat = &mut self.seat;
        let input = match event {
            Control::Text(text) => {
                return match seat.text(&text).await {
                    Err(e) if e.is::<axial_desktop::Rejected>() => {
                        Ok(Some(Reply::TextRejected(e.to_string())))
                    }
                    result => result.map(|_| None),
                };
            }
            Control::BeginViewport { at } | Control::BeginWindow { at } => {
                ensure!(self.gesture.is_none(), "gesture already active");
                ensure!(
                    (0..2).all(|i| (0. ..f64::from(self.extent[i])).contains(&at[i])),
                    "touch outside viewport"
                );
                let scale = seat.info().await?.scale;
                self.gesture = Some(if matches!(event, Control::BeginWindow { .. }) {
                    let scene = seat.windows().await?;
                    self.grid = Some(scene.grid);
                    Window::pick(scene, at, scale).map_or(Gesture::Ignored, Gesture::Window)
                } else {
                    let grid = match self.grid {
                        Some(grid) => grid,
                        None => *self.grid.insert(seat.windows().await?.grid),
                    };
                    Gesture::Viewport(Camera::new(at, self.extent, grid, scale))
                });
                return Ok(None);
            }
            Control::Transform { delta, .. } | Control::ResizeWindow { delta } => {
                ensure!(
                    delta.iter().all(|v| v.abs() <= f64::from(i32::MAX)),
                    "invalid gesture displacement"
                );
                if let Control::Transform { factor, .. } = event {
                    ensure!(factor.is_finite() && factor > 0., "invalid zoom factor");
                }
                let gesture = self.gesture.as_mut().context("no active gesture")?;
                let command = match (gesture, event) {
                    (Gesture::Ignored, _) => None,
                    (Gesture::Viewport(camera), Control::Transform { factor, .. }) => {
                        camera.transform(seat, delta, factor).await?;
                        None
                    }
                    (Gesture::Window(window), Control::Transform { factor: 1., .. }) => {
                        window.place(delta)?
                    }
                    (Gesture::Window(window), Control::ResizeWindow { .. }) => window.resize(delta),
                    _ => bail!("invalid gesture update"),
                };
                if let Some(cmd) = command
                    && let Err(e) = seat.wmc(&cmd).await
                {
                    if !e.is::<axial_desktop::Rejected>() {
                        return Err(e);
                    }
                    self.gesture = Some(Gesture::Ignored);
                    return Ok(Some(Reply::GestureRejected(e.to_string())));
                }
                return Ok(None);
            }
            Control::EndGesture => {
                self.gesture.take().context("no active gesture")?;
                return Ok(None);
            }
            Control::Home => {
                seat.set_camera(CameraCommand::View([0, 0])).await?;
                seat.set_camera(CameraCommand::Zoom(1.)).await?;
                return Ok(None);
            }
            Control::Motion { dx, dy } => Input::Motion(dx, dy),
            Control::Button { code, pressed } => Input::Button(code, pressed),
            Control::Key { code, pressed } => Input::Key(code.into(), pressed),
            Control::Wheel { x, y } => Input::Scroll(x, y),
            _ => bail!("invalid input"),
        };
        seat.input(input).await?;
        Ok(None)
    }
}

#[test]
fn login_screen_reservation_covers_all_outputs_until_disconnect() -> Result<()> {
    let greeter = Semaphore::new(1);
    let first = Selection::Share("DP-1".into());
    let second = Selection::Share("DP-2".into());
    let create = Selection::Create {
        width: 1280,
        height: 720,
    };
    assert!(reserve_greeter(Some(&greeter), &create).is_err());
    let viewer = reserve_greeter(Some(&greeter), &first)?;
    assert!(reserve_greeter(Some(&greeter), &second).is_err());
    drop(viewer);
    let _next = reserve_greeter(Some(&greeter), &second)?;
    Ok(())
}
