// level: crt
// link: user32 gdi32 ole32
// cflags: -fms-extensions
//
// M11, D1499: user32 keeps nothing of a window over a call of the program's. What a
// window procedure, a hook, a callback or another thread changes while a call of
// user32 runs is what the rest of the call works with. The expectations are what
// native runs D35 to D37 of m11_typed_user_probe, m11_typed_user_probe2 and
// m11_typed_user_probe3 answered (docs/m11-evidence/typed/D35 to D37), and runs D37 and D38
// of this program; the parts marked `ours` ask more than Windows gives.
#define USER_PROBES_ONLY
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused"
#include "m11_typed_user_probe2.c"
#pragma clang diagnostic pop

/// What was noted is `want`.
static void is(const char *what, const char *want) {
    if (strcmp(trace, want)) printf("%s:\n  has%s\n  not%s\n", what, trace, want);
    expect(what, !strcmp(trace, want));
    *trace = 0;
}

// ------------------------------------------------------------ made and destroyed

/// Like `goes`, but nobody asks for the default of a window that is gone.
static int leaves(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r) {
    if (h == main_one || m != when || dying) return 0;
    dying = 1;
    DestroyWindow(h), SetLastError(77);
    return *r = 0, 1;
}
static void noted_make(HWND parent, DWORD style) {
    SetLastError(5);
    HWND h = make(parent, style);
    note(" %d/%lu", h != NULL, GetLastError());
}
static void creating(void) {
    static const UINT all[] = {WM_SIZE, WM_MOVE};
    main_one = make(NULL, WS_OVERLAPPEDWINDOW);
    act = leaves;
    for (int top = 0; top < 2; top++) {
        for (size_t i = 0; i < COUNT(all); i++) when = all[i], dying = 0, noted_make(top ? NULL : main_one, WS_VISIBLE | (top ? WS_POPUP : WS_CHILD));
        is(top ? "a top window gone in a message is not given" : "a child gone in a message is not given", " 0/77 0/77");
    }
    when = WM_SHOWWINDOW, dying = 0;
    expect("nor one that goes while it is shown", !make(NULL, WS_POPUP | WS_VISIBLE));
    act = parent_takes, noted_make(main_one, WS_CHILD | WS_VISIBLE);
    is("nor one that its parent destroyed", " [parent: destroyed 1] 0/77");

    act = changes_style, change_bits = WS_VISIBLE;
    static const char *const made_as[] = {" cs-at-create 100 40000000 -> 40000000", " cs-at-create 100 50000000 -> 40000000",
                                          " cs-at-create 100 40000000 -> 50000000", " cs-at-create 100 40000000 -> 50000000"};
    for (change = 1; change <= 4; change++) {
        HWND h = make(main_one, WS_CHILD);
        note(" -> %x", (unsigned)GetWindowLongW(h, GWL_STYLE));
        is("the program's changes of a CREATESTRUCT are its own", made_as[change - 1]);
        DestroyWindow(h), *trace = 0;
    }

    act = NULL;
    HWND gone[] = {make(NULL, WS_POPUP), make(main_one, WS_CHILD)};
    for (int i = 0; i < 2; i++) {
        SetLastError(5);
        const BOOL ok = DestroyWindow(gone[i]);
        note(" %d/%lu", ok, GetLastError());
    }
    is("destroying a top window clears it, a child does not", " 1/0 1/5");
    act = minus_one;
    HHOOK k = SetWindowsHookExW(WH_CBT, keeps, NULL, GetCurrentThreadId());
    noted_make(NULL, WS_POPUP), is("a refused window that a hook keeps", " 1 [kept] 0/0");
    act = NULL;
    SetLastError(5);
    BOOL ok = DestroyWindow(make(NULL, WS_POPUP));
    note(" %d/%lu", ok, GetLastError()), is("a hook keeps a window", " [kept] 0/0");
    UnhookWindowsHookEx(k);
}

