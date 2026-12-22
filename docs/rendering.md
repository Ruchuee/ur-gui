# Rendering and styling

## Draw model

ur-gui preserves Dear ImGui's CPU-tessellated draw model to keep renderer backends small and
portable: the core emits indexed 2D triangle meshes that any graphics API can submit with a single
pipeline.

- **`DrawList`:** one per window, plus background and foreground lists. Holds vertex buffers, index
  buffers, and draw commands.
- **`Vertex`:** 20 bytes (position `2 × f32`, UV `2 × f32`, and packed RGBA8 color). UVs into
  atlas textures are in texels (negated for text glyphs); UVs into user textures are normalized
  `[0, 1]`.
- **Indices:** `u16`, paired with a per-command base vertex so a single draw list can exceed 65,535
  vertices.
- **`DrawCmd`:** either an indexed draw range (with clip rectangle, texture ID, and base vertex) or
  a user callback. Adjacent commands sharing the same clip rectangle and texture merge
  automatically.
- **`DrawData`:** the ordered list of draw buffers for one viewport, along with display bounds,
  scale factor, and shader parameters. `add_list` swaps buffers with the previous frame rather than
  copying or reallocating.

Because shapes, lines, shadows, and monochrome/LCD text all sample the same coverage atlas page, a
typical window renders in a single draw call.

## Drawing API

`DrawList` stores pure geometry data; drawing happens through `Painter`, a short-lived handle
borrowing a `DrawList` and shared rendering state (`DrawShared`: lookup tables, tessellation
tolerances, fonts, and the atlas). Making the borrow explicit lets text calls update the glyph cache
in place without locks or interior mutability.

Shape methods return builders finalized with `.stroke(...)` or `.fill(...)`:

```rust
p.rect(rect).rounding(4.0).fill(color);
p.rect(rect).rounding(4.0).corners(Corners::TOP).outside().stroke(color, 1.0);
p.circle(center, 10.0).stroke(color, 2.0);
p.path().line_to(a).arc_to(center, 20.0, 0.0, PI).closed().stroke(color, 1.0);
p.text(pos, "Title").font(font).size(20.0).wrap_width(200.0).fill(color);
let size = p.text(pos, "Title").measure();
```

All `ImDrawList` primitives are supported: lines, rounded rectangles (with per-corner flags),
circles, n-gons, ellipses, triangles, quads, Bézier curves, polylines, convex and concave fills,
images, text, the path builder, clip rectangles, texture overrides, raw meshes (`mesh`), and draw
channels. Push/pop pairs use closure scopes: `with_clip_rect`, `with_texture`, `with_flags`,
`with_channels`, plus `with_gradient` and `with_transform` (replacing upstream's `ShadeVerts*`
helpers).

Antialiasing follows Dear ImGui's approach: filled shapes add a 1-physical-pixel alpha fringe,
strokes sample prebaked antialiased line textures, and small rounded corners use prebaked corner
quads.

Notable improvements over upstream `ImDrawList`:

- **Physical-pixel alignment tests:** axis-aligned rectangles and lines that fall on physical pixel
  boundaries omit antialiasing fringes for sharp edges and fewer triangles, even at fractional DPI
  scales (upstream only checks logical-pixel alignment). Drawing never snaps geometry; layout does.
- **Winding-order independent:** polygons and strokes orient fringes correctly regardless of
  clockwise vs. counter-clockwise winding.
- **True full rounding:** pill/capsule rectangles round cleanly without upstream's 1 px flat seam.
- **Border-matched inner geometry:** resize grips, progress bars, and scrollbar tracks align flush
  under the stroke centerline so rounded borders leave no corner gaps.
- **Robust polylines:** coincident vertices merge cleanly, 180° path reversals preserve stroke width,
  and paths have no fixed point-count cap.
- **No legacy stroke mode:** `ImDrawFlags_StrokeLegacy` and its pre-1.93 half-pixel offsets were
  dropped.

## Textures and blending

Every texture has a `TextureKind` that determines how the fragment shader computes source color and
blend mask:

- **Coverage textures:** the font/shape atlas (glyphs, line strips, shadow ramp, white pixel). RGB
  stores per-channel coverage (`R = G = B` for greyscale; distinct channels for LCD glyphs).
- **Color textures:** premultiplied RGBA (color emoji pages and application-registered images).

Given straight-alpha vertex color `V` and sampled texel `T`:

```
coverage:  c    = T.rgb, with correct(T.rgb, luminance(V.rgb)) applied for text
                                                       // gamma correction, see text.md
           src  = V.rgb * V.a * c
           mask = V.a * c                              // per-channel blend factor

color:     src  = T.rgb * V.rgb * V.a
           mask = T.a * V.a                            // uniform across RGB

blend:     dst.rgb = src + dst.rgb * (1 - mask)
```

Because `mask` has independent R, G, and B components for LCD text, backends use **dual-source
blending**: the fragment shader outputs `src` and `mask`, and the pipeline blends destination color
by `1 - mask`. A single pipeline handles shapes, greyscale text, LCD text, and images, switching
behavior via a per-texture uniform/push-constant flag.

Because `correct(...)` leaves `0` and `1` unchanged and only runs on negative UVs (text), shapes and
text continue to batch in the same draw call.

On devices without dual-source blending, backends fall back to standard premultiplied alpha blending
using `mask.g`, and the core emits greyscale glyphs only. Vertex layout and draw commands are
identical.

