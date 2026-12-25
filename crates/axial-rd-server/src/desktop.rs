use anyhow::{Result, bail, ensure};
use axial_desktop::{Input, Seat};
pub use axial_desktop::{View, list};
use axial_rd_protocol::{Control, Open, Selection};
use rand_core::{OsRng, RngCore};

pub async fn open(request: Open) -> Result<(View, Option<Seat>)> {
    let owner = format!("remote-{:016x}", OsRng.next_u64());
    let name = owner.clone();
    let view = tokio::task::spawn_blocking(move || match request.target {
        Selection::Create { width, height } => {
            axial_rd_video::validate_extent([width, height])?;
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
        Some(Seat::claim(&owner, &view).await?)
    };
    Ok((view, seat))
}

pub fn input(event: Control) -> Result<Input> {
    Ok(match event {
        Control::Motion { dx, dy } => Input::Motion(dx, dy),
        Control::Button { code, pressed } => Input::Button(code, pressed),
        Control::Key { code, pressed } => Input::Key(code.into(), pressed),
        Control::Wheel { x, y } => Input::Scroll(x, y),
        _ => bail!("invalid input"),
    })
}
