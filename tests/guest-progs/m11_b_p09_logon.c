// level: crt
// link: advapi32
//
// M11, D1308, self-checking (D49, oracle = no): logons, processes for a
// token, shutdowns, encrypted files and the hardware profile by Learn's
// contracts. No call here can shut a computer down, and none names an
// account or a password of a real one. "observe" lines are inferred rules
// for a native run.
#include "m11_b_p09.h"

#define NOBODY L"minwine-p09-nobody"

BOOL WINAPI LogonUserExExW(LPCWSTR, LPCWSTR, LPCWSTR, DWORD, DWORD, PTOKEN_GROUPS, PHANDLE, PSID *, PVOID *, LPDWORD,
                           PQUOTA_LIMITS);

static void logons(void) {
    HANDLE t = NULL;
    check("logon.nobody", FAILS(LogonUserW(NOBODY, L".", L"x", LOGON32_LOGON_INTERACTIVE, 0, &t), ERROR_LOGON_FAILURE));
    check("logon.nobody.a", FAILS(LogonUserA("minwine-p09-nobody", ".", "x", LOGON32_LOGON_NETWORK, 0, &t), ERROR_LOGON_FAILURE));
    check("logon-ex.nobody", FAILS(LogonUserExW(NOBODY, L".", L"x", LOGON32_LOGON_BATCH, 0, &t, NULL, NULL, NULL, NULL), ERROR_LOGON_FAILURE));
    check("logon-ex.nobody.a", FAILS(LogonUserExA("minwine-p09-nobody", ".", "x", LOGON32_LOGON_BATCH, 0, &t, NULL, NULL, NULL, NULL), ERROR_LOGON_FAILURE));
    // In no header: it is found by its name.
    typedef __typeof__(LogonUserExExW) *exex;
    exex e = (exex)(void *)GetProcAddress(GetModuleHandleA("advapi32.dll"), "LogonUserExExW");
    check("logon-exex.nobody", e && FAILS(e(NOBODY, L".", L"x", LOGON32_LOGON_INTERACTIVE, 0, NULL, &t, NULL, NULL, NULL, NULL), ERROR_LOGON_FAILURE));
    check("logon.no-token", t == NULL);
    SetLastError(0);
    check("logon.null-user", !LogonUserW(NULL, L".", L"x", LOGON32_LOGON_INTERACTIVE, 0, &t));
    observe("logon-null-user", GetLastError());
    // Native run 52106714478 (D1417).
    check("logon.type", FAILS(LogonUserW(NOBODY, L".", L"x", 99, 0, &t), ERROR_INVALID_PARAMETER));
    SetLastError(0);
    check("logon.provider", !LogonUserW(NOBODY, L".", L"x", LOGON32_LOGON_INTERACTIVE, 99, &t));
    observe("logon-provider", GetLastError());

    STARTUPINFOW si = {.cb = sizeof si};
    PROCESS_INFORMATION pi = {0};
    WCHAR self[MAX_PATH], line[MAX_PATH + 16];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(line, L"\"%s\" child", self);
    check("logon-process.nobody", FAILS(CreateProcessWithLogonW(NOBODY, L".", L"x", 0, self, line, 0, NULL, NULL, &si, &pi), ERROR_LOGON_FAILURE));
    check("logon-process.flags", FAILS(CreateProcessWithLogonW(NOBODY, L".", L"x", 99, self, line, 0, NULL, NULL, &si, &pi), 87));
}

/// The exit code of a process started with `pi`; its handles are closed.
static DWORD exit_code(PROCESS_INFORMATION *pi) {
    DWORD code = 0;
    if (WaitForSingleObject(pi->hProcess, 30000) == WAIT_OBJECT_0)
        GetExitCodeProcess(pi->hProcess, &code);
    CloseHandle(pi->hThread);
    CloseHandle(pi->hProcess);
    return code;
}