static void made_error(void) {
    static const struct {
        DWORD style, left;
    } all[] = {
        {WS_OVERLAPPED, 0}, {WS_CAPTION, 0}, {WS_OVERLAPPEDWINDOW, 0}, {WS_POPUP, 5},
        {WS_POPUP | WS_BORDER, 5}, {WS_POPUP | WS_DLGFRAME, 5}, {WS_POPUP | WS_THICKFRAME, 5}, {WS_POPUP | WS_CAPTION, 0},
        {WS_POPUP | WS_CAPTION | WS_SYSMENU, 0}, {WS_POPUP | WS_VSCROLL, 0}, {WS_POPUP | WS_HSCROLL, 0}, {WS_CHILD, 5},
        {WS_CHILD | WS_THICKFRAME, 5}, {WS_CHILD | WS_VSCROLL, 5}, {WS_CHILD | WS_HSCROLL, 5},
    };
    main_one = make(NULL, WS_POPUP);
    for (size_t i = 0; i < COUNT(all); i++) {
        char w[20];
        noted_make(all[i].style & WS_CHILD ? main_one : NULL, all[i].style);
        snprintf(w, sizeof w, " 1/%lu", all[i].left);
        printf("%08lx:\n", all[i].style), is("the last error of a window that is made", w);
    }
}

static int again(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (m != WM_DESTROY && m != WM_NCDESTROY) return 0;
    note(" %s%s", name_of(h), m == WM_DESTROY ? "+" : "-");
    if (h == main_one && m == when && !depth++) {
        if (change == 0) DestroyWindow(h);
        if (change == 1) DestroyWindow(kid);
        if (change == 2) {
            SetLastError(5);
            const BOOL s = ShowWindow(h, SW_SHOWNA);
            note("[show %d/%lu]", s, GetLastError()), SetLastError(5);
            const HWND p = SetParent(h, other_one);
            note("[parent %d/%lu]", p != NULL, GetLastError());
        }
    }
    return 0;
}
static void destroying(void) {
    static const char *const want[3][2] = {
        {" M+ M+ K+ K- M- 1/1400", " M+ K+ K- M- M+ M- 1/1400"},
        {" M+ K+ K- M-", " M+ K+ K- M-"},
        {NULL, " M+ K+ K- M-[show 0/87][parent 0/87]"},
    };
    static const char *const names[] = {"destroyed again", "a child destroyed first", "shown or moved while it goes"};
    other_one = make(NULL, WS_POPUP), act = again;
    for (change = 0; change < 3; change++)
        for (int nc = 0; nc < 2; nc++) {
            if (!want[change][nc]) continue;
            depth = 0, when = nc ? WM_NCDESTROY : WM_DESTROY;
            main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD);
            const BOOL ok = DestroyWindow(main_one);
            const DWORD e = GetLastError();
            if (!change) note(" %d/%lu", ok, e);
            is(names[change], want[change][nc]);
        }
    act = never_enough;
    for (int nc = 0; nc < 2; nc++)
        for (most = 25; most <= 45; most += 20) {
            main_one = make(NULL, WS_POPUP), when = nc ? WM_NCDESTROY : WM_DESTROY, deepest = depth = 0;
            BOOL ok = DestroyWindow(main_one);
            note(" %d %d %d", deepest, ok, IsWindow(main_one));
        }
    is("destroyed again and again", " 25 1 0 31 1 0 25 1 0 31 1 0");
}

// ------------------------------------------------------------ messages

