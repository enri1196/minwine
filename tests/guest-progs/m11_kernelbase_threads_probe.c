// level: crt
// link: psapi advapi32
// cflags: -fms-extensions
//
// M11, D1445, observation only: what Windows answers where kernelbase's functions for
// memory, waits, threads, processes and modules had to choose, each question guarded, so
// that a bad pointer says which exception it raises. It prints no addresses, numbers of
// processes, names of the machine or sizes that differ from one to the next. Both widths
// (m11_wow64_kernelbase_threads_probe.c includes this file).
#include "edges.h"

#include <psapi.h>
#include <stdlib.h>

static WCHAR big[70000];
static BYTE *half; // The last bytes of a page before one that is not there.
static HANDLE me;

#define HAVE(name) (p_##name || (printf("%s: not there\n", #name), 0))

// ------------------------------------------------------------ memory

static void memory(void) {
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, 10);
    for (int i = 0; i < 300; i++)
        GlobalLock(h);
    printf("memory: after 300 locks the count is %u\n", GlobalFlags(h) & GMEM_LOCKCOUNT);
    int n = 0;
    while (n < 400 && GlobalUnlock(h))
        n++;
    printf("memory: %d unlocks were true, then error %lu, count %u\n", n, GetLastError(), GlobalFlags(h) & GMEM_LOCKCOUNT);
    SAY("memory: GlobalUnlock of what is not locked", GlobalUnlock(h));
    GlobalLock(h);
    SAY("memory: GlobalReAlloc of a locked one, not moveable", GlobalReAlloc(h, 100000, 0));
    SAY("memory: GlobalReAlloc of a locked one, moveable", (h = GlobalReAlloc(h, 200000, GMEM_MOVEABLE)));
    printf("memory: its count is then %u\n", GlobalFlags(h) & GMEM_LOCKCOUNT);
    SAY("memory: GlobalDiscard of a locked one", GlobalReAlloc(h, 0, GMEM_MOVEABLE));
    SAY("memory: GlobalFree of a locked one", !GlobalFree(h));
    HLOCAL f = LocalAlloc(LMEM_FIXED, 10);
    SAY("memory: LocalLock of a fixed one", LocalLock(f));
    SAY("memory: LocalUnlock of a fixed one", LocalUnlock(f));
    SAY("memory: GlobalUnlock of a fixed one", GlobalUnlock(f));
    LocalFree(f);
    SAY("memory: LocalLock of nothing", LocalLock(NULL));
    SAY("memory: LocalUnlock of nothing", LocalUnlock(NULL));
    SAY_NUMBER("memory: LocalFlags of nothing", LocalFlags(NULL));
    SAY_NUMBER("memory: LocalSize of nothing", LocalSize(NULL));
    SAY("memory: LocalFree of nothing", LocalFree(NULL) == NULL);
    SAY("memory: GlobalHandle of nothing", GlobalHandle(NULL));
    SAY("memory: GlobalLock of a wild address", GlobalLock((HGLOBAL)nowhere));
    SAY("memory: GlobalAlloc of flags that are none", GlobalAlloc(0x8000, 10));
    h = GlobalAlloc(GMEM_MOVEABLE, 0);
    printf("memory: a moveable one of no bytes: flags 0x%X\n", GlobalFlags(h));
    SAY("memory: GlobalLock of it", GlobalLock(h));
    GlobalFree(h);
    SAY("memory: IsBadReadPtr of nothing, 0 bytes", IsBadReadPtr(NULL, 0));
    SAY("memory: IsBadReadPtr over the end of the addresses", IsBadReadPtr(&h, (UINT_PTR)-1));
    SAY("memory: IsBadReadPtr over an end", IsBadReadPtr(half, 100));
    SAY("memory: IsBadWritePtr of nothing, 0 bytes", IsBadWritePtr(NULL, 0));
    SAY("memory: IsBadStringPtrW of nothing, 0 characters", IsBadStringPtrW(NULL, 0));
    SAY("memory: IsBadCodePtr of nothing", IsBadCodePtr(NULL));
    SAY("memory: IsBadCodePtr of data", IsBadCodePtr((FARPROC)(void *)big));
    MEMORY_BASIC_INFORMATION m;
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(p, 4096, PAGE_READWRITE | PAGE_GUARD, &old);
    SAY("memory: IsBadReadPtr of a guard page, 0 bytes", IsBadReadPtr(p, 0));
    VirtualQuery(p, &m, sizeof m);
    printf("memory: which is then 0x%lX\n", m.Protect);
    SAY("memory: IsBadReadPtr of a guard page", IsBadReadPtr(p, 1));
    VirtualQuery(p, &m, sizeof m);
    printf("memory: which is then 0x%lX\n", m.Protect);
    SAY("memory: VirtualQuery with little room", VirtualQuery(p, &m, 8));
    SAY("memory: VirtualQuery into nothing", VirtualQuery(p, NULL, sizeof m));
    SAY("memory: VirtualProtect without a place for the old one", VirtualProtect(p, 4096, PAGE_READONLY, NULL));
    VirtualQuery(p, &m, sizeof m);
    printf("memory: which is then 0x%lX\n", m.Protect);
    SAY("memory: VirtualProtect of 0 bytes", VirtualProtect(p, 0, PAGE_READONLY, &old));
    SAY("memory: VirtualFree with a size and MEM_RELEASE", VirtualFree(p, 4096, MEM_RELEASE));
    SAY("memory: VirtualFree of nothing", VirtualFree(NULL, 0, MEM_RELEASE));
    SAY("memory: VirtualAlloc of 0 bytes", VirtualAlloc(NULL, 0, MEM_COMMIT, PAGE_READWRITE));
    SAY("memory: VirtualLock of what is not there", VirtualLock(nowhere, 1));
    SAY("memory: VirtualUnlock of what is not locked", VirtualUnlock(p, 1));
    BOOL low;
    HANDLE e = CreateEventW(NULL, 1, 0, NULL), r = CreateMemoryResourceNotification(LowMemoryResourceNotification);
    SAY("memory: CreateMemoryResourceNotification 2", CreateMemoryResourceNotification(2));
    SAY("memory: QueryMemoryResourceNotification of an event", QueryMemoryResourceNotification(e, &low));
    SAY("memory: QueryMemoryResourceNotification of nothing", QueryMemoryResourceNotification(NULL, &low));
    SAY("memory: QueryMemoryResourceNotification into nothing", QueryMemoryResourceNotification(r, NULL));
    SAY("memory: SetEvent of that object", SetEvent(r));
    HANDLE heaps[1];
    printf("memory: GetProcessHeaps for none says more than none: %d\n", GetProcessHeaps(0, NULL) > 0);
    heaps[0] = me;
    n = GetProcessHeaps(1, heaps) > 1;
    printf("memory: for one: %d, written %d\n", n, heaps[0] != me);
    SAY("memory: HeapSize of nothing", HeapSize(GetProcessHeap(), 0, NULL) != (SIZE_T)-1);
    SAY("memory: HeapValidate of nothing", HeapValidate(GetProcessHeap(), 0, NULL));
    SAY("memory: HeapDestroy of the process's heap", HeapDestroy(GetProcessHeap()));
}

// ------------------------------------------------------------ waits

