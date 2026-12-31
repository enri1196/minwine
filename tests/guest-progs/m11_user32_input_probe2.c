// level: crt
// link: user32 gdi32 ole32
// cflags: -fms-extensions
//
// M11, D1500 (observation only): what run D48 of m11_user32_input_probe left open: how long
// DragDetect waits and what ends it before, when TranslateAccelerator looks at the menu and
// the window, how a key of an accelerator goes between ANSI and UTF-16, and whose the state of
// the menu key is. Each part runs in a process of its own. Prints no address, handle or id.
#define INPUT_PROBE_ONLY
#include "m11_user32_input_probe.c"

// ------------------------------------------------------------ how long a drag is looked for

static UINT click_time;
static int end_at;
static const char *length_of(DWORD ms) {
    static char text[40];
    snprintf(text, sizeof text, "%lu to %lu ms", ms / 250 * 250, ms / 250 * 250 + 250);
    return text;
}
static DWORD WINAPI ends_early(void *unused UNUSED) {
    Sleep(end_at);
    INPUT i = {.type = INPUT_MOUSE, .mi = {.dwFlags = MOUSEEVENTF_LEFTUP}};
    INPUT key = {.type = INPUT_KEYBOARD, .ki = {.wVk = VK_ESCAPE}};
    switch (drag_mode) {
    case 1: SendMessageW(main_one, WM_APP, 0, 0); break;
    case 2: SendMessageW(main_one, WM_APP, 1, 0); break;
    case 3: PostMessageW(main_one, WM_KEYDOWN, VK_ESCAPE, 0); break;
    case 4: SendInput(1, &key, sizeof key), key.ki.dwFlags = KEYEVENTF_KEYUP, SendInput(1, &key, sizeof key); break;
    case 5: PostMessageW(main_one, WM_CANCELMODE, 0, 0); break;
    case 6: PostMessageW(main_one, WM_KEYDOWN, 'A', 0); break;
    case 7: SendInput(1, &i, sizeof i); break;
    case 8: PostMessageW(main_one, WM_LBUTTONUP, 0, 0); break;
    case 9: i.mi.dwFlags = MOUSEEVENTF_MOVE, i.mi.dx = 60, SendInput(1, &i, sizeof i); break;
    case 10: PostThreadMessageW(GetWindowThreadProcessId(main_one, NULL), WM_QUIT, 3, 0); break;
    case 11: PostMessageW(main_one, WM_APP + 1, 0, 0); break;
    }
    return 0;
}
static int drag_sees(HWND h, UINT m, WPARAM wp, LPARAM lp, LRESULT *r) {
    if (m == WM_APP + 1 || m == WM_CANCELMODE || m == WM_KEYDOWN || m == WM_CAPTURECHANGED) note(" %x", m);
    return m == WM_APP + 1 ? *r = 0, 1 : buttons(h, m, wp, lp, r);
}
static void timed(int from_mode, int to_mode) {
    act = drag_sees;
    for (drag_mode = from_mode; drag_mode < to_mode; drag_mode++) {
        const BOOL is_over = over();
        SetDoubleClickTime(click_time);
        INPUT i = {.type = INPUT_MOUSE, .mi = {.dwFlags = MOUSEEVENTF_LEFTDOWN}};
        SendInput(1, &i, sizeof i), pump(100), *trace = 0;
        POINT p;
        GetCursorPos(&p);
        HANDLE t = start(ends_early, NULL);
        SetLastError(5);
        const DWORD from = GetTickCount();
        const BOOL r = DragDetect(main_one, p);
        const DWORD e = GetLastError(), ms = GetTickCount() - from;
        WaitForSingleObject(t, 3000);
        MSG m;
        note(" over %d -> %d/%lu, %s, capture %d;", is_over, r, e, length_of(ms), GetCapture() != NULL);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) if (m.message != WM_MOUSEMOVE && m.message != WM_PAINT && m.message < 0xC000) note(" left %x", m.message);
        printf("%d, click time %u, after %d", drag_mode, click_time, end_at), told("");
        i.mi.dwFlags = MOUSEEVENTF_LEFTUP, SendInput(1, &i, sizeof i), pump(100), *trace = 0;
        DestroyWindow(main_one);
    }
}
static void drag_500(void) { click_time = 500, end_at = 100, timed(0, 1); }
static void drag_1500(void) { click_time = 1500, end_at = 300, timed(0, 4); }
static void drag_more(void) { click_time = 1500, end_at = 300, timed(4, 8); }
static void drag_last(void) { click_time = 1500, end_at = 300, timed(8, 12); }

