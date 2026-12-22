"""Makes the fonts for tests of color glyphs. See README.md.

nix shell nixpkgs#python3Packages.fonttools --command python3 make_color_fonts.py
"""

import struct
import zlib

from fontTools.colorLib.builder import buildCOLR, buildCPAL
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import newTable
from fontTools.ttLib.tables.sbixGlyph import Glyph as SbixGlyph
from fontTools.ttLib.tables.sbixStrike import Strike
from fontTools.ttLib.tables import otTables as ot


def polygon(*points):
    pen = TTGlyphPen(None)
    pen.moveTo(points[0])
    for point in points[1:]:
        pen.lineTo(point)
    pen.closePath()
    return pen.glyph()


def circle(x, y, r):
    k = r * 0.41421356
    corners = [(1, k / r), (k / r, 1), (-k / r, 1), (-1, k / r),
               (-1, -k / r), (-k / r, -1), (k / r, -1), (1, -k / r)]
    ends = [(1, 0), (0.70711, 0.70711), (0, 1), (-0.70711, 0.70711),
            (-1, 0), (-0.70711, -0.70711), (0, -1), (0.70711, -0.70711)]
    at = lambda p: (round(x + p[0] * r), round(y + p[1] * r))
    pen = TTGlyphPen(None)
    pen.moveTo(at(ends[0]))
    for i in range(8):
        pen.qCurveTo(at(corners[i]), at(ends[(i + 1) % 8]))
    pen.closePath()
    return pen.glyph()


def square(x, y, side):
    return polygon((x, y), (x, y + side), (x + side, y + side), (x + side, y))


def heart():
    pen = TTGlyphPen(None)
    pen.moveTo((500, -100))
    pen.qCurveTo((60, 250), (60, 500))
    pen.qCurveTo((60, 740), (280, 740))
    pen.qCurveTo((420, 740), (500, 600))
    pen.qCurveTo((580, 740), (720, 740))
    pen.qCurveTo((940, 740), (940, 500))
    pen.qCurveTo((940, 250), (500, -100))
    pen.closePath()
    return pen.glyph()


