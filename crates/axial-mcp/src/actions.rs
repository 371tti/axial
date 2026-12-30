use anyhow::{Result, anyhow, bail, ensure};
use axial_desktop::Input::{self, Button, Key, Move, Scroll};
use axial_desktop::Seat;
use axial_management::keys::named_key;
use rmcp::model::CallToolResult as Reply;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::ops::ControlFlow::{self, Break, Continue};
use tokio::{
    sync::oneshot,
    time::{Duration, Instant, sleep_until, timeout},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Act {
    pub observation_id: String,
    // Decode separately so a malformed action can be reported by index.
    #[schemars(with = "Vec<Action>", length(min = 1, max = 16))]
    actions: Vec<Value>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Mouse {
    #[default]
    Left = 272,
    Right,
    Middle,
}

#[derive(Default, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
enum KeyState {
    #[default]
    Tap,
    Down,
    Up,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    Move {
        x: u32,
        y: u32,
        /// Omit to use the host's move duration. Zero always moves instantly.
        #[schemars(range(max = 1000))]
        duration_ms: Option<u16>,
    },
    /// Commit one string to the focused text-input-v3 field. No clipboard access.
    Text { text: String },
    Click {
        x: u32,
        y: u32,
        #[serde(default)]
        button: Mouse,
        #[serde(default = "one")]
        #[schemars(range(min = 1, max = 2))]
        count: u8,
        /// Hold a single button press for this many milliseconds.
        #[serde(default)]
        #[schemars(range(max = 10000))]
        duration_ms: u16,
    },
    Drag {
        #[schemars(length(min = 2, max = 100))]
        path: Vec<[u32; 2]>,
    },
    Scroll {
        x: u32,
        y: u32,
        #[schemars(range(min=-1000,max=1000))]
        dx: i16,
        #[schemars(range(min=-1000,max=1000))]
        dy: i16,
    },
    /// Press in order, release in reverse. Down persists until up.
    Key {
        #[schemars(length(min = 1, max = 5))]
        keys: Vec<String>,
        #[serde(default)]
        state: KeyState,
        /// Tap only. Zero releases immediately.
        #[serde(default)]
        #[schemars(range(max = 10000))]
        duration_ms: u16,
    },
}
fn one() -> u8 {
    1
}

pub enum Step {
    Input(Vec<Input>, Duration),
    SetKeys(Vec<u32>, bool),
    Text(String),
    MoveTo([u32; 2], Duration),
}

fn compile(value: Value, [w, h]: [u32; 2], cursor_duration: u16, held: &[u32]) -> Result<Step> {
    let position = |x, y| {
        ensure!(x < w && y < h, "point outside viewport");
        Ok::<_, anyhow::Error>(Move(x, y))
    };
    let mut events = Vec::new();
    let mut hold = 0;
    match serde_json::from_value::<Action>(value).map_err(|_| anyhow!("invalid action"))? {
        Action::Text { text } => {
            ensure!(
                axial_management::control::valid_text(&text),
                "expected 1–4000 UTF-8 bytes without NUL"
            );
            return Ok(Step::Text(text));
        }
        Action::Move { x, y, duration_ms } => {
            let point = position(x, y)?;
            let duration_ms = duration_ms.unwrap_or(cursor_duration);
            ensure!(duration_ms <= 1000, "duration_ms must be 0 to 1000");
            if duration_ms != 0 {
                return Ok(Step::MoveTo(
                    [x, y],
                    Duration::from_millis(duration_ms.into()),
                ));
            }
            events.push(point);
        }
        Action::Click {
            x,
            y,
            button,
            count,
            duration_ms,
        } => {
            ensure!(
                count == 1 || duration_ms == 0,
                "only single clicks can be held"
            );
            hold = duration_ms;
            ensure!((1..=2).contains(&count), "count must be 1 or 2");
            let code = button as u16;
            events.push(position(x, y)?);
            if count == 2 {
                events.extend([Button(code, true), Button(code, false)]);
            }
            events.push(Button(code, true));
        }
        Action::Drag { path } => {
            ensure!(
                (2..=100).contains(&path.len()),
                "drag requires 2 to 100 points"
            );
            let [x, y] = path[0];
            events.extend([position(x, y)?, Button(272, true)]);
            for &[x, y] in &path[1..] {
                events.push(position(x, y)?);
            }
        }
        Action::Scroll { x, y, dx, dy } => {
            ensure!(
                dx.unsigned_abs() <= 1000 && dy.unsigned_abs() <= 1000,
                "scroll exceeds 1000 steps"
            );
            events.extend([position(x, y)?, Scroll(dx, dy)]);
        }
        Action::Key {
            keys,
            state,
            duration_ms,
        } => {
            hold = duration_ms;
            ensure!((1..=5).contains(&keys.len()), "expected a key chord");
            let mut codes = Vec::new();
            let mut ordinary = false;
            for key in keys {
                let code = match key.to_ascii_lowercase().as_str() {
                    "ctrl" => 29,
                    "alt" => 56,
                    "shift" => 42,
                    "super" => 125,
                    _ => {
                        let code = named_key(&key).map_err(|_| anyhow!("unknown Axial key"))?;
                        if code >= 767
                            || matches!(code, 29 | 97 | 56 | 100 | 42 | 54 | 125 | 126)
                            || ordinary
                        {
                            bail!("use Ctrl, Alt, Shift or Super and one ordinary key");
                        }
                        ordinary = true;
                        code
                    }
                };
                ensure!(!codes.contains(&code), "duplicate key");
                codes.push(code);
            }
            ensure!(
                state == KeyState::Tap || hold == 0,
                "duration_ms is for taps only"
            );
            if state == KeyState::Up {
                ensure!(codes.iter().all(|k| held.contains(k)), "key is not held");
                codes.reverse();
                return Ok(Step::SetKeys(codes, false));
            }
            ensure!(codes.iter().all(|k| !held.contains(k)), "key already held");
            if state == KeyState::Down {
                return Ok(Step::SetKeys(codes, true));
            }
            events.extend(codes.into_iter().map(|k| Key(k, true)));
        }
    }
    ensure!(hold <= 10_000, "hold duration_ms must be 0 to 10000");
    Ok(Step::Input(events, Duration::from_millis(hold.into())))
}

// Simulate the same transitions that are committed after successful sends.
// A rejected batch changes neither the Seat nor its persistent pressed keys.
impl Step {
    fn update_keys(&self, held: &mut Vec<u32>) {
        match self {
            Self::SetKeys(keys, true) => held.extend(keys),
            Self::SetKeys(keys, false) => held.retain(|k| !keys.contains(k)),
            _ => {}
        }
    }
}

pub fn plan(
    args: Value,
    size: Option<[u32; 2]>,
    cursor_duration: u16,
    held: &[u32],
) -> Result<(String, Vec<Step>), (usize, anyhow::Error)> {
    let Act {
        observation_id,
        actions,
    } = serde_json::from_value(args).map_err(|e| (0, anyhow::Error::from(e)))?;
    let size = size.ok_or_else(|| (0, anyhow!("no work viewport")))?;
    if !(1..=16).contains(&actions.len()) {
        return Err((0, anyhow!("expected 1 to 16 actions")));
    }
    let mut held = held.to_vec();
    let mut steps = Vec::new();
    for (i, action) in actions.into_iter().enumerate() {
        let step = compile(action, size, cursor_duration, &held).map_err(|e| (i, e))?;
        step.update_keys(&mut held);
        steps.push(step);
    }
    Ok((observation_id, steps))
}

pub fn error(completed: usize, failed_index: usize, reason: impl ToString) -> Reply {
    Reply::structured_error(
        json!({"completed":completed,"failed_index":failed_index,"reason":reason.to_string()}),
    )
}

pub async fn run(
    seat: &mut Seat,
    steps: Vec<Step>,
    held: &mut Vec<u32>,
    mut reply: oneshot::Sender<Reply>,
) -> ControlFlow<()> {
    for (i, step) in steps.iter().enumerate() {
        if reply.is_closed() {
            break;
        }
        let hold = match step {
            Step::Input(_, hold) => *hold,
            _ => Duration::ZERO,
        };
        match timeout(Duration::from_secs(3) + hold, send(seat, step, &mut reply)).await {
            Ok(Ok(())) => step.update_keys(held),
            Ok(Err(e)) => {
                let rejected = matches!(step, Step::Text(_)) && !e.is::<std::io::Error>();
                let _ = reply.send(error(i, i, e));
                if rejected && held.is_empty() {
                    return Continue(());
                }
                return Break(());
            }
            Err(_) => {
                let _ = reply.send(error(i, i, "input timed out"));
                return Break(());
            }
        }
    }
    let result = Reply::structured(json!({"completed":steps.len()}));
    if reply.send(result).is_err() && !held.is_empty() {
        // A cancelled caller may never send the matching key-up.
        return Break(());
    }
    Continue(())
}

// Finish an action and a cancellation through the same release path.
// On any I/O failure the owner closes the Seat, letting Core release it.
async fn send(seat: &mut Seat, step: &Step, reply: &mut oneshot::Sender<Reply>) -> Result<()> {
    let (events, hold) = match step {
        Step::Input(events, hold) => (events, *hold),
        Step::SetKeys(codes, down) => {
            for &code in codes {
                seat.input(Key(code, *down)).await?;
            }
            return Ok(());
        }
        Step::Text(text) => return seat.text(text).await,
        Step::MoveTo(to, duration) => {
            let (to, duration) = (*to, *duration);
            let from = seat.info().await?.pointer;
            let start = Instant::now();
            let interval = Duration::from_secs_f64(1. / 60.);
            let mut previous = from;
            let from = from.map(f64::floor);
            loop {
                let next = start
                    + interval * (1 + (start.elapsed().as_nanos() / interval.as_nanos()) as u32);
                sleep_until(next.min(start + duration)).await;
                if reply.is_closed() {
                    return Ok(());
                }
                let elapsed = start.elapsed();
                let point = if elapsed >= duration {
                    to
                } else {
                    let t = elapsed.div_duration_f64(duration);
                    // Smoothstep starts and ends at zero speed without overshoot.
                    let t = t * t * (3. - 2. * t);
                    [0, 1].map(|i| (from[i] + (f64::from(to[i]) - from[i]) * t).round() as u32)
                };
                if previous != point.map(f64::from) {
                    seat.input(Move(point[0], point[1])).await?;
                    previous = point.map(f64::from);
                }
                if elapsed >= duration {
                    return Ok(());
                }
            }
        }
    };
    let mut releases = Vec::new();
    for &event in events {
        if reply.is_closed() {
            break;
        }
        seat.input(event).await?;
        match event {
            Key(k, true) => releases.push(Key(k, false)),
            Button(b, true) => releases.push(Button(b, false)),
            Button(_, false) => {
                releases.pop();
            }
            _ => {}
        }
    }
    if !hold.is_zero() {
        tokio::select! {
            _ = tokio::time::sleep(hold) => {},
            _ = reply.closed() => {},
        }
    }
    for release in releases.into_iter().rev() {
        seat.input(release).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_duration_overrides_apply_to_one_action_only() {
        let batch = json!({
            "observation_id": "1",
            "actions": [
                {"op":"move","x":1,"y":1,"duration_ms":0},
                {"op":"move","x":2,"y":2,"duration_ms":300},
                {"op":"move","x":3,"y":3},
            ],
        });
        let (_, steps) = plan(batch, Some([20, 10]), 200, &[]).expect("valid moves");
        assert!(matches!(
            steps.as_slice(),
            [Step::Input(events, _), Step::MoveTo(_, explicit), Step::MoveTo(_, default)]
                if matches!(events.as_slice(), [Move(1, 1)])
                    && explicit.as_millis() == 300 && default.as_millis() == 200
        ));
    }

    #[test]
    fn validates_persistent_keys_in_batch_order() {
        let chord = |state| json!({"op":"key", "keys":["Ctrl"], "state":state});
        let batch = json!({
            "observation_id": "1",
            "actions": [chord("up"), chord("down"), chord("down")],
        });
        assert!(matches!(plan(batch, Some([20, 10]), 0, &[29]), Err((2, _))));
    }

    #[test]
    fn rejects_the_entire_batch_before_a_bad_drag_or_chord() {
        for bad in [
            json!({"op":"move","x":1,"y":2,"duration_ms":1001}),
            json!({"op":"text","text":"a\0b"}),
            json!({"op":"text","text":"界".repeat(1334)}),
            json!({"op":"drag","path":[[0,0],[19,9],[20,9]]}),
            json!({"op":"key","keys":["Ctrl","LeftCtrl","A"]}),
            json!({"op":"key","keys":["Shift","Shift","A"]}),
            json!({"op":"key","keys":["A","B"]}),
            json!({"op":"key","keys":["A"],"state":"up"}),
            json!({"op":"key","keys":["A"],"state":"down","duration_ms":1}),
            json!({"op":"key","keys":["A"],"duration_ms":10001}),
            json!({"op":"click","x":1,"y":2,"count":2,"duration_ms":100}),
            json!({"op":"move","x":0,"y":0,"command":"detach"}),
            json!({"op":"scroll","x":0,"y":0,"dx":-32768,"dy":0}),
        ] {
            let batch = json!({
                "observation_id": "1",
                "actions": [{"op":"click","x":19,"y":9}, bad],
            });
            assert!(matches!(plan(batch, Some([20, 10]), 0, &[]), Err((1, _))));
        }
    }
}
