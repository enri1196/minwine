// level: crt
// link: gdi32 user32
//
// gdi32's DC state, mapping, clipping, pens, shapes, brushes, pixels,
// colour tables, alpha blending, palettes and the display DC (D438), the
// functions Notepad++, SumatraPDF, chocolate-doom (SDL2) and OpenTTD
// import. Memory DCs over 32-bit top-down DIB sections, read back pixel by
// pixel. The argument (the mode):
// - none: what Windows documents and Wine 11.22's DIB engine draws alike:
//   state values and errors, origins and the world transform, regions and
//   clipping, cosmetic lines (the last pixel left out, styles), Rectangle
//   and Polygon with one-pixel pens, ROP2, NULL pens and brushes, pattern
//   brushes and their origin, pixels, SetDIBits, colour tables, the exact
//   cases of GdiAlphaBlend, palettes and pens' validation;
// - `selfcheck`: Windows' rules where Wine may differ or the pixels are
//   not documented: ellipses and rounded rectangles, wide pens, hatches,
//   CreateRoundRectRgn, blending's rounding, stretch modes, MM_LOMETRIC,
//   rotation, SetPixel's failure value, GM_ADVANCED;
// - `display`: the display DC (CreateDCW, gamma ramps, GetICMProfileW) and
//   a window DC's clip meeting BeginPaint's region, which need a display.
#include <stdio.h>
#include <string.h>
#include <windows.h>

#define W 16
#define H 16

static HDC dc;
static DWORD *bits;
static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

// A COLORREF or DWORD result as "%#lx", or 0xFFFFFFFF by its name
// (CLR_INVALID, GDI_ERROR), so stdout carries no 8-digit value.
static const char *invalid_or_hex(DWORD v, const char *invalid) {
    static char b[4][16];
    static unsigned n;
    if (v == 0xFFFFFFFF)
        return invalid;
    char *p = b[n++ & 3];
    snprintf(p, sizeof b[0], "%#lx", (unsigned long)v);
    return p;
}

// A memory DC with a w x h top-down 32-bit DIB section.
static HDC dib_dc(int w, int h, DWORD **out) {
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    HDC d = CreateCompatibleDC(NULL);
    HBITMAP b = CreateDIBSection(d, &bi, DIB_RGB_COLORS, (void **)out, NULL, 0);
    SelectObject(d, b);
    return d;
}

static void clear(DWORD c) {
    for (int i = 0; i < W * H; i++)
        bits[i] = c;
}

static DWORD px(int x, int y) {
    return bits[y * W + x] & 0xFFFFFF;
}

// Rows as letters: . white, # red, o blue, k black, g green, ? other.
static void dump(const char *name) {
    printf("%s\n", name);
    for (int y = 0; y < H; y++) {
        char row[W + 1];
        int any = 0;
        for (int x = 0; x < W; x++) {
            DWORD c = px(x, y);
            row[x] = c == 0xFFFFFF ? '.' : c == 0xFF0000 ? '#' : c == 0x0000FF ? 'o' : c == 0 ? 'k' : c == 0x00FF00 ? 'g' : '?';
            any |= row[x] != '.';
        }
        row[W] = 0;
        if (any)
            printf("  %2d %s\n", y, row);
    }
}

static int count(DWORD c) {
    int n = 0;
    for (int i = 0; i < W * H; i++)
        n += (bits[i] & 0xFFFFFF) == c;
    return n;
}

#define RED RGB(255, 0, 0)
#define BLUE RGB(0, 0, 255)

static void line(int x0, int y0, int x1, int y1) {
    MoveToEx(dc, x0, y0, NULL);
    LineTo(dc, x1, y1);
}

// ------------------------------------------------------------ golden

static void state_values(void) {
    SetLastError(0);
    printf("save: %d %d\n", SaveDC(dc), SaveDC(dc));
    printf("restore 5: %d, -3: %d, 0: %d\n", RestoreDC(dc, 5), RestoreDC(dc, -3), RestoreDC(dc, 0));
    printf("restore 1: %d, then -1: %d, save: %d\n", RestoreDC(dc, 1), RestoreDC(dc, -1), SaveDC(dc));
    RestoreDC(dc, -1);
    printf("rop2 7: %d now %d", SetROP2(dc, R2_XORPEN), GetROP2(dc));
    SetLastError(0);
    printf("; 0: %d error=%lu", SetROP2(dc, 0), GetLastError());
    SetLastError(0);
    printf("; 17: %d error=%lu\n", SetROP2(dc, 17), GetLastError());
    SetROP2(dc, R2_COPYPEN);
    SetLastError(0);
    printf("stretch mode: %d %d", SetStretchBltMode(dc, HALFTONE), SetStretchBltMode(dc, COLORONCOLOR));
    printf("; 5: %d error=%lu\n", SetStretchBltMode(dc, 5), GetLastError());
    SetStretchBltMode(dc, BLACKONWHITE);
    printf("poly fill: %d %d\n", SetPolyFillMode(dc, WINDING), SetPolyFillMode(dc, ALTERNATE));
    SetLastError(0);
    printf("graphics mode: %d %d; 3: %d error=%lu\n", SetGraphicsMode(dc, GM_ADVANCED), SetGraphicsMode(dc, GM_COMPATIBLE),
           SetGraphicsMode(dc, 3), GetLastError());
    printf("map mode: %d %d; 9: %d\n", SetMapMode(dc, MM_ANISOTROPIC), SetMapMode(dc, MM_TEXT), SetMapMode(dc, 9));
    printf("layout: %lu %lu\n", SetLayout(dc, 0), SetLayout(dc, 0));
    printf("dc brush colour: %#lx %#lx\n", SetDCBrushColor(dc, RGB(1, 2, 3)), SetDCBrushColor(dc, RGB(255, 255, 255)));
    HDC bad = (HDC)(ULONG_PTR)0x1234;
    SetLastError(0);
    printf("bad dc: rop2 %d error=%lu", SetROP2(bad, 1), GetLastError());
    SetLastError(0);
    printf("; save %d error=%lu", SaveDC(bad), GetLastError());
    SetLastError(0);
    printf("; dc brush %s error=%lu", invalid_or_hex(SetDCBrushColor(bad, 0), "CLR_INVALID"), GetLastError());
    SetLastError(0);
    printf("; layout %s error=%lu", invalid_or_hex(SetLayout(bad, 0), "GDI_ERROR"), GetLastError());
    SetLastError(0);
    printf("; lineto %d error=%lu", LineTo(bad, 1, 1), GetLastError());
    SetLastError(0);
    printf("; rectangle %d error=%lu", Rectangle(bad, 0, 0, 1, 1), GetLastError());
    SetLastError(0);
    printf("; intersect %d error=%lu\n", IntersectClipRect(bad, 0, 0, 1, 1), GetLastError());
    printf("bad dc, no error code: pixel %s, clip box %d, cliprgn %d, rectvisible %d\n",
           invalid_or_hex(GetPixel(bad, 0, 0), "CLR_INVALID"),
           GetClipBox(bad, &(RECT){0}), GetClipRgn(bad, CreateRectRgn(0, 0, 1, 1)),
           RectVisible(bad, &(RECT){0, 0, 1, 1}));
    // SaveDC keeps the state RestoreDC brings back.
    SetROP2(dc, R2_NOT);
    SetViewportOrgEx(dc, 3, 4, NULL);
    int s = SaveDC(dc);
    SetROP2(dc, R2_BLACK);
    SetViewportOrgEx(dc, 9, 9, NULL);
    POINT p;
    RestoreDC(dc, s);
    SetViewportOrgEx(dc, 0, 0, &p);
    printf("restored: rop2 %d viewport %ld,%ld\n", SetROP2(dc, R2_COPYPEN), p.x, p.y);
}

