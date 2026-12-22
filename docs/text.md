# Text pipeline

Text rendering is where ur-gui diverges most from Dear ImGui. Upstream maps one glyph per
codepoint, lacks gamma correction and LCD subpixel antialiasing, and forces a trade-off between
blurry fractional positioning and coarse integer snapping. ur-gui replaces the font subsystem with
a pure-Rust text stack while keeping the dynamic atlas model introduced in ImGui 1.92: glyphs are
rasterized on demand at any requested size, and atlas textures grow and update incrementally.

## Comparison with Dear ImGui

| Dear ImGui | ur-gui |
| --- | --- |
| `stb_truetype` or optional FreeType plugin | Built-in pure-Rust rasterizer (`skrifa` + `zeno`, including a Rust port of FreeType's hinting). No loader plugin interface. |
| Embeds `ProggyClean` / `ProggyForever` | No embedded font binaries; defaults to the system UI font. |
| Float sizes and advances | 26.6 fixed point (1/64 px), with per-font integer-rounding options. |
| No gamma handling | Luminance-aware coverage correction in the fragment shader (`gamma`, `contrast`). |
| Blurry fractional positioning or whole-pixel snapping | Horizontal subpixel offset bins cached in the atlas. |
| Greyscale antialiasing only | Automatic LCD subpixel AA on opaque targets, greyscale otherwise. |
| One glyph per codepoint | Full OpenType shaping, color emoji, and variable fonts. |
| Manual font merging and glyph ranges | Family stacks, system font lookup, and automatic per-script fallback. |

## Dependencies

The entire text stack is pure Rust. `skrifa`, `harfrust`, and `fontique` share `read-fonts` 0.47
and must be upgraded together.

| Crate | Version | Role |
| --- | --- | --- |
| `skrifa` | 0.50 | Font parsing, metrics, charmaps, outline scaling, TrueType/PostScript hinting, autohinting, variable instances, color glyph and bitmap strike access |
| `zeno` | 0.3 | Scanline outline rasterization into coverage masks |
| `harfrust` | 0.16 | OpenType shaping and script properties (Rust port of HarfBuzz) |
| `fontique` | 0.14 | System font enumeration, family lookup, and per-script fallback. Uses `fontconfig-dlopen` on Linux so no system `-dev` library is needed at build time. Sets the 1.96 MSRV. |
| `unicode-bidi` | 0.3 | Bidirectional text analysis (UAX #9) |
| `unicode-linebreak` | 0.1 | Line break opportunities (UAX #14) |
| `unicode-segmentation` | 1.13 | Grapheme cluster boundaries |
| `sys-locale` | 0.3 | System locale detection for CJK variant selection |
| `unicode-properties` | 0.1 | Emoji presentation properties |
| `png` | 0.18 | Decoding PNG-based color emoji strikes |

## Pipeline

```
string ─► itemize ─► shape ─► position ─► rasterize ─► atlas ─► quads
          (fallback,  (glyph   (26.6 pen,   (outline,    (pack,    (draw
          direction)  ids,     subpixel     hint,        upload)   list)
                      advances) bin)        coverage)
```

Shaping results, glyph positions, and rasterized bitmaps are cached across frames, reducing steady
text rendering to a cache lookup and quad emission.

## Fonts

Fonts are specified as a **family stack** plus style attributes (weight, width, slant, and size).
Families can reference:

- application-provided font bytes or files,
- system font families by name (e.g., `"Segoe UI"`, `"Noto Sans"`),
- generic families (`Family::SystemUi`, `Family::Monospace`, `Family::Emoji`).

When no font is configured, the default stack is `[Family::SystemUi]`.

### Fallback

If no family in the stack covers a grapheme cluster, ur-gui falls back to system fonts:

- **Windows and macOS:** queries the OS-recommended fallback for the cluster's script, followed by
  symbol families and the system UI font.
- **Linux (fontconfig):** walks the user's configured `sans-serif` preference list, then `serif`,
  with broad catch-all fonts (GNU FreeFont, Unifont) last. Querying fontconfig directly by script
  often returns bitmap fonts with the largest codepoint coverage, so preference order produces
  better results.
- **CJK characters:** resolved using the active language locale on all platforms.

Fallback replaces ImGui's merge mode and manual glyph ranges: multilingual text and symbols work out
of the box. Uncached characters trigger a one-time fallback scan (the initial scan can take ~70 ms
on systems with hundreds of installed fonts because faces are inspected lazily). Call
`Fonts::use_system_fonts(false)` to restrict font resolution strictly to application-bundled fonts.

### Emoji and symbols

Characters with default emoji presentation resolve from the first stack family providing a color
glyph, falling back to the system emoji font. Dual-presentation characters (such as `❤`) render as
monochrome outline symbols unless followed by the emoji variation selector (`U+FE0F`), falling back
to color only if no outline glyph exists. Spaces immediately following an emoji use the surrounding
text font rather than the emoji font's wide space.

### Per-entry options

Each `FontEntry` in a stack can be restricted to specific Unicode codepoint ranges (useful for icon
fonts) and can apply per-entry scaling, positional offset, min/max advance clamping, and letter
spacing.

### Styles, variable fonts, and synthesis

Bold, italic, and arbitrary weights are scoped attributes rather than separately registered font
handles: use `ui.with_bold`, `ui.with_italic`, `ui.with_font_weight(Weight::SEMI_BOLD, ...)`, or
`.weight(...)` / `.italic(...)` on `Painter::text`. Each request resolves the best-matching face in
the family while keeping line height consistent with the font's regular style.

- **Variable fonts:** weight, width, and slant map automatically to standard variation axes when
  present; custom axes can be set via `Font::axis`. Optical size tracks the requested logical pixel
  size (rounded to whole pixels).
- **Synthetic styles:** if a family lacks a matching static face or variation axis, bold is
  synthesized by dilating outlines and italic by slanting them, both applied after hinting. Hinted
  synthetic bold expands vertically only by whole pixels to keep horizontal stems crisp, and widens
  advances except on monospace faces.

### CJK locale and system font loading

Han characters vary across Chinese, Japanese, and Korean. By default, ur-gui uses the system locale
(overridable via `Fonts::set_language`). If the system locale is not CJK, the presence of kana or
hangul in the same paragraph selects Japanese or Korean, defaulting to Simplified Chinese otherwise.

On Windows and macOS, `Family::SystemUi` resolves to the OS UI font. On Linux, it resolves to
fontconfig's `sans-serif` (because `system-ui` is rarely configured in fontconfig and often falls
back to an arbitrary script font). System font discovery is deferred until first use (~20 ms, with
memory-mapped font files), so applications using only bundled fonts pay no discovery cost. If none
of a stack's requested families exist, ur-gui falls back to the system UI font.

## Sizes and metrics

Font sizes specify the **em size** in logical pixels (matching CSS and design tools), rather than
Dear ImGui's line-height convention. The default is 14 px (for Inter at 14 px, line height is
~17 px).

Sizes are stored in 26.6 fixed point (1/64 px):

- Requested logical sizes are multiplied by the viewport scale factor and quantized to 1/64 px;
  requests quantizing to the same value share a single set of rasterized glyphs.
- Enabling `Font::round_size(true)` rounds physical sizes to whole pixels, which yields the sharpest
  results for fonts with TrueType hinting instructions.
- Line metrics (`ascent`, `descent`, `line_height`) are derived from the quantized size and rounded
  to whole physical pixels so baselines always align with the pixel grid.
- Glyphs are rasterized up to 512 physical pixels and upscaled beyond that to avoid exhausting atlas
  space on oversized display text.

## Shaping and layout

Text runs are shaped with `harfrust` (kerning, ligatures, mark positioning, contextual forms, and
complex scripts). OpenType features can be toggled via `Font::feature`.

- **Itemization:** splits paragraphs into runs of uniform font, script, and bidi direction, applying
  fallback per grapheme cluster. Spaces remain attached to the preceding run.
- **Paragraph cache:** paragraphs (delimited by hard line breaks) are cached by text, font, style,
  size, scale density, and direction, storing shaped runs, line breaks, and glyph placements.
  Measuring and drawing the same string shapes it once. Changing only the wrap width re-breaks lines
  without reshaping. Entries unused for 8 frames are evicted and their backing buffers reused.
- **Clusters:** cluster indices are preserved alongside shaped glyphs so hit testing, selection, and
  caret movement operate on grapheme clusters.
- **Line breaking:** wraps using shaped advances at UAX #14 break opportunities (spaces, hyphens,
  between CJK characters, but not inside tokens like `"file.txt"`). Overlong words break at cluster
  boundaries while preserving contextual shaping across the break (as in CSS). Scripts without word
  spaces (such as Thai) fall back to cluster-level breaking rather than bundling a dictionary.
