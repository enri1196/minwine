// level: crt
// cflags: -fms-extensions
//
// M11, D1427: what Windows answers where the thread pool, timer queues, registered waits,
// threads, stacks, processes, event tracing and debug texts of ntdll were inferred. Prints
// answers, no addresses, ids or paths of the machine.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
#define GET(name) name##_t name = (name##_t)nt(#name)

static void set(STRING16 *s, const WCHAR *text) {
    s->Buffer = (WCHAR *)text, s->Length = (USHORT)(2 * wcslen(text)), s->MaximumLength = s->Length + 2;
}

/// What a call answers, or raises.
#define SEE(what, call)                                                         \
    do {                                                                        \
        volatile ULONG r_ = 0;                                                  \
        GUARD(r_ = (ULONG)(call));                                              \
        if (raised) printf("observe %s: raises %#lx", what, raised);            \
        else printf("observe %s: %#lx", what, r_);                              \
        fflush(stdout);                                                         \
    } while (0)
#define LINE(what, call) do { SEE(what, call); printf("\n"); fflush(stdout); } while (0)
#define NOTHING(what, call) LINE(what, ((call), 0))

static volatile LONG count, now_running, most;
static HANDLE go;

static void CALLBACK counted(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)p, (void)w, InterlockedIncrement(&count); }
static void CALLBACK holds(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)i, (void)p, (void)w;
    LONG n = InterlockedIncrement(&now_running);
    if (n > most) most = n;
    InterlockedIncrement(&count);
    WaitForSingleObject(go, 20000);
    InterlockedDecrement(&now_running);
}
static void CALLBACK ticks(void *p, BOOLEAN fired) { (void)p, (void)fired, InterlockedIncrement(&count); }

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
NT(LONG, TpSetPoolStackInformation, void *, void *);
NT(LONG, TpQueryPoolStackInformation, void *, void *);
NT(LONG, TpSetPoolThreadBasePriority, void *, LONG);
NT(void, TpPostWork, void *);
NT(void, TpWaitForWork, void *, ULONG);
NT(void, TpReleaseWork, void *);
NT(ULONG, TpSetTimerEx, void *, LARGE_INTEGER *, ULONG, ULONG);
NT(ULONG, TpIsTimerSet, void *);
NT(ULONG, TpSetWaitEx, void *, HANDLE, LARGE_INTEGER *, void *);

// ------------------------------------------------------- arguments of the pool

static void pool_null(void) {
    GET(TpAllocPool); GET(TpAllocCleanupGroup); GET(TpAllocWork); GET(TpSimpleTryPost); GET(TpAllocTimer); GET(TpAllocWait);
    GET(TpAllocIoCompletion);
    void *o = NULL;
    LINE("a pool for NULL", TpAllocPool(NULL, NULL));
    LINE("a pool with a reserved argument", TpAllocPool(&o, (void *)1));
    LINE("a cleanup group for NULL", TpAllocCleanupGroup(NULL));
    LINE("work for NULL", TpAllocWork(NULL, counted, NULL, NULL));
    LINE("work without a callback", TpAllocWork(&o, NULL, NULL, NULL));
    LINE("a timer without a callback", TpAllocTimer(&o, NULL, NULL, NULL));
    LINE("a wait without a callback", TpAllocWait(&o, NULL, NULL, NULL));
    LINE("a simple callback that is none", TpSimpleTryPost(NULL, NULL, NULL));
    LINE("I/O without a file", TpAllocIoCompletion(&o, NULL, counted, NULL, NULL));
    LINE("I/O for no file", TpAllocIoCompletion(&o, event(TRUE), counted, NULL, NULL));
}
#define ONE_CALL(name, what, get, call) static void name(void) { get; NOTHING(what, call); }
ONE_CALL(post_null, "NULL posted", GET(TpPostWork), TpPostWork(NULL))
ONE_CALL(wait_null, "NULL waited for", GET(TpWaitForWork), TpWaitForWork(NULL, FALSE))
ONE_CALL(release_null, "NULL released", GET(TpReleaseWork), TpReleaseWork(NULL))
ONE_CALL(pool_release_null, "a NULL pool released", GET(TpReleasePool), TpReleasePool(NULL))
ONE_CALL(pool_max_null, "a NULL pool's maximum", GET(TpSetPoolMaxThreads), TpSetPoolMaxThreads(NULL, 1))
ONE_CALL(pool_min_null, "a NULL pool's minimum", GET(TpSetPoolMinThreads), TpSetPoolMinThreads(NULL, 1))
ONE_CALL(pool_stack_null, "a NULL pool's stacks", GET(TpSetPoolStackInformation), TpSetPoolStackInformation(NULL, NULL))
ONE_CALL(timer_null, "a NULL timer set", GET(TpSetTimerEx), TpSetTimerEx(NULL, NULL, 0, 0))
ONE_CALL(wait_set_null, "a NULL wait set", GET(TpSetWaitEx), TpSetWaitEx(NULL, NULL, NULL, NULL))

