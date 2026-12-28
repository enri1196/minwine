// level: crt
// cflags: -fms-extensions
//
// M11, D1427: what ntdll's thread pool, threads, stacks, processes, event tracing and
// debug texts answer, and which of them raise, as native runs A31 to A33
// (docs/m11-evidence/typed) showed it. Self-checking: Windows passes the same checks.
#include "m11_ntdll_parts.h"

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
#define GET(name) name##_t name = (name##_t)nt(#name)

#define INVALID 0xC000000DUL
#define FAULT 0xC0000005UL

/// `call` raises `code`; with 0 it raises nothing.
#define RAISES(what, code, call)                                                  \
    do {                                                                          \
        CAUGHT(call);                                                             \
        SAY(raised == (code), "it raises %#lx, not %#lx", raised, (DWORD)(code)); \
        check(raised == (code), what);                                            \
    } while (0)
/// `call` answers `value`.
#define ANSWERS(what, value, call)                                                                   \
    do {                                                                                             \
        volatile DWORD is_ = 0;                                                                      \
        CAUGHT(is_ = (DWORD)(call));                                                                 \
        SAY(!raised && is_ == (DWORD)(value), "it is %#lx and raises %#lx", is_, raised);            \
        check(!raised && is_ == (DWORD)(value), what);                                               \
    } while (0)

static HANDLE go;
static volatile LONG count, now_running;
static volatile TP_WAIT_RESULT last_result = 77;

static void CALLBACK counted(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)p, (void)w, InterlockedIncrement(&count); }
static void CALLBACK waited(PTP_CALLBACK_INSTANCE i, void *p, PTP_WAIT w, TP_WAIT_RESULT r) { (void)i, (void)p, (void)w, last_result = r; }
static void CALLBACK ticks(void *p, BOOLEAN fired) { (void)p, (void)fired, InterlockedIncrement(&count); }
static void CALLBACK holds(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)i, (void)p, (void)w;
    InterlockedIncrement(&now_running), InterlockedIncrement(&count);
    WaitForSingleObject(go, 60000);
    InterlockedDecrement(&now_running);
}

/// Wait until `*n` is `value`, 10 seconds at most, and see that it stays.
static BOOL becomes(volatile LONG *n, LONG value) {
    for (int i = 0; i < 1000 && *n != value; i++) Sleep(10);
    Sleep(100);
    SAY(*n == value, "%ld, not %ld", *n, value);
    return *n == value;
}

// ------------------------------------------------------- the pool's arguments

NT(LONG, TpAllocPool, void *, void *);
NT(LONG, TpAllocCleanupGroup, void *);
NT(LONG, TpAllocWork, void *, void *, void *, void *);
NT(LONG, TpAllocTimer, void *, void *, void *, void *);
NT(LONG, TpAllocWait, void *, void *, void *, void *);
NT(LONG, TpAllocIoCompletion, void *, HANDLE, void *, void *, void *);
NT(LONG, TpSimpleTryPost, void *, void *, void *);
NT(void, TpReleasePool, void *);
NT(void, TpSetPoolMaxThreads, void *, LONG);
NT(LONG, TpSetPoolMinThreads, void *, LONG);
NT(void, TpPostWork, void *);
NT(void, TpWaitForWork, void *, ULONG);
NT(void, TpReleaseWork, void *);
NT(ULONG, TpSetTimerEx, void *, void *, ULONG, ULONG);
NT(ULONG, TpSetWaitEx, void *, HANDLE, void *, void *);
NT(ULONG, TpIsTimerSet, void *);
NT(void, TpReleaseTimer, void *);
NT(void, TpReleaseWait, void *);
NT(void, TpReleaseIoCompletion, void *);
NT(void, TpReleaseCleanupGroup, void *);
NT(void, TpReleaseCleanupGroupMembers, void *, ULONG, void *);
NT(void, TpWaitForTimer, void *, ULONG);
NT(void, TpWaitForWait, void *, ULONG);
NT(void, TpWaitForIoCompletion, void *, ULONG);
NT(void, TpStartAsyncIoOperation, void *);
NT(void, TpCancelAsyncIoOperation, void *);
NT(LONG, TpSetPoolThreadBasePriority, void *, LONG);
NT(LONG, TpSetPoolStackInformation, void *, void *);
NT(LONG, TpQueryPoolStackInformation, void *, void *);

