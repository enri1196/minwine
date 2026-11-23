// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// D421: the guest-side fast path for events and semaphores, raced against
// itself and against the gateway, checked by the program itself. Each
// family prints "<name>: ok" or "FAIL <name> ..." and the program exits
// with the number of failures. Only documented contracts are checked, so
// the program passes on Windows as well; fairness is not asserted.
//
// - ping-pong: two threads bounce a token through two auto-reset events
//   with SetEvent and WaitForSingleObject; a lost wake-up is a timeout.
// - semaphore: producers release a semaphore one unit at a time while
//   consumers poll it and wait for it; every unit is taken exactly once.
// - tokens: one producer passes tokens through an auto-reset event to
//   three consumers, one at a time; each set wakes exactly one.
// - wait-any: pollers WaitForMultipleObjects over four events while two
//   setters signal them; every index returned is an event that was set.
// - wait-all: a wait-all over an auto-reset event and a semaphore (the
//   gateway) against pollers of each (the fast path); no token is taken
//   twice or lost, so the wait-all took both objects or neither.
// - rights: duplicated handles with narrower access, a closed handle, the
//   wrong object type, the semaphore limit and a previous-count pointer
//   give Windows' results, the same object through every handle; a bad
//   handle after a signalled one fails a WaitForMultipleObjects that takes
//   nothing.
// - query: NtQueryEvent and NtQuerySemaphore see the fast path's changes,
//   and PulseEvent resets an event the fast path set.

#include "k32.h"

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

// ---- ping-pong ----

#define ROUNDS 20000

static HANDLE ping, pong;
static volatile LONG pp_errors;

static DWORD WINAPI ponger(LPVOID p) {
    (void)p;
    for (int i = 0; i < ROUNDS; i++) {
        if (WaitForSingleObject(ping, LIMIT) != WAIT_OBJECT_0) {
            InterlockedIncrement(&pp_errors);
            return 1;
        }
        SetEvent(pong);
    }
    return 0;
}

static void ping_pong(void) {
    ping = CreateEventA(0, FALSE, FALSE, 0);
    pong = CreateEventA(0, FALSE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, ponger, 0, 0, 0);
    int i = 0;
    for (; i < ROUNDS && !pp_errors; i++) {
        SetEvent(ping);
        if (WaitForSingleObject(pong, LIMIT) != WAIT_OBJECT_0)
            break;
    }
    join_all(&t, 1);
    if (i != ROUNDS || pp_errors)
        fail("ping-pong: lost wake-up at round", i);
    else if (WaitForSingleObject(ping, 0) != WAIT_TIMEOUT || WaitForSingleObject(pong, 0) != WAIT_TIMEOUT)
        fail("ping-pong: a token left over", 0);
    else
        ok("ping-pong");
    CloseHandle(ping);
    CloseHandle(pong);
}

// ---- semaphore ----

#define UNITS 20000
#define PRODUCERS 3
#define CONSUMERS 3

static HANDLE sem;
static volatile LONG units_taken, sem_errors;

static DWORD WINAPI sem_producer(LPVOID p) {
    (void)p;
    for (int i = 0; i < UNITS; i++) {
        LONG prev;
        // Now and then with a previous-count pointer: the gateway's path.
        BOOL r = (i % 5 == 0) ? ReleaseSemaphore(sem, 1, &prev) : ReleaseSemaphore(sem, 1, 0);
        if (!r)
            InterlockedIncrement(&sem_errors);
    }
    return 0;
}

static DWORD WINAPI sem_consumer(LPVOID p) {
    LONG id = (LONG)(ULONG_PTR)p;
    unsigned polls = 0;
    while (units_taken < UNITS * PRODUCERS) {
        DWORD r = WaitForSingleObject(sem, (polls++ + id) % 4 == 0 ? 20 : 0);
        if (r == WAIT_OBJECT_0)
            InterlockedIncrement(&units_taken);
        else if (r != WAIT_TIMEOUT)
            InterlockedIncrement(&sem_errors);
    }
    return 0;
}

static void semaphore(void) {
    sem = CreateSemaphoreA(0, 0, 0x7FFFFFFF, 0);
    HANDLE t[PRODUCERS + CONSUMERS];
    for (int i = 0; i < CONSUMERS; i++)
        t[i] = CreateThread(0, 0, sem_consumer, (LPVOID)(ULONG_PTR)i, 0, 0);
    for (int i = 0; i < PRODUCERS; i++)
        t[CONSUMERS + i] = CreateThread(0, 0, sem_producer, 0, 0, 0);
    DWORD start = GetTickCount();
    while (units_taken < UNITS * PRODUCERS && GetTickCount() - start < 30000)
        Sleep(1);
    LONG taken = units_taken;
    if (taken < UNITS * PRODUCERS) {
        // Unblock the consumers so the program can end.
        ReleaseSemaphore(sem, UNITS * PRODUCERS, 0);
        units_taken = UNITS * PRODUCERS;
    }
    join_all(t, PRODUCERS + CONSUMERS);
    if (sem_errors)
        fail("semaphore: errors", sem_errors);
    else if (taken != UNITS * PRODUCERS)
        fail("semaphore: units never taken (a lost wake-up), taken", taken);
    else if (WaitForSingleObject(sem, 0) != WAIT_TIMEOUT)
        fail("semaphore: a unit taken twice left one over", 0);
    else
        ok("semaphore");
    CloseHandle(sem);
}

