// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11, D1112: what a process is told about itself and sets on itself, and
// the system's times, limits and NUMA memory, each function by its
// documented contract. Self-checking (D49, oracle = no): Wine lacks several
// and answers others differently. The error numbers are those of Windows
// Server 2025 in run 51620172278 (D1157), and in 32-bit code in run
// 51756426351 (D1260). What neither it nor Microsoft says
// is an "observe" line, which never fails. The functions are looked up with
// GetProcAddress, so a missing export is a FAIL line. Relations only: no
// pids, times or sizes of this machine.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void observe(const char *what, long long value, DWORD error) {
    printf("observe %s: %lld %lu\n", what, value, (unsigned long)error);
}

static FARPROC proc_of(const char *name) {
    FARPROC p = GetProcAddress(GetModuleHandleA("kernel32.dll"), name);
    if (!p) {
        printf("export %s: FAIL\n", name);
        fails++;
    }
    return p;
}

#define FN(ret, name, ...)                                                                                             \
    typedef ret(WINAPI *name##_t)(__VA_ARGS__);                                                                        \
    name##_t p##name = (name##_t)(void *)proc_of(#name)

#define WOW64 (sizeof(void *) == 4)
#define SELF GetCurrentProcess()
#define BAD ((HANDLE)(ULONG_PTR)0x1230)
/// A BOOL call that must fail with `code`.
#define REFUSED(call, code) (SetLastError(0), !(call) && GetLastError() == (code))
#define OBSERVE(what, call)                                                                                            \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(call);                                                                              \
        observe(what, r_, GetLastError());                                                                             \
    } while (0)

static void information(void) {
    FN(BOOL, GetProcessInformation, HANDLE, int, void *, DWORD);
    FN(BOOL, SetProcessInformation, HANDLE, int, void *, DWORD);
    if (!pGetProcessInformation || !pSetProcessInformation)
        return;
    // ProcessMemoryPriority (0): normal, 5, until it is set.
    ULONG p = 0;
    check("memory-priority-default", pGetProcessInformation(SELF, 0, &p, 4) && p == 5);
    p = 2;
    check("memory-priority-set", pSetProcessInformation(SELF, 0, &p, 4));
    p = 0;
    check("memory-priority-kept", pGetProcessInformation(SELF, 0, &p, 4) && p == 2);
    p = 6;
    check("memory-priority-6", REFUSED(pSetProcessInformation(SELF, 0, &p, 4), ERROR_INVALID_PARAMETER));
    p = 5;
    pSetProcessInformation(SELF, 0, &p, 4);
    // ProcessPowerThrottling (4): version 1, control mask, state mask.
    ULONG t[3] = {1, 1, 1};
    check("throttling-set", pSetProcessInformation(SELF, 4, t, 12));
    memset(t, 0, sizeof t);
    t[0] = 1;
    check("throttling-kept", pGetProcessInformation(SELF, 4, t, 12) && t[0] == 1 && t[1] == 1 && t[2] == 1);
    ULONG bad[3] = {9, 0, 0};
    check("throttling-version", REFUSED(pSetProcessInformation(SELF, 4, bad, 12), ERROR_INVALID_PARAMETER));
    ULONG off[3] = {1, 0, 0};
    check("throttling-off", pSetProcessInformation(SELF, 4, off, 12));
    bad[0] = 2;
    check("throttling-get-version", REFUSED(pGetProcessInformation(SELF, 4, bad, 12), ERROR_INVALID_PARAMETER));
    ULONG timer[3] = {1, 4, 0};
    check("throttling-timer", pSetProcessInformation(SELF, 4, timer, 12));
    // PROCESS_MEMORY_EXHAUSTION_INFO ends with a ULONG_PTR.
    ULONG exhaustion[4] = {1, 0, 0, 0};
    check("memory-exhaustion", pSetProcessInformation(SELF, 1, exhaustion, 8 + sizeof(ULONG_PTR)));
    // ProcessAppMemoryInfo (2).
    ULONG64 m[4] = {0};
    check("app-memory", pGetProcessInformation(SELF, 2, m, 32) && m[0] > 0 && m[1] > 0 && m[2] >= m[1]);
    // ProcessProtectionLevelInfo (7): PROTECTION_LEVEL_NONE.
    DWORD level = 0;
    check("protection-none", pGetProcessInformation(SELF, 7, &level, 4) && level == 0xFFFFFFFE);
    // ProcessLeapSecondInfo (8) and ProcessMachineTypeInfo (9).
    ULONG leap[2] = {7, 7};
    check("leap-second", pGetProcessInformation(SELF, 8, leap, 8) && leap[0] <= 1);
    USHORT machine[4] = {0};
    check("machine", pGetProcessInformation(SELF, 9, machine, 8) && machine[0] == (sizeof(void *) == 8 ? 0x8664 : 0x014C) && (machine[2] & 1));
    check("info-bad-handle", REFUSED(pGetProcessInformation(BAD, 0, &p, 4), ERROR_INVALID_HANDLE));
    check("info-null", REFUSED(pGetProcessInformation(SELF, 0, NULL, 4), ERROR_NOACCESS));
    check("info-size", REFUSED(pGetProcessInformation(SELF, 8, &p, 4), ERROR_BAD_LENGTH));
    check("info-class-6", REFUSED(pGetProcessInformation(SELF, 6, &p, 4), ERROR_INVALID_PARAMETER));
    check("info-set-class-2", REFUSED(pSetProcessInformation(SELF, 2, &p, 4), ERROR_INVALID_PARAMETER));
    check("info-set-class-10",
          REFUSED(pSetProcessInformation(SELF, 10, &p, 4), WOW64 ? ERROR_INVALID_PARAMETER : ERROR_NOT_SUPPORTED));
    check("info-class-11", WOW64 ? REFUSED(pGetProcessInformation(SELF, 11, &p, 4), ERROR_INVALID_PARAMETER)
                                 : pGetProcessInformation(SELF, 11, &p, 4));
    check("info-class-11-size", REFUSED(pGetProcessInformation(SELF, 11, m, 8), ERROR_BAD_LENGTH));
    check("info-class-3-sizes", REFUSED(pGetProcessInformation(SELF, 3, &p, 4), ERROR_BAD_LENGTH) &&
                                    REFUSED(pGetProcessInformation(SELF, 3, m, 8), ERROR_BAD_LENGTH));
    OBSERVE("info-class-99", pGetProcessInformation(SELF, 99, &p, 4));
    HANDLE limited = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    check("info-limited", limited && pGetProcessInformation(limited, 0, &p, 4));
    check("info-set-access", REFUSED(pSetProcessInformation(limited, 0, &p, 4), ERROR_ACCESS_DENIED));
    CloseHandle(limited);
}

