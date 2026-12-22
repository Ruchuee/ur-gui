# Public API conventions

These rules apply to every widget, so the API stays predictable as the port
grows. Per-feature APIs are specified when their
milestone starts, within these rules.

## Scopes are closures

Anything ImGui opens with `Begin*`/`Push*` and closes with `End*`/`Pop*` takes a
closure. The closing call cannot be forgotten, misordered or skipped by an early
return.

```rust
ui.window("Settings").default_size([400.0, 300.0]).show(|ui| {
    ui.tree_node("Advanced", |ui| {
        ui.slider("Scale", &mut scale, 0.5..=2.0);
    });
});
```

- Scopes that usually need options return a builder that ends in
  `.show(|ui| ...)`: `window`, `child`, `table`, `popup`, `modal`, `combo`,
  `menu`, `tab_bar`, `tab`, `list_box`.
- Scopes with nothing to configure take the closure directly: `tree_node`,
  `collapsing_header`, `group`, `tooltip`, `menu_bar`, `disabled`. `TreeNode` is the
  builder behind the first two.
- `show` returns `Option<R>` where `R` is the closure's return value. It is
  `None` when the content was skipped: a collapsed window, a closed tree node, a
  tab that is not selected. Unlike ImGui there is nothing to call afterwards
  either way.
- Push/pop pairs become `with_*`: `ui.with_id(key, |ui| ...)`,
  `ui.with_color(Col::Text, color, |ui| ...)`,
  `ui.with_style(StyleVar::FramePadding(p), |ui| ...)`,
  `ui.with_font(font, size, |ui| ...)`, `ui.with_bold(|ui| ...)`,
  `ui.with_item_width(w, |ui| ...)`.

## Window options

What the user can change has two setters:

```rust
// Starts at 400x300. After that, what the user did and what was saved counts.
ui.window("Settings").default_size([400.0, 300.0]).show(|ui| ...);
// Always 400x300.
ui.window("HUD").size([400.0, 300.0]).show(|ui| ...);
// Under another condition, here each time the window opens.
ui.window("Dialog").size_when(Cond::Appearing, [400.0, 300.0]).show(|ui| ...);
```

`default_pos`, `pos` and `pos_when` work the same way, as do `default_collapsed` and
`collapsed_when`.

How the interface as a whole behaves is in `Config`. Its defaults differ from
ImGui's in two places: windows are only moved by their title bar
(`move_windows_from_anywhere`), and the mouse wheel scrolls smoothly
(`smooth_scrolling`). Touchpads move the content exactly as far as the fingers.

## Leaf widgets

A widget with no children is one call that returns what ImGui returns: `true`
when it was clicked or its value changed.

```rust
if ui.button("Save") { save(); }
ui.checkbox("Enabled", &mut enabled);
ui.slider("Scale", &mut scale, 0.5..=2.0);
ui.input_text("Name", &mut name);
```

Options go through the widget's builder type; the short method is the builder
with defaults.

```rust
Button::new("Save").size([80.0, 0.0]).show(ui);
Slider::new("Scale", &mut scale, 0.5..=2.0).format("%.2f").logarithmic().show(ui);
```

Builders are `#[must_use]`, so one that is never shown is a compiler warning.

State lives in the application and is passed by `&mut`, as in ImGui. Open/close
state is an option on the builder: `.open(&mut show_settings)` adds a close button,
and does not show the window while the value is false.

## Values and text

```rust
ui.slider("Scale", &mut scale, 0.5..=2.0);
ui.drag("Position", &mut [x, y, z]);
ui.input_number("Count", &mut count);          // `ui.input()` is the mouse and the keyboard
ui.input_text("Name", &mut name);              // true when the text has changed

let search = InputText::new("Search", &mut query).hint("Type here").show(ui);
if search.submitted { find(&query); }          // Enter
```

`input_text` changes the `String` while the user is typing, and `input_number` changes the
number when they are done, unless `ItemFlags::NO_LIVE_EDIT` or `LIVE_EDIT_NUMBERS` say
otherwise. Callbacks are closures that get a `TextEditor`:

```rust
InputText::new("Command", &mut command)
    .on_tab(&mut |edit| complete(edit))
    .on_history(&mut |edit, dir| go_through_history(edit, dir))
    .filter(&|c| (c != ' ').then_some(c))
    .show(ui);
```

## Choosing

```rust
// Any value, with a closure that shows the choices.
ui.combo("Quality", quality.name()).show(|ui| {
    for option in Quality::ALL {
        ui.selectable_value(option.name(), &mut quality, option);
    }
});
// An index into a list.
ui.combo_index("Mode", &mut index, &["Fill", "Fit", "Stretch"]);
ui.list_box_index("Fruit", &mut index, &fruits, 5);
```

