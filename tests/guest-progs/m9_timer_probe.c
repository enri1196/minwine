// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 08 follow-up (D345, D346): an observation-only probe of the timer
// rows Task 08 left out, on native Windows: the ANSI waitable-timer forms,
// NtQueryTimer, NtSetTimerEx, NtCreateTimer2/NtSetTimer2/NtCancelTimer2,
// NtSetTimerResolution (with NtQueryTimerResolution), the ntdll timer
// queues (RtlCreateTimerQueue and the rest) and kernel32's timer-queue
// functions. No verdict and no golden: every line is "observe <name>
// <value...>" and the program exits 0. Times print as ranges ("lt-10ms",
// "1s-10s"), counts as numbers, NTSTATUS values in hex. Every function past
// kernel32's waitable timers is resolved at run time ("observe missing
// <name>"). The timer2 prototypes are a guess (the public phnt
// declarations, not Microsoft documentation): their family runs last, and
// its lines are what decides whether minwine implements them.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// ansi, query, setex, resolution, queue, queue-delete, queue-change,
// queue-race, rtl, timer2.

#include "m9probe.h"

static HMODULE ntdll_, k32_;

typedef NTSTATUS(NTAPI *query_timer_fn)(HANDLE, ULONG, PVOID, ULONG, PULONG);
typedef NTSTATUS(NTAPI *set_timer_ex_fn)(HANDLE, ULONG, PVOID, ULONG);
typedef NTSTATUS(NTAPI *create_timer2_fn)(PHANDLE, PVOID, POBJECT_ATTRIBUTES, ULONG, ACCESS_MASK);
typedef NTSTATUS(NTAPI *set_timer2_fn)(HANDLE, PLARGE_INTEGER, PLARGE_INTEGER, PVOID);
typedef NTSTATUS(NTAPI *cancel_timer2_fn)(HANDLE, PVOID);
typedef NTSTATUS(NTAPI *set_res_fn)(ULONG, BOOLEAN, PULONG);
typedef NTSTATUS(NTAPI *query_res_fn)(PULONG, PULONG, PULONG);
typedef NTSTATUS(NTAPI *set_timer_fn)(HANDLE, PLARGE_INTEGER, PVOID, PVOID, BOOLEAN, LONG, PBOOLEAN);
typedef NTSTATUS(NTAPI *rtl_create_queue_fn)(PHANDLE);
typedef NTSTATUS(NTAPI *rtl_create_timer_fn)(HANDLE, PHANDLE, WAITORTIMERCALLBACK, PVOID, ULONG, ULONG, ULONG);
typedef NTSTATUS(NTAPI *rtl_update_timer_fn)(HANDLE, HANDLE, ULONG, ULONG);
typedef NTSTATUS(NTAPI *rtl_delete_timer_fn)(HANDLE, HANDLE, HANDLE);
typedef NTSTATUS(NTAPI *rtl_delete_queue_fn)(HANDLE);
typedef NTSTATUS(NTAPI *rtl_delete_queue_ex_fn)(HANDLE, HANDLE);
typedef NTSTATUS(NTAPI *delay_fn)(BOOLEAN, PLARGE_INTEGER);

#define NF(type, name) ((type)(void *)resolve(ntdll_, #name))
#define KF(name) ((__typeof__(&name))(void *)resolve(k32_, #name))

/// `body` with an exception caught: "observe <name>-exception <code>".
#define GUARD(name, body)                                                                                              \
    __try {                                                                                                            \
        body;                                                                                                          \
    } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                           \
        obs_hex(name, "exception", GetExceptionCode());                                                                \
    }

#define CreateTimerQueue(...) KF(CreateTimerQueue)(__VA_ARGS__)
#define CreateTimerQueueTimer(...) KF(CreateTimerQueueTimer)(__VA_ARGS__)
#define ChangeTimerQueueTimer(...) KF(ChangeTimerQueueTimer)(__VA_ARGS__)
#define DeleteTimerQueueTimer(...) KF(DeleteTimerQueueTimer)(__VA_ARGS__)
#define DeleteTimerQueue(...) KF(DeleteTimerQueue)(__VA_ARGS__)
#define DeleteTimerQueueEx(...) KF(DeleteTimerQueueEx)(__VA_ARGS__)

static void pname(WCHAR *d, const char *tag) {
    d = wput(d, L"mwtimer-");
    d = wnum(d, GetCurrentProcessId());
    *d++ = '-';
    while (*tag)
        *d++ = (WCHAR)*tag++;
    *d = 0;
}

