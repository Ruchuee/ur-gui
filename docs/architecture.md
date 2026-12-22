# Architecture

## Layering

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

The core crate never creates windows, owns an event loop, or talks to a GPU. That separation makes
it straightforward to embed ur-gui inside an existing game or engine render loop. Everything
crossing the boundary is plain data; see [backends.md](backends.md) for the full contract.

## Core modules

Dependencies flow strictly downward in this table: lower modules may depend on higher ones, never
the reverse. The single exception is `debug::Entry`, which allows each subsystem to format its own
state for the debug window while keeping its fields private.

| Module | Contents | Upstream equivalent |
| --- | --- | --- |
| `math` | `Vec2`, `Rect`, `Color`, `Dir`, geometry helpers, 26.6 fixed point | `ImVec2`, `ImRect`, `ImColor`, math helpers |
| `id` | `Id`, hashing, `Storage`, ID stack | ID stack |
| `texture` | `TextureId`, pixel buffers, texture update requests | Texture API |
| `text` | Fonts, shaping, rasterization, atlas, text layout ([text.md](text.md)) | `ImFont*` (rewritten) |
| `draw` | `Painter`, `DrawList`, tessellation, shadows, gradients, `DrawData` ([rendering.md](rendering.md)) | `imgui_draw.cpp` |
| `style` | `Style`, colors, `StyleVar`, theme presets | Styling |
| `input` | Input events, mouse/keyboard state, shortcut routing | Inputs |
| `anim` | Per-ID animation state | New |
| `context` | `Context`, `Ui`, `Config`, frame lifecycle, repaint hints, settings persistence | Main code, settings |
| `scopes` | Closure-scoped IDs, colors, style vars, fonts, and clip rects | ID stack, styling |
| `item` | Item submission and hover/active/focus tracking | Item submission, main code |
| `window` | Windows, child windows, focus, z-order, scrolling | Main code, window focus, scrolling |
| `layout` | Layout cursor, lines, groups, item sizing | Layout |
| `widgets` | One submodule per widget family | `imgui_widgets.cpp` |
| `tables` | Tables | `imgui_tables.cpp` |
| `popup`, `nav`, `dragdrop`, `multiselect` | Popups, keyboard navigation, drag and drop, multi-select | Matching sections |
| `docking` | Dock nodes and dock spaces | Docking |
| `viewport` | Viewports, monitors, platform window requests | Viewports |
| `debug` | Debug window, event log, ID origin tracking, widget picker, text capture | Metrics, debug log, debug tools, logging |

`math`, `id`, `texture`, `text`, and `draw` have no dependency on `Context`. They can be used and
tested standalone (for example, building a `DrawList` or rasterizing text without initializing a UI).

See [porting.md](porting.md) for the complete section-by-section mapping to Dear ImGui.

## Context and frame lifecycle

There is no global state. A `Context` owns all UI state: input, style, fonts, windows, and
persisted settings. Multiple contexts can coexist independently. `Context` is `Send`, though each
instance is driven from one thread at a time.

```rust
let mut ctx = Context::new();

// Feed events from the platform backend as they arrive:
ctx.push_event(Event::MouseMove { pos });

// Once per frame:
ctx.set_display(size, scale);
let output: &FrameOutput = ctx.frame(|ui| build_ui(ui));
```

`Context::frame` combines upstream's `NewFrame`, `EndFrame`, and `Render` into a single scoped call:

1. **Begin:** Drain the input event queue, advance timers and animations, resolve hovered windows
   and items, update keyboard navigation, docking, and viewports, and evict unused atlas entries if
   needed.
2. **Build:** Invoke the application closure. Widgets lay themselves out, handle input, and emit
   geometry into draw lists.
3. **End:** Finalize state, sort windows by z-order, assemble `DrawData` per viewport, collect
   texture and platform requests, and compute the repaint hint.

`FrameOutput` contains:

- `draw_data` for the main viewport and `viewports` for any external OS viewports,
- ordered `texture_requests` (create, partial update, destroy),
- platform requests (`cursor`, `text_input`, `open_url`, `set_mouse_pos`, `save_settings`),
- `wants_mouse` and `wants_keyboard` flags so the host knows when to ignore UI-consumed input,
- `repaint`: `Now`, `After(Duration)`, or `Idle` ([performance.md](performance.md)).

`FrameOutput` is owned by the `Context`, which reuses its backing buffers across frames. A renderer
running on another thread can clone it.

For applications that cannot enclose an entire frame in one closure (such as an engine whose
subsystems submit UI separately), `Context` also provides `begin_frame()`, `ui()`, and
`end_frame()`. `Context::frame` is a thin wrapper around those three calls.

Timestamps default to the system clock unless overridden with `Context::set_time`. Animations
advance on a separate animation clock that excludes idle sleep time, so an animation starting after
a long idle period does not jump straight to completion.

## The `Ui` handle

