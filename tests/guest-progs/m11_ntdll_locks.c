// level: crt
// link: synchronization
//
// M11, D1425, self-checking (D49, oracle = no): ntdll's address waits, critical
// sections, barriers, lists and fiber-local storage when another thread frees,
// takes or changes what a call is working on.
//
// Each check runs in a process of its own (`part`), since some of them end it.
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

/// What a check that failed has found.
#define SAY(ok, ...) ((ok) ? (void)0 : (void)(printf("  "), printf(__VA_ARGS__), printf("\n")))

/// A page whose first forbidden access `act` answers, after which it is
/// writable.
static BYTE *page;
static void (*act)(void);
static int faults;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    BYTE *at = (BYTE *)(e->ExceptionRecord->ExceptionInformation[1] & ~(ULONG_PTR)4095);
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION || !act || at != page || faults) return EXCEPTION_CONTINUE_SEARCH;
    DWORD old;
    VirtualProtect(at, 4096, PAGE_READWRITE, &old);
    faults++;
    act();
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void arm(BYTE *at, DWORD protection, void (*what)(void)) {
    DWORD old;
    faults = 0, act = what, page = at;
    VirtualProtect(page, 4096, protection, &old);
}

/// A fault that ends the process, without an address of this run.
static LONG WINAPI last_words(EXCEPTION_POINTERS *e) {
    HMODULE m = NULL;
    char name[MAX_PATH] = "?";
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       e->ExceptionRecord->ExceptionAddress, &m);
    if (m) GetModuleFileNameA(m, name, sizeof name);
    printf("  exception %#lx in %s\n", e->ExceptionRecord->ExceptionCode, strrchr(name, '\\') ? strrchr(name, '\\') + 1 : name);
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 1);
    return EXCEPTION_EXECUTE_HANDLER;
}

static HANDLE start(LPTHREAD_START_ROUTINE f, void *arg) { return CreateThread(NULL, 0, f, arg, 0, NULL); }

/// Does thread `t` end within `ms`?
static BOOL ends(HANDLE t, DWORD ms) { return WaitForSingleObject(t, ms) == WAIT_OBJECT_0; }

static HANDLE event(BOOL manual) { return CreateEventA(NULL, manual, FALSE, NULL); }

// ------------------------------------------------------------- address waits

static DWORD WINAPI wake_page(void *unused) {
    (void)unused;
    WakeByAddressAll(page);
    return 0;
}

static BOOL woke;

static void wake_meanwhile(void) { woke = ends(start(wake_page, NULL), 3000); }

/// A wait faults on its address, or on the value it compares: other threads can
/// wait and wake there meanwhile.
static void wait_faults(void) {
    DWORD other = 1;
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    arm(p, PAGE_NOACCESS, wake_meanwhile);
    BOOL b = WaitOnAddress(p, &other, 4, 0);
    act = NULL;
    SAY(faults && woke, "faults %d a wake of another thread ends %d wait %d", faults, woke, b);
    check(faults && woke, "wait.address-faults");
}

static DWORD word;

static DWORD WINAPI wake_word(void *unused) {
    (void)unused;
    WakeByAddressAll(&word);
    return 0;
}

static void wake_word_meanwhile(void) { woke = ends(start(wake_word, NULL), 3000); }

static void compare_faults(void) {
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    word = 1;
    arm(p, PAGE_NOACCESS, wake_word_meanwhile);
    BOOL b = WaitOnAddress(&word, p, 4, 0);
    act = NULL;
    SAY(faults && woke, "faults %d a wake of another thread ends %d wait %d", faults, woke, b);
    check(faults && woke, "wait.compare-faults");
}

/// Many threads hand a token round with WaitOnAddress: no wake is lost.
enum { RING = 8, ROUNDS = 3000 };
static volatile LONG turn;

static DWORD WINAPI ring(void *me) {
    for (int i = 0; i < ROUNDS; i++) {
        LONG seen;
        while ((seen = turn) % RING != (LONG)(ULONG_PTR)me) WaitOnAddress(&turn, &seen, 4, INFINITE);
        InterlockedIncrement(&turn);
        WakeByAddressAll((void *)&turn);
    }
    return 0;
}

static void no_wake_lost(void) {
    HANDLE t[RING];
    for (int i = 0; i < RING; i++) t[i] = start(ring, (void *)(ULONG_PTR)i);
    BOOL ok = WaitForMultipleObjects(RING, t, TRUE, 60000) != WAIT_TIMEOUT;
    SAY(ok, "the token is still at %ld of %d", turn, RING * ROUNDS);
    check(ok && turn == RING * ROUNDS, "wait.no-wake-lost");
}

