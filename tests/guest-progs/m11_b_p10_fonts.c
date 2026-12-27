// level: crt
// link: gdi32 user32
//
// M11, P10 (D1310): fonts added from files and memory and removed, what a
// font's file holds, the DC's font, widths, kerning, spacing and the ANSI
// forms, on the test fonts of tools/gdi/make_test_fonts.py.
#include "m11_b_p10_font.h"

/// A count that comes without an error code (Learn: "No extended error
/// information is available").
#define COUNT(e) printf("%s = %d\n", #e, (int)(e))

static void files(void) {
    COUNT(AddFontResourceExA("minwine-test.ttf", FR_PRIVATE, 0));
    COUNT(AddFontResourceExW(L".\\minwine-test.ttf", FR_PRIVATE, 0));
    COUNT(there("Minwine Test"));
    COUNT(RemoveFontResourceExA("minwine-pair.ttc", FR_PRIVATE, 0));
    COUNT(RemoveFontResourceExW(L"minwine-test.ttf", FR_PRIVATE, 0));
    COUNT(there("Minwine Test"));
    COUNT(RemoveFontResourceExA("minwine-test.ttf", FR_PRIVATE, 0));
    COUNT(RemoveFontResourceExW(L"minwine-test.ttf", FR_PRIVATE, 0));
    COUNT(AddFontResourceA("minwine-pair.ttc"));
    COUNT(there("Minwine Pair"));
    COUNT(RemoveFontResourceA("minwine-pair.ttc") != 0);
    COUNT(AddFontResourceA("no such file.ttf"));
    COUNT(RemoveFontResourceW(L"no such file.ttf"));
}

static int CALLBACK count(const LOGFONTA *lf, const TEXTMETRICA *tm, DWORD type, LPARAM data) {
    if (!strcmp(lf->lfFaceName, (const char *)data))
        printf("  %s weight %ld type %lu\n", lf->lfFaceName, lf->lfWeight, type);
    return 1;
}

static void memory(void) {
    DWORD size, n = 77;
    BYTE *p = load("minwine-pair.ttc", &size);
    HANDLE h = AddFontMemResourceEx(p, size, NULL, &n);
    printf("AddFontMemResourceEx %d, %lu fonts\n", h != NULL, n);
    CALL(there("Minwine Pair"));
    CALL(RemoveFontMemResourceEx(h));
    HeapFree(GetProcessHeap(), 0, p);
}

static void data(void) {
    DWORD size, pair;
    BYTE *p = load("minwine-test.ttf", &size);
    HeapFree(GetProcessHeap(), 0, load("minwine-pair.ttc", &pair));
    BYTE *got = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size + pair);
    HGDIOBJ was = SelectObject(dc, font("Minwine Test", 400));
    CALL(GetFontData(dc, 0, 0, NULL, 0) == size);
    CALL(GetFontData(dc, 0, 0, got, size + 9) == size && !memcmp(got, p, size));
    CALL(GetFontData(dc, 0, 10, got, 20) == 20 && !memcmp(got, p + 10, 20));
    CALL(GetFontData(dc, TAG('h', 'e', 'a', 'd'), 0, NULL, 0));
    CALL(GetFontData(dc, TAG('h', 'e', 'a', 'd'), 12, got, 4));
    printf("the head table's magic %02x%02x%02x%02x\n", got[0], got[1], got[2], got[3]);
    CALL((int)GetFontData(dc, TAG('n', 'o', 'n', 'e'), 0, NULL, 0));
    CALL((int)GetFontData(dc, TAG('t', 't', 'c', 'f'), 0, NULL, 0));
    union {
        GLYPHSET s;
        BYTE b[256];
    } set;
    memset(&set, 0, sizeof set);
    CALL(GetFontUnicodeRanges(dc, NULL));
    CALL(GetFontUnicodeRanges(dc, &set.s));
    printf("%lu bytes, %lu characters, %lu ranges:", set.s.cbThis, set.s.cGlyphsSupported, set.s.cRanges);
    for (DWORD i = 0; i < set.s.cRanges; i++)
        printf(" %04x+%u", set.s.ranges[i].wcLow, set.s.ranges[i].cGlyphs);
    printf("\n");
    DeleteObject(SelectObject(dc, font("Minwine Pair", 700)));
    CALL(GetFontData(dc, TAG('t', 't', 'c', 'f'), 0, NULL, 0) == pair);
    DeleteObject(SelectObject(dc, was));
}

