// level: crt
// cflags: -fms-extensions
//
// M11, D1427: ntdll's thread pool, timer queues and registered waits, when a pool is
// closed before its objects are, when threads use one object at once and when a thread
// holds the process heap. Self-checking: Windows passes the same checks, but for those of
// the argument `own`.
#include "m11_ntdll_parts.h"

#include <tlhelp32.h>

static HANDLE go;
static volatile LONG count;

static DWORD threads(void) {
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    THREADENTRY32 e = {.dwSize = sizeof e};
    DWORD n = 0;
    for (BOOL more = Thread32First(s, &e); more; more = Thread32Next(s, &e)) n += e.th32OwnerProcessID == GetCurrentProcessId();
    CloseHandle(s);
    return n;
}

static void CALLBACK ticks(void *p, BOOLEAN fired) { (void)p, (void)fired, InterlockedIncrement(&count); }

static FILETIME *in(LONGLONG ms, FILETIME *f) {
    LONGLONG t = -10000 * ms;
    f->dwLowDateTime = (DWORD)t, f->dwHighDateTime = (DWORD)(t >> 32);
    return f;
}

static void CALLBACK counted(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)p, (void)w, InterlockedIncrement(&count); }
static void CALLBACK timed(PTP_CALLBACK_INSTANCE i, void *p, PTP_TIMER t) { (void)i, (void)p, (void)t, InterlockedIncrement(&count); }
static void CALLBACK waited(PTP_CALLBACK_INSTANCE i, void *p, PTP_WAIT w, TP_WAIT_RESULT r) { (void)i, (void)p, (void)w, (void)r, InterlockedIncrement(&count); }

// ------------------------------------------------------- a pool closed early

static void CALLBACK gated(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)p, (void)w, WaitForSingleObject(go, INFINITE); }
static void CALLBACK first_gated(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)i, (void)w;
    InterlockedIncrement(&count);
    SetEvent(p), WaitForSingleObject(go, INFINITE);
}

/// A pool that is closed while a callback runs and others are queued: that one ends, the
/// others are dropped, and a wait for them returns (native run A31). Nothing is written to
/// what was the pool's.
static void pool_closed_early(void) {
    BOOL ok = TRUE;
    HANDLE runs = event(FALSE);
    go = event(TRUE);
    for (int round = 0; round < 50 && ok; round++) {
        TP_CALLBACK_ENVIRON e;
        InitializeThreadpoolEnvironment(&e);
        PTP_POOL pool = CreateThreadpool(NULL);
        SetThreadpoolThreadMaximum(pool, 1), SetThreadpoolCallbackPool(&e, pool);
        PTP_WORK w = CreateThreadpoolWork(first_gated, runs, &e);
        count = 0;
        for (int i = 0; i < 1 + round % 4; i++) SubmitThreadpoolWork(w);
        ok = ends(runs, 10000);
        CloseThreadpool(pool);
        // What was the pool's is another's now, if it was freed.
        void *others[40];
        for (int i = 0; i < 40; i++) others[i] = memset(HeapAlloc(GetProcessHeap(), 0, 60 + 4 * i), 0x11, 60 + 4 * i);
        SetEvent(go);
        WaitForThreadpoolWorkCallbacks(w, FALSE);
        SAY(count == 1, "round %d: %ld callbacks", round, count);
        ok &= count == 1;
        CloseThreadpoolWork(w);
        for (int i = 0; i < 40; i++) {
            for (int k = 0; k < 60 + 4 * i; k++) ok &= ((BYTE *)others[i])[k] == 0x11;
            HeapFree(GetProcessHeap(), 0, others[i]);
        }
        ResetEvent(go);
    }
    check(ok, "pool.closed-early");
}

static void CALLBACK simple(PTP_CALLBACK_INSTANCE i, void *p) { (void)i, (void)p, InterlockedIncrement(&count); }

