// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 slice 3a (D832): the kernel32 functions The Last of Us Part I, Hogwarts
// Legacy and God of War Ragnarok import or look up and minwine lacked,
// checked against native run 48995863837 of m11_sysinfo_probe
// (docs/m11-evidence/three-games/run-48995863837).
//
//   check glpi-*      GetLogicalProcessorInformation's size protocol, its
//                     errors and its relationships (package first, no group)
//   check flush-*     FlushProcessWriteBuffers returns, kernel32's is
//                     kernelbase's
//   check th-*        toolhelp process and thread snapshots: dwSize checks,
//                     the idle and System entries, this process and its
//                     threads, the ANSI forms, the snapshot errors
//   check perf-*      K32GetPerformanceInfo's cb checks and fields, psapi's
//                     GetPerformanceInfo (its own address)
//   check numa-*      GetNumaProcessorNode, GetNumaProcessorNodeEx and
//                     GetNumaNodeProcessorMaskEx: node 0 and the errors
//   check psapi-*     K32EnumProcessModulesEx's filters, K32GetModuleFileNameExA
//   check handles-*   GetProcessHandleCount follows a created and a closed
//                     handle
//   check package-*   GetCurrentPackageId and its neighbours: no package
//   check reg-*       kernel32's RegOpenKeyExA/RegQueryValueExA/RegCloseKey,
//                     their own entries, answer as advapi32's do
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. The values the native run shows for a VM (counts, sizes)
// are never compared; only the protocol and the relations are.

#include "k32.h"
#include <tlhelp32.h>
#include <psapi.h>

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

/// `label` holds when the call returned `ret` and left last error `err`.
static void answer(const char *label, unsigned long long got, unsigned long long ret, DWORD err) {
    DWORD e = GetLastError();
    verify(label, got == ret && e == err);
    if (got != ret || e != err) {
        out("  got ");
        dec((long long)got);
        out(" err=");
        dec(e);
        out("\n");
    }
}

