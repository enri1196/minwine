// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: gdi32 user32
//
// Observation only (M11): what gdi32 does where D1310 infers, or knows it from
// Wine alone. It checks nothing, draws on memory DCs only and makes no window.
//
// It needs minwine-kern.ttf and minwine-test.ttf beside it (the inputs of the
// conformance case m11_b_p10_checks). "Minwine Kern" has at height -16 the
// advances A 11, B 10, U+0416 11 and space 4, and the pairs (space,A) -1,
// (A,B) -2, (A,U+0416) +3 and (B,A) +1.
//
// The questions, the ones a wrong answer hurts most first:
//   kerning     do extents, drawn text and paths use the font's kerning? A
//               buffer too small for the pairs
//   widths      GetCharWidthFloat's unit; widths under a scale, of characters
//               the font lacks, of ranges that are none
//   transform   which selectors GetTransform knows, and what each gives
//   spacing     a negative extra, justification's error term, lpDx with an
//               extra, the extent of no text
//   paths       the order of the points of each shape; text in a path; errors
//   regions     rounding of ellipses, empty rectangles, clip and random regions
//   curves      the position after PolyDraw; arc directions in GM_ADVANCED
//   blits       MaskBlt onto itself, where PlgBlt's small mask starts
//   objects     what a memory DC answers, brushes, wrong handles
//   fonts       enumerating a font from memory, table ends, a removed font
#include "m11_waves.h"

static HDC dc;
static HBITMAP bitmap;
static DWORD *bits;
#define W 128
#define H 64

static HDC surface(void) {
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), W, -H, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0, 0, 0, 0}}};
    HDC d = CreateCompatibleDC(NULL);
    bitmap = CreateDIBSection(d, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    SelectObject(d, bitmap);
    PatBlt(d, 0, 0, W, H, WHITENESS);
    return d;
}

static void path_of(char *path, const char *file) {
    GetModuleFileNameA(NULL, path, MAX_PATH);
    strcpy(strrchr(path, '\\') + 1, file);
}
static void add_fonts(void) {
    static const char *const files[] = {"minwine-kern.ttf", "minwine-test.ttf"};
    for (int i = 0; i < 2; i++) {
        char path[MAX_PATH + 32];
        path_of(path, files[i]);
        printf("%s: %d\n", files[i], AddFontResourceExA(path, FR_PRIVATE, 0));
    }
}
static HFONT font(const char *face, int height) {
    LOGFONTA f = {.lfHeight = height, .lfCharSet = DEFAULT_CHARSET, .lfQuality = NONANTIALIASED_QUALITY};
    char got[64] = "";
    strcpy(f.lfFaceName, face);
    HFONT h = CreateFontIndirectA(&f);
    SelectObject(dc, h);
    GetTextFaceA(dc, sizeof got, got);
    if (strcmp(got, face))
        printf("no %s: %s\n", face, got);
    return h;
}

/// The columns from the first to the last pixel drawn.
static void ink(void) {
    int left = W, right = -1;
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            if ((bits[y * W + x] & 0xFFFFFF) != 0xFFFFFF)
                left = x < left ? x : left, right = x > right ? x : right;
    printf("ink %d to %d", left, right);
    PatBlt(dc, 0, 0, W, H, WHITENESS);
}

// ---------------------------------------------------------------- widths and kerning

static void kerning(void) {
    dc = surface();
    add_fonts();
    static const struct {
        const char *face;
        int height;
        const WCHAR *text;
    } q[] = {{"Minwine Kern", -16, L"AB"},     {"Minwine Kern", -16, L"A\x0416"}, {"Minwine Kern", -16, L"BA"},   {"Minwine Kern", -16, L" A"}, {"Minwine Kern", -16, L"ABABAB"},
             {"Minwine Kern", -16, L"AB AB"},  {"Arial", -13, L"AVATAR Type"},    {"Arial", -13, L"To AV"},       {"Arial", -32, L"AVAVAV"},     {"Times New Roman", -24, L"WAVE To"},
             {"Tahoma", -13, L"AVATAR Type"},  {"Segoe UI", -12, L"AVATAR Type"}, {"Courier New", -16, L"AVAV"}};
    for (int i = 0; i < COUNT(q); i++) {
        HFONT f = font(q[i].face, q[i].height);
        int n = lstrlenW(q[i].text), sum = 0, fit = 0, ends[32] = {0};
        SIZE s = {0}, e = {0}, p = {0};
        for (int k = 0; k < n; k++) {
            int w = 0;
            GetCharWidth32W(dc, q[i].text[k], q[i].text[k], &w);
            sum += w;
        }
        GetTextExtentPoint32W(dc, q[i].text, n, &s);
        GetTextExtentPointW(dc, q[i].text, n, &p);
        GetTextExtentExPointW(dc, q[i].text, n, 1000, &fit, ends, &e);
        printf("%s %d ", q[i].face, q[i].height);
        put_w(q[i].text, n);
        printf(": extent less the widths %ld, GetTextExtentPoint %ld, ExPoint %ld, its ends less the widths:", s.cx - sum, p.cx - sum, e.cx - sum);
        for (int k = 0, at = 0; k < n; k++) {
            int w = 0;
            GetCharWidth32W(dc, q[i].text[k], q[i].text[k], &w);
            at += w;
            printf(" %d", ends[k] - at);
        }
        // Where the pen stands after the text is what drawing advanced by.
        SetTextAlign(dc, TA_UPDATECP);
        MoveToEx(dc, 2, 2, NULL);
        TextOutW(dc, 0, 0, q[i].text, n);
        POINT at = {0};
        GetCurrentPositionEx(dc, &at);
        printf("; TextOut advances by the widths and %ld", at.x - 2 - sum);
        PatBlt(dc, 0, 0, W, H, WHITENESS);
        MoveToEx(dc, 2, 2, NULL);
        ExtTextOutW(dc, 0, 0, 0, NULL, q[i].text, n, NULL);
        GetCurrentPositionEx(dc, &at);
        printf(", ExtTextOut %ld ", at.x - 2 - sum);
        PatBlt(dc, 0, 0, W, H, WHITENESS);
        SetTextAlign(dc, TA_LEFT);
        RECT r = {0, 0, 1000, 100};
        DrawTextW(dc, q[i].text, n, &r, DT_CALCRECT | DT_NOPREFIX);
        printf(", DrawText %ld", r.right - sum);
        for (int use = 0; use < 2; use++) {
            int dx[32] = {0};
            GCP_RESULTSW g = {.lStructSize = sizeof g, .lpDx = dx, .nGlyphs = 32};
            DWORD size = GetCharacterPlacementW(dc, q[i].text, n, 0, &g, use ? GCP_USEKERNING : 0);
            printf(", GetCharacterPlacement%s %d", use ? " with GCP_USEKERNING" : "", (int)LOWORD(size) - sum);
        }
        printf(", FLI %lx\n", GetFontLanguageInfo(dc) & (GCP_USEKERNING | GCP_REORDER | GCP_GLYPHSHAPE | GCP_LIGATE));
        // The same text pixel by pixel: the ink with kerning is narrower. Only
        // for our own font, as another font's pixels are the runner's.
        if (i < 6) {
            TextOutW(dc, 2, 2, q[i].text, n);
            printf("  TextOut ");
            ink();
            // Drawn one character at a time by the widths.
            for (int k = 0, x = 2; k < n; k++) {
                int w = 0;
                GetCharWidth32W(dc, q[i].text[k], q[i].text[k], &w);
                SetBkMode(dc, TRANSPARENT);
                TextOutW(dc, x, 2, q[i].text + k, 1);
                SetBkMode(dc, OPAQUE);
                x += w;
            }
            printf("; one by one ");
            ink();
            printf("\n");
        }
        SelectObject(dc, GetStockObject(SYSTEM_FONT));
        DeleteObject(f);
    }
    font("Minwine Kern", -16);
    KERNINGPAIR pairs[16];
    PL("GetKerningPairsW without a buffer", GetKerningPairsW(dc, 0, NULL));
    for (int n = 0; n <= 5; n++) {
        memset(pairs, 0, sizeof pairs);
        printf("a buffer of %d: ", n);
        P("GetKerningPairsW", GetKerningPairsW(dc, n, pairs));
        for (int k = 0; k < 5; k++)
            printf(" (%x,%x) %d", pairs[k].wFirst, pairs[k].wSecond, pairs[k].iKernAmount);
        printf("\n");
    }
    PL("GetKerningPairsA without a buffer", GetKerningPairsA(dc, 0, NULL));
}