static void processes(void) {
    char self[MAX_PATH], line[MAX_PATH + 16];
    WCHAR selfw[MAX_PATH], linew[MAX_PATH + 16];
    STARTUPINFOA si = {.cb = sizeof si};
    STARTUPINFOW siw = {.cb = sizeof siw};
    PROCESS_INFORMATION pi;
    HANDLE t = NULL;
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" child", self);
    GetModuleFileNameW(NULL, selfw, MAX_PATH);
    wsprintfW(linew, L"\"%s\" child", selfw);
    // Windows wants the first rights; minwine's tokens give the second only
    // (D543) and CreateProcessAsUser takes them.
    check("token", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY, &t) ||
                       OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t));
    check("as-user", CreateProcessAsUserW(t, selfw, linew, NULL, NULL, FALSE, 0, NULL, NULL, &siw, &pi) && exit_code(&pi) == 7);
    check("as-user.a", CreateProcessAsUserA(t, self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi) && exit_code(&pi) == 7);
    check("as-user.no-token", CreateProcessAsUserW(NULL, selfw, linew, NULL, NULL, FALSE, 0, NULL, NULL, &siw, &pi) && exit_code(&pi) == 7);
    // Windows wants a privilege here that an administrator has. In native run
    // 52106714478 it still refused with 5, perhaps for the token handle's
    // rights: not settled.
    BOOL ok = CreateProcessWithTokenW(t, 0, selfw, linew, CREATE_NO_WINDOW, NULL, NULL, &siw, &pi);
    observe("with-token", ok ? 0 : GetLastError());
    if (ok)
        check("with-token.runs", exit_code(&pi) == 7);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    check("as-user.no-such-token", FAILS(CreateProcessAsUserW(event, selfw, linew, NULL, NULL, FALSE, 0, NULL, NULL, &siw, &pi), ERROR_INVALID_HANDLE) &&
                                       FAILS(CreateProcessAsUserA(event, self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi), ERROR_INVALID_HANDLE));
    SetLastError(0);
    check("with-token.no-such-token", !CreateProcessWithTokenW(event, 0, selfw, linew, 0, NULL, NULL, &siw, &pi));
    observe("with-token-no-such-token", GetLastError());
    CloseHandle(event);

    BYTE set[sizeof(PRIVILEGE_SET)] = {0};
    check("audit", FAILS(PrivilegedServiceAuditAlarmW(L"minwine", L"p09", t, (PPRIVILEGE_SET)set, TRUE), ERROR_PRIVILEGE_NOT_HELD));
    check("audit.a", FAILS(PrivilegedServiceAuditAlarmA("minwine", "p09", t, (PPRIVILEGE_SET)set, TRUE), ERROR_PRIVILEGE_NOT_HELD));
    CloseHandle(t);
}

/// Only what cannot shut this computer down: a request with contradictory
/// flags, and one to a computer that is not there.
static void shutdowns(void) {
    // The other computer is asked first, and it is not there (native run
    // 52106714478, D1417).
    check("shutdown.arguments", returned(InitiateShutdownW((WCHAR *)L"\\\\minwine-p09-none", NULL, 5, SHUTDOWN_GRACE_OVERRIDE, 0), RPC_S_SERVER_UNAVAILABLE) &&
                                    returned(InitiateShutdownA((char *)"\\\\minwine-p09-none", NULL, 5, SHUTDOWN_GRACE_OVERRIDE, 0), RPC_S_SERVER_UNAVAILABLE));
    check("shutdown.elsewhere", returned(InitiateShutdownW((WCHAR *)L"\\\\minwine-p09-none", NULL, 0, SHUTDOWN_NOREBOOT, 0), RPC_S_SERVER_UNAVAILABLE));
    // The privilege comes before the question whether a shutdown is pending.
    check("abort", FAILS(AbortSystemShutdownW(NULL), ERROR_ACCESS_DENIED));
    check("abort.a", FAILS(AbortSystemShutdownA(NULL), ERROR_ACCESS_DENIED));
}

