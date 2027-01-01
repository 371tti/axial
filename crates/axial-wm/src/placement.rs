//! Window placement, stacking and restore state shared by client requests and WMC.
use super::*;
use axial_management::{Fill, PlanKind};

pub(super) enum Activation {
    Show,
    Restore(Rect),
    Fill(WindowChange),
    Pointer,
    Direction(usize, i8),
}

pub(super) struct Window {
    pub(super) id: WindowId,
    pub(super) rect: Rect,
    pub(super) minimized: bool,
    fill: Option<Fill>,
    pub(super) motion: Option<animation::WindowMotion>,
    pub(super) corners: BTreeMap<usize, animation::CornerMotion>,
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
            corners: BTreeMap::new(),
        }
    }

    pub(super) fn management_window(
        &self,
        desktop: &impl DesktopView,
    ) -> Option<axial_management::Window> {
        Some(axial_management::Window {
            rect: self.rect,
            minimized: self.minimized,
            fill: self.fill,
            ..desktop.management_window(self.id)?
        })
    }

    fn set_rect(
        &mut self,
        rect: Rect,
        animation: AnimationConfig,
        now: Instant,
        out: &mut WmResponse,
    ) {
        out.redraw = true;
        self.retarget(animation, now);
        self.rect = rect;
    }

    pub(super) fn place(
        &mut self,
        rect: Rect,
        animation: AnimationConfig,
        request: ConfigureRequest,
        out: &mut WmResponse,
    ) {
        self.set_rect(rect, animation, Instant::now(), out);
        out.actions.push(self.configure(request));
    }

    pub(super) fn configure(&self, mut request: ConfigureRequest) -> Action {
        request.size = Some(self.rect.size());
        Action::Configure(self.id, request)
    }

    pub(super) fn fullscreen(&self) -> bool {
        self.fill.is_some_and(|f| f.fullscreen)
    }

    pub(super) fn normal(&self) -> bool {
        !self.minimized && self.fill.is_none()
    }

    pub(super) fn translate(
        &mut self,
        delta: [i64; 2],
        animation: AnimationConfig,
        out: &mut WmResponse,
    ) -> bool {
        delta == [0; 2]
            || self
                .rect
                .translated(delta)
                .is_some_and(|rect| self.reposition(rect, animation, Instant::now(), out))
    }

    pub(super) fn reposition(
        &mut self,
        rect: Rect,
        animation: AnimationConfig,
        now: Instant,
        out: &mut WmResponse,
    ) -> bool {
        if let Some(fill) = self.fill {
            let Some(moved) = fill.moved(self.rect, rect) else {
                return false;
            };
            self.fill = Some(moved);
        }
        self.set_rect(rect, animation, now, out);
        true
    }

    fn set_minimized(&mut self, minimized: bool, out: &mut WmResponse) {
        self.minimized = minimized;
        out.redraw = true;
        out.actions.push(Action::Minimized(self.id, minimized));
    }
}

fn normal_state() -> ConfigureRequest {
    ConfigureRequest {
        maximized: Some(false),
        fullscreen: Some(false),
        ..resizing(false)
    }
}

impl<S: Clone> AxialWm<S> {
    fn initial_rect(&self, id: WindowId, desktop: &impl DesktopView, size: [u32; 2]) -> Rect {
        self.initial_position.place(
            self.viewport(desktop.viewport()),
            self.grid,
            size,
            desktop.parent(id).is_some(),
            self.windows.iter().filter(|w| !w.minimized).map(|w| w.rect),
        )
    }