static void widths(void) {
    F(BOOL APIENTRY, GetCharWidthInfo, (HDC, int *));
    dc = surface();
    add_fonts();
    for (int scale = 0; scale < 4; scale++) {
        font("Minwine Kern", scale == 3 ? -17 : -16);
        if (scale == 1 || scale == 2) {
            XFORM x = {scale == 1 ? 2.5f : 0.4f, 0, 0, scale == 1 ? 2.5f : 0.4f, 0, 0};
            SetGraphicsMode(dc, GM_ADVANCED);
            SetWorldTransform(dc, &x);
        } else {
            ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
            SetGraphicsMode(dc, GM_COMPATIBLE);
        }
        printf("height %d, scale %s\n", scale == 3 ? 17 : 16, scale == 1 ? "2.5" : scale == 2 ? "0.4" : "1");
        static const UINT chars[] = {'A', 'B', ' ', 0x416, 'Z', 0x4E00};
        for (int i = 0; i < COUNT(chars); i++) {
            UINT c = chars[i];
            int w = -1, w16 = -1, wi = -1;
            float f = -1, fa = -1;
            ABC abc = {-1, 0, -1};
            ABCFLOAT af = {-1, -1, -1};
            WORD glyph = 0;
            WCHAR text = (WCHAR)c;
            GetGlyphIndicesW(dc, &text, 1, &glyph, 0);
            GetCharWidth32W(dc, c, c, &w);
            GetCharWidthW(dc, c, c, &w16);
            GetCharWidthI(dc, glyph, 1, NULL, &wi);
            GetCharWidthFloatW(dc, c, c, &f);
            if (c < 0x100)
                GetCharWidthFloatA(dc, c, c, &fa);
            BOOL ok = GetCharABCWidthsW(dc, c, c, &abc);
            GetCharABCWidthsFloatW(dc, c, c, &af);
            printf("  %x glyph %x: width %d %d %d, float %.5f %.5f, ABC %d %d %u %d, float %.5f %.5f %.5f\n", c, glyph, w, w16, wi, f, fa, ok, abc.abcA, abc.abcB, abc.abcC, af.abcfA, af.abcfB, af.abcfC);
        }
        SIZE s = {0};
        GetTextExtentPoint32W(dc, L"BB", 2, &s);
        printf("  extent of BB %ld by %ld\n", s.cx, s.cy);
    }
    ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
    SetGraphicsMode(dc, GM_COMPATIBLE);
    font("Minwine Kern", -16);
    static const struct {
        UINT a, b;
    } ranges[] = {{'B', 'A'}, {0xFFFF, 0xFFFF}, {0xFFFF, 0x10000}, {0x10041, 0x10041}, {0x141, 0x141}, {0xFF, 0x100}};
    for (int i = 0; i < COUNT(ranges); i++) {
        int w[4] = {-7, -7, -7, -7};
        float f[4] = {-7, -7, -7, -7};
        ABC abc[4];
        ABCFLOAT af[4];
        printf("%x to %x: ", ranges[i].a, ranges[i].b);
        P("GetCharWidth32W", GetCharWidth32W(dc, ranges[i].a, ranges[i].b, w));
        printf(" %d, ", w[0]);
        w[0] = -7;
        P("GetCharWidth32A", GetCharWidth32A(dc, ranges[i].a, ranges[i].b, w));
        printf(" %d, ", w[0]);
        P("GetCharWidthFloatW", GetCharWidthFloatW(dc, ranges[i].a, ranges[i].b, f));
        printf(" %.4f, ", f[0]);
        P("GetCharABCWidthsW", GetCharABCWidthsW(dc, ranges[i].a, ranges[i].b, abc));
        printf(", ");
        P("GetCharABCWidthsA", GetCharABCWidthsA(dc, ranges[i].a, ranges[i].b, abc));
        printf(", ");
        PL("GetCharABCWidthsFloatW", GetCharABCWidthsFloatW(dc, ranges[i].a, ranges[i].b, af));
    }
    int w[4] = {-7, -7, -7, -7};
    P("GetCharWidthI past the last glyph", GetCharWidthI(dc, 5000, 2, NULL, w));
    printf(" %d %d\n", w[0], w[1]);
    if (HAS(GetModuleHandleA("gdi32.dll"), GetCharWidthInfo)) {
        int info[8] = {-7, -7, -7, -7, -7, -7, -7, -7};
        P("GetCharWidthInfo", pGetCharWidthInfo(dc, info));
        for (int i = 0; i < 8; i++)
            printf(" %d", info[i]);
        printf("\n");
    }
    SelectObject(dc, GetStockObject(SYSTEM_FONT));
    float f = -7;
    int i = -7;
    GetCharWidth32W(dc, 'A', 'A', &i);
    GetCharWidthFloatW(dc, 'A', 'A', &f);
    ABC abc;
    printf("a bitmap font: the float width is the width %d, ", f == (float)i);
    PL("a sixteenth of it", f == i / 16.0f);
    PL("GetCharABCWidthsW of a bitmap font", GetCharABCWidthsW(dc, 'A', 'A', &abc));
}