// ---- tokens ----

#define TOKENS 20000

static HANDLE token;
static volatile LONG consumed, token_stop;

static DWORD WINAPI token_consumer(LPVOID p) {
    LONG id = (LONG)(ULONG_PTR)p;
    while (!token_stop) {
        if (WaitForSingleObject(token, id == 0 ? 0 : 20) == WAIT_OBJECT_0)
            InterlockedIncrement(&consumed);
    }
    return 0;
}

static void tokens(void) {
    token = CreateEventA(0, FALSE, FALSE, 0);
    HANDLE t[3];
    for (int i = 0; i < 3; i++)
        t[i] = CreateThread(0, 0, token_consumer, (LPVOID)(ULONG_PTR)i, 0, 0);
    int bad = 0;
    for (LONG i = 0; i < TOKENS && !bad; i++) {
        SetEvent(token);
        DWORD start = GetTickCount();
        while (consumed == i) {
            if (GetTickCount() - start > LIMIT) {
                fail("tokens: lost wake-up at token", i);
                bad = 1;
                break;
            }
            YieldProcessor();
        }
        if (!bad && consumed != i + 1) {
            fail("tokens: a token taken twice at", i);
            bad = 1;
        }
    }
    token_stop = 1;
    join_all(t, 3);
    if (!bad && WaitForSingleObject(token, 0) != WAIT_TIMEOUT)
        fail("tokens: the event is still set", 0);
    else if (!bad)
        ok("tokens");
    CloseHandle(token);
}

// ---- wait-any ----

#define SETS 20000

static HANDLE any_ev[4];
static volatile LONG any_flag[4], any_made[4], any_took[4], any_stop, any_errors;

static DWORD WINAPI any_setter(LPVOID p) {
    unsigned x = (unsigned)(ULONG_PTR)p * 2654435761u + 1;
    for (int i = 0; i < SETS; i++) {
        x = x * 1103515245u + 12345u;
        int j = (x >> 16) & 3;
        // A token is made only when its flag was clear, before the set.
        if (InterlockedCompareExchange(&any_flag[j], 1, 0) == 0) {
            InterlockedIncrement(&any_made[j]);
            SetEvent(any_ev[j]);
        }
    }
    return 0;
}

static DWORD WINAPI any_poller(LPVOID p) {
    LONG id = (LONG)(ULONG_PTR)p;
    while (!any_stop) {
        DWORD r = WaitForMultipleObjects(4, any_ev, FALSE, id == 0 ? 0 : 1);
        if (r <= WAIT_OBJECT_0 + 3) {
            int j = (int)(r - WAIT_OBJECT_0);
            if (InterlockedExchange(&any_flag[j], 0) != 1)
                InterlockedIncrement(&any_errors);
            InterlockedIncrement(&any_took[j]);
        } else if (r != WAIT_TIMEOUT) {
            InterlockedIncrement(&any_errors);
        }
    }
    return 0;
}

static void wait_any(void) {
    for (int j = 0; j < 4; j++)
        any_ev[j] = CreateEventA(0, FALSE, FALSE, 0);
    HANDLE t[4];
    t[0] = CreateThread(0, 0, any_poller, (LPVOID)0, 0, 0);
    t[1] = CreateThread(0, 0, any_poller, (LPVOID)1, 0, 0);
    t[2] = CreateThread(0, 0, any_setter, (LPVOID)1, 0, 0);
    t[3] = CreateThread(0, 0, any_setter, (LPVOID)2, 0, 0);
    join_all(t + 2, 2);
    DWORD start = GetTickCount();
    for (;;) {
        int left = 0;
        for (int j = 0; j < 4; j++)
            left += any_flag[j];
        if (!left || GetTickCount() - start > LIMIT)
            break;
        Sleep(1);
    }
    any_stop = 1;
    join_all(t, 2);
    int bad = any_errors != 0;
    for (int j = 0; j < 4 && !bad; j++) {
        if (any_made[j] != any_took[j] || any_flag[j] != 0) {
            fail("wait-any: tokens of event", j);
            bad = 1;
        }
    }
    if (any_errors)
        fail("wait-any: an index whose event was not set, count", any_errors);
    else if (!bad)
        ok("wait-any");
    for (int j = 0; j < 4; j++)
        CloseHandle(any_ev[j]);
}

