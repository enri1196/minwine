// level: crt
// link: advapi32
//
// M11, D1308, self-checking (D49, oracle = no): the service control manager's
// database by Learn's contracts: services created, opened, configured,
// enumerated and deleted, their status, security and dependencies, and a
// service's own side from a console program. Nothing starts a service.
// "observe" lines are inferred rules for a native run.
#include "m11_b_p09.h"
#include <lmserver.h>

#define NAME L"minwine-p09-One"
#define SHOWN L"minwine P09 first"

static SC_HANDLE scm;
static union {
    BYTE b[65536];
    QUERY_SERVICE_CONFIGW w;
    QUERY_SERVICE_CONFIGA a;
    LPWSTR text;
    SERVICE_FAILURE_ACTIONSW failure;
    ENUM_SERVICE_STATUSW list[1];
    ENUM_SERVICE_STATUSA list_a[1];
    ENUM_SERVICE_STATUS_PROCESSW process[1];
    QUERY_SERVICE_LOCK_STATUSW lock;
} u;
static DWORD need, got;

// The most room that a query of one service may name: more is refused before
// anything else (native run 52106714478, D1417).
#define ROOM 8192

static SC_HANDLE make(const WCHAR *name, const WCHAR *shown, const WCHAR *group, DWORD *tag, const WCHAR *deps) {
    return CreateServiceW(scm, name, shown, SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START,
                          SERVICE_ERROR_NORMAL, L"C:\\p09\\service.exe -x", group, tag, deps, NULL, NULL);
}

static void managers(void) {
    check("manager", (scm = OpenSCManagerW(NULL, NULL, SC_MANAGER_ALL_ACCESS)) != NULL);
    check("manager.no-database", FAILS(OpenSCManagerW(NULL, L"Nothing", SC_MANAGER_CONNECT), ERROR_INVALID_NAME));
    SC_HANDLE a = OpenSCManagerA(NULL, "servicesactive", SC_MANAGER_CONNECT);
    check("manager.ansi", a != NULL);
    check("manager.no-create", FAILS(CreateServiceA(a, "x", NULL, 0, 16, 3, 1, "x", NULL, NULL, NULL, NULL, NULL), ERROR_ACCESS_DENIED));
    check("manager.no-enumerate", FAILS(EnumServicesStatusW(a, SERVICE_WIN32, SERVICE_STATE_ALL, NULL, 0, &need, &got, NULL), ERROR_ACCESS_DENIED));
    check("manager.no-lock", FAILS(LockServiceDatabase(a), ERROR_ACCESS_DENIED));
    check("manager.is-no-service", FAILS(QueryServiceConfigW(a, NULL, 0, &need), ERROR_INVALID_HANDLE));
    check("manager.close", CloseServiceHandle(a));
    check("manager.closed", FAILS(CloseServiceHandle(a), ERROR_INVALID_HANDLE));
    check("manager.null", FAILS(CloseServiceHandle(NULL), ERROR_INVALID_HANDLE));
}

