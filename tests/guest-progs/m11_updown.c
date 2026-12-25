// level: kernel32-only
// link: user32 gdi32 comctl32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1223, D1231, D1232): the up-down control (msctls_updown32).
//
//   class     it is there as soon as comctl32 is loaded, and which other
//             classes of the common controls are; CreateUpDownControl
//   range     the range, the position kept in it, 16 and 32 bits, a range
//             that runs downwards
//   buddy     the number in the buddy, its separators, hexadecimal, what the
//             user typed read back, a list box, the place beside the buddy
//   mouse     the arrows: the notification, a refusal, another change, the
//             scroll messages, wrapping, the repeat and its acceleration
//   keys      the buddy's arrow keys
//   paint     the arrows drawn
//
// Self-checking, from Learn ("Up-Down Control Reference") and Windows run
// 51756426351 (docs/m11-evidence/wow64-games); the "observe" lines are what
// neither settles, for the next run.

#include <windows.h>
#include <commctrl.h>
#include "nocrt32.h"

static HANDLE out;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static void observe(const char *name, int v) {
    char line[96];
    wsprintfA(line, "observe %s %d\r\n", name, v);
    put(line);
}

static void observe_text(const char *name, HWND h) {
    WCHAR t[64] = {0};
    char line[160];
    GetWindowTextW(h, t, 64);
    wsprintfA(line, "observe %s '%ls'\r\n", name, t);
    put(line);
}

static HWND top;
static int asked, refuse, instead, vscrolls, hscrolls, ends, released;
static NMUPDOWN last;
static int scroll_pos;
static HWND scroller;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NOTIFY) {
        NMHDR *n = (NMHDR *)l;
        if ((int)n->code == UDN_DELTAPOS) {
            asked++;
            last = *(NMUPDOWN *)n;
            if (instead)
                ((NMUPDOWN *)n)->iDelta = instead;
            return refuse;
        }
        if ((int)n->code == NM_RELEASEDCAPTURE)
            released++;
        return 0;
    }
    if (m == WM_VSCROLL || m == WM_HSCROLL) {
        if (LOWORD(w) == SB_THUMBPOSITION) {
            if (m == WM_VSCROLL)
                vscrolls++;
            else
                hscrolls++;
            scroll_pos = (short)HIWORD(w);
            scroller = (HWND)l;
        } else if (LOWORD(w) == SB_ENDSCROLL) {
            ends++;
        }
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

static HWND make(const WCHAR *class, DWORD style, int x, int y, int cx, int cy) {
    return CreateWindowExW(0, class, NULL, WS_CHILD | WS_VISIBLE | style, x, y, cx, cy, top, (HMENU)7, NULL, NULL);
}

static void text(HWND h, WCHAR *t) {
    t[0] = 0;
    GetWindowTextW(h, t, 64);
}

static BOOL says(HWND h, const WCHAR *want) {
    WCHAR t[64];
    text(h, t);
    return lstrcmpW(t, want) == 0;
}

static RECT where(HWND h) {
    RECT r;
    GetWindowRect(h, &r);
    MapWindowPoints(NULL, top, (POINT *)&r, 2);
    return r;
}

/* The left and right edges, and the top and bottom ones. */
static RECT place(const char *name, HWND h) {
    RECT r = where(h);
    char line[128];
    wsprintfA(line, "observe %s from %d to %d, %d to %d\r\n", name, (int)r.left, (int)r.right, (int)r.top, (int)r.bottom);
    put(line);
    return r;
}

/* The mouse itself to (x, y) of `h`. */
static void point_at(HWND h, int x, int y) {
    POINT p = {x, y};
    ClientToScreen(h, &p);
    SetCursorPos(p.x, p.y);
}

/* The left button's state for this thread, as GetKeyState gives it. */
static void hold_button(BOOL held) {
    BYTE keys[256];
    GetKeyboardState(keys);
    keys[VK_LBUTTON] = held ? 0x80 : 0;
    SetKeyboardState(keys);
}

/* Press and release at (x, y). */
static void click(HWND h, int x, int y) {
    SendMessageW(h, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(x, y));
    SendMessageW(h, WM_LBUTTONUP, 0, MAKELPARAM(x, y));
}

static void pump(DWORD ms) {
    DWORD t = GetTickCount();
    MSG m;
    while (GetTickCount() - t < ms) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
            DispatchMessageW(&m);
        Sleep(5);
    }
}

