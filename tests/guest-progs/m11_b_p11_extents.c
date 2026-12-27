// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312, D1313): sizes a program may ask for and no bitmap has. A
// drawing far beyond its surface costs what the surface holds, a recorded one
// costs what it has points, and a bitmap's size in a metafile is not believed.
// Each drawing gives the pixels of the same one that ends just past the edge.
//
// On Windows (run 52106714478) FillRect, DrawFocusRect and ETO_OPAQUE do, and so
// do the large recorded drawings. A blit whose far edge has no 32-bit number, a
// Rectangle of 2 billion, a stretch by such a size and a pen as wide do not:
// that they fail or draw nothing there is not told apart, and that minwine draws
// them is its own answer (D1418).
#include "m11_b_p11.h"
#include <stddef.h>

#define VAST 0x7FFFFFFF

static Canvas source;

/// One drawing in a rectangle of `w` by `h` from (`x`, `y`).
typedef BOOL (*Draw)(HDC dc, int x, int y, int w, int h);

static BOOL pattern(HDC dc, int x, int y, int w, int h) {
    HBRUSH b = CreateHatchBrush(HS_DIAGCROSS, RGB(200, 0, 60));
    HGDIOBJ was = SelectObject(dc, b);
    BOOL ok = PatBlt(dc, x, y, w, h, PATCOPY);
    SelectObject(dc, was);
    DeleteObject(b);
    return ok;
}
static BOOL invert(HDC dc, int x, int y, int w, int h) { return PatBlt(dc, x, y, w, h, DSTINVERT); }
static BOOL copy(HDC dc, int x, int y, int w, int h) { return BitBlt(dc, x, y, w, h, source.dc, 7, 3, SRCCOPY); }
static BOOL merge(HDC dc, int x, int y, int w, int h) { return BitBlt(dc, x, y, w, h, source.dc, 7, 3, SRCINVERT); }
static BOOL itself(HDC dc, int x, int y, int w, int h) { return BitBlt(dc, x, y, w, h, dc, x + 2, y + 1, SRCCOPY); }
static BOOL fill(HDC dc, int x, int y, int w, int h) {
    RECT r = {x, y, x > 0 && w == VAST ? VAST : x + w, y > 0 && h == VAST ? VAST : y + h};
    return FillRect(dc, &r, GetStockObject(GRAY_BRUSH));
}
static BOOL focus(HDC dc, int x, int y, int w, int h) {
    RECT r = {x, y, x > 0 && w == VAST ? VAST : x + w, y > 0 && h == VAST ? VAST : y + h};
    return DrawFocusRect(dc, &r);
}
static BOOL opaque(HDC dc, int x, int y, int w, int h) {
    RECT r = {x, y, x > 0 && w == VAST ? VAST : x + w, y > 0 && h == VAST ? VAST : y + h};
    SetBkColor(dc, RGB(1, 2, 200));
    return ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &r, NULL, 0, NULL);
}
static BOOL box(HDC dc, int x, int y, int w, int h) {
    return Rectangle(dc, x, y, x > 0 && w == VAST ? VAST : x + w, y > 0 && h == VAST ? VAST : y + h);
}

static const struct {
    const char *name;
    Draw draw;
} draws[] = {
    {"PatBlt, a hatch", pattern},   {"PatBlt, DSTINVERT", invert}, {"BitBlt", copy},
    {"BitBlt, SRCINVERT", merge},   {"BitBlt onto itself", itself}, {"FillRect", fill},
    {"DrawFocusRect", focus},       {"ETO_OPAQUE", opaque},        {"Rectangle", box},
};

static void same(const char *name, Draw draw, const char *how, int w, int h, int near_w, int near_h) {
    Canvas far_ = canvas(), near_ = canvas();
    BitBlt(far_.dc, 0, 0, W, H, source.dc, 0, 0, SRCCOPY);
    BitBlt(near_.dc, 0, 0, W, H, source.dc, 0, 0, SRCCOPY);
    BOOL a = draw(far_.dc, 5, 4, w, h), b = draw(near_.dc, 5, 4, near_w, near_h);
    char line[80];
    snprintf(line, sizeof line, "%s, %s", name, how);
    check(line, a && b && !differ(&far_, &near_) && differ(&far_, &source));
    drop(&far_);
    drop(&near_);
}

static void drawings(void) {
    for (size_t i = 0; i < sizeof draws / sizeof *draws; i++) {
        same(draws[i].name, draws[i].draw, "wide", VAST, 20, 2 * W, 20);
        same(draws[i].name, draws[i].draw, "high", 20, VAST, 20, 2 * H);
        same(draws[i].name, draws[i].draw, "both", VAST, VAST, 2 * W, 2 * H);
    }
}

