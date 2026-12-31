// level: crt
// link: user32 gdi32 ole32
// cflags: -fms-extensions
//
// M11, D1500 (observation only): what Windows' user32 answers in its input functions when a
// place is bad, when a callback leaves by an exception or takes windows away, when the focus or
// the capture goes meanwhile, and which button a program sees while the buttons are swapped.
// Each part runs in a process of its own. Prints no address, handle or id.
#define USER_PROBES_ONLY
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused"
#include "m11_typed_user_probe2.c"
#pragma clang diagnostic pop

// ------------------------------------------------------------ bad places

static long long answer;
static DWORD left_error;
static HWND one;
static HACCEL table;
static UINT number;
static BYTE keys[256];
static ACCEL entry = {FVIRTKEY, 'A', 7};
#define BAD(X)                                                                                                                   \
    X(GetCursorPos, GetCursorPos(closed()))                                                                                      \
    X(GetPhysicalCursorPos, GetPhysicalCursorPos(closed()))                                                                      \
    X(ClipCursor, ClipCursor(closed()))                                                                                          \
    X(GetClipCursor, GetClipCursor(closed()))                                                                                    \
    X(GetLastInputInfo, GetLastInputInfo(closed()))                                                                              \
    X(TrackMouseEvent, TrackMouseEvent(closed()))                                                                                \
    X(GetKeyboardState, GetKeyboardState(closed()))                                                                              \
    X(SetKeyboardState, SetKeyboardState(closed()))                                                                              \
    X(GetKeyboardLayoutList, GetKeyboardLayoutList(5, closed()))                                                                 \
    X(GetKeyboardLayoutNameW, GetKeyboardLayoutNameW(closed()))                                                                  \
    X(GetKeyboardLayoutNameA, GetKeyboardLayoutNameA(closed()))                                                                  \
    X(LoadKeyboardLayoutW, LoadKeyboardLayoutW(closed(), 0) != 0)                                                                \
    X(LoadKeyboardLayoutA, LoadKeyboardLayoutA(closed(), 0) != 0)                                                                \
    X(GetKeyNameTextW, GetKeyNameTextW(0x1E0000, closed(), 50))                                                                  \
    X(GetKeyNameTextA, GetKeyNameTextA(0x1E0000, closed(), 50))                                                                  \
    X(ToUnicode_state, ToUnicode('A', 0x1E, closed(), (WCHAR[5]){0}, 5, 0))                                                      \
    X(ToUnicode_out, ToUnicode('A', 0x1E, keys, closed(), 5, 0))                                                                 \
    X(ToAscii_state, ToAscii('A', 0x1E, closed(), (WORD[2]){0}, 0))                                                              \
    X(ToAscii_out, ToAscii('A', 0x1E, keys, closed(), 0))                                                                        \
    X(SendInput, SendInput(1, closed(), sizeof(INPUT)))                                                                          \
    X(RegisterRawInputDevices, RegisterRawInputDevices(closed(), 1, sizeof(RAWINPUTDEVICE)))                                     \
    X(GetRegisteredRawInputDevices, GetRegisteredRawInputDevices(NULL, closed(), sizeof(RAWINPUTDEVICE)))                        \
    X(GetRawInputDeviceList, GetRawInputDeviceList(NULL, closed(), sizeof(RAWINPUTDEVICELIST)))                                  \
    X(GetRawInputDeviceInfoW, GetRawInputDeviceInfoW(NULL, RIDI_DEVICENAME, NULL, closed()))                                     \
    X(GetRawInputBuffer, GetRawInputBuffer(NULL, closed(), sizeof(RAWINPUTHEADER)))                                              \
    X(GetRawInputData, GetRawInputData(NULL, RID_INPUT, NULL, closed(), sizeof(RAWINPUTHEADER)))                                 \
    X(CreateAcceleratorTableW, CreateAcceleratorTableW(closed(), 1) != 0)                                                        \
    X(CreateAcceleratorTableA, CreateAcceleratorTableA(closed(), 1) != 0)                                                        \
    X(CopyAcceleratorTableW, CopyAcceleratorTableW(table, closed(), 1))                                                          \
    X(CopyAcceleratorTableA, CopyAcceleratorTableA(table, closed(), 1))                                                          \
    X(LoadAcceleratorsW, LoadAcceleratorsW(GetModuleHandleW(NULL), closed()) != 0)                                               \
    X(LoadAcceleratorsA, LoadAcceleratorsA(GetModuleHandleW(NULL), closed()) != 0)                                               \
    X(TranslateAcceleratorW, TranslateAcceleratorW(one, table, closed()))                                                        \
    X(TranslateAcceleratorA, TranslateAcceleratorA(one, table, closed()))                                                        \
    X(GetMouseMovePointsEx_in, GetMouseMovePointsEx(sizeof(MOUSEMOVEPOINT), closed(), (MOUSEMOVEPOINT[5]){{0}}, 5, GMMP_USE_DISPLAY_POINTS)) \
    X(GetMouseMovePointsEx_out, GetMouseMovePointsEx(sizeof(MOUSEMOVEPOINT), &here, closed(), 5, GMMP_USE_DISPLAY_POINTS))       \
    X(SetGestureConfig, SetGestureConfig(one, 0, 1, closed(), sizeof(GESTURECONFIG)))                                            \
    X(GetGestureConfig, GetGestureConfig(one, 0, 0, &number, closed(), sizeof(GESTURECONFIG)))                                   \
    X(GetGestureConfig_count, GetGestureConfig(one, 0, 0, closed(), &gesture, sizeof(GESTURECONFIG)))                            \
    X(GetGestureInfo, GetGestureInfo((HGESTUREINFO)1, closed()))                                                                 \
    X(IsTouchWindow, IsTouchWindow(one, closed()))                                                                               \
    X(GetWindowInfo, GetWindowInfo(one, closed()))                                                                               \
    X(FlashWindowEx, FlashWindowEx(closed()))                                                                                    \
    X(ChangeWindowMessageFilterEx, ChangeWindowMessageFilterEx(one, WM_APP, MSGFLT_ALLOW, closed()))                             \
    X(GetPointerType, GetPointerType(1, closed()))                                                                               \
    X(GetPointerDevices, GetPointerDevices(closed(), NULL))                                                                      \
    X(DefRawInputProc, (long long)DefRawInputProc(closed(), 1, sizeof(RAWINPUTHEADER)))
