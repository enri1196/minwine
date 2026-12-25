// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// Observation only (M11, D1110 to D1113): what Windows answers where
// Microsoft documents nothing and those decisions infer. It checks nothing
// and always exits 0. Each section runs in a child of its own, so one that
// ends early loses its own lines only. No addresses, pids or host paths:
// results, errors, statuses, and sizes as page counts.
//
// In run 51620172278 "settings" ended at GetProcessesInVirtualizationContext,
// which got a handle where it takes a family name, and "policies" at a NULL
// buffer. Both are sections of their own now, so the questions after them are
// asked.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

#define SELF GetCurrentProcess()
#define PAGE 4096
#define BAD ((HANDLE)(ULONG_PTR)0x1230)

static char exe[MAX_PATH];

static FARPROC proc_of(const char *dll, const char *name) {
    FARPROC p = GetProcAddress(GetModuleHandleA(dll), name);
    if (!p)
        printf("observe absent %s\n", name);
    return p;
}

#define FN(ret, name, ...)                                                                                             \
    typedef ret(WINAPI *name##_t)(__VA_ARGS__);                                                                        \
    name##_t name##_p = (name##_t)(void *)proc_of("kernel32.dll", #name);                                             \
    if (!name##_p)                                                                                                     \
    return
#define NT(name, ...)                                                                                                  \
    typedef LONG(WINAPI *name##_t)(__VA_ARGS__);                                                                       \
    name##_t name##_p = (name##_t)(void *)proc_of("ntdll.dll", #name);                                                \
    if (!name##_p)                                                                                                     \
    return

/// The call's value and its last error (0 when it set none).
#define SHOW(what, call)                                                                                               \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(call);                                                                              \
        DWORD e_ = GetLastError();                                                                                     \
        printf("observe %s %lld %lu\n", what, r_, (unsigned long)e_);                                                  \
    } while (0)
/// Whether it succeeded, for calls that return an address or a handle.
#define DONE(what, call) SHOW(what, (call) != 0)
#define STATUS(what, call) printf("observe %s 0x%08lx\n", what, (unsigned long)(call))

static char *pages(int n, DWORD protect) {
    return VirtualAlloc(NULL, (SIZE_T)n * PAGE, MEM_RESERVE | MEM_COMMIT, protect);
}

static DWORD protect_of(void *p) {
    MEMORY_BASIC_INFORMATION m;
    return VirtualQuery(p, &m, sizeof m) ? m.Protect : 0;
}

/// The most pages one VirtualLock takes of 600, from none locked.
static int most(char *p) {
    int n = 0;
    for (int i = 1; i <= 600 && VirtualLock(p, (SIZE_T)i * PAGE); i++) {
        n = i;
        VirtualUnlock(p, (SIZE_T)i * PAGE);
    }
    return n;
}

static void locks(void) {
    NT(NtLockVirtualMemory, HANDLE, PVOID *, PSIZE_T, ULONG);
    NT(NtUnlockVirtualMemory, HANDLE, PVOID *, PSIZE_T, ULONG);
    char *p = pages(600, PAGE_READWRITE), *r = VirtualAlloc(NULL, PAGE, MEM_RESERVE, PAGE_READWRITE);
    printf("observe lock-most-default %d\n", most(p));
    SHOW("lock-ws-100", SetProcessWorkingSetSize(SELF, 100 * PAGE, 400 * PAGE));
    printf("observe lock-most-100 %d\n", most(p));
    SHOW("lock-reserved", VirtualLock(r, PAGE));
    SHOW("lock-null", VirtualLock(NULL, PAGE));
    SHOW("lock-size-0", VirtualLock(p, 0));
    SHOW("lock-wraps", VirtualLock(p, (SIZE_T)-1));
    SHOW("unlock-size-0", VirtualUnlock(p, 0));
    SHOW("unlock-reserved", VirtualUnlock(r, PAGE));
    DWORD old;
    VirtualProtect(p + PAGE, PAGE, PAGE_NOACCESS, &old);
    SHOW("lock-into-noaccess", VirtualLock(p, 2 * PAGE));
    SHOW("lock-into-noaccess-first-is-locked", VirtualUnlock(p, PAGE));
    VirtualProtect(p + PAGE, PAGE, PAGE_READWRITE | PAGE_GUARD, &old);
    SHOW("lock-guard", VirtualLock(p + PAGE, PAGE));
    printf("observe lock-guard-protect-after 0x%lx\n", protect_of(p + PAGE));
    VirtualLock(p + 4 * PAGE, PAGE);
    SHOW("unlock-partly-locked", VirtualUnlock(p + 4 * PAGE, 2 * PAGE));
    SHOW("unlock-partly-locked-first-still", VirtualUnlock(p + 4 * PAGE, PAGE));
    VirtualLock(p + 8 * PAGE, PAGE);
    SHOW("lock-decommit", VirtualFree(p + 8 * PAGE, PAGE, MEM_DECOMMIT));
    void *b = p + 10 * PAGE + 5;
    SIZE_T n = PAGE;
    STATUS("nt-lock-type-1", NtLockVirtualMemory_p(SELF, &b, &n, 1));
    printf("observe nt-lock-rounded %d %d\n", b == p + 10 * PAGE, (int)(n / PAGE));
    STATUS("nt-lock-again", NtLockVirtualMemory_p(SELF, &b, &n, 1));
    STATUS("nt-lock-type-0", NtLockVirtualMemory_p(SELF, &b, &n, 0));
    STATUS("nt-lock-type-2", NtLockVirtualMemory_p(SELF, &b, &n, 2));
    STATUS("nt-lock-type-4", NtLockVirtualMemory_p(SELF, &b, &n, 4));
    STATUS("nt-lock-bad-handle", NtLockVirtualMemory_p(BAD, &b, &n, 1));
    STATUS("nt-lock-null-size", NtLockVirtualMemory_p(SELF, &b, NULL, 1));
    STATUS("nt-unlock", NtUnlockVirtualMemory_p(SELF, &b, &n, 1));
    STATUS("nt-unlock-again", NtUnlockVirtualMemory_p(SELF, &b, &n, 1));
}

static void writes(void) {
    NT(NtWriteVirtualMemory, HANDLE, PVOID, LPCVOID, SIZE_T, PSIZE_T);
    static const struct {
        const char *name;
        DWORD protect;
    } P[] = {{"readonly", PAGE_READONLY},
             {"noaccess", PAGE_NOACCESS},
             {"guard", PAGE_READWRITE | PAGE_GUARD},
             {"execute", PAGE_EXECUTE},
             {"execute-read", PAGE_EXECUTE_READ},
             {"execute-readwrite", PAGE_EXECUTE_READWRITE}};
    char text[64];
    for (int i = 0; i < 6; i++) {
        char *p = pages(2, PAGE_READWRITE);
        DWORD old;
        SIZE_T n = 99;
        VirtualProtect(p + PAGE, PAGE, P[i].protect, &old);
        snprintf(text, sizeof text, "wpm-%s", P[i].name);
        SHOW(text, WriteProcessMemory(SELF, p + PAGE, "ab", 2, &n));
        printf("observe %s-count %d protect 0x%lx\n", text, (int)n, protect_of(p + PAGE));
        // Two bytes, the first on the read-write page before it.
        n = 99;
        snprintf(text, sizeof text, "wpm-into-%s", P[i].name);
        SHOW(text, WriteProcessMemory(SELF, p + PAGE - 1, "ab", 2, &n));
        printf("observe %s-count %d first-written %d\n", text, (int)n, p[PAGE - 1] == 'a');
        p[PAGE - 1] = 0;
        n = 99;
        snprintf(text, sizeof text, "nt-write-into-%s", P[i].name);
        STATUS(text, NtWriteVirtualMemory_p(SELF, p + PAGE - 1, "ab", 2, &n));
        printf("observe %s-count %d first-written %d\n", text, (int)n, p[PAGE - 1] == 'a');
    }
    char *f = pages(1, PAGE_READWRITE);
    SIZE_T n = 99;
    SHOW("wpm-size-0", WriteProcessMemory(SELF, f, "ab", 0, &n));
    SHOW("wpm-null-source", WriteProcessMemory(SELF, f, NULL, 2, &n));
    VirtualFree(f, 0, MEM_RELEASE);
    SHOW("wpm-freed", WriteProcessMemory(SELF, f, "ab", 2, &n));
    SHOW("wpm-null", WriteProcessMemory(SELF, NULL, "ab", 2, &n));
    // The program's own image: a read-only section page.
    static const char constant[16] = "constant";
    SHOW("wpm-image-rdata", WriteProcessMemory(SELF, (void *)constant, "C", 1, &n));
    HANDLE h = OpenProcess(PROCESS_VM_WRITE, FALSE, GetCurrentProcessId());
    f = pages(1, PAGE_READWRITE);
    SHOW("wpm-vm-write-only", WriteProcessMemory(h, f, "ab", 2, &n));
}

static void advice(void) {
    FN(DWORD, DiscardVirtualMemory, PVOID, SIZE_T);
    FN(DWORD, OfferVirtualMemory, PVOID, SIZE_T, int);
    FN(DWORD, ReclaimVirtualMemory, PVOID, SIZE_T);
    FN(BOOL, PrefetchVirtualMemory, HANDLE, ULONG_PTR, void *, ULONG);
    char *p = pages(8, PAGE_READWRITE), *r = VirtualAlloc(NULL, PAGE, MEM_RESERVE, PAGE_READWRITE), c;
    memset(p, 'd', 8 * PAGE);
    SHOW("discard", DiscardVirtualMemory_p(p, PAGE));
    printf("observe discard-reads %d protect 0x%lx\n", p[0], protect_of(p));
    SHOW("discard-size-0", DiscardVirtualMemory_p(p, 0));
    SHOW("discard-unaligned-size", DiscardVirtualMemory_p(p, 100));
    SHOW("discard-reserved", DiscardVirtualMemory_p(r, PAGE));
    VirtualLock(p + PAGE, PAGE);
    SHOW("discard-locked", DiscardVirtualMemory_p(p + PAGE, PAGE));
    printf("observe discard-locked-reads %d\n", p[PAGE]);
    DWORD old;
    VirtualProtect(p + 2 * PAGE, PAGE, PAGE_READONLY, &old);
    SHOW("discard-readonly", DiscardVirtualMemory_p(p + 2 * PAGE, PAGE));
    SHOW("offer-readonly", OfferVirtualMemory_p(p + 2 * PAGE, PAGE, 4));
    SHOW("reclaim-readonly", ReclaimVirtualMemory_p(p + 2 * PAGE, PAGE));
    VirtualProtect(p + 7 * PAGE, PAGE, PAGE_EXECUTE_READWRITE, &old);
    SHOW("discard-execute-readwrite", DiscardVirtualMemory_p(p + 7 * PAGE, PAGE));
    char *view = MapViewOfFile(CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, PAGE, NULL),
                               FILE_MAP_WRITE, 0, 0, 0);
    SHOW("discard-view", DiscardVirtualMemory_p(view, PAGE));
    SHOW("offer-view", OfferVirtualMemory_p(view, PAGE, 4));
    for (int i = 0; i <= 5; i++) {
        char text[32];
        snprintf(text, sizeof text, "offer-priority-%d", i);
        SHOW(text, OfferVirtualMemory_p(p + 3 * PAGE, PAGE, i));
        SHOW("offer-then-reclaim", ReclaimVirtualMemory_p(p + 3 * PAGE, PAGE));
    }
    OfferVirtualMemory_p(p + 4 * PAGE, PAGE, 4);
    MEMORY_BASIC_INFORMATION m;
    VirtualQuery(p + 4 * PAGE, &m, sizeof m);
    printf("observe offered-state 0x%lx protect 0x%lx\n", m.State, m.Protect);
    SHOW("offered-read", ReadProcessMemory(SELF, p + 4 * PAGE, &c, 1, NULL));
    SHOW("offer-twice", OfferVirtualMemory_p(p + 4 * PAGE, PAGE, 4));
    SHOW("discard-offered", DiscardVirtualMemory_p(p + 4 * PAGE, PAGE));
    SHOW("lock-offered", VirtualLock(p + 4 * PAGE, PAGE));
    SHOW("reclaim-offered", ReclaimVirtualMemory_p(p + 4 * PAGE, PAGE));
    SHOW("reclaim-not-offered", ReclaimVirtualMemory_p(p + 5 * PAGE, PAGE));
    SHOW("reclaim-unaligned", ReclaimVirtualMemory_p(p + 1, PAGE));
    SHOW("offer-unaligned", OfferVirtualMemory_p(p + 1, PAGE, 4));
    SHOW("offer-reserved", OfferVirtualMemory_p(r, PAGE, 4));
    struct {
        void *address;
        SIZE_T size;
    } one = {p, PAGE}, bad = {r, PAGE}, zero = {p, 0};
    SHOW("prefetch", PrefetchVirtualMemory_p(SELF, 1, &one, 0));
    SHOW("prefetch-none", PrefetchVirtualMemory_p(SELF, 0, &one, 0));
    SHOW("prefetch-null", PrefetchVirtualMemory_p(SELF, 1, NULL, 0));
    SHOW("prefetch-reserved", PrefetchVirtualMemory_p(SELF, 1, &bad, 0));
    SHOW("prefetch-size-0", PrefetchVirtualMemory_p(SELF, 1, &zero, 0));
    SHOW("prefetch-flags", PrefetchVirtualMemory_p(SELF, 1, &one, 1));
    HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    SHOW("prefetch-access", PrefetchVirtualMemory_p(h, 1, &one, 0));
    NT(NtSetInformationVirtualMemory, HANDLE, int, ULONG_PTR, void *, PVOID, ULONG);
    ULONG flags = 0;
    STATUS("nt-prefetch-length-0", NtSetInformationVirtualMemory_p(SELF, 0, 1, &one, &flags, 0));
    STATUS("nt-prefetch-length-8", NtSetInformationVirtualMemory_p(SELF, 0, 1, &one, &flags, 8));
    STATUS("nt-class-99", NtSetInformationVirtualMemory_p(SELF, 99, 1, &one, &flags, 4));
}

static void mappings(void) {
    FN(HANDLE, CreateFileMappingNumaW, HANDLE, void *, DWORD, DWORD, DWORD, LPCWSTR, DWORD);
    FN(LPVOID, MapViewOfFileExNuma, HANDLE, DWORD, DWORD, DWORD, SIZE_T, LPVOID, DWORD);
    FN(BOOL, UnmapViewOfFileEx, PVOID, ULONG);
    FN(HANDLE, CreateFileMappingFromApp, HANDLE, void *, ULONG, ULONG64, PCWSTR);
    FN(PVOID, MapViewOfFileFromApp, HANDLE, ULONG, ULONG64, SIZE_T);
    HANDLE m = CreateFileMappingNumaW_p(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, PAGE, NULL, 0);
    DONE("numa-section-node-63", CreateFileMappingNumaW_p(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, PAGE, NULL, 63));
    DONE("numa-section-node-4000",
         CreateFileMappingNumaW_p(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, PAGE, NULL, 4000));
    DONE("numa-view-node-63", MapViewOfFileExNuma_p(m, FILE_MAP_READ, 0, 0, 0, NULL, 63));
    DONE("numa-view-node-4000", MapViewOfFileExNuma_p(m, FILE_MAP_READ, 0, 0, 0, NULL, 4000));
    SHOW("unmap-placeholder", UnmapViewOfFileEx_p(MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0), 2));
    SHOW("unmap-flag-4", UnmapViewOfFileEx_p(MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0), 4));
    DONE("from-app-execute-readwrite",
         CreateFileMappingFromApp_p(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE, PAGE, NULL));
    DONE("from-app-execute-read",
         CreateFileMappingFromApp_p(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READ, PAGE, NULL));
    DONE("from-app-view-execute", MapViewOfFileFromApp_p(m, FILE_MAP_READ | FILE_MAP_EXECUTE, 0, 0));
}