static void pool_numbers(void) {
    GET(TpAllocPool); GET(TpSetPoolMinThreads); GET(TpSetPoolMaxThreads); GET(TpSetPoolStackInformation); GET(TpQueryPoolStackInformation);
    GET(TpSetPoolThreadBasePriority);
    void *pool = NULL;
    SIZE_T stack[2] = {77, 77};
    TpAllocPool(&pool, NULL);
    LINE("the pool's stacks", TpQueryPoolStackInformation(pool, stack));
    printf("observe reserve %#x, commit %#x\n", (int)stack[0], (int)stack[1]);
    static const SIZE_T sizes[][2] = {{0x10000, 0x1000}, {0x1000, 0x10000}, {1, 1}, {0, 0}, {(SIZE_T)-1, 0}};
    for (size_t i = 0; i < ARRAYSIZE(sizes); i++) {
        stack[0] = sizes[i][0], stack[1] = sizes[i][1];
        LINE("stacks set", TpSetPoolStackInformation(pool, stack));
        TpQueryPoolStackInformation(pool, stack);
        printf("observe set to %#x, %#x: reserve %#x, commit %#x\n", (int)sizes[i][0], (int)sizes[i][1], (int)stack[0], (int)stack[1]);
    }
    static const LONG numbers[] = {0, 1, -1, 3, 0x7FFFFFFF};
    for (size_t i = 0; i < 4; i++) LINE("a minimum", TpSetPoolMinThreads(pool, numbers[i]));
    NOTHING("a maximum below the minimum", TpSetPoolMaxThreads(pool, 1));
    LINE("a minimum above the maximum", TpSetPoolMinThreads(pool, 5));
    NOTHING("a maximum of 0", TpSetPoolMaxThreads(pool, 0));
    NOTHING("a maximum of -1", TpSetPoolMaxThreads(pool, -1));
    static const LONG priorities[] = {0, 1, 2, 3, 14, 15, 16, 32, -1, -2, -3, -15, -16, 1000};
    for (size_t i = 0; i < ARRAYSIZE(priorities); i++) {
        SEE("a priority", TpSetPoolThreadBasePriority(pool, priorities[i]));
        printf(" for %ld\n", priorities[i]);
    }
}

/// Work posted to a pool with too few threads, whose maximum is then raised.
static void pool_max_raised(void) {
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    PTP_POOL pool = CreateThreadpool(NULL);
    SetThreadpoolCallbackPool(&e, pool);
    SetThreadpoolThreadMaximum(pool, 1);
    go = event(TRUE);
    PTP_WORK w = CreateThreadpoolWork(holds, NULL, &e);
    for (int i = 0; i < 4; i++) SubmitThreadpoolWork(w);
    Sleep(1500);
    printf("observe a maximum of 1: %ld run\n", now_running);
    SetThreadpoolThreadMaximum(pool, 3);
    Sleep(1500);
    printf("observe it is raised to 3: %ld run\n", now_running);
    SubmitThreadpoolWork(w);
    Sleep(1500);
    printf("observe one more is posted: %ld run\n", now_running);
    SetThreadpoolThreadMinimum(pool, 4);
    Sleep(1500);
    printf("observe a minimum of 4: %ld run\n", now_running);
    SetThreadpoolThreadMaximum(pool, 1);
    SetEvent(go);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    printf("observe %ld ran, %ld at once\n", count, most);
}

/// Environments of other versions and sizes.
static void environments(void) {
    GET(TpAllocWork);
    void *o = NULL;
    TP_CALLBACK_ENVIRON e;
    for (ULONG version = 0; version < 6; version++) {
        InitializeThreadpoolEnvironment(&e);
        e.Version = version;
        SEE("work", TpAllocWork(&o, counted, NULL, &e));
        printf(" with an environment of version %lu\n", version);
    }
    for (int priority = -1; priority < 5; priority++) {
        InitializeThreadpoolEnvironment(&e);
        ((TP_CALLBACK_ENVIRON_V3 *)&e)->CallbackPriority = priority;
        SEE("work", TpAllocWork(&o, counted, NULL, &e));
        printf(" with priority %d\n", priority);
    }
    static const ULONG sizes[] = {0, 8, sizeof(TP_CALLBACK_ENVIRON_V3) - 4, sizeof(TP_CALLBACK_ENVIRON_V3) + 4};
    for (size_t i = 0; i < ARRAYSIZE(sizes); i++) {
        InitializeThreadpoolEnvironment(&e);
        ((TP_CALLBACK_ENVIRON_V3 *)&e)->Size = sizes[i];
        SEE("work", TpAllocWork(&o, counted, NULL, &e));
        printf(" with size case %d\n", (int)i);
    }
    static const DWORD flags[] = {1, 2, 3, 4, 0x80000000};
    for (size_t i = 0; i < ARRAYSIZE(flags); i++) {
        InitializeThreadpoolEnvironment(&e);
        e.u.Flags = flags[i];
        SEE("work", TpAllocWork(&o, counted, NULL, &e));
        printf(" with flags %#lx\n", flags[i]);
    }
}

/// A pool closed while a callback runs and others wait; posts after it.
static void pool_closed(void) {
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    PTP_POOL pool = CreateThreadpool(NULL);
    SetThreadpoolCallbackPool(&e, pool);
    SetThreadpoolThreadMaximum(pool, 1);
    go = event(TRUE);
    PTP_WORK w = CreateThreadpoolWork(holds, NULL, &e);
    for (int i = 0; i < 3; i++) SubmitThreadpoolWork(w);
    Sleep(500);
    CloseThreadpool(pool);
    SetEvent(go);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    printf("observe a pool closed with 1 running and 2 queued: %ld ran\n", count);
    for (int i = 0; i < 3; i++) SubmitThreadpoolWork(w);
    for (int i = 0; i < 300 && count < 6; i++) Sleep(10);
    printf("observe 3 more after it: %ld ran\n", count);
}

