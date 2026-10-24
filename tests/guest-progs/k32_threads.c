// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M6: threads and the kernel synchronization objects through kernel32.
// Threads with exit codes (returned, ExitThread, terminated before they
// ran), suspended starts, events (manual, auto, pulse), mutexes (recursion,
// ownership, abandonment by an exiting thread), semaphores, wait-any and
// wait-all with timeouts, SignalObjectAndWait, named objects and their
// namespaces, and the thread queries and scheduling hints. Only what is
// deterministic is printed.

#include "k32.h"

#define N_WORKERS 16
#define ROUNDS 2000

static DWORD WINAPI ret_param(LPVOID p) {
    return (DWORD)(ULONG_PTR)p;
}

static DWORD WINAPI exits(LPVOID p) {
    (void)p;
    ExitThread(77);
}

static volatile LONG counter;

static DWORD WINAPI add(LPVOID p) {
    (void)p;
    for (int i = 0; i < ROUNDS; i++)
        InterlockedIncrement(&counter);
    return 1;
}

static HANDLE ev_go, ev_done, mutex, sem;

/// Waits for ev_go, then sets ev_done.
static DWORD WINAPI relay(LPVOID p) {
    (void)p;
    DWORD w = WaitForSingleObject(ev_go, INFINITE);
    SetEvent(ev_done);
    return w;
}

/// Takes the mutex twice and ends without releasing it.
static DWORD WINAPI abandon(LPVOID p) {
    (void)p;
    WaitForSingleObject(mutex, INFINITE);
    WaitForSingleObject(mutex, INFINITE);
    return 3;
}

/// Releases the semaphore once per signal of ev_go, 3 times.
static DWORD WINAPI poster(LPVOID p) {
    (void)p;
    for (int i = 0; i < 3; i++) {
        WaitForSingleObject(ev_go, INFINITE);
        ReleaseSemaphore(sem, 1, 0);
    }
    return 0;
}

static HANDLE workers[N_WORKERS];

static void threads(void) {
    DWORD tid = 0, code = 0;
    HANDLE h = CreateThread(0, 0, ret_param, (LPVOID)42, 0, &tid);
    check("create", h != 0);
    check("tid set", tid != 0 && tid != GetCurrentThreadId());
    show("wait", WaitForSingleObject(h, INFINITE));
    check("exit code", GetExitCodeThread(h, &code) && code == 42);
    check("thread id", GetThreadId(h) == tid);
    check("process id of thread", GetProcessIdOfThread(h) == GetCurrentProcessId());
    show("wait again", WaitForSingleObject(h, 0));
    CloseHandle(h);

    h = CreateThread(0, 0, exits, 0, 0, 0);
    WaitForSingleObject(h, INFINITE);
    GetExitCodeThread(h, &code);
    show("ExitThread code", code);
    CloseHandle(h);

    h = CreateThread(0, 0, ret_param, (LPVOID)9, CREATE_SUSPENDED, &tid);
    GetExitCodeThread(h, &code);
    show("suspended code", code);
    show("suspended wait", WaitForSingleObject(h, 20));
    show("resume", ResumeThread(h));
    show("resumed wait", WaitForSingleObject(h, INFINITE));
    GetExitCodeThread(h, &code);
    show("resumed code", code);
    show("resume ended", ResumeThread(h));
    CloseHandle(h);

    h = CreateThread(0, 0, ret_param, (LPVOID)1, CREATE_SUSPENDED, 0);
    check("terminate suspended", TerminateThread(h, 5));
    show("terminated wait", WaitForSingleObject(h, INFINITE));
    GetExitCodeThread(h, &code);
    show("terminated code", code);
    CloseHandle(h);

    h = CreateThread(0, 0, ret_param, (LPVOID)7, CREATE_SUSPENDED, &tid);
    HANDLE o = OpenThread(SYNCHRONIZE | THREAD_QUERY_LIMITED_INFORMATION | THREAD_SUSPEND_RESUME, FALSE, tid);
    check("open by id", o != 0);
    show("resume through it", ResumeThread(o));
    show("wait through it", WaitForSingleObject(o, INFINITE));
    GetExitCodeThread(o, &code);
    show("code through it", code);
    CloseHandle(o);
    CloseHandle(h);
    o = OpenThread(SYNCHRONIZE, FALSE, 3);
    result("open bad id", o != 0);

    counter = 0;
    for (int i = 0; i < N_WORKERS; i++)
        workers[i] = CreateThread(0, 0, add, 0, 0, 0);
    show("wait all workers", WaitForMultipleObjects(N_WORKERS, workers, TRUE, INFINITE));
    show("counter", counter);
    for (int i = 0; i < N_WORKERS; i++)
        CloseHandle(workers[i]);
}