static void pool_refuses(void) {
    GET(TpAllocPool); GET(TpAllocCleanupGroup); GET(TpAllocWork); GET(TpAllocTimer); GET(TpAllocWait); GET(TpAllocIoCompletion);
    GET(TpSimpleTryPost); GET(TpReleasePool); GET(TpSetPoolMaxThreads); GET(TpSetPoolMinThreads); GET(TpPostWork); GET(TpWaitForWork);
    GET(TpReleaseWork); GET(TpSetTimerEx); GET(TpSetWaitEx);
    void *o = NULL;
    RAISES("refuses.pool-no-place", INVALID, TpAllocPool(NULL, NULL));
    RAISES("refuses.pool-reserved", INVALID, TpAllocPool(&o, (void *)1));
    RAISES("refuses.group-no-place", INVALID, TpAllocCleanupGroup(NULL));
    RAISES("refuses.work-no-place", INVALID, TpAllocWork(NULL, counted, NULL, NULL));
    RAISES("refuses.work-no-callback", INVALID, TpAllocWork(&o, NULL, NULL, NULL));
    RAISES("refuses.timer-no-callback", INVALID, TpAllocTimer(&o, NULL, NULL, NULL));
    RAISES("refuses.wait-no-callback", INVALID, TpAllocWait(&o, NULL, NULL, NULL));
    RAISES("refuses.simple-no-callback", INVALID, TpSimpleTryPost(NULL, NULL, NULL));
    RAISES("refuses.io-no-file", INVALID, TpAllocIoCompletion(&o, NULL, counted, NULL, NULL));
    RAISES("refuses.post", INVALID, TpPostWork(NULL));
    RAISES("refuses.wait", INVALID, TpWaitForWork(NULL, FALSE));
    RAISES("refuses.release", INVALID, TpReleaseWork(NULL));
    RAISES("refuses.pool-release", INVALID, TpReleasePool(NULL));
    RAISES("refuses.max-no-pool", INVALID, TpSetPoolMaxThreads(NULL, 1));
    RAISES("refuses.min-no-pool", INVALID, TpSetPoolMinThreads(NULL, 1));
    RAISES("refuses.timer-set", INVALID, TpSetTimerEx(NULL, NULL, 0, 0));
    RAISES("refuses.wait-set", FAULT, TpSetWaitEx(NULL, NULL, NULL, NULL));
    GET(TpIsTimerSet); GET(TpReleaseTimer); GET(TpReleaseWait); GET(TpReleaseIoCompletion); GET(TpReleaseCleanupGroup);
    GET(TpReleaseCleanupGroupMembers); GET(TpWaitForTimer); GET(TpWaitForWait); GET(TpWaitForIoCompletion);
    GET(TpStartAsyncIoOperation); GET(TpCancelAsyncIoOperation); GET(TpSetPoolThreadBasePriority);
    GET(TpSetPoolStackInformation); GET(TpQueryPoolStackInformation);
    SIZE_T sizes[2] = {0x10000, 0x1000};
    RAISES("refuses.timer-asked", INVALID, TpIsTimerSet(NULL));
    RAISES("refuses.timer-release", INVALID, TpReleaseTimer(NULL));
    RAISES("refuses.wait-release", FAULT, TpReleaseWait(NULL));
    RAISES("refuses.io-release", INVALID, TpReleaseIoCompletion(NULL));
    RAISES("refuses.group-release", INVALID, TpReleaseCleanupGroup(NULL));
    RAISES("refuses.members-release", INVALID, TpReleaseCleanupGroupMembers(NULL, FALSE, NULL));
    RAISES("refuses.timer-wait", INVALID, TpWaitForTimer(NULL, FALSE));
    RAISES("refuses.wait-wait", FAULT, TpWaitForWait(NULL, FALSE));
    RAISES("refuses.io-wait", INVALID, TpWaitForIoCompletion(NULL, FALSE));
    RAISES("refuses.io-start", INVALID, TpStartAsyncIoOperation(NULL));
    RAISES("refuses.io-cancel", INVALID, TpCancelAsyncIoOperation(NULL));
    ANSWERS("refuses.priority", INVALID, TpSetPoolThreadBasePriority(NULL, 0));
    ANSWERS("refuses.stack-set", INVALID, TpSetPoolStackInformation(NULL, sizes));
    ANSWERS("refuses.stack-asked", INVALID, TpQueryPoolStackInformation(NULL, sizes));
    ANSWERS("pool.made", 0, TpAllocPool(&o, NULL));
    RAISES("refuses.max-negative", INVALID, TpSetPoolMaxThreads(o, -1));
    RAISES("refuses.min-negative", INVALID, TpSetPoolMinThreads(o, -1));
}

