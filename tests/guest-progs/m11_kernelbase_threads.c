// level: crt
// link: psapi
// cflags: -fms-extensions
//
// M11, D1445: kernelbase's memory, waits, threads, processes and what is asked about
// them, where threads share an object, where the program's memory changes while it is
// read and where a pointer is bad. Both widths (the 32-bit program,
// m11_wow64_kernelbase_threads.c, includes this file).
//
// Asked of Windows too:
//   check M-count     two threads that lock and unlock one block lose no lock
//   check M-guard     a guard page is no page to read, and says so once
//   check M-odd       a text at an odd address whose last character lies in two pages
//   check M-going     a text whose page goes while it is looked at
//   check M-answers   what the memory functions say of odd arguments (run B27)
//   check S-barrier   a barrier deleted by the last thread is touched by none after it
//   check S-names     what the functions of the waits say of names, flags and times (run B27)
//   check S-space     private namespaces and their aliases (run B27)
//   check S-hold      a name whose page goes does not stop the next call
//   check T-name      the name of a thread that changes while it is asked for
//   check T-tid       a thread whose number cannot be stored
//   check T-answers   what the functions of threads and processors say of odd arguments (run B27)
//   check T-fiber     threads that become fibers and end leave nothing
//   check P-start     two threads that ask GetStartupInfoA for the first time
//   check P-restart   a bad place for the restart settings does not stop the next call
//   check P-list      a bad place for the list of modules does not stop LoadLibrary
//   check P-answers   what the functions of processes and modules say of odd arguments (run B27)
//   check W-stays     and the page has its old protection behind them
//   check D-place     no place for a debug event does not lose the event
//   observe W-patch   two threads that write into one page of code; Windows loses some too (run B27)
//   check D-event     a debug event that has no place to go to
//   check K-answers   what the functions of the thread pool, the timer queues and the
//                     completion ports say of odd arguments (run B27)
// minwine's own:
//   check P-module    the name of a module that another thread frees
//   check D-apc       a wait for a debug event is no longer for the APCs in it
//   check L-threads   what stays open or allocated when a pointer is bad
//   check P-lost      a process that nobody would have a handle of is not started
//   check N-lost      a process snapshot that has no place to go to is not kept
//   check N-free      a snapshot and a walk marker that two threads free are freed once
// Fails until minwine's NT layer asks for the rights (run C38):
//   check P-rights    the number and the exit code of the own process by a handle that may only wait
#include "edges.h"

#include <processsnapshot.h>
#include <psapi.h>

static volatile LONG go;
static void ready(void) {
    while (!go)
        YieldProcessor();
}

// ------------------------------------------------------------ memory

static HGLOBAL shared_block;
static DWORD WINAPI locks(void *p) {
    ready();
    for (int i = 0; i < 100000; i++) {
        if (p) {
            GlobalLock(shared_block);
            GlobalUnlock(shared_block);
        } else {
            LocalLock(shared_block);
            LocalUnlock(shared_block);
        }
    }
    return 0;
}

static void m_count(void) {
    for (int global = 0; global < 2; global++) {
        shared_block = GlobalAlloc(GMEM_MOVEABLE, 100);
        go = 0;
        HANDLE t[2] = {run(locks, global ? "" : NULL), run(locks, global ? "" : NULL)};
        go = 1;
        join(t[0]), join(t[1]);
        UINT left = GlobalFlags(shared_block) & GMEM_LOCKCOUNT;
        if (left)
            printf("  %u locks are left\n", left);
        check(!left, global ? "M-count GlobalLock and GlobalUnlock" : "M-count LocalLock and LocalUnlock");
        GlobalFree(shared_block);
    }
}

// Windows finds a bad page by touching it, which a vectored handler sees first in
// 32-bit code (run B27): the calls stand alone.
static void m_guard(void) {
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    MEMORY_BASIC_INFORMATION m;
    if (!VirtualProtect(p, 4096, PAGE_READWRITE | PAGE_GUARD, &old)) {
        printf("observe M-guard: there are no guard pages (D36)\n");
        return;
    }
    check(IsBadReadPtr(p, 1), "M-guard IsBadReadPtr says bad");
    VirtualQuery(p, &m, sizeof m);
    printf("observe M-guard: after IsBadReadPtr the page is 0x%lX\n", m.Protect);
    VirtualProtect(p, 4096, PAGE_READWRITE | PAGE_GUARD, &old);
    check(IsBadStringPtrA((char *)p, 10), "M-guard IsBadStringPtrA says bad");
    VirtualProtect(p, 4096, PAGE_READWRITE | PAGE_GUARD, &old);
    check(IsBadWritePtr(p, 1), "M-guard IsBadWritePtr says bad");
}

static void m_odd(void) {
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_READWRITE);
    VirtualAlloc(p, 4096, MEM_COMMIT, PAGE_READWRITE);
    memset(p, 'a', 4096);
    check(IsBadStringPtrW((WCHAR *)(p + 4091), 10), "M-odd half a character in a page that is not there");
    check(!IsBadStringPtrW((WCHAR *)(p + 4091), 2), "M-odd two characters before it");
    p[4094] = p[4095] = 0;
    check(!IsBadStringPtrW((WCHAR *)(p + 4000), 1000), "M-odd a text that ends with the page");
    check(!IsBadStringPtrA((char *)p, 5000), "M-odd the same for bytes");
}

static BYTE *going;
static DWORD WINAPI goes(void *p) {
    DWORD old;
    (void)p;
    for (int i = 0; i < 200000; i++)
        VirtualProtect(going, 4096, i & 1 ? PAGE_READWRITE : PAGE_NOACCESS, &old);
    return 0;
}
static void m_going(void) {
    going = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    memset(going, 'a', 4095);
    HANDLE t = run(goes, NULL);
    int n = 0;
    while (WaitForSingleObject(t, 0) != WAIT_OBJECT_0)
        IsBadStringPtrA((char *)going, 5000), IsBadStringPtrW((WCHAR *)going, 2000), n++;
    check(n > 0, "M-going it was asked");
}

