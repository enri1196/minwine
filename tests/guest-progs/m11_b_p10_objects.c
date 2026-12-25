// level: crt
// link: gdi32 user32
//
// M11, P10 (D1310): a DC's mapping and transforms, what it answers, bounding
// rectangles, palettes, bitmap bits and dimensions, DIB pattern brushes and
// PlgBlt on an off-screen DIB.
#include "m11_b_p10.h"

static HGDIOBJ NONE = (HGDIOBJ)(ULONG_PTR)0x7FFF0005;

static void getters(void) {
    CALL(GetStretchBltMode(dc));
    CALL(GetPolyFillMode(dc));
    CALL(GetGraphicsMode(dc));
    CALL(GetLayout(dc));
    SetStretchBltMode(dc, COLORONCOLOR);
    SetPolyFillMode(dc, WINDING);
    SetGraphicsMode(dc, GM_ADVANCED);
    CALL(GetStretchBltMode(dc));
    CALL(GetPolyFillMode(dc));
    CALL(GetGraphicsMode(dc));
    SetStretchBltMode(dc, BLACKONWHITE);
    SetPolyFillMode(dc, ALTERNATE);
    SetGraphicsMode(dc, GM_COMPATIBLE);
    CALL(GetDCBrushColor(dc));
    CALL(GetDCPenColor(dc));
    CALL(SetDCPenColor(dc, RGB(1, 2, 3)));
    CALL(GetDCPenColor(dc));
    CALL(SetDCPenColor(dc, 0));
    CALL(GetStretchBltMode(NULL));
    CALL(GetPolyFillMode(NULL));
    CALL(GetGraphicsMode(NULL));
    CALL((int)GetLayout(NULL));
    CALL((int)GetDCBrushColor(NULL));
    CALL((int)GetDCPenColor(NULL));
    CALL((int)SetDCPenColor(NULL, 0));
}

static void queries(void) {
    CALL(SetPixelV(dc, 3, 3, RGB(9, 8, 7)));
    printf("the pixel %06lx\n", GetPixel(dc, 3, 3));
    CALL(SetPixelV(NULL, 3, 3, 0));
    CALL(GetNearestColor(dc, RGB(9, 8, 7)));
    HDC mono = CreateCompatibleDC(NULL);
    HBITMAP b1 = CreateBitmap(8, 8, 1, 1, NULL);
    SelectObject(mono, b1);
    printf("monochrome: %06lx for a dark colour, %06lx for white\n", GetNearestColor(mono, RGB(1, 2, 3)),
           GetNearestColor(mono, RGB(255, 255, 255)));
    DeleteDC(mono);
    DeleteObject(b1);
    CALL(CancelDC(dc));
    RASTERIZER_STATUS st = {0};
    CALL(GetRasterizerCaps(&st, sizeof st));
    printf("rasterizer size %d, TrueType %d\n", st.nSize, (st.wFlags & 3) == 3);
    HDC ic = CreateICW(L"DISPLAY", NULL, NULL, NULL);
    printf("CreateICW %d, width in pixels as the screen's %d\n", ic != NULL,
           GetDeviceCaps(ic, HORZRES) == GetSystemMetrics(SM_CXSCREEN));
    DeleteDC(ic);
    ic = CreateICA("DISPLAY", NULL, NULL, NULL);
    printf("CreateICA %d\n", ic != NULL);
    DeleteDC(ic);
    printf("CreateICA of nothing %d\n", CreateICA("no such driver", "nor device", NULL, NULL) != NULL);
}

static void bounds(void) {
    RECT r = {9, 9, 9, 9}, add = {3, 4, 8, 9}, more = {1, 6, 2, 7};
    CALL(GetBoundsRect(dc, &r, 0));
    CALL(SetBoundsRect(dc, NULL, 0));
    CALL(SetBoundsRect(dc, &add, DCB_ACCUMULATE | DCB_ENABLE));
    CALL(SetBoundsRect(dc, &more, DCB_ACCUMULATE));
    CALL(GetBoundsRect(dc, &r, 0));
    printf("bounds %ld,%ld,%ld,%ld\n", r.left, r.top, r.right, r.bottom);
    CALL(GetBoundsRect(dc, &r, DCB_RESET));
    CALL(GetBoundsRect(dc, &r, 0));
    PatBlt(dc, 5, 6, 7, 8, BLACKNESS);
    CALL(GetBoundsRect(dc, &r, 0));
    printf("bounds of a PatBlt %ld,%ld,%ld,%ld\n", r.left, r.top, r.right, r.bottom);
    CALL(SetBoundsRect(dc, NULL, DCB_DISABLE | DCB_RESET));
    PatBlt(dc, 5, 6, 7, 8, BLACKNESS);
    CALL(GetBoundsRect(dc, &r, 0));
}