static void environments(void) {
    GET(TpAllocWork);
    void *o = NULL;
    TP_CALLBACK_ENVIRON e;
    static const DWORD flags[] = {4, 0x80000000};
    for (int i = 0; i < 2; i++) {
        InitializeThreadpoolEnvironment(&e), e.u.Flags = flags[i];
        RAISES("environment.unknown-flag", INVALID, TpAllocWork(&o, counted, NULL, &e));
    }
    for (int priority = -1; priority < 5; priority++) {
        InitializeThreadpoolEnvironment(&e), ((TP_CALLBACK_ENVIRON_V3 *)&e)->CallbackPriority = priority;
        ANSWERS("environment.priority", priority >= 0 && priority < 3 ? 0 : INVALID, TpAllocWork(&o, counted, NULL, &e));
    }
    // Only version 3 has a priority.
    InitializeThreadpoolEnvironment(&e), ((TP_CALLBACK_ENVIRON_V3 *)&e)->CallbackPriority = 9, e.Version = 1;
    ANSWERS("environment.version-1", 0, TpAllocWork(&o, counted, NULL, &e));
}

/// A maximum that is raised starts threads for the work that waits for one, and a minimum
/// goes past the maximum.
static void maximum_raised(void) {
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    PTP_POOL pool = CreateThreadpool(NULL);
    SetThreadpoolCallbackPool(&e, pool), SetThreadpoolThreadMaximum(pool, 1);
    go = event(TRUE);
    PTP_WORK w = CreateThreadpoolWork(holds, NULL, &e);
    for (int i = 0; i < 5; i++) SubmitThreadpoolWork(w);
    check(becomes(&now_running, 1), "maximum.1");
    SetThreadpoolThreadMaximum(pool, 3);
    check(becomes(&now_running, 3), "maximum.raised-to-3");
    SetThreadpoolThreadMinimum(pool, 4);
    check(becomes(&now_running, 4), "minimum.above-it");
    SetEvent(go), WaitForThreadpoolWorkCallbacks(w, FALSE);
    check(count == 5, "maximum.all-ran");
}

// ------------------------------------------------------- callback instances

static HANDLE twice[4];
static void CALLBACK asks(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    RAISES("instance.event", 0, SetEventWhenCallbackReturns(i, twice[0]));
    RAISES("instance.event-twice", INVALID, SetEventWhenCallbackReturns(i, twice[1]));
    RAISES("instance.semaphore", 0, ReleaseSemaphoreWhenCallbackReturns(i, twice[2], 1));
    RAISES("instance.semaphore-twice", INVALID, ReleaseSemaphoreWhenCallbackReturns(i, twice[3], 1));
    ANSWERS("instance.long", TRUE, CallbackMayRunLong(i));
    RAISES("instance.long-twice", INVALID, CallbackMayRunLong(i));
    RAISES("instance.leaves", 0, DisassociateCurrentThreadFromCallback(i));
    RAISES("instance.leaves-twice", INVALID, DisassociateCurrentThreadFromCallback(i));
}
/// Each once: the first stays.
static void instances(void) {
    for (int i = 0; i < 4; i++) twice[i] = i < 2 ? event(TRUE) : CreateSemaphoreA(NULL, 0, 9, NULL);
    PTP_WORK w = CreateThreadpoolWork(asks, NULL, NULL);
    SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
    check(ends(twice[0], 10000) && ends(twice[2], 10000) && !ends(twice[1], 100) && !ends(twice[3], 0), "instance.the-first-stays");
}

static CRITICAL_SECTION section[2];
static void once(PTP_WORK_CALLBACK f, PTP_CALLBACK_ENVIRON e) {
    PTP_WORK w = CreateThreadpoolWork(f, NULL, e);
    SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
    Sleep(100);
}
static void CALLBACK asks_others(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    HMODULE one = LoadLibraryA("version.dll"), two = LoadLibraryA("winmm.dll");
    WaitForSingleObject(twice[0], 0), WaitForSingleObject(twice[1], 0), EnterCriticalSection(&section[0]), EnterCriticalSection(&section[1]);
    RAISES("instance.no-event", INVALID, SetEventWhenCallbackReturns(i, NULL));
    RAISES("instance.no-library", INVALID, FreeLibraryWhenCallbackReturns(i, NULL));
    RAISES("instance.no-section", INVALID, LeaveCriticalSectionWhenCallbackReturns(i, NULL));
    RAISES("instance.mutex", 0, ReleaseMutexWhenCallbackReturns(i, twice[0]));
    RAISES("instance.mutex-twice", INVALID, ReleaseMutexWhenCallbackReturns(i, twice[1]));
    RAISES("instance.section", 0, LeaveCriticalSectionWhenCallbackReturns(i, &section[0]));
    RAISES("instance.section-twice", INVALID, LeaveCriticalSectionWhenCallbackReturns(i, &section[1]));
    RAISES("instance.library", 0, FreeLibraryWhenCallbackReturns(i, one));
    RAISES("instance.library-twice", INVALID, FreeLibraryWhenCallbackReturns(i, two));
}
static void instance_others(void) {
    for (int i = 0; i < 2; i++) twice[i] = CreateMutexA(NULL, FALSE, NULL), InitializeCriticalSection(&section[i]);
    once(asks_others, NULL);
    check(ends(twice[0], 0) && !ends(twice[1], 0), "instance.the-first-mutex");
    check(TryEnterCriticalSection(&section[0]) && !TryEnterCriticalSection(&section[1]), "instance.the-first-section");
    check(!GetModuleHandleA("version.dll") && GetModuleHandleA("winmm.dll"), "instance.the-first-library");
}

