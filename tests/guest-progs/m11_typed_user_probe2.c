// level: crt
// link: user32 gdi32 ole32
// cflags: -fms-extensions
//
// M11, D1499 (observation only): what run D35 of m11_typed_user_probe left open. Each
// exception in a process of its own, the sizes from which WM_GETTEXT is refused, windows
// that are destroyed again and again, low-level hooks that take too long, what the last
// error is after a call that worked, and what the functions say about a handle that is no
// window. Prints no address, handle or id.
#define main first_main
#include "m11_typed_user_probe.c"
#undef main

// ------------------------------------------------------------ one exception in one process

static void one_exception(void (*f)(void), UINT m) {
    act = throws, when = m;
    main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD);
    SetPropW(main_one, L"one", (HANDLE)1);
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    thrower = make(NULL, WS_POPUP), thrower_a = make_a(NULL, WS_POPUP);
    ShutdownBlockReasonCreate(thrower, L"reason");
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    const DPI_AWARENESS_CONTEXT mine = GetThreadDpiAwarenessContext();
    DWORD code = 0;
    for (int k = 0; k < 10; k++) code = raised(f);
    const int same = AreDpiAwarenessContextsEqual(mine, GetThreadDpiAwarenessContext());
    const int before = blocks();
    for (int k = 0; k < 100; k++) raised(f);
    say("%08lx, the DPI context stays: %d, blocks lost: %s", (unsigned long)code, same, blocks() - before > 50 ? "yes" : "no");
}
#define EXCEPTION(name, f, m) \
    static void name(void) { one_exception(f, m); }
static void t_settext_w(void) { SetWindowTextW(thrower, L"a text"); }
static void t_settext_a(void) { SetWindowTextA(thrower_a, "a text"); }
static void t_gettext_w(void) {
    WCHAR b[50];
    GetWindowTextW(thrower, b, 50);
}
static void t_destroy(void) { DestroyWindow(make(NULL, WS_POPUP)); }
static void t_create(void) { make(NULL, WS_POPUP); }
static LRESULT CALLBACK hook_throws(int code UNUSED, WPARAM wp UNUSED, LPARAM lp UNUSED) { return crash(), 0; }
static void t_hook(void) {
    HHOOK k = SetWindowsHookExW(WH_CALLWNDPROC, hook_throws, NULL, GetCurrentThreadId());
    SendMessageW(main_one, WM_USER, 0, 0);
    UnhookWindowsHookEx(k);
}
static LRESULT CALLBACK box_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) { return m == LB_ADDSTRING || m == LB_GETTEXTLEN ? crash(), 0 : DefWindowProcW(h, m, wp, lp); }
static HWND box(void) {
    static HWND h;
    if (h) return h;
    h = CreateWindowExW(0, L"LISTBOX", L"", LBS_HASSTRINGS, 0, 0, 10, 10, HWND_MESSAGE, NULL, NULL, NULL);
    SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)box_proc);
    return h;
}
static void t_box_add(void) { SendMessageA(box(), LB_ADDSTRING, 0, (LPARAM) "text"); }
static void b_box_add(void) { SendMessageA(box(), LB_ADDSTRING, 0, (LPARAM)closed()); }
static void b_create_struct(void) { SendMessageA(thrower, WM_NCCREATE, 0, (LPARAM)closed()); }
static void b_settext_w(void) { SetWindowTextW(thrower, closed()); }
static void b_settext_a(void) { SetWindowTextA(thrower, closed()); }
static void b_gettext_w(void) { GetWindowTextW(thrower, closed(), 50); }
static void b_message(void) { GetMessageW(closed(), NULL, 0, 0); }
static void b_dispatch(void) { DispatchMessageW(closed()); }
static void b_class_info(void) { GetClassInfoExA(NULL, "BUTTON", closed()); }
static void b_result(void) { SendMessageTimeoutW(thrower, WM_APP, 0, 0, 0, 100, closed()); }
EXCEPTION(x_settext, t_settext, WM_SETTEXT)
EXCEPTION(x_settext_w, t_settext_w, WM_SETTEXT)
EXCEPTION(x_settext_a, t_settext_a, WM_SETTEXT)
EXCEPTION(x_gettext, t_gettext, WM_GETTEXT)
EXCEPTION(x_gettext_w, t_gettext_w, WM_GETTEXT)
EXCEPTION(x_destroy, t_destroy, WM_DESTROY)
EXCEPTION(x_create, t_create, WM_SIZE)
EXCEPTION(x_hook, t_hook, 0)
EXCEPTION(x_box, t_box_add, 0)
EXCEPTION(x_windows, t_windows, 0)
EXCEPTION(x_children, t_children, 0)
EXCEPTION(x_thread, t_thread, 0)
EXCEPTION(x_props, t_props, 0)
EXCEPTION(x_props_a, t_props_a, 0)
EXCEPTION(y_settext, b_settext, 0)
EXCEPTION(y_settext_w, b_settext_w, 0)
EXCEPTION(y_settext_a, b_settext_a, 0)
EXCEPTION(y_title, b_title, 0)
EXCEPTION(y_gettext, b_gettext, 0)
EXCEPTION(y_gettext_w, b_gettext_w, 0)
EXCEPTION(y_class, b_class, 0)
EXCEPTION(y_find, b_find, 0)
EXCEPTION(y_register, b_register, 0)
EXCEPTION(y_reason, b_reason, 0)
EXCEPTION(y_prop, b_prop, 0)
EXCEPTION(y_pid, b_pid, 0)
EXCEPTION(y_box, b_box_add, 0)
EXCEPTION(y_struct, b_create_struct, 0)
EXCEPTION(y_message, b_message, 0)
EXCEPTION(y_dispatch, b_dispatch, 0)
EXCEPTION(y_class_info, b_class_info, 0)
EXCEPTION(y_result, b_result, 0)

