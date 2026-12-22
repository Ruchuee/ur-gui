# Public API guide

An overview of ur-gui's API conventions, widget patterns, and how Dear ImGui calls map to ur-gui.

## Scoped closures

Every Dear ImGui `Begin*`/`End*` and `Push*`/`Pop*` pair is a closure-scoped call in ur-gui.
Scopes cannot be left open, closed out of order, or skipped by an early `return`.

```rust
ui.window("Settings").default_size([400.0, 300.0]).show(|ui| {
    ui.tree_node("Advanced", |ui| {
        ui.slider("Scale", &mut scale, 0.5..=2.0);
    });
});
```

- Containers that commonly take configuration return a builder finalized with `.show(|ui| ...)`:
  `window`, `child`, `table`, `popup`, `modal`, `combo`, `menu`, `tab_bar`, `tab`, `list_box`.
- Simpler scopes take the closure directly: `tree_node`, `collapsing_header`, `group`, `tooltip`,
  `menu_bar`, `disabled`. (`TreeNode` is available as a builder when extra flags are needed.)
- `.show(...)` returns `Option<R>`, where `R` is the closure's return value. It returns `None` when
  the body was skipped (a collapsed window, closed tree node, or inactive tab). Unlike ImGui, there
  is no cleanup call required either way.
- Temporary state pushes use `with_*`: `ui.with_id(key, |ui| ...)`,
  `ui.with_color(Col::Text, color, |ui| ...)`, `ui.with_style(StyleVar::FramePadding(p), |ui| ...)`,
  `ui.with_font(font, size, |ui| ...)`, `ui.with_bold(|ui| ...)`, `ui.with_item_width(w, |ui| ...)`.

## Window options

User-modifiable window properties have separate default, unconditional, and conditional setters:

```rust
// Initial size on first appearance; user resizing and saved settings take precedence afterwards.
ui.window("Settings").default_size([400.0, 300.0]).show(|ui| ...);

// Forced to 400x300 every frame.
ui.window("HUD").size([400.0, 300.0]).show(|ui| ...);

// Applied under a specific condition (here, whenever the window appears).
ui.window("Dialog").size_when(Cond::Appearing, [400.0, 300.0]).show(|ui| ...);
```

`default_pos` / `pos` / `pos_when` and `default_collapsed` / `collapsed_when` follow the same
pattern.

Global UI behavior lives in `Config`. Two defaults intentionally differ from Dear ImGui: windows
drag only by their title bar (`move_windows_from_anywhere = false`), and mouse-wheel scrolling is
smoothed (`smooth_scrolling = true`; touchpad pixel scrolling always tracks fingers 1:1).

## Leaf widgets

Widgets without children are single method calls returning `true` when activated or changed:

```rust
if ui.button("Save") {
    save();
}
ui.checkbox("Enabled", &mut enabled);
ui.slider("Scale", &mut scale, 0.5..=2.0);
ui.input_text("Name", &mut name);
```

For additional options, use the widget's builder type directly; the convenience method on `Ui` simply
calls the builder with defaults:

```rust
Button::new("Save").size([80.0, 0.0]).show(ui);
Slider::new("Scale", &mut scale, 0.5..=2.0)
    .format("%.2f")
    .logarithmic()
    .show(ui);
```

Builders are marked `#[must_use]`, so constructing one without calling `.show(...)` triggers a
compiler warning.

Application state is passed by `&mut`, as in ImGui. Closeable windows take `.open(&mut show_window)`:
when `false`, the window is skipped; clicking its close button sets it to `false`.

## Values and text input

```rust
ui.slider("Scale", &mut scale, 0.5..=2.0);
ui.drag("Position", &mut [x, y, z]);
ui.input_number("Count", &mut count);     // `ui.input()` accesses mouse/keyboard state
ui.input_text("Name", &mut name);         // returns true when edited

let search = InputText::new("Search", &mut query).hint("Type here").show(ui);
if search.submitted {
    find(&query);
}
```