static void information(void) {
    FN(BOOL, GetProcessInformation, HANDLE, int, void *, DWORD);
    FN(BOOL, SetProcessInformation, HANDLE, int, void *, DWORD);
    char text[64];
    ULONG b[32];
    for (int c = 0; c <= 12; c++)
        for (DWORD n = 1; n <= 40; n += n < 4 ? n : 4) { // 1, 2, 4, 8, 12 ...
            memset(b, 0, sizeof b);
            b[0] = 1; // the version of the classes that have one
            SetLastError(0);
            BOOL ok = GetProcessInformation_p(SELF, c, b, n);
            DWORD e = GetLastError();
            // The sizes a class refuses as any other are left out.
            if (ok || n == 4 || n == 8 || (n < 4 && e != ERROR_BAD_LENGTH))
                printf("observe info-get-%d-size-%lu %d %lu\n", c, n, ok, e);
        }
    SHOW("info-get-null", GetProcessInformation_p(SELF, 0, NULL, 4));
    ULONG v[3] = {0, 0, 0};
    SHOW("throttling-get-version-0", GetProcessInformation_p(SELF, 4, v, 12));
    v[0] = 2;
    SHOW("throttling-get-version-2", GetProcessInformation_p(SELF, 4, v, 12));
    v[0] = 1, v[1] = 0x80, v[2] = 0;
    SHOW("throttling-set-control-0x80", SetProcessInformation_p(SELF, 4, v, 12));
    v[1] = 1, v[2] = 4;
    SHOW("throttling-set-state-outside", SetProcessInformation_p(SELF, 4, v, 12));
    v[1] = 4;
    SHOW("throttling-set-timer", SetProcessInformation_p(SELF, 4, v, 12));
    ULONG x[2] = {0, 0};
    SHOW("memory-priority-set-0", SetProcessInformation_p(SELF, 0, x, 4));
    ULONG exhaustion[4] = {1, 0, 0, 0};
    SHOW("memory-exhaustion-set", SetProcessInformation_p(SELF, 1, exhaustion, 8 + sizeof(ULONG_PTR)));
    SHOW("leap-second-set", SetProcessInformation_p(SELF, 8, x, 8));
    for (int c = 2; c <= 12; c++) {
        snprintf(text, sizeof text, "info-set-%d-size-4", c);
        SHOW(text, SetProcessInformation_p(SELF, c, x, 4));
    }
}

