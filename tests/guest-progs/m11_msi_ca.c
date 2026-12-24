// level: kernel32-only
// output: dll
// link: msi advapi32
// cflags: -ffreestanding -fno-builtin
//
// M11 installer slice 4a (D930, D931): the 64-bit custom action DLL of the
// test package tests/fixtures/msi/ca.msi, which holds it in its Binary
// table (row CA). Built here, copied to tests/fixtures/msi/ca64.dll, and
// embedded by msi-package's fixture test. Its entry points:
//
//   Record  reads ProductName with MsiGetPropertyW and stores it in the
//           session's property CA_SEEN with MsiSetPropertyW
//   Report  reads CA_SEEN back, and writes HKLM\SOFTWARE\MinwineCa (64-bit
//           view): Seen (CA_SEEN), Scheduled (MsiGetMode SCHEDULED),
//           PropertyRows (the Property table's rows through
//           MsiGetActiveDatabase and a view), Language (MsiGetLanguage),
//           FeatureError, FeatureInstalled and FeatureAction (what
//           MsiGetFeatureStateW gives for the feature Main), NoFeature and
//           NoComponent (the errors for names the package lacks) (D1133);
//           and posts an INFO message with MsiProcessMessage
//   Fail    returns ERROR_INSTALL_FAILURE
//   Skip    returns ERROR_NO_MORE_ITEMS
//
// Slice 4c (D934) adds the entries the in-script actions run, named by
// their CustomActionData: Deferred records what the session gives under
// that name (see record_session) and succeeds; DeferredFail and
// DeferredSkip record it and return ERROR_INSTALL_FAILURE and
// ERROR_NO_MORE_ITEMS. An immediate action that runs Deferred records
// under "Immediate".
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
    INSTALLSTATE installed = -9, action = -9;
    put_dword(k, L"FeatureError", MsiGetFeatureStateW(h, L"Main", &installed, &action));
    put_dword(k, L"FeatureInstalled", (DWORD)installed);
    put_dword(k, L"FeatureAction", (DWORD)action);
    put_dword(k, L"NoFeature", MsiGetFeatureStateA(h, "None", &installed, &action));
    put_dword(k, L"NoComponent", MsiGetComponentStateW(h, L"None", &installed, &action));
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

// ---- slice 4c (D934): what an in-script action's session gives ----------

static void copy(WCHAR *to, const WCHAR *from) {
    while ((*to++ = *from++)) {
    }
}

static void append(WCHAR *to, const WCHAR *from) {
    while (*to) to++;
    copy(to, from);
}

static int equal(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}

// Write <name><suffix> (REG_DWORD v) under the key.
static void put(HKEY k, const WCHAR *name, const WCHAR *suffix, DWORD v) {
    WCHAR full[96];
    copy(full, name);
    append(full, suffix);
    put_dword(k, full, v);
}

// Record what the session gives under the name in CustomActionData
// ("Immediate" when it is empty): <name> is the action's place in the order
// of the recording actions (Counter, one more each time), <name>Mode a bit
// per MSIRUNMODE (0 to 18) for which MsiGetMode is TRUE, <name>Product
// whether ProductCode is the fixture's, <name>NameLength the length
// MsiGetPropertyW gives for ProductName, <name>Sid whether UserSID starts
// with S-1-, <name>Set what MsiSetPropertyW returns and <name>SetBack the
// length of the value read back, <name>Language MsiGetLanguage,
// <name>Database whether MsiGetActiveDatabase gives a handle, and
// <name>Format (REG_SZ) MsiFormatRecordW of
// "[ProductCode]|[ProductName]|[CustomActionData]", with its return in
// <name>FormatResult.
static UINT record_session(MSIHANDLE h) {
    WCHAR name[64], value[128];
    DWORD n = 64;
    if (MsiGetPropertyW(h, L"CustomActionData", name, &n) != ERROR_SUCCESS || n == 0) copy(name, L"Immediate");
    HKEY k;
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineCa", 0, NULL, 0,
                        KEY_SET_VALUE | KEY_QUERY_VALUE | KEY_WOW64_64KEY, NULL, &k, NULL) != ERROR_SUCCESS)
        return ERROR_INSTALL_FAILURE;
    DWORD counter = 0, size = sizeof counter;
    if (RegQueryValueExW(k, L"Counter", NULL, NULL, (BYTE *)&counter, &size) != ERROR_SUCCESS) counter = 0;
    counter++;
    put_dword(k, L"Counter", counter);
    put_dword(k, name, counter);
    DWORD mode = 0;
    for (int i = 0; i <= 18; i++)
        if (MsiGetMode(h, (MSIRUNMODE)i)) mode |= 1u << i;
    put(k, name, L"Mode", mode);
    n = 128;
    put(k, name, L"Product",
        MsiGetPropertyW(h, L"ProductCode", value, &n) == ERROR_SUCCESS &&
            equal(value, L"{4D696E77-696E-4500-8000-0000000000C1}"));
    n = 128;
    value[0] = 0;
    MsiGetPropertyW(h, L"ProductName", value, &n);
    put(k, name, L"NameLength", n);
    n = 128;
    value[0] = 0;
    MsiGetPropertyW(h, L"UserSID", value, &n);
    put(k, name, L"Sid", value[0] == L'S' && value[1] == L'-' && value[2] == L'1' && value[3] == L'-');
    put(k, name, L"Set", MsiSetPropertyW(h, L"CA_SET", L"set"));
    n = 128;
    value[0] = 0;
    MsiGetPropertyW(h, L"CA_SET", value, &n);
    put(k, name, L"SetBack", n);
    put(k, name, L"Language", MsiGetLanguage(h));
    MSIHANDLE db = MsiGetActiveDatabase(h);
    put(k, name, L"Database", db != 0);
    if (db) MsiCloseHandle(db);
    MSIHANDLE rec = MsiCreateRecord(0);
    MsiRecordSetStringW(rec, 0, L"[ProductCode]|[ProductName]|[CustomActionData]");
    n = 128;
    value[0] = 0;
    put(k, name, L"FormatResult", MsiFormatRecordW(h, rec, value, &n));
    MsiCloseHandle(rec);
    WCHAR full[96];
    copy(full, name);
    append(full, L"Format");
    n = 0;
    while (value[n]) n++;
    RegSetValueExW(k, full, 0, REG_SZ, (const BYTE *)value, (n + 1) * sizeof(WCHAR));
    RegCloseKey(k);
    return ERROR_SUCCESS;
}

// Records the session, then returns success.
__declspec(dllexport) UINT __stdcall Deferred(MSIHANDLE h) {
    return record_session(h);
}

// Records the session, then returns ERROR_INSTALL_FAILURE.
__declspec(dllexport) UINT __stdcall DeferredFail(MSIHANDLE h) {
    record_session(h);
    return ERROR_INSTALL_FAILURE;
}

// Records the session, then returns ERROR_NO_MORE_ITEMS.
__declspec(dllexport) UINT __stdcall DeferredSkip(MSIHANDLE h) {
    record_session(h);
    return ERROR_NO_MORE_ITEMS;
}
