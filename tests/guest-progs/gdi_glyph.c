// level: crt
// link: gdi32
//
// gdi32's private fonts and glyph data (D439): AddFontResourceExW,
// GetGlyphIndicesW, GetGlyphOutlineW and GetOutlineTextMetricsW, the four
// functions OpenTTD imports. The fonts are the case's own
// (tools/gdi/make_test_fonts.py): every coordinate and metric lands on a
// whole pixel at a 16-pixel em, so outlines, black boxes and metrics do
// not depend on the rasterizer. The argument (the mode):
// - none: what Windows documents and Wine 11.22 answers alike: the fonts
//   added and their counts, FR_NOT_ENUM, glyph indices, GLYPHMETRICS,
//   buffer sizes, GGO_NATIVE and GGO_BEZIER outlines under the identity,
//   a scale and a quarter turn, OUTLINETEXTMETRICW's fields and names, and
//   the error paths;
// - `selfcheck`: the pixels (GGO_BITMAP and the gray levels), which depend
//   on the rasterizer, and relations with the rest of GDI: the TEXTMETRIC
//   inside OUTLINETEXTMETRICW, the advances GetTextExtentPoint32W measures,
//   ExtTextOutW drawing the private font, the bold face of a collection
//   and a simulated italic.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static HDC dc;
static int fails;
static const MAT2 identity = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static HFONT font(const WCHAR *face, int height, int weight, int italic) {
    LOGFONTW lf = {0};
    lf.lfHeight = height;
    lf.lfWeight = weight;
    lf.lfItalic = (BYTE)italic;
    lf.lfCharSet = DEFAULT_CHARSET;
    wcscpy(lf.lfFaceName, face);
    return CreateFontIndirectW(&lf);
}

// A FIXED as a decimal, exact to 1/65536.
static void fixed(FIXED f) {
    long long v = (long long)f.value * 65536 + f.fract;
    if (v < 0) {
        putchar('-');
        v = -v;
    }
    printf("%lld", v / 65536);
    if (v % 65536)
        printf(".%05lld", (v % 65536) * 100000 / 65536);
}

static void point(POINTFX p) {
    putchar('(');
    fixed(p.x);
    putchar(',');
    fixed(p.y);
    putchar(')');
}

// The TTPOLYGONHEADER records of a GGO_NATIVE or GGO_BEZIER buffer.
static void dump_outline(const char *what, const BYTE *b, DWORD size) {
    DWORD at = 0;
    printf("%s: %lu bytes\n", what, size);
    while (at + sizeof(TTPOLYGONHEADER) <= size) {
        const TTPOLYGONHEADER *h = (const TTPOLYGONHEADER *)(b + at);
        printf("  contour cb=%lu type=%lu start=", h->cb, h->dwType);
        point(h->pfxStart);
        putchar('\n');
        DWORD c = at + sizeof *h;
        while (c < at + h->cb) {
            const TTPOLYCURVE *k = (const TTPOLYCURVE *)(b + c);
            printf("    %s", k->wType == TT_PRIM_LINE ? "line" : k->wType == TT_PRIM_QSPLINE ? "qspline"
                             : k->wType == TT_PRIM_CSPLINE ? "cspline" : "?");
            for (int i = 0; i < k->cpfx; i++) {
                putchar(' ');
                point(k->apfx[i]);
            }
            putchar('\n');
            c += sizeof(WORD) * 2 + sizeof(POINTFX) * k->cpfx;
        }
        if (h->cb == 0)
            break;
        at += h->cb;
    }
}

static void metrics(const char *what, UINT ch, UINT format, const MAT2 *m) {
    GLYPHMETRICS gm;
    memset(&gm, 0xcc, sizeof gm);
    SetLastError(0xdeadbeef);
    DWORD r = GetGlyphOutlineW(dc, ch, format | GGO_METRICS, &gm, 0, NULL, m);
    if (r == GDI_ERROR) {
        printf("%s: GDI_ERROR error=%lu\n", what, GetLastError());
        return;
    }
    printf("%s: ret=%lu box=%ux%u origin=(%ld,%ld) inc=(%d,%d)\n", what, r, gm.gmBlackBoxX, gm.gmBlackBoxY,
           gm.gmptGlyphOrigin.x, gm.gmptGlyphOrigin.y, gm.gmCellIncX, gm.gmCellIncY);
}