static void spacing(void) {
    dc = surface();
    add_fonts();
    font("Minwine Kern", -16);
    static const int extras[] = {0, 3, -1, -3, -20};
    static const WCHAR *const texts[] = {L"BB", L"B B B", L"", L"B"};
    for (int i = 0; i < COUNT(extras); i++)
        for (int t = 0; t < COUNT(texts); t++) {
            int n = lstrlenW(texts[t]), ends[8] = {0}, fit = -7;
            SIZE s = {-7, -7}, e = {-7, -7};
            SetTextCharacterExtra(dc, extras[i]);
            BOOL ok = GetTextExtentPoint32W(dc, texts[t], n, &s);
            GetTextExtentExPointW(dc, texts[t], n, 25, &fit, ends, &e);
            printf("extra %d, ", extras[i]);
            put_w(texts[t], n);
            printf(": %d %ld by %ld; within 25: %d fit, %ld, ends %d %d %d %d %d", ok, s.cx, s.cy, fit, e.cx, ends[0], ends[1], ends[2], ends[3], ends[4]);
            static const INT dx[8] = {12, 12, 12, 12, 12, 12, 12, 12};
            SetTextAlign(dc, TA_UPDATECP);
            for (int with = 0; with < 2; with++) {
                POINT p = {0};
                MoveToEx(dc, 2, 2, NULL);
                ExtTextOutW(dc, 0, 0, 0, NULL, texts[t], n, with ? dx : NULL);
                GetCurrentPositionEx(dc, &p);
                printf(", drawn%s %ld ", with ? " by 12 each" : "", p.x - 2);
                ink();
            }
            SetTextAlign(dc, TA_LEFT);
            printf("\n");
        }
    SetTextCharacterExtra(dc, 0);
    static const struct {
        int extra, count;
    } just[] = {{10, 3}, {2, 3}, {-3, 2}, {7, 0}, {0, 3}};
    for (int i = 0; i < COUNT(just); i++) {
        printf("justification %d over %d (%d):", just[i].extra, just[i].count, SetTextJustification(dc, just[i].extra, just[i].count));
        for (int k = 0; k < 5; k++) {
            SIZE s = {0}, again = {0};
            GetTextExtentPoint32W(dc, L"B B", 3, &s);
            GetTextExtentPoint32W(dc, L"B B", 3, &again);
            POINT p = {0};
            SetTextAlign(dc, TA_UPDATECP);
            MoveToEx(dc, 2, 2, NULL);
            TextOutW(dc, 0, 0, L"B B", 3);
            GetCurrentPositionEx(dc, &p);
            SetTextAlign(dc, TA_LEFT);
            printf(" %ld %ld drawn %ld;", s.cx, again.cx, p.x - 2);
        }
        int saved = SaveDC(dc);
        SetTextJustification(dc, 9, 1);
        RestoreDC(dc, saved);
        SIZE s = {0};
        GetTextExtentPoint32W(dc, L"B B B B", 7, &s);
        printf(" three breaks %ld", s.cx);
        int ends[8] = {0}, fit;
        GetTextExtentExPointW(dc, L"B B B B", 7, 1000, &fit, ends, &s);
        printf(", ends %d %d %d %d %d %d %d\n", ends[0], ends[1], ends[2], ends[3], ends[4], ends[5], ends[6]);
    }
    SetTextJustification(dc, 0, 0);
}

// ---------------------------------------------------------------- transforms

static void transforms(void) {
    typedef BOOL(APIENTRY * T)(HDC, DWORD, XFORM *);
    T get = (T)(void *)GetProcAddress(GetModuleHandleA("gdi32.dll"), "GetTransform");
    dc = surface();
    if (!get) {
        missing("GetTransform");
        return;
    }
    XFORM world = {2, 0.5f, 0.25f, 4, 10, 20};
    SetGraphicsMode(dc, GM_ADVANCED);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 10, 10, NULL);
    SetViewportExtEx(dc, 30, 50, NULL);
    SetWindowOrgEx(dc, 3, 4, NULL);
    SetViewportOrgEx(dc, 7, 9, NULL);
    SetWorldTransform(dc, &world);
    int known = 0;
    for (DWORD k = 0; k < 0x10000; k++) {
        XFORM x;
        memset(&x, 0xEE, sizeof x);
        BOOL ok = 0;
        GUARD(ok = get(dc, k, &x));
        if (raised) {
            printf("%lx: exception %lx\n", k, raised);
            break;
        }
        if (ok && known++ < 60)
            printf("%lx: %d %.4f %.4f %.4f %.4f %.4f %.4f\n", k, ok, x.eM11, x.eM12, x.eM21, x.eM22, x.eDx, x.eDy);
    }
    printf("selectors below 10000 that succeed: %d\n", known);
    XFORM x;
    PL("GetTransform of 0", get(dc, 0, &x));
    PL("GetTransform without a DC", get(NULL, 0x203, &x));
    PL("ModifyWorldTransform, mode 0", ModifyWorldTransform(dc, &world, 0));
    PL("ModifyWorldTransform, mode 4", ModifyWorldTransform(dc, &world, 4));
    PL("ModifyWorldTransform, mode 5", ModifyWorldTransform(dc, &world, 5));
    XFORM none = {0, 0, 0, 0, 1, 1}, big = {1e10f, 0, 0, 1e10f, 0, 0};
    PL("SetWorldTransform that has no inverse", SetWorldTransform(dc, &none));
    PL("ModifyWorldTransform to one", ModifyWorldTransform(dc, &none, MWT_LEFTMULTIPLY));
    SetWorldTransform(dc, &big);
    POINT p = {1, 1};
    P("LPtoDP out of range", LPtoDP(dc, &p, 1));
    printf(" %ld %ld\n", p.x, p.y);
    ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
    SetGraphicsMode(dc, GM_COMPATIBLE);
    PL("SetWorldTransform in GM_COMPATIBLE", SetWorldTransform(dc, &world));
    PL("ModifyWorldTransform in GM_COMPATIBLE", ModifyWorldTransform(dc, &world, MWT_LEFTMULTIPLY));
}

// ---------------------------------------------------------------- paths

