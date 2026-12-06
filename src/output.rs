use smithay::utils::{Logical, Size, Transform};

#[derive(Clone)]
pub struct OutputInfo {
    pub connector: u32,
    pub name: String,
    pub position: (i32, i32),
    pub transform: Transform,
    pub size: (i32, i32),
    pub refresh: i32,
}

impl OutputInfo {
    pub fn logical_size(&self) -> (i32, i32) {
        let size: Size<i32, Logical> = self.transform.transform_size(self.size.into());
        (size.w, size.h)
    }
}

pub fn bounds(outputs: &[OutputInfo]) -> (i32, i32, i32, i32) {
    let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for output in outputs {
        let (width, height) = output.logical_size();
        left = left.min(output.position.0);
        top = top.min(output.position.1);
        right = right.max(output.position.0 + width);
        bottom = bottom.max(output.position.1 + height);
    }
    (left, top, right - left, bottom - top)
}
