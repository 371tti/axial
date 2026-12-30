#![cfg(target_os = "android")]

use anyhow::{Context, Result, bail, ensure};
use axial_rd::{
    android::{access_unit, validate_size},
    protocol::{Control, Login, Open, Reply, Selection, client, receive, send},
};
use jni::{
    Env, EnvUnowned, JValue,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{IntoAuto, JObject, JString},
};
use std::time::Duration;
use tokio::{runtime::Builder, sync::mpsc, time::interval};

enum Command {
    Password(String),
    Input(Control),
    Choose(usize),
}
type Sender = Option<mpsc::Sender<Command>>;
type Inbox = mpsc::Receiver<Command>;

// Session.sender is a private JVM long owned exclusively by these two methods.
// The object's monitor serializes posting with removal when the worker exits.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_axial_rd_Session_post(
    mut jni: EnvUnowned,
    session: JObject,
    kind: i32,
    x: f64,
    y: f64,
    factor: f64,
    text: JString,
) -> bool {
    jni.with_env(|env| -> jni::errors::Result<bool> {
        // SAFETY: the field is installed as Sender below. Kotlin holds the JVM monitor.
        let mut sender =
            unsafe { env.get_rust_field::<_, _, Sender>(&session, jni_str!("sender"))? };
        if kind == 6 {
            // Closing must work even when the input queue is full.
            sender.take();
            return Ok(true);
        }
        let command = match kind {
            0 => Command::Input(Control::Motion { dx: x, dy: y }),
            1 => Command::Input(Control::Button {
                code: x as u16,
                pressed: y != 0.,
            }),
            2 => Command::Input(Control::Key {
                code: x as u16,
                pressed: y != 0.,
            }),
            3 => Command::Input(Control::Wheel {
                x: x as i16,
                y: y as i16,
            }),
            4 => Command::Input(Control::KeyReady(x as u64)),
            5 => Command::Password(text.try_to_string(env)?),
            7 => Command::Choose(x as usize),
            8 => Command::Input(Control::Text(text.try_to_string(env)?)),
            9 => Command::Input(Control::BeginViewport { at: [x, y] }),
            10 => Command::Input(Control::BeginWindow { at: [x, y] }),
            11 => Command::Input(Control::Home),
            12 => Command::Input(Control::Transform {
                delta: [x, y],
                factor,
            }),
            13 => Command::Input(Control::ResizeWindow { delta: [x, y] }),
            14 => Command::Input(Control::EndGesture),
            _ => return Ok(false),
        };
        Ok(sender
            .as_ref()
            .is_some_and(|tx| tx.try_send(command).is_ok()))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_axial_rd_Session_runNative<'a>(
    mut jni: EnvUnowned<'a>,
    session: JObject<'a>,
    host: JString,
    port: i32,
    user: JString,
    viewport: JString,
    width: i32,
    height: i32,
    view_only: bool,
    bitrate: i32,
    fps: i32,
) -> JString<'a> {
    jni.with_env(|env| -> jni::errors::Result<_> {
        let host = host.try_to_string(env)?;
        let user = user.try_to_string(env)?;

        let open = Open {
            target: if viewport.is_null() {
                Selection::Create {
                    width: width as u32,
                    height: height as u32,
                }
            } else {
                Selection::Share(viewport.try_to_string(env)?)
            },
            view_only,
            bitrate: (bitrate != 0).then_some(bitrate as u32),
            fps: (fps != 0).then_some(fps as u32),
            max_q_index: None,
        };
        let (tx, mut inbox) = mpsc::channel(256);
        // SAFETY: one worker per Session, private long field initialized to zero.
        unsafe {
            env.set_rust_field(&session, jni_str!("sender"), Some(tx))?;
        }
        let result = run(env, &session, &mut inbox, &host, port as u16, user, open);
        // SAFETY: only this worker removes its Sender. post is synchronized.
        unsafe {
            env.take_rust_field::<_, _, Sender>(&session, jni_str!("sender"))?;
        }
        match result {
            Err(e) => env.new_string(format!("{e:#}")),
            Ok(()) => Ok(JString::default()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

fn run(
    env: &mut Env,
    session: &JObject,
    inbox: &mut Inbox,
    host: &str,
    port: u16,
    user: String,
    mut open: Open,
) -> Result<()> {
    if env
        .call_method(session, jni_str!("cancelled"), jni_sig!("()Z"), &[])?
        .z()?
    {
        return Ok(());
    }
    if let Selection::Create { width, height } = open.target {
        validate_size([width, height])?;
    }
    let runtime = Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        let (_endpoint, connection) = tokio::select! {
            result = client::connect(host, port) => result?,
            _ = inbox.recv() => return Ok(()),
        };
        let key = env.new_string(client::peer_key(&connection)?)?;
        env.call_method(
            session,
            jni_str!("verify"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&key)],
        )?;
        let password = tokio::select! {
            msg = inbox.recv() => match msg {
                Some(Command::Password(p)) => p,
                None => return Ok(()),
                _ => bail!("expected login"),
            },
            error = connection.closed() => bail!("{error}"),
        };
        let (mut tx, mut rx) = connection.open_bi().await?;
        send(&mut tx, &Login { user, password }).await?;
        let response = tokio::select! {
            reply = client::reply(&mut rx) => reply?,
            _ = inbox.recv() => return Ok(()),
        };
        let Reply::Views(names) = response else {
            bail!("unexpected login response")
        };
        if let Selection::Share(name) = &mut open.target {
            if name.is_empty() {
                let views = env.new_object_array(
                    names.len().try_into()?,
                    jni_str!("java/lang/String"),
                    JObject::null(),
                )?;
                for (index, item) in names.iter().enumerate() {
                    let label = env.new_string(item)?;
                    views.set_element(env, index, label.auto())?;
                }
                env.call_method(
                    session,
                    jni_str!("views"),
                    jni_sig!("([Ljava/lang/String;)V"),
                    &[JValue::Object(&views)],
                )?;
                let index = tokio::select! {
                    msg = inbox.recv() => match msg {
                        Some(Command::Choose(index)) => index,
                        None => return Ok(()),
                        _ => bail!("expected viewport selection"),
                    },
                    error = connection.closed() => bail!("{error}"),
                };
                *name = names.get(index).context("invalid viewport index")?.clone();
            } else {
                ensure!(
                    names.contains(name),
                    "unknown viewport {name}. Available: {}",
                    names.join(", ")
                );
            }
        }
        send(&mut tx, &Some(open)).await?;
        let response = tokio::select! {
            reply = client::reply(&mut rx) => reply?,
            _ = inbox.recv() => return Ok(()),
        };
        let Reply::Opened {
            name,
            width,
            height,
            ..
        } = response
        else {
            bail!("unexpected viewport response")
        };
        let size = [width, height];
        validate_size(size)?;
        let name = env.new_string(name)?;
        env.call_method(
            session,
            jni_str!("opened"),
            jni_sig!("(Ljava/lang/String;II)V"),
            &[
                JValue::Object(&name),
                (width as i32).into(),
                (height as i32).into(),
            ],
        )?;

        let mut video = axial_rd::protocol::video::Receiver::default();
        let mut refresh = interval(Duration::from_secs(1));
        refresh.reset();
        let mut latest = 0;
        // A length-prefixed read cannot restart after select! consumes partial data.
        'stream: loop {
            let status = receive::<Reply>(&mut rx);
            tokio::pin!(status);
            loop {
                tokio::select! {
                    msg = &mut status => match msg? {
                        Reply::TextRejected(reason) => {
                            let reason = env.new_string(reason)?.auto();
                            env.call_method(session, jni_str!("textRejected"), jni_sig!("(Ljava/lang/String;)V"),
                                &[JValue::Object(&reason)])?;
                            break;
                        }
                        Reply::GestureRejected(reason) => {
                            let reason = env.new_string(reason)?.auto();
                            env.call_method(session, jni_str!("gestureRejected"), jni_sig!("(Ljava/lang/String;)V"),
                                &[JValue::Object(&reason)])?;
                            break;
                        }
                        Reply::Error(e) => bail!("server: {e}"),
                        other => bail!("unexpected message: {other:?}"),
                    },
                    msg = inbox.recv() => match msg {
                        Some(Command::Input(control)) => send(&mut tx, &control).await?,
                        None => break 'stream,
                        _ => bail!("unexpected command during streaming"),
                    },
                    _ = refresh.tick() => send(&mut tx, &Control::Refresh(latest)).await?,
                    packet = connection.read_datagram() => {
                        refresh.reset();
                        if let Some((id, data)) = video.push(&packet?)? {
                            let (key, unit) = access_unit(size, &data)?;
                            env.with_local_frame(4, |env| -> jni::errors::Result<()> {
                                let bytes = env.byte_array_from_slice(&unit)?;
                                env.call_method(
                                    session, jni_str!("frame"), jni_sig!("(JZ[B)V"),
                                    &[(id as i64).into(), key.into(), JValue::Object(&bytes)],
                                )?;
                                Ok(())
                            })?;
                            latest = id;
                        }
                    }
                }
            }
        }
        send(&mut tx, &Control::Close).await?;
        tx.finish()?;
        let _ = tokio::time::timeout(Duration::from_secs(1), tx.stopped()).await;
        Ok(())
    })
}
