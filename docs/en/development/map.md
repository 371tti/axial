# Code map

[Contents](../index.md)

See `[workspace]` in [Cargo.toml](../../../Cargo.toml) for the crate layout. The default build includes the root crate `axial` and `axial-ui`. See [design principles](principles.md) for the rationale and [architecture](architecture.md) for dependencies and state ownership.

## Sessions and window management

| What to change | Where to look |
|---|---|
| Startup and login | The `axial` [CLI](../../../src/main.rs), [event loop](../../../src/runtime.rs) and [greetd integration](../../../src/greeter.rs). See [session/](../../../session/) for login session entries and portal configuration. |
| Settings | Defaults in [config.yaml](../../../config.yaml), types and validation in [axial-config](../../../crates/axial-config/src/lib.rs), settings pages in [axial-ui](../../../crates/axial-ui/src/pages.rs) and [live reload](../../../src/runtime/live.rs) |
| Keyboard and mouse actions | [Device input](../../../src/input.rs), [key bindings](../../../crates/axial-config/src/bindings.rs), [held keys](../../../crates/axial-wm/src/bindings.rs) and [action handling](../../../crates/axial-wm/src/lib.rs) in `axial-wm` |
| Window placement and movement | [Placement and stacking](../../../crates/axial-wm/src/placement.rs), [directional navigation](../../../crates/axial-wm/src/navigation.rs) and [animation](../../../crates/axial-wm/src/animation.rs) |
| WMC commands | [wmc.yaml](../../../wmc.yaml) settings, [syntax and completions](../../../crates/axial-management/src/command/) in `axial-management`, the [panel](../../../crates/axial-ui/src/panel.rs) and [command execution](../../../src/runtime/management.rs) |

## Wayland and rendering

| What to change | Where to look |
|---|---|
| Client requests | [Protocol handlers](../../../crates/axial-wl/src/wayland/), [Xwayland](../../../crates/axial-wl/src/wayland/xwm.rs) and [settings protocol XML](../../../crates/axial-wl/axial-settings-v1.xml) in `axial-wl` |
| Redraw regions | [Surface-to-window mapping](../../../src/desktop.rs), [draw items and cropping](../../../crates/axial-core/src/scene.rs) and [visibility and damage](../../../crates/axial-core/src/damage.rs) in `axial-core` |
| Drawing | [Draw list](../../../src/draw.rs), [GPU commands](../../../crates/axial-renderer/src/commands.rs) and [shaders](../../../crates/axial-renderer/src/shader.slang) in `axial-renderer`, plus [custom shader examples](../../../examples/shaders/) |
| Frame timing | [Scheduling](../../../src/runtime/schedule.rs), [frame callbacks](../../../src/runtime/callbacks.rs), [submission](../../../src/runtime/submit.rs) and [presentation feedback](../../../src/runtime/presentation.rs) |
| Monitor setup | [GPU and output detection](../../../src/output.rs), [hotplug](../../../src/runtime/outputs.rs) and [DRM/KMS](../../../crates/axial-wl/src/kms.rs) |

## External control and remote desktop

| What to change | Where to look |
|---|---|
| Control socket | [Request and reply types](../../../crates/axial-management/src/control.rs), [socket reader](../../../src/runtime/control/socket.rs) and [authorization and execution](../../../src/runtime/control.rs) |
| Operations shared by MCP and RD | Control connections in [axial-desktop](../../../crates/axial-desktop/src/lib.rs) and [screen capture](../../../crates/axial-desktop/src/capture.rs) |
| MCP tools | Tool definitions in [axial-mcp](../../../crates/axial-mcp/src/main.rs), [observations](../../../crates/axial-mcp/src/desktop.rs) and [action sequences](../../../crates/axial-mcp/src/actions.rs) |
| RD transport and video | [Message definitions](../../../crates/axial-rd/src/protocol.rs), [encoding](../../../crates/axial-rd/src/encode.rs) and [decoding](../../../crates/axial-rd/src/decode.rs) in `axial-rd` |
| RD connections and controls | [rd.yaml](../../../rd.yaml), incoming connections in [axial-rd-server](../../../crates/axial-rd-server/src/main.rs), connection setup in [axial-rd-client](../../../crates/axial-rd-client/src/main.rs) and the [viewer](../../../crates/axial-rd-client/src/viewer.rs) |
| RD for Android | [Kotlin UI and input](../../../android/app/src/main/java/dev/axial/rd/), JNI in [axial-rd-android](../../../android/native/src/lib.rs), [video conversion for MediaCodec](../../../crates/axial-rd/src/android.rs) and [Gradle configuration](../../../android/app/build.gradle.kts) |

## Builds, tests and distribution

- Start with [run.sh](../../../run.sh) to trace a [source build](contributing.md) and launch. [cargo.py](../../../packaging/cargo.py) applies the project's [patches](../../../packaging/patches/) to Smithay.
- Run [tests](testing.md) through [test.sh](../../../test.sh). Change [suite selection](../../../tests/verify.py), add [interaction scenarios](../../../tests/cases/) or adjust [temporary session startup](../../../tools/headless.py). The [GTK preview](../../../tools/viewport.py) and tests share a [wire format](../../../tools/axial_socket.py).
- For [performance analysis](performance.md), see [compositor statistics](../../../src/stats.rs), [benchmarks](../../../tests/benchmarks/), [CPU time and energy readings](../../../tools/measurement.py) and [GPU API comparisons](../../../tools/gpu-api/).
- See [release.py](../../../packaging/release.py) for packaging, [install.sh](../../../install.sh) for local installs and [PKGBUILD](../../../packaging/aur/axial-git/PKGBUILD) for the AUR package. Separate workflows handle [dev checks](../../../.github/workflows/dev.yml), [releases](../../../.github/workflows/release.yml) and [documentation deployment](../../../.github/workflows/docs.yml).
- Find bundled fonts and cursors in [third_party/](../../../third_party/) and their licenses in [THIRD_PARTY.md](../../../THIRD_PARTY.md).
- For documentation changes, see the [editing instructions](../../README.md) and [pre-publication checks](../../../plans/documentation.md).