static void message_numbers(void) {
    static const UINT all[] = {0x20000, 0x7FFF000C, 0x7FFF000E, 0x7FFF0010, 0x80000400, 0xFFFFFFFF};
    act = tells;
    main_one = make(NULL, WS_POPUP), with_thread(WS_POPUP);
    for (size_t i = 0; i < COUNT(all); i++)
        for (int far_away = 0; far_away < 2; far_away++) {
            HWND h = far_away ? of_thread : main_one;
            const UINT m = all[i];
#define NUMBER(call) (SetLastError(5), ok = (call) != 0, e = GetLastError(), note(" %d/%lu", ok, e))
            BOOL ok;
            DWORD e;
            DWORD_PTR out = 7;
            NUMBER(SendMessageW(h, m, 1234, 0)), NUMBER(SendMessageA(h, m, 1234, 0)), NUMBER(SendNotifyMessageW(h, m, 1234, 0));
            NUMBER(SendMessageCallbackW(h, m, 1234, 0, sent_back, 0)), NUMBER(PostMessageW(h, m, 1234, 0)), NUMBER(PostMessageA(h, m, 1234, 0));
            NUMBER(PostThreadMessageW(GetCurrentThreadId(), m, 0, 0));
            NUMBER(SendMessageTimeoutW(h, m, 1234, 0, 0, 1000, &out)), note(" %d", (int)out);
            pump(20);
            is("a number that no message has", " 0/87 0/87 0/87 0/87 0/87 0/87 0/87 0/5 7");
        }
    LRESULT r = CallWindowProcW(proc_w, main_one, 0x20000, 1234, 0);
    note(" %d", (int)r), is("CallWindowProc calls", " got 20000 9");
}
static void message_quit(void) {
    SetWindowsHookExW(WH_GETMESSAGE, on_message, NULL, GetCurrentThreadId());
    for (hook_mode = 1; hook_mode <= 2; hook_mode++)
        for (int a = 0; a < 2; a++) {
            MSG m = {0};
            if (hook_mode == 2) PostQuitMessage(3);
            else PostThreadMessageW(GetCurrentThreadId(), WM_APP, 7, 0);
            BOOL r = a ? GetMessageA(&m, NULL, 0, 0) : GetMessageW(&m, NULL, 0, 0);
            note(" %d %x", r, m.message);
        }
    is("GetMessage answers for the message the hook left", " 0 12 0 12 1 0 1 0");
}

// ------------------------------------------------------------ texts