// ------------------------------------------------------------ sizes and lengths

static void sizes(void) {
    static union {
        char a[140000];
        WCHAR w[70000];
    } b;
    static const WPARAM all[] = {32767, 32768, 65532, 65533, 65534, 65535, 65536};
    act = text_lies;
    HWND w = make(NULL, WS_POPUP), a = make_a(NULL, WS_POPUP);
    WNDPROC pw = (WNDPROC)GetWindowLongPtrA(w, GWLP_WNDPROC);
    for (size_t i = 0; i < COUNT(all); i++) {
        LRESULT r = SendMessageA(w, WM_GETTEXT, all[i], (LPARAM)b.a);
        note(" -> %d", (int)r), printf("a-of-w %d", (int)all[i]), told("");
        r = SendMessageW(a, WM_GETTEXT, all[i], (LPARAM)b.w);
        note(" -> %d", (int)r), printf("w-of-a %d", (int)all[i]), told("");
        r = CallWindowProcA(pw, w, WM_GETTEXT, all[i], (LPARAM)b.a);
        note(" -> %d", (int)r), printf("CallWindowProcA %d", (int)all[i]), told("");
        r = SendMessageA(w, WM_GETTEXT, all[i], 0);
        note(" -> %d", (int)r), printf("nowhere %d", (int)all[i]), told("");
    }
}
static int tells_text(HWND h UNUSED, UINT m, WPARAM wp, LPARAM lp UNUSED, LRESULT *r) {
    if (m == WM_GETTEXTLENGTH) return note(" length"), *r = text_answer, 1;
    if (m == WM_GETTEXT) note(" text %d", (int)wp);
    return 0;
}
/// Who asks for the text to know its length, and with what size.
static void lengths(void) {
    static const int all[] = {4, 0, 1, 100, 70000, -1};
    act = tells_text;
    HWND w = make(NULL, WS_POPUP), a = make_a(NULL, WS_POPUP);
    WNDPROC pw = (WNDPROC)GetWindowLongPtrA(w, GWLP_WNDPROC), pa = (WNDPROC)GetWindowLongPtrW(a, GWLP_WNDPROC);
    for (size_t i = 0; i < COUNT(all); i++) {
        text_answer = all[i];
        note(" = %d", (int)SendMessageA(w, WM_GETTEXTLENGTH, 0, 0)), printf("%d: A of W", all[i]), told("");
        note(" = %d", (int)SendMessageW(a, WM_GETTEXTLENGTH, 0, 0)), printf("%d: W of A", all[i]), told("");
        note(" = %d", (int)SendMessageW(w, WM_GETTEXTLENGTH, 0, 0)), printf("%d: W of W", all[i]), told("");
        note(" = %d", (int)CallWindowProcA(pw, w, WM_GETTEXTLENGTH, 0, 0)), printf("%d: CallWindowProcA of W", all[i]), told("");
        note(" = %d", (int)CallWindowProcW(pa, a, WM_GETTEXTLENGTH, 0, 0)), printf("%d: CallWindowProcW of A", all[i]), told("");
        note(" = %d", GetWindowTextLengthA(w)), printf("%d: GetWindowTextLengthA of W", all[i]), told("");
        note(" = %d", GetWindowTextLengthW(a)), printf("%d: GetWindowTextLengthW of A", all[i]), told("");
        note(" = %d", GetWindowTextLengthA(a)), printf("%d: GetWindowTextLengthA of A", all[i]), told("");
    }
}

// ------------------------------------------------------------ destroyed again and again