Blending runs in framebuffer encoding (sRGB) rather than linear light, matching Dear ImGui and web
browsers so translucent colors compose intuitively. Text compensates for sRGB blending via
`correct(...)`. For BGR monitors (`DrawData::subpixels == Subpixels::Bgr`), the shader swaps `T.r`
and `T.b` before coverage correction.

## Gradients

Any `.fill(...)` accepts a `Fill`: either a solid `Color` or a multi-stop linear or radial
`Gradient`:

```rust
p.rect(rect).fill(Gradient::linear(rect.min, rect.max, [top, bottom]));
p.circle(center, 20.0).fill(Gradient::radial(
    center,
    20.0,
    &[(0.0, a), (0.7, b), (1.0, c)],
));
```

Gradients are evaluated during CPU tessellation: the shape is emitted white, its triangles are
subdivided along stop boundaries, and interpolated colors are written to vertex colors (radial
gradients subdivide angularly around the center). This requires no extra shader paths, works on
every shape and text primitive, and generalizes `AddRectFilledMultiColor`. Colors interpolate in
framebuffer space; coincident stop positions create hard edges.

## Shadows

Rectangles (rounded or square), circles, and convex polygons support soft drop shadows emitted
behind the shape:

```rust
let mut card = p.rect(rect).rounding(6.0);
card.shadow(Shadow::new(Color::BLACK.with_alpha(0.4), 16.0).offset([0.0, 6.0]));
card.fill(Color::WHITE);
```

`Shadow` follows CSS `box-shadow` semantics (color, blur radius, spread, offset) and excludes the
shape interior so translucent fills are not darkened by the shadow beneath them.

Shadows tessellate as a lightweight fringe mesh sampling a Gaussian falloff ramp baked into the
coverage atlas, so they batch alongside regular UI geometry. When a rectangle is larger than its
blur radius, vertices extrude cleanly outward from corner centers; smaller or concave cases fall
back to subtracting the shape interior from the full shadow footprint (~10× more geometry).

`Style::window_shadow` and `Style::popup_shadow` configure default drop shadows for windows,
popups, menus, and tooltips. External OS viewports omit ur-gui shadows because there is no backing
surface outside the OS window bounds.

## Animation

Animations track per-ID state updated by the context's animation clock:

- `ui.animate(id, target, transition)` interpolates smoothly toward `target` with a configurable
  duration and easing curve (`Transition`). `ui.button_color(...)` wraps this pattern for button-like
  hover/active color transitions.
- Built-in widgets animate four categories:

| Animation | `Style` field | Default |
| --- | --- | ---: |
| Hover and active color transitions | `hover_duration` | 0.10 s |
| Checkboxes, radio buttons, switches, active tab underline | `toggle_duration` | 0.15 s |
| Tree node and collapsing header foldout + disclosure arrow | `open_duration` | 0.20 s |
| Popup, menu, and window fade/scale entrance | `popup_duration` | 0.15 s |

- Setting any duration to `0.0` disables that category (Dear ImGui presets and most tests do this).
- Animations never block interaction: popups accept clicks immediately on frame 1, while folded-away
  tree content cannot be clicked.
- Collapsing a tree node continues running its body briefly while the fold animation finishes
  (disabled inside tables, where rows emit separately).
- Active animations request `Repaint::Now` and clean up their state upon completion, leaving zero
  per-frame state or CPU overhead at rest ([performance.md](performance.md)).

## Style and themes

`Style` carries over Dear ImGui's color palette (`Col`) and spacing/sizing variables (`StyleVar`),
along with `ui.with_color` and `ui.with_style` scopes. Existing ImGui themes port field-by-field
starting from `Style::imgui_with_colors`. Dear ImGui's classic presets are available as
`Style::imgui_dark()`, `Style::imgui_light()`, and `Style::imgui_classic()`.

The default theme, **Graphite**, provides `Style::dark()` (the initial `Context` style) and
`Style::light()`, plus `Style::dark_with_accent` and `Style::light_with_accent` to swap the accent
hue. Graphite uses neutral grey surfaces, reserves the accent color strictly for active/selected
controls, and uses soft shadows to separate overlapping surfaces. A unit test checks WCAG 2 contrast
ratios across all text/surface combinations in both dark and light variants.

Style extensions beyond Dear ImGui:

| Field / `Col` | Purpose |
| --- | --- |
| `slider_filled` | Fills slider tracks up to the current value instead of drawing a standalone thumb. |
| `tab_underline`, `Col::TabText` | Draws an underline indicator on the active tab and dims inactive tab labels. |
| `toggle_size`, `radio_mark_size` | Scales checkbox/radio controls independently of full frame height. |
| `window_title_weight` | Font weight override for window title bars. |
| `Col::CollapsingHeader*` | Separate palette for collapsing headers (decoupled from `Col::Header*` selection colors). |
| `Col::ComboArrowBg` | Allows combo-box arrows without a separate colored background box. |
| `window_shadow`, `popup_shadow`, `*_duration` | Shadow and animation parameters (see above). |

ImGui's presets configure these fields to preserve ImGui's traditional appearance.

## Draw callbacks

A `DrawCmd` can carry a custom render callback instead of geometry, allowing hosts to switch render
state or draw custom 3D/2D content inline inside a window. The core stores callbacks opaquely as
`Arc<dyn Any + Send + Sync>`, keeping `DrawData` `Send` while allowing each renderer backend to
define its own typed callback wrapper (such as `ur_gui_wgpu::RenderCallback` or
`ur_gui_ash::RenderCallback`). A subsequent reset-state marker command notifies the backend to
restore ur-gui's pipeline state before continuing.