// ------------------------------------------------------------ accelerators

static UINT at_message;
static int menu_act(HWND h, UINT m, WPARAM wp, LPARAM lp, LRESULT *r) {
    if (m != WM_INITMENU && m != WM_INITMENUPOPUP && m != WM_UNINITMENUPOPUP && m != WM_COMMAND && m != WM_SYSCOMMAND) return 0;
    note(" %x(%d,%d)", m, m == WM_COMMAND || m == WM_SYSCOMMAND ? (int)wp : 0, m == WM_INITMENUPOPUP || m == WM_SYSCOMMAND ? (int)lp : 0);
    *r = 0;
    if (m != at_message) return 1;
    HMENU bar = GetMenu(h);
    switch (accel_mode) {
    case 0: EnableMenuItem(bar, 7, MF_GRAYED); break;
    case 1: EnableMenuItem(bar, 7, MF_ENABLED); break;
    case 2: EnableWindow(h, FALSE); break;
    case 3: DestroyWindow(h); break;
    case 4: SetMenu(h, NULL); break;
    case 5: SetCapture(h); break;
    case 6: DeleteMenu(bar, 7, MF_BYCOMMAND); break;
    }
    return 1;
}
static void menu_looks(void) {
    static const UINT all[] = {WM_INITMENU, WM_INITMENUPOPUP};
    for (int k = 0; k < 2; k++)
        for (accel_mode = 0; accel_mode < 7; accel_mode++) {
            at_message = all[k];
            table = CreateAcceleratorTableW(&entry, 1);
            act = NULL, main_one = make(NULL, WS_OVERLAPPEDWINDOW);
            HMENU bar = CreateMenu(), popup = CreatePopupMenu();
            AppendMenuW(popup, accel_mode == 1 ? MF_GRAYED : MF_STRING, 7, L"item"), AppendMenuW(bar, MF_POPUP, (UINT_PTR)popup, L"popup");
            SetMenu(main_one, bar);
            act = menu_act;
            MSG m = {.hwnd = main_one, .message = WM_KEYDOWN, .wParam = 'A'};
            SetLastError(5);
            const int r = TranslateAcceleratorW(main_one, table, &m);
            note(" -> %d/%lu", r, GetLastError()), printf("at %x, %d", all[k], accel_mode), told("");
            ReleaseCapture(), act = NULL, DestroyWindow(main_one), DestroyAcceleratorTable(table);
        }
    // The system menu, and states of the window that are there from the start.
    for (int k = 0; k < 6; k++) {
        ACCEL close = {FVIRTKEY, 'A', (WORD)(k < 4 ? SC_CLOSE : 7)};
        table = CreateAcceleratorTableW(&close, 1);
        act = NULL, main_one = make(NULL, WS_OVERLAPPEDWINDOW | (k == 5 ? WS_VISIBLE : 0));
        if (k == 1) EnableMenuItem(GetSystemMenu(main_one, FALSE), SC_CLOSE, MF_GRAYED);
        if (k == 2 || k == 4) EnableWindow(main_one, FALSE);
        if (k == 3) SetCapture(main_one);
        if (k == 5) ShowWindow(main_one, SW_MINIMIZE);
        act = menu_act, at_message = 0;
        MSG m = {.hwnd = main_one, .message = WM_KEYDOWN, .wParam = 'A'};
        SetLastError(5);
        const int r = TranslateAcceleratorW(main_one, table, &m);
        note(" -> %d/%lu", r, GetLastError()), printf("window %d", k), told("");
        ReleaseCapture(), act = NULL, DestroyWindow(main_one), DestroyAcceleratorTable(table);
    }
}
static void accel_texts(void) {
    static const WORD all[] = {0x80, 0x9C, 0xE9, 0x100, 0x152, 0x20AC, 0x3042};
    for (size_t i = 0; i < COUNT(all); i++) {
        ACCEL a[2] = {{0, all[i], 1}, {FVIRTKEY, all[i], 2}}, got[2] = {{0}};
        table = CreateAcceleratorTableA(a, 2), CopyAcceleratorTableW(table, got, 2), note(" A->W %x %x", got[0].key, got[1].key);
        CopyAcceleratorTableA(table, got, 2), note(" A->A %x %x", got[0].key, got[1].key);
        table = CreateAcceleratorTableW(a, 2), CopyAcceleratorTableA(table, got, 2), note(" W->A %x %x", got[0].key, got[1].key);
        printf("%x", all[i]), told("");
    }
    main_one = make(NULL, WS_POPUP);
    act = menu_act;
    static const struct {
        WORD key, sent;
    } chars[] = {{0x80, 0x80}, {0x20AC, 0x20AC}, {0x80, 0x20AC}, {0x20AC, 0x80}, {0xAC, 0x20AC}};
    for (size_t i = 0; i < COUNT(chars); i++)
        for (int k = 0; k < 4; k++) {
            ACCEL a = {0, chars[i].key, 1};
            table = k & 1 ? CreateAcceleratorTableA(&a, 1) : CreateAcceleratorTableW(&a, 1);
            MSG m = {.hwnd = main_one, .message = WM_CHAR, .wParam = chars[i].sent};
            const int r = k & 2 ? TranslateAcceleratorA(main_one, table, &m) : TranslateAcceleratorW(main_one, table, &m);
            printf("%s table, %s: key %x, WM_CHAR %x: %d\n", k & 1 ? "A" : "W", k & 2 ? "TranslateAcceleratorA" : "TranslateAcceleratorW", chars[i].key, chars[i].sent, r), *trace = 0;
        }
}