static int most, deepest;
static int never_enough(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (h != main_one || m != when) return 0;
    if (++depth > deepest) deepest = depth;
    if (depth < most) DestroyWindow(h);
    depth--;
    return 0;
}
static void destroyed_always(void) {
    static const UINT all[] = {WM_DESTROY, WM_NCDESTROY, WM_CLOSE};
    act = never_enough;
    for (size_t i = 0; i < COUNT(all); i++)
        for (most = 5; most <= 45; most += 20) {
            main_one = make(NULL, WS_POPUP), when = all[i], deepest = depth = 0, SetLastError(5);
            BOOL ok = DestroyWindow(main_one);
            const DWORD e = GetLastError();
            say("%x: %d levels at most %d: %d/%lu, there %d", all[i], deepest, most, ok, e, IsWindow(main_one));
        }
}
static int shows_late(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (h != main_one || m != when) return 0;
    SetLastError(5);
    const BOOL a = SetWindowPos(h, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    note(" pos %d/%lu visible %d", a, GetLastError(), IsWindowVisible(h)), SetLastError(5);
    const BOOL b = ShowWindow(h, SW_SHOWNA);
    note(" show %d/%lu visible %d", b, GetLastError(), IsWindowVisible(h)), SetLastError(5);
    const BOOL c = PostMessageW(h, WM_APP, 0, 0);
    note(" post %d/%lu", c, GetLastError()), SetLastError(5);
    const BOOL d = SetPropW(h, L"p", (HANDLE)5);
    note(" prop %d/%lu", d, GetLastError()), SetLastError(5);
    const BOOL e = EnableWindow(h, FALSE);
    note(" enable %d/%lu", e, GetLastError()), SetLastError(5);
    const LONG f = SetWindowLongW(h, GWL_STYLE, WS_POPUP | WS_VISIBLE);
    note(" style %d/%lu", f != 0, GetLastError()), SetLastError(5);
    const HWND g = SetParent(h, other_one);
    note(" parent %d/%lu", g != 0, GetLastError());
    return 0;
}
static void shown_late(void) {
    static const UINT all[] = {WM_DESTROY, WM_NCDESTROY};
    other_one = make(NULL, WS_POPUP), act = shows_late;
    for (int child = 0; child < 2; child++)
        for (size_t i = 0; i < COUNT(all); i++) {
            when = 0, main_one = make(child ? other_one : NULL, child ? WS_CHILD : WS_POPUP), when = all[i];
            BOOL ok = DestroyWindow(main_one);
            note(" -> %d there %d", ok, IsWindow(main_one)), printf("%s %x", child ? "child" : "top", all[i]), told("");
        }
}

// ------------------------------------------------------------ the last error of what worked

static int sets_error(HWND h UNUSED, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (m == when) SetLastError(77);
    return 0;
}
static void last_errors(void) {
    static const UINT all[] = {0, WM_NCCREATE, WM_NCCALCSIZE, WM_CREATE, WM_SIZE, WM_MOVE, WM_SHOWWINDOW, WM_WINDOWPOSCHANGED, WM_DESTROY, WM_NCDESTROY};
    act = sets_error;
    for (int kind = 0; kind < 3; kind++)
        for (size_t i = 0; i < COUNT(all); i++) {
            when = 0, main_one = make(NULL, WS_POPUP), when = all[i], SetLastError(5);
            HWND h = kind == 2 ? make(main_one, WS_CHILD | WS_VISIBLE) : make(NULL, kind ? WS_OVERLAPPEDWINDOW | WS_VISIBLE : WS_POPUP);
            const DWORD made_with = GetLastError();
            SetLastError(5);
            BOOL ok = DestroyWindow(h);
            say("kind %d, %x: made %d/%lu destroyed %d/%lu", kind, all[i], h != 0, made_with, ok, GetLastError());
            when = 0, DestroyWindow(main_one);
        }
    when = 0, main_one = make(NULL, WS_POPUP), when = WM_SETTEXT;
#define WORKED(call) (SetLastError(5), (void)(call), printf(#call ": %lu\n", GetLastError()))
    WORKED(SetWindowTextW(main_one, L"x"));
    WORKED(SetWindowTextA(main_one, "x"));
    when = WM_APP;
    WORKED(SendMessageW(main_one, WM_APP, 0, 0));
    WORKED(SendMessageW(main_one, WM_USER, 0, 0));
    WORKED(ShowWindow(main_one, SW_SHOWNA));
    WORKED(EnableWindow(main_one, FALSE));
    WORKED(SetWindowLongW(main_one, GWL_STYLE, WS_POPUP));
    WORKED(SetWindowLongW(main_one, GWLP_USERDATA, 7));
    WORKED(GetWindowLongW(main_one, GWLP_USERDATA));
    WORKED(FindWindowW(L"no such class", NULL));
    WORKED(FindWindowW(L"probe", NULL));
    WORKED(GetPropW(main_one, L"no such"));
    WORKED(SetPropW(main_one, L"such", (HANDLE)1));
    WORKED(RemovePropW(main_one, L"such"));
    WORKED(RemovePropW(main_one, L"such"));
    WORKED(IsWindow(NULL));
    WORKED(UpdateWindow(main_one));
}

// ------------------------------------------------------------ message numbers, elsewhere

static LRESULT called_back;
static void CALLBACK sent_back(HWND h UNUSED, UINT m UNUSED, ULONG_PTR d UNUSED, LRESULT r) { called_back = r + 1; }
static void more_numbers(void) {
    static const UINT all[] = {0x1FFFF, 0x20000};
    act = tells;
    main_one = make(NULL, WS_POPUP), with_thread(WS_POPUP);
    for (size_t i = 0; i < COUNT(all); i++)
        for (int far_away = 0; far_away < 2; far_away++) {
            HWND h = far_away ? of_thread : main_one;
            const UINT m = all[i];
            printf("%x %s", m, far_away ? "thread" : "own");
            called_back = 0, SetLastError(5);
            BOOL ok = SendMessageCallbackW(h, m, 1234, 0, sent_back, 0);
            note(" callback %d/%lu", ok, GetLastError()), Sleep(50), pump(50), note(" answer %d", (int)called_back), SetLastError(5);
            ok = PostMessageA(h, m, 1234, 0), note(" post-a %d/%lu", ok, GetLastError()), SetLastError(5);
            LRESULT r = SendMessageA(h, m, 1234, 0);
            note(" send-a %d/%lu", (int)r, GetLastError()), SetLastError(5);
            r = CallWindowProcW(proc_w, h, m, 1234, 0), note(" call %d/%lu", (int)r, GetLastError()), SetLastError(5);
            MSG q = {.hwnd = h, .message = m, .wParam = 1234};
            r = DispatchMessageW(&q), note(" dispatch %d/%lu", (int)r, GetLastError()), SetLastError(5);
            r = DefWindowProcW(h, m, 0, 0), note(" default %d/%lu", (int)r, GetLastError());
            pump(50), told("");
        }
}

// ------------------------------------------------------------ low-level hooks

static int ll_mode, ll_n;
static LRESULT CALLBACK ll_second(int code, WPARAM wp, LPARAM lp) {
    const MSLLHOOKSTRUCT *s = (void *)lp;
    if (code == HC_ACTION) note(" second(%x extra %d, own copy %d)", (unsigned)wp, (int)s->dwExtraInfo, s == (void *)&mouse_first), slow_calls++;
    return ll_mode == 2 ? 5 : CallNextHookEx(NULL, code, wp, lp);
}
static LRESULT CALLBACK ll_first(int code, WPARAM wp, LPARAM lp) {
    if (code != HC_ACTION) return CallNextHookEx(NULL, code, wp, lp);
    mouse_first = *(MSLLHOOKSTRUCT *)lp, mouse_first.dwExtraInfo = 4711;
    quick_calls++;
    LRESULT r = CallNextHookEx(NULL, code, ll_mode == 1 ? WM_APP : wp, (LPARAM)&mouse_first);
    note(" next %d", (int)r);
    return 0;
}
static DWORD WINAPI ll_thread(void *ready) {
    SetWindowsHookExW(WH_MOUSE_LL, ll_second, GetModuleHandleW(NULL), 0);
    SetEvent(ready);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) {}
    return 0;
}
static INPUT move_in;
static void ready_for_input(void) {
    main_one = CreateWindowExW(WS_EX_TOPMOST, L"STATIC", L"hooked", WS_OVERLAPPEDWINDOW, 100, 100, 480, 320, NULL, NULL,
                               GetModuleHandleW(NULL), NULL);
    ShowWindow(main_one, SW_SHOWNORMAL), SetForegroundWindow(main_one);
    for (int i = 0; i < 30 && GetForegroundWindow() != main_one; i++) pump(100);
    pump(300);
    POINT at = {200, 100};
    ClientToScreen(main_one, &at);
    move_in = (INPUT){.type = INPUT_MOUSE, .mi = {.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE}};
    move_in.mi.dx = MulDiv(at.x, 65536, GetSystemMetrics(SM_CXSCREEN)), move_in.mi.dy = MulDiv(at.y, 65536, GetSystemMetrics(SM_CYSCREEN));
}
static void moves_once(int ms) {
    move_in.mi.dx += ll_n++ % 2 ? -200 : 200;
    SetLastError(77);
    const UINT sent = SendInput(1, &move_in, sizeof move_in);
    note(" sent %u/%lu", sent, GetLastError()), pump(ms);
}
/// What the next low-level hook gets of what the first one passes on.
static void next_hook(void) {
    HANDLE ready = event();
    for (int same = 0; same < 2; same++) {
        HHOOK other = NULL;
        if (same) {
            // The other thread's stays, and hears after these two.
            other = SetWindowsHookExW(WH_MOUSE_LL, ll_second, GetModuleHandleW(NULL), 0);
        } else
            start(ll_thread, ready), WaitForSingleObject(ready, 5000);
        HHOOK first = SetWindowsHookExW(WH_MOUSE_LL, ll_first, GetModuleHandleW(NULL), 0);
        if (!same) ready_for_input();
        for (ll_mode = 0; ll_mode < 3; ll_mode++) moves_once(300), printf("%s thread, %d", same ? "the same" : "another", ll_mode), told("");
        UnhookWindowsHookEx(first);
        if (other) UnhookWindowsHookEx(other);
    }
}
static volatile LONG dozing;
static LRESULT CALLBACK dozes(int code, WPARAM wp, LPARAM lp) {
    if (code == HC_ACTION) slow_calls++, dozing = 1, Sleep(600), dozing = 0;
    return CallNextHookEx(NULL, code, wp, lp);
}
static DWORD WINAPI doze_thread(void *ready) {
    SetWindowsHookExW(WH_MOUSE_LL, dozes, GetModuleHandleW(NULL), 0);
    SetEvent(ready);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) {}
    return 0;
}
/// How often a hook may be late before it hears nothing any more.
static void always_late(void) {
    HANDLE ready = event();
    ready_for_input();
    start(doze_thread, ready), WaitForSingleObject(ready, 5000);
    for (int i = 1; i <= 14; i++) {
        const DWORD t = GetTickCount();
        moves_once(0);
        const DWORD waited = GetTickCount() - t;
        pump(700);
        while (dozing) Sleep(10);
        say("input %d:%s, waited %s: heard %ld", i, trace, waited < 100 ? "no" : waited < 450 ? "less than the hook" : "for the hook", slow_calls), *trace = 0;
    }
}