static MOUSEMOVEPOINT here;
static GESTURECONFIG gesture;
#define DEFINE(name, call) \
    static void bad_##name(void) { SetLastError(5), answer = (long long)(call), left_error = GetLastError(); }
BAD(DEFINE)
static const struct {
    const char *name;
    void (*f)(void);
} bad[] = {
#define ENTRY(name, call) {#name, bad_##name},
    BAD(ENTRY)};

static void bad_places(void) {
    one = make(NULL, WS_POPUP), table = CreateAcceleratorTableW(&entry, 1), number = 1, gesture.dwID = 0;
    // A step to start from, for the places in the history of the mouse.
    INPUT i = {.type = INPUT_MOUSE, .mi = {.dx = 3, .dy = 3, .dwFlags = MOUSEEVENTF_MOVE}};
    SendInput(1, &i, sizeof i), pump(100);
    POINT p;
    GetCursorPos(&p), here.x = p.x & 0xFFFF, here.y = p.y & 0xFFFF;
    for (size_t k = 0; k < COUNT(bad); k++) {
        answer = 0, left_error = 0, number = 1;
        const DWORD code = raised(bad[k].f);
        if (code) printf("%s: exception %08lx", bad[k].name, code);
        else printf("%s: %lld/%lu", bad[k].name, answer, left_error);
        for (int n = 0; n < 5; n++) raised(bad[k].f);
        const int before = blocks();
        for (int n = 0; n < 100; n++) raised(bad[k].f);
        printf("%s\n", blocks() - before > 50 ? ", blocks lost" : ""), fflush(stdout);
    }
}

// ------------------------------------------------------------ enumerations

