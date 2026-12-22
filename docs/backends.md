# Backends

The core crate (`ur-gui`) consumes input events and produces draw data and platform requests. Two
independent backend layers connect it to the rest of an application:

- **Renderer backend:** manages textures and draws `DrawData`.
- **Platform backend:** translates OS input events, applies cursor/IME/URL requests, provides
  clipboard access, and manages OS windows.

Each backend lives in its own crate depending on `ur-gui` and a single external library. Included
backends: `ur-gui-wgpu`, `ur-gui-ash`, and `ur-gui-winit`.

## Renderer contract

A renderer backend has three responsibilities.

### 1. Report capabilities

At initialization, call `Context::set_renderer(RendererCapabilities { ... })`:

| Field | Meaning |
| --- | --- |
| `dual_source_blending` | Device supports dual-source color blending (required for LCD subpixel text). |
| `max_texture_size` | Maximum texture dimension for atlas pages. |

Unlike Dear ImGui, two capabilities are mandatory rather than optional: per-draw-command base vertex
offsets, and dynamic texture creation, partial updates, and destruction. Requiring them removes
fallback paths from the core.

### 2. Apply texture requests

Process every entry in `FrameOutput::texture_requests` in order before rendering:

- **`Create`:** allocate a texture with the requested dimensions, format (`R8` or `RGBA8`), kind
  (`Coverage` or `Color`), and initial pixel data.
- **`Update`:** upload a list of dirty sub-rectangles.
- **`Destroy`:** free the texture.

Texture requests must be applied on every frame, even if the frame itself is not rendered, because
the core does not re-emit them. When an atlas page grows or promotes from `R8` to `RGBA8`, the core
emits a `Destroy` followed by a `Create` with the same `TextureId`, and all draw commands in that
frame target the new texture. Applications register their own textures with the renderer backend to
obtain a `TextureId`.

### 3. Draw `DrawData`

For the main viewport's `DrawData` (and each external viewport in `FrameOutput::viewports`):

1. Set the viewport and orthographic projection from `DrawData::pos` and `DrawData::size`. Disable
   back-face culling (triangle winding order is not uniform).
2. Upload vertex and index buffers.
3. Iterate draw commands: compute the pixel scissor via `DrawData::scissor` (skipping commands where
   it returns `None`), bind the command's texture, and issue an indexed draw using the command's
   base vertex. Invoke callback commands in order and restore pipeline state on reset markers.

Textures use bilinear filtering with clamp-to-edge addressing. Renderers must **not** apply
automatic linear/sRGB conversions on texture reads or framebuffer writes; use linear/UNORM texture
and render-target formats (`Bgra8Unorm`, `B8G8R8A8_UNORM`, etc.).

Atlas UVs are in texels (negated for text glyphs), while user texture UVs are normalized `[0, 1]`.
`draw::shader::TextureInfo` packs the per-texture metadata the shader needs to handle both.

Vertex layout, blending, and shader math are specified in [rendering.md](rendering.md). The core
ships the canonical shader in `draw::shader`, authored once in WGSL (uniform buffers) and compiled
to checked-in SPIR-V via `naga` (push constants for Vulkan); a unit test verifies the SPIR-V stays
in sync with the WGSL source. `ViewportInfo` converts `DrawData`'s per-viewport parameters
(projection, gamma, LCD subpixel order) into the uniform/push-constant block for either Y-up or
Y-down clip spaces.

### Dirty-region rendering