static BOOL CALLBACK once_does(PINIT_ONCE o, PVOID p, PVOID *c) {
    (void)o, (void)c;
    return *(int *)p;
}
static void waits(void) {
    static const WCHAR *const NAMES[] = {L"", L"Global\\", L"Local\\", L"a\\b", L"Global\\a\\b", L"\\", L"Session\\0\\edges", L"local\\edges"};
    char what[90];
    for (int i = 0; i < 8; i++) {
        HANDLE h = NULL;
        sprintf(what, "waits: CreateEventW '%ls'", NAMES[i]);
        SAY(what, (h = CreateEventW(NULL, 0, 0, NAMES[i])));
        sprintf(what, "waits: OpenEventW '%ls'", NAMES[i]);
        SAY(what, OpenEventW(SYNCHRONIZE, 0, NAMES[i]));
        sprintf(what, "waits: CreateMutexA '%ls'", NAMES[i]);
        char a[60];
        sprintf(a, "%ls", NAMES[i]);
        SAY(what, CreateMutexA(NULL, 0, a));
        CloseHandle(h);
    }
    static const int LENGTHS[] = {258, 259, 260, 261, 300, 32000, 32766, 32767, 32768};
    for (int i = 0; i < 9; i++) {
        wmemset(big, 'n', LENGTHS[i])[LENGTHS[i]] = 0;
        static char a[33000];
        memset(a, 'm', LENGTHS[i]), a[LENGTHS[i]] = 0;
        sprintf(what, "waits: CreateEventW, a name of %d", LENGTHS[i]);
        SAY(what, CreateEventW(NULL, 0, 0, big));
        sprintf(what, "waits: CreateEventA, a name of %d", LENGTHS[i]);
        SAY(what, CreateEventA(NULL, 0, 0, a));
    }
    SAY("waits: OpenEventW without a name", OpenEventW(SYNCHRONIZE, 0, NULL));
    SAY("waits: OpenMutexA without a name", OpenMutexA(SYNCHRONIZE, 0, NULL));
    SAY("waits: OpenSemaphoreW without a name", OpenSemaphoreW(SYNCHRONIZE, 0, NULL));
    SAY("waits: OpenFileMappingW without a name", OpenFileMappingW(FILE_MAP_READ, 0, NULL));
    SAY("waits: CreateEventExW, flags that are none", CreateEventExW(NULL, NULL, 0x80, EVENT_ALL_ACCESS));
    SAY("waits: CreateMutexExW, flags that are none", CreateMutexExW(NULL, NULL, 0x80, MUTEX_ALL_ACCESS));
    SAY("waits: CreateSemaphoreW, 2 of 1", CreateSemaphoreW(NULL, 2, 1, NULL));
    SAY("waits: CreateSemaphoreW, 0 of 0", CreateSemaphoreW(NULL, 0, 0, NULL));
    HANDLE s = CreateSemaphoreW(NULL, 0, 1, NULL);
    LONG before = 55;
    SAY("waits: ReleaseSemaphore by 0", ReleaseSemaphore(s, 0, &before));
    SAY("waits: ReleaseSemaphore by 2", ReleaseSemaphore(s, 2, &before));
    printf("waits: the count before is %ld\n", before);
    SAY("waits: ReleaseSemaphore into a bad place", ReleaseSemaphore(s, 1, (LONG *)nowhere));
    printf("waits: whether it was released: %d\n", WaitForSingleObject(s, 0) == WAIT_OBJECT_0);
    HANDLE two[65] = {s, s};
    SAY_NUMBER("waits: WaitForMultipleObjects for all of the same twice", WaitForMultipleObjects(2, two, TRUE, 0));
    SAY_NUMBER("waits: WaitForMultipleObjects for one of the same twice", WaitForMultipleObjects(2, two, FALSE, 0));
    for (int i = 0; i < 65; i++)
        two[i] = s;
    SAY_NUMBER("waits: WaitForMultipleObjects for none", WaitForMultipleObjects(0, two, FALSE, 0));
    SAY_NUMBER("waits: WaitForMultipleObjects for 65", WaitForMultipleObjects(65, two, FALSE, 0));
    SAY_NUMBER("waits: WaitForMultipleObjects from a bad place", WaitForMultipleObjects(2, (HANDLE *)nowhere, FALSE, 0));
    SAY_NUMBER("waits: WaitForSingleObject for nothing", WaitForSingleObject(NULL, 0));
    INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    BOOL pending = 5;
    SAY("waits: InitOnceBeginInitialize, a bad place for pending", InitOnceBeginInitialize(&once, 0, (BOOL *)nowhere, NULL));
    SAY("waits: the same again, only asked", InitOnceBeginInitialize(&once, INIT_ONCE_CHECK_ONLY, &pending, NULL));
    printf("waits: the once has begun: %d\n", ((ULONG_PTR)once.Ptr & 3) != 0);
    once = (INIT_ONCE)INIT_ONCE_STATIC_INIT;
    void *context = NULL;
    SAY("waits: InitOnceBeginInitialize without pending", InitOnceBeginInitialize(&once, 0, NULL, &context));
    once = (INIT_ONCE)INIT_ONCE_STATIC_INIT;
    SAY("waits: InitOnceBeginInitialize with odd flags", InitOnceBeginInitialize(&once, 8, &pending, &context));
    SAY("waits: InitOnceBeginInitialize, checked and in parallel", InitOnceBeginInitialize(&once, 3, &pending, &context));
    SAY("waits: InitOnceComplete of what has not begun", InitOnceComplete(&once, 0, NULL));
    InitOnceBeginInitialize(&once, 0, &pending, &context);
    SAY("waits: InitOnceComplete with a context at an odd address", InitOnceComplete(&once, 0, (void *)5));
    SAY("waits: InitOnceComplete with odd flags", InitOnceComplete(&once, 1, NULL));
    SAY("waits: InitOnceComplete, failed", InitOnceComplete(&once, INIT_ONCE_INIT_FAILED, NULL));
    int no = 0, yes = 1;
    SAY("waits: InitOnceExecuteOnce that fails", InitOnceExecuteOnce(&once, once_does, &no, &context));
    SAY("waits: InitOnceExecuteOnce that does it", InitOnceExecuteOnce(&once, once_does, &yes, &context));
    PROC(BOOL(WINAPI *)(void *, LONG, LONG), InitializeSynchronizationBarrier);
    PROC(BOOL(WINAPI *)(void *, DWORD), EnterSynchronizationBarrier);
    PROC(BOOL(WINAPI *)(void *), DeleteSynchronizationBarrier);
    if (HAVE(InitializeSynchronizationBarrier)) {
        ULONG_PTR b[16];
        SAY("waits: a barrier for none", p_InitializeSynchronizationBarrier(b, 0, 0));
        SAY("waits: a barrier for -1", p_InitializeSynchronizationBarrier(b, -1, 0));
        SAY("waits: a barrier that spins -2 times", p_InitializeSynchronizationBarrier(b, 1, -2));
        SAY("waits: a barrier for one", p_InitializeSynchronizationBarrier(b, 1, -1));
        SAY("waits: that enters", p_EnterSynchronizationBarrier(b, 0));
        SAY("waits: with odd flags", p_EnterSynchronizationBarrier(b, 0x80));
        SAY("waits: and deletes it", p_DeleteSynchronizationBarrier(b));
        SAY("waits: enters what was deleted", p_EnterSynchronizationBarrier(b, 0));
        SAY("waits: deletes it again", p_DeleteSynchronizationBarrier(b));
    }
    LARGE_INTEGER due = {.QuadPart = -1};
    HANDLE t = CreateWaitableTimerW(NULL, 0, NULL);
    SAY("waits: SetWaitableTimer without a time", SetWaitableTimer(t, NULL, 0, NULL, NULL, 0));
    SAY("waits: SetWaitableTimer, a negative period", SetWaitableTimer(t, &due, -1, NULL, NULL, 0));
    SAY("waits: CancelWaitableTimer of an event", CancelWaitableTimer(CreateEventW(NULL, 0, 0, NULL)));
    SAY_NUMBER("waits: SleepEx 0", SleepEx(0, TRUE));
    CRITICAL_SECTION cs;
    SAY("waits: InitializeCriticalSectionEx with odd flags", InitializeCriticalSectionEx(&cs, 0, 0x00800000));
    SAY("waits: InitializeCriticalSectionEx, a spin count of all bits", InitializeCriticalSectionEx(&cs, 0xFFFFFFFF, 0));
}

// ------------------------------------------------------------ threads