static void face(void) {
    WCHAR w[32];
    char a[32];
    FONTSIGNATURE fs;
    HGDIOBJ was = SelectObject(dc, font("Minwine Test", 400));
    CALL(GetTextFaceW(dc, 0, NULL));
    CALL(GetTextFaceW(dc, 32, w));
    CALL(GetTextFaceW(dc, 4, w));
    printf("cut to %d,%d,%d,%d\n", w[0], w[1], w[2], w[3]);
    CALL(GetTextFaceA(dc, 0, NULL));
    CALL(GetTextFaceA(dc, 32, a));
    printf("%s\n", a);
    CALL(GetTextFaceA(dc, 4, a));
    printf("%s\n", a);
    COUNT(GetTextFaceA(dc, 1, a));
    CALL(GetTextCharset(dc));
    CALL(GetTextCharsetInfo(dc, &fs, 0));
    printf("Latin 1 %lu, other pages %lx %lx\n", fs.fsCsb[0] & 1, fs.fsCsb[0] & ~1ul, fs.fsCsb[1]);
    CALL(SetMapperFlags(dc, 1));
    CALL(SetMapperFlags(dc, 0));
    CALL(SetMapperFlags(dc, 0));
    DeleteObject(SelectObject(dc, was));
}

static void ansi(void) {
    HGDIOBJ was = SelectObject(dc, font("Minwine Test", 400));
    WORD g[4] = {9, 9, 9, 9};
    CALL(GetGlyphIndicesA(dc, "AZB", 3, g, 0));
    printf("glyphs %u %u %u\n", g[0], g[1], g[2]);
    CALL(GetGlyphIndicesA(dc, "AZB", 3, g, GGI_MARK_NONEXISTING_GLYPHS));
    printf("glyphs %u %u %u\n", g[0], g[1], g[2]);
    // The headers have the name without a letter as a macro.
    DWORD(WINAPI * outline)(HDC, UINT, UINT, GLYPHMETRICS *, DWORD, void *, const MAT2 *) =
        (void *)GetProcAddress(GetModuleHandleA("gdi32"), "GetGlyphOutline");
    GLYPHMETRICS m1, m2;
    MAT2 one = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
    memset(&m1, 0, sizeof m1);
    memset(&m2, 0, sizeof m2);
    // Run 51923981536 gave 368, Wine 11.23 gives 1; Learn says only that it is
    // not GDI_ERROR.
    CALL(outline(dc, 'A', GGO_METRICS, &m1, 0, NULL, &one) != GDI_ERROR);
    GetGlyphOutlineA(dc, 'A', GGO_METRICS, &m2, 0, NULL, &one);
    CALL(m1.gmBlackBoxX > 0 && !memcmp(&m1, &m2, sizeof m1));
    SIZE s, w;
    CALL(GetTextExtentPointA(dc, "ABC", 3, &s));
    GetTextExtentPoint32W(dc, L"ABC", 3, &w);
    CALL(s.cx == w.cx && s.cy == w.cy);
    RECT rc = {0, 0, 12, 20};
    POLYTEXTA t[2] = {{0, 0, 1, "A", 0, {0}, NULL}, {10, 0, 2, "AA", ETO_CLIPPED, rc, NULL}};
    POLYTEXTW u[2] = {{0, 0, 1, L"A", 0, {0}, NULL}, {10, 0, 2, L"AA", ETO_CLIPPED, rc, NULL}};
    clear();
    ExtTextOutW(dc, 0, 0, 0, NULL, L"A", 1, NULL);
    ExtTextOutW(dc, 10, 0, ETO_CLIPPED, &rc, L"AA", 2, NULL);
    DWORD want[W * H];
    memcpy(want, bits, sizeof want);
    printf("something is drawn: %d\n", dark() > 0);
    clear();
    CALL(PolyTextOutA(dc, t, 2));
    CALL(!memcmp(want, bits, sizeof want));
    clear();
    CALL(PolyTextOutW(dc, u, 2));
    CALL(!memcmp(want, bits, sizeof want));
    CALL(PolyTextOutW(dc, u, 0));
    printf("EnumFontsA:\n");
    EnumFontsA(dc, "Minwine Test", (FONTENUMPROCA)count, (LPARAM) "Minwine Test");
    LOGFONTA lf = {0};
    lf.lfCharSet = ANSI_CHARSET;
    strcpy(lf.lfFaceName, "Minwine Pair");
    printf("EnumFontFamiliesExA:\n");
    EnumFontFamiliesExA(dc, &lf, (FONTENUMPROCA)count, (LPARAM) "Minwine Pair", 0);
    lf.lfCharSet = GREEK_CHARSET;
    printf("in Greek:\n");
    EnumFontFamiliesExA(dc, &lf, (FONTENUMPROCA)count, (LPARAM) "Minwine Pair", 0);
    ENUMLOGFONTEXDVW dv;
    memset(&dv, 0, sizeof dv);
    dv.elfEnumLogfontEx.elfLogFont.lfHeight = -16;
    wcscpy(dv.elfEnumLogfontEx.elfLogFont.lfFaceName, L"Minwine Pair");
    HFONT f = CreateFontIndirectExW(&dv);
    char name[32];
    DeleteObject(SelectObject(dc, f));
    GetTextFaceA(dc, 32, name);
    printf("CreateFontIndirectExW: %s\n", name);
    ENUMLOGFONTEXDVA dva;
    memset(&dva, 0, sizeof dva);
    dva.elfEnumLogfontEx.elfLogFont.lfHeight = -16;
    strcpy(dva.elfEnumLogfontEx.elfLogFont.lfFaceName, "Minwine Pair");
    DeleteObject(SelectObject(dc, CreateFontIndirectExA(&dva)));
    GetTextFaceA(dc, 32, name);
    printf("CreateFontIndirectExA: %s\n", name);
    DeleteObject(SelectObject(dc, was));
}

