// level: kernel32-only
// link: synchronization
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M6: the locks that never reach the broker (D73). Critical sections
// under contention, SRW locks (exclusive and shared), condition variables
// over both (a bounded queue), one-time initialization, WaitOnAddress,
// synchronization barriers and interlocked SLists, each driven by several
// threads. Only what is deterministic is printed.

#include "k32.h"

#define THREADS 8
#define ROUNDS 5000

static HANDLE threads[THREADS];

static void start(LPTHREAD_START_ROUTINE f, int n) {
    for (int i = 0; i < n; i++)
        threads[i] = CreateThread(0, 0, f, (LPVOID)(ULONG_PTR)i, 0, 0);
}

static void join(int n) {
    WaitForMultipleObjects(n, threads, TRUE, INFINITE);
    for (int i = 0; i < n; i++)
        CloseHandle(threads[i]);
}

// ------------------------------------------------------------ critical sections

static CRITICAL_SECTION cs;
static volatile long plain;

static DWORD WINAPI cs_add(LPVOID p) {
    (void)p;
    for (int i = 0; i < ROUNDS; i++) {
        EnterCriticalSection(&cs);
        plain = plain + 1;
        LeaveCriticalSection(&cs);
    }
    return 0;
}

static DWORD WINAPI cs_try(LPVOID p) {
    (void)p;
    return TryEnterCriticalSection(&cs);
}

static void critical_sections(void) {
    InitializeCriticalSectionAndSpinCount(&cs, 100);
    plain = 0;
    start(cs_add, THREADS);
    join(THREADS);
    show("cs total", plain);
    EnterCriticalSection(&cs);
    HANDLE t = CreateThread(0, 0, cs_try, 0, 0, 0);
    WaitForSingleObject(t, INFINITE);
    DWORD got;
    GetExitCodeThread(t, &got);
    show("try while held elsewhere", got);
    CloseHandle(t);
    LeaveCriticalSection(&cs);
    t = CreateThread(0, 0, cs_try, 0, 0, 0);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &got);
    show("try when free", got);
    CloseHandle(t);
    // The thread ended holding it; take it back the hard way.
    cs.OwningThread = 0;
    cs.RecursionCount = 0;
    cs.LockCount = -1;
    DeleteCriticalSection(&cs);
}

// ------------------------------------------------------------ SRW locks

static SRWLOCK srw = SRWLOCK_INIT;

static DWORD WINAPI srw_add(LPVOID p) {
    (void)p;
    for (int i = 0; i < ROUNDS; i++) {
        AcquireSRWLockExclusive(&srw);
        plain = plain + 1;
        ReleaseSRWLockExclusive(&srw);
        AcquireSRWLockShared(&srw);
        (void)plain;
        ReleaseSRWLockShared(&srw);
    }
    return 0;
}

static DWORD WINAPI srw_try(LPVOID p) {
    return p ? TryAcquireSRWLockExclusive(&srw) : TryAcquireSRWLockShared(&srw);
}

static DWORD run_try(int exclusive) {
    HANDLE t = CreateThread(0, 0, srw_try, (LPVOID)(ULONG_PTR)exclusive, 0, 0);
    WaitForSingleObject(t, INFINITE);
    DWORD got;
    GetExitCodeThread(t, &got);
    CloseHandle(t);
    return got & 0xFF;
}

static void srw_locks(void) {
    InitializeSRWLock(&srw);
    plain = 0;
    start(srw_add, THREADS);
    join(THREADS);
    show("srw total", plain);
    AcquireSRWLockShared(&srw);
    show("shared beside shared", run_try(0));
    ReleaseSRWLockShared(&srw);
    show("exclusive beside shared", run_try(1));
    ReleaseSRWLockShared(&srw);
    AcquireSRWLockExclusive(&srw);
    show("shared beside exclusive", run_try(0));
    show("exclusive beside exclusive", run_try(1));
    ReleaseSRWLockExclusive(&srw);
    show("exclusive when free", run_try(1));
    ReleaseSRWLockExclusive(&srw);
    show("try own exclusive", TryAcquireSRWLockExclusive(&srw));
    ReleaseSRWLockExclusive(&srw);
}

// ------------------------------------------------------------ condition variables

#define SLOTS 4
#define ITEMS 4000

static CONDITION_VARIABLE not_full = CONDITION_VARIABLE_INIT, not_empty = CONDITION_VARIABLE_INIT;
static int queue[SLOTS], head, count;
static long long consumed_sum;
static int consumed;

/// Producers (even indexes) put ITEMS/2 values each; consumers take until
/// ITEMS are taken. With `use_srw` the queue is guarded by the SRW lock.
static int use_srw;

static void lock_q(void) {
    if (use_srw)
        AcquireSRWLockExclusive(&srw);
    else
        EnterCriticalSection(&cs);
}

