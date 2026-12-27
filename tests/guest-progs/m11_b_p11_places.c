// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312): where a metafile goes. Its frame fills the rectangle:
// scaled, mirrored, within the target's own mapping and clip; the target's
// state is as before afterwards, and one metafile records another.
#include "m11_b_p11.h"

static HENHMETAFILE part;

/// 20 by 10 pixels: black, with a red corner of 5 by 5 at the upper left.
static HENHMETAFILE sign(void) {
    HDC s = GetDC(NULL);
    // The frame's far edges are at pixels 20 and 10.
    RECT f = {0, 0, MulDiv(20 * 100, GetDeviceCaps(s, HORZSIZE), GetDeviceCaps(s, HORZRES)),
              MulDiv(10 * 100, GetDeviceCaps(s, VERTSIZE), GetDeviceCaps(s, VERTRES))};
    ReleaseDC(NULL, s);
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &f, NULL);
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0)), was;
    PatBlt(dc, 0, 0, 20, 10, BLACKNESS);
    was = SelectObject(dc, red);
    PatBlt(dc, 0, 0, 5, 5, PATCOPY);
    SelectObject(dc, was);
    DeleteObject(red);
    return CloseEnhMetaFile(dc);
}

static void boxes(HDC dc, RECT black, RECT red) {
    HBRUSH b = CreateSolidBrush(RGB(255, 0, 0));
    FillRect(dc, &black, GetStockObject(BLACK_BRUSH));
    FillRect(dc, &red, b);
    DeleteObject(b);
}

static void place(const char *name, void (*map)(HDC), RECT to, RECT black, RECT red) {
    Canvas a = canvas(), b = canvas();
    boxes(a.dc, black, red);
    if (map)
        map(b.dc);
    BOOL ok = PlayEnhMetaFile(b.dc, part, &to);
    int off = differ(&a, &b);
    printf("%s: %d, %s\n", name, ok, off ? "FAILED" : "in place");
    if (off) {
        fails++;
        compare(&a, &b);
    }
    drop(&a);
    drop(&b);
}

static void doubled(HDC dc) {
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1, 1, NULL);
    SetViewportExtEx(dc, 2, 2, NULL);
    SetViewportOrgEx(dc, 10, 6, NULL);
}

static void upward(HDC dc) {
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1, 1, NULL);
    SetViewportExtEx(dc, 1, -1, NULL);
    SetViewportOrgEx(dc, 0, 50, NULL);
}

static void turned(HDC dc) {
    XFORM x = {0, 1, -1, 0, 40, 5};
    SetGraphicsMode(dc, GM_ADVANCED);
    SetWorldTransform(dc, &x);
}

static void clipped(HDC dc) {
    IntersectClipRect(dc, 0, 0, 12, 60);
}

static void states(void) {
    Canvas c = canvas();
    HDC dc = c.dc;
    HGDIOBJ pen = SelectObject(dc, GetStockObject(WHITE_PEN)), brush = SelectObject(dc, GetStockObject(GRAY_BRUSH));
    SetTextColor(dc, 0x123456);
    SetBkMode(dc, TRANSPARENT);
    SetROP2(dc, R2_XORPEN);
    MoveToEx(dc, 7, 8, NULL);
    SetMapMode(dc, MM_LOENGLISH);
    int depth = SaveDC(dc);
    PlayEnhMetaFile(dc, part, &(RECT){0, 0, 50, -50});
    POINT p;
    GetCurrentPositionEx(dc, &p);
    check("pen and brush", GetCurrentObject(dc, OBJ_PEN) == GetStockObject(WHITE_PEN) &&
                               GetCurrentObject(dc, OBJ_BRUSH) == GetStockObject(GRAY_BRUSH));
    check("colour and modes", GetTextColor(dc) == 0x123456 && GetBkMode(dc) == TRANSPARENT &&
                                  GetROP2(dc) == R2_XORPEN && GetMapMode(dc) == MM_LOENGLISH);
    check("graphics mode", GetGraphicsMode(dc) == GM_COMPATIBLE);
    check("nothing more is saved", SaveDC(dc) == depth + 1);
    SelectObject(dc, pen);
    SelectObject(dc, brush);
    drop(&c);
}

/// A metafile played on another's DC is recorded there.
static void nested(void) {
    Canvas a = canvas(), b = canvas();
    RECT all = screen_rect(), frame = screen_frame(), at = {4, 4, 44, 24}, to = {50, 30, 60, 35};
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &frame, NULL);
    PlayEnhMetaFile(dc, part, &at);
    PlayEnhMetaFile(dc, part, &to);
    PatBlt(dc, 70, 50, 5, 5, BLACKNESS);
    HENHMETAFILE m = CloseEnhMetaFile(dc);
    PlayEnhMetaFile(a.dc, part, &at);
    PlayEnhMetaFile(a.dc, part, &to);
    PatBlt(a.dc, 70, 50, 5, 5, BLACKNESS);
    BOOL ok = PlayEnhMetaFile(b.dc, m, &all);
    check("a metafile in a metafile", ok && !differ(&a, &b) && drawn(&a) > 800);
    ENHMETAHEADER h;
    GetEnhMetaFileHeader(m, sizeof h, &h);
    printf("bounds %ld %ld %ld %ld\n", h.rclBounds.left, h.rclBounds.top, h.rclBounds.right, h.rclBounds.bottom);
    DeleteEnhMetaFile(m);
    drop(&a);
    drop(&b);
}

