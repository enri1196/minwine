// level: kernel32-only
// link: user32 gdi32
// M11 (D1314): UpdateLayeredWindow and UpdateLayeredWindowIndirect.
//
// Self-checking. The scenarios come from the two functions' pages on Microsoft
// Learn and its "Layered Windows": position, size and picture change in one
// call, transparent pixels let the mouse through, and the calls exclude
// SetLayeredWindowAttributes. The error codes are inferred, and native run r2
// (52106714478, D1419) confirmed those that are not marked as minwine's own.

#include "m11_b_p12.h"

#define W 40
#define H 30

static HWND window;
static HDC mem;
static volatile DWORD *bits;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

static void paint(DWORD left, DWORD right) {
    for (int i = 0; i < W * H; i++) bits[i] = i % W < W / 2 ? left : right;
    GdiFlush();
}

static BOOL at(int x, int y, int cx, int cy) {
    RECT r;
    GetWindowRect(window, &r);
    return r.left == x && r.top == y && r.right - r.left == cx && r.bottom - r.top == cy;
}

// Which halves of the window take the mouse: 1 the left, 2 the right one.
static int halves(void) {
    RECT r;
    GetWindowRect(window, &r);
    POINT a = {r.left + 5, r.top + 5}, b = {r.left + W - 5, r.top + 5};
    return (WindowFromPoint(a) == window) | (WindowFromPoint(b) == window) << 1;
}

static BOOL update(POINT *to, SIZE *size, HDC src, COLORREF key, BLENDFUNCTION *b, DWORD flags) {
    POINT from = {0, 0};
    return UpdateLayeredWindow(window, NULL, to, size, src, src ? &from : NULL, key, b, flags);
}

static void indirect(void) {
    BLENDFUNCTION solid = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
    POINT from = {0, 0};
    SIZE same = {W, H}, other = {W + 1, H};
    RECT left = {0, 0, W / 2, H};
    static UPDATELAYEREDWINDOWINFO u;
    u.cbSize = sizeof u;
    u.hdcSrc = mem;
    u.pptSrc = &from;
    u.psize = &other;
    u.pblend = &solid;
    u.dwFlags = ULW_ALPHA | ULW_EX_NORESIZE;
    check("indirect, ULW_EX_NORESIZE with another size", !UpdateLayeredWindowIndirect(window, &u));
    check("the window keeps its size", at(120, 110, W, H));
    u.psize = &same;
    check("indirect, ULW_EX_NORESIZE with its size", UpdateLayeredWindowIndirect(window, &u));
    paint(0, 0);
    u.prcDirty = &left;
    check("indirect, the left half is new", UpdateLayeredWindowIndirect(window, &u) && halves() == 2);
    u.prcDirty = NULL;
    check("indirect, all is new", UpdateLayeredWindowIndirect(window, &u) && halves() == 0);
    u.cbSize--;
    FAILS("indirect, wrong cbSize", UpdateLayeredWindowIndirect(window, &u), ERROR_INVALID_PARAMETER);
    FAILS("indirect, no structure", UpdateLayeredWindowIndirect(window, NULL), ERROR_INVALID_PARAMETER);
}

