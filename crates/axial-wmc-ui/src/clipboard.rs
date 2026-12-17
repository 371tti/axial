//! An exclusive overlay must own its selection. A helper window cannot gain focus.
use super::*;
use smithay_client_toolkit::data_device_manager::data_offer::receive;
use std::{
    fs::File,
    io::{Read, Write},
    sync::Mutex,
};
use wayland_client::{
    Dispatch, Proxy, delegate_noop, event_created_child,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::{self, WlDataSource},
    },
};

const TEXT: [&str; 3] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

pub struct Clipboard {
    pub manager: WlDataDeviceManager,
    pub device: Option<WlDataDevice>,
    offer: Option<WlDataOffer>,
    qh: QueueHandle<App>,
    paste: channel::Sender<(Line, io::Result<String>)>,
    pub serial: u32,
}

impl Clipboard {
    pub fn new(
        manager: WlDataDeviceManager,
        qh: QueueHandle<App>,
        events: &EventLoop<'_, App>,
    ) -> Self {
        let (paste, rx) = channel::channel::<(Line, io::Result<String>)>();
        events
            .handle()
            .insert_source(rx, |event, _, app| {
                if let channel::Event::Msg((before, result)) = event
                    && !app.pending
                    && app.editor.line == before
                {
                    match result {
                        Ok(text) => {
                            app.cycling = None;
                            app.editor
                                .replace(before.selection(), &text.replace(char::is_control, " "));
                            app.ipc_error = None;
                        }
                        Err(e) => app.ipc_error = Some(e.to_string()),
                    }
                    app.dirty = true;
                }
            })
            .expect("register clipboard channel");
        Self {
            manager,
            device: None,
            offer: None,
            qh,
            paste,
            serial: 0,
        }
    }

    pub fn copy(&self, text: &str) {
        let source = self.manager.create_data_source(&self.qh, text.to_owned());
        for mime in TEXT {
            source.offer(mime.to_owned());
        }
        self.device
            .as_ref()
            .expect("the clipboard device must exist before copying a selection")
            .set_selection(Some(&source), self.serial);
    }

    pub fn paste(&self, before: Line) -> io::Result<()> {
        let Some(offer) = &self.offer else {
            return Ok(());
        };
        let types = offer
            .data::<MimeTypes>()
            .expect("clipboard offers must carry MIME type data")
            .lock()
            .expect("clipboard MIME type lock must not be poisoned");
        let Some(mime) = TEXT
            .iter()
            .find(|m| types.iter().any(|t| t.eq_ignore_ascii_case(m)))
        else {
            return Ok(());
        };
        let mut pipe = receive(offer, mime.to_string())?;
        let sender = self.paste.clone();
        thread::spawn(move || {
            let mut text = String::new();
            let result = pipe
                .by_ref()
                .take(65537)
                .read_to_string(&mut text)
                .and_then(|len| {
                    if len > 65536 {
                        Err(io::Error::other("Clipboard text exceeds 64 KiB"))
                    } else {
                        Ok(text)
                    }
                });
            let _ = sender.send((before, result));
        });
        Ok(())
    }
}

type MimeTypes = Mutex<Vec<String>>;
delegate_noop!(App: ignore WlDataDeviceManager);

impl Dispatch<WlDataDevice, ()> for App {
    event_created_child!(App, WlDataDevice, [0 => (WlDataOffer, MimeTypes::default())]);
    fn event(
        app: &mut App,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Selection { id } => {
                if let Some(old) = std::mem::replace(&mut app.clipboard.offer, id) {
                    old.destroy();
                }
            }
            wl_data_device::Event::Enter {
                id: Some(offer), ..
            } => offer.destroy(),
            _ => {}
        }
    }
}

impl Dispatch<WlDataOffer, MimeTypes> for App {
    fn event(
        _: &mut App,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        types: &MimeTypes,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            types
                .lock()
                .expect("clipboard MIME type lock must not be poisoned")
                .push(mime_type);
        }
    }
}

impl Dispatch<WlDataSource, String> for App {
    fn event(
        _: &mut App,
        source: &WlDataSource,
        event: wl_data_source::Event,
        text: &String,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { fd, .. } => {
                let text = text.clone();
                thread::spawn(move || {
                    if let Err(e) = File::from(fd).write_all(text.as_bytes()) {
                        eprintln!("axial-wmc: clipboard write: {e}");
                    }
                });
            }
            wl_data_source::Event::Cancelled => source.destroy(),
            _ => {}
        }
    }
}
