// level: crt
// link: gdi32 user32
//
// M11, P10 (D1310, D1404), self-checking (D49): where Windows and Wine 11.23
// differ. "r1" marks what the probe m11_waves_gdi_probe and the other
// m11_b_p10 programs showed in native run 51923981536. This program itself ran
// in 52106714478 ("r2", D1418), in both widths, and what it checks passed there
// but for what says "refuted": of that the run says only that Windows does
// something else, and minwine's answer is inferred.
#include "m11_b_p10_font.h"
#include <limits.h>

static HGDIOBJ NONE = (HGDIOBJ)(ULONG_PTR)0x7FFF0004;

/// The last error that a call leaves alone.
#define NOTHING 0xBEEF

/// An error that 64-bit Windows sets and WoW64 does not (r1).
#define WIDE(error) (sizeof(void *) == 8 ? (error) : NOTHING)

/// The value is `want` and the last error `error`.
#define FAILS(e, want, error)                                                                                          \
    do {                                                                                                               \
        SetLastError(NOTHING);                                                                                         \
        long long v_ = (long long)(e);                                                                                 \
        DWORD e_ = GetLastError();                                                                                     \
        const BOOL ok_ = v_ == (long long)(want) && e_ == (error);                                                     \
        check(#e, ok_);                                                                                                \
        if (!ok_)                                                                                                      \
            printf("  %lld, error %lu\n", v_, e_);                                                                     \
    } while (0)

/// An error that r2 refuted; that the last error stays is inferred.
#define UNHEARD(e, want) FAILS(e, want, NOTHING)

/// A handle of the wrong or no type.
static void handles(void) {
    HRGN r = CreateRectRgn(0, 0, 4, 4);
    RECT over = {1, 1, 2, 2};
    PALETTEENTRY e[2] = {{0}};
    SIZE s;
    float f;
    UNHEARD(OffsetRgn(NONE, 1, 1), 0);
    UNHEARD(SetRectRgn(NONE, 0, 0, 1, 1), 0);
    FAILS(EqualRgn(NONE, r), 0, NOTHING); // r1
    UNHEARD(RectInRegion(NONE, &over), 0);
    FAILS(GetRegionData(NONE, 0, NULL), 0, WIDE(ERROR_INVALID_HANDLE));
    // r1.
    RECT box;
    FAILS(GetRgnBox(NONE, &box), 0, NOTHING);
    FAILS(CombineRgn(r, r, NONE, RGN_OR), 0, WIDE(ERROR_INVALID_HANDLE));
    FAILS(PtInRegion(NONE, 1, 1), 0, WIDE(ERROR_INVALID_HANDLE));
    FAILS(SetBitmapBits((HBITMAP)NONE, 4, e), 0, WIDE(ERROR_INVALID_HANDLE));
    FAILS(GetRandomRgn(NULL, r, 1), -1, WIDE(ERROR_INVALID_HANDLE));
    UNHEARD(GetMiterLimit(NULL, &f), 0);
    UNHEARD((int)GetNearestColor(NULL, 0), -1);
    FAILS(CancelDC(NULL), 0, ERROR_INVALID_HANDLE);
    UNHEARD(GetBoundsRect(NULL, &over, 0), 0);
    UNHEARD(SetBoundsRect(NULL, &over, 0), 0);
    FAILS((int)GetNearestPaletteIndex(NONE, 0), -1, WIDE(ERROR_INVALID_HANDLE));
    UNHEARD(SetPaletteEntries(NONE, 0, 1, e), 0);
    UNHEARD(AnimatePalette(NONE, 0, 2, e), 0);
    UNHEARD(ResizePalette(NONE, 4), 0);
    FAILS(GetBitmapDimensionEx((HBITMAP)NONE, &s), 0, WIDE(ERROR_INVALID_HANDLE));
    FAILS(SetBitmapDimensionEx((HBITMAP)NONE, 1, 1, NULL), 0, WIDE(ERROR_INVALID_HANDLE));
    FAILS(PolyBezierTo(NULL, (POINT *)&over, 2), 0, ERROR_INVALID_HANDLE);
    // r1: a DC's own state answers without a DC.
    FAILS(GetStretchBltMode(NULL), 0, NOTHING);
    FAILS(GetPolyFillMode(NULL), 0, NOTHING);
    FAILS(GetGraphicsMode(NULL), 0, NOTHING);
    FAILS(GetArcDirection(NULL), 0, NOTHING);
    FAILS((int)GetLayout(NULL), -1, ERROR_INVALID_PARAMETER);
    FAILS((int)GetDCBrushColor(NULL), -1, ERROR_INVALID_PARAMETER);
    FAILS((int)GetDCPenColor(NULL), -1, ERROR_INVALID_PARAMETER);
    FAILS((int)SetDCPenColor(NULL, 0), -1, ERROR_INVALID_PARAMETER);
    // r1.
    FAILS(DeleteObject(NULL), 0, NOTHING);
    FAILS(DeleteDC(NULL), 0, ERROR_INVALID_HANDLE);
    FAILS(BeginPath(NULL), 0, ERROR_INVALID_HANDLE);
    FAILS(StretchBlt(dc, 0, 0, 1, 1, NULL, 0, 0, 1, 1, SRCCOPY), 0, ERROR_INVALID_HANDLE);
    DeleteObject(r);
}

static void regions(void) {
    POINT tri[] = {{2, 2}, {12, 2}, {2, 12}};
    FAILS(CreatePolygonRgn(tri, 3, 3), 0, NOTHING);                 // r1
    FAILS(CreatePolygonRgn(tri, 1, WINDING), 0, ERROR_INVALID_PARAMETER); // r1
    struct {
        RGNDATAHEADER h;
        RECT r[2];
    } d = {{sizeof(RGNDATAHEADER), RDH_RECTANGLES, 2, 0, {0, 0, 20, 20}}, {{0, 0, 4, 4}, {10, 0, 14, 4}}};
    // Learn: nCount is "the number of bytes pointed to by lpRgnData". r1: only
    // a count of 0 is an error.
    FAILS(ExtCreateRegion(NULL, 0, (RGNDATA *)&d), 0, ERROR_INVALID_PARAMETER);
    FAILS(ExtCreateRegion(NULL, sizeof d - 1, (RGNDATA *)&d), 0, NOTHING);
    d.h.nCount = 3;
    FAILS(ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d), 0, NOTHING);
    d.h.nCount = 2;
    HRGN r = ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d);
    BYTE b[256];
    DWORD need = GetRegionData(r, 0, NULL);
    check("GetRegionData says how much", need == sizeof d);
    // Learn: "the actual number of bytes used (less than or equal to nCount)".
    check("GetRegionData gives the bytes used", GetRegionData(r, sizeof b, (RGNDATA *)b) == need &&
                                                    GetRegionData(r, need, (RGNDATA *)b) == need);
    FAILS(GetRegionData(r, need - 1, (RGNDATA *)b), 0, WIDE(ERROR_INVALID_PARAMETER)); // r1
    // Learn: 0 when the region is NULL, here a DC without a clip region; -1
    // when the function fails. r1: an unknown index is not a failure.
    check("GetRandomRgn without a clip region", GetRandomRgn(dc, r, 1) == 0);
    FAILS(GetRandomRgn(dc, r, 6), 0, NOTHING);
    // A region's coordinates have 27 bits and a sign (Learn, CreateRectRgn).
    // One that would need a rectangle for each of its rows is refused here
    // (D1310), and not with that error on Windows, which may make it.
    FAILS(CreateRoundRectRgn(INT_MIN, 0, INT_MIN + 1, 9, 3, 3), 0, ERROR_INVALID_PARAMETER);
    FAILS(CreateEllipticRgn(0, 0, 1 << 28, 9), 0, WIDE(ERROR_INVALID_PARAMETER));
    POINT tall[] = {{0, 0}, {1 << 26, 0}, {0, 1 << 26}};
    SetLastError(NOTHING);
    HRGN huge = CreatePolygonRgn(tall, 3, ALTERNATE);
    check("a region of 2^26 rows", huge ? GetObjectType(huge) == OBJ_REGION : GetLastError() != NOTHING);
    DeleteObject(huge);
    // r1: an empty rectangle within a region is in it.
    RECT none = {1, 1, 1, 1}, touching = {4, 0, 10, 4};
    check("RectInRegion of an empty rectangle", RectInRegion(r, &none));
    check("RectInRegion of one that touches", !RectInRegion(r, &touching));
    check("OffsetClipRgn without a clip region", OffsetClipRgn(dc, 1, 1) == SIMPLEREGION && !GetRandomRgn(dc, r, 1));
    // r1: Windows says COMPLEXREGION where Wine 11.23 says SIMPLEREGION.
    check("IntersectClipRect", IntersectClipRect(dc, 2, 2, 10, 10) == COMPLEXREGION);
    FAILS(ExtSelectClipRgn(dc, r, 9), 0, WIDE(ERROR_INVALID_PARAMETER));
    SelectClipRgn(dc, NULL);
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