static void mapping(void) {
    POINT p;
    SetViewportOrgEx(dc, 5, 6, &p);
    printf("viewport origin was %ld,%ld", p.x, p.y);
    SetWindowOrgEx(dc, 2, 1, &p);
    printf("; window origin was %ld,%ld", p.x, p.y);
    OffsetWindowOrgEx(dc, 1, 1, &p);
    printf("; offset from %ld,%ld\n", p.x, p.y);
    POINT pts[2] = {{0, 0}, {10, 10}};
    printf("dptolp: %d -> %ld,%ld %ld,%ld\n", DPtoLP(dc, pts, 2), pts[0].x, pts[0].y, pts[1].x, pts[1].y);
    clear(0xFFFFFF);
    RECT r = {3, 2, 6, 4};
    HBRUSH red = CreateSolidBrush(RED);
    FillRect(dc, &r, red);
    dump("fillrect 3,2-6,4 with viewport 5,6 and window 3,2");
    clear(0xFFFFFF);
    SelectObject(dc, red);
    PatBlt(dc, 0, 0, 2, 2, PATCOPY);
    SelectObject(dc, GetStockObject(WHITE_BRUSH));
    dump("patblt 0,0 2x2");
    // A blit from a DC with origins of its own.
    DWORD *sb;
    HDC src = dib_dc(4, 4, &sb);
    for (int i = 0; i < 16; i++)
        sb[i] = i < 8 ? 0x0000FF : 0xFF0000;
    SetWindowOrgEx(src, -1, 0, NULL);
    clear(0xFFFFFF);
    BitBlt(dc, 3, 2, 3, 4, src, -1, 0, SRCCOPY);
    dump("bitblt 3x4 from a source with window origin -1,0");
    SetViewportOrgEx(dc, 0, 0, NULL);
    SetWindowOrgEx(dc, 0, 0, NULL);
    // The world transform: scale 2, move 1.
    printf("world in compatible mode: %d\n", SetWorldTransform(dc, &(XFORM){2, 0, 0, 2, 1, 1}));
    SetGraphicsMode(dc, GM_ADVANCED);
    printf("world in advanced mode: %d", SetWorldTransform(dc, &(XFORM){2, 0, 0, 2, 1, 1}));
    printf("; singular: %d\n", SetWorldTransform(dc, &(XFORM){0, 0, 0, 0, 0, 0}));
    clear(0xFFFFFF);
    RECT q = {1, 1, 3, 2};
    FillRect(dc, &q, red);
    dump("fillrect 1,1-3,2 scaled by 2 and moved by 1");
    pts[0].x = 5, pts[0].y = 7;
    DPtoLP(dc, pts, 1);
    printf("dptolp 5,7 under the transform: %ld,%ld\n", pts[0].x, pts[0].y);
    printf("identity: %d", SetWorldTransform(dc, &(XFORM){1, 0, 0, 1, 0, 0}));
    printf("; compatible after it: %d\n", SetGraphicsMode(dc, GM_COMPATIBLE));
    // Shapes on a DC that has had a world transform take in their right and
    // bottom edges on Windows (native run 51923981536, D1404), not under Wine:
    // the rest is drawn on a new one.
    DeleteDC(dc);
    dc = dib_dc(W, H, &bits);
    DeleteObject(red);
    DeleteDC(src);
}

static void regions(void) {
    HRGN a = CreateRectRgn(0, 0, 6, 6), b = CreateRectRgnIndirect(&(RECT){4, 4, 10, 10}), d = CreateRectRgn(0, 0, 0, 0);
    printf("combine and %d or %d xor %d diff %d copy %d; mode 0 %d, 6 %d\n", CombineRgn(d, a, b, RGN_AND),
           CombineRgn(d, a, b, RGN_OR), CombineRgn(d, a, b, RGN_XOR), CombineRgn(d, a, b, RGN_DIFF),
           CombineRgn(d, a, b, RGN_COPY), CombineRgn(d, a, b, 0), CombineRgn(d, a, b, 6));
    printf("combine disjoint and: %d\n", CombineRgn(d, a, CreateRectRgn(20, 20, 30, 30), RGN_AND));
    RECT box;
    CombineRgn(d, a, b, RGN_XOR);
    printf("select xor: %d", SelectClipRgn(dc, d));
    printf("; box %d", GetClipBox(dc, &box));
    printf(" %ld,%ld-%ld,%ld", box.left, box.top, box.right, box.bottom);
    clear(0xFFFFFF);
    HBRUSH blue = CreateSolidBrush(BLUE);
    FillRect(dc, &(RECT){0, 0, W, H}, blue);
    printf("; filled %d (5,5 %#lx, 3,3 %#lx, 7,7 %#lx)\n", count(0x0000FF), px(5, 5), px(3, 3), px(7, 7));
    HRGN got = CreateRectRgn(0, 0, 0, 0);
    printf("getcliprgn: %d", GetClipRgn(dc, got));
    printf("; select null: %d; getcliprgn: %d", SelectClipRgn(dc, NULL), GetClipRgn(dc, got));
    printf("; box %d", GetClipBox(dc, &box));
    printf(" %ld,%ld-%ld,%ld\n", box.left, box.top, box.right, box.bottom);
    printf("ext and null: %d; ext mode 0: %d\n", ExtSelectClipRgn(dc, NULL, RGN_AND), ExtSelectClipRgn(dc, a, 0));
    IntersectClipRect(dc, 2, 2, 12, 12);
    printf("exclude: %d", ExcludeClipRect(dc, 4, 4, 8, 8));
    GetClipBox(dc, &box);
    printf("; box %ld,%ld-%ld,%ld", box.left, box.top, box.right, box.bottom);
    printf("; visible 5,5-7,7 %d, 3,3-5,5 %d, 20,20-30,30 %d\n", RectVisible(dc, &(RECT){5, 5, 7, 7}),
           RectVisible(dc, &(RECT){3, 3, 5, 5}), RectVisible(dc, &(RECT){20, 20, 30, 30}));
    printf("ext or 0,0-3,3: %d", ExtSelectClipRgn(dc, CreateRectRgn(0, 0, 3, 3), RGN_OR));
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, W, H}, blue);
    printf("; filled %d (0,0 %#lx, 5,5 %#lx, 11,11 %#lx)\n", count(0x0000FF), px(0, 0), px(5, 5), px(11, 11));
    SelectClipRgn(dc, NULL);
    // Clip regions are in device units; IntersectClipRect's rectangle is
    // logical.
    SetViewportOrgEx(dc, 4, 4, NULL);
    SelectClipRgn(dc, CreateRectRgn(0, 0, 6, 6));
    GetClipBox(dc, &box);
    printf("viewport 4,4: select 0,0-6,6 box %ld,%ld-%ld,%ld", box.left, box.top, box.right, box.bottom);
    SelectClipRgn(dc, NULL);
    IntersectClipRect(dc, 0, 0, 2, 2);
    GetClipBox(dc, &box);
    printf("; intersect 0,0-2,2 box %ld,%ld-%ld,%ld", box.left, box.top, box.right, box.bottom);
    printf("; getcliprgn %d", GetClipRgn(dc, got));
    SelectClipRgn(dc, got);
    SetViewportOrgEx(dc, 0, 0, NULL);
    GetClipBox(dc, &box);
    printf("; reselected at 0,0: box %ld,%ld-%ld,%ld\n", box.left, box.top, box.right, box.bottom);
    SelectClipRgn(dc, NULL);
    DeleteObject(blue);
}

