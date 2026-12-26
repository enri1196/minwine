// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312): TA_UPDATECP. Text begins at the current position,
// whatever point the call has, and leaves the position where it ends.
#include "m11_b_p11.h"

static POINT at(HDC dc) {
    POINT p;
    GetCurrentPositionEx(dc, &p);
    return p;
}

static BOOL is(HDC dc, LONG x, LONG y) {
    POINT p = at(dc);
    return p.x == x && p.y == y;
}

int main(void) {
    Canvas a = canvas(), b = canvas();
    HFONT f = CreateFontA(-12, 0, 0, 0, FW_NORMAL, 0, 0, 0, ANSI_CHARSET, 0, 0, 0, 0, "Arial");
    SIZE s, t;
    INT dx[] = {9, 8, 11};
    SelectObject(a.dc, f);
    SelectObject(b.dc, f);
    GetTextExtentPoint32A(a.dc, "abc", 3, &s);
    GetTextExtentPoint32W(a.dc, L"de", 2, &t);
    MoveToEx(a.dc, 3, 4, NULL);
    TextOutA(a.dc, 20, 20, "abc", 3);
    check("without the flag it stays", is(a.dc, 3, 4));
    PatBlt(a.dc, 0, 0, W, H, WHITENESS);

    TextOutA(a.dc, 3, 4, "abc", 3);
    TextOutW(a.dc, 3 + s.cx, 4, L"de", 2);
    SetTextAlign(b.dc, TA_UPDATECP);
    check("the flag is kept", GetTextAlign(b.dc) == TA_UPDATECP);
    MoveToEx(b.dc, 3, 4, NULL);
    check("text", TextOutA(b.dc, 50, 50, "abc", 3) && is(b.dc, 3 + s.cx, 4));
    check("more text", TextOutW(b.dc, -9, 0, L"de", 2) && is(b.dc, 3 + s.cx + t.cx, 4));
    check("drawn there", !differ(&a, &b) && drawn(&a));
    check("nothing", TextOutA(b.dc, 1, 1, "", 0) && is(b.dc, 3 + s.cx + t.cx, 4));
    MoveToEx(b.dc, 5, 40, NULL);
    check("distances", ExtTextOutW(b.dc, 0, 0, 0, NULL, L"abc", 3, dx) && is(b.dc, 33, 40));
    RECT r = {0, 30, 40, 55};
    check("in a rectangle", ExtTextOutA(b.dc, 0, 0, ETO_CLIPPED, &r, "abc", 3, NULL) && is(b.dc, 33 + s.cx, 40));
    check("only a rectangle", ExtTextOutA(b.dc, 0, 0, ETO_OPAQUE, &r, NULL, 0, NULL) && is(b.dc, 33 + s.cx, 40));
    SetTextAlign(b.dc, TA_UPDATECP | TA_RIGHT);
    MoveToEx(b.dc, 60, 20, NULL);
    check("to the left", TextOutA(b.dc, 0, 0, "abc", 3) && is(b.dc, 60 - s.cx, 20));
    SetTextAlign(b.dc, TA_UPDATECP | TA_CENTER);
    check("centred", TextOutA(b.dc, 0, 0, "abc", 3) && is(b.dc, 60 - s.cx, 20));
    SetTextAlign(b.dc, TA_UPDATECP | TA_BASELINE);
    SetMapMode(b.dc, MM_ANISOTROPIC);
    SetViewportExtEx(b.dc, 2, 2, NULL);
    GetTextExtentPoint32A(b.dc, "abc", 3, &s);
    MoveToEx(b.dc, 7, 20, NULL);
    check("in logical units", TextOutA(b.dc, 0, 0, "abc", 3) && is(b.dc, 7 + s.cx, 20));
    BeginPath(b.dc);
    MoveToEx(b.dc, 7, 20, NULL);
    check("in a path", TextOutA(b.dc, 0, 0, "abc", 3) && is(b.dc, 7 + s.cx, 20));
    AbortPath(b.dc);
    drop(&a);
    drop(&b);
    DeleteObject(f);
    return fails;
}
