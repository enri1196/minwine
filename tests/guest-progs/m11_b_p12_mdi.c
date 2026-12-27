// level: kernel32-only
// link: user32 gdi32
//
// M11 (D1314): the multiple-document interface of user32 - the MDICLIENT
// class, CreateMDIWindow, DefFrameProc, DefMDIChildProc and
// TranslateMDISysAccel - and TileWindows, CascadeWindows and
// ArrangeIconicWindows. m11_b_p12_mdi_x86 builds it for x86.
//
// Self-checking. Each scenario was designed from Learn: "About the Multiple
// Document Interface", the pages of the WM_MDI* messages and of the functions,
// CLIENTCREATESTRUCT, MDICREATESTRUCT and WM_NCACTIVATE. What Learn leaves open
// (the items' text, the frame's title, the exact places) is minwine's and is
// marked "inferred" here. No window is ever shown on the desktop but in the last
// part (windows that end while the client works on them): the frame
// stays hidden, and a child's own state does not depend on it.

#include "m11_b_p12.h"

#define FIRST 5000
#define MAGIC 0x1234

static HWND frame, client;
static HMENU bar, windows;

// The messages the children got, while `logging`.
static struct {
    HWND h;
    UINT m;
    WPARAM wp;
    LPARAM lp;
} seen[32];
static int seens;
static BOOL logging;
// The child that keeps its activation, and what the last WM_CREATE carried.
static HWND stubborn;
static MDICREATESTRUCTW made;
static LONG made_style, made_ex;
static char made_title[32];

static LRESULT child(HWND h, UINT m, WPARAM wp, LPARAM lp, BOOL ansi) {
    if (logging && seens < 32 && (m == WM_MDIACTIVATE || m == WM_NCACTIVATE || m == WM_SYSCOMMAND)) {
        seen[seens].h = h;
        seen[seens].m = m;
        seen[seens].wp = wp;
        seen[seens++].lp = lp;
    }
    if (m == WM_CREATE) {
        CREATESTRUCTW *c = (CREATESTRUCTW *)lp;
        made = *(MDICREATESTRUCTW *)c->lpCreateParams;
        made_style = c->style;
        made_ex = (LONG)c->dwExStyle;
        if (ansi) lstrcpynA(made_title, (const char *)made.szTitle, sizeof made_title);
        else WideCharToMultiByte(CP_ACP, 0, made.szTitle, -1, made_title, sizeof made_title, NULL, NULL);
    }
    if (m == WM_NCACTIVATE && !wp && h == stubborn) return FALSE;
    return ansi ? DefMDIChildProcA(h, m, wp, lp) : DefMDIChildProcW(h, m, wp, lp);
}

static LRESULT CALLBACK child_w(HWND h, UINT m, WPARAM wp, LPARAM lp) { return child(h, m, wp, lp, FALSE); }
static LRESULT CALLBACK child_a(HWND h, UINT m, WPARAM wp, LPARAM lp) { return child(h, m, wp, lp, TRUE); }

static LRESULT CALLBACK frame_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    return DefFrameProcW(h, client, m, wp, lp);
}

static HWND active(BOOL *zoomed) { return (HWND)SendMessageW(client, WM_MDIGETACTIVE, 0, (LPARAM)zoomed); }

// Item `at` of the window menu is child `id`'s, with the text `text`.
static BOOL item(int at, UINT id, const char *text, BOOL checked) {
    char s[64];
    return GetMenuItemID(windows, at) == id && GetMenuStringA(windows, at, s, sizeof s, MF_BYPOSITION) && !lstrcmpA(s, text) &&
           !!(GetMenuState(windows, at, MF_BYPOSITION) & MF_CHECKED) == checked;
}

static RECT place(HWND h) {
    RECT r;
    GetWindowRect(h, &r);
    MapWindowPoints(NULL, GetParent(h), (POINT *)&r, 2);
    return r;
}

static BOOL is(RECT r, int l, int t, int right, int b) {
    return r.left == l && r.top == t && r.right == right && r.bottom == b;
}