static int enum_mode, enum_seen;
static HWND few[4];
static BOOL CALLBACK takes(HWND h, LPARAM lp) {
    int which = -1;
    for (int i = 0; i < 4; i++) if (h == few[i]) which = i;
    if (which < 0) return TRUE;
    note(" %d", which);
    if (!enum_seen++) {
        if (enum_mode == 1) for (int i = 0; i < 4; i++) if (i != which) DestroyWindow(few[i]);
        if (enum_mode == 2) note(" made %d", make(lp ? (HWND)lp : NULL, lp ? WS_CHILD : WS_POPUP) != NULL);
        if (enum_mode == 3) return SetLastError(77), FALSE;
        if (enum_mode == 4) return SetLastError(0), FALSE;
        if (enum_mode == 5 && lp) SetParent(few[1], NULL);
    }
    return TRUE;
}
static void enumerations(void) {
    for (int child = 0; child < 3; child++)
        for (enum_mode = 0; enum_mode < 6; enum_mode++) {
            main_one = make(NULL, WS_POPUP), enum_seen = 0;
            for (int i = 0; i < 4; i++) few[i] = make(child == 1 ? main_one : NULL, child == 1 ? WS_CHILD : WS_POPUP);
            SetLastError(5);
            const BOOL ok = child == 0 ? EnumWindows(takes, 0) : child == 1 ? EnumChildWindows(main_one, takes, (LPARAM)main_one) : EnumThreadWindows(GetCurrentThreadId(), takes, 0);
            note(" -> %d/%lu", ok, GetLastError());
            printf("%s, %d", child == 0 ? "windows" : child == 1 ? "children" : "of the thread", enum_mode), told("");
            for (int i = 0; i < 4; i++) DestroyWindow(few[i]);
            DestroyWindow(main_one);
        }
    main_one = make(NULL, WS_POPUP), make(main_one, WS_CHILD);
    SetLastError(5);
    BOOL ok = EnumThreadWindows(1, takes, 0);
    say("no such thread %d/%lu", ok, GetLastError()), SetLastError(5);
    ok = EnumChildWindows((HWND)(LONG_PTR)0x77777, takes, 0);
    say("no such window %d/%lu", ok, GetLastError());
}
static void e_windows(void) { EnumWindows(NULL, 0); }
static void e_children(void) { EnumChildWindows(main_one, NULL, 0); }
static void e_thread(void) { EnumThreadWindows(GetCurrentThreadId(), NULL, 0); }
static void no_callback(void) {
    main_one = make(NULL, WS_POPUP), make(main_one, WS_CHILD);
    say("windows %08lx", raised(e_windows)), say("children %08lx", raised(e_children)), say("thread %08lx", raised(e_thread));
}

// ------------------------------------------------------------ focus and capture that go meanwhile