static void settings(void) {
    FN(BOOL, SetProcessWorkingSetSizeEx, HANDLE, SIZE_T, SIZE_T, DWORD);
    FN(BOOL, GetProcessWorkingSetSizeEx, HANDLE, PSIZE_T, PSIZE_T, PDWORD);
    SIZE_T lo = 0, hi = 0;
    DWORD flags = 0;
    SHOW("ws-min-above-max", SetProcessWorkingSetSize(SELF, 400 * PAGE, 100 * PAGE));
    SHOW("ws-max-13", SetProcessWorkingSetSize(SELF, 1, PAGE));
    SHOW("ws-min-1", SetProcessWorkingSetSize(SELF, 1, 400 * PAGE));
    GetProcessWorkingSetSizeEx_p(SELF, &lo, &hi, &flags);
    printf("observe ws-min-1-gives %d %d %lu\n", (int)(lo / PAGE), (int)(hi / PAGE), flags);
    SHOW("ws-zero", SetProcessWorkingSetSize(SELF, 0, 0));
    SHOW("ws-huge", SetProcessWorkingSetSize(SELF, (SIZE_T)(1ull << 50), (SIZE_T)(1ull << 51)));
    SHOW("ws-both-min-flags", SetProcessWorkingSetSizeEx_p(SELF, 100 * PAGE, 400 * PAGE, 3));
    SHOW("ws-flag-16", SetProcessWorkingSetSizeEx_p(SELF, 100 * PAGE, 400 * PAGE, 16));
    SHOW("ws-hard-min", SetProcessWorkingSetSizeEx_p(SELF, 100 * PAGE, 400 * PAGE, 1));
    GetProcessWorkingSetSizeEx_p(SELF, &lo, &hi, &flags);
    printf("observe ws-hard-min-flags %lu\n", flags);
    SHOW("shutdown-level-0x4ff", SetProcessShutdownParameters(0x4FF, 0));
    SHOW("shutdown-level-0x500", SetProcessShutdownParameters(0x500, 0));
    SHOW("shutdown-flags-2", SetProcessShutdownParameters(0x280, 2));
    BOOL on = 7;
    SHOW("debugger-null-out", CheckRemoteDebuggerPresent(SELF, NULL));
    SHOW("debugger-null-handle", CheckRemoteDebuggerPresent(NULL, &on));
    HANDLE limited = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    SHOW("debugger-limited", CheckRemoteDebuggerPresent(limited, &on));
    SHOW("boost-limited", GetProcessPriorityBoost(limited, &on));
    flags = 77, on = 77;
    SHOW("dep-get", GetProcessDEPPolicy(SELF, &flags, &on));
    printf("observe dep-get-gives %lu %d\n", flags, on);
    SHOW("dep-set", SetProcessDEPPolicy(1));
    SHOW("dep-system", GetSystemDEPPolicy());
    SHOW("version-none", GetProcessVersion(0x7FFFFFF0));
}

