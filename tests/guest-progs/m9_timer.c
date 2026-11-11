// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 08 (D253): waitable timers, checked by the program itself. Each
// family prints "<name>: ok" or "FAIL <name> <detail>"; the program prints
// "m9 timer: pass" (or "fail") and exits with the number of failures.
// Handles, thread ids and times are compared, never printed. The timing
// limits are generous (a due time of 10 to 200 ms, a limit of 5 s): the
// checks are about behaviour, not latency. Native Windows behaviour is not
// observed yet; the lines marked "documented" follow Microsoft's
// SetWaitableTimer, CancelWaitableTimer, CreateWaitableTimerEx and
// CreateEvent pages, the others the D253 choices.
//
// - relative: a manual-reset timer set 200 ms out (negative due time) is
//   not signalled at once, is signalled within 5 s and not before 100 ms,
//   and stays signalled for every later wait (documented: a manual-reset
//   timer stays signalled until SetWaitableTimer is called again).
// - absolute: a due time of GetSystemTimeAsFileTime + 200 ms (a positive
//   FILETIME) fires within 5 s and not before 100 ms; an absolute time in
//   the past fires at once.
// - periodic: a synchronization timer set 20 ms out with a 20 ms period
//   releases three consecutive waits; after CancelWaitableTimer (and taking
//   a signal that may have come just before it) no wait is released for
//   300 ms.
// - synchronization: one wait takes a synchronization timer's signal, the
//   next zero-timeout wait times out (documented: auto reset).
// - cancel: a timer cancelled 200 ms before its due time does not fire in
//   the next 600 ms; a signalled timer stays signalled after
//   CancelWaitableTimer (documented), and a new SetWaitableTimer resets it
//   (documented for manual-reset timers).
// - apc: SetWaitableTimer with a completion routine; SleepEx(INFINITE, TRUE)
//   returns WAIT_IO_COMPLETION after the routine ran once, on this thread,
//   with its argument and a FILETIME (low, high) within a second of the
//   set and of the return (documented). The routine never runs in a
//   non-alertable wait, which still sees the timer signalled; the next
//   alertable SleepEx(0) runs it. A timer set by another thread runs its
//   routine on that thread (documented: the thread that set the timer).
// - generation: a routine queued by an expiry and then cancelled by
//   CancelWaitableTimer never runs (documented: it cancels outstanding
//   APCs); a timer set again after an expiry runs only the new routine,
//   once.
// - race: 300 times, SetWaitableTimer (1 ms, a routine with the round's
//   number) then CancelWaitableTimer, with 0 to 2 ms between them; no
//   cancelled round's routine ever runs. A final set runs exactly once.
// - many: 32 timers 10 to 320 ms out, half relative and half absolute,
//   release one WaitForMultipleObjects(wait all) within 5 s.
// - names: a named timer is created once (ERROR_ALREADY_EXISTS the second
//   time, the same object), opened by OpenWaitableTimerW, refused to
//   CreateEventW of the same name (documented: ERROR_INVALID_HANDLE); an
//   unknown name gives ERROR_FILE_NOT_FOUND.
// - errors: TIMER_MODIFY_STATE is needed to set and to cancel
//   (ERROR_ACCESS_DENIED); a negative period fails (documented,
//   ERROR_INVALID_PARAMETER); SetEvent on a timer fails
//   (ERROR_INVALID_HANDLE); CreateWaitableTimerExW refuses an unknown flag
//   (ERROR_INVALID_PARAMETER, unverified natively); a timer from
//   CreateWaitableTimerExW with CREATE_WAITABLE_TIMER_MANUAL_RESET stays
//   signalled. fResume: SetWaitableTimer succeeds and the timer fires (the
//   last error, ERROR_NOT_SUPPORTED or 0 depending on the system, is not
//   checked). SetWaitableTimerEx with no wake context and no tolerable
//   delay resets the timer and fires it as SetWaitableTimer does.
// - pool (threadpool timers, D254): a timer with an absolute due time in
//   the past runs its callback once, at once, on a pool thread, not on the
//   thread that set it; a periodic timer (2 s) due 10.5 periods ago runs one
//   callback at once and never more callbacks than expiries since the set
//   (D254: one callback per expiry, the next at the first period boundary
//   after now; unverified natively); a 10 ms periodic timer set to NULL
//   after its third callback runs no callback once the ones already queued
//   are done (documented: NULL stops new callbacks, queued ones still
//   occur); a timer set 100 ms out and set again 60 s out never runs at
//   its first due time (documented: a set cancels the previous one).

