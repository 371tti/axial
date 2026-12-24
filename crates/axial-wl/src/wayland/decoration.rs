//! Negotiate decorations without cropping application content.
use super::{ProtocolState, ToplevelSurface, WlSurface};
use smithay::{
    reexports::{
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::{
            Error, Mode,
        },
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::{
            Mode as KdeMode, OrgKdeKwinServerDecoration,
        },
        wayland_server::{Resource, WEnum},
    },
    wayland::shell::{
        kde::decoration::{KdeDecorationHandler, KdeDecorationState},
        xdg::decoration::XdgDecorationHandler,
    },
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Decorations {
    #[default]
    None,
    Client,
}

smithay::delegate_xdg_decoration!(ProtocolState);
smithay::delegate_kde_decoration!(ProtocolState);

impl XdgDecorationHandler for ProtocolState {
    fn new_decoration(&mut self, top: ToplevelSurface) {
        if self
            .foreign_toplevel_handles
            .contains_key(&top.wl_surface().id())
        {
            top.xdg_toplevel().post_error(
                Error::UnconfiguredBuffer,
                "decoration v1 must be created before mapping",
            );
            return;
        }
        // Smithay tracks the initial event per toplevel, even after object recreation.
        with_states(top.wl_surface(), |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .expect("toplevel has compositor state")
                .lock()
                .expect("XDG toplevel state lock is not poisoned")
                .initial_decoration_configure_sent = false;
        });
        let mode = match self.decorations {
            Decorations::None => Mode::ServerSide,
            Decorations::Client => Mode::ClientSide,
        };
        top.with_pending_state(|state| state.decoration_mode = Some(mode));
        configure(&top);
    }

    fn request_mode(&mut self, top: ToplevelSurface, _: Mode) {
        configure(&top);
    }

    fn unset_mode(&mut self, top: ToplevelSurface) {
        configure(&top);
    }
}

fn configure(top: &ToplevelSurface) {
    // The first configure belongs to the initial empty surface commit.
    if top.alive() && top.is_initial_configure_sent() {
        top.send_configure();
    }
}

impl Decorations {
    fn kde(self) -> KdeMode {
        match self {
            Self::None => KdeMode::None,
            Self::Client => KdeMode::Client,
        }
    }
}

impl KdeDecorationHandler for ProtocolState {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.kde_decoration
    }

    fn new_decoration(&mut self, _: &WlSurface, decoration: &OrgKdeKwinServerDecoration) {
        decoration.mode(self.decorations.kde());
    }

    fn request_mode(
        &mut self,
        _: &WlSurface,
        decoration: &OrgKdeKwinServerDecoration,
        mode: WEnum<KdeMode>,
    ) {
        // Do not echo an acknowledgement of the mode we already sent.
        if let WEnum::Value(requested) = mode
            && requested != self.decorations.kde()
        {
            decoration.mode(if requested == KdeMode::None {
                requested
            } else {
                self.decorations.kde()
            });
        }
    }
}