static void lines(void) {
    HPEN red = CreatePen(PS_SOLID, 1, RED);
    HGDIOBJ old = SelectObject(dc, red);
    int L[][4] = {{1, 1, 9, 5},  {9, 5, 1, 1},  {1, 5, 9, 1},  {1, 1, 5, 9}, {5, 9, 1, 1},
                  {5, 1, 1, 9},  {2, 2, 12, 5}, {12, 5, 2, 2}, {0, 0, 3, 1}, {3, 0, 0, 1},
                  {2, 3, 13, 7}, {4, 4, 4, 12}, {12, 4, 4, 4}, {3, 3, 9, 9}, {9, 3, 3, 9}};
    for (unsigned i = 0; i < sizeof L / sizeof L[0]; i++) {
        char n[64];
        clear(0xFFFFFF);
        line(L[i][0], L[i][1], L[i][2], L[i][3]);
        sprintf(n, "line %d,%d-%d,%d", L[i][0], L[i][1], L[i][2], L[i][3]);
        dump(n);
    }
    POINT cp;
    MoveToEx(dc, 2, 2, NULL);
    LineTo(dc, 7, 3);
    MoveToEx(dc, 0, 0, &cp);
    printf("lineto moves the current position: %ld,%ld\n", cp.x, cp.y);
    clear(0xFFFFFF);
    POINT pl[] = {{1, 1}, {8, 1}, {8, 6}, {3, 6}};
    printf("polyline: %d", Polyline(dc, pl, 4));
    MoveToEx(dc, 0, 0, &cp);
    printf(" (current position stays %ld,%ld)\n", cp.x, cp.y);
    dump("polyline 1,1 8,1 8,6 3,6");
    printf("polyline of 1 point: %d; polygon of 2: %d\n", Polyline(dc, pl, 1), Polygon(dc, pl, 2));
    // Styles, transparent then opaque.
    clear(0xFFFFFF);
    int styles[] = {PS_DOT, PS_DASH, PS_DASHDOT, PS_DASHDOTDOT};
    SetBkMode(dc, TRANSPARENT);
    for (int i = 0; i < 4; i++) {
        HGDIOBJ was = SelectObject(dc, CreatePen(styles[i], 1, RED));
        if (was != red)
            DeleteObject(was);
        line(0, 1 + 2 * i, W, 1 + 2 * i);
    }
    SetBkMode(dc, OPAQUE);
    SetBkColor(dc, BLUE);
    DeleteObject(SelectObject(dc, CreatePen(PS_DOT, 1, RED)));
    line(0, 10, W, 10);
    line(0, 12, 10, 12);
    line(10, 12, W, 12);
    SetBkColor(dc, RGB(255, 255, 255));
    dump("dot dash dashdot dashdotdot (transparent), dot (opaque, blue), dot in two calls");
    DeleteObject(SelectObject(dc, red));
    // ROP2 and the null pen.
    clear(0xFFFFFF);
    SetROP2(dc, R2_XORPEN);
    line(0, 2, 8, 2);
    line(4, 2, 12, 2);
    SetROP2(dc, R2_NOT);
    line(0, 4, 6, 4);
    SetROP2(dc, R2_COPYPEN);
    SelectObject(dc, GetStockObject(NULL_PEN));
    line(0, 6, 8, 6);
    SelectObject(dc, GetStockObject(DC_PEN));
    line(0, 8, 4, 8);
    dump("xor red twice overlapping, not, null pen, dc pen");
    printf("xor: %#lx %#lx %#lx\n", px(2, 2), px(5, 2), px(10, 2));
    SelectObject(dc, old);
    DeleteObject(red);
}

static void shapes(void) {
    HPEN red = CreatePen(PS_SOLID, 1, RED);
    HBRUSH blue = CreateSolidBrush(BLUE);
    HGDIOBJ op = SelectObject(dc, red), ob = SelectObject(dc, blue);
    clear(0xFFFFFF);
    printf("rectangle: %d\n", Rectangle(dc, 1, 1, 7, 5));
    Rectangle(dc, 14, 12, 9, 7);
    dump("rectangle 1,1-7,5 and 14,12-9,7");
    clear(0xFFFFFF);
    SelectObject(dc, GetStockObject(NULL_PEN));
    Rectangle(dc, 1, 1, 7, 5);
    SelectObject(dc, red);
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    Rectangle(dc, 9, 1, 15, 5);
    SelectObject(dc, blue);
    SetROP2(dc, R2_NOT);
    Rectangle(dc, 1, 8, 6, 12);
    SetROP2(dc, R2_COPYPEN);
    dump("null pen 1,1-7,5; null brush 9,1-15,5; R2_NOT 1,8-6,12");
    clear(0xFFFFFF);
    POINT sq[] = {{2, 2}, {9, 2}, {9, 8}, {2, 8}};
    SelectObject(dc, GetStockObject(NULL_PEN));
    Polygon(dc, sq, 4);
    dump("polygon 2,2 9,2 9,8 2,8 null pen");
    SelectObject(dc, red);
    clear(0xFFFFFF);
    Polygon(dc, sq, 4);
    dump("polygon 2,2 9,2 9,8 2,8 with pen");
    // A square drawn twice: the even-odd rule empties it, winding fills it.
    POINT twice[] = {{2, 2}, {12, 2}, {12, 12}, {2, 12}, {2, 2}, {12, 2}, {12, 12}, {2, 12}};
    SelectObject(dc, GetStockObject(NULL_PEN));
    clear(0xFFFFFF);
    Polygon(dc, twice, 8);
    printf("square twice, alternate: %d blue", count(0x0000FF));
    SetPolyFillMode(dc, WINDING);
    clear(0xFFFFFF);
    Polygon(dc, twice, 8);
    printf("; winding: %d blue\n", count(0x0000FF));
    SetPolyFillMode(dc, ALTERNATE);
    // The DC brush.
    clear(0xFFFFFF);
    SelectObject(dc, GetStockObject(DC_BRUSH));
    SetDCBrushColor(dc, RGB(0, 255, 0));
    Rectangle(dc, 2, 2, 6, 6);
    printf("dc brush: %#lx\n", px(3, 3));
    SetDCBrushColor(dc, RGB(255, 255, 255));
    SelectObject(dc, op);
    SelectObject(dc, ob);
    DeleteObject(red);
    DeleteObject(blue);
}

