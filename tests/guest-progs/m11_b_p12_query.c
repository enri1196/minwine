// level: kernel32-only
// link: user32 gdi32
// M11 (D1314): what a program asks about windows, threads and their input
// state, and the small calls that act on one window.
//
// Self-checking. The scenarios come from the functions' pages on Microsoft
// Learn and, for those without one, from phnt's declarations; what these
// leave open and minwine decided is marked "inferred".

#include "m11_b_p12.h"

#ifndef GUI_INMENUMODE
#define GUI_INMENUMODE 4
#endif

typedef int(WINAPI *InternalText)(HWND, WCHAR *, int);
typedef HWND(WINAPI *WindowOf)(HWND);
typedef BOOL(WINAPI *Ask)(HWND);
typedef int(WINAPI *RgnEx)(HWND, HRGN, LONG);
typedef BOOL(WINAPI *Attached)(ULONG);
typedef HWND(WINAPI *Receiver)(HANDLE);
typedef HWND(WINAPI *Indirect)(void *);
typedef BOOL(WINAPI *Convert)(BOOL);
typedef void(WINAPI *Switch)(HWND, BOOL);
typedef BOOL(WINAPI *End)(HWND, BOOL, BOOL);
typedef struct {
    DWORD device, origin;
} Source;
typedef BOOL(WINAPI *SourceOf)(Source *);
typedef BOOL(WINAPI *AltTabW)(HWND, int, void *, WCHAR *, UINT);

static HINSTANCE self;
static HWND main_window;
static WNDPROC old_button;
static UINT in_destroy, in_destroy_other;
static Source sent_source;
static BOOL refuse;
static int opens;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_DESTROY) {
        Ask f = USER32(Ask, "IsWindowInDestroy");
        in_destroy = f(h);
        in_destroy_other = f(main_window);
    }
    if (m == WM_USER) USER32(SourceOf, "GetCurrentInputMessageSource")(&sent_source);
    if (m == WM_CLOSE && refuse) return 0;
    if (m == WM_QUERYOPEN) opens++;
    return DefWindowProcW(h, m, w, l);
}

static LRESULT CALLBACK button(HWND h, UINT m, WPARAM w, LPARAM l) { return CallWindowProcW(old_button, h, m, w, l); }

static HWND child(const WCHAR *class, DWORD style, int x, int y, int cx, int cy) {
    return CreateWindowExW(0, class, L"", WS_CHILD | style, x, y, cx, cy, main_window, NULL, self, NULL);
}

static BOOL is(const WCHAR *class, const WCHAR *type, DWORD style) {
    WCHAR b[40];
    HWND h = child(class, style, 0, 0, 10, 10);
    UINT n = RealGetWindowClassW(h, b, 40);
    DestroyWindow(h);
    return n == (UINT)lstrlenW(type) && !lstrcmpiW(b, type);
}

static void classes(void) {
    WNDCLASSW c;
    GetClassInfoW(NULL, L"Button", &c);
    old_button = c.lpfnWndProc;
    c.lpfnWndProc = button;
    c.lpszClassName = L"P12Super";
    c.hInstance = self;
    RegisterClassW(&c);
    check("a class made from Button is a Button", is(L"P12Super", L"Button", 0));
    check("the system's own classes", is(L"Static", L"Static", 0) && is(L"Edit", L"Edit", 0) && is(L"ScrollBar", L"ScrollBar", 0));
    check("list and combo box", is(L"ListBox", L"ListBox", 0) && is(L"ComboBox", L"ComboBox", CBS_DROPDOWNLIST));
    check("a program's class", is(L"P12Query", L"P12Query", 0));
    WCHAR w[4];
    char a[40];
    HWND h = child(L"P12Super", 0, 0, 0, 10, 10);
    check("cut to the buffer", RealGetWindowClassW(h, w, 4) == 3 && !lstrcmpW(w, L"But"));
    check("RealGetWindowClassA", RealGetWindowClassA(h, a, 40) == 6 && !lstrcmpA(a, "Button"));
    check("without A or W: A", USER32(UINT(WINAPI *)(HWND, char *, UINT), "RealGetWindowClass")(h, a, 40) == 6 && !lstrcmpA(a, "Button"));
    DestroyWindow(h);
    FAILS("RealGetWindowClass: a bad window", RealGetWindowClassW(h, w, 4), ERROR_INVALID_WINDOW_HANDLE);
}

