// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 04 follow-up (D344): an observation-only probe of window state
// and text on native Windows: IsWindow, IsWindowVisible, EnableWindow and
// IsWindowEnabled (with the messages they send), GetWindowThreadProcessId,
// window text (CreateWindowEx's name through WM_NCCREATE, DefWindowProc's
// WM_SETTEXT, WM_GETTEXT and WM_GETTEXTLENGTH, SetWindowTextW and
// GetWindowTextW, their truncation and A/W conversion), GetParent and
// SetParent, and SetClassLongW/SetClassLongPtrW. No verdict and no golden:
// every line is "observe <name> <value...>" and the program exits 0.
// Handles print as relations ("same", "zero", "other", "desktop"), never
// as values. Every user32 function is resolved at run time, so the probe
// also runs where one is missing ("observe missing <name>").
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// iswindow, visible, enable, thread, text, textaw, parent, classlong.

#include "m9probe.h"

static HMODULE user32_;
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))

#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define RegisterClassExA(...) UF(RegisterClassExA)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define CreateWindowExA(...) UF(CreateWindowExA)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define ShowWindow(...) UF(ShowWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define DefWindowProcA(...) UF(DefWindowProcA)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define SendMessageW(...) UF(SendMessageW)(__VA_ARGS__)
#define SendMessageA(...) UF(SendMessageA)(__VA_ARGS__)
#define GetWindowLongW(...) UF(GetWindowLongW)(__VA_ARGS__)
#define SetWindowLongW(...) UF(SetWindowLongW)(__VA_ARGS__)
#define GetDesktopWindow(...) UF(GetDesktopWindow)(__VA_ARGS__)
#define IsWindow(...) UF(IsWindow)(__VA_ARGS__)
#define IsWindowVisible(...) UF(IsWindowVisible)(__VA_ARGS__)
#define IsWindowEnabled(...) UF(IsWindowEnabled)(__VA_ARGS__)
#define EnableWindow(...) UF(EnableWindow)(__VA_ARGS__)
#define GetWindowThreadProcessId(...) UF(GetWindowThreadProcessId)(__VA_ARGS__)
#define GetWindowTextW(...) UF(GetWindowTextW)(__VA_ARGS__)
#define GetWindowTextA(...) UF(GetWindowTextA)(__VA_ARGS__)
#define SetWindowTextW(...) UF(SetWindowTextW)(__VA_ARGS__)
#define SetWindowTextA(...) UF(SetWindowTextA)(__VA_ARGS__)
#define GetWindowTextLengthW(...) UF(GetWindowTextLengthW)(__VA_ARGS__)
#define GetWindowTextLengthA(...) UF(GetWindowTextLengthA)(__VA_ARGS__)
#define GetParent(...) UF(GetParent)(__VA_ARGS__)
#define SetParent(...) UF(SetParent)(__VA_ARGS__)
#define GetAncestor(...) UF(GetAncestor)(__VA_ARGS__)
#define GetClassLongW(...) UF(GetClassLongW)(__VA_ARGS__)
#define GetClassLongPtrW(...) UF(GetClassLongPtrW)(__VA_ARGS__)
#define GetClassLongPtrA(...) UF(GetClassLongPtrA)(__VA_ARGS__)
#define SetClassLongW(...) UF(SetClassLongW)(__VA_ARGS__)
#define SetClassLongPtrW(...) UF(SetClassLongPtrW)(__VA_ARGS__)
#define SetClassLongPtrA(...) UF(SetClassLongPtrA)(__VA_ARGS__)
#define GetWindowLongPtrW(...) UF(GetWindowLongPtrW)(__VA_ARGS__)
#define CallWindowProcW(...) UF(CallWindowProcW)(__VA_ARGS__)

static HINSTANCE inst;
static HWND desk;

/// A window relation: "zero", "desktop", "same" (== b) or "other".
static const char *wrel(HWND a, HWND b) {
    return a == 0 ? "zero" : a == desk ? "desktop" : a == b ? "same" : "other";
}

static void obs_w(const char *a, const char *b, HWND h, HWND want) {
    DWORD e = GetLastError();
    head(a, b);
    out(wrel(h, want));
    out(" ");
    dec(e);
    out("\n");
}

/// A window relation and the error, last error 0 before.
#define RW(a, b, expr, want)                                                                                           \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        HWND h_ = (HWND)(expr);                                                                                        \
        obs_w(a, b, h_, want);                                                                                         \
    } while (0)

// ------------------------------------------------------------ procedures

static int tracing;
static void *text_buf; // the caller's buffer, to compare WM_GETTEXT's lParam
static const void *set_buf;
static LRESULT setText_result = -1; // >=0: answer WM_SETTEXT so, without DefWindowProc

/// The trace's line; tracing stops.
static void otr(const char *a, const char *b) {
    tracing = 0;
    obs_trace(a, b);
}