// ------------------------------------------------------------ events while events are told

static HWINEVENTHOOK we_one, we_two, we_new;
static int we_mode;
static void CALLBACK we_second(HWINEVENTHOOK k, DWORD e, HWND h UNUSED, LONG o, LONG c UNUSED, DWORD t UNUSED, DWORD ms UNUSED) {
    note(" %s(%x %ld)", k == we_new ? "new" : "two", (unsigned)e & 0xF, o);
}
static void CALLBACK we_first(HWINEVENTHOOK k, DWORD e, HWND h, LONG o, LONG c, DWORD t UNUSED, DWORD ms UNUSED) {
    note(" one(%x %ld", (unsigned)e & 0xF, o);
    const DWORD fl = change ? WINEVENT_INCONTEXT : WINEVENT_OUTOFCONTEXT;
    if (o == 1 && we_mode == 1) note(" -two %d", UnhookWinEvent(we_two));
    if (o == 1 && we_mode == 2) note(" -one %d", UnhookWinEvent(k));
    if (o == 1 && we_mode == 3) we_new = SetWinEventHook(0x4001, 0x4002, change ? GetModuleHandleW(NULL) : NULL, we_second, GetCurrentProcessId(), 0, fl);
    if (o == 1 && we_mode == 4) NotifyWinEvent(0x4002, h, 2, c);
    note(")");
}
static void events_nested(void) {
    main_one = make(HWND_MESSAGE, 0);
    for (change = 0; change < 2; change++)
        for (we_mode = 0; we_mode < 5; we_mode++) {
            const DWORD fl = change ? WINEVENT_INCONTEXT : WINEVENT_OUTOFCONTEXT;
            const HMODULE mod = change ? GetModuleHandleW(NULL) : NULL;
            we_new = NULL;
            we_one = SetWinEventHook(0x4001, 0x4002, mod, we_first, GetCurrentProcessId(), 0, fl);
            we_two = SetWinEventHook(0x4001, 0x4002, mod, we_second, GetCurrentProcessId(), 0, fl);
            NotifyWinEvent(0x4001, main_one, 1, 0), note(" |"), NotifyWinEvent(0x4001, main_one, 3, 0), note(" |");
            pump(100);
            UnhookWinEvent(we_one), UnhookWinEvent(we_two), UnhookWinEvent(we_new);
            printf("%s, %d", change ? "in context" : "out of context", we_mode), told("");
        }
    SetLastError(5);
#define REFUSED(call) (SetLastError(5), printf(#call ": %d", (int)((call) != 0)), printf("/%lu\n", GetLastError()))
    REFUSED(SetWinEventHook(1, 2, NULL, NULL, 0, 0, 0));
    REFUSED(SetWinEventHook(2, 1, NULL, we_second, 0, 0, 0));
    REFUSED(SetWinEventHook(1, 2, NULL, we_second, 0, 0, WINEVENT_INCONTEXT));
    REFUSED(SetWinEventHook(1, 2, NULL, we_second, 0, 0, 8));
    REFUSED(SetWinEventHook(1, 2, (HMODULE)closed(), we_second, 0, 0, WINEVENT_INCONTEXT));
    REFUSED(SetWinEventHook(1, 2, NULL, we_second, 3, 0, 0));
    REFUSED(SetWinEventHook(1, 2, NULL, we_second, 0, 3, 0));
    REFUSED(UnhookWinEvent(NULL));
    REFUSED(UnhookWindowsHookEx(NULL));
    REFUSED(SetWindowsHookExW(WH_CBT, NULL, NULL, GetCurrentThreadId()));
    REFUSED(SetWindowsHookExW(99, hook_throws, NULL, GetCurrentThreadId()));
    REFUSED(SetWindowsHookExW(WH_CBT, hook_throws, NULL, 3));
    SetLastError(5), NotifyWinEvent(0, main_one, 0, 0), say("event 0: %lu", GetLastError());
    SetLastError(5), NotifyWinEvent(0x80000000, main_one, 0, 0), say("event 80000000: %lu", GetLastError());
    SetLastError(5), NotifyWinEvent(1, NOWHERE, 0, 0), say("no window: %lu", GetLastError());
    REFUSED(UnhookWindowsHook(WH_CBT, hook_throws));
}

