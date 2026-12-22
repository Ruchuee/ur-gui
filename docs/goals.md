# Goals and scope

## What ur-gui is

ur-gui is an idiomatic Rust port of Dear ImGui v1.93.1 (docking branch). Dear ImGui serves as the
feature baseline, while ur-gui is free to diverge where Rust ergonomics, better defaults, or modern
text rendering call for a different design. Pixel-for-pixel compatibility with C++ Dear ImGui is not
a goal, and there is no cross-language comparison harness.

The project was built to solve two recurring pain points with using Dear ImGui from Rust:

1. Avoiding C++ build toolchains and unsafe FFI bindings.
2. Replacing ImGui's legacy text rendering (no gamma handling, no LCD subpixel antialiasing,
   one-glyph-per-codepoint layout, and blurry fractional or coarsely pixel-snapped positioning) with
   a full pure-Rust text stack.

## Goals

- **Feature parity with Dear ImGui's docking branch:** windows, widgets, tables, popups, drag and
  drop, keyboard navigation, multi-select, docking, multi-viewport, settings persistence, debug
  tools, and the demo window.
- **Idiomatic Rust:** explicit `Context`, closure-scoped lifecycles, typed bitflags and enums,
  generics instead of `void*` + type tags, and `#![forbid(unsafe_code)]` in the core crate.
- **High-quality text rendering:** see [text.md](text.md).
- **Modern styling and drawing primitives:** a clean default theme alongside ImGui's presets, plus
  soft shadows, gradients, and widget animations. See [rendering.md](rendering.md).
- **Performance and low idle overhead:** see [performance.md](performance.md).
- **Pluggable backends:** renderer and platform integrations live in separate crates. See
  [backends.md](backends.md).

## Design decisions

| Topic | Design choice |
| --- | --- |
| Upstream baseline | Dear ImGui v1.93.1 (docking branch), including docking and multi-viewport. |
| Fidelity | Same feature set, independent behavior where improvements make sense. |
| Public API | Explicit `Context`; scoped APIs take closures receiving `&mut Ui`. |
| Window geometry | `default_size` sets initial size, `size` forces it every frame, `size_when` takes a `Cond`. Same pattern for position and collapsed state. |
| Duplicate IDs | Highlighted visually on hover in debug builds rather than panicking. |
| Window dragging | By the title bar by default; `Config::move_windows_from_anywhere` restores ImGui's anywhere-drag behavior. |
| Mouse wheel | Smooth scrolling by default (`Config::smooth_scrolling`). Touchpad pixel deltas always scroll 1:1. |
| Keyboard navigation | Enabled by default (`Config::keyboard_navigation`). |
| Text input | Short form (`ui.input_text`) returns `bool` (changed); builder (`InputText::show`) returns a response struct with `changed`, `submitted`, etc. |
| Combo boxes | Generic closure-based `ui.combo` for any type, plus `ui.combo_index` for simple slice-backed lists. |
| Tables | Columns declared up front with `Column`; `next_column` advances cells. Headers stay frozen when scrolling vertically by default; columns support alignment. |
| Docking | Enabled by default (`Config::docking`). |
| Docked layouts | Declarative `.default_layout(\|dock\| ...)` closure that splits regions and assigns windows until the user customizes the layout. |
| Closing a docked group | The tab-bar close button closes only the active tab, not the whole group. |
| Dragging a docked group | Dragging the empty tab-bar space moves the entire group, including out of a dock space. |
| Multi-viewport | Enabled automatically once the platform backend advertises support (`Config::viewports` can disable it). Uses ur-gui's title bar by default, with an option for native OS decorations. |
| Coordinates | Always relative to the main viewport's top-left corner, even for external OS viewports. |
| Drawing API | `DrawList` holds plain geometry; `Painter` borrows it to draw. Shapes are builders finished with `.stroke(...)` or `.fill(...)`. |
| Colors | Single `Color` type (`4 × f32`, straight alpha), packed to RGBA8 in vertices. |
| Font rasterizer | Pure Rust via `skrifa` (outlines, hinting) and `zeno` (coverage). No FreeType or `stb_truetype`; no loader plugin interface. |
| Text antialiasing | Automatic per viewport: LCD subpixel on opaque targets with known RGB/BGR panels, greyscale otherwise. Overridable per font, style, scope, or draw call. |
| Font size | CSS-style em size (14 px default), rather than ImGui's line-height metric. |
| Size precision | Quantized to 26.6 fixed point (1/64 px) for sizes and advances, with per-font integer-rounding options. |
| Glyph positioning | Horizontal subpixel offset bins cached in the atlas; vertical baselines snapped to whole physical pixels. |
| Gamma handling | Luminance-aware coverage correction in the fragment shader with `gamma` and `contrast` parameters. |
| Text features | Full shaping (kerning, ligatures, complex scripts), color emoji, variable fonts, system font discovery, and automatic fallback. |
| Bold and italic | Scoped style modifiers (`ui.with_bold`, `ui.with_italic`, `ui.with_font_weight`) applied to the active font family, with synthetic fallbacks when needed. |
| Right-to-left text | Displayed in visual order; Left/Right arrow keys move visually across bidirectional runs. |
| Debug tools | Consolidated into a single tabbed debug window (`ui.debug_window`) whose tabs can be undocked. |
| Widget picker | Captures a backtrace on click to display the call-site file and line directly, without needing an external debugger. |
| CJK locale | Defaults to the system locale, overridable via `Fonts::set_language`. |
| Default font | System UI font when no custom font is configured; no embedded font binaries in the crate. |
| Themes | Built-in dark and light themes ("Graphite") alongside ImGui's Dark, Light, and Classic presets, plus shadows, gradients, and animations. |
| Default theme | Neutral grey surfaces with a single accent color; dark by default. |
| Animations | Smooth hover/active colors, toggles, tab indicators, folding tree nodes, and popup fade/scale transitions (up to 0.2 s, individually configurable or disableable). |
| Performance | Low per-frame CPU time, minimal GPU batches, idle sleeping, and optional dirty-region tracking. |
| Included backends | `ur-gui-wgpu`, `ur-gui-ash`, and `ur-gui-winit`. |
| Target platforms | Linux, Windows, and macOS, including embedding inside an existing host render loop. |
| License | MIT, retaining Dear ImGui's copyright notice. |