static void CALLBACK long_when_full(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    ANSWERS("instance.full-pool", FALSE, CallbackMayRunLong(i));
    RAISES("instance.full-pool-again", INVALID, CallbackMayRunLong(i));
}
static void CALLBACK long_told(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w; RAISES("instance.long-already", INVALID, CallbackMayRunLong(i)); }
static void instance_long(void) {
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    SetThreadpoolCallbackPool(&e, CreateThreadpool(NULL)), SetThreadpoolThreadMaximum(e.Pool, 1);
    once(long_when_full, &e);
    InitializeThreadpoolEnvironment(&e);
    SetThreadpoolCallbackRunsLong(&e), once(long_told, &e);
}

/// An action that fails raises in the pool's thread, when the callback has returned.
static DWORD wanted;
static LONG CALLBACK sees(EXCEPTION_POINTERS *e) {
    DWORD code = e->ExceptionRecord->ExceptionCode;
    if (code >> 16 != 0xC000) return EXCEPTION_CONTINUE_SEARCH;
    SAY(code == wanted, "it raises %#lx, not %#lx", code, wanted);
    check(code == wanted, "instance.failed-action");
    TerminateProcess(GetCurrentProcess(), failures != 0);
    return EXCEPTION_CONTINUE_SEARCH;
}
static void CALLBACK bad_event(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w, SetEventWhenCallbackReturns(i, (HANDLE)0x7778); }
static void CALLBACK full_semaphore(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w, ReleaseSemaphoreWhenCallbackReturns(i, CreateSemaphoreA(NULL, 1, 1, NULL), 1); }
static void CALLBACK free_mutex(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w, ReleaseMutexWhenCallbackReturns(i, CreateMutexA(NULL, FALSE, NULL)); }
static void fails(PTP_WORK_CALLBACK f, DWORD code) {
    wanted = code, AddVectoredExceptionHandler(1, sees);
    once(f, NULL), Sleep(1000);
    check(FALSE, "instance.failed-action-raises");
}
static void action_event(void) { fails(bad_event, 0xC000070B); }
static void action_semaphore(void) { fails(full_semaphore, 0xC000070C); }
static void action_mutex(void) { fails(free_mutex, 0xC000070D); }

static void CALLBACK priority(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)w, *(volatile int *)p = GetThreadPriority(GetCurrentThread()); }
/// A thread has the priority that its pool had when it started, and keeps it.
static void priorities(void) {
    GET(TpSetPoolThreadBasePriority);
    static const struct { LONG set; int is; } cases[] = {{0, 0}, {1, 1}, {2, 2}, {-1, -1}, {15, 15}, {-15, -15}, {1000, 15}, {3, 0}};
    BOOL ok = TRUE;
    for (size_t i = 0; i < ARRAYSIZE(cases); i++) {
        TP_CALLBACK_ENVIRON e;
        volatile int is = 77, later = 77;
        InitializeThreadpoolEnvironment(&e), SetThreadpoolCallbackPool(&e, CreateThreadpool(NULL));
        SetThreadpoolThreadMaximum(e.Pool, 1);
        ok &= !TpSetPoolThreadBasePriority(e.Pool, cases[i].set);
        PTP_WORK w = CreateThreadpoolWork(priority, (void *)&is, &e), again = CreateThreadpoolWork(priority, (void *)&later, &e);
        SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
        ok &= !TpSetPoolThreadBasePriority(e.Pool, 1);
        SubmitThreadpoolWork(again), WaitForThreadpoolWorkCallbacks(again, FALSE);
        SAY(is == cases[i].is && later == is, "priority %ld: %d, then %d", cases[i].set, is, later);
        ok &= is == cases[i].is && later == is;
    }
    check(ok, "pool.priorities");
}

// ------------------------------------------------------- waits

static void CALLBACK none(PTP_CALLBACK_INSTANCE i, void *p, PTP_WAIT w, TP_WAIT_RESULT r) { (void)i, (void)p, (void)w, (void)r; }

