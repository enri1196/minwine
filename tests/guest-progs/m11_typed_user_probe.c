// level: crt
// link: user32 gdi32 ole32
// cflags: -fms-extensions
//
// M11, D1499 (observation only): what Windows' user32 does when a window
// procedure, a hook or a callback of the program changes, while a call runs, what
// the call works with: the window goes, its styles change, the text is another
// one, the program catches an exception. Each part runs in a process of its own.
// Prints no address, handle or id.
#define _WIN32_WINNT 0x0A00
#include "m11_typed.h"
#include <stdarg.h>
#ifdef __i386__
#include "seh32.h"
#endif

#define COUNT(a) (sizeof(a) / sizeof *(a))
#define NOWHERE ((void *)16)
/// An address that is no number, and that nobody may read.
static void *closed(void) {
    static void *p;
    return p ? p : (p = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS));
}

// ------------------------------------------------------------ what every part uses

static char trace[2000];
static void __attribute__((format(printf, 1, 2))) note(const char *f, ...) {
    va_list a;
    const size_t n = strlen(trace);
    va_start(a, f), vsnprintf(trace + n, sizeof trace - n, f, a), va_end(a);
}
static void told(const char *what) { printf("%s:%s\n", what, *trace ? trace : " nothing"), fflush(stdout), *trace = 0; }
static void __attribute__((format(printf, 1, 2))) say(const char *f, ...) {
    va_list a;
    va_start(a, f), vprintf(f, a), va_end(a);
    printf("\n"), fflush(stdout);
}

/// The code of the exception that `f` ends with and that the program catches; 0 for none.
static __attribute__((noinline)) DWORD raised(void (*f)(void)) {
#ifdef __i386__
    struct frame32 g;
    volatile DWORD code = 0;
    if (GUARD32(g)) f();
    else code = g.code;
    unguard32(&g);
    return code;
#else
    DWORD code = 0;
    __try {
        f();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    return code;
#endif
}
static int blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    int n = 0;
    while (HeapWalk(GetProcessHeap(), &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    return n;
}
static void crash(void) { RaiseException(0xE0001234, 0, 0, NULL); }

/// What the windows of the class "probe" do first with a message: nonzero when `*r` is the answer.
typedef int Act(HWND h, UINT m, WPARAM wp, LPARAM lp, LRESULT *r);
static Act *act;
static HWND main_one, kid;
static const char *name_of(HWND h) { return h == main_one ? "M" : h == kid ? "K" : "x"; }
static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    LRESULT r = 0;
    if (act && act(h, m, wp, lp, &r)) return r;
    return DefWindowProcW(h, m, wp, lp);
}
static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    LRESULT r = 0;
    if (act && act(h, m, wp, lp, &r)) return r;
    return DefWindowProcA(h, m, wp, lp);
}
static void classes(void) {
    WNDCLASSW w = {.lpfnWndProc = proc_w, .lpszClassName = L"probe", .hInstance = GetModuleHandleW(NULL)};
    WNDCLASSA a = {.lpfnWndProc = proc_a, .lpszClassName = "probe_a", .hInstance = GetModuleHandleW(NULL)};
    w.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&w), RegisterClassA(&a);
}
static HWND make(HWND parent, DWORD style) { return CreateWindowExW(0, L"probe", L"text", style, 10, 20, 100, 80, parent, NULL, NULL, NULL); }
static HWND make_a(HWND parent, DWORD style) { return CreateWindowExA(0, "probe_a", "text", style, 10, 20, 100, 80, parent, NULL, NULL, NULL); }
static void pump(int ms) {
    const DWORD end = GetTickCount() + ms;
    MSG m;
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) TranslateMessage(&m), DispatchMessageW(&m);
        Sleep(5);
    } while ((int)(end - GetTickCount()) > 0);
}
/// Another copy of this program with `line`, which reads this one's windows meanwhile.
static void peer(const char *what, HWND h) {
    char exe[MAX_PATH], line[2 * MAX_PATH];
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    GetModuleFileNameA(NULL, exe, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" peer %s %lu", exe, what, (unsigned long)(ULONG_PTR)h);
    fflush(stdout);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return say("no peer");
    while (MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 10000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) pump(0);
    CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
}

// ------------------------------------------------------------ a window that is made

static UINT when;
static int dying;
/// The window goes while it gets message `when` for the first time.
static int goes(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (h == main_one) return 0;
    if (m == when && !dying) {
        dying = 1;
        const BOOL ok = DestroyWindow(h);
        note(" [%x: destroyed %d]", m, ok);
        dying = 2;
        SetLastError(77);
    } else if (dying == 2)
        note(" %x", m);
    return 0;
}
/// Or its parent takes it away when it hears of it.
static int parent_takes(HWND h, UINT m, WPARAM wp, LPARAM lp, LRESULT *r UNUSED) {
    if (h == main_one && m == WM_PARENTNOTIFY && LOWORD(wp) == WM_CREATE) note(" [parent: destroyed %d]", DestroyWindow((HWND)lp)), SetLastError(77);
    return 0;
}
static void made(const char *what, DWORD style) {
    SetLastError(5);
    HWND h = make(main_one, style);
    const DWORD e = GetLastError();
    note(" -> %s, error %lu, %s", h ? "a handle" : "NULL", e, IsWindow(h) ? "a window" : "none");
    told(what);
}
static void create_and_go(void) {
    static const struct {
        UINT m;
        const char *name;
    } all[] = {{WM_NCCREATE, "nccreate"}, {WM_NCCALCSIZE, "nccalcsize"}, {WM_CREATE, "create"}, {WM_SIZE, "size"}, {WM_MOVE, "move"},
               {WM_SHOWWINDOW, "showwindow"}, {WM_WINDOWPOSCHANGING, "poschanging"}, {WM_WINDOWPOSCHANGED, "poschanged"}};
    main_one = make(NULL, WS_OVERLAPPEDWINDOW);
    for (size_t i = 0; i < COUNT(all); i++) {
        when = all[i].m, act = goes, dying = 0;
        made(all[i].name, WS_CHILD | WS_VISIBLE);
    }
    act = parent_takes, made("parentnotify", WS_CHILD | WS_VISIBLE);
    main_one = NULL;
    for (size_t i = 0; i < COUNT(all); i++) {
        when = all[i].m, act = goes, dying = 0;
        printf("top "), made(all[i].name, WS_POPUP | WS_VISIBLE);
    }
}

