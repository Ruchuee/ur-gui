# Architecture

## Layers

```
application UI code
        │  &mut Ui
        ▼
   ur-gui (core) ──────────── FrameOutput: draw data, texture requests,
        ▲                      platform requests, repaint hint
        │ input events                 │
        │                              ▼
 platform backend              renderer backend
 (ur-gui-winit)                (ur-gui-wgpu, ur-gui-ash)
```

The core never opens a window, never touches a GPU and never owns the event
loop. That is what lets it run inside someone else's render loop. Everything
that crosses the boundary is plain data, described in [backends.md](backends.md).

## Core modules

Planned layout of the `ur-gui` crate. Lower entries may use higher ones, never
the reverse.

| Module | Contents | Upstream origin |
| --- | --- | --- |
| `math` | `Vec2`, `Rect`, `Color`, `Dir`, geometry, 26.6 fixed point | `ImVec2`, `ImRect`, `ImColor`, helpers |
| `id` | `Id`, hashing, `Storage`, the ID stack | ID STACK |
| `texture` | `TextureId`, texture data and update requests | Texture API |
| `text` | Fonts, shaping, rasterizing, atlas, text layout ([text.md](text.md)) | `ImFont*`, replaced almost entirely |
| `draw` | `Painter`, `DrawList`, tessellation, shadows, gradients, `DrawData` ([rendering.md](rendering.md)) | `imgui_draw.cpp` |
| `style` | `Style`, colors, style variables, themes | STYLING |
| `input` | Events, key state, key routing, shortcuts | INPUTS |
| `anim` | Per-ID animation state | new |
| `context` | `Context`, frame lifecycle, settings persistence | MAIN CODE, SETTINGS |
| `window` | Windows, child windows, focus, z-order, scrolling | MAIN CODE, WINDOW FOCUS, SCROLLING |
| `layout` | Cursor, item submission, groups | ITEM SUBMISSION, LAYOUT |
| `widgets` | One submodule per widget family | `imgui_widgets.cpp` |
| `tables` | Tables | `imgui_tables.cpp` |
| `popup`, `nav`, `dragdrop`, `multiselect` | As named | matching sections |
| `docking` | Dock nodes, dock spaces | DOCKING |
| `viewport` | Viewports, monitors, platform window requests | VIEWPORTS |
| `debug` | Metrics window, debug log, ID stack tool, item picker | METRICS, DEBUG LOG, OTHER DEBUG TOOLS |

`math`, `id`, `texture`, `text` and `draw` do not depend on `Context`. They are
usable and testable on their own: a test can build a `DrawList` or rasterize a
string without creating a UI.

The full section-by-section map is in [porting.md](porting.md).

## Context and frame lifecycle

There is no global state. A `Context` owns everything: input state, style,
fonts, windows, settings. Several contexts can coexist. A context is `Send` but
used from one thread at a time.

```rust
let mut ctx = Context::new();

// Platform backend, as events arrive:
ctx.input().push(Event::MouseMove { pos });

// Once per frame:
let output: FrameOutput = ctx.frame(|ui| build_ui(ui));
```

`Context::frame` does what `NewFrame`, `EndFrame` and `Render` do upstream:

1. **Begin.** Drain the input event queue, advance timers and animations,
   resolve the hovered window and item, update keyboard navigation, docking and
   viewports, and release font atlas entries that went unused.
2. **Build.** Run the application closure. Widgets lay themselves out, respond
   to input and append to draw lists.
3. **End.** Close open scopes, order windows, assemble draw data per viewport,
   collect texture requests and platform requests, and compute the repaint
   hint.

`FrameOutput` carries:

- draw data for each viewport,
- texture create, update and destroy requests,
- platform requests: cursor shape, IME position, clipboard writes, windows to
  create or move for multi-viewport,
- whether the UI wants mouse and keyboard input (so a host can route the rest
  to its own code),
- a repaint hint: now, after a delay, or only on the next input
  ([performance.md](performance.md)).

Hosts that cannot wrap a frame in one closure, such as an engine whose systems
each draw their own windows, use the split form: `ctx.begin_frame()` returns the
`Ui`, and `ui.end_frame()` returns the `FrameOutput`. `Context::frame` is that
pair wrapped in a call.

## The `Ui` handle

`Ui` is a handle to the context that only exists inside a frame, so calling a
widget outside a frame does not compile. Every scope closure receives
`&mut Ui`. Builders such as `ui.window("x")` borrow the `Ui` until they are
shown. The conventions are in [api.md](api.md).

## Translating ImGui's data structures

ImGui's internals are a graph of raw pointers hanging off one large context
struct. The port keeps the algorithms and changes the shape of the data:

| Upstream | ur-gui |
| --- | --- |
| Pointers between windows, dock nodes, tables, viewports, tab bars | Typed indices (`WindowIdx`, `DockNodeIdx`, ...) into arenas owned by the context. Entries are only freed between frames. |
| `ImGuiContext`, one struct with several hundred fields | `Context` composed of per-subsystem state structs (`InputState`, `NavState`, `PopupState`, `DockState`, ...). Internal functions take the pieces they need, so the borrow checker can see that they are disjoint. |
| `ImGuiWindowTempData` (`window->DC`) | `LayoutState`, per window. |
| Push/pop stacks (style, font, ID, clip rect, item flags) | `Vec`s that keep their capacity across frames. The public API exposes them as closures. |
| `ImGuiStorage` | `Storage`, a typed map from `Id` to a value. |
| `ImGuiDataType` plus `void*` | A sealed `Scalar` trait implemented for the integer and float types. |
| C callbacks with `void* user_data` | Closures. |
| Settings handlers (function pointer tables) | A `SettingsHandler` trait. |
| `ImVector`, `ImPool`, `ImChunkStream`, `ImSpan` | `Vec`, slabs, slices. |

Rules that hold throughout the core:

- No `unsafe` (`#![forbid(unsafe_code)]`).
- No `Rc`, no `RefCell`. Shared access is solved by indices and by splitting
  state, not by runtime borrow checks.
- No heap allocation in a steady frame. Buffers live in the context and are
  reused. See [performance.md](performance.md).

## Coordinates and DPI

All API coordinates and sizes are in logical pixels. Each viewport has a scale
factor. Layout happens in logical pixels; glyphs are rasterized at physical
size, and glyph quads and antialiasing fringes are aligned to the physical
pixel grid. A window dragged to a monitor with a different scale is laid out
the same and rasterized again at the new density.

This replaces ImGui's mix of per-platform coordinate conventions,
`FontScaleDpi` and `ConfigDpiScaleFonts`.

## Errors

- Programmer mistakes (a duplicate ID, a table column call outside a table)
  panic in debug builds with a message that names the mistake. In release
  builds they log once and recover, matching ImGui's approach.
- Operations that can fail for outside reasons, such as loading a font file,
  return `Result`.
- Widget calls never return `Result`.

## Settings persistence

The context saves and loads window positions, sizes, collapsed state, docking
layout and table settings as text, in the spirit of `imgui.ini`. The core
produces and consumes a string; reading and writing the file is a convenience
on top that the host can skip.

## Threading

Building the UI is single-threaded. `FrameOutput` is `Send` and can be cloned
cheaply into a snapshot, so rendering may run on another thread. Requesting a
repaint from another thread goes through a clonable `RepaintHandle`.
