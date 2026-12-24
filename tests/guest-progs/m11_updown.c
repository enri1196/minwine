// level: kernel32-only
// link: user32 gdi32 comctl32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1223): the up-down control (msctls_updown32).
//
//   class     its family's and CreateUpDownControl's registration
//   range     the range, the position kept in it, 16 and 32 bits, a range
//             that runs downwards
//   buddy     the number in the buddy, its separators, hexadecimal, what the
//             user typed read back, a list box, the place beside the buddy
//   mouse     the arrows: the notification, a refusal, another change, the
//             scroll messages, wrapping, the repeat and its acceleration
//   keys      the buddy's arrow keys
//   paint     the arrows drawn
//
// Self-checking, from Learn ("Up-Down Control Reference"); the "observe"
// lines are what Learn leaves open, for a run on Windows.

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
    check("class missing before", !GetClassInfoW(NULL, UPDOWN_CLASSW, &wc));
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
    RECT r, b;
    HWND e = make(L"Edit", 0, 10, 10, 100, 24), l, h, e2;
    int i;
    BOOL bad = 5;
    SetWindowTextW(e, L"x");
    h = make(UPDOWN_CLASSW, UDS_AUTOBUDDY | UDS_ALIGNRIGHT | UDS_SETBUDDYINT | UDS_ARROWKEYS, 0, 0, 0, 0);
    check("buddy the window before", (HWND)SendMessageW(h, UDM_GETBUDDY, 0, 0) == e);
    r = where(h);
    b = where(e);
    check("buddy beside it", r.left == b.right && r.right == 110 && r.top == b.top && r.bottom == b.bottom);
    observe("width given", r.right - r.left - GetSystemMetrics(SM_CXVSCROLL));
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    b = where(e);
    check("buddy named again", b.left == 10 && b.right == r.left);
    text(e, t);
    observe("its text before a position", t[0] == 'x' ? -1 : t[0]);
    SendMessageW(h, UDM_SETRANGE32, (WPARAM)-5000000, 5000000);
    SendMessageW(h, UDM_SETPOS32, 0, -1234567);
    GetLocaleInfoW(LOCALE_USER_DEFAULT, LOCALE_STHOUSAND, sep, 8);
    wsprintfW(t, L"-1%s234%s567", sep, sep);
    check("buddy separators", says(e, t));
    check("buddy read back", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == -1234567 && !bad);
    SetWindowTextW(e, L"4321");
    check("buddy typed", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == 4321 && !bad);
    SetWindowTextW(e, L"6000000");
    SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad);
    check("buddy out of the range", bad);
    SetWindowTextW(e, L"many");
    check("buddy no number", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == 4321 && bad);
    SendMessageW(h, UDM_SETRANGE32, 0, 5000000);
    SendMessageW(h, UDM_SETPOS32, 0, 255);
    SendMessageW(h, UDM_SETBASE, 16, 0);
    text(e, t);
    check("buddy hexadecimal", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == 255 && !bad);
    put(lstrcmpW(t, L"0x00FF") ? "observe hexadecimal another form\r\n" : "observe hexadecimal 0x00FF\r\n");
    e2 = make(L"Edit", 0, 200, 10, 100, 24);
    check("buddy the one before", (HWND)SendMessageW(h, UDM_SETBUDDY, (WPARAM)e2, 0) == e);
    b = where(e);
    observe("room given back", b.right - 110);
    b = where(e2);
    r = where(h);
    check("buddy another one", r.left == b.right && r.right == 300);
    DestroyWindow(e2);
    SendMessageW(h, UDM_SETPOS32, 0, 9);
    check("buddy gone", (int)SendMessageW(h, UDM_GETPOS32, 0, (LPARAM)&bad) == 9 && bad);
    DestroyWindow(h);

    h = make(UPDOWN_CLASSW, UDS_ALIGNLEFT | UDS_SETBUDDYINT | UDS_NOTHOUSANDS, 0, 0, 12, 0);
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    r = where(h);
    b = where(e);
    check("buddy at its left", r.left == 10 && r.right == 22 && b.left == 22 && b.right == 110);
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
    check("mouse the end", ends == 1 && released == 1 && GetCapture() != h);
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
    check("mouse wraps", says(e, L"0"));
    click(h, 8, 20);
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
    SendMessageW(h, UDM_SETPOS32, 0, 0);
    asked = 0;
    SendMessageW(h, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(8, 4));
    check("mouse captured", GetCapture() == h && asked == 1);
    pump(1600);
    v = (int)SendMessageW(h, UDM_GETPOS32, 0, 0);
    check("mouse repeats", asked > 3);
    check("mouse goes faster", v > asked && last.iDelta == 100);
    /* Off the arrow it waits. */
    SendMessageW(h, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(8, 90));
    n = asked;
    pump(300);
    check("mouse off the arrow", asked == n);
    SendMessageW(h, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(8, 4));
    pump(300);
    check("mouse on it again", asked > n);
    ends = 0;
    SendMessageW(h, WM_LBUTTONUP, 0, MAKELPARAM(8, 4));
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
    HWND e = make(L"Edit", 0, 10, 10, 100, 24);
    HWND h = make(UPDOWN_CLASSW, UDS_SETBUDDYINT | UDS_ARROWKEYS, 110, 10, 16, 24);
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    SendMessageW(h, UDM_SETRANGE, 0, MAKELPARAM(10, 0));
    SendMessageW(h, UDM_SETPOS, 0, 5);
    ends = 0;
    SendMessageW(e, WM_KEYDOWN, VK_UP, 1);
    check("keys up", says(e, L"6"));
    SendMessageW(e, WM_KEYUP, VK_UP, 0xC0000001);
    observe("ends of a key", ends);
    SendMessageW(e, WM_KEYDOWN, VK_DOWN, 1);
    SendMessageW(e, WM_KEYDOWN, VK_DOWN, 0x40000001);
    SendMessageW(e, WM_KEYUP, VK_DOWN, 0xC0000001);
    check("keys down", says(e, L"4"));
    SendMessageW(h, WM_KEYDOWN, VK_UP, 1);
    SendMessageW(h, WM_KEYUP, VK_UP, 0xC0000001);
    check("keys on the control", says(e, L"5"));
    SendMessageW(h, UDM_SETBUDDY, 0, 0);
    SendMessageW(e, WM_KEYDOWN, VK_UP, 1);
    check("keys not without the buddy", says(e, L"5"));
    SendMessageW(h, UDM_SETBUDDY, (WPARAM)e, 0);
    DestroyWindow(h);
    SendMessageW(e, WM_KEYDOWN, VK_UP, 1);
    check("keys not without the control", says(e, L"5"));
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
