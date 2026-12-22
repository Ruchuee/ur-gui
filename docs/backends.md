# Backends

The core produces data and consumes events. Two kinds of backend connect it to
the outside, and an application picks one of each or writes its own:

- A **renderer backend** draws `DrawData` and manages textures.
- A **platform backend** delivers input, applies cursor and IME requests, provides the
  clipboard, and owns OS windows.

Each is a separate crate that depends on `ur-gui` and on one external library.
The core depends on neither. The first three are `ur-gui-wgpu`, `ur-gui-ash`
and `ur-gui-winit`.

`ur-gui-wgpu` and `ur-gui-ash` implement the renderer contract for one viewport,
and `ur-gui-winit` the parts of the platform contract about input, the cursor, input
methods, the clipboard and idling. Signatures of what does not exist yet are sketches.

## Renderer contract

A renderer has three jobs.

### 1. Report capabilities

Once, at setup, to the context, as `RendererCapabilities`:

| Capability | Meaning |
| --- | --- |
| `dual_source_blending` | Per-channel blend factors are available. Enables LCD text. |
| `max_texture_size` | Upper bound for an atlas page. |
| `viewports` | The renderer can draw into additional OS windows. Added with multi-viewport. |

Two things that are optional upstream are mandatory here, because every modern
API has them and it removes two code paths from the core: a base vertex per
draw command, and textures that can be created, updated in part and destroyed
at any time.

### 2. Apply texture requests

Each `FrameOutput` lists texture requests, to be applied before drawing:

- **Create** a texture of a given size, format (`R8` or `RGBA8`) and kind
  (coverage or color), with initial pixels.
- **Update** a list of rectangles with new pixels.
- **Destroy** a texture.

The requests of every frame have to be applied, even if it is not drawn: the core
does not repeat them.

Requests are applied in order. When the atlas changes its size, a texture is
destroyed and another one created with the same ID; everything drawn in that
frame is meant for the new one. Apart from that, the core never asks for a
whole-texture upload after creation. Applications
register their own images with the renderer and get a `TextureId` back.

### 3. Draw

For each viewport's `DrawData`:

1. Set the viewport and an orthographic projection from the display position
   and size. Draw both sides of triangles: their winding order is not
   consistent.
2. Upload the vertex and index buffers.
3. For each draw command: set the scissor rectangle, bind the texture, draw the
   index range with its base vertex. `DrawData::scissor` converts a command's
   clip rectangle to pixels, so that all backends round it the same way; skip
   the command when it returns nothing. Callback commands are invoked instead.

Textures are sampled with bilinear filtering and clamped to their edge. The
renderer never converts between linear and sRGB: neither in textures nor in the
target.

UVs are in texels for textures of the core and from 0 to 1 for those of the
application, and negated for text. `draw::shader::TextureInfo` holds what the
shader needs to know about a texture to deal with that.

The vertex layout, the blend state and the fragment shader are specified in
[rendering.md](rendering.md). ur-gui provides the shader in `draw::shader`,
including the coverage correction function, so that every backend produces the
same pixels. It is written once, in WGSL. The SPIR-V for Vulkan is compiled from
the same source with naga and checked in; a test fails when it is out of date.
The two differ in how the shader gets its constants: from uniform buffers in
WGSL, from push constants in SPIR-V. Per-viewport values (projection, gamma
settings, LCD channel order) arrive in `DrawData`, and `ViewportInfo` converts
them to what the shader expects, for clip spaces with either direction of Y.

### Target alpha

Whether a render target is opaque decides whether LCD text is allowed. The
platform backend knows this for windows it creates. When a host renders ur-gui
into its own target, the host states it. The default is opaque.

## Platform contract

### Input

The platform backend pushes events into the context's queue:

- mouse position, buttons, wheel, and which viewport the mouse is over,
- key presses and releases as `Key` values, and the modifiers that are held,
- text input, without control characters and without what shortcuts would type,
- IME composition: the in-progress text and its cursor, so composition is
  drawn inline (upstream only positions the IME window),
- window focus gained and lost.