When `Config::track_changes` is enabled, `DrawData::changes` reports which screen rectangles differ
from the previous frame ([performance.md](performance.md#dirty-region-rendering)). Renderers may
ignore it, or use it in two ways:

- **Skip unchanged frames:** when `FrameOutput::is_unchanged` is `true`, no swapchain image needs to
  be acquired, drawn, or presented. `ViewportSurfaces` and `ViewportSwapchains` automatically apply
  this per external viewport.
- **Partial redraws:** `ur-gui-ash` provides `Renderer::render_changes` to re-render only the union
  of dirty regions accumulated since a swapchain image was last presented (requires creating the
  swapchain with `clipped = false` so preserved pixels remain intact).

Dirty regions represent the diff between consecutive frames. If a frame is dropped for any other
reason, or a window surface loses its contents (e.g., expose/resize), call
`Context::draw_everything()` so the next frame marks the entire viewport dirty.

### Target opacity

LCD subpixel text is only valid on opaque render targets. External OS viewports managed by ur-gui
are always opaque. For the main viewport, the default is opaque; if the host creates a transparent
window or composites the UI over another surface, call `Context::set_opaque(false)`. Output alpha is
premultiplied.

## Platform contract

### Input events

Push OS events into `Context::push_event(Event)`:

- Mouse position, buttons, wheel deltas, and hovered viewport (`Event::MouseViewport` for
  multi-viewport setups).
- Key presses/releases (`Key`) and active modifier flags (`Modifiers`).
- Committed text input (excluding control characters and shortcut chords).
- IME preedit composition (`Event::Compose` with preedit text and cursor range, rendered inline by
  text inputs).
- Window focus gained/lost.

Translation rules:

- `Key` reflects the key's meaning in the active keyboard layout (ignoring modifiers). For non-Latin
  layouts without Latin letters, fall back to physical key position so shortcuts like Ctrl+C still
  work on Cyrillic/Greek/etc. layouts.
- Track pressed keys by physical key so a key release always emits the same `Key` as its press, even
  if the keyboard layout or Num Lock changed while held.
- Report mouse wheel motion as `WheelDelta::Lines` or `WheelDelta::Pixels` matching the input device
  so touchpads scroll 1:1.

The core preserves Dear ImGui's event-queue staggering so rapid press-and-release pairs within a
single frame are both observed by widgets.

Before each frame, update display size and scale via `Context::set_display(size, scale)`. Timestamps
default to the system clock unless overridden with `Context::set_time`.

### Platform requests

After each frame, apply the requests on `FrameOutput`:

| Field | Action |
| --- | --- |
| `cursor` | Update the OS cursor shape (or hide it). |
| `text_input` | Enable/disable IME and position the IME candidate window at `cursor`. |
| `open_url` | Open the URL in the system browser. |
| `set_mouse_pos` | Warp the cursor (only emitted when `Config::navigation_moves_mouse` is enabled). |
| `save_settings` | Persist the string returned by `Context::save_settings()`. |

Clipboard reads happen synchronously mid-frame, so register an implementation of `Clipboard` via
`Context::set_clipboard`.

### Monitors and subpixel layout

Multi-viewport backends report monitor geometry, work areas, scale factors, and subpixel orders via
`Context::set_monitors`. Single-viewport backends report the main window's subpixel layout via
`Context::set_subpixels`.

### Idle loop and frame pacing

Map `FrameOutput::repaint` onto the event loop: redraw immediately (`Now`), wake at a deadline
(`After(Duration)`), or sleep until the next input event (`Idle`). Register a wake callback via
`Context::set_waker` so `RepaintHandle::request()` can wake the loop from background threads.

Normally, presenting a frame throttles `Repaint::Now` loops to the display refresh rate via vsync.
When `Config::track_changes` skips presenting unchanged frames, the platform backend must throttle
consecutive unchanged frames instead (`ur-gui-winit` sleeps for one monitor refresh interval after
two consecutive unchanged frames). Platform backends should also call `Context::draw_everything()`
when the OS requests an unsolicited redraw (expose).

## Multi-viewport

When the platform backend calls `Context::set_viewports_supported(true)`, ur-gui automatically
promotes windows dragged outside the main window (as well as overflowing popups, menus, and
tooltips) into separate OS windows, and merges them back when dragged inside.

Rather than Dear ImGui's platform callback tables, ur-gui communicates viewport state as plain data:

- `FrameOutput::viewports` lists every external viewport that should currently exist (position,
  size, scale, title, flags, and `DrawData`). Any OS window absent from the list should be closed.
  `FrameOutput::texture_requests` covers all viewports together.
- Report user- or OS-initiated changes via `Context::push_viewport_event` (move, resize, minimize,
  close, focus). Do not echo back positions/sizes that ur-gui itself just requested.
- Report main window movement via `Context::move_main_viewport`.
- Honor `FrameOutput::focus_viewport` to raise and focus a viewport (e.g., on Ctrl+Tab).

### Coordinates and mixed-DPI monitors

Positions are always in logical pixels relative to the main window's client origin, regardless of
whether multi-viewport is active (unlike Dear ImGui, which switches to desktop coordinates when
viewports are enabled). Moving the main OS window shifts external viewports' relative coordinates
accordingly.

Because each monitor applies a uniform scale to windows on it, mixed-DPI desktops do not form a
single seamless logical coordinate space. `ViewportOutput::monitor` identifies which monitor a
viewport's coordinates are anchored against. While dragging, ur-gui tracks the monitor under the
cursor; otherwise a viewport stays on its assigned monitor while it still overlaps it, avoiding
scale oscillation across monitor boundaries.

### Mouse tracking and external window appearance

While a mouse button is held, the backend should continue reporting cursor movement across the
desktop; `Event::MouseViewport` identifies the hovered viewport when known (otherwise ur-gui falls
back to the last focused viewport). Backends that only receive window-relative mouse events should
account for frame lag when dragging a window so cursor deltas do not jitter.

External viewports default to borderless OS windows using ur-gui's own title bar (enable
`Config::viewports_decoration` for native OS frames). Their corners are square and backgrounds
opaque. `Config::docking_transparent_window` applies only inside the main viewport.

## Included backends

### `ur-gui-wgpu`

- Built on `wgpu` 31.
- Borrows the application's `Device` and `Queue` and draws into a host-managed `RenderPass`. It
  never creates the device or main surface and never calls `queue.submit` for the main viewport.
- Call `Renderer::render` at most once per queue submission (subsequent calls overwrite staging
  buffers before the GPU executes the first).
- Rejects sRGB target formats explicitly; if your render target is sRGB, create a non-sRGB texture
  view (listed in `view_formats`) for ur-gui.
- Supports optional depth/stencil attachments and MSAA via `RendererOptions`.
- Provides `RenderCallback` for custom draw commands and `register_texture` / `replace_texture` /
  `unregister_texture` for application textures.
- Queries `wgpu::Features::DUAL_SOURCE_BLENDING` from the `Device` to report
  `RendererCapabilities::dual_source_blending` (the host must request the feature when creating the
  device to enable LCD text).
- `ViewportSurfaces` manages surfaces and rendering for external viewports (submitting per viewport
  without vsync wait, since the main window paces the loop).
- `Renderer::render_cut` handles transient size mismatches between `DrawData` and a freshly resized
  surface.

### `ur-gui-ash`

- Built on `ash` 0.38. Requires only Vulkan 1.0 core (or `VK_KHR_dynamic_rendering` / Vulkan 1.3
  when using `RenderTarget::dynamic`).
- Accepts the host's instance, physical device, device, and target (`VkRenderPass` or dynamic
  rendering formats) and records into host command buffers without submitting or synchronizing.
