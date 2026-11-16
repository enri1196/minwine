// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 23: an observation-only probe of window messages on native
// Windows. No verdict and no golden: every line is "observe <name>
// <value...>" and the program exits 0. Addresses and thread ids are printed
// as relations ("same", "owner", "proc", "other"); durations as classes.
//
// Every user32 and ole32 function is resolved at run time, so the probe
// also runs where one is missing (it prints "observe missing <name>").
// Families, each in its own thread (a fresh message queue), at most 60 s
// (regprobe.h):
// - exports: the user32 functions Task 23 owns, A and W;
// - send: same-thread SendMessage, SendMessageTimeout, notify and callback
//   sends, InSendMessage(Ex), ReplyMessage, posting pointer messages,
//   PostThreadMessage, message time;
// - cross: sends between threads: results, flags, early replies, timeouts,
//   notify and callback sends, the order of sent and posted work,
//   reciprocal and nested sends, SMTO_BLOCK, a window destroyed or a thread
//   ended while a send waits, sent work during MsgWait and WaitMessage;
// - queue: GetQueueStatus bits (new and present), GetInputState;
// - msgwait: MsgWaitForMultipleObjects(Ex): masks, old and new input,
//   MWMO_INPUTAVAILABLE, wait-all, alertable waits, handle limits, WM_QUIT,
//   a wake from another thread;
// - timer: SetTimer/KillTimer ids and errors, coalescing, priority, timer
//   procedures, forged WM_TIMER, destroyed windows;
// - paint: WM_PAINT generation, priority against posted, timer and quit,
//   validation by DefWindowProc;
// - modal: a nested message loop with timers, sends and destruction;
// - aw: ANSI and Unicode classes and procedures, IsWindowUnicode, procedure
//   handles, CallWindowProc, text and character message conversion;
// - com: CoWaitForMultipleHandles in an STA and the MTA with window
//   messages;
// - fatal: exceptions leaving window and timer procedures, each in a child
//   process.

#include "regprobe.h"
#include <objbase.h>

#pragma clang diagnostic ignored "-Wunused-function"

// ------------------------------------------------------------ run-time imports

static HMODULE user32_, ole32_;

static unsigned long long missing_fn(void) {
    return 0;
}
static const char *missing_seen[64];
static unsigned missing_count;
static FARPROC resolve(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (p)
        return p;
    for (unsigned i = 0; i < missing_count; i++)
        if (missing_seen[i] == n)
            return (FARPROC)(void *)missing_fn;
    if (missing_count < 64)
        missing_seen[missing_count++] = n;
    out("observe missing ");
    out(n);
    out("\n");
    return (FARPROC)(void *)missing_fn;
}
#define UF(name) ((__typeof__(&name))(void *)resolve(user32_, #name))
#define OF(name) ((__typeof__(&name))(void *)resolve(ole32_, #name))

#define RegisterClassExW(...) UF(RegisterClassExW)(__VA_ARGS__)
#define RegisterClassExA(...) UF(RegisterClassExA)(__VA_ARGS__)
#define RegisterClassW(...) UF(RegisterClassW)(__VA_ARGS__)
#define RegisterClassA(...) UF(RegisterClassA)(__VA_ARGS__)
#define UnregisterClassW(...) UF(UnregisterClassW)(__VA_ARGS__)
#define UnregisterClassA(...) UF(UnregisterClassA)(__VA_ARGS__)
#define CreateWindowExW(...) UF(CreateWindowExW)(__VA_ARGS__)
#define CreateWindowExA(...) UF(CreateWindowExA)(__VA_ARGS__)
#define DestroyWindow(...) UF(DestroyWindow)(__VA_ARGS__)
#define ShowWindow(...) UF(ShowWindow)(__VA_ARGS__)
#define IsWindow(...) UF(IsWindow)(__VA_ARGS__)
#define DefWindowProcW(...) UF(DefWindowProcW)(__VA_ARGS__)
#define DefWindowProcA(...) UF(DefWindowProcA)(__VA_ARGS__)
#define CallWindowProcW(...) UF(CallWindowProcW)(__VA_ARGS__)
#define CallWindowProcA(...) UF(CallWindowProcA)(__VA_ARGS__)
#define SendMessageW(...) UF(SendMessageW)(__VA_ARGS__)
#define SendMessageA(...) UF(SendMessageA)(__VA_ARGS__)
#define SendMessageTimeoutW(...) UF(SendMessageTimeoutW)(__VA_ARGS__)
#define SendMessageTimeoutA(...) UF(SendMessageTimeoutA)(__VA_ARGS__)
#define SendNotifyMessageW(...) UF(SendNotifyMessageW)(__VA_ARGS__)
#define SendNotifyMessageA(...) UF(SendNotifyMessageA)(__VA_ARGS__)
#define SendMessageCallbackW(...) UF(SendMessageCallbackW)(__VA_ARGS__)
#define SendMessageCallbackA(...) UF(SendMessageCallbackA)(__VA_ARGS__)
#define PostMessageW(...) UF(PostMessageW)(__VA_ARGS__)
#define PostMessageA(...) UF(PostMessageA)(__VA_ARGS__)
#define PostThreadMessageW(...) UF(PostThreadMessageW)(__VA_ARGS__)
#define PostThreadMessageA(...) UF(PostThreadMessageA)(__VA_ARGS__)
#define PostQuitMessage(...) UF(PostQuitMessage)(__VA_ARGS__)
#define GetMessageW(...) UF(GetMessageW)(__VA_ARGS__)
#define GetMessageA(...) UF(GetMessageA)(__VA_ARGS__)
#define PeekMessageW(...) UF(PeekMessageW)(__VA_ARGS__)
#define PeekMessageA(...) UF(PeekMessageA)(__VA_ARGS__)
#define DispatchMessageW(...) UF(DispatchMessageW)(__VA_ARGS__)
#define DispatchMessageA(...) UF(DispatchMessageA)(__VA_ARGS__)
#define ReplyMessage(...) UF(ReplyMessage)(__VA_ARGS__)
#define InSendMessage(...) UF(InSendMessage)(__VA_ARGS__)
#define InSendMessageEx(...) UF(InSendMessageEx)(__VA_ARGS__)
#define MsgWaitForMultipleObjects(...) UF(MsgWaitForMultipleObjects)(__VA_ARGS__)
#define MsgWaitForMultipleObjectsEx(...) UF(MsgWaitForMultipleObjectsEx)(__VA_ARGS__)
#define WaitMessage(...) UF(WaitMessage)(__VA_ARGS__)
#define GetQueueStatus(...) UF(GetQueueStatus)(__VA_ARGS__)
#define GetInputState(...) UF(GetInputState)(__VA_ARGS__)
#define SetTimer(...) UF(SetTimer)(__VA_ARGS__)
#define KillTimer(...) UF(KillTimer)(__VA_ARGS__)
#define GetWindowLongPtrW(...) UF(GetWindowLongPtrW)(__VA_ARGS__)
#define GetWindowLongPtrA(...) UF(GetWindowLongPtrA)(__VA_ARGS__)
#define SetWindowLongPtrW(...) UF(SetWindowLongPtrW)(__VA_ARGS__)
#define SetWindowLongPtrA(...) UF(SetWindowLongPtrA)(__VA_ARGS__)
#define GetWindowLongW(...) UF(GetWindowLongW)(__VA_ARGS__)
#define GetWindowLongA(...) UF(GetWindowLongA)(__VA_ARGS__)
#define GetClassLongPtrW(...) UF(GetClassLongPtrW)(__VA_ARGS__)
#define GetClassLongPtrA(...) UF(GetClassLongPtrA)(__VA_ARGS__)
#define GetClassLongW(...) UF(GetClassLongW)(__VA_ARGS__)
#define GetClassLongA(...) UF(GetClassLongA)(__VA_ARGS__)
#define IsWindowUnicode(...) UF(IsWindowUnicode)(__VA_ARGS__)
#define GetMessageTime(...) UF(GetMessageTime)(__VA_ARGS__)
#define GetMessagePos(...) UF(GetMessagePos)(__VA_ARGS__)
#define GetMessageExtraInfo(...) UF(GetMessageExtraInfo)(__VA_ARGS__)
#define TranslateMessage(...) UF(TranslateMessage)(__VA_ARGS__)

#define CoInitializeEx(...) OF(CoInitializeEx)(__VA_ARGS__)
#define CoUninitialize(...) OF(CoUninitialize)(__VA_ARGS__)
#define CoWaitForMultipleHandles(...) OF(CoWaitForMultipleHandles)(__VA_ARGS__)

// ------------------------------------------------------------ output

static void obs_s(const char *a, const char *b, const char *w) {
    head(a, b);
    out(w);
    out("\n");
}

/// "<ret> <error>": a result and GetLastError, the error read right after.
static void obs_re(const char *a, const char *b, long long r, DWORD e) {
    head(a, b);
    dec(r);
    out(" ");
    dec(e);
    out("\n");
}

static const char *yn(int v) {
    return v ? "yes" : "no";
}

/// A duration as a class: what a probe of timing can say on a shared runner.
static const char *span(ULONGLONG ms) {
    if (ms < 100)
        return "<100ms";
    if (ms < 1000)
        return "100ms-1s";
    if (ms < 5000)
        return "1s-5s";
    return ">=5s";
}

// A trace of events from several threads, printed and cleared by the
// family's thread.
static CRITICAL_SECTION tlock;
static char tbuf[8192];
static unsigned tlen;

static void tr(const char *s) {
    EnterCriticalSection(&tlock);
    while (*s && tlen < sizeof tbuf - 2)
        tbuf[tlen++] = *s++;
    tbuf[tlen++] = ' ';
    LeaveCriticalSection(&tlock);
}

static void trx(const char *p, unsigned long long v) {
    char b[48];
    unsigned n = 0;
    while (*p && n < 24)
        b[n++] = *p++;
    static const char d[] = "0123456789abcdef";
    int started = 0;
    for (int i = 15; i >= 0; i--) {
        unsigned x = (unsigned)(v >> (4 * i)) & 15;
        if (x || started || i == 0) {
            b[n++] = d[x];
            started = 1;
        }
    }
    b[n] = 0;
    tr(b);
}

static void obs_trace(const char *a, const char *b) {
    head(a, b);
    EnterCriticalSection(&tlock);
    if (!tlen)
        out("-");
    else
        out_n(tbuf, tlen - 1);
    tlen = 0;
    LeaveCriticalSection(&tlock);
    out("\n");
}

static void trace_clear(void) {
    EnterCriticalSection(&tlock);
    tlen = 0;
    LeaveCriticalSection(&tlock);
}

// ------------------------------------------------------------ windows

#define WM_STOP (WM_APP + 0x3F0)
#define WM_BUSY (WM_APP + 0x3F1)
#define WM_MARK (WM_APP + 0x3F2)
#define WM_QUITLOOP (WM_APP + 0x3F3)

typedef LRESULT (*handler)(HWND, UINT, WPARAM, LPARAM, int *);

static HINSTANCE inst;
static HANDLE busy_in;

/// The class "M9MsgW": its window's handler is its creation parameter.
static LRESULT CALLBACK proc_w(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NCCREATE) {
        CREATESTRUCTW *cs = (CREATESTRUCTW *)l;
        SetWindowLongPtrW(h, GWLP_USERDATA, (LONG_PTR)cs->lpCreateParams);
    }
    if (m == WM_BUSY) {
        SetEvent(busy_in);
        WaitForSingleObject((HANDLE)w, 10000);
        return 0;
    }
    if (m == WM_MARK) {
        SetEvent((HANDLE)w);
        return 0;
    }
    handler f = (handler)GetWindowLongPtrW(h, GWLP_USERDATA);
    int def = 1;
    LRESULT r = 0;
    if (f)
        r = f(h, m, w, l, &def);
    return def ? DefWindowProcW(h, m, w, l) : r;
}

static HWND mkwin(handler f) {
    return CreateWindowExW(0, L"M9MsgW", L"m9 msg", WS_OVERLAPPED, 0, 0, 120, 80, 0, 0, inst, (void *)f);
}

/// A thread that owns a window with handler `h` and pumps with
/// GetMessageW/DispatchMessageW until WM_QUITLOOP (a thread message).
struct worker {
    HANDLE thread, ready;
    DWORD tid;
    HWND hwnd;
    handler h;
};

static DWORD WINAPI worker_main(void *p) {
    struct worker *w = (struct worker *)p;
    w->tid = GetCurrentThreadId();
    w->hwnd = mkwin(w->h);
    SetEvent(w->ready);
    MSG m;
    zero(&m, sizeof m);
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        if (m.hwnd == 0 && m.message == WM_QUITLOOP)
            break;
        DispatchMessageW(&m);
    }
    if (IsWindow(w->hwnd))
        DestroyWindow(w->hwnd);
    return 0;
}

