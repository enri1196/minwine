// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
// link: advapi32
//
// M11, Clair Obscur's second set of kernel32, kernelbase, version,
// shlwapi, iphlpapi and setupapi imports (D909), each through its
// documented contract. Self-checking (D49, oracle = no): what D909 infers
// is printed as "observe" lines, which never fail, for a native run to
// settle. The functions are looked up with GetProcAddress, so a missing
// export is a FAIL line, not a load error. Relations only: no handles,
// addresses, sizes of this machine or pids.
//
//   processors  GetMaximumProcessorCount(ALL_PROCESSOR_GROUPS) is at least
//               GetActiveProcessorCount's; GetMaximumProcessorGroupCount
//               at least 1; the equality is observed
//   version     GetFileVersionInfoSizeExW and GetFileVersionInfoExW of
//               dxgi.dll's path give a version block, the same size as
//               kernelbase's
//   tokens      OpenThreadToken before ImpersonateSelf is ERROR_NO_TOKEN;
//               after it, a token of TokenImpersonation type at the
//               impersonation level; AccessCheck of this directory's
//               descriptor (GetFileSecurityW) for FILE_GENERIC_READ grants
//               it; a primary token is ERROR_NO_IMPERSONATION_TOKEN, an
//               unmapped generic right ERROR_GENERIC_NOT_MAPPED, a short
//               privilege set ERROR_INSUFFICIENT_BUFFER; after
//               RevertToSelf, ERROR_NO_TOKEN again (all Learn)
//   file security GetFileSecurityW with no buffer is
//               ERROR_INSUFFICIENT_BUFFER with the size needed, then a
//               valid descriptor; a missing file fails
//   PathMatchSpecA  patterns, case and ;-lists
//   compartments GetCurrentThreadCompartmentId, and setting it to itself
//   setupapi    CM_Get_Device_ID_List(_Size)W with the monitor class
//               filter list DISPLAY devices; each is found by
//               CM_Locate_DevNodeW and CM_Get_Device_IDW gives it back;
//               the root is HTREE\ROOT\0; an unknown id
//               CR_NO_SUCH_DEVNODE, bad flags CR_INVALID_FLAG, NULL
//               pointers CR_INVALID_POINTER, a short buffer
//               CR_BUFFER_SMALL; SetupGetInfDriverStoreLocationW of an INF
//               that is not in the store fails
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <cfgmgr32.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void observe(const char *what, long long value, DWORD error) {
    printf("observe %s: %lld %lu\n", what, value, (unsigned long)error);
}

static FARPROC proc_of(const char *dll, const char *name) {
    HMODULE m = LoadLibraryA(dll);
    FARPROC p = m ? GetProcAddress(m, name) : NULL;
    char what[96];
    snprintf(what, sizeof what, "export %s!%s", dll, name);
    check(what, p != NULL);
    return p;
}

#define LOOKUP(type, var, dll, name) type var = (type)(void *)proc_of(dll, name)

// ------------------------------------------------------------ processors

typedef DWORD(WINAPI *count_t)(WORD);
typedef WORD(WINAPI *groups_t)(void);

static void processors(void) {
    LOOKUP(count_t, max_count, "kernel32.dll", "GetMaximumProcessorCount");
    LOOKUP(groups_t, max_groups, "kernel32.dll", "GetMaximumProcessorGroupCount");
    if (!max_count || !max_groups)
        return;
    DWORD active = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS);
    DWORD max = max_count(ALL_PROCESSOR_GROUPS);
    check("max-processors", max >= active && active > 0);
    observe("max-processors-equal-active", max == active, 0);
    observe("max-processors-group0-equal", max_count(0) == max, 0);
    WORD g = max_groups();
    check("max-groups", g >= 1);
}

// ------------------------------------------------------------ version

typedef DWORD(WINAPI *size_ex_t)(DWORD, LPCWSTR, LPDWORD);
typedef BOOL(WINAPI *info_ex_t)(DWORD, LPCWSTR, DWORD, DWORD, LPVOID);

