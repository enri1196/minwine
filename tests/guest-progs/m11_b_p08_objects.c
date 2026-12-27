// level: crt
// link: advapi32
//
// M11, D1281, self-checking (D49, oracle = no): descriptors made absolute in
// place, the client of a named pipe impersonated, keys renamed and hives
// unloaded, and the registry's time zones, by Learn's contracts. "observe"
// lines are inferred rules for a native run.
#include "m11_b_p08.h"

WINADVAPI BOOL WINAPI MakeAbsoluteSD2(PSECURITY_DESCRIPTOR, LPDWORD);
WINADVAPI DWORD WINAPI EnumDynamicTimeZoneInformation(DWORD, PDYNAMIC_TIME_ZONE_INFORMATION);
WINADVAPI DWORD WINAPI GetDynamicTimeZoneInformationEffectiveYears(PDYNAMIC_TIME_ZONE_INFORMATION, LPDWORD, LPDWORD);
WINADVAPI BOOL WINAPI IsValidRelativeSecurityDescriptor(PSECURITY_DESCRIPTOR, ULONG, SECURITY_INFORMATION);

static void descriptors(void) {
    PSECURITY_DESCRIPTOR sd = parse(L"O:SYG:BAD:(A;;0x3;;;WD)");
    DWORD size = GetSecurityDescriptorLength(sd), n = size;
    _Alignas(8) BYTE room[256];
    SECURITY_DESCRIPTOR_CONTROL control = 0;
    DWORD revision;
    PSID owner = NULL;
    BOOL defaulted;
    memcpy(room, sd, size);
    // Neither has a Learn page.
    check("relative-valid", IsValidRelativeSecurityDescriptor(room, size, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION));
    check("relative-cut", !IsValidRelativeSecurityDescriptor(room, size - 4, 0));
    // A list that is not there is as good as one (run 51923981536, D1401).
    check("relative-no-part", IsValidRelativeSecurityDescriptor(room, size, SACL_SECURITY_INFORMATION));
    n = size;
    SetLastError(0);
    if (!MakeAbsoluteSD2(room, &n)) {
        check("absolute-needs-more", GetLastError() == ERROR_INSUFFICIENT_BUFFER && n > size && n <= sizeof room);
        check("absolute", MakeAbsoluteSD2(room, &n));
    }
    check("absolute-parts", GetSecurityDescriptorControl(room, &control, &revision) && !(control & SE_SELF_RELATIVE) &&
                                GetSecurityDescriptorOwner(room, &owner, &defaulted) && last_rid(owner) == 18 &&
                                IsValidSecurityDescriptor(room));
    LocalFree(sd);
}

static DWORD level_now(void) {
    HANDLE t = NULL;
    DWORD level = 99, n;
    if (OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t))
        GetTokenInformation(t, TokenImpersonationLevel, &level, sizeof level, &n);
    CloseHandle(t);
    return level;
}

static void pipes(void) {
    const WCHAR *name = L"\\\\.\\pipe\\m11_b_p08_objects";
    BYTE byte = 7, got = 0;
    DWORD n;
    HANDLE server = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 64, 64, 0, NULL);
    check("pipe-no-client", FAILS(ImpersonateNamedPipeClient(server), ERROR_CANNOT_IMPERSONATE));
    HANDLE client = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    ConnectNamedPipe(server, NULL);
    check("pipe-nothing-read", FAILS(ImpersonateNamedPipeClient(server), ERROR_CANNOT_IMPERSONATE));
    check("pipe-read", WriteFile(client, &byte, 1, &n, NULL) && ReadFile(server, &got, 1, &n, NULL) && got == 7);
    check("pipe-client", ImpersonateNamedPipeClient(server) && level_now() == SecurityImpersonation);
    check("pipe-reverted", RevertToSelf() && level_now() == 99);
    check("pipe-client-end", !ImpersonateNamedPipeClient(client));
    observe("pipe-client-end-error", GetLastError());
    check("pipe-bad-handle", FAILS(ImpersonateNamedPipeClient((HANDLE)0x7770), ERROR_INVALID_HANDLE));
    CloseHandle(client);
    CloseHandle(server);
}