/// Small regions that combine to more than 2^20 rectangles: minwine refuses
/// that many (D1310), Windows may give them. What was there stays, or all is
/// done.
static void limits(void) {
    HRGN c = lines(1100, TRUE), r = lines(1100, FALSE), out = CreateRectRgn(1, 2, 3, 4);
    HRGN same = CreateRectRgn(1, 2, 3, 4);
    for (int mode = RGN_AND; mode <= RGN_DIFF; mode++) {
        int kind = CombineRgn(out, c, r, mode);
        check("CombineRgn", kind == ERROR ? EqualRgn(out, same) : kind == COMPLEXREGION && !EqualRgn(out, same));
        SetRectRgn(out, 1, 2, 3, 4);
    }
    HDC mem = CreateCompatibleDC(NULL);
    HBITMAP b = CreateBitmap(8, 8, 1, 32, NULL);
    HGDIOBJ was = SelectObject(mem, b);
    check("a clip of many columns", ExtSelectClipRgn(mem, c, RGN_COPY) == COMPLEXREGION);
    for (int mode = RGN_AND; mode <= RGN_DIFF; mode++) {
        ExtSelectClipRgn(mem, c, RGN_COPY);
        int kind = ExtSelectClipRgn(mem, r, mode);
        check("ExtSelectClipRgn", kind == ERROR ? GetClipRgn(mem, out) == 1 && EqualRgn(out, c) : kind != ERROR);
    }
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
    // r1: the last point given, though Learn has "the ending point of the
    // closing line".
    check("PolyDraw", PolyDraw(dc, line, types, 3) && GetCurrentPositionEx(dc, &p) && p.x == 5 && p.y == 5);
    types[1] = 9;
    FAILS(PolyDraw(dc, line, types, 3), 0, WIDE(ERROR_INVALID_PARAMETER));
    FAILS(PolyBezier(dc, line, 3), 0, ERROR_INVALID_PARAMETER);
    FAILS(PolyBezierTo(dc, line, 2), 0, ERROR_INVALID_PARAMETER);
    INT one[] = {1};
    FAILS(PolyPolygon(dc, line, one, 1), 0, ERROR_INVALID_PARAMETER);
    FAILS(SetMiterLimit(dc, 0.5f, NULL), 0, WIDE(ERROR_INVALID_PARAMETER));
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

/// r1: the path functions' error without a path, which WoW64 leaves out.
static void no_path(void) {
    AbortPath(dc);
    for (int open = 0; open < 2; open++) {
        FAILS(StrokePath(dc), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
        FAILS(GetPath(dc, NULL, NULL, 0), -1, WIDE(ERROR_CAN_NOT_COMPLETE));
        BeginPath(dc);
    }
    AbortPath(dc);
    FAILS(EndPath(dc), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
    FAILS(CloseFigure(dc), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
    FAILS(FillPath(dc), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
    FAILS(StrokeAndFillPath(dc), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
    FAILS(FlattenPath(dc), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
    FAILS(WidenPath(dc), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
    FAILS(PathToRegion(dc), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
    FAILS(SelectClipPath(dc, RGN_COPY), 0, WIDE(ERROR_CAN_NOT_COMPLETE));
    POINT p;
    BYTE t;
    BeginPath(dc);
    MoveToEx(dc, 1, 1, NULL);
    LineTo(dc, 5, 1);
    EndPath(dc);
    FAILS(GetPath(dc, &p, &t, 1), -1, WIDE(ERROR_INVALID_PARAMETER));
    AbortPath(dc);
    FAILS(SetArcDirection(dc, 3), 0, WIDE(ERROR_INVALID_PARAMETER));
}

/// r1: with GM_ADVANCED an arc goes as SetArcDirection says, and the world
/// transform's mirroring turns it over with the shape, as an axis that points
/// up does; in GM_COMPATIBLE such an axis turns nothing over: the direction
/// is that on the device. (Learn, SetGraphicsMode: "always draws arcs in the
/// counterclockwise direction in logical space".)
static void advanced(void) {
    const XFORM mirror = {-1, 0, 0, 1, 24, 0}, turn = {0, 1, -1, 0, 24, 0}, one = {1, 0, 0, 1, 0, 0};
    for (int up = 0; up < 2; up++) {
        if (up) {
            SetMapMode(dc, MM_ANISOTROPIC);
            SetWindowExtEx(dc, 1, 1, NULL);
            SetViewportExtEx(dc, 1, -1, NULL);
            SetViewportOrgEx(dc, 0, 24, NULL);
        }
        SetGraphicsMode(dc, GM_COMPATIBLE);
        SetArcDirection(dc, AD_CLOCKWISE);
        check("GM_COMPATIBLE, clockwise", quarters(4, 4, 20, 20) == (up ? 8 : 1 | 4 | 8));
        SetArcDirection(dc, AD_COUNTERCLOCKWISE);
        check("GM_COMPATIBLE, counterclockwise", quarters(4, 4, 20, 20) == (up ? 1 | 2 | 4 : 2));
        SetGraphicsMode(dc, GM_ADVANCED);
        check("GM_ADVANCED, counterclockwise", quarters(4, 4, 20, 20) == (up ? 8 : 2));
        SetWorldTransform(dc, &mirror);
        check("mirrored", quarters(4, 4, 20, 20) == (up ? 4 : 1));
        SetArcDirection(dc, AD_CLOCKWISE);
        check("mirrored, clockwise", quarters(4, 4, 20, 20) == (up ? 1 | 2 | 8 : 2 | 4 | 8));
        SetWorldTransform(dc, &one);
        check("GM_ADVANCED, clockwise", quarters(4, 4, 20, 20) == (up ? 1 | 2 | 4 : 1 | 4 | 8));
    }
    SetMapMode(dc, MM_TEXT);
    SetViewportOrgEx(dc, 0, 0, NULL);
    SetArcDirection(dc, AD_COUNTERCLOCKWISE);
    SetWorldTransform(dc, &turn);
    check("a turned arc is turned", quarters(4, 4, 20, 20) == 8);
    SetWorldTransform(dc, &one);
    SetGraphicsMode(dc, GM_COMPATIBLE);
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
    check("GetAspectRatioFilterEx", GetAspectRatioFilterEx(dc, &s) && !s.cx && !s.cy);
    // Learn: SYSPAL_ERROR for a device without a palette.
    check("GetSystemPaletteUse", !GetSystemPaletteUse(dc) && !SetSystemPaletteUse(dc, SYSPAL_NOSTATIC));
    // r1.
    FAILS(UpdateColors(dc), 0, NOTHING);
    FAILS(CreateDIBPatternBrushPt(NULL, DIB_RGB_COLORS), 0, NOTHING);
    // A reset leaves no bounds: what is added is all there is (r2). r1: those
    // of a DC that never was reset start at 0,0.
    RECT b = {9, 9, 9, 9}, add = {3, 4, 8, 9};
    SetBoundsRect(dc, NULL, DCB_ENABLE | DCB_RESET);
    SetBoundsRect(dc, &add, DCB_ACCUMULATE);
    check("SetBoundsRect after a reset", GetBoundsRect(dc, &b, DCB_RESET) == DCB_SET && EqualRect(&b, &add));
    SetBoundsRect(dc, NULL, DCB_DISABLE | DCB_RESET);
    HDC fresh = CreateCompatibleDC(NULL);
    SetBoundsRect(fresh, &add, DCB_ACCUMULATE);
    check("SetBoundsRect adds to 0,0", GetBoundsRect(fresh, &b, 0) == DCB_SET && !b.left && !b.top && b.right == 8 && b.bottom == 9);
    DeleteDC(fresh);
    // r1: an information context draws nothing.
    HDC ic = CreateICA("DISPLAY", NULL, NULL, NULL);
    check("an information context", GetObjectType(ic) == OBJ_DC);
    FAILS((int)SetPixel(ic, 0, 0, 0xFF), -1, NOTHING);
    check("PatBlt on it", PatBlt(ic, 0, 0, 0, 0, PATCOPY));
    DeleteDC(ic);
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
    // Learn has -100 to 100. Refused with that error it is not (r2): taken, or
    // refused in another way.
    BOOL taken = SetColorAdjustment(dc, &a);
    check("a contrast of 101", GetColorAdjustment(dc, &a) && a.caContrast == (taken ? 101 : 20));
}

static int calls;

/// Run 52106714478: the 20 static colours in this order.
static const COLORREF colours[20] = {
    0x000000, 0xFFFFFF, 0x0000FF, 0x00FF00, 0x00FFFF, 0xFF0000, 0xFF00FF, 0xFFFF00, 0x808080, 0xC0C0C0,
    0x000080, 0x008000, 0x008080, 0x800000, 0x800080, 0x808000, 0xC0DCC0, 0xF0C8A4, 0xF0FBFF, 0xA4A0A0};
static BOOL as_there;

static int CALLBACK one_pen(LPVOID object, LPARAM data) {
    const LOGPEN *p = object;
    as_there &= data == 5 && p->lopnStyle == (UINT)calls / 20 && !p->lopnWidth.x && p->lopnColor == colours[calls % 20];
    calls++;
    return 7;
}

static int CALLBACK one_brush(LPVOID object, LPARAM data) {
    const LOGBRUSH *b = object;
    as_there &= data == 5 && b->lbStyle == (calls < 20 ? BS_SOLID : BS_HATCHED) && b->lbColor == colours[calls % 20] &&
                b->lbHatch == (ULONG_PTR)(calls < 20 ? 0 : calls / 20 - 1);
    calls++;
    return 7;
}

static void objects(void) {
    // r1: it calls back and returns what the callback did, though Learn has 0
    // when there are too many objects, as on a true-colour DC.
    as_there = TRUE;
    check("EnumObjects of pens", EnumObjects(dc, OBJ_PEN, one_pen, 5) == 7 && calls == 100 && as_there);
    calls = 0;
    check("EnumObjects of brushes", EnumObjects(dc, OBJ_BRUSH, one_brush, 5) == 7 && calls == 140 && as_there);
}

/// Run 52106714478: what a Rectangle covers at its right and bottom.
static void edges(void) {
    const HGDIOBJ pens[] = {GetStockObject(BLACK_PEN), GetStockObject(NULL_PEN), CreatePen(PS_INSIDEFRAME, 3, 0)};
    static const struct {
        const char *name;
        int mode, last[3]; // the last column of a rectangle that ends at 20
    } modes[] = {{"compatible", GM_COMPATIBLE, {19, 18, 19}}, {"advanced", GM_ADVANCED, {20, 19, 19}},
                 {"compatible again", GM_COMPATIBLE, {19, 18, 19}}};
    HGDIOBJ brush = SelectObject(dc, GetStockObject(BLACK_BRUSH));
    for (int m = 0; m < 3; m++)
        for (int p = 0; p < 3; p++) {
            char name[64];
            const int x = modes[m].last[p], y = x - 8;
            SetGraphicsMode(dc, modes[m].mode);
            HGDIOBJ was = SelectObject(dc, pens[p]);
            clear();
            Rectangle(dc, 5, 5, 20, 12);
            SelectObject(dc, was);
            snprintf(name, sizeof name, "Rectangle, %s, pen %d", modes[m].name, p);
            check(name, dark() == (x - 4) * (y - 4) && at(5, 5) && at(x, y));
        }
    SelectObject(dc, brush);
    DeleteObject(pens[2]);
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
    // r1: a mask smaller than the source is an error, though Learn has it
    // replicated.
    WORD one[2] = {0x80, 0}; // the first pixel is a byte's highest bit
    mask = CreateBitmap(2, 2, 1, 1, one);
    PatBlt(src, 0, 0, 6, 6, BLACKNESS);
    clear();
    FAILS(PlgBlt(dc, same, src, 0, 0, 6, 6, mask, 0, 0), 0, ERROR_INVALID_PARAMETER);
    check("PlgBlt with a small mask draws nothing", !dark());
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
    check("GetFontData past a table's end", GetFontData(dc, TAG('h', 'e', 'a', 'd'), 50, got, 40) == 4);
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
    // Learn names the values.
    WORD g;
    FAILS(GetFontData(NULL, 0, 0, NULL, 0), GDI_ERROR, ERROR_INVALID_HANDLE);
    UNHEARD(GetFontUnicodeRanges(NULL, NULL), 0);
    UNHEARD(GetTextFaceW(NULL, 0, NULL), 0);
    FAILS(GetTextFaceW(dc, 0, (WCHAR *)&g), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetTextFaceA(dc, -1, (char *)&g), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetTextCharsetInfo(NULL, NULL, 0), DEFAULT_CHARSET, WIDE(ERROR_INVALID_HANDLE));
    UNHEARD(SetMapperFlags(NULL, 0), GDI_ERROR);
    FAILS(AddFontMemResourceEx(NULL, 16, NULL, &n), 0, ERROR_INVALID_PARAMETER);
    FAILS(AddFontMemResourceEx(&lf, sizeof lf, NULL, NULL), 0, ERROR_INVALID_PARAMETER);
    check("AddFontMemResourceEx of no font", !AddFontMemResourceEx(&lf, sizeof lf, NULL, &n));
    check("GetGlyphIndicesA of a negative count", GetGlyphIndicesA(dc, "A", -1, &g, 0) == GDI_ERROR);
    check("PolyTextOutW of no texts on no DC", PolyTextOutW(NULL, NULL, 0)); // r2
    POLYTEXTW none = {0};
    FAILS(PolyTextOutW(dc, &none, -1), 0, ERROR_INVALID_PARAMETER);
    HeapFree(GetProcessHeap(), 0, got);
    HeapFree(GetProcessHeap(), 0, p);
}

/// A mapping's functions where Learn's conditions are stricter than Wine's.
static void mapping(void) {
    const XFORM twice = {2, 0, 0, 2, 1, -1}, flat = {1, 1, 1, 1, 0, 0};
    BOOL(WINAPI * get)(HDC, DWORD, XFORM *) = (void *)GetProcAddress(GetModuleHandleA("gdi32"), "GetTransform");
    XFORM x = {9, 9, 9, 9, 9, 9};
    POINT p = {1, 1};
    // r1: only in GM_ADVANCED, and without an error; a mode that is none
    // changes nothing, 4 sets the transform.
    FAILS(ModifyWorldTransform(dc, &twice, MWT_LEFTMULTIPLY), 0, NOTHING);
    SetGraphicsMode(dc, GM_ADVANCED);
    FAILS(ModifyWorldTransform(dc, &twice, 5), 0, NOTHING);
    FAILS(ModifyWorldTransform(dc, &twice, 0), 0, NOTHING);
    FAILS(ModifyWorldTransform(dc, &flat, MWT_LEFTMULTIPLY), 0, NOTHING);
    check("the transform is as it was",
          GetWorldTransform(dc, &x) && x.eM11 == 1 && !x.eM12 && !x.eM21 && x.eM22 == 1 && !x.eDx && !x.eDy);
    check("ModifyWorldTransform, mode 4", ModifyWorldTransform(dc, &twice, 4));
    ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
    SetGraphicsMode(dc, GM_COMPATIBLE);
    FAILS(ModifyWorldTransform(NULL, &twice, MWT_IDENTITY), 0, ERROR_INVALID_HANDLE);
    FAILS(GetWorldTransform(NULL, &x), 0, NOTHING);
    FAILS(get(dc, 0x999, &x), 0, NOTHING); // r1
    FAILS(get(NULL, 0x203, &x), 0, NOTHING); // r1
    UNHEARD(LPtoDP(NULL, &p, 1), 0);
}

static BOOL near_to(float a, float b) {
    return a - b < 0.01f && b - a < 0.01f;
}

/// Points of the open path, their types in `t`.
static int path_of(const WCHAR *text, UINT options, const RECT *r, const INT *dx, POINT *p, BYTE *t) {
    clear();
    BeginPath(dc);
    BOOL ok = ExtTextOutW(dc, 1, 2, options, r, text, (UINT)lstrlenW(text), dx);
    EndPath(dc);
    return ok && !dark() ? GetPath(dc, p, t, 64) : -1;
}

static int width(const WCHAR *text) {
    SIZE s = {-1, -1};
    GetTextExtentPoint32W(dc, text, lstrlenW(text), &s);
    return s.cx;
}

/// Widths, kerning, spacing and text in paths (Minwine Test at 16 pixels: A is
/// 11 wide with its ink from 2 to 9, B 10, the space 4, no glyph 8). What r1
/// showed, it showed with Minwine Kern, which has the same glyphs.
static void text(void) {
    int v[4], fit, dx[7];
    float f[2] = {0};
    ABCFLOAT abc[2] = {{0}};
    KERNINGPAIR pairs[4];
    WORD g[3] = {2, 1, 2}, past = 999;
    SIZE s;
    POINT p[64];
    BYTE t[64];
    AddFontResourceExA("minwine-test.ttf", FR_PRIVATE, 0);
    AddFontResourceExA("minwine-kern.ttf", FR_PRIVATE, 0);
    HGDIOBJ was = SelectObject(dc, font("Minwine Test", 400));
    // Learn: a character the font lacks has the default character's width.
    check("GetCharWidth32W of missing characters", GetCharWidth32W(dc, '@', 'A', v) && v[0] == 8 && v[1] == 11 &&
                                                       GetCharWidth32W(dc, 0x416, 0x416, v) && v[0] == 8);
    // Learn, LPtoDP: it fails when "the converted device coordinates exceed 27
    // bits". r1: it succeeds far beyond (what it then gives is not settled).
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1, 1, NULL);
    SetViewportExtEx(dc, 1 << 10, 1 << 10, NULL);
    POINT remote = {(1 << 17) - 1, -(1 << 17)};
    check("LPtoDP within 27 bits", LPtoDP(dc, &remote, 1) && remote.x == (1 << 27) - (1 << 10) && remote.y == -(1 << 27));
    remote.x = 1 << 17;
    remote.y = 0;
    check("LPtoDP past 27 bits", LPtoDP(dc, &remote, 1));
    SetMapMode(dc, MM_TEXT);
    // r1: a sixteenth of the width, 704 and 640 of 1024 units at 16 pixels.
    check("GetCharWidthFloatW", GetCharWidthFloatW(dc, 'A', 'B', f) && f[0] == 11 / 16.0f && f[1] == 10 / 16.0f);
    check("GetCharWidthFloatA", GetCharWidthFloatA(dc, 'B', 'B', f) && f[0] == 10 / 16.0f);
    check("GetCharABCWidthsFloatW",
          GetCharABCWidthsFloatW(dc, 'A', 'B', abc) && near_to(abc[0].abcfA, 2) && near_to(abc[0].abcfB, 7) &&
              near_to(abc[0].abcfC, 2) && near_to(abc[1].abcfA + abc[1].abcfB + abc[1].abcfC, 10));
    // Learn: integers unless the transform makes them something else: those of
    // GetCharABCWidths, the lean of a simulated italic in them.
    HGDIOBJ upright = SelectObject(dc, CreateFontA(-13, 0, 0, 0, 400, TRUE, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, "Minwine Test"));
    ABC whole[2] = {{0}};
    BOOL alike = GetCharABCWidthsW(dc, 'A', 'B', whole) && GetCharABCWidthsFloatW(dc, 'A', 'B', abc);
    for (int i = 0; i < 2; i++)
        alike = alike && abc[i].abcfA == whole[i].abcA && abc[i].abcfB == whole[i].abcB && abc[i].abcfC == whole[i].abcC;
    check("GetCharABCWidthsFloatW of a leaning font is GetCharABCWidthsW", alike);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 2, 2, NULL);
    SetViewportExtEx(dc, 3, 3, NULL);
    check("in larger units they are fractions", GetCharABCWidthsFloatW(dc, 'A', 'B', abc) &&
                                                    (abc[0].abcfB != (int)abc[0].abcfB || abc[1].abcfB != (int)abc[1].abcfB));
    SetMapMode(dc, MM_TEXT);
    DeleteObject(SelectObject(dc, upright));
    check("GetCharABCWidthsFloatA", GetCharABCWidthsFloatA(dc, 'A', 'A', abc) && near_to(abc[0].abcfB, 7));
    // In no header: GetCharABCWidthsI's arguments. The space has the box
    // of one pixel that GetCharABCWidths gives it.
    BOOL(WINAPI * float_i)(HDC, UINT, UINT, WORD *, ABCFLOAT *) =
        (void *)GetProcAddress(GetModuleHandleA("gdi32"), "GetCharABCWidthsFloatI");
    check("GetCharABCWidthsFloatI",
          float_i(dc, 0, 2, g, abc) && near_to(abc[0].abcfB, 7) && near_to(abc[1].abcfB, 1) &&
              float_i(dc, 2, 1, NULL, abc) && near_to(abc[0].abcfA, 2));
    // r1.
    FAILS(GetCharWidth32W(NULL, 'A', 'A', v), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetCharWidth32W(dc, 'B', 'A', v), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetCharWidth32W(dc, 'A', 0x10000, v), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetCharWidth32A(dc, 'A', 256, v), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetTextExtentPoint32W(NULL, L"A", 1, &s), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetTextExtentPoint32W(dc, L"A", -1, &s), 0, ERROR_INVALID_PARAMETER);
    FAILS(GetTextExtentPoint32W(dc, L"A", 1, NULL), 0, 0);
    FAILS(SetTextJustification(NULL, 1, 1), 0, NOTHING);
    check("GetCharWidthI past the last glyph is glyph 0's width", GetCharWidthI(dc, past, 1, NULL, v) && v[0] == 8);
    UNHEARD(GetTextExtentPointI(NULL, g, 3, &s), 0);
    UNHEARD(GetTextExtentPointI(dc, g, -1, &s), 0);
    check("GetTextExtentPointI past the last glyph", GetTextExtentPointI(dc, &past, 1, &s) && s.cx == 8);
    UNHEARD(SetTextCharacterExtra(NULL, 1), (int)0x80000000);
    // r1: the ends of characters that do not fit are left as they were.
    SetTextCharacterExtra(dc, 2);
    dx[2] = -1;
    check("character extra", GetTextExtentExPointW(dc, L"A A", 3, 31, &fit, dx, &s) && s.cx == 32 && dx[0] == 13 &&
                                 dx[1] == 19 && dx[2] == -1 && fit == 2);
    check("character extra after glyphs",
          GetTextExtentExPointI(dc, g, 3, 31, &fit, dx, &s) && s.cx == 32 && dx[2] == -1 && fit == 2);
    // r1: the extra comes on top of lpDx.
    INT at10[2] = {10, 10};
    SetBkMode(dc, TRANSPARENT);
    check("lpDx and character extra", path_of(L"AA", 0, NULL, at10, p, t) == 10 && p[5].x == p[0].x + 12);
    SetBkMode(dc, OPAQUE);
    // r1: an extra that would leave nothing of a character is not taken.
    SetTextCharacterExtra(dc, -20);
    check("character extra of -20", width(L"BB") == 20);
    SetTextCharacterExtra(dc, 0);
    // r1: a justification is shared out over the breaks of each text, rounded
    // at each: 10 over three makes 3, 7 and 10, 2 makes 1, 1 and 2, -3 over
    // two makes -1, -3 and -4. (Learn, SetTextJustification, has an error term
    // that runs on from one text of a line to the next.)
    static const struct {
        int extra, breaks, one, ends[7];
    } just[] = {{10, 3, 27, {10, 17, 27, 35, 45, 52, 61}}, {2, 3, 25, {10, 15, 25, 29, 39, 44, 53}}, {-3, 2, 23, {10, 13, 23, 25, 35, 38, 47}},
                {7, 0, 24, {10, 14, 24, 28, 38, 42, 52}}, {0, 3, 24, {10, 14, 24, 28, 38, 42, 52}}};
    for (int i = 0; i < 5; i++) {
        SetTextJustification(dc, just[i].extra, just[i].breaks);
        check("SetTextJustification, each end",
              GetTextExtentExPointW(dc, L"B B B B", 7, 1000, &fit, dx, &s) && fit == 7 && !memcmp(dx, just[i].ends, sizeof dx));
        BOOL alike = width(L"B B") == just[i].one;
        TextOutW(dc, 0, 0, L"B B", 3);
        check("SetTextJustification, the next text gets the same", alike && width(L"B B") == just[i].one);
    }
    SetTextJustification(dc, 5, 2);
    check("justified glyphs", GetTextExtentPointI(dc, g, 3, &s) && s.cx == 26 + 3);
    SetTextJustification(dc, 0, 0);
    check("the extent of no text", GetTextExtentPoint32W(dc, L"", 0, &s) && !s.cx && !s.cy); // r1
    // r1: in OPAQUE mode the text's box comes first, and each figure of a
    // glyph ends with its first point again.
    check("a path of text with its box", path_of(L"A", 0, NULL, NULL, p, t) == 9 && p[0].x == 1 && p[0].y == 2 &&
                                             p[2].x == 12 && p[2].y == 20 && t[3] == (PT_LINETO | PT_CLOSEFIGURE) &&
                                             p[4].x == 3 && p[4].y == 16 && p[8].x == 3 && p[8].y == 16 &&
                                             t[4] == PT_MOVETO && t[7] == PT_LINETO && t[8] == (PT_LINETO | PT_CLOSEFIGURE));
    SetBkMode(dc, TRANSPARENT);
    // A quadratic curve as the cubic one it is.
    check("a path of a curve",
          path_of(L"B", 0, NULL, NULL, p, t) == 8 && p[0].x == 2 && p[0].y == 16 && t[1] == PT_BEZIERTO &&
              p[1].x == 2 && p[1].y == 9 && p[2].x == 3 && p[2].y == 6 && p[3].x == 6 && p[3].y == 6);
    // r1: ETO_OPAQUE's rectangle is a figure, ETO_CLIPPED leaves nothing in the
    // path. (r2: the call fails then, or draws the text at once: open.)
    RECT r = {0, 0, 60, 30};
    check("a path takes the opaque rectangle",
          path_of(L"A", ETO_OPAQUE, &r, NULL, p, t) == 9 && !p[0].x && p[2].x == 60 && p[2].y == 30 && p[6].x == 10);
    path_of(L"A", ETO_CLIPPED, &r, NULL, p, t);
    check("a path takes no clipped text", GetPath(dc, p, t, 64) == 0);
    SetTextAlign(dc, TA_RIGHT | TA_BASELINE);
    check("a path of aligned text", path_of(L"A", 0, NULL, NULL, p, t) == 5 && p[0].x == 1 - 11 + 2 && p[0].y == 2);
    SetTextAlign(dc, TA_LEFT | TA_TOP);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1, 1, NULL);
    SetViewportExtEx(dc, 4, 2, NULL);
    // r2 refuted widths that follow the horizontal unit. Learn, SetGraphicsMode:
    // in GM_COMPATIBLE only the height is scaled, and here a unit of the font's
    // is two pixels each way, half a unit along the text.
    check("a path in logical units", path_of(L"A", 0, NULL, NULL, p, t) == 5 && p[0].x == 1 + 1 && p[2].x >= 5 &&
                                         p[2].x <= 6 && p[0].y == 2 + 14 && p[1].y == 2 + 4);
    check("widths in logical units", GetCharWidth32W(dc, 'A', 'A', v) && v[0] >= 5 && v[0] <= 6 &&
                                         GetCharWidthFloatW(dc, 'A', 'A', f) && near_to(f[0], 5.5f / 16) &&
                                         GetTextExtentPoint32W(dc, L"AA", 2, &s) && s.cx == 11 && s.cy == 18);
    SetGraphicsMode(dc, GM_ADVANCED);
    check("widths in GM_ADVANCED", GetCharWidth32W(dc, 'A', 'A', v) && v[0] == 11 &&
                                       GetTextExtentPoint32W(dc, L"AA", 2, &s) && s.cx == 22 && s.cy == 18);
    SetGraphicsMode(dc, GM_COMPATIBLE);
    SetMapMode(dc, MM_TEXT);
    SetBkMode(dc, OPAQUE);
    DeleteObject(SelectObject(dc, font("Minwine Kern", 400)));
    // r1: an array that is too small takes what it holds, though Learn has an
    // error; one of none is an error. The space has a pair, U+00A0, the same
    // glyph, has none.
    check("GetKerningPairsW without an array", GetKerningPairsW(dc, 0, NULL) == 4 && GetKerningPairsA(dc, 0, NULL) == 3);
    FAILS(GetKerningPairsW(dc, 0, pairs), 0, ERROR_INVALID_PARAMETER);
    check("GetKerningPairsW into three", GetKerningPairsW(dc, 3, pairs) == 3 && pairs[0].wFirst == ' ' && pairs[2].wSecond == 0x416);
    UNHEARD(GetKerningPairsW(NULL, 0, NULL), 0);
    // Run 52106714478: 8 pixels high at 0.4, 6 above the baseline and 2 below.
    const XFORM small = {0.4f, 0, 0, 0.4f, 0, 0};
    SetGraphicsMode(dc, GM_ADVANCED);
    SetWorldTransform(dc, &small);
    check("the extent of small text", GetTextExtentPoint32W(dc, L"BB", 2, &s) && s.cx == 20 && s.cy == 20);
    ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
    SetGraphicsMode(dc, GM_COMPATIBLE);
    RemoveFontResourceExA("minwine-kern.ttf", FR_PRIVATE, 0);
    RemoveFontResourceExA("minwine-test.ttf", FR_PRIVATE, 0);
    DeleteObject(SelectObject(dc, was));
}

/// r2 shows 25,-8 on the way back, though the arithmetic is exact: open.
static void open_questions(void) {
    // m11_b_p10_objects' mapping, whose DPtoLP does not give the point back in
    // r1, though the arithmetic is exact.
    const XFORM shear = {4, 1, 0, 0.5f, -6, 12};
    int saved = SaveDC(dc);
    SetGraphicsMode(dc, GM_ADVANCED);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 8, 50, NULL);
    SetViewportExtEx(dc, -16, 25, NULL);
    SetWindowOrgEx(dc, 40, -30, NULL);
    SetWorldTransform(dc, &shear);
    POINT p = {24, -8};
    LPtoDP(dc, &p, 1);
    printf("24,-8 is %ld,%ld on the device", p.x, p.y);
    DPtoLP(dc, &p, 1);
    printf(" and %ld,%ld again\n", p.x, p.y);
    RestoreDC(dc, saved);
}

int main(void) {
    // A run that ends early shows how far it came.
    setvbuf(stdout, NULL, _IONBF, 0);
    start();
    // First: a DC that has had a world transform keeps the edges.
    edges();
    mapping();
    text();
    handles();
    regions();
    limits();
    checkerboard();
    curves();
    no_path();
    advanced();
    palette_brush();
    queries();
    adjustment();
    objects();
    parallelogram();
    fonts();
    open_questions();
    return fails;
}