static void sizes(const char *what, UINT ch, UINT flags, const MAT2 *m) {
    static const struct {
        const char *name;
        UINT format;
    } f[] = {{"bitmap", GGO_BITMAP}, {"gray2", GGO_GRAY2_BITMAP}, {"gray4", GGO_GRAY4_BITMAP},
             {"gray8", GGO_GRAY8_BITMAP}, {"native", GGO_NATIVE}, {"bezier", GGO_BEZIER}};
    printf("%s sizes:", what);
    for (int i = 0; i < 6; i++) {
        GLYPHMETRICS gm;
        DWORD r = GetGlyphOutlineW(dc, ch, f[i].format | flags, &gm, 0, NULL, m);
        printf(" %s=%ld", f[i].name, r == GDI_ERROR ? -1L : (long)r);
    }
    putchar('\n');
}

static void outline(const char *what, UINT ch, UINT format, const MAT2 *m) {
    static BYTE buf[4096];
    GLYPHMETRICS gm;
    DWORD need = GetGlyphOutlineW(dc, ch, format, &gm, 0, NULL, m);
    if (need == GDI_ERROR || need > sizeof buf) {
        printf("%s: size %ld\n", what, need == GDI_ERROR ? -1L : (long)need);
        return;
    }
    memset(buf, 0xcc, sizeof buf);
    DWORD r = GetGlyphOutlineW(dc, ch, format, &gm, need, buf, m);
    if (r == GDI_ERROR) {
        printf("%s: GDI_ERROR error=%lu\n", what, GetLastError());
        return;
    }
    dump_outline(what, buf, r);
}