static char *guarded(void) {
    char *p = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(p, 4096, MEM_COMMIT, PAGE_READWRITE);
    return p;
}
static void text_sizes(void) {
    static const WPARAM all[] = {0x10000, 0x1000000, 0x7FFFFFFF, 0x80000000, (WPARAM)-1};
    char *const b = guarded();
    act = text_lies;
    HWND w = make(NULL, WS_POPUP), a = make_a(NULL, WS_POPUP);
    for (size_t i = 0; i < COUNT(all); i++) {
        *b = 'z';
        note(" %d", (int)SendMessageA(w, WM_GETTEXT, all[i], (LPARAM)b)), note(" %d", (int)SendMessageW(a, WM_GETTEXT, all[i], (LPARAM)b)), note(" %c", *b);
        is("a size that the place does not have", " 0 0 z");
    }
    note(" %d", (int)SendMessageA(w, WM_GETTEXT, 50, 0)), is("no place", " 0");
    text_mode = 1;
    static const LRESULT answers[] = {2, 5, 100, 100000, -1, 0x7FFFFFFF};
    static const char *const want[] = {" size 20 2 size 10 2", " size 20 5 size 10 5", " size 20 22 size 10 12", " size 20 22 size 10 12", " size 20 22 size 10 12",
                                       " size 20 22 size 10 12"};
    for (size_t i = 0; i < COUNT(answers); i++) {
        text_answer = answers[i];
        note(" %d", GetWindowTextW(a, (WCHAR *)b, 10)), note(" %d", GetWindowTextA(w, b, 10));
        is("an answer longer than the text", want[i]);
    }
}
static void text_no_size(void) {
    char b[4] = "zzz";
    main_one = make(NULL, WS_POPUP), SetWindowTextW(main_one, L"text");
    note(" %d", (int)DefWindowProcA(main_one, WM_GETTEXT, 0, (LPARAM)b)), note(" %s", b);
    note(" %d", (int)DefWindowProcA(main_one, WM_GETTEXT, (WPARAM)-1, (LPARAM)b)), note(" [%s]", b);
    is("a size of 0 leaves the place, one of -1 empties it", " 0 zzz 0 []");
}
static void text_lengths(void) {
    static const int all[] = {4, 0, 100, 70000, -1};
    static const char *const want[] = {" length text 5 4", " length 0", " length text 101 4", " length text 70001 4", " length -1"};
    act = tells_text;
    HWND w = make(NULL, WS_POPUP), a = make_a(NULL, WS_POPUP);
    for (size_t i = 0; i < COUNT(all); i++) {
        text_answer = all[i];
        note(" %d", (int)SendMessageA(w, WM_GETTEXTLENGTH, 0, 0)), is("length: A of W", want[i]);
        note(" %d", GetWindowTextLengthW(a)), is("length: W of A", want[i]);
    }
}
static void peer_counts(void) {
    static const int counts[] = {1, 2, 3, 6, 7, 100};
    for (size_t i = 0; i < COUNT(counts); i++) {
        char a[200];
        memset(a, 'z', sizeof a), a[199] = 0;
        note(" %d[%s]", GetWindowTextA(given, a, counts[i]), a);
    }
    is("the text of another process's window", " 0[] 1[a] 2[ab] 5[abcde] 6[abcdef] 6[abcdef]");
    SendMessageW(given, WM_APP, fails == 0, 0);
    ExitProcess(fails);
}
static int peer_said(HWND h UNUSED, UINT m, WPARAM wp, LPARAM lp UNUSED, LRESULT *r) {
    if (m != WM_APP) return 0;
    return heard = (LONG)wp, *r = 0, 1;
}
static void text_elsewhere(void) {
    main_one = make(NULL, WS_OVERLAPPEDWINDOW), SetWindowTextW(main_one, L"abcdef");
    act = peer_said, peer("counts", main_one);
    expect("the other process agrees", heard);
}
static void text_alters(void) {
    main_one = make(HWND_MESSAGE, 0);
    HANDLE t = start(moves, NULL);
    int other = 0;
    for (int i = 0; i < 60000; i++) {
        SetWindowTextA(main_one, moving);
        const int n = GetWindowTextLengthW(main_one);
        other += n != 4 && n != 9;
        if (i % 5) continue;
        HWND h = CreateWindowExA(0, "probe", moving, 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
        const int k = GetWindowTextLengthW(h);
        other += k != 4 && k != 9, DestroyWindow(h);
    }
    stop = 1, WaitForSingleObject(t, 5000);
    ours("a text that another thread changes is one of the two", other == 0);
}

// ------------------------------------------------------------ hooks and events

static void event_threads(void) {
    main_one = make(HWND_MESSAGE, 0);
    hook_flags = WINEVENT_INCONTEXT, hook_set = event(), hook_ends = event();
    HANDLE t = start(sets_hook, NULL);
    WaitForSingleObject(hook_set, 5000);
    NotifyWinEvent(0x4001, main_one, 1, 0), note(" %ld", heard);
    SetEvent(hook_ends), WaitForSingleObject(t, 5000), heard = 0;
    NotifyWinEvent(0x4001, main_one, 1, 0);
    note(" %ld %d", heard, IsWinEventHookInstalled(0x4001));
    is("an event hook goes with its thread", " 1 0 0");
    for (int round = 0; round < 2; round++) {
        t = start(sleeps_with_hook, NULL), WaitForSingleObject(hook_set, 5000);
        const int before = blocks();
        for (int i = 0; i < 500; i++) NotifyWinEvent(0x4001, main_one, 1, 0);
        SetEvent(hook_ends), WaitForSingleObject(t, 5000), Sleep(50);
        if (round) expect("and so do the events it did not take", blocks() - before < 250);
    }
}
static void event_order(void) {
    main_one = make(HWND_MESSAGE, 0);
    static const char *const want[2][5] = {
        {" | | two(1 1) one(1 1) two(1 3) one(1 3)", " | | two(1 1) one(1 1 -two 1) one(1 3)", " | | two(1 1) one(1 1 -one 1) two(1 3)",
         " | | two(1 1) one(1 1) two(1 3) one(1 3)", " | | two(1 1) one(1 1) two(1 3) one(1 3) two(2 2) one(2 2)"},
        {" two(1 1) one(1 1) | two(1 3) one(1 3) |", " two(1 1) one(1 1 -two 1) | one(1 3) |", " two(1 1) one(1 1 -one 1) | two(1 3) |",
         " two(1 1) one(1 1) | new(1 3) two(1 3) one(1 3) |", " two(1 1) one(1 1 two(2 2) one(2 2)) | two(1 3) one(1 3) |"}};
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
            is(change ? "event hooks in context" : "event hooks out of context", want[change][we_mode]);
        }
}
static void late_hooks(void) {
    HANDLE ready = event();
    start(slow_thread, ready), WaitForSingleObject(ready, 5000);
    SetWindowsHookExW(WH_MOUSE_LL, quick, GetModuleHandleW(NULL), 0);
    ready_for_input();
    // What moved meanwhile has had its turn.
    pump(3000);
    if (slow_calls) expect("no input of somebody else's", 0);
    for (int i = 0; i < 3; i++) moves_once(i ? 300 : 3500);
    printf("quick %ld slow %ld, waited %lu\n", quick_calls, slow_calls, took);
    expect("a hook that was late once hears the next", quick_calls == 3 && slow_calls == 3);
    expect("the late one's structure stays", !memcmp(&mouse_first, &mouse_later, sizeof mouse_first));
    expect("and is the system's", mouse_first.dwExtraInfo == 0);
}

