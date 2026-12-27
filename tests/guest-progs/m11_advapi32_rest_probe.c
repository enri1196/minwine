// level: crt
// link: advapi32
//
// M11, D1421, observing: what m11_advapi32_probe left open. When does a process
// have used its one try of StartServiceCtrlDispatcher, what do the longer forms
// of LogonUser do to the token, and which NULL arguments of the account lookups
// are an error, not a fault? No user of its name exists.
#define main probe
#include "m11_advapi32_probe.c"
#undef main
#ifdef REST_MAIN // m11_advapi32_answers has a main of its own.
#define main REST_MAIN
#endif

static DWORD WINAPI null_table(void *unused) {
    (void)unused;
    printf("try.null: error %lu\n", error_of(StartServiceCtrlDispatcherW(NULL)));
    return 0;
}

static void try_now(const char *what, SERVICE_TABLE_ENTRYW first) {
    SERVICE_TABLE_ENTRYW table[2] = {first, {0}};
    printf("%s: error %lu\n", what, error_of(StartServiceCtrlDispatcherW(table)));
}

static void try_again(void) {
    SERVICE_TABLE_ENTRYW good = {(wchar_t *)L"x", no_service};
    try_now("try.then-a-table", good), try_now("try.then-again", good);
}

static void try_after_null(void) {
    HANDLE t = CreateThread(NULL, 0, null_table, NULL, 0, NULL);
    WaitForSingleObject(t, 20000), CloseHandle(t);
    try_again();
}

static void try_after_empty(void) {
    SERVICE_TABLE_ENTRYW empty = {0};
    try_now("try.empty-table", empty);
    try_again();
}

static void try_after_no_name(void) {
    SERVICE_TABLE_ENTRYW entry = {NULL, no_service};
    try_now("try.no-name", entry);
    try_again();
}

static void try_after_no_function(void) {
    SERVICE_TABLE_ENTRYW entry = {(wchar_t *)L"x", NULL};
    try_now("try.no-function", entry);
    try_again();
}

static void try_after_empty_name(void) {
    SERVICE_TABLE_ENTRYW entry = {(wchar_t *)L"", no_service};
    try_now("try.empty-name", entry);
    try_again();
}

static void try_ansi(void) {
    SERVICE_TABLE_ENTRYA table[2] = {0};
    printf("try.ansi.empty-table: error %lu\n", error_of(StartServiceCtrlDispatcherA(table)));
    try_again();
}

#define PRESET ((HANDLE)0x7777)

static void logon_ex(void) {
    BOOL(WINAPI * long_w)(LPCWSTR, LPCWSTR, LPCWSTR, DWORD, DWORD, PTOKEN_GROUPS, PHANDLE, PSID *, PVOID *, DWORD *, PQUOTA_LIMITS) =
        (void *)GetProcAddress(dll, "LogonUserExExW");
    HANDLE t = PRESET;
    DWORD e = error_of(LogonUserExW(L"m11_probe_nobody", L".", L"x", 2, 0, &t, NULL, NULL, NULL, NULL));
    printf("logon-ex.wide: error %lu token kept: %s null: %s\n", e, yes(t == PRESET), yes(!t));
    t = PRESET, e = error_of(LogonUserExA("m11_probe_nobody", ".", "x", 2, 0, &t, NULL, NULL, NULL, NULL));
    printf("logon-ex.ansi: error %lu token kept: %s null: %s\n", e, yes(t == PRESET), yes(!t));
    t = PRESET, e = error_of(LogonUserExW(L"m11_probe_nobody", L".", L"x", 77, 0, &t, NULL, NULL, NULL, NULL));
    printf("logon-ex.bad-type: error %lu token kept: %s null: %s\n", e, yes(t == PRESET), yes(!t));
    printf("logon-ex.no-token: error %lu\n",
           error_of(LogonUserExW(L"m11_probe_nobody", L".", L"x", 2, 0, NULL, NULL, NULL, NULL, NULL)));
    if (!long_w) return;
    t = PRESET, e = error_of(long_w(L"m11_probe_nobody", L".", L"x", 2, 0, NULL, &t, NULL, NULL, NULL, NULL));
    printf("logon-ex-ex.wide: error %lu token kept: %s null: %s\n", e, yes(t == PRESET), yes(!t));
}

