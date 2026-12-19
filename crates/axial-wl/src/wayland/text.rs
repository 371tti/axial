// Smithay owns text-input state while an input method is connected. Without
// an input method it discards requests, so handle enable/commit locally.
use super::{ProtocolState, Seat, WaylandControl, WlSurface};
use smithay::{
    reexports::{
        wayland_protocols::wp::text_input::zv3::server::{
            zwp_text_input_manager_v3::{self as manager, ZwpTextInputManagerV3 as Manager},
            zwp_text_input_v3::{self as text, ZwpTextInputV3 as Text},
        },
        wayland_protocols_misc::zwp_input_method_v2::server::{
            zwp_input_method_keyboard_grab_v2::ZwpInputMethodKeyboardGrabV2 as Grab,
            zwp_input_method_manager_v2::{self as methods, ZwpInputMethodManagerV2 as Methods},
            zwp_input_method_v2::{self as method, ZwpInputMethodV2 as Method},
            zwp_input_popup_surface_v2::ZwpInputPopupSurfaceV2 as Popup,
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId,
            delegate_dispatch, delegate_global_dispatch,
        },
    },
    wayland::{
        input_method::{
            InputMethodKeyboardUserData, InputMethodManagerGlobalData,
            InputMethodManagerState as IM, InputMethodPopupSurfaceUserData, InputMethodUserData,
        },
        text_input::{TextInputManagerState, TextInputSeat, TextInputUserData},
    },
};
type Input = Seat<ProtocolState>;

#[derive(Default)]
pub(super) struct TextState {
    pub with_ime: bool,
    fields: Vec<Field>,
    // An entry blocks direct text while an IME edit is pending or a preedit is visible.
    edits: std::collections::HashMap<Input, ImeEdit>,
}
#[derive(Default)]
struct ImeEdit {
    pending_preedit: bool,
}
struct Field {
    seat: Input,
    resource: Text,
    focus: Option<WlSurface>,
    serial: u32,
    enabled: bool,
    pending: Option<bool>,
}

impl Field {
    fn focus(&mut self, surface: Option<&WlSurface>) {
        if let Some(old) = self.focus.take() {
            self.resource.leave(&old);
        }
        self.enabled = false;
        self.pending = None;
        if let Some(surface) = surface.filter(|s| s.id().same_client_as(&self.resource.id())) {
            self.resource.enter(surface);
            self.focus = Some(surface.clone());
        }
    }
}
impl TextState {
    pub fn focus(&mut self, seat: &Input, surface: Option<&WlSurface>) {
        self.edits.remove(seat);
        for field in self.fields.iter_mut().filter(|f| &f.seat == seat) {
            field.focus(surface);
        }
    }
}

impl WaylandControl {
    pub fn commit_text(&self, text: String) -> Result<(), &'static str> {
        let seat = &self.inputs[self.selected];
        let missing = "no enabled text-input-v3 at keyboard focus";
        let focus = self
            .keyboard_focus()
            .filter(|s| s.is_alive() && self.state.destination(s, seat).is_some())
            .ok_or(missing)?;
        let state = &self.state.text;
        if state.edits.contains_key(seat) {
            return Err("input method is composing");
        }
        if state.with_ime {
            let handle = seat.text_input();
            let mut sent = false;
            handle.with_active_text_input(|field, surface| {
                if *surface == focus && field.is_alive() {
                    field.commit_string(Some(text.clone()));
                    sent = true;
                }
            });
            if !sent {
                return Err(missing);
            }
            handle.done(false);
        } else {
            let field = state
                .fields
                .iter()
                .find(|f| &f.seat == seat && f.enabled && f.focus.as_ref() == Some(&focus))
                .ok_or(missing)?;
            field.resource.commit_string(Some(text));
            field.resource.done(field.serial);
        }
        Ok(())
    }
}