    pub(super) fn map_window(
        &mut self,
        id: WindowId,
        desktop: &impl DesktopView,
        out: &mut WmResponse,
    ) {
        let view = self.viewport(desktop.viewport());
        self.closing.retain(|c| c.window.id != id);
        let size = desktop
            .window_geometry(id)
            .unwrap_or_else(|| {
                panic!("cannot place {id:?} on map without committed surface geometry")
            })
            .size();
        let grid = self.grid;
        let limits = desktop
            .size_limits(id)
            .unwrap_or_else(|| panic!("initial placement needs desktop size limits for {id:?}"));
        let requested = geometry::initial_size(view, size, limits, grid, self.initial_size);
        let normal = self.initial_rect(id, desktop, requested);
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
            out.actions.push(window.configure(normal_state()));
        } else if size != window.rect.size() {
            out.actions
                .push(window.configure(ConfigureRequest::default()));
        }
        self.activate(id, desktop, Activation::Show, out);
    }

    pub(super) fn remove_window(
        &mut self,
        id: WindowId,
        destroyed: bool,
        desktop: &impl DesktopView<Snapshot = S>,
    ) {
        let view = self.viewport(desktop.viewport());
        self.focus.retain(|&(_, window), _| window != id);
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
    }

    pub(super) fn window_index(&self, id: WindowId) -> usize {
        self.windows
            .iter()
            .position(|w| w.id == id)
            .unwrap_or_else(|| panic!("{id:?} is missing from the WM stacking order"))
    }

    pub(super) fn window(&mut self, id: WindowId) -> &mut Window {
        let index = self.window_index(id);
        &mut self.windows[index]
    }

    fn minimize(&mut self, id: WindowId, minimized: bool, out: &mut WmResponse) {
        let config = self.animation;
        let window = self.window(id);
        window.retarget(config, Instant::now());
        window.set_minimized(minimized, out);
    }

    pub(super) fn focus(
        &mut self,
        id: Option<WindowId>,
        desktop: &impl DesktopView,
        direction: Option<(usize, i8)>,
        out: &mut WmResponse,
    ) {
        if let Some(id) = id {
            let rect = self.window(id).rect;
            self.reveal_window(desktop, rect, direction, out);
        }
        out.actions.push(Action::Focus(id));
    }

    pub(super) fn activate(
        &mut self,
        id: WindowId,
        desktop: &impl DesktopView,
        how: Activation,
        out: &mut WmResponse,
    ) -> bool {
        let (group, focus) = axial_management::activation_group(
            id,
            self.windows
                .iter()
                .filter(|w| !w.minimized)
                .filter_map(|w| {
                    let (parent, modal) = desktop.parent(w.id)?;
                    desktop.is_mapped(w.id).then_some((parent, w.id, modal))
                }),
        );
        if !desktop.can_focus(focus) {
            return false;
        }
        let reveal = !matches!(how, Activation::Pointer | Activation::Direction(..));
        if reveal && self.window(id).minimized {
            if focus != id && !desktop.can_focus(id) {
                return false;
            }
            match how {
                Activation::Restore(target) => {
                    let animation = self.animation;
                    let w = self.window(id);
                    if !w.reposition(target, animation, Instant::now(), out) {
                        return false;
                    }
                    // Fade in at the destination without crossing the World.
                    w.motion = None;
                }
                Activation::Fill(change) => self.change_window(id, change, desktop, out),
                _ => {}
            }
            self.minimize(id, false, out);
        }
        out.redraw |= self.raise_group(group);
        if desktop.focused_window() == Some(focus) && !reveal {
            return true;
        }
        match how {
            Activation::Pointer => {
                out.actions.push(Action::Focus(Some(focus)));
                self.seats[desktop.seat()].pending_reveal = Some(focus);
            }
            Activation::Direction(axis, dir) => {
                self.focus(Some(focus), desktop, Some((axis, dir)), out)
            }
            Activation::Show | Activation::Restore(_) | Activation::Fill(_) => {
                self.focus(Some(focus), desktop, None, out)
            }
        }
        true
    }

    // Back to front. Only the selected window changes rank relative to the others.
    fn raise_one(&mut self, id: WindowId) -> bool {
        let index = self.window_index(id);
        if index + 1 == self.windows.len() {
            return false;
        }
        self.windows[index..].rotate_left(1);
        true
    }

    fn raise_group(&mut self, group: Vec<WindowId>) -> bool {
        if let [id] = group.as_slice() {
            return self.raise_one(*id);
        }
        let mut rank: HashMap<_, _> = group
            .into_iter()
            .enumerate()
            .map(|(index, id)| (id, index))
            .collect();
        // Compact the unselected windows in their original order.
        let mut first = 0;
        for i in 0..self.windows.len() {
            if !rank.contains_key(&self.windows[i].id) {
                self.windows.swap(i, first);
                first += 1;
            }
        }
        // Each swap puts one selected window in its final slot.
        let raised = &mut self.windows[first..];
        for i in 0..raised.len() {
            while let Some(slot) = rank.remove(&raised[i].id) {
                raised.swap(i, slot);
            }
        }
        true
    }

    pub(super) fn top(&self, desktop: &impl DesktopView, minimized: bool) -> Option<WindowId> {
        self.windows
            .iter()
            .rev()
            .find(|w| {
                w.minimized == minimized
                    && desktop.is_mapped(w.id)
                    && (minimized || desktop.can_restore_focus(w.id))
            })
            .map(|w| w.id)
    }

    fn hide(&mut self, id: WindowId, out: &mut WmResponse) {
        let mut was_resizing = false;
        for seat in &mut self.seats {
            was_resizing |= seat.gesture.resizing() == Some(id);
            seat.forget_window(id);
        }
        if was_resizing {
            out.actions.push(self.window(id).configure(resizing(false)));
        }
        // top(desktop, true) now restores in reverse hide order, across all seats.
        self.raise_one(id);
        self.minimize(id, true, out);
    }

    pub(super) fn focused_normal_index(&self, desktop: &impl DesktopView) -> Option<usize> {
        let id = desktop.focused_window()?;
        self.windows.iter().position(|w| w.id == id && w.normal())
    }

    pub(super) fn request(
        &mut self,
        id: WindowId,
        request: ToplevelRequest,
        desktop: &impl DesktopView,
        out: &mut WmResponse,
    ) {
        let change = match request {
            ToplevelRequest::Resize(size) => {
                let view = self.viewport(desktop.viewport());
                let grid = self.grid;
                let animation = self.animation;
                let window = self.window(id);
                let limits = desktop.size_limits(id).unwrap_or_else(|| {
                    panic!("client resize request for {id:?} requires desktop size limits")
                });
                let lengths = size.map(|v| Some(axial_management::Length::Pixels(v)));
                if window.normal()
                    && let Ok(rect) = limits.resize(window.rect, view, grid, lengths)
                    && rect != window.rect
                {
                    return window.place(rect, animation, ConfigureRequest::default(), out);
                }
                return out
                    .actions
                    .push(window.configure(ConfigureRequest::default()));
            }
            ToplevelRequest::Close => WindowChange::Close(axial_management::CloseMode::Request),
            ToplevelRequest::Minimized(v) => WindowChange::Minimized(v),
            ToplevelRequest::Maximized(v) => WindowChange::Fill {
                maximized: Some(v),
                fullscreen: None,
            },
            ToplevelRequest::Fullscreen(v) => WindowChange::Fill {
                maximized: None,
                fullscreen: Some(v),
            },
        };
        self.change_window(id, change, desktop, out);
    }

    pub(super) fn window_action(
        &mut self,
        id: WindowId,
        action: WindowAction,
        desktop: &impl DesktopView,
        out: &mut WmResponse,
    ) -> bool {
        let w = self.window(id);
        let change = action.change(w.fill, w.minimized);
        match change {
            WindowChange::Minimized(false) => {
                let size = w.rect.size();
                let target = self.initial_rect(id, desktop, size);
                self.activate(id, desktop, Activation::Restore(target), out)
            }
            WindowChange::Fill { .. } if w.minimized => {
                self.activate(id, desktop, Activation::Fill(change), out)
            }
            _ => {
                self.change_window(id, change, desktop, out);
                true
            }
        }
    }

    fn change_window(
        &mut self,
        id: WindowId,
        change: WindowChange,
        desktop: &impl DesktopView,
        out: &mut WmResponse,
    ) {
        let request = match change {
            WindowChange::Close(mode) => return out.actions.push(Action::Close(id, mode)),
            WindowChange::Minimized(value) if self.window(id).minimized == value => return,
            WindowChange::Minimized(true) => return self.hide(id, out),
            WindowChange::Minimized(false) => {
                return self.minimize(id, false, out);
            }
            WindowChange::Fill {
                maximized,
                fullscreen,
            } => ConfigureRequest {
                maximized,
                fullscreen,
                ..Default::default()
            },
        };
        if self.seats[desktop.seat()].gesture.target() == Some(id) {
            self.finish(desktop, out);
        }
        let view = self.viewport(desktop.viewport());
        let grid = self.grid;
        let animation = self.animation;
        let window = self.window(id);
        let Some((target, fill)) = change.target(window.fill, window.rect, || {
            desktop
                .size_limits(id)
                .unwrap_or_else(|| {
                    panic!(
                        "maximizing or entering fullscreen requires desktop size limits for {id:?}"
                    )
                })
                .full(view, grid)
        }) else {
            return out
                .actions
                .push(window.configure(ConfigureRequest::default()));
        };
        window.fill = fill;
        window.place(target, animation, request, out);
    }

    pub(super) fn move_view(
        &mut self,
        desktop: &impl DesktopView,
        delta: [i64; 2],
        carry: Option<WindowId>,
        out: &mut WmResponse,
    ) {
        if delta == [0; 2] {
            return;
        }
        let Some(rect) = self.viewport(desktop.viewport()).translated(delta) else {
            return;
        };
        let animation = self.animation;
        if let Some(id) = carry
            && !self.window(id).translate(delta, animation, out)
        {
            return;
        }
        self.start_view(desktop, out).rect = rect;
    }

    pub(super) fn apply_placement(
        &mut self,
        desktop: &impl DesktopView,
        plan: &axial_management::Plan,
        out: &mut WmResponse,
    ) -> Result<(), String> {
        let tiles = plan
            .tiles
            .iter()
            .filter_map(|t| Some((WindowId(t.id?), t.rect)));
        let Some((id, rect)) = tiles.clone().next_back() else {
            return Ok(()); // Session commands have no placement.
        };
        let applied = match plan.kind {
            // Check the actual focus recipient before changing any window.
            PlanKind::Move(_) => self.activate(id, desktop, Activation::Show, out),
            PlanKind::Window(WindowAction::Restore) if self.window(id).minimized => {
                self.activate(id, desktop, Activation::Restore(rect), out)
            }
            PlanKind::Window(WindowAction::Restore) | PlanKind::Layout | PlanKind::Place
                if !desktop.can_focus(id) =>
            {
                false
            }
            PlanKind::Window(action) => self.window_action(id, action, desktop, out),
            PlanKind::Layout | PlanKind::Place => {
                self.apply_layout(plan.kind, tiles, out);
                true
            }
            PlanKind::Session(command) => unreachable!(
                "session command {command:?} unexpectedly includes a placement for {id:?}"
            ),
        };
        applied
            .then_some(())
            .ok_or_else(|| "input is busy on another seat".into())
    }

    // All targets and size constraints were resolved before any window changes.
    pub(super) fn apply_layout(
        &mut self,
        kind: PlanKind,
        tiles: impl Iterator<Item = (WindowId, Rect)> + Clone,
        out: &mut WmResponse,
    ) {
        // The validated tiles are unique. Raising them first puts their windows
        // in tile order at the front, so placement needs no per-tile search.
        let group: Vec<_> = tiles.clone().map(|(id, _)| id).collect();
        let focus = *group
            .last()
            .expect("layout focus requires at least one resolved window tile");
        let first = self.windows.len() - group.len();
        self.raise_group(group);
        let now = Instant::now();
        for (w, (_, rect)) in self.windows[first..].iter_mut().zip(tiles) {
            let restore = kind == PlanKind::Layout && w.fill.take().is_some();
            let resize = w.rect.size() != rect.size();
            assert!(
                w.reposition(rect, self.animation, now, out),
                "validated layout moved the restore rectangle of {:?} outside World bounds",
                w.id
            );
            if restore || resize {
                out.actions.push(w.configure(normal_state()));
            }
            if w.minimized {
                w.set_minimized(false, out);
            }
        }
        out.actions.push(Action::Focus(Some(focus)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_raises_only_the_selected_windows_in_tile_order() -> Result<(), String> {
        let config = axial_config::Config::default();
        let mut wm = AxialWm::<()>::new(
            config.shortcuts,
            config.grid,
            config.initial_size,
            config.initial_position,
            config.terminal,
            config.animation,
            Shaders {
                fade: ShaderId::DEFAULT,
                grid: ShaderId::DEFAULT,
                window_border: ShaderId::DEFAULT,
                viewport_border: ShaderId::DEFAULT,
            },
        )?;
        let rect = |x| Rect::new([x, 0], [100, 100]).expect("valid tile");
        wm.windows = (1..=4).map(|i| Window::new(WindowId(i), rect(0))).collect();
        let mut out = WmResponse::default();
        wm.apply_layout(
            PlanKind::Layout,
            [(WindowId(1), rect(100)), (WindowId(3), rect(200))].into_iter(),
            &mut out,
        );
        assert_eq!(
            wm.placements().collect::<Vec<_>>(),
            [
                (WindowId(2), rect(0), true),
                (WindowId(4), rect(0), true),
                (WindowId(1), rect(100), false),
                (WindowId(3), rect(200), false),
            ]
        );
        assert!(matches!(
            out.actions.last(),
            Some(Action::Focus(Some(WindowId(3))))
        ));
        Ok(())
    }
}
