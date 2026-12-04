// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M4: the kernel32 exports the pinned Wine (11.20) lacks, looked up with
// GetProcAddress so the program links against any kernel32, and the
// documented Windows behaviour where Wine differs (invalid dates, reads in
// a locked range, path normalization, the UTC zone's names, the version's
// suite mask), and CreateFile2's and GlobalMemoryStatus's structures
// (D688 rule 13: covered before the typed-memory migration). Each check
// states the documented result; the program prints
// "FAIL <check>" for each one that does not hold and exits with the number
// of failures. The case has `oracle = no` (D49).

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

static int wsame(const WCHAR *a, const char *b) {
    while (*a && *a == (WCHAR)(unsigned char)*b)
        a++, b++;
    return *a == (WCHAR)(unsigned char)*b;
}

static HMODULE k32;

static FARPROC get(const char *name) {
    FARPROC p = GetProcAddress(k32, name);
    expect(name, p != 0);
    return p;
}

static void dates(void) {
    SYSTEMTIME bad = {2023, 2, 0, 29, 0, 0, 0, 0};
    FILETIME ft;
    SetLastError(0);
    expect("SystemTimeToFileTime refuses Feb 29 2023",
           !SystemTimeToFileTime(&bad, &ft) && GetLastError() == ERROR_INVALID_PARAMETER);
    SYSTEMTIME hour = {2024, 1, 0, 1, 24, 0, 0, 0};
    expect("SystemTimeToFileTime refuses hour 24", !SystemTimeToFileTime(&hour, &ft));
}

static void locks(void) {
    HANDLE a = CreateFileA("locked.txt", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                           CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, 0);
    HANDLE b = CreateFileA("locked.txt", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                           0, OPEN_EXISTING, 0, 0);
    expect("open locked.txt twice", a != INVALID_HANDLE_VALUE && b != INVALID_HANDLE_VALUE);
    DWORD n;
    char c[8];
    WriteFile(a, "12345678", 8, &n, 0);
    expect("LockFile", LockFile(a, 0, 0, 4, 0));
    SetFilePointer(b, 0, 0, FILE_BEGIN);
    SetLastError(0);
    expect("ReadFile in another handle's locked range fails",
           !ReadFile(b, c, 2, &n, 0) && GetLastError() == ERROR_LOCK_VIOLATION);
    SetFilePointer(b, 2, 0, FILE_BEGIN);
    SetLastError(0);
    expect("WriteFile in another handle's locked range fails",
           !WriteFile(b, "x", 1, &n, 0) && GetLastError() == ERROR_LOCK_VIOLATION);
    SetFilePointer(b, 4, 0, FILE_BEGIN);
    expect("ReadFile after the locked range", ReadFile(b, c, 2, &n, 0) && n == 2);
    SetFilePointer(a, 0, 0, FILE_BEGIN);
    expect("the owner reads its locked range", ReadFile(a, c, 2, &n, 0) && n == 2);
    expect("UnlockFile", UnlockFile(a, 0, 0, 4, 0));
    SetFilePointer(b, 0, 0, FILE_BEGIN);
    expect("ReadFile after UnlockFile", ReadFile(b, c, 2, &n, 0) && n == 2);
    CloseHandle(b);
    CloseHandle(a);
}

static void paths(void) {
    static char buf[MAX_PATH];
    GetFullPathNameA("a..\\b", sizeof buf, buf, 0);
    expect("a..\\b keeps both dots", same(buf, "C:\\work\\a..\\b"));
    GetFullPathNameA("/", sizeof buf, buf, 0);
    expect("/ is the current drive's root", same(buf, "C:\\"));
    GetFullPathNameA("C:\\a\\b.\\c", sizeof buf, buf, 0);
    expect("b. loses its dot", same(buf, "C:\\a\\b\\c"));
}

