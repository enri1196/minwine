// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M6: what the pinned Wine (11.20) lacks or does differently from
// Windows, checked by the program itself (D49): SetThreadpoolWaitEx,
// SetThreadIdealProcessorEx, the thread description's HRESULTs (which D836
// found to be Wine's after all: HRESULT_FROM_NT(STATUS_SUCCESS), 0x10000000),
// MutantOwnerInformation, the wait calls' parameter statuses and the
// thread query's length and class checks, suspending and terminating a
// running thread (D1106, m11_k32_suspend has the rest), and zeroing a TLS
// cell from the broker, which fails closed. It prints "FAIL <check>" for each check that does
// not hold and exits with the number of failures. The case has
// `oracle = no`.

#include "k32.h"

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

typedef LONG(NTAPI *query_fn)(HANDLE, ULONG, PVOID, ULONG, PULONG);
typedef LONG(NTAPI *wait_many_fn)(ULONG, HANDLE *, ULONG, BOOLEAN, PLARGE_INTEGER);
typedef LONG(NTAPI *set_thread_fn)(HANDLE, ULONG, PVOID, ULONG);
typedef BOOL(WINAPI *set_wait_ex_fn)(PTP_WAIT, HANDLE, PFILETIME, PVOID);

static FARPROC get(HMODULE m, const char *name) {
    FARPROC p = GetProcAddress(m, name);
    expect(name, p != 0);
    return p;
}

static VOID CALLBACK never(PTP_CALLBACK_INSTANCE i, PVOID c, PTP_WAIT w, TP_WAIT_RESULT r) {
    (void)i, (void)c, (void)w, (void)r;
}

static void thread_extras(void) {
    PROCESSOR_NUMBER want = {0, 1, 0}, prev = {9, 9, 9};
    expect("SetThreadIdealProcessorEx", SetThreadIdealProcessorEx(GetCurrentThread(), &want, &prev));
    PROCESSOR_NUMBER now = {9, 9, 9};
    expect("GetThreadIdealProcessorEx sees it", GetThreadIdealProcessorEx(GetCurrentThread(), &now) && now.Number == 1);
    want.Group = 1;
    expect("group 1 does not exist", !SetThreadIdealProcessorEx(GetCurrentThread(), &want, 0));
    const HRESULT nt_success = (HRESULT)0x10000000; // HRESULT_FROM_NT(STATUS_SUCCESS), D836
    expect("SetThreadDescription is HRESULT_FROM_NT(STATUS_SUCCESS)",
           SetThreadDescription(GetCurrentThread(), L"m6") == nt_success);
    PWSTR d = 0;
    expect("GetThreadDescription is HRESULT_FROM_NT(STATUS_SUCCESS)",
           GetThreadDescription(GetCurrentThread(), &d) == nt_success && d && d[0] == 'm');
    LocalFree(d);
}

static void pool(HMODULE k32) {
    set_wait_ex_fn set_wait_ex = (set_wait_ex_fn)get(k32, "SetThreadpoolWaitEx");
    if (!set_wait_ex)
        return;
    HANDLE ev = CreateEventA(0, TRUE, FALSE, 0);
    PTP_WAIT w = CreateThreadpoolWait(never, 0, 0);
    expect("SetThreadpoolWaitEx on an idle wait is FALSE", !set_wait_ex(w, ev, 0, 0));
    expect("SetThreadpoolWaitEx on an armed wait is TRUE", set_wait_ex(w, 0, 0, 0));
    CloseThreadpoolWait(w);
    CloseHandle(ev);
}

static DWORD WINAPI parked(LPVOID p) {
    WaitForSingleObject((HANDLE)p, INFINITE);
    return 0;
}

static void native(HMODULE nt) {
    query_fn query_mutant = (query_fn)get(nt, "NtQueryMutant");
    query_fn query_thread = (query_fn)get(nt, "NtQueryInformationThread");
    wait_many_fn wait_many = (wait_many_fn)get(nt, "NtWaitForMultipleObjects");
    set_thread_fn set_thread = (set_thread_fn)get(nt, "NtSetInformationThread");
    if (!query_mutant || !query_thread || !wait_many || !set_thread)
        return;
    HANDLE m = CreateMutexA(0, TRUE, 0);
    ULONG_PTR owner[2] = {9, 9};
    expect("MutantOwnerInformation", query_mutant(m, 1, owner, sizeof owner, 0) == 0);
    expect("owner is this thread", owner[1] == GetCurrentThreadId() && owner[0] == GetCurrentProcessId());
    ReleaseMutex(m);
    query_mutant(m, 1, owner, sizeof owner, 0);
    expect("no owner once released", owner[0] == 0 && owner[1] == 0);

    HANDLE e = CreateEventA(0, TRUE, TRUE, 0);
    HANDLE two[2] = {e, e};
    LARGE_INTEGER zero = {{0, 0}};
    expect("a bad wait type is STATUS_INVALID_PARAMETER_3", wait_many(1, two, 2, FALSE, &zero) == (LONG)0xC00000F1);
    expect("a duplicate in a wait-all is STATUS_INVALID_PARAMETER_MIX",
           wait_many(2, two, 0, FALSE, &zero) == (LONG)0xC0000030);

    BYTE basic[48];
    expect("a short ThreadBasicInformation is STATUS_INFO_LENGTH_MISMATCH",
           query_thread(GetCurrentThread(), 0, basic, 40, 0) == (LONG)0xC0000004);
    expect("an unknown thread class is STATUS_INVALID_INFO_CLASS",
           query_thread(GetCurrentThread(), 1000, basic, 4, 0) == (LONG)0xC0000003);
    ULONG cell = 0;
    expect("ThreadZeroTlsCell is not implemented (TlsFree does it, D75)",
           set_thread(GetCurrentThread(), 10, &cell, 4) == (LONG)0xC0000002);

    // A thread that runs is suspended and terminated from outside (D1106).
    HANDLE t = CreateThread(0, 0, parked, e == 0 ? 0 : CreateEventA(0, TRUE, FALSE, 0), 0, 0);
    Sleep(20);
    expect("suspending a running thread", SuspendThread(t) == 0);
    expect("and resuming it", ResumeThread(t) == 1);
    DWORD code = 0;
    expect("terminating a running thread", TerminateThread(t, 7));
    expect("ends it with the code",
           WaitForSingleObject(t, 10000) == WAIT_OBJECT_0 && GetExitCodeThread(t, &code) && code == 7);
    CloseHandle(t);
    CloseHandle(e);
    CloseHandle(m);
}

