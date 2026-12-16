mod animation;
mod bindings;
mod geometry;
mod keys;
mod management;
mod media;
mod navigation;

use axial_management::Rect;
use bindings::{Bindings, Command, KeyAction, Mode};
use geometry::{GridMotion, Resize, Viewport};
use std::collections::BTreeMap;
use std::{ffi::OsString, time::Instant};

use axial_core::{
    Action, Camera, ConfigureRequest, DesktopView, Event, FADE_SHADER, GRID_SHADER,
    InputDisposition, Layout, LayoutItem, ShaderSource, WindowId, WindowManager, WmResponse,
};

pub const DEFAULT_GRID: [u32; 2] = [120, 135];
const LEFT: u32 = 0x110;

pub use animation::AnimationConfig;
pub use bindings::Shortcuts;

struct Window {
    id: WindowId,
    rect: Rect,
    key_edges: [i8; 2],
    minimized: bool,
    maximized: bool,
    fullscreen: bool,
    restore: Option<Rect>,
    motion: Option<animation::WindowMotion>,
}

impl Window {
    fn new(id: WindowId, rect: Rect) -> Self {
        Self {
            id,
            rect,
            // The first map and restoring from minimize share the same transition.
            key_edges: [0; 2],
            minimized: true,
            maximized: false,
            fullscreen: false,
            restore: None,
            motion: None,
        }
    }

    fn fills(&self) -> bool {
        self.maximized || self.fullscreen
    }
}

/// Only client-initiated XDG moves/resizes depend on a button grab.
#[derive(Clone, Copy)]
struct ClientDrag {
    button: u32,
    last: [f64; 2],
}

#[derive(Default)]
struct Gesture {
    motion: GridMotion,
    target: Option<WindowId>,
    resize: Option<Resize>,
}

pub struct AxialWm {
    // Placement and stacking order (back to front) have one owner.
    windows: Vec<Window>,
    views: BTreeMap<usize, Viewport>,
    animation: AnimationConfig,
    bindings: Bindings,
    terminal: Vec<OsString>,
    media: media::MediaControls,
    grid: [u32; 2],
    gesture: Gesture,
    drag: Option<ClientDrag>,
}

impl AxialWm {
    pub fn new(
        shortcuts: Shortcuts,
        grid: [u32; 2],
        terminal: Vec<String>,
        animation: AnimationConfig,
    ) -> Result<Self, String> {
        animation.validate()?;
        if !grid.iter().all(|&n| n > 0 && n <= i32::MAX as u32) {
            return Err("grid needs two positive dimensions no greater than 2147483647".into());
        }
        if terminal.first().is_none_or(|arg| arg.trim().is_empty())
            || terminal.iter().any(|arg| arg.contains('\0'))
        {
            return Err("terminal needs an executable followed by optional arguments".into());
        }
        Ok(Self {
            windows: Vec::new(),
            views: BTreeMap::new(),
            animation,
            bindings: Bindings::new(shortcuts)?,
            media: Default::default(),
            terminal: terminal.into_iter().map(Into::into).collect(),
            grid,
            gesture: Gesture::default(),
            drag: None,
        })
    }

    fn custom(&mut self, action: KeyAction, actions: &mut Vec<Action>) {
        match action {
            KeyAction::Media(key) => self.media.send(key),
            KeyAction::Launch(argv) => {
                actions.push(Action::Launch(argv.into_iter().map(Into::into).collect()))
            }
        }
    }

    fn window(&mut self, id: WindowId) -> &mut Window {
        self.windows
            .iter_mut()
            .find(|w| w.id == id)
            .expect("live WM window")
    }

    fn start_window(&mut self, id: WindowId, actions: &mut Vec<Action>) {
        let config = self.animation;
        self.window(id).retarget(config, Instant::now());
        actions.push(Action::Redraw);
    }

    fn raise(&mut self, id: WindowId, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        // Keep transient children above their parent, including cross-client dialogs.
        let mut children = std::collections::HashMap::<_, Vec<_>>::new();
        for w in &self.windows {
            if !w.minimized
                && let Some((parent, modal)) = desktop.parent(w.id)
                && desktop.window(w.id).is_some_and(|v| v.mapped)
            {
                children.entry(parent).or_default().push((w.id, modal));
            }
        }
        if !children.contains_key(&id) {
            let index = self.windows.iter().position(|w| w.id == id).unwrap();
            if index + 1 != self.windows.len() {
                self.windows[index..].rotate_left(1);
                actions.push(Action::Redraw);
            }
            actions.push(Action::Focus(Some(id)));
            return;
        }
        let mut focus = id;
        let mut group = vec![id];
        let mut i = 0;
        while i < group.len() {
            let parent = group[i];
            if let Some(kids) = children.remove(&parent) {
                if focus == parent
                    && let Some(&(modal, _)) = kids.iter().rev().find(|(_, modal)| *modal)
                {
                    focus = modal;
                }
                group.extend(kids.into_iter().map(|(child, _)| child));
            }
            i += 1;
        }
        let rank: std::collections::HashMap<_, _> = group
            .into_iter()
            .enumerate()
            .map(|(index, id)| (id, index))
            .collect();
        self.windows.sort_by_key(|w| rank.get(&w.id).copied());
        actions.push(Action::Redraw);
        actions.push(Action::Focus(Some(focus)));
    }

