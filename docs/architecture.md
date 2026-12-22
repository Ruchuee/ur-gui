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

Lower entries may use higher ones, never the reverse. The exception is `debug::Entry`: with it, each
part of the crate describes its own state for the debug window, so that its fields can stay private.

| Module | Contents | Upstream origin |
| --- | --- | --- |
| `math` | `Vec2`, `Rect`, `Color`, `Dir`, geometry, 26.6 fixed point | `ImVec2`, `ImRect`, `ImColor`, helpers |
| `id` | `Id`, hashing, `Storage`, the ID stack | ID STACK |
| `texture` | `TextureId`, texture data and update requests | Texture API |
| `text` | Fonts, shaping, rasterizing, atlas, text layout ([text.md](text.md)) | `ImFont*`, replaced almost entirely |
| `draw` | `Painter`, `DrawList`, tessellation, shadows, gradients, `DrawData` ([rendering.md](rendering.md)) | `imgui_draw.cpp` |
| `style` | `Style`, colors, style variables, themes | STYLING |
| `input` | Events, mouse and key state, shortcut routing | INPUTS |
| `anim` | Per-ID animation state | new |
| `context` | `Context`, `Ui`, configuration, frame lifecycle, repaint requests, settings persistence | MAIN CODE, SETTINGS |
| `scopes` | IDs, colors, style and fonts for the content of a closure | ID STACK, STYLING |
| `item` | Submitting items, the hovered, active and focused item | ITEM SUBMISSION, MAIN CODE |
| `window` | Windows, child windows, focus, z-order, scrolling | MAIN CODE, WINDOW FOCUS, SCROLLING |
| `layout` | Cursor, lines, groups, item sizes | LAYOUT |
| `widgets` | One submodule per widget family | `imgui_widgets.cpp` |
| `tables` | Tables | `imgui_tables.cpp` |
| `popup`, `nav`, `dragdrop`, `multiselect` | As named | matching sections |
| `docking` | Dock nodes, dock spaces | DOCKING |
| `viewport` | Viewports, monitors, platform window requests | VIEWPORTS |
| `debug` | The debug window, the log, where IDs and widgets come from, the interface as text | METRICS, DEBUG LOG, OTHER DEBUG TOOLS, LOGGING |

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
ctx.push_event(Event::MouseMove { pos });

// Once per frame:
ctx.set_display(size, scale);
let output: &FrameOutput = ctx.frame(|ui| build_ui(ui));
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

- draw data for the main viewport, and a list of the other viewports, each with its own,
- texture create, update and destroy requests,
- platform requests: the cursor shape, where text is being typed, a link to open, and
  whether it is time to save the settings,
- whether the UI wants mouse and keyboard input (so a host can route the rest
  to its own code),
- a repaint hint: now, after a delay, or only on the next input
  ([performance.md](performance.md)).

It belongs to the context, which reuses its buffers for the next frame. A renderer
on another thread gets a clone.

Hosts that cannot wrap a frame in one closure, such as an engine whose systems
each draw their own windows, use the split form: `ctx.begin_frame()`, then
`ctx.ui()` wherever something is added, then `ctx.end_frame()`, which returns the
`FrameOutput`. `Context::frame` is that wrapped in a call.

Time comes from the system's clock unless the host sets it with `ctx.set_time`.
Animations have a time of their own, which does not include the time spent asleep:
something that starts to move after an hour without a frame does not jump to its
end.

## The `Ui` handle

`Ui` holds the state of the interface: input, style, windows, items. The `Context`
owns it and only gives it out inside a frame, so with `Context::frame`, calling a
widget outside of one does not compile. (In the split form, `ctx.ui()` panics.)
Every scope closure receives the same `&mut Ui`. Builders such as `ui.window("x")`
borrow the `Ui` until they are shown. The conventions are in [api.md](api.md).

## Translating ImGui's data structures

ImGui's internals are a graph of raw pointers hanging off one large context
struct. The port keeps the algorithms and changes the shape of the data:

| Upstream | ur-gui |
| --- | --- |
| Pointers between windows, dock nodes, tables, viewports, tab bars | Typed indices (`WindowIdx`, `TableIdx`, ...) into arenas owned by the context. Dock nodes and tab bars come and go, and are referred to by ID. Windows are never freed, but one that is not shown for a minute gives back its buffers. |
| `ImGuiContext`, one struct with several hundred fields | `Ui` composed of per-subsystem state structs (`Input`, `Items`, `Windows`, `Animations`, ...). Internal functions take the pieces they need, so the borrow checker can see that they are disjoint. |
| `ImGuiWindowTempData` (`window->DC`) | `LayoutState`, per window. |
| Push/pop stacks (style, font, clip rect, item flags) | Local variables of the functions that take closures. Only IDs and windows need a stack: `Vec`s that keep their capacity across frames. |
| `ImGuiNextWindowData`, `ImGuiNextItemData` | Builders, which pass on what was set as an argument. |
| `ImGuiStorage` | `Storage`, a typed map from `Id` to a value. |
| `ImGuiDataType` plus `void*` | A sealed `Scalar` trait implemented for the integer and float types. |
| C callbacks with `void* user_data` | Closures. |
| Settings handlers (function pointer tables) | A `SettingsHandler` trait. |
| `ImVector`, `ImPool`, `ImChunkStream`, `ImSpan` | `Vec`, slabs, slices. |

Rules that hold throughout the core:

- No `unsafe` (`#![forbid(unsafe_code)]`).
- No `Rc`, no `RefCell`. Shared access is solved by indices and by splitting
  state, not by runtime borrow checks.
  One `Mutex` is there for the debug window: `ui.id` changes nothing, and writes down where an ID comes
  from if somebody wants to know.
- No heap allocation in a steady frame. Buffers live in the context and are
  reused. See [performance.md](performance.md).

## Coordinates and DPI

All API coordinates and sizes are in logical pixels, and positions count from the upper left
corner of the main viewport. Each viewport has a scale
factor. Layout happens in logical pixels; glyphs are rasterized at physical
size, and glyph quads and antialiasing fringes are aligned to the physical
pixel grid. A window dragged to a monitor with a different scale is laid out
the same and rasterized again at the new density.

Everything a layout consists of is a whole number of physical pixels: sizes from
the style are rounded at the start of a frame, and positions when they are
computed (`math::PixelGrid`). Upstream rounds to logical pixels, which puts edges
between two physical ones at a scale of, say, 1.25.

This replaces ImGui's mix of per-platform coordinate conventions,
`FontScaleDpi` and `ConfigDpiScaleFonts`.

## Windows of all kinds

Popups, menus, tooltips and child windows are windows like any other, with a `Role` that
says what is different about them. Three relations are kept apart, which are one or two in
upstream:

- the *parent*, together with which a window is drawn and brought to the front,
- the *opener*, inside of whose content it was begun; a click there does not close it,
- the *root*, the window at the top that it is a part of. A docked window is one by itself,
  since it has the focus and its shortcuts on its own. The *dock root* is the one that it is
  docked in, which is what is moved and brought to the front.

Open popups form a stack. `Popups::depth` is how many of them are being added to, so the
entry at that place is the one that `ui.popup` would show.

## Docking

A *node* is a place for windows. It has either windows, which are its tabs, or two other nodes
next to each other. The outermost node of such a tree is a dock space, or it is floating. A
floating node has a window of its own around it, except if there is only one window in it: that
one looks as if it was not docked at all.

Nodes are updated before the windows in them begin, at the start of the frame or where the dock
space is. This is also when the tabs are drawn. A window then finds out where it is: it takes
the place of its node, and leaves out its title bar. Since the node was there first, its
decorations and the backgrounds of the windows are drawn into two channels of the draw list of
the window around it, which are merged at the end of the frame.

Docking and undocking are requests that take effect at the start of the next frame, because the
nodes have to stay the same while windows are being added.

A window remembers its node by its ID when it is closed, and nodes stay when there is no window
in them, so that everything comes back to its place. Only when they are saved are those left out
that no window remembers. In debug builds, the nodes are checked after each frame.

## Viewports

