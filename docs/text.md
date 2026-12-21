# Text

Text is the part of ur-gui that departs furthest from Dear ImGui. Upstream
places one glyph per codepoint, has no gamma handling and no LCD antialiasing,
and offers a choice between blurry fractional positioning and pixel snapping.
ur-gui replaces the font code almost entirely and keeps only the shape of
ImGui 1.92's dynamic atlas: glyphs are rasterized on demand at whatever size is
asked for, and the atlas texture grows and updates incrementally.

## How it differs from upstream

| Dear ImGui | ur-gui |
| --- | --- |
| stb_truetype, or FreeType as a plug-in | One built-in rasterizer in pure Rust (skrifa and zeno). skrifa's hinting is a port of FreeType's. There is no loader plug-in interface. |
| Embeds the Proggy fonts | No font data in the crate. The default is the system UI font. |
| Sizes and advances are floats | Both are 26.6 fixed point, in steps of 1/64 px. A per-font option rounds them to whole pixels. |
| No gamma handling | Luminance-aware coverage correction with `gamma` and `contrast` controls. |
| Blurry fractional positions or pixel snapping | Horizontal subpixel positioning, cached per offset bin. |
| Greyscale antialiasing | LCD rendering on opaque targets, greyscale otherwise, chosen automatically. |
| One glyph per codepoint | Text shaping, with color emoji and variable fonts. |
| Fonts and glyph ranges set up by hand | System font lookup and fallback. |

## Dependencies

All pure Rust. These versions were resolved and built together on 2026-12-21;
skrifa, harfrust and fontique share `read-fonts` 0.47 and must be bumped
together.

| Crate | Version | Used for |
| --- | --- | --- |
| `skrifa` | 0.50 | Font parsing, metrics, charmaps, outline scaling, hinting (TrueType and PostScript interpreters, autohinter), variable font instances, color glyph and bitmap strike access |
| `zeno` | 0.3 | Scanline rasterizing of outlines into coverage masks |
| `harfrust` | 0.16 | Text shaping (a Rust port of HarfBuzz) |
| `fontique` | 0.14 | System font enumeration, family lookup, per-script fallback. Built with `fontconfig-dlopen` so Linux builds need no system library. Sets the minimum Rust version (1.96). |

| `unicode-bidi` | 0.3 | The direction of each part of a text |
| `unicode-linebreak` | 0.1 | Where lines may end |
| `unicode-segmentation` | 1.13 | What readers see as one character |
| `sys-locale` | 0.3 | The language of the user |

Scripts of characters come from harfrust. PNG decoding (for bitmap emoji) needs one
more small crate, chosen when its stage starts.

## Pipeline

```
string ─► itemize ─► shape ─► position ─► rasterize ─► atlas ─► quads
          (font       (glyph   (26.6 pen,   (outline,    (pack,    (draw
          fallback,   ids,     subpixel     hint,        upload)   list)
          direction)  advances) bin)        coverage)
```

Shaping results, the positions of glyphs and their images are all cached, so a string
that is shown every frame costs a hash lookup and a quad per glyph.

## Fonts

A font is requested as a **family stack** plus style: an ordered list of
families, a weight, a width, a slant and a size. Families come from three
places:

- font data the application provides (bytes or a file),
- the system, by family name (`"Segoe UI"`, `"Noto Sans"`),
- generic families (`SystemUi`, `Monospace`, `Emoji`).

If the application sets no font, the stack is `[SystemUi]`.

**Fallback.** When no family in the stack has a glyph for a cluster, the fonts of the
system are searched, one after the other:

- On Windows and macOS, first the one that the system recommends for the script of the
  cluster, then families known for their symbols, then what the interface of the system
  uses.
- With fontconfig, the families in the order that the user prefers them for
  `sans-serif`, then for `serif`. Asking it for a script is of little use: it answers
  with the font that has the most of its characters, which can be a bitmap font.
  Families that are known to have a bit of everything (GNU FreeFont, Unifont) come last.
- Chinese characters are looked up by language in both cases.

This replaces ImGui's merge mode and hand-written glyph ranges: other scripts and symbols
work without configuration. The search happens once per character. The first one can take
some 70 ms if there are hundreds of fonts, because each has to be opened.
`Fonts::use_system_fonts(false)` keeps an application to the fonts it brings.

