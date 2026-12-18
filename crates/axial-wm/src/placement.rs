//! Window placement, stacking and restore state shared by client requests and WMC.
use super::*;
use axial_management::{Plan, State};

pub(super) struct Window {
    pub(super) id: WindowId,
    pub(super) rect: Rect,
    pub(super) minimized: bool,
    fill: Option<Fill>,
    pub(super) motion: Option<animation::WindowMotion>,
}

/// Maximize and fullscreen share one restore rectangle until both are cleared.
#[derive(Clone, Copy)]
struct Fill {
    restore: Rect,
    maximized: bool,
    fullscreen: bool,
}

impl Fill {
    /// Resolve the entire transition before changing the window. A repeated
    /// request keeps its World position even when another seat moved the view.
    fn resolve(
        current: Option<Self>,
        rect: Rect,
        change: &ConfigureRequest,
        full: impl FnOnce() -> Option<Rect>,
    ) -> Option<(Rect, Option<Self>)> {
        let maximized = change
            .maximized
            .unwrap_or_else(|| current.is_some_and(|f| f.maximized));
        let fullscreen = change
            .fullscreen
            .unwrap_or_else(|| current.is_some_and(|f| f.fullscreen));
        let restore = current.map_or(rect, |f| f.restore);
        if !maximized && !fullscreen {
            return Some((restore, None));
        }
        let target = if current.is_some_and(|f| f.fullscreen == fullscreen) {
            rect
        } else {
            full()?
        };
        Some((
            target,
            Some(Self {
                restore,
                maximized,
                fullscreen,
            }),
        ))
    }
}

impl Window {
    pub(super) fn new(id: WindowId, rect: Rect) -> Self {
        Self {
            id,
            rect,
            // The first map and restoring from minimize share the same transition.
            minimized: true,
            fill: None,
            motion: None,
        }
    }

    fn place(
        &mut self,
        rect: Rect,
        request: ConfigureRequest,
        animation: AnimationConfig,
        now: Instant,
    ) -> Action {
        self.retarget(animation, now);
        self.rect = rect;
        self.configure(request)
    }

    pub(super) fn configure(&self, mut request: ConfigureRequest) -> Action {
        request.size = Some(self.rect.size());
        Action::Configure(self.id, request)
    }

    pub(super) fn fullscreen(&self) -> bool {
        self.fill.is_some_and(|f| f.fullscreen)
    }

    pub(super) fn movable(&self) -> bool {
        !self.minimized && self.fill.is_none()
    }

    fn set_minimized(&mut self, minimized: bool, actions: &mut Vec<Action>) {
        self.minimized = minimized;
        actions.push(Action::Minimized(self.id, minimized));
    }
}

fn normal_state() -> ConfigureRequest {
    ConfigureRequest {
        maximized: Some(false),
        fullscreen: Some(false),
        ..resizing(false)
    }
}

impl AxialWm {
    pub(super) fn map_window(
        &mut self,
        id: WindowId,
        desktop: &DesktopView,
        actions: &mut Vec<Action>,
    ) {
        let view = self.viewport(desktop.viewport);
        self.closing.retain(|c| c.window.id != id);
        let size = desktop
            .window(id)
            .expect("mapped window belongs to the desktop")
            .size
            .expect("mapped window has committed geometry");
        let cascade = if desktop.parent(id).is_some() {
            0
        } else {
            (self.windows.len() - 1) % 6
        };
        let grid = self.grid;
        let limits = desktop
            .size_limits(id)
            .expect("mapped window has size limits");
        let normal = geometry::initial_rect(
            view,
            desktop.work_area,
            size,
            limits,
            grid,
            self.initial_size_percent,
            cascade,
        );
        let window = self.window(id);
        // The launch token and final size limits can arrive after
        // an initial maximize request but before the first buffer.
        let target = if let Some(fill) = &mut window.fill {
            fill.restore = normal;
            limits.full(view, grid)
        } else {
            Some(normal)
        };
        window.rect = target.unwrap_or(normal);
        if target.is_none() {
            window.fill = None;
            actions.push(window.configure(normal_state()));
        } else if size != window.rect.size() {
            actions.push(window.configure(ConfigureRequest::default()));
        }
        self.show(id, desktop, actions);
    }