static void start(struct worker *w, handler h) {
    zero(w, sizeof *w);
    w->h = h;
    w->ready = CreateEventW(0, TRUE, FALSE, 0);
    w->thread = CreateThread(0, 0, worker_main, w, 0, 0);
    WaitForSingleObject(w->ready, 5000);
}

static void stop(struct worker *w) {
    PostThreadMessageW(w->tid, WM_QUITLOOP, 0, 0);
    if (WaitForSingleObject(w->thread, 5000) != WAIT_OBJECT_0)
        obs_s("worker-stuck", "", "yes");
    CloseHandle(w->thread);
    CloseHandle(w->ready);
}

/// Keep the worker inside a handler that does not pump until `go` is set.
static void make_busy(struct worker *w, HANDLE go) {
    ResetEvent(busy_in);
    PostMessageW(w->hwnd, WM_BUSY, (WPARAM)go, 0);
    WaitForSingleObject(busy_in, 5000);
}

/// Wait until the worker has dispatched everything posted before this call.
static void sync_posted(struct worker *w) {
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    PostMessageW(w->hwnd, WM_MARK, (WPARAM)e, 0);
    WaitForSingleObject(e, 5000);
    CloseHandle(e);
}

/// Remove and dispatch everything this thread has, sent work included.
static unsigned drain(void) {
    MSG m;
    unsigned n = 0;
    while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
        if (m.message == WM_QUIT)
            break;
        DispatchMessageW(&m);
        n++;
    }
    return n;
}

static const char *rel_tid(DWORD t, DWORD owner) {
    return t == owner ? "owner" : "other";
}

// ------------------------------------------------------------ exports

static const char *const t23_names[] = {
    "SendMessageW", "SendMessageA", "SendMessageTimeoutW", "SendMessageTimeoutA", "SendNotifyMessageW",
    "SendNotifyMessageA", "SendMessageCallbackW", "SendMessageCallbackA", "ReplyMessage", "InSendMessage",
    "InSendMessageEx", "MsgWaitForMultipleObjects", "MsgWaitForMultipleObjectsEx", "WaitMessage",
    "PostThreadMessageW", "PostThreadMessageA", "GetQueueStatus", "GetInputState", "SetTimer", "KillTimer",
    "CallWindowProcW", "CallWindowProcA", "IsWindowUnicode", "RegisterClassW", "RegisterClassA",
    "RegisterClassExA", "UnregisterClassA", "CreateWindowExA", "DefWindowProcA", "PostMessageA", "GetMessageA",
    "PeekMessageA", "DispatchMessageA", "GetWindowLongA", "SetWindowLongA", "GetWindowLongPtrA",
    "SetWindowLongPtrA", "GetClassLongA", "GetClassLongPtrA", "GetMessageTime", "GetMessagePos",
    "GetMessageExtraInfo", 0};

static void family_exports(void) {
    for (unsigned i = 0; t23_names[i]; i++)
        obs_s("export", t23_names[i], GetProcAddress(user32_, t23_names[i]) ? "present" : "absent");
}

// ------------------------------------------------------------ send

static DWORD fam_tid;
static int s_in_send, s_in_send_ex, s_reply, s_reply_err;
static unsigned s_notify, s_cb;
static HWND s_cb_hwnd;
static UINT s_cb_msg;
static ULONG_PTR s_cb_data;
static LRESULT s_cb_result;
static DWORD s_cb_tid;

static LRESULT h_send(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)h;
    if (m == WM_APP + 1) {
        *def = 0;
        s_in_send = InSendMessage();
        s_in_send_ex = (int)InSendMessageEx(0);
        SetLastError(0xdead);
        s_reply = ReplyMessage(5);
        s_reply_err = (int)GetLastError();
        return (LRESULT)(w ^ (WPARAM)l);
    }
    if (m == WM_APP + 2) {
        *def = 0;
        s_notify++;
        tr("handler");
        return 7;
    }
    return 0;
}

static VOID CALLBACK send_cb(HWND h, UINT m, ULONG_PTR data, LRESULT r) {
    s_cb++;
    s_cb_hwnd = h;
    s_cb_msg = m;
    s_cb_data = data;
    s_cb_result = r;
    s_cb_tid = GetCurrentThreadId();
    tr("callback");
}

static DWORD WINAPI no_queue_thread(void *e) {
    WaitForSingleObject((HANDLE)e, 10000);
    MSG m;
    obs("send-noqueue-later-peek", "", PeekMessageW(&m, 0, 0, 0, PM_REMOVE));
    return 0;
}

static void family_send(void) {
    fam_tid = GetCurrentThreadId();
    HWND h = mkwin(h_send);
    LRESULT r = SendMessageW(h, WM_APP + 1, (WPARAM)0x1122334455667788ull, (LPARAM)0x8877665544332211ull);
    obs_hex("send-result", "", (unsigned long long)r);
    obs("send-in-send", "", s_in_send);
    obs_hex("send-in-send-ex", "", (unsigned)s_in_send_ex);
    obs_re("send-reply-inside", "", s_reply, (DWORD)s_reply_err);
    obs("send-in-send-outside", "", InSendMessage());
    obs_hex("send-in-send-ex-outside", "", InSendMessageEx(0));
    SetLastError(0xdead);
    obs_re("send-reply-outside", "", ReplyMessage(1), GetLastError());

    SetLastError(0xdead);
    r = SendMessageW((HWND)(ULONG_PTR)0x1234, WM_APP + 1, 0, 0);
    obs_re("send-invalid", "", r, GetLastError());
    SetLastError(0xdead);
    r = SendMessageW(0, WM_APP + 1, 0, 0);
    obs_re("send-null", "", r, GetLastError());

    DWORD_PTR res = 0xabcd;
    SetLastError(0xdead);
    r = SendMessageTimeoutW(h, WM_APP + 1, 1, 2, SMTO_NORMAL, 100, &res);
    obs_re("send-timeout-same", "", r, GetLastError());
    obs_hex("send-timeout-same-result", "", res);
    SetLastError(0xdead);
    r = SendMessageTimeoutW(h, WM_APP + 1, 1, 2, SMTO_NORMAL, 100, 0);
    obs_re("send-timeout-null-result", "", r, GetLastError());
    res = 0xabcd;
    SetLastError(0xdead);
    r = SendMessageTimeoutW(h, WM_APP + 1, 1, 2, 0x80, 100, &res);
    obs_re("send-timeout-bad-flags", "", r, GetLastError());
    res = 0xabcd;
    SetLastError(0xdead);
    r = SendMessageTimeoutW(h, WM_APP + 1, 1, 2, SMTO_NORMAL, 0, &res);
    obs_re("send-timeout-zero", "", r, GetLastError());
    obs_hex("send-timeout-zero-result", "", res);
    res = 0xabcd;
    SetLastError(0xdead);
    r = SendMessageTimeoutW((HWND)(ULONG_PTR)0x1234, WM_APP + 1, 1, 2, SMTO_NORMAL, 100, &res);
    obs_re("send-timeout-invalid", "", r, GetLastError());
    obs_hex("send-timeout-invalid-result", "", res);

    // Notify and callback sends to this thread run at once.
    trace_clear();
    s_notify = 0;
    SetLastError(0xdead);
    BOOL b = SendNotifyMessageW(h, WM_APP + 2, 0, 0);
    obs_re("send-notify-same", "", b, GetLastError());
    obs("send-notify-same-ran", "", s_notify);
    s_cb = 0;
    SetLastError(0xdead);
    b = SendMessageCallbackW(h, WM_APP + 2, 0, 0, send_cb, 0x77);
    obs_re("send-callback-same", "", b, GetLastError());
    obs2("send-callback-same-ran", "", s_notify, s_cb);
    drain();
    obs("send-callback-same-after-peek", "", s_cb);
    if (s_cb) {
        obs_s("send-callback-same-hwnd", "", s_cb_hwnd == h ? "same" : "other");
        obs_hex("send-callback-same-msg", "", s_cb_msg);
        obs_hex("send-callback-same-data", "", s_cb_data);
        obs_hex("send-callback-same-lresult", "", (unsigned long long)s_cb_result);
        obs_s("send-callback-same-thread", "", rel_tid(s_cb_tid, fam_tid));
    }
    obs_trace("send-callback-same-order", "");
    SetLastError(0xdead);
    obs_re("send-callback-null-proc", "", SendMessageCallbackW(h, WM_APP + 2, 0, 0, 0, 1), GetLastError());
    SetLastError(0xdead);
    obs_re("send-notify-invalid", "", SendNotifyMessageW((HWND)(ULONG_PTR)0x1234, WM_APP + 2, 0, 0),
           GetLastError());

    // Posting a message whose parameters are pointers.
    SetLastError(0xdead);
    obs_re("send-post-settext", "", PostMessageW(h, WM_SETTEXT, 0, (LPARAM)L"x"), GetLastError());
    SetLastError(0xdead);
    obs_re("send-post-gettext", "", PostMessageW(h, WM_GETTEXT, 4, (LPARAM)wbuf), GetLastError());
    SetLastError(0xdead);
    obs_re("send-post-user", "", PostMessageW(h, WM_USER + 1, 0, (LPARAM)wbuf), GetLastError());
    SetLastError(0xdead);
    obs_re("send-post-invalid", "", PostMessageW((HWND)(ULONG_PTR)0x1234, WM_APP, 0, 0), GetLastError());
    SetLastError(0xdead);
    obs_re("send-post-thread-settext", "", PostThreadMessageW(fam_tid, WM_SETTEXT, 0, (LPARAM)L"x"),
           GetLastError());
    SetLastError(0xdead);
    obs_re("send-notify-settext-same", "", SendNotifyMessageW(h, WM_SETTEXT, 0, (LPARAM)L"x"), GetLastError());
    drain();

    // Thread messages.
    SetLastError(0xdead);
    obs_re("send-post-thread", "", PostThreadMessageW(fam_tid, WM_APP + 3, 1, 2), GetLastError());
    MSG m;
    zero(&m, sizeof m);
    BOOL got = PeekMessageW(&m, 0, 0, 0, PM_REMOVE);
    obs("send-post-thread-got", "", got);
    obs_s("send-post-thread-hwnd", "", m.hwnd ? "window" : "null");
    obs2("send-post-thread-params", "", (long long)m.wParam, (long long)m.lParam);
    obs_s("send-message-time", "", (DWORD)GetMessageTime() == m.time ? "same" : "other");
    obs_s("send-message-pos", "", (DWORD)GetMessagePos() == (DWORD)MAKELONG(m.pt.x, m.pt.y) ? "same" : "other");
    obs_hex("send-message-extra", "", (unsigned long long)GetMessageExtraInfo());
    SetLastError(0xdead);
    obs_re("send-post-thread-zero", "", PostThreadMessageW(0, WM_APP + 3, 1, 2), GetLastError());
    SetLastError(0xdead);
    obs_re("send-post-thread-bogus", "", PostThreadMessageW(0x7ffffff0, WM_APP + 3, 1, 2), GetLastError());
    // A thread that has made no user32 call yet.
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    DWORD tid = 0;
    HANDLE t = CreateThread(0, 0, no_queue_thread, e, 0, &tid);
    Sleep(50);
    SetLastError(0xdead);
    obs_re("send-post-thread-noqueue", "", PostThreadMessageW(tid, WM_APP + 3, 1, 2), GetLastError());
    SetEvent(e);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    CloseHandle(e);
    // A message number above 0xFFFF.
    SetLastError(0xdead);
    obs_re("send-post-big-message", "", PostMessageW(h, 0x12345, 0, 0), GetLastError());
    zero(&m, sizeof m);
    got = PeekMessageW(&m, h, 0, 0, PM_REMOVE);
    obs2("send-post-big-message-got", "", got, (long long)m.message);
    drain();
    DestroyWindow(h);
}

// ------------------------------------------------------------ cross

static void mw(const char *name, DWORD n, const HANDLE *hs, BOOL all, DWORD ms, DWORD mask);

static HWND hA, hT;
static DWORD c_tid_seen;
static int c_nflags, c_flags, c_in_send, c_flags1, c_flags2, c_reply1, c_reply2;
static HANDLE c_replied, c_go, c_entered;
static int c_a16_flags, c_a19_ran, c_a41_ran, c_a43_ran;

