//! Measure the capture and encoder without a network client.
#[path = "../src/capture.rs"]
mod capture;

use axial_desktop::{self as desktop, View, capture::Capture};
use std::time::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let mode = std::env::args().nth(1).expect("shm, dmabuf or av1");
    let view = View::current()?;
    let (mut frames, mut encoder) = match mode.as_str() {
        "shm" => (Capture::shm(view)?.0, None),
        "dmabuf" | "av1" => {
            let (session, encoder) = capture::open(view)?;
            (session, Some(encoder))
        }
        _ => anyhow::bail!("unknown capture mode"),
    };
    for index in 0.. {
        frames.next().await?;
        let mut ns = 0;
        if mode == "av1" {
            let start = Instant::now();
            let packet =
                encoder
                    .as_mut()
                    .expect("encoder")
                    .frame(index == 0, 6_000_000, 60, 200)?;
            ns = start.elapsed().as_nanos();
            anyhow::ensure!(!packet.is_empty());
        }
        println!("{ns}");
    }
    Ok(())
}