static HWND first, second;
static const char *who(HWND h) { return h == NULL ? "none" : h == first ? "first" : h == second ? "second" : h == main_one ? "main" : "other"; }
static int focus_mode;
static int focus_act(HWND h, UINT m, WPARAM wp, LPARAM lp, LRESULT *r UNUSED) {
    if (m != WM_SETFOCUS && m != WM_KILLFOCUS && m != WM_CAPTURECHANGED && m != WM_ACTIVATE) return 0;
    if (m == WM_CAPTURECHANGED) note(" %s:capture-to-%s", who(h), who((HWND)lp));
    else if (m == WM_ACTIVATE) note(" %s:activate-%d", who(h), LOWORD(wp));
    else note(" %s:%s(%s)", who(h), m == WM_SETFOCUS ? "set" : "kill", who((HWND)wp));
    if (depth) return 0;
    depth++;
    if (m == WM_KILLFOCUS || m == WM_CAPTURECHANGED) {
        if (focus_mode == 1) DestroyWindow(second);
        if (focus_mode == 2) DestroyWindow(first);
        if (focus_mode == 3) m == WM_KILLFOCUS ? SetFocus(main_one) : SetCapture(main_one);
        if (focus_mode == 4) SetLastError(77);
    }
    if (m == WM_SETFOCUS && focus_mode == 5) SetFocus(main_one);
    depth--;
    return 0;
}
static void focus_goes(void) {
    for (focus_mode = 0; focus_mode < 6; focus_mode++)
        for (int capture = 0; capture < 2; capture++) {
            act = NULL, main_one = make(NULL, WS_OVERLAPPEDWINDOW | WS_VISIBLE);
            first = make(main_one, WS_CHILD | WS_VISIBLE), second = make(main_one, WS_CHILD | WS_VISIBLE);
            SetActiveWindow(main_one), capture ? SetCapture(first) : SetFocus(first), pump(50);
            act = focus_act, depth = 0, *trace = 0, SetLastError(5);
            HWND was = capture ? SetCapture(second) : SetFocus(second);
            const DWORD e = GetLastError();
            note(" -> was %s/%lu, now %s", who(was), e, who(capture ? GetCapture() : GetFocus()));
            printf("%s %d", capture ? "capture" : "focus", focus_mode), told("");
            act = NULL, ReleaseCapture(), DestroyWindow(main_one), pump(20);
        }
    act = NULL, main_one = make(NULL, WS_POPUP | WS_VISIBLE);
#define SAYS(call) (SetLastError(5), was = (void *)(LONG_PTR)(call), say(#call ": %d/%lu", was != NULL, GetLastError()))
    void *was;
    const HWND none = (HWND)(LONG_PTR)0x77777;
    SetFocus(main_one);
    SAYS(SetFocus(none)), SAYS(SetActiveWindow(none)), SAYS(SetCapture(none)), SAYS(SetForegroundWindow(none)), SAYS(SetFocus(NULL)), SAYS(SetFocus(NULL));
    SAYS(ReleaseCapture()), SAYS(GetWindow(none, GW_OWNER)), SAYS(GetWindow(main_one, 77)), SAYS(GetAncestor(none, GA_ROOT)), SAYS(GetAncestor(main_one, 9));
    SAYS(IsChild(none, main_one)), SAYS(GetTopWindow(none)), SAYS(GetDlgCtrlID(none)), SAYS(BringWindowToTop(none)), SAYS(GetLastActivePopup(none));
    SAYS(ChildWindowFromPoint(none, ((POINT){0, 0}))), SAYS(ShowOwnedPopups(none, TRUE)), SAYS(FlashWindow(none, TRUE));
}
static void f_focus(void) { SetFocus(GetFocus() == first ? second : first); }
static void f_capture(void) { SetCapture(GetCapture() == first ? second : first); }
static void focus_leaves(void) {
    main_one = make(NULL, WS_OVERLAPPEDWINDOW | WS_VISIBLE);
    first = make(main_one, WS_CHILD | WS_VISIBLE), second = make(main_one, WS_CHILD | WS_VISIBLE);
    SetActiveWindow(main_one), SetFocus(first), SetCapture(first);
    act = throws, when = WM_KILLFOCUS;
    DWORD e = raised(f_focus);
    say("focus %08lx, now %s", e, who(GetFocus()));
    when = WM_CAPTURECHANGED, e = raised(f_capture);
    say("capture %08lx, now %s", e, who(GetCapture()));
}

// ------------------------------------------------------------ the menu key, by thread

