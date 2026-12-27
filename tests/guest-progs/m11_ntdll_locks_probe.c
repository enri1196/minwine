// level: crt
//
// M11, D1425, observation only: what ntdll's fiber-local storage, critical
// sections, SRW locks, lists, barriers and run-once do where Microsoft's
// documentation does not say. It prints no address, no thread id and no path.
//
// "waits" says that a call did not come back while the callback it met was
// still running (it had 500 ms).
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static FARPROC nt(const char *name) { return GetProcAddress(GetModuleHandleA("ntdll.dll"), name); }

#define LINE(...) (printf(__VA_ARGS__), printf("\n"), fflush(stdout))

static HANDLE event(void) { return CreateEventA(NULL, TRUE, FALSE, NULL); }

// ------------------------------------------------------------- FLS

static DWORD slot, other_slot;
static HANDLE inside, leave;
static volatile LONG calls;
static volatile BOOL hold;

static void WINAPI held(void *v) {
    (void)v;
    InterlockedIncrement(&calls);
    if (hold) SetEvent(inside), WaitForSingleObject(leave, 10000);
}

static DWORD WINAPI set_and_exit(void *unused) {
    (void)unused;
    FlsSetValue(slot, (void *)1);
    return 0;
}

static DWORD WINAPI set_and_stay(void *stop) {
    FlsSetValue(slot, (void *)2);
    SetEvent(inside);
    WaitForSingleObject(stop, 10000);
    return 0;
}

static DWORD WINAPI free_slot(void *unused) {
    (void)unused;
    return FlsFree(slot);
}

static DWORD WINAPI alloc_other(void *unused) {
    (void)unused;
    other_slot = FlsAlloc(NULL);
    return other_slot;
}

static DWORD WINAPI first_value(void *unused) {
    (void)unused;
    return FlsSetValue(other_slot, (void *)3);
}

static DWORD WINAPI get_slot(void *unused) {
    (void)unused;
    SetLastError(0);
    void *v = FlsGetValue(slot);
    return v ? 1 : GetLastError() ? 2 : 0;
}

static DWORD WINAPI set_slot(void *unused) {
    (void)unused;
    return FlsSetValue(slot, (void *)4);
}

static DWORD WINAPI nothing(void *unused) {
    (void)unused;
    return 0;
}

/// Runs `f` on a thread while the callback is held: does it come back?
static HANDLE try_it(LPTHREAD_START_ROUTINE f, const char *what, BOOL result) {
    HANDLE t = CreateThread(NULL, 0, f, NULL, 0, NULL);
    DWORD code = 0;
    BOOL waits = WaitForSingleObject(t, 500) == WAIT_TIMEOUT;
    GetExitCodeThread(t, &code);
    if (waits || !result) LINE("%s waits=%s", what, waits ? "yes" : "no");
    else LINE("%s waits=no result=%lu", what, code);
    return t;
}

static void end(HANDLE t) { WaitForSingleObject(t, 10000), CloseHandle(t); }

static void fls_exit_against_free(void) {
    inside = event(), leave = event(), hold = TRUE, calls = 0;
    slot = FlsAlloc(held);
    HANDLE t = CreateThread(NULL, 0, set_and_exit, NULL, 0, NULL), u[5];
    WaitForSingleObject(inside, 10000);
    u[0] = try_it(alloc_other, "fls.exit-callback FlsAlloc", FALSE);
    u[1] = try_it(first_value, "fls.exit-callback FlsSetValue-first", TRUE);
    u[2] = try_it(get_slot, "fls.exit-callback FlsGetValue", TRUE);
    u[3] = try_it(nothing, "fls.exit-callback thread", FALSE);
    u[4] = try_it(free_slot, "fls.exit-callback FlsFree", TRUE);
    hold = FALSE;
    SetEvent(leave);
    end(t);
    for (int i = 0; i < 5; i++) end(u[i]);
    LINE("fls.exit-callback calls=%ld", calls);
}