static int change;
static DWORD change_bits;
/// The styles change in the program's CREATESTRUCT, or in the window.
static int changes_style(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp, LRESULT *r UNUSED) {
    CREATESTRUCTW *cs = (void *)lp;
    if (m == WM_NCCREATE && change == 1) cs->style ^= change_bits, cs->cx = 55;
    if (m == WM_CREATE && change == 2) cs->style ^= change_bits;
    if (m == WM_CREATE) note(" cs-at-create %d %x", cs->cx, (unsigned)cs->style);
    if (m == WM_NCCREATE && change == 3) SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) ^ change_bits);
    if (m == WM_CREATE && change == 4) SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) ^ change_bits);
    if (m == WM_SHOWWINDOW) note(" show %d", (int)wp);
    return 0;
}
static void create_changed(void) {
    main_one = make(NULL, WS_OVERLAPPEDWINDOW);
    act = changes_style;
    static const DWORD bits[] = {WS_VISIBLE, WS_BORDER};
    for (int b = 0; b < 2; b++)
        for (int v = 0; v < 2; v++)
            for (change = 1; change <= 4; change++) {
                change_bits = bits[b];
                HWND h = make(main_one, WS_CHILD | (v ? WS_VISIBLE : 0));
                RECT q;
                GetWindowRect(h, &q);
                note(" -> style %x width %ld", (unsigned)GetWindowLongW(h, GWL_STYLE), q.right - q.left);
                printf("%s %s, change %d", b ? "border" : "visible", v ? "shown" : "hidden", change), told("");
                DestroyWindow(h);
            }
}
static int minus_one(HWND h UNUSED, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r) {
    if (m == WM_CREATE || m == WM_DESTROY || m == WM_NCDESTROY) note(" %x", m);
    return m == WM_CREATE ? *r = -1, 1 : 0;
}
static HWND refused;
static LRESULT CALLBACK keeps(int code, WPARAM wp, LPARAM lp) {
    if (code == HCBT_DESTROYWND) return note(" [kept]"), refused = (HWND)wp, 1;
    return CallNextHookEx(NULL, code, wp, lp);
}
static void create_refused(void) {
    act = minus_one;
    made("minus-one", WS_POPUP);
    HHOOK k = SetWindowsHookExW(WH_CBT, keeps, NULL, GetCurrentThreadId());
    made("minus-one-kept", WS_POPUP);
    say("the window is there: %d", IsWindow(refused));
    act = NULL;
    HWND h = make(NULL, WS_POPUP);
    SetLastError(5);
    const BOOL ok = DestroyWindow(h);
    note(" %d error %lu there %d", ok, GetLastError(), IsWindow(h)), told("destroy-kept");
    UnhookWindowsHookEx(k);
}

// ------------------------------------------------------------ a window that goes

static int depth;
static HWND other_one, late;
static int how;
static int ends_oddly(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (m == WM_DESTROY || m == WM_NCDESTROY) note(" %s.%s", h == late ? "L" : name_of(h), m == WM_DESTROY ? "destroy" : "ncdestroy");
    if (h != main_one || (m != WM_DESTROY && m != WM_NCDESTROY) || depth) return 0;
    depth++;
    SetLastError(5);
    switch (how * 10 + (m == WM_NCDESTROY)) {
    case 0:
    case 11: {
        const BOOL ok = DestroyWindow(h);
        note("(again %d %lu)", ok, GetLastError());
        break;
    }
    case 20: late = make(h, WS_CHILD), note("(child %d %lu)", late != NULL, GetLastError()); break;
    case 30: late = make(h, WS_POPUP), note("(owned %d %lu)", late != NULL, GetLastError()); break;
    case 40: {
        HWND was = SetParent(kid, other_one);
        note("(moved %d %lu)", was == h, GetLastError());
        break;
    }
    case 50: note("(kid %d)", DestroyWindow(kid)); break;
    case 60: {
        const BOOL shown = ShowWindow(h, SW_SHOW);
        note("(show %d, visible %d)", shown, IsWindowVisible(h));
        break;
    }
    case 71: {
        late = make(h, WS_CHILD), note("(child %d %lu)", late != NULL, GetLastError());
        break;
    }
    case 81: {
        const BOOL p = SetPropW(h, L"p", (HANDLE)5);
        note("(prop %d, window %d, text %d, parent %d)", p, IsWindow(h), GetWindowTextLengthW(h), GetParent(h) != NULL);
        break;
    }
    }
    depth--;
    return 0;
}
static void destroy_oddly(void) {
    static const char *const names[] = {"again-in-destroy", "again-in-ncdestroy", "child-in-destroy", "owned-in-destroy", "kid-moved-away",
                                        "kid-first", "shown-in-destroy", "child-in-ncdestroy", "in-ncdestroy"};
    other_one = make(NULL, WS_POPUP);
    act = ends_oddly;
    for (how = 0; how < (int)COUNT(names); how++) {
        // Not mapped: the pictures are not what this is about.
        main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD), late = NULL;
        SetLastError(5);
        const BOOL ok = DestroyWindow(main_one);
        note(" -> %d error %lu, main %d kid %d late %d", ok, GetLastError(), IsWindow(main_one), IsWindow(kid), IsWindow(late));
        told(names[how]);
    }
}

// ------------------------------------------------------------ message numbers

static int tells(HWND h UNUSED, UINT m, WPARAM wp, LPARAM lp UNUSED, LRESULT *r) {
    if (wp != 1234) return 0;
    note(" got %x", m);
    *r = 9;
    return 1;
}
static HWND of_thread;
static HANDLE thread_ready;
static DWORD WINAPI window_thread(void *style) {
    of_thread = make(NULL, (DWORD)(ULONG_PTR)style);
    SetEvent(thread_ready);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    return 0;
}
static HANDLE with_thread(DWORD style) {
    thread_ready = event();
    HANDLE t = start(window_thread, (void *)(ULONG_PTR)style);
    WaitForSingleObject(thread_ready, 5000);
    return t;
}
static void numbers(void) {
    static const UINT all[] = {0xFFFF, 0x10000, 0x10400, 0x1FFFF, 0x20000, 0x7FFF000C, 0x7FFF000E, 0x80000400, 0xFFFFFFFF};
    act = tells;
    main_one = make(NULL, WS_POPUP), with_thread(WS_POPUP);
    for (size_t i = 0; i < COUNT(all); i++)
        for (int far_away = 0; far_away < 2; far_away++) {
            HWND h = far_away ? of_thread : main_one;
            const UINT m = all[i];
            printf("%x %s", m, far_away ? "thread" : "own");
            SetLastError(5);
            LRESULT r = SendMessageW(h, m, 1234, 0);
            note(" send %d/%lu", (int)r, GetLastError()), SetLastError(5);
            BOOL ok = SendNotifyMessageW(h, m, 1234, 0);
            note(" notify %d/%lu", ok, GetLastError()), SetLastError(5);
            DWORD_PTR out = 7;
            ok = SendMessageTimeoutW(h, m, 1234, 0, 0, 1000, &out) != 0;
            note(" timeout %d/%lu/%d", ok, GetLastError(), (int)out), SetLastError(5);
            ok = PostMessageW(h, m, 1234, 0);
            note(" post %d/%lu", ok, GetLastError()), SetLastError(5);
            pump(50);
            told("");
        }
    SetLastError(5);
    BOOL ok = PostThreadMessageW(GetCurrentThreadId(), 0x20400, 0, 0);
    say("post-thread %d/%lu", ok, GetLastError());
    MSG msg;
    ok = PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE);
    say("peek %d %x", ok, ok ? msg.message : 0);
}