## Popups, menus and tooltips

A popup is opened by name and shown for as long as it is open. The name is part of the ID
stack, so both have to happen in the same place.

```rust
if ui.button("Delete") { ui.open_popup("Sure?"); }
ui.modal("Sure?").auto_resize().show(|ui| {
    ui.text("This cannot be undone.");
    if ui.button("OK") { delete(); ui.close_popup(); }
    ui.same_line();
    if ui.button("Cancel") { ui.close_popup(); }
    ui.set_default_focus();
});

ui.selectable(&file.name, false);
ui.item_tooltip("Right-click for more");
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

The shortcut of a menu item is only shown. `ui.shortcut` reacts to it, since the menu is
not open most of the time.

## Drag and drop

What is dragged is a value of any type. A target takes the type it asks for:

```rust
for i in 0..tasks.len() {
    ui.button(&tasks[i].name);
    ui.drag_source(|ui| {
        ui.text(&tasks[i].name); // what is seen next to the mouse
        Dragged(i)
    });
    if let Some(Dragged(from)) = ui.drop_target() { tasks.swap(from, i); }
}
```

`external_drag_source` is for something that comes from another application.

## Lists

`ui.clipper(count)` says which of many items of equal height are in sight.
`ui.multi_select(count)` lets the user choose several, with clicks, a box, or the keyboard.
Items are told apart by their index. The choice is kept in a `Selection`, a `Vec<bool>`, or
anything else that implements `SelectionStorage`.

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

Unlike in ImGui there are no requests to apply before and after the loop.

## Tables

The columns are an argument: a number, a list of names, or a list of `Column` with options.
The content goes from cell to cell, and a new row starts by itself after the last column.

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

- The table only says what to sort by. `table_sort_changed` returns that when it is time to
  sort, `table_sort` at any time.
- Without scrolling, a table is as high as its rows. With `scroll_y` it has a height, and the
  header stays at the top. `freeze_columns` and `freeze_rows` keep more in place.
- Columns share the width equally, unless they say something else or
  `Table::sizing` does. What the user can change starts out with that.
- A [`clipper`](#lists) in a table goes by rows.
- `SelectableFlags::SPAN_ALL_COLUMNS` and `TreeNodeFlags::SPAN_ALL_COLUMNS` make all of a row
  react. Along with `multi_select`, that is a list with columns.
- `next_header_row` and `table_header` are for a header with other widgets in it, and
  `Table::context_menu` adds to the menu that the right mouse button opens there.

## Docking

Any window can be dropped on another one, to share its place as a tab or to lie next to it.
That needs no code. `.dockable(false)` excludes a window, and `Config::docking` turns it off
for all.

A *dock space* is a place for windows that the application provides:

```rust
ui.main_dock_space()                 // behind all windows, below the main menu bar
    .default_layout(|dock| {
        let left = dock.split(Dir::Left, 0.2);
        let bottom = dock.split(Dir::Down, 0.3);
        dock.add(left, "Files");
        dock.add(bottom, "Log");
        dock.add(bottom, "Console"); // a second tab
        dock.add(dock.center(), "Editor");
    })
    .reset(reset_was_chosen)
    .show();

