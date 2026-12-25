// level: crt
// link: gdi32 user32
//
// M11, P10 (D1310), self-checking (D49): where Learn's rules and Wine 11.22
// differ, or where Learn gives an error Wine does not report. What Learn
// leaves open is minwine's own answer, marked "inferred" here and in D1310,
// for a native run to settle.
#include "m11_b_p10.h"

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
    // Learn: dwCount is the size of the data.
    FAILS(ExtCreateRegion(NULL, 16, (RGNDATA *)&d), 0, ERROR_INVALID_PARAMETER);
    d.h.nCount = 3;
    FAILS(ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d), 0, ERROR_INVALID_PARAMETER);
    d.h.nCount = 2;
    HRGN r = ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d);
    BYTE b[256];
    DWORD need = GetRegionData(r, 0, NULL);
    check("GetRegionData says how much", need == sizeof d);
    // Learn: "the return value is always dwCount".
    check("GetRegionData gives dwCount back", GetRegionData(r, sizeof b, (RGNDATA *)b) == sizeof b);
    // Learn: an empty rectangle has no part in the region (inferred).
    RECT none = {1, 1, 1, 3};
    check("RectInRegion of an empty rectangle", !RectInRegion(r, &none));
    check("OffsetClipRgn without a clip region (inferred)", OffsetClipRgn(dc, 1, 1) == SIMPLEREGION);
    DeleteObject(r);
}

static void curves(void) {
    POINT line[] = {{1, 1}, {5, 1}, {5, 5}};
    BYTE types[] = {PT_MOVETO, PT_LINETO, PT_LINETO | PT_CLOSEFIGURE};
    POINT p;
    // Learn: a closed figure's line ends the drawing where it started.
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
    DeleteDC(src);
    DeleteObject(b);
}

int main(void) {
    start();
    handles();
    regions();
    curves();
    queries();
    adjustment();
    objects();
    parallelogram();
    return fails;
}