/// An object that is signaled ends a wait with a time of 0, not the time.
static void wait_set_now(void) {
    PTP_WAIT w = CreateThreadpoolWait(waited, NULL, NULL);
    HANDLE set_ = CreateEventA(NULL, TRUE, TRUE, NULL), never = event(TRUE);
    FILETIME zero = {0};
    BOOL ok = TRUE;
    for (int i = 0; i < 200; i++) {
        last_result = 77;
        SetThreadpoolWait(w, i % 2 ? never : set_, &zero);
        for (int k = 0; k < 2000 && last_result == 77; k++) Sleep(k > 50);
        WaitForThreadpoolWaitCallbacks(w, FALSE);
        ok &= last_result == (i % 2 ? WAIT_TIMEOUT : WAIT_OBJECT_0);
    }
    check(ok, "wait.signaled-with-no-time");
}
#define HANDLE_REFUSED 0xC000070AUL
static void wait_port(void) { GET(TpSetWaitEx); RAISES("wait.port", HANDLE_REFUSED, TpSetWaitEx(CreateThreadpoolWait(none, NULL, NULL), CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0), NULL, NULL)); }
static void wait_mutex(void) { GET(TpSetWaitEx); RAISES("wait.mutex", HANDLE_REFUSED, TpSetWaitEx(CreateThreadpoolWait(none, NULL, NULL), CreateMutexA(NULL, FALSE, NULL), NULL, NULL)); }
static void wait_key(void) {
    GET(TpSetWaitEx);
    HKEY key;
    RegOpenKeyExA(HKEY_LOCAL_MACHINE, "SOFTWARE", 0, KEY_READ, &key);
    RAISES("wait.key", HANDLE_REFUSED, TpSetWaitEx(CreateThreadpoolWait(none, NULL, NULL), key, NULL, NULL));
}
static void wait_closed(void) {
    GET(TpSetWaitEx);
    PTP_WAIT w = CreateThreadpoolWait(none, NULL, NULL);
    // The pool's own handles are made before the one that is closed.
    TpSetWaitEx(w, event(TRUE), NULL, NULL), Sleep(100);
    HANDLE h = event(TRUE);
    CloseHandle(h);
    RAISES("wait.closed-handle", HANDLE_REFUSED, TpSetWaitEx(w, h, NULL, NULL));
}

// ------------------------------------------------------- timer queues, registered waits, work items

NT(LONG, RtlCreateTimerQueue, void *);
NT(LONG, RtlCreateTimer, HANDLE, void *, void *, void *, ULONG, ULONG, ULONG);
NT(LONG, RtlDeleteTimer, HANDLE, HANDLE, HANDLE);
NT(LONG, RtlDeleteTimerQueueEx, HANDLE, HANDLE);
NT(LONG, RtlRegisterWait, void *, HANDLE, void *, void *, ULONG, ULONG);
NT(LONG, RtlQueueWorkItem, void *, void *, ULONG);

static HANDLE timer, queue;
static volatile DWORD in_callback = 77;
static void CALLBACK deletes(void *p, BOOLEAN fired) {
    (void)p, (void)fired;
    GET(RtlDeleteTimer);
    WaitForSingleObject(go, 5000);
    CAUGHT(RtlDeleteTimer(queue, timer, NULL));
    in_callback = raised;
}
/// The callback deletes its timer, whose queue was deleted while it ran.
static void timer_deleted_twice(void) {
    GET(RtlDeleteTimerQueueEx);
    go = event(TRUE), queue = CreateTimerQueue();
    CreateTimerQueueTimer(&timer, queue, deletes, NULL, 0, 0, 0);
    Sleep(300);
    ANSWERS("timer.deleted-while-it-runs", 0x103, RtlDeleteTimerQueueEx(queue, NULL));
    SetEvent(go);
    for (int i = 0; i < 500 && in_callback == 77; i++) Sleep(10);
    SAY(in_callback == INVALID, "it raises %#lx", in_callback);
    check(in_callback == INVALID, "timer.deleted-twice");
}

