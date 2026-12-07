// level: kernel32-only
// link: comctl32 user32 gdi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// comctl32's window classes Notepad++'s main window needs (D440),
// self-checking, one mode a class (the argument): `tab`
// (SysTabControl32), `toolbar` (ToolbarWindow32), `tooltip`
// (tooltips_class32), `status` (msctls_statusbar32), `rebar`
// (ReBarWindow32) and `trackbar` (msctls_trackbar32, D743). Each mode registers the class's family with
// InitCommonControlsEx, creates the control in a visible parent window,
// and checks its messages and their answers, the notifications its parent
// gets (WM_NOTIFY, WM_COMMAND, WM_DRAWITEM), and pixels of the classic
// look read back from a memory DC the control prints into
// (WM_PRINT/WM_PRINTCLIENT). The expected values are Windows'
// documentation (Learn), never metrics it does not document.
//
// A difference prints "FAIL <name> got <value> want <value>"; the mode
// ends with "cc <mode>: pass|fail" and exits with the number of failures.
// Every line prints relations, never handles or addresses.

#include "k32.h"
#include <commctrl.h>

static int failures;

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

static void expect_true(const char *name, int ok) {
    expect(name, ok != 0, 1);
}

static void zero(void *p, unsigned n) {
    volatile unsigned char *b = p;
    while (n--)
        *b++ = 0;
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static int wlen(const WCHAR *s) {
    int n = 0;
    while (s[n])
        n++;
    return n;
}

// ------------------------------------------------------------ the parent

/// What the parent saw.
#define MAX_EVENTS 64
static struct {
    UINT msg;
    int code;
    UINT_PTR id;
    HWND from;
    DWORD_PTR item;
    DWORD_PTR data;
    UINT state;
} ev[MAX_EVENTS];
static int nev;
/// Answers the parent gives.
static int veto_selchanging;
static LRESULT custom_prepaint;
static LRESULT dropdown_answer;
static LRESULT thumbpos_answer;
/// The colour the parent paints in WM_PRINTCLIENT (0: none), which a
/// TBS_TRANSPARENTBKGND trackbar shows as its background.
static COLORREF parent_print;

static void record(UINT msg, int code, UINT_PTR id, HWND from, DWORD_PTR item, DWORD_PTR data, UINT state) {
    if (nev < MAX_EVENTS) {
        ev[nev].msg = msg;
        ev[nev].code = code;
        ev[nev].id = id;
        ev[nev].from = from;
        ev[nev].item = item;
        ev[nev].data = data;
        ev[nev].state = state;
        nev++;
    }
}

/// The index of the first event `msg` with `code` from `from` at or after
/// `start`, or -1.
static int find_ev(int start, UINT msg, int code, HWND from) {
    for (int i = start; i < nev; i++)
        if (ev[i].msg == msg && ev[i].code == code && (!from || ev[i].from == from))
            return i;
    return -1;
}

static int count_ev(UINT msg, int code) {
    int n = 0;
    for (int i = 0; i < nev; i++)
        if (ev[i].msg == msg && ev[i].code == code)
            n++;
    return n;
}

static LRESULT CALLBACK parent_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_NOTIFY) {
        NMHDR *n = (NMHDR *)lp;
        int code = (int)n->code;
        DWORD_PTR item = 0, data = 0;
        UINT state = 0;
        if (code == NM_CUSTOMDRAW) {
            NMCUSTOMDRAW *cd = (NMCUSTOMDRAW *)lp;
            item = cd->dwItemSpec;
            data = cd->uItemState;
            state = cd->dwDrawStage;
            record(m, code, n->idFrom, n->hwndFrom, item, data, state);
            if (cd->dwDrawStage == CDDS_PREPAINT)
                return custom_prepaint;
            return CDRF_DODEFAULT;
        }
        if (code == NM_CLICK || code == NM_RCLICK || code == NM_DBLCLK) {
            NMMOUSE *nm = (NMMOUSE *)lp;
            item = nm->dwItemSpec;
            data = nm->dwItemData;
        }
        if (code == TBN_DROPDOWN)
            item = (DWORD_PTR)((NMTOOLBARW *)lp)->iItem;
        if (code == TCN_KEYDOWN) {
            // Packed (commctrl.h's pshpack1.h): wVKey at 24, flags at 26.
            NMTCKEYDOWN *k = (NMTCKEYDOWN *)lp;
            item = k->wVKey;
            data = k->flags;
        }
        if (code == RBN_CHEVRONPUSHED) {
            NMREBARCHEVRON *c = (NMREBARCHEVRON *)lp;
            item = c->uBand;
            data = c->wID;
        }
        if (code == RBN_DELETINGBAND || code == RBN_DELETEDBAND) {
            NMREBAR *r = (NMREBAR *)lp;
            item = r->uBand;
            data = r->wID;
            state = r->dwMask;
        }
        if (code == TTN_SHOW || code == TTN_POP)
            item = n->idFrom;
        if (code == NM_TOOLTIPSCREATED)
            data = ((NMTOOLTIPSCREATED *)lp)->hwndToolTips != 0;
        if (code == TRBN_THUMBPOSCHANGING) {
            NMTRBTHUMBPOSCHANGING *t = (NMTRBTHUMBPOSCHANGING *)lp;
            item = t->dwPos;
            data = (DWORD_PTR)t->nReason;
        }
        record(m, code, n->idFrom, n->hwndFrom, item, data, state);
        if (code == TRBN_THUMBPOSCHANGING)
            return thumbpos_answer;
        if (code == TCN_SELCHANGING)
            return veto_selchanging;
        if (code == TBN_DROPDOWN)
            return dropdown_answer;
        return 0;
    }
    if (m == WM_COMMAND) {
        record(m, HIWORD(wp), LOWORD(wp), (HWND)lp, 0, 0, 0);
        return 0;
    }
    if (m == WM_HSCROLL || m == WM_VSCROLL) {
        // A trackbar's: the code, the position (high word), the trackbar.
        record(m, LOWORD(wp), HIWORD(wp), (HWND)lp, 0, 0, 0);
        return 0;
    }
    if (m == WM_PRINTCLIENT && parent_print) {
        RECT r;
        GetClientRect(h, &r);
        HBRUSH br = CreateSolidBrush(parent_print);
        FillRect((HDC)wp, &r, br);
        DeleteObject(br);
        return 0;
    }
    if (m == WM_DRAWITEM) {
        DRAWITEMSTRUCT *d = (DRAWITEMSTRUCT *)lp;
        record(m, (int)d->CtlType, d->CtlID, d->hwndItem, d->itemID, d->itemData, d->itemState);
        return TRUE;
    }
    return DefWindowProcW(h, m, wp, lp);
}

static HWND parent;

static HWND make_parent(void) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = parent_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"cc_controls_parent";
    wc.hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1);
    RegisterClassExW(&wc);
    HWND h = CreateWindowExW(0, L"cc_controls_parent", L"cc_controls", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 480,
                             320, 0, 0, GetModuleHandleW(0), 0);
    UpdateWindow(h);
    return h;
}