static void trace_msg(UINT m, WPARAM wp, LPARAM lp) {
    if (!tracing)
        return;
    switch (m) {
    case WM_GETTEXT:
        tr(lp == (LPARAM)text_buf ? "gettext-same" : "gettext-other");
        trv("gettext-wp", 1, (long long)wp, 0, 0);
        break;
    case WM_SETTEXT:
        tr(lp == 0 ? "settext-null" : lp == (LPARAM)set_buf ? "settext-same" : "settext-other");
        break;
    case WM_GETTEXTLENGTH:
        tr("gettextlength");
        break;
    default:
        trv(numx(m), 1, (long long)wp, 0, 0);
    }
}

static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    trace_msg(m, wp, lp);
    if (m == WM_SETTEXT && setText_result >= 0)
        return setText_result;
    return DefWindowProcW(h, m, wp, lp);
}

/// WM_NCCREATE answered TRUE without DefWindowProc.
static LRESULT CALLBACK proc_nonc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_NCCREATE)
        return TRUE;
    return DefWindowProcW(h, m, wp, lp);
}

static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    trace_msg(m, wp, lp);
    return DefWindowProcA(h, m, wp, lp);
}

static LRESULT CALLBACK proc_alt(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (tracing && m == WM_USER + 7)
        tr("alt-proc");
    return DefWindowProcW(h, m, wp, lp);
}

static ATOM reg(const WCHAR *name, WNDPROC p, int cls_extra, int wnd_extra) {
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = p;
    wc.hInstance = inst;
    wc.lpszClassName = name;
    wc.cbClsExtra = cls_extra;
    wc.cbWndExtra = wnd_extra;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    return RegisterClassExW(&wc);
}

static HWND mkw(const WCHAR *cls, const WCHAR *title, DWORD style) {
    return CreateWindowExW(0, cls, title, style, 10, 10, 200, 150, 0, 0, inst, 0);
}

static void pump(void) {
    MSG msg;
    while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE))
        DispatchMessageW(&msg);
}

// ------------------------------------------------------------ another thread's window

static HWND other_hwnd;
static DWORD other_tid;
static HANDLE other_ready, other_quit;

static DWORD WINAPI other_thread(void *p) {
    (void)p;
    other_tid = GetCurrentThreadId();
    other_hwnd = mkw(L"M9WsW", L"Other", WS_OVERLAPPEDWINDOW);
    SetEvent(other_ready);
    // Serve sent messages until told to quit.
    for (;;) {
        DWORD w = UF(MsgWaitForMultipleObjects)(1, &other_quit, FALSE, INFINITE, QS_ALLINPUT);
        pump();
        if (w == WAIT_OBJECT_0)
            break;
    }
    DestroyWindow(other_hwnd);
    return 0;
}

static HANDLE start_other(void) {
    other_ready = CreateEventW(0, TRUE, FALSE, 0);
    other_quit = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, other_thread, 0, 0, 0);
    WaitForSingleObject(other_ready, 10000);
    return t;
}

static void stop_other(HANDLE t) {
    SetEvent(other_quit);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    CloseHandle(other_ready);
    CloseHandle(other_quit);
    other_hwnd = 0;
}

// ------------------------------------------------------------ families

static void family_iswindow(void) {
    HWND h = mkw(L"M9WsW", L"Probe", WS_OVERLAPPEDWINDOW);
    obs_w("create", "", h, 0);
    RK("iswindow-live", "", IsWindow(h));
    RK("iswindow-null", "", IsWindow(0));
    RK("iswindow-desktop", "", IsWindow(desk));
    RK("iswindow-one", "", IsWindow((HWND)1));
    RK("iswindow-garbage", "", IsWindow((HWND)0x12345678));
    RK("iswindow-minus-one", "", IsWindow((HWND)(LONG_PTR)-1));
    unsigned long long v = (unsigned long long)h;
    // Windows' handles: the low word is the index, the next the uniqueness.
    RK("iswindow-low32", "", IsWindow((HWND)(v & 0xFFFFFFFFull)));
    RK("iswindow-low16", "", IsWindow((HWND)(v & 0xFFFFull)));
    RK("iswindow-low16-ffff", "", IsWindow((HWND)((v & 0xFFFFull) | 0xFFFF0000ull)));
    RK("iswindow-high-bits", "", IsWindow((HWND)(v | 0xFFFFFFFF00000000ull)));
    RK("iswindow-wrong-uniq", "", IsWindow((HWND)(v ^ 0x10000ull)));
    obs("handle-upper32-zero", "", (v >> 32) == 0);
    obs("handle-upper32-ffffffff", "", (v >> 32) == 0xFFFFFFFF);
    // GetWindowLong with the truncated forms.
    RK("getlong-low16", "", GetWindowLongW((HWND)(v & 0xFFFFull), GWL_STYLE) != 0);
    RK("getlong-low32", "", GetWindowLongW((HWND)(v & 0xFFFFFFFFull), GWL_STYLE) != 0);
    HANDLE t = start_other();
    RK("iswindow-other-thread", "", IsWindow(other_hwnd));
    stop_other(t);
    RK("destroy", "", DestroyWindow(h));
    RK("iswindow-destroyed", "", IsWindow(h));
    HWND h2 = mkw(L"M9WsW", L"Probe", WS_OVERLAPPEDWINDOW);
    obs("reused-same-value", "", h2 == h);
    obs("reused-same-low16", "", ((unsigned long long)h2 & 0xFFFF) == (v & 0xFFFF));
    RK("iswindow-stale-after-reuse", "", IsWindow(h));
    DestroyWindow(h2);
}