#include "k32.h"

#define LIMIT 5000
#define MS 10000LL

static int failures;

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void report(const char *what, int bad) {
    if (!bad) {
        out(what);
        out(": ok\n");
    }
}

static long long now_ms(void) {
    return (long long)GetTickCount64();
}

static long long filetime(void) {
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    return (long long)(((unsigned long long)ft.dwHighDateTime << 32) | ft.dwLowDateTime);
}

static BOOL set_rel(HANDLE t, long long ms, LONG period, PTIMERAPCROUTINE routine, void *arg) {
    LARGE_INTEGER due;
    due.QuadPart = -ms * MS;
    return SetWaitableTimer(t, &due, period, routine, arg, FALSE);
}

static BOOL set_abs(HANDLE t, long long at, LONG period) {
    LARGE_INTEGER due;
    due.QuadPart = at;
    return SetWaitableTimer(t, &due, period, 0, 0, FALSE);
}

// ---- relative ----

static void relative(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, TRUE, 0);
    if (!t)
        bad++, fail("relative create", GetLastError());
    long long start = now_ms();
    if (!set_rel(t, 200, 0, 0, 0))
        bad++, fail("relative set", GetLastError());
    if (WaitForSingleObject(t, 0) != WAIT_TIMEOUT)
        bad++, fail("relative early", 0);
    DWORD w = WaitForSingleObject(t, LIMIT);
    long long took = now_ms() - start;
    if (w != WAIT_OBJECT_0)
        bad++, fail("relative fired", w);
    if (took < 100)
        bad++, fail("relative too soon ms", took);
    for (int i = 0; i < 3; i++)
        if (WaitForSingleObject(t, 0) != WAIT_OBJECT_0)
            bad++, fail("relative stays signalled", i);
    CloseHandle(t);
    report("relative", bad);
}

// ---- absolute ----

static void absolute(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, TRUE, 0);
    long long start = now_ms();
    if (!set_abs(t, filetime() + 200 * MS, 0))
        bad++, fail("absolute set", GetLastError());
    DWORD w = WaitForSingleObject(t, LIMIT);
    long long took = now_ms() - start;
    if (w != WAIT_OBJECT_0)
        bad++, fail("absolute fired", w);
    if (took < 100)
        bad++, fail("absolute too soon ms", took);
    if (!set_abs(t, filetime() - 1000 * MS, 0))
        bad++, fail("absolute past set", GetLastError());
    if ((w = WaitForSingleObject(t, LIMIT)) != WAIT_OBJECT_0)
        bad++, fail("absolute past fired", w);
    CloseHandle(t);
    report("absolute", bad);
}

// ---- periodic ----

static void periodic(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, FALSE, 0);
    if (!set_rel(t, 20, 20, 0, 0))
        bad++, fail("periodic set", GetLastError());
    for (int i = 0; i < 3; i++) {
        DWORD w = WaitForSingleObject(t, LIMIT);
        if (w != WAIT_OBJECT_0)
            bad++, fail("periodic expiry", i);
    }
    if (!CancelWaitableTimer(t))
        bad++, fail("periodic cancel", GetLastError());
    WaitForSingleObject(t, 0);
    DWORD w = WaitForSingleObject(t, 300);
    if (w != WAIT_TIMEOUT)
        bad++, fail("periodic after cancel", w);
    CloseHandle(t);
    report("periodic", bad);
}

// ---- synchronization ----