// Was `h` sent `m` with these, among what was seen?
static int saw(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    for (int i = 0; i < seens; i++)
        if (seen[i].h == h && seen[i].m == m && seen[i].wp == wp && (m != WM_MDIACTIVATE || seen[i].lp == lp)) return i + 1;
    return 0;
}

static void title_is(const char *name, const char *want) {
    char s[64];
    GetWindowTextA(frame, s, sizeof s);
    check(name, !lstrcmpA(s, want));
}

static HWND kids[3];

static void create(HINSTANCE in) {
    CLIENTCREATESTRUCT cc = {windows, FIRST};
    client = CreateWindowExW(0, L"MDICLIENT", L"", WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN, 0, 0, 600, 400, frame, NULL, in, &cc);
    check("a window of the class MDICLIENT", client != NULL);
    check("no child is active at first", active(NULL) == NULL && GetMenuItemCount(windows) == 1);

    SetLastError(0);
    check("CreateMDIWindow without a client",
          !CreateMDIWindowW(L"p12.child", L"x", 0, 0, 0, 9, 9, NULL, in, 0) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);

    // Three ways: the function, the message, the extended style.
    kids[0] = CreateMDIWindowA("p12.childa", "One", 0, 10, 20, 200, 150, client, in, MAGIC);
    check("CreateMDIWindowA", kids[0] && GetParent(kids[0]) == client && is(place(kids[0]), 10, 20, 210, 170));
    check("its MDICREATESTRUCT", made.lParam == MAGIC && !lstrcmpA(made_title, "One") && made.x == 10 && made.cy == 150);
    // Learn, MDICREATESTRUCT.style: without MDIS_ALLCHILDSTYLES these are always there.
    LONG always = WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | WS_SYSMENU | WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    minwine_own("a child's styles", (made_style & always) == always && (made_ex & WS_EX_MDICHILD));

    MDICREATESTRUCTW mc = {L"p12.child", L"Two & more", in, 30, 40, 220, 160, 0, MAGIC + 1};
    kids[1] = (HWND)SendMessageW(client, WM_MDICREATE, 0, (LPARAM)&mc);
    check("WM_MDICREATE", kids[1] && made.lParam == MAGIC + 1 && is(place(kids[1]), 30, 40, 250, 200));
    kids[2] = CreateWindowExW(WS_EX_MDICHILD, L"p12.child", L"Three", 0, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
                              client, NULL, in, (void *)(ULONG_PTR)(MAGIC + 2));
    check("CreateWindowEx with WS_EX_MDICHILD", kids[2] && made.lParam == MAGIC + 2 && !lstrcmpA(made_title, "Three"));
    RECT r = place(kids[2]), all;
    GetClientRect(client, &all);
    check("a default place is inside the client", r.left >= 0 && r.top >= 0 && r.right <= all.right && r.bottom <= all.bottom &&
                                                      r.right - r.left > 100 && r.bottom - r.top > 100);

    check("the newest child is active", active(NULL) == kids[2]);
    // Learn, CLIENTCREATESTRUCT: ascending identifiers from idFirstChild.
    check("the identifiers", GetDlgCtrlID(kids[0]) == FIRST && GetDlgCtrlID(kids[1]) == FIRST + 1 && GetDlgCtrlID(kids[2]) == FIRST + 2);
    // Learn: the window menu gets the titles, the active child's checked. The
    // digits and the doubled '&' are inferred.
    check("the window menu", GetMenuItemCount(windows) == 5 && (GetMenuState(windows, 1, MF_BYPOSITION) & MF_SEPARATOR) &&
                                 item(2, FIRST, "&1 One", FALSE) && item(3, FIRST + 1, "&2 Two && more", FALSE) &&
                                 item(4, FIRST + 2, "&3 Three", TRUE));
    SetWindowTextA(kids[0], "Uno");
    check("a new title reaches the menu", item(2, FIRST, "&1 Uno", FALSE));
}

