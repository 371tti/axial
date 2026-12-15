//! A handle can be imported more than once and each import can parent many children.
use super::{ProtocolState, WlSurface};
use smithay::{
    reexports::{
        wayland_protocols::xdg::foreign::zv2::server::{
            zxdg_exported_v2::{self as exported, ZxdgExportedV2 as Exported},
            zxdg_exporter_v2::{self as exporter, ZxdgExporterV2 as Exporter},
            zxdg_imported_v2::{self as imported, ZxdgImportedV2 as Imported},
            zxdg_importer_v2::{self as importer, ZxdgImporterV2 as Importer},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
            backend::ClientId,
        },
    },
    wayland::{
        compositor::with_states,
        shell::{is_valid_parent, xdg::XdgToplevelSurfaceData},
    },
};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Foreign {
    exports: HashMap<String, WlSurface>,
    imports: HashMap<Imported, String>,
    // Only the most recent set_parent_of owns a given relationship.
    pub children: HashMap<WlSurface, Imported>,
}

fn set_parent(child: &WlSurface, parent: Option<WlSurface>) {
    with_states(child, |s| {
        s.data_map
            .get::<XdgToplevelSurfaceData>()
            .unwrap()
            .lock()
            .unwrap()
            .parent = parent;
    });
}

impl Foreign {
    fn clear_orphans(&mut self) {
        self.children.retain(|child, owner| {
            if self.imports.contains_key(owner) {
                return true;
            }
            if child.is_alive() {
                set_parent(child, None);
            }
            false
        });
    }

    fn revoke(&mut self, key: &str) {
        if self.exports.remove(key).is_none() {
            return;
        }
        self.imports.retain(|import, k| {
            if k != key {
                return true;
            }
            if import.is_alive() {
                import.destroyed();
            }
            false
        });
        self.clear_orphans();
    }

    pub fn remove_surface(&mut self, surface: &WlSurface) {
        self.children.remove(surface);
        let keys: Vec<_> = self
            .exports
            .iter()
            .filter(|(_, v)| *v == surface)
            .map(|(k, _)| k.clone())
            .collect();
        for k in keys {
            self.revoke(&k);
        }
    }
}

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Exporter, _>(1, ());
    display.create_global::<ProtocolState, Importer, _>(1, ());
}

impl GlobalDispatch<Exporter, ()> for ProtocolState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<Exporter>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(id, ());
    }
}
impl GlobalDispatch<Importer, ()> for ProtocolState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<Importer>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(id, ());
    }
}
impl ProtocolState {
    fn has_toplevel(&self, surface: &WlSurface) -> bool {
        self.shell
            .toplevel_surfaces()
            .iter()
            .any(|top| top.wl_surface() == surface)
    }
}
impl Dispatch<Exporter, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Exporter,
        request: exporter::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let exporter::Request::ExportToplevel { id, surface } = request {
            if !state.has_toplevel(&surface) {
                init.post_error(id, exporter::Error::InvalidSurface, "expected xdg_toplevel");
                return;
            }
            let mut bytes = [0; 16];
            if let Err(err) = getrandom::fill(&mut bytes) {
                init.post_error(id, 0u32, format!("cannot allocate foreign handle: {err}"));
                return;
            }
            let key = format!("{:032x}", u128::from_ne_bytes(bytes));
            state.foreign.exports.insert(key.clone(), surface);
            init.init(id, key.clone()).handle(key);
        }
    }
}
impl Dispatch<Exported, String> for ProtocolState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &Exported,
        _: exported::Request,
        _: &String,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
    fn destroyed(state: &mut Self, _: ClientId, _: &Exported, key: &String) {
        state.foreign.revoke(key);
    }
}
impl Dispatch<Importer, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Importer,
        request: importer::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let importer::Request::ImportToplevel { id, handle } = request {
            let import = init.init(id, ());
            if state.foreign.exports.contains_key(&handle) {
                state.foreign.imports.insert(import, handle);
            } else {
                import.destroyed();
            }
        }
    }
}
impl Dispatch<Imported, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        import: &Imported,
        request: imported::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let imported::Request::SetParentOf { surface } = request {
            let Some(key) = state.foreign.imports.get(import) else {
                return;
            };
            let parent = &state.foreign.exports[key];
            if !state.has_toplevel(&surface) || !is_valid_parent(&surface, parent) {
                import.post_error(
                    imported::Error::InvalidSurface,
                    "invalid toplevel or parent cycle",
                );
                return;
            }
            set_parent(&surface, Some(parent.clone()));
            state.foreign.children.insert(surface, import.clone());
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, import: &Imported, _: &()) {
        if state.foreign.imports.remove(import).is_some() {
            state.foreign.clear_orphans();
        }
    }
}