static void put_path(const char *name) {
    static POINT p[2000];
    static BYTE t[2000];
    int n = GetPath(dc, p, t, 2000);
    printf("%s: %d points", name, n);
    for (int i = 0; i < n && i < 60; i++)
        printf(" %c%s%ld,%ld", (t[i] & 6) == PT_MOVETO ? 'M' : (t[i] & 6) == PT_LINETO ? 'L' : 'B', t[i] & 1 ? "z" : "", p[i].x, p[i].y);
    printf("\n");
}

static void paths(void) {
    dc = surface();
    add_fonts();
    static const char *const names[] = {"Rectangle", "Rectangle backwards", "Ellipse", "RoundRect", "Arc", "ArcTo", "Pie", "Chord", "AngleArc", "PolyBezierTo", "Arc clockwise", "Arc from its start to its start"};
    for (int i = 0; i < COUNT(names); i++) {
        BeginPath(dc);
        MoveToEx(dc, 1, 2, NULL);
        switch (i) {
        case 0: Rectangle(dc, 10, 20, 50, 40); break;
        case 1: Rectangle(dc, 50, 40, 10, 20); break;
        case 2: Ellipse(dc, 10, 20, 50, 40); break;
        case 3: RoundRect(dc, 10, 20, 50, 40, 8, 6); break;
        case 4: Arc(dc, 10, 20, 50, 40, 50, 30, 10, 35); break;
        case 5: ArcTo(dc, 10, 20, 50, 40, 50, 30, 10, 35); break;
        case 6: Pie(dc, 10, 20, 50, 40, 50, 30, 10, 35); break;
        case 7: Chord(dc, 10, 20, 50, 40, 50, 30, 10, 35); break;
        case 8: AngleArc(dc, 30, 30, 15, 30, 200); break;
        case 9: PolyBezierTo(dc, (POINT[]){{5, 6}, {7, 8}, {9, 10}}, 3); break;
        case 10: SetArcDirection(dc, AD_CLOCKWISE); Arc(dc, 10, 20, 50, 40, 50, 30, 10, 35); SetArcDirection(dc, AD_COUNTERCLOCKWISE); break;
        case 11: Arc(dc, 10, 20, 50, 40, 50, 30, 50, 30); break;
        }
        EndPath(dc);
        put_path(names[i]);
        if (i == 2) {
            FlattenPath(dc);
            put_path("  flattened");
        }
    }
    font("Minwine Kern", -16);
    for (int mode = 0; mode < 5; mode++) {
        RECT r = {0, 0, 60, 30};
        SetBkMode(dc, mode ? OPAQUE : TRANSPARENT);
        BeginPath(dc);
        if (mode < 2)
            TextOutW(dc, 5, 5, L"AB", 2);
        else if (mode < 4)
            ExtTextOutW(dc, 5, 5, mode == 2 ? ETO_OPAQUE : ETO_CLIPPED, &r, L"A", 1, NULL);
        else {
            LOGFONTA f = {.lfHeight = -16, .lfUnderline = 1, .lfStrikeOut = 1, .lfFaceName = "Minwine Kern", .lfCharSet = DEFAULT_CHARSET};
            SelectObject(dc, CreateFontIndirectA(&f));
            SetBkMode(dc, TRANSPARENT);
            TextOutW(dc, 5, 5, L"AB", 2);
        }
        EndPath(dc);
        static const char *const modes[] = {"text", "text, OPAQUE", "text with ETO_OPAQUE", "text with ETO_CLIPPED", "underlined and struck out"};
        put_path(modes[mode]);
    }
    // Widening.
    static const int pens[] = {1, 0, 5};
    for (int i = 0; i < 3; i++) {
        HGDIOBJ old = SelectObject(dc, CreatePen(PS_SOLID, pens[i], 0));
        BeginPath(dc);
        MoveToEx(dc, 10, 10, NULL);
        LineTo(dc, 40, 10);
        EndPath(dc);
        printf("a pen of %d: ", pens[i]);
        PL("WidenPath", WidenPath(dc));
        put_path("  widened");
        DeleteObject(SelectObject(dc, old));
    }
    LOGBRUSH lb = {BS_SOLID, 0, 0};
    HGDIOBJ old = SelectObject(dc, ExtCreatePen(PS_GEOMETRIC | PS_ENDCAP_FLAT | PS_JOIN_MITER, 4, &lb, 0, NULL));
    BeginPath(dc);
    Rectangle(dc, 10, 10, 30, 30);
    EndPath(dc);
    PL("WidenPath of a rectangle, a geometric pen of 4", WidenPath(dc));
    put_path("  widened");
    SelectObject(dc, old);
    // Errors without a path, and an empty one.
    AbortPath(dc);
    PL("no path: EndPath", EndPath(dc));
    PL("no path: GetPath", GetPath(dc, NULL, NULL, 0));
    PL("no path: FlattenPath", FlattenPath(dc));
    PL("no path: WidenPath", WidenPath(dc));
    PL("no path: StrokePath", StrokePath(dc));
    PL("no path: FillPath", FillPath(dc));
    PL("no path: CloseFigure", CloseFigure(dc));
    PL("no path: SelectClipPath", SelectClipPath(dc, RGN_COPY));
    NL("no path: PathToRegion", PathToRegion(dc));
    for (int k = 0; k < 3; k++) {
        static const char *const what[] = {"an empty path: ", "a path of one MoveTo: ", "a path of one line: "};
        BeginPath(dc);
        if (k)
            MoveToEx(dc, 5, 5, NULL);
        if (k == 2)
            LineTo(dc, 9, 5);
        EndPath(dc);
        printf("%s", what[k]);
        P("GetPath", GetPath(dc, NULL, NULL, 0));
        HRGN r = NULL;
        printf(", ");
        P("PathToRegion", (r = PathToRegion(dc)) != NULL);
        RECT b = {-7, -7, -7, -7};
        printf(" box %d", r ? GetRgnBox(r, &b) : -1);
        BeginPath(dc);
        if (k)
            MoveToEx(dc, 5, 5, NULL);
        if (k == 2)
            LineTo(dc, 9, 5);
        EndPath(dc);
        printf(", ");
        P("SelectClipPath", SelectClipPath(dc, RGN_COPY));
        printf(", clip %d\n", GetClipBox(dc, &b));
        SelectClipRgn(dc, NULL);
        AbortPath(dc);
    }
    PL("BeginPath twice", (BeginPath(dc), BeginPath(dc)));
    PL("GetPath while it is open", GetPath(dc, NULL, NULL, 0));
}

// ---------------------------------------------------------------- regions