static void show_ints(const char *name, BOOL ok, const int *v, int n) {
    printf("%s: %d", name, ok);
    for (int i = 0; i < n; i++)
        printf(" %d", v[i]);
    printf("\n");
}

static void show_abc(const char *name, BOOL ok, const ABC *v, int n) {
    printf("%s: %d", name, ok);
    for (int i = 0; i < n; i++)
        printf(" %d/%u/%d", v[i].abcA, v[i].abcB, v[i].abcC);
    printf("\n");
}

/// The characters from 'A' to 'C'.
static void widths(const char *name) {
    int v[3];
    ABC abc[3];
    WORD g[3] = {3, 0, 2};
    printf("%s\n", name);
    show_ints("GetCharWidth32W", GetCharWidth32W(dc, 'A', 'C', v), v, 3);
    show_ints("GetCharWidth32A", GetCharWidth32A(dc, 'A', 'C', v), v, 3);
    show_ints("GetCharWidthW", GetCharWidthW(dc, 'A', 'C', v), v, 3);
    show_ints("GetCharWidthA", GetCharWidthA(dc, 'A', 'C', v), v, 3);

    show_ints("GetCharWidthI", GetCharWidthI(dc, 1, 3, NULL, v), v, 3);
    show_ints("GetCharWidthI of an array", GetCharWidthI(dc, 77, 3, g, v), v, 3);
    show_abc("GetCharABCWidthsW", GetCharABCWidthsW(dc, 'A', 'C', abc), abc, 3);
    show_abc("GetCharABCWidthsA", GetCharABCWidthsA(dc, 'A', 'C', abc), abc, 3);
    show_abc("GetCharABCWidthsI", GetCharABCWidthsI(dc, 2, 2, NULL, abc), abc, 2);
    show_abc("GetCharABCWidthsI of an array", GetCharABCWidthsI(dc, 0, 3, g, abc), abc, 3);
}

static void all_widths(void) {

    HGDIOBJ was = SelectObject(dc, font("Minwine Test", 400));
    widths("16 pixels");
    SetTextCharacterExtra(dc, 5);
    widths("with character extra");
    SetTextCharacterExtra(dc, 0);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1, 1, NULL);
    SetViewportExtEx(dc, 4, 4, NULL);
    widths("a unit of four pixels");
    SetMapMode(dc, MM_TEXT);

    DeleteObject(SelectObject(dc, was));
}

/// Wine 11.23 gives the characters that share a glyph one pair, minwine a
/// pair each: U+00A0, the space's glyph, is left out.
static void show_pairs(const KERNINGPAIR *p, DWORD n) {
    for (DWORD i = 0; i < n; i++)
        if (p[i].wFirst != 0xA0)
            printf("  %04x %04x %d\n", p[i].wFirst, p[i].wSecond, p[i].iKernAmount);
}

static void kerning(void) {
    KERNINGPAIR p[16];
    HGDIOBJ was = SelectObject(dc, font("Minwine Kern", 400));
    DWORD n = GetKerningPairsW(dc, 16, p);
    printf("as many as asked for: %d\n", n && n == GetKerningPairsW(dc, 0, NULL));
    show_pairs(p, n);

    // The headers have the name without a letter as a macro.
    DWORD(WINAPI * plain)(HDC, DWORD, KERNINGPAIR *) =
        (void *)GetProcAddress(GetModuleHandleA("gdi32"), "GetKerningPairs");
    n = GetKerningPairsA(dc, 16, p);
    printf("GetKerningPairsA\n");
    show_pairs(p, n);
    printf("GetKerningPairs the same: %d\n", plain(dc, 0, NULL) == n);
    DeleteObject(SelectObject(dc, font("Minwine Test", 400)));
    CALL(GetKerningPairsW(dc, 0, NULL));
    DeleteObject(SelectObject(dc, was));
}