By default, `input_text` mutates the `String` live on every keystroke, while `input_number` commits
changes on deactivation or Enter (configurable via `ItemFlags::NO_LIVE_EDIT` and
`ItemFlags::LIVE_EDIT_NUMBERS`). Text-editing callbacks are borrowed closures receiving a
`TextEditor`:

```rust
InputText::new("Command", &mut command)
    .on_tab(&mut |edit| complete(edit))
    .on_history(&mut |edit, dir| browse_history(edit, dir))
    .filter(&|c| (c != ' ').then_some(c))
    .show(ui);
```

## Combo boxes and list boxes

```rust
// Arbitrary value type via a closure:
ui.combo("Quality", quality.name()).show(|ui| {
    for option in Quality::ALL {
        ui.selectable_value(option.name(), &mut quality, option);
    }
});

// Slice-backed index selection:
ui.combo_index("Mode", &mut index, &["Fill", "Fit", "Stretch"]);
ui.list_box_index("Fruit", &mut index, &fruits, 5);
```

## Popups, menus, and tooltips

Popups are opened by name and submitted while open. Because popup names are scoped by the active ID
stack, `open_popup` and `popup`/`modal` must share the same ID scope.

```rust
if ui.button("Delete") {
    ui.open_popup("Confirm delete");
}
ui.modal("Confirm delete").auto_resize().show(|ui| {
    ui.text("This cannot be undone.");
    if ui.button("OK") {
        delete();
        ui.close_popup();
    }
    ui.same_line();
    if ui.button("Cancel") {
        ui.close_popup();
    }
    ui.set_default_focus();
});

ui.selectable(&file.name, false);
ui.item_tooltip("Right-click for options");
ui.item_context_menu(|ui| {
    if ui.menu_item("Rename") { /* ... */ }
});

ui.window("Editor").menu_bar().show(|ui| {
    ui.menu_bar(|ui| {
        ui.menu("File").show(|ui| {
            let save = Modifiers::COMMAND + Key::S;
            if MenuItem::new("Save").shortcut(save).show(ui) { /* ... */ }
        });
    });
});
```

Setting `.shortcut(...)` on a `MenuItem` only displays the shortcut label. Handle the actual key
chord with `ui.shortcut(...)` so it triggers even when the menu is closed.

## Drag and drop

Drag payloads are strongly typed Rust values (`T: Any + Send`). Drop targets match by concrete type:

```rust
for i in 0..tasks.len() {
    ui.button(&tasks[i].name);
    ui.drag_source(|ui| {
        ui.text(&tasks[i].name); // preview tooltip drawn next to the cursor
        Dragged(i)
    });
    if let Some(Dragged(from)) = ui.drop_target() {
        tasks.swap(from, i);
    }
}
```

Use `ui.external_drag_source` to start drags originating from outside ur-gui (for example, OS file
drops).

## Lists

`ui.clipper(count)` computes the visible row range for large lists of uniform-height items.
`ui.multi_select(count)` manages multi-item selection via clicks, box selection, and keyboard
navigation. Selection state can be stored in `Selection`, `Vec<bool>`, or any custom
`SelectionStorage`.

```rust
ui.multi_select(files.len()).box_select().show(&mut selection, |ui, selection| {
    let mut clipper = ui.clipper(files.len());
    while let Some(range) = clipper.step(ui) {
        for i in range {
            Selectable::new(&files[i].name)
                .selected(selection.contains(i))
                .selection_index(i)
                .show(ui);
        }
    }
});
```

Unlike Dear ImGui's multi-select API, selection updates are applied directly to `selection`; there
are no pre- or post-loop request batches to process manually.

## Tables

Columns are specified up front as a count, slice of names, or slice of `Column` builders. Cell
submission advances across columns and wraps automatically to a new row after the last column:

