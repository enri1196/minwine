// level: kernel32-only
// link: user32 gdi32 imm32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// The user32 and imm32 structures a program hands over or reads back,
// self-checking (case user32_selfcheck, D688 rule 13: coverage before the
// typed-memory migration, so a wrong field offset fails here):
// GetWindowInfo's WINDOWINFO, FlashWindowEx's FLASHWINFO, EnumProps(Ex)'s
// names and handles, DrawTextExW's DRAWTEXTPARAMS, BeginDeferWindowPos,
// DeferWindowPos and EndDeferWindowPos, Get/SetWindowPlacement's
// WINDOWPLACEMENT, the edit control's EM_SETTABSTOPS, EM_REPLACESEL,
// EM_GETHANDLE and EM_SETHANDLE, the calls an EM_SETWORDBREAKPROC
// procedure gets (Ctrl+Left, Ctrl+Right, the double click),
// MessageBoxIndirectW's MSGBOXPARAMSW and its HELPINFO, imm32's
// Imm{Get,Set}CompositionFont{A,W} (LOGFONTA/W) and ImmLockIMC's
// INPUTCONTEXT.
//
// Each check's comment says where its expected value comes from:
// "documented relation (Learn)" is a relation Learn or the SDK headers
// state; "natively observed (<run> <line>)" is a value a native probe run
// in the repository printed. Nothing else is called Windows behaviour. No
// native run of this program yet.
//
// Prints "FAIL <name> got <value> want <value>" for a difference, then
// "user32 selfcheck: pass|fail", and exits with the number of failures.

#include "k32.h"
#include <imm.h>

static int failures;
static HMODULE self;
static HWND top_a, top_b;

