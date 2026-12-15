//! Wire constraints shared by the standalone client, server and local viewport control.
pub const HELLO: &str = "AXIAL-RD/4";

pub fn resolution(value: &str) -> Result<(u32, u32), &'static str> {
    let (w, h) = value
        .split_once(['x', 'X'])
        .ok_or("expected WIDTHxHEIGHT")?;
    dimensions(w, h)
}

pub fn dimensions(width: &str, height: &str) -> Result<(u32, u32), &'static str> {
    if let (Ok(w @ 64..=8192), Ok(h @ 64..=8192)) = (width.parse::<u32>(), height.parse::<u32>())
        && w.is_multiple_of(2)
        && h.is_multiple_of(2)
        && w * h <= 16_777_216
    {
        return Ok((w, h));
    }
    Err("resolution dimensions must be even and 64–8192, with at most 16777216 pixels")
}

#[test]
fn viewport_limits() {
    assert_eq!(resolution("8192x2048"), Ok((8192, 2048)));
    for invalid in [
        "8192x2050",
        "1921x1080",
        "640x0",
        "4294967295x4294967295",
        "640x480 extra",
    ] {
        assert!(resolution(invalid).is_err());
    }
}

#[cfg(feature = "login")]
pub mod login;
