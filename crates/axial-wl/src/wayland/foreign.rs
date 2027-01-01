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
        wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId},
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
            .expect("foreign parent assignment requires an XDG toplevel child")
            .lock()
            .expect("XDG child lock poisoned while assigning a foreign parent")
            .parent = parent;
    });
}

impl ProtocolState {
    fn clear_orphans(&mut self) {
        self.foreign.children.retain(|child, owner| {
            if self.foreign.imports.contains_key(owner) {
                return true;
            }
            if child.is_alive() {
                set_parent(child, None);
                self.metadata_changed = true;
            }
            false
        });
    }

    fn revoke_imports(&mut self) {
        self.foreign.imports.retain(|import, k| {
            if self.foreign.exports.contains_key(k) {
                return true;
            }
            if import.is_alive() {
                import.destroyed();
            }
            false
        });
        self.clear_orphans();
    }

    pub(super) fn remove_foreign_surface(&mut self, surface: &WlSurface) {
        self.foreign.children.remove(surface);
        let exports = &mut self.foreign.exports;
        let count = exports.len();
        exports.retain(|_, v| v != surface);
        if exports.len() != count {
            self.revoke_imports();
        }
    }
}

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<ProtocolState, Exporter, _>(1, ());
    display.create_global::<ProtocolState, Importer, _>(1, ());
}

bind_global!(Exporter);
bind_global!(Importer);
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
        exporter: &Exporter,
        request: exporter::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let exporter::Request::ExportToplevel { id, surface } = request {
            if !state.has_toplevel(&surface) {
                exporter.post_error(exporter::Error::InvalidSurface, "expected xdg_toplevel");
                return;
            }
            let mut bytes = [0; 16];
            if let Err(err) = getrandom::fill(&mut bytes) {
                super::reject(exporter, &format!("cannot allocate foreign handle: {err}"));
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
        if state.foreign.exports.remove(key).is_some() {
            state.revoke_imports();
        }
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
            state.metadata_changed = true;
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, import: &Imported, _: &()) {
        if state.foreign.imports.remove(import).is_some() {
            state.clear_orphans();
        }
    }
}