static LRESULT h_cross_t(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    switch (m) {
    case WM_APP + 10:
        *def = 0;
        c_tid_seen = GetCurrentThreadId();
        c_in_send = InSendMessage();
        c_flags = (int)InSendMessageEx(0);
        return (LRESULT)(w * 2 + (WPARAM)l);
    case WM_APP + 11:
        *def = 0;
        c_flags1 = (int)InSendMessageEx(0);
        c_reply1 = ReplyMessage(0x1234);
        c_flags2 = (int)InSendMessageEx(0);
        c_reply2 = ReplyMessage(0x99);
        SetEvent(c_replied);
        WaitForSingleObject(c_go, 5000);
        return 0x5555;
    case WM_APP + 12:
    case WM_APP + 13:
        *def = 0;
        c_nflags = (int)InSendMessageEx(0);
        trx("T", m - WM_APP);
        return 0x4242;
    case WM_APP + 14:
        *def = 0;
        tr("T14");
        return 14;
    case WM_APP + 15: {
        *def = 0;
        tr("T15");
        LRESULT r = SendMessageW(hA, WM_APP + 16, 0, 0);
        trx("T15got", (unsigned long long)r);
        return r + 1;
    }
    case WM_APP + 17:
        *def = 0;
        trx("T17flags", InSendMessageEx(0));
        return 17;
    case WM_APP + 18: {
        *def = 0;
        DWORD_PTR x = 0xabcd;
        SetLastError(0xdead);
        LRESULT r = SendMessageTimeoutW(hA, WM_APP + 19, 0, 0, SMTO_NORMAL, 300, &x);
        trx("T18sent", (unsigned long long)r);
        trx("T18err", GetLastError());
        return 18;
    }
    case WM_APP + 20:
    case WM_APP + 21:
    case WM_APP + 22:
    case WM_APP + 23:
        *def = 0;
        trx("T", m - WM_APP);
        return 0;
    case WM_APP + 40: {
        *def = 0;
        Sleep(100);
        DWORD_PTR x = 0;
        SendMessageTimeoutW(hA, WM_APP + 41, 0, 0, SMTO_NORMAL, 3000, &x);
        tr("T40done");
        return 0;
    }
    case WM_APP + 42: {
        *def = 0;
        Sleep(100);
        DWORD_PTR x = 0;
        LRESULT r = SendMessageTimeoutW(hA, WM_APP + 43, 0, 0, SMTO_NORMAL, 3000, &x);
        trx("T42sent", (unsigned long long)r);
        return 0;
    }
    case WM_APP + 45:
        *def = 0;
        Sleep(150);
        PostMessageW(hA, WM_APP + 46, 0, 0);
        return 0;
    case WM_APP + 47:
        *def = 0;
        Sleep(150);
        PostThreadMessageW((DWORD)w, WM_APP + 48, 0, 0);
        return 0;
    }
    (void)h;
    return 0;
}

static LRESULT h_cross_a(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)h;
    (void)w;
    (void)l;
    switch (m) {
    case WM_APP + 16: {
        *def = 0;
        c_a16_flags = (int)InSendMessageEx(0);
        tr("A16");
        LRESULT r = SendMessageW(hT, WM_APP + 17, 0, 0);
        trx("A16got", (unsigned long long)r);
        return r + 100;
    }
    case WM_APP + 19:
        *def = 0;
        c_a19_ran++;
        tr("A19");
        return 19;
    case WM_APP + 41:
        *def = 0;
        c_a41_ran++;
        tr("A41");
        return 41;
    case WM_APP + 43:
        *def = 0;
        c_a43_ran++;
        tr("A43");
        return 43;
    case WM_APP + 46:
        *def = 0;
        tr("A46");
        return 0;
    }
    return 0;
}

// A worker whose window is destroyed, or whose thread ends, while a send to
// it waits.
static HWND d_second;
static LRESULT h_doomed(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)h;
    (void)w;
    (void)l;
    if (m == WM_APP + 30) {
        *def = 0;
        SetEvent(c_entered);
        Sleep(300);
        tr("destroying");
        trx("destroyed", DestroyWindow(d_second));
        return 0;
    }
    if (m == WM_APP + 31) {
        *def = 0;
        tr("D31");
        return 31;
    }
    if (m == WM_APP + 32) {
        *def = 0;
        SetEvent(c_entered);
        Sleep(300);
        tr("exiting");
        ExitThread(0);
    }
    if (m == WM_APP + 33) {
        *def = 0;
        tr("D33");
        return 33;
    }
    if (m == WM_DESTROY)
        tr("D-destroy");
    return 0;
}

static DWORD WINAPI second_window_thread(void *p) {
    struct worker *w = (struct worker *)p;
    w->tid = GetCurrentThreadId();
    w->hwnd = mkwin(h_doomed);
    d_second = mkwin(h_doomed);
    SetEvent(w->ready);
    MSG m;
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        if (m.hwnd == 0 && m.message == WM_QUITLOOP)
            break;
        DispatchMessageW(&m);
    }
    if (IsWindow(w->hwnd))
        DestroyWindow(w->hwnd);
    return 0;
}

static void family_cross(void) {
    fam_tid = GetCurrentThreadId();
    c_replied = CreateEventW(0, TRUE, FALSE, 0);
    c_go = CreateEventW(0, TRUE, FALSE, 0);
    c_entered = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE go = CreateEventW(0, TRUE, FALSE, 0);
    hA = mkwin(h_cross_a);
    struct worker t;
    start(&t, h_cross_t);
    hT = t.hwnd;

    // A plain send: the 64-bit result, the flags, the thread.
    LRESULT r = SendMessageW(hT, WM_APP + 10, (WPARAM)0x100000000ull, 3);
    obs_hex("cross-result", "", (unsigned long long)r);
    obs_s("cross-thread", "", rel_tid(c_tid_seen, t.tid));
    obs("cross-in-send", "", c_in_send);
    obs_hex("cross-flags", "", (unsigned)c_flags);

    // An early reply.
    r = SendMessageW(hT, WM_APP + 11, 0, 0);
    WaitForSingleObject(c_replied, 5000);
    obs_hex("cross-early-result", "", (unsigned long long)r);
    obs_hex("cross-early-flags-before", "", (unsigned)c_flags1);
    obs("cross-early-reply", "", c_reply1);
    obs_hex("cross-early-flags-after", "", (unsigned)c_flags2);
    obs("cross-early-reply-again", "", c_reply2);
    SetEvent(c_go);
    SendMessageW(hT, WM_APP + 10, 0, 0);

    // A send that times out while the receiver does not pump.
    trace_clear();
    ResetEvent(go);
    make_busy(&t, go);
    DWORD_PTR res = 0xabcd;
    ULONGLONG t0 = GetTickCount64();
    SetLastError(0xdead);
    r = SendMessageTimeoutW(hT, WM_APP + 14, 0, 0, SMTO_NORMAL, 200, &res);
    DWORD err = GetLastError();
    obs_re("cross-timeout", "", r, err);
    obs_hex("cross-timeout-result", "", res);
    obs_s("cross-timeout-span", "", span(GetTickCount64() - t0));
    SetEvent(go);
    SendMessageW(hT, WM_APP + 10, 0, 0);
    sync_posted(&t);
    obs_trace("cross-timeout-later", "");

    // SMTO_ABORTIFHUNG and SMTO_NOTIMEOUTIFNOTHUNG to a thread that is not hung.
    res = 0xabcd;
    SetLastError(0xdead);
    r = SendMessageTimeoutW(hT, WM_APP + 10, 1, 1, SMTO_ABORTIFHUNG, 1000, &res);
    obs_re("cross-abortifhung", "", r, GetLastError());
    obs_hex("cross-abortifhung-result", "", res);

    // Notify and callback sends.
    c_nflags = 0;
    SetLastError(0xdead);
    BOOL b = SendNotifyMessageW(hT, WM_APP + 12, 0, 0);
    obs_re("cross-notify", "", b, GetLastError());
    SendMessageW(hT, WM_APP + 10, 0, 0);
    trace_clear();
    obs_hex("cross-notify-flags", "", (unsigned)c_nflags);
    SetLastError(0xdead);
    obs_re("cross-notify-settext", "", SendNotifyMessageW(hT, WM_SETTEXT, 0, (LPARAM)L"x"), GetLastError());
    s_cb = 0;
    c_nflags = 0;
    SetLastError(0xdead);
    b = SendMessageCallbackW(hT, WM_APP + 13, 5, 6, send_cb, 0x77);
    obs_re("cross-callback", "", b, GetLastError());
    SendMessageW(hT, WM_APP + 10, 0, 0);
    trace_clear();
    obs_hex("cross-callback-flags", "", (unsigned)c_nflags);
    obs("cross-callback-before-peek", "", s_cb);
    MSG m;
    zero(&m, sizeof m);
    BOOL got = PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    obs2("cross-callback-after-peek", "", s_cb, got);
    if (got)
        obs_hex("cross-callback-after-peek-message", "", m.message);
    if (s_cb) {
        obs_s("cross-callback-hwnd", "", s_cb_hwnd == hT ? "target" : "other");
        obs_hex("cross-callback-msg", "", s_cb_msg);
        obs_hex("cross-callback-data", "", s_cb_data);
        obs_hex("cross-callback-lresult", "", (unsigned long long)s_cb_result);
        obs_s("cross-callback-thread", "", rel_tid(s_cb_tid, fam_tid));
    }
    trace_clear();
    SetLastError(0xdead);
    obs_re("cross-callback-settext", "", SendMessageCallbackW(hT, WM_SETTEXT, 0, (LPARAM)L"x", send_cb, 1),
           GetLastError());
    drain();

    // The order of sent and posted work at a receiver that was busy.
    trace_clear();
    ResetEvent(go);
    make_busy(&t, go);
    PostMessageW(hT, WM_APP + 20, 0, 0);
    SendNotifyMessageW(hT, WM_APP + 21, 0, 0);
    PostMessageW(hT, WM_APP + 22, 0, 0);
    SendNotifyMessageW(hT, WM_APP + 23, 0, 0);
    SetEvent(go);
    sync_posted(&t);
    obs_trace("cross-order", "");

    // Reciprocal and nested sends.
    trace_clear();
    r = SendMessageW(hT, WM_APP + 15, 0, 0);
    obs_hex("cross-reciprocal-result", "", (unsigned long long)r);
    obs_hex("cross-reciprocal-flags", "", (unsigned)c_a16_flags);
    obs_trace("cross-reciprocal-order", "");

    // SMTO_BLOCK: the waiting sender does not serve the receiver's send.
    trace_clear();
    c_a19_ran = 0;
    res = 0xabcd;
    t0 = GetTickCount64();
    SetLastError(0xdead);
    r = SendMessageTimeoutW(hT, WM_APP + 18, 0, 0, SMTO_BLOCK, 3000, &res);
    obs_re("cross-block", "", r, GetLastError());
    obs_hex("cross-block-result", "", res);
    obs_s("cross-block-span", "", span(GetTickCount64() - t0));
    obs("cross-block-ran-during", "", c_a19_ran);
    drain();
    obs("cross-block-ran-after", "", c_a19_ran);
    obs_trace("cross-block-order", "");
    // Without SMTO_BLOCK the same exchange completes.
    trace_clear();
    c_a19_ran = 0;
    res = 0xabcd;
    SetLastError(0xdead);
    r = SendMessageTimeoutW(hT, WM_APP + 18, 0, 0, SMTO_NORMAL, 3000, &res);
    obs_re("cross-noblock", "", r, GetLastError());
    obs("cross-noblock-ran-during", "", c_a19_ran);
    obs_trace("cross-noblock-order", "");

    // Sent work served inside a SendMessage wait: is it still "new"?
    drain();
    c_a19_ran = 0;
    SendMessageTimeoutW(hT, WM_APP + 18, 0, 0, SMTO_NORMAL, 3000, &res);
    obs("cross-served-in-send", "", c_a19_ran);
    obs_hex("cross-served-in-send-status", "", GetQueueStatus(QS_SENDMESSAGE));
    c_a19_ran = 0;
    SendMessageTimeoutW(hT, WM_APP + 18, 0, 0, SMTO_NORMAL, 3000, &res);
    mw("cross-served-in-send", 0, 0, FALSE, 0, QS_SENDMESSAGE);
    drain();
    trace_clear();

    // Sent work while this thread waits in MsgWaitForMultipleObjects.
    trace_clear();
    c_a41_ran = 0;
    PostMessageW(hT, WM_APP + 40, 0, 0);
    t0 = GetTickCount64();
    DWORD w = MsgWaitForMultipleObjects(0, 0, FALSE, 3000, QS_SENDMESSAGE);
    obs_hex("cross-msgwait-send", "", w);
    obs_s("cross-msgwait-send-span", "", span(GetTickCount64() - t0));
    obs("cross-msgwait-send-ran-during", "", c_a41_ran);
    zero(&m, sizeof m);
    got = PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    obs2("cross-msgwait-send-ran-after-peek", "", c_a41_ran, got);
    sync_posted(&t);
    obs_trace("cross-msgwait-send-order", "");
    // The same with QS_POSTMESSAGE only.
    trace_clear();
    c_a43_ran = 0;
    PostMessageW(hT, WM_APP + 42, 0, 0);
    t0 = GetTickCount64();
    w = MsgWaitForMultipleObjects(0, 0, FALSE, 1000, QS_POSTMESSAGE);
    obs_hex("cross-msgwait-post-only", "", w);
    obs_s("cross-msgwait-post-only-span", "", span(GetTickCount64() - t0));
    obs("cross-msgwait-post-only-ran-during", "", c_a43_ran);
    drain();
    sync_posted(&t);
    obs("cross-msgwait-post-only-ran-after", "", c_a43_ran);
    obs_trace("cross-msgwait-post-only-order", "");

    // WaitMessage wakes for a message posted by another thread.
    trace_clear();
    drain();
    PostMessageW(hT, WM_APP + 45, 0, 0);
    t0 = GetTickCount64();
    b = WaitMessage();
    obs("cross-waitmessage", "", b);
    obs_s("cross-waitmessage-span", "", span(GetTickCount64() - t0));
    drain();
    obs_trace("cross-waitmessage-order", "");
    // ... and for a thread message.
    PostMessageW(hT, WM_APP + 47, fam_tid, 0);
    t0 = GetTickCount64();
    b = WaitMessage();
    obs("cross-waitmessage-thread", "", b);
    obs_s("cross-waitmessage-thread-span", "", span(GetTickCount64() - t0));
    zero(&m, sizeof m);
    got = PeekMessageW(&m, 0, 0, 0, PM_REMOVE);
    obs2("cross-waitmessage-thread-got", "", got, (long long)(m.message - WM_APP));

    // A window destroyed while a send to it waits.
    struct worker d;
    zero(&d, sizeof d);
    d.ready = CreateEventW(0, TRUE, FALSE, 0);
    d.thread = CreateThread(0, 0, second_window_thread, &d, 0, 0);
    WaitForSingleObject(d.ready, 5000);
    trace_clear();
    ResetEvent(c_entered);
    PostMessageW(d.hwnd, WM_APP + 30, 0, 0);
    WaitForSingleObject(c_entered, 5000);
    res = 0xabcd;
    t0 = GetTickCount64();
    SetLastError(0xdead);
    r = SendMessageTimeoutW(d_second, WM_APP + 31, 0, 0, SMTO_NORMAL, 3000, &res);
    err = GetLastError();
    obs_re("cross-destroyed", "", r, err);
    obs_hex("cross-destroyed-result", "", res);
    obs_s("cross-destroyed-span", "", span(GetTickCount64() - t0));
    sync_posted(&d);
    obs_trace("cross-destroyed-order", "");
    stop(&d);

    // A thread that ends while a send to its window waits.
    zero(&d, sizeof d);
    start(&d, h_doomed);
    trace_clear();
    ResetEvent(c_entered);
    PostMessageW(d.hwnd, WM_APP + 32, 0, 0);
    WaitForSingleObject(c_entered, 5000);
    res = 0xabcd;
    t0 = GetTickCount64();
    SetLastError(0xdead);
    r = SendMessageTimeoutW(d.hwnd, WM_APP + 33, 0, 0, SMTO_NORMAL, 3000, &res);
    err = GetLastError();
    obs_re("cross-thread-ended", "", r, err);
    obs_hex("cross-thread-ended-result", "", res);
    obs_s("cross-thread-ended-span", "", span(GetTickCount64() - t0));
    WaitForSingleObject(d.thread, 5000);
    obs_trace("cross-thread-ended-order", "");
    obs("cross-thread-ended-iswindow", "", IsWindow(d.hwnd));
    SetLastError(0xdead);
    r = SendMessageW(d.hwnd, WM_APP + 33, 0, 0);
    obs_re("cross-thread-ended-send-after", "", r, GetLastError());
    CloseHandle(d.thread);
    CloseHandle(d.ready);

    stop(&t);
    drain();
    DestroyWindow(hA);
    CloseHandle(go);
}