static void add_fonts(void) {
    SetLastError(0xdeadbeef);
    int r = AddFontResourceExW(L"no-such-font.ttf", FR_PRIVATE, NULL);
    printf("add missing: %d\n", r);
    HANDLE h = CreateFileW(L"not-a-font.ttf", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD n;
    WriteFile(h, "this is not a font file at all, only text\n", 42, &n, NULL);
    CloseHandle(h);
    printf("add not a font: %d\n", AddFontResourceExW(L"not-a-font.ttf", FR_PRIVATE, NULL));
    printf("add test: %d\n", AddFontResourceExW(L"minwine-test.ttf", FR_PRIVATE, NULL));
    printf("add pair: %d\n", AddFontResourceExW(L"minwine-pair.ttc", FR_PRIVATE | FR_NOT_ENUM, NULL));
}

static int CALLBACK count_proc(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM lp) {
    (void)lf, (void)tm, (void)type;
    ++*(int *)lp;
    return 1;
}

static int enumerated(const WCHAR *face) {
    LOGFONTW lf = {0};
    lf.lfCharSet = DEFAULT_CHARSET;
    wcscpy(lf.lfFaceName, face);
    int n = 0;
    EnumFontFamiliesExW(dc, &lf, count_proc, (LPARAM)&n, 0);
    return n;
}

static void indices(void) {
    WORD g[8];
    const WCHAR *s = L"ABC Z\x00a0";
    memset(g, 0xcc, sizeof g);
    DWORD r = GetGlyphIndicesW(dc, s, 6, g, 0);
    printf("indices: ret=%lu %04x %04x %04x %04x %04x %04x\n", r, g[0], g[1], g[2], g[3], g[4], g[5]);
    memset(g, 0xcc, sizeof g);
    r = GetGlyphIndicesW(dc, s, 6, g, GGI_MARK_NONEXISTING_GLYPHS);
    printf("indices marked: ret=%lu %04x %04x %04x %04x %04x %04x\n", r, g[0], g[1], g[2], g[3], g[4], g[5]);
    memset(g, 0xcc, sizeof g);
    r = GetGlyphIndicesW(dc, s, 0, g, 0);
    printf("indices none: ret=%lu %04x\n", r, g[0]);
    SetLastError(0xdeadbeef);
    r = GetGlyphIndicesW((HDC)0xdead, s, 6, g, 0);
    printf("indices bad dc: ret=%ld\n", r == GDI_ERROR ? -1L : (long)r);
}

static void glyphs(void) {
    static const MAT2 twice = {{0, 2}, {0, 0}, {0, 0}, {0, 2}};
    static const MAT2 quarter = {{0, 0}, {0, 1}, {0, (short)-1}, {0, 0}};
    metrics("A", 'A', 0, &identity);
    metrics("B", 'B', 0, &identity);
    metrics("C", 'C', 0, &identity);
    metrics("space", ' ', 0, &identity);
    metrics("nbsp", 0xa0, 0, &identity);
    metrics("glyph 5", 5, GGO_GLYPH_INDEX, &identity);
    metrics("glyph 2", 2, GGO_GLYPH_INDEX, &identity);
    metrics("glyph 99", 99, GGO_GLYPH_INDEX, &identity);
    metrics("A unhinted", 'A', GGO_UNHINTED, &identity);
    metrics("A twice", 'A', 0, &twice);
    metrics("A null matrix", 'A', 0, NULL);
    sizes("A", 'A', 0, &identity);
    sizes("C", 'C', 0, &identity);
    sizes("space", ' ', 0, &identity);
    sizes("A twice", 'A', 0, &twice);
    outline("A native", 'A', GGO_NATIVE, &identity);
    outline("B native", 'B', GGO_NATIVE, &identity);
    outline("C native", 'C', GGO_NATIVE, &identity);
    outline("glyph 5 native", 5, GGO_NATIVE | GGO_GLYPH_INDEX, &identity);
    outline("B native unhinted", 'B', GGO_NATIVE | GGO_UNHINTED, &identity);
    outline("A bezier", 'A', GGO_BEZIER, &identity);
    outline("B native twice", 'B', GGO_NATIVE, &twice);
    outline("A native quarter", 'A', GGO_NATIVE, &quarter);
    outline("space native", ' ', GGO_NATIVE, &identity);

    GLYPHMETRICS gm;
    BYTE small[8];
    SetLastError(0xdeadbeef);
    DWORD r = GetGlyphOutlineW(dc, 'A', GGO_NATIVE, &gm, sizeof small, small, &identity);
    printf("native small buffer: %ld\n", r == GDI_ERROR ? -1L : (long)r);
    r = GetGlyphOutlineW(dc, 'A', GGO_BITMAP, &gm, sizeof small, small, &identity);
    printf("bitmap small buffer: %ld\n", r == GDI_ERROR ? -1L : (long)r);
    r = GetGlyphOutlineW(dc, 'A', 7, &gm, 0, NULL, &identity);
    printf("format 7: %ld\n", r == GDI_ERROR ? -1L : (long)r);
    r = GetGlyphOutlineW((HDC)0xdead, 'A', GGO_METRICS, &gm, 0, NULL, &identity);
    printf("bad dc: %ld\n", r == GDI_ERROR ? -1L : (long)r);
    r = GetGlyphOutlineW(dc, 'A', GGO_METRICS | 0x40, &gm, 0, NULL, &identity);
    printf("metrics with bit 0x40: %ld\n", r == GDI_ERROR ? -1L : (long)r);
    r = GetGlyphOutlineW(dc, ' ', GGO_BITMAP, &gm, sizeof small, small, &identity);
    printf("space bitmap with a buffer: %ld\n", r == GDI_ERROR ? -1L : (long)r);
    r = GetGlyphOutlineW(dc, 'A', GGO_METRICS, NULL, 0, NULL, &identity);
    printf("metrics without GLYPHMETRICS: %ld\n", r == GDI_ERROR ? -1L : (long)r);
    r = GetGlyphOutlineW(dc, 'A', GGO_BITMAP, NULL, 0, NULL, &identity);
    printf("bitmap size without GLYPHMETRICS: %ld\n", r == GDI_ERROR ? -1L : (long)r);
}

static void print_otm(const char *what, const OUTLINETEXTMETRICW *o) {
    const TEXTMETRICW *t = &o->otmTextMetrics;
    printf("%s: size=%u tm height=%ld ascent=%ld descent=%ld internal=%ld external=%ld ave=%ld weight=%ld"
           " italic=%d\n",
           what, o->otmSize, t->tmHeight, t->tmAscent, t->tmDescent, t->tmInternalLeading, t->tmExternalLeading,
           t->tmAveCharWidth, t->tmWeight, t->tmItalic);
    const BYTE *p = (const BYTE *)&o->otmPanoseNumber;
    printf("  panose %u %u %u %u %u %u %u %u %u %u selection=%#x type=%#x slope=%d/%d italic angle=%d em=%u\n", p[0],
           p[1], p[2], p[3], p[4], p[5], p[6], p[7], p[8], p[9], o->otmfsSelection, o->otmfsType, o->otmsCharSlopeRise,
           o->otmsCharSlopeRun, o->otmItalicAngle, o->otmEMSquare);
    printf("  ascent=%d descent=%d gap=%u cap=%u x=%u box=(%ld,%ld,%ld,%ld) mac=%d/%d/%u\n", o->otmAscent,
           o->otmDescent, o->otmLineGap, o->otmsCapEmHeight, o->otmsXHeight, o->otmrcFontBox.left,
           o->otmrcFontBox.top, o->otmrcFontBox.right, o->otmrcFontBox.bottom, o->otmMacAscent, o->otmMacDescent,
           o->otmMacLineGap);
    printf("  sub=(%ld,%ld)@(%ld,%ld) super=(%ld,%ld)@(%ld,%ld) strike=%u@%d under=%d@%d\n", o->otmptSubscriptSize.x,
           o->otmptSubscriptSize.y, o->otmptSubscriptOffset.x, o->otmptSubscriptOffset.y, o->otmptSuperscriptSize.x,
           o->otmptSuperscriptSize.y, o->otmptSuperscriptOffset.x, o->otmptSuperscriptOffset.y, o->otmsStrikeoutSize,
           o->otmsStrikeoutPosition, o->otmsUnderscoreSize, o->otmsUnderscorePosition);
}

/// The name from `s` to its NUL, in quotes; without the second one if it has none
/// before `end`, where what the call wrote ends (`otm need-2`).
static void print_name(const WCHAR *s, const BYTE *end) {
    int n = 0;
    while ((const BYTE *)(s + n + 1) <= end && s[n]) n++;
    printf(" \"%.*ls%s", n, s, (const BYTE *)(s + n + 1) <= end ? "\"" : "");
}

static void print_names(const OUTLINETEXTMETRICW *o, UINT size) {
    const char *label[4] = {"family", "face", "style", "full"};
    UINT_PTR off[4] = {(UINT_PTR)o->otmpFamilyName, (UINT_PTR)o->otmpFaceName, (UINT_PTR)o->otmpStyleName,
                       (UINT_PTR)o->otmpFullName};
    for (int i = 0; i < 4; i++) {
        printf("  %s at %lu", label[i], (unsigned long)off[i]);
        if (off[i] >= sizeof *o && off[i] < size)
            print_name((const WCHAR *)((const BYTE *)o + off[i]), (const BYTE *)o + size);
        putchar('\n');
    }
}

static void outline_metrics(const char *what) {
    static BYTE buf[1024];
    OUTLINETEXTMETRICW *o = (OUTLINETEXTMETRICW *)buf;
    UINT need = GetOutlineTextMetricsW(dc, 0, NULL);
    printf("%s size query: %u (struct %u)\n", what, need, (UINT)sizeof *o);
    memset(buf, 0xcc, sizeof buf);
    UINT r = GetOutlineTextMetricsW(dc, need, o);
    printf("%s: ret=%u\n", what, r);
    if (!r)
        return;
    print_otm(what, o);
    print_names(o, need);
}

static void outline_metrics_errors(void) {
    static BYTE buf[1024];
    OUTLINETEXTMETRICW *o = (OUTLINETEXTMETRICW *)buf;
    UINT need = GetOutlineTextMetricsW(dc, 0, NULL);
    memset(buf, 0xcc, sizeof buf);
    UINT r = GetOutlineTextMetricsW(dc, sizeof *o, o);
    printf("otm struct only: ret=%u size=%u\n", r, o->otmSize);
    print_names(o, sizeof *o);
    memset(buf, 0xcc, sizeof buf);
    r = GetOutlineTextMetricsW(dc, 100, o);
    printf("otm 100 bytes: ret=%u size=%u byte100=%#x\n", r, o->otmSize, buf[100]);
    memset(buf, 0xcc, sizeof buf);
    r = GetOutlineTextMetricsW(dc, need - 2, o);
    printf("otm need-2: ret=%u size=%u\n", r, o->otmSize);
    print_names(o, need - 2);
    printf("otm bad dc: %u\n", GetOutlineTextMetricsW((HDC)0xdead, 0, NULL));
}

static void golden(void) {
    add_fonts();
    printf("enumerated test: %d\n", enumerated(L"Minwine Test"));
    HFONT f = font(L"Minwine Test", -16, FW_NORMAL, 0);
    HGDIOBJ old = SelectObject(dc, f);
    indices();
    glyphs();
    outline_metrics("otm test");
    outline_metrics_errors();
    SelectObject(dc, old);
    DeleteObject(f);

    f = font(L"Minwine Test", -32, FW_NORMAL, 0);
    old = SelectObject(dc, f);
    metrics("A at 32", 'A', 0, &identity);
    outline("B native at 32", 'B', GGO_NATIVE, &identity);
    outline_metrics("otm test at 32");
    SelectObject(dc, old);
    DeleteObject(f);

    f = font(L"Minwine Pair", -16, FW_BOLD, 0);
    old = SelectObject(dc, f);
    metrics("pair bold A", 'A', 0, &identity);
    outline_metrics("otm pair bold");
    SelectObject(dc, old);
    DeleteObject(f);

    f = font(L"Minwine Pair", -16, FW_NORMAL, 0);
    old = SelectObject(dc, f);
    metrics("pair regular A", 'A', 0, &identity);
    SelectObject(dc, old);
    DeleteObject(f);
}

// ------------------------------------------------------------ selfcheck

static GLYPHMETRICS glyph_metrics(UINT ch, UINT flags, const MAT2 *m) {
    GLYPHMETRICS gm;
    memset(&gm, 0, sizeof gm);
    if (GetGlyphOutlineW(dc, ch, GGO_METRICS | flags, &gm, 0, NULL, m) == GDI_ERROR)
        gm.gmBlackBoxX = 0xdead;
    return gm;
}

static int same_gm(GLYPHMETRICS a, GLYPHMETRICS b) {
    return memcmp(&a, &b, sizeof a) == 0;
}

static int is_gm(GLYPHMETRICS g, UINT bx, UINT by, LONG ox, LONG oy, short ix, short iy) {
    return g.gmBlackBoxX == bx && g.gmBlackBoxY == by && g.gmptGlyphOrigin.x == ox && g.gmptGlyphOrigin.y == oy &&
           g.gmCellIncX == ix && g.gmCellIncY == iy;
}

static DWORD bits_of(UINT ch, UINT format, const MAT2 *m, BYTE *buf, DWORD cap, GLYPHMETRICS *gm) {
    memset(buf, 0xcc, cap);
    return GetGlyphOutlineW(dc, ch, format, gm, cap, buf, m);
}

// Learn's rules where Wine 11.22 answers otherwise, and what minwine
// chooses where Learn says nothing.
static void selfcheck_rules(void) {
    static const MAT2 quarter = {{0, 0}, {0, 1}, {0, (short)-1}, {0, 0}};
    // FR_NOT_ENUM: "no process, including the process that called
    // AddFontResourceEx, can enumerate this font" (Wine lists it).
    check("FR_NOT_ENUM is not enumerated", enumerated(L"Minwine Pair") == 0);
    check("an enumerable private font is enumerated", enumerated(L"Minwine Test") == 1);
    // A character the font lacks: its default glyph, .notdef here (no font
    // linking for a private face; Wine draws it from another font).
    check("a missing character is .notdef", same_gm(glyph_metrics('Z', 0, &identity),
                                                     glyph_metrics(0, GGO_GLYPH_INDEX, &identity)));
    // A quarter turn: (x, y) to (-y, x) by MAT2; the black box is the
    // rotated square's (Wine's width wraps around).
    check("a quarter turn's metrics", is_gm(glyph_metrics('A', 0, &quarter), 10, 7, -10, 9, 0, -11));
    // otmusMinimumPPEM: head's lowestRecPPEM, "the smallest recommended
    // size" (Wine answers 0).
    static BYTE buf[1024];
    OUTLINETEXTMETRICW *o = (OUTLINETEXTMETRICW *)buf;
    check("otm", GetOutlineTextMetricsW(dc, sizeof buf, o) == 362);
    check("otmusMinimumPPEM is lowestRecPPEM", o->otmusMinimumPPEM == 8);
    // The TEXTMETRIC inside is GetTextMetricsW's.
    TEXTMETRICW tm;
    check("GetTextMetricsW", GetTextMetricsW(dc, &tm));
    check("otmTextMetrics is GetTextMetricsW's", memcmp(&tm, &o->otmTextMetrics, sizeof tm) == 0);
    // GGO_BEZIER: each quadratic as its exact cubic, the controls two thirds
    // of the way to the quadratic's control (Wine's differ).
    BYTE b[256];
    GLYPHMETRICS gm;
    DWORD n = bits_of('B', GGO_BEZIER, &identity, b, sizeof b, &gm);
    const TTPOLYCURVE *k = (const TTPOLYCURVE *)(b + sizeof(TTPOLYGONHEADER));
    static const LONG want[6][2] = {{65536, 436907}, {152917, 655360}, {327680, 655360},
                                    {502443, 655360}, {589824, 436907}, {589824, 0}};
    int exact = n == 68 && k->wType == TT_PRIM_CSPLINE && k->cpfx == 6;
    for (int i = 0; exact && i < 6; i++) {
        LONG x = k->apfx[i].x.value * 65536 + k->apfx[i].x.fract, y = k->apfx[i].y.value * 65536 + k->apfx[i].y.fract;
        exact = labs(x - want[i][0]) <= 1 && labs(y - want[i][1]) <= 1;
    }
    check("GGO_BEZIER raises quadratics exactly", exact);
}

// The pixels: whole-pixel squares fill their black box exactly.
static void selfcheck_bitmaps(void) {
    static const MAT2 twice = {{0, 2}, {0, 0}, {0, 0}, {0, 2}};
    static BYTE b[2048];
    GLYPHMETRICS gm;
    DWORD n = bits_of('A', GGO_BITMAP, &identity, b, sizeof b, &gm);
    int ok = n == 40;
    for (int y = 0; ok && y < 10; y++)
        ok = b[4 * y] == 0xfe && b[4 * y + 1] == 0 && b[4 * y + 2] == 0 && b[4 * y + 3] == 0;
    check("GGO_BITMAP of a square: 7 bits per DWORD row", ok);
    static const struct {
        UINT format;
        BYTE top;
    } gray[] = {{GGO_GRAY2_BITMAP, 4}, {GGO_GRAY4_BITMAP, 16}, {GGO_GRAY8_BITMAP, 64}};
    for (int i = 0; i < 3; i++) {
        n = bits_of('A', gray[i].format, &identity, b, sizeof b, &gm);
        ok = n == 80;
        for (int y = 0; ok && y < 10; y++)
            for (int x = 0; ok && x < 8; x++)
                ok = b[8 * y + x] == (x < 7 ? gray[i].top : 0);
        char what[64];
        sprintf(what, "GGO_GRAY%d_BITMAP of a square: level %d", 2 << i, gray[i].top);
        check(what, ok);
    }
    n = bits_of('C', GGO_GRAY8_BITMAP, &identity, b, sizeof b, &gm);
    ok = n == 120;
    for (int y = 0; ok && y < 10; y++)
        for (int x = 0; ok && x < 9; x++)
            ok = b[12 * y + x] == ((x >= 2 && x < 7 && y >= 2 && y < 8) ? 0 : 64);
    check("a frame's hole is empty", ok);
    n = bits_of('B', GGO_GRAY8_BITMAP, &identity, b, sizeof b, &gm);
    ok = n == 80;
    for (int y = 0; ok && y < 10; y++)
        for (int x = 0; ok && x < 8; x++)
            ok = abs(b[8 * y + x] - b[8 * y + 7 - x]) <= 1 && b[8 * y + x] <= 64;
    check("an arch's levels are symmetric", ok);
    check("an arch's bottom row is covered", ok && b[72] >= 63 && b[79] >= 63 && b[75] == 64);
    check("an arch's top corners are empty", b[0] == 0 && b[7] == 0);
    n = bits_of('A', GGO_BITMAP, &twice, b, sizeof b, &gm);
    ok = n == 80;
    for (int y = 0; ok && y < 20; y++)
        ok = b[4 * y] == 0xff && b[4 * y + 1] == 0xfc && b[4 * y + 2] == 0;
    check("a square scaled twice: 14 bits per row", ok);
}

// The private font in the rest of GDI.
static void selfcheck_gdi(void) {
    SIZE sz;
    check("extent of ABC", GetTextExtentPoint32W(dc, L"ABC", 3, &sz));
    int inc = glyph_metrics('A', 0, &identity).gmCellIncX + glyph_metrics('B', 0, &identity).gmCellIncX +
              glyph_metrics('C', 0, &identity).gmCellIncX;
    check("the cell increments add up to the extent", sz.cx == inc && inc == 32);
    // ExtTextOutW draws the private face: 'A' is a black 7x10 square, its
    // cell's top-left at (0, 0), the baseline at tmAscent (14).
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 16;
    bi.bmiHeader.biHeight = -20;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    DWORD *px;
    HBITMAP bm = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&px, NULL, 0);
    HGDIOBJ old = SelectObject(dc, bm);
    for (int i = 0; i < 16 * 20; i++)
        px[i] = 0xffffff;
    SetTextColor(dc, 0);
    SetBkMode(dc, TRANSPARENT);
    check("ExtTextOutW", ExtTextOutW(dc, 0, 0, 0, NULL, L"A", 1, NULL));
    int inside = 1, outside = 1;
    for (int y = 0; y < 20; y++)
        for (int x = 0; x < 16; x++) {
            DWORD c = px[16 * y + x] & 0xffffff;
            if (x >= 3 && x < 8 && y >= 5 && y < 13)
                inside &= c == 0;
            if (x < 2 || x >= 10 || y < 3 || y >= 15)
                outside &= c == 0xffffff;
        }
    check("ExtTextOutW draws the private face's square", inside && outside);
    SelectObject(dc, old);
    DeleteObject(bm);
}

