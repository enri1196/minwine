// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M6: the thread pool (ntdll's Tp*, kernelbase's *Threadpool*, D75). Work
// items, simple callbacks, a private pool limited to one thread, one-shot
// and periodic timers, waits (signaled and timed out), cleanup groups, the
// callback instance's actions and disassociation, QueueUserWorkItem and
// RegisterWaitForSingleObject. Only what is deterministic is printed.

#include "k32.h"

static volatile LONG count, running, most;
static HANDLE done, gate, sem;

static void enter(void) {
    LONG now = InterlockedIncrement(&running);
    LONG m;
    while ((m = most) < now && InterlockedCompareExchange(&most, now, m) != m)
        ;
}

static VOID CALLBACK work(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)i, (void)ctx, (void)w;
    enter();
    Sleep(1);
    InterlockedIncrement(&count);
    InterlockedDecrement(&running);
}

static VOID CALLBACK simple(PTP_CALLBACK_INSTANCE i, PVOID ctx) {
    InterlockedAdd(&count, (LONG)(ULONG_PTR)ctx);
    ReleaseSemaphoreWhenCallbackReturns(i, sem, 1);
}

static void work_items(void) {
    count = 0;
    PTP_WORK w = CreateThreadpoolWork(work, 0, 0);
    check("work", w != 0);
    for (int i = 0; i < 10; i++)
        SubmitThreadpoolWork(w);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    show("work done", count);
    CloseThreadpoolWork(w);

    count = 0;
    sem = CreateSemaphoreA(0, 0, 100, 0);
    for (int i = 1; i <= 5; i++)
        check("simple submit", TrySubmitThreadpoolCallback(simple, (PVOID)(ULONG_PTR)i, 0));
    for (int i = 0; i < 5; i++)
        WaitForSingleObject(sem, INFINITE);
    show("simple sum", count);
}

static void private_pool(void) {
    PTP_POOL pool = CreateThreadpool(0);
    check("pool", pool != 0);
    SetThreadpoolThreadMaximum(pool, 1);
    check("minimum", SetThreadpoolThreadMinimum(pool, 1));
    TP_CALLBACK_ENVIRON env;
    InitializeThreadpoolEnvironment(&env);
    SetThreadpoolCallbackPool(&env, pool);
    count = running = most = 0;
    PTP_WORK w = CreateThreadpoolWork(work, 0, &env);
    for (int i = 0; i < 8; i++)
        SubmitThreadpoolWork(w);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    show("private pool done", count);
    show("at most one at a time", most);
    CloseThreadpoolWork(w);
    TP_POOL_STACK_INFORMATION si = {0x40000, 0x10000}, got = {0, 0};
    check("stack info", SetThreadpoolStackInformation(pool, &si) && QueryThreadpoolStackInformation(pool, &got));
    check("stack info back", got.StackReserve == 0x40000 && got.StackCommit == 0x10000);
    DestroyThreadpoolEnvironment(&env);
    CloseThreadpool(pool);
}

static volatile LONG ticks;

static VOID CALLBACK timer_cb(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_TIMER t) {
    (void)i, (void)t;
    if (InterlockedIncrement(&ticks) == (LONG)(ULONG_PTR)ctx)
        SetEvent(done);
}

static void relative(FILETIME *ft, LONGLONG ms) {
    ULARGE_INTEGER u;
    u.QuadPart = (ULONGLONG)(-ms * 10000);
    ft->dwLowDateTime = u.LowPart;
    ft->dwHighDateTime = u.HighPart;
}

