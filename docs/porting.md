# Porting

## Upstream pin

| | |
| --- | --- |
| Project | [Dear ImGui](https://github.com/ocornut/imgui) |
| Tag | `v1.93.1-docking` |
| Commit | `144727fad6ded3055d388dadc4072c9c25ee1891` |

`./scripts/fetch-upstream.sh` checks this exact commit out into
`reference/imgui`. The checkout is gitignored, read-only reference material and
is never compiled into ur-gui.

Moving the pin is deliberate: change the tag and commit in the script and in
this table, diff upstream between the old and new tags section by section, and
port what applies.

## Rules

1. **Port the algorithm, reshape the data.** Read the upstream section first.
   Keep what it computes; express it with the structures in
   [architecture.md](architecture.md), not with a transliteration of the
   pointers.
2. **Keep names findable.** An internal function with a direct upstream
   counterpart keeps its name in `snake_case` (`ItemAdd` → `item_add`,
   `ButtonBehavior` → `button_behavior`), so searching either codebase finds
   the other.
3. **Say where code came from.** Each module's doc comment names the upstream
   file and section it was ported from.
4. **Keep the reasons.** Upstream comments that explain why something is done
   come along. Changelog notes, obsolete-API remarks and FIXMEs that no longer
   apply do not.
5. **Improve on purpose.** Where ur-gui differs from upstream, it is a decision,
   written down in the document that covers that area. Upstream bugs found
   along the way are fixed, not preserved.
6. **Do not port** obsolete functions, `#ifdef` variants, or anything in the
   removed list in [goals.md](goals.md).
7. **Tests arrive with the code.** So does the matching part of the demo.

## Source map

Line counts are from the pinned commit and include comments. They show where
the work is.

### `imgui.cpp` (24,794 lines)

| Section | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| Documentation, changelog, FAQ | ~1,400 | Not ported. ur-gui has its own docs. | |
| Context and memory allocators | 42 | `context`. Allocator hooks dropped. | 5 |
| User facing structures (Style, IO, PlatformIO) | 620 | `style`, `input`, `viewport` | 1, 5 |
| Helpers: geometry | 121 | `math` | 1 |
| Helpers: string, format, hash | 368 | `id` (hash). String and format helpers are replaced by `str` and `fmt`. | 1 |
| Helpers: file functions | 80 | Dropped (`std::fs`). | |
| Helpers: ImText (UTF-8) | 218 | Mostly dropped; `str` is UTF-8 already. | |
| Helpers: color | 85 | `math` | 1 |
| ImGuiStorage | 140 | `id::Storage` | 1 |
| ImGuiTextFilter | 123 | `widgets::text_filter` | 7 |
| ImGuiTextBuffer, ImGuiTextIndex | 85 | Dropped (`String`). | |
| ImGuiListClipper | 340 | `widgets::clipper` | 7 |
| Styling | 278 | `style` (`StyleVar`), scopes in `context` | 1, 5 |
| Render helpers | 275 | `widgets` (text, frames). The mouse cursor is in `draw::cursor`, as shapes instead of a picture. | 5, 12 |
| Initialization, shutdown | 547 | `context` | 5 |
| Main code | 4,928 | `context`, `window` | 5 |
| Fonts, textures | 268 | `text`, `texture` | 3 |
| ID stack | 163 | `id`, `scopes` | 5 |
| Inputs | 1,550 | `input` | 5 |
| Error checking, state recovery | 506 | Mostly unnecessary with closures. The message about equal IDs is in `context::frame`. | 5 |
| Item submission | 126 | `item` | 5 |
| Layout | 429 | `layout` | 5 |
| Scrolling | 241 | `window` | 5 |
| Tooltips | 103 | `popup` | 7 |
| Popups | 679 | `popup` | 7 |
| Window focus | 284 | `window` | 5 |
| Keyboard/gamepad navigation | 1,740 | `nav`. Keyboard only. | 7 |
| Drag and drop | 405 | `dragdrop` | 7 |
| Logging/capturing | 248 | `debug::capture`. Returns a string instead of writing to a file or the clipboard. | 7 |
| Settings | 431 | `context::settings`. Entries are only dated if the application wants old ones to be discarded (`Config::settings_kept_days`). | 5, 12 |
| Localization | 11 | `context` | 7 |
| Viewports, platform windows | 1,117 | `viewport`. Function tables became `ViewportOutput` and `ViewportEvent`, desktop coordinates are not ported. The transparency of whole windows (`Platform_SetWindowAlpha`) is not either. | 10 |
| Docking | 3,982 | `docking`. The menu of a group cannot be replaced by the application (`DockNodeWindowMenuHandler`). | 9 |
| Platform dependent helpers | 241 | Moves to platform backends. | 2 |
| Metrics/debugger window | 1,893 | `debug::window`. The parts of ur-gui describe themselves, in files called `describe`. Counting allocations and leaving out windows at random are not ported: the first is a test here, and closures need no second. | 12 |
| Debug log window | 172 | `debug::log`, a tab of the same window | 12 |
| Other debug tools | 1,212 | `debug::ids`, `debug::pick`. The item picker shows the call stack instead of stopping in a debugger. | 12 |

### `imgui_draw.cpp` (8,368 lines)

| Section | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| Style functions (Dark, Light, Classic) | 215 | `style::presets` | 1 |
| ImDrawList | 2,651 | `draw` | 1 |
| ImTriangulator, concave fill | 311 | `draw::triangulate`, `draw::fill` | 1 |
| ImDrawListSplitter | 145 | `draw::splitter` | 1 |
| ImDrawData | 97 | `draw` | 1 |
| ShadeVerts helpers | 61 | `draw::painter` (`with_gradient`, `with_transform`). General gradients are in `draw::gradient`. | 1, 11 |
| ImTextureData | 67 | `texture` | 1 |
| ImFontAtlas, ImFontAtlasBuilder | 2,479 | `text::atlas`. Dynamic atlas design kept, rewritten around glyph ids. The prebaked lines and corners are in `draw::baked`, one block for the atlas to place. | 1, 3 |
| stb_truetype backend, STB implementation | 279 | Dropped. | |
| Glyph ranges helpers | 278 | Dropped (fallback replaces ranges). | |
| ImFontBaked, ImFont | 832 | `text` | 3 |
| Internal render helpers (arrows, check marks, ...) | 233 | `draw::helpers` | 5 |
| Decompression, embedded font data | 638 | Dropped. | |

### `imgui_widgets.cpp` (11,327 lines)

| Section | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| Text | 318 | `widgets::text` | 5 |
| Main (Button, Image, Checkbox, RadioButton, ProgressBar, Bullet) | 1,141 | `widgets::button`, `widgets::basic`, `widgets::image`; scrollbars in `window::decorations` | 5 |
| Low-level layout helpers (Spacing, Dummy, Separator) | 328 | `widgets::basic`. Splitters are in `widgets::splitter`, shrinking widths in `widgets::tabs`. | 5, 7, 9 |
| ComboBox | 333 | `widgets::combo` | 7 |
| Data type and formatting helpers | 271 | `widgets::scalar` (the `Scalar` trait) | 7 |
| DragScalar | 470 | `widgets::drag` | 7 |
| SliderScalar | 635 | `widgets::slider` | 7 |
| InputScalar | 431 | `widgets::input_number` | 7 |
| InputText | 1,808 | `widgets::input_text` | 7 |
| ColorEdit, ColorPicker, ColorButton | 967 | `widgets::color` | 7 |
| TreeNode, CollapsingHeader | 681 | `widgets::tree` | 7 |
| Selectable | 213 | `widgets::selectable` | 7 |
| Typing-select, box-select | 394 | `multiselect` | 7 |
| Multi-select and helpers | 825 | `multiselect` | 7 |
| ListBox | 119 | `widgets::list_box` | 7 |
| PlotLines, PlotHistogram | 169 | `widgets::plot` | 7 |
| MenuItem, BeginMenu | 613 | `widgets::menu` | 7 |
| Tab bars | 877 | `widgets::tabs` | 7 |
| Tab items | 552 | `widgets::tabs` | 7 |
| Columns | 107 | Dropped (legacy). | |

### `imgui_tables.cpp` (4,940 lines)

| Section | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| Tables: main code, simple accessors | 1,800 | `tables::begin`, `tables::layout`. `TableSetupColumn` became the type `Column`, and the reconciling of columns a function that settings use as well. | 8 |
| Tables: row changes, columns changes | 380 | `tables::cells` | 8 |
| Tables: columns width management | 200 | `tables::layout` | 8 |
| Tables: drawing | 440 | `tables::draw` | 8 |
| Tables: sorting | 200 | `tables::sort` | 8 |
| Tables: headers, context menu | 600 | `tables::headers`, `tables::menu` | 8 |
| Tables: settings, garbage collection | 500 | `tables::settings`, `tables` | 8 |
| Tables: debugging | 130 | `tables::describe` | 12 |
| Columns | 445 | Dropped (legacy). | |

### Other files

| File | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| `imgui.h`, `imgui_internal.h` | 9,205 | Declarations move next to the code they describe. | |
| `imgui_demo.cpp` | 11,931 | `ur-gui-demo`, section by section with the widgets it shows. The style editor is one for applications as well (`StyleEditor`). | 5 onward |
| `imstb_textedit.h` | 1,536 | `widgets::input_text::edit`, rewritten as a Rust state machine over grapheme clusters. | 7 |
| `imstb_rectpack.h` | 632 | Replaced by a skyline packer in `text::atlas`. | 3 |
| `imstb_truetype.h` | 5,325 | Dropped. | |
| `misc/freetype` | 838 | Dropped. Its options map onto [text.md](text.md). | |
| `backends/imgui_impl_wgpu.cpp` | | Reference for `ur-gui-wgpu`. | 2 |
| `backends/imgui_impl_vulkan.cpp` | | Reference for `ur-gui-ash`. | 4 |
| `backends/imgui_impl_glfw.cpp`, `imgui_impl_sdl3.cpp`, `imgui_impl_win32.cpp` | | Reference for `ur-gui-winit`, especially multi-viewport. | 2, 10 |

## Milestones

Each milestone ends with something that runs.

| # | Milestone | Contents | Done when |
| ---: | --- | --- | --- |
| 0 | Groundwork | Decisions, design docs, workspace, upstream pin. | Done. |
| 1 | Foundations and draw lists | `math`, `id`, `texture`, style data, the flags and enums of these modules, the complete `DrawList` except text, `DrawData`, and a software reference renderer for tests. | Done. |
| 2 | First pixels | `ur-gui-wgpu` and `ur-gui-winit` for a single viewport, the input event types, and an example that draws with `DrawList` directly. | Done. |
| 3 | Text I | Text stages 1 and 2: fonts, the system default, rasterizing, hinting, subpixel bins, the atlas, texture updates, gamma. | Done. |
| 4 | Vulkan | `ur-gui-ash`. A second renderer proves the backend contract before more is built on it. | Done. |
| 5 | Window core | `Context` and the frame lifecycle, the input queue, windows, child windows, scrolling, layout and item submission, IDs, hover and active logic, basic widgets, style scopes, settings, idle mode, animation state. Benchmarks and the allocation test start here. | Done. |
| 6 | Text II | Text stage 3: shaping and its cache, fallback, variable fonts, synthesized styles, right-to-left text on display. | Done. |
| 7 | Widgets | Everything in `imgui_widgets.cpp`, popups, tooltips, menus, keyboard navigation, drag and drop, multi-select, the clipper and text filter. | Done. |
| 8 | Tables | `tables`. | Done. |
| 9 | Docking | `docking`. | Done. |
| 10 | Multi-viewport | `viewport`, and viewport support in winit, wgpu and ash. | Done. Tried on X11; Windows and macOS are only known to compile. |
| 11 | Looks | Text stages 4 and 5 (LCD, color glyphs), shadows, gradients, animated widgets, the default theme. | Done. The demo in the default theme has LCD text on an opaque window and greyscale on a transparent one. The question to Windows about the screen is only known to compile. |
| 12 | Completion | Text stage 6 (the cursor in right-to-left text), debug tools, the rest of the demo, what was still missing of the API, and speed. | Done. Dirty-region rendering was optional, and is left for later. |

The text API is built around shaped runs and clusters from stage 1, so widgets written
in milestone 5 did not change when real shaping arrived.

After milestone 12, everything that the pinned upstream can do is there, apart from what
[goals.md](goals.md#removed-relative-to-imgui) leaves out.

## Testing

There is no comparison against C++ output. ur-gui is tested on its own terms.

- **Unit tests** for self-contained code: math, hashing, the atlas packer, the
  text-edit state machine, the triangulator.
- **Headless UI tests.** A test creates a `ur_gui_test::Harness`, moves the mouse,
  runs frames and asserts on what happened: which item is hovered, where a window
  ended up, what a slider's value became. No window or GPU is involved, and time only
  passes with frames. The style is that of Dear ImGui, without animations, so that positions do not
  depend on the default one. Every widget is used that way with the mouse and with the
  keyboard. The demo is also clicked, dragged and typed into at random for thousands of
  frames, with debug assertions on.
- **Golden images.** A software renderer in `crates/ur-gui-test` draws
  `DrawData` exactly as [rendering.md](rendering.md) specifies. Draw
  primitives, glyphs and whole UI scenes are compared against stored images, at
  several scale factors. Text uses the fonts in `crates/ur-gui-test/fonts`, never
  those of the system. `UPDATE_GOLDEN=1 cargo test -p ur-gui-test` rewrites
  them; look at every changed image before committing it. On a mismatch, the
  image and its differences are in `target/golden`.
- **Backend conformance.** Each renderer backend draws the same scenes
  offscreen and is compared with the software renderer within a small
  tolerance, on every graphics adapter of the machine. The scenes are in
  `ur_gui_test::Scene`, and the tests all backends share in
  `ur_gui_test::conformance`. The software renderer is the executable form of the
  backend contract. A machine without a graphics card needs a software driver
  such as Mesa's lavapipe. The tests of `ur-gui-ash` turn on the Khronos
  validation layer, including its synchronization checks, and fail on every
  message. Without the layer they still run, but say that usage is not checked.
  `VK_ADD_LAYER_PATH` tells the loader where to find one that is not installed.
- **A desktop.** Tests of viewports pretend that there are monitors, and that windows are where
  they were asked to be. What a real window system does cannot be tested that way: run the demo on
  one. A virtual one works, too: `Xvfb` with a window manager, `xdotool` as the user, and the
  demo with the argument `x11`.
- **Fonts for tests of emoji** are made by `crates/ur-gui-test/fonts/make_color_fonts.py`, with one
  glyph for each thing that such fonts can do.
- **SPIR-V.** A test compiles the shader and compares it with the checked-in
  files. `UPDATE_SPIRV=1 cargo test -p ur-gui spirv` rewrites them, after a change
  to the WGSL or an update of naga.
- **Performance tests** as described in [performance.md](performance.md).
