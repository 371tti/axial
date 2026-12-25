//! Each text field belongs to its client's keyboard. The focused logical Seat
//! owns the conversion, even when a client exposes just one keyboard.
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
        wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId},
    },
    wayland::{
        Dispatch2, GlobalData,
        input_method::{InputMethodHandler, InputMethodUserData, PopupParent, PopupSurface},
    },
};
type Input = Seat<ProtocolState>;

#[derive(Default)]
pub(super) struct TextState {
    fields: Vec<Field>,
    methods: std::collections::HashMap<Input, Ime>,
}

struct Field {
    wire: Input,
    resource: Text,
    focus: Option<(Input, WlSurface)>,
    serial: u32,
    enabled: bool,
    pending: Pending,
}

#[derive(Default)]
struct Pending {
    enable: Option<bool>,
    surrounding: Option<(String, u32, u32)>,
    cause: Option<text::ChangeCause>,
    content: Option<(text::ContentHint, text::ContentPurpose)>,
    cursor: Option<[i32; 4]>,
}

impl Pending {
    fn enabled(enable: bool) -> Self {
        Self {
            enable: Some(enable),
            ..Self::default()
        }
    }
}

struct Ime {
    object: Method,
    popup: Option<PopupSurface>,
    cursor: [i32; 4],
    composing: bool,
    edit: Option<Edit>,
    serial: u32,
    activated: u32,
}

#[derive(Default)]
struct Edit {
    preedit: Option<(String, i32, i32)>,
    commit: Option<String>,
    delete: Option<(u32, u32)>,
}

impl Ime {
    fn reset(&mut self) {
        self.composing = false;
        self.edit = None;
        self.cursor = [0; 4];
    }

    fn position(&self, popup: &mut PopupSurface) {
        let [x, y, w, h] = self.cursor;
        popup.set_text_input_rectangle(x, y, w, h);
    }
}

impl Field {
    fn enter(&mut self, source: &Input, surface: &WlSurface) {
        self.resource.enter(surface);
        self.focus = Some((source.clone(), surface.clone()));
    }

    fn leave(&mut self) {
        if let Some((_, surface)) = self.focus.take()
            && surface.is_alive()
        {
            self.resource.leave(&surface);
        }
        self.enabled = false;
        self.pending = Pending::default();
    }

    fn focused(&self, source: &Input) -> bool {
        self.focus
            .as_ref()
            .is_some_and(|(owner, surface)| owner == source && surface.is_alive())
    }
}

impl TextState {
    // Smithay deactivates the method and sends done on both keyboard
    // enter and leave. Count those events with our own text updates.
    pub(super) fn keyboard_change(&mut self, seat: &Input) {
        if let Some(ime) = self.methods.get_mut(seat) {
            ime.serial = ime.serial.wrapping_add(1);
        }
    }

    pub(super) fn single_wire(&self, client: &Client) -> Option<&Input> {
        let mut wires = self
            .fields
            .iter()
            .filter(|f| f.resource.client().as_ref() == Some(client))
            .map(|f| &f.wire);
        let first = wires.next()?;
        wires.all(|wire| wire == first).then_some(first)
    }

    pub(super) fn enter(&mut self, source: &Input, wire: &Input, surface: &WlSurface) {
        for field in self
            .fields
            .iter_mut()
            .filter(|f| &f.wire == wire && f.resource.id().same_client_as(&surface.id()))
        {
            field.enter(source, surface);
        }
    }

    fn leave(&mut self, source: &Input) -> Option<PopupSurface> {
        for field in &mut self.fields {
            if field
                .focus
                .as_ref()
                .is_some_and(|(owner, _)| owner == source)
            {
                field.leave();
            }
        }
        let ime = self.methods.get_mut(source)?;
        ime.reset();
        let popup = ime.popup.as_mut()?;
        let old = popup.clone();
        popup.set_parent(None);
        Some(old)
    }

    pub(super) fn popup_created(&mut self, popup: &mut PopupSurface) {
        if let Some(ime) = self
            .methods
            .values_mut()
            .find(|ime| ime.object.id().same_client_as(&popup.wl_surface().id()))
        {
            ime.position(popup);
            ime.popup = Some(popup.clone());
        }
    }

    fn active(&self, source: &Input) -> Option<&Field> {
        self.fields.iter().find(|f| f.enabled && f.focused(source))
    }
}