Events are values of `input::Event`. Three rules for translating them:

- A `Key` is named after what the key does in the current layout, regardless of
  modifiers. Where a layout has no Latin letters, the position decides, so that
  Ctrl+C works on a Cyrillic keyboard.
- A key is released as what it was pressed as, even if the layout has changed
  in between. Otherwise it would seem to be held forever.
- Wheel movement is reported in notches or in pixels, whichever the device
  has, so that touchpads can scroll exactly as far as the fingers move.

The core keeps upstream's event queue behavior: events are applied in order and
spread over frames when needed so that a press and release in the same frame
are both seen.

Before each frame the backend also sets the display size and the scale factor. The
time comes from the system unless the host sets it.

### Requests

After each frame the backend applies what `FrameOutput` asks for:

| Field | What to do |
| --- | --- |
| `cursor` | Change the shape of the mouse cursor. |
| `text_input` | While it is there, turn on the input method and put its window next to the given rectangle. |
| `open_url` | Open the address in the browser. |
| `set_mouse_pos` | Move the mouse. Only if `Config::navigation_moves_mouse` is on. |
| `save_settings` | Store what `Context::save_settings` returns. |

The clipboard is not a request, because pasting needs an answer within the frame. It is an
implementation of the trait `Clipboard`, which the application hands to
`Context::set_clipboard`.

### Monitors

The backend reports each monitor's bounds, work area, scale factor and
subpixel layout. The layout feeds the LCD decision in [text.md](text.md).

### Idle

The backend maps the frame's repaint hint onto its event loop: redraw now, wake
at a deadline, or wait for input. It also provides the waker behind
`RepaintHandle` so other threads can request a frame.

## Multi-viewport

With viewports enabled, a ur-gui window dragged outside the main window gets an
OS window of its own. Two traits carry this, mirroring the function tables in
upstream's `ImGuiPlatformIO`:

```rust
pub trait PlatformViewports {
    fn create_window(&mut self, viewport: &Viewport);
    fn destroy_window(&mut self, id: ViewportId);
    fn show_window(&mut self, id: ViewportId);
    fn set_pos(&mut self, id: ViewportId, pos: Vec2);
    fn set_size(&mut self, id: ViewportId, size: Vec2);
    fn set_focus(&mut self, id: ViewportId);
    fn set_title(&mut self, id: ViewportId, title: &str);
    fn set_alpha(&mut self, id: ViewportId, alpha: f32);
    fn state(&self, id: ViewportId) -> ViewportState; // pos, size, focused, minimized, scale
}

pub trait RendererViewports {
    fn create_window(&mut self, viewport: &Viewport);
    fn destroy_window(&mut self, id: ViewportId);
    fn set_size(&mut self, id: ViewportId, size: Vec2);
    fn render(&mut self, id: ViewportId, draw_data: &DrawData);
    fn present(&mut self, id: ViewportId);
}
```

The core decides which viewports should exist; a helper applies those
decisions through the two traits each frame. Applications that only use the
main viewport never touch them.

## ur-gui-wgpu

- Built on wgpu 31.
- Uses a `Device` and `Queue` the application created, and draws into a
  `RenderPass` the application began. It never creates the device or the main
  surface, and never submits.
- `Renderer::render` may be called once per submission, because the uploads of
  a second call would overwrite those of the first before the GPU has run.
- The target must not have an sRGB format; the renderer refuses it instead of
  blending differently. A host with an sRGB texture draws through a view with
  the other format.
- A pass may have a depth and stencil attachment or be multisampled, if the
  options say so.
- Applications draw their own content with a `RenderCallback`, and register
  textures to get a `TextureId`.
- Dual-source blending is the wgpu feature `DUAL_SOURCE_BLENDING`. The
  application has to request it when creating the device; the backend checks
  the device and reports the capability either way.
- For multi-viewport it creates and configures surfaces for the additional
  windows.

## ur-gui-ash

- Built on ash 0.38. Needs Vulkan 1.0 and no extensions; with dynamic rendering
  as the target, the device needs that feature.