/// user32's drawing goes into a metafile as well.
static void window_functions(HDC dc) {
    RECT r = {2, 2, 30, 20}, t = {32, 2, 78, 20}, e = {2, 24, 30, 44}, f = {34, 24, 60, 44};
    HBRUSH b = CreateSolidBrush(RGB(0, 90, 180));
    FillRect(dc, &r, b);
    FrameRect(dc, &f, b);
    DrawEdge(dc, &e, EDGE_RAISED, BF_RECT);
    DrawTextW(dc, L"One two", -1, &t, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    r = (RECT){4, 48, 40, 58};
    DrawFocusRect(dc, &r);
    r = (RECT){44, 47, 56, 59};
    DrawFrameControl(dc, &r, DFC_BUTTON, DFCS_BUTTONCHECK | DFCS_CHECKED);
    DeleteObject(b);
    DrawIconEx(dc, 62, 26, LoadCursorA(NULL, IDC_ARROW), 0, 0, 0, NULL, DI_NORMAL);
    BYTE and[] = {0x0F, 0, 0x0F, 0, 0x0F, 0, 0x0F, 0, 0xF0, 0, 0xF0, 0, 0xF0, 0, 0xF0, 0};
    BYTE xor[] = {0x55, 0, 0xAA, 0, 0x55, 0, 0xAA, 0, 0x55, 0, 0xAA, 0, 0x55, 0, 0xAA, 0};
    HICON icon = CreateIcon(NULL, 8, 8, 1, 1, and, xor);
    DrawIconEx(dc, 60, 48, icon, 16, 8, 0, NULL, DI_NORMAL);
    DestroyIcon(icon);
}

static void windows(void) {
    Canvas a = canvas(), b = canvas(), c = canvas();
    RECT all = screen_rect(), frame = screen_frame();
    window_functions(a.dc);
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &frame, NULL);
    window_functions(dc);
    HENHMETAFILE m = CloseEnhMetaFile(dc);
    PlayEnhMetaFile(b.dc, m, &all);
    int off = differ(&a, &b);
    check("user32's drawing", !off && drawn(&a) > 800);
    if (off)
        compare(&a, &b);
    DeleteEnhMetaFile(m);
    dc = CreateMetaFileW(NULL);
    window_functions(dc);
    HMETAFILE w = CloseMetaFile(dc);
    PlayMetaFile(c.dc, w);
    off = differ(&a, &c);
    // FAILED on Windows in 52106714478, whose cause is open: a WMF there may
    // not take all of these drawings.
    check("in a Windows metafile", !off);
    if (off)
        compare(&a, &c);
    DeleteMetaFile(w);
    drop(&a);
    drop(&b);
    drop(&c);
}

/// The clipboard holds both kinds of metafile.
static void clipboard(void) {
    HENHMETAFILE m = CopyEnhMetaFileA(part, NULL);
    HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, sizeof(METAFILEPICT));
    METAFILEPICT *p = GlobalLock(g);
    HDC dc = CreateMetaFileW(NULL);
    Rectangle(dc, 0, 0, 5, 5);
    *p = (METAFILEPICT){MM_ANISOTROPIC, 100, 100, CloseMetaFile(dc)};
    const UINT bytes = GetMetaFileBitsEx(p->hMF, 0, NULL);
    GlobalUnlock(g);
    check("opened", OpenClipboard(NULL) && EmptyClipboard());
    check("put there", SetClipboardData(CF_ENHMETAFILE, m) == m && SetClipboardData(CF_METAFILEPICT, g) == g);
    check("closed", CloseClipboard() && OpenClipboard(NULL));
    HENHMETAFILE e = GetClipboardData(CF_ENHMETAFILE);
    HGLOBAL h = GetClipboardData(CF_METAFILEPICT);
    // Not by the same handles, which Windows does not promise (run 52106714478).
    check("and got", GetEnhMetaFileBits(e, 0, NULL) == GetEnhMetaFileBits(part, 0, NULL) && (p = GlobalLock(h)) &&
                         p->mm == MM_ANISOTROPIC && p->xExt == 100 && GetMetaFileBitsEx(p->hMF, 0, NULL) == bytes);
    GlobalUnlock(h);
    EmptyClipboard();
    CloseClipboard();
}

int main(void) {
    part = sign();
    place("as large", NULL, (RECT){3, 4, 23, 14}, (RECT){3, 4, 23, 14}, (RECT){3, 4, 8, 9});
    place("scaled", NULL, (RECT){4, 5, 64, 45}, (RECT){4, 5, 64, 45}, (RECT){4, 5, 19, 25});
    place("mirrored", NULL, (RECT){44, 4, 4, 24}, (RECT){4, 4, 44, 24}, (RECT){34, 4, 44, 14});
    place("upside down", NULL, (RECT){4, 24, 44, 4}, (RECT){4, 4, 44, 24}, (RECT){4, 14, 14, 24});
    place("in a mapping", doubled, (RECT){0, 0, 20, 10}, (RECT){10, 6, 50, 26}, (RECT){10, 6, 20, 16});
    place("y upward", upward, (RECT){10, 40, 50, 20}, (RECT){10, 10, 50, 30}, (RECT){10, 10, 20, 20});
    place("turned", turned, (RECT){0, 0, 40, 20}, (RECT){20, 5, 40, 45}, (RECT){30, 5, 40, 15});
    place("clipped", clipped, (RECT){4, 5, 64, 45}, (RECT){4, 5, 12, 45}, (RECT){4, 5, 12, 25});
    states();
    nested();
    windows();
    clipboard();
    DeleteEnhMetaFile(part);
    return fails;
}