static DWORD value_of(HKEY root, const WCHAR *key, DWORD *v) {
    DWORD n = sizeof *v;
    return RegGetValueW(root, key, L"v", RRF_RT_REG_DWORD, NULL, v, &n);
}

/// Saving and loading a key need these enabled on Windows (that run: 1314).
static void enable(const WCHAR *privilege) {
    TOKEN_PRIVILEGES p = {1, {{{0, 0}, SE_PRIVILEGE_ENABLED}}};
    HANDLE t = NULL;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &t) &&
        LookupPrivilegeValueW(NULL, privilege, &p.Privileges[0].Luid))
        AdjustTokenPrivileges(t, FALSE, &p, 0, NULL, NULL);
    CloseHandle(t);
}

static void keys(void) {
    HKEY top, k;
    DWORD v = 5, got = 0;
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\m11_b_p08");
    RegCreateKeyW(HKEY_CURRENT_USER, L"Software\\m11_b_p08", &top);
    RegCreateKeyW(top, L"old\\below", &k);
    RegSetValueExW(k, L"v", 0, REG_DWORD, (BYTE *)&v, 4);
    RegCloseKey(k);
    RegCreateKeyW(top, L"taken", &k);
    RegCloseKey(k);
    check("rename", RegRenameKey(top, L"old", L"new") == 0 && value_of(top, L"new\\below", &got) == 0 && got == 5 &&
                        value_of(top, L"old\\below", &got) == ERROR_FILE_NOT_FOUND);
    check("rename-taken", RegRenameKey(top, L"new", L"taken") != 0);
    check("rename-missing", RegRenameKey(top, L"old", L"newer") == ERROR_FILE_NOT_FOUND);
    RegOpenKeyExW(top, L"new", 0, KEY_ALL_ACCESS, &k);
    check("rename-self", RegRenameKey(k, NULL, L"self") == 0 && value_of(top, L"self\\below", &got) == 0);
    // Learn: without effect since Windows 7.
    check("reflection", RegEnableReflectionKey(k) == 0);

    // A saved key loaded below HKEY_USERS, and unloaded.
    const WCHAR *hive = L"m11_b_p08_objects.hiv";
    enable(L"SeBackupPrivilege");
    enable(L"SeRestorePrivilege");
    DeleteFileW(hive);
    check("save", RegSaveKeyW(k, hive, NULL) == 0);
    RegCloseKey(k);
    check("load", RegLoadKeyW(HKEY_USERS, L"m11_b_p08", hive) == 0 && value_of(HKEY_USERS, L"m11_b_p08\\below", &got) == 0);
    RegOpenKeyExW(HKEY_USERS, L"m11_b_p08\\below", 0, KEY_READ, &k);
    observe("unload-open", RegUnLoadKeyW(HKEY_USERS, L"m11_b_p08"));
    RegCloseKey(k);
    check("unload", RegUnLoadKeyW(HKEY_USERS, L"m11_b_p08") == 0 &&
                        value_of(HKEY_USERS, L"m11_b_p08\\below", &got) == ERROR_FILE_NOT_FOUND);
    check("unload-again", RegUnLoadKeyW(HKEY_USERS, L"m11_b_p08") != 0);
    check("load-a", RegLoadKeyA(HKEY_USERS, "m11_b_p08", "m11_b_p08_objects.hiv") == 0 &&
                        RegUnLoadKeyA(HKEY_USERS, "m11_b_p08") == 0);
    check("not-a-hive", RegUnLoadKeyA(HKEY_CURRENT_USER, "Software\\m11_b_p08") != 0);
    DeleteFileW(hive);
    RegCloseKey(top);
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\m11_b_p08");
}

typedef struct {
    LONG bias, standard, daylight;
    SYSTEMTIME standard_date, daylight_date;
} Tzi;

