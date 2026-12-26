// Drawings for the m11_b_p11_* programs (P11, D1312). Each draws on any DC; the
// ones before WMF_SCENES use the calls a Windows metafile has.
#include "m11_b_p11.h"

static void shapes(HDC dc) {
    HPEN pen = CreatePen(PS_SOLID, 1, RGB(255, 0, 0)), was = SelectObject(dc, pen);
    HBRUSH brush = CreateSolidBrush(RGB(0, 128, 0)), old = SelectObject(dc, brush);
    Rectangle(dc, 2, 3, 20, 13);
    Ellipse(dc, 22, 3, 40, 17);
    RoundRect(dc, 42, 3, 70, 20, 8, 6);
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    SelectObject(dc, GetStockObject(BLACK_PEN));
    MoveToEx(dc, 1, 25, NULL);
    LineTo(dc, 30, 33);
    LineTo(dc, 60, 22);
    SelectObject(dc, was);
    SelectObject(dc, old);
    DeleteObject(pen);
    DeleteObject(brush);
    SetPixel(dc, 5, 50, RGB(1, 2, 3));
}

static void arcs(HDC dc) {
    HBRUSH brush = CreateHatchBrush(HS_CROSS, RGB(0, 0, 200)), old = SelectObject(dc, brush);
    SetBkColor(dc, RGB(255, 255, 0));
    Arc(dc, 2, 2, 30, 24, 30, 5, 3, 2);
    Chord(dc, 32, 2, 60, 24, 60, 5, 33, 2);
    Pie(dc, 2, 28, 36, 56, 36, 30, 3, 50);
    SelectObject(dc, old);
    DeleteObject(brush);
}

static void polygons(HDC dc) {
    POINT star[] = {{10, 2}, {16, 20}, {1, 9}, {19, 9}, {4, 20}};
    POINT many[] = {{30, 2}, {45, 2}, {45, 20}, {35, 5}, {50, 25}, {60, 5}, {70, 25}};
    INT counts[] = {4, 3};
    HBRUSH old = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    Polygon(dc, star, 5);
    SetPolyFillMode(dc, WINDING);
    OffsetWindowOrgEx(dc, 0, -25, NULL);
    Polygon(dc, star, 5);
    PolyPolygon(dc, many, counts, 2);
    Polyline(dc, star, 5);
    SetWindowOrgEx(dc, 0, 0, NULL);
    SetPolyFillMode(dc, ALTERNATE);
    SelectObject(dc, old);
}

static void rops(HDC dc) {
    HBRUSH old = SelectObject(dc, GetStockObject(LTGRAY_BRUSH));
    PatBlt(dc, 2, 2, 40, 30, PATCOPY);
    PatBlt(dc, 10, 10, 60, 40, DSTINVERT);
    PatBlt(dc, 20, 5, 10, 50, BLACKNESS);
    PatBlt(dc, 24, 9, 3, 30, WHITENESS);
    SetROP2(dc, R2_XORPEN);
    Rectangle(dc, 4, 4, 60, 40);
    SetROP2(dc, R2_COPYPEN);
    SelectObject(dc, old);
}

static void clips(HDC dc) {
    HBRUSH old = SelectObject(dc, GetStockObject(BLACK_BRUSH));
    SaveDC(dc);
    IntersectClipRect(dc, 5, 5, 60, 40);
    ExcludeClipRect(dc, 20, 10, 30, 20);
    PatBlt(dc, 0, 0, W, H, PATCOPY);
    OffsetClipRgn(dc, 10, 15);
    SelectObject(dc, GetStockObject(GRAY_BRUSH));
    PatBlt(dc, 0, 0, W, H, PATINVERT);
    RestoreDC(dc, -1);
    PatBlt(dc, 70, 50, 5, 5, PATCOPY);
    SelectObject(dc, old);
}

static void regions(HDC dc) {
    HRGN a = CreateRectRgn(5, 5, 40, 30), b = CreateRectRgn(20, 15, 60, 50);
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
    CombineRgn(a, a, b, RGN_XOR);
    FillRgn(dc, a, red);
    FrameRgn(dc, a, GetStockObject(BLACK_BRUSH), 2, 1);
    InvertRgn(dc, b);
    OffsetRgn(b, 12, -10);
    HGDIOBJ old = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    PaintRgn(dc, b);
    SelectObject(dc, old);
    DeleteObject(a);
    DeleteObject(b);
    DeleteObject(red);
}

static const DWORD pixels[16] = {0xFF0000, 0x00FF00, 0x0000FF, 0x000000, 0xFFFF00, 0x00FFFF, 0xFF00FF, 0x808080,
                                 0x102030, 0x405060, 0x708090, 0xA0B0C0, 0xFFFFFF, 0x800000, 0x008000, 0x000080};

