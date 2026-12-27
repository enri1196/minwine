#!/usr/bin/env python3
"""Build the test fonts of the gdi_glyph cases (D439) with fontTools.

The fonts are drawn here, glyph by glyph, so they carry no third party's
design or licence. Every coordinate and metric is a multiple of 64 font
units with 1024 units per em: at a 16-pixel em (lfHeight -16) each lands on
a whole pixel, so outlines, black boxes and metrics are exact whatever the
rasterizer, and Wine's answers can serve as goldens. No glyph has hinting
instructions.

- minwine-test.ttf, family "Minwine Test", Regular: .notdef (a frame), the
  space (also U+00A0), 'A' (a square), 'B' (an arch of two quadratic
  curves through an implied on-curve point), 'C' (a square frame, two
  contours) and an unmapped triangle (glyph 5).
- minwine-pair.ttc, family "Minwine Pair", Regular and Bold: a collection
  of two faces whose 'A' squares differ in width.
- minwine-shape.ttf, family "Minwine Shape", Regular (usp10, D752), with
  OpenType layout tables: 'a', 'e', 'f', 'i', 'x', '1', '2', the space,
  U+0301 COMBINING ACUTE ACCENT (a mark), Hebrew alef, bet and gimel, an
  'f_i' ligature (GSUB liga), the acute placed on 'a' and 'e' by GPOS
  mark-to-base one pixel (64 units) above its own anchor, a kern of -64
  units between 'a' and 'e', and GDEF glyph classes. It has no Arabic.
- minwine-kern.ttf, family "Minwine Kern", Regular (GetKerningPairs, D1310),
  with a `kern` table over the space, 'A', 'B' and U+0416 CYRILLIC CAPITAL
  LETTER ZHE, every amount a multiple of 64 units.

Usage: python3 tools/gdi/make_test_fonts.py <out-dir> [<out-dir> ...]
(the cases' copies: tests/conformance/gdi_glyph and gdi_glyph_selfcheck;
fontTools 4.68.0 writes them byte for byte the same each run), and
python3 tools/gdi/make_test_fonts.py --shape <out-dir> for
minwine-shape.ttf alone (tests/conformance/t46_usp10), and --kern for
minwine-kern.ttf alone (tests/conformance/m11_b_p10_fonts).
"""

import sys
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import newTable
from fontTools.ttLib.tables._k_e_r_n import KernTable_format_0
from fontTools.ttLib.ttCollection import TTCollection

UPEM = 1024


def rect(pen, x0, y0, x1, y1, clockwise=True):
    pts = [(x0, y0), (x0, y1), (x1, y1), (x1, y0)]
    if not clockwise:
        pts.reverse()
    pen.moveTo(pts[0])
    for p in pts[1:]:
        pen.lineTo(p)
    pen.closePath()


def glyph(draw):
    pen = TTGlyphPen(None)
    draw(pen)
    return pen.glyph()


def notdef(pen):
    rect(pen, 64, 0, 448, 640)
    rect(pen, 128, 64, 384, 576, clockwise=False)


def arch(pen):
    # One quadratic spline with two off-curve points: the on-curve point
    # between them, (320, 640), is implied.
    pen.moveTo((64, 0))
    pen.qCurveTo((64, 640), (576, 640), (576, 0))
    pen.closePath()


def frame(pen):
    rect(pen, 64, 0, 640, 640)
    rect(pen, 192, 128, 512, 512, clockwise=False)


def triangle(pen):
    pen.moveTo((64, 0))
    pen.lineTo((320, 512))
    pen.lineTo((576, 0))
    pen.closePath()