static void expect(const char *name, long long got, long long want) {
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static void fill(void *p, unsigned n, unsigned char v) {
    volatile unsigned char *b = p;
    while (n--)
        *b++ = v;
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static int bsame(const void *a, const void *b, unsigned n) {
    const unsigned char *x = a, *y = b;
    for (unsigned i = 0; i < n; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

/// The guard bytes after a structure are all `v`.
static int untouched(const unsigned char *g, unsigned n, unsigned char v) {
    for (unsigned i = 0; i < n; i++)
        if (g[i] != v)
            return 0;
    return 1;
}

static void pump(void) {
    MSG m;
    for (int i = 0; i < 20; i++) {
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        Sleep(5);
    }
}

static int ncactivate_b;

static LRESULT CALLBACK wnd_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_NCACTIVATE && h == top_b)
        ncactivate_b++;
    return DefWindowProcW(h, m, wp, lp);
}

/// A window rectangle in `parent`'s client coordinates.
static RECT in_parent(HWND h, HWND parent) {
    RECT r;
    GetWindowRect(h, &r);
    MapWindowPoints(0, parent, (POINT *)&r, 2);
    return r;
}

static void out_rect(long long l, long long t, long long r, long long b) {
    dec(l);
    out(",");
    dec(t);
    out(",");
    dec(r);
    out(",");
    dec(b);
}

static void expect_rect(const char *name, const RECT *got, int l, int t, int r, int b) {
    if (got->left != l || got->top != t || got->right != r || got->bottom != b) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        out_rect(got->left, got->top, got->right, got->bottom);
        out(" want ");
        out_rect(l, t, r, b);
        out("\n");
    }
}

// ------------------------------------------------------------ GetWindowInfo

static struct {
    WINDOWINFO wi;
    unsigned char guard[16];
} winfo;

static void window_info(void) {
    _Static_assert(sizeof(WINDOWINFO) == 60, "WINDOWINFO is 60 bytes (winuser.h)");
    fill(&winfo, sizeof winfo, 0xA5);
    winfo.wi.cbSize = sizeof winfo.wi;
    // Documented relation (Learn, GetWindowInfo and WINDOWINFO): TRUE, the
    // window and client rectangles in screen coordinates, the GWL_STYLE
    // and GWL_EXSTYLE values, WS_ACTIVECAPTION when the window is active,
    // the class atom; the 60 bytes of WINDOWINFO and nothing past them.
    expect("windowinfo-ret", GetWindowInfo(top_a, &winfo.wi), 1);
    expect("windowinfo-cbsize-kept", winfo.wi.cbSize, 60);
    RECT wr, cr;
    GetWindowRect(top_a, &wr);
    expect_rect("windowinfo-rcwindow", &winfo.wi.rcWindow, wr.left, wr.top, wr.right, wr.bottom);
    GetClientRect(top_a, &cr);
    MapWindowPoints(top_a, 0, (POINT *)&cr, 2);
    expect_rect("windowinfo-rcclient", &winfo.wi.rcClient, cr.left, cr.top, cr.right, cr.bottom);
    expect("windowinfo-style", winfo.wi.dwStyle, (DWORD)GetWindowLongW(top_a, GWL_STYLE));
    expect("windowinfo-exstyle", winfo.wi.dwExStyle, (DWORD)GetWindowLongW(top_a, GWL_EXSTYLE));
    expect("windowinfo-status", winfo.wi.dwWindowStatus, GetActiveWindow() == top_a ? WS_ACTIVECAPTION : 0);
    expect("windowinfo-atom", winfo.wi.atomWindowType, (ATOM)GetClassLongPtrW(top_a, GCW_ATOM));
    // Documented relation (Learn, WINDOWINFO): the border sizes and the
    // creator version are filled in (no value is documented for them).
    expect("windowinfo-cxborders-written", winfo.wi.cxWindowBorders != 0xA5A5A5A5u, 1);
    expect("windowinfo-cyborders-written", winfo.wi.cyWindowBorders != 0xA5A5A5A5u, 1);
    expect("windowinfo-version-written", winfo.wi.wCreatorVersion != 0xA5A5, 1);
    expect("windowinfo-guard", untouched(winfo.guard, sizeof winfo.guard, 0xA5), 1);
}

// ------------------------------------------------------------ FlashWindowEx

static void flash(void) {
    _Static_assert(sizeof(FLASHWINFO) == 32, "FLASHWINFO is 32 bytes (winuser.h)");
    FLASHWINFO fw;
    fill(&fw, sizeof fw, 0);
    fw.cbSize = sizeof fw;
    fw.hwnd = top_b;
    fw.dwFlags = FLASHW_ALL;
    fw.uCount = 1;
    fw.dwTimeout = 0x7777;
    ncactivate_b = 0;
    // Natively observed (task26 focus probe r3, desk-flash 32768 and
    // desk-flash-trace B.ncact:0): FLASHW_ALL on a window shown without
    // activation answers 0x8000 and sends it WM_NCACTIVATE.
    expect("flash-all", FlashWindowEx(&fw), 0x8000);
    expect("flash-all-ncactivate", ncactivate_b > 0, 1);
    // Natively observed (r3 desk-flash-stop 0): FLASHW_STOP answers 0.
    fw.dwFlags = FLASHW_STOP;
    expect("flash-stop", FlashWindowEx(&fw), 0);
    // Natively observed (r3 desk-flash-bad-size 0 87, desk-flash-garbage
    // 0 87): a wrong cbSize, and a window that does not exist, fail with
    // ERROR_INVALID_PARAMETER.
    fw.cbSize = 4;
    SetLastError(0);
    expect("flash-bad-size", FlashWindowEx(&fw), 0);
    expect("flash-bad-size-error", GetLastError(), ERROR_INVALID_PARAMETER);
    fw.cbSize = sizeof fw;
    fw.hwnd = (HWND)(ULONG_PTR)0x12345678;
    SetLastError(0);
    expect("flash-garbage-window", FlashWindowEx(&fw), 0);
    expect("flash-garbage-window-error", GetLastError(), ERROR_INVALID_PARAMETER);
}

// ------------------------------------------------------------ EnumProps

static const WCHAR *const prop_names[3] = {L"U32SelfOne", L"U32SelfTwo", L"U32SelfThree"};
static const char *const prop_names_a[3] = {"U32SelfOne", "U32SelfTwo", "U32SelfThree"};
static int prop_seen[3], prop_wrong, prop_calls, prop_stop_after;

static int prop_index_w(const WCHAR *name) {
    if ((ULONG_PTR)name <= 0xFFFF)
        return -1;
    for (int i = 0; i < 3; i++)
        if (wsame(name, prop_names[i]))
            return i;
    return -1;
}

static void prop_visit(HWND h, int i, HANDLE v) {
    prop_calls++;
    if (h != top_a)
        prop_wrong++;
    if (i >= 0) {
        prop_seen[i]++;
        if (v != (HANDLE)(ULONG_PTR)(0x1100 + i))
            prop_wrong++;
    }
}

static BOOL CALLBACK prop_ex_w(HWND h, LPWSTR name, HANDLE v, ULONG_PTR data) {
    prop_visit(h, prop_index_w(name), v);
    if (data != 0xC0FFEE)
        prop_wrong++;
    return prop_calls != prop_stop_after;
}

static BOOL CALLBACK prop_w(HWND h, LPCWSTR name, HANDLE v) {
    prop_visit(h, prop_index_w(name), v);
    return TRUE;
}

static BOOL CALLBACK prop_a(HWND h, LPCSTR name, HANDLE v) {
    int i = -1;
    if ((ULONG_PTR)name > 0xFFFF)
        for (int k = 0; k < 3; k++)
            if (same(name, prop_names_a[k]))
                i = k;
    prop_visit(h, i, v);
    return TRUE;
}

static void prop_reset(int stop_after) {
    for (int i = 0; i < 3; i++)
        prop_seen[i] = 0;
    prop_wrong = 0;
    prop_calls = 0;
    prop_stop_after = stop_after;
}

static void props(void) {
    for (int i = 0; i < 3; i++)
        SetPropW(top_a, prop_names[i], (HANDLE)(ULONG_PTR)(0x1100 + i));
    // Documented relation (Learn, EnumPropsEx, PropEnumProcEx): every
    // property once, with its name, its handle and the caller's data; the
    // value is the callback's last answer (TRUE). The window may have
    // properties of the system's too, which are not counted.
    prop_reset(-1);
    expect("enumpropsex-ret", EnumPropsExW(top_a, prop_ex_w, 0xC0FFEE), 1);
    for (int i = 0; i < 3; i++)
        expect("enumpropsex-seen-once", prop_seen[i], 1);
    expect("enumpropsex-wrong", prop_wrong, 0);
    // Documented relation (Learn, EnumProps, PropEnumProc): the same
    // through EnumPropsW and, with ANSI names, EnumPropsA.
    prop_reset(-1);
    expect("enumprops-w-ret", EnumPropsW(top_a, prop_w), 1);
    for (int i = 0; i < 3; i++)
        expect("enumprops-w-seen-once", prop_seen[i], 1);
    expect("enumprops-w-wrong", prop_wrong, 0);
    prop_reset(-1);
    expect("enumprops-a-ret", EnumPropsA(top_a, prop_a), 1);
    for (int i = 0; i < 3; i++)
        expect("enumprops-a-seen-once", prop_seen[i], 1);
    expect("enumprops-a-wrong", prop_wrong, 0);
    // Documented relation (Learn, PropEnumProcEx): FALSE stops the
    // enumeration, and is the value returned.
    prop_reset(1);
    expect("enumpropsex-stopped-ret", EnumPropsExW(top_a, prop_ex_w, 0xC0FFEE), 0);
    expect("enumpropsex-stopped-calls", prop_calls, 1);
    for (int i = 0; i < 3; i++)
        RemovePropW(top_a, prop_names[i]);
}

// ------------------------------------------------------------ DrawTextExW

/// GetPixel, not the DIB's bits: GDI may batch (Learn, CreateDIBSection).
static int ink_at(HDC dc, int x, int h) {
    for (int y = 0; y < h; y++)
        if ((GetPixel(dc, x, y) & 0xFFFFFF) != 0xFFFFFF)
            return 1;
    return 0;
}

static int ink_first_col(HDC dc, int w, int h) {
    for (int x = 0; x < w; x++)
        if (ink_at(dc, x, h))
            return x;
    return -1;
}

static int ink_last_col(HDC dc, int w, int h) {
    for (int x = w - 1; x >= 0; x--)
        if (ink_at(dc, x, h))
            return x;
    return -1;
}

static int calc_width(HDC dc, const WCHAR *s, int tab_length, DRAWTEXTPARAMS *dp) {
    fill(dp, sizeof *dp, 0);
    dp->cbSize = sizeof *dp;
    dp->iTabLength = tab_length;
    dp->uiLengthDrawn = 0xA5A5A5A5u;
    RECT r = {0, 0, 0, 0};
    DrawTextExW(dc, (LPWSTR)s, -1, &r, DT_CALCRECT | DT_SINGLELINE | DT_EXPANDTABS | DT_TABSTOP | DT_NOPREFIX, dp);
    return r.right - r.left;
}

static void draw_text_ex(void) {
    _Static_assert(sizeof(DRAWTEXTPARAMS) == 20, "DRAWTEXTPARAMS is 20 bytes (winuser.h)");
    enum { W = 200, H = 40 };
    BITMAPINFO bi;
    fill(&bi, sizeof bi, 0);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = W;
    bi.bmiHeader.biHeight = -H;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    void *bits = 0;
    HDC dc = CreateCompatibleDC(0);
    HBITMAP bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &bits, 0, 0);
    expect("drawtextex-dib", dc && bmp && bits, 1);
    if (!(dc && bmp && bits))
        return;
    HGDIOBJ old_bmp = SelectObject(dc, bmp);
    HGDIOBJ old_font = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
    TEXTMETRICW tm;
    GetTextMetricsW(dc, &tm);
    DRAWTEXTPARAMS dp;
    // Documented relation (Learn, DRAWTEXTPARAMS iTabLength): tab stops
    // every iTabLength average character widths, so 8 puts "y" 4 average
    // widths further than 4 does.
    int w4 = calc_width(dc, L"x\ty", 4, &dp);
    // Documented relation (Learn, DRAWTEXTPARAMS uiLengthDrawn): the
    // characters processed, here all 3; natively observed too (task26
    // focus probe r3 help-drawtextex-length 3, for "a\tb").
    expect("drawtextex-length-drawn", dp.uiLengthDrawn, 3);
    int w8 = calc_width(dc, L"x\ty", 8, &dp);
    expect("drawtextex-tab-length", w8 - w4, 4 * tm.tmAveCharWidth);
    // Documented relation (Learn, DRAWTEXTPARAMS iLeftMargin and
    // iRightMargin): the text keeps its margins from the rectangle's
    // edges. Each margin is at least its value in pixels (Learn counts
    // them in average character widths), so the ink starts at or after
    // the left margin and ends before the right one.
    SetTextColor(dc, RGB(0, 0, 0));
    SetBkMode(dc, TRANSPARENT);
    for (int side = 0; side < 2; side++) {
        PatBlt(dc, 0, 0, W, H, WHITENESS);
        fill(&dp, sizeof dp, 0);
        dp.cbSize = sizeof dp;
        if (side == 0)
            dp.iLeftMargin = 40;
        else
            dp.iRightMargin = 40;
        RECT r = {0, 0, W, H};
        int h = DrawTextExW(dc, (LPWSTR)L"HH", -1, &r, DT_SINGLELINE | DT_NOPREFIX | (side ? DT_RIGHT : DT_LEFT), &dp);
        expect(side ? "drawtextex-right-margin-ret" : "drawtextex-left-margin-ret", h > 0, 1);
        if (side == 0)
            expect("drawtextex-left-margin", ink_first_col(dc, W, H) >= 40, 1);
        else
            expect("drawtextex-right-margin", (unsigned)ink_last_col(dc, W, H) < W - 40, 1);
        expect(side ? "drawtextex-right-length-drawn" : "drawtextex-left-length-drawn", dp.uiLengthDrawn, 2);
    }
    SelectObject(dc, old_font);
    SelectObject(dc, old_bmp);
    DeleteObject(bmp);
    DeleteDC(dc);
}