static void time_zone(void) {
    TIME_ZONE_INFORMATION tz;
    expect("GetTimeZoneInformation", GetTimeZoneInformation(&tz) == TIME_ZONE_ID_UNKNOWN);
    expect("UTC has no bias", tz.Bias == 0 && tz.StandardBias == 0 && tz.DaylightBias == 0);
    expect("UTC standard name", wsame(tz.StandardName, "Coordinated Universal Time"));
    expect("UTC daylight name", wsame(tz.DaylightName, "Coordinated Universal Time"));
    DYNAMIC_TIME_ZONE_INFORMATION d;
    GetDynamicTimeZoneInformation(&d);
    expect("UTC key name", wsame(d.TimeZoneKeyName, "UTC"));

    SYSTEMTIME st = {2024, 7, 0, 14, 10, 30, 0, 0}, local;
    BOOL(WINAPI * to_local)(const DYNAMIC_TIME_ZONE_INFORMATION *, const SYSTEMTIME *, SYSTEMTIME *) =
        (void *)get("SystemTimeToTzSpecificLocalTimeEx");
    BOOL(WINAPI * to_utc)(const DYNAMIC_TIME_ZONE_INFORMATION *, const SYSTEMTIME *, SYSTEMTIME *) =
        (void *)get("TzSpecificLocalTimeToSystemTimeEx");
    if (to_local && to_utc) {
        expect("SystemTimeToTzSpecificLocalTimeEx in UTC", to_local(0, &st, &local) && local.wHour == 10);
        expect("TzSpecificLocalTimeToSystemTimeEx in UTC", to_utc(0, &st, &local) && local.wMinute == 30);
    }
    BOOL(WINAPI * lft)(const TIME_ZONE_INFORMATION *, const FILETIME *, SYSTEMTIME *) =
        (void *)get("LocalFileTimeToLocalSystemTime");
    BOOL(WINAPI * lst)(const TIME_ZONE_INFORMATION *, const SYSTEMTIME *, FILETIME *) =
        (void *)get("LocalSystemTimeToLocalFileTime");
    if (lft && lst) {
        FILETIME ft;
        SYSTEMTIME back;
        expect("LocalSystemTimeToLocalFileTime", lst(&tz, &st, &ft));
        expect("LocalFileTimeToLocalSystemTime", lft(&tz, &ft, &back) && back.wDay == 14 && back.wMinute == 30);
    }
    BOOLEAN(WINAPI * redirect)(void) = (void *)get("IsTimeZoneRedirectionEnabled");
    if (redirect)
        expect("no time zone redirection", !redirect());
    BOOL(WINAPI * set_dtz)(const DYNAMIC_TIME_ZONE_INFORMATION *) = (void *)get("SetDynamicTimeZoneInformation");
    if (set_dtz) {
        SetLastError(0);
        expect("SetDynamicTimeZoneInformation needs a privilege",
               !set_dtz(&d) && GetLastError() == ERROR_PRIVILEGE_NOT_HELD);
    }
}

static void tls2(void) {
    LPVOID(WINAPI * tls_get2)(DWORD) = (void *)get("TlsGetValue2");
    PVOID(WINAPI * fls_get2)(DWORD) = (void *)get("FlsGetValue2");
    DWORD t = TlsAlloc(), f = FlsAlloc(0);
    TlsSetValue(t, (void *)0x77);
    FlsSetValue(f, (void *)0x88);
    if (tls_get2) {
        SetLastError(1234);
        expect("TlsGetValue2", tls_get2(t) == (void *)0x77);
        expect("TlsGetValue2 keeps the last error", GetLastError() == 1234);
    }
    if (fls_get2)
        expect("FlsGetValue2", fls_get2(f) == (void *)0x88);
    TlsFree(t);
    FlsFree(f);
}