// ------------------------------------------------------------ the menu key

static HWND of_other;
static DWORD WINAPI presses_menu(void *own) {
    HWND h = own ? make(NULL, WS_OVERLAPPEDWINDOW) : main_one;
    DefWindowProcW(h, WM_SYSKEYDOWN, 'A', 0x20000001);
    return 0;
}
static DWORD WINAPI releases(void *h) {
    DefWindowProcW(h, WM_SYSKEYUP, VK_F10, 0xC0000001);
    return 0;
}
static void menu_key_of(void) {
    act = sees_menu, main_one = make(NULL, WS_OVERLAPPEDWINDOW), of_other = make(NULL, WS_OVERLAPPEDWINDOW);
    static const char *const names[] = {"WM_SYSKEYDOWN of another thread to its window", "to this window", "released in another window",
                                        "released in another thread", "pressed twice", "alt, a click", "alt released as a key", "released twice"};
    for (int k = 0; k < 8; k++) {
        const WPARAM vk = k == 5 || k == 6 ? VK_MENU : VK_F10;
        DefWindowProcW(main_one, WM_SYSKEYDOWN, vk, k == 5 || k == 6 ? 0x20000001 : 1);
        if (k < 2) WaitForSingleObject(start(presses_menu, k ? NULL : main_one), 5000);
        if (k == 4) DefWindowProcW(main_one, WM_SYSKEYDOWN, vk, 0x40000001);
        if (k == 5) DefWindowProcW(main_one, WM_LBUTTONDOWN, 1, 0), DefWindowProcW(main_one, WM_LBUTTONUP, 0, 0);
        if (k == 3) {
            HANDLE t = start(releases, main_one);
            for (int i = 0; i < 50 && WaitForSingleObject(t, 20); i++) pump(5);
        } else
            DefWindowProcW(k == 2 ? of_other : main_one, k == 6 ? WM_KEYUP : WM_SYSKEYUP, vk, 0xC0000001);
        if (k == 7) DefWindowProcW(main_one, WM_SYSKEYUP, vk, 0xC0000001);
        pump(20), told(names[k]);
        DefWindowProcW(main_one, WM_SYSKEYDOWN, 'A', 0x20000001), DefWindowProcW(main_one, WM_SYSKEYUP, 'A', 0xE0000001), *trace = 0;
    }
}

// ------------------------------------------------------------ single questions