    pub(super) fn remove_window(
        &mut self,
        id: WindowId,
        destroyed: bool,
        desktop: &DesktopView,
        actions: &mut Vec<Action>,
    ) {
        let view = self.viewport(desktop.viewport);
        for seat in &mut self.seats {
            seat.forget_window(id);
        }
        if let Some(index) = self.windows.iter().position(|w| w.id == id) {
            let window = if destroyed {
                self.windows.remove(index)
            } else {
                std::mem::replace(&mut self.windows[index], Window::new(id, view))
            };
            self.animate_close(window, index, desktop);
            // Each exit is drawn after this many live stacking entries.
            if destroyed {
                for c in &mut self.closing {
                    if c.index > index {
                        c.index -= 1;
                    }
                }
            }
        }
        if desktop.focused_window == Some(id) {
            self.focus(self.top(desktop, false), desktop, None, actions);
        }
    }

    pub(super) fn window(&mut self, id: WindowId) -> &mut Window {
        self.windows
            .iter_mut()
            .find(|w| w.id == id)
            .expect("live WM window")
    }

    fn start_window(&mut self, id: WindowId, actions: &mut Vec<Action>) -> &mut Window {
        let config = self.animation;
        let window = self.window(id);
        window.retarget(config, Instant::now());
        actions.push(Action::Redraw);
        window
    }

    fn focus(
        &mut self,
        id: Option<WindowId>,
        desktop: &DesktopView,
        direction: Option<(usize, i8)>,
        actions: &mut Vec<Action>,
    ) {
        if let Some(id) = id {
            let rect = self.window(id).rect;
            self.reveal_window(desktop, rect, direction, actions);
        }
        actions.push(Action::Focus(id));
    }

    pub(super) fn raise(
        &mut self,
        id: WindowId,
        desktop: &DesktopView<'_>,
        direction: Option<(usize, i8)>,
        actions: &mut Vec<Action>,
    ) {
        let focus = self.stack(id, desktop, actions);
        if desktop.focused_window != Some(focus) {
            self.focus(Some(focus), desktop, direction, actions);
        }
    }

    fn stack(
        &mut self,
        id: WindowId,
        desktop: &DesktopView,
        actions: &mut Vec<Action>,
    ) -> WindowId {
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
            let index = self
                .windows
                .iter()
                .position(|w| w.id == id)
                .expect("raised window is in the stacking order");
            if index + 1 != self.windows.len() {
                self.windows[index..].rotate_left(1);
                actions.push(Action::Redraw);
            }
            return id;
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
        self.raise_group(group, actions);
        focus
    }

    fn raise_group(&mut self, group: Vec<WindowId>, actions: &mut Vec<Action>) {
        let rank: std::collections::HashMap<_, _> = group
            .into_iter()
            .enumerate()
            .map(|(index, id)| (id, index))
            .collect();
        self.windows.sort_by_key(|w| rank.get(&w.id).copied());
        actions.push(Action::Redraw);
    }

    pub(super) fn top(&self, desktop: &DesktopView<'_>, minimized: bool) -> Option<WindowId> {
        self.windows
            .iter()
            .rev()
            .find(|w| w.minimized == minimized && desktop.window(w.id).is_some_and(|v| v.mapped))
            .map(|w| w.id)
    }

    pub(super) fn hide(
        &mut self,
        id: WindowId,
        desktop: &DesktopView<'_>,
        actions: &mut Vec<Action>,
    ) {
        let mut was_resizing = false;
        for seat in &mut self.seats {
            if seat.gesture.target == Some(id) {
                was_resizing |= seat.gesture.resize.is_some();
                seat.forget_window(id);
            }
        }
        if was_resizing {
            actions.push(self.window(id).configure(resizing(false)));
        }
        self.start_window(id, actions).set_minimized(true, actions);
        if desktop.focused_window == Some(id) {
            self.focus(self.top(desktop, false), desktop, None, actions);
        }
    }

    pub(super) fn show(
        &mut self,
        id: WindowId,
        desktop: &DesktopView<'_>,
        actions: &mut Vec<Action>,
    ) {
        self.start_window(id, actions).set_minimized(false, actions);
        let focus = self.stack(id, desktop, actions);
        self.focus(Some(focus), desktop, None, actions);
    }

    pub(super) fn focused_index(&self, desktop: &DesktopView<'_>) -> Option<usize> {
        let id = desktop.focused_window?;
        self.windows.iter().position(|w| w.id == id && w.movable())
    }