    fn top(&self, desktop: &DesktopView<'_>, minimized: bool) -> Option<WindowId> {
        self.windows
            .iter()
            .rev()
            .find(|w| w.minimized == minimized && desktop.window(w.id).is_some_and(|v| v.mapped))
            .map(|w| w.id)
    }

    fn hide(&mut self, id: WindowId, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        if self.gesture.target == Some(id) {
            self.finish(desktop, actions);
        }
        self.start_window(id, actions);
        self.window(id).minimized = true;
        actions.push(Action::Minimized(id, true));
        if desktop.focused_window.is_none_or(|focused| focused == id) {
            actions.push(Action::Focus(self.top(desktop, false)));
        }
    }

    fn show(&mut self, id: WindowId, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        self.start_window(id, actions);
        self.window(id).minimized = false;
        actions.push(Action::Minimized(id, false));
        self.raise(id, desktop, actions);
    }

    fn focused(&self, desktop: &DesktopView<'_>) -> Option<WindowId> {
        let id = desktop.focused_window?;
        self.windows
            .iter()
            .find(|w| w.id == id && !w.minimized && !w.fills())
            .map(|w| w.id)
    }

    fn start_drag(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        drag: ClientDrag,
        edges: Option<[i8; 2]>,
        actions: &mut Vec<Action>,
    ) {
        if self.drag.is_some() {
            return;
        }
        let window = self.window(id);
        if window.minimized || window.fills() {
            return;
        }
        self.finish(desktop, actions);
        if let Some([x, y]) = edges {
            self.gesture.resize = Some(Resize::new([x, -y]));
            actions.push(resize(id, self.window(id).rect.size(), true));
        }
        self.gesture.target = Some(id);
        self.drag = Some(drag);
        self.raise(id, desktop, actions);
    }

    fn finish(&mut self, desktop: &DesktopView<'_>, actions: &mut Vec<Action>) {
        let gesture = std::mem::take(&mut self.gesture);
        let dragging = self.drag.take().is_some();
        if let (Some(id), Some(r)) = (gesture.target, gesture.resize)
            && (dragging || r.active)
            && desktop.window(id).is_some_and(|w| w.mapped)
        {
            actions.push(resize(id, self.window(id).rect.size(), false));
        }
    }

    fn move_window(&mut self, id: WindowId, delta: [i64; 2], actions: &mut Vec<Action>) -> bool {
        if let Some(rect) = self.window(id).rect.translated(delta) {
            self.start_window(id, actions);
            self.window(id).rect = rect;
            return true;
        }
        false
    }

    fn move_view(
        &mut self,
        desktop: &DesktopView<'_>,
        delta: [i64; 2],
        carry: Option<WindowId>,
        actions: &mut Vec<Action>,
    ) {
        if delta == [0; 2] {
            return;
        }
        let Some(rect) = self.viewport(desktop.viewport).translated(delta) else {
            return;
        };
        if let Some(id) = carry
            && !self.move_window(id, delta, actions)
        {
            return;
        }
        self.start_view(desktop).rect = rect;
        actions.push(Action::Redraw);
    }

    fn resize_motion(
        &mut self,
        desktop: &DesktopView<'_>,
        id: WindowId,
        delta: [f64; 2],
        actions: &mut Vec<Action>,
    ) {
        let rect = self.window(id).rect;
        self.gesture.target = Some(id);
        let state = self.gesture.resize.get_or_insert_default();
        let next = state.motion(
            rect,
            delta,
            self.grid,
            desktop.size_limits(id).unwrap(),
            self.drag.is_none(),
        );
        if next != rect {
            self.start_window(id, actions);
            self.window(id).rect = next;
            actions.push(resize(id, next.size(), true));
        }
    }

