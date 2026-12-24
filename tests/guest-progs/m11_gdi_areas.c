// level: kernel32-only
// link: gdi32 user32 comctl32
//
// M11 (D1121): the GDI functions Delphi's VCL imports (Inno Setup): arcs,
// chords and pies, region painting, flood fills, masked blits, a DC's
// getters, palette entries, bitmap bits; and the image list and flat
// scroll bar functions of comctl32. m11_wow64_gdi builds it for x86.
//
// Self-checking against Learn's rules on an off-screen 32-bit DIB.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <commctrl.h>

#ifndef _WIN64
#include "nocrt32.h"
#endif

#define W 32
#define H 32
#define WHITE 0xFFFFFF
#define RED RGB(255, 0, 0)
#define BLUE RGB(0, 0, 255)

static HANDLE out;
static int fails;
static HDC dc;
static DWORD *bits;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static BOOL is(int x, int y, COLORREF c) {
    return GetPixel(dc, x, y) == c;
}

static int count(COLORREF c) {
    int n = 0;
    DWORD v = (DWORD)GetRValue(c) << 16 | (DWORD)GetGValue(c) << 8 | GetBValue(c);
    GdiFlush();
    for (int i = 0; i < W * H; i++)
        n += (bits[i] & 0xFFFFFF) == v;
    return n;
}

static void clear(void) {
    PatBlt(dc, 0, 0, W, H, WHITENESS);
}

static void arcs(HBRUSH red) {
    HGDIOBJ pen = SelectObject(dc, GetStockObject(BLACK_PEN));
    HGDIOBJ brush = SelectObject(dc, red);
    // The quarter from 3 o'clock counterclockwise to 12.
    clear();
    BOOL ok = Arc(dc, 4, 4, 25, 25, 24, 14, 14, 4);
    check("Arc draws its quarter and fills nothing",
          ok && is(24, 13, 0) && is(15, 4, 0) && is(4, 14, WHITE) && is(14, 24, WHITE) && !count(RED) && count(0) > 10);
    int quarter = count(0);
    clear();
    ok = Arc(dc, 4, 4, 25, 25, 14, 4, 24, 14);
    check("Arc the other way draws the other three quarters",
          ok && is(4, 14, 0) && is(14, 24, 0) && count(0) > 2 * quarter);
    clear();
    Ellipse(dc, 4, 4, 25, 25);
    int whole = count(0);
    clear();
    ok = Arc(dc, 4, 4, 25, 25, 24, 14, 24, 14);
    check("Arc between one ray is the ellipse", ok && count(0) == whole && !count(RED));
    clear();
    ok = Pie(dc, 4, 4, 25, 25, 24, 14, 14, 4);
    check("Pie fills its sector to the centre",
          ok && is(18, 10, RED) && is(14, 14, 0) && is(10, 18, WHITE) && is(14, 8, 0) && is(20, 14, 0));
    clear();
    ok = Chord(dc, 4, 4, 25, 25, 24, 14, 14, 4);
    check("Chord fills between the arc and its line",
          ok && is(20, 8, RED) && is(15, 13, WHITE) && is(10, 18, WHITE) && is(19, 9, 0));
    SelectObject(dc, pen);
    SelectObject(dc, brush);
}