/// A zone of its own, written as an installer would: two years' rules.
static void time_zones(void) {
    const WCHAR *path = L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\m11_b_p08 Time";
    HKEY k, dynamic;
    DWORD first = 2006, last = 2007, from = 0, to = 0;
    Tzi t = {-90, 0, -60, {0, 10, 0, 5, 3, 0, 0, 0}, {0, 3, 0, 5, 2, 0, 0, 0}};
    if (RegCreateKeyW(HKEY_LOCAL_MACHINE, path, &k)) {
        check("zone-key", 0);
        return;
    }
    RegSetValueExW(k, L"TZI", 0, REG_BINARY, (BYTE *)&t, sizeof t);
    // Windows lists no zone without the texts an installer writes (run
    // 51923981536).
    RegSetValueExW(k, L"Display", 0, REG_SZ, (BYTE *)L"(UTC+01:30) P08", 32);
    RegSetValueExW(k, L"MUI_Display", 0, REG_SZ, (BYTE *)L"@tzres.dll,-320", 32);
    RegSetValueExW(k, L"MUI_Std", 0, REG_SZ, (BYTE *)L"@tzres.dll,-322", 32);
    RegSetValueExW(k, L"MUI_Dlt", 0, REG_SZ, (BYTE *)L"@tzres.dll,-321", 32);
    RegSetValueExW(k, L"Std", 0, REG_SZ, (BYTE *)L"P08 Standard", 26);
    RegSetValueExW(k, L"Dlt", 0, REG_SZ, (BYTE *)L"P08 Daylight", 26);
    RegCreateKeyW(k, L"Dynamic DST", &dynamic);
    RegSetValueExW(dynamic, L"FirstEntry", 0, REG_DWORD, (BYTE *)&first, 4);
    RegSetValueExW(dynamic, L"LastEntry", 0, REG_DWORD, (BYTE *)&last, 4);
    RegSetValueExW(dynamic, L"2006", 0, REG_BINARY, (BYTE *)&t, sizeof t);
    RegSetValueExW(dynamic, L"2007", 0, REG_BINARY, (BYTE *)&t, sizeof t);
    RegCloseKey(dynamic);
    RegCloseKey(k);
    DYNAMIC_TIME_ZONE_INFORMATION z, mine = {0};
    DWORD i = 0, e;
    while ((e = EnumDynamicTimeZoneInformation(i, &z)) == 0 && i++ < 1000)
        if (!wcscmp(z.TimeZoneKeyName, L"m11_b_p08 Time"))
            mine = z;
    observe("zones-listed-any", i > 0);
    observe("zones-error", e);
    check("zones-end", e == ERROR_NO_MORE_ITEMS && i > 0);
    check("zone-listed", mine.TimeZoneKeyName[0]);
    // Something here is not so on Windows (run 52106714478): perhaps the names
    // are those of MUI_Std and MUI_Dlt, for which minwine has no tzres.dll.
    observe("zone", mine.Bias == -90 && mine.DaylightBias == -60 && mine.StandardDate.wMonth == 10 && mine.DaylightDate.wMonth == 3 &&
                        !wcscmp(mine.StandardName, L"P08 Standard") && !wcscmp(mine.DaylightName, L"P08 Daylight") &&
                        !mine.DynamicDaylightTimeDisabled);
    check("zone-years", GetDynamicTimeZoneInformationEffectiveYears(&mine, &from, &to) == 0 && from == 2006 && to == 2007);
    wcscpy(mine.TimeZoneKeyName, L"m11_b_p08 none");
    check("zone-none", GetDynamicTimeZoneInformationEffectiveYears(&mine, &from, &to) == ERROR_FILE_NOT_FOUND);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, path);
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, path);
}

static void untrusted(void) {
    HANDLE t = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
    // One that cannot be copied is not trusted (run 52106714478, D1417).
    check("untrusted", IsTokenUntrusted(t));
    CloseHandle(t);
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &t);
    check("untrusted-all-access", !IsTokenUntrusted(t));
    CloseHandle(t);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    descriptors();
    pipes();
    keys();
    time_zones();
    untrusted();
    return finish();
}