static void creation(void) {
    WCHAR longest[258];
    for (int i = 0; i < 257; i++)
        longest[i] = 'n';
    longest[257] = 0;
    check("create.bad-handle", FAILS(CreateServiceW(NULL, L"x", NULL, 0, 16, 3, 1, L"x", NULL, NULL, NULL, NULL, NULL), ERROR_INVALID_HANDLE));
    check("create.slash", FAILS(make(L"a/b", NULL, NULL, NULL, NULL), ERROR_INVALID_NAME));
    check("create.backslash", FAILS(make(L"a\\b", NULL, NULL, NULL, NULL), ERROR_INVALID_NAME));
    check("create.long", FAILS(make(longest, NULL, NULL, NULL, NULL), RPC_X_BAD_STUB_DATA));
    check("create.type", FAILS(CreateServiceW(scm, L"x", NULL, 0, 0x30, 3, 1, L"x", NULL, NULL, NULL, NULL, NULL), ERROR_INVALID_PARAMETER));
    check("create.boot", FAILS(CreateServiceW(scm, L"x", NULL, 0, 16, SERVICE_BOOT_START, 1, L"x", NULL, NULL, NULL, NULL, NULL), ERROR_INVALID_PARAMETER));
    check("create.error", FAILS(CreateServiceW(scm, L"x", NULL, 0, 16, 3, 4, L"x", NULL, NULL, NULL, NULL, NULL), ERROR_INVALID_PARAMETER));
    check("create.interactive", FAILS(CreateServiceW(scm, L"x", NULL, 0, 0x110, 3, 1, L"x", NULL, NULL, NULL, L"NT AUTHORITY\\LocalService", NULL), ERROR_INVALID_PARAMETER));
    check("create.account", FAILS(CreateServiceW(scm, L"x", NULL, 0, 16, 3, 1, L"x", NULL, NULL, NULL, L".\\nobody-of-p09", NULL), ERROR_INVALID_SERVICE_ACCOUNT));
    check("create.itself", FAILS(make(L"x", NULL, NULL, NULL, L"x\0"), ERROR_CIRCULAR_DEPENDENCY));

    SC_HANDLE h = make(NAME, SHOWN, NULL, NULL, NULL);
    check("create", h != NULL);
    check("create.again", FAILS(make(L"MINWINE-P09-ONE", NULL, NULL, NULL, NULL), ERROR_SERVICE_EXISTS));
    // Two services may be shown by the same name, whatever Learn says of it
    // (native run 52106714478).
    SC_HANDLE same = make(L"minwine-p09-two", L"MINWINE p09 FIRST", NULL, NULL, NULL);
    check("create.same-display", same != NULL);
    check("create.same-display-delete", DeleteService(same) && CloseServiceHandle(same));
    check("create.display-is-a-name", FAILS(make(L"minwine-p09-two", NAME, NULL, NULL, NULL), ERROR_DUPLICATE_SERVICE_NAME));

    SC_HANDLE ansi = CreateServiceA(scm, "minwine-p09-ansi", "caf\xe9", SERVICE_ALL_ACCESS, SERVICE_WIN32_SHARE_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_IGNORE, "C:\\p09.exe", NULL, NULL, "minwine-p09-one\0", ".\\LocalSystem", NULL);
    check("create.ansi", ansi && QueryServiceConfigW(ansi, &u.w, ROOM, &need) && !lstrcmpW(u.w.lpDisplayName, L"caf\u00e9") && u.w.dwServiceType == SERVICE_WIN32_SHARE_PROCESS);
    check("create.ansi-delete", DeleteService(ansi) && CloseServiceHandle(ansi));

    // Learn: the key and its values.
    HKEY key;
    WCHAR text[64];
    DWORD size = sizeof text, type = 0, word = 0;
    check("key", !RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Services\\" NAME, 0, KEY_READ, &key));
    check("key.path", !RegQueryValueExW(key, L"ImagePath", NULL, &type, (BYTE *)text, &size) && type == REG_EXPAND_SZ && !lstrcmpW(text, L"C:\\p09\\service.exe -x"));
    size = sizeof text;
    check("key.account", !RegQueryValueExW(key, L"ObjectName", NULL, &type, (BYTE *)text, &size) && type == REG_SZ && !lstrcmpW(text, L"LocalSystem"));
    size = sizeof word;
    check("key.start", !RegQueryValueExW(key, L"Start", NULL, &type, (BYTE *)&word, &size) && type == REG_DWORD && word == SERVICE_DEMAND_START);
    RegCloseKey(key);

    check("query.size", FAILS(QueryServiceConfigW(h, NULL, 0, &need), ERROR_INSUFFICIENT_BUFFER) && need > sizeof u.w);
    check("query.short", FAILS(QueryServiceConfigW(h, &u.w, sizeof u.w, &need), ERROR_INSUFFICIENT_BUFFER));
    check("query", QueryServiceConfigW(h, &u.w, need, &need) && u.w.dwServiceType == 16 && u.w.dwStartType == 3 && u.w.dwErrorControl == 1 && u.w.dwTagId == 0);
    check("query.texts", !lstrcmpW(u.w.lpBinaryPathName, L"C:\\p09\\service.exe -x") && !*u.w.lpLoadOrderGroup && !*u.w.lpDependencies && !lstrcmpW(u.w.lpServiceStartName, L"LocalSystem") && !lstrcmpW(u.w.lpDisplayName, SHOWN));
    check("query.ansi", QueryServiceConfigA(h, &u.a, ROOM, &need) && !strcmp(u.a.lpDisplayName, "minwine P09 first") && !strcmp(u.a.lpBinaryPathName, "C:\\p09\\service.exe -x"));
    check("close", CloseServiceHandle(h));
    h = OpenServiceA(scm, "MINWINE-p09-one", SERVICE_QUERY_CONFIG);
    check("open.ansi", h != NULL);
    check("open.no-change", FAILS(ChangeServiceConfigW(h, SERVICE_NO_CHANGE, 4, SERVICE_NO_CHANGE, NULL, NULL, NULL, NULL, NULL, NULL, NULL), ERROR_ACCESS_DENIED));
    check("open.no-delete", FAILS(DeleteService(h), ERROR_ACCESS_DENIED));
    check("open.no-start", FAILS(StartServiceW(h, 0, NULL), ERROR_ACCESS_DENIED));
    check("open.no-status", FAILS(QueryServiceStatusEx(h, SC_STATUS_PROCESS_INFO, u.b, ROOM, &need), ERROR_ACCESS_DENIED));
    check("status.too-much-room", FAILS(QueryServiceStatusEx(h, SC_STATUS_PROCESS_INFO, u.b, sizeof u, &need), RPC_X_BAD_STUB_DATA));
    CloseServiceHandle(h);
    check("open.none", FAILS(OpenServiceW(scm, L"minwine-p09-none", GENERIC_READ), ERROR_SERVICE_DOES_NOT_EXIST));
    check("open.bad-name", FAILS(OpenServiceW(scm, L"a\\b", GENERIC_READ), ERROR_INVALID_NAME));
}

static void names(void) {
    WCHAR w[64];
    char a[64];
    DWORD n = 0;
    check("display.size", FAILS(GetServiceDisplayNameW(scm, NAME, NULL, &n), ERROR_INSUFFICIENT_BUFFER) && n == (DWORD)lstrlenW(SHOWN));
    w[0] = 'x';
    check("display.short", FAILS(GetServiceDisplayNameW(scm, NAME, w, &n), ERROR_INSUFFICIENT_BUFFER) && !w[0]);
    n = 64;
    check("display", GetServiceDisplayNameW(scm, NAME, w, &n) && !lstrcmpW(w, SHOWN) && n == (DWORD)lstrlenW(SHOWN));
    n = 64;
    check("display.ansi", GetServiceDisplayNameA(scm, "minwine-p09-one", a, &n) && !strcmp(a, "minwine P09 first"));
    // More than the characters on Windows, which leaves room for two bytes each.
    observe("display-ansi-count", n);
    n = 64;
    check("key-name", GetServiceKeyNameW(scm, L"MINWINE P09 FIRST", w, &n) && !lstrcmpW(w, NAME));
    n = 64;
    check("key-name.ansi", GetServiceKeyNameA(scm, "minwine P09 first", a, &n) && !strcmp(a, "minwine-p09-One"));
    n = 64;
    w[0] = 'x';
    check("key-name.none", FAILS(GetServiceKeyNameW(scm, L"minwine P09 none", w, &n), ERROR_SERVICE_DOES_NOT_EXIST) && !w[0]);
}

static void changes(void) {
    SC_HANDLE h = OpenServiceW(scm, NAME, SERVICE_ALL_ACCESS);
    DWORD tag = 0, other = 0;
    check("change", ChangeServiceConfigW(h, SERVICE_NO_CHANGE, SERVICE_DISABLED, SERVICE_NO_CHANGE, NULL, L"P09 group", &tag, NULL, L"NT AUTHORITY\\NetworkService", L"", NULL) && tag != 0);
    check("change.kept", QueryServiceConfigW(h, &u.w, ROOM, &need) && u.w.dwStartType == SERVICE_DISABLED && u.w.dwServiceType == 16 && u.w.dwTagId == tag && !lstrcmpW(u.w.lpLoadOrderGroup, L"P09 group") && !lstrcmpW(u.w.lpServiceStartName, L"NT AUTHORITY\\NetworkService") && !lstrcmpW(u.w.lpDisplayName, SHOWN));
    check("start.disabled", FAILS(StartServiceW(h, 0, NULL), ERROR_SERVICE_DISABLED));
    check("change.ansi", ChangeServiceConfigA(h, SERVICE_NO_CHANGE, SERVICE_AUTO_START, SERVICE_NO_CHANGE, "%SystemRoot%\\p09.exe", NULL, NULL, NULL, NULL, NULL, NULL));
    WCHAR want[MAX_PATH];
    ExpandEnvironmentStringsW(L"%SystemRoot%\\p09.exe", want, MAX_PATH);
    QueryServiceConfigW(h, &u.w, ROOM, &need);
    observe("path-expanded", !lstrcmpW(u.w.lpBinaryPathName, want));
    check("change.bad-start", FAILS(ChangeServiceConfigW(h, SERVICE_NO_CHANGE, SERVICE_BOOT_START, SERVICE_NO_CHANGE, NULL, NULL, NULL, NULL, NULL, NULL, NULL), ERROR_INVALID_PARAMETER));

    // Dependencies: two on one, three on two and on the first's group.
    SC_HANDLE two = make(L"minwine-p09-two", NULL, L"P09 group", &other, L"minwine-p09-one\0");
    check("two", two != NULL && other != 0 && other != tag);
    SC_HANDLE three = make(L"minwine-p09-three", NULL, NULL, NULL, L"minwine-p09-two\0+P09 group\0");
    check("three", three != NULL);
    check("circle", FAILS(ChangeServiceConfigW(h, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, NULL, NULL, NULL, L"minwine-p09-three\0", NULL, NULL, NULL), ERROR_CIRCULAR_DEPENDENCY));
    check("three.dependencies", QueryServiceConfigW(three, &u.w, ROOM, &need) && !memcmp(u.w.lpDependencies, L"minwine-p09-two\0+P09 group\0", 28 * sizeof(WCHAR)));
    check("dependents.size", FAILS(EnumDependentServicesW(h, SERVICE_STATE_ALL, NULL, 0, &need, &got), ERROR_MORE_DATA) && need > 2 * sizeof u.list[0] && got == 0);
    check("dependents", EnumDependentServicesW(h, SERVICE_STATE_ALL, u.list, sizeof u, &need, &got) && got == 2 && !lstrcmpW(u.list[0].lpServiceName, L"minwine-p09-three") && !lstrcmpW(u.list[1].lpServiceName, L"minwine-p09-two"));
    check("dependents.ansi", EnumDependentServicesA(two, SERVICE_INACTIVE, u.list_a, sizeof u, &need, &got) && got == 1 && !strcmp(u.list_a[0].lpDisplayName, "minwine-p09-three"));
    check("dependents.active", EnumDependentServicesW(h, SERVICE_ACTIVE, u.list, sizeof u, &need, &got) && got == 0);
    check("dependents.state", FAILS(EnumDependentServicesW(h, 4, u.list, sizeof u, &need, &got), ERROR_INVALID_PARAMETER));
    SC_HANDLE lost = make(L"minwine-p09-lost", NULL, NULL, NULL, L"minwine-p09-none\0");
    check("start.dependency", FAILS(StartServiceA(lost, 0, NULL), ERROR_SERVICE_DEPENDENCY_DELETED));
    // A dependency on a group closes no circle: One is in the group that
    // this one depends on (native run 52106714478).
    check("circle.group", ChangeServiceConfigW(lost, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, NULL, NULL, NULL, L"+P09 group\0", NULL, NULL, NULL) &&
                              ChangeServiceConfigW(h, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, NULL, NULL, NULL, L"minwine-p09-lost\0", NULL, NULL, NULL) &&
                              ChangeServiceConfigW(h, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, NULL, NULL, NULL, L"", NULL, NULL, NULL));
    check("lost.delete", DeleteService(lost) && CloseServiceHandle(lost));
    CloseServiceHandle(two);
    CloseServiceHandle(three);
    CloseServiceHandle(h);
}

static void optional(void) {
    SC_HANDLE h = OpenServiceW(scm, NAME, SERVICE_ALL_ACCESS);
    SERVICE_DESCRIPTIONW d = {(LPWSTR)L"what it does"};
    check("config2.none", QueryServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, u.b, ROOM, &need) && !u.text);
    check("config2.null", ChangeServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, NULL));
    check("config2.description", ChangeServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, &d));
    check("config2.size", FAILS(QueryServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, NULL, 0, &need), ERROR_INSUFFICIENT_BUFFER) && need == sizeof d + sizeof L"what it does");
    check("config2.read", QueryServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, u.b, need, &need) && !lstrcmpW(u.text, L"what it does"));
    d.lpDescription = NULL;
    check("config2.unchanged", ChangeServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, &d) && QueryServiceConfig2A(h, SERVICE_CONFIG_DESCRIPTION, u.b, ROOM, &need) && !strcmp((char *)u.text, "what it does"));
    SERVICE_DESCRIPTIONA empty = {(LPSTR) ""};
    check("config2.deleted", ChangeServiceConfig2A(h, SERVICE_CONFIG_DESCRIPTION, &empty) && QueryServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, u.b, ROOM, &need) && !u.text);

    SC_ACTION acts[2] = {{SC_ACTION_RESTART, 60000}, {SC_ACTION_NONE, 0}};
    SERVICE_FAILURE_ACTIONSW f = {86400, NULL, (LPWSTR)L"run me", 2, acts};
    check("failure", ChangeServiceConfig2W(h, SERVICE_CONFIG_FAILURE_ACTIONS, &f));
    check("failure.read", QueryServiceConfig2W(h, SERVICE_CONFIG_FAILURE_ACTIONS, u.b, ROOM, &need) && u.failure.dwResetPeriod == 86400 && !lstrcmpW(u.failure.lpCommand, L"run me") && u.failure.cActions == 2 && !memcmp(u.failure.lpsaActions, acts, sizeof acts));
    f.cActions = 0;
    f.lpCommand = (LPWSTR)L"";
    check("failure.delete", ChangeServiceConfig2W(h, SERVICE_CONFIG_FAILURE_ACTIONS, &f) && QueryServiceConfig2W(h, SERVICE_CONFIG_FAILURE_ACTIONS, u.b, ROOM, &need) && u.failure.cActions == 0 && u.failure.dwResetPeriod == 0);
    SC_HANDLE weak = OpenServiceW(scm, NAME, SERVICE_CHANGE_CONFIG);
    f.cActions = 2;
    check("failure.no-start-right", FAILS(ChangeServiceConfig2W(weak, SERVICE_CONFIG_FAILURE_ACTIONS, &f), ERROR_ACCESS_DENIED));
    CloseServiceHandle(weak);

    SERVICE_PRESHUTDOWN_INFO pre = {0};
    check("preshutdown", QueryServiceConfig2W(h, SERVICE_CONFIG_PRESHUTDOWN_INFO, (BYTE *)&pre, sizeof pre, &need) && pre.dwPreshutdownTimeout == 10000);
    SERVICE_DELAYED_AUTO_START_INFO late = {TRUE};
    check("delayed", ChangeServiceConfig2W(h, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, &late) && (late.fDelayedAutostart = 0, QueryServiceConfig2W(h, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, (BYTE *)&late, sizeof late, &need)) && late.fDelayedAutostart == 1);
    SERVICE_SID_INFO sid = {2};
    check("sid.bad", FAILS(ChangeServiceConfig2W(h, SERVICE_CONFIG_SERVICE_SID_INFO, &sid), ERROR_INVALID_PARAMETER));
    SERVICE_REQUIRED_PRIVILEGES_INFOW priv = {(LPWSTR)L"SeBackupPrivilege\0SeRestorePrivilege\0"};
    check("privileges", ChangeServiceConfig2W(h, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, &priv) && QueryServiceConfig2W(h, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, u.b, ROOM, &need) && !memcmp(u.text, priv.pmszRequiredPrivileges, 38 * sizeof(WCHAR)));
    // SERVICE_CONFIG_LAUNCH_PROTECTED is not tried: Windows takes it from an
    // administrator, and nobody can delete the service after it (native run
    // 52106714478).
    check("config2.level", FAILS(ChangeServiceConfig2W(h, 99, &sid), ERROR_INVALID_LEVEL) && FAILS(QueryServiceConfig2W(h, 99, u.b, ROOM, &need), ERROR_INVALID_LEVEL));
    CloseServiceHandle(h);
}