static void dibs(HDC dc) {
    BITMAPINFO bi = {{sizeof bi.bmiHeader, 4, 4, 1, 32, BI_RGB}};
    SetStretchBltMode(dc, COLORONCOLOR);
    StretchDIBits(dc, 4, 4, 32, 24, 0, 0, 4, 4, pixels, &bi, DIB_RGB_COLORS, SRCCOPY);
    StretchDIBits(dc, 40, 4, 16, 16, 1, 1, 2, 2, pixels, &bi, DIB_RGB_COLORS, SRCINVERT);
    SetDIBitsToDevice(dc, 60, 40, 4, 4, 0, 0, 0, 4, pixels, &bi, DIB_RGB_COLORS);
}

static void bitmaps(HDC dc) {
    HDC mem = CreateCompatibleDC(NULL);
    BITMAPINFO bi = {{sizeof bi.bmiHeader, 4, 4, 1, 32, BI_RGB}};
    void *p;
    HBITMAP color = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &p, NULL, 0);
    WORD rows[8] = {0x8001, 0x4002, 0x2004, 0x1008, 0x0810, 0x0420, 0x0240, 0x0180};
    for (int i = 0; i < 8; i++)
        rows[i] = (WORD)(rows[i] >> 8 | rows[i] << 8);
    HBITMAP mono = CreateBitmap(16, 8, 1, 1, rows);
    memcpy(p, pixels, sizeof pixels);
    HGDIOBJ was = SelectObject(mem, color);
    SetStretchBltMode(dc, COLORONCOLOR);
    BitBlt(dc, 3, 3, 4, 4, mem, 0, 0, SRCCOPY);
    StretchBlt(dc, 10, 3, 24, 20, mem, 0, 0, 4, 4, SRCCOPY);
    SelectObject(mem, mono);
    BitBlt(dc, 40, 5, 16, 8, mem, 0, 0, SRCCOPY);
    BitBlt(dc, 40, 20, 16, 8, mem, 0, 0, SRCAND);
    SelectObject(mem, was);
    DeleteDC(mem);
    DeleteObject(color);
    DeleteObject(mono);
}

static void patterns(HDC dc) {
    WORD rows[8] = {0x55, 0xAA, 0x55, 0xAA, 0x0F, 0x0F, 0xF0, 0xF0};
    HBITMAP mono = CreateBitmap(8, 8, 1, 1, rows);
    HBRUSH a = CreatePatternBrush(mono);
    struct {
        BITMAPINFOHEADER h;
        DWORD p[64];
    } dib = {{sizeof dib.h, 8, 8, 1, 32, BI_RGB}, {0}};
    for (int i = 0; i < 64; i++)
        dib.p[i] = pixels[i % 13];
    HBRUSH b = CreateDIBPatternBrushPt(&dib, DIB_RGB_COLORS);
    SetTextColor(dc, RGB(0, 100, 0));
    SetBkColor(dc, RGB(250, 200, 100));
    HGDIOBJ was = SelectObject(dc, a);
    PatBlt(dc, 2, 2, 30, 30, PATCOPY);
    SelectObject(dc, b);
    Rectangle(dc, 36, 2, 70, 40);
    SelectObject(dc, was);
    DeleteObject(a);
    DeleteObject(b);
    DeleteObject(mono);
}

static void text(HDC dc) {
    HFONT font = CreateFontA(-14, 0, 0, 0, FW_NORMAL, 0, 0, 0, ANSI_CHARSET, 0, 0, 0, 0, "Arial");
    HGDIOBJ was = SelectObject(dc, font);
    RECT r = {4, 24, 40, 44};
    INT dx[] = {12, 10, 14};
    SetBkMode(dc, TRANSPARENT);
    TextOutA(dc, 2, 2, "Metatext", 8);
    SetBkMode(dc, OPAQUE);
    SetBkColor(dc, RGB(200, 255, 200));
    SetTextColor(dc, RGB(120, 0, 0));
    ExtTextOutA(dc, 6, 26, ETO_CLIPPED | ETO_OPAQUE, &r, "Boxed text", 10, NULL);
    SetTextAlign(dc, TA_RIGHT | TA_BOTTOM);
    ExtTextOutW(dc, 78, 58, 0, NULL, L"abc", 3, dx);
    // The text's place is the current position, which it moves.
    SetTextAlign(dc, TA_UPDATECP);
    SetBkMode(dc, TRANSPARENT);
    MoveToEx(dc, 4, 44, NULL);
    TextOutA(dc, 70, 2, "on", 2);
    ExtTextOutA(dc, 70, 2, 0, NULL, "ly", 2, dx);
    LineTo(dc, 40, 59);
    SetTextAlign(dc, TA_LEFT | TA_TOP);
    SelectObject(dc, was);
    DeleteObject(font);
}