static void files(void) {
    WCHAR w[MAX_PATH];
    char a[MAX_PATH];
    DWORD status = 99, flags = 0;
    GetTempPathW(MAX_PATH - 16, w);
    lstrcatW(w, L"p09-efs.txt");
    GetTempPathA(MAX_PATH - 16, a);
    lstrcatA(a, "p09-efs.txt");
    SetFileAttributesW(w, FILE_ATTRIBUTE_NORMAL);
    CloseHandle(CreateFileW(w, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    GetVolumeInformationW(NULL, NULL, 0, NULL, NULL, &flags, NULL, 0);
    BOOL has = (flags & FILE_SUPPORTS_ENCRYPTION) != 0;
    check("status", FileEncryptionStatusW(w, &status) && (has || status == FILE_SYSTEM_NOT_SUPPORT));
    status = 99;
    check("status.a", FileEncryptionStatusA(a, &status) && (has || status == FILE_SYSTEM_NOT_SUPPORT));
    check("status.no-file", FAILS(FileEncryptionStatusW(L"C:\\p09-no-such-file", &status), ERROR_FILE_NOT_FOUND));
    if (!has)
        check("encrypt", FAILS(EncryptFileW(w), ERROR_VOLUME_NOT_SUPPORT_EFS) && FAILS(EncryptFileA(a), ERROR_VOLUME_NOT_SUPPORT_EFS));
    check("decrypt", DecryptFileW(w, 0) && DecryptFileA(a, 0));
    check("decrypt.no-file", FAILS(DecryptFileW(L"C:\\p09-no-such-file", 0), ERROR_FILE_NOT_FOUND));
    SetFileAttributesW(w, FILE_ATTRIBUTE_READONLY);
    check("encrypt.read-only", FAILS(EncryptFileW(w), ERROR_FILE_READ_ONLY));
    // A file that is not encrypted needs no change (native run 52106714478).
    check("decrypt.read-only", DecryptFileW(w, 0));
    status = 99;
    FileEncryptionStatusW(w, &status);
    observe("status-read-only", status);
    check("decrypt.reserved", DecryptFileW(w, 1));
    SetFileAttributesW(w, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(w);
}

static void profile(void) {
    HW_PROFILE_INFOW w, again;
    HW_PROFILE_INFOA a;
    memset(&w, 0xCC, sizeof w);
    memset(&a, 0xCC, sizeof a);
    check("profile", GetCurrentHwProfileW(&w));
    check("profile.dock", (w.dwDockInfo & (DOCKINFO_DOCKED | DOCKINFO_UNDOCKED)) != 0);
    observe("profile-dock", w.dwDockInfo);
    BOOL form = lstrlenW(w.szHwProfileGuid) == 38 && w.szHwProfileGuid[0] == L'{' && w.szHwProfileGuid[37] == L'}';
    for (int i = 1; i < 37 && form; i++)
        form = i == 9 || i == 14 || i == 19 || i == 24 ? w.szHwProfileGuid[i] == L'-' : iswxdigit(w.szHwProfileGuid[i]) != 0;
    check("profile.guid", form);
    check("profile.name-length", lstrlenW(w.szHwProfileName) < MAX_PROFILE_LEN);
    printf("observe profile-name: %ls\n", w.szHwProfileName);
    check("profile.same", GetCurrentHwProfileW(&again) && !lstrcmpW(w.szHwProfileGuid, again.szHwProfileGuid));
    char guid[HW_PROFILE_GUIDLEN];
    WideCharToMultiByte(CP_ACP, 0, w.szHwProfileGuid, -1, guid, sizeof guid, NULL, NULL);
    check("profile.a", GetCurrentHwProfileA(&a) && a.dwDockInfo == w.dwDockInfo && !strcmp(a.szHwProfileGuid, guid));
    SetLastError(0);
    check("profile.null", !GetCurrentHwProfileW(NULL));
    observe("profile-null", GetLastError());
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child"))
        return 7;
    logons();
    processes();
    shutdowns();
    files();
    profile();
    return finish();
}
