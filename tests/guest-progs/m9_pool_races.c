// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// D423: the thread pool raced, checked by the program itself. Each family prints "<name>: ok" or "FAIL <name> ..." and the
// program exits with the number of failures. Only documented contracts are
// checked (every submitted callback runs exactly once unless cancelled,
// WaitForThreadpoolWorkCallbacks returns with none pending), so the program
// passes on Windows as well; order and thread counts are not asserted.
//
// - posters: four threads post to one work object at once; every post runs
//   once.
// - objects: four threads each post to their own work object; each count
//   is exact.
// - simple: four threads post simple callbacks; each runs once.
// - wake: one post at a time, waited for, with pauses so the workers go to
//   sleep between posts; a lost wake-up is a timeout.
// - cancel: a waiter cancels a work object's queued callbacks while a
//   poster posts; no callback of it runs after the wait, and the object
//   still works afterwards.
// - pools: private pools with a one-thread maximum, used and closed 200
//   times while their workers are idle or busy. What is still queued at the
//   close is dropped (native run A31, D1427), and the wait returns.
// - chain: each callback posts the next and blocks until it has run, while
//   another callback keeps the workers cycling: every post must find a
//   worker even when every busy one blocks, or the chain hangs (the case a
//   pool that skips or defers wake-ups must survive, D423).
// - idle: once its work is done, the pool's workers sleep: half a second
//   of idleness costs the process far less than half a second of CPU
//   (D424; before it, one worker polled the empty queue for good).

#include "k32.h"

#define POSTS 20000
#define LIMIT 10000

static int failures;

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void ok(const char *what) {
    out(what);
    out(": ok\n");
}

static void join_all(HANDLE *t, int n) {
    for (int i = 0; i < n; i++) {
        WaitForSingleObject(t[i], INFINITE);
        CloseHandle(t[i]);
    }
}

static VOID CALLBACK count_cb(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)i;
    (void)w;
    InterlockedIncrement((volatile LONG *)ctx);
}

// ---- posters ----

static PTP_WORK shared_work;

static DWORD WINAPI poster(LPVOID p) {
    PTP_WORK w = p ? (PTP_WORK)p : shared_work;
    for (int i = 0; i < POSTS; i++)
        SubmitThreadpoolWork(w);
    return 0;
}

static void posters(void) {
    static volatile LONG ran;
    shared_work = CreateThreadpoolWork(count_cb, (PVOID)&ran, 0);
    HANDLE t[4];
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(0, 0, poster, 0, 0, 0);
    join_all(t, 4);
    WaitForThreadpoolWorkCallbacks(shared_work, FALSE);
    if (ran != 4 * POSTS)
        fail("posters: callbacks run", ran);
    else
        ok("posters");
    CloseThreadpoolWork(shared_work);
}

// ---- objects ----

static void objects(void) {
    static volatile LONG ran[4];
    PTP_WORK w[4];
    HANDLE t[4];
    for (int i = 0; i < 4; i++)
        w[i] = CreateThreadpoolWork(count_cb, (PVOID)&ran[i], 0);
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(0, 0, poster, w[i], 0, 0);
    join_all(t, 4);
    int bad = 0;
    for (int i = 0; i < 4; i++) {
        WaitForThreadpoolWorkCallbacks(w[i], FALSE);
        if (ran[i] != POSTS && !bad) {
            fail("objects: callbacks run for object", i);
            bad = 1;
        }
        CloseThreadpoolWork(w[i]);
    }
    if (!bad)
        ok("objects");
}

// ---- simple ----

static volatile LONG simple_ran;
static HANDLE simple_done;

static VOID CALLBACK simple_cb(PTP_CALLBACK_INSTANCE i, PVOID ctx) {
    (void)i;
    (void)ctx;
    if (InterlockedIncrement(&simple_ran) == 4 * POSTS / 4)
        SetEvent(simple_done);
}