// ------------------------------------------------------------ DeferWindowPos

static HWND child(DWORD style, const WCHAR *cls, int x, int y, int cx, int cy) {
    return CreateWindowExW(0, cls, L"", WS_CHILD | WS_VISIBLE | style, x, y, cx, cy, top_a, 0, self, 0);
}

static void defer(void) {
    HWND c1 = child(0, L"U32SelfCheck", 0, 0, 10, 10);
    HWND c2 = child(0, L"U32SelfCheck", 0, 0, 10, 10);
    HWND c3 = child(0, L"U32SelfCheck", 70, 80, 12, 13);
    // Documented relation (Learn, DeferWindowPos, EndDeferWindowPos): each
    // window ends at the place and size its entry gives (a child's in its
    // parent's client coordinates), SWP_NOSIZE keeping the size; the
    // HDWP grows past the count BeginDeferWindowPos was given.
    HDWP d = BeginDeferWindowPos(1);
    expect("defer-begin", d != 0, 1);
    d = DeferWindowPos(d, c1, 0, 5, 6, 30, 20, SWP_NOZORDER | SWP_NOACTIVATE);
    expect("defer-c1", d != 0, 1);
    d = DeferWindowPos(d, c2, 0, 40, 50, 25, 15, SWP_NOZORDER | SWP_NOACTIVATE);
    expect("defer-c2", d != 0, 1);
    d = DeferWindowPos(d, c3, 0, 90, 4, 999, 999, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE);
    expect("defer-c3", d != 0, 1);
    expect("defer-end", EndDeferWindowPos(d), 1);
    RECT r = in_parent(c1, top_a);
    expect_rect("defer-c1-rect", &r, 5, 6, 35, 26);
    r = in_parent(c2, top_a);
    expect_rect("defer-c2-rect", &r, 40, 50, 65, 65);
    r = in_parent(c3, top_a);
    expect_rect("defer-c3-rect-nosize", &r, 90, 4, 102, 17);
    DestroyWindow(c3);
    DestroyWindow(c2);
    DestroyWindow(c1);
}

// ------------------------------------------------------------ placement

static struct {
    WINDOWPLACEMENT wp;
    unsigned char guard[16];
} place;