static void fills(HDC dc) {
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0)), old = SelectObject(dc, red);
    Polyline(dc, (POINT[]){{5, 5}, {40, 5}, {40, 30}, {5, 30}, {5, 5}}, 5);
    FloodFill(dc, 10, 10, 0);
    ExtFloodFill(dc, 60, 50, RGB(255, 255, 255), FLOODFILLSURFACE);
    SelectObject(dc, old);
    DeleteObject(red);
}

static void palettes(HDC dc) {
    struct {
        WORD version, count;
        PALETTEENTRY e[3];
    } lp = {0x300, 3, {{255, 0, 0, 0}, {0, 255, 0, 0}, {10, 20, 30, 0}}};
    PALETTEENTRY more = {0, 0, 255, 0};
    HPALETTE pal = CreatePalette((LOGPALETTE *)&lp), was = SelectPalette(dc, pal, FALSE);
    RealizePalette(dc);
    SetPaletteEntries(pal, 1, 1, &more);
    HBRUSH b = CreateSolidBrush(PALETTEINDEX(1)), old = SelectObject(dc, b);
    PatBlt(dc, 5, 5, 20, 20, PATCOPY);
    SelectObject(dc, old);
    SelectPalette(dc, was, FALSE);
    DeleteObject(b);
    DeleteObject(pal);
}

static void curves(HDC dc) {
    POINT p[] = {{2, 30}, {10, 0}, {20, 60}, {30, 30}, {40, 2}, {50, 50}, {60, 30}};
    BYTE t[] = {PT_MOVETO, PT_BEZIERTO, PT_BEZIERTO, PT_BEZIERTO, PT_LINETO, PT_LINETO, PT_LINETO | PT_CLOSEFIGURE};
    PolyBezier(dc, p, 7);
    MoveToEx(dc, 5, 5, NULL);
    PolyBezierTo(dc, p + 1, 6);
    PolylineTo(dc, p, 2);
    PolyDraw(dc, p, t, 7);
    SetArcDirection(dc, AD_CLOCKWISE);
    ArcTo(dc, 40, 30, 70, 55, 70, 40, 40, 40);
    Arc(dc, 2, 36, 30, 58, 30, 40, 2, 50);
    SetArcDirection(dc, AD_COUNTERCLOCKWISE);
    MoveToEx(dc, 60, 12, NULL);
    AngleArc(dc, 60, 12, 10, 30.0f, 200.0f);
    LineTo(dc, 78, 2);
}

static void paths(HDC dc) {
    HBRUSH old = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    LOGBRUSH lb = {BS_SOLID, RGB(0, 0, 255), 0};
    HPEN pen = ExtCreatePen(PS_GEOMETRIC | PS_ENDCAP_FLAT | PS_JOIN_MITER, 3, &lb, 0, NULL), was = SelectObject(dc, pen);
    BeginPath(dc);
    MoveToEx(dc, 5, 5, NULL);
    LineTo(dc, 30, 5);
    LineTo(dc, 18, 25);
    CloseFigure(dc);
    EndPath(dc);
    SetMiterLimit(dc, 4.0f, NULL);
    StrokeAndFillPath(dc);
    BeginPath(dc);
    Ellipse(dc, 40, 5, 75, 35);
    EndPath(dc);
    SaveDC(dc);
    SelectClipPath(dc, RGN_COPY);
    PatBlt(dc, 40, 10, 40, 10, PATCOPY);
    RestoreDC(dc, -1);
    BeginPath(dc);
    MoveToEx(dc, 5, 45, NULL);
    LineTo(dc, 70, 50);
    EndPath(dc);
    WidenPath(dc);
    FillPath(dc);
    SelectObject(dc, old);
    SelectObject(dc, was);
    DeleteObject(pen);
}

static void world(HDC dc) {
    XFORM turn = {0.8f, 0.6f, -0.6f, 0.8f, 30, 4}, twice = {2, 0, 0, 2, 0, 0};
    int mode = SetGraphicsMode(dc, GM_ADVANCED);
    HBRUSH old = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    SetWorldTransform(dc, &turn);
    Rectangle(dc, 0, 0, 20, 12);
    Ellipse(dc, 22, 0, 40, 12);
    ModifyWorldTransform(dc, &twice, MWT_LEFTMULTIPLY);
    MoveToEx(dc, 0, 10, NULL);
    LineTo(dc, 12, 18);
    ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
    SetGraphicsMode(dc, mode);
    SelectObject(dc, old);
}