// ------------------------------------------------------------ styles

static void set_long(HWND h, int index, LONG v, const char *what) {
    SetLastError(5);
    LONG r = SetWindowLongW(h, index, v);
    const DWORD e = GetLastError();
    say("%s %d %x: %x/%lu now %x ex %x", what, index, (unsigned)v, (unsigned)r, e, (unsigned)GetWindowLongW(h, GWL_STYLE), (unsigned)GetWindowLongW(h, GWL_EXSTYLE));
}
static DWORD WINAPI sleeps_with_window(void *unused UNUSED) {
    of_thread = make(NULL, WS_POPUP);
    SetEvent(thread_ready), Sleep(1000);
    pump(500);
    return 0;
}
static void more_styles(void) {
    static const LONG all[] = {0, (LONG)WS_POPUP, WS_CHILD, (LONG)(WS_POPUP | WS_CHILD), WS_CAPTION, WS_DLGFRAME, WS_THICKFRAME, WS_BORDER, WS_VISIBLE | WS_CAPTION, WS_CLIPCHILDREN};
    static const LONG ex[] = {0, WS_EX_CLIENTEDGE, WS_EX_WINDOWEDGE, WS_EX_TOPMOST, WS_EX_TOOLWINDOW, WS_EX_DLGMODALFRAME, WS_EX_LAYERED};
    main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD);
    for (size_t i = 0; i < COUNT(all); i++) set_long(main_one, GWL_STYLE, all[i], "top"), set_long(kid, GWL_STYLE, all[i], "child");
    SetWindowLongW(main_one, GWL_STYLE, WS_CAPTION), SetWindowLongW(kid, GWL_STYLE, WS_CHILD);
    for (size_t i = 0; i < COUNT(ex); i++) set_long(main_one, GWL_EXSTYLE, ex[i], "top"), set_long(kid, GWL_EXSTYLE, ex[i], "child");
    set_long(main_one, -99, 1, "top"), set_long(main_one, 0, 1, "top"), set_long(main_one, 2, 1, "top");
    static const int which[] = {GWL_STYLE, GWL_EXSTYLE, GWLP_USERDATA, GWLP_ID, GWLP_WNDPROC};
    for (size_t i = 0; i < COUNT(which); i++) {
        thread_ready = event();
        HANDLE t = start(sleeps_with_window, NULL);
        WaitForSingleObject(thread_ready, 5000);
        const DWORD began = GetTickCount();
        SetLastError(5);
        LONG_PTR r = which[i] == GWLP_WNDPROC ? SetWindowLongPtrW(of_thread, GWLP_WNDPROC, (LONG_PTR)proc_w) : SetWindowLongW(of_thread, which[i], which[i] == GWL_STYLE ? (LONG)WS_POPUP | 1 : 0x80);
        const DWORD e = GetLastError(), waited = GetTickCount() - began;
        say("a thread that sleeps, %d: %d/%lu, waited %s", which[i], r != 0, e, waited > 500 ? "until it woke" : "no");
        WaitForSingleObject(t, 5000);
    }
}

