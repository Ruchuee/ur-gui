# Porting and testing

## Upstream pin

| | |
| --- | --- |
| Project | [Dear ImGui](https://github.com/ocornut/imgui) |
| Tag | `v1.93.1-docking` |
| Commit | `144727fad6ded3055d388dadc4072c9c25ee1891` |

Run `./scripts/fetch-upstream.sh` to check out this exact commit into `reference/imgui`. The
checkout is gitignored, read-only reference material and is never compiled into the workspace.

To update the upstream pin, bump the tag and commit in both `scripts/fetch-upstream.sh` and the
table above, diff upstream section by section, and port relevant changes.

## Porting guidelines

1. **Port the algorithm, reshape the data.** Keep the underlying logic from upstream, but express it
   using the safe Rust structures in [architecture.md](architecture.md) rather than translating raw
   pointer graphs literally.
2. **Keep internal names searchable.** Internal functions with a direct upstream counterpart keep
   matching `snake_case` names (`ItemAdd` → `item_add`, `ButtonBehavior` → `button_behavior`) so
   searching either codebase locates the other.
3. **Document upstream origins.** Module doc comments note the upstream file and section they were
   ported from.
4. **Preserve rationale comments.** Keep comments that explain *why* an algorithm behaves a certain
   way; drop changelogs, obsolete-API notes, and inapplicable FIXMEs.
5. **Document intentional divergences.** Whenever ur-gui purposefully differs from upstream, record
   the rationale in the relevant design document. Upstream bugs found during porting are fixed
   rather than preserved.
6. **Skip excluded features.** Do not port deprecated APIs, `#ifdef` permutations, or anything listed
   under [Removed relative to ImGui](goals.md#removed-relative-to-imgui).
7. **Pair code with tests and demo coverage.** Every widget or subsystem change should include
   headless tests and matching demo exercises.

## Source map

Approximate line counts are from the pinned commit (including comments).

### `imgui.cpp` (24,794 lines)

| Section | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| Documentation, changelog, FAQ | ~1,400 | Not ported (ur-gui has its own docs) | |
| Context and memory allocators | 42 | `context` (allocator hooks omitted) | 5 |
| User-facing structures (`Style`, `IO`, `PlatformIO`) | 620 | `style`, `input`, `viewport` | 1, 5 |
| Geometry helpers | 121 | `math` | 1 |
| String, format, and hash helpers | 368 | `id` (hash); strings/formatting use `str` and `fmt` | 1 |
| File helpers | 80 | Dropped (`std::fs`) | |
| `ImText` UTF-8 helpers | 218 | Mostly dropped (`str` is UTF-8) | |
| Color helpers | 85 | `math` | 1 |
| `ImGuiStorage` | 140 | `id::Storage` | 1 |
| `ImGuiTextFilter` | 123 | `widgets::text_filter` | 7 |
| `ImGuiTextBuffer`, `ImGuiTextIndex` | 85 | Dropped (`String`) | |
| `ImGuiListClipper` | 340 | `widgets::clipper` | 7 |
| Styling | 278 | `style` (`StyleVar`), scopes in `context`/`scopes` | 1, 5 |
| Render helpers | 275 | `widgets` (text, frames); mouse cursors in `draw::cursor` as vector geometry | 5, 12 |
| Initialization and shutdown | 547 | `context` | 5 |
| Main code | 4,928 | `context`, `window` | 5 |
| Fonts and textures | 268 | `text`, `texture` | 3 |
| ID stack | 163 | `id`, `scopes` | 5 |
| Inputs | 1,550 | `input` | 5 |
| Error checking and state recovery | 506 | Mostly unnecessary with closures; ID conflict overlay in `context::frame` | 5 |
| Item submission | 126 | `item` | 5 |
| Layout | 429 | `layout` | 5 |
| Scrolling | 241 | `window` | 5 |
| Tooltips | 103 | `popup` | 7 |
| Popups | 679 | `popup` | 7 |
| Window focus | 284 | `window` | 5 |
| Keyboard / gamepad navigation | 1,740 | `nav` (keyboard only) | 7 |
| Drag and drop | 405 | `dragdrop` | 7 |
| Logging / text capture | 248 | `debug::capture` (returns `String` instead of writing files/clipboard) | 7 |
| Settings | 431 | `context::settings` (optional expiration timestamps via `Config::settings_kept_days`) | 5, 12 |
| Localization | 11 | `context` (`Messages`) | 7 |
| Viewports / platform windows | 1,117 | `viewport` (data-driven `ViewportOutput`/`ViewportEvent`; no desktop coords or `Platform_SetWindowAlpha`) | 10 |
| Docking | 3,982 | `docking` (custom `DockNodeWindowMenuHandler` omitted) | 9 |
| Platform-dependent helpers | 241 | Platform backends | 2 |
| Metrics / debugger window | 1,893 | `debug::window` (subsystems self-describe via `describe` modules; allocation counting and random window omission dropped) | 12 |
| Debug log window | 172 | `debug::log` (tab in `debug_window`) | 12 |
| Other debug tools | 1,212 | `debug::ids`, `debug::pick` (captures backtrace directly instead of breaking into a debugger) | 12 |

### `imgui_draw.cpp` (8,368 lines)

| Section | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| Style presets (`Dark`, `Light`, `Classic`) | 215 | `style::presets` | 1 |
| `ImDrawList` | 2,651 | `draw` | 1 |
| `ImTriangulator`, concave fill | 311 | `draw::triangulate`, `draw::fill` | 1 |
| `ImDrawListSplitter` | 145 | `draw::splitter` | 1 |
| `ImDrawData` | 97 | `draw` | 1 |
| `ShadeVerts*` helpers | 61 | `draw::painter` (`with_gradient`, `with_transform`), `draw::gradient` | 1, 11 |
| `ImTextureData` | 67 | `texture` | 1 |
| `ImFontAtlas`, `ImFontAtlasBuilder` | 2,479 | `text::atlas` (dynamic atlas rewritten around glyph IDs; prebaked lines/corners in `draw::baked`) | 1, 3 |
| `stb_truetype` backend | 279 | Dropped | |
| Glyph range helpers | 278 | Dropped (replaced by fallback) | |
| `ImFontBaked`, `ImFont` | 832 | `text` | 3 |
| Internal render helpers (arrows, checkmarks, etc.) | 233 | `draw::helpers` | 5 |
| Decompression and embedded font data | 638 | Dropped | |

### `imgui_widgets.cpp` (11,327 lines)

| Section | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| Text | 318 | `widgets::text` | 5 |
| Basic widgets (`Button`, `Image`, `Checkbox`, `RadioButton`, `ProgressBar`, `Bullet`) | 1,141 | `widgets::button`, `widgets::basic`, `widgets::image`; scrollbars in `window::decorations` | 5 |
| Layout helpers (`Spacing`, `Dummy`, `Separator`, splitters) | 328 | `widgets::basic`, `widgets::splitter`, `widgets::tabs` | 5, 7, 9 |
| `ComboBox` | 333 | `widgets::combo` | 7 |
| Data types and formatting helpers | 271 | `widgets::scalar` (`Scalar` / `ScalarValue`) | 7 |
| `DragScalar` | 470 | `widgets::drag` | 7 |
| `SliderScalar` | 635 | `widgets::slider` | 7 |
| `InputScalar` | 431 | `widgets::input_number` | 7 |
| `InputText` | 1,808 | `widgets::input_text` | 7 |
| `ColorEdit`, `ColorPicker`, `ColorButton` | 967 | `widgets::color` | 7 |
| `TreeNode`, `CollapsingHeader` | 681 | `widgets::tree` | 7 |
| `Selectable` | 213 | `widgets::selectable` | 7 |
| Typing-select, box-select | 394 | `multiselect` | 7 |
| Multi-select | 825 | `multiselect` | 7 |
| `ListBox` | 119 | `widgets::list_box` | 7 |
| `PlotLines`, `PlotHistogram` | 169 | `widgets::plot` | 7 |
| `MenuItem`, `BeginMenu` | 613 | `widgets::menu` | 7 |
| Tab bars and tab items | 1,429 | `widgets::tabs` | 7 |
| Legacy Columns | 107 | Dropped | |

### `imgui_tables.cpp` (4,940 lines)

| Section | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| Core setup and accessors | 1,800 | `tables::begin`, `tables::layout` (`Column` replaces `TableSetupColumn`) | 8 |
| Rows and columns traversal | 380 | `tables::cells` | 8 |
| Column width management | 200 | `tables::layout` | 8 |
| Drawing | 440 | `tables::draw` | 8 |
| Sorting | 200 | `tables::sort` | 8 |
| Headers and context menus | 600 | `tables::headers`, `tables::menu` | 8 |
| Settings and cleanup | 500 | `tables::settings`, `tables` | 8 |
| Debugging | 130 | `tables::describe` | 12 |
| Legacy Columns | 445 | Dropped | |

### Other files

| File | Lines | Destination | Milestone |
| --- | ---: | --- | --- |
| `imgui.h`, `imgui_internal.h` | 9,205 | Declarations live alongside their implementations | |
| `imgui_demo.cpp` | 11,931 | `ur-gui-demo` (including reusable `StyleEditor`) | 5 onward |
| `imstb_textedit.h` | 1,536 | `widgets::input_text::edit` (grapheme-aware Rust state machine) | 7 |
| `imstb_rectpack.h` | 632 | `text::skyline` (skyline atlas packer) | 3 |
| `imstb_truetype.h` | 5,325 | Dropped | |
| `misc/freetype` | 838 | Dropped (options mapped onto [text.md](text.md)) | |
| `backends/imgui_impl_wgpu.cpp` | | Reference for `ur-gui-wgpu` | 2 |
| `backends/imgui_impl_vulkan.cpp` | | Reference for `ur-gui-ash` | 4 |
| `backends/imgui_impl_glfw.cpp`, `imgui_impl_sdl3.cpp`, `imgui_impl_win32.cpp` | | Reference for `ur-gui-winit` (especially multi-viewport) | 2, 10 |

## Implementation milestones

All planned porting milestones covering Dear ImGui v1.93.1's docking branch (excluding items in
[Removed relative to ImGui](goals.md#removed-relative-to-imgui)) have been implemented:

| # | Milestone | Scope | Status |
| ---: | --- | --- | --- |
| 0 | Groundwork | Design docs, workspace setup, upstream reference pin | Complete |
| 1 | Foundations & draw lists | `math`, `id`, `texture`, style types/flags, `DrawList` (excluding text), `DrawData`, software reference renderer | Complete |
| 2 | First pixels | Single-viewport `ur-gui-wgpu` and `ur-gui-winit`, input event types, direct draw-list example | Complete |
| 3 | Text I | Custom/system fonts, `skrifa`/`zeno` rasterization, hinting, 26.6 sizes, subpixel bins, dynamic atlas, gamma correction | Complete |
| 4 | Vulkan | `ur-gui-ash` renderer backend | Complete |
| 5 | Window core | `Context`, frame lifecycle, input queue, windows, child windows, scrolling, layout, items, IDs, basic widgets, scopes, settings, idle mode, animations, benchmarks, allocation tests | Complete |
| 6 | Text II | `harfrust` shaping and paragraph cache, script fallback, variable fonts, synthesized bold/italic, UAX #14 wrapping, RTL display | Complete |
| 7 | Widgets | Remaining `imgui_widgets.cpp` widgets, popups, tooltips, menus, keyboard nav, drag and drop, multi-select, clipper, text filter | Complete |
| 8 | Tables | Full `tables` subsystem | Complete |
| 9 | Docking | Full `docking` subsystem | Complete |
| 10 | Multi-viewport | `viewport` subsystem and multi-viewport support in `winit`, `wgpu`, and `ash` | Complete (tested on X11; Windows and macOS compile-tested only) |
| 11 | Visual polish | LCD subpixel AA, color glyphs/emoji, shadows, gradients, animated widgets, Graphite default theme | Complete (Windows subpixel query compile-tested only) |
| 12 | Completion | Bidirectional RTL caret & editing, debug tools, remaining demo sections, CPU optimizations, optional dirty-region tracking | Complete |

## Testing

ur-gui does not diff output against C++ Dear ImGui; correctness is verified directly through several
test suites:

- **Unit tests:** cover self-contained components such as math, hashing, the skyline atlas packer,
  the text-editing state machine, and polygon triangulation.
- **Headless UI tests:** use `ur_gui_test::Harness` to drive input events and frames with no OS
  window or GPU, asserting on widget state, hover/focus, layout bounds, and idle deadlines. Tests
  run with Dear ImGui's un-animated preset so coordinates stay deterministic. Every widget is
  exercised with both mouse and keyboard, and a fuzz test sends thousands of randomized clicks,
  drags, and keystrokes into `ur-gui-demo` with debug assertions enabled.
- **Golden image tests:** `crates/ur-gui-test`'s software reference renderer renders `DrawData`
  strictly per [rendering.md](rendering.md) and compares draw primitives, text scenes, and full UI
  scenes against reference PNGs at multiple scale factors (using bundled fonts in
  `crates/ur-gui-test/fonts`, never system fonts). Update goldens with:

  ```sh
  UPDATE_GOLDEN=1 cargo test -p ur-gui-test
  ```

  Inspect every modified image before committing. Failed comparisons write actual output and diffs
  to `target/golden`.
- **Renderer conformance tests:** each renderer backend renders `ur_gui_test::Scene::ALL` offscreen
  via `ur_gui_test::conformance` and compares against the software renderer within a small tolerance
  on every available adapter (headless machines can use a software driver like Mesa's `lavapipe`).
  `ur-gui-ash` tests enable Khronos Vulkan validation (including synchronization validation) and
  fail on any validation message; set `VK_ADD_LAYER_PATH` if the layer is not installed globally.
- **Desktop / multi-viewport verification:** headless viewport tests simulate monitor layouts and
  window placement. For real window-manager behavior, run the demo on a desktop or headless X11
  session (`Xvfb` + window manager + `xdotool`, launching the demo with the `x11` argument).
- **Synthetic color test fonts:** `crates/ur-gui-test/fonts/make_color_fonts.py` generates minimal
  COLR and bitmap-strike test fonts covering all supported color-glyph features.
- **Shader SPIR-V sync:** a unit test compiles the WGSL shader with `naga` and verifies it matches
  the checked-in SPIR-V binaries. Regenerate after shader or `naga` updates with:

  ```sh
  UPDATE_SPIRV=1 cargo test -p ur-gui spirv
  ```
- **Performance and allocation tests:** see [performance.md](performance.md).
