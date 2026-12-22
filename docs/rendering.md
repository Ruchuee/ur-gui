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
- **What is inside of a border follows it around the corners.** Resize grips,
  progress bars and scrollbar tracks end below the middle of the border, which
  is drawn over them. Upstream gives them the outer radius, which leaves a gap
  in the corners.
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
from a constant that is set together with it.

`correct` leaves 0 and 1 unchanged and only applies to text, which has negative
UVs. That way shapes and text can still share a draw call.

Where dual-source blending is unavailable the backend uses ordinary
premultiplied blending with `mask.g` as alpha, and the core rasterizes
greyscale glyphs only. The data and the vertex format are identical; only the
blend state and the last line of the shader differ.

Blending happens in the framebuffer's own encoding, as in ImGui and on the web,
so translucent colors compose the way theme authors expect. Text gets its
gamma correction through `correct`. On a screen whose stripes are blue, green and red,
`T.r` and `T.b` are swapped before that (`DrawData::subpixels`).

## Gradients

Fills take a `Fill`: a solid color, or a `Gradient`, which is linear or radial and has any number
of stops.

```rust
p.rect(rect).fill(Gradient::linear(rect.min, rect.max, [top, bottom]));
p.circle(center, 20.0).fill(Gradient::radial(center, 20.0, &[(0.0, a), (0.7, b), (1.0, c)]));
```

Gradients are produced by tessellation: the shape is drawn in white, its triangles are cut along
the stop lines, and the colors go into the vertices. A radial gradient is a linear one in each of
some directions around its center, between which a circle is almost straight. No shader support is
needed, and every shape and text can be filled that way. This generalizes
`AddRectFilledMultiColor`. Colors are blended in the framebuffer's encoding. If two stops are in the
same place, the edge between them is hard and not smoothed.

## Shadows

Rectangles (with rounding), circles and convex shapes can have a soft shadow, which is drawn before
the shape:

```rust
let mut card = p.rect(rect).rounding(6.0);
card.shadow(Shadow::new(Color::BLACK.with_alpha(0.4), 16.0).offset([0.0, 6.0]));
card.fill(Color::WHITE);
```

The parameters are those of `box-shadow` in CSS: offset, blur, spread and color. As there, nothing
is drawn where the shape is, so that translucent shapes do not get darker.

A shadow is a mesh around the shape whose UVs sample a falloff ramp baked into
the atlas. The ramp is the profile of a Gaussian blur, so a handful of
vertices is enough, and because it lives in the atlas, shadows batch with everything
else. For a rectangle that is larger than the blur, the mesh goes from its edge outward, along rays
from the center of each corner. In all other cases, the shape is cut out of the
whole shadow, which costs some ten times as much.

The style has a shadow for windows (`window_shadow`) and one for popups, menus and tooltips
(`popup_shadow`). A window outside of the application's window has none, since there is no place for
it.

## Animation

Animation is state per ID, advanced by frame time.

- `ui.animate(id, target, transition)` returns a value that moves toward
  `target` over the transition's duration and easing. Custom widgets use it
  directly. `ui.button_color(id, button, ..)` does it for the colors of something that is used like a
  button.
- Built-in widgets animate:

  | What | Duration in `Style` | Default |
  | --- | --- | ---: |
  | Colors that change when the mouse comes, presses or goes | `hover_duration` | 0.1 s |
  | Check marks, radio buttons, switches, the line below the selected tab | `toggle_duration` | 0.15 s |
  | Tree nodes and collapsing headers, whose content unfolds, and their arrows | `open_duration` | 0.2 s |
  | Popups, menus and windows, which fade in and grow a little from where they were opened | `popup_duration` | 0.15 s |

- Setting a duration to zero disables the animation, which is also what most tests do, and what the
  styles of Dear ImGui have.
- Nobody has to wait for an animation. A popup can be used from its first frame on, and only looks as
  if it was still coming. What is folded away cannot be clicked.
- The content of a node is still asked for while it folds up. In tables nothing unfolds, because rows
  are drawn separately, and what is closed is gone at once.
- A running animation asks for the next frame; a finished one releases its
  state. An idle UI has no animation state and requests no frames
  ([performance.md](performance.md)). What is known about a widget is only that it is on its way: one
  that is not known is at rest.

## Style and theme

`Style` is ImGui's style ported: every color and every size variable, and the
`with_color` and `with_style` scopes. Existing ImGui themes translate field by field, starting from
`Style::imgui_with_colors`. ImGui's own looks are `Style::imgui_dark()`, `imgui_light()` and
`imgui_classic()`.

The default look is ur-gui's own, "Graphite": `Style::dark()`, which is what a `Context` starts
with, and `Style::light()`. Surfaces are neutral gray. One accent color marks what is chosen,
switched on or in use, and nothing else; `Style::dark_with_accent` and `light_with_accent` replace
it. Shadows lift what is in front of something else. A test makes sure that text can be read on
everything it can be on, with the contrast that the W3C recommends.

Some things that it needs are not in ImGui's style:

| Field or color | What it does |
| --- | --- |
| `slider_filled` | Sliders are filled up to the value instead of having a grab. |
| `tab_underline`, `TabText` | The selected tab has a line below it, and the others fainter text. |
| `toggle_size`, `radio_mark_size` | Checkboxes and radio buttons can be smaller than other widgets. |
| `window_title_weight` | Titles are heavier. |
| `CollapsingHeader` and its variants | Headers do not have the color of what is selected. |
| `ComboArrowBg` | The arrow of a combo box needs no background of its own. |
| `window_shadow`, `popup_shadow`, durations | See above. |

The styles of ImGui set them so that they look as they do there.

`Style` is plain data and can be serialized with the optional `serde` feature.

## Draw callbacks

A draw command can be a callback instead of geometry, for applications that
need to change render state or draw their own content in the middle of a
window. The core only carries it: it is an `Arc<dyn Any + Send + Sync>` holding
a type that the backend defines, normally a closure that receives the backend's
own objects. That way its arguments can borrow, and draw data stays `Send`. A
second marker command asks the backend to restore its render state afterwards.