static void queue_arguments(void) {
    GET(RtlCreateTimerQueue); GET(RtlCreateTimer); GET(RtlRegisterWait); GET(RtlQueueWorkItem);
    HANDLE q = CreateTimerQueue(), h = (HANDLE)77, set_ = CreateEventA(NULL, TRUE, TRUE, NULL);
    RAISES("queue.no-place", FAULT, RtlCreateTimerQueue(NULL));
    RAISES("queue.bad-place", FAULT, RtlCreateTimerQueue(no_page()));
    RAISES("queue.timer-no-place", FAULT, RtlCreateTimer(q, NULL, ticks, NULL, 0, 0, 0));
    RAISES("queue.timer-bad-place", FAULT, RtlCreateTimer(q, no_page(), ticks, NULL, 0, 0, 0));
    RAISES("registered.no-place", FAULT, RtlRegisterWait(NULL, set_, ticks, NULL, INFINITE, 0));
    RAISES("registered.bad-place", FAULT, RtlRegisterWait(no_page(), set_, ticks, NULL, INFINITE, 0));
    ANSWERS("registered.no-callback", INVALID, RtlRegisterWait(&h, set_, NULL, NULL, INFINITE, 0));
    ANSWERS("registered.no-object", INVALID, RtlRegisterWait(&h, NULL, ticks, NULL, 0, 0));
    check(h == (HANDLE)77, "registered.place-untouched");
    Sleep(200);
    check(!count, "queue.none-of-them-runs");
    ANSWERS("work-item.none", 0, RtlQueueWorkItem(NULL, NULL, 0));
    Sleep(200);
}

// ------------------------------------------------------- threads, stacks and processes

NT(LONG, RtlCreateUserThread, HANDLE, void *, BOOLEAN, ULONG, SIZE_T, SIZE_T, void *, void *, void *, void *);
NT(LONG, RtlDelayExecution, BOOLEAN, void *);
NT(LONG, RtlCreateUserStack, SIZE_T, SIZE_T, ULONG_PTR, SIZE_T, ULONG_PTR, void *);
NT(LONG, RtlFreeUserStack, void *);

static DWORD WINAPI counts(void *p) { (void)p, InterlockedIncrement(&count); return 5; }
static void threads(void) {
    GET(RtlCreateUserThread); GET(RtlDelayExecution);
    HANDLE me = GetCurrentProcess(), h = NULL;
    ULONG_PTR id[4] = {77, 77, 77, 77};
    ANSWERS("thread.made", 0, RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, &h, id));
    check(ends(h, 5000) && id[0] == GetCurrentProcessId() && id[1] == GetThreadId(h), "thread.ids");
    check(id[2] == 77 && id[3] == 77, "thread.nothing-behind-the-ids");
    ANSWERS("thread.no-places", 0, RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, NULL, NULL));
    // It runs, though nobody can be told of it: of its handle first.
    RAISES("thread.bad-place", FAULT, RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, no_page(), NULL));
    h = NULL;
    RAISES("thread.bad-place-for-ids", FAULT, RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, &h, no_page()));
    check(h && ends(h, 10000), "thread.handle-before-the-ids");
    check(becomes(&count, 4), "thread.all-ran");
    // Its own handle of the thread goes, whether or not the ids can be written.
    DWORD before = 0, after = 0;
    GetProcessHandleCount(me, &before);
    for (int i = 0; i < 32; i++) CAUGHT(RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, NULL, no_page()));
    check(becomes(&count, 36), "thread.all-ran-without-places");
    GetProcessHandleCount(me, &after);
    SAY(after < before + 16, "%lu handles before, %lu after", before, after);
    check(after < before + 16, "thread.no-handle-left");
    ANSWERS("thread.no-process", 0xC0000008, RtlCreateUserThread(NULL, NULL, FALSE, 0, 0, 0, counts, NULL, &h, NULL));
    RAISES("delay.no-time", FAULT, RtlDelayExecution(FALSE, NULL));
    RAISES("delay.bad-place", FAULT, RtlDelayExecution(FALSE, no_page()));
}