static void events(void) {
    HANDLE m = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE a = CreateEventA(0, FALSE, TRUE, 0);
    show("manual unset", WaitForSingleObject(m, 0));
    SetEvent(m);
    show("manual set", WaitForSingleObject(m, 0));
    show("manual stays", WaitForSingleObject(m, 0));
    ResetEvent(m);
    show("manual reset", WaitForSingleObject(m, 0));
    show("auto set", WaitForSingleObject(a, 0));
    show("auto taken", WaitForSingleObject(a, 0));
    PulseEvent(m);
    show("pulse without waiter", WaitForSingleObject(m, 0));
    show("timeout", WaitForSingleObject(a, 15));

    ev_go = CreateEventA(0, FALSE, FALSE, 0);
    ev_done = CreateEventA(0, FALSE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, relay, 0, 0, 0);
    SetEvent(ev_go);
    show("relayed", WaitForSingleObject(ev_done, INFINITE));
    WaitForSingleObject(t, INFINITE);
    DWORD code;
    GetExitCodeThread(t, &code);
    show("relay saw", code);
    CloseHandle(t);

    HANDLE pair[2] = {m, a};
    show("any none", WaitForMultipleObjects(2, pair, FALSE, 0));
    SetEvent(a);
    show("any second", WaitForMultipleObjects(2, pair, FALSE, 0));
    SetEvent(a);
    show("all one missing", WaitForMultipleObjects(2, pair, TRUE, 10));
    show("auto untouched", WaitForSingleObject(a, 0));
    SetEvent(a);
    SetEvent(m);
    show("all", WaitForMultipleObjects(2, pair, TRUE, 0));
    show("auto taken by all", WaitForSingleObject(a, 0));
    show("manual kept by all", WaitForSingleObject(m, 0));
    HANDLE dup[2] = {a, a};
    show("all duplicate", WaitForMultipleObjects(2, dup, TRUE, 0));
    show("duplicate error", GetLastError());
    show("count 0", WaitForMultipleObjects(0, pair, FALSE, 0));
    show("count 0 error", GetLastError());
    SetLastError(0);
    show("bad handle", WaitForSingleObject((HANDLE)(ULONG_PTR)0x1234, 0));
    show("bad handle error", GetLastError());

    SetEvent(a);
    show("signal and wait", SignalObjectAndWait(a, a, 0, FALSE));
    show("signal and wait timeout", SignalObjectAndWait(m, a, 10, FALSE));
    CloseHandle(m);
    CloseHandle(a);
}

static void mutexes(void) {
    HANDLE m = CreateMutexA(0, TRUE, 0);
    show("owned recursion", WaitForSingleObject(m, 0));
    result("release 1", ReleaseMutex(m));
    result("release 2", ReleaseMutex(m));
    result("release unowned", ReleaseMutex(m));
    CloseHandle(m);

    mutex = CreateMutexA(0, FALSE, 0);
    HANDLE t = CreateThread(0, 0, abandon, 0, 0, 0);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    show("abandoned", WaitForSingleObject(mutex, 0));
    show("now owned", WaitForSingleObject(mutex, 0));
    result("release after abandon", ReleaseMutex(mutex));
    result("release again", ReleaseMutex(mutex));
    result("release once more", ReleaseMutex(mutex));
    CloseHandle(mutex);

    sem = CreateSemaphoreA(0, 1, 2, 0);
    LONG prev = -1;
    result("sem release", ReleaseSemaphore(sem, 1, &prev));
    show("sem previous", prev);
    result("sem over limit", ReleaseSemaphore(sem, 1, &prev));
    show("sem take", WaitForSingleObject(sem, 0));
    show("sem take", WaitForSingleObject(sem, 0));
    show("sem empty", WaitForSingleObject(sem, 0));
    result("sem bad count", ReleaseSemaphore(sem, 0, 0));
    result("sem create bad", CreateSemaphoreA(0, 3, 2, 0) != 0);
    t = CreateThread(0, 0, poster, 0, 0, 0);
    LONG got = 0;
    for (int i = 0; i < 3; i++) {
        SetEvent(ev_go);
        got += WaitForSingleObject(sem, INFINITE) == WAIT_OBJECT_0;
    }
    show("sem posted", got);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    CloseHandle(sem);
}

static void names(void) {
    HANDLE e = CreateEventA(0, TRUE, FALSE, "m6-event");
    result("named create", e != 0);
    HANDLE e2 = CreateEventA(0, FALSE, TRUE, "m6-event");
    result("named again", e2 != 0);
    SetEvent(e2);
    show("same object", WaitForSingleObject(e, 0));
    HANDLE e3 = OpenEventA(EVENT_MODIFY_STATE | SYNCHRONIZE, FALSE, "m6-event");
    result("open", e3 != 0);
    HANDLE e4 = OpenEventA(SYNCHRONIZE, FALSE, "Local\\m6-event");
    result("open local", e4 != 0);
    HANDLE wrong = CreateMutexA(0, FALSE, "m6-event");
    result("other type", wrong != 0);
    HANDLE missing = OpenEventA(SYNCHRONIZE, FALSE, "m6-missing");
    result("open missing", missing != 0);
    HANDLE m = CreateMutexA(0, FALSE, "Global\\m6-global");
    result("global create", m != 0);
    HANDLE m2 = OpenMutexA(SYNCHRONIZE, FALSE, "Global\\m6-global");
    result("global open", m2 != 0);
    HANDLE s = CreateSemaphoreA(0, 0, 5, "m6-sem");
    HANDLE s2 = OpenSemaphoreA(SEMAPHORE_MODIFY_STATE, FALSE, "m6-sem");
    result("semaphore open", s2 != 0);
    result("semaphore through name", ReleaseSemaphore(s2, 2, 0));
    show("semaphore count", WaitForSingleObject(s, 0));
    result("open null", OpenEventA(SYNCHRONIZE, FALSE, 0) != 0);
    CloseHandle(e);
    CloseHandle(e2);
    CloseHandle(e3);
    CloseHandle(e4);
    missing = OpenEventA(SYNCHRONIZE, FALSE, "m6-event");
    result("gone with its handles", missing != 0);
    CloseHandle(m);
    CloseHandle(m2);
    CloseHandle(s);
    CloseHandle(s2);
}

