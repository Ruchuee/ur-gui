# Public API conventions

These rules apply to every widget, so the API stays predictable as the port
grows. Per-feature APIs (tables, docking, multi-select) are specified when their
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
  `group`, `tooltip`, `menu_bar`, `disabled`.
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

One `slider`, `drag` and `input` each, generic over a sealed `Scalar` trait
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
- Callbacks are closures: `InputText::new(..).on_edit(|edit| ...)`.

## Naming

Names are ImGui's in `snake_case`, without prefixes, with scope pairs named
after the thing they open.

| Dear ImGui | ur-gui |
| --- | --- |
| `Begin` / `End` | `ui.window(name).show(...)` |
| `BeginChild` / `EndChild` | `ui.child(id).show(...)` |
| `BeginPopupModal` / `EndPopup` | `ui.modal(name).show(...)` |
| `BeginTabBar` / `BeginTabItem` | `ui.tab_bar(id).show(...)`, `ui.tab(label).show(...)` |
| `TreeNode` / `TreePop` | `ui.tree_node(label, ...)` |
| `PushID` / `PopID` | `ui.with_id(key, ...)` |
| `PushItemWidth`, `PushTextWrapPos`, `PushItemFlag`, `BeginDisabled` | `ui.with_item_width`, `ui.with_text_wrap`, `ui.with_item_flags`, `ui.disabled` |
| `SameLine`, `Separator`, `Spacing` | `ui.same_line()`, `ui.separator()`, `ui.spacing()` |
| `SliderFloat`, `DragInt`, `InputDouble` | `ui.slider`, `ui.drag`, `ui.input` |
| `IsItemHovered` | `ui.item().hovered()` |
| `IsWindowHovered`, `IsWindowFocused` | `ui.is_window_hovered()`, `ui.is_window_focused()` |
| `SetNextWindowPos`, `SetNextWindowSize` | `.default_pos(..)`, `.pos(..)`, `.default_size(..)`, `.size(..)` on the window builder |
| `GetCursorScreenPos`, `GetContentRegionAvail` | `ui.cursor_pos()`, `ui.available_size()` |
| `IsMouseClicked`, `IsKeyPressed`, ... | methods of `ui.input()` |
| `Shortcut` | `ui.shortcut(Modifiers::COMMAND + Key::S)` |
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
says that it can be seen.

Text on a line shares a baseline. A widget tells `item_size` how far below its top
its baseline is. Upstream aligns the upper edges of text, which only looks right if
all of it has the same size.

## Animation

`ui.animate(id, target, duration)` returns a value that follows `target` smoothly. It
requests the frames that it needs. The first value is the target itself, so nothing
moves when a window opens.

## Custom drawing

`ui.draw_list()` gives a `Painter` for the current window's draw list.
`ui.background_draw_list()` and `ui.foreground_draw_list()` draw behind and in
front of all windows. The drawing API is in [rendering.md](rendering.md).
