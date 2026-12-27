// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312, D1313) with D1404's text: DrawText kerns and TextOut does
// not, SetTextCharacterExtra adds to lpDx, and both stay so in a metafile.
// TA_UPDATECP moves the position by the width that is drawn. minwine-shape.ttf
// (Minwine Shape: a and e are kerned) is beside the program. On Windows (run
// 52106714478) the extents, the advances and TextOut are so, and seven others
// are not, whose cause is open (D1418): DrawText does not kern this font,
// though it kerns Arial; DrawText in a WMF, and with extra space, is not what
// it draws; and neither is lpDx with extra space in an EMF.
#include "m11_b_p11.h"

static HFONT font;

static void with(HDC dc, int extra) {
    SelectObject(dc, font);
    SetTextCharacterExtra(dc, extra);
}

static void text(HDC dc) {
    with(dc, 0);
    TextOutW(dc, 2, 2, L"aeaeae", 6);
}
static void words(HDC dc) {
    RECT r = {2, 2, 78, 40};
    with(dc, 0);
    DrawTextW(dc, L"aeaeae", 6, &r, DT_NOCLIP | DT_SINGLELINE | DT_NOPREFIX);
}
static void lines(HDC dc) {
    RECT r = {2, 2, 40, 58};
    with(dc, 0);
    DrawTextW(dc, L"aea\tea &ae aeae", 15, &r, DT_WORDBREAK | DT_EXPANDTABS | DT_CENTER);
}
static void spaced_words(HDC dc) {
    RECT r = {2, 2, 78, 40};
    with(dc, 3);
    DrawTextW(dc, L"ae ea", 5, &r, DT_NOCLIP | DT_SINGLELINE);
}
static void spaced_text(HDC dc) {
    with(dc, 2);
    TextOutW(dc, 2, 2, L"ae ea", 5);
}
static void distances(HDC dc) {
    static const INT dx[] = {12, 9, 14, 8};
    with(dc, 3);
    ExtTextOutW(dc, 2, 2, 0, NULL, L"aeae", 4, dx);
    with(dc, -2);
    ExtTextOutW(dc, 2, 30, 0, NULL, L"aeae", 4, dx);
}
static void onward(HDC dc) {
    static const INT dx[] = {12, 9};
    with(dc, 0);
    SetTextAlign(dc, TA_UPDATECP);
    MoveToEx(dc, 2, 2, NULL);
    TextOutW(dc, 0, 0, L"ae", 2);
    SetTextCharacterExtra(dc, 2);
    ExtTextOutW(dc, 0, 0, 0, NULL, L"ae", 2, dx);
    TextOutW(dc, 0, 0, L"a", 1);
    LineTo(dc, 78, 58);
    SetTextAlign(dc, TA_LEFT);
}

static const struct {
    const char *name;
    void (*draw)(HDC);
} scenes[] = {
    {"TextOut", text},
    {"DrawText", words},
    {"DrawText in lines", lines},
    {"DrawText with extra space", spaced_words},
    {"TextOut with extra space", spaced_text},
    {"lpDx with extra space", distances},
    {"TA_UPDATECP", onward},
};

static void played(const char *name, void (*draw)(HDC)) {
    Canvas a = canvas(), b = canvas(), c = canvas();
    RECT frame = screen_frame(), all = screen_rect();
    char line[80];
    draw(a.dc);
    HDC e = CreateEnhMetaFileW(NULL, NULL, &frame, NULL), w = CreateMetaFileW(NULL);
    draw(e);
    draw(w);
    HENHMETAFILE m = CloseEnhMetaFile(e);
    HMETAFILE n = CloseMetaFile(w);
    snprintf(line, sizeof line, "%s in an EMF", name);
    check(line, PlayEnhMetaFile(b.dc, m, &all) && drawn(&a) && !differ(&a, &b));
    snprintf(line, sizeof line, "%s in a WMF", name);
    check(line, PlayMetaFile(c.dc, n) && !differ(&a, &c));
    DeleteEnhMetaFile(m);
    DeleteMetaFile(n);
    drop(&a);
    drop(&b);
    drop(&c);
}

/// How far TA_UPDATECP moves the position over a text.
static LONG moved(HDC dc, const WCHAR *s, int n, const INT *dx) {
    POINT p;
    UINT was = SetTextAlign(dc, TA_UPDATECP);
    MoveToEx(dc, 5, 5, NULL);
    ExtTextOutW(dc, 40, 40, 0, NULL, s, n, dx);
    GetCurrentPositionEx(dc, &p);
    SetTextAlign(dc, was);
    return p.y == 5 ? p.x - 5 : -1;
}

/// The advances are those of native run 51923981536: the text's extent, and
/// lpDx with the extra space added.
static void advances(HDC dc, const char *where) {
    static const INT dx[] = {12, 12, 12, 12};
    static const int extras[] = {0, 3, -3};
    char line[80];
    for (int i = 0; i < 3; i++) {
        SIZE s;
        with(dc, extras[i]);
        GetTextExtentPoint32W(dc, L"aeae", 4, &s);
        snprintf(line, sizeof line, "%s, %d more: its extent", where, extras[i]);
        check(line, s.cx > 0 && moved(dc, L"aeae", 4, NULL) == s.cx);
        snprintf(line, sizeof line, "%s, %d more: lpDx", where, extras[i]);
        check(line, moved(dc, L"aeae", 4, dx) == 4 * (12 + extras[i]));
    }
}

int main(void) {
    check("the font", AddFontResourceExA("minwine-shape.ttf", FR_PRIVATE, 0) > 0);
    font = CreateFontA(-16, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, "Minwine Shape");
    Canvas a = canvas(), b = canvas();
    text(a.dc);
    words(b.dc);
    check("DrawText kerns and TextOut does not", differ(&a, &b) > 0);
    advances(a.dc, "on a bitmap");
    drop(&a);
    drop(&b);
    HDC e = CreateEnhMetaFileW(NULL, NULL, NULL, NULL);
    advances(e, "on an EMF");
    DeleteEnhMetaFile(CloseEnhMetaFile(e));
    for (size_t i = 0; i < sizeof scenes / sizeof *scenes; i++)
        played(scenes[i].name, scenes[i].draw);
    DeleteObject(font);
    RemoveFontResourceExA("minwine-shape.ttf", FR_PRIVATE, 0);
    return fails;
}