## Removed relative to ImGui

| Removed | Reason |
| --- | --- |
| `stb_truetype` and the FreeType loader | Replaced by the built-in `skrifa`/`zeno` text stack. |
| Embedded `ProggyClean` / `ProggyForever` fonts and decompressor | Uses the system UI font by default. |
| Gamepad input and navigation | Out of scope; keyboard navigation is retained. |
| Legacy stroke offsets (`ImDrawFlags_StrokeLegacy`) | Only existed for pre-1.93 compatibility. |
| Deprecated APIs and legacy aliases | No backwards-compatibility baggage. |
| HSV-stored color values (`ImGuiColorEditFlags_InputHSV`) | `Color` is always RGB; color pickers can still display and edit in HSV. |
| Legacy Columns API | Superseded upstream by Tables. |
| Custom allocator hooks, `ImVector`, `ImPool`, `ImChunkStream` | Replaced by standard `Vec`, arenas/slabs, and the Rust allocator. |
| `printf`-style text formatting | Replaced by `ui.text_fmt(format_args!(...))`. |
| Custom key-repeat timers (`GetKeyPressedAmount`) | Relies on OS key-repeat events instead. |
| Window numeric state storage (`GetStateStorage`) | Replaced by `ui.state::<T>(id)`, which stores any `Send + 'static` type. |
| Unbalanced `Begin`/`End` checks and stack-mismatch recovery | Closure-scoped APIs enforce balance at compile time. |
| `imconfig.h` compile-time defines | Replaced by Cargo features where still applicable. |
| Legacy pre-1.92 static font atlas path | Renderers must support dynamic texture create, partial update, and destroy. |

## Intentional differences from Dear ImGui

User-visible behaviors that deliberately diverge from upstream (in addition to the design table
above):

- Pressing an arrow key for the first time reveals the navigation highlight on the current item
  rather than immediately jumping away from an invisible starting point.
- `set_default_focus` highlights the default item so pressing Enter triggers the default action even
  in dialogs opened with the mouse.
- Left and Right arrow keys in a menu bar switch between adjacent menus and wrap around at the ends.
- Left arrow on a tree node navigates to its parent node unconditionally (upstream hides this behind
  a config flag).
- Pressing Escape while dragging a slider or drag widget restores its original value.
- Dragging past a clamped min/max bound reverses immediately when you drag back, without dead travel.
- Text input context menus take precedence over the enclosing window's context menu.
- Table context menus can also be opened by right-clicking angled column headers.
- Newly added table columns appear at their declared index unless the user has manually reordered
  columns.
- Fresh tables initialize column widths from their header labels to minimize first-frame layout
  jumps.
- Undocking a window restores the floating size it had before it was docked.
- Reopening a previously docked window restores it to its original tab position rather than
  appending it at the end.
- Restoring persisted dock layouts activates whichever tab was active in the previous session,
  rather than whichever window happens to be submitted last.
- Dropping a window over the tab bar of a small window always docks it as a tab, even when the side
  split drop zones overlap that region.
- Collapsing a window that contains a dock space preserves the docked child windows inside it.
- Dragging a viewport across monitors with different DPI scales selects the scale of the monitor
  under the cursor, preventing oscillation between scales.
- Popups stay constrained to the monitor of their parent window.
- Dropping a window onto a dock target performs a single dock operation without double-triggering.
- Shortcuts registered on a dock-space host window also fire when focus is inside windows docked
  within it.
- Password fields are omitted when capturing UI content as text (`ui.capture_text`).
- Selected radio buttons use the checked-box accent background (`Col::CheckboxSelectedBg`).
- Includes a toggle `ui.switch` widget in addition to `ui.checkbox`.
- The debug inspector describes internal state in plain labels rather than raw struct field names.
- Closing a tree node keeps rendering its contents briefly while the fold animation completes.

## Non-goals

- **Web, Android, and iOS:** nothing in the core precludes them, but they are not actively designed
  or tested for.
- **Retained-mode or declarative wrapper layers.**
- **FFI bindings to other languages.**
- **Rich document layout** (mixed paragraph styles, inline images, text justification). Shaping and
  wrapping are in scope; a full rich-text engine is not.
- **Backdrop blur**, which requires sampling the render target and breaks the single-pass backend
  contract.