static void aname(char *d, const char *tag) {
    const char *p = "mwtimera-";
    while (*p)
        *d++ = *p++;
    unsigned long long v = GetCurrentProcessId();
    char t[24];
    int n = 0;
    do {
        t[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        *d++ = t[--n];
    *d++ = '-';
    while (*tag)
        *d++ = *tag++;
    *d = 0;
}

/// A duration in 100 ns units as a range.
static const char *range(long long t) {
    long long a = t < 0 ? -t : t;
    const char *s = a == 0                ? "zero"
                    : a < 10000           ? "lt-1ms"
                    : a < 100000          ? "1ms-10ms"
                    : a < 1000000         ? "10ms-100ms"
                    : a < 10000000        ? "100ms-1s"
                    : a < 100000000       ? "1s-10s"
                    : a < 1000000000      ? "10s-100s"
                    : a < 864000000000ll  ? "100s-1d"
                                          : "gt-1d";
    return s;
}

static const char *sign(long long t) {
    return t < 0 ? "negative" : t == 0 ? "zero" : "positive";
}

static void type_name(const char *a, HANDLE h) {
    static unsigned char tb[1024];
    ULONG len = 0;
    NTSTATUS s = NtQueryObject(h, ObjectTypeInformation, tb, sizeof tb, &len);
    head(a, "");
    hex((unsigned)s);
    if (s == 0) {
        UNICODE_STRING *u = (UNICODE_STRING *)tb;
        out(" ");
        put_name(u->Buffer, u->Length / 2);
    }
    out("\n");
}

static DWORD wait0(HANDLE h, DWORD ms) {
    return WaitForSingleObject(h, ms);
}

// ------------------------------------------------------------ ansi

static void family_ansi(void) {
    char n1[96], n2[96];
    aname(n1, "a");
    aname(n2, "b");
    HANDLE a = KF(CreateWaitableTimerA)(0, TRUE, n1);
    obs2("ansi-create", "", a != 0, GetLastError());
    HANDLE again = KF(CreateWaitableTimerA)(0, FALSE, n1);
    obs2("ansi-create-again", "", again != 0, GetLastError());
    HANDLE o = KF(OpenWaitableTimerA)(TIMER_ALL_ACCESS, FALSE, n1);
    obs2("ansi-open", "", o != 0, GetLastError());
    // The same object under the Unicode name.
    WCHAR wn[96];
    for (unsigned i = 0;; i++) {
        wn[i] = (WCHAR)(unsigned char)n1[i];
        if (!n1[i])
            break;
    }
    HANDLE ow = OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, wn);
    obs2("ansi-open-w", "", ow != 0, GetLastError());
    LARGE_INTEGER due;
    due.QuadPart = -10000; // 1 ms
    SetWaitableTimer(a, &due, 0, 0, 0, FALSE);
    obs("ansi-signalled-through-open", "", wait0(o, 2000));
    SetLastError(0);
    HANDLE none = KF(OpenWaitableTimerA)(TIMER_ALL_ACCESS, FALSE, n2);
    obs2("ansi-open-missing", "", none != 0, GetLastError());
    SetLastError(0);
    HANDLE nul = KF(OpenWaitableTimerA)(TIMER_ALL_ACCESS, FALSE, 0);
    obs2("ansi-open-null-name", "", nul != 0, GetLastError());
    SetLastError(0);
    HANDLE ex = KF(CreateWaitableTimerExA)(0, n2, CREATE_WAITABLE_TIMER_MANUAL_RESET, TIMER_ALL_ACCESS);
    obs2("ansi-createex", "", ex != 0, GetLastError());
    SetLastError(0);
    HANDLE ex2 = KF(CreateWaitableTimerExA)(0, n2, 0, SYNCHRONIZE);
    obs2("ansi-createex-again", "", ex2 != 0, GetLastError());
    obs_hex("ansi-createex-again-access", "", granted(ex2));
    SetLastError(0);
    HANDLE ex3 = KF(CreateWaitableTimerExA)(0, 0, 0, TIMER_ALL_ACCESS);
    obs2("ansi-createex-unnamed", "", ex3 != 0, GetLastError());
    // Auto-reset: one wait takes the signal.
    SetWaitableTimer(ex3, &due, 0, 0, 0, FALSE);
    DWORD w1 = wait0(ex3, 2000), w2 = wait0(ex3, 50);
    obs2("ansi-createex-auto-waits", "", w1, w2);
    SetLastError(0);
    HANDLE hr = KF(CreateWaitableTimerExA)(0, 0, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    obs2("ansi-createex-high-resolution", "", hr != 0, GetLastError());
    SetLastError(0);
    HANDLE bad = KF(CreateWaitableTimerExA)(0, 0, 0x4, TIMER_ALL_ACCESS);
    obs2("ansi-createex-bad-flags", "", bad != 0, GetLastError());
    SetLastError(0);
    HANDLE slash = KF(CreateWaitableTimerA)(0, TRUE, "mw\\bad");
    obs2("ansi-create-backslash", "", slash != 0, GetLastError());
    SetLastError(0);
    HANDLE local = KF(CreateWaitableTimerA)(0, TRUE, "Local\\mwtimer-probe-local");
    obs2("ansi-create-local", "", local != 0, GetLastError());
    // A name another object type holds.
    char en[96];
    aname(en, "event");
    HANDLE ev = CreateEventA(0, TRUE, FALSE, en);
    SetLastError(0);
    HANDLE clash = KF(CreateWaitableTimerA)(0, TRUE, en);
    obs2("ansi-create-event-name", "", clash != 0, GetLastError());
    SetLastError(0);
    HANDLE clash2 = KF(OpenWaitableTimerA)(TIMER_ALL_ACCESS, FALSE, en);
    obs2("ansi-open-event-name", "", clash2 != 0, GetLastError());
    // A non-ASCII name (code page 1252) and its Unicode form.
    SetLastError(0);
    HANDLE na = KF(CreateWaitableTimerA)(0, TRUE, "mwtimer-caf\xe9");
    obs2("ansi-create-nonascii", "", na != 0, GetLastError());
    HANDLE nw = OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, L"mwtimer-café");
    obs2("ansi-open-nonascii-w", "", nw != 0, GetLastError());
    HANDLE hs[] = {a, again, o, ow, ex, ex2, ex3, hr, local, ev, na, nw};
    for (unsigned i = 0; i < sizeof hs / sizeof hs[0]; i++)
        if (hs[i])
            CloseHandle(hs[i]);
}

// ------------------------------------------------------------ query

static unsigned char qbuf[64] __attribute__((aligned(16)));

static void query(const char *name, HANDLE h, ULONG cls, void *buf, ULONG len) {
    ULONG ret = 0xdead;
    fill(qbuf, sizeof qbuf, 0xAA);
    NTSTATUS s = NF(query_timer_fn, NtQueryTimer)(h, cls, buf, len, &ret);
    head("query", name);
    hex((unsigned)s);
    out(" ret=");
    dec(ret == 0xdead ? -1 : (long long)ret);
    if (s == 0 && buf == qbuf) {
        long long rem = *(long long *)qbuf;
        out(" remaining=");
        out(sign(rem));
        out(",");
        out(range(rem));
        out(" state=");
        dec(qbuf[8]);
        out(" pad=");
        put_hexbytes(qbuf + 9, 7);
    }
    out("\n");
}

static void family_query(void) {
    HANDLE t = CreateWaitableTimerW(0, TRUE, 0);
    query("never-set", t, 0, qbuf, 16);
    LARGE_INTEGER due;
    due.QuadPart = -50000000; // 5 s
    SetWaitableTimer(t, &due, 0, 0, 0, FALSE);
    query("pending-5s", t, 0, qbuf, 16);
    due.QuadPart = -10000; // 1 ms
    SetWaitableTimer(t, &due, 0, 0, 0, FALSE);
    wait0(t, 2000);
    query("expired", t, 0, qbuf, 16);
    Sleep(200);
    query("expired-200ms-later", t, 0, qbuf, 16);
    due.QuadPart = -50000000;
    SetWaitableTimer(t, &due, 0, 0, 0, FALSE);
    CancelWaitableTimer(t);
    query("cancelled", t, 0, qbuf, 16);
    // Absolute due time, 3 s ahead.
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    due.QuadPart = (long long)(((unsigned long long)ft.dwHighDateTime << 32) | ft.dwLowDateTime) + 30000000;
    SetWaitableTimer(t, &due, 0, 0, 0, FALSE);
    query("absolute-3s", t, 0, qbuf, 16);
    // Periodic: after the first period.
    due.QuadPart = -10000;
    SetWaitableTimer(t, &due, 1000, 0, 0, FALSE);
    wait0(t, 2000);
    Sleep(20);
    query("periodic-1s-after-first", t, 0, qbuf, 16);
    CancelWaitableTimer(t);
    // Lengths, classes, pointers.
    query("len0", t, 0, qbuf, 0);
    query("len15", t, 0, qbuf, 15);
    query("len17", t, 0, qbuf, 17);
    query("len32", t, 0, qbuf, 32);
    query("class1", t, 0x1, qbuf, 16);
    query("class2", t, 0x2, qbuf, 16);
    query("unaligned", t, 0, qbuf + 1, 16);
    query("unaligned4", t, 0, qbuf + 4, 16);
    query("null-buffer", t, 0, 0, 16);
    query("null-buffer-len0", t, 0, 0, 0);
    query("bad-buffer", t, 0, (void *)0x10, 16);
    ULONG ret0 = 0;
    NS("query-null-retlen", "", NF(query_timer_fn, NtQueryTimer)(t, 0, qbuf, 16, 0));
    NS("query-bad-retlen", "", NF(query_timer_fn, NtQueryTimer)(t, 0, qbuf, 16, (PULONG)0x10));
    (void)ret0;
    // Handles.
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    query("event-handle", ev, 0, qbuf, 16);
    query("bad-handle", (HANDLE)0x1234, 0, qbuf, 16);
    query("null-handle", 0, 0, qbuf, 16);
    query("process-pseudo", GetCurrentProcess(), 0, qbuf, 16);
    query("thread-pseudo", GetCurrentThread(), 0, qbuf, 16);
    WCHAR n[96];
    pname(n, "q");
    HANDLE named = CreateWaitableTimerW(0, TRUE, n);
    HANDLE sync = OpenWaitableTimerW(SYNCHRONIZE, FALSE, n);
    HANDLE qs = OpenWaitableTimerW(TIMER_QUERY_STATE, FALSE, n);
    HANDLE ms = OpenWaitableTimerW(TIMER_MODIFY_STATE, FALSE, n);
    query("access-synchronize", sync, 0, qbuf, 16);
    query("access-query-state", qs, 0, qbuf, 16);
    query("access-modify-state", ms, 0, qbuf, 16);
    // Closed handle.
    HANDLE c = CreateWaitableTimerW(0, TRUE, 0);
    CloseHandle(c);
    query("closed-handle", c, 0, qbuf, 16);
    CloseHandle(ev);
    CloseHandle(named);
    CloseHandle(sync);
    CloseHandle(qs);
    CloseHandle(ms);
    CloseHandle(t);
}

// ------------------------------------------------------------ setex

typedef struct {
    LARGE_INTEGER DueTime;
    PVOID TimerApcRoutine;
    PVOID TimerContext;
    PVOID WakeContext;
    ULONG Period;
    ULONG TolerableDelay;
    PBOOLEAN PreviousState;
} COALESCABLE;

static volatile LONG apc_count;
static volatile ULONG_PTR apc_ctx;
static void NTAPI timer_apc(PVOID ctx, ULONG low, LONG high) {
    (void)low;
    (void)high;
    apc_ctx = (ULONG_PTR)ctx;
    InterlockedIncrement(&apc_count);
}

static void setex(const char *name, HANDLE h, ULONG cls, void *info, ULONG len) {
    NTSTATUS s = NF(set_timer_ex_fn, NtSetTimerEx)(h, cls, info, len);
    obs_hex("setex", name, (unsigned)s);
}

static void family_setex(void) {
    HANDLE t = CreateWaitableTimerW(0, TRUE, 0);
    COALESCABLE c;
    BOOLEAN prev = 0x55;
    zero(&c, sizeof c);
    c.DueTime.QuadPart = -10000;
    c.PreviousState = &prev;
    obs("setex-sizeof", "", sizeof c);
    setex("basic", t, 0, &c, sizeof c);
    obs_hex("setex-basic-previous", "", prev);
    obs("setex-basic-wait", "", wait0(t, 2000));
    prev = 0x55;
    c.DueTime.QuadPart = -50000000;
    setex("over-signalled", t, 0, &c, sizeof c);
    obs_hex("setex-over-signalled-previous", "", prev);
    obs("setex-over-signalled-wait", "", wait0(t, 50));
    query("after-setex-5s", t, 0, qbuf, 16);
    prev = 0x55;
    c.DueTime.QuadPart = -10000;
    setex("over-pending", t, 0, &c, sizeof c);
    obs_hex("setex-over-pending-previous", "", prev);
    wait0(t, 2000);
    // Tolerable delay and period.
    c.DueTime.QuadPart = -10000;
    c.Period = 50;
    c.TolerableDelay = 1000;
    c.PreviousState = 0;
    setex("period-tolerable", t, 0, &c, sizeof c);
    query("after-setex-period", t, 0, qbuf, 16);
    CancelWaitableTimer(t);
    c.Period = 0;
    c.TolerableDelay = 0;
    // An APC.
    c.TimerApcRoutine = (PVOID)timer_apc;
    c.TimerContext = (PVOID)0x1234;
    apc_count = 0;
    setex("apc", t, 0, &c, sizeof c);
    wait0(t, 2000);
    SleepEx(500, TRUE);
    obs2("setex-apc-delivered", "", apc_count, apc_ctx == 0x1234);
    c.TimerApcRoutine = 0;
    // A wake context.
    struct {
        ULONG Version;
        ULONG Flags;
        UNICODE_STRING SimpleString;
        unsigned char rest[32];
    } wake;
    zero(&wake, sizeof wake);
    c.WakeContext = &wake;
    setex("wake-context-zero", t, 0, &c, sizeof c);
    wake.Version = POWER_REQUEST_CONTEXT_VERSION;
    wake.Flags = POWER_REQUEST_CONTEXT_SIMPLE_STRING;
    wake.SimpleString.Buffer = (PWSTR)L"probe";
    wake.SimpleString.Length = 10;
    wake.SimpleString.MaximumLength = 12;
    setex("wake-context-simple", t, 0, &c, sizeof c);
    c.WakeContext = 0;
    CancelWaitableTimer(t);
    // Lengths and classes.
    setex("len0", t, 0, &c, 0);
    setex("len-minus1", t, 0, &c, sizeof c - 1);
    setex("len-plus1", t, 0, &c, sizeof c + 1);
    setex("len-plus8", t, 0, &c, sizeof c + 8);
    setex("null-info", t, 0, 0, sizeof c);
    setex("null-info-len0", t, 0, 0, 0);
    setex("class1", t, 1, &c, sizeof c);
    setex("class2", t, 2, &c, sizeof c);
    setex("class3", t, 3, &c, sizeof c);
    setex("class1-len0", t, 1, 0, 0);
    setex("unaligned", t, 0, (char *)&c + 1, sizeof c);
    CancelWaitableTimer(t);
    // Handles and access.
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    setex("event-handle", ev, 0, &c, sizeof c);
    setex("bad-handle", (HANDLE)0x1234, 0, &c, sizeof c);
    WCHAR n[96];
    pname(n, "sx");
    HANDLE named = CreateWaitableTimerW(0, TRUE, n);
    HANDLE qs = OpenWaitableTimerW(TIMER_QUERY_STATE | SYNCHRONIZE, FALSE, n);
    HANDLE ms = OpenWaitableTimerW(TIMER_MODIFY_STATE, FALSE, n);
    setex("access-query-state", qs, 0, &c, sizeof c);
    setex("access-modify-state", ms, 0, &c, sizeof c);
    CancelWaitableTimer(named);
    // NtSetTimer's own answers to compare.
    LARGE_INTEGER due;
    due.QuadPart = -10000;
    NS("settimer-access-query-state", "", NF(set_timer_fn, NtSetTimer)(qs, &due, 0, 0, FALSE, 0, 0));
    NS("settimer-negative-period", "", NF(set_timer_fn, NtSetTimer)(t, &due, 0, 0, FALSE, -1, 0));
    c.Period = 0x80000000;
    setex("negative-period", t, 0, &c, sizeof c);
    CancelWaitableTimer(t);
    CloseHandle(ev);
    CloseHandle(named);
    CloseHandle(qs);
    CloseHandle(ms);
    CloseHandle(t);
}

// ------------------------------------------------------------ resolution

static void family_resolution(void) {
    ULONG mn = 0, mx = 0, cur = 0;
    NTSTATUS s = NF(query_res_fn, NtQueryTimerResolution)(&mn, &mx, &cur);
    head("res-query", "");
    hex((unsigned)s);
    out(" min=");
    dec(mn);
    out(" max=");
    dec(mx);
    out(" current-le-min=");
    dec(cur <= mn);
    out(" current-ge-max=");
    dec(cur >= mx);
    out("\n");
    ULONG base = cur;
    NS("res-query-null", "", NF(query_res_fn, NtQueryTimerResolution)(0, &mx, &cur));
    NS("res-query-null-current", "", NF(query_res_fn, NtQueryTimerResolution)(&mn, &mx, 0));
    set_res_fn set = NF(set_res_fn, NtSetTimerResolution);
    ULONG c = 0xdead;
    s = set(10000, FALSE, &c);
    head("res-release-unset", "");
    hex((unsigned)s);
    out(" current=");
    out(c == 0xdead ? "unchanged" : c == base ? "base" : num(c));
    out("\n");
    c = 0xdead;
    s = set(10000, TRUE, &c);
    head("res-set-1ms", "");
    hex((unsigned)s);
    out(" current=");
    out(c == 0xdead ? "unchanged" : c <= 10000 ? "le-1ms" : "gt-1ms");
    out("\n");
    ULONG q1 = 0;
    NF(query_res_fn, NtQueryTimerResolution)(&mn, &mx, &q1);
    obs_s("res-query-after-set", "", q1 <= 10000 ? "le-1ms" : "gt-1ms");
    c = 0xdead;
    s = set(10000, TRUE, &c);
    obs_hex("res-set-1ms-again", "", (unsigned)s);
    c = 0xdead;
    s = set(1, TRUE, &c);
    head("res-set-100ns", "");
    hex((unsigned)s);
    out(" current=");
    out(c == 0xdead ? "unchanged" : c == mx ? "max" : c < mx ? "below-max" : "above-max");
    out("\n");
    c = 0xdead;
    s = set(100000000, TRUE, &c);
    head("res-set-10s", "");
    hex((unsigned)s);
    out(" current=");
    out(c == 0xdead ? "unchanged" : c == mn ? "min" : c > mn ? "above-min" : "below-min");
    out("\n");
    for (int i = 0; i < 4; i++) {
        c = 0xdead;
        s = set(10000, FALSE, &c);
        head("res-release", num(i));
        hex((unsigned)s);
        out(" current=");
        out(c == 0xdead ? "unchanged" : c == base ? "base" : c <= 10000 ? "le-1ms" : "other");
        out("\n");
    }
    // Release with another value than the one set.
    set(5000, TRUE, &c);
    c = 0xdead;
    s = set(20000, FALSE, &c);
    obs_hex("res-release-other-value", "", (unsigned)s);
    s = set(5000, FALSE, &c);
    obs_hex("res-release-after-other-value", "", (unsigned)s);
    NS("res-set-null-current", "", set(10000, TRUE, 0));
    NS("res-release-null-current", "", set(10000, FALSE, 0));
    NS("res-set-bad-current", "", set(10000, TRUE, (PULONG)0x10));
    NS("res-release-after-bad", "", set(10000, FALSE, &c));
    // A sleep's length with 1 ms asked.
    set(10000, TRUE, &c);
    DWORD t0 = GetTickCount();
    for (int i = 0; i < 20; i++)
        Sleep(1);
    DWORD dt = GetTickCount() - t0;
    obs_s("res-sleep1-x20", "", dt < 100 ? "lt-100ms" : dt < 400 ? "100ms-400ms" : "ge-400ms");
    set(10000, FALSE, &c);
}

// ------------------------------------------------------------ queues

typedef struct {
    volatile LONG count;
    volatile LONG fired_flag;
    volatile ULONG_PTR param;
    volatile DWORD tid[4];
    DWORD sleep_ms;
    HANDLE self_queue;
    HANDLE self_timer;
    volatile LONG self_delete_result;
    volatile LONG self_delete_error;
    volatile LONG running;
    volatile LONG after_delete;
    volatile LONG deleted;
} CB;

static void CALLBACK cb_fn(PVOID p, BOOLEAN fired) {
    CB *c = (CB *)p;
    if (c->deleted)
        InterlockedIncrement(&c->after_delete);
    InterlockedIncrement(&c->running);
    LONG n = InterlockedIncrement(&c->count);
    c->fired_flag = fired;
    c->param = (ULONG_PTR)p;
    if (n <= 4)
        c->tid[n - 1] = GetCurrentThreadId();
    if (c->sleep_ms)
        Sleep(c->sleep_ms);
    InterlockedDecrement(&c->running);
}

static void CALLBACK cb_self_delete(PVOID p, BOOLEAN fired) {
    CB *c = (CB *)p;
    (void)fired;
    LONG n = InterlockedIncrement(&c->count);
    if (n == 1) {
        for (int i = 0; i < 3000 && !c->self_timer; i++)
            Sleep(1);
        SetLastError(0);
        BOOL r = DeleteTimerQueueTimer(c->self_queue, c->self_timer, 0);
        c->self_delete_error = (LONG)GetLastError();
        c->self_delete_result = r;
    }
}

/// Until the callback runs (at most 3 s).
static void wait_running(CB *c) {
    for (int i = 0; i < 3000 && !c->running; i++)
        Sleep(1);
}

static void zero_cb(CB *c) {
    zero(c, sizeof *c);
}

static const char *tid_rel(DWORD t) {
    return t == 0 ? "none" : t == GetCurrentThreadId() ? "caller" : "other";
}

static CB cbs[8];

static void family_queue(void) {
    SetLastError(0);
    HANDLE q = CreateTimerQueue();
    obs2("q-create", "", q != 0, GetLastError());
    CB *c = &cbs[0];
    zero_cb(c);
    HANDLE t = 0;
    SetLastError(0);
    BOOL r = CreateTimerQueueTimer(&t, q, cb_fn, c, 50, 0, WT_EXECUTEDEFAULT);
    obs2("q-timer-create", "", r, GetLastError());
    obs("q-timer-handle", "", t != 0);
    obs("q-timer-not-yet", "", c->count);
    Sleep(400);
    head("q-oneshot", "");
    dec(c->count);
    out(" fired=");
    dec(c->fired_flag);
    out(" param=");
    dec(c->param == (ULONG_PTR)c);
    out(" thread=");
    out(tid_rel(c->tid[0]));
    out("\n");
    RE("q-timer-delete-fired", "", DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE));
    // Periodic.
    c = &cbs[1];
    zero_cb(c);
    r = CreateTimerQueueTimer(&t, q, cb_fn, c, 10, 25, WT_EXECUTEDEFAULT);
    Sleep(300);
    RE("q-periodic-delete", "", DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE));
    LONG n = c->count;
    obs_s("q-periodic-count-300ms", "", n < 4 ? "lt-4" : n <= 14 ? "4-14" : "gt-14");
    Sleep(100);
    obs("q-periodic-after-delete", "", c->count - n);
    // In the timer thread: two timers, one thread.
    CB *a = &cbs[2], *b = &cbs[3];
    zero_cb(a);
    zero_cb(b);
    HANDLE ta = 0, tb2 = 0;
    CreateTimerQueueTimer(&ta, q, cb_fn, a, 10, 0, WT_EXECUTEINTIMERTHREAD);
    CreateTimerQueueTimer(&tb2, q, cb_fn, b, 30, 0, WT_EXECUTEINTIMERTHREAD);
    Sleep(300);
    head("q-intimerthread", "");
    dec(a->count);
    out(" ");
    dec(b->count);
    out(" same-thread=");
    dec(a->tid[0] && a->tid[0] == b->tid[0]);
    out(" caller=");
    dec(a->tid[0] == GetCurrentThreadId());
    out("\n");
    DeleteTimerQueueTimer(q, ta, INVALID_HANDLE_VALUE);
    DeleteTimerQueueTimer(q, tb2, INVALID_HANDLE_VALUE);
    // Flags.
    static const struct {
        const char *name;
        ULONG flags;
    } fl[] = {
        {"default", WT_EXECUTEDEFAULT},
        {"io-thread", WT_EXECUTEINIOTHREAD},
        {"persistent", WT_EXECUTEINPERSISTENTTHREAD},
        {"long-function", WT_EXECUTELONGFUNCTION},
        {"only-once", WT_EXECUTEONLYONCE},
        {"transfer-impersonation", WT_TRANSFER_IMPERSONATION},
        {"wait-thread", WT_EXECUTEINWAITTHREAD},
        {"bit-0x10000000", 0x10000000},
        {"bit-0x200", 0x200},
        {"all-documented", 0xFF},
    };
    for (unsigned i = 0; i < sizeof fl / sizeof fl[0]; i++) {
        c = &cbs[4];
        zero_cb(c);
        HANDLE x = 0;
        SetLastError(0);
        r = CreateTimerQueueTimer(&x, q, cb_fn, c, 10, fl[i].flags == WT_EXECUTEONLYONCE ? 20 : 0, fl[i].flags);
        DWORD e = GetLastError();
        Sleep(150);
        head("q-flags", fl[i].name);
        dec(r);
        out(" ");
        dec(e);
        out(" count=");
        dec(c->count);
        out("\n");
        if (r)
            DeleteTimerQueueTimer(q, x, INVALID_HANDLE_VALUE);
    }
    // The default queue.
    c = &cbs[5];
    zero_cb(c);
    HANDLE d = 0;
    RE("q-default-create", "", CreateTimerQueueTimer(&d, 0, cb_fn, c, 10, 0, 0));
    Sleep(200);
    obs("q-default-count", "", c->count);
    RE("q-default-delete", "", DeleteTimerQueueTimer(0, d, INVALID_HANDLE_VALUE));
    // Due time 0 and period only.
    c = &cbs[6];
    zero_cb(c);
    RE("q-due0", "", CreateTimerQueueTimer(&d, q, cb_fn, c, 0, 0, 0));
    Sleep(100);
    obs("q-due0-count", "", c->count);
    DeleteTimerQueueTimer(q, d, INVALID_HANDLE_VALUE);
    // Bad arguments.
    // A NULL callback, due in a minute and deleted at once.
    d = 0;
    RE("q-create-null-callback", "", CreateTimerQueueTimer(&d, q, 0, c, 60000, 0, 0));
    if (d)
        DeleteTimerQueueTimer(q, d, INVALID_HANDLE_VALUE);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    GUARD("q-delete-null-timer", RE("q-delete-null-timer", "", DeleteTimerQueueTimer(q, 0, INVALID_HANDLE_VALUE)));
    GUARD("q-delete-queue-null", RE("q-delete-queue-null", "", DeleteTimerQueue(0)));
    GUARD("q-delete-queue-ex-null", RE("q-delete-queue-ex-null", "", DeleteTimerQueueEx(0, INVALID_HANDLE_VALUE)));
    GUARD("q-delete-queue-ex-null-null", RE("q-delete-queue-ex-null-null", "", DeleteTimerQueueEx(0, 0)));
    // Deleting a queue with a pending timer: it never fires.
    c = &cbs[7];
    zero_cb(c);
    HANDLE q2 = CreateTimerQueue();
    CreateTimerQueueTimer(&d, q2, cb_fn, c, 100, 0, 0);
    RE("q-delete-queue-ex-wait", "", DeleteTimerQueueEx(q2, INVALID_HANDLE_VALUE));
    Sleep(250);
    obs("q-deleted-queue-timer-count", "", c->count);
    // (A second DeleteTimerQueueEx of q2 would free it twice: run r2's
    // raised STATUS_INVALID_PARAMETER, then a corrupt heap; not done.)
    // DeleteTimerQueue (no wait) with nothing running.
    HANDLE q3 = CreateTimerQueue();
    RE("q-delete-queue", "", DeleteTimerQueue(q3));
    HANDLE q4 = CreateTimerQueue();
    RE("q-delete-queue-ex-nullevent", "", DeleteTimerQueueEx(q4, 0));
    HANDLE q5 = CreateTimerQueue();
    ResetEvent(ev);
    RE("q-delete-queue-ex-event", "", DeleteTimerQueueEx(q5, ev));
    obs("q-delete-queue-ex-event-signalled", "", WaitForSingleObject(ev, 2000));
    RE("q-delete-queue-final", "", DeleteTimerQueueEx(q, INVALID_HANDLE_VALUE));
    // Queues that are not queues, last: an exception may leave a lock held.
    d = 0;
    GUARD("q-create-event-queue", RE("q-create-event-queue", "", CreateTimerQueueTimer(&d, ev, cb_fn, c, 60000, 0, 0)));
    GUARD("q-delete-queue-event", RE("q-delete-queue-event", "", DeleteTimerQueueEx(ev, INVALID_HANDLE_VALUE)));
    d = 0;
    GUARD("q-create-bad-queue", RE("q-create-bad-queue", "", CreateTimerQueueTimer(&d, (HANDLE)0x1234, cb_fn, c, 60000, 0, 0)));
    CloseHandle(ev);
}