static void timers(void) {
    done = CreateEventA(0, FALSE, FALSE, 0);
    ticks = 0;
    PTP_TIMER t = CreateThreadpoolTimer(timer_cb, (PVOID)1, 0);
    FILETIME ft;
    relative(&ft, 20);
    check("not set yet", !IsThreadpoolTimerSet(t));
    SetThreadpoolTimer(t, &ft, 0, 0);
    check("set", IsThreadpoolTimerSet(t));
    show("one-shot fired", WaitForSingleObject(done, 5000));
    WaitForThreadpoolTimerCallbacks(t, FALSE);
    show("one-shot ticks", ticks);
    check("one-shot no longer set", !IsThreadpoolTimerSet(t));
    CloseThreadpoolTimer(t);

    ticks = 0;
    t = CreateThreadpoolTimer(timer_cb, (PVOID)3, 0);
    relative(&ft, 5);
    SetThreadpoolTimer(t, &ft, 10, 0);
    show("periodic third tick", WaitForSingleObject(done, 5000));
    check("periodic still set", IsThreadpoolTimerSet(t));
    SetThreadpoolTimer(t, 0, 0, 0);
    WaitForThreadpoolTimerCallbacks(t, TRUE);
    LONG after = ticks;
    Sleep(40);
    check("periodic stopped", ticks == after && after >= 3);
    CloseThreadpoolTimer(t);

    ticks = 0;
    t = CreateThreadpoolTimer(timer_cb, (PVOID)1, 0);
    relative(&ft, 1000);
    SetThreadpoolTimer(t, &ft, 0, 0);
    check("ex reports set", SetThreadpoolTimerEx(t, 0, 0, 0));
    Sleep(20);
    check("cancelled", !IsThreadpoolTimerSet(t) && ticks == 0);
    CloseThreadpoolTimer(t);
}

static volatile LONG wait_calls;
static volatile DWORD last_result;

static VOID CALLBACK wait_cb(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WAIT w, TP_WAIT_RESULT r) {
    (void)ctx, (void)w;
    last_result = r;
    InterlockedIncrement(&wait_calls);
    SetEventWhenCallbackReturns(i, done);
}

static void waits(void) {
    HANDLE ev = CreateEventA(0, TRUE, FALSE, 0);
    PTP_WAIT w = CreateThreadpoolWait(wait_cb, 0, 0);
    check("wait", w != 0);
    SetThreadpoolWait(w, ev, 0);
    Sleep(10);
    show("not yet", wait_calls);
    SetEvent(ev);
    show("signaled fired", WaitForSingleObject(done, 5000));
    show("result", last_result);
    Sleep(20);
    show("one shot", wait_calls);
    ResetEvent(ev);
    FILETIME ft;
    relative(&ft, 20);
    SetThreadpoolWait(w, ev, &ft);
    show("timeout fired", WaitForSingleObject(done, 5000));
    show("timeout result", last_result);
    SetThreadpoolWait(w, ev, 0);
    SetThreadpoolWait(w, 0, 0);
    SetEvent(ev);
    Sleep(20);
    WaitForThreadpoolWaitCallbacks(w, FALSE);
    show("after cancel", wait_calls);
    CloseThreadpoolWait(w);
    CloseHandle(ev);
}

static volatile LONG group_runs, finalized;

static VOID CALLBACK group_work(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)i, (void)ctx, (void)w;
    Sleep(2);
    InterlockedIncrement(&group_runs);
}

static VOID CALLBACK finalize(PTP_CALLBACK_INSTANCE i, PVOID ctx) {
    (void)i, (void)ctx;
    InterlockedIncrement(&finalized);
}

static void cleanup_groups(void) {
    PTP_CLEANUP_GROUP g = CreateThreadpoolCleanupGroup();
    check("group", g != 0);
    TP_CALLBACK_ENVIRON env;
    InitializeThreadpoolEnvironment(&env);
    SetThreadpoolCallbackCleanupGroup(&env, g, 0);
    env.FinalizationCallback = finalize;
    for (int i = 0; i < 3; i++) {
        PTP_WORK w = CreateThreadpoolWork(group_work, 0, &env);
        SubmitThreadpoolWork(w);
        SubmitThreadpoolWork(w);
    }
    CloseThreadpoolCleanupGroupMembers(g, FALSE, 0);
    show("group runs", group_runs);
    show("finalized", finalized);
    CloseThreadpoolCleanupGroup(g);
    DestroyThreadpoolEnvironment(&env);
}

static CRITICAL_SECTION cs;
static volatile LONG detached_done;

static VOID CALLBACK leaves_cs(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)ctx, (void)w;
    EnterCriticalSection(&cs);
    LeaveCriticalSectionWhenCallbackReturns(i, &cs);
}

static VOID CALLBACK detaches(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)ctx, (void)w;
    DisassociateCurrentThreadFromCallback(i);
    WaitForSingleObject(gate, INFINITE);
    detached_done = 1;
}