static void settings(void) {
    FN(BOOL, GetProcessPriorityBoost, HANDLE, PBOOL);
    FN(BOOL, SetProcessPriorityBoost, HANDLE, BOOL);
    FN(BOOL, GetProcessShutdownParameters, LPDWORD, LPDWORD);
    FN(BOOL, SetProcessShutdownParameters, DWORD, DWORD);
    FN(BOOL, GetProcessWorkingSetSize, HANDLE, PSIZE_T, PSIZE_T);
    FN(BOOL, SetProcessWorkingSetSize, HANDLE, SIZE_T, SIZE_T);
    FN(BOOL, GetProcessWorkingSetSizeEx, HANDLE, PSIZE_T, PSIZE_T, PDWORD);
    FN(BOOL, SetProcessWorkingSetSizeEx, HANDLE, SIZE_T, SIZE_T, DWORD);
    if (fails)
        return;
    BOOL b = 7;
    check("boost-default", pGetProcessPriorityBoost(SELF, &b) && b == FALSE);
    check("boost-set", pSetProcessPriorityBoost(SELF, TRUE) && pGetProcessPriorityBoost(SELF, &b) && b == TRUE);
    check("boost-bad-handle", REFUSED(pSetProcessPriorityBoost(BAD, TRUE), ERROR_INVALID_HANDLE));
    pSetProcessPriorityBoost(SELF, FALSE);

    DWORD level = 0, flags = 9;
    check("shutdown-default", pGetProcessShutdownParameters(&level, &flags) && level == 0x280 && flags == 0);
    check("shutdown-set", pSetProcessShutdownParameters(0x300, SHUTDOWN_NORETRY) &&
                              pGetProcessShutdownParameters(&level, &flags) && level == 0x300 &&
                              flags == SHUTDOWN_NORETRY);
    // Learn reserves the levels above 0x4FF; Windows takes 0x500.
    check("shutdown-level-0x500", pSetProcessShutdownParameters(0x500, 0));
    check("shutdown-flags-2", REFUSED(pSetProcessShutdownParameters(0x280, 2), 641));
    pSetProcessShutdownParameters(0x280, 0);

    SIZE_T lo = 0, hi = 0;
    check("ws-default", pGetProcessWorkingSetSize(SELF, &lo, &hi) && lo == 50 * 4096 && hi == 345 * 4096);
    check("ws-default-flags", pGetProcessWorkingSetSizeEx(SELF, &lo, &hi, &flags) && flags == 10);
    check("ws-set", pSetProcessWorkingSetSize(SELF, 100 * 4096, 400 * 4096) &&
                        pGetProcessWorkingSetSize(SELF, &lo, &hi) && lo == 100 * 4096 && hi == 400 * 4096);
    check("ws-raised", pSetProcessWorkingSetSize(SELF, 1, 400 * 4096) && pGetProcessWorkingSetSize(SELF, &lo, &hi) &&
                           lo == 20 * 4096);
    check("ws-min-above-max",
          REFUSED(pSetProcessWorkingSetSize(SELF, 400 * 4096, 100 * 4096), ERROR_INVALID_PARAMETER));
    check("ws-both-flags",
          REFUSED(pSetProcessWorkingSetSizeEx(SELF, 100 * 4096, 400 * 4096, 3), ERROR_INVALID_PARAMETER));
    check("ws-zero", REFUSED(pSetProcessWorkingSetSize(SELF, 0, 0), ERROR_INVALID_PARAMETER));
    check("ws-trim", pSetProcessWorkingSetSize(SELF, (SIZE_T)-1, (SIZE_T)-1));
    check("ws-bad-handle", REFUSED(pSetProcessWorkingSetSize(BAD, 100 * 4096, 400 * 4096), ERROR_INVALID_HANDLE));
}

