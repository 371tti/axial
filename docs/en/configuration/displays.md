# Display layout, GPU and scheduling

[日本語](../../jp/configuration/displays.md) · [Contents](../index.md)

In [Settings](settings.md) open **Graphics**. You can choose which display the pointer crosses to independently of the part of the [World](../concepts/world.md) each display shows.

| Goal | Page | Coordinates | Takes effect |
|---|---|---|---|
| Match the physical layout | Arrange displays | Top left, right and down positive | Save after preview |
| Set the initial view | GPU and startup → World origin | Bottom left, right and up positive | Next session |

## Layout and rotation

1. Select a display in **Arrange displays** and choose a clockwise rotation. Drag it to snap to a neighboring edge, or use **Row** or **Column** to align all screens.
2. Adjust **X** and **Y** in pixels. Remove overlaps and connect every display via shared edges. Corners alone provide no crossing.
3. Press **Apply** and check that the pointer crosses the shared edges. Confirm with **Keep changes** within 15 seconds or the layout reverts. Use **Refresh** after hotplugging or editing the layout elsewhere.

Axial stores each output’s layout by name in `$XDG_STATE_HOME/axial/outputs.json` (normally `~/.local/state/axial/outputs.json`). To reset it, move the file aside after quitting Axial. Reconnecting restores saved positions. Select the [shared display](../integrations/sharing.md) again after rotation or reconnection.

External tools can also adjust positions and rotation. This example places a portrait 4K display to the left. Substitute the name from the first command. Keep all screens enabled at scale 1 with current resolutions and rates. An unsupported change rejects the entire layout.

```sh
wlr-randr
wlr-randr --output DP-6-Viewport --transform 270 --pos -2160,0
```

## GPU and startup

**Automatic** under **GPU and startup** prefers routes with less cross-GPU traffic. Before pinning a GPU, run `axial --list-gpus` to see render candidates, connectors and refresh rates. Settings saves a `/dev/dri/by-path/` path when available. Select the output card separately. See [multi-card constraints](../development/outputs.md).

Use **Physical displays → Automatic** if you sometimes unplug a monitor. Automatic detection also picks up new displays on cards opened at startup. To pin connectors, use **Customize → Add**, choose **Make primary**, then select a refresh rate at the preferred resolution and a World origin. Use the same origin to start both views in the same area.

```yaml
outputs:
  - {connector: card1-eDP-1, hz: 60}
  - {connector: card2-DP-1, hz: 120, origin: [1920, 0]}
```

**An unavailable GPU, required connector or refresh rate prevents startup.** Remove `gpu` and set `outputs: []` to restore automatic selection. Qualify duplicate connector names with the card name. Reconnected outputs stay inactive if they cannot meet the specified rate. Any of the [options](../reference/cli.md) `--output`, `--secondary` or `--hz` replaces the whole saved output list for that session.

**Initial rotation** applies to displays without saved layouts. Override **Subpixel layout** only when you know the native arrangement before rotation. Rotation is reported separately. Apps choose how to render text.

## Scheduling

In **Graphics → Scheduling**, edits affect only the diagram until you press **Apply**. Time runs left to right. Vertical marks indicate callbacks, bars show estimated response times and the right edge marks image selection. The diagram uses illustrative timings.

![Frame callback timing](../../assets/screenshots/scheduling.png)

- **Immediate** sends callbacks as soon as eligible. The experimental **Spread** (space by priority), **Batch** (notify together) and **Hybrid** (halve successive gaps) modes are scheduled for removal.
- **Displays** can preview timing only on connectors selected at startup through YAML. Axial reserves composition time for higher sync priorities first. Clear the period to follow the display rate. **Frame margin** adds time to each estimate.
- Under **Applications → Add app**, enter a Wayland app ID or X11 class. For example, `client_sync: {org.example.Player: {sync_period_us: 33333}}` limits callbacks for each Surface to about 30 per second. The display refresh rate stays unchanged.

Confirm with **Keep changes**. A configuration reload ends the trial. When editing a different file, **Save file** updates only that file. See [timing keys](../reference/config.md#client_sync) and [callback scheduling](../development/frames.md).
