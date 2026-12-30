# Border and grid shaders

[日本語](../../jp/configuration/shaders.md) · [Contents](../index.md)

Start with the window border. Make `slangc` available to Axial and choose a trusted Slang file. The Arch package installs examples in `/usr/share/doc/axial/examples/shaders/`.

1. In [Settings](settings.md), enter the path to [duotone.slang](../../../examples/shaders/duotone.slang) under **Graphics → Shaders → Window border** and press **Enter**.
2. Focus another window. A thick blue-to-violet border should remain on the focused window.
3. Clear the path and press **Enter** to return to **Built-in**.

## Combining all three effects

Create `shaders/` beside `config.yaml` and put the selected files there. This example combines a [single focus sweep](../../../examples/shaders/sweep.slang), [Viewport corner marks](../../../examples/shaders/viewport.slang) and a [dotted grid](../../../examples/shaders/grid.slang). Hold Mod to zoom out and inspect the guides.

```yaml
shaders:
  window_border: shaders/sweep.slang
  viewport_border: shaders/viewport.slang
  grid: shaders/grid.slang
```

## Editing and checking

Run `axial --check-config` to compile every configured file and check its interface. Add `--config FILE` for another configuration. If validation fails, inspect the reported path and `slangc` diagnostics. The check runs without a GPU. Pipeline creation on the device is tested when applying changes.

Axial does not watch the Slang files themselves. Save `config.yaml` again or [reload with SIGHUP](settings.md). If preparation fails, the current shaders remain active. See the [Shader API and minimal example](../api/shader.md).