/// What is posted, set or armed after its pool was closed does not run, and nobody is told
/// (native run A32). A wait for the timer and the wait returns, for the work one that cancels.
/// With `plain` one that does not cancel: on Windows it stands for ever.
static void used_after(BOOL plain, const char *what) {
    BOOL ok = TRUE;
    for (int round = 0; round < 50 && ok; round++) {
        TP_CALLBACK_ENVIRON e;
        InitializeThreadpoolEnvironment(&e);
        PTP_POOL pool = CreateThreadpool(NULL);
        SetThreadpoolCallbackPool(&e, pool);
        PTP_WORK w = CreateThreadpoolWork(counted, NULL, &e);
        PTP_TIMER t = CreateThreadpoolTimer(timed, NULL, &e);
        PTP_WAIT a = CreateThreadpoolWait(waited, NULL, &e);
        HANDLE set_ = CreateEventA(NULL, TRUE, TRUE, NULL);
        // Of a pool that has had a thread, and of one that has not.
        if (round % 2) SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
        CloseThreadpool(pool);
        count = 0;
        FILETIME f;
        SubmitThreadpoolWork(w), SubmitThreadpoolWork(w);
        SetThreadpoolTimer(t, in(1, &f), 0, 0), SetThreadpoolWait(a, set_, NULL);
        ok = TrySubmitThreadpoolCallback(simple, NULL, &e);
        Sleep(20);
        WaitForThreadpoolWorkCallbacks(w, !plain), WaitForThreadpoolTimerCallbacks(t, FALSE), WaitForThreadpoolWaitCallbacks(a, FALSE);
        ok &= !count;
        CloseThreadpoolWork(w), CloseThreadpoolTimer(t), CloseThreadpoolWait(a), CloseHandle(set_);
    }
    check(ok && HeapValidate(GetProcessHeap(), 0, NULL), what);
}
static void pool_used_after(void) { used_after(FALSE, "pool.used-after"); }
static void pool_waited_after(void) { used_after(TRUE, "pool.waited-after"); }

/// The threads of pools that are closed end.
static void pool_threads_end(void) {
    DWORD before = threads(), after = 0;
    for (int i = 0; i < 30; i++) {
        TP_CALLBACK_ENVIRON e;
        InitializeThreadpoolEnvironment(&e);
        PTP_POOL pool = CreateThreadpool(NULL);
        SetThreadpoolCallbackPool(&e, pool);
        PTP_WORK w = CreateThreadpoolWork(counted, NULL, &e);
        if (i % 3) SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
        CloseThreadpool(pool);
        CloseThreadpoolWork(w);
    }
    for (int i = 0; i < 300 && (after = threads()) > before + 5; i++) Sleep(10);
    SAY(after <= before + 5, "threads: %lu before, %lu after", before, after);
    check(after <= before + 5, "pool.threads-end");
}

// ------------------------------------------------------- the heap held

static PTP_TIMER ticking;
static PTP_WAIT armed;
static PTP_WORK posted;

/// Holds the process heap while the pool's threads have callbacks to queue, and uses
/// the pool meanwhile, as a walk of the heap in a debugging tool does.
static DWORD WINAPI holds_heap(void *p) {
    FILETIME f;
    (void)p;
    HeapLock(GetProcessHeap());
    SetEvent(go);
    for (int i = 0; i < 40; i++) {
        SetThreadpoolTimer(ticking, in(1, &f), 1, 0);
        Sleep(1);
    }
    HeapUnlock(GetProcessHeap());
    return 0;
}
static DWORD WINAPI holds_heap_wait(void *p) {
    (void)p;
    HeapLock(GetProcessHeap());
    for (int i = 0; i < 40; i++) {
        SetThreadpoolWait(armed, go, NULL);
        SetEvent(go);
        Sleep(1);
    }
    HeapUnlock(GetProcessHeap());
    return 0;
}
static DWORD WINAPI holds_heap_work(void *p) {
    (void)p;
    HeapLock(GetProcessHeap());
    SetEvent(go);
    for (int i = 0; i < 100; i++) Sleep(1), SubmitThreadpoolWork(posted);
    HeapUnlock(GetProcessHeap());
    return 0;
}