static void family_queue_delete(void) {
    HANDLE q = CreateTimerQueue();
    // Deleting while the callback runs, with no event: ERROR_IO_PENDING.
    CB *c = &cbs[0];
    zero_cb(c);
    c->sleep_ms = 300;
    HANDLE t = 0;
    CreateTimerQueueTimer(&t, q, cb_fn, c, 10, 0, 0);
    wait_running(c);
    c->deleted = 1;
    RE("qd-running-null", "", DeleteTimerQueueTimer(q, t, 0));
    obs("qd-running-null-still-running", "", c->running);
    Sleep(500);
    obs("qd-running-null-count", "", c->count);
    obs("qd-running-null-after", "", c->after_delete);
    // With INVALID_HANDLE_VALUE: it waits for the callback.
    zero_cb(c);
    c->sleep_ms = 200;
    CreateTimerQueueTimer(&t, q, cb_fn, c, 10, 0, 0);
    wait_running(c);
    DWORD t0 = GetTickCount();
    RE("qd-running-wait", "", DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE));
    DWORD dt = GetTickCount() - t0;
    head("qd-running-wait-after", "");
    out("running=");
    dec(c->running);
    out(" waited=");
    out(dt >= 100 ? "ge-100ms" : "lt-100ms");
    out("\n");
    // With an event: it returns at once and signals the event after.
    zero_cb(c);
    c->sleep_ms = 200;
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    CreateTimerQueueTimer(&t, q, cb_fn, c, 10, 0, 0);
    wait_running(c);
    RE("qd-running-event", "", DeleteTimerQueueTimer(q, t, ev));
    obs("qd-running-event-signalled-at-once", "", WaitForSingleObject(ev, 0));
    obs("qd-running-event-signalled-later", "", WaitForSingleObject(ev, 2000));
    obs("qd-running-event-running", "", c->running);
    // A pending timer deleted with no event: TRUE, and it never fires.
    zero_cb(c);
    CreateTimerQueueTimer(&t, q, cb_fn, c, 100, 0, 0);
    RE("qd-pending-null", "", DeleteTimerQueueTimer(q, t, 0));
    Sleep(250);
    obs("qd-pending-null-count", "", c->count);
    // An event for a timer that is not running: signalled at once?
    ResetEvent(ev);
    zero_cb(c);
    CreateTimerQueueTimer(&t, q, cb_fn, c, 100, 0, 0);
    RE("qd-pending-event", "", DeleteTimerQueueTimer(q, t, ev));
    obs("qd-pending-event-signalled", "", WaitForSingleObject(ev, 1000));
    // Deleting twice.
    zero_cb(c);
    CreateTimerQueueTimer(&t, q, cb_fn, c, 100, 0, 0);
    DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE);
    // (A second delete of a freed timer is undefined; not done.)
    // A callback that deletes its own timer with no event.
    CB *s = &cbs[1];
    zero_cb(s);
    s->self_queue = q;
    HANDLE st = 0;
    CreateTimerQueueTimer(&st, q, cb_self_delete, s, 10, 20, 0);
    s->self_timer = st;
    Sleep(400);
    head("qd-self-delete", "");
    dec(s->self_delete_result);
    out(" ");
    dec(s->self_delete_error);
    out(" count=");
    dec(s->count);
    out("\n");
    // DeleteTimerQueueEx while a callback runs, no event.
    zero_cb(c);
    c->sleep_ms = 300;
    HANDLE q2 = CreateTimerQueue();
    CreateTimerQueueTimer(&t, q2, cb_fn, c, 10, 0, 0);
    wait_running(c);
    RE("qd-queue-running-null", "", DeleteTimerQueueEx(q2, 0));
    Sleep(500);
    obs("qd-queue-running-null-count", "", c->count);
    zero_cb(c);
    c->sleep_ms = 200;
    HANDLE q3 = CreateTimerQueue();
    CreateTimerQueueTimer(&t, q3, cb_fn, c, 10, 0, 0);
    wait_running(c);
    t0 = GetTickCount();
    RE("qd-queue-running-wait", "", DeleteTimerQueueEx(q3, INVALID_HANDLE_VALUE));
    dt = GetTickCount() - t0;
    obs_s("qd-queue-running-wait-waited", "", dt >= 100 ? "ge-100ms" : "lt-100ms");
    zero_cb(c);
    c->sleep_ms = 200;
    HANDLE q4 = CreateTimerQueue();
    CreateTimerQueueTimer(&t, q4, cb_fn, c, 10, 0, 0);
    wait_running(c);
    RE("qd-queue-running-delete-queue", "", DeleteTimerQueue(q4));
    Sleep(400);
    CloseHandle(ev);
    DeleteTimerQueueEx(q, INVALID_HANDLE_VALUE);
}