static void version(void) {
    LOOKUP(size_ex_t, size_ex, "version.dll", "GetFileVersionInfoSizeExW");
    LOOKUP(info_ex_t, info_ex, "version.dll", "GetFileVersionInfoExW");
    LOOKUP(size_ex_t, kb_size_ex, "kernelbase.dll", "GetFileVersionInfoSizeExW");
    if (!size_ex || !info_ex || !kb_size_ex)
        return;
    // dxgi.dll: a system DLL with a version resource under Windows and
    // minwine (minwine's kernel32.dll has none).
    WCHAR k32[MAX_PATH] = L"";
    GetModuleFileNameW(LoadLibraryW(L"dxgi.dll"), k32, MAX_PATH);
    DWORD handle = 7;
    DWORD n = size_ex(0, k32, &handle);
    check("version-size", n > 0);
    check("version-size-kernelbase", n == kb_size_ex(0, k32, &handle));
    static BYTE block[0x10000];
    check("version-info", n <= sizeof block && info_ex(0, k32, 0, n, block));
    // VS_VERSIONINFO: wLength, then the key "VS_VERSION_INFO" at 6.
    check("version-key", memcmp(block + 6, L"VS_VERSION_INFO", 30) == 0);
    SetLastError(0);
    check("version-missing", size_ex(0, L"no-such-file-d909.dll", &handle) == 0);
    observe("version-missing-error", 0, GetLastError());
}

// ------------------------------------------------------------ tokens

typedef BOOL(WINAPI *open_thread_token_t)(HANDLE, DWORD, BOOL, PHANDLE);
typedef BOOL(WINAPI *access_check_t)(PSECURITY_DESCRIPTOR, HANDLE, DWORD, PGENERIC_MAPPING, PPRIVILEGE_SET, LPDWORD,
                                     LPDWORD, LPBOOL);
typedef BOOL(WINAPI *file_security_t)(LPCWSTR, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, DWORD, LPDWORD);

static WCHAR dir[MAX_PATH];