// ------------------------------------------------------------ text

static LRESULT text_answer;
static int text_mode;
/// 1: tells a short text and gives a long answer; 2: says what size it gets.
static int text_lies(HWND h UNUSED, UINT m, WPARAM wp, LPARAM lp, LRESULT *r) {
    if (m == WM_GETTEXTLENGTH && text_mode == 1) return *r = 3, 1;
    if (m == WM_GETTEXT && text_mode == 1) {
        note(" size %lld", (long long)wp);
        if (wp) IsWindowUnicode(h) ? (void)wcsncpy((WCHAR *)lp, L"abc", wp < 4 ? wp : 4) : (void)strncpy((char *)lp, "abc", wp < 4 ? wp : 4);
        return *r = text_answer, 1;
    }
    if (m == WM_GETTEXT) note(" size %lld", (long long)wp);
    return 0;
}
static void texts(void) {
    static union {
        char a[4096];
        WCHAR w[2048];
    } b;
    static const WPARAM sizes[] = {0, 1, 3, 5, 100, 0x10000, 0x1000000, 0x10000000, 0x7FFFFFFF, 0x80000000, (WPARAM)-1};
    act = text_lies;
    HWND w = make(NULL, WS_POPUP), a = make_a(NULL, WS_POPUP);
    for (size_t i = 0; i < COUNT(sizes); i++) {
        memset(&b, 'z', sizeof b), *trace = 0;
        LRESULT r = SendMessageA(w, WM_GETTEXT, sizes[i], (LPARAM)b.a);
        note(" -> %lld [%.5s]", (long long)r, b.a), printf("a-of-w %lld", (long long)sizes[i]), told("");
        memset(&b, 0, sizeof b), b.w[0] = 'z';
        r = SendMessageW(a, WM_GETTEXT, sizes[i], (LPARAM)b.w);
        note(" -> %lld [%.5ls]", (long long)r, b.w), printf("w-of-a %lld", (long long)sizes[i]), told("");
    }
    static const int counts[] = {-1, 0x7FFFFFFF, (int)0x80000000, 0x10000000};
    for (size_t i = 0; i < COUNT(counts); i++) {
        memset(&b, 0, sizeof b), b.a[0] = 'z';
        int r = GetWindowTextA(w, b.a, counts[i]);
        note(" -> %d [%.5s]", r, b.a), printf("GetWindowTextA of W %d", counts[i]), told("");
        memset(&b, 0, sizeof b), b.a[0] = 'z';
        r = GetWindowTextA(a, b.a, counts[i]);
        note(" -> %d [%.5s]", r, b.a), printf("GetWindowTextA of A %d", counts[i]), told("");
        memset(&b, 0, sizeof b), b.w[0] = 'z';
        r = GetWindowTextW(a, b.w, counts[i]);
        note(" -> %d [%.5ls]", r, b.w), printf("GetWindowTextW of A %d", counts[i]), told("");
    }
    text_mode = 1;
    static const LRESULT answers[] = {0, 2, 3, 4, 5, 100, 100000, -1, 0x7FFFFFFF};
    for (size_t i = 0; i < COUNT(answers); i++) {
        text_answer = answers[i];
        note(" length %d %d", GetWindowTextLengthW(a), GetWindowTextLengthA(a));
        note(" of w %d %d", GetWindowTextLengthW(w), GetWindowTextLengthA(w));
        memset(&b, 0, sizeof b);
        int r = GetWindowTextW(a, b.w, 10);
        note(" text-w %d [%.5ls]", r, b.w), memset(&b, 0, sizeof b);
        r = GetWindowTextA(w, b.a, 10);
        note(" text-a %d [%.5s]", r, b.a);
        printf("answer %d", (int)answers[i]), told("");
    }
}
static HWND given;
static void peer_texts(void) {
    static const int counts[] = {-1, 0, 1, 2, 3, 6, 7, 100};
    say("length %d %d", GetWindowTextLengthW(given), GetWindowTextLengthA(given));
    for (size_t i = 0; i < COUNT(counts); i++) {
        char a[200];
        WCHAR w[200];
        memset(a, 'z', sizeof a), wmemset(w, 'z', 200), a[199] = 0, w[199] = 0;
        SetLastError(5);
        int r = GetWindowTextA(given, a, counts[i]);
        note(" A %d/%lu [", r, GetLastError());
        for (int k = 0; k < 9; k++) note("%02x", (BYTE)a[k]);
        SetLastError(5), r = GetWindowTextW(given, w, counts[i]);
        note("] W %d/%lu [", r, GetLastError());
        for (int k = 0; k < 9; k++) note("%x ", w[k]);
        printf("count %d", counts[i]), note("]"), told("");
    }
}
static void other_process(void) {
    main_one = make(NULL, WS_OVERLAPPEDWINDOW);
    static const WCHAR *const all[] = {L"abcdef", L"", L"\x20ac\xe4\x3042z"};
    for (int i = 0; i < 3; i++) SetWindowTextW(main_one, all[i]), say("text %d", i), peer("texts", main_one);
}

