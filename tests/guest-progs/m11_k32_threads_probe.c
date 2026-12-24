// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// Observation only (M11, D1106, D1107): what Windows answers where they infer.
// Every line is "observe <question>: <result> <last error>[ ...]"; nothing is
// checked. No ids, masks, counts, addresses or pids.
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef LONG(NTAPI *query_t)(HANDLE, int, void *, ULONG, ULONG *);
typedef LONG(NTAPI *set_t)(HANDLE, int, void *, ULONG);
typedef LONG(NTAPI *query_ex_t)(int, void *, ULONG, void *, ULONG, ULONG *);

static FARPROC k32(const char *name) {
    FARPROC p = GetProcAddress(GetModuleHandleA("kernel32"), name);
    if (!p)
        printf("observe missing-export-%s\n", name);
    return p;
}

#define SEE(what, call)                                                     \
    do {                                                                    \
        SetLastError(0);                                                    \
        long long r_ = (long long)(call);                                   \
        printf("observe %s: %lld %lu\n", what, r_, (unsigned long)GetLastError()); \
    } while (0)
#define NT(what, call) printf("observe nt-%s: 0x%08lX\n", what, (unsigned long)(call))
#define FN(type, name) type name##_ = (type)(void *)k32(#name)

typedef BOOL(WINAPI *get_ids_t)(HANDLE, ULONG *, ULONG, ULONG *);
typedef BOOL(WINAPI *set_ids_t)(HANDLE, const ULONG *, ULONG);
typedef BOOL(WINAPI *get_masks_t)(HANDLE, GROUP_AFFINITY *, USHORT, USHORT *);
typedef BOOL(WINAPI *set_masks_t)(HANDLE, GROUP_AFFINITY *, USHORT);
typedef BOOL(WINAPI *thread_info_t)(HANDLE, int, void *, DWORD);
typedef BOOL(WINAPI *thread_affinity_t)(HANDLE, GROUP_AFFINITY *);
typedef BOOL(WINAPI *process_affinity_t)(HANDLE, USHORT *, USHORT *);
typedef BOOL(WINAPI *query_mode_t)(HANDLE, DWORD *);
typedef BOOL(WINAPI *set_mode_t)(HANDLE, DWORD);
typedef BOOL(WINAPI *cycles_t)(HANDLE, ULONG64 *);
typedef BOOL(WINAPI *idle_t)(ULONG *, ULONG64 *);
typedef BOOL(WINAPI *idle_ex_t)(USHORT, ULONG *, ULONG64 *);
typedef BOOL(WINAPI *system_t)(USHORT, ULONG64 *, DWORD *);
typedef BOOL(WINAPI *xstate_t)(DWORD64);

// "elements", "bytes" or "other", for a returned length of 8-byte items.
static const char *unit(ULONG n, ULONG processors) {
    return n == processors ? "elements" : n == processors * 8 ? "bytes" : "other";
}

static void cycle_times(void) {
    FN(cycles_t, QueryThreadCycleTime);
    FN(cycles_t, QueryProcessCycleTime);
    FN(idle_t, QueryIdleProcessorCycleTime);
    FN(idle_ex_t, QueryIdleProcessorCycleTimeEx);
    FN(system_t, GetProcessorSystemCycleTime);
    static ULONG64 v[1024];
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    ULONG cpus = si.dwNumberOfProcessors, n = sizeof v;
    SEE("idle-large-buffer", QueryIdleProcessorCycleTime_(&n, v));
    printf("observe idle-output-unit: %s\n", cpus == 1 && n == 1 ? "elements" : unit(n, cpus));
    n = cpus * 8;
    SEE("idle-exact-buffer", QueryIdleProcessorCycleTime_(&n, v));
    printf("observe idle-exact-output-unit: %s\n", unit(n, cpus));
    n = 0;
    SEE("idle-no-buffer", QueryIdleProcessorCycleTime_(&n, NULL));
    printf("observe idle-needed-unit: %s\n", unit(n, cpus));
    n = 1;
    SEE("idle-short-buffer", QueryIdleProcessorCycleTime_(&n, v));
    printf("observe idle-short-unit: %s\n", unit(n, cpus));
    n = sizeof v;
    SEE("idle-null-buffer-with-length", QueryIdleProcessorCycleTime_(&n, NULL));
    n = sizeof v;
    SEE("idle-group-99", QueryIdleProcessorCycleTimeEx_(99, &n, v));
    DWORD size = sizeof v;
    SEE("system-large-buffer", GetProcessorSystemCycleTime_(0, v, &size));
    printf("observe system-output-unit: %s\n", unit(size, cpus));
    size = 0;
    SEE("system-no-buffer", GetProcessorSystemCycleTime_(0, NULL, &size));
    printf("observe system-needed-unit: %s\n", unit(size, cpus));
    size = sizeof v;
    SEE("system-group-99", GetProcessorSystemCycleTime_(99, v, &size));
    SEE("thread-cycles-as-process", QueryProcessCycleTime_(GetCurrentThread(), v));
    HANDLE t = CreateThread(NULL, 0, (LPTHREAD_START_ROUTINE)(void *)Sleep, NULL, CREATE_SUSPENDED, NULL);
    v[0] = 1;
    SEE("cycles-of-a-thread-that-never-ran", QueryThreadCycleTime_(t, v));
    printf("observe cycles-of-it-zero: %d\n", v[0] == 0);
    ResumeThread(t);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}

