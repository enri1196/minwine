// level: crt
// cflags: -fms-extensions
//
// M11, D1427: what native run A31 (m11_ntdll_threads_probe) left open about ntdll's
// thread pool, timer queues, registered waits, event tracing, threads and processes. Each
// part that may stand for ever or keep a lock is alone in its process. Prints answers, no
// addresses, ids or paths of the machine.
#include "m11_ntdll_parts.h"

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
#define GET(name) name##_t name = (name##_t)nt(#name)

/// What a call answers, or raises.
#define SEE(what, call)                                              \
    do {                                                             \
        volatile ULONG r_ = 0;                                       \
        CAUGHT(r_ = (ULONG)(call));                                  \
        DWORD was_ = raised;                                         \
        if (was_) printf("observe %s: raises %#lx\n", what, was_);   \
        else printf("observe %s: %#lx\n", what, r_);                 \
        fflush(stdout);                                              \
    } while (0)
#define NOTHING(what, call) SEE(what, ((call), 0))
#define TELL(...) (printf("observe " __VA_ARGS__), printf("\n"), fflush(stdout))

static volatile LONG count;
static HANDLE go, came;

static void CALLBACK counted(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)p, (void)w, InterlockedIncrement(&count); }
static void CALLBACK simple(PTP_CALLBACK_INSTANCE i, void *p) { (void)i, (void)p, InterlockedIncrement(&count); }
static void CALLBACK timed(PTP_CALLBACK_INSTANCE i, void *p, PTP_TIMER t) { (void)i, (void)p, (void)t, InterlockedIncrement(&count); }
static void CALLBACK waited(PTP_CALLBACK_INSTANCE i, void *p, PTP_WAIT w, TP_WAIT_RESULT r) { (void)i, (void)p, (void)w, (void)r, InterlockedIncrement(&count); }
static void CALLBACK ticks(void *p, BOOLEAN fired) { (void)p, (void)fired, InterlockedIncrement(&count); }

// ------------------------------------------------------- NULL for the others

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
NT(ULONG, TpIsTimerSet, void *);
NT(LONG, TpSetPoolThreadBasePriority, void *, LONG);
NT(LONG, TpSetPoolStackInformation, void *, void *);
NT(LONG, TpQueryPoolStackInformation, void *, void *);
NT(LONG, TpAllocIoCompletion, void *, HANDLE, void *, void *, void *);
NT(LONG, TpAllocWait, void *, void *, void *, void *);
NT(LONG, TpAllocTimer, void *, void *, void *, void *);