    pub(super) fn request(
        &mut self,
        id: WindowId,
        request: ToplevelRequest,
        desktop: &DesktopView,
        actions: &mut Vec<Action>,
    ) {
        let mut change = ConfigureRequest::default();
        match request {
            ToplevelRequest::Close => return actions.push(Action::Close(id)),
            ToplevelRequest::Minimized(value) if self.window(id).minimized == value => return,
            ToplevelRequest::Minimized(true) => return self.hide(id, desktop, actions),
            ToplevelRequest::Minimized(false) => {
                return self.start_window(id, actions).set_minimized(false, actions);
            }
            ToplevelRequest::Maximized(value) => change.maximized = Some(value),
            ToplevelRequest::Fullscreen(value) => change.fullscreen = Some(value),
        }
        if self.seats[desktop.seat].gesture.target == Some(id) {
            self.finish(desktop, actions);
        }
        let view = self.viewport(desktop.viewport);
        let grid = self.grid;
        let window = self.window(id);
        let Some((target, fill)) = Fill::resolve(window.fill, window.rect, &change, || {
            desktop
                .size_limits(id)
                .expect("configured window belongs to the desktop")
                .full(view, grid)
        }) else {
            return actions.push(window.configure(ConfigureRequest::default()));
        };
        window.fill = fill;
        self.place(id, target, change, actions);
    }

    pub(super) fn place(
        &mut self,
        id: WindowId,
        rect: Rect,
        request: ConfigureRequest,
        actions: &mut Vec<Action>,
    ) {
        let animation = self.animation;
        actions.push(
            self.window(id)
                .place(rect, request, animation, Instant::now()),
        );
        actions.push(Action::Redraw);
    }

    pub(super) fn move_window(
        &mut self,
        id: WindowId,
        delta: [i64; 2],
        actions: &mut Vec<Action>,
    ) -> bool {
        if let Some(rect) = self.window(id).rect.translated(delta) {
            self.start_window(id, actions).rect = rect;
            return true;
        }
        false
    }

    pub(super) fn move_view(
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

    pub(super) fn snapshot(&self, desktop: &DesktopView) -> State {
        let windows = self
            .windows
            .iter()
            .filter_map(|w| {
                desktop.window(w.id)?.size?;
                let mut info = desktop.management_window(w.id)?;
                info.rect = w.rect;
                info.minimized = w.minimized;
                Some(info)
            })
            .collect();
        State {
            view: self.viewport(desktop.viewport),
            grid: self.grid,
            windows,
            ..State::default()
        }
    }

    // Runtime has validated the entire batch against this event-loop turn's state.
    pub(super) fn apply(&mut self, desktop: &DesktopView, plan: &Plan) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut group = Vec::new();
        let now = Instant::now();
        for tile in &plan.tiles {
            let Some(raw) = tile.id else { continue };
            let window = self
                .windows
                .iter_mut()
                .find(|w| w.id.get() == raw)
                .expect("validated tile names a live window");
            let id = window.id;
            if let Some(target) = plan.destination {
                if target != plan.view {
                    self.start_view(desktop).rect = target;
                }
                self.start_window(id, &mut actions)
                    .set_minimized(false, &mut actions);
                let focus = self.stack(id, desktop, &mut actions);
                actions.push(Action::Focus(Some(focus)));
                return actions;
            }
            window.fill = None;
            actions.push(window.place(tile.rect, normal_state(), self.animation, now));
            if window.minimized {
                window.set_minimized(false, &mut actions);
            }
            group.push(id);
        }
        let focus = *group.last().expect("validated layout includes a window");
        self.raise_group(group, &mut actions);
        actions.push(Action::Focus(Some(focus)));
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fullscreen_preserves_maximize_and_restores_the_first_rect() {
        let original = Rect::new([-120, 135], [360, 270]).expect("valid restore rectangle");
        let view = Rect::new([0; 2], [1920, 1080]).expect("valid fullscreen viewport");
        let max = |v| ConfigureRequest {
            maximized: Some(v),
            ..Default::default()
        };
        let full = |v| ConfigureRequest {
            fullscreen: Some(v),
            ..Default::default()
        };
        let (r, state) = Fill::resolve(None, original, &max(true), || Some(view))
            .expect("maximize fits the viewport");
        assert_eq!(r, view);
        assert!(Fill::resolve(state, r, &full(true), || None).is_none());
        let (r, state) = Fill::resolve(state, r, &full(true), || Some(view))
            .expect("fullscreen fits the viewport");
        let (r, state) = Fill::resolve(state, r, &full(true), || panic!("already fullscreen"))
            .expect("repeated fullscreen keeps its target");
        let (r, state) = Fill::resolve(state, r, &full(false), || Some(view))
            .expect("leaving fullscreen restores maximization");
        assert_eq!(r, view);
        let (r, state) = Fill::resolve(state, r, &max(false), || None)
            .expect("clearing maximization restores the original rectangle");
        assert_eq!(r, original);
        assert!(state.is_none());
    }
}