static void unlock_q(void) {
    if (use_srw)
        ReleaseSRWLockExclusive(&srw);
    else
        LeaveCriticalSection(&cs);
}

static void sleep_q(CONDITION_VARIABLE *cv) {
    if (use_srw)
        SleepConditionVariableSRW(cv, &srw, INFINITE, 0);
    else
        SleepConditionVariableCS(cv, &cs, INFINITE);
}

static DWORD WINAPI producer(LPVOID p) {
    int base = (int)(ULONG_PTR)p * ITEMS;
    for (int i = 1; i <= ITEMS / 2; i++) {
        lock_q();
        while (count == SLOTS)
            sleep_q(&not_full);
        queue[(head + count) % SLOTS] = base + i;
        count++;
        WakeConditionVariable(&not_empty);
        unlock_q();
    }
    return 0;
}

static DWORD WINAPI consumer(LPVOID p) {
    (void)p;
    for (;;) {
        lock_q();
        while (count == 0 && consumed < ITEMS)
            sleep_q(&not_empty);
        if (consumed == ITEMS) {
            WakeAllConditionVariable(&not_empty);
            unlock_q();
            return 0;
        }
        consumed_sum += queue[head];
        head = (head + 1) % SLOTS;
        count--;
        consumed++;
        WakeConditionVariable(&not_full);
        if (consumed == ITEMS)
            WakeAllConditionVariable(&not_empty);
        unlock_q();
    }
}

static void bounded_queue(int srw_mode) {
    use_srw = srw_mode;
    head = count = consumed = 0;
    consumed_sum = 0;
    threads[0] = CreateThread(0, 0, producer, (LPVOID)0, 0, 0);
    threads[1] = CreateThread(0, 0, producer, (LPVOID)1, 0, 0);
    threads[2] = CreateThread(0, 0, consumer, 0, 0, 0);
    threads[3] = CreateThread(0, 0, consumer, 0, 0, 0);
    threads[4] = CreateThread(0, 0, consumer, 0, 0, 0);
    join(5);
    show("consumed", consumed);
    show("sum", consumed_sum);
}

static void condition_variables(void) {
    InitializeConditionVariable(&not_full);
    InitializeConditionVariable(&not_empty);
    InitializeCriticalSection(&cs);
    bounded_queue(0);
    bounded_queue(1);
    EnterCriticalSection(&cs);
    result("cs sleep timeout", SleepConditionVariableCS(&not_full, &cs, 10));
    check("cs still held", TryEnterCriticalSection(&cs));
    LeaveCriticalSection(&cs);
    LeaveCriticalSection(&cs);
    AcquireSRWLockShared(&srw);
    result("srw shared sleep timeout", SleepConditionVariableSRW(&not_full, &srw, 10, CONDITION_VARIABLE_LOCKMODE_SHARED));
    ReleaseSRWLockShared(&srw);
    DeleteCriticalSection(&cs);
}

// ------------------------------------------------------------ one-time initialization

static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
static volatile LONG init_calls;

static BOOL CALLBACK init_fn(PINIT_ONCE o, PVOID param, PVOID *ctx) {
    (void)o;
    InterlockedIncrement(&init_calls);
    Sleep(5);
    *ctx = (PVOID)((ULONG_PTR)param << 2);
    return TRUE;
}

static DWORD WINAPI once_user(LPVOID p) {
    (void)p;
    PVOID ctx = 0;
    InitOnceExecuteOnce(&once, init_fn, (PVOID)0x10, &ctx);
    return (DWORD)(ULONG_PTR)ctx;
}

static BOOL CALLBACK init_fail(PINIT_ONCE o, PVOID param, PVOID *ctx) {
    (void)o, (void)param, (void)ctx;
    return FALSE;
}

static void init_once(void) {
    start(once_user, THREADS);
    DWORD all = 0;
    WaitForMultipleObjects(THREADS, threads, TRUE, INFINITE);
    for (int i = 0; i < THREADS; i++) {
        DWORD c;
        GetExitCodeThread(threads[i], &c);
        all |= c;
        CloseHandle(threads[i]);
    }
    show("init calls", init_calls);
    show("contexts", all);
    INIT_ONCE o2;
    InitOnceInitialize(&o2);
    BOOL pending = 7;
    PVOID ctx = 0;
    result("check only, not done", InitOnceBeginInitialize(&o2, INIT_ONCE_CHECK_ONLY, &pending, &ctx));
    result("begin", InitOnceBeginInitialize(&o2, 0, &pending, &ctx));
    show("pending", pending);
    result("complete", InitOnceComplete(&o2, 0, (PVOID)0x40));
    result("begin done", InitOnceBeginInitialize(&o2, 0, &pending, &ctx));
    show("pending after", pending);
    show("context after", (ULONG_PTR)ctx);
    result("complete bad context", InitOnceComplete(&o2, 0, (PVOID)0x41));
    INIT_ONCE o3 = INIT_ONCE_STATIC_INIT;
    result("execute failing", InitOnceExecuteOnce(&o3, init_fail, 0, 0));
    result("begin async", InitOnceBeginInitialize(&o3, INIT_ONCE_ASYNC, &pending, &ctx));
    show("async pending", pending);
    result("begin async again", InitOnceBeginInitialize(&o3, INIT_ONCE_ASYNC, &pending, &ctx));
    result("complete async", InitOnceComplete(&o3, INIT_ONCE_ASYNC, (PVOID)0x80));
    result("complete async again", InitOnceComplete(&o3, INIT_ONCE_ASYNC, (PVOID)0x80));
}