// ------------------------------------------------------------- critical sections

static CRITICAL_SECTION section;
static volatile LONG owners;

static DWORD WINAPI enters(void *unused) {
    (void)unused;
    EnterCriticalSection(&section);
    LONG n = InterlockedIncrement(&owners);
    InterlockedDecrement(&owners);
    LeaveCriticalSection(&section);
    return n;
}

static DWORD WINAPI tries(void *unused) {
    (void)unused;
    BOOL got = TryEnterCriticalSection(&section);
    if (got) LeaveCriticalSection(&section);
    return got;
}

/// A held section that another thread waits for: a third one does not get it.
static void try_of_held(void) {
    DWORD got = 9, n = 9;
    InitializeCriticalSectionAndSpinCount(&section, 1);
    EnterCriticalSection(&section);
    InterlockedIncrement(&owners);
    HANDLE w = start(enters, NULL);
    Sleep(200);
    HANDLE t = start(tries, NULL);
    ends(t, 5000), GetExitCodeThread(t, &got);
    InterlockedDecrement(&owners);
    LeaveCriticalSection(&section);
    BOOL done = ends(w, 5000);
    GetExitCodeThread(w, &n);
    SAY(!got && done && n == 1, "TryEnterCriticalSection %lu, then the waiter ends %d with %lu owners", got, done, n);
    check(!got && done && n == 1, "section.try-of-held");
}

// ------------------------------------------------------------- barriers

enum { CROWD = 6, BARRIERS = 400 };
static SYNCHRONIZATION_BARRIER *barrier;
static HANDLE next_round[2], round_done;
static volatile LONG left, lasts;
static BOOL last_deletes;

static DWORD WINAPI crowd(void *me) {
    for (int i = 0; i < BARRIERS; i++) {
        WaitForSingleObject(next_round[i & 1], INFINITE);
        BOOL last = EnterSynchronizationBarrier(barrier, 0);
        if (last) InterlockedIncrement(&lasts);
        if (last_deletes ? last : !me) {
            DeleteSynchronizationBarrier(barrier);
            VirtualFree(barrier, 0, MEM_RELEASE);
        }
        if (!InterlockedDecrement(&left)) SetEvent(round_done);
    }
    return 0;
}

/// A barrier that one of its threads deletes, and whose memory it frees, once
/// EnterSynchronizationBarrier has returned to it.
static void barrier_ends(BOOL by_last, const char *what) {
    last_deletes = by_last;
    next_round[0] = event(TRUE), next_round[1] = event(TRUE), round_done = event(FALSE);
    for (int i = 0; i < CROWD; i++) start(crowd, (void *)(ULONG_PTR)i);
    for (int i = 0; i < BARRIERS; i++) {
        barrier = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        InitializeSynchronizationBarrier(barrier, CROWD, -1);
        left = CROWD;
        ResetEvent(next_round[!(i & 1)]);
        SetEvent(next_round[i & 1]);
        if (WaitForSingleObject(round_done, 10000)) {
            printf("  round %d does not end\n", i);
            check(FALSE, what);
            return;
        }
    }
    SAY(lasts == BARRIERS, "%ld of %d rounds had a last thread", lasts, BARRIERS);
    check(lasts == BARRIERS, what);
}

static void barrier_last(void) { barrier_ends(TRUE, "barrier.deleted-by-last"); }
static void barrier_other(void) { barrier_ends(FALSE, "barrier.deleted-by-another"); }

/// One barrier many times over: every round has one last thread, and none
/// starts before all have come.
static volatile LONG arrived, early;
static SYNCHRONIZATION_BARRIER again;

static DWORD WINAPI laps(void *unused) {
    (void)unused;
    for (int i = 0; i < 5000; i++) {
        InterlockedIncrement(&arrived);
        if (EnterSynchronizationBarrier(&again, 0)) InterlockedIncrement(&lasts);
        if (arrived < (i + 1) * CROWD) InterlockedIncrement(&early);
    }
    return 0;
}

