use super::*;
use axial_management::{Plan, Rect, State};

impl AxialWm {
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
        let mut actions = vec![Action::Redraw];
        let mut order = std::collections::HashMap::new();
        let mut last = None;
        for tile in &plan.tiles {
            let Some(raw) = tile.id else { continue };
            let id = self.windows.iter().find(|w| w.id.get() == raw).unwrap().id;
            if let Some(origin) = plan.destination {
                self.start_view(desktop).rect = Rect::new(origin, desktop.output_size).unwrap();
                self.show(id, desktop, &mut actions);
                return actions;
            }
            self.start_window(id, &mut actions);
            let w = self.window(id);
            w.rect = tile.rect;
            w.fullscreen = false;
            w.maximized = false;
            w.restore = None;
            if w.minimized {
                w.minimized = false;
                actions.push(Action::Minimized(id, false));
            }
            actions.push(Action::Configure(
                id,
                ConfigureRequest {
                    size: Some(tile.rect.size()),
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
