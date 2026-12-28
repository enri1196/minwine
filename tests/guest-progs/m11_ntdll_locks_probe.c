// level: crt
// link: synchronization ntdll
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

// A callback that sets a value again, each time it is called (50 times at most).
static void WINAPI sets_again(void *v) {
    (void)v;
    if (++calls < 50) FlsSetValue(slot, (void *)6);
}

static BOOL freed_inside;
static DWORD free_error;

static void WINAPI frees_itself(void *v) {
    (void)v;
    calls++;
    if (calls > 1) return;
    SetLastError(0);
    freed_inside = FlsFree(slot);
    free_error = GetLastError();
}

static DWORD WINAPI set_6_and_exit(void *unused) {
    (void)unused;
    FlsSetValue(slot, (void *)6);
    return 0;
}

static DWORD WINAPI set_6_and_free(void *unused) {
    (void)unused;
    FlsSetValue(slot, (void *)6);
    return FlsFree(slot);
}

static void fls_from_callbacks(void) {
    BOOL any = FALSE;
    calls = 0;
    slot = FlsAlloc(sets_again);
    end(CreateThread(NULL, 0, set_6_and_exit, NULL, 0, NULL));
    LINE("fls.again exit calls=%ld", calls);
    calls = 0;
    end(CreateThread(NULL, 0, set_6_and_free, NULL, 0, NULL));
    LINE("fls.again free calls=%ld", calls);
    for (int i = 0; i < 2; i++) {
        calls = 0, freed_inside = 9, free_error = 0;
        slot = FlsAlloc(frees_itself);
        HANDLE t = CreateThread(NULL, 0, i ? set_6_and_free : set_6_and_exit, NULL, 0, NULL);
        BOOL waits = WaitForSingleObject(t, 3000) == WAIT_TIMEOUT;
        LINE("fls.free-inside-%s hangs=%s calls=%ld result=%d error=%lu", i ? "free" : "exit", waits ? "yes" : "no", calls,
             freed_inside, free_error);
        any |= waits;
    }
    // Such a thread may hold a lock that the next calls need.
    if (any) return;
    slot = FlsAlloc(NULL);
    BOOL a = FlsFree(slot);
    SetLastError(0);
    BOOL b = FlsFree(slot);
    LINE("fls.free-twice %d %d error=%lu", a, b, GetLastError());
    SetLastError(0);
    b = FlsSetValue(slot, (void *)1);
    LINE("fls.set-freed %d error=%lu", b, GetLastError());
}

