// level: crt
// link: ntdll
//
// M11, D1277: thread pool functions Wine lacks (D49), checked by the program
// itself against phnt: the older timer calls, a program's own routine to start
// the default pool's workers, and a pool's base priority. "Run r1" is native
// run 51923981536 (D1400).

#include "m11_b_p04.h"

NTP(RtlCreateTimerQueue, HANDLE *);
NTP(RtlDeleteTimerQueueEx, HANDLE, HANDLE);
NTP(RtlSetTimer, HANDLE, HANDLE *, WAITORTIMERCALLBACK, void *, ULONG, ULONG, ULONG);
NTP(RtlCancelTimer, HANDLE, HANDLE);
NTP(RtlSetThreadPoolStartFunc, void *, void *);
NTP(RtlDeregisterWait, HANDLE);
NTP(RtlQueueWorkItem, void(NTAPI *)(void *), void *, ULONG);
NTP(TpSetPoolThreadBasePriority, TP_POOL *, LONG);

static HANDLE inside, leave;
static LONG calls, started;

static VOID CALLBACK slow(void *context, BOOLEAN timed_out) {
    CHECK(context == &calls && timed_out);
    InterlockedIncrement(&calls);
    SetEvent(inside);
    WaitForSingleObject(leave, 10000);
}
static VOID NTAPI blocks(void *context) {
    (void)context;
    InterlockedIncrement(&calls);
    WaitForSingleObject(leave, 10000);
    InterlockedDecrement(&calls);
}
// It gives the worker back suspended, as a start routine may.
static ULONG NTAPI start(LPTHREAD_START_ROUTINE function, void *parameter, HANDLE *thread) {
    InterlockedIncrement(&started);
    *thread = CreateThread(NULL, 0, function, parameter, CREATE_SUSPENDED, NULL);
    return *thread ? 0 : 0xC0000017;
}
static VOID CALLBACK priority(TP_CALLBACK_INSTANCE *instance, void *context, TP_WORK *w) {
    (void)instance;
    (void)w;
    *(int *)context = GetThreadPriority(GetCurrentThread());
}

// A repeating wait on an object that stays signalled: its callbacks follow one
// another at once, on any worker, until one ends the wait.
static struct {
    HANDLE wait, ended;
    LONG left;
    DWORD error;
} again;
static VOID CALLBACK until_done(void *context, BOOLEAN timed_out) {
    (void)context;
    (void)timed_out;
    if (InterlockedDecrement(&again.left))
        return;
    while (!again.wait)
        SwitchToThread();
    // Its own wait. Asked to wait for itself, Windows does so for ever (run
    // r1; Learn forbids it), so that is not tried.
    again.error = UnregisterWaitEx(again.wait, NULL) ? 0 : GetLastError();
    SetEvent(again.ended);
}
static void repeating(void) {
    HANDLE signalled = CreateEventW(NULL, TRUE, TRUE, NULL), wait;
    again.ended = CreateEventW(NULL, FALSE, FALSE, NULL);
    int pending = 0, rounds = 0;
    for (; rounds < 300; rounds++) {
        again.wait = NULL, again.left = 1 + rounds % 40;
        if (!RegisterWaitForSingleObject(&wait, signalled, until_done, NULL, INFINITE, WT_EXECUTEDEFAULT))
            break;
        InterlockedExchangePointer(&again.wait, wait);
        if (WaitForSingleObject(again.ended, 10000))
            break;
        pending += again.error == ERROR_IO_PENDING;
    }
    EQUAL(rounds, 300);
    EQUAL(pending, 300);
    // And ended from outside while the callbacks run.
    for (rounds = 0; rounds < 300; rounds++) {
        again.left = 0;
        RegisterWaitForSingleObject(&wait, signalled, until_done, NULL, INFINITE, WT_EXECUTEDEFAULT);
        if (rounds % 3)
            Sleep(0);
        if (!UnregisterWaitEx(wait, INVALID_HANDLE_VALUE))
            break;
        LONG after = again.left;
        SwitchToThread();
        if (after != again.left)
            break;
    }
    EQUAL(rounds, 300);
}