/// A text that another thread makes longer and shorter.
static char moving[] = "aaaa\0aaaa";
static WCHAR moving_w[] = L"aaaa\0aaaa";
static volatile LONG stop;
static DWORD WINAPI moves(void *unused UNUSED) {
    for (int i = 0; !stop; i++) {
        *(volatile char *)&moving[4] = i & 1 ? 'b' : 0;
        *(volatile WCHAR *)&moving_w[4] = i & 1 ? L'b' : 0;
        for (volatile int k = 0; k < 40; k++) {}
    }
    return 0;
}
static void text_moves(void) {
    main_one = make(HWND_MESSAGE, 0);
    HANDLE t = start(moves, NULL);
    int seen[4][3] = {{0}};
    for (int i = 0; i < 60000; i++)
        for (int k = 0; k < 4; k++) {
            int n;
            HWND h = NULL;
            if (k == 0) SetWindowTextA(main_one, moving), n = GetWindowTextLengthW(main_one);
            else if (k == 1) SetWindowTextW(main_one, moving_w), n = GetWindowTextLengthW(main_one);
            else {
                if (i % 10) continue;
                h = k == 2 ? CreateWindowExA(0, "probe", moving, 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL)
                           : CreateWindowExW(0, L"probe_a", moving_w, 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
                n = GetWindowTextLengthW(h), DestroyWindow(h);
            }
            seen[k][n == 4 ? 0 : n == 9 ? 1 : 2]++;
        }
    stop = 1, WaitForSingleObject(t, 5000);
    static const char *const names[] = {"set-a", "set-w", "create-a", "create-w"};
    for (int k = 0; k < 4; k++) say("%s: 4 %d, 9 %d, another length: %s", names[k], seen[k][0] != 0, seen[k][1] != 0, seen[k][2] ? "yes" : "no");
}

/// The program's WNDCLASSEX changes while it is filled.
static WNDCLASSEXA filled = {.cbSize = sizeof filled};
static DWORD WINAPI scribbles(void *unused UNUSED) {
    while (!stop) *(LPCSTR volatile *)&filled.lpszMenuName = NOWHERE;
    return 0;
}
static void class_filled(void) {
    WNDCLASSW w = {.lpfnWndProc = proc_w, .lpszClassName = L"with menu", .lpszMenuName = L"menu", .hInstance = GetModuleHandleW(NULL)};
    RegisterClassW(&w);
    HANDLE t = start(scribbles, NULL);
    for (int i = 0; i < 200000; i++) GetClassInfoExA(w.hInstance, "with menu", &filled);
    stop = 1, WaitForSingleObject(t, 5000);
    say("class info survived");
}

// ------------------------------------------------------------ events and hooks

static volatile LONG heard;
static DWORD heard_on;
static void CALLBACK hears(HWINEVENTHOOK k UNUSED, DWORD e UNUSED, HWND h UNUSED, LONG o UNUSED, LONG c UNUSED, DWORD t UNUSED, DWORD ms UNUSED) {
    heard_on = GetCurrentThreadId();
    InterlockedIncrement(&heard);
}
static DWORD hook_flags;
static HWINEVENTHOOK hook_of_thread;
static HANDLE hook_set, hook_ends;
static DWORD WINAPI sets_hook(void *unused UNUSED) {
    hook_of_thread = SetWinEventHook(0x4001, 0x4001, hook_flags & WINEVENT_INCONTEXT ? GetModuleHandleW(NULL) : NULL, hears,
                                     GetCurrentProcessId(), 0, hook_flags);
    SetEvent(hook_set);
    while (WaitForSingleObject(hook_ends, 5) != WAIT_OBJECT_0) pump(0);
    return 0;
}
static void hook_of_ended_thread(void) {
    main_one = make(HWND_MESSAGE, 0);
    for (int in = 0; in < 2; in++) {
        hook_flags = in ? WINEVENT_INCONTEXT : WINEVENT_OUTOFCONTEXT, hook_set = event(), hook_ends = event();
        HANDLE t = start(sets_hook, NULL);
        WaitForSingleObject(hook_set, 5000);
        note(" set %d", hook_of_thread != NULL), heard = 0;
        NotifyWinEvent(0x4001, main_one, 1, 0);
        pump(200), note(" heard %ld on-this %d", heard, heard_on == GetCurrentThreadId());
        SetLastError(5);
        BOOL ok = UnhookWinEvent(hook_of_thread);
        note(" unhook-elsewhere %d/%lu", ok, GetLastError());
        // Events that its thread does not get any more.
        const int before = blocks();
        SetEvent(hook_ends), WaitForSingleObject(t, 5000), heard = 0;
        for (int i = 0; i < 50; i++) NotifyWinEvent(0x4001, main_one, 1, 0);
        pump(200), note(" after its end %ld", heard);
        note(" installed %d", IsWinEventHookInstalled(0x4001));
        SetLastError(5), ok = UnhookWinEvent(hook_of_thread);
        note(" unhook-after %d/%lu", ok, GetLastError());
        note(" lost %d", (blocks() - before) / 25);
        told(in ? "in-context" : "out-of-context");
    }
}
static DWORD WINAPI sleeps_with_hook(void *unused UNUSED) {
    hook_of_thread = SetWinEventHook(0x4001, 0x4001, NULL, hears, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
    SetEvent(hook_set);
    WaitForSingleObject(hook_ends, 5000);
    return 0;
}
/// Events that wait for a thread that ends without taking them.
static void events_lost(void) {
    main_one = make(HWND_MESSAGE, 0), hook_set = event(), hook_ends = event();
    for (int round = 0; round < 3; round++) {
        HANDLE t = start(sleeps_with_hook, NULL);
        WaitForSingleObject(hook_set, 5000);
        const int before = blocks();
        for (int i = 0; i < 500; i++) NotifyWinEvent(0x4001, main_one, 1, 0);
        SetEvent(hook_ends), WaitForSingleObject(t, 5000), Sleep(50);
        if (round) say("500 events lost with their thread leave blocks: %s", blocks() - before > 250 ? "yes" : "no");
    }
}

static MSLLHOOKSTRUCT mouse_first, mouse_later;
static volatile LONG slow_calls, quick_calls;
static LRESULT next_answer = 77;
static DWORD took;
static LRESULT CALLBACK slow(int code, WPARAM wp, LPARAM lp) {
    if (code == HC_ACTION && InterlockedIncrement(&slow_calls) == 1) {
        memcpy(&mouse_first, (void *)lp, sizeof mouse_first);
        Sleep(2500);
        memcpy(&mouse_later, (void *)lp, sizeof mouse_later);
    }
    return CallNextHookEx(NULL, code, wp, lp);
}
static __attribute__((noinline)) void use_stack(void) {
    volatile char b[8192];
    for (size_t i = 0; i < sizeof b; i++) b[i] = 0x5A;
}
/// Gives the next hook a structure of its own, which is another one's place afterwards.
static __attribute__((noinline)) LRESULT passes(int code, WPARAM wp, const MSLLHOOKSTRUCT *from) {
    MSLLHOOKSTRUCT mine = *from;
    mine.dwExtraInfo = 4711;
    const DWORD t = GetTickCount();
    LRESULT r = CallNextHookEx(NULL, code, wp, (LPARAM)&mine);
    took = GetTickCount() - t;
    memset(&mine, 0x5A, sizeof mine);
    __asm__ volatile("" : : "r"(&mine) : "memory");
    return r;
}
static LRESULT CALLBACK quick(int code, WPARAM wp, LPARAM lp) {
    if (code != HC_ACTION) return CallNextHookEx(NULL, code, wp, lp);
    const int first = InterlockedIncrement(&quick_calls) == 1;
    LRESULT r = passes(code, wp, (void *)lp);
    if (first) next_answer = r;
    use_stack();
    return r;
}
static DWORD WINAPI slow_thread(void *ready) {
    SetWindowsHookExW(WH_MOUSE_LL, slow, GetModuleHandleW(NULL), 0);
    SetEvent(ready);
    MSG m;
    while (GetMessageW(&m, NULL, 0, 0) > 0) {}
    return 0;
}
static void late_hook(void) {
    HANDLE ready = event();
    start(slow_thread, ready);
    WaitForSingleObject(ready, 5000);
    say("quick set %d", SetWindowsHookExW(WH_MOUSE_LL, quick, GetModuleHandleW(NULL), 0) != NULL);
    main_one = CreateWindowExW(WS_EX_TOPMOST, L"STATIC", L"hooked", WS_OVERLAPPEDWINDOW, 100, 100, 480, 320, NULL, NULL,
                               GetModuleHandleW(NULL), NULL);
    ShowWindow(main_one, SW_SHOWNORMAL), SetForegroundWindow(main_one);
    for (int i = 0; i < 50 && GetForegroundWindow() != main_one; i++) pump(100);
    say("it has the foreground %d", GetForegroundWindow() == main_one);
    pump(300);
    POINT at = {200, 100};
    ClientToScreen(main_one, &at);
    INPUT in = {.type = INPUT_MOUSE, .mi = {.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE}};
    in.mi.dx = MulDiv(at.x, 65536, GetSystemMetrics(SM_CXSCREEN)), in.mi.dy = MulDiv(at.y, 65536, GetSystemMetrics(SM_CYSCREEN));
    for (int i = 0; i < 3; i++) {
        SetLastError(77), in.mi.dx += 100;
        const UINT sent = SendInput(1, &in, sizeof in);
        const DWORD e = GetLastError();
        pump(i ? 300 : 3500);
        say("after input %d (%u/%lu): quick %ld slow %ld", i + 1, sent, e, quick_calls, slow_calls);
    }
    say("the first call: next answered %d, waited a second or more %d", (int)next_answer, took >= 900);
    say("the slow hook got the extra information %d; its structure is the same later: %d", (int)mouse_first.dwExtraInfo,
        !memcmp(&mouse_first, &mouse_later, sizeof mouse_first));
}

static int hook_mode;
static LRESULT CALLBACK on_message(int code, WPARAM wp, LPARAM lp) {
    MSG *m = (MSG *)lp;
    if (hook_mode == 1 && m->message == WM_APP) m->message = WM_QUIT;
    if (hook_mode == 2 && m->message == WM_QUIT) m->message = WM_NULL;
    if (hook_mode == 3 && m->message == WM_APP) m->message = WM_CHAR, m->wParam = 0x20AC;
    return CallNextHookEx(NULL, code, wp, lp);
}
static void message_hook(void) {
    SetWindowsHookExW(WH_GETMESSAGE, on_message, NULL, GetCurrentThreadId());
    for (hook_mode = 1; hook_mode <= 3; hook_mode++)
        for (int k = 0; k < 4; k++) {
            MSG m = {0};
            if (hook_mode == 2) PostQuitMessage(3);
            else PostThreadMessageW(GetCurrentThreadId(), WM_APP, 7, 0);
            BOOL r = k == 0 ? GetMessageW(&m, NULL, 0, 0) : k == 1 ? PeekMessageW(&m, NULL, 0, 0, PM_REMOVE) : k == 2 ? GetMessageA(&m, NULL, 0, 0) : PeekMessageA(&m, NULL, 0, 0, PM_REMOVE);
            say("mode %d call %d: %d, message %x %x", hook_mode, k, r, m.message, (unsigned)m.wParam);
        }
}

// ------------------------------------------------------------ properties and reasons

static int each_mode;
static HWND holder;
static BOOL CALLBACK each_prop(HWND h, LPCWSTR name, HANDLE v) {
    if ((ULONG_PTR)name > 0xFFFF) note(" %ls=%d", name, (int)(ULONG_PTR)v);
    else note(" #%d=%d", (int)(ULONG_PTR)name, (int)(ULONG_PTR)v);
    if (each_mode == 1) RemovePropW(h, L"one"), RemovePropW(h, L"two"), RemovePropW(h, L"three");
    if (each_mode == 2) SetPropW(h, L"late", (HANDLE)9);
    if (each_mode == 3) DestroyWindow(h);
    if (each_mode == 4) SetPropW(h, L"one", (HANDLE)11), SetPropW(h, L"two", (HANDLE)12), SetPropW(h, L"three", (HANDLE)13);
    if (each_mode == 5) return 0;
    return 6;
}
static BOOL CALLBACK each_ex(HWND h, LPWSTR name, HANDLE v, ULONG_PTR p) { return p == 4 && each_prop(h, name, v); }
static void properties(void) {
    static const char *const names[] = {"all", "removed", "added", "destroyed", "changed", "stopped"};
    for (each_mode = 0; each_mode < 6; each_mode++) {
        holder = make(HWND_MESSAGE, 0);
        SetPropW(holder, L"one", (HANDLE)1), SetPropW(holder, L"two", (HANDLE)2), SetPropW(holder, L"three", (HANDLE)3);
        SetLastError(5);
        int r = EnumPropsW(holder, each_prop);
        note(" -> %d/%lu", r, GetLastError()), told(names[each_mode]);
        DestroyWindow(holder);
    }
    each_mode = 0, holder = make(NULL, WS_POPUP);
    BOOL ok = SetWindowContextHelpId(holder, 21);
    note(" help %d", ok), ok = ShutdownBlockReasonCreate(holder, L"reason");
    note(" reason %d", ok);
    int r = EnumPropsExW(holder, each_ex, 4);
    note(" -> %d", r), told("system's own");
    SetPropW(holder, L"one", (HANDLE)1), RemovePropW(holder, L"one");
    r = EnumPropsW(holder, each_prop), note(" -> %d", r), told("none left");
}
static void peer_reason(void) {
    WCHAR b[300];
    DWORD n = 300;
    SetLastError(5);
    BOOL ok = ShutdownBlockReasonQuery(given, b, &n);
    note(" query %d/%lu %lu [%ls]", ok, GetLastError(), n, ok ? b : L""), SetLastError(5);
    ok = ShutdownBlockReasonCreate(given, L"mine"), note(" create %d/%lu", ok, GetLastError()), SetLastError(5);
    ok = ShutdownBlockReasonDestroy(given), note(" destroy %d/%lu", ok, GetLastError());
    note(" help %lu", GetWindowContextHelpId(given));
    HANDLE p = GetPropW(given, L"mine");
    note(" prop %d", (int)(ULONG_PTR)p), SetLastError(5);
    ok = SetPropW(given, L"theirs", (HANDLE)3), note(" set-prop %d/%lu", ok, GetLastError());
    told("from another process");
}
static HWND racing;
static void asks_reason(int r UNUSED) {
    for (int i = 0; i < 200; i++) {
        WCHAR b[300];
        DWORD n = 300;
        if (ShutdownBlockReasonQuery(racing, b, &n) && (n != 201 || b[0] != 'r' || b[199] != 'r' || b[200])) InterlockedIncrement(&heard);
    }
}
static WCHAR long_reason[201];
static DWORD WINAPI makes_reasons(void *unused UNUSED) {
    racing = make(NULL, WS_POPUP);
    while (!stop) ShutdownBlockReasonCreate(racing, long_reason), HeapFree(GetProcessHeap(), 0, memset(HeapAlloc(GetProcessHeap(), 0, 402), 'x', 402)), ShutdownBlockReasonDestroy(racing);
    return 0;
}
static void reasons(void) {
    main_one = make(NULL, WS_POPUP);
    SetPropW(main_one, L"mine", (HANDLE)8), SetWindowContextHelpId(main_one, 21);
    ShutdownBlockReasonCreate(main_one, L"reason");
    peer("reason", main_one);
    for (int i = 0; i < 200; i++) long_reason[i] = 'r';
    HWND m = make(HWND_MESSAGE, 0);
    HWND all[] = {m, NULL, NOWHERE, make(main_one, WS_CHILD)};
    for (int i = 0; i < 4; i++) {
        SetLastError(5);
        BOOL ok = ShutdownBlockReasonCreate(all[i], L"x");
        say("create on %d: %d/%lu", i, ok, GetLastError());
    }
    SetLastError(5);
    BOOL ok = ShutdownBlockReasonCreate(main_one, L"");
    say("empty %d/%lu", ok, GetLastError()), SetLastError(5);
    ok = ShutdownBlockReasonCreate(main_one, NULL), say("null %d/%lu", ok, GetLastError());
    for (int round = 0; round < 2; round++) {
        const int before = blocks();
        for (int i = 0; i < 200; i++) {
            HWND h = make(HWND_MESSAGE, 0);
            if (!ShutdownBlockReasonCreate(h, long_reason)) DestroyWindow(h), h = make(NULL, WS_POPUP), ShutdownBlockReasonCreate(h, long_reason);
            DestroyWindow(h);
        }
        if (round) say("200 windows with a reason leave blocks: %s", blocks() - before > 100 ? "yes" : "no");
    }
    HANDLE t = start(makes_reasons, NULL);
    while (!racing) Sleep(1);
    for (int i = 0; i < 300; i++) asks_reason(0);
    stop = 1, WaitForSingleObject(t, 5000);
    say("a reason read while it goes is another text: %s", heard ? "yes" : "no");
}

// ------------------------------------------------------------ styles from elsewhere

static DWORD style_thread, caller;
static int style_told(HWND h, UINT m, WPARAM wp, LPARAM lp, LRESULT *r UNUSED) {
    if (m != WM_STYLECHANGING && m != WM_STYLECHANGED) return 0;
    STYLESTRUCT *s = (void *)lp;
    style_thread = GetCurrentThreadId();
    note(" %s(%d, %x to %x, %s, in-send %lx)", m == WM_STYLECHANGING ? "changing" : "changed", (int)wp, (unsigned)s->styleOld, (unsigned)s->styleNew,
         style_thread == GetWindowThreadProcessId(h, NULL) ? "its thread" : "another thread", InSendMessageEx(NULL));
    if (change == 1 && m == WM_STYLECHANGING) s->styleNew |= 0x40;
    if (change == 2 && m == WM_STYLECHANGING) DestroyWindow(h);
    if (change == 3 && m == WM_STYLECHANGING) change = 0, SetWindowLongW(h, GWL_STYLE, WS_POPUP | 0x80);
    return 0;
}
static void sets_style(HWND h, const char *what) {
    SetLastError(5);
    LONG r = SetWindowLongW(h, GWL_STYLE, WS_POPUP | 1);
    note(" -> %x/%lu now %x", (unsigned)r, GetLastError(), (unsigned)GetWindowLongW(h, GWL_STYLE)), told(what);
}
static void peer_style(void) {
    sets_style(given, "style from another process");
    SetLastError(5);
    LONG r = SetWindowLongW(given, GWL_EXSTYLE, WS_EX_TOOLWINDOW);
    say("exstyle %x/%lu", (unsigned)r, GetLastError()), SetLastError(5);
    r = SetWindowLongW(given, GWLP_USERDATA, 5), say("userdata %x/%lu", (unsigned)r, GetLastError()), SetLastError(5);
    r = SetWindowLongW(given, GWLP_ID, 5), say("id %x/%lu", (unsigned)r, GetLastError()), SetLastError(5);
    LONG_PTR p = SetWindowLongPtrW(given, GWLP_WNDPROC, (LONG_PTR)proc_w);
    say("procedure %d/%lu", p != 0, GetLastError()), SetLastError(5);
    r = GetWindowLongW(given, GWL_STYLE), say("read %x/%lu", (unsigned)r, GetLastError()), SetLastError(5);
    p = GetWindowLongPtrW(given, GWLP_WNDPROC), say("read procedure %d/%lu", p != 0, GetLastError());
}
static void styles(void) {
    act = style_told;
    main_one = make(NULL, WS_POPUP), with_thread(WS_POPUP), caller = GetCurrentThreadId();
    sets_style(main_one, "own");
    sets_style(of_thread, "of another thread");
    change = 1, sets_style(main_one, "altered");
    change = 3, sets_style(main_one, "set again meanwhile");
    change = 2, sets_style(main_one, "destroyed meanwhile"), change = 0;
    SetLastError(5);
    LONG_PTR p = SetWindowLongPtrW(of_thread, GWLP_WNDPROC, (LONG_PTR)proc_w);
    say("procedure of another thread's window: %d/%lu", p != 0, GetLastError()), SetLastError(5);
    LONG r = SetWindowLongW(of_thread, GWLP_USERDATA, 5);
    say("userdata of another thread's window: %d/%lu", (int)r, GetLastError()), SetLastError(5);
    UINT_PTR t = SetTimer(of_thread, 5, 1000, NULL);
    say("timer of another thread's window: %d/%lu", t != 0, GetLastError()), SetLastError(5);
    BOOL ok = KillTimer(of_thread, 5);
    say("killed %d/%lu", ok, GetLastError());
    main_one = make(NULL, WS_POPUP);
    peer("style", main_one), told("heard here"), pump(100);
}

// ------------------------------------------------------------ enabled, painted

static int enables(HWND h, UINT m, WPARAM wp, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (m == WM_ENABLE) note(" enable(%d)", (int)wp);
    if (m == WM_CANCELMODE) {
        note(" cancel");
        const int was = change;
        change = 0;
        if (was == 1) note("[%d]", EnableWindow(h, FALSE));
        if (was == 2) note("[%d]", EnableWindow(h, TRUE));
        if (was == 3) DestroyWindow(h);
    }
    if (m == WM_ENABLE && change == 4) change = 0, DestroyWindow(h);
    return 0;
}
static void enabling(void) {
    act = enables;
    for (int disabled = 0; disabled < 2; disabled++)
        for (int to = 0; to < 2; to++)
            for (int c = 0; c < 5; c++) {
                HWND h = make(NULL, WS_POPUP | (disabled ? WS_DISABLED : 0));
                change = c, SetLastError(5);
                BOOL ok = EnableWindow(h, to);
                note(" -> %d/%lu enabled %d", ok, GetLastError(), IsWindowEnabled(h));
                printf("%s, EnableWindow(%d), %d", disabled ? "disabled" : "enabled", to, c), told("");
                DestroyWindow(h);
            }
}
static HDC painted;
static int paints(HWND h, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (m == when && !dying) dying = 1, note(" [%x: destroyed %d]", m, DestroyWindow(h)), SetLastError(77);
    return 0;
}
static void painting(void) {
    static const UINT all[] = {0, WM_ERASEBKGND, WM_NCPAINT};
    for (size_t i = 0; i < COUNT(all); i++) {
        act = NULL, main_one = make(NULL, WS_OVERLAPPEDWINDOW | WS_VISIBLE), pump(100);
        RedrawWindow(main_one, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME);
        act = paints, when = all[i], dying = 0;
        PAINTSTRUCT ps;
        memset(&ps, 0, sizeof ps), SetLastError(5);
        painted = BeginPaint(main_one, &ps);
        note(" -> %d/%lu in-ps %d type %lu erase %d", painted != NULL, GetLastError(), ps.hdc == painted, GetObjectType(painted), ps.fErase), SetLastError(5);
        BOOL ok = EndPaint(main_one, &ps);
        note(" end %d/%lu", ok, GetLastError());
        printf("%x", all[i]), told(" in BeginPaint");
        DestroyWindow(main_one);
        act = NULL, main_one = make(NULL, WS_OVERLAPPEDWINDOW | WS_VISIBLE), pump(100);
        act = paints, dying = 0, SetLastError(5);
        ok = RedrawWindow(main_one, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_UPDATENOW);
        note(" -> %d/%lu there %d", ok, GetLastError(), IsWindow(main_one)), printf("%x", all[i]), told(" in RedrawWindow");
        DestroyWindow(main_one);
    }
}

// ------------------------------------------------------------ an exception that the program catches

static int throws(HWND h UNUSED, UINT m, WPARAM wp UNUSED, LPARAM lp UNUSED, LRESULT *r UNUSED) {
    if (m == when) crash();
    return 0;
}
static HWND thrower, thrower_a;
static BOOL CALLBACK each_throws(HWND h UNUSED, LPARAM p UNUSED) { return crash(), TRUE; }
static BOOL CALLBACK prop_throws(HWND h UNUSED, LPCWSTR n UNUSED, HANDLE v UNUSED) { return crash(), TRUE; }
static void t_send(void) { SendMessageW(thrower, WM_APP, 0, 0); }
static void t_call(void) { CallWindowProcW(proc_w, thrower, WM_APP, 0, 0); }
static void t_settext(void) { SendMessageA(thrower, WM_SETTEXT, 0, (LPARAM) "a text"); }
static void t_gettext(void) {
    WCHAR b[50];
    SendMessageW(thrower_a, WM_GETTEXT, 50, (LPARAM)b);
}
static void t_windows(void) { EnumWindows(each_throws, 0); }
static void t_children(void) { EnumChildWindows(main_one, each_throws, 0); }
static void t_thread(void) { EnumThreadWindows(GetCurrentThreadId(), each_throws, 0); }
static void t_props(void) { EnumPropsW(main_one, prop_throws); }
static void t_props_a(void) { EnumPropsA(main_one, (PROPENUMPROCA)(void *)prop_throws); }
static void b_settext(void) { SendMessageA(thrower, WM_SETTEXT, 0, (LPARAM)closed()); }
static void b_title(void) { CreateWindowExA(0, "probe", closed(), 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL); }
static void b_gettext(void) { SendMessageA(thrower, WM_GETTEXT, 50, (LPARAM)closed()); }
static void b_class(void) { GetClassNameA(thrower, closed(), 50); }
static void b_find(void) { FindWindowA("probe", closed()); }
static void b_register(void) {
    WNDCLASSA a = {.lpfnWndProc = proc_a, .lpszClassName = "another", .lpszMenuName = closed()};
    RegisterClassA(&a);
}
static void b_menu(void) { SetClassLongPtrA(thrower, GCLP_MENUNAME, (LONG_PTR)closed()); }
static void b_reason(void) { ShutdownBlockReasonQuery(thrower, closed(), &(DWORD){300}); }
static void b_prop(void) { GetPropA(thrower, closed()); }
static void b_pid(void) { GetWindowThreadProcessId(thrower, NOWHERE); }
static void exceptions(void) {
    static const struct {
        const char *name;
        void (*f)(void);
        UINT when;
    } all[] = {{"send", t_send, WM_APP}, {"CallWindowProc", t_call, WM_APP}, {"settext", t_settext, WM_SETTEXT}, {"gettext", t_gettext, WM_GETTEXT},
               {"EnumWindows", t_windows, 0}, {"EnumChildWindows", t_children, 0}, {"EnumThreadWindows", t_thread, 0}, {"EnumProps", t_props, 0},
               {"EnumPropsA", t_props_a, 0}, {"bad settext", b_settext, 0}, {"bad title", b_title, 0}, {"bad gettext", b_gettext, 0},
               {"bad class name", b_class, 0}, {"bad find", b_find, 0}, {"bad register", b_register, 0}, {"bad menu name", b_menu, 0},
               {"bad reason", b_reason, 0}, {"bad property", b_prop, 0}, {"bad process id", b_pid, 0}};
    act = throws, when = 0;
    main_one = make(NULL, WS_POPUP), kid = make(main_one, WS_CHILD);
    SetPropW(main_one, L"one", (HANDLE)1);
    const DPI_AWARENESS_CONTEXT was = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    thrower = make(NULL, WS_POPUP), thrower_a = make_a(NULL, WS_POPUP);
    ShutdownBlockReasonCreate(thrower, L"reason");
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    const DPI_AWARENESS_CONTEXT mine = GetThreadDpiAwarenessContext();
    for (size_t i = 0; i < COUNT(all); i++) {
        DWORD code = 0;
        when = all[i].when;
        for (int k = 0; k < 10; k++) code = raised(all[i].f);
        const int same = AreDpiAwarenessContextsEqual(mine, GetThreadDpiAwarenessContext());
        SetThreadDpiAwarenessContext(mine);
        const int before = blocks();
        for (int k = 0; k < 100; k++) raised(all[i].f), SetThreadDpiAwarenessContext(mine);
        const int lost = blocks() - before;
        say("%s: %08lx, the DPI context stays: %d, blocks lost: %s", all[i].name, (unsigned long)code, same, lost > 50 ? "yes" : "no");
    }
    SetThreadDpiAwarenessContext(was);
}

// ------------------------------------------------------------ lists of windows

static HWND row[4];
static BOOL CALLBACK each_kid(HWND h, LPARAM p) {
    int i = 0;
    while (i < 4 && row[i] != h) i++;
    note(" %d%s", i, IsWindow(h) ? "" : "(gone)");
    // From the top: the last one made is at the bottom.
    if (p == 1 && !depth++) DestroyWindow(row[2]);
    if (p == 2 && !depth++) SetParent(row[2], other_one);
    if (p == 3 && !depth++) note("[new]"), make(main_one, WS_CHILD);
    if (p == 4) return SetLastError(1234), FALSE;
    if (p == 5 && !depth++) DestroyWindow(main_one);
    return TRUE;
}
static void lists(void) {
    other_one = make(NULL, WS_POPUP);
    for (int p = 0; p < 6; p++) {
        main_one = make(NULL, WS_POPUP), depth = 0;
        for (int i = 0; i < 4; i++) row[i] = make(main_one, WS_CHILD);
        SetLastError(5);
        BOOL ok = EnumChildWindows(main_one, each_kid, p);
        note(" -> %d/%lu", ok, GetLastError()), printf("children %d", p), told("");
    }
    SetLastError(5);
    BOOL ok = EnumChildWindows(NOWHERE, each_kid, 0);
    note(" -> %d/%lu", ok, GetLastError()), told("of no window"), SetLastError(5);
    ok = EnumThreadWindows(3, each_kid, 0), note(" -> %d/%lu", ok, GetLastError()), told("of no thread");
    SetLastError(5), ok = EnumWindows(each_kid, 4);
    note(" -> %d/%lu", ok, GetLastError()), *strchr(trace, '-') = 0, told("windows, stopped");
}
static void waits(void) {
    static HANDLE h[70];
    static const DWORD all[] = {0, 1, 62, 63, 64, 65, 0x7FFFFFFF, 0xFFFFFFFF};
    for (int i = 0; i < 70; i++) h[i] = event();
    MSG m;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    for (size_t i = 0; i < COUNT(all); i++)
        for (int k = 0; k < 2; k++) {
            SetLastError(5);
            DWORD r = k ? MsgWaitForMultipleObjects(all[i], h, FALSE, 0, QS_ALLINPUT) : MsgWaitForMultipleObjectsEx(all[i], h, 0, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            say("%lu, %d: %lu/%lu", all[i], k, r, r == WAIT_FAILED ? GetLastError() : 0);
        }
    SetEvent(h[3]);
    say("the fourth: %lu", MsgWaitForMultipleObjects(5, h, FALSE, 0, QS_ALLINPUT));
    PostThreadMessageW(GetCurrentThreadId(), WM_APP, 0, 0);
    say("a message: %lu", MsgWaitForMultipleObjects(5, h, FALSE, 0, QS_ALLINPUT));
}

static const Part parts[] = {
    {"create-and-go", create_and_go, 0}, {"create-changed", create_changed, 0}, {"create-refused", create_refused, 0},
    {"destroy-oddly", destroy_oddly, 0}, {"numbers", numbers, 0},               {"texts", texts, 0},
    {"other-process", other_process, 0}, {"text-moves", text_moves, 0},         {"class-filled", class_filled, 0},
    {"ended-thread", hook_of_ended_thread, 0}, {"events-lost", events_lost, 0}, {"late-hook", late_hook, 0},
    {"message-hook", message_hook, 0},   {"properties", properties, 0},         {"reasons", reasons, 0},
    {"styles", styles, 0},               {"enabling", enabling, 0},             {"painting", painting, 0},
    {"exceptions", exceptions, 0},       {"lists", lists, 0},                   {"waits", waits, 0},
};
int main(int argc, char **argv) {
    classes();
    if (argc == 4 && !strcmp(argv[1], "peer")) {
        given = (HWND)(LONG_PTR)(LONG)strtoul(argv[3], NULL, 10);
        !strcmp(argv[2], "texts") ? peer_texts() : !strcmp(argv[2], "style") ? peer_style() : peer_reason();
        return 0;
    }
    run_parts(parts, COUNT(parts), argc, argv);
    return 0;
}
