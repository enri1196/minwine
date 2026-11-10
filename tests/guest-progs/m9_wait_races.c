// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 06 (D243): 1,000-repeat races of the documented wait contract,
// checked by the program itself. Each family prints "<name>: ok" or
// "FAIL <name> ..." and the program exits with the number of failures.
//
// - event: a SetEvent racing with a waiter that is still queueing.
// - mutex: four threads hand a mutex around, with recursion, and never
//   hold it together.
// - wait-all: two wait-alls over the same two mutexes in opposite order
//   and a wait-any over one of them and a semaphore; nothing deadlocks and
//   nothing is left half-taken.
// - abandonment: a thread exits holding a mutex while the main thread
//   starts waiting for it; the wait reports WAIT_ABANDONED once.
// - signal-and-wait: SignalObjectAndWait wakes a partner that pulses the
//   event the caller waits for at once; the pulse is never lost.
// - shutdown: the process exits while threads wait on an event and on a
//   mutex the main thread holds (the harness checks nothing outlives it).
//
// Fairness beyond the documented guarantees is not asserted.

#include "k32.h"

#define REPEATS 1000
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

static HANDLE join(HANDLE t) {
    WaitForSingleObject(t, INFINITE);
    return t;
}

static DWORD code_of(HANDLE t) {
    DWORD code = 0xFFFFFFFF;
    GetExitCodeThread(join(t), &code);
    CloseHandle(t);
    return code;
}

// ---- event ----

static DWORD WINAPI wait_one(LPVOID p) {
    return WaitForSingleObject((HANDLE)p, LIMIT);
}

static void event_race(void) {
    int bad = 0;
    for (int i = 0; i < REPEATS && !bad; i++) {
        HANDLE auto_ev = CreateEventA(0, FALSE, FALSE, 0);
        HANDLE manual = CreateEventA(0, TRUE, FALSE, 0);
        HANDLE a = CreateThread(0, 0, wait_one, auto_ev, 0, 0);
        HANDLE m1 = CreateThread(0, 0, wait_one, manual, 0, 0);
        HANDLE m2 = CreateThread(0, 0, wait_one, manual, 0, 0);
        SetEvent(auto_ev);
        SetEvent(manual);
        if (code_of(a) != WAIT_OBJECT_0 || code_of(m1) != WAIT_OBJECT_0 || code_of(m2) != WAIT_OBJECT_0) {
            fail("event: a waiter was not woken, repeat", i);
            bad = 1;
        } else if (WaitForSingleObject(auto_ev, 0) != WAIT_TIMEOUT) {
            fail("event: the auto-reset event was not taken once, repeat", i);
            bad = 1;
        }
        CloseHandle(auto_ev);
        CloseHandle(manual);
    }
    if (!bad)
        ok("event");
}

// ---- mutex ----

static HANDLE shared_mutex;
static volatile LONG inside;
static volatile LONG mutex_errors;

static DWORD WINAPI mutex_worker(LPVOID p) {
    (void)p;
    for (int i = 0; i < REPEATS / 4; i++) {
        if (WaitForSingleObject(shared_mutex, LIMIT) != WAIT_OBJECT_0)
            InterlockedIncrement(&mutex_errors);
        if (InterlockedExchange(&inside, 1) != 0)
            InterlockedIncrement(&mutex_errors);
        if (WaitForSingleObject(shared_mutex, 0) != WAIT_OBJECT_0)
            InterlockedIncrement(&mutex_errors);
        ReleaseMutex(shared_mutex);
        InterlockedExchange(&inside, 0);
        if (!ReleaseMutex(shared_mutex))
            InterlockedIncrement(&mutex_errors);
    }
    return 0;
}

static void mutex_race(void) {
    shared_mutex = CreateMutexA(0, FALSE, 0);
    HANDLE t[4];
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(0, 0, mutex_worker, 0, 0, 0);
    for (int i = 0; i < 4; i++)
        CloseHandle(join(t[i]));
    if (mutex_errors)
        fail("mutex: exclusion or recursion broke, errors", mutex_errors);
    else if (WaitForSingleObject(shared_mutex, 0) != WAIT_OBJECT_0 || !ReleaseMutex(shared_mutex))
        fail("mutex: not free at the end", 0);
    else
        ok("mutex");
    CloseHandle(shared_mutex);
}

// ---- wait-all ----

static HANDLE wa_m1, wa_m2, wa_sem;

static DWORD WINAPI all_forward(LPVOID p) {
    (void)p;
    HANDLE h[3] = {wa_m1, wa_m2, wa_sem};
    if (WaitForMultipleObjects(3, h, TRUE, LIMIT) != WAIT_OBJECT_0)
        return 1;
    ReleaseMutex(wa_m1);
    ReleaseMutex(wa_m2);
    ReleaseSemaphore(wa_sem, 1, 0);
    return 0;
}

static DWORD WINAPI all_backward(LPVOID p) {
    (void)p;
    HANDLE h[2] = {wa_m2, wa_m1};
    if (WaitForMultipleObjects(2, h, TRUE, LIMIT) != WAIT_OBJECT_0)
        return 1;
    ReleaseMutex(wa_m2);
    ReleaseMutex(wa_m1);
    return 0;
}