// A cleanup group released while the last of its simple callbacks end, many
// times: every callback has run by then, and none is left in the group.
static LONG ran;
static VOID CALLBACK counts(TP_CALLBACK_INSTANCE *instance, void *disassociate) {
    InterlockedIncrement(&ran);
    if (disassociate)
        DisassociateCurrentThreadFromCallback(instance);
}
static void groups(void) {
    TP_POOL *pool = CreateThreadpool(NULL);
    TP_CALLBACK_ENVIRON env;
    InitializeThreadpoolEnvironment(&env);
    SetThreadpoolCallbackPool(&env, pool);
    LONG posted = 0;
    int round = 0;
    for (; round < 30000 && ran == posted; round++) {
        TP_CLEANUP_GROUP *group = CreateThreadpoolCleanupGroup();
        SetThreadpoolCallbackCleanupGroup(&env, group, NULL);
        for (int i = 0; i <= round % 6; i++, posted++)
            TrySubmitThreadpoolCallback(counts, i % 3 == 2 ? group : NULL, &env);
        for (volatile int spin = 0; spin < round % 7 * 400; spin++)
            ;
        CloseThreadpoolCleanupGroupMembers(group, FALSE, NULL);
        CloseThreadpoolCleanupGroup(group);
    }
    EQUAL(round, 30000);
    EQUAL(ran, posted);
    CloseThreadpool(pool);
}

// A queue is deleted after its timer, whose callback still runs: the deletion
// waits for it if asked to, and so does the event; without either it is a
// plain success (run r1), unlike with a running timer still there.
static struct {
    HANDLE queue, timer, running, go_on;
    BOOL by_itself;
    LONG ended;
} late;
static VOID CALLBACK outlives(void *context, BOOLEAN timed_out) {
    (void)context;
    (void)timed_out;
    while (!late.timer)
        SwitchToThread();
    if (late.by_itself) {
        SetLastError(0);
        CHECK(!DeleteTimerQueueTimer(late.queue, late.timer, NULL) && GetLastError() == ERROR_IO_PENDING);
    }
    SetEvent(late.running);
    WaitForSingleObject(late.go_on, 10000);
    Sleep(5);
    InterlockedIncrement(&late.ended);
}
static DWORD WINAPI lets_it_end(void *unused) {
    (void)unused;
    Sleep(30);
    return SetEvent(late.go_on);
}
static void start_late(BOOL by_itself) {
    late.by_itself = by_itself, late.ended = 0, late.timer = NULL;
    late.queue = CreateTimerQueue();
    HANDLE timer;
    CHECK(CreateTimerQueueTimer(&timer, late.queue, outlives, NULL, 0, 0, WT_EXECUTELONGFUNCTION));
    InterlockedExchangePointer(&late.timer, timer);
    EQUAL(WaitForSingleObject(late.running, 10000), 0);
    if (!by_itself) {
        SetLastError(0);
        CHECK(!DeleteTimerQueueTimer(late.queue, timer, NULL) && GetLastError() == ERROR_IO_PENDING);
    }
}
static void late_deletions(void) {
    late.running = CreateEventW(NULL, FALSE, FALSE, NULL), late.go_on = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE all = CreateEventW(NULL, FALSE, FALSE, NULL);
    for (int by_itself = 0; by_itself < 2; by_itself++) {
        // Another timer, which never runs, changes nothing.
        start_late(by_itself);
        HANDLE never, thread;
        CHECK(CreateTimerQueueTimer(&never, late.queue, outlives, NULL, 100000, 0, 0));
        thread = CreateThread(NULL, 0, lets_it_end, NULL, 0, NULL);
        CHECK(DeleteTimerQueueEx(late.queue, INVALID_HANDLE_VALUE));
        EQUAL(late.ended, 1);
        WaitForSingleObject(thread, 10000);
        CloseHandle(thread);

        for (int with_event = 0; with_event < 2; with_event++) {
            start_late(by_itself);
            CHECK(DeleteTimerQueueEx(late.queue, with_event ? all : NULL));
            EQUAL(late.ended, 0);
            if (with_event)
                EQUAL(WaitForSingleObject(all, 20), WAIT_TIMEOUT);
            SetEvent(late.go_on);
            if (with_event)
                EQUAL(WaitForSingleObject(all, 10000), 0);
            for (int i = 0; i < 1000 && !late.ended; i++)
                Sleep(1);
            EQUAL(late.ended, 1);
        }
    }
}