static int same_w(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static HMODULE k32_, kb_;

static FARPROC k32(const char *name) {
    return GetProcAddress(k32_, name);
}

// ------------------------------------------------------------ glpi

static SYSTEM_LOGICAL_PROCESSOR_INFORMATION lpi_[1024];

static void glpi(void) {
    DWORD len = 0;
    SetLastError(12345);
    BOOL ok = GetLogicalProcessorInformation(0, &len);
    answer("glpi-null-buffer", ok, 0, ERROR_INSUFFICIENT_BUFFER);
    DWORD need = len;
    verify("glpi-need-multiple-of-32", need > 0 && need % 32 == 0 && need <= sizeof lpi_);
    len = 1;
    SetLastError(12345);
    answer("glpi-short-1", GetLogicalProcessorInformation(lpi_, &len), 0, ERROR_INSUFFICIENT_BUFFER);
    verify("glpi-short-1-len-is-need", len == need);
    SetLastError(12345);
    answer("glpi-null-length", GetLogicalProcessorInformation(lpi_, 0), 0, ERROR_INVALID_PARAMETER);
    len = need;
    SetLastError(12345);
    answer("glpi-null-buffer-with-length", GetLogicalProcessorInformation(0, &len), 0, ERROR_NOACCESS);
    verify("glpi-null-buffer-with-length-len-is-need", len == need);
    len = sizeof lpi_;
    SetLastError(12345);
    answer("glpi-larger", GetLogicalProcessorInformation(lpi_, &len), 1, 12345);
    verify("glpi-larger-len-is-need", len == need);
    DWORD n = need / sizeof lpi_[0];
    int kinds = 1, cores = 0, packages = 0, numa = 0;
    for (DWORD i = 0; i < n; i++) {
        int r = lpi_[i].Relationship;
        kinds &= r >= 0 && r <= 3;
        cores += r == RelationProcessorCore;
        packages += r == RelationProcessorPackage;
        numa += r == RelationNumaNode;
    }
    verify("glpi-kinds-0-to-3", kinds);
    verify("glpi-first-is-package", n && lpi_[0].Relationship == RelationProcessorPackage);
    verify("glpi-cores-packages-numa-present", cores && packages && numa);
}

// ------------------------------------------------------------ flush

static void flush(void) {
    FlushProcessWriteBuffers();
    FlushProcessWriteBuffers();
    verify("flush-returns-twice", 1);
    verify("flush-kernelbase-same-address",
           k32("FlushProcessWriteBuffers") == GetProcAddress(kb_, "FlushProcessWriteBuffers"));
}

// ------------------------------------------------------------ toolhelp

static PROCESSENTRY32W pe_;
static PROCESSENTRY32 pa_;
static THREADENTRY32 te_;
static HANDLE go_;

static DWORD WINAPI waiter(void *arg) {
    (void)arg;
    WaitForSingleObject(go_, INFINITE);
    return 0;
}

static void toolhelp(void) {
    DWORD me = GetCurrentProcessId(), tid = GetCurrentThreadId();
    go_ = CreateEventW(0, TRUE, FALSE, 0);
    DWORD worker = 0;
    HANDLE t = CreateThread(0, 0, waiter, 0, 0, &worker);
    SetThreadPriority(t, THREAD_PRIORITY_HIGHEST);

    SetLastError(12345);
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    answer("th-snap-process", s != INVALID_HANDLE_VALUE, 1, 12345);
    pe_.dwSize = 0;
    pe_.th32ProcessID = 77;
    SetLastError(12345);
    answer("th-first-size-0", Process32FirstW(s, &pe_), 0, ERROR_BAD_LENGTH);
    verify("th-first-size-0-untouched", pe_.dwSize == 0 && pe_.th32ProcessID == 77);
    pe_.dwSize = sizeof pe_ + 8;
    SetLastError(12345);
    answer("th-first-size-plus-8", Process32FirstW(s, &pe_), 0, ERROR_BAD_LENGTH);
    pe_.dwSize = sizeof pe_;
    SetLastError(12345);
    answer("th-first", Process32FirstW(s, &pe_), 1, 12345);
    verify("th-first-is-idle",
           pe_.th32ProcessID == 0 && same_w(pe_.szExeFile, L"[System Process]") && pe_.th32ParentProcessID == 0 &&
               pe_.dwSize == sizeof pe_);
    SetLastError(12345);
    answer("th-second", Process32NextW(s, &pe_), 1, 12345);
    verify("th-second-is-system", pe_.th32ProcessID == 4 && same_w(pe_.szExeFile, L"System"));
    int own = 0, count = 2, fields = 1;
    DWORD own_threads = 0;
    LONG own_base = 0;
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(0, path, MAX_PATH);
    const WCHAR *base = path;
    for (const WCHAR *p = path; *p; p++)
        if (*p == L'\\')
            base = p + 1;
    for (;;) {
        SetLastError(12345);
        if (!Process32NextW(s, &pe_)) {
            answer("th-next-at-end", 0, 0, ERROR_NO_MORE_FILES);
            break;
        }
        count++;
        fields &= pe_.cntUsage == 0 && pe_.th32DefaultHeapID == 0 && pe_.th32ModuleID == 0 && pe_.dwFlags == 0;
        for (const WCHAR *p = pe_.szExeFile; *p; p++)
            fields &= *p != L'\\';
        if (pe_.th32ProcessID == me) {
            own++;
            own_threads = pe_.cntThreads;
            own_base = pe_.pcPriClassBase;
            verify("th-own-name-is-exe-base-name", same_w(pe_.szExeFile, base));
        }
    }
    SetLastError(12345);
    answer("th-next-after-end", Process32NextW(s, &pe_), 0, ERROR_NO_MORE_FILES);
    verify("th-own-listed-once", own == 1);
    verify("th-own-threads-ge-2", own_threads >= 2);
    verify("th-usage-heap-module-flags-zero-no-path", fields);
    verify("th-more-than-2-processes", count > 2);
    pe_.dwSize = sizeof pe_;
    verify("th-first-again-restarts", Process32FirstW(s, &pe_) && pe_.th32ProcessID == 0);
    te_.dwSize = sizeof te_;
    SetLastError(12345);
    answer("th-thread-first-on-process-snapshot", Thread32First(s, &te_), 1, 12345);
    CloseHandle(s);

    // The ANSI forms.
    s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    pa_.dwSize = sizeof pe_;
    SetLastError(12345);
    answer("th-ansi-wide-size", Process32First(s, &pa_), 0, ERROR_BAD_LENGTH);
    pa_.dwSize = sizeof pa_;
    SetLastError(12345);
    answer("th-ansi-first", Process32First(s, &pa_), 1, 12345);
    verify("th-ansi-first-is-idle", pa_.th32ProcessID == 0 && same(pa_.szExeFile, "[System Process]"));
    verify("th-ansi-second-is-system", Process32Next(s, &pa_) && pa_.th32ProcessID == 4 && same(pa_.szExeFile, "System"));
    CloseHandle(s);

    // Threads.
    SetLastError(12345);
    s = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    answer("th-snap-thread", s != INVALID_HANDLE_VALUE, 1, 12345);
    te_.dwSize = 0;
    te_.th32ThreadID = 77;
    SetLastError(12345);
    answer("th-thread-first-size-0", Thread32First(s, &te_), 0, ERROR_BAD_LENGTH);
    verify("th-thread-first-size-0-untouched", te_.th32ThreadID == 77);
    te_.dwSize = sizeof te_;
    int mine = 0, calling = 0, high = 0, zero = 1;
    LONG calling_pri = -1, high_pri = -1;
    for (BOOL more = Thread32First(s, &te_); more; more = Thread32Next(s, &te_)) {
        zero &= te_.cntUsage == 0 && te_.tpDeltaPri == 0 && te_.dwFlags == 0 && te_.dwSize == sizeof te_;
        if (te_.th32OwnerProcessID != me)
            continue;
        mine++;
        if (te_.th32ThreadID == tid)
            calling = 1, calling_pri = te_.tpBasePri;
        if (te_.th32ThreadID == worker)
            high = 1, high_pri = te_.tpBasePri;
    }
    SetLastError(12345);
    answer("th-thread-next-at-end", Thread32Next(s, &te_), 0, ERROR_NO_MORE_FILES);
    verify("th-calling-and-worker-listed", calling && high);
    verify("th-own-thread-count-is-process-entry-count", (DWORD)mine == own_threads);
    verify("th-calling-thread-base-pri-is-class-base", calling_pri == own_base);
    verify("th-highest-thread-base-pri-is-class-base-plus-2", high_pri == own_base + 2);
    verify("th-thread-usage-delta-flags-zero", zero);
    pe_.dwSize = sizeof pe_;
    SetLastError(12345);
    answer("th-process-first-on-thread-snapshot", Process32FirstW(s, &pe_), 1, 12345);
    CloseHandle(s);

    // Snapshot errors.
    SetLastError(12345);
    s = CreateToolhelp32Snapshot(0, 0);
    answer("th-snap-flags-0", s != INVALID_HANDLE_VALUE, 1, 12345);
    CloseHandle(s);
    SetLastError(12345);
    s = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, 0xFFFFFFF0);
    answer("th-snap-module-bad-pid", s == INVALID_HANDLE_VALUE, 1, ERROR_INVALID_PARAMETER);
    SetLastError(12345);
    s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0xFFFFFFF0);
    answer("th-snap-process-bad-pid-ignored", s != INVALID_HANDLE_VALUE, 1, 12345);
    CloseHandle(s);

    SetEvent(go_);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    CloseHandle(go_);
}

