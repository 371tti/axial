# Wayland API support checklist

[日本語](../jp/wayland-api.md)

Interfaces are grouped by protocol XML file.

<a id="priorities"></a>
[User guide](guide.md) · [Architecture](architecture.md) · [Tasks](../../todo.md#対応順)

- `[x]` Axial or a delegated component provides this feature under the conditions listed below. A check mark does not certify every version and request.
- `[ ]` Unimplemented, unavailable to clients or unverified. This includes legacy and out-of-scope interfaces.

Expand “Requests and events” for all messages defined in the XML. Clients send requests and the compositor sends events. Each object is assessed separately, even when several share a factory.

## Find a protocol by task

| Task | Protocols |
|---|---|
| Windows and panels | [xdg-shell](#xdg-shell) · [Detachable tabs](#xdg-toplevel-drag-v1) · [Activation](#xdg-activation-v1) · [Window management](#wlr-foreign-toplevel-management-unstable-v1) · [Layer Shell](#wlr-layer-shell-unstable-v1) |
| X11 and shortcuts | [Xwayland only](#xwayland-shell-v1) · [Shortcut inhibition](#keyboard-shortcuts-inhibit-unstable-v1) · [Key recording](#axial-settings-v1) · [App registration](guide/settings.md#global-shortcuts-for-applications) |
| Pointer | [Shape](#cursor-shape-v1) · [Relative motion](#relative-pointer-unstable-v1) · [Constraints](#pointer-constraints-unstable-v1) |
| Text and clipboard | [Text input](#text-input-unstable-v3) · [IME](#input-method-unstable-v2) · [ext-data-control](#ext-data-control-v1) · [wlr-data-control](#wlr-data-control-unstable-v1) |
| Displays and synchronization | [Output layout](#wlr-output-management-unstable-v1) · [DMA-BUF](#linux-dmabuf-v1) · [Explicit sync](#linux-drm-syncobj-v1) · [Presentation](#presentation-time) |
| Screen sharing | [Sources](#ext-image-capture-source-v1) · [Image copy](#ext-image-copy-capture-v1) · [wlr-screencopy](#wlr-screencopy-unstable-v1) |

## Index

Axial implements **135 of 277 distinct interfaces** across 108 external XML files. The table counts each interface once per XML file. [Axial’s private settings protocol](#axial-settings-v1) is listed separately.

| Category | XML files | Supported / total rows |
|---|---:|---:|
| [Core](#core) | 1 | 20 / 23 |
| [Stable](#stable) | 5 | 12 / 21 |
| [Staging](#staging) | 31 | 46 / 76 |
| [Unstable](#unstable) | 22 | 30 / 69 |
| [wlroots](#wlroots) | 10 | 15 / 25 |
| [Misc](#misc) | 4 | 8 / 12 |
| [Experimental](#experimental) | 2 | 0 / 7 |
| [KDE Plasma](#kde-plasma) | 30 | 9 / 56 |
| [DRM and EGLStream](#drm-and-eglstream) | 3 | 0 / 4 |

## Scope and evidence

Covers [Wayland Core](https://wayland.freedesktop.org/docs/html/apa.html) 1.26.0 and all stable, staging and unstable XML files in [wayland-protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) 1.50. Also includes the [wayland-rs](https://github.com/Smithay/wayland-rs) wlr, misc and plasma crates at 0.3.12, experimental 20250721.0.1 and the development system’s XML files in `/usr/share/wayland-eglstream`. Other private extensions, language bindings and Axial control sockets are excluded.

This checklist covers the [standard build](../../packaging/cargo.py). Building with `packaging/cargo.py` enables `wl_compositor` v7 and `wl_fixes` v2. Running `cargo build` directly without the patches gives v6 and v1 respectively.

The XML version is the upper bound in the reference specification. Check `wl_registry.global` or `wayland-info` for the version available to a given client. The standard build advertises the following globals below their reference versions on a regular headless connection.

| Global | Advertised | XML version |
|---|---:|---:|
| `wl_shm` | 2 | 3 |
| `wl_data_device_manager` | 3 | 4 |
| `wl_seat` | 9 | 11 |
| `wp_presentation` | 2 | 3 |
| `zwp_text_input_manager_v3` | 1 | 2 |
| `zxdg_decoration_manager_v1` | 1 | 2 |

See the [Shell](#wlr-foreign-toplevel-management-unstable-v1), [IME](#input-method-unstable-v2), [capture](#ext-image-capture-source-v1) and [Xwayland](#xwayland-shell-v1) sections for connection-specific access. Headless sessions do not expose [physical output management](#wlr-output-management-unstable-v1).

See [initialization and delegation](../../crates/axial-wl/src/wayland.rs), [decoration negotiation](../../crates/axial-wl/src/wayland/decoration.rs), [SHM](../../crates/axial-wl/src/wayland/shm.rs), [IME](../../crates/axial-wl/src/wayland/ime.rs), [capture and outputs](../../crates/axial-wl/src/wayland/screencopy.rs) and [window management](../../crates/axial-wl/src/wayland/toplevel_list.rs). Fractional scaling, FIFO, commit timing and the legacy synchronization protocol are [out of scope](architecture.md#unsupported-and-excluded-features). [DRM syncobj](#linux-drm-syncobj-v1) is available on supported GPUs. Physical [presentation timestamps](frames.md#presentation-feedback) come from page flips.

## Core

### wayland

- [x] `wl_display` Manage the connection, synchronization requests and protocol errors.
- [x] `wl_registry` Discover globals and bind supported versions.
- [x] `wl_callback` Deliver a one-shot synchronization, frame or buffer release notification.
- [x] `wl_compositor` Create surfaces and regions. Existing surfaces and regions remain usable after v7’s `release`.
- [x] `wl_shm_pool` Allocate and grow shared memory and create buffers within it.
- [x] `wl_shm` Create shared memory pools from file descriptors and advertise pixel formats.
- [x] `wl_buffer` Represent a surface image and signal when it can be reused.
- [x] `wl_data_offer` List offered MIME types and read a selected format.
- [x] `wl_data_source` Provide the data for clipboard transfers and drag operations.
- [x] `wl_data_device` Handle the clipboard and drag and drop for a seat.
- [x] `wl_data_device_manager` Create data sources and per-seat data devices.
- [ ] `wl_shell` Create legacy desktop windows. Axial uses xdg-shell.
- [ ] `wl_shell_surface` Control the position, size and title of a legacy window.
- [x] `wl_surface` Commit images, damage and input regions together. Versions 6 and later report the preferred buffer scale and transform at creation. Version 7 adds `get_release` for [per-commit buffer release](buffers.md#per-commit-buffer-release).
- [x] `wl_seat` Group input devices such as keyboards and pointers.
- [x] `wl_pointer` Handle motion, buttons, scrolling and cursor images.
- [x] `wl_keyboard` Report keymaps, focus, modifiers and key events.
- [ ] `wl_touch` Report multi-touch contact, motion and release. Axial does not advertise touch.
- [x] `wl_output` Report output modes, position, orientation and scale.
- [x] `wl_region` Build input and opaque regions by adding and subtracting rectangles.
- [x] `wl_subcompositor` Make a surface a child of another surface.
- [x] `wl_subsurface` Control a child’s position, stacking and synchronization with its parent.
- [x] `wl_fixes` Version 1 releases a registry with `destroy_registry`. In version 2, clients acknowledge [global removal](wayland.md#global-removal) with `ack_global_remove` for each notified registry.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wl_display` | 1 | `sync`, `get_registry` | `error`, `delete_id` |
| `wl_registry` | 1 | `bind` | `global`, `global_remove` |
| `wl_callback` | 1 | — | `done` |
| `wl_compositor` | 7 | `create_surface`, `create_region`, `release` | — |
| `wl_shm_pool` | 3 | `create_buffer`, `destroy`, `resize` | — |
| `wl_shm` | 3 | `create_pool`, `release` | `format` |
| `wl_buffer` | 1 | `destroy` | `release` |
| `wl_data_offer` | 4 | `accept`, `receive`, `destroy`, `finish`, `set_actions` | `offer`, `source_actions`, `action` |
| `wl_data_source` | 4 | `offer`, `destroy`, `set_actions` | `target`, `send`, `cancelled`, `dnd_drop_performed`, `dnd_finished`, `action` |
| `wl_data_device` | 4 | `start_drag`, `set_selection`, `release` | `data_offer`, `enter`, `leave`, `motion`, `drop`, `selection` |
| `wl_data_device_manager` | 4 | `create_data_source`, `get_data_device`, `release` | — |
| `wl_shell` | 1 | `get_shell_surface` | — |
| `wl_shell_surface` | 1 | `pong`, `move`, `resize`, `set_toplevel`, `set_transient`, `set_fullscreen`, `set_popup`, `set_maximized`, `set_title`, `set_class` | `ping`, `configure`, `popup_done` |
| `wl_surface` | 7 | `destroy`, `attach`, `damage`, `frame`, `set_opaque_region`, `set_input_region`, `commit`, `set_buffer_transform`, `set_buffer_scale`, `damage_buffer`, `offset`, `get_release` | `enter`, `leave`, `preferred_buffer_scale`, `preferred_buffer_transform` |
| `wl_seat` | 11 | `get_pointer`, `get_keyboard`, `get_touch`, `release` | `capabilities`, `name` |
| `wl_pointer` | 11 | `set_cursor`, `release` | `enter`, `leave`, `motion`, `button`, `axis`, `frame`, `axis_source`, `axis_stop`, `axis_discrete`, `axis_value120`, `axis_relative_direction`, `warp` |
| `wl_keyboard` | 11 | `release` | `keymap`, `enter`, `leave`, `key`, `modifiers`, `repeat_info` |
| `wl_touch` | 11 | `release` | `down`, `up`, `motion`, `frame`, `cancel`, `shape`, `orientation` |
| `wl_output` | 4 | `release` | `geometry`, `mode`, `done`, `scale`, `name`, `description` |
| `wl_region` | 7 | `destroy`, `add`, `subtract` | — |
| `wl_subcompositor` | 1 | `destroy`, `get_subsurface` | — |
| `wl_subsurface` | 1 | `destroy`, `set_position`, `place_above`, `place_below`, `set_sync`, `set_desync` | — |
| `wl_fixes` | 2 | `destroy`, `destroy_registry`, `ack_global_remove` | — |

</details>

## Stable

### linux-dmabuf-v1

Available when DMA-BUF is enabled and the GPU and shared formats support it.

- [x] `zwp_linux_dmabuf_v1` Import DMA-BUF images as Wayland buffers.
- [x] `zwp_linux_buffer_params_v1` Describe each plane’s file descriptor, offset, stride and modifier.
- [x] `zwp_linux_dmabuf_feedback_v1` Report the preferred GPU and format/modifier pairs on paths supporting feedback.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_linux_dmabuf_v1` | 6 | `destroy`, `create_params`, `get_default_feedback`, `get_surface_feedback` | `format`, `modifier` |
| `zwp_linux_buffer_params_v1` | 6 | `destroy`, `add`, `create`, `create_immed`, `set_sampling_device` | `created`, `failed` |
| `zwp_linux_dmabuf_feedback_v1` | 6 | `destroy` | `done`, `format_table`, `main_device`, `tranche_done`, `tranche_target_device`, `tranche_formats`, `tranche_flags` |

</details>

### presentation-time

- [x] `wp_presentation` (v2) Request actual presentation timing for a surface.
- [x] `wp_presentation_feedback` (v2) Report when an update was presented or whether it was discarded.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_presentation` | 3 | `destroy`, `feedback` | `clock_id` |
| `wp_presentation_feedback` | 3 | — | `sync_output`, `presented`, `discarded` |

</details>

### tablet-v2

- [ ] `zwp_tablet_manager_v2` Access tablet input for a seat.
- [ ] `zwp_tablet_seat_v2` Announce tools, tablets and pads.
- [ ] `zwp_tablet_tool_v2` Report stylus position, pressure, tilt and contact.
- [ ] `zwp_tablet_v2` Identify the tablet by name and product details.
- [ ] `zwp_tablet_pad_ring_v2` Report pad ring input.
- [ ] `zwp_tablet_pad_strip_v2` Report touch strip input.
- [ ] `zwp_tablet_pad_group_v2` Group buttons and controls that share a mode.
- [ ] `zwp_tablet_pad_v2` Manage buttons and controls on a pad.
- [ ] `zwp_tablet_pad_dial_v2` Report changes in pad dial rotation.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_tablet_manager_v2` | 2 | `get_tablet_seat`, `destroy` | — |
| `zwp_tablet_seat_v2` | 2 | `destroy` | `tablet_added`, `tool_added`, `pad_added` |
| `zwp_tablet_tool_v2` | 2 | `set_cursor`, `destroy` | `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame` |
| `zwp_tablet_v2` | 2 | `destroy` | `name`, `id`, `path`, `done`, `removed`, `bustype` |
| `zwp_tablet_pad_ring_v2` | 2 | `set_feedback`, `destroy` | `source`, `angle`, `stop`, `frame` |
| `zwp_tablet_pad_strip_v2` | 2 | `set_feedback`, `destroy` | `source`, `position`, `stop`, `frame` |
| `zwp_tablet_pad_group_v2` | 2 | `destroy` | `buttons`, `ring`, `strip`, `modes`, `done`, `mode_switch`, `dial` |
| `zwp_tablet_pad_v2` | 2 | `set_feedback`, `destroy` | `group`, `path`, `buttons`, `done`, `button`, `enter`, `leave`, `removed` |
| `zwp_tablet_pad_dial_v2` | 2 | `set_feedback`, `destroy` | `delta`, `frame` |

</details>

### viewporter

- [x] `wp_viewporter` Enable cropping and scaling for surfaces.
- [x] `wp_viewport` Set a source rectangle and destination size.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_viewporter` | 1 | `destroy`, `get_viewport` | — |
| `wp_viewport` | 1 | `destroy`, `set_source`, `set_destination` | — |

</details>

### xdg-shell

- [x] `xdg_wm_base` Create windows and popups. A regular headless connection advertises v7.
- [x] `xdg_positioner` Position popups relative to a parent and adjust at screen edges.
- [x] `xdg_surface` Set window geometry and acknowledge configuration changes.
- [x] `xdg_toplevel` Manage titles, sizes, states and move requests for windows.
- [x] `xdg_popup` Show a temporary child window such as a menu.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_wm_base` | 7 | `destroy`, `create_positioner`, `get_xdg_surface`, `pong` | `ping` |
| `xdg_positioner` | 7 | `destroy`, `set_size`, `set_anchor_rect`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset`, `set_reactive`, `set_parent_size`, `set_parent_configure` | — |
| `xdg_surface` | 7 | `destroy`, `get_toplevel`, `get_popup`, `set_window_geometry`, `ack_configure` | `configure` |
| `xdg_toplevel` | 7 | `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `set_max_size`, `set_min_size`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized` | `configure`, `close`, `configure_bounds`, `wm_capabilities` |
| `xdg_popup` | 7 | `destroy`, `grab`, `reposition` | `configure`, `popup_done`, `repositioned` |

</details>

## Staging

### alpha-modifier-v1

The multiplier takes effect on surface commit and applies to normal rendering, thumbnails and client cursors.

- [x] `wp_alpha_modifier_v1` Create a per-surface opacity controller.
- [x] `wp_alpha_modifier_surface_v1` Set the opacity multiplier for one surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_alpha_modifier_v1` | 1 | `destroy`, `get_surface` | — |
| `wp_alpha_modifier_surface_v1` | 1 | `destroy`, `set_multiplier` | — |

</details>

### color-management-v1

- [ ] `wp_color_manager_v1` Discover color management features and create image descriptions.
- [ ] `wp_color_management_output_v1` Report an output’s color characteristics.
- [ ] `wp_color_management_surface_v1` Set color space and color management parameters for a surface.
- [ ] `wp_color_management_surface_feedback_v1` Provide a preferred image description for a surface.
- [ ] `wp_image_description_creator_icc_v1` Create an image description from an ICC profile.
- [ ] `wp_image_description_creator_params_v1` Create an image description from color parameters.
- [ ] `wp_image_description_v1` Describe the color characteristics of an image.
- [ ] `wp_image_description_info_v1` Retrieve details of an image description.
- [ ] `wp_image_description_reference_v1` Reference an existing image description for reuse.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_color_manager_v1` | 3 | `destroy`, `get_output`, `get_surface`, `get_surface_feedback`, `create_icc_creator`, `create_parametric_creator`, `create_windows_scrgb`, `get_image_description`, `create_windows_bt2100` | `supported_intent`, `supported_feature`, `supported_tf_named`, `supported_primaries_named`, `done` |
| `wp_color_management_output_v1` | 3 | `destroy`, `get_image_description` | `image_description_changed` |
| `wp_color_management_surface_v1` | 3 | `destroy`, `set_image_description`, `unset_image_description` | — |
| `wp_color_management_surface_feedback_v1` | 3 | `destroy`, `get_preferred`, `get_preferred_parametric` | `preferred_changed`, `preferred_changed2` |
| `wp_image_description_creator_icc_v1` | 3 | `create`, `set_icc_file` | — |
| `wp_image_description_creator_params_v1` | 3 | `create`, `set_tf_named`, `set_tf_power`, `set_primaries_named`, `set_primaries`, `set_luminances`, `set_mastering_display_primaries`, `set_mastering_luminance`, `set_max_cll`, `set_max_fall` | — |
| `wp_image_description_v1` | 3 | `destroy`, `get_information` | `failed`, `ready`, `ready2` |
| `wp_image_description_info_v1` | 3 | — | `done`, `icc_file`, `primaries`, `primaries_named`, `tf_power`, `tf_named`, `luminances`, `target_primaries`, `target_luminance`, `target_max_cll`, `target_max_fall` |
| `wp_image_description_reference_v1` | 1 | `destroy` | — |

</details>

### color-representation-v1

- [ ] `wp_color_representation_manager_v1` Manage color representations of buffers.
- [ ] `wp_color_representation_surface_v1` Specify the color representation of a surface’s buffers.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_color_representation_manager_v1` | 1 | `destroy`, `get_surface` | `supported_alpha_mode`, `supported_coefficients_and_ranges`, `done` |
| `wp_color_representation_surface_v1` | 1 | `destroy`, `set_alpha_mode`, `set_coefficients_and_range`, `set_chroma_location` | — |

</details>

### commit-timing-v1

- [ ] `wp_commit_timing_manager_v1` Manage presentation timing for surface updates.
- [ ] `wp_commit_timer_v1` Specify the earliest time the next update may take effect.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_commit_timing_manager_v1` | 1 | `destroy`, `get_timer` | — |
| `wp_commit_timer_v1` | 1 | `set_timestamp`, `destroy` | — |

</details>

### content-type-v1

Axial stores the requested type without changing output modes.

- [x] `wp_content_type_manager_v1` Create content type controls for surfaces.
- [x] `wp_content_type_v1` Specify what a surface displays.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_content_type_manager_v1` | 1 | `destroy`, `get_surface_content_type` | — |
| `wp_content_type_v1` | 1 | `destroy`, `set_content_type` | — |

</details>

### cursor-shape-v1

For pointers, map the requested shape to a built-in AOSP cursor [colored for the viewing viewport](wm.md). Tablet support is unavailable.

- [x] `wp_cursor_shape_manager_v1` Create cursor shape controls for pointers.
- [x] `wp_cursor_shape_device_v1` Select the cursor shape displayed for a pointer.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_cursor_shape_manager_v1` | 2 | `destroy`, `get_pointer`, `get_tablet_tool_v2` | — |
| `wp_cursor_shape_device_v1` | 2 | `destroy`, `set_shape` | — |

</details>

### drm-lease-v1

- [ ] `wp_drm_lease_device_v1` List DRM connectors available for leasing and prepare leases.
- [ ] `wp_drm_lease_connector_v1` Represent a leasable DRM connector.
- [ ] `wp_drm_lease_request_v1` Build a lease request for DRM connectors.
- [ ] `wp_drm_lease_v1` Report the state of a DRM lease.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_drm_lease_device_v1` | 1 | `create_lease_request`, `release` | `drm_fd`, `connector`, `done`, `released` |
| `wp_drm_lease_connector_v1` | 1 | `destroy` | `name`, `description`, `connector_id`, `done`, `withdrawn` |
| `wp_drm_lease_request_v1` | 1 | `request_connector`, `submit` | — |
| `wp_drm_lease_v1` | 1 | `destroy` | `lease_fd`, `finished` |

</details>

### ext-background-effect-v1

Available headless and on physical outputs supporting GPU copies of the render target. Blur applies to selected regions of windows, child surfaces and panels. If combining regions exceeds 256 rectangles, Axial skips the effect. KDE blur uses a separate protocol.

- [x] `ext_background_effect_manager_v1` Create background effects.
- [x] `ext_background_effect_surface_v1` Apply effects such as background blur to a surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_background_effect_manager_v1` | 1 | `destroy`, `get_background_effect` | `capabilities` |
| `ext_background_effect_surface_v1` | 1 | `destroy`, `set_blur_region` | — |

</details>

### ext-data-control-v1

Available to the authorized Shell and [clipboard_helpers](guide/settings.md). Handles clipboard and primary selection per seat. DMS 2.2.1 retains old primary selection offers. The [standard build](../../crates/axial-wl/src/wayland.rs) disables primary selection on this protocol only for connections whose executable is named `dms`.

- [x] `ext_data_control_manager_v1` Create data device controls.
- [x] `ext_data_control_device_v1` Manage the data device for a seat.
- [x] `ext_data_control_source_v1` Provide data to transfer.
- [x] `ext_data_control_offer_v1` Offer data for a recipient to read.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_data_control_manager_v1` | 1 | `create_data_source`, `get_data_device`, `destroy` | — |
| `ext_data_control_device_v1` | 1 | `set_selection`, `destroy`, `set_primary_selection` | `data_offer`, `selection`, `finished`, `primary_selection` |
| `ext_data_control_source_v1` | 1 | `offer`, `destroy` | `send`, `cancelled` |
| `ext_data_control_offer_v1` | 1 | `receive`, `destroy` | `offer` |

</details>

### ext-foreign-toplevel-list-v1

Regular applications can also list windows. Window management uses a [separate Shell protocol](#wlr-foreign-toplevel-management-unstable-v1).

- [x] `ext_foreign_toplevel_list_v1` List mapped toplevel windows.
- [x] `ext_foreign_toplevel_handle_v1` Identify one toplevel window.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_foreign_toplevel_list_v1` | 1 | `stop`, `destroy` | `toplevel`, `finished` |
| `ext_foreign_toplevel_handle_v1` | 1 | `destroy` | `closed`, `done`, `title`, `app_id`, `identifier` |

</details>

### ext-idle-notify-v1

- [x] `ext_idle_notifier_v1` Register for idle notifications.
- [x] `ext_idle_notification_v1` Report changes in idle state under the requested conditions.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_idle_notifier_v1` | 2 | `destroy`, `get_idle_notification`, `get_input_idle_notification` | — |
| `ext_idle_notification_v1` | 2 | `destroy` | `idled`, `resumed` |

</details>

### ext-image-capture-source-v1

An authorized portal may select a viewport or toplevel. Connections scoped to a viewport cannot capture individual windows.

- [x] `ext_image_capture_source_v1` Represent an opaque reference to a capture source.
- [x] `ext_output_image_capture_source_manager_v1` Select an output for capture.
- [x] `ext_foreign_toplevel_image_capture_source_manager_v1` Select a foreign toplevel window for capture.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_image_capture_source_v1` | 1 | `destroy` | — |
| `ext_output_image_capture_source_manager_v1` | 1 | `create_source`, `destroy` | — |
| `ext_foreign_toplevel_image_capture_source_manager_v1` | 1 | `create_source`, `destroy` | — |

</details>

### ext-image-copy-capture-v1

Available to the authorized portal and to [viewport capture connections](#ext-image-capture-source-v1). For regular frames, Axial accepts XRGB8888 SHM buffers. When the GPU supports capture modifiers, it also accepts XRGB8888 DMA-BUFs matching the source dimensions and an advertised modifier. Set `paint_cursors` to include cursors in the frames.

- [x] `ext_image_copy_capture_manager_v1` Start an image copy capture.
- [x] `ext_image_copy_capture_session_v1` Manage a capture session.
- [x] `ext_image_copy_capture_frame_v1` Acquire a frame and report its status.
- [x] `ext_image_copy_capture_cursor_session_v1` [Capture the cursor separately](wayland.md#separate-cursor-capture) for a selected `wl_pointer`. Receive position events and a cursor image with transparency in ARGB8888 SHM. Motion alone sends no new image.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_image_copy_capture_manager_v1` | 1 | `create_session`, `create_pointer_cursor_session`, `destroy` | — |
| `ext_image_copy_capture_session_v1` | 1 | `create_frame`, `destroy` | `buffer_size`, `shm_format`, `dmabuf_device`, `dmabuf_format`, `done`, `stopped` |
| `ext_image_copy_capture_frame_v1` | 1 | `destroy`, `attach_buffer`, `damage_buffer`, `capture` | `transform`, `damage`, `presentation_time`, `ready`, `failed` |
| `ext_image_copy_capture_cursor_session_v1` | 1 | `destroy`, `get_capture_session` | `enter`, `leave`, `position`, `hotspot` |

</details>

### ext-session-lock-v1

Regular application connections can request a lock. Capture connections and private connections bound to a specific seat cannot. See [screen lock behavior](wayland.md#screen-lock).

- [x] `ext_session_lock_manager_v1` Create a session lock.
- [x] `ext_session_lock_v1` Manage the lock and create lock surfaces.
- [x] `ext_session_lock_surface_v1` Represent a surface shown while locked.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_session_lock_manager_v1` | 1 | `destroy`, `lock` | — |
| `ext_session_lock_v1` | 1 | `destroy`, `get_lock_surface`, `unlock_and_destroy` | `locked`, `finished` |
| `ext_session_lock_surface_v1` | 1 | `destroy`, `ack_configure` | `configure` |

</details>

### ext-transient-seat-v1

- [ ] `ext_transient_seat_manager_v1` Create a temporary seat.
- [ ] `ext_transient_seat_v1` Represent a temporary seat and its input devices.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_transient_seat_manager_v1` | 1 | `create`, `destroy` | — |
| `ext_transient_seat_v1` | 1 | `destroy` | `ready`, `denied` |

</details>

### ext-workspace-v1

One active, read-only workspace represents the shared World. All desktop outputs belong to its group. Creation, removal and switching are unavailable.

- [x] `ext_workspace_manager_v1` List the World and its output group.
- [x] `ext_workspace_group_handle_v1` Represent a group of workspaces assigned to outputs.
- [x] `ext_workspace_handle_v1` Report the identifier, name and active state of the shared World.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `ext_workspace_manager_v1` | 1 | `commit`, `stop` | `workspace_group`, `workspace`, `done`, `finished` |
| `ext_workspace_group_handle_v1` | 1 | `create_workspace`, `destroy` | `capabilities`, `output_enter`, `output_leave`, `workspace_enter`, `workspace_leave`, `removed` |
| `ext_workspace_handle_v1` | 1 | `destroy`, `activate`, `deactivate`, `assign`, `remove` | `id`, `name`, `coordinates`, `state`, `capabilities`, `removed` |

</details>

### fifo-v1

- [ ] `wp_fifo_manager_v1` Provides FIFO constraints for surface updates.
- [ ] `wp_fifo_v1` Constrains surface buffer presentation to FIFO order.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_fifo_manager_v1` | 1 | `destroy`, `get_fifo` | — |
| `wp_fifo_v1` | 1 | `set_barrier`, `wait_barrier`, `destroy` | — |

</details>

### fractional-scale-v1

- [ ] `wp_fractional_scale_manager_v1` Provides fractional scaling functionality.
- [ ] `wp_fractional_scale_v1` Reports the fractional scale factor to apply to a surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_fractional_scale_manager_v1` | 1 | `destroy`, `get_fractional_scale` | — |
| `wp_fractional_scale_v1` | 1 | `destroy` | `preferred_scale` |

</details>

### linux-drm-syncobj-v1

See [Explicit Sync](buffers.md#explicit-sync) for advertisement and buffer lifetime rules.

- [x] `wp_linux_drm_syncobj_manager_v1` Provides DRM syncobj functionality for explicit synchronization.
- [x] `wp_linux_drm_syncobj_timeline_v1` Represents a synchronization object timeline.
- [x] `wp_linux_drm_syncobj_surface_v1` Sets buffer synchronization points for a surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_linux_drm_syncobj_manager_v1` | 1 | `destroy`, `get_surface`, `import_timeline` | — |
| `wp_linux_drm_syncobj_timeline_v1` | 1 | `destroy` | — |
| `wp_linux_drm_syncobj_surface_v1` | 1 | `destroy`, `set_acquire_point`, `set_release_point` | — |

</details>

### pointer-warp-v1

Requires the current enter serial for the focused surface and pointer. Rejects requests outside the input area, viewport or confinement region, and requests on a locked pointer or locked Seat.

- [x] `wp_pointer_warp_v1` Moves the pointer to the specified coordinates on a surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_pointer_warp_v1` | 1 | `destroy`, `warp_pointer` | — |

</details>

### security-context-v1

- [ ] `wp_security_context_manager_v1` Provides functionality for creating client security contexts.
- [ ] `wp_security_context_v1` Represents a security context containing client permissions and connection information.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_security_context_manager_v1` | 1 | `destroy`, `create_listener` | — |
| `wp_security_context_v1` | 1 | `destroy`, `set_sandbox_engine`, `set_app_id`, `set_instance_id`, `commit` | — |

</details>

### single-pixel-buffer-v1

Convert 1×1 premultiplied RGBA to BGRA8. Use `wp_viewport` to enlarge it.

- [x] `wp_single_pixel_buffer_manager_v1` Creates a solid-color, single-pixel buffer.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_single_pixel_buffer_manager_v1` | 1 | `destroy`, `create_u32_rgba_buffer` | — |

</details>

### tearing-control-v1

- [ ] `wp_tearing_control_manager_v1` Provides surface tearing control functionality.
- [ ] `wp_tearing_control_v1` Specifies the surface tearing policy.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wp_tearing_control_manager_v1` | 1 | `destroy`, `get_tearing_control` | — |
| `wp_tearing_control_v1` | 1 | `set_presentation_hint`, `destroy` | — |

</details>

### xdg-activation-v1

Request a serial associated with focused input. The token can be used only once within 5 seconds. If the target already has keyboard focus on the initiating Seat, consume the token without moving the Viewport. Explicit taskbar activation and WMC `move` move the Viewport only as far as needed to reveal the target.

- [x] `xdg_activation_v1` Manages surface activation requests.
- [x] `xdg_activation_token_v1` Represents a token used to activate a surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_activation_v1` | 1 | `destroy`, `get_activation_token`, `activate` | — |
| `xdg_activation_token_v1` | 1 | `set_serial`, `set_app_id`, `set_surface`, `commit`, `destroy` | `done` |

</details>

### xdg-dialog-v1

When raising a parent, prefer focusing its modal child. The application is responsible for restricting operations on the parent.

- [x] `xdg_wm_dialog_v1` Provides functionality for creating dialogs associated with a toplevel window.
- [x] `xdg_dialog_v1` Sets the role of a dialog associated with a parent window.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_wm_dialog_v1` | 1 | `destroy`, `get_xdg_dialog` | — |
| `xdg_dialog_v1` | 1 | `destroy`, `set_modal`, `unset_modal` | — |

</details>

### xdg-session-management-v1

- [ ] `xdg_session_manager_v1` Provides application session management functionality.
- [ ] `xdg_session_v1` Represents application session information.
- [ ] `xdg_toplevel_session_v1` Represents an application session associated with a toplevel window.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_session_manager_v1` | 1 | `destroy`, `get_session` | — |
| `xdg_session_v1` | 1 | `destroy`, `remove`, `add_toplevel`, `restore_toplevel`, `remove_toplevel` | `created`, `restored`, `replaced` |
| `xdg_toplevel_session_v1` | 1 | `destroy`, `rename` | `restored` |

</details>

### xdg-system-bell-v1

Exposed when `/usr/bin/canberra-gtk-play` is installed at startup. Playback is limited to one process at a time with at least 250 ms between requests.

- [x] `xdg_system_bell_v1` Requests playback of the system bell sound.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_system_bell_v1` | 1 | `destroy`, `ring` | — |

</details>

### xdg-toplevel-drag-v1

- [x] `xdg_toplevel_drag_manager_v1` Reserve an unused `wl_data_source` for a window move before starting a drag.
- [x] `xdg_toplevel_drag_v1` Move an existing window or a newly detached tab with the pointer.

The initiating Seat skips the moving window when looking for a drop target. See [detaching and reattaching tabs](wayland.md#detaching-and-reattaching-tabs).

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_toplevel_drag_manager_v1` | 1 | `destroy`, `get_xdg_toplevel_drag` | — |
| `xdg_toplevel_drag_v1` | 1 | `destroy`, `attach` | — |

</details>

### xdg-toplevel-icon-v1

Axial applies icon assignments and resets on surface commit. Destroying an assigned icon preserves its name and square SHM buffer references. Destroying a buffer raises `no_buffer` only if a live icon still uses it. The shell decides which icon its taskbar displays.

- [x] `xdg_toplevel_icon_manager_v1` Provides icon management for toplevel windows.
- [x] `xdg_toplevel_icon_v1` Represents an icon set on a toplevel window.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_toplevel_icon_manager_v1` | 1 | `destroy`, `create_icon`, `set_icon` | `icon_size`, `done` |
| `xdg_toplevel_icon_v1` | 1 | `destroy`, `set_name`, `add_buffer` | — |

</details>

### xdg-toplevel-tag-v1

Stores tags and a description. Placement rules based on tags are not implemented.

- [x] `xdg_toplevel_tag_manager_v1` Provides tag-setting functionality for toplevel windows.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_toplevel_tag_manager_v1` | 1 | `destroy`, `set_toplevel_tag`, `set_toplevel_description` | — |

</details>

### xwayland-shell-v1

With `xwayland: true`, Axial advertises v1 only to the Xwayland instance it starts. Regular applications cannot see it in the registry. The [XWM](../../crates/axial-wl/src/wayland/xwm.rs) receives the resulting window and surface associations.

- [x] `xwayland_shell_v1` Create an Xwayland surface with `get_xwayland_surface`.
- [x] `xwayland_surface_v1` Associate an X11 window with its `wl_surface` using the serial supplied by `set_serial`.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xwayland_shell_v1` | 1 | `destroy`, `get_xwayland_surface` | — |
| `xwayland_surface_v1` | 1 | `set_serial`, `destroy` | — |

</details>

## Unstable

### fullscreen-shell-unstable-v1

- [ ] `zwp_fullscreen_shell_v1` Displays a single fullscreen surface per output.
- [ ] `zwp_fullscreen_shell_mode_feedback_v1` Reports the result of setting an output mode for fullscreen display.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_fullscreen_shell_v1` | 1 | `release`, `present_surface`, `present_surface_for_mode` | `capability` |
| `zwp_fullscreen_shell_mode_feedback_v1` | 1 | — | `mode_successful`, `mode_failed`, `present_cancelled` |

</details>

### idle-inhibit-unstable-v1

Only visible Surfaces inhibit. Determine occlusion using XRGB and opaque regions reported by the client.

- [x] `zwp_idle_inhibit_manager_v1` Creates objects that inhibit display idle behavior.
- [x] `zwp_idle_inhibitor_v1` Inhibits display power-off or locking while the associated surface is visible.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_idle_inhibit_manager_v1` | 1 | `destroy`, `create_inhibitor` | — |
| `zwp_idle_inhibitor_v1` | 1 | `destroy` | — |

</details>

### input-method-unstable-v1

- [ ] `zwp_input_method_context_v1` Mediates state and text between an input method and its text-input target.
- [ ] `zwp_input_method_v1` Provides an input method that composes text from keyboard input.
- [ ] `zwp_input_panel_v1` Registers a surface for an input-method panel.
- [ ] `zwp_input_panel_surface_v1` Represents a surface displayed as an input panel.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_input_method_context_v1` | 1 | `destroy`, `commit_string`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `delete_surrounding_text`, `cursor_position`, `modifiers_map`, `keysym`, `grab_keyboard`, `key`, `modifiers`, `language`, `text_direction` | `surrounding_text`, `reset`, `content_type`, `invoke_action`, `commit_state`, `preferred_language` |
| `zwp_input_method_v1` | 1 | — | `activate`, `deactivate` |
| `zwp_input_panel_v1` | 1 | `get_input_panel_surface` | — |
| `zwp_input_panel_surface_v1` | 1 | `set_toplevel`, `set_overlay_panel` | — |

</details>

### input-timestamps-unstable-v1

- [ ] `zwp_input_timestamps_manager_v1` Creates objects for obtaining high-precision input-event timestamps.
- [ ] `zwp_input_timestamps_v1` Reports high-precision timestamps for specified input events.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_input_timestamps_manager_v1` | 1 | `destroy`, `get_keyboard_timestamps`, `get_pointer_timestamps`, `get_touch_timestamps` | — |
| `zwp_input_timestamps_v1` | 1 | `destroy` | `timestamp` |

</details>

### keyboard-shortcuts-inhibit-unstable-v1

Inhibition applies to the focused surface on each seat and covers global app shortcuts. [Operations retained by the compositor](wayland.md#input) remain available. Apps register shortcuts and receive activation events through the [GlobalShortcuts D-Bus portal](guide/settings.md#global-shortcuts-for-applications).

- [x] `zwp_keyboard_shortcuts_inhibit_manager_v1` Provides functionality to inhibit compositor keyboard shortcuts.
- [x] `zwp_keyboard_shortcuts_inhibitor_v1` Controls shortcut inhibition while a surface has focus.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_keyboard_shortcuts_inhibit_manager_v1` | 1 | `destroy`, `inhibit_shortcuts` | — |
| `zwp_keyboard_shortcuts_inhibitor_v1` | 1 | `destroy` | `active`, `inactive` |

</details>

### linux-dmabuf-unstable-v1

Uses the same identifiers as Stable. This is not a separate implementation.

- [x] `zwp_linux_dmabuf_v1` Imports DMA-BUF as a Wayland image buffer.
- [x] `zwp_linux_buffer_params_v1` Specifies plane FDs, offsets, strides, and modifiers.
- [x] `zwp_linux_dmabuf_feedback_v1` Reports recommended GPUs and pixel-format/Modifier pairs. Feedback-capable path only.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_linux_dmabuf_v1` | 5 | `destroy`, `create_params`, `get_default_feedback`, `get_surface_feedback` | `format`, `modifier` |
| `zwp_linux_buffer_params_v1` | 5 | `destroy`, `add`, `create`, `create_immed` | `created`, `failed` |
| `zwp_linux_dmabuf_feedback_v1` | 5 | `destroy` | `done`, `format_table`, `main_device`, `tranche_done`, `tranche_target_device`, `tranche_formats`, `tranche_flags` |

</details>

### linux-explicit-synchronization-unstable-v1

- [ ] `zwp_linux_explicit_synchronization_v1` Creates explicit buffer synchronization functionality per surface.
- [ ] `zwp_linux_surface_synchronization_v1` Explicitly synchronizes buffer submission and release for a surface.
- [ ] `zwp_linux_buffer_release_v1` Reports per-commit buffer release and fences.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_linux_explicit_synchronization_v1` | 2 | `destroy`, `get_synchronization` | — |
| `zwp_linux_surface_synchronization_v1` | 2 | `destroy`, `set_acquire_fence`, `get_release` | — |
| `zwp_linux_buffer_release_v1` | 1 | — | `fenced_release`, `immediate_release` |

</details>

### pointer-constraints-unstable-v1

Apply rectangular constraints when the Surface has pointer focus and its root has keyboard focus. A Seat handoff preserves an inactive one-shot constraint. Do not activate for complex regions. Ignore the position hint on unlock.

- [x] `zwp_pointer_constraints_v1` Provides functionality to lock the pointer or confine it to a region.
- [x] `zwp_locked_pointer_v1` Locks the pointer and reports changes in the locked state.
- [x] `zwp_confined_pointer_v1` Restricts pointer movement to a specified region.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_pointer_constraints_v1` | 1 | `destroy`, `lock_pointer`, `confine_pointer` | — |
| `zwp_locked_pointer_v1` | 1 | `destroy`, `set_cursor_position_hint`, `set_region` | `locked`, `unlocked` |
| `zwp_confined_pointer_v1` | 1 | `destroy`, `set_region` | `confined`, `unconfined` |

</details>

### pointer-gestures-unstable-v1

Version 3 forwards one physical touchpad gesture per pointer to its focus target. Focus changes and device removal cancel the active gesture.

- [x] `zwp_pointer_gestures_v1` Provides touchpad gesture notifications.
- [x] `zwp_pointer_gesture_swipe_v1` Reports the start, updates, and end of a swipe gesture.
- [x] `zwp_pointer_gesture_pinch_v1` Reports pinch-gesture scaling and rotation.
- [x] `zwp_pointer_gesture_hold_v1` Reports touchpad hold gestures.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_pointer_gestures_v1` | 3 | `get_swipe_gesture`, `get_pinch_gesture`, `release`, `get_hold_gesture` | — |
| `zwp_pointer_gesture_swipe_v1` | 3 | `destroy` | `begin`, `update`, `end` |
| `zwp_pointer_gesture_pinch_v1` | 3 | `destroy` | `begin`, `update`, `end` |
| `zwp_pointer_gesture_hold_v1` | 3 | `destroy` | `begin`, `end` |

</details>

### primary-selection-unstable-v1

Notify the keyboard focus of the primary selection per Seat. It is independent of the regular clipboard.

- [x] `zwp_primary_selection_device_manager_v1` Creates primary-selection clipboard transfer functionality.
- [x] `zwp_primary_selection_device_v1` Manages providing and receiving primary-selection data per Seat.
- [x] `zwp_primary_selection_offer_v1` Represents data types and transfer methods available from a primary selection.
- [x] `zwp_primary_selection_source_v1` Defines data types and transfer behavior offered as a primary selection.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_primary_selection_device_manager_v1` | 1 | `create_source`, `get_device`, `destroy` | — |
| `zwp_primary_selection_device_v1` | 1 | `set_selection`, `destroy` | `data_offer`, `selection` |
| `zwp_primary_selection_offer_v1` | 1 | `receive`, `destroy` | `offer` |
| `zwp_primary_selection_source_v1` | 1 | `offer`, `destroy` | `send`, `cancelled` |

</details>

### relative-pointer-unstable-v1

A physical mouse sends motion deltas both before and after acceleration. Remote input uses coordinate differences for both. Relative motion continues while locked. Movement consumed by the WM is not forwarded to the application.

- [x] `zwp_relative_pointer_manager_v1` Creates relative-pointer input objects.
- [x] `zwp_relative_pointer_v1` Reports relative pointer motion.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_relative_pointer_manager_v1` | 1 | `destroy`, `get_relative_pointer` | — |
| `zwp_relative_pointer_v1` | 1 | `destroy` | `relative_motion` |

</details>

### tablet-unstable-v1

- [ ] `zwp_tablet_manager_v1` Creates Seat objects for graphics tablets.
- [ ] `zwp_tablet_seat_v1` Manages tablets and tools belonging to a Seat.
- [ ] `zwp_tablet_tool_v1` Represents an input tool such as a tablet stylus.
- [ ] `zwp_tablet_v1` Represents a graphics tablet device.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_tablet_manager_v1` | 1 | `get_tablet_seat`, `destroy` | — |
| `zwp_tablet_seat_v1` | 1 | `destroy` | `tablet_added`, `tool_added` |
| `zwp_tablet_tool_v1` | 1 | `set_cursor`, `destroy` | `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame` |
| `zwp_tablet_v1` | 1 | `destroy` | `name`, `id`, `path`, `done`, `removed` |

</details>

### tablet-unstable-v2

Shares identifiers with Stable tablet-v2.

- [ ] `zwp_tablet_manager_v2` Obtains tablet input per Seat.
- [ ] `zwp_tablet_seat_v2` Reports the addition of tools, tablets, and pads.
- [ ] `zwp_tablet_tool_v2` Reports stylus position, pressure, tilt, and contact.
- [ ] `zwp_tablet_v2` Reports the tablet name and product information.
- [ ] `zwp_tablet_pad_ring_v2` Reports pad ring interaction.
- [ ] `zwp_tablet_pad_strip_v2` Reports interaction with a pad strip sensor.
- [ ] `zwp_tablet_pad_group_v2` Groups buttons and controls that share a mode.
- [ ] `zwp_tablet_pad_v2` Manages buttons and controls on a pad.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_tablet_manager_v2` | 1 | `get_tablet_seat`, `destroy` | — |
| `zwp_tablet_seat_v2` | 1 | `destroy` | `tablet_added`, `tool_added`, `pad_added` |
| `zwp_tablet_tool_v2` | 1 | `set_cursor`, `destroy` | `type`, `hardware_serial`, `hardware_id_wacom`, `capability`, `done`, `removed`, `proximity_in`, `proximity_out`, `down`, `up`, `motion`, `pressure`, `distance`, `tilt`, `rotation`, `slider`, `wheel`, `button`, `frame` |
| `zwp_tablet_v2` | 1 | `destroy` | `name`, `id`, `path`, `done`, `removed` |
| `zwp_tablet_pad_ring_v2` | 1 | `set_feedback`, `destroy` | `source`, `angle`, `stop`, `frame` |
| `zwp_tablet_pad_strip_v2` | 1 | `set_feedback`, `destroy` | `source`, `position`, `stop`, `frame` |
| `zwp_tablet_pad_group_v2` | 1 | `destroy` | `buttons`, `ring`, `strip`, `modes`, `done`, `mode_switch` |
| `zwp_tablet_pad_v2` | 1 | `set_feedback`, `destroy` | `group`, `path`, `buttons`, `done`, `button`, `enter`, `leave`, `removed` |

</details>

### text-input-unstable-v1

- [ ] `zwp_text_input_v1` Communicates application text-input state to the input method.
- [ ] `zwp_text_input_manager_v1` Creates text-input objects.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_text_input_v1` | 1 | `activate`, `deactivate`, `show_input_panel`, `hide_input_panel`, `reset`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `commit_state`, `invoke_action` | `enter`, `leave`, `modifiers_map`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `keysym`, `language`, `text_direction` |
| `zwp_text_input_manager_v1` | 1 | `create_text_input` | — |

</details>

### text-input-unstable-v3

Available to applications even without an IME connection. Committing text requires an enabled field on the source Seat.

- [x] `zwp_text_input_v3` Communicates application text-input state to the input method.
- [x] `zwp_text_input_manager_v3` Creates text-input objects.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_text_input_v3` | 2 | `destroy`, `enable`, `disable`, `set_surrounding_text`, `set_text_change_cause`, `set_content_type`, `set_cursor_rectangle`, `commit`, `set_available_actions`, `show_input_panel`, `hide_input_panel` | `enter`, `leave`, `preedit_string`, `commit_string`, `delete_surrounding_text`, `done`, `action`, `language`, `preedit_hint` |
| `zwp_text_input_manager_v3` | 2 | `destroy`, `get_text_input` | — |

</details>

### xdg-decoration-unstable-v1

- [x] `zxdg_decoration_manager_v1` Creates an object for managing the window decoration mode.
- [x] `zxdg_toplevel_decoration_v1` Reports ServerSide (no decoration) or ClientSide according to `decorations`.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zxdg_decoration_manager_v1` | 2 | `destroy`, `get_toplevel_decoration` | — |
| `zxdg_toplevel_decoration_v1` | 2 | `destroy`, `set_mode`, `unset_mode` | `configure` |

</details>

### xdg-foreign-unstable-v1

- [ ] `zxdg_exporter_v1` Creates a handle that exports a surface to other clients.
- [ ] `zxdg_importer_v1` Creates a handle that imports an exported surface.
- [ ] `zxdg_exported_v1` Represents a handle referring to the exported surface.
- [ ] `zxdg_imported_v1` Sets a parent-child relationship with the imported surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zxdg_exporter_v1` | 1 | `destroy`, `export` | — |
| `zxdg_importer_v1` | 1 | `destroy`, `import` | — |
| `zxdg_exported_v1` | 1 | `destroy` | `handle` |
| `zxdg_imported_v1` | 1 | `destroy`, `set_parent_of` | `destroyed` |

</details>

### xdg-foreign-unstable-v2

Multiple children can be associated with an exported parent. Unexporting removes the association.

- [x] `zxdg_exporter_v2` Creates a handle that exports a surface to other clients.
- [x] `zxdg_importer_v2` Creates a handle that imports an exported surface.
- [x] `zxdg_exported_v2` Represents a handle referring to the exported surface.
- [x] `zxdg_imported_v2` Sets a parent-child relationship with the imported surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zxdg_exporter_v2` | 1 | `destroy`, `export_toplevel` | — |
| `zxdg_importer_v2` | 1 | `destroy`, `import_toplevel` | — |
| `zxdg_exported_v2` | 1 | `destroy` | `handle` |
| `zxdg_imported_v2` | 1 | `destroy`, `set_parent_of` | `destroyed` |

</details>

### xdg-output-unstable-v1

Publishes v3 for desktop outputs.

- [x] `zxdg_output_manager_v1` Creates an object for handling an output’s logical layout information.
- [x] `zxdg_output_v1` Represents an output’s logical position and dimensions in compositor space.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zxdg_output_manager_v1` | 3 | `destroy`, `get_xdg_output` | — |
| `zxdg_output_v1` | 3 | `destroy` | `logical_position`, `logical_size`, `done`, `name`, `description` |

</details>

### xdg-shell-unstable-v5

The legacy v5 is unsupported. It has a separate contract from the Stable protocol with the same name.

- [ ] `xdg_shell` Creates desktop windows and popups.
- [ ] `xdg_surface` Gives a surface desktop window functionality.
- [ ] `xdg_popup` Represents a temporary popup, such as a menu.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xdg_shell` | 1 | `destroy`, `use_unstable_version`, `get_xdg_surface`, `get_xdg_popup`, `pong` | `ping` |
| `xdg_surface` | 1 | `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `ack_configure`, `set_window_geometry`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized` | `configure`, `close` |
| `xdg_popup` | 1 | `destroy` | `popup_done` |

</details>

### xdg-shell-unstable-v6

- [ ] `zxdg_shell_v6` Creates desktop windows and popups.
- [ ] `zxdg_positioner_v6` Sets placement rules for a child surface relative to its parent surface.
- [ ] `zxdg_surface_v6` Provides the basic functionality for desktop UI surfaces.
- [ ] `zxdg_toplevel_v6` Represents a toplevel window that can be maximized or made fullscreen.
- [ ] `zxdg_popup_v6` Represents a temporary popup for menus or tooltips.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zxdg_shell_v6` | 1 | `destroy`, `create_positioner`, `get_xdg_surface`, `pong` | `ping` |
| `zxdg_positioner_v6` | 1 | `destroy`, `set_size`, `set_anchor_rect`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset` | — |
| `zxdg_surface_v6` | 1 | `destroy`, `get_toplevel`, `get_popup`, `set_window_geometry`, `ack_configure` | `configure` |
| `zxdg_toplevel_v6` | 1 | `destroy`, `set_parent`, `set_title`, `set_app_id`, `show_window_menu`, `move`, `resize`, `set_max_size`, `set_min_size`, `set_maximized`, `unset_maximized`, `set_fullscreen`, `unset_fullscreen`, `set_minimized` | `configure`, `close` |
| `zxdg_popup_v6` | 1 | `destroy`, `grab` | `configure`, `popup_done` |

</details>

### xwayland-keyboard-grab-unstable-v1

- [ ] `zwp_xwayland_keyboard_grab_manager_v1` Creates keyboard-grab functionality for Xwayland.
- [ ] `zwp_xwayland_keyboard_grab_v1` Represents a keyboard grab by an Xwayland client.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_xwayland_keyboard_grab_manager_v1` | 1 | `destroy`, `grab_keyboard` | — |
| `zwp_xwayland_keyboard_grab_v1` | 1 | `destroy` | — |

</details>

## wlroots

### wlr-data-control-unstable-v1

Available to the authorized Shell and [clipboard_helpers](guide/settings.md). Handles clipboard and primary selection per Seat.

- [x] `zwlr_data_control_manager_v1` Manages creation of data transfer devices.
- [x] `zwlr_data_control_device_v1` Handles a seat’s clipboard and selection data.
- [x] `zwlr_data_control_source_v1` Provides data to transfer to other clients.
- [x] `zwlr_data_control_offer_v1` Offers data available for receiving.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_data_control_manager_v1` | 2 | `create_data_source`, `get_data_device`, `destroy` | — |
| `zwlr_data_control_device_v1` | 2 | `set_selection`, `destroy`, `set_primary_selection` | `data_offer`, `selection`, `finished`, `primary_selection` |
| `zwlr_data_control_source_v1` | 1 | `offer`, `destroy` | `send`, `cancelled` |
| `zwlr_data_control_offer_v1` | 1 | `receive`, `destroy` | `offer` |

</details>

### wlr-export-dmabuf-unstable-v1

- [ ] `zwlr_export_dmabuf_manager_v1` Starts exporting screen contents as DMA-BUFs.
- [ ] `zwlr_export_dmabuf_frame_v1` Reports DMA-BUF information for a captured screen frame.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_export_dmabuf_manager_v1` | 1 | `capture_output`, `destroy` | — |
| `zwlr_export_dmabuf_frame_v1` | 1 | `destroy` | `frame`, `object`, `ready`, `cancel` |

</details>

### wlr-foreign-toplevel-management-unstable-v1

Exposes v1 only to [authorized Shell connections](wayland.md#session-and-shell). Activation uses the [initiating seat](wayland.md#window-operations-from-the-shell). The v2 fullscreen request and v3 parent-child notifications are unsupported.

- [x] `zwlr_foreign_toplevel_manager_v1` Lists and manages open toplevel windows.
- [x] `zwlr_foreign_toplevel_handle_v1` Handles the state and operations of an individual toplevel window.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_foreign_toplevel_manager_v1` | 3 | `stop` | `toplevel`, `finished` |
| `zwlr_foreign_toplevel_handle_v1` | 3 | `set_maximized`, `unset_maximized`, `set_minimized`, `unset_minimized`, `activate`, `close`, `set_rectangle`, `destroy`, `set_fullscreen`, `unset_fullscreen` | `title`, `app_id`, `output_enter`, `output_leave`, `state`, `done`, `closed`, `parent` |

</details>

### wlr-gamma-control-unstable-v1

- [ ] `zwlr_gamma_control_manager_v1` Manages gamma control for each output.
- [ ] `zwlr_gamma_control_v1` Sets an output gamma correction table.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_gamma_control_manager_v1` | 1 | `get_gamma_control`, `destroy` | — |
| `zwlr_gamma_control_v1` | 1 | `set_gamma`, `destroy` | `gamma_size`, `failed` |

</details>

### wlr-input-inhibitor-unstable-v1

- [ ] `zwlr_input_inhibit_manager_v1` Manages controls that inhibit input to other clients.
- [ ] `zwlr_input_inhibitor_v1` Inhibits input events to other clients.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_input_inhibit_manager_v1` | 1 | `get_inhibitor` | — |
| `zwlr_input_inhibitor_v1` | 1 | `destroy` | — |

</details>

### wlr-layer-shell-unstable-v1

A regular headless connection advertises v5. Verified with Noctalia’s panel and launcher. A headless Dux Modular Shell 2.1.2 session also created its bar, stayed connected after layer teardown and accepted launcher requests.

- [x] `zwlr_layer_shell_v1` Creates a surface to display as a desktop layer.
- [x] `zwlr_layer_surface_v1` Sets the layer surface position, size, and related properties.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_layer_shell_v1` | 5 | `get_layer_surface`, `destroy` | — |
| `zwlr_layer_surface_v1` | 5 | `set_size`, `set_anchor`, `set_exclusive_zone`, `set_margin`, `set_keyboard_interactivity`, `get_popup`, `ack_configure`, `destroy`, `set_layer`, `set_exclusive_edge` | `configure`, `closed` |

</details>

### wlr-output-management-unstable-v1

Supports [physical output layout](outputs.md#physical-display-arrangement) through v3. Accepts position changes and quarter turns. Virtual outputs are excluded.

- [x] `zwlr_output_manager_v1` Manages reading and changing the output device configuration.
- [x] `zwlr_output_head_v1` Represents an output device’s identity and state.
- [x] `zwlr_output_mode_v1` Represents an output’s resolution and refresh rate.
- [x] `zwlr_output_configuration_v1` Represents a proposed output configuration change.
- [x] `zwlr_output_configuration_head_v1` Specifies the configuration to apply to an individual output.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_output_manager_v1` | 4 | `create_configuration`, `stop` | `head`, `done`, `finished` |
| `zwlr_output_head_v1` | 4 | `release` | `name`, `description`, `physical_size`, `mode`, `enabled`, `current_mode`, `position`, `transform`, `scale`, `finished`, `make`, `model`, `serial_number`, `adaptive_sync` |
| `zwlr_output_mode_v1` | 3 | `release` | `size`, `refresh`, `preferred`, `finished` |
| `zwlr_output_configuration_v1` | 4 | `enable_head`, `disable_head`, `apply`, `test`, `destroy` | `succeeded`, `failed`, `cancelled` |
| `zwlr_output_configuration_head_v1` | 4 | `set_mode`, `set_custom_mode`, `set_position`, `set_transform`, `set_scale`, `set_adaptive_sync` | — |

</details>

### wlr-output-power-management-unstable-v1

- [ ] `zwlr_output_power_manager_v1` Provides power management for each output.
- [ ] `zwlr_output_power_v1` Changes an output’s power mode.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_output_power_manager_v1` | 1 | `get_output_power`, `destroy` | — |
| `zwlr_output_power_v1` | 1 | `set_mode`, `destroy` | `mode`, `failed` |

</details>

### wlr-screencopy-unstable-v1

Version 1 for single-viewport capture connections and, with `--screencopy`, `/usr/bin/grim` (physical outputs only). The portal uses ext-image-copy-capture. Copy a viewport or a clipped region to XRGB8888 SHM with optional cursors. Locking a physical output or disconnecting it invalidates earlier capture requests.

- [x] `zwlr_screencopy_manager_v1` Starts capturing frames from an output.
- [x] `zwlr_screencopy_frame_v1` Reports the contents and status of a captured screen frame.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_screencopy_manager_v1` | 3 | `capture_output`, `capture_output_region`, `destroy` | — |
| `zwlr_screencopy_frame_v1` | 3 | `copy`, `destroy`, `copy_with_damage` | `buffer`, `flags`, `ready`, `failed`, `damage`, `linux_dmabuf`, `buffer_done` |

</details>

### wlr-virtual-pointer-unstable-v1

- [ ] `zwlr_virtual_pointer_v1` Sends pointer input to the specified seat or output.
- [ ] `zwlr_virtual_pointer_manager_v1` Manages creation of virtual pointers.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwlr_virtual_pointer_v1` | 2 | `motion`, `motion_absolute`, `button`, `axis`, `frame`, `axis_source`, `axis_stop`, `axis_discrete`, `destroy` | — |
| `zwlr_virtual_pointer_manager_v1` | 2 | `create_virtual_pointer`, `destroy`, `create_virtual_pointer_with_output` | — |

</details>

## Misc

### gtk-primary-selection

- [ ] `gtk_primary_selection_device_manager` Creates primary selection clipboard transfer functionality.
- [ ] `gtk_primary_selection_device` Manages providing and receiving primary selection data for each seat.
- [ ] `gtk_primary_selection_offer` Represents the data formats and transfer methods available from the primary selection.
- [ ] `gtk_primary_selection_source` Defines the data formats and transfer process offered as the primary selection.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `gtk_primary_selection_device_manager` | 1 | `create_source`, `get_device`, `destroy` | — |
| `gtk_primary_selection_device` | 1 | `set_selection`, `destroy` | `data_offer`, `selection` |
| `gtk_primary_selection_offer` | 1 | `receive`, `destroy` | `offer` |
| `gtk_primary_selection_source` | 1 | `offer`, `destroy` | `send`, `cancelled` |

</details>

### input-method-unstable-v2

Limited to the [private connection for each Seat](wayland.md#ime-seat). Only the owner’s `wl_seat` is visible.

- [x] `zwp_input_method_v2` Provides an input method that composes text in cooperation with the text input target.
- [x] `zwp_input_popup_surface_v2` Represents a popup used by an input method for candidate display and similar purposes.
- [x] `zwp_input_method_keyboard_grab_v2` Allows the input method to grab the seat’s keyboard input.
- [x] `zwp_input_method_manager_v2` Creates an input method that operates on the specified seat.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_input_method_v2` | 1 | `commit_string`, `set_preedit_string`, `delete_surrounding_text`, `commit`, `get_input_popup_surface`, `grab_keyboard`, `destroy` | `activate`, `deactivate`, `surrounding_text`, `text_change_cause`, `content_type`, `done`, `unavailable` |
| `zwp_input_popup_surface_v2` | 1 | `destroy` | `text_input_rectangle` |
| `zwp_input_method_keyboard_grab_v2` | 1 | `release` | `keymap`, `key`, `modifiers`, `repeat_info` |
| `zwp_input_method_manager_v2` | 1 | `get_input_method`, `destroy` | — |

</details>

### server-decoration

- [x] `org_kde_kwin_server_decoration_manager` Reports support for server-side window decorations and provides configuration.
- [x] `org_kde_kwin_server_decoration` Selects client-side decorations or no decorations. Does not draw server-side borders.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_server_decoration_manager` | 1 | `create` | `default_mode` |
| `org_kde_kwin_server_decoration` | 1 | `release`, `request_mode` | `mode` |

</details>

### virtual-keyboard-unstable-v1

Limited to the [private connection for each Seat](wayland.md#ime-seat). Only the owner’s `wl_seat` is visible.

- [x] `zwp_virtual_keyboard_v1` Sends input equivalent to a physical keyboard from a virtual keyboard.
- [x] `zwp_virtual_keyboard_manager_v1` Creates a virtual keyboard input object.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_virtual_keyboard_v1` | 1 | `keymap`, `key`, `modifiers`, `destroy` | — |
| `zwp_virtual_keyboard_manager_v1` | 1 | `create_virtual_keyboard` | — |

</details>

## Experimental

### xx-input-method-v2

- [ ] `xx_input_method_v1` Provides an input method that composes text in cooperation with the text input target.
- [ ] `xx_input_popup_surface_v2` Represents a popup that displays input candidates near the cursor.
- [ ] `xx_input_popup_positioner_v1` Sets placement rules for input method popups.
- [ ] `xx_input_method_manager_v2` Creates an input method that operates on the specified seat.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xx_input_method_v1` | 2 | `commit_string`, `set_preedit_string`, `delete_surrounding_text`, `commit`, `get_input_popup_surface`, `destroy` | `activate`, `deactivate`, `surrounding_text`, `text_change_cause`, `content_type`, `done`, `unavailable` |
| `xx_input_popup_surface_v2` | 1 | `ack_configure`, `reposition`, `destroy` | `start_configure`, `repositioned` |
| `xx_input_popup_positioner_v1` | 1 | `destroy`, `set_size`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`, `set_offset`, `set_reactive` | — |
| `xx_input_method_manager_v2` | 2 | `get_input_method`, `get_positioner`, `destroy` | — |

</details>

### xx-session-management-v1

- [ ] `xx_session_manager_v1` Creates and manages application sessions.
- [ ] `xx_session_v1` Represents a session that saves application surface state.
- [ ] `xx_toplevel_session_v1` Represents a toplevel surface registered with the session.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `xx_session_manager_v1` | 1 | `destroy`, `get_session` | — |
| `xx_session_v1` | 1 | `destroy`, `remove`, `add_toplevel`, `restore_toplevel` | `created`, `restored`, `replaced` |
| `xx_toplevel_session_v1` | 1 | `destroy`, `remove` | `restored` |

</details>

## KDE Plasma

### appmenu

- [ ] `org_kde_kwin_appmenu_manager` Manages D-Bus connection information for application menus.
- [ ] `org_kde_kwin_appmenu` Reports the D-Bus endpoint for an application menu.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_appmenu_manager` | 2 | `create`, `release` | — |
| `org_kde_kwin_appmenu` | 2 | `set_address`, `release` | — |

</details>

### blur

Available under the same GPU conditions as ext-background-effect. Both protocols share the compositor blur pass. A null KDE region covers the entire surface. Commit the blur object, then the surface. Use unset to clear it.

- [x] `org_kde_kwin_blur_manager` Manages blur effect regions.
- [x] `org_kde_kwin_blur` Sets blur effect regions on a surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_blur_manager` | 1 | `create`, `unset` | — |
| `org_kde_kwin_blur` | 1 | `commit`, `set_region`, `release` | — |

</details>

### contrast

- [ ] `org_kde_kwin_contrast_manager` Manages contrast effect regions.
- [ ] `org_kde_kwin_contrast` Sets contrast effect regions on a surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_contrast_manager` | 2 | `create`, `unset` | — |
| `org_kde_kwin_contrast` | 2 | `commit`, `set_region`, `set_contrast`, `set_intensity`, `set_saturation`, `release`, `set_frost`, `unset_frost` | — |

</details>

### dpms

- [ ] `org_kde_kwin_dpms_manager` Provides DPMS control for each output.
- [ ] `org_kde_kwin_dpms` Changes an output’s power state.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_dpms_manager` | 1 | `get` | — |
| `org_kde_kwin_dpms` | 1 | `set`, `release` | `supported`, `mode`, `done` |

</details>

### fake-input

- [ ] `org_kde_kwin_fake_input` Sends virtual keyboard and pointer input.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_fake_input` | 5 | `authenticate`, `pointer_motion`, `button`, `axis`, `touch_down`, `touch_motion`, `touch_up`, `touch_cancel`, `touch_frame`, `pointer_motion_absolute`, `keyboard_key`, `destroy` | — |

</details>

### fullscreen-shell

- [ ] `_wl_fullscreen_shell` Displays one fullscreen surface on each output.
- [ ] `_wl_fullscreen_shell_mode_feedback` Reports the result of a fullscreen shell mode change.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `_wl_fullscreen_shell` | 1 | `release`, `present_surface`, `present_surface_for_mode` | `capability` |
| `_wl_fullscreen_shell_mode_feedback` | 1 | — | `mode_successful`, `mode_failed`, `present_cancelled` |

</details>

### idle

Uses the same Seat and inhibition rules as regular ext-idle-notify timers. Simulated activity resets only the requesting timer.

- [x] `org_kde_kwin_idle` Manages idle time monitoring.
- [x] `org_kde_kwin_idle_timeout` Reports when the system has been idle for the specified time.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_idle` | 1 | `get_idle_timeout` | — |
| `org_kde_kwin_idle_timeout` | 1 | `release`, `simulate_user_activity` | `idle`, `resumed` |

</details>

### kde-external-brightness-v1

- [ ] `kde_external_brightness_v1` Manages external display brightness devices.
- [ ] `kde_external_brightness_device_v1` Reads and changes the brightness of a brightness device.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `kde_external_brightness_v1` | 2 | `destroy`, `create_brightness_control` | — |
| `kde_external_brightness_device_v1` | 2 | `destroy`, `set_internal`, `set_edid`, `set_max_brightness`, `commit`, `set_observed_brightness` | `requested_brightness` |

</details>

### kde-lockscreen-overlay-v1

- [ ] `kde_lockscreen_overlay_v1` Creates a surface to display above the lock screen.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `kde_lockscreen_overlay_v1` | 1 | `allow`, `destroy` | — |

</details>

### kde-output-device-v2

- [ ] `kde_output_device_v2` Represents output device information and supported modes.
- [ ] `kde_output_device_mode_v2` Represents an output device display mode.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `kde_output_device_v2` | 11 | — | `geometry`, `current_mode`, `mode`, `done`, `scale`, `edid`, `enabled`, `uuid`, `serial_number`, `eisa_id`, `capabilities`, `overscan`, `vrr_policy`, `rgb_range`, `name`, `high_dynamic_range`, `sdr_brightness`, `wide_color_gamut`, `auto_rotate_policy`, `icc_profile_path`, `brightness_metadata`, `brightness_overrides`, `sdr_gamut_wideness`, `color_profile_source`, `brightness`, `color_power_tradeoff`, `dimming` |
| `kde_output_device_mode_v2` | 1 | — | `size`, `refresh`, `preferred`, `removed` |

</details>

### kde-output-management-v2

- [ ] `kde_output_management_v2` Allows clients to read and change the output configuration.
- [ ] `kde_output_configuration_v2` Specifies an individual output configuration.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `kde_output_management_v2` | 12 | `create_configuration` | — |
| `kde_output_configuration_v2` | 12 | `enable`, `mode`, `transform`, `position`, `scale`, `apply`, `destroy`, `overscan`, `set_vrr_policy`, `set_rgb_range`, `set_primary_output`, `set_priority`, `set_high_dynamic_range`, `set_sdr_brightness`, `set_wide_color_gamut`, `set_auto_rotate_policy`, `set_icc_profile_path`, `set_brightness_overrides`, `set_sdr_gamut_wideness`, `set_color_profile_source`, `set_brightness`, `set_color_power_tradeoff`, `set_dimming` | `applied`, `failed`, `failure_reason` |

</details>

### kde-output-order-v1

List connected desktop outputs in registration order, followed by virtual outputs in ID order. Hidden on capture connections.

- [x] `kde_output_order_v1` Reports the output display order.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `kde_output_order_v1` | 1 | `destroy` | `output`, `done` |

</details>

### kde-primary-output-v1

Report the first wl_output name in desktop order, including changes on disconnect and reconnect.

- [x] `kde_primary_output_v1` Reports the primary output.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `kde_primary_output_v1` | 2 | `destroy` | `primary_output` |

</details>

### kde-screen-edge-v1

- [ ] `kde_screen_edge_manager_v1` Manages screen edge behavior.
- [ ] `kde_auto_hide_screen_edge_v1` Sets screen edges for automatic panel hiding.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `kde_screen_edge_manager_v1` | 1 | `destroy`, `get_auto_hide_screen_edge` | — |
| `kde_auto_hide_screen_edge_v1` | 1 | `destroy`, `deactivate`, `activate` | — |

</details>

### keystate

Version 4, only for [authorized Shell connections](wayland.md#session-and-shell). Reports Caps Lock, Num Lock and Scroll Lock for the primary Seat.

- [x] `org_kde_kwin_keystate` Reports lock key states and changes.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_keystate` | 5 | `fetchStates`, `destroy` | `stateChanged` |

</details>

### org-kde-plasma-virtual-desktop

- [ ] `org_kde_plasma_virtual_desktop_management` Manages the list of virtual desktops and switching between them.
- [ ] `org_kde_plasma_virtual_desktop` Represents information about an individual virtual desktop.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_plasma_virtual_desktop_management` | 2 | `get_virtual_desktop`, `request_create_virtual_desktop`, `request_remove_virtual_desktop` | `desktop_created`, `desktop_removed`, `done`, `rows` |
| `org_kde_plasma_virtual_desktop` | 1 | `request_activate` | `desktop_id`, `name`, `activated`, `deactivated`, `done`, `removed` |

</details>

### output-management

- [ ] `org_kde_kwin_outputmanagement` Allows clients to manage the output configuration.
- [ ] `org_kde_kwin_outputconfiguration` Sets an individual output configuration.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_outputmanagement` | 4 | `create_configuration` | — |
| `org_kde_kwin_outputconfiguration` | 4 | `enable`, `mode`, `transform`, `position`, `scale`, `apply`, `scalef`, `colorcurves`, `destroy`, `overscan`, `set_vrr_policy` | `applied`, `failed` |

</details>

### outputdevice

- [ ] `org_kde_kwin_outputdevice` Represents an output device and its display mode.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_outputdevice` | 4 | — | `geometry`, `mode`, `done`, `scale`, `edid`, `enabled`, `uuid`, `scalef`, `colorcurves`, `serial_number`, `eisa_id`, `capabilities`, `overscan`, `vrr_policy` |

</details>

### plasma-shell

- [ ] `org_kde_plasma_shell` Creates shell surfaces for panels, desktops, and similar components.
- [ ] `org_kde_plasma_surface` Sets the role and metadata of a Plasma surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_plasma_shell` | 8 | `get_surface` | — |
| `org_kde_plasma_surface` | 8 | `destroy`, `set_output`, `set_position`, `set_role`, `set_panel_behavior`, `set_skip_taskbar`, `panel_auto_hide_hide`, `panel_auto_hide_show`, `set_panel_takes_focus`, `set_skip_switcher`, `open_under_cursor` | `auto_hidden_panel_hidden`, `auto_hidden_panel_shown` |

</details>

### plasma-window-management

- [ ] `org_kde_plasma_window_management` Provides a list of application windows and manages them.
- [ ] `org_kde_plasma_window` Handles the state and operations of an individual window.
- [ ] `org_kde_plasma_activation_feedback` Manages visual feedback when a window launches.
- [ ] `org_kde_plasma_activation` Handles activation information for launch requests.
- [ ] `org_kde_plasma_stacking_order` Reports the window stacking order.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_plasma_window_management` | 18 | `show_desktop`, `get_window`, `get_window_by_uuid`, `get_stacking_order` | `show_desktop_changed`, `window`, `stacking_order_changed`, `stacking_order_uuid_changed`, `window_with_uuid`, `stacking_order_changed_2` |
| `org_kde_plasma_window` | 18 | `set_state`, `set_virtual_desktop`, `set_minimized_geometry`, `unset_minimized_geometry`, `close`, `request_move`, `request_resize`, `destroy`, `get_icon`, `request_enter_virtual_desktop`, `request_enter_new_virtual_desktop`, `request_leave_virtual_desktop`, `request_enter_activity`, `request_leave_activity`, `send_to_output` | `title_changed`, `app_id_changed`, `state_changed`, `virtual_desktop_changed`, `themed_icon_name_changed`, `unmapped`, `initial_state`, `parent_window`, `geometry`, `icon_changed`, `pid_changed`, `virtual_desktop_entered`, `virtual_desktop_left`, `application_menu`, `activity_entered`, `activity_left`, `resource_name_changed`, `client_geometry` |
| `org_kde_plasma_activation_feedback` | 1 | `destroy` | `activation` |
| `org_kde_plasma_activation` | 1 | `destroy` | `app_id`, `finished` |
| `org_kde_plasma_stacking_order` | 17 | — | `window`, `done` |

</details>

### remote-access

- [ ] `org_kde_kwin_remote_access_manager` Transfers rendered GBM buffers for remote access.
- [ ] `org_kde_kwin_remote_buffer` Controls the lifecycle of remote buffers.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_remote_access_manager` | 1 | `get_buffer`, `release` | `buffer_ready` |
| `org_kde_kwin_remote_buffer` | 1 | `release` | `gbm_handle` |

</details>

### server-decoration-palette

- [ ] `org_kde_kwin_server_decoration_palette_manager` Provides color management for server-side decorations.
- [ ] `org_kde_kwin_server_decoration_palette` Sets the color palette used for window decorations.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_server_decoration_palette_manager` | 1 | `create` | — |
| `org_kde_kwin_server_decoration_palette` | 1 | `set_palette`, `release` | — |

</details>

### server-decoration (KDE)

- [x] `org_kde_kwin_server_decoration_manager` Reports support for server-side window decorations and provides configuration.
- [x] `org_kde_kwin_server_decoration` Selects client-side decorations or no decorations. Does not draw server-side borders.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_server_decoration_manager` | 1 | `create` | `default_mode` |
| `org_kde_kwin_server_decoration` | 1 | `release`, `request_mode` | `mode` |

</details>

### shadow

- [ ] `org_kde_kwin_shadow_manager` Manages window shadow settings.
- [ ] `org_kde_kwin_shadow` Sets the shape and image of a shadow around a surface.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_shadow_manager` | 2 | `create`, `unset`, `destroy` | — |
| `org_kde_kwin_shadow` | 2 | `commit`, `attach_left`, `attach_top_left`, `attach_top`, `attach_top_right`, `attach_right`, `attach_bottom_right`, `attach_bottom`, `attach_bottom_left`, `set_left_offset`, `set_top_offset`, `set_right_offset`, `set_bottom_offset`, `destroy` | — |

</details>

### slide

- [ ] `org_kde_kwin_slide_manager` Manages slide transition effects.
- [ ] `org_kde_kwin_slide` Sets a surface slide direction and distance.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `org_kde_kwin_slide_manager` | 1 | `create`, `unset` | — |
| `org_kde_kwin_slide` | 1 | `commit`, `set_location`, `set_offset`, `release` | — |

</details>

### surface-extension

- [ ] `qt_surface_extension` Manages Qt surface extensions.
- [ ] `qt_extended_surface` Provides additional metadata and operations for Qt surfaces.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `qt_surface_extension` | 1 | `get_extended_surface` | — |
| `qt_extended_surface` | 1 | `update_generic_property`, `set_content_orientation_mask`, `set_window_flags`, `raise`, `lower` | `onscreen_visibility`, `set_generic_property`, `close` |

</details>

### text-input-unstable-v2

- [ ] `zwp_text_input_v2` Reports text input state and editing operations to input methods.
- [ ] `zwp_text_input_manager_v2` Manages text input objects.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zwp_text_input_v2` | 1 | `destroy`, `enable`, `disable`, `show_input_panel`, `hide_input_panel`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `update_state` | `enter`, `leave`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `modifiers_map`, `keysym`, `language`, `text_direction`, `configure_surrounding_text`, `input_method_changed` |
| `zwp_text_input_manager_v2` | 1 | `destroy`, `get_text_input` | — |

</details>

### text-input

- [ ] `wl_text_input` Reports text input state and editing operations.
- [ ] `wl_text_input_manager` Creates and manages text input objects.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wl_text_input` | 1 | `activate`, `deactivate`, `show_input_panel`, `hide_input_panel`, `reset`, `set_surrounding_text`, `set_content_type`, `set_cursor_rectangle`, `set_preferred_language`, `commit_state`, `invoke_action` | `enter`, `leave`, `modifiers_map`, `input_panel_state`, `preedit_string`, `preedit_styling`, `preedit_cursor`, `commit_string`, `cursor_position`, `delete_surrounding_text`, `keysym`, `language`, `text_direction` |
| `wl_text_input_manager` | 1 | `create_text_input` | — |

</details>

### wayland-eglstream-controller (KDE Plasma)

- [ ] `wl_eglstream_controller` Controls the Wayland connection for EGLStream.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wl_eglstream_controller` | 2 | `attach_eglstream_consumer`, `attach_eglstream_consumer_attribs` | — |

</details>

### zkde-screencast-unstable-v1

- [ ] `zkde_screencast_unstable_v1` Manages PipeWire screen streams for displays and windows.
- [ ] `zkde_screencast_stream_unstable_v1` Represents an individual screen stream.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `zkde_screencast_unstable_v1` | 4 | `stream_output`, `stream_window`, `destroy`, `stream_virtual_output`, `stream_region`, `stream_virtual_output_with_description` | — |
| `zkde_screencast_stream_unstable_v1` | 4 | `close` | `closed`, `created`, `failed` |

</details>

## DRM and EGLStream

### wayland-drm

- [ ] `wl_drm` Handles DRM authentication credentials and buffer formats on Wayland.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wl_drm` | 2 | `authenticate`, `create_buffer`, `create_planar_buffer`, `create_prime_buffer` | `device`, `format`, `authenticated`, `capabilities` |

</details>

### wayland-eglstream-controller (DRM and EGLStream)

- [ ] `wl_eglstream_controller` Controls the Wayland connection for EGLStream.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wl_eglstream_controller` | 2 | `attach_eglstream_consumer`, `attach_eglstream_consumer_attribs` | — |

</details>

### wayland-eglstream

- [ ] `wl_eglstream` Associates an EGLStream with a Wayland surface.
- [ ] `wl_eglstream_display` Provides EGLStream functionality on a Wayland display.

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `wl_eglstream` | 1 | — | — |
| `wl_eglstream_display` | 1 | `create_stream`, `swap_interval` | `caps`, `swapinterval_override` |

</details>

## axial-settings-v1

Axial advertises this [private protocol](../../crates/axial-wl/axial-settings-v1.xml) only to the verified `axial-ui` executable in sessions started with a configuration file. [Previews and recording](../../crates/axial-wl/src/wayland/preview.rs) belong to the initiating connection.

| Version | Added features |
|---|---|
| 1 | Inspect settings, [preview display layout, rotation and scheduling for 15 seconds](architecture.md#settings-previews), keep or revert changes |
| 2 | List connected virtual seats and [record keys](architecture.md#application-shortcuts-and-key-recording) on the seat that activated the editor |
| 3 | For key recording, `started` announces the ten-second timeout and `recording_key` previews each press. Only the final `recorded` result can change the binding |

<details>
<summary>Requests and events</summary>

| API | XML version | Requests | Events |
|---|---:|---|---|
| `axial_settings_v1` | 3 | `preview_layout`, `inspect`, `preview_schedule`, `keep`, `revert`, `destroy`, `record_shortcut` | `current`, `connector`, `started`, `kept`, `reverted`, `failed`, `virtual_seat`, `recorded`, `recording_key` |

</details>