/// Whether the pixel is at least half black. Windows' ClearType leaves a
/// little of a stem's colour in the pixel beside it (run 51923981536).
static BOOL inked(int x, int y) {
    GdiFlush();
    DWORD v = bits[y * W + x];
    return (v & 0xFF) + (v >> 8 & 0xFF) + (v >> 16 & 0xFF) < 3 * 128;
}

/// The extent of "A A" and where the ink of its two As starts. (Not where the
/// last character ends: it does not fit within the 20, and Learn says that
/// only the ends of those that do are filled.)
static void spaced(const char *name) {
    const WCHAR *text = L"A A";
    SIZE s = {-1, -1};
    int dx[3] = {-1, -1, -1}, fit = -1;
    GetTextExtentExPointW(dc, text, 3, 20, &fit, dx, &s);
    clear();
    TextOutW(dc, 0, 0, text, 3);
    printf("%s: %ld by %ld, ends %d %d, %d within 20, ink at", name, s.cx, s.cy, dx[0], dx[1], fit);
    BOOL before = FALSE;
    for (int x = 0; x < W; x++) {
        BOOL ink = FALSE;
        for (int y = 0; y < H; y++)
            ink |= inked(x, y);
        if (ink && !before)
            printf(" %d", x);
        before = ink;
    }
    printf("\n");
}

static void spacing(void) {
    HGDIOBJ was = SelectObject(dc, font("Minwine Test", 400));
    WORD g[3] = {2, 1, 2};
    SIZE s = {-1, -1};
    int dx[3] = {-1, -1, -1}, fit = -1;
    spaced("no spacing");
    CALL(GetTextCharacterExtra(dc));
    CALL(SetTextCharacterExtra(dc, 3));
    CALL(SetTextCharacterExtra(dc, 2));
    CALL(GetTextCharacterExtra(dc));
    spaced("two more after each");
    CALL(SetTextCharacterExtra(dc, 0));
    CALL(SetTextJustification(dc, 4, 1));
    spaced("four more in the space");
    CALL(SetTextJustification(dc, 0, 0));
    spaced("none again");
    printf("no DC: %x %x\n", GetTextCharacterExtra(NULL), SetTextCharacterExtra(NULL, 1));
    CALL(GetTextExtentPointI(dc, g, 3, &s));
    printf("%ld by %ld\n", s.cx, s.cy);
    CALL(GetTextExtentExPointI(dc, g, 3, 15, &fit, dx, &s));
    printf("%ld by %ld, ends %d %d, %d fit\n", s.cx, s.cy, dx[0], dx[1], fit);

    DeleteObject(SelectObject(dc, was));
}

/// The path of "AA": its points. Windows ends each figure with its first point
/// again, Wine 11.23 does not: that point and the types are in
/// m11_b_p10_checks.
static void text_path(void) {
    POINT p[64];
    BYTE t[64];
    HGDIOBJ was = SelectObject(dc, font("Minwine Test", 400));
    SetBkMode(dc, TRANSPARENT);
    clear();
    BeginPath(dc);
    CALL(TextOutW(dc, 1, 2, L"AA", 2));
    EndPath(dc);
    printf("drawn %d:", dark());
    int n = GetPath(dc, p, t, 64);
    for (int i = 0, first = 0; i < n; i++) {
        first = t[i] == PT_MOVETO ? i : first;
        if (i == first || p[i].x != p[first].x || p[i].y != p[first].y)
            printf(" %ld,%ld", p[i].x, p[i].y);
    }
    printf("\n");
    DeleteObject(SelectObject(dc, was));
    SetBkMode(dc, OPAQUE);
}

static void paths(void) {
    text_path();
    HGDIOBJ was = SelectObject(dc, font("Minwine Test", 400));
    SetBkMode(dc, TRANSPARENT);
    clear();
    BeginPath(dc);
    CALL(TextOutW(dc, 0, 0, L"", 0));
    CALL(TextOutW(dc, 0, 0, L"A", 1));
    EndPath(dc);
    HGDIOBJ brush = SelectObject(dc, GetStockObject(BLACK_BRUSH));
    CALL(FillPath(dc));
    show("a filled A");
    SelectObject(dc, brush);
    SetBkMode(dc, OPAQUE);
    DeleteObject(SelectObject(dc, was));
}

int main(void) {
    start();
    files();
    memory();
    AddFontResourceExW(L"minwine-kern.ttf", FR_PRIVATE, 0);
    AddFontResourceExW(L"minwine-test.ttf", FR_PRIVATE, 0);
    AddFontResourceExW(L"minwine-pair.ttc", FR_PRIVATE, 0);
    data();
    face();
    ansi();
    all_widths();
    kerning();
    spacing();
    paths();
    return fails;
}