static void brushes(void) {
    // A monochrome 8x8 pattern with one 0 bit at (1, 2): the text colour
    // there, the background colour elsewhere.
    WORD rows[8] = {0xFF, 0xFF, 0xBF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF};
    HBITMAP mono = CreateBitmap(8, 8, 1, 1, rows);
    HBRUSH pat = CreatePatternBrush(mono);
    LOGBRUSH lb;
    printf("pattern brush: %d bytes style %u hatch is the bitmap %d\n", GetObjectA(pat, sizeof lb, &lb), lb.lbStyle,
           (HBITMAP)lb.lbHatch == mono);
    DeleteObject(mono);
    SetTextColor(dc, RED);
    SetBkColor(dc, BLUE);
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, W, H}, pat);
    printf("pattern after its bitmap went: red at");
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            if (px(x, y) == 0xFF0000)
                printf(" %d,%d", x, y);
    printf("; blue %d\n", count(0x0000FF));
    POINT o;
    SetBrushOrgEx(dc, 3, 4, &o);
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, W, H}, pat);
    printf("brush origin was %ld,%ld; at 3,4 red at", o.x, o.y);
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            if (px(x, y) == 0xFF0000)
                printf(" %d,%d", x, y);
    printf("\n");
    SetBrushOrgEx(dc, 0, 0, NULL);
    SetTextColor(dc, 0);
    SetBkColor(dc, RGB(255, 255, 255));
    HBRUSH h = CreateHatchBrush(HS_CROSS, 0x123456);
    printf("hatch brush: %d bytes style %u colour %#lx hatch %lu\n", GetObjectA(h, sizeof lb, &lb), lb.lbStyle,
           lb.lbColor, (unsigned long)lb.lbHatch);
    printf("hatch -1: %s; pattern of no bitmap: %s\n", CreateHatchBrush(-1, 0) ? "brush" : "NULL",
           CreatePatternBrush(NULL) ? "brush" : "NULL");
    DeleteObject(h);
    DeleteObject(pat);
}

static void pens(void) {
    for (int s = 0; s < 10; s++) {
        HPEN p = CreatePen(s, 1, 0);
        LOGPEN lp = {0};
        int n = GetObjectA(p, sizeof lp, &lp);
        printf("createpen style %d: %d bytes style %u\n", s, n, lp.lopnStyle);
        DeleteObject(p);
    }
    HPEN p = CreatePen(PS_SOLID, -3, 0x01000005);
    LOGPEN lp = {0};
    GetObjectA(p, sizeof lp, &lp);
    printf("createpen width -3: width %ld colour %#lx\n", lp.lopnWidth.x, lp.lopnColor);
    DeleteObject(p);
    LOGBRUSH solid = {BS_SOLID, RGB(1, 2, 3), 0}, hatched = {BS_HATCHED, RGB(1, 2, 3), HS_CROSS};
    DWORD st[2] = {3, 1};
    struct {
        const char *name;
        DWORD style, width;
        LOGBRUSH *b;
        DWORD n;
        DWORD *s;
    } t[] = {
        {"cosmetic solid", PS_COSMETIC | PS_SOLID, 1, &solid, 0, NULL},
        {"cosmetic width 2", PS_COSMETIC | PS_SOLID, 2, &solid, 0, NULL},
        {"geometric flat miter 5", PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_FLAT | PS_JOIN_MITER, 5, &solid, 0, NULL},
        {"geometric user style", PS_GEOMETRIC | PS_USERSTYLE, 5, &solid, 2, st},
        {"solid with style entries", PS_GEOMETRIC | PS_SOLID, 5, &solid, 2, st},
        {"geometric alternate", PS_GEOMETRIC | PS_ALTERNATE, 5, &solid, 0, NULL},
        {"cosmetic alternate", PS_COSMETIC | PS_ALTERNATE, 1, &solid, 0, NULL},
        {"cosmetic hatched", PS_COSMETIC | PS_SOLID, 1, &hatched, 0, NULL},
        {"geometric hatched", PS_GEOMETRIC | PS_SOLID, 3, &hatched, 0, NULL},
    };
    for (unsigned i = 0; i < sizeof t / sizeof t[0]; i++) {
        SetLastError(0);
        HPEN e = ExtCreatePen(t[i].style, t[i].width, t[i].b, t[i].n, t[i].s);
        printf("extcreatepen %s: %s error=%lu", t[i].name, e ? "pen" : "NULL", GetLastError());
        if (e)
            printf(" size %d", GetObjectA(e, 0, NULL));
        printf("\n");
        DeleteObject(e);
    }
    HPEN e = ExtCreatePen(PS_COSMETIC | PS_SOLID, 1, &solid, 0, NULL);
    char buf[64] = {0};
    printf("extlogpen: logpen-sized buffer %d, full %d", GetObjectA(e, sizeof(LOGPEN), buf),
           GetObjectA(e, sizeof buf, buf));
    EXTLOGPEN *x = (EXTLOGPEN *)buf;
    printf(" style %#lx width %lu brush %u colour %#lx entries %lu\n", x->elpPenStyle, x->elpWidth, x->elpBrushStyle,
           x->elpColor, x->elpNumEntries);
    // An ext pen draws like a pen.
    HGDIOBJ old = SelectObject(dc, e);
    clear(0xFFFFFF);
    line(1, 1, 6, 1);
    printf("ext pen line: %#lx %#lx\n", px(1, 1), px(6, 1));
    SelectObject(dc, old);
    DeleteObject(e);
}