    fn relative_motion(
        &mut self,
        mode: Mode,
        desktop: &DesktopView<'_>,
        delta: [f64; 2],
        actions: &mut Vec<Action>,
    ) {
        if delta == [0.; 2] {
            return;
        }
        let delta = [delta[0], -delta[1]].map(|d| d / self.views[&desktop.viewport].scale);
        let focused = self.focused(desktop);
        if mode != Mode::Resize {
            let movement = self.gesture.motion.advance(delta, self.grid);
            self.move_view(
                desktop,
                movement,
                focused.filter(|_| matches!(mode, Mode::Carry | Mode::CarryResize)),
                actions,
            );
        }
        if matches!(mode, Mode::Resize | Mode::CarryResize)
            && let Some(id) = focused
        {
            self.resize_motion(desktop, id, delta, actions);
        }
    }
}

fn resize(id: WindowId, size: [u32; 2], resizing: bool) -> Action {
    Action::Configure(
        id,
        ConfigureRequest {
            size: Some(size),
            resizing: Some(resizing),
            ..Default::default()
        },
    )
}

impl WindowManager for AxialWm {
    fn management_state(&self, desktop: &DesktopView) -> axial_management::State {
        self.snapshot(desktop)
    }

    fn apply_plan(&mut self, desktop: &DesktopView, plan: &axial_management::Plan) -> Vec<Action> {
        self.apply(desktop, plan)
    }

    fn set_viewport(&mut self, id: usize, rect: Rect) {
        self.views.insert(id, Viewport::new(rect, self.grid));
    }

    fn remove_viewport(&mut self, id: usize) {
        self.views.remove(&id);
    }

    fn viewport(&self, id: usize) -> Rect {
        self.views[&id].rect
    }

    fn camera(&self, id: usize) -> Camera {
        self.views[&id].camera()
    }

    fn can_switch_viewport(&self) -> bool {
        !self.bindings.mod_held() && self.drag.is_none()
    }

    fn shaders(&self) -> &[ShaderSource] {
        &[FADE_SHADER, GRID_SHADER]
    }