// Run B27.
static void m_answers(void) {
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    BOOL low;
    FAILS(87, VirtualProtect(p, 0, PAGE_READONLY, &old));
    check(!IsBadCodePtr((FARPROC)(void *)p), "M-answers IsBadCodePtr of data");
    check(IsBadCodePtr(NULL), "M-answers IsBadCodePtr of nothing");
    check(IsBadReadPtr(p, (UINT_PTR)-1), "M-answers IsBadReadPtr over the end of the addresses");
    FAILS(87, QueryMemoryResourceNotification(NULL, &low));
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, 10);
    GlobalLock(h);
    FAILS(777, GlobalReAlloc(h, 0, GMEM_MOVEABLE));
    check(GlobalSize(h) >= 10, "M-answers a locked block keeps its bytes");
    GlobalUnlock(h);
    check(GlobalReAlloc(h, 0, GMEM_MOVEABLE) == h, "M-answers the block is discarded");
    FAILS(157, GlobalLock(h));
    h = GlobalReAlloc(h, 20, GMEM_MOVEABLE | GMEM_ZEROINIT);
    BYTE *b = GlobalLock(h);
    check(b && !b[0] && !b[19], "M-answers and comes back empty");
    FAILS(87, GlobalAlloc(0x8000, 10));
    HLOCAL f = LocalAlloc(LMEM_FIXED, 10);
    check(LocalLock(f) == f, "M-answers LocalLock of a fixed one");
    FAILS(158, LocalUnlock(f));
    check(GlobalUnlock(f), "M-answers GlobalUnlock of a fixed one");
    // The obsolete names of GlobalLock and GlobalUnlock count too (run B30).
    h = GlobalAlloc(GMEM_MOVEABLE, 10);
    check(GlobalWire(h) == GlobalLock(h) && (GlobalFlags(h) & GMEM_LOCKCOUNT) == 2, "M-answers GlobalWire locks");
    GlobalFix(h);
    check((GlobalFlags(h) & GMEM_LOCKCOUNT) == 3, "M-answers GlobalFix locks");
    GlobalUnfix(h);
    check(GlobalUnWire(h) && (GlobalFlags(h) & GMEM_LOCKCOUNT) == 1, "M-answers GlobalUnfix and GlobalUnWire unlock");
    GlobalUnlock(h);
    GlobalFree(h);
    FAILS(6, GlobalWire(h));
    FAILS(777, LocalLock(NULL));
    FAILS(158, LocalUnlock(NULL));
    check(GlobalLock((HGLOBAL)nowhere) == nowhere, "M-answers GlobalLock of an address that is no block");
#ifdef _WIN64
    SetLastError(777);
    check(LocalFlags(NULL) == LMEM_INVALID_HANDLE && GetLastError() == 998, "M-answers LocalFlags of nothing");
#endif
}

// ------------------------------------------------------------ waits

typedef BOOL(WINAPI *Init)(void *, LONG, LONG);
typedef BOOL(WINAPI *Enter)(void *, DWORD);
typedef BOOL(WINAPI *Delete)(void *);
static Init barrier_init;
static Enter barrier_enter;
static Delete barrier_delete;
static BYTE *barrier;

static DWORD WINAPI enters(void *p) {
    (void)p;
    DWORD old;
    if (barrier_enter(barrier, 0)) {
        barrier_delete(barrier);
        VirtualProtect(barrier, 4096, PAGE_NOACCESS, &old);
    }
    return 0;
}

static void s_barrier(void) {
    HMODULE k = GetModuleHandleW(L"kernelbase.dll");
    barrier_init = (Init)(void *)GetProcAddress(k, "InitializeSynchronizationBarrier");
    barrier_enter = (Enter)(void *)GetProcAddress(k, "EnterSynchronizationBarrier");
    barrier_delete = (Delete)(void *)GetProcAddress(k, "DeleteSynchronizationBarrier");
    barrier = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    for (int i = 0; i < 300; i++) {
        DWORD old;
        HANDLE t[6];
        VirtualProtect(barrier, 4096, PAGE_READWRITE, &old);
        if (!barrier_init(barrier, 6, i & 1 ? 0 : 5000)) {
            check(0, "S-barrier a barrier");
            return;
        }
        for (int k2 = 0; k2 < 6; k2++)
            t[k2] = run(enters, NULL);
        for (int k2 = 0; k2 < 6; k2++)
            join(t[k2]);
    }
}

// Run B27.
static void s_names(void) {
    WCHAR name[80];
    HANDLE h, same;
    FAILS(6, OpenEventW(EVENT_ALL_ACCESS, FALSE, L""));
    FAILS(87, OpenEventA(EVENT_ALL_ACCESS, FALSE, NULL));
    FAILS(161, CreateEventW(NULL, FALSE, FALSE, L"\\"));
    FAILS(161, CreateMutexA(NULL, FALSE, "\\"));
    FAILS(161, OpenEventW(EVENT_ALL_ACCESS, FALSE, L"\\"));
    FAILS(123, CreateEventW(NULL, FALSE, FALSE, L"Global\\"));
    FAILS(123, CreateMutexA(NULL, FALSE, "Local\\"));
    FAILS(3, CreateEventW(NULL, FALSE, FALSE, L"local\\edges"));
    FAILS(3, CreateEventW(NULL, FALSE, FALSE, L"Global\\a\\b"));
    swprintf(name, 80, L"Session\\0\\edges-%lu", GetCurrentProcessId());
    SetLastError(777);
    h = CreateEventW(NULL, FALSE, FALSE, name);
    check(h && !GetLastError(), "S-names Session\\0\\ is a place");
    swprintf(name, 80, L"Global\\edges-%lu", GetCurrentProcessId());
    same = CreateEventW(NULL, FALSE, FALSE, name);
    check(same && GetLastError() == ERROR_ALREADY_EXISTS, "S-names the same as Global\\");
    FAILS(6, CreateMutexW(NULL, FALSE, name));
    FAILS(87, CreateEventExW(NULL, NULL, 4, EVENT_ALL_ACCESS));
    FAILS(87, CreateMutexExW(NULL, NULL, 2, MUTEX_ALL_ACCESS));
    FAILS(87, CreateSemaphoreW(NULL, 2, 1, NULL));
    CloseHandle(same), CloseHandle(h);
    h = CreateWaitableTimerW(NULL, FALSE, NULL);
    FAILS(87, SetWaitableTimer(h, NULL, 0, NULL, NULL, FALSE));
    CloseHandle(h);
    HMODULE k = GetModuleHandleW(L"kernelbase.dll");
    Init init = (Init)(void *)GetProcAddress(k, "InitializeSynchronizationBarrier");
    Enter enter = (Enter)(void *)GetProcAddress(k, "EnterSynchronizationBarrier");
    ULONG_PTR room[8];
    DWORD code = 0;
    FAILS(87, init(room, 0, 0));
    FAILS(87, init(room, 1, -2));
    check(init(room, 1, -1), "S-names a barrier for one");
    FAULT_CODE(code, enter(room, 8));
    check(code == 0xC000000D, "S-names a flag that a barrier does not have");
    check(enter(room, 1 | 2 | 4) == TRUE, "S-names and those that it has");
}

typedef HANDLE(WINAPI *Describe)(const WCHAR *, ULONG);
typedef HANDLE(WINAPI *CreateSpace)(SECURITY_ATTRIBUTES *, void *, const WCHAR *);
typedef HANDLE(WINAPI *OpenSpace)(void *, const WCHAR *);
typedef BOOLEAN(WINAPI *CloseSpace)(HANDLE, ULONG);
static Describe describe;
static CreateSpace create_space;
static OpenSpace open_space;
static CloseSpace close_space;

