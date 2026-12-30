# Wayland API and access rules

[日本語](../../jp/api/wayland.md) · [Contents](../index.md)

Read `wl_registry.global` on the connection you intend to use and bind a version both sides support. Running `wayland-info` in a terminal shows that process’s globals. It cannot show what a privileged portal sees on another connection.

[All interfaces, requests, events and unsupported protocols](protocols.md) · [Routing and authorization](../development/wayland.md) · [Registration code](../../../crates/axial-wl/src/wayland.rs)

Tables give maximum advertised versions in the [packaged build](../../../packaging/cargo.py). Suffixes like `_v1` are part of the name. A plain, unpatched `cargo build` exposes `wl_compositor` v6 and `wl_fixes` v1.

[Surfaces and buffers](#surfaces-and-buffers) · [Windows and desktop](#windows-and-desktop) · [Seats and input](#seats-and-input) · [Outputs, locking and capture](#outputs-locking-and-capture) · [Removal and limits](#removal-and-connection-limits)

## Surfaces and buffers

| Global | Version | Conditions and behavior |
|---|---|---|
| `wl_compositor` | 7 | From v6, new surfaces receive preferred scale 1 and normal transform. Zoom and rotation apply at output. Releasing the compositor in v7 leaves surfaces and regions alive. |
| `wl_subcompositor` | 1 | Synchronized children apply with their parent. |
| `wl_shm` | 2 | ARGB8888 and XRGB8888. Active pixels are limited to 64 MiB per image and 128 MiB pending copy. |
| `wp_single_pixel_buffer_manager_v1` | 1 | Converts premultiplied RGBA to one BGRA8 pixel. |
| `wp_viewporter` | 1 | Crop after transform and scale. Destination size also governs input. |
| `zwp_linux_dmabuf_v1` | 6 / 3 | Requires enabled sharing and compatible formats. Single-plane AR24 or XR24 with advertised modifiers. Device identity enables v6 feedback, otherwise v3. |
| `wp_linux_drm_syncobj_manager_v1` | 1 | Requires GPU support. Set both acquire and release points for each non-null DMA-BUF attachment. |
| `wp_presentation` | 2 | Reports presentation time or discard. See [frame notifications](../development/frames.md). |
| `wp_alpha_modifier_v1` | 1 | Multiplier takes effect on commit, including previews and client cursors. |
| `wp_content_type_manager_v1` | 1 | Stores the type without switching display modes. |
| `ext_background_effect_manager_v1`, `org_kde_kwin_blur_manager` | 1 | Headless or GPU target copy required. Skips effects exceeding 256 rectangles during region operations. KDE null covers the surface. Commit blur before surface and use unset to clear. |

Track one use in v7 as follows. `get_release` can precede or follow attach. Committing without a new attachment or with a final null attachment raises `no_buffer`.

```text
surface.attach(buffer, 0, 0)
surface.damage_buffer(0, 0, width, height)
callback = surface.get_release()
surface.commit()
← callback.done(0)
```

Each request completes once, even with several requests on one commit. Wait for [every use](../development/buffers.md) before overwriting shared storage. A `frame` callback does not grant reuse.

## Windows and desktop

| Global | Version | Conditions and behavior |
|---|---|---|
| `xdg_wm_base` | 7 | Maximize, fullscreen and minimize. Commit without a buffer first, acknowledge configure, then attach content. |
| `zxdg_decoration_manager_v1`, `org_kde_kwin_server_decoration_manager` | 1 | `decorations: none` selects xdg ServerSide or KDE None and draws no frame. `client` requests app decorations. |
| `zxdg_exporter_v2`, `zxdg_importer_v2` | 1 | Cross-process parenting. Unexporting the parent detaches all linked children. |
| `xdg_wm_dialog_v1` | 1 | A modal child takes priority when raising the parent. The app restricts interaction with the parent. |
| `xdg_activation_v1` | 1 | Use a focused input serial. Tokens last five seconds and work once. Reactivating a focused window consumes the token without moving the camera. |
| `xdg_toplevel_icon_manager_v1` | 1 | Set or clear on commit. Destroying a submitted icon preserves its name and square SHM references. Destroying the buffer first raises `no_buffer`. The shell chooses what to display. |
| `xdg_toplevel_tag_manager_v1` | 1 | Stores tag and description without applying placement rules. |
| `xdg_system_bell_v1` | 1 | Requires `/usr/bin/canberra-gtk-play` at desktop startup. One playback at a time, at least 250 ms apart. |
| `zwlr_layer_shell_v1` | 5 | Ordinary clients may bind. Panels stay fixed to the output. |
| `ext_foreign_toplevel_list_v1` | 1 | Ordinary clients may list windows. |
| `zwlr_foreign_toplevel_manager_v1` | 1 | Authorized shell only. Handles last for one mapping. Activate restores and raises on the acting seat. No v2 fullscreen requests or v3 parent events. |
| `xwayland_shell_v1` | 1 | Only the [Xwayland](../development/xwayland.md) instance Axial starts. |

Shell `activate` requires an assigned, unlocked seat without a grab or an exclusive layer. Activation preserves window placement and moves the camera only as needed. Unminimizing alone preserves focus. If the shell has no devices on the specified seat, a unique click on its own layer within the last five seconds can [identify the acting seat once](../../../crates/axial-wl/src/wayland/activation.rs).

## Seats and input

| Global | Version | Conditions and behavior |
|---|---|---|
| `wl_seat` | 9 | Keyboard and pointer. No touch or tablet. Keep devices and serials separate per seat. |
| `wp_cursor_shape_manager_v1` | 2 | Maps pointer shapes to built-in AOSP cursors. |
| `wp_pointer_warp_v1` | 1 | Use the current enter serial for that pointer and surface. Rejects positions outside input, confinement or screen bounds and moves on locked pointers or seats. |
| `zwp_pointer_constraints_v1` | 1 | Rectangles only, with pointer focus on the surface and keyboard focus on its root. No complex regions or unlock position hints. |
| `zwp_relative_pointer_manager_v1` | 1 | Active during pointer lock. Mouse reports raw and accelerated deltas, remote input uses position differences for both. Excludes WM-consumed motion. |
| `zwp_pointer_gestures_v1` | 3 | One physical touchpad gesture per pointer. Focus change or removal cancels it. |
| `zwp_keyboard_shortcuts_inhibit_manager_v1` | 1 | Effective while focused on the seat, including app shortcuts. Physical VT switching and primary-seat `Ctrl+Alt+Shift+Esc` stay local. |
| `zwp_text_input_manager_v3` | 1 | Available without an IME. Enable the field on the acting seat before committing text. |
| `zwp_input_method_manager_v2`, `zwp_virtual_keyboard_manager_v1` | 1 | Dedicated IME connection with just its owning seat. |
| `org_kde_kwin_keystate` | 4 | Reports primary-seat Caps, Num and Scroll Lock to the authorized shell. |
| `wl_data_device_manager`, `zwp_primary_selection_device_manager_v1` | 3 / 1 | Separate clipboard and primary selection per seat. |
| `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1` | 1 / 2 | Authorized shell and `clipboard_helpers`. Packaged builds disable ext primary selection for `dms` alone to prevent stale offers accumulating. |
| `xdg_toplevel_drag_manager_v1` | 1 | Excludes the dragged window from drop targets on that seat. |

**To detach a tab**, reserve an unused data source before `wl_data_device.start_drag`. Attach an existing window before starting or a new one after starting. Unmapping detaches it. Dropping on the background completes the move. A `cancelled` after `dnd_drop_performed` cancels only the transfer. On `cancelled` alone, abort and restore the tab.

## Outputs, locking and capture

On the regular socket, `--screencopy` enables capture for [recognized executables](../../../crates/axial-wl/src/wayland/screencopy.rs). The portal in this table is `/usr/lib/xdg-desktop-portal-wlr`. Dedicated single-viewport connections use the [Control](control.md) capture path.

| Global | Version | Conditions and behavior |
|---|---|---|
| `wl_output`, `zxdg_output_manager_v1` | 4 / 3 | Desktop outputs on ordinary connections. Capture connections see only permitted outputs. |
| `kde_output_order_v1`, `kde_primary_output_v1` | 1 / 2 | Connected physical outputs in registration order, then virtual outputs by ID. First is primary. Hidden on capture connections. |
| `ext_workspace_manager_v1` | 1 | One group for all desktop outputs. The shared world is a read-only, always-active workspace. |
| `zwlr_output_manager_v1` | 3 | [Physical output](../development/outputs.md) positions and quarter turns. Hidden in headless mode and on capture connections. |
| `ext_idle_notifier_v1`, `org_kde_kwin_idle` | 2 / 1 | Timers follow a seat. Simulated KDE activity resets only that timer. |
| `zwp_idle_inhibit_manager_v1` | 1 | Visible surfaces only. Input-only timers and manual locks bypass inhibition. |
| `ext_session_lock_manager_v1` | 1 | Ordinary connections only. Locks physical outputs and their seats. Independent viewports and individual window capture continue. |
| `ext_output_image_capture_source_manager_v1`, `ext_image_copy_capture_manager_v1` | 1 | Authorized portal and dedicated single-viewport connections. |
| `ext_foreign_toplevel_image_capture_source_manager_v1` | 1 | Authorized portal only. |
| `zwlr_screencopy_manager_v1` | 1 | Single-viewport connections, or `/usr/bin/grim` with `--screencopy` on physical outputs only. Copies the full view or the intersection with a rectangle to XRGB8888 SHM. |

For [screen sharing](../integrations/sharing.md) with ext, provide a source-sized XRGB8888 SHM buffer or an XRGB8888 DMA-BUF with an advertised modifier. Choose `paint_cursors` to composite cursors.

For a separate cursor, track enter, leave and position with `create_pointer_cursor_session(source, pointer)`. Call `get_capture_session` once. Repeating it raises `duplicate_session`. Receive ARGB8888 SHM images and apply `hotspot` to the next `ready` image. Motion alone sends no new image. Losing the source sends `stopped` to the image session.

## Removal and connection limits

With `wl_fixes` v2 bound, reply once to each `global_remove` with `ack_global_remove(registry, name)`, even for unbound outputs. Duplicate or mismatched pairs raise `invalid_ack_remove`. Acknowledge the same name separately on each registry.

After a batch of requests, more than 4,096 live objects or 64 live `wl_callback` objects on one connection causes `wl_display.error` and disconnection. Server-created offers count. `frame` and `get_release` share the callback budget. Packaged builds separately cap pending removal and grace-period pairs at 4,096 combined. Exceeding this raises `no_memory`.

[Private `axial_settings_v1`](protocols.md#axial-settings-v1) v3 is hidden from ordinary clients. See [settings previews and recording](../development/architecture.md).