static void family_visible(void) {
    HWND h = mkw(L"M9WsW", L"Probe", WS_OVERLAPPEDWINDOW);
    RK("visible-new", "", IsWindowVisible(h));
    ShowWindow(h, SW_SHOWNOACTIVATE);
    RK("visible-shown", "", IsWindowVisible(h));
    obs_hex("visible-shown-style", "", GetWindowLongW(h, GWL_STYLE) & WS_VISIBLE);
    ShowWindow(h, SW_HIDE);
    RK("visible-hidden", "", IsWindowVisible(h));
    SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) | WS_VISIBLE);
    RK("visible-style-set", "", IsWindowVisible(h));
    SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) & ~WS_VISIBLE);
    RK("visible-style-cleared", "", IsWindowVisible(h));
    HWND v = mkw(L"M9WsW", L"Probe", WS_OVERLAPPEDWINDOW | WS_VISIBLE);
    RK("visible-created-visible", "", IsWindowVisible(v));
    RK("visible-null", "", IsWindowVisible(0));
    RK("visible-garbage", "", IsWindowVisible((HWND)0x12345678));
    RK("visible-desktop", "", IsWindowVisible(desk));
    DestroyWindow(v);
    DestroyWindow(h);
    RK("visible-destroyed", "", IsWindowVisible(h));
}

static void family_enable(void) {
    HWND h = mkw(L"M9WsW", L"Probe", WS_OVERLAPPEDWINDOW);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    pump();
    RK("enabled-new", "", IsWindowEnabled(h));
    tracing = 1;
    RK("enable-false", "", EnableWindow(h, FALSE));
    tracing = 0;
    otr("enable-false-trace", "");
    obs_hex("enable-false-style", "", GetWindowLongW(h, GWL_STYLE) & WS_DISABLED);
    RK("enabled-after-false", "", IsWindowEnabled(h));
    tracing = 1;
    RK("enable-false-again", "", EnableWindow(h, FALSE));
    tracing = 0;
    otr("enable-false-again-trace", "");
    tracing = 1;
    RK("enable-true", "", EnableWindow(h, TRUE));
    tracing = 0;
    otr("enable-true-trace", "");
    tracing = 1;
    RK("enable-true-again", "", EnableWindow(h, TRUE));
    tracing = 0;
    otr("enable-true-again-trace", "");
    tracing = 1;
    RK("enable-two", "", EnableWindow(h, 2));
    tracing = 0;
    otr("enable-two-trace", "");
    RK("enabled-after-two", "", IsWindowEnabled(h));
    SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) | WS_DISABLED);
    RK("enabled-style-disabled", "", IsWindowEnabled(h));
    SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) & ~WS_DISABLED);
    RK("enabled-style-enabled", "", IsWindowEnabled(h));
    // A hidden window.
    ShowWindow(h, SW_HIDE);
    tracing = 1;
    RK("enable-hidden-false", "", EnableWindow(h, FALSE));
    tracing = 0;
    otr("enable-hidden-false-trace", "");
    EnableWindow(h, TRUE);
    RK("enable-null", "", EnableWindow(0, FALSE));
    RK("enable-garbage", "", EnableWindow((HWND)0x12345678, FALSE));
    RK("enabled-null", "", IsWindowEnabled(0));
    RK("enabled-garbage", "", IsWindowEnabled((HWND)0x12345678));
    RK("enabled-desktop", "", IsWindowEnabled(desk));
    // Another thread's window: WM_ENABLE is sent there.
    HANDLE t = start_other();
    RK("enable-other-false", "", EnableWindow(other_hwnd, FALSE));
    RK("enabled-other", "", IsWindowEnabled(other_hwnd));
    RK("enable-other-true", "", EnableWindow(other_hwnd, TRUE));
    stop_other(t);
    DestroyWindow(h);
    RK("enabled-destroyed", "", IsWindowEnabled(h));
    RK("enable-destroyed", "", EnableWindow(h, TRUE));
}

static void family_wthread(void) {
    HWND h = mkw(L"M9WsW", L"Probe", WS_OVERLAPPEDWINDOW);
    DWORD pid = 0xdead;
    SetLastError(12345);
    DWORD tid = GetWindowThreadProcessId(h, &pid);
    DWORD e = GetLastError();
    head("thread-own", "");
    out(rel(tid, GetCurrentThreadId()));
    out(" ");
    out(rel(pid, GetCurrentProcessId()));
    out(" ");
    dec(e);
    out("\n");
    SetLastError(12345);
    tid = GetWindowThreadProcessId(h, 0);
    e = GetLastError();
    head("thread-own-null-pid", "");
    out(rel(tid, GetCurrentThreadId()));
    out(" ");
    dec(e);
    out("\n");
    HANDLE t = start_other();
    pid = 0xdead;
    SetLastError(12345);
    tid = GetWindowThreadProcessId(other_hwnd, &pid);
    e = GetLastError();
    head("thread-other", "");
    out(rel(tid, other_tid));
    out(" ");
    out(rel(pid, GetCurrentProcessId()));
    out(" ");
    dec(e);
    out("\n");
    stop_other(t);
    const HWND bad[3] = {0, (HWND)0x12345678, h};
    const char *names[3] = {"null", "garbage", "destroyed"};
    DestroyWindow(h);
    for (int i = 0; i < 3; i++) {
        pid = 0xdead;
        SetLastError(12345);
        tid = GetWindowThreadProcessId(bad[i], &pid);
        e = GetLastError();
        head("thread-bad", names[i]);
        dec(tid);
        out(" ");
        out(pid == 0xdead ? "pid-unchanged" : pid == 0 ? "pid-zero" : "pid-other");
        out(" ");
        dec(e);
        out("\n");
    }
    pid = 0xdead;
    SetLastError(12345);
    tid = GetWindowThreadProcessId(desk, &pid);
    e = GetLastError();
    head("thread-desktop", "");
    out(rel(tid, GetCurrentThreadId()));
    out(" ");
    out(rel(pid, GetCurrentProcessId()));
    out(" ");
    dec(e);
    out("\n");
}