static void placement(void) {
    _Static_assert(sizeof(WINDOWPLACEMENT) == 44, "WINDOWPLACEMENT is 44 bytes (winuser.h)");
    HWND c = child(0, L"U32SelfCheck", 0, 0, 10, 10);
    WINDOWPLACEMENT w;
    fill(&w, sizeof w, 0);
    w.length = sizeof w;
    w.showCmd = SW_SHOWNORMAL;
    w.ptMinPosition.x = w.ptMinPosition.y = -1;
    w.ptMaxPosition.x = w.ptMaxPosition.y = -1;
    SetRect(&w.rcNormalPosition, 7, 8, 47, 38);
    // Documented relation (Learn, SetWindowPlacement and WINDOWPLACEMENT):
    // a window in its normal state takes rcNormalPosition (a child's in
    // its parent's client coordinates); GetWindowPlacement gives back
    // that rectangle and SW_SHOWNORMAL, in the 44 bytes of the structure.
    expect("place-set", SetWindowPlacement(c, &w), 1);
    RECT r = in_parent(c, top_a);
    expect_rect("place-set-moved", &r, 7, 8, 47, 38);
    fill(&place, sizeof place, 0xA5);
    place.wp.length = sizeof place.wp;
    expect("place-get", GetWindowPlacement(c, &place.wp), 1);
    expect("place-get-length", place.wp.length, 44);
    expect("place-get-showcmd", place.wp.showCmd, SW_SHOWNORMAL);
    expect_rect("place-get-normal", &place.wp.rcNormalPosition, 7, 8, 47, 38);
    expect("place-get-guard", untouched(place.guard, sizeof place.guard, 0xA5), 1);
    // Documented relation (Learn, WINDOWPLACEMENT showCmd and
    // rcNormalPosition): a maximized window reports SW_SHOWMAXIMIZED and
    // keeps its restored rectangle.
    ShowWindow(c, SW_SHOWMAXIMIZED);
    fill(&place, sizeof place, 0xA5);
    place.wp.length = sizeof place.wp;
    expect("place-max-get", GetWindowPlacement(c, &place.wp), 1);
    expect("place-max-showcmd", place.wp.showCmd, SW_SHOWMAXIMIZED);
    expect_rect("place-max-normal", &place.wp.rcNormalPosition, 7, 8, 47, 38);
    ShowWindow(c, SW_RESTORE);
    r = in_parent(c, top_a);
    expect_rect("place-restored", &r, 7, 8, 47, 38);
    DestroyWindow(c);
}

// ------------------------------------------------------------ edit control

static int pos_x(HWND e, int i) {
    return (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, i, 0));
}

static WCHAR text_buf[64];

static void edit(void) {
    HWND e = child(ES_MULTILINE | ES_AUTOHSCROLL, L"Edit", 10, 10, 300, 60);
    expect("edit-made", e != 0, 1);
    if (!e)
        return;
    // Documented relation (Learn, EM_SETTABSTOPS): one value sets a stop
    // every that many dialog template units, wParam 0 the default of 32;
    // several set each stop. Dialog units scale linearly, so "b" after a
    // tab is twice as far from the line start with 32 as with 16, and the
    // second of the stops 16 and 48 is three times as far as the first.
    SetWindowTextW(e, L"a\tb");
    int x0 = pos_x(e, 0);
    INT stops[2] = {16, 48};
    expect("edit-tabstops-16", SendMessageW(e, EM_SETTABSTOPS, 1, (LPARAM)stops), 1);
    int x16 = pos_x(e, 2) - x0;
    expect("edit-tabstops-16-past-a", x16 > pos_x(e, 1) - x0 && pos_x(e, 1) > x0, 1);
    INT every32 = 32;
    expect("edit-tabstops-32", SendMessageW(e, EM_SETTABSTOPS, 1, (LPARAM)&every32), 1);
    int x32 = pos_x(e, 2) - x0;
    expect("edit-tabstops-interval", x32, 2 * x16);
    expect("edit-tabstops-default", SendMessageW(e, EM_SETTABSTOPS, 0, 0), 1);
    expect("edit-tabstops-default-32", pos_x(e, 2) - x0, x32);
    SetWindowTextW(e, L"a\tb\tc");
    expect("edit-tabstops-two", SendMessageW(e, EM_SETTABSTOPS, 2, (LPARAM)stops), 1);
    int b = pos_x(e, 2) - x0, c = pos_x(e, 4) - x0;
    expect("edit-tabstops-first", b, x16);
    expect("edit-tabstops-second", c, 3 * x16);
    // Documented relation (Learn, EM_REPLACESEL), natively observed too
    // (task26 focus probe r3 ctl-edit-text-after-replace hXYlo).
    SetWindowTextW(e, L"hello");
    SendMessageW(e, EM_SETSEL, 1, 3);
    SendMessageW(e, EM_REPLACESEL, TRUE, (LPARAM)L"XY");
    GetWindowTextW(e, text_buf, 64);
    expect("edit-replacesel", wsame(text_buf, L"hXYlo"), 1);
    // Documented relation (Learn, EM_GETHANDLE): the handle of the text's
    // memory; LocalLock gives the text, NUL-terminated.
    HLOCAL h = (HLOCAL)SendMessageW(e, EM_GETHANDLE, 0, 0);
    expect("edit-gethandle", h != 0, 1);
    if (h) {
        const WCHAR *p = LocalLock(h);
        expect("edit-gethandle-text", p && wsame(p, L"hXYlo"), 1);
        LocalUnlock(h);
    }
    // Documented relation (Learn, EM_SETHANDLE): the program's LOCAL
    // block becomes the text, and EM_GETHANDLE gives it back. The control
    // keeps it (it is freed with the window). Natively observed too
    // (native run ctl-defects r1, docs/m9-evidence/ctl-defects-r1-windows,
    // D714): EM_SETHANDLE answers 1, and the old handle, the control's own
    // buffer here, stays valid with its text for the program to free.
    HLOCAL mine = LocalAlloc(LMEM_MOVEABLE | LMEM_ZEROINIT, 64);
    WCHAR *q = LocalLock(mine);
    static const WCHAR set[] = L"set text";
    for (int i = 0; set[i]; i++)
        q[i] = set[i];
    LocalUnlock(mine);
    expect("edit-sethandle-result", SendMessageW(e, EM_SETHANDLE, (WPARAM)mine, 0), 1);
    expect("edit-sethandle-gethandle", (long long)(ULONG_PTR)SendMessageW(e, EM_GETHANDLE, 0, 0),
           (long long)(ULONG_PTR)mine);
    fill(text_buf, sizeof text_buf, 0);
    GetWindowTextW(e, text_buf, 64);
    expect("edit-sethandle-text", wsame(text_buf, set), 1);
    expect("edit-sethandle-length", GetWindowTextLengthW(e), 8);
    if (h) {
        SetLastError(0);
        expect("edit-sethandle-old-flags", LocalFlags(h), 0);
        const WCHAR *old = LocalLock(h);
        expect("edit-sethandle-old-text", old && wsame(old, L"hXYlo"), 1);
        if (old)
            LocalUnlock(h);
        SetLastError(0);
        expect("edit-sethandle-old-free", LocalFree(h) == 0, 1);
        expect("edit-sethandle-old-free-error", GetLastError(), 0);
    }
    DestroyWindow(e);
}