`Ui` holds the mutable per-frame and persistent subsystem state (input, style, windows, items,
tables, docking, etc.). `Context` only hands out `&mut Ui` during a frame. With `Context::frame`,
submitting widgets outside a frame is a compile-time error; with the split API, calling `ctx.ui()`
outside `begin_frame`/`end_frame` panics.

Scope closures all receive `&mut Ui`. Widget and container builders (such as `ui.window("...")`)
borrow `Ui` mutably until `.show(...)` consumes them. See [api.md](api.md) for API conventions.

## Translating ImGui's data structures

Dear ImGui's internals rely heavily on raw pointers into a monolithic context struct. ur-gui keeps
the underlying algorithms while restructuring the data for safe Rust:

| Dear ImGui | ur-gui |
| --- | --- |
| Raw pointers between windows, dock nodes, tables, viewports, tab bars | Typed arena indices (`WindowIdx`, `TableIdx`, ...) owned by `Ui`. Transient structures (dock nodes, tab bars) are addressed by `Id`. Windows stay allocated in the arena, but reclaim their buffers after being hidden for `Config::memory_compact_delay` (default 60 s). |
| Monolithic `ImGuiContext` with hundreds of fields | `Ui` composed of per-subsystem structs (`Input`, `Items`, `Windows`, `Animations`, ...). Internal functions borrow only the subsystems they need so disjoint borrows check cleanly. |
| `ImGuiWindowTempData` (`window->DC`) | Per-window `LayoutState`. |
| Push/pop stacks (style, font, clip rect, item flags) | Saved in local variables inside closure-scoped helpers. Only IDs and active windows require explicit `Vec` stacks (whose capacity is reused across frames). |
| `ImGuiNextWindowData`, `ImGuiNextItemData` | Builder structs passed directly to the window or widget. |
| `ImGuiStorage` | `Storage`, a type-erased map from `Id` to arbitrary `Send + 'static` values. |
| `ImGuiDataType` + `void*` | Sealed `Scalar` / `ScalarValue` traits implemented for integer, float, and fixed-size array types. |
| C callbacks with `void* user_data` | Borrowed Rust closures. |
| Settings handler function-pointer tables | `SettingsHandler` trait. |
| `ImVector`, `ImPool`, `ImChunkStream`, `ImSpan` | `Vec`, arenas/slabs, and standard slices. |

Core invariants enforced across `crates/ur-gui`:

- **No `unsafe`** (`#![forbid(unsafe_code)]`).
- **No `Rc` or `RefCell`.** Shared state is managed through indices and disjoint struct borrows
  rather than runtime borrow checking. The lone `Mutex` in the crate is in the debug module so
  `ui.id` (which takes `&self`) can optionally record ID origins when the debug inspector is open.
- **Zero steady-state heap allocations.** Buffers live in the `Context` and retain their capacity
  across frames ([performance.md](performance.md)).

## Coordinates and DPI

All API coordinates and sizes use logical pixels, measured from the top-left corner of the main
viewport. Each viewport carries its own scale factor (physical pixels per logical pixel).

Layout runs in logical pixels while glyphs rasterize at physical size, with glyph quads and
antialiasing fringes aligned to the physical pixel grid. Dragging a window onto a monitor with a
different DPI keeps its logical layout intact and re-rasterizes its text at the new density.

To keep borders and controls crisp at fractional scales (such as 1.25× or 1.5×), `math::PixelGrid`
rounds style dimensions at the start of each frame and snaps computed layout coordinates to whole
physical pixels. Upstream rounds to logical pixels, which can leave edges straddling physical pixels
at fractional scales.

This model replaces ImGui's platform-specific coordinate conventions, `FontScaleDpi`, and
`ConfigDpiScaleFonts`.

## Windows, popups, and hierarchies

Popups, menus, tooltips, and child windows share the same underlying window type, differentiated by
a `Role`. ur-gui tracks three distinct window relationships that upstream partly conflates:

- **Parent:** the window a child or popup is drawn with and brought to front alongside.
- **Opener:** the window whose content opened a popup; clicks inside it do not dismiss the popup.
- **Root:** the top-level window for focus and shortcut routing. Each docked window is its own root
  so it owns its own focus and shortcuts, while its **dock root** is the enclosing host window that
  is dragged and raised as a unit.

Active popups live on a stack; `Popups::depth` tracks the current nesting level while submitting
popup content.

## Docking

Docking is built from a binary tree of **dock nodes**. Each node either holds a tab bar of docked
windows or splits space between two child nodes. A root node is either anchored inside a dock space
or floating; floating nodes get a host window unless they contain only a single window (in which
case that window renders normally as an undocked floating window).

Dock nodes are updated (and their tab bars drawn) before their docked windows run, either at frame
start or where `ui.dock_space` is called. When each docked window runs, it adopts its node's
bounds and suppresses its own title bar. Because node chrome is emitted before window contents, the
host draw list uses channels to layer backgrounds and decorations properly before merging them at
frame end.

