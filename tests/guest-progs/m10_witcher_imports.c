// level: crt
// cflags: -fms-extensions
// link: advapi32 dbghelp hid xinput9_1_0 powrprof avrt cfgmgr32 user32 shell32 wininet ole32
//
// M10 Witcher 3 (D769 to D786): what The Witcher 3's DX12 build and its
// middleware import that minwine gained, each through its documented
// contract, and the values the decisions call inferred printed as "observe"
// lines for the native run (.github/workflows/m10-witcher-windows.yml) to
// settle. Statically importing hid, xinput9_1_0, powrprof, avrt and
// cfgmgr32 is itself D770's check: the loader refused those imports
// before.
//
//   check I-knowndlls a copy of sensapi.dll beside this program named
//                     normaliz.dll is not the one LoadLibraryW loads (a
//                     KnownDLL comes from System32, D769); the same copy
//                     under another name is; the KnownDLLs key lists the
//                     loader's names (D778), each value's data the file
//                     name as Windows spells it (D781); its values are
//                     observed
//   check I-dll       hid's GUID (Learn), HidP_GetCaps on preparsed data
//                     that is not a collection's (Learn's status), the
//                     XInput 9.1.0 state call's documented results, the
//                     AvSetMm* association calls, the empty device ID list
//                     size; D778, from native run 48516471360: HidD_ on a
//                     file is ERROR_INVALID_PARAMETER, ProcessorInformation
//                     succeeds and 4 bytes are too small, the eight MMCSS
//                     task keys, the root device node is found,
//                     CM_MapCrToWin32Err is Windows' table; D781, from
//                     native run 48535403403: a processor's CurrentMhz is
//                     its MaxMhz, the Games task holds Windows' seven
//                     values; the power values' relations, the root's
//                     devinst and property are observed
//   check I-etw       EventRegister gives a handle, EventWrite on it
//                     succeeds, EventEnabled is FALSE with no session,
//                     EventUnregister succeeds; a stale handle is observed
//   check I-psapi     K32EnumProcesses lists this process; the module list
//                     starts with this program and holds kernel32; the base
//                     name, file name and MODULEINFO of this program and
//                     kernel32; the memory counters' sizes; ReadProcessMemory
//                     of this process's memory (Learn); D778: a cut ANSI base
//                     name returns the buffer's size, unreadable memory is
//                     ERROR_PARTIAL_COPY with 0 bytes
//   check I-dbghelp   SymSetOptions/SymGetOptions, SymInitialize,
//                     SymGetModuleBase64 and SymFunctionTableAccess64 of
//                     this program's code, StackWalk64 from
//                     RtlCaptureContext reaching main's caller, SymFromAddr
//                     naming an export, EnumerateLoadedModules64 against the
//                     module list, SymCleanup; the default options are
//                     SYMOPT_UNDNAME (D778); the line and stale-handle
//                     answers are observed
//   check I-msvcp     msvcp140's in-situ mutex and condition variable: a
//                     try-lock owned, a timed wait for a past time timing
//                     out with the mutex still owned; _Query_perf_frequency
//                     is QueryPerformanceFrequency's; _Xtime_get_ticks is
//                     the time since 1970 in 100 ns
//   check I-typeinfo  vcruntime140's __std_type_info_compare and _hash on
//                     equal and different decorated names; the hash is
//                     observed
//   check I-wfsopen   _wfsopen with _SH_DENYWR: a second open for writing
//                     fails, one for reading succeeds
//   check I-shcd      SHCreateDirectoryExW (D776) creates a directory and
//                     its missing parents, answers an existing one with
//                     ERROR_ALREADY_EXISTS or ERROR_FILE_EXISTS, a relative
//                     path with ERROR_BAD_PATHNAME and a 300-character one
//                     with ERROR_FILENAME_EXCED_RANGE (Learn); D781: a
//                     success's last error 0, an existing directory 183,
//                     forward slashes ERROR_PATH_NOT_FOUND with nothing
//                     made; a NULL path is observed
//   check I-user32    D775: DisableProcessWindowsGhosting returns (its last
//                     error is observed); GetKeyboardLayoutNameA is W's
//                     KLID as bytes; RegisterDeviceNotificationW for a
//                     window with witcher3.exe's filter (every interface
//                     class) gives a handle UnregisterDeviceNotification
//                     takes once; D781: a bad window, flags 8, a handle
//                     filter with every class and a 12-byte interface
//                     filter give a handle, a volume filter
//                     ERROR_INVALID_DATA, GetKeyboardLayoutNameA(NULL)
//                     faults; the second unregister, the other NULL
//                     arguments are observed
//   check I-cpu       D777: GetLogicalProcessorInformationEx's size query
//                     (ERROR_INSUFFICIENT_BUFFER, Learn), its records' sizes
//                     per relationship, cores, packages and caches inside
//                     the group's mask, cores disjoint and covering it, SMT
//                     flags by count, a package's class 0, the processor
//                     count GetSystemInfo and GetActiveProcessorCount give;
//                     GetSystemCpuSetInformation's sets one per processor
//                     and its core indices matching the core records;
//                     SetThreadSelectedCpuSets with every id, and
//                     SetThreadInformation(ThreadPowerThrottling) with
//                     execution speed; D781: RelationAll's relationships
//                     in Windows' order, caches level first, relationship 8
//                     ERROR_GEN_FAILURE, CPU set id 0 ERROR_CPU_SET_INVALID,
//                     a bad throttling version and 8 bytes
//                     ERROR_INVALID_PARAMETER; relations only (the runner's
//                     layout is never printed) for whether each
//                     relationship's records are contiguous, a NUMA
//                     record's group count, the CPU set ids and indices
//   check I-sspi      D779: secur32 loaded by name as libcurl loads it gives
//                     W and A tables; an unknown package is
//                     SEC_E_SECPKG_NOT_FOUND from QuerySecurityPackageInfoW
//                     and AcquireCredentialsHandleW (Learn); D784: both
//                     tables are version 1; D786: each table's NULL slots
//                     are Windows' (5, 23, 27 to 31); whether packages are
//                     enumerated and Schannel's answer are observed
//   check I-wininet   D780: InternetGetConnectedState writes its flags, a
//                     LAN or modem flag when it answers TRUE, the same answer
//                     twice; D786: INTERNET_RAS_INSTALLED with it; the
//                     answer and flags are observed
//   check I-com       D780: CoInitializeSecurity succeeds once in the
//                     process and is RPC_E_TOO_LATE after (Learn); D784: on
//                     a thread with no apartment CO_E_NOTINITIALIZED
//   check I-locale    D780: GetUserDefaultLocaleName's name, its
//                     LocaleNameToLCID and LCIDToLocaleName of
//                     GetUserDefaultLCID agree; the size query, the
//                     invariant name and an unknown name (Learn); D784: a
//                     small buffer ERROR_CANNOT_COPY; D786:
//                     GetSystemDefaultLocaleName's small buffer
//                     ERROR_INSUFFICIENT_BUFFER; an unknown name's LCID and
//                     error and NULL are observed
//   check I-split     D780: _splitpath_s and _wsplitpath_s components,
//                     a buffer too small ERANGE with every buffer cleared, a
//                     size with no buffer and a NULL path EINVAL (Learn)
//   check I-dupenv    D780: _dupenv_s and _wdupenv_s copy a value found
//                     without case, absent is NULL, 0 and success, a NULL
//                     buffer EINVAL; _wgetenv_s's count and ERANGE (Learn);
//                     _dupenv_s's element count is observed
//   check I-mem       D780: GetPhysicallyInstalledSystemMemory is at least
//                     GlobalMemoryStatusEx's ullTotalPhys, NULL is
//                     ERROR_INVALID_PARAMETER (Learn); whether it is whole
//                     MiB or GiB and within 1 GiB of ullTotalPhys observed
//   check I-dump      D782: MiniDumpWriteDump of this process with an
//                     exception record writes a dump whose exception stream
//                     has the thread, code, parameter and context, whose
//                     thread list has this thread with its stack and whose
//                     module list has this program; with no exception
//                     information no exception stream (Learn); GetUserNameW
//                     and A count the NUL, a small buffer
//                     ERROR_INSUFFICIENT_BUFFER with the count needed
//                     (Learn), the name USERNAME's; D786: a misc information
//                     stream with this process's id; the stream types are
//                     observed
//   check I-fls       D783: 1100 threads each set an FLS value and end, the
//                     exe's TLS callback setting it NULL at
//                     DLL_THREAD_DETACH as a static CRT does: every thread's
//                     set succeeds, every callback runs, every detach's set
//                     succeeds; whether the callback ran before the detach
//                     is observed
//
// The NULL arguments come last, each under SEH (D781): an access violation
// is printed and the program goes on. D784: GetLogicalProcessorInformationEx
// with a NULL length is ERROR_INVALID_PARAMETER and RegisterDeviceNotificationW
// with a NULL filter NULL and ERROR_INVALID_PARAMETER (native run
// 48553838401).
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. NTSTATUS values print as their names, or an unknown one
// as its fields (statusname.h).
#define INITGUID
#define _WIN32_WINNT 0x0A00
#define PSAPI_VERSION 2
#include <errno.h>
#include <share.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <avrt.h>
#include <dbt.h>
#include <shlobj.h>
#include <cfgmgr32.h>
#include <dbghelp.h>
#include <evntprov.h>
#define SECURITY_WIN32
#include <hidsdi.h>
#include <schannel.h>
#include <sspi.h>
#include <wininet.h>
#include <powrprof.h>
#include <psapi.h>
#include <xinput.h>

#include "statusname.h"

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

// The directory this program is in, with a trailing backslash.
static void own_dir(wchar_t *out, DWORD n) {
    DWORD len = GetModuleFileNameW(NULL, out, n);
    while (len > 0 && out[len - 1] != L'\\')
        len--;
    out[len] = 0;
}

// A key of HKLM's values, name, type and string data, as "observe" lines.
static void observe_values(const char *what, const wchar_t *path) {
    HKEY k;
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &k);
    if (r != ERROR_SUCCESS) {
        printf("observe %s: the key does not open (%ld)\n", what, r);
        return;
    }
    for (DWORD i = 0;; i++) {
        wchar_t name[256];
        BYTE data[512];
        DWORD len = 256, type = 0, size = sizeof data - 2;
        r = RegEnumValueW(k, i, name, &len, NULL, &type, data, &size);
        if (r != ERROR_SUCCESS)
            break;
        data[size] = data[size + 1] = 0;
        if (type == REG_SZ || type == REG_EXPAND_SZ)
            printf("observe %s: %ls %lu \"%ls\"\n", what, name, type, (wchar_t *)data);
        else if (type == REG_DWORD && size == 4)
            printf("observe %s: %ls %lu 0x%lx\n", what, name, type, *(DWORD *)data);
        else
            printf("observe %s: %ls %lu (%lu bytes)\n", what, name, type, size);
    }
    RegCloseKey(k);
}

// An HRESULT by name when it is one these probes meet, else by its
// facility and code (the no-display check refuses absolute hex values).
static const char *hr_name(HRESULT h, char *buf, size_t n) {
    switch ((unsigned long)h) {
    case 0:
        return "S_OK";
    case 0x80090305UL:
        return "SEC_E_SECPKG_NOT_FOUND";
    case 0x80090301UL:
        return "SEC_E_INVALID_HANDLE";
    case 0x800401F0UL:
        return "CO_E_NOTINITIALIZED";
    case 0x80010119UL:
        return "RPC_E_TOO_LATE";
    case 0x80070057UL:
        return "E_INVALIDARG";
    }
    snprintf(buf, n, "HRESULT severity %lu facility %lu code %lu", ((unsigned long)h >> 31) & 1,
             ((unsigned long)h >> 16) & 0x7ff, (unsigned long)h & 0xffff);
    return buf;
}

// ----------------------------------------------------------- KnownDLLs