static void nulls(void) {
    GET(TpReleaseTimer); GET(TpReleaseWait); GET(TpReleaseIoCompletion); GET(TpReleaseCleanupGroup); GET(TpReleaseCleanupGroupMembers);
    GET(TpWaitForTimer); GET(TpWaitForWait); GET(TpWaitForIoCompletion); GET(TpStartAsyncIoOperation); GET(TpCancelAsyncIoOperation);
    GET(TpIsTimerSet); GET(TpSetPoolThreadBasePriority); GET(TpSetPoolStackInformation); GET(TpQueryPoolStackInformation);
    GET(TpAllocIoCompletion); GET(TpAllocWait); GET(TpAllocTimer);
    void *pool = CreateThreadpool(NULL), *o = NULL;
    SIZE_T sizes[2] = {0x10000, 0x1000};
    NOTHING("NULL, TpReleaseTimer", TpReleaseTimer(NULL));
    NOTHING("NULL, TpReleaseWait", TpReleaseWait(NULL));
    NOTHING("NULL, TpReleaseIoCompletion", TpReleaseIoCompletion(NULL));
    NOTHING("NULL, TpReleaseCleanupGroup", TpReleaseCleanupGroup(NULL));
    NOTHING("NULL, TpReleaseCleanupGroupMembers", TpReleaseCleanupGroupMembers(NULL, FALSE, NULL));
    NOTHING("NULL, TpWaitForTimer", TpWaitForTimer(NULL, FALSE));
    NOTHING("NULL, TpWaitForWait", TpWaitForWait(NULL, FALSE));
    NOTHING("NULL, TpWaitForIoCompletion", TpWaitForIoCompletion(NULL, FALSE));
    NOTHING("NULL, TpStartAsyncIoOperation", TpStartAsyncIoOperation(NULL));
    NOTHING("NULL, TpCancelAsyncIoOperation", TpCancelAsyncIoOperation(NULL));
    SEE("NULL, TpIsTimerSet", TpIsTimerSet(NULL));
    SEE("NULL, TpSetPoolThreadBasePriority", TpSetPoolThreadBasePriority(NULL, 0));
    SEE("no pool, TpSetPoolStackInformation", TpSetPoolStackInformation(NULL, sizes));
    SEE("no sizes, TpSetPoolStackInformation", TpSetPoolStackInformation(pool, NULL));
    SEE("no pool, TpQueryPoolStackInformation", TpQueryPoolStackInformation(NULL, sizes));
    SEE("no place, TpQueryPoolStackInformation", TpQueryPoolStackInformation(pool, NULL));
    SEE("no place, TpAllocIoCompletion", TpAllocIoCompletion(NULL, event(TRUE), counted, NULL, NULL));
    SEE("no callback, TpAllocIoCompletion", TpAllocIoCompletion(&o, event(TRUE), NULL, NULL, NULL));
    SEE("no place, TpAllocWait", TpAllocWait(NULL, waited, NULL, NULL));
    SEE("no place, TpAllocTimer", TpAllocTimer(NULL, timed, NULL, NULL));
}

// ------------------------------------------------------- callback instances

static void once(PTP_WORK_CALLBACK f, void *p, PTP_CALLBACK_ENVIRON e) {
    PTP_WORK w = CreateThreadpoolWork(f, p, e);
    SubmitThreadpoolWork(w);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    Sleep(300);
}
static void CALLBACK long_run(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w; SEE("CallbackMayRunLong", CallbackMayRunLong(i)); }
static void CALLBACK long_twice(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w; SEE("CallbackMayRunLong", CallbackMayRunLong(i)); SEE("CallbackMayRunLong again", CallbackMayRunLong(i)); }
static void run_long(void) {
    TP_CALLBACK_ENVIRON e;
    for (int max = 1; max < 3; max++) {
        InitializeThreadpoolEnvironment(&e);
        PTP_POOL pool = CreateThreadpool(NULL);
        SetThreadpoolCallbackPool(&e, pool), SetThreadpoolThreadMaximum(pool, max);
        TELL("a pool with a maximum of %d", max);
        once(long_run, NULL, &e);
    }
}
static void run_long_twice(void) { once(long_twice, NULL, NULL); }

static void CALLBACK two_events(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)w;
    HANDLE *h = p;
    NOTHING("SetEventWhenCallbackReturns", SetEventWhenCallbackReturns(i, h[0]));
    NOTHING("SetEventWhenCallbackReturns again", SetEventWhenCallbackReturns(i, h[1]));
}
static void event_twice(void) {
    HANDLE h[2] = {event(TRUE), event(TRUE)};
    once(two_events, h, NULL);
    TELL("two events: set %d, %d", ends(h[0], 0), ends(h[1], 0));
}
static void CALLBACK two_semaphores(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)w;
    HANDLE *h = p;
    NOTHING("ReleaseSemaphoreWhenCallbackReturns", ReleaseSemaphoreWhenCallbackReturns(i, h[0], 1));
    NOTHING("ReleaseSemaphoreWhenCallbackReturns again", ReleaseSemaphoreWhenCallbackReturns(i, h[1], 1));
}
static void semaphore_twice(void) {
    HANDLE h[2] = {CreateSemaphoreA(NULL, 0, 9, NULL), CreateSemaphoreA(NULL, 0, 9, NULL)};
    once(two_semaphores, h, NULL);
    TELL("two semaphores: released %d, %d", ends(h[0], 0), ends(h[1], 0));
}
static void CALLBACK late(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    NOTHING("DisassociateCurrentThreadFromCallback", DisassociateCurrentThreadFromCallback(i));
    Sleep(300), InterlockedIncrement(&count);
}
static void disassociated(void) {
    PTP_WORK w = CreateThreadpoolWork(late, NULL, NULL);
    SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
    TELL("a callback that left its object: %ld done when the wait ends", count);
}
static void CALLBACK late_twice(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    NOTHING("DisassociateCurrentThreadFromCallback", DisassociateCurrentThreadFromCallback(i));
    NOTHING("DisassociateCurrentThreadFromCallback again", DisassociateCurrentThreadFromCallback(i));
}
static void disassociated_twice(void) { once(late_twice, NULL, NULL); }