// ------------------------------------------------------------ queue

static void qs(const char *name, UINT flags) {
    SetLastError(0xdead);
    DWORD s = GetQueueStatus(flags);
    DWORD e = GetLastError();
    head("queue", name);
    hex(s);
    if (e != 0xdead) {
        out(" err=");
        dec(e);
    }
    out("\n");
}

static DWORD WINAPI notify_sender(void *h) {
    SendNotifyMessageW((HWND)h, WM_APP + 50, 0, 0);
    return 0;
}

static unsigned q_sent;
static LRESULT h_queue(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)h;
    (void)w;
    (void)l;
    if (m == WM_APP + 50) {
        *def = 0;
        q_sent++;
    }
    return 0;
}

static void family_queue(void) {
    qs("fresh", QS_ALLINPUT);
    qs("fresh-again", QS_ALLINPUT);
    PostMessageW(0, WM_APP, 0, 0);
    qs("post", QS_ALLINPUT);
    qs("post-again", QS_ALLINPUT);
    MSG m;
    PeekMessageW(&m, 0, WM_APP + 90, WM_APP + 90, PM_NOREMOVE);
    qs("peek-nomatch", QS_ALLINPUT);
    PostMessageW(0, WM_APP, 0, 0);
    qs("post-second", QS_ALLINPUT);
    PeekMessageW(&m, 0, WM_APP + 90, WM_APP + 90, PM_NOREMOVE);
    qs("peek-nomatch-second", QS_ALLINPUT);
    PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    qs("peek-noremove", QS_ALLINPUT);
    PeekMessageW(&m, 0, 0, 0, PM_REMOVE);
    qs("peek-remove-one", QS_ALLINPUT);
    PeekMessageW(&m, 0, 0, 0, PM_REMOVE);
    qs("peek-remove-two", QS_ALLINPUT);
    PostMessageW(0, WM_APP, 0, 0);
    qs("post-mask-post", QS_POSTMESSAGE);
    qs("post-mask-allpost", QS_ALLPOSTMESSAGE);
    qs("post-mask-timer", QS_TIMER);
    qs("post-mask-zero", 0);
    qs("post-mask-all-bits", 0xFFFF);
    qs("post-mask-bad", 0x80000000);
    qs("post-mask-rawinput", QS_RAWINPUT);
    drain();
    obs("queue-input-state", "", GetInputState());

    PostQuitMessage(3);
    qs("quit", QS_ALLINPUT);
    zero(&m, sizeof m);
    BOOL got = PeekMessageW(&m, 0, 0, 0, PM_REMOVE);
    obs2("queue-quit-got", "", got, (long long)m.message);
    qs("quit-removed", QS_ALLINPUT);

    UINT_PTR id = SetTimer(0, 0, 10, 0);
    Sleep(80);
    qs("timer", QS_ALLINPUT);
    PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    qs("timer-peeked", QS_ALLINPUT);
    PeekMessageW(&m, 0, 0, 0, PM_REMOVE);
    qs("timer-removed", QS_ALLINPUT);
    KillTimer(0, id);
    drain();

    HWND h = mkwin(h_queue);
    drain();
    qs("window-hidden", QS_ALLINPUT);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    qs("window-shown", QS_ALLINPUT);
    qs("window-shown-paint", QS_PAINT);
    drain();
    qs("window-painted", QS_ALLINPUT);

    q_sent = 0;
    HANDLE t = CreateThread(0, 0, notify_sender, h, 0, 0);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    obs("queue-sent-ran-before", "", q_sent);
    qs("sent", QS_ALLINPUT);
    qs("sent-again", QS_ALLINPUT);
    PeekMessageW(&m, 0, WM_APP + 90, WM_APP + 90, PM_NOREMOVE);
    obs("queue-sent-ran-after-peek", "", q_sent);
    qs("sent-peeked", QS_ALLINPUT);
    DestroyWindow(h);
    drain();
}

// ------------------------------------------------------------ msgwait

static unsigned apcs;
static VOID CALLBACK count_apc(ULONG_PTR p) {
    (void)p;
    apcs++;
}

static void mw(const char *name, DWORD n, const HANDLE *hs, BOOL all, DWORD ms, DWORD mask) {
    SetLastError(0xdead);
    DWORD r = MsgWaitForMultipleObjects(n, hs, all, ms, mask);
    DWORD e = GetLastError();
    head("msgwait", name);
    hex(r);
    if (r == WAIT_FAILED) {
        out(" err=");
        dec(e);
    }
    out("\n");
}

static void mwx(const char *name, DWORD n, const HANDLE *hs, DWORD ms, DWORD mask, DWORD flags) {
    SetLastError(0xdead);
    DWORD r = MsgWaitForMultipleObjectsEx(n, hs, ms, mask, flags);
    DWORD e = GetLastError();
    head("msgwait", name);
    hex(r);
    if (r == WAIT_FAILED) {
        out(" err=");
        dec(e);
    }
    out("\n");
}

static DWORD WINAPI late_poster(void *p) {
    Sleep(150);
    PostThreadMessageW((DWORD)(ULONG_PTR)p, WM_APP + 60, 0, 0);
    return 0;
}

static HANDLE m_handles[65];