// Load `name`, a copy of sensapi.dll beside this program; whether the
// module loaded is that copy.
static int loads_copy(const wchar_t *name, const wchar_t *dir, int *loaded) {
    wchar_t src[MAX_PATH], dst[MAX_PATH], got[MAX_PATH];
    GetSystemDirectoryW(src, MAX_PATH);
    wcscat(src, L"\\sensapi.dll");
    swprintf(dst, MAX_PATH, L"%ls%ls", dir, name);
    *loaded = 0;
    if (!CopyFileW(src, dst, FALSE)) {
        FAIL("I-knowndlls: copying sensapi.dll to %ls: %lu", name, GetLastError());
        return -1;
    }
    HMODULE m = LoadLibraryW(name);
    int copy = 0;
    if (m) {
        *loaded = 1;
        GetModuleFileNameW(m, got, MAX_PATH);
        copy = _wcsicmp(got, dst) == 0;
        printf("observe I-knowndlls: LoadLibraryW(%ls) loaded %ls\n", name, got);
        FreeLibrary(m);
    } else {
        printf("observe I-knowndlls: LoadLibraryW(%ls) failed %lu\n", name, GetLastError());
    }
    DeleteFileW(dst);
    return copy;
}

static void knowndlls(void) {
    wchar_t dir[MAX_PATH];
    own_dir(dir, MAX_PATH);
    int known_loaded, other_loaded;
    int known = loads_copy(L"normaliz.dll", dir, &known_loaded);
    int other = loads_copy(L"m10wk_probe.dll", dir, &other_loaded);
    if (known != 0 || other != 1 || !other_loaded)
        FAIL("I-knowndlls: normaliz.dll copy loaded %d; another name's copy loaded %d", known, other);
    else
        printf("check I-knowndlls: normaliz.dll beside the program is not loaded; the same file under another name "
               "is\n");
    // The key's values (D778): the names the loader treats as KnownDLLs,
    // each the DLL's file name.
    static const wchar_t *const known_names[] = {
        L"*kernel32", L"advapi32", L"clbcatq",  L"combase", L"COMDLG32", L"coml2",    L"DifxApi",  L"gdi32",
        L"gdiplus",   L"IMAGEHLP", L"IMM32",    L"MSCTF",   L"MSVCRT",   L"NORMALIZ", L"NSI",      L"ole32",
        L"OLEAUT32",  L"PSAPI",    L"rpcrt4",   L"sechost", L"Setupapi", L"SHCORE",   L"SHELL32",  L"SHLWAPI",
        L"user32",    L"WLDAP32",  L"WS2_32"};
    HKEY k;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\Session Manager\\KnownDLLs", 0,
                      KEY_READ, &k) != ERROR_SUCCESS) {
        FAIL("I-knowndlls: the KnownDLLs key does not open");
        return;
    }
    // Each value's data as Windows spells it (native run 48535403403, D781).
    static const wchar_t *const known_files[] = {
        L"kernel32.dll", L"advapi32.dll", L"clbcatq.dll",  L"combase.dll",  L"COMDLG32.dll", L"coml2.dll",
        L"difxapi.dll",  L"gdi32.dll",    L"gdiplus.dll",  L"IMAGEHLP.dll", L"IMM32.dll",    L"MSCTF.dll",
        L"MSVCRT.dll",   L"NORMALIZ.dll", L"NSI.dll",      L"ole32.dll",    L"OLEAUT32.dll", L"PSAPI.DLL",
        L"rpcrt4.dll",   L"sechost.dll",  L"Setupapi.dll", L"SHCORE.dll",   L"SHELL32.dll",  L"SHLWAPI.dll",
        L"user32.dll",   L"WLDAP32.dll",  L"WS2_32.dll"};
    int listed = 0;
    for (size_t i = 0; i < sizeof known_names / sizeof *known_names; i++) {
        wchar_t data[64];
        DWORD type = 0, size = sizeof data - sizeof *data;
        memset(data, 0, sizeof data);
        if (RegQueryValueExW(k, known_names[i], NULL, &type, (BYTE *)data, &size) == ERROR_SUCCESS &&
            type == REG_SZ && wcscmp(data, known_files[i]) == 0)
            listed++;
        else
            FAIL("I-knowndlls: %ls is not REG_SZ \"%ls\" (type %lu, \"%ls\")", known_names[i], known_files[i], type,
                 data);
    }
    RegCloseKey(k);
    if (listed == (int)(sizeof known_names / sizeof *known_names))
        printf("check I-knowndlls: the key lists the loader's KnownDLLs, each file named as Windows spells it\n");
    observe_values("I-knowndlls key", L"SYSTEM\\CurrentControlSet\\Control\\Session Manager\\KnownDLLs");
}

// ----------------------------------------------------------- the new DLLs

// PROCESSOR_POWER_INFORMATION (Learn, CallNtPowerInformation): no header
// of mingw's declares it.
typedef struct {
    ULONG Number, MaxMhz, CurrentMhz, MhzLimit, MaxIdleState, CurrentIdleState;
} POWER_PER_PROCESSOR;

DEFINE_GUID(HID_INTERFACE, 0x4D1E55B2, 0xF16F, 0x11CF, 0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30);

static void new_dlls(void) {
    int before = failures;
    // hid
    GUID g;
    memset(&g, 0, sizeof g);
    HidD_GetHidGuid(&g);
    if (memcmp(&g, &HID_INTERFACE, sizeof g) != 0)
        FAIL("I-dll: HidD_GetHidGuid");
    static uint64_t zero[64];
    HIDP_CAPS caps;
    NTSTATUS hc = HidP_GetCaps((PHIDP_PREPARSED_DATA)zero, &caps);
    if (hc != HIDP_STATUS_INVALID_PREPARSED_DATA)
        FAIL("I-dll: HidP_GetCaps on zeroes %s", nt_status_name(hc));
    wchar_t self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    HANDLE f = CreateFileW(self, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    HIDD_ATTRIBUTES attr = {sizeof attr};
    SetLastError(0);
    BOOLEAN ha = HidD_GetAttributes(f, &attr);
    DWORD hae = GetLastError();
    PHIDP_PREPARSED_DATA pp = NULL;
    SetLastError(0);
    BOOLEAN hp = HidD_GetPreparsedData(f, &pp);
    DWORD hpe = GetLastError();
    CloseHandle(f);
    if (ha || hae != ERROR_INVALID_PARAMETER || hp || hpe != ERROR_INVALID_PARAMETER)
        FAIL("I-dll: a file's HidD_GetAttributes %d error %lu, HidD_GetPreparsedData %d error %lu", ha, hae, hp, hpe);

    // xinput9_1_0
    XINPUT_STATE st;
    DWORD xs = XInputGetState(0, &st);
    DWORD xbad = XInputGetState(XUSER_MAX_COUNT, &st);
    if ((xs != ERROR_SUCCESS && xs != ERROR_DEVICE_NOT_CONNECTED) || xbad != ERROR_BAD_ARGUMENTS)
        FAIL("I-dll: XInputGetState user 0 %lu, user 4 %lu", xs, xbad);
    printf("observe I-dll: XInputGetState user 0 %lu\n", xs);

    // powrprof: the status only, never the values (no VM values).
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    static unsigned char power[64 * 24 * 4];
    ULONG plen = si.dwNumberOfProcessors * 24;
    if (plen > sizeof power)
        plen = sizeof power;
    NTSTATUS ps = CallNtPowerInformation(ProcessorInformation, NULL, 0, power, plen);
    NTSTATUS ps_short = CallNtPowerInformation(ProcessorInformation, NULL, 0, power, 4);
    if (ps != 0 || ps_short != (NTSTATUS)0xC0000023)
        FAIL("I-dll: CallNtPowerInformation(ProcessorInformation) %s, with 4 bytes %s", nt_status_name(ps),
             nt_status_name(ps_short));
    else {
        // Relations between the values only (D778): never the values.
        POWER_PER_PROCESSOR *pi = (POWER_PER_PROCESSOR *)power;
        ULONG n = plen / sizeof *pi;
        int numbered = 1, cur_le_limit = 1, limit_eq_max = 1, cur_eq_max = 1, idle_le = 1, same_max = 1, nonzero = 1;
        for (ULONG i = 0; i < n; i++) {
            numbered &= pi[i].Number == i;
            cur_le_limit &= pi[i].CurrentMhz <= pi[i].MhzLimit;
            limit_eq_max &= pi[i].MhzLimit == pi[i].MaxMhz;
            cur_eq_max &= pi[i].CurrentMhz == pi[i].MaxMhz;
            idle_le &= pi[i].CurrentIdleState <= pi[i].MaxIdleState;
            same_max &= pi[i].MaxMhz == pi[0].MaxMhz;
            nonzero &= pi[i].MaxMhz != 0;
        }
        printf("observe I-dll: power: Number is the index %d; CurrentMhz <= MhzLimit %d; MhzLimit == MaxMhz %d; "
               "CurrentMhz == MaxMhz %d; CurrentIdleState <= MaxIdleState %d; one MaxMhz %d; MaxMhz nonzero %d\n",
               numbered, cur_le_limit, limit_eq_max, cur_eq_max, idle_le, same_max, nonzero);
        // Windows: CurrentMhz == MaxMhz on every processor (run 48535403403, D781).
        if (!numbered || !cur_eq_max)
            FAIL("I-dll: PROCESSOR_POWER_INFORMATION: Number the index %d, CurrentMhz == MaxMhz %d", numbered,
                 cur_eq_max);
        else
            printf("check I-dll: PROCESSOR_POWER_INFORMATION's Number is the index, its CurrentMhz its MaxMhz\n");
    }

    // avrt
    DWORD index = 0;
    HANDLE av = AvSetMmThreadCharacteristicsW(L"Games", &index);
    if (!av || index == 0) {
        FAIL("I-dll: AvSetMmThreadCharacteristicsW(Games) %p index %lu error %lu", av, index, GetLastError());
    } else {
        BOOL hi = AvSetMmThreadPriority(av, AVRT_PRIORITY_HIGH);
        SetLastError(0);
        BOOL bad = AvSetMmThreadPriority(av, (AVRT_PRIORITY)5);
        DWORD bade = GetLastError();
        BOOL rev = AvRevertMmThreadCharacteristics(av);
        if (!hi || !rev)
            FAIL("I-dll: AvSetMmThreadPriority %d, AvRevertMmThreadCharacteristics %d", hi, rev);
        printf("observe I-dll: AvSetMmThreadPriority(5) %d error %lu\n", bad, bade);
    }
    DWORD index2 = 0;
    SetLastError(0);
    HANDLE av2 = AvSetMmThreadCharacteristicsA("No Such Task", &index2);
    printf("observe I-dll: AvSetMmThreadCharacteristicsA(No Such Task) %s error %lu\n", av2 ? "a handle" : "NULL",
           GetLastError());
    if (av2)
        AvRevertMmThreadCharacteristics(av2);
    static const wchar_t *const tasks[] = {L"Audio",    L"Capture",   L"DisplayPostProcessing", L"Distribution",
                                           L"Games",    L"Playback",  L"Pro Audio",             L"Window Manager"};
    for (int i = 0; i < 8; i++) {
        wchar_t path[200];
        HKEY k;
        swprintf(path, 200, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile\\Tasks\\%ls",
                 tasks[i]);
        LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &k);
        if (r != ERROR_SUCCESS)
            FAIL("I-dll: MMCSS task key %ls: %ld", tasks[i], r);
        else
            RegCloseKey(k);
    }
    observe_values("I-dll mmcss Games",
                   L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile\\Tasks\\Games");
    // The Games task's values, Windows' defaults (run 48535403403, D781).
    static const struct {
        const wchar_t *name;
        DWORD type, dword;
        const wchar_t *sz;
    } games[] = {{L"Affinity", REG_DWORD, 0, NULL},          {L"Background Only", REG_SZ, 0, L"False"},
                 {L"Clock Rate", REG_DWORD, 10000, NULL},    {L"GPU Priority", REG_DWORD, 8, NULL},
                 {L"Priority", REG_DWORD, 2, NULL},          {L"Scheduling Category", REG_SZ, 0, L"Medium"},
                 {L"SFIO Priority", REG_SZ, 0, L"Normal"}};
    int games_ok = 0;
    for (size_t i = 0; i < sizeof games / sizeof *games; i++) {
        BYTE data[64] = {0};
        DWORD type = 0, size = sizeof data - 2;
        LONG r = RegGetValueW(HKEY_LOCAL_MACHINE,
                              L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile\\Tasks\\Games",
                              games[i].name, RRF_RT_ANY | RRF_NOEXPAND, &type, data, &size);
        int ok = r == ERROR_SUCCESS && type == games[i].type &&
                 (type == REG_DWORD ? size == 4 && *(DWORD *)data == games[i].dword
                                    : wcscmp((wchar_t *)data, games[i].sz) == 0);
        if (ok)
            games_ok++;
        else
            FAIL("I-dll: MMCSS Games %ls: %ld, type %lu", games[i].name, r, type);
    }
    if (games_ok == (int)(sizeof games / sizeof *games))
        printf("check I-dll: the MMCSS Games task holds Windows' seven values\n");

    // cfgmgr32
    ULONG len = 0;
    CONFIGRET cs = CM_Get_Device_ID_List_SizeW(&len, NULL, CM_GETIDLIST_FILTER_NONE);
    if (cs != CR_SUCCESS || len < 1)
        FAIL("I-dll: CM_Get_Device_ID_List_SizeW %lu, length %lu", cs, len);
    DEVINST root = 0;
    CONFIGRET cl = CM_Locate_DevNodeW(&root, NULL, CM_LOCATE_DEVNODE_NORMAL);
    DEVPROPTYPE type;
    ULONG psize = sizeof zero;
    static const DEVPROPKEY key = {{0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}}, 2};
    CONFIGRET cp = CM_Get_DevNode_PropertyW(0, &key, &type, (PBYTE)zero, &psize, 0);
    if (cl != CR_SUCCESS || !root || cp != CR_INVALID_DEVNODE)
        FAIL("I-dll: CM_Locate_DevNodeW(root) %lu devinst %lu; CM_Get_DevNode_PropertyW(devinst 0) %lu", cl, root, cp);
    DEVINST root2 = 0;
    CONFIGRET cl2 = CM_Locate_DevNodeW(&root2, (DEVINSTID_W)L"HTREE\\ROOT\\0", CM_LOCATE_DEVNODE_NORMAL);
    psize = sizeof zero;
    CONFIGRET cpr = CM_Get_DevNode_PropertyW(root, &key, &type, (PBYTE)zero, &psize, 0);
    printf("observe I-dll: the root's devinst %lu; HTREE\\ROOT\\0 %lu, the same %d; its DEVPKEY_Device_DeviceDesc %lu\n",
           root, cl2, root2 == root, cpr);
    // Windows' table (native run 48516471360): the codes not listed give
    // the default.
    static const struct {
        CONFIGRET cr;
        DWORD err;
    } table[] = {{0x00, 0},    {0x02, 8},   {0x03, 1784}, {0x04, 1004}, {0x05, 13},   {0x0d, 1168}, {0x10, 183},
                 {0x1a, 122},  {0x1c, 6},   {0x1d, 1015}, {0x1e, 13},   {0x25, 1168}, {0x2e, 2},    {0x2f, 13},
                 {0x30, 1062}, {0x31, 1062}, {0x32, 1062}, {0x33, 5},   {0x34, 120},  {0x35, 13},   {0x37, 1168},
                 {0x38, 13}};
    int mapped = 1;
    for (CONFIGRET cr = 0; cr <= 0x3B; cr++) {
        DWORD want = 0xDEAD;
        for (size_t i = 0; i < sizeof table / sizeof *table; i++)
            if (table[i].cr == cr)
                want = table[i].err;
        DWORD got = CM_MapCrToWin32Err(cr, 0xDEAD);
        if (got != want) {
            FAIL("I-dll: CM_MapCrToWin32Err(0x%02lx) %lu, Windows %lu", cr, got, want);
            mapped = 0;
        }
    }
    if (mapped)
        printf("check I-dll: CM_MapCrToWin32Err is Windows' table from 0x00 to 0x3b\n");
    if (failures == before)
        printf("check I-dll: hid, xinput9_1_0, powrprof, avrt and cfgmgr32 loaded and answered\n");
}