static DWORD WINAPI short_one(void *p) {
    (void)p;
    return 7;
}
static DWORD WINAPI guarantee(void *p) {
    static const ULONG BYTES[] = {0, 1, 0, 4096, 0, 20000, 0, 8192, 0, 100, 0, 200000, 0, 0x7FFFFFFF, 0};
    (void)p;
    for (int i = 0; i < 15; i++) {
        ULONG n = BYTES[i];
        SetLastError(777);
        BOOL r = SetThreadStackGuarantee(&n);
        printf("threads: SetThreadStackGuarantee %lu: %d, error %lu, was %lu\n", BYTES[i], r, GetLastError(), n);
    }
    SAY("threads: SetThreadStackGuarantee of nothing", SetThreadStackGuarantee(NULL));
    return 0;
}
typedef HRESULT(WINAPI *SetName)(HANDLE, const WCHAR *);
typedef HRESULT(WINAPI *GetName)(HANDLE, WCHAR **);
static DWORD WINAPI value2(void *p) {
    PROC(void *(WINAPI *)(DWORD), TlsGetValue2);
    PROC(void *(WINAPI *)(DWORD), FlsGetValue2);
    (void)p;
    DWORD t = TlsAlloc(), f = FlsAlloc(NULL);
    SAY("threads: TlsGetValue of an empty one", !TlsGetValue(t));
    SAY("threads: TlsGetValue 5000", TlsGetValue(5000));
    SAY("threads: TlsGetValue 1087", !TlsGetValue(1087));
    SAY("threads: TlsGetValue 1088", TlsGetValue(1088));
    SAY("threads: TlsSetValue 1088", TlsSetValue(1088, NULL));
    SAY("threads: TlsFree 1000, not allocated", TlsFree(1000));
    SAY("threads: TlsFree 1088", TlsFree(1088));
    SAY("threads: FlsGetValue of an empty one", !FlsGetValue(f));
    SAY("threads: FlsGetValue 5000", FlsGetValue(5000));
    SAY("threads: FlsGetValue 0", FlsGetValue(0));
    SAY("threads: FlsGetValue 100, not allocated", FlsGetValue(100));
    SAY("threads: FlsSetValue 5000", FlsSetValue(5000, NULL));
    SAY("threads: FlsSetValue 100, not allocated", FlsSetValue(100, NULL));
    SAY("threads: FlsFree 100, not allocated", FlsFree(100));
    SAY("threads: FlsFree 5000", FlsFree(5000));
    if (HAVE(TlsGetValue2)) {
        SAY("threads: TlsGetValue2 of an empty one", !p_TlsGetValue2(t));
        SAY("threads: TlsGetValue2 5000", p_TlsGetValue2(5000));
    }
    if (HAVE(FlsGetValue2)) {
        SAY("threads: FlsGetValue2 of an empty one", !p_FlsGetValue2(f));
        SAY("threads: FlsGetValue2 5000", p_FlsGetValue2(5000));
    }
    return 0;
}
static void threads(void) {
    char what[90];
    PROC(SetName, SetThreadDescription);
    PROC(GetName, GetThreadDescription);
    WCHAR *name = NULL;
    if (HAVE(SetThreadDescription)) {
        SAY_NUMBER("threads: GetThreadDescription of one without", p_GetThreadDescription(GetCurrentThread(), &name));
        printf("threads: a text: %s\n", name ? *name ? "one" : "an empty one" : "none");
        static const int LENGTHS[] = {0, 1, 32766, 32767, 32768, 40000, 65535, 65536, 65537};
        for (int i = 0; i < 9; i++) {
            wmemset(big, 'n', LENGTHS[i])[LENGTHS[i]] = 0;
            sprintf(what, "threads: SetThreadDescription of %d", LENGTHS[i]);
            SAY_NUMBER(what, p_SetThreadDescription(GetCurrentThread(), big));
            name = NULL;
            HRESULT r = p_GetThreadDescription(GetCurrentThread(), &name);
            printf("threads: read 0x%lX, %d characters\n", r, name ? (int)wcslen(name) : -1);
            LocalFree(name);
        }
        SAY_NUMBER("threads: SetThreadDescription of nothing", p_SetThreadDescription(GetCurrentThread(), NULL));
        SAY_NUMBER("threads: SetThreadDescription of no thread", p_SetThreadDescription(NULL, L"x"));
        name = (WCHAR *)big;
        SAY_NUMBER("threads: GetThreadDescription of no thread", p_GetThreadDescription(NULL, &name));
        printf("threads: the place is %s\n", name == big ? "untouched" : name ? "something else" : "nothing");
        SAY_NUMBER("threads: GetThreadDescription into nothing", p_GetThreadDescription(GetCurrentThread(), NULL));
    }
    join(run(guarantee, NULL));
    join(run(value2, NULL));
    static const DWORD IDEAL[] = {0, 31, 32, 63, 64, 65, 0xFFFFFFFF};
    for (int i = 0; i < 7; i++) {
        SetLastError(777);
        DWORD r = SetThreadIdealProcessor(GetCurrentThread(), IDEAL[i]);
        printf("threads: SetThreadIdealProcessor %lu: %s, error %lu\n", IDEAL[i], r == (DWORD)-1 ? "-1" : "a processor", GetLastError());
    }
    PROCESSOR_NUMBER ideal = {0, 0, 0}, was;
    SAY("threads: SetThreadIdealProcessorEx 0", SetThreadIdealProcessorEx(GetCurrentThread(), &ideal, &was));
    ideal.Number = 200;
    SAY("threads: SetThreadIdealProcessorEx 200", SetThreadIdealProcessorEx(GetCurrentThread(), &ideal, &was));
    ideal.Number = 0, ideal.Group = 5;
    SAY("threads: SetThreadIdealProcessorEx of group 5", SetThreadIdealProcessorEx(GetCurrentThread(), &ideal, &was));
    ideal.Group = 0, ideal.Reserved = 1;
    SAY("threads: SetThreadIdealProcessorEx, reserved 1", SetThreadIdealProcessorEx(GetCurrentThread(), &ideal, &was));
    SAY("threads: SetThreadIdealProcessorEx of nothing", SetThreadIdealProcessorEx(GetCurrentThread(), NULL, &was));
    SAY("threads: GetThreadIdealProcessorEx into nothing", GetThreadIdealProcessorEx(GetCurrentThread(), NULL));
    GROUP_AFFINITY g = {0};
    SAY("threads: GetThreadGroupAffinity into nothing", GetThreadGroupAffinity(GetCurrentThread(), NULL));
    SAY("threads: SetThreadGroupAffinity of nothing", SetThreadGroupAffinity(GetCurrentThread(), NULL, NULL));
    SAY("threads: SetThreadGroupAffinity without a processor", SetThreadGroupAffinity(GetCurrentThread(), &g, NULL));
    g.Mask = 1, g.Group = 5;
    SAY("threads: SetThreadGroupAffinity of group 5", SetThreadGroupAffinity(GetCurrentThread(), &g, NULL));
    g.Group = 0, g.Reserved[1] = 1;
    SAY("threads: SetThreadGroupAffinity, reserved 1", SetThreadGroupAffinity(GetCurrentThread(), &g, NULL));
    SAY("threads: SetThreadAffinityMask 0", SetThreadAffinityMask(GetCurrentThread(), 0));
    static const int PRIORITY[] = {-16, -15, -14, -8, -7, -3, -2, 2, 3, 6, 7, 14, 15, 16, 0x7FFFFFFF, 0x10000, 0x20000, 0x20000};
    for (int i = 0; i < 18; i++) {
        sprintf(what, "threads: SetThreadPriority %d", PRIORITY[i]);
        SAY(what, SetThreadPriority(GetCurrentThread(), PRIORITY[i]));
        printf("threads: GetThreadPriority %d\n", GetThreadPriority(GetCurrentThread()));
    }
    HANDLE t = CreateThread(NULL, 0, short_one, NULL, 0, NULL);
    WaitForSingleObject(t, 5000);
    SAY("threads: SuspendThread of one that ended", SuspendThread(t) != (DWORD)-1);
    SAY("threads: ResumeThread of one that ended", ResumeThread(t) != (DWORD)-1);
    SAY("threads: QueueUserAPC to one that ended", QueueUserAPC((PAPCFUNC)(void *)short_one, t, 0));
    SAY("threads: TerminateThread of one that ended", TerminateThread(t, 9));
    SAY("threads: GetThreadPriority of one that ended", GetThreadPriority(t) != THREAD_PRIORITY_ERROR_RETURN);
    SAY("threads: GetExitCodeThread into nothing", GetExitCodeThread(t, NULL));
    SAY("threads: GetThreadId of nothing", GetThreadId(NULL));
    SAY("threads: GetProcessIdOfThread of nothing", GetProcessIdOfThread(NULL));
    SAY("threads: OpenThread 0", OpenThread(THREAD_ALL_ACCESS, 0, 0));
    ULONG64 cycles;
    SAY("threads: QueryThreadCycleTime into nothing", QueryThreadCycleTime(GetCurrentThread(), NULL));
    SAY("threads: QueryThreadCycleTime of nothing", QueryThreadCycleTime(NULL, &cycles));
    SAY("threads: QueryProcessCycleTime into nothing", QueryProcessCycleTime(me, NULL));
    ULONG room = 0;
    SAY("threads: QueryIdleProcessorCycleTime for the size", QueryIdleProcessorCycleTime(&room, NULL));
    printf("threads: eight bytes for each processor: %d\n", room && room % 8 == 0);
    SAY("threads: QueryIdleProcessorCycleTime of nothing", QueryIdleProcessorCycleTime(NULL, NULL));
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    SAY("threads: GetThreadContext of oneself", GetThreadContext(GetCurrentThread(), &c));
    SAY("threads: GetThreadContext into nothing", GetThreadContext(GetCurrentThread(), NULL));
}

// ------------------------------------------------------------ fibers