static void palettes(void) {
    struct {
        WORD version, n;
        PALETTEENTRY e[4];
    } lp = {0x300, 4, {{255, 0, 0, 0}, {0, 255, 0, PC_RESERVED}, {0, 0, 255, 0}, {10, 10, 10, 0}}};
    HPALETTE p = CreatePalette((LOGPALETTE *)&lp);
    PALETTEENTRY e[8] = {{1, 1, 1, 0}, {2, 2, 2, 0}, {3, 3, 3, 0}};
    CALL(GetNearestPaletteIndex(p, RGB(20, 200, 20)));
    CALL(GetNearestPaletteIndex(p, RGB(1, 1, 1)));
    CALL(SetPaletteEntries(p, 2, 3, e));
    CALL(SetPaletteEntries(p, 9, 3, e));
    GetPaletteEntries(p, 0, 4, e);
    for (int i = 0; i < 4; i++)
        printf(" %d,%d,%d,%d", e[i].peRed, e[i].peGreen, e[i].peBlue, e[i].peFlags);
    printf("\n");
    PALETTEENTRY two[2] = {{50, 50, 50, PC_RESERVED}, {60, 60, 60, PC_RESERVED}};
    CALL(AnimatePalette(p, 0, 2, two));
    GetPaletteEntries(p, 0, 2, e);
    printf("only the reserved entry changed: %d,%d\n", e[0].peRed, e[1].peRed);
    CALL(ResizePalette(p, 6));
    CALL(GetPaletteEntries(p, 0, 0, NULL));
    GetPaletteEntries(p, 4, 2, e);
    printf("the new ones are black: %d\n", !e[0].peRed && !e[0].peGreen && !e[1].peBlue && !e[1].peFlags);
    DeleteObject(p);
}

static void bitmaps(void) {
    BYTE px[8] = {0x80, 0, 0x40, 0, 0x20, 0, 0x10, 0}, got[8] = {0};
    BITMAP bm = {0, 5, 4, 2, 1, 1, px};
    HBITMAP b = CreateBitmapIndirect(&bm);
    CALL(GetBitmapBits(b, 8, got));
    printf("its bits %d\n", !memcmp(px, got, 8));
    BYTE other[8] = {0xF8, 0, 0xF8, 0, 0xF8, 0, 0xF8, 0};
    CALL(SetBitmapBits(b, 4, other));
    GetBitmapBits(b, 8, got);
    printf("two rows changed: %02x %02x %02x %02x\n", got[0], got[2], got[4], got[6]);
    CALL(SetBitmapBits(b, 100, other));
    CALL(SetBitmapBits((HBITMAP)NONE, 4, other));
    SIZE s = {9, 9};
    CALL(GetBitmapDimensionEx(b, &s));
    printf("dimension %ld,%ld\n", s.cx, s.cy);
    CALL(SetBitmapDimensionEx(b, 30, 40, &s));
    CALL(GetBitmapDimensionEx(b, &s));
    printf("dimension %ld,%ld\n", s.cx, s.cy);
    DeleteObject(b);
    b = CreateDiscardableBitmap(dc, 6, 7);
    BITMAP is;
    GetObjectW(b, sizeof is, &is);
    printf("CreateDiscardableBitmap %ld by %ld, %d bits\n", is.bmWidth, is.bmHeight, is.bmBitsPixel);
    DeleteObject(b);
}