static void pixels_and_dibs(void) {
    clear(0xFFFFFF);
    printf("setpixel: %#lx", SetPixel(dc, 3, 4, RGB(0x12, 0x34, 0x56)));
    printf("; getpixel %#lx raw %#lx; outside %s\n", GetPixel(dc, 3, 4), bits[4 * W + 3],
           invalid_or_hex(GetPixel(dc, 20, 20), "CLR_INVALID"));
    SetViewportOrgEx(dc, 2, 2, NULL);
    printf("getpixel 1,2 under viewport 2,2: %#lx\n", GetPixel(dc, 1, 2));
    SetViewportOrgEx(dc, 0, 0, NULL);
    // 16 bpp: the colour stored is the 5-5-5 one.
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 4;
    bi.bmiHeader.biHeight = 4;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 16;
    void *b16;
    HDC d16 = CreateCompatibleDC(NULL);
    SelectObject(d16, CreateDIBSection(d16, &bi, DIB_RGB_COLORS, &b16, NULL, 0));
    printf("setpixel 16 bpp: %#lx; getpixel %#lx\n", SetPixel(d16, 1, 1, RGB(0x12, 0x34, 0x56)), GetPixel(d16, 1, 1));
    DeleteDC(d16);
    // SetDIBits into a DDB, read back.
    HBITMAP ddb = CreateCompatibleBitmap(dc, 4, 3);
    DWORD src[12];
    for (int i = 0; i < 12; i++)
        src[i] = 0x010101 * i;
    bi.bmiHeader.biWidth = 4;
    bi.bmiHeader.biHeight = 3;
    bi.bmiHeader.biBitCount = 32;
    printf("setdibits: %d", SetDIBits(dc, ddb, 0, 3, src, &bi, DIB_RGB_COLORS));
    printf("; 1 line from 1: %d", SetDIBits(dc, ddb, 1, 1, src, &bi, DIB_RGB_COLORS));
    printf("; not a bitmap: %d\n", SetDIBits(dc, (HBITMAP)GetStockObject(BLACK_BRUSH), 0, 3, src, &bi, DIB_RGB_COLORS));
    HDC m = CreateCompatibleDC(dc);
    SelectObject(m, ddb);
    printf("ddb rows:");
    for (int y = 0; y < 3; y++)
        printf(" %#lx", GetPixel(m, 0, y));
    printf("\n");
    DeleteDC(m);
    DeleteObject(ddb);
    // Colour tables of an 8-bit section.
    struct {
        BITMAPINFOHEADER h;
        RGBQUAD q[256];
    } b8 = {{sizeof(BITMAPINFOHEADER), 4, -2, 1, 8, BI_RGB, 0, 0, 0, 4, 0}, {{0}}};
    for (int i = 0; i < 4; i++)
        b8.q[i] = (RGBQUAD){(BYTE)(i * 0x10), (BYTE)(i * 0x20), (BYTE)(i * 0x30), 0};
    BYTE *p8;
    HDC d8 = CreateCompatibleDC(NULL);
    SelectObject(d8, CreateDIBSection(d8, (BITMAPINFO *)&b8, DIB_RGB_COLORS, (void **)&p8, NULL, 0));
    for (int i = 0; i < 4; i++)
        p8[i] = p8[4 + i] = (BYTE)i;
    RGBQUAD q[4];
    printf("getdibcolortable: %u", GetDIBColorTable(d8, 0, 4, q));
    printf(" (%02x%02x%02x %02x%02x%02x)", q[3].rgbRed, q[3].rgbGreen, q[3].rgbBlue, q[1].rgbRed, q[1].rgbGreen,
           q[1].rgbBlue);
    printf("; from 2 asking 9: %u; from 256: %u", GetDIBColorTable(d8, 2, 9, q), GetDIBColorTable(d8, 256, 1, q));
    RGBQUAD nq[2] = {{0xFF, 0, 0, 0}, {0, 0xFF, 0, 0}};
    printf("; set 2 at 1: %u", SetDIBColorTable(d8, 1, 2, nq));
    printf("; 32 bpp dc: %u\n", GetDIBColorTable(dc, 0, 1, q));
    clear(0xFFFFFF);
    BitBlt(dc, 0, 0, 4, 1, d8, 0, 0, SRCCOPY);
    printf("blit of the 8-bit row: %#lx %#lx %#lx %#lx\n", px(0, 0), px(1, 0), px(2, 0), px(3, 0));
    DeleteDC(d8);
}

static void blending(void) {
    DWORD *sb;
    HDC src = dib_dc(4, 4, &sb);
    BLENDFUNCTION copy = {AC_SRC_OVER, 0, 255, 0}, none = {AC_SRC_OVER, 0, 0, 0}, alpha = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
    for (int i = 0; i < 16; i++)
        sb[i] = i % 2 ? 0xFF00FF00 : 0x00000000;
    clear(0xFF0000);
    printf("alphablend constant 255: %d -> %#lx %#lx", GdiAlphaBlend(dc, 0, 0, 4, 4, src, 0, 0, 4, 4, copy), px(0, 0),
           px(1, 0));
    clear(0xFF0000);
    printf("; constant 0: %d -> %#lx", GdiAlphaBlend(dc, 0, 0, 4, 4, src, 0, 0, 4, 4, none), px(1, 0));
    clear(0xFF0000);
    printf("; per pixel 255/0: %d -> %#lx %#lx\n", GdiAlphaBlend(dc, 0, 0, 4, 4, src, 0, 0, 4, 4, alpha), px(0, 0),
           px(1, 0));
    clear(0xFF0000);
    GdiAlphaBlend(dc, 0, 0, 8, 8, src, 0, 0, 4, 4, copy);
    printf("stretched 4 to 8: %#lx %#lx %#lx %#lx\n", px(0, 0), px(1, 0), px(2, 0), px(7, 7));
    SetLastError(0);
    printf("alphablend source outside: %d error=%lu", GdiAlphaBlend(dc, 0, 0, 4, 4, src, 2, 2, 4, 4, copy), GetLastError());
    SetLastError(0);
    printf("; negative width: %d error=%lu\n", GdiAlphaBlend(dc, 0, 0, -4, 4, src, 0, 0, 4, 4, copy), GetLastError());
    DeleteDC(src);
}

static void palettes(void) {
    struct {
        WORD v, n;
        PALETTEENTRY e[3];
    } lp = {0x300, 3, {{0x11, 0x22, 0x33, 0}, {0x44, 0x55, 0x66, 0}, {0x77, 0x88, 0x99, 0}}};
    HPALETTE pal = CreatePalette((LOGPALETTE *)&lp);
    printf("palette: %s, %d bytes, count", pal ? "made" : "NULL", GetObjectA(pal, 0, NULL));
    WORD n = 0;
    GetObjectA(pal, sizeof n, &n);
    printf(" %u\n", n);
    HPALETTE old = SelectPalette(dc, pal, FALSE);
    printf("selectpalette: the default was selected %d; again gives it %d; not a palette %s\n",
           old == GetStockObject(DEFAULT_PALETTE), SelectPalette(dc, pal, FALSE) == pal,
           SelectPalette(dc, (HPALETTE)GetStockObject(BLACK_BRUSH), FALSE) ? "palette" : "NULL");
    printf("realizepalette on a memory dc: %u\n", RealizePalette(dc));
    // PALETTEINDEX colours and DIB_PAL_COLORS go through the selected
    // palette.
    HBRUSH b = CreateSolidBrush(PALETTEINDEX(2));
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, 2, 2}, b);
    printf("paletteindex(2) brush: %#lx\n", px(0, 0));
    DeleteObject(b);
    SelectPalette(dc, old, FALSE);
    DeleteObject(pal);
}

// ------------------------------------------------------------ selfcheck

static int box_of(DWORD c, RECT *r) {
    int n = 0;
    *r = (RECT){W, H, -1, -1};
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            if (px(x, y) == c || (c == 1 && px(x, y) != 0xFFFFFF)) {
                n++;
                r->left = min(r->left, x), r->top = min(r->top, y);
                r->right = max(r->right, x + 1), r->bottom = max(r->bottom, y + 1);
            }
    return n;
}

