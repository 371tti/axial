use axial_wm::DesktopView as _;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axial_management::CloseMode;

use super::{Result, Runtime, WindowId, WindowManager, notifications::Warning};

const WARNING_TIME: Duration = Duration::from_secs(5);

pub(crate) struct CloseHold {
    window: WindowId,
    pub next: Instant,
    warning: Option<Arc<Warning>>,
}

impl CloseHold {
    pub fn new(window: WindowId, next: Instant) -> Self {
        Self {
            window,
            next,
            warning: None,
        }
    }
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(super) fn close_window(&mut self, id: WindowId, mode: CloseMode) -> Result<()> {
        let top = self.desktop.toplevel(id)?;
        match mode {
            CloseMode::Request => self.control.close(top),
            CloseMode::Disconnect | CloseMode::Kill => {
                self.control
                    .disconnect_client(top.wl_surface(), mode == CloseMode::Kill)?;
            }
        }
        Ok(())
    }

    pub(super) fn poll_close_holds(&mut self, now: Instant) {
        for seat in 0..self.inputs.len() {
            let Some(mut hold) = self.inputs[seat].close_hold.take() else {
                continue;
            };
            self.control.select_seat(seat);
            let active = self.desktop.windows().get(&hold.window).is_some_and(|top| {
                self.control.keyboard_focus().as_ref() == Some(top.wl_surface())
                    && self.desktop.surfaces.contains_key(top.wl_surface())
            }) && !self.input_locked()
                && !self.management.active(seat)
                && !self.control.shortcuts_inhibited()
                && !self.control.keyboard_is_grabbed();
            if active && !self.stop && self.advance_close(&mut hold, now) {
                self.inputs[seat].close_hold = Some(hold);
            }
            self.control.select_seat(0);
        }
    }

    fn advance_close(&mut self, hold: &mut CloseHold, now: Instant) -> bool {
        if now < hold.next {
            return true;
        }
        let Some(warning) = &hold.warning else {
            let view = self.desktop.view_for(&self.control, self.input_target().0);
            let Some(window) = view.management_window(hold.window) else {
                return false;
            };
            let name: String = window
                .name
                .chars()
                .filter(|c| !c.is_control())
                .take(60)
                .collect();
            hold.warning = Some(self.notifications.warn(
                "Hold 5s to force quit",
                format!("Release to cancel. Continuing will disconnect and kill {name} (#{}). All its windows may close.", window.id),
                WARNING_TIME,
            ));
            hold.next = now + WARNING_TIME;
            return true;
        };
        // Count from acceptance by the notification service, not queueing.
        let Some(deadline) = warning.deadline() else {
            eprintln!("axial: force close cancelled: warning was not delivered");
            return false;
        };
        if now < deadline {
            hold.next = deadline;
            return true;
        }
        if let Err(error) = self.close_window(hold.window, CloseMode::Kill) {
            self.notifications
                .show("Force quit failed", error.to_string());
        }
        false
    }
}