// ----------------------------------------------------------- ETW

DEFINE_GUID(PROVIDER, 0x6d77696e, 0x6574, 0x7700, 0x8a, 0x11, 0x4b, 0x7c, 0x30, 0x52, 0x9e, 0x01);

static void etw(void) {
    REGHANDLE h = 0;
    ULONG r = EventRegister(&PROVIDER, NULL, NULL, &h);
    if (r != ERROR_SUCCESS || h == 0) {
        FAIL("I-etw: EventRegister %lu", r);
        return;
    }
    EVENT_DESCRIPTOR d;
    memset(&d, 0, sizeof d);
    d.Id = 1;
    d.Level = 4;
    ULONG w = EventWrite(h, &d, 0, NULL);
    BOOLEAN on = EventEnabled(h, &d);
    BOOLEAN pon = EventProviderEnabled(h, 4, 0);
    ULONG u = EventUnregister(h);
    ULONG u2 = EventUnregister(h);
    ULONG w2 = EventWrite(h, &d, 0, NULL);
    printf("observe I-etw: a stale handle's EventUnregister %lu, EventWrite %lu\n", u2, w2);
    if (w != ERROR_SUCCESS || on || pon || u != ERROR_SUCCESS)
        FAIL("I-etw: EventWrite %lu, EventEnabled %d, EventProviderEnabled %d, EventUnregister %lu", w, on, pon, u);
    else
        printf("check I-etw: a provider with no session registers, writes, is not enabled and unregisters\n");
}

// ----------------------------------------------------------- psapi

static void psapi(void) {
    int before = failures;
    DWORD ids[4096], needed = 0;
    if (!EnumProcesses(ids, sizeof ids, &needed) || needed % 4 != 0) {
        FAIL("I-psapi: EnumProcesses %lu", GetLastError());
    } else {
        int found = 0;
        for (DWORD i = 0; i < needed / 4; i++)
            found |= ids[i] == GetCurrentProcessId();
        if (!found)
            FAIL("I-psapi: this process is not listed");
    }
    HMODULE exe = GetModuleHandleW(NULL), k32 = GetModuleHandleW(L"kernel32.dll");
    HMODULE mods[1024];
    DWORD mneeded = 0;
    if (!EnumProcessModules(GetCurrentProcess(), mods, sizeof mods, &mneeded) || mneeded % 8 != 0 || mneeded < 16) {
        FAIL("I-psapi: EnumProcessModules %lu", GetLastError());
    } else {
        int found = 0;
        for (DWORD i = 0; i < mneeded / 8 && i < 1024; i++)
            found |= mods[i] == k32;
        printf("observe I-psapi: the first module is %s\n", mods[0] == exe ? "the program" : "another module");
        if (mods[0] != exe || !found)
            FAIL("I-psapi: the first module %p (the program %p), kernel32 listed %d", mods[0], exe, found);
        DWORD small = 0;
        if (!EnumProcessModules(GetCurrentProcess(), mods, 8, &small) || small != mneeded)
            FAIL("I-psapi: a one-entry EnumProcessModules needs %lu (all: %lu)", small, mneeded);
    }
    wchar_t base[MAX_PATH], full[MAX_PATH], own[MAX_PATH];
    DWORD bn = GetModuleBaseNameW(GetCurrentProcess(), NULL, base, MAX_PATH);
    if (bn == 0 || _wcsicmp(base, L"m10_witcher_imports.exe") != 0)
        FAIL("I-psapi: GetModuleBaseNameW %lu \"%ls\"", bn, base);
    char abase[MAX_PATH];
    DWORD an = GetModuleBaseNameA(GetCurrentProcess(), k32, abase, MAX_PATH);
    if (an != 12 || _stricmp(abase, "kernel32.dll") != 0)
        FAIL("I-psapi: GetModuleBaseNameA(kernel32) %lu \"%s\"", an, abase);
    char cut[5];
    DWORD cn = GetModuleBaseNameA(GetCurrentProcess(), k32, cut, sizeof cut);
    if (cn != 5 || _strnicmp(cut, "KERN", 5) != 0)
        FAIL("I-psapi: GetModuleBaseNameA into 5 chars gives %lu \"%.5s\"", cn, cut);
    DWORD fn = GetModuleFileNameExW(GetCurrentProcess(), NULL, full, MAX_PATH);
    GetModuleFileNameW(NULL, own, MAX_PATH);
    if (fn == 0 || wcscmp(full, own) != 0)
        FAIL("I-psapi: GetModuleFileNameExW \"%ls\" (GetModuleFileNameW \"%ls\")", full, own);
    MODULEINFO mi;
    if (!GetModuleInformation(GetCurrentProcess(), k32, &mi, sizeof mi) || mi.lpBaseOfDll != k32 ||
        mi.SizeOfImage == 0 || (uintptr_t)mi.EntryPoint < (uintptr_t)k32 ||
        (uintptr_t)mi.EntryPoint >= (uintptr_t)k32 + mi.SizeOfImage)
        FAIL("I-psapi: GetModuleInformation(kernel32) %lu", GetLastError());
    SetLastError(0);
    BOOL mshort = GetModuleInformation(GetCurrentProcess(), k32, &mi, sizeof mi - 1);
    printf("observe I-psapi: GetModuleInformation with cb %u: %d error %lu\n", (unsigned)(sizeof mi - 1), mshort,
           GetLastError());
    PROCESS_MEMORY_COUNTERS_EX pmc;
    memset(&pmc, 0, sizeof pmc);
    if (!GetProcessMemoryInfo(GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS *)&pmc, sizeof pmc) ||
        pmc.cb != sizeof pmc || pmc.WorkingSetSize == 0 || pmc.PagefileUsage == 0 ||
        pmc.PeakWorkingSetSize < pmc.WorkingSetSize)
        FAIL("I-psapi: GetProcessMemoryInfo %lu, cb %lu", GetLastError(), pmc.cb);
    PROCESS_MEMORY_COUNTERS pc;
    memset(&pc, 0, sizeof pc);
    if (!GetProcessMemoryInfo(GetCurrentProcess(), &pc, sizeof pc) || pc.cb != sizeof pc)
        FAIL("I-psapi: GetProcessMemoryInfo (72 bytes) %lu, cb %lu", GetLastError(), pc.cb);
    // ReadProcessMemory of this process.
    static char src[64] = "minwine reads its own memory";
    char dst[64];
    SIZE_T got = 0;
    if (!ReadProcessMemory(GetCurrentProcess(), src, dst, sizeof src, &got) || got != sizeof src ||
        memcmp(src, dst, sizeof src) != 0)
        FAIL("I-psapi: ReadProcessMemory %lu, %zu bytes", GetLastError(), (size_t)got);
    SetLastError(0);
    got = 7;
    BOOL rn = ReadProcessMemory(GetCurrentProcess(), (void *)0x10, dst, 8, &got);
    if (rn || GetLastError() != ERROR_PARTIAL_COPY || got != 0)
        FAIL("I-psapi: ReadProcessMemory of address 0x10: %d error %lu, %zu bytes", rn, GetLastError(), (size_t)got);
    // Across the end of a committed page into a reserved one.
    char *r = VirtualAlloc(NULL, 0x2000, MEM_RESERVE, PAGE_NOACCESS);
    if (r && VirtualAlloc(r, 0x1000, MEM_COMMIT, PAGE_READWRITE)) {
        SetLastError(0);
        got = 7;
        BOOL rp = ReadProcessMemory(GetCurrentProcess(), r + 0xFF0, dst, 32, &got);
        if (rp || GetLastError() != ERROR_PARTIAL_COPY || got != 0)
            FAIL("I-psapi: ReadProcessMemory across a page's end: %d error %lu, %zu bytes", rp, GetLastError(),
                 (size_t)got);
    }
    if (r)
        VirtualFree(r, 0, MEM_RELEASE);
    if (failures == before)
        printf("check I-psapi: this process, its modules, their names and information, its memory counters and "
               "memory\n");
}

// ----------------------------------------------------------- dbghelp

static int in_exe_frames, frames;

static BOOL CALLBACK count_module(PCSTR name, DWORD64 base, ULONG size, PVOID ctx) {
    (void)name;
    (void)size;
    int *n = ctx;
    n[0]++;
    if (base == (DWORD64)(uintptr_t)GetModuleHandleW(NULL))
        n[1] = 1;
    return TRUE;
}