static int symmetric(int l, int t, int r, int b) {
    for (int y = t; y < b; y++)
        for (int x = l; x < r; x++)
            if (px(x, y) != px(l + r - 1 - x, y) || px(x, y) != px(x, t + b - 1 - y))
                return 0;
    return 1;
}

static void selfcheck_shapes(void) {
    HPEN red = CreatePen(PS_SOLID, 1, RED);
    HBRUSH blue = CreateSolidBrush(BLUE);
    HGDIOBJ op = SelectObject(dc, red), ob = SelectObject(dc, blue);
    RECT r;
    // Learn, Ellipse: the bounding rectangle; right and bottom left out in
    // GM_COMPATIBLE (SetGraphicsMode).
    clear(0xFFFFFF);
    Ellipse(dc, 1, 1, 11, 8);
    box_of(1, &r);
    check("ellipse 1,1-11,8: within 1,1-11,8 touching every side",
          r.left == 1 && r.top == 1 && r.right == 11 && r.bottom == 8);
    check("ellipse: symmetric", symmetric(1, 1, 11, 8));
    check("ellipse: outline red at the sides' middles, brush inside, corners untouched",
          px(1, 4) == 0xFF0000 && px(10, 4) == 0xFF0000 && px(5, 4) == 0x0000FF && px(1, 1) == 0xFFFFFF &&
              px(10, 7) == 0xFFFFFF);
    clear(0xFFFFFF);
    Ellipse(dc, 2, 2, 14, 14);
    box_of(1, &r);
    check("circle 2,2-14,14: its box, symmetric", r.left == 2 && r.top == 2 && r.right == 14 && r.bottom == 14 &&
                                                     symmetric(2, 2, 14, 14));
    clear(0xFFFFFF);
    RoundRect(dc, 1, 1, 14, 10, 6, 4);
    box_of(1, &r);
    check("roundrect 1,1-14,10: its box, symmetric, corners cut, edges straight",
          r.left == 1 && r.top == 1 && r.right == 14 && r.bottom == 10 && symmetric(1, 1, 14, 10) &&
              px(1, 1) == 0xFFFFFF && px(7, 1) == 0xFF0000 && px(1, 5) == 0xFF0000 && px(7, 5) == 0x0000FF);
    clear(0xFFFFFF);
    SelectObject(dc, GetStockObject(NULL_PEN));
    Ellipse(dc, 1, 1, 11, 8);
    check("ellipse with the null pen: only brush", count(0xFF0000) == 0 && count(0x0000FF) > 30);
    SelectObject(dc, red);
    SelectObject(dc, GetStockObject(NULL_BRUSH));
    clear(0xFFFFFF);
    Ellipse(dc, 1, 1, 11, 8);
    check("ellipse with the null brush: only the outline", count(0x0000FF) == 0 && px(5, 4) == 0xFFFFFF &&
                                                              px(1, 4) == 0xFF0000);
    SelectObject(dc, blue);
    // GM_ADVANCED keeps the right and bottom edges (Learn, SetGraphicsMode).
    SetGraphicsMode(dc, GM_ADVANCED);
    clear(0xFFFFFF);
    Rectangle(dc, 1, 1, 7, 5);
    box_of(1, &r);
    check("GM_ADVANCED rectangle 1,1-7,5: 1,1 to 7,5 inclusive", r.right == 8 && r.bottom == 6 && r.left == 1);
    SetGraphicsMode(dc, GM_COMPATIBLE);
    // Native run 51923981536 (D1404): the value of a mode that is none, and
    // of a clip that is one rectangle.
    SetLastError(0);
    check("setpolyfillmode 0: the mode before, no error", SetPolyFillMode(dc, 0) == ALTERNATE && GetLastError() == 0);
    SetPolyFillMode(dc, ALTERNATE);
    check("intersectcliprect: COMPLEXREGION", IntersectClipRect(dc, 2, 2, 12, 12) == COMPLEXREGION);
    SelectClipRgn(dc, NULL);
    // Wide pens: CreatePen wider than 1 is geometric with round ends and
    // joins, centred on the path.
    HPEN wide = CreatePen(PS_SOLID, 3, RED);
    SelectObject(dc, wide);
    clear(0xFFFFFF);
    line(3, 8, 12, 8);
    box_of(0xFF0000, &r);
    check("wide line 3,8-12,8 width 3: rows 7 to 9, both ends covered",
          r.top == 7 && r.bottom == 10 && px(3, 8) == 0xFF0000 && px(12, 8) == 0xFF0000 && px(7, 6) == 0xFFFFFF);
    clear(0xFFFFFF);
    Rectangle(dc, 3, 3, 12, 10);
    check("wide rectangle 3,3-12,10: the pen centred on 3..11 and 3..9, brush inside",
          px(2, 6) == 0xFF0000 && px(12, 6) == 0xFF0000 && px(7, 2) == 0xFF0000 && px(7, 10) == 0xFF0000 &&
              px(7, 6) == 0x0000FF && px(1, 6) == 0xFFFFFF && px(13, 6) == 0xFFFFFF);
    DeleteObject(SelectObject(dc, CreatePen(PS_INSIDEFRAME, 3, RED)));
    clear(0xFFFFFF);
    Rectangle(dc, 3, 3, 12, 10);
    box_of(1, &r);
    check("PS_INSIDEFRAME rectangle 3,3-12,10: inside the rectangle", r.left == 3 && r.top == 3 && r.right <= 12 &&
                                                                         r.bottom <= 10 && px(3, 6) == 0xFF0000);
    LOGBRUSH solid = {BS_SOLID, RED, 0};
    DeleteObject(SelectObject(dc, ExtCreatePen(PS_GEOMETRIC | PS_ENDCAP_FLAT, 4, &solid, 0, NULL)));
    clear(0xFFFFFF);
    line(3, 8, 12, 8);
    box_of(0xFF0000, &r);
    check("flat-ended width 4 line 3,8-12,8: columns 3 to 11, four rows", r.left == 3 && r.right == 12 &&
                                                                          r.bottom - r.top == 4);
    DeleteObject(SelectObject(dc, ExtCreatePen(PS_GEOMETRIC | PS_ENDCAP_SQUARE, 4, &solid, 0, NULL)));
    clear(0xFFFFFF);
    line(4, 8, 11, 8);
    box_of(0xFF0000, &r);
    check("square-ended width 4 line 4,8-11,8: half the width past each end", r.left == 2 && r.right == 13);
    DeleteObject(SelectObject(dc, red));
    // Hatches (Learn, CreateHatchBrush): horizontal, vertical and crossing
    // lines repeating every 8 pixels, the background in the background
    // colour when OPAQUE and untouched when TRANSPARENT.
    HBRUSH hb = CreateHatchBrush(HS_HORIZONTAL, RED);
    SetBkColor(dc, BLUE);
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, W, H}, hb);
    int rows_red = 0, ok = 1;
    for (int y = 0; y < H; y++) {
        int n = 0;
        for (int x = 0; x < W; x++)
            n += px(x, y) == 0xFF0000;
        rows_red += n == W;
        ok &= (n == W || n == 0) && px(0, y) == px(0, (y + 8) % H);
    }
    check("HS_HORIZONTAL: whole red rows every 8, blue between", ok && rows_red == 2 && count(0x0000FF) == W * H - 2 * W);
    DeleteObject(hb);
    hb = CreateHatchBrush(HS_VERTICAL, RED);
    SetBkMode(dc, TRANSPARENT);
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, W, H}, hb);
    check("HS_VERTICAL transparent: red columns every 8, the rest untouched",
          count(0xFF0000) == 2 * H && count(0xFFFFFF) == W * H - 2 * H && px(0, 0) == px(8, 5));
    DeleteObject(hb);
    hb = CreateHatchBrush(HS_FDIAGONAL, RED);
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, W, H}, hb);
    ok = count(0xFF0000) == W * H / 8;
    for (int y = 0; y < H - 1; y++)
        for (int x = 0; x < W - 1; x++)
            if (px(x, y) == 0xFF0000)
                ok &= px(x + 1, y + 1) == 0xFF0000;
    check("HS_FDIAGONAL: one pixel in 8 on lines down to the right", ok);
    DeleteObject(hb);
    hb = CreateHatchBrush(HS_DIAGCROSS, RED);
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, W, H}, hb);
    check("HS_DIAGCROSS: two diagonals", count(0xFF0000) == W * H / 4);
    DeleteObject(hb);
    SetBkMode(dc, OPAQUE);
    SetBkColor(dc, RGB(255, 255, 255));
    // CreateRoundRectRgn: the shape RoundRect fills, a pixel short on the
    // right and bottom.
    SelectClipRgn(dc, CreateRoundRectRgn(1, 1, 14, 10, 6, 4));
    GetClipBox(dc, &r);
    check("roundrect region 1,1-14,10: box 1,1-13,9", r.left == 1 && r.top == 1 && r.right == 13 && r.bottom == 9);
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){0, 0, W, H}, blue);
    check("roundrect region: corners out, middle in", px(1, 1) == 0xFFFFFF && px(6, 5) == 0x0000FF && px(1, 4) == 0x0000FF);
    SelectClipRgn(dc, NULL);
    // A rotation (GM_ADVANCED): a rectangle a quarter turn around the origin.
    SetGraphicsMode(dc, GM_ADVANCED);
    SetWorldTransform(dc, &(XFORM){0, 1, -1, 0, 12, 0});
    SelectObject(dc, GetStockObject(NULL_PEN));
    clear(0xFFFFFF);
    FillRect(dc, &(RECT){1, 2, 5, 4}, blue);
    box_of(0x0000FF, &r);
    check("a quarter turn: 1,2-5,4 lands on 8,1-10,5", r.left == 8 && r.top == 1 && r.right == 10 && r.bottom == 5);
    // Learn, SetGraphicsMode: not back to GM_COMPATIBLE before the world
    // transform is the identity again.
    check("compatible with a transform in place: refused", SetGraphicsMode(dc, GM_COMPATIBLE) == 0);
    SetWorldTransform(dc, &(XFORM){1, 0, 0, 1, 0, 0});
    check("compatible after the identity", SetGraphicsMode(dc, GM_COMPATIBLE) == GM_ADVANCED);
    // MM_LOMETRIC: y grows upward.
    SetMapMode(dc, MM_LOMETRIC);
    POINT pts[2] = {{0, 0}, {0, 10}};
    DPtoLP(dc, pts, 2);
    check("MM_LOMETRIC: a point lower on the device is lower in logical units", pts[1].y < pts[0].y);
    SetMapMode(dc, MM_TEXT);
    // Learn, GetPixel: CLR_INVALID outside the clipping region.
    SelectClipRgn(dc, CreateRectRgn(0, 0, 2, 2));
    check("getpixel outside the clip: CLR_INVALID", GetPixel(dc, 3, 4) == CLR_INVALID);
    SelectClipRgn(dc, NULL);
    // Learn, BITMAPINFO: DIB_PAL_COLORS indexes the DC's logical palette.
    struct {
        WORD v, n;
        PALETTEENTRY e[3];
    } lp = {0x300, 3, {{0x11, 0x22, 0x33, 0}, {0x44, 0x55, 0x66, 0}, {0x77, 0x88, 0x99, 0}}};
    HPALETTE pal = CreatePalette((LOGPALETTE *)&lp), oldpal = SelectPalette(dc, pal, FALSE);
    struct {
        BITMAPINFOHEADER h;
        WORD idx[4];
    } bp = {{sizeof(BITMAPINFOHEADER), 2, -1, 1, 4, BI_RGB, 0, 0, 0, 2, 0}, {1, 2, 0, 0}};
    BYTE row[4] = {0x01, 0, 0, 0};
    clear(0xFFFFFF);
    SetDIBitsToDevice(dc, 0, 0, 2, 1, 0, 0, 0, 1, row, (BITMAPINFO *)&bp, DIB_PAL_COLORS);
    check("DIB_PAL_COLORS through the selected palette", px(0, 0) == 0x445566 && px(1, 0) == 0x778899);
    SelectPalette(dc, oldpal, FALSE);
    DeleteObject(pal);
    // Learn, SetPixel: -1 when it fails (outside the clip).
    check("setpixel outside: -1", SetPixel(dc, 40, 40, 0) == (COLORREF)-1);
    check("setlayout: the previous layout", SetLayout(dc, LAYOUT_RTL) == 0 && SetLayout(dc, 0) == LAYOUT_RTL);
    SelectObject(dc, op);
    SelectObject(dc, ob);
    DeleteObject(red);
    DeleteObject(blue);
    DeleteObject(wide);
}