// ------------------------------------------------------- objects that a wait is asked for

NT(ULONG, TpSetWaitEx, void *, HANDLE, LARGE_INTEGER *, void *);
NT(LONG, NtOpenDirectoryObject, HANDLE *, ULONG, void *);
NT(LONG, NtOpenSymbolicLinkObject, HANDLE *, ULONG, void *);
NT(LONG, NtCreateKeyedEvent, HANDLE *, ULONG, void *, ULONG);
typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { ULONG Length; HANDLE Root; STRING16 *Name; ULONG Attributes; void *Security, *Quality; } ATTRIBUTES;

static HANDLE named(const char *open, WCHAR *name) {
    LONG(NTAPI *f)(HANDLE *, ULONG, void *) = (void *)nt(open);
    STRING16 s = {(USHORT)(2 * wcslen(name)), (USHORT)(2 * wcslen(name)), name};
    ATTRIBUTES a = {sizeof a, NULL, &s, 0x40, NULL, NULL};
    HANDLE h = NULL;
    LONG status = f(&h, 1, &a);
    if (status) TELL("%s answers %#lx", open, status);
    return h;
}
static void one_wait(const char *what, HANDLE h) {
    GET(TpSetWaitEx);
    if (!h) return (void)TELL("there is no %s", what);
    SEE(what, TpSetWaitEx(CreateThreadpoolWait(waited, NULL, NULL), h, NULL, NULL));
    Sleep(200);
    TELL("%ld callbacks", count);
}
#define WAIT_FOR(name, what, h) static void name(void) { one_wait(what, h); }
static HANDLE token(void) { HANDLE h = NULL; OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &h); return h; }
static HANDLE keyed(void) { GET(NtCreateKeyedEvent); HANDLE h = NULL; NtCreateKeyedEvent(&h, 3, NULL, 0); return h; }
static HANDLE file(void) { char path[MAX_PATH]; GetModuleFileNameA(NULL, path, MAX_PATH); return CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL); }
WAIT_FOR(wait_section, "a wait for a section", CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL))
WAIT_FOR(wait_token, "a wait for a token", token())
WAIT_FOR(wait_directory, "a wait for an object directory", named("NtOpenDirectoryObject", L"\\"))
WAIT_FOR(wait_link, "a wait for a symbolic link", named("NtOpenSymbolicLinkObject", L"\\SystemRoot"))
WAIT_FOR(wait_port, "a wait for a completion port", CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0))
WAIT_FOR(wait_job, "a wait for a job", CreateJobObjectA(NULL, NULL))
WAIT_FOR(wait_file, "a wait for a file", file())
WAIT_FOR(wait_semaphore, "a wait for a semaphore", CreateSemaphoreA(NULL, 0, 1, NULL))
WAIT_FOR(wait_timer, "a wait for a timer", CreateWaitableTimerA(NULL, TRUE, NULL))
WAIT_FOR(wait_keyed, "a wait for a keyed event", keyed())
WAIT_FOR(wait_process, "a wait for this process", GetCurrentProcess())
WAIT_FOR(wait_thread, "a wait for this thread", GetCurrentThread())
WAIT_FOR(wait_mutex, "a wait for a mutex", CreateMutexA(NULL, FALSE, NULL))
static void wait_bad_time(void) {
    GET(TpSetWaitEx);
    PTP_WAIT w = CreateThreadpoolWait(waited, NULL, NULL);
    SEE("a wait with a bad time", TpSetWaitEx(w, event(TRUE), no_page(), NULL));
    SEE("the wait after it", TpSetWaitEx(w, event(TRUE), NULL, NULL));
}
/// An armed wait that is armed for a mutex: is it still armed for the first?
static void wait_kept(void) {
    GET(TpSetWaitEx);
    PTP_WAIT w = CreateThreadpoolWait(waited, NULL, NULL);
    HANDLE first = event(TRUE);
    TpSetWaitEx(w, first, NULL, NULL);
    SEE("an armed wait for a mutex", TpSetWaitEx(w, CreateMutexA(NULL, FALSE, NULL), NULL, NULL));
    SetEvent(first), Sleep(200);
    TELL("the object before it: %ld callbacks", count);
}