static void synchronization(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, FALSE, 0);
    set_rel(t, 10, 0, 0, 0);
    DWORD w = WaitForSingleObject(t, LIMIT);
    if (w != WAIT_OBJECT_0)
        bad++, fail("synchronization fired", w);
    if ((w = WaitForSingleObject(t, 0)) != WAIT_TIMEOUT)
        bad++, fail("synchronization taken by one wait", w);
    CloseHandle(t);
    report("synchronization", bad);
}

// ---- cancel ----

static void cancel(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, TRUE, 0);
    set_rel(t, 200, 0, 0, 0);
    if (!CancelWaitableTimer(t))
        bad++, fail("cancel", GetLastError());
    DWORD w = WaitForSingleObject(t, 600);
    if (w != WAIT_TIMEOUT)
        bad++, fail("cancel fired", w);
    set_rel(t, 10, 0, 0, 0);
    if ((w = WaitForSingleObject(t, LIMIT)) != WAIT_OBJECT_0)
        bad++, fail("cancel then set", w);
    if (!CancelWaitableTimer(t))
        bad++, fail("cancel signalled", GetLastError());
    if ((w = WaitForSingleObject(t, 0)) != WAIT_OBJECT_0)
        bad++, fail("cancel keeps the state", w);
    set_rel(t, 200, 0, 0, 0);
    if ((w = WaitForSingleObject(t, 0)) != WAIT_TIMEOUT)
        bad++, fail("set resets the state", w);
    CloseHandle(t);
    report("cancel", bad);
}

// ---- apc ----

static volatile LONG calls;
static volatile DWORD apc_tid;
static void *volatile apc_arg;
static volatile long long apc_time;

static void CALLBACK completion(LPVOID arg, DWORD low, DWORD high) {
    apc_tid = GetCurrentThreadId();
    apc_arg = arg;
    apc_time = (long long)(((unsigned long long)high << 32) | low);
    InterlockedIncrement(&calls);
}

static HANDLE shared_timer;
static volatile DWORD setter_tid;

static DWORD WINAPI setter(LPVOID p) {
    (void)p;
    setter_tid = GetCurrentThreadId();
    set_rel(shared_timer, 20, 0, completion, (void *)0x5E7);
    return SleepEx(LIMIT, TRUE);
}

static void apc(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, TRUE, 0);
    calls = 0;
    long long before = filetime();
    if (!set_rel(t, 20, 0, completion, (void *)0xA9C))
        bad++, fail("apc set", GetLastError());
    DWORD s = SleepEx(INFINITE, TRUE);
    long long after = filetime();
    if (s != WAIT_IO_COMPLETION)
        bad++, fail("apc sleep result", s);
    if (calls != 1 || apc_tid != GetCurrentThreadId() || apc_arg != (void *)0xA9C)
        bad++, fail("apc calls", calls);
    if (apc_time < before - 1000 * MS || apc_time > after + 1000 * MS)
        bad++, fail("apc time ms from the set", (apc_time - before) / MS);
    if (WaitForSingleObject(t, 0) != WAIT_OBJECT_0)
        bad++, fail("apc timer signalled", 0);
    // A non-alertable wait sees the signal and runs nothing.
    calls = 0;
    set_rel(t, 10, 0, completion, (void *)1);
    if ((s = WaitForSingleObject(t, LIMIT)) != WAIT_OBJECT_0)
        bad++, fail("apc non-alertable wait", s);
    if (calls != 0)
        bad++, fail("apc ran in a non-alertable wait", calls);
    if ((s = SleepEx(0, TRUE)) != WAIT_IO_COMPLETION || calls != 1)
        bad++, fail("apc at the next alertable call", calls);
    // Set on another thread: the routine runs there.
    calls = 0;
    shared_timer = t;
    HANDLE th = CreateThread(0, 0, setter, 0, 0, 0);
    WaitForSingleObject(th, 2 * LIMIT);
    DWORD code = 0;
    GetExitCodeThread(th, &code);
    CloseHandle(th);
    if (code != WAIT_IO_COMPLETION)
        bad++, fail("apc other thread result", code);
    if (calls != 1 || apc_tid != setter_tid || apc_arg != (void *)0x5E7)
        bad++, fail("apc other thread", calls);
    if (SleepEx(0, TRUE) != 0 || calls != 1)
        bad++, fail("apc not on the main thread", calls);
    CloseHandle(t);
    report("apc", bad);
}