static WCHAR tb[600];
static char ab[600];

/// GetWindowTextW into `tb` of `n` units: "<result> <error> <text>".
static void get_text(const char *name, HWND h, int n) {
    fill(tb, sizeof tb, 0x55);
    text_buf = tb;
    SetLastError(12345);
    int r = GetWindowTextW(h, tb, n);
    DWORD e = GetLastError();
    head("text-get", name);
    dec(r);
    out(" ");
    dec(e);
    out(" ");
    if (n <= 0 || n > 600) {
        out(tb[0] == 0x5555 ? "untouched" : "written");
        if (tb[0] != 0x5555) {
            unsigned k = 0;
            while (k < 600 && tb[k])
                k++;
            out(" ");
            put_name(tb, k < 600 ? k : 0);
        }
    } else {
        // The units up to the first NUL among the n, or all n.
        unsigned k = 0;
        while (k < (unsigned)n && tb[k] != 0)
            k++;
        put_name(tb, k);
        out(k < (unsigned)n ? " nul" : " unterminated");
        if (k == (unsigned)n || k + 1 < (unsigned)n) {
            out(" next=");
            hex(k + 1 < 600 ? tb[k + 1] : 0);
        }
    }
    out("\n");
}

static void family_text(void) {
    HWND h = mkw(L"M9WsW", L"Hello", WS_OVERLAPPEDWINDOW);
    get_text("created", h, 64);
    RK("text-length-created", "", GetWindowTextLengthW(h));
    tracing = 1;
    get_text("traced", h, 64);
    otr("text-get-trace", "");
    tracing = 1;
    RK("text-length-traced", "", GetWindowTextLengthW(h));
    otr("text-length-trace", "");
    get_text("count0", h, 0);
    get_text("count1", h, 1);
    get_text("count3", h, 3);
    get_text("count5", h, 5);
    get_text("count6", h, 6);
    get_text("count-negative", h, -1);
    RK("text-get-null-buf-zero", "", GetWindowTextW(h, 0, 0));
    // DefWindowProc directly.
    fill(tb, sizeof tb, 0x55);
    RK("text-def-gettext0", "", DefWindowProcW(h, WM_GETTEXT, 0, (LPARAM)tb));
    obs("text-def-gettext0-untouched", "", tb[0] == 0x5555);
    fill(tb, sizeof tb, 0x55);
    RK("text-def-gettext1", "", DefWindowProcW(h, WM_GETTEXT, 1, (LPARAM)tb));
    obs_hex("text-def-gettext1-unit0", "", tb[0]);
    fill(tb, sizeof tb, 0x55);
    RK("text-def-gettext3", "", DefWindowProcW(h, WM_GETTEXT, 3, (LPARAM)tb));
    obs_name("text-def-gettext3-text", "", tb, wlen(tb) < 600 ? wlen(tb) : 0);
    obs_hex("text-def-gettext3-unit3", "", tb[3]);
    RK("text-def-length", "", DefWindowProcW(h, WM_GETTEXTLENGTH, 0, 0));
    RK("text-def-settext", "", DefWindowProcW(h, WM_SETTEXT, 0, (LPARAM)L"Def"));
    get_text("after-def-settext", h, 64);
    RK("text-def-settext-null", "", DefWindowProcW(h, WM_SETTEXT, 0, 0));
    get_text("after-def-settext-null", h, 64);
    RK("text-def-length-empty", "", DefWindowProcW(h, WM_GETTEXTLENGTH, 0, 0));
    // SetWindowTextW sends WM_SETTEXT.
    static const WCHAR world[] = L"World";
    set_buf = world;
    tracing = 1;
    RK("text-set", "", SetWindowTextW(h, world));
    otr("text-set-trace", "");
    get_text("after-set", h, 64);
    tracing = 1;
    RK("text-set-null", "", SetWindowTextW(h, 0));
    otr("text-set-null-trace", "");
    get_text("after-set-null", h, 64);
    RK("text-set-empty", "", SetWindowTextW(h, L""));
    get_text("after-set-empty", h, 64);
    // A procedure that answers WM_SETTEXT itself.
    SetWindowTextW(h, L"Kept");
    setText_result = 0;
    RK("text-set-proc-zero", "", SetWindowTextW(h, L"Lost"));
    get_text("after-set-proc-zero", h, 64);
    setText_result = 7;
    RK("text-set-proc-seven", "", SetWindowTextW(h, L"Lost"));
    get_text("after-set-proc-seven", h, 64);
    setText_result = -1;
    // Long text.
    for (int i = 0; i < 300; i++)
        tb[i] = (WCHAR)('a' + i % 26);
    tb[300] = 0;
    RK("text-set-300", "", SetWindowTextW(h, tb));
    RK("text-length-300", "", GetWindowTextLengthW(h));
    fill(tb, sizeof tb, 0x55);
    SetLastError(12345);
    int r = GetWindowTextW(h, tb, 400);
    DWORD e = GetLastError();
    obs2("text-get-300", "", r, e);
    obs("text-get-300-terminated", "", tb[300] == 0);
    // Non-ASCII text in a Unicode window.
    static const WCHAR uni[] = {'c', 'a', 'f', 0xE9, ' ', 0x4E2D, 0};
    RK("text-set-unicode", "", SetWindowTextW(h, uni));
    get_text("after-set-unicode", h, 64);
    fill(ab, sizeof ab, 0x55);
    RK("text-get-a-unicode", "", GetWindowTextA(h, ab, 64));
    obs_bytes("text-get-a-unicode-bytes", "", ab, slen_(ab) < 64 ? slen_(ab) : 0);
    RK("text-length-a-unicode", "", GetWindowTextLengthA(h));
    // Bad windows.
    get_text("null-hwnd", 0, 64);
    get_text("garbage-hwnd", (HWND)0x12345678, 64);
    RK("text-set-null-hwnd", "", SetWindowTextW(0, L"x"));
    RK("text-set-garbage-hwnd", "", SetWindowTextW((HWND)0x12345678, L"x"));
    get_text("desktop", desk, 64);
    // CreateWindowEx with no name, and a procedure without DefWindowProc for WM_NCCREATE.
    HWND n = mkw(L"M9WsW", 0, WS_OVERLAPPEDWINDOW);
    get_text("created-null-name", n, 64);
    DestroyWindow(n);
    HWND nc = mkw(L"M9WsNoNc", L"Named", WS_OVERLAPPEDWINDOW);
    obs_w("created-no-nccreate", "", nc, 0);
    get_text("created-no-nccreate", nc, 64);
    DestroyWindow(nc);
    // Another thread's window: WM_GETTEXT is sent there.
    HANDLE t = start_other();
    get_text("other-thread", other_hwnd, 64);
    RK("text-set-other-thread", "", SetWindowTextW(other_hwnd, L"Changed"));
    get_text("other-thread-after-set", other_hwnd, 64);
    stop_other(t);
    // The messages are synchronous only.
    RK("text-post-settext", "", UF(PostMessageW)(h, WM_SETTEXT, 0, (LPARAM)L"x"));
    DestroyWindow(h);
    get_text("destroyed", h, 64);
}