static void points(void) {
    // From the front: a group box, a static control, a button behind both.
    HWND label = child(L"Static", WS_VISIBLE, 60, 20, 20, 20), behind = child(L"Button", WS_VISIBLE, 10, 10, 30, 30);
    HWND group = child(L"Button", WS_VISIBLE | BS_GROUPBOX, 0, 0, 100, 100);
    SetWindowPos(group, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    POINT p = {20, 20}, s = {65, 25}, e = {105, 105}, o = {-5, -5};
    check("ChildWindowFromPoint: the group box", ChildWindowFromPoint(main_window, p) == group);
    check("RealChildWindowFromPoint: the one behind", RealChildWindowFromPoint(main_window, p) == behind);
    check("a static control is found", RealChildWindowFromPoint(main_window, s) == label);
    check("no child: the parent", RealChildWindowFromPoint(main_window, e) == main_window);
    check("outside: NULL", RealChildWindowFromPoint(main_window, o) == NULL);
    DestroyWindow(label);
    DestroyWindow(behind);
    DestroyWindow(group);
}

static void words(void) {
    HWND h = child(L"P12Query", 0, 0, 0, 10, 10);
    check("SetWindowWord", SetWindowWord(h, 2, 0xBEEF) == 0 && GetWindowWord(h, 2) == 0xBEEF);
    check("beside its neighbours", GetWindowLongW(h, 0) == (LONG)0xBEEF0000);
    FAILS("past the extra bytes", GetWindowWord(h, 8), ERROR_INVALID_INDEX);
    SetWindowLongPtrW(h, GWLP_ID, 0x1234);
    // Native run r2 (D1419): not the identifier's word; the error is inferred.
    FAILS("no word of the identifier", GetWindowWord(h, GWLP_ID), ERROR_INVALID_INDEX);
    FAILS("no such index", GetWindowWord(h, -7), ERROR_INVALID_INDEX);
    check("SetClassWord", SetClassWord(h, 2, 0xCAFE) == 0 && GetClassWord(main_window, 2) == 0xCAFE);
    check("GCW_ATOM", GetClassWord(h, GCW_ATOM) == (WORD)GetClassLongW(h, GCW_ATOM) && GetClassWord(h, GCW_ATOM));
    FAILS("GetClassWord: a bad window", GetClassWord((HWND)(LONG_PTR)0x7ff0, 0), ERROR_INVALID_WINDOW_HANDLE);
    DestroyWindow(h);
}

static void names(void) {
    WCHAR w[MAX_PATH], m[MAX_PATH];
    char a[MAX_PATH], ma[MAX_PATH];
    InternalText text = USER32(InternalText, "InternalGetWindowText");
    check("InternalGetWindowText", text(main_window, w, 40) == 10 && !lstrcmpW(w, L"P12 window"));
    check("cut to the buffer", text(main_window, w, 4) == 3 && !lstrcmpW(w, L"P12"));
    check("a bad window: 0 and no text", text((HWND)(LONG_PTR)0x7ff0, w, 4) == 0 && !w[0]);
    GetModuleFileNameW(NULL, m, MAX_PATH);
    GetModuleFileNameA(NULL, ma, MAX_PATH);
    check("GetWindowModuleFileNameW", GetWindowModuleFileNameW(main_window, w, MAX_PATH) == (UINT)lstrlenW(m) && !lstrcmpW(w, m));
    check("GetWindowModuleFileNameA", GetWindowModuleFileNameA(main_window, a, MAX_PATH) == (UINT)lstrlenA(ma) && !lstrcmpA(a, ma));
    UINT(WINAPI * module)(HWND, char *, UINT) = USER32(UINT(WINAPI *)(HWND, char *, UINT), "GetWindowModuleFileName");
    check("without A or W: A", module(main_window, a, MAX_PATH) == (UINT)lstrlenA(ma) && !lstrcmpA(a, ma));
}

static HANDLE ready, go;
static HWND other_window;

static DWORD WINAPI other(void *p) {
    Convert gui = USER32(Convert, "IsGUIThread");
    check("a new thread is no GUI thread", !gui(FALSE));
    check("nor after asking", !gui(FALSE));
    GUITHREADINFO g = {sizeof(g)};
    FAILS("GetGUIThreadInfo: no such thread", GetGUIThreadInfo(3, &g), ERROR_INVALID_PARAMETER);
    check("it is converted", gui(TRUE) && gui(FALSE));
    check("then it has an empty state", GetGUIThreadInfo(GetCurrentThreadId(), &g) && !g.hwndActive && !g.hwndFocus && !g.flags);
    other_window = CreateWindowExW(0, L"P12Query", L"", WS_POPUP, 0, 0, 10, 10, HWND_MESSAGE, NULL, self, NULL);
    SetEvent(ready);
    WaitForSingleObject(go, 10000);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    return 0;
}

static DWORD WINAPI sender(void *p) {
    SendMessageW(main_window, WM_USER, 0, 0);
    return 0;
}

static void threads(void) {
    GUITHREADINFO g = {sizeof(g)};
    DWORD me = GetCurrentThreadId(), id;
    HWND e = child(L"P12Query", WS_VISIBLE, 5, 5, 50, 20);
    SetFocus(e);
    SetCapture(main_window);
    CreateCaret(e, NULL, 2, 9);
    SetCaretPos(3, 4);
    check("GetGUIThreadInfo", GetGUIThreadInfo(me, &g) && g.hwndFocus == e && g.hwndCapture == main_window);
    check("the active window", g.hwndActive == main_window);
    check("the caret, hidden", g.hwndCaret == e && !(g.flags & GUI_CARETBLINKING));
    check("its place", g.rcCaret.left == 3 && g.rcCaret.top == 4 && g.rcCaret.right == 5 && g.rcCaret.bottom == 13);
    ShowCaret(e);
    check("the caret, shown", GetGUIThreadInfo(me, &g) && g.flags == GUI_CARETBLINKING);
    DestroyCaret();
    ReleaseCapture();
    DestroyWindow(e);
    g.cbSize = 4;
    FAILS("a wrong size", GetGUIThreadInfo(me, &g), ERROR_INVALID_PARAMETER);

    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    go = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, other, NULL, 0, &id);
    WaitForSingleObject(ready, 10000);
    Attached attached = USER32(Attached, "IsThreadMessageQueueAttached");
    check("a queue of its own", !attached(id) && !attached(0));
    AttachThreadInput(id, me, TRUE);
    check("attached", attached(id) && attached(0));
    AttachThreadInput(id, me, FALSE);
    check("detached", !attached(id) && !attached(0));

    check("IsHungAppWindow: starting", !IsHungAppWindow(other_window));
    Sleep(2000);
    check("two seconds without messages", !IsHungAppWindow(other_window));
    Sleep(3600);
    check("over five seconds", IsHungAppWindow(other_window));
    check("this thread's window does not hang", !IsHungAppWindow((HWND)(LONG_PTR)0x7ff0));
    SetEvent(go);
    Sleep(300);
    check("waiting for messages again", !IsHungAppWindow(other_window));
    PostThreadMessageW(id, WM_QUIT, 0, 0);
    WaitForSingleObject(t, 10000);

    Receiver receiver = USER32(Receiver, "GetSendMessageReceiver");
    t = CreateThread(NULL, 0, sender, NULL, 0, &id);
    for (int i = 0; i < 200 && !receiver((HANDLE)(ULONG_PTR)id); i++) Sleep(10);
    check("GetSendMessageReceiver", receiver((HANDLE)(ULONG_PTR)id) == main_window);
    check("it sends nothing itself", receiver((HANDLE)(ULONG_PTR)me) == NULL);
    MSG m;
    while (MsgWaitForMultipleObjects(1, &t, FALSE, 10000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    check("done", receiver((HANDLE)(ULONG_PTR)id) == NULL);
}

static void sources(void) {
    SourceOf source = USER32(SourceOf, "GetCurrentInputMessageSource");
    Source s = {9, 9};
    MSG m;
    PostMessageW(main_window, WM_APP, 0, 0);
    while (PeekMessageW(&m, main_window, WM_APP, WM_APP, PM_REMOVE)) {
    }
    check("a posted message has no source", source(&s) && s.device == 0 && s.origin == 0);
    INPUT in = {0};
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = VK_F24;
    if (GetForegroundWindow() == main_window) {
        SendInput(1, &in, sizeof(in));
        in.ki.dwFlags = KEYEVENTF_KEYUP;
        SendInput(1, &in, sizeof(in));
        BOOL got = FALSE;
        for (int i = 0; i < 100 && !got; i++, Sleep(10)) got = PeekMessageW(&m, NULL, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE);
        check("a key of SendInput: keyboard, injected", got && source(&s) && s.device == 1 && s.origin == 2);
        SendMessageW(main_window, WM_USER, 0, 0);
        minwine_own("GetUnpredictedMessagePos", USER32(DWORD(WINAPI *)(void), "GetUnpredictedMessagePos")() == GetMessagePos());
        while (PeekMessageW(&m, NULL, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE)) {
        }
    } else {
        put("the window is not in the foreground: no key is sent\r\n");
    }
}

static void bars(void) {
    TITLEBARINFO t = {sizeof(t)};
    RECT r;
    HWND h = CreateWindowExW(0, L"P12Query", L"", WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, 0, 0, 300, 200, NULL, NULL, self, NULL);
    GetWindowRect(h, &r);
    check("GetTitleBarInfo", GetTitleBarInfo(h, &t));
    check("its height", t.rcTitleBar.bottom - t.rcTitleBar.top == GetSystemMetrics(SM_CYCAPTION));
    check("inside the window", t.rcTitleBar.left > r.left && t.rcTitleBar.right < r.right && t.rcTitleBar.top > r.top);
    check("the bar can have the focus", t.rgstate[0] == STATE_SYSTEM_FOCUSABLE);
    check("minimize and close work", t.rgstate[2] == 0 && t.rgstate[5] == 0);
    check("maximize is grayed", t.rgstate[3] == STATE_SYSTEM_UNAVAILABLE);
    check("no help button", t.rgstate[4] == STATE_SYSTEM_INVISIBLE);
    DestroyWindow(h);
    h = CreateWindowExW(0, L"P12Query", L"", WS_POPUP, 0, 0, 300, 200, NULL, NULL, self, NULL);
    minwine_own("a window without one", GetTitleBarInfo(h, &t) && (t.rgstate[0] & STATE_SYSTEM_INVISIBLE) && t.rgstate[5] == STATE_SYSTEM_INVISIBLE);
    t.cbSize = 0;
    FAILS("a wrong size", GetTitleBarInfo(h, &t), ERROR_INVALID_PARAMETER);
    DestroyWindow(h);
    t.cbSize = sizeof(t);
    FAILS("a bad window", GetTitleBarInfo(h, &t), ERROR_INVALID_WINDOW_HANDLE);
}

// Other programs' owned windows that show: AnyPopup is about the whole screen,
// and native run r2's desktop had one (D1419).
static BOOL CALLBACK popup_of_others(HWND h, LPARAM found) {
    DWORD pid;
    GetWindowThreadProcessId(h, &pid);
    if (pid != GetCurrentProcessId() && IsWindowVisible(h) && GetWindow(h, GW_OWNER)) *(BOOL *)found = TRUE;
    return TRUE;
}

static void tree(void) {
    HWND c = child(L"P12Query", 0, 0, 0, 100, 100);
    HWND g = CreateWindowExW(0, L"P12Query", L"", WS_CHILD, 0, 0, 10, 10, c, NULL, self, NULL);
    WindowOf top = USER32(WindowOf, "GetTopLevelWindow");
    Ask is_top = USER32(Ask, "IsTopLevelWindow");
    check("GetTopLevelWindow", top(g) == main_window && top(main_window) == main_window);
    FAILS("of a bad window", top((HWND)(LONG_PTR)0x7ff0), ERROR_INVALID_WINDOW_HANDLE);
    check("IsTopLevelWindow", is_top(main_window) && !is_top(g));
    check("IsServerSideWindow", !USER32(Ask, "IsServerSideWindow")(main_window));
    check("IsWindowArranged", !USER32(Ask, "IsWindowArranged")(main_window));
    DestroyWindow(g);
    check("IsWindowInDestroy", in_destroy == 0x80 && in_destroy_other == 0);
    DestroyWindow(c);

    BOOL others = FALSE;
    EnumWindows(popup_of_others, (LPARAM)&others);
    check("AnyPopup: none", others || !AnyPopup());
    HWND o = CreateWindowExW(WS_EX_NOACTIVATE, L"P12Query", L"", WS_POPUP, 0, 0, 50, 50, main_window, NULL, self, NULL);
    check("a hidden owned window is none", others || !AnyPopup());
    ShowWindow(o, SW_SHOWNOACTIVATE);
    check("an owned window that shows", AnyPopup());
    DestroyWindow(o);
}

static void regions(void) {
    HWND h = CreateWindowExW(0, L"P12Query", L"", WS_POPUP, 0, 0, 100, 100, NULL, NULL, self, NULL);
    HRGN r = CreateRectRgn(0, 0, 0, 0);
    RECT b;
    RgnEx get = USER32(RgnEx, "GetWindowRgnEx"), set = USER32(RgnEx, "SetWindowRgnEx");
    check("no region", get(h, r, 0) == ERROR);
    minwine_own("SetWindowRgnEx", set(h, CreateRectRgn(5, 6, 70, 80), FALSE) != 0);
    minwine_own("GetWindowRgnEx", get(h, r, 0) == SIMPLEREGION && GetRgnBox(r, &b) && b.left == 5 && b.bottom == 80);
    DeleteObject(r);
    DestroyWindow(h);
}

static void actions(void) {
    CREATESTRUCTW cs = {0};
    cs.hInstance = self;
    cs.lpszClass = L"P12Query";
    cs.lpszName = L"made";
    cs.style = WS_OVERLAPPEDWINDOW;
    cs.cx = 200;
    cs.cy = 150;
    HWND h = USER32(Indirect, "CreateWindowIndirect")(&cs);
    WCHAR t[10];
    RECT r;
    GetWindowRect(h, &r);
    minwine_own("CreateWindowIndirect", GetWindowTextW(h, t, 10) == 4 && r.right - r.left == 200);
    // Windows made no such window (native run r2, D1419), so the rest has one
    // of CreateWindowEx.
    if (h) DestroyWindow(h);
    h = CreateWindowExW(0, L"P12Query", L"made", WS_OVERLAPPEDWINDOW, 0, 0, 200, 150, NULL, NULL, self, NULL);

    ShowWindow(h, SW_SHOWMINNOACTIVE);
    check("minimized", IsIconic(h));
    opens = 0;
    check("OpenIcon", OpenIcon(h) && !IsIconic(h) && opens == 1);
    RECT again;
    GetWindowRect(h, &again);
    check("its size is back", again.right - again.left == 200 && again.bottom - again.top == 150);
    FAILS("OpenIcon: a bad window", OpenIcon((HWND)(LONG_PTR)0x7ff0), ERROR_INVALID_WINDOW_HANDLE);

    Switch sw = USER32(Switch, "SwitchToThisWindow");
    sw(main_window, FALSE);
    check("SwitchToThisWindow", GetActiveWindow() == main_window);
    ShowWindow(h, SW_SHOWMINNOACTIVE);
    sw(h, TRUE);
    check("it opens a minimized window (inferred)", GetActiveWindow() == h && !IsIconic(h));

    End end_task = USER32(End, "EndTask");
    refuse = TRUE;
    check("EndTask: a window that stays", !end_task(h, FALSE, FALSE) && IsWindow(h));
    check("by force", end_task(h, FALSE, TRUE) && !IsWindow(h));
    refuse = FALSE;
    h = CreateWindowExW(0, L"P12Query", L"made", WS_OVERLAPPEDWINDOW, 0, 0, 200, 150, NULL, NULL, self, NULL);
    check("EndTask: a window that closes", end_task(h, FALSE, FALSE) && !IsWindow(h));
    // Native run D36 (docs/m11-evidence/typed/D36).
    FAILS("EndTask: a bad window", end_task(h, FALSE, FALSE), ERROR_INVALID_HANDLE);

    DWORD info[16] = {40};
    OWN_FAILS("GetAltTabInfoW: no ALT+TAB window", USER32(AltTabW, "GetAltTabInfoW")(main_window, -1, info, NULL, 0), ERROR_INVALID_PARAMETER);
    FAILS("GetAltTabInfoA: a bad window", USER32(AltTabW, "GetAltTabInfoA")(h, -1, info, NULL, 0), ERROR_INVALID_WINDOW_HANDLE);
    FAILS("GetAltTabInfo: a bad window", USER32(AltTabW, "GetAltTabInfo")(h, -1, info, NULL, 0), ERROR_INVALID_WINDOW_HANDLE);
}

void entry(void) {
    begin();
    self = GetModuleHandleW(NULL);
    WNDCLASSW c = {0};
    c.hInstance = self;
    c.lpfnWndProc = proc;
    c.lpszClassName = L"P12Query";
    c.cbWndExtra = 8;
    c.cbClsExtra = 8;
    RegisterClassW(&c);
    main_window = CreateWindowExW(0, L"P12Query", L"P12 window", WS_OVERLAPPEDWINDOW, 0, 0, 400, 300, NULL, NULL, self, NULL);
    ShowWindow(main_window, SW_SHOW);
    SetForegroundWindow(main_window);
    MSG m;
    for (int i = 0; i < 30; i++, Sleep(10))
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    classes();
    points();
    words();
    names();
    sources();
    bars();
    tree();
    regions();
    threads();
    actions();
    DestroyWindow(main_window);
    end();
}