static void cpu_sets(void) {
    FN(get_ids_t, GetThreadSelectedCpuSets);
    FN(set_ids_t, SetThreadSelectedCpuSets);
    FN(get_masks_t, GetThreadSelectedCpuSetMasks);
    FN(set_masks_t, SetThreadSelectedCpuSetMasks);
    FN(get_ids_t, GetProcessDefaultCpuSets);
    HANDLE me = GetCurrentThread();
    ULONG ids[64], need = 99;
    USHORT masks_need = 99;
    GROUP_AFFINITY m;
    memset(&m, 0, sizeof m);
    SEE("sets-null-ids-with-count", SetThreadSelectedCpuSets_(me, NULL, 1));
    SEE("get-sets-null-buffer-none-selected", GetThreadSelectedCpuSets_(me, NULL, 4, &need));
    SEE("masks-null-with-count", SetThreadSelectedCpuSetMasks_(me, NULL, 1));
    SEE("masks-all-zero", SetThreadSelectedCpuSetMasks_(me, &m, 1));
    m.Mask = (KAFFINITY)1 << 63;
    SEE("masks-no-processor", SetThreadSelectedCpuSetMasks_(me, &m, 1));
    SEE("masks-no-processor-selected", GetThreadSelectedCpuSets_(me, ids, 64, &need));
    printf("observe masks-no-processor-count: %lu\n", (unsigned long)need);
    m.Mask = ~(KAFFINITY)0;
    SEE("masks-more-than-there-are", SetThreadSelectedCpuSetMasks_(me, &m, 1));
    m.Mask = 1;
    m.Group = 1;
    SEE("masks-group-1", SetThreadSelectedCpuSetMasks_(me, &m, 1));
    m.Group = 0;
    m.Reserved[1] = 1;
    SEE("masks-reserved", SetThreadSelectedCpuSetMasks_(me, &m, 1));
    m.Reserved[1] = 0;
    SEE("masks-one", SetThreadSelectedCpuSetMasks_(me, &m, 1));
    SEE("get-sets-null-buffer-one-selected", GetThreadSelectedCpuSets_(me, NULL, 4, &need));
    SEE("get-sets-short", GetThreadSelectedCpuSets_(me, ids, 0, &need));
    SEE("get-masks-short", GetThreadSelectedCpuSetMasks_(me, NULL, 0, &masks_need));
    SEE("clear", SetThreadSelectedCpuSets_(me, NULL, 0));
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    SEE("default-sets-limited-handle", GetProcessDefaultCpuSets_(process, ids, 64, &need));
    CloseHandle(process);
}

