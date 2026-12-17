use super::*;
use axial_management::{Plan, State};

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
                self.focus_at(id, origin, desktop, &mut actions);
                return actions;
            }
            self.place(
                id,
                tile.rect,
                ConfigureRequest {
                    maximized: Some(false),
                    fullscreen: Some(false),
                    resizing: Some(false),
                    ..Default::default()
                },
                &mut actions,
            );
            let w = self.window(id);
            if w.minimized {
                w.minimized = false;
                actions.push(Action::Minimized(id, false));
            }
            order.insert(id, order.len());
            last = Some(id);
        }
        self.windows.sort_by_key(|w| order.get(&w.id).copied());
        actions.push(Action::Focus(last));
        actions
    }
}