- Splits frames into `begin_frame` (records texture uploads outside a render pass) and `render`
  (records draw commands inside a render pass; may be called multiple times per frame).
- Reuses per-frame buffers and defers resource destruction according to
  `RendererOptions::frames_in_flight`, assuming the host waits on the corresponding fence before
  reusing that slot.
- Reports `dual_source_blending` from `RendererOptions::dual_source_blending` (Vulkan does not allow
  querying enabled features back from a `VkDevice`). Similarly, sRGB target validation is only
  performed automatically for dynamic rendering, where the format is known.
- Only viewport and scissor are dynamic state; `Renderer::render` documents every piece of command
  buffer state it touches.
- Allocates device memory directly (one allocation per texture and one or two per frame in flight),
  writing host-visible buffers directly where available.
- `set_target` rebuilds pipelines for a new target format without discarding textures. Call
  `destroy()` explicitly after waiting for GPU idle.
- `ViewportSwapchains` creates and presents swapchains for external viewports (the only component
  that submits and presents; requires `VK_KHR_swapchain` and host-created surfaces). Uses its own
  render pass and pipeline, independent of the host's main render target.

### `ur-gui-winit`

- Built on `winit` 0.30.
- Wraps one main `winit::window::Window` (host keeps ownership of both the window and event loop).
  Translates `WindowEvent`s, tracks display size and DPI scale, applies cursor/IME/URL requests,
  maps `Repaint` to `ControlFlow`, and maps single-finger touch input to left-button mouse events.
