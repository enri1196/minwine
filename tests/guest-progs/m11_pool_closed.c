// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11, D1221: a handle closed while a thread-pool wait is armed on it. Learn
// leaves the wait undefined; the process must not burn a processor over it,
// and the pool's other waits, the wait's own timeout, arming it again and
// closing it must go on working. Self-checking (D49, oracle = no); what
// becomes of the wait itself is "observe" lines, which never fail. Windows
// runs the callback when the object is signaled later (run 51756426351,
// signaled-after-close-runs 1); minwine does not (D1266).
#include <stdio.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

typedef struct {
    volatile LONG runs;
    volatile DWORD result;
    HANDLE ran;
} seen;

static VOID CALLBACK waited(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WAIT w, TP_WAIT_RESULT r) {
    (void)i;
    (void)w;
    seen *s = ctx;
    s->result = r;
    InterlockedIncrement(&s->runs);
    SetEvent(s->ran);
}

static VOID CALLBACK registered(PVOID ctx, BOOLEAN timed_out) {
    seen *s = ctx;
    s->result = timed_out;
    InterlockedIncrement(&s->runs);
    SetEvent(s->ran);
}

static HANDLE event(void) { return CreateEventA(NULL, FALSE, FALSE, NULL); }

// The process's processor time in milliseconds.
static ULONGLONG busy(void) {
    FILETIME c, e, k, u;
    GetProcessTimes(GetCurrentProcess(), &c, &e, &k, &u);
    return ((((ULONGLONG)k.dwHighDateTime << 32) | k.dwLowDateTime) +
            (((ULONGLONG)u.dwHighDateTime << 32) | u.dwLowDateTime)) / 10000;
}

static int calm(void) {
    ULONGLONG before = busy();
    Sleep(600);
    return busy() - before < 200;
}

static FILETIME *in_ms(FILETIME *t, int ms) {
    LARGE_INTEGER l;
    l.QuadPart = -(LONGLONG)ms * 10000;
    t->dwLowDateTime = l.LowPart;
    t->dwHighDateTime = (DWORD)l.HighPart;
    return t;
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    static seen a, b, c, d;
    a.ran = event(), b.ran = event(), c.ran = event(), d.ran = event();
    HANDLE ea = event(), eb = event(), ec = event(), ed = event(), again = event(), copy;
    DuplicateHandle(GetCurrentProcess(), ea, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS);
    PTP_WAIT wa = CreateThreadpoolWait(waited, &a, NULL), wb = CreateThreadpoolWait(waited, &b, NULL),
             wc = CreateThreadpoolWait(waited, &c, NULL);
    FILETIME t;

    // `a` waits for good and `c` for a second, and both lose their handle;
    // arming `b` after that makes the pool look at its handles again.
    SetThreadpoolWait(wa, ea, NULL);
    SetThreadpoolWait(wc, ec, in_ms(&t, 1000));
    Sleep(100);
    CloseHandle(ea);
    CloseHandle(ec);
    SetThreadpoolWait(wb, eb, NULL);
    check("no-spin", calm());
    SetEvent(eb);
    check("other-wait-runs", WaitForSingleObject(b.ran, 5000) == 0 && b.result == WAIT_OBJECT_0 && b.runs == 1);
    check("own-timeout", WaitForSingleObject(c.ran, 5000) == 0 && c.result == WAIT_TIMEOUT && c.runs == 1);
    check("no-spin-after", calm());

    // The object lives on through another handle.
    SetEvent(copy);
    printf("observe signaled-after-close-runs: %d\n", WaitForSingleObject(a.ran, 500) == 0);

    LONG was = a.runs;
    SetThreadpoolWait(wa, again, NULL);
    SetEvent(again);
    check("armed-again", WaitForSingleObject(a.ran, 5000) == 0 && a.runs == was + 1);

    // A registered wait: unregistering it returns.
    HANDLE reg = NULL;
    check("registered", RegisterWaitForSingleObject(&reg, ed, registered, &d, INFINITE, WT_EXECUTEDEFAULT));
    Sleep(100);
    CloseHandle(ed);
    SetThreadpoolWait(wb, eb, NULL);
    check("registered-no-spin", calm());
    check("unregistered", UnregisterWaitEx(reg, INVALID_HANDLE_VALUE) && d.runs == 0);

    // What Windows' reference to the object holds: its name, once the last
    // handle has gone, and whether a new object at the same handle value is
    // taken for it.
    static seen e;
    e.ran = event();
    PTP_WAIT we = CreateThreadpoolWait(waited, &e, NULL);
    HANDLE named = CreateEventA(NULL, FALSE, FALSE, "minwine-pool-closed-named");
    SetThreadpoolWait(we, named, NULL);
    Sleep(100);
    CloseHandle(named);
    HANDLE opened = OpenEventA(EVENT_ALL_ACCESS, FALSE, "minwine-pool-closed-named");
    printf("observe named-opens-after-close: %d\n", opened != NULL);
    if (opened)
        CloseHandle(opened);
    HANDLE made[64];
    int n = 0;
    while (n < 64 && (made[n] = event()) != named)
        n++;
    int reused = n < 64;
    SetThreadpoolWait(wb, eb, NULL); // the pool looks at its handles again
    Sleep(50);
    if (reused)
        SetEvent(made[n]);
    printf("observe handle-value-given-again-runs: %d %d\n", reused, reused && WaitForSingleObject(e.ran, 500) == 0);
    SetThreadpoolWait(we, NULL, NULL);
    WaitForThreadpoolWaitCallbacks(we, TRUE);
    CloseThreadpoolWait(we);
    for (int i = 0; i < n + reused; i++)
        CloseHandle(made[i]);

    // The waits close, one of them armed on a closed handle.
    SetThreadpoolWait(wa, again, NULL);
    Sleep(50);
    CloseHandle(again);
    SetThreadpoolWait(wb, NULL, NULL);
    WaitForThreadpoolWaitCallbacks(wa, TRUE);
    CloseThreadpoolWait(wa);
    CloseThreadpoolWait(wb);
    CloseThreadpoolWait(wc);
    check("closed-no-spin", calm());
    printf("fails: %d\n", fails);
    return fails != 0;
}