// A DllMain that ends a wait, a timer queue and a work object of its own when
// the process ends. ExitProcess has ended the threads of their callbacks by
// then (Learn), so no callback is waited for: inferred. A child process does
// it, which the parent does not wait for forever.
#ifdef _WIN64
#define DLL "m11_b_p04_dll.dll"
#else
#define DLL "m11_b_p04_dll_x86.dll"
#endif
static struct {
    HANDLE wait, queue, timer, running;
    TP_WORK *work;
} cut;
static VOID CALLBACK never_ends(void *context, BOOLEAN timed_out) {
    (void)context;
    (void)timed_out;
    ReleaseSemaphore(cut.running, 1, NULL);
    Sleep(INFINITE);
}
static VOID CALLBACK never_ends_either(TP_CALLBACK_INSTANCE *instance, void *context, TP_WORK *w) {
    (void)instance;
    (void)w;
    never_ends(context, FALSE);
}
static void at_exit(void) {
    UINT code = 0x40;
    code |= UnregisterWaitEx(cut.wait, INVALID_HANDLE_VALUE) != 0;
    code |= (DeleteTimerQueueEx(cut.queue, INVALID_HANDLE_VALUE) != 0) << 1;
    WaitForThreadpoolWorkCallbacks(cut.work, FALSE);
    TerminateProcess(GetCurrentProcess(), code);
}
static int child(void) {
    void (**hook)(void) = (void *)GetProcAddress(LoadLibraryA(DLL), "p04_at_exit");
    if (!hook)
        return 1;
    *hook = at_exit;
    cut.running = CreateSemaphoreW(NULL, 0, 3, NULL);
    cut.queue = CreateTimerQueue();
    cut.work = CreateThreadpoolWork(never_ends_either, NULL, NULL);
    // Nobody signals it. A pseudo-handle would be refused (D1261).
    HANDLE never = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!RegisterWaitForSingleObject(&cut.wait, never, never_ends, NULL, 0, WT_EXECUTEONLYONCE))
        return 4;
    WaitForSingleObject(cut.running, 10000);
    CreateTimerQueueTimer(&cut.timer, cut.queue, never_ends, NULL, 0, 0, 0);
    WaitForSingleObject(cut.running, 10000);
    SubmitThreadpoolWork(cut.work);
    if (WaitForSingleObject(cut.running, 10000))
        return 2;
    ExitProcess(3);
}
static void exits(void) {
    char self[MAX_PATH], line[MAX_PATH + 10];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" child", self);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    CHECK(CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi));
    DWORD code = 0;
    EQUAL(WaitForSingleObject(pi.hProcess, 20000), 0);
    TerminateProcess(pi.hProcess, 99); // only if it hangs
    WaitForSingleObject(pi.hProcess, 10000);
    CHECK(GetExitCodeProcess(pi.hProcess, &code));
    EQUAL(code, 0x43);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

#ifndef _WIN64
// A wait for which there is no memory left is refused whole. 63 waits share a
// thread here, so the next one needs a stack, and the address space of a
// 32-bit program can be used up. Windows needs none and registers it (run r1).
static void no_room(void) {
    HANDLE waits[63], last = &last, event = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 63; i++)
        CHECK(RegisterWaitForSingleObject(&waits[i], event, until_done, NULL, INFINITE, WT_EXECUTEONLYONCE));
    static void *taken[4096];
    int n = 0;
    for (SIZE_T size = 0x40000000; size >= 0x10000; size /= 2)
        while (n < (int)COUNT(taken) && (taken[n] = VirtualAlloc(NULL, size, MEM_RESERVE, PAGE_NOACCESS)))
            n++;
    SetLastError(0);
    BOOL registered = RegisterWaitForSingleObject(&last, event, until_done, NULL, INFINITE, WT_EXECUTEONLYONCE);
    DWORD error = GetLastError();
    while (n)
        VirtualFree(taken[--n], 0, MEM_RELEASE);
    if (registered)
        CHECK(UnregisterWaitEx(last, INVALID_HANDLE_VALUE));
    else
        CHECK(error == ERROR_NOT_ENOUGH_MEMORY && last == &last);
    CHECK(RegisterWaitForSingleObject(&last, event, until_done, NULL, INFINITE, WT_EXECUTEONLYONCE));
    CHECK(UnregisterWaitEx(last, INVALID_HANDLE_VALUE));
    for (int i = 0; i < 63; i++)
        CHECK(UnregisterWaitEx(waits[i], INVALID_HANDLE_VALUE));
}
#endif