/// The sizes of stacks; how much of one is committed is minwine's own (D795).
static void stacks(void) {
    GET(RtlCreateUserStack); GET(RtlFreeUserStack);
    typedef struct { BYTE *old_base, *old_limit, *base, *limit, *allocation; } Stack;
    static const struct { SIZE_T commit, max, page, align, is; } asks[] = {
        {0x1000, 0x10000, 0x1000, 0x10000, 0x10000}, {0x3000, 0x20000, 0x1000, 0x10000, 0x20000}, {0x20000, 0x10000, 0x1000, 0x10000, 0x100000},
        {0x1000, 0x10000, 0x1000, 0x1000, 0x10000}, {0x1000, 0x10000, 0x1000, 0x100000, 0x100000}, {0x1000, 0x10000, 0x1000, 0x18000, 0x20000},
        {0x1000, 0x10000, 0x2000, 0x10000, 0x10000}, {0x1234, 0x12345, 0x1000, 0x10000, 0x20000}, {0x1000, 0x11000, 0x1000, 0x1000, 0x11000},
    };
    for (size_t i = 0; i < ARRAYSIZE(asks); i++) {
        Stack s;
        memset(&s, 0x77, sizeof s);
        LONG status = RtlCreateUserStack(asks[i].commit, asks[i].max, 0, asks[i].page, asks[i].align, &s);
        BOOL ok = !status && (SIZE_T)(s.base - s.allocation) == asks[i].is && !s.old_base && !s.old_limit;
        SAY(ok, "case %d: %#lx, %#x bytes", (int)i, status, status ? 0 : (int)(s.base - s.allocation));
        if (ok) memset(s.limit, 1, s.base - s.limit), ok = !RtlFreeUserStack(s.allocation);
        check(ok, "stack.size");
    }
    Stack s;
    ANSWERS("stack.no-page", INVALID, RtlCreateUserStack(0x1000, 0x10000, 0, 0, 0x10000, &s));
    ANSWERS("stack.no-alignment", INVALID, RtlCreateUserStack(0x1000, 0x10000, 0, 0x1000, 0, &s));
    ANSWERS("stack.too-large", INVALID, RtlCreateUserStack((SIZE_T)-0x2000, 0, 0, 0x1000, 0x10000, &s));
    RAISES("stack.bad-place", FAULT, RtlCreateUserStack(0x1000, 0x10000, 0, 0x1000, 0x10000, no_page()));
}

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { ULONG Length; HANDLE Process, Thread; ULONG_PTR Id[2]; ULONG_PTR Rest[12]; } Made;
#define MADE (sizeof(void *) == 8 ? 0x68 : 0x44)
NT(LONG, RtlCreateUserProcess, void *, ULONG, void *, void *, void *, HANDLE, BOOLEAN, HANDLE, HANDLE, void *);
NT(LONG, RtlCreateUserProcessEx, void *, void *, BOOLEAN, void *, void *);
NT(LONG, RtlCreateProcessParametersEx, void **, void *, void *, void *, void *, void *, void *, void *, void *, void *, ULONG);
NT(LONG, RtlDosPathNameToNtPathName_U_WithStatus, const WCHAR *, void *, void *, void *);

static void processes(void) {
    GET(RtlCreateUserProcess); GET(RtlCreateUserProcessEx); GET(RtlCreateProcessParametersEx); GET(RtlDosPathNameToNtPathName_U_WithStatus);
    WCHAR own[MAX_PATH];
    GetModuleFileNameW(NULL, own, MAX_PATH);
    STRING16 image, name = {(USHORT)(2 * wcslen(own)), (USHORT)(2 * wcslen(own) + 2), own};
    void *p = NULL;
    RtlDosPathNameToNtPathName_U_WithStatus(own, &image, NULL, NULL);
    RtlCreateProcessParametersEx(&p, &name, NULL, NULL, &name, NULL, NULL, NULL, NULL, NULL, 1);
    for (int version = 0; version < 4; version++) {
        struct { USHORT Version, Node; void *Rest[6]; } e = {.Version = (USHORT)version};
        Made m = {0};
        ANSWERS("process.version", version & 1 ? 0 : INVALID, RtlCreateUserProcessEx(&image, p, FALSE, version == 3 ? NULL : &e, &m));
        check(m.Length == MADE && !!m.Process == (version & 1) && !!m.Thread == (version & 1), "process.told");
        if (m.Process) check(m.Id[0] == GetProcessId(m.Process) && m.Id[1] == GetThreadId(m.Thread), "process.ids"), TerminateProcess(m.Process, 0);
    }
    Made m = {0};
    ANSWERS("process.no-image", INVALID, RtlCreateUserProcess(NULL, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, &m));
    ANSWERS("process.no-parameters", INVALID, RtlCreateUserProcess(&image, 0, NULL, NULL, NULL, NULL, FALSE, NULL, NULL, &m));
    RAISES("process.bad-place", FAULT, RtlCreateUserProcess(&image, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, no_page()));
}

// ------------------------------------------------------- event tracing

NT(ULONG, EtwEventRegister, void *, void *, void *, void *);
NT(ULONG, EtwEventUnregister, ULONGLONG);
NT(ULONG, EtwEventWrite, ULONGLONG, void *, ULONG, void *);
NT(ULONG, EtwEventSetInformation, ULONGLONG, ULONG, void *, ULONG);
NT(ULONG, EtwEventActivityIdControl, ULONG, void *);

