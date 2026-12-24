// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1121): regsvr32.exe, silently, on m11_regsvr32_dll.dll and its
// 32-bit twin m11_wow64_regsvr32_dll.dll beside this program.
//
//   entries  DllRegisterServer; /u: DllUnregisterServer; /i:text: DllInstall
//            after it, with the text; /n /i: DllInstall alone; /u /i: first
//            DllInstall(FALSE)
//   codes    0; 1 a wrong command line; 3 no such DLL; 4 no such entry
//            point; 5 a registration that fails
//   widths   the 64-bit regsvr32 given the 32-bit DLL, and the 32-bit one
//            in SysWOW64 given the 64-bit DLL, each run the other
//   images   (32-bit) a program CreateProcess starts as System32's is
//            SysWOW64's, as Sysnative's System32's
//
// Self-checking, from Learn and Raymond Chen's list of the exit codes.
#include <windows.h>
#include "nocrt32.h"

static HANDLE out;
static int fails;
static WCHAR dir[MAX_PATH];

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

#define KEY L"Software\\m11_regsvr32"

// Run `program options "dir\dll"`: its exit code, with the log compared.
static DWORD run(const WCHAR *program, const WCHAR *options, const WCHAR *dll) {
    WCHAR line[1000];
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0xDEAD;
    lstrcpyW(line, program);
    lstrcatW(line, L" /s ");
    lstrcatW(line, options);
    if (dll) {
        lstrcatW(line, L" \"");
        lstrcatW(line, dir);
        lstrcatW(line, dll);
        lstrcatW(line, L"\"");
    }
    RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, L"log");
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
        return 1000 + GetLastError();
    if (WaitForSingleObject(pi.hProcess, 20000) == WAIT_OBJECT_0)
        GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

static BOOL logged(const WCHAR *want) {
    WCHAR log[200] = L"";
    DWORD n = sizeof log;
    RegGetValueW(HKEY_CURRENT_USER, KEY, L"log", RRF_RT_REG_SZ, NULL, log, &n);
    return lstrcmpW(log, want) == 0;
}

#ifdef _M_IX86
// Does `image`, started, find itself at `want`? It is a copy of this
// program, which records its name.
static BOOL starts(const WCHAR *image, const WCHAR *want) {
    WCHAR line[] = L"m11_twin --name";
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, L"log");
    if (!CreateProcessW(image, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
        return FALSE;
    WaitForSingleObject(pi.hProcess, 20000);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return logged(want);
}

static void images(const WCHAR *self) {
    const WCHAR *sys = L"C:\\Windows\\System32\\m11_twin.exe", *wow = L"C:\\Windows\\SysWOW64\\m11_twin.exe";
    const WCHAR *native = L"C:\\Windows\\Sysnative\\m11_twin.exe";
    void *old;
    check("copies", CopyFileW(self, native, FALSE) && CopyFileW(self, sys, FALSE));
    check("System32 is SysWOW64", starts(sys, wow));
    check("Sysnative is System32", starts(native, sys));
    check("redirection off", Wow64DisableWow64FsRedirection(&old));
    check("System32 is System32", starts(sys, sys));
    check("copies deleted", DeleteFileW(wow) && DeleteFileW(sys));
}
#endif

void entry(void) {
    const WCHAR *r64 = L"C:\\Windows\\System32\\regsvr32.exe", *r32 = L"C:\\Windows\\SysWOW64\\regsvr32.exe";
    const WCHAR *d64 = L"m11_regsvr32_dll.dll", *d32 = L"m11_wow64_regsvr32_dll.dll";
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    WCHAR *file;
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    GetFullPathNameW(self, MAX_PATH, dir, &file);
    *file = 0;
#ifdef _M_IX86
    if (lstrcmpW(GetCommandLineW(), L"m11_twin --name") == 0) {
        RegSetKeyValueW(HKEY_CURRENT_USER, KEY, L"log", REG_SZ, self, 2 * (lstrlenW(self) + 1));
        ExitProcess(0);
    }
    images(self);
#endif
    check("register", run(r64, L"", d64) == 0 && logged(L"R"));
    check("unregister", run(r64, L"-U", d64) == 0 && logged(L"U"));
    check("install", run(r64, L"/i:\"a b\"", d64) == 0 && logged(L"RI(a b)"));
    check("install alone", run(r64, L"/n /i", d64) == 0 && logged(L"I()"));
    check("uninstall", run(r64, L"/u /i:x", d64) == 0 && logged(L"i(x)U"));
    check("wrong line", run(r64, L"/q", d64) == 1 && run(r64, L"", NULL) == 1);
    check("no such file", run(r64, L"", L"no-such.dll") == 3);
    check("no entry point", run(r64, L"", L"..\\..\\Windows\\System32\\version.dll") == 4 ||
                                run(r64, L"C:\\Windows\\System32\\version.dll", NULL) == 4);
    DWORD one = 1;
    RegSetKeyValueW(HKEY_CURRENT_USER, KEY, L"fail", REG_DWORD, &one, sizeof one);
    check("failing", run(r64, L"", d64) == 5 && logged(L"R"));
    RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, L"fail");
    check("32-bit", run(r32, L"", d32) == 0 && logged(L"r"));
    check("64-bit hands over", run(r64, L"", d32) == 0 && logged(L"r"));
    check("32-bit hands over", run(r32, L"", d64) == 0 && logged(L"R"));
    RegDeleteKeyW(HKEY_CURRENT_USER, KEY);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
