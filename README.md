# ur-gui

Dear ImGui says "I'm GUI". This one says "you're GUI".

ur-gui is an immediate-mode GUI library in Rust: a full port of
[Dear ImGui](https://github.com/ocornut/imgui) (v1.93.1, docking branch) into
idiomatic Rust, with two things ImGui does not give a Rust project:

- **Native Rust.** No bindings, no C++ toolchain, no global state. An explicit
  context, a closure-based API, and backends as ordinary crates.
- **Text that looks good.** Hinted, gamma-aware, subpixel-positioned glyphs, LCD
  antialiasing where the target allows it, real text shaping, color emoji,
  variable fonts and system font lookup.

It also aims to be fast (no heap allocation in a steady frame, few draw calls),
to sleep when nothing changes, and to look modern out of the box.

**Status: early.** Windows, child windows, scrolling, layout and the basic widgets
work with the mouse, on winit with either wgpu or Vulkan. Sliders, text inputs, menus,
tables, docking and keyboard navigation are still missing. Text in any language works, with
the fonts of the system. Emoji are not in color yet. The design is written down in
[`docs/`](docs/) and the port follows the milestones in
[`docs/porting.md`](docs/porting.md).

## What it will look like

```rust
let mut ctx = ur_gui::Context::new();

// Each frame:
let output = ctx.frame(|ui| {
    ui.window("Settings").default_size([400.0, 300.0]).show(|ui| {
        ui.text("Hello");
        if ui.button("Save") {
            save();
        }
        ui.tree_node("Advanced", |ui| {
            ui.slider("Scale", &mut scale, 0.5..=2.0);
        });
    });
});
renderer.render(&output.draw_data, &mut render_pass);
```

## Crates

| Crate | Role |
| --- | --- |
| [`ur-gui`](crates/ur-gui) | Core: context, layout, widgets, draw lists, text. No windowing or GPU dependency. |
| [`ur-gui-wgpu`](crates/ur-gui-wgpu) | Renderer backend for wgpu. |
| [`ur-gui-ash`](crates/ur-gui-ash) | Renderer backend for raw Vulkan through ash, on a device the host owns. |
| [`ur-gui-winit`](crates/ur-gui-winit) | Platform backend for winit: input, cursors and idling; later IME, clipboard and OS windows. |
| [`ur-gui-demo`](crates/ur-gui-demo) | The demo window, ported from `imgui_demo.cpp`. |
| [`ur-gui-test`](crates/ur-gui-test) | Test support: the software reference renderer and golden images. Not published. |

Backends are pluggable the same way ImGui's are: the core emits draw data and
texture requests, and anything that implements the contract in
[`docs/backends.md`](docs/backends.md) can draw it.

## Documentation

| Document | Contents |
| --- | --- |
| [`docs/goals.md`](docs/goals.md) | Scope, the decisions taken so far, and what is deliberately left out. |
| [`docs/architecture.md`](docs/architecture.md) | Crate and module layout, the frame lifecycle, core data structures. |
| [`docs/api.md`](docs/api.md) | Public API conventions: closures, builders, IDs, strings, flags. |
| [`docs/text.md`](docs/text.md) | The text pipeline: fonts, shaping, rasterizing, the atlas. |
| [`docs/rendering.md`](docs/rendering.md) | Draw lists, blending, shadows, gradients, animation, the theme. |
| [`docs/backends.md`](docs/backends.md) | Renderer and platform backend contracts. |
| [`docs/performance.md`](docs/performance.md) | Performance goals, idle mode, dirty-region rendering, benchmarks. |
| [`docs/porting.md`](docs/porting.md) | Upstream pin, source-to-module map, porting rules, milestones, testing. |

## Building

```sh
cargo run -p ur-gui-demo --example demo                  # windows and widgets
cargo run -p ur-gui-demo --example demo -- vulkan        # the same without wgpu
cargo run -p ur-gui-demo --example draw_list             # only shapes and text
cargo test --workspace
./scripts/fetch-upstream.sh   # fetches the pinned Dear ImGui source into reference/imgui
```

On NixOS, run these inside of `nix develop`, which provides the libraries that are
loaded at run time, such as those of Wayland. With direnv, `direnv allow` does that
whenever you enter the directory. Rust itself has to be installed already.

Requires Rust 1.96 or newer. Targets are Windows, Linux and macOS, including use
inside a host application's render loop (engine integration, overlays).

## License

MIT. ur-gui is derived from Dear ImGui, copyright Omar Cornut, also MIT. See
[`LICENSE`](LICENSE).