static void class_part(void) {
    INITCOMMONCONTROLSEX icc = {sizeof icc, ICC_UPDOWN_CLASS};
    WNDCLASSW wc;
    HWND h, e;
    static const WCHAR *const all[] = {
        WC_TABCONTROLW, TOOLTIPS_CLASSW, TOOLBARCLASSNAMEW, STATUSCLASSNAMEW, REBARCLASSNAMEW, WC_LISTVIEWW, WC_HEADERW,
        WC_TREEVIEWW, TRACKBAR_CLASSW, PROGRESS_CLASSW, HOTKEY_CLASSW, ANIMATE_CLASSW, DATETIMEPICK_CLASSW,
        MONTHCAL_CLASSW, WC_COMBOBOXEXW, WC_IPADDRESSW, WC_PAGESCROLLERW, WC_NATIVEFONTCTLW, WC_LINK};
    char line[96];
    int i;
    check("class there at once", GetClassInfoW(NULL, UPDOWN_CLASSW, &wc));
    for (i = 0; i < (int)(sizeof all / sizeof *all); i++) {
        wsprintfA(line, "observe at once %ls %d\r\n", all[i], GetClassInfoW(NULL, all[i], &wc) != 0);
        put(line);
    }
    e = make(L"Edit", 0, 0, 0, 80, 20);
    h = CreateUpDownControl(WS_CHILD | WS_VISIBLE | UDS_SETBUDDYINT, 100, 0, 16, 20, top, 9, GetModuleHandleW(NULL), e, 50, -5, 12);
    check("class CreateUpDownControl", h && GetDlgCtrlID(h) == 9 && GetParent(h) == top);
    check("class its buddy", (HWND)SendMessageW(h, UDM_GETBUDDY, 0, 0) == e);
    check("class its range", (DWORD)SendMessageW(h, UDM_GETRANGE, 0, 0) == (DWORD)MAKELONG(50, (WORD)-5));
    check("class its position", SendMessageW(h, UDM_GETPOS, 0, 0) == 12 && says(e, L"12"));
    check("class of its family", InitCommonControlsEx(&icc));
    DestroyWindow(h);
    DestroyWindow(e);
}