static void *main_fiber;
static void WINAPI fiber(void *p) {
    printf("fibers: a new one's control words: %d\n", (p == (void *)5) + 2 * (GetCurrentFiber() != main_fiber));
#ifdef __x86_64__
    printf("fibers: MXCSR 0x%X\n", __builtin_ia32_stmxcsr());
#endif
    SwitchToFiber(main_fiber);
    DeleteFiber(GetCurrentFiber());
}
static DWORD WINAPI in_fibers(void *p) {
    (void)p;
    SAY("fibers: IsThreadAFiber before", IsThreadAFiber());
    SAY("fibers: ConvertFiberToThread of a thread", ConvertFiberToThread());
    SAY("fibers: ConvertThreadToFiberEx with odd flags", ConvertThreadToFiberEx(NULL, 0x10));
    SAY("fibers: ConvertThreadToFiber", (main_fiber = ConvertThreadToFiber(NULL)));
    SAY("fibers: IsThreadAFiber then", IsThreadAFiber());
    SAY("fibers: ConvertThreadToFiber again", ConvertThreadToFiber(NULL));
    SAY("fibers: CreateFiberEx with odd flags", CreateFiberEx(0, 0, 0x10, fiber, NULL));
    SAY("fibers: CreateFiberEx, commit over reserve", CreateFiberEx(0x40000, 0x10000, 0, fiber, NULL));
#ifdef __x86_64__
    __builtin_ia32_ldmxcsr(0x9FC0);
#endif
    void *f = CreateFiber(0, fiber, (void *)5);
    SwitchToFiber(f);
#ifdef __x86_64__
    printf("fibers: MXCSR back 0x%X\n", __builtin_ia32_stmxcsr());
#endif
    // The fiber that runs deletes itself: the thread ends.
    SwitchToFiber(f);
    printf("fibers: the thread goes on\n");
    return 3;
}
static void fibers(void) {
    HANDLE t = run(in_fibers, NULL);
    DWORD code = 0;
    WaitForSingleObject(t, 5000);
    GetExitCodeThread(t, &code);
    printf("fibers: a thread whose fiber deletes itself ends with %lu\n", code);
}

// ------------------------------------------------------------ processes

typedef HRESULT(WINAPI *Settings)(HANDLE, WCHAR *, DWORD *, DWORD *);
static void restart(void) {
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    Settings get = (Settings)(void *)GetProcAddress(k, "GetApplicationRestartSettings");
    HRESULT(WINAPI * reg)(const WCHAR *, DWORD) = (void *)GetProcAddress(k, "RegisterApplicationRestart");
    HRESULT(WINAPI * unreg)(void) = (void *)GetProcAddress(k, "UnregisterApplicationRestart");
    WCHAR line[20];
    DWORD n = 20, flags = 55;
    SAY_NUMBER("restart: settings of one that has not registered", get(me, line, &n, &flags));
    printf("restart: size %lu, flags %lu\n", n, flags);
    SAY_NUMBER("restart: unregister of one that has not", unreg());
    SAY_NUMBER("restart: register nothing", reg(NULL, 3));
    for (int step = 0; step < 2; step++) {
        static const DWORD ROOM[] = {0, 1, 5, 6, 7};
        for (int i = 0; i < 5; i++) {
            wmemset(line, '#', 19)[19] = 0;
            n = ROOM[i], flags = 55;
            HRESULT r = get(me, line, &n, &flags);
            printf("restart: room %lu: 0x%lX, size %lu, flags %lu, %s\n", ROOM[i], r, n, flags,
                   line[0] == '#' ? "untouched" : line[0] ? "a text" : "empty");
        }
        SAY_NUMBER("restart: without a buffer", get(me, NULL, &n, &flags));
        printf("restart: size %lu\n", n);
        SAY_NUMBER("restart: without a size", get(me, line, NULL, &flags));
        SAY_NUMBER("restart: without a place for the flags", get(me, line, (n = 20, &n), NULL));
        SAY_NUMBER("restart: of no process", get(NULL, line, &n, &flags));
        SAY_NUMBER("restart: into a bad place", get(me, (WCHAR *)nowhere, (n = 20, &n), &flags));
        SAY_NUMBER("restart: a bad place for the size", get(me, line, (DWORD *)nowhere, &flags));
        SAY_NUMBER("restart: a bad place for the flags", get(me, line, (n = 20, &n), (DWORD *)nowhere));
        SAY_NUMBER("restart: register a line", reg(L"-line", 1));
    }
    static const int LENGTHS[] = {1022, 1023, 1024, 1025, 2047, 2048};
    for (int i = 0; i < 6; i++) {
        char what[60];
        wmemset(big, 'l', LENGTHS[i])[LENGTHS[i]] = 0;
        sprintf(what, "restart: register a line of %d", LENGTHS[i]);
        SAY_NUMBER(what, reg(big, 0));
    }
    SAY_NUMBER("restart: register from a bad place", reg((WCHAR *)nowhere, 0));
    SAY_NUMBER("restart: flags of 0x100", reg(L"x", 0x100));

    HRESULT(WINAPI * wr)(const WCHAR *, void *) = (void *)GetProcAddress(k, "WerRegisterRuntimeExceptionModule");
    HRESULT(WINAPI * wu)(const WCHAR *, void *) = (void *)GetProcAddress(k, "WerUnregisterRuntimeExceptionModule");
    SAY_NUMBER("restart: WER, a module", wr(L"C:\\edges.dll", &n));
    SAY_NUMBER("restart: WER, the same again", wr(L"C:\\edges.dll", &n));
    SAY_NUMBER("restart: WER, the same with another context", wr(L"C:\\edges.dll", &flags));
    SAY_NUMBER("restart: WER, the same in capitals", wr(L"C:\\EDGES.DLL", &n));
    SAY_NUMBER("restart: WER, no name", wr(NULL, &n));
    SAY_NUMBER("restart: WER, an empty name", wr(L"", &n));
    SAY_NUMBER("restart: WER, a relative name", wr(L"edges.dll", &n));
    for (int i = 259; i < 262; i++) {
        wmemset(big, 'w', i)[i] = 0;
        SAY_NUMBER("restart: WER, a name of 259 and more", wr(big, &n));
        SAY_NUMBER("restart: WER, away with it", wu(big, &n));
    }
    SAY_NUMBER("restart: WER, away with the same", wu(L"C:\\edges.dll", &n));
    SAY_NUMBER("restart: WER, away with the same again", wu(L"C:\\edges.dll", &n));
    SAY_NUMBER("restart: WER, away with another context", wu(L"C:\\edges.dll", &restart));
    SAY_NUMBER("restart: WER, away with the one of the other context", wu(L"C:\\edges.dll", &flags));
    SAY_NUMBER("restart: WER, away in capitals", wu(L"C:\\EDGES.DLL", &n));
    SAY_NUMBER("restart: WER, away with no name", wu(NULL, &n));
    SAY_NUMBER("restart: WER, away with an empty name", wu(L"", &n));
}