- Uses `Window::request_redraw` as a thread-safe waker for `RepaintHandle`.
- `SystemClipboard` implements `Clipboard` via `arboard`, using `smithay-clipboard` on Wayland
  (sharing winit's Wayland display connection, which requires `unsafe`).
- Detects monitor subpixel layouts (`subpixels.rs`) via fontconfig, X11, Wayland, and Windows on
  startup and display changes.
- Because `winit` requires creating windows inside the active event loop, call
  `Platform::show_viewports` from the event handler after `end_frame`.
- Wayland does not expose global window positioning, so multi-viewport is disabled on native Wayland
  (matching Dear ImGui). On Wayland, pass `x11` in the demo or force winit's X11 backend to use
  XWayland instead.
- Queries global cursor position and monitor work areas directly from X11 and Win32; on macOS,
  cursor positions derive from window coordinates and work areas currently default to full monitor
  bounds.
- Platform limits in `winit`: `ViewportFlags::NO_FOCUS_ON_CLICK` is honored on X11 only, and
  `ViewportOutput::parent` is honored on Windows only.

## Embedding in an existing application

ur-gui is designed to sit cleanly inside engines and tools that already own their window, event
loop, and graphics device:

- No backend takes ownership of the event loop or main window.
- Platform backends are optional: hosts can feed `input::Event` values directly from their own input
  layer (including OS key repeats).
- Renderer backends operate strictly on host-owned devices and command encoders/buffers.
- Check `FrameOutput::wants_mouse` and `FrameOutput::wants_keyboard` to decide whether to forward
  input to the underlying scene. (When `Config::keyboard_navigation` is enabled, `wants_keyboard`
  stays `true` while a ur-gui window has focus; clicking outside all windows clears focus.)

A native Win32 platform backend feeding events from a `WndProc` is the natural next addition for
embedded Windows tooling.

## Implementing a custom backend

A **renderer backend** is complete when it:

1. Reports accurate `RendererCapabilities`.
2. Applies `Create`, `Update`, and `Destroy` texture requests in order.
3. Renders `DrawData` using the vertex layout, blend state, and shader from [rendering.md](rendering.md).
4. Honors scissor rectangles, base vertices, and callback commands.
5. Optionally renders `FrameOutput::viewports`.

Validate custom renderers with `ur_gui_test::conformance`: implement `TestRenderer` against an
offscreen target to verify output against the software reference renderer across all test scenes.

A **platform backend** is complete when it:

1. Pushes mouse, keyboard, text, IME, and focus events.
2. Updates display size, scale factor, and (optionally) time each frame.
3. Applies cursor, IME, and URL requests, and supplies a `Clipboard`.
4. Reports monitors and subpixel layouts.
5. Honors `FrameOutput::repaint` and wires up `Context::set_waker`.
6. Optionally manages external OS viewports and emits `ViewportEvent`s.

Running `ur-gui-demo` serves as the end-to-end integration test for both backend types.