static SID everyone = {SID_REVISION, 1, SECURITY_WORLD_SID_AUTHORITY, {0}};

static DWORD of_sid(SID *sid, BOOL no_name_size, BOOL no_domain_size, BOOL no_use) {
    WCHAR name[64], domain[64];
    DWORD n = 64, d = 64;
    SID_NAME_USE use;
    return error_of(LookupAccountSidW(NULL, sid, name, no_name_size ? NULL : &n, domain, no_domain_size ? NULL : &d, no_use ? NULL : &use));
}

static void sid_null(void) { printf("lookup-sid.null: error %lu\n", of_sid(NULL, 0, 0, 0)); }
static void sid_no_name_size(void) { printf("lookup-sid.no-name-size: error %lu\n", of_sid(&everyone, 1, 0, 0)); }
static void sid_no_domain_size(void) { printf("lookup-sid.no-domain-size: error %lu\n", of_sid(&everyone, 0, 1, 0)); }
static void sid_no_use(void) { printf("lookup-sid.no-use: error %lu\n", of_sid(&everyone, 0, 0, 1)); }
static void sid_invalid(void) {
    SID bad = everyone;
    bad.Revision = 7;
    printf("lookup-sid.invalid: error %lu\n", of_sid(&bad, 0, 0, 0));
}

static DWORD of_name(const WCHAR *name, BOOL no_sid_size, BOOL no_domain_size, BOOL no_use) {
    BYTE sid[SECURITY_MAX_SID_SIZE];
    WCHAR domain[64];
    DWORD n = sizeof sid, d = 64;
    SID_NAME_USE use;
    return error_of(LookupAccountNameW(NULL, name, sid, no_sid_size ? NULL : &n, domain, no_domain_size ? NULL : &d, no_use ? NULL : &use));
}

static void name_null(void) { printf("lookup-name.null: error %lu\n", of_name(NULL, 0, 0, 0)); }
static void name_no_sid_size(void) { printf("lookup-name.no-sid-size: error %lu\n", of_name(L"Everyone", 1, 0, 0)); }
static void name_no_domain_size(void) { printf("lookup-name.no-domain-size: error %lu\n", of_name(L"Everyone", 0, 1, 0)); }
static void name_no_use(void) { printf("lookup-name.no-use: error %lu\n", of_name(L"Everyone", 0, 0, 1)); }

/// What a call without a name finds, and one without room.
static void name_found(const char *what, const WCHAR *name) {
    BYTE sid[SECURITY_MAX_SID_SIZE] = {0};
    WCHAR domain[64] = L"", *text = NULL;
    DWORD n = sizeof sid, d = 64;
    SID_NAME_USE use = 0;
    DWORD e = error_of(LookupAccountNameW(NULL, name, sid, &n, domain, &d, &use));
    if (!e) ConvertSidToStringSidW(sid, &text);
    printf("%s: error %lu sid %ls size %lu domain %ls length %lu use %d\n", what, e, text ? text : L"-", n, domain, d, use);
}

static void name_none(void) { name_found("lookup-name.null.found", NULL); }
static void name_empty(void) { name_found("lookup-name.empty.found", L""); }
static void name_none_ansi(void) {
    BYTE sid[SECURITY_MAX_SID_SIZE];
    char domain[64] = "";
    DWORD n = sizeof sid, d = 64;
    SID_NAME_USE use = 0;
    DWORD e = error_of(LookupAccountNameA(NULL, NULL, sid, &n, domain, &d, &use));
    printf("lookup-name.ansi.null.found: error %lu size %lu domain %s length %lu use %d\n", e, n, domain, d, use);
}