/// Bad places for an object made in a cleanup group: is it in the group?
static LONG cancelled;
static void CALLBACK cancels(void *object, void *cleanup) { (void)object, (void)cleanup, cancelled++; }
static void bad_place(void) {
    GET(TpAllocWork); GET(TpAllocPool); GET(TpAllocCleanupGroup);
    void *bad = no_page();
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    PTP_CLEANUP_GROUP g = CreateThreadpoolCleanupGroup();
    SetThreadpoolCallbackCleanupGroup(&e, g, cancels);
    LINE("a pool for a bad place", TpAllocPool(bad, NULL));
    LINE("a group for a bad place", TpAllocCleanupGroup(bad));
    LINE("work for a bad place", TpAllocWork(bad, counted, NULL, &e));
    CloseThreadpoolCleanupGroupMembers(g, TRUE, NULL);
    printf("observe its group had %ld members\n", cancelled);
}

static void CALLBACK long_run(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    BOOL a = CallbackMayRunLong(i), b = CallbackMayRunLong(i);
    printf("observe a callback may run long: %d, asked again: %d\n", a, b);
}
static void CALLBACK twice_event(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)w;
    HANDLE *h = p;
    SetEventWhenCallbackReturns(i, h[0]), SetEventWhenCallbackReturns(i, h[1]);
}
static void CALLBACK late(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w, DisassociateCurrentThreadFromCallback(i), Sleep(300), InterlockedIncrement(&count); }
static void instances(void) {
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    PTP_POOL pool = CreateThreadpool(NULL);
    SetThreadpoolCallbackPool(&e, pool);
    for (int max = 1; max < 3; max++) {
        SetThreadpoolThreadMaximum(pool, max);
        PTP_WORK w = CreateThreadpoolWork(long_run, NULL, &e);
        SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
    }
    HANDLE h[2] = {event(TRUE), event(TRUE)};
    PTP_WORK w = CreateThreadpoolWork(twice_event, h, NULL);
    SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
    Sleep(200);
    printf("observe two events for one callback: set %d, %d\n", ends(h[0], 0), ends(h[1], 0));
    w = CreateThreadpoolWork(late, NULL, NULL);
    SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
    printf("observe a callback that left its object: %ld done when the wait ends\n", count);
}

/// Timers as `TpIsTimerSet` and `TpSetTimerEx` tell of them.
static void CALLBACK timed(PTP_CALLBACK_INSTANCE i, void *p, PTP_TIMER t) { (void)i, (void)p, (void)t, InterlockedIncrement(&count); }
static void timers(void) {
    GET(TpSetTimerEx); GET(TpIsTimerSet);
    PTP_TIMER t = CreateThreadpoolTimer(timed, NULL, NULL);
    LARGE_INTEGER soon = {.QuadPart = -10000}, later = {.QuadPart = -10000000000LL}, zero = {.QuadPart = 0}, past = {.QuadPart = 1};
    LINE("a new timer is set", TpIsTimerSet(t));
    LINE("set to come late", TpSetTimerEx(t, &later, 0, 0));
    LINE("set again", TpSetTimerEx(t, &later, 0, 0));
    LINE("is it", TpIsTimerSet(t));
    LINE("taken back", TpSetTimerEx(t, NULL, 0, 0));
    LINE("is it", TpIsTimerSet(t));
    LINE("set to come soon", TpSetTimerEx(t, &soon, 0, 0));
    Sleep(200);
    printf("observe %ld callbacks\n", count);
    LINE("is it", TpIsTimerSet(t));
    LINE("set after it came", TpSetTimerEx(t, &later, 0, 0));
    LINE("set to 0", TpSetTimerEx(t, &zero, 0, 0));
    Sleep(200);
    printf("observe %ld callbacks\n", count);
    LINE("set to a time that is past", TpSetTimerEx(t, &past, 0, 0));
    Sleep(200);
    printf("observe %ld callbacks\n", count);
    count = 0;
    LINE("a period of -1", TpSetTimerEx(t, &soon, (ULONG)-1, 0));
    Sleep(300);
    printf("observe %s\n", count == 0 ? "no callback" : count == 1 ? "one callback" : "more callbacks");
    TpSetTimerEx(t, NULL, 0, 0);
    LINE("a bad due time", TpSetTimerEx(t, no_page(), 0, 0));
}

// ------------------------------------------------------- waits of the pool