// ------------------------------------------------------------ perf

static unsigned char perf_[sizeof(PERFORMANCE_INFORMATION) + 16];

static void perf(void) {
    PERFORMANCE_INFORMATION *p = (PERFORMANCE_INFORMATION *)perf_;
    verify("perf-struct-size-104", sizeof *p == 104);
    for (DWORD i = 0; i < sizeof perf_; i++)
        perf_[i] = 0xAB;
    SetLastError(12345);
    answer("perf-cb-size-1", K32GetPerformanceInfo(p, sizeof *p - 1), 0, ERROR_BAD_LENGTH);
    verify("perf-cb-size-1-untouched", perf_[0] == 0xAB);
    SetLastError(12345);
    answer("perf-cb-size+8", K32GetPerformanceInfo(p, sizeof *p + 8), 1, 12345);
    verify("perf-cb-is-size", p->cb == sizeof *p);
    verify("perf-past-struct-untouched", perf_[sizeof *p] == 0xAB);
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    MEMORYSTATUSEX m;
    m.dwLength = sizeof m;
    GlobalMemoryStatusEx(&m);
    verify("perf-page-size-is-system-info", p->PageSize == si.dwPageSize);
    verify("perf-commit-total-le-limit", p->CommitTotal <= p->CommitLimit && p->CommitPeak >= p->CommitTotal);
    verify("perf-physical-total-pages-is-total-phys", p->PhysicalTotal == m.ullTotalPhys / p->PageSize);
    verify("perf-commit-limit-pages-is-total-page-file", p->CommitLimit == m.ullTotalPageFile / p->PageSize);
    verify("perf-physical-available-le-total", p->PhysicalAvailable <= p->PhysicalTotal);
    verify("perf-kernel-total-is-paged-plus-nonpaged", p->KernelTotal == p->KernelPaged + p->KernelNonpaged);
    verify("perf-counts", p->ProcessCount > 0 && p->ThreadCount >= p->ProcessCount && p->HandleCount > p->ProcessCount);

    HMODULE ps = LoadLibraryA("psapi.dll");
    verify("perf-psapi-loaded", ps != 0);
    if (!ps)
        return;
    typedef BOOL(WINAPI * perf_fn)(PPERFORMANCE_INFORMATION, DWORD);
    perf_fn f = (perf_fn)(void *)GetProcAddress(ps, "GetPerformanceInfo");
    verify("perf-psapi-own-address", f && (FARPROC)f != k32("K32GetPerformanceInfo"));
    if (f) {
        SetLastError(12345);
        answer("perf-psapi-call", f(p, sizeof *p), 1, 12345);
        SetLastError(12345);
        answer("perf-psapi-cb-short", f(p, 4), 0, ERROR_BAD_LENGTH);
    }
    verify("perf-psapi-enum-processes", GetProcAddress(ps, "EnumProcesses") != 0);
}

