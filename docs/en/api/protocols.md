# Wayland interfaces and messages

[日本語](../../jp/api/protocols.md) · [Contents](../index.md)

**Check the [Wayland API](wayland.md) for advertised versions and access rules.** The version column here gives the maximum in the reference XML. For example, the XML lists a `warp` event for `wl_pointer`, but Axial clients using `wl_seat` v9 cannot receive it.

Yes includes partial and conditional support. No covers unavailable, unimplemented and unverified interfaces. Requests go from client to server. Events travel in the other direction. Both columns include all message names in the XML regardless of support.

The inventory covers [Wayland Core](https://wayland.freedesktop.org/docs/html/apa.html) 1.26.0, [wayland-protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) 1.50, [wayland-rs](https://github.com/Smithay/wayland-rs) wlr, misc and plasma 0.3.12, experimental 20250721.0.1 and `/usr/share/wayland-eglstream` on the development system. Across 108 external XML files, Axial supports 135 of 277 distinct interface names. Legacy xdg-shell v5 is incompatible with its stable namesake. Both DMA-BUF entries share an implementation.

[Core](#core) · [Stable](#stable) · [Staging](#staging) · [Unstable](#unstable) · [wlroots](#wlroots) · [Misc](#misc) · [Experimental](#experimental) · [KDE Plasma](#kde-plasma) · [DRM and EGLStream](#drm-and-eglstream) · [axial-settings-v1](#axial-settings-v1)

## Core

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| [wayland](https://gitlab.freedesktop.org/wayland/wayland/-/blob/1.26.0/protocol/wayland.xml) | `wl_display` | 1 | Yes | `sync`, `get_registry` | `error`, `delete_id` |
|  | `wl_registry` | 1 | Yes | `bind` | `global`, `global_remove` |
|  | `wl_callback` | 1 | Yes | — | `done` |
|  | `wl_compositor` | 7 | Yes | `create_surface`, `create_region`, `release` | — |
|  | `wl_shm_pool` | 3 | Yes | `create_buffer`, `destroy`, `resize` | — |
|  | `wl_shm` | 3 | Yes | `create_pool`, `release` | `format` |
|  | `wl_buffer` | 1 | Yes | `destroy` | `release` |
|  | `wl_data_offer` | 4 | Yes | `accept`, `receive`, `destroy`, `finish`, `set_actions` | `offer`, `source_actions`, `action` |
|  | `wl_data_source` | 4 | Yes | `offer`, `destroy`, `set_actions` | `target`, `send`, `cancelled`, `dnd_drop_performed`, `dnd_finished`, `action` |
|  | `wl_data_device` | 4 | Yes | `start_drag`, `set_selection`, `release` | `data_offer`, `enter`, `leave`, `motion`, `drop`, `selection` |
|  | `wl_data_device_manager` | 4 | Yes | `create_data_source`, `get_data_device`, `release` | — |
|  | `wl_shell` | 1 | No | `get_shell_surface` | — |
|  | `wl_shell_surface` | 1 | No | `pong`, `move`, `resize`, `set_toplevel`, `set_transient`, `set_fullscreen`, `set_popup`, `set_maximized`, `set_title`, `set_class` | `ping`, `configure`, `popup_done` |
|  | `wl_surface` | 7 | Yes | `destroy`, `attach`, `damage`, `frame`, `set_opaque_region`, `set_input_region`, `commit`, `set_buffer_transform`, `set_buffer_scale`, `damage_buffer`, `offset`, `get_release` | `enter`, `leave`, `preferred_buffer_scale`, `preferred_buffer_transform` |
|  | `wl_seat` | 11 | Yes | `get_pointer`, `get_keyboard`, `get_touch`, `release` | `capabilities`, `name` |
|  | `wl_pointer` | 11 | Yes | `set_cursor`, `release` | `enter`, `leave`, `motion`, `button`, `axis`, `frame`, `axis_source`, `axis_stop`, `axis_discrete`, `axis_value120`, `axis_relative_direction`, `warp` |
|  | `wl_keyboard` | 11 | Yes | `release` | `keymap`, `enter`, `leave`, `key`, `modifiers`, `repeat_info` |
|  | `wl_touch` | 11 | No | `release` | `down`, `up`, `motion`, `frame`, `cancel`, `shape`, `orientation` |
|  | `wl_output` | 4 | Yes | `release` | `geometry`, `mode`, `done`, `scale`, `name`, `description` |
|  | `wl_region` | 7 | Yes | `destroy`, `add`, `subtract` | — |
|  | `wl_subcompositor` | 1 | Yes | `destroy`, `get_subsurface` | — |
|  | `wl_subsurface` | 1 | Yes | `destroy`, `set_position`, `place_above`, `place_below`, `set_sync`, `set_desync` | — |
|  | `wl_fixes` | 2 | Yes | `destroy`, `destroy_registry`, `ack_global_remove` | — |

## Stable

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| [linux-dmabuf-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/linux-dmabuf/linux-dmabuf-v1.xml) | `zwp_linux_dmabuf_v1` | 6 | Yes | `destroy`, `create_params`, `get_default_feedback`, `get_surface_feedback` | `format`, `modifier` |
|  | `zwp_linux_buffer_params_v1` | 6 | Yes | `destroy`, `add`, `create`, `create_immed`, `set_sampling_device` | `created`, `failed` |
|  | `zwp_linux_dmabuf_feedback_v1` | 6 | Yes | `destroy` | `done`, `format_table`, `main_device`, `tranche_done`, `tranche_target_device`, `tranche_formats`, `tranche_flags` |
| [presentation-time](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/presentation-time/presentation-time.xml) | `wp_presentation` | 3 | Yes | `destroy`, `feedback` | `clock_id` |
|  | `wp_presentation_feedback` | 3 | Yes | — | `sync_output`, `presented`, `discarded` |
| [tablet-v2](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/tablet/tablet-v2.xml) | `zwp_tablet_manager_v2` | 2 | No | `get_tablet_seat`, `destroy` | — |
|  | `zwp_tablet_seat_v2` | 2 | No | `destroy` | `tablet_added`, `tool_added`, `pad_added` |
|  | `zwp_tablet_tool_v2` | 2 | No | `set_cursor`, `destroy` | `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame` |
|  | `zwp_tablet_v2` | 2 | No | `destroy` | `name`, `id`, `path`, `done`, `removed`, `bustype` |
|  | `zwp_tablet_pad_ring_v2` | 2 | No | `set_feedback`, `destroy` | `source`, `angle`, `stop`, `frame` |
|  | `zwp_tablet_pad_strip_v2` | 2 | No | `set_feedback`, `destroy` | `source`, `position`, `stop`, `frame` |
|  | `zwp_tablet_pad_group_v2` | 2 | No | `destroy` | `buttons`, `ring`, `strip`, `modes`, `done`, `mode_switch`, `dial` |
|  | `zwp_tablet_pad_v2` | 2 | No | `set_feedback`, `destroy` | `group`, `path`, `buttons`, `done`, `button`, `enter`, `leave`, `removed` |
|  | `zwp_tablet_pad_dial_v2` | 2 | No | `set_feedback`, `destroy` | `delta`, `frame` |
| [viewporter](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/viewporter/viewporter.xml) | `wp_viewporter` | 1 | Yes | `destroy`, `get_viewport` | — |
|  | `wp_viewport` | 1 | Yes | `destroy`, `set_source`, `set_destination` | — |
| [xdg-shell](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/xdg-shell/xdg-shell.xml) | `xdg_wm_base` | 7 | Yes | `destroy`, `create_positioner`, `get_xdg_surface`, `pong` | `ping` |
|  | `xdg_positioner` | 7 | Yes | `destroy`, `set_size`, `set_anchor_rect`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset`, `set_reactive`, `set_parent_size`, `set_parent_configure` | — |
|  | `xdg_surface` | 7 | Yes | `destroy`, `get_toplevel`, `get_popup`, `set_window_geometry`, `ack_configure` | `configure` |
|  | `xdg_toplevel` | 7 | Yes | `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `set_max_size`, `set_min_size`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized` | `configure`, `close`, `configure_bounds`, `wm_capabilities` |
|  | `xdg_popup` | 7 | Yes | `destroy`, `grab`, `reposition` | `configure`, `popup_done`, `repositioned` |

## Staging

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| [alpha-modifier-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/alpha-modifier/alpha-modifier-v1.xml) | `wp_alpha_modifier_v1` | 1 | Yes | `destroy`, `get_surface` | — |
|  | `wp_alpha_modifier_surface_v1` | 1 | Yes | `destroy`, `set_multiplier` | — |
| [color-management-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/color-management/color-management-v1.xml) | `wp_color_manager_v1` | 3 | No | `destroy`, `get_output`, `get_surface`, `get_surface_feedback`, `create_icc_creator`, `create_parametric_creator`, `create_windows_scrgb`, `get_image_description`, `create_windows_bt2100` | `supported_intent`, `supported_feature`, `supported_tf_named`, `supported_primaries_named`, `done` |
|  | `wp_color_management_output_v1` | 3 | No | `destroy`, `get_image_description` | `image_description_changed` |
|  | `wp_color_management_surface_v1` | 3 | No | `destroy`, `set_image_description`, `unset_image_description` | — |
|  | `wp_color_management_surface_feedback_v1` | 3 | No | `destroy`, `get_preferred`, `get_preferred_parametric` | `preferred_changed`, `preferred_changed2` |
|  | `wp_image_description_creator_icc_v1` | 3 | No | `create`, `set_icc_file` | — |
|  | `wp_image_description_creator_params_v1` | 3 | No | `create`, `set_tf_named`, `set_tf_power`, `set_primaries_named`, `set_primaries`, `set_luminances`, `set_mastering_display_primaries`, `set_mastering_luminance`, `set_max_cll`, `set_max_fall` | — |
|  | `wp_image_description_v1` | 3 | No | `destroy`, `get_information` | `failed`, `ready`, `ready2` |
|  | `wp_image_description_info_v1` | 3 | No | — | `done`, `icc_file`, `primaries`, `primaries_named`, `tf_power`, `tf_named`, `luminances`, `target_primaries`, `target_luminance`, `target_max_cll`, `target_max_fall` |
|  | `wp_image_description_reference_v1` | 1 | No | `destroy` | — |
| [color-representation-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/color-representation/color-representation-v1.xml) | `wp_color_representation_manager_v1` | 1 | No | `destroy`, `get_surface` | `supported_alpha_mode`, `supported_coefficients_and_ranges`, `done` |
|  | `wp_color_representation_surface_v1` | 1 | No | `destroy`, `set_alpha_mode`, `set_coefficients_and_range`, `set_chroma_location` | — |
| [commit-timing-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/commit-timing/commit-timing-v1.xml) | `wp_commit_timing_manager_v1` | 1 | No | `destroy`, `get_timer` | — |
|  | `wp_commit_timer_v1` | 1 | No | `set_timestamp`, `destroy` | — |
| [content-type-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/content-type/content-type-v1.xml) | `wp_content_type_manager_v1` | 1 | Yes | `destroy`, `get_surface_content_type` | — |
|  | `wp_content_type_v1` | 1 | Yes | `destroy`, `set_content_type` | — |
| [cursor-shape-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/cursor-shape/cursor-shape-v1.xml) | `wp_cursor_shape_manager_v1` | 2 | Yes | `destroy`, `get_pointer`, `get_tablet_tool_v2` | — |
|  | `wp_cursor_shape_device_v1` | 2 | Yes | `destroy`, `set_shape` | — |
| [drm-lease-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/drm-lease/drm-lease-v1.xml) | `wp_drm_lease_device_v1` | 1 | No | `create_lease_request`, `release` | `drm_fd`, `connector`, `done`, `released` |
|  | `wp_drm_lease_connector_v1` | 1 | No | `destroy` | `name`, `description`, `connector_id`, `done`, `withdrawn` |
|  | `wp_drm_lease_request_v1` | 1 | No | `request_connector`, `submit` | — |
|  | `wp_drm_lease_v1` | 1 | No | `destroy` | `lease_fd`, `finished` |
| [ext-background-effect-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-background-effect/ext-background-effect-v1.xml) | `ext_background_effect_manager_v1` | 1 | Yes | `destroy`, `get_background_effect` | `capabilities` |
|  | `ext_background_effect_surface_v1` | 1 | Yes | `destroy`, `set_blur_region` | — |
| [ext-data-control-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-data-control/ext-data-control-v1.xml) | `ext_data_control_manager_v1` | 1 | Yes | `create_data_source`, `get_data_device`, `destroy` | — |
|  | `ext_data_control_device_v1` | 1 | Yes | `set_selection`, `destroy`, `set_primary_selection` | `data_offer`, `selection`, `finished`, `primary_selection` |
|  | `ext_data_control_source_v1` | 1 | Yes | `offer`, `destroy` | `send`, `cancelled` |
|  | `ext_data_control_offer_v1` | 1 | Yes | `receive`, `destroy` | `offer` |
| [ext-foreign-toplevel-list-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-foreign-toplevel-list/ext-foreign-toplevel-list-v1.xml) | `ext_foreign_toplevel_list_v1` | 1 | Yes | `stop`, `destroy` | `toplevel`, `finished` |
|  | `ext_foreign_toplevel_handle_v1` | 1 | Yes | `destroy` | `closed`, `done`, `title`, `app_id`, `identifier` |
| [ext-idle-notify-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-idle-notify/ext-idle-notify-v1.xml) | `ext_idle_notifier_v1` | 2 | Yes | `destroy`, `get_idle_notification`, `get_input_idle_notification` | — |
|  | `ext_idle_notification_v1` | 2 | Yes | `destroy` | `idled`, `resumed` |
| [ext-image-capture-source-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-image-capture-source/ext-image-capture-source-v1.xml) | `ext_image_capture_source_v1` | 1 | Yes | `destroy` | — |
|  | `ext_output_image_capture_source_manager_v1` | 1 | Yes | `create_source`, `destroy` | — |
|  | `ext_foreign_toplevel_image_capture_source_manager_v1` | 1 | Yes | `create_source`, `destroy` | — |
| [ext-image-copy-capture-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-image-copy-capture/ext-image-copy-capture-v1.xml) | `ext_image_copy_capture_manager_v1` | 1 | Yes | `create_session`, `create_pointer_cursor_session`, `destroy` | — |
|  | `ext_image_copy_capture_session_v1` | 1 | Yes | `create_frame`, `destroy` | `buffer_size`, `shm_format`, `dmabuf_device`, `dmabuf_format`, `done`, `stopped` |
|  | `ext_image_copy_capture_frame_v1` | 1 | Yes | `destroy`, `attach_buffer`, `damage_buffer`, `capture` | `transform`, `damage`, `presentation_time`, `ready`, `failed` |
|  | `ext_image_copy_capture_cursor_session_v1` | 1 | Yes | `destroy`, `get_capture_session` | `enter`, `leave`, `position`, `hotspot` |
| [ext-session-lock-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-session-lock/ext-session-lock-v1.xml) | `ext_session_lock_manager_v1` | 1 | Yes | `destroy`, `lock` | — |
|  | `ext_session_lock_v1` | 1 | Yes | `destroy`, `get_lock_surface`, `unlock_and_destroy` | `locked`, `finished` |
|  | `ext_session_lock_surface_v1` | 1 | Yes | `destroy`, `ack_configure` | `configure` |
| [ext-transient-seat-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-transient-seat/ext-transient-seat-v1.xml) | `ext_transient_seat_manager_v1` | 1 | No | `create`, `destroy` | — |
|  | `ext_transient_seat_v1` | 1 | No | `destroy` | `ready`, `denied` |
| [ext-workspace-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-workspace/ext-workspace-v1.xml) | `ext_workspace_manager_v1` | 1 | Yes | `commit`, `stop` | `workspace_group`, `workspace`, `done`, `finished` |
|  | `ext_workspace_group_handle_v1` | 1 | Yes | `create_workspace`, `destroy` | `capabilities`, `output_enter`, `output_leave`, `workspace_enter`, `workspace_leave`, `removed` |
|  | `ext_workspace_handle_v1` | 1 | Yes | `destroy`, `activate`, `deactivate`, `assign`, `remove` | `id`, `name`, `coordinates`, `state`, `capabilities`, `removed` |
| [fifo-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/fifo/fifo-v1.xml) | `wp_fifo_manager_v1` | 1 | No | `destroy`, `get_fifo` | — |
|  | `wp_fifo_v1` | 1 | No | `set_barrier`, `wait_barrier`, `destroy` | — |
| [fractional-scale-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/fractional-scale/fractional-scale-v1.xml) | `wp_fractional_scale_manager_v1` | 1 | No | `destroy`, `get_fractional_scale` | — |
|  | `wp_fractional_scale_v1` | 1 | No | `destroy` | `preferred_scale` |
| [linux-drm-syncobj-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/linux-drm-syncobj/linux-drm-syncobj-v1.xml) | `wp_linux_drm_syncobj_manager_v1` | 1 | Yes | `destroy`, `get_surface`, `import_timeline` | — |
|  | `wp_linux_drm_syncobj_timeline_v1` | 1 | Yes | `destroy` | — |
|  | `wp_linux_drm_syncobj_surface_v1` | 1 | Yes | `destroy`, `set_acquire_point`, `set_release_point` | — |
| [pointer-warp-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/pointer-warp/pointer-warp-v1.xml) | `wp_pointer_warp_v1` | 1 | Yes | `destroy`, `warp_pointer` | — |
| [security-context-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/security-context/security-context-v1.xml) | `wp_security_context_manager_v1` | 1 | No | `destroy`, `create_listener` | — |
|  | `wp_security_context_v1` | 1 | No | `destroy`, `set_sandbox_engine`, `set_app_id`, `set_instance_id`, `commit` | — |
| [single-pixel-buffer-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/single-pixel-buffer/single-pixel-buffer-v1.xml) | `wp_single_pixel_buffer_manager_v1` | 1 | Yes | `destroy`, `create_u32_rgba_buffer` | — |
| [tearing-control-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/tearing-control/tearing-control-v1.xml) | `wp_tearing_control_manager_v1` | 1 | No | `destroy`, `get_tearing_control` | — |
|  | `wp_tearing_control_v1` | 1 | No | `set_presentation_hint`, `destroy` | — |
| [xdg-activation-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-activation/xdg-activation-v1.xml) | `xdg_activation_v1` | 1 | Yes | `destroy`, `get_activation_token`, `activate` | — |
|  | `xdg_activation_token_v1` | 1 | Yes | `set_serial`, `set_app_id`, `set_surface`, `commit`, `destroy` | `done` |
| [xdg-dialog-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-dialog/xdg-dialog-v1.xml) | `xdg_wm_dialog_v1` | 1 | Yes | `destroy`, `get_xdg_dialog` | — |
|  | `xdg_dialog_v1` | 1 | Yes | `destroy`, `set_modal`, `unset_modal` | — |
| [xdg-session-management-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-session-management/xdg-session-management-v1.xml) | `xdg_session_manager_v1` | 1 | No | `destroy`, `get_session` | — |
|  | `xdg_session_v1` | 1 | No | `destroy`, `remove`, `add_toplevel`, `restore_toplevel`, `remove_toplevel` | `created`, `restored`, `replaced` |
|  | `xdg_toplevel_session_v1` | 1 | No | `destroy`, `rename` | `restored` |
| [xdg-system-bell-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-system-bell/xdg-system-bell-v1.xml) | `xdg_system_bell_v1` | 1 | Yes | `destroy`, `ring` | — |
| [xdg-toplevel-drag-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-toplevel-drag/xdg-toplevel-drag-v1.xml) | `xdg_toplevel_drag_manager_v1` | 1 | Yes | `destroy`, `get_xdg_toplevel_drag` | — |
|  | `xdg_toplevel_drag_v1` | 1 | Yes | `destroy`, `attach` | — |
| [xdg-toplevel-icon-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-toplevel-icon/xdg-toplevel-icon-v1.xml) | `xdg_toplevel_icon_manager_v1` | 1 | Yes | `destroy`, `create_icon`, `set_icon` | `icon_size`, `done` |
|  | `xdg_toplevel_icon_v1` | 1 | Yes | `destroy`, `set_name`, `add_buffer` | — |
| [xdg-toplevel-tag-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-toplevel-tag/xdg-toplevel-tag-v1.xml) | `xdg_toplevel_tag_manager_v1` | 1 | Yes | `destroy`, `set_toplevel_tag`, `set_toplevel_description` | — |
| [xwayland-shell-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xwayland-shell/xwayland-shell-v1.xml) | `xwayland_shell_v1` | 1 | Yes | `destroy`, `get_xwayland_surface` | — |
|  | `xwayland_surface_v1` | 1 | Yes | `set_serial`, `destroy` | — |

## Unstable

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| [fullscreen-shell-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/fullscreen-shell/fullscreen-shell-unstable-v1.xml) | `zwp_fullscreen_shell_v1` | 1 | No | `release`, `present_surface`, `present_surface_for_mode` | `capability` |
|  | `zwp_fullscreen_shell_mode_feedback_v1` | 1 | No | — | `mode_successful`, `mode_failed`, `present_cancelled` |
| [idle-inhibit-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/idle-inhibit/idle-inhibit-unstable-v1.xml) | `zwp_idle_inhibit_manager_v1` | 1 | Yes | `destroy`, `create_inhibitor` | — |
|  | `zwp_idle_inhibitor_v1` | 1 | Yes | `destroy` | — |
| [input-method-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/input-method/input-method-unstable-v1.xml) | `zwp_input_method_context_v1` | 1 | No | `destroy`, `commit_string`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `delete_surrounding_text`, `cursor_position`, `modifiers_map`, `keysym`, `grab_keyboard`, `key`, `modifiers`, `language`, `text_direction` | `surrounding_text`, `reset`, `content_type`, `invoke_action`, `commit_state`, `preferred_language` |
|  | `zwp_input_method_v1` | 1 | No | — | `activate`, `deactivate` |
|  | `zwp_input_panel_v1` | 1 | No | `get_input_panel_surface` | — |
|  | `zwp_input_panel_surface_v1` | 1 | No | `set_toplevel`, `set_overlay_panel` | — |
| [input-timestamps-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/input-timestamps/input-timestamps-unstable-v1.xml) | `zwp_input_timestamps_manager_v1` | 1 | No | `destroy`, `get_keyboard_timestamps`, `get_pointer_timestamps`, `get_touch_timestamps` | — |
|  | `zwp_input_timestamps_v1` | 1 | No | `destroy` | `timestamp` |
| [keyboard-shortcuts-inhibit-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/keyboard-shortcuts-inhibit/keyboard-shortcuts-inhibit-unstable-v1.xml) | `zwp_keyboard_shortcuts_inhibit_manager_v1` | 1 | Yes | `destroy`, `inhibit_shortcuts` | — |
|  | `zwp_keyboard_shortcuts_inhibitor_v1` | 1 | Yes | `destroy` | `active`, `inactive` |
| [linux-dmabuf-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/linux-dmabuf/linux-dmabuf-unstable-v1.xml) | `zwp_linux_dmabuf_v1` | 5 | Yes | `destroy`, `create_params`, `get_default_feedback`, `get_surface_feedback` | `format`, `modifier` |
|  | `zwp_linux_buffer_params_v1` | 5 | Yes | `destroy`, `add`, `create`, `create_immed` | `created`, `failed` |
|  | `zwp_linux_dmabuf_feedback_v1` | 5 | Yes | `destroy` | `done`, `format_table`, `main_device`, `tranche_done`, `tranche_target_device`, `tranche_formats`, `tranche_flags` |
| [linux-explicit-synchronization-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/linux-explicit-synchronization/linux-explicit-synchronization-unstable-v1.xml) | `zwp_linux_explicit_synchronization_v1` | 2 | No | `destroy`, `get_synchronization` | — |
|  | `zwp_linux_surface_synchronization_v1` | 2 | No | `destroy`, `set_acquire_fence`, `get_release` | — |
|  | `zwp_linux_buffer_release_v1` | 1 | No | — | `fenced_release`, `immediate_release` |
| [pointer-constraints-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/pointer-constraints/pointer-constraints-unstable-v1.xml) | `zwp_pointer_constraints_v1` | 1 | Yes | `destroy`, `lock_pointer`, `confine_pointer` | — |
|  | `zwp_locked_pointer_v1` | 1 | Yes | `destroy`, `set_cursor_position_hint`, `set_region` | `locked`, `unlocked` |
|  | `zwp_confined_pointer_v1` | 1 | Yes | `destroy`, `set_region` | `confined`, `unconfined` |
| [pointer-gestures-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/pointer-gestures/pointer-gestures-unstable-v1.xml) | `zwp_pointer_gestures_v1` | 3 | Yes | `get_swipe_gesture`, `get_pinch_gesture`, `release`, `get_hold_gesture` | — |
|  | `zwp_pointer_gesture_swipe_v1` | 3 | Yes | `destroy` | `begin`, `update`, `end` |
|  | `zwp_pointer_gesture_pinch_v1` | 3 | Yes | `destroy` | `begin`, `update`, `end` |
|  | `zwp_pointer_gesture_hold_v1` | 3 | Yes | `destroy` | `begin`, `end` |
| [primary-selection-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/primary-selection/primary-selection-unstable-v1.xml) | `zwp_primary_selection_device_manager_v1` | 1 | Yes | `create_source`, `get_device`, `destroy` | — |
|  | `zwp_primary_selection_device_v1` | 1 | Yes | `set_selection`, `destroy` | `data_offer`, `selection` |
|  | `zwp_primary_selection_offer_v1` | 1 | Yes | `receive`, `destroy` | `offer` |
|  | `zwp_primary_selection_source_v1` | 1 | Yes | `offer`, `destroy` | `send`, `cancelled` |
| [relative-pointer-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/relative-pointer/relative-pointer-unstable-v1.xml) | `zwp_relative_pointer_manager_v1` | 1 | Yes | `destroy`, `get_relative_pointer` | — |
|  | `zwp_relative_pointer_v1` | 1 | Yes | `destroy` | `relative_motion` |
| [tablet-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/tablet/tablet-unstable-v1.xml) | `zwp_tablet_manager_v1` | 1 | No | `get_tablet_seat`, `destroy` | — |
|  | `zwp_tablet_seat_v1` | 1 | No | `destroy` | `tablet_added`, `tool_added` |
|  | `zwp_tablet_tool_v1` | 1 | No | `set_cursor`, `destroy` | `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame` |
|  | `zwp_tablet_v1` | 1 | No | `destroy` | `name`, `id`, `path`, `done`, `removed` |
| [tablet-unstable-v2](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/tablet/tablet-unstable-v2.xml) | `zwp_tablet_manager_v2` | 1 | No | `get_tablet_seat`, `destroy` | — |
|  | `zwp_tablet_seat_v2` | 1 | No | `destroy` | `tablet_added`, `tool_added`, `pad_added` |
|  | `zwp_tablet_tool_v2` | 1 | No | `set_cursor`, `destroy` | `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame` |
|  | `zwp_tablet_v2` | 1 | No | `destroy` | `name`, `id`, `path`, `done`, `removed` |
|  | `zwp_tablet_pad_ring_v2` | 1 | No | `set_feedback`, `destroy` | `source`, `angle`, `stop`, `frame` |
|  | `zwp_tablet_pad_strip_v2` | 1 | No | `set_feedback`, `destroy` | `source`, `position`, `stop`, `frame` |
|  | `zwp_tablet_pad_group_v2` | 1 | No | `destroy` | `buttons`, `ring`, `strip`, `modes`, `done`, `mode_switch` |
|  | `zwp_tablet_pad_v2` | 1 | No | `set_feedback`, `destroy` | `group`, `path`, `buttons`, `done`, `button`, `enter`, `leave`, `removed` |
| [text-input-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/text-input/text-input-unstable-v1.xml) | `zwp_text_input_v1` | 1 | No | `activate`, `deactivate`, `show_input_panel`, `hide_input_panel`, `reset`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `commit_state`, `invoke_action` | `enter`, `leave`, `modifiers_map`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `keysym`, `language`, `text_direction` |
|  | `zwp_text_input_manager_v1` | 1 | No | `create_text_input` | — |
| [text-input-unstable-v3](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/text-input/text-input-unstable-v3.xml) | `zwp_text_input_v3` | 2 | Yes | `destroy`, `enable`, `disable`, `set_surrounding_text`, `set_text_change_cause`, `set_content_type`, `set_cursor_rectangle`, `commit`, `set_available_actions`, `show_input_panel`, `hide_input_panel` | `enter`, `leave`, `preedit_string`, `commit_string`, `delete_surrounding_text`, `done`, `action`, `language`, `preedit_hint` |
|  | `zwp_text_input_manager_v3` | 2 | Yes | `destroy`, `get_text_input` | — |
| [xdg-decoration-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-decoration/xdg-decoration-unstable-v1.xml) | `zxdg_decoration_manager_v1` | 2 | Yes | `destroy`, `get_toplevel_decoration` | — |
|  | `zxdg_toplevel_decoration_v1` | 2 | Yes | `destroy`, `set_mode`, `unset_mode` | `configure` |
| [xdg-foreign-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-foreign/xdg-foreign-unstable-v1.xml) | `zxdg_exporter_v1` | 1 | No | `destroy`, `export` | — |
|  | `zxdg_importer_v1` | 1 | No | `destroy`, `import` | — |
|  | `zxdg_exported_v1` | 1 | No | `destroy` | `handle` |
|  | `zxdg_imported_v1` | 1 | No | `destroy`, `set_parent_of` | `destroyed` |
| [xdg-foreign-unstable-v2](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-foreign/xdg-foreign-unstable-v2.xml) | `zxdg_exporter_v2` | 1 | Yes | `destroy`, `export_toplevel` | — |
|  | `zxdg_importer_v2` | 1 | Yes | `destroy`, `import_toplevel` | — |
|  | `zxdg_exported_v2` | 1 | Yes | `destroy` | `handle` |
|  | `zxdg_imported_v2` | 1 | Yes | `destroy`, `set_parent_of` | `destroyed` |
| [xdg-output-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-output/xdg-output-unstable-v1.xml) | `zxdg_output_manager_v1` | 3 | Yes | `destroy`, `get_xdg_output` | — |
|  | `zxdg_output_v1` | 3 | Yes | `destroy` | `logical_position`, `logical_size`, `done`, `name`, `description` |
| [xdg-shell-unstable-v5](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-shell/xdg-shell-unstable-v5.xml) | `xdg_shell` | 1 | No | `destroy`, `use_unstable_version`, `get_xdg_surface`, `get_xdg_popup`, `pong` | `ping` |
|  | `xdg_surface` | 1 | No | `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `ack_configure`, `set_window_geometry`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized` | `configure`, `close` |
|  | `xdg_popup` | 1 | No | `destroy` | `popup_done` |
| [xdg-shell-unstable-v6](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-shell/xdg-shell-unstable-v6.xml) | `zxdg_shell_v6` | 1 | No | `destroy`, `create_positioner`, `get_xdg_surface`, `pong` | `ping` |
|  | `zxdg_positioner_v6` | 1 | No | `destroy`, `set_size`, `set_anchor_rect`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset` | — |
|  | `zxdg_surface_v6` | 1 | No | `destroy`, `get_toplevel`, `get_popup`, `set_window_geometry`, `ack_configure` | `configure` |
|  | `zxdg_toplevel_v6` | 1 | No | `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `set_max_size`, `set_min_size`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized` | `configure`, `close` |
|  | `zxdg_popup_v6` | 1 | No | `destroy`, `grab` | `configure`, `popup_done` |
| [xwayland-keyboard-grab-unstable-v1](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xwayland-keyboard-grab/xwayland-keyboard-grab-unstable-v1.xml) | `zwp_xwayland_keyboard_grab_manager_v1` | 1 | No | `destroy`, `grab_keyboard` | — |
|  | `zwp_xwayland_keyboard_grab_v1` | 1 | No | `destroy` | — |

## wlroots

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| [wlr-data-control-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-data-control-unstable-v1.xml) | `zwlr_data_control_manager_v1` | 2 | Yes | `create_data_source`, `get_data_device`, `destroy` | — |
|  | `zwlr_data_control_device_v1` | 2 | Yes | `set_selection`, `destroy`, `set_primary_selection` | `data_offer`, `selection`, `finished`, `primary_selection` |
|  | `zwlr_data_control_source_v1` | 1 | Yes | `offer`, `destroy` | `send`, `cancelled` |
|  | `zwlr_data_control_offer_v1` | 1 | Yes | `receive`, `destroy` | `offer` |
| [wlr-export-dmabuf-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-export-dmabuf-unstable-v1.xml) | `zwlr_export_dmabuf_manager_v1` | 1 | No | `capture_output`, `destroy` | — |
|  | `zwlr_export_dmabuf_frame_v1` | 1 | No | `destroy` | `frame`, `object`, `ready`, `cancel` |
| [wlr-foreign-toplevel-management-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-foreign-toplevel-management-unstable-v1.xml) | `zwlr_foreign_toplevel_manager_v1` | 3 | Yes | `stop` | `toplevel`, `finished` |
|  | `zwlr_foreign_toplevel_handle_v1` | 3 | Yes | `set_maximized`, `unset_maximized`, `set_minimized`, `unset_minimized`, `activate`, `close`, `set_rectangle`, `destroy`, `set_fullscreen`, `unset_fullscreen` | `title`, `app_id`, `output_enter`, `output_leave`, `state`, `done`, `closed`, `parent` |
| [wlr-gamma-control-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-gamma-control-unstable-v1.xml) | `zwlr_gamma_control_manager_v1` | 1 | No | `get_gamma_control`, `destroy` | — |
|  | `zwlr_gamma_control_v1` | 1 | No | `set_gamma`, `destroy` | `gamma_size`, `failed` |
| [wlr-input-inhibitor-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-input-inhibitor-unstable-v1.xml) | `zwlr_input_inhibit_manager_v1` | 1 | No | `get_inhibitor` | — |
|  | `zwlr_input_inhibitor_v1` | 1 | No | `destroy` | — |
| [wlr-layer-shell-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-layer-shell-unstable-v1.xml) | `zwlr_layer_shell_v1` | 5 | Yes | `get_layer_surface`, `destroy` | — |
|  | `zwlr_layer_surface_v1` | 5 | Yes | `set_size`, `set_anchor`, `set_exclusive_zone`, `set_margin`, `set_keyboard_interactivity`, `get_popup`, `ack_configure`, `destroy`, `set_layer`, `set_exclusive_edge` | `configure`, `closed` |
| [wlr-output-management-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-output-management-unstable-v1.xml) | `zwlr_output_manager_v1` | 4 | Yes | `create_configuration`, `stop` | `head`, `done`, `finished` |
|  | `zwlr_output_head_v1` | 4 | Yes | `release` | `name`, `description`, `physical_size`, `mode`, `enabled`, `current_mode`, `position`, `transform`, `scale`, `finished`, `make`, `model`, `serial_number`, `adaptive_sync` |
|  | `zwlr_output_mode_v1` | 3 | Yes | `release` | `size`, `refresh`, `preferred`, `finished` |
|  | `zwlr_output_configuration_v1` | 4 | Yes | `enable_head`, `disable_head`, `apply`, `test`, `destroy` | `succeeded`, `failed`, `cancelled` |
|  | `zwlr_output_configuration_head_v1` | 4 | Yes | `set_mode`, `set_custom_mode`, `set_position`, `set_transform`, `set_scale`, `set_adaptive_sync` | — |
| [wlr-output-power-management-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-output-power-management-unstable-v1.xml) | `zwlr_output_power_manager_v1` | 1 | No | `get_output_power`, `destroy` | — |
|  | `zwlr_output_power_v1` | 1 | No | `set_mode`, `destroy` | `mode`, `failed` |
| [wlr-screencopy-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-screencopy-unstable-v1.xml) | `zwlr_screencopy_manager_v1` | 3 | Yes | `capture_output`, `capture_output_region`, `destroy` | — |
|  | `zwlr_screencopy_frame_v1` | 3 | Yes | `copy`, `destroy`, `copy_with_damage` | `buffer`, `flags`, `ready`, `failed`, `damage`, `linux_dmabuf`, `buffer_done` |
| [wlr-virtual-pointer-unstable-v1](https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-virtual-pointer-unstable-v1.xml) | `zwlr_virtual_pointer_v1` | 2 | No | `motion`, `motion_absolute`, `button`, `axis`, `frame`, `axis_source`, `axis_stop`, `axis_discrete`, `destroy` | — |
|  | `zwlr_virtual_pointer_manager_v1` | 2 | No | `create_virtual_pointer`, `destroy`, `create_virtual_pointer_with_output` | — |

## Misc

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| [gtk-primary-selection](https://docs.rs/crate/wayland-protocols-misc/0.3.12/source/protocols/gtk-primary-selection.xml) | `gtk_primary_selection_device_manager` | 1 | No | `create_source`, `get_device`, `destroy` | — |
|  | `gtk_primary_selection_device` | 1 | No | `set_selection`, `destroy` | `data_offer`, `selection` |
|  | `gtk_primary_selection_offer` | 1 | No | `receive`, `destroy` | `offer` |
|  | `gtk_primary_selection_source` | 1 | No | `offer`, `destroy` | `send`, `cancelled` |
| [input-method-unstable-v2](https://docs.rs/crate/wayland-protocols-misc/0.3.12/source/protocols/input-method-unstable-v2.xml) | `zwp_input_method_v2` | 1 | Yes | `commit_string`, `set_preedit_string`, `delete_surrounding_text`, `commit`, `get_input_popup_surface`, `grab_keyboard`, `destroy` | `activate`, `deactivate`, `surrounding_text`, `text_change_cause`, `content_type`, `done`, `unavailable` |
|  | `zwp_input_popup_surface_v2` | 1 | Yes | `destroy` | `text_input_rectangle` |
|  | `zwp_input_method_keyboard_grab_v2` | 1 | Yes | `release` | `keymap`, `key`, `modifiers`, `repeat_info` |
|  | `zwp_input_method_manager_v2` | 1 | Yes | `get_input_method`, `destroy` | — |
| [server-decoration](https://docs.rs/crate/wayland-protocols-misc/0.3.12/source/protocols/server-decoration.xml) | `org_kde_kwin_server_decoration_manager` | 1 | Yes | `create` | `default_mode` |
|  | `org_kde_kwin_server_decoration` | 1 | Yes | `release`, `request_mode` | `mode` |
| [virtual-keyboard-unstable-v1](https://docs.rs/crate/wayland-protocols-misc/0.3.12/source/protocols/virtual-keyboard-unstable-v1.xml) | `zwp_virtual_keyboard_v1` | 1 | Yes | `keymap`, `key`, `modifiers`, `destroy` | — |
|  | `zwp_virtual_keyboard_manager_v1` | 1 | Yes | `create_virtual_keyboard` | — |

## Experimental

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| [xx-input-method-v2](https://docs.rs/crate/wayland-protocols-experimental/20250721.0.1/source/protocols/xx-input-method/xx-input-method-v2.xml) | `xx_input_method_v1` | 2 | No | `commit_string`, `set_preedit_string`, `delete_surrounding_text`, `commit`, `get_input_popup_surface`, `destroy` | `activate`, `deactivate`, `surrounding_text`, `text_change_cause`, `content_type`, `done`, `unavailable` |
|  | `xx_input_popup_surface_v2` | 1 | No | `ack_configure`, `reposition`, `destroy` | `start_configure`, `repositioned` |
|  | `xx_input_popup_positioner_v1` | 1 | No | `destroy`, `set_size`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset`, `set_reactive` | — |
|  | `xx_input_method_manager_v2` | 2 | No | `get_input_method`, `get_positioner`, `destroy` | — |
| [xx-session-management-v1](https://docs.rs/crate/wayland-protocols-experimental/20250721.0.1/source/protocols/xx-session-management/xx-session-management-v1.xml) | `xx_session_manager_v1` | 1 | No | `destroy`, `get_session` | — |
|  | `xx_session_v1` | 1 | No | `destroy`, `remove`, `add_toplevel`, `restore_toplevel` | `created`, `restored`, `replaced` |
|  | `xx_toplevel_session_v1` | 1 | No | `destroy`, `remove` | `restored` |

## KDE Plasma

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| [appmenu](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/appmenu.xml) | `org_kde_kwin_appmenu_manager` | 2 | No | `create`, `release` | — |
|  | `org_kde_kwin_appmenu` | 2 | No | `set_address`, `release` | — |
| [blur](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/blur.xml) | `org_kde_kwin_blur_manager` | 1 | Yes | `create`, `unset` | — |
|  | `org_kde_kwin_blur` | 1 | Yes | `commit`, `set_region`, `release` | — |
| [contrast](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/contrast.xml) | `org_kde_kwin_contrast_manager` | 2 | No | `create`, `unset` | — |
|  | `org_kde_kwin_contrast` | 2 | No | `commit`, `set_region`, `set_contrast`, `set_intensity`, `set_saturation`, `release`, `set_frost`, `unset_frost` | — |
| [dpms](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/dpms.xml) | `org_kde_kwin_dpms_manager` | 1 | No | `get` | — |
|  | `org_kde_kwin_dpms` | 1 | No | `set`, `release` | `supported`, `mode`, `done` |
| [fake-input](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/fake-input.xml) | `org_kde_kwin_fake_input` | 5 | No | `authenticate`, `pointer_motion`, `button`, `axis`, `touch_down`, `touch_motion`, `touch_up`, `touch_cancel`, `touch_frame`, `pointer_motion_absolute`, `keyboard_key`, `destroy` | — |
| [fullscreen-shell](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/fullscreen-shell.xml) | `_wl_fullscreen_shell` | 1 | No | `release`, `present_surface`, `present_surface_for_mode` | `capability` |
|  | `_wl_fullscreen_shell_mode_feedback` | 1 | No | — | `mode_successful`, `mode_failed`, `present_cancelled` |
| [idle](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/idle.xml) | `org_kde_kwin_idle` | 1 | Yes | `get_idle_timeout` | — |
|  | `org_kde_kwin_idle_timeout` | 1 | Yes | `release`, `simulate_user_activity` | `idle`, `resumed` |
| [kde-external-brightness-v1](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-external-brightness-v1.xml) | `kde_external_brightness_v1` | 2 | No | `destroy`, `create_brightness_control` | — |
|  | `kde_external_brightness_device_v1` | 2 | No | `destroy`, `set_internal`, `set_edid`, `set_max_brightness`, `commit`, `set_observed_brightness` | `requested_brightness` |
| [kde-lockscreen-overlay-v1](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-lockscreen-overlay-v1.xml) | `kde_lockscreen_overlay_v1` | 1 | No | `allow`, `destroy` | — |
| [kde-output-device-v2](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-output-device-v2.xml) | `kde_output_device_v2` | 11 | No | — | `geometry`, `current_mode`, `mode`, `done`, `scale`, `edid`, `enabled`, `uuid`, `serial_number`, `eisa_id`, `capabilities`, `overscan`, `vrr_policy`, `rgb_range`, `name`, `high_dynamic_range`, `sdr_brightness`, `wide_color_gamut`, `auto_rotate_policy`, `icc_profile_path`, `brightness_metadata`, `brightness_overrides`, `sdr_gamut_wideness`, `color_profile_source`, `brightness`, `color_power_tradeoff`, `dimming` |
|  | `kde_output_device_mode_v2` | 1 | No | — | `size`, `refresh`, `preferred`, `removed` |
| [kde-output-management-v2](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-output-management-v2.xml) | `kde_output_management_v2` | 12 | No | `create_configuration` | — |
|  | `kde_output_configuration_v2` | 12 | No | `enable`, `mode`, `transform`, `position`, `scale`, `apply`, `destroy`, `overscan`, `set_vrr_policy`, `set_rgb_range`, `set_primary_output`, `set_priority`, `set_high_dynamic_range`, `set_sdr_brightness`, `set_wide_color_gamut`, `set_auto_rotate_policy`, `set_icc_profile_path`, `set_brightness_overrides`, `set_sdr_gamut_wideness`, `set_color_profile_source`, `set_brightness`, `set_color_power_tradeoff`, `set_dimming` | `applied`, `failed`, `failure_reason` |
| [kde-output-order-v1](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-output-order-v1.xml) | `kde_output_order_v1` | 1 | Yes | `destroy` | `output`, `done` |
| [kde-primary-output-v1](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-primary-output-v1.xml) | `kde_primary_output_v1` | 2 | Yes | `destroy` | `primary_output` |
| [kde-screen-edge-v1](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-screen-edge-v1.xml) | `kde_screen_edge_manager_v1` | 1 | No | `destroy`, `get_auto_hide_screen_edge` | — |
|  | `kde_auto_hide_screen_edge_v1` | 1 | No | `destroy`, `deactivate`, `activate` | — |
| [keystate](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/keystate.xml) | `org_kde_kwin_keystate` | 5 | Yes | `fetchStates`, `destroy` | `stateChanged` |
| [org-kde-plasma-virtual-desktop](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/org-kde-plasma-virtual-desktop.xml) | `org_kde_plasma_virtual_desktop_management` | 2 | No | `get_virtual_desktop`, `request_create_virtual_desktop`, `request_remove_virtual_desktop` | `desktop_created`, `desktop_removed`, `done`, `rows` |
|  | `org_kde_plasma_virtual_desktop` | 1 | No | `request_activate` | `desktop_id`, `name`, `activated`, `deactivated`, `done`, `removed` |
| [output-management](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/output-management.xml) | `org_kde_kwin_outputmanagement` | 4 | No | `create_configuration` | — |
|  | `org_kde_kwin_outputconfiguration` | 4 | No | `enable`, `mode`, `transform`, `position`, `scale`, `apply`, `scalef`, `colorcurves`, `destroy`, `overscan`, `set_vrr_policy` | `applied`, `failed` |
| [outputdevice](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/outputdevice.xml) | `org_kde_kwin_outputdevice` | 4 | No | — | `geometry`, `mode`, `done`, `scale`, `edid`, `enabled`, `uuid`, `scalef`, `colorcurves`, `serial_number`, `eisa_id`, `capabilities`, `overscan`, `vrr_policy` |
| [plasma-shell](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/plasma-shell.xml) | `org_kde_plasma_shell` | 8 | No | `get_surface` | — |
|  | `org_kde_plasma_surface` | 8 | No | `destroy`, `set_output`, `set_position`, `set_role`, `set_panel_behavior`, `set_skip_taskbar`, `panel_auto_hide_hide`, `panel_auto_hide_show`, `set_panel_takes_focus`, `set_skip_switcher`, `open_under_cursor` | `auto_hidden_panel_hidden`, `auto_hidden_panel_shown` |
| [plasma-window-management](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/plasma-window-management.xml) | `org_kde_plasma_window_management` | 18 | No | `show_desktop`, `get_window`, `get_window_by_uuid`, `get_stacking_order` | `show_desktop_changed`, `window`, `stacking_order_changed`, `stacking_order_uuid_changed`, `window_with_uuid`, `stacking_order_changed_2` |
|  | `org_kde_plasma_window` | 18 | No | `set_state`, `set_virtual_desktop`, `set_minimized_geometry`, `unset_minimized_geometry`, `close`, `request_move`, `request_resize`, `destroy`, `get_icon`, `request_enter_virtual_desktop`, `request_enter_new_virtual_desktop`, `request_leave_virtual_desktop`, `request_enter_activity`, `request_leave_activity`, `send_to_output` | `title_changed`, `app_id_changed`, `state_changed`, `virtual_desktop_changed`, `themed_icon_name_changed`, `unmapped`, `initial_state`, `parent_window`, `geometry`, `icon_changed`, `pid_changed`, `virtual_desktop_entered`, `virtual_desktop_left`, `application_menu`, `activity_entered`, `activity_left`, `resource_name_changed`, `client_geometry` |
|  | `org_kde_plasma_activation_feedback` | 1 | No | `destroy` | `activation` |
|  | `org_kde_plasma_activation` | 1 | No | `destroy` | `app_id`, `finished` |
|  | `org_kde_plasma_stacking_order` | 17 | No | — | `window`, `done` |
| [remote-access](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/remote-access.xml) | `org_kde_kwin_remote_access_manager` | 1 | No | `get_buffer`, `release` | `buffer_ready` |
|  | `org_kde_kwin_remote_buffer` | 1 | No | `release` | `gbm_handle` |
| [server-decoration-palette](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/server-decoration-palette.xml) | `org_kde_kwin_server_decoration_palette_manager` | 1 | No | `create` | — |
|  | `org_kde_kwin_server_decoration_palette` | 1 | No | `set_palette`, `release` | — |
| [server-decoration](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/server-decoration.xml) | `org_kde_kwin_server_decoration_manager` | 1 | Yes | `create` | `default_mode` |
|  | `org_kde_kwin_server_decoration` | 1 | Yes | `release`, `request_mode` | `mode` |
| [shadow](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/shadow.xml) | `org_kde_kwin_shadow_manager` | 2 | No | `create`, `unset`, `destroy` | — |
|  | `org_kde_kwin_shadow` | 2 | No | `commit`, `attach_left`, `attach_top_left`, `attach_top`, `attach_top_right`, `attach_right`, `attach_bottom_right`, `attach_bottom`, `attach_bottom_left`, `set_left_offset`, `set_top_offset`, `set_right_offset`, `set_bottom_offset`, `destroy` | — |
| [slide](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/slide.xml) | `org_kde_kwin_slide_manager` | 1 | No | `create`, `unset` | — |
|  | `org_kde_kwin_slide` | 1 | No | `commit`, `set_location`, `set_offset`, `release` | — |
| [surface-extension](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/surface-extension.xml) | `qt_surface_extension` | 1 | No | `get_extended_surface` | — |
|  | `qt_extended_surface` | 1 | No | `update_generic_property`, `set_content_orientation_mask`, `set_window_flags`, `raise`, `lower` | `onscreen_visibility`, `set_generic_property`, `close` |
| [text-input-unstable-v2](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/text-input-unstable-v2.xml) | `zwp_text_input_v2` | 1 | No | `destroy`, `enable`, `disable`, `show_input_panel`, `hide_input_panel`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `update_state` | `enter`, `leave`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `modifiers_map`, `keysym`, `language`, `text_direction`, `configure_surrounding_text`, `input_method_changed` |
|  | `zwp_text_input_manager_v2` | 1 | No | `destroy`, `get_text_input` | — |
| [text-input](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/text-input.xml) | `wl_text_input` | 1 | No | `activate`, `deactivate`, `show_input_panel`, `hide_input_panel`, `reset`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `commit_state`, `invoke_action` | `enter`, `leave`, `modifiers_map`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `keysym`, `language`, `text_direction` |
|  | `wl_text_input_manager` | 1 | No | `create_text_input` | — |
| [wayland-eglstream-controller](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/wayland-eglstream-controller.xml) | `wl_eglstream_controller` | 2 | No | `attach_eglstream_consumer`, `attach_eglstream_consumer_attribs` | — |
| [zkde-screencast-unstable-v1](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/zkde-screencast-unstable-v1.xml) | `zkde_screencast_unstable_v1` | 4 | No | `stream_output`, `stream_window`, `destroy`, `stream_virtual_output`, `stream_region`, `stream_virtual_output_with_description` | — |
|  | `zkde_screencast_stream_unstable_v1` | 4 | No | `close` | `closed`, `created`, `failed` |

## DRM and EGLStream

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| wayland-drm | `wl_drm` | 2 | No | `authenticate`, `create_buffer`, `create_planar_buffer`, `create_prime_buffer` | `device`, `format`, `authenticated`, `capabilities` |
| wayland-eglstream-controller | `wl_eglstream_controller` | 2 | No | `attach_eglstream_consumer`, `attach_eglstream_consumer_attribs` | — |
| wayland-eglstream | `wl_eglstream` | 1 | No | — | — |
|  | `wl_eglstream_display` | 1 | No | `create_stream`, `swap_interval` | `caps`, `swapinterval_override` |

## axial-settings-v1

[Private settings XML](../../../crates/axial-wl/axial-settings-v1.xml)

| Protocol | Interface | XML version | Support | Requests | Events |
|---|---|---:|---|---|---|
| axial-settings-v1 | `axial_settings_v1` | 3 | Yes | `preview_layout`, `inspect`, `preview_schedule`, `keep`, `revert`, `destroy`, `record_shortcut` | `current`, `connector`, `started`, `kept`, `reverted`, `failed`, `virtual_seat`, `recorded`, `recording_key` |
