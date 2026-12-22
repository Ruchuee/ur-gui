# ur-gui

**Dear ImGui says "I'm GUI". This one says "you're GUI".**

ur-gui is an immediate-mode GUI library for Rust: [Dear ImGui](https://github.com/ocornut/imgui),
ported to idiomatic Rust, with text you actually want to read.

![Two ur-gui windows. A dark one shows tabs, a text input, a slider, a combo box, check boxes, a switch and buttons, a light one text in four weights, with emoji and in five scripts.](docs/images/hero.png)

<sub>Drawn by ur-gui, with the software renderer its tests use.</sub>

## Why ur-gui

- **Rust all the way down.** Not a binding. No C++ toolchain, no global state, and no
  `unsafe` in the core.
- **Text that looks good.** Hinted, gamma-aware, positioned between pixels, and smoothed for
  the color stripes of your screen if it has any. Shaped in any language, right-to-left and 👩‍🚀
  included, with the fonts your system already has.
- **It looks good by itself.** A calm default theme, dark or light, with soft shadows and quick
  animations. ImGui's own looks are still there if you miss them.
- **You can't forget `End()`.** Scopes are closures, so there is nothing to leave open.
- **It sleeps when you do.** Every frame says when the next one is needed. If nothing
  changes, nothing is drawn.
- **It fits into your renderer.** The core never opens a window or touches a GPU. Use wgpu,
  Vulkan, or write a backend of your own.
- **Steady frames don't allocate.** A test with a counting allocator makes sure of it.

## What it looks like

```rust
let output = ctx.frame(|ui| {
    ui.window("Settings").default_size([300.0, 200.0]).show(|ui| {
        ui.with_bold(|ui| ui.text("Hello, you."));
        ui.text_fmt(format_args!("Signed in as {name}"));
        ui.checkbox("VSync", &mut vsync);
        ui.slider("Volume", &mut volume, 0.0..=1.0);
        if ui.button("Save") {
            save();
        }
        ui.item_tooltip("Go on, press it.");
    });
});
```

`output` has everything a renderer needs: triangles, texture updates, and how long you may
sleep. The [demo](crates/ur-gui-demo/examples/demo/main.rs) shows a complete application.

## Try it

You need Rust 1.96 or newer.

```sh
cargo run -p ur-gui-demo --example demo              # with wgpu
cargo run -p ur-gui-demo --example demo -- vulkan    # with plain Vulkan
```

Drag a window out of the main window to give it one of its own. Wayland does not allow that; add
the argument `x11` to try it there. With `transparent`, you can see what is behind the main window.

In the demo, *Tools > Pick a widget* shows where in the code a widget comes from.

On NixOS, run these inside of `nix develop`, which provides the libraries that are loaded
at run time. Rust itself has to be installed already.

## Where it stands

ur-gui is **early**. It is not on crates.io yet, and its API will change.

What works:

- Windows, child windows, scrolling, layout
- Docking: windows as tabs or next to each other, in layouts that are remembered
- Windows outside of the main window (Windows, macOS, X11)
- Every widget: sliders, text input, color pickers, trees, tabs, lists, plots
- Tables that the user can sort, resize, reorder and scroll
- Popups, modal windows, menus, tooltips, drag and drop
- The keyboard for everything, clipboard, input methods, touch
- Text in any language, also to type it, with bold, italic, variable fonts, color emoji and LCD
  antialiasing
- A dark and a light theme, shadows, gradients, animation, and a style editor
- Custom widgets and drawing
- A debug window that shows what goes on inside, and finds the line of code that makes a widget
- winit with wgpu or Vulkan

That is all that Dear ImGui's docking branch can do, apart from a few things that were
[left out on purpose](docs/goals.md#removed-relative-to-imgui). Linux is where it is used and tested.
On Windows and macOS it compiles, but has not been tried yet.

The [benchmarks](docs/performance.md#results) compare it to Dear ImGui: it takes as long at
worst, a fifth less for most widgets and windows, and little more than half as long for text. Frames that look
like the last one do not have to be drawn at all.

## Crates

| Crate | What it does |
| --- | --- |
| [`ur-gui`](crates/ur-gui) | The core: layout, widgets, drawing and text |
| [`ur-gui-wgpu`](crates/ur-gui-wgpu) | Draws with wgpu |
| [`ur-gui-ash`](crates/ur-gui-ash) | Draws with Vulkan, on a device that you own |
| [`ur-gui-winit`](crates/ur-gui-winit) | Input, cursors, clipboard and sleeping with winit |
| [`ur-gui-demo`](crates/ur-gui-demo) | The demo window |
| [`ur-gui-test`](crates/ur-gui-test) | The software renderer and golden images for the tests |

## Read more

- [Goals](docs/goals.md): what is in, what is out, and the decisions behind it
- [Architecture](docs/architecture.md): how a frame works
- [API](docs/api.md): the conventions, and what ImGui's functions are called here
- [Text](docs/text.md): from a string to pixels
- [Rendering](docs/rendering.md): draw lists, blending and style
- [Backends](docs/backends.md): how to write your own
- [Performance](docs/performance.md): goals, sleeping and benchmarks
- [Porting](docs/porting.md): what comes from where, milestones and testing

## Working on it

```sh
cargo test --workspace
cargo clippy --workspace
./scripts/fetch-upstream.sh    # the Dear ImGui source that ur-gui is ported from
```

## License

[MIT](LICENSE). ur-gui is derived from Dear ImGui, copyright Omar Cornut, also MIT. It is an
independent project, not affiliated with Dear ImGui. The fonts in `crates/ur-gui-test/fonts`
are only used by tests and have [licenses of their own](crates/ur-gui-test/fonts/README.md).