static void identity(void) {
    FN(DWORD, GetProcessVersion, DWORD);
    FN(BOOL, CheckRemoteDebuggerPresent, HANDLE, PBOOL);
    FN(BOOL, IsProcessCritical, HANDLE, PBOOL);
    FN(BOOL, GetProcessIoCounters, HANDLE, PIO_COUNTERS);
    FN(BOOL, GetProcessDEPPolicy, HANDLE, LPDWORD, PBOOL);
    FN(BOOL, SetProcessDEPPolicy, DWORD);
    FN(int, GetSystemDEPPolicy, void);
    FN(HRESULT, GetProcessesInVirtualizationContext, PCWSTR, UINT32 *, HANDLE **);
    FN(BOOL, SetProcessDynamicEHContinuationTargets, HANDLE, USHORT, void *);
    FN(BOOL, SetProcessDynamicEnforcedCetCompatibleRanges, HANDLE, USHORT, void *);
    if (fails)
        return;
    const IMAGE_DOS_HEADER *dos = (void *)GetModuleHandleA(NULL);
    const IMAGE_NT_HEADERS *nt = (void *)((const char *)dos + dos->e_lfanew);
    DWORD v = MAKELONG(nt->OptionalHeader.MinorSubsystemVersion, nt->OptionalHeader.MajorSubsystemVersion);
    check("version-zero", pGetProcessVersion(0) == v);
    check("version-own-id", pGetProcessVersion(GetCurrentProcessId()) == v);
    SetLastError(0);
    check("version-bad-id", pGetProcessVersion(0x7FFFFFF0) == 0 && GetLastError() == ERROR_INVALID_PARAMETER);
    BOOL b = 7;
    check("debugger", pCheckRemoteDebuggerPresent(SELF, &b) && b == FALSE);
    check("debugger-bad-handle", REFUSED(pCheckRemoteDebuggerPresent(BAD, &b), ERROR_INVALID_HANDLE));
    check("debugger-null", REFUSED(pCheckRemoteDebuggerPresent(SELF, NULL), ERROR_INVALID_PARAMETER) &&
                               REFUSED(pCheckRemoteDebuggerPresent(NULL, &b), ERROR_INVALID_PARAMETER));
    b = 7;
    check("critical", pIsProcessCritical(SELF, &b) && b == FALSE);

    IO_COUNTERS a, c;
    char path[MAX_PATH + 32], data[4096] = {1};
    GetTempPathA(MAX_PATH, path);
    strcat(path, "m11_k32_process.tmp");
    check("io-before", pGetProcessIoCounters(SELF, &a));
    HANDLE f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    DWORD n = 0;
    for (int i = 0; i < 16; i++)
        WriteFile(f, data, sizeof data, &n, NULL);
    CloseHandle(f);
    check("io-write-counted", pGetProcessIoCounters(SELF, &c) &&
                                  c.WriteTransferCount >= a.WriteTransferCount + 16 * sizeof data &&
                                  c.WriteOperationCount >= a.WriteOperationCount + 16);

    DWORD flags;
#ifdef __i386__ // DEP is on for good in a 32-bit program (D1139).
    check("dep-get-32-bit", pGetProcessDEPPolicy(SELF, &flags, &b) && flags == 3 && b);
    check("dep-set-32-bit", REFUSED(pSetProcessDEPPolicy(1), ERROR_ACCESS_DENIED));
#else
    // The run shows success; that it is on for good follows from Learn, and
    // that ATL thunk emulation is off (2) from the 32-bit answer.
    check("dep-get-64-bit", pGetProcessDEPPolicy(SELF, &flags, &b) && (flags & PROCESS_DEP_ENABLE) && b);
    observe("dep-get-64-bit-flags", flags, 0);
    check("dep-set-64-bit", REFUSED(pSetProcessDEPPolicy(1), ERROR_NOT_SUPPORTED));
#endif
    int policy = pGetSystemDEPPolicy();
    check("dep-system", policy >= 0 && policy <= 3);
    observe("dep-system-policy", policy, 0);
    UINT32 count = 9;
    HANDLE *list = NULL;
    HRESULT hr = pGetProcessesInVirtualizationContext(L"Minwine.None_8wekyb3d8bbwe", &count, &list);
    check("virtualization-context", hr == S_OK && count == 0 && !list);
    count = 9;
    hr = pGetProcessesInVirtualizationContext(NULL, &count, &list);
    check("virtualization-context-no-name", hr == 1780 && count == 9); // RPC_X_NULL_REF_POINTER
    if (WOW64) {
        check("eh-targets-0", REFUSED(pSetProcessDynamicEHContinuationTargets(SELF, 0, NULL), ERROR_INVALID_PARAMETER));
        check("cet-ranges-0",
              REFUSED(pSetProcessDynamicEnforcedCetCompatibleRanges(SELF, 0, NULL), ERROR_INVALID_PARAMETER));
    } else { // Not observed yet.
        OBSERVE("eh-targets-0", pSetProcessDynamicEHContinuationTargets(SELF, 0, NULL));
        OBSERVE("cet-ranges-0", pSetProcessDynamicEnforcedCetCompatibleRanges(SELF, 0, NULL));
    }
}