static void CALLBACK slow(PTP_CALLBACK_INSTANCE i, void *p, PTP_TIMER t) { (void)i, (void)p, (void)t, Sleep(3000); }

static void heap_held_timer(void) {
    go = event(FALSE);
    ticking = CreateThreadpoolTimer(slow, NULL, NULL);
    FILETIME f;
    // The timer's thread, and a callback for each millisecond.
    SetThreadpoolTimer(ticking, in(1, &f), 1, 0);
    Sleep(30);
    check(ends(start(holds_heap, NULL), 10000), "heap-held.timer");
}
static void heap_held_wait(void) {
    go = event(FALSE);
    armed = CreateThreadpoolWait(waited, NULL, NULL);
    SetThreadpoolWait(armed, go, NULL), SetEvent(go);
    WaitForThreadpoolWaitCallbacks(armed, FALSE);
    check(ends(start(holds_heap_wait, NULL), 10000), "heap-held.wait");
}
/// Much work that is done at once: more than a pool keeps memory for.
static void heap_held_work(void) {
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    PTP_POOL pool = CreateThreadpool(NULL);
    SetThreadpoolThreadMaximum(pool, 4), SetThreadpoolCallbackPool(&e, pool);
    go = event(TRUE), posted = CreateThreadpoolWork(gated, NULL, &e);
    for (int i = 0; i < 3000; i++) SubmitThreadpoolWork(posted);
    check(ends(start(holds_heap_work, NULL), 10000), "heap-held.work");
}

// ------------------------------------------------------- one wait, two threads

static HANDLE never[2];

static DWORD WINAPI arms(void *p) {
    for (int i = 0; i < 20000; i++) SetThreadpoolWait(armed, never[(ULONG_PTR)p], NULL);
    return 0;
}

/// A wait that two threads arm waits for one object, and for none once it is disarmed.
static void wait_armed_by_two(void) {
    BOOL ok = TRUE;
    for (int round = 0; round < 10 && ok; round++) {
        never[0] = event(TRUE), never[1] = event(TRUE), count = 0;
        armed = CreateThreadpoolWait(waited, NULL, NULL);
        HANDLE t[2] = {start(arms, (void *)0), start(arms, (void *)1)};
        ok = ends(t[0], 30000) && ends(t[1], 30000);
        SetThreadpoolWait(armed, NULL, NULL);
        WaitForThreadpoolWaitCallbacks(armed, TRUE);
        CloseThreadpoolWait(armed);
        SetEvent(never[0]), SetEvent(never[1]);
        Sleep(20);
        SAY(!count, "%ld callbacks after the wait was closed", count);
        ok &= !count;
    }
    check(ok, "wait.armed-by-two");
}

static BOOL signaled(HANDLE e) {
    static LONG(NTAPI *query)(HANDLE, ULONG, void *, ULONG, ULONG *);
    if (!query) query = (void *)nt("NtQueryEvent");
    LONG info[2] = {0};
    return !query(e, 0, info, sizeof info, NULL) && info[1];
}

/// A wait for another object, armed while the first one's thread is on its way to the
/// callback: the second object still gets one.
static void wait_armed_again(void) {
    BOOL ok = TRUE;
    HANDLE first = event(FALSE), second = event(FALSE);
    armed = CreateThreadpoolWait(waited, NULL, NULL);
    for (int round = 0; round < 3000 && ok; round++) {
        SetThreadpoolWait(armed, first, NULL);
        if (round % 2) Sleep(0);
        SetEvent(first);
        for (int spin = 0; spin < 20 * (round % 100); spin++) YieldProcessor();
        SetThreadpoolWait(armed, second, NULL);
        SetEvent(second);
        for (int i = 0; i < 1000 && signaled(second); i++) Sleep(i > 20);
        ok = !signaled(second);
        SAY(ok, "round %d: nobody waits for the second object", round);
        SetThreadpoolWait(armed, NULL, NULL);
        WaitForThreadpoolWaitCallbacks(armed, TRUE);
        ResetEvent(first), ResetEvent(second);
    }
    check(ok, "wait.armed-again");
}