// A boundary that only this process has.
static HANDLE boundary_of(const WCHAR *what) {
    WCHAR name[80];
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    describe = (Describe)(void *)GetProcAddress(k, "CreateBoundaryDescriptorW");
    create_space = (CreateSpace)(void *)GetProcAddress(k, "CreatePrivateNamespaceW");
    open_space = (OpenSpace)(void *)GetProcAddress(k, "OpenPrivateNamespaceW");
    close_space = (CloseSpace)(void *)GetProcAddress(k, "ClosePrivateNamespace");
    swprintf(name, 80, L"%ls-%lu", what, GetCurrentProcessId());
    HANDLE b = describe(name, 0);
    typedef BOOL(WINAPI * AddSid)(HANDLE *, PSID);
    AddSid add = (AddSid)(void *)GetProcAddress(k, "AddSIDToBoundaryDescriptor");
    BYTE everyone[] = {1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0};
    check(b && add(&b, everyone), "a boundary");
    return b;
}

static void s_space(void) {
    HANDLE b = boundary_of(L"edges"), space, again, e, same;
    FAILS(777, describe(NULL, 0));
    FAILS(777, describe(L"", 0));
    FAILS(777, describe(L"x", 2));
    space = create_space(NULL, b, L"Alias");
    check(space != NULL, "S-space a namespace");
    FAILS(183, create_space(NULL, b, L"Another"));
    again = open_space(b, L"Second");
    check(again != NULL, "S-space opened under another alias");
    FAILS(52, open_space(b, L"ALIAS"));
    e = CreateEventW(NULL, FALSE, FALSE, L"Alias\\e");
    check(e && !GetLastError(), "S-space an event in it");
    same = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"sEcOnD\\e");
    check(same != NULL, "S-space the case of an alias does not count");
    CloseHandle(same);
    SetLastError(777);
    same = CreateEventW(NULL, FALSE, FALSE, L"Alias\\");
    check(same && !GetLastError(), "S-space an event with no name in it");
    CloseHandle(same), CloseHandle(e);
    FAILS(6, close_space(NULL, 0));
    FAILS(6, close_space((HANDLE)0x7FF0, 2));
    check(close_space(again, 0), "S-space the second alias closes");
    FAILS(3, CreateEventW(NULL, FALSE, FALSE, L"Second\\e"));
    check(close_space(space, 1), "S-space and the first ends it");
    FAILS(6, close_space(space, 0));
    again = open_space(b, NULL);
    check(!again, "S-space it is gone");
    space = create_space(NULL, b, NULL);
    check(space != NULL, "S-space one without an alias");
    check(close_space(space, 1), "S-space closes");
}

static void s_hold(void) {
    HANDLE b = boundary_of(L"edges-hold"), space = create_space(NULL, b, L"Alias");
    going = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    wcscpy((WCHAR *)going, L"Alias");
    HANDLE t = run(goes, NULL);
    DWORD code, there = 0, bad = 0;
    while (WaitForSingleObject(t, 0) != WAIT_OBJECT_0) {
        code = 0;
        FAULT_CODE(code, open_space(b, (WCHAR *)going));
        if (code)
            bad++;
        else
            there++;
    }
    printf("observe S-hold: %s\n", bad && there ? "faults and answers" : "one of the two only");
    check(close_space(space, 1), "S-hold the list of aliases is free");
}

// ------------------------------------------------------------ threads

typedef HRESULT(WINAPI *GetName)(HANDLE, WCHAR **);
typedef HRESULT(WINAPI *SetName)(HANDLE, const WCHAR *);
static SetName set_name;
static HANDLE named_thread;
static volatile LONG stop;
static WCHAR long_name[3000];

static DWORD WINAPI renames(void *p) {
    (void)p;
    while (!stop) {
        set_name(named_thread, L"a");
        set_name(named_thread, long_name);
    }
    return 0;
}

static void t_name(void) {
    HMODULE k = GetModuleHandleW(L"kernelbase.dll");
    GetName get_name = (GetName)(void *)GetProcAddress(k, "GetThreadDescription");
    set_name = (SetName)(void *)GetProcAddress(k, "SetThreadDescription");
    for (int i = 0; i < 2999; i++)
        long_name[i] = L'b';
    DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &named_thread, 0, FALSE,
                    DUPLICATE_SAME_ACCESS);
    set_name(named_thread, L"a");
    HANDLE t = run(renames, NULL);
    int wrong = 0, failed = 0;
    HRESULT with = 0;
    for (int i = 0; i < 30000; i++) {
        WCHAR *name = NULL;
        HRESULT r = get_name(named_thread, &name);
        if (r < 0)
            failed++, with = r;
        else if (wcscmp(name, L"a") && wcscmp(name, long_name))
            wrong++;
        LocalFree(name);
    }
    stop = 1;
    join(t);
    if (failed || wrong)
        printf("  %d calls fail (0x%lX), %d names are torn\n", failed, with, wrong);
    check(!failed && !wrong, "T-name a name that changes");
}

static volatile LONG ran;
static DWORD WINAPI counts(void *p) {
    (void)p;
    InterlockedIncrement(&ran);
    return 0;
}
static void t_tid(void) {
    DWORD code = 0;
    FAULT_CODE(code, CreateThread(NULL, 0, counts, NULL, 0, (DWORD *)nowhere));
    Sleep(200);
    printf("observe T-tid: 0x%lX, the thread %s\n", code, ran ? "runs" : "does not run");
    check(run(counts, NULL) != NULL, "T-tid the next thread starts");
}

// Threads that become fibers and end as they are.
static DWORD WINAPI converts(void *p) { return ConvertThreadToFiber(p) != NULL; }
static DWORD WINAPI deletes_nothing(void *p) {
    DWORD code = 0;
    (void)p;
    FAULT_CODE(code, DeleteFiber(NULL));
    return code;
}
static void t_fiber(void) {
    SIZE_T before = 0;
    for (int i = 0; i < 110; i++) {
        if (i == 10)
            before = heap_blocks();
        join(run(converts, NULL));
    }
    int stay = (int)(heap_blocks() - before);
    if (stay > 20)
        printf("  100 threads leave %d blocks\n", stay);
    check(stay <= 20, "T-fiber a thread that ends frees its fiber");
    // NULL is no fiber, also for a thread that is none itself (run B30).
    DWORD end = 1;
    HANDLE t = run(deletes_nothing, NULL);
    WaitForSingleObject(t, 20000);
    GetExitCodeThread(t, &end);
    check(end == EXCEPTION_ACCESS_VIOLATION, "T-fiber DeleteFiber of nothing");
}