static void range(void) {
    int low = 1, high = 2;
    BOOL bad = 5;
    HWND h = make(UPDOWN_CLASSW, 0, 0, 0, 16, 20);
    check("range none asked for", SendMessageW(h, UDM_GETRANGE, 0, 0) == MAKELONG(0, 100));
    check("range no buddy", !SendMessageW(h, UDM_GETBUDDY, 0, 0));
    SendMessageW(h, UDM_SETRANGE, 0, MAKELPARAM(10, (WORD)-10));
    SendMessageW(h, UDM_GETRANGE32, (WPARAM)&low, (LPARAM)&high);
    check("range low and high", low == -10 && high == 10);
    SendMessageW(h, UDM_GETRANGE32, 0, (LPARAM)&high);
    check("range 16 bits back", (DWORD)SendMessageW(h, UDM_GETRANGE, 0, 0) == (DWORD)MAKELONG(10, (WORD)-10));
    SendMessageW(h, UDM_SETPOS, 0, MAKELPARAM((WORD)-4, 0));
    check("range position", (short)LOWORD(SendMessageW(h, UDM_GETPOS, 0, 0)) == -4);
    check("range the position before", (short)SendMessageW(h, UDM_SETPOS, 0, MAKELPARAM(99, 0)) == -4);
    check("range nearest", (short)LOWORD(SendMessageW(h, UDM_GETPOS, 0, 0)) == 10);
    check("range no buddy is an error", HIWORD(SendMessageW(h, UDM_GETPOS, 0, 0)) != 0);
    check("range 32 bits without a buddy", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == 10 && bad == TRUE);
    SendMessageW(h, UDM_SETRANGE32, (WPARAM)-100000, 200000);
    SendMessageW(h, UDM_SETPOS32, 0, 150000);
    check("range 32 bits", (int)SendMessageW(h, UDM_GETPOS32, 0, 0) == 150000);
    check("range 32 bits before", (int)SendMessageW(h, UDM_SETPOS32, 0, -300000) == 150000);
    check("range 32 bits nearest", (int)SendMessageW(h, UDM_GETPOS32, 0, 0) == -100000);
    SendMessageW(h, UDM_SETRANGE32, 0, 5);
    observe("position after a range without it", (int)SendMessageW(h, UDM_GETPOS32, 0, 0));
    check("range base", SendMessageW(h, UDM_GETBASE, 0, 0) == 10 && SendMessageW(h, UDM_SETBASE, 16, 0) == 10);
    check("range no such base", SendMessageW(h, UDM_SETBASE, 8, 0) == 0 && SendMessageW(h, UDM_GETBASE, 0, 0) == 16);
    DestroyWindow(h);
}

static void buddy(void) {
    WCHAR t[64], sep[8];
    RECT r, b, first;
    HWND e = make(L"Edit", 0, 10, 10, 100, 24), l, h, e2;
    int i;
    BOOL bad = 5;
    SetWindowTextW(e, L"x");
    h = make(UPDOWN_CLASSW, UDS_AUTOBUDDY | UDS_ALIGNRIGHT | UDS_SETBUDDYINT | UDS_ARROWKEYS, 0, 0, 0, 0);
    check("buddy the window before", (HWND)SendMessageW(h, UDM_GETBUDDY, 0, 0) == e);
    observe("SM_CXVSCROLL", GetSystemMetrics(SM_CXVSCROLL));
    observe("SM_CXEDGE", GetSystemMetrics(SM_CXEDGE));
    r = place("the control", h);
    first = place("its buddy", e);
    check("buddy narrower", first.left == 10 && first.right < 110);
    check("buddy beside it", r.left <= first.right && r.right > first.right);
    check("buddy a text that is no number", says(e, L"0"));
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    place("the control named again", h);
    b = place("its buddy", e);
    check("buddy narrower again", b.left == 10 && b.right < first.right);
    SendMessageW(h, UDM_SETRANGE32, (WPARAM)-5000000, 5000000);
    SendMessageW(h, UDM_SETPOS32, 0, -1234567);
    GetLocaleInfoW(LOCALE_USER_DEFAULT, LOCALE_STHOUSAND, sep, 8);
    wsprintfW(t, L"-1%s234%s567", sep, sep);
    check("buddy separators", says(e, t));
    check("buddy read back", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == -1234567 && !bad);
    SetWindowTextW(e, L"4321");
    check("buddy typed", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == 4321 && !bad);
    SetWindowTextW(e, L"6000000");
    observe("the position out of the range", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad));
    check("buddy out of the range", bad);
    SetWindowTextW(e, L"many");
    observe("the position of no number", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad));
    observe("  an error", bad);
    SetWindowTextW(e, L"");
    observe("the position of no text", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad));
    observe("  an error", bad);
    SendMessageW(h, UDM_SETRANGE32, 0, 5000000);
    SendMessageW(h, UDM_SETPOS32, 0, 255);
    SendMessageW(h, UDM_SETBASE, 16, 0);
    observe_text("hexadecimal", e);
    check("buddy hexadecimal", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == 255 && !bad);
    b = where(e);
    e2 = make(L"Edit", 0, 200, 10, 100, 24);
    check("buddy the one before", (HWND)SendMessageW(h, UDM_SETBUDDY, (WPARAM)e2, 0) == e);
    r = place("the one before", e);
    check("buddy no room given back", r.right == b.right);
    b = place("another buddy", e2);
    r = place("the control beside it", h);
    check("buddy another one", r.left <= b.right && r.right > b.right && b.left == 200);
    DestroyWindow(e2);
    SendMessageW(h, UDM_SETPOS32, 0, 9);
    check("buddy gone", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == 9 && bad);
    DestroyWindow(h);
    DestroyWindow(e);

    e = make(L"Edit", 0, 10, 10, 100, 24);
    SetWindowTextW(e, L"7");
    h = make(UPDOWN_CLASSW, UDS_ALIGNLEFT | UDS_SETBUDDYINT | UDS_NOTHOUSANDS, 0, 0, 12, 0);
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    observe_text("a number before a position", e);
    observe("the position then", (int)SendMessageW(h, UDM_GETPOS32, 0, 0));
    r = place("the control at the left", h);
    b = place("its buddy", e);
    check("buddy at its left", r.left < b.left && r.right >= b.left && b.left > 10 && b.right == 110);
    SendMessageW(h, UDM_SETRANGE32, 0, 5000000);
    SendMessageW(h, UDM_SETPOS32, 0, 1234567);
    check("buddy no separators", says(e, L"1234567"));
    DestroyWindow(h);
    DestroyWindow(e);

    l = make(L"ListBox", 0, 10, 10, 80, 60);
    for (i = 0; i < 4; i++)
        SendMessageW(l, LB_ADDSTRING, 0, (LPARAM)L"line");
    h = make(UPDOWN_CLASSW, UDS_SETBUDDYINT, 100, 10, 16, 20);
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)l, 0);
    observe("a list box's selection at first", (int)SendMessageW(l, LB_GETCURSEL, 0, 0));
    SendMessageW(h, UDM_SETRANGE, 0, MAKELPARAM(0, 3));
    SendMessageW(h, UDM_SETPOS, 0, 2);
    check("buddy a list box", SendMessageW(l, LB_GETCURSEL, 0, 0) == 2);
    SendMessageW(l, LB_SETCURSEL, 1, 0);
    check("buddy its selection", SendMessageW(h, UDM_GETPOS, 0, 0) == 1);
    click(h, 8, 15);
    check("buddy down the list", SendMessageW(l, LB_GETCURSEL, 0, 0) == 2);
    DestroyWindow(h);
    DestroyWindow(l);
}