void entry(void) {
    begin();
    reg(L"P12Layered", proc);
    HINSTANCE self = GetModuleHandleW(NULL);
    window = CreateWindowExW(WS_EX_TOOLWINDOW, L"P12Layered", L"", WS_POPUP, 50, 60, 20, 20, NULL, NULL, self, NULL);
    static BITMAPINFO bi = {{sizeof bi.bmiHeader, W, -H, 1, 32, BI_RGB}};
    mem = CreateCompatibleDC(NULL);
    HBITMAP dib = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    HGDIOBJ old = SelectObject(mem, dib);
    BLENDFUNCTION solid = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA}, whole = {AC_SRC_OVER, 0, 128, 0}, gone = {AC_SRC_OVER, 0, 0, 0};
    POINT to = {100, 90}, later = {120, 110};
    SIZE size = {W, H};
    COLORREF key;
    BYTE alpha;
    DWORD flags;

    paint(0xFF2040FF, 0);
    FAILS("a window that is not layered", update(&to, &size, mem, 0, &solid, ULW_ALPHA), ERROR_INVALID_PARAMETER);
    SetWindowLongW(window, GWL_EXSTYLE, WS_EX_TOOLWINDOW | WS_EX_LAYERED);
    ShowWindow(window, SW_SHOWNOACTIVATE);
    // Learn has it not visible until then; the mouse finds it (run r2). The
    // window is smaller than the picture: its left part alone is asked for.
    check("the mouse finds it before the first update", halves() & 1);

    check("alpha channel", update(&to, &size, mem, 0, &solid, ULW_ALPHA));
    check("moved and sized", at(100, 90, W, H));
    check("transparent pixels let the mouse through", halves() == 1);
    check("GetLayeredWindowAttributes has nothing", !GetLayeredWindowAttributes(window, &key, &alpha, &flags));
    check("moved alone", update(&later, NULL, NULL, 0, NULL, 0) && at(120, 110, W, H) && halves() == 1);
    check("constant alpha", update(NULL, &size, mem, 0, &whole, ULW_ALPHA) && halves() == 3);
    check("constant alpha 0", update(NULL, NULL, NULL, 0, &gone, ULW_ALPHA) && halves() == 0);
    minwine_own("colour key", update(NULL, NULL, mem, RGB(0x20, 0x40, 0xFF), NULL, ULW_COLORKEY) && halves() == 2);
    check("opaque", update(NULL, NULL, mem, 0, NULL, ULW_OPAQUE) && halves() == 3);

    FAILS("unknown flag", update(NULL, NULL, mem, 0, NULL, 0x40), ERROR_INVALID_PARAMETER);
    OWN_FAILS("ULW_ALPHA without a blend function", update(NULL, NULL, mem, 0, NULL, ULW_ALPHA), ERROR_INVALID_PARAMETER);
    OWN_FAILS("a size without a source", update(NULL, &size, NULL, 0, NULL, 0), ERROR_INVALID_PARAMETER);
    FAILS("no window", UpdateLayeredWindow(NULL, NULL, NULL, NULL, mem, NULL, 0, &solid, ULW_ALPHA), ERROR_INVALID_WINDOW_HANDLE);
    SIZE bad = {0, -5}, huge = {0x7FFFFFFF, 0x7FFFFFFF};
    check("no size", !update(NULL, &bad, mem, 0, NULL, ULW_OPAQUE));
    minwine_own("too large a size", !update(NULL, &huge, mem, 0, NULL, ULW_OPAQUE));
    // Inferred from AlphaBlend's page: the source rectangle lies in the source.
    SIZE wide = {W + 1, H}, part = {W / 2, H};
    POINT outside[] = {{1, 0}, {0, 1}, {-1, 0}, {0x7FFFFFFF, 0}, {0, 0x7FFFFFFF}}, half = {W / 2, 0};
    BOOL refused = !update(NULL, &wide, mem, 0, NULL, ULW_OPAQUE) && GetLastError() == ERROR_INVALID_PARAMETER;
    for (int i = 0; i < 5; i++) {
        SetLastError(0);
        refused &= !UpdateLayeredWindow(window, NULL, NULL, &size, mem, &outside[i], 0, NULL, ULW_OPAQUE) && GetLastError() == ERROR_INVALID_PARAMETER;
    }
    minwine_own("a source rectangle that leaves the source", refused && at(120, 110, W, H) && halves() == 3);
    check("a part of the source", UpdateLayeredWindow(window, NULL, NULL, &part, mem, &half, 0, NULL, ULW_OPAQUE) && at(120, 110, W / 2, H));
    update(NULL, &size, mem, 0, NULL, ULW_OPAQUE);
    // Taken, although the source has none (run r2).
    HBITMAP one = CreateBitmap(W, H, 1, 1, NULL);
    SelectObject(mem, one);
    check("AC_SRC_ALPHA without an alpha channel", update(NULL, NULL, mem, 0, &solid, ULW_ALPHA));
    minwine_own("a one-bit source", update(NULL, NULL, mem, RGB(0, 0, 0), NULL, ULW_COLORKEY) && halves() == 0);
    SelectObject(mem, dib);
    DeleteObject(one);

    paint(0xFFFFFFFF, 0xFFFFFFFF);
    indirect();

    // Learn: after SetLayeredWindowAttributes the call fails until the style
    // is cleared and set again.
    check("SetLayeredWindowAttributes", SetLayeredWindowAttributes(window, 0, 200, LWA_ALPHA));
    check("update after it", !update(NULL, NULL, mem, 0, NULL, ULW_OPAQUE));
    SetWindowLongW(window, GWL_EXSTYLE, WS_EX_TOOLWINDOW);
    SetWindowLongW(window, GWL_EXSTYLE, WS_EX_TOOLWINDOW | WS_EX_LAYERED);
    minwine_own("update after the style is set again", update(NULL, NULL, mem, 0, NULL, ULW_OPAQUE) && halves() == 3);

    SelectObject(mem, old);
    DeleteObject(dib);
    DeleteDC(mem);
    DestroyWindow(window);
    end();
}