static void console(void) {
    CONSOLE_HISTORY_INFO h;
    h.cbSize = sizeof h;
    BOOL(WINAPI * get_history)(CONSOLE_HISTORY_INFO *) = (void *)get("GetConsoleHistoryInfo");
    BOOL(WINAPI * set_history)(const CONSOLE_HISTORY_INFO *) = (void *)get("SetConsoleHistoryInfo");
    BOOL(WINAPI * selection)(CONSOLE_SELECTION_INFO *) = (void *)get("GetConsoleSelectionInfo");
    HRESULT(WINAPI * alloc_with)(void *, int *) = (void *)get("AllocConsoleWithOptions");
    // No console (D57): the calls fail as they do for a process without one.
    if (get_history) {
        SetLastError(0);
        expect("GetConsoleHistoryInfo without a console", !get_history(&h) && GetLastError() == ERROR_INVALID_HANDLE);
    }
    if (set_history) {
        SetLastError(0);
        expect("SetConsoleHistoryInfo without a console", !set_history(&h) && GetLastError() == ERROR_INVALID_HANDLE);
    }
    if (selection) {
        CONSOLE_SELECTION_INFO s;
        SetLastError(0);
        expect("GetConsoleSelectionInfo without a console", !selection(&s) && GetLastError() == ERROR_INVALID_HANDLE);
    }
    // AllocConsoleWithOptions: S_OK, a new console (1) or the one the
    // process has (2) (D655 item 3, console probe r1 alloc-options-*); a new
    // one is freed again.
    if (alloc_with) {
        int result = -1;
        expect("AllocConsoleWithOptions succeeds", alloc_with(0, &result) == S_OK);
        expect("AllocConsoleWithOptions result", result == 1 || result == 2);
        if (result == 1)
            expect("FreeConsole after AllocConsoleWithOptions", FreeConsole());
    }
}

static void unaligned(void) {
    static const WCHAR abc[] = L"abcba";
    int(WINAPI * len)(const WCHAR *) = (void *)get("uaw_lstrlenW");
    size_t(WINAPI * wlen)(const WCHAR *) = (void *)get("uaw_wcslen");
    WCHAR *(WINAPI * chr)(const WCHAR *, WCHAR) = (void *)get("uaw_wcschr");
    WCHAR *(WINAPI * rchr)(const WCHAR *, WCHAR) = (void *)get("uaw_wcsrchr");
    WCHAR *(WINAPI * cpy)(WCHAR *, const WCHAR *) = (void *)get("uaw_wcscpy");
    int(WINAPI * cmp)(const WCHAR *, const WCHAR *) = (void *)get("uaw_lstrcmpW");
    int(WINAPI * cmpi)(const WCHAR *, const WCHAR *) = (void *)get("uaw_lstrcmpiW");
    int(WINAPI * icmp)(const WCHAR *, const WCHAR *) = (void *)get("uaw_wcsicmp");
    if (!(len && wlen && chr && rchr && cpy && cmp && cmpi && icmp))
        return;
    static WCHAR copy[8];
    expect("uaw_lstrlenW", len(abc) == 5 && len(0) == 0);
    expect("uaw_wcslen", wlen(abc) == 5);
    expect("uaw_wcschr", chr(abc, 'b') == abc + 1 && chr(abc, 'z') == 0);
    expect("uaw_wcsrchr", rchr(abc, 'b') == abc + 3);
    expect("uaw_wcscpy", cpy(copy, abc) == copy && wsame(copy, "abcba"));
    expect("uaw_lstrcmpW", cmp(L"abc", L"abd") < 0 && cmp(L"b", L"a") > 0);
    expect("uaw_lstrcmpiW", cmpi(L"ABC", L"abc") == 0);
    expect("uaw_wcsicmp", icmp(L"ABC", L"abc") == 0 && icmp(L"a", L"B") < 0);
}

static void names(void) {
    static char name[MAX_COMPUTERNAME_LENGTH + 1], env[64];
    DWORD n = sizeof name;
    expect("GetComputerName", GetComputerNameA(name, &n) && n > 0);
    if (GetEnvironmentVariableA("COMPUTERNAME", env, sizeof env))
        expect("GetComputerName matches COMPUTERNAME", same(name, env));
    CPINFOEXA cp;
    expect("GetCPInfoEx", GetCPInfoExA(1252, 0, &cp) && cp.CodePage == 1252);
    expect("code page name", same(cp.CodePageName, "1252  (ANSI - Latin I)"));
    expect("GetCPInfoEx UTF-8", GetCPInfoExA(CP_UTF8, 0, &cp) && same(cp.CodePageName, "65001 (UTF-8)"));
}

