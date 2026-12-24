// level: kernel32-only
// link: gdi32 user32
//
// M11 (D1200): the DC's extents, and the ANSI and character placement
// functions of gdi32 that 32-bit games and installers import.
// m11_wow64_gdi_ansi builds it for x86.
//
// Self-checking against Learn's rules on an off-screen 32-bit DIB. The
// fonts are the host's, so the text checks compare the A form with the W
// form and one size with another, never a number of pixels.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#ifndef _WIN64
#include "nocrt32.h"
#endif

#define W 256
#define H 128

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

static BOOL size_is(SIZE s, LONG x, LONG y) {
    return s.cx == x && s.cy == y;
}

static BOOL is_black(int x, int y) {
    return !(bits[y * W + x] & 0xFFFFFF);
}

// The box of the pixels that are not white.
static RECT ink(void) {
    RECT r = {W, H, 0, 0};
    GdiFlush();
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            if ((bits[y * W + x] & 0xFFFFFF) != 0xFFFFFF) {
                if (x < r.left) r.left = x;
                if (x >= r.right) r.right = x + 1;
                if (y < r.top) r.top = y;
                if (y >= r.bottom) r.bottom = y + 1;
            }
    return r;
}

static void clear(void) {
    SaveDC(dc);
    SetMapMode(dc, MM_TEXT);
    SetViewportOrgEx(dc, 0, 0, NULL);
    SetWindowOrgEx(dc, 0, 0, NULL);
    PatBlt(dc, 0, 0, W, H, WHITENESS);
    RestoreDC(dc, -1);
}

static void extents(void) {
    SIZE s = {9, 9}, t = {9, 9};
    POINT p;
    check("MM_TEXT has unit extents", GetMapMode(dc) == MM_TEXT && GetWindowExtEx(dc, &s) && size_is(s, 1, 1) &&
                                          GetViewportExtEx(dc, &t) && size_is(t, 1, 1));
    check("MM_TEXT ignores new extents", SetWindowExtEx(dc, 10, 10, &s) && size_is(s, 1, 1) &&
                                             SetViewportExtEx(dc, 20, 20, NULL) && GetWindowExtEx(dc, &s) &&
                                             size_is(s, 1, 1) && GetViewportExtEx(dc, &t) && size_is(t, 1, 1));
    SetMapMode(dc, MM_ANISOTROPIC);
    check("MM_ANISOTROPIC takes any extents", SetWindowExtEx(dc, 100, 50, NULL) &&
                                                  SetViewportExtEx(dc, 200, 200, NULL) && GetWindowExtEx(dc, &s) &&
                                                  size_is(s, 100, 50) && GetViewportExtEx(dc, &t) &&
                                                  size_is(t, 200, 200));
    p.x = 20;
    p.y = 40;
    check("the extents scale", DPtoLP(dc, &p, 1) && p.x == 10 && p.y == 10);
    clear();
    HGDIOBJ brush = SelectObject(dc, GetStockObject(BLACK_BRUSH));
    PatBlt(dc, 10, 10, 5, 5, PATCOPY);
    SelectObject(dc, brush);
    RECT r = ink();
    check("drawing is scaled", r.left == 20 && r.right == 30 && r.top == 40 && r.bottom == 60 && is_black(20, 40));
    check("ScaleViewportExtEx", ScaleViewportExtEx(dc, 1, 2, 3, 4, &s) && size_is(s, 200, 200) &&
                                    GetViewportExtEx(dc, &t) && size_is(t, 100, 150));
    check("ScaleWindowExtEx", ScaleWindowExtEx(dc, 3, 1, 2, 1, &s) && size_is(s, 100, 50) && GetWindowExtEx(dc, &t) &&
                                  size_is(t, 300, 100));
    SetMapMode(dc, MM_ISOTROPIC);
    SetWindowExtEx(dc, 100, 100, NULL);
    SetViewportExtEx(dc, 200, 60, NULL);
    check("MM_ISOTROPIC keeps the units square", GetViewportExtEx(dc, &t) && size_is(t, 60, 60) &&
                                                     GetWindowExtEx(dc, &s) && size_is(s, 100, 100));
    SetMapMode(dc, MM_TEXT);
    check("MM_TEXT resets the extents", GetViewportExtEx(dc, &t) && size_is(t, 1, 1));
    SetViewportOrgEx(dc, 5, 6, NULL);
    check("OffsetViewportOrgEx", OffsetViewportOrgEx(dc, 2, -3, &p) && p.x == 5 && p.y == 6 &&
                                     GetViewportOrgEx(dc, &p) && p.x == 7 && p.y == 3);
    SetViewportOrgEx(dc, 0, 0, NULL);
    check("no DC", !SetWindowExtEx(NULL, 1, 1, NULL) && !ScaleViewportExtEx(NULL, 1, 1, 1, 1, NULL) &&
                       !OffsetViewportOrgEx(NULL, 1, 1, NULL) && !GetWindowExtEx(NULL, &s) && !GetMapMode(NULL));
}