static void tokens(void) {
    LOOKUP(open_thread_token_t, open_tt, "kernel32.dll", "OpenThreadToken");
    LOOKUP(open_thread_token_t, open_tt_adv, "advapi32.dll", "OpenThreadToken");
    LOOKUP(access_check_t, access_check, "kernelbase.dll", "AccessCheck");
    LOOKUP(access_check_t, access_check_adv, "advapi32.dll", "AccessCheck");
    LOOKUP(file_security_t, file_security, "kernelbase.dll", "GetFileSecurityW");
    LOOKUP(file_security_t, file_security_adv, "advapi32.dll", "GetFileSecurityW");
    if (!open_tt || !open_tt_adv || !access_check || !access_check_adv || !file_security || !file_security_adv)
        return;
    HANDLE tok = NULL;
    SetLastError(0);
    BOOL ok = open_tt(GetCurrentThread(), TOKEN_QUERY, FALSE, &tok);
    check("thread-token-none", !ok && GetLastError() == ERROR_NO_TOKEN);

    // GetFileSecurityW of the directory: no buffer first.
    SECURITY_INFORMATION si = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    DWORD need = 0;
    SetLastError(0);
    ok = file_security(dir, si, NULL, 0, &need);
    check("file-security-size", !ok && GetLastError() == ERROR_INSUFFICIENT_BUFFER && need >= 20);
    static BYTE sd[0x4000];
    DWORD need2 = 0;
    ok = need <= sizeof sd && file_security_adv(dir, si, sd, sizeof sd, &need2);
    // Revision 1, self-relative (SE_SELF_RELATIVE in the control word).
    check("file-security", ok && sd[0] == 1 && (sd[3] & 0x80));
    observe("file-security-same-size", need2 == need, 0);
    SetLastError(0);
    ok = file_security(L"C:\\no-such-dir-d909\\x", si, sd + 0x2000, 0x2000, &need2);
    check("file-security-missing", !ok);
    observe("file-security-missing-error", ok, GetLastError());

    check("impersonate-self", ImpersonateSelf(SecurityImpersonation));
    ok = open_tt_adv(GetCurrentThread(), TOKEN_QUERY, FALSE, &tok);
    check("thread-token", ok);
    if (ok) {
        TOKEN_TYPE type = 0;
        SECURITY_IMPERSONATION_LEVEL level = 0;
        DWORD len;
        check("thread-token-type",
              GetTokenInformation(tok, TokenType, &type, sizeof type, &len) && type == TokenImpersonation);
        check("thread-token-level", GetTokenInformation(tok, TokenImpersonationLevel, &level, sizeof level, &len) &&
                                        level == SecurityImpersonation);
        GENERIC_MAPPING map = {FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_GENERIC_EXECUTE, FILE_ALL_ACCESS};
        BYTE privs[64];
        DWORD plen = sizeof privs, granted = 0xAA;
        BOOL status = 7;
        ok = access_check(sd, tok, FILE_GENERIC_READ, &map, (PPRIVILEGE_SET)privs, &plen, &granted, &status);
        check("access-check-read", ok && status == TRUE && granted == FILE_GENERIC_READ);
        plen = sizeof privs;
        ok = access_check_adv(sd, tok, MAXIMUM_ALLOWED, &map, (PPRIVILEGE_SET)privs, &plen, &granted, &status);
        check("access-check-maximum", ok && status == TRUE && (granted & FILE_GENERIC_READ) == FILE_GENERIC_READ);
        plen = sizeof privs;
        SetLastError(0);
        ok = access_check(sd, tok, GENERIC_READ, &map, (PPRIVILEGE_SET)privs, &plen, &granted, &status);
        check("access-check-generic", !ok && GetLastError() == ERROR_GENERIC_NOT_MAPPED);
        plen = 4;
        SetLastError(0);
        ok = access_check(sd, tok, FILE_GENERIC_READ, &map, (PPRIVILEGE_SET)privs, &plen, &granted, &status);
        check("access-check-short", !ok && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
        observe("access-check-short-length", plen, 0);
        HANDLE primary = NULL;
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &primary);
        plen = sizeof privs;
        SetLastError(0);
        ok = access_check(sd, primary, FILE_GENERIC_READ, &map, (PPRIVILEGE_SET)privs, &plen, &granted, &status);
        check("access-check-primary", !ok && GetLastError() == ERROR_NO_IMPERSONATION_TOKEN);
        CloseHandle(primary);
        CloseHandle(tok);
    }
    check("revert", RevertToSelf());
    SetLastError(0);
    ok = open_tt(GetCurrentThread(), TOKEN_QUERY, TRUE, &tok);
    check("thread-token-reverted", !ok && GetLastError() == ERROR_NO_TOKEN);
    check("revert-again", RevertToSelf());
    // Anonymous: no token can be opened (Learn).
    check("impersonate-anonymous", ImpersonateSelf(SecurityAnonymous));
    SetLastError(0);
    ok = open_tt(GetCurrentThread(), TOKEN_QUERY, FALSE, &tok);
    check("thread-token-anonymous", !ok && GetLastError() == ERROR_CANT_OPEN_ANONYMOUS);
    RevertToSelf();
    SetLastError(0);
    check("impersonate-bad-level", !ImpersonateSelf((SECURITY_IMPERSONATION_LEVEL)9));
    observe("impersonate-bad-level-error", 0, GetLastError());
}

// ------------------------------------------------------------ shlwapi

typedef BOOL(WINAPI *match_a_t)(LPCSTR, LPCSTR);

static void match_spec(void) {
    LOOKUP(match_a_t, match, "shlwapi.dll", "PathMatchSpecA");
    if (!match)
        return;
    check("match-ext", match("foo.txt", "*.txt"));
    check("match-case", match("FOO.TXT", "*.txt"));
    check("match-list", match("foo.doc", "*.txt;*.doc"));
    check("match-no", !match("foo.bmp", "*.txt"));
    check("match-path", match("C:\\dir\\foo.txt", "*.txt"));
    check("match-star-dot-star", match("noext", "*.*"));
    check("match-question", match("a1.txt", "a?.txt") && !match("a12.txt", "a?.txt"));
}

// ------------------------------------------------------------ iphlpapi

typedef ULONG(WINAPI *get_compartment_t)(void);
typedef ULONG(WINAPI *set_compartment_t)(ULONG);

static void compartments(void) {
    LOOKUP(get_compartment_t, get, "iphlpapi.dll", "GetCurrentThreadCompartmentId");
    LOOKUP(set_compartment_t, set, "iphlpapi.dll", "SetCurrentThreadCompartmentId");
    if (!get || !set)
        return;
    ULONG id = get();
    check("compartment", id != 0);
    observe("compartment-id", id, 0);
    check("compartment-set-same", set(id) == NO_ERROR && get() == id);
    observe("compartment-set-other", set(77), 0);
    check("compartment-unchanged", get() == id);
}

// ------------------------------------------------------------ setupapi