static void mappings(HDC dc) {
    HBRUSH old = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    SaveDC(dc);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1000, 1000, NULL);
    SetViewportExtEx(dc, 40, -30, NULL);
    SetViewportOrgEx(dc, 4, 40, NULL);
    Rectangle(dc, 100, 100, 700, 900);
    ScaleViewportExtEx(dc, 1, 2, 1, 2, NULL);
    Ellipse(dc, 1500, 100, 3000, 900);
    SetMapMode(dc, MM_LOMETRIC);
    Rectangle(dc, 10, -10, 100, -80);
    RestoreDC(dc, -1);
    PatBlt(dc, 60, 40, 10, 10, PATCOPY);
    SelectObject(dc, old);
}

static void blends(HDC dc) {
    HDC mem = CreateCompatibleDC(NULL);
    BITMAPINFO bi = {{sizeof bi.bmiHeader, 4, 4, 1, 32, BI_RGB}};
    DWORD *p;
    HBITMAP color = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, (void **)&p, NULL, 0);
    WORD rows[4] = {0x50, 0xA0, 0x50, 0xA0};
    HBITMAP mask = CreateBitmap(4, 4, 1, 1, rows);
    HGDIOBJ was = SelectObject(mem, color), old = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    POINT corners[] = {{40, 30}, {60, 34}, {44, 50}};
    for (int i = 0; i < 16; i++)
        p[i] = 0x80000000 | (pixels[i] & 0x7F7F7F);
    SetStretchBltMode(dc, COLORONCOLOR);
    PatBlt(dc, 0, 0, 30, 60, PATCOPY);
    GdiAlphaBlend(dc, 4, 4, 32, 20, mem, 0, 0, 4, 4, (BLENDFUNCTION){AC_SRC_OVER, 0, 200, AC_SRC_ALPHA});
    memcpy(p, pixels, sizeof pixels);
    GdiTransparentBlt(dc, 42, 4, 20, 20, mem, 0, 0, 4, 4, RGB(255, 0, 0));
    MaskBlt(dc, 5, 30, 4, 4, mem, 0, 0, mask, 0, 0, MAKEROP4(SRCCOPY, DSTINVERT));
    PlgBlt(dc, corners, mem, 0, 0, 4, 4, NULL, 0, 0);
    TRIVERTEX v[] = {{4, 40, 0xFF00, 0, 0, 0}, {34, 56, 0, 0, 0xFF00, 0}};
    GRADIENT_RECT g = {0, 1};
    GdiGradientFill(dc, v, 2, &g, 1, GRADIENT_FILL_RECT_H);
    SelectObject(dc, old);
    SelectObject(mem, was);
    DeleteDC(mem);
    DeleteObject(color);
    DeleteObject(mask);
}

static void clip_regions(HDC dc) {
    HRGN a = CreateRectRgn(5, 5, 40, 30), b = CreateRectRgn(20, 15, 60, 50);
    HBRUSH old = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    SaveDC(dc);
    SelectClipRgn(dc, a);
    ExtSelectClipRgn(dc, b, RGN_XOR);
    PatBlt(dc, 0, 0, W, H, PATCOPY);
    SelectClipRgn(dc, NULL);
    PatBlt(dc, 60, 0, 10, 10, BLACKNESS);
    IntersectClipRect(dc, 0, 0, 70, 58);
    SetMetaRgn(dc);
    ExtSelectClipRgn(dc, a, RGN_COPY);
    PatBlt(dc, 0, 0, W, H, DSTINVERT);
    RestoreDC(dc, -1);
    PatBlt(dc, 74, 0, 4, H, PATCOPY);
    SelectObject(dc, old);
    DeleteObject(a);
    DeleteObject(b);
}

static void dc_colors(HDC dc) {
    HGDIOBJ b = SelectObject(dc, GetStockObject(DC_BRUSH)), p = SelectObject(dc, GetStockObject(DC_PEN));
    SetDCBrushColor(dc, RGB(255, 128, 0));
    SetDCPenColor(dc, RGB(0, 0, 255));
    Rectangle(dc, 4, 4, 30, 30);
    SetDCBrushColor(dc, RGB(0, 128, 255));
    Rectangle(dc, 34, 4, 60, 30);
    SelectObject(dc, b);
    SelectObject(dc, p);
}

typedef struct {
    const char *name;
    void (*draw)(HDC);
} Scene;

#define WMF_SCENES 12
static const Scene scenes[] = {
    {"shapes", shapes},   {"arcs", arcs},         {"polygons", polygons},     {"raster operations", rops},
    {"clipping", clips},  {"regions", regions},   {"DIBs", dibs},             {"bitmaps", bitmaps},
    {"patterns", patterns}, {"text", text},       {"flood fills", fills},     {"palettes", palettes},
    {"curves", curves},   {"paths", paths},       {"world transforms", world}, {"mapping modes", mappings},
    {"blends", blends},   {"clip regions", clip_regions}, {"DC colours", dc_colors},
};
#define SCENES (sizeof scenes / sizeof *scenes)
