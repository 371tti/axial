use smithay::{
    delegate_layer_shell,
    desktop::{LayerSurface, PopupKind, layer_map_for_output},
    reexports::wayland_server::{
        Resource,
        protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    },
    wayland::{
        compositor::with_states,
        shell::{
            wlr_layer::{
                Anchor, Layer, LayerSurface as ProtocolLayerSurface, LayerSurfaceCachedState,
                LayerSurfaceData, WlrLayerShellHandler, WlrLayerShellState,
            },
            xdg::PopupSurface,
        },
    },
};

use super::{ClientState, ProtocolState, WlEvent, routing::SeatRole};

/// Authority comes from the private connection, never from a namespace or PID.
pub fn accepts_layer_input(root: &WlSurface, seat: usize) -> bool {
    root.client().is_some_and(|c| {
        c.get_data::<ClientState>()
            .is_some_and(|data| data.binding.as_ref().is_none_or(|owner| owner.seat == seat))
    })
}

impl WlrLayerShellHandler for ProtocolState {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell
    }

    fn new_layer_surface(
        &mut self,
        surface: ProtocolLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        // A new role object on a reused wl_surface starts without anchors.
        with_states(surface.wl_surface(), |states| {
            states
                .cached_state
                .get::<LayerSurfaceCachedState>()
                .pending()
                .anchor = Anchor::empty();
        });
        let Some(client) = surface.wl_surface().client() else {
            return;
        };
        let bound =
            client
                .get_data::<ClientState>()
                .and_then(|s| match &s.binding.as_ref()?.role {
                    SeatRole::Layer(output) => Some(output),
                    SeatRole::InputMethod => None,
                });
        let Some(output) = if let Some(target) = bound {
            output
                .as_ref()
                .is_none_or(|o| target.owns(o))
                .then_some(target)
        } else {
            self.outputs
                .iter()
                .zip(&self.output_globals)
                .find(|(o, global)| global.is_some() && output.as_ref().is_none_or(|r| o.owns(r)))
                .map(|(o, _)| o)
                .or_else(|| {
                    output.as_ref().and_then(|resource| {
                        self.viewport_outputs
                            .values()
                            .find_map(|(o, _)| o.owns(resource).then_some(o))
                    })
                })
        }
        .cloned() else {
            surface.send_close();
            return;
        };
        self.layer_surfaces.insert(
            surface.wl_surface().clone(),
            (output, LayerSurface::new(surface, namespace)),
        );
    }

    fn new_popup(&mut self, _parent: ProtocolLayerSurface, popup: PopupSurface) {
        if self
            .popups
            .track_popup(PopupKind::Xdg(popup.clone()))
            .is_err()
        {
            popup.xdg_popup().post_error(
                smithay::reexports::wayland_protocols::xdg::shell::server::xdg_wm_base::Error::InvalidPopupParent,
                "could not track layer popup",
            );
            return;
        }
        self.events.push_back(WlEvent::TreeChanged);
    }

    fn layer_destroyed(&mut self, surface: ProtocolLayerSurface) {
        self.popups.cleanup();
        self.remove_layer(surface.wl_surface());
    }
}

delegate_layer_shell!(ProtocolState);

impl ProtocolState {
    pub(super) fn close_layers(&mut self, target: &smithay::output::Output) {
        let surfaces: Vec<_> = self
            .layer_surfaces
            .iter()
            .filter(|(_, (output, _))| output == target)
            .map(|(surface, (_, layer))| {
                layer.layer_surface().send_close();
                surface.clone()
            })
            .collect();
        for surface in surfaces {
            self.remove_layer(&surface);
        }
    }

    pub(super) fn remove_layer(&mut self, surface: &WlSurface) {
        if let Some((output, layer)) = self.layer_surfaces.remove(surface) {
            layer_map_for_output(&output).unmap_layer(&layer);
            self.events.push_back(WlEvent::LayersChanged);
        }
    }

    pub(super) fn layer_commit(
        &mut self,
        surface: &WlSurface,
        mapped: bool,
        was_mapped: bool,
    ) -> bool {
        let Some((output, layer)) = self.layer_surfaces.get(surface) else {
            return true;
        };
        let protocol = layer.layer_surface();
        if mapped && !protocol.ensure_configured() {
            return false;
        }
        let mut map = layer_map_for_output(output);
        if was_mapped && !mapped {
            map.unmap_layer(layer);
            with_states(surface, |states| {
                states
                    .data_map
                    .get::<LayerSurfaceData>()
                    .expect("layer surface has compositor state")
                    .lock()
                    .expect("layer surface has compositor state")
                    .initial_configure_sent = false;
            });
        } else if mapped {
            if was_mapped {
                map.arrange();
            } else {
                map.map_layer(layer)
                    .expect("layer belongs to its requested output");
            }
        } else {
            // Let Smithay supply the initial dimensions after anchors and margins are committed.
            let sent = with_states(surface, |states| {
                states
                    .data_map
                    .get::<LayerSurfaceData>()
                    .expect("layer surface has compositor state")
                    .lock()
                    .expect("layer surface has compositor state")
                    .initial_configure_sent
            });
            if !sent {
                map.map_layer(layer)
                    .expect("layer belongs to its requested output");
                protocol.send_configure();
                map.unmap_layer(layer);
            }
            return true;
        }
        self.events.push_back(WlEvent::LayersChanged);
        true
    }
}

impl super::WaylandControl {
    pub(super) fn layer_output(
        &self,
        viewport: usize,
        physical: Option<usize>,
    ) -> &smithay::output::Output {
        match physical {
            Some(id) => &self.state.outputs[id],
            None => &self.state.viewport_outputs[&viewport].0,
        }
    }

    pub fn mapped_layers(
        &self,
        viewport: usize,
        physical: Option<usize>,
    ) -> Vec<(LayerSurface, [i32; 2])> {
        let output = self.layer_output(viewport, physical);
        let map = layer_map_for_output(output);
        let mut result = Vec::new();
        for kind in [Layer::Background, Layer::Bottom, Layer::Top, Layer::Overlay] {
            for layer in map.layers_on(kind) {
                let origin = map
                    .layer_geometry(layer)
                    .expect("layer geometry is available")
                    .loc
                    - layer.bbox().loc;
                result.push((layer.clone(), [origin.x, origin.y]));
            }
        }
        result
    }
}