def build(family, cmap, glyphs):
    names = [".notdef", *(name for name in glyphs)]
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(names)
    fb.setupCharacterMap(cmap)
    glyphs = {".notdef": square(100, 0, 700), **glyphs}
    fb.setupGlyf(glyphs)
    # An outline is moved to where these say that it starts.
    fb.setupHorizontalMetrics(
        {name: (1000, getattr(glyphs[name], "xMin", 0)) for name in names})
    fb.setupHorizontalHeader(ascent=900, descent=-200)
    fb.setupNameTable({"familyName": family, "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=900, sTypoDescender=-200, usWinAscent=900, usWinDescent=200)
    fb.setupPost()
    fb.font["head"].created = fb.font["head"].modified = 0
    fb.font.recalcTimestamp = False
    return fb


def empty():
    return TTGlyphPen(None).glyph()


# ---- Layers, gradients, transforms and compositing.

RED, ORANGE, YELLOW, GREEN, BLUE, DARK, WHITE = range(7)
PALETTE = [(0.9, 0.15, 0.2, 1.0), (1.0, 0.55, 0.1, 1.0), (1.0, 0.85, 0.2, 1.0),
           (0.2, 0.7, 0.3, 1.0), (0.15, 0.35, 0.95, 1.0), (0.15, 0.1, 0.1, 1.0),
           (1.0, 1.0, 1.0, 1.0)]
FOREGROUND = 0xFFFF


def solid(index, alpha=1.0):
    return {"Format": ot.PaintFormat.PaintSolid, "PaletteIndex": index, "Alpha": alpha}


def glyph(name, paint):
    return {"Format": ot.PaintFormat.PaintGlyph, "Glyph": name, "Paint": paint}


def layers(*paints):
    return {"Format": ot.PaintFormat.PaintColrLayers, "Layers": list(paints)}


def line(extend, *stops):
    return {"Extend": extend, "ColorStop": [
        {"StopOffset": at, "PaletteIndex": index, "Alpha": alpha} for at, index, alpha in stops]}


def composite(source, mode, backdrop):
    return {"Format": ot.PaintFormat.PaintComposite, "SourcePaint": source,
            "CompositeMode": mode, "BackdropPaint": backdrop}


COLOR = {
    # Two colors, and none of a new enough kind to need more than layers.
    "heart": [("heart", RED), ("shine", WHITE)],
    # A ball with light from above.
    "face": layers(
        glyph("disc", {"Format": ot.PaintFormat.PaintRadialGradient,
                       "ColorLine": line("pad", (0.0, YELLOW, 1.0), (1.0, ORANGE, 1.0)),
                       "x0": 400, "y0": 550, "r0": 50, "x1": 500, "y1": 350, "r1": 450}),
        glyph("eye", solid(DARK)),
        {"Format": ot.PaintFormat.PaintTranslate, "dx": 300, "dy": 0,
         "Paint": glyph("eye", solid(DARK))},
        {"Format": ot.PaintFormat.PaintScale, "scaleX": 1.0, "scaleY": 0.5,
         "Paint": glyph("mouth", solid(RED))},
    ),
    # Stripes that go on in both directions, and turn around.
    "rainbow": glyph("box", {"Format": ot.PaintFormat.PaintLinearGradient,
                             "ColorLine": line("reflect", (0.0, RED, 1.0), (0.5, YELLOW, 1.0),
                                               (1.0, BLUE, 1.0)),
                             "x0": 300, "y0": 0, "x1": 600, "y1": 0, "x2": 300, "y2": 300}),
    # Red on the right, then green on top, blue on the left.
    "wheel": glyph("disc", {"Format": ot.PaintFormat.PaintSweepGradient,
                            "ColorLine": line("pad", (0.0, RED, 1.0), (0.25, GREEN, 1.0),
                                              (0.5, BLUE, 1.0), (1.0, WHITE, 0.0)),
                            "centerX": 500, "centerY": 350, "startAngle": 0, "endAngle": 360}),
    # A hole in a disc, and a corner of a square in the color of the text.
    "cut": layers(
        composite(glyph("mouth", solid(BLUE)), "src_out", glyph("disc", solid(GREEN))),
        composite(glyph("mouth", solid(BLUE)), "dest_out", glyph("disc", solid(GREEN))),
        {"Format": ot.PaintFormat.PaintRotateAroundCenter, "angle": 45,
         "centerX": 850, "centerY": 100, "Paint": glyph("spot", solid(FOREGROUND))},
    ),
    # Where both are, the colors are multiplied.
    "mix": composite(glyph("left", solid(YELLOW)), "multiply", glyph("right", solid(BLUE, 0.6))),
}
fb = build("Test Color", {
    0x20: "space", 0x2764: "heart", 0x1F600: "face", 0x1F308: "rainbow", 0x1F3A1: "wheel",
    0x1F4A0: "cut", 0x1F500: "mix",
}, {
    "space": empty(), "heart": heart(), "face": empty(), "rainbow": empty(), "wheel": empty(),
    "cut": empty(), "mix": empty(),
    "shine": circle(280, 560, 70), "disc": circle(500, 350, 450), "eye": circle(350, 480, 60),
    "mouth": circle(500, 300, 200), "box": square(50, -50, 850), "left": circle(350, 350, 300),
    "right": circle(650, 350, 300), "spot": square(750, 0, 200),
})
fb.font["COLR"] = buildCOLR(COLOR, glyphMap=fb.font.getReverseGlyphMap())
fb.font["CPAL"] = buildCPAL([PALETTE])
fb.save("TestColor.ttf")


# ---- Images, in two sizes.

def png(size, texel):
    rows = b"".join(
        b"\0" + b"".join(bytes(texel(x, y)) for x in range(size)) for y in range(size))
    chunk = lambda kind, data: (struct.pack(">I", len(data)) + kind + data
                                + struct.pack(">I", zlib.crc32(kind + data)))
    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


def quarters(size):
    """Red, green, blue and half transparent white, in this order."""
    def texel(x, y):
        right, below = x * 2 >= size, y * 2 >= size
        if below:
            return (255, 255, 255, 128) if right else (30, 60, 230, 255)
        return (40, 180, 70, 255) if right else (220, 40, 40, 255)
    return png(size, texel)


fb = build("Test Images", {0x20: "space", 0x2B50: "image"}, {"space": empty(), "image": empty()})
sbix = newTable("sbix")
for ppem in [20, 40]:
    strike = Strike(ppem=ppem, resolution=72)
    strike.glyphs["image"] = SbixGlyph(
        glyphName="image", graphicType="png ", imageData=quarters(ppem),
        originOffsetX=0, originOffsetY=-ppem // 10)
    for name in [".notdef", "space"]:
        strike.glyphs[name] = SbixGlyph(glyphName=name)
    sbix.strikes[ppem] = strike
fb.font["sbix"] = sbix
fb.save("TestImages.ttf")
