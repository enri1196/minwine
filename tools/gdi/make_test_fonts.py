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

Usage: python3 tools/gdi/make_test_fonts.py <out-dir> [<out-dir> ...]
(the cases' copies: tests/conformance/gdi_glyph and gdi_glyph_selfcheck;
fontTools 4.68.0 writes them byte for byte the same each run).
"""

import sys
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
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


def build(family, style, weight, glyphs, cmap, names):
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


def main(dirs):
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