static void selfcheck_styles(void) {
    // The collection's bold face for FW_BOLD, by its own name.
    HFONT f = font(L"Minwine Pair", -16, FW_BOLD, 0);
    HGDIOBJ old = SelectObject(dc, f);
    WORD g = 0;
    check("the pair's bold face maps A", GetGlyphIndicesW(dc, L"A", 1, &g, 0) == 1 && g == 2);
    check("the pair's bold face: a wider A", is_gm(glyph_metrics('A', 0, &identity), 9, 10, 2, 10, 13, 0));
    SelectObject(dc, old);
    DeleteObject(f);
    // A simulated italic slants the glyph, not its advance (minwine
    // slants as its text output does).
    f = font(L"Minwine Test", -16, FW_NORMAL, 1);
    old = SelectObject(dc, f);
    GLYPHMETRICS m = glyph_metrics('A', 0, &identity);
    check("a simulated italic slants", m.gmBlackBoxX > 7 && m.gmBlackBoxY == 10 && m.gmCellIncX == 11);
    SelectObject(dc, old);
    DeleteObject(f);
}

static void selfcheck(void) {
    check("add test", AddFontResourceExW(L"minwine-test.ttf", FR_PRIVATE, NULL) == 1);
    check("add pair", AddFontResourceExW(L"minwine-pair.ttc", FR_PRIVATE | FR_NOT_ENUM, NULL) == 2);
    HFONT f = font(L"Minwine Test", -16, FW_NORMAL, 0);
    HGDIOBJ old = SelectObject(dc, f);
    selfcheck_rules();
    selfcheck_bitmaps();
    selfcheck_gdi();
    SelectObject(dc, old);
    DeleteObject(f);
    selfcheck_styles();
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    dc = CreateCompatibleDC(NULL);
    if (argc > 1 && strcmp(argv[1], "selfcheck") == 0) {
        selfcheck();
        printf("gdi glyph selfcheck: %s\n", fails ? "fail" : "pass");
        return fails;
    }
    golden();
    return 0;
}