static void family_queue_change(void) {
    HANDLE q = CreateTimerQueue();
    CB *c = &cbs[0];
    zero_cb(c);
    HANDLE t = 0;
    CreateTimerQueueTimer(&t, q, cb_fn, c, 5000, 0, 0);
    RE("qc-pending-sooner", "", ChangeTimerQueueTimer(q, t, 20, 0));
    Sleep(300);
    obs("qc-pending-sooner-count", "", c->count);
    // A one-shot that already fired.
    RE("qc-fired-oneshot", "", ChangeTimerQueueTimer(q, t, 20, 0));
    Sleep(300);
    obs("qc-fired-oneshot-count", "", c->count);
    RE("qc-fired-oneshot-period", "", ChangeTimerQueueTimer(q, t, 20, 30));
    Sleep(300);
    LONG n = c->count;
    obs_s("qc-fired-oneshot-period-count", "", n <= 2 ? "le-2" : n <= 4 ? "3-4" : "gt-4");
    RE("qc-stop-period", "", ChangeTimerQueueTimer(q, t, 0xFFFFFFFF, 0));
    Sleep(100);
    n = c->count;
    Sleep(300);
    obs("qc-after-infinite-due", "", c->count - n);
    RE("qc-due0", "", ChangeTimerQueueTimer(q, t, 0, 0));
    Sleep(200);
    obs("qc-due0-count", "", c->count - n);
    DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE);
    // WT_EXECUTEONLYONCE ignores a changed period?
    zero_cb(c);
    CreateTimerQueueTimer(&t, q, cb_fn, c, 5000, 0, WT_EXECUTEONLYONCE);
    RE("qc-onlyonce-change", "", ChangeTimerQueueTimer(q, t, 10, 20));
    Sleep(300);
    obs("qc-onlyonce-change-count", "", c->count);
    DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE);
    // The default queue, NULL as the queue.
    zero_cb(c);
    CreateTimerQueueTimer(&t, 0, cb_fn, c, 5000, 0, 0);
    RE("qc-default-null-queue", "", ChangeTimerQueueTimer(0, t, 10, 0));
    Sleep(200);
    obs("qc-default-null-queue-count", "", c->count);
    DeleteTimerQueueTimer(0, t, INVALID_HANDLE_VALUE);
    // The wrong queue.
    HANDLE q2 = CreateTimerQueue();
    zero_cb(c);
    CreateTimerQueueTimer(&t, q, cb_fn, c, 5000, 0, 0);
    RE("qc-wrong-queue", "", ChangeTimerQueueTimer(q2, t, 10, 0));
    Sleep(200);
    obs("qc-wrong-queue-count", "", c->count);
    RE("qd-wrong-queue", "", DeleteTimerQueueTimer(q2, t, INVALID_HANDLE_VALUE));
    DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE);
    GUARD("qc-null-timer", RE("qc-null-timer", "", ChangeTimerQueueTimer(q, 0, 10, 0)));
    GUARD("qc-null-queue-null-timer", RE("qc-null-queue-null-timer", "", ChangeTimerQueueTimer(0, 0, 10, 0)));
    DeleteTimerQueueEx(q2, INVALID_HANDLE_VALUE);
    DeleteTimerQueueEx(q, INVALID_HANDLE_VALUE);
}