// ------------------------------------------------------------ properties and reasons

static void prop_order(void) {
    static const char *const want[] = {" one=1 two=2 three=3 6", " one=1 6", " one=1 two=2 three=3 6", " one=1 6", " one=1 two=2 three=3 6", " one=1 0"};
    for (each_mode = 0; each_mode < 6; each_mode++) {
        // A 32-bit process works on a list that it got before.
        if (sizeof(void *) == 4 && (each_mode == 1 || each_mode == 3)) continue;
        holder = make(HWND_MESSAGE, 0);
        SetPropW(holder, L"one", (HANDLE)1), SetPropW(holder, L"two", (HANDLE)2), SetPropW(holder, L"three", (HANDLE)3);
        const int r = EnumPropsW(holder, each_prop);
        note(" %d", r), is("EnumProps", want[each_mode]);
        DestroyWindow(holder);
    }
    each_mode = 0, holder = make(NULL, WS_POPUP);
    SetWindowContextHelpId(holder, 21), ShutdownBlockReasonCreate(holder, L"reason");
    const int r = EnumPropsW(holder, each_prop);
    note(" %d", r), is("the system's own are not the program's", " -1");
}
static void prop_null(void) {
    main_one = make(NULL, WS_POPUP);
    SetPropW(main_one, L"Null", NULL);
#define LEFT(call) (SetLastError(5), (void)(call), note(" %lu", GetLastError()))
    LEFT(GetPropW(main_one, L"null")), LEFT(GetPropA(main_one, "NULL")), LEFT(GetPropW(main_one, L"none"));
    LEFT(RemovePropW(main_one, L"none")), LEFT(RemovePropA(main_one, "null")), LEFT(RemovePropW(main_one, L"null")), LEFT(GetPropW(main_one, L"null"));
    is("a property that is NULL is there", " 5 5 2 2 5 2 2");
}
static void reason_life(void) {
    main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD);
    SetLastError(5);
    const BOOL ok = ShutdownBlockReasonCreate(kid, L"x");
    note(" %d/%lu", ok, GetLastError()), is("a child has no reason", " 0/87");
    for (int i = 0; i < 200; i++) long_reason[i] = 'r';
    for (int round = 0; round < 2; round++) {
        const int before = blocks();
        for (int i = 0; i < 200; i++) {
            HWND h = make(NULL, WS_POPUP);
            ShutdownBlockReasonCreate(h, long_reason), DestroyWindow(h);
        }
        if (round) expect("a reason goes with its window", blocks() - before < 100);
    }
    HANDLE t = start(makes_reasons, NULL);
    while (!racing) Sleep(1);
    for (int i = 0; i < 300; i++) asks_reason(0);
    stop = 1, WaitForSingleObject(t, 5000);
    expect("a reason that is read while it goes", !heard);
}

// ------------------------------------------------------------ styles, enabled, painted