static TP_WAIT_RESULT last_result;
static void CALLBACK waited(PTP_CALLBACK_INSTANCE i, void *p, PTP_WAIT w, TP_WAIT_RESULT r) { (void)i, (void)p, (void)w, last_result = r, InterlockedIncrement(&count); }
static DWORD WINAPI owns(void *m) { WaitForSingleObject(m, 1000); return 0; }
static void waits(void) {
    GET(TpSetWaitEx);
    PTP_WAIT w = CreateThreadpoolWait(waited, NULL, NULL);
    HANDLE never = event(TRUE), set_ = CreateEventA(NULL, TRUE, TRUE, NULL), m = CreateMutexA(NULL, FALSE, NULL);
    LARGE_INTEGER zero = {0}, soon = {.QuadPart = -100000};
    LINE("a wait for an event", TpSetWaitEx(w, never, NULL, NULL));
    LINE("the same again", TpSetWaitEx(w, never, NULL, NULL));
    LINE("no object", TpSetWaitEx(w, NULL, NULL, NULL));
    LINE("no object again", TpSetWaitEx(w, NULL, NULL, NULL));
    LINE("a timeout of 0", TpSetWaitEx(w, never, &zero, NULL));
    Sleep(200); printf("observe %ld callbacks, result %#lx\n", count, last_result);
    LINE("after its callback", TpSetWaitEx(w, never, &soon, NULL));
    Sleep(200); printf("observe %ld callbacks, result %#lx\n", count, last_result);
    LINE("a set event with a timeout of 0", TpSetWaitEx(w, set_, &zero, NULL));
    Sleep(200); printf("observe %ld callbacks, result %#lx\n", count, last_result);
    ends(start(owns, m), 5000);
    LINE("a mutex its thread left", TpSetWaitEx(w, m, NULL, NULL));
    Sleep(200); printf("observe %ld callbacks, result %#lx\n", count, last_result);
    printf("observe who has the mutex: %#lx for this thread\n", WaitForSingleObject(m, 0));
    LINE("this process", TpSetWaitEx(w, GetCurrentProcess(), NULL, NULL));
    LINE("this thread", TpSetWaitEx(w, GetCurrentThread(), NULL, NULL));
    LINE("a bad timeout", TpSetWaitEx(w, never, no_page(), NULL));
}
static void wait_closed_handle(void) {
    GET(TpSetWaitEx);
    PTP_WAIT w = CreateThreadpoolWait(waited, NULL, NULL);
    HANDLE never = event(TRUE), h = event(TRUE);
    CloseHandle(h);
    TpSetWaitEx(w, never, NULL, NULL);
    LINE("a handle that is closed", TpSetWaitEx(w, h, NULL, NULL));
    SetEvent(never);
    Sleep(200);
    printf("observe the wait that was there: %ld callbacks\n", count);
}
static void wait_not_waitable(void) {
    GET(TpSetWaitEx);
    PTP_WAIT w = CreateThreadpoolWait(waited, NULL, NULL);
    HKEY key;
    RegOpenKeyExA(HKEY_LOCAL_MACHINE, "SOFTWARE", 0, KEY_READ, &key);
    LINE("a registry key", TpSetWaitEx(w, key, NULL, NULL));
    Sleep(200);
    printf("observe %ld callbacks\n", count);
}

// ------------------------------------------------------- timer queues and registered waits

NT(LONG, RtlCreateTimerQueue, void *);
NT(LONG, RtlCreateTimer, HANDLE, void *, void *, void *, ULONG, ULONG, ULONG);
NT(LONG, RtlDeleteTimer, HANDLE, HANDLE, HANDLE);
NT(LONG, RtlDeleteTimerQueueEx, HANDLE, HANDLE);
NT(LONG, RtlUpdateTimer, HANDLE, HANDLE, ULONG, ULONG);
NT(LONG, RtlRegisterWait, void *, HANDLE, void *, void *, ULONG, ULONG);
NT(LONG, RtlDeregisterWaitEx, HANDLE, HANDLE);
NT(LONG, RtlQueueWorkItem, void *, void *, ULONG);

static HANDLE queue, timer;
static LONG second;
static void CALLBACK deletes(void *p, BOOLEAN fired) {
    (void)fired;
    GET(RtlDeleteTimer);
    WaitForSingleObject(go, 5000);
    if (p) SetEvent(p);
    Sleep(300);
    second = RtlDeleteTimer(queue, timer, NULL);
}
/// A callback that deletes its timer, which another thread is deleting already.
static DWORD WINAPI deletes_queue(void *event_) { GET(RtlDeleteTimerQueueEx); return RtlDeleteTimerQueueEx(queue, event_); }
static void timer_deleted_twice(void) {
    GET(RtlDeleteTimer);
    HANDLE how[] = {INVALID_HANDLE_VALUE, NULL};
    for (int i = 0; i < 4; i++) {
        DWORD code = 0;
        go = event(TRUE), second = 77, queue = CreateTimerQueue();
        CreateTimerQueueTimer(&timer, queue, deletes, NULL, 0, 0, 0);
        Sleep(200);
        if (i < 2) {
            HANDLE t = start(deletes_queue, how[i]);
            Sleep(100), SetEvent(go), ends(t, 5000), GetExitCodeThread(t, &code);
        } else {
            SetEvent(go);
            code = RtlDeleteTimer(queue, timer, how[i - 2]);
        }
        Sleep(700);
        printf("observe the %s deleted first (case %d): %#lx, by its callback then: %#lx\n", i < 2 ? "queue" : "timer", i % 2, code, second);
        fflush(stdout);
    }
}
static void timer_arguments(void) {
    GET(RtlCreateTimerQueue); GET(RtlCreateTimer);
    HANDLE q = CreateTimerQueue(), t = (HANDLE)77;
    void *bad = no_page();
    LINE("a queue for NULL", RtlCreateTimerQueue(NULL));
    LINE("a queue for a bad place", RtlCreateTimerQueue(bad));
    LINE("a timer without a callback", RtlCreateTimer(q, &t, NULL, NULL, 100000, 0, 0));
    LINE("a timer for NULL", RtlCreateTimer(q, NULL, ticks, NULL, 100000, 0, 0));
    LINE("a timer for a bad place", RtlCreateTimer(q, bad, ticks, NULL, 10, 0, 0));
    Sleep(200);
    printf("observe %ld callbacks of it\n", count);
    for (int bit = 0; bit < 12; bit++) {
        SEE("a timer", RtlCreateTimer(q, &t, ticks, NULL, 100000, 0, 1u << bit));
        printf(" with flag %#x\n", 1 << bit);
    }
}
static void wait_arguments(void) {
    GET(RtlRegisterWait); GET(RtlDeregisterWaitEx);
    HANDLE h = (HANDLE)77, never = event(TRUE);
    LINE("a registration for NULL", RtlRegisterWait(NULL, never, ticks, NULL, INFINITE, 0));
    LINE("a registration without a callback", RtlRegisterWait(&h, never, NULL, NULL, INFINITE, 0));
    LINE("a registration for a bad place", RtlRegisterWait(no_page(), never, ticks, NULL, INFINITE, 0));
    SetEvent(never), Sleep(200);
    printf("observe %ld callbacks of it\n", count);
    ResetEvent(never), count = 0;
    for (int bit = 0; bit < 12; bit++) {
        SEE("a registration", RtlRegisterWait(&h, never, ticks, NULL, INFINITE, 1u << bit));
        printf(" with flag %#x", 1 << bit);
        LINE(", then ended", raised ? 0 : RtlDeregisterWaitEx(h, INVALID_HANDLE_VALUE));
    }
}
static void no_work_item(void) {
    GET(RtlQueueWorkItem);
    LINE("a work item that is none", RtlQueueWorkItem(NULL, NULL, 0));
    Sleep(300);
}
static void wait_no_object(void) {
    GET(RtlRegisterWait);
    HANDLE h = (HANDLE)77;
    LINE("a registration for no object", RtlRegisterWait(&h, NULL, ticks, NULL, 50, 0));
    printf("observe its place is %s\n", h == (HANDLE)77 ? "as it was" : h ? "set" : "NULL");
    Sleep(300);
    printf("observe %s\n", count ? "callbacks" : "no callback");
}