/// A package that is not installed, by its family name, and no name.
static void virtualization(void) {
    FN(HRESULT, GetProcessesInVirtualizationContext, PCWSTR, UINT32 *, HANDLE **);
    UINT32 count = 9;
    HANDLE *list = (HANDLE *)exe;
    STATUS("virtualization", GetProcessesInVirtualizationContext_p(L"Minwine.None_8wekyb3d8bbwe", &count, &list));
    printf("observe virtualization-out %u %d\n", count, list == NULL);
    count = 9, list = (HANDLE *)exe;
    STATUS("virtualization-no-name", GetProcessesInVirtualizationContext_p(NULL, &count, &list));
    printf("observe virtualization-no-name-out %u %d\n", count, list == NULL);
}

static void targets(void) {
    FN(BOOL, SetProcessDynamicEHContinuationTargets, HANDLE, USHORT, void *);
    FN(BOOL, SetProcessDynamicEnforcedCetCompatibleRanges, HANDLE, USHORT, void *);
    ULONG_PTR target[2] = {(ULONG_PTR)settings, 1}, range[3] = {(ULONG_PTR)settings & ~(ULONG_PTR)4095, PAGE, 1};
    SHOW("eh-none", SetProcessDynamicEHContinuationTargets_p(SELF, 0, NULL));
    SHOW("eh-one", SetProcessDynamicEHContinuationTargets_p(SELF, 1, target));
    SHOW("cet-none", SetProcessDynamicEnforcedCetCompatibleRanges_p(SELF, 0, NULL));
    SHOW("cet-one", SetProcessDynamicEnforcedCetCompatibleRanges_p(SELF, 1, range));
}

