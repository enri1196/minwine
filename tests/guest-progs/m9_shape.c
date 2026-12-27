// level: crt
// link: gdi32 user32
//
// GetDCEx, InvalidateRgn and ValidateRgn, SetWindowRgn, layered windows
// and ChangeWindowMessageFilterEx (M9 Task 46, D443), self-checking (case
// m9_shape). A window DC's visible region is read back with GetPixel,
// which answers CLR_INVALID outside it (Learn, GetPixel), and pixels drawn
// through one DC are read back through an unclipped one. Expected values
// are Learn's (GetDCEx, InvalidateRgn, SetWindowRgn, GetWindowRgn,
// SetLayeredWindowAttributes, GetLayeredWindowAttributes, "Layered
// Windows", ChangeWindowMessageFilterEx, CHANGEFILTERSTRUCT) and, where
// Learn names no error code or leaves a rule out, D443's. No native run
// yet; Wine 11.22 needs a display for every window and stubs
// ChangeWindowMessageFilterEx, so the case has no goldens.
//
// Prints "<check>: ok|FAIL" per check, then "shape selfcheck: pass|fail",
// and exits with the number of failures.
#include <stdio.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static HINSTANCE inst;

static int poschanging, poschanged;
static UINT posflags;
static int copydata;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_WINDOWPOSCHANGING:
        poschanging++;
        posflags = ((WINDOWPOS *)l)->flags;
        break;
    case WM_WINDOWPOSCHANGED:
        poschanged++;
        break;
    case WM_COPYDATA:
        copydata++;
        return TRUE;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        BeginPaint(h, &ps);
        EndPaint(h, &ps);
        return 0;
    }
    case WM_ERASEBKGND:
        return 1;
    }
    return DefWindowProcW(h, m, w, l);
}

static void reg(const wchar_t *name, UINT style) {
    WNDCLASSW wc = {0};
    wc.style = style;
    wc.lpfnWndProc = proc;
    wc.hInstance = inst;
    wc.lpszClassName = name;
    RegisterClassW(&wc);
}

static HWND top(DWORD ex, DWORD style, int w, int h) {
    return CreateWindowExW(ex, L"shape", L"s", WS_POPUP | style, 0, 0, w, h, NULL, NULL, inst, NULL);
}

static HWND child(const wchar_t *cls, DWORD ex, DWORD style, HWND parent, int x, int y, int w, int h) {
    return CreateWindowExW(ex, cls, L"c", WS_CHILD | WS_VISIBLE | style, x, y, w, h, parent, NULL, inst, NULL);
}

/// Whether (x, y) is in DC `d`'s visible region (GetPixel's CLR_INVALID).
static int vis(HDC d, int x, int y) {
    return GetPixel(d, x, y) != CLR_INVALID;
}

/// Whether region `r` holds point (x, y) (gdi32 has no PtInRegion here).
static int holds(HRGN r, int x, int y) {
    HRGN p = CreateRectRgn(x, y, x + 1, y + 1), t = CreateRectRgn(0, 0, 0, 0);
    int k = CombineRgn(t, r, p, RGN_AND);
    DeleteObject(p);
    DeleteObject(t);
    return k != NULLREGION && k != ERROR;
}

/// Whether `r` is still a region handle (gdi32 has no GetObjectType here).
static int alive(HRGN r) {
    HRGN t = CreateRectRgn(0, 0, 0, 0);
    int k = CombineRgn(t, r, NULL, RGN_COPY);
    DeleteObject(t);
    return k != ERROR;
}

static POINT screen(HWND h, int x, int y) {
    POINT p = {x, y};
    ClientToScreen(h, &p);
    return p;
}

// ------------------------------------------------------------ GetDCEx