// ------------------------------------------------------------ EM_SETWORDBREAKPROC

// Natively observed (native run ctl-defects r1,
// docs/m9-evidence/ctl-defects-r1-windows, m9_ctl_defects_probe's
// `user32.wb-*` lines; D712, D713): the calls an EM_SETWORDBREAKPROC
// procedure gets from Ctrl+Left, Ctrl+Right and a double click, and the
// selections after them, with the probe's texts, carets and procedure
// (spaces are the only delimiters), so every expected value below is one
// the run printed.

#define WB_MAX 8
static struct {
    int code, ich, cch, at_text;
} wb_calls[WB_MAX];
static int wb_ncalls;
static const WCHAR *wb_text = L"";

/// Whether `n` bytes at `p` are committed, readable memory.
static int wb_readable(const void *p, SIZE_T n) {
    const char *a = p;
    while (n) {
        MEMORY_BASIC_INFORMATION mi;
        fill(&mi, sizeof mi, 0);
        if (!VirtualQuery(a, &mi, sizeof mi) || mi.State != MEM_COMMIT)
            return 0;
        DWORD pr = mi.Protect & 0xFF;
        if (mi.Protect & PAGE_GUARD || pr == PAGE_NOACCESS || pr == PAGE_EXECUTE || pr == 0)
            return 0;
        SIZE_T left = (SIZE_T)((const char *)mi.BaseAddress + mi.RegionSize - a);
        if (left >= n)
            return 1;
        a += left;
        n -= left;
    }
    return 1;
}

/// The probe's procedure: it records each call (and whether `lpch` holds
/// the window's text from its first unit) and answers as the probe's did.
static int CALLBACK wb_proc(LPWSTR lpch, int ich, int cch, int code) {
    int ok = lpch && (ULONG_PTR)lpch >= 0x10000 && cch > 0 && wb_readable(lpch, (SIZE_T)cch * sizeof(WCHAR));
    if (wb_ncalls < WB_MAX) {
        int at = ok;
        for (int i = 0; at && i < cch; i++)
            if (lpch[i] != wb_text[i] || !wb_text[i])
                at = 0;
        wb_calls[wb_ncalls].code = code;
        wb_calls[wb_ncalls].ich = ich;
        wb_calls[wb_ncalls].cch = cch;
        wb_calls[wb_ncalls].at_text = at;
    }
    wb_ncalls++;
    int i = ich;
    switch (code) {
    case WB_ISDELIMITER:
        return ok && ich >= 0 && ich < cch && lpch[ich] == L' ';
    case WB_LEFT:
        if (!ok)
            return 0;
        if (i > cch)
            i = cch;
        while (i > 0 && lpch[i - 1] == L' ')
            i--;
        while (i > 0 && lpch[i - 1] != L' ')
            i--;
        return i;
    case WB_RIGHT:
        if (!ok)
            return 0;
        if (i < 0)
            i = 0;
        while (i < cch && lpch[i] != L' ')
            i++;
        while (i < cch && lpch[i] == L' ')
            i++;
        return i;
    default:
        return 0;
    }
}

/// The check name `a-b-c-d` (parts may be NULL) in a static buffer.
static char wb_name_buf[96];

static const char *wb_name(const char *a, const char *b, const char *c, const char *d) {
    const char *parts[4] = {a, b, c, d};
    int n = 0;
    for (int i = 0; i < 4; i++) {
        if (!parts[i])
            continue;
        if (n)
            wb_name_buf[n++] = '-';
        for (const char *p = parts[i]; *p && n < (int)sizeof wb_name_buf - 2; p++)
            wb_name_buf[n++] = *p;
    }
    wb_name_buf[n] = 0;
    return wb_name_buf;
}

/// The calls since the last reset are `n` (code, ich) pairs over the
/// whole text (`cch` its length, `lpch` its first unit).
static void wb_expect_calls(const char *ctl, const char *what, int n, const int *codes, const int *ichs, int cch) {
    static const char *const idx[WB_MAX] = {"call0", "call1", "call2", "call3", "call4", "call5", "call6", "call7"};
    expect(wb_name("wb", ctl, what, "calls"), wb_ncalls, n);
    for (int i = 0; i < n && i < wb_ncalls && i < WB_MAX; i++) {
        expect(wb_name("wb", ctl, what, idx[i]), wb_calls[i].code, codes[i]);
        expect(wb_name("wb", ctl, what, idx[i]), wb_calls[i].ich, ichs[i]);
        expect(wb_name("wb", ctl, what, idx[i]), wb_calls[i].cch, cch);
        expect(wb_name("wb", ctl, what, idx[i]), wb_calls[i].at_text, 1);
    }
}

static void wb_expect_sel(const char *ctl, const char *what, HWND e, int a, int b) {
    DWORD s = 0, en = 0;
    SendMessageW(e, EM_GETSEL, (WPARAM)&s, (LPARAM)&en);
    expect(wb_name("wb", ctl, what, "sel-start"), s, a);
    expect(wb_name("wb", ctl, what, "sel-end"), en, b);
}

/// A key down with Ctrl held (the keyboard state set as the probe sets it).
static void wb_ctrl_key(HWND e, WPARAM vk, LPARAM lp) {
    BYTE ks[256];
    GetKeyboardState(ks);
    BYTE c = ks[VK_CONTROL], lc = ks[VK_LCONTROL];
    ks[VK_CONTROL] = 0x80;
    ks[VK_LCONTROL] = 0x80;
    SetKeyboardState(ks);
    SendMessageW(e, WM_KEYDOWN, vk, lp);
    ks[VK_CONTROL] = c;
    ks[VK_LCONTROL] = lc;
    SetKeyboardState(ks);
}