// ------------------------------------------------------------ handles that name no window

static HWND asked;
static void no_window(void) {
    static union {
        RECT r;
        WINDOWPLACEMENT p;
        WINDOWINFO i;
        TITLEBARINFO t;
        SCROLLINFO s;
        POINT pt;
        PAINTSTRUCT ps;
        WCHAR w[300];
        DWORD d[80];
    } b;
    static const char *const names[] = {"NULL", "a number", "a destroyed one", "the desktop"};
    HWND gone = make(NULL, WS_POPUP), all[] = {NULL, (HWND)0x12345, gone, GetDesktopWindow()};
    DestroyWindow(gone);
#define ASK(call) (memset(&b, 0, sizeof b), SetLastError(5), printf(#call ": %d", (int)((call) != 0)), printf("/%lu\n", GetLastError()))
    for (int i = 0; i < 4; i++) {
        asked = all[i];
        say("- %s", names[i]);
        if (i < 3) {
            ASK(DestroyWindow(asked)), ASK(ShowWindow(asked, SW_SHOW)), ASK(CloseWindow(asked)), ASK(OpenIcon(asked)), ASK(AnimateWindow(asked, 0, 0));
            ASK(SetWindowTextW(asked, L"x")), ASK(EnableWindow(asked, TRUE)), ASK(SetWindowLongW(asked, GWL_STYLE, 0)), ASK(SetParent(asked, NULL));
            ASK(EndTask(asked, FALSE, FALSE)), ASK(SendMessageW(asked, WM_NULL, 0, 0)), ASK(PostMessageW(asked, WM_NULL, 0, 0));
            ASK(SetWindowPos(asked, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)), ASK(MoveWindow(asked, 0, 0, 1, 1, FALSE)), ASK(BringWindowToTop(asked));
            ASK(FlashWindow(asked, TRUE)), ASK(SetWindowContextHelpId(asked, 1)), ASK(ShutdownBlockReasonDestroy(asked));
            ASK(SetPropW(asked, L"p", (HANDLE)1)), ASK(RemovePropW(asked, L"p")), ASK(ShowOwnedPopups(asked, TRUE)), ASK(DrawMenuBar(asked));
            ASK(BeginPaint(asked, &b.ps)), ASK(EndPaint(asked, &b.ps)), ASK(ValidateRect(asked, NULL)), ASK(UpdateWindow(asked));
            ASK(SetForegroundWindow(asked)), ASK(SetTimer(asked, 1, 100000, NULL)), ASK(KillTimer(asked, 1)), ASK(SetWindowRgn(asked, NULL, FALSE));
            ASK(SetLayeredWindowAttributes(asked, 0, 0, LWA_ALPHA)), ASK(CallWindowProcW(DefWindowProcW, asked, WM_USER, 0, 0)), ASK(DefWindowProcW(asked, WM_NCHITTEST, 0, 0));
            ASK(RegisterShellHookWindow(asked)), ASK(DeregisterShellHookWindow(asked)), ASK(EnumPropsW(asked, each_prop));
        }
        ASK(IsWindow(asked)), ASK(IsWindowVisible(asked)), ASK(IsWindowEnabled(asked)), ASK(IsWindowUnicode(asked)), ASK(IsIconic(asked)), ASK(IsZoomed(asked));
        ASK(IsHungAppWindow(asked)), ASK(GetWindowThreadProcessId(asked, b.d)), ASK(GetParent(asked)), ASK(GetWindow(asked, GW_OWNER)), ASK(GetWindow(asked, GW_CHILD));
        ASK(GetAncestor(asked, GA_ROOT)), ASK(GetTopWindow(asked)), ASK(GetWindowTextW(asked, b.w, 20)), ASK(GetWindowTextLengthW(asked));
        ASK(InternalGetWindowText(asked, b.w, 20)), ASK(GetClassNameW(asked, b.w, 20)), ASK(RealGetWindowClassW(asked, b.w, 20));
        ASK(GetWindowLongW(asked, GWL_STYLE)), ASK(GetClassLongW(asked, GCL_STYLE)), ASK(GetWindowWord(asked, 0)), ASK(GetWindowWord(asked, -12));
        ASK(GetClassWord(asked, GCW_ATOM)), ASK(GetClassWord(asked, -8)), ASK(GetWindowRect(asked, &b.r)), ASK(GetClientRect(asked, &b.r));
        ASK((b.p.length = sizeof b.p, GetWindowPlacement(asked, &b.p))), ASK((b.i.cbSize = sizeof b.i, GetWindowInfo(asked, &b.i)));
        ASK((b.t.cbSize = sizeof b.t, GetTitleBarInfo(asked, &b.t))), ASK((b.s.cbSize = sizeof b.s, b.s.fMask = SIF_ALL, GetScrollInfo(asked, SB_VERT, &b.s)));
        ASK(ClientToScreen(asked, &b.pt)), ASK(GetWindowModuleFileNameW(asked, b.w, 100)), ASK(GetWindowModuleFileNameA(asked, (char *)b.w, 100));
        ASK(GetPropW(asked, L"p")), ASK(GetWindowContextHelpId(asked)), ASK(ShutdownBlockReasonQuery(asked, b.w, &(DWORD){20})), ASK(GetMenu(asked)), ASK(GetSystemMenu(asked, FALSE));
        ASK(GetDC(asked) ? ReleaseDC(asked, GetDC(asked)) : 0), ASK(GetWindowRgn(asked, NULL)), ASK(GetUpdateRect(asked, NULL, FALSE)), ASK(GetWindowDpiAwarenessContext(asked));
        ASK(GetDpiForWindow(asked)), ASK(IsChild(asked, asked)), ASK(GetDlgItem(asked, 1)), ASK(GetDlgCtrlID(asked)), ASK(GetLastActivePopup(asked));
        ASK(GetLayeredWindowAttributes(asked, NULL, NULL, NULL)), ASK(MonitorFromWindow(asked, 0)), ASK(LogicalToPhysicalPoint(asked, &b.pt));
        ASK(FindWindowExW(asked, NULL, L"no such", NULL)), ASK(FindWindowExW(NULL, asked, L"no such", NULL));
    }
    b.w[0] = 'z', SetLastError(5);
    main_one = make(NULL, WS_POPUP);
    say("internal text, 0 units: %d/%lu", InternalGetWindowText(main_one, b.w, 0), GetLastError());
    say("internal text, -1 units: %d/%lu", InternalGetWindowText(main_one, b.w, -1), GetLastError());
    GUITHREADINFO g = {.cbSize = 5};
    ASK(GetGUIThreadInfo(0, &g)), g.cbSize = sizeof g;
    ASK(GetGUIThreadInfo(3, &g)), ASK(GetGUIThreadInfo(GetCurrentThreadId(), &g)), ASK(GetGUIThreadInfo(0, &g));
    HANDLE t = CreateThread(NULL, 0, moves, NULL, 0, &b.d[70]);
    const DWORD id = b.d[70];
    ASK(GetGUIThreadInfo(id, &g)), ASK(PostThreadMessageW(id, WM_APP, 0, 0));
    stop = 1, WaitForSingleObject(t, 5000);
    ASK(GetWindowWord(main_one, 0)), ASK(GetWindowWord(main_one, -6)), ASK(GetWindowWord(main_one, -8)), ASK(GetWindowWord(main_one, -12)), ASK(GetWindowWord(main_one, 100));
    ASK(SetWindowWord(main_one, 0, 1)), ASK(SetWindowWord(main_one, -12, 1)), ASK(SetClassWord(main_one, 0, 1)), ASK(SetClassWord(main_one, -32, 1)), ASK(GetClassWord(main_one, -26));
    ASK(GetClassNameW(main_one, b.w, 0)), ASK(GetClassNameW(main_one, b.w, -1)), ASK(GetClassNameA(main_one, (char *)b.w, 0)), ASK(RealGetWindowClassW(main_one, b.w, 0));
    ASK(GetClassInfoExW(NULL, L"no such", (WNDCLASSEXW *)&b)), ASK(GetClassInfoExW(NULL, L"BUTTON", NULL));
    ASK(UnregisterClassW(L"no such", NULL)), ASK(UnregisterClassW(L"probe", GetModuleHandleW(NULL)));
    ASK(PrintWindow(main_one, NULL, 0)), ASK(PrintWindow(main_one, NULL, 0x100));
}

