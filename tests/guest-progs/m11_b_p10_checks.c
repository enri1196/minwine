// level: crt
// link: gdi32 user32
//
// M11, P10 (D1310), self-checking (D49): where Learn's rules and Wine 11.23
// differ, or where Learn gives an error Wine does not report. What Learn
// leaves open is minwine's own answer, marked "inferred" here and in D1310,
// for a native run to settle.
#include "m11_b_p10_font.h"
#include <limits.h>

static HGDIOBJ NONE = (HGDIOBJ)(ULONG_PTR)0x7FFF0004;

/// The value is `want` and the last error `error`.
#define FAILS(e, want, error)                                                                                          \
    do {                                                                                                               \
        SetLastError(0xBEEF);                                                                                          \
        long long v_ = (long long)(e);                                                                                 \
        DWORD e_ = GetLastError();                                                                                     \
        check(#e, v_ == (long long)(want) && e_ == (error));                                                           \
    } while (0)

/// ERROR_INVALID_HANDLE for a handle of the wrong or no type: inferred.
static void handles(void) {
    HRGN r = CreateRectRgn(0, 0, 4, 4);
    RECT over = {1, 1, 2, 2};
    PALETTEENTRY e[2] = {{0}};
    SIZE s;
    float f;
    FAILS(OffsetRgn(NONE, 1, 1), 0, ERROR_INVALID_HANDLE);
    FAILS(SetRectRgn(NONE, 0, 0, 1, 1), 0, ERROR_INVALID_HANDLE);
    FAILS(EqualRgn(NONE, r), 0, ERROR_INVALID_HANDLE);
    FAILS(RectInRegion(NONE, &over), 0, ERROR_INVALID_HANDLE);
    FAILS(GetRegionData(NONE, 0, NULL), 0, ERROR_INVALID_HANDLE);
    FAILS(GetRandomRgn(NULL, r, 1), -1, ERROR_INVALID_HANDLE);
    FAILS(GetMiterLimit(NULL, &f), 0, ERROR_INVALID_HANDLE);
    FAILS((int)GetNearestColor(NULL, 0), -1, ERROR_INVALID_HANDLE);
    FAILS(CancelDC(NULL), 0, ERROR_INVALID_HANDLE);
    FAILS(GetBoundsRect(NULL, &over, 0), 0, ERROR_INVALID_HANDLE);
    FAILS(SetBoundsRect(NULL, &over, 0), 0, ERROR_INVALID_HANDLE);
    FAILS((int)GetNearestPaletteIndex(NONE, 0), -1, ERROR_INVALID_HANDLE);
    FAILS(SetPaletteEntries(NONE, 0, 1, e), 0, ERROR_INVALID_HANDLE);
    FAILS(AnimatePalette(NONE, 0, 2, e), 0, ERROR_INVALID_HANDLE);
    FAILS(ResizePalette(NONE, 4), 0, ERROR_INVALID_HANDLE);
    FAILS(GetBitmapDimensionEx((HBITMAP)NONE, &s), 0, ERROR_INVALID_HANDLE);
    FAILS(SetBitmapDimensionEx((HBITMAP)NONE, 1, 1, NULL), 0, ERROR_INVALID_HANDLE);
    FAILS(PolyBezierTo(NULL, (POINT *)&over, 2), 0, ERROR_INVALID_HANDLE);
    DeleteObject(r);
}

static void regions(void) {
    POINT tri[] = {{2, 2}, {12, 2}, {2, 12}};
    FAILS(CreatePolygonRgn(tri, 3, 3), 0, ERROR_INVALID_PARAMETER);
    struct {
        RGNDATAHEADER h;
        RECT r[2];
    } d = {{sizeof(RGNDATAHEADER), RDH_RECTANGLES, 2, 0, {0, 0, 20, 20}}, {{0, 0, 4, 4}, {10, 0, 14, 4}}};
    // Learn: nCount is "the number of bytes pointed to by lpRgnData".
    FAILS(ExtCreateRegion(NULL, 16, (RGNDATA *)&d), 0, ERROR_INVALID_PARAMETER);
    d.h.nCount = 3;
    FAILS(ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d), 0, ERROR_INVALID_PARAMETER);
    d.h.nCount = 2;
    HRGN r = ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d);
    BYTE b[256];
    DWORD need = GetRegionData(r, 0, NULL);
    check("GetRegionData says how much", need == sizeof d);
    // Learn: "the actual number of bytes used (less than or equal to nCount)".
    check("GetRegionData gives the bytes used", GetRegionData(r, sizeof b, (RGNDATA *)b) == need &&
                                                    GetRegionData(r, need, (RGNDATA *)b) == need);
    FAILS(GetRegionData(r, need - 1, (RGNDATA *)b), 0, ERROR_INVALID_PARAMETER);
    // Learn: 0 when the region is NULL, here a DC without a clip region; -1
    // when the function fails. That an unknown index does is inferred.
    check("GetRandomRgn without a clip region", GetRandomRgn(dc, r, 1) == 0);
    FAILS(GetRandomRgn(dc, r, 9), -1, ERROR_INVALID_PARAMETER);
    // A region's coordinates have 27 bits and a sign (Learn, CreateRectRgn);
    // one that would need a rectangle for each of its rows is refused, with
    // an error that is inferred.
    FAILS(CreateRoundRectRgn(INT_MIN, 0, INT_MIN + 1, 9, 3, 3), 0, ERROR_INVALID_PARAMETER);
    FAILS(CreateEllipticRgn(0, 0, 1 << 28, 9), 0, ERROR_INVALID_PARAMETER);
    POINT tall[] = {{0, 0}, {1 << 26, 0}, {0, 1 << 26}};
    FAILS(CreatePolygonRgn(tall, 3, ALTERNATE), 0, ERROR_NOT_ENOUGH_MEMORY);
    // RectInRegion of an empty rectangle: FALSE is inferred.
    RECT none = {1, 1, 1, 3};
    check("RectInRegion of an empty rectangle", !RectInRegion(r, &none));
    check("OffsetClipRgn without a clip region (inferred)", OffsetClipRgn(dc, 1, 1) == SIMPLEREGION);
    DeleteObject(r);
}