// ------------------------------------------------------- threads and stacks

NT(LONG, RtlCreateUserThread, HANDLE, void *, BOOLEAN, ULONG, SIZE_T, SIZE_T, void *, void *, void *, void *);
NT(LONG, NtCreateThread, void *, ULONG, void *, HANDLE, void *, void *, void *, BOOLEAN);
NT(LONG, RtlDelayExecution, BOOLEAN, void *);
NT(LONG, RtlCreateUserStack, SIZE_T, SIZE_T, ULONG_PTR, SIZE_T, ULONG_PTR, void *);
NT(LONG, RtlFreeUserStack, void *);

static DWORD WINAPI counts(void *p) { (void)p, InterlockedIncrement(&count); return 5; }
static void threads(void) {
    GET(RtlCreateUserThread); GET(NtCreateThread);
    HANDLE me = GetCurrentProcess(), h = NULL;
    void *bad = no_page();
    ULONG_PTR id[2] = {77, 77};
    LINE("a thread", RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, &h, id));
    printf("observe it ends with its ids set: %d\n", ends(h, 5000) && id[0] == GetCurrentProcessId() && id[1] != 77);
    LINE("a thread for no place", RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, NULL, NULL));
    Sleep(100); printf("observe %ld ran\n", count);
    LINE("a thread for a bad place", RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, bad, NULL));
    Sleep(100); printf("observe %ld ran\n", count);
    LINE("a thread with a bad place for its ids", RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, counts, NULL, &h, bad));
    Sleep(100); printf("observe %ld ran\n", count);
    LINE("a thread of no process", RtlCreateUserThread(NULL, NULL, FALSE, 0, 0, 0, counts, NULL, &h, NULL));
    LINE("a thread of an event", RtlCreateUserThread(event(TRUE), NULL, FALSE, 0, 0, 0, counts, NULL, &h, NULL));
    LINE("a thread with a bad descriptor", RtlCreateUserThread(me, bad, FALSE, 0, 0, 0, counts, NULL, &h, NULL));
    static const ULONG zero_bits[] = {1, 12, 20, 21, 32, 0x7FFFFFFF, 0xFFFFFFFF};
    for (size_t i = 0; i < ARRAYSIZE(zero_bits); i++) {
        SEE("a thread", RtlCreateUserThread(me, NULL, TRUE, zero_bits[i], 0, 0, counts, NULL, &h, NULL));
        printf(" with %#lx zero bits\n", zero_bits[i]);
    }
    LINE("a thread without a context", NtCreateThread(&h, THREAD_ALL_ACCESS, NULL, me, id, NULL, &id, TRUE));
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    GetThreadContext(GetCurrentThread(), &c);
    LINE("a thread without a TEB", NtCreateThread(&h, THREAD_ALL_ACCESS, NULL, me, id, &c, NULL, TRUE));
    LINE("a thread without either", NtCreateThread(&h, THREAD_ALL_ACCESS, NULL, me, id, NULL, NULL, TRUE));
}
static void thread_without_start(void) {
    GET(RtlCreateUserThread);
    HANDLE h = NULL;
    LINE("a thread that starts nowhere, suspended", RtlCreateUserThread(GetCurrentProcess(), NULL, TRUE, 0, 0, 0, NULL, NULL, &h, NULL));
}
static void delay(void) {
    GET(RtlDelayExecution);
    LARGE_INTEGER zero = {0};
    LINE("a delay of 0", RtlDelayExecution(FALSE, &zero));
    LINE("a delay from a bad place", RtlDelayExecution(FALSE, no_page()));
}
static void delay_null(void) { GET(RtlDelayExecution); LINE("a delay without a time", RtlDelayExecution(FALSE, NULL)); }