/// A wait that is armed again and again for the event it waits for hears each signal.
static volatile LONG stop;
static DWORD WINAPI arms_first(void *p) {
    while (!stop) SetThreadpoolWait(armed, p, NULL);
    return 0;
}
static void wait_armed_for_same(void) {
    BOOL ok = TRUE;
    HANDLE e = event(FALSE);
    armed = CreateThreadpoolWait(waited, NULL, NULL);
    HANDLE t = start(arms_first, e);
    for (int round = 0; round < 3000 && ok; round++) {
        LONG before = count;
        SetEvent(e);
        for (int i = 0; i < 3000 && count == before; i++) Sleep(i > 20);
        ok = count > before;
        SAY(ok, "round %d: no callback, the event is %s", round, signaled(e) ? "set" : "not set");
    }
    stop = 1, ends(t, 10000);
    check(ok, "wait.armed-for-same");
}

// ------------------------------------------------------- cleanup groups

/// No callback runs after the members of a group are closed, also when what is queued
/// was to run and their timers were set.
static void group_closed(void) {
    BOOL ok = TRUE;
    for (int round = 0; round < 400 && ok; round++) {
        TP_CALLBACK_ENVIRON e;
        InitializeThreadpoolEnvironment(&e);
        PTP_CLEANUP_GROUP g = CreateThreadpoolCleanupGroup();
        SetThreadpoolCallbackCleanupGroup(&e, g, NULL);
        FILETIME f;
        for (int i = 0; i < 16; i++) SetThreadpoolTimer(CreateThreadpoolTimer(timed, NULL, &e), in(1, &f), 1, 0);
        Sleep(round % 3);
        CloseThreadpoolCleanupGroupMembers(g, round % 4 == 3, NULL);
        LONG at = count;
        Sleep(2);
        ok = count == at;
        SAY(ok, "round %d: %ld callbacks after the members were closed", round, count - at);
        CloseThreadpoolCleanupGroup(g);
    }
    check(ok, "group.closed");
}

// ------------------------------------------------------- what a bad pointer leaves

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
#define GET(name) name##_t name = (name##_t)nt(#name)

NT(LONG, TpAllocPool, void *, void *);
NT(LONG, TpAllocCleanupGroup, void *);
NT(LONG, TpAllocWork, void *, void *, void *, void *);
NT(LONG, TpAllocIoCompletion, void *, HANDLE, void *, void *, void *);
NT(LONG, RtlCreateTimerQueue, void *);
NT(LONG, RtlCreateTimer, HANDLE, void *, void *, void *, ULONG, ULONG, ULONG);
NT(LONG, RtlRegisterWait, void *, HANDLE, void *, void *, ULONG, ULONG);
NT(LONG, RtlCreateUserStack, SIZE_T, SIZE_T, ULONG_PTR, SIZE_T, ULONG_PTR, void *);