/// `n` columns (or rows) two apart, one pixel thick.
static HRGN lines(int n, BOOL columns) {
    RGNDATA *d = HeapAlloc(GetProcessHeap(), 0, sizeof(RGNDATAHEADER) + n * sizeof(RECT));
    RGNDATAHEADER h = {sizeof h, RDH_RECTANGLES, n, 0, {0, 0, 2 * n, 2 * n}};
    d->rdh = h;
    for (int i = 0; i < n; i++) {
        RECT c = {2 * i, 0, 2 * i + 1, 2 * n}, r = {0, 2 * i, 2 * n, 2 * i + 1};
        ((RECT *)d->Buffer)[i] = columns ? c : r;
    }
    HRGN r = ExtCreateRegion(NULL, sizeof(RGNDATAHEADER) + n * sizeof(RECT), d);
    HeapFree(GetProcessHeap(), 0, d);
    return r;
}

/// Small regions that combine to more than 2^20 rectangles. The size of
/// that limit is minwine's own, and the error inferred (D1310).
static void limits(void) {
    HRGN c = lines(1100, TRUE), r = lines(1100, FALSE), out = CreateRectRgn(1, 2, 3, 4);
    HRGN same = CreateRectRgn(1, 2, 3, 4);
    for (int mode = RGN_AND; mode <= RGN_DIFF; mode++) {
        FAILS(CombineRgn(out, c, r, mode), ERROR, ERROR_NOT_ENOUGH_MEMORY);
        check("the destination stays", EqualRgn(out, same));
    }
    HDC mem = CreateCompatibleDC(NULL);
    HBITMAP b = CreateBitmap(8, 8, 1, 32, NULL);
    HGDIOBJ was = SelectObject(mem, b);
    check("a clip of many columns", ExtSelectClipRgn(mem, c, RGN_COPY) == COMPLEXREGION);
    for (int mode = RGN_AND; mode <= RGN_DIFF; mode++) {
        FAILS(ExtSelectClipRgn(mem, r, mode), ERROR, ERROR_NOT_ENOUGH_MEMORY);
    }
    check("the clip stays", GetClipRgn(mem, out) == 1 && EqualRgn(out, c));
    SelectObject(mem, was);
    DeleteObject(b);
    DeleteDC(mem);

    // A child's DC draws within both windows' regions (GetDC's, of a class
    // with CS_PARENTDC, only within its parent's).
    HWND top = CreateWindowExA(0, "STATIC", "", WS_POPUP, 0, 0, 2200, 2200, NULL, NULL, NULL, NULL);
    HWND child = CreateWindowExA(0, "STATIC", "", WS_CHILD, 0, 0, 2200, 2200, top, NULL, NULL, NULL);
    check("two windows", top && child && SetWindowRgn(top, c, FALSE) && SetWindowRgn(child, r, FALSE));
    HDC d = GetDC(top);
    check("the outer window's DC", d && ReleaseDC(top, d));
    // Drawing has no such limit: what it makes lies on its surface.
    d = GetDCEx(child, NULL, DCX_CACHE);
    check("the inner window's DC", d && ReleaseDC(child, d));
    PAINTSTRUCT ps;
    check("the inner window's paint", BeginPaint(child, &ps) && EndPaint(child, &ps));
    DestroyWindow(top);
    DeleteObject(out);
    DeleteObject(same);
}