static void put_region(const char *name, HRGN r) {
    union {
        RGNDATA d;
        BYTE raw[4096];
    } u;
    if (!r) {
        printf("%s: none\n", name);
        return;
    }
    DWORD n = GetRegionData(r, sizeof u, &u.d);
    printf("%s: %lu bytes, %lu rectangles:", name, n, n ? u.d.rdh.nCount : 0);
    for (DWORD i = 0; n && i < u.d.rdh.nCount && i < 40; i++) {
        RECT *q = (RECT *)u.d.Buffer + i;
        printf(" %ld,%ld,%ld,%ld", q->left, q->top, q->right, q->bottom);
    }
    printf("\n");
}

static void regions(void) {
    dc = surface();
    put_region("ellipse 10 by 10", CreateEllipticRgn(0, 0, 10, 10));
    put_region("ellipse 11 by 7", CreateEllipticRgn(0, 0, 11, 7));
    put_region("ellipse 3 by 3", CreateEllipticRgn(0, 0, 3, 3));
    put_region("ellipse 1 by 1", CreateEllipticRgn(0, 0, 1, 1));
    put_region("ellipse 20 by 12", CreateEllipticRgn(0, 0, 20, 12));
    put_region("ellipse backwards", CreateEllipticRgn(10, 10, 0, 0));
    put_region("round rectangle 20 by 12, 8 by 6", CreateRoundRectRgn(0, 0, 20, 12, 8, 6));
    put_region("round rectangle 10 by 10, all of it", CreateRoundRectRgn(0, 0, 10, 10, 10, 10));
    put_region("round rectangle 10 by 10, more", CreateRoundRectRgn(0, 0, 10, 10, 30, 30));
    put_region("rectangle backwards", CreateRectRgn(9, 8, 2, 1));
    POINT star[] = {{10, 0}, {16, 19}, {0, 7}, {20, 7}, {4, 19}}, tri[] = {{0, 0}, {9, 4}, {2, 9}};
    put_region("star, alternate", CreatePolygonRgn(star, 5, ALTERNATE));
    put_region("star, winding", CreatePolygonRgn(star, 5, WINDING));
    put_region("triangle", CreatePolygonRgn(tri, 3, WINDING));
    PL("CreatePolygonRgn, mode 0", CreatePolygonRgn(tri, 3, 0) != NULL);
    PL("CreatePolygonRgn, mode 3", CreatePolygonRgn(tri, 3, 3) != NULL);
    PL("CreatePolygonRgn of a point", CreatePolygonRgn(tri, 1, 1) != NULL);
    PL("CreatePolygonRgn of two", CreatePolygonRgn(tri, 2, 1) != NULL);
    HRGN r = CreateRectRgn(0, 0, 10, 10);
    RECT none = {5, 5, 5, 5}, back = {8, 8, 2, 2}, touching = {10, 0, 20, 10};
    PL("RectInRegion of an empty rectangle", RectInRegion(r, &none));
    PL("RectInRegion of one backwards", RectInRegion(r, &back));
    PL("RectInRegion of one that touches", RectInRegion(r, &touching));
    HRGN gone = CreateRectRgn(0, 0, 1, 1);
    PL("GetRandomRgn, clip, none", GetRandomRgn(dc, gone, 1));
    PL("OffsetClipRgn without one", OffsetClipRgn(dc, 1, 1));
    PL("GetRandomRgn, clip, after that", GetRandomRgn(dc, gone, 1));
    put_region("  it", gone);
    PL("ExcludeClipRect", ExcludeClipRect(dc, 2, 2, 4, 4));
    PL("ExtSelectClipRgn, RGN_AND of NULL", ExtSelectClipRgn(dc, NULL, RGN_AND));
    PL("ExtSelectClipRgn, mode 9", ExtSelectClipRgn(dc, r, 9));
    for (int i = -1; i <= 6; i++) {
        SetRectRgn(gone, 0, 0, 1, 1);
        printf("index %d: ", i);
        P("GetRandomRgn", GetRandomRgn(dc, gone, i));
        RECT b = {0};
        printf(" box %d", GetRgnBox(gone, &b));
        printf(" %ld,%ld,%ld,%ld\n", b.left, b.top, b.right, b.bottom);
    }
    SelectClipRgn(dc, NULL);
    // Wrong handles and sizes.
    HBRUSH brush = CreateSolidBrush(0);
    PL("GetRgnBox of a brush", GetRgnBox((HRGN)brush, &none));
    PL("GetRgnBox of NULL", GetRgnBox(NULL, &none));
    PL("CombineRgn with a brush", CombineRgn(r, r, (HRGN)brush, RGN_OR));
    PL("CombineRgn, mode 9", CombineRgn(r, r, gone, 9));
    PL("CombineRgn, mode 0", CombineRgn(r, r, gone, 0));
    PL("PtInRegion of a brush", PtInRegion((HRGN)brush, 1, 1));
    PL("EqualRgn with a brush", EqualRgn(r, (HRGN)brush));
    PL("SelectClipRgn of a brush", SelectClipRgn(dc, (HRGN)brush));
    PL("SetPolyFillMode 0", SetPolyFillMode(dc, 0));
    PL("GetRegionData, room 4", GetRegionData(r, 4, (RGNDATA *)star));
    PL("GetRegionData, bad pointer", GetRegionData(r, 4096, (RGNDATA *)8));
    struct {
        RGNDATAHEADER h;
        RECT r[2];
    } d = {{sizeof(RGNDATAHEADER), RDH_RECTANGLES, 2, 32, {0, 0, 9, 9}}, {{0, 0, 3, 3}, {5, 5, 9, 9}}};
    put_region("ExtCreateRegion", ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d));
    PL("ExtCreateRegion, one byte short", ExtCreateRegion(NULL, sizeof d - 1, (RGNDATA *)&d) != NULL);
    PL("ExtCreateRegion, only a header's bytes", ExtCreateRegion(NULL, sizeof d.h, (RGNDATA *)&d) != NULL);
    PL("ExtCreateRegion, no bytes", ExtCreateRegion(NULL, 0, (RGNDATA *)&d) != NULL);
    d.h.nRgnSize = 0;
    PL("ExtCreateRegion, nRgnSize 0", ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d) != NULL);
    d.h.iType = 7;
    PL("ExtCreateRegion, type 7", ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d) != NULL);
    d.h.iType = RDH_RECTANGLES;
    d.h.dwSize = 31;
    PL("ExtCreateRegion, header of 31", ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d) != NULL);
    d.h.dwSize = sizeof d.h;
    d.r[1] = (RECT){2, 2, 6, 6};
    put_region("ExtCreateRegion of two that overlap", ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d));
    d.r[1] = (RECT){9, 9, 5, 5};
    put_region("ExtCreateRegion of one backwards", ExtCreateRegion(NULL, sizeof d, (RGNDATA *)&d));
    PL("ExtCreateRegion of a bad pointer", ExtCreateRegion(NULL, 64, (RGNDATA *)8) != NULL);
}