def build(family, style, weight, glyphs, cmap, names, features=None):
    order = [g[0] for g in glyphs]
    fb = FontBuilder(UPEM, isTTF=True)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap(cmap)
    fb.setupGlyf({name: glyph(draw) for name, draw, _ in glyphs})
    fb.setupHorizontalMetrics({name: (adv, 0) for name, _, adv in glyphs})
    # Left side bearings from the outlines.
    glyf = fb.font["glyf"]
    hmtx = fb.font["hmtx"]
    for name in order:
        g = glyf[name]
        g.recalcBounds(glyf)
        hmtx[name] = (hmtx[name][0], getattr(g, "xMin", 0))
    fb.setupHorizontalHeader(ascent=896, descent=-256, lineGap=64, caretSlopeRise=1, caretSlopeRun=0)
    if features:
        fb.addOpenTypeFeatures(features)
    bold = weight >= 700
    fb.setupNameTable(names, windows=True, mac=False)
    fb.setupOS2(
        version=4,
        xAvgCharWidth=512,
        usWeightClass=weight,
        usWidthClass=5,
        fsType=0x0008,
        ySubscriptXSize=640,
        ySubscriptYSize=576,
        ySubscriptXOffset=0,
        ySubscriptYOffset=128,
        ySuperscriptXSize=640,
        ySuperscriptYSize=576,
        ySuperscriptXOffset=0,
        ySuperscriptYOffset=448,
        yStrikeoutSize=64,
        yStrikeoutPosition=320,
        sFamilyClass=0,
        panose={
            "bFamilyType": 2,
            "bSerifStyle": 11,
            "bWeight": 8 if bold else 5,
            "bProportion": 2,
            "bContrast": 2,
            "bStrokeVariation": 2,
            "bArmStyle": 2,
            "bLetterForm": 2,
            "bMidline": 2,
            "bXHeight": 4,
        },
        ulUnicodeRange1=1,
        achVendID="MNWN",
        fsSelection=0x20 if bold else 0x40,
        sTypoAscender=768,
        sTypoDescender=-256,
        sTypoLineGap=128,
        usWinAscent=896,
        usWinDescent=256,
        ulCodePageRange1=1,
        sxHeight=448,
        sCapHeight=640,
        usDefaultChar=0,
        usBreakChar=32,
        usMaxContext=0,
    )
    fb.setupPost(italicAngle=0, underlinePosition=-128, underlineThickness=64, keepGlyphNames=False)
    fb.setupHead(unitsPerEm=UPEM, lowestRecPPEM=8, macStyle=1 if bold else 0, fontRevision=1.0)
    fb.font["head"].created = fb.font["head"].modified = 0x0000_0000_E000_0000
    fb.setupMaxp()
    return fb.font


def names(family, style, unique, full):
    # Distinct strings, so a test sees which name GDI reports where.
    return {
        "familyName": family,
        "styleName": style,
        "uniqueFontIdentifier": unique,
        "fullName": full,
        "psName": full.replace(" ", ""),
        "version": "Version 1.000",
    }


def acute(pen):
    # Drawn above the x-height, left of its own origin: a mark has no
    # advance, GPOS places it.
    rect(pen, -192, 576, -64, 704)


def one(pen):
    rect(pen, 192, 0, 320, 640)


def two(pen):
    rect(pen, 64, 0, 448, 128)
    rect(pen, 320, 128, 448, 384)
    rect(pen, 64, 384, 448, 512)
    rect(pen, 64, 512, 192, 640)


# Layout tables of Minwine Shape (feaLib syntax).
SHAPE_FEATURES = """
languagesystem DFLT dflt;
languagesystem latn dflt;
languagesystem hebr dflt;
table GDEF {
    GlyphClassDef [space a e f i x one two alef bet gimel], [f_i], [acutecomb], ;
} GDEF;
feature liga {
    sub f i by f_i;
} liga;
markClass acutecomb <anchor -128 640> @TOP;
feature mark {
    pos base [a e] <anchor 256 704> mark @TOP;
} mark;
feature kern {
    pos a e -64;
} kern;
"""


