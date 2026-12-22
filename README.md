# ur-gui

An immediate-mode GUI library for Rust, ported from [Dear ImGui](https://github.com/ocornut/imgui)
(v1.93.1, docking branch) with a pure-Rust text stack.

![Dark and light ur-gui windows showing widgets, variable font weights, color emoji, and multilingual scripts](docs/images/hero.png)

<sub>Rendered with ur-gui's software renderer.</sub>

## Overview

- **Pure Rust core:** A direct port, not a C++ binding. No C++ build toolchain, no global state,
  and `#![forbid(unsafe_code)]` in the core crate.
- **Text rendering:** Shaping (`harfrust`), hinting and rasterization (`skrifa`, `zeno`),
  horizontal subpixel positioning, gamma-aware coverage correction, LCD subpixel antialiasing on
  opaque targets, color emoji, variable fonts, right-to-left display and editing, and automatic
  system font fallback (`fontique`).
- **Scoped API:** ImGui's `Begin*`/`End*` and `Push*`/`Pop*` pairs are closure-scoped, so scopes
  cannot be left unclosed or misordered. Widget options use typed builders and generics instead of
  `void*` pointers.
- **Idle-friendly:** Each frame returns a repaint hint (`Now`, `After(Duration)`, or `Idle`).
  Optional dirty-region tracking lets applications skip rendering unchanged frames altogether.
- **Pluggable backends:** The core never opens a window or touches a GPU. Use the included
  `wgpu`, Vulkan (`ash`), and `winit` crates, or integrate ur-gui into an existing engine loop.
- **Zero steady-state allocations:** Buffers and caches live on the `Context` and are reused across
  frames, enforced by a counting-allocator test.
- **Styling and visuals:** Ships with dark and light themes (plus Dear ImGui's Dark, Light, and
  Classic presets), soft shadows, linear/radial gradients, and widget transitions.

## Example

```rust
let output = ctx.frame(|ui| {
    ui.window("Settings").default_size([320.0, 200.0]).show(|ui| {
        ui.with_bold(|ui| ui.text("Display & Audio"));
        ui.text_fmt(format_args!("Profile: {profile}"));
        ui.checkbox("VSync", &mut vsync);
        ui.slider("Volume", &mut volume, 0.0..=1.0);
        if ui.button("Save") {
            save();
        }
        ui.item_tooltip("Write settings to disk");
    });
});
```

`output` contains draw data, texture updates, platform requests (cursor, IME, URLs), and the repaint
hint. See [crates/ur-gui-demo/examples/demo/main.rs](crates/ur-gui-demo/examples/demo/main.rs) for a
complete application loop.

## Running the demo

Requires Rust 1.96 or newer.

```sh
cargo run -p ur-gui-demo --example demo              # wgpu backend
cargo run -p ur-gui-demo --example demo -- vulkan    # Vulkan (ash) backend
```

Optional CLI arguments:

- `x11`: Force X11 (via XWayland on Wayland) so windows can be dragged out into separate OS windows.
- `transparent`: Create a transparent main window (switches text from LCD subpixel AA to greyscale).

In the demo window, *Tools > Pick a widget* lets you click any widget to inspect its ID stack and
source location.

On NixOS, run these commands inside `nix develop` to populate `LD_LIBRARY_PATH` with the runtime
windowing and graphics libraries (Rust itself is expected to be installed separately).

## Status

ur-gui is in early development. It is not yet published on crates.io, and the public API will
continue to change.

Implemented features:

- Windows, child windows, scrolling, and layout
- Docking (splits, tabs, dock spaces, and persistent layouts)
- Multi-viewport support (dragging windows out into separate OS windows on X11, Windows, and macOS)
- Core widgets: buttons, checkboxes, switches, radio buttons, sliders, drags, numeric and text
  inputs, color pickers, trees, tabs, list boxes, plots, and multi-select
- Tables with sorting, resizing, reordering, hiding, and scrolling/frozen headers
- Popups, modals, menus, tooltips, and typed drag and drop
- Keyboard navigation, clipboard, IME inline composition, and touch input
- Multilingual text shaping, RTL display and editing, bold/italic styles, variable fonts, color
  emoji, and LCD subpixel antialiasing
- Built-in dark and light themes, ImGui presets, shadows, gradients, animations, and a style editor
- Custom widgets and direct draw-list rendering
- Debug window with state inspection, event logging, and a call-stack widget picker
- `winit` platform backend with `wgpu` and Vulkan (`ash`) renderer backends

Feature coverage matches Dear ImGui's docking branch, excluding features
[intentionally omitted](docs/goals.md#removed-relative-to-imgui). Development and testing have been
primarily on Linux; Windows and macOS compile, but have not yet been runtime-tested.

In [CPU benchmarks](docs/performance.md#results) against Dear ImGui, ur-gui matches upstream at
worst, runs roughly 20% faster across most widget and window scenes, and nearly 2× faster on
text-heavy layouts. With dirty-region tracking enabled, unchanged frames can be skipped entirely.

## Crates

| Crate | Description |
| --- | --- |
| [`ur-gui`](crates/ur-gui) | Core library: layout, widgets, drawing, and text |
| [`ur-gui-wgpu`](crates/ur-gui-wgpu) | `wgpu` renderer backend |
| [`ur-gui-ash`](crates/ur-gui-ash) | Vulkan renderer backend built on `ash` |
| [`ur-gui-winit`](crates/ur-gui-winit) | `winit` platform backend (input, cursors, clipboard, viewports, idle sleep) |
| [`ur-gui-demo`](crates/ur-gui-demo) | Interactive demo window and style editor |
| [`ur-gui-test`](crates/ur-gui-test) | Headless test harness, software reference renderer, and golden images |

## Documentation

- [Goals and scope](docs/goals.md): feature scope, design choices, and intentional differences from Dear ImGui
- [Architecture](docs/architecture.md): frame lifecycle, data structures, and module layout
- [API guide](docs/api.md): conventions, examples, and Dear ImGui name mapping
- [Text pipeline](docs/text.md): fonts, shaping, subpixel positioning, hinting, LCD AA, and gamma
- [Rendering and styling](docs/rendering.md): draw lists, blending, gradients, shadows, animations, and themes
- [Backends](docs/backends.md): renderer/platform contracts and backend-specific notes
- [Performance](docs/performance.md): design constraints, idle mode, dirty-region tracking, and benchmarks
- [Porting and testing](docs/porting.md): upstream reference pin, source map, and test suites

## Development

```sh
cargo test --workspace
cargo clippy --workspace
./scripts/fetch-upstream.sh    # fetch the pinned Dear ImGui source for reference
```

## License

Licensed under the [MIT License](LICENSE).

ur-gui is derived from Dear ImGui (copyright Omar Cornut, also MIT-licensed) and is an independent
project not affiliated with Dear ImGui. Test fonts in `crates/ur-gui-test/fonts` are only used by
the test suite and carry their own [licenses](crates/ur-gui-test/fonts/README.md).
