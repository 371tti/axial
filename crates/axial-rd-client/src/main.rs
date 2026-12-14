mod input;
mod video;

use dav1d::PlanarImageComponent::{U, V, Y};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::{Mod, Scancode},
    mouse::MouseWheelDirection,
    pixels::PixelFormatEnum,
};
use std::{
    collections::HashSet,
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpStream, UdpSocket},
    thread,
    time::{Duration, Instant},
};

fn reply(reader: &mut BufReader<TcpStream>) -> io::Result<String> {
    let mut line = String::new();
    reader.take(256).read_line(&mut line)?;
    if !line.ends_with('\n') {
        return Err(io::Error::other("server disconnected"));
    }
    if !matches!(line.split_whitespace().next(), Some("OK")) {
        return Err(io::Error::other(line));
    }
    Ok(line)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let addr = args.next().unwrap_or_else(|| "127.0.0.1:7410".into());
    let fps: u32 = args.next().as_deref().unwrap_or("30").parse()?;
    let bitrate = args.next().map(|s| s.parse::<u32>()).transpose()?;
    let gop: u32 = args.next().as_deref().unwrap_or("60").parse()?;
    if args.next().is_some()
        || !(1..=120).contains(&fps)
        || bitrate.is_some_and(|v| !(100..=100000).contains(&v))
        || !(1..=600).contains(&gop)
    {
        return Err("usage: axial-rd-client HOST:PORT [FPS [KBPS [GOP]]]".into());
    }
    let mut tcp = TcpStream::connect(addr)?;
    tcp.set_nodelay(true)?;
    tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
    tcp.set_read_timeout(Some(Duration::from_secs(15)))?;
    let udp = UdpSocket::bind(tcp.local_addr()?)?;
    socket2::SockRef::from(&udp).set_recv_buffer_size(8 * 1024 * 1024)?;
    let mut reader = BufReader::new(tcp.try_clone()?);
    writeln!(tcp, "AXIAL-RD/1")?;
    let hello = reply(&mut reader)?;
    let mut fields = hello.split_ascii_whitespace().skip(1);
    let mut dimension = || {
        fields
            .next()?
            .parse::<u32>()
            .ok()
            .filter(|n| (2..=8192).contains(n) && n % 2 == 0)
    };
    let [w, h] = [
        dimension().ok_or("invalid width")?,
        dimension().ok_or("invalid height")?,
    ];
    // Scale the default with the pixel rate, up to 12 Mbps.
    let mut kbps = bitrate.unwrap_or_else(|| {
        (u64::from(w) * u64::from(h) * u64::from(fps) / 14000).clamp(100, 12000) as u32
    });
    let sdl = sdl2::init()?;
    let display = sdl.video()?;
    let mut window = display
        .window("Axial RD", w, h)
        .fullscreen_desktop()
        .build()?;
    window.set_keyboard_grab(true);
    window.set_grab(true);
    sdl.mouse().show_cursor(false);
    let mut canvas = window.into_canvas().build()?;
    let creator = canvas.texture_creator();
    let mut texture = creator.create_texture_streaming(PixelFormatEnum::IYUV, w, h)?;
    let mut events = sdl.event_pump()?;
    let latest = video::Latest::default();
    let decoder = video::receive(udp, tcp.peer_addr()?.ip(), [w, h], latest.clone())?;
    writeln!(tcp, "video {fps} {kbps} {gop}")?;
    let acknowledgements = thread::spawn(move || -> io::Result<()> {
        loop {
            let answer = reply(&mut reader)?;
            if answer.trim() != "OK" {
                eprintln!("video {answer}");
            }
        }
    });
    let mut held = HashSet::new();
    let mut last_ping = Instant::now();
    let mut presented = 0u64;
    let mut focused = true;
    'run: loop {
        if decoder.is_finished() {
            return Err(decoder.join().unwrap().unwrap_err().into());
        }
        if acknowledgements.is_finished() {
            return Err(acknowledgements.join().unwrap().unwrap_err().into());
        }
        if last_ping.elapsed() >= Duration::from_secs(5) {
            writeln!(tcp, "ping")?;
            last_ping = Instant::now();
        }
        for event in events.poll_iter() {
            let input = match event {
                Event::Quit { .. }
                | Event::Window {
                    win_event: WindowEvent::Close,
                    ..
                } => break 'run,
                Event::Window {
                    win_event: WindowEvent::FocusLost,
                    ..
                } => {
                    focused = false;
                    for (op, key) in held.drain() {
                        writeln!(tcp, "{op} {key} up")?;
                    }
                    continue;
                }
                Event::Window {
                    win_event: WindowEvent::FocusGained,
                    ..
                } => {
                    focused = true;
                    continue;
                }
                _ if !focused => continue,
                Event::KeyDown {
                    scancode: Some(scan),
                    keymod,
                    repeat: false,
                    ..
                } if keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD)
                    && keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD)
                    && matches!(
                        scan,
                        Scancode::Escape | Scancode::PageUp | Scancode::PageDown
                    ) =>
                {
                    if scan == Scancode::Escape {
                        break 'run;
                    }
                    kbps = if scan == Scancode::PageUp {
                        (kbps + 1000).min(100000)
                    } else {
                        kbps.saturating_sub(1000).max(100)
                    };
                    writeln!(tcp, "video {fps} {kbps} {gop}")?;
                    eprintln!("target {kbps} kbps");
                    continue;
                }
                Event::KeyDown {
                    scancode: Some(key),
                    repeat: false,
                    ..
                } => input::key(key).map(|k| ("key", k, true)),
                Event::KeyUp {
                    scancode: Some(key),
                    ..
                } => input::key(key).map(|k| ("key", k, false)),
                Event::MouseButtonDown { mouse_btn, .. } => {
                    input::button(mouse_btn).map(|b| ("button", b, true))
                }
                Event::MouseButtonUp { mouse_btn, .. } => {
                    input::button(mouse_btn).map(|b| ("button", b, false))
                }
                Event::MouseMotion { x, y, .. } => {
                    let (width, height) = canvas.window().size();
                    let scale = |v: i32, from: u32, to: u32| {
                        (v.max(0) as u64 * to as u64 / from.max(1) as u64).min((to - 1) as u64)
                    };
                    writeln!(tcp, "move {} {}", scale(x, width, w), scale(y, height, h))?;
                    continue;
                }
                Event::MouseWheel {
                    x, y, direction, ..
                } => {
                    let sign = if direction == MouseWheelDirection::Flipped {
                        -1
                    } else {
                        1
                    };
                    writeln!(
                        tcp,
                        "scroll {} {}",
                        sign * x.clamp(-1000, 1000),
                        -sign * y.clamp(-1000, 1000)
                    )?;
                    continue;
                }
                _ => continue,
            };
            if let Some((op, key, down)) = input {
                let changed = if down {
                    held.insert((op, key))
                } else {
                    held.remove(&(op, key))
                };
                if changed {
                    writeln!(tcp, "{op} {key} {}", if down { "down" } else { "up" })?;
                }
            }
        }
        let picture = latest.lock().unwrap().take();
        if let Some(pic) = picture {
            texture.update_yuv(
                None,
                &pic.plane(Y),
                pic.stride(Y) as usize,
                &pic.plane(U),
                pic.stride(U) as usize,
                &pic.plane(V),
                pic.stride(V) as usize,
            )?;
            canvas.copy(&texture, None, None)?;
            canvas.present();
            presented += 1;
            if presented == 1 || presented == 30 {
                eprintln!("presented {w}x{h} AV1 frame {presented}");
            }
        } else {
            thread::sleep(Duration::from_millis(2));
        }
    }
    writeln!(tcp, "quit")?;
    Ok(())
}
