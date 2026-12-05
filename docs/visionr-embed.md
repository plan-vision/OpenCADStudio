# Embedded web build

Plan-Vision, 2026-12-04. In embedded mode the host opens the drawing and requests saves through the upstream iframe API. Standalone sessions use the upstream file controls.

Hosts can request editor controls when the ready capabilities include `hostControls`. Send `hostControls: true` on `ocs:open`, optionally with a six-digit CSS hex color in `primary`. The ribbon emits `ocs:exit`. The status bar emits `ocs:save-intent` for modified, writable drawings. A closable host dialog can also set `hostDialogClose: true` on open when that capability is advertised. This adds Close to the status bar and emits `ocs:dialog-close` for the whole dialog, including in read-only mode. The host chooses how to leave and when to send the existing `ocs:request-save` message.

For a new VisionR release, build the published `main` of `plan-vision/OpenCADStudio` with `scripts/build-visionr-web.sh`. The script verifies the source revision and requires a clean checkout. Use the resulting commit for the release tag and archive. VisionR installations download the pinned release and verify its checksums.

To sync the fork, fetch `main` from `https://github.com/HakanSeven12/OpenCADStudio.git` as the `upstream` remote, merge `upstream/main` into the fork’s `main`, test the editor and push. Release tags keep prior builds reproducible.

To build from the release commit on Linux, use Rust 1.100.1, Trunk 0.22.2 and wasm-bindgen-cli 0.2.108. Install the wasm32-unknown-unknown Rust target, then run:

```sh
trunk build --locked --release --public-url /app/ --dist dist/app --html-output index.html web-app.html
```

Trunk builds the parser worker through the post-build hook in Trunk.toml. The release includes the app directory as a ZIP and the tagged source as a tar archive. The host can serve the editor from a static directory.

## Browser MCP transport

The active editor accepts MCP JSON-RPC through same-origin parent messages when launched with `?embed=1&automation=1`. The MCP button in the command line controls access to the live drawing. Send `{source:"opencadstudio-host",type:"ocs:mcp",message:{jsonrpc:"2.0",id,method,params}}`. Replies have source `opencadstudio-embed`, type `ocs:mcp-result` and a JSON-RPC `response`. Validate origin and the specific frame. Closing the frame ends the connection.

Use `initialize`, `tools/list` and `resources/list` to discover the build, tools and guides. The browser and stdio transports call the same Rust MCP dispatcher, including intent resolution, batches, tasks, capture tiles and resource templates. Set a distinct connection ID for each MCP client. Send an envelope with the same connection ID and close set to true to release it. Read a guide with `resources/read` and invoke a discovered tool with `tools/call`. The actual editor handles CAD edits, measurements, command prompts and captures. The web session addresses browser files. A host managing a business document must acknowledge its own Save through the embed protocol.

Resizable modal hosts set the optional boolean `hostDialogFullscreen` on open. The secondary ribbon control requests a toggle with `ocs:dialog-resize`. The host reports its actual size with `ocs:dialog-size` and a boolean `fullscreen`.