/// MaskBlt through a checkerboard, whose squares are more than 2^20: every
/// pixel takes the operation of its mask pixel (Learn, MaskBlt).
static void checkerboard(void) {
    enum { N = 1450, STRIDE = (N + 15) / 16 * 2 };
    BITMAPINFO bi = {{sizeof bi.bmiHeader, N, -N, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0}}};
    DWORD *to, *from;
    HDC d = CreateCompatibleDC(NULL), s = CreateCompatibleDC(NULL);
    HBITMAP db = CreateDIBSection(NULL, &bi, DIB_RGB_COLORS, (void **)&to, NULL, 0);
    HBITMAP sb = CreateDIBSection(NULL, &bi, DIB_RGB_COLORS, (void **)&from, NULL, 0);
    HGDIOBJ dw = SelectObject(d, db), sw = SelectObject(s, sb);
    BYTE *bits = HeapAlloc(GetProcessHeap(), 0, STRIDE * N);
    for (int y = 0; y < N; y++) {
        for (int x = 0; x < STRIDE; x++) bits[y * STRIDE + x] = y % 2 ? 0x55 : 0xAA;
        for (int x = 0; x < N; x++) {
            to[y * N + x] = 0x102030;
            from[y * N + x] = (DWORD)(y * N + x);
        }
    }
    HBITMAP mask = CreateBitmap(N, N, 1, 1, bits);
    check("MaskBlt through a checkerboard",
          MaskBlt(d, 0, 0, N, N, s, 0, 0, mask, 0, 0, MAKEROP4(SRCCOPY, DSTINVERT)));
    GdiFlush();
    int wrong = 0;
    for (int y = 0; y < N; y++)
        for (int x = 0; x < N; x++) {
            DWORD want = (x + y) % 2 ? 0xEFDFCF : (DWORD)(y * N + x);
            wrong += (to[y * N + x] & 0xFFFFFF) != want;
        }
    check("MaskBlt's pixels", wrong == 0);
    SelectObject(d, dw);
    SelectObject(s, sw);
    DeleteObject(mask);
    DeleteObject(db);
    DeleteObject(sb);
    DeleteDC(d);
    DeleteDC(s);
    HeapFree(GetProcessHeap(), 0, bits);
}

static void curves(void) {
    POINT line[] = {{1, 1}, {5, 1}, {5, 5}};
    BYTE types[] = {PT_MOVETO, PT_LINETO, PT_LINETO | PT_CLOSEFIGURE};
    POINT p;
    // Learn: "The current position is set to the ending point of the closing
    // line"; a native run is to confirm it.
    check("PolyDraw", PolyDraw(dc, line, types, 3) && GetCurrentPositionEx(dc, &p) && p.x == 1 && p.y == 1);
    INT one[] = {1};
    FAILS(PolyPolygon(dc, line, one, 1), 0, ERROR_INVALID_PARAMETER);
    FAILS(SetMiterLimit(dc, 0.5f, NULL), 0, ERROR_INVALID_PARAMETER);
    clear();
    MoveToEx(dc, 0, 12, NULL);
    check("ArcTo draws a line to its start", ArcTo(dc, 4, 4, 20, 20, 0, 12, 12, 0) && at(2, 12));
    clear();
    MoveToEx(dc, 12, 12, NULL);
    check("AngleArc draws a line to its start", AngleArc(dc, 12, 12, 8, 0, 90) && at(16, 12));
    clear();
    MoveToEx(dc, 12, 12, NULL);
    check("AngleArc of a negative angle goes clockwise",
          AngleArc(dc, 12, 12, 8, 0, -90) && GetCurrentPositionEx(dc, &p) && p.x == 12 && p.y == 20);
}