static HANDLE pool_mutex;
static volatile LONG may_run_long;
static HMODULE loaded;

static VOID CALLBACK releases_mutex(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)ctx, (void)w;
    WaitForSingleObject(pool_mutex, INFINITE);
    ReleaseMutexWhenCallbackReturns(i, pool_mutex);
    may_run_long = CallbackMayRunLong(i);
}

static VOID CALLBACK unloads(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WORK w) {
    (void)ctx, (void)w;
    loaded = LoadLibraryA("k32_tlsdyn.dll");
    FreeLibraryWhenCallbackReturns(i, loaded);
}

static void instances(void) {
    pool_mutex = CreateMutexA(0, FALSE, 0);
    PTP_WORK m = CreateThreadpoolWork(releases_mutex, 0, 0);
    SubmitThreadpoolWork(m);
    WaitForThreadpoolWorkCallbacks(m, FALSE);
    show("mutex released for us", WaitForSingleObject(pool_mutex, 0));
    ReleaseMutex(pool_mutex);
    show("may run long", may_run_long);
    CloseThreadpoolWork(m);
    m = CreateThreadpoolWork(unloads, 0, 0);
    SubmitThreadpoolWork(m);
    WaitForThreadpoolWorkCallbacks(m, FALSE);
    check("loaded in the callback", loaded != 0);
    check("unloaded after it", GetModuleHandleA("k32_tlsdyn.dll") == 0);
    CloseThreadpoolWork(m);

    InitializeCriticalSection(&cs);
    PTP_WORK w = CreateThreadpoolWork(leaves_cs, 0, 0);
    SubmitThreadpoolWork(w);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    check("left for us", TryEnterCriticalSection(&cs));
    LeaveCriticalSection(&cs);
    CloseThreadpoolWork(w);
    gate = CreateEventA(0, FALSE, FALSE, 0);
    w = CreateThreadpoolWork(detaches, 0, 0);
    SubmitThreadpoolWork(w);
    Sleep(20);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    show("not waited for", detached_done);
    SetEvent(gate);
    while (!detached_done)
        Sleep(1);
    show("finished later", detached_done);
    CloseThreadpoolWork(w);
}

static DWORD WINAPI queued(LPVOID p) {
    InterlockedAdd(&count, (LONG)(ULONG_PTR)p);
    SetEvent(done);
    return 0;
}

static volatile LONG registered_calls;
static volatile BOOLEAN timed_out;

static VOID CALLBACK registered(PVOID ctx, BOOLEAN to) {
    (void)ctx;
    timed_out = to;
    InterlockedIncrement(&registered_calls);
    SetEvent(done);
}

static void legacy(void) {
    count = 0;
    check("queue", QueueUserWorkItem(queued, (PVOID)7, WT_EXECUTEDEFAULT));
    WaitForSingleObject(done, 5000);
    show("queued ran", count);
    HANDLE ev = CreateEventA(0, FALSE, FALSE, 0), h = 0;
    check("register", RegisterWaitForSingleObject(&h, ev, registered, 0, INFINITE, WT_EXECUTEONLYONCE));
    SetEvent(ev);
    WaitForSingleObject(done, 5000);
    show("registered", registered_calls);
    show("timed out", timed_out);
    check("unregister", UnregisterWaitEx(h, INVALID_HANDLE_VALUE));
    check("register timeout", RegisterWaitForSingleObject(&h, ev, registered, 0, 20, 0));
    WaitForSingleObject(done, 5000);
    show("timed out now", timed_out);
    check("unregister repeating", UnregisterWaitEx(h, INVALID_HANDLE_VALUE));
    LONG calls = registered_calls;
    Sleep(50);
    check("no more calls", registered_calls == calls);
    CloseHandle(ev);
}

void entry(void) {
    out("work\n");
    work_items();
    out("private pool\n");
    private_pool();
    out("timers\n");
    timers();
    out("waits\n");
    waits();
    out("cleanup groups\n");
    cleanup_groups();
    out("instances\n");
    instances();
    out("legacy\n");
    legacy();
    out("done\n");
    ExitProcess(0);
}