typedef void(NTAPI *lock_fn)(PVOID);
typedef BOOLEAN(NTAPI *try_fn)(PVOID);
typedef BOOLEAN(NTAPI *barrier_fn)(PVOID, ULONG);
typedef LONG(NTAPI *init_barrier_fn)(PVOID, ULONG, ULONG);
typedef LONG(NTAPI *delay_fn)(BOOLEAN, PLARGE_INTEGER);
typedef PSLIST_ENTRY(NTAPI *first_fn)(PSLIST_HEADER);
typedef PSLIST_ENTRY(NTAPI *push_list_fn)(PSLIST_HEADER, PSLIST_ENTRY, PSLIST_ENTRY, ULONG);
typedef BOOLEAN(NTAPI *exempt_fn)(void);

static SLIST_HEADER head;
static SLIST_ENTRY entries[2] __attribute__((aligned(16)));

static void rtl(HMODULE nt) {
    lock_fn init = (lock_fn)get(nt, "RtlInitializeSRWLock");
    lock_fn acquire_release = (lock_fn)get(nt, "RtlAcquireReleaseSRWLockExclusive");
    lock_fn acquire = (lock_fn)get(nt, "RtlAcquireSRWLockExclusive");
    lock_fn to_shared = (lock_fn)get(nt, "RtlConvertSRWLockExclusiveToShared");
    try_fn to_exclusive = (try_fn)get(nt, "RtlTryConvertSRWLockSharedToExclusiveOrRelease");
    try_fn try_exclusive = (try_fn)get(nt, "RtlTryAcquireSRWLockExclusive");
    try_fn try_shared = (try_fn)get(nt, "RtlTryAcquireSRWLockShared");
    lock_fn release = (lock_fn)get(nt, "RtlReleaseSRWLockExclusive");
    lock_fn init_cv = (lock_fn)get(nt, "RtlInitializeConditionVariable");
    init_barrier_fn init_barrier = (init_barrier_fn)get(nt, "RtlInitBarrier");
    barrier_fn barrier_for_delete = (barrier_fn)get(nt, "RtlBarrierForDelete");
    delay_fn delay = (delay_fn)get(nt, "RtlDelayExecution");
    first_fn first = (first_fn)get(nt, "RtlFirstEntrySList");
    push_list_fn push_list = (push_list_fn)get(nt, "RtlInterlockedPushListSList");
    lock_fn wake_single = (lock_fn)get(nt, "RtlWakeAddressSingleNoFence");
    lock_fn wake_all = (lock_fn)get(nt, "RtlWakeAddressAllNoFence");
    exempt_fn exempt = (exempt_fn)get(nt, "RtlIsCurrentThreadAttachExempt");
    if (failures)
        return;
    ULONG_PTR l = 5, cv = 5;
    init(&l);
    expect("RtlInitializeSRWLock clears it", l == 0);
    acquire_release(&l);
    expect("RtlAcquireReleaseSRWLockExclusive leaves it free", try_exclusive(&l));
    to_shared(&l);
    expect("shared after the conversion", try_shared(&l) && !try_exclusive(&l));
    expect("two holders cannot convert", !to_exclusive(&l));
    expect("the only holder converts", to_exclusive(&l) && !try_shared(&l));
    release(&l);
    acquire(&l);
    release(&l);
    init_cv(&cv);
    expect("RtlInitializeConditionVariable clears it", cv == 0);
    BYTE barrier[32];
    expect("barrier", init_barrier(barrier, 1, 0) == 0 && barrier_for_delete(barrier, 0));
    LARGE_INTEGER d = {{(DWORD)-10000, -1}};
    expect("RtlDelayExecution", delay(FALSE, &d) == 0);
    InitializeSListHead(&head);
    entries[0].Next = &entries[1];
    entries[1].Next = 0;
    push_list(&head, &entries[0], &entries[1], 2);
    expect("RtlInterlockedPushListSList", QueryDepthSList(&head) == 2 && first(&head) == &entries[0]);
    wake_single(&l);
    wake_all(&l);
    expect("not attach-exempt", !exempt());
}

void entry(void) {
    thread_extras();
    pool(GetModuleHandleA("kernel32.dll"));
    native(GetModuleHandleA("ntdll.dll"));
    rtl(GetModuleHandleA("ntdll.dll"));
    if (!failures)
        out("selfcheck ok\n");
    ExitProcess(failures);
}
