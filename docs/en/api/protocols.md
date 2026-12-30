# Wayland interface support

[Contents](../index.md)

**135 of 277 external interfaces supported**, including partial and restricted support. Unconfirmed includes unimplemented and unavailable interfaces.

XML versions can exceed the [versions Axial advertises](wayland.md). For example, `wl_pointer` v9 cannot receive the `warp` event.

[Core](#core) · [Stable](#stable) · [Staging](#staging) · [Unstable](#unstable) · [wlroots](#wlroots) · [Misc](#misc) · [Experimental](#experimental) · [KDE Plasma](#kde-plasma) · [DRM and EGLStream](#drm-and-eglstream) · [axial-settings-v1](#axial-settings-v1)

## Core

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`wl_display` v1</summary>**Requests** `sync`, `get_registry`<br>**Events** `error`, `delete_id`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_registry` v1</summary>**Requests** `bind`<br>**Events** `global`, `global_remove`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_callback` v1</summary>**Events** `done`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_compositor` v7</summary>**Requests** `create_surface`, `create_region`, `release`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_shm_pool` v3</summary>**Requests** `create_buffer`, `destroy`, `resize`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_shm` v3</summary>**Requests** `create_pool`, `release`<br>**Events** `format`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_buffer` v1</summary>**Requests** `destroy`<br>**Events** `release`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_data_offer` v4</summary>**Requests** `accept`, `receive`, `destroy`, `finish`, `set_actions`<br>**Events** `offer`, `source_actions`, `action`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_data_source` v4</summary>**Requests** `offer`, `destroy`, `set_actions`<br>**Events** `target`, `send`, `cancelled`, `dnd_drop_performed`, `dnd_finished`, `action`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_data_device` v4</summary>**Requests** `start_drag`, `set_selection`, `release`<br>**Events** `data_offer`, `enter`, `leave`, `motion`, `drop`, `selection`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_data_device_manager` v4</summary>**Requests** `create_data_source`, `get_data_device`, `release`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_shell` v1</summary>**Requests** `get_shell_surface`<br>[wayland][xml-1]</details> | − Unconfirmed |
| <details><summary>`wl_shell_surface` v1</summary>**Requests** `pong`, `move`, `resize`, `set_toplevel`, `set_transient`, `set_fullscreen`, `set_popup`, `set_maximized`, `set_title`, `set_class`<br>**Events** `ping`, `configure`, `popup_done`<br>[wayland][xml-1]</details> | − Unconfirmed |
| <details><summary>`wl_surface` v7</summary>**Requests** `destroy`, `attach`, `damage`, `frame`, `set_opaque_region`, `set_input_region`, `commit`, `set_buffer_transform`, `set_buffer_scale`, `damage_buffer`, `offset`, `get_release`<br>**Events** `enter`, `leave`, `preferred_buffer_scale`, `preferred_buffer_transform`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_seat` v11</summary>**Requests** `get_pointer`, `get_keyboard`, `get_touch`, `release`<br>**Events** `capabilities`, `name`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_pointer` v11</summary>**Requests** `set_cursor`, `release`<br>**Events** `enter`, `leave`, `motion`, `button`, `axis`, `frame`, `axis_source`, `axis_stop`, `axis_discrete`, `axis_value120`, `axis_relative_direction`, `warp`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_keyboard` v11</summary>**Requests** `release`<br>**Events** `keymap`, `enter`, `leave`, `key`, `modifiers`, `repeat_info`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_touch` v11</summary>**Requests** `release`<br>**Events** `down`, `up`, `motion`, `frame`, `cancel`, `shape`, `orientation`<br>[wayland][xml-1]</details> | − Unconfirmed |
| <details><summary>`wl_output` v4</summary>**Requests** `release`<br>**Events** `geometry`, `mode`, `done`, `scale`, `name`, `description`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_region` v7</summary>**Requests** `destroy`, `add`, `subtract`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_subcompositor` v1</summary>**Requests** `destroy`, `get_subsurface`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_subsurface` v1</summary>**Requests** `destroy`, `set_position`, `place_above`, `place_below`, `set_sync`, `set_desync`<br>[wayland][xml-1]</details> | **✓ Supported** |
| <details><summary>`wl_fixes` v2</summary>**Requests** `destroy`, `destroy_registry`, `ack_global_remove`<br>[wayland][xml-1]</details> | **✓ Supported** |

## Stable

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`zwp_linux_dmabuf_v1` v6</summary>**Requests** `destroy`, `create_params`, `get_default_feedback`, `get_surface_feedback`<br>**Events** `format`, `modifier`<br>[linux-dmabuf-v1][xml-2]</details> | **✓ Supported** |
| <details><summary>`zwp_linux_buffer_params_v1` v6</summary>**Requests** `destroy`, `add`, `create`, `create_immed`, `set_sampling_device`<br>**Events** `created`, `failed`<br>[linux-dmabuf-v1][xml-2]</details> | **✓ Supported** |
| <details><summary>`zwp_linux_dmabuf_feedback_v1` v6</summary>**Requests** `destroy`<br>**Events** `done`, `format_table`, `main_device`, `tranche_done`, `tranche_target_device`, `tranche_formats`, `tranche_flags`<br>[linux-dmabuf-v1][xml-2]</details> | **✓ Supported** |
| <details><summary>`wp_presentation` v3</summary>**Requests** `destroy`, `feedback`<br>**Events** `clock_id`<br>[presentation-time][xml-3]</details> | **✓ Supported** |
| <details><summary>`wp_presentation_feedback` v3</summary>**Events** `sync_output`, `presented`, `discarded`<br>[presentation-time][xml-3]</details> | **✓ Supported** |
| <details><summary>`zwp_tablet_manager_v2` v2</summary>**Requests** `get_tablet_seat`, `destroy`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_seat_v2` v2</summary>**Requests** `destroy`<br>**Events** `tablet_added`, `tool_added`, `pad_added`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_tool_v2` v2</summary>**Requests** `set_cursor`, `destroy`<br>**Events** `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_v2` v2</summary>**Requests** `destroy`<br>**Events** `name`, `id`, `path`, `done`, `removed`, `bustype`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_ring_v2` v2</summary>**Requests** `set_feedback`, `destroy`<br>**Events** `source`, `angle`, `stop`, `frame`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_strip_v2` v2</summary>**Requests** `set_feedback`, `destroy`<br>**Events** `source`, `position`, `stop`, `frame`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_group_v2` v2</summary>**Requests** `destroy`<br>**Events** `buttons`, `ring`, `strip`, `modes`, `done`, `mode_switch`, `dial`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_v2` v2</summary>**Requests** `set_feedback`, `destroy`<br>**Events** `group`, `path`, `buttons`, `done`, `button`, `enter`, `leave`, `removed`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_dial_v2` v2</summary>**Requests** `set_feedback`, `destroy`<br>**Events** `delta`, `frame`<br>[tablet-v2][xml-4]</details> | − Unconfirmed |
| <details><summary>`wp_viewporter` v1</summary>**Requests** `destroy`, `get_viewport`<br>[viewporter][xml-5]</details> | **✓ Supported** |
| <details><summary>`wp_viewport` v1</summary>**Requests** `destroy`, `set_source`, `set_destination`<br>[viewporter][xml-5]</details> | **✓ Supported** |
| <details><summary>`xdg_wm_base` v7</summary>**Requests** `destroy`, `create_positioner`, `get_xdg_surface`, `pong`<br>**Events** `ping`<br>[xdg-shell][xml-6]</details> | **✓ Supported** |
| <details><summary>`xdg_positioner` v7</summary>**Requests** `destroy`, `set_size`, `set_anchor_rect`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset`, `set_reactive`, `set_parent_size`, `set_parent_configure`<br>[xdg-shell][xml-6]</details> | **✓ Supported** |
| <details><summary>`xdg_surface` v7</summary>**Requests** `destroy`, `get_toplevel`, `get_popup`, `set_window_geometry`, `ack_configure`<br>**Events** `configure`<br>[xdg-shell][xml-6]</details> | **✓ Supported** |
| <details><summary>`xdg_toplevel` v7</summary>**Requests** `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `set_max_size`, `set_min_size`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized`<br>**Events** `configure`, `close`, `configure_bounds`, `wm_capabilities`<br>[xdg-shell][xml-6]</details> | **✓ Supported** |
| <details><summary>`xdg_popup` v7</summary>**Requests** `destroy`, `grab`, `reposition`<br>**Events** `configure`, `popup_done`, `repositioned`<br>[xdg-shell][xml-6]</details> | **✓ Supported** |

## Staging

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`wp_alpha_modifier_v1` v1</summary>**Requests** `destroy`, `get_surface`<br>[alpha-modifier-v1][xml-7]</details> | **✓ Supported** |
| <details><summary>`wp_alpha_modifier_surface_v1` v1</summary>**Requests** `destroy`, `set_multiplier`<br>[alpha-modifier-v1][xml-7]</details> | **✓ Supported** |
| <details><summary>`wp_color_manager_v1` v3</summary>**Requests** `destroy`, `get_output`, `get_surface`, `get_surface_feedback`, `create_icc_creator`, `create_parametric_creator`, `create_windows_scrgb`, `get_image_description`, `create_windows_bt2100`<br>**Events** `supported_intent`, `supported_feature`, `supported_tf_named`, `supported_primaries_named`, `done`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_color_management_output_v1` v3</summary>**Requests** `destroy`, `get_image_description`<br>**Events** `image_description_changed`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_color_management_surface_v1` v3</summary>**Requests** `destroy`, `set_image_description`, `unset_image_description`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_color_management_surface_feedback_v1` v3</summary>**Requests** `destroy`, `get_preferred`, `get_preferred_parametric`<br>**Events** `preferred_changed`, `preferred_changed2`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_image_description_creator_icc_v1` v3</summary>**Requests** `create`, `set_icc_file`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_image_description_creator_params_v1` v3</summary>**Requests** `create`, `set_tf_named`, `set_tf_power`, `set_primaries_named`, `set_primaries`, `set_luminances`, `set_mastering_display_primaries`, `set_mastering_luminance`, `set_max_cll`, `set_max_fall`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_image_description_v1` v3</summary>**Requests** `destroy`, `get_information`<br>**Events** `failed`, `ready`, `ready2`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_image_description_info_v1` v3</summary>**Events** `done`, `icc_file`, `primaries`, `primaries_named`, `tf_power`, `tf_named`, `luminances`, `target_primaries`, `target_luminance`, `target_max_cll`, `target_max_fall`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_image_description_reference_v1` v1</summary>**Requests** `destroy`<br>[color-management-v1][xml-8]</details> | − Unconfirmed |
| <details><summary>`wp_color_representation_manager_v1` v1</summary>**Requests** `destroy`, `get_surface`<br>**Events** `supported_alpha_mode`, `supported_coefficients_and_ranges`, `done`<br>[color-representation-v1][xml-9]</details> | − Unconfirmed |
| <details><summary>`wp_color_representation_surface_v1` v1</summary>**Requests** `destroy`, `set_alpha_mode`, `set_coefficients_and_range`, `set_chroma_location`<br>[color-representation-v1][xml-9]</details> | − Unconfirmed |
| <details><summary>`wp_commit_timing_manager_v1` v1</summary>**Requests** `destroy`, `get_timer`<br>[commit-timing-v1][xml-10]</details> | − Unconfirmed |
| <details><summary>`wp_commit_timer_v1` v1</summary>**Requests** `set_timestamp`, `destroy`<br>[commit-timing-v1][xml-10]</details> | − Unconfirmed |
| <details><summary>`wp_content_type_manager_v1` v1</summary>**Requests** `destroy`, `get_surface_content_type`<br>[content-type-v1][xml-11]</details> | **✓ Supported** |
| <details><summary>`wp_content_type_v1` v1</summary>**Requests** `destroy`, `set_content_type`<br>[content-type-v1][xml-11]</details> | **✓ Supported** |
| <details><summary>`wp_cursor_shape_manager_v1` v2</summary>**Requests** `destroy`, `get_pointer`, `get_tablet_tool_v2`<br>[cursor-shape-v1][xml-12]</details> | **✓ Supported** |
| <details><summary>`wp_cursor_shape_device_v1` v2</summary>**Requests** `destroy`, `set_shape`<br>[cursor-shape-v1][xml-12]</details> | **✓ Supported** |
| <details><summary>`wp_drm_lease_device_v1` v1</summary>**Requests** `create_lease_request`, `release`<br>**Events** `drm_fd`, `connector`, `done`, `released`<br>[drm-lease-v1][xml-13]</details> | − Unconfirmed |
| <details><summary>`wp_drm_lease_connector_v1` v1</summary>**Requests** `destroy`<br>**Events** `name`, `description`, `connector_id`, `done`, `withdrawn`<br>[drm-lease-v1][xml-13]</details> | − Unconfirmed |
| <details><summary>`wp_drm_lease_request_v1` v1</summary>**Requests** `request_connector`, `submit`<br>[drm-lease-v1][xml-13]</details> | − Unconfirmed |
| <details><summary>`wp_drm_lease_v1` v1</summary>**Requests** `destroy`<br>**Events** `lease_fd`, `finished`<br>[drm-lease-v1][xml-13]</details> | − Unconfirmed |
| <details><summary>`ext_background_effect_manager_v1` v1</summary>**Requests** `destroy`, `get_background_effect`<br>**Events** `capabilities`<br>[ext-background-effect-v1][xml-14]</details> | **✓ Supported** |
| <details><summary>`ext_background_effect_surface_v1` v1</summary>**Requests** `destroy`, `set_blur_region`<br>[ext-background-effect-v1][xml-14]</details> | **✓ Supported** |
| <details><summary>`ext_data_control_manager_v1` v1</summary>**Requests** `create_data_source`, `get_data_device`, `destroy`<br>[ext-data-control-v1][xml-15]</details> | **✓ Supported** |
| <details><summary>`ext_data_control_device_v1` v1</summary>**Requests** `set_selection`, `destroy`, `set_primary_selection`<br>**Events** `data_offer`, `selection`, `finished`, `primary_selection`<br>[ext-data-control-v1][xml-15]</details> | **✓ Supported** |
| <details><summary>`ext_data_control_source_v1` v1</summary>**Requests** `offer`, `destroy`<br>**Events** `send`, `cancelled`<br>[ext-data-control-v1][xml-15]</details> | **✓ Supported** |
| <details><summary>`ext_data_control_offer_v1` v1</summary>**Requests** `receive`, `destroy`<br>**Events** `offer`<br>[ext-data-control-v1][xml-15]</details> | **✓ Supported** |
| <details><summary>`ext_foreign_toplevel_list_v1` v1</summary>**Requests** `stop`, `destroy`<br>**Events** `toplevel`, `finished`<br>[ext-foreign-toplevel-list-v1][xml-16]</details> | **✓ Supported** |
| <details><summary>`ext_foreign_toplevel_handle_v1` v1</summary>**Requests** `destroy`<br>**Events** `closed`, `done`, `title`, `app_id`, `identifier`<br>[ext-foreign-toplevel-list-v1][xml-16]</details> | **✓ Supported** |
| <details><summary>`ext_idle_notifier_v1` v2</summary>**Requests** `destroy`, `get_idle_notification`, `get_input_idle_notification`<br>[ext-idle-notify-v1][xml-17]</details> | **✓ Supported** |
| <details><summary>`ext_idle_notification_v1` v2</summary>**Requests** `destroy`<br>**Events** `idled`, `resumed`<br>[ext-idle-notify-v1][xml-17]</details> | **✓ Supported** |
| <details><summary>`ext_image_capture_source_v1` v1</summary>**Requests** `destroy`<br>[ext-image-capture-source-v1][xml-18]</details> | **✓ Supported** |
| <details><summary>`ext_output_image_capture_source_manager_v1` v1</summary>**Requests** `create_source`, `destroy`<br>[ext-image-capture-source-v1][xml-18]</details> | **✓ Supported** |
| <details><summary>`ext_foreign_toplevel_image_capture_source_manager_v1` v1</summary>**Requests** `create_source`, `destroy`<br>[ext-image-capture-source-v1][xml-18]</details> | **✓ Supported** |
| <details><summary>`ext_image_copy_capture_manager_v1` v1</summary>**Requests** `create_session`, `create_pointer_cursor_session`, `destroy`<br>[ext-image-copy-capture-v1][xml-19]</details> | **✓ Supported** |
| <details><summary>`ext_image_copy_capture_session_v1` v1</summary>**Requests** `create_frame`, `destroy`<br>**Events** `buffer_size`, `shm_format`, `dmabuf_device`, `dmabuf_format`, `done`, `stopped`<br>[ext-image-copy-capture-v1][xml-19]</details> | **✓ Supported** |
| <details><summary>`ext_image_copy_capture_frame_v1` v1</summary>**Requests** `destroy`, `attach_buffer`, `damage_buffer`, `capture`<br>**Events** `transform`, `damage`, `presentation_time`, `ready`, `failed`<br>[ext-image-copy-capture-v1][xml-19]</details> | **✓ Supported** |
| <details><summary>`ext_image_copy_capture_cursor_session_v1` v1</summary>**Requests** `destroy`, `get_capture_session`<br>**Events** `enter`, `leave`, `position`, `hotspot`<br>[ext-image-copy-capture-v1][xml-19]</details> | **✓ Supported** |
| <details><summary>`ext_session_lock_manager_v1` v1</summary>**Requests** `destroy`, `lock`<br>[ext-session-lock-v1][xml-20]</details> | **✓ Supported** |
| <details><summary>`ext_session_lock_v1` v1</summary>**Requests** `destroy`, `get_lock_surface`, `unlock_and_destroy`<br>**Events** `locked`, `finished`<br>[ext-session-lock-v1][xml-20]</details> | **✓ Supported** |
| <details><summary>`ext_session_lock_surface_v1` v1</summary>**Requests** `destroy`, `ack_configure`<br>**Events** `configure`<br>[ext-session-lock-v1][xml-20]</details> | **✓ Supported** |
| <details><summary>`ext_transient_seat_manager_v1` v1</summary>**Requests** `create`, `destroy`<br>[ext-transient-seat-v1][xml-21]</details> | − Unconfirmed |
| <details><summary>`ext_transient_seat_v1` v1</summary>**Requests** `destroy`<br>**Events** `ready`, `denied`<br>[ext-transient-seat-v1][xml-21]</details> | − Unconfirmed |
| <details><summary>`ext_workspace_manager_v1` v1</summary>**Requests** `commit`, `stop`<br>**Events** `workspace_group`, `workspace`, `done`, `finished`<br>[ext-workspace-v1][xml-22]</details> | **✓ Supported** |
| <details><summary>`ext_workspace_group_handle_v1` v1</summary>**Requests** `create_workspace`, `destroy`<br>**Events** `capabilities`, `output_enter`, `output_leave`, `workspace_enter`, `workspace_leave`, `removed`<br>[ext-workspace-v1][xml-22]</details> | **✓ Supported** |
| <details><summary>`ext_workspace_handle_v1` v1</summary>**Requests** `destroy`, `activate`, `deactivate`, `assign`, `remove`<br>**Events** `id`, `name`, `coordinates`, `state`, `capabilities`, `removed`<br>[ext-workspace-v1][xml-22]</details> | **✓ Supported** |
| <details><summary>`wp_fifo_manager_v1` v1</summary>**Requests** `destroy`, `get_fifo`<br>[fifo-v1][xml-23]</details> | − Unconfirmed |
| <details><summary>`wp_fifo_v1` v1</summary>**Requests** `set_barrier`, `wait_barrier`, `destroy`<br>[fifo-v1][xml-23]</details> | − Unconfirmed |
| <details><summary>`wp_fractional_scale_manager_v1` v1</summary>**Requests** `destroy`, `get_fractional_scale`<br>[fractional-scale-v1][xml-24]</details> | − Unconfirmed |
| <details><summary>`wp_fractional_scale_v1` v1</summary>**Requests** `destroy`<br>**Events** `preferred_scale`<br>[fractional-scale-v1][xml-24]</details> | − Unconfirmed |
| <details><summary>`wp_linux_drm_syncobj_manager_v1` v1</summary>**Requests** `destroy`, `get_surface`, `import_timeline`<br>[linux-drm-syncobj-v1][xml-25]</details> | **✓ Supported** |
| <details><summary>`wp_linux_drm_syncobj_timeline_v1` v1</summary>**Requests** `destroy`<br>[linux-drm-syncobj-v1][xml-25]</details> | **✓ Supported** |
| <details><summary>`wp_linux_drm_syncobj_surface_v1` v1</summary>**Requests** `destroy`, `set_acquire_point`, `set_release_point`<br>[linux-drm-syncobj-v1][xml-25]</details> | **✓ Supported** |
| <details><summary>`wp_pointer_warp_v1` v1</summary>**Requests** `destroy`, `warp_pointer`<br>[pointer-warp-v1][xml-26]</details> | **✓ Supported** |
| <details><summary>`wp_security_context_manager_v1` v1</summary>**Requests** `destroy`, `create_listener`<br>[security-context-v1][xml-27]</details> | − Unconfirmed |
| <details><summary>`wp_security_context_v1` v1</summary>**Requests** `destroy`, `set_sandbox_engine`, `set_app_id`, `set_instance_id`, `commit`<br>[security-context-v1][xml-27]</details> | − Unconfirmed |
| <details><summary>`wp_single_pixel_buffer_manager_v1` v1</summary>**Requests** `destroy`, `create_u32_rgba_buffer`<br>[single-pixel-buffer-v1][xml-28]</details> | **✓ Supported** |
| <details><summary>`wp_tearing_control_manager_v1` v1</summary>**Requests** `destroy`, `get_tearing_control`<br>[tearing-control-v1][xml-29]</details> | − Unconfirmed |
| <details><summary>`wp_tearing_control_v1` v1</summary>**Requests** `set_presentation_hint`, `destroy`<br>[tearing-control-v1][xml-29]</details> | − Unconfirmed |
| <details><summary>`xdg_activation_v1` v1</summary>**Requests** `destroy`, `get_activation_token`, `activate`<br>[xdg-activation-v1][xml-30]</details> | **✓ Supported** |
| <details><summary>`xdg_activation_token_v1` v1</summary>**Requests** `set_serial`, `set_app_id`, `set_surface`, `commit`, `destroy`<br>**Events** `done`<br>[xdg-activation-v1][xml-30]</details> | **✓ Supported** |
| <details><summary>`xdg_wm_dialog_v1` v1</summary>**Requests** `destroy`, `get_xdg_dialog`<br>[xdg-dialog-v1][xml-31]</details> | **✓ Supported** |
| <details><summary>`xdg_dialog_v1` v1</summary>**Requests** `destroy`, `set_modal`, `unset_modal`<br>[xdg-dialog-v1][xml-31]</details> | **✓ Supported** |
| <details><summary>`xdg_session_manager_v1` v1</summary>**Requests** `destroy`, `get_session`<br>[xdg-session-management-v1][xml-32]</details> | − Unconfirmed |
| <details><summary>`xdg_session_v1` v1</summary>**Requests** `destroy`, `remove`, `add_toplevel`, `restore_toplevel`, `remove_toplevel`<br>**Events** `created`, `restored`, `replaced`<br>[xdg-session-management-v1][xml-32]</details> | − Unconfirmed |
| <details><summary>`xdg_toplevel_session_v1` v1</summary>**Requests** `destroy`, `rename`<br>**Events** `restored`<br>[xdg-session-management-v1][xml-32]</details> | − Unconfirmed |
| <details><summary>`xdg_system_bell_v1` v1</summary>**Requests** `destroy`, `ring`<br>[xdg-system-bell-v1][xml-33]</details> | **✓ Supported** |
| <details><summary>`xdg_toplevel_drag_manager_v1` v1</summary>**Requests** `destroy`, `get_xdg_toplevel_drag`<br>[xdg-toplevel-drag-v1][xml-34]</details> | **✓ Supported** |
| <details><summary>`xdg_toplevel_drag_v1` v1</summary>**Requests** `destroy`, `attach`<br>[xdg-toplevel-drag-v1][xml-34]</details> | **✓ Supported** |
| <details><summary>`xdg_toplevel_icon_manager_v1` v1</summary>**Requests** `destroy`, `create_icon`, `set_icon`<br>**Events** `icon_size`, `done`<br>[xdg-toplevel-icon-v1][xml-35]</details> | **✓ Supported** |
| <details><summary>`xdg_toplevel_icon_v1` v1</summary>**Requests** `destroy`, `set_name`, `add_buffer`<br>[xdg-toplevel-icon-v1][xml-35]</details> | **✓ Supported** |
| <details><summary>`xdg_toplevel_tag_manager_v1` v1</summary>**Requests** `destroy`, `set_toplevel_tag`, `set_toplevel_description`<br>[xdg-toplevel-tag-v1][xml-36]</details> | **✓ Supported** |
| <details><summary>`xwayland_shell_v1` v1</summary>**Requests** `destroy`, `get_xwayland_surface`<br>[xwayland-shell-v1][xml-37]</details> | **✓ Supported** |
| <details><summary>`xwayland_surface_v1` v1</summary>**Requests** `set_serial`, `destroy`<br>[xwayland-shell-v1][xml-37]</details> | **✓ Supported** |

## Unstable

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`zwp_fullscreen_shell_v1` v1</summary>**Requests** `release`, `present_surface`, `present_surface_for_mode`<br>**Events** `capability`<br>[fullscreen-shell-unstable-v1][xml-38]</details> | − Unconfirmed |
| <details><summary>`zwp_fullscreen_shell_mode_feedback_v1` v1</summary>**Events** `mode_successful`, `mode_failed`, `present_cancelled`<br>[fullscreen-shell-unstable-v1][xml-38]</details> | − Unconfirmed |
| <details><summary>`zwp_idle_inhibit_manager_v1` v1</summary>**Requests** `destroy`, `create_inhibitor`<br>[idle-inhibit-unstable-v1][xml-39]</details> | **✓ Supported** |
| <details><summary>`zwp_idle_inhibitor_v1` v1</summary>**Requests** `destroy`<br>[idle-inhibit-unstable-v1][xml-39]</details> | **✓ Supported** |
| <details><summary>`zwp_input_method_context_v1` v1</summary>**Requests** `destroy`, `commit_string`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `delete_surrounding_text`, `cursor_position`, `modifiers_map`, `keysym`, `grab_keyboard`, `key`, `modifiers`, `language`, `text_direction`<br>**Events** `surrounding_text`, `reset`, `content_type`, `invoke_action`, `commit_state`, `preferred_language`<br>[input-method-unstable-v1][xml-40]</details> | − Unconfirmed |
| <details><summary>`zwp_input_method_v1` v1</summary>**Events** `activate`, `deactivate`<br>[input-method-unstable-v1][xml-40]</details> | − Unconfirmed |
| <details><summary>`zwp_input_panel_v1` v1</summary>**Requests** `get_input_panel_surface`<br>[input-method-unstable-v1][xml-40]</details> | − Unconfirmed |
| <details><summary>`zwp_input_panel_surface_v1` v1</summary>**Requests** `set_toplevel`, `set_overlay_panel`<br>[input-method-unstable-v1][xml-40]</details> | − Unconfirmed |
| <details><summary>`zwp_input_timestamps_manager_v1` v1</summary>**Requests** `destroy`, `get_keyboard_timestamps`, `get_pointer_timestamps`, `get_touch_timestamps`<br>[input-timestamps-unstable-v1][xml-41]</details> | − Unconfirmed |
| <details><summary>`zwp_input_timestamps_v1` v1</summary>**Requests** `destroy`<br>**Events** `timestamp`<br>[input-timestamps-unstable-v1][xml-41]</details> | − Unconfirmed |
| <details><summary>`zwp_keyboard_shortcuts_inhibit_manager_v1` v1</summary>**Requests** `destroy`, `inhibit_shortcuts`<br>[keyboard-shortcuts-inhibit-unstable-v1][xml-42]</details> | **✓ Supported** |
| <details><summary>`zwp_keyboard_shortcuts_inhibitor_v1` v1</summary>**Requests** `destroy`<br>**Events** `active`, `inactive`<br>[keyboard-shortcuts-inhibit-unstable-v1][xml-42]</details> | **✓ Supported** |
| <details><summary>`zwp_linux_dmabuf_v1` v5</summary>**Requests** `destroy`, `create_params`, `get_default_feedback`, `get_surface_feedback`<br>**Events** `format`, `modifier`<br>[linux-dmabuf-unstable-v1][xml-43]</details> | **✓ Supported** |
| <details><summary>`zwp_linux_buffer_params_v1` v5</summary>**Requests** `destroy`, `add`, `create`, `create_immed`<br>**Events** `created`, `failed`<br>[linux-dmabuf-unstable-v1][xml-43]</details> | **✓ Supported** |
| <details><summary>`zwp_linux_dmabuf_feedback_v1` v5</summary>**Requests** `destroy`<br>**Events** `done`, `format_table`, `main_device`, `tranche_done`, `tranche_target_device`, `tranche_formats`, `tranche_flags`<br>[linux-dmabuf-unstable-v1][xml-43]</details> | **✓ Supported** |
| <details><summary>`zwp_linux_explicit_synchronization_v1` v2</summary>**Requests** `destroy`, `get_synchronization`<br>[linux-explicit-synchronization-unstable-v1][xml-44]</details> | − Unconfirmed |
| <details><summary>`zwp_linux_surface_synchronization_v1` v2</summary>**Requests** `destroy`, `set_acquire_fence`, `get_release`<br>[linux-explicit-synchronization-unstable-v1][xml-44]</details> | − Unconfirmed |
| <details><summary>`zwp_linux_buffer_release_v1` v1</summary>**Events** `fenced_release`, `immediate_release`<br>[linux-explicit-synchronization-unstable-v1][xml-44]</details> | − Unconfirmed |
| <details><summary>`zwp_pointer_constraints_v1` v1</summary>**Requests** `destroy`, `lock_pointer`, `confine_pointer`<br>[pointer-constraints-unstable-v1][xml-45]</details> | **✓ Supported** |
| <details><summary>`zwp_locked_pointer_v1` v1</summary>**Requests** `destroy`, `set_cursor_position_hint`, `set_region`<br>**Events** `locked`, `unlocked`<br>[pointer-constraints-unstable-v1][xml-45]</details> | **✓ Supported** |
| <details><summary>`zwp_confined_pointer_v1` v1</summary>**Requests** `destroy`, `set_region`<br>**Events** `confined`, `unconfined`<br>[pointer-constraints-unstable-v1][xml-45]</details> | **✓ Supported** |
| <details><summary>`zwp_pointer_gestures_v1` v3</summary>**Requests** `get_swipe_gesture`, `get_pinch_gesture`, `release`, `get_hold_gesture`<br>[pointer-gestures-unstable-v1][xml-46]</details> | **✓ Supported** |
| <details><summary>`zwp_pointer_gesture_swipe_v1` v3</summary>**Requests** `destroy`<br>**Events** `begin`, `update`, `end`<br>[pointer-gestures-unstable-v1][xml-46]</details> | **✓ Supported** |
| <details><summary>`zwp_pointer_gesture_pinch_v1` v3</summary>**Requests** `destroy`<br>**Events** `begin`, `update`, `end`<br>[pointer-gestures-unstable-v1][xml-46]</details> | **✓ Supported** |
| <details><summary>`zwp_pointer_gesture_hold_v1` v3</summary>**Requests** `destroy`<br>**Events** `begin`, `end`<br>[pointer-gestures-unstable-v1][xml-46]</details> | **✓ Supported** |
| <details><summary>`zwp_primary_selection_device_manager_v1` v1</summary>**Requests** `create_source`, `get_device`, `destroy`<br>[primary-selection-unstable-v1][xml-47]</details> | **✓ Supported** |
| <details><summary>`zwp_primary_selection_device_v1` v1</summary>**Requests** `set_selection`, `destroy`<br>**Events** `data_offer`, `selection`<br>[primary-selection-unstable-v1][xml-47]</details> | **✓ Supported** |
| <details><summary>`zwp_primary_selection_offer_v1` v1</summary>**Requests** `receive`, `destroy`<br>**Events** `offer`<br>[primary-selection-unstable-v1][xml-47]</details> | **✓ Supported** |
| <details><summary>`zwp_primary_selection_source_v1` v1</summary>**Requests** `offer`, `destroy`<br>**Events** `send`, `cancelled`<br>[primary-selection-unstable-v1][xml-47]</details> | **✓ Supported** |
| <details><summary>`zwp_relative_pointer_manager_v1` v1</summary>**Requests** `destroy`, `get_relative_pointer`<br>[relative-pointer-unstable-v1][xml-48]</details> | **✓ Supported** |
| <details><summary>`zwp_relative_pointer_v1` v1</summary>**Requests** `destroy`<br>**Events** `relative_motion`<br>[relative-pointer-unstable-v1][xml-48]</details> | **✓ Supported** |
| <details><summary>`zwp_tablet_manager_v1` v1</summary>**Requests** `get_tablet_seat`, `destroy`<br>[tablet-unstable-v1][xml-49]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_seat_v1` v1</summary>**Requests** `destroy`<br>**Events** `tablet_added`, `tool_added`<br>[tablet-unstable-v1][xml-49]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_tool_v1` v1</summary>**Requests** `set_cursor`, `destroy`<br>**Events** `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame`<br>[tablet-unstable-v1][xml-49]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_v1` v1</summary>**Requests** `destroy`<br>**Events** `name`, `id`, `path`, `done`, `removed`<br>[tablet-unstable-v1][xml-49]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_manager_v2` v1</summary>**Requests** `get_tablet_seat`, `destroy`<br>[tablet-unstable-v2][xml-50]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_seat_v2` v1</summary>**Requests** `destroy`<br>**Events** `tablet_added`, `tool_added`, `pad_added`<br>[tablet-unstable-v2][xml-50]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_tool_v2` v1</summary>**Requests** `set_cursor`, `destroy`<br>**Events** `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame`<br>[tablet-unstable-v2][xml-50]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_v2` v1</summary>**Requests** `destroy`<br>**Events** `name`, `id`, `path`, `done`, `removed`<br>[tablet-unstable-v2][xml-50]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_ring_v2` v1</summary>**Requests** `set_feedback`, `destroy`<br>**Events** `source`, `angle`, `stop`, `frame`<br>[tablet-unstable-v2][xml-50]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_strip_v2` v1</summary>**Requests** `set_feedback`, `destroy`<br>**Events** `source`, `position`, `stop`, `frame`<br>[tablet-unstable-v2][xml-50]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_group_v2` v1</summary>**Requests** `destroy`<br>**Events** `buttons`, `ring`, `strip`, `modes`, `done`, `mode_switch`<br>[tablet-unstable-v2][xml-50]</details> | − Unconfirmed |
| <details><summary>`zwp_tablet_pad_v2` v1</summary>**Requests** `set_feedback`, `destroy`<br>**Events** `group`, `path`, `buttons`, `done`, `button`, `enter`, `leave`, `removed`<br>[tablet-unstable-v2][xml-50]</details> | − Unconfirmed |
| <details><summary>`zwp_text_input_v1` v1</summary>**Requests** `activate`, `deactivate`, `show_input_panel`, `hide_input_panel`, `reset`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `commit_state`, `invoke_action`<br>**Events** `enter`, `leave`, `modifiers_map`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `keysym`, `language`, `text_direction`<br>[text-input-unstable-v1][xml-51]</details> | − Unconfirmed |
| <details><summary>`zwp_text_input_manager_v1` v1</summary>**Requests** `create_text_input`<br>[text-input-unstable-v1][xml-51]</details> | − Unconfirmed |
| <details><summary>`zwp_text_input_v3` v2</summary>**Requests** `destroy`, `enable`, `disable`, `set_surrounding_text`, `set_text_change_cause`, `set_content_type`, `set_cursor_rectangle`, `commit`, `set_available_actions`, `show_input_panel`, `hide_input_panel`<br>**Events** `enter`, `leave`, `preedit_string`, `commit_string`, `delete_surrounding_text`, `done`, `action`, `language`, `preedit_hint`<br>[text-input-unstable-v3][xml-52]</details> | **✓ Supported** |
| <details><summary>`zwp_text_input_manager_v3` v2</summary>**Requests** `destroy`, `get_text_input`<br>[text-input-unstable-v3][xml-52]</details> | **✓ Supported** |
| <details><summary>`zxdg_decoration_manager_v1` v2</summary>**Requests** `destroy`, `get_toplevel_decoration`<br>[xdg-decoration-unstable-v1][xml-53]</details> | **✓ Supported** |
| <details><summary>`zxdg_toplevel_decoration_v1` v2</summary>**Requests** `destroy`, `set_mode`, `unset_mode`<br>**Events** `configure`<br>[xdg-decoration-unstable-v1][xml-53]</details> | **✓ Supported** |
| <details><summary>`zxdg_exporter_v1` v1</summary>**Requests** `destroy`, `export`<br>[xdg-foreign-unstable-v1][xml-54]</details> | − Unconfirmed |
| <details><summary>`zxdg_importer_v1` v1</summary>**Requests** `destroy`, `import`<br>[xdg-foreign-unstable-v1][xml-54]</details> | − Unconfirmed |
| <details><summary>`zxdg_exported_v1` v1</summary>**Requests** `destroy`<br>**Events** `handle`<br>[xdg-foreign-unstable-v1][xml-54]</details> | − Unconfirmed |
| <details><summary>`zxdg_imported_v1` v1</summary>**Requests** `destroy`, `set_parent_of`<br>**Events** `destroyed`<br>[xdg-foreign-unstable-v1][xml-54]</details> | − Unconfirmed |
| <details><summary>`zxdg_exporter_v2` v1</summary>**Requests** `destroy`, `export_toplevel`<br>[xdg-foreign-unstable-v2][xml-55]</details> | **✓ Supported** |
| <details><summary>`zxdg_importer_v2` v1</summary>**Requests** `destroy`, `import_toplevel`<br>[xdg-foreign-unstable-v2][xml-55]</details> | **✓ Supported** |
| <details><summary>`zxdg_exported_v2` v1</summary>**Requests** `destroy`<br>**Events** `handle`<br>[xdg-foreign-unstable-v2][xml-55]</details> | **✓ Supported** |
| <details><summary>`zxdg_imported_v2` v1</summary>**Requests** `destroy`, `set_parent_of`<br>**Events** `destroyed`<br>[xdg-foreign-unstable-v2][xml-55]</details> | **✓ Supported** |
| <details><summary>`zxdg_output_manager_v1` v3</summary>**Requests** `destroy`, `get_xdg_output`<br>[xdg-output-unstable-v1][xml-56]</details> | **✓ Supported** |
| <details><summary>`zxdg_output_v1` v3</summary>**Requests** `destroy`<br>**Events** `logical_position`, `logical_size`, `done`, `name`, `description`<br>[xdg-output-unstable-v1][xml-56]</details> | **✓ Supported** |
| <details><summary>`xdg_shell` v1</summary>**Requests** `destroy`, `use_unstable_version`, `get_xdg_surface`, `get_xdg_popup`, `pong`<br>**Events** `ping`<br>[xdg-shell-unstable-v5][xml-57]</details> | − Unconfirmed |
| <details><summary>`xdg_surface` v1</summary>**Requests** `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `ack_configure`, `set_window_geometry`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized`<br>**Events** `configure`, `close`<br>[xdg-shell-unstable-v5][xml-57]</details> | − Unconfirmed |
| <details><summary>`xdg_popup` v1</summary>**Requests** `destroy`<br>**Events** `popup_done`<br>[xdg-shell-unstable-v5][xml-57]</details> | − Unconfirmed |
| <details><summary>`zxdg_shell_v6` v1</summary>**Requests** `destroy`, `create_positioner`, `get_xdg_surface`, `pong`<br>**Events** `ping`<br>[xdg-shell-unstable-v6][xml-58]</details> | − Unconfirmed |
| <details><summary>`zxdg_positioner_v6` v1</summary>**Requests** `destroy`, `set_size`, `set_anchor_rect`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset`<br>[xdg-shell-unstable-v6][xml-58]</details> | − Unconfirmed |
| <details><summary>`zxdg_surface_v6` v1</summary>**Requests** `destroy`, `get_toplevel`, `get_popup`, `set_window_geometry`, `ack_configure`<br>**Events** `configure`<br>[xdg-shell-unstable-v6][xml-58]</details> | − Unconfirmed |
| <details><summary>`zxdg_toplevel_v6` v1</summary>**Requests** `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `set_max_size`, `set_min_size`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized`<br>**Events** `configure`, `close`<br>[xdg-shell-unstable-v6][xml-58]</details> | − Unconfirmed |
| <details><summary>`zxdg_popup_v6` v1</summary>**Requests** `destroy`, `grab`<br>**Events** `configure`, `popup_done`<br>[xdg-shell-unstable-v6][xml-58]</details> | − Unconfirmed |
| <details><summary>`zwp_xwayland_keyboard_grab_manager_v1` v1</summary>**Requests** `destroy`, `grab_keyboard`<br>[xwayland-keyboard-grab-unstable-v1][xml-59]</details> | − Unconfirmed |
| <details><summary>`zwp_xwayland_keyboard_grab_v1` v1</summary>**Requests** `destroy`<br>[xwayland-keyboard-grab-unstable-v1][xml-59]</details> | − Unconfirmed |

## wlroots

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`zwlr_data_control_manager_v1` v2</summary>**Requests** `create_data_source`, `get_data_device`, `destroy`<br>[wlr-data-control-unstable-v1][xml-60]</details> | **✓ Supported** |
| <details><summary>`zwlr_data_control_device_v1` v2</summary>**Requests** `set_selection`, `destroy`, `set_primary_selection`<br>**Events** `data_offer`, `selection`, `finished`, `primary_selection`<br>[wlr-data-control-unstable-v1][xml-60]</details> | **✓ Supported** |
| <details><summary>`zwlr_data_control_source_v1` v1</summary>**Requests** `offer`, `destroy`<br>**Events** `send`, `cancelled`<br>[wlr-data-control-unstable-v1][xml-60]</details> | **✓ Supported** |
| <details><summary>`zwlr_data_control_offer_v1` v1</summary>**Requests** `receive`, `destroy`<br>**Events** `offer`<br>[wlr-data-control-unstable-v1][xml-60]</details> | **✓ Supported** |
| <details><summary>`zwlr_export_dmabuf_manager_v1` v1</summary>**Requests** `capture_output`, `destroy`<br>[wlr-export-dmabuf-unstable-v1][xml-61]</details> | − Unconfirmed |
| <details><summary>`zwlr_export_dmabuf_frame_v1` v1</summary>**Requests** `destroy`<br>**Events** `frame`, `object`, `ready`, `cancel`<br>[wlr-export-dmabuf-unstable-v1][xml-61]</details> | − Unconfirmed |
| <details><summary>`zwlr_foreign_toplevel_manager_v1` v3</summary>**Requests** `stop`<br>**Events** `toplevel`, `finished`<br>[wlr-foreign-toplevel-management-unstable-v1][xml-62]</details> | **✓ Supported** |
| <details><summary>`zwlr_foreign_toplevel_handle_v1` v3</summary>**Requests** `set_maximized`, `unset_maximized`, `set_minimized`, `unset_minimized`, `activate`, `close`, `set_rectangle`, `destroy`, `set_fullscreen`, `unset_fullscreen`<br>**Events** `title`, `app_id`, `output_enter`, `output_leave`, `state`, `done`, `closed`, `parent`<br>[wlr-foreign-toplevel-management-unstable-v1][xml-62]</details> | **✓ Supported** |
| <details><summary>`zwlr_gamma_control_manager_v1` v1</summary>**Requests** `get_gamma_control`, `destroy`<br>[wlr-gamma-control-unstable-v1][xml-63]</details> | − Unconfirmed |
| <details><summary>`zwlr_gamma_control_v1` v1</summary>**Requests** `set_gamma`, `destroy`<br>**Events** `gamma_size`, `failed`<br>[wlr-gamma-control-unstable-v1][xml-63]</details> | − Unconfirmed |
| <details><summary>`zwlr_input_inhibit_manager_v1` v1</summary>**Requests** `get_inhibitor`<br>[wlr-input-inhibitor-unstable-v1][xml-64]</details> | − Unconfirmed |
| <details><summary>`zwlr_input_inhibitor_v1` v1</summary>**Requests** `destroy`<br>[wlr-input-inhibitor-unstable-v1][xml-64]</details> | − Unconfirmed |
| <details><summary>`zwlr_layer_shell_v1` v5</summary>**Requests** `get_layer_surface`, `destroy`<br>[wlr-layer-shell-unstable-v1][xml-65]</details> | **✓ Supported** |
| <details><summary>`zwlr_layer_surface_v1` v5</summary>**Requests** `set_size`, `set_anchor`, `set_exclusive_zone`, `set_margin`, `set_keyboard_interactivity`, `get_popup`, `ack_configure`, `destroy`, `set_layer`, `set_exclusive_edge`<br>**Events** `configure`, `closed`<br>[wlr-layer-shell-unstable-v1][xml-65]</details> | **✓ Supported** |
| <details><summary>`zwlr_output_manager_v1` v4</summary>**Requests** `create_configuration`, `stop`<br>**Events** `head`, `done`, `finished`<br>[wlr-output-management-unstable-v1][xml-66]</details> | **✓ Supported** |
| <details><summary>`zwlr_output_head_v1` v4</summary>**Requests** `release`<br>**Events** `name`, `description`, `physical_size`, `mode`, `enabled`, `current_mode`, `position`, `transform`, `scale`, `finished`, `make`, `model`, `serial_number`, `adaptive_sync`<br>[wlr-output-management-unstable-v1][xml-66]</details> | **✓ Supported** |
| <details><summary>`zwlr_output_mode_v1` v3</summary>**Requests** `release`<br>**Events** `size`, `refresh`, `preferred`, `finished`<br>[wlr-output-management-unstable-v1][xml-66]</details> | **✓ Supported** |
| <details><summary>`zwlr_output_configuration_v1` v4</summary>**Requests** `enable_head`, `disable_head`, `apply`, `test`, `destroy`<br>**Events** `succeeded`, `failed`, `cancelled`<br>[wlr-output-management-unstable-v1][xml-66]</details> | **✓ Supported** |
| <details><summary>`zwlr_output_configuration_head_v1` v4</summary>**Requests** `set_mode`, `set_custom_mode`, `set_position`, `set_transform`, `set_scale`, `set_adaptive_sync`<br>[wlr-output-management-unstable-v1][xml-66]</details> | **✓ Supported** |
| <details><summary>`zwlr_output_power_manager_v1` v1</summary>**Requests** `get_output_power`, `destroy`<br>[wlr-output-power-management-unstable-v1][xml-67]</details> | − Unconfirmed |
| <details><summary>`zwlr_output_power_v1` v1</summary>**Requests** `set_mode`, `destroy`<br>**Events** `mode`, `failed`<br>[wlr-output-power-management-unstable-v1][xml-67]</details> | − Unconfirmed |
| <details><summary>`zwlr_screencopy_manager_v1` v3</summary>**Requests** `capture_output`, `capture_output_region`, `destroy`<br>[wlr-screencopy-unstable-v1][xml-68]</details> | **✓ Supported** |
| <details><summary>`zwlr_screencopy_frame_v1` v3</summary>**Requests** `copy`, `destroy`, `copy_with_damage`<br>**Events** `buffer`, `flags`, `ready`, `failed`, `damage`, `linux_dmabuf`, `buffer_done`<br>[wlr-screencopy-unstable-v1][xml-68]</details> | **✓ Supported** |
| <details><summary>`zwlr_virtual_pointer_v1` v2</summary>**Requests** `motion`, `motion_absolute`, `button`, `axis`, `frame`, `axis_source`, `axis_stop`, `axis_discrete`, `destroy`<br>[wlr-virtual-pointer-unstable-v1][xml-69]</details> | − Unconfirmed |
| <details><summary>`zwlr_virtual_pointer_manager_v1` v2</summary>**Requests** `create_virtual_pointer`, `destroy`, `create_virtual_pointer_with_output`<br>[wlr-virtual-pointer-unstable-v1][xml-69]</details> | − Unconfirmed |

## Misc

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`gtk_primary_selection_device_manager` v1</summary>**Requests** `create_source`, `get_device`, `destroy`<br>[gtk-primary-selection][xml-70]</details> | − Unconfirmed |
| <details><summary>`gtk_primary_selection_device` v1</summary>**Requests** `set_selection`, `destroy`<br>**Events** `data_offer`, `selection`<br>[gtk-primary-selection][xml-70]</details> | − Unconfirmed |
| <details><summary>`gtk_primary_selection_offer` v1</summary>**Requests** `receive`, `destroy`<br>**Events** `offer`<br>[gtk-primary-selection][xml-70]</details> | − Unconfirmed |
| <details><summary>`gtk_primary_selection_source` v1</summary>**Requests** `offer`, `destroy`<br>**Events** `send`, `cancelled`<br>[gtk-primary-selection][xml-70]</details> | − Unconfirmed |
| <details><summary>`zwp_input_method_v2` v1</summary>**Requests** `commit_string`, `set_preedit_string`, `delete_surrounding_text`, `commit`, `get_input_popup_surface`, `grab_keyboard`, `destroy`<br>**Events** `activate`, `deactivate`, `surrounding_text`, `text_change_cause`, `content_type`, `done`, `unavailable`<br>[input-method-unstable-v2][xml-71]</details> | **✓ Supported** |
| <details><summary>`zwp_input_popup_surface_v2` v1</summary>**Requests** `destroy`<br>**Events** `text_input_rectangle`<br>[input-method-unstable-v2][xml-71]</details> | **✓ Supported** |
| <details><summary>`zwp_input_method_keyboard_grab_v2` v1</summary>**Requests** `release`<br>**Events** `keymap`, `key`, `modifiers`, `repeat_info`<br>[input-method-unstable-v2][xml-71]</details> | **✓ Supported** |
| <details><summary>`zwp_input_method_manager_v2` v1</summary>**Requests** `get_input_method`, `destroy`<br>[input-method-unstable-v2][xml-71]</details> | **✓ Supported** |
| <details><summary>`org_kde_kwin_server_decoration_manager` v1</summary>**Requests** `create`<br>**Events** `default_mode`<br>[server-decoration][xml-72]</details> | **✓ Supported** |
| <details><summary>`org_kde_kwin_server_decoration` v1</summary>**Requests** `release`, `request_mode`<br>**Events** `mode`<br>[server-decoration][xml-72]</details> | **✓ Supported** |
| <details><summary>`zwp_virtual_keyboard_v1` v1</summary>**Requests** `keymap`, `key`, `modifiers`, `destroy`<br>[virtual-keyboard-unstable-v1][xml-73]</details> | **✓ Supported** |
| <details><summary>`zwp_virtual_keyboard_manager_v1` v1</summary>**Requests** `create_virtual_keyboard`<br>[virtual-keyboard-unstable-v1][xml-73]</details> | **✓ Supported** |

## Experimental

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`xx_input_method_v1` v2</summary>**Requests** `commit_string`, `set_preedit_string`, `delete_surrounding_text`, `commit`, `get_input_popup_surface`, `destroy`<br>**Events** `activate`, `deactivate`, `surrounding_text`, `text_change_cause`, `content_type`, `done`, `unavailable`<br>[xx-input-method-v2][xml-74]</details> | − Unconfirmed |
| <details><summary>`xx_input_popup_surface_v2` v1</summary>**Requests** `ack_configure`, `reposition`, `destroy`<br>**Events** `start_configure`, `repositioned`<br>[xx-input-method-v2][xml-74]</details> | − Unconfirmed |
| <details><summary>`xx_input_popup_positioner_v1` v1</summary>**Requests** `destroy`, `set_size`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset`, `set_reactive`<br>[xx-input-method-v2][xml-74]</details> | − Unconfirmed |
| <details><summary>`xx_input_method_manager_v2` v2</summary>**Requests** `get_input_method`, `get_positioner`, `destroy`<br>[xx-input-method-v2][xml-74]</details> | − Unconfirmed |
| <details><summary>`xx_session_manager_v1` v1</summary>**Requests** `destroy`, `get_session`<br>[xx-session-management-v1][xml-75]</details> | − Unconfirmed |
| <details><summary>`xx_session_v1` v1</summary>**Requests** `destroy`, `remove`, `add_toplevel`, `restore_toplevel`<br>**Events** `created`, `restored`, `replaced`<br>[xx-session-management-v1][xml-75]</details> | − Unconfirmed |
| <details><summary>`xx_toplevel_session_v1` v1</summary>**Requests** `destroy`, `remove`<br>**Events** `restored`<br>[xx-session-management-v1][xml-75]</details> | − Unconfirmed |

## KDE Plasma

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`org_kde_kwin_appmenu_manager` v2</summary>**Requests** `create`, `release`<br>[appmenu][xml-76]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_appmenu` v2</summary>**Requests** `set_address`, `release`<br>[appmenu][xml-76]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_blur_manager` v1</summary>**Requests** `create`, `unset`<br>[blur][xml-77]</details> | **✓ Supported** |
| <details><summary>`org_kde_kwin_blur` v1</summary>**Requests** `commit`, `set_region`, `release`<br>[blur][xml-77]</details> | **✓ Supported** |
| <details><summary>`org_kde_kwin_contrast_manager` v2</summary>**Requests** `create`, `unset`<br>[contrast][xml-78]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_contrast` v2</summary>**Requests** `commit`, `set_region`, `set_contrast`, `set_intensity`, `set_saturation`, `release`, `set_frost`, `unset_frost`<br>[contrast][xml-78]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_dpms_manager` v1</summary>**Requests** `get`<br>[dpms][xml-79]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_dpms` v1</summary>**Requests** `set`, `release`<br>**Events** `supported`, `mode`, `done`<br>[dpms][xml-79]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_fake_input` v5</summary>**Requests** `authenticate`, `pointer_motion`, `button`, `axis`, `touch_down`, `touch_motion`, `touch_up`, `touch_cancel`, `touch_frame`, `pointer_motion_absolute`, `keyboard_key`, `destroy`<br>[fake-input][xml-80]</details> | − Unconfirmed |
| <details><summary>`_wl_fullscreen_shell` v1</summary>**Requests** `release`, `present_surface`, `present_surface_for_mode`<br>**Events** `capability`<br>[fullscreen-shell][xml-81]</details> | − Unconfirmed |
| <details><summary>`_wl_fullscreen_shell_mode_feedback` v1</summary>**Events** `mode_successful`, `mode_failed`, `present_cancelled`<br>[fullscreen-shell][xml-81]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_idle` v1</summary>**Requests** `get_idle_timeout`<br>[idle][xml-82]</details> | **✓ Supported** |
| <details><summary>`org_kde_kwin_idle_timeout` v1</summary>**Requests** `release`, `simulate_user_activity`<br>**Events** `idle`, `resumed`<br>[idle][xml-82]</details> | **✓ Supported** |
| <details><summary>`kde_external_brightness_v1` v2</summary>**Requests** `destroy`, `create_brightness_control`<br>[kde-external-brightness-v1][xml-83]</details> | − Unconfirmed |
| <details><summary>`kde_external_brightness_device_v1` v2</summary>**Requests** `destroy`, `set_internal`, `set_edid`, `set_max_brightness`, `commit`, `set_observed_brightness`<br>**Events** `requested_brightness`<br>[kde-external-brightness-v1][xml-83]</details> | − Unconfirmed |
| <details><summary>`kde_lockscreen_overlay_v1` v1</summary>**Requests** `allow`, `destroy`<br>[kde-lockscreen-overlay-v1][xml-84]</details> | − Unconfirmed |
| <details><summary>`kde_output_device_v2` v11</summary>**Events** `geometry`, `current_mode`, `mode`, `done`, `scale`, `edid`, `enabled`, `uuid`, `serial_number`, `eisa_id`, `capabilities`, `overscan`, `vrr_policy`, `rgb_range`, `name`, `high_dynamic_range`, `sdr_brightness`, `wide_color_gamut`, `auto_rotate_policy`, `icc_profile_path`, `brightness_metadata`, `brightness_overrides`, `sdr_gamut_wideness`, `color_profile_source`, `brightness`, `color_power_tradeoff`, `dimming`<br>[kde-output-device-v2][xml-85]</details> | − Unconfirmed |
| <details><summary>`kde_output_device_mode_v2` v1</summary>**Events** `size`, `refresh`, `preferred`, `removed`<br>[kde-output-device-v2][xml-85]</details> | − Unconfirmed |
| <details><summary>`kde_output_management_v2` v12</summary>**Requests** `create_configuration`<br>[kde-output-management-v2][xml-86]</details> | − Unconfirmed |
| <details><summary>`kde_output_configuration_v2` v12</summary>**Requests** `enable`, `mode`, `transform`, `position`, `scale`, `apply`, `destroy`, `overscan`, `set_vrr_policy`, `set_rgb_range`, `set_primary_output`, `set_priority`, `set_high_dynamic_range`, `set_sdr_brightness`, `set_wide_color_gamut`, `set_auto_rotate_policy`, `set_icc_profile_path`, `set_brightness_overrides`, `set_sdr_gamut_wideness`, `set_color_profile_source`, `set_brightness`, `set_color_power_tradeoff`, `set_dimming`<br>**Events** `applied`, `failed`, `failure_reason`<br>[kde-output-management-v2][xml-86]</details> | − Unconfirmed |
| <details><summary>`kde_output_order_v1` v1</summary>**Requests** `destroy`<br>**Events** `output`, `done`<br>[kde-output-order-v1][xml-87]</details> | **✓ Supported** |
| <details><summary>`kde_primary_output_v1` v2</summary>**Requests** `destroy`<br>**Events** `primary_output`<br>[kde-primary-output-v1][xml-88]</details> | **✓ Supported** |
| <details><summary>`kde_screen_edge_manager_v1` v1</summary>**Requests** `destroy`, `get_auto_hide_screen_edge`<br>[kde-screen-edge-v1][xml-89]</details> | − Unconfirmed |
| <details><summary>`kde_auto_hide_screen_edge_v1` v1</summary>**Requests** `destroy`, `deactivate`, `activate`<br>[kde-screen-edge-v1][xml-89]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_keystate` v5</summary>**Requests** `fetchStates`, `destroy`<br>**Events** `stateChanged`<br>[keystate][xml-90]</details> | **✓ Supported** |
| <details><summary>`org_kde_plasma_virtual_desktop_management` v2</summary>**Requests** `get_virtual_desktop`, `request_create_virtual_desktop`, `request_remove_virtual_desktop`<br>**Events** `desktop_created`, `desktop_removed`, `done`, `rows`<br>[org-kde-plasma-virtual-desktop][xml-91]</details> | − Unconfirmed |
| <details><summary>`org_kde_plasma_virtual_desktop` v1</summary>**Requests** `request_activate`<br>**Events** `desktop_id`, `name`, `activated`, `deactivated`, `done`, `removed`<br>[org-kde-plasma-virtual-desktop][xml-91]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_outputmanagement` v4</summary>**Requests** `create_configuration`<br>[output-management][xml-92]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_outputconfiguration` v4</summary>**Requests** `enable`, `mode`, `transform`, `position`, `scale`, `apply`, `scalef`, `colorcurves`, `destroy`, `overscan`, `set_vrr_policy`<br>**Events** `applied`, `failed`<br>[output-management][xml-92]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_outputdevice` v4</summary>**Events** `geometry`, `mode`, `done`, `scale`, `edid`, `enabled`, `uuid`, `scalef`, `colorcurves`, `serial_number`, `eisa_id`, `capabilities`, `overscan`, `vrr_policy`<br>[outputdevice][xml-93]</details> | − Unconfirmed |
| <details><summary>`org_kde_plasma_shell` v8</summary>**Requests** `get_surface`<br>[plasma-shell][xml-94]</details> | − Unconfirmed |
| <details><summary>`org_kde_plasma_surface` v8</summary>**Requests** `destroy`, `set_output`, `set_position`, `set_role`, `set_panel_behavior`, `set_skip_taskbar`, `panel_auto_hide_hide`, `panel_auto_hide_show`, `set_panel_takes_focus`, `set_skip_switcher`, `open_under_cursor`<br>**Events** `auto_hidden_panel_hidden`, `auto_hidden_panel_shown`<br>[plasma-shell][xml-94]</details> | − Unconfirmed |
| <details><summary>`org_kde_plasma_window_management` v18</summary>**Requests** `show_desktop`, `get_window`, `get_window_by_uuid`, `get_stacking_order`<br>**Events** `show_desktop_changed`, `window`, `stacking_order_changed`, `stacking_order_uuid_changed`, `window_with_uuid`, `stacking_order_changed_2`<br>[plasma-window-management][xml-95]</details> | − Unconfirmed |
| <details><summary>`org_kde_plasma_window` v18</summary>**Requests** `set_state`, `set_virtual_desktop`, `set_minimized_geometry`, `unset_minimized_geometry`, `close`, `request_move`, `request_resize`, `destroy`, `get_icon`, `request_enter_virtual_desktop`, `request_enter_new_virtual_desktop`, `request_leave_virtual_desktop`, `request_enter_activity`, `request_leave_activity`, `send_to_output`<br>**Events** `title_changed`, `app_id_changed`, `state_changed`, `virtual_desktop_changed`, `themed_icon_name_changed`, `unmapped`, `initial_state`, `parent_window`, `geometry`, `icon_changed`, `pid_changed`, `virtual_desktop_entered`, `virtual_desktop_left`, `application_menu`, `activity_entered`, `activity_left`, `resource_name_changed`, `client_geometry`<br>[plasma-window-management][xml-95]</details> | − Unconfirmed |
| <details><summary>`org_kde_plasma_activation_feedback` v1</summary>**Requests** `destroy`<br>**Events** `activation`<br>[plasma-window-management][xml-95]</details> | − Unconfirmed |
| <details><summary>`org_kde_plasma_activation` v1</summary>**Requests** `destroy`<br>**Events** `app_id`, `finished`<br>[plasma-window-management][xml-95]</details> | − Unconfirmed |
| <details><summary>`org_kde_plasma_stacking_order` v17</summary>**Events** `window`, `done`<br>[plasma-window-management][xml-95]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_remote_access_manager` v1</summary>**Requests** `get_buffer`, `release`<br>**Events** `buffer_ready`<br>[remote-access][xml-96]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_remote_buffer` v1</summary>**Requests** `release`<br>**Events** `gbm_handle`<br>[remote-access][xml-96]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_server_decoration_palette_manager` v1</summary>**Requests** `create`<br>[server-decoration-palette][xml-97]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_server_decoration_palette` v1</summary>**Requests** `set_palette`, `release`<br>[server-decoration-palette][xml-97]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_server_decoration_manager` v1</summary>**Requests** `create`<br>**Events** `default_mode`<br>[server-decoration][xml-98]</details> | **✓ Supported** |
| <details><summary>`org_kde_kwin_server_decoration` v1</summary>**Requests** `release`, `request_mode`<br>**Events** `mode`<br>[server-decoration][xml-98]</details> | **✓ Supported** |
| <details><summary>`org_kde_kwin_shadow_manager` v2</summary>**Requests** `create`, `unset`, `destroy`<br>[shadow][xml-99]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_shadow` v2</summary>**Requests** `commit`, `attach_left`, `attach_top_left`, `attach_top`, `attach_top_right`, `attach_right`, `attach_bottom_right`, `attach_bottom`, `attach_bottom_left`, `set_left_offset`, `set_top_offset`, `set_right_offset`, `set_bottom_offset`, `destroy`<br>[shadow][xml-99]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_slide_manager` v1</summary>**Requests** `create`, `unset`<br>[slide][xml-100]</details> | − Unconfirmed |
| <details><summary>`org_kde_kwin_slide` v1</summary>**Requests** `commit`, `set_location`, `set_offset`, `release`<br>[slide][xml-100]</details> | − Unconfirmed |
| <details><summary>`qt_surface_extension` v1</summary>**Requests** `get_extended_surface`<br>[surface-extension][xml-101]</details> | − Unconfirmed |
| <details><summary>`qt_extended_surface` v1</summary>**Requests** `update_generic_property`, `set_content_orientation_mask`, `set_window_flags`, `raise`, `lower`<br>**Events** `onscreen_visibility`, `set_generic_property`, `close`<br>[surface-extension][xml-101]</details> | − Unconfirmed |
| <details><summary>`zwp_text_input_v2` v1</summary>**Requests** `destroy`, `enable`, `disable`, `show_input_panel`, `hide_input_panel`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `update_state`<br>**Events** `enter`, `leave`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `modifiers_map`, `keysym`, `language`, `text_direction`, `configure_surrounding_text`, `input_method_changed`<br>[text-input-unstable-v2][xml-102]</details> | − Unconfirmed |
| <details><summary>`zwp_text_input_manager_v2` v1</summary>**Requests** `destroy`, `get_text_input`<br>[text-input-unstable-v2][xml-102]</details> | − Unconfirmed |
| <details><summary>`wl_text_input` v1</summary>**Requests** `activate`, `deactivate`, `show_input_panel`, `hide_input_panel`, `reset`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `commit_state`, `invoke_action`<br>**Events** `enter`, `leave`, `modifiers_map`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `keysym`, `language`, `text_direction`<br>[text-input][xml-103]</details> | − Unconfirmed |
| <details><summary>`wl_text_input_manager` v1</summary>**Requests** `create_text_input`<br>[text-input][xml-103]</details> | − Unconfirmed |
| <details><summary>`wl_eglstream_controller` v2</summary>**Requests** `attach_eglstream_consumer`, `attach_eglstream_consumer_attribs`<br>[wayland-eglstream-controller][xml-104]</details> | − Unconfirmed |
| <details><summary>`zkde_screencast_unstable_v1` v4</summary>**Requests** `stream_output`, `stream_window`, `destroy`, `stream_virtual_output`, `stream_region`, `stream_virtual_output_with_description`<br>[zkde-screencast-unstable-v1][xml-105]</details> | − Unconfirmed |
| <details><summary>`zkde_screencast_stream_unstable_v1` v4</summary>**Requests** `close`<br>**Events** `closed`, `created`, `failed`<br>[zkde-screencast-unstable-v1][xml-105]</details> | − Unconfirmed |

## DRM and EGLStream

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`wl_drm` v2</summary>**Requests** `authenticate`, `create_buffer`, `create_planar_buffer`, `create_prime_buffer`<br>**Events** `device`, `format`, `authenticated`, `capabilities`<br>wayland-drm</details> | − Unconfirmed |
| <details><summary>`wl_eglstream_controller` v2</summary>**Requests** `attach_eglstream_consumer`, `attach_eglstream_consumer_attribs`<br>wayland-eglstream-controller</details> | − Unconfirmed |
| <details><summary>`wl_eglstream` v1</summary>wayland-eglstream</details> | − Unconfirmed |
| <details><summary>`wl_eglstream_display` v1</summary>**Requests** `create_stream`, `swap_interval`<br>**Events** `caps`, `swapinterval_override`<br>wayland-eglstream</details> | − Unconfirmed |

## axial-settings-v1


[Private settings XML](../../../crates/axial-wl/axial-settings-v1.xml)

| Interface (XML maximum) | Status |
|---|---|
| <details><summary>`axial_settings_v1` v3</summary>**Requests** `preview_layout`, `inspect`, `preview_schedule`, `keep`, `revert`, `destroy`, `record_shortcut`<br>**Events** `current`, `connector`, `started`, `kept`, `reverted`, `failed`, `virtual_seat`, `recorded`, `recording_key`<br>axial-settings-v1</details> | **✓ Supported** |

## Reference specifications

The inventory covers [Wayland Core](https://wayland.freedesktop.org/docs/html/apa.html) 1.26.0, [wayland-protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) 1.50, [wayland-rs](https://github.com/Smithay/wayland-rs) wlr, misc and plasma 0.3.12, experimental 20250721.0.1 and `/usr/share/wayland-eglstream` on the development system. Each name counts once across the 108 external XML files. Legacy xdg-shell v5 is incompatible with its stable namesake. Both DMA-BUF entries share an implementation.

[xml-1]: https://gitlab.freedesktop.org/wayland/wayland/-/blob/1.26.0/protocol/wayland.xml
[xml-2]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/linux-dmabuf/linux-dmabuf-v1.xml
[xml-3]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/presentation-time/presentation-time.xml
[xml-4]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/tablet/tablet-v2.xml
[xml-5]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/viewporter/viewporter.xml
[xml-6]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/stable/xdg-shell/xdg-shell.xml
[xml-7]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/alpha-modifier/alpha-modifier-v1.xml
[xml-8]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/color-management/color-management-v1.xml
[xml-9]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/color-representation/color-representation-v1.xml
[xml-10]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/commit-timing/commit-timing-v1.xml
[xml-11]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/content-type/content-type-v1.xml
[xml-12]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/cursor-shape/cursor-shape-v1.xml
[xml-13]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/drm-lease/drm-lease-v1.xml
[xml-14]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-background-effect/ext-background-effect-v1.xml
[xml-15]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-data-control/ext-data-control-v1.xml
[xml-16]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-foreign-toplevel-list/ext-foreign-toplevel-list-v1.xml
[xml-17]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-idle-notify/ext-idle-notify-v1.xml
[xml-18]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-image-capture-source/ext-image-capture-source-v1.xml
[xml-19]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-image-copy-capture/ext-image-copy-capture-v1.xml
[xml-20]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-session-lock/ext-session-lock-v1.xml
[xml-21]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-transient-seat/ext-transient-seat-v1.xml
[xml-22]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-workspace/ext-workspace-v1.xml
[xml-23]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/fifo/fifo-v1.xml
[xml-24]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/fractional-scale/fractional-scale-v1.xml
[xml-25]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/linux-drm-syncobj/linux-drm-syncobj-v1.xml
[xml-26]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/pointer-warp/pointer-warp-v1.xml
[xml-27]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/security-context/security-context-v1.xml
[xml-28]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/single-pixel-buffer/single-pixel-buffer-v1.xml
[xml-29]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/tearing-control/tearing-control-v1.xml
[xml-30]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-activation/xdg-activation-v1.xml
[xml-31]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-dialog/xdg-dialog-v1.xml
[xml-32]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-session-management/xdg-session-management-v1.xml
[xml-33]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-system-bell/xdg-system-bell-v1.xml
[xml-34]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-toplevel-drag/xdg-toplevel-drag-v1.xml
[xml-35]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-toplevel-icon/xdg-toplevel-icon-v1.xml
[xml-36]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xdg-toplevel-tag/xdg-toplevel-tag-v1.xml
[xml-37]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/xwayland-shell/xwayland-shell-v1.xml
[xml-38]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/fullscreen-shell/fullscreen-shell-unstable-v1.xml
[xml-39]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/idle-inhibit/idle-inhibit-unstable-v1.xml
[xml-40]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/input-method/input-method-unstable-v1.xml
[xml-41]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/input-timestamps/input-timestamps-unstable-v1.xml
[xml-42]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/keyboard-shortcuts-inhibit/keyboard-shortcuts-inhibit-unstable-v1.xml
[xml-43]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/linux-dmabuf/linux-dmabuf-unstable-v1.xml
[xml-44]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/linux-explicit-synchronization/linux-explicit-synchronization-unstable-v1.xml
[xml-45]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/pointer-constraints/pointer-constraints-unstable-v1.xml
[xml-46]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/pointer-gestures/pointer-gestures-unstable-v1.xml
[xml-47]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/primary-selection/primary-selection-unstable-v1.xml
[xml-48]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/relative-pointer/relative-pointer-unstable-v1.xml
[xml-49]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/tablet/tablet-unstable-v1.xml
[xml-50]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/tablet/tablet-unstable-v2.xml
[xml-51]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/text-input/text-input-unstable-v1.xml
[xml-52]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/text-input/text-input-unstable-v3.xml
[xml-53]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-decoration/xdg-decoration-unstable-v1.xml
[xml-54]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-foreign/xdg-foreign-unstable-v1.xml
[xml-55]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-foreign/xdg-foreign-unstable-v2.xml
[xml-56]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-output/xdg-output-unstable-v1.xml
[xml-57]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-shell/xdg-shell-unstable-v5.xml
[xml-58]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xdg-shell/xdg-shell-unstable-v6.xml
[xml-59]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/unstable/xwayland-keyboard-grab/xwayland-keyboard-grab-unstable-v1.xml
[xml-60]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-data-control-unstable-v1.xml
[xml-61]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-export-dmabuf-unstable-v1.xml
[xml-62]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-foreign-toplevel-management-unstable-v1.xml
[xml-63]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-gamma-control-unstable-v1.xml
[xml-64]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-input-inhibitor-unstable-v1.xml
[xml-65]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-layer-shell-unstable-v1.xml
[xml-66]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-output-management-unstable-v1.xml
[xml-67]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-output-power-management-unstable-v1.xml
[xml-68]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-screencopy-unstable-v1.xml
[xml-69]: https://docs.rs/crate/wayland-protocols-wlr/0.3.12/source/wlr-protocols/unstable/wlr-virtual-pointer-unstable-v1.xml
[xml-70]: https://docs.rs/crate/wayland-protocols-misc/0.3.12/source/protocols/gtk-primary-selection.xml
[xml-71]: https://docs.rs/crate/wayland-protocols-misc/0.3.12/source/protocols/input-method-unstable-v2.xml
[xml-72]: https://docs.rs/crate/wayland-protocols-misc/0.3.12/source/protocols/server-decoration.xml
[xml-73]: https://docs.rs/crate/wayland-protocols-misc/0.3.12/source/protocols/virtual-keyboard-unstable-v1.xml
[xml-74]: https://docs.rs/crate/wayland-protocols-experimental/20250721.0.1/source/protocols/xx-input-method/xx-input-method-v2.xml
[xml-75]: https://docs.rs/crate/wayland-protocols-experimental/20250721.0.1/source/protocols/xx-session-management/xx-session-management-v1.xml
[xml-76]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/appmenu.xml
[xml-77]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/blur.xml
[xml-78]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/contrast.xml
[xml-79]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/dpms.xml
[xml-80]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/fake-input.xml
[xml-81]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/fullscreen-shell.xml
[xml-82]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/idle.xml
[xml-83]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-external-brightness-v1.xml
[xml-84]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-lockscreen-overlay-v1.xml
[xml-85]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-output-device-v2.xml
[xml-86]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-output-management-v2.xml
[xml-87]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-output-order-v1.xml
[xml-88]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-primary-output-v1.xml
[xml-89]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/kde-screen-edge-v1.xml
[xml-90]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/keystate.xml
[xml-91]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/org-kde-plasma-virtual-desktop.xml
[xml-92]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/output-management.xml
[xml-93]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/outputdevice.xml
[xml-94]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/plasma-shell.xml
[xml-95]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/plasma-window-management.xml
[xml-96]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/remote-access.xml
[xml-97]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/server-decoration-palette.xml
[xml-98]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/server-decoration.xml
[xml-99]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/shadow.xml
[xml-100]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/slide.xml
[xml-101]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/surface-extension.xml
[xml-102]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/text-input-unstable-v2.xml
[xml-103]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/text-input.xml
[xml-104]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/wayland-eglstream-controller.xml
[xml-105]: https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/zkde-screencast-unstable-v1.xml