Glyphs that only exist in color are passed over until color glyphs can be drawn. Emoji
come from fonts that have them as outlines, if there are any.

**Options per entry.** An entry of the stack (`FontEntry`) can be restricted to ranges of
characters, which is how icon fonts are mixed in, and can scale, move and space its
glyphs.

**Styles.** Bold and italic are not fonts to be added up front, but asked for when text is
drawn: `ui.with_bold`, `ui.with_italic`, `ui.with_font_weight(600, ..)`, or `.weight(..)`
and `.italic(..)` on `Painter::text`. A `Font` can have another weight as its normal one.
For each style, the best match of the family is used. Lines are as high as in the normal
style, whatever is in them.

**Variable fonts.** Weight, width and slant map onto variation axes when the font has them;
other axes can be set by tag. The optical size follows the font size in whole logical
pixels.

**Synthesized styles.** When a family has neither a matching static face nor an axis, bold
is made by moving the edges of the outline apart, and italic by slanting it. Both happen
after hinting. Bold letters only grow by whole pixels vertically if they are hinted, so
their horizontal edges stay sharp, and they take up more space unless the font is
monospaced.

**Language.** Some characters look different depending on the language, above all Chinese
ones in Chinese, Japanese and Korean. By default it is the language of the system, and
`Fonts::set_language` changes it. If that is none of these three, kana or hangul in the
same paragraph decide, and otherwise it is simplified Chinese.

The system font is the one of the user interface on Windows and macOS. On other
systems it is fontconfig's `sans-serif`, which is what users configure.
fontconfig also knows a `system-ui`, but few systems set it up, and without that
it returns a font for an arbitrary script.

System fonts are looked up when a font first needs them, which takes some 20 ms,
so an application that brings its own fonts does not pay for it. Their files are
memory-mapped.

If none of the families exist, the system font is used.

## Sizes

A size is the em size of the font, as in CSS and in design tools. In ImGui it is
the height of a line; here that comes from the font and is larger, about 17 px
for Inter at 14. The default is 14 px.

Sizes are 26.6 fixed point: units of 1/64 px.

- The requested logical size is multiplied by the viewport scale factor, then
  quantized to 1/64 px. Two requests that land on the same value share one set
  of rasterized glyphs.
- `round_size` rounds the physical size to whole pixels instead. Hinted fonts
  are designed for integer sizes, so this is the crispest option.
- Metrics (ascent, descent, line height) derive from the quantized size and are
  rounded to whole physical pixels, so baselines never sit between pixels.
- Glyphs are rasterized at up to 512 physical pixels and stretched beyond that,
  so that huge text does not fill the atlas.

## Shaping

Every run is shaped with harfrust: kerning, ligatures, mark positioning,
contextual forms, complex scripts. `Font::feature` turns OpenType features on and off.

- **Itemizing** splits a paragraph into runs of one font, one direction and one
  script, applying fallback per grapheme cluster. A space stays in the run before it.
- **Cache.** A paragraph, which is the text between two line breaks, is cached by its text,
  font, style, size and pixel density, along with its lines and the images of its glyphs.
  Measuring and drawing it shapes it once. Entries unused for 8 frames are dropped, and
  their memory goes to the next ones. Another wrapping width only breaks the lines anew.
- **Clusters** are kept alongside the glyphs so hit testing, selection and the
  text cursor work on what the user sees as characters. Text input moves by
  grapheme cluster.