static void information(void) {
    FN(thread_info_t, GetThreadInformation);
    FN(thread_info_t, SetThreadInformation);
    FN(thread_affinity_t, GetThreadGroupAffinity);
    FN(process_affinity_t, GetProcessGroupAffinity);
    FN(query_mode_t, QueryProcessAffinityUpdateMode);
    FN(set_mode_t, SetProcessAffinityUpdateMode);
    FN(xstate_t, EnableProcessOptionalXStateFeatures);
    HANDLE me = GetCurrentThread();
    DWORD v[3] = {1, 1, 1};
    LONG absolute = -1;
    SEE("throttling-set", SetThreadInformation_(me, 3, v, 12));
    v[1] = v[2] = 0;
    SEE("throttling-get", GetThreadInformation_(me, 3, v, 12));
    printf("observe throttling-read-back: %lu %lu\n", (unsigned long)v[1], (unsigned long)v[2]);
    SEE("absolute-priority", GetThreadInformation_(me, 1, &absolute, 4));
    printf("observe absolute-priority-value: %ld\n", absolute);
    SEE("dynamic-code", GetThreadInformation_(me, 2, v, 4));
    printf("observe dynamic-code-value: %lu\n", (unsigned long)v[0]);
    SEE("information-size-2", GetThreadInformation_(me, 0, v, 2));
    SEE("information-size-8", GetThreadInformation_(me, 0, v, 8));
    SEE("information-class-99", GetThreadInformation_(me, 99, v, 4));
    HANDLE limited = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentThreadId());
    SEE("absolute-priority-limited-handle", GetThreadInformation_(limited, 1, &absolute, 4));
    CloseHandle(limited);
    SEE("thread-group-affinity-null", GetThreadGroupAffinity_(me, NULL));
    USHORT n = 0;
    SEE("process-groups-null-array", GetProcessGroupAffinity_(GetCurrentProcess(), &n, NULL));
    n = 4;
    SEE("process-groups-null-array-with-count", GetProcessGroupAffinity_(GetCurrentProcess(), &n, NULL));

    HANDLE p = GetCurrentProcess();
    DWORD mode = 99;
    SEE("update-mode-default", QueryProcessAffinityUpdateMode_(p, &mode));
    printf("observe update-mode-default-value: %lu\n", (unsigned long)mode);
    SEE("update-mode-flag-2", SetProcessAffinityUpdateMode_(p, 2));
    SEE("update-mode-on", SetProcessAffinityUpdateMode_(p, 1));
    HANDLE real = OpenProcess(PROCESS_ALL_ACCESS, FALSE, GetCurrentProcessId());
    SEE("update-mode-real-handle", SetProcessAffinityUpdateMode_(real, 1));
    CloseHandle(real);
    SEE("update-mode-off", SetProcessAffinityUpdateMode_(p, 0));
    SEE("update-mode-on-again", SetProcessAffinityUpdateMode_(p, 1));

    SEE("xstate-none", EnableProcessOptionalXStateFeatures_(0));
    SEE("xstate-enabled-ones", EnableProcessOptionalXStateFeatures_(GetEnabledXStateFeatures()));
    SEE("xstate-bit-62", EnableProcessOptionalXStateFeatures_(1ull << 62));
}

static void classes(void) {
    HMODULE nt = GetModuleHandleA("ntdll");
    query_t qt = (query_t)(void *)GetProcAddress(nt, "NtQueryInformationThread");
    query_t qp = (query_t)(void *)GetProcAddress(nt, "NtQueryInformationProcess");
    query_ex_t qs = (query_ex_t)(void *)GetProcAddress(nt, "NtQuerySystemInformationEx");
    static ULONG64 v[1024];
    HANDLE t = GetCurrentThread(), p = GetCurrentProcess();
    USHORT group = 0;
    ULONG n = 0;
    NT("thread-23-16", qt(t, 23, v, 16, &n));
    NT("thread-23-8", qt(t, 23, v, 8, &n));
    NT("thread-24-4", qt(t, 24, v, 4, &n));
    NT("thread-39-8", qt(t, 39, v, 8, &n));
    NT("thread-39-4", qt(t, 39, v, 4, &n));
    NT("thread-42-4", qt(t, 42, v, 4, &n));
    NT("process-38-16", qp(p, 38, v, 16, &n));
    NT("process-45-4", qp(p, 45, v, 4, &n));
    NT("process-47-2", qp(p, 47, v, 2, &n));
    NT("process-47-0", qp(p, 47, v, 0, &n));
    NT("process-66-8", qp(p, 66, v, 8, &n));
    NT("process-66-4", qp(p, 66, v, 4, &n));
    NT("system-83", qs(83, &group, 2, v, sizeof v, &n));
    NT("system-83-short", qs(83, &group, 2, v, 4, &n));
    NT("system-108", qs(108, &group, 2, v, sizeof v, &n));
    group = 99;
    NT("system-83-group-99", qs(83, &group, 2, v, sizeof v, &n));
}

// ---- D1106: threads that run, wait, or hold a lock

static volatile LONG probe_ready, probe_count, probe_stop;
static HANDLE probe_event;

static DWORD WINAPI probe_spin(void *arg) {
    (void)arg;
    probe_ready = 1;
    while (!probe_stop)
        probe_count++;
    return 1;
}

static DWORD WINAPI probe_wait(void *arg) {
    (void)arg;
    probe_ready = 1;
    return 100 + WaitForSingleObject(probe_event, INFINITE);
}

