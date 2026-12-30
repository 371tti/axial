# Keyboard, shortcuts and seats

[日本語](../../jp/configuration/input.md) · [Contents](../index.md)

## Keyboard

In [Settings](settings.md) open **Keyboard → Choose**, search for an XKB name or code, then use **↑ / ↓** and **Enter**. For a US keyboard try `us` for **Layout** and `pc105` for **Model**. Set **Repeat rate** to 0 to disable repeat. Configure [Japanese input and IMEs](../integrations/desktop.md) separately.

Match multiple layouts and variants by position. With `layout: "us,jp"` and `variant: ",kana"`, US uses the default variant and Japanese uses kana. Changing a layout in Settings resets only that position’s variant. Select an entry in **Options** to toggle it. In mutually exclusive groups the last choice wins.

## Changing bindings

Press **Record** in **Shortcuts** or **Applications**, then press the keys together. Recording ends on the first release. For modifier fields, press and release only the modifiers. Pressing **Esc** alone, moving focus, clicking elsewhere or waiting ten seconds cancels. Use the pencil icon to type a binding.

This example changes directions to J / L / I / K and exchanges the modifiers for jumping to a boundary and Swap. It leaves `pan`, `carry` and `resize` unchanged. Those three also control mouse motion.

```yaml
shortcuts:
  left: J
  right: L
  up: I
  down: K
  pan_boundary: Mod+Ctrl+Shift
  swap: Mod+Shift
```

Conflicts leave the original settings in place and show an inline reason. For example, binding left to `H` conflicts with `Mod+H` for minimize. Change `minimize` at the same time. Setting Mod itself to `Home` makes `Home+Enter` and `Mod+Enter` identical. Check the [terminal bindings](programs.md) as well.

[Default controls](../reference/keys.md) · [Syntax and constraints](../reference/config.md#shortcuts)

## App permissions

Install `xdg-desktop-portal` and start Axial with `axial-session` or `./run.sh`. This feature is unavailable with `AXIAL_PORTAL=0`. Request GlobalShortcuts registration from an app the portal can identify.

1. Check the app ID and action. Accept the proposed key or use **Record**.
2. Choose seats per action under **Allow on**. **Virtual** marks virtual seats, **Offline** marks disconnected ones. Different app actions may reuse a key on disjoint seat sets. RD assigns a fresh name per connection. MCP can reuse grants by reconnecting with the same input name.
3. Confirm with **Allow selected**, or use **Deny all** to reject the initial request. After saving and releasing keys and buttons, the app can receive activations even while another window has focus. Locking and shortcut inhibition suspend activations.

Even after the app exits, open **Shortcuts → Global shortcuts → Edit**. Press **Save** to update or **Revoke → Revoke shortcut** to withdraw permission.

## Sharing devices

Use **Input seats** to share one keyboard between two mice.

1. Use **Add seat** to add `Guest`. Under **Device assignments**, select a different seat for each mouse and both seats for the keyboard. Unassigned devices go to the first seat.
2. Click a different text field with each mouse. The shared keyboard sends input to the one assigned seat with the most recent key or button press. Motion and scrolling leave the target unchanged. Drags and key combinations stay with the seat that started them.
3. Press and release **Mod + F6** to type into the last focused window on the next seat in assignment order.

![Shared keyboard and dedicated mice](../../assets/screenshots/seats.png)

Use **Refresh** to rescan and **Show all & paths** to inspect paths. Reconnect `by-path` devices to the same port. Assignments survive disconnection. In YAML, repeat each shared path under every recipient. The primary mouse is unassigned here.

```yaml
physical_seats:
  - name: seat0
    devices: [/dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd]
  - name: Guest
    devices:
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:2:1.0-event-kbd
      - /dev/input/by-path/pci-0000:00:14.0-usb-0:3:1.0-event-mouse
```

## Spare seats

Each additional physical seat and each interactive RD or MCP connection uses one slot from **Spare seats**. View-only sessions need none. If capacity runs out, Axial keeps current assignments and connections and defers the seat change until restart. Restart Axial to change the spare count or the `wl_seat.name` exposed to apps.