/// A stretch by a whole factor so large that one source pixel covers all.
static void stretched(void) {
    Canvas c = canvas();
    DWORD first = source.bits[3 * W + 7];
    check("StretchBlt of 2 billion", StretchBlt(c.dc, 0, 0, VAST, VAST, source.dc, 7, 3, 4, 4, SRCCOPY));
    GdiFlush();
    int n = 0;
    for (int i = 0; i < W * H; i++)
        n += ((c.bits[i] ^ first) & 0xFFFFFF) == 0;
    check("is one pixel's colour", n == W * H);
    check("StretchBlt from 2 billion", StretchBlt(c.dc, 0, 0, 10, 10, source.dc, 0, 0, VAST, VAST, SRCCOPY));
    drop(&c);
}

/// A map in 0.01 mm, and a wide pen across all of one: what they cover is known
/// without drawing them.
static void recorded(void) {
    enum { N = 200000 };
    static POINT p[N];
    for (int i = 0; i < N; i++)
        p[i] = (POINT){(int)((unsigned)i * 7919u % 1000003u), (int)((unsigned)i * 6151u % 999983u)};
    HDC dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    LOGBRUSH solid = {BS_SOLID, RGB(9, 9, 9), 0};
    HPEN pen = ExtCreatePen(PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_FLAT | PS_JOIN_BEVEL, 100, &solid, 0, NULL);
    check("a polygon of 200000 points", Polygon(dc, p, N));
    SelectObject(dc, pen);
    check("a wide line", MoveToEx(dc, -500000, 500, NULL) && LineTo(dc, 1000000, 500));
    check("a large ellipse", Ellipse(dc, -900000, -10, 10, 900000));
    HENHMETAFILE m = CloseEnhMetaFile(dc);
    DeleteObject(pen);
    ENHMETAHEADER h = {0};
    GetEnhMetaFileHeader(m, sizeof h, &h);
    RECTL b = h.rclBounds;
    // The polygon's largest points, the ellipse's left and the pen's half width.
    // FAILED on Windows: which bounds it has is open.
    check("their bounds", b.left <= -900000 && b.left >= -900060 && b.top <= -10 && b.top >= -60 && b.right >= 1000000 &&
                              b.right <= 1000060 && b.bottom >= 999900 && b.bottom <= 1000000);
    Canvas c = canvas();
    check("played small", PlayEnhMetaFile(c.dc, m, &(RECT){0, 0, W, H}) && drawn(&c) > 0);
    drop(&c);
    DeleteEnhMetaFile(m);
}

/// A blend has no record in a WMF and becomes a bitmap there: one of 1600
/// million pixels is made coarser. A round pen of 2 billion is wider than all.
static void coarser(void) {
    HDC dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    check("a blend of 40000 by 40000",
          GdiAlphaBlend(dc, 0, 0, 40000, 40000, source.dc, 10, 10, 4, 4, (BLENDFUNCTION){AC_SRC_OVER, 0, 128, 0}));
    LOGBRUSH solid = {BS_SOLID, RGB(9, 9, 9), 0};
    HPEN pen = ExtCreatePen(PS_GEOMETRIC, 0x7FFFFFFE, &solid, 0, NULL);
    HGDIOBJ was = SelectObject(dc, pen);
    HRGN none = CreateRectRgn(0, 0, 10, 10);
    SelectClipRgn(dc, none);
    check("a pen of 2 billion", Polyline(dc, (POINT[]){{1, 1}, {500, 1}, {900, 700}}, 3));
    SelectObject(dc, was);
    DeleteObject(none);
    DeleteObject(pen);
    HENHMETAFILE m = CloseEnhMetaFile(dc);
    HDC s = GetDC(NULL);
    UINT n = GetWinMetaFileBits(m, 0, NULL, MM_ANISOTROPIC, s);
    check("in a WMF of", n > 1000000 && n < 300000000);
    ReleaseDC(NULL, s);
    DeleteEnhMetaFile(m);
}

/// Where a pen drawn at (10, 10) to (50, 40) shows in the row and the column of
/// its middle.
static int breadth(HENHMETAFILE m, RECT to) {
    Canvas c = canvas();
    PlayEnhMetaFile(c.dc, m, &to);
    GdiFlush();
    int n = 0;
    for (int x = 0; x < 25; x++)
        n += (c.bits[25 * W + x] & 0xFFFFFF) == 0;
    drop(&c);
    return n;
}

/// A picture played a thousandth larger or smaller has lines no wider.
static void pens(void) {
    RECT frame = screen_frame(), all = screen_rect();
    for (int width = 1; width <= 6; width++) {
        HDC dc = CreateEnhMetaFileW(NULL, NULL, &frame, NULL);
        HPEN pen = CreatePen(PS_SOLID, width, 0);
        HGDIOBJ was = SelectObject(dc, pen);
        Rectangle(dc, 10, 10, 50, 40);
        SelectObject(dc, was);
        DeleteObject(pen);
        HENHMETAFILE m = CloseEnhMetaFile(dc);
        char line[40];
        snprintf(line, sizeof line, "a pen of %d", width);
        RECT more = {0, 0, all.right + 1, all.bottom + 1}, less = {0, 0, all.right - 1, all.bottom - 1};
        check(line, breadth(m, all) == width && breadth(m, more) == width && breadth(m, less) == width);
        DeleteEnhMetaFile(m);
    }
}

