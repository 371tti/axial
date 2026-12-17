use crate::desktop::View;
use anyhow::{Context, Result};
use axial_desktop::capture::Capture;
use axial_rd_video::Encoder;
use gbm::{Device, Format, Modifier};
use std::{fs, os::unix::fs::MetadataExt};

pub fn open(view: View) -> Result<(Capture, Encoder)> {
    Capture::dmabuf(view, |dev, modifier, extent| {
        let node = fs::read_dir("/dev/dri")?
            .filter_map(Result::ok)
            .find(|e| {
                e.file_name().as_encoded_bytes().starts_with(b"renderD")
                    && e.metadata().is_ok_and(|m| m.rdev() == dev)
            })
            .context("missing render node")?;
        let gbm = Device::new(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(node.path())?,
        )?;
        let [width, height] = extent;
        let bo = gbm.create_buffer_object_with_modifiers::<()>(
            width,
            height,
            Format::Xrgb8888,
            [Modifier::from(modifier)].into_iter(),
        )?;
        let fd = bo.fd()?;
        let node = (
            nix::sys::stat::major(dev) as i64,
            nix::sys::stat::minor(dev) as i64,
        );
        let encoder = Encoder::new(
            extent,
            node,
            fd.try_clone()?,
            bo.stride(),
            bo.offset(0),
            modifier,
        )?;
        Ok((fd, bo.offset(0), bo.stride(), encoder))
    })
}