// ------------------------------------------------------------ numa

static void numa(void) {
    UCHAR node = 7;
    SetLastError(12345);
    answer("numa-node-of-0", GetNumaProcessorNode(0, &node), 1, 12345);
    verify("numa-node-of-0-value", node == 0);
    node = 7;
    SetLastError(12345);
    answer("numa-node-of-255", GetNumaProcessorNode(255, &node), 0, ERROR_INVALID_PARAMETER);
    verify("numa-node-of-255-value", node == 255);
    PROCESSOR_NUMBER pn = {0, 0, 0};
    USHORT nx = 7;
    SetLastError(12345);
    answer("numa-ex-node-of-0", GetNumaProcessorNodeEx(&pn, &nx), 1, 12345);
    verify("numa-ex-node-of-0-value", nx == 0);
    pn.Group = 1;
    SetLastError(12345);
    answer("numa-ex-group-1", GetNumaProcessorNodeEx(&pn, &nx), 0, ERROR_INVALID_PARAMETER);
    verify("numa-ex-group-1-value", nx == 0xFFFF);
    pn.Group = 0;
    pn.Reserved = 1;
    nx = 7;
    SetLastError(12345);
    answer("numa-ex-reserved-1", GetNumaProcessorNodeEx(&pn, &nx), 0, ERROR_INVALID_PARAMETER);
    verify("numa-ex-reserved-1-value", nx == 0xFFFF);
    GROUP_AFFINITY ga;
    ga.Mask = 0;
    ga.Group = 9;
    ga.Reserved[0] = ga.Reserved[1] = ga.Reserved[2] = 9;
    SetLastError(12345);
    answer("numa-mask-ex-node-0", GetNumaNodeProcessorMaskEx(0, &ga), 1, 12345);
    DWORD_PTR pm = 0, sm = 0;
    GetProcessAffinityMask(GetCurrentProcess(), &pm, &sm);
    ULONGLONG m0 = 0;
    GetNumaNodeProcessorMask(0, &m0);
    verify("numa-mask-ex-is-node-mask-and-system-affinity", ga.Mask == m0 && ga.Mask == sm);
    verify("numa-mask-ex-group-0-reserved-zero",
           ga.Group == 0 && !ga.Reserved[0] && !ga.Reserved[1] && !ga.Reserved[2]);
    ULONG highest = 0;
    GetNumaHighestNodeNumber(&highest);
    ga.Mask = 5;
    SetLastError(12345);
    answer("numa-mask-ex-past-last", GetNumaNodeProcessorMaskEx((USHORT)(highest + 1), &ga), 0, ERROR_INVALID_PARAMETER);
    verify("numa-mask-ex-past-last-untouched", ga.Mask == 5);
}