// The suite masks a Windows 11 24H2 client reports (its run of
// m9_version_probe, D604): GetVersionExW and RtlGetVersion give
// VER_SUITE_SINGLEUSERTS (0x100), KUSER_SHARED_DATA.SuiteMask (at
// 0x7FFE02D0) also has VER_SUITE_TERMINAL (0x110); Server 2025's run r1
// shows the server's 0x190. The oracle's Wine reports 0 under its
// registry-set 10.0.26100, so the values are checked here and not printed
// in ntdll_m4 or k32_more (D602, D49).
typedef LONG(WINAPI *rtl_get_version_fn)(RTL_OSVERSIONINFOEXW *);

static void version_suite(void) {
    static OSVERSIONINFOEXW v = {sizeof v};
    expect("GetVersionExW", GetVersionExW((OSVERSIONINFOW *)&v));
    expect("GetVersionExW suite mask 0x100", v.wSuiteMask == VER_SUITE_SINGLEUSERTS);
    rtl_get_version_fn rtl = (rtl_get_version_fn)GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlGetVersion");
    expect("RtlGetVersion", rtl != 0);
    if (rtl) {
        static RTL_OSVERSIONINFOEXW r = {sizeof r};
        expect("RtlGetVersion succeeds", rtl(&r) == 0);
        expect("RtlGetVersion suite mask 0x100", r.wSuiteMask == VER_SUITE_SINGLEUSERTS);
    }
    expect("KUSER_SHARED_DATA suite mask 0x110",
           *(volatile const ULONG *)0x7FFE02D0 == (VER_SUITE_TERMINAL | VER_SUITE_SINGLEUSERTS));
}

// CREATEFILE2_EXTENDED_PARAMETERS (32 bytes): each documented member
// reaches the file (Learn, CreateFile2 and CREATEFILE2_EXTENDED_PARAMETERS:
// dwFileAttributes, dwFileFlags, lpSecurityAttributes). Documented
// relations, no native run. The attribute is FILE_ATTRIBUTE_READONLY:
// minwine keeps no hidden, system or temporary attribute (D58, D302).
static void create_file2(void) {
    _Static_assert(sizeof(CREATEFILE2_EXTENDED_PARAMETERS) == 32, "CREATEFILE2_EXTENDED_PARAMETERS is 32 bytes");
    static const WCHAR name[] = L"create2.txt";
    CREATEFILE2_EXTENDED_PARAMETERS x;
    x.dwSize = sizeof x;
    x.dwFileAttributes = FILE_ATTRIBUTE_READONLY;
    x.dwFileFlags = 0;
    x.dwSecurityQosFlags = 0;
    x.lpSecurityAttributes = 0;
    x.hTemplateFile = 0;
    HANDLE h = CreateFile2(name, GENERIC_WRITE, 0, CREATE_NEW, &x);
    expect("CreateFile2 with dwFileAttributes", h != INVALID_HANDLE_VALUE);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
    DWORD a = GetFileAttributesW(name);
    expect("CreateFile2 dwFileAttributes: read-only", a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_READONLY));
    SetFileAttributesW(name, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(name);
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    x.dwFileAttributes = FILE_ATTRIBUTE_NORMAL;
    x.dwFileFlags = FILE_FLAG_DELETE_ON_CLOSE;
    x.lpSecurityAttributes = &sa;
    h = CreateFile2(name, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_DELETE, CREATE_NEW, &x);
    expect("CreateFile2 with dwFileFlags and lpSecurityAttributes", h != INVALID_HANDLE_VALUE);
    if (h == INVALID_HANDLE_VALUE)
        return;
    a = GetFileAttributesW(name);
    expect("CreateFile2 dwFileAttributes: not read-only",
           a != INVALID_FILE_ATTRIBUTES && !(a & FILE_ATTRIBUTE_READONLY));
    DWORD f = 0;
    expect("CreateFile2 lpSecurityAttributes: inheritable",
           GetHandleInformation(h, &f) && (f & HANDLE_FLAG_INHERIT));
    CloseHandle(h);
    SetLastError(0);
    expect("CreateFile2 dwFileFlags: deleted on close",
           GetFileAttributesW(name) == INVALID_FILE_ATTRIBUTES && GetLastError() == ERROR_FILE_NOT_FOUND);
    // No extended parameters: an ordinary file, not inheritable.
    h = CreateFile2(name, GENERIC_WRITE, 0, CREATE_ALWAYS, 0);
    expect("CreateFile2 without extended parameters", h != INVALID_HANDLE_VALUE);
    if (h != INVALID_HANDLE_VALUE) {
        f = HANDLE_FLAG_INHERIT;
        expect("CreateFile2 without extended parameters: not inheritable",
               GetHandleInformation(h, &f) && !(f & HANDLE_FLAG_INHERIT));
        CloseHandle(h);
    }
    DeleteFileW(name);
}