// Callbacks that wait for the ones posted after them at once: a barrier which
// only ends when all of them run side by side, whatever the workers did just
// before: slept, polled the queue, were being woken, or were busy.
static struct {
    LONG inside;
    HANDLE all;
} barrier;
static VOID CALLBACK meet(TP_CALLBACK_INSTANCE *instance, void *all) {
    (void)instance;
    if (InterlockedIncrement(&barrier.inside) == (LONG)(LONG_PTR)all)
        SetEvent(barrier.all);
    WaitForSingleObject(barrier.all, 3000);
}
static VOID CALLBACK nothing(TP_CALLBACK_INSTANCE *instance, void *context) {
    (void)instance;
    (void)context;
}
static void together(void) {
    barrier.all = CreateEventW(NULL, TRUE, FALSE, NULL);
    int late = 0;
    TP_POOL *pool = CreateThreadpool(NULL); // so its idle workers serve no later check
    TP_CLEANUP_GROUP *group = CreateThreadpoolCleanupGroup();
    TP_CALLBACK_ENVIRON env;
    InitializeThreadpoolEnvironment(&env);
    SetThreadpoolCallbackPool(&env, pool);
    SetThreadpoolCallbackCleanupGroup(&env, group, NULL);
    for (int round = 0; round < 400 && late < 3; round++) {
        LONG n = 2 + round % 5;
        ResetEvent(barrier.all);
        barrier.inside = 0;
        for (int i = 0; i < round % 3; i++)
            TrySubmitThreadpoolCallback(nothing, NULL, &env);
        if (round % 4 == 1)
            Sleep(0);
        else if (round % 4 == 2)
            Sleep(1);
        else if (round % 20 == 3)
            Sleep(5);
        for (LONG i = 0; i < n; i++)
            TrySubmitThreadpoolCallback(meet, (void *)(LONG_PTR)n, &env);
        late += WaitForSingleObject(barrier.all, 2000) != 0;
        CloseThreadpoolCleanupGroupMembers(group, FALSE, NULL);
    }
    EQUAL(late, 0);
    CloseThreadpoolCleanupGroup(group);
    CloseThreadpool(pool);
    CloseHandle(barrier.all);
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child"))
        return child();
    CHECK(IMPORT(RtlCreateTimerQueue) && IMPORT(RtlDeleteTimerQueueEx) && IMPORT(RtlSetTimer) &&
          IMPORT(RtlCancelTimer) && IMPORT(RtlSetThreadPoolStartFunc) && IMPORT(RtlQueueWorkItem) && IMPORT(RtlDeregisterWait) &&
          IMPORT(TpSetPoolThreadBasePriority));
    if (failures)
        return checked();
    inside = CreateEventW(NULL, FALSE, FALSE, NULL);
    leave = CreateEventW(NULL, TRUE, FALSE, NULL);

    repeating();
    groups();
    together();
    late_deletions();
    exits();
#ifndef _WIN64
    no_room();
#endif

    EQUAL(RtlDeregisterWait(NULL), ST_INVALID_PARAMETER_1); // run r1
    HANDLE queue, timer;
    EQUAL(RtlCreateTimerQueue(&queue), 0);
    EQUAL(RtlSetTimer(queue, &timer, slow, &calls, 10, 0, WT_EXECUTEDEFAULT), 0);
    EQUAL(WaitForSingleObject(inside, 10000), WAIT_OBJECT_0);
    EQUAL(RtlCancelTimer(queue, timer), 0x103); // STATUS_PENDING: its callback runs
    SetEvent(leave);
    EQUAL(RtlSetTimer(queue, &timer, slow, &calls, 60000, 0, WT_EXECUTEDEFAULT), 0);
    EQUAL(RtlCancelTimer(queue, timer), 0);
    EQUAL(RtlDeleteTimerQueueEx(queue, INVALID_HANDLE_VALUE), 0);
    EQUAL(calls, 1);

    // Eight blocked callbacks need more workers than an idle pool has.
    ResetEvent(leave);
    calls = 0;
    EQUAL(RtlSetThreadPoolStartFunc((void *)start, NULL), 0);
    for (int n = 0; n < 8; n++)
        EQUAL(RtlQueueWorkItem(blocks, NULL, WT_EXECUTELONGFUNCTION), 0);
    for (int i = 0; i < 1000 && calls < 8; i++)
        Sleep(10);
    EQUAL(calls, 8);
    EQUAL(started, 0); // run r1: the routine is not called
    EQUAL(RtlSetThreadPoolStartFunc(NULL, NULL), 0);
    SetEvent(leave);
    for (int i = 0; i < 1000 && calls; i++)
        Sleep(10);
    EQUAL(calls, 0);

    static const struct {
        LONG set, seen;
    } cases[] = {{0, 0}, {1, 1}, {-2, -2}, {15, THREAD_PRIORITY_TIME_CRITICAL}, {-99, THREAD_PRIORITY_IDLE}};
    for (size_t i = 0; i < COUNT(cases); i++) {
        TP_POOL *pool = CreateThreadpool(NULL);
        TP_CALLBACK_ENVIRON env;
        InitializeThreadpoolEnvironment(&env);
        SetThreadpoolCallbackPool(&env, pool);
        SetThreadpoolThreadMaximum(pool, 1);
        int got = 99;
        TP_WORK *w = CreateThreadpoolWork(priority, &got, &env);
        EQUAL(TpSetPoolThreadBasePriority(pool, cases[i].set), 0);
        SubmitThreadpoolWork(w);
        WaitForThreadpoolWorkCallbacks(w, FALSE);
        EQUAL(got, cases[i].seen); // that a new worker starts with it is inferred
        // Run r1: a worker that has started keeps the priority it has.
        EQUAL(TpSetPoolThreadBasePriority(pool, 2), 0);
        SubmitThreadpoolWork(w);
        WaitForThreadpoolWorkCallbacks(w, FALSE);
        EQUAL(got, cases[i].seen);
        CloseThreadpoolWork(w);
        CloseThreadpool(pool);
    }
    return checked();
}
