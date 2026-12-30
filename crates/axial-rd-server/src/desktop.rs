use anyhow::{Context, Result, bail, ensure};
use axial_desktop::{CameraCommand, Input, Seat};
pub use axial_desktop::{View, list};
use axial_rd::protocol::{Control, Open, Selection};
use rand_core::{OsRng, RngCore};
use tokio::sync::{Semaphore, SemaphorePermit};

pub struct Controller {
    seat: Seat,
    grid: Option<[u32; 2]>,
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
            grid: None,
        })
    };
    Ok((view, seat))
}

impl Controller {
    pub async fn apply(&mut self, event: Control) -> Result<()> {
        let seat = &mut self.seat;
        let input = match event {
            Control::Text(text) => return seat.text(&text).await,
            Control::Pan { columns, rows } => {
                // Pan in whole grid cells: the WM snaps each individual displacement.
                // The local windows query includes metadata, so read it only on first use.
                let [width, height] = match self.grid {
                    Some(grid) => grid,
                    None => *self.grid.insert(seat.windows().await?.grid),
                };
                return seat
                    .set_camera(CameraCommand::Pan([
                        i64::from(columns) * i64::from(width),
                        i64::from(rows) * i64::from(height),
                    ]))
                    .await;
            }
            Control::Zoom { factor } => {
                ensure!(factor.is_finite() && factor > 0., "invalid zoom factor");
                let scale = (seat.info().await?.scale * factor).clamp(0.05, 20.);
                return seat.set_camera(CameraCommand::Zoom(scale)).await;
            }
            Control::Home => {
                seat.set_camera(CameraCommand::View([0, 0])).await?;
                return seat.set_camera(CameraCommand::Zoom(1.)).await;
            }
            Control::Motion { dx, dy } => Input::Motion(dx, dy),
            Control::Button { code, pressed } => Input::Button(code, pressed),
            Control::Key { code, pressed } => Input::Key(code.into(), pressed),
            Control::Wheel { x, y } => Input::Scroll(x, y),
            _ => bail!("invalid input"),
        };
        seat.input(input).await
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
