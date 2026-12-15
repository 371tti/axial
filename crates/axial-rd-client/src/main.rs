use axial_rd_protocol::HELLO;
mod benchmark;
mod cli;
#[cfg(windows)]
mod gpu_decoder;
mod input;
mod prompt;
mod video;

use clap::Parser;
#[cfg(not(windows))]
use dav1d::PlanarImageComponent::{U, V, Y};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::{Mod, Scancode},
    mouse::MouseWheelDirection,
    pixels::PixelFormatEnum,
};
use std::{
    collections::HashSet,
    io::{self, BufRead, BufReader, IsTerminal, Read, Write},
    net::{TcpStream, ToSocketAddrs, UdpSocket},
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

fn reply(reader: &mut BufReader<TcpStream>) -> io::Result<String> {
    let mut line = String::new();
    reader.take(1024).read_line(&mut line)?;
    if !line.ends_with('\n') {
        return Err(io::Error::other("server disconnected"));
    }
    if !matches!(line.split_whitespace().next(), Some("OK")) {
        return Err(io::Error::other(line));
    }
    Ok(line)
}

fn main() -> ExitCode {
    let options = cli::Options::parse();
    let interactive = options.interactive
        || (std::env::args_os().len() == 1
            && io::stdin().is_terminal()
            && io::stdout().is_terminal());
    let result = if interactive {
        prompt::start(options)
    } else {
        run(&options)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("axial-rd-client: {error}");
            ExitCode::FAILURE
        }
    }
}

fn connect(addr: &str) -> io::Result<TcpStream> {
    let mut error = io::Error::other("no address found");
    for remote in addr.to_socket_addrs()? {
        match TcpStream::connect_timeout(&remote, Duration::from_secs(5)) {
            Ok(stream) => return Ok(stream),
            Err(e) => error = e,
        }
    }
    Err(error)
}

fn flush_move(
    tcp: &mut TcpStream,
    canvas: &sdl2::render::Canvas<sdl2::video::Window>,
    target: [u32; 2],
    pending: &mut Option<(i32, i32)>,
    last_sent: &mut Instant,
    force: bool,
) -> io::Result<()> {
    if !force && last_sent.elapsed() < Duration::from_millis(8) {
        return Ok(());
    }
    let Some((x, y)) = pending.take() else {
        return Ok(());
    };
    let (width, height) = canvas.window().size();
    let scale = |v: i32, from: u32, to: u32| {
        (v.max(0) as u64 * to as u64 / from.max(1) as u64).min((to - 1) as u64)
    };
    writeln!(
        tcp,
        "move {} {}",
        scale(x, width, target[0]),
        scale(y, height, target[1])
    )?;
    *last_sent = Instant::now();
    Ok(())
}

