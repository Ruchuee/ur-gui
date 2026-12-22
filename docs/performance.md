# Performance

Three goals, in the order they constrain the design:

1. **Low CPU per frame.** Building a frame costs no more than C++ Dear ImGui
   for the same UI, and a steady frame allocates nothing.
2. **Lean GPU output.** Few draw calls, few vertices, no redundant uploads.
3. **Idle when nothing changes.** The application can sleep until there is
   something to draw.

Dirty-region rendering is a fourth, optional step described at the end. Build
time and binary size are not goals; dependencies are still expected to earn
their place.

## CPU per frame

An immediate-mode UI rebuilds everything every frame, so the per-item cost is
what matters.

- **No allocation in a steady frame.** Vertex and index buffers, the stacks,
  window state, the text scratch buffer and the caches all live in the context
  and keep their capacity. A frame that shows the same UI as the last one does
  not touch the allocator. A test with a counting allocator enforces this.
- **Skip what is not visible.** As upstream, an item outside the clip rectangle
  is sized and then skipped, and the list clipper avoids submitting off-screen
  rows at all.
- **Cache text.** Shaping is the one thing ur-gui does per string that ImGui
  does not. The cache of paragraphs makes a repeated string a hash lookup and a copy
  of its quads, and measuring and drawing share the entry ([text.md](text.md)).
- **Compact, index-linked state.** Windows and tables sit in arenas
  and refer to each other by index. Per-frame layout state is kept apart from
  rarely touched fields.
- **Cheap IDs.** Hashing a label is on the path of every widget; the hash is
  chosen for speed on short strings.

## GPU output

- **Batching.** Draw commands merge when clip rectangle and texture match.
  Shapes, text, lines and shadows share one coverage atlas page, so they do
  not break batches. Only color glyphs, application images and callbacks do.
- **No extra pipelines.** Shadows and gradients are meshes on the same pipeline
  ([rendering.md](rendering.md)).
- **Small buffers.** 20-byte vertices and 16-bit indices with a base vertex.
- **Partial texture updates.** New glyphs upload as rectangles. The atlas is
  only uploaded whole when it grows or is repacked.

## Idle

Dear ImGui expects to be redrawn every frame forever. For a tool that mostly
sits there, that is wasted power. ur-gui tells the host when the next frame is
needed.

Each `FrameOutput` carries a repaint hint:

| Hint | Meaning |
| --- | --- |
| `Now` | Draw another frame immediately. |
| `After(duration)` | Nothing changes until then. Wake at the deadline or on input, whichever is first. |
| `Idle` | Nothing changes until the next input event. |

What keeps the UI awake:

- **Input.** Any event schedules a frame, and one more after it. Immediate-mode
  code reacts a frame late in places (a window sizes itself to content it has
  just measured; hover state follows layout), so two frames are needed for
  the picture to settle.
- **Animation.** A running animation asks for `Now` until it finishes.
- **Timers.** The text cursor blink, hover delays, buttons that repeat while held
  and the settings that are about to be saved ask for `After` with their deadline.
  Keys are repeated by the operating system, whose events come as input.
- **Unsettled layout.** At the end of a frame, the size of what was added to each
  window is compared with what the window was laid out for. If they differ, or if a
  window appeared, disappeared or is about to scroll, there is one more frame.
- **The application.** `ui.request_repaint()` from UI code, or
  `RepaintHandle::request()` from any thread, when data changes with no input
  involved. This is the one obligation idle mode puts on the application.

The test `an_untouched_interface_sleeps`, the one of the same kind for the demo, and
those for each timer run frames only when asked to, so a deadline that is not
registered makes them fail.

A host that renders continuously anyway, such as a game, ignores the hint and
loses nothing.

Idle mode has to be right from the first widget, because every feature that
introduces time (a delay, a blink, a transition) must register its deadline.
It is part of the window-core milestone, not a later add-on.

## Dirty-region rendering

*An optimization for later. Nothing depends on it.*

Idle mode avoids drawing frames that would be identical. Dirty-region
rendering goes one step further: when a frame does differ, redraw only the
part that changed, as retained-mode toolkits such as Freya do. A blinking text
cursor then costs a few pixels, not a full-window redraw.

An immediate-mode UI has no retained scene to diff, but it does have draw
lists:

1. **Find the damage.** Keep the previous frame's draw lists. For each list,
   trim the common prefix and suffix of the two frames' geometry; the bounding
   box of what remains, in both frames, is that list's damage. An unchanged
   list contributes nothing.
2. **Report it.** `DrawData` gains an optional list of damage rectangles.
3. **Use it.** A renderer that keeps the previous image (by drawing into a
   texture it retains, or through swapchain buffer age where the API exposes
   it) restricts drawing to those rectangles and presents with damage where
   the platform supports that.

Constraints that are already reflected in the design:

- Damage is advisory. A renderer that ignores it and redraws everything is
  still correct, so no backend has to implement it.
- It saves GPU and compositor work only. The UI is still built in full.
- It does not apply inside a host's render loop, where the host clears and
  redraws the frame.
- Keeping the previous frame's draw lists costs no allocation: the two sets of
  buffers swap each frame.

## Measuring

- **Benchmarks** build frames of representative UIs: many visible widgets, many
  small windows, a long list of which most is out of sight, a window full of
  text, many widgets with a value, a long table through the clipper, and docked windows. The same UIs are built with C++
  Dear ImGui from `reference/imgui`, which is the baseline for goal 1. All this is
  in `bench`, a package outside of the workspace, because it needs a C++ compiler:

  ```sh
  cargo run --release --manifest-path bench/Cargo.toml
  ```

  On a processor with fast and slow cores, keep it on one of them, for example with
  `taskset -c 2`. Names of scenes as arguments run only those.
- **Allocation test**: a counting allocator asserts zero allocations across
  steady frames, without input and while a window is dragged or scrolled, a slider is
  dragged, a text is edited, a table is scrolled or sorted, windows are docked or outside of the main window, a menu is
  open or the keyboard moves around. The first time a glyph is drawn is not a steady frame.
- **Counters**: draw calls, vertices, indices, atlas uploads and cache hit
  rates are shown in the metrics window.

### Results

After milestone 11, in microseconds per frame on one core of a
notebook processor. The first two columns are in the style of Dear ImGui, which draws the same with
both. The last one is in the default style, which has round corners, borders and shadows:

| Scene | Dear ImGui | ur-gui | Ratio | Default style |
| --- | ---: | ---: | ---: | ---: |
| 240 visible widgets | 31 | 48 | 1.6 | 80 |
| 100 windows | 80 | 110 | 1.4 | 190 |
| 5000 buttons, most out of sight | 153 | 161 | 1.1 | 165 |
| 4800 characters of text | 25 | 22 | 0.9 | 22 |
| 210 sliders, inputs, combo boxes and the like | 55 | 90 | 1.6 | 115 |
| 450 visible cells of a table with 100,000 rows | 73 | 79 | 1.1 | 74 |
| 48 docked windows, three to a place | 34 | 59 | 1.7 | 59 |

Text is faster than in Dear ImGui now, although it is shaped. Goal 1 is not reached yet for
the rest: the number of vertices and draw commands is the same, but smooth shapes, above
all circles and rounded corners, take longer to compute.

A shadow takes about 0.8 µs per window.

Text that was not there in the last frames has to be shaped first. That takes about 0.1 µs
per character for Latin letters and 0.4 µs for Arabic ones.