static void activation(void) {
    seens = 0;
    logging = TRUE;
    SendMessageW(client, WM_MDIACTIVATE, (WPARAM)kids[0], 0);
    logging = FALSE;
    // Learn, WM_MDIACTIVATE: both get it, with the child losing and the one
    // taking the activation.
    int a = saw(kids[2], WM_MDIACTIVATE, (WPARAM)kids[2], (LPARAM)kids[0]);
    int b = saw(kids[0], WM_MDIACTIVATE, (WPARAM)kids[2], (LPARAM)kids[0]);
    check("WM_MDIACTIVATE reaches both children", a && b && a < b);
    check("the active child is on top", active(NULL) == kids[0] && GetTopWindow(client) == kids[0]);
    check("and checked", item(2, FIRST, "&1 Uno", TRUE) && item(4, FIRST + 2, "&3 Three", FALSE));

    // Z-order: 0, 2, 1.
    SendMessageW(client, WM_MDINEXT, 0, 0);
    check("WM_MDINEXT takes the one below", active(NULL) == kids[2]);
    check("the one it left goes to the bottom", GetWindow(kids[2], GW_HWNDLAST) == kids[0]);
    SendMessageW(client, WM_MDINEXT, 0, 1);
    check("the previous one is the one it left", active(NULL) == kids[0]);

    // Learn, DefFrameProc: WM_COMMAND with a child's identifier activates it.
    SendMessageW(frame, WM_COMMAND, FIRST + 1, 0);
    check("a choice of the window menu", active(NULL) == kids[1]);

    // Through DefMDIChildProc: the system menu's Next.
    SendMessageW(kids[1], WM_SYSCOMMAND, SC_NEXTWINDOW, 0);
    check("SC_NEXTWINDOW", active(NULL) != kids[1]);
    SendMessageW(client, WM_MDIACTIVATE, (WPARAM)kids[1], 0);

    // Learn, WM_NCACTIVATE: FALSE prevents the change while deactivating. Only
    // the children of an active frame are told.
    SetActiveWindow(frame);
    if (GetActiveWindow() == frame) {
        stubborn = kids[1];
        SendMessageW(client, WM_MDIACTIVATE, (WPARAM)kids[0], 0);
        check("a child can keep its activation", active(NULL) == kids[1]);
        stubborn = NULL;
        SendMessageW(client, WM_MDIACTIVATE, (WPARAM)kids[0], 0);
        check("and give it up", active(NULL) == kids[0]);
        check("the focus follows", GetFocus() == kids[0]);
        SetFocus(kids[1]);
        check("the focus activates a child", active(NULL) == kids[1]);
    }
}

static void maximize(void) {
    BOOL zoomed = 7;
    RECT c, r;
    int items = GetMenuItemCount(bar);
    SendMessageW(client, WM_MDIMAXIMIZE, (WPARAM)kids[0], 0);
    check("WM_MDIMAXIMIZE", active(&zoomed) == kids[0] && zoomed == TRUE && IsZoomed(kids[0]));
    // Learn: "the client area of the child window fills the MDI client window".
    GetClientRect(client, &c);
    GetClientRect(kids[0], &r);
    MapWindowPoints(kids[0], client, (POINT *)&r, 2);
    check("its client area is the client window's", EqualRect(&r, &c));
    // Learn: the menu bar has the child's window menu and buttons. Their number
    // is inferred.
    check("the menu bar has the child's window menu", GetMenuItemCount(bar) == items + 4 && GetSubMenu(bar, 0) == GetSystemMenu(kids[0], FALSE));
    title_is("the frame's title names the child", "Frame - [Uno]");
    SetWindowTextA(frame, "Other");
    title_is("a new title of the frame", "Other - [Uno]");
    SetWindowTextA(kids[0], "Eins");
    title_is("a new title of the child", "Other - [Eins]");

    SendMessageW(client, WM_MDIACTIVATE, (WPARAM)kids[1], 0);
    check("the maximized state goes on to the next child", IsZoomed(kids[1]) && !IsZoomed(kids[0]) && active(NULL) == kids[1]);
    title_is("the title follows", "Other - [Two & more]");
    check("the menu bar follows", GetMenuItemCount(bar) == items + 4 && GetSubMenu(bar, 0) == GetSystemMenu(kids[1], FALSE));

    SetWindowPos(client, NULL, 0, 0, 500, 300, SWP_NOZORDER | SWP_NOACTIVATE);
    GetClientRect(client, &c);
    GetClientRect(kids[1], &r);
    check("a maximized child follows the client's size", EqualRect(&r, &c));

    // Learn: DefFrameProc sends the buttons' commands on to the child.
    SendMessageW(frame, WM_COMMAND, SC_RESTORE, 0);
    check("Restore from the menu bar", !IsZoomed(kids[1]) && is(place(kids[1]), 30, 40, 250, 200));
    title_is("the title is the frame's again", "Other");
    check("and the menu bar", GetMenuItemCount(bar) == items && GetSubMenu(bar, 0) == windows);
    active(&zoomed);
    check("WM_MDIGETACTIVE says so", zoomed == FALSE);

    // Learn, WM_MDISETMENU: the old frame menu; the list moves to the new one.
    HMENU other = CreateMenu(), popup = CreatePopupMenu(), was = windows;
    AppendMenuA(other, MF_POPUP, (UINT_PTR)popup, "Win");
    HMENU old = (HMENU)SendMessageW(client, WM_MDISETMENU, (WPARAM)other, (LPARAM)popup);
    windows = popup;
    check("WM_MDISETMENU", old == bar && GetMenu(frame) == other && GetMenuItemCount(was) == 1 && GetMenuItemCount(popup) == 4 &&
                               item(2, FIRST + 1, "&2 Two && more", TRUE));
    SendMessageW(client, WM_MDISETMENU, (WPARAM)bar, (LPARAM)was);
    windows = was;
    check("and back", GetMenu(frame) == bar && GetMenuItemCount(windows) == 5);
    DestroyMenu(other);
}