/// Is the service `name` in the `n` entries, stopped?
static int listed(DWORD n, const WCHAR *name) {
    for (DWORD i = 0; i < n; i++)
        if (!lstrcmpW(u.process[i].lpServiceName, name))
            return u.process[i].ServiceStatusProcess.dwCurrentState == SERVICE_STOPPED && !u.process[i].ServiceStatusProcess.dwProcessId;
    return 0;
}

static void enumeration(void) {
    DWORD resume = 0;
    check("enum.size", FAILS(EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, NULL, 0, &need, &got, NULL, L"P09 group"), ERROR_MORE_DATA) && need > sizeof u.process[0]);
    check("enum.group", EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, u.b, need, &need, &got, NULL, L"P09 group") && got == 2 && listed(2, NAME) && listed(2, L"minwine-p09-two"));
    check("enum.none", EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_DRIVER, SERVICE_STATE_ALL, u.b, sizeof u, &need, &got, NULL, L"P09 group") && got == 0);
    check("enum.level", FAILS(EnumServicesStatusExW(scm, 1, SERVICE_WIN32, SERVICE_STATE_ALL, u.b, sizeof u, &need, &got, NULL, NULL), ERROR_INVALID_LEVEL));
    check("enum.type", FAILS(EnumServicesStatusW(scm, 0, SERVICE_STATE_ALL, u.list, sizeof u, &need, &got, NULL), ERROR_INVALID_PARAMETER));
    // Windows run 51923981536: bits of SERVICE_TYPE_ALL, with
    // SERVICE_PKG_SERVICE, are taken, by the numbers as an older header has
    // fewer; no bit and any other bit are not.
    static const DWORD taken[] = {0x30, 0x3F, 0xFF, 0x33F, 0x3FF}, refused[] = {0, 0x400, 0x7FF, 0x800, 0xFFFFFFFF};
    for (int i = 0; i < 5; i++) {
        check("enum.type-taken", FAILS(EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, taken[i], SERVICE_STATE_ALL, NULL, 0, &need, &got, NULL, NULL), ERROR_MORE_DATA) && need);
        check("enum.type-refused", FAILS(EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, refused[i], SERVICE_STATE_ALL, NULL, 0, &need, &got, NULL, NULL), ERROR_INVALID_PARAMETER));
    }
    check("enum.all-types", EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, 0x3FF, SERVICE_STATE_ALL, u.b, sizeof u, &need, &got, NULL, L"P09 group") && got == 2);
    check("enum.type-unknown", FAILS(EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, 0x400, SERVICE_STATE_ALL, u.b, sizeof u, &need, &got, NULL, NULL), ERROR_INVALID_PARAMETER));
    check("enum.ansi", EnumServicesStatusExA(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32_OWN_PROCESS, SERVICE_INACTIVE, u.b, sizeof u, &need, &got, NULL, "p09 GROUP") && got == 2 && strstr(((ENUM_SERVICE_STATUS_PROCESSA *)u.b)[0].lpServiceName, "minwine-p09-"));
    check("enum.active", EnumServicesStatusExA(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, u.b, sizeof u, &need, &got, NULL, "P09 group") && got == 0);
    // A few at a time, by the resume handle: the room fits the longest entry.
    int ours = 0, rounds = 0, more;
    do {
        BYTE small[1200];
        DWORD before = resume;
        SetLastError(0);
        more = !EnumServicesStatusA(scm, SERVICE_WIN32, SERVICE_INACTIVE, (ENUM_SERVICE_STATUSA *)small, sizeof small, &need, &got, &resume);
        if (more && (GetLastError() != ERROR_MORE_DATA || (got == 0 && resume == before)))
            break;
        for (DWORD i = 0; i < got; i++)
            ours += !strncmp(((ENUM_SERVICE_STATUSA *)small)[i].lpServiceName, "minwine-p09-", 12);
    } while (more && ++rounds < 5000);
    check("enum.resume", !more && ours == 3 && resume == 0);
}