// ---------------------------------------------------------------- curves

static void curves(void) {
    dc = surface();
    POINT p[4] = {{5, 5}, {20, 5}, {20, 15}, {30, 25}}, at;
    static const struct {
        const char *name;
        int n;
        BYTE t[4];
    } q[] = {{"closed", 3, {PT_MOVETO, PT_LINETO, PT_LINETO | PT_CLOSEFIGURE}}, {"open", 3, {PT_MOVETO, PT_LINETO, PT_LINETO}}, {"closed, then a line", 4, {PT_MOVETO, PT_LINETO, PT_LINETO | PT_CLOSEFIGURE, PT_LINETO}},
             {"a wrong type", 3, {PT_MOVETO, 0, PT_LINETO}}, {"half a curve", 3, {PT_MOVETO, PT_BEZIERTO, PT_BEZIERTO}}, {"starting with a line", 2, {PT_LINETO, PT_LINETO}}};
    for (int i = 0; i < COUNT(q); i++) {
        MoveToEx(dc, 1, 1, NULL);
        printf("PolyDraw, %s: ", q[i].name);
        P("returns", PolyDraw(dc, p, q[i].t, q[i].n));
        GetCurrentPositionEx(dc, &at);
        printf(", at %ld,%ld\n", at.x, at.y);
        MoveToEx(dc, 1, 1, NULL);
        BeginPath(dc);
        PolyDraw(dc, p, q[i].t, q[i].n);
        EndPath(dc);
        GetCurrentPositionEx(dc, &at);
        printf("  in a path at %ld,%ld ", at.x, at.y);
        put_path("");
    }
    PatBlt(dc, 0, 0, W, H, WHITENESS);
    // A quarter of a circle about 30, 30: in which quadrant is its ink?
    for (int k = 0; k < 16; k++) {
        XFORM mirror = {k & 4 ? -1 : 1, 0, 0, 1, k & 4 ? 60 : 0, 0};
        SetGraphicsMode(dc, k & 1 ? GM_ADVANCED : GM_COMPATIBLE);
        SetArcDirection(dc, k & 2 ? AD_CLOCKWISE : AD_COUNTERCLOCKWISE);
        if (k & 1)
            SetWorldTransform(dc, &mirror);
        else if (k & 4)
            continue;
        if (k & 8) {
            SetMapMode(dc, MM_ANISOTROPIC);
            SetWindowExtEx(dc, 1, 1, NULL);
            SetViewportExtEx(dc, 1, -1, NULL);
            SetViewportOrgEx(dc, 0, 60, NULL);
        }
        Arc(dc, 10, 10, 51, 51, 51, 30, 30, 10);
        int q4[4] = {0};
        GdiFlush();
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++)
                if (!(bits[y * W + x] & 0xFFFFFF) && x != 30 && y != 30)
                    q4[(y > 30) * 2 + (x > 30)]++;
        printf("%s, %s%s%s: ink above left %d, above right %d, below left %d, below right %d\n", k & 1 ? "GM_ADVANCED" : "GM_COMPATIBLE", k & 2 ? "clockwise" : "counterclockwise", k & 4 ? ", mirrored by the world" : "",
               k & 8 ? ", y up" : "", q4[0], q4[1], q4[2], q4[3]);
        if (k & 1)
            ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
        SetMapMode(dc, MM_TEXT);
        SetViewportOrgEx(dc, 0, 0, NULL);
        PatBlt(dc, 0, 0, W, H, WHITENESS);
    }
    // The pixels of small shapes.
    SetGraphicsMode(dc, GM_COMPATIBLE);
    SetArcDirection(dc, AD_COUNTERCLOCKWISE);
    SelectObject(dc, GetStockObject(GRAY_BRUSH));
    for (int k = 0; k < 4; k++) {
        k == 0 ? Ellipse(dc, 0, 0, 12, 8) : k == 1 ? RoundRect(dc, 0, 0, 12, 8, 6, 6) : k == 2 ? Pie(dc, 0, 0, 12, 12, 12, 6, 6, 0) : Chord(dc, 0, 0, 12, 12, 12, 6, 6, 0);
        GdiFlush();
        printf("%s:", k == 0 ? "Ellipse 12 by 8" : k == 1 ? "RoundRect 12 by 8" : k == 2 ? "Pie 12 by 12" : "Chord 12 by 12");
        for (int y = 0; y < 12; y++) {
            printf(" ");
            for (int x = 0; x < 12; x++)
                printf("%c", (bits[y * W + x] & 0xFF) == 0xFF ? '.' : (bits[y * W + x] & 0xFF) ? 'o' : '#');
        }
        printf("\n");
        PatBlt(dc, 0, 0, W, H, WHITENESS);
    }
}

// ---------------------------------------------------------------- blits

static void row(const char *name, int y, int n) {
    GdiFlush();
    printf("%s:", name);
    for (int x = 0; x < n; x++)
        printf(" %lx", bits[y * W + x] & 0xFFFFFF);
    printf("\n");
}
static void ramp(void) {
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            bits[y * W + x] = x < 16 ? (DWORD)(16 * y + x + 1) : 0xFFFFFF;
}