static __declspec(noinline) void walk(void) {
    CONTEXT c;
    RtlCaptureContext(&c);
    STACKFRAME64 f;
    memset(&f, 0, sizeof f);
    f.AddrPC.Offset = c.Rip;
    f.AddrPC.Mode = AddrModeFlat;
    f.AddrStack.Offset = c.Rsp;
    f.AddrStack.Mode = AddrModeFlat;
    f.AddrFrame.Offset = c.Rbp;
    f.AddrFrame.Mode = AddrModeFlat;
    DWORD64 exe = (DWORD64)(uintptr_t)GetModuleHandleW(NULL);
    while (frames < 64 && StackWalk64(IMAGE_FILE_MACHINE_AMD64, GetCurrentProcess(), GetCurrentThread(), &f, &c, NULL,
                                      SymFunctionTableAccess64, SymGetModuleBase64, NULL)) {
        if (f.AddrPC.Offset == 0)
            break;
        if (SymGetModuleBase64(GetCurrentProcess(), f.AddrPC.Offset) == exe)
            in_exe_frames++;
        frames++;
    }
}

static void dbghelp(void) {
    int before = failures;
    DWORD before_options = SymGetOptions();
    if (before_options != SYMOPT_UNDNAME)
        FAIL("I-dbghelp: the options before SymSetOptions 0x%lx, Windows 0x2", before_options);
    DWORD want = SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS | SYMOPT_LOAD_LINES;
    if (SymSetOptions(want) != want || SymGetOptions() != want)
        FAIL("I-dbghelp: SymSetOptions");
    HANDLE p = GetCurrentProcess();
    if (!SymInitialize(p, NULL, TRUE)) {
        FAIL("I-dbghelp: SymInitialize %lu", GetLastError());
        return;
    }
    DWORD64 exe = (DWORD64)(uintptr_t)GetModuleHandleW(NULL);
    DWORD64 code = (DWORD64)(uintptr_t)&walk;
    if (SymGetModuleBase64(p, code) != exe)
        FAIL("I-dbghelp: SymGetModuleBase64 of this program's code");
    PRUNTIME_FUNCTION rf = SymFunctionTableAccess64(p, code);
    if (!rf || exe + rf->BeginAddress > code || exe + rf->EndAddress <= code)
        FAIL("I-dbghelp: SymFunctionTableAccess64 of walk");
    walk();
    if (frames < 3 || in_exe_frames < 2)
        FAIL("I-dbghelp: StackWalk64 gave %d frames, %d in this program", frames, in_exe_frames);
    printf("observe I-dbghelp: StackWalk64 gave %d frames\n", frames);
    // An export's name.
    union {
        SYMBOL_INFO s;
        char room[sizeof(SYMBOL_INFO) + 256];
    } u;
    memset(&u, 0, sizeof u);
    u.s.SizeOfStruct = sizeof(SYMBOL_INFO);
    u.s.MaxNameLen = 256;
    DWORD64 disp = 99;
    DWORD64 at = (DWORD64)(uintptr_t)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "GetTickCount");
    if (!SymFromAddr(p, at, &disp, &u.s) || disp != 0 || strcmp(u.s.Name, "GetTickCount") != 0)
        FAIL("I-dbghelp: SymFromAddr of kernelbase!GetTickCount %lu \"%s\" +%llu", GetLastError(), u.s.Name,
             (unsigned long long)disp);
    printf("observe I-dbghelp: SymFromAddr flags 0x%lx tag %lu\n", u.s.Flags, u.s.Tag);
    IMAGEHLP_LINE64 line = {sizeof line};
    DWORD ld = 0;
    SetLastError(0);
    BOOL l = SymGetLineFromAddr64(p, code, &ld, &line);
    printf("observe I-dbghelp: SymGetLineFromAddr64 %d error %lu\n", l, GetLastError());
    int n[2] = {0, 0};
    HMODULE mods[1024];
    DWORD mneeded = 0;
    EnumProcessModules(p, mods, sizeof mods, &mneeded);
    if (!EnumerateLoadedModules64(p, count_module, n) || n[0] != (int)(mneeded / 8) || !n[1])
        FAIL("I-dbghelp: EnumerateLoadedModules64 %d modules (%lu listed), the program %d", n[0], mneeded / 8, n[1]);
    if (!SymRefreshModuleList(p))
        FAIL("I-dbghelp: SymRefreshModuleList %lu", GetLastError());
    if (!SymCleanup(p))
        FAIL("I-dbghelp: SymCleanup %lu", GetLastError());
    SetLastError(0);
    BOOL again = SymCleanup(p);
    printf("observe I-dbghelp: a second SymCleanup %d error %lu\n", again, GetLastError());
    if (failures == before)
        printf("check I-dbghelp: options, initialisation, module bases, function tables, a stack walk, an export's "
               "name, the module list\n");
}

// ----------------------------------------------------------- msvcp140

typedef struct {
    int64_t sec;
    int32_t nsec;
} timespec64;

static void msvcp(void) {
    HMODULE m = LoadLibraryW(L"msvcp140.dll");
    if (!m) {
        FAIL("I-msvcp: msvcp140.dll does not load %lu", GetLastError());
        return;
    }
    void (*mtx_init)(void *, int) = (void *)GetProcAddress(m, "_Mtx_init_in_situ");
    void (*mtx_destroy)(void *) = (void *)GetProcAddress(m, "_Mtx_destroy_in_situ");
    int (*mtx_trylock)(void *) = (void *)GetProcAddress(m, "_Mtx_trylock");
    int (*mtx_unlock)(void *) = (void *)GetProcAddress(m, "_Mtx_unlock");
    int (*mtx_owns)(void *) = (void *)GetProcAddress(m, "_Mtx_current_owns");
    void (*cnd_init)(void *) = (void *)GetProcAddress(m, "_Cnd_init_in_situ");
    void (*cnd_destroy)(void *) = (void *)GetProcAddress(m, "_Cnd_destroy_in_situ");
    int (*cnd_timedwait)(void *, void *, const timespec64 *) = (void *)GetProcAddress(m, "_Cnd_timedwait");
    int (*cnd_signal)(void *) = (void *)GetProcAddress(m, "_Cnd_signal");
    long long (*perf_freq)(void) = (void *)GetProcAddress(m, "_Query_perf_frequency");
    long long (*xtime)(void) = (void *)GetProcAddress(m, "_Xtime_get_ticks");
    if (!mtx_init || !mtx_destroy || !mtx_trylock || !mtx_unlock || !mtx_owns || !cnd_init || !cnd_destroy ||
        !cnd_timedwait || !cnd_signal || !perf_freq || !xtime) {
        FAIL("I-msvcp: a function is missing");
        return;
    }
    _Alignas(16) static unsigned char mtx[0x50], cnd[0x48];
    mtx_init(mtx, 1); // _Mtx_plain
    cnd_init(cnd);
    int t = mtx_trylock(mtx);
    int owns = mtx_owns(mtx);
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    long long now = (((long long)ft.dwHighDateTime << 32) | ft.dwLowDateTime) - 116444736000000000LL;
    timespec64 past = {now / 10000000 - 5, 0};
    int w = cnd_timedwait(cnd, mtx, &past);
    int owns_after = mtx_owns(mtx);
    int s = cnd_signal(cnd);
    int u = mtx_unlock(mtx);
    int owns_unlocked = mtx_owns(mtx);
    cnd_destroy(cnd);
    mtx_destroy(mtx);
    LARGE_INTEGER qf;
    QueryPerformanceFrequency(&qf);
    long long pf = perf_freq();
    long long x = xtime();
    GetSystemTimeAsFileTime(&ft);
    long long now2 = (((long long)ft.dwHighDateTime << 32) | ft.dwLowDateTime) - 116444736000000000LL;
    if (t != 0 || !owns || w != 2 || !owns_after || s != 0 || u != 0 || owns_unlocked || pf != qf.QuadPart ||
        x < now - 10000000 || x > now2 + 10000000)
        FAIL("I-msvcp: trylock %d owns %d timedwait %d owns %d signal %d unlock %d owns %d; frequency %lld (%lld); "
             "ticks %lld (%lld)",
             t, owns, w, owns_after, s, u, owns_unlocked, pf, (long long)qf.QuadPart, x, now);
    else
        printf("check I-msvcp: the in-situ mutex and condition variable, a past timed wait times out owning the "
               "mutex, the frequency and the ticks since 1970\n");
}

// ----------------------------------------------------------- vcruntime140

typedef struct {
    const char *undecorated;
    const char decorated[1];
} type_info_data;

static void typeinfo(void) {
    HMODULE m = LoadLibraryW(L"vcruntime140.dll");
    int (*cmp)(const void *, const void *) = m ? (void *)GetProcAddress(m, "__std_type_info_compare") : NULL;
    size_t (*hash)(const void *) = m ? (void *)GetProcAddress(m, "__std_type_info_hash") : NULL;
    if (!cmp || !hash) {
        FAIL("I-typeinfo: vcruntime140's type_info functions are missing");
        return;
    }
    static struct {
        const char *u;
        char d[16];
    } a = {NULL, ".?AVfoo@@"}, b = {NULL, ".?AVfoo@@"}, c = {NULL, ".?AVbar@@"};
    int same = cmp(&a, &b), diff = cmp(&a, &c);
    size_t ha = hash(&a), hb = hash(&b), hc = hash(&c);
    // The hash D772 infers: 64-bit FNV-1a after the leading '.', folded.
    uint64_t h = 14695981039346656037ULL;
    for (const char *p = a.d + 1; *p; p++)
        h = (h ^ (unsigned char)*p) * 1099511628211ULL;
    h ^= h >> 32;
    printf("observe I-typeinfo: the hash is FNV-1a of the name, folded: %s\n", (uint64_t)ha == h ? "yes" : "no");
    if (same != 0 || diff == 0 || ha != hb || ha == hc)
        FAIL("I-typeinfo: compare %d/%d, hash %llx %llx %llx", same, diff, (unsigned long long)ha,
             (unsigned long long)hb, (unsigned long long)hc);
    else
        printf("check I-typeinfo: equal names compare 0 and hash alike; different ones differ\n");
}

// ----------------------------------------------------------- _wfsopen

static void wfsopen(void) {
    FILE *f = _wfsopen(L"m10_wfsopen.txt", L"w", _SH_DENYWR);
    if (!f) {
        FAIL("I-wfsopen: _wfsopen %d", errno);
        return;
    }
    fputs("x", f);
    fflush(f);
    errno = 0;
    FILE *w = _wfsopen(L"m10_wfsopen.txt", L"a", _SH_DENYNO);
    int we = errno;
    FILE *r = _wfsopen(L"m10_wfsopen.txt", L"r", _SH_DENYNO);
    if (w || we != EACCES || !r)
        FAIL("I-wfsopen: a writer %p errno %d, a reader %p", (void *)w, we, (void *)r);
    else
        printf("check I-wfsopen: _SH_DENYWR refuses a writer (EACCES) and lets a reader open\n");
    if (w)
        fclose(w);
    if (r)
        fclose(r);
    fclose(f);
    _wremove(L"m10_wfsopen.txt");
}

// ----------------------------------------------------------- shell32