// Do the rectangles cover the client without a gap or an overlap?
static BOOL covers(int cx, int cy) {
    long area = 0;
    for (int i = 0; i < 3; i++) {
        RECT a = place(kids[i]), x;
        if (a.left < 0 || a.top < 0 || a.right > cx || a.bottom > cy) return FALSE;
        area += (a.right - a.left) * (a.bottom - a.top);
        for (int k = 0; k < i; k++) {
            RECT b = place(kids[k]);
            if (IntersectRect(&x, &a, &b)) return FALSE;
        }
    }
    return area == (long)cx * cy;
}

static void arrange(void) {
    SetWindowPos(client, NULL, 0, 0, 600, 390, SWP_NOZORDER | SWP_NOACTIVATE);
    minwine_own("WM_MDITILE side by side", SendMessageW(client, WM_MDITILE, MDITILE_VERTICAL, 0) == TRUE && covers(600, 390));
    minwine_own("WM_MDITILE one above the other", SendMessageW(client, WM_MDITILE, MDITILE_HORIZONTAL, 0) == TRUE && covers(600, 390) &&
                                                place(kids[0]).right == 600);
    minwine_own("WM_MDICASCADE", SendMessageW(client, WM_MDICASCADE, 0, 0) == TRUE);
    // From the bottom of the stack to its top, each lower and further right.
    HWND h = GetWindow(kids[0], GW_HWNDLAST);
    RECT last = place(h);
    BOOL steps = last.left == 0 && last.top == 0;
    while ((h = GetWindow(h, GW_HWNDPREV))) {
        RECT r = place(h);
        steps &= r.left > last.left && r.top > last.top && r.right - r.left == last.right - last.left;
        last = r;
    }
    check("a cascade steps down and right", steps);

    EnableWindow(kids[1], FALSE);
    RECT kept = place(kids[1]);
    SendMessageW(client, WM_MDITILE, MDITILE_HORIZONTAL | MDITILE_SKIPDISABLED, 0);
    RECT now = place(kids[1]);
    check("MDITILE_SKIPDISABLED", EqualRect(&kept, &now) && place(kids[0]).bottom - place(kids[0]).top == 195);
    EnableWindow(kids[1], TRUE);

    ShowWindow(kids[0], SW_MINIMIZE);
    ShowWindow(kids[1], SW_MINIMIZE);
    UINT row = ArrangeIconicWindows(client);
    RECT a = place(kids[0]), b = place(kids[1]);
    minwine_own("ArrangeIconicWindows: the height of a row", row == (UINT)GetSystemMetrics(SM_CYMINSPACING));
    check("the minimized children are at the lower edge", IsIconic(kids[0]) && a.bottom <= 390 && a.bottom > 390 - (int)row &&
                                                              a.top == b.top && (a.right <= b.left || b.right <= a.left));
    SendMessageW(client, WM_MDITILE, MDITILE_HORIZONTAL, 0);
    minwine_own("tiling leaves the icons' row free", place(kids[2]).bottom == 390 - (int)row);
    SendMessageW(client, WM_MDIRESTORE, (WPARAM)kids[0], 0);
    check("WM_MDIRESTORE", !IsIconic(kids[0]) && active(NULL) == kids[0]);
    SendMessageW(client, WM_MDIRESTORE, (WPARAM)kids[1], 0);
}

