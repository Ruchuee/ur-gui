# Performance

Three goals, in the order they constrain the design:

1. **Low CPU per frame.** Building a frame costs no more than C++ Dear ImGui
   for the same UI, and a steady frame allocates nothing.
2. **Lean GPU output.** Few draw calls, few vertices, no redundant uploads.
3. **Idle when nothing changes.** The application can sleep until there is
   something to draw.

Not drawing what has not [changed](#dirty-region-rendering) is a fourth step, which an application
can turn on. Build time and binary size are not goals; dependencies are still expected to earn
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
  of its vertices, and measuring and drawing share the entry ([text.md](text.md)).
  Labels are at the same address in every frame, so not even the hash is needed to find them.
- **Do not compute the same shape twice.** Rounded corners are in the atlas. Circles, arrows, check
  marks, resize grips and small shadows are kept as triangles once they were drawn twice, and so is
  the shadow around windows. What is left is to move them.
- **Skip whole groups.** Several numbers next to each other that are out of sight take their space as
  one, unless the keyboard is about to go there. That is most of a long list of properties.
- **Write once.** Vertices go right into the buffer. An array of them on the stack looks as if it was
  faster, but the processor cannot copy it before it is complete, which takes longer than all the rest.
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

Idle mode avoids frames that nobody asked for. Many that were asked for are no different from the
last one all the same: while the mouse moves over the demo, 96 % of them. Others differ in a button
or a text cursor. With `Config::track_changes`, `DrawData::changes` says what is different.

An immediate-mode UI has no retained scene to compare, but it does have draw lists:

1. **Compare.** The buffers of a list and those of the same list in the last frame take turns, so the
   old ones are still there when a list is complete. Vertices are the same at the start and at the end,
   or have changed in place, as a color does. What is between is looked at triangle by triangle: one is
   the same if its indices, its vertices and its clip rectangle are.
2. **Collect areas.** A changed triangle counts in its old and in its new place. Areas are joined if
   that does not add much, and at most four remain, which never overlap. A window that has come, gone
   or changed places with another counts as a whole.
3. **Fall back to everything** when the viewport, the scale or a texture of ur-gui has changed. New
   glyphs are such a change, but come only once.

What the core cannot know about counts as changed each time: callbacks, and textures of the application
unless `Context::set_texture_still` was called for them.

There are two uses for it:

- **Not drawing at all.** If `FrameOutput::is_unchanged`, there is nothing to draw and nothing to show.
  That works with every renderer. It saves the whole way through the driver, the GPU and the
  compositor, and at least 60 µs of CPU time, which is more than building the frame has taken.
- **Drawing only the areas.** The renderer for Vulkan can do that with `Renderer::render_changes`, as an
  image of a swapchain still has what was drawn to it some frames ago. The result is the same to the
  last bit, which a test checks on every GPU.

It is off by default, because comparing takes time as well, about 5 µs for the 9000 vertices of the
demo. That is wasted where everything is drawn in each frame anyway, as in a game.

What it is worth, for the demo with its style editor, measured with wgpu in microseconds of GPU time:

| | NVIDIA RTX 4080 | Intel UHD 770 |
| --- | ---: | ---: |
| All of it, 1920 × 1080 | 18 | 460 |
| All of it, 3840 × 2160 | 54 | 1160 |
| An area of 300 × 40 | 5 | 60 to 100 |
| Copying a picture, 1920 × 1080 | 12 | 430 |
| Copying a picture, 3840 × 2160 | 35 | 1320 |

The last two rows are why the renderer for wgpu always draws everything: wgpu clears the images of a
swapchain, so the picture would have to be kept in a texture and copied, which takes about as long as
drawing it.

## Measuring

- **Benchmarks** build frames of representative UIs: many visible widgets, many
  small windows, a long list of which most is out of sight, a window full of
  text, many widgets with a value, a long table through the clipper, docked windows, and a long list
  of properties. The same UIs are built with C++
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
- **Counters**: the time to build a frame, draw calls, vertices, texture uploads and how many texts
  had to be shaped are shown in the debug window.
- **Profiles**: `PROFILE=plain` or `PROFILE=default` draws a scene of the benchmark over and over with
  ur-gui only, for a profiler.

### Results

In microseconds per frame on one core of a desktop processor. The first two columns are in the style of
Dear ImGui, which draws the same with both. The last one is in the default style, which has round
corners, borders and shadows:

| Scene | Dear ImGui | ur-gui | Ratio | Before | Default style | Before |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 240 visible widgets | 31 | 25 | 0.8 | 1.0 | 45 | 53 |
| 100 windows | 80 | 66 | 0.8 | 1.0 | 122 | 160 |
| 5000 buttons, most out of sight | 150 | 152 | 1.0 | 1.1 | 155 | 170 |
| 4800 characters of text | 26 | 15 | 0.6 | 0.7 | 15 | 17 |
| 210 sliders, inputs, combo boxes and the like | 54 | 52 | 0.9 | 1.2 | 75 | 91 |
| 450 visible cells of a table with 100,000 rows | 72 | 57 | 0.8 | 0.8 | 53 | 57 |
| 48 docked windows, three to a place | 34 | 34 | 1.0 | 1.2 | 34 | 42 |
| 500 times three numbers, most out of sight | 82 | 59 | 0.7 | | 66 | |

"Before" is after milestone 12. The demo with its style editor takes 57 µs, and took 84 µs then. Goal 1
is reached.

A shadow takes about 0.15 µs per window.

Text that was not there in the last frames has to be shaped first. That takes about 0.1 µs
per character for Latin letters and 0.4 µs for Arabic ones.