/* The up arrow of `h` pressed for 1.6 seconds: by the message alone, with the
 * mouse on the arrow too, and with the button's state too. */
static void repeat(HWND h, int how) {
    int pos;
    SendMessageW(h, UDM_SETPOS32, 0, 0);
    asked = 0;
    if (how >= 1)
        point_at(h, 8, 4);
    if (how >= 2)
        hold_button(TRUE);
    SendMessageW(h, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(8, 4));
    observe("held", how);
    observe("  captured", GetCapture() == h);
    observe("  steps at once", asked);
    pump(1600);
    pos = (int)SendMessageW(h, UDM_GETPOS32, 0, 0);
    observe("  steps", asked);
    observe("  the position", pos);
    observe("  the last step", last.iDelta);
}

static void let_go(HWND h) {
    hold_button(FALSE);
    SendMessageW(h, WM_LBUTTONUP, 0, MAKELPARAM(8, 4));
}

static void mouse(void) {
    UDACCEL a[3] = {{0, 1}, {1, 100}}, got[4] = {{9, 9}, {9, 9}, {9, 9}, {9, 9}};
    HWND e = make(L"Edit", 0, 10, 10, 100, 24);
    HWND h = make(UPDOWN_CLASSW, UDS_SETBUDDYINT, 110, 10, 16, 24);
    int n, v;
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    /* The range none asked for runs down: up counts down. */
    SendMessageW(h, UDM_SETPOS, 0, 50);
    asked = vscrolls = ends = released = 0;
    click(h, 8, 4);
    check("mouse up goes to the maximum", says(e, L"49") && asked == 1 && last.iPos == 50 && last.iDelta == -1);
    check("mouse the notification", last.hdr.hwndFrom == h && last.hdr.idFrom == 7);
    check("mouse the scroll message", vscrolls == 1 && scroll_pos == 49 && scroller == h);
    observe("ends", ends);
    observe("NM_RELEASEDCAPTURE", released);
    check("mouse the end", ends == 1);
    check("mouse the capture released", GetCapture() != h);
    SendMessageW(h, UDM_SETRANGE, 0, MAKELPARAM(100, 0));
    click(h, 8, 4);
    check("mouse up", says(e, L"50") && last.iDelta == 1);
    click(h, 8, 20);
    check("mouse down", says(e, L"49") && last.iDelta == -1);
    refuse = 1;
    vscrolls = 0;
    click(h, 8, 4);
    check("mouse refused", says(e, L"49"));
    observe("scroll messages of a refused step", vscrolls);
    refuse = 0;
    instead = 7;
    click(h, 8, 4);
    check("mouse another change", says(e, L"56"));
    instead = 0;
    SetWindowTextW(e, L"77");
    click(h, 8, 4);
    check("mouse from what was typed", says(e, L"78") && last.iPos == 77);
    SendMessageW(h, UDM_SETPOS, 0, 100);
    vscrolls = 0;
    click(h, 8, 4);
    check("mouse stops at the end", says(e, L"100"));
    observe("scroll messages at the end", vscrolls);
    SetWindowLongPtrW(h, GWL_STYLE, GetWindowLongPtrW(h, GWL_STYLE) | UDS_WRAP);
    click(h, 8, 4);
    observe_text("UDS_WRAP given later", e);
    DestroyWindow(h);
    h = make(UPDOWN_CLASSW, UDS_SETBUDDYINT | UDS_WRAP, 110, 10, 16, 24);
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    SendMessageW(h, UDM_SETRANGE, 0, MAKELPARAM(100, 0));
    SendMessageW(h, UDM_SETPOS, 0, 100);
    click(h, 8, 4);
    observe_text("past the maximum", e);
    check("mouse wraps", says(e, L"0"));
    click(h, 8, 20);
    observe_text("past the minimum", e);
    check("mouse wraps back", says(e, L"100"));

    n = (int)SendMessageW(h, UDM_GETACCEL, 4, (LPARAM)got);
    observe("accelerations", n);
    for (v = 0; v < n && v < 4; v++) {
        observe("  seconds", got[v].nSec);
        observe("  units", got[v].nInc);
    }
    check("mouse accelerations", SendMessageW(h, UDM_SETACCEL, 2, (LPARAM)a) == TRUE);
    got[1].nInc = 9;
    check("mouse one of them", SendMessageW(h, UDM_GETACCEL, 1, (LPARAM)got) == 2 && got[0].nInc == 1 && got[1].nInc == 9);
    SendMessageW(h, UDM_SETRANGE32, 0, 100000);
    ShowWindow(top, SW_SHOWNOACTIVATE);
    for (v = 0; v < 2; v++) {
        repeat(h, v);
        let_go(h);
    }
    repeat(h, 2);
    v = (int)SendMessageW(h, UDM_GETPOS32, 0, 0);
    check("mouse captured", GetCapture() == h);
    check("mouse repeats", asked > 3);
    check("mouse goes faster", v > asked && last.iDelta == 100);
    /* Off the arrow it waits. */
    point_at(h, 8, 90);
    SendMessageW(h, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(8, 90));
    n = asked;
    pump(300);
    check("mouse off the arrow", asked == n);
    point_at(h, 8, 4);
    SendMessageW(h, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(8, 4));
    pump(300);
    observe("steps on it again", asked - n);
    check("mouse on it again", asked > n);
    ends = 0;
    let_go(h);
    n = asked;
    pump(300);
    check("mouse released", asked == n && ends == 1);
    EnableWindow(h, FALSE);
    click(h, 8, 4);
    observe("steps of a disabled control", asked - n);
    DestroyWindow(h);

    h = make(UPDOWN_CLASSW, UDS_HORZ, 110, 10, 32, 24);
    SendMessageW(h, UDM_SETRANGE, 0, MAKELPARAM(10, 0));
    hscrolls = vscrolls = 0;
    click(h, 24, 12);
    check("mouse right is up", (short)SendMessageW(h, UDM_GETPOS32, 0, 0) == 1 && hscrolls == 1 && !vscrolls);
    click(h, 8, 12);
    check("mouse left is down", (short)SendMessageW(h, UDM_GETPOS32, 0, 0) == 0);
    DestroyWindow(h);
    DestroyWindow(e);
}