```rust
ui.table("Files", &[
    Column::new("Name").stretch(1.0),
    Column::new("Size").fixed(80.0).align_right().default_sort(),
    Column::new("Kind").hidden(),
])
.resizable()
.reorderable()
.hideable()
.sortable()
.borders()
.headers()
.show(|ui| {
    if let Some(sort) = ui.table_sort_changed() {
        files.sort_by(|a, b| sort.compare(|column| match column {
            0 => a.name.cmp(&b.name),
            1 => a.size.cmp(&b.size),
            _ => a.kind.cmp(&b.kind),
        }));
    }
    for file in &files {
        ui.next_column();
        ui.text(&file.name);
        ui.next_column();
        ui.text_fmt(format_args!("{}", file.size));
        ui.next_column();
        ui.text(file.kind.name());
    }
});
```

- Sorting is application-driven: `ui.table_sort_changed()` returns the active sort spec only when it
  changes; `ui.table_sort()` returns it unconditionally.
- Non-scrolling tables grow to fit their rows. Calling `.scroll_y(...)` gives the table a scrollable
  body with a frozen header row by default; `.freeze_columns(...)` and `.freeze_rows(...)` freeze
  additional columns or rows.
- Columns divide available width equally unless configured individually or via `Table::sizing`.
- A [`clipper`](#lists) inside a table operates on rows.
- `SelectableFlags::SPAN_ALL_COLUMNS` and `TreeNodeFlags::SPAN_ALL_COLUMNS` make full rows
  interactive, and combine cleanly with `multi_select`.
- Use `next_header_row` and `table_header` for custom header widgets, and `Table::context_menu` to
  add items to the header's right-click menu.

## Docking

Any window can be dragged onto another to dock as a tab or split, with no extra application code.
Opt individual windows out with `.dockable(false)`, or disable docking globally via
`Config::docking`.

To provide a dedicated layout region, create a dock space:

```rust
ui.main_dock_space() // fills the viewport behind windows, below any main menu bar
    .default_layout(|dock| {
        let left = dock.split(Dir::Left, 0.2);
        let bottom = dock.split(Dir::Down, 0.3);
        dock.add(left, "Files");
        dock.add(bottom, "Log");
        dock.add(bottom, "Console"); // added as a second tab
        dock.add(dock.center(), "Editor");
    })
    .reset(reset_requested)
    .show();

ui.window("Files").show(|ui| ...); // submitted normally regardless of dock location
```

- `ui.dock_space(name)` embeds a dock space inside an existing window. Submit it before the windows
  that dock into it.
- `.default_layout(...)` applies only once (or when `.reset(true)` is passed); subsequent user
  arrangements persist in settings.
- The center node remains even when empty and absorbs resize changes. Enabling
  `.pass_through_center()` makes an empty center transparent to both rendering and mouse input so
  underlying scene content remains visible and interactive.
- A dock space inside a collapsed window retains its docked children. When a dock space lives inside
  an inactive tab, call `.keep()` instead of `.show()` to preserve its layout.
- `.show()` returns the dock space `Id`. Use `.default_dock(id)` or `.dock(id)` on a window builder
  to assign a window programmatically, and `ui.window_dock_id()` to query the current window's dock
  node.
- Windows with different `WindowClass` values will not dock together.
- `DockFlags` restrict splits, tabs, or user changes on a dock space.
- `ui.dock_tab_bar(id, ...)` appends custom widgets to a dock node's tab bar.

## Multi-viewport

When supported by the platform backend and application, dragging a window outside the main OS window
automatically promotes it into its own OS window. No changes to widget or window code are needed.
Disable it globally with `Config::viewports = false`.

With `ur-gui-winit`, call `Platform::enable_viewports` once during initialization, call
`Platform::show_viewports` each frame, and render `FrameOutput::viewports` using the renderer
backend's viewport helper (`ViewportSurfaces` or `ViewportSwapchains`).

- Coordinates are always relative to the main viewport's top-left corner; windows outside the main
  viewport simply have negative coordinates or coordinates beyond `ui.display_size()`.
- `.viewport(ViewportId::MAIN)` pins a window inside the main viewport.
- `WindowClass::own_viewport()` gives a window its own OS viewport even while positioned over the
  main window.
- Query viewports with `ui.viewport()` (current window), `ui.main_viewport()`, and `ui.viewports()`.

## Querying the last item

`ui.item()` returns a copy of the state for the most recently submitted item (hovered, active,
focused, clicked, edited, deactivated, bounding rect), replacing ImGui's `IsItem*` and
`GetItemRect*` functions. For hover checks with flags (delays, blocked-by-popup overrides, etc.),
use `ui.item_hovered(flags)`.

```rust
ui.button("Delete");
if ui.item().hovered() {
    ui.tooltip(|ui| ui.text("Cannot be undone"));
}
```

## Generic numeric widgets

`ui.slider`, `ui.drag`, and `ui.input_number` are each a single generic method over `ScalarValue`,
which covers all sealed `Scalar` primitives (`i8`..`u64`, `f32`, `f64`) as well as fixed-size arrays
of scalars. This replaces ImGui's `SliderFloat`, `SliderInt`, `SliderFloat3`, `SliderScalarN`, and
related families. Value bounds use standard Rust ranges (`0.0..=1.0`).

## IDs

Widget IDs follow Dear ImGui's hashing conventions: each widget combines its label with the active
ID stack.

- `"Label##suffix"` displays `Label` and hashes the full string.
- `"Label###stable"` displays `Label` and hashes only `stable`, letting the visible text change
  without losing widget state.
- `ui.with_id(key, |ui| ...)` pushes any `Hash` value onto the ID stack (essential inside loops).
- `ui.id(label)` computes the `Id` a widget would receive in the current scope.

`Id` is a 32-bit value using ur-gui's own hash function (numeric ID values do not match C++ ImGui).
In debug builds, hovering over a widget involved in an ID collision outlines all colliding widgets
and shows a diagnostic overlay.

## Strings and formatting

- Labels and text take `&str`; no NUL termination is required.
- Use `ui.text("...")` for plain strings and `ui.text_fmt(format_args!("{n} items"))` for dynamic
  formatting. `text_fmt` writes into a reusable scratch buffer on `Context`, avoiding per-frame heap
  allocations.
- Numeric display formats on sliders, drags, and number inputs keep ImGui's `printf` subset
  (`"%.3f"`, `"%d ms"`), parsed by ur-gui. It is concise, familiar, and integrates with typed-value
  parsing.

## Debugging and inspection

```rust
if ui.input().is_key_pressed(Key::F12) {
    show_debug = !show_debug;
}
ui.debug_window(&mut show_debug);
```

- `ui.pick_item()` enters picker mode so the next click inspects that widget's ID stack and source
  location in the debug window.
- `ui.flash_color(col)` briefly flashes a `Col` entry everywhere it is rendered.
- `ui.explain_text(text)` displays codepoints, UTF-8 bytes, shaped glyphs, and resolved fonts for a
  string.
- `ctx.set_log(LogEvents::USUAL, true)` logs internal UI events to stderr.
- `ur_gui_demo::StyleEditor` provides an interactive theme editor with Rust code export.

## Controlling windows by name

Most window properties live on the window builder, but you can also manipulate another window by
name from elsewhere: `ui.focus_window(name)`, `ui.move_window(name, pos)`,
`ui.resize_window(name, size)`, and `ui.collapse_window(name, collapsed)`. Call `ui.clear_focus()`
to return keyboard focus to the host application.

## Common types

- **Flags** use `bitflags` (e.g., `WindowFlags::NO_RESIZE | WindowFlags::NO_MOVE`). Frequently used
  flags also have builder methods (e.g., `.resizable(false)`).
- **Closed enumerations** are Rust enums: `Col`, `Key`, `MouseButton`, `Dir`, `Cond`, `MouseCursor`.
- **`StyleVar`** is a data-carrying enum (`StyleVar::WindowPadding(Vec2)`, `StyleVar::Alpha(f32)`),
  preventing type mismatches at compile time.
- **`Color`** stores four `f32` channels with straight alpha for both styling and drawing, packed to
  8 bits per channel when writing vertices.
- **`Vec2`, `Rect`, and `Color`** are ur-gui's own types. APIs accept `impl Into<Vec2>` (implemented
  for `[f32; 2]` and `(f32, f32)`). Enable the optional `mint` feature for interop with external
  math crates (`glam`, `nalgebra`, `cgmath`, etc.).
