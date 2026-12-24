// level: kernel32-only
// output: dll
// link: advapi32
//
// M11 (D1121): the DLL m11_regsvr32 registers. Each entry point adds its
// mark to the REG_SZ `log` of HKCU\Software\m11_regsvr32: R, U, and for
// DllInstall I or i with the text it was given. `fail` there makes
// DllRegisterServer fail.
#include <windows.h>

static void mark(const WCHAR *m) {
    HKEY k;
    WCHAR log[200];
    DWORD n = sizeof log - 2;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\m11_regsvr32", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL))
        return;
    if (RegQueryValueExW(k, L"log", NULL, NULL, (BYTE *)log, &n))
        n = 0;
    log[n / 2] = 0;
    if (lstrlenW(log) + lstrlenW(m) < 200)
        lstrcatW(log, m);
    RegSetValueExW(k, L"log", 0, REG_SZ, (BYTE *)log, 2 * (lstrlenW(log) + 1));
    RegCloseKey(k);
}

__declspec(dllexport) HRESULT WINAPI DllRegisterServer(void) {
    mark(sizeof(void *) == 8 ? L"R" : L"r");
    return RegGetValueW(HKEY_CURRENT_USER, L"Software\\m11_regsvr32", L"fail", RRF_RT_ANY, NULL, NULL, NULL) ? S_OK
                                                                                                              : E_FAIL;
}

__declspec(dllexport) HRESULT WINAPI DllUnregisterServer(void) {
    mark(L"U");
    return S_FALSE;
}

__declspec(dllexport) HRESULT WINAPI DllInstall(BOOL install, LPCWSTR line) {
    mark(install ? L"I(" : L"i(");
    mark(line);
    mark(L")");
    return S_OK;
}

BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, void *p) { return TRUE; }