static void fls_free_against(void) {
    HANDLE stop = event(), t, f, u[6];
    inside = event(), leave = event(), hold = FALSE, calls = 0;
    slot = FlsAlloc(held);
    t = CreateThread(NULL, 0, set_and_stay, stop, 0, NULL);
    WaitForSingleObject(inside, 10000), ResetEvent(inside);
    hold = TRUE;
    f = CreateThread(NULL, 0, free_slot, NULL, 0, NULL);
    WaitForSingleObject(inside, 10000);
    u[0] = try_it(alloc_other, "fls.free-callback FlsAlloc", FALSE);
    LINE("fls.free-callback FlsAlloc same-index=%s", other_slot == slot ? "yes" : "no");
    u[1] = try_it(first_value, "fls.free-callback FlsSetValue-first", TRUE);
    u[2] = try_it(get_slot, "fls.free-callback FlsGetValue", TRUE);
    u[3] = try_it(set_slot, "fls.free-callback FlsSetValue-freed", TRUE);
    u[4] = try_it(free_slot, "fls.free-callback FlsFree-again", TRUE);
    SetEvent(stop);
    LINE("fls.free-callback owner-exit waits=%s", WaitForSingleObject(t, 500) == WAIT_TIMEOUT ? "yes" : "no");
    hold = FALSE;
    SetEvent(leave);
    end(t), end(f);
    for (int i = 0; i < 5; i++) end(u[i]);
    LINE("fls.free-callback calls=%ld", calls);
}

static DWORD in_slot[3];
static char order[64];

static void WINAPI looks(void *v) {
    SetLastError(0);
    void *now = FlsGetValue(in_slot[1]);
    char line[40];
    sprintf(line, "%d:%s ", (int)(ULONG_PTR)v, now == v ? "there" : now ? "other" : "gone");
    strcat(order, line);
    if (v == (void *)20) {
        // Another value, for a lower and a higher index and for this one.
        FlsSetValue(in_slot[0], (void *)11);
        FlsSetValue(in_slot[1], (void *)21);
        FlsSetValue(in_slot[2], (void *)31);
    }
}

static DWORD WINAPI three(void *unused) {
    (void)unused;
    for (int i = 0; i < 3; i++) FlsSetValue(in_slot[i], (void *)(ULONG_PTR)(10 * (i + 1)));
    return 0;
}

static void fls_order(void) {
    for (int i = 0; i < 3; i++) in_slot[i] = FlsAlloc(looks);
    LINE("fls.order rising=%s", in_slot[0] < in_slot[1] && in_slot[1] < in_slot[2] ? "yes" : "no");
    end(CreateThread(NULL, 0, three, NULL, 0, NULL));
    LINE("fls.order exit %s", order);
    order[0] = 0;
    three(NULL);
    FlsFree(in_slot[1]);
    LINE("fls.order free %s", order);
}

static DWORD WINAPI set_value(void *unused) {
    (void)unused;
    return FlsSetValue(slot, (void *)5) ? 1 : 0;
}

static HANDLE all_go;

static DWORD WINAPI set_and_wait(void *unused) {
    DWORD ok = set_value(unused);
    WaitForSingleObject(all_go, 60000);
    return ok;
}

static void fls_many(void) {
    enum { N = 1100 };
    static HANDLE t[N];
    int made = 0, set = 0;
    all_go = event();
    slot = FlsAlloc(NULL);
    for (int i = 0; i < N; i++) {
        t[i] = CreateThread(NULL, 65536, set_and_wait, NULL, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
        made += t[i] != NULL;
    }
    SetEvent(all_go);
    for (int i = 0; i < N; i++) {
        DWORD code = 0;
        if (!t[i]) continue;
        WaitForSingleObject(t[i], 60000);
        GetExitCodeThread(t[i], &code);
        set += code == 1;
        CloseHandle(t[i]);
    }
    LINE("fls.many threads=%d set=%d", made, set);
}

// ------------------------------------------------------------- calls that raise

static BOOL expected;
static DWORD raised;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    if (!expected) return EXCEPTION_CONTINUE_SEARCH;
    raised = e->ExceptionRecord->ExceptionCode;
    // Ends the call: the test's process has nothing else to lose.
    ExitThread(0xE0000000 | (raised & 0x0FFFFFFF));
}

static void (*body)(void);

static DWORD WINAPI runs(void *unused) {
    (void)unused;
    body();
    return 0;
}

/// Runs `f` on a thread of its own, which an exception ends.
static void raises(void (*f)(void), const char *what) {
    body = f, expected = TRUE, raised = 0;
    HANDLE t = CreateThread(NULL, 0, runs, NULL, 0, NULL);
    DWORD w = WaitForSingleObject(t, 2000);
    expected = FALSE;
    LINE("%s raises=%#lx%s", what, raised, w == WAIT_TIMEOUT ? " hangs" : "");
}

static SRWLOCK lock;
static void srw_exclusive(void) { ReleaseSRWLockExclusive(&lock); }
static void srw_shared(void) { ReleaseSRWLockShared(&lock); }

static __attribute__((aligned(16))) struct { BYTE bytes[96]; } list;
static void list_head_init(void) { InitializeSListHead((SLIST_HEADER *)(list.bytes + 8)); }
static void list_push(void) {
    InitializeSListHead((SLIST_HEADER *)list.bytes);
    InterlockedPushEntrySList((SLIST_HEADER *)list.bytes, (SLIST_ENTRY *)(list.bytes + 40));
}