/// Learn, SetGraphicsMode: with GM_ADVANCED GDI "always draws arcs in the
/// counterclockwise direction in logical space", and they "fully respect the
/// device context's world-to-device transformation". Wine 11.23 follows the
/// arc direction there. That MM_LOMETRIC's axis counts as mirrored is
/// inferred.
static void advanced(void) {
    XFORM flip = {1, 0, 0, -1, 0, 24}, turn = {0, 1, -1, 0, 24, 0}, one = {1, 0, 0, 1, 0, 0};
    SetArcDirection(dc, AD_CLOCKWISE);
    check("GM_COMPATIBLE follows the arc direction", quarters(4, 4, 20, 20) == (1 | 4 | 8));
    SetGraphicsMode(dc, GM_ADVANCED);
    check("GM_ADVANCED draws counterclockwise", quarters(4, 4, 20, 20) == 2);
    SetWorldTransform(dc, &flip);
    check("a mirrored arc is mirrored", quarters(4, 4, 20, 20) == 8);
    SetWorldTransform(dc, &turn);
    check("a turned arc is turned", quarters(4, 4, 20, 20) == 8);
    SetWorldTransform(dc, &one);
    SetViewportOrgEx(dc, 12, 12, NULL);
    SetMapMode(dc, MM_LOMETRIC);
    check("MM_LOMETRIC (inferred)", quarters(-20, 20, 20, -20) == (1 | 4 | 8));
    SetMapMode(dc, MM_TEXT);
    SetViewportOrgEx(dc, 0, 0, NULL);
    SetGraphicsMode(dc, GM_COMPATIBLE);
    SetArcDirection(dc, AD_COUNTERCLOCKWISE);
}

/// CreateDIBPatternBrushPt with DIB_PAL_COLORS: the colour table's WORDs are
/// indices into the palette of the DC the brush is drawn on (Learn).
static void palette_brush(void) {
    struct {
        BITMAPINFOHEADER h;
        WORD index[2];
        BYTE bits[4];
    } b = {{sizeof b.h, 1, 1, 1, 8, BI_RGB, 0, 0, 0, 2, 0}, {1, 0}, {0}};
    struct {
        WORD version, count;
        PALETTEENTRY e[2];
    } p = {0x300, 2, {{1, 2, 3, 0}, {4, 5, 6, 0}}};
    HPALETTE pal = CreatePalette((LOGPALETTE *)&p);
    HGDIOBJ was = SelectObject(dc, CreateDIBPatternBrushPt(&b, DIB_PAL_COLORS));
    HPALETTE old = SelectPalette(dc, pal, FALSE);
    PatBlt(dc, 0, 0, 1, 1, PATCOPY);
    check("DIB_PAL_COLORS uses the DC's palette", GetPixel(dc, 0, 0) == RGB(4, 5, 6));
    SelectPalette(dc, old, FALSE);
    PatBlt(dc, 0, 0, 1, 1, PATCOPY);
    check("whichever it is then", GetPixel(dc, 0, 0) == RGB(0x80, 0, 0));
    DeleteObject(SelectObject(dc, was));
    DeleteObject(pal);
}

static void queries(void) {
    SIZE s = {5, 5};
    check("GetAspectRatioFilterEx (inferred)", GetAspectRatioFilterEx(dc, &s) && !s.cx && !s.cy);
    // Learn: SYSPAL_ERROR for a device without a palette.
    check("GetSystemPaletteUse", !GetSystemPaletteUse(dc) && !SetSystemPaletteUse(dc, SYSPAL_NOSTATIC));
    check("UpdateColors has nothing to change (inferred)", UpdateColors(dc));
    FAILS(CreateDIBPatternBrushPt(NULL, DIB_RGB_COLORS), 0, ERROR_INVALID_PARAMETER);
}