static ULONGLONG ft(FILETIME f) { return ((ULONGLONG)f.dwHighDateTime << 32) | f.dwLowDateTime; }

static void system_wide(void) {
    FN(BOOL, GetSystemTimes, PFILETIME, PFILETIME, PFILETIME);
    FN(BOOL, GetSystemFileCacheSize, PSIZE_T, PSIZE_T, PDWORD);
    FN(BOOL, SetSystemFileCacheSize, SIZE_T, SIZE_T, DWORD);
    FN(BOOL, GetSystemRegistryQuota, PDWORD, PDWORD);
    FN(DWORD, WTSGetActiveConsoleSessionId, void);
    FN(HRESULT, GetMachineTypeAttributes, USHORT, int *);
    if (fails)
        return;
    FILETIME i, k, u, i2, k2, u2;
    BOOL ok = pGetSystemTimes(&i, &k, &u);
    Sleep(200);
    ok = ok && pGetSystemTimes(&i2, &k2, &u2);
    check("system-times-advance", ok && ft(i2) + ft(k2) + ft(u2) > ft(i) + ft(k) + ft(u));
    check("system-times-kernel-has-idle", ok && ft(k2) >= ft(i2));
    check("system-times-null", pGetSystemTimes(NULL, NULL, NULL));
    SIZE_T lo = 0, hi = 0;
    DWORD flags = 99;
    // The maximum does not fit a 32-bit SIZE_T.
    check("file-cache", WOW64 ? REFUSED(pGetSystemFileCacheSize(&lo, &hi, &flags), ERROR_ARITHMETIC_OVERFLOW)
                              : pGetSystemFileCacheSize(&lo, &hi, &flags) && lo <= hi && (flags & ~5u) == 0);
    observe("file-cache-flags", flags, 0);
    check("file-cache-set", !pSetSystemFileCacheSize(0, 0, 3));
    check("file-cache-set-without-privilege", REFUSED(pSetSystemFileCacheSize(lo, hi, 0), ERROR_ACCESS_DENIED));
    DWORD allowed = 0, used = 0;
    check("registry-quota", pGetSystemRegistryQuota(&allowed, &used) && used > 0 && allowed >= used);
    check("registry-quota-null", pGetSystemRegistryQuota(NULL, NULL));
    DWORD own = 0;
    ProcessIdToSessionId(GetCurrentProcessId(), &own);
    observe("console-session-is-own", pWTSGetActiveConsoleSessionId() == own, 0);
    int a = 0;
    check("machine-amd64", pGetMachineTypeAttributes(0x8664, &a) == S_OK && a == 3);
    check("machine-unknown", pGetMachineTypeAttributes(0x1234, &a) == S_OK && a == 0);
    // 32-bit x86 runs under WoW64: UserEnabled | Wow64Container (D1154).
    check("machine-i386", pGetMachineTypeAttributes(0x014C, &a) == S_OK && a == 5);
}