static void tracing(void) {
    GET(EtwEventRegister); GET(EtwEventUnregister); GET(EtwEventSetInformation); GET(EtwEventActivityIdControl);
    GUID provider = {0x6d31317d, 0x1427, 0x4d31, {1, 2, 3, 4, 5, 6, 7, 8}};
    BYTE traits[] = {7, 0, 'a', 0, 3, 0, 1};
    ULONGLONG h = 77;
    ANSWERS("provider.no-place", 87, EtwEventRegister(&provider, NULL, NULL, NULL));
    ANSWERS("provider.none", 87, EtwEventRegister(NULL, NULL, NULL, &h));
    check(h == 77, "provider.place-untouched");
    RAISES("provider.bad-place", FAULT, EtwEventRegister(&provider, NULL, NULL, no_page()));
    RAISES("provider.at-a-bad-place", FAULT, EtwEventRegister(no_page(), NULL, NULL, &h));
    ANSWERS("provider.made", 0, EtwEventRegister(&provider, NULL, NULL, &h));
    ANSWERS("traits.set", 0, EtwEventSetInformation(h, 2, traits, 7));
    ANSWERS("traits.set-again", 31, EtwEventSetInformation(h, 2, traits, 7));
    ANSWERS("traits.set-again-from-a-bad-place", 31, EtwEventSetInformation(h, 2, no_page(), 7));
    ANSWERS("provider.ended", 0, EtwEventUnregister(h));
    ANSWERS("provider.ended-twice", 6, EtwEventUnregister(h));
    // Those whose place was bad are not left: more than there can be at once.
    BOOL ok = TRUE;
    BYTE id[16], b[16], *bad = no_page();
    for (int i = 0; i < 5000; i++) {
        CAUGHT(EtwEventRegister(&provider, NULL, NULL, bad));
        ok &= raised == FAULT;
    }
    ANSWERS("provider.room-left", 0, EtwEventRegister(&provider, NULL, NULL, &h));
    check(ok, "provider.5000-bad-places");
    memset(id, 0x55, 16);
    ANSWERS("activity.set", 0, EtwEventActivityIdControl(2, id));
    // Create and set, whose old one cannot be told.
    CAUGHT(EtwEventActivityIdControl(5, bad));
    EtwEventActivityIdControl(1, b);
    SAY(!memcmp(id, b, 16), "the activity is another, raised %#lx", raised);
    check(raised == FAULT && !memcmp(id, b, 16), "activity.bad-place");
}

// ------------------------------------------------------- debug texts

static volatile LONG texts;
static char text[32];
static LONG CALLBACK hears(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != 0x40010006) return EXCEPTION_CONTINUE_SEARCH;
    lstrcpynA(text, (const char *)e->ExceptionRecord->ExceptionInformation[1], sizeof text), texts++;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void debug_texts(void) {
    ULONG(CDECL *DbgPrint)(const char *, ...) = (void *)nt("DbgPrint");
    ULONG(CDECL *DbgPrintEx)(ULONG, ULONG, const char *, ...) = (void *)nt("DbgPrintEx");
    ULONG(CDECL *DbgPrintReturnControlC)(const char *, ...) = (void *)nt("DbgPrintReturnControlC");
    AddVectoredExceptionHandler(1, hears);
    ANSWERS("text.nobody-debugs", 0, DbgPrint("a%d", 1));
    check(!texts, "text.not-told");
    ANSWERS("text.control-c", 0, DbgPrintReturnControlC("b%d", 1));
    check(texts == 1 && !strcmp(text, "b1"), "text.control-c-told");
    ANSWERS("text.with-a-component", 0, DbgPrintEx(101, 0, "c%d", 1));
    check(texts == 2 && !strcmp(text, "c1"), "text.component-told");
    ANSWERS("text.bad-format", FAULT, DbgPrintEx(101, 0, no_page()));
    check(texts == 2, "text.bad-format-not-told");
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"pool-refuses", pool_refuses, FALSE}, {"environments", environments, FALSE}, {"maximum-raised", maximum_raised, FALSE},
        {"instances", instances, FALSE}, {"instance-others", instance_others, FALSE}, {"instance-long", instance_long, FALSE},
        {"action-event", action_event, FALSE}, {"action-semaphore", action_semaphore, FALSE}, {"action-mutex", action_mutex, FALSE},
        {"priorities", priorities, FALSE}, {"wait-port", wait_port, FALSE},
        {"wait-set-now", wait_set_now, FALSE}, {"wait-mutex", wait_mutex, FALSE}, {"wait-key", wait_key, FALSE}, {"wait-closed", wait_closed, FALSE},
        {"timer-deleted-twice", timer_deleted_twice, FALSE}, {"queue-arguments", queue_arguments, FALSE},
        {"threads", threads, FALSE}, {"stacks", stacks, FALSE}, {"processes", processes, FALSE},
        {"tracing", tracing, FALSE}, {"debug-texts", debug_texts, FALSE},
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