static void adjustment(void) {
    COLORADJUSTMENT a;
    memset(&a, 0x55, sizeof a);
    check("GetColorAdjustment of a new DC",
          GetColorAdjustment(dc, &a) && a.caSize == sizeof a && !a.caFlags && a.caRedGamma == 10000 &&
              a.caReferenceBlack == 0 && a.caReferenceWhite == 10000 && !a.caContrast && !a.caRedGreenTint);
    a.caContrast = 20;
    check("SetColorAdjustment", SetColorAdjustment(dc, &a));
    memset(&a, 0x55, sizeof a);
    check("is kept", GetColorAdjustment(dc, &a) && a.caContrast == 20);
    a.caContrast = 101;
    FAILS(SetColorAdjustment(dc, &a), 0, ERROR_INVALID_PARAMETER);
}

static int calls;

static int CALLBACK one_object(LPVOID object, LPARAM data) {
    calls++;
    return object != NULL && data == 5;
}

static void objects(void) {
    // Learn: 0 and no call when there are too many objects to enumerate.
    check("EnumObjects of a true-colour DC", !EnumObjects(dc, OBJ_PEN, one_object, 5) && !calls);
}

static void parallelogram(void) {
    DWORD *px;
    HBITMAP b;
    HDC src = new_dc(&px, &b);
    PatBlt(src, 0, 0, 6, 2, BLACKNESS);
    PatBlt(src, 0, 0, 2, 6, BLACKNESS);
    POINT same[] = {{2, 2}, {8, 2}, {2, 8}}, lean[] = {{2, 2}, {14, 2}, {8, 14}};
    clear();
    check("PlgBlt shears",
          PlgBlt(dc, lean, src, 0, 0, 6, 6, NULL, 0, 0) && at(5, 3) && at(9, 12) && !at(3, 12) && !at(16, 12));
    // Learn: a mask's 1 takes the source, 0 keeps the destination.
    WORD rows[6] = {0xFFFF, 0, 0xFFFF, 0, 0xFFFF, 0};
    HBITMAP mask = CreateBitmap(6, 6, 1, 1, rows);
    clear();
    check("PlgBlt through a mask",
          PlgBlt(dc, same, src, 0, 0, 6, 6, mask, 0, 0) && at(2, 2) && !at(2, 3) && at(2, 4) && !at(2, 7));
    DeleteObject(mask);
    // Learn: a mask smaller than the source is replicated.
    WORD one[2] = {0x80, 0}; // the first pixel is a byte's highest bit
    mask = CreateBitmap(2, 2, 1, 1, one);
    PatBlt(src, 0, 0, 6, 6, BLACKNESS);
    clear();
    check("PlgBlt repeats a small mask", PlgBlt(dc, same, src, 0, 0, 6, 6, mask, 0, 0) && dark() == 9 && at(2, 2) &&
                                             at(6, 6) && !at(3, 2) && !at(2, 3));
    DeleteObject(mask);
    DeleteDC(src);
    DeleteObject(b);
}

static int CALLBACK one_family(const LOGFONTA *lf, const TEXTMETRICA *tm, DWORD type, LPARAM data) {
    calls += !strcmp(lf->lfFaceName, (const char *)data);
    return 1;
}