static CRITICAL_SECTION section;
static DWORD WINAPI enters(void *unused) {
    (void)unused;
    return TryEnterCriticalSection(&section);
}
static void section_leave_free(void) { LeaveCriticalSection(&section); }

static void sections(void) {
    typedef LONG(WINAPI * InitEx)(CRITICAL_SECTION *, ULONG, ULONG);
    typedef ULONG(WINAPI * SetSpin)(CRITICAL_SECTION *, ULONG);
    InitEx init_ex = (InitEx)nt("RtlInitializeCriticalSectionEx");
    SetSpin set_spin = (SetSpin)nt("RtlSetCriticalSectionSpinCount");
    static const DWORD flags[] = {0, 0x01000000, 0x02000000, 0x04000000, 0x08000000, 0x10000000, 0x20000000, 1, 0x80000000};
    static const DWORD spins[] = {0, 1, 4000, 0x00FFFFFF, 0x01000000, 0x02000FA0, 0x80000FA0};
    for (size_t i = 0; i < ARRAYSIZE(flags); i++) {
        memset(&section, 0xCC, sizeof section);
        LONG st = init_ex(&section, 0, flags[i]);
        LINE("section.flags %#lx status=%#lx count=%ld debug=%s spin=%#lx", flags[i], st, st ? 0 : section.LockCount,
             st ? "-" : section.DebugInfo == (void *)-1 ? "none" : section.DebugInfo ? "some" : "null", st ? 0 : (DWORD)section.SpinCount);
    }
    for (size_t i = 0; i < ARRAYSIZE(spins); i++) {
        memset(&section, 0xCC, sizeof section);
        LONG st = init_ex(&section, spins[i], 0);
        LINE("section.spins %#lx status=%#lx spin=%#lx", spins[i], st, st ? 0 : (DWORD)section.SpinCount);
        if (st) init_ex(&section, 0, 0);
        DWORD old = set_spin(&section, 0x02000010);
        LINE("section.set-spins old=%#lx now=%#lx", old, (DWORD)section.SpinCount);
    }
    InitializeCriticalSectionEx(&section, 0, 0);
    raises(section_leave_free, "section.leave-free");
    LINE("section.leave-free count=%ld recursion=%ld", section.LockCount, section.RecursionCount);
    InitializeCriticalSectionEx(&section, 0, 0);
    EnterCriticalSection(&section);
    HANDLE t = CreateThread(NULL, 0, runs, NULL, 0, NULL);
    end(t);
    LINE("section.leave-other count=%ld recursion=%ld", section.LockCount, section.RecursionCount);
    DWORD got = 9;
    t = CreateThread(NULL, 0, enters, NULL, 0, NULL);
    WaitForSingleObject(t, 5000), GetExitCodeThread(t, &got);
    LINE("section.leave-other then-try=%lu", got);
}

// ------------------------------------------------------------- run once

static void once(void) {
    typedef LONG(WINAPI * Begin)(void *, ULONG, void **);
    typedef LONG(WINAPI * Complete)(void *, ULONG, void *);
    Begin begin = (Begin)nt("RtlRunOnceBeginInitialize");
    Complete complete = (Complete)nt("RtlRunOnceComplete");
    INIT_ONCE o = INIT_ONCE_STATIC_INIT;
    void *context = (void *)1;
    LINE("once.complete-before %#lx %#lx", complete(&o, 0, NULL), complete(&o, 2, NULL));
    LINE("once.begin-async %#lx", begin(&o, 2, &context));
    LINE("once.begin-sync-after-async %#lx", begin(&o, 0, &context));
    LINE("once.fail-async %#lx %#lx", complete(&o, 6, NULL), complete(&o, 4, NULL));
    LINE("once.complete-async %#lx again %#lx", complete(&o, 2, (void *)8), complete(&o, 2, (void *)12));
    LINE("once.begin-done %#lx context=%d", begin(&o, 0, &context), (int)(ULONG_PTR)context);
    LINE("once.check-async-done %#lx", begin(&o, 3, &context));
}

int main(void) {
    AddVectoredExceptionHandler(1, handler);
    fls_exit_against_free();
    fls_free_against();
    fls_order();
    fls_many();
    raises(srw_exclusive, "srw.release-exclusive-free");
    lock = (SRWLOCK)SRWLOCK_INIT;
    raises(srw_shared, "srw.release-shared-free");
    raises(list_head_init, "slist.init-misaligned");
    raises(list_push, "slist.push-misaligned");
    sections();
    once();
    LINE("done");
    return 0;
}