/// FlsFree of an index whose callback a thread ran when another one ended it.
static void fls_of_terminated(void) {
    inside = event(), leave = event(), hold = TRUE, calls = 0;
    slot = FlsAlloc(held);
    HANDLE t = CreateThread(NULL, 0, set_and_exit, NULL, 0, NULL);
    WaitForSingleObject(inside, 10000);
    TerminateThread(t, 7);
    WaitForSingleObject(t, 10000);
    hold = FALSE;
    HANDLE f = CreateThread(NULL, 0, free_slot, NULL, 0, NULL);
    DWORD code = 9;
    BOOL waits = WaitForSingleObject(f, 5000) == WAIT_TIMEOUT;
    GetExitCodeThread(f, &code);
    LINE("fls.free-of-terminated waits=%s result=%lu calls=%ld", waits ? "yes" : "no", waits ? 0 : code, calls);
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

/// What a wrong release leaves: can the lock still be taken?
static DWORD WINAPI takes(void *shared) {
    BOOL got = shared ? TryAcquireSRWLockShared(&lock) : TryAcquireSRWLockExclusive(&lock);
    if (got) shared ? ReleaseSRWLockShared(&lock) : ReleaseSRWLockExclusive(&lock);
    return got;
}

static DWORD on_thread(LPTHREAD_START_ROUTINE f, void *arg) {
    DWORD code = 9;
    HANDLE t = CreateThread(NULL, 0, f, arg, 0, NULL);
    if (WaitForSingleObject(t, 2000) == WAIT_TIMEOUT) return 99;
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    return code;
}

static void srw_state(const char *what) {
    LINE("%s word=%#lx exclusive=%lu shared=%lu", what, (DWORD)(ULONG_PTR)lock.Ptr, on_thread(takes, NULL), on_thread(takes, (void *)1));
    lock = (SRWLOCK)SRWLOCK_INIT;
}

static void srw_ex_as_shared(void) { AcquireSRWLockExclusive(&lock), ReleaseSRWLockShared(&lock); }
static void srw_shared_as_ex(void) { AcquireSRWLockShared(&lock), ReleaseSRWLockExclusive(&lock); }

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

/// The older ways to make a section, with spin counts that hold more than a
/// number.
static void sections_plain(void) {
    typedef LONG(WINAPI * InitSpin)(CRITICAL_SECTION *, ULONG);
    InitSpin init_spin = (InitSpin)nt("RtlInitializeCriticalSectionAndSpinCount");
    static const DWORD spins[] = {0, 4000, 0x01000FA0, 0x02000FA0, 0x04000FA0, 0x10000FA0, 0x20000FA0, 0x80000FA0};
    for (size_t i = 0; i < ARRAYSIZE(spins); i++) {
        memset(&section, 0xCC, sizeof section);
        LONG st = init_spin(&section, spins[i]);
        LINE("section.rtl-spin %#lx status=%#lx count=%ld spin=%#llx", spins[i], st, section.LockCount, (ULONGLONG)section.SpinCount);
        SetLastError(0);
        BOOL b = InitializeCriticalSectionAndSpinCount(&section, spins[i]);
        LINE("section.k32-spin %#lx %d error=%lu", spins[i], b, GetLastError());
        SetLastError(0);
        b = InitializeCriticalSectionEx(&section, spins[i], 0);
        LINE("section.k32-ex-spin %#lx %d error=%lu", spins[i], b, GetLastError());
    }
    memset(&section, 0xCC, sizeof section);
    InitializeCriticalSection(&section);
    LINE("section.plain spin=%#llx", (ULONGLONG)section.SpinCount);
    LINE("section.k32-set-spin old=%#lx now=%#llx", SetCriticalSectionSpinCount(&section, 0xFF000020), (ULONGLONG)section.SpinCount);
    EnterCriticalSection(&section);
    LINE("section.held count=%ld recursion=%ld", section.LockCount, section.RecursionCount);
    DeleteCriticalSection(&section);
    LINE("section.deleted count=%ld recursion=%ld owner=%d debug=%s spin=%#llx", section.LockCount, section.RecursionCount,
         section.OwningThread != NULL, section.DebugInfo ? "some" : "null", (ULONGLONG)section.SpinCount);
}

// ------------------------------------------------------------- address waits

static void address_waits(void) {
    typedef LONG(WINAPI * Wait)(volatile void *, void *, SIZE_T, LARGE_INTEGER *);
    Wait wait = (Wait)nt("RtlWaitOnAddress");
    static __attribute__((aligned(16))) BYTE at[32], same[32], other[32];
    static const SIZE_T sizes[] = {0, 1, 2, 3, 4, 5, 8, 16};
    LARGE_INTEGER ms20 = {.QuadPart = -200000};
    memset(other, 1, sizeof other);
    for (size_t i = 0; i < ARRAYSIZE(sizes); i++) {
        SetLastError(0);
        BOOL b = WaitOnAddress(at, other, sizes[i], 20);
        DWORD e = GetLastError();
        LINE("wait.size %d different %#lx same %#lx; WaitOnAddress %d error=%lu", (int)sizes[i], wait(at, other, sizes[i], &ms20),
             wait(at, same, sizes[i], &ms20), b, e);
    }
    for (int off = 1; off < 5; off += 3) {
        LINE("wait.misaligned %d of 8 different %#lx same %#lx", off, wait(at + off, other, 8, &ms20), wait(at + off, same, 8, &ms20));
        LINE("wait.misaligned %d of 4 different %#lx same %#lx", off, wait(at + off, other, 4, &ms20), wait(at + off, same, 4, &ms20));
    }
    WakeByAddressAll(NULL), WakeByAddressSingle(NULL);
    LINE("wait.wake-null returns");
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
    for (ULONG f = 0; f < 10; f++) {
        INIT_ONCE fresh = INIT_ONCE_STATIC_INIT;
        context = (void *)16;
        LONG st = begin(&fresh, f, &context);
        LINE("once.begin-fresh flags=%lu %#lx context=%d", f, st, (int)(ULONG_PTR)context);
    }
    for (ULONG f = 0; f < 10; f++) {
        INIT_ONCE s = INIT_ONCE_STATIC_INIT, a = INIT_ONCE_STATIC_INIT;
        begin(&s, 0, &context), begin(&a, 2, &context);
        LONG x = complete(&s, f, NULL), y = complete(&a, f, NULL);
        LINE("once.complete flags=%lu sync %#lx async %#lx now sync %d async %d", f, x, y, (int)(ULONG_PTR)s.Ptr & 3, (int)(ULONG_PTR)a.Ptr & 3);
    }
    for (ULONG_PTR c = 0; c < 9; c++) {
        INIT_ONCE s = INIT_ONCE_STATIC_INIT;
        begin(&s, 0, &context);
        LONG x = complete(&s, 0, (void *)c);
        LINE("once.complete-context %d %#lx word=%d", (int)c, x, (int)(ULONG_PTR)s.Ptr & 15);
    }
    // While it runs on another begin: check only.
    INIT_ONCE p = INIT_ONCE_STATIC_INIT;
    begin(&p, 0, &context);
    LINE("once.check-pending %#lx", begin(&p, 1, &context));
    LINE("once.async-while-sync %#lx", begin(&p, 2, &context));
    INIT_ONCE q = INIT_ONCE_STATIC_INIT;
    begin(&q, 2, &context);
    LINE("once.check-async-pending %#lx async-again %#lx", begin(&q, 1, &context), begin(&q, 2, &context));
}

// ------------------------------------------------------------- a pop beside a thread that is stopped

static __attribute__((aligned(16))) SLIST_HEADER head;
static BYTE *entry;
static volatile LONG passes;
static volatile int pop_round;
static const char *volatile pop_at = "the start";
static HANDLE popper, pops_main;

static DWORD WINAPI pops_and_pushes(void *unused) {
    (void)unused;
    for (;;) {
        SLIST_ENTRY *e = InterlockedPopEntrySList(&head);
        if (e) InterlockedPushEntrySList(&head, e);
        passes++;
    }
}

/// Where in which function of ntdll, by its exports, or in which module.
static void place(ULONG_PTR at, char *out) {
    BYTE *base = (BYTE *)GetModuleHandleA("ntdll.dll");
    IMAGE_NT_HEADERS *h = (IMAGE_NT_HEADERS *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    if (at - (ULONG_PTR)base >= h->OptionalHeader.SizeOfImage) {
        HMODULE m = NULL;
        char name[MAX_PATH] = "?";
        GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, (void *)at, &m);
        if (m) GetModuleFileNameA(m, name, sizeof name);
        strcpy(out, strrchr(name, '\\') ? strrchr(name, '\\') + 1 : name);
        return;
    }
    IMAGE_EXPORT_DIRECTORY *x = (IMAGE_EXPORT_DIRECTORY *)(base + h->OptionalHeader.DataDirectory[0].VirtualAddress);
    DWORD *f = (DWORD *)(base + x->AddressOfFunctions), *n = (DWORD *)(base + x->AddressOfNames), rva = (DWORD)(at - (ULONG_PTR)base);
    WORD *o = (WORD *)(base + x->AddressOfNameOrdinals);
    DWORD best = 0;
    const char *name = "?";
    for (DWORD i = 0; i < x->NumberOfNames; i++) {
        if (f[o[i]] <= rva && f[o[i]] >= best) best = f[o[i]], name = (char *)(base + n[i]);
    }
    sprintf(out, "%s+%#lx", name, rva - best);
}

static void stands(const char *who, HANDLE t) {
    CONTEXT c = {.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER};
    char where[400];
    SuspendThread(t);
    BOOL b = GetThreadContext(t, &c);
#ifdef _WIN64
    ULONG_PTR ip = c.Rip, a = c.Rax, d = c.Rdx, b1 = c.Rcx;
#else
    ULONG_PTR ip = c.Eip, a = c.Eax, d = c.Edx, b1 = c.Ebx;
#endif
    ResumeThread(t);
    place(ip, where);
    LINE("slist.stands %s context=%d in %s first-is-entry=%d,%d,%d", who, b, where, a == (ULONG_PTR)entry, d == (ULONG_PTR)entry,
         b1 == (ULONG_PTR)entry);
}

static DWORD WINAPI watches(void *unused) {
    MEMORY_BASIC_INFORMATION m;
    (void)unused;
    Sleep(20000);
    LONG before = passes;
    LINE("slist.stands round %d in %s", pop_round, pop_at);
    for (int i = 0; i < 4; i++) stands("the caller", pops_main);
    stands("the other thread", popper);
    VirtualQuery(entry, &m, sizeof m);
    LINE("slist.stands entry %s depth=%d first-is-entry=%d passes-move=%d", m.State == MEM_COMMIT ? "committed" : "reserved",
         QueryDepthSList(&head), RtlFirstEntrySList(&head) == (SLIST_ENTRY *)entry, passes != before);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}

/// A thread is stopped again and again while it pops and pushes, and another one
/// pops the entry, gives its memory back and takes it again.
static void slist_stopped(void) {
    int taken = 0;
    entry = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    InitializeSListHead(&head);
    InterlockedPushEntrySList(&head, (SLIST_ENTRY *)entry);
    DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &pops_main, 0, FALSE, DUPLICATE_SAME_ACCESS);
    popper = CreateThread(NULL, 0, pops_and_pushes, NULL, 0, NULL);
    CreateThread(NULL, 0, watches, NULL, 0, NULL);
    for (int i = 0; i < 2000; i++) {
        CONTEXT c = {.ContextFlags = CONTEXT_CONTROL};
        pop_round = i, pop_at = "SuspendThread";
        SuspendThread(popper);
        pop_at = "GetThreadContext";
        GetThreadContext(popper, &c);
        pop_at = "InterlockedPopEntrySList";
        SLIST_ENTRY *e = InterlockedPopEntrySList(&head);
        pop_at = "VirtualFree";
        if (e) VirtualFree(e, 4096, MEM_DECOMMIT);
        LONG seen = passes;
        pop_at = "ResumeThread";
        ResumeThread(popper);
        pop_at = "the wait for the other thread";
        while (passes - seen < 2) YieldProcessor();
        if (!e) continue;
        taken++;
        pop_at = "VirtualAlloc";
        VirtualAlloc(entry, 4096, MEM_COMMIT, PAGE_READWRITE);
        pop_at = "InterlockedPushEntrySList";
        InterlockedPushEntrySList(&head, (SLIST_ENTRY *)entry);
    }
    LINE("slist.stopped ends, taken=%d", taken != 0);
}

int main(void) {
    AddVectoredExceptionHandler(1, handler);
    fls_exit_against_free();
    fls_free_against();
    fls_order();
    fls_many();
    raises(srw_exclusive, "srw.release-exclusive-free");
    srw_state("srw.release-exclusive-free then");
    raises(srw_shared, "srw.release-shared-free");
    srw_state("srw.release-shared-free then");
    raises(srw_ex_as_shared, "srw.exclusive-as-shared");
    srw_state("srw.exclusive-as-shared then");
    raises(srw_shared_as_ex, "srw.shared-as-exclusive");
    srw_state("srw.shared-as-exclusive then");
    raises(list_head_init, "slist.init-misaligned");
    raises(list_push, "slist.push-misaligned");
    sections();
    sections_plain();
    address_waits();
    once();
    fls_of_terminated();
    fls_from_callbacks();
    slist_stopped();
    LINE("done");
    return 0;
}
