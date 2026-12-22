# Goals and scope

## What ur-gui is

A port of Dear ImGui v1.93.1 (docking branch) to idiomatic Rust. ImGui is the
baseline: every feature it has, ur-gui gets. Where a cleaner design, a better
default or a missing capability shows up along the way, ur-gui is free to
differ. Matching ImGui's behavior pixel for pixel is not a goal, and there is no
comparison harness against the C++ code.

The two reasons the project exists:

1. Rust projects can only use ImGui through third-party bindings to C++.
2. ImGui's text rendering is poor: no gamma handling, no LCD antialiasing, one
   glyph per codepoint, and positioning that is either blurry or pixel-snapped.

## Goals

- **Full feature parity with ImGui's docking branch**: windows, every widget,
  tables, popups, drag and drop, keyboard navigation, multi-select, docking,
  multi-viewport, settings persistence, the debug tools and the demo window.
- **Idiomatic Rust.** Explicit context, closures for scopes, typed flags and
  enums, generics instead of `void*` plus a type tag, no `unsafe` in the core.
- **Text quality.** See [text.md](text.md).
- **Looks.** A polished default theme plus drawing features ImGui lacks: soft
  shadows, gradients, widget animation. See [rendering.md](rendering.md).
- **Performance.** See [performance.md](performance.md).
- **Pluggable backends** as separate crates. See [backends.md](backends.md).

## Decisions

These were settled before any code was written. Changing one means updating
this table and the document it points to.

| Topic | Decision |
| --- | --- |
| Upstream | Dear ImGui v1.93.1, docking branch, in full (docking and multi-viewport included). |
| Fidelity | Same features, free behavior. ImGui is the starting point, not a spec. |
| Public API | Explicit `Context`; scopes take closures that receive `&mut Ui`. |
| Window size and position | `default_size` is where it starts, `size` forces it, `size_when` takes a condition. |
| Duplicate IDs | Shown on screen in debug builds, no panic. |
| Moving windows | By the title bar only. An option allows any empty spot, as in ImGui. |
| Mouse wheel | Scrolls smoothly. An option turns that off. |
| Keyboard navigation | On by default. An option turns it off. |
| Text input | The short form returns whether the text has changed. The builder returns that and whether the user is done. |
| Combo boxes | Any values, with a closure that shows the choices. A short form chooses from a list by index. |
| Tables | The columns are described up front, and `next_column` goes from cell to cell. The header stays at the top when a table scrolls, unless told otherwise. Columns can align their text. |
| Docking | On by default. An option turns it off. |
| Docked layouts | A closure that takes areas away from the sides, and names the windows in them. It only applies until the user has changed something. |
| Closing a docked group | The button at the right closes the window in front, not all of them. |
| Dragging a docked group | By the empty space next to its tabs, also out of a dock space. |
| Windows outside of the main window | On as soon as the application connects it. An option turns it off. They have the title bar of ur-gui, and an option adds that of the system. |
| Coordinates | Count from the main window, also for windows outside of it. |
| Drawing API | `DrawList` is data; a `Painter` borrows it to draw. Shapes are builders finished by `stroke` or `fill`. |
| Colors | One `Color` type of four `f32`, packed to 8 bits per channel in vertices. |
| Font rasterizer | Pure Rust: skrifa (outlines, hinting) and zeno (coverage). No FreeType, no stb_truetype. One built-in implementation, not a plug-in interface. |
| Text antialiasing | LCD subpixel on opaque targets, greyscale on transparent ones, chosen automatically. Greyscale also if the system does not know the screen. An option overrides that. |
| Font size | The em size, as in CSS, not the line height as in ImGui. 14 px by default. |
| Size precision | Quantized to 1/64 px. Glyph advances kept in 1/64 px. A per-font option rounds both to whole pixels. |
| Glyph positioning | Horizontal subpixel offsets, cached per offset bin. |
| Gamma | Luminance-aware coverage correction with gamma and contrast controls. |
| Text extras | Shaping (kerning, ligatures, complex scripts), color emoji, variable fonts, system font lookup and fallback. |
| Bold and italic | Scopes that apply to whatever font is current, not fonts of their own. |
| Right-to-left text | Displayed in the right order. The left and right arrow keys move the cursor to where they point, and not by the order of the text. |
| Debug tools | One window with a tab for each topic, instead of several windows. The tabs can be pulled out. |
| Item picker | Shows the file and the line that make a widget. No debugger is needed. |
| Language of Chinese characters | That of the system, unless the application sets one. |
| Default font | The system UI font, when the application loads none. No font data is embedded. |
| Looks | ImGui's style system and presets, a new default theme, plus shadows, gradients and animation. |
| Default theme | Neutral gray with one accent color, and dark unless the application chooses the light one. |
| Animation | Colors, check marks and tabs change gradually, tree nodes unfold, popups grow from where they were opened. All within 0.2 seconds, and each kind can be turned off. |
| Performance | Low CPU per frame, lean GPU output, idle when nothing changes. Dirty-region rendering is a later optimization, not a requirement: the time went into the CPU instead. |
| First backends | `ur-gui-wgpu`, `ur-gui-ash`, `ur-gui-winit`. |
| Targets | Windows, Linux, macOS, including use inside a host's render loop. |
| License | MIT, keeping Dear ImGui's copyright notice. |