static void shcd(void) {
    wchar_t cwd[MAX_PATH], deep[MAX_PATH], mid[MAX_PATH], top[MAX_PATH], slash[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    swprintf(top, MAX_PATH, L"%ls\\m10_shcd", cwd);
    swprintf(mid, MAX_PATH, L"%ls\\a", top);
    swprintf(deep, MAX_PATH, L"%ls\\a\\b", top);
    SetLastError(12345);
    int made = SHCreateDirectoryExW(NULL, deep, NULL);
    DWORD made_le = GetLastError();
    DWORD attr = GetFileAttributesW(deep);
    int again = SHCreateDirectoryExW(NULL, deep, NULL);
    DWORD again_le = GetLastError();
    int rel = SHCreateDirectoryExW(NULL, L"m10_shcd_rel\\x", NULL);
    DWORD rel_le = GetLastError();
    DWORD rel_attr = GetFileAttributesW(L"m10_shcd_rel");
    wchar_t lng[320];
    swprintf(lng, 320, L"%ls\\", cwd);
    for (size_t i = wcslen(lng); i < 300; i++)
        lng[i] = L'x';
    lng[300] = 0;
    int too_long = SHCreateDirectoryExW(NULL, lng, NULL);
    swprintf(slash, MAX_PATH, L"%ls/m10_shcd/c/d", cwd);
    int fwd = SHCreateDirectoryExW(NULL, slash, NULL);
    swprintf(slash, MAX_PATH, L"%ls\\m10_shcd\\c\\d", cwd);
    int fwd_made = GetFileAttributesW(slash) != INVALID_FILE_ATTRIBUTES;
    // Windows' answers (native run 48535403403, D781).
    if (made_le != 0 || again != ERROR_ALREADY_EXISTS || again_le != ERROR_ALREADY_EXISTS ||
        rel_le != ERROR_BAD_PATHNAME || fwd != ERROR_PATH_NOT_FOUND || fwd_made)
        FAIL("I-shcd: last error after success %lu, existing %d/%lu, relative's last error %lu, forward slashes %d "
             "(made: %d)",
             made_le, again, again_le, rel_le, fwd, fwd_made);
    else
        printf("check I-shcd: a success's last error 0, an existing directory 183, forward slashes 3 and nothing "
               "made\n");
    if (made != 0 || attr == INVALID_FILE_ATTRIBUTES || !(attr & FILE_ATTRIBUTE_DIRECTORY) ||
        (again != ERROR_ALREADY_EXISTS && again != ERROR_FILE_EXISTS) || rel != ERROR_BAD_PATHNAME ||
        rel_attr != INVALID_FILE_ATTRIBUTES || too_long != ERROR_FILENAME_EXCED_RANGE)
        FAIL("I-shcd: made %d attr %lx, again %d, relative %d (created: %s), too long %d", made, attr, again, rel,
             rel_attr != INVALID_FILE_ATTRIBUTES ? "yes" : "no", too_long);
    else
        printf("check I-shcd: the directory and its parents are made; existing, relative and too long are "
               "Learn's codes\n");
    RemoveDirectoryW(slash);
    swprintf(slash, MAX_PATH, L"%ls\\m10_shcd\\c", cwd);
    RemoveDirectoryW(slash);
    RemoveDirectoryW(deep);
    RemoveDirectoryW(mid);
    RemoveDirectoryW(top);
}

// ----------------------------------------------------------- user32

// RegisterDeviceNotificationW against Windows' answer (native run
// 48535403403, D781): a handle, or NULL with `error`.
static void expect_register(const char *what, HANDLE to, void *filter, DWORD flags, DWORD error) {
    SetLastError(0);
    HDEVNOTIFY h = RegisterDeviceNotificationW(to, filter, flags);
    DWORD e = h ? 0 : GetLastError();
    if (h)
        UnregisterDeviceNotification(h);
    if (error ? (h || e != error) : !h)
        FAIL("I-user32: RegisterDeviceNotificationW, %s: %s, error %lu (Windows: %s %lu)", what, h ? "a handle" : "NULL",
             e, error ? "NULL" : "a handle", error);
    else
        printf("check I-user32: RegisterDeviceNotificationW, %s: %s\n", what, error ? "NULL" : "a handle");
}

static void user32(void) {
    SetLastError(12345);
    DisableProcessWindowsGhosting();
    printf("observe I-user32: DisableProcessWindowsGhosting leaves the last error: %s\n",
           GetLastError() == 12345 ? "yes" : "no");

    char a[KL_NAMELENGTH];
    wchar_t w[KL_NAMELENGTH];
    memset(a, 0x55, sizeof a);
    BOOL ra = GetKeyboardLayoutNameA(a), rw = GetKeyboardLayoutNameW(w);
    int same = ra && rw && strlen(a) == 8 && wcslen(w) == 8;
    for (int i = 0; same && i < 8; i++)
        same = (wchar_t)(unsigned char)a[i] == w[i];
    if (!same)
        FAIL("I-user32: GetKeyboardLayoutNameA %d \"%.9s\", W %d \"%ls\"", ra, ra ? a : "", rw, rw ? w : L"");
    else
        printf("check I-user32: GetKeyboardLayoutNameA is W's eight-digit KLID as bytes\n");

    WNDCLASSW wc = {0};
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m10_devnotify";
    RegisterClassW(&wc);
    HWND hwnd = CreateWindowExW(0, L"m10_devnotify", L"", WS_OVERLAPPED, 0, 0, 64, 64, NULL, NULL, wc.hInstance, NULL);
    // Without a display (m9-check's no-display profile), a message-only
    // window, else the window checks are skipped.
    if (!hwnd)
        hwnd = CreateWindowExW(0, L"m10_devnotify", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    // witcher3.exe's filter: an interface filter of 32 bytes, every class.
    DEV_BROADCAST_DEVICEINTERFACE_W f = {0};
    f.dbcc_size = sizeof f;
    f.dbcc_devicetype = DBT_DEVTYP_DEVICEINTERFACE;
    HDEVNOTIFY h = RegisterDeviceNotificationW(hwnd, &f, DEVICE_NOTIFY_ALL_INTERFACE_CLASSES);
    BOOL un = h ? UnregisterDeviceNotification(h) : FALSE;
    SetLastError(0);
    BOOL un2 = h ? UnregisterDeviceNotification(h) : TRUE;
    printf("observe I-user32: a second UnregisterDeviceNotification: %d, error %lu\n", un2, GetLastError());
    if (!hwnd)
        printf("skip I-user32: no window can be made (no display)\n");
    else if (sizeof f != 32 || !h || !un || un2)
        FAIL("I-user32: window %p, filter size %u, handle %p, unregister %d then %d", (void *)hwnd,
             (unsigned)sizeof f, (void *)h, un, un2);
    else
        printf("check I-user32: witcher3.exe's interface filter on a window gives a handle that unregisters once\n");
    expect_register("a bad window", (HANDLE)(uintptr_t)0x1234, &f, DEVICE_NOTIFY_ALL_INTERFACE_CLASSES, 0);
    expect_register("flags 8", hwnd, &f, 8, 0);
    DEV_BROADCAST_HDR vol = {sizeof(DEV_BROADCAST_VOLUME), DBT_DEVTYP_VOLUME, 0};
    expect_register("a volume filter", hwnd, &vol, 0, ERROR_INVALID_DATA);
    DEV_BROADCAST_HANDLE dh = {0};
    dh.dbch_size = sizeof dh;
    dh.dbch_devicetype = DBT_DEVTYP_HANDLE;
    dh.dbch_handle = GetStdHandle(STD_OUTPUT_HANDLE);
    expect_register("a handle filter with every class", hwnd, &dh, DEVICE_NOTIFY_ALL_INTERFACE_CLASSES, 0);
    f.dbcc_size = 12;
    expect_register("a 12-byte interface filter", hwnd, &f, 0, 0);
    if (hwnd)
        DestroyWindow(hwnd);
}

// ----------------------------------------------------------- the processors (D777)

static int popcount64(uint64_t m) {
    int n = 0;
    for (; m; m &= m - 1)
        n++;
    return n;
}

static BYTE *lpi(LOGICAL_PROCESSOR_RELATIONSHIP r, DWORD *len) {
    *len = 0;
    if (GetLogicalProcessorInformationEx(r, NULL, len) || GetLastError() != ERROR_INSUFFICIENT_BUFFER || !*len)
        return NULL;
    BYTE *b = HeapAlloc(GetProcessHeap(), 0, *len);
    if (b && !GetLogicalProcessorInformationEx(r, (PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)b, len)) {
        HeapFree(GetProcessHeap(), 0, b);
        return NULL;
    }
    return b;
}

static void cpu(void) {
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    DWORD all_len;
    BYTE *all = lpi(RelationAll, &all_len);
    if (!all) {
        FAIL("I-cpu: GetLogicalProcessorInformationEx(RelationAll) %lu", GetLastError());
        return;
    }
    uint64_t group = 0, cores = 0, packages = 0;
    int bad = 0, n_cores = 0, smt_ok = 1, disjoint = 1, inside = 1, pkg_class0 = 1;
    int order[8] = {0}, n_order = 0, ex_kinds = 0, numa_groups = -1, cache_level_first = 1, last_level = 0;
    int caches_seen = 0, contiguous = 1, prev = -1;
    for (DWORD at = 0; at < all_len;) {
        PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX r = (PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)(all + at);
        int seen = 0;
        for (int i = 0; i < n_order; i++)
            seen |= order[i] == (int)r->Relationship;
        if (seen && prev != (int)r->Relationship)
            contiguous = 0;
        prev = r->Relationship;
        if (!seen && n_order < 8)
            order[n_order++] = r->Relationship;
        switch (r->Relationship) {
        case RelationProcessorCore: {
            uint64_t m = r->Processor.GroupMask[0].Mask;
            if (r->Size != 48 || r->Processor.GroupCount != 1)
                bad++;
            if (cores & m)
                disjoint = 0;
            cores |= m;
            n_cores++;
            if ((r->Processor.Flags == LTP_PC_SMT) != (popcount64(m) > 1))
                smt_ok = 0;
            break;
        }
        case RelationProcessorPackage:
            if (r->Size != 48)
                bad++;
            packages |= r->Processor.GroupMask[0].Mask;
            if (r->Processor.EfficiencyClass != 0)
                pkg_class0 = 0;
            break;
        case RelationNumaNode:
            if (r->Size != 48)
                bad++;
            numa_groups = r->NumaNode.GroupCount;
            break;
        case RelationCache:
            if (r->Size != 56)
                bad++;
            if (caches_seen && r->Cache.Level < last_level)
                cache_level_first = 0;
            last_level = r->Cache.Level;
            caches_seen++;
            break;
        case RelationGroup:
            if (r->Size != 80 || r->Group.ActiveGroupCount != 1)
                bad++;
            group = r->Group.GroupInfo[0].ActiveProcessorMask;
            break;
        default:
            ex_kinds++;
        }
        if (!r->Size)
            break;
        at += r->Size;
    }
    for (DWORD at = 0; at < all_len;) {
        PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX r = (PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)(all + at);
        if (r->Relationship == RelationCache && (r->Cache.GroupMask.Mask & ~group))
            inside = 0;
        at += r->Size ? r->Size : all_len;
    }
    int n = popcount64(group);
    DWORD active = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS);
    printf("observe I-cpu: RelationAll's first records of each relationship, in order:");
    for (int i = 0; i < n_order; i++)
        printf(" %d", order[i]);
    printf("; other relationships in it: %d\n", ex_kinds);
    printf("observe I-cpu: each relationship's records contiguous: %s\n", contiguous ? "yes" : "no");
    // Windows' order (run 48535403403, D781): packages, cores, modules,
    // caches, NUMA nodes, the group.
    static const int windows_order[] = {RelationProcessorPackage, RelationProcessorCore, RelationProcessorModule,
                                        RelationCache,            RelationNumaNode,      RelationGroup};
    int order_ok = n_order == 6;
    for (int i = 0; order_ok && i < 6; i++)
        order_ok = order[i] == windows_order[i];
    printf("observe I-cpu: the caches are ordered by level first: %s; a NUMA record's group count %d\n",
           cache_level_first ? "yes" : "no", numa_groups);
    DWORD len;
    SetLastError(0);
    len = 0;
    BOOL bogus = GetLogicalProcessorInformationEx((LOGICAL_PROCESSOR_RELATIONSHIP)8, NULL, &len);
    DWORD bogus_e = GetLastError();
    if (!order_ok || !cache_level_first || bogus || bogus_e != ERROR_GEN_FAILURE)
        FAIL("I-cpu: RelationAll in Windows' order %d, caches level first %d, relationship 8 %d error %lu", order_ok,
             cache_level_first, bogus, bogus_e);
    else
        printf("check I-cpu: RelationAll is packages, cores, modules, caches, nodes, the group; caches level first; "
               "relationship 8 is error 31\n");
    BYTE *die = lpi(RelationProcessorDie, &len);
    printf("observe I-cpu: RelationProcessorDie answers: %s\n", die ? "yes" : "no");
    if (die)
        HeapFree(GetProcessHeap(), 0, die);
    if (bad || !n_cores || !smt_ok || !disjoint || cores != group || packages != group || !inside || !pkg_class0 ||
        (DWORD)n != si.dwNumberOfProcessors || active != (DWORD)n || group != si.dwActiveProcessorMask)
        FAIL("I-cpu: records bad %d, cores %d smt %d disjoint %d, cover %d/%d, caches inside %d, package class 0 %d, "
             "processors %d/%lu/%lu",
             bad, n_cores, smt_ok, disjoint, cores == group, packages == group, inside, pkg_class0, n,
             si.dwNumberOfProcessors, active);
    else
        printf("check I-cpu: the records' sizes, cores, packages and caches agree with the group mask and the "
               "processor count\n");

    // The CPU sets.
    ULONG need = 0;
    BOOL r0 = GetSystemCpuSetInformation(NULL, 0, &need, GetCurrentProcess(), 0);
    DWORD e0 = GetLastError();
    BYTE *sets = need ? HeapAlloc(GetProcessHeap(), 0, need) : NULL;
    ULONG got = 0;
    BOOL r1 = sets && GetSystemCpuSetInformation((PSYSTEM_CPU_SET_INFORMATION)sets, need, &got, GetCurrentProcess(), 0);
    int n_sets = 0, idx_ok = 1, core_ok = 1, ids_100 = 1, core_first = 1;
    ULONG ids[64];
    for (ULONG at = 0; r1 && at < got;) {
        PSYSTEM_CPU_SET_INFORMATION c = (PSYSTEM_CPU_SET_INFORMATION)(sets + at);
        BYTE lp = c->CpuSet.LogicalProcessorIndex, ci = c->CpuSet.CoreIndex;
        if (n_sets < 64)
            ids[n_sets] = c->CpuSet.Id;
        if (c->CpuSet.Id != 0x100u + lp)
            ids_100 = 0;
        if (lp >= 64 || !(group & 1ull << lp))
            idx_ok = 0;
        // The core record holding this processor holds its core index's.
        for (DWORD a = 0; a < all_len;) {
            PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX r = (PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)(all + a);
            if (r->Relationship == RelationProcessorCore && lp < 64 && (r->Processor.GroupMask[0].Mask >> lp & 1)) {
                uint64_t m = r->Processor.GroupMask[0].Mask;
                if (ci >= 64 || !(m >> ci & 1))
                    core_ok = 0;
                if (ci != __builtin_ctzll(m))
                    core_first = 0;
            }
            a += r->Size ? r->Size : all_len;
        }
        n_sets++;
        at += c->Size ? c->Size : got;
    }
    printf("observe I-cpu: CPU set ids are 0x100 plus the processor index: %s; a core index is the core's first "
           "processor: %s\n",
           ids_100 ? "yes" : "no", core_first ? "yes" : "no");
    BOOL sel = n_sets <= 64 && SetThreadSelectedCpuSets(GetCurrentThread(), ids, n_sets);
    SetThreadSelectedCpuSets(GetCurrentThread(), NULL, 0);
    ULONG none = 0;
    SetLastError(0);
    BOOL sel_bad = SetThreadSelectedCpuSets(GetCurrentThread(), &none, 1);
    DWORD sel_bad_e = GetLastError();
    THREAD_POWER_THROTTLING_STATE pt = {THREAD_POWER_THROTTLING_CURRENT_VERSION,
                                        THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                                        THREAD_POWER_THROTTLING_EXECUTION_SPEED};
    BOOL thr = SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &pt, sizeof pt);
    pt.Version = 7;
    SetLastError(0);
    BOOL thr_bad = SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &pt, sizeof pt);
    DWORD thr_bad_e = GetLastError();
    pt.Version = THREAD_POWER_THROTTLING_CURRENT_VERSION;
    SetLastError(0);
    BOOL thr_len = SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &pt, 8);
    DWORD thr_len_e = GetLastError();
    // Windows' errors (run 48535403403, D781).
    if (sel_bad || sel_bad_e != ERROR_CPU_SET_INVALID || thr_bad || thr_bad_e != ERROR_INVALID_PARAMETER || thr_len ||
        thr_len_e != ERROR_INVALID_PARAMETER)
        FAIL("I-cpu: id 0 %d error %lu; throttling version 7 %d error %lu, 8 bytes %d error %lu", sel_bad, sel_bad_e,
             thr_bad, thr_bad_e, thr_len, thr_len_e);
    else
        printf("check I-cpu: CPU set id 0 is error 813; a bad throttling version and 8 bytes are error 87\n");
    pt.StateMask = 0;
    SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &pt, sizeof pt);
    if (r0 || e0 != ERROR_INSUFFICIENT_BUFFER || !r1 || got != need || n_sets != n || !idx_ok || !core_ok || !sel ||
        !thr)
        FAIL("I-cpu: CPU sets size query %d/%lu, query %d (%lu of %lu), sets %d of %d, indices %d, cores %d, select %d, "
             "throttling %d",
             r0, e0, r1, got, need, n_sets, n, idx_ok, core_ok, sel, thr);
    else
        printf("check I-cpu: a CPU set per processor, its core index on its core; every id selects; execution-speed "
               "throttling is taken\n");
    if (sets)
        HeapFree(GetProcessHeap(), 0, sets);
    HeapFree(GetProcessHeap(), 0, all);
}