static void family_msgwait(void) {
    MSG m;
    mw("empty", 0, 0, FALSE, 0, QS_ALLINPUT);
    PostMessageW(0, WM_APP, 0, 0);
    mw("new-post", 0, 0, FALSE, 0, QS_ALLINPUT);
    mw("new-post-again", 0, 0, FALSE, 0, QS_ALLINPUT);
    mw("new-post-mask-timer", 0, 0, FALSE, 0, QS_TIMER);
    mw("new-post-mask-post", 0, 0, FALSE, 0, QS_POSTMESSAGE);
    mw("new-post-mask-allpost", 0, 0, FALSE, 0, QS_ALLPOSTMESSAGE);
    mw("new-post-mask-zero", 0, 0, FALSE, 0, 0);
    PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    mw("old-post", 0, 0, FALSE, 0, QS_ALLINPUT);
    mwx("old-post-inputavailable", 0, 0, 0, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    mwx("old-post-inputavailable-mask-timer", 0, 0, 0, QS_TIMER, MWMO_INPUTAVAILABLE);
    PostMessageW(0, WM_APP, 0, 0);
    mw("old-then-new", 0, 0, FALSE, 0, QS_ALLINPUT);
    drain();
    mwx("drained-inputavailable", 0, 0, 0, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    // A filtered peek that matches nothing.
    PostMessageW(0, WM_APP, 0, 0);
    PeekMessageW(&m, 0, WM_APP + 90, WM_APP + 90, PM_NOREMOVE);
    mw("filtered-peek-post", 0, 0, FALSE, 0, QS_POSTMESSAGE);
    mw("filtered-peek-allpost", 0, 0, FALSE, 0, QS_ALLPOSTMESSAGE);
    drain();
    // GetQueueStatus marks input seen too?
    PostMessageW(0, WM_APP, 0, 0);
    GetQueueStatus(QS_ALLINPUT);
    mw("after-getqueuestatus", 0, 0, FALSE, 0, QS_ALLINPUT);
    drain();

    // Objects and the queue.
    HANDLE e = CreateEventW(0, FALSE, TRUE, 0);
    PostMessageW(0, WM_APP, 0, 0);
    mw("event-and-input", 1, &e, FALSE, 0, QS_ALLINPUT);
    mw("event-taken-input", 1, &e, FALSE, 0, QS_ALLINPUT);
    drain();
    SetEvent(e);
    mw("waitall-event-only", 1, &e, TRUE, 0, QS_ALLINPUT);
    obs("msgwait-waitall-event-left", "", WaitForSingleObject(e, 0) == WAIT_OBJECT_0);
    SetEvent(e);
    PostMessageW(0, WM_APP, 0, 0);
    mw("waitall-event-and-input", 1, &e, TRUE, 0, QS_ALLINPUT);
    obs("msgwait-waitall-event-and-input-left", "", WaitForSingleObject(e, 0) == WAIT_OBJECT_0);
    drain();
    PostMessageW(0, WM_APP, 0, 0);
    mw("waitall-input-only", 1, &e, TRUE, 0, QS_ALLINPUT);
    drain();
    SetEvent(e);
    PostMessageW(0, WM_APP, 0, 0);
    mwx("waitall-ex", 1, &e, 0, QS_ALLINPUT, MWMO_WAITALL);
    drain();

    // Alertable waits.
    apcs = 0;
    QueueUserAPC(count_apc, GetCurrentThread(), 0);
    mwx("apc-alertable", 0, 0, 100, QS_ALLINPUT, MWMO_ALERTABLE);
    obs("msgwait-apc-alertable-ran", "", apcs);
    apcs = 0;
    QueueUserAPC(count_apc, GetCurrentThread(), 0);
    mwx("apc-not-alertable", 0, 0, 100, QS_ALLINPUT, 0);
    obs("msgwait-apc-not-alertable-ran", "", apcs);
    SleepEx(0, TRUE);
    apcs = 0;
    QueueUserAPC(count_apc, GetCurrentThread(), 0);
    PostMessageW(0, WM_APP, 0, 0);
    mwx("apc-and-input", 0, 0, 100, QS_ALLINPUT, MWMO_ALERTABLE);
    obs("msgwait-apc-and-input-ran", "", apcs);
    SleepEx(0, TRUE);
    drain();
    apcs = 0;
    QueueUserAPC(count_apc, GetCurrentThread(), 0);
    SetEvent(e);
    mwx("apc-and-event", 1, &e, 100, QS_ALLINPUT, MWMO_ALERTABLE);
    obs("msgwait-apc-and-event-ran", "", apcs);
    SleepEx(0, TRUE);
    ResetEvent(e);

    // Limits and bad handles.
    HANDLE never = CreateEventW(0, TRUE, FALSE, 0);
    for (int i = 0; i < 65; i++)
        m_handles[i] = never;
    mw("count-63", 63, m_handles, FALSE, 0, QS_ALLINPUT);
    mw("count-64", 64, m_handles, FALSE, 0, QS_ALLINPUT);
    mw("count-65", 65, m_handles, FALSE, 0, QS_ALLINPUT);
    mwx("count-64-ex", 64, m_handles, 0, QS_ALLINPUT, 0);
    mw("waitall-duplicates", 2, m_handles, TRUE, 0, QS_ALLINPUT);
    HANDLE bad = (HANDLE)(ULONG_PTR)0x1234;
    mw("bad-handle", 1, &bad, FALSE, 0, QS_ALLINPUT);
    HANDLE null = 0;
    mw("null-handle", 1, &null, FALSE, 0, QS_ALLINPUT);
    mwx("bad-flags", 0, 0, 0, QS_ALLINPUT, 0x100);
    mw("bad-mask", 0, 0, FALSE, 0, 0x80000000);
    PostMessageW(0, WM_APP, 0, 0);
    mw("bad-mask-input", 0, 0, FALSE, 0, 0x80000000);
    drain();
    HANDLE cur = GetCurrentProcess();
    mw("current-process", 1, &cur, FALSE, 0, QS_ALLINPUT);
    // A queue slot index: the result for input with three handles.
    m_handles[0] = never;
    m_handles[1] = never;
    m_handles[2] = never;
    PostMessageW(0, WM_APP, 0, 0);
    mw("input-index-three", 3, m_handles, FALSE, 0, QS_ALLINPUT);
    drain();

    // WM_QUIT.
    PostQuitMessage(1);
    mw("quit-post", 0, 0, FALSE, 0, QS_POSTMESSAGE);
    mw("quit-allinput", 0, 0, FALSE, 0, QS_ALLINPUT);
    mw("quit-timer", 0, 0, FALSE, 0, QS_TIMER);
    mwx("quit-inputavailable", 0, 0, 0, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    zero(&m, sizeof m);
    obs("msgwait-quit-get", "", GetMessageW(&m, 0, 0, 0));
    mwx("quit-taken-inputavailable", 0, 0, 0, QS_ALLINPUT, MWMO_INPUTAVAILABLE);

    // A wake from another thread, no busy loop needed on the caller's side.
    HANDLE t = CreateThread(0, 0, late_poster, (void *)(ULONG_PTR)GetCurrentThreadId(), 0, 0);
    ULONGLONG t0 = GetTickCount64();
    mw("late-post", 0, 0, FALSE, 5000, QS_POSTMESSAGE);
    obs_s("msgwait-late-post-span", "", span(GetTickCount64() - t0));
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    drain();
    t0 = GetTickCount64();
    mw("timeout-200", 0, 0, FALSE, 200, QS_ALLINPUT);
    obs_s("msgwait-timeout-200-span", "", span(GetTickCount64() - t0));
    // An event set by another thread while the queue is quiet.
    CloseHandle(e);
    CloseHandle(never);
}

// ------------------------------------------------------------ timer

static unsigned tm_calls, tm_forged;
static HWND tm_hwnd;
static UINT tm_msg;
static UINT_PTR tm_id;
static DWORD tm_time;
static unsigned tm_wndproc_timer;

static LRESULT h_timer(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)h;
    (void)l;
    if (m == WM_TIMER) {
        *def = 0;
        tm_wndproc_timer++;
        trx("timer", w);
        return 0;
    }
    if (m >= WM_APP + 60 && m < WM_APP + 70) {
        *def = 0;
        trx("post", m - WM_APP);
    }
    return 0;
}

static VOID CALLBACK tproc(HWND h, UINT m, UINT_PTR id, DWORD time) {
    tm_calls++;
    tm_hwnd = h;
    tm_msg = m;
    tm_id = id;
    tm_time = time;
}

static VOID CALLBACK forged_proc(HWND h, UINT m, UINT_PTR id, DWORD time) {
    (void)h;
    (void)m;
    (void)id;
    (void)time;
    tm_forged++;
}

static unsigned count_timers(HWND h, WPARAM id) {
    MSG m;
    unsigned n = 0;
    while (PeekMessageW(&m, h, WM_TIMER, WM_TIMER, PM_REMOVE))
        if (m.wParam == id)
            n++;
    return n;
}

static DWORD WINAPI other_window_thread(void *p) {
    HWND *out_h = (HWND *)p;
    *out_h = mkwin(0);
    Sleep(1500);
    DestroyWindow(*out_h);
    return 0;
}

static void family_timer(void) {
    HWND h = mkwin(h_timer);
    drain();
    SetLastError(0xdead);
    obs_re("timer-set", "", (long long)SetTimer(h, 7, 50, 0), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-set-again", "", (long long)SetTimer(h, 7, 50, 0), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-set-zero-id", "", (long long)SetTimer(h, 0, 50, 0), GetLastError());
    UINT_PTR t1 = SetTimer(0, 0, 50, 0);
    UINT_PTR t2 = SetTimer(0, 0, 50, 0);
    obs_s("timer-thread-id", "", t1 ? "nonzero" : "zero");
    obs_s("timer-thread-id-second", "", t2 == t1 ? "same" : t2 ? "different" : "zero");
    UINT_PTR t3 = SetTimer(0, t1, 60, 0);
    obs_s("timer-thread-replace", "", t3 == t1 ? "same" : t3 ? "different" : "zero");
    UINT_PTR t4 = SetTimer(0, 0x1234, 50, 0);
    obs_s("timer-thread-chosen", "", t4 == 0x1234 ? "chosen" : t4 ? "generated" : "zero");
    SetLastError(0xdead);
    obs_re("timer-set-invalid", "", (long long)SetTimer((HWND)(ULONG_PTR)0x1234, 1, 10, 0), GetLastError());
    HWND other = 0;
    HANDLE t = CreateThread(0, 0, other_window_thread, &other, 0, 0);
    Sleep(200);
    SetLastError(0xdead);
    obs_re("timer-set-other-thread", "", (long long)SetTimer(other, 1, 10, 0), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-kill-other-thread", "", KillTimer(other, 1), GetLastError());
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    SetLastError(0xdead);
    obs_re("timer-kill", "", KillTimer(h, 7), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-kill-again", "", KillTimer(h, 7), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-kill-unknown", "", KillTimer(h, 99), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-kill-thread", "", KillTimer(0, t1), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-kill-thread-again", "", KillTimer(0, t1), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-kill-thread-with-window-arg", "", KillTimer(h, t2), GetLastError());
    KillTimer(0, t2);
    KillTimer(0, t4);
    KillTimer(h, 0);
    SetLastError(0xdead);
    obs_re("timer-kill-invalid", "", KillTimer((HWND)(ULONG_PTR)0x1234, 1), GetLastError());
    drain();

    // Coalescing: many expirations, one WM_TIMER.
    SetTimer(h, 8, 10, 0);
    Sleep(200);
    obs("timer-coalesced", "", count_timers(h, 8));
    obs("timer-coalesced-right-after", "", count_timers(h, 8));
    KillTimer(h, 8);

    // The message itself.
    SetTimer(h, 9, 10, 0);
    Sleep(60);
    MSG m;
    zero(&m, sizeof m);
    BOOL got = PeekMessageW(&m, h, WM_TIMER, WM_TIMER, PM_REMOVE);
    obs("timer-msg-got", "", got);
    obs_hex("timer-msg-wparam", "", m.wParam);
    obs_hex("timer-msg-lparam", "", (unsigned long long)m.lParam);
    obs_s("timer-msg-hwnd", "", m.hwnd == h ? "window" : "other");
    KillTimer(h, 9);

    // Priority against posted messages.
    trace_clear();
    SetTimer(h, 10, 10, 0);
    Sleep(60);
    PostMessageW(h, WM_APP + 60, 0, 0);
    PostMessageW(h, WM_APP + 61, 0, 0);
    while (PeekMessageW(&m, h, 0, 0, PM_REMOVE)) {
        DispatchMessageW(&m);
        if (m.message == WM_TIMER)
            break;
    }
    KillTimer(h, 10);
    drain();
    obs_trace("timer-order-posted", "");

    // PM_NOREMOVE leaves it; KillTimer removes a pending one.
    SetTimer(h, 11, 10, 0);
    Sleep(60);
    obs("timer-noremove", "", PeekMessageW(&m, h, WM_TIMER, WM_TIMER, PM_NOREMOVE));
    obs("timer-noremove-then-remove", "", PeekMessageW(&m, h, WM_TIMER, WM_TIMER, PM_REMOVE));
    KillTimer(h, 11);
    SetTimer(h, 12, 10, 0);
    Sleep(60);
    KillTimer(h, 12);
    obs("timer-killed-pending", "", PeekMessageW(&m, h, WM_TIMER, WM_TIMER, PM_REMOVE));

    // A thread timer's message.
    UINT_PTR tid = SetTimer(0, 0, 10, 0);
    Sleep(60);
    zero(&m, sizeof m);
    got = PeekMessageW(&m, (HWND)-1, WM_TIMER, WM_TIMER, PM_REMOVE);
    obs("timer-thread-msg-got-minus-one", "", got);
    if (!got) {
        zero(&m, sizeof m);
        got = PeekMessageW(&m, 0, WM_TIMER, WM_TIMER, PM_REMOVE);
    }
    obs("timer-thread-msg-got", "", got);
    obs_s("timer-thread-msg-hwnd", "", m.hwnd ? "window" : "null");
    obs_s("timer-thread-msg-wparam", "", m.wParam == tid ? "id" : "other");
    KillTimer(0, tid);

    // A timer procedure.
    tm_calls = 0;
    tm_wndproc_timer = 0;
    trace_clear();
    SetTimer(h, 13, 10, tproc);
    Sleep(60);
    zero(&m, sizeof m);
    got = PeekMessageW(&m, h, WM_TIMER, WM_TIMER, PM_REMOVE);
    obs("timer-proc-msg", "", got);
    obs_s("timer-proc-lparam", "", m.lParam == (LPARAM)tproc ? "proc" : m.lParam ? "other" : "zero");
    LRESULT r = DispatchMessageW(&m);
    obs_hex("timer-proc-dispatch", "", (unsigned long long)r);
    obs2("timer-proc-calls", "", tm_calls, tm_wndproc_timer);
    if (tm_calls) {
        obs_s("timer-proc-hwnd", "", tm_hwnd == h ? "window" : "other");
        obs_hex("timer-proc-msg-arg", "", tm_msg);
        obs_hex("timer-proc-id", "", tm_id);
        obs_s("timer-proc-time", "", tm_time == m.time ? "same" : "other");
    }
    KillTimer(h, 13);
    // A thread timer with a procedure: DispatchMessage of the null-hwnd message.
    tm_calls = 0;
    tid = SetTimer(0, 0, 10, tproc);
    Sleep(60);
    zero(&m, sizeof m);
    got = PeekMessageW(&m, 0, WM_TIMER, WM_TIMER, PM_REMOVE);
    r = DispatchMessageW(&m);
    obs2("timer-thread-proc", "", got, tm_calls);
    obs_s("timer-thread-proc-lparam", "", m.lParam == (LPARAM)tproc ? "proc" : m.lParam ? "other" : "zero");
    KillTimer(0, tid);
    // A forged WM_TIMER with a procedure nobody registered.
    tm_forged = 0;
    tm_wndproc_timer = 0;
    zero(&m, sizeof m);
    m.hwnd = h;
    m.message = WM_TIMER;
    m.wParam = 77;
    m.lParam = (LPARAM)forged_proc;
    SetLastError(0xdead);
    r = DispatchMessageW(&m);
    obs_re("timer-forged-dispatch", "", (long long)r, GetLastError());
    obs2("timer-forged-calls", "", tm_forged, tm_wndproc_timer);
    // A forged WM_TIMER that names a registered procedure.
    tm_calls = 0;
    SetTimer(h, 14, 100000, tproc);
    m.wParam = 14;
    m.lParam = (LPARAM)tproc;
    r = DispatchMessageW(&m);
    obs2("timer-forged-registered", "", tm_calls, tm_wndproc_timer);
    KillTimer(h, 14);
    trace_clear();

    // A destroyed window's timers.
    HWND x = mkwin(h_timer);
    SetTimer(x, 1, 10, 0);
    DestroyWindow(x);
    Sleep(60);
    obs("timer-destroyed-window", "", PeekMessageW(&m, 0, WM_TIMER, WM_TIMER, PM_REMOVE));
    SetLastError(0xdead);
    obs_re("timer-destroyed-kill", "", KillTimer(x, 1), GetLastError());

    // Elapse limits.
    SetLastError(0xdead);
    obs_re("timer-zero-elapse", "", (long long)SetTimer(h, 15, 0, 0), GetLastError());
    SetLastError(0xdead);
    obs_re("timer-huge-elapse", "", (long long)SetTimer(h, 16, 0x80000000u, 0), GetLastError());
    KillTimer(h, 15);
    KillTimer(h, 16);
    drain();
    DestroyWindow(h);
    drain();
}

// ------------------------------------------------------------ paint

static int paint_mode;  // 0 DefWindowProc validates, 1 ignore
static unsigned paints;
static LRESULT h_paint(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)l;
    if (m == WM_PAINT) {
        paints++;
        tr("paint");
        if (paint_mode == 1)
            *def = 0;
        return 0;
    }
    if (m == WM_TIMER) {
        *def = 0;
        trx("timer", w);
        KillTimer(h, w);
        return 0;
    }
    if (m >= WM_APP + 70 && m < WM_APP + 80) {
        *def = 0;
        trx("post", m - WM_APP);
    }
    return 0;
}

/// Take messages for `h` and thread messages, dispatch them, trace them,
/// until none is left or `limit` were taken.
static void paint_drain(HWND h, unsigned limit) {
    MSG m;
    for (unsigned i = 0; i < limit; i++) {
        if (!PeekMessageW(&m, 0, 0, 0, PM_REMOVE))
            return;
        if (m.message == WM_QUIT) {
            tr("quit");
            continue;
        }
        if (m.hwnd != h && m.hwnd != 0)
            continue;
        if (m.message != WM_PAINT && m.message != WM_TIMER && !(m.message >= WM_APP + 70 && m.message < WM_APP + 80))
            continue;
        DispatchMessageW(&m);
    }
}

static void family_paint(void) {
    MSG m;
    HWND h = mkwin(h_paint);
    drain();
    obs("paint-hidden", "", PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_NOREMOVE));
    ShowWindow(h, SW_SHOWNOACTIVATE);
    obs_hex("paint-shown-status", "", GetQueueStatus(QS_PAINT));
    obs("paint-shown-peek", "", PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_NOREMOVE));
    obs("paint-shown-peek-again", "", PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_NOREMOVE));
    zero(&m, sizeof m);
    BOOL got = PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_REMOVE);
    obs("paint-remove", "", got);
    obs2("paint-params", "", (long long)m.wParam, (long long)m.lParam);
    obs("paint-removed-again", "", PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_NOREMOVE));
    // Removing it does not validate; an ignored one comes back.
    paint_mode = 1;
    paints = 0;
    zero(&m, sizeof m);
    if (PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_REMOVE))
        DispatchMessageW(&m);
    obs("paint-ignored-again", "", PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_NOREMOVE));
    paint_mode = 0;
    if (PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_REMOVE))
        DispatchMessageW(&m);
    obs("paint-validated", "", PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_NOREMOVE));
    obs("paint-dispatched", "", paints);
    drain();

    // Hidden after it became invalid: no WM_PAINT.
    ShowWindow(h, SW_HIDE);
    drain();
    ShowWindow(h, SW_SHOWNOACTIVATE);
    ShowWindow(h, SW_HIDE);
    obs("paint-hidden-again", "", PeekMessageW(&m, h, WM_PAINT, WM_PAINT, PM_NOREMOVE));
    drain();

    // Priority: posted, paint, timer.
    trace_clear();
    ShowWindow(h, SW_SHOWNOACTIVATE);
    SetTimer(h, 1, 10, 0);
    Sleep(60);
    PostMessageW(h, WM_APP + 70, 0, 0);
    paint_drain(h, 40);
    KillTimer(h, 1);
    obs_trace("paint-order", "");
    // A filter that names WM_TIMER skips a pending paint.
    ShowWindow(h, SW_HIDE);
    drain();
    ShowWindow(h, SW_SHOWNOACTIVATE);
    SetTimer(h, 2, 10, 0);
    Sleep(60);
    zero(&m, sizeof m);
    got = PeekMessageW(&m, 0, WM_TIMER, WM_TIMER, PM_REMOVE);
    obs2("paint-filter-timer", "", got, (long long)m.message);
    KillTimer(h, 2);
    drain();
    // Paint and quit.
    trace_clear();
    ShowWindow(h, SW_HIDE);
    drain();
    ShowWindow(h, SW_SHOWNOACTIVATE);
    PostQuitMessage(5);
    paint_drain(h, 40);
    obs_trace("paint-quit-order", "");
    // Paint, quit and a posted message: GetMessage's order.
    trace_clear();
    ShowWindow(h, SW_HIDE);
    drain();
    ShowWindow(h, SW_SHOWNOACTIVATE);
    PostQuitMessage(6);
    PostMessageW(h, WM_APP + 71, 0, 0);
    for (int i = 0; i < 20; i++) {
        zero(&m, sizeof m);
        BOOL g = GetMessageW(&m, 0, 0, 0);
        if (g == 0) {
            tr("quit");
            break;
        }
        if (m.hwnd == h && (m.message == WM_PAINT || m.message == WM_APP + 71))
            DispatchMessageW(&m);
    }
    paint_drain(h, 40);
    obs_trace("paint-get-order", "");
    // A destroyed window's pending paint.
    ShowWindow(h, SW_HIDE);
    drain();
    ShowWindow(h, SW_SHOWNOACTIVATE);
    DestroyWindow(h);
    obs("paint-destroyed", "", PeekMessageW(&m, 0, WM_PAINT, WM_PAINT, PM_REMOVE));
    drain();
}

