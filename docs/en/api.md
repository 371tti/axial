# Axial APIs and stability

[日本語](../jp/api.md) · [Docs](../README.md)

Use [Control](api/control.md) for local scripts, [MCP](axial-mcp.md) for AI agents and [Wayland](wayland-api.md) for apps and shells. Viewports share one World. Each Seat has independent input and focus.

## Public interfaces

| Stability | Scope | Compatibility |
|---|---|---|
| **Stable** | [Control v1](api/control.md) connections, Seat and Viewport management, queries, input, camera and snapshots | Documented requests, responses and semantics stay compatible within the same API version |
| **Experimental** | [axial greeter](guide/greeter.md), [Control extensions](api/control.md#experimental), [MCP tools](axial-mcp.md), [custom shader inputs and outputs](guide/settings.md#border-and-grid-shaders) | Public interfaces that may change or disappear during 0.x. Check the documentation for the version you run |
| **Internal** | Panel IPC, MCP permission descriptor, [RD wire format](remote-desktop.md), Rust crates and the [Python test API](guide/testing.md#adding-a-case) | Use components from the same revision. No external compatibility guarantee |

See the user reference for [WMC syntax](wmc.md) and [CLI and configuration](guide/settings.md). Executing `wmc` through Control is an extension. Check `wl_registry` on each Wayland connection for supported protocol versions and `tools/list` for MCP tools. RD uses ALPN to identify the wire format between its own client and server.

## Versioning

- `axial --version` reports the product version. Send `api` on a control socket to get `OK 1`. Stop before sending actions if the response is `ERR` or an unsupported version.
- Stable interfaces may gain new requests and JSON fields. Ignore unknown fields. Avoid depending on error messages or JSON key order.
- Breaking changes require a new API number and migration instructions. Examples include new required arguments, removing or retyping fields, or changing coordinates, units, permissions or lifetimes. Support for parallel versions is not guaranteed.
- New Axial interfaces start as Experimental by default. Document requirements, inputs, outputs and failure behavior and test the compatibility that clients rely on before promoting them to Stable.