static void selfcheck_blits(void) {
    DWORD *sb;
    HDC src = dib_dc(4, 1, &sb);
    sb[0] = sb[2] = 0x00FF0000, sb[1] = sb[3] = 0x0000FF00;
    // Learn, SetStretchBltMode: shrinking ANDs, ORs, keeps one, averages
    // the pixels a destination pixel covers (4 to 2: two each).
    clear(0x123456);
    StretchBlt(dc, 0, 0, 2, 1, src, 0, 0, 4, 1, SRCCOPY);
    check("BLACKONWHITE: AND", px(0, 0) == (0xFF0000 & 0x00FF00) && px(1, 0) == 0);
    SetStretchBltMode(dc, WHITEONBLACK);
    StretchBlt(dc, 0, 0, 2, 1, src, 0, 0, 4, 1, SRCCOPY);
    check("WHITEONBLACK: OR", px(0, 0) == 0xFFFF00 && px(1, 0) == 0xFFFF00);
    SetStretchBltMode(dc, COLORONCOLOR);
    StretchBlt(dc, 0, 0, 2, 1, src, 0, 0, 4, 1, SRCCOPY);
    check("COLORONCOLOR: one of them", px(0, 0) == 0xFF0000 || px(0, 0) == 0x00FF00);
    SetStretchBltMode(dc, HALFTONE);
    StretchBlt(dc, 0, 0, 2, 1, src, 0, 0, 4, 1, SRCCOPY);
    DWORD v = px(0, 0);
    check("HALFTONE: about the average", ((v >> 16) & 0xFF) >= 0x7E && ((v >> 16) & 0xFF) <= 0x81 &&
                                             ((v >> 8) & 0xFF) >= 0x7E && ((v >> 8) & 0xFF) <= 0x81 && (v & 0xFF) == 0);
    SetStretchBltMode(dc, BLACKONWHITE);
    // Learn, BLENDFUNCTION: constant alpha mixes; premultiplied per-pixel
    // alpha adds the source to what its alpha leaves of the destination.
    sb[0] = 0x00FFFFFF;
    sb[1] = 0x80800000; // half-transparent premultiplied red
    clear(0x000000);
    GdiAlphaBlend(dc, 0, 0, 1, 1, src, 0, 0, 1, 1, (BLENDFUNCTION){AC_SRC_OVER, 0, 128, 0});
    v = px(0, 0) & 0xFF;
    check("constant alpha 128 of white over black: about 128", v >= 0x7F && v <= 0x81);
    clear(0x0000FF);
    GdiAlphaBlend(dc, 0, 0, 1, 1, src, 1, 0, 1, 1, (BLENDFUNCTION){AC_SRC_OVER, 0, 255, AC_SRC_ALPHA});
    v = px(0, 0);
    check("premultiplied half red over blue: red 0x80, blue about 0x7F",
          ((v >> 16) & 0xFF) == 0x80 && (v & 0xFF) >= 0x7E && (v & 0xFF) <= 0x80);
    clear(0x0000FF);
    GdiAlphaBlend(dc, 0, 0, 1, 1, src, 1, 0, 1, 1, (BLENDFUNCTION){AC_SRC_OVER, 0, 128, AC_SRC_ALPHA});
    v = px(0, 0);
    check("premultiplied half red at constant 128: red about 0x40, blue about 0xBF",
          ((v >> 16) & 0xFF) >= 0x3F && ((v >> 16) & 0xFF) <= 0x41 && (v & 0xFF) >= 0xBE && (v & 0xFF) <= 0xC0);
    DeleteDC(src);
}