static volatile LONG race_late;
static volatile LONG race_deleted[300];
static volatile LONG race_calls;
static void CALLBACK cb_race(PVOID p, BOOLEAN fired) {
    (void)fired;
    LONG i = (LONG)(ULONG_PTR)p;
    if (race_deleted[i])
        InterlockedIncrement(&race_late);
    InterlockedIncrement(&race_calls);
}

static void family_queue_race(void) {
    HANDLE q = CreateTimerQueue();
    LONG failures = 0;
    for (LONG i = 0; i < 300; i++) {
        HANDLE t = 0;
        if (!CreateTimerQueueTimer(&t, q, cb_race, (PVOID)(ULONG_PTR)i, (DWORD)(i % 3), (DWORD)(i % 2), 0)) {
            failures++;
            continue;
        }
        if (i % 4 == 1)
            ChangeTimerQueueTimer(q, t, 0, 1);
        if (i % 5 == 2)
            Sleep(1);
        if (!DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE))
            failures++;
        race_deleted[i] = 1;
    }
    Sleep(50);
    head("qr-rounds", "");
    out("failures=");
    dec(failures);
    out(" late=");
    dec(race_late);
    out(" called=");
    out(race_calls > 0 ? "some" : "none");
    out("\n");
    RE("qr-delete-queue", "", DeleteTimerQueueEx(q, INVALID_HANDLE_VALUE));
}