// ---- wait-all ----

#define ALL_TOKENS 5000

static HANDLE all_ev, all_sem;
static volatile LONG all_flag, all_wins, all_polled_ev, all_polled_sem, all_stop, all_errors;

static DWORD WINAPI all_waiter(LPVOID p) {
    (void)p;
    HANDLE h[2] = {all_ev, all_sem};
    while (!all_stop) {
        DWORD r = WaitForMultipleObjects(2, h, TRUE, 5);
        if (r == WAIT_OBJECT_0) {
            if (InterlockedExchange(&all_flag, 0) != 1)
                InterlockedIncrement(&all_errors);
            InterlockedIncrement(&all_wins);
        } else if (r != WAIT_TIMEOUT) {
            InterlockedIncrement(&all_errors);
        }
    }
    return 0;
}

static DWORD WINAPI all_poller(LPVOID p) {
    (void)p;
    unsigned i = 0;
    while (!all_stop) {
        i++;
        if (i % 64 == 0 && WaitForSingleObject(all_ev, 0) == WAIT_OBJECT_0) {
            if (InterlockedExchange(&all_flag, 0) != 1)
                InterlockedIncrement(&all_errors);
            InterlockedIncrement(&all_polled_ev);
        }
        if (i % 16 == 0 && WaitForSingleObject(all_sem, 0) == WAIT_OBJECT_0)
            InterlockedIncrement(&all_polled_sem);
        YieldProcessor();
    }
    return 0;
}

static void wait_all(void) {
    all_ev = CreateEventA(0, FALSE, FALSE, 0);
    all_sem = CreateSemaphoreA(0, 0, 0x7FFFFFFF, 0);
    HANDLE t[2];
    t[0] = CreateThread(0, 0, all_waiter, 0, 0, 0);
    t[1] = CreateThread(0, 0, all_poller, 0, 0, 0);
    LONG made = 0;
    for (int i = 0; i < ALL_TOKENS; i++) {
        ReleaseSemaphore(all_sem, 2, 0);
        if (InterlockedCompareExchange(&all_flag, 1, 0) == 0) {
            made++;
            SetEvent(all_ev);
        }
        DWORD start = GetTickCount();
        while (all_flag && GetTickCount() - start < 20)
            YieldProcessor();
    }
    DWORD start = GetTickCount();
    while (all_flag && GetTickCount() - start < LIMIT)
        Sleep(1);
    all_stop = 1;
    join_all(t, 2);
    LONG left_sem = 0;
    while (WaitForSingleObject(all_sem, 0) == WAIT_OBJECT_0)
        left_sem++;
    LONG left_ev = WaitForSingleObject(all_ev, 0) == WAIT_OBJECT_0;
    if (all_errors)
        fail("wait-all: a token taken twice, count", all_errors);
    else if (made != all_wins + all_polled_ev + left_ev)
        fail("wait-all: event tokens off by", made - all_wins - all_polled_ev - left_ev);
    else if (2 * ALL_TOKENS != all_wins + all_polled_sem + left_sem)
        fail("wait-all: semaphore units off by", 2 * ALL_TOKENS - all_wins - all_polled_sem - left_sem);
    else if (all_wins == 0)
        fail("wait-all: never satisfied", 0);
    else
        ok("wait-all");
    CloseHandle(all_ev);
    CloseHandle(all_sem);
}

// ---- rights ----

