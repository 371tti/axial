use anyhow::{Result, bail, ensure};
use axial_desktop::{Input, Seat, owner};
pub use axial_desktop::{View, list};
use axial_rd_protocol::{Control, Open, Selection};

pub async fn open(request: Open) -> Result<(View, Option<Seat>)> {
    let owner = owner("remote");
    let (name, create) = match request.target {
        Selection::Create { width, height } => {
            axial_rd_video::validate_extent([width, height])?;
            (owner.clone(), Some([width, height]))
        }
        Selection::Share(name) => (name, None),
    };
    let view = tokio::task::spawn_blocking(move || View::open(name, create)).await??;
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