static void dcs(void) {
    HDC screen = CreateDCA("DISPLAY", NULL, NULL, NULL);
    check("CreateDCA of the display", screen && GetDeviceCaps(screen, HORZRES) > 0);
    int ask = QUERYESCSUPPORT;
    check("no escape is implemented", ExtEscape(screen, QUERYESCSUPPORT, sizeof(ask), (LPCSTR)&ask, 0, NULL) == 0 &&
                                          Escape(screen, QUERYESCSUPPORT, sizeof(ask), (LPCSTR)&ask, NULL) == 0);
    DeleteDC(screen);
    check("an escape needs a DC", ExtEscape(NULL, 1, 0, NULL, 0, NULL) < 0);
    check("CreateDCA of no printer", !CreateDCA("WINSPOOL", "No such printer", NULL, NULL));

    check("PtVisible", PtVisible(dc, 0, 0) == 1 && PtVisible(dc, W, 0) == 0 && PtVisible(NULL, 0, 0) == -1);
    IntersectClipRect(dc, 4, 4, 8, 8);
    check("PtVisible asks the clip region", PtVisible(dc, 4, 4) == 1 && PtVisible(dc, 8, 8) == 0 && !PtVisible(dc, 3, 4));
    SelectClipRgn(dc, NULL);

    HBRUSH red = CreateSolidBrush(255);
    HPEN pen = CreatePen(PS_SOLID, 1, 255);
    HGDIOBJ b = SelectObject(dc, red), p = SelectObject(dc, pen);
    check("GetCurrentObject", GetCurrentObject(dc, OBJ_BRUSH) == red && GetCurrentObject(dc, OBJ_PEN) == pen &&
                                  GetObjectType(GetCurrentObject(dc, OBJ_BITMAP)) == OBJ_BITMAP &&
                                  GetObjectType(GetCurrentObject(dc, OBJ_FONT)) == OBJ_FONT &&
                                  GetObjectType(GetCurrentObject(dc, OBJ_PAL)) == OBJ_PAL);
    check("GetCurrentObject of no such type", !GetCurrentObject(dc, OBJ_REGION) && !GetCurrentObject(NULL, OBJ_PEN));
    SelectObject(dc, b);
    SelectObject(dc, p);
    DeleteObject(red);
    DeleteObject(pen);
}

static BOOL same_face(HFONT a, HFONT w) {
    LOGFONTW x = {0}, y = {0};
    GetObjectW(a, sizeof(x), &x);
    GetObjectW(w, sizeof(y), &y);
    return x.lfHeight == y.lfHeight && x.lfWidth == y.lfWidth && x.lfWeight == y.lfWeight && x.lfItalic == y.lfItalic &&
           x.lfUnderline == y.lfUnderline && x.lfCharSet == y.lfCharSet && x.lfPitchAndFamily == y.lfPitchAndFamily &&
           !lstrcmpW(x.lfFaceName, y.lfFaceName);
}

static BOOL metrics_agree(const TEXTMETRICA *a, const TEXTMETRICW *w) {
    return a->tmHeight == w->tmHeight && a->tmAscent == w->tmAscent && a->tmAveCharWidth == w->tmAveCharWidth &&
           a->tmMaxCharWidth == w->tmMaxCharWidth && a->tmWeight == w->tmWeight && a->tmItalic == w->tmItalic &&
           a->tmPitchAndFamily == w->tmPitchAndFamily && a->tmCharSet == w->tmCharSet;
}