/// A double click on character `pos`, as the probe makes it.
static void wb_dblclk(HWND e, int pos) {
    LRESULT p = SendMessageW(e, EM_POSFROMCHAR, pos, 0);
    int x = 2, y = 2;
    if (p != -1) {
        x = (short)LOWORD(p) + 1;
        y = (short)HIWORD(p) + 2;
    }
    LPARAM xy = MAKELPARAM(x, y);
    SendMessageW(e, WM_LBUTTONDOWN, MK_LBUTTON, xy);
    SendMessageW(e, WM_LBUTTONUP, 0, xy);
    SendMessageW(e, WM_LBUTTONDBLCLK, MK_LBUTTON, xy);
    SendMessageW(e, WM_LBUTTONUP, 0, xy);
    if (GetCapture() == e)
        ReleaseCapture();
}

/// One control: an empty text, then `text` with the caret at `pos`. With
/// text, WB_LEFT at the caret answers 6 and WB_RIGHT at 7 answers `end`.
static void wb_control(const char *ctl, DWORD style, const WCHAR *text, int pos, int end) {
    HWND e = CreateWindowExW(WS_EX_CLIENTEDGE, L"Edit", L"", WS_CHILD | WS_VISIBLE | style, 10, 10, 220, 80, top_a, 0,
                             self, 0);
    expect(wb_name("wb", ctl, "made", 0), e != 0, 1);
    if (!e)
        return;
    SetFocus(e);
    pump();
    wb_text = L"";
    SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)wb_proc);
    // An empty text: no call, the selection stays at 0 (D712; the run's
    // `empty.*.calls=0` and `sel=0,0`).
    SendMessageW(e, EM_SETSEL, 0, 0);
    wb_ncalls = 0;
    wb_ctrl_key(e, VK_LEFT, 0x014B0001);
    expect(wb_name("wb", ctl, "empty-ctrl-left", "calls"), wb_ncalls, 0);
    wb_expect_sel(ctl, "empty-ctrl-left", e, 0, 0);
    wb_ncalls = 0;
    wb_ctrl_key(e, VK_RIGHT, 0x014D0001);
    expect(wb_name("wb", ctl, "empty-ctrl-right", "calls"), wb_ncalls, 0);
    wb_expect_sel(ctl, "empty-ctrl-right", e, 0, 0);
    wb_ncalls = 0;
    wb_dblclk(e, 0);
    expect(wb_name("wb", ctl, "empty-dblclk", "calls"), wb_ncalls, 0);
    wb_expect_sel(ctl, "empty-dblclk", e, 0, 0);
    // With text (D713): Ctrl+Left asks WB_LEFT at the caret then WB_RIGHT
    // at 7 and goes to 6; Ctrl+Right asks WB_ISDELIMITER, WB_LEFT and
    // WB_RIGHT at 7 and goes to the end; a double click asks WB_LEFT then
    // WB_RIGHT at 7 and selects 6 to the end.
    wb_text = text;
    SetWindowTextW(e, text);
    int cch = 0;
    while (text[cch])
        cch++;
    const int lr[2] = {WB_LEFT, WB_RIGHT}, dlr[3] = {WB_ISDELIMITER, WB_LEFT, WB_RIGHT};
    const int at2[2] = {pos, 7}, at3[3] = {pos, pos, 7};
    SendMessageW(e, EM_SETSEL, pos, pos);
    wb_ncalls = 0;
    wb_ctrl_key(e, VK_LEFT, 0x014B0001);
    wb_expect_calls(ctl, "ctrl-left", 2, lr, at2, cch);
    wb_expect_sel(ctl, "ctrl-left", e, 6, 6);
    SendMessageW(e, EM_SETSEL, pos, pos);
    wb_ncalls = 0;
    wb_ctrl_key(e, VK_RIGHT, 0x014D0001);
    wb_expect_calls(ctl, "ctrl-right", 3, dlr, at3, cch);
    wb_expect_sel(ctl, "ctrl-right", e, end, end);
    SendMessageW(e, EM_SETSEL, pos, pos);
    wb_ncalls = 0;
    wb_dblclk(e, pos);
    wb_expect_calls(ctl, "dblclk", 2, lr, at2, cch);
    wb_expect_sel(ctl, "dblclk", e, 6, end);
    wb_text = L"";
    DestroyWindow(e);
    pump();
}

static void word_break(void) {
    // Run ctl-defects r1: `user32.wb-single.*` (caret 8, WB_RIGHT(7) 11)
    // and `user32.wb-multi.*` (caret 14, WB_RIGHT(7) 18).
    wb_control("single", ES_AUTOHSCROLL, L"alpha beta gamma", 8, 11);
    wb_control("multi", ES_MULTILINE | ES_AUTOVSCROLL, L"alpha beta\r\ngamma delta", 14, 18);
}

// ------------------------------------------------------------ MessageBoxIndirectW

static const WCHAR box_caption[] = L"U32 Selfcheck Box";
static const WCHAR box_text[] = L"U32 selfcheck text";
static int box_found, box_owner_ok, box_text_ok, help_calls, help_size, help_context_ok;
static HANDLE box_done;

static BOOL CALLBACK box_child(HWND h, LPARAM lp) {
    (void)lp;
    static WCHAR t[64];
    fill(t, sizeof t, 0);
    GetWindowTextW(h, t, 64);
    if (wsame(t, box_text))
        box_text_ok = 1;
    return TRUE;
}

static void CALLBACK box_help(LPHELPINFO hi) {
    help_calls++;
    help_size = hi->cbSize;
    help_context_ok = hi->dwContextId == (DWORD_PTR)0x12345678ABull;
}