// Run B27.
static void t_answers(void) {
    HMODULE k = GetModuleHandleW(L"kernelbase.dll");
    HANDLE me = GetCurrentThread(), self = GetCurrentProcess();
    ULONG size = 0;
    SetThreadStackGuarantee(&size);
    size = 1;
    check(SetThreadStackGuarantee(&size) && size == 0, "T-answers there was no guarantee");
    size = 20000;
    check(SetThreadStackGuarantee(&size) && size == (sizeof(void *) == 8 ? 8192 : 4096), "T-answers the least one");
    size = 100;
    check(SetThreadStackGuarantee(&size) && size == 20480, "T-answers whole pages");
    size = 0;
    check(SetThreadStackGuarantee(&size) && size == 20480, "T-answers it does not shrink");
    size = 0x7FFFFFFF;
    FAILS(87, SetThreadStackGuarantee(&size));
    check(SetThreadPriority(me, -16) && GetThreadPriority(me) == THREAD_PRIORITY_IDLE, "T-answers priority -16");
    check(SetThreadPriority(me, 16) && GetThreadPriority(me) == THREAD_PRIORITY_TIME_CRITICAL, "T-answers priority 16");
    SetThreadPriority(me, 0);
    FAILS(87, SetThreadPriority(me, 3));
    SetLastError(777);
    check(FlsGetValue(100) == NULL && GetLastError() == 0, "T-answers FlsGetValue of an index nobody has");
    FAILS(87, FlsGetValue(5000));
    FAILS(87, TlsFree(1000));
    PVOID(WINAPI * get2)(DWORD) = (PVOID(WINAPI *)(DWORD))(void *)GetProcAddress(k, "TlsGetValue2");
    if (get2) {
        SetLastError(777);
        get2(5000);
        check(GetLastError() == 777, "T-answers TlsGetValue2 leaves the last error");
    }
    PROCESSOR_NUMBER n = {.Number = 0, .Reserved = 1};
    FAILS(87, SetThreadIdealProcessorEx(me, &n, NULL));
    FAILS(87, SetThreadIdealProcessor(me, 65) != MAXDWORD);
    FAILS(sizeof(void *) == 8 ? 998 : 87, GetThreadGroupAffinity(me, NULL));
    HANDLE ended = run(counts, NULL);
    WaitForSingleObject(ended, 5000);
    check(TerminateThread(ended, 3), "T-answers TerminateThread of one that ended");
    CloseHandle(ended);
    USHORT groups = 1;
    FAILS(998, GetProcessGroupAffinity(self, &groups, NULL));
    BOOL(WINAPI * mode)(HANDLE, DWORD *) = (BOOL(WINAPI *)(HANDLE, DWORD *))(void *)GetProcAddress(k, "QueryProcessAffinityUpdateMode");
    check(mode(self, NULL), "T-answers QueryProcessAffinityUpdateMode into nothing");
    ULONG bytes = 0;
    check(QueryIdleProcessorCycleTime(&bytes, NULL) && bytes >= 8 && bytes % 8 == 0, "T-answers the size of the idle times");
    FAILS(998, GetThreadContext(me, NULL));
    // A name of 32,766 characters is the longest.
    static WCHAR name[32768];
    SetName set = (SetName)(void *)GetProcAddress(k, "SetThreadDescription");
    for (int i = 0; i < 32767; i++)
        name[i] = L'c';
    check(set(me, name) == (HRESULT)0xD0000106, "T-answers a name of 32,767 characters");
    name[32766] = 0;
    check(set(me, name) >= 0, "T-answers a name of 32,766 characters");
    set(me, NULL);
}

// ------------------------------------------------------------ processes

static void *start_text[2][2];
static DWORD WINAPI asks_start(void *p) {
    STARTUPINFOA si;
    ready();
    GetStartupInfoA(&si);
    ((void **)p)[0] = si.lpDesktop, ((void **)p)[1] = si.lpTitle;
    return 0;
}
static void p_start_child(void) {
    HANDLE t[2] = {run(asks_start, start_text[0]), run(asks_start, start_text[1])};
    Sleep(1);
    go = 1;
    join(t[0]), join(t[1]);
    check(start_text[0][0] == start_text[1][0] && start_text[0][1] == start_text[1][1], "P-start one text for all");
}
static void p_start(void) {
    int bad = 0;
    for (int i = 0; i < 40 && !bad; i++) {
        char self[MAX_PATH];
        DWORD code = 1;
        GetModuleFileNameA(NULL, self, MAX_PATH);
        HANDLE p = start_with((char[]){"x P-start-child"}, self);
        WaitForSingleObject(p, 20000);
        GetExitCodeProcess(p, &code);
        CloseHandle(p);
        bad = code != 0;
    }
    check(!bad, "P-start forty processes");
}

typedef HRESULT(WINAPI *Register)(const WCHAR *, DWORD);
typedef HRESULT(WINAPI *Settings)(HANDLE, WCHAR *, DWORD *, DWORD *);
static Settings settings;
static DWORD WINAPI asks_settings(void *p) {
    WCHAR line[100];
    DWORD n = 100, flags = 0;
    HRESULT r = settings(GetCurrentProcess(), line, &n, &flags);
    *(int *)p = r == S_OK && !wcscmp(line, L"-again") && flags == 1;
    return 0;
}
static void p_restart(void) {
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    Register reg = (Register)(void *)GetProcAddress(k, "RegisterApplicationRestart");
    settings = (Settings)(void *)GetProcAddress(k, "GetApplicationRestartSettings");
    DWORD code = 0, n = 100, flags;
    int ok = 0;
    check(reg(L"-again", 1) == S_OK, "P-restart registered");
    HRESULT r = 0;
    FAULT_CODE(code, r = settings(GetCurrentProcess(), (WCHAR *)nowhere, &n, &flags));
    printf("observe P-restart: a bad buffer: exception 0x%lX, result 0x%lX\n", code, r);
    HANDLE t = run(asks_settings, &ok);
    DWORD w = WaitForSingleObject(t, 3000);
    check(w == WAIT_OBJECT_0 && ok, "P-restart the next call ends and answers");
}