static void stacks(void) {
    GET(RtlCreateUserStack); GET(RtlFreeUserStack);
    typedef struct { BYTE *old_base, *old_limit, *base, *limit, *allocation; } Stack;
    static const struct { SIZE_T commit, max; ULONG_PTR zero; SIZE_T page; ULONG_PTR align; } asks[] = {
        {0, 0, 0, 0x1000, 0x10000}, {0x1000, 0x10000, 0, 0x1000, 0x10000}, {0x3000, 0x20000, 0, 0x1000, 0x10000},
        {0x20000, 0x10000, 0, 0x1000, 0x10000}, {0x1000, 0x10000, 0, 0, 0x10000}, {0x1000, 0x10000, 0, 0x1000, 0},
        {0x1000, 0x10000, 0, 0x1000, 0x1000}, {0x1000, 0x10000, 0, 0x1000, 0x100000}, {0x1000, 0x10000, 0, 0x1000, 0x18000},
        {0x1000, 0x10000, 0, 0x2000, 0x10000}, {0x1000, 0x10000, 0, 0x1800, 0x10000}, {0x1234, 0x12345, 0, 0x1000, 0x10000},
        {0x1000, 0x11000, 0, 0x1000, 0x1000}, {0x1000, 0x10000, 0xFF, 0x1000, 0x10000}, {(SIZE_T)-0x2000, 0, 0, 0x1000, 0x10000},
        {0, (SIZE_T)-0x20000, 0, 0x1000, 0x10000},
    };
    for (size_t i = 0; i < ARRAYSIZE(asks); i++) {
        Stack s;
        memset(&s, 0x77, sizeof s);
        SEE("a stack", RtlCreateUserStack(asks[i].commit, asks[i].max, asks[i].zero, asks[i].page, asks[i].align, &s));
        printf(" for case %d", (int)i);
        if (raised || (ULONG_PTR)s.base == (ULONG_PTR)0x7777777777777777ULL) {
            printf("\n");
            continue;
        }
        MEMORY_BASIC_INFORMATION m;
        VirtualQuery(s.limit - 1, &m, sizeof m);
        printf(": %#x bytes, %#x above the limit, old %d %d, below the limit state %#lx, protection %#lx, %#x bytes\n", (int)(s.base - s.allocation),
               (int)(s.base - s.limit), !s.old_base, !s.old_limit, m.State, m.State == MEM_COMMIT ? m.Protect : 0, (int)m.RegionSize);
        LINE("it is freed", RtlFreeUserStack(s.allocation));
        LINE("it is freed again", RtlFreeUserStack(s.allocation));
    }
    LINE("a stack for a bad place", RtlCreateUserStack(0x1000, 0x10000, 0, 0x1000, 0x10000, no_page()));
}
static void stack_free_null(void) { GET(RtlFreeUserStack); NOTHING("no stack is freed", RtlFreeUserStack(NULL)); }

// ------------------------------------------------------- processes

typedef struct { ULONG Length; HANDLE Process, Thread; ULONG_PTR Id[2]; ULONG_PTR Image[8]; ULONG_PTR Rest[4]; } Made;
NT(LONG, RtlCreateUserProcess, void *, ULONG, void *, void *, void *, HANDLE, BOOLEAN, HANDLE, HANDLE, void *);
NT(LONG, RtlCreateUserProcessEx, void *, void *, BOOLEAN, void *, void *);
NT(LONG, RtlCreateProcessParametersEx, void **, void *, void *, void *, void *, void *, void *, void *, void *, void *, ULONG);
NT(LONG, RtlDosPathNameToNtPathName_U_WithStatus, const WCHAR *, void *, void *, void *);

static STRING16 image;
static void *parameters(const WCHAR *dos) {
    GET(RtlCreateProcessParametersEx); GET(RtlDosPathNameToNtPathName_U_WithStatus);
    STRING16 name;
    void *p = NULL;
    set(&name, dos);
    RtlDosPathNameToNtPathName_U_WithStatus(dos, &image, NULL, NULL);
    RtlCreateProcessParametersEx(&p, &name, NULL, NULL, &name, NULL, NULL, NULL, NULL, NULL, 1);
    return p;
}
static void process_made(const char *what, LONG s, Made *m) {
    printf("observe %s: %#lx, length %lu, process %d, thread %d, ids %d\n", what, s, m->Length, !!m->Process, !!m->Thread, m->Id[0] && m->Id[1]);
    if (m->Process) TerminateProcess(m->Process, 0);
    fflush(stdout);
}
static void processes(void) {
    GET(RtlCreateUserProcess); GET(RtlCreateUserProcessEx);
    WCHAR own[MAX_PATH];
    GetModuleFileNameW(NULL, own, MAX_PATH);
    // What is made ends with this process.
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits = {.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};
    HANDLE job = CreateJobObjectA(NULL, NULL);
    SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits, sizeof limits);
    if (!AssignProcessToJobObject(job, GetCurrentProcess())) return;
    void *p = parameters(own);
    for (ULONG length = 0; length < 3; length++) {
        Made m = {.Length = length ? length == 1 ? 4 : 0x68 : 0};
        LONG s = 0;
        GUARD(s = RtlCreateUserProcess(&image, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, &m));
        printf("observe a process from a length of case %lu raises %#lx\n", length, raised);
        process_made("it", s, &m);
    }
    for (int version = 0; version < 4; version++) {
        struct { USHORT Version, Node; void *Rest[6]; } e = {.Version = (USHORT)version};
        Made m = {0};
        LONG s = 0;
        GUARD(s = RtlCreateUserProcessEx(&image, p, FALSE, version == 3 ? NULL : &e, &m));
        printf("observe a process from extended parameters of case %d raises %#lx\n", version, raised);
        process_made("it", s, &m);
    }
    Made m = {0};
    LINE("a process without an image", RtlCreateUserProcess(NULL, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, &m));
    LINE("a process without parameters", RtlCreateUserProcess(&image, 0, NULL, NULL, NULL, NULL, FALSE, NULL, NULL, &m));
    LINE("a process for a bad place", RtlCreateUserProcess(&image, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, no_page()));
    p = parameters(L"C:\\m11-not-there.exe");
    LINE("a process of no file", RtlCreateUserProcess(&image, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, &m));
    p = parameters(L"C:\\Windows\\win.ini");
    LINE("a process of a text", RtlCreateUserProcess(&image, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, &m));
}

// ------------------------------------------------------- event tracing