- **Wrapping** uses the shaped advances and breaks where Unicode allows it (UAX #14):
  after spaces and hyphens, between Chinese characters, but not inside of "file.txt".
  Upstream breaks after any punctuation. A word that is too long for a line is cut between
  clusters. Letters keep the shape they have in the whole word then, as in CSS. Thai and
  other scripts without spaces would need a dictionary to break between words, and are cut
  like a long word.
- **Bidirectional text** (Arabic, Hebrew) is reordered line by line (UAX #9). The first
  letter with a direction decides about that of a paragraph. One that runs from right to
  left is aligned to the right edge of the text. The cursor and selection in such text
  are the last stage.

## Positioning

- Advances and pen positions are 26.6. A glyph is drawn at the pen position
  split into a whole pixel and a fraction.
- The fraction selects a **subpixel bin**: by default 4 horizontal bins for
  greyscale and 3 for LCD. Each bin is its own rasterization with the outline
  shifted by that amount, so glyphs keep their true spacing and stay sharp.
- Vertically, glyphs always sit on whole pixels. Hinting assumes a
  pixel-aligned baseline.
- `round_advances` rounds every advance to whole pixels and uses a single bin.
  This is the classic pixel-snapped look and the cheapest in atlas space.

## Rasterizing

1. **Scale and hint.** skrifa scales the outline to the quantized size and
   applies hinting.
2. **Coverage.** zeno rasterizes the outline to an 8-bit coverage mask at the
   bin's subpixel offset.
3. **Store.** The mask is packed into the atlas.

### Hinting

| Mode | Effect | Pairs with |
| --- | --- | --- |
| `Vertical` (default) | Snaps stems and heights to the pixel grid vertically only. Horizontal shapes and advances are untouched. | Subpixel positioning |
| `Full` | Also snaps horizontally. Advances change, so it implies `round_advances`. | Whole-pixel sizes |
| `None` | Outlines as designed. | Large sizes, high-density displays |

The font's own instructions are used when it has them, the autohinter
otherwise, following FreeType's selection rule. Either can be forced. One
exception: many fonts can only be hinted at whole sizes. At other sizes their
glyphs would come out larger or smaller than the space they have, so there the
autohinter takes over.

Two presets cover most uses: **Smooth** (vertical hinting, subpixel
positioning) and **Crisp** (full hinting, whole-pixel size and advances).

### LCD antialiasing

LCD rendering triples the horizontal resolution by addressing the red, green
and blue stripes of each pixel separately.

- The outline is rasterized at 3× horizontal resolution and run through a
  5-tap filter that spreads each sample over its neighbours, which is what
  keeps color fringes down. The result is one coverage value per color channel.
  (zeno has a subpixel mask format of its own, but it rasterizes three offset
  copies with no filter, so it is not used.)
- Blending a per-channel mask needs the renderer to blend each channel with its
  own factor. Backends do this with dual-source blending
  ([rendering.md](rendering.md)).
- A BGR panel uses the same masks with red and blue swapped at draw time.

**When LCD is used.** Per-channel coverage only makes sense when the pixels
being drawn are the pixels that reach the screen. It cannot be stored in a
single alpha channel, so it is wrong for any surface that is composited later.
The mode is therefore chosen per viewport, automatically:

| Condition | Mode |
| --- | --- |
| Renderer supports dual-source blending, the target is opaque, and the display has a known horizontal RGB or BGR layout | LCD |
| The target has alpha that is composited afterwards (a transparent OS window, an offscreen texture) | Greyscale |
| The renderer lacks dual-source blending | Greyscale |
| The subpixel layout is unknown or not striped (macOS, most OLED panels) | Greyscale |

Translucent ur-gui windows on an opaque target still get LCD text: the blend
reads the real pixels underneath. The application can force greyscale globally
or per window.

### Gamma

Coverage says how much of a pixel a glyph covers. Blending that linearly in
sRGB-encoded color, which is what a UI does when it draws into an ordinary
framebuffer, gives pixels that are half covered too little light. Light text on
a dark background comes out too thin, and dark text on a light one heavier than
it was designed. Blending in linear light would be correct, but changes how every
translucent color in the UI composes, and a host application does not always let
us choose the framebuffer format.

ur-gui keeps blending in the framebuffer's own encoding and corrects coverage
instead, the way Skia, DirectWrite and WebRender do: coverage is remapped as a
function of the text color's luminance so the result approximates a linear-light
blend. Two controls shape the curve:

- `gamma`: the exponent of the display that is corrected for. 1 is no
  correction, 2.2 all of it.
- `contrast`: extra weight for dark text, which is what makes small text read
  as solid.

For text of luminance *t*, the background is taken to be its opposite,
*b* = 1 − *t*. With coverage *c*:

```
c'   = c + c (1 - c) * contrast * b^gamma
out  = (b^gamma + (t^gamma - b^gamma) * c') ^ (1 / gamma)
mask = (out - b) / (t - b)
```

The defaults are a gamma of 1.4 and a contrast of 0.5. Measured on Inter at 10
and 12 px, white text gets 15 to 16% more coverage from that and black text
stays within 1% of what it had. The full correction would thin black text by 35
to 40%, which is right for the light but bad for reading. The values are in
`DrawData::text_gamma`.

The correction runs in the fragment shader on atlas coverage, not at
rasterization time. A glyph is rasterized once and looks right in any color,
including while a color animates, and the atlas does not need a copy per
color. The cost is that every renderer backend carries the same small shader
function, which the backend contract provides.

Only text is corrected. The smooth edges of shapes come partly from the atlas and
partly from vertex colors, which the shader cannot tell from translucency, and
the two have to look the same.

### Color glyphs

Color glyphs go to a separate atlas page that holds color rather than coverage
and are drawn without tinting (text alpha still applies). Three formats, in the
order they will land:

1. Bitmap strikes (sbix, CBDT): decode and scale.
2. COLR v0: solid-color layers, each a coverage mask.
3. COLR v1: gradients, transforms and compositing, painted by a small
   compositor over the coverage rasterizer.

## Atlas

- **Texel coordinates.** Vertices refer to the atlas in texels, not in fractions
  of its size, and nothing in it moves while a frame is built. So it can grow in
  the middle of a frame without invalidating what has been drawn before. Upstream
  moves everything and keeps the old texture for another frame.
- **On demand.** Glyphs are rasterized the first time they are drawn. Nothing
  is built up front and there are no glyph ranges to declare.
- **Key.** A cached glyph is identified by face, glyph id, size (26.6), subpixel
  bin and hinting, and later by antialiasing mode. A face includes variation coordinates
  and synthesis. Glyph ids, not codepoints, because shaping produces glyph ids.
- **Pages.** Coverage pages hold greyscale and LCD masks (RGBA8 when LCD can be
  used, R8 otherwise). Color pages hold color glyphs. A page grows until it
  reaches the renderer's maximum texture size, then another is added.
- **Packing.** A skyline packer written for the atlas replaces stb_rect_pack.
- **Eviction.** When the atlas is three quarters full at the start of a frame,
  sizes and faces that were not used in the last one are dropped, if that frees
  at least a fifth of it, and the rest is packed anew.
- **Uploads.** Changed rectangles are sent to the renderer as texture updates,
  never the whole texture ([backends.md](backends.md)). Only growing and
  repacking, which are rare, make a new one.
- **Other content.** The atlas also holds the white pixel, antialiased line
  textures, the shadow falloff ramp, and rectangles the application reserves
  (`Atlas::insert`).

## What became of `ImFontConfig`

| Upstream | ur-gui |
| --- | --- |
| `FontData`, `FontNo` | Font data added to the collection; face index. |
| `MergeMode`, `GlyphRanges`, `GlyphExcludeRanges` | Family stacks, automatic fallback, optional codepoint range per stack entry. |
| `SizePixels` | Size is chosen at use time. |
| `PixelSnapH` | `round_advances`. |
| `OversampleH`, `OversampleV` | Gone. Subpixel bins do this properly. |
| `GlyphOffset`, `GlyphMinAdvanceX`, `GlyphMaxAdvanceX`, `GlyphExtraAdvanceX` | Kept per stack entry (offset, advance clamp for icon fonts, letter spacing). |
| `RasterizerMultiply` | `gamma` and `contrast`. |
| `RasterizerDensity` | The viewport scale factor, applied automatically. |
| `EllipsisChar` | Kept. |
| FreeType flags: `NoHinting`, `LightHinting`, `MonoHinting`, `NoAutoHint`, `ForceAutoHint` | `Hinting` mode and hint engine choice. |
| FreeType flags: `Bold`, `Oblique` | Font style, with synthesis when needed. |
| FreeType flag: `Monochrome` | Antialiasing off. |
| FreeType flags: `LoadColor`, `Bitmap` | Always on. |

## Stages

Text lands in this order. Each stage leaves text usable.

1. *Done.* Fonts from data, from the system by name, and the system UI default;
   greyscale rasterizing with vertical hinting; 26.6 sizes; subpixel bins; the
   atlas and texture updates; layout and wrapping with one glyph per codepoint.
2. *Done.* Gamma correction; full hinting; whole-pixel size and advance options.
3. *Done.* Shaping and its cache; fallback for scripts that no family in the stack has;
   weight, width and slant, with variable fonts and synthesized styles; the
   options per stack entry; Unicode line breaking; right-to-left text on display.
4. LCD antialiasing; antialiasing off.
5. Color glyphs.
6. The cursor and selection in right-to-left text, and grapheme-aware editing.