static void errors_left(void) {
    ACCEL b;
    one = make(NULL, WS_POPUP), table = CreateAcceleratorTableW(&entry, 1);
#define LEAVES(call) (SetLastError(123), v = (long long)(call), say(#call ": %lld/%lu", v, GetLastError()))
    long long v;
    LEAVES(CreateAcceleratorTableW(closed(), 1) != 0), LEAVES(ChangeWindowMessageFilterEx(one, WM_APP, MSGFLT_ALLOW, closed()));
    LEAVES(LoadAcceleratorsW(GetModuleHandleW(NULL), closed()) != 0), LEAVES(LoadAcceleratorsW(GetModuleHandleW(NULL), L"none") != 0);
    LEAVES(FlashWindow(NULL, TRUE)), LEAVES(FlashWindow((HWND)(LONG_PTR)0x77777, FALSE));
    LEAVES(CopyAcceleratorTableW(NULL, &b, 1)), LEAVES(CopyAcceleratorTableA((HACCEL)(LONG_PTR)0x77777, &b, 1));
    LEAVES(GetKeyNameTextW(0, (WCHAR[5]){0}, 5)), LEAVES(GetKeyNameTextA(0, (char[5]){0}, 5));
    LEAVES(EnumThreadWindows(0, takes, 0)), LEAVES(EnumThreadWindows(0x7FFFFFFC, takes, 0));
    POINTER_INPUT_TYPE type;
    LEAVES(GetPointerType(1, &type)), LEAVES(GetPointerType(0, &type)), LEAVES(GetPointerType(1, NULL));
    LEAVES(GetPointerDevices(NULL, NULL));
    LEAVES(TrackMouseEvent(NULL)), LEAVES(FlashWindowEx(NULL)), LEAVES(SetGestureConfig(one, 0, 1, NULL, sizeof(GESTURECONFIG)));
    LEAVES(GetMouseMovePointsEx(sizeof(MOUSEMOVEPOINT), NULL, (MOUSEMOVEPOINT[5]){{0}}, 5, GMMP_USE_DISPLAY_POINTS));
    LEAVES(GetMouseMovePointsEx(sizeof(MOUSEMOVEPOINT), &here, NULL, 5, GMMP_USE_DISPLAY_POINTS));
}
/// Two events, of which the second is on a page that nobody may read.
static void half_sent(void) {
    char *p = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(p, 4096, MEM_COMMIT, PAGE_READWRITE);
    INPUT *i = (INPUT *)(p + 4096) - 1;
    act = buttons, say("over the window: %d", over());
    i->type = INPUT_MOUSE, i->mi.dwFlags = MOUSEEVENTF_RIGHTDOWN;
    SetLastError(5);
    const UINT n = SendInput(2, i, sizeof *i);
    note(" %u/%lu", n, GetLastError()), pump(100), told("half");
    i->mi.dwFlags = MOUSEEVENTF_RIGHTUP, SendInput(1, i, sizeof *i), pump(50), *trace = 0;
}
static int active_act(HWND h, UINT m, WPARAM wp, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (m == WM_ACTIVATE) note(" %s:%d", who(h), LOWORD(wp));
    if (m == WM_ACTIVATE && !LOWORD(wp) && !depth++) DestroyWindow(focus_mode ? second : first);
    return 0;
}
static void active_goes(void) {
    for (focus_mode = 0; focus_mode < 2; focus_mode++) {
        act = NULL, main_one = NULL, first = make(NULL, WS_POPUP | WS_VISIBLE), second = make(NULL, WS_POPUP | WS_VISIBLE);
        SetActiveWindow(first), pump(50), act = active_act, depth = 0, *trace = 0, SetLastError(5);
        HWND was = SetActiveWindow(second);
        note(" -> was %s/%lu, now %s", who(was), GetLastError(), who(GetActiveWindow())), printf("active %d", focus_mode), told("");
        act = NULL, DestroyWindow(first), DestroyWindow(second);
    }
}

static const Part more_parts[] = {
    {"drag-500", drag_500, 0}, {"drag-1500", drag_1500, 0}, {"drag-more", drag_more, 0}, {"drag-last", drag_last, 0},
    {"menu-looks", menu_looks, 0}, {"accel-texts", accel_texts, 0}, {"menu-key-of", menu_key_of, 0}, {"errors-left", errors_left, 0},
    {"half-sent", half_sent, 0}, {"active-goes", active_goes, 0},
};
#ifndef INPUT_PROBES_ONLY
int main(int argc, char **argv) {
    classes();
    (void)parts_of_input, (void)first_main;
    return run_parts(more_parts, COUNT(more_parts), argc, argv);
}
#endif