static DWORD WINAPI loads(void *p) {
    while (!stop) {
        HMODULE m = LoadLibraryW((const WCHAR *)p);
        FreeLibrary(m);
    }
    return 0;
}
static const WCHAR loaded[] = L"version.dll";
static int torn;
static void asks_module(HMODULE m) {
    WCHAR text[MAX_PATH];
    MODULEINFO info;
    DWORD n = GetModuleBaseNameW(GetCurrentProcess(), m, text, MAX_PATH);
    torn |= n && _wcsicmp(text, loaded);
    n = GetModuleFileNameExW(GetCurrentProcess(), m, text, MAX_PATH);
    torn |= n && (n < 12 || _wcsicmp(text + n - 11, loaded));
    torn |= GetModuleInformation(GetCurrentProcess(), m, &info, sizeof info) && info.lpBaseOfDll != (void *)m;
}
// The module goes, and others come, when its name is first written.
static HMODULE going_module;
static void frees_module(void) {
    FreeLibrary(going_module);
    LoadLibraryW(L"avrt.dll"), LoadLibraryW(L"cabinet.dll"), LoadLibraryW(L"wtsapi32.dll");
}
static void p_module_goes(void) {
    WCHAR *page = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    for (int full = 0; full < 2; full++) {
        going_module = LoadLibraryW(loaded);
        on_touch((BYTE *)page, frees_module);
        DWORD n = full ? GetModuleFileNameExW(GetCurrentProcess(), going_module, page, MAX_PATH)
                       : GetModuleBaseNameW(GetCurrentProcess(), going_module, page, MAX_PATH);
        if (touched) {
            // Nothing touched it here: the answer is an error.
            touched = NULL;
            check(!n, "P-module no name in a page that is closed");
            FreeLibrary(going_module);
            continue;
        }
        check(n >= 11 && !_wcsicmp(page + n - 11, loaded), full ? "P-module the path of a module that goes" : "P-module the name of a module that goes");
    }
}
static volatile DWORD asked_code;
static DWORD WINAPI asks(void *m) {
    DWORD code = 0;
    while (!stop && !code)
        FAULT_CODE(code, asks_module((HMODULE)m));
    asked_code |= code;
    return 0;
}
static void p_module(void) {
    p_module_goes();
    HMODULE m = LoadLibraryW(loaded);
    DWORD code = 0;
    FreeLibrary(m);
    HANDLE t[6];
    for (int i = 0; i < 6; i++)
        t[i] = i < 2 ? run(loads, (void *)loaded) : run(asks, m);
    ULONGLONG until = GetTickCount64() + 4000;
    while (GetTickCount64() < until && !code && !torn) {
        FAULT_CODE(code, asks_module(m));
        code |= asked_code;
    }
    stop = 1;
    if (code)
        printf("  the exception 0x%lX\n", code);
    check(!code, "P-module no exception");
    check(!torn, "P-module another name than the module's");
    for (int i = 0; i < 6; i++)
        join(t[i]);
}

static DWORD WINAPI loads_once(void *p) {
    (void)p;
    return LoadLibraryW(L"version.dll") != NULL;
}
static void p_list(void) {
    DWORD code = 0, n;
    BOOL ok = 5;
    FAULT_CODE(code, ok = EnumProcessModules(GetCurrentProcess(), (HMODULE *)nowhere, 4096, &n));
    printf("observe P-list: a bad list: exception 0x%lX, result %d, error %lu\n", code, ok, ok ? 0 : GetLastError());
    HANDLE t = run(loads_once, NULL);
    check(WaitForSingleObject(t, 3000) == WAIT_OBJECT_0, "P-list LoadLibrary goes on");
}

// ------------------------------------------------------------ code that is written

static BYTE *code_page;
static volatile LONG patch_failed;
static DWORD WINAPI patches(void *p) {
    BYTE b = 0x90;
    SIZE_T put;
    ready();
    for (int i = 0; i < 4000; i++)
        if (!WriteProcessMemory(GetCurrentProcess(), code_page + (ULONG_PTR)p, &b, 1, &put) || put != 1)
            InterlockedIncrement(&patch_failed);
    return 0;
}
static void w_patch(void) {
    DWORD old;
    MEMORY_BASIC_INFORMATION m;
    code_page = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    VirtualProtect(code_page, 4096, PAGE_EXECUTE_READ, &old);
    HANDLE t[2] = {run(patches, NULL), run(patches, (void *)100)};
    go = 1;
    join(t[0]), join(t[1]);
    VirtualQuery(code_page, &m, sizeof m);
    printf("observe W-patch: %s writes fail, the page is %s\n", patch_failed ? "some" : "no",
           m.Protect == PAGE_EXECUTE_READ ? "as it was" : "another");
}
static void w_stays(void) {
    MEMORY_BASIC_INFORMATION m;
    w_patch();
    VirtualQuery(code_page, &m, sizeof m);
    check(m.Protect == PAGE_EXECUTE_READ, "W-stays the page has the protection it had");
}

// Run B27: a child, its exit code; -1 and the error for none.
static DWORD child_of(const WCHAR *app, WCHAR *line, void *environment, DWORD flags, const WCHAR *directory) {
    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0;
    if (!CreateProcessW(app, line, NULL, NULL, FALSE, flags, environment, directory, &si, &pi))
        return MAXDWORD;
    WaitForSingleObject(pi.hProcess, 20000);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
    return code;
}
static void p_child(void) { Sleep(1); }
typedef HRESULT(WINAPI *Wer)(const WCHAR *, void *);
static void p_answers(void) {
    static WCHAR self[MAX_PATH], text[MAX_PATH], long_line[40001];
    WCHAR line[] = L"x P-child", blank[] = L"  ", none[] = L"";
    HANDLE me = GetCurrentProcess();
    HMODULE k = GetModuleHandleW(L"kernelbase.dll");
    PROCESS_INFORMATION pi;
    STARTUPINFOW si = {.cb = sizeof si};
    DWORD n;
    MODULEINFO info;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    // CreateProcess.
    FAILS(87, CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, NULL, &pi));
    FAILS(87, CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, NULL));
    FAILS(87, child_of(NULL, blank, NULL, 0, NULL) != MAXDWORD);
    FAILS(3, child_of(L"", none, NULL, 0, NULL) != MAXDWORD);
    FAILS(123, child_of(self, line, NULL, 0, L"") != MAXDWORD);
    FAILS(87, child_of(self, line, NULL, 0x1800, NULL) != MAXDWORD);
    FAILS(87, child_of(self, line, L"NOTHING\0", CREATE_UNICODE_ENVIRONMENT, NULL) != MAXDWORD);
    for (int i = 0; i < 40000; i++)
        long_line[i] = L'c';
    FAILS(206, child_of(self, long_line, NULL, 0, NULL) != MAXDWORD);
    check(child_of(self, line, NULL, 0x2000, NULL) == 0, "P-answers a flag that is none");
    // Priorities.
    FAILS(87, SetPriorityClass(me, 0));
    check(SetPriorityClass(me, 0x21) && GetPriorityClass(me) == 0x20, "P-answers the class of 0x21");
    check(SetPriorityClass(me, 0x60) && GetPriorityClass(me) == 0x40, "P-answers the class of 0x60");
    check(SetPriorityClass(me, 0x8000) && SetPriorityClass(me, 0x100000) && GetPriorityClass(me) == 0x20, "P-answers the class in the background");
    FAILS(402, SetPriorityClass(me, 0x100000));
    check(SetPriorityClass(me, 0x200000), "P-answers the end of the background");
    // Attribute lists.
    SIZE_T size = 0, used;
    FAILS(122, InitializeProcThreadAttributeList(NULL, 2, 0, &size));
    check(size == (sizeof(void *) == 8 ? 72 : 44), "P-answers the size of a list for two");
    void *list = malloc(size), *old;
    HANDLE one = me;
    check(InitializeProcThreadAttributeList(list, 2, 0, &size), "P-answers a list for two");
    // With room in the list; a full one is asked for its room first, with 31 (runs B27, B28).
    FAILS(87, UpdateProcThreadAttribute(list, 0, 0x20002, &one, sizeof one, &old, NULL));
    FAILS(87, UpdateProcThreadAttribute(list, 0, 0x20002, &one, sizeof one, NULL, &used));
    // Modules: a name that is cut returns the room, with no error.
    SetLastError(777);
    check(GetModuleBaseNameW(me, k, text, 5) == 5 && !_wcsicmp(text, L"KERN") && GetLastError() == 777, "P-answers a name in 5 characters");
    check(GetModuleFileNameExW(me, k, text, 5) == 5 && wcslen(text) == 4 && GetLastError() == 777, "P-answers a path in 5 characters");
    check(GetModuleFileNameExA(me, k, (char *)text, 5) == 5 && strlen((char *)text) == 4, "P-answers an ANSI path in 5 characters");
    check(!GetModuleBaseNameW(me, k, text, 0) && GetLastError() == 777, "P-answers a name in no room");
    FAILS(87, GetModuleBaseNameA(me, k, (char *)text, 0));
    FAILS(299, GetModuleBaseNameW(me, k, NULL, 30));
    FAILS(299, GetModuleFileNameExW(me, k, (WCHAR *)nowhere, 30));
