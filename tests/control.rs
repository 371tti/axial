#![cfg(unix)]

use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

struct Session(Child, tempfile::TempDir);

impl Session {
    fn start() -> io::Result<Self> {
        let dir = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let config = dir.path().join("config.yaml");
        fs::write(&config, "ime: inherit\n")?;
        let child = Command::new(env!("CARGO_BIN_EXE_axial"))
            .arg("--config")
            .arg(config)
            .args([
                "--headless",
                "96x64",
                "--grid",
                "16x16",
                "--agent",
                "alice",
                "--agent",
                "bob",
                "--capture",
            ])
            .env("XDG_STATE_HOME", dir.path())
            .env("XDG_RUNTIME_DIR", dir.path())
            .spawn()?;
        Ok(Self(child, dir))
    }

    fn connect(&mut self, name: &str) -> io::Result<Client> {
        // Startup and reconnect both wait for the server to accept a request.
        let socket = self.1.path().join(format!("axial-{name}.sock"));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(
                self.0.try_wait()?.is_none(),
                "Axial exited during connection"
            );
            if let Ok(stream) = UnixStream::connect(&socket) {
                stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                let mut client = Client(BufReader::new(stream));
                if let Ok(line) = client.request("info")
                    && line.starts_with("OK ")
                {
                    return Ok(client);
                }
            }
            assert!(Instant::now() < deadline, "could not connect to {name}");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Client(BufReader<UnixStream>);
impl Client {
    fn request(&mut self, command: &str) -> io::Result<String> {
        writeln!(self.0.get_mut(), "{command}")?;
        let mut reply = String::new();
        self.0.read_line(&mut reply)?;
        Ok(reply.trim_end().to_owned())
    }

    fn frame(&mut self, command: &str) -> io::Result<Vec<u8>> {
        let line = self.request(command)?;
        let id = line.strip_prefix("BGRA8 96 64 ").expect("frame header");
        assert!(id.parse::<u64>().is_ok());
        let mut pixels = vec![0; 96 * 64 * 4];
        self.0.read_exact(&mut pixels)?;
        Ok(pixels)
    }
}

#[test]
#[ignore = "requires a working Vulkan device"]
fn greeter_owns_an_isolated_session_until_it_exits() -> io::Result<()> {
    for (exit, expected) in [("0", 0), ("7", 1)] {
        let dir = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let home = dir.path();
        fs::create_dir(home.join("axial"))?;
        fs::write(home.join("axial/config.yaml"), "shell: [")?;
        let socket = home.join("greetd.sock");
        let _greetd = UnixListener::bind(&socket)?;
        let child = Command::new(env!("CARGO_BIN_EXE_axial"))
            .args(["greeter", "--headless", "320x240", "--", "/bin/sh", "-ec"])
            .arg(
                r#"
                test "$GREETD_SOCK" = "$XDG_RUNTIME_DIR/greetd.sock"
                test -S "$GREETD_SOCK"
                test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
                test -z "${DISPLAY+x}${WAYLAND_SOCKET+x}${QT_IM_MODULE+x}"
                for socket in "$XDG_RUNTIME_DIR"/axial-*.sock; do
                    test ! -S "$socket"
                done
                echo "$1" > "$XDG_RUNTIME_DIR/ready"
                exit "$1"
            "#,
            )
            .args(["greeter", exit])
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home)
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_RUNTIME_DIR", home)
            .env("GREETD_SOCK", socket)
            .env("DISPLAY", ":999")
            .env("WAYLAND_SOCKET", "999")
            .env("QT_IM_MODULE", "fcitx")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env_remove("AXIAL_PRIVATE_BUS")
            .spawn()?;
        let mut session = Session(child, dir);
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = session.0.try_wait()? {
                break status;
            }
            assert!(Instant::now() < deadline, "Axial outlived its greeter");
            thread::sleep(Duration::from_millis(10));
        };
        assert!(
            !session.1.path().join("state/axial").exists(),
            "greeter wrote desktop diagnostics"
        );
        // An unrelated startup failure must not count as the greeter's failed exit.
        assert_eq!(
            fs::read_to_string(session.1.path().join("ready"))?.trim(),
            exit
        );
        assert_eq!(
            status.code(),
            Some(expected),
            "greeter exit {exit}: {status}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires a working Vulkan device"]
fn control_seats_are_isolated_and_capture_is_framed() -> io::Result<()> {
    let mut session = Session::start()?;
    let mut primary = session.connect("seat0")?;
    let mut alice = session.connect("alice")?;
    let mut bob = session.connect("bob")?;

    assert_eq!(primary.request("api")?, "OK 1");
    assert_eq!(alice.request("api")?, "OK 1");
    assert_eq!(
        primary.request("button 272 down")?,
        "ERR command unavailable"
    );
    let initial = primary.request("info")?;
    // Coincident cameras see different tags. Only projected seats are named
    // until a second seat joins the same viewport.
    let with_alice = primary.frame("capture")?;
    assert_ne!(with_alice, bob.frame("capture")?);
    // A fixed seat keeps its projected cursor across a control disconnect.
    drop(bob);
    let mut bob = session.connect("bob")?;
    assert!(primary.frame("capture")? == with_alice);
    assert_eq!(alice.request("view 100 -50")?, "OK");
    let primary_pixels = primary.frame("capture")?;
    let bob_pixels = bob.frame("capture")?;
    assert!(with_alice != primary_pixels);
    let pixels = alice.frame("capture")?;
    assert_eq!(alice.request("move 10 12")?, "OK");
    assert_eq!(alice.request("info")?, "OK 96 64 10 12 96 -48 1 0");
    assert!(alice.frame("capture")? != pixels, "moved cursor was absent");
    for cmd in ["motion -2.5 0.25", "motion -2.5 0.25"] {
        assert_eq!(alice.request(cmd)?, "OK");
    }
    assert_eq!(alice.request("info")?, "OK 96 64 5 12.5 96 -48 1 0");
    assert!(alice.request("motion NaN 0")?.starts_with("ERR "));
    // Mod consumes deltas without moving the pointer, even past the viewport edge.
    for cmd in ["key 125 down", "motion -64 0", "motion -64 0", "key 125 up"] {
        assert_eq!(alice.request(cmd)?, "OK");
    }
    assert_eq!(alice.request("info")?, "OK 96 64 5 12.5 -48 -48 1 0");
    for (other, expected) in [(&mut primary, primary_pixels), (&mut bob, bob_pixels)] {
        assert_eq!(other.request("info")?, initial);
        assert!(
            other.frame("capture")? == expected,
            "another seat's image changed"
        );
    }

    assert_eq!(alice.request("key 30 down")?, "OK");
    assert_eq!(alice.request("button 272 down")?, "OK");
    drop(alice);
    let mut alice = session.connect("alice")?;
    for cmd in [
        "key 30 down",
        "button 272 down",
        "key 30 up",
        "button 272 up",
    ] {
        assert_eq!(alice.request(cmd)?, "OK", "{cmd} after reconnect");
    }
    Ok(())
}

#[test]
#[ignore = "requires a working Vulkan device"]
fn camera_commands_share_a_view_but_never_retarget_a_seat() -> io::Result<()> {
    let mut session = Session::start()?;
    let mut alice = session.connect("alice")?;
    let mut bob = session.connect("bob")?;
    assert_eq!(bob.request("attach alice")?, "OK");
    assert_eq!(alice.request("view -160 0")?, "OK");
    assert_eq!(bob.request("pan 16 -32")?, "OK");
    assert_eq!(alice.request("zoom 1.5")?, "OK");
    let state = "OK 96 64 48 32 -144 -32 1.5 0";
    assert_eq!(bob.request("info")?, state);
    let reply = bob.request("viewports")?;
    let views: Vec<serde_json::Value> =
        serde_json::from_str(reply.strip_prefix("OK ").expect("viewport metadata"))?;
    let view = views
        .iter()
        .find(|v| v["name"] == "alice")
        .expect("shared camera");
    assert_eq!(view["origin"], serde_json::json!([-144, -32]));
    assert_eq!(view["zoom"], 1.5);
    let [[x, y], [w, h]]: [[f64; 2]; 2] = serde_json::from_value(view["visible"].clone())?;
    assert_eq!([w, h], [96. / 1.5, 64. / 1.5]);
    assert_eq!(x + w / 2., -96.);
    assert!((y + h / 2.).abs() < 1e-10);
    assert!(view.get("pointer").is_none() && view.get("focused_window").is_none());
    for command in [
        "target 0 0 view 0 0",
        "zoom NaN",
        "pan -9223372036854775808 0",
    ] {
        assert!(bob.request(command)?.starts_with("ERR "), "{command}");
    }
    // The ID is correct for this attachment, but its generation is stale.
    let created = bob.request("create pending")?;
    let id = created.strip_prefix("OK ").expect("new viewport ID");
    let stale = format!("target {id} 0 attach pending");
    assert!(bob.request(&stale)?.starts_with("ERR "));
    assert_eq!(bob.request("info")?, state);
    assert_eq!(alice.request("info")?, state);
    Ok(())
}

#[test]
#[ignore = "requires a working Vulkan device"]
fn shared_viewport_keeps_each_seats_modifiers_and_pointer_independent() -> io::Result<()> {
    let mut session = Session::start()?;
    let mut alice = session.connect("alice")?;
    let mut bob = session.connect("bob")?;
    let mut primary = session.connect("seat0")?;
    let primary_state = primary.request("info")?;
    assert_eq!(bob.request("attach alice")?, "OK");
    for cmd in ["key 125 down", "key 106 down", "key 106 up"] {
        assert_eq!(alice.request(cmd)?, "OK");
    }
    assert_eq!(bob.request("move 24 24")?, "OK");
    assert_eq!(bob.request("info")?, "OK 96 64 24 24 16 0 0.9 0");
    for cmd in ["key 125 down", "key 103 down", "key 103 up"] {
        assert_eq!(bob.request(cmd)?, "OK");
    }
    assert_eq!(alice.request("key 125 up")?, "OK");
    assert_eq!(alice.request("info")?, "OK 96 64 48 32 16 16 0.9 0");
    assert_eq!(bob.request("key 125 up")?, "OK");
    assert_eq!(bob.request("info")?, "OK 96 64 24 24 16 16 1 0");
    assert_eq!(primary.request("info")?, primary_state);
    Ok(())
}

#[test]
#[ignore = "requires a working Vulkan device"]
fn preview_does_not_retarget_a_borrowed_seat() -> io::Result<()> {
    let mut session = Session::start()?;
    let mut alice = session.connect("alice")?;
    let mut bob = session.connect("bob")?;
    assert_eq!(alice.request("view 96 0")?, "OK");
    let socket = session.1.path().join("axial-pool.sock");
    let stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut seat = Client(BufReader::new(stream));
    assert_eq!(seat.request("api")?, "OK 1");
    assert!(seat.request("attach alice")?.starts_with("ERR "));
    assert!(seat.request("claim preview")?.starts_with("OK "));
    assert_eq!(seat.request("attach alice")?, "OK");
    assert_eq!(seat.request("move 20 20")?, "OK");
    assert_eq!(seat.frame("capture bob")?, bob.frame("capture")?);
    assert!(seat.request("key 999999 down")?.starts_with("ERR "));
    assert_eq!(seat.request("motion 3 4")?, "OK");
    assert_eq!(seat.request("info")?, "OK 96 64 23 24 96 0 1 0");
    Ok(())
}

#[test]
#[ignore = "requires a working Vulkan device"]
fn idle_headless_session_retires_one_frame_without_periodic_redraw() -> io::Result<()> {
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()?;
    let config = dir.path().join("config.yaml");
    let trace = dir.path().join("trace.csv");
    fs::write(&config, "ime: inherit\n")?;
    let status = Command::new(env!("CARGO_BIN_EXE_axial"))
        .arg("--config")
        .arg(config)
        .args([
            "--headless",
            "96x64",
            "--grid",
            "16x16",
            "--duration",
            "1",
            "--stats-csv",
        ])
        .arg(&trace)
        .env("XDG_STATE_HOME", dir.path())
        .env("XDG_RUNTIME_DIR", dir.path())
        .env_remove("AXIAL_PRIVATE_BUS")
        .status()?;
    assert!(status.success());
    let csv = fs::read_to_string(trace)?;
    let mut rows = csv.lines();
    let columns = rows.next().expect("CSV header").split(',').count();
    let mut events = Vec::new();
    for row in rows {
        let cells: Vec<_> = row.split(',').collect();
        assert_eq!(cells.len(), columns, "{row}");
        if cells[0] != "wake" {
            events.push((cells[0], cells[3]));
        }
    }
    assert_eq!(
        events,
        [("start", ""), ("submit", "0"), ("gpu", "0"), ("end", "")]
    );
    Ok(())
}