static DWORD WINAPI ends_in(void *p) {
    Sleep((DWORD)(ULONG_PTR)p);
    TerminateProcess(GetCurrentProcess(), 99);
    return 0;
}
static void child(void) {
    STARTUPINFOW si;
    run(ends_in, (void *)5000);
    GetStartupInfoW(&si);
    WCHAR *e = GetEnvironmentStringsW();
    int n = 0;
    for (WCHAR *p = e; *p; p += wcslen(p) + 1)
        n++;
    printf("child: title '%ls', desktop %s, flags 0x%lX, show %u, x %lu, fill %lu, variables %s, EDGES %lu\n",
           si.lpTitle && !wcschr(si.lpTitle, '\\') ? si.lpTitle : L"(a path or none)", si.lpDesktop ? *si.lpDesktop ? "named" : "empty" : "none",
           si.dwFlags, si.wShowWindow, si.dwX, si.dwFillAttribute, n > 9 ? "many" : n ? "some" : "none",
           GetEnvironmentVariableW(L"EDGES", NULL, 0));
}
static WCHAR self[MAX_PATH];
static void starts(const char *what, const WCHAR *program, const WCHAR *line, DWORD flags, void *env, const WCHAR *at, STARTUPINFOW *si) {
    PROCESS_INFORMATION pi = {0};
    static WCHAR copy[70000];
    if (line)
        wcscpy(copy, line);
    char text[120];
    sprintf(text, "create: %s", what);
    SAY(text, CreateProcessW(program, line ? copy : NULL, NULL, NULL, TRUE, flags, env, at, si, &pi));
    if (pi.hProcess) {
        DWORD code = 0;
        ResumeThread(pi.hThread);
        WaitForSingleObject(pi.hProcess, 8000);
        GetExitCodeProcess(pi.hProcess, &code);
        printf("create: it ends with 0x%lX\n", code);
        CloseHandle(pi.hProcess), CloseHandle(pi.hThread);
    }
}
static void create(void) {
    STARTUPINFOW si = {.cb = sizeof si}, titled = {.cb = sizeof si, .lpTitle = L"a title", .dwX = 5, .wShowWindow = 3, .dwFillAttribute = 9};
    STARTUPINFOW all = {.cb = sizeof si, .dwFlags = STARTF_USESHOWWINDOW | STARTF_USEPOSITION, .wShowWindow = 3, .dwX = 5};
    STARTUPINFOW none = {0}, small = {.cb = 4}, larger = {.cb = sizeof si + 8}, reserved = {.cb = sizeof si, .lpReserved = L"r"};
    GetModuleFileNameW(NULL, self, MAX_PATH);
    static const WCHAR line[] = L"x child";
    starts("a child", self, line, 0, NULL, NULL, &si);
    starts("with a title", self, line, 0, NULL, NULL, &titled);
    starts("with a position and a way to show", self, line, 0, NULL, NULL, &all);
    starts("the startup's size 0", self, line, 0, NULL, NULL, &none);
    starts("the startup's size 4", self, line, 0, NULL, NULL, &small);
    starts("the startup's size too large", self, line, 0, NULL, NULL, &larger);
    starts("a reserved text", self, line, 0, NULL, NULL, &reserved);
    starts("no startup", self, line, 0, NULL, NULL, NULL);
    starts("no program and no line", NULL, NULL, 0, NULL, NULL, &si);
    starts("an empty line", NULL, L"", 0, NULL, NULL, &si);
    starts("a blank line", NULL, L"  ", 0, NULL, NULL, &si);
    starts("an empty program", L"", line, 0, NULL, NULL, &si);
    starts("a program that is not there", L"missing.exe", line, 0, NULL, NULL, &si);
    starts("a line whose program is not there", NULL, L"missing.exe a", 0, NULL, NULL, &si);
    starts("a line with one quote", NULL, L"\"missing.exe a", 0, NULL, NULL, &si);
    starts("a directory for a program", L"C:\\Windows", line, 0, NULL, NULL, &si);
    spill(L"text.exe", "no image", 8);
    spill(L"empty.exe", "", 0);
    starts("a text for a program", L"text.exe", line, 0, NULL, NULL, &si);
    starts("an empty file for a program", L"empty.exe", line, 0, NULL, NULL, &si);
    starts("a DLL for a program", L"C:\\Windows\\System32\\version.dll", line, 0, NULL, NULL, &si);
    starts("a missing directory", self, line, 0, NULL, L"missing", &si);
    starts("a file for a directory", self, line, 0, NULL, L"text.exe", &si);
    starts("an empty directory", self, line, 0, NULL, L"", &si);
    starts("new console and detached", self, line, CREATE_NEW_CONSOLE | DETACHED_PROCESS, NULL, NULL, &si);
    starts("two priorities", self, line, HIGH_PRIORITY_CLASS | IDLE_PRIORITY_CLASS, NULL, NULL, &si);
    starts("a flag that is none", self, line, 0x2000, NULL, NULL, &si);
    starts("an environment of nothing", self, line, CREATE_UNICODE_ENVIRONMENT, L"\0", NULL, &si);
    starts("an environment that begins with nothing", self, line, CREATE_UNICODE_ENVIRONMENT, L"\0EDGES=1\0", NULL, &si);
    starts("an environment of one", self, line, CREATE_UNICODE_ENVIRONMENT, L"EDGES=1\0", NULL, &si);
    starts("an environment without an =", self, line, CREATE_UNICODE_ENVIRONMENT, L"EDGES\0", NULL, &si);
    starts("an environment of bytes", self, line, 0, "EDGES=1\0", NULL, &si);
    starts("an environment at an odd address", self, line, 0, &"xEDGES=1\0"[1], NULL, &si);
    static const int LENGTHS[] = {32765, 32766, 32767, 32768, 40000};
    for (int i = 0; i < 5; i++) {
        char what[50];
        wcscpy(big, line);
        big[7] = ' ';
        wmemset(big + 8, 'a', LENGTHS[i] - 8)[LENGTHS[i] - 8] = 0;
        sprintf(what, "a line of %d", LENGTHS[i]);
        starts(what, self, big, 0, NULL, NULL, &si);
    }
    WCHAR fixed[] = L"x child";
    PROCESS_INFORMATION pi;
    SAY("create: no place for the answer", CreateProcessW(self, fixed, NULL, NULL, 0, 0, NULL, NULL, &si, NULL));
    SAY("create: a bad place for the answer", CreateProcessW(self, fixed, NULL, NULL, 0, 0, NULL, NULL, &si, (PROCESS_INFORMATION *)nowhere));
    SAY("create: a constant line", CreateProcessW(self, (WCHAR *)line, NULL, NULL, 0, 0, NULL, NULL, &si, &pi));
    Sleep(1000);
}

static void attributes(void) {
    SIZE_T n = 777, need = 0;
    static BYTE room[4000];
    LPPROC_THREAD_ATTRIBUTE_LIST list = (void *)room;
    SAY("attributes: the size for none", InitializeProcThreadAttributeList(NULL, 0, 0, &n));
    printf("attributes: the size for none is %d words\n", (int)(n / sizeof(void *)));
    SAY("attributes: the size for two", InitializeProcThreadAttributeList(NULL, 2, 0, &need));
    printf("attributes: the size for two is %d words\n", (int)(need / sizeof(void *)));
    SAY("attributes: odd flags", InitializeProcThreadAttributeList(list, 2, 1, &need));
    SAY("attributes: many", InitializeProcThreadAttributeList(NULL, 100, 0, &n));
    n = need - 1;
    SAY("attributes: too small a list", InitializeProcThreadAttributeList(list, 2, 0, &n));
    SAY("attributes: no size", InitializeProcThreadAttributeList(list, 2, 0, NULL));
    n = sizeof room;
    SAY("attributes: a list for two", InitializeProcThreadAttributeList(list, 2, 0, &n));
    printf("attributes: the size told is %s\n", n == need ? "what it needs" : n == sizeof room ? "as before" : "another");
    HANDLE parent = GetCurrentProcess(), two[2] = {parent, parent};
    DWORD64 policy = 0;
    SAY("attributes: update flags of 1", UpdateProcThreadAttribute(list, 1, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &parent, sizeof parent, NULL, NULL));
    SAY("attributes: a parent of a wrong size", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &parent, 1, NULL, NULL));
    SAY("attributes: a parent", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &parent, sizeof parent, NULL, NULL));
    SAY("attributes: a parent again", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &parent, sizeof parent, NULL, NULL));
    SAY("attributes: an unknown one", UpdateProcThreadAttribute(list, 0, 0x00020777, &parent, sizeof parent, NULL, NULL));
    SAY("attributes: handles, none", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, two, 0, NULL, NULL));
    SAY("attributes: handles, no address", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, NULL, sizeof two, NULL, NULL));
    SAY("attributes: mitigations without a value", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, NULL, 8, NULL, NULL));
    SAY("attributes: with a place for the old value", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &policy, 8, &policy, NULL));
    SAY("attributes: with a place for the size", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &policy, 8, NULL, &n));
    SAY("attributes: handles", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, two, sizeof two, NULL, NULL));
    SAY("attributes: a third", UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &policy, 8, NULL, NULL));
    SAY("attributes: deleted", (DeleteProcThreadAttributeList(list), 1));
    SAY("attributes: nothing deleted", (DeleteProcThreadAttributeList(NULL), 1));
    SAY("attributes: none in the list", UpdateProcThreadAttribute(NULL, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &parent, sizeof parent, NULL, NULL));
}