#ifdef _WIN64
    HMODULE all[4];
    FAILS(998, EnumProcessModules(me, all, sizeof all, NULL));
    FAILS(998, EnumProcessModules(me, NULL, sizeof all, &n));
    FAILS(998, EnumProcesses(&n, sizeof n, NULL));
    FAILS(998, GetModuleInformation(me, k, NULL, sizeof info));
#endif
    (void)info, (void)n;
    // The restart settings: the size without the line, and flags as given.
    typedef HRESULT(WINAPI * Settings)(HANDLE, WCHAR *, DWORD *, DWORD *);
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    HRESULT(WINAPI * keep)(const WCHAR *, DWORD) = (HRESULT(WINAPI *)(const WCHAR *, DWORD))(void *)GetProcAddress(k32, "RegisterApplicationRestart");
    Settings settings = (Settings)(void *)GetProcAddress(k32, "GetApplicationRestartSettings");
    DWORD room = 5, flags = 55;
    check(keep(L"again", 0x100) == S_OK, "P-answers a flag of 0x100");
    check(settings(me, text, &room, &flags) == (HRESULT)0x8007007A && room == 6 && flags == 0x100, "P-answers the restart line in 5 characters");
    check(settings(me, text, &room, &flags) == S_OK && !wcscmp(text, L"again"), "P-answers the restart line");
    // The modules of error reporting: once each, by name, case and context.
    Wer add = (Wer)(void *)GetProcAddress(k32, "WerRegisterRuntimeExceptionModule");
    Wer away = (Wer)(void *)GetProcAddress(k32, "WerUnregisterRuntimeExceptionModule");
    check(away != NULL, "P-answers WerUnregisterRuntimeExceptionModule");
    if (!away)
        return;
    check(add(L"C:\\a.dll", NULL) == S_OK && add(L"C:\\a.dll", NULL) == S_OK && add(L"C:\\a.dll", me) == S_OK, "P-answers three modules");
    check(away(L"C:\\A.dll", NULL) == (HRESULT)0x80070002, "P-answers a module in capitals");
    check(away(L"C:\\a.dll", NULL) == S_OK, "P-answers the module goes");
    check(away(L"C:\\a.dll", NULL) == (HRESULT)0x80070002, "P-answers it goes once");
    check(away(L"C:\\a.dll", me) == S_OK, "P-answers the one of the other context");
    check(away(NULL, NULL) == E_INVALIDARG, "P-answers a module without a name");
}

// A child whose handles have no place: it must not run.
static void p_mark(void) {
    HANDLE e = OpenEventW(EVENT_MODIFY_STATE, FALSE, L"m11-p-lost");
    if (e)
        SetEvent(e);
}
static void p_lost(void) {
    static WCHAR self[MAX_PATH];
    WCHAR line[] = L"x P-mark";
    STARTUPINFOW si = {.cb = sizeof si};
    DWORD code = 0;
    HANDLE e = CreateEventW(NULL, TRUE, FALSE, L"m11-p-lost");
    GetModuleFileNameW(NULL, self, MAX_PATH);
    FAULT_CODE(code, CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, (PROCESS_INFORMATION *)nowhere));
    check(code == 0xC0000005, "P-lost the bad place is an exception");
    check(WaitForSingleObject(e, 3000) == WAIT_TIMEOUT, "P-lost no child");
    CloseHandle(e);
}

// ------------------------------------------------------------ debug events

static void d_child(void) { Sleep(100); }
static void d_event(void) {
    char self[MAX_PATH], line[] = "x D-child";
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DEBUG_EVENT e;
    DWORD code = 0;
    GetModuleFileNameA(NULL, self, MAX_PATH);
    if (!CreateProcessA(self, line, NULL, NULL, FALSE, DEBUG_ONLY_THIS_PROCESS, NULL, NULL, &si, &pi)) {
        check(0, "D-event a process to debug");
        return;
    }
    FAULT_CODE(code, WaitForDebugEvent((DEBUG_EVENT *)nowhere, 10000));
    memset(&e, 0, sizeof e);
    BOOL ok = WaitForDebugEvent(&e, 1000);
    printf("observe D-event: exception 0x%lX, then %d with event %lu, error %lu\n", code, ok, e.dwDebugEventCode,
           ok ? 0 : GetLastError());
    TerminateProcess(pi.hProcess, 0);
}
static void d_place(void) {
    char self[MAX_PATH], line[] = "x D-child";
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DEBUG_EVENT e = {0};
    DWORD code = 0;
    FAILS(6, WaitForDebugEvent(NULL, 0));
    FAILS(6, WaitForDebugEvent((DEBUG_EVENT *)nowhere, 0));
    GetModuleFileNameA(NULL, self, MAX_PATH);
    if (!CreateProcessA(self, line, NULL, NULL, FALSE, DEBUG_ONLY_THIS_PROCESS, NULL, NULL, &si, &pi)) {
        check(0, "D-place a process to debug");
        return;
    }
    FAULT_CODE(code, WaitForDebugEvent(NULL, 10000));
    check(code == EXCEPTION_ACCESS_VIOLATION, "D-place no place for the event");
    check(WaitForDebugEvent(&e, 10000) && e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT, "D-place the event is still there");
    TerminateProcess(pi.hProcess, 0);
}

