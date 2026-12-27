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
    ASK(logon_ex);
    ASK(sid_null), ASK(sid_no_name_size), ASK(sid_no_domain_size), ASK(sid_no_use), ASK(sid_invalid);
    ASK(name_null), ASK(name_no_sid_size), ASK(name_no_domain_size), ASK(name_no_use);
    ASK(string_no_out), ASK(string_no_sid), ASK(sid_no_out), ASK(sid_no_string);
    if (!only) printf("done\n");
    return 0;
}