// ------------------------------------------------------------ psapi

static HMODULE mods_[512], mods2_[512];
static char name_[MAX_PATH], name2_[MAX_PATH];

static void psapi(void) {
    HANDLE self = GetCurrentProcess();
    DWORD need = 0, need2 = 0;
    K32EnumProcessModules(self, mods_, sizeof mods_, &need);
    SetLastError(12345);
    answer("psapi-ex-default", K32EnumProcessModulesEx(self, mods2_, sizeof mods2_, &need2, LIST_MODULES_DEFAULT), 1,
           12345);
    int same_list = need == need2;
    for (DWORD i = 0; same_list && i < need / sizeof mods_[0]; i++)
        same_list = mods_[i] == mods2_[i];
    verify("psapi-ex-default-is-enum-process-modules", same_list);
    need2 = 77;
    SetLastError(12345);
    answer("psapi-ex-32bit", K32EnumProcessModulesEx(self, mods2_, sizeof mods2_, &need2, LIST_MODULES_32BIT), 1,
           ERROR_PARTIAL_COPY);
    verify("psapi-ex-32bit-needed-zero", need2 == 0);
    SetLastError(12345);
    answer("psapi-ex-all", K32EnumProcessModulesEx(self, mods2_, sizeof mods2_, &need2, LIST_MODULES_ALL), 1,
           ERROR_PARTIAL_COPY);
    verify("psapi-ex-all-needed", need2 == need);
    SetLastError(12345);
    answer("psapi-ex-flag-4", K32EnumProcessModulesEx(self, mods2_, sizeof mods2_, &need2, 4), 0,
           ERROR_INVALID_PARAMETER);
    SetLastError(12345);
    answer("psapi-ex-null-needed", K32EnumProcessModulesEx(self, mods2_, sizeof mods2_, 0, LIST_MODULES_DEFAULT), 0,
           ERROR_NOACCESS);
    SetLastError(12345);
    answer("psapi-ex-bad-handle", K32EnumProcessModulesEx((HANDLE)(ULONG_PTR)0x1230, mods2_, sizeof mods2_, &need2, 0),
           0, ERROR_INVALID_HANDLE);

    DWORD n = GetModuleFileNameA(0, name_, MAX_PATH);
    SetLastError(12345);
    DWORD m = K32GetModuleFileNameExA(self, 0, name2_, MAX_PATH);
    answer("psapi-name-ex-exe", m, n, 12345);
    verify("psapi-name-ex-exe-same-text", same(name_, name2_));
    for (DWORD i = 0; i < 8; i++)
        name2_[i] = 'z';
    SetLastError(12345);
    answer("psapi-name-ex-5-units", K32GetModuleFileNameExA(self, 0, name2_, 5), 4, 12345);
    verify("psapi-name-ex-5-units-nul", name2_[4] == 0 && name2_[5] == 'z' && name2_[0] == name_[0]);
    SetLastError(12345);
    answer("psapi-name-ex-0-units", K32GetModuleFileNameExA(self, 0, name2_, 0), 0, ERROR_INSUFFICIENT_BUFFER);
    SetLastError(12345);
    answer("psapi-name-ex-bad-module", K32GetModuleFileNameExA(self, (HMODULE)(ULONG_PTR)0x1230000, name2_, MAX_PATH),
           0, ERROR_INVALID_HANDLE);
}