impl WaylandControl {
    pub fn commit_text(&self, text: String) -> Result<(), &'static str> {
        let seat = &self.inputs[self.selected];
        let state = &self.state.text;
        let field = state
            .active(seat)
            .filter(|field| {
                field.focus.as_ref().is_some_and(|(_, surface)| {
                    self.keyboard_focus().as_ref() == Some(surface)
                        && self.state.text_destination(surface, seat).as_ref() == Some(&field.wire)
                })
            })
            .ok_or("no enabled text-input-v3 at keyboard focus")?;
        if state
            .methods
            .get(seat)
            .is_some_and(|ime| ime.composing || ime.edit.is_some())
        {
            return Err("input method is composing");
        }
        field.resource.commit_string(Some(text));
        field.resource.done(field.serial);
        Ok(())
    }
}

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Manager, _>(1, ());
}

bind_global!(Manager);
impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        _: &Manager,
        req: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::GetTextInput { id, seat } = req {
            let wire = Input::from_resource(&seat).expect("live seat");
            let source = state.input_seat(wire.clone(), &client.id());
            let mut field = Field {
                wire,
                resource: init.init(id, ()),
                focus: None,
                serial: 0,
                enabled: false,
                pending: Pending::default(),
            };
            if let Some(target) = source.get_keyboard().and_then(|k| k.current_focus())
                && target.0.id().same_client_as(&field.resource.id())
                && state.text_destination(&target.0, &source).as_ref() == Some(&field.wire)
            {
                field.enter(&source, &target.0);
            }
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
        let field = state
            .text
            .fields
            .iter_mut()
            .find(|f| &f.resource == resource)
            .expect("live text input");
        if matches!(req, text::Request::Commit) {
            field.serial = field.serial.wrapping_add(1);
        }
        let Some((source, surface)) = &field.focus else {
            return;
        };
        let pending = &mut field.pending;
        match req {
            text::Request::Enable => *pending = Pending::enabled(true),
            text::Request::Disable => *pending = Pending::enabled(false),
            text::Request::SetCursorRectangle {
                x,
                y,
                width,
                height,
            } => pending.cursor = Some([x, y, width, height]),
            text::Request::SetSurroundingText {
                text,
                cursor,
                anchor,
            } => {
                if text.len() > 4000
                    || !text.is_char_boundary(cursor as usize)
                    || !text.is_char_boundary(anchor as usize)
                {
                    resource.post_error(0u32, "invalid surrounding text or byte offset");
                    return;
                }
                pending.surrounding = Some((text, cursor as u32, anchor as u32));
            }
            text::Request::SetContentType { hint, purpose } => {
                pending.content = Some((
                    text::ContentHint::from_bits_truncate(hint.into()),
                    purpose
                        .into_result()
                        .unwrap_or(text::ContentPurpose::Normal),
                ))
            }
            text::Request::SetTextChangeCause { cause } => pending.cause = cause.into_result().ok(),
            text::Request::Commit => {
                let update = std::mem::take(pending);
                let source = source.clone();
                let surface = surface.clone();
                if let Some(enable) = update.enable {
                    if !enable && !field.enabled {
                        return;
                    }
                    field.enabled = enable;
                    if enable {
                        for other in &mut state.text.fields {
                            if &other.resource != resource && other.focused(&source) {
                                other.enabled = false;
                            }
                        }
                    }
                } else if !field.enabled {
                    return;
                }
                state.update_method(&source, &surface, update);
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, _: ClientId, resource: &Text, _: &()) {
        let fields = &mut state.text.fields;
        let index = fields
            .iter()
            .position(|f| &f.resource == resource)
            .expect("registered field");
        let field = fields.swap_remove(index);
        if field.enabled
            && let Some((seat, surface)) = field.focus
        {
            state.update_method(&seat, &surface, Pending::enabled(false));
        }
    }
}

impl ProtocolState {
    pub(super) fn switch_text_input(&mut self, source: &Input, surface: &WlSurface) {
        if self.text.active(source).is_some() {
            self.update_method(source, surface, Pending::enabled(false));
        }
        self.leave_text(source);
        self.text.enter(source, source, surface);
    }

    pub(super) fn leave_text(&mut self, seat: &Input) {
        if let Some(popup) = self.text.leave(seat) {
            self.dismiss_popup(popup);
        }
    }

    fn update_method(&mut self, seat: &Input, surface: &WlSurface, update: Pending) {
        let Some(ime) = self.text.methods.get_mut(seat) else {
            return;
        };
        ime.serial = ime.serial.wrapping_add(1);
        if let Some(enable) = update.enable {
            ime.reset();
            if enable {
                ime.activated = ime.serial;
                ime.object.activate();
            } else {
                ime.object.deactivate();
            }
        }
        if update.enable != Some(false) {
            if let Some((text, cursor, anchor)) = update.surrounding {
                ime.object.surrounding_text(text, cursor, anchor);
            }
            if let Some(cause) = update.cause {
                ime.object.text_change_cause(cause);
            }
            if let Some((hint, purpose)) = update.content {
                ime.object.content_type(hint, purpose);
            }
            if let Some(rect) = update.cursor {
                ime.cursor = rect;
            }
        }
        ime.object.done();

        let Some(stored) = ime.popup.as_mut().filter(|p| p.alive()) else {
            return;
        };
        if let Some(enable) = update.enable {
            let mut popup = stored.clone();
            stored.set_parent(None);
            self.dismiss_popup(popup.clone());
            if enable {
                popup.set_parent(Some(PopupParent {
                    surface: surface.clone(),
                    location: self.parent_geometry(surface),
                }));
                self.new_popup(popup);
            }
        } else if update.cursor.is_some() {
            let mut popup = stored.clone();
            ime.position(&mut popup);
            self.popup_repositioned(popup);
        }
    }
}

impl<U> super::forward::Forward<U> for Grab {}
impl<U> super::forward::Forward<U> for Popup {}
impl
    super::forward::Forward<
        super::forward::Bind<smithay::wayland::input_method::InputMethodManagerGlobalData>,
    > for Methods
{
}

// Smithay owns the keyboard grab and popup roles. A private connection has
// exactly one input method, whose protocol object is initialized by Smithay.
impl Dispatch<Methods, GlobalData> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &Methods,
        req: methods::Request,
        data: &GlobalData,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let methods::Request::GetInputMethod { .. } = req else {
            return;
        };
        let source = state.routes[&client.id()].source.clone();
        if state.text.methods.contains_key(&source) {
            if let methods::Request::GetInputMethod { input_method, .. } = req {
                init.init(input_method, ()).unavailable();
            }
            return;
        }
        data.request(state, client, manager, req, display, init);
        let mut object = None;
        display
            .backend_handle()
            .with_all_objects_for(client.id(), |id| {
                if id.interface().name == Method::interface().name {
                    object = Some(id);
                }
            })
            .expect("live input method");
        let object =
            Method::from_id(display, object.expect("registered method")).expect("live method");
        state.text.methods.insert(
            source.clone(),
            Ime {
                object,
                popup: None,
                cursor: [0; 4],
                composing: false,
                edit: None,
                serial: 0,
                activated: 0,
            },
        );
        // If the IME connected late, ask the field to resend its full state
        // (including content purpose) without caching private surrounding text.
        for field in state
            .text
            .fields
            .iter_mut()
            .filter(|f| f.enabled && f.focused(&source))
        {
            let surface = field.focus.as_ref().expect("active field").1.clone();
            field.leave();
            field.enter(&source, &surface);
        }
    }
}

