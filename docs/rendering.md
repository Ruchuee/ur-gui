# Rendering and looks

## Draw model

ur-gui keeps Dear ImGui's draw model because it is what makes backends small:
the core tessellates everything on the CPU and hands the renderer indexed
triangles.

- **`DrawList`**: one per window, plus background and foreground lists. Holds a
  vertex buffer, an index buffer and a list of draw commands.
- **Vertex**: position (2 × `f32`), UV (2 × `f32`), color (RGBA8). 20 bytes. UVs
  into the atlas are in texels, and negative for text; UVs into the application's
  textures go from 0 to 1.
- **Index**: `u16`, with a base vertex per command so a list can exceed 65k
  vertices.
- **`DrawCmd`**: an index range, a clip rectangle, a texture, or a callback. Consecutive
  commands with the same clip rectangle and texture are merged as they are
  appended.
- **`DrawData`**: the draw lists of one viewport in back-to-front order, plus
  the display size, scale factor and per-viewport settings. It owns the
  geometry: adding a list swaps buffers with the previous frame's instead of
  copying or allocating.

There is one pipeline and one vertex format. Shapes, text, lines and shadows
all sample the same atlas page, so a typical window is a single draw call.

## Drawing API

A `DrawList` is only data. Drawing goes through a `Painter`, a short-lived
handle that borrows one draw list and the state all lists share (`DrawShared`:
lookup tables, tolerances, the atlas). Upstream's list has a pointer to that
state; here the borrow is explicit, and drawing text can update the glyph cache
without locks or copies.

Naming a shape returns a builder. Options are methods on it, and `stroke` or
`fill` draws it:

```rust
p.rect(rect).rounding(4.0).fill(color);
p.rect(rect).rounding(4.0).corners(Corners::TOP).outside().stroke(color, 1.0);
p.circle(center, 10.0).stroke(color, 2.0);
p.path().line_to(a).arc_to(center, 20.0, 0.0, PI).closed().stroke(color, 1.0);
p.text(pos, "Title").font(font).size(20.0).wrap_width(200.0).fill(color);
let size = p.text(pos, "Title").measure();
```

Everything `ImDrawList` offers is ported: lines, rectangles (rounded, per
corner), circles, n-gons, ellipses, triangles, quads, Bézier curves, polylines,
convex and concave fills, images, text, the path builder, clip rectangles,
textures, raw geometry (`mesh`), and the channel splitter used by tables. Pairs
of push and pop are closures: `with_clip_rect`, `with_texture`, `with_flags`,
`with_channels`, and `with_gradient` and `with_transform` for upstream's
`ShadeVerts*` helpers.

Antialiasing is upstream's. Filled shapes have a one-pixel fringe whose outer
vertices have zero alpha. Strokes are strips textured with prebaked lines, and
small rounded corners are prebaked as well. The fringe is one physical pixel
wide at any scale factor.

Differences from upstream:

- **Alignment is tested in physical pixels.** Rectangles and lines on the pixel
  grid are drawn without a fringe, sharp and with few triangles. Upstream only
  does this at whole-number scales. Drawing never moves geometry onto the grid;
  layout does.
- **Winding order does not matter.** Upstream needs clockwise polygons, and
  smooths or strokes the others on the wrong side.
- **Fully rounded rectangles are round.** Upstream keeps a pixel of straight
  edge.
- **Points in the same place are merged,** lines that turn back on themselves
  keep their width, and lines may have any number of points.
- **`ImDrawFlags_StrokeLegacy` is gone,** and with it the half-pixel offsets of
  versions before 1.93.

## Textures and blending

Each texture is one of two kinds, and the kind decides how a draw command using
it is blended.

**Coverage textures** hold how much of each pixel is covered: the font atlas,
with its glyphs, line textures, shadow ramp and white pixel. RGB carries
per-channel coverage. For greyscale content the three channels are equal; for
LCD glyphs they differ.

**Color textures** hold premultiplied RGBA: color glyph pages and images the
application registers.

For a vertex color `V` (straight alpha) and texel `T`:

```
coverage:  c    = T.rgb, and for text correct(T.rgb, luminance(V.rgb))
                                                       // gamma, see text.md
           src  = V.rgb * V.a * c
           mask = V.a * c                              // one factor per channel

color:     src  = T.rgb * V.rgb * V.a
           mask = T.a * V.a                            // same for all channels

blend:     dst.rgb = src + dst.rgb * (1 - mask)
```

`mask` has three components, which is why the blend needs **dual-source
blending**: the shader outputs `src` and `mask` as two colors and the blend
state uses the second as the destination factor. One pipeline state then covers
shapes, greyscale text, LCD text and images: the shader reads a texture's kind
from a uniform that is bound together with it.

`correct` leaves 0 and 1 unchanged and only applies to text, which has negative
UVs. That way shapes and text can still share a draw call.

Where dual-source blending is unavailable the backend uses ordinary
premultiplied blending with `mask.g` as alpha, and the core rasterizes
greyscale glyphs only. The data and the vertex format are identical; only the
blend state and the last line of the shader differ.

Blending happens in the framebuffer's own encoding, as in ImGui and on the web,
so translucent colors compose the way theme authors expect. Text gets its
gamma correction through `correct`.

## Gradients

Fills take a `Fill`: a solid color, a linear gradient with any number of stops,
or a radial gradient. Only the solid color exists until the looks milestone. Gradients are produced by tessellation: the shape is
split along the stop lines (or into rings) and the colors go into the
vertices. No shader support is needed. This generalizes
`AddRectFilledMultiColor`.

## Shadows

`DrawList` can draw a soft shadow for a rectangle (with rounding), a circle or
a convex shape, given an offset, blur radius, spread and color.

A shadow is a mesh around the shape whose UVs sample a falloff ramp baked into
the atlas. The ramp gives a smooth Gaussian-like edge from a handful of
vertices, and because it lives in the atlas, shadows batch with everything
else. The style has shadow settings for windows, popups, tooltips and menus.

## Animation

Animation is state per ID, advanced by frame time.

- `ui.animate(id, target, transition)` returns a value that moves toward
  `target` over the transition's duration and easing. Custom widgets use it
  directly.
- Built-in widgets animate hover and active colors, check marks, tree node
  arrows, window and popup fade-in, and scrolling to a target.
- Durations live in the style. Setting them to zero disables animation, which
  is also what tests do.
- A running animation asks for the next frame; a finished one releases its
  state. An idle UI has no animation state and requests no frames
  ([performance.md](performance.md)).

## Style and theme

`Style` is ImGui's style ported: every color and every size variable, the
`with_color` and `with_style` scopes, and the Dark, Light and Classic presets.
Existing ImGui themes translate field by field.

On top of that, ur-gui has its own default theme in dark and light variants,
designed for the things ImGui cannot do: shadows for depth, gradients,
animated state changes and well-rendered text. It is designed in the looks
milestone once the pieces it relies on exist.

`Style` is plain data and can be serialized with the optional `serde` feature.

## Draw callbacks

A draw command can be a callback instead of geometry, for applications that
need to change render state or draw their own content in the middle of a
window. The core only carries it: it is an `Arc<dyn Any + Send + Sync>` holding
a type that the backend defines, normally a closure that receives the backend's
own objects. That way its arguments can borrow, and draw data stays `Send`. A
second marker command asks the backend to restore its render state afterwards.
