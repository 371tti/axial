#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    Full,
    Cells(u32),
    Pixels(u32),
    Vw(u32),
    Vh(u32),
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

    /// None fills the available axis. The caller supplies the placement area
    /// (the whole viewport for resize, the work area for new windows).
    pub fn cells(self, axis: usize, view: [u32; 2], grid: [u32; 2]) -> Option<u128> {
        // Keep viewport fractions exact until the single rounding to cells.
        let (pixels, divisor) = match (axis, self) {
            (_, Self::Full) | (0, Self::Vw(100)) | (1, Self::Vh(100)) => return None,
            (_, Self::Cells(n)) => return Some(n.into()),
            (_, Self::Pixels(n)) => (u128::from(n), 1),
            (_, Self::Vw(n)) => (u128::from(view[0]) * u128::from(n), 100),
            (_, Self::Vh(n)) => (u128::from(view[1]) * u128::from(n), 100),
        };
        let step = divisor * u128::from(grid[axis]);
        Some((pixels + step / 2) / step)
    }
}

impl<'de> serde::Deserialize<'de> for Length {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}