static void brushes(void) {
    struct {
        BITMAPINFOHEADER h;
        RGBQUAD c[2];
        DWORD row[8];
    } d = {{sizeof d.h, 8, 8, 1, 1, BI_RGB, 0, 0, 0, 0, 0}, {{0, 0, 0, 0}, {255, 255, 255, 0}}, {0}};
    // From the bottom: the last row of the pattern is black, the others
    // have their first pixel black.
    for (int i = 1; i < 8; i++)
        d.row[i] = 0x7F;
    HBRUSH b = CreateDIBPatternBrushPt(&d, DIB_RGB_COLORS);
    HGDIOBJ was = SelectObject(dc, b);
    clear();
    PatBlt(dc, 0, 0, 16, 10, PATCOPY);
    show("CreateDIBPatternBrushPt");
    LOGBRUSH lb;
    memset(&lb, 0, sizeof lb);
    GetObjectW(b, sizeof lb, &lb);
    printf("style %u\n", lb.lbStyle);
    SelectObject(dc, was);
    DeleteObject(b);
    HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, sizeof d);
    memcpy(GlobalLock(mem), &d, sizeof d);
    GlobalUnlock(mem);
    b = CreateDIBPatternBrush(mem, DIB_RGB_COLORS);
    SelectObject(dc, b);
    clear();
    PatBlt(dc, 0, 0, 16, 10, PATCOPY);
    printf("CreateDIBPatternBrush draws %d\n", dark());
    SelectObject(dc, was);
    DeleteObject(b);
    LOGBRUSH ind = {BS_DIBPATTERNPT, DIB_RGB_COLORS, (ULONG_PTR)&d};
    b = CreateBrushIndirect(&ind);
    SelectObject(dc, b);
    clear();
    PatBlt(dc, 0, 0, 16, 10, PATCOPY);
    printf("CreateBrushIndirect draws %d\n", dark());
    SelectObject(dc, was);
    DeleteObject(b);
    GlobalFree(mem);
}

static void parallelogram(void) {
    DWORD *px;
    HBITMAP b;
    HDC src = new_dc(&px, &b);
    PatBlt(src, 0, 0, 6, 2, BLACKNESS);
    PatBlt(src, 0, 0, 2, 6, BLACKNESS);
    POINT same[] = {{2, 2}, {8, 2}, {2, 8}}, wide[] = {{0, 0}, {12, 0}, {0, 6}};
    clear();
    CALL(PlgBlt(dc, same, src, 0, 0, 6, 6, NULL, 0, 0));
    show("PlgBlt, a copy");
    clear();
    CALL(PlgBlt(dc, wide, src, 0, 0, 6, 6, NULL, 0, 0));
    show("PlgBlt, twice as wide");
    CALL(PlgBlt(NULL, same, src, 0, 0, 6, 6, NULL, 0, 0));
    DeleteDC(src);
    DeleteObject(b);
}

static void points(const char *name) {
    POINT p[4] = {{0, 0}, {10, 20}, {-7, 3}, {1001, -999}};
    BOOL ok = LPtoDP(dc, p, 4);
    printf("%s: LPtoDP %d", name, ok);
    for (int i = 0; i < 4; i++)
        printf(" %ld,%ld", p[i].x, p[i].y);
    printf("\n");
}

static void xform(const char *name, BOOL ok, const XFORM *x) {
    const float v[] = {x->eM11, x->eM12, x->eM21, x->eM22, x->eDx, x->eDy};
    printf("%s: %d, in thousandths", name, ok);
    for (int i = 0; i < 6; i++)
        printf(" %d", (int)(v[i] * 1000 + (v[i] < 0 ? -0.5f : 0.5f)));
    printf("\n");
}

static void world(const char *name) {
    XFORM x = {9, 9, 9, 9, 9, 9};
    BOOL ok = GetWorldTransform(dc, &x);
    xform(name, ok, &x);
}

/// GetTransform is in no header and on no page of Learn: the numbers are known
/// from Wine alone. What they convert is checked by how the answers relate to
/// each other and to documented functions.
typedef BOOL(WINAPI *get_transform)(HDC, DWORD, XFORM *);
static get_transform between;

static BOOL same(const XFORM *a, const XFORM *b) {
    const float *p = &a->eM11, *q = &b->eM11;
    for (int i = 0; i < 6; i++)
        if (p[i] - q[i] > 1e-4f || q[i] - p[i] > 1e-4f) return FALSE;
    return TRUE;
}

static void relation(const char *name, BOOL holds) {
    printf("%s: %s\n", name, holds ? "yes" : "no");
}