static void fonts(void) {
    DWORD size, n;
    BYTE *p = load("minwine-pair.ttc", &size), *got = HeapAlloc(GetProcessHeap(), 0, size);
    HANDLE h = AddFontMemResourceEx(p, size, NULL, &n);
    LOGFONTA lf = {0};
    lf.lfCharSet = DEFAULT_CHARSET;
    strcpy(lf.lfFaceName, "Minwine Pair");
    calls = 0;
    EnumFontFamiliesExA(dc, &lf, one_family, (LPARAM) "Minwine Pair", 0);
    // Learn: a font from memory is private and not enumerable.
    check("a font from memory is not enumerated", h && n == 2 && there("Minwine Pair") && !calls);
    HGDIOBJ was = SelectObject(dc, font("Minwine Pair", 700));
    // Learn: a table of 0 is the font's own data, `ttcf` the whole file.
    DWORD face = GetFontData(dc, 0, 0, NULL, 0);
    check("GetFontData of a face of a collection",
          face < size && GetFontData(dc, 0, 0, got, face) == face && !memcmp(got, p + size - face, face));
    check("GetFontData past a table's end (inferred)", GetFontData(dc, TAG('h', 'e', 'a', 'd'), 50, got, 40) == 4);
    // Learn: an offset "greater than or equal to the size of the table" is an
    // error.
    check("GetFontData at a table's end", GetFontData(dc, TAG('h', 'e', 'a', 'd'), 54, got, 40) == GDI_ERROR &&
                                              GetFontData(dc, TAG('h', 'e', 'a', 'd'), 54, NULL, 0) == GDI_ERROR &&
                                              GetFontData(dc, 0, face, got, 1) == GDI_ERROR);
    DeleteObject(SelectObject(dc, was));
    check("RemoveFontMemResourceEx", RemoveFontMemResourceEx(h) && !there("Minwine Pair"));
    check("only once", !RemoveFontMemResourceEx(h));
    // Learn: a removed font is gone once no DC uses it.
    check("RemoveFontResourceEx",
          AddFontResourceExA("minwine-test.ttf", FR_PRIVATE, 0) == 1 && there("Minwine Test") &&
              !RemoveFontResourceExA("minwine-test.ttf", 0, 0) &&
              RemoveFontResourceExA("minwine-test.ttf", FR_PRIVATE, 0) && !there("Minwine Test"));
    // Learn names the values; the errors are inferred.
    void *bad = (void *)16;
    WORD g;
    FAILS(GetFontData(NULL, 0, 0, NULL, 0), GDI_ERROR, ERROR_INVALID_HANDLE);
    FAILS(GetFontData(dc, 0, 0, bad, 16), GDI_ERROR, ERROR_NOACCESS);
    FAILS(GetFontUnicodeRanges(NULL, NULL), 0, ERROR_INVALID_HANDLE);
    FAILS(GetFontUnicodeRanges(dc, bad), 0, ERROR_NOACCESS);
    FAILS(GetTextFaceW(NULL, 0, NULL), 0, ERROR_INVALID_HANDLE);
    FAILS(GetTextFaceW(dc, 0, (WCHAR *)&g), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetTextFaceA(dc, -1, (char *)&g), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetTextCharsetInfo(NULL, NULL, 0), DEFAULT_CHARSET, ERROR_INVALID_HANDLE);
    FAILS(GetTextCharsetInfo(dc, bad, 0), DEFAULT_CHARSET, ERROR_NOACCESS);
    FAILS(SetMapperFlags(NULL, 0), GDI_ERROR, ERROR_INVALID_HANDLE);
    FAILS(AddFontMemResourceEx(NULL, 16, NULL, &n), 0, ERROR_INVALID_PARAMETER);
    FAILS(AddFontMemResourceEx(&lf, sizeof lf, NULL, NULL), 0, ERROR_INVALID_PARAMETER);
    check("AddFontMemResourceEx that cannot say how many adds none",
          !AddFontMemResourceEx(p, size, NULL, bad) && !there("Minwine Pair"));
    check("AddFontMemResourceEx of no font", !AddFontMemResourceEx(&lf, sizeof lf, NULL, &n));
    check("AddFontMemResourceEx outside memory", !AddFontMemResourceEx(bad, 64, NULL, &n));
    check("GetGlyphIndicesA of a negative count", GetGlyphIndicesA(dc, "A", -1, &g, 0) == GDI_ERROR);
    check("PolyTextOutW on no DC", !PolyTextOutW(NULL, NULL, 0));
    FAILS(PolyTextOutW(dc, NULL, -1), 0, ERROR_INVALID_PARAMETER);
    HeapFree(GetProcessHeap(), 0, got);
    HeapFree(GetProcessHeap(), 0, p);
}

int main(void) {
    start();
    handles();
    regions();
    limits();
    checkerboard();
    curves();
    advanced();
    palette_brush();
    queries();
    adjustment();
    objects();
    parallelogram();
    fonts();
    return fails;
}