ui.window("Files").show(|ui| ...);   // shown as always, wherever it is docked
```

- `ui.dock_space(name)` is the same as a part of a window. It has to come before the windows
  that are docked in it.
- The layout is only for the first time. After that it is what the user has made of it, which
  is part of the settings.
- The *center* is there even if it is empty, and is what gets larger with the dock space.
  With `pass_through_center` one can see and click through it, to what the application draws
  itself.
- A dock space whose window is collapsed keeps its windows. In a tab that is not selected,
  call `keep` instead of `show`.
- `show` returns an ID. `.default_dock(id)` puts a window there the first time it is shown,
  and `.dock(id)` always. `ui.window_dock_id()` tells where a window is, to open another one
  next to it.
- Windows of different `WindowClass`es do not go together.
- `DockFlags` limit what the user can do.
- `ui.dock_tab_bar(id, ...)` adds buttons to the tabs.

## Windows outside of the application's window

Where the platform and the application support it, a window that is dragged out of the
application's window gets one of the system. No code for the windows has to change, and
`Config::viewports` turns it off. With `ur-gui-winit`, the application calls
`Platform::enable_viewports` once and `Platform::show_viewports` in each frame, and draws
`FrameOutput::viewports` with what its renderer has for that.

- Positions always count from the upper left corner of the application's window. Outside of it, they
  are negative or larger than `ui.display_size()`.
- `.viewport(ViewportId::MAIN)` keeps a window inside.
- `WindowClass::own_viewport()` gives a window one of the system even if it is inside.
- `ui.viewport()` describes the one that the current window is in, `ui.main_viewport()` the
  application's, and `ui.viewports()` all of them.

## Querying the last item

`ui.item()` returns the state of the most recently submitted item: hovered,
active, focused, clicked, edited, deactivated, its rectangle. It replaces the
`IsItem*` and `GetItemRect*` families. The result is a copy, so it can be kept while
other widgets are added. Whether the mouse is over an item for long enough, or
even though something is in the way, is a question for `ui.item_hovered(flags)`.

```rust
ui.button("Delete");
if ui.item().hovered() {
    ui.tooltip(|ui| ui.text("Cannot be undone"));
}
```

## Values are generic

One `slider`, `drag` and `input_number` each, generic over a sealed `Scalar` trait
(`i8` to `u64`, `f32`, `f64`) and over fixed-size arrays of scalars. This
replaces `SliderFloat`, `SliderInt`, `SliderFloat3`, `SliderScalarN` and the
rest of that family. Ranges are Rust ranges.

## IDs

IDs work as in ImGui: each widget hashes its label together with the ID stack
of the scopes around it.

- `"Label##suffix"` shows `Label` and hashes the whole string.
- `"Label###stable"` shows `Label` and hashes only `stable`, so the label can
  change without the widget losing its state.
- `ui.with_id(key, |ui| ...)` pushes any `Hash` value. Use it in loops.
- `ui.id(label)` tells what ID a widget would have.

`Id` is a 32-bit value. The hash function is ur-gui's own, so ID values do not
match C++ ImGui's. In debug builds, items that end up with the same ID are
outlined when the mouse is over one of them, along with a message.

## Strings

- Labels and text are `&str`. Nothing needs to be NUL-terminated.
- `ui.text("literal")` for plain strings. `ui.text_fmt(format_args!("{n} items"))`
  formats into a buffer owned by the context, so formatting text every frame
  does not allocate.
- Numeric display formats on sliders, drags and inputs keep ImGui's `printf`
  subset (`"%.3f"`, `"%d ms"`), parsed by ur-gui. It is compact, well known,
  and is what parsing typed-in values depends on.

## Finding mistakes

```rust
if ui.input().is_key_pressed(Key::F12) { shows_debug = !shows_debug; }
ui.debug_window(&mut shows_debug);
```

- `ui.pick_item()` lets the next click choose a widget. The debug window then shows the lines of code
  that make it.
- `ui.flash_color(col)` lets a color of the style blink where it is used.
- `ui.explain_text(text)` shows the characters, bytes, glyphs and fonts of a text.
- `ctx.set_log(LogEvents::USUAL, true)` writes what happens to the terminal.
- `ur_gui_demo::StyleEditor` changes a style and writes it down as code.

## Changing other windows

Options of a window are part of its builder. From somewhere else, it is found by its name:
`ui.focus_window(name)`, `ui.move_window`, `ui.resize_window`, `ui.collapse_window`. `ui.clear_focus()`
gives the keyboard back to the application.

## Types

- Flags are `bitflags` types: `WindowFlags::NO_RESIZE | WindowFlags::NO_MOVE`.
  Common flags also have builder methods (`.resizable(false)`).
- Closed sets are enums: `Col`, `Key`, `MouseButton`, `Dir`, `Cond`,
  `MouseCursor`.
- `StyleVar` carries its value, so a variable cannot be pushed with the wrong
  type: `StyleVar::WindowPadding(Vec2)`, `StyleVar::Alpha(f32)`.
- `Color` is four `f32`, with straight alpha, for style and drawing alike. It
  becomes 8 bits per channel when a vertex is written.
- `Vec2`, `Rect` and `Color` are ur-gui's own. Parameters accept
  `impl Into<Vec2>`, implemented for `[f32; 2]` and `(f32, f32)`. An optional
  `mint` feature adds conversions for math libraries.
- Callbacks are borrowed closures: `InputText::new(..).on_edit(&mut |edit| ...)`.

## Naming

Names are ImGui's in `snake_case`, without prefixes, with scope pairs named
after the thing they open.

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
| `BeginTable`, `TableSetupColumn`, `TableSetupScrollFreeze`, `TableHeadersRow` | `ui.table(name, columns)` with `Column`, `.freeze_columns(..)`, `.headers()`, and `.show(...)` |
| `TableNextRow`, `TableNextColumn`, `TableSetColumnIndex` | `ui.next_row()`, `ui.next_column()`, `ui.set_column(i)` |
| `TableGetSortSpecs` | `ui.table_sort_changed()`, `ui.table_sort()` |
| `TableSetBgColor` | `ui.set_row_color(..)`, `ui.tint_row(..)`, `ui.set_cell_color(..)` |
| `TableGetColumnFlags`, `TableGetHoveredColumn` | `ui.table_column(i)`, `ui.hovered_table_column()` |
| `ImGuiListClipper`, `ImGuiTextFilter` | `ui.clipper(count)`, `TextFilter` |
| `DockSpaceOverViewport`, `DockSpace` | `ui.main_dock_space()`, `ui.dock_space(name)` |
| `DockBuilderSplitNode`, `DockBuilderDockWindow` | `.default_layout(...)` with `split` and `add` |
| `DockBuilderCopyDockSpace` | `ui.copy_dock_space(from, to, windows)` |
| `SetNextWindowDockID`, `GetWindowDockID` | `.default_dock(id)`, `.dock(id)`, `ui.window_dock_id()` |
| `GetMainViewport`, `GetWindowViewport` | `ui.main_viewport()`, `ui.viewport()` |
| `SetNextWindowViewport` | `.viewport(id)` |
| `ConfigViewportsNoAutoMerge`, `ImGuiViewportFlags_NoAutoMerge` | `Config::viewports_merge`, `WindowClass::own_viewport()` |
| `UpdatePlatformWindows`, `RenderPlatformWindowsDefault` | `FrameOutput::viewports`, applied by the backends |
| `SetNextWindowClass` | `.class(WindowClass::new(name))` |
| `ImGuiDockNodeFlags_KeepAliveOnly` | `ui.dock_space(name).keep()` |
| `SetKeyboardFocusHere`, `SetItemDefaultFocus` | `ui.focus_next_item()`, `ui.set_default_focus()` |
| `SetItemTooltip`, `SetTooltip` | `ui.item_tooltip(text)`, `ui.tooltip(...)` |
| `LogToClipboard` and the like | `ui.capture_text(wanted, ...)` |
| `TreeNode` / `TreePop` | `ui.tree_node(label, ...)` |
| `PushID` / `PopID` | `ui.with_id(key, ...)` |
| `PushItemWidth`, `PushTextWrapPos`, `PushItemFlag`, `BeginDisabled` | `ui.with_item_width`, `ui.with_text_wrap`, `ui.with_item_flags`, `ui.disabled` |
| `SameLine`, `Separator`, `Spacing` | `ui.same_line()`, `ui.separator()`, `ui.spacing()` |
| `SliderFloat`, `DragInt`, `InputDouble` | `ui.slider`, `ui.drag`, `ui.input_number` |
| `IsItemHovered` | `ui.item().hovered()` |
| `IsWindowHovered`, `IsWindowFocused` | `ui.is_window_hovered()`, `ui.is_window_focused()` |
| `SetNextWindowPos`, `SetNextWindowSize` | `.default_pos(..)`, `.pos(..)`, `.default_size(..)`, `.size(..)` on the window builder |
| `GetCursorScreenPos`, `GetContentRegionAvail` | `ui.cursor_pos()`, `ui.available_size()` |
| `IsMouseClicked`, `IsKeyPressed`, ... | methods of `ui.input()` |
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

`SetNext*` functions become builder options, since the builder is where the
next item is described.

## Custom widgets

The building blocks that built-in widgets use are public and documented: item
submission, sizing, hit testing, button behavior, the draw list. A custom widget
is written the same way a built-in one is. This is the supported counterpart of
`imgui_internal.h`. The documentation of `Ui::button_behavior` has a complete
example.

A widget returns early if `ui.is_skipping()`, computes its rectangle from
`ui.cursor_pos()`, calls `ui.item_size` and `ui.item_add`, and draws if the latter
says that it can be seen. What it has to remember, such as how far it is scrolled, can be in
`ui.state::<T>(id)`, unless it is of interest to the application.

Text on a line shares a baseline. A widget tells `item_size` how far below its top
its baseline is. Upstream aligns the upper edges of text, which only looks right if
all of it has the same size.

## Animation

`ui.animate(id, target, 0.2)` returns a value that follows `target` smoothly, within 0.2
seconds. It requests the frames that it needs. The first value is the target itself, so nothing
moves when a window opens. Instead of a number, a `Transition` can also say how it speeds up and
slows down. `ui.button_color` picks the color of something that is used like a button, and lets it
change gradually. What built-in widgets animate is listed in [rendering.md](rendering.md).

## Custom drawing

`ui.draw_list()` gives a `Painter` for the current window's draw list.
`ui.background_draw_list()` and `ui.foreground_draw_list()` draw behind and in
front of all windows in the same viewport. The drawing API is in [rendering.md](rendering.md).