static void conversions(void) {
    enum { DEVICE_WORLD = 0x402, PAGE_DEVICE = 0x304, WORLD_DEVICE = 0x204, WORLD_PAGE = 0x203 };
    const XFORM one = {1, 0, 0, 1, 0, 0}, shear = {4, 1, 0, 0.5f, -6, 12};
    XFORM back = {0}, out = {0}, page = {0}, first = {0}, x, was;
    between = (get_transform)GetProcAddress(GetModuleHandleA("gdi32"), "GetTransform");
    int saved = SaveDC(dc);
    SetGraphicsMode(dc, GM_ADVANCED);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 8, 50, NULL);
    SetViewportExtEx(dc, -16, 25, NULL);
    SetWindowOrgEx(dc, 40, -30, NULL);
    SetWorldTransform(dc, &shear);

    relation("every one answers", between(dc, DEVICE_WORLD, &back) && between(dc, PAGE_DEVICE, &page) &&
                                      between(dc, WORLD_DEVICE, &out) && between(dc, WORLD_PAGE, &first));
    relation("out and back is the identity", CombineTransform(&x, &out, &back) && same(&x, &one));
    relation("back and out is, too", CombineTransform(&x, &back, &out) && same(&x, &one));
    relation("through the page is all the way", CombineTransform(&x, &first, &page) && same(&x, &out));
    relation("the first part is the world transform", GetWorldTransform(dc, &x) && same(&x, &first) && same(&x, &shear));
    relation("they are not all one", !same(&out, &back) && !same(&out, &page) && !same(&out, &first));

    POINT p = {24, -8};
    float px = p.x * out.eM11 + p.y * out.eM21 + out.eDx, py = p.x * out.eM12 + p.y * out.eM22 + out.eDy;
    relation("LPtoDP goes all the way", LPtoDP(dc, &p, 1) && p.x == (LONG)px && p.y == (LONG)py);
    relation("DPtoLP goes back", DPtoLP(dc, &p, 1) && p.x == 24 && p.y == -8);

    was = first;
    SetViewportOrgEx(dc, 100, 3, NULL);
    relation("the world transform has no part in the page's", between(dc, WORLD_PAGE, &x) && same(&x, &was));
    was = page;
    relation("a moved viewport has", between(dc, PAGE_DEVICE, &x) && x.eDx - was.eDx == 100 && x.eDy - was.eDy == 3);
    ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
    relation("without a world transform the page is all", between(dc, WORLD_DEVICE, &x) &&
                                                             between(dc, PAGE_DEVICE, &page) && same(&x, &page) &&
                                                             between(dc, WORLD_PAGE, &x) && same(&x, &one));
    RestoreDC(dc, saved);
}

static void mapping(void) {
    const XFORM turn = {0, 1, -1, 0, 5, 7}, twice = {2, 0, 0, 2, 1, -1}, flat = {1, 1, 1, 1, 0, 0};
    XFORM x = {9, 9, 9, 9, 9, 9};
    points("MM_TEXT");
    SetWindowOrgEx(dc, 3, 4, NULL);
    SetViewportOrgEx(dc, 10, 20, NULL);
    points("with origins");
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 10, 4, NULL);
    SetViewportExtEx(dc, 5, -8, NULL);
    points("MM_ANISOTROPIC");
    CALL(LPtoDP(dc, NULL, 0));

    world("a new DC's world transform");
    SetGraphicsMode(dc, GM_ADVANCED);
    CALL(ModifyWorldTransform(dc, &turn, MWT_LEFTMULTIPLY));
    world("turned");
    CALL(ModifyWorldTransform(dc, &twice, MWT_LEFTMULTIPLY));
    world("twice before it");
    CALL(ModifyWorldTransform(dc, &twice, MWT_RIGHTMULTIPLY));
    world("twice after it");
    points("all of it");
    CALL(ModifyWorldTransform(NULL, &twice, MWT_LEFTMULTIPLY));
    world("as it was");
    CALL(ModifyWorldTransform(dc, NULL, MWT_IDENTITY));
    world("the identity");

    SetGraphicsMode(dc, GM_COMPATIBLE);
    SetMapMode(dc, MM_TEXT);
    SetWindowOrgEx(dc, 0, 0, NULL);
    SetViewportOrgEx(dc, 0, 0, NULL);
    xform("CombineTransform", CombineTransform(&x, &turn, &twice), &x);
    xform("the other way round", CombineTransform(&x, &twice, &turn), &x);
    x = turn;
    xform("into its own operand", CombineTransform(&x, &x, &twice), &x);
    xform("singular", CombineTransform(&x, &flat, &twice), &x);
    conversions();
}

int main(void) {
    start();
    mapping();
    getters();
    queries();
    bounds();
    palettes();
    bitmaps();
    brushes();
    parallelogram();
    return fails;
}