static void barrier_laps(void) {
    HANDLE t[CROWD];
    InitializeSynchronizationBarrier(&again, CROWD, 0);
    for (int i = 0; i < CROWD; i++) t[i] = start(laps, NULL);
    BOOL ok = WaitForMultipleObjects(CROWD, t, TRUE, 60000) != WAIT_TIMEOUT;
    SAY(ok && !early && lasts == 5000, "ends %d early %ld last threads %ld", ok, early, lasts);
    check(ok && !early && lasts == 5000, "barrier.laps");
}

// ------------------------------------------------------------- lists

static __attribute__((aligned(16))) SLIST_HEADER head;
static BYTE *entries;
static volatile LONG passes;
static volatile BOOL list_ends;

static DWORD WINAPI pops_and_pushes(void *unused) {
    (void)unused;
    while (!list_ends) {
        SLIST_ENTRY *e = InterlockedPopEntrySList(&head);
        if (e) InterlockedPushEntrySList(&head, e);
        passes++;
    }
    return 0;
}

/// A thread is stopped while it pops, and another one pops the entry and gives
/// its memory back: the stopped thread finds the list empty.
static void list_freed(void) {
    int taken = 0;
    entries = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    InitializeSListHead(&head);
    InterlockedPushEntrySList(&head, (SLIST_ENTRY *)entries);
    HANDLE t = start(pops_and_pushes, NULL);
    for (int i = 0; i < 5000; i++) {
        SuspendThread(t);
        // Stopped for sure once its context can be read.
        CONTEXT c = {.ContextFlags = CONTEXT_CONTROL};
        GetThreadContext(t, &c);
        SLIST_ENTRY *e = InterlockedPopEntrySList(&head);
        if (e) VirtualFree(e, 4096, MEM_DECOMMIT);
        LONG seen = passes;
        ResumeThread(t);
        ULONGLONG since = GetTickCount64();
        while (passes - seen < 2) {
            YieldProcessor();
            if (GetTickCount64() - since < 20000) continue;
            printf("  round %d, the entry %s taken: the other thread stands\n", i, e ? "was" : "was not");
            check(FALSE, "slist.freed-entry");
            return;
        }
        if (!e) continue;
        taken++;
        VirtualAlloc(entries, 4096, MEM_COMMIT, PAGE_READWRITE);
        InterlockedPushEntrySList(&head, (SLIST_ENTRY *)entries);
    }
    list_ends = TRUE;
    BOOL done = ends(t, 10000);
    SAY(done && taken, "ends %d entries taken %d", done, taken);
    check(done && taken, "slist.freed-entry");
}

/// An entry whose memory is really gone while it is in the list still faults.
static BOOL list_bad;

static LONG CALLBACK list_fault(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION) return EXCEPTION_CONTINUE_SEARCH;
    list_bad = TRUE;
    VirtualAlloc(entries, 4096, MEM_COMMIT, PAGE_READWRITE);
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void list_gone(void) {
    entries = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    InitializeSListHead(&head);
    InterlockedPushEntrySList(&head, (SLIST_ENTRY *)entries);
    VirtualFree(entries, 4096, MEM_DECOMMIT);
    void *h = AddVectoredExceptionHandler(1, list_fault);
    SLIST_ENTRY *e = InterlockedPopEntrySList(&head);
    RemoveVectoredExceptionHandler(h);
    SAY(list_bad && e == (SLIST_ENTRY *)entries, "exception %d entry %d", list_bad, e == (SLIST_ENTRY *)entries);
    check(list_bad && e == (SLIST_ENTRY *)entries, "slist.entry-gone");
}

// ------------------------------------------------------------- fiber-local storage

static DWORD slot;
static volatile LONG calls;
static HANDLE all_go;

static DWORD WINAPI sets_and_waits(void *unused) {
    (void)unused;
    BOOL ok = FlsSetValue(slot, (void *)5) && FlsGetValue(slot) == (void *)5;
    WaitForSingleObject(all_go, 60000);
    return ok;
}

