use super::{Logical, Point, PointerHandle, ProtocolState, WaylandControl, WlSurface};
use smithay::{
    delegate_pointer_constraints,
    wayland::{
        compositor::{RectangleKind, RegionAttributes, SurfaceAttributes, with_states},
        pointer_constraints::{
            PointerConstraint, PointerConstraintsHandler, with_pointer_constraint,
        },
    },
};

delegate_pointer_constraints!(ProtocolState);

impl PointerConstraintsHandler for ProtocolState {
    // Evaluate requests at the next motion using the Seat's current hit geometry.
    fn new_constraint(&mut self, _: &WlSurface, _: &PointerHandle<Self>) {}
    fn cursor_position_hint(
        &mut self,
        _: &WlSurface,
        _: &PointerHandle<Self>,
        _: Point<f64, Logical>,
    ) {
    }
}

// Activate only when the effective region can be represented by one rectangle.
fn intersect(
    bounds: &mut [f64; 4],
    region: Option<&RegionAttributes>,
    rect: [f64; 4],
    scale: [f64; 2],
) -> bool {
    let Some(region) = region else { return true };
    let [(RectangleKind::Add, r)] = region.rects.as_slice() else {
        return false;
    };
    for (i, (start, size)) in [(r.loc.x, r.size.w), (r.loc.y, r.size.h)]
        .into_iter()
        .enumerate()
    {
        let start = rect[i] + f64::from(start) * scale[i];
        bounds[i] = bounds[i].max(start);
        bounds[i + 2] = bounds[i + 2].min(start + f64::from(size) * scale[i]);
    }
    true
}

impl super::warp::Enter {
    pub(super) fn constraint_pending(&self) -> bool {
        with_pointer_constraint(&self.surface, &self.wire, |c| {
            c.is_some_and(|c| !c.is_active())
        })
    }

    pub(super) fn release_constraint(&self) {
        with_pointer_constraint(&self.surface, &self.wire, |constraint| {
            if let Some(c) = constraint
                && c.is_active()
            {
                c.deactivate();
            }
        });
    }
}

impl WaylandControl {
    pub fn pointer_locked_on(&self, surface: &WlSurface) -> bool {
        self.state
            .pointer_enters
            .get(&self.inputs[self.selected].seat)
            .is_some_and(|enter| {
                enter.surface == *surface
                    && with_pointer_constraint(surface, &enter.wire, |c| {
                        c.is_some_and(|c| {
                            c.is_active() && matches!(*c, PointerConstraint::Locked(_))
                        })
                    })
            })
    }

    pub fn constrain_pointer(
        &self,
        surface: &WlSurface,
        rect: [f64; 4],
        scale: [f64; 2],
        previous: [f64; 2],
        position: [f64; 2],
    ) -> Option<[f64; 2]> {
        let enter = self
            .state
            .pointer_enters
            .get(&self.inputs[self.selected].seat)?;
        if enter.surface != *surface {
            return None;
        }
        let [x, y, w, h] = rect;
        let mut bounds = [x, y, x + w, y + h];
        let rectangular = self.keyboard_focus() == Some(super::xdg::root_surface(surface.clone()))
            && with_states(surface, |state| {
                intersect(
                    &mut bounds,
                    state
                        .cached_state
                        .get::<SurfaceAttributes>()
                        .current()
                        .input_region
                        .as_ref(),
                    rect,
                    scale,
                )
            });
        with_pointer_constraint(surface, &enter.wire, |constraint| {
            let c = constraint?;
            if !rectangular
                || !intersect(&mut bounds, c.region(), rect, scale)
                || (0..2).any(|i| previous[i] < bounds[i] || previous[i] >= bounds[i + 2])
            {
                if c.is_active() {
                    c.deactivate();
                }
                return None;
            }
            if !c.is_active() {
                c.activate();
            }
            Some(match *c {
                PointerConstraint::Locked(_) => previous,
                PointerConstraint::Confined(_) => {
                    [0, 1].map(|i| position[i].clamp(bounds[i], bounds[i + 2].next_down()))
                }
            })
        })
    }
}
