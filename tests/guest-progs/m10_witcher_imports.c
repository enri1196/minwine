// level: crt
// link: advapi32 dbghelp hid xinput9_1_0 powrprof avrt cfgmgr32
//
// M10 Witcher 3 (D769 to D774): what The Witcher 3's DX12 build and its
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
//                     under another name is; the KnownDLLs key's names are
//                     observed
//   check I-dll       hid's GUID (Learn), HidP_GetCaps on preparsed data
//                     that is not a collection's (Learn's status), the
//                     XInput 9.1.0 state call's documented results, the
//                     AvSetMm* association calls, the empty device ID list
//                     size; the HidD_, power, devnode and CONFIGRET mapping
//                     answers and the MMCSS task names are observed
//   check I-etw       EventRegister gives a handle, EventWrite on it
//                     succeeds, EventEnabled is FALSE with no session,
//                     EventUnregister succeeds; a stale handle is observed
//   check I-psapi     K32EnumProcesses lists this process; the module list
//                     starts with this program and holds kernel32; the base
//                     name, file name and MODULEINFO of this program and
//                     kernel32; the memory counters' sizes; ReadProcessMemory
//                     of this process's memory (Learn); unreadable memory is
//                     observed
//   check I-dbghelp   SymSetOptions/SymGetOptions, SymInitialize,
//                     SymGetModuleBase64 and SymFunctionTableAccess64 of
//                     this program's code, StackWalk64 from
//                     RtlCaptureContext reaching main's caller, SymFromAddr
//                     naming an export, EnumerateLoadedModules64 against the
//                     module list, SymCleanup; the default options and the
//                     line and stale-handle answers are observed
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
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. NTSTATUS values print as their names, or an unknown one
// as its fields (statusname.h).
#define INITGUID
#define PSAPI_VERSION 2
#include <errno.h>
#include <share.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <avrt.h>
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

// The names under a key of HKLM, values or subkeys, as "observe" lines.
static void observe_key(const char *what, const wchar_t *path, int subkeys) {
    HKEY k;
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &k);
    if (r != ERROR_SUCCESS) {
        printf("observe %s: the key does not open (%ld)\n", what, r);
        return;
    }
    for (DWORD i = 0;; i++) {
        wchar_t name[256];
        DWORD len = 256;
        r = subkeys ? RegEnumKeyExW(k, i, name, &len, NULL, NULL, NULL, NULL)
                    : RegEnumValueW(k, i, name, &len, NULL, NULL, NULL, NULL);
        if (r != ERROR_SUCCESS)
            break;
        printf("observe %s: %ls\n", what, name);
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
    observe_key("I-knowndlls key", L"SYSTEM\\CurrentControlSet\\Control\\Session Manager\\KnownDLLs", 0);
}

// ----------------------------------------------------------- the new DLLs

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
    printf("observe I-dll: a file's HidD_GetAttributes %d error %lu, HidD_GetPreparsedData %d error %lu\n", ha, hae, hp,
           hpe);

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
    printf("observe I-dll: CallNtPowerInformation(ProcessorInformation) %s, with 4 bytes %s\n", nt_status_name(ps),
           nt_status_name(ps_short));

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
    observe_key("I-dll mmcss task",
                L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile\\Tasks", 1);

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
    printf("observe I-dll: CM_Locate_DevNodeW(root) %lu; CM_Get_DevNode_PropertyW(devinst 0) %lu\n", cl, cp);
    for (CONFIGRET cr = 0; cr <= 0x3B; cr++)
        printf("observe I-dll: CM_MapCrToWin32Err(0x%02lx) %lu\n", cr, CM_MapCrToWin32Err(cr, 0xDEAD));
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
    printf("observe I-psapi: GetModuleBaseNameA into 5 chars gives %lu \"%.5s\"\n", cn, cut);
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
    printf("observe I-psapi: ReadProcessMemory of address 0x10: %d error %lu, %zu bytes\n", rn, GetLastError(),
           (size_t)got);
    // Across the end of a committed page into a reserved one.
    char *r = VirtualAlloc(NULL, 0x2000, MEM_RESERVE, PAGE_NOACCESS);
    if (r && VirtualAlloc(r, 0x1000, MEM_COMMIT, PAGE_READWRITE)) {
        SetLastError(0);
        got = 7;
        BOOL rp = ReadProcessMemory(GetCurrentProcess(), r + 0xFF0, dst, 32, &got);
        printf("observe I-psapi: ReadProcessMemory across a page's end: %d error %lu, %zu bytes\n", rp, GetLastError(),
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
    printf("observe I-dbghelp: the options before SymSetOptions 0x%lx\n", SymGetOptions());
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

int main(void) {
    knowndlls();
    new_dlls();
    etw();
    psapi();
    dbghelp();
    msvcp();
    typeinfo();
    wfsopen();
    printf("%d failure(s)\n", failures);
    return failures;
}
