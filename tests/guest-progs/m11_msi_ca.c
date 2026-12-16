// level: kernel32-only
// output: dll
// link: msi advapi32
// cflags: -ffreestanding -fno-builtin
//
// M11 installer slice 4a (D896, D897): the 64-bit custom action DLL of the
// test package tests/fixtures/msi/ca.msi, which holds it in its Binary
// table (row CA). Built here, copied to tests/fixtures/msi/ca64.dll, and
// embedded by msi-package's fixture test. Its entry points:
//
//   Record  reads ProductName with MsiGetPropertyW and stores it in the
//           session's property CA_SEEN with MsiSetPropertyW
//   Report  reads CA_SEEN back, and writes HKLM\SOFTWARE\MinwineCa (64-bit
//           view): Seen (CA_SEEN), Scheduled (MsiGetMode SCHEDULED),
//           PropertyRows (the Property table's rows through
//           MsiGetActiveDatabase and a view), Language (MsiGetLanguage);
//           and posts an INFO message with MsiProcessMessage
//   Fail    returns ERROR_INSTALL_FAILURE
//   Skip    returns ERROR_NO_MORE_ITEMS
//
// The conformance case m11_msi_custom_action installs the package and
// checks those values.

#include <windows.h>
#include <msi.h>
#include <msiquery.h>

BOOL WINAPI DllMain(HINSTANCE dll, DWORD reason, LPVOID reserved) {
    (void)dll;
    (void)reason;
    (void)reserved;
    return TRUE;
}

__declspec(dllexport) UINT __stdcall Record(MSIHANDLE h) {
    WCHAR name[64];
    DWORD n = 64;
    if (MsiGetPropertyW(h, L"ProductName", name, &n) != ERROR_SUCCESS) return ERROR_INSTALL_FAILURE;
    return MsiSetPropertyW(h, L"CA_SEEN", name) == ERROR_SUCCESS ? ERROR_SUCCESS : ERROR_INSTALL_FAILURE;
}

static void put_dword(HKEY k, const WCHAR *name, DWORD v) {
    RegSetValueExW(k, name, 0, REG_DWORD, (const BYTE *)&v, sizeof v);
}

__declspec(dllexport) UINT __stdcall Report(MSIHANDLE h) {
    WCHAR seen[64];
    DWORD n = 64;
    if (MsiGetPropertyW(h, L"CA_SEEN", seen, &n) != ERROR_SUCCESS) return ERROR_INSTALL_FAILURE;
    HKEY k;
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineCa", 0, NULL, 0, KEY_SET_VALUE | KEY_WOW64_64KEY, NULL,
                        &k, NULL) != ERROR_SUCCESS)
        return ERROR_INSTALL_FAILURE;
    RegSetValueExW(k, L"Seen", 0, REG_SZ, (const BYTE *)seen, (n + 1) * sizeof(WCHAR));
    put_dword(k, L"Scheduled", (DWORD)MsiGetMode(h, MSIRUNMODE_SCHEDULED));
    put_dword(k, L"Language", MsiGetLanguage(h));
    DWORD rows = 0;
    MSIHANDLE db = MsiGetActiveDatabase(h), view, rec;
    if (db && MsiDatabaseOpenViewW(db, L"SELECT `Property` FROM `Property`", &view) == ERROR_SUCCESS) {
        if (MsiViewExecute(view, 0) == ERROR_SUCCESS)
            while (MsiViewFetch(view, &rec) == ERROR_SUCCESS) {
                rows++;
                MsiCloseHandle(rec);
            }
        MsiCloseHandle(view);
    }
    MsiCloseHandle(db);
    put_dword(k, L"PropertyRows", rows);
    RegCloseKey(k);
    MSIHANDLE msg = MsiCreateRecord(1);
    MsiRecordSetStringW(msg, 0, L"m11_msi_ca: [1]");
    MsiRecordSetStringW(msg, 1, seen);
    MsiProcessMessage(h, INSTALLMESSAGE_INFO, msg);
    MsiCloseHandle(msg);
    return ERROR_SUCCESS;
}

__declspec(dllexport) UINT __stdcall Fail(MSIHANDLE h) {
    (void)h;
    return ERROR_INSTALL_FAILURE;
}

__declspec(dllexport) UINT __stdcall Skip(MSIHANDLE h) {
    (void)h;
    return ERROR_NO_MORE_ITEMS;
}