static void getdcex_checks(void) {
    // P: no WS_CLIPCHILDREN. C1 at 10,10 50x40 above C2 at 40,20 50x40
    // (created first, so on top); they overlap at P's 40..60 x 20..50,
    // which is C2's client 0..20 x 0..30.
    HWND p = top(0, WS_VISIBLE, 200, 150);
    HWND c1 = child(L"shape", 0, 0, p, 10, 10, 50, 40);
    HWND c2 = child(L"shape", 0, 0, p, 40, 20, 50, 40);
    check("getdcex: windows", p && c1 && c2);

    HDC d = GetDCEx(p, NULL, DCX_CACHE);
    check("getdcex cache: a DC", d != NULL);
    check("getdcex cache: draws over the children", vis(d, 20, 20) && vis(d, 5, 5));
    ReleaseDC(p, d);
    d = GetDCEx(p, NULL, DCX_CACHE | DCX_CLIPCHILDREN);
    check("getdcex clipchildren: not over the children", !vis(d, 20, 20) && !vis(d, 60, 40) && vis(d, 5, 5) &&
                                                          vis(d, 150, 100));
    ReleaseDC(p, d);
    d = GetDC(p);
    check("getdc without WS_CLIPCHILDREN: over the children", vis(d, 20, 20));
    ReleaseDC(p, d);

    d = GetDCEx(c2, NULL, DCX_CACHE);
    check("getdcex of a child: over the sibling above", vis(d, 5, 5) && vis(d, 30, 30));
    check("getdcex of a child: not outside its client", !vis(d, -5, -5) && !vis(d, 50, 5));
    ReleaseDC(c2, d);
    d = GetDCEx(c2, NULL, DCX_CACHE | DCX_CLIPSIBLINGS);
    check("getdcex clipsiblings: not under the sibling above", !vis(d, 5, 5) && vis(d, 30, 30));
    ReleaseDC(c2, d);
    d = GetDC(c2);
    check("getdc without WS_CLIPSIBLINGS: under the sibling", vis(d, 5, 5));
    ReleaseDC(c2, d);

    // DCX_PARENTCLIP: the parent's visible region, the origin the child's.
    d = GetDCEx(c2, NULL, DCX_CACHE | DCX_PARENTCLIP);
    check("getdcex parentclip: draws outside the child", vis(d, -10, -10) && vis(d, 100, 80));
    SetPixel(d, -5, -5, RGB(0, 0, 255));
    ReleaseDC(c2, d);
    d = GetDCEx(p, NULL, DCX_CACHE);
    check("getdcex parentclip: the origin is the child's", GetPixel(d, 35, 15) == RGB(0, 0, 255));
    ReleaseDC(p, d);

    // DCX_WINDOW: the window rectangle, from the window's top-left.
    HWND c3 = child(L"shape", 0, WS_BORDER, p, 120, 10, 40, 30);
    d = GetDCEx(c3, NULL, DCX_CACHE | DCX_WINDOW);
    SetPixel(d, 0, 0, RGB(255, 0, 0));
    check("getdcex window: the frame too", vis(d, 0, 0) && vis(d, 39, 29) && !vis(d, 40, 30));
    ReleaseDC(c3, d);
    d = GetDCEx(c3, NULL, DCX_CACHE);
    check("getdcex client of a bordered child: not its border", !vis(d, -1, -1) && vis(d, 0, 0));
    ReleaseDC(c3, d);
    d = GetDCEx(p, NULL, DCX_CACHE);
    check("getdcex window: drawn at the window's top-left", GetPixel(d, 120, 10) == RGB(255, 0, 0));
    ReleaseDC(p, d);

    // DCX_INTERSECTRGN and DCX_EXCLUDERGN: a region in screen coordinates
    // the system owns and deletes after ReleaseDC.
    POINT o = screen(c2, 0, 0);
    HRGN r = CreateRectRgn(o.x, o.y, o.x + 10, o.y + 10);
    d = GetDCEx(c2, r, DCX_CACHE | DCX_INTERSECTRGN);
    check("getdcex intersectrgn: inside the region only", vis(d, 5, 5) && !vis(d, 20, 20));
    check("getdcex intersectrgn: the region lives until ReleaseDC", alive(r));
    ReleaseDC(c2, d);
    check("getdcex intersectrgn: the region is deleted at ReleaseDC", !alive(r));
    r = CreateRectRgn(o.x, o.y, o.x + 10, o.y + 10);
    d = GetDCEx(c2, r, DCX_CACHE | DCX_EXCLUDERGN);
    check("getdcex excludergn: outside the region only", !vis(d, 5, 5) && vis(d, 20, 20));
    ReleaseDC(c2, d);
    check("getdcex excludergn: the region is deleted at ReleaseDC", !alive(r));
    r = CreateRectRgn(0, 0, 5, 5);
    d = GetDCEx(c2, r, DCX_CACHE);
    ReleaseDC(c2, d);
    check("getdcex without a region flag: the region stays the caller's", alive(r));
    DeleteObject(r);

    // DCX_INTERSECTUPDATE, and DCX_VALIDATE with it (D443, memory).
    ValidateRect(c2, NULL);
    InvalidateRect(c2, &(RECT){0, 0, 10, 10}, FALSE);
    d = GetDCEx(c2, NULL, DCX_CACHE | DCX_INTERSECTUPDATE);
    check("getdcex intersectupdate: the update region only", vis(d, 5, 5) && !vis(d, 20, 20));
    ReleaseDC(c2, d);
    check("getdcex intersectupdate: the update region stays", GetUpdateRect(c2, NULL, FALSE));
    d = GetDCEx(c2, NULL, DCX_CACHE | DCX_INTERSECTUPDATE | DCX_VALIDATE);
    ReleaseDC(c2, d);
    check("getdcex intersectupdate with validate: validated", !GetUpdateRect(c2, NULL, FALSE));

    // DCX_LOCKWINDOWUPDATE draws while LockWindowUpdate holds the window.
    LockWindowUpdate(p);
    d = GetDC(c2);
    check("getdc under lockwindowupdate: draws nothing", !vis(d, 30, 30));
    ReleaseDC(c2, d);
    d = GetDCEx(c2, NULL, DCX_CACHE | DCX_LOCKWINDOWUPDATE);
    check("getdcex lockwindowupdate: draws", vis(d, 30, 30));
    ReleaseDC(c2, d);
    LockWindowUpdate(NULL);

    // DCX_NORESETATTRS: the attributes outlive ReleaseDC (seen when the
    // cache hands the same DC out again).
    d = GetDC(c2);
    SetTextColor(d, RGB(1, 2, 3));
    ReleaseDC(c2, d);
    HDC again = GetDC(c2);
    check("getdc: a released DC's attributes are reset", again != d || GetTextColor(again) == 0);
    ReleaseDC(c2, again);
    d = GetDCEx(c2, NULL, DCX_CACHE | DCX_NORESETATTRS);
    SetTextColor(d, RGB(1, 2, 3));
    ReleaseDC(c2, d);
    again = GetDC(c2);
    check("getdcex noresetattrs: the attributes stay", again != d || GetTextColor(again) == RGB(1, 2, 3));
    ReleaseDC(c2, again);

    // CS_OWNDC: GetDC's DC is the window's own; DCX_CACHE takes another.
    reg(L"shapeown", CS_OWNDC);
    HWND own = CreateWindowExW(0, L"shapeown", L"o", WS_POPUP | WS_VISIBLE, 0, 0, 50, 50, NULL, NULL, inst, NULL);
    HDC o1 = GetDC(own);
    ReleaseDC(own, o1);
    HDC o2 = GetDC(own);
    HDC o3 = GetDCEx(own, NULL, DCX_CACHE);
    check("cs_owndc: getdc returns the own DC", o1 && o1 == o2);
    check("cs_owndc: dcx_cache takes a cache DC", o3 && o3 != o1);
    ReleaseDC(own, o2);
    ReleaseDC(own, o3);
    DestroyWindow(own);

    // CS_PARENTDC: a child's GetDC draws in its parent's area, unless the
    // parent clips its children (D443).
    reg(L"shapepdc", CS_PARENTDC);
    HWND pc = child(L"shapepdc", 0, 0, p, 100, 100, 30, 30);
    d = GetDC(pc);
    check("cs_parentdc: getdc draws outside the child", vis(d, -5, -5) && vis(d, 5, 5));
    ReleaseDC(pc, d);
    HWND p2 = top(0, WS_VISIBLE | WS_CLIPCHILDREN, 100, 100);
    HWND pc2 = child(L"shapepdc", 0, 0, p2, 20, 20, 30, 30);
    d = GetDC(pc2);
    check("cs_parentdc under WS_CLIPCHILDREN: its own client only", !vis(d, -5, -5) && vis(d, 5, 5));
    ReleaseDC(pc2, d);
    d = GetDCEx(pc2, NULL, DCX_CACHE | DCX_PARENTCLIP);
    check("getdcex parentclip: the parent's WS_CLIPCHILDREN is ignored", vis(d, -5, -5) && vis(d, 5, 5));
    ReleaseDC(pc2, d);
    DestroyWindow(p2);

    SetLastError(0);
    check("getdcex of no window: NULL, ERROR_INVALID_WINDOW_HANDLE",
          GetDCEx((HWND)0x1234, NULL, DCX_CACHE) == NULL && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    d = GetDCEx(NULL, NULL, DCX_CACHE);
    check("getdcex of NULL: the screen's DC", d != NULL);
    ReleaseDC(NULL, d);
    DestroyWindow(p);
}

// ------------------------------------------------------------ InvalidateRgn

static void invalidatergn_checks(void) {
    HWND w = top(0, WS_VISIBLE, 100, 80);
    RECT b;
    ValidateRect(w, NULL);
    HRGN r1 = CreateRectRgn(10, 10, 20, 20), r2 = CreateRectRgn(30, 30, 40, 40);
    check("invalidatergn: nonzero", InvalidateRgn(w, r1, FALSE) != 0);
    InvalidateRgn(w, r2, TRUE);
    HRGN u = CreateRectRgn(0, 0, 0, 0);
    check("invalidatergn: the union, two rectangles", GetUpdateRgn(w, u, FALSE) == COMPLEXREGION);
    check("invalidatergn: in the first and second, not between",
          holds(u, 15, 15) && holds(u, 35, 35) && !holds(u, 25, 25));
    GetUpdateRect(w, &b, FALSE);
    check("invalidatergn: the bounds", b.left == 10 && b.top == 10 && b.right == 40 && b.bottom == 40);
    check("invalidatergn: the regions stay the caller's", alive(r1) && alive(r2));
    HRGN big = CreateRectRgn(-20, -20, 50, 50);
    InvalidateRgn(w, big, FALSE);
    GetUpdateRect(w, &b, FALSE);
    check("invalidatergn: clipped to the client", b.left == 0 && b.top == 0 && b.right == 50 && b.bottom == 50);
    InvalidateRgn(w, NULL, FALSE);
    GetUpdateRect(w, &b, FALSE);
    check("invalidatergn NULL: the whole client", b.left == 0 && b.top == 0 && b.right == 100 && b.bottom == 80);
    HRGN left = CreateRectRgn(0, 0, 50, 80);
    check("validatergn: nonzero", ValidateRgn(w, left) != 0);
    GetUpdateRect(w, &b, FALSE);
    check("validatergn: the rest", b.left == 50 && b.top == 0 && b.right == 100 && b.bottom == 80);
    ValidateRgn(w, NULL);
    check("validatergn NULL: nothing left", GetUpdateRgn(w, u, FALSE) == NULLREGION);
    SetLastError(0);
    check("invalidatergn of no window: nonzero, ERROR_INVALID_WINDOW_HANDLE",
          InvalidateRgn((HWND)0x1234, r1, FALSE) != 0 && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);

    // Children: included unless the parent has WS_CLIPCHILDREN, as
    // InvalidateRect (Learn, RedrawWindow).
    HWND c = child(L"shape", 0, 0, w, 10, 10, 30, 30);
    ValidateRect(w, NULL);
    ValidateRect(c, NULL);
    InvalidateRgn(w, r1, FALSE);
    GetUpdateRect(c, &b, FALSE);
    check("invalidatergn: a child under the region too", b.left == 0 && b.top == 0 && b.right == 10 &&
                                                          b.bottom == 10);
    HWND w2 = top(0, WS_VISIBLE | WS_CLIPCHILDREN, 100, 80);
    HWND c2 = child(L"shape", 0, 0, w2, 10, 10, 30, 30);
    ValidateRect(w2, NULL);
    ValidateRect(c2, NULL);
    InvalidateRgn(w2, r1, FALSE);
    check("invalidatergn under WS_CLIPCHILDREN: not the child", !GetUpdateRect(c2, NULL, FALSE));
    DeleteObject(r1);
    DeleteObject(r2);
    DeleteObject(big);
    DeleteObject(left);
    DeleteObject(u);
    DestroyWindow(w);
    DestroyWindow(w2);
}

// ------------------------------------------------------------ SetWindowRgn

static void setwindowrgn_checks(void) {
    HWND w = top(0, WS_VISIBLE, 100, 80);
    HRGN r = CreateRectRgn(0, 0, 50, 80);
    poschanging = poschanged = 0;
    posflags = 0;
    check("setwindowrgn: nonzero", SetWindowRgn(w, r, TRUE) != 0);
    check("setwindowrgn: WM_WINDOWPOSCHANGING and WM_WINDOWPOSCHANGED", poschanging == 1 && poschanged == 1);
    UINT keep = SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
    check("setwindowrgn: no move, size, z-order or activation", (posflags & keep) == keep);
    check("setwindowrgn: the system owns the region (not deleted)", alive(r));
    HRGN g = CreateRectRgn(0, 0, 0, 0);
    RECT b;
    check("getwindowrgn: a rectangle", GetWindowRgn(w, g) == SIMPLEREGION && holds(g, 49, 10) && !holds(g, 50, 10));
    check("getwindowrgnbox: its bounds", GetWindowRgnBox(w, &b) == SIMPLEREGION && b.left == 0 && b.top == 0 &&
                                             b.right == 50 && b.bottom == 80);
    HDC d = GetDC(w);
    check("setwindowrgn: the client DC is clipped to it", vis(d, 10, 10) && !vis(d, 60, 10));
    ReleaseDC(w, d);
    d = GetWindowDC(w);
    check("setwindowrgn: the window DC too", vis(d, 10, 10) && !vis(d, 60, 10));
    ReleaseDC(w, d);
    POINT in = screen(w, 10, 10), out = screen(w, 60, 10);
    check("setwindowrgn: windowfrompoint inside", WindowFromPoint(in) == w);
    check("setwindowrgn: windowfrompoint outside passes", WindowFromPoint(out) != w);

    poschanging = 0;
    posflags = 0;
    check("setwindowrgn NULL: nonzero", SetWindowRgn(w, NULL, FALSE) != 0);
    check("setwindowrgn without redraw: SWP_NOREDRAW", poschanging == 1 && (posflags & SWP_NOREDRAW));
    check("setwindowrgn NULL: the old region is deleted", !alive(r));
    check("getwindowrgn without a region: ERROR", GetWindowRgn(w, g) == ERROR);
    check("getwindowrgnbox without a region: ERROR", GetWindowRgnBox(w, &b) == ERROR);
    d = GetDC(w);
    check("setwindowrgn NULL: the whole client again", vis(d, 60, 10));
    ReleaseDC(w, d);
    SetLastError(0);
    HRGN r2 = CreateRectRgn(0, 0, 10, 10);
    check("setwindowrgn of no window: 0, ERROR_INVALID_WINDOW_HANDLE",
          !SetWindowRgn((HWND)0x1234, r2, FALSE) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    check("setwindowrgn of no window: the region stays the caller's", alive(r2));

    // A child's region: its DCs, its parent's WS_CLIPCHILDREN DC and the
    // hit test follow it.
    HWND p = top(0, WS_VISIBLE | WS_CLIPCHILDREN, 100, 80);
    HWND c = child(L"shape", 0, 0, p, 0, 0, 40, 40);
    SetWindowRgn(c, r2, TRUE);
    d = GetDC(c);
    check("child region: its DC is clipped", vis(d, 5, 5) && !vis(d, 30, 30));
    ReleaseDC(c, d);
    d = GetDC(p);
    check("child region: the parent draws where the child is not", !vis(d, 5, 5) && vis(d, 30, 30));
    ReleaseDC(p, d);
    check("child region: windowfrompoint inside", WindowFromPoint(screen(p, 5, 5)) == c);
    check("child region: windowfrompoint outside is the parent", WindowFromPoint(screen(p, 30, 30)) == p);
    DestroyWindow(p);
    check("child region: deleted with the window", !alive(r2));
    DeleteObject(g);
    DestroyWindow(w);
}

// ------------------------------------------------------------ layered

static void layered_checks(void) {
    COLORREF key = 0;
    BYTE alpha = 0;
    DWORD flags = 0;
    HWND plain = top(0, WS_VISIBLE, 60, 60);
    SetLastError(0);
    check("slwa of a window that is not layered: FALSE, ERROR_INVALID_PARAMETER",
          !SetLayeredWindowAttributes(plain, 0, 128, LWA_ALPHA) && GetLastError() == ERROR_INVALID_PARAMETER);
    DestroyWindow(plain);

    HWND l = top(WS_EX_LAYERED, WS_VISIBLE, 60, 60);
    check("layered: made, visible", l && IsWindowVisible(l));
    SetLastError(0);
    check("glwa before slwa: FALSE", !GetLayeredWindowAttributes(l, &key, &alpha, &flags));
    check("slwa: TRUE", SetLayeredWindowAttributes(l, RGB(255, 0, 255), 128, LWA_ALPHA | LWA_COLORKEY));
    check("glwa: what was set", GetLayeredWindowAttributes(l, &key, &alpha, &flags) && key == RGB(255, 0, 255) &&
                                    alpha == 128 && flags == (LWA_ALPHA | LWA_COLORKEY));
    check("glwa: NULL pointers", GetLayeredWindowAttributes(l, NULL, NULL, NULL));
    SetLastError(0);
    check("slwa with an unknown flag: FALSE, ERROR_INVALID_PARAMETER",
          !SetLayeredWindowAttributes(l, 0, 255, 4) && GetLastError() == ERROR_INVALID_PARAMETER);
    check("slwa with no flags: TRUE", SetLayeredWindowAttributes(l, 0, 255, 0));
    SetLayeredWindowAttributes(l, 0, 200, LWA_ALPHA);
    LONG_PTR ex = GetWindowLongPtrW(l, GWL_EXSTYLE);
    SetWindowLongPtrW(l, GWL_EXSTYLE, ex & ~WS_EX_LAYERED);
    check("WS_EX_LAYERED cleared: glwa FALSE", !GetLayeredWindowAttributes(l, &key, &alpha, &flags));
    SetWindowLongPtrW(l, GWL_EXSTYLE, ex);
    check("WS_EX_LAYERED set again: the attributes are gone", !GetLayeredWindowAttributes(l, &key, &alpha, &flags));
    check("slwa after it: TRUE", SetLayeredWindowAttributes(l, 0, 255, LWA_ALPHA));
    DestroyWindow(l);

    // Layered child windows (Windows 8 and later): nothing shown before
    // SetLayeredWindowAttributes or at alpha 0; colour-keyed and alpha-0
    // parts and WS_EX_TRANSPARENT let the mouse through (Learn, "Layered
    // Windows"). One without attributes takes the mouse all the same: so a
    // top-level one did in native run r2 (52106714478, D1419); for a child
    // that is inferred.
    HWND p = top(0, WS_VISIBLE | WS_CLIPCHILDREN, 120, 80);
    HWND lc = child(L"shape", WS_EX_LAYERED, 0, p, 0, 0, 40, 40);
    check("layered child: made", lc != NULL);
    HDC d = GetDC(lc);
    check("layered child before slwa: its DC draws nothing", !vis(d, 5, 5));
    ReleaseDC(lc, d);
    d = GetDC(p);
    check("layered child before slwa: the parent draws there", vis(d, 5, 5));
    ReleaseDC(p, d);
    check("layered child before slwa: the mouse finds it", WindowFromPoint(screen(p, 5, 5)) == lc);
    SetLayeredWindowAttributes(lc, 0, 255, LWA_ALPHA);
    d = GetDC(lc);
    check("layered child at alpha 255: its DC draws", vis(d, 5, 5));
    ReleaseDC(lc, d);
    d = GetDC(p);
    check("layered child at alpha 255: the parent does not draw there", !vis(d, 5, 5));
    ReleaseDC(p, d);
    check("layered child at alpha 255: the mouse stops", WindowFromPoint(screen(p, 5, 5)) == lc);
    SetLayeredWindowAttributes(lc, 0, 0, LWA_ALPHA);
    d = GetDC(lc);
    check("layered child at alpha 0: draws nothing", !vis(d, 5, 5));
    ReleaseDC(lc, d);
    check("layered child at alpha 0: the mouse passes", WindowFromPoint(screen(p, 5, 5)) == p);

    HWND kc = child(L"shape", WS_EX_LAYERED, 0, p, 50, 0, 40, 40);
    SetLayeredWindowAttributes(kc, RGB(1, 2, 3), 255, LWA_COLORKEY);
    d = GetDC(kc);
    RECT half = {0, 0, 20, 40}, rest = {20, 0, 40, 40};
    HBRUSH kb = CreateSolidBrush(RGB(1, 2, 3)), wb = CreateSolidBrush(RGB(200, 200, 200));
    FillRect(d, &half, kb);
    FillRect(d, &rest, wb);
    ReleaseDC(kc, d);
    check("colour key: the keyed half lets the mouse through", WindowFromPoint(screen(p, 55, 10)) == p);
    check("colour key: the rest stops it", WindowFromPoint(screen(p, 80, 10)) == kc);
    DeleteObject(kb);
    DeleteObject(wb);

    HWND tc = child(L"shape", WS_EX_LAYERED | WS_EX_TRANSPARENT, 0, p, 0, 45, 40, 30);
    SetLayeredWindowAttributes(tc, 0, 255, LWA_ALPHA);
    check("WS_EX_TRANSPARENT layered: the mouse passes", WindowFromPoint(screen(p, 5, 50)) == p);
    DestroyWindow(p);
}

// ------------------------------------------------------------ ChangeWindowMessageFilterEx

static void filter_checks(void) {
    HWND w = top(0, 0, 50, 50);
    CHANGEFILTERSTRUCT cfs = {sizeof cfs, 99};
    check("allow: TRUE, MSGFLTINFO_NONE",
          ChangeWindowMessageFilterEx(w, WM_COPYDATA, MSGFLT_ALLOW, &cfs) && cfs.ExtStatus == MSGFLTINFO_NONE);
    cfs.ExtStatus = 99;
    check("allow again: MSGFLTINFO_ALREADYALLOWED_FORWND", ChangeWindowMessageFilterEx(w, WM_COPYDATA, MSGFLT_ALLOW, &cfs) &&
                                                               cfs.ExtStatus == MSGFLTINFO_ALREADYALLOWED_FORWND);
    cfs.ExtStatus = 99;
    check("disallow: TRUE, MSGFLTINFO_NONE", ChangeWindowMessageFilterEx(w, WM_COPYDATA, MSGFLT_DISALLOW, &cfs) &&
                                                 cfs.ExtStatus == MSGFLTINFO_NONE);
    cfs.ExtStatus = 99;
    check("disallow again: MSGFLTINFO_ALREADYDISALLOWED_FORWND",
          ChangeWindowMessageFilterEx(w, WM_COPYDATA, MSGFLT_DISALLOW, &cfs) &&
              cfs.ExtStatus == MSGFLTINFO_ALREADYDISALLOWED_FORWND);
    // The process's own messages are never filtered (UIPI is between
    // integrity levels; minwine has one).
    COPYDATASTRUCT cd = {1, 0, NULL};
    copydata = 0;
    check("a disallowed message from this process still arrives",
          SendMessageW(w, WM_COPYDATA, 0, (LPARAM)&cd) == TRUE && copydata == 1);
    cfs.ExtStatus = 99;
    check("reset: TRUE, MSGFLTINFO_NONE",
          ChangeWindowMessageFilterEx(w, 0, MSGFLT_RESET, &cfs) && cfs.ExtStatus == MSGFLTINFO_NONE);
    cfs.ExtStatus = 99;
    check("disallow after reset: MSGFLTINFO_NONE", ChangeWindowMessageFilterEx(w, WM_COPYDATA, MSGFLT_DISALLOW, &cfs) &&
                                                       cfs.ExtStatus == MSGFLTINFO_NONE);
    check("no CHANGEFILTERSTRUCT: TRUE", ChangeWindowMessageFilterEx(w, WM_DROPFILES, MSGFLT_ALLOW, NULL));
    CHANGEFILTERSTRUCT small = {4, 0};
    SetLastError(0);
    check("a short cbSize: FALSE, ERROR_INVALID_PARAMETER",
          !ChangeWindowMessageFilterEx(w, WM_COPYDATA, MSGFLT_ALLOW, &small) && GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    check("an unknown action: FALSE, ERROR_INVALID_PARAMETER",
          !ChangeWindowMessageFilterEx(w, WM_COPYDATA, 3, NULL) && GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    check("no window: FALSE, ERROR_INVALID_WINDOW_HANDLE",
          !ChangeWindowMessageFilterEx((HWND)0x1234, WM_COPYDATA, MSGFLT_ALLOW, NULL) &&
              GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    DestroyWindow(w);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    inst = GetModuleHandleW(NULL);
    reg(L"shape", 0);
    getdcex_checks();
    invalidatergn_checks();
    setwindowrgn_checks();
    layered_checks();
    filter_checks();
    printf("shape selfcheck: %s\n", fails ? "fail" : "pass");
    return fails;
}