/// An RLE bitmap that says it has more bytes than its record: not drawn, and
/// nothing beyond the record is read, whatever the metafile is played into.
static void coded(void) {
    struct {
        BITMAPINFOHEADER h;
        RGBQUAD colors[256];
    } bi = {{sizeof bi.h, 8, 2, 1, 8, BI_RLE8, 8}, {{0}}};
    static const BYTE runs[] = {8, 3, 0, 0, 8, 200, 0, 1};
    static const DWORD sizes[] = {8, 0, 13, 5000, 0x7FFFFFFF, 0xFFFFFFFF};
    static BYTE b[8192];
    for (int wmf = 0; wmf < 2; wmf++) {
        HDC dc = wmf ? CreateMetaFileW(NULL) : CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
        Rectangle(dc, 0, 0, 40, 40);
        StretchDIBits(dc, 0, 0, 40, 40, 0, 0, 8, 2, runs, (BITMAPINFO *)&bi, DIB_RGB_COLORS, SRCCOPY);
        UINT n;
        if (wmf) {
            HMETAFILE w = CloseMetaFile(dc);
            n = GetMetaFileBitsEx(w, sizeof b, b);
            DeleteMetaFile(w);
        } else {
            HENHMETAFILE e = CloseEnhMetaFile(dc);
            n = GetEnhMetaFileBits(e, sizeof b, b);
            DeleteEnhMetaFile(e);
        }
        UINT at = 0;
        while (at + sizeof bi.h < n && memcmp(b + at, &bi.h, sizeof bi.h))
            at += 2;
        check(wmf ? "the bitmap is in the WMF" : "the bitmap is in the EMF", at + sizeof bi.h < n);
        for (size_t i = 0; i < sizeof sizes / sizeof *sizes; i++) {
            memcpy(b + at + offsetof(BITMAPINFOHEADER, biSizeImage), &sizes[i], 4);
            HENHMETAFILE e = wmf ? SetWinMetaFileBits(n, b, NULL, NULL) : SetEnhMetaFileBits(n, b);
            dc = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
            BOOL whole = PlayEnhMetaFile(dc, e, &(RECT){0, 0, 40, 40});
            HENHMETAFILE again = CloseEnhMetaFile(dc);
            UINT size = GetEnhMetaFileBits(again, 0, NULL);
            HDC s = GetDC(NULL);
            UINT windows = GetWinMetaFileBits(e, 0, NULL, MM_ANISOTROPIC, s);
            ReleaseDC(NULL, s);
            char line[60];
            snprintf(line, sizeof line, "%s, %lu bytes said", wmf ? "WMF" : "EMF", sizes[i]);
            // The first is what the record has. On Windows (run 52106714478) an
            // EMF with one of the next four plays or is no metafile; it is not
            // drawn here.
            check(line, e && size && windows && size < n + 4000 && (wmf || whole == (i == 0)));
            DeleteEnhMetaFile(again);
            DeleteEnhMetaFile(e);
        }
    }
}

static int CALLBACK deletes(HDC dc, HANDLETABLE *t, const ENHMETARECORD *r, int n, LPARAM data) {
    int *seen = (int *)data;
    if (++*seen == 3)
        DeleteEnhMetaFile((HENHMETAFILE)t->objectHandle[0]);
    PlayEnhMetaFileRecord(dc, t, r, n);
    return 1;
}

static HMETAFILE current;
static int CALLBACK deletes_wmf(HDC dc, HANDLETABLE *t, METARECORD *r, int n, LPARAM data) {
    int *seen = (int *)data;
    if (++*seen == 3)
        DeleteMetaFile(current);
    PlayMetaFileRecord(dc, t, r, n);
    return 1;
}

/// A procedure deletes the metafile it is shown: the records go on. For a WMF
/// so on Windows, for an EMF not, or it is not deleted (run 52106714478): open.
static void deleted(void) {
    enum { N = 30000 };
    HDC e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL), w = CreateMetaFileW(NULL);
    for (int i = 0; i < N; i++) {
        Rectangle(e, i % 40, 1, 50 + i % 9, 50);
        Rectangle(w, i % 40, 1, 50 + i % 9, 50);
    }
    HENHMETAFILE m = CloseEnhMetaFile(e);
    current = CloseMetaFile(w);
    Canvas c = canvas();
    int seen = 0;
    EnumEnhMetaFile(c.dc, m, deletes, &seen, &(RECT){0, 0, W, H});
    check("an EMF deleted by its procedure", seen >= N && !GetEnhMetaFileBits(m, 0, NULL));
    seen = 0;
    EnumMetaFile(c.dc, current, deletes_wmf, (LPARAM)&seen);
    check("a WMF deleted by its procedure", seen >= N && !GetMetaFileBitsEx(current, 0, NULL));
    drop(&c);
}

int main(void) {
    source = canvas();
    for (int i = 0; i < W * H; i++)
        source.bits[i] = (DWORD)i * 2654435761u >> 8;
    drawings();
    stretched();
    recorded();
    coarser();
    pens();
    coded();
    deleted();
    return fails;
}