fn run(options: &cli::Options) -> Result<(), Box<dyn std::error::Error>> {
    let cli::Options {
        ref addr,
        fps,
        bitrate,
        gop,
        stats,
        ..
    } = *options;
    eprintln!("Connecting to {addr} (unencrypted) …");
    let mut tcp = connect(addr)
        .map_err(|e| format!("connection failed ({e}). Check the server address and TCP port."))?;
    tcp.set_nodelay(true)?;
    tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
    tcp.set_read_timeout(Some(Duration::from_secs(15)))?;
    let mut local = tcp.local_addr()?;
    local.set_port(0);
    let udp = UdpSocket::bind(local)?;
    udp.connect(tcp.peer_addr()?)?;
    socket2::SockRef::from(&udp).set_recv_buffer_size(8 * 1024 * 1024)?;
    let mut reader = BufReader::new(tcp.try_clone()?);
    match options.resolution {
        Some((width, height)) => writeln!(tcp, "{HELLO} {width}x{height}")?,
        None => writeln!(tcp, "{HELLO}")?,
    }
    let mut challenge = reply(&mut reader)?;
    if challenge.trim_end() == "OK LOGIN" {
        let mut name = options
            .user
            .clone()
            .or_else(|| std::env::var("AXIAL_RD_USER").ok())
            .unwrap_or_default();
        if name.is_empty() && io::stdin().is_terminal() {
            eprint!("RD ユーザー名: ");
            io::stdin().read_line(&mut name)?;
        }
        let user = axial_rd_protocol::login::username(name.trim())?;
        let password = match std::env::var("AXIAL_RD_PASSWORD") {
            Ok(s) => s,
            Err(_) if io::stdin().is_terminal() => {
                rpassword::prompt_password(format!("{user}@{addr} パスワード: "))?
            }
            Err(_) => return Err("set AXIAL_RD_PASSWORD for non-interactive login".into()),
        };
        let proof = axial_rd_protocol::login::authenticate(user, password.as_bytes(), |request| {
            writeln!(tcp, "{request}")?;
            let response = reply(&mut reader)?;
            Ok(response
                .trim_end()
                .strip_prefix("OK ")
                .ok_or_else(|| io::Error::other("invalid login response"))?
                .to_owned())
        })?;
        writeln!(tcp, "{proof}")?;
        challenge = reply(&mut reader)?;
    }
    let probe = challenge
        .trim_end()
        .strip_prefix("OK UDP ")
        .filter(|s| s.len() == 16)
        .ok_or("invalid UDP challenge")?;
    // Repeated probes tolerate loss while opening the return path for video.
    for _ in 0..3 {
        udp.send(probe.as_bytes())?;
    }
    let hello = reply(&mut reader)?;
    let mut fields = hello.split_ascii_whitespace().skip(1);
    let (Some(width), Some(height), None) = (fields.next(), fields.next(), fields.next()) else {
        return Err("invalid server dimensions".into());
    };
    let (w, h) = axial_rd_protocol::dimensions(width, height)?;
    if let Some((rw, rh)) = options.resolution
        && (rw, rh) != (w, h)
    {
        return Err(format!("server returned {w}x{h}, requested {rw}x{rh}").into());
    }
    // Scale the default with the pixel rate, up to 12 Mbps.
    let mut kbps = bitrate.unwrap_or_else(|| {
        (u64::from(w) * u64::from(h) * u64::from(fps) / 14000).clamp(100, 12000) as u32
    });
    eprintln!("Connected · {w}×{h} · AV1 · {fps} fps · {kbps} kbps · GOP {gop}");
    if options.benchmark.is_none() {
        eprintln!("Ctrl+Shift+Esc to disconnect · Ctrl+Shift+PgUp/PgDown to adjust bitrate");
    }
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
    let decoder = video::receive(udp, [w, h], std::sync::Arc::downgrade(&latest))?;
    writeln!(tcp, "video {fps} {kbps} {gop}")?;
    // Wake the reader on every exit path, including SDL and decoder errors.
    struct Session(TcpStream);
    impl Drop for Session {
        fn drop(&mut self) {
            let _ = self.0.shutdown(std::net::Shutdown::Both);
        }
    }
    let _session = Session(tcp.try_clone()?);
    let acknowledgements = thread::spawn(move || -> io::Result<()> {
        loop {
            let answer = reply(&mut reader)?;
            if stats && answer.trim() != "OK" {
                eprintln!(
                    "Video stream generation {}",
                    answer.trim_start_matches("OK ").trim()
                );
            }
        }
    });
    let mut held = HashSet::new();
    let mut last_ping = Instant::now();
    let mut last_move_sent = Instant::now();
    let mut pending_move = None;
    let mut measurement = options.benchmark.map(benchmark::Measurement::new);
    let mut presented = 0u64;
    let mut last_stats = last_ping;
    let mut last_count = 0;
    let started = last_ping;
    let mut focused = true;
    let mut completed = None;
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
                    pending_move = None;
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
                    if measurement.is_some() {
                        continue;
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
                    pending_move = Some((x, y));
                    continue;
                }
                Event::MouseWheel {
                    x, y, direction, ..
                } => {
                    flush_move(
                        &mut tcp,
                        &canvas,
                        [w, h],
                        &mut pending_move,
                        &mut last_move_sent,
                        true,
                    )?;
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
            // Preserve the pointer position before a click or key event, while
            // allowing high-rate motion events to collapse to the latest point.
            flush_move(
                &mut tcp,
                &canvas,
                [w, h],
                &mut pending_move,
                &mut last_move_sent,
                true,
            )?;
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
        flush_move(
            &mut tcp,
            &canvas,
            [w, h],
            &mut pending_move,
            &mut last_move_sent,
            false,
        )?;
        let picture = latest.lock().unwrap().take();
        if let Some(pic) = picture {
            #[cfg(windows)]
            texture.update_yuv(
                None,
                pic.y_plane(),
                pic.y_stride(),
                pic.u_plane(),
                pic.u_stride(),
                pic.v_plane(),
                pic.v_stride(),
            )?;
            #[cfg(not(windows))]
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
            if let Some(m) = &mut measurement {
                m.present();
            }
            presented += 1;
            if presented == 1 {
                eprintln!("Receiving video");
            }
        } else {
            if presented == 0 && started.elapsed() >= Duration::from_secs(15) {
                return Err(format!(
                    "no decoded frame after 15 s. Check UDP port {} and the server encoder log.",
                    tcp.local_addr()?.port()
                )
                .into());
            }
            thread::sleep(Duration::from_millis(2));
        }
        if let Some(m) = &measurement
            && let Some(elapsed) = m.elapsed_if_finished()
        {
            completed = Some(elapsed);
            break;
        }
        if stats && last_stats.elapsed() >= Duration::from_secs(1) {
            let rate = (presented - last_count) as f64 / last_stats.elapsed().as_secs_f64();
            eprintln!("{rate:.1} fps displayed · {presented} frames · target {kbps} kbps");
            last_count = presented;
            last_stats = Instant::now();
        }
    }
    writeln!(tcp, "quit")?;
    if let Some(m) = measurement {
        m.report(completed.ok_or("計測を中止しました")?, options, w, h, kbps)?;
    } else {
        eprintln!("Disconnected · {presented} frames displayed");
    }
    Ok(())
}