static void family_textaw(void) {
    WNDCLASSEXA wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc_a;
    wc.hInstance = inst;
    wc.lpszClassName = "M9WsA";
    obs("register-a", "", RegisterClassExA(&wc) != 0);
    // "caf\xe9" in the ANSI code page (1252 on the runner).
    HWND h = CreateWindowExA(0, "M9WsA", "caf\xe9", WS_OVERLAPPEDWINDOW, 10, 10, 200, 150, 0, 0, inst, 0);
    obs_w("create-a", "", h, 0);
    obs("acp", "", GetACP());
    get_text("a-window", h, 64);
    tracing = 1;
    RK("text-length-a-window", "", GetWindowTextLengthW(h));
    otr("text-length-a-window-trace", "");
    tracing = 1;
    get_text("a-window-traced", h, 64);
    otr("text-get-a-window-trace", "");
    get_text("a-window-count3", h, 3);
    get_text("a-window-count1", h, 1);
    fill(ab, sizeof ab, 0x55);
    RK("text-get-a-a-window", "", GetWindowTextA(h, ab, 64));
    obs_bytes("text-get-a-a-window-bytes", "", ab, slen_(ab) < 64 ? slen_(ab) : 0);
    static const WCHAR uni[] = {'x', 0x4E2D, 'y', 0};
    set_buf = uni;
    tracing = 1;
    RK("text-set-w-a-window", "", SetWindowTextW(h, uni));
    otr("text-set-w-a-window-trace", "");
    get_text("a-window-after-set-w", h, 64);
    fill(ab, sizeof ab, 0x55);
    RK("text-get-a-a-window-after", "", GetWindowTextA(h, ab, 64));
    obs_bytes("text-get-a-a-window-after-bytes", "", ab, slen_(ab) < 64 ? slen_(ab) : 0);
    // DefWindowProcA's own answers.
    RK("text-defa-length", "", DefWindowProcA(h, WM_GETTEXTLENGTH, 0, 0));
    fill(ab, sizeof ab, 0x55);
    RK("text-defa-gettext", "", DefWindowProcA(h, WM_GETTEXT, 64, (LPARAM)ab));
    obs_bytes("text-defa-gettext-bytes", "", ab, slen_(ab) < 64 ? slen_(ab) : 0);
    RK("text-defa-settext", "", DefWindowProcA(h, WM_SETTEXT, 0, (LPARAM) "d\xe9"));
    get_text("a-window-after-defa", h, 64);
    // A Unicode window and SendMessageA(WM_GETTEXT).
    HWND w = mkw(L"M9WsW", L"café", WS_OVERLAPPEDWINDOW);
    fill(ab, sizeof ab, 0x55);
    RK("text-sendmessagea-gettext", "", SendMessageA(w, WM_GETTEXT, 64, (LPARAM)ab));
    obs_bytes("text-sendmessagea-gettext-bytes", "", ab, slen_(ab) < 64 ? slen_(ab) : 0);
    RK("text-sendmessagea-length", "", SendMessageA(w, WM_GETTEXTLENGTH, 0, 0));
    RK("text-sendmessagea-settext", "", SendMessageA(w, WM_SETTEXT, 0, (LPARAM) "n\xe9w"));
    get_text("w-window-after-sendmessagea", w, 64);
    DestroyWindow(w);
    DestroyWindow(h);
}