NT(ULONG, EtwEventRegister, void *, void *, void *, void *);
NT(ULONG, EtwEventUnregister, ULONGLONG);
NT(ULONG, EtwEventWrite, ULONGLONG, void *, ULONG, void *);
NT(ULONG, EtwEventWriteString, ULONGLONG, UCHAR, ULONGLONG, void *);
NT(ULONG, EtwEventSetInformation, ULONGLONG, ULONG, void *, ULONG);
NT(ULONG, EtwEventActivityIdControl, ULONG, void *);
NT(BOOLEAN, EtwEventEnabled, ULONGLONG, void *);

static void tracing(void) {
    GET(EtwEventRegister); GET(EtwEventUnregister); GET(EtwEventWrite); GET(EtwEventWriteString); GET(EtwEventSetInformation); GET(EtwEventEnabled);
    GUID provider = {0x6d31317d, 0x1427, 0x4d31, {1, 2, 3, 4, 5, 6, 7, 8}};
    ULONGLONG h = 77, again = 77;
    LINE("a provider for NULL", EtwEventRegister(&provider, NULL, NULL, NULL));
    LINE("no provider", EtwEventRegister(NULL, NULL, NULL, &h));
    printf("observe its place is as it was: %d\n", h == 77);
    LINE("a provider for a bad place", EtwEventRegister(&provider, NULL, NULL, no_page()));
    LINE("a provider at a bad place", EtwEventRegister(no_page(), NULL, NULL, &h));
    LINE("a provider", EtwEventRegister(&provider, NULL, NULL, &h));
    LINE("the same again", EtwEventRegister(&provider, NULL, NULL, &again));
    printf("observe it is another handle: %d\n", h != again);
    struct { USHORT id; UCHAR v, c, l, o; USHORT t; ULONGLONG k; } d = {1, 0, 0, 4, 0, 0, 1};
    LINE("a write", EtwEventWrite(h, &d, 0, NULL));
    LINE("a write without a descriptor", EtwEventWrite(h, NULL, 0, NULL));
    LINE("a write with a bad descriptor", EtwEventWrite(h, no_page(), 0, NULL));
    LINE("a write with 1 datum that is none", EtwEventWrite(h, &d, 1, NULL));
    LINE("a write with 1000 data that are none", EtwEventWrite(h, &d, 1000, NULL));
    LINE("a write of no string", EtwEventWriteString(h, 4, 1, NULL));
    LINE("a write of a bad string", EtwEventWriteString(h, 4, 1, no_page()));
    LINE("a write to 0", EtwEventWrite(0, &d, 0, NULL));
    LINE("a write to 77", EtwEventWrite(77, &d, 0, NULL));
    LINE("is it enabled", EtwEventEnabled(h, &d));
    LINE("is 0 enabled", EtwEventEnabled(0, &d));
    static BYTE info[32];
    for (ULONG c = 0; c < 8; c++)
        for (ULONG len = 0; len < 9; len += 4) {
            memset(info, 0, sizeof info);
            SEE("information", EtwEventSetInformation(h, c, info, len));
            printf(" of class %lu, %lu bytes\n", c, len);
        }
    static const struct { ULONG len; BYTE b[40]; } traits[] = {
        {0, {0}}, {1, {1}}, {2, {2, 0}}, {3, {3, 0, 0}}, {4, {4, 0, 'a', 0}}, {4, {4, 0, 'a', 'b'}}, {4, {3, 0, 'a', 0}}, {4, {5, 0, 'a', 0}},
        {7, {7, 0, 'a', 0, 3, 0, 1}}, {7, {7, 0, 'a', 0, 3, 0, 2}}, {7, {7, 0, 'a', 0, 3, 0, 9}}, {7, {7, 0, 'a', 0, 4, 0, 9}}, {7, {7, 0, 'a', 0, 2, 0, 9}},
        {7, {7, 0, 'a', 0, 0, 0, 9}}, {8, {8, 0, 'a', 0, 3, 0, 9, 0}}, {23, {23, 0, 'a', 0, 19, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16}},
        {6, {6, 0, 'a', 0, 2, 0}}, {5, {5, 0, 0xFF, 0xFE, 0}},
    };
    for (size_t i = 0; i < ARRAYSIZE(traits); i++) {
        ULONGLONG t = 0;
        EtwEventRegister(&provider, NULL, NULL, &t);
        SEE("traits", EtwEventSetInformation(t, 2, (void *)traits[i].b, traits[i].len));
        printf(" of case %d\n", (int)i);
        if (i == 4) LINE("traits set again", EtwEventSetInformation(t, 2, (void *)traits[i].b, traits[i].len));
        EtwEventUnregister(t);
    }
    LINE("traits that are none", EtwEventSetInformation(h, 2, NULL, 4));
    LINE("traits at a bad place", EtwEventSetInformation(h, 2, no_page(), 4));
    LINE("information of no provider", EtwEventSetInformation(0, 2, info, 4));
    LINE("its end", EtwEventUnregister(h));
    LINE("its end again", EtwEventUnregister(h));
    LINE("a write after it", EtwEventWrite(h, &d, 0, NULL));
    LINE("the end of 0", EtwEventUnregister(0));
    int n = 0;
    ULONG last = 0;
    static ULONGLONG many[5000];
    while (n < 5000 && !(last = EtwEventRegister(&provider, NULL, NULL, &many[n]))) n++;
    printf("observe one more is refused after %d: %#lx\n", n, last);
}
static void activities(void) {
    GET(EtwEventActivityIdControl);
    BYTE id[16], zero[16] = {0};
    for (ULONG code = 0; code < 8; code++) {
        memset(id, 0x55, 16);
        SEE("an activity", EtwEventActivityIdControl(code, id));
        BYTE was[16], b[16];
        memcpy(was, id, 16), EtwEventActivityIdControl(1, b);
        printf(" of code %lu: %s, the thread's %s\n", code, !memcmp(was, zero, 16) ? "0" : was[0] == 0x55 && was[15] == 0x55 ? "as it was" : "another",
               !memcmp(b, zero, 16) ? "0" : b[0] == 0x55 && b[15] == 0x55 ? "is this one" : "another");
    }
    LINE("an activity at NULL", EtwEventActivityIdControl(1, NULL));
    LINE("an activity at a bad place", EtwEventActivityIdControl(1, no_page()));
    LINE("an activity set from a bad place", EtwEventActivityIdControl(2, no_page()));
}