// ------------------------------------------------------------ modal

static int modal_on;
static HWND mo_h, mo_h2;
static HANDLE mo_send_now;

static LRESULT h_modal(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)l;
    switch (m) {
    case WM_APP + 80: {
        *def = 0;
        tr("enter");
        modal_on = 1;
        PostMessageW(h, WM_APP + 81, 0, 0);
        MSG msg;
        while (modal_on) {
            BOOL g = GetMessageW(&msg, 0, 0, 0);
            if (g <= 0) {
                trx("modal-get", (unsigned long long)(long long)g);
                break;
            }
            DispatchMessageW(&msg);
        }
        tr("leave");
        return 80;
    }
    case WM_APP + 81:
        *def = 0;
        tr("81");
        PostMessageW(mo_h2, WM_APP + 85, 0, 0);
        trx("destroy2", DestroyWindow(mo_h2));
        SetEvent(mo_send_now);
        return 0;
    case WM_APP + 84:
        *def = 0;
        trx("sent84flags", InSendMessageEx(0));
        PostMessageW(h, WM_APP + 82, 0, 0);
        return 84;
    case WM_APP + 82:
        *def = 0;
        tr("82");
        SetTimer(h, 5, 10, 0);
        return 0;
    case WM_APP + 85:
        *def = 0;
        tr("85");
        return 0;
    case WM_TIMER:
        *def = 0;
        trx("timer", w);
        KillTimer(h, w);
        modal_on = 0;
        return 0;
    case WM_DESTROY:
        tr(h == mo_h2 ? "destroy-h2" : "destroy-h");
        return 0;
    }
    return 0;
}

static DWORD_PTR mo_sender_got;
static DWORD WINAPI modal_sender(void *p) {
    (void)p;
    WaitForSingleObject(mo_send_now, 5000);
    DWORD_PTR r = 0;
    SendMessageTimeoutW(mo_h, WM_APP + 84, 0, 0, SMTO_NORMAL, 3000, &r);
    mo_sender_got = r;
    return 0;
}

static void family_modal(void) {
    mo_send_now = CreateEventW(0, TRUE, FALSE, 0);
    mo_h = mkwin(h_modal);
    mo_h2 = mkwin(h_modal);
    drain();
    trace_clear();
    HANDLE t = CreateThread(0, 0, modal_sender, 0, 0, 0);
    LRESULT r = SendMessageW(mo_h, WM_APP + 80, 0, 0);
    obs_hex("modal-result", "", (unsigned long long)r);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    obs_hex("modal-sender-got", "", mo_sender_got);
    obs_trace("modal-order", "");
    // A message posted to a window before its destruction.
    HWND x = mkwin(h_modal);
    PostMessageW(x, WM_APP + 85, 0, 0);
    trace_clear();
    DestroyWindow(x);
    MSG m;
    zero(&m, sizeof m);
    BOOL got = PeekMessageW(&m, 0, WM_APP + 85, WM_APP + 85, PM_REMOVE);
    obs("modal-posted-to-destroyed", "", got);
    if (got) {
        obs_s("modal-posted-to-destroyed-hwnd", "", m.hwnd == x ? "destroyed" : "other");
        SetLastError(0xdead);
        r = DispatchMessageW(&m);
        obs_re("modal-posted-to-destroyed-dispatch", "", r, GetLastError());
    }
    obs_trace("modal-destroyed-order", "");
    // The quit inside a nested loop.
    PostQuitMessage(9);
    zero(&m, sizeof m);
    obs("modal-nested-quit", "", GetMessageW(&m, 0, 0, 0));
    obs("modal-nested-quit-code", "", (long long)m.wParam);
    DestroyWindow(mo_h);
    CloseHandle(mo_send_now);
    drain();
}

// ------------------------------------------------------------ aw

static unsigned char a_bytes[64];
static unsigned a_len;
static WCHAR w_units[64];
static unsigned w_len;
static WPARAM aw_w;
static const char *aw_seen;

static void take_a(const char *s) {
    a_len = 0;
    while (s && s[a_len] && a_len < 63) {
        a_bytes[a_len] = (unsigned char)s[a_len];
        a_len++;
    }
}

static void take_w(const WCHAR *s) {
    w_len = 0;
    while (s && s[w_len] && w_len < 63) {
        w_units[w_len] = s[w_len];
        w_len++;
    }
}

static LRESULT CALLBACK proc_a(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_NCCREATE:
        aw_seen = "A";
        take_a(((CREATESTRUCTA *)l)->lpszName);
        break;
    case WM_SETTEXT:
        aw_seen = "A";
        aw_w = w;
        take_a((const char *)l);
        return TRUE;
    case WM_GETTEXT: {
        aw_seen = "A";
        aw_w = w;
        static const char t[] = "ab\xe9";
        char *d = (char *)l;
        unsigned i = 0;
        for (; i < 3 && i + 1 < w; i++)
            d[i] = t[i];
        if (w)
            d[i] = 0;
        return i;
    }
    case WM_GETTEXTLENGTH:
        aw_seen = "A";
        return 3;
    case WM_CHAR:
        aw_seen = "A";
        aw_w = w;
        return 0;
    case WM_APP + 90:
        aw_seen = "A";
        aw_w = w;
        return (LRESULT)l;
    }
    return DefWindowProcA(h, m, w, l);
}

static LRESULT CALLBACK proc_w2(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_NCCREATE:
        aw_seen = "W";
        take_w(((CREATESTRUCTW *)l)->lpszName);
        break;
    case WM_SETTEXT:
        aw_seen = "W";
        aw_w = w;
        take_w((const WCHAR *)l);
        return TRUE;
    case WM_GETTEXT: {
        aw_seen = "W";
        aw_w = w;
        static const WCHAR t[] = L"abé";
        WCHAR *d = (WCHAR *)l;
        unsigned i = 0;
        for (; i < 3 && i + 1 < w; i++)
            d[i] = t[i];
        if (w)
            d[i] = 0;
        return i;
    }
    case WM_GETTEXTLENGTH:
        aw_seen = "W";
        return 3;
    case WM_CHAR:
        aw_seen = "W";
        aw_w = w;
        return 0;
    case WM_APP + 90:
        aw_seen = "W";
        aw_w = w;
        return (LRESULT)l;
    }
    return DefWindowProcW(h, m, w, l);
}

static void obs_a(const char *a, const char *b) {
    head(a, b);
    out(aw_seen ? aw_seen : "none");
    out(" ");
    put_bytes(a_bytes, a_len);
    out("\n");
    aw_seen = 0;
    a_len = 0;
}

static void obs_w(const char *a, const char *b) {
    head(a, b);
    out(aw_seen ? aw_seen : "none");
    out(" ");
    put_name(w_units, w_len);
    out("\n");
    aw_seen = 0;
    w_len = 0;
}

static void obs_aw(const char *a, const char *b, unsigned long long r) {
    head(a, b);
    out(aw_seen ? aw_seen : "none");
    out(" w=");
    hex(aw_w);
    out(" r=");
    hex(r);
    out("\n");
    aw_seen = 0;
    aw_w = 0;
}

static const char *proc_rel(LONG_PTR v, void *proc) {
    if (v == (LONG_PTR)proc)
        return "proc";
    return v ? "other" : "zero";
}

static HWND aw_target;
static DWORD WINAPI aw_sender(void *p) {
    (void)p;
    SendMessageW(aw_target, WM_SETTEXT, 0, (LPARAM)L"cé");
    return 0;
}