static void fonts(void) {
    LOGFONTA la = {0};
    LOGFONTW lw = {0};
    la.lfHeight = lw.lfHeight = -20;
    la.lfWeight = lw.lfWeight = FW_BOLD;
    la.lfItalic = lw.lfItalic = TRUE;
    lstrcpyA(la.lfFaceName, "Arial");
    lstrcpyW(lw.lfFaceName, L"Arial");
    HFONT a = CreateFontIndirectA(&la), w = CreateFontIndirectW(&lw);
    check("CreateFontIndirectA", a && same_face(a, w));
    DeleteObject(a);
    DeleteObject(w);
    // A face name that fills its 32 bytes has no NUL.
    FillMemory(la.lfFaceName, sizeof(la.lfFaceName), 'x');
    a = CreateFontIndirectA(&la);
    LOGFONTW got = {0};
    check("CreateFontIndirectA ends a long name",
          GetObjectW(a, sizeof(got), &got) && lstrlenW(got.lfFaceName) == LF_FACESIZE - 1);
    DeleteObject(a);
    a = CreateFontA(24, 0, 0, 0, FW_NORMAL, 0, 1, 0, DEFAULT_CHARSET, 0, 0, 0, FF_ROMAN, "Times New Roman");
    w = CreateFontW(24, 0, 0, 0, FW_NORMAL, 0, 1, 0, DEFAULT_CHARSET, 0, 0, 0, FF_ROMAN, L"Times New Roman");
    check("CreateFontA", a && same_face(a, w));
    HFONT none = CreateFontA(24, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, NULL);
    check("CreateFontA without a face", none != NULL);
    DeleteObject(none);

    HGDIOBJ old = SelectObject(dc, a);
    TEXTMETRICA ta;
    TEXTMETRICW tw;
    check("GetTextMetricsA", GetTextMetricsA(dc, &ta) && GetTextMetricsW(dc, &tw) && metrics_agree(&ta, &tw));
    static BYTE ba[4096], bw[4096];
    OUTLINETEXTMETRICA *oa = (OUTLINETEXTMETRICA *)ba;
    OUTLINETEXTMETRICW *ow = (OUTLINETEXTMETRICW *)bw;
    UINT na = GetOutlineTextMetricsA(dc, 0, NULL), nw = GetOutlineTextMetricsW(dc, sizeof(bw), ow);
    BOOL ok = na > sizeof(*oa) && na < nw && GetOutlineTextMetricsA(dc, sizeof(ba), oa) == na && oa->otmSize == na;
    check("GetOutlineTextMetricsA's size", ok);
    WCHAR name[64] = {0};
    MultiByteToWideChar(CP_ACP, 0, (char *)oa + (UINT_PTR)oa->otmpFamilyName, -1, name, 64);
    check("GetOutlineTextMetricsA's numbers and names",
          ok && metrics_agree(&oa->otmTextMetrics, &ow->otmTextMetrics) && oa->otmEMSquare == ow->otmEMSquare &&
              oa->otmsUnderscorePosition == ow->otmsUnderscorePosition && oa->otmrcFontBox.right == ow->otmrcFontBox.right &&
              name[0] && !lstrcmpW(name, (WCHAR *)((char *)ow + (UINT_PTR)ow->otmpFamilyName)));
    BYTE few[8] = {0, 0, 0, 0, 0, 0, 0, 0xEE};
    check("GetOutlineTextMetricsA fills a short buffer", GetOutlineTextMetricsA(dc, 7, (OUTLINETEXTMETRICA *)few) == 7 &&
                                                             *(UINT *)few == na && few[7] == 0xEE);
    SelectObject(dc, old);
    DeleteObject(a);
    DeleteObject(w);
}

static void charsets(void) {
    CHARSETINFO ci;
    check("TranslateCharsetInfo from a character set",
          TranslateCharsetInfo((DWORD *)(UINT_PTR)RUSSIAN_CHARSET, &ci, TCI_SRCCHARSET) && ci.ciACP == 1251 &&
              ci.ciCharset == RUSSIAN_CHARSET && ci.fs.fsCsb[0] == FS_CYRILLIC && !ci.fs.fsCsb[1]);
    check("TranslateCharsetInfo from a code page",
          TranslateCharsetInfo((DWORD *)(UINT_PTR)932, &ci, TCI_SRCCODEPAGE) && ci.ciCharset == SHIFTJIS_CHARSET &&
              ci.fs.fsCsb[0] == FS_JISJAPAN);
    DWORD csb[2] = {FS_LATIN1, 0};
    check("TranslateCharsetInfo from a signature",
          TranslateCharsetInfo(csb, &ci, TCI_SRCFONTSIG) && ci.ciACP == 1252 && ci.ciCharset == ANSI_CHARSET);
    check("TranslateCharsetInfo of nothing",
          !TranslateCharsetInfo((DWORD *)(UINT_PTR)DEFAULT_CHARSET, &ci, TCI_SRCCHARSET) &&
              !TranslateCharsetInfo((DWORD *)(UINT_PTR)12345, &ci, TCI_SRCCODEPAGE));
}