typedef CONFIGRET(WINAPI *list_size_t)(PULONG, PCWSTR, ULONG);
typedef CONFIGRET(WINAPI *list_t)(PCWSTR, PZZWSTR, ULONG, ULONG);
typedef CONFIGRET(WINAPI *locate_t)(PDEVINST, DEVINSTID_W, ULONG);
typedef CONFIGRET(WINAPI *device_id_t)(DEVINST, PWSTR, ULONG, ULONG);
typedef BOOL(WINAPI *store_t)(PCWSTR, PVOID, PCWSTR, PWSTR, DWORD, PDWORD);

static void setupapi(void) {
    LOOKUP(list_size_t, list_size, "setupapi.dll", "CM_Get_Device_ID_List_SizeW");
    LOOKUP(list_t, list, "setupapi.dll", "CM_Get_Device_ID_ListW");
    LOOKUP(locate_t, locate, "setupapi.dll", "CM_Locate_DevNodeW");
    LOOKUP(device_id_t, device_id, "setupapi.dll", "CM_Get_Device_IDW");
    LOOKUP(store_t, store, "setupapi.dll", "SetupGetInfDriverStoreLocationW");
    if (!list_size || !list || !locate || !device_id || !store)
        return;
    const WCHAR *monitors = L"{4d36e96e-e325-11ce-bfc1-08002be10318}";
    ULONG flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    ULONG n = 0;
    check("list-size", list_size(&n, monitors, flags) == CR_SUCCESS && n >= 1);
    static WCHAR ids[0x4000];
    check("list", n <= 0x4000 && list(monitors, ids, n, flags) == CR_SUCCESS);
    int count = 0, display = 1, found = 1;
    for (WCHAR *p = ids; *p; p += wcslen(p) + 1) {
        count++;
        display &= _wcsnicmp(p, L"DISPLAY\\", 8) == 0;
        DEVINST d = 0;
        WCHAR back[256];
        found &= locate(&d, p, CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS &&
                 device_id(d, back, 256, 0) == CR_SUCCESS && _wcsicmp(back, p) == 0;
    }
    check("list-monitors-display", display);
    check("list-monitors-located", found);
    observe("list-monitors-at-least-one", count >= 1, 0);
    if (n > 1) {
        check("list-short", list(monitors, ids, n - 1, flags) == CR_BUFFER_SMALL);
    }
    ULONG all = 0;
    check("list-size-all", list_size(&all, NULL, CM_GETIDLIST_FILTER_NONE) == CR_SUCCESS && all >= n);
    check("list-size-null", list_size(NULL, NULL, 0) == CR_INVALID_POINTER);
    check("list-size-flags", list_size(&n, NULL, 0x0800) == CR_INVALID_FLAG);
    check("list-size-no-filter", list_size(&n, NULL, CM_GETIDLIST_FILTER_CLASS) == CR_INVALID_POINTER);
    check("list-null", list(NULL, NULL, 0, 0) == CR_INVALID_POINTER);
    DEVINST root = 0;
    WCHAR id[256];
    check("locate-root", locate(&root, NULL, CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS && root != 0);
    check("root-id", device_id(root, id, 256, 0) == CR_SUCCESS && _wcsicmp(id, L"HTREE\\ROOT\\0") == 0);
    DEVINST d = 5;
    check("locate-unknown", locate(&d, L"NO\\SUCH\\D909", 0) == CR_NO_SUCH_DEVNODE);
    observe("locate-unknown-devinst", d, 0);
    check("locate-flags", locate(&d, NULL, 0x100) == CR_INVALID_FLAG);
    check("locate-null", locate(NULL, NULL, 0) == CR_INVALID_POINTER);
    WCHAR path[MAX_PATH];
    DWORD req = 0;
    SetLastError(0);
    BOOL ok = store(L"oem99999.inf", NULL, NULL, path, MAX_PATH, &req);
    check("driver-store-missing", !ok);
    observe("driver-store-missing-error", ok, GetLastError());
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    (void)argc;
    (void)argv;
    GetModuleFileNameW(NULL, dir, MAX_PATH);
    WCHAR *slash = wcsrchr(dir, L'\\');
    if (slash)
        *slash = 0;
    processors();
    version();
    tokens();
    match_spec();
    compartments();
    setupapi();
    printf("fails: %d\n", fails);
    return fails != 0;
}