// ---- generation ----

static void generation(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, TRUE, 0);
    calls = 0;
    // Expired, its routine queued but not run, then cancelled.
    set_rel(t, 10, 0, completion, (void *)1);
    WaitForSingleObject(t, LIMIT);
    if (!CancelWaitableTimer(t))
        bad++, fail("generation cancel", GetLastError());
    DWORD s = SleepEx(0, TRUE);
    if (s != 0 || calls != 0)
        bad++, fail("generation cancelled routine ran", calls);
    // Expired, then set again: only the new routine runs, once.
    set_rel(t, 10, 0, completion, (void *)2);
    WaitForSingleObject(t, LIMIT);
    set_rel(t, 10, 0, completion, (void *)3);
    WaitForSingleObject(t, LIMIT);
    s = SleepEx(LIMIT, TRUE);
    if (s != WAIT_IO_COMPLETION || calls != 1 || apc_arg != (void *)3)
        bad++, fail("generation re-set routine", calls);
    if (SleepEx(0, TRUE) != 0 || calls != 1)
        bad++, fail("generation one call", calls);
    CloseHandle(t);
    report("generation", bad);
}

// ---- race ----

#define ROUNDS 300
#define FINAL ((void *)0xF1A1)

static void race(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, FALSE, 0);
    calls = 0;
    apc_arg = 0;
    for (int i = 1; i <= ROUNDS; i++) {
        set_rel(t, 1, 0, completion, (void *)(ULONG_PTR)i);
        if (i % 3)
            Sleep(i % 3 - 1);
        if (!CancelWaitableTimer(t))
            bad++, fail("race cancel", i);
    }
    // Nothing cancelled ever runs, now or later.
    Sleep(20);
    if (SleepEx(0, TRUE) != 0 || calls != 0)
        bad++, fail("race cancelled routines ran", calls);
    set_rel(t, 5, 0, completion, FINAL);
    DWORD s = SleepEx(LIMIT, TRUE);
    if (s != WAIT_IO_COMPLETION || calls != 1 || apc_arg != FINAL)
        bad++, fail("race final", calls);
    Sleep(20);
    if (SleepEx(0, TRUE) != 0 || calls != 1)
        bad++, fail("race final once", calls);
    CloseHandle(t);
    report("race", bad);
}

// ---- many ----

#define COUNT 32

static void many(void) {
    int bad = 0;
    HANDLE ts[COUNT];
    for (int i = 0; i < COUNT; i++) {
        ts[i] = CreateWaitableTimerW(0, TRUE, 0);
        long long ms = 10 * (i + 1);
        BOOL ok = i % 2 ? set_abs(ts[i], filetime() + ms * MS, 0) : set_rel(ts[i], ms, 0, 0, 0);
        if (!ok)
            bad++, fail("many set", i);
    }
    DWORD w = WaitForMultipleObjects(COUNT, ts, TRUE, LIMIT);
    if (w != WAIT_OBJECT_0)
        bad++, fail("many wait all", w);
    for (int i = 0; i < COUNT; i++)
        CloseHandle(ts[i]);
    report("many", bad);
}

// ---- names ----

