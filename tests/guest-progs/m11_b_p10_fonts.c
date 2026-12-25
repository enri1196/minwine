// level: crt
// link: gdi32 user32
//
// M11, P10 (D1310): fonts added from files and memory and removed, what a
// font's file holds, the DC's font, and the ANSI forms, on the two test
// fonts of the gdi_glyph case (tools/gdi/make_test_fonts.py).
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
    CALL(outline(dc, 'A', GGO_METRICS, &m1, 0, NULL, &one));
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
    DeleteObject(SelectObject(dc, was));
}

int main(void) {
    start();
    files();
    memory();
    AddFontResourceExW(L"minwine-test.ttf", FR_PRIVATE, 0);
    AddFontResourceExW(L"minwine-pair.ttc", FR_PRIVATE, 0);
    data();
    face();
    ansi();
    return fails;
}