- **Callbacks** are borrowed closures (`InputText::new(...).on_edit(&mut |edit| ...)`).

## Dear ImGui to ur-gui mapping

Names generally match Dear ImGui in `snake_case` without prefixes, and `SetNext*` functions become
builder methods on the item or window they configure.

| Dear ImGui | ur-gui |
| --- | --- |
| `Begin` / `End` | `ui.window(name).show(...)` |
| `BeginChild` / `EndChild` | `ui.child(id).show(...)` |
| `BeginPopupModal` / `EndPopup` | `ui.modal(name).show(...)` |
| `BeginTabBar` / `BeginTabItem` | `ui.tab_bar(id).show(...)`, `ui.tab(label).show(...)` |
| `OpenPopup`, `CloseCurrentPopup` | `ui.open_popup(name)`, `ui.close_popup()` |
| `BeginPopupContextItem`, `BeginPopupContextWindow` | `ui.item_context_menu(...)`, `ui.window_context_menu(...)` |
| `BeginMainMenuBar`, `BeginMenu`, `MenuItem` | `ui.main_menu_bar(...)`, `ui.menu(label).show(...)`, `ui.menu_item(label)` |
| `BeginDragDropSource`, `SetDragDropPayload` | `ui.drag_source(...)` |
| `BeginDragDropTarget`, `AcceptDragDropPayload` | `ui.drop_target::<T>()` |
| `BeginMultiSelect` | `ui.multi_select(count).show(...)` |
| `BeginTable`, `TableSetupColumn`, `TableSetupScrollFreeze`, `TableHeadersRow` | `ui.table(name, columns)` with `Column`, `.freeze_columns(...)`, `.headers()`, `.show(...)` |
| `TableNextRow`, `TableNextColumn`, `TableSetColumnIndex` | `ui.next_row()`, `ui.next_column()`, `ui.set_column(i)` |
| `TableGetSortSpecs` | `ui.table_sort_changed()`, `ui.table_sort()` |
| `TableSetBgColor` | `ui.set_row_color(...)`, `ui.tint_row(...)`, `ui.set_cell_color(...)` |
| `TableGetColumnFlags`, `TableGetHoveredColumn` | `ui.table_column(i)`, `ui.hovered_table_column()` |
| `ImGuiListClipper`, `ImGuiTextFilter` | `ui.clipper(count)`, `TextFilter` |
| `DockSpaceOverViewport`, `DockSpace` | `ui.main_dock_space()`, `ui.dock_space(name)` |
| `DockBuilderSplitNode`, `DockBuilderDockWindow` | `.default_layout(...)` with `split` and `add` |
| `DockBuilderCopyDockSpace` | `ui.copy_dock_space(from, to, windows)` |
| `SetNextWindowDockID`, `GetWindowDockID` | `.default_dock(id)`, `.dock(id)`, `ui.window_dock_id()` |
| `GetMainViewport`, `GetWindowViewport` | `ui.main_viewport()`, `ui.viewport()` |
| `SetNextWindowViewport` | `.viewport(id)` |
| `ConfigViewportsNoAutoMerge`, `ImGuiViewportFlags_NoAutoMerge` | `Config::viewports_merge`, `WindowClass::own_viewport()` |
| `UpdatePlatformWindows`, `RenderPlatformWindowsDefault` | `FrameOutput::viewports`, handled by backends |
| `SetNextWindowClass` | `.class(WindowClass::new(name))` |
| `ImGuiDockNodeFlags_KeepAliveOnly` | `ui.dock_space(name).keep()` |
| `SetKeyboardFocusHere`, `SetItemDefaultFocus` | `ui.focus_next_item()`, `ui.set_default_focus()` |
| `SetItemTooltip`, `SetTooltip` | `ui.item_tooltip(text)`, `ui.tooltip(...)` |
| `LogToClipboard` and related | `ui.capture_text(enabled, ...)` |
| `TreeNode` / `TreePop` | `ui.tree_node(label, ...)` |
| `PushID` / `PopID` | `ui.with_id(key, ...)` |
| `PushItemWidth`, `PushTextWrapPos`, `PushItemFlag`, `BeginDisabled` | `ui.with_item_width`, `ui.with_text_wrap`, `ui.with_item_flags`, `ui.disabled` |
| `SameLine`, `Separator`, `Spacing` | `ui.same_line()`, `ui.separator()`, `ui.spacing()` |
| `SliderFloat`, `DragInt`, `InputDouble` | `ui.slider`, `ui.drag`, `ui.input_number` |
| `IsItemHovered` | `ui.item().hovered()` |
| `IsWindowHovered`, `IsWindowFocused` | `ui.is_window_hovered()`, `ui.is_window_focused()` |
| `SetNextWindowPos`, `SetNextWindowSize` | `.default_pos(...)`, `.pos(...)`, `.default_size(...)`, `.size(...)` |
| `GetCursorScreenPos`, `GetContentRegionAvail` | `ui.cursor_pos()`, `ui.available_size()` |
| `IsMouseClicked`, `IsKeyPressed`, ... | methods on `ui.input()` |
| `Shortcut` | `ui.shortcut(Modifiers::COMMAND + Key::S)` |
| `SetItemKeyOwner` | `ui.claim_key(key)` |
| `GetItemClickedCountWithSingleClickDelay` | `ui.delayed_click_count(button)` |
| `SetNextFrameWantCaptureMouse` | `ui.set_wants_mouse(wanted)` |
| `SetWindowFocus(name)`, `SetWindowPos(name)`, ... | `ui.focus_window(name)`, `ui.move_window(name, pos)`, ... |
| `GetStateStorage` | `ui.state::<T>(id)` |
| `SetNextItemStorageID`, `TreeNodeGetOpen` | `TreeNode::open_id(id)`, `ui.is_tree_node_open(label)` |
| `GetMousePosOnOpeningCurrentPopup` | `ui.popup_mouse_pos()` |
| `ShowMetricsWindow`, `ShowDebugLogWindow`, `ShowIDStackToolWindow` | `ui.debug_window(&mut open)` |
| `DebugStartItemPicker`, `DebugFlashStyleColor`, `DebugTextEncoding` | `ui.pick_item()`, `ui.flash_color(col)`, `ui.explain_text(text)` |
| `ShowStyleEditor`, `ShowUserGuide` | `ur_gui_demo::StyleEditor`, `ur_gui_demo::user_guide` |
| `GetWindowDrawList` | `ui.draw_list()` |

