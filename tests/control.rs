#![cfg(unix)]

use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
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

    fn capture(&mut self) -> io::Result<Vec<u8>> {
        let line = self.request("capture")?;
        let id = line.strip_prefix("BGRA8 96 64 ").expect("frame header");
        assert!(id.parse::<u64>().is_ok());
        let mut pixels = vec![0; 96 * 64 * 4];
        self.0.read_exact(&mut pixels)?;
        Ok(pixels)
    }
}

#[test]
#[ignore = "requires a working Vulkan device"]
fn control_seats_are_isolated_and_capture_is_framed() -> io::Result<()> {
    let mut session = Session::start()?;
    let mut primary = session.connect("seat0")?;
    let mut alice = session.connect("alice")?;
    let mut bob = session.connect("bob")?;

    assert_eq!(
        primary.request("button 272 down")?,
        "ERR command unavailable"
    );
    let initial = primary.request("info")?;
    // At the shared origin the projected cursor labels identify the other
    // seats. Alice leaving removes her label from both remaining views.
    let with_alice = primary.capture()?;
    assert!(with_alice != bob.capture()?);
    assert_eq!(alice.request("view 100 -50")?, "OK");
    let primary_pixels = primary.capture()?;
    let bob_pixels = bob.capture()?;
    assert!(with_alice != primary_pixels);
    let pixels = alice.capture()?;
    assert_eq!(alice.request("move 10 12")?, "OK");
    assert_eq!(alice.request("info")?, "OK 96 64 10 12 96 -48 1 0");
    assert!(alice.capture()? != pixels, "moved cursor was absent");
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
        assert!(other.capture()? == expected, "another seat's image changed");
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
#[ignore = "requires a working Vulkan device and Python 3.10+"]
fn agent_can_resume_input_after_capture_and_rejected_chord() -> io::Result<()> {
    let mut session = Session::start()?;
    let _primary = session.connect("seat0")?;
    let status = Command::new("python3")
        .env("XDG_RUNTIME_DIR", session.1.path())
        .args(["-B", "-c", r#"
from tools.axial_agent import CommandError, Seat

with Seat.claim("robot") as seat:
    seat.attach("alice")
    seat.move(20, 20)
    frame = seat.capture("bob")
    assert len(frame.bgra) == 96 * 64 * 4
    try:
        seat.press(125, 999999)
    except CommandError:
        pass
    else:
        raise AssertionError("invalid key accepted")
    seat.motion(3, 4)
    assert seat.info().pointer == (23, 24), "Mod was left pressed or capture changed the input target"
"#])
        .status()?;
    assert!(status.success());
    Ok(())
}
