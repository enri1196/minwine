// level: crt
// cflags: -D_WIN32_WINNT=0x0A00 -DPSAPI_VERSION=2
//
// kernel32's process status functions of D1118: the working set, the names
// of mapped files and of the process's image, Toolhelp32ReadProcessMemory,
// drivers, page files and the working-set watch.
//
// Without an argument it prints what Learn documents and Wine gives alike
// (case m11_k32_psapi, a golden). With `selfcheck` it checks itself what
// Learn or Windows Server 2025 (run 51620172278, D1159) has and Wine does not,
// and minwine's own limits (case m11_k32_psapi_selfcheck).
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
// After windows.h.
#include <psapi.h>
#include <tlhelp32.h>

#define PAGE 4096

static HANDLE me;

static const char *yes(int ok) {
    return ok ? "yes" : "no";
}

static int ends(const WCHAR *w, const WCHAR *tail) {
    size_t n = wcslen(w), m = wcslen(tail);
    return n >= m && _wcsicmp(w + n - m, tail) == 0;
}

static HANDLE limited(DWORD access) {
    return OpenProcess(access, FALSE, GetCurrentProcessId());
}

// The page at `p` in the working set: its block, 0 when it is not listed.
static ULONG_PTR listed(const void *p) {
    ULONG_PTR found = 0;
    for (DWORD cb = 1 << 20;; cb *= 2) {
        PSAPI_WORKING_SET_INFORMATION *ws = VirtualAlloc(NULL, cb, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if (!ws)
            return 0;
        BOOL ok = QueryWorkingSet(me, ws, cb);
        DWORD e = GetLastError();
        for (ULONG_PTR i = 0; ok && i < ws->NumberOfEntries; i++)
            if (ws->WorkingSetInfo[i].VirtualPage == (ULONG_PTR)p / PAGE)
                found = ws->WorkingSetInfo[i].Flags;
        VirtualFree(ws, 0, MEM_RELEASE);
        if (ok || e != ERROR_BAD_LENGTH)
            return found;
    }
}

static void working_set(void) {
    char *p = VirtualAlloc(NULL, 3 * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    p[0] = 1;
    p[PAGE] = 1;
    DWORD old;
    VirtualProtect(p + PAGE, PAGE, PAGE_READONLY, &old);
    PSAPI_WORKING_SET_EX_INFORMATION ex[3] = {{p + 9}, {p + PAGE}, {p + 2 * PAGE}};
    printf("Ex: %d\n", QueryWorkingSetEx(me, ex, sizeof(ex)));
    for (int i = 0; i < 3; i++)
        printf("  valid %u, protection %u, shared %u\n", (unsigned)ex[i].VirtualAttributes.Valid,
               ex[i].VirtualAttributes.Valid ? (unsigned)ex[i].VirtualAttributes.Win32Protection : 0,
               ex[i].VirtualAttributes.Valid ? (unsigned)ex[i].VirtualAttributes.Shared : 0);
    VirtualFree(p, 0, MEM_RELEASE);
    printf("emptied: %d\n", EmptyWorkingSet(me));
}

static const WCHAR device[] = L"\\Device\\HarddiskVolume";

static void names(void) {
    WCHAR w[1024];
    char a[1024];
    DWORD n = GetMappedFileNameW(me, (char *)GetModuleHandleW(L"kernel32.dll") + 0x1234, w, 1024);
    printf("a module: its file %s, length %s\n", yes(ends(w, L"\\system32\\kernel32.dll")), yes(n == wcslen(w)));
    DWORD m = GetMappedFileNameA(me, GetModuleHandleW(L"kernel32.dll"), a, sizeof(a));
    printf("ANSI: length %s\n", yes(m == n && m == strlen(a)));

    n = GetProcessImageFileNameW(me, w, 1024);
    printf("the image: device path %s, its file %s, length %s\n", yes(!wcsncmp(w, device, wcslen(device))),
           yes(ends(w, L"\\m11_k32_psapi.exe")), yes(n == wcslen(w)));
    m = GetProcessImageFileNameA(me, a, sizeof(a));
    printf("ANSI: length %s\n", yes(m == n && m == strlen(a)));
    SetLastError(0);
    m = GetProcessImageFileNameW(me, w, 5);
    printf("a small buffer: %lu, error %lu\n", m, GetLastError());
    SetLastError(0);
    m = GetProcessImageFileNameW((HANDLE)0x1230, w, 1024);
    printf("a bad handle: %lu, error %lu\n", m, GetLastError());

    WCHAR dir[MAX_PATH], path[MAX_PATH];
    GetTempPathW(MAX_PATH, dir);
    GetTempFileNameW(dir, L"map", 0, path);
    HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    DWORD done;
    WriteFile(f, "mapped", 6, &done, NULL);
    HANDLE s = CreateFileMappingW(f, NULL, PAGE_READONLY, 0, 0, NULL);
    char *v = MapViewOfFile(s, FILE_MAP_READ, 0, 0, 0);
    n = GetMappedFileNameW(me, v + 3, w, 1024);
    printf("a view: its file %s\n", yes(n && ends(w, wcsrchr(path, L'\\'))));
    UnmapViewOfFile(v);
    CloseHandle(s);
    CloseHandle(f);
}

static void read_memory(void) {
    static const char text[] = "remembered";
    char b[sizeof(text)] = {0};
    SIZE_T n = 0;
    BOOL ok = Toolhelp32ReadProcessMemory(GetCurrentProcessId(), text, b, sizeof(b), &n);
    printf("read by id: %d, %u bytes, equal %s\n", ok, (unsigned)n, yes(!strcmp(b, text)));
    memset(b, 0, sizeof(b));
    ok = Toolhelp32ReadProcessMemory(0, text, b, sizeof(b), &n);
    printf("id 0: %d, %u bytes, equal %s\n", ok, (unsigned)n, yes(!strcmp(b, text)));
}

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static BOOL CALLBACK page_file(LPVOID context, PENUM_PAGE_FILE_INFORMATION info, LPCWSTR name) {
    (void)info;
    (void)name;
    ++*(int *)context;
    return TRUE;
}

#define FAILS(call, error) (SetLastError(0), !(call) && GetLastError() == (error))

static int selfcheck(void) {
    WCHAR w[1024];
    char a[8];
    void *k32 = GetModuleHandleW(L"kernel32.dll");

    char *q = VirtualAlloc(NULL, 3 * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    q[0] = q[PAGE] = 1;
    VirtualProtect(q + PAGE, PAGE, PAGE_READONLY, &old);
    PSAPI_WORKING_SET_BLOCK b0 = {listed(q)}, b1 = {listed(q + PAGE)};
    check("a written page is listed", b0.Flags && b0.Protection == 4 && !b0.Shared);
    check("a read-only page is listed", b1.Flags && b1.Protection == 1);
    check("an untouched page is not", !listed(q + 2 * PAGE));
    PSAPI_WORKING_SET_INFORMATION one = {0};
    check("room for one page", FAILS(QueryWorkingSet(me, &one, sizeof(one)), ERROR_BAD_LENGTH) &&
                                   one.NumberOfEntries > 1);

    check("a mapped name is a device path",
          GetMappedFileNameW(me, k32, w, 1024) && !wcsncmp(w, device, wcslen(device)));
    // Learn: a name that does not fit is truncated and nSize returned.
    memset(w, 0xff, sizeof(w));
    SetLastError(0);
    check("a mapped name cut", GetMappedFileNameW(me, k32, w, 8) == 8 && GetLastError() == ERROR_INSUFFICIENT_BUFFER &&
                                   !wcscmp(w, L"\\Device") && w[8] == 0xffff);
    SetLastError(0);
    check("a mapped name cut, ANSI", GetMappedFileNameA(me, k32, a, 8) == 8 &&
                                         GetLastError() == ERROR_INSUFFICIENT_BUFFER && !strcmp(a, "\\Device"));
    char *p = VirtualAlloc(NULL, PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    check("private memory has no file", FAILS(GetMappedFileNameW(me, p, w, 1024), ERROR_UNEXP_NET_ERR));
    HANDLE s = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, PAGE, NULL);
    void *v = MapViewOfFile(s, FILE_MAP_READ, 0, 0, 0);
    check("nor has a pagefile section", FAILS(GetMappedFileNameW(me, v, w, 1024), ERROR_FILE_INVALID));

    // Learn: the rights each function needs.
    HANDLE low = limited(PROCESS_QUERY_LIMITED_INFORMATION);
    PSAPI_WORKING_SET_EX_INFORMATION ex = {p};
    check("rights: the working set", FAILS(QueryWorkingSet(low, w, sizeof(w)), ERROR_ACCESS_DENIED));
    check("rights: Ex", FAILS(QueryWorkingSetEx(low, &ex, sizeof(ex)), ERROR_ACCESS_DENIED));
    check("rights: a mapped name", FAILS(GetMappedFileNameW(low, k32, w, 1024), ERROR_ACCESS_DENIED));
    check("rights: emptying", FAILS(EmptyWorkingSet(low), ERROR_ACCESS_DENIED));
    check("rights: the image name", GetProcessImageFileNameW(low, w, 1024) > 0);
    CloseHandle(low);
    HANDLE full = limited(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_SET_QUOTA);
    check("a real handle", QueryWorkingSetEx(full, &ex, sizeof(ex)) && EmptyWorkingSet(full) &&
                               GetMappedFileNameW(full, k32, w, 1024) > 0);
    CloseHandle(full);
    // What is left of the length after the last whole entry is not looked at.
    PSAPI_WORKING_SET_EX_INFORMATION two[2] = {{p}, {p}};
    two[1].VirtualAttributes.Flags = 0x5a;
    check("Ex: half an entry", QueryWorkingSetEx(me, two, sizeof ex * 3 / 2) && two[1].VirtualAttributes.Flags == 0x5a);
    check("Ex: less than an entry", FAILS(QueryWorkingSetEx(me, &ex, sizeof ex - 1), ERROR_BAD_LENGTH));
    check("Ex: nothing asked", FAILS(QueryWorkingSetEx(me, &ex, 0), ERROR_BAD_LENGTH));
    check("Ex: NULL", FAILS(QueryWorkingSetEx(me, NULL, sizeof ex), ERROR_NOACCESS));

    // An image's page is shared until this process writes to it.
    char *code = (char *)k32 + PAGE;
    ex.VirtualAddress = code;
    volatile char c = *(volatile char *)code;
    // A debug build's 32-bit kernel32 does not fit at its base, so it is a
    // relocated copy there (D1154).
    check("an image's page",
          QueryWorkingSetEx(me, &ex, sizeof(ex)) && ex.VirtualAttributes.Valid &&
              (sizeof(void *) == 4 || (ex.VirtualAttributes.Shared && ex.VirtualAttributes.ShareCount >= 1)));
    VirtualProtect(code, 1, PAGE_EXECUTE_READWRITE, &old);
    *(volatile char *)code = c;
    VirtualProtect(code, 1, old, &old);
    check("a private copy of it", QueryWorkingSetEx(me, &ex, sizeof(ex)) && ex.VirtualAttributes.Valid &&
                                      !ex.VirtualAttributes.Shared && !ex.VirtualAttributes.ShareCount);

    char b[8];
    SIZE_T n = 9;
    check("reading no process", FAILS(Toolhelp32ReadProcessMemory(0x7ffffff0, a, b, 8, &n), ERROR_INVALID_PARAMETER));
    check("reading no memory", FAILS(Toolhelp32ReadProcessMemory(0, NULL, b, 8, &n), ERROR_PARTIAL_COPY) && n == 0);

    // What minwine does not have: real errors, nothing invented.
    LPVOID driver;
    DWORD needed = 9;
    int files = 0;
    check("no drivers", FAILS(EnumDeviceDrivers(&driver, sizeof(driver), &needed), ERROR_NOT_SUPPORTED) && !needed);
    check("no driver's name", FAILS(GetDeviceDriverBaseNameW(k32, w, 1024), ERROR_INVALID_HANDLE) &&
                                  FAILS(GetDeviceDriverBaseNameA(k32, a, 8), ERROR_INVALID_HANDLE) &&
                                  FAILS(GetDeviceDriverFileNameW(k32, w, 1024), ERROR_INVALID_HANDLE) &&
                                  FAILS(GetDeviceDriverFileNameA(k32, a, 8), ERROR_INVALID_HANDLE));
    check("no page files", EnumPageFilesW(page_file, &files) && files == 0);
    PSAPI_WS_WATCH_INFORMATION watch;
    PSAPI_WS_WATCH_INFORMATION_EX watch_ex;
    // (mingw-w64 declares the size of GetWsChangesEx, a pointer, as a DWORD.)
    // There is no watch, and the changes of a process without one are
    // Windows' ERROR_GEN_FAILURE.
    check("no working-set watch", FAILS(InitializeProcessForWsWatch(me), ERROR_NOT_SUPPORTED) &&
                                      FAILS(GetWsChanges(me, &watch, sizeof(watch)), ERROR_GEN_FAILURE) &&
                                      FAILS(GetWsChangesEx(me, &watch_ex, 0), ERROR_GEN_FAILURE));
    // psapi.dll has every one of them by its own name (D832).
    static const char *const old_names[] = {
        "EmptyWorkingSet",          "EnumDeviceDrivers",        "EnumPageFilesA",
        "EnumPageFilesW",           "GetDeviceDriverBaseNameA", "GetDeviceDriverBaseNameW",
        "GetDeviceDriverFileNameA", "GetDeviceDriverFileNameW", "GetMappedFileNameA",
        "GetMappedFileNameW",       "GetProcessImageFileNameA", "GetProcessImageFileNameW",
        "GetWsChanges",             "GetWsChangesEx",           "InitializeProcessForWsWatch",
        "QueryWorkingSet",          "QueryWorkingSetEx"};
    HMODULE ps = LoadLibraryW(L"psapi.dll");
    int have = 0;
    for (unsigned i = 0; i < ARRAYSIZE(old_names); i++) have += GetProcAddress(ps, old_names[i]) != NULL;
    check("psapi.dll has them", have == ARRAYSIZE(old_names));
    typedef DWORD(WINAPI * mapped_name)(HANDLE, LPVOID, LPSTR, DWORD);
    mapped_name mapped = (mapped_name)(void *)GetProcAddress(ps, "GetMappedFileNameA");
    char m1[1024], m2[1024];
    check("psapi.dll's mapped name", mapped && mapped(me, k32, m1, 1024) && GetMappedFileNameA(me, k32, m2, 1024) &&
                                         !strcmp(m1, m2));
    printf("m11 k32 psapi: %s\n", fails ? "fail" : "pass");
    return fails;
}

int main(int argc, char **argv) {
    me = GetCurrentProcess();
    if (argc > 1 && strcmp(argv[1], "selfcheck") == 0)
        return selfcheck();
    working_set();
    names();
    read_memory();
    return 0;
}