// ------------------------------------------------------- debug texts

static LONG CALLBACK texts(EXCEPTION_POINTERS *e) {
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (r->ExceptionCode != 0x40010006 && r->ExceptionCode != 0x80000003) return EXCEPTION_CONTINUE_SEARCH;
    printf("observe exception %#lx, flags %#lx, %lu parameters", r->ExceptionCode, r->ExceptionFlags, r->NumberParameters);
    if (r->ExceptionCode == 0x40010006) {
        const char *t = (const char *)r->ExceptionInformation[1];
        printf(", length %d, \"%.24s\", ends in %#x %#x", (int)r->ExceptionInformation[0], t, t[r->ExceptionInformation[0] - 2], t[r->ExceptionInformation[0] - 1]);
    }
    printf("\n");
    fflush(stdout);
    if (r->ExceptionCode == 0x80000003) return EXCEPTION_CONTINUE_SEARCH;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void debug_texts(void) {
    ULONG(CDECL *DbgPrint)(const char *, ...) = (void *)nt("DbgPrint");
    ULONG(CDECL *DbgPrintEx)(ULONG, ULONG, const char *, ...) = (void *)nt("DbgPrintEx");
    ULONG(CDECL *DbgPrintReturnControlC)(const char *, ...) = (void *)nt("DbgPrintReturnControlC");
    AddVectoredExceptionHandler(1, texts);
    static char longer[600];
    memset(longer, 'x', 599);
    BYTE *being = (BYTE *)((void *(NTAPI *)(void))nt("RtlGetCurrentPeb"))() + 2;
    for (int debugged = 0; debugged < 2; debugged++) {
        *being = (BYTE)debugged;
        printf("observe BeingDebugged %d\n", debugged);
        LINE("DbgPrint", DbgPrint("a%d", 1));
        LINE("DbgPrintReturnControlC", DbgPrintReturnControlC("b%d", 1));
        LINE("DbgPrintEx, component 0, level 0", DbgPrintEx(0, 0, "c%d", 1));
        LINE("DbgPrintEx, component 101, level 0", DbgPrintEx(101, 0, "d%d", 1));
        LINE("DbgPrintEx, component -1, level 9", DbgPrintEx((ULONG)-1, 9, "e%d", 1));
        LINE("DbgPrintEx, component 77777", DbgPrintEx(77777, 0, "f%d", 1));
        LINE("DbgPrintEx, 511 characters", DbgPrintEx(101, 0, "%.511s", longer));
        LINE("DbgPrintEx, 510 characters", DbgPrintEx(101, 0, "%.510s", longer));
        LINE("DbgPrintEx, 599 characters", DbgPrintEx(101, 0, "%s", longer));
        LINE("DbgPrintEx, no characters", DbgPrintEx(101, 0, "%s", ""));
        LINE("DbgPrintEx, a NULL string", DbgPrintEx(101, 0, "%s", (char *)NULL));
        LINE("DbgPrintEx, no format", DbgPrintEx(101, 0, NULL));
        LINE("DbgPrint, no format", DbgPrint(NULL));
        LINE("DbgPrintEx, a bad format", DbgPrintEx(101, 0, no_page()));
    }
    *being = 0;
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"pool-null", pool_null, FALSE}, {"post-null", post_null, FALSE}, {"wait-null", wait_null, FALSE},
        {"release-null", release_null, FALSE}, {"pool-release-null", pool_release_null, FALSE},
        {"pool-max-null", pool_max_null, FALSE}, {"pool-min-null", pool_min_null, FALSE}, {"pool-stack-null", pool_stack_null, FALSE},
        {"timer-null", timer_null, FALSE}, {"wait-set-null", wait_set_null, FALSE},
        {"pool-numbers", pool_numbers, FALSE}, {"pool-max-raised", pool_max_raised, FALSE}, {"environments", environments, FALSE},
        {"pool-closed", pool_closed, FALSE}, {"bad-place", bad_place, FALSE}, {"instances", instances, FALSE}, {"timers", timers, FALSE},
        {"waits", waits, FALSE}, {"wait-closed-handle", wait_closed_handle, FALSE}, {"wait-not-waitable", wait_not_waitable, FALSE},
        {"timer-deleted-twice", timer_deleted_twice, FALSE}, {"timer-arguments", timer_arguments, FALSE},
        {"wait-arguments", wait_arguments, FALSE}, {"wait-no-object", wait_no_object, FALSE}, {"no-work-item", no_work_item, FALSE},
        {"threads", threads, FALSE}, {"thread-without-start", thread_without_start, FALSE}, {"delay", delay, FALSE}, {"delay-null", delay_null, FALSE},
        {"stacks", stacks, FALSE}, {"stack-free-null", stack_free_null, FALSE}, {"processes", processes, FALSE},
        {"tracing", tracing, FALSE}, {"activities", activities, FALSE}, {"debug-texts", debug_texts, FALSE},
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
