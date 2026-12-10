// level: crt
// link: advapi32 dbghelp hid xinput9_1_0 powrprof avrt cfgmgr32 user32 shell32
//
// M10 Witcher 3 (D769 to D778): what The Witcher 3's DX12 build and its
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
//                     loader's names (D778); its values are observed
//   check I-dll       hid's GUID (Learn), HidP_GetCaps on preparsed data
//                     that is not a collection's (Learn's status), the
//                     XInput 9.1.0 state call's documented results, the
//                     AvSetMm* association calls, the empty device ID list
//                     size; D778, from native run 48516471360: HidD_ on a
//                     file is ERROR_INVALID_PARAMETER, ProcessorInformation
//                     succeeds and 4 bytes are too small, the eight MMCSS
//                     task keys, the root device node is found,
//                     CM_MapCrToWin32Err is Windows' table; the power
//                     values' relations, the root's devinst and property
//                     and the Games task's values are observed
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
//                     with ERROR_FILENAME_EXCED_RANGE (Learn); which
//                     existing-directory code, forward slashes, the last
//                     error and a NULL path are observed
//   check I-user32    D775: DisableProcessWindowsGhosting returns (its last
//                     error is observed); GetKeyboardLayoutNameA is W's
//                     KLID as bytes; RegisterDeviceNotificationW for a
//                     window with witcher3.exe's filter (every interface
//                     class) gives a handle UnregisterDeviceNotification
//                     takes once; the second unregister, a bad window, bad
//                     flags, a volume filter, a handle filter with every
//                     class, and NULL buffers are observed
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
//                     execution speed; relations only (the runner's layout
//                     is never printed) for the RelationAll order, the
//                     cache order, a NUMA record's group count, the CPU set
//                     ids and indices, and the errors
//
// The NULL arguments come last, each line flushed first, since Windows may
// fault on them.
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
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <avrt.h>
#include <dbt.h>
#include <shlobj.h>
#include <cfgmgr32.h>
#include <dbghelp.h>
#include <evntprov.h>
#include <hidsdi.h>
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
    int listed = 0;
    for (size_t i = 0; i < sizeof known_names / sizeof *known_names; i++) {
        wchar_t data[64];
        DWORD type = 0, size = sizeof data;
        if (RegQueryValueExW(k, known_names[i], NULL, &type, (BYTE *)data, &size) == ERROR_SUCCESS && type == REG_SZ)
            listed++;
        else
            FAIL("I-knowndlls: the key has no REG_SZ %ls", known_names[i]);
    }
    RegCloseKey(k);
    if (listed == (int)(sizeof known_names / sizeof *known_names))
        printf("check I-knowndlls: the key lists the loader's KnownDLLs\n");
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
        if (!numbered)
            FAIL("I-dll: PROCESSOR_POWER_INFORMATION's Number is not the processor's index");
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
    printf("observe I-shcd: last error after success %lu, after an existing directory %lu, after a relative path "
           "%lu\n",
           made_le, again_le, rel_le);
    printf("observe I-shcd: an existing directory answers %d\n", again);
    swprintf(slash, MAX_PATH, L"%ls/m10_shcd/c/d", cwd);
    int fwd = SHCreateDirectoryExW(NULL, slash, NULL);
    swprintf(slash, MAX_PATH, L"%ls\\m10_shcd\\c\\d", cwd);
    printf("observe I-shcd: forward slashes answer %d, the directory exists: %s\n", fwd,
           GetFileAttributesW(slash) != INVALID_FILE_ATTRIBUTES ? "yes" : "no");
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

static HDEVNOTIFY observe_register(const char *what, HANDLE to, void *filter, DWORD flags) {
    SetLastError(0);
    HDEVNOTIFY h = RegisterDeviceNotificationW(to, filter, flags);
    printf("observe I-user32: RegisterDeviceNotificationW, %s: %s, error %lu\n", what, h ? "a handle" : "NULL",
           h ? 0 : GetLastError());
    if (h)
        UnregisterDeviceNotification(h);
    return h;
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
    observe_register("a bad window", (HANDLE)(uintptr_t)0x1234, &f, DEVICE_NOTIFY_ALL_INTERFACE_CLASSES);
    observe_register("flags 8", hwnd, &f, 8);
    DEV_BROADCAST_HDR vol = {sizeof(DEV_BROADCAST_VOLUME), DBT_DEVTYP_VOLUME, 0};
    observe_register("a volume filter", hwnd, &vol, 0);
    DEV_BROADCAST_HANDLE dh = {0};
    dh.dbch_size = sizeof dh;
    dh.dbch_devicetype = DBT_DEVTYP_HANDLE;
    dh.dbch_handle = GetStdHandle(STD_OUTPUT_HANDLE);
    observe_register("a handle filter with every class", hwnd, &dh, DEVICE_NOTIFY_ALL_INTERFACE_CLASSES);
    f.dbcc_size = 12;
    observe_register("a 12-byte interface filter", hwnd, &f, 0);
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
    int caches_seen = 0;
    for (DWORD at = 0; at < all_len;) {
        PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX r = (PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)(all + at);
        int seen = 0;
        for (int i = 0; i < n_order; i++)
            seen |= order[i] == (int)r->Relationship;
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
    printf("observe I-cpu: the caches are ordered by level first: %s; a NUMA record's group count %d\n",
           cache_level_first ? "yes" : "no", numa_groups);
    DWORD len;
    SetLastError(0);
    len = 0;
    BOOL bogus = GetLogicalProcessorInformationEx((LOGICAL_PROCESSOR_RELATIONSHIP)8, NULL, &len);
    printf("observe I-cpu: relationship 8: %d, error %lu\n", bogus, GetLastError());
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
    printf("observe I-cpu: SetThreadSelectedCpuSets with id 0: %d, error %lu\n", sel_bad, GetLastError());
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
    printf("observe I-cpu: SetThreadInformation with version 7: %d, error %lu; with 8 bytes: %d, error %lu\n", thr_bad,
           thr_bad_e, thr_len, GetLastError());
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

// The NULL arguments, last: Windows may fault on them.
static void nulls(void) {
    printf("observe I-shcd: a NULL path:");
    fflush(stdout);
    SetLastError(0);
    int r = SHCreateDirectoryExW(NULL, NULL, NULL);
    printf(" %d, error %lu\n", r, GetLastError());
    printf("observe I-user32: GetKeyboardLayoutNameA(NULL):");
    fflush(stdout);
    SetLastError(0);
    BOOL b = GetKeyboardLayoutNameA(NULL);
    printf(" %d, error %lu\n", b, GetLastError());
    printf("observe I-cpu: GetLogicalProcessorInformationEx with a NULL length:");
    fflush(stdout);
    SetLastError(0);
    b = GetLogicalProcessorInformationEx(RelationAll, NULL, NULL);
    printf(" %d, error %lu\n", b, GetLastError());
    printf("observe I-user32: RegisterDeviceNotificationW with a NULL filter:");
    fflush(stdout);
    SetLastError(0);
    HDEVNOTIFY h = RegisterDeviceNotificationW(GetDesktopWindow(), NULL, 0);
    printf(" %s, error %lu\n", h ? "a handle" : "NULL", h ? 0 : GetLastError());
    if (h)
        UnregisterDeviceNotification(h);
}

int main(void) {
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
    nulls();
    printf("%d failure(s)\n", failures);
    return failures;
}