static void regions(HBRUSH red, HBRUSH blue) {
    HGDIOBJ brush = SelectObject(dc, blue);
    HRGN r = CreateRectRgn(2, 2, 12, 12), hole = CreateRectRgn(5, 5, 9, 9);
    RECT b;
    check("GetRgnBox of a rectangle", GetRgnBox(r, &b) == SIMPLEREGION && b.left == 2 && b.bottom == 12);
    CombineRgn(r, r, hole, RGN_DIFF);
    check("GetRgnBox of a ring", GetRgnBox(r, &b) == COMPLEXREGION && b.right == 12);
    clear();
    check("FillRgn", FillRgn(dc, r, red) && count(RED) == 100 - 16 && is(6, 6, WHITE));
    clear();
    check("FrameRgn draws the inside border of each edge",
          FrameRgn(dc, r, red, 1, 1) && is(2, 2, RED) && is(3, 3, WHITE) && is(4, 6, RED) && is(6, 6, WHITE) &&
              count(RED) == 36 + 20);
    clear();
    check("PaintRgn uses the DC's brush", PaintRgn(dc, r) && count(BLUE) == 84);
    check("InvertRgn", InvertRgn(dc, r) && count(RGB(255, 255, 0)) == 84);
    SetWindowOrgEx(dc, -10, -10, NULL);
    clear();
    PatBlt(dc, -10, -10, W, H, WHITENESS);
    check("a region is in logical units", FillRgn(dc, r, red) && is(2, 2, RED) && count(RED) == 84);
    SetWindowOrgEx(dc, 0, 0, NULL);
    DeleteObject(hole);
    hole = CreateRectRgn(0, 0, 0, 0);
    check("GetRgnBox of an empty region", GetRgnBox(hole, &b) == NULLREGION && !b.left && !b.right);
    check("GetRgnBox without a region", !GetRgnBox((HRGN)GetStockObject(BLACK_BRUSH), &b));
    DeleteObject(r);
    DeleteObject(hole);
    SelectObject(dc, brush);
}

static void floods(HBRUSH red) {
    HGDIOBJ brush = SelectObject(dc, red);
    HGDIOBJ pen = SelectObject(dc, GetStockObject(BLACK_PEN));
    clear();
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    Rectangle(dc, 4, 4, 14, 14);
    SelectObject(dc, red);
    check("FloodFill stops at the border's colour", ExtFloodFill(dc, 8, 8, 0, FLOODFILLBORDER) && count(RED) == 64);
    check("FLOODFILLSURFACE fills the colour", ExtFloodFill(dc, 0, 0, WHITE, FLOODFILLSURFACE) && !count(WHITE) &&
                                                   count(RED) == W * H - 36);
    check("a flood from the border fails", !ExtFloodFill(dc, 4, 4, 0, FLOODFILLBORDER));
    check("a flood from another colour fails", !ExtFloodFill(dc, 4, 4, WHITE, FLOODFILLSURFACE));
    check("a flood outside the bitmap fails", !ExtFloodFill(dc, 100, 4, 0, FLOODFILLBORDER));
    SelectObject(dc, brush);
    SelectObject(dc, pen);
}

static void masks(HBRUSH red) {
    // Two columns of the mask: 1010..., 8 by 2.
    static const WORD rows[2] = {0x00AA, 0x00F0};
    HBITMAP mask = CreateBitmap(8, 2, 1, 1, rows), src = CreateCompatibleBitmap(dc, 8, 8);
    HDC mem = CreateCompatibleDC(dc);
    HGDIOBJ old = SelectObject(mem, src);
    RECT all = {0, 0, 8, 8};
    FillRect(mem, &all, red);
    clear();
    BOOL ok = MaskBlt(dc, 4, 4, 8, 2, mem, 0, 0, mask, 0, 0, MAKEROP4(SRCCOPY, BLACKNESS));
    check("MaskBlt draws the foreground where the mask is 1",
          ok && is(4, 4, RED) && is(5, 4, 0) && is(10, 4, RED) && is(7, 5, RED) && is(8, 5, 0) && count(RED) == 8 &&
              count(0) == 8 && is(4, 6, WHITE));
    clear();
    ok = MaskBlt(dc, 4, 4, 8, 2, mem, 0, 0, mask, 0, 0, MAKEROP4(SRCCOPY, 0x00AA0029));
    check("MaskBlt keeps the destination", ok && count(RED) == 8 && count(WHITE) == W * H - 8);
    clear();
    check("MaskBlt without a mask is BitBlt",
          MaskBlt(dc, 0, 0, 8, 8, mem, 0, 0, NULL, 0, 0, MAKEROP4(SRCCOPY, 0)) && count(RED) == 64);
    check("MaskBlt past the mask fails", !MaskBlt(dc, 0, 0, 8, 3, mem, 0, 0, mask, 0, 0, MAKEROP4(SRCCOPY, 0)));
    WORD got[2] = {0, 0};
    check("GetBitmapBits", GetBitmapBits(mask, 0, NULL) == 4 && GetBitmapBits(mask, 4, got) == 4 &&
                               got[0] == rows[0] && got[1] == rows[1]);
    BYTE one[3] = {0, 9, 9};
    check("GetBitmapBits of less", GetBitmapBits(mask, 1, one) == 1 && one[0] == 0xAA && one[1] == 9);
    SelectObject(mem, old);
    DeleteDC(mem);
    DeleteObject(src);
    DeleteObject(mask);
}