// ------------------------------------------------------- a pool that is closed

static TP_CALLBACK_ENVIRON closed;
static PTP_WORK keeps;
/// An environment whose pool is closed; an object keeps the pool.
static void close_pool(void) {
    InitializeThreadpoolEnvironment(&closed);
    PTP_POOL pool = CreateThreadpool(NULL);
    SetThreadpoolCallbackPool(&closed, pool);
    keeps = CreateThreadpoolWork(counted, NULL, &closed);
    SubmitThreadpoolWork(keeps), WaitForThreadpoolWorkCallbacks(keeps, FALSE);
    count = 0;
}
static DWORD WINAPI waits_work(void *cancel) { WaitForThreadpoolWorkCallbacks(keeps, cancel != NULL); return 0; }
static void closed_work(BOOL cancel) {
    close_pool(), CloseThreadpool(closed.Pool);
    SubmitThreadpoolWork(keeps);
    HANDLE t = start(waits_work, cancel ? &closed : NULL);
    TELL("work posted after the close, waited for %s: the wait ends %d, %ld callbacks", cancel ? "with cancel" : "without cancel", ends(t, 3000), count);
}
static void closed_wait(void) { closed_work(FALSE); }
static void closed_cancel(void) { closed_work(TRUE); }
static void closed_simple(void) {
    close_pool(), CloseThreadpool(closed.Pool);
    BOOL ok = TRUE;
    CAUGHT(ok = TrySubmitThreadpoolCallback(simple, NULL, &closed));
    TELL("a simple callback for a closed pool: %d, raises %#lx", ok, raised);
    Sleep(500), TELL("%ld callbacks", count);
}
static PTP_TIMER timer_;
static PTP_WAIT wait_;
static DWORD WINAPI waits_timer(void *p) { (void)p, WaitForThreadpoolTimerCallbacks(timer_, FALSE); return 0; }
static DWORD WINAPI waits_wait(void *p) { (void)p, WaitForThreadpoolWaitCallbacks(wait_, FALSE); return 0; }
static void closed_timer(void) {
    close_pool();
    timer_ = CreateThreadpoolTimer(timed, NULL, &closed);
    CloseThreadpool(closed.Pool);
    LONGLONG soon = -10000;
    SetThreadpoolTimer(timer_, (FILETIME *)&soon, 0, 0);
    Sleep(500);
    TELL("a timer set after the close: %ld callbacks", count);
    TELL("a wait for it ends %d", ends(start(waits_timer, NULL), 3000));
}
static void closed_armed(void) {
    close_pool();
    wait_ = CreateThreadpoolWait(waited, NULL, &closed);
    CloseThreadpool(closed.Pool);
    HANDLE h = event(FALSE);
    SetEvent(h), SetThreadpoolWait(wait_, h, NULL);
    Sleep(500);
    TELL("a wait armed after the close: %ld callbacks, its event is still set %d", count, ends(h, 0));
    TELL("a wait for it ends %d", ends(start(waits_wait, NULL), 3000));
}
static void closed_new(void) {
    close_pool(), CloseThreadpool(closed.Pool);
    PTP_WORK w = NULL;
    CAUGHT(w = CreateThreadpoolWork(counted, NULL, &closed));
    TELL("new work for a closed pool: made %d, raises %#lx", !!w, raised);
}