// ----------------------------------------------------------- secur32 (D779)

// The SSPI table as REDGalaxy64's libcurl takes it: LoadLibrary and
// GetProcAddress, then calls through the table.
static void sspi(void) {
    int before = failures;
    HMODULE m = LoadLibraryW(L"secur32.dll");
    INIT_SECURITY_INTERFACE_W init_w = m ? (INIT_SECURITY_INTERFACE_W)(void *)GetProcAddress(m, "InitSecurityInterfaceW") : NULL;
    INIT_SECURITY_INTERFACE_A init_a = m ? (INIT_SECURITY_INTERFACE_A)(void *)GetProcAddress(m, "InitSecurityInterfaceA") : NULL;
    PSecurityFunctionTableW w = init_w ? init_w() : NULL;
    PSecurityFunctionTableA a = init_a ? init_a() : NULL;
    if (!w || !a) {
        FAIL("I-sspi: secur32 %p, InitSecurityInterfaceW %p, A %p", (void *)m, (void *)w, (void *)a);
        return;
    }
    printf("observe I-sspi: the W table's version %lu, the A table's %lu; the same table twice %d\n", w->dwVersion,
           a->dwVersion, init_w() == w);
    // Windows' W and A tables are version 1 (native run 48553838401, D784);
    // two of these named slots are NULL there, which two is observed below.
    void *const fns[] = {(void *)w->EnumerateSecurityPackagesW, (void *)w->QueryCredentialsAttributesW,
                         (void *)w->AcquireCredentialsHandleW, (void *)w->FreeCredentialsHandle,
                         (void *)w->InitializeSecurityContextW, (void *)w->AcceptSecurityContext,
                         (void *)w->CompleteAuthToken, (void *)w->DeleteSecurityContext,
                         (void *)w->ApplyControlToken, (void *)w->QueryContextAttributesW,
                         (void *)w->ImpersonateSecurityContext, (void *)w->RevertSecurityContext,
                         (void *)w->MakeSignature, (void *)w->VerifySignature, (void *)w->FreeContextBuffer,
                         (void *)w->QuerySecurityPackageInfoW, (void *)w->ExportSecurityContext,
                         (void *)w->ImportSecurityContextW, (void *)w->AddCredentialsW,
                         (void *)w->QuerySecurityContextToken, (void *)w->EncryptMessage,
                         (void *)w->DecryptMessage, (void *)w->SetContextAttributesW,
                         (void *)w->SetCredentialsAttributesW};
    int nulls = 0;
    for (size_t i = 0; i < sizeof fns / sizeof *fns; i++)
        nulls += fns[i] == NULL;
    // Every slot after dwVersion, by its number (1 is Enumerate...,
    // 31 QueryCredentialsAttributesEx), for each table.
    // Windows' NULL slots (native run 48571346960, D786): Reserved2,
    // Reserved8 and the five functions versions 2 to 5 added.
    static const int windows_nulls[] = {5, 23, 27, 28, 29, 30, 31};
    for (int t = 0; t < 2; t++) {
        void *const *slot = (void *const *)((const char *)(t ? (const void *)a : (const void *)w) + 8);
        char got[128] = "", want[128] = "";
        for (int i = 0; i < 31; i++)
            if (!slot[i])
                snprintf(got + strlen(got), sizeof got - strlen(got), " %d", i + 1);
        for (size_t i = 0; i < sizeof windows_nulls / sizeof *windows_nulls; i++)
            snprintf(want + strlen(want), sizeof want - strlen(want), " %d", windows_nulls[i]);
        if (strcmp(got, want) != 0)
            FAIL("I-sspi: the %s table's NULL slots:%s (Windows:%s)", t ? "A" : "W", got, want);
    }
    printf("observe I-sspi: %d of the 24 named W functions NULL\n", nulls);
    if (w->dwVersion != 1 || a->dwVersion != 1)
        FAIL("I-sspi: the W table's version %lu, the A table's %lu (Windows: 1, 1)", w->dwVersion, a->dwVersion);
    // A package that does not exist, on either system.
    PSecPkgInfoW info = (PSecPkgInfoW)1;
    SECURITY_STATUS q = w->QuerySecurityPackageInfoW((SEC_WCHAR *)L"minwine-no-such-package", &info);
    CredHandle cred;
    TimeStamp expiry;
    SECURITY_STATUS ac = w->AcquireCredentialsHandleW(NULL, (SEC_WCHAR *)L"minwine-no-such-package",
                                                      SECPKG_CRED_OUTBOUND, NULL, NULL, NULL, NULL, &cred, &expiry);
    if (q != SEC_E_SECPKG_NOT_FOUND || ac != SEC_E_SECPKG_NOT_FOUND)
        FAIL("I-sspi: an unknown package's QuerySecurityPackageInfoW 0x%lx, AcquireCredentialsHandleW 0x%lx",
             (unsigned long)q, (unsigned long)ac);
    // The packages: a count only (minwine has none; Windows always has
    // some), and Schannel's answer.
    ULONG count = 7;
    PSecPkgInfoW list = NULL;
    SECURITY_STATUS e = w->EnumerateSecurityPackagesW(&count, &list);
    char hb[64];
    printf("observe I-sspi: EnumerateSecurityPackagesW %s, %s packages\n", hr_name(e, hb, sizeof hb),
           count == 0 ? "no" : "some");
    if (e == SEC_E_OK && list)
        w->FreeContextBuffer(list);
    PSecPkgInfoW sch = NULL;
    SECURITY_STATUS s = w->QuerySecurityPackageInfoW((SEC_WCHAR *)UNISP_NAME_W, &sch);
    printf("observe I-sspi: QuerySecurityPackageInfoW(Schannel) %s\n", hr_name(s, hb, sizeof hb));
    if (s == SEC_E_OK && sch)
        w->FreeContextBuffer(sch);
    if (failures == before)
        printf("check I-sspi: secur32's tables are version 1 with Windows' NULL slots, an unknown package refused\n");
}

// ----------------------------------------------------------- wininet (D780)

static void connected(void) {
    DWORD flags = 0xDEAD;
    BOOL on = InternetGetConnectedState(&flags, 0);
    printf("observe I-wininet: InternetGetConnectedState %d, flags 0x%lx\n", on, flags);
    DWORD flags2 = 0xDEAD;
    BOOL again = InternetGetConnectedState(&flags2, 0);
    if (flags == 0xDEAD || again != on || flags2 != flags ||
        (on && !(flags & (INTERNET_CONNECTION_LAN | INTERNET_CONNECTION_MODEM))) ||
        !(flags & INTERNET_RAS_INSTALLED))
        FAIL("I-wininet: InternetGetConnectedState %d flags 0x%lx, again %d flags 0x%lx", on, flags, again, flags2);
    else
        printf("check I-wininet: InternetGetConnectedState writes its flags, INTERNET_RAS_INSTALLED among them, the "
               "same twice\n");
}

// ----------------------------------------------------------- installed memory (D780)