struct line {
    int n;
    POINT p[16];
};

static VOID CALLBACK on_point(int x, int y, LPARAM data) {
    struct line *l = (struct line *)data;
    if (l->n < 16) {
        l->p[l->n].x = x;
        l->p[l->n].y = y;
    }
    l->n++;
}

static void getters(void) {
    POINT p = {7, 7};
    MoveToEx(dc, 3, 4, NULL);
    check("GetCurrentPositionEx", GetCurrentPositionEx(dc, &p) && p.x == 3 && p.y == 4);
    SetWindowOrgEx(dc, 5, 6, NULL);
    check("GetWindowOrgEx", GetWindowOrgEx(dc, &p) && p.x == 5 && p.y == 6);
    SetWindowOrgEx(dc, 0, 0, NULL);
    SetViewportOrgEx(dc, 1, 2, NULL);
    check("GetViewportOrgEx", GetViewportOrgEx(dc, &p) && p.x == 1 && p.y == 2);
    SetViewportOrgEx(dc, 0, 0, NULL);
    SetBrushOrgEx(dc, 2, 1, NULL);
    check("GetBrushOrgEx", GetBrushOrgEx(dc, &p) && p.x == 2 && p.y == 1);
    SetBrushOrgEx(dc, 0, 0, NULL);
    check("GetDCOrgEx of a memory DC", GetDCOrgEx(dc, &p) && !p.x && !p.y);
    check("no DC", !GetCurrentPositionEx(NULL, &p));

    struct line l = {0};
    check("LineDDA leaves out the last point", LineDDA(1, 1, 9, 5, on_point, (LPARAM)&l) && l.n == 8 && l.p[0].x == 1 &&
                                                   l.p[0].y == 1 && l.p[7].x == 8 && l.p[7].y == 4);

    struct {
        WORD version, n;
        PALETTEENTRY e[3];
    } lp = {0x300, 3, {{1, 2, 3, 0}, {4, 5, 6, 0}, {7, 8, 9, 0}}};
    HPALETTE pal = CreatePalette((LOGPALETTE *)&lp);
    PALETTEENTRY e[3] = {{0}};
    check("GetPaletteEntries",
          GetPaletteEntries(pal, 0, 0, NULL) == 3 && GetPaletteEntries(pal, 1, 8, e) == 2 && e[0].peRed == 4 &&
              e[1].peBlue == 9 && !e[2].peRed && !GetPaletteEntries(pal, 3, 1, e));
    check("UnrealizeObject", UnrealizeObject(pal));
    DeleteObject(pal);
    HPALETTE half = CreateHalftonePalette(dc);
    check("CreateHalftonePalette", half && GetPaletteEntries(half, 0, 0, NULL) == 256 &&
                                       GetPaletteEntries(half, 255, 1, e) == 1 && e[0].peRed == 255 && e[0].peGreen == 255);
    DeleteObject(half);

    LOGPEN want = {PS_DOT, {3, 0}, RED}, got = {0};
    HPEN pen = CreatePenIndirect(&want);
    check("CreatePenIndirect", GetObjectW(pen, sizeof(got), &got) == sizeof(got) && got.lopnStyle == PS_DOT &&
                                   got.lopnWidth.x == 3 && got.lopnColor == RED);
    DeleteObject(pen);

    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), 2, 2, 1, 32, BI_RGB}};
    static const DWORD px[4] = {0x0000FF, 0x00FF00, 0xFF0000, 0xFFFFFF};
    HBITMAP bmp = CreateDIBitmap(dc, &bi.bmiHeader, CBM_INIT, px, &bi, DIB_RGB_COLORS);
    HDC mem = CreateCompatibleDC(dc);
    HGDIOBJ old = SelectObject(mem, bmp);
    check("CreateDIBitmap", GetPixel(mem, 0, 0) == RED && GetPixel(mem, 0, 1) == BLUE);
    SelectObject(mem, old);
    DeleteDC(mem);
    DeleteObject(bmp);
}