static void WINAPI service_main(DWORD argc, LPWSTR *argv) {
    (void)argc;
    (void)argv;
}
static void WINAPI service_main_a(DWORD argc, LPSTR *argv) {
    (void)argc;
    (void)argv;
}
static void WINAPI handler(DWORD control) {
    (void)control;
}
static DWORD WINAPI handler_ex(DWORD control, DWORD type, LPVOID data, LPVOID context) {
    (void)control, (void)type, (void)data, (void)context;
    return 0;
}

static void status(void) {
    SC_HANDLE h = OpenServiceW(scm, L"minwine-p09-two", SERVICE_ALL_ACCESS);
    SERVICE_STATUS s = {0};
    SERVICE_STATUS_PROCESS p = {0};
    check("status", QueryServiceStatus(h, &s) && s.dwServiceType == 16 && s.dwCurrentState == SERVICE_STOPPED && !s.dwControlsAccepted);
    check("status.exit", s.dwWin32ExitCode == ERROR_SERVICE_NEVER_STARTED);
    check("status.ex", QueryServiceStatusEx(h, SC_STATUS_PROCESS_INFO, (BYTE *)&p, sizeof p, &need) && p.dwCurrentState == SERVICE_STOPPED && !p.dwProcessId && need == sizeof p);
    check("status.ex-short", FAILS(QueryServiceStatusEx(h, SC_STATUS_PROCESS_INFO, (BYTE *)&p, sizeof p - 1, &need), ERROR_INSUFFICIENT_BUFFER));
    check("status.ex-level", FAILS(QueryServiceStatusEx(h, 1, (BYTE *)&p, sizeof p, &need), ERROR_INVALID_LEVEL));
    memset(&s, 0, sizeof s);
    check("control.stop", FAILS(ControlService(h, SERVICE_CONTROL_STOP, &s), ERROR_SERVICE_NOT_ACTIVE) && s.dwCurrentState == SERVICE_STOPPED);
    check("control.user", FAILS(ControlService(h, 200, &s), ERROR_SERVICE_NOT_ACTIVE));
    check("control.undefined", FAILS(ControlService(h, 100, &s), ERROR_INVALID_PARAMETER));
    SERVICE_CONTROL_STATUS_REASON_PARAMSW r = {SERVICE_STOP_REASON_FLAG_PLANNED | SERVICE_STOP_REASON_MAJOR_APPLICATION | SERVICE_STOP_REASON_MINOR_MAINTENANCE, (LPWSTR)L"because", {0}};
    check("control-ex", FAILS(ControlServiceExW(h, SERVICE_CONTROL_STOP, SERVICE_CONTROL_STATUS_REASON_INFO, &r), ERROR_SERVICE_NOT_ACTIVE) && r.ServiceStatus.dwCurrentState == SERVICE_STOPPED);
    r.dwReason = 0;
    check("control-ex.reason", FAILS(ControlServiceExA(h, SERVICE_CONTROL_STOP, SERVICE_CONTROL_STATUS_REASON_INFO, &r), ERROR_INVALID_PARAMETER));
    check("control-ex.level", FAILS(ControlServiceExW(h, SERVICE_CONTROL_STOP, 2, &r), ERROR_INVALID_LEVEL));
    CloseServiceHandle(h);

    SERVICE_TABLE_ENTRYW table[2] = {{(LPWSTR)L"x", service_main}, {NULL, NULL}};
    SERVICE_TABLE_ENTRYA table_a[2] = {{(LPSTR) "x", service_main_a}, {NULL, NULL}};
    check("dispatcher", FAILS(StartServiceCtrlDispatcherW(table), ERROR_FAILED_SERVICE_CONTROLLER_CONNECT));
    // Once in a process, though it failed (native run 52106714478).
    check("dispatcher.ansi", FAILS(StartServiceCtrlDispatcherA(table_a), ERROR_SERVICE_ALREADY_RUNNING));
    check("dispatcher.empty", FAILS(StartServiceCtrlDispatcherW(&table[1]), ERROR_SERVICE_ALREADY_RUNNING));
    observe("handler-error", RegisterServiceCtrlHandlerW(L"x", handler) ? 0 : GetLastError());
    check("handlers", !RegisterServiceCtrlHandlerA("x", handler) && !RegisterServiceCtrlHandlerExW(L"x", handler_ex, NULL) && !RegisterServiceCtrlHandlerExA("x", handler_ex, NULL));
    s.dwServiceType = 16;
    s.dwCurrentState = SERVICE_RUNNING;
    s.dwControlsAccepted = SERVICE_ACCEPT_STOP;
    check("set-status", FAILS(SetServiceStatus(NULL, &s), ERROR_INVALID_HANDLE));
    s.dwCurrentState = 99;
    check("set-status.data", FAILS(SetServiceStatus(NULL, &s), ERROR_INVALID_HANDLE));
    check("set-bits", FAILS(SetServiceBits(NULL, SV_TYPE_WORKSTATION, TRUE, TRUE), ERROR_INVALID_DATA));
}