static void numa(void) {
    FN(BOOL, GetNumaAvailableMemoryNode, UCHAR, PULONGLONG);
    FN(BOOL, GetNumaAvailableMemoryNodeEx, USHORT, PULONGLONG);
    FN(BOOL, GetNumaNodeProcessorMask2, USHORT, PGROUP_AFFINITY, USHORT, PUSHORT);
    FN(BOOL, GetNumaProximityNode, ULONG, PUCHAR);
    FN(BOOL, GetNumaProximityNodeEx, ULONG, PUSHORT);
    FN(BOOL, GetNumaNodeNumberFromHandle, HANDLE, PUSHORT);
    if (fails)
        return;
    ULONGLONG bytes = 0, bytes_ex = 0;
    check("numa-available", pGetNumaAvailableMemoryNode(0, &bytes) && bytes > 0);
    check("numa-available-ex", pGetNumaAvailableMemoryNodeEx(0, &bytes_ex) && bytes_ex > 0);
    ULONG highest = 0;
    GetNumaHighestNodeNumber(&highest);
    check("numa-available-past", !pGetNumaAvailableMemoryNodeEx((USHORT)(highest + 1), &bytes));
    GROUP_AFFINITY one, g[8];
    USHORT need = 99;
    check("numa-mask2", pGetNumaNodeProcessorMask2(0, g, 8, &need) && need >= 1 && GetNumaNodeProcessorMaskEx(0, &one) &&
                            g[0].Mask == one.Mask && g[0].Group == one.Group);
    need = 99;
    check("numa-mask2-short",
          REFUSED(pGetNumaNodeProcessorMask2(0, NULL, 0, &need), ERROR_INSUFFICIENT_BUFFER) && need >= 1);
    check("numa-mask2-past",
          REFUSED(pGetNumaNodeProcessorMask2((USHORT)(highest + 1), g, 8, &need), ERROR_INVALID_PARAMETER));
    UCHAR node = 9;
    USHORT node_ex = 9;
    check("numa-proximity-0", pGetNumaProximityNode(0, &node) && node == 0 && pGetNumaProximityNodeEx(0, &node_ex) &&
                                  node_ex == 0);
    // Learn has 0xFF there; Windows answers 0 (run 51620172278).
    node = 9, node_ex = 9;
    check("numa-proximity-unknown", REFUSED(pGetNumaProximityNode(12345, &node), ERROR_NOT_FOUND) && node == 0 &&
                                        REFUSED(pGetNumaProximityNodeEx(12345, &node_ex), ERROR_NOT_FOUND) &&
                                        node_ex == 0);
    char exe[MAX_PATH];
    GetModuleFileNameA(NULL, exe, MAX_PATH);
    HANDLE f = CreateFileA(exe, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    check("numa-of-file", pGetNumaNodeNumberFromHandle(f, &node_ex) && node_ex <= highest);
    CloseHandle(f);
    f = CreateEventA(NULL, FALSE, FALSE, NULL);
    check("numa-of-event", REFUSED(pGetNumaNodeNumberFromHandle(f, &node_ex), ERROR_INVALID_HANDLE));
    CloseHandle(f);
    check("numa-of-bad-handle", REFUSED(pGetNumaNodeNumberFromHandle(BAD, &node_ex), ERROR_INVALID_HANDLE));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    information();
    settings();
    identity();
    system_wide();
    numa();
    printf("fails: %d\n", fails);
    return fails != 0;
}
