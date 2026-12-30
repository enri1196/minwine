// level: crt
// link: sfc
//
// M11, D1632: sfc.dll: minwine protects no file and no registry key, so a setup
// program may replace what it brings. Self-checking for minwine: on Windows
// kernel32.dll is protected.
#include <windows.h>
#include <sfc.h>
#include <stdio.h>

static int failed;

static void check(const char *what, int ok) {
    if (!ok) {
        failed++;
        printf("FAILED %s (error %lx)\n", what, GetLastError());
    }
}

int main(void) {
    WCHAR system[MAX_PATH], path[MAX_PATH + 32];
    PROTECTED_FILE_DATA data = {{0}, 0};
    typedef BOOL(WINAPI * KeyProtected)(HKEY, LPCWSTR, REGSAM);
    KeyProtected key = (KeyProtected)(void *)GetProcAddress(GetModuleHandleA("sfc.dll"), "SfcIsKeyProtected");
    GetSystemDirectoryW(system, MAX_PATH);
    lstrcpyW(path, system);
    lstrcatW(path, L"\\d3dx9_43.dll");
    check("a file of its own", !SfcIsFileProtected(NULL, path));
    lstrcpyW(path, system);
    lstrcatW(path, L"\\kernel32.dll");
    check("a file of the system", !SfcIsFileProtected(NULL, path));
    check("a key", key && !key(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\DirectX", 0));
    SetLastError(0);
    check("the list", !SfcGetNextProtectedFile(NULL, &data) && GetLastError() == ERROR_NO_MORE_FILES);
    printf(failed ? "%d checks failed\n" : "all checks passed\n", failed);
    return failed != 0;
}