static void blits(void) {
    dc = surface();
    // 1 where the column is even, 8 wide.
    static const WORD even[4] = {0x00AA, 0x00AA, 0x00AA, 0x00AA}, first[4] = {0x0080, 0x0080, 0x0080, 0x0080};
    HBITMAP m8 = CreateBitmap(8, 4, 1, 1, even), m3 = CreateBitmap(3, 2, 1, 1, first);
    GdiFlush();
    ramp();
    PL("MaskBlt onto itself, one to the right, SRCCOPY else SRCINVERT", MaskBlt(dc, 1, 0, 8, 1, dc, 0, 0, m8, 0, 0, MAKEROP4(SRCCOPY, SRCINVERT)));
    row("  row", 0, 12);
    ramp();
    PL("MaskBlt, xMask 1", MaskBlt(dc, 20, 0, 6, 1, dc, 0, 0, m8, 1, 0, MAKEROP4(SRCCOPY, 0x00AA0029)));
    row("  row", 0, 28);
    ramp();
    PL("MaskBlt, a mask too small", MaskBlt(dc, 20, 0, 6, 1, dc, 0, 0, m3, 0, 0, MAKEROP4(SRCCOPY, 0x00AA0029)));
    row("  row", 0, 28);
    ramp();
    PL("MaskBlt without a mask", MaskBlt(dc, 20, 0, 4, 1, dc, 0, 0, NULL, 0, 0, MAKEROP4(SRCCOPY, BLACKNESS)));
    row("  row", 0, 26);
    POINT to[3] = {{20, 0}, {28, 0}, {20, 4}};
    for (int x = 0; x < 3; x++) {
        ramp();
        printf("PlgBlt, a mask of 3 whose first column is set, xMask %d: ", x);
        PL("returns", PlgBlt(dc, to, dc, 0, 0, 8, 4, m3, x, 0));
        row("  row", 0, 30);
    }
    POINT skew[3] = {{22, 0}, {30, 0}, {20, 4}}, turned[3] = {{28, 0}, {20, 0}, {28, 4}}, larger[3] = {{20, 0}, {32, 0}, {20, 6}};
    ramp();
    PlgBlt(dc, skew, dc, 0, 0, 8, 4, NULL, 0, 0);
    for (int y = 0; y < 4; y++)
        row("  skewed", y, 34);
    ramp();
    PlgBlt(dc, turned, dc, 0, 0, 8, 4, NULL, 0, 0);
    row("  mirrored", 0, 30);
    ramp();
    PlgBlt(dc, larger, dc, 0, 0, 8, 4, NULL, 0, 0);
    row("  8 to 12", 0, 34);
    ramp();
    StretchBlt(dc, 20, 0, -8, 1, dc, 0, 0, 8, 1, SRCCOPY);
    row("  StretchBlt mirrored", 0, 24);
}

// ---------------------------------------------------------------- objects

static int CALLBACK count_object(void *o, LPARAM n) {
    (void)o;
    ++*(int *)n;
    return 1;
}

static void objects(void) {
    dc = surface();
    COLORADJUSTMENT ca;
    memset(&ca, 0xEE, sizeof ca);
    P("GetColorAdjustment", GetColorAdjustment(dc, &ca));
    printf(" size %u flags %u illuminant %u gamma %u %u %u black %u white %u\n", ca.caSize, ca.caFlags, ca.caIlluminantIndex, ca.caRedGamma, ca.caGreenGamma, ca.caBlueGamma, ca.caReferenceBlack, ca.caReferenceWhite);
    PL("UpdateColors", UpdateColors(dc));
    SIZE s = {-7, -7};
    P("GetAspectRatioFilterEx", GetAspectRatioFilterEx(dc, &s));
    printf(" %ld,%ld\n", s.cx, s.cy);
    int n = 0;
    P("EnumObjects of pens", EnumObjects(dc, OBJ_PEN, count_object, (LPARAM)&n));
    printf(" any called %d\n", n != 0);
    n = 0;
    P("EnumObjects of brushes", EnumObjects(dc, OBJ_BRUSH, count_object, (LPARAM)&n));
    printf(" any called %d\n", n != 0);
    // Bounds.
    RECT b = {-7, -7, -7, -7};
    PL("SetBoundsRect, enable", SetBoundsRect(dc, NULL, DCB_ENABLE | DCB_RESET));
    P("GetBoundsRect, nothing drawn", GetBoundsRect(dc, &b, 0));
    printf(" %ld,%ld,%ld,%ld\n", b.left, b.top, b.right, b.bottom);
    for (int k = 0; k < 5; k++) {
        static const char *const what[] = {"a line 5,5 to 20,9", "a rectangle 5,5,20,9", "an ellipse 5,5,20,9", "PatBlt 5,5 15 by 4", "a pixel 5,5"};
        k == 0 ? (MoveToEx(dc, 5, 5, NULL), LineTo(dc, 20, 9)) : k == 1 ? Rectangle(dc, 5, 5, 20, 9) : k == 2 ? Ellipse(dc, 5, 5, 20, 9) : k == 3 ? PatBlt(dc, 5, 5, 15, 4, BLACKNESS) : (BOOL)SetPixel(dc, 5, 5, 0);
        printf("%s: ", what[k]);
        P("GetBoundsRect", GetBoundsRect(dc, &b, DCB_RESET));
        printf(" %ld,%ld,%ld,%ld\n", b.left, b.top, b.right, b.bottom);
    }
    // Brushes of a DIB.
    struct {
        BITMAPINFOHEADER h;
        DWORD c[2 + 8];
    } dib = {{sizeof dib.h, 8, 8, 1, 1, BI_RGB, 0, 0, 0, 0, 0}, {0, 0xFFFFFF}};
    HBRUSH br = CreateDIBPatternBrushPt(&dib, DIB_RGB_COLORS);
    LOGBRUSH lb = {77, 77, 77};
    P("CreateDIBPatternBrushPt", br != NULL);
    printf(", GetObject %d style %u color %lx\n", GetObjectA(br, sizeof lb, &lb), lb.lbStyle, lb.lbColor);
    lb = (LOGBRUSH){BS_DIBPATTERNPT, DIB_RGB_COLORS, (ULONG_PTR)&dib};
    NL("CreateBrushIndirect of BS_DIBPATTERNPT", CreateBrushIndirect(&lb));
    lb = (LOGBRUSH){BS_DIBPATTERN8X8, DIB_RGB_COLORS, (ULONG_PTR)&dib};
    NL("CreateBrushIndirect of BS_DIBPATTERN8X8", CreateBrushIndirect(&lb));
    NL("CreateDIBPatternBrushPt, usage 5", CreateDIBPatternBrushPt(&dib, 5));
    NL("CreateDIBPatternBrushPt of NULL", CreateDIBPatternBrushPt(NULL, 0));
    HBRUSH hatch = CreateHatchBrush(17, 0);
    NL("CreateHatchBrush 17", hatch);
    // Handles that are none.
    PL("DeleteObject of NULL", DeleteObject(NULL));
    PL("DeleteDC of NULL", DeleteDC(NULL));
    PL("Rectangle without a DC", Rectangle(NULL, 0, 0, 1, 1));
    PL("LineTo without a DC", LineTo(NULL, 0, 0));
    PL("PolyDraw without a DC", PolyDraw(NULL, NULL, NULL, 0));
    PL("BeginPath without a DC", BeginPath(NULL));
    PL("GetTextExtentPoint32W without a DC", GetTextExtentPoint32W(NULL, L"a", 1, &s));
    PL("GetCharWidth32W without a DC", GetCharWidth32W(NULL, 65, 65, &n));
    PL("BeginPath of a brush", BeginPath((HDC)hatch));
    PL("StretchBlt without a source", StretchBlt(dc, 0, 0, 1, 1, NULL, 0, 0, 1, 1, SRCCOPY));
    PL("SelectObject of NULL", SelectObject(dc, NULL) != NULL);
    PL("GetTextExtentPoint32W without a size", GetTextExtentPoint32W(dc, L"a", 1, NULL));
    PL("GetTextExtentPoint32W of -1", GetTextExtentPoint32W(dc, L"a", -1, &s));
    HDC ic = CreateICA("DISPLAY", NULL, NULL, NULL);
    PL("GetObjectType of an IC", GetObjectType(ic));
    PL("SetPixel on an IC", SetPixel(ic, 0, 0, 0xFF) != CLR_INVALID);
    PL("PatBlt on an IC", PatBlt(ic, 0, 0, 0, 0, PATCOPY));
    PL("GetSystemPaletteUse", GetSystemPaletteUse(dc));
    PL("GetNearestColor", GetNearestColor(dc, 0x123456));
    LOGPALETTE pal = {0x300, 1, {{1, 2, 3, 0}}};
    HPALETTE hp = CreatePalette(&pal);
    PL("SelectPalette", SelectPalette(dc, hp, FALSE) != NULL);
    PL("RealizePalette", RealizePalette(dc));
    PL("ResizePalette to 0", ResizePalette(hp, 0));
    PL("GetNearestPaletteIndex", GetNearestPaletteIndex(hp, 0x030201));
}