static int sees_menu(HWND h UNUSED, UINT m, WPARAM wp, LPARAM lp UNUSED, LRESULT *r) {
    if (m != WM_SYSCOMMAND) return 0;
    note(" command %x", (unsigned)wp);
    return *r = 0, 1;
}
static DWORD WINAPI presses(void *h) {
    DefWindowProcW(h, WM_KEYDOWN, 'A', 1);
    return 0;
}
static void menu_key(void) {
    act = sees_menu, main_one = make(NULL, WS_OVERLAPPEDWINDOW);
    static const struct {
        UINT down, up;
        WPARAM vk;
        const char *name;
    } all[] = {{WM_SYSKEYDOWN, WM_SYSKEYUP, VK_MENU, "alt"}, {WM_SYSKEYDOWN, WM_SYSKEYUP, VK_F10, "f10"}};
    for (size_t i = 0; i < COUNT(all); i++)
        for (int k = 0; k < 4; k++) {
            DefWindowProcW(main_one, all[i].down, all[i].vk, i ? 1 : 0x20000001);
            if (k == 1) DefWindowProcW(main_one, WM_KEYDOWN, 'A', 1);
            if (k == 2) {
                HANDLE t = start(presses, main_one);
                WaitForSingleObject(t, 5000);
            }
            if (k == 3) DefWindowProcW(main_one, WM_SYSKEYDOWN, 'A', 0x20000001);
            DefWindowProcW(main_one, all[i].up, all[i].vk, 0xC0000001);
            pump(20);
            printf("%s, %s", all[i].name, k == 0 ? "alone" : k == 1 ? "another key" : k == 2 ? "another key of another thread" : "a key with it"), told("");
        }
}

// ------------------------------------------------------------ accelerators

static int accel_mode;
static int accel_act(HWND h, UINT m, WPARAM wp, LPARAM lp, LRESULT *r) {
    if (m != WM_INITMENU && m != WM_INITMENUPOPUP && m != WM_UNINITMENUPOPUP && m != WM_COMMAND && m != WM_SYSCOMMAND) return 0;
    note(" %x(%d,%d)", m, m == WM_COMMAND || m == WM_SYSCOMMAND ? (int)wp : 0, m == WM_INITMENUPOPUP || m == WM_SYSCOMMAND ? (int)lp : 0);
    if (m == WM_INITMENU && accel_mode == 1) DestroyWindow(h);
    if (m == WM_INITMENU && accel_mode == 2) EnableMenuItem(GetMenu(h), 7, MF_GRAYED);
    if (m == WM_INITMENU && accel_mode == 3) EnableWindow(h, FALSE);
    if (m == WM_INITMENU && accel_mode == 4) DestroyAcceleratorTable(table);
    if (m == WM_INITMENU && accel_mode == 5) SetCapture(h);
    return *r = 0, 1;
}
static void accelerators(void) {
    for (accel_mode = 0; accel_mode < 7; accel_mode++) {
        table = CreateAcceleratorTableW(&entry, 1);
        act = NULL, main_one = make(NULL, WS_OVERLAPPEDWINDOW);
        HMENU bar = CreateMenu(), popup = CreatePopupMenu();
        AppendMenuW(popup, MF_STRING, 7, L"item"), AppendMenuW(bar, MF_POPUP, (UINT_PTR)popup, L"popup");
        SetMenu(main_one, bar);
        act = accel_act;
        if (accel_mode == 6) EnableMenuItem(bar, 7, MF_GRAYED);
        MSG m = {.hwnd = main_one, .message = WM_KEYDOWN, .wParam = 'A'};
        SetLastError(5);
        const int r = TranslateAcceleratorW(main_one, table, &m);
        note(" -> %d/%lu", r, GetLastError()), printf("accelerator %d", accel_mode), told("");
        ReleaseCapture(), act = NULL, DestroyWindow(main_one), DestroyAcceleratorTable(table);
    }
    ACCEL a[2] = {{0, 0xE9, 1}, {0, 0x20AC, 2}}, got[2] = {{0}};
    table = CreateAcceleratorTableA(a, 2);
    CopyAcceleratorTableW(table, got, 2), say("A to W %x %x", got[0].key, got[1].key);
    table = CreateAcceleratorTableW(a, 2);
    CopyAcceleratorTableA(table, got, 2), say("W to A %x %x", got[0].key, got[1].key);
}

// ------------------------------------------------------------ texts of keys

static void key_names(void) {
    static const int sizes[] = {-1, 0, 1, 2, 3, 100, 0x7FFFFFFF};
    for (size_t i = 0; i < COUNT(sizes); i++) {
        char a[200] = "zzzz";
        WCHAR w[200] = L"zzzz";
        SetLastError(5);
        int r = GetKeyNameTextA(0x1D0000, a, sizes[i]);
        note(" A %d/%lu [%.5s]", r, GetLastError(), a), SetLastError(5);
        r = GetKeyNameTextW(0x1D0000, w, sizes[i]);
        note(" W %d/%lu [%.5ls]", r, GetLastError(), w), printf("size %d", sizes[i]), told("");
    }
}

