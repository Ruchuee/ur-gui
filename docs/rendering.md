# Rendering and looks

## Draw model

ur-gui keeps Dear ImGui's draw model because it is what makes backends small:
the core tessellates everything on the CPU and hands the renderer indexed
triangles.

- **`DrawList`**: one per window, plus background and foreground lists. Holds a
  vertex buffer, an index buffer and a list of draw commands.
- **Vertex**: position (2 × `f32`), UV (2 × `f32`), color (RGBA8). 20 bytes.
- **Index**: `u16`, with a base vertex per command so a list can exceed 65k
  vertices.
- **`DrawCmd`**: an index range, a clip rectangle, a texture. Consecutive
  commands with the same clip rectangle and texture are merged as they are
  appended.
- **`DrawData`**: the draw lists of one viewport in back-to-front order, plus
  the display size, scale factor and per-viewport settings.

There is one pipeline and one vertex format. Shapes, text, lines and shadows
all sample the same atlas page, so a typical window is a single draw call.

## DrawList API

Everything `ImDrawList` offers is ported: lines, rectangles (rounded, per
corner), circles, n-gons, ellipses, triangles, quads, Bézier curves, polylines,
convex and concave fills, images, text, the path builder, clip rectangle and
texture stacks, and the channel splitter used by tables and columns.

Antialiasing is upstream's: a one-pixel fringe whose outer vertices have zero
alpha, and prebaked line textures in the atlas for thin lines. The fringe is one
physical pixel wide at any scale factor.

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
coverage:  c    = correct(T.rgb, luminance(V.rgb))     // gamma, see text.md
           src  = V.rgb * V.a * c
           mask = V.a * c                              // one factor per channel

color:     src  = T.rgb * V.rgb * V.a
           mask = T.a * V.a                            // same for all channels

blend:     dst.rgb = src + dst.rgb * (1 - mask)
```

`mask` has three components, which is why the blend needs **dual-source
blending**: the shader outputs `src` and `mask` as two colors and the blend
state uses the second as the destination factor. One pipeline state then covers
shapes, greyscale text, LCD text and images.

`correct` leaves 0 and 1 unchanged, so solid shapes, which sample the white
pixel, are unaffected. Only partially covered texels, glyph edges and
antialiased lines, are adjusted.

Where dual-source blending is unavailable the backend uses ordinary
premultiplied blending with `mask.g` as alpha, and the core rasterizes
greyscale glyphs only. The data and the vertex format are identical; only the
blend state and the last line of the shader differ.

Blending happens in the framebuffer's own encoding, as in ImGui and on the web,
so translucent colors compose the way theme authors expect. Text gets its
gamma correction through `correct`.

## Gradients

Fills take a brush: a solid color, a linear gradient with any number of stops,
or a radial gradient. Gradients are produced by tessellation: the shape is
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
window. The callback receives a backend-specific context. A second marker
command asks the backend to restore its render state afterwards.