// ---------------------------------------------------------------- fonts

static int CALLBACK count_font(const LOGFONTA *f, const TEXTMETRICA *t, DWORD type, LPARAM n) {
    (void)f, (void)t, (void)type;
    ++*(int *)n;
    return 1;
}
static int enumerated(const char *face) {
    int n = 0;
    LOGFONTA f = {.lfCharSet = DEFAULT_CHARSET};
    strcpy(f.lfFaceName, face);
    EnumFontFamiliesExA(dc, &f, count_font, (LPARAM)&n, 0);
    return n;
}
static void fonts(void) {
    dc = surface();
    char path[MAX_PATH + 32];
    static BYTE file[1 << 20];
    DWORD size = 0, count = 77;
    path_of(path, "minwine-kern.ttf");
    HANDLE h = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(h, file, sizeof file, &size, NULL);
    CloseHandle(h);
    HANDLE added = AddFontMemResourceEx(file, size, NULL, &count);
    printf("AddFontMemResourceEx: %d, %lu fonts, enumerated by name %d\n", added != NULL, count, enumerated("Minwine Kern"));
    font("Minwine Kern", -16);
    PL("GetFontData, the whole size", GetFontData(dc, 0, 0, NULL, 0) == size);
    DWORD kern = 'k' | 'e' << 8 | 'r' << 16 | 'n' << 24, n = GetFontData(dc, kern, 0, NULL, 0);
    static BYTE data[4096];
    printf("kern has %lu bytes\n", n);

    PL("GetFontData, 4 bytes at its end less 2", (int)GetFontData(dc, kern, n - 2, data, 4));
    PL("GetFontData at its end", (int)GetFontData(dc, kern, n, data, 4));
    PL("GetFontData at its end, no buffer", (int)GetFontData(dc, kern, n, NULL, 0));
    PL("GetFontData past its end", (int)GetFontData(dc, kern, n + 5, data, 4));
    PL("GetFontData at 4, no buffer", (int)GetFontData(dc, kern, 4, NULL, 0));
    PL("GetFontData of no table", (int)GetFontData(dc, 0x31313131, 0, data, 4));
    for (int c = 0; c <= 14; c += c < 4 ? 1 : 5) {
        char a[32] = "~~~~~~~~~~~~~~~~";
        WCHAR w[32] = L"~~~~~~~~~~~~~~~~";
        printf("GetTextFace, %d: ", c);
        P("A", GetTextFaceA(dc, c, a));
        put_a(a, 16);
        P(" W", GetTextFaceW(dc, c, w));
        put_w(w, 16);
        printf("\n");
    }
    PL("GetTextFaceA without a buffer", GetTextFaceA(dc, 0, NULL));
    PL("GetTextFaceW without a buffer", GetTextFaceW(dc, 0, NULL));
    // A font that goes while it is selected.
    int before = 0, after = 0;
    char face[64] = "";
    GetCharWidth32W(dc, 0x416, 0x416, &before);
    PL("RemoveFontMemResourceEx of the selected font", RemoveFontMemResourceEx(added));
    GetCharWidth32W(dc, 0x416, 0x416, &after);
    GetTextFaceA(dc, sizeof face, face);
    printf("  its width stays %d, its name stays %d", before == after, !strcmp(face, "Minwine Kern"));
    HGDIOBJ old = SelectObject(dc, GetStockObject(SYSTEM_FONT));
    SelectObject(dc, old);
    GetTextFaceA(dc, sizeof face, face);
    printf(", after it was selected again %d\n", !strcmp(face, "Minwine Kern"));
    PL("RemoveFontMemResourceEx again", RemoveFontMemResourceEx(added));
    PL("AddFontMemResourceEx without a count", AddFontMemResourceEx(file, size, NULL, NULL) != NULL);
    PL("AddFontMemResourceEx of no font", AddFontMemResourceEx(file + 1, 64, NULL, &count) != NULL);
    PL("AddFontResourceExA, private", AddFontResourceExA(path, FR_PRIVATE, 0));
    PL("  again", AddFontResourceExA(path, FR_PRIVATE, 0));
    PL("  enumerated", enumerated("Minwine Kern"));
    PL("AddFontResourceExA, private and not enumerated", AddFontResourceExA(path, FR_PRIVATE | FR_NOT_ENUM, 0));
    PL("RemoveFontResourceExA with other flags", RemoveFontResourceExA(path, 0, 0));
    PL("RemoveFontResourceExA", RemoveFontResourceExA(path, FR_PRIVATE, 0));
    PL("  second", RemoveFontResourceExA(path, FR_PRIVATE, 0));
    PL("  third", RemoveFontResourceExA(path, FR_PRIVATE, 0));
    PL("  not enumerated", RemoveFontResourceExA(path, FR_PRIVATE | FR_NOT_ENUM, 0));
    PL("AddFontResourceExA of a file that is not there", AddFontResourceExA("none.ttf", FR_PRIVATE, 0));
}

static const Section sections[] = {
    {"kerning", kerning, 0, 0}, {"widths", widths, 0, 0}, {"transform", transforms, 0, 0}, {"spacing", spacing, 0, 0}, {"paths", paths, 0, 0},
    {"regions", regions, 0, 0}, {"curves", curves, 0, 0}, {"blits", blits, 0, 0},           {"objects", objects, 0, 0}, {"fonts", fonts, 0, 0},
};

int main(int argc, char **argv) {
    return main_of("m11_waves_gdi", sections, COUNT(sections), argc, argv);
}