// ------------------------------------------------------------ rtl

static void family_rtl(void) {
    HANDLE q = 0;
    NS("rtl-create-queue", "", NF(rtl_create_queue_fn, RtlCreateTimerQueue)(&q));
    obs("rtl-queue-handle", "", q != 0);
    obs("rtl-queue-is-kernel-handle", "", q && GetHandleInformation(q, &(DWORD){0}));
    CB *c = &cbs[0];
    zero_cb(c);
    HANDLE t = 0;
    rtl_create_timer_fn ct = NF(rtl_create_timer_fn, RtlCreateTimer);
    NS("rtl-create-timer", "", ct(q, &t, cb_fn, c, 20, 0, 0));
    Sleep(300);
    head("rtl-oneshot", "");
    dec(c->count);
    out(" fired=");
    dec(c->fired_flag);
    out(" thread=");
    out(tid_rel(c->tid[0]));
    out("\n");
    rtl_delete_timer_fn dt = NF(rtl_delete_timer_fn, RtlDeleteTimer);
    NS("rtl-delete-fired", "", dt(q, t, INVALID_HANDLE_VALUE));
    zero_cb(c);
    NS("rtl-create-timer-pending", "", ct(q, &t, cb_fn, c, 5000, 0, 0));
    NS("rtl-update-timer", "", NF(rtl_update_timer_fn, RtlUpdateTimer)(q, t, 10, 0));
    Sleep(200);
    obs("rtl-update-timer-count", "", c->count);
    NS("rtl-update-fired", "", NF(rtl_update_timer_fn, RtlUpdateTimer)(q, t, 10, 0));
    Sleep(200);
    obs("rtl-update-fired-count", "", c->count);
    NS("rtl-delete-null-event", "", dt(q, t, 0));
    // Running callback, no event.
    zero_cb(c);
    c->sleep_ms = 300;
    ct(q, &t, cb_fn, c, 10, 0, 0);
    wait_running(c);
    NS("rtl-delete-running-null", "", dt(q, t, 0));
    Sleep(500);
    zero_cb(c);
    c->sleep_ms = 200;
    ct(q, &t, cb_fn, c, 10, 0, 0);
    wait_running(c);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    NS("rtl-delete-running-event", "", dt(q, t, ev));
    obs("rtl-delete-running-event-signalled", "", WaitForSingleObject(ev, 2000));
    // Bad arguments.
    GUARD("rtl-delete-timer-null-timer", NS("rtl-delete-timer-null-timer", "", dt(q, 0, INVALID_HANDLE_VALUE)));
    GUARD("rtl-delete-queue-ex-null",
          NS("rtl-delete-queue-ex-null", "", NF(rtl_delete_queue_ex_fn, RtlDeleteTimerQueueEx)(0, INVALID_HANDLE_VALUE)));
    GUARD("rtl-delete-queue-null", NS("rtl-delete-queue-null", "", NF(rtl_delete_queue_fn, RtlDeleteTimerQueue)(0)));
    // Queue deletion forms.
    HANDLE q2 = 0;
    NF(rtl_create_queue_fn, RtlCreateTimerQueue)(&q2);
    NS("rtl-delete-queue", "", NF(rtl_delete_queue_fn, RtlDeleteTimerQueue)(q2));
    HANDLE q3 = 0;
    NF(rtl_create_queue_fn, RtlCreateTimerQueue)(&q3);
    NS("rtl-delete-queue-ex-nullevent", "", NF(rtl_delete_queue_ex_fn, RtlDeleteTimerQueueEx)(q3, 0));
    HANDLE q4 = 0;
    NF(rtl_create_queue_fn, RtlCreateTimerQueue)(&q4);
    zero_cb(c);
    c->sleep_ms = 200;
    ct(q4, &t, cb_fn, c, 10, 0, 0);
    wait_running(c);
    NS("rtl-delete-queue-running", "", NF(rtl_delete_queue_fn, RtlDeleteTimerQueue)(q4));
    obs("rtl-delete-queue-running-still", "", c->running);
    Sleep(400);
    HANDLE q5 = 0;
    NF(rtl_create_queue_fn, RtlCreateTimerQueue)(&q5);
    zero_cb(c);
    c->sleep_ms = 200;
    ct(q5, &t, cb_fn, c, 10, 0, 0);
    wait_running(c);
    NS("rtl-delete-queue-ex-running-null", "", NF(rtl_delete_queue_ex_fn, RtlDeleteTimerQueueEx)(q5, 0));
    Sleep(400);
    CloseHandle(ev);
    NS("rtl-delete-queue-ex-wait", "", NF(rtl_delete_queue_ex_fn, RtlDeleteTimerQueueEx)(q, INVALID_HANDLE_VALUE));
    // A kernel32 queue handle through Rtl, and the other way.
    HANDLE kq = CreateTimerQueue();
    zero_cb(c);
    NS("rtl-create-on-kernel32-queue", "", ct(kq, &t, cb_fn, c, 10, 0, 0));
    Sleep(200);
    obs("rtl-create-on-kernel32-queue-count", "", c->count);
    RE("k32-delete-rtl-timer", "", DeleteTimerQueueTimer(kq, t, INVALID_HANDLE_VALUE));
    RE("k32-delete-queue", "", DeleteTimerQueueEx(kq, INVALID_HANDLE_VALUE));
    // Not queues, last: an exception may leave a lock held.
    t = 0;
    GUARD("rtl-create-timer-null-queue", NS("rtl-create-timer-null-queue", "", ct(0, &t, cb_fn, c, 60000, 0, 0)));
    obs("rtl-create-timer-null-queue-handle", "", t != 0);
    if (t)
        GUARD("rtl-delete-null-queue-timer", NS("rtl-delete-null-queue-timer", "", dt(0, t, INVALID_HANDLE_VALUE)));
    GUARD("rtl-update-null-queue",
          NS("rtl-update-null-queue", "", NF(rtl_update_timer_fn, RtlUpdateTimer)(0, (HANDLE)0x1234, 1, 0)));
    GUARD("rtl-delete-timer-null-queue", NS("rtl-delete-timer-null-queue", "", dt(0, (HANDLE)0x1234, INVALID_HANDLE_VALUE)));
    t = 0;
    GUARD("rtl-create-timer-bad-queue", NS("rtl-create-timer-bad-queue", "", ct((HANDLE)0x1234, &t, cb_fn, c, 60000, 0, 0)));
}