static DWORD WINAPI simple_poster(LPVOID p) {
    (void)p;
    for (int i = 0; i < POSTS / 4; i++)
        if (!TrySubmitThreadpoolCallback(simple_cb, 0, 0))
            return 1;
    return 0;
}

static void simple(void) {
    simple_done = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE t[4];
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(0, 0, simple_poster, 0, 0, 0);
    join_all(t, 4);
    DWORD r = WaitForSingleObject(simple_done, LIMIT);
    Sleep(20);
    if (r != WAIT_OBJECT_0 || simple_ran != POSTS)
        fail("simple: callbacks run", simple_ran);
    else
        ok("simple");
    CloseHandle(simple_done);
}

// ---- wake ----

static void wake(void) {
    static volatile LONG ran;
    PTP_WORK w = CreateThreadpoolWork(count_cb, (PVOID)&ran, 0);
    int bad = 0;
    for (LONG i = 0; i < 2000 && !bad; i++) {
        SubmitThreadpoolWork(w);
        DWORD start = GetTickCount();
        while (ran == i) {
            if (GetTickCount() - start > LIMIT) {
                fail("wake: lost wake-up at post", i);
                bad = 1;
                break;
            }
            YieldProcessor();
        }
        // Long enough now and then for the workers to go to sleep.
        if (i % 50 == 0)
            Sleep(2);
    }
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    if (!bad && ran != 2000)
        fail("wake: callbacks run", ran);
    else if (!bad)
        ok("wake");
    CloseThreadpoolWork(w);
}

// ---- cancel ----

static volatile LONG cancel_ran, cancel_stop;
static PTP_WORK cancel_work;

static VOID CALLBACK slow_cb(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)i;
    (void)ctx;
    (void)w;
    for (volatile int k = 0; k < 200; k++)
        ;
    InterlockedIncrement(&cancel_ran);
}

static DWORD WINAPI cancel_poster(LPVOID p) {
    (void)p;
    while (!cancel_stop)
        SubmitThreadpoolWork(cancel_work);
    return 0;
}

static void cancel(void) {
    cancel_work = CreateThreadpoolWork(slow_cb, 0, 0);
    HANDLE t = CreateThread(0, 0, cancel_poster, 0, 0, 0);
    for (int i = 0; i < 200; i++) {
        Sleep(0);
        WaitForThreadpoolWorkCallbacks(cancel_work, TRUE);
    }
    cancel_stop = 1;
    join_all(&t, 1);
    WaitForThreadpoolWorkCallbacks(cancel_work, TRUE);
    LONG after = cancel_ran;
    Sleep(50);
    if (cancel_ran != after) {
        fail("cancel: callbacks ran after the wait, count", cancel_ran - after);
    } else {
        // The object still works: every new post runs.
        for (int i = 0; i < 100; i++)
            SubmitThreadpoolWork(cancel_work);
        WaitForThreadpoolWorkCallbacks(cancel_work, FALSE);
        if (cancel_ran != after + 100)
            fail("cancel: posts after the cancelling waits, run", cancel_ran - after);
        else
            ok("cancel");
    }
    CloseThreadpoolWork(cancel_work);
}

// ---- pools ----

static void pools(void) {
    int bad = 0;
    for (int round = 0; round < 200 && !bad; round++) {
        PTP_POOL pool = CreateThreadpool(0);
        if (!pool) {
            fail("pools: CreateThreadpool, round", round);
            return;
        }
        SetThreadpoolThreadMaximum(pool, 1);
        TP_CALLBACK_ENVIRON env;
        InitializeThreadpoolEnvironment(&env);
        SetThreadpoolCallbackPool(&env, pool);
        static volatile LONG ran;
        ran = 0;
        PTP_WORK w = CreateThreadpoolWork(count_cb, (PVOID)&ran, &env);
        int n = 1 + round % 50;
        for (int i = 0; i < n; i++)
            SubmitThreadpoolWork(w);
        // Every other round waits first; the others close the pool while
        // its worker may still run.
        if (round % 2 == 0) {
            WaitForThreadpoolWorkCallbacks(w, FALSE);
            if (ran != n) {
                fail("pools: callbacks run in round", round);
                bad = 1;
            }
            CloseThreadpoolWork(w);
            CloseThreadpool(pool);
        } else {
            CloseThreadpool(pool);
            WaitForThreadpoolWorkCallbacks(w, FALSE);
            LONG seen = ran;
            if (seen > n || (Sleep(1), ran != seen)) {
                fail("pools: callbacks run after the close in round", round);
                bad = 1;
            }
            CloseThreadpoolWork(w);
        }
        DestroyThreadpoolEnvironment(&env);
    }
    if (!bad)
        ok("pools");
}

