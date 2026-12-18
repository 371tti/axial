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
    let view = state.view.size();
    let min = window.limits.minimum_cells(state.grid);
    let full = state.view.grid_area(state.grid, min);
    let mut origin = window.rect.origin();
    let mut size = window.rect.size();
    for (i, length) in dimensions.into_iter().enumerate() {
        let length = length.unwrap_or(Length::Pixels(size[i]));
        let g = state.grid[i];
        let Some(cells) = length.cells(i, view, state.grid) else {
            let full = full.ok_or("World overflow")?;
            origin[i] = full.origin()[i];
            size[i] = full.size()[i];
            continue;
        };
        size[i] = u32::try_from(cells.max(min[i].into()) * u128::from(g))
            .map_err(|_| "Size too large")?;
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