static void system_wide(void) {
    FN(BOOL, GetSystemFileCacheSize, PSIZE_T, PSIZE_T, PDWORD);
    FN(BOOL, SetSystemFileCacheSize, SIZE_T, SIZE_T, DWORD);
    SIZE_T lo = 0, hi = 0;
    DWORD flags = 0, allowed = 0, used = 0;
    SHOW("file-cache", GetSystemFileCacheSize_p(&lo, &hi, &flags));
    printf("observe file-cache-pages %llu %llu flags %lu\n", (unsigned long long)lo / PAGE,
           (unsigned long long)hi / PAGE, flags);
    SHOW("file-cache-set", SetSystemFileCacheSize_p(lo, hi, 0));
    SHOW("registry-quota", GetSystemRegistryQuota(&allowed, &used));
    printf("observe registry-quota-allowed 0x%lx\n", allowed);
    FN(HRESULT, GetMachineTypeAttributes, USHORT, int *);
    static const USHORT MACHINES[] = {0, 0x14C, 0x1C4, 0x8664, 0xAA64, 0xA641, 0xA64E};
    for (int i = 0; i < 7; i++) {
        int a = -1;
        HRESULT hr = GetMachineTypeAttributes_p(MACHINES[i], &a);
        printf("observe machine-0x%x 0x%08lx %d\n", MACHINES[i], hr, a);
    }
    FN(BOOL, GetNumaProximityNodeEx, ULONG, PUSHORT);
    FN(BOOL, GetNumaNodeNumberFromHandle, HANDLE, PUSHORT);
    FN(BOOL, GetNumaAvailableMemoryNodeEx, USHORT, PULONGLONG);
    USHORT node = 77;
    UCHAR small = 77;
    ULONGLONG bytes;
    for (ULONG i = 0; i < 2; i++) {
        SHOW(i ? "proximity-ex-12345" : "proximity-ex-0", GetNumaProximityNodeEx_p(i * 12345, &node));
        printf("observe proximity-ex-node %u\n", node);
        SHOW(i ? "proximity-12345" : "proximity-0", GetNumaProximityNode(i * 12345, &small));
        printf("observe proximity-node %u\n", small);
    }
    SHOW("numa-available-node-4000", GetNumaAvailableMemoryNodeEx_p(4000, &bytes));
    HANDLE f = CreateFileA(exe, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    node = 77;
    SHOW("numa-of-file", GetNumaNodeNumberFromHandle_p(f, &node));
    printf("observe numa-of-file-node %u\n", node);
    SHOW("numa-of-event", GetNumaNodeNumberFromHandle_p(CreateEventA(NULL, 0, 0, NULL), &node));
    SHOW("numa-of-null", GetNumaNodeNumberFromHandle_p(NULL, &node));
}

/// Start "<this> exit 7" with one attribute; the update, the start and the
/// child's exit code.
static void attribute(const char *what, DWORD_PTR id, void *value, SIZE_T size, BOOL inherit) {
    char line[MAX_PATH + 16], list[512];
    STARTUPINFOEXA si;
    PROCESS_INFORMATION pi;
    SIZE_T n = sizeof list;
    memset(&si, 0, sizeof si);
    si.StartupInfo.cb = sizeof si;
    si.lpAttributeList = (void *)list;
    InitializeProcThreadAttributeList(si.lpAttributeList, 1, 0, &n);
    SetLastError(0);
    if (!UpdateProcThreadAttribute(si.lpAttributeList, 0, id, value, size, NULL, NULL)) {
        printf("observe attr-%s update 0 %lu\n", what, GetLastError());
        return;
    }
    snprintf(line, sizeof line, "\"%s\" exit 7", exe);
    if (!CreateProcessA(NULL, line, NULL, NULL, inherit, EXTENDED_STARTUPINFO_PRESENT, NULL, NULL, &si.StartupInfo,
                        &pi)) {
        printf("observe attr-%s create 0 %lu\n", what, GetLastError());
        return;
    }
    DWORD code = 0;
    if (WaitForSingleObject(pi.hProcess, 10000) != WAIT_OBJECT_0)
        TerminateProcess(pi.hProcess, 0xDEAD);
    WaitForSingleObject(pi.hProcess, 10000);
    GetExitCodeProcess(pi.hProcess, &code);
    printf("observe attr-%s create 1 exit 0x%lx\n", what, code);
}

static void attributes(void) {
    char list[512], text[64];
    SIZE_T n = sizeof list;
    LPPROC_THREAD_ATTRIBUTE_LIST l = (void *)list;
    WORD node = 0;
    ULONG64 v[4] = {0};
    InitializeProcThreadAttributeList(l, 1, 0, &n);
    SHOW("attr-first", UpdateProcThreadAttribute(l, 0, 0x20004, &node, 2, NULL, NULL));
    SHOW("attr-twice", UpdateProcThreadAttribute(l, 0, 0x20004, &node, 2, NULL, NULL));
    SHOW("attr-past-count", UpdateProcThreadAttribute(l, 0, 0x20000, v, 8, NULL, NULL));
    InitializeProcThreadAttributeList(l, 1, 0, &n);
    SHOW("attr-flags-1", UpdateProcThreadAttribute(l, 1, 0x20004, &node, 2, NULL, NULL));
    SHOW("attr-null-value", UpdateProcThreadAttribute(l, 0, 0x20000, NULL, 8, NULL, NULL));
    // Again with room for two.
    char two[512];
    SIZE_T room = sizeof two;
    InitializeProcThreadAttributeList((void *)two, 2, 0, &room);
    SHOW("attr-room-first", UpdateProcThreadAttribute((void *)two, 0, 0x20004, &node, 2, NULL, NULL));
    SHOW("attr-room-twice", UpdateProcThreadAttribute((void *)two, 0, 0x20004, &node, 2, NULL, NULL));
    // Each known number: the sizes it takes.
    static const DWORD IDS[] = {0x20000, 0x20002, 0x30003, 0x20004, 0x30005, 0x30006, 0x20007, 0x20009, 0x2000B,
                                0x2000D, 0x2000E, 0x2000F, 0x20010, 0x20012, 0x20016, 0x20018, 0x20019, 0x2001A,
                                0x3001B, 0x2001D, 0x203FF};
    static const SIZE_T SIZES[] = {0, 1, 2, 4, 8, 12, 16, 24, 32, 64};
    for (int i = 0; i < 21; i++) {
        printf("observe attr-sizes-0x%lx", IDS[i]);
        DWORD last = 0;
        for (int s = 0; s < 10; s++) {
            char fresh[512];
            n = sizeof fresh;
            InitializeProcThreadAttributeList((void *)fresh, 1, 0, &n);
            if (UpdateProcThreadAttribute((void *)fresh, 0, IDS[i], v, SIZES[s], NULL, NULL))
                printf(" %d", (int)SIZES[s]);
            else
                last = GetLastError();
        }
        printf(" else %lu\n", last);
    }
    // The hints, with values out of range.
    node = 4000;
    attribute("node-4000", 0x20004, &node, 2, FALSE);
    GROUP_AFFINITY group;
    memset(&group, 0, sizeof group);
    attribute("group-mask-0", 0x30003, &group, sizeof group, FALSE);
    group.Mask = 1;
    group.Group = 99;
    attribute("group-99", 0x30003, &group, sizeof group, FALSE);
    PROCESSOR_NUMBER ideal = {0, 255, 0};
    attribute("ideal-255", 0x30005, &ideal, sizeof ideal, FALSE);
    static const WORD MACHINES[] = {0, 0x14C, 0x8664, 0xAA64, 0x1234};
    for (int i = 0; i < 5; i++) {
        WORD m = MACHINES[i];
        snprintf(text, sizeof text, "machine-0x%x", m);
        attribute(text, 0x20019, &m, 2, FALSE);
    }
    HANDLE h = NULL;
    attribute("parent-null", 0x20000, &h, sizeof h, FALSE);
    h = SELF;
    attribute("parent-self", 0x20000, &h, sizeof h, FALSE);
    attribute("parent-self-inherit", 0x20000, &h, sizeof h, TRUE);
    h = OpenProcess(PROCESS_QUERY_INFORMATION, FALSE, GetCurrentProcessId());
    attribute("parent-access", 0x20000, &h, sizeof h, FALSE);
    h = NULL;
    attribute("job-null", 0x2000D, &h, sizeof h, FALSE);
    h = CreateEventA(NULL, 0, 0, NULL);
    attribute("job-event", 0x2000D, &h, sizeof h, FALSE);
    h = CreateJobObjectA(NULL, NULL);
    attribute("job", 0x2000D, &h, sizeof h, FALSE);
    v[0] = ~0ull;
    attribute("mitigation-all-bits", 0x20007, v, 8, FALSE);
    v[0] = 1;
    attribute("mitigation-dep", 0x20007, v, 8, FALSE);
    attribute("audit-1", 0x20018, v, 8, FALSE);
    DWORD d = 0x80;
    attribute("child-policy-0x80", 0x2000E, &d, 4, FALSE);
    attribute("desktop-app-0x80", 0x20012, &d, 4, FALSE);
    attribute("all-app-packages-0x80", 0x2000F, &d, 4, FALSE);
    d = 1;
    attribute("component-filter-1", 0x2001A, &d, 4, FALSE);
    d = 0xFFFFFFFF;
    attribute("protection-same", 0x2000B, &d, 4, FALSE);
    d = 0;
    attribute("protection-0", 0x2000B, &d, 4, FALSE);
    v[0] = 0;
    attribute("xstate-0", 0x3001B, v, 8, FALSE);
    v[0] = 1ull << 18;
    attribute("xstate-amx", 0x3001B, v, 8, FALSE);
    memset(v, 0, sizeof v);
    attribute("security-capabilities-empty", 0x20009, v, 24, FALSE);
}

static void jobs(void) {
    FN(BOOL, CreateJobSet, ULONG, void *, ULONG);
    FN(DWORD, QueryIoRateControlInformationJobObject, HANDLE, PCWSTR, void **, ULONG *);
    FN(DWORD, SetIoRateControlInformationJobObject, HANDLE, void *);
    NT(NtTerminateJobObject, HANDLE, LONG);
    HANDLE job = CreateJobObjectA(NULL, NULL);
    struct {
        HANDLE job;
        DWORD level, flags;
    } set[2] = {{job, 1, 0}, {CreateJobObjectA(NULL, NULL), 2, 0}};
    SHOW("job-set-0", CreateJobSet_p(0, NULL, 0));
    SHOW("job-set-1", CreateJobSet_p(1, set, 0));
    SHOW("job-set-2", CreateJobSet_p(2, set, 0));
    SHOW("job-set-flags", CreateJobSet_p(2, set, 1));
    void *blocks = NULL;
    ULONG count = 0;
    char rate[64] = {0};
    SHOW("io-rate-query", QueryIoRateControlInformationJobObject_p(job, NULL, &blocks, &count));
    SHOW("io-rate-set", SetIoRateControlInformationJobObject_p(job, rate));
    struct {
        LONG64 iops, bandwidth, reserved;
        PCWSTR volume;
        ULONG base, flags;
    } control = {1000, 0, 0, NULL, 0, 1};
    SHOW("io-rate-enable", SetIoRateControlInformationJobObject_p(job, &control));
    SHOW("io-rate-query-enabled", QueryIoRateControlInformationJobObject_p(job, NULL, &blocks, &count));
    printf("observe io-rate-query-enabled-blocks %lu\n", count);
    SHOW("job-terminate-null", TerminateJobObject(NULL, 1));
    SHOW("job-terminate-empty", TerminateJobObject(job, 1));
    STATUS("nt-job-terminate-empty", NtTerminateJobObject_p(job, 1));
    STATUS("nt-job-terminate-process", NtTerminateJobObject_p(SELF, 1));
    // A job that was terminated still takes processes.
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    char line[MAX_PATH + 16];
    snprintf(line, sizeof line, "\"%s\" exit 7", exe);
    if (CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) {
        SHOW("job-assign-after-terminate", AssignProcessToJobObject(job, pi.hProcess));
        SHOW("job-terminate", TerminateJobObject(job, 0x55));
        SHOW("job-terminate-waits", WaitForSingleObject(pi.hProcess, 10000));
        DWORD code = 0;
        GetExitCodeProcess(pi.hProcess, &code);
        printf("observe job-terminate-code 0x%lx\n", code);
        SHOW("job-assign-ended", AssignProcessToJobObject(CreateJobObjectA(NULL, NULL), pi.hProcess));
    }
    snprintf(line, sizeof line, "\"%s\" exit 0", exe);
    SHOW("winexec", WinExec(line, SW_HIDE));
    SHOW("winexec-missing", WinExec("m11-k32-no-such-program.exe", SW_HIDE));
    SHOW("winexec-missing-directory", WinExec("C:\\nowhere\\none.exe", SW_HIDE));
    SHOW("winexec-empty", WinExec("", SW_HIDE));
    char path[MAX_PATH + 32];
    GetTempPathA(MAX_PATH, path);
    strcat(path, "m11_procmem_probe.exe");
    HANDLE f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD wrote;
    WriteFile(f, "not a program", 13, &wrote, NULL);
    CloseHandle(f);
    snprintf(line, sizeof line, "\"%s\"", path);
    SHOW("winexec-not-a-program", WinExec(line, SW_HIDE));
    DeleteFileA(path);
}

/// One policy: the set, then what the query reports.
static void policy(const char *what, int id, DWORD flags) {
    typedef BOOL(WINAPI * set_t)(int, void *, SIZE_T);
    typedef BOOL(WINAPI * get_t)(HANDLE, int, void *, SIZE_T);
    static set_t set;
    static get_t get;
    if (!set) {
        set = (set_t)(void *)proc_of("kernel32.dll", "SetProcessMitigationPolicy");
        get = (get_t)(void *)proc_of("kernel32.dll", "GetProcessMitigationPolicy");
        if (!set || !get)
            exit(1);
    }
    DWORD now[2] = {0, 0};
    SetLastError(0);
    BOOL ok = set(id, &flags, 4);
    DWORD e = GetLastError();
    get(SELF, id, now, id ? 4 : 8);
    printf("observe policy-%s set-0x%lx %d %lu then 0x%lx\n", what, flags, ok, e, now[0]);
}

static void policies(void) {
    // The order matters: a policy cannot be taken back, and the last ones
    // stop code this program could need.
    policy("aslr-force", 1, 2);
    policy("aslr-none", 1, 0);
    policy("strict-handles", 3, 3);
    policy("strict-handles-none", 3, 0);
    policy("extension-points", 6, 1);
    policy("fonts", 9, 1);
    policy("fonts-reserved-bits", 9, 0x80);
    policy("image-load", 10, 5);
    policy("side-channel", 14, 1);
    policy("shadow-stack", 15, 1);
    policy("redirection-trust", 16, 1);
    policy("pointer-auth", 17, 1);
    policy("sehop", 18, 1);
    policy("options-mask", 5, 1);
    policy("payload", 12, 1);
    policy("syscall-filter", 11, 1);
    policy("control-flow-guard", 7, 1);
    policy("child-process", 13, 1);
    policy("unknown-99", 99, 1);
    DWORD dep[2] = {0, 0};
    SetLastError(0);
    typedef BOOL(WINAPI * set_t)(int, void *, SIZE_T);
    set_t set = (set_t)(void *)proc_of("kernel32.dll", "SetProcessMitigationPolicy");
    BOOL ok = set(0, dep, sizeof dep);
    printf("observe policy-dep-off %d %lu\n", ok, GetLastError());
    dep[0] = 1, dep[1] = 1;
    SHOW("policy-dep-on", set(0, dep, sizeof dep));
    SHOW("policy-size-8", set(9, dep, 8));
    policy("signature", 8, 1);
    policy("system-calls", 4, 1);
    policy("dynamic-code", 2, 1);
    DONE("policy-dynamic-code-effect", VirtualAlloc(NULL, PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE));
}

static void null_policy(void) {
    typedef BOOL(WINAPI * set_t)(int, void *, SIZE_T);
    set_t set = (set_t)(void *)proc_of("kernel32.dll", "SetProcessMitigationPolicy");
    if (set)
        SHOW("policy-null", set(9, NULL, 4));
}

static const struct {
    const char *name;
    void (*run)(void);
} SECTIONS[] = {{"locks", locks},           {"writes", writes},       {"advice", advice},
                {"mappings", mappings},     {"information", information}, {"settings", settings},
                {"system", system_wide},    {"attributes", attributes},   {"jobs", jobs},
                {"policies", policies},     {"null-policy", null_policy}, {"virtualization", virtualization},
                {"targets", targets}};

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    GetModuleFileNameA(NULL, exe, sizeof exe);
    if (argc > 2 && !strcmp(argv[1], "exit"))
        return atoi(argv[2]);
    for (int i = 0; i < (int)(sizeof SECTIONS / sizeof *SECTIONS); i++) {
        if (argc > 1) {
            if (!strcmp(argv[1], SECTIONS[i].name)) {
                SECTIONS[i].run();
                return 0;
            }
            continue;
        }
        char line[MAX_PATH + 32];
        STARTUPINFOA si;
        PROCESS_INFORMATION pi;
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
        si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
        si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
        SetHandleInformation(si.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        printf("section %s\n", SECTIONS[i].name);
        snprintf(line, sizeof line, "\"%s\" %s", exe, SECTIONS[i].name);
        if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            printf("section %s did not start: %lu\n", SECTIONS[i].name, GetLastError());
            continue;
        }
        DWORD code = 0;
        if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 0xDEAD);
        WaitForSingleObject(pi.hProcess, 10000);
        GetExitCodeProcess(pi.hProcess, &code);
        printf("section %s exit 0x%lx\n", SECTIONS[i].name, code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    return 0;
}