static DWORD WINAPI box_thread(void *p) {
    (void)p;
    HWND b = 0;
    for (int i = 0; i < 100 && !b; i++) {
        Sleep(50);
        b = FindWindowW(L"#32770", box_caption);
    }
    box_found = b != 0;
    if (b) {
        box_owner_ok = GetWindow(b, GW_OWNER) == top_a;
        EnumChildWindows(b, box_child, 0);
        PostMessageW(b, WM_COMMAND, MAKEWPARAM(IDHELP, BN_CLICKED), (LPARAM)GetDlgItem(b, IDHELP));
        Sleep(300);
        PostMessageW(b, WM_COMMAND, MAKEWPARAM(IDNO, BN_CLICKED), (LPARAM)GetDlgItem(b, IDNO));
        Sleep(300);
        // Whatever ends the box, should IDNO not have.
        static const WPARAM fb[] = {IDCANCEL, IDOK, IDYES};
        for (int i = 0; i < 3 && IsWindow(b); i++) {
            PostMessageW(b, WM_COMMAND, fb[i], 0);
            Sleep(300);
        }
    }
    SetEvent(box_done);
    return 0;
}

static void message_box_indirect(void) {
    _Static_assert(sizeof(MSGBOXPARAMSW) == 80, "MSGBOXPARAMSW is 80 bytes (winuser.h)");
    _Static_assert(sizeof(HELPINFO) == 40, "HELPINFO is 40 bytes (winuser.h)");
    MSGBOXPARAMSW mp;
    fill(&mp, sizeof mp, 0);
    mp.cbSize = sizeof mp;
    mp.hwndOwner = top_a;
    mp.hInstance = self;
    mp.lpszText = box_text;
    mp.lpszCaption = box_caption;
    mp.dwStyle = MB_YESNO | MB_HELP;
    mp.dwContextHelpId = (DWORD_PTR)0x12345678ABull;
    mp.lpfnMsgBoxCallback = box_help;
    box_done = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, box_thread, 0, 0, 0);
    int r = MessageBoxIndirectW(&mp);
    WaitForSingleObject(box_done, 10000);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    CloseHandle(box_done);
    // Documented relation (Learn, MessageBoxIndirectW and MSGBOXPARAMSW):
    // a box with the caption, the text and the owner given; MB_YESNO's No
    // button ends it with IDNO; MB_HELP's Help button calls
    // lpfnMsgBoxCallback with a HELPINFO (40 bytes) carrying
    // dwContextHelpId.
    expect("msgboxindirect-found-by-caption", box_found, 1);
    expect("msgboxindirect-owner", box_owner_ok, 1);
    expect("msgboxindirect-text", box_text_ok, 1);
    expect("msgboxindirect-help-calls", help_calls, 1);
    expect("msgboxindirect-help-cbsize", help_size, sizeof(HELPINFO));
    expect("msgboxindirect-help-context", help_context_ok, 1);
    expect("msgboxindirect-result", r, IDNO);
}

// ------------------------------------------------------------ imm32

/// INPUTCONTEXT (immdev.h, which the toolchain lacks), x64.
typedef struct {
    HWND hWnd;
    BOOL fOpen;
    POINT ptStatusWndPos;
    POINT ptSoftKbdPos;
    DWORD fdwConversion;
    DWORD fdwSentence;
    union {
        LOGFONTA A;
        LOGFONTW W;
    } lfFont;
    COMPOSITIONFORM cfCompForm;
    CANDIDATEFORM cfCandForm[4];
    HANDLE hCompStr;
    HANDLE hCandInfo;
    HANDLE hGuideLine;
    HANDLE hPrivate;
    DWORD dwNumMsgBuf;
    HANDLE hMsgBuf;
    DWORD fdwInit;
    DWORD dwReserve[3];
} input_context;

_Static_assert(__builtin_offsetof(input_context, fOpen) == 8, "INPUTCONTEXT.fOpen");
_Static_assert(__builtin_offsetof(input_context, ptStatusWndPos) == 12, "INPUTCONTEXT.ptStatusWndPos");
_Static_assert(__builtin_offsetof(input_context, fdwConversion) == 28, "INPUTCONTEXT.fdwConversion");
_Static_assert(__builtin_offsetof(input_context, lfFont) == 36, "INPUTCONTEXT.lfFont");
_Static_assert(__builtin_offsetof(input_context, cfCompForm) == 128, "INPUTCONTEXT.cfCompForm");
_Static_assert(__builtin_offsetof(input_context, hCompStr) == 288, "INPUTCONTEXT.hCompStr");

typedef input_context *(WINAPI *lock_imc_fn)(HIMC);
typedef BOOL(WINAPI *unlock_imc_fn)(HIMC);

static int face_is(const WCHAR *f, const char *want) {
    while (*want && *f == (WCHAR)(unsigned char)*want)
        f++, want++;
    return *f == 0 && *want == 0;
}

static void copy_a(char *d, const char *s) {
    while ((*d++ = *s++))
        ;
}

