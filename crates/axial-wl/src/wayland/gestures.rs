use super::{ProtocolState, SERIAL_COUNTER, Seat, Serial, WaylandControl};
use smithay::input::pointer::*;

smithay::delegate_pointer_gestures!(ProtocolState);

macro_rules! gesture_events {
    ($($method:ident($event:ident, $field:ident: $ty:ty);)*) => {$(
        pub fn $method(&mut self, time: u32, $field: $ty) {
            self.input_activity();
            self.inputs[self.selected].pointer.$method(&mut self.state, &$event {
                serial: SERIAL_COUNTER.next_serial(),
                time,
                $field,
            });
        }
    )*};
}

impl WaylandControl {
    gesture_events! {
        gesture_swipe_begin(GestureSwipeBeginEvent, fingers: u32);
        gesture_swipe_end(GestureSwipeEndEvent, cancelled: bool);
        gesture_pinch_begin(GesturePinchBeginEvent, fingers: u32);
        gesture_pinch_end(GesturePinchEndEvent, cancelled: bool);
        gesture_hold_begin(GestureHoldBeginEvent, fingers: u32);
        gesture_hold_end(GestureHoldEndEvent, cancelled: bool);
    }

    pub fn gesture_swipe_update(&mut self, event: GestureSwipeUpdateEvent) {
        self.input_activity();
        self.inputs[self.selected]
            .pointer
            .gesture_swipe_update(&mut self.state, &event);
    }

    pub fn gesture_pinch_update(&mut self, event: GesturePinchUpdateEvent) {
        self.input_activity();
        self.inputs[self.selected]
            .pointer
            .gesture_pinch_update(&mut self.state, &event);
    }

    pub fn cancel_gestures(&mut self, time: u32) {
        if let Some(target) = self.inputs[self.selected].pointer.current_focus() {
            cancel(
                &mut self.state,
                &target,
                &self.inputs[self.selected].seat,
                SERIAL_COUNTER.next_serial(),
                time,
            );
        }
    }
}

// Smithay normally cancels the active gesture on wl_pointer.leave. Projected
// leaves bypass it to preserve the wire Seat's own focus and cursor serial.
pub(super) fn cancel(
    state: &mut ProtocolState,
    target: &impl PointerTarget<ProtocolState>,
    seat: &Seat<ProtocolState>,
    serial: Serial,
    time: u32,
) {
    target.gesture_swipe_end(
        seat,
        state,
        &GestureSwipeEndEvent {
            serial,
            time,
            cancelled: true,
        },
    );
    target.gesture_pinch_end(
        seat,
        state,
        &GesturePinchEndEvent {
            serial,
            time,
            cancelled: true,
        },
    );
    target.gesture_hold_end(
        seat,
        state,
        &GestureHoldEndEvent {
            serial,
            time,
            cancelled: true,
        },
    );
}
