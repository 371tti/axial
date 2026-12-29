use anyhow::{Result, bail, ensure};
use axial_desktop::{CameraCommand, Input, Seat};
pub use axial_desktop::{View, list};
use axial_rd::protocol::{Control, Open, Selection};
use rand_core::{OsRng, RngCore};

pub struct Controller {
    seat: Seat,
    grid: Option<[u32; 2]>,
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
