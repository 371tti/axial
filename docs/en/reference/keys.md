# Default keys

[日本語](../../jp/reference/keys.md) · [Contents](../index.md)

`Mod` means either Super key. Edit [Settings → Shortcuts](../configuration/input.md) or `shortcuts` in [config.yaml](../../../config.yaml).

| Hold | Arrow | Mouse movement |
|---|---|---|
| Mod | Pan one cell | Pan |
| Mod + Shift | Pan to boundary | — |
| Mod + Ctrl | Carry window | Carry window |
| Mod + Ctrl + Shift | [Swap](../controls/swap.md) | — |
| Mod + Alt | Resize one cell | Resize in cells |
| Mod + Alt + Shift | Resize to boundary | — |
| Mod + Ctrl + Alt | Focus by direction | Carry and resize |
| Mod + Ctrl + Alt + Shift | Focus past hidden windows | — |

| Keys | Action |
|---|---|
| Mod + wheel, Mod + PageUp / Mod + PageDown | Zoom in / out around center. Release Mod for 1:1 |
| Mod + 0 | Origin, 1:1 |
| Mod + Enter / Home + Enter | Alacritty / `terminal` (Konsole) |
| Mod + F | Resize to grid |
| Mod + H / Mod + Tab | Minimize / restore |
| Mod + Q | Request close. [Hold to force quit](../controls/windows.md) |
| Mod + /, Mod + M, Mod + C | Open [WMC](../controls/wmc.md) empty, with `move ` or with `call ` |
| Mod + F6 | Route a shared keyboard to the next seat |
| PrintScreen | [Save PNG](../integrations/sharing.md) with grim |
| Ctrl + Alt + F1–F12 | Switch VT on a physical keyboard |
| Ctrl + Alt + Esc | End a local session. In the RD client, return to the local desktop and stay connected |

## In the palette

| Keys | Action |
|---|---|
| Tab / Shift + Tab | Complete next / previous |
| ↓ / ↑ | Select a candidate. ↑ on empty input opens history |
| Enter | Complete the selected candidate, apply the preview, or refresh details |
| Esc | Clear selection, return from details, or dismiss without applying |
| Ctrl + P / Ctrl + N | Older / newer history, then the draft |
| Ctrl + A, C, X, V, Z, Y | Select all, copy, cut, paste, undo, redo |
| Ctrl + ← → / Shift + ← → | Move by word / select |
| Home / End | Start / end of line |

Edit palette keys in [wmc.yaml](../../../wmc.yaml).