// ------------------------------------------------------- priorities

static void CALLBACK priority(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)w, *(volatile LONG *)p = GetThreadPriority(GetCurrentThread()); }
static void priorities(void) {
    GET(TpSetPoolThreadBasePriority);
    TP_CALLBACK_ENVIRON e;
    static const LONG values[] = {0, 1, 2, -1, 15, -15, 3, 1000, 0};
    volatile LONG is = 77;
    InitializeThreadpoolEnvironment(&e);
    PTP_POOL pool = CreateThreadpool(NULL);
    SetThreadpoolCallbackPool(&e, pool), SetThreadpoolThreadMaximum(pool, 1);
    PTP_WORK w = CreateThreadpoolWork(priority, (void *)&is, &e);
    for (size_t i = 0; i < ARRAYSIZE(values); i++) {
        LONG status = TpSetPoolThreadBasePriority(pool, values[i]);
        SubmitThreadpoolWork(w), WaitForThreadpoolWorkCallbacks(w, FALSE);
        TELL("a base priority of %ld: %#lx, the thread that was there runs at %ld", values[i], status, is);
    }
    for (size_t i = 0; i < ARRAYSIZE(values); i++) {
        InitializeThreadpoolEnvironment(&e);
        SetThreadpoolCallbackPool(&e, CreateThreadpool(NULL));
        TpSetPoolThreadBasePriority(e.Pool, values[i]);
        once(priority, (void *)&is, &e);
        TELL("a new pool's base priority of %ld: its thread runs at %ld", values[i], is);
    }
}

// ------------------------------------------------------- timer queues and registered waits

NT(LONG, RtlDeleteTimer, HANDLE, HANDLE, HANDLE);
NT(LONG, RtlUpdateTimer, HANDLE, HANDLE, ULONG, ULONG);
NT(LONG, RtlDeleteTimerQueueEx, HANDLE, HANDLE);
NT(LONG, RtlRegisterWait, void *, HANDLE, void *, void *, ULONG, ULONG);
NT(LONG, RtlDeregisterWaitEx, HANDLE, HANDLE);

static HANDLE queue, timer, registered;
static BOOL updates;
static void CALLBACK deletes(void *p, BOOLEAN fired) {
    (void)p, (void)fired;
    GET(RtlDeleteTimer); GET(RtlUpdateTimer);
    SetEvent(came), WaitForSingleObject(go, 5000), Sleep(200);
    if (updates) SEE("by its callback, updated", RtlUpdateTimer(queue, timer, 0, 0));
    else SEE("by its callback, deleted", RtlDeleteTimer(queue, timer, NULL));
}
static DWORD WINAPI deletes_queue(void *how) { GET(RtlDeleteTimerQueueEx); return RtlDeleteTimerQueueEx(queue, how); }
static DWORD WINAPI deletes_timer(void *how) { GET(RtlDeleteTimer); return RtlDeleteTimer(queue, timer, how); }
static void twice(LPTHREAD_START_ROUTINE first, void *how, BOOL update) {
    go = event(TRUE), came = event(TRUE), queue = CreateTimerQueue(), updates = update;
    CreateTimerQueueTimer(&timer, queue, deletes, NULL, 0, 0, 0);
    ends(came, 5000), Sleep(100);
    HANDLE t = start(first, how);
    DWORD code = 77;
    Sleep(200), SetEvent(go);
    BOOL done = ends(t, 5000);
    GetExitCodeThread(t, &code);
    TELL("the first deletion ends %d, with %#lx", done, code);
    Sleep(700);
}
static void queue_wait_twice(void) { twice(deletes_queue, INVALID_HANDLE_VALUE, FALSE); }
static void queue_null_twice(void) { twice(deletes_queue, NULL, FALSE); }
static void timer_wait_twice(void) { twice(deletes_timer, INVALID_HANDLE_VALUE, FALSE); }
static void timer_null_twice(void) { twice(deletes_timer, NULL, FALSE); }
static void queue_updated(void) { twice(deletes_queue, INVALID_HANDLE_VALUE, TRUE); }
static void timer_updated(void) { twice(deletes_timer, NULL, TRUE); }
static void timer_no_callback(void) {
    HANDLE t;
    TELL("a timer without a callback: %d", CreateTimerQueueTimer(&t, NULL, NULL, NULL, 10, 0, 0));
    Sleep(500), TELL("the process goes on");
}

