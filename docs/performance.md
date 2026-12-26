# Performance

Performance design is guided by three priorities:

1. **Low CPU cost per frame:** match or beat C++ Dear ImGui for equivalent UIs, with zero heap
   allocations in steady-state frames.
2. **Lean GPU submission:** minimal draw calls, compact vertex/index buffers, and incremental
   texture uploads.
3. **True idle sleeping:** tell the host when the next frame is needed so inactive tools burn no CPU
   or GPU cycles.

Applications can also opt into [dirty-region rendering](#dirty-region-rendering) to skip redrawing
unchanged frames or repaint only modified regions. Compile times and binary size are not primary
targets, though dependencies are kept lean.

## CPU per frame

Because an immediate-mode UI traverses its widgets every frame, per-widget overhead dominates:

- **Zero steady-state allocations:** vertex/index buffers, stacks, window state, text scratch
  buffers, and caches live in `Context` and retain capacity across frames. A counting-allocator
  test verifies that steady frames perform zero allocations.
- **Visibility culling:** items outside the active clip rectangle are sized and skipped early, and
  `ui.clipper` skips off-screen list and table rows completely.
- **Text caching:** shaping is the major per-string step ur-gui performs that ImGui does not. A
  paragraph cache reduces repeated text to a cache lookup and quad emission, shared between
  measurement and drawing ([text.md](text.md)). Static labels at consistent pointer addresses also
  hit a small address-indexed fast path, skipping string hashing altogether.
- **Cached primitive geometry:** small rounded corners are prebaked in the atlas. Repeated shapes
  (circles, arrows, checkmarks, resize grips, and shadows) cache their triangulated vertices after
  their second use and simply translate on subsequent frames. Shadows, circles, and checkmarks do so
  between pixels too; arrows are only cached on whole pixels. A shape in use is never evicted, so a
  full cache leaves the rest uncached and unchanged frames stay identical.
- **Grouped culling:** off-screen multi-component widgets (such as 3-component drags/inputs in long
  property lists) advance layout as a single unit when keyboard navigation isn't targeting them.
- **Direct vertex writes:** geometry writes straight into the draw list's vertex buffer without
  intermediate stack arrays.
- **Arena-indexed state:** windows and tables live in arenas addressed by typed indices, with hot
  per-frame layout state separated from cold fields.
- **Fast ID hashing:** widget IDs use a hash function tuned for short strings.

## GPU output

- **Aggressive batching:** consecutive draw commands sharing the same clip rectangle and texture
  merge automatically. Shapes, lines, shadows, and monochrome/LCD text all sample the same coverage
  atlas page; only color glyphs, application textures, and draw callbacks break batches.
- **Single pipeline:** shadows and gradients tessellate on the CPU and render through the same
  pipeline as everything else ([rendering.md](rendering.md)).
- **Compact buffers:** 20-byte vertices and 16-bit indices with per-command base vertices.
- **Incremental texture updates:** newly rasterized glyphs upload as dirty sub-rectangles; full
  atlas uploads happen only on growth or repack.

## Idle mode

Dear ImGui assumes a continuous render loop. For desktop tools and editors that spend most of their
time waiting for user input, continuous redraws waste power.

Every `FrameOutput` reports a `Repaint` hint:

| Variant | Meaning |
| --- | --- |
| `Repaint::Now` | Render another frame immediately. |
| `Repaint::After(Duration)` | Nothing changes until the deadline; wake then or on input, whichever comes first. |
| `Repaint::Idle` | Nothing changes until the next input event. |

What keeps the UI awake:

- **Input events:** any event schedules a frame plus one follow-up frame so deferred immediate-mode
  state (auto-sizing windows, hover updates) settles cleanly.
- **Animations:** active transitions request `Repaint::Now` until complete.
- **Timers:** text cursor blinking, tooltip hover delays, repeating buttons, and debounced settings
  saves schedule `Repaint::After` deadlines. (OS key repeats arrive as regular input events.)
- **Unsettled layout:** if a window's content size changed from the layout size used during the
  frame, or a window appeared, disappeared, or scrolled, another frame is scheduled.
- **Application data updates:** when external state changes without user input, call
  `ui.request_repaint()` from UI code or `RepaintHandle::request()` from any thread.

Automated tests (`an_untouched_interface_sleeps`, the demo idle test, and per-timer tests) drive
frames strictly according to `Repaint`, catching any feature that forgets to register a deadline.

Hosts that already render every frame (such as games) can simply ignore `FrameOutput::repaint`.

## Dirty-region rendering

Idle mode eliminates unnecessary wakeups, while dirty-region tracking handles frames where input
arrives without changing the rendered output (for example, moving the mouse over empty areas of the
demo leaves ~96% of frames visually identical) or where only a single button or text cursor changes.
Enabling `Config::track_changes` populates `FrameOutput::is_unchanged` and `DrawData::changes`.

Since an immediate-mode UI has no retained scene tree, ur-gui diffs draw lists directly:

1. **Buffer comparison:** each draw list double-buffers its geometry across frames. Unchanged
   prefixes/suffixes and in-place vertex edits (like color changes) are detected quickly; the middle
   span is compared triangle by triangle (indices, vertices, and clip rectangle).
2. **Region coalescing:** every changed triangle contributes both its previous and new bounding
   boxes. Adjacent boxes merge when the extra area is small, capping the output at 4 non-overlapping
   rectangles. Appearing, disappearing, or reordered windows dirty their entire bounds.
3. **Full-frame fallback:** viewport resizes, scale changes, or atlas modifications mark the entire
   viewport dirty (new glyphs trigger this once on first appearance).

Draw callbacks and application textures are assumed dirty every frame unless marked static via
`Context::set_texture_still`.

Dirty tracking enables two optimizations:

- **Skipping unchanged frames:** when `FrameOutput::is_unchanged` is `true`, no swapchain image
  needs to be acquired, drawn, or presented. This works with every renderer and saves at least
  ~60 µs of CPU/driver/compositor work (more than building the frame took).
- **Partial redraws:** `ur-gui-ash` exposes `Renderer::render_changes` to re-render only the
  accumulated dirty rects on retained swapchain images, verified bit-exact against full renders on
  tested GPUs.

`Config::track_changes` is disabled by default because diffing adds ~5 µs per frame on the ~9,000
vertices of the demo, which is wasted for hosts that redraw every frame unconditionally.

GPU frame times (in microseconds) measured via `wgpu` for the demo window plus style editor:

| Operation | NVIDIA RTX 4080 | Intel UHD 770 |
| --- | ---: | ---: |
| Full redraw, 1920 × 1080 | 18 | 460 |
| Full redraw, 3840 × 2160 | 54 | 1160 |
| Dirty rect (300 × 40) | 5 | 60–100 |
| Full-frame texture copy, 1920 × 1080 | 12 | 430 |
| Full-frame texture copy, 3840 × 2160 | 35 | 1320 |

The final two rows explain why `ur-gui-wgpu` always draws the full frame when changes occur: `wgpu`
clears swapchain surfaces on acquire, so preserving prior frames would require rendering to an
offscreen texture and blitting it, costing nearly as much as redrawing directly.

## Measuring

- **CPU benchmarks:** `bench/` compares representative UI scenes head-to-head against C++ Dear ImGui
  from `reference/imgui`. It lives outside the Cargo workspace so normal builds do not require a C++
  compiler:

  ```sh
  ./scripts/fetch-upstream.sh
  cargo run --release --manifest-path bench/Cargo.toml
  ```

  On hybrid P/E-core CPUs, pin to a single core (e.g., `taskset -c 2`). Pass scene names as CLI
  arguments to run a subset.
- **Profiling:** set `PROFILE=plain` (ImGui style) or `PROFILE=default` (Graphite theme) to loop a
  ur-gui benchmark scene continuously for a profiler such as `perf`.
- **Allocation tests:** `crates/ur-gui-test/tests/allocations.rs` uses a counting allocator to
  assert zero allocations across steady frames, both idle and during active interactions (window
  drag/scroll, slider drag, text editing, table scroll/sort, docking, multi-viewport, menus, and
  keyboard navigation).
- **Runtime counters:** the debug window reports frame build time, draw call counts, vertex counts,
  texture uploads, and how many paragraphs required shaping.

### Results

Median CPU time per frame in microseconds on a single desktop core. `Dear ImGui` and `ur-gui` both
render using Dear ImGui's style (matching geometry); `Default style` shows ur-gui with its default
Graphite theme (rounded corners, borders, and drop shadows):

| Scene | Dear ImGui (µs) | ur-gui (µs) | Ratio | Default style (µs) |
| --- | ---: | ---: | ---: | ---: |
| 240 visible widgets | 31 | 25 | 0.8 | 45 |
| 100 windows | 80 | 66 | 0.8 | 122 |
| 5,000 buttons (mostly clipped) | 150 | 152 | 1.0 | 155 |
| 4,800 characters of text | 26 | 15 | 0.6 | 15 |
| 210 value widgets (sliders, inputs, combos) | 54 | 52 | 0.9 | 75 |
| 450 visible table cells (100,000-row clipper) | 72 | 57 | 0.8 | 53 |
| 48 docked windows (16 groups of 3 tabs) | 34 | 34 | 1.0 | 34 |
| 500 3-component property rows (mostly clipped) | 82 | 59 | 0.7 | 66 |

Additional reference numbers:

- Full demo window with the style editor open: ~57 µs per frame.
- Window drop shadow: ~0.15 µs per window.
- Uncached text shaping (first frame a string appears): ~0.1 µs/char for Latin, ~0.4 µs/char for
  Arabic.