smithay::reexports::wayland_server::delegate_dispatch!(ProtocolState: [Method: ()] => super::Ignore);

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
        let seat = state.routes[&client.id()].source.clone();
        let Some(ime) = state.text.methods.get_mut(&seat) else {
            return;
        };
        match req {
            method::Request::SetPreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                ime.edit.get_or_insert_default().preedit = Some((text, cursor_begin, cursor_end));
            }
            method::Request::CommitString { text } => {
                ime.edit.get_or_insert_default().commit = Some(text);
            }
            method::Request::DeleteSurroundingText {
                before_length,
                after_length,
            } => {
                ime.edit.get_or_insert_default().delete = Some((before_length, after_length));
            }
            method::Request::Commit { serial } => {
                let edit = ime.edit.take().unwrap_or_default();
                // Never apply a late conversion to a different field.
                if serial.wrapping_sub(ime.activated) > ime.serial.wrapping_sub(ime.activated) {
                    return;
                }
                let current = serial == ime.serial;
                if current {
                    ime.composing = edit.preedit.as_ref().is_some_and(|(s, _, _)| !s.is_empty());
                }
                let Some(field) = state.text.active(&seat) else {
                    return;
                };
                if let Some((before, after)) = edit.delete {
                    field.resource.delete_surrounding_text(before, after);
                }
                if let Some(text) = edit.commit {
                    field.resource.commit_string(Some(text));
                }
                if let Some((text, begin, end)) = edit.preedit {
                    field.resource.preedit_string(Some(text), begin, end);
                }
                field.resource.done(if current { field.serial } else { 0 });
            }
            _ => data.request(state, client, object, req, display, init),
        }
    }
    fn destroyed(
        state: &mut Self,
        client: ClientId,
        object: &Method,
        data: &InputMethodUserData<Self>,
    ) {
        if let Some((_, ime)) = state
            .text
            .methods
            .extract_if(|_, ime| &ime.object == object)
            .next()
            && let Some(popup) = ime.popup
        {
            state.dismiss_popup(popup);
        }
        data.destroyed(state, client, object);
    }
}