// ------------------------------------------------------------ display

static int painted;
static RECT paint_box;
static int paint_kind;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC d = BeginPaint(h, &ps);
        // The DC's clip region meets the paint region.
        IntersectClipRect(d, 0, 0, 30, 30);
        paint_kind = GetClipBox(d, &paint_box);
        EndPaint(h, &ps);
        painted = 1;
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

static void display_checks(void) {
    HDC disp = CreateDCW(L"DISPLAY", NULL, NULL, NULL);
    check("createdc DISPLAY", disp != NULL);
    HDC one = CreateDCW(NULL, L"\\\\.\\DISPLAY1", NULL, NULL);
    check("createdc \\\\.\\DISPLAY1", one != NULL);
    DeleteDC(one);
    check("createdc of a display that does not exist: NULL", CreateDCW(NULL, L"\\\\.\\DISPLAY99", NULL, NULL) == NULL);
    check("createdc of a printer that does not exist: NULL", CreateDCW(L"WINSPOOL", L"No such printer", NULL, NULL) == NULL);
    check("createdc of nothing: NULL", CreateDCW(NULL, NULL, NULL, NULL) == NULL);
    check("display dc caps: 32 bits", GetDeviceCaps(disp, BITSPIXEL) == 32);
    WORD ramp[3][256];
    check("getdevicegammaramp: TRUE", GetDeviceGammaRamp(disp, ramp));
    int identity = 1;
    for (int c = 0; c < 3; c++)
        for (int i = 0; i < 256; i++)
            identity &= ramp[c][i] == i * 257;
    check("the ramp is the identity", identity);
    HDC mem = CreateCompatibleDC(disp);
    SetLastError(0);
    check("getdevicegammaramp of a memory dc: FALSE, ERROR_INVALID_PARAMETER",
          !GetDeviceGammaRamp(mem, ramp) && GetLastError() == ERROR_INVALID_PARAMETER);
    DeleteDC(mem);
    // A Wayland client cannot set the gamma: the driver's refusal.
    check("setdevicegammaramp: FALSE", !SetDeviceGammaRamp(disp, ramp));
    WCHAR name[MAX_PATH];
    DWORD size = MAX_PATH;
    check("geticmprofilew: TRUE, the sRGB profile",
          GetICMProfileW(disp, &size, name) && wcsstr(name, L"sRGB Color Space Profile.icm") != NULL &&
              size == wcslen(name) + 1);
    DWORD need = size;
    size = 3;
    SetLastError(0);
    check("geticmprofilew, small buffer: FALSE, ERROR_INSUFFICIENT_BUFFER, the size",
          !GetICMProfileW(disp, &size, name) && GetLastError() == ERROR_INSUFFICIENT_BUFFER && size == need);
    size = 0;
    check("geticmprofilew, no buffer: TRUE with the size (Learn)", GetICMProfileW(disp, &size, NULL) && size == need);
    check("deletedc of the display dc", DeleteDC(disp));
    // A window DC: its clip meets BeginPaint's update region.
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"gdidraw";
    RegisterClassW(&wc);
    HWND h = CreateWindowExW(0, L"gdidraw", L"d", WS_POPUP | WS_VISIBLE, 0, 0, 100, 80, NULL, NULL, wc.hInstance, NULL);
    check("window", h != NULL);
    UpdateWindow(h);
    ValidateRect(h, NULL);
    painted = 0;
    InvalidateRect(h, &(RECT){20, 10, 60, 50}, FALSE);
    UpdateWindow(h);
    check("window dc clip box: the paint region met with 0,0-30,30",
          painted && paint_kind == SIMPLEREGION && paint_box.left == 20 && paint_box.top == 10 &&
              paint_box.right == 30 && paint_box.bottom == 30);
    HDC wd = GetDC(h);
    RECT b;
    check("window dc without a clip: the client area", GetClipBox(wd, &b) == SIMPLEREGION && b.right == 100 &&
                                                        b.bottom == 80);
    SetViewportOrgEx(wd, 10, 10, NULL);
    GetClipBox(wd, &b);
    check("window dc with a viewport origin: the box in logical units", b.left == -10 && b.right == 90);
    ReleaseDC(h, wd);
    DestroyWindow(h);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    dc = dib_dc(W, H, &bits);
    if (argc > 1 && strcmp(argv[1], "selfcheck") == 0) {
        selfcheck_shapes();
        selfcheck_blits();
        printf("gdi draw selfcheck: %s\n", fails ? "fail" : "pass");
        return fails;
    }
    if (argc > 1 && strcmp(argv[1], "display") == 0) {
        display_checks();
        printf("gdi display selfcheck: %s\n", fails ? "fail" : "pass");
        return fails;
    }
    state_values();
    mapping();
    regions();
    lines();
    shapes();
    brushes();
    pens();
    pixels_and_dibs();
    blending();
    palettes();
    return 0;
}