static void installed(void) {
    ULONGLONG kib = 0;
    BOOL ok = GetPhysicallyInstalledSystemMemory(&kib);
    MEMORYSTATUSEX ms = {sizeof ms};
    BOOL gm = GlobalMemoryStatusEx(&ms);
    SetLastError(0);
    BOOL null = GetPhysicallyInstalledSystemMemory(NULL);
    DWORD null_e = GetLastError();
    // Relations only, never the runner's memory size.
    printf("observe I-mem: installed KiB a whole MiB %s, a whole GiB %s; installed minus ullTotalPhys under 1 GiB %s\n",
           kib % 1024 == 0 ? "yes" : "no", kib % (1024 * 1024) == 0 ? "yes" : "no",
           kib * 1024 - ms.ullTotalPhys < (1ull << 30) ? "yes" : "no");
    if (!ok || !gm || kib * 1024 < ms.ullTotalPhys || null || null_e != ERROR_INVALID_PARAMETER)
        FAIL("I-mem: GetPhysicallyInstalledSystemMemory %d (at least ullTotalPhys %d), NULL %d error %lu", ok,
             kib * 1024 >= ms.ullTotalPhys, null, null_e);
    else
        printf("check I-mem: the installed memory is at least ullTotalPhys; NULL is error 87\n");
}

// ----------------------------------------------------------- locale names (D780)

static void locale_names(void) {
    // Relations, which hold whatever the runner's locale.
    wchar_t user[LOCALE_NAME_MAX_LENGTH] = {0}, sys[LOCALE_NAME_MAX_LENGTH] = {0}, back[LOCALE_NAME_MAX_LENGTH] = {0};
    int nu = GetUserDefaultLocaleName(user, LOCALE_NAME_MAX_LENGTH);
    int ns = GetSystemDefaultLocaleName(sys, LOCALE_NAME_MAX_LENGTH);
    LCID lu = LocaleNameToLCID(user, 0);
    int nb = LCIDToLocaleName(GetUserDefaultLCID(), back, LOCALE_NAME_MAX_LENGTH, 0);
    int size = LCIDToLocaleName(GetUserDefaultLCID(), NULL, 0, 0);
    BOOL valid = IsValidLocaleName(user);
    wchar_t tiny[2];
    SetLastError(0);
    int small = GetUserDefaultLocaleName(tiny, 2);
    DWORD small_e = GetLastError();
    SetLastError(0);
    int small_sys = GetSystemDefaultLocaleName(tiny, 2);
    DWORD small_sys_e = GetLastError();
    // Windows: the user's 266, the system's 122 (native runs 48553838401
    // and 48571346960, D784, D786).
    if (small_sys || small_sys_e != ERROR_INSUFFICIENT_BUFFER)
        FAIL("I-locale: GetSystemDefaultLocaleName with 2 units %d, error %lu (Windows: 0, 122)", small_sys,
             small_sys_e);
    LCID inv = LocaleNameToLCID(LOCALE_NAME_INVARIANT, 0);
    SetLastError(0);
    BOOL bogus = IsValidLocaleName(L"xx-Bogus-Name");
    LCID bogus_id = LocaleNameToLCID(L"xx-Bogus-Name", 0);
    DWORD bogus_e = GetLastError();
    printf("observe I-locale: an unknown name's LocaleNameToLCID 0x%lx error %lu; IsValidLocaleName(NULL) %d\n",
           (unsigned long)bogus_id, bogus_e, IsValidLocaleName(NULL));
    if (nu != (int)wcslen(user) + 1 || ns != (int)wcslen(sys) + 1 || lu != GetUserDefaultLCID() || nb != nu ||
        wcscmp(back, user) != 0 || size != nu || !valid || small || small_e != ERROR_CANNOT_COPY ||
        inv != LOCALE_INVARIANT || bogus)
        FAIL("I-locale: user %d \"%ls\" system %d, its LCID 0x%lx (0x%lx), back %d \"%ls\" size %d, valid %d, small %d "
             "error %lu, invariant 0x%lx, unknown valid %d",
             nu, user, ns, (unsigned long)lu, (unsigned long)GetUserDefaultLCID(), nb, back, size, valid, small,
             small_e, (unsigned long)inv, bogus);
    else
        printf("check I-locale: the user's locale name, its LCID and back agree; the invariant and an unknown name "
               "are Learn's, a small buffer ERROR_CANNOT_COPY for the user's, 122 for the system's\n");
}

// ----------------------------------------------------------- _splitpath_s (D780)

static void quiet_handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
}

static void splitpath(void) {
    char drive[_MAX_DRIVE], dir[_MAX_DIR], fname[_MAX_FNAME], ext[_MAX_EXT];
    errno_t ok = _splitpath_s("c:\\sample\\crt/crt_makepath_s.c", drive, sizeof drive, dir, sizeof dir, fname,
                              sizeof fname, ext, sizeof ext);
    int parts = !strcmp(drive, "c:") && !strcmp(dir, "\\sample\\crt/") && !strcmp(fname, "crt_makepath_s") &&
                !strcmp(ext, ".c");
    wchar_t wd[_MAX_DRIVE], wr[_MAX_DIR], wf[_MAX_FNAME], we[_MAX_EXT];
    errno_t wok = _wsplitpath_s(L"name.tar.gz", wd, _MAX_DRIVE, wr, _MAX_DIR, wf, _MAX_FNAME, we, _MAX_EXT);
    int wparts = !wcscmp(wd, L"") && !wcscmp(wr, L"") && !wcscmp(wf, L"name.tar") && !wcscmp(we, L".gz");
    char small[4];
    errno = 0;
    errno_t range = _splitpath_s("c:\\dir\\file.txt", drive, sizeof drive, NULL, 0, small, sizeof small, ext, sizeof ext);
    int cleared = drive[0] == 0 && small[0] == 0 && ext[0] == 0;
    int range_errno = errno;
    _invalid_parameter_handler old = _set_invalid_parameter_handler(quiet_handler);
    errno_t inval = _splitpath_s("x", NULL, 3, NULL, 0, NULL, 0, NULL, 0);
    errno_t null_path = _splitpath_s(NULL, NULL, 0, NULL, 0, NULL, 0, NULL, 0);
    // _dupenv_s (D780): a copy the caller frees; absent is NULL, 0, success.
    _putenv("M10_DUPENV=value");
    char *dup = (char *)1;
    size_t dn = 99;
    errno_t de = _dupenv_s(&dup, &dn, "m10_dupenv");
    int dup_ok = !de && dup && !strcmp(dup, "value");
    size_t dup_n = dn;
    free(dup);
    char *none = (char *)1;
    size_t nn = 99;
    errno_t ne = _dupenv_s(&none, &nn, "M10_NO_SUCH_VARIABLE");
    wchar_t *wdup = NULL;
    errno_t wde = _wdupenv_s(&wdup, NULL, L"M10_DUPENV");
    int wdup_ok = !wde && wdup && !wcscmp(wdup, L"value");
    free(wdup);
    errno_t dnull = _dupenv_s(NULL, NULL, "M10_DUPENV");
    wchar_t wbuf[8];
    size_t wneed = 0;
    errno_t wge = _wgetenv_s(&wneed, wbuf, 8, L"m10_dupenv");
    int wget_ok = !wge && wneed == 6 && !wcscmp(wbuf, L"value");
    errno_t wsmall = _wgetenv_s(&wneed, wbuf, 3, L"M10_DUPENV");
    _set_invalid_parameter_handler(old);
    printf("observe I-dupenv: numberOfElements for \"value\" %zu\n", dup_n);
    if (!dup_ok || ne || none || nn || !wdup_ok || dnull != EINVAL || !wget_ok || wsmall != ERANGE)
        FAIL("I-dupenv: found %d (%d), absent %d (%p, %zu), wide %d, NULL buffer %d, _wgetenv_s %d, small %d", dup_ok,
             de, ne, (void *)none, nn, wdup_ok, dnull, wget_ok, wsmall);
    else
        printf("check I-dupenv: _dupenv_s copies a value case-insensitively, absent is NULL, 0 and success; NULL is "
               "EINVAL; _wgetenv_s counts wide characters\n");
    // Learn: the components, ERANGE clearing every buffer, EINVAL.
    if (ok || !parts || wok || !wparts || range != ERANGE || range_errno != ERANGE || !cleared || inval != EINVAL ||
        null_path != EINVAL)
        FAIL("I-split: %d (parts %d), wide %d (parts %d), too small %d errno %d cleared %d, a size with no buffer %d, "
             "NULL %d",
             ok, parts, wok, wparts, range, range_errno, cleared, inval, null_path);
    else
        printf("check I-split: _splitpath_s and _wsplitpath_s split as Learn says; a small buffer is ERANGE and "
               "clears all; bad arguments are EINVAL\n");
}

// ----------------------------------------------------------- crash report (D782)

// The streams of the dump in `b` (`n` bytes): the directory entry of
// stream `type`, or NULL.
static const MINIDUMP_DIRECTORY *stream(const unsigned char *b, DWORD n, ULONG32 type) {
    const MINIDUMP_HEADER *h = (const MINIDUMP_HEADER *)b;
    if (n < sizeof *h || h->StreamDirectoryRva + h->NumberOfStreams * sizeof(MINIDUMP_DIRECTORY) > n)
        return NULL;
    const MINIDUMP_DIRECTORY *d = (const MINIDUMP_DIRECTORY *)(b + h->StreamDirectoryRva);
    for (ULONG32 i = 0; i < h->NumberOfStreams; i++)
        if (d[i].StreamType == type && d[i].Location.Rva + d[i].Location.DataSize <= n)
            return &d[i];
    return NULL;
}

// Write a dump of this process with `mei` (or none) and read it back into
// `b`; its size, or 0.
static DWORD dump(MINIDUMP_EXCEPTION_INFORMATION *mei, unsigned char *b, DWORD room, BOOL *ok) {
    wchar_t path[MAX_PATH];
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m10_witcher_imports.dmp");
    HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    *ok = MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId(), f, MiniDumpNormal, mei, NULL, NULL);
    DWORD got = 0;
    SetFilePointer(f, 0, NULL, FILE_BEGIN);
    if (!ReadFile(f, b, room, &got, NULL))
        got = 0;
    CloseHandle(f);
    DeleteFileW(path);
    return got;
}