static void processes(void) {
    char what[90];
    static const DWORD CLASSES[] = {0, 1, 0x20, 0x21, 0x40, 0x60, 0x80, 0x4000, 0x8000, 0x200000, 0x100000, 0x100000, 0x20, 0x200000, 0x100, 0x20};
    for (int i = 0; i < 16; i++) {
        sprintf(what, "processes: SetPriorityClass 0x%lX", CLASSES[i]);
        SAY(what, SetPriorityClass(me, CLASSES[i]));
        printf("processes: GetPriorityClass 0x%lX\n", GetPriorityClass(me));
    }
    SAY("processes: GetPriorityClass of nothing", GetPriorityClass(NULL));
    DWORD level = 0, flags = 0;
    SAY("processes: GetHandleInformation of ourselves", GetHandleInformation(me, &flags));
    SAY("processes: GetHandleInformation of nothing", GetHandleInformation(NULL, &flags));
    HANDLE e = CreateEventW(NULL, 0, 0, NULL);
    SAY("processes: GetHandleInformation into nothing", GetHandleInformation(e, NULL));
    SAY("processes: SetHandleInformation, a mask of 4", SetHandleInformation(e, 4, 4));
    SAY("processes: SetHandleInformation, a flag outside the mask", SetHandleInformation(e, 1, 6));
    GetHandleInformation(e, &flags);
    printf("processes: its flags are then %lu\n", flags);
    SetHandleInformation(e, 2, 2);
    SAY("processes: CloseHandle of one that is protected", CloseHandle(e));
    SAY("processes: CloseHandle of ourselves", CloseHandle(me));
    SAY("processes: CloseHandle of nothing", CloseHandle(NULL));
    SAY("processes: DuplicateHandle into nothing", DuplicateHandle(me, e, me, NULL, 0, 0, DUPLICATE_SAME_ACCESS));
    SAY("processes: GetProcessShutdownParameters", GetProcessShutdownParameters(&level, &flags));
    printf("processes: level 0x%lX, flags %lu\n", level, flags);
    SAY("processes: GetProcessShutdownParameters into nothing", GetProcessShutdownParameters(NULL, NULL));
    static const DWORD LEVELS[] = {0, 0xFF, 0x100, 0x280, 0x3FF, 0x4FF, 0x500, 0x1000};
    for (int i = 0; i < 8; i++) {
        sprintf(what, "processes: SetProcessShutdownParameters 0x%lX", LEVELS[i]);
        SAY(what, SetProcessShutdownParameters(LEVELS[i], 0));
    }
    SAY("processes: SetProcessShutdownParameters, flags of 2", SetProcessShutdownParameters(0x280, 2));
    BOOL there;
    SAY("processes: CheckRemoteDebuggerPresent into nothing", CheckRemoteDebuggerPresent(me, NULL));
    SAY("processes: CheckRemoteDebuggerPresent of nothing", CheckRemoteDebuggerPresent(NULL, &there));
    SAY("processes: GetProcessPriorityBoost into nothing", GetProcessPriorityBoost(me, NULL));
    SAY("processes: GetExitCodeProcess into nothing", GetExitCodeProcess(me, NULL));
    SAY("processes: GetProcessTimes into nothing", GetProcessTimes(me, NULL, NULL, NULL, NULL));
    SAY("processes: GetProcessHandleCount into nothing", GetProcessHandleCount(me, NULL));
    SAY("processes: GetProcessAffinityMask into nothing", GetProcessAffinityMask(me, NULL, NULL));
    SAY("processes: SetProcessAffinityMask 0", SetProcessAffinityMask(me, 0));
    SAY("processes: OpenProcess 0", OpenProcess(PROCESS_QUERY_INFORMATION, 0, 0));
    SAY("processes: OpenProcess 4 for everything", OpenProcess(PROCESS_ALL_ACCESS, 0, 4));
    SAY("processes: GetProcessVersion 0", GetProcessVersion(0));
    SAY("processes: GetProcessId of nothing", GetProcessId(NULL));
    SAY("processes: DebugActiveProcess of ourselves", DebugActiveProcess(GetCurrentProcessId()));
    SAY("processes: DebugActiveProcess 0", DebugActiveProcess(0));
    SAY("processes: DebugActiveProcessStop of ourselves", DebugActiveProcessStop(GetCurrentProcessId()));
    SAY("processes: DebugSetProcessKillOnExit without anything to debug", DebugSetProcessKillOnExit(0));
    DEBUG_EVENT d;
    SAY("processes: WaitForDebugEvent without anything to debug", WaitForDebugEvent(&d, 0));
    SAY("processes: ContinueDebugEvent without anything to debug", ContinueDebugEvent(1, 1, DBG_CONTINUE));
    USHORT count = 0, group = 9;
    SAY("processes: GetProcessGroupAffinity without a place", GetProcessGroupAffinity(me, &count, NULL));
    printf("processes: the count is %u\n", count);
    count = 1;
    SAY("processes: GetProcessGroupAffinity for one, without a place", GetProcessGroupAffinity(me, &count, NULL));
    SAY("processes: GetProcessGroupAffinity without a count", GetProcessGroupAffinity(me, NULL, &group));
    PROC(BOOL(WINAPI *)(HANDLE, ULONG *, ULONG, ULONG *), GetProcessDefaultCpuSets);
    PROC(BOOL(WINAPI *)(HANDLE, const ULONG *, ULONG), SetProcessDefaultCpuSets);
    PROC(BOOL(WINAPI *)(HANDLE, DWORD *), QueryProcessAffinityUpdateMode);
    PROC(BOOL(WINAPI *)(HANDLE, DWORD), SetProcessAffinityUpdateMode);
    ULONG id = 0, need = 9;
    SAY("processes: GetProcessDefaultCpuSets, room for one", p_GetProcessDefaultCpuSets(me, &id, 1, &need));
    printf("processes: it needs %lu\n", need);
    SAY("processes: GetProcessDefaultCpuSets without a count", p_GetProcessDefaultCpuSets(me, &id, 1, NULL));
    SAY("processes: GetProcessDefaultCpuSets without a place", p_GetProcessDefaultCpuSets(me, NULL, 1, &need));
    SAY("processes: SetProcessDefaultCpuSets of nothing", p_SetProcessDefaultCpuSets(me, NULL, 0));
    SAY("processes: SetProcessDefaultCpuSets of one at no address", p_SetProcessDefaultCpuSets(me, NULL, 1));
    SAY("processes: SetProcessDefaultCpuSets of 0", p_SetProcessDefaultCpuSets(me, &id, 1));
    SAY("processes: QueryProcessAffinityUpdateMode into nothing", p_QueryProcessAffinityUpdateMode(me, NULL));
    SAY("processes: SetProcessAffinityUpdateMode 2", p_SetProcessAffinityUpdateMode(me, 2));
    SAY("processes: SetProcessAffinityUpdateMode 1", p_SetProcessAffinityUpdateMode(me, 1));
    SAY("processes: SetProcessAffinityUpdateMode 0", p_SetProcessAffinityUpdateMode(me, 0));
    SAY("processes: SetProcessAffinityUpdateMode 1 again", p_SetProcessAffinityUpdateMode(me, 1));
    DWORD m = 0;
    PROC(BOOL(WINAPI *)(HANDLE, int, void *, SIZE_T), GetProcessMitigationPolicy);
    PROC(BOOL(WINAPI *)(int, void *, SIZE_T), SetProcessMitigationPolicy);
    BYTE options[64];
    for (SIZE_T n = 0; n < 25; n += n < 4 ? 4 : n < 16 ? 1 : 4) {
        sprintf(what, "processes: the options mask of %d bytes", (int)n);
        SAY(what, p_GetProcessMitigationPolicy(me, 5, options, n));
    }
    SAY("processes: a mitigation of another process handle", p_GetProcessMitigationPolicy(NULL, 0, options, 8));
    SAY("processes: a mitigation of a wrong size of nothing", p_GetProcessMitigationPolicy(NULL, 0, options, 7));
    SAY("processes: a mitigation into nothing", p_GetProcessMitigationPolicy(me, 1, NULL, 4));
    SAY("processes: set a mitigation of nothing", p_SetProcessMitigationPolicy(1, NULL, 4));
    SAY("processes: set a mitigation 99", p_SetProcessMitigationPolicy(99, &m, 4));
    m = 1;
    SAY("processes: set dynamic code", p_SetProcessMitigationPolicy(2, &m, 4));
    m = 0;
    SAY("processes: take dynamic code back", p_SetProcessMitigationPolicy(2, &m, 4));
}

// ------------------------------------------------------------ modules