static void placement(void) {
    char text[] = "Ax1";
    char copy[8] = "-------";
    char class[8] = {0};
    UINT order[4] = {9, 9, 9, 9};
    int dx[4] = {-1, -1, -1, -1}, caret[4] = {-1, -1, -1, -1};
    WORD glyphs[4] = {0}, want[4] = {0};
    GCP_RESULTSA r = {sizeof(r), copy, order, dx, caret, class, (LPWSTR)glyphs, 4, 0};
    SIZE s, first;
    GetTextExtentPoint32A(dc, text, 3, &s);
    GetTextExtentPoint32A(dc, text, 1, &first);
    GetGlyphIndicesW(dc, L"Ax1", 3, want, 0);
    DWORD v = GetCharacterPlacementA(dc, text, 3, 0, &r, 0);
    check("GetCharacterPlacementA measures as GetTextExtentPoint32A", LOWORD(v) == s.cx && HIWORD(v) == s.cy);
    check("GetCharacterPlacementA's arrays",
          r.nGlyphs == 3 && r.nMaxFit == 3 && dx[0] == first.cx && dx[0] + dx[1] + dx[2] == s.cx && dx[3] == -1 &&
              caret[0] == 0 && caret[1] == dx[0] && caret[2] == dx[0] + dx[1] && order[0] == 0 && order[2] == 2 &&
              order[3] == 9 && class[0] == GCPCLASS_LATIN && !lstrcmpA(copy, text));
    check("GetCharacterPlacementA's glyphs", glyphs[0] == want[0] && glyphs[1] == want[1] && glyphs[2] == want[2]);
    r.nGlyphs = 4;
    v = GetCharacterPlacementA(dc, text, 3, dx[0] + dx[1], &r, GCP_MAXEXTENT);
    check("GCP_MAXEXTENT stops the string",
          r.nMaxFit == 2 && r.nGlyphs == 2 && LOWORD(v) == dx[0] + dx[1] && !lstrcmpA(copy, "Ax"));
    WCHAR wide[8];
    GCP_RESULTSW w = {sizeof(w), wide, NULL, NULL, NULL, NULL, NULL, 8, 0};
    v = GetCharacterPlacementW(dc, L"Ax1", 3, 0, &w, 0);
    check("GetCharacterPlacementW fills what is asked for",
          LOWORD(v) == s.cx && w.nGlyphs == 3 && !lstrcmpW(wide, L"Ax1") && !w.lpDx);
    check("GetCharacterPlacement without a DC", !GetCharacterPlacementW(NULL, L"Ax1", 3, 0, &w, 0));
    check("GetFontLanguageInfo of a Latin font", !(GetFontLanguageInfo(dc) & (GCP_REORDER | GCP_ERROR)));
    check("GetFontLanguageInfo without a DC", GetFontLanguageInfo(NULL) == GCP_ERROR);
}

static BOOL near_to(int a, int b, int by) {
    return a - b <= by && b - a <= by;
}

static void scaled_text(void) {
    HFONT f = CreateFontA(20, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, "Arial");
    HGDIOBJ old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT);
    clear();
    TextOutA(dc, 2, 2, "HHH", 3);
    RECT one = ink();
    SIZE s, t;
    GetTextExtentPoint32A(dc, "HHH", 3, &s);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1, 1, NULL);
    SetViewportExtEx(dc, 2, 2, NULL);
    GetTextExtentPoint32A(dc, "HHH", 3, &t);
    check("text is measured in logical units", near_to(s.cx, t.cx, 1) && near_to(s.cy, t.cy, 1));
    clear();
    TextOutA(dc, 1, 1, "HHH", 3);
    RECT two = ink();
    check("text is drawn at the DC's scale", near_to(two.right - two.left, 2 * (one.right - one.left), 6) &&
                                                 near_to(two.bottom - two.top, 2 * (one.bottom - one.top), 3));
    SetViewportExtEx(dc, 3, 1, NULL);
    clear();
    TextOutA(dc, 1, 2, "HHH", 3);
    RECT wide = ink();
    check("text is stretched along one axis", near_to(wide.right - wide.left, 3 * (one.right - one.left), 8) &&
                                                  near_to(wide.bottom - wide.top, one.bottom - one.top, 2));
    SetMapMode(dc, MM_TEXT);
    SelectObject(dc, old);
    DeleteObject(f);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), W, -H, 1, 32, BI_RGB}};
    dc = CreateCompatibleDC(NULL);
    HBITMAP bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    HGDIOBJ old = SelectObject(dc, bmp);
    extents();
    dcs();
    fonts();
    charsets();
    placement();
    scaled_text();
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails != 0);
}