static DWORD WINAPI any_of(LPVOID p) {
    (void)p;
    HANDLE h[2] = {wa_m2, wa_sem};
    DWORD r = WaitForMultipleObjects(2, h, FALSE, LIMIT);
    if (r == WAIT_OBJECT_0)
        ReleaseMutex(wa_m2);
    else if (r == WAIT_OBJECT_0 + 1)
        ReleaseSemaphore(wa_sem, 1, 0);
    else
        return 1;
    return 0;
}

static void wait_all_race(void) {
    int bad = 0;
    for (int i = 0; i < REPEATS && !bad; i++) {
        wa_m1 = CreateMutexA(0, FALSE, 0);
        wa_m2 = CreateMutexA(0, FALSE, 0);
        wa_sem = CreateSemaphoreA(0, 1, 1, 0);
        HANDLE t1 = CreateThread(0, 0, all_forward, 0, 0, 0);
        HANDLE t2 = CreateThread(0, 0, all_backward, 0, 0, 0);
        HANDLE t3 = CreateThread(0, 0, any_of, 0, 0, 0);
        DWORD c = code_of(t1) | code_of(t2) | code_of(t3);
        HANDLE h[3] = {wa_m1, wa_m2, wa_sem};
        if (c) {
            fail("wait-all: a wait failed, repeat", i);
            bad = 1;
        } else if (WaitForMultipleObjects(3, h, TRUE, 0) != WAIT_OBJECT_0) {
            fail("wait-all: something was left taken, repeat", i);
            bad = 1;
        }
        CloseHandle(wa_m1);
        CloseHandle(wa_m2);
        CloseHandle(wa_sem);
    }
    if (!bad)
        ok("wait-all");
}

// ---- abandonment ----

static HANDLE ab_mutex, ab_have;

static DWORD WINAPI take_and_exit(LPVOID p) {
    (void)p;
    WaitForSingleObject(ab_mutex, INFINITE);
    SetEvent(ab_have);
    return 0;
}

static void abandonment_race(void) {
    int bad = 0;
    HANDLE set = CreateEventA(0, TRUE, TRUE, 0);
    for (int i = 0; i < REPEATS && !bad; i++) {
        ab_mutex = CreateMutexA(0, FALSE, 0);
        ab_have = CreateEventA(0, FALSE, FALSE, 0);
        HANDLE t = CreateThread(0, 0, take_and_exit, 0, 0, 0);
        WaitForSingleObject(ab_have, INFINITE);
        // Races with the thread's exit.
        DWORD r;
        if (i % 2) {
            HANDLE h[2] = {set, ab_mutex};
            r = WaitForMultipleObjects(2, h, TRUE, LIMIT);
            // Wait-all: the documented range is WAIT_ABANDONED_0 + 0..n-1.
            if (r == WAIT_ABANDONED_0 + 1)
                r = WAIT_ABANDONED_0;
        } else {
            r = WaitForSingleObject(ab_mutex, LIMIT);
        }
        if (r != WAIT_ABANDONED_0) {
            fail("abandonment: not reported, repeat", i);
            bad = 1;
        } else if (!ReleaseMutex(ab_mutex) || WaitForSingleObject(ab_mutex, 0) != WAIT_OBJECT_0) {
            fail("abandonment: reported twice or not owned, repeat", i);
            bad = 1;
        }
        ReleaseMutex(ab_mutex);
        CloseHandle(join(t));
        CloseHandle(ab_have);
        CloseHandle(ab_mutex);
    }
    CloseHandle(set);
    if (!bad)
        ok("abandonment");
}

// ---- signal-and-wait ----

static HANDLE ping, pong;

static DWORD WINAPI pulser(LPVOID p) {
    (void)p;
    for (int i = 0; i < REPEATS; i++) {
        if (WaitForSingleObject(ping, LIMIT) != WAIT_OBJECT_0)
            return 1;
        PulseEvent(pong);
    }
    return 0;
}

static void signal_and_wait_race(void) {
    ping = CreateEventA(0, FALSE, FALSE, 0);
    pong = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, pulser, 0, 0, 0);
    int lost = -1;
    for (int i = 0; i < REPEATS && lost < 0; i++) {
        if (SignalObjectAndWait(ping, pong, LIMIT, FALSE) != WAIT_OBJECT_0)
            lost = i;
    }
    if (lost >= 0) {
        // Let the partner finish without the remaining rounds.
        TerminateThread(t, 2);
        fail("signal-and-wait: a pulse was lost, round", lost);
        CloseHandle(join(t));
    } else if (code_of(t) != 0) {
        fail("signal-and-wait: the partner failed", 0);
    } else {
        ok("signal-and-wait");
    }
    CloseHandle(ping);
    CloseHandle(pong);
}

// ---- shutdown ----

static HANDLE never, held;

static DWORD WINAPI wait_never(LPVOID p) {
    (void)p;
    HANDLE h[2] = {never, held};
    return WaitForMultipleObjects(2, h, (BOOL)(ULONG_PTR)p, INFINITE);
}

void entry(void) {
    event_race();
    mutex_race();
    wait_all_race();
    abandonment_race();
    signal_and_wait_race();
    never = CreateEventA(0, TRUE, FALSE, 0);
    held = CreateMutexA(0, TRUE, 0);
    for (int i = 0; i < 4; i++)
        CloseHandle(CreateThread(0, 0, wait_never, (LPVOID)(ULONG_PTR)(i % 2), 0, 0));
    Sleep(20);
    out(failures ? "m9 wait races: fail\n" : "m9 wait races: pass\n");
    ExitProcess(failures);
}