static void modules(void) {
    HMODULE k = GetModuleHandleW(L"kernelbase.dll"), list[4];
    static const DWORD ROOM[] = {0, 1, 2, 5, 13, 14, 15, 30};
    WCHAR w[60];
    char a[60];
    for (int i = 0; i < 8; i++) {
        wmemset(w, '#', 59)[59] = 0, memset(a, '#', 59), a[59] = 0;
        SetLastError(777);
        DWORD n = GetModuleBaseNameW(me, k, w, ROOM[i]);
        printf("modules, room %lu: GetModuleBaseNameW %lu, error %lu, '%ls'", ROOM[i], n, GetLastError(), w[0] == '#' ? L"#" : w);
        SetLastError(777);
        n = GetModuleBaseNameA(me, k, a, ROOM[i]);
        printf("; A %lu, error %lu, '%s'\n", n, GetLastError(), a[0] == '#' ? "#" : a);
        wmemset(w, '#', 59)[59] = 0, memset(a, '#', 59), a[59] = 0;
        SetLastError(777);
        n = GetModuleFileNameExW(me, k, w, ROOM[i]);
        printf("modules, room %lu: GetModuleFileNameExW %lu, error %lu, %d units", ROOM[i], n, GetLastError(), w[0] == '#' ? -1 : (int)wcslen(w));
        SetLastError(777);
        n = GetModuleFileNameExA(me, k, a, ROOM[i]);
        printf("; A %lu, error %lu, %d bytes\n", n, GetLastError(), a[0] == '#' ? -1 : (int)strlen(a));
        wmemset(w, '#', 59)[59] = 0, memset(a, '#', 59), a[59] = 0;
        SetLastError(777);
        n = GetMappedFileNameW(me, (void *)k, w, ROOM[i]);
        printf("modules, room %lu: GetMappedFileNameW %lu, error %lu, %d units", ROOM[i], n, GetLastError(), w[0] == '#' ? -1 : (int)wcslen(w));
        SetLastError(777);
        n = GetMappedFileNameA(me, (void *)k, a, ROOM[i]);
        printf("; A %lu, error %lu, %d bytes\n", n, GetLastError(), a[0] == '#' ? -1 : (int)strlen(a));
        DWORD size = ROOM[i];
        SetLastError(777);
        BOOL r = QueryFullProcessImageNameW(me, 0, w, &size);
        printf("modules, room %lu: QueryFullProcessImageNameW %d, error %lu, the size is %s", ROOM[i], r, GetLastError(),
               size == ROOM[i] ? "as before" : "another");
        SetLastError(777);
        n = GetProcessImageFileNameW(me, w, ROOM[i]);
        printf("; GetProcessImageFileNameW %s, error %lu\n", n ? "a name" : "0", GetLastError());
    }
    DWORD need = 0;
    MODULEINFO info;
    SAY("modules: EnumProcessModules, 0 bytes", EnumProcessModules(me, NULL, 0, &need));
    printf("modules: it needs some: %d\n", need > 0);
    SAY("modules: EnumProcessModules without a place for the size", EnumProcessModules(me, list, sizeof list, NULL));
    SAY("modules: EnumProcessModules at no address", EnumProcessModules(me, NULL, sizeof list, &need));
    SAY("modules: EnumProcessModules of nothing", EnumProcessModules(NULL, list, sizeof list, &need));
    SAY("modules: EnumProcessModulesEx, a filter of 4", EnumProcessModulesEx(me, list, sizeof list, &need, 4));
    SAY("modules: EnumProcesses, 0 bytes", EnumProcesses(NULL, 0, &need));
    SAY("modules: EnumProcesses without a place for the size", EnumProcesses((DWORD *)list, 4, NULL));
    SAY("modules: GetModuleInformation, a small one", GetModuleInformation(me, k, &info, 4));
    SAY("modules: GetModuleInformation into nothing", GetModuleInformation(me, k, NULL, sizeof info));
    SAY("modules: GetModuleInformation of no module", GetModuleInformation(me, (HMODULE)nowhere, &info, sizeof info));
    SAY("modules: GetModuleBaseNameW of no module", GetModuleBaseNameW(me, (HMODULE)nowhere, w, 50));
    SAY("modules: GetModuleFileNameExW of no module", GetModuleFileNameExW(me, (HMODULE)nowhere, w, 50));
    SAY("modules: GetModuleBaseNameW of no process", GetModuleBaseNameW(NULL, k, w, 50));
    SAY("modules: GetModuleFileNameExW of no process", GetModuleFileNameExW(NULL, k, w, 50));
    SAY("modules: GetModuleBaseNameW into nothing", GetModuleBaseNameW(me, k, NULL, 50));
    SAY("modules: GetModuleBaseNameW into a bad place", GetModuleBaseNameW(me, k, (WCHAR *)nowhere, 50));
    SAY("modules: GetModuleFileNameExW into a bad place", GetModuleFileNameExW(me, k, (WCHAR *)nowhere, 50));
    SAY("modules: GetMappedFileNameW of memory without a file", GetMappedFileNameW(me, VirtualAlloc(NULL, 1, MEM_COMMIT, 4), w, 50));
    SAY("modules: GetMappedFileNameW of nothing", GetMappedFileNameW(me, NULL, w, 50));
    HANDLE m = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL);
    SAY("modules: GetMappedFileNameW of a view of the pagefile", GetMappedFileNameW(me, MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0), w, 50));
    WCHAR kernel[MAX_PATH];
    GetModuleFileNameW(k, kernel, MAX_PATH);
    HANDLE f = CreateFileW(kernel, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    m = CreateFileMappingW(f, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL);
    void *view = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
    static WCHAR room[1000];
    SAY("modules: GetMappedFileNameW of a view of an image", GetMappedFileNameW(me, view, room, 1000));
    SAY("modules: GetDeviceDriverBaseNameW of nothing", GetDeviceDriverBaseNameW(NULL, w, 50));
    SAY("modules: GetDeviceDriverFileNameW of our memory", GetDeviceDriverFileNameW(w, w, 50));
    SAY("modules: GetWsChanges", GetWsChanges(me, (PSAPI_WS_WATCH_INFORMATION *)room, 100));
    SAY("modules: GetWsChanges of nothing", GetWsChanges(NULL, (PSAPI_WS_WATCH_INFORMATION *)room, 100));
    SAY("modules: GetProcessMemoryInfo, a small one", GetProcessMemoryInfo(me, (PROCESS_MEMORY_COUNTERS *)room, 10));
    SAY("modules: GetPerformanceInfo, a small one", GetPerformanceInfo((PERFORMANCE_INFORMATION *)room, 10));
    SAY("modules: QueryWorkingSetEx, a small one", QueryWorkingSetEx(me, room, 3));
}

// ------------------------------------------------------------ private namespaces

static void namespaces(void) {
    PROC(HANDLE(WINAPI *)(const WCHAR *, ULONG), CreateBoundaryDescriptorW);
    PROC(BOOL(WINAPI *)(HANDLE *, PSID), AddSIDToBoundaryDescriptor);
    PROC(HANDLE(WINAPI *)(SECURITY_ATTRIBUTES *, void *, const WCHAR *), CreatePrivateNamespaceW);
    PROC(HANDLE(WINAPI *)(void *, const WCHAR *), OpenPrivateNamespaceW);
    PROC(BOOLEAN(WINAPI *)(HANDLE, ULONG), ClosePrivateNamespace);
    SAY("namespaces: a boundary without a name", p_CreateBoundaryDescriptorW(NULL, 0));
    SAY("namespaces: a boundary with an empty name", p_CreateBoundaryDescriptorW(L"", 0));
    SAY("namespaces: a boundary with flags of 1", p_CreateBoundaryDescriptorW(L"b", 1));
    SAY("namespaces: a boundary with flags of 2", p_CreateBoundaryDescriptorW(L"b", 2));
    HANDLE b = p_CreateBoundaryDescriptorW(L"edges", 0), n = NULL, second = NULL;
    SAY("namespaces: without a SID", (n = p_CreatePrivateNamespaceW(NULL, b, L"alias")));
    BYTE sid[SECURITY_MAX_SID_SIZE];
    DWORD size = sizeof sid;
    CreateWellKnownSid(WinWorldSid, NULL, sid, &size);
    p_AddSIDToBoundaryDescriptor(&b, sid);
    SAY("namespaces: without an alias", p_CreatePrivateNamespaceW(NULL, b, NULL));
    SAY("namespaces: an empty alias", p_CreatePrivateNamespaceW(NULL, b, L""));
    SAY("namespaces: an alias with a backslash", p_CreatePrivateNamespaceW(NULL, b, L"a\\b"));
    SAY("namespaces: a bad alias", p_CreatePrivateNamespaceW(NULL, b, (WCHAR *)nowhere));
    SAY("namespaces: one", (n = p_CreatePrivateNamespaceW(NULL, b, L"alias2")));
    SAY("namespaces: opened under the same alias", p_OpenPrivateNamespaceW(b, L"alias2"));
    SAY("namespaces: opened under the alias in capitals", (second = p_OpenPrivateNamespaceW(b, L"ALIAS2")));
    SAY("namespaces: opened under the alias Global", p_OpenPrivateNamespaceW(b, L"Global"));
    SAY("namespaces: an event in it", CreateEventW(NULL, 0, 0, L"alias2\\event"));
    SAY("namespaces: an event in it, mixed letters", OpenEventW(SYNCHRONIZE, 0, L"Alias2\\event"));
    SAY("namespaces: an event with no name in it", CreateEventW(NULL, 0, 0, L"alias2\\"));
    SAY("namespaces: closed with flags of 2", p_ClosePrivateNamespace(n, 2));
    SAY("namespaces: closed", p_ClosePrivateNamespace(n, 0));
    SAY("namespaces: closed again", p_ClosePrivateNamespace(n, 0));
    SAY("namespaces: an event is no namespace", p_ClosePrivateNamespace(CreateEventW(NULL, 0, 0, NULL), 0));
    SAY("namespaces: nothing closed", p_ClosePrivateNamespace(NULL, 0));
    SAY("namespaces: the event after it is closed", CreateEventW(NULL, 0, 0, L"alias2\\event"));
}

// ------------------------------------------------------------ code that is written, snapshots