static void names(void) {
    int bad = 0;
    SetLastError(0xDEAD);
    HANDLE a = CreateWaitableTimerW(0, TRUE, L"m9_timer_named");
    if (!a || GetLastError() != 0)
        bad++, fail("names create", GetLastError());
    HANDLE b = CreateWaitableTimerW(0, FALSE, L"m9_timer_named");
    if (!b || GetLastError() != ERROR_ALREADY_EXISTS)
        bad++, fail("names exists", GetLastError());
    HANDLE c = OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, L"m9_timer_named");
    if (!c)
        bad++, fail("names open", GetLastError());
    // One object: set through one handle, waited on through the others; it
    // was created manual-reset, whatever the second create asked.
    set_rel(b, 10, 0, 0, 0);
    if (WaitForSingleObject(c, LIMIT) != WAIT_OBJECT_0 || WaitForSingleObject(a, 0) != WAIT_OBJECT_0)
        bad++, fail("names one timer", 0);
    if (CreateEventW(0, TRUE, FALSE, L"m9_timer_named") || GetLastError() != ERROR_INVALID_HANDLE)
        bad++, fail("names event of the name", GetLastError());
    if (OpenWaitableTimerW(TIMER_ALL_ACCESS, FALSE, L"m9_timer_none") || GetLastError() != ERROR_FILE_NOT_FOUND)
        bad++, fail("names unknown", GetLastError());
    CloseHandle(a);
    CloseHandle(b);
    CloseHandle(c);
    report("names", bad);
}

// ---- errors ----