static void leaves(void) {
    GET(TpAllocPool); GET(TpAllocCleanupGroup); GET(TpAllocWork); GET(RtlCreateTimerQueue); GET(RtlCreateTimer);
    GET(RtlRegisterWait);
    void *bad = no_page();
    HANDLE q = CreateTimerQueue(), never_set = event(TRUE);
    LEAVES_NOTHING("pool", TpAllocPool(bad, NULL));
    LEAVES_NOTHING("cleanup-group", TpAllocCleanupGroup(bad));
    LEAVES_NOTHING("work", TpAllocWork(bad, counted, NULL, NULL));
    LEAVES_NOTHING("timer-queue", RtlCreateTimerQueue(bad));
    LEAVES_NOTHING("timer", RtlCreateTimer(q, bad, ticks, NULL, 100000, 0, 0));
    LEAVES_NOTHING("registered-wait", RtlRegisterWait(bad, never_set, ticks, NULL, INFINITE, 0));
}
/// An environment with a pool that is none.
static void leaves_bad_pool(void) {
    GET(TpAllocWork);
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    e.Pool = no_page();
    void *work;
    LEAVES_NOTHING("bad-pool", TpAllocWork(&work, counted, NULL, &e));
}
static void CALLBACK read_done(PTP_CALLBACK_INSTANCE i, void *p, void *o, ULONG result, ULONG_PTR n, PTP_IO io) {
    (void)i, (void)p, (void)o, (void)io;
    if (!result && n == 5) InterlockedIncrement(&count);
}
/// A file whose I/O object could not be given out has none: another one can be made.
static void io_place(void) {
    GET(TpAllocIoCompletion);
    char path[MAX_PATH], text[8] = "";
    DWORD n;
    GetTempPathA(sizeof path - 32, path), strcat(path, "m11_ntdll_pool_io.txt");
    HANDLE f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    OVERLAPPED o = {.hEvent = (HANDLE)((ULONG_PTR)event(TRUE) | 1)};
    if (!WriteFile(f, "hello", 5, NULL, &o)) GetOverlappedResult(f, &o, &n, TRUE);
    void *bad = no_page();
    LEAVES_NOTHING("io", TpAllocIoCompletion(bad, f, read_done, NULL, NULL));
    PTP_IO io = CreateThreadpoolIo(f, read_done, NULL, NULL);
    SAY(io != NULL, "error %lu", GetLastError());
    check(io != NULL, "io.made-after");
    if (!io) return;
    OVERLAPPED r = {0};
    StartThreadpoolIo(io);
    ReadFile(f, text, 5, NULL, &r);
    for (int i = 0; i < 1000 && !count; i++) Sleep(10);
    WaitForThreadpoolIoCallbacks(io, FALSE);
    check(count == 1 && !strcmp(text, "hello"), "io.read-after");
    CloseHandle(f), CloseThreadpoolIo(io);
}
/// A pipe whose server end is read with thread-pool I/O.
typedef struct { HANDLE server, client; PTP_IO io; OVERLAPPED o; char text[8]; } PIPE;
static void piped(PIPE *p) {
    static int n;
    char name[80];
    sprintf(name, "\\\\.\\pipe\\m11_ntdll_pool_%lu_%d", GetCurrentProcessId(), n++);
    *p = (PIPE){.server = CreateNamedPipeA(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 1, 256, 256, 0, NULL)};
    p->client = CreateFileA(name, GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    p->io = CreateThreadpoolIo(p->server, read_done, NULL, NULL);
    p->o.hEvent = event(TRUE);
}
/// Its read, which waits, then ends.
static BOOL reads(PIPE *p) { return !ReadFile(p->server, p->text, 5, NULL, &p->o) && GetLastError() == ERROR_IO_PENDING; }
static BOOL written(PIPE *p) {
    DWORD n;
    return WriteFile(p->client, "hello", 5, &n, NULL) && ends(p->o.hEvent, 10000);
}
static BOOL called(LONG times) {
    for (int i = 0; i < 1000 && count < times; i++) Sleep(10);
    return count == times;
}
/// The callback of a started operation comes though its object is closed.
static void io_released(void) {
    PIPE p;
    int waiting = 0, came = 0;
    for (int round = 0; round < 32; round++) {
        piped(&p), count = 0;
        StartThreadpoolIo(p.io), waiting += reads(&p);
        CloseThreadpoolIo(p.io);
        came += written(&p) && called(1);
        CloseHandle(p.server), CloseHandle(p.client), CloseHandle(p.o.hEvent);
    }
    SAY(came == 32, "%d wait, %d callbacks", waiting, came);
    check(waiting == 32 && came == 32, "io.called-after-close");
}
/// A packet that nobody started, whose object is closed, is nobody's: what has the
/// object's memory now stays as it is, and the I/O of others goes on.
static void io_late(void) {
    enum { MANY = 64, SIZE = 184 };
    PIPE late, other;
    BYTE *blocks[MANY];
    int changed = 0;
    piped(&late), piped(&other), count = 0;
    check(reads(&late), "io.late-waits");
    CloseThreadpoolIo(late.io);
    for (int i = 0; i < MANY; i++) blocks[i] = memset(HeapAlloc(GetProcessHeap(), 0, SIZE), 1, SIZE);
    check(written(&late), "io.late-written");
    Sleep(100);
    check(!count, "io.late-calls-nobody");
    StartThreadpoolIo(other.io);
    BOOL ok = reads(&other) && written(&other) && called(1);
    for (int i = 0; i < MANY; i++)
        for (int k = 0; k < SIZE; k++) changed += blocks[i][k] != 1;
    SAY(ok && !changed, "%ld callbacks, %d bytes of others changed", count, changed);
    check(ok, "io.others-go-on"), check(!changed, "io.nothing-written");
}
/// Windows leaves the stack (native run A31).
static void leaves_stack(void) {
    GET(RtlCreateUserStack);
    void *bad = no_page();
    LEAVES_NOTHING("user-stack", RtlCreateUserStack(0x1000, 0x10000, 0, 0x1000, 0x10000, bad));
}

// ------------------------------------------------------- timer queues

static HANDLE queue, timers[16];

static void CALLBACK deletes_itself(void *p, BOOLEAN fired) {
    (void)fired;
    InterlockedIncrement(&count);
    // The timer may be the queue's to delete already: then this raises (native run A31).
    HANDLE t = timers[(ULONG_PTR)p];
    if (t) CAUGHT(DeleteTimerQueueTimer(queue, t, NULL));
}

/// A timer whose callback deletes it, while another thread deletes the queue and waits.
/// Windows stands for ever once the callback's deletion has raised (native run A32).
static void queue_and_its_timers(void) {
    BOOL ok = TRUE;
    for (int round = 0; round < 1500 && ok; round++) {
        queue = CreateTimerQueue(), memset(timers, 0, sizeof timers);
        for (ULONG_PTR i = 0; i < 16; i++) CreateTimerQueueTimer(&timers[i], queue, deletes_itself, (void *)i, i % 3, 0, 0);
        for (int spin = 0; spin < round % 400; spin++) YieldProcessor();
        if (round % 3 == 2) Sleep(1);
        ok = DeleteTimerQueueEx(queue, INVALID_HANDLE_VALUE);
    }
    check(ok && HeapValidate(GetProcessHeap(), 0, NULL), "queue.timers-delete-themselves");
}

/// The timer thread of a queue goes with it.
static void queue_threads_end(void) {
    DWORD before = threads(), after = 0;
    BOOL ok = TRUE;
    for (int i = 0; i < 40; i++) {
        HANDLE q = CreateTimerQueue(), t;
        count = 0;
        ok &= CreateTimerQueueTimer(&t, q, ticks, NULL, 0, 0, i % 2 ? WT_EXECUTEINTIMERTHREAD : WT_EXECUTEINPERSISTENTTHREAD);
        for (int k = 0; k < 1000 && !count; k++) Sleep(1);
        ok &= count == 1 && DeleteTimerQueueEx(q, INVALID_HANDLE_VALUE);
    }
    for (int i = 0; i < 300 && (after = threads()) > before + 6; i++) Sleep(10);
    SAY(after <= before + 6, "threads: %lu before, %lu after", before, after);
    check(ok && after <= before + 6, "queue.threads-end");
}

/// A callback that sets its own timer again while the queue is deleted, which may raise
/// (native run A31): none comes after that.
static void CALLBACK sets_itself(void *p, BOOLEAN fired) {
    (void)fired;
    InterlockedIncrement(&count);
    HANDLE t = timers[(ULONG_PTR)p];
    if (t) CAUGHT(ChangeTimerQueueTimer(queue, t, 0, 1));
}
static void queue_timers_set(void) {
    BOOL ok = TRUE;
    for (int round = 0; round < 300 && ok; round++) {
        queue = CreateTimerQueue(), memset(timers, 0, sizeof timers);
        for (ULONG_PTR i = 0; i < 16; i++) CreateTimerQueueTimer(&timers[i], queue, sets_itself, (void *)i, i % 3, 1, 0);
        Sleep(round % 4);
        ok = DeleteTimerQueueEx(queue, INVALID_HANDLE_VALUE);
        LONG at = count;
        Sleep(round % 3);
        ok &= at == count;
    }
    check(ok && HeapValidate(GetProcessHeap(), 0, NULL), "queue.timers-set-themselves");
}

// ------------------------------------------------------- registered waits

static HANDLE registered[8], signal[8];

static void CALLBACK unregisters(void *p, BOOLEAN timeout) {
    (void)timeout;
    InterlockedIncrement(&count);
    HANDLE h = InterlockedExchangePointer(&registered[(ULONG_PTR)p], NULL);
    if (h) UnregisterWait(h);
}

/// A wait whose callback ends it, or else the thread that made it.
static void waits_unregistered(void) {
    BOOL ok = TRUE;
    for (int i = 0; i < 8; i++) signal[i] = event(FALSE);
    for (int round = 0; round < 500 && ok; round++) {
        for (ULONG_PTR i = 0; i < 8; i++) ok &= RegisterWaitForSingleObject(&registered[i], signal[i], unregisters, (void *)i, i % 2 ? 1 : INFINITE, WT_EXECUTEDEFAULT);
        for (int i = 0; i < 8; i += 2) SetEvent(signal[i]);
        for (int spin = 0; spin < 50 * (round % 40); spin++) YieldProcessor();
        for (int i = 0; i < 8; i++) {
            HANDLE h = InterlockedExchangePointer(&registered[i], NULL);
            if (h) ok &= UnregisterWaitEx(h, INVALID_HANDLE_VALUE);
        }
        Sleep(round % 2);
    }
    check(ok && HeapValidate(GetProcessHeap(), 0, NULL), "wait.unregistered");
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"pool-closed-early", pool_closed_early, FALSE},
        {"pool-used-after", pool_used_after, FALSE},
        {"pool-waited-after", pool_waited_after, TRUE},
        {"pool-threads-end", pool_threads_end, FALSE},
        {"heap-held-timer", heap_held_timer, FALSE},
        {"heap-held-wait", heap_held_wait, FALSE},
        {"heap-held-work", heap_held_work, FALSE},
        {"wait-armed-by-two", wait_armed_by_two, FALSE},
        {"wait-armed-again", wait_armed_again, FALSE},
        {"wait-armed-for-same", wait_armed_for_same, FALSE},
        {"group-closed", group_closed, FALSE},
        {"leaves", leaves, FALSE},
        {"leaves-bad-pool", leaves_bad_pool, FALSE},
        {"io-place", io_place, FALSE}, {"io-released", io_released, FALSE}, {"io-late", io_late, TRUE},
        {"leaves-stack", leaves_stack, TRUE},
        {"queue-and-its-timers", queue_and_its_timers, TRUE},
        {"queue-threads-end", queue_threads_end, FALSE},
        {"queue-timers-set", queue_timers_set, FALSE},
        {"waits-unregistered", waits_unregistered, FALSE},
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