// ------------------------------------------------------------ gestures

static void gestures(void) {
    one = make(NULL, WS_POPUP);
    GESTURECONFIG set[2] = {{GID_ZOOM, 0, GC_ZOOM}, {77, 1, 0}}, got = {GID_ZOOM, 0, 0};
    UINT n = 1;
    SetLastError(5);
    BOOL ok = SetGestureConfig(one, 0, 2, set, sizeof *set);
    note(" set %d/%lu", ok, GetLastError()), SetLastError(5);
    ok = GetGestureConfig(one, 0, 0, &n, &got, sizeof got);
    note(" get %d/%lu: %u, want %lx block %lx", ok, GetLastError(), n, got.dwWant, got.dwBlock), told("a bad second one");
    set[1].dwID = GID_PAN, set[1].dwWant = 0, set[1].dwBlock = GC_PAN, SetLastError(5);
    ok = SetGestureConfig(one, 0, 2, set, sizeof *set);
    note(" set %d/%lu", ok, GetLastError()), got.dwID = GID_ZOOM, n = 1, SetLastError(5);
    ok = GetGestureConfig(one, 0, 0, &n, &got, sizeof got);
    note(" get %d/%lu: %u, want %lx block %lx", ok, GetLastError(), n, got.dwWant, got.dwBlock), told("two");
}

// ------------------------------------------------------------ pressed buttons