/// Exports that the SDK's import library or headers may lack.
static void by_name(void) {
    HMODULE m = GetModuleHandleW(L"advapi32.dll");
    BOOL(WINAPI *wait)(SC_HANDLE, DWORD, DWORD, HANDLE) = (void *)GetProcAddress(m, "WaitServiceState");
    DWORD(WINAPI *notify)(SC_HANDLE, DWORD, void *) = (void *)GetProcAddress(m, "NotifyServiceStatusChange");
    BOOL(WINAPI *dynamic)(SERVICE_STATUS_HANDLE, DWORD, void **) = (void *)GetProcAddress(m, "QueryServiceDynamicInformation");
    SC_HANDLE h = OpenServiceW(scm, NAME, SERVICE_QUERY_STATUS);
    void *info = NULL;
    check("wait.stopped", wait && wait(h, SERVICE_NOTIFY_STOPPED, INFINITE, NULL));
    check("wait.bad-handle", wait && !wait(NULL, SERVICE_NOTIFY_STOPPED, 0, NULL));
    SetLastError(0);
    check("wait.timeout", wait && !wait(h, SERVICE_NOTIFY_RUNNING, 1, NULL));
    observe("wait-timeout-error", GetLastError());
    HANDLE cancel = CreateEventW(NULL, TRUE, TRUE, NULL);
    SetLastError(0);
    check("wait.cancelled", wait && !wait(h, SERVICE_NOTIFY_RUNNING, INFINITE, cancel));
    observe("wait-cancelled-error", GetLastError());
    CloseHandle(cancel);
    check("notify.no-buffer", notify && returned(notify(h, SERVICE_NOTIFY_STOPPED, NULL), ERROR_INVALID_PARAMETER));
    // Native run 52106714478 gave another answer than FALSE with
    // ERROR_INVALID_HANDLE, and did not print which.
    SetLastError(0);
    check("dynamic.export", dynamic != NULL);
    observe("dynamic", dynamic ? dynamic(NULL, 1, &info) : 0);
    observe("dynamic-error", GetLastError());
    CloseServiceHandle(h);
}