static void family_parent(void) {
    HWND a = mkw(L"M9WsW", L"A", WS_OVERLAPPEDWINDOW);
    HWND b = mkw(L"M9WsW", L"B", WS_OVERLAPPEDWINDOW);
    RW("parent-top", "", GetParent(a), 0);
    RW("parent-null", "", GetParent(0), 0);
    RW("parent-garbage", "", GetParent((HWND)0x12345678), 0);
    RW("parent-desktop", "", GetParent(desk), 0);
    RW("ancestor-parent-top", "", GetAncestor(a, GA_PARENT), 0);
    // Owned popup and child, as Windows makes them.
    HWND popup = CreateWindowExW(0, L"M9WsW", L"P", WS_POPUP, 0, 0, 50, 50, a, 0, inst, 0);
    obs_w("create-owned-popup", "", popup, 0);
    if (popup) {
        RW("parent-owned-popup", "", GetParent(popup), a);
        DestroyWindow(popup);
    }
    HWND owned = CreateWindowExW(0, L"M9WsW", L"O", WS_OVERLAPPED, 0, 0, 50, 50, a, 0, inst, 0);
    obs_w("create-owned-overlapped", "", owned, 0);
    if (owned) {
        RW("parent-owned-overlapped", "", GetParent(owned), a);
        DestroyWindow(owned);
    }
    HWND child = CreateWindowExW(0, L"M9WsW", L"C", WS_CHILD, 0, 0, 50, 50, a, 0, inst, 0);
    obs_w("create-child", "", child, 0);
    if (child) {
        RW("parent-child", "", GetParent(child), a);
        RK("visible-child-hidden-parent", "", IsWindowVisible(child));
        DestroyWindow(child);
    }
    // SetParent of a top-level window to the desktop: the previous parent.
    ShowWindow(a, SW_SHOWNOACTIVATE);
    pump();
    tracing = 1;
    RW("setparent-null", "", SetParent(a, 0), 0);
    tracing = 0;
    otr("setparent-null-trace", "");
    tracing = 1;
    RW("setparent-desktop", "", SetParent(a, desk), 0);
    tracing = 0;
    otr("setparent-desktop-trace", "");
    RW("parent-after-setparent-desktop", "", GetParent(a), 0);
    obs_hex("setparent-desktop-style", "", GetWindowLongW(a, GWL_STYLE));
    // Impossible parents.
    RW("setparent-self", "", SetParent(a, a), 0);
    RW("setparent-garbage-parent", "", SetParent(a, (HWND)0x12345678), 0);
    RW("setparent-garbage-child", "", SetParent((HWND)0x12345678, 0), 0);
    RW("setparent-null-child", "", SetParent(0, a), 0);
    RW("setparent-desktop-child", "", SetParent(desk, a), 0);
    // A real parent: b becomes a's child (no WS_CHILD style).
    tracing = 1;
    RW("setparent-other", "", SetParent(b, a), desk);
    tracing = 0;
    otr("setparent-other-trace", "");
    RW("parent-after-setparent-other", "", GetParent(b), a);
    RW("ancestor-after-setparent-other", "", GetAncestor(b, GA_PARENT), a);
    RW("setparent-descendant", "", SetParent(a, b), 0);
    RW("setparent-back", "", SetParent(b, 0), a);
    RW("parent-after-back", "", GetParent(b), 0);
    // A parent of another thread.
    HANDLE t = start_other();
    RW("setparent-other-thread-parent", "", SetParent(b, other_hwnd), 0);
    RW("setparent-other-thread-back", "", SetParent(b, 0), other_hwnd);
    stop_other(t);
    DestroyWindow(b);
    DestroyWindow(a);
    RW("parent-destroyed", "", GetParent(a), 0);
    RW("setparent-destroyed", "", SetParent(a, 0), 0);
}