static void d_long(void) { Sleep(10000); }
static void NTAPI nothing(ULONG_PTR p) { (void)p; }
static DWORD WINAPI queues(void *thread) {
    for (int i = 0; i < 30; i++) {
        Sleep(100);
        QueueUserAPC(nothing, (HANDLE)thread, 0);
    }
    return 0;
}
static void d_apc(void) {
    static WCHAR self[MAX_PATH];
    WCHAR line[] = L"x D-long";
    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DEBUG_EVENT e;
    HANDLE me;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    if (!CreateProcessW(self, line, NULL, NULL, FALSE, DEBUG_ONLY_THIS_PROCESS, NULL, NULL, &si, &pi)) {
        check(0, "D-apc a process to debug");
        return;
    }
    check(WaitForDebugEvent(&e, 10000), "D-apc the first event");
    // It is not answered, so there is no other.
    DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &me, 0, FALSE, DUPLICATE_SAME_ACCESS);
    HANDLE t = run(queues, me);
    ULONGLONG begun = GetTickCount64();
    FAILS(121, WaitForDebugEvent(&e, 500));
    ULONGLONG took = GetTickCount64() - begun;
    if (took >= 1500)
        printf("  half a second took more than %d\n", (int)(took / 1000));
    check(took < 1500, "D-apc a wait of half a second");
    TerminateProcess(pi.hProcess, 0);
    join(t);
}

// ------------------------------------------------------------ the thread pool

static VOID CALLBACK waited(PVOID p, BOOLEAN late) { (void)late, InterlockedIncrement(p); }
static DWORD raised(void (*f)(void)) {
    DWORD code = 0;
    FAULT_CODE(code, f());
    return code;
}
static HANDLE an_event;
static LONG calls;
static void wait_into_nothing(void) { RegisterWaitForSingleObject(NULL, an_event, waited, &calls, 0, WT_EXECUTEONLYONCE); }
static void wait_into_wild(void) {
    RegisterWaitForSingleObject((HANDLE *)nowhere, an_event, waited, &calls, 0, WT_EXECUTEONLYONCE);
}
static void timer_into_nothing(void) { CreateTimerQueueTimer(NULL, NULL, waited, &calls, 10000, 0, 0); }
static void timer_into_wild(void) { CreateTimerQueueTimer((HANDLE *)nowhere, NULL, waited, &calls, 10000, 0, 0); }
static void k_answers(void) {
    HANDLE w = NULL, q, t = NULL, me = GetCurrentProcess();
    an_event = CreateEventW(NULL, 0, 0, NULL);
    FAILS(87, RegisterWaitForSingleObject(&w, NULL, waited, &calls, 0, 0));
    FAILS(87, RegisterWaitForSingleObject(&w, me, waited, &calls, 0, WT_EXECUTEONLYONCE));
    FAILS(87, RegisterWaitForSingleObject(&w, GetCurrentThread(), waited, &calls, 0, WT_EXECUTEONLYONCE));
    check(raised(wait_into_nothing) == EXCEPTION_ACCESS_VIOLATION, "K-answers a wait into nothing");
    check(raised(wait_into_wild) == EXCEPTION_ACCESS_VIOLATION, "K-answers a wait into a bad place");
    FAILS(6, UnregisterWait(NULL));
    FAILS(6, UnregisterWaitEx(NULL, NULL));
    FAILS(87, DeleteTimerQueueTimer(NULL, NULL, NULL));
    FAILS(6, DeleteTimerQueueEx(NULL, NULL));
    check(raised(timer_into_nothing) == EXCEPTION_ACCESS_VIOLATION, "K-answers a timer into nothing");
    q = CreateTimerQueue();
    check(CreateTimerQueueTimer(&t, q, waited, &calls, 10000, 0, 0), "K-answers a timer");
    FAILS(87, ChangeTimerQueueTimer(q, NULL, 1, 1));
    // No timer is in the default queue yet.
    FAILS(87, DeleteTimerQueueTimer(NULL, t, INVALID_HANDLE_VALUE));
    check(DeleteTimerQueueTimer(q, t, INVALID_HANDLE_VALUE), "K-answers a timer deleted");
    check(DeleteTimerQueueEx(q, INVALID_HANDLE_VALUE), "K-answers a queue deleted");
    HANDLE port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0);
    DWORD bytes = 5;
    ULONG_PTR key = 5;
    OVERLAPPED *o = (OVERLAPPED *)5;
    FAILS(258, GetQueuedCompletionStatus(port, &bytes, &key, &o, 0));
    check(bytes == 5 && key == 5 && !o, "K-answers nothing taken");
    OVERLAPPED_ENTRY entry;
    ULONG got = 7;
    FAILS(87, GetQueuedCompletionStatusEx(port, &entry, 0, &got, 0, 0));
    FAILS(258, GetQueuedCompletionStatusEx(port, &entry, 1, &got, 0, 0));
    check(!got, "K-answers none taken");
    FAILS(6, CreateIoCompletionPort(an_event, NULL, 0, 0));
    FAILS(87, CreateIoCompletionPort(INVALID_HANDLE_VALUE, port, 0, 0));
}

// ------------------------------------------------------------ process snapshots

static int regions(void) {
    MEMORY_BASIC_INFORMATION m;
    int n = 0;
    for (BYTE *at = 0; VirtualQuery(at, &m, sizeof m); at = (BYTE *)m.BaseAddress + m.RegionSize)
        n += m.State != MEM_FREE;
    return n;
}
static void n_lost(void) {
    DWORD code = 0;
    int before = regions();
    for (int i = 0; i < 20; i++)
        FAULT_CODE(code, PssCaptureSnapshot(GetCurrentProcess(), 0, 0, (HPSS *)nowhere));
    int more = regions() - before;
    if (more >= 20)
        printf("  20 snapshots without a place leave %d regions\n", more);
    check(more < 20, "N-lost a snapshot");
    HPSS s = NULL;
    check(!PssCaptureSnapshot(GetCurrentProcess(), 0, 0, &s), "N-lost a snapshot to copy");
    before = regions();
    for (int i = 0; i < 20; i++)
        FAULT_CODE(code, PssDuplicateSnapshot(GetCurrentProcess(), s, GetCurrentProcess(), (HPSS *)nowhere, 0));
    more = regions() - before;
    if (more >= 20)
        printf("  20 copies without a place leave %d regions\n", more);
    check(more < 20, "N-lost a copy");
    PssFreeSnapshot(GetCurrentProcess(), s);
    check(code == EXCEPTION_ACCESS_VIOLATION, "N-lost raises");
}

static HPSS volatile one_snapshot;
static HPSSWALK volatile one_marker;
static volatile LONG round_of, freed_snapshots, freed_markers;
static DWORD WINAPI frees(void *p) {
    (void)p;
    for (LONG i = 1; i <= 2000; i++) {
        while (round_of < i)
            YieldProcessor();
        DWORD code = 0;
        FAULT_CODE(code, InterlockedExchangeAdd(&freed_snapshots, !PssFreeSnapshot(GetCurrentProcess(), one_snapshot)));
        InterlockedIncrement(&go);
        while (go < 2)
            YieldProcessor();
        FAULT_CODE(code, InterlockedExchangeAdd(&freed_markers, !PssWalkMarkerFree(one_marker)));
        if (code)
            freed_markers = 100;
        InterlockedIncrement(&go);
        while (round_of == i && go < 4)
            YieldProcessor();
    }
    return 0;
}
static void n_free(void) {
    HANDLE t[2] = {run(frees, NULL), run(frees, NULL)};
    int twice = 0;
    for (LONG i = 1; i <= 2000; i++) {
        HPSS s = NULL;
        HPSSWALK w = NULL;
        PssCaptureSnapshot(GetCurrentProcess(), 0, 0, &s);
        PssWalkMarkerCreate(NULL, &w);
        one_snapshot = s, one_marker = w;
        freed_snapshots = freed_markers = go = 0;
        round_of = i;
        while (go < 4)
            YieldProcessor();
        twice += freed_snapshots != 1 || freed_markers != 1;
    }
    if (twice)
        printf("  %d of 2000 are not freed once\n", twice);
    check(!twice, "N-free");
    join(t[0]), join(t[1]);
}