static void any_parent(HINSTANCE in) {
    HWND p = CreateWindowExW(0, L"p12.plain", L"", WS_CHILD, 0, 0, 300, 300, GetParent(client), NULL, in, NULL), k[4];
    RECT area = {20, 10, 220, 110};
    for (int i = 0; i < 4; i++) k[i] = CreateWindowExW(0, L"p12.plain", L"", WS_CHILD | WS_THICKFRAME | WS_VISIBLE, i, i, 50, 50, p, NULL, in, NULL);
    SetLastError(0);
    check("TileWindows of a bad parent",
          !TileWindows((HWND)(UINT_PTR)0x1234, 0, NULL, 0, NULL) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    minwine_own("TileWindows of all children", TileWindows(p, MDITILE_VERTICAL, &area, 0, NULL) == 4 && place(k[0]).right - place(k[0]).left == 100 &&
                                             place(k[0]).bottom - place(k[0]).top == 50);
    HWND two[2] = {k[3], k[1]};
    minwine_own("TileWindows of two in their order", TileWindows(p, MDITILE_VERTICAL, &area, 2, two) == 2 && is(place(k[3]), 20, 10, 120, 110) &&
                                                   is(place(k[1]), 120, 10, 220, 110));
    ShowWindow(k[1], SW_HIDE);
    minwine_own("a hidden window is left out", TileWindows(p, MDITILE_VERTICAL, &area, 2, two) == 1 && is(place(k[3]), 20, 10, 220, 110));
    ShowWindow(k[1], SW_SHOWNA);
    area.bottom = 210;
    minwine_own("CascadeWindows of two in their order", CascadeWindows(p, 0, &area, 2, two) == 2 && place(k[3]).left == 20 && place(k[3]).top == 10 &&
                                                      place(k[1]).left > 20 && place(k[1]).top > 10);
    // Undocumented; the signatures are phnt's, "all children" is inferred.
    RECT c;
    GetClientRect(p, &c);
    ULONG_PTR(WINAPI * tile)(HWND, ULONG) = USER32(ULONG_PTR(WINAPI *)(HWND, ULONG), "TileChildWindows");
    ULONG_PTR(WINAPI * cascade)(HWND, ULONG) = USER32(ULONG_PTR(WINAPI *)(HWND, ULONG), "CascadeChildWindows");
    void(WINAPI * scroll)(HWND, LONG, LONG) = USER32(void(WINAPI *)(HWND, LONG, LONG), "ScrollChildren");
    BOOL quarters = tile(p, MDITILE_HORIZONTAL) == 4;
    for (int i = 0; i < 4; i++) {
        RECT q = place(k[i]);
        quarters &= q.right - q.left == 150 && q.bottom - q.top == 150;
    }
    minwine_own("TileChildWindows", quarters && c.right == 300 && c.bottom == 300);
    minwine_own("CascadeChildWindows", cascade(p, 0) == 4 && place(k[3]).left == 0 && place(k[3]).top == 0);
    // A child 100 pixels past the right edge: the far end of the scroll range
    // brings it back to that edge, and what was at the left edge 100 out.
    for (int i = 0; i < 4; i++) SetWindowPos(k[i], NULL, i == 3 ? c.right + 50 : 0, 0, 50, 50, SWP_NOZORDER | SWP_NOACTIVATE);
    scroll(p, WM_HSCROLL, SB_RIGHT);
    minwine_own("ScrollChildren", place(k[3]).right == c.right && place(k[0]).left == -100 && place(k[0]).top == 0);
    check("a parent without children", CascadeWindows(k[0], 0, NULL, 0, NULL) == 0);
    DestroyWindow(p);
}

static BOOL key(UINT m, WPARAM vk, LPARAM lp) {
    MSG g = {active(NULL), m, vk, lp};
    seens = 0;
    logging = TRUE;
    BOOL r = TranslateMDISysAccel(client, &g);
    logging = FALSE;
    return r;
}

static void accelerators(void) {
    BYTE state[256] = {0};
    SendMessageW(client, WM_MDIACTIVATE, (WPARAM)kids[2], 0);
    check("a key without Ctrl is no accelerator", !key(WM_KEYDOWN, VK_F6, 1) && active(NULL) == kids[2]);
    state[VK_CONTROL] = 0x80;
    SetKeyboardState(state);
    check("nor is another key, nor a released one", !key(WM_KEYDOWN, 'A', 1) && !key(WM_KEYUP, VK_F6, 1));
    check("Ctrl+F6 goes to the next child", key(WM_KEYDOWN, VK_F6, 1) && active(NULL) != kids[2] && seens && seen[0].h == kids[2] &&
                                                seen[0].m == WM_SYSCOMMAND && (seen[0].wp & 0xFFF0) == SC_NEXTWINDOW);
    SendMessageW(client, WM_MDIACTIVATE, (WPARAM)kids[2], 0);
    check("Ctrl+F4 closes the active one", key(WM_KEYDOWN, VK_F4, 1) && !IsWindow(kids[2]));
    state[VK_CONTROL] = 0;
    SetKeyboardState(state);
    SetLastError(0);
    MSG g = {frame, WM_KEYDOWN, VK_F6, 1};
    check("a window that is no client", !TranslateMDISysAccel(frame, &g));
}

static void closing(HINSTANCE in) {
    // Learn, CLIENTCREATESTRUCT: the identifiers are made contiguous again.
    check("another child is active", active(NULL) == kids[0] || active(NULL) == kids[1]);
    kids[2] = CreateMDIWindowW(L"p12.child", L"Four", 0, 0, 0, 100, 100, client, in, 0);
    SendMessageW(client, WM_MDIDESTROY, (WPARAM)kids[0], 0);
    check("WM_MDIDESTROY", !IsWindow(kids[0]) && active(NULL) == kids[2]);
    check("the identifiers close up", GetDlgCtrlID(kids[1]) == FIRST && GetDlgCtrlID(kids[2]) == FIRST + 1);
    check("and the window menu", GetMenuItemCount(windows) == 4 && item(2, FIRST, "&1 Two && more", FALSE) && item(3, FIRST + 1, "&2 Four", TRUE));
    SendMessageW(kids[2], WM_CLOSE, 0, 0);
    check("WM_CLOSE ends a child", !IsWindow(kids[2]) && active(NULL) == kids[1]);
    SendMessageW(client, WM_MDIDESTROY, (WPARAM)kids[1], 0);
    check("without a child none is active", active(NULL) == NULL && GetMenuItemCount(windows) == 1);

    // Learn, "Child Window Data" and "Multiple Document Menus": nine children
    // are listed, and More Windows after them.
    HWND many[11];
    for (int i = 0; i < 11; i++) many[i] = CreateMDIWindowW(L"p12.child", L"n", 0, 0, 0, 100, 100, client, in, 0);
    char s[32] = "";
    GetMenuStringA(windows, 11, s, sizeof s, MF_BYPOSITION);
    check("at most nine children are listed", GetMenuItemCount(windows) == 12 && item(10, FIRST + 8, "&9 n", FALSE) && s[0] &&
                                                  GetMenuItemID(windows, 11) == FIRST + 9);
    SendMessageW(frame, WM_COMMAND, FIRST + 8, 0);
    check("the ninth can be chosen", active(NULL) == many[8]);
}

static void frames(void) {
    // Learn, DefFrameProc: WM_SIZE fits the client to the frame.
    SetWindowPos(frame, NULL, 0, 0, 640, 480, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE);
    RECT f;
    GetClientRect(frame, &f);
    SendMessageW(frame, WM_SIZE, SIZE_RESTORED, MAKELPARAM(f.right, f.bottom));
    check("the client fills the frame", is(place(client), 0, 0, f.right, f.bottom));
    // Without a client it is DefWindowProc.
    check("DefFrameProc without a client", DefFrameProcW(frame, NULL, WM_SETTEXT, 0, (LPARAM)L"plain") == TRUE &&
                                               DefFrameProcA(frame, NULL, WM_GETTEXTLENGTH, 0, 0) == 5);
}

// Learn (WM_MDIDESTROY) has a child ended by that message alone. After
// DestroyWindow the client of Windows went on with other children than these
// checks expect (native run r2, D1419).
static void destroyed(HINSTANCE in) {
    HWND h = CreateMDIWindowW(L"p12.child", L"gone", 0, 0, 0, 100, 100, client, in, 0);
    DestroyWindow(h);
    minwine_own("DestroyWindow of the active child", IsWindow(active(NULL)));
}

// A window procedure may end any window at any message: here the frame, the
// client or the child itself, or it activates or maximizes another child, while
// the client works on its children. The client's memory is not touched after
// its end: the blocks taken in its place keep what is in them. That is asked of
// minwine alone: Windows ends the program here (0xC000041D, native run r2,
// D1419).
static struct {
    HWND frame, client, kids[3];
    UINT at;
    int what;
    volatile BYTE *volatile blocks[64];
} g;

static void strike(HWND h) {
    g.at = 0;
    switch (g.what) {
    case 0: DestroyWindow(g.frame); break;
    case 1: DestroyWindow(g.client); break;
    case 2: DestroyWindow(h); break;
    case 3: SendMessageW(g.client, WM_MDIACTIVATE, (WPARAM)g.kids[1], 0); break;
    default: SendMessageW(g.client, WM_MDIMAXIMIZE, (WPARAM)g.kids[1], 0); break;
    }
    for (int i = 0; i < 64; i++) {
        g.blocks[i] = HeapAlloc(GetProcessHeap(), 0, 8 + 8 * i);
        for (int k = 0; k < 8 + 8 * i; k++) g.blocks[i][k] = 0xAB;
    }
}

static LRESULT CALLBACK struck_child(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (g.at && m == g.at) strike(h);
    return DefMDIChildProcW(h, m, wp, lp);
}

static LRESULT CALLBACK struck_frame(HWND h, UINT m, WPARAM wp, LPARAM lp) { return DefFrameProcW(h, g.client, m, wp, lp); }

static BOOL strikes(HINSTANCE in, UINT at, int what, int act, int *hit) {
    HMENU top = CreateMenu(), list = CreatePopupMenu();
    AppendMenuA(top, MF_POPUP, (UINT_PTR)list, "&Window");
    g.at = 0;
    g.what = what;
    for (int i = 0; i < 64; i++) g.blocks[i] = NULL;
    g.frame = CreateWindowExW(0, L"p12.struckframe", L"F", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 640, 480, NULL, top, in, NULL);
    CLIENTCREATESTRUCT cc = {list, FIRST};
    g.client = CreateWindowExW(0, L"MDICLIENT", L"", WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_HSCROLL | WS_VSCROLL, 0, 0, 600, 400,
                               g.frame, NULL, in, &cc);
    for (int i = 0; i < 3; i++) g.kids[i] = CreateMDIWindowW(L"p12.struck", L"k", 0, 10 * i, 10 * i, 200, 150, g.client, in, 0);
    SetActiveWindow(g.frame);
    g.at = at;
    switch (act) {
    case 0: SendMessageW(g.client, WM_MDIACTIVATE, (WPARAM)g.kids[0], 0); break;
    case 1: SendMessageW(g.client, WM_MDIMAXIMIZE, (WPARAM)g.kids[0], 0); break;
    case 2: SendMessageW(g.client, WM_MDITILE, 0, 0); break;
    case 3: SendMessageW(g.client, WM_MDINEXT, 0, 0); break;
    case 4: CreateMDIWindowW(L"p12.struck", L"new", 0, 0, 0, 900, 900, g.client, in, 0); break;
    case 5: SendMessageW(g.client, WM_MDIDESTROY, (WPARAM)g.kids[2], 0); break;
    default: SetWindowPos(g.kids[2], NULL, -50, -50, 900, 900, SWP_NOZORDER); break;
    }
    *hit += !g.at;
    g.at = 0;
    BOOL ok = HeapValidate(GetProcessHeap(), 0, NULL);
    for (int i = 0; i < 64; i++) {
        for (int k = 0; g.blocks[i] && k < 8 + 8 * i; k++) ok &= g.blocks[i][k] == 0xAB;
        if (g.blocks[i]) HeapFree(GetProcessHeap(), 0, (void *)g.blocks[i]);
    }
    if (IsWindow(g.frame)) DestroyWindow(g.frame);
    return ok;
}

static void struck(HINSTANCE in) {
    static const UINT at[] = {WM_NCACTIVATE, WM_MDIACTIVATE, WM_SETFOCUS, WM_KILLFOCUS, WM_SIZE, WM_WINDOWPOSCHANGING, WM_WINDOWPOSCHANGED};
    static const char *const name[] = {"the frame can end at any message", "the client can end at any message",
                                       "a child can end at any message", "a child can activate another at any message",
                                       "a child can maximize another at any message"};
    for (int what = 0; what < 5; what++) {
        BOOL ok = TRUE;
        int hit = 0;
        for (int i = 0; i < (int)(sizeof at / sizeof *at); i++)
            for (int act = 0; act < 7; act++) ok &= strikes(in, at[i], what, act, &hit);
        minwine_own(name[what], ok && hit > 0);
    }
}

// A child made without WS_EX_MDICHILD is not one of the client's children: not
// activated, not listed, no identifier (inferred from Learn, WS_EX_MDICHILD).
static void plain_child(HINSTANCE in) {
    HWND before = active(NULL);
    int items = GetMenuItemCount(windows);
    HWND w = CreateWindowExW(0, L"p12.plain", L"plain", WS_CHILD | WS_VISIBLE, 0, 0, 50, 50, client, (HMENU)7, in, NULL);
    SendMessageW(client, WM_MDIACTIVATE, (WPARAM)w, 0);
    check("another window in the client is no MDI child", w && active(NULL) == before && GetMenuItemCount(windows) == items && GetDlgCtrlID(w) == 7);
    DestroyWindow(w);
}

void entry(void) {
    HINSTANCE in = GetModuleHandleW(NULL);
    begin();
    WNDCLASSW c = {0};
    c.hInstance = in;
    c.lpfnWndProc = child_w;
    c.lpszClassName = L"p12.child";
    RegisterClassW(&c);
    c.lpfnWndProc = frame_proc;
    c.lpszClassName = L"p12.frame";
    RegisterClassW(&c);
    c.lpfnWndProc = DefWindowProcW;
    c.lpszClassName = L"p12.plain";
    RegisterClassW(&c);
    WNDCLASSA a = {0};
    a.hInstance = in;
    a.lpfnWndProc = child_a;
    a.lpszClassName = "p12.childa";
    RegisterClassA(&a);
    reg(L"p12.struck", struck_child);
    reg(L"p12.struckframe", struck_frame);

    bar = CreateMenu();
    windows = CreatePopupMenu();
    AppendMenuA(windows, MF_STRING, 1, "Tile");
    AppendMenuA(bar, MF_POPUP, (UINT_PTR)windows, "&Window");
    frame = CreateWindowExW(0, L"p12.frame", L"Frame", WS_OVERLAPPEDWINDOW, 0, 0, 640, 480, NULL, bar, in, NULL);
    check("the frame", frame != NULL);
    create(in);
    activation();
    maximize();
    arrange();
    any_parent(in);
    accelerators();
    closing(in);
    plain_child(in);
    frames();
    destroyed(in);
    DestroyWindow(frame);
    check("the client goes with the frame", !IsWindow(client));
    struck(in);
    end();
}
