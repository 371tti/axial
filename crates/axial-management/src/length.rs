#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    Full,
    Cells(u32),
    Pixels(u32),
    Vw(u32),
    Vh(u32),
}

impl std::fmt::Display for Length {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Full => f.write_str("full"),
            Self::Cells(n) => write!(f, "{n}"),
            Self::Pixels(n) => write!(f, "{n}px"),
            Self::Vw(n) => write!(f, "{n}vw"),
            Self::Vh(n) => write!(f, "{n}vh"),
        }
    }
}

impl Length {
    pub fn parse(s: &str) -> Result<Self, String> {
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

    pub fn fills(self, axis: usize) -> bool {
        matches!(
            (axis, self),
            (_, Self::Full) | (0, Self::Vw(100)) | (1, Self::Vh(100))
        )
    }

    fn cells(self, axis: usize, view: [u32; 2], grid: [u32; 2]) -> u128 {
        if self.fills(axis) {
            return (view[axis] / grid[axis]).into();
        }
        // Keep viewport fractions exact until the single rounding to cells.
        let (pixels, divisor) = match self {
            Self::Full => unreachable!("handled by fills"),
            Self::Cells(n) => return n.into(),
            Self::Pixels(n) => (u128::from(n), 1),
            Self::Vw(n) => (u128::from(view[0]) * u128::from(n), 100),
            Self::Vh(n) => (u128::from(view[1]) * u128::from(n), 100),
        };
        let step = divisor * u128::from(grid[axis]);
        (pixels + step / 2) / step
    }
}

impl crate::SizeLimits {
    /// Resolve both launch and resize requests before enforcing client maxima.
    /// Commands can reject oversized values, but a new window must still open.
    pub fn requested_size(
        self,
        view: crate::Rect,
        grid: [u32; 2],
        lengths: [Length; 2],
    ) -> [u128; 2] {
        let min = self.minimum_cells(grid);
        [0, 1].map(|i| {
            let cells = lengths[i].cells(i, view.size(), grid);
            cells.max(min[i].into()) * u128::from(grid[i])
        })
    }

    pub fn resize(
        self,
        rect: crate::Rect,
        view: crate::Rect,
        grid: [u32; 2],
        dimensions: [Option<Length>; 2],
    ) -> Result<crate::Rect, &'static str> {
        let lengths = [0, 1].map(|i| dimensions[i].unwrap_or(Length::Pixels(rect.size()[i])));
        if lengths[0].fills(0) && lengths[1].fills(1) {
            return self
                .full(view, grid)
                .ok_or("Window cannot fill this viewport");
        }
        let requested = self.requested_size(view, grid, lengths);
        let mut origin = rect.origin();
        let mut size = [0; 2];
        for i in 0..2 {
            size[i] = u32::try_from(requested[i]).map_err(|_| "Size too large")?;
            if lengths[i].fills(i) {
                origin[i] = view.grid_origin(grid)[i];
                continue;
            }
            let g = grid[i];
            // Client constraints can leave either edge between grid lines.
            let step = i128::from(g);
            let snap = |x: i64| (i128::from(x) + step / 2).div_euclid(step) * step;
            let lo = if i == 0 {
                snap(origin[i])
            } else {
                // World Y grows upwards. Keep the top edge fixed.
                snap(rect.end()[i]) - i128::from(size[i])
            };
            origin[i] = i64::try_from(lo).map_err(|_| "World overflow")?;
        }
        let rect = crate::Rect::new(origin, size).ok_or("World overflow")?;
        self.accepts(rect)
            .then_some(rect)
            .ok_or("Window size outside client constraints")
    }
}

impl serde::Serialize for Length {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Length {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}
