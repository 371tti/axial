use axial_management::{Rect, State, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    Full,
    Cells(u32),
    Pixels(u32),
    Vw(u32),
    Vh(u32),
}

impl Length {
    pub(super) fn parse(s: &str) -> Result<Self, String> {
        if s == "full" {
            return Ok(Self::Full);
        }
        let (digits, unit) = s.split_at(s.bytes().take_while(u8::is_ascii_digit).count());
        let n = digits.parse().map_err(|_| format!("Invalid size: {s}"))?;
        match unit {
            "" => Ok(Self::Cells(n)),
            "px" => Ok(Self::Pixels(n)),
            "vw" => Ok(Self::Vw(n)),
            "vh" => Ok(Self::Vh(n)),
            _ => Err("Use grid cells, px, vw, vh or full".into()),
        }
    }
}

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
    let min = axial_management::minimum_cells(window.min, state.grid);
    let full = state.view.grid_area(state.grid, min);
    let mut origin = window.rect.origin();
    let mut size = window.rect.size();
    for (i, length) in dimensions.into_iter().enumerate() {
        let length = length.unwrap_or(Length::Pixels(size[i]));
        let g = state.grid[i];
        let length = match (i, length) {
            (0, Length::Vw(100)) | (1, Length::Vh(100)) => Length::Full,
            _ => length,
        };
        // Round once, after converting viewport percentages to cells.
        let round = |pixels: u128, divisor: u128| {
            let step = divisor * u128::from(g);
            (pixels + step / 2) / step
        };
        let cells = match length {
            Length::Full => {
                let full = full.ok_or("World overflow")?;
                origin[i] = full.origin()[i];
                size[i] = full.size()[i];
                continue;
            }
            Length::Cells(n) => u128::from(n),
            Length::Pixels(n) => round(n.into(), 1),
            Length::Vw(n) => round(u128::from(view[0]) * u128::from(n), 100),
            Length::Vh(n) => round(u128::from(view[1]) * u128::from(n), 100),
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
