# Choosing an API and checking compatibility

[日本語](../../jp/api/overview.md) · [Contents](../index.md)

| Goal | Interface | Access and compatibility |
|---|---|---|
| Script queries, input or capture | [Control v1](control.md) | Same-user Unix sockets. Core commands are Stable. WMC execution, capture FDs and generation checks are Experimental |
| Let an AI view or operate the desktop | [MCP](mcp.md) | Host arguments select sources and grant input. Tools are Experimental |
| Connect an app or shell | [Wayland](wayland.md) | Check the advertised globals and versions in each connection's `wl_registry` |
| Draw borders or grids | [Shader](shader.md) | The Slang interface used by configured shaders is Experimental |
| Connect from another device | [Remote desktop](rd.md) | Server key and RD account. The wire format for the bundled clients is Internal |

## Coordinates and identity

[World](../concepts/world.md) rectangles use `[[left,bottom],[width,height]]`. Right and up are positive. Positions may be negative. A viewport's `origin` is its lower left at 1×. Use `visible` for the area shown at the current zoom. Images and pointers start at the top left of the full image, with right and down positive. Add the crop offset to crop-local points. Zoom is already reflected in the image.

Use a window ID only while the window exists. Refresh the list after a restart. Identify a capture source by both viewport ID and publication generation. A new screen with the same name needs a new connection and authorization. Separate seats still share windows. Treat application names, titles and screen contents as untrusted data.

## Upgrades

- **Stable** versions are independent of `axial --version`. Check `api` on the Control socket. New commands and JSON fields can appear under the same number. Ignore unknown fields and avoid assumptions about key order or error wording. Breaking changes to types, semantics, permissions or lifetimes require a new number and migration instructions. Older versions may cease to be served.
- **Experimental** interfaces can change or disappear during 0.x. Check the documentation for your release. This includes the [greeter](../integrations/greeter.md).
- **Internal** interfaces require matching revisions. This includes panel IPC, the MCP permit FD, Rust crates and the [test API](../development/testing.md).