static void CALLBACK unregisters(void *p, BOOLEAN timeout) {
    (void)p, (void)timeout;
    GET(RtlDeregisterWaitEx);
    SetEvent(came), WaitForSingleObject(go, 5000), Sleep(200);
    SEE("by its callback, deregistered", RtlDeregisterWaitEx(registered, NULL));
}
static DWORD WINAPI deregisters(void *how) { GET(RtlDeregisterWaitEx); return RtlDeregisterWaitEx(registered, how); }
static void deregistered(void *how) {
    go = event(TRUE), came = event(TRUE);
    HANDLE h = event(FALSE);
    RegisterWaitForSingleObject(&registered, h, unregisters, NULL, INFINITE, WT_EXECUTEONLYONCE);
    SetEvent(h), ends(came, 5000), Sleep(100);
    HANDLE t = start(deregisters, how);
    DWORD code = 77;
    Sleep(200), SetEvent(go);
    BOOL done = ends(t, 5000);
    GetExitCodeThread(t, &code);
    TELL("the first deregistration ends %d, with %#lx", done, code);
    Sleep(700);
}
static void deregistered_wait(void) { deregistered(INVALID_HANDLE_VALUE); }
static void deregistered_null(void) { deregistered(NULL); }

static void register_one(const char *what, HANDLE h, void *f) {
    GET(RtlRegisterWait);
    HANDLE r = (HANDLE)77;
    SEE(what, RtlRegisterWait(&r, h, f, NULL, INFINITE, 0));
    TELL("its place is %s", r == (HANDLE)77 ? "as it was" : r ? "set" : "NULL");
    Sleep(200), TELL("%ld callbacks", count);
}
static void register_mutex(void) { register_one("a registration for a mutex", CreateMutexA(NULL, FALSE, NULL), ticks); }
static void register_closed(void) {
    HANDLE h;
    GET(RtlRegisterWait);
    RtlRegisterWait(&h, event(TRUE), ticks, NULL, INFINITE, 0), Sleep(100);
    h = event(TRUE), CloseHandle(h);
    register_one("a registration for a closed handle", h, ticks);
}
static void register_nothing(void) { GET(RtlRegisterWait); SEE("a registration of nothing for NULL", RtlRegisterWait(NULL, NULL, NULL, NULL, 0, 0)); }

// ------------------------------------------------------- threads, processes, event tracing