static void writes(void) {
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), b[8] = {1};
    MEMORY_BASIC_INFORMATION m;
    DWORD old;
    SIZE_T n;
    static const DWORD PAIRS[][2] = {{0x20, 0x04}, {0x20, 0x20}, {0x20, 0x02}, {0x20, 0x01}, {0x04, 0x02}, {0x02, 0x04}, {0x10, 0x10}, {0x08, 0x08}, {0x04, 0x104}};
    for (int i = 0; i < 9; i++) {
        VirtualProtect(p, 4096, PAIRS[i][0], &old), VirtualProtect(p + 4096, 4096, PAIRS[i][1], &old);
        n = 77;
        SetLastError(777);
        BOOL r = WriteProcessMemory(me, p + 4092, b, 8, &n);
        DWORD e = GetLastError();
        printf("writes: over pages 0x%lX and 0x%lX: %d, error %lu, %d bytes", PAIRS[i][0], PAIRS[i][1], r, e, (int)n);
        VirtualQuery(p, &m, sizeof m);
        printf("; then 0x%lX", m.Protect);
        VirtualQuery(p + 4096, &m, sizeof m);
        printf(" and 0x%lX\n", m.Protect);
        n = 77;
        SetLastError(777);
        r = ReadProcessMemory(me, p + 4092, b, 8, &n);
        e = GetLastError();
        printf("writes: read over them: %d, error %lu, %d bytes\n", r, e, (int)n);
    }
    VirtualProtect(p, 8192, PAGE_READWRITE, &old);
    SAY("writes: from a bad place", WriteProcessMemory(me, p, nowhere, 8, &n));
    SAY("writes: a bad place for the count", WriteProcessMemory(me, p, b, 8, (SIZE_T *)nowhere));
    SAY("writes: nothing", WriteProcessMemory(me, p, b, 0, &n));
    SAY("writes: nothing to a bad place", WriteProcessMemory(me, nowhere, b, 0, &n));
    SAY("writes: without a process", WriteProcessMemory(NULL, p, b, 8, &n));
    SAY("writes: read into a bad place", ReadProcessMemory(me, p, nowhere, 8, &n));
    SAY("writes: read from a bad place", ReadProcessMemory(me, nowhere, b, 8, &n));

    PROC(DWORD(WINAPI *)(HANDLE, DWORD, DWORD, void **), PssCaptureSnapshot);
    PROC(DWORD(WINAPI *)(HANDLE, void *), PssFreeSnapshot);
    PROC(DWORD(WINAPI *)(void *, int, void *, DWORD), PssQuerySnapshot);
    PROC(DWORD(WINAPI *)(const void *, void **), PssWalkMarkerCreate);
    PROC(DWORD(WINAPI *)(void *), PssWalkMarkerFree);
    void *s = NULL, *w = NULL;
    BYTE out[200];
    SAY_NUMBER("snapshots: into nothing", p_PssCaptureSnapshot(me, 0, 0, NULL));
    SAY_NUMBER("snapshots: into a bad place", p_PssCaptureSnapshot(me, 4, 0, (void **)nowhere));
    SAY_NUMBER("snapshots: one with nothing", p_PssCaptureSnapshot(me, 0, 0, &s));
    SAY_NUMBER("snapshots: a small question", p_PssQuerySnapshot(s, 0, out, 4));
    SAY_NUMBER("snapshots: a question into nothing", p_PssQuerySnapshot(s, 0, NULL, 200));
    SAY_NUMBER("snapshots: a question that is none", p_PssQuerySnapshot(s, 99, out, 4));
    SAY_NUMBER("snapshots: a marker into nothing", p_PssWalkMarkerCreate(NULL, NULL));
    SAY_NUMBER("snapshots: a marker", p_PssWalkMarkerCreate(NULL, &w));
    SAY_NUMBER("snapshots: the marker is freed", p_PssWalkMarkerFree(w));
    SAY_NUMBER("snapshots: no marker is freed", p_PssWalkMarkerFree(NULL));
    SAY_NUMBER("snapshots: freed for no process", p_PssFreeSnapshot(NULL, s));
    SAY_NUMBER("snapshots: freed", p_PssFreeSnapshot(me, s));
    SAY_NUMBER("snapshots: nothing freed", p_PssFreeSnapshot(me, NULL));
    PROC(void *(WINAPI *)(void *), RegisterBadMemoryNotification);
    PROC(BOOL(WINAPI *)(void *), UnregisterBadMemoryNotification);
    SAY("writes: RegisterBadMemoryNotification of nothing", p_RegisterBadMemoryNotification(NULL));
    SAY("writes: UnregisterBadMemoryNotification of nothing", p_UnregisterBadMemoryNotification(NULL));
    SAY_NUMBER("snapshots: freed again", p_PssFreeSnapshot(me, s));
    SAY_NUMBER("snapshots: the marker is freed again", p_PssWalkMarkerFree(w));
}

// ------------------------------------------------------------ waits in the pool

static void CALLBACK waited(void *p, BOOLEAN timer) {
    (void)timer;
    InterlockedIncrement((LONG *)p);
}
static void pool(void) {
    HANDLE w = NULL, e = CreateEventW(NULL, 0, 0, NULL), q = NULL, t = NULL;
    LONG n = 0;
    SAY("pool: RegisterWaitForSingleObject of nothing", RegisterWaitForSingleObject(&w, NULL, waited, &n, 0, 0));
    SAY("pool: of ourselves", RegisterWaitForSingleObject(&w, me, waited, &n, 0, WT_EXECUTEONLYONCE));
    SAY("pool: of this thread", RegisterWaitForSingleObject(&w, GetCurrentThread(), waited, &n, 0, WT_EXECUTEONLYONCE));
    SAY("pool: of a wild handle", RegisterWaitForSingleObject(&w, (HANDLE)0x7FFF0, waited, &n, 0, WT_EXECUTEONLYONCE));
    SAY("pool: into nothing", RegisterWaitForSingleObject(NULL, e, waited, &n, 0, WT_EXECUTEONLYONCE));
    SAY("pool: into a bad place", RegisterWaitForSingleObject((HANDLE *)nowhere, e, waited, &n, 0, WT_EXECUTEONLYONCE));
    SAY("pool: UnregisterWait of nothing", UnregisterWait(NULL));
    SAY("pool: UnregisterWaitEx of nothing", UnregisterWaitEx(NULL, NULL));
    SAY("pool: DeleteTimerQueueTimer of nothing", DeleteTimerQueueTimer(NULL, NULL, NULL));
    SAY("pool: DeleteTimerQueueEx of nothing", DeleteTimerQueueEx(NULL, NULL));
    SAY("pool: CreateTimerQueueTimer into nothing", CreateTimerQueueTimer(NULL, NULL, waited, &n, 10000, 0, 0));
    q = CreateTimerQueue();
    SAY("pool: CreateTimerQueueTimer", CreateTimerQueueTimer(&t, q, waited, &n, 10000, 0, 0));
    SAY("pool: ChangeTimerQueueTimer of nothing", ChangeTimerQueueTimer(q, NULL, 1, 1));
    SAY("pool: DeleteTimerQueueTimer in no queue", DeleteTimerQueueTimer(NULL, t, INVALID_HANDLE_VALUE));
    HANDLE port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0);
    DWORD bytes = 5;
    ULONG_PTR key = 5;
    OVERLAPPED *o = (OVERLAPPED *)5;
    SAY("pool: GetQueuedCompletionStatus, nothing there", GetQueuedCompletionStatus(port, &bytes, &key, &o, 0));
    printf("pool: bytes %lu, key %d, the operation %d\n", bytes, (int)key, (int)(ULONG_PTR)o);
    PostQueuedCompletionStatus(port, 1, 2, NULL);
    SAY("pool: GetQueuedCompletionStatus into a bad place", GetQueuedCompletionStatus(port, (DWORD *)nowhere, &key, &o, 0));
    SAY("pool: what was there", GetQueuedCompletionStatus(port, &bytes, &key, &o, 0));
    OVERLAPPED_ENTRY entry;
    ULONG got = 7;
    SAY("pool: GetQueuedCompletionStatusEx for none", GetQueuedCompletionStatusEx(port, &entry, 0, &got, 0, 0));
    SAY("pool: GetQueuedCompletionStatusEx, nothing there", GetQueuedCompletionStatusEx(port, &entry, 1, &got, 0, 0));
    printf("pool: it got %lu\n", got);
    SAY("pool: CreateIoCompletionPort for an event", CreateIoCompletionPort(e, NULL, 0, 0));
    SAY("pool: CreateIoCompletionPort for nothing in a port", CreateIoCompletionPort(INVALID_HANDLE_VALUE, port, 0, 0));
}

static void prepared(void (*f)(void)) {
    DWORD old;
    me = GetCurrentProcess();
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    VirtualProtect(p + 4096, 4096, PAGE_NOACCESS, &old);
    half = p + 4096 - 10;
    f();
}
#define ASK(name) static void ask_##name(void) { prepared(name); }
ASK(memory) ASK(waits) ASK(threads) ASK(fibers) ASK(restart) ASK(create) ASK(attributes)
ASK(processes) ASK(modules) ASK(namespaces) ASK(writes) ASK(pool)

static const struct part PARTS[] = {
    {"memory", ask_memory, ASKED},       {"waits", ask_waits, ASKED},           {"threads", ask_threads, ASKED},
    {"fibers", ask_fibers, ASKED},       {"restart", ask_restart, ASKED},       {"create", ask_create, ASKED},
    {"child", child, INNER},             {"attributes", ask_attributes, ASKED}, {"processes", ask_processes, ASKED},
    {"modules", ask_modules, ASKED},     {"namespaces", ask_namespaces, ASKED}, {"writes", ask_writes, ASKED},
    {"pool", ask_pool, ASKED},
};
EDGES("m11_kernelbase_threads_probe", PARTS)