static void keys(void) {
    WCHAR t[64];
    HWND e = make(L"Edit", 0, 10, 10, 100, 24);
    HWND h = make(UPDOWN_CLASSW, UDS_SETBUDDYINT | UDS_ARROWKEYS, 110, 10, 16, 24);
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    SendMessageW(h, UDM_SETRANGE, 0, MAKELPARAM(10, 0));
    SendMessageW(h, UDM_SETPOS, 0, 5);
    ends = 0;
    SendMessageW(e, WM_KEYDOWN, VK_UP, 1);
    check("keys up", says(e, L"6"));
    SendMessageW(e, WM_KEYUP, VK_UP, 0xC0000001);
    check("keys no end", ends == 0);
    SendMessageW(e, WM_KEYDOWN, VK_DOWN, 1);
    SendMessageW(e, WM_KEYDOWN, VK_DOWN, 0x40000001);
    SendMessageW(e, WM_KEYUP, VK_DOWN, 0xC0000001);
    check("keys down", says(e, L"4"));
    asked = ends = 0;
    SendMessageW(h, WM_KEYDOWN, VK_UP, 1);
    observe_text("a key on the control", e);
    observe("  steps", asked);
    SendMessageW(h, WM_KEYUP, VK_UP, 0xC0000001);
    observe_text("  after its release", e);
    observe("  ends", ends);
    SendMessageW(h, UDM_SETBUDDY, 0, 0);
    text(e, t);
    SendMessageW(e, WM_KEYDOWN, VK_UP, 1);
    check("keys not without the buddy", says(e, t));
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    DestroyWindow(h);
    text(e, t);
    SendMessageW(e, WM_KEYDOWN, VK_UP, 1);
    check("keys not without the control", says(e, t));
    DestroyWindow(e);
}