NT(LONG, RtlCreateUserThread, HANDLE, void *, BOOLEAN, ULONG, SIZE_T, SIZE_T, void *, void *, void *, void *);
NT(LONG, RtlCreateUserProcess, void *, ULONG, void *, void *, void *, HANDLE, BOOLEAN, HANDLE, HANDLE, void *);
NT(LONG, RtlCreateUserProcessEx, void *, void *, BOOLEAN, void *, void *);
static DWORD WINAPI returns(void *p) { (void)p; return 5; }
static void thread_places(void) {
    GET(RtlCreateUserThread);
    HANDLE me = GetCurrentProcess(), h = (HANDLE)77;
    ULONG_PTR id[4] = {77, 77, 77, 77};
    SEE("a thread with a bad place for its ids", RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, returns, NULL, &h, no_page()));
    TELL("its handle's place is %s", h == (HANDLE)77 ? "as it was" : "set");
    SEE("a thread with a bad place for its handle", RtlCreateUserThread(me, NULL, FALSE, 0, 0, 0, returns, NULL, no_page(), id));
    TELL("the place of its ids is %s", id[0] == 77 ? "as it was" : "set");
}
static void process_no_place(void) {
    GET(RtlCreateUserProcess); GET(RtlCreateUserProcessEx);
    USHORT extended[32] = {7};
    SEE("a process without anything", RtlCreateUserProcess(NULL, 0, NULL, NULL, NULL, NULL, FALSE, NULL, NULL, NULL));
    SEE("a process of another version without a place", RtlCreateUserProcessEx(NULL, NULL, FALSE, extended, NULL));
}

NT(ULONG, EtwEventRegister, void *, void *, void *, void *);
NT(ULONG, EtwEventUnregister, ULONGLONG);
NT(ULONG, EtwEventSetInformation, ULONGLONG, ULONG, void *, ULONG);
static void tracing(void) {
    GET(EtwEventRegister); GET(EtwEventUnregister); GET(EtwEventSetInformation);
    GUID provider = {0x6d31317d, 0x1427, 0x4d32, {1, 2, 3, 4, 5, 6, 7, 8}};
    BYTE good[] = {7, 0, 'a', 0, 3, 0, 1}, bad[] = {9, 0, 'a', 0, 3, 0, 1}, info[16] = {0};
    ULONGLONG h = 0;
    EtwEventRegister(&provider, NULL, NULL, &h);
    for (ULONG c = 0; c < 6; c++)
        for (ULONG n = 1; n < 4; n++) {
            printf("class %lu with %lu bytes: ", c, n);
            SEE("information", EtwEventSetInformation(h, c, info, n));
        }
    EtwEventUnregister(h);
    EtwEventRegister(&provider, NULL, NULL, &h);
    SEE("corrupt traits", EtwEventSetInformation(h, 2, bad, 7));
    SEE("traits at a bad place", EtwEventSetInformation(h, 2, no_page(), 7));
    SEE("good traits after them", EtwEventSetInformation(h, 2, good, 7));
    SEE("corrupt traits after those", EtwEventSetInformation(h, 2, bad, 7));
    SEE("traits at a bad place after those", EtwEventSetInformation(h, 2, no_page(), 7));
    EtwEventUnregister(h);
}

int main(int argc, char **argv) {
#define P(f) {#f, f, FALSE}
    static const Part parts[] = {
        P(nulls), P(run_long), P(run_long_twice), P(event_twice), P(semaphore_twice), P(disassociated), P(disassociated_twice),
        P(wait_section), P(wait_token), P(wait_directory), P(wait_link), P(wait_port), P(wait_job), P(wait_file), P(wait_semaphore),
        P(wait_timer), P(wait_keyed), P(wait_process), P(wait_thread), P(wait_mutex), P(wait_bad_time), P(wait_kept),
        P(closed_wait), P(closed_cancel), P(closed_simple), P(closed_timer), P(closed_armed), P(closed_new), P(priorities),
        P(queue_wait_twice), P(queue_null_twice), P(timer_wait_twice), P(timer_null_twice), P(queue_updated), P(timer_updated),
        P(timer_no_callback), P(deregistered_wait), P(deregistered_null), P(register_mutex), P(register_closed), P(register_nothing),
        P(thread_places), P(process_no_place), P(tracing),
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