- **Bidirectional text:** Arabic and Hebrew runs are reordered visually per line (UAX #9). Base
  paragraph direction follows the first strong directional character; right-to-left paragraphs align
  to the right edge.

## Caret and RTL editing

In unidirectional text, a byte offset corresponds to a single screen position. At a bidirectional
run boundary, one logical offset maps to two visual positions (the trailing edge of the preceding
run and the leading edge of the next). `text::caret::Caret` tracks both the byte offset and its
neighbor affinity:

- **Left / Right arrows** move visually across the line, including across bidi boundaries (in Arabic
  or Hebrew, Left advances logically through the text). Holding Ctrl moves visually by word.
- **Typing** places the caret adjacent to the newly inserted character, matching where the next
  character will appear.
- **Mouse clicks** land on the nearer edge of the clicked grapheme cluster.
- **Home / End** jump to the logical start and end of the line (right and left edges in RTL lines).
- **Selections** represent a single logical byte range, which may highlight as multiple disjoint
  visual spans in mixed-direction text.
- **Up / Down arrows** preserve the target horizontal x-coordinate across lines.

RTL paragraphs in text inputs align to the right edge and scroll from their logical start when they
overflow. In wrapped multiline text inputs, lines are laid out individually in the paragraph's base
direction; neutral punctuation at the end of a wrapped line between opposing runs can therefore
resolve differently than in a single-pass wrapped display paragraph.

## Subpixel positioning

Advances and pen coordinates are accumulated in 26.6 fixed point. Before emitting each glyph, the
pen's horizontal position splits into an integer pixel coordinate and a fractional offset:

- The fractional part selects a **horizontal subpixel bin**: 4 bins for greyscale, 3 for LCD, and 1
  when antialiasing is disabled (color glyphs also use 1 whole-pixel bin). Each bin rasterizes the
  outline shifted by that subpixel offset, keeping inter-glyph spacing accurate without linear
  texture-filtering blur.
- Vertically, glyphs always snap to whole physical pixels so horizontal stems and baselines align
  with the pixel grid.
- Enabling `Font::round_advances(true)` rounds all glyph advances to integer pixels and uses a
  single bin, producing a classic pixel-snapped look with lower atlas usage.

## Rasterization and hinting

1. **Scale and hint:** `skrifa` scales outlines to the quantized 26.6 size and runs hinting.
2. **Rasterize:** `zeno` scan-converts the hinted outline into an 8-bit coverage mask at the bin's
   subpixel offset.
3. **Pack:** the mask is packed into the atlas.

Antialiasing is controlled by `Antialiasing` (`Auto`, `Greyscale`, `None`), configurable per font,
in `Style`, via `ui.with_text_antialiasing`, or per draw call; the most restrictive setting in scope
wins. With `Antialiasing::None`, masks are binary (0 or 1) and fonts hint in monochrome mode.

### Hinting modes

| Mode | Behavior | Recommended pairing |
| --- | --- | --- |
| `Vertical` (default) | Snaps vertical stems and heights to the pixel grid; leaves horizontal contours and advances untouched. | Subpixel positioning |
| `Full` | Snaps both axes to the pixel grid (implies `round_advances`). | Whole-pixel sizes (`round_size`) |
| `None` | Unhinted outlines. | Large sizes, high-DPI displays |

By default, ur-gui follows FreeType's engine selection: native font instructions when present,
falling back to the autohinter otherwise (either engine can be forced via `Font::hint_engine`).
Because many hinted TrueType fonts only behave accurately at integer sizes, the autohinter
automatically takes over at non-integer physical sizes.

Two convenience configurations cover common cases: default **smooth** (`Vertical` hinting with
subpixel positioning) and `Font::crisp()` (`Full` hinting with `round_size` and `round_advances`).

### LCD subpixel antialiasing

LCD rendering triples effective horizontal resolution by addressing RGB (or BGR) subpixel stripes
independently:

- Outlines are rasterized at 3× horizontal width and convolved with FreeType's default 5-tap FIR
  filter to suppress color fringing, producing per-channel RGB coverage. (`zeno`'s built-in subpixel
  format is bypassed because it emits unfiltered offsets.)
- Per-channel coverage requires **dual-source blending** ([rendering.md](rendering.md)).
- BGR panels reuse the same atlas glyphs, swapping R and B in the fragment shader via
  `DrawData::subpixels`.

Per-channel coverage is only valid when blending directly against opaque framebuffer pixels; it
cannot be stored in a single alpha channel for later compositing. LCD mode is therefore selected
automatically per viewport:

| Condition | Result |
| --- | --- |
| Dual-source blending supported, target is opaque, and monitor has known horizontal RGB or BGR subpixels | LCD |
| Transparent target or offscreen alpha-composited surface (`Context::set_opaque(false)`) | Greyscale |
| Renderer lacks dual-source blending | Greyscale |
| Subpixel geometry unknown or non-striped (macOS, PenTile/most OLED panels) | Greyscale |

Transformed text (`Painter::with_transform`) and glyphs scaled above the 512 px raster cap also fall
back to greyscale.

Subpixel layout is queried by the platform backend in priority order: user preference first
(ClearType on Windows, `Xft.rgba` on X11, fontconfig `rgba`), then display metadata (RandR or
`wl_output`). When neither identifies a horizontal stripe layout, ur-gui defaults to greyscale
rather than risking color fringing. Applications can override detection globally via
`Config::subpixels`. Translucent ur-gui windows drawn onto an opaque render target still receive
LCD text because blending reads the actual pixels beneath them.

### Gamma-aware coverage correction

Standard UI framebuffers blend directly in sRGB-encoded color rather than linear light. Blending raw
coverage linearly in sRGB darkens half-covered pixels, making light text on dark backgrounds appear
too thin and dark text on light backgrounds appear too heavy. Switching the entire framebuffer to
linear blending would alter how all translucent UI colors compose, and host render loops often
control the target format anyway.

Following Skia, DirectWrite, and WebRender, ur-gui keeps framebuffer-space blending and remaps text
coverage in the fragment shader as a function of foreground luminance so text weight matches across
light and dark backgrounds. Two parameters in `DrawData::text_gamma` (`Context::set_text_gamma`)
tune the curve:

- `gamma`: display gamma exponent to compensate for (`1.0` disables correction; `2.2` is full
  physical compensation).
- `contrast`: extra boost for dark text to keep small body text legible and solid.

For text luminance *t*, assuming contrasting background *b* = 1 − *t* and coverage *c*:

```
c'   = c + c * (1 - c) * contrast * b^gamma
out  = (b^gamma + (t^gamma - b^gamma) * c') ^ (1 / gamma)
mask = (out - b) / (t - b)
```

Defaults are `gamma = 1.4` and `contrast = 0.5`. On Inter at 10–12 px, this adds ~15–16% coverage to
white text while keeping black text within ~1% of uncorrected weight (whereas full 2.2 correction
thins dark text by 35–40%).

Running the correction in the fragment shader lets each glyph live once in the atlas and render
accurately in any color, including animated text colors. Only text (identified by negative UVs)
receives this correction; shape edges combine atlas and vertex-alpha fringes and remain uncorrected
so both stay consistent.

### Color glyphs

Color glyphs live on dedicated premultiplied-RGBA atlas pages and render without color tinting
(vertex alpha still applies; gradients do not). Format priority:

1. **COLR v1 / v0:** layers, gradients, transforms, and blend modes walked via `skrifa` and
   composited by a small CPU compositor in `text::color`.
2. **Bitmap strikes (`sbix`, `CBDT`):** decoded and box-downsampled to the requested size.

Monochrome bitmap strikes (`EBDT`) are used only when a glyph has no vector outline. SVG glyphs are
not supported. COLR layers that reference the foreground text color are rasterized as neutral grey
because each color glyph is cached independently of text color.

## Atlas

- **Texel UVs:** vertices address atlas entries in texels rather than normalized `[0, 1]`
  coordinates, and packed rectangles never relocate mid-frame. Growing a page mid-frame therefore
  never invalidates earlier draw commands (unlike upstream, which reallocates and keeps the previous
  texture alive for a frame).
- **On-demand rasterization:** glyphs are rasterized on first draw with no upfront glyph-range
  declaration.
- **Cache key:** `(face, glyph_id, 26.6 size, subpixel_bin, hinting, antialiasing)`, where `face`
  encodes variation coordinates and synthesis parameters. Keying by glyph ID rather than codepoint
  is required for shaped text.
- **Pages:** coverage pages start as `R8` and promote to `RGBA8` when the first LCD glyph is
  inserted (also without invalidating earlier geometry). Color pages are allocated lazily when color
  glyphs appear. Each page grows up to `RendererCapabilities::max_texture_size` (capped at 8192)
  before allocating an additional page.
- **Packing:** uses a custom skyline packer (`text::skyline`) instead of `stb_rect_pack`.
- **Eviction:** at frame start, if a texture kind exceeds 75% capacity and dropping unused strikes
  (plus dead space) frees more than 20% of used area, unused entries are removed and remaining pages
  are repacked.
- **Incremental uploads:** new glyphs generate partial rectangle updates ([backends.md](backends.md));
  full uploads occur only on initial creation, growth, or repack.
- **Auxiliary contents:** the first coverage page also stores the white pixel, prebaked antialiased
  line and corner textures, the shadow falloff ramp, and custom user rectangles reserved via
  `Atlas::insert` / `Atlas::insert_color`.

## `ImFontConfig` mapping

| Dear ImGui | ur-gui |
| --- | --- |
| `FontData`, `FontNo` | `Fonts::load` / face index |
| `MergeMode`, `GlyphRanges`, `GlyphExcludeRanges` | Family stacks, automatic fallback, `FontEntry::range` |
| `SizePixels` | Specified at draw/scope time |
| `PixelSnapH` | `Font::round_advances` |
| `OversampleH`, `OversampleV` | Replaced by horizontal subpixel bins |
| `GlyphOffset`, `GlyphMinAdvanceX`, `GlyphMaxAdvanceX`, `GlyphExtraAdvanceX` | `FontEntry` methods (`offset`, `min_advance`, `max_advance`, `letter_spacing`) |
| `RasterizerMultiply` | `TextGamma` (`gamma`, `contrast`) |
| `RasterizerDensity` | Applied automatically from viewport scale factor |
| `EllipsisChar` | Preserved |
| FreeType flags (`NoHinting`, `LightHinting`, `MonoHinting`, `NoAutoHint`, `ForceAutoHint`) | `Hinting` and `HintEngine` |
| FreeType flags (`Bold`, `Oblique`) | Style scopes / `Font` weight & italic, with synthesis fallback |
| FreeType flag `Monochrome` | `Antialiasing::None` |
| FreeType flags (`LoadColor`, `Bitmap`) | Always enabled |
