use axial_management::{Length, Rect, State, Window};

pub(super) fn dimensions(args: &str) -> Result<[Option<Length>; 2], String> {
    let mut args = args.split_whitespace();
    let width = Length::parse(args.next().ok_or("Expected width or full")?)?;
    let height = args.next().map(Length::parse).transpose()?;
    if args.next().is_some() {
        return Err("Expected resize <window> <width> [height]".into());
    }
    Ok(match (width, height) {
        (Length::Full, None) => [Some(Length::Full); 2],
        (Length::Vh(_), None) => [None, Some(width)],
        _ => [Some(width), height],
    })
}

pub(super) fn rect(
    state: &State,
    window: &Window,
    dimensions: [Option<Length>; 2],
) -> Result<Rect, String> {
    let lengths = [0, 1].map(|i| dimensions[i].unwrap_or(Length::Pixels(window.rect.size()[i])));
    let requested = window
        .limits
        .requested_size(state.view, state.grid, lengths);
    let mut origin = window.rect.origin();
    let mut size = [0; 2];
    for i in 0..2 {
        size[i] = u32::try_from(requested[i]).map_err(|_| "Size too large")?;
        if lengths[i].fills(i) {
            origin[i] = state.view.grid_origin(state.grid)[i];
            continue;
        }
        let g = state.grid[i];
        // Client constraints can leave either edge between grid lines.
        let step = i128::from(g);
        let snap = |x: i64| (i128::from(x) + step / 2).div_euclid(step) * step;
        let lo = if i == 0 {
            snap(origin[i])
        } else {
            // World Y grows upwards. Keep the top edge fixed.
            snap(window.rect.end()[i]) - i128::from(size[i])
        };
        origin[i] = i64::try_from(lo).map_err(|_| "World overflow")?;
    }
    Rect::new(origin, size).ok_or_else(|| "World overflow".into())
}