static int buttons(HWND h UNUSED, UINT m, WPARAM wp, LPARAM lp UNUSED, LRESULT *r) {
    if (m < WM_LBUTTONDOWN || m > WM_RBUTTONDBLCLK) {
        if (m == WM_APP) return wp ? DestroyWindow(h) : ReleaseCapture(), note(" [taken away]"), *r = 0, 1;
        return 0;
    }
    note(" %x(%x, left %d right %d)", m, (unsigned)wp, GetKeyState(VK_LBUTTON) < 0, GetKeyState(VK_RBUTTON) < 0);
    return *r = 0, 1;
}
static void button(DWORD flags) {
    INPUT i = {.type = INPUT_MOUSE, .mi = {.dwFlags = flags}};
    SendInput(1, &i, sizeof i), pump(100);
}
static BOOL over(void) {
    main_one = CreateWindowExW(WS_EX_TOPMOST, L"probe", L"buttons", WS_POPUP | WS_VISIBLE, 100, 100, 480, 320, NULL, NULL, NULL, NULL);
    SetForegroundWindow(main_one);
    for (int i = 0; i < 30 && GetForegroundWindow() != main_one; i++) pump(100);
    pump(300);
    INPUT i = {.type = INPUT_MOUSE, .mi = {.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE}};
    i.mi.dx = MulDiv(300, 65536, GetSystemMetrics(SM_CXSCREEN)), i.mi.dy = MulDiv(250, 65536, GetSystemMetrics(SM_CYSCREEN));
    SendInput(1, &i, sizeof i), pump(200);
    POINT p;
    return GetCursorPos(&p) && WindowFromPoint(p) == main_one;
}
#define ASYNC() note(" async left %d right %d", GetAsyncKeyState(VK_LBUTTON) < 0, GetAsyncKeyState(VK_RBUTTON) < 0)
static void swapped(void) {
    act = buttons, say("over the window: %d", over());
    for (int s = 0; s < 2; s++) {
        SwapMouseButton(s);
        button(MOUSEEVENTF_LEFTDOWN), ASYNC(), button(MOUSEEVENTF_LEFTUP), told(s ? "left, swapped" : "left");
        button(MOUSEEVENTF_RIGHTDOWN), ASYNC(), button(MOUSEEVENTF_RIGHTUP), told(s ? "right, swapped" : "right");
    }
    SwapMouseButton(FALSE);
}
static volatile LONG drag_over;
static int drag_mode;
static DWORD WINAPI ends_drag(void *unused UNUSED) {
    Sleep(500);
    if (drag_mode < 2) SendMessageW(main_one, WM_APP, drag_mode, 0);
    if (drag_mode == 2) PostMessageW(main_one, WM_KEYDOWN, VK_ESCAPE, 0);
    if (drag_mode == 3) PostMessageW(main_one, WM_CANCELMODE, 0, 0);
    if (drag_mode == 4) SendMessageW(main_one, WM_CANCELMODE, 0, 0);
    if (drag_mode == 5) PostMessageW(main_one, WM_KEYDOWN, 'A', 0);
    for (int i = 0; i < 20 && !drag_over; i++) Sleep(100);
    if (drag_over) return 0;
    INPUT i = {.type = INPUT_MOUSE, .mi = {.dwFlags = MOUSEEVENTF_LEFTUP}};
    SendInput(1, &i, sizeof i), Sleep(1000);
    if (!drag_over) PostThreadMessageW(GetWindowThreadProcessId(main_one, NULL), WM_LBUTTONUP, 0, 0);
    return 1;
}
static void drag(int from_mode, int to_mode) {
    static const char *const names[] = {"the capture is released", "the window goes", "escape", "a posted cancel", "a sent cancel", "another key"};
    act = buttons;
    for (drag_mode = from_mode; drag_mode < to_mode; drag_mode++) {
        const BOOL is_over = over();
        INPUT i = {.type = INPUT_MOUSE, .mi = {.dwFlags = MOUSEEVENTF_LEFTDOWN}};
        SendInput(1, &i, sizeof i), pump(100), *trace = 0, drag_over = 0;
        POINT p;
        GetCursorPos(&p);
        HANDLE t = start(ends_drag, NULL);
        SetLastError(5);
        const DWORD from = GetTickCount();
        const BOOL r = DragDetect(main_one, p);
        const DWORD e = GetLastError(), ms = GetTickCount() - from;
        drag_over = 1, WaitForSingleObject(t, 6000);
        note(" over %d -> %d/%lu %s, capture %d", is_over, r, e, ms < 300 ? "at once" : ms < 2500 ? "then" : "only when the button was up", GetCapture() != NULL);
        told(names[drag_mode]);
        i.mi.dwFlags = MOUSEEVENTF_LEFTUP, SendInput(1, &i, sizeof i), pump(100), *trace = 0;
        DestroyWindow(main_one);
    }
}

static void drags(void) { drag(0, 3); }
static void drags_more(void) { drag(3, 6); }

// ------------------------------------------------------------ a process that waits for input

static void idle(void) {
#define IDLE(what, h) (SetLastError(5), r = WaitForInputIdle(h, 200), say(what ": %lx/%lu", r, GetLastError()))
    DWORD r;
    IDLE("no handle", NULL), IDLE("itself", GetCurrentProcess()), IDLE("a thread", GetCurrentThread()), IDLE("an event", event());
}

EXCEPTION(raise_windows, t_windows, 0)
EXCEPTION(raise_children, t_children, 0)
EXCEPTION(raise_thread, t_thread, 0)

static const Part parts_of_input[] = {
    {"bad-places", bad_places, 0}, {"enumerations", enumerations, 0}, {"no-callback", no_callback, 0},
    {"raise-windows", raise_windows, 0}, {"raise-children", raise_children, 0}, {"raise-thread", raise_thread, 0},
    {"focus-goes", focus_goes, 0}, {"focus-leaves", focus_leaves, 0}, {"menu-key", menu_key, 0}, {"accelerators", accelerators, 0},
    {"key-names", key_names, 0}, {"gestures", gestures, 0}, {"swapped", swapped, 0}, {"drags", drags, 0}, {"drags-more", drags_more, 0}, {"idle", idle, 0},
};
#ifndef INPUT_PROBE_ONLY
int main(int argc, char **argv) {
    classes();
    (void)first_main;
    return run_parts(parts_of_input, COUNT(parts_of_input), argc, argv);
}
#endif