// ------------------------------------------------------------ handles

static void handles(void) {
    DWORD a = 0, b = 0, c = 0;
    SetLastError(12345);
    answer("handles-count", GetProcessHandleCount(GetCurrentProcess(), &a), 1, 12345);
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    GetProcessHandleCount(GetCurrentProcess(), &b);
    CloseHandle(e);
    GetProcessHandleCount(GetCurrentProcess(), &c);
    verify("handles-count-positive", a > 0);
    verify("handles-event-adds-1", b == a + 1);
    verify("handles-close-removes-1", c == b - 1);
    SetLastError(12345);
    answer("handles-bad-handle", GetProcessHandleCount((HANDLE)(ULONG_PTR)0x1230, &a), 0, ERROR_INVALID_HANDLE);
    SetLastError(12345);
    answer("handles-thread-handle", GetProcessHandleCount(GetCurrentThread(), &a), 0, ERROR_INVALID_HANDLE);
}

// ------------------------------------------------------------ package

static unsigned char pkg_[256];

static void package(void) {
    typedef LONG(WINAPI * id_fn)(UINT32 *, BYTE *);
    typedef LONG(WINAPI * name_fn)(UINT32 *, PWSTR);
    typedef LONG(WINAPI * proc_fn)(HANDLE, UINT32 *, PWSTR);
    id_fn id = (id_fn)(void *)k32("GetCurrentPackageId");
    name_fn full = (name_fn)(void *)k32("GetCurrentPackageFullName");
    name_fn family = (name_fn)(void *)k32("GetCurrentPackageFamilyName");
    name_fn aumid = (name_fn)(void *)k32("GetCurrentApplicationUserModelId");
    proc_fn pfamily = (proc_fn)(void *)k32("GetPackageFamilyName");
    verify("package-exports", id && full && family && aumid && pfamily);
    if (!id || !full || !family || !aumid || !pfamily)
        return;
    UINT32 len = 0;
    SetLastError(12345);
    answer("package-id-len-0", (ULONG)id(&len, 0), APPMODEL_ERROR_NO_PACKAGE, 12345);
    verify("package-id-len-0-after", len == 0);
    len = sizeof pkg_;
    SetLastError(12345);
    answer("package-id-buffer", (ULONG)id(&len, pkg_), APPMODEL_ERROR_NO_PACKAGE, 12345);
    verify("package-id-buffer-len-unchanged", len == sizeof pkg_);
    SetLastError(12345);
    answer("package-id-null-len", (ULONG)id(0, 0), ERROR_INVALID_PARAMETER, 12345);
    len = 0;
    SetLastError(12345);
    answer("package-full-name-len-0", (ULONG)full(&len, 0), APPMODEL_ERROR_NO_PACKAGE, 12345);
    len = 0;
    SetLastError(12345);
    answer("package-family-name-len-0", (ULONG)family(&len, 0), APPMODEL_ERROR_NO_PACKAGE, 12345);
    len = 0;
    SetLastError(12345);
    answer("package-aumid-len-0", (ULONG)aumid(&len, 0), APPMODEL_ERROR_NO_APPLICATION, 12345);
    len = 0;
    SetLastError(12345);
    answer("package-process-family-name-len-0", (ULONG)pfamily(GetCurrentProcess(), &len, 0), APPMODEL_ERROR_NO_PACKAGE,
           12345);
}

// ------------------------------------------------------------ reg

static char val_[256];