static void errors(void) {
    int bad = 0;
    HANDLE t = CreateWaitableTimerW(0, TRUE, L"m9_timer_errors");
    HANDLE weak = OpenWaitableTimerW(SYNCHRONIZE | TIMER_QUERY_STATE, FALSE, L"m9_timer_errors");
    if (!weak)
        bad++, fail("errors open", GetLastError());
    if (set_rel(weak, 10, 0, 0, 0) || GetLastError() != ERROR_ACCESS_DENIED)
        bad++, fail("errors set access", GetLastError());
    if (CancelWaitableTimer(weak) || GetLastError() != ERROR_ACCESS_DENIED)
        bad++, fail("errors cancel access", GetLastError());
    if (set_rel(t, 10, -1, 0, 0) || GetLastError() != ERROR_INVALID_PARAMETER)
        bad++, fail("errors negative period", GetLastError());
    if (SetEvent(t) || GetLastError() != ERROR_INVALID_HANDLE)
        bad++, fail("errors SetEvent", GetLastError());
    if (CreateWaitableTimerExW(0, 0, 4, TIMER_ALL_ACCESS) || GetLastError() != ERROR_INVALID_PARAMETER)
        bad++, fail("errors flags", GetLastError());
    HANDLE m = CreateWaitableTimerExW(0, 0, CREATE_WAITABLE_TIMER_MANUAL_RESET, TIMER_ALL_ACCESS);
    if (!m)
        bad++, fail("errors ex create", GetLastError());
    set_rel(m, 10, 0, 0, 0);
    if (WaitForSingleObject(m, LIMIT) != WAIT_OBJECT_0 || WaitForSingleObject(m, 0) != WAIT_OBJECT_0)
        bad++, fail("errors ex manual reset", 0);
    LARGE_INTEGER due;
    due.QuadPart = -10 * MS;
    if (!SetWaitableTimer(t, &due, 0, 0, 0, TRUE))
        bad++, fail("errors resume", GetLastError());
    if (WaitForSingleObject(t, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("errors resume fired", 0);
    // SetWaitableTimerEx without a wake context or a tolerable delay is
    // SetWaitableTimer without fResume.
    due.QuadPart = -200 * MS;
    if (!SetWaitableTimerEx(t, &due, 0, 0, 0, 0, 0))
        bad++, fail("errors ex set", GetLastError());
    if (WaitForSingleObject(t, 0) != WAIT_TIMEOUT || WaitForSingleObject(t, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("errors ex set fired", 0);
    CloseHandle(m);
    CloseHandle(weak);
    CloseHandle(t);
    report("errors", bad);
}

// ---- pool ----

static volatile LONG pool_calls;
static volatile LONG pool_on_setter;
static DWORD pool_setter;
static HANDLE pool_event;

static VOID CALLBACK pool_cb(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_TIMER t) {
    (void)i, (void)ctx, (void)t;
    if (GetCurrentThreadId() == pool_setter)
        InterlockedIncrement(&pool_on_setter);
    InterlockedIncrement(&pool_calls);
    SetEvent(pool_event);
}

static void pool_due(FILETIME *ft, long long v) {
    ft->dwLowDateTime = (DWORD)v;
    ft->dwHighDateTime = (DWORD)((unsigned long long)v >> 32);
}

static void pool(void) {
    int bad = 0;
    FILETIME ft;
    pool_setter = GetCurrentThreadId();
    pool_event = CreateEventW(0, FALSE, FALSE, 0);
    // A due time in the past: at once, once, on a pool thread.
    PTP_TIMER t = CreateThreadpoolTimer(pool_cb, 0, 0);
    if (!t)
        bad++, fail("pool create", GetLastError());
    pool_calls = 0;
    pool_due(&ft, filetime() - 1000 * MS);
    SetThreadpoolTimer(t, &ft, 0, 0);
    DWORD w = WaitForSingleObject(pool_event, LIMIT);
    if (w != WAIT_OBJECT_0)
        bad++, fail("pool past fired", w);
    WaitForThreadpoolTimerCallbacks(t, FALSE);
    if (pool_calls != 1)
        bad++, fail("pool past calls", pool_calls);
    if (pool_on_setter)
        bad++, fail("pool callback on the setting thread", pool_on_setter);
    CloseThreadpoolTimer(t);
    // Overdue by 10.5 periods of 2 s: one callback now, the next one 1 s
    // later; never one per missed period.
    t = CreateThreadpoolTimer(pool_cb, 0, 0);
    pool_calls = 0;
    long long start = now_ms();
    pool_due(&ft, filetime() - 21000 * MS);
    SetThreadpoolTimer(t, &ft, 2000, 0);
    if ((w = WaitForSingleObject(pool_event, LIMIT)) != WAIT_OBJECT_0)
        bad++, fail("pool overdue fired", w);
    Sleep(200);
    long long took = now_ms() - start;
    LONG calls = pool_calls;
    // Expiries since the set: one at once, then one per period from 1 s
    // (50 ms of slack between the two clocks).
    LONG most = took < 950 ? 1 : 2 + (LONG)((took - 950) / 2000);
    if (calls < 1 || calls > most)
        bad++, fail("pool overdue calls", calls);
    SetThreadpoolTimer(t, 0, 0, 0);
    WaitForThreadpoolTimerCallbacks(t, TRUE);
    CloseThreadpoolTimer(t);
    // NULL stops a periodic timer: once the queued callbacks have run,
    // none follows.
    t = CreateThreadpoolTimer(pool_cb, 0, 0);
    pool_calls = 0;
    pool_due(&ft, -10 * MS);
    SetThreadpoolTimer(t, &ft, 10, 0);
    for (int i = 0; i < 3; i++)
        if ((w = WaitForSingleObject(pool_event, LIMIT)) != WAIT_OBJECT_0)
            bad++, fail("pool periodic callback", i);
    SetThreadpoolTimer(t, 0, 0, 0);
    WaitForThreadpoolTimerCallbacks(t, FALSE);
    calls = pool_calls;
    Sleep(300);
    if (pool_calls != calls)
        bad++, fail("pool callbacks after NULL", pool_calls - calls);
    CloseThreadpoolTimer(t);
    // Set again before the due time: the first due time never runs.
    t = CreateThreadpoolTimer(pool_cb, 0, 0);
    pool_calls = 0;
    pool_due(&ft, -100 * MS);
    SetThreadpoolTimer(t, &ft, 0, 0);
    pool_due(&ft, -60000 * MS);
    SetThreadpoolTimer(t, &ft, 0, 0);
    Sleep(400);
    if (pool_calls != 0)
        bad++, fail("pool stale due time", pool_calls);
    SetThreadpoolTimer(t, 0, 0, 0);
    WaitForThreadpoolTimerCallbacks(t, TRUE);
    CloseThreadpoolTimer(t);
    CloseHandle(pool_event);
    report("pool", bad);
}

void entry(void) {
    relative();
    absolute();
    periodic();
    synchronization();
    cancel();
    apc();
    generation();
    race();
    many();
    pool();
    names();
    errors();
    out(failures ? "m9 timer: fail\n" : "m9 timer: pass\n");
    ExitProcess(failures);
}
