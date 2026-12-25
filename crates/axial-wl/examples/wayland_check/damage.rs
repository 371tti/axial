use super::*;
use wayland_client::{
    EventQueue,
    protocol::{wl_buffer, wl_callback},
};

impl Dispatch<WlBuffer, usize> for Client {
    fn event(
        client: &mut Self,
        _: &WlBuffer,
        _: wl_buffer::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        assert!(
            std::mem::take(&mut client.busy[*index]),
            "duplicate wl_buffer.release"
        );
    }
}
impl Dispatch<wl_callback::WlCallback, ()> for Client {
    fn event(
        client: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        client.callbacks += 1;
    }
}

// Precompute immutable frames. Only the declared rectangles differ, so
// client-side painting and file writes stay out of the measurement interval.
pub fn bench(
    client: &mut Client,
    queue: &mut EventQueue<Client>,
    surface: &WlSurface,
    shm: &WlShm,
    regions: Vec<[i32; 4]>,
) -> Result<()> {
    let qh = queue.handle();
    let (w, h) = (1280, 720);
    let len = w * h * 4;
    let mut file = tempfile::tempfile()?;
    let mut pixels = [0, 0, 255, 255].repeat((w * h) as usize);
    let groups: Vec<_> = if std::env::args().nth(3).as_deref() == Some("cycle") {
        regions.chunks(1).collect()
    } else {
        vec![regions.as_slice()]
    };
    let frames = 2 * groups.len();
    for step in 0..frames {
        file.write_all(&pixels)?;
        for &[x, y, width, height] in groups[step % groups.len()] {
            for row in y..y + height {
                let offset = ((row * w + x) * 4) as usize;
                for px in pixels[offset..offset + width as usize * 4]
                    .as_chunks_mut::<4>()
                    .0
                {
                    px[1] ^= 255;
                    px[0] ^= 255;
                }
            }
        }
    }
    let pool = shm.create_pool(file.as_fd(), frames as i32 * len, &qh, ());
    let buffers: Vec<_> = (0..frames)
        .map(|i| pool.create_buffer(i as i32 * len, w, h, 4 * w, Format::Xrgb8888, &qh, i))
        .collect();
    client.busy.resize(frames, false);
    for line in io::stdin().lines() {
        for _ in 0..line?.parse::<usize>()? {
            let n = client.callbacks;
            if n == 0 || !regions.is_empty() {
                let i = n % frames;
                while client.busy[i] {
                    queue.blocking_dispatch(client)?;
                }
                client.busy[i] = true;
                surface.attach(Some(&buffers[i]), 0, 0);
                if n == 0 {
                    surface.damage_buffer(0, 0, w, h);
                } else {
                    for &[x, y, width, height] in groups[(n - 1) % groups.len()] {
                        surface.damage_buffer(x, y, width, height);
                    }
                }
            }
            surface.frame(&qh, ());
            surface.commit();
            while client.callbacks == n {
                queue.blocking_dispatch(client)?;
            }
        }
        println!("done");
    }
    Ok(())
}

pub fn exercise(
    client: &mut Client,
    queue: &mut EventQueue<Client>,
    surface: &WlSurface,
    shm: &WlShm,
) -> Result<()> {
    let qh = queue.handle();
    // Callback-only commits must keep progressing before the next damage.
    for n in 1..=5 {
        surface.frame(&qh, ());
        surface.commit();
        while client.callbacks < n {
            queue.blocking_dispatch(client)?;
        }
        assert_eq!(client.callbacks, n);
    }
    const STRIDE: i32 = W * 4 + 16;
    const SLOT: i32 = 16 + STRIDE * H;
    let file = tempfile::tempfile()?;
    file.set_len((2 * SLOT) as u64)?;
    let pool = shm.create_pool(file.as_fd(), 2 * SLOT, &qh, ());
    let buffers = [0usize, 1]
        .map(|i| pool.create_buffer(i as i32 * SLOT + 16, W, H, STRIDE, Format::Xrgb8888, &qh, i));
    let mut image = [0, 0, 255, 255].repeat((STRIDE * H / 4) as usize);
    client.busy.resize(2, false);
    checkpoint("mapped")?;
    for step in 0..6 {
        let i = step % 2;
        while client.busy[i] {
            queue.blocking_dispatch(client)?;
        }
        client.busy[i] = true;
        surface.attach(Some(&buffers[i]), 0, 0);
        for (index, (x, y)) in [(0, 0), (W - 1, H - 1)].into_iter().enumerate() {
            // Finish with both coordinate spaces in the very same commit.
            if step < 4 && index != i {
                continue;
            }
            let offset = (y * STRIDE + x * 4) as usize;
            image.swap(offset + 1, offset + 2);
            if index == 0 {
                surface.damage_buffer(x, y, 1, 1);
            } else {
                surface.damage(x, y, 1, 1);
            }
        }
        use std::os::unix::fs::FileExt;
        file.write_all_at(&image, (i as i32 * SLOT + 16) as u64)?;
        surface.commit();
        queue.roundtrip(client)?;
        checkpoint("updated")?;
    }
    surface.attach(None, 0, 0);
    surface.commit();
    while client.busy.contains(&true) {
        queue.blocking_dispatch(client)?;
    }
    Ok(())
}