static void locks(void) {
    // Two locks at once were not both given in native run 52106714478.
    SC_LOCK a = LockServiceDatabase(scm), b = LockServiceDatabase(scm);
    check("lock", a != NULL);
    observe("lock-second", b != NULL);
    check("lock.status", QueryServiceLockStatusW(scm, &u.lock, ROOM, &need) && !u.lock.fIsLocked);
    check("lock.status-ansi", QueryServiceLockStatusA(scm, (QUERY_SERVICE_LOCK_STATUSA *)u.b, ROOM, &need));
    check("unlock", UnlockServiceDatabase(a) && (!b || UnlockServiceDatabase(b)));
    check("unlock.again", FAILS(UnlockServiceDatabase(a), ERROR_INVALID_SERVICE_LOCK));
}

static void security(void) {
    SC_HANDLE h = OpenServiceW(scm, NAME, SERVICE_ALL_ACCESS);
    BOOL present = 0, defaulted;
    PACL dacl = NULL;
    check("sd.size", FAILS(QueryServiceObjectSecurity(h, DACL_SECURITY_INFORMATION, NULL, 0, &need), ERROR_INSUFFICIENT_BUFFER) && need > 20);
    check("sd", QueryServiceObjectSecurity(h, DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION, u.b, sizeof u, &need) && IsValidSecurityDescriptor(u.b) && GetSecurityDescriptorDacl(u.b, &present, &dacl, &defaulted) && present && dacl);
    check("sd.nothing", FAILS(QueryServiceObjectSecurity(h, 0, u.b, sizeof u, &need), ERROR_INVALID_PARAMETER));
    SECURITY_DESCRIPTOR none;
    InitializeSecurityDescriptor(&none, 1);
    SetSecurityDescriptorDacl(&none, TRUE, NULL, FALSE);
    check("sd.set", SetServiceObjectSecurity(h, DACL_SECURITY_INFORMATION, &none));
    check("sd.kept", QueryServiceObjectSecurity(h, DACL_SECURITY_INFORMATION, u.b, sizeof u, &need) && GetSecurityDescriptorDacl(u.b, &present, &dacl, &defaulted) && present && !dacl);
    CloseServiceHandle(h);
    h = OpenServiceW(scm, NAME, READ_CONTROL);
    check("sd.no-write", FAILS(SetServiceObjectSecurity(h, DACL_SECURITY_INFORMATION, &none), ERROR_ACCESS_DENIED));
    CloseServiceHandle(h);
    check("sd.manager", QueryServiceObjectSecurity(scm, DACL_SECURITY_INFORMATION, u.b, sizeof u, &need) && IsValidSecurityDescriptor(u.b));
}