// ------------------------------------------------------------ timer2

static void family_timer2(void) {
    create_timer2_fn create = NF(create_timer2_fn, NtCreateTimer2);
    set_timer2_fn set = NF(set_timer2_fn, NtSetTimer2);
    cancel_timer2_fn cancel = NF(cancel_timer2_fn, NtCancelTimer2);
    // The high-resolution waitable timer: which object does it make?
    HANDLE hr = CreateWaitableTimerExW(0, 0, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    obs2("t2-high-resolution-create", "", hr != 0, GetLastError());
    if (hr) {
        type_name("t2-high-resolution-type", hr);
        query("high-resolution", hr, 0, qbuf, 16);
        CloseHandle(hr);
    }
    HANDLE plain = CreateWaitableTimerW(0, TRUE, 0);
    type_name("t2-plain-type", plain);
    static const ULONG attrs[] = {0, 1, 2, 4, 8, 0x10, 0x20, 0x80000000};
    for (unsigned i = 0; i < sizeof attrs / sizeof attrs[0]; i++) {
        HANDLE h = 0;
        NTSTATUS s = create(&h, 0, 0, attrs[i], TIMER_ALL_ACCESS);
        head("t2-create-attr", numx(attrs[i]));
        hex((unsigned)s);
        out(" handle=");
        dec(h != 0);
        out("\n");
        if (s == 0 && h) {
            if (i == 0)
                type_name("t2-type", h);
            LARGE_INTEGER due;
            due.QuadPart = -10000;
            unsigned char params[16];
            zero(params, sizeof params);
            NTSTATUS ss = set(h, &due, 0, params);
            head("t2-set-attr", numx(attrs[i]));
            hex((unsigned)ss);
            DWORD w1 = WaitForSingleObject(h, 2000), w2 = WaitForSingleObject(h, 50);
            out(" waits=");
            dec(w1);
            out(",");
            dec(w2);
            out("\n");
            CloseHandle(h);
        }
    }
    HANDLE h = 0;
    NTSTATUS s = create(&h, 0, 0, 0, TIMER_ALL_ACCESS);
    if (s != 0 || !h) {
        obs_s("t2-unavailable", "", "yes");
        CloseHandle(plain);
        return;
    }
    LARGE_INTEGER due, period;
    unsigned char params[32];
    zero(params, sizeof params);
    due.QuadPart = -50000000;
    NS("t2-set-5s", "", set(h, &due, 0, params));
    obs("t2-set-5s-wait", "", WaitForSingleObject(h, 50));
    NS("t2-cancel", "", cancel(h, 0));
    NS("t2-cancel-again", "", cancel(h, 0));
    NS("t2-cancel-params", "", cancel(h, params));
    due.QuadPart = -10000;
    NS("t2-set-null-params", "", set(h, &due, 0, 0));
    obs("t2-set-null-params-wait", "", WaitForSingleObject(h, 2000));
    *(ULONG *)params = 1;
    NS("t2-set-version1", "", set(h, &due, 0, params));
    *(ULONG *)params = 0;
    *(LONGLONG *)(params + 8) = -1;
    NS("t2-set-nowake-minus1", "", set(h, &due, 0, params));
    *(LONGLONG *)(params + 8) = 0;
    period.QuadPart = 200000; // 20 ms in 100 ns
    NS("t2-set-period", "", set(h, &due, &period, params));
    Sleep(200);
    LONG got = 0;
    for (int i = 0; i < 5; i++)
        got += WaitForSingleObject(h, 200) == 0;
    obs("t2-period-waits", "", got);
    NS("t2-cancel-periodic", "", cancel(h, 0));
    period.QuadPart = -1;
    NS("t2-set-negative-period", "", set(h, &due, &period, params));
    cancel(h, 0);
    due.QuadPart = 0;
    NS("t2-set-due0", "", set(h, &due, 0, params));
    obs("t2-set-due0-wait", "", WaitForSingleObject(h, 500));
    due.QuadPart = -10000;
    NS("t2-set-null-due", "", set(h, 0, 0, params));
    query("timer2-handle", h, 0, qbuf, 16);
    NS("t2-ntsettimer-on-timer2", "", NF(set_timer_fn, NtSetTimer)(h, &due, 0, 0, FALSE, 0, 0));
    NS("t2-set2-on-plain-timer", "", set(plain, &due, 0, params));
    NS("t2-cancel2-on-plain-timer", "", cancel(plain, 0));
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    NS("t2-set-event", "", set(ev, &due, 0, params));
    NS("t2-set-bad-handle", "", set((HANDLE)0x1234, &due, 0, params));
    NS("t2-cancel-bad-handle", "", cancel((HANDLE)0x1234, 0));
    HANDLE ro = 0;
    NS("t2-create-query-access", "", create(&ro, 0, 0, 0, TIMER_QUERY_STATE | SYNCHRONIZE));
    if (ro) {
        NS("t2-set-query-access", "", set(ro, &due, 0, params));
        NS("t2-cancel-query-access", "", cancel(ro, 0));
        CloseHandle(ro);
    }
    NS("t2-create-null-handle", "", create(0, 0, 0, 0, TIMER_ALL_ACCESS));
    NS("t2-create-reserved", "", create(&ro, (PVOID)1, 0, 0, TIMER_ALL_ACCESS));
    if (ro)
        CloseHandle(ro);
    // A named timer2.
    WCHAR n[96];
    pname(n, "t2");
    WCHAR full[160];
    WCHAR *d = wput(full, L"\\BaseNamedObjects\\");
    wput(d, n);
    UNICODE_STRING us_;
    us(&us_, full);
    OBJECT_ATTRIBUTES o;
    oa(&o, 0, &us_, 0);
    HANDLE named = 0;
    NS("t2-create-named", "", create(&named, 0, &o, 0, TIMER_ALL_ACCESS));
    if (named) {
        HANDLE op = OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, n);
        obs2("t2-open-named-as-timer", "", op != 0, GetLastError());
        if (op)
            CloseHandle(op);
        CloseHandle(named);
    }
    CloseHandle(ev);
    CloseHandle(plain);
    CloseHandle(h);
}