static void paint(void) {
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    HBITMAP bm = CreateCompatibleBitmap(screen, 20, 40);
    HGDIOBJ old = SelectObject(dc, bm);
    RECT all = {0, 0, 20, 40};
    HWND h = make(UPDOWN_CLASSW, 0, 0, 0, 20, 40);
    int x, y, dark[2] = {0, 0};
    FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
    SendMessageW(h, WM_PRINTCLIENT, (WPARAM)dc, PRF_CLIENT);
    for (y = 4; y < 36; y++)
        for (x = 4; x < 16; x++)
            if ((y < 17 || y >= 23) && GetPixel(dc, x, y) == GetSysColor(COLOR_BTNTEXT))
                dark[y >= 20]++;
    check("paint two arrows", dark[0] > 3 && dark[1] > 3);
    SelectObject(dc, old);
    DeleteObject(bm);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
    DestroyWindow(h);
}

void entry(void) {
    WNDCLASSW wc = {0};
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m11_updown";
    RegisterClassW(&wc);
    top = CreateWindowExW(0, wc.lpszClassName, NULL, WS_POPUP, 0, 0, 400, 300, NULL, NULL, wc.hInstance, NULL);
    class_part();
    range();
    buddy();
    mouse();
    keys();
    paint();
    DestroyWindow(top);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
