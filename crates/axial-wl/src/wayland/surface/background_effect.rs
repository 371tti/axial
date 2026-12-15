use smithay::reexports::{
    wayland_protocols::ext::background_effect::v1::server::{
        ext_background_effect_manager_v1::{
            self as manager, ExtBackgroundEffectManagerV1 as Manager,
        },
        ext_background_effect_surface_v1::{
            self as effect, ExtBackgroundEffectSurfaceV1 as Effect,
        },
    },
    wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, Weak,
    },
};

use super::{Changes, ProtocolState, SurfaceInfo, WlSurface, get_region_attributes, with_states};

impl crate::WaylandControl {
    pub fn enable_background_effect(&mut self) {
        self.state
            .display
            .create_global::<ProtocolState, Manager, _>(1, ());
    }
}

impl GlobalDispatch<Manager, ()> for ProtocolState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(resource, ())
            .capabilities(manager::Capability::Blur);
    }
}

impl Dispatch<Manager, ()> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        manager: &Manager,
        request: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::GetBackgroundEffect { id, surface } = request {
            init.init(id, surface.downgrade());
            with_states(&surface, |s| {
                if s.data_map
                    .get::<SurfaceInfo>()
                    .is_some_and(|info| info.has_effect.replace(true))
                {
                    manager.post_error(
                        manager::Error::BackgroundEffectExists,
                        "surface already has a background effect",
                    );
                }
            });
        }
    }
}

impl Dispatch<Effect, Weak<WlSurface>> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        effect: &Effect,
        request: effect::Request,
        data: &Weak<WlSurface>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Ok(surface) = data.upgrade() else {
            if matches!(request, effect::Request::SetBlurRegion { .. }) {
                effect.post_error(effect::Error::SurfaceDestroyed, "surface destroyed");
            }
            return;
        };
        with_states(&surface, |s| {
            let region = match request {
                effect::Request::SetBlurRegion { region } => {
                    region.as_ref().map(get_region_attributes)
                }
                effect::Request::Destroy => {
                    if let Some(info) = s.data_map.get::<SurfaceInfo>() {
                        info.has_effect.set(false);
                    }
                    None
                }
                _ => return,
            };
            let mut changes = s.cached_state.get::<Changes>();
            let pending = changes.pending();
            pending.blur = Some(region.unwrap_or_default().into());
            pending.changed = true;
        });
    }
}