static void style_changes(void) {
    static const char *const want[] = {
        " changing(-16, 84000000 to 80000001, its thread, in-send 0) changed(-16, 84000000 to 84000001, its thread, in-send 0) 84000000/5 84000001",
        " changing(-16, 84000000 to 80000001, its thread, in-send 0) changed(-16, 84000000 to 84000041, its thread, in-send 0) 84000000/5 84000041",
        " changing(-16, 84000000 to 80000001, its thread, in-send 0) 84000000/1400 0",
        " changing(-16, 84000000 to 80000001, its thread, in-send 1) changed(-16, 84000000 to 84000001, its thread, in-send 1) 84000000/5 84000001"};
    static const char *const names[] = {"a style of an own window", "changed in WM_STYLECHANGING", "destroyed in it", "a style of another thread's window"};
    act = style_told, with_thread(WS_POPUP);
    for (int i = 0; i < 4; i++) {
        change = 0;
        HWND h = i == 3 ? of_thread : make(NULL, WS_POPUP);
        change = i == 3 ? 0 : i, SetLastError(5);
        LONG r = SetWindowLongW(h, GWL_STYLE, WS_POPUP | 1);
        note(" %x/%lu", (unsigned)r, GetLastError()), note(" %x", (unsigned)GetWindowLongW(h, GWL_STYLE));
        is(names[i], want[i]);
    }
}
static void style_bits(void) {
    static const struct {
        int index;
        LONG v;
        const char *top, *child;
    } all[] = {
        {GWL_STYLE, 0, "4000000 0", "0 0"},
        {GWL_STYLE, (LONG)WS_POPUP, "84000000 0", "80000000 0"},
        {GWL_STYLE, WS_CHILD, "44000000 0", "40000000 0"},
        {GWL_STYLE, WS_CAPTION, "4c00000 100", "c00000 100"},
        {GWL_STYLE, WS_THICKFRAME, "4040000 100", "40000 100"},
        {GWL_STYLE, WS_BORDER, "4800000 0", "800000 0"},
        {GWL_EXSTYLE, WS_EX_WINDOWEDGE, "4800000 0", "800000 0"},
        {GWL_EXSTYLE, WS_EX_TOPMOST, "4800000 0", "800000 0"},
        {GWL_EXSTYLE, WS_EX_DLGMODALFRAME, "4800000 101", "800000 101"},
        {GWL_EXSTYLE, WS_EX_TOOLWINDOW, "4800000 80", "800000 80"},
    };
    main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD);
    for (size_t i = 0; i < COUNT(all); i++)
        for (int k = 0; k < 2; k++) {
            HWND h = k ? kid : main_one;
            char w[60];
            SetWindowLongW(h, all[i].index, all[i].v);
            note(" %x %x", (unsigned)GetWindowLongW(h, GWL_STYLE), (unsigned)GetWindowLongW(h, GWL_EXSTYLE));
            snprintf(w, sizeof w, " %s", k ? all[i].child : all[i].top);
            is("styles as they are kept", w);
        }
    SetLastError(5);
    LONG r = SetWindowLongW(kid, GWL_EXSTYLE, WS_EX_LAYERED);
    note(" %x/%lu %x", (unsigned)r, GetLastError(), (unsigned)GetWindowLongW(kid, GWL_EXSTYLE));
    is("a child does not become layered", " 0/5 80");
}
static void enable_cancel(void) {
    act = enables;
    HWND h = make(NULL, WS_POPUP | WS_DISABLED);
    change = 2;
    BOOL ok = EnableWindow(h, FALSE);
    note(" %d %d", ok, IsWindowEnabled(h));
    is("enabled in WM_CANCELMODE", " cancel enable(1)[1] 1 0");
}
static void paint_gone(void) {
    static const UINT all[] = {WM_ERASEBKGND, WM_NCPAINT};
    for (size_t i = 0; i < COUNT(all); i++) {
        act = NULL, main_one = make(NULL, WS_OVERLAPPEDWINDOW | WS_VISIBLE), pump(100);
        RedrawWindow(main_one, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME);
        act = paints, when = all[i], dying = 0;
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(main_one, &ps);
        *trace = 0;
        SetLastError(5);
        BOOL ok = EndPaint(main_one, &ps);
        note(" %d %d/%lu", dc != NULL, ok, GetLastError()), is("a window that went in BeginPaint", " 1 0/1400");
    }
    PAINTSTRUCT ps = {0};
    SetLastError(5);
    BOOL ok = EndPaint(NULL, &ps);
    note(" %d/%lu", ok, GetLastError()), is("EndPaint of no window", " 0/1400");
}