static void family_aw(void) {
    obs("aw-acp", "", GetACP());
    WNDCLASSEXA ca;
    zero(&ca, sizeof ca);
    ca.cbSize = sizeof ca;
    ca.lpfnWndProc = proc_a;
    ca.hInstance = inst;
    ca.lpszClassName = "M9MsgA";
    SetLastError(0xdead);
    ATOM aa = RegisterClassExA(&ca);
    obs_re("aw-register-ex-a", "", aa != 0, GetLastError());
    WNDCLASSW cw;
    zero(&cw, sizeof cw);
    cw.lpfnWndProc = proc_w2;
    cw.hInstance = inst;
    cw.lpszClassName = L"M9MsgW2";
    SetLastError(0xdead);
    ATOM aw = RegisterClassW(&cw);
    obs_re("aw-register-w", "", aw != 0, GetLastError());
    WNDCLASSA ca2;
    zero(&ca2, sizeof ca2);
    ca2.lpfnWndProc = proc_a;
    ca2.hInstance = inst;
    ca2.lpszClassName = "M9MsgW2";
    SetLastError(0xdead);
    obs_re("aw-register-a-same-name", "", RegisterClassA(&ca2) != 0, GetLastError());
    ca2.lpszClassName = "M9MsgA2";
    SetLastError(0xdead);
    ATOM aa2 = RegisterClassA(&ca2);
    obs_re("aw-register-a", "", aa2 != 0, GetLastError());

    // Creation names.
    HWND ha = CreateWindowExW(0, L"M9MsgA", L"té中", WS_OVERLAPPED, 0, 0, 50, 50, 0, 0, inst, 0);
    obs_a("aw-create-w-of-a", "");
    HWND hw = CreateWindowExA(0, "M9MsgW2", "t\xe9", WS_OVERLAPPED, 0, 0, 50, 50, 0, 0, inst, 0);
    obs_w("aw-create-a-of-w", "");
    HWND ha2 = CreateWindowExA(0, "M9MsgA2", "u\xe9", WS_OVERLAPPED, 0, 0, 50, 50, 0, 0, inst, 0);
    obs_a("aw-create-a-of-a", "");
    obs2("aw-is-unicode", "", IsWindowUnicode(ha), IsWindowUnicode(hw));
    obs("aw-is-unicode-invalid", "", IsWindowUnicode((HWND)(ULONG_PTR)0x1234));
    drain();

    // Procedure values.
    obs_s("aw-long-w-of-a", "", proc_rel(GetWindowLongPtrW(ha, GWLP_WNDPROC), proc_a));
    obs_s("aw-long-a-of-a", "", proc_rel(GetWindowLongPtrA(ha, GWLP_WNDPROC), proc_a));
    obs_s("aw-long-w-of-w", "", proc_rel(GetWindowLongPtrW(hw, GWLP_WNDPROC), proc_w2));
    obs_s("aw-long-a-of-w", "", proc_rel(GetWindowLongPtrA(hw, GWLP_WNDPROC), proc_w2));
    obs_s("aw-class-w-of-a", "", proc_rel((LONG_PTR)GetClassLongPtrW(ha, GCLP_WNDPROC), proc_a));
    obs_s("aw-class-a-of-a", "", proc_rel((LONG_PTR)GetClassLongPtrA(ha, GCLP_WNDPROC), proc_a));
    obs_s("aw-class-a-of-w", "", proc_rel((LONG_PTR)GetClassLongPtrA(hw, GCLP_WNDPROC), proc_w2));
    LONG_PTR handle_w = GetWindowLongPtrW(ha, GWLP_WNDPROC);
    LONG_PTR handle_a = GetWindowLongPtrA(hw, GWLP_WNDPROC);
    obs_s("aw-long-w-of-a-stable", "", GetWindowLongPtrW(ha, GWLP_WNDPROC) == handle_w ? "same" : "other");
    obs_s("aw-long-w-of-a-equals-class", "",
          (LONG_PTR)GetClassLongPtrW(ha, GCLP_WNDPROC) == handle_w ? "same" : "other");
    obs_hex("aw-long-w-of-a-high", "", (unsigned long long)handle_w >> 16);
    obs_hex("aw-long-a-of-w-high", "", (unsigned long long)handle_a >> 16);
    obs_s("aw-long-handles-equal", "", handle_a == handle_w ? "same" : "other");
    obs("aw-get-long-a-style-equal", "", GetWindowLongA(ha, GWL_STYLE) == GetWindowLongW(ha, GWL_STYLE));
    obs("aw-get-class-a-atom", "", GetClassLongA(ha, GCW_ATOM) == aa);

    // CallWindowProc with the handles and with the procedures.
    aw_seen = 0;
    LRESULT r = CallWindowProcW((WNDPROC)handle_w, ha, WM_SETTEXT, 0, (LPARAM)L"xé中");
    obs_a("aw-callproc-w-handle-of-a", "");
    obs("aw-callproc-w-handle-of-a-result", "", r);
    r = CallWindowProcA((WNDPROC)handle_a, hw, WM_SETTEXT, 0, (LPARAM) "x\xe9");
    obs_w("aw-callproc-a-handle-of-w", "");
    r = CallWindowProcW(proc_a, ha, WM_APP + 90, 5, 6);
    obs_aw("aw-callproc-w-direct-a", "", (unsigned long long)r);
    r = CallWindowProcW(proc_w2, hw, WM_SETTEXT, 0, (LPARAM)L"y");
    obs_w("aw-callproc-w-direct-w", "");
    r = CallWindowProcA(proc_a, ha, WM_SETTEXT, 0, (LPARAM) "z");
    obs_a("aw-callproc-a-direct-a", "");
    SetLastError(0xdead);
    r = CallWindowProcW(0, ha, WM_APP + 90, 1, 2);
    obs_re("aw-callproc-null", "", r, GetLastError());

    // Text messages across the boundary.
    r = SendMessageW(ha, WM_SETTEXT, 0, (LPARAM)L"sé中");
    obs_a("aw-send-w-settext-to-a", "");
    r = SendMessageA(hw, WM_SETTEXT, 0, (LPARAM) "s\xe9");
    obs_w("aw-send-a-settext-to-w", "");
    r = SendMessageA(ha, WM_SETTEXT, 0, (LPARAM) "s\xe9");
    obs_a("aw-send-a-settext-to-a", "");
    r = SendMessageW(hw, WM_SETTEXT, 0, (LPARAM)L"sé");
    obs_w("aw-send-w-settext-to-w", "");
    static WCHAR gw[16];
    static char ga[16];
    for (int i = 0; i < 16; i++) {
        gw[i] = 0x7777;
        ga[i] = 0x77;
    }
    r = SendMessageW(ha, WM_GETTEXT, 10, (LPARAM)gw);
    head("aw-send-w-gettext-from-a", "");
    out(aw_seen ? aw_seen : "none");
    out(" w=");
    hex(aw_w);
    out(" r=");
    dec(r);
    out(" ");
    put_name(gw, 6);
    out("\n");
    aw_seen = 0;
    for (int i = 0; i < 16; i++)
        gw[i] = 0x7777;
    r = SendMessageW(ha, WM_GETTEXT, 2, (LPARAM)gw);
    head("aw-send-w-gettext-from-a-short", "");
    out(aw_seen ? aw_seen : "none");
    out(" w=");
    hex(aw_w);
    out(" r=");
    dec(r);
    out(" ");
    put_name(gw, 4);
    out("\n");
    aw_seen = 0;
    r = SendMessageA(hw, WM_GETTEXT, 10, (LPARAM)ga);
    head("aw-send-a-gettext-from-w", "");
    out(aw_seen ? aw_seen : "none");
    out(" w=");
    hex(aw_w);
    out(" r=");
    dec(r);
    out(" ");
    put_bytes((unsigned char *)ga, 6);
    out("\n");
    aw_seen = 0;
    for (int i = 0; i < 16; i++)
        ga[i] = 0x77;
    r = SendMessageA(hw, WM_GETTEXT, 2, (LPARAM)ga);
    head("aw-send-a-gettext-from-w-short", "");
    out(aw_seen ? aw_seen : "none");
    out(" w=");
    hex(aw_w);
    out(" r=");
    dec(r);
    out(" ");
    put_bytes((unsigned char *)ga, 4);
    out("\n");
    aw_seen = 0;
    obs("aw-send-w-gettextlength-from-a", "", SendMessageW(ha, WM_GETTEXTLENGTH, 0, 0));
    obs("aw-send-a-gettextlength-from-w", "", SendMessageA(hw, WM_GETTEXTLENGTH, 0, 0));
    aw_seen = 0;

    // Characters.
    r = SendMessageW(ha, WM_CHAR, 0xe9, 0);
    obs_aw("aw-send-w-char-to-a", "", (unsigned long long)r);
    r = SendMessageW(ha, WM_CHAR, 0x4e2d, 0);
    obs_aw("aw-send-w-char-cjk-to-a", "", (unsigned long long)r);
    r = SendMessageW(ha, WM_CHAR, 0x20ac, 0);
    obs_aw("aw-send-w-char-euro-to-a", "", (unsigned long long)r);
    r = SendMessageA(hw, WM_CHAR, 0xe9, 0);
    obs_aw("aw-send-a-char-to-w", "", (unsigned long long)r);
    r = SendMessageA(hw, WM_CHAR, 0x80, 0);
    obs_aw("aw-send-a-char-80-to-w", "", (unsigned long long)r);
    r = SendMessageA(hw, WM_CHAR, 0x1e9, 0);
    obs_aw("aw-send-a-char-high-to-w", "", (unsigned long long)r);
    r = SendMessageA(hw, WM_APP + 90, (WPARAM)0x1122334455667788ull, (LPARAM)0x99aabbccddeeff00ull);
    obs_aw("aw-send-a-other-to-w", "", (unsigned long long)r);
    // Posted characters: converted when taken.
    MSG m;
    PostMessageA(hw, WM_CHAR, 0xe9, 0);
    zero(&m, sizeof m);
    GetMessageW(&m, hw, WM_CHAR, WM_CHAR);
    obs_hex("aw-post-a-char-get-w", "", m.wParam);
    DispatchMessageW(&m);
    obs_aw("aw-post-a-char-get-w-dispatch", "", 0);
    PostMessageW(hw, WM_CHAR, 0xe9, 0);
    zero(&m, sizeof m);
    GetMessageA(&m, hw, WM_CHAR, WM_CHAR);
    obs_hex("aw-post-w-char-get-a", "", m.wParam);
    DispatchMessageA(&m);
    obs_aw("aw-post-w-char-get-a-dispatch-a", "", 0);
    PostMessageW(ha, WM_CHAR, 0x4e2d, 0);
    zero(&m, sizeof m);
    GetMessageA(&m, ha, WM_CHAR, WM_CHAR);
    obs_hex("aw-post-w-cjk-get-a", "", m.wParam);
    DispatchMessageA(&m);
    obs_aw("aw-post-w-cjk-get-a-dispatch", "", 0);
    PostMessageA(ha, WM_CHAR, 0xe9, 0);
    zero(&m, sizeof m);
    PeekMessageA(&m, ha, WM_CHAR, WM_CHAR, PM_REMOVE);
    obs_hex("aw-post-a-char-peek-a", "", m.wParam);
    DispatchMessageW(&m);
    obs_aw("aw-post-a-char-peek-a-dispatch-w", "", 0);
    PostThreadMessageA(GetCurrentThreadId(), WM_CHAR, 0xe9, 0);
    zero(&m, sizeof m);
    PeekMessageW(&m, (HWND)-1, WM_CHAR, WM_CHAR, PM_REMOVE);
    obs_hex("aw-post-thread-a-char-peek-w", "", m.wParam);

    // Changing the procedure changes the window's character set.
    LONG_PTR old = SetWindowLongPtrW(ha, GWLP_WNDPROC, (LONG_PTR)proc_w2);
    obs_s("aw-set-w-proc-old", "", old == handle_w ? "handle" : proc_rel(old, proc_a));
    obs("aw-set-w-proc-unicode", "", IsWindowUnicode(ha));
    r = SendMessageA(ha, WM_SETTEXT, 0, (LPARAM) "q\xe9");
    obs_w("aw-set-w-proc-send-a", "");
    old = SetWindowLongPtrA(ha, GWLP_WNDPROC, (LONG_PTR)proc_a);
    obs_s("aw-set-a-proc-old", "", proc_rel(old, proc_w2));
    obs("aw-set-a-proc-unicode", "", IsWindowUnicode(ha));
    old = SetWindowLongPtrA(hw, GWLP_WNDPROC, (LONG_PTR)proc_a);
    obs_s("aw-set-a-proc-of-w-old", "", old == handle_a ? "handle" : proc_rel(old, proc_w2));
    obs("aw-set-a-proc-of-w-unicode", "", IsWindowUnicode(hw));
    SetWindowLongPtrW(hw, GWLP_WNDPROC, (LONG_PTR)proc_w2);
    obs("aw-restored-unicode", "", IsWindowUnicode(hw));

    // A send from another thread converts too.
    aw_target = ha;
    HANDLE t = CreateThread(0, 0, aw_sender, 0, 0, 0);
    while (WaitForSingleObject(t, 0) != WAIT_OBJECT_0)
        MsgWaitForMultipleObjects(1, &t, FALSE, 5000, QS_ALLINPUT), drain();
    CloseHandle(t);
    obs_a("aw-cross-thread-w-to-a", "");

    DestroyWindow(ha);
    DestroyWindow(hw);
    DestroyWindow(ha2);
    SetLastError(0xdead);
    obs_re("aw-unregister-a", "", UnregisterClassA("M9MsgA", inst), GetLastError());
    SetLastError(0xdead);
    obs_re("aw-unregister-a-again", "", UnregisterClassA("M9MsgA", inst), GetLastError());
    SetLastError(0xdead);
    obs_re("aw-unregister-w-of-a2", "", UnregisterClassW(L"M9MsgA2", inst), GetLastError());
    UnregisterClassW(L"M9MsgW2", inst);
    drain();
}