    fn update(&mut self, desktop: &DesktopView<'_>, event: Event) -> WmResponse {
        let mut response = WmResponse::default();
        let actions = &mut response.actions;
        if self.drag.is_none()
            && self.gesture.target.is_some()
            && self.gesture.target != desktop.focused_window
        {
            self.finish(desktop, actions);
        }
        let view = self.views[&desktop.viewport];
        match event {
            Event::WindowCreated(id) => self.windows.push(Window::new(id, view.rect)),
            Event::WindowMapped(id) => {
                let size = desktop.window(id).unwrap().size.unwrap();
                let cascade = if desktop.parent(id).is_some() {
                    0
                } else {
                    (self.windows.len() - 1) % 6
                };
                let area =
                    geometry::usable(view.rect, desktop.work_area, self.grid).unwrap_or(view.rect);
                let normal = geometry::initial_rect(
                    area,
                    size,
                    desktop.size_limits(id).unwrap(),
                    self.grid,
                    cascade,
                );
                let window = self.window(id);
                if window.fills() {
                    window.restore = Some(normal);
                } else {
                    window.rect = normal;
                    if size != normal.size() {
                        actions.push(Action::Configure(
                            id,
                            ConfigureRequest {
                                size: Some(normal.size()),
                                ..Default::default()
                            },
                        ));
                    }
                }
                self.show(id, desktop, actions);
            }
            Event::WindowUnmapped(id) | Event::WindowDestroyed(id) => {
                if self.gesture.target == Some(id) {
                    self.finish(desktop, actions);
                }
                if matches!(event, Event::WindowDestroyed(_)) {
                    self.windows.retain(|w| w.id != id);
                } else {
                    *self.window(id) = Window::new(id, view.rect);
                }
                actions.push(Action::Focus(self.top(desktop, false)));
            }
            Event::WindowCloseRequested(id) => actions.push(Action::Close(id)),
            Event::WindowMinimizeRequested(id) => {
                if !self.window(id).minimized {
                    self.hide(id, desktop, actions);
                }
            }
            Event::WindowRestoreRequested(id) => {
                if self.window(id).minimized {
                    self.start_window(id, actions);
                    self.window(id).minimized = false;
                    actions.push(Action::Minimized(id, false));
                }
            }
            Event::WindowActivateRequested(id) => {
                self.finish(desktop, actions);
                self.show(id, desktop, actions);
                if !self.window(id).fills() {
                    let area = geometry::usable(view.rect, desktop.work_area, self.grid)
                        .unwrap_or(view.rect);
                    let dest = area.centered_on(self.window(id).rect, self.grid);
                    let offset = [0, 1].map(|i| area.origin()[i] - view.rect.origin()[i]);
                    let [Some(x), Some(y)] = [0, 1].map(|i| dest[i].checked_sub(offset[i])) else {
                        return response;
                    };
                    if let Some(rect) = Rect::new([x, y], view.rect.size()) {
                        self.start_view(desktop).rect = rect;
                    }
                }
            }
            Event::WindowStateRequested {
                window: id,
                maximized,
                fullscreen,
            } => {
                if self.gesture.target == Some(id) {
                    self.finish(desktop, actions);
                }
                self.start_window(id, actions);
                let grid = self.grid;
                let window = self.window(id);
                let old = (window.maximized, window.fullscreen);
                window.maximized = maximized.unwrap_or(window.maximized);
                window.fullscreen = fullscreen.unwrap_or(window.fullscreen);
                if window.fills() {
                    if old.1 != window.fullscreen || old == (false, false) {
                        window.restore.get_or_insert(window.rect);
                        let [w, h] = desktop.output_size;
                        let area = if window.fullscreen {
                            [0, 0, w as i32, h as i32]
                        } else {
                            desktop.work_area
                        };
                        window.rect = geometry::usable(view.rect, area, grid).unwrap_or(view.rect);
                    }
                } else if let Some(rect) = window.restore.take() {
                    window.rect = rect;
                }
                let size = Some(window.rect.size());
                actions.push(Action::Configure(
                    id,
                    ConfigureRequest {
                        size,
                        maximized,
                        fullscreen,
                        resizing: None,
                    },
                ));
            }
            Event::WindowMoveRequest {
                window,
                button,
                pointer,
            } => {
                self.start_drag(
                    desktop,
                    window,
                    ClientDrag {
                        button,
                        last: pointer,
                    },
                    None,
                    actions,
                );
            }
            Event::WindowResizeRequest {
                window,
                button,
                pointer,
                edges,
            } => {
                self.start_drag(
                    desktop,
                    window,
                    ClientDrag {
                        button,
                        last: pointer,
                    },
                    Some(edges),
                    actions,
                );
            }
            Event::KeyboardKey {
                repeat,
                key,
                pressed,
                grabbed,
            } => {
                let before = self.bindings.mode();
                let mod_before = self.bindings.mod_held();
                let (input, command) = self.bindings.key(key, pressed, grabbed);
                response.input = if input == InputDisposition::Consume
                    && command.as_ref().is_some_and(Command::repeatable)
                {
                    InputDisposition::Repeat
                } else if repeat {
                    return response;
                } else {
                    input
                };
                let after = self.bindings.mode();
                let held = self.bindings.mod_held();
                if mod_before && !held {
                    for w in &mut self.windows {
                        w.key_edges = [0; 2];
                    }
                }
                if held != mod_before {
                    let scale = if held { self.animation.mod_zoom } else { 1. };
                    self.start_view(desktop)
                        .zoom_at(desktop.pointer_position, scale);
                    actions.push(Action::Redraw);
                }
                // A modifier change ends the current grid gesture. Keeping a
                // resize accumulator alive while the same keys switch to pan
                // can otherwise resume it against a later focus/size.
                if self.drag.is_none() && before != after {
                    self.finish(desktop, actions);
                }
                match command {
                    Some(Command::Custom(action)) => self.custom(action, actions),
                    Some(Command::Management(mode)) => {
                        self.finish(desktop, actions);
                        actions.push(Action::Management(mode));
                    }
                    Some(Command::Screenshot) => actions.push(Action::Screenshot),
                    Some(Command::Terminal) => actions.push(Action::Launch(self.terminal.clone())),
                    Some(Command::Close) => {
                        if let Some(id) = desktop.focused_window {
                            actions.push(Action::Close(id));
                        }
                    }
                    Some(Command::Minimize) => {
                        if let Some(id) = desktop.focused_window {
                            self.hide(id, desktop, actions);
                        }
                    }
                    Some(Command::Restore) => {
                        if let Some(id) = self.top(desktop, true) {
                            self.show(id, desktop, actions);
                        }
                    }
                    Some(Command::ResetView) => {
                        self.finish(desktop, actions);
                        let reset = Viewport::new(
                            Rect::new([0; 2], desktop.output_size).unwrap(),
                            self.grid,
                        );
                        self.start_view(desktop).rect = reset.rect;
                        actions.push(Action::Redraw);
                    }
                    Some(Command::Step(mode, axis, direction, shifted)) => {
                        self.step(mode, desktop, axis, direction, shifted, actions);
                    }
                    None => {}
                }
            }
            Event::PointerMotion {
                position,
                delta,
                grabbed,
            } => {
                if let Some(drag) = self.drag {
                    if grabbed {
                        let world = [
                            (position[0] - drag.last[0]) / view.scale,
                            (drag.last[1] - position[1]) / view.scale,
                        ];
                        self.drag = Some(ClientDrag {
                            last: position,
                            ..drag
                        });
                        let id = self.gesture.target.unwrap();
                        if self.gesture.resize.is_some() {
                            self.resize_motion(desktop, id, world, actions);
                        } else {
                            let movement = self.gesture.motion.advance(world, self.grid);
                            if movement != [0; 2] {
                                self.move_window(id, movement, actions);
                            }
                        }
                        response.input = InputDisposition::Consume;
                    } else {
                        self.finish(desktop, actions);
                    }
                } else if !grabbed && let Some(mode) = self.bindings.mode() {
                    if let Some(delta) = delta {
                        self.relative_motion(mode, desktop, delta, actions);
                    }
                    response.input = InputDisposition::Consume;
                }
            }
            Event::PointerButton {
                button,
                pressed,
                grabbed,
                window,
            } => {
                if !pressed && self.drag.is_some_and(|d| d.button == button) {
                    self.finish(desktop, actions);
                    response.input = InputDisposition::Consume;
                } else if !grabbed
                    && pressed
                    && let Some(action) = self.bindings.button(button)
                {
                    self.custom(action, actions);
                    response.input = InputDisposition::Consume;
                } else if !grabbed && self.bindings.mode().is_some() {
                    response.input = InputDisposition::Consume;
                } else if !grabbed
                    && pressed
                    && button == LEFT
                    && let Some(id) = window
                {
                    self.raise(id, desktop, actions);
                }
            }
            Event::PointerAxis {
                vertical,
                grabbed: false,
                ..
            } if self.bindings.zoom() => {
                if self.drag.is_none() && vertical != 0. {
                    let scale = (view.scale * (-vertical * 0.01).exp()).clamp(0.05, 20.);
                    if scale != view.scale {
                        self.start_view(desktop)
                            .zoom_at(desktop.pointer_position, scale);
                        actions.push(Action::Redraw);
                    }
                }
                response.input = InputDisposition::Consume;
            }
            _ => {}
        }
        response
    }

