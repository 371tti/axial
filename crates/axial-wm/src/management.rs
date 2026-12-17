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
        let mut actions = Vec::new();
        let mut group = Vec::new();
        let now = Instant::now();
        for tile in &plan.tiles {
            let Some(raw) = tile.id else { continue };
            let window = self.windows.iter_mut().find(|w| w.id.get() == raw).unwrap();
            let id = window.id;
            if let Some(target) = plan.destination {
                self.focus_at(id, target, desktop, &mut actions);
                return actions;
            }
            window.fill = None;
            actions.push(window.place(tile.rect, normal_state(), self.animation, now));
            if window.minimized {
                window.set_minimized(false, &mut actions);
            }
            group.push(id);
        }
        let focus = *group.last().unwrap();
        self.raise_group(group, focus, &mut actions);
        actions
    }
}
