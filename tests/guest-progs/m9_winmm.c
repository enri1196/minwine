// level: kernel32-only
// link: winmm
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 33 slices 2 and 3 (D502, D505, D509; the fixture's rules are D506
// and D509 item 9): winmm's time functions, checked by the program itself. winmm is imported
// statically (D505 item 1: the DLL replaces the known-DLL stand-in);
// ntdll's NtQueryTimerResolution and combase are looked up at run time.
// Each family prints "<family>: ok" or one "FAIL <family> <what> <got>"
// line per failed check; the program prints "m9 winmm: pass" (or "fail")
// and exits with the number of failures (at most 255). IDs, handles,
// thread ids and times are compared, never printed. Timing bounds are
// generous: callbacks within 2 s, a periodic grid within 2.5 ms.
//
// Self-checking, no goldens: Wine's winmm is not what D502, D505 and D509
// decided. Checks marked [doc] follow Microsoft's pages (timeBeginPeriod,
// timeEndPeriod, timeGetTime, timeGetSystemTime, timeGetDevCaps,
// timeSetEvent, timeKillEvent, re-read for D505 item 7 and D509); [win]
// checks are Windows' answers in native runs r1 to r3 (runs 46173802511,
// 46174330441, 46177838678: m9_winmm_probe, and this program's native mode
// in r3, docs/m9-evidence/task33-winmm-r3-windows/; D509), which outrank
// the pages where they differ; the rest are D502's and D505's choices that
// no run has settled. [minwine] checks are skipped natively.
//
// Native mode (D506 item 3, as D496 item 2): when combase lacks minwine's
// minwine_com_set_pump the program runs on Windows. It prints "observe
// native yes" first and every failed check as "differs <family> <what> got
// <x> want <y>": natively a failure is the evidence of a difference.
//
// - version: mmsystemGetVersion is 0x030A.
// - caps: timeGetDevCaps with 8 bytes is {1, 1000000}; 16 bytes is
//   accepted and the 8 bytes past TIMECAPS stay untouched; 4 and 0 bytes
//   and a NULL pointer are TIMERR_NOCANDO ([doc] for NULL).
// - systime: 12 bytes give TIME_MS and a value between two timeGetTime
//   reads ([doc] the ms member); 11 bytes and NULL TIMERR_STRUCT ([win]).
// - clock: timeGetTime within 50 ms of GetTickCount (one base, D53); 200 ms
//   of Sleep measure the same on timeGetTime and QPC within 20 ms; at least
//   50 distinct values and a smallest step of 1 in 100 ms of calls without
//   a period (1 ms always, D502 item 3); never backwards over 1 s in DWORD
//   arithmetic ([doc] differences). [minwine] within 2 ms of QPC's ms.
// - period: 0 is TIMERR_NOCANDO for begin and end; 1, 1000000, 1000001 and
//   0xffffffff begin and end ([win]: values past wPeriodMax are accepted,
//   against the pages); an end with no begin left and an end never begun
//   are TIMERR_NOCANDO ([win]); 5, 5, 2 and 10 held together end in any
//   order. [minwine] NtQueryTimerResolution's
//   current value is the smallest held period x 10,000, 156,250 with none
//   (D345).
// - oneshot: a 50 ms event fires once, not before 40 ms, on a thread that
//   is not this one ([doc] "runs in its own thread"), with its ID ([doc]),
//   uMsg 0, its user data ([doc]), dw1 and dw2 0, at
//   THREAD_PRIORITY_TIME_CRITICAL ([win] all of these), and is gone after
//   it fired (TIMERR_NOCANDO, [win]).
// - periodic: 500 callbacks of a 2 ms event on one thread, the one-shot's;
//   no drift: 75% of them or more fall in one half of the period, measured
//   from the first deadline (a timer re-armed at "now plus the period"
//   spreads over all of it); half of them or more within the time 500
//   periods take, plus 20 ms; none before the first deadline ([minwine]:
//   natively up to 1.5 ms early, D509 item 8).
// - two: the callbacks of two periodic events run on that thread, never at
//   once.
// - event: TIME_CALLBACK_EVENT_SET sets a manual-reset event once (it stays
//   set) and an auto-reset event periodically (3 wakes or more in 300 ms);
//   TIME_CALLBACK_EVENT_PULSE releases a waiting thread and leaves the event
//   reset ([doc] SetEvent and PulseEvent).
// - kill-self: a one-shot event and a periodic one, with and without
//   TIME_KILL_SYNCHRONOUS, kill themselves from their callback
//   (TIMERR_NOERROR, no later callback, then TIMERR_NOCANDO, [win]).
// - kill-sync: a 100 ms callback killed while it runs: with
//   TIME_KILL_SYNCHRONOUS the kill returns after it ([doc] no event after
//   the kill), without at once; no callback starts afterwards.
// - overdue: a 10 ms event whose first callback takes 45 ms catches up
//   ([win] event-overdue-*, D509 item 6): each deadline missed while it ran
//   gets one callback within 3 ms after it returned, then the next comes at
//   the next point of its grid, and 25 or more come in 300 ms.
// - bad: delays 0 and 1000001 and the bits 0x2 and 0x200 give NULL; 1000000
//   is accepted ([doc] the range); SET with PULSE and a NULL function are
//   accepted ([win]); timeKillEvent of a bogus ID and twice is
//   TIMERR_NOCANDO and of 0 TIMERR_NOERROR ([win], against the page's
//   MMSYSERR_INVALPARAM); IDs are non-zero, distinct, not reused after a
//   kill, and two set in turn are 17 apart ([win] event-id-delta-two). An
//   event set where NULL was expected (natively) is killed at once.

#include "k32.h"
#include <mmsystem.h>

// mingw-w64's headers do not declare it; its import library has it.
__declspec(dllimport) UINT WINAPI mmsystemGetVersion(void);

#ifndef TIMERR_STRUCT
#define TIMERR_STRUCT (TIMERR_BASE + 33)
#endif

static int failures, fam_failures, native_;
static const char *fam_;
static DWORD first_tid_;
static LARGE_INTEGER qf_;

typedef LONG(WINAPI *query_res_fn)(PULONG, PULONG, PULONG);
static query_res_fn query_res_;

static void begin(const char *fam) {
    fam_ = fam;
    fam_failures = 0;
}

static void chk(const char *what, long long got, long long want, int ok) {
    if (ok)
        return;
    failures++;
    fam_failures++;
    out(native_ ? "differs " : "FAIL ");
    out(fam_);
    out(" ");
    out(what);
    out(native_ ? " got " : " ");
    dec(got);
    if (native_) {
        out(" want ");
        dec(want);
    }
    out("\n");
}

/// Each argument is evaluated once: `got` is often a call.
static void eq(const char *what, long long got, long long want) {
    chk(what, got, want, got == want);
}

#define EQ(what, got, want) eq(what, (long long)(got), (long long)(want))
#define OK(what, cond, got) chk(what, (long long)(got), 1, (cond) ? 1 : 0)

static void end(void) {
    if (!fam_failures) {
        out(fam_);
        out(": ok\n");
    }
}

static long long qpc_us(void) {
    LARGE_INTEGER c;
    QueryPerformanceCounter(&c);
    long long f = qf_.QuadPart;
    return c.QuadPart / f * 1000000 + c.QuadPart % f * 1000000 / f;
}

/// Wait up to `ms` for `*v >= n`.
static int wait_for(volatile LONG *v, LONG n, DWORD ms) {
    DWORD start = GetTickCount();
    while (*v < n) {
        if (GetTickCount() - start > ms)
            return 0;
        Sleep(2);
    }
    return 1;
}

static long long iabs(long long v) {
    return v < 0 ? -v : v;
}

/// The timer resolution's current value (100 ns), or -1.
static long long resolution(void) {
    ULONG coarsest = 0, finest = 0, current = 0;
    if (!query_res_ || query_res_(&coarsest, &finest, &current) != 0)
        return -1;
    return current;
}

static void CALLBACK noop_cb(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    (void)id, (void)msg, (void)user, (void)dw1, (void)dw2;
}

/// timeSetEvent where NULL is expected: a non-NULL answer is a failure,
/// and its event is killed at once.
static void refused(const char *what, UINT delay, LPTIMECALLBACK proc, UINT flags) {
    UINT id = timeSetEvent(delay, 1, proc, 0, flags);
    EQ(what, id != 0, 0);
    if (id)
        timeKillEvent(id);
}

/// timeSetEvent where Windows accepts the arguments (D509 item 4): an ID,
/// killed at once.
static void accepted(const char *what, UINT delay, LPTIMECALLBACK proc, UINT flags) {
    UINT id = timeSetEvent(delay, 1, proc, 0, flags);
    EQ(what, id != 0, 1);
    if (id)
        EQ(what, timeKillEvent(id), TIMERR_NOERROR);
}

// ------------------------------------------------------------ version, caps, systime

static void version(void) {
    begin("version");
    EQ("value", mmsystemGetVersion(), 0x030A);
    end();
}

static void caps(void) {
    begin("caps");
    TIMECAPS tc;
    tc.wPeriodMin = tc.wPeriodMax = 0xcccccccc;
    EQ("size8", timeGetDevCaps(&tc, sizeof tc), MMSYSERR_NOERROR);
    EQ("min", tc.wPeriodMin, 1);
    EQ("max", tc.wPeriodMax, 1000000);
    unsigned char big[16];
    for (int i = 0; i < 16; i++)
        big[i] = 0xcc;
    EQ("size16", timeGetDevCaps((LPTIMECAPS)big, sizeof big), MMSYSERR_NOERROR);
    int untouched = 1;
    for (int i = 8; i < 16; i++)
        untouched &= big[i] == 0xcc;
    OK("size16-tail-untouched", untouched, untouched);
    EQ("size4", timeGetDevCaps(&tc, 4), TIMERR_NOCANDO);
    EQ("size0", timeGetDevCaps(&tc, 0), TIMERR_NOCANDO);
    EQ("null", timeGetDevCaps(0, sizeof tc), TIMERR_NOCANDO);
    end();
}

static void systime(void) {
    begin("systime");
    MMTIME mt;
    mt.wType = TIME_BYTES;
    mt.u.ms = 0;
    EQ("mmtime-size", sizeof mt, 12);
    DWORD a = timeGetTime();
    EQ("size12", timeGetSystemTime(&mt, sizeof mt), TIMERR_NOERROR);
    DWORD b = timeGetTime();
    EQ("type", mt.wType, TIME_MS);
    OK("within-timeGetTime", mt.u.ms - a <= b - a, (long long)(mt.u.ms - a));
    EQ("size11", timeGetSystemTime(&mt, 11), TIMERR_STRUCT);
    EQ("null", timeGetSystemTime(0, sizeof mt), TIMERR_STRUCT);
    end();
}

// ------------------------------------------------------------ clock

static void clock_family(void) {
    begin("clock");
    DWORD tick = GetTickCount();
    DWORD tgt = timeGetTime();
    OK("vs-tick-50ms", iabs((int)(tgt - tick)) <= 50, (int)(tgt - tick));
    long long q0 = qpc_us();
    DWORD t0 = timeGetTime();
    Sleep(200);
    DWORD t1 = timeGetTime();
    long long q1 = qpc_us();
    long long diff = (long long)(t1 - t0) - (q1 - q0) / 1000;
    OK("rate-vs-qpc-20ms", iabs(diff) <= 20, diff);
    if (!native_) {
        long long qa = qpc_us() / 1000;
        DWORD tg = timeGetTime();
        long long qb = qpc_us() / 1000;
        OK("base-qpc-2ms", (long long)tg >= qa - 2 && (long long)tg <= qb + 2, (long long)tg - qa);
    }
    // 1 ms precision without a period.
    DWORD prev = timeGetTime(), start = prev, minstep = 0xffffffff;
    int distinct = 0;
    while (timeGetTime() - start < 100) {
        DWORD v = timeGetTime();
        if (v != prev) {
            distinct++;
            if (v - prev < minstep)
                minstep = v - prev;
            prev = v;
        }
    }
    OK("distinct-100ms", distinct >= 50, distinct);
    EQ("smallest-step", minstep, 1);
    // Never backwards, in DWORD arithmetic.
    DWORD last = timeGetTime(), s = last;
    int back = 0;
    while (timeGetTime() - s < 1000) {
        DWORD v = timeGetTime();
        if ((int)(v - last) < 0)
            back++;
        last = v;
    }
    EQ("backwards", back, 0);
    end();
}

// ------------------------------------------------------------ period

static void res(const char *what, long long want) {
    if (!native_)
        EQ(what, resolution(), want);
}

static void period(void) {
    begin("period");
    const long long none = 156250;
    res("res-none", none);
    EQ("begin-0", timeBeginPeriod(0), TIMERR_NOCANDO);
    EQ("end-0", timeEndPeriod(0), TIMERR_NOCANDO);
    EQ("begin-1", timeBeginPeriod(1), TIMERR_NOERROR);
    res("res-1", 10000);
    EQ("end-1", timeEndPeriod(1), TIMERR_NOERROR);
    res("res-after-1", none);
    EQ("end-1-unmatched", timeEndPeriod(1), TIMERR_NOCANDO);
    EQ("end-7-never", timeEndPeriod(7), TIMERR_NOCANDO);
    EQ("begin-5", timeBeginPeriod(5), TIMERR_NOERROR);
    EQ("begin-5-again", timeBeginPeriod(5), TIMERR_NOERROR);
    EQ("begin-2", timeBeginPeriod(2), TIMERR_NOERROR);
    EQ("begin-10", timeBeginPeriod(10), TIMERR_NOERROR);
    res("res-5-5-2-10", 20000);
    EQ("end-2", timeEndPeriod(2), TIMERR_NOERROR);
    res("res-5-5-10", 50000);
    EQ("end-5", timeEndPeriod(5), TIMERR_NOERROR);
    res("res-5-10", 50000);
    EQ("end-5-again", timeEndPeriod(5), TIMERR_NOERROR);
    res("res-10", 100000);
    EQ("end-5-none-left", timeEndPeriod(5), TIMERR_NOCANDO);
    EQ("end-10", timeEndPeriod(10), TIMERR_NOERROR);
    res("res-released", none);
    EQ("begin-max", timeBeginPeriod(1000000), TIMERR_NOERROR);
    EQ("end-max", timeEndPeriod(1000000), TIMERR_NOERROR);
    EQ("begin-max+1", timeBeginPeriod(1000001), TIMERR_NOERROR);
    EQ("end-max+1", timeEndPeriod(1000001), TIMERR_NOERROR);
    EQ("begin-ffffffff", timeBeginPeriod(0xffffffff), TIMERR_NOERROR);
    res("res-ffffffff", none);
    EQ("end-ffffffff", timeEndPeriod(0xffffffff), TIMERR_NOERROR);
    res("res-end", none);
    end();
}

// ------------------------------------------------------------ oneshot

struct one {
    volatile LONG calls;
    UINT id, msg;
    DWORD_PTR user, dw1, dw2;
    DWORD tid;
    int prio;
    long long at;
};

static void CALLBACK one_cb(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    struct one *e = (struct one *)user;
    if (e->calls == 0) {
        e->at = qpc_us();
        e->id = id;
        e->msg = msg;
        e->user = user;
        e->dw1 = dw1;
        e->dw2 = dw2;
        e->tid = GetCurrentThreadId();
        e->prio = GetThreadPriority(GetCurrentThread());
    }
    InterlockedIncrement(&e->calls);
}

static void oneshot(void) {
    begin("oneshot");
    static struct one e;
    long long t0 = qpc_us();
    UINT id = timeSetEvent(50, 1, one_cb, (DWORD_PTR)&e, TIME_ONESHOT);
    OK("set", id != 0, id != 0);
    OK("fired", wait_for(&e.calls, 1, 2000), e.calls);
    Sleep(200);
    EQ("calls", e.calls, 1);
    OK("not-before-40ms", e.at - t0 >= 40000, (e.at - t0) / 1000);
    EQ("id-same", e.id == id, 1);
    EQ("msg", e.msg, 0);
    EQ("user-same", e.user == (DWORD_PTR)&e, 1);
    EQ("dw1", e.dw1, 0);
    EQ("dw2", e.dw2, 0);
    EQ("thread-other", e.tid != GetCurrentThreadId(), 1);
    EQ("priority", e.prio, THREAD_PRIORITY_TIME_CRITICAL);
    EQ("kill-after-fire", timeKillEvent(id), TIMERR_NOCANDO);
    first_tid_ = e.tid;
    end();
}

// ------------------------------------------------------------ periodic

#define PERIODS 500
#define PERIOD_US 2000

struct per {
    volatile LONG n;
    long long t[PERIODS];
    DWORD tid;
    volatile LONG changed;
};

static void CALLBACK per_cb(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    (void)id, (void)msg, (void)dw1, (void)dw2;
    struct per *p = (struct per *)user;
    LONG i = p->n;
    if (i == 0)
        p->tid = GetCurrentThreadId();
    else if (p->tid != GetCurrentThreadId())
        p->changed = 1;
    if (i < PERIODS)
        p->t[i] = qpc_us();
    InterlockedIncrement(&p->n);
}

static void periodic(void) {
    begin("periodic");
    static struct per p;
    static long long phase[PERIODS];
    long long origin = qpc_us() + PERIOD_US;
    UINT id = timeSetEvent(PERIOD_US / 1000, 0, per_cb, (DWORD_PTR)&p, TIME_PERIODIC);
    OK("set", id != 0, id != 0);
    OK("count", wait_for(&p.n, PERIODS, 10000), p.n);
    EQ("kill", timeKillEvent(id), TIMERR_NOERROR);
    LONG got = p.n < PERIODS ? p.n : PERIODS;
    EQ("thread-changes", p.changed, 0);
    EQ("thread-is-oneshots", p.tid == first_tid_, 1);
    // Where in its period each callback ran, from the first deadline. On
    // the grid they gather where the wake latency puts them; a timer that
    // re-arms at "now plus the period" drifts by that latency every
    // period, so over 500 periods its phases spread over the whole period.
    // Natively a callback may come up to about 1 ms early (r3, D509 item 8).
    long long slack = native_ ? 1500 : 500;
    int early = 0;
    for (LONG i = 0; i < got; i++) {
        long long since = p.t[i] - origin;
        early += since < -slack;
        phase[i] = (since % PERIOD_US + PERIOD_US) % PERIOD_US;
    }
    int densest = 0;
    for (LONG i = 0; i < got; i++) {
        int in = 0;
        for (LONG j = 0; j < got; j++)
            in += (phase[j] - phase[i] + PERIOD_US) % PERIOD_US < PERIOD_US / 2;
        if (in > densest)
            densest = in;
    }
    OK("half-period-holds-75pct", densest * 4 >= got * 3, densest);
    EQ("before-first-deadline", early, 0);
    int in_time = 0;
    for (LONG i = 0; i < got; i++)
        in_time += p.t[i] - origin <= (long long)PERIODS * PERIOD_US + 20000;
    OK("in-time-half", in_time * 2 >= PERIODS, in_time);
    end();
}

// ------------------------------------------------------------ two

struct two {
    volatile LONG inside, concurrent, calls_a, calls_b, other;
};

static void two_body(struct two *w, volatile LONG *calls) {
    if (InterlockedIncrement(&w->inside) > 1)
        w->concurrent = 1;
    if (GetCurrentThreadId() != first_tid_)
        w->other = 1;
    Sleep(1);
    InterlockedIncrement(calls);
    InterlockedDecrement(&w->inside);
}

static void CALLBACK two_a(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    (void)id, (void)msg, (void)dw1, (void)dw2;
    struct two *w = (struct two *)user;
    two_body(w, &w->calls_a);
}

static void CALLBACK two_b(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    (void)id, (void)msg, (void)dw1, (void)dw2;
    struct two *w = (struct two *)user;
    two_body(w, &w->calls_b);
}

static void two(void) {
    begin("two");
    static struct two w;
    UINT a = timeSetEvent(7, 1, two_a, (DWORD_PTR)&w, TIME_PERIODIC);
    UINT b = timeSetEvent(11, 1, two_b, (DWORD_PTR)&w, TIME_PERIODIC);
    OK("set", a && b, a && b);
    Sleep(300);
    EQ("kill-a", timeKillEvent(a), TIMERR_NOERROR);
    EQ("kill-b", timeKillEvent(b), TIMERR_NOERROR);
    Sleep(50);
    OK("calls-a", w.calls_a >= 5, w.calls_a);
    OK("calls-b", w.calls_b >= 5, w.calls_b);
    EQ("concurrent", w.concurrent, 0);
    EQ("other-thread", w.other, 0);
    end();
}

// ------------------------------------------------------------ event

struct waiter {
    HANDLE ev;
    volatile LONG started;
    DWORD result;
};

static DWORD WINAPI waiter_main(void *arg) {
    struct waiter *w = (struct waiter *)arg;
    InterlockedIncrement(&w->started);
    w->result = WaitForSingleObject(w->ev, 3000);
    return 0;
}

static void event(void) {
    begin("event");
    HANDLE me = CreateEventW(0, TRUE, FALSE, 0);
    UINT id = timeSetEvent(20, 1, (LPTIMECALLBACK)me, 0x1234, TIME_ONESHOT | TIME_CALLBACK_EVENT_SET);
    OK("set-manual", id != 0, id != 0);
    EQ("set-manual-fires", WaitForSingleObject(me, 2000), WAIT_OBJECT_0);
    EQ("set-manual-stays", WaitForSingleObject(me, 0), WAIT_OBJECT_0);
    CloseHandle(me);
    HANDLE ae = CreateEventW(0, FALSE, FALSE, 0);
    id = timeSetEvent(10, 1, (LPTIMECALLBACK)ae, 0, TIME_PERIODIC | TIME_CALLBACK_EVENT_SET);
    OK("set-auto", id != 0, id != 0);
    int wakes = 0;
    DWORD start = GetTickCount();
    while (GetTickCount() - start < 300)
        if (WaitForSingleObject(ae, 50) == WAIT_OBJECT_0)
            wakes++;
    EQ("set-auto-kill", timeKillEvent(id), TIMERR_NOERROR);
    OK("set-auto-wakes-3", wakes >= 3, wakes);
    CloseHandle(ae);
    static struct waiter w;
    w.ev = CreateEventW(0, TRUE, FALSE, 0);
    w.result = 0xffff;
    HANDLE th = CreateThread(0, 0, waiter_main, &w, 0, 0);
    wait_for(&w.started, 1, 2000);
    Sleep(50);
    id = timeSetEvent(100, 1, (LPTIMECALLBACK)w.ev, 0, TIME_ONESHOT | TIME_CALLBACK_EVENT_PULSE);
    OK("pulse", id != 0, id != 0);
    EQ("pulse-waiter-done", WaitForSingleObject(th, 4000), WAIT_OBJECT_0);
    EQ("pulse-released", w.result, WAIT_OBJECT_0);
    EQ("pulse-left-reset", WaitForSingleObject(w.ev, 0), WAIT_TIMEOUT);
    CloseHandle(th);
    CloseHandle(w.ev);
    end();
}

// ------------------------------------------------------------ kill-self

struct self {
    volatile LONG calls, done;
    UINT kill_r;
    LONG at;
};

static void CALLBACK self_cb(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    (void)msg, (void)dw1, (void)dw2;
    struct self *s = (struct self *)user;
    LONG n = InterlockedIncrement(&s->calls);
    if (n == s->at) {
        s->kill_r = timeKillEvent(id);
        InterlockedIncrement(&s->done);
    }
}

/// "<a>-<b>" in `buf` (64 bytes).
static const char *label(char *buf, const char *a, const char *b) {
    int n = 0;
    for (const char *p = a; *p && n < 40; p++)
        buf[n++] = *p;
    buf[n++] = '-';
    for (const char *p = b; *p && n < 62; p++)
        buf[n++] = *p;
    buf[n] = 0;
    return buf;
}

static void self_case(const char *what, UINT flags, LONG at) {
    static struct self s;
    char b[64];
    s.calls = 0;
    s.done = 0;
    s.kill_r = 0xffff;
    s.at = at;
    UINT id = timeSetEvent(10, 1, self_cb, (DWORD_PTR)&s, flags);
    OK(label(b, what, "set"), id != 0, id != 0);
    OK(label(b, what, "killed"), wait_for(&s.done, 1, 2000), s.done);
    Sleep(150);
    EQ(label(b, what, "kill-result"), s.kill_r, TIMERR_NOERROR);
    EQ(label(b, what, "calls"), s.calls, at);
    EQ(label(b, what, "again"), timeKillEvent(id), TIMERR_NOCANDO);
}

static void kill_self(void) {
    begin("kill-self");
    self_case("oneshot", TIME_ONESHOT, 1);
    self_case("oneshot-sync", TIME_ONESHOT | TIME_KILL_SYNCHRONOUS, 1);
    self_case("periodic", TIME_PERIODIC, 3);
    self_case("periodic-sync", TIME_PERIODIC | TIME_KILL_SYNCHRONOUS, 3);
    end();
}

// ------------------------------------------------------------ kill-sync

struct ks {
    volatile LONG in, out, calls;
};

static void CALLBACK ks_cb(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    (void)id, (void)msg, (void)dw1, (void)dw2;
    struct ks *k = (struct ks *)user;
    if (InterlockedIncrement(&k->calls) == 1) {
        InterlockedIncrement(&k->in);
        Sleep(100);
        InterlockedIncrement(&k->out);
    }
}

static void kill_sync(void) {
    begin("kill-sync");
    static struct ks k, a;
    UINT id = timeSetEvent(10, 1, ks_cb, (DWORD_PTR)&k, TIME_PERIODIC | TIME_KILL_SYNCHRONOUS);
    OK("sync-set", id != 0, id != 0);
    OK("sync-running", wait_for(&k.in, 1, 2000), k.in);
    EQ("sync-kill", timeKillEvent(id), TIMERR_NOERROR);
    EQ("sync-waited", k.out, 1);
    LONG c = k.calls;
    Sleep(100);
    EQ("sync-no-more", k.calls, c);
    id = timeSetEvent(10, 1, ks_cb, (DWORD_PTR)&a, TIME_PERIODIC);
    OK("async-set", id != 0, id != 0);
    OK("async-running", wait_for(&a.in, 1, 2000), a.in);
    EQ("async-kill", timeKillEvent(id), TIMERR_NOERROR);
    EQ("async-at-once", a.out, 0);
    OK("async-finished", wait_for(&a.out, 1, 2000), a.out);
    c = a.calls;
    Sleep(100);
    EQ("async-no-more", a.calls, c);
    end();
}

// ------------------------------------------------------------ overdue

struct od {
    volatile LONG n;
    long long t[64];
    long long end0;
};

static void CALLBACK od_cb(UINT id, UINT msg, DWORD_PTR user, DWORD_PTR dw1, DWORD_PTR dw2) {
    (void)id, (void)msg, (void)dw1, (void)dw2;
    struct od *o = (struct od *)user;
    LONG i = o->n;
    if (i < 64)
        o->t[i] = qpc_us();
    if (i == 0) {
        Sleep(45);
        o->end0 = qpc_us();
    }
    InterlockedIncrement(&o->n);
}

static void overdue(void) {
    begin("overdue");
    static struct od o;
    long long origin = qpc_us() + 10000;
    UINT id = timeSetEvent(10, 1, od_cb, (DWORD_PTR)&o, TIME_PERIODIC);
    OK("set", id != 0, id != 0);
    Sleep(300);
    EQ("kill", timeKillEvent(id), TIMERR_NOERROR);
    LONG all = o.n;
    LONG n = all < 64 ? all : 64;
    OK("calls-300ms", all >= 25, all);
    // The deadlines missed while the first callback ran: origin + k x 10 ms
    // for k = 1 .. missed, all before it returned (end0).
    long long missed = (o.end0 - origin) / 10000;
    if (n >= missed + 2 && missed >= 1) {
        // Each gets one callback at once after the slow one returned.
        for (long long k = 1; k <= missed; k++)
            OK("catch-up-3ms", o.t[k] - o.end0 < 3000, (o.t[k] - o.end0) / 100);
        // Then the next deadline of the grid, not at once and not later
        // than a period after it.
        long long g = origin + (missed + 1) * 10000;
        OK("then-grid", o.t[missed + 1] >= g - 300, (o.t[missed + 1] - g) / 100);
        long long phase = ((o.t[missed + 1] - origin) % 10000 + 10000) % 10000;
        OK("grid-phase", phase <= 2500 || phase >= 9800, phase / 100);
    } else
        OK("calls", 0, n);
    end();
}

// ------------------------------------------------------------ bad

static void bad(void) {
    begin("bad");
    refused("delay0", 0, noop_cb, TIME_ONESHOT);
    refused("delay0-periodic", 0, noop_cb, TIME_PERIODIC);
    refused("delay-max+1", 1000001, noop_cb, TIME_ONESHOT);
    refused("delay-ffffffff", 0xffffffff, noop_cb, TIME_ONESHOT);
    UINT id = timeSetEvent(1000000, 1, noop_cb, 0, TIME_ONESHOT);
    OK("delay-max", id != 0, id != 0);
    EQ("delay-max-kill", timeKillEvent(id), TIMERR_NOERROR);
    refused("flag-2", 1000000, noop_cb, 0x2);
    refused("flag-200", 1000000, noop_cb, 0x200);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    accepted("set-and-pulse", 1000000, (LPTIMECALLBACK)ev, TIME_CALLBACK_EVENT_SET | TIME_CALLBACK_EVENT_PULSE);
    CloseHandle(ev);
    accepted("null-function", 1000000, 0, TIME_ONESHOT);
    EQ("kill-0", timeKillEvent(0), TIMERR_NOERROR);
    EQ("kill-bogus", timeKillEvent(0x12345678u), TIMERR_NOCANDO);
    UINT a = timeSetEvent(1000000, 1, noop_cb, 0, TIME_ONESHOT);
    UINT b = timeSetEvent(1000000, 1, noop_cb, 0, TIME_PERIODIC);
    EQ("ids-nonzero", a && b, 1);
    EQ("ids-distinct", a != b, 1);
    EQ("ids-17-apart", (long long)(b - a), 17);
    EQ("kill-a", timeKillEvent(a), TIMERR_NOERROR);
    UINT c = timeSetEvent(1000000, 1, noop_cb, 0, TIME_ONESHOT);
    EQ("id-not-reused", c != a && c != b && c != 0, 1);
    EQ("kill-b", timeKillEvent(b), TIMERR_NOERROR);
    EQ("kill-b-twice", timeKillEvent(b), TIMERR_NOCANDO);
    EQ("kill-c", timeKillEvent(c), TIMERR_NOERROR);
    end();
}

void entry(void) {
    QueryPerformanceFrequency(&qf_);
    HMODULE combase = LoadLibraryW(L"combase.dll");
    native_ = !(combase && GetProcAddress(combase, "minwine_com_set_pump"));
    if (native_)
        out("observe native yes\n");
    query_res_ = (query_res_fn)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryTimerResolution");
    version();
    caps();
    systime();
    clock_family();
    period();
    bad();
    oneshot();
    periodic();
    two();
    event();
    kill_self();
    kill_sync();
    overdue();
    out(failures ? "m9 winmm: fail\n" : "m9 winmm: pass\n");
    ExitProcess(failures > 255 ? 255 : failures);
}
