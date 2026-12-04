# Embedded web build

Plan-Vision, 2026-12-04. In embedded mode the host opens the drawing and requests saves through the upstream iframe API. The printer button opens Plot. Standalone sessions use the upstream file controls.

To build from the release commit on Linux, use Rust 1.100.1, Trunk 0.22.2 and wasm-bindgen-cli 0.2.108. Install the wasm32-unknown-unknown Rust target, then run:

```sh
trunk build --locked --release --public-url /app/ --dist dist/app --html-output index.html web-app.html
```

Trunk builds the parser worker through the post-build hook in Trunk.toml. The release includes the app directory as a ZIP and the tagged source as a tar archive. The host can serve the editor from a static directory.