static DWORD told, told_what;
static void CALLBACK notified(void *p) {
    SERVICE_NOTIFYW *n = p;
    told++;
    told_what = n->dwNotificationTriggered;
}

/// Waits up to five seconds, alertably, until `n` calls have come: Windows'
/// service sends them when it gets to it (native run 52106714478).
static int told_by_now(DWORD n) {
    for (int i = 0; i < 100 && told < n; i++)
        SleepEx(50, TRUE);
    return told == n;
}

static void notifications(void) {
    SC_HANDLE h = OpenServiceW(scm, NAME, SERVICE_ALL_ACCESS);
    SERVICE_NOTIFYW n = {.dwVersion = SERVICE_NOTIFY_STATUS_CHANGE, .pfnNotifyCallback = notified};
    check("notify.kind", returned(NotifyServiceStatusChangeW(h, SERVICE_NOTIFY_CREATED, &n), ERROR_INVALID_HANDLE));
    check("notify", returned(NotifyServiceStatusChangeW(h, SERVICE_NOTIFY_STOPPED, &n), 0));
    check("notify.not-before-a-wait", told == 0);
    check("notify.stopped", told_by_now(1) && told_what == SERVICE_NOTIFY_STOPPED && n.ServiceStatus.dwCurrentState == SERVICE_STOPPED);
    check("notify.once", returned(NotifyServiceStatusChangeA(h, SERVICE_NOTIFY_STOPPED | SERVICE_NOTIFY_DELETE_PENDING, (SERVICE_NOTIFYA *)&n), 0) && (SleepEx(200, TRUE), told == 1));
    check("delete", DeleteService(h));
    check("notify.deleted", told_by_now(2) && told_what == SERVICE_NOTIFY_DELETE_PENDING);
    check("delete.again", FAILS(DeleteService(h), ERROR_SERVICE_MARKED_FOR_DELETE));
    check("delete.marked", FAILS(make(NAME, NULL, NULL, NULL, NULL), ERROR_SERVICE_MARKED_FOR_DELETE));
    CloseServiceHandle(h);
    check("delete.gone", FAILS(OpenServiceW(scm, NAME, GENERIC_READ), ERROR_SERVICE_DOES_NOT_EXIST));
    const WCHAR *rest[] = {L"minwine-p09-two", L"minwine-p09-three"};
    for (int i = 0; i < 2; i++) {
        h = OpenServiceW(scm, rest[i], DELETE);
        check("delete.rest", DeleteService(h) && CloseServiceHandle(h));
    }
    check("close.manager", CloseServiceHandle(scm));
}

int main(void) {
    managers();
    creation();
    names();
    changes();
    optional();
    enumeration();
    status();
    by_name();
    locks();
    security();
    notifications();
    return finish();
}