// ------------------------------------------------------------ WaitOnAddress

static volatile LONG word;

static DWORD WINAPI address_waiter(LPVOID p) {
    (void)p;
    LONG undesired = 0;
    while (word == undesired)
        WaitOnAddress(&word, &undesired, sizeof word, INFINITE);
    return word;
}

static void address_waits(void) {
    word = 0;
    HANDLE t = CreateThread(0, 0, address_waiter, 0, 0, 0);
    Sleep(20);
    InterlockedExchange(&word, 5);
    WakeByAddressSingle((PVOID)&word);
    WaitForSingleObject(t, INFINITE);
    DWORD got;
    GetExitCodeThread(t, &got);
    show("woken with", got);
    CloseHandle(t);
    LONG other = 1;
    result("different value", WaitOnAddress(&word, &other, sizeof word, INFINITE));
    LONG same = 5;
    result("timeout", WaitOnAddress(&word, &same, sizeof word, 10));
    result("bad size", WaitOnAddress(&word, &same, 3, 0));
}

// ------------------------------------------------------------ barriers

static SYNCHRONIZATION_BARRIER barrier;
static volatile LONG lasts, phase_errors, arrived;

static DWORD WINAPI barrier_user(LPVOID p) {
    (void)p;
    for (int round = 0; round < 50; round++) {
        InterlockedIncrement(&arrived);
        if (EnterSynchronizationBarrier(&barrier, 0))
            InterlockedIncrement(&lasts);
        if (arrived < (round + 1) * 4)
            InterlockedIncrement(&phase_errors);
    }
    return 0;
}

static void barriers(void) {
    result("init barrier", InitializeSynchronizationBarrier(&barrier, 4, -1));
    start(barrier_user, 4);
    join(4);
    show("last arrivals", lasts);
    show("phase errors", phase_errors);
    DeleteSynchronizationBarrier(&barrier);
}

// ------------------------------------------------------------ SLists

typedef struct {
    SLIST_ENTRY entry;
    LONG value;
} item;

static SLIST_HEADER list;
static item items[THREADS * 64] __attribute__((aligned(16)));

static DWORD WINAPI pusher(LPVOID p) {
    int base = (int)(ULONG_PTR)p * 64;
    for (int i = 0; i < 64; i++) {
        items[base + i].value = base + i;
        InterlockedPushEntrySList(&list, &items[base + i].entry);
    }
    return 0;
}

static void slists(void) {
    InitializeSListHead(&list);
    show("empty depth", QueryDepthSList(&list));
    check("empty pop", InterlockedPopEntrySList(&list) == 0);
    start(pusher, THREADS);
    join(THREADS);
    show("depth", QueryDepthSList(&list));
    long long sum = 0;
    int n = 0;
    item *it;
    while ((it = (item *)InterlockedPopEntrySList(&list)) != 0) {
        sum += it->value;
        n++;
    }
    show("popped", n);
    show("popped sum", sum);
    InterlockedPushEntrySList(&list, &items[0].entry);
    InterlockedPushEntrySList(&list, &items[1].entry);
    check("push returns previous", InterlockedPushEntrySList(&list, &items[2].entry) == &items[1].entry);
    item *all = (item *)InterlockedFlushSList(&list);
    check("flush returns first", all == &items[2]);
    show("depth after flush", QueryDepthSList(&list));
    items[5].entry.Next = &items[6].entry;
    items[6].entry.Next = 0;
    InterlockedPushListSListEx(&list, &items[5].entry, &items[6].entry, 2);
    show("depth after list push", QueryDepthSList(&list));
    items[7].entry.Next = 0;
    InterlockedPushListSList(&list, &items[7].entry, &items[7].entry, 1);
    show("depth after another", QueryDepthSList(&list));
}

void entry(void) {
    out("critical sections\n");
    critical_sections();
    out("srw locks\n");
    srw_locks();
    out("condition variables\n");
    condition_variables();
    out("init once\n");
    init_once();
    out("address waits\n");
    address_waits();
    out("barriers\n");
    barriers();
    out("slists\n");
    slists();
    out("done\n");
    ExitProcess(0);
}