// ---- chain ----

#define CHAIN 40

static volatile LONG chain_ran, churn_stop;
static HANDLE chain_done[CHAIN + 1];
static PTP_WORK chain_work[CHAIN + 1];

static VOID CALLBACK chain_cb(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)i;
    (void)w;
    LONG k = (LONG)(ULONG_PTR)ctx;
    InterlockedIncrement(&chain_ran);
    if (k < CHAIN) {
        SubmitThreadpoolWork(chain_work[k + 1]);
        // Blocks this worker until the next link has run.
        WaitForSingleObject(chain_done[k + 1], LIMIT);
    }
    SetEvent(chain_done[k]);
}

static VOID CALLBACK churn_cb(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)i;
    (void)ctx;
    if (!churn_stop)
        SubmitThreadpoolWork(w);
}

static void chain(void) {
    int bad = 0;
    for (int round = 0; round < 20 && !bad; round++) {
        chain_ran = 0;
        churn_stop = 0;
        PTP_WORK churn = CreateThreadpoolWork(churn_cb, 0, 0);
        SubmitThreadpoolWork(churn);
        for (int k = 0; k <= CHAIN; k++) {
            chain_done[k] = CreateEventA(0, TRUE, FALSE, 0);
            chain_work[k] = CreateThreadpoolWork(chain_cb, (PVOID)(ULONG_PTR)k, 0);
        }
        SubmitThreadpoolWork(chain_work[0]);
        if (WaitForSingleObject(chain_done[0], LIMIT) != WAIT_OBJECT_0 || chain_ran != CHAIN + 1) {
            fail("chain: links run before the timeout, round", round);
            bad = 1;
        }
        churn_stop = 1;
        WaitForThreadpoolWorkCallbacks(churn, FALSE);
        CloseThreadpoolWork(churn);
        for (int k = 0; k <= CHAIN; k++) {
            WaitForThreadpoolWorkCallbacks(chain_work[k], FALSE);
            CloseThreadpoolWork(chain_work[k]);
            CloseHandle(chain_done[k]);
        }
    }
    if (!bad)
        ok("chain");
}

// ---- idle ----

static ULONGLONG cpu_time(void) {
    FILETIME c, e, k, u;
    GetProcessTimes(GetCurrentProcess(), &c, &e, &k, &u);
    return ((ULONGLONG)k.dwHighDateTime << 32 | k.dwLowDateTime) + ((ULONGLONG)u.dwHighDateTime << 32 | u.dwLowDateTime);
}

static void idle(void) {
    static volatile LONG ran;
    PTP_WORK w = CreateThreadpoolWork(count_cb, (PVOID)&ran, 0);
    for (int i = 0; i < 1000; i++)
        SubmitThreadpoolWork(w);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    // Let any polling end, then measure an idle half second (100 ns units).
    Sleep(50);
    ULONGLONG before = cpu_time();
    Sleep(500);
    ULONGLONG used = cpu_time() - before;
    if (used > 2500000)
        fail("idle: CPU time while the pool was idle, ms", (long long)(used / 10000));
    else
        ok("idle");
    CloseThreadpoolWork(w);
}

void entry(void) {
    posters();
    objects();
    simple();
    wake();
    cancel();
    pools();
    chain();
    idle();
    ExitProcess(failures);
}