static void probe_landed(ULONG64 a, ULONG64 b, ULONG64 c, ULONG64 d) {
    // Which of the volatile registers set during a call arrive.
    printf("observe set-in-call-arrives rcx=%d rdx=%d r8=%d r9=%d\n", a == 11, b == 12, c == 13, d == 14);
    fflush(stdout);
    ExitThread(7);
}

static HANDLE probe_start(LPTHREAD_START_ROUTINE f) {
    probe_ready = probe_stop = 0;
    HANDLE t = CreateThread(NULL, 0, f, NULL, 0, NULL);
    while (!probe_ready)
        Sleep(1);
    Sleep(50);
    return t;
}

#define ZERO(r) printf(" " #r "=%s", c.r ? "set" : "0")

static void stops(void) {
    typedef LONG(NTAPI * suspend_t)(HANDLE, ULONG *);
    typedef LONG(NTAPI * end_t)(HANDLE, LONG);
    HMODULE nt = GetModuleHandleA("ntdll");
    suspend_t suspend = (suspend_t)(void *)GetProcAddress(nt, "NtSuspendThread");
    suspend_t resume = (suspend_t)(void *)GetProcAddress(nt, "NtResumeThread");
    end_t end = (end_t)(void *)GetProcAddress(nt, "NtTerminateThread");
    static CONTEXT c;
    ULONG n = 99;
    probe_event = CreateEventA(NULL, FALSE, FALSE, NULL);

    // The registers of a thread in a call.
    HANDLE t = probe_start(probe_wait);
    NT("suspend-waiter", suspend(t, &n));
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_ALL | CONTEXT_EXCEPTION_REQUEST;
    SEE("get-waiter", GetThreadContext(t, &c));
    printf("observe waiter-flags: reporting=%d service=%d exception=%d\n", !!(c.ContextFlags & CONTEXT_EXCEPTION_REPORTING),
           !!(c.ContextFlags & CONTEXT_SERVICE_ACTIVE), !!(c.ContextFlags & CONTEXT_EXCEPTION_ACTIVE));
    printf("observe waiter-volatile:");
    ZERO(Rax), ZERO(Rcx), ZERO(Rdx), ZERO(R8), ZERO(R9), ZERO(R10), ZERO(R11);
    printf(" xmm0=%s\n", c.Xmm0.Low || c.Xmm0.High ? "set" : "0");
    printf("observe waiter-rcx-is-rip: %d\n", c.Rcx == c.Rip);
    printf("observe waiter-rip-after-syscall: %d\n", *(USHORT *)(c.Rip - 2) == 0x050F);
    SetEvent(probe_event);
    Sleep(50);
    printf("observe suspended-waiter-took-the-signal: %d\n", WaitForSingleObject(probe_event, 0) == WAIT_TIMEOUT);
    // Set during the wait.
    c.ContextFlags = CONTEXT_FULL;
    c.Rsp = ((c.Rsp - 256) & ~15ull) - 8;
    c.Rip = (ULONG64)probe_landed;
    c.Rcx = 11, c.Rdx = 12, c.R8 = 13, c.R9 = 14;
    SEE("set-waiter", SetThreadContext(t, &c));
    resume(t, &n);
    printf("observe set-ends-the-wait: %d\n", WaitForSingleObject(t, 200) == WAIT_OBJECT_0);
    SetEvent(probe_event);
    WaitForSingleObject(t, 5000);

    // An ended thread.
    NT("suspend-ended", suspend(t, &n));
    NT("resume-ended", resume(t, &n));
    NT("terminate-ended", end(t, 9));
    DWORD code = 0;
    GetExitCodeThread(t, &code);
    printf("observe ended-code-kept: %d\n", code == 7);
    SEE("get-ended", GetThreadContext(t, &c));
    SEE("set-ended", SetThreadContext(t, &c));
    CloseHandle(t);

    // One that runs.
    t = probe_start(probe_spin);
    c.ContextFlags = CONTEXT_FULL | CONTEXT_EXCEPTION_REQUEST;
    SEE("get-running-not-suspended", GetThreadContext(t, &c));
    suspend(t, &n);
    SEE("get-running", GetThreadContext(t, &c));
    printf("observe running-flags: reporting=%d service=%d\n", !!(c.ContextFlags & CONTEXT_EXCEPTION_REPORTING),
           !!(c.ContextFlags & CONTEXT_SERVICE_ACTIVE));
    c.ContextFlags = CONTEXT_CONTROL;
    ULONG64 rip = c.Rip;
    c.Rip = 0xFFFF800000000000ull;
    SEE("set-kernel-rip", SetThreadContext(t, &c));
    c.Rip = 0x0000800000000000ull;
    SEE("set-noncanonical-rip", SetThreadContext(t, &c));
    c.Rip = rip;
    SEE("set-back", SetThreadContext(t, &c));
    int i = 1;
    while (i < 200 && suspend(t, &n) == 0)
        i++;
    printf("observe suspend-levels: %d\n", i);
    NT("suspend-too-often", suspend(t, &n));
    // Two terminates in a row while it is suspended.
    NT("terminate-suspended", end(t, 21));
    NT("terminate-again", end(t, 22));
    WaitForSingleObject(t, 5000);
    GetExitCodeThread(t, &code);
    printf("observe first-code-kept: %d\n", code == 21);
    CloseHandle(t);
    CloseHandle(probe_event);
}