#ifndef USER_PROBES_ONLY
static const Part more[] = {
    {"send: settext", x_settext, 0}, {"SetWindowTextW", x_settext_w, 0}, {"SetWindowTextA", x_settext_a, 0}, {"send: gettext", x_gettext, 0},
    {"GetWindowTextW", x_gettext_w, 0}, {"DestroyWindow", x_destroy, 0}, {"CreateWindow", x_create, 0}, {"a hook", x_hook, 0}, {"LB_ADDSTRING", x_box, 0},
    {"EnumWindows", x_windows, 0}, {"EnumChildWindows", x_children, 0}, {"EnumThreadWindows", x_thread, 0}, {"EnumProps", x_props, 0}, {"EnumPropsA", x_props_a, 0},
    {"bad WM_SETTEXT", y_settext, 0}, {"bad SetWindowTextW", y_settext_w, 0}, {"bad SetWindowTextA", y_settext_a, 0}, {"bad title", y_title, 0},
    {"bad WM_GETTEXT", y_gettext, 0}, {"bad GetWindowTextW", y_gettext_w, 0}, {"bad GetClassNameA", y_class, 0}, {"bad FindWindowA", y_find, 0},
    {"bad RegisterClassA", y_register, 0}, {"bad reason", y_reason, 0}, {"bad GetPropA", y_prop, 0}, {"bad process id", y_pid, 0}, {"bad LB_ADDSTRING", y_box, 0},
    {"bad CREATESTRUCT", y_struct, 0}, {"bad GetMessage", y_message, 0}, {"bad DispatchMessage", y_dispatch, 0}, {"bad GetClassInfoExA", y_class_info, 0},
    {"bad SendMessageTimeout", y_result, 0},
    {"sizes", sizes, 0}, {"lengths", lengths, 0}, {"destroyed-always", destroyed_always, 0}, {"shown-late", shown_late, 0}, {"last-errors", last_errors, 0},
    {"more-numbers", more_numbers, 0}, {"next-hook", next_hook, 0}, {"always-late", always_late, 0}, {"events-nested", events_nested, 0},
    {"more-styles", more_styles, 0}, {"no-window", no_window, 0},
};
int main(int argc, char **argv) {
    classes();
    (void)first_main;
    // The parts' processes get their names in quotes no more than one word long.
    char line[200] = "";
    for (int i = 1; i < argc; i++) snprintf(line + strlen(line), sizeof line - strlen(line), "%s%s", i > 1 ? " " : "", argv[i]);
    char *all[] = {argv[0], line, NULL};
    run_parts(more, COUNT(more), argc > 1 ? 2 : 1, all);
    return 0;
}
#endif