static void pump(void) {
    MSG msg;
    while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

static void init_family(const char *name, DWORD icc, const WCHAR *cls) {
    INITCOMMONCONTROLSEX ic;
    ic.dwSize = sizeof ic;
    ic.dwICC = icc;
    InitCommonControlsEx(&ic);
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    // Found with no instance once its family is registered (r3
    // cc-class-*), and with the program's own instance (a global class).
    expect_true(name, GetClassInfoExW(0, cls, &wc) != 0);
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    expect_true("class-found-by-program-instance", GetClassInfoExW(GetModuleHandleW(0), cls, &wc) != 0);
}

/// The control printed (background and client) into a memory DC of the
/// client's size; the pixel at (x, y), or -1.
static COLORREF printed_pixel(HWND h, int x, int y) {
    RECT r;
    GetClientRect(h, &r);
    HDC screen = GetDC(h);
    HDC dc = CreateCompatibleDC(screen);
    HBITMAP bm = CreateCompatibleBitmap(screen, r.right > 0 ? r.right : 1, r.bottom > 0 ? r.bottom : 1);
    HGDIOBJ old = SelectObject(dc, bm);
    SendMessageW(h, WM_PRINT, (WPARAM)dc, PRF_ERASEBKGND | PRF_CLIENT);
    COLORREF c = GetPixel(dc, x, y);
    SelectObject(dc, old);
    DeleteObject(bm);
    DeleteDC(dc);
    ReleaseDC(h, screen);
    return c;
}

static void click(HWND h, int x, int y) {
    SendMessageW(h, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(x, y));
    SendMessageW(h, WM_LBUTTONUP, 0, MAKELPARAM(x, y));
}

static int finish(const char *mode) {
    out("cc ");
    out(mode);
    out(failures ? ": fail\n" : ": pass\n");
    return failures;
}

// ------------------------------------------------------------ the tab control

static int insert_tab(HWND t, int at, const WCHAR *text, LPARAM param) {
    TCITEMW it;
    zero(&it, sizeof it);
    it.mask = TCIF_TEXT | TCIF_PARAM;
    it.pszText = (WCHAR *)text;
    it.lParam = param;
    return (int)SendMessageW(t, TCM_INSERTITEMW, at, (LPARAM)&it);
}

static int mode_tab(void) {
    init_family("class-tab", ICC_TAB_CLASSES, WC_TABCONTROLW);
    // ICC_TAB_CLASSES also loads the tooltip class (Learn).
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    expect_true("class-tab-tooltips", GetClassInfoExW(0, TOOLTIPS_CLASSW, &wc) != 0);
    HWND t = CreateWindowExW(0, WC_TABCONTROLW, L"", WS_CHILD | WS_VISIBLE | TCS_TOOLTIPS, 10, 10, 400, 200, parent,
                             (HMENU)7, GetModuleHandleW(0), 0);
    expect_true("tab-created", t != 0);
    expect("tab-count-empty", SendMessageW(t, TCM_GETITEMCOUNT, 0, 0), 0);
    expect("tab-cursel-empty", (int)SendMessageW(t, TCM_GETCURSEL, 0, 0), -1);
    expect_true("tab-tooltips", SendMessageW(t, TCM_GETTOOLTIPS, 0, 0) != 0);
    expect("tab-insert-0", insert_tab(t, 0, L"One", 111), 0);
    expect("tab-insert-1", insert_tab(t, 1, L"Two", 222), 1);
    expect("tab-insert-2", insert_tab(t, 2, L"Three", 333), 2);
    expect("tab-insert-front", insert_tab(t, 0, L"Zero", 100), 0);
    expect("tab-count", SendMessageW(t, TCM_GETITEMCOUNT, 0, 0), 4);
    expect("tab-rows", SendMessageW(t, TCM_GETROWCOUNT, 0, 0), 1);

    WCHAR buf[32];
    TCITEMW it;
    zero(&it, sizeof it);
    it.mask = TCIF_TEXT | TCIF_PARAM;
    it.pszText = buf;
    it.cchTextMax = 32;
    expect_true("tab-getitem", SendMessageW(t, TCM_GETITEMW, 2, (LPARAM)&it) != 0);
    expect_true("tab-getitem-text", wsame(buf, L"Two"));
    expect("tab-getitem-param", it.lParam, 222);
    expect("tab-getitem-bad", SendMessageW(t, TCM_GETITEMW, 9, (LPARAM)&it), 0);
    zero(&it, sizeof it);
    it.mask = TCIF_TEXT;
    it.pszText = (WCHAR *)L"Deux";
    expect_true("tab-setitem", SendMessageW(t, TCM_SETITEMW, 2, (LPARAM)&it) != 0);
    zero(&it, sizeof it);
    it.mask = TCIF_TEXT;
    it.pszText = buf;
    it.cchTextMax = 32;
    SendMessageW(t, TCM_GETITEMW, 2, (LPARAM)&it);
    expect_true("tab-setitem-text", wsame(buf, L"Deux"));

    // TCM_SETCURSEL: the previous selection, no notification (Learn).
    SendMessageW(t, TCM_SETCURSEL, 0, 0);
    nev = 0;
    expect("tab-setcursel-prev", (int)SendMessageW(t, TCM_SETCURSEL, 1, 0), 0);
    expect("tab-setcursel-cur", SendMessageW(t, TCM_GETCURSEL, 0, 0), 1);
    expect("tab-setcursel-no-notify", count_ev(WM_NOTIFY, TCN_SELCHANGE) + count_ev(WM_NOTIFY, TCN_SELCHANGING), 0);
    expect("tab-setcursel-bad", (int)SendMessageW(t, TCM_SETCURSEL, 9, 0), -1);

    // Rectangles: a single line of tabs side by side above the display
    // area TCM_ADJUSTRECT gives.
    RECT r0, r1, r3;
    expect_true("tab-rect-0", SendMessageW(t, TCM_GETITEMRECT, 0, (LPARAM)&r0) != 0);
    SendMessageW(t, TCM_GETITEMRECT, 1, (LPARAM)&r1);
    SendMessageW(t, TCM_GETITEMRECT, 3, (LPARAM)&r3);
    expect_true("tab-rect-nonempty", r0.right > r0.left && r0.bottom > r0.top);
    expect_true("tab-rect-order", r1.left >= r0.right - 1 && r1.top == r0.top);
    expect("tab-rect-bad", SendMessageW(t, TCM_GETITEMRECT, 9, (LPARAM)&r1), 0);
    RECT c, d;
    GetClientRect(t, &c);
    d = c;
    SendMessageW(t, TCM_ADJUSTRECT, FALSE, (LPARAM)&d);
    expect_true("tab-display-inside", d.left >= c.left && d.right <= c.right && d.bottom <= c.bottom);
    expect_true("tab-display-below-tabs", d.top >= r0.bottom);
    RECT w = d;
    SendMessageW(t, TCM_ADJUSTRECT, TRUE, (LPARAM)&w);
    expect_true("tab-adjust-round-trip", w.left == c.left && w.top == c.top && w.right == c.right && w.bottom == c.bottom);

    // Hit testing.
    TCHITTESTINFO hti;
    hti.pt.x = (r3.left + r3.right) / 2;
    hti.pt.y = (r3.top + r3.bottom) / 2;
    hti.flags = 0;
    expect("tab-hittest", (int)SendMessageW(t, TCM_HITTEST, 0, (LPARAM)&hti), 3);
    expect_true("tab-hittest-flags", (hti.flags & TCHT_ONITEM) != 0);
    hti.pt.x = (d.left + d.right) / 2;
    hti.pt.y = (d.top + d.bottom) / 2;
    expect("tab-hittest-none", (int)SendMessageW(t, TCM_HITTEST, 0, (LPARAM)&hti), -1);
    expect("tab-hittest-none-flags", hti.flags, TCHT_NOWHERE);

    // A click: TCN_SELCHANGING then TCN_SELCHANGE (Learn); a vetoed one
    // keeps the selection and sends no TCN_SELCHANGE.
    nev = 0;
    click(t, (r3.left + r3.right) / 2, (r3.top + r3.bottom) / 2);
    int a = find_ev(0, WM_NOTIFY, TCN_SELCHANGING, t), b = find_ev(0, WM_NOTIFY, TCN_SELCHANGE, t);
    expect_true("tab-click-selchanging", a >= 0);
    expect_true("tab-click-selchange-after", b > a);
    expect("tab-click-id", a >= 0 ? (long long)ev[a].id : -1, 7);
    expect("tab-click-cursel", SendMessageW(t, TCM_GETCURSEL, 0, 0), 3);
    nev = 0;
    veto_selchanging = 1;
    SendMessageW(t, TCM_GETITEMRECT, 0, (LPARAM)&r0);
    click(t, (r0.left + r0.right) / 2, (r0.top + r0.bottom) / 2);
    veto_selchanging = 0;
    expect_true("tab-veto-selchanging", find_ev(0, WM_NOTIFY, TCN_SELCHANGING, t) >= 0);
    expect("tab-veto-no-selchange", count_ev(WM_NOTIFY, TCN_SELCHANGE), 0);
    expect("tab-veto-cursel", SendMessageW(t, TCM_GETCURSEL, 0, 0), 3);
    // The keyboard: TCN_KEYDOWN, then the change. NMTCKEYDOWN's flags are
    // the lParam's high word, at its SDK place (native run ctl-defects r1,
    // docs/m9-evidence/ctl-defects-r1-windows: 0x14d for 0x014D0001; D710).
    nev = 0;
    SendMessageW(t, WM_KEYDOWN, VK_LEFT, 0x014B0001);
    a = find_ev(0, WM_NOTIFY, TCN_KEYDOWN, t);
    expect_true("tab-key-keydown", a >= 0);
    expect("tab-key-keydown-vkey", a >= 0 ? (long long)ev[a].item : -1, VK_LEFT);
    expect("tab-key-keydown-flags", a >= 0 ? (long long)ev[a].data : -1, 0x14B);
    expect_true("tab-key-selchange", find_ev(a < 0 ? 0 : a, WM_NOTIFY, TCN_SELCHANGE, t) > a);
    expect("tab-key-cursel", SendMessageW(t, TCM_GETCURSEL, 0, 0), 2);

    // States and widths.
    expect_true("tab-highlight", SendMessageW(t, TCM_HIGHLIGHTITEM, 1, MAKELPARAM(TRUE, 0)) != 0);
    zero(&it, sizeof it);
    it.mask = TCIF_STATE;
    it.dwStateMask = TCIS_HIGHLIGHTED;
    SendMessageW(t, TCM_GETITEMW, 1, (LPARAM)&it);
    expect("tab-highlight-state", it.dwState & TCIS_HIGHLIGHTED, TCIS_HIGHLIGHTED);
    SendMessageW(t, TCM_SETMINTABWIDTH, 0, 90);
    SendMessageW(t, TCM_GETITEMRECT, 0, (LPARAM)&r0);
    expect_true("tab-mintabwidth", r0.right - r0.left >= 90);
    expect("tab-mintabwidth-prev", (int)SendMessageW(t, TCM_SETMINTABWIDTH, 0, -1), 90);

    // The classic look: the display area is the button face.
    COLORREF px = printed_pixel(t, (d.left + d.right) / 2, (d.top + d.bottom) / 2);
    expect("tab-pixel-face", px, GetSysColor(COLOR_BTNFACE));

    // Deleting.
    expect("tab-delete", SendMessageW(t, TCM_DELETEITEM, 0, 0), 1);
    expect("tab-delete-bad", SendMessageW(t, TCM_DELETEITEM, 9, 0), 0);
    expect("tab-count-after-delete", SendMessageW(t, TCM_GETITEMCOUNT, 0, 0), 3);
    expect("tab-setitemextra-busy", SendMessageW(t, TCM_SETITEMEXTRA, 16, 0), 0);
    expect_true("tab-deleteall", SendMessageW(t, TCM_DELETEALLITEMS, 0, 0) != 0);
    expect("tab-count-after-deleteall", SendMessageW(t, TCM_GETITEMCOUNT, 0, 0), 0);
    expect_true("tab-setitemextra-empty", SendMessageW(t, TCM_SETITEMEXTRA, 16, 0) != 0);
    DestroyWindow(t);

    // A fixed-width control: TCM_SETITEMSIZE's width (Learn).
    t = CreateWindowExW(0, WC_TABCONTROLW, L"", WS_CHILD | WS_VISIBLE | TCS_FIXEDWIDTH, 10, 10, 400, 200, parent,
                        (HMENU)8, GetModuleHandleW(0), 0);
    insert_tab(t, 0, L"A", 1);
    insert_tab(t, 1, L"Much longer label", 2);
    SendMessageW(t, TCM_SETITEMSIZE, 0, MAKELPARAM(70, 24));
    SendMessageW(t, TCM_GETITEMRECT, 0, (LPARAM)&r0);
    SendMessageW(t, TCM_GETITEMRECT, 1, (LPARAM)&r1);
    expect("tab-fixed-width-0", r0.right - r0.left, 70);
    expect("tab-fixed-width-1", r1.right - r1.left, 70);
    expect("tab-fixed-height", r0.bottom - r0.top, 24);
    DestroyWindow(t);

    // Owner-drawn tabs: WM_DRAWITEM with ODT_TAB, the tab, its data and
    // the selected state (Learn, "Owner-Drawn Tabs").
    t = CreateWindowExW(0, WC_TABCONTROLW, L"", WS_CHILD | WS_VISIBLE | TCS_OWNERDRAWFIXED, 10, 10, 400, 200,
                        parent, (HMENU)9, GetModuleHandleW(0), 0);
    insert_tab(t, 0, L"Left", 0x51);
    insert_tab(t, 1, L"Right", 0x52);
    SendMessageW(t, TCM_SETCURSEL, 1, 0);
    nev = 0;
    printed_pixel(t, 0, 0);
    int d0 = -1, d1 = -1;
    for (int i = 0; i < nev; i++) {
        if (ev[i].msg == WM_DRAWITEM && ev[i].item == 0)
            d0 = i;
        if (ev[i].msg == WM_DRAWITEM && ev[i].item == 1)
            d1 = i;
    }
    expect_true("tab-ownerdraw-0", d0 >= 0);
    expect_true("tab-ownerdraw-1", d1 >= 0);
    if (d0 >= 0 && d1 >= 0) {
        expect("tab-ownerdraw-type", ev[d0].code, ODT_TAB);
        expect("tab-ownerdraw-id", ev[d0].id, 9);
        expect_true("tab-ownerdraw-hwnd", ev[d0].from == t);
        expect("tab-ownerdraw-data-0", ev[d0].data, 0x51);
        expect("tab-ownerdraw-data-1", ev[d1].data, 0x52);
        expect("tab-ownerdraw-unselected", ev[d0].state & ODS_SELECTED, 0);
        expect("tab-ownerdraw-selected", ev[d1].state & ODS_SELECTED, ODS_SELECTED);
    }
    DestroyWindow(t);
    return finish("tab");
}

// ------------------------------------------------------------ the toolbar

static int mode_toolbar(void) {
    init_family("class-toolbar", ICC_BAR_CLASSES, TOOLBARCLASSNAMEW);
    nev = 0;
    HWND tb = CreateWindowExW(0, TOOLBARCLASSNAMEW, L"", WS_CHILD | WS_VISIBLE | TBSTYLE_FLAT | TBSTYLE_TOOLTIPS, 0, 0, 0,
                              0, parent, (HMENU)11, GetModuleHandleW(0), 0);
    expect_true("tb-created", tb != 0);
    // TBSTYLE_TOOLTIPS: the toolbar made a tooltip and said so.
    int e = find_ev(0, WM_NOTIFY, NM_TOOLTIPSCREATED, tb);
    expect_true("tb-tooltipscreated", e >= 0);
    expect_true("tb-gettooltips", SendMessageW(tb, TB_GETTOOLTIPS, 0, 0) != 0);
    SendMessageW(tb, TB_BUTTONSTRUCTSIZE, sizeof(TBBUTTON), 0);
    // Learn: 24 by 22 unless set.
    LRESULT size = SendMessageW(tb, TB_GETBUTTONSIZE, 0, 0);
    expect("tb-buttonsize-default-cx", LOWORD(size), 24);
    expect("tb-buttonsize-default-cy", HIWORD(size), 22);

    TBBUTTON bt[4];
    zero(bt, sizeof bt);
    bt[0].iBitmap = 0;
    bt[0].idCommand = 101;
    bt[0].fsState = TBSTATE_ENABLED;
    bt[0].fsStyle = BTNS_BUTTON;
    bt[0].dwData = 0x1001;
    bt[1].fsStyle = BTNS_SEP;
    bt[2].iBitmap = 1;
    bt[2].idCommand = 102;
    bt[2].fsState = TBSTATE_ENABLED;
    bt[2].fsStyle = BTNS_CHECK;
    bt[3].iBitmap = 2;
    bt[3].idCommand = 103;
    bt[3].fsState = TBSTATE_ENABLED;
    bt[3].fsStyle = BTNS_DROPDOWN;
    expect_true("tb-addbuttons", SendMessageW(tb, TB_ADDBUTTONSW, 4, (LPARAM)bt) != 0);
    expect("tb-count", SendMessageW(tb, TB_BUTTONCOUNT, 0, 0), 4);
    expect("tb-commandtoindex", SendMessageW(tb, TB_COMMANDTOINDEX, 102, 0), 2);
    expect("tb-commandtoindex-bad", (int)SendMessageW(tb, TB_COMMANDTOINDEX, 999, 0), -1);
    TBBUTTON got;
    zero(&got, sizeof got);
    expect_true("tb-getbutton", SendMessageW(tb, TB_GETBUTTON, 0, (LPARAM)&got) != 0);
    expect("tb-getbutton-id", got.idCommand, 101);
    expect("tb-getbutton-data", got.dwData, 0x1001);
    expect("tb-getbutton-style", got.fsStyle, BTNS_BUTTON);

    // States.
    SendMessageW(tb, TB_ENABLEBUTTON, 101, MAKELPARAM(FALSE, 0));
    expect("tb-disabled", SendMessageW(tb, TB_ISBUTTONENABLED, 101, 0), 0);
    expect("tb-disabled-state", SendMessageW(tb, TB_GETSTATE, 101, 0) & TBSTATE_ENABLED, 0);
    SendMessageW(tb, TB_ENABLEBUTTON, 101, MAKELPARAM(TRUE, 0));
    expect_true("tb-enabled", SendMessageW(tb, TB_ISBUTTONENABLED, 101, 0) != 0);
    SendMessageW(tb, TB_CHECKBUTTON, 102, MAKELPARAM(TRUE, 0));
    expect_true("tb-checked", SendMessageW(tb, TB_ISBUTTONCHECKED, 102, 0) != 0);
    SendMessageW(tb, TB_CHECKBUTTON, 102, MAKELPARAM(FALSE, 0));

    // Rectangles: a button is the button size; a hidden button has none
    // (Learn, TB_GETITEMRECT).
    RECT r0, r1, r2, r3;
    expect_true("tb-rect-0", SendMessageW(tb, TB_GETITEMRECT, 0, (LPARAM)&r0) != 0);
    SendMessageW(tb, TB_GETITEMRECT, 1, (LPARAM)&r1);
    SendMessageW(tb, TB_GETITEMRECT, 2, (LPARAM)&r2);
    SendMessageW(tb, TB_GETITEMRECT, 3, (LPARAM)&r3);
    size = SendMessageW(tb, TB_GETBUTTONSIZE, 0, 0);
    expect("tb-rect-width", r0.right - r0.left, LOWORD(size));
    expect("tb-rect-height", r0.bottom - r0.top, HIWORD(size));
    expect_true("tb-rect-order", r1.left >= r0.right && r2.left >= r1.right);
    SendMessageW(tb, TB_HIDEBUTTON, 102, MAKELPARAM(TRUE, 0));
    expect("tb-rect-hidden", SendMessageW(tb, TB_GETITEMRECT, 2, (LPARAM)&r2), 0);
    expect_true("tb-ishidden", SendMessageW(tb, TB_ISBUTTONHIDDEN, 102, 0) != 0);
    SendMessageW(tb, TB_HIDEBUTTON, 102, MAKELPARAM(FALSE, 0));
    SendMessageW(tb, TB_GETITEMRECT, 2, (LPARAM)&r2);
    RECT gr;
    expect_true("tb-getrect", SendMessageW(tb, TB_GETRECT, 102, (LPARAM)&gr) != 0);
    expect_true("tb-getrect-same", gr.left == r2.left && gr.right == r2.right);

    // TB_AUTOSIZE: across the parent at its top (CCS_TOP, the default).
    SendMessageW(tb, TB_AUTOSIZE, 0, 0);
    RECT pc, wr;
    GetClientRect(parent, &pc);
    GetWindowRect(tb, &wr);
    MapWindowPoints(0, parent, (POINT *)&wr, 2);
    expect("tb-autosize-left", wr.left, 0);
    expect("tb-autosize-top", wr.top, 0);
    expect("tb-autosize-width", wr.right - wr.left, pc.right);
    expect_true("tb-autosize-height", wr.bottom - wr.top >= HIWORD(size));

    // Hit testing: a button's index; a separator's is negative (Learn).
    POINT p;
    p.x = (r0.left + r0.right) / 2;
    p.y = (r0.top + r0.bottom) / 2;
    expect("tb-hittest", SendMessageW(tb, TB_HITTEST, 0, (LPARAM)&p), 0);
    p.x = (r2.left + r2.right) / 2;
    expect("tb-hittest-2", SendMessageW(tb, TB_HITTEST, 0, (LPARAM)&p), 2);
    p.x = (r1.left + r1.right) / 2;
    expect_true("tb-hittest-sep", (int)SendMessageW(tb, TB_HITTEST, 0, (LPARAM)&p) < 0);

    // A click: NM_CLICK with the command and WM_COMMAND to the parent.
    nev = 0;
    click(tb, (r0.left + r0.right) / 2, (r0.top + r0.bottom) / 2);
    int k = find_ev(0, WM_COMMAND, BN_CLICKED, tb);
    expect_true("tb-click-command", k >= 0);
    expect("tb-click-command-id", k >= 0 ? (long long)ev[k].id : -1, 101);
    k = find_ev(0, WM_NOTIFY, NM_CLICK, tb);
    expect_true("tb-click-nmclick", k >= 0);
    expect("tb-click-nmclick-item", k >= 0 ? (long long)ev[k].item : -1, 101);
    expect("tb-click-unpressed", SendMessageW(tb, TB_ISBUTTONPRESSED, 101, 0), 0);
    // A disabled button does nothing.
    SendMessageW(tb, TB_ENABLEBUTTON, 101, MAKELPARAM(FALSE, 0));
    nev = 0;
    click(tb, (r0.left + r0.right) / 2, (r0.top + r0.bottom) / 2);
    expect("tb-click-disabled", count_ev(WM_COMMAND, BN_CLICKED), 0);
    SendMessageW(tb, TB_ENABLEBUTTON, 101, MAKELPARAM(TRUE, 0));
    // BTNS_CHECK toggles on each click (Learn).
    click(tb, (r2.left + r2.right) / 2, (r2.top + r2.bottom) / 2);
    expect_true("tb-check-click-on", SendMessageW(tb, TB_ISBUTTONCHECKED, 102, 0) != 0);
    click(tb, (r2.left + r2.right) / 2, (r2.top + r2.bottom) / 2);
    expect("tb-check-click-off", SendMessageW(tb, TB_ISBUTTONCHECKED, 102, 0), 0);
    // A drop-down button: TBN_DROPDOWN with its command (Learn).
    nev = 0;
    dropdown_answer = TBDDRET_DEFAULT;
    SendMessageW(tb, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM((r3.left + r3.right) / 2, (r3.top + r3.bottom) / 2));
    SendMessageW(tb, WM_LBUTTONUP, 0, MAKELPARAM((r3.left + r3.right) / 2, (r3.top + r3.bottom) / 2));
    k = find_ev(0, WM_NOTIFY, TBN_DROPDOWN, tb);
    expect_true("tb-dropdown", k >= 0);
    expect("tb-dropdown-item", k >= 0 ? (long long)ev[k].item : -1, 103);

    // TB_SETPARENT moves the notifications.
    HWND old = (HWND)SendMessageW(tb, TB_SETPARENT, (WPARAM)parent, 0);
    expect_true("tb-setparent-old", old == parent);

    // Strings and button text.
    expect("tb-addstring", SendMessageW(tb, TB_ADDSTRINGW, 0, (LPARAM)L"Alpha\0Beta\0"), 0);
    expect("tb-addstring-next", SendMessageW(tb, TB_ADDSTRINGW, 0, (LPARAM)L"Gamma\0"), 2);
    WCHAR sbuf[32];
    expect("tb-getstring", SendMessageW(tb, TB_GETSTRINGW, MAKEWPARAM(32, 1), (LPARAM)sbuf), 4);
    expect_true("tb-getstring-text", wsame(sbuf, L"Beta"));
    TBBUTTONINFOW bi;
    zero(&bi, sizeof bi);
    bi.cbSize = sizeof bi;
    bi.dwMask = TBIF_TEXT | TBIF_LPARAM;
    bi.pszText = (WCHAR *)L"Open";
    bi.lParam = 0x77;
    expect_true("tb-setbuttoninfo", SendMessageW(tb, TB_SETBUTTONINFOW, 101, (LPARAM)&bi) != 0);
    zero(&bi, sizeof bi);
    bi.cbSize = sizeof bi;
    bi.dwMask = TBIF_TEXT | TBIF_LPARAM | TBIF_COMMAND;
    bi.pszText = sbuf;
    bi.cchText = 32;
    expect("tb-getbuttoninfo-index", SendMessageW(tb, TB_GETBUTTONINFOW, 101, (LPARAM)&bi), 0);
    expect_true("tb-getbuttoninfo-text", wsame(sbuf, L"Open"));
    expect("tb-getbuttoninfo-lparam", bi.lParam, 0x77);
    expect("tb-getbuttontext", SendMessageW(tb, TB_GETBUTTONTEXTW, 101, 0), 4);

    // Image lists.
    HIMAGELIST il = ImageList_Create(16, 16, ILC_COLOR32 | ILC_MASK, 4, 4);
    expect("tb-setimagelist-prev", SendMessageW(tb, TB_SETIMAGELIST, 0, (LPARAM)il), 0);
    expect_true("tb-getimagelist", (HIMAGELIST)SendMessageW(tb, TB_GETIMAGELIST, 0, 0) == il);
    expect("tb-setdisabledimagelist-prev", SendMessageW(tb, TB_SETDISABLEDIMAGELIST, 0, (LPARAM)il), 0);

    // Hot item.
    expect("tb-sethotitem-prev", (int)SendMessageW(tb, TB_SETHOTITEM, 0, 0), -1);
    expect("tb-gethotitem", SendMessageW(tb, TB_GETHOTITEM, 0, 0), 0);
    SendMessageW(tb, TB_SETHOTITEM, (WPARAM)-1, 0);

    // Custom draw: CDRF_NOTIFYITEMDRAW brings CDDS_ITEMPREPAINT with the
    // command ids.
    custom_prepaint = CDRF_NOTIFYITEMDRAW;
    nev = 0;
    printed_pixel(tb, 0, 0);
    custom_prepaint = CDRF_DODEFAULT;
    int pre = -1, item = -1;
    for (int i = 0; i < nev; i++) {
        if (ev[i].msg == WM_NOTIFY && ev[i].code == NM_CUSTOMDRAW && ev[i].state == CDDS_PREPAINT)
            pre = i;
        if (ev[i].msg == WM_NOTIFY && ev[i].code == NM_CUSTOMDRAW && ev[i].state == CDDS_ITEMPREPAINT &&
            ev[i].item == 101)
            item = i;
    }
    expect_true("tb-customdraw-prepaint", pre >= 0);
    expect_true("tb-customdraw-item", item > pre);

    // The classic look: the bar is the button face away from the buttons.
    RECT tc;
    GetClientRect(tb, &tc);
    expect("tb-pixel-face", printed_pixel(tb, tc.right - 3, tc.bottom / 2), GetSysColor(COLOR_BTNFACE));

    // A move over a button makes it hot (TBSTYLE_FLAT) and asks
    // TrackMouseEvent for TME_LEAVE; a pointer away from the bar has its
    // leave at once (D430, r1 `tme-*`), which ends the hot item. Only
    // checked with the pointer away from the bar.
    POINT cur;
    RECT hr;
    GetCursorPos(&cur);
    SendMessageW(tb, TB_GETITEMRECT, 0, (LPARAM)&hr);
    if (WindowFromPoint(cur) != tb) {
        SendMessageW(tb, WM_MOUSEMOVE, 0, MAKELPARAM((hr.left + hr.right) / 2, (hr.top + hr.bottom) / 2));
        expect("tb-mousemove-hot", SendMessageW(tb, TB_GETHOTITEM, 0, 0), 0);
        pump();
        expect("tb-mouseleave-hot", (int)SendMessageW(tb, TB_GETHOTITEM, 0, 0), -1);
    }

    // Moving and deleting.
    expect_true("tb-movebutton", SendMessageW(tb, TB_MOVEBUTTON, 0, 3) != 0);
    expect("tb-movebutton-index", SendMessageW(tb, TB_COMMANDTOINDEX, 101, 0), 3);
    expect_true("tb-deletebutton", SendMessageW(tb, TB_DELETEBUTTON, 3, 0) != 0);
    expect("tb-count-after-delete", SendMessageW(tb, TB_BUTTONCOUNT, 0, 0), 3);
    expect("tb-deletebutton-bad", SendMessageW(tb, TB_DELETEBUTTON, 9, 0), 0);
    DestroyWindow(tb);
    ImageList_Destroy(il);
    return finish("toolbar");
}

// ------------------------------------------------------------ the tooltip

static void tool(TTTOOLINFOW *ti, UINT id, UINT flags, const WCHAR *text) {
    zero(ti, sizeof *ti);
    ti->cbSize = sizeof *ti;
    ti->uFlags = flags;
    ti->hwnd = parent;
    ti->uId = id;
    ti->rect.left = 10;
    ti->rect.top = 10;
    ti->rect.right = 110;
    ti->rect.bottom = 60;
    ti->lpszText = (WCHAR *)text;
}

static int mode_tooltip(void) {
    init_family("class-tooltip", ICC_TAB_CLASSES, TOOLTIPS_CLASSW);
    HWND tt = CreateWindowExW(0, TOOLTIPS_CLASSW, 0, TTS_ALWAYSTIP | TTS_NOPREFIX, 0, 0, 0, 0, parent, 0,
                              GetModuleHandleW(0), 0);
    expect_true("tt-created", tt != 0);
    // WS_POPUP and WS_EX_TOOLWINDOW whatever was asked (Learn).
    expect("tt-popup", GetWindowLongW(tt, GWL_STYLE) & WS_POPUP, WS_POPUP);
    expect("tt-toolwindow", GetWindowLongW(tt, GWL_EXSTYLE) & WS_EX_TOOLWINDOW, WS_EX_TOOLWINDOW);
    expect_true("tt-owner", GetWindow(tt, GW_OWNER) == parent);

    TTTOOLINFOW ti;
    tool(&ti, 1, TTF_SUBCLASS, L"Tip one");
    expect_true("tt-addtool", SendMessageW(tt, TTM_ADDTOOLW, 0, (LPARAM)&ti) != 0);
    tool(&ti, 2, 0, L"Tip two");
    ti.rect.left = 200;
    ti.rect.right = 300;
    SendMessageW(tt, TTM_ADDTOOLW, 0, (LPARAM)&ti);
    expect("tt-count", SendMessageW(tt, TTM_GETTOOLCOUNT, 0, 0), 2);

    WCHAR buf[80];
    tool(&ti, 1, 0, buf);
    buf[0] = 0;
    SendMessageW(tt, TTM_GETTEXTW, 80, (LPARAM)&ti);
    expect_true("tt-gettext", wsame(buf, L"Tip one"));
    tool(&ti, 1, 0, L"Changed");
    SendMessageW(tt, TTM_UPDATETIPTEXTW, 0, (LPARAM)&ti);
    tool(&ti, 1, 0, buf);
    SendMessageW(tt, TTM_GETTEXTW, 80, (LPARAM)&ti);
    expect_true("tt-updatetiptext", wsame(buf, L"Changed"));

    TTTOOLINFOW info;
    tool(&info, 2, 0, 0);
    info.rect.left = info.rect.right = 0;
    expect_true("tt-gettoolinfo", SendMessageW(tt, TTM_GETTOOLINFOW, 0, (LPARAM)&info) != 0);
    expect("tt-gettoolinfo-rect", info.rect.left, 200);
    tool(&info, 9, 0, 0);
    expect("tt-gettoolinfo-bad", SendMessageW(tt, TTM_GETTOOLINFOW, 0, (LPARAM)&info), 0);
    tool(&info, 0, 0, 0);
    expect_true("tt-enumtools-1", SendMessageW(tt, TTM_ENUMTOOLSW, 1, (LPARAM)&info) != 0);
    expect("tt-enumtools-1-id", info.uId, 2);
    expect("tt-enumtools-bad", SendMessageW(tt, TTM_ENUMTOOLSW, 2, (LPARAM)&info), 0);

    TTHITTESTINFOW hit;
    zero(&hit, sizeof hit);
    hit.hwnd = parent;
    hit.pt.x = 250;
    hit.pt.y = 30;
    hit.ti.cbSize = sizeof hit.ti;
    expect_true("tt-hittest", SendMessageW(tt, TTM_HITTESTW, 0, (LPARAM)&hit) != 0);
    expect("tt-hittest-id", hit.ti.uId, 2);
    hit.pt.x = 150;
    expect("tt-hittest-none", SendMessageW(tt, TTM_HITTESTW, 0, (LPARAM)&hit), 0);
    tool(&ti, 2, 0, 0);
    ti.rect.left = 120;
    ti.rect.right = 180;
    SendMessageW(tt, TTM_NEWTOOLRECTW, 0, (LPARAM)&ti);
    hit.pt.x = 150;
    expect_true("tt-newtoolrect", SendMessageW(tt, TTM_HITTESTW, 0, (LPARAM)&hit) != 0);

    // Delays (Learn, TTM_SETDELAYTIME): the double-click time, ten times
    // it, a fifth of it; TTDT_AUTOMATIC keeps the proportions.
    UINT dbl = GetDoubleClickTime();
    expect("tt-delay-initial", SendMessageW(tt, TTM_GETDELAYTIME, TTDT_INITIAL, 0), dbl);
    expect("tt-delay-autopop", SendMessageW(tt, TTM_GETDELAYTIME, TTDT_AUTOPOP, 0), dbl * 10);
    expect("tt-delay-reshow", SendMessageW(tt, TTM_GETDELAYTIME, TTDT_RESHOW, 0), dbl / 5);
    SendMessageW(tt, TTM_SETDELAYTIME, TTDT_INITIAL, MAKELPARAM(300, 0));
    expect("tt-delay-set-initial", SendMessageW(tt, TTM_GETDELAYTIME, TTDT_INITIAL, 0), 300);
    SendMessageW(tt, TTM_SETDELAYTIME, TTDT_AUTOMATIC, MAKELPARAM(500, 0));
    expect("tt-delay-auto-initial", SendMessageW(tt, TTM_GETDELAYTIME, TTDT_INITIAL, 0), 500);
    expect("tt-delay-auto-autopop", SendMessageW(tt, TTM_GETDELAYTIME, TTDT_AUTOPOP, 0), 5000);
    expect("tt-delay-auto-reshow", SendMessageW(tt, TTM_GETDELAYTIME, TTDT_RESHOW, 0), 100);
    SendMessageW(tt, TTM_SETDELAYTIME, TTDT_AUTOMATIC, MAKELPARAM(-1, 0));
    expect("tt-delay-default-again", SendMessageW(tt, TTM_GETDELAYTIME, TTDT_INITIAL, 0), dbl);

    // Width, colours, margins.
    expect("tt-maxwidth-default", (int)SendMessageW(tt, TTM_SETMAXTIPWIDTH, 0, 200), -1);
    expect("tt-maxwidth-get", SendMessageW(tt, TTM_GETMAXTIPWIDTH, 0, 0), 200);
    SendMessageW(tt, TTM_SETMAXTIPWIDTH, 0, -1);
    expect("tt-bkcolor-default", SendMessageW(tt, TTM_GETTIPBKCOLOR, 0, 0), GetSysColor(COLOR_INFOBK));
    expect("tt-textcolor-default", SendMessageW(tt, TTM_GETTIPTEXTCOLOR, 0, 0), GetSysColor(COLOR_INFOTEXT));
    SendMessageW(tt, TTM_SETTIPBKCOLOR, RGB(1, 2, 3), 0);
    expect("tt-bkcolor-set", SendMessageW(tt, TTM_GETTIPBKCOLOR, 0, 0), RGB(1, 2, 3));
    SendMessageW(tt, TTM_SETTIPBKCOLOR, GetSysColor(COLOR_INFOBK), 0);
    RECT mg = {1, 2, 3, 4}, mg2;
    SendMessageW(tt, TTM_SETMARGIN, 0, (LPARAM)&mg);
    SendMessageW(tt, TTM_GETMARGIN, 0, (LPARAM)&mg2);
    expect_true("tt-margin", mg2.left == 1 && mg2.top == 2 && mg2.right == 3 && mg2.bottom == 4);
    RECT z = {0, 0, 0, 0};
    SendMessageW(tt, TTM_SETMARGIN, 0, (LPARAM)&z);

    // TTM_ADJUSTRECT: the window around a text rectangle and back.
    RECT tr = {50, 50, 150, 70}, ar = tr;
    expect_true("tt-adjustrect", SendMessageW(tt, TTM_ADJUSTRECT, TRUE, (LPARAM)&ar) != 0);
    expect_true("tt-adjustrect-larger", ar.left < tr.left && ar.right > tr.right && ar.top < tr.top);
    SendMessageW(tt, TTM_ADJUSTRECT, FALSE, (LPARAM)&ar);
    expect_true("tt-adjustrect-round-trip", ar.left == tr.left && ar.right == tr.right && ar.top == tr.top);
    tool(&ti, 1, 0, 0);
    LRESULT bubble = SendMessageW(tt, TTM_GETBUBBLESIZE, 0, (LPARAM)&ti);
    expect_true("tt-bubblesize", LOWORD(bubble) > 0 && HIWORD(bubble) > 0);

    // A tracking tip: shown at once at TTM_TRACKPOSITION with TTN_SHOW,
    // gone with TTN_POP (Learn, "Tracking Tooltips").
    tool(&ti, 3, TTF_TRACK | TTF_ABSOLUTE, L"Tracking");
    SendMessageW(tt, TTM_ADDTOOLW, 0, (LPARAM)&ti);
    SendMessageW(tt, TTM_TRACKPOSITION, 0, MAKELPARAM(120, 130));
    nev = 0;
    SendMessageW(tt, TTM_TRACKACTIVATE, TRUE, (LPARAM)&ti);
    pump();
    expect_true("tt-track-visible", IsWindowVisible(tt));
    int s = find_ev(0, WM_NOTIFY, TTN_SHOW, tt);
    expect_true("tt-track-show", s >= 0);
    expect("tt-track-show-id", s >= 0 ? (long long)ev[s].item : -1, 3);
    RECT wr;
    GetWindowRect(tt, &wr);
    expect("tt-track-left", wr.left, 120);
    expect("tt-track-top", wr.top, 130);
    TTTOOLINFOW cur;
    zero(&cur, sizeof cur);
    cur.cbSize = sizeof cur;
    expect_true("tt-currenttool", SendMessageW(tt, TTM_GETCURRENTTOOLW, 0, (LPARAM)&cur) != 0);
    expect("tt-currenttool-id", cur.uId, 3);
    // The classic look: the tip's background is the info colour.
    expect("tt-pixel-infobk", printed_pixel(tt, 3, 3), GetSysColor(COLOR_INFOBK));
    nev = 0;
    SendMessageW(tt, TTM_TRACKACTIVATE, FALSE, (LPARAM)&ti);
    pump();
    expect("tt-track-hidden", IsWindowVisible(tt) != 0, 0);
    expect_true("tt-track-pop", find_ev(0, WM_NOTIFY, TTN_POP, tt) >= 0);

    tool(&ti, 2, 0, 0);
    SendMessageW(tt, TTM_DELTOOLW, 0, (LPARAM)&ti);
    expect("tt-deltool", SendMessageW(tt, TTM_GETTOOLCOUNT, 0, 0), 2);
    DestroyWindow(tt);
    return finish("tooltip");
}

// ------------------------------------------------------------ the status bar

static int mode_status(void) {
    // InitCommonControls registers the ICC_WIN95_CLASSES families, the
    // status bar's among them (Learn), as Notepad++ uses it.
    InitCommonControls();
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    expect_true("class-status-initcommoncontrols", GetClassInfoExW(0, STATUSCLASSNAMEW, &wc) != 0);
    init_family("class-status", ICC_BAR_CLASSES, STATUSCLASSNAMEW);
    HWND sb = CreateWindowExW(0, STATUSCLASSNAMEW, L"Ready", WS_CHILD | WS_VISIBLE | SBARS_SIZEGRIP, 5, 5, 50, 10,
                              parent, (HMENU)21, GetModuleHandleW(0), 0);
    expect_true("sb-created", sb != 0);
    // Learn ("About Status Bars"): the bar takes its own size and place,
    // the parent's client width at its bottom.
    RECT pc, wr;
    GetClientRect(parent, &pc);
    GetWindowRect(sb, &wr);
    MapWindowPoints(0, parent, (POINT *)&wr, 2);
    expect("sb-left", wr.left, 0);
    expect("sb-width", wr.right - wr.left, pc.right);
    expect("sb-bottom", wr.bottom, pc.bottom);
    expect_true("sb-height", wr.bottom - wr.top > 0);

    int edges[3] = {100, 200, -1};
    expect_true("sb-setparts", SendMessageW(sb, SB_SETPARTS, 3, (LPARAM)edges) != 0);
    expect("sb-getparts-count", SendMessageW(sb, SB_GETPARTS, 0, 0), 3);
    int back[3] = {0, 0, 0};
    SendMessageW(sb, SB_GETPARTS, 3, (LPARAM)back);
    expect_true("sb-getparts", back[0] == 100 && back[1] == 200 && back[2] == -1);
    int many[300];
    for (int i = 0; i < 300; i++)
        many[i] = i + 1;
    expect("sb-setparts-too-many", SendMessageW(sb, SB_SETPARTS, 300, (LPARAM)many), 0);
    RECT r0, r2, c;
    GetClientRect(sb, &c);
    expect_true("sb-getrect-0", SendMessageW(sb, SB_GETRECT, 0, (LPARAM)&r0) != 0);
    expect("sb-getrect-0-right", r0.right, 100);
    SendMessageW(sb, SB_GETRECT, 2, (LPARAM)&r2);
    expect("sb-getrect-last-right", r2.right, c.right);
    expect("sb-getrect-bad", SendMessageW(sb, SB_GETRECT, 5, (LPARAM)&r2), 0);
    int borders[3];
    expect_true("sb-getborders", SendMessageW(sb, SB_GETBORDERS, 0, (LPARAM)borders) != 0);

    // Text: the length and type (Learn, SB_GETTEXT).
    expect_true("sb-settext", SendMessageW(sb, SB_SETTEXTW, 1 | SBT_POPOUT, (LPARAM)L"Middle") != 0);
    LRESULT len = SendMessageW(sb, SB_GETTEXTLENGTHW, 1, 0);
    expect("sb-gettextlength", LOWORD(len), 6);
    expect("sb-gettextlength-type", HIWORD(len), SBT_POPOUT);
    WCHAR buf[32];
    len = SendMessageW(sb, SB_GETTEXTW, 1, (LPARAM)buf);
    expect("sb-gettext-length", LOWORD(len), 6);
    expect_true("sb-gettext", wsame(buf, L"Middle"));
    SendMessageW(sb, SB_SETTEXTW, 0, (LPARAM)L"Left\tCentre\tRight");
    len = SendMessageW(sb, SB_GETTEXTW, 0, (LPARAM)buf);
    expect("sb-gettext-tabs-length", LOWORD(len), wlen(L"Left\tCentre\tRight"));
    // An owner-drawn part keeps its 32 bits of data, and the parent draws
    // it (Learn, "Owner-Drawn Status Bars").
    expect_true("sb-settext-ownerdraw", SendMessageW(sb, SB_SETTEXTW, 2 | SBT_OWNERDRAW, 0x1234) != 0);
    expect("sb-gettext-ownerdraw", SendMessageW(sb, SB_GETTEXTW, 2, 0), 0x1234);
    nev = 0;
    printed_pixel(sb, 0, 0);
    int k = -1;
    for (int i = 0; i < nev; i++)
        if (ev[i].msg == WM_DRAWITEM && ev[i].from == sb)
            k = i;
    expect_true("sb-drawitem", k >= 0);
    if (k >= 0) {
        expect("sb-drawitem-part", ev[k].item, 2);
        expect("sb-drawitem-data", ev[k].data, 0x1234);
        expect("sb-drawitem-id", ev[k].id, 21);
    }
    // Icons and tips.
    HICON icon = LoadIconW(0, (LPCWSTR)IDI_APPLICATION);
    expect_true("sb-seticon", SendMessageW(sb, SB_SETICON, 1, (LPARAM)icon) != 0);
    expect_true("sb-geticon", (HICON)SendMessageW(sb, SB_GETICON, 1, 0) == icon);
    SendMessageW(sb, SB_SETTIPTEXTW, 0, (LPARAM)L"Tip");
    buf[0] = 0;
    SendMessageW(sb, SB_GETTIPTEXTW, MAKEWPARAM(0, 32), (LPARAM)buf);
    expect_true("sb-tiptext", wsame(buf, L"Tip"));

    // Simple mode: SBN_SIMPLEMODECHANGE (Learn).
    nev = 0;
    SendMessageW(sb, SB_SIMPLE, TRUE, 0);
    expect_true("sb-simple", SendMessageW(sb, SB_ISSIMPLE, 0, 0) != 0);
    expect_true("sb-simplemodechange", find_ev(0, WM_NOTIFY, SBN_SIMPLEMODECHANGE, sb) >= 0);
    SendMessageW(sb, SB_SIMPLE, FALSE, 0);
    expect("sb-simple-off", SendMessageW(sb, SB_ISSIMPLE, 0, 0), 0);

    // A click on part 1: NM_CLICK with the part (Learn).
    SendMessageW(sb, SB_GETRECT, 1, (LPARAM)&r0);
    nev = 0;
    click(sb, (r0.left + r0.right) / 2, (r0.top + r0.bottom) / 2);
    k = find_ev(0, WM_NOTIFY, NM_CLICK, sb);
    expect_true("sb-click", k >= 0);
    expect("sb-click-part", k >= 0 ? (long long)ev[k].item : -1, 1);

    // SB_SETMINHEIGHT then WM_SIZE: at least that plus twice the vertical
    // border (Learn).
    SendMessageW(sb, SB_SETMINHEIGHT, 40, 0);
    SendMessageW(sb, WM_SIZE, 0, 0);
    GetClientRect(sb, &c);
    expect_true("sb-minheight", c.bottom >= 40 + 2 * borders[1]);

    // The classic look: the gap between two parts is the button face.
    SendMessageW(sb, SB_GETRECT, 0, (LPARAM)&r0);
    expect("sb-pixel-face", printed_pixel(sb, r0.right + 1, (r0.top + r0.bottom) / 2), GetSysColor(COLOR_BTNFACE));
    DestroyWindow(sb);
    return finish("status");
}

// ------------------------------------------------------------ the rebar

static int add_band(HWND rb, HWND child, UINT id, UINT style, int cy, int cx, int ideal) {
    REBARBANDINFOW b;
    zero(&b, sizeof b);
    b.cbSize = sizeof b;
    b.fMask = RBBIM_STYLE | RBBIM_CHILD | RBBIM_CHILDSIZE | RBBIM_SIZE | RBBIM_ID | RBBIM_LPARAM | RBBIM_IDEALSIZE;
    b.fStyle = style;
    b.hwndChild = child;
    b.cxMinChild = 20;
    b.cyMinChild = cy;
    b.cx = cx;
    b.wID = id;
    b.lParam = id * 10;
    b.cxIdeal = ideal;
    return (int)SendMessageW(rb, RB_INSERTBANDW, (WPARAM)-1, (LPARAM)&b);
}

static int mode_rebar(void) {
    init_family("class-rebar", ICC_COOL_CLASSES, REBARCLASSNAMEW);
    HWND rb = CreateWindowExW(WS_EX_TOOLWINDOW, REBARCLASSNAMEW, 0,
                              WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | RBS_VARHEIGHT | RBS_BANDBORDERS | CCS_NODIVIDER,
                              0, 0, 0, 0, parent, (HMENU)31, GetModuleHandleW(0), 0);
    expect_true("rb-created", rb != 0);
    REBARINFO ri;
    zero(&ri, sizeof ri);
    ri.cbSize = sizeof ri;
    expect_true("rb-setbarinfo", SendMessageW(rb, RB_SETBARINFO, 0, (LPARAM)&ri) != 0);
    HWND b1 = CreateWindowExW(0, L"Button", L"One", WS_CHILD | WS_VISIBLE, 0, 0, 60, 30, parent, (HMENU)41,
                              GetModuleHandleW(0), 0);
    HWND b2 = CreateWindowExW(0, L"Button", L"Two", WS_CHILD | WS_VISIBLE, 0, 0, 60, 30, parent, (HMENU)42,
                              GetModuleHandleW(0), 0);
    nev = 0;
    expect_true("rb-insert", add_band(rb, b1, 7, RBBS_GRIPPERALWAYS, 30, 150, 0) != 0);
    expect("rb-count", SendMessageW(rb, RB_GETBANDCOUNT, 0, 0), 1);
    expect_true("rb-heightchange", find_ev(0, WM_NOTIFY, RBN_HEIGHTCHANGE, rb) >= 0);
    expect_true("rb-barheight", SendMessageW(rb, RB_GETBARHEIGHT, 0, 0) >= 30);
    RECT wr;
    GetWindowRect(rb, &wr);
    expect_true("rb-window-height", wr.bottom - wr.top >= 30);
    expect("rb-idtoindex", SendMessageW(rb, RB_IDTOINDEX, 7, 0), 0);
    expect("rb-idtoindex-bad", (int)SendMessageW(rb, RB_IDTOINDEX, 8, 0), -1);
    REBARBANDINFOW bi;
    zero(&bi, sizeof bi);
    bi.cbSize = sizeof bi;
    bi.fMask = RBBIM_STYLE | RBBIM_ID | RBBIM_LPARAM | RBBIM_CHILDSIZE | RBBIM_CHILD;
    expect_true("rb-getbandinfo", SendMessageW(rb, RB_GETBANDINFOW, 0, (LPARAM)&bi) != 0);
    expect("rb-getbandinfo-id", bi.wID, 7);
    expect("rb-getbandinfo-lparam", bi.lParam, 70);
    expect("rb-getbandinfo-mincy", bi.cyMinChild, 30);
    expect_true("rb-getbandinfo-child", bi.hwndChild == b1);
    expect("rb-getbandinfo-style", bi.fStyle & RBBS_GRIPPERALWAYS, RBBS_GRIPPERALWAYS);
    // The band's child sits inside the band.
    RECT band, child;
    expect_true("rb-getrect", SendMessageW(rb, RB_GETRECT, 0, (LPARAM)&band) != 0);
    GetWindowRect(b1, &child);
    MapWindowPoints(0, rb, (POINT *)&child, 2);
    expect_true("rb-child-in-band", child.left >= band.left && child.right <= band.right && child.top >= band.top &&
                                        child.bottom <= band.bottom);
    expect("rb-rows", SendMessageW(rb, RB_GETROWCOUNT, 0, 0), 1);

    // A band that breaks: a second row.
    add_band(rb, b2, 8, RBBS_BREAK | RBBS_USECHEVRON, 30, 100, 2000);
    expect("rb-rows-2", SendMessageW(rb, RB_GETROWCOUNT, 0, 0), 2);
    expect_true("rb-barheight-2", SendMessageW(rb, RB_GETBARHEIGHT, 0, 0) >= 60);
    // Hit testing on the child area.
    RBHITTESTINFO hit;
    zero(&hit, sizeof hit);
    SendMessageW(rb, RB_GETRECT, 1, (LPARAM)&band);
    hit.pt.x = band.right - 30;
    hit.pt.y = (band.top + band.bottom) / 2;
    expect("rb-hittest", SendMessageW(rb, RB_HITTEST, 0, (LPARAM)&hit), 1);
    // The chevron of a band narrower than its ideal size (Learn,
    // RB_PUSHCHEVRON, RBN_CHEVRONPUSHED).
    nev = 0;
    SendMessageW(rb, RB_PUSHCHEVRON, 1, 0);
    int k = find_ev(0, WM_NOTIFY, RBN_CHEVRONPUSHED, rb);
    expect_true("rb-chevronpushed", k >= 0);
    expect("rb-chevronpushed-band", k >= 0 ? (long long)ev[k].item : -1, 1);
    expect("rb-chevronpushed-id", k >= 0 ? (long long)ev[k].data : -1, 8);

    // A child's command reaches the rebar's parent.
    nev = 0;
    SendMessageW(b1, BM_CLICK, 0, 0);
    k = find_ev(0, WM_COMMAND, BN_CLICKED, b1);
    expect_true("rb-child-command", k >= 0);
    expect("rb-child-command-id", k >= 0 ? (long long)ev[k].id : -1, 41);

    // Hiding and deleting.
    expect_true("rb-showband-hide", SendMessageW(rb, RB_SHOWBAND, 1, FALSE) != 0);
    expect("rb-rows-hidden", SendMessageW(rb, RB_GETROWCOUNT, 0, 0), 1);
    zero(&bi, sizeof bi);
    bi.cbSize = sizeof bi;
    bi.fMask = RBBIM_STYLE;
    SendMessageW(rb, RB_GETBANDINFOW, 1, (LPARAM)&bi);
    expect("rb-hidden-style", bi.fStyle & RBBS_HIDDEN, RBBS_HIDDEN);
    SendMessageW(rb, RB_SHOWBAND, 1, TRUE);
    // The classic look: the band's background is the button face.
    RECT rc;
    GetClientRect(rb, &rc);
    SendMessageW(rb, RB_GETRECT, 0, (LPARAM)&band);
    expect("rb-pixel-face", printed_pixel(rb, band.right - 2, band.top + 1), GetSysColor(COLOR_BTNFACE));
    nev = 0;
    expect_true("rb-deleteband", SendMessageW(rb, RB_DELETEBAND, 1, 0) != 0);
    int a = find_ev(0, WM_NOTIFY, RBN_DELETINGBAND, rb), b = find_ev(0, WM_NOTIFY, RBN_DELETEDBAND, rb);
    expect_true("rb-deletingband", a >= 0);
    expect_true("rb-deletedband-after", b > a);
    expect("rb-deletingband-id", a >= 0 ? (long long)ev[a].data : -1, 8);
    // NMREBAR as comctl32 6.16 fills it (native run ctl-defects r1,
    // docs/m9-evidence/ctl-defects-r1-windows; D711): RBN_DELETINGBAND
    // names the band's index, id, style and lParam; RBN_DELETEDBAND only
    // its id, with uBand 0 for index 1.
    expect("rb-deletingband-mask", a >= 0 ? (long long)ev[a].state : -1, RBNM_ID | RBNM_STYLE | RBNM_LPARAM);
    expect("rb-deletingband-band", a >= 0 ? (long long)ev[a].item : -1, 1);
    expect("rb-deletedband-mask", b >= 0 ? (long long)ev[b].state : -1, RBNM_ID);
    expect("rb-deletedband-band", b >= 0 ? (long long)ev[b].item : -1, 0);
    expect("rb-deletedband-id", b >= 0 ? (long long)ev[b].data : -1, 8);
    expect("rb-count-after-delete", SendMessageW(rb, RB_GETBANDCOUNT, 0, 0), 1);
    expect("rb-deleteband-bad", SendMessageW(rb, RB_DELETEBAND, 5, 0), 0);
    DestroyWindow(rb);
    return finish("rebar");
}

// ------------------------------------------------------------ the trackbar

#ifndef TBM_SETPOSNOTIFY
#define TBM_SETPOSNOTIFY (WM_USER + 34)
#endif

static HWND make_trackbar(DWORD style, int id, int w, int h) {
    return CreateWindowExW(0, TRACKBAR_CLASSW, L"", WS_CHILD | WS_VISIBLE | style, 10, 10, w, h, parent,
                           (HMENU)(INT_PTR)id, GetModuleHandleW(0), 0);
}

static LRESULT tbm(HWND t, UINT m, WPARAM wp, LPARAM lp) {
    return SendMessageW(t, m, wp, lp);
}

static void key(HWND t, UINT vk) {
    SendMessageW(t, WM_KEYDOWN, vk, 1);
}

static int mode_trackbar(void) {
    // ICC_BAR_CLASSES registers the trackbar (Learn), so it is TRUE now.
    INITCOMMONCONTROLSEX ic;
    ic.dwSize = sizeof ic;
    ic.dwICC = ICC_BAR_CLASSES;
    expect_true("tkb-init-bar-classes", InitCommonControlsEx(&ic));
    init_family("class-trackbar", ICC_BAR_CLASSES, TRACKBAR_CLASSW);
    HWND t = make_trackbar(TBS_AUTOTICKS, 31, 240, 30);
    expect_true("tkb-created", t != 0);

    // The range and position (Learn, TBM_SETRANGE, TBM_SETPOS and the
    // range messages: the position is clamped into the range).
    tbm(t, TBM_SETRANGE, FALSE, MAKELONG(20, 200));
    tbm(t, TBM_SETPOS, TRUE, 150);
    expect("tkb-rangemin", tbm(t, TBM_GETRANGEMIN, 0, 0), 20);
    expect("tkb-rangemax", tbm(t, TBM_GETRANGEMAX, 0, 0), 200);
    expect("tkb-pos", tbm(t, TBM_GETPOS, 0, 0), 150);
    tbm(t, TBM_SETPOS, TRUE, 500);
    expect("tkb-pos-above", tbm(t, TBM_GETPOS, 0, 0), 200);
    tbm(t, TBM_SETPOS, FALSE, -5);
    expect("tkb-pos-below", tbm(t, TBM_GETPOS, 0, 0), 20);
    tbm(t, TBM_SETRANGEMIN, TRUE, 100);
    expect("tkb-setrangemin-clamps", tbm(t, TBM_GETPOS, 0, 0), 100);
    tbm(t, TBM_SETPOS, TRUE, 200);
    tbm(t, TBM_SETRANGEMAX, TRUE, 150);
    expect("tkb-setrangemax-clamps", tbm(t, TBM_GETPOS, 0, 0), 150);

    // Line and page sizes: the line size is 1 by default; the Set
    // messages answer the previous size (Learn).
    expect("tkb-linesize-default", tbm(t, TBM_GETLINESIZE, 0, 0), 1);
    expect("tkb-setlinesize", tbm(t, TBM_SETLINESIZE, 0, 5), 1);
    expect("tkb-getlinesize", tbm(t, TBM_GETLINESIZE, 0, 0), 5);
    tbm(t, TBM_SETPAGESIZE, 0, 30);
    expect("tkb-setpagesize", tbm(t, TBM_SETPAGESIZE, 0, 20), 30);
    expect("tkb-getpagesize", tbm(t, TBM_GETPAGESIZE, 0, 0), 20);

    // TBM_SETPOS sends nothing; TBM_SETPOSNOTIFY tells the parent (Learn).
    nev = 0;
    tbm(t, TBM_SETPOS, TRUE, 120);
    expect("tkb-setpos-silent", count_ev(WM_HSCROLL, TB_THUMBPOSITION) + count_ev(WM_HSCROLL, TB_ENDTRACK), 0);
    expect("tkb-setpos-no-scroll", nev, 0);
    tbm(t, TBM_SETPOSNOTIFY, 0, 125);
    expect("tkb-setposnotify-pos", tbm(t, TBM_GETPOS, 0, 0), 125);
    expect_true("tkb-setposnotify-hscroll", nev > 0 && ev[0].msg == WM_HSCROLL && ev[0].from == t);

    // Keys (Learn, "Trackbar Notification Messages"): WM_HSCROLL with the
    // code, the high word zero, the trackbar in lParam; WM_KEYUP ends.
    expect_true("tkb-dlgcode", (tbm(t, WM_GETDLGCODE, 0, 0) & DLGC_WANTARROWS) != 0);
    nev = 0;
    key(t, VK_RIGHT);
    int k = find_ev(0, WM_HSCROLL, TB_LINEDOWN, t);
    expect_true("tkb-key-linedown", k >= 0);
    expect("tkb-key-linedown-high", k >= 0 ? (long long)ev[k].id : -1, 0);
    expect("tkb-key-linedown-pos", tbm(t, TBM_GETPOS, 0, 0), 130);
    SendMessageW(t, WM_KEYUP, VK_RIGHT, 0xC0000001);
    expect_true("tkb-keyup-endtrack", find_ev(0, WM_HSCROLL, TB_ENDTRACK, t) >= 0);
    key(t, VK_LEFT);
    expect_true("tkb-key-lineup", find_ev(0, WM_HSCROLL, TB_LINEUP, t) >= 0);
    expect("tkb-key-lineup-pos", tbm(t, TBM_GETPOS, 0, 0), 125);
    key(t, VK_HOME);
    expect_true("tkb-key-top", find_ev(0, WM_HSCROLL, TB_TOP, t) >= 0);
    expect("tkb-key-top-pos", tbm(t, TBM_GETPOS, 0, 0), 100);
    key(t, VK_END);
    expect_true("tkb-key-bottom", find_ev(0, WM_HSCROLL, TB_BOTTOM, t) >= 0);
    expect("tkb-key-bottom-pos", tbm(t, TBM_GETPOS, 0, 0), 150);
    key(t, VK_PRIOR);
    expect_true("tkb-key-pageup", find_ev(0, WM_HSCROLL, TB_PAGEUP, t) >= 0);
    expect("tkb-key-pageup-pos", tbm(t, TBM_GETPOS, 0, 0), 130);
    key(t, VK_NEXT);
    expect_true("tkb-key-pagedown", find_ev(0, WM_HSCROLL, TB_PAGEDOWN, t) >= 0);
    expect("tkb-key-pagedown-pos", tbm(t, TBM_GETPOS, 0, 0), 150);

    // The mouse: dragging the slider sends TB_THUMBTRACK with the
    // position, the release TB_THUMBPOSITION then TB_ENDTRACK, and the
    // capture's release NM_RELEASEDCAPTURE; the press takes the focus
    // (Learn).
    tbm(t, TBM_SETRANGE, TRUE, MAKELONG(0, 100));
    tbm(t, TBM_SETPOS, TRUE, 20);
    SetFocus(parent);
    RECT th;
    tbm(t, TBM_GETTHUMBRECT, 0, (LPARAM)&th);
    int cx = (th.left + th.right) / 2, cy = (th.top + th.bottom) / 2;
    nev = 0;
    SendMessageW(t, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(cx, cy));
    expect_true("tkb-press-focus", GetFocus() == t);
    SendMessageW(t, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(cx + 60, cy));
    int track = find_ev(0, WM_HSCROLL, TB_THUMBTRACK, t);
    LRESULT dragged = tbm(t, TBM_GETPOS, 0, 0);
    expect_true("tkb-drag-thumbtrack", track >= 0);
    expect_true("tkb-drag-moved", dragged > 20);
    expect("tkb-drag-thumbtrack-pos", track >= 0 ? (long long)ev[track].id : -1, dragged);
    SendMessageW(t, WM_LBUTTONUP, 0, MAKELPARAM(cx + 60, cy));
    int tpos = find_ev(0, WM_HSCROLL, TB_THUMBPOSITION, t);
    int tend = find_ev(0, WM_HSCROLL, TB_ENDTRACK, t);
    expect_true("tkb-release-thumbposition", tpos > track);
    expect("tkb-release-thumbposition-pos", tpos >= 0 ? (long long)ev[tpos].id : -1, dragged);
    expect_true("tkb-release-endtrack-after", tend > tpos);
    expect_true("tkb-releasedcapture", find_ev(0, WM_NOTIFY, NM_RELEASEDCAPTURE, t) >= 0);
    expect_true("tkb-capture-released", GetCapture() != t);
    // A click in the channel before the slider: TB_PAGEUP, then TB_ENDTRACK.
    tbm(t, TBM_SETPAGESIZE, 0, 10);
    tbm(t, TBM_SETPOS, TRUE, 80);
    tbm(t, TBM_GETTHUMBRECT, 0, (LPARAM)&th);
    nev = 0;
    SendMessageW(t, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(th.left - 20, cy));
    SendMessageW(t, WM_LBUTTONUP, 0, MAKELPARAM(th.left - 20, cy));
    expect_true("tkb-click-pageup", find_ev(0, WM_HSCROLL, TB_PAGEUP, t) >= 0);
    expect("tkb-click-pageup-pos", tbm(t, TBM_GETPOS, 0, 0), 70);
    expect_true("tkb-click-endtrack", find_ev(0, WM_HSCROLL, TB_ENDTRACK, t) >= 0);
    expect("tkb-click-no-thumbposition", count_ev(WM_HSCROLL, TB_THUMBPOSITION), 0);

    // Tick marks (Learn, TBM_SETTICFREQ, TBM_GETNUMTICS, TBM_GETTIC,
    // TBM_GETPTICS, TBM_GETTICPOS): range 0..10 every 3 has 3, 6 and 9
    // inside, 5 with the first and last.
    tbm(t, TBM_SETRANGE, TRUE, MAKELONG(0, 10));
    tbm(t, TBM_SETTICFREQ, 3, 0);
    expect("tkb-numtics", tbm(t, TBM_GETNUMTICS, 0, 0), 5);
    expect("tkb-gettic-0", tbm(t, TBM_GETTIC, 0, 0), 3);
    expect("tkb-gettic-2", tbm(t, TBM_GETTIC, 2, 0), 9);
    expect("tkb-gettic-bad", tbm(t, TBM_GETTIC, 3, 0), -1);
    DWORD *pt = (DWORD *)tbm(t, TBM_GETPTICS, 0, 0);
    expect_true("tkb-getptics", pt != 0 && pt[1] == 6);
    RECT ch;
    tbm(t, TBM_GETCHANNELRECT, 0, (LPARAM)&ch);
    LRESULT tp0 = tbm(t, TBM_GETTICPOS, 0, 0), tp2 = tbm(t, TBM_GETTICPOS, 2, 0);
    expect_true("tkb-getticpos-inside", tp0 > ch.left && tp0 < tp2 && tp2 < ch.right);
    expect("tkb-getticpos-bad", tbm(t, TBM_GETTICPOS, 3, 0), -1);
    tbm(t, TBM_CLEARTICS, TRUE, 0);
    expect("tkb-cleartics", tbm(t, TBM_GETNUMTICS, 0, 0), 2);

    // TBM_SETTIC on a trackbar without TBS_AUTOTICKS; no tick flag: 2;
    // TBS_NOTICKS: 0 (Learn).
    HWND p = make_trackbar(TBS_ENABLESELRANGE | TBS_FIXEDLENGTH, 32, 240, 30);
    expect("tkb-numtics-plain", tbm(p, TBM_GETNUMTICS, 0, 0), 2);
    expect_true("tkb-settic", tbm(p, TBM_SETTIC, 0, 50) != 0);
    expect("tkb-numtics-settic", tbm(p, TBM_GETNUMTICS, 0, 0), 3);
    expect("tkb-gettic-settic", tbm(p, TBM_GETTIC, 0, 0), 50);
    HWND n = make_trackbar(TBS_NOTICKS | TBS_BOTH | TBS_TRANSPARENTBKGND | TBS_NOTIFYBEFOREMOVE, 33, 240, 30);
    expect("tkb-numtics-noticks", tbm(n, TBM_GETNUMTICS, 0, 0), 0);

    // The selection: kept under TBS_ENABLESELRANGE, ignored without it
    // (Learn).
    tbm(p, TBM_SETSEL, TRUE, MAKELONG(10, 30));
    expect("tkb-selstart", tbm(p, TBM_GETSELSTART, 0, 0), 10);
    expect("tkb-selend", tbm(p, TBM_GETSELEND, 0, 0), 30);
    tbm(p, TBM_SETSELEND, TRUE, 40);
    expect("tkb-setselend", tbm(p, TBM_GETSELEND, 0, 0), 40);
    LRESULT before = tbm(t, TBM_GETSELSTART, 0, 0);
    tbm(t, TBM_SETSELSTART, TRUE, 7);
    expect("tkb-setselstart-ignored", tbm(t, TBM_GETSELSTART, 0, 0), before);

    // The slider's length: TBM_SETTHUMBLENGTH only under TBS_FIXEDLENGTH.
    LRESULT len = tbm(t, TBM_GETTHUMBLENGTH, 0, 0);
    tbm(t, TBM_SETTHUMBLENGTH, len + 3, 0);
    expect("tkb-thumblength-ignored", tbm(t, TBM_GETTHUMBLENGTH, 0, 0), len);
    tbm(p, TBM_SETTHUMBLENGTH, 9, 0);
    expect("tkb-thumblength-fixed", tbm(p, TBM_GETTHUMBLENGTH, 0, 0), 9);

    // Tooltips: TBS_TOOLTIPS makes one; without it TBM_GETTOOLTIPS is NULL;
    // TBM_SETTIPSIDE answers the previous side (Learn).
    HWND tt = make_trackbar(TBS_TOOLTIPS, 34, 240, 30);
    expect_true("tkb-tooltips", tbm(tt, TBM_GETTOOLTIPS, 0, 0) != 0);
    expect("tkb-tooltips-none", tbm(t, TBM_GETTOOLTIPS, 0, 0), 0);
    tbm(tt, TBM_SETTIPSIDE, TBTS_BOTTOM, 0);
    expect("tkb-settipside", tbm(tt, TBM_SETTIPSIDE, TBTS_TOP, 0), TBTS_BOTTOM);

    // Buddies (Learn): the previous buddy at that side, and each side's.
    HWND s1 = CreateWindowExW(0, L"STATIC", L"lo", WS_CHILD | WS_VISIBLE, 0, 0, 20, 12, parent, 0,
                              GetModuleHandleW(0), 0);
    HWND s2 = CreateWindowExW(0, L"STATIC", L"hi", WS_CHILD | WS_VISIBLE, 0, 0, 20, 12, parent, 0,
                              GetModuleHandleW(0), 0);
    expect("tkb-setbuddy-first", tbm(t, TBM_SETBUDDY, TRUE, (LPARAM)s1), 0);
    expect_true("tkb-getbuddy-left", (HWND)tbm(t, TBM_GETBUDDY, TRUE, 0) == s1);
    expect("tkb-getbuddy-right-none", tbm(t, TBM_GETBUDDY, FALSE, 0), 0);
    expect_true("tkb-setbuddy-previous", (HWND)tbm(t, TBM_SETBUDDY, TRUE, (LPARAM)s2) == s1);

    // TBS_NOTIFYBEFOREMOVE: TRBN_THUMBPOSCHANGING with the new position and
    // the code; TRUE keeps the slider (Learn).
    nev = 0;
    thumbpos_answer = TRUE;
    key(n, VK_RIGHT);
    k = find_ev(0, WM_NOTIFY, TRBN_THUMBPOSCHANGING, n);
    expect_true("tkb-thumbposchanging", k >= 0);
    expect("tkb-thumbposchanging-pos", k >= 0 ? (long long)ev[k].item : -1, 1);
    expect("tkb-thumbposchanging-reason", k >= 0 ? (long long)ev[k].data : -1, TB_LINEDOWN);
    expect("tkb-thumbposchanging-veto", tbm(n, TBM_GETPOS, 0, 0), 0);
    thumbpos_answer = FALSE;
    key(n, VK_RIGHT);
    expect("tkb-thumbposchanging-allowed", tbm(n, TBM_GETPOS, 0, 0), 1);

    // A vertical trackbar sends WM_VSCROLL (Learn).
    HWND v = make_trackbar(TBS_VERT, 35, 30, 200);
    nev = 0;
    key(v, VK_DOWN);
    expect_true("tkb-vert-vscroll", find_ev(0, WM_VSCROLL, TB_LINEDOWN, v) >= 0);
    expect("tkb-vert-pos", tbm(v, TBM_GETPOS, 0, 0), 1);

    // NM_CUSTOMDRAW (Learn): under CDRF_NOTIFYITEMDRAW, item stages for the
    // channel, the tick marks and the slider.
    custom_prepaint = CDRF_NOTIFYITEMDRAW;
    nev = 0;
    printed_pixel(t, 0, 0);
    custom_prepaint = CDRF_DODEFAULT;
    int pre = -1, chan = -1, tics = -1, thumb = -1;
    for (int i = 0; i < nev; i++) {
        if (ev[i].msg != WM_NOTIFY || ev[i].code != NM_CUSTOMDRAW || ev[i].from != t)
            continue;
        if (ev[i].state == CDDS_PREPAINT)
            pre = i;
        if (ev[i].state == CDDS_ITEMPREPAINT && ev[i].item == TBCD_CHANNEL)
            chan = i;
        if (ev[i].state == CDDS_ITEMPREPAINT && ev[i].item == TBCD_TICS)
            tics = i;
        if (ev[i].state == CDDS_ITEMPREPAINT && ev[i].item == TBCD_THUMB)
            thumb = i;
    }
    expect_true("tkb-customdraw-prepaint", pre >= 0);
    expect_true("tkb-customdraw-channel", chan > pre);
    expect_true("tkb-customdraw-tics", tics > pre);
    expect_true("tkb-customdraw-thumb", thumb > pre);

    // The classic look: under TBS_TRANSPARENTBKGND the parent paints the
    // background through WM_PRINTCLIENT (Learn); the slider is the button
    // face.
    parent_print = RGB(10, 200, 30);
    expect("tkb-pixel-parent-background", printed_pixel(n, 0, 0), RGB(10, 200, 30));
    tbm(n, TBM_GETTHUMBRECT, 0, (LPARAM)&th);
    expect("tkb-pixel-thumb-face", printed_pixel(n, (th.left + th.right) / 2, (th.top + th.bottom) / 2),
           GetSysColor(COLOR_BTNFACE));
    parent_print = 0;

    DestroyWindow(v);
    DestroyWindow(tt);
    DestroyWindow(n);
    DestroyWindow(p);
    DestroyWindow(t);
    DestroyWindow(s1);
    DestroyWindow(s2);
    return finish("trackbar");
}

// ------------------------------------------------------------ main

static const WCHAR *arg(void) {
    const WCHAR *c = GetCommandLineW();
    if (*c == L'"') {
        c++;
        while (*c && *c != L'"')
            c++;
        if (*c)
            c++;
    } else {
        while (*c && *c != L' ')
            c++;
    }
    while (*c == L' ')
        c++;
    return c;
}

void entry(void) {
    const WCHAR *m = arg();
    parent = make_parent();
    pump();
    int r;
    if (wsame(m, L"toolbar"))
        r = mode_toolbar();
    else if (wsame(m, L"tooltip"))
        r = mode_tooltip();
    else if (wsame(m, L"status"))
        r = mode_status();
    else if (wsame(m, L"rebar"))
        r = mode_rebar();
    else if (wsame(m, L"trackbar"))
        r = mode_trackbar();
    else
        r = mode_tab();
    DestroyWindow(parent);
    ExitProcess(r);
}