static void hints(void) {
    HANDLE h = GetCurrentThread();
    show("priority", GetThreadPriority(h));
    result("set priority", SetThreadPriority(h, THREAD_PRIORITY_ABOVE_NORMAL));
    show("priority now", GetThreadPriority(h));
    result("set time critical", SetThreadPriority(h, THREAD_PRIORITY_TIME_CRITICAL));
    show("priority now", GetThreadPriority(h));
    result("set bad priority", SetThreadPriority(h, 7));
    SetThreadPriority(h, THREAD_PRIORITY_NORMAL);
    BOOL disabled = 2;
    result("boost", GetThreadPriorityBoost(h, &disabled));
    show("boost disabled", disabled);
    SetThreadPriorityBoost(h, TRUE);
    GetThreadPriorityBoost(h, &disabled);
    show("boost disabled now", disabled);
    DWORD_PTR old = SetThreadAffinityMask(h, 1);
    check("affinity was set", old != 0);
    show("affinity now", SetThreadAffinityMask(h, old));
    result("affinity zero", SetThreadAffinityMask(h, 0) != 0);
    show("ideal", SetThreadIdealProcessor(h, 0));
    show("ideal query", SetThreadIdealProcessor(h, MAXIMUM_PROCESSORS));
    ULONG_PTR lo = 0, hi = 0;
    GetCurrentThreadStackLimits(&lo, &hi);
    check("stack limits", lo != 0 && lo < hi && (ULONG_PTR)&lo > lo && (ULONG_PTR)&lo < hi);
    check("switch", SwitchToThread() == TRUE || SwitchToThread() == FALSE);
    LARGE_INTEGER f, t0, t1;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&t0);
    Sleep(30);
    QueryPerformanceCounter(&t1);
    check("slept", (t1.QuadPart - t0.QuadPart) * 1000 / f.QuadPart >= 29);
    show("sleep ex", SleepEx(0, TRUE));
}

static void extras(void) {
    ULONG guarantee = 0x10000;
    result("stack guarantee", SetThreadStackGuarantee(&guarantee));
    PROCESSOR_NUMBER pn = {0, 0, 0};
    result("ideal ex get", GetThreadIdealProcessorEx(GetCurrentThread(), &pn));
    check("ideal ex group 0", pn.Group == 0);
    BOOL pending = 7;
    check("io pending", GetThreadIOPendingFlag(GetCurrentThread(), &pending));
    show("pending", pending);
    SetThreadDescription(GetCurrentThread(), L"worker");
    PWSTR d = 0;
    GetThreadDescription(GetCurrentThread(), &d);
    check("description text", d && d[0] == 'w' && d[5] == 'r' && d[6] == 0);
    LocalFree(d);
    HANDLE e = CreateEventExA(0, "m6-ex-event", CREATE_EVENT_MANUAL_RESET, EVENT_ALL_ACCESS);
    result("event ex", e != 0);
    show("event ex unset", WaitForSingleObject(e, 0));
    HANDLE m = CreateMutexExA(0, 0, CREATE_MUTEX_INITIAL_OWNER, MUTEX_ALL_ACCESS);
    result("mutex ex owned", ReleaseMutex(m));
    HANDLE s = CreateSemaphoreExA(0, 1, 1, 0, 0, SEMAPHORE_ALL_ACCESS);
    show("semaphore ex", WaitForSingleObject(s, 0));
    CloseHandle(e);
    CloseHandle(m);
    CloseHandle(s);
    DWORD tid = 0, code = 0;
    HANDLE t = CreateRemoteThread(GetCurrentProcess(), 0, 0, ret_param, (LPVOID)11, 0, &tid);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    show("remote thread in this process", code);
    CloseHandle(t);
    t = CreateRemoteThreadEx(GetCurrentProcess(), 0, 0, ret_param, (LPVOID)12, 0, 0, &tid);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    show("remote thread ex", code);
    CloseHandle(t);
    check("not a fiber", !IsThreadAFiber());
}

void entry(void) {
    out("threads\n");
    threads();
    out("events\n");
    events();
    out("mutexes and semaphores\n");
    mutexes();
    out("names\n");
    names();
    out("hints\n");
    hints();
    out("extras\n");
    extras();
    out("done\n");
    ExitProcess(0);
}