## Custom widgets

The primitives used by built-in widgets (item sizing, submission, hit testing, button behavior, and
draw lists) are public and documented, serving as a supported equivalent to `imgui_internal.h`. See
the rustdoc on `Ui::button_behavior` for a complete custom widget example.

The standard pattern is:

1. Return early if `ui.is_skipping()`.
2. Compute the bounding rectangle from `ui.cursor_pos()`.
3. Call `ui.item_size(...)` and `ui.item_add(...)`.
4. Emit geometry only when `item_add` reports the item is visible.

Internal widget state that the caller does not need to own (such as scroll offsets) can be stored
via `ui.state::<T>(id)`.

Items on the same horizontal line align by **text baseline**: pass the baseline offset from the top
of the widget to `item_size`. Upstream aligns top edges instead, which misaligns mixed font sizes.

## Animation

`ui.animate(id, target, 0.2)` smoothly interpolates toward `target` over 0.2 seconds and
automatically schedules repaint frames until it settles. On the first frame an ID is seen, it
returns `target` immediately so newly opened windows do not animate in from zero. Pass a
`Transition` instead of a bare duration to specify easing.

`ui.button_color` selects and smoothly interpolates hover/active colors for button-like custom
widgets. See [rendering.md](rendering.md) for the animations used by built-in widgets.

## Custom drawing

`ui.draw_list()` returns a `Painter` for the current window. `ui.background_draw_list()` and
`ui.foreground_draw_list()` draw behind and in front of all windows in the active viewport. See
[rendering.md](rendering.md) for the drawing API.
