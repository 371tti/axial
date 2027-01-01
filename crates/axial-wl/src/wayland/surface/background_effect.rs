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

use smithay::{
    utils::Rectangle,
    wayland::compositor::{RectangleKind, RegionAttributes, SurfaceData},
};
use std::sync::{Arc, Mutex};
use wayland_protocols_plasma::blur::server::{
    org_kde_kwin_blur::{self as blur, OrgKdeKwinBlur as Blur},
    org_kde_kwin_blur_manager::{self as kde, OrgKdeKwinBlurManager as KdeManager},
};

use super::{Changes, ProtocolState, SurfaceInfo, WlSurface, get_region_attributes, with_states};

impl crate::WaylandControl {
    pub fn enable_background_effect(&mut self) {
        self.state
            .display
            .create_global::<ProtocolState, KdeManager, _>(1, ());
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
            set_blur(s, region.unwrap_or_default().into());
        });
    }
}

// Both protocols stage a region for the next wl_surface.commit.
fn set_blur(data: &SurfaceData, region: Arc<RegionAttributes>) {
    let mut changes = data.cached_state.get::<Changes>();
    let pending = changes.pending();
    pending.blur = Some(region);
    pending.changed.insert(super::Change::APPEARANCE);
}

struct KdeBlur {
    surface: Weak<WlSurface>,
    region: Mutex<Option<Arc<RegionAttributes>>>,
}

bind_global!(KdeManager);

impl Dispatch<KdeManager, ()> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &KdeManager,
        req: kde::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match req {
            kde::Request::Create { id, surface } => {
                init.init(
                    id,
                    KdeBlur {
                        surface: surface.downgrade(),
                        region: Mutex::default(),
                    },
                );
            }
            kde::Request::Unset { surface } => {
                with_states(&surface, |s| set_blur(s, Arc::default()))
            }
            _ => {}
        }
    }
}

impl Dispatch<Blur, KdeBlur> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &Blur,
        req: blur::Request,
        data: &KdeBlur,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Ok(surface) = data.surface.upgrade() else {
            return;
        };
        match req {
            blur::Request::SetRegion { region } => {
                *data
                    .region
                    .lock()
                    .expect("KDE blur region lock poisoned while setting the pending region") =
                    region.as_ref().map(|r| get_region_attributes(r).into());
            }
            blur::Request::Commit => {
                // KDE null covers the entire surface, including future resizes.
                let region = data
                    .region
                    .lock()
                    .expect("KDE blur region lock poisoned while committing the effect")
                    .clone()
                    .unwrap_or_else(|| {
                        Arc::new(RegionAttributes {
                            rects: vec![(
                                RectangleKind::Add,
                                Rectangle::from_size((i32::MAX, i32::MAX).into()),
                            )],
                        })
                    });
                with_states(&surface, |s| set_blur(s, region));
            }
            _ => {}
        }
    }
}
