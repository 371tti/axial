use super::*;

impl Decoder {
    pub fn probe(size: [u32; 2], data: &[u8]) -> Result<()> {
        let mut decoder = Self::new(size, true)?;
        let bgra = texture(
            &decoder.device,
            D3D11_TEXTURE2D_DESC {
                Width: size[0],
                Height: size[1],
                MipLevels: 1,
                ArraySize: 1,
                Format: BGRA,
                SampleDesc: SAMPLE,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            },
        )?;
        let output = decoder.output(&bgra)?;
        decoder.decode(data, &output)?;
        let (low, high) = decoder.sample(&decoder.nv12, DXGI_FORMAT_NV12)?;
        let (rgb_low, rgb_high) = decoder.sample(&bgra, BGRA)?;
        eprintln!("probe: D3D11 AV1 YUV={low:?}..{high:?} RGB={rgb_low:?}..{rgb_high:?}");
        ensure!(high != [0; 3], "all sampled D3D11 NV12 values are zero");
        Ok(())
    }

    // Only the diagnostic command stages a small, chroma-aligned center crop.
    fn sample(&self, source: &ID3D11Texture2D, format: DXGI_FORMAT) -> Result<([u8; 3], [u8; 3])> {
        let [w, h] = self.size.map(|n| n.min(64));
        let left = ((self.size[0] - w) / 2) & !1;
        let top = ((self.size[1] - h) / 2) & !1;
        let region = D3D11_BOX {
            left,
            top,
            right: left + w,
            bottom: top + h,
            front: 0,
            back: 1,
        };
        let staging = texture(
            &self.device,
            D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: SAMPLE,
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            },
        )?;
        let mut low = [255; 3];
        let mut high = [0; 3];
        unsafe {
            self.context
                .CopySubresourceRegion(&staging, 0, 0, 0, 0, source, 0, Some(&region));
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .context("read D3D11 probe crop")?;
            let pitch = map.RowPitch as usize;
            let pixel = |x, y| *map.pData.cast::<u8>().add(y * pitch + x);
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let values = if format == DXGI_FORMAT_NV12 {
                        let uv = h as usize + y / 2;
                        [pixel(x, y), pixel(x & !1, uv), pixel(x | 1, uv)]
                    } else {
                        [pixel(x * 4 + 2, y), pixel(x * 4 + 1, y), pixel(x * 4, y)]
                    };
                    for c in 0..3 {
                        low[c] = low[c].min(values[c]);
                        high[c] = high[c].max(values[c]);
                    }
                }
            }
            self.context.Unmap(&staging, 0);
            self.device.GetDeviceRemovedReason()?;
        }
        Ok((low, high))
    }
}