static void crash_report(void) {
    int before = failures;
    static unsigned char b[4 << 20];
    // A crash handler's call: this thread, an exception record of its own
    // and the context it captured.
    CONTEXT ctx;
    RtlCaptureContext(&ctx);
    EXCEPTION_RECORD rec = {0};
    rec.ExceptionCode = 0xE0000782;
    rec.ExceptionAddress = (void *)&crash_report;
    rec.NumberParameters = 1;
    rec.ExceptionInformation[0] = 782;
    EXCEPTION_POINTERS ep = {&rec, &ctx};
    MINIDUMP_EXCEPTION_INFORMATION mei = {GetCurrentThreadId(), &ep, FALSE};
    BOOL ok = FALSE;
    DWORD n = dump(&mei, b, sizeof b, &ok);
    const MINIDUMP_HEADER *h = (const MINIDUMP_HEADER *)b;
    if (!ok || n < sizeof *h || h->Signature != MINIDUMP_SIGNATURE || (h->Version & 0xFFFF) != MINIDUMP_VERSION) {
        FAIL("I-dump: MiniDumpWriteDump %d, %lu bytes", ok, n);
        return;
    }
    printf("observe I-dump: %lu streams:", (unsigned long)h->NumberOfStreams);
    const MINIDUMP_DIRECTORY *dir = (const MINIDUMP_DIRECTORY *)(b + h->StreamDirectoryRva);
    for (ULONG32 i = 0; i < h->NumberOfStreams && h->StreamDirectoryRva + (i + 1) * sizeof *dir <= n; i++)
        printf(" %lu", (unsigned long)dir[i].StreamType);
    printf("\n");
    // MiscInfoStream (D786): this process's id.
    const MINIDUMP_DIRECTORY *mi = stream(b, n, MiscInfoStream);
    const MINIDUMP_MISC_INFO *misc = mi ? (const MINIDUMP_MISC_INFO *)(b + mi->Location.Rva) : NULL;
    if (!misc || misc->SizeOfInfo < sizeof *misc || !(misc->Flags1 & MINIDUMP_MISC1_PROCESS_ID) ||
        misc->ProcessId != GetCurrentProcessId())
        FAIL("I-dump: the misc information stream %s", misc ? "differs" : "is missing");
    const MINIDUMP_DIRECTORY *e = stream(b, n, ExceptionStream);
    const MINIDUMP_EXCEPTION_STREAM *es = e ? (const MINIDUMP_EXCEPTION_STREAM *)(b + e->Location.Rva) : NULL;
    if (!es || es->ThreadId != GetCurrentThreadId() || es->ExceptionRecord.ExceptionCode != 0xE0000782 ||
        es->ExceptionRecord.NumberParameters != 1 || es->ExceptionRecord.ExceptionInformation[0] != 782 ||
        es->ThreadContext.Rva + sizeof(CONTEXT) > n ||
        ((const CONTEXT *)(b + es->ThreadContext.Rva))->Rip != ctx.Rip)
        FAIL("I-dump: the exception stream %s", es ? "differs" : "is missing");
    // This thread is listed, and this program among the modules.
    const MINIDUMP_DIRECTORY *t = stream(b, n, ThreadListStream);
    int thread = 0;
    if (t) {
        const MINIDUMP_THREAD_LIST *tl = (const MINIDUMP_THREAD_LIST *)(b + t->Location.Rva);
        for (ULONG32 i = 0; i < tl->NumberOfThreads; i++)
            thread |= tl->Threads[i].ThreadId == GetCurrentThreadId() && tl->Threads[i].Stack.Memory.DataSize > 0;
    }
    const MINIDUMP_DIRECTORY *m = stream(b, n, ModuleListStream);
    int exe = 0;
    if (m) {
        const MINIDUMP_MODULE_LIST *ml = (const MINIDUMP_MODULE_LIST *)(b + m->Location.Rva);
        for (ULONG32 i = 0; i < ml->NumberOfModules; i++)
            exe |= ml->Modules[i].BaseOfImage == (ULONG64)(uintptr_t)GetModuleHandleW(NULL) &&
                   ml->Modules[i].ModuleNameRva < n;
    }
    if (!thread || !exe || !stream(b, n, SystemInfoStream))
        FAIL("I-dump: this thread with its stack %d, this program's module %d, the system information %d", thread,
             exe, stream(b, n, SystemInfoStream) != NULL);
    // No exception information: no exception stream (Learn).
    n = dump(NULL, b, sizeof b, &ok);
    if (!ok || n < sizeof *h || stream(b, n, ExceptionStream))
        FAIL("I-dump: with no exception information %d, %lu bytes, an exception stream %d", ok, n,
             n >= sizeof *h && stream(b, n, ExceptionStream) != NULL);
    // GetUserName: the count with the NUL, a small buffer
    // ERROR_INSUFFICIENT_BUFFER with the count needed (Learn); the name is
    // the USERNAME variable's on a plain Windows logon.
    wchar_t wname[257] = {0}, env[257] = {0};
    char aname[257] = {0};
    DWORD wn = 257, an = 257, need = 0;
    BOOL wok = GetUserNameW(wname, &wn), aok = GetUserNameA(aname, &an);
    SetLastError(0);
    BOOL small = GetUserNameW(NULL, &need);
    DWORD small_e = GetLastError();
    GetEnvironmentVariableW(L"USERNAME", env, 257);
    if (!wok || !aok || wn != wcslen(wname) + 1 || an != strlen(aname) + 1 || wn != an || small ||
        small_e != ERROR_INSUFFICIENT_BUFFER || need != wn || _wcsicmp(wname, env) != 0)
        FAIL("I-user: GetUserNameW %d count %lu, A %d count %lu, small %d error %lu need %lu, same as USERNAME %d",
             wok, wn, aok, an, small, small_e, need, _wcsicmp(wname, env) == 0);
    if (failures == before)
        printf("check I-dump: MiniDumpWriteDump writes the exception, this thread, the modules; GetUserNameA/W\n");
}

// ----------------------------------------------------------- FLS at thread exit (D783)

// A static CRT frees its per-thread data at DLL_THREAD_DETACH, setting its
// FLS value to NULL: the exe's TLS callback does the same here.
static DWORD fls_index = FLS_OUT_OF_INDEXES;
// This test's threads, by a TLS value: 1 started, 2 its FLS callback ran.
static DWORD fls_mark = TLS_OUT_OF_INDEXES;
static volatile LONG fls_callbacks, fls_detach_sets, fls_detach_failed;
static volatile LONG fls_order = 0; // 1: the callback ran before the detach

static void WINAPI fls_callback(void *v) {
    if (v) {
        InterlockedIncrement(&fls_callbacks);
        TlsSetValue(fls_mark, (void *)2);
    }
}

static void NTAPI tls_callback(PVOID module, DWORD reason, PVOID reserved) {
    (void)module;
    (void)reserved;
    if (reason != DLL_THREAD_DETACH || fls_mark == TLS_OUT_OF_INDEXES)
        return;
    uintptr_t mark = (uintptr_t)TlsGetValue(fls_mark);
    if (!mark)
        return;
    if (fls_order == 0)
        fls_order = mark == 2 ? 1 : 2;
    if (FlsSetValue(fls_index, NULL))
        InterlockedIncrement(&fls_detach_sets);
    else
        InterlockedIncrement(&fls_detach_failed);
}

// Between the CRT's __xl_a and __xl_z; the reference to _tls_used links
// the CRT's TLS directory (tlssup), which nothing else here needs.
__attribute__((section(".CRT$XLM"), used)) static const PIMAGE_TLS_CALLBACK tls_callback_entry = tls_callback;
extern const IMAGE_TLS_DIRECTORY _tls_used;
__attribute__((used)) static const void *const tls_directory_ref = &_tls_used;

static DWORD WINAPI fls_thread(void *arg) {
    (void)arg;
    TlsSetValue(fls_mark, (void *)1);
    return FlsSetValue(fls_index, (void *)1) ? 0 : GetLastError();
}

static void fls_detach(void) {
    fls_index = FlsAlloc(fls_callback);
    fls_mark = TlsAlloc();
    if (fls_index == FLS_OUT_OF_INDEXES || fls_mark == TLS_OUT_OF_INDEXES) {
        FAIL("I-fls: FlsAlloc, TlsAlloc %lu", GetLastError());
        return;
    }
    // More threads than minwine once had room for (1024): each sets a value
    // and ends; the detach's NULL must not leave anything behind.
    enum { THREADS = 1100 };
    int failed = 0;
    DWORD first_error = 0;
    for (int i = 0; i < THREADS; i++) {
        HANDLE t = CreateThread(NULL, 0, fls_thread, NULL, 0, NULL);
        DWORD code = 1;
        if (!t || WaitForSingleObject(t, 10000) != WAIT_OBJECT_0 || !GetExitCodeThread(t, &code) || code) {
            if (!failed++)
                first_error = code;
        }
        if (t)
            CloseHandle(t);
    }
    printf("observe I-fls: at DLL_THREAD_DETACH the FLS callback %s\n",
           fls_order == 1 ? "has run" : fls_order == 2 ? "has not run" : "(no detach seen)");
    if (failed || fls_callbacks != THREADS || fls_detach_sets != THREADS || fls_detach_failed)
        FAIL("I-fls: %d of %d threads failed (first: error %lu), callbacks %ld, detach sets %ld, failed %ld", failed,
             THREADS, first_error, fls_callbacks, fls_detach_sets, fls_detach_failed);
    else
        printf("check I-fls: %d threads each set an FLS value, ran its callback and set NULL at detach\n", THREADS);
    DWORD m = fls_mark, i = fls_index;
    fls_mark = TLS_OUT_OF_INDEXES;
    TlsFree(m);
    fls_index = FLS_OUT_OF_INDEXES;
    FlsFree(i);
}

// ----------------------------------------------------------- COM security (D780)

static HRESULT security(void) {
    return CoInitializeSecurity(NULL, -1, NULL, NULL, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE, NULL,
                                EOAC_NONE, NULL);
}

static void com_security(void) {
    HRESULT none = security();
    char hb[64];
    printf("observe I-com: CoInitializeSecurity with no apartment %s\n", hr_name(none, hb, sizeof hb));
    HRESULT ci = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HRESULT first = security();
    HRESULT second = security();
    // Learn: once per process; RPC_E_TOO_LATE after that.
    // With no apartment: CO_E_NOTINITIALIZED (native run 48553838401, D784).
    if (FAILED(ci) || none != CO_E_NOTINITIALIZED || first != S_OK || second != RPC_E_TOO_LATE)
        FAIL("I-com: CoInitializeEx 0x%08lx; CoInitializeSecurity 0x%08lx, then 0x%08lx", (unsigned long)ci,
             (unsigned long)first, (unsigned long)second);
    else
        printf("check I-com: CoInitializeSecurity with no apartment CO_E_NOTINITIALIZED, then succeeds once, then "
               "RPC_E_TOO_LATE\n");
    if (SUCCEEDED(ci))
        CoUninitialize();
}

// The NULL arguments, last: Windows may fault on them.
// Run `body` under SEH: an access violation prints " faults (0xc0000005)"
// and the program goes on (D781: Windows' GetKeyboardLayoutNameA(NULL)
// faults, native run 48535403403).
#define PROBE(what, body)                                                                                            \
    do {                                                                                                             \
        printf("observe %s:", what);                                                                                 \
        fflush(stdout);                                                                                              \
        SetLastError(0);                                                                                             \
        __try {                                                                                                      \
            body;                                                                                                    \
        } __except (GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION ? EXCEPTION_EXECUTE_HANDLER                     \
                                                                     : EXCEPTION_CONTINUE_SEARCH) {                  \
            printf(" faults (an access violation)\n");                                                              \
        }                                                                                                            \
    } while (0)

static void nulls(void) {
    PROBE("I-shcd: a NULL path", {
        int r = SHCreateDirectoryExW(NULL, NULL, NULL);
        printf(" %d, error %lu\n", r, GetLastError());
    });
    // Windows faults (run 48535403403); so does minwine (D781).
    int faulted = 1;
    printf("check I-user32: GetKeyboardLayoutNameA(NULL)");
    fflush(stdout);
    __try {
        GetKeyboardLayoutNameA(NULL);
        faulted = 0;
    } __except (GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION ? EXCEPTION_EXECUTE_HANDLER
                                                                 : EXCEPTION_CONTINUE_SEARCH) {
    }
    printf(faulted ? " raises an access violation\n" : " returned\n");
    if (!faulted)
        FAIL("I-user32: GetKeyboardLayoutNameA(NULL) returned instead of faulting");
    PROBE("I-cpu: GetLogicalProcessorInformationEx with a NULL length", {
        BOOL b = GetLogicalProcessorInformationEx(RelationAll, NULL, NULL);
        DWORD e = GetLastError();
        printf(" %d, error %lu\n", b, e);
        // Native run 48553838401 (D784): FALSE and ERROR_INVALID_PARAMETER.
        if (b || e != ERROR_INVALID_PARAMETER)
            FAIL("I-cpu: GetLogicalProcessorInformationEx with a NULL length %d, error %lu (Windows: 0, 87)", b, e);
    });
    PROBE("I-user32: RegisterDeviceNotificationW with a NULL filter", {
        HDEVNOTIFY h = RegisterDeviceNotificationW(GetDesktopWindow(), NULL, 0);
        DWORD e = h ? 0 : GetLastError();
        printf(" %s, error %lu\n", h ? "a handle" : "NULL", e);
        // Native run 48553838401 (D784): NULL and ERROR_INVALID_PARAMETER.
        if (h || e != ERROR_INVALID_PARAMETER)
            FAIL("I-user32: RegisterDeviceNotificationW with a NULL filter: %s, error %lu (Windows: NULL, 87)",
                 h ? "a handle" : "NULL", e);
        if (h)
            UnregisterDeviceNotification(h);
    });
}

int main(void) {
    // Unbuffered, so a process that dies keeps every line it printed.
    setvbuf(stdout, NULL, _IONBF, 0);
    knowndlls();
    new_dlls();
    etw();
    psapi();
    dbghelp();
    msvcp();
    typeinfo();
    wfsopen();
    shcd();
    user32();
    cpu();
    sspi();
    connected();
    installed();
    com_security();
    locale_names();
    splitpath();
    crash_report();
    fls_detach();
    nulls();
    printf("%d failure(s)\n", failures);
    return failures;
}