/// More than a thousand threads, each with a value.
static void fls_many(void) {
    enum { N = 1100 };
    static HANDLE t[N];
    int made = 0, set = 0;
    all_go = event(TRUE);
    slot = FlsAlloc(NULL);
    for (int i = 0; i < N; i++) {
        t[i] = CreateThread(NULL, 65536, sets_and_waits, NULL, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
        made += t[i] != NULL;
    }
    SetEvent(all_go);
    for (int i = 0; i < N; i++) {
        DWORD code = 0;
        if (t[i]) ends(t[i], 60000), GetExitCodeThread(t[i], &code);
        set += code == 1;
    }
    SAY(made == N && set == N, "%d threads, %d with a value", made, set);
    check(made == N && set == N, "fls.many-threads");
}

static void WINAPI counts(void *v) { calls += v == (void *)7; }

static void free_it(void) { FlsFree(slot); }

static DWORD WINAPI exits_with_value(void *unused) {
    (void)unused;
    FlsSetValue(slot, (void *)7);
    // The thread's values, which its end reads and then clears.
    ULONG_PTR *teb = (ULONG_PTR *)NtCurrentTeb();
    BYTE *data = (BYTE *)teb[sizeof(void *) == 8 ? 0x17C8 / 8 : 0xFB4 / 4];
    arm((BYTE *)((ULONG_PTR)(data + slot * 8) & ~(ULONG_PTR)4095), PAGE_READONLY, free_it);
    return 0;
}

/// A slot is freed while a thread that has a value there ends: the callback runs
/// once for the value.
static void fls_once(void) {
    slot = FlsAlloc(counts);
    ends(start(exits_with_value, NULL), 10000);
    act = NULL;
    FlsFree(slot);
    SAY(calls == 1, "%ld calls for one value", calls);
    check(calls == 1, "fls.callback-once");
}

/// The same with threads alone: many of them end while the slot is freed.
static HANDLE values_set;
static volatile LONG to_set;

static DWORD WINAPI ends_at_once(void *unused) {
    (void)unused;
    FlsSetValue(slot, (void *)7);
    if (!InterlockedDecrement(&to_set)) SetEvent(values_set);
    WaitForSingleObject(all_go, 60000);
    return 0;
}

static void WINAPI counts_all(void *v) { if (v == (void *)7) InterlockedIncrement(&calls); }

static void fls_race(void) {
    int bad = 0;
    values_set = event(FALSE);
    for (int r = 0; r < 200; r++) {
        HANDLE t[8];
        all_go = event(TRUE);
        calls = 0, to_set = 8;
        slot = FlsAlloc(counts_all);
        for (int i = 0; i < 8; i++) t[i] = start(ends_at_once, NULL);
        WaitForSingleObject(values_set, 10000);
        SetEvent(all_go);
        FlsFree(slot);
        WaitForMultipleObjects(8, t, TRUE, 10000);
        for (int i = 0; i < 8; i++) CloseHandle(t[i]);
        CloseHandle(all_go);
        bad += calls != 8;
    }
    SAY(!bad, "%d of 200 rounds without one call for each value", bad);
    check(!bad, "fls.free-while-threads-end");
}

static void run_part(const char *name) {
    char path[MAX_PATH], line[MAX_PATH + 60];
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 1;
    GetModuleFileNameA(NULL, path, sizeof path);
    sprintf(line, "\"%s\" part %s", path, name);
    if (!CreateProcessA(path, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return check(FALSE, name);
    if (!ends(pi.hProcess, 60000)) {
        printf("  part %s does not end\n", name);
        TerminateProcess(pi.hProcess, 1);
        ends(pi.hProcess, 10000);
    }
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
    if (code) printf("part %s: exit code %#lx\n", name, code), failures++;
    fflush(stdout);
}

int main(int argc, char **argv) {
    static const struct { const char *name; void (*f)(void); BOOL own; } parts[] = {
        {"wait-address", wait_faults, FALSE},
        {"wait-compare", compare_faults, FALSE},
        {"wait-ring", no_wake_lost, FALSE},
        {"section-try", try_of_held, FALSE},
        {"barrier-last", barrier_last, FALSE},
        {"barrier-other", barrier_other, FALSE},
        {"barrier-laps", barrier_laps, FALSE},
        {"slist-freed", list_freed, FALSE},
        {"slist-gone", list_gone, FALSE},
        {"fls-many", fls_many, FALSE},
        {"fls-once", fls_once, FALSE},
        {"fls-race", fls_race, FALSE},
    };
    BOOL own = argc == 2 && !strcmp(argv[1], "own");
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    SetUnhandledExceptionFilter(last_words);
    for (size_t i = 0; i < ARRAYSIZE(parts); i++) {
        if (argc == 3 && !strcmp(argv[2], parts[i].name)) {
            AddVectoredExceptionHandler(1, handler);
            parts[i].f();
            fflush(stdout);
            TerminateProcess(GetCurrentProcess(), failures != 0);
        }
        if (argc != 3 && own == parts[i].own) run_part(parts[i].name);
    }
    printf("done failures=%d\n", failures);
    return failures != 0;
}