static void rights(void) {
    HANDLE self = GetCurrentProcess();
    HANDLE e = CreateEventA(0, FALSE, FALSE, 0);
    HANDLE s = CreateSemaphoreA(0, 1, 3, 0);
    HANDLE sync_only = 0, modify_only = 0, full = 0;
    int good = DuplicateHandle(self, e, self, &sync_only, SYNCHRONIZE, FALSE, 0)
               && DuplicateHandle(self, e, self, &modify_only, EVENT_MODIFY_STATE, FALSE, 0)
               && DuplicateHandle(self, e, self, &full, 0, FALSE, DUPLICATE_SAME_ACCESS);
    if (!good) {
        fail("rights: DuplicateHandle, error", GetLastError());
        return;
    }
    SetLastError(0);
    if (SetEvent(sync_only) || GetLastError() != ERROR_ACCESS_DENIED)
        fail("rights: SetEvent without EVENT_MODIFY_STATE, error", GetLastError());
    else if (WaitForSingleObject(modify_only, 0) != WAIT_FAILED || GetLastError() != ERROR_ACCESS_DENIED)
        fail("rights: a wait without SYNCHRONIZE, error", GetLastError());
    else if (!SetEvent(modify_only) || WaitForSingleObject(sync_only, 0) != WAIT_OBJECT_0)
        fail("rights: one object through two handles", 0);
    else if (WaitForSingleObject(e, 0) != WAIT_TIMEOUT)
        fail("rights: the auto-reset event was taken twice", 0);
    else {
        SetEvent(e);
        CloseHandle(e);
        if (WaitForSingleObject(full, 0) != WAIT_OBJECT_0 || WaitForSingleObject(full, 0) != WAIT_TIMEOUT)
            fail("rights: a duplicate outlives the original", 0);
        else if (WaitForSingleObject(e, 0) != WAIT_FAILED || GetLastError() != ERROR_INVALID_HANDLE)
            fail("rights: a closed handle, error", GetLastError());
        else if (SetEvent(s) || GetLastError() != ERROR_INVALID_HANDLE)
            fail("rights: SetEvent on a semaphore, error", GetLastError());
        else if (ReleaseSemaphore(s, 3, 0) || GetLastError() != ERROR_TOO_MANY_POSTS)
            fail("rights: past the maximum, error", GetLastError());
        else if (ReleaseSemaphore(s, 0, 0) || GetLastError() != ERROR_INVALID_PARAMETER)
            fail("rights: a zero release, error", GetLastError());
        else {
            LONG prev = -1;
            if (!ReleaseSemaphore(s, 1, 0) || !ReleaseSemaphore(s, 1, &prev) || prev != 2)
                fail("rights: the previous count after a fast release", prev);
            else if (WaitForSingleObject(s, 0) != WAIT_OBJECT_0 || !ReleaseSemaphore(s, 1, &prev) || prev != 2)
                fail("rights: the count after a fast wait", prev);
            else {
                // Every handle is checked before any object is taken: a bad
                // one after a signalled one fails the wait and takes nothing.
                HANDLE closed_after[2] = {full, e};
                HANDLE denied_after[2] = {s, modify_only};
                SetEvent(full);
                DWORD r1 = WaitForMultipleObjects(2, closed_after, FALSE, 0);
                DWORD err1 = GetLastError();
                DWORD r2 = WaitForMultipleObjects(2, denied_after, FALSE, INFINITE);
                DWORD err2 = GetLastError();
                if (r1 != WAIT_FAILED || err1 != ERROR_INVALID_HANDLE)
                    fail("rights: a closed handle after a signalled one, result", r1);
                else if (r2 != WAIT_FAILED || err2 != ERROR_ACCESS_DENIED)
                    fail("rights: a handle without SYNCHRONIZE after a signalled one, result", r2);
                else if (WaitForSingleObject(full, 0) != WAIT_OBJECT_0)
                    fail("rights: a failed wait took the event", 0);
                else if (ReleaseSemaphore(s, 1, 0) || GetLastError() != ERROR_TOO_MANY_POSTS)
                    fail("rights: a failed wait took a semaphore unit, error", GetLastError());
                else
                    ok("rights");
            }
        }
    }
    CloseHandle(sync_only);
    CloseHandle(modify_only);
    CloseHandle(full);
    CloseHandle(s);
}

// ---- query ----

typedef LONG(NTAPI *query_fn)(HANDLE, ULONG, PVOID, ULONG, PULONG);

static void query(void) {
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    query_fn qe = (query_fn)(void *)GetProcAddress(nt, "NtQueryEvent");
    query_fn qs = (query_fn)(void *)GetProcAddress(nt, "NtQuerySemaphore");
    if (!qe || !qs) {
        fail("query: NtQueryEvent or NtQuerySemaphore missing", 0);
        return;
    }
    HANDLE e = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE s = CreateSemaphoreA(0, 0, 10, 0);
    LONG ev[2] = {-1, -1}, sm[2] = {-1, -1};
    SetEvent(e);
    ReleaseSemaphore(s, 4, 0);
    WaitForSingleObject(s, 0);
    LONG r1 = qe(e, 0, ev, sizeof ev, 0);
    LONG r2 = qs(s, 0, sm, sizeof sm, 0);
    if (r1 || r2)
        fail("query: status", r1 ? r1 : r2);
    else if (ev[0] != 0 || ev[1] != 1)
        fail("query: a manual event set by SetEvent, state", ev[1]);
    else if (sm[0] != 3 || sm[1] != 10)
        fail("query: the semaphore's count", sm[0]);
    else {
        PulseEvent(e);
        if (WaitForSingleObject(e, 0) != WAIT_TIMEOUT)
            fail("query: PulseEvent left the event set", 0);
        else if (ResetEvent(e), SetEvent(e), qe(e, 0, ev, sizeof ev, 0) || ev[1] != 1)
            fail("query: set after a pulse", ev[1]);
        else
            ok("query");
    }
    CloseHandle(e);
    CloseHandle(s);
}

void entry(void) {
    ping_pong();
    semaphore();
    tokens();
    wait_any();
    wait_all();
    rights();
    query();
    ExitProcess(failures);
}