A viewport is a window of the operating system. A window of ur-gui either is in the main one, or
in one that is there for it, along with its child windows, what is docked in it, and popups that
fit into it. Which one is decided when it begins, in two steps: before the layout, going by the last
frame, and once the size is known, since only then can it turn out not to fit.

Everything keeps counting from the main viewport, so hardly any code has to know about viewports.
What does depend on the viewport is the scale. A window in one with another scale has the style and
the font put on the pixels of that when it begins, and gets back the ones from before when it ends.
The scale of a viewport only changes between frames.

Viewports have IDs of their own. Upstream uses that of the window, and changes it when another
window takes over. That happens when windows are docked together or all but one are pulled out: the
window of the system stays, and with it the mouse button that is held in it.

What a platform has to do is in [backends.md](backends.md).

## Tables

A table that scrolls has a child window for its rows, any other one adds them to the window
that it is in. Everything about the columns is known when it begins, so the layout is complete
before the first row. The height of a row is only known at its end, which is when its
background is drawn, into a channel of the draw list below the content.

How wide the content of a column is comes from the last frame, like the size of a window that
fits its content. A table asks for another frame until that has settled.

Each column cuts off its content, but the draw calls do not add up: a column has a channel of
its own, and those whose content has stayed inside are merged at the end, with one clip
rectangle for all of them.

What the user has done with a table is kept in its state for as long as the application runs,
and only written out along with the settings. Columns are recognized by their names, so they
may be added, removed and moved between two versions of an application, or two frames.

## Keyboard navigation

A key becomes a request at the start of a frame, such as "the next item to the right".
While items are submitted, each one compares itself with the best answer so far, and the
start of the next frame moves the focus there. That takes a frame longer than the mouse, but
nothing has to remember where all the items are.

Items that take part in a selection share a *focus scope*. It tells whether a move stayed
within the list, which is what makes Shift with an arrow key select a range.

## Clipboard

The core asks a `Clipboard` that the application passes in with `Context::set_clipboard`,
because pasting needs the answer at once. Without one, copying works within the
application.

## Errors

- Programmer mistakes that depend on nothing but the code (an empty label at the
  root of a window, a table column call outside a table) panic in debug builds with
  a message that names the mistake. In release builds they are recovered from.
- Several widgets with the same ID may only happen with certain data, so they do not
  end the program. When the mouse is over one, all of them are outlined and a
  message says what to do. `Config::highlight_id_conflicts` controls this. It is on
  in debug builds.
- Operations that can fail for outside reasons, such as loading a font file,
  return `Result`.
- Widget calls never return `Result`.

## Finding out what is going on

`ui.debug_window(&mut open)` shows the state of everything. What it does not cost while it is closed
is what decided how it works:

- **State** is described when a tab is visible: each module turns its own into lines of text
  (`Entry`), which do not borrow anything, so the window can be drawn while looking at it.
- **Where a widget comes from.** An ID is a hash, and does not tell what it was made of. While the tab
  about items is visible, all IDs of a frame are written down along with their scope and the label or
  key. For the place in the source code, `ui.pick_item()` lets the user click a widget. In the next
  frame, the call stack is captured when that ID comes along, and what is not code of the application
  is left out. For all other items this takes one comparison, and only while something is wanted.
- **The log** has a line for what ur-gui decides: which window gets the focus, which item is in use,
  what is docked. `Context::set_log` chooses the kinds of events, and nothing is formatted for others.
- **What was drawn** is a copy of the last frame, made only while somebody looks at it.

## Settings persistence

The context saves and loads window positions, sizes, collapsed state, what the user has
done to the columns of tables, and how windows are docked, as text in the spirit of `imgui.ini`. The core
produces and consumes a string (`Context::save_settings`, `load_settings`); where
it is stored is up to the host. `FrameOutput::save_settings` tells when: some
seconds after the user has changed something. What a window does by itself, such as
fitting its content, is no reason to save. With `Config::settings_kept_days`, windows and tables that
have not been shown for so long are forgotten, which is for names that never come again.

The application adds sections of its own with a `SettingsHandler`.

## Threading

Building the UI is single-threaded. `FrameOutput` is `Send` and can be cloned,
so rendering may run on another thread. Requesting a
repaint from another thread goes through a clonable `RepaintHandle`.