- For engines that own their Vulkan state. The host passes in its instance,
  device and either a render pass or dynamic rendering formats, and hands over
  command buffers to record into. The backend creates only its own pipeline,
  descriptor pools, buffers and textures, and never submits or waits.
- A frame has two parts, because Vulkan cannot copy to textures inside a render
  pass: `begin_frame` applies the texture requests outside of one, and `render`
  draws inside of one. `render` may be called several times per frame.
- The host says how many frames it keeps in flight, and promises that the GPU is
  done with the frame that `begin_frame` was called for that many calls ago.
  Buffers are reused, and whatever was replaced is destroyed, on that promise.
- Dual-source blending is the device feature `dualSrcBlend`, enabled by the
  host at device creation. A device cannot be asked for its features, so the host
  states it in the options, and the backend reports the capability.
- The format of a render pass cannot be found out either, so only for dynamic
  rendering does the backend refuse sRGB formats by itself.
- Viewport and scissor are the only dynamic state. The documentation of `render`
  lists what it changes, so a host can restore its own state after the call.
- Memory comes from the device directly: one allocation per texture and one or
  two per frame in flight. Buffers are written to GPU memory directly where the
  CPU can reach it.
- `set_target` changes the target's format without losing the textures.
- It is destroyed explicitly, since only the host knows when the GPU is done.
- For multi-viewport it creates swapchains for the additional windows.

## ur-gui-winit

- Built on winit 0.30, the current stable line (0.31 is in beta).
- winit only allows windows to be created from inside the event loop, so
  viewport window requests are applied in the event handler.
- A `Platform` belongs to a window. It passes `WindowEvent`s on as `Event`s, tells
  the context the size and scale factor, sets the cursor, requests frames and
  returns how long the event loop may sleep. It turns on input methods where text is typed,
  and opens links. Touch and monitors are added with the milestones that need them.
- `Window::request_redraw` can be called from any thread, which makes it the waker for
  `RepaintHandle`.
- winit has no clipboard. `SystemClipboard` is one for `Context::set_clipboard`, made with
  arboard, and on Wayland with smithay-clipboard. There, only a program whose window has the
  focus gets to see the clipboard, so it has to use winit's connection. Handing that over is
  the only `unsafe` in the crate.
- Nor does winit report the subpixel layout. The backend will add small per-OS queries.
- Multi-viewport needs global window positions, which Wayland does not
  provide. On Wayland the backend does not advertise viewports; X11, Windows
  and macOS do. Upstream has the same limit.

## Running inside a host

ur-gui is meant to work inside an application that owns everything: the event
loop, the window, the device, the frame. This shapes the contract:

- No backend takes ownership of the loop or the main window.
- No platform backend is required. A host can translate its own events into
  ur-gui events; the event API is public and small.
- Renderer backends work entirely with objects the host passes in.
- `FrameOutput` says whether the UI wants the mouse and the keyboard, so the
  host can keep the rest. With keyboard navigation, it wants the keyboard for as long as
  one of its windows has the focus. A click next to all windows takes that away, and
  `Config::keyboard_navigation` turns it off.
- Keys that repeat while they are held come as events from the host, like the first press.

A Win32 platform backend that feeds events from a window procedure is the
natural next platform backend for this use.

## Writing a backend

A renderer backend is done when it:

1. reports its capabilities,
2. applies create, update and destroy texture requests,
3. draws `DrawData` with the specified vertex layout, blend state and shader,
4. honors scissor rectangles, base vertices and callback commands,
5. optionally implements `RendererViewports`.

`ur_gui_test::conformance` tests the first three and most of the fourth. A
backend implements `TestRenderer` for a target in memory and is compared with the
software renderer.

A platform backend is done when it:

1. pushes mouse, keyboard, text, IME and focus events,
2. sets display size, scale factor and time each frame,
3. applies cursor, IME and URL requests, and has a `Clipboard`,
4. reports monitors,
5. honors the repaint hint and provides a waker,
6. optionally implements `PlatformViewports`.

The demo crate is the acceptance test for both.