static void lists(HBRUSH red) {
    HIMAGELIST il = ImageList_Create(8, 8, ILC_COLOR32 | ILC_MASK, 1, 1);
    HBITMAP img = CreateCompatibleBitmap(dc, 8, 8), mask = CreateBitmap(8, 8, 1, 1, NULL);
    HDC mem = CreateCompatibleDC(dc);
    RECT all = {0, 0, 8, 8}, half = {0, 0, 4, 8};
    HGDIOBJ old = SelectObject(mem, img);
    FillRect(mem, &all, red);
    // The left half is transparent.
    SelectObject(mem, mask);
    FillRect(mem, &all, (HBRUSH)GetStockObject(BLACK_BRUSH));
    FillRect(mem, &half, (HBRUSH)GetStockObject(WHITE_BRUSH));
    SelectObject(mem, old);
    DeleteDC(mem);
    check("ImageList_Add", ImageList_Add(il, img, mask) == 0);
    check("ImageList_GetBkColor starts as CLR_NONE", ImageList_GetBkColor(il) == CLR_NONE);
    clear();
    check("ImageList_DrawEx draws a part", ImageList_DrawEx(il, 0, dc, 8, 8, 6, 8, CLR_DEFAULT, CLR_DEFAULT, ILD_NORMAL) &&
                                               is(8, 8, WHITE) && is(12, 8, RED) && is(14, 8, WHITE));
    clear();
    check("ImageList_DrawEx draws on a colour", ImageList_DrawEx(il, 0, dc, 8, 8, 0, 0, BLUE, CLR_DEFAULT, ILD_NORMAL) &&
                                                    is(8, 8, BLUE) && is(12, 8, RED));
    clear();
    check("ImageList_SetBkColor", ImageList_SetBkColor(il, BLUE) == CLR_NONE && ImageList_GetBkColor(il) == BLUE &&
                                      ImageList_Draw(il, 0, dc, 0, 0, ILD_NORMAL) && is(0, 0, BLUE) && is(4, 0, RED));
    check("ImageList_SetImageCount", ImageList_SetImageCount(il, 5) && ImageList_GetImageCount(il) == 5 &&
                                         ImageList_SetImageCount(il, 1) && ImageList_GetImageCount(il) == 1);
    check("no image is dragged", !ImageList_GetDragImage(NULL, NULL) && !ImageList_DragLeave(NULL));
    check("flat scroll bars stay the user's", !InitializeFlatSB(NULL) && !FlatSB_SetScrollProp(NULL, WSB_PROP_CXVSCROLL, 1, FALSE));
    ImageList_Destroy(il);
    DeleteObject(img);
    DeleteObject(mask);
}

static int CALLBACK count_font(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM p) {
    ++*(int *)p;
    return lf->lfFaceName[0] && tm->tmHeight > 0;
}

static void fonts(void) {
    int n = 0;
    check("EnumFonts", EnumFontsW(dc, NULL, count_font, (LPARAM)&n) != 0 && n > 0);
    check("AddFontResource refuses a missing file", AddFontResourceW(L"C:\\no\\such.ttf") == 0);
    PALETTEENTRY e;
    check("no system palette", GetSystemPaletteEntries(dc, 0, 1, &e) == 0);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), W, -H, 1, 32, BI_RGB}};
    dc = CreateCompatibleDC(NULL);
    HBITMAP bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    HGDIOBJ old = SelectObject(dc, bmp);
    HBRUSH red = CreateSolidBrush(RED), blue = CreateSolidBrush(BLUE);
    arcs(red);
    regions(red, blue);
    floods(red);
    masks(red);
    getters();
    lists(red);
    fonts();
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteObject(red);
    DeleteObject(blue);
    DeleteDC(dc);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails != 0);
}