    fn layout(&self, desktop: &DesktopView<'_>, now: Instant) -> Layout {
        let view = self.views[&desktop.viewport];
        let (camera, guides, mut next_frame) = view.at(self.animation, now);
        let mut items = Vec::with_capacity(self.windows.len() + if guides > 0. { 5 } else { 0 });
        if guides > 0. && self.animation.grid_opacity > 0. {
            items.push(self.grid_guide(camera, desktop.output_size, guides));
        }
        for window in &self.windows {
            if let Some((placement, active)) = window.layout(desktop, camera, self.animation, now) {
                items.push(LayoutItem::Window(placement));
                next_frame |= active;
            }
        }
        if guides > 0. {
            let opacity = (self.animation.grid_opacity + 0.28).min(1.) * guides;
            animation::viewport_frame(
                view.normal(),
                camera,
                desktop.output_size,
                opacity,
                &mut items,
            );
        }
        Layout {
            overview: (guides > 0.).then_some(camera),
            camera: view.camera(),
            render_camera: camera,
            items,
            next_frame,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::{pan, zoom};

    #[test]
    fn zoom_keeps_the_world_point_under_the_cursor_even_far_from_zero() {
        let mut camera = Camera {
            origin: [1 << 60, -(1 << 60)],
            fractional_offset: [0.25, 0.75],
            scale: 1.,
        };
        for _ in 0..10_000 {
            pan(&mut camera, [0.0001, -0.0001]);
        }
        assert_eq!(camera.origin, [(1 << 60) + 1, -(1 << 60) - 1]);
        let point = [(1 << 60) + 400, -(1 << 60) + 200];
        let cursor = camera.screen_position(point, [0.; 2]);
        assert!((cursor[0] - 398.75).abs() < 1e-8);
        assert!((cursor[1] + 200.25).abs() < 1e-8);
        zoom(&mut camera, cursor, 2.75);
        let after = camera.screen_position(point, [0.; 2]);
        for i in 0..2 {
            assert!((cursor[i] - after[i]).abs() < 1e-8);
        }
    }

    #[test]
    fn panning_clamps_only_at_world_limits() {
        let mut camera = Camera {
            origin: [1, -1],
            ..Camera::default()
        };
        pan(&mut camera, [i64::MAX as f64, i64::MIN as f64]);
        assert_eq!(camera.origin, [i64::MAX, i64::MIN]);
    }
}