static void imm(void) {
    HMODULE m = GetModuleHandleW(L"imm32.dll");
    lock_imc_fn lock = (lock_imc_fn)(void *)GetProcAddress(m, "ImmLockIMC");
    unlock_imc_fn unlock = (unlock_imc_fn)(void *)GetProcAddress(m, "ImmUnlockIMC");
    expect("imm-lock-exports", lock && unlock, 1);
    HIMC c = ImmCreateContext();
    expect("imm-create", c != 0, 1);
    if (!(c && lock && unlock))
        return;
    // Documented relation (Learn, ImmSetCompositionFontW and
    // ImmGetCompositionFontW): the LOGFONTW set is the one read back,
    // field for field; natively observed for the height and face (task27
    // keyboard probe r4 imm-font-after -17 Arial).
    static LOGFONTW lw, back_w;
    fill(&lw, sizeof lw, 0);
    lw.lfHeight = -17;
    lw.lfWidth = 3;
    lw.lfEscapement = 5;
    lw.lfOrientation = 7;
    lw.lfWeight = FW_BOLD;
    lw.lfItalic = 1;
    lw.lfUnderline = 1;
    lw.lfCharSet = DEFAULT_CHARSET;
    lw.lfOutPrecision = OUT_TT_PRECIS;
    lw.lfQuality = CLEARTYPE_QUALITY;
    lw.lfPitchAndFamily = FF_SWISS | VARIABLE_PITCH;
    static const WCHAR arial[] = L"Arial";
    for (int i = 0; arial[i]; i++)
        lw.lfFaceName[i] = arial[i];
    expect("imm-font-set-w", ImmSetCompositionFontW(c, &lw), 1);
    fill(&back_w, sizeof back_w, 0xA5);
    expect("imm-font-get-w", ImmGetCompositionFontW(c, &back_w), 1);
    expect("imm-font-w-roundtrip", bsame(&lw, &back_w, sizeof lw), 1);
    // Documented relation (immdev.h INPUTCONTEXT; Learn, ImmLockIMC): the
    // context's state: its composition font, open status, status window
    // position and conversion modes as set. A context made by
    // ImmCreateContext has no window: natively observed (r4 imm-ictx-new
    // hwnd=0).
    input_context *ic = lock(c);
    expect("imm-lock", ic != 0, 1);
    if (ic) {
        expect("imm-ictx-new-hwnd", (long long)(ULONG_PTR)ic->hWnd, 0);
        expect("imm-ictx-font-w", bsame(&ic->lfFont.W, &lw, sizeof lw), 1);
        unlock(c);
    }
    expect("imm-open-set", ImmSetOpenStatus(c, TRUE), 1);
    POINT sp = {7, 8};
    expect("imm-status-set", ImmSetStatusWindowPos(c, &sp), 1);
    expect("imm-conversion-set", ImmSetConversionStatus(c, IME_CMODE_NATIVE | IME_CMODE_FULLSHAPE, IME_SMODE_AUTOMATIC),
           1);
    COMPOSITIONFORM cf;
    fill(&cf, sizeof cf, 0);
    cf.dwStyle = CFS_POINT;
    cf.ptCurrentPos.x = 5;
    cf.ptCurrentPos.y = 6;
    expect("imm-compwindow-set", ImmSetCompositionWindow(c, &cf), 1);
    ic = lock(c);
    expect("imm-lock-again", ic != 0, 1);
    if (ic) {
        expect("imm-ictx-open", ic->fOpen, TRUE);
        expect("imm-ictx-status-x", ic->ptStatusWndPos.x, 7);
        expect("imm-ictx-status-y", ic->ptStatusWndPos.y, 8);
        expect("imm-ictx-conversion", ic->fdwConversion, IME_CMODE_NATIVE | IME_CMODE_FULLSHAPE);
        expect("imm-ictx-sentence", ic->fdwSentence, IME_SMODE_AUTOMATIC);
        expect("imm-ictx-compform-style", ic->cfCompForm.dwStyle, CFS_POINT);
        expect("imm-ictx-compform-x", ic->cfCompForm.ptCurrentPos.x, 5);
        expect("imm-ictx-compform-y", ic->cfCompForm.ptCurrentPos.y, 6);
        unlock(c);
    }
    expect("imm-open-clear", ImmSetOpenStatus(c, FALSE), 1);
    ic = lock(c);
    if (ic) {
        expect("imm-ictx-closed", ic->fOpen, FALSE);
        unlock(c);
    }
    // Documented relation (Learn, ImmSetCompositionFontA and
    // ImmGetCompositionFontA): the LOGFONTA set is the one read back, and
    // the W form and the locked context show the same font.
    static LOGFONTA la, back_a;
    fill(&la, sizeof la, 0);
    la.lfHeight = -19;
    la.lfWeight = FW_NORMAL;
    la.lfCharSet = ANSI_CHARSET;
    la.lfPitchAndFamily = FF_MODERN | FIXED_PITCH;
    copy_a(la.lfFaceName, "Courier New");
    expect("imm-font-set-a", ImmSetCompositionFontA(c, &la), 1);
    fill(&back_a, sizeof back_a, 0xA5);
    expect("imm-font-get-a", ImmGetCompositionFontA(c, &back_a), 1);
    expect("imm-font-a-roundtrip", bsame(&la, &back_a, sizeof la), 1);
    fill(&back_w, sizeof back_w, 0xA5);
    expect("imm-font-get-w-after-a", ImmGetCompositionFontW(c, &back_w), 1);
    expect("imm-font-w-after-a-height", back_w.lfHeight, -19);
    expect("imm-font-w-after-a-charset", back_w.lfCharSet, ANSI_CHARSET);
    expect("imm-font-w-after-a-face", face_is(back_w.lfFaceName, "Courier New"), 1);
    ic = lock(c);
    if (ic) {
        expect("imm-ictx-font-after-a-height", ic->lfFont.W.lfHeight, -19);
        expect("imm-ictx-font-after-a-face", face_is(ic->lfFont.W.lfFaceName, "Courier New"), 1);
        unlock(c);
    }
    ImmDestroyContext(c);
    // Natively observed (r4 imm-ictx hwnd=A): a window's default context,
    // locked, names the window.
    HIMC wc = ImmGetContext(top_a);
    if (wc) {
        ic = lock(wc);
        expect("imm-ictx-window-lock", ic != 0, 1);
        if (ic) {
            expect("imm-ictx-window-hwnd", ic->hWnd == top_a, 1);
            unlock(wc);
        }
        ImmReleaseContext(top_a, wc);
    } else {
        expect("imm-getcontext", 0, 1);
    }
}

void entry(void) {
    self = GetModuleHandleW(0);
    WNDCLASSW wc;
    fill(&wc, sizeof wc, 0);
    wc.lpfnWndProc = wnd_proc;
    wc.hInstance = self;
    wc.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"U32SelfCheck";
    expect("register", RegisterClassW(&wc) != 0, 1);
    top_a = CreateWindowExW(0, L"U32SelfCheck", L"A", WS_OVERLAPPEDWINDOW, 60, 60, 420, 260, 0, 0, self, 0);
    top_b = CreateWindowExW(0, L"U32SelfCheck", L"B", WS_OVERLAPPEDWINDOW, 120, 120, 200, 150, 0, 0, self, 0);
    expect("windows-made", top_a && top_b, 1);
    ShowWindow(top_a, SW_SHOW);
    ShowWindow(top_b, SW_SHOWNOACTIVATE);
    pump();
    window_info();
    flash();
    props();
    draw_text_ex();
    defer();
    placement();
    edit();
    word_break();
    imm();
    message_box_indirect();
    DestroyWindow(top_b);
    DestroyWindow(top_a);
    out(failures ? "user32 selfcheck: fail\n" : "user32 selfcheck: pass\n");
    ExitProcess(failures);
}