// MEMORYSTATUS (56 bytes on x64): GlobalMemoryStatus sets dwLength
// itself (Learn, MEMORYSTATUS), and its members describe the same memory
// as GlobalMemoryStatusEx's (Learn, GlobalMemoryStatus: on x64 SIZE_T
// holds them, so no -1 overflow). The totals are fixed; the available
// amounts may move between the calls, so they are only bounded by their
// totals. Documented relations, no native run.
static void memory_status(void) {
    _Static_assert(sizeof(MEMORYSTATUS) == 56, "MEMORYSTATUS is 56 bytes on x64");
    static struct {
        MEMORYSTATUS m;
        unsigned char guard[16];
    } s;
    unsigned char *b = (unsigned char *)&s;
    for (unsigned i = 0; i < sizeof s; i++)
        b[i] = 0xA5;
    GlobalMemoryStatus(&s.m);
    MEMORYSTATUSEX x;
    x.dwLength = sizeof x;
    expect("GlobalMemoryStatusEx", GlobalMemoryStatusEx(&x));
    expect("GlobalMemoryStatus dwLength 56", s.m.dwLength == 56);
    expect("GlobalMemoryStatus dwMemoryLoad", s.m.dwMemoryLoad <= 100);
    expect("GlobalMemoryStatus dwTotalPhys", s.m.dwTotalPhys == x.ullTotalPhys);
    expect("GlobalMemoryStatus dwAvailPhys", s.m.dwAvailPhys <= s.m.dwTotalPhys);
    expect("GlobalMemoryStatus dwTotalPageFile", s.m.dwTotalPageFile == x.ullTotalPageFile);
    expect("GlobalMemoryStatus dwAvailPageFile", s.m.dwAvailPageFile <= s.m.dwTotalPageFile);
    expect("GlobalMemoryStatus dwTotalVirtual", s.m.dwTotalVirtual == x.ullTotalVirtual);
    expect("GlobalMemoryStatus dwAvailVirtual",
           s.m.dwAvailVirtual != 0 && s.m.dwAvailVirtual <= s.m.dwTotalVirtual);
    int kept = 1;
    for (unsigned i = 0; i < sizeof s.guard; i++)
        kept &= s.guard[i] == 0xA5;
    expect("GlobalMemoryStatus writes 56 bytes", kept);
}

void entry(void) {
    k32 = GetModuleHandleA("kernel32.dll");
    dates();
    locks();
    paths();
    time_zone();
    tls2();
    console();
    unaligned();
    names();
    version_suite();
    create_file2();
    memory_status();
    out(failures ? "failures\n" : "all checks passed\n");
    ExitProcess(failures);
}