static void family_classlong(void) {
    HWND h = mkw(L"M9WsCls", L"Cls", WS_OVERLAPPEDWINDOW);
    obs_w("create-cls", "", h, 0);
    REX("cl-get-brush", "", GetClassLongPtrW(h, GCLP_HBRBACKGROUND));
    REX("cl-set-brush", "", SetClassLongPtrW(h, GCLP_HBRBACKGROUND, COLOR_BTNFACE + 1));
    REX("cl-get-brush-after", "", GetClassLongPtrW(h, GCLP_HBRBACKGROUND));
    SetLastError(12345);
    unsigned long long r = SetClassLongPtrW(h, GCLP_HBRBACKGROUND, COLOR_WINDOW + 1);
    obs2("cl-set-brush-error-kept", "", (long long)r, GetLastError());
    REX("cl-set-style", "", SetClassLongPtrW(h, GCL_STYLE, CS_HREDRAW | CS_VREDRAW));
    REX("cl-get-style", "", GetClassLongPtrW(h, GCL_STYLE));
    REX("cl-set-style-w", "", SetClassLongW(h, GCL_STYLE, CS_DBLCLKS));
    REX("cl-get-style-w", "", GetClassLongW(h, GCL_STYLE));
    REX("cl-set-cursor", "", SetClassLongPtrW(h, GCLP_HCURSOR, 0x1234));
    REX("cl-get-cursor", "", GetClassLongPtrW(h, GCLP_HCURSOR));
    REX("cl-set-icon", "", SetClassLongPtrW(h, GCLP_HICON, 0x2345));
    REX("cl-get-icon", "", GetClassLongPtrW(h, GCLP_HICON));
    REX("cl-get-iconsm-after-icon", "", GetClassLongPtrW(h, GCLP_HICONSM));
    REX("cl-set-iconsm", "", SetClassLongPtrW(h, GCLP_HICONSM, 0x3456));
    REX("cl-get-iconsm", "", GetClassLongPtrW(h, GCLP_HICONSM));
    REX("cl-set-icon-zero", "", SetClassLongPtrW(h, GCLP_HICON, 0));
    REX("cl-get-iconsm-after-icon-zero", "", GetClassLongPtrW(h, GCLP_HICONSM));
    static const WCHAR menu[] = L"MenuName";
    SetLastError(0);
    r = SetClassLongPtrW(h, GCLP_MENUNAME, (LONG_PTR)menu);
    obs2("cl-set-menuname", "", r == 0, GetLastError());
    unsigned long long m = GetClassLongPtrW(h, GCLP_MENUNAME);
    obs_s("cl-get-menuname", "", m == (unsigned long long)menu ? "same" : m == 0 ? "zero" : "other");
    REX("cl-set-menuname-int", "", SetClassLongPtrW(h, GCLP_MENUNAME, 5) == (LONG_PTR)menu);
    REX("cl-get-menuname-int", "", GetClassLongPtrW(h, GCLP_MENUNAME));
    REX("cl-set-wndextra", "", SetClassLongPtrW(h, GCL_CBWNDEXTRA, 32));
    REX("cl-get-wndextra", "", GetClassLongPtrW(h, GCL_CBWNDEXTRA));
    HWND later = mkw(L"M9WsCls", L"Later", WS_OVERLAPPEDWINDOW);
    RK("cl-wndextra-later-28", "", GetWindowLongW(later, 28) == 0);
    RK("cl-wndextra-old-28", "", GetWindowLongW(h, 28));
    DestroyWindow(later);
    REX("cl-set-clsextra", "", SetClassLongPtrW(h, GCL_CBCLSEXTRA, 64));
    REX("cl-get-clsextra", "", GetClassLongPtrW(h, GCL_CBCLSEXTRA));
    RE("cl-extra-at-32-after", "", GetClassLongW(h, 32));
    REX("cl-set-hmodule", "", SetClassLongPtrW(h, GCLP_HMODULE, 0x400000) == (LONG_PTR)inst);
    REX("cl-get-hmodule", "", GetClassLongPtrW(h, GCLP_HMODULE) == 0x400000);
    SetClassLongPtrW(h, GCLP_HMODULE, (LONG_PTR)inst);
    REX("cl-set-atom", "", SetClassLongPtrW(h, GCW_ATOM, 0x1234));
    REX("cl-set-atom-w", "", SetClassLongW(h, GCW_ATOM, 0x1234));
    REX("cl-set-bad-index", "", SetClassLongPtrW(h, -100, 1));
    REX("cl-set-bad-index-w", "", SetClassLongW(h, -100, 1));
    REX("cl-set-minus-2", "", SetClassLongPtrW(h, -2, 1));
    // Extra bytes (16 of them).
    REX("cl-set-extra0", "", SetClassLongPtrW(h, 0, 0x1122334455667788ull));
    REX("cl-get-extra0", "", GetClassLongPtrW(h, 0));
    REX("cl-set-extra8", "", SetClassLongPtrW(h, 8, 0x99));
    REX("cl-set-extra9", "", SetClassLongPtrW(h, 9, 0x99));
    REX("cl-set-extra12-w", "", SetClassLongW(h, 12, 0x77));
    REX("cl-set-extra13-w", "", SetClassLongW(h, 13, 0x77));
    REX("cl-get-extra8-w", "", GetClassLongW(h, 8));
    REX("cl-get-extra4", "", GetClassLongPtrW(h, 4));
    REX("cl-set-extra-odd", "", SetClassLongW(h, 1, 0xAB));
    REX("cl-get-extra0-after-odd", "", GetClassLongPtrW(h, 0));
    // SetClassLongW on pointer-sized indices (64-bit).
    REX("cl-setw-brush", "", SetClassLongW(h, -10, COLOR_WINDOW + 1));
    REX("cl-setw-cursor", "", SetClassLongW(h, -12, 0x99));
    REX("cl-setw-wndproc", "", SetClassLongW(h, -24, 0x99));
    REX("cl-setw-menuname", "", SetClassLongW(h, -8, 0x99));
    REX("cl-setw-wndextra", "", SetClassLongW(h, GCL_CBWNDEXTRA, 16));
    // The class procedure: windows made later take the new one.
    WNDPROC old = (WNDPROC)GetClassLongPtrW(h, GCLP_WNDPROC);
    obs_s("cl-wndproc-before", "", old == proc_w ? "proc_w" : "other");
    unsigned long long prev = SetClassLongPtrW(h, GCLP_WNDPROC, (LONG_PTR)proc_alt);
    obs_s("cl-set-wndproc", "", prev == (unsigned long long)proc_w ? "proc_w" : prev == 0 ? "zero" : "other");
    obs_s("cl-get-wndproc", "", GetClassLongPtrW(h, GCLP_WNDPROC) == (ULONG_PTR)proc_alt ? "proc_alt" : "other");
    obs_s("cl-existing-window-proc", "", GetWindowLongPtrW(h, GWLP_WNDPROC) == (LONG_PTR)proc_w ? "proc_w" : "other");
    HWND neu = mkw(L"M9WsCls", L"New", WS_OVERLAPPEDWINDOW);
    obs_s("cl-new-window-proc", "", GetWindowLongPtrW(neu, GWLP_WNDPROC) == (LONG_PTR)proc_alt ? "proc_alt" : "other");
    tracing = 1;
    SendMessageW(neu, WM_USER + 7, 0, 0);
    tracing = 0;
    otr("cl-new-window-proc-trace", "");
    DestroyWindow(neu);
    // The A form on a Unicode class: a procedure handle comes back.
    unsigned long long pa = SetClassLongPtrA(h, GCLP_WNDPROC, (LONG_PTR)proc_w);
    obs_s("cl-seta-wndproc-old", "", pa == (unsigned long long)proc_alt ? "proc_alt" : (pa >> 16) == 0xFFFF ? "handle-ffff" : "other");
    unsigned long long ga = GetClassLongPtrA(h, GCLP_WNDPROC);
    obs_s("cl-geta-wndproc", "", ga == (unsigned long long)proc_w ? "proc_w" : (ga >> 16) == 0xFFFF ? "handle-ffff" : "other");
    unsigned long long gw = GetClassLongPtrW(h, GCLP_WNDPROC);
    obs_s("cl-getw-wndproc-after-a", "", gw == (unsigned long long)proc_w ? "proc_w" : (gw >> 16) == 0xFFFF ? "handle-ffff" : "other");
    REX("cl-set-wndproc-zero", "", SetClassLongPtrW(h, GCLP_WNDPROC, 0) != 0);
    REX("cl-get-wndproc-after-zero", "", GetClassLongPtrW(h, GCLP_WNDPROC) == (ULONG_PTR)proc_w);
    // Bad windows.
    REX("cl-set-null-hwnd", "", SetClassLongPtrW(0, GCL_STYLE, 0));
    REX("cl-set-garbage-hwnd", "", SetClassLongPtrW((HWND)0x12345678, GCL_STYLE, 0));
    REX("cl-set-desktop", "", SetClassLongPtrW(desk, GCL_STYLE, 0));
    // Another thread's window of the same class.
    HANDLE t = start_other();
    REX("cl-set-other-thread", "", SetClassLongPtrW(other_hwnd, GCL_STYLE, CS_HREDRAW));
    REX("cl-get-other-thread", "", GetClassLongPtrW(other_hwnd, GCL_STYLE));
    stop_other(t);
    DestroyWindow(h);
    REX("cl-set-destroyed", "", SetClassLongPtrW(h, GCL_STYLE, 0));
}

void entry(void) {
    tr_init();
    user32_ = LoadLibraryW(L"user32.dll");
    inst = GetModuleHandleW(0);
    obs_s("user32", "", user32_ ? "loaded" : "absent");
    desk = GetDesktopWindow();
    obs("desktop-window", "", desk != 0);
    obs("register-w", "", reg(L"M9WsW", proc_w, 0, 32) != 0);
    obs("register-nonc", "", reg(L"M9WsNoNc", proc_nonc, 0, 0) != 0);
    obs("register-cls", "", reg(L"M9WsCls", proc_w, 16, 16) != 0);
    if (fam("iswindow", family_iswindow) && fam("visible", family_visible) && fam("enable", family_enable) &&
        fam("thread", family_wthread) && fam("text", family_text) && fam("textaw", family_textaw) &&
        fam("parent", family_parent) && fam("classlong", family_classlong))
        out("observe done\n");
    ExitProcess(0);
}