void entry(void) {
    tr_init();
    ntdll_ = GetModuleHandleW(L"ntdll.dll");
    k32_ = GetModuleHandleW(L"kernel32.dll");
    obs("kernel32-has-CreateTimerQueue", "", has_export(k32_, "CreateTimerQueue"));
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    obs("kernelbase-has-CreateTimerQueue", "", has_export(kb, "CreateTimerQueue"));
    obs("kernelbase-has-CreateTimerQueueTimer", "", has_export(kb, "CreateTimerQueueTimer"));
    obs("kernelbase-has-DeleteTimerQueue", "", has_export(kb, "DeleteTimerQueue"));
    obs("kernelbase-has-CreateWaitableTimerA", "", has_export(kb, "CreateWaitableTimerA"));
    obs("kernelbase-has-CreateWaitableTimerExA", "", has_export(kb, "CreateWaitableTimerExA"));
    if (fam("ansi", family_ansi) && fam("query", family_query) && fam("setex", family_setex) &&
        fam("resolution", family_resolution) && fam("queue", family_queue) &&
        fam("queue-delete", family_queue_delete) && fam("queue-change", family_queue_change) &&
        fam("queue-race", family_queue_race) && fam("rtl", family_rtl) && fam("timer2", family_timer2))
        out("observe done\n");
    ExitProcess(0);
}