// ------------------------------------------------------------ what a bad pointer leaves

static void bad_call(int which) {
    SECURITY_ATTRIBUTES *sa = (SECURITY_ATTRIBUTES *)nowhere;
    WCHAR line[] = L"x D-child";
    static WCHAR self[MAX_PATH];
    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    WCHAR *wild = (WCHAR *)nowhere;
    if (!*self)
        GetModuleFileNameW(NULL, self, MAX_PATH);
    switch (which) {
    case 0: CreateEventW(sa, 0, 0, L"an-event"); break;
    case 1: CreateMutexA(sa, 0, "a-mutex"); break;
    case 2: CreateSemaphoreA(sa, 0, 1, "a-semaphore"); break;
    case 3: CreateWaitableTimerW(sa, 0, L"a-timer"); break;
    case 4: CreateFileMappingA(INVALID_HANDLE_VALUE, sa, PAGE_READWRITE, 0, 4096, "a-section"); break;
    case 5: CreateJobObjectA(sa, "a-job"); break;
    case 6: CreateProcessW(self, line, sa, NULL, FALSE, 0, NULL, NULL, &si, &pi); break;
    case 7: CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, (STARTUPINFOW *)wild, &pi); break;
    case 8: CreateProcessW(self, wild, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi); break;
    case 9: CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, wild, &si, &pi); break;
    case 10: CreateProcessA("m11.exe", (char *)wild, NULL, NULL, FALSE, 0, NULL, NULL, (STARTUPINFOA *)&si, &pi); break;
    case 11: GetModuleFileNameExA(GetCurrentProcess(), NULL, (char *)wild, 100); break;
    case 12: GetMappedFileNameA(GetCurrentProcess(), (void *)bad_call, (char *)wild, 300); break;
    case 13: GetProcessImageFileNameW(GetCurrentProcess(), wild, 300); break;
    case 14: {
        DWORD n = 300;
        QueryFullProcessImageNameW(GetCurrentProcess(), 0, wild, &n);
        break;
    }
    case 15: OpenEventA(SYNCHRONIZE, FALSE, (char *)wild); break;
    case 16: PssWalkMarkerCreate(NULL, (HPSSWALK *)wild); break;
    case 17: timer_into_wild(); break;
    case 18: wait_into_wild(); break;
    case 19: PssCaptureSnapshot(GetCurrentProcess(), PSS_CAPTURE_HANDLES, 0, NULL); break;
    case 20: {
        DWORD n = 100000;
        GetLogicalProcessorInformation((SYSTEM_LOGICAL_PROCESSOR_INFORMATION *)wild, &n);
        break;
    }
    case 21: GetSystemFirmwareTable('RSMB', 0, wild, 100000); break;
    }
}
static void l_threads(void) {
    an_event = CreateEventW(NULL, 0, 0, NULL);
    static const char *const names[] = {
        "CreateEventW", "CreateMutexA", "CreateSemaphoreA", "CreateWaitableTimerW", "CreateFileMappingA",
        "CreateJobObjectA", "CreateProcessW (security)", "CreateProcessW (startup)",
        "CreateProcessW (line)", "CreateProcessW (directory)", "CreateProcessA (line)", "GetModuleFileNameExA",
        "GetMappedFileNameA", "GetProcessImageFileNameW", "QueryFullProcessImageNameW", "OpenEventA",
        "PssWalkMarkerCreate", "CreateTimerQueueTimer", "RegisterWaitForSingleObject",
        "PssCaptureSnapshot", "GetLogicalProcessorInformation", "GetSystemFirmwareTable",
    };
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++)
        leaves("L-threads", names[i], bad_call, i);
}

static void p_rights(void) {
    static const DWORD RIGHTS[] = {SYNCHRONIZE, PROCESS_TERMINATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_QUERY_INFORMATION};
    HANDLE me = GetCurrentProcess(), h;
    for (int i = 0; i < 4; i++) {
        DWORD code = 0;
        DuplicateHandle(me, me, me, &h, RIGHTS[i], FALSE, 0);
        SetLastError(777);
        DWORD id = GetProcessId(h), e = GetLastError();
        printf("P-rights: GetProcessId of a handle for 0x%lX: %s, error %lu\n", RIGHTS[i], id ? "a number" : "none", e);
        check(!id == (i < 2) && e == (i < 2 ? ERROR_ACCESS_DENIED : 777), "P-rights the number of a process");
        SetLastError(777);
        BOOL r = GetExitCodeProcess(h, &code);
        check(!r == (i < 2), "P-rights its exit code");
        CloseHandle(h);
    }
}

static const struct part parts[] = {
    {"M-count", m_count, ASKED},     {"M-guard", m_guard, ASKED},
    {"M-going", m_going, ASKED},     {"M-answers", m_answers, ASKED},
    {"M-odd", m_odd, ASKED},         {"S-barrier", s_barrier, ASKED},
    {"S-names", s_names, ASKED},     {"S-space", s_space, ASKED},
    {"S-hold", s_hold, ASKED},
    {"T-name", t_name, ASKED},       {"T-tid", t_tid, ASKED},
    {"T-answers", t_answers, ASKED}, {"T-fiber", t_fiber, ASKED},
    {"P-start", p_start, ASKED},     {"P-start-child", p_start_child, INNER},
    {"P-restart", p_restart, ASKED}, {"P-module", p_module, OWN},
    {"P-list", p_list, ASKED},       {"W-patch", w_patch, ASKED},     {"W-stays", w_stays, OWN},       {"D-place", d_place, OWN},
    {"P-answers", p_answers, ASKED}, {"P-child", p_child, INNER},
    {"P-lost", p_lost, OWN},         {"P-mark", p_mark, INNER},
    {"D-apc", d_apc, OWN},         {"D-long", d_long, INNER},
    {"D-event", d_event, ASKED},     {"D-child", d_child, INNER},
    {"K-answers", k_answers, ASKED}, {"P-rights", p_rights, OPEN},
    {"N-lost", n_lost, OWN},         {"N-free", n_free, OWN},
    {"L-threads", l_threads, OWN},
};
EDGES("m11_kernelbase_threads", parts)
