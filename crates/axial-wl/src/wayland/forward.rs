//! Forward unmodified interfaces to Smithay. Axial also intercepts individual
//! requests (surface commits, seat routing, private outputs), so the blanket
//! delegate_dispatch2! implementation would overlap our Dispatch impls.
use super::ProtocolState;
use smithay::{
    reexports::{
        wayland_protocols::{ext, wp, xdg, xwayland},
        wayland_protocols_misc as misc, wayland_protocols_wlr as wlr,
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
            backend::ClientId, protocol as wl,
        },
    },
    wayland::{Dispatch2, GlobalDispatch2},
};

pub(super) trait Forward<U>: Resource {}
pub(super) struct Bind<U>(U);

impl<I: Forward<U>, U: Dispatch2<I, Self>> Dispatch<I, U> for ProtocolState {
    fn request(
        state: &mut Self,
        client: &Client,
        object: &I,
        request: I::Request,
        data: &U,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        data.request(state, client, object, request, display, init)
    }
    fn destroyed(state: &mut Self, client: ClientId, object: &I, data: &U) {
        data.destroyed(state, client, object)
    }
}
impl<I: Forward<Bind<U>>, U: GlobalDispatch2<I, Self>> GlobalDispatch<I, U> for ProtocolState {
    fn bind(
        state: &mut Self,
        display: &DisplayHandle,
        client: &Client,
        resource: New<I>,
        data: &U,
        init: &mut DataInit<'_, Self>,
    ) {
        data.bind(state, display, client, resource, init)
    }
    fn can_view(client: Client, data: &U) -> bool {
        data.can_view(&client)
    }
}

macro_rules! forward {
    ($($interface:path),* $(,)?) => {
        $(impl<U> Forward<U> for $interface {})*
    };
}

forward!(
    ext::data_control::v1::server::ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext::data_control::v1::server::ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext::data_control::v1::server::ext_data_control_source_v1::ExtDataControlSourceV1,
    ext::foreign_toplevel_list::v1::server::ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1,
    ext::foreign_toplevel_list::v1::server::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
    wp::alpha_modifier::v1::server::wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1,
    wp::alpha_modifier::v1::server::wp_alpha_modifier_v1::WpAlphaModifierV1,
    wp::content_type::v1::server::wp_content_type_manager_v1::WpContentTypeManagerV1,
    wp::content_type::v1::server::wp_content_type_v1::WpContentTypeV1,
    wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
    wp::cursor_shape::v1::server::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    wp::idle_inhibit::zv1::server::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
    wp::idle_inhibit::zv1::server::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
    wp::keyboard_shortcuts_inhibit::zv1::server::zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
    wp::keyboard_shortcuts_inhibit::zv1::server::zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1,
    wp::linux_dmabuf::zv1::server::zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1,
    wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1::ZwpLinuxDmabufFeedbackV1,
    wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    wp::pointer_constraints::zv1::server::zwp_confined_pointer_v1::ZwpConfinedPointerV1,
    wp::pointer_constraints::zv1::server::zwp_locked_pointer_v1::ZwpLockedPointerV1,
    wp::pointer_constraints::zv1::server::zwp_pointer_constraints_v1::ZwpPointerConstraintsV1,
    wp::pointer_gestures::zv1::server::zwp_pointer_gesture_hold_v1::ZwpPointerGestureHoldV1,
    wp::pointer_gestures::zv1::server::zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1,
    wp::pointer_gestures::zv1::server::zwp_pointer_gesture_swipe_v1::ZwpPointerGestureSwipeV1,
    wp::pointer_gestures::zv1::server::zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
    wp::presentation_time::server::wp_presentation::WpPresentation,
    wp::presentation_time::server::wp_presentation_feedback::WpPresentationFeedback,
    wp::primary_selection::zv1::server::zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
    wp::primary_selection::zv1::server::zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1,
    wp::primary_selection::zv1::server::zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1,
    wp::relative_pointer::zv1::server::zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
    wp::relative_pointer::zv1::server::zwp_relative_pointer_v1::ZwpRelativePointerV1,
    wp::single_pixel_buffer::v1::server::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
    wp::viewporter::server::wp_viewport::WpViewport,
    wp::viewporter::server::wp_viewporter::WpViewporter,
    xdg::activation::v1::server::xdg_activation_token_v1::XdgActivationTokenV1,
    xdg::activation::v1::server::xdg_activation_v1::XdgActivationV1,
    xdg::decoration::zv1::server::zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
    xdg::dialog::v1::server::xdg_dialog_v1::XdgDialogV1,
    xdg::dialog::v1::server::xdg_wm_dialog_v1::XdgWmDialogV1,
    xdg::system_bell::v1::server::xdg_system_bell_v1::XdgSystemBellV1,
    xdg::toplevel_tag::v1::server::xdg_toplevel_tag_manager_v1::XdgToplevelTagManagerV1,
    xwayland::shell::v1::server::xwayland_shell_v1::XwaylandShellV1,
    xwayland::shell::v1::server::xwayland_surface_v1::XwaylandSurfaceV1,
    misc::server_decoration::server::org_kde_kwin_server_decoration::OrgKdeKwinServerDecoration,
    misc::server_decoration::server::org_kde_kwin_server_decoration_manager::OrgKdeKwinServerDecorationManager,
    wlr::data_control::v1::server::zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    wlr::data_control::v1::server::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    wlr::data_control::v1::server::zwlr_data_control_source_v1::ZwlrDataControlSourceV1,
    wlr::layer_shell::v1::server::zwlr_layer_shell_v1::ZwlrLayerShellV1,
    wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    wl::wl_buffer::WlBuffer,
    wl::wl_data_device::WlDataDevice,
    wl::wl_data_device_manager::WlDataDeviceManager,
    wl::wl_data_source::WlDataSource,
);