Dock and undock operations are queued and applied at the start of the next frame so the node tree
remains stable throughout frame submission. Closed windows remember their node ID, and empty nodes
remain alive during a session so reopened windows return to their previous slot. Unreferenced empty
nodes are pruned when saving settings. Debug builds validate dock tree invariants after every frame.

## Multi-viewport

Each viewport corresponds to an OS window. A ur-gui window either renders into the main viewport or
gets its own external viewport (shared with its children, docked siblings, and any popups that fit
inside it). Viewport assignment runs in two passes: an initial decision before layout based on the
previous frame, followed by a refinement once the window's final size is known.

Because coordinates remain relative to the main viewport's origin, most core code is unaware of
which OS window a widget lives in. The main viewport-dependent property is scale factor: when a
window enters a viewport with a different DPI, the style grid and font density switch to that
viewport's scale and restore on exit. Viewport scale factors only update between frames.

Viewports have stable `ViewportId`s independent of window IDs. When docking or undocking transfers
ownership of an OS window from one ur-gui window to another, the underlying OS window (and any active
mouse capture on it) stays intact. See [backends.md](backends.md) for the platform integration details.

## Tables

Scrollable tables wrap their rows in a child window; non-scrolling tables emit rows directly into
the enclosing window. Column definitions are passed up front, so horizontal column layout is fully
resolved before the first row begins. Row heights are determined at the end of each row, at which
point row backgrounds are emitted into a draw channel beneath the cell content.

Auto-sized column widths lag by one frame (like auto-sizing windows), and the table requests an
additional frame until widths settle.

Each column clips its contents into its own draw-list channel. At the end of the table, columns whose
geometry stayed within their column bounds are merged under a single shared clip rectangle to
minimize draw calls.

User customizations (column order, visibility, widths, and sort state) persist in memory for the
lifetime of the context and serialize into settings. Columns are matched by name so applications can
add, remove, or reorder columns cleanly across versions or frames.

## Keyboard navigation

Navigation keys generate a directional request at the start of a frame (e.g., move focus right).
During frame submission, each focusable item scores itself against the best candidate so far, and
focus moves to the winner at the start of the next frame. This adds one frame of latency compared to
mouse hover, but avoids storing a retained widget tree.

Items participating in a multi-select list share a focus scope, allowing Shift+Arrow navigation to
extend range selections reliably within the list.

## Clipboard

Clipboard reads must return synchronously during a frame (for paste handling), so the core calls a
user-supplied `Clipboard` trait object registered via `Context::set_clipboard`. When no platform
clipboard is registered, copy and paste fall back to an in-memory buffer internal to the context.

## Error handling

- **Programmer errors** that depend purely on code structure (such as an empty label at the root of
  a window or calling table-cell methods outside a table) panic in debug builds with a descriptive
  message and recover gracefully in release builds.
- **Duplicate widget IDs** can depend on runtime data and therefore never panic. When
  `Config::highlight_id_conflicts` is enabled (the default in debug builds), hovering a colliding
  widget outlines all conflicting items and displays a diagnostic tooltip.
- **Fallible external operations** (such as loading font data) return `Result`.
- **Widget calls** never return `Result`.

## Debug inspection

`ui.debug_window(&mut open)` opens a tabbed inspector designed to incur zero overhead when closed:

- **Subsystem inspection:** Only the currently visible tab collects data; each module builds owned
  `debug::Entry` lines so the debug window can render live state without borrow conflicts.
- **ID and source lookup:** When the Items tab is open, the context records every ID generated in
  the frame alongside its scope and label. Triggering `ui.pick_item()` lets you click any widget; on
  the following frame, matching that ID captures a backtrace filtered to application frames. For
  every non-matching item, the check is a single ID comparison, active only while picking.
- **Event log:** `Context::set_log` filters which internal events (focus changes, activation,
  docking, etc.) are recorded; disabled categories perform no string formatting.
- **Draw-list inspector:** Copies the previous frame's draw data only while the draw inspector tab
  is open.

## Settings persistence

`Context::save_settings` and `Context::load_settings` serialize and restore window geometry,
collapsed state, table customizations, and dock layouts using an INI-like text format similar to
`imgui.ini`. The core only deals in strings; reading and writing files is up to the host.

`FrameOutput::save_settings` becomes `true` once after a short debounce window following user edits
(`Config::settings_save_delay`, default 5 s). Automatic layout adjustments (such as content fitting)
do not trigger a save. Setting `Config::settings_kept_days` automatically expires entries for
windows and tables that have not appeared within the configured window (useful for dynamic
document-named windows).

Applications can persist custom sections by registering a `SettingsHandler`.

## Threading

UI submission is single-threaded. `FrameOutput` is `Send` and `Clone`, allowing rendering to run on
a dedicated render thread. Background threads can wake an idle event loop via a clonable
`RepaintHandle` obtained from `Context::repaint_handle()`.