static void reg(void) {
    typedef LONG(WINAPI * open_fn)(HKEY, LPCSTR, DWORD, REGSAM, PHKEY);
    typedef LONG(WINAPI * query_fn)(HKEY, LPCSTR, LPDWORD, LPDWORD, LPBYTE, LPDWORD);
    typedef LONG(WINAPI * close_fn)(HKEY);
    open_fn o = (open_fn)(void *)k32("RegOpenKeyExA");
    query_fn q = (query_fn)(void *)k32("RegQueryValueExA");
    close_fn c = (close_fn)(void *)k32("RegCloseKey");
    HMODULE adv = GetModuleHandleA("advapi32.dll");
    verify("reg-exports", o && q && c && k32("RegSetValueExW") && k32("RegGetValueW"));
    if (!o || !q || !c)
        return;
    verify("reg-own-entries", (FARPROC)o != GetProcAddress(adv, "RegOpenKeyExA") &&
                                  (FARPROC)o != GetProcAddress(kb_, "RegOpenKeyExA") &&
                                  (FARPROC)c != GetProcAddress(adv, "RegCloseKey"));
    HKEY k = 0;
    SetLastError(12345);
    answer("reg-open", (ULONG)o(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", 0, KEY_READ, &k),
           0, 12345);
    DWORD type = 0, cb = 0;
    SetLastError(12345);
    answer("reg-query-size", (ULONG)q(k, "CurrentBuildNumber", 0, &type, 0, &cb), 0, 12345);
    verify("reg-query-type-sz", type == REG_SZ);
    DWORD need = cb;
    cb = 1;
    SetLastError(12345);
    answer("reg-query-short", (ULONG)q(k, "CurrentBuildNumber", 0, &type, (BYTE *)val_, &cb), ERROR_MORE_DATA, 12345);
    verify("reg-query-short-cb-is-need", cb == need);
    cb = sizeof val_;
    SetLastError(12345);
    answer("reg-query", (ULONG)q(k, "CurrentBuildNumber", 0, &type, (BYTE *)val_, &cb), 0, 12345);
    OSVERSIONINFOW v;
    v.dwOSVersionInfoSize = sizeof v;
    typedef LONG(NTAPI * rgv_fn)(OSVERSIONINFOW *);
    rgv_fn rgv = (rgv_fn)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlGetVersion");
    DWORD bn = 0;
    if (rgv && !rgv(&v))
        for (DWORD i = 0; i < cb && val_[i] >= '0' && val_[i] <= '9'; i++)
            bn = bn * 10 + (DWORD)(val_[i] - '0');
    verify("reg-query-is-build-number", rgv && bn == v.dwBuildNumber && cb == need && val_[cb - 1] == 0);
    cb = sizeof val_;
    SetLastError(12345);
    answer("reg-query-missing", (ULONG)q(k, "NoSuchValueMinwineCheck", 0, &type, (BYTE *)val_, &cb),
           ERROR_FILE_NOT_FOUND, 12345);
    SetLastError(12345);
    answer("reg-close", (ULONG)c(k), 0, 12345);
    SetLastError(12345);
    answer("reg-open-missing", (ULONG)o(HKEY_LOCAL_MACHINE, "SOFTWARE\\NoSuchKeyMinwineCheck", 0, KEY_READ, &k),
           ERROR_FILE_NOT_FOUND, 12345);
    SetLastError(12345);
    answer("reg-close-after-failed-open", (ULONG)c(k), ERROR_INVALID_HANDLE, 12345);
    SetLastError(12345);
    answer("reg-open-bad-root", (ULONG)o((HKEY)(ULONG_PTR)0x1234, "SOFTWARE", 0, KEY_READ, &k), ERROR_INVALID_HANDLE,
           12345);
    SetLastError(12345);
    answer("reg-close-predefined", (ULONG)c(HKEY_LOCAL_MACHINE), 0, 12345);
}

void entry(void) {
    k32_ = GetModuleHandleA("kernel32.dll");
    kb_ = GetModuleHandleA("kernelbase.dll");
    LoadLibraryA("advapi32.dll");
    glpi();
    flush();
    toolhelp();
    perf();
    numa();
    psapi();
    handles();
    package();
    reg();
    out("failures ");
    dec(failures);
    out("\n");
    ExitProcess(failures);
}
