use super::*;
use axial_management::{Plan, Rect, State};

impl AxialWm {
    pub(super) fn snapshot(&self, desktop: &DesktopView) -> State {
        let camera = self.view.normal;
        let windows = self
            .windows
            .iter()
            .filter_map(|w| {
                let rect = w.world_rect(desktop, camera)?;
                let mut info = desktop.management_window(w.id)?;
                info.rect = rect;
                info.minimized = w.minimized;
                Some(info)
            })
            .collect();
        State {
            view: Rect {
                origin: camera.origin,
                size: desktop.output_size,
            },
            zoom: camera.scale,
            grid: self.grid,
            windows,
            ..State::default()
        }
    }

    // Runtime has validated the entire batch against this event-loop turn's state.
    pub(super) fn apply(&mut self, desktop: &DesktopView, plan: &Plan) -> Vec<Action> {
        let mut actions = vec![Action::Redraw];
        let mut order = std::collections::HashMap::new();
        let mut last = None;
        for tile in &plan.tiles {
            let Some(raw) = tile.id else { continue };
            let id = self.windows.iter().find(|w| w.id.get() == raw).unwrap().id;
            if let Some(origin) = plan.destination {
                self.start_view(desktop);
                self.view.normal.origin = origin;
                self.view.normal.fractional_offset = [0.; 2];
                self.show(id, desktop, &mut actions);
                return actions;
            }
            self.start_window(id, desktop, &mut actions);
            let w = self.window(id);
            w.placement = Placement {
                anchor: tile.rect.origin,
                fraction: [0.; 2],
                far_edge: [false; 2],
                scale: 1.,
            };
            w.fullscreen = false;
            w.maximized = false;
            w.restore_size = None;
            if w.minimized {
                w.minimized = false;
                actions.push(Action::Minimized(id, false));
            }
            actions.push(Action::Configure(
                id,
                ConfigureRequest {
                    size: Some(tile.rect.size),
                    maximized: Some(false),
                    fullscreen: Some(false),
                    resizing: Some(false),
                },
            ));
            order.insert(id, order.len());
            last = Some(id);
        }
        self.windows.sort_by_key(|w| order.get(&w.id).copied());
        actions.push(Action::Focus(last));
        actions
    }
}

impl Window {
    pub(super) fn world_rect(&self, desktop: &DesktopView, camera: Camera) -> Option<Rect> {
        let size = requested_size(desktop, self.id)?;
        let (origin, scale) = if self.fills() {
            let (offset, area) = work_area(desktop, self.fullscreen);
            (
                [0, 1].map(|i| camera.origin[i].saturating_add(offset[i].into())),
                fit(area, size),
            )
        } else {
            (self.placement.origin(size).0, self.placement.scale)
        };
        Some(Rect {
            origin,
            size: size.map(|v| (f64::from(v) * scale).round().max(1.) as u32),
        })
    }
}