delegate_global_dispatch!(ProtocolState: [Manager: ()] => TextInputManagerState);
delegate_dispatch!(ProtocolState: [Text: TextInputUserData] => TextInputManagerState);
impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &Manager,
        req: manager::Request,
        data: &(),
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if state.text.with_ime {
            return <TextInputManagerState as Dispatch<_, _, Self>>::request(
                state, client, manager, req, data, display, init,
            );
        }
        if let manager::Request::GetTextInput { id, seat } = req {
            let seat = Input::from_resource(&seat).expect("live seat");
            let focus = seat
                .get_keyboard()
                .and_then(|k| k.current_focus())
                .filter(|t| state.destination(&t.0, &seat).is_some());
            let mut field = Field {
                seat,
                resource: init.init(id, ()),
                focus: None,
                serial: 0,
                enabled: false,
                pending: None,
            };
            field.focus(focus.as_ref().map(|t| &t.0));
            state.text.fields.push(field);
        }
    }
}
impl Dispatch<Text, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &Text,
        req: text::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let fields = &mut state.text.fields;
        let field = fields
            .iter_mut()
            .find(|f| &f.resource == resource)
            .expect("live text input");
        match req {
            text::Request::Enable if field.focus.is_some() => field.pending = Some(true),
            text::Request::Disable => field.pending = Some(false),
            text::Request::Commit => {
                field.serial = field.serial.wrapping_add(1);
                if let Some(enabled) = field.pending.take() {
                    field.enabled = enabled;
                    if enabled {
                        let seat = field.seat.clone();
                        for old in fields
                            .iter_mut()
                            .filter(|f| f.seat == seat && &f.resource != resource)
                        {
                            old.enabled = false;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, resource: &Text, _: &()) {
        state.text.fields.retain(|f| &f.resource != resource);
    }
}

// Track the composition without retaining the IME's text. A keyboard grab
// alone does not tell whether the IME has a preedit.
delegate_global_dispatch!(ProtocolState: [Methods: InputMethodManagerGlobalData] => IM);
delegate_dispatch!(ProtocolState: [Grab: InputMethodKeyboardUserData<Self>] => IM);
delegate_dispatch!(ProtocolState: [Popup: InputMethodPopupSurfaceUserData] => IM);
impl Dispatch<Methods, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &Methods,
        req: methods::Request,
        data: &(),
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let methods::Request::GetInputMethod { ref seat, .. } = req {
            state.register_ime_device::<Method>(client, seat);
        }
        <IM as Dispatch<_, _, Self>>::request(state, client, manager, req, data, display, init);
    }
}
impl Dispatch<Method, InputMethodUserData<Self>> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        object: &Method,
        req: method::Request,
        data: &InputMethodUserData<Self>,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let Some(seat) = state.ime_devices.get(&object.id()) {
            match &req {
                method::Request::SetPreeditString { text, .. } => {
                    state
                        .text
                        .edits
                        .entry(seat.clone())
                        .or_default()
                        .pending_preedit = !text.is_empty();
                }
                method::Request::CommitString { .. }
                | method::Request::DeleteSurroundingText { .. } => {
                    state.text.edits.entry(seat.clone()).or_default();
                }
                // Each commit replaces the preedit, even without an explicit clear.
                method::Request::Commit { .. } => {
                    if let Some(edit) = state.text.edits.get_mut(seat)
                        && !std::mem::take(&mut edit.pending_preedit)
                    {
                        state.text.edits.remove(seat);
                    }
                }
                _ => {}
            }
        }
        <IM as Dispatch<_, _, Self>>::request(state, client, object, req, data, display, init);
    }
    fn destroyed(
        state: &mut Self,
        client: ClientId,
        object: &Method,
        data: &InputMethodUserData<Self>,
    ) {
        if let Some(seat) = state.ime_devices.remove(&object.id()) {
            state.text.edits.remove(&seat);
        }
        <IM as Dispatch<_, _, Self>>::destroyed(state, client, object, data);
    }
}