## Removed relative to ImGui

| Removed | Why |
| --- | --- |
| stb_truetype and the FreeType loader | Replaced by the built-in text stack. |
| Embedded ProggyClean and ProggyForever fonts, and their decompressor | The default is the system UI font. |
| Gamepad input and gamepad navigation | Out of scope. Keyboard navigation stays. |
| Legacy stroke positions (`ImDrawFlags_StrokeLegacy`) | They reproduce the look of versions before 1.93. |
| Obsolete functions and legacy names | A new library has nothing to stay compatible with. |
| Colors stored as hue, saturation and value (`ImGuiColorEditFlags_InputHSV`) | `Color` is always RGB. It can be shown and edited as HSV. |
| Legacy Columns API | Superseded upstream by Tables. |
| Custom allocator hooks, `ImVector`, `ImPool`, `ImChunkStream` | `Vec`, slabs and the global allocator. |
| `printf`-style formatting | `format_args!`. |
| Key repetition with other delays (`GetKeyPressedAmount`) | The operating system repeats keys, as the user has set it up there. |
| `GetStateStorage`, a map of numbers for each window | `ui.state`, which holds any type. |
| Debug options for unbalanced `Begin` and `End` | Closures make them balanced. |
| Stack-mismatch error recovery | Closures make unbalanced begin/end impossible. |
| `imconfig.h` compile-time switches | Cargo features where a switch is still meaningful. |
| The pre-1.92 texture path (build the whole atlas up front) | Renderers must support texture create, update and destroy. |

## Different from ImGui on purpose

What the user of an application notices, apart from the decisions above:

- The first arrow key shows where the focus is. Upstream goes on to the next item right
  away, from a place that nobody has seen.
- `set_default_focus` marks the item, so that Enter presses the default button of a dialog
  that was opened with the mouse.
- In a menu bar, the left and right arrow keys open the next menu, and go around at the
  ends.
- The left arrow key goes from a tree node to its parent. In upstream that is an option.
- Escape puts back what is being dragged.
- After a drag has reached the end of its range, the way back starts at once.
- Popups of text come before the popup of the window.
- The menu of a table can also be opened on names at an angle.
- A column that the application adds to a table goes where the application has put it, unless
  the user has moved columns.
- A new table starts with columns as wide as their names, so that it does not jump as much
  when the content is measured.
- A window that is pulled out gets the size back that it had before it was docked.
- A window that is opened again goes where its tab was, and not to the end.
- When the application starts, the tab is selected that was selected the last time, and not
  that of the last window.
- Over the tabs of a small window, a window is always dropped as a tab, although the boxes for
  its sides reach up to there.
- Windows stay in a dock space whose own window is collapsed.
- A window on its way between monitors with different scales has that of the one with the mouse,
  so it does not jump back and forth.
- A popup stays on the monitor of the window that it belongs to.
- A window that is dropped to be docked is only docked once.
- Shortcuts of the window with the dock space also work in the windows that are docked in it.
- Passwords are left out when the interface is captured as text.
- A selected radio button has the background of a ticked checkbox.
- There is a `switch`, which is a checkbox that looks like one.
- The debug window describes what it shows in words, and not by the names of fields.
- The content of a tree node is still there for a moment after it was closed, while it folds up.

## Non-goals

- Web, Android and iOS. Nothing in the core should make them impossible, but no
  design effort is spent on them.
- A retained-mode or declarative API layer.
- Bindings to other languages.
- Rich text layout (paragraph styles, inline images, justified text). Text
  shaping is in scope; a document layout engine is not.
- Backdrop blur. It needs to read the render target, which the backend
  contract does not allow.