def shape_font():
    return build(
        "Minwine Shape",
        "Regular",
        400,
        [
            (".notdef", notdef, 512),
            ("space", lambda p: None, 256),
            ("a", lambda p: rect(p, 64, 0, 448, 448), 512),
            ("e", lambda p: rect(p, 64, 0, 448, 448), 512),
            ("f", lambda p: rect(p, 64, 0, 320, 704), 384),
            ("i", lambda p: rect(p, 64, 0, 192, 640), 256),
            ("f_i", lambda p: rect(p, 64, 0, 512, 704), 576),
            ("x", triangle, 640),
            ("one", one, 512),
            ("two", two, 512),
            ("acutecomb", acute, 0),
            ("alef", lambda p: rect(p, 64, 0, 448, 640), 512),
            ("bet", frame, 704),
            ("gimel", lambda p: rect(p, 64, 0, 320, 640), 384),
        ],
        {
            0x20: "space",
            0xA0: "space",
            0x31: "one",
            0x32: "two",
            0x61: "a",
            0x65: "e",
            0x66: "f",
            0x69: "i",
            0x78: "x",
            0x301: "acutecomb",
            0x5D0: "alef",
            0x5D1: "bet",
            0x5D2: "gimel",
        },
        names("Minwine Shape", "Regular", "Minwine Shape Unique 1.000", "Minwine Shape Full"),
        SHAPE_FEATURES,
    )


def kern_font():
    font = build(
        "Minwine Kern",
        "Regular",
        400,
        [
            (".notdef", notdef, 512),
            ("space", lambda p: None, 256),
            ("A", lambda p: rect(p, 128, 0, 576, 640), 704),
            ("B", arch, 640),
            ("zhe", frame, 704),
        ],
        {0x20: "space", 0xA0: "space", 0x41: "A", 0x42: "B", 0x416: "zhe"},
        names("Minwine Kern", "Regular", "Minwine Kern Unique 1.000", "Minwine Kern Full"),
    )
    pairs = KernTable_format_0()
    pairs.coverage = 1
    pairs.kernTable = {("space", "A"): -64, ("A", "B"): -128, ("A", "zhe"): 192, ("B", "A"): 64}
    font["kern"] = newTable("kern")
    font["kern"].version = 0
    font["kern"].kernTables = [pairs]
    return font


def main(dirs):
    if dirs[0] in ("--shape", "--kern"):
        font = shape_font() if dirs[0] == "--shape" else kern_font()
        for d in dirs[1:]:
            out = Path(d)
            out.mkdir(parents=True, exist_ok=True)
            font.save(out / f"minwine-{dirs[0][2:]}.ttf")
        return
    test = build(
        "Minwine Test",
        "Regular",
        400,
        [
            (".notdef", notdef, 512),
            ("space", lambda p: None, 256),
            ("A", lambda p: rect(p, 128, 0, 576, 640), 704),
            ("B", arch, 640),
            ("C", frame, 704),
            ("tri", triangle, 640),
        ],
        {0x20: "space", 0xA0: "space", 0x41: "A", 0x42: "B", 0x43: "C"},
        names("Minwine Test", "Regular", "Minwine Test Unique 1.000", "Minwine Test Full"),
    )
    faces = []
    for style, weight, right, adv in (("Regular", 400, 576, 704), ("Bold", 700, 704, 832)):
        faces.append(
            build(
                "Minwine Pair",
                style,
                weight,
                [
                    (".notdef", notdef, 512),
                    ("space", lambda p: None, 256),
                    ("A", lambda p, r=right: rect(p, 128, 0, r, 640), adv),
                ],
                {0x20: "space", 0x41: "A"},
                names("Minwine Pair", style, f"Minwine Pair {style} Unique", f"Minwine Pair {style}"),
            )
        )
    for d in dirs:
        out = Path(d)
        out.mkdir(parents=True, exist_ok=True)
        test.save(out / "minwine-test.ttf")
        ttc = TTCollection()
        ttc.fonts = faces
        ttc.save(out / "minwine-pair.ttc")


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    main(sys.argv[1:])
