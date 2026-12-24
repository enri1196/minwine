// level: kernel32-only
// arch: x86
// link: user32 gdi32 shell32
//
// M11 WoW64 slice 4 (D1136): `m11_shell_files` built for x86, whose
// SHFILEOPSTRUCT is packed (30 bytes) and SHFILEINFOW 692 bytes, and what
// only a 32-bit program has or does:
//
//   only32   the Interlocked functions kernel32 exports on x86 alone;
//            SHFOLDER.DLL loaded by its System32 path, which is SysWOW64's
//            file; a program that calls NULL ends with 0xC0000005

#define ONLY32
#include "m11_shell_files.c"
#include <stddef.h>

typedef LONG(WINAPI *exchange_fn)(LONG volatile *, LONG);
typedef LONG(WINAPI *step_fn)(LONG volatile *);
typedef LONG(WINAPI *compare_fn)(LONG volatile *, LONG, LONG);
typedef LONGLONG(WINAPI *compare64_fn)(LONGLONG volatile *, LONGLONG, LONGLONG);
typedef HRESULT(WINAPI *folder_fn)(HWND, int, HANDLE, DWORD, WCHAR *);

static void crash_here(void) {
    // The first argument of a second run of this program.
    const WCHAR *c = GetCommandLineW();
    if (c[lstrlenW(c) - 1] == L'!') {
        void (*volatile nothing)(void) = 0;
        nothing();
    }
}

static void only32(void) {
    crash_here();
    check("only32.sizes", sizeof(SHFILEOPSTRUCTW) == 30 && sizeof(SHFILEINFOW) == 692 &&
                              offsetof(SHFILEOPSTRUCTW, fAnyOperationsAborted) == 18);
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    LONG v = 5;
    LONGLONG w = 0x500000006;
    exchange_fn exchange = (exchange_fn)(void *)GetProcAddress(k, "InterlockedExchange");
    exchange_fn add = (exchange_fn)(void *)GetProcAddress(k, "InterlockedExchangeAdd");
    step_fn up = (step_fn)(void *)GetProcAddress(k, "InterlockedIncrement");
    step_fn down = (step_fn)(void *)GetProcAddress(k, "InterlockedDecrement");
    compare_fn compare = (compare_fn)(void *)GetProcAddress(k, "InterlockedCompareExchange");
    compare64_fn compare64 = (compare64_fn)(void *)GetProcAddress(k, "InterlockedCompareExchange64");
    check("only32.interlocked", exchange && add && up && down && compare && exchange(&v, 7) == 5 && add(&v, 3) == 7 &&
                                    up(&v) == 11 && down(&v) == 10 && compare(&v, 1, 9) == 10 && v == 10 &&
                                    compare(&v, 1, 10) == 10 && v == 1);
    check("only32.interlocked64", compare64 && compare64(&w, 9, 0x500000006) == 0x500000006 && w == 9);

    WCHAR path[MAX_PATH], a[MAX_PATH], b[MAX_PATH];
    GetSystemDirectoryW(path, MAX_PATH);
    lstrcatW(path, L"\\SHFOLDER.dll");
    HMODULE f = LoadLibraryExW(path, 0, LOAD_WITH_ALTERED_SEARCH_PATH);
    folder_fn folder = (folder_fn)(void *)GetProcAddress(f, "SHGetFolderPathW");
    a[0] = b[0] = 0;
    // CSIDL_WINDOWS.
    check("only32.shfolder", f && folder && folder(0, 0x24, 0, 0, a) == S_OK && lstrcmpiW(a, L"C:\\Windows") == 0);
    FreeLibrary(f);

    WCHAR line[2 * MAX_PATH];
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    GetModuleFileNameW(0, b, MAX_PATH);
    lstrcpyW(line, L"\"");
    lstrcatW(line, b);
    lstrcatW(line, L"\" !");
    DWORD code = 0;
    BOOL ran = CreateProcessW(b, line, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    if (ran) {
        WaitForSingleObject(pi.hProcess, 20000);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    check("only32.crash", ran && code == 0xC0000005);
}