/// Without room for the answer, and without a place for the use.
static void name_small_no_use(void) {
    DWORD n = 0, d = 0;
    DWORD e = error_of(LookupAccountNameW(NULL, L"Everyone", NULL, &n, NULL, &d, NULL));
    printf("lookup-name.small.no-use: error %lu sizes %lu %lu\n", e, n, d);
}
static void name_unknown_no_use(void) { printf("lookup-name.unknown.no-use: error %lu\n", of_name(L"m11_probe_nobody", 0, 0, 1)); }
static void name_unknown_no_size(void) { printf("lookup-name.unknown.no-size: error %lu\n", of_name(L"m11_probe_nobody", 1, 0, 0)); }
static void sid_small_no_use(void) {
    DWORD n = 0, d = 0;
    DWORD e = error_of(LookupAccountSidW(NULL, &everyone, NULL, &n, NULL, &d, NULL));
    printf("lookup-sid.small.no-use: error %lu sizes %lu %lu\n", e, n, d);
}
static void sid_small_use(void) {
    DWORD n = 0, d = 0;
    SID_NAME_USE use = 77;
    DWORD e = error_of(LookupAccountSidW(NULL, &everyone, NULL, &n, NULL, &d, &use));
    printf("lookup-sid.small.use: error %lu use %d\n", e, use);
    n = d = 0, use = 77, e = error_of(LookupAccountNameW(NULL, L"Everyone", NULL, &n, NULL, &d, &use));
    printf("lookup-name.small.use: error %lu use %d\n", e, use);
}
static void sid_null_no_size(void) { printf("lookup-sid.null.no-size: error %lu\n", of_sid(NULL, 1, 1, 0)); }
static void sid_unknown_no_size(void) {
    SID nobody = {SID_REVISION, 1, SECURITY_NT_AUTHORITY, {0x7FFF0001}};
    printf("lookup-sid.unknown.no-size: error %lu\n", of_sid(&nobody, 1, 1, 0));
    printf("lookup-sid.unknown.no-use: error %lu\n", of_sid(&nobody, 0, 0, 1));
}

static void string_no_out(void) { printf("sid-string.no-out: error %lu\n", error_of(ConvertSidToStringSidW(&everyone, NULL))); }
static void string_no_sid(void) {
    WCHAR *s;
    printf("sid-string.no-sid: error %lu\n", error_of(ConvertSidToStringSidW(NULL, &s)));
}
static void sid_no_out(void) { printf("string-sid.no-out: error %lu\n", error_of(ConvertStringSidToSidW(L"S-1-1-0", NULL))); }
static void sid_no_string(void) {
    PSID s;
    printf("string-sid.no-string: error %lu\n", error_of(ConvertStringSidToSidW(NULL, &s)));
}

int main(int argc, char **argv) {
    only = argc > 1 ? argv[1] : NULL;
    setvbuf(stdout, NULL, _IONBF, 0);
    AddVectoredExceptionHandler(1, handler);
    dll = LoadLibraryA("advapi32.dll");
    ASK(try_after_null), ASK(try_after_empty), ASK(try_after_no_name), ASK(try_after_no_function);
    ASK(try_after_empty_name), ASK(try_ansi);
    ASK(logon_ex);
    ASK(sid_null), ASK(sid_no_name_size), ASK(sid_no_domain_size), ASK(sid_no_use), ASK(sid_invalid);
    ASK(name_null), ASK(name_no_sid_size), ASK(name_no_domain_size), ASK(name_no_use);
    ASK(name_none), ASK(name_empty), ASK(name_none_ansi), ASK(name_small_no_use), ASK(name_unknown_no_use), ASK(name_unknown_no_size);
    ASK(sid_small_no_use), ASK(sid_small_use), ASK(sid_null_no_size), ASK(sid_unknown_no_size);
    ASK(string_no_out), ASK(string_no_sid), ASK(sid_no_out), ASK(sid_no_string);
    if (!only) printf("done\n");
    return 0;
}