// ------------------------------------------------------------ com

static unsigned com_posted, com_sent;
static LRESULT h_com(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)h;
    (void)w;
    (void)l;
    if (m >= WM_APP + 100 && m < WM_APP + 110) {
        *def = 0;
        if (m == WM_APP + 103)
            com_sent++;
        else
            com_posted++;
        trx("com", m - WM_APP);
        return m - WM_APP;
    }
    return 0;
}

static HWND com_target;
static DWORD WINAPI com_sender(void *p) {
    Sleep(80);
    DWORD_PTR r = 0;
    LRESULT ok = SendMessageTimeoutW(com_target, WM_APP + 103, 0, 0, SMTO_NORMAL, 2000, &r);
    *(LRESULT *)p = ok ? (LRESULT)r : -1;
    return 0;
}

static DWORD WINAPI com_setter(void *e) {
    Sleep(100);
    SetEvent((HANDLE)e);
    return 0;
}

static void cowait(const char *name, DWORD flags, DWORD ms, HANDLE e) {
    DWORD idx = 0x5555;
    HRESULT hr = CoWaitForMultipleHandles(flags, ms, 1, &e, &idx);
    head("com", name);
    hex((unsigned)hr);
    out(" ");
    hex(idx);
    out("\n");
}

static int com_sta;
static void com_begin(void) {
    obs_hex("com-init", com_sta ? "sta" : "mta",
            (unsigned)CoInitializeEx(0, com_sta ? COINIT_APARTMENTTHREADED : COINIT_MULTITHREADED));
}

static void com_posted_case(const char *name, DWORD flags, int old) {
    com_begin();
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    HWND h = mkwin(h_com);
    drain();
    com_posted = 0;
    PostMessageW(h, WM_APP + 100, 0, 0);
    if (old) {
        MSG m;
        PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE);
    }
    cowait(name, flags, 200, e);
    obs("com-dispatched", name, com_posted);
    drain();
    DestroyWindow(h);
    CloseHandle(e);
    CoUninitialize();
}

static void com_none(void) {
    com_posted_case(com_sta ? "sta-noflags" : "mta-noflags", 0, 0);
}
static void com_calls(void) {
    com_posted_case(com_sta ? "sta-calls" : "mta-calls", COWAIT_DISPATCH_CALLS, 0);
}
static void com_window(void) {
    com_posted_case(com_sta ? "sta-window" : "mta-window", COWAIT_DISPATCH_WINDOW_MESSAGES, 0);
}
static void com_calls_window(void) {
    com_posted_case(com_sta ? "sta-calls-window" : "mta-calls-window",
                    COWAIT_DISPATCH_CALLS | COWAIT_DISPATCH_WINDOW_MESSAGES, 0);
}
static void com_inputavailable(void) {
    com_posted_case(com_sta ? "sta-inputavailable-old" : "mta-inputavailable-old", COWAIT_INPUTAVAILABLE, 1);
}
static void com_inputavailable_new(void) {
    com_posted_case(com_sta ? "sta-inputavailable-new" : "mta-inputavailable-new", COWAIT_INPUTAVAILABLE, 0);
}

static void com_sent_case(void) {
    com_begin();
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    HWND h = mkwin(h_com);
    com_target = h;
    drain();
    com_sent = 0;
    LRESULT got = 0;
    HANDLE t = CreateThread(0, 0, com_sender, &got, 0, 0);
    const char *name = com_sta ? "sta-sent" : "mta-sent";
    cowait(name, 0, 400, e);
    obs("com-ran", name, com_sent);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    obs("com-result", name, got);
    drain();
    DestroyWindow(h);
    CloseHandle(e);
    CoUninitialize();
}

static void com_event_later(void) {
    com_begin();
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    HWND h = mkwin(h_com);
    drain();
    com_posted = 0;
    PostMessageW(h, WM_APP + 104, 0, 0);
    HANDLE t = CreateThread(0, 0, com_setter, e, 0, 0);
    const char *name = com_sta ? "sta-event-later" : "mta-event-later";
    cowait(name, COWAIT_DISPATCH_CALLS | COWAIT_DISPATCH_WINDOW_MESSAGES, 2000, e);
    obs("com-dispatched", name, com_posted);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    drain();
    DestroyWindow(h);
    CloseHandle(e);
    CoUninitialize();
}

static void com_thread_message(void) {
    com_begin();
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    PostThreadMessageW(GetCurrentThreadId(), WM_APP + 105, 0, 0);
    const char *name = com_sta ? "sta-thread-message" : "mta-thread-message";
    cowait(name, COWAIT_DISPATCH_CALLS | COWAIT_DISPATCH_WINDOW_MESSAGES, 200, e);
    MSG m;
    zero(&m, sizeof m);
    obs("com-left", name, PeekMessageW(&m, (HWND)-1, WM_APP + 105, WM_APP + 105, PM_REMOVE));
    drain();
    CloseHandle(e);
    CoUninitialize();
}

/// Each COM case in a family of its own: a case that does not end is an
/// observation (family-timeout) and the next case still runs.
static void run_com(void) {
    static void (*const cases[])(void) = {com_none, com_calls, com_window, com_calls_window,
                                         com_inputavailable_new, com_sent_case, com_event_later, com_thread_message,
                                         com_inputavailable};
    static const char *const names[] = {"com-none", "com-calls", "com-window", "com-calls-window",
                                        "com-inputavailable-new", "com-sent", "com-event-later",
                                        "com-thread-message", "com-inputavailable"};
    if (!ole32_) {
        obs_s("com-ole32", "", "absent");
        return;
    }
    for (int sta = 1; sta >= 0; sta--) {
        com_sta = sta;
        for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++)
            family(names[i], cases[i]);
    }
}

// ------------------------------------------------------------ fatal

#define RAISE_CODE 0xE0000023u
static int fatal_n;
static LRESULT h_raise(HWND h, UINT m, WPARAM w, LPARAM l, int *def) {
    (void)h;
    (void)w;
    (void)l;
    if (m == WM_APP + 120 || (m == WM_CREATE && fatal_n == 4)) {
        *def = 0;
        out("observe fatal-raising\n");
        RaiseException(RAISE_CODE, 0, 0, 0);
        out("observe fatal-after-raise\n");
        return 0;
    }
    return 0;
}

static VOID CALLBACK raise_tproc(HWND h, UINT m, UINT_PTR id, DWORD t) {
    (void)h;
    (void)m;
    (void)id;
    (void)t;
    out("observe fatal-timer-raising\n");
    RaiseException(RAISE_CODE, 0, 0, 0);
}

static HWND fatal_target;
static HANDLE fatal_ready;
static DWORD WINAPI fatal_receiver(void *p) {
    (void)p;
    fatal_target = mkwin(h_raise);
    SetEvent(fatal_ready);
    MSG m;
    __try {
        while (GetMessageW(&m, 0, 0, 0) > 0)
            DispatchMessageW(&m);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("fatal-caught-receiver", "", GetExceptionCode());
    }
    return 0;
}

static void fatal_case(int n) {
    fatal_n = n;
    HWND h = n == 4 ? 0 : mkwin(h_raise);
    MSG m;
    LRESULT r = 0;
    switch (n) {
    case 1:
        PostMessageW(h, WM_APP + 120, 0, 0);
        PeekMessageW(&m, h, WM_APP + 120, WM_APP + 120, PM_REMOVE);
        __try {
            r = DispatchMessageW(&m);
            obs_hex("fatal-dispatch-returned", "", (unsigned long long)r);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("fatal-caught-dispatch", "", GetExceptionCode());
        }
        break;
    case 2:
        __try {
            r = SendMessageW(h, WM_APP + 120, 0, 0);
            obs_hex("fatal-send-returned", "", (unsigned long long)r);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("fatal-caught-send", "", GetExceptionCode());
        }
        break;
    case 3: {
        fatal_ready = CreateEventW(0, TRUE, FALSE, 0);
        HANDLE t = CreateThread(0, 0, fatal_receiver, 0, 0, 0);
        WaitForSingleObject(fatal_ready, 5000);
        DWORD_PTR res = 0xabcd;
        SetLastError(0xdead);
        __try {
            r = SendMessageTimeoutW(fatal_target, WM_APP + 120, 0, 0, SMTO_NORMAL, 3000, &res);
            obs_re("fatal-cross-send-returned", "", r, GetLastError());
            obs_hex("fatal-cross-send-result", "", res);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("fatal-caught-cross-sender", "", GetExceptionCode());
        }
        DWORD w = WaitForSingleObject(t, 3000);
        obs_s("fatal-cross-receiver-ended", "", w == WAIT_OBJECT_0 ? "yes" : "no");
        break;
    }
    case 4:
        __try {
            h = mkwin(h_raise);
            obs_s("fatal-create-returned", "", h ? "window" : "null");
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("fatal-caught-create", "", GetExceptionCode());
        }
        break;
    case 5:
        SetTimer(h, 1, 10, raise_tproc);
        Sleep(60);
        PeekMessageW(&m, h, WM_TIMER, WM_TIMER, PM_REMOVE);
        __try {
            r = DispatchMessageW(&m);
            obs_hex("fatal-timer-dispatch-returned", "", (unsigned long long)r);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("fatal-caught-timer", "", GetExceptionCode());
        }
        break;
    case 6:
        PostMessageW(h, WM_APP + 120, 0, 0);
        PeekMessageW(&m, h, WM_APP + 120, WM_APP + 120, PM_REMOVE);
        DispatchMessageW(&m);
        break;
    }
}

static void family_fatal(void) {
    static WCHAR cmd[MAX_PATH + 32];
    for (int n = 1; n <= 6; n++) {
        WCHAR *d = wput(cmd, L"\"");
        GetModuleFileNameW(0, d, MAX_PATH);
        d = wput(d + wlen(d), L"\" fatal ");
        wnum(d, n);
        STARTUPINFOW si;
        zero(&si, sizeof si);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
        si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
        si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
        SetHandleInformation(si.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        SetHandleInformation(si.hStdError, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        PROCESS_INFORMATION pi;
        zero(&pi, sizeof pi);
        char t[4] = {(char)('0' + n), 0};
        out("observe fatal-begin ");
        out(t);
        out("\n");
        if (!CreateProcessW(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
            obs("fatal-create-error", t, GetLastError());
            continue;
        }
        DWORD exit = 0;
        if (WaitForSingleObject(pi.hProcess, 20000) != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 1);
        GetExitCodeProcess(pi.hProcess, &exit);
        obs_hex("fatal-exit", t, exit);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
}

// ------------------------------------------------------------ main

static const char *guard_name;
static void (*guard_fn)(void);
static void guarded(void) {
    __try {
        guard_fn();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("family-exception", guard_name, GetExceptionCode());
    }
}
static int fam(const char *name, void (*f)(void)) {
    guard_name = name;
    guard_fn = f;
    return family(name, guarded);
}

static int has_word(const WCHAR *cl, const char *w) {
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j])
            return (int)i + (int)j;
    }
    return 0;
}

void entry(void) {
    InitializeCriticalSection(&tlock);
    user32_ = LoadLibraryW(L"user32.dll");
    ole32_ = LoadLibraryW(L"ole32.dll");
    inst = GetModuleHandleW(0);
    busy_in = CreateEventW(0, TRUE, FALSE, 0);
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc_w;
    wc.hInstance = inst;
    wc.lpszClassName = L"M9MsgW";
    const WCHAR *cl = GetCommandLineW();
    int at = has_word(cl, "fatal ");
    if (at) {
        RegisterClassExW(&wc);
        fatal_case(cl[at] - '0');
        out("observe fatal-returned\n");
        ExitProcess(0);
    }
    obs_s("user32", "", user32_ ? "loaded" : "absent");
    obs("register", "", RegisterClassExW(&wc) != 0);
    if (fam("exports", family_exports) && fam("send", family_send) && fam("cross", family_cross) &&
        fam("queue", family_queue) && fam("msgwait", family_msgwait) && fam("timer", family_timer) &&
        fam("paint", family_paint) && fam("modal", family_modal) && fam("aw", family_aw) &&
        fam("fatal", family_fatal)) {
        run_com();
        out("observe done\n");
    }
    ExitProcess(0);
}