static DWORD WINAPI hold(void *arg) {
    const char *how = arg;
    typedef LONG(NTAPI * lock_t)(ULONG, ULONG *, ULONG_PTR *);
    ULONG_PTR cookie;
    if (strstr(how, "heap"))
        HeapLock(GetProcessHeap());
    else if (strstr(how, "load"))
        ((lock_t)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "LdrLockLoaderLock"))(0, NULL, &cookie);
    probe_ready = 1;
    Sleep(INFINITE);
    return 0;
}

static DWORD WINAPI load(void *arg) {
    (void)arg;
    return LoadLibraryA("version.dll") != NULL;
}

static HANDLE detach_seen;

static void NTAPI tls_callback(void *module, DWORD reason, void *reserved) {
    (void)module, (void)reserved;
    if (reason == DLL_PROCESS_DETACH && detach_seen)
        SetEvent(detach_seen);
}

// Between the CRT's __xl_a and __xl_z; the reference to _tls_used links the
// CRT's TLS directory.
__attribute__((section(".CRT$XLM"), used)) static const PIMAGE_TLS_CALLBACK probe_callback = tls_callback;
extern const IMAGE_TLS_DIRECTORY _tls_used;
__attribute__((used)) static const void *const tls_directory_ref = &_tls_used;

// Exits after a thread with a lock was ended or suspended. The parent sees
// whether the exit happened, its code, and whether detach calls ran.
static int lock_child(char *how, char *event) {
    detach_seen = OpenEventA(EVENT_MODIFY_STATE, FALSE, event);
    HANDLE t = CreateThread(NULL, 0, hold, how, 0, NULL);
    while (!probe_ready)
        Sleep(1);
    if (strstr(how, "suspended")) {
        SuspendThread(t);
    } else {
        TerminateThread(t, 0);
        WaitForSingleObject(t, 5000);
    }
    if (!strncmp(how, "load-", 5)) {
        HANDLE l = CreateThread(NULL, 0, load, NULL, 0, NULL);
        TerminateProcess(GetCurrentProcess(), WaitForSingleObject(l, 3000) == WAIT_OBJECT_0 ? 71 : 72);
    }
    ExitProcess(70);
}

static void locks(void) {
    static const char *const how[] = {"no-lock-ended", "heap-ended", "heap-suspended", "loader-ended", "loader-suspended", "load-after-ended"};
    char self[MAX_PATH], line[MAX_PATH + 80], name[64];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (int i = 0; i < 6; i++) {
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        snprintf(name, sizeof name, "m11_k32_threads_probe-%lu-%d", (unsigned long)GetCurrentProcessId(), i);
        HANDLE seen = CreateEventA(NULL, TRUE, FALSE, name);
        snprintf(line, sizeof line, "\"%s\" %s %s", self, how[i], name);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
            continue;
        int hung = WaitForSingleObject(pi.hProcess, 10000) != WAIT_OBJECT_0;
        if (hung)
            TerminateProcess(pi.hProcess, 99);
        WaitForSingleObject(pi.hProcess, 5000);
        GetExitCodeProcess(pi.hProcess, &code);
        printf("observe exit-%s: hung=%d code=0x%lX detach=%d\n", how[i], hung, (unsigned long)code,
               WaitForSingleObject(seen, 0) == WAIT_OBJECT_0);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        CloseHandle(seen);
    }
}

int main(int argc, char **argv) {
    if (argc == 3)
        return lock_child(argv[1], argv[2]);
    cycle_times();
    cpu_sets();
    information();
    classes();
    stops();
    locks();
    printf("observe end\n");
    return 0;
}