static void desktop_region(void) {
    HRGN r = CreateRectRgn(1, 2, 3, 4);
    RECT box = {9, 9, 9, 9};
    SetLastError(5);
    const int kind = GetUpdateRgn(GetDesktopWindow(), r, FALSE);
    note(" %d/%lu", kind, GetLastError());
    const int now = GetRgnBox(r, &box);
    note(" %d %ld,%ld,%ld,%ld", now, box.left, box.top, box.right, box.bottom);
    is("the desktop window has nothing to paint", " 1/5 1 0,0,0,0");
}

// ------------------------------------------------------------ exceptions

/// The program catches what `f` ends with: its DPI context and the heap are as before.
static void after_exception(const char *what, void (*f)(void), UINT m) {
    act = NULL, main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD), SetPropW(main_one, L"one", (HANDLE)1);
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    thrower = make(NULL, WS_POPUP), thrower_a = make_a(NULL, WS_POPUP);
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    const DPI_AWARENESS_CONTEXT mine = GetThreadDpiAwarenessContext();
    act = throws, when = m;
    for (int k = 0; k < 10; k++) raised(f);
    const int same = AreDpiAwarenessContextsEqual(mine, GetThreadDpiAwarenessContext());
    const int before = blocks();
    for (int k = 0; k < 100; k++) raised(f);
    note(" %d %d", same, blocks() - before > 50);
    act = NULL, when = 0;
    is(what, " 1 0");
}
#define AFTER(name, f, m) \
    static void name(void) { after_exception(#f, f, m); }
AFTER(z_send, t_send, WM_APP)
AFTER(z_call, t_call, WM_APP)
AFTER(z_settext, t_settext, WM_SETTEXT)
AFTER(z_gettext, t_gettext, WM_GETTEXT)
AFTER(z_gettext_w, t_gettext_w, WM_GETTEXT)
AFTER(z_box, t_box_add, 0)
AFTER(z_props, t_props, 0)
AFTER(z_bad_text, b_settext, 0)
AFTER(z_bad_title, b_title, 0)
AFTER(z_bad_gettext, b_gettext, 0)
AFTER(z_bad_class, b_class, 0)
AFTER(z_bad_find, b_find, 0)
AFTER(z_bad_register, b_register, 0)
AFTER(z_bad_struct, b_create_struct, 0)

static const Part tests[] = {
    {"creating", creating, 0}, {"made-error", made_error, 0}, {"destroying", destroying, 0}, {"message-numbers", message_numbers, 0}, {"message-quit", message_quit, 0},
    {"text-sizes", text_sizes, 0}, {"text-no-size", text_no_size, 0}, {"text-lengths", text_lengths, 0}, {"text-elsewhere", text_elsewhere, 0}, {"text-alters", text_alters, 1},
    {"event-threads", event_threads, 0}, {"event-order", event_order, 0}, {"late-hooks", late_hooks, 0}, {"prop-order", prop_order, 0},
    {"prop-null", prop_null, 0}, {"desktop-region", desktop_region, 0},
    {"reason-life", reason_life, 0}, {"style-changes", style_changes, 0}, {"style-bits", style_bits, 0}, {"enable-cancel", enable_cancel, 0},
    {"paint-gone", paint_gone, 0}, {"raise-send", z_send, 1}, {"raise-call", z_call, 1}, {"raise-settext", z_settext, 1},
    {"raise-gettext", z_gettext, 1}, {"raise-gettext-w", z_gettext_w, 0}, {"raise-list", z_box, 1}, {"raise-props", z_props, 1}, 
    {"bad-text", z_bad_text, 0}, {"bad-title", z_bad_title, 1},
    {"bad-gettext", z_bad_gettext, 0}, {"bad-class", z_bad_class, 0}, {"bad-find", z_bad_find, 1}, {"bad-register", z_bad_register, 0},
    {"bad-struct", z_bad_struct, 0},
};
int main(int argc, char **argv) {
    if (argc == 4 && !strcmp(argv[1], "peer")) {
        given = (HWND)(LONG_PTR)(LONG)strtoul(argv[3], NULL, 10);
        peer_counts();
    }
    classes();
    (void)first_main;
    return run_parts(tests, COUNT(tests), argc, argv);
}
