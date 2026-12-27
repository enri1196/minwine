// level: crt
// link: advapi32
//
// M11, D1421: an observing program for Windows. It prints what the answers of
// advapi32.dll that our sources mark inferred are there; nothing is a failure.
//
//   svc.*     services: names, tags, controls, first descriptors, the type that
//             another handle sees, waits
//   notify.*  NotifyServiceStatusChange: when its buffer is filled, which
//             callback is called, what a closed handle still gives
//   log.*     event logs: arguments, a log's own handle as a source, records
//             that are not there, a backup over a file
//   lsa.*     counted strings, accounts, private data, first descriptors
//   cred.*    names with a namespace, the sizes of CredProtect
//   crypt.*   salts, containers and sizes
//   sec.*     ACLs, trustees, privileges, object names
//   other.*   hardware profile, tracing, texts
//   logon.*   LogonUser and CreateProcessWithLogon, only as an account that is not
//             there, or without one
//   encrypt.* files that EncryptFile refuses
//
// Each question runs in a process of its own: one that ends it leaves the others.
// The services, events, accounts and credentials it makes are its own, and all
// but the events are deleted again. No address, name of the computer or of a
// user is printed.
#define _WIN32_WINNT 0x0A00
#define NTDDI_VERSION 0x0A000000
#include <windows.h>
#include <aclapi.h>
#include <dpapi.h>
#include <evntrace.h>
#include <ntsecapi.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <wincred.h>
#include <wincrypt.h>
#include <winsvc.h>

static HMODULE dll;
static const char *only;
static const char *asked;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION || !asked) return EXCEPTION_CONTINUE_SEARCH;
    printf("%s: access violation\n", asked);
    fflush(stdout);
    ExitThread(1);
}

static DWORD WINAPI thread(void *f) {
    ((void (*)(void))f)();
    return 0;
}

/// Run the question `name` in a process of its own.
static void apart(const char *name) {
    char exe[MAX_PATH], line[MAX_PATH + 40];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION p;
    DWORD code = 77;
    GetModuleFileNameA(NULL, exe, sizeof exe);
    snprintf(line, sizeof line, "\"%s\" %s", exe, name);
    if (CreateProcessA(exe, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &p)) {
        WaitForSingleObject(p.hProcess, 60000);
        GetExitCodeProcess(p.hProcess, &code);
        CloseHandle(p.hProcess), CloseHandle(p.hThread);
    }
    if (code) printf("%s: the process ended with %#lx\n", name, code);
}

/// Run `f`; one that waits for ever is left behind.
static void ask(const char *name, void (*f)(void)) {
    if (!only) {
        apart(name);
        return;
    }
    if (strcmp(only, name)) return;
    asked = name;
    HANDLE t = CreateThread(NULL, 0, thread, (void *)f, 0, NULL);
    if (WaitForSingleObject(t, 40000)) printf("%s: still running after 40 s\n", name);
    CloseHandle(t);
    fflush(stdout);
    asked = NULL;
}
#define ASK(f) ask(#f, f)

/// The last error of a call that failed, 0 for one that did not.
static DWORD error_of(BOOL ok) {
    return ok ? 0 : GetLastError();
}

static const char *yes(BOOL b) {
    return b ? "yes" : "no";
}

static void sddl(const char *name, PSECURITY_DESCRIPTOR sd, SECURITY_INFORMATION info) {
    char *text = NULL;
    if (ConvertSecurityDescriptorToStringSecurityDescriptorA(sd, 1, info, &text, NULL)) printf("%s: %s\n", name, text);
    else printf("%s: no text, error %lu\n", name, GetLastError());
    LocalFree(text);
}

#define OGD (OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION)

// ------------------------------------------------------------------- services

static SC_HANDLE manager;

static SC_HANDLE make(const wchar_t *name, const wchar_t *path, const wchar_t *group, DWORD *tag, const wchar_t *needs) {
    return CreateServiceW(manager, name, NULL, SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START,
                          SERVICE_ERROR_IGNORE, path, group, tag, needs, NULL, NULL);
}

static void drop(SC_HANDLE h) {
    if (!h) return;
    DeleteService(h);
    CloseServiceHandle(h);
}

static void svc_names(void) {
    wchar_t room[300];
    DWORD count = 300;
    printf("svc.create.null-name: error %lu\n", error_of(make(NULL, L"x.exe", NULL, NULL, NULL) != NULL));
    printf("svc.display-of-null: error %lu\n", error_of(GetServiceDisplayNameW(manager, NULL, room, &count)));
    count = 300;
    printf("svc.name-of-null: error %lu\n", error_of(GetServiceKeyNameW(manager, NULL, room, &count)));
    count = 300;
    printf("svc.name-of-empty: error %lu\n", error_of(GetServiceKeyNameW(manager, L"", room, &count)));
    printf("svc.open.null-name: error %lu\n", error_of(OpenServiceW(manager, NULL, SERVICE_QUERY_STATUS) != NULL));
    printf("svc.open.empty-name: error %lu\n", error_of(OpenServiceW(manager, L"", SERVICE_QUERY_STATUS) != NULL));
    static const wchar_t *const needs[] = {L"a/b\0", L"+\0", L"m11_probe_absent\0"};
    for (int i = 0; i < 3; i++) {
        SC_HANDLE h = make(L"m11_probe_needs", L"x.exe", NULL, NULL, needs[i]);
        printf("svc.create.dependency.%ls: error %lu\n", needs[i], error_of(h != NULL));
        static __thread union {
            QUERY_SERVICE_CONFIGW c;
            BYTE room[4096];
        } u;
        DWORD need;
        if (h && QueryServiceConfigW(h, &u.c, sizeof u, &need)) printf("svc.config.dependency: %ls\n", u.c.lpDependencies);
        drop(h);
    }
    DWORD tag = 77;
    SC_HANDLE h = make(L"m11_probe_tag", L"x.exe", NULL, &tag, NULL);
    DWORD e = error_of(h != NULL);
    printf("svc.create.tag-without-group: error %lu tag %lu\n", e, tag);
    drop(h);
    for (int i = 0; i < 2; i++) {
        tag = 77;
        h = make(L"m11_probe_tag", L"x.exe", L"m11_probe_group", &tag, NULL);
        e = error_of(h != NULL);
        printf("svc.create.tag.%d: error %lu tag is 0: %s, is 77: %s\n", i, e, yes(!tag), yes(tag == 77));
        drop(h);
    }
}

static void svc_other_computer(void) {
    SC_HANDLE h = OpenSCManagerW(L"\\\\m11-no-such-computer", NULL, SC_MANAGER_CONNECT);
    printf("svc.other-computer: error %lu\n", error_of(h != NULL));
}

static void svc_config(void) {
    static __thread union {
        QUERY_SERVICE_CONFIGW c;
        BYTE room[4096];
    } u;
    DWORD need;
    SC_HANDLE h = make(L"m11_probe_path", L"%SystemRoot%\\m11_none.exe", NULL, NULL, NULL);
    if (QueryServiceConfigW(h, &u.c, sizeof u, &need))
        printf("svc.config.path: has the variable: %s\n", yes(wcschr(u.c.lpBinaryPathName, '%') != NULL));
    static const DWORD codes[] = {0, 1, 4, 5, 11, 12, 13, 14, 15, 16, 96, 127, 128, 255, 256};
    for (size_t i = 0; i < sizeof codes / sizeof *codes; i++) {
        SERVICE_STATUS st;
        printf("svc.control.%lu: error %lu\n", codes[i], error_of(ControlService(h, codes[i], &st)));
    }
    printf("svc.control.not-87:");
    for (DWORD i = 0; i < 128; i++) {
        SERVICE_STATUS st;
        DWORD e = error_of(ControlService(h, i, &st));
        if (e != 87) printf(" %lu:%lu", i, e);
    }
    printf("\n");
    // The right that 96 needs.
    for (DWORD right = SERVICE_QUERY_CONFIG; right <= SERVICE_USER_DEFINED_CONTROL; right *= 2) {
        SERVICE_STATUS st;
        SC_HANDLE one = OpenServiceW(manager, L"m11_probe_path", right);
        printf("svc.control.96.right-%#lx: error %lu\n", right, error_of(ControlService(one, 96, &st)));
        CloseServiceHandle(one);
    }
    // What another handle says of a type that this one changed.
    SC_HANDLE other = OpenServiceW(manager, L"m11_probe_path", SERVICE_ALL_ACCESS);
    ChangeServiceConfigW(h, SERVICE_WIN32_SHARE_PROCESS, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, NULL, NULL, NULL, NULL, NULL, NULL,
                         NULL);
    SERVICE_STATUS st = {0}, st2 = {0};
    QueryServiceStatus(h, &st), QueryServiceStatus(other, &st2);
    printf("svc.type-changed: this handle %#lx another %#lx\n", st.dwServiceType, st2.dwServiceType);
    SC_HANDLE later = OpenServiceW(manager, L"m11_probe_path", SERVICE_ALL_ACCESS);
    QueryServiceStatus(later, &st);
    QueryServiceConfigW(later, &u.c, sizeof u, &need);
    printf("svc.type-changed: a later handle %#lx its configuration %#lx\n", st.dwServiceType, u.c.dwServiceType);
    CloseServiceHandle(later);
    static __thread union {
        ENUM_SERVICE_STATUSW list[1];
        BYTE room[262144];
    } all;
    for (int i = 0; i < 2; i++) {
        DWORD n = 0, resume = 0;
        EnumServicesStatusW(manager, i ? SERVICE_WIN32_SHARE_PROCESS : SERVICE_WIN32_OWN_PROCESS, SERVICE_STATE_ALL, all.list, sizeof all, &need, &n,
                            &resume);
        for (DWORD j = 0; j < n; j++)
            if (!wcscmp(all.list[j].lpServiceName, L"m11_probe_path"))
                printf("svc.type-changed: listed as %s, %#lx\n", i ? "shared" : "own", all.list[j].ServiceStatus.dwServiceType);
    }
    BYTE sd[2048];
    if (QueryServiceObjectSecurity(h, OGD, sd, sizeof sd, &need)) sddl("svc.descriptor", sd, OGD);
    if (QueryServiceObjectSecurity(manager, OGD, sd, sizeof sd, &need)) sddl("svc.manager-descriptor", sd, OGD);
    // Deleted through the other handle.
    DeleteService(other);
    printf("svc.deleted.config: error %lu\n", error_of(QueryServiceConfigW(h, &u.c, sizeof u, &need)));
    printf("svc.deleted.status: error %lu\n", error_of(QueryServiceStatus(h, &st)));
    printf("svc.deleted.again: error %lu\n", error_of(DeleteService(h)));
    printf("svc.deleted.change: error %lu\n",
           error_of(ChangeServiceConfigW(h, SERVICE_NO_CHANGE, SERVICE_DISABLED, SERVICE_NO_CHANGE, NULL, NULL, NULL, NULL, NULL,
                                         NULL, NULL)));
    CloseServiceHandle(other), CloseServiceHandle(h);
}

static void svc_wait(void) {
    DWORD(WINAPI *wait)(SC_HANDLE, DWORD, DWORD, HANDLE) = (void *)GetProcAddress(dll, "WaitServiceState");
    if (!wait) {
        printf("svc.wait: absent\n");
        return;
    }
    SC_HANDLE h = make(L"m11_probe_wait", L"x.exe", NULL, NULL, NULL);
    HANDLE ev = CreateEventA(NULL, TRUE, TRUE, NULL);
    SetLastError(1);
    printf("svc.wait.timeout: %lu", wait(h, SERVICE_NOTIFY_RUNNING, 200, NULL));
    printf(" error %lu\n", GetLastError());
    SetLastError(1);
    printf("svc.wait.event: %lu", wait(h, SERVICE_NOTIFY_RUNNING, 5000, ev));
    printf(" error %lu\n", GetLastError());
    SetLastError(1);
    printf("svc.wait.stopped: %lu", wait(h, SERVICE_NOTIFY_STOPPED, 200, NULL));
    printf(" error %lu\n", GetLastError());
    SetLastError(1);
    printf("svc.wait.no-state: %lu", wait(h, 0, 200, NULL));
    printf(" error %lu\n", GetLastError());
    CloseHandle(ev);
    drop(h);
}

static void svc_dispatcher(void) {
    printf("svc.dispatcher.null: error %lu\n", error_of(StartServiceCtrlDispatcherW(NULL)));
}

// -------------------------------------------------------------- notifications

static __thread int first_calls, second_calls;
static __thread DWORD status_there, event_there;

static VOID CALLBACK first(void *p) {
    SERVICE_NOTIFYW *n = p;
    first_calls++, status_there = n->dwNotificationStatus, event_there = n->dwNotificationTriggered;
}

static VOID CALLBACK second(void *p) {
    (void)p;
    second_calls++;
}

#define MARK 0x5A5A5A5A

static SERVICE_NOTIFYW request(void) {
    SERVICE_NOTIFYW n = {.dwVersion = SERVICE_NOTIFY_STATUS_CHANGE, .pfnNotifyCallback = first};
    n.dwNotificationStatus = n.dwNotificationTriggered = n.ServiceStatus.dwCurrentState = MARK;
    return n;
}

static void notify_buffer(void) {
    SC_HANDLE h = make(L"m11_probe_notify", L"x.exe", NULL, NULL, NULL);
    SERVICE_NOTIFYW n = request();
    printf("notify.stopped: %lu\n", NotifyServiceStatusChangeW(h, SERVICE_NOTIFY_STOPPED, &n));
    Sleep(1000);
    printf("notify.stopped.before-the-wait: status filled %s, state filled %s, event filled %s, calls %d\n",
           yes(n.dwNotificationStatus != MARK), yes(n.ServiceStatus.dwCurrentState != MARK),
           yes(n.dwNotificationTriggered != MARK), first_calls);
    SleepEx(1000, TRUE);
    printf("notify.stopped.after-the-wait: status %lu state %lu event %#lx calls %d\n", n.dwNotificationStatus,
           n.ServiceStatus.dwCurrentState, n.dwNotificationTriggered, first_calls);
    // Asked for, and the callback replaced before it can come.
    SERVICE_NOTIFYW m = request();
    first_calls = 0;
    SC_HANDLE again = OpenServiceW(manager, L"m11_probe_notify", SERVICE_ALL_ACCESS);
    DWORD r = NotifyServiceStatusChangeW(again, SERVICE_NOTIFY_STOPPED, &m);
    m.pfnNotifyCallback = second;
    SleepEx(1000, TRUE);
    printf("notify.callback-replaced: %lu, the first called %d, the second %d\n", r, first_calls, second_calls);
    // The handle closed when the notification waits for the thread.
    CloseServiceHandle(again);
    again = OpenServiceW(manager, L"m11_probe_notify", SERVICE_ALL_ACCESS);
    m = request(), first_calls = 0;
    r = NotifyServiceStatusChangeW(again, SERVICE_NOTIFY_STOPPED, &m);
    Sleep(1000);
    BOOL closed = CloseServiceHandle(again);
    SleepEx(1000, TRUE);
    printf("notify.closed-before-the-wait: %lu, closed %s, calls %d, buffer filled %s\n", r, yes(closed), first_calls,
           yes(m.dwNotificationStatus != MARK));
    // Two requests of one handle.
    again = OpenServiceW(manager, L"m11_probe_notify", SERVICE_ALL_ACCESS);
    m = request();
    n = request();
    r = NotifyServiceStatusChangeW(again, SERVICE_NOTIFY_RUNNING, &m);
    printf("notify.two-of-a-handle: %lu, then %lu\n", r, NotifyServiceStatusChangeW(again, SERVICE_NOTIFY_PAUSED, &n));
    // A state that it was told of.
    CloseServiceHandle(again), again = OpenServiceW(manager, L"m11_probe_notify", SERVICE_ALL_ACCESS);
    for (int i = 0; i < 2; i++) {
        m = request(), first_calls = 0;
        r = NotifyServiceStatusChangeW(again, SERVICE_NOTIFY_STOPPED, &m);
        SleepEx(1000, TRUE);
        printf("notify.stopped-asked.%d: %lu calls %d\n", i, r, first_calls);
    }
    m = request(), first_calls = 0;
    CloseServiceHandle(again), again = OpenServiceW(manager, L"m11_probe_notify", SERVICE_ALL_ACCESS);
    r = NotifyServiceStatusChangeW(again, SERVICE_NOTIFY_DELETE_PENDING, &m);
    DeleteService(h);
    SleepEx(1000, TRUE);
    printf("notify.delete-pending: %lu calls %d event %#lx type %#lx\n", r, first_calls, m.dwNotificationTriggered,
           m.ServiceStatus.dwServiceType);
    printf("notify.of-a-deleted-one: %lu\n", NotifyServiceStatusChangeW(again, SERVICE_NOTIFY_RUNNING, &m));
    m.dwVersion = 7;
    printf("notify.version-7: %lu\n", NotifyServiceStatusChangeW(h, SERVICE_NOTIFY_RUNNING, &m));
    CloseServiceHandle(again);
    drop(h);
    printf("notify.without-suffix: %s\n", yes(GetProcAddress(dll, "NotifyServiceStatusChange") != NULL));
}

static DWORD WINAPI come_and_go(void *unused) {
    (void)unused;
    drop(make(L"m11_probe_made", L"x.exe", NULL, NULL, NULL));
    return 0;
}

static void notify_created(void) {
    SC_HANDLE m = OpenSCManagerW(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    SERVICE_NOTIFYW n = request();
    printf("notify.created: %lu\n", NotifyServiceStatusChangeW(m, SERVICE_NOTIFY_CREATED, &n));
    HANDLE t = CreateThread(NULL, 0, come_and_go, NULL, 0, NULL);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    Sleep(1000);
    printf("notify.created.before-the-wait: status filled %s, event filled %s, calls %d\n", yes(n.dwNotificationStatus != MARK),
           yes(n.dwNotificationTriggered != MARK), first_calls);
    SleepEx(2000, TRUE);
    printf("notify.created.after-the-wait: status %lu event %#lx calls %d names %ls type %#lx state %lu\n",
           n.dwNotificationStatus, n.dwNotificationTriggered, first_calls, n.pszServiceNames ? n.pszServiceNames : L"(null)",
           n.ServiceStatus.dwServiceType, n.ServiceStatus.dwCurrentState);
    n = request(), first_calls = 0;
    printf("notify.deleted: %lu\n", NotifyServiceStatusChangeW(m, SERVICE_NOTIFY_DELETED, &n));
    CloseHandle(CreateThread(NULL, 0, come_and_go, NULL, 0, NULL));
    SleepEx(3000, TRUE);
    printf("notify.deleted.after-the-wait: status %lu event %#lx calls %d names %ls type %#lx state %lu\n", n.dwNotificationStatus,
           n.dwNotificationTriggered, first_calls, first_calls && n.pszServiceNames ? n.pszServiceNames : L"(null)",
           n.ServiceStatus.dwServiceType, n.ServiceStatus.dwCurrentState);
    CloseServiceHandle(m);
}

// ----------------------------------------------------------------- event logs

/// The last record of `log`, or NULL.
static EVENTLOGRECORD *last_record(HANDLE log, BYTE *room, DWORD size) {
    DWORD got = 0, need;
    return ReadEventLogW(log, EVENTLOG_SEQUENTIAL_READ | EVENTLOG_BACKWARDS_READ, 0, room, size, &got, &need) && got
               ? (EVENTLOGRECORD *)room
               : NULL;
}

static void log_write(void) {
    printf("log.source.null: error %lu\n", error_of(RegisterEventSourceW(NULL, NULL) != NULL));
    printf("log.source.empty: error %lu\n", error_of(RegisterEventSourceW(NULL, L"") != NULL));
    printf("log.open.null: error %lu\n", error_of(OpenEventLogW(NULL, NULL) != NULL));
    HANDLE s = RegisterEventSourceW(NULL, L"m11_probe_source"), log = OpenEventLogW(NULL, L"Application");
    const wchar_t *texts[2] = {NULL, L"two"};
    BYTE data[4] = {1, 2, 3, 4}, *room = malloc(65536);
    printf("log.type.0x40: error %lu\n", error_of(ReportEventW(s, 0x40, 0, 1, NULL, 0, 0, NULL, NULL)));
    printf("log.type.3: error %lu\n", error_of(ReportEventW(s, 3, 0, 1, NULL, 0, 0, NULL, NULL)));
    printf("log.type.taken:");
    for (WORD i = 0; i < 40; i++)
        if (ReportEventW(s, i, 0, 1, NULL, 0, 0, NULL, NULL)) printf(" %u", i);
    printf("\nlog.type.0xffff: error %lu\n", error_of(ReportEventW(s, 0xFFFF, 0, 1, NULL, 0, 0, NULL, NULL)));
    printf("log.null-string: error %lu\n", error_of(ReportEventW(s, EVENTLOG_INFORMATION_TYPE, 0, 4711, NULL, 2, 4, texts, data)));
    Sleep(500);
    EVENTLOGRECORD *r = last_record(log, room, 65536);
    if (r && r->EventID == 4711)
        printf("log.null-string.read: strings %u, the first is empty: %s, data %lu\n", r->NumStrings,
               yes(!*(wchar_t *)((BYTE *)r + r->StringOffset)), r->DataLength);
    else printf("log.null-string.read: another record is the last\n");
    DWORD e = error_of(ReportEventW(log, EVENTLOG_INFORMATION_TYPE, 0, 4712, NULL, 0, 0, NULL, NULL));
    printf("log.own-handle: error %lu\n", e);
    Sleep(500);
    CloseEventLog(log), log = OpenEventLogW(NULL, L"Application");
    r = last_record(log, room, 65536);
    if (r && r->EventID == 4712) printf("log.own-handle.source: %ls\n", (wchar_t *)(r + 1));
    DWORD oldest = 0, count = 0, got, need;
    GetOldestEventLogRecord(log, &oldest), GetNumberOfEventLogRecords(log, &count);
    printf("log.seek.past-the-end: error %lu\n",
           error_of(ReadEventLogW(log, EVENTLOG_SEEK_READ | EVENTLOG_FORWARDS_READ, oldest + count + 1000, room, 65536, &got, &need)));
    printf("log.seek.0: error %lu\n",
           error_of(ReadEventLogW(log, EVENTLOG_SEEK_READ | EVENTLOG_FORWARDS_READ, 0, room, 65536, &got, &need)));
    printf("log.read.no-way: error %lu\n", error_of(ReadEventLogW(log, EVENTLOG_SEQUENTIAL_READ, 0, room, 65536, &got, &need)));
    printf("log.read.both-ways: error %lu\n",
           error_of(ReadEventLogW(log, EVENTLOG_SEQUENTIAL_READ | EVENTLOG_FORWARDS_READ | EVENTLOG_BACKWARDS_READ, 0, room, 65536,
                                  &got, &need)));
    CloseEventLog(log), DeregisterEventSource(s), free(room);
}

static void log_null_strings(void) {
    HANDLE s = RegisterEventSourceW(NULL, L"m11_probe_source");
    printf("log.strings.null: error %lu\n", error_of(ReportEventW(s, 4, 0, 4713, NULL, 2, 0, NULL, NULL)));
}

static void log_null_data(void) {
    HANDLE s = RegisterEventSourceW(NULL, L"m11_probe_source");
    printf("log.data.null: error %lu\n", error_of(ReportEventW(s, 4, 0, 4714, NULL, 0, 16, NULL, NULL)));
}

static void log_backup(void) {
    wchar_t file[MAX_PATH];
    GetTempPathW(MAX_PATH, file), wcscat(file, L"m11_probe.evt");
    HANDLE log = OpenEventLogW(NULL, L"Application");
    CloseHandle(CreateFileW(file, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    printf("log.backup.over-a-file: error %lu\n", error_of(BackupEventLogW(log, file)));
    DeleteFileW(file);
    CloseEventLog(log);
}

static void log_other_computer(void) {
    printf("log.other-computer: error %lu\n", error_of(OpenEventLogW(L"\\\\m11-no-such-computer", L"Application") != NULL));
}

/// An event whose handle is closed before the log changes.
static void log_notify(void) {
    HANDLE log = OpenEventLogW(NULL, L"Application"), ev = CreateEventA(NULL, FALSE, FALSE, NULL), mine;
    HANDLE s = RegisterEventSourceW(NULL, L"m11_probe_source");
    DuplicateHandle(GetCurrentProcess(), ev, GetCurrentProcess(), &mine, 0, FALSE, DUPLICATE_SAME_ACCESS);
    printf("log.notify: error %lu\n", error_of(NotifyChangeEventLog(log, ev)));
    CloseHandle(ev);
    ReportEventW(s, 4, 0, 4715, NULL, 0, 0, NULL, NULL);
    // Windows tells at most once in five seconds (Learn).
    printf("log.notify.handle-closed: the event is set: %s\n", yes(!WaitForSingleObject(mine, 12000)));
    printf("log.notify.no-event: error %lu\n", error_of(NotifyChangeEventLog(log, (HANDLE)0x7770)));
    CloseEventLog(log), DeregisterEventSource(s), CloseHandle(mine);
}

// ------------------------------------------------------------------------ LSA

static LSA_HANDLE policy;

static LSA_UNICODE_STRING counted(const wchar_t *s) {
    LSA_UNICODE_STRING u = {(USHORT)(2 * wcslen(s)), (USHORT)(2 * wcslen(s) + 2), (wchar_t *)s};
    return u;
}

static LSA_HANDLE open_policy(void) {
    LSA_OBJECT_ATTRIBUTES a = {sizeof a};
    LSA_HANDLE h = NULL;
    NTSTATUS s = LsaOpenPolicy(NULL, &a, POLICY_ALL_ACCESS, &h);
    if (s) printf("lsa.open: %#lx\n", s);
    return h;
}

static BYTE sid_room[SECURITY_MAX_SID_SIZE];

/// S-1-5-21-1-2-3-4: nobody's.
static PSID nobody(void) {
    SID_IDENTIFIER_AUTHORITY nt = {SECURITY_NT_AUTHORITY};
    InitializeSid(sid_room, &nt, 5);
    static const DWORD subs[5] = {21, 1, 2, 3, 4};
    for (int i = 0; i < 5; i++) *GetSidSubAuthority(sid_room, i) = subs[i];
    return sid_room;
}

static void lsa_odd_length(void) {
    LSA_UNICODE_STRING u = counted(L"SeBatchLogonRight");
    u.Length--;
    printf("lsa.right.odd-length: %#lx\n", LsaAddAccountRights(policy, nobody(), &u, 1));
    LsaRemoveAccountRights(policy, nobody(), TRUE, NULL, 0);
}

static void lsa_null_text(void) {
    LSA_UNICODE_STRING u = {8, 8, NULL};
    printf("lsa.right.null-text: %#lx\n", LsaAddAccountRights(policy, nobody(), &u, 1));
    LsaRemoveAccountRights(policy, nobody(), TRUE, NULL, 0);
}

static void lsa_private_data(void) {
    LSA_UNICODE_STRING a = counted(L"M11_Probe_Data"), b = counted(L"m11_probe_data"), v = counted(L"value"), *got = NULL;
    printf("lsa.private.store: %#lx\n", LsaStorePrivateData(policy, &a, &v));
    NTSTATUS s = LsaRetrievePrivateData(policy, &b, &got);
    printf("lsa.private.other-case: %#lx, there: %s\n", s, yes(!s && got));
    if (!s) LsaFreeMemory(got);
    s = LsaRetrievePrivateData(policy, &a, &got);
    printf("lsa.private.same-case: %#lx, there: %s\n", s, yes(!s && got));
    printf("lsa.private.delete: %#lx\n", LsaStorePrivateData(policy, &a, NULL));
    printf("lsa.private.delete-again: %#lx\n", LsaStorePrivateData(policy, &a, NULL));
}

static void lsa_lookup(void) {
    SID_IDENTIFIER_AUTHORITY nt = {SECURITY_NT_AUTHORITY};
    PSID sids[2] = {NULL, nobody()};
    AllocateAndInitializeSid(&nt, 2, 32, 9999, 0, 0, 0, 0, 0, 0, &sids[0]);
    LSA_REFERENCED_DOMAIN_LIST *domains = NULL;
    LSA_TRANSLATED_NAME *names = NULL;
    NTSTATUS s = LsaLookupSids(policy, 2, sids, &domains, &names);
    printf("lsa.lookup.no-name: %#lx\n", s);
    for (int i = 0; names && i < 2; i++)
        printf("lsa.lookup.no-name.%d: name %.*ls use %d domain %ld\n", i, names[i].Name.Length / 2,
               names[i].Name.Buffer ? names[i].Name.Buffer : L"", names[i].Use, names[i].DomainIndex);
    LsaFreeMemory(domains), LsaFreeMemory(names), FreeSid(sids[0]);
}

static void lsa_accounts(void) {
    NTSTATUS(WINAPI *create)(LSA_HANDLE, PSID, ACCESS_MASK, LSA_HANDLE *) = (void *)GetProcAddress(dll, "LsaCreateAccount");
    NTSTATUS(WINAPI *open)(LSA_HANDLE, PSID, ACCESS_MASK, LSA_HANDLE *) = (void *)GetProcAddress(dll, "LsaOpenAccount");
    NTSTATUS(WINAPI *add)(LSA_HANDLE, PRIVILEGE_SET *) = (void *)GetProcAddress(dll, "LsaAddPrivilegesToAccount");
    NTSTATUS(WINAPI *rem)(LSA_HANDLE, BOOLEAN, PRIVILEGE_SET *) = (void *)GetProcAddress(dll, "LsaRemovePrivilegesFromAccount");
    NTSTATUS(WINAPI *set)(LSA_HANDLE, ULONG) = (void *)GetProcAddress(dll, "LsaSetSystemAccessAccount");
    NTSTATUS(WINAPI *del)(LSA_HANDLE) = (void *)GetProcAddress(dll, "LsaDelete");
    NTSTATUS(WINAPI *security)(LSA_HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR *) =
        (void *)GetProcAddress(dll, "LsaQuerySecurityObject");
    PSECURITY_DESCRIPTOR sd = NULL;
    if (security && !security(policy, OGD, &sd)) sddl("lsa.policy-descriptor", sd, OGD);
    LSA_HANDLE a = NULL, b = NULL;
    if (!create || !open || !add || !rem || !set || !del) {
        printf("lsa.accounts: absent\n");
        return;
    }
    printf("lsa.account.create: %#lx\n", create(policy, nobody(), 0xF000F, &a));
    printf("lsa.account.create-again: %#lx\n", create(policy, nobody(), 0xF000F, &b));
    sd = NULL;
    if (security && !security(a, OGD, &sd)) sddl("lsa.account-descriptor", sd, OGD);
    // SeBackupPrivilege.
    PRIVILEGE_SET p = {1, 0, {{{17, 0}, 0}}};
    printf("lsa.account.add-privilege: %#lx\n", add(a, &p));
    printf("lsa.account.remove-all: %#lx\n", rem(a, TRUE, NULL));
    NTSTATUS s = open(policy, nobody(), 0xF000F, &b);
    printf("lsa.account.there-without-privileges: %#lx\n", s);
    if (!s) LsaClose(b);
    printf("lsa.account.system-access.0x8000: %#lx\n", set(a, 0x8000));
    printf("lsa.account.system-access.1: %#lx\n", set(a, 1));
    // The handle is not closed again: that ended the process (native run 52144912557).
    printf("lsa.delete: %#lx\n", del(a));
}

static void lsa_delete_policy(void) {
    NTSTATUS(WINAPI *del)(LSA_HANDLE) = (void *)GetProcAddress(dll, "LsaDelete");
    printf("lsa.delete.policy: %#lx\n", del(policy));
    LSA_HANDLE again = open_policy();
    printf("lsa.delete.policy.still-opens: %s\n", yes(again != NULL));
    LsaClose(again);
}

static void lsa_other_computer(void) {
    LSA_UNICODE_STRING name = counted(L"\\\\m11-no-such-computer");
    LSA_OBJECT_ATTRIBUTES a = {sizeof a};
    LSA_HANDLE h = NULL;
    printf("lsa.other-computer: %#lx\n", LsaOpenPolicy(&name, &a, POLICY_LOOKUP_NAMES, &h));
    NTSTATUS(WINAPI *sce)(LSA_UNICODE_STRING *, LSA_OBJECT_ATTRIBUTES *, ACCESS_MASK, LSA_HANDLE *) =
        (void *)GetProcAddress(dll, "LsaOpenPolicySce");
    if (sce) printf("lsa.open-sce: %#lx\n", sce(NULL, &a, POLICY_LOOKUP_NAMES, &h));
    else printf("lsa.open-sce: absent\n");
}

// ---------------------------------------------------------------- credentials

static void cred_names(void) {
    CREDENTIALW c = {.Type = CRED_TYPE_GENERIC, .TargetName = (wchar_t *)L"m11_probe_target", .CredentialBlobSize = 3,
                     .CredentialBlob = (BYTE *)"abc", .Persist = CRED_PERSIST_SESSION, .UserName = (wchar_t *)L"someone"};
    printf("cred.write: error %lu\n", error_of(CredWriteW(&c, 0)));
    static const wchar_t *const names[] = {L"m11_probe_target", L"LegacyGeneric:target=m11_probe_target", L"M11_PROBE_TARGET"};
    for (int i = 0; i < 3; i++) {
        CREDENTIALW *got = NULL;
        DWORD e = error_of(CredReadW(names[i], CRED_TYPE_GENERIC, 0, &got));
        printf("cred.read.%ls: error %lu name %ls\n", names[i], e, got ? got->TargetName : L"(none)");
        CredFree(got);
    }
    c.TargetName = (wchar_t *)L"LegacyGeneric:target=m11_probe_target", c.CredentialBlobSize = 1;
    printf("cred.write.with-namespace: error %lu\n", error_of(CredWriteW(&c, 0)));
    CREDENTIALW *got = NULL;
    if (CredReadW(names[0], CRED_TYPE_GENERIC, 0, &got)) printf("cred.write.with-namespace.blob: %lu bytes\n", got->CredentialBlobSize);
    CredFree(got);
    printf("cred.delete: error %lu\n", error_of(CredDeleteW(names[1], CRED_TYPE_GENERIC, 0)));
    printf("cred.delete-again: error %lu\n", error_of(CredDeleteW(names[0], CRED_TYPE_GENERIC, 0)));
}

static void cred_protect(void) {
    static wchar_t text[70001], out[400000], back[70001];
    for (int i = 0; i < 3; i++) {
        DWORD n = (DWORD[]){5, 32768, 70000}[i], room = 400000;
        wmemset(text, 'x', n), text[n] = 0;
        CRED_PROTECTION_TYPE type = 9;
        SetLastError(0);
        BOOL ok = CredProtectW(FALSE, text, n + 1, out, &room, &type);
        DWORD e = error_of(ok);
        printf("cred.protect.%lu: error %lu type %d, size stored is the text's: %s\n", n, e, type, yes(room == wcslen(out) + 1));
        if (!ok) continue;
        DWORD of_text = room, small = 1;
        ok = CredProtectW(FALSE, text, n + 1, out, &small, NULL);
        printf("cred.protect.%lu.no-room: error %lu, the size is told: %s\n", n, error_of(ok), yes(small == of_text));
        room = 400000;
        CredProtectW(FALSE, text, n + 1, out, &room, NULL);
        room = 70001;
        ok = CredUnprotectW(FALSE, out, (DWORD)wcslen(out) + 1, back, &room);
        printf("cred.unprotect.%lu: error %lu size %lu same %s\n", n, error_of(ok), room, yes(!wmemcmp(text, back, n)));
    }
}

// ------------------------------------------------------------------ CryptoAPI

static BOOL digest(HCRYPTPROV p, HCRYPTKEY key, DWORD flags, const BYTE *data, DWORD n, BYTE out[16]) {
    HCRYPTHASH h;
    DWORD size = 16;
    if (!CryptCreateHash(p, CALG_MD5, 0, 0, &h)) return FALSE;
    BOOL ok = (key ? CryptHashSessionKey(h, key, flags) : CryptHashData(h, data, n, 0)) && CryptGetHashParam(h, HP_HASHVAL, out, &size, 0);
    CryptDestroyHash(h);
    return ok;
}

static void crypt_salt(void) {
    HCRYPTPROV p;
    CryptAcquireContextA(&p, NULL, MS_DEF_PROV_A, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT);
    struct {
        BLOBHEADER h;
        DWORD size;
        BYTE key[5];
    } blob = {{PLAINTEXTKEYBLOB, CUR_BLOB_VERSION, 0, CALG_RC4}, 5, {1, 2, 3, 4, 5}};
    HCRYPTKEY k = 0;
    printf("crypt.salt.import: error %#lx\n", error_of(CryptImportKey(p, (BYTE *)&blob, sizeof blob.h + 9, 0, CRYPT_EXPORTABLE, &k)));
    BYTE salt[11], got[16] = {0}, alone[16], with[16], both[16] = {1, 2, 3, 4, 5};
    memset(salt, 7, sizeof salt), memcpy(both + 5, salt, 11);
    printf("crypt.salt.set: error %#lx\n", error_of(CryptSetKeyParam(k, KP_SALT, salt, 0)));
    digest(p, 0, 0, both, 5, alone), digest(p, 0, 0, both, 16, with);
    BOOL ok = digest(p, k, CRYPT_LITTLE_ENDIAN, NULL, 0, got);
    printf("crypt.salt.hash-session-key: %s, of the key alone %s, with the salt %s\n", yes(ok), yes(!memcmp(got, alone, 16)),
           yes(!memcmp(got, with, 16)));
    DWORD len = 0xFFFFFFFF;
    printf("crypt.size.wrapped: error %#lx", error_of(CryptEncrypt(k, 0, TRUE, 0, NULL, &len, 0)));
    printf(" size %#lx\n", len);
    BYTE room[64];
    DWORD size = sizeof room;
    printf("crypt.container-of-verify-context: error %#lx\n", error_of(CryptGetProvParam(p, PP_CONTAINER, room, &size, 0)));
    size = sizeof room;
    printf("crypt.unique-container-of-verify-context: error %#lx\n",
           error_of(CryptGetProvParam(p, PP_UNIQUE_CONTAINER, room, &size, 0)));
    CryptDestroyKey(k), CryptReleaseContext(p, 0);
}

static void crypt_block_size(void) {
    HCRYPTPROV p;
    HCRYPTKEY k;
    CryptAcquireContextA(&p, NULL, NULL, PROV_RSA_AES, CRYPT_VERIFYCONTEXT);
    CryptGenKey(p, CALG_AES_128, 0, &k);
    for (DWORD n = 0xFFFFFFF0; n; n += 5) {
        DWORD len = n;
        DWORD e = error_of(CryptEncrypt(k, 0, TRUE, 0, NULL, &len, 0));
        printf("crypt.size.block.%#lx: error %#lx size %#lx\n", n, e, len);
        if (n + 5 < n) break;
    }
    CryptDestroyKey(k), CryptReleaseContext(p, 0);
}

static void crypt_containers(void) {
    char longer[300];
    memset(longer, 'n', 299), longer[299] = 0;
    const char *names[] = {"m11\\probe", longer};
    for (int i = 0; i < 2; i++) {
        HCRYPTPROV p;
        printf("crypt.container.%s: error %#lx\n", i ? "299-characters" : "backslash",
               error_of(CryptAcquireContextA(&p, names[i], NULL, PROV_RSA_AES, CRYPT_NEWKEYSET)));
        CryptAcquireContextA(&p, names[i], NULL, PROV_RSA_AES, CRYPT_DELETEKEYSET);
    }
}

// ------------------------------------------------------------------- security

static void sec_entries(void) {
    ACL empty;
    InitializeAcl(&empty, sizeof empty, ACL_REVISION);
    for (int i = 0; i < 2; i++) {
        ULONG n = 77;
        EXPLICIT_ACCESSW *list = (void *)&n;
        DWORD r = GetExplicitEntriesFromAclW(i ? &empty : NULL, &n, &list);
        printf("sec.entries.%s: %lu count %lu list NULL %s\n", i ? "empty" : "null", r, n, yes(!list));
    }
}

static void sec_rights_null_acl(void) {
    TRUSTEEW t;
    ACCESS_MASK m = 77;
    BuildTrusteeWithSidW(&t, nobody());
    DWORD r = GetEffectiveRightsFromAclW(NULL, &t, &m);
    printf("sec.rights.null-acl: %lu mask %#lx\n", r, m);
}

static void sec_rights_null_trustee(void) {
    ACL empty;
    ACCESS_MASK m = 77;
    InitializeAcl(&empty, sizeof empty, ACL_REVISION);
    printf("sec.rights.null-trustee: %lu\n", GetEffectiveRightsFromAclW(&empty, NULL, &m));
}

static void sec_rights_null_mask(void) {
    ACL empty;
    TRUSTEEW t;
    BuildTrusteeWithSidW(&t, nobody());
    InitializeAcl(&empty, sizeof empty, ACL_REVISION);
    printf("sec.rights.null-mask: %lu\n", GetEffectiveRightsFromAclW(&empty, &t, NULL));
}

static void sec_audited_null(void) {
    ACL empty;
    ACCESS_MASK ok = 77;
    InitializeAcl(&empty, sizeof empty, ACL_REVISION);
    printf("sec.audited.null: %lu\n", GetAuditedPermissionsFromAclW(&empty, NULL, &ok, NULL));
}

static void sec_parts(void) {
    SECURITY_DESCRIPTOR sd;
    InitializeSecurityDescriptor(&sd, 1);
    TRUSTEEW *owner = (void *)&sd, *group = (void *)&sd;
    ULONG n = 77, m = 77;
    EXPLICIT_ACCESSW *list = (void *)&sd, *audits = (void *)&sd;
    DWORD r = LookupSecurityDescriptorPartsW(&owner, &group, &n, &list, &m, &audits, &sd);
    printf("sec.parts.of-an-empty-one: %lu owner NULL %s group NULL %s entries %lu NULL %s audits %lu NULL %s\n", r, yes(!owner),
           yes(!group), n, yes(!list), m, yes(!audits));
}

static void sec_condition(void) {
    BYTE room[1024];
    ACL *acl = (ACL *)room;
    static const wchar_t *const texts[] = {L"(Member_of {SID(S-1-5-32-544)})", L"(Member_of {SID(S-1-5)})",
                                           L"(Member_of {SID(nobody)})", L"(@User.x == 1"};
    for (int i = 0; i < 4; i++) {
        InitializeAcl(acl, sizeof room, ACL_REVISION);
        DWORD n = 77;
        BOOL ok = AddConditionalAce(acl, ACL_REVISION, 0, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 1, nobody(), (wchar_t *)texts[i], &n);
        DWORD e = error_of(ok);
        printf("sec.condition.%d: error %lu size stored %s\n", i, e, yes(n != 77));
    }
}

static void sec_inheritance(void) {
    char dir[MAX_PATH], file[MAX_PATH];
    GetTempPathA(MAX_PATH, dir), strcat(dir, "m11_probe_dir"), CreateDirectoryA(dir, NULL);
    snprintf(file, sizeof file, "%s\\f", dir);
    CloseHandle(CreateFileA(file, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    static GENERIC_MAPPING map = {FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_GENERIC_EXECUTE, FILE_ALL_ACCESS};
    PSECURITY_DESCRIPTOR sd = NULL;
    ACL *acl = NULL;
    wchar_t name[MAX_PATH], none[MAX_PATH], wide_dir[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, file, -1, name, MAX_PATH), MultiByteToWideChar(CP_ACP, 0, dir, -1, wide_dir, MAX_PATH);
    GetNamedSecurityInfoW(name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, &acl, NULL, &sd);
    INHERITED_FROMW *from = calloc(64, sizeof *from);
    DWORD r = GetInheritanceSourceW(name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, FALSE, NULL, 0, acl, NULL, &map, from);
    printf("sec.source: %lu\n", r);
    for (int i = 0; !r && acl && i < acl->AceCount; i++) {
        size_t n = from[i].AncestorName ? wcslen(from[i].AncestorName) : 0;
        printf("sec.source.%d: gap %ld name %s, ends with a backslash %s\n", i, from[i].GenerationGap, n ? "there" : "NULL",
               yes(n && from[i].AncestorName[n - 1] == '\\'));
    }
    if (!r) FreeInheritedFromArray(from, acl->AceCount, NULL);
    // An object that is not there: is the array touched?
    memset(from, 0x55, 64 * sizeof *from);
    swprintf(none, MAX_PATH, L"%ls\\none", wide_dir);
    r = GetInheritanceSourceW(none, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, FALSE, NULL, 0, acl, NULL, &map, from);
    printf("sec.source.no-object: %lu gap %ld touched %s\n", r, from[0].GenerationGap, yes(from[0].GenerationGap != 0x55555555));
    LocalFree(sd), free(from), DeleteFileA(file), RemoveDirectoryA(dir);
}

static void sec_objects(void) {
    static const int types[] = {0, 13, 14, 99};
    for (int i = 0; i < 4; i++) {
        PSECURITY_DESCRIPTOR sd = NULL;
        printf("sec.object-type.%d: %lu\n", types[i],
               GetNamedSecurityInfoW((wchar_t *)L"m11_none", types[i], OWNER_SECURITY_INFORMATION, NULL, NULL, NULL, NULL, &sd));
    }
    static const wchar_t *const keys[] = {L"CURRENT_CONFIG\\Software", L"machine\\software", L"USERS\\.DEFAULT", L"HKEY_LOCAL_MACHINE\\SOFTWARE"};
    for (int i = 0; i < 4; i++) {
        PSECURITY_DESCRIPTOR sd = NULL;
        printf("sec.key-name.%ls: %lu\n", keys[i],
               GetNamedSecurityInfoW((wchar_t *)keys[i], SE_REGISTRY_KEY, OWNER_SECURITY_INFORMATION, NULL, NULL, NULL, NULL, &sd));
        LocalFree(sd);
    }
    printf("sec.get.nowhere-to: %lu\n",
           GetNamedSecurityInfoW((wchar_t *)L"MACHINE\\SOFTWARE", SE_REGISTRY_KEY, OWNER_SECURITY_INFORMATION, NULL, NULL, NULL, NULL, NULL));
    printf("sec.set.no-owner: %lu\n",
           SetNamedSecurityInfoW((wchar_t *)L"MACHINE\\SOFTWARE\\m11_none", SE_REGISTRY_KEY, OWNER_SECURITY_INFORMATION, NULL, NULL,
                                 NULL, NULL));
}

static void sec_privileges(void) {
    LUID id = {0}, none = {999, 0};
    wchar_t name[64];
    DWORD n = 64;
    printf("sec.privilege.unknown: error %lu\n", error_of(LookupPrivilegeValueW(NULL, L"SeNoSuchPrivilege", &id)));
    printf("sec.privilege.lower-case: error %lu id %lu\n", error_of(LookupPrivilegeValueW(NULL, L"sedebugprivilege", &id)), id.LowPart);
    printf("sec.privilege.no-id: error %lu\n", error_of(LookupPrivilegeNameW(NULL, &none, name, &n)));
}

static void sec_privilege_null_name(void) {
    LUID id;
    printf("sec.privilege.null-name: error %lu\n", error_of(LookupPrivilegeValueW(NULL, NULL, &id)));
}

static void sec_privilege_null_id(void) {
    printf("sec.privilege.null-id: error %lu\n", error_of(LookupPrivilegeValueW(NULL, L"SeDebugPrivilege", NULL)));
}

static void sec_privilege_null_size(void) {
    LUID id = {20, 0};
    wchar_t name[64];
    printf("sec.privilege.null-size: error %lu\n", error_of(LookupPrivilegeNameW(NULL, &id, name, NULL)));
}

static void sec_privilege_null_luid(void) {
    wchar_t name[64];
    DWORD n = 64;
    printf("sec.privilege.name-of-null: error %lu\n", error_of(LookupPrivilegeNameW(NULL, NULL, name, &n)));
}

static void sec_privilege_other_computer(void) {
    LUID id;
    printf("sec.privilege.other-computer: error %lu\n",
           error_of(LookupPrivilegeValueW(L"\\\\m11-no-such-computer", L"SeDebugPrivilege", &id)));
}

static void sec_trustees(void) {
    TRUSTEEW t, client;
    BuildTrusteeWithSidW(&t, nobody());
    printf("sec.trustee.name-of-a-sid: the SID's address %s, NULL %s\n", yes((void *)GetTrusteeNameW(&t) == (void *)nobody()),
           yes(!GetTrusteeNameW(&t)));
    void(WINAPI *build)(TRUSTEEW *, TRUSTEEW *) = (void *)GetProcAddress(dll, "BuildImpersonateTrusteeW");
    BuildTrusteeWithNameW(&client, (wchar_t *)L"client");
    if (build) {
        build(&t, &client);
        printf("sec.trustee.impersonate: operation %d multiple is the client %s form %d type %d\n", t.MultipleTrusteeOperation,
               yes(t.pMultipleTrustee == &client), t.TrusteeForm, t.TrusteeType);
    } else printf("sec.trustee.impersonate: absent\n");
    EXPLICIT_ACCESSW e = {1, GRANT_ACCESS, NO_INHERITANCE};
    ACL *acl = NULL;
    BuildTrusteeWithSidW(&e.Trustee, nobody());
    e.Trustee.pMultipleTrustee = &client;
    printf("sec.trustee.multiple-pointer: %lu\n", SetEntriesInAclW(1, &e, NULL, &acl));
    e.Trustee.MultipleTrusteeOperation = TRUSTEE_IS_IMPERSONATE;
    printf("sec.trustee.multiple: %lu\n", SetEntriesInAclW(1, &e, NULL, &acl));
    BuildTrusteeWithSidW(&e.Trustee, nobody());
    e.Trustee.TrusteeForm = TRUSTEE_BAD_FORM;
    printf("sec.trustee.bad-form: %lu\n", SetEntriesInAclW(1, &e, NULL, &acl));
}

static void sec_trustee_null(void) {
    printf("sec.trustee.form-of-null: %d\n", GetTrusteeFormW(NULL));
}

static void sec_tree_ansi(void) {
    DWORD r = TreeResetNamedSecurityInfoA((char *)"m11_none", SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, NULL, NULL, FALSE,
                                          NULL, ProgressInvokeNever, NULL);
    printf("sec.tree.ansi: %lu\n", r);
}

// ---------------------------------------------------------------------- others

static void other_rename(void) {
    HKEY k;
    RegCreateKeyA(HKEY_CURRENT_USER, "m11_probe_key", &k);
    printf("other.rename-key.null: %ld\n", RegRenameKey(k, NULL, NULL));
    RegCloseKey(k), RegDeleteKeyA(HKEY_CURRENT_USER, "m11_probe_key");
}

static void other_profile(void) {
    HW_PROFILE_INFOW a = {0}, b = {0};
    BOOL ok = GetCurrentHwProfileW(&a) && GetCurrentHwProfileW(&b);
    printf("other.profile: %s dock %#lx name \"%ls\" guid of %zu characters, the same again %s\n", yes(ok), a.dwDockInfo,
           a.szHwProfileName, wcslen(a.szHwProfileGuid), yes(!wcscmp(a.szHwProfileGuid, b.szHwProfileGuid)));
}

static void other_text(void) {
    int tests = -1;
    BOOL is = IsTextUnicode(L"abc", -2, &tests);
    printf("other.text.negative-size: %d tests %#x\n", is, tests);
}

static void other_tracing(void) {
    static __thread union {
        EVENT_TRACE_PROPERTIES p;
        BYTE room[2048];
    } u;
    u.p.Wnode.BufferSize = sizeof u, u.p.LoggerNameOffset = sizeof u.p;
    printf("other.trace.code-99: %lu\n", ControlTraceW(0, L"m11_none", &u.p, 99));
    printf("other.trace.query-of-none: %lu\n", ControlTraceW(0, L"m11_none", &u.p, EVENT_TRACE_CONTROL_QUERY));
    static const GUID g = {0x6d31315f, 0x7072, 0x6f62, {1, 2, 3, 4, 5, 6, 7, 8}};
    printf("other.trace.enable.0: %lu\n", EnableTrace(TRUE, 0, 0, &g, 0));
    printf("other.trace.enable.none: %lu\n", EnableTrace(TRUE, 0, 0, &g, 0x7777));
}

// ------------------------------------------------- what run A2 left open

static void more_dependencies(void) {
    SC_HANDLE h = make(L"m11_probe_needs", L"x.exe", NULL, NULL, L"a/b\0c\0/d\0");
    static union {
        QUERY_SERVICE_CONFIGW c;
        BYTE room[4096];
    } u;
    DWORD need;
    printf("svc.dependencies:");
    if (h && QueryServiceConfigW(h, &u.c, sizeof u, &need))
        for (const wchar_t *p = u.c.lpDependencies; *p; p += wcslen(p) + 1) printf(" [%ls]", p);
    printf(" error %lu\n", error_of(h != NULL));
    drop(h);
}

static void more_service_owner(void) {
    static const char *const owners[] = {"O:BAG:BA", "O:SYG:SY", "O:LSG:LS", "O:S-1-5-21-1-2-3-4G:S-1-5-21-1-2-3-4"};
    SC_HANDLE h = make(L"m11_probe_owner", L"x.exe", NULL, NULL, NULL);
    for (int i = 0; i < 4; i++) {
        PSECURITY_DESCRIPTOR sd = NULL;
        ConvertStringSecurityDescriptorToSecurityDescriptorA(owners[i], 1, &sd, NULL);
        DWORD owner = error_of(SetServiceObjectSecurity(h, OWNER_SECURITY_INFORMATION, sd));
        printf("svc.owner.%.4s: error %lu, group error %lu\n", owners[i], owner,
               error_of(SetServiceObjectSecurity(h, GROUP_SECURITY_INFORMATION, sd)));
        LocalFree(sd);
    }
    drop(h);
}

static VOID WINAPI no_service(DWORD n, wchar_t **args) {
    (void)n, (void)args;
}

static void more_dispatcher(void) {
    SERVICE_TABLE_ENTRYW table[2] = {{(wchar_t *)L"x", no_service}, {0}};
    for (int i = 0; i < 2; i++) printf("svc.dispatcher.%d: error %lu\n", i, error_of(StartServiceCtrlDispatcherW(table)));
}

static void more_domain_policy(void) {
    static const int classes[] = {PolicyDomainEfsInformation, PolicyDomainKerberosTicketInformation, 1, 9};
    for (int i = 0; i < 4; i++) {
        void *info = NULL;
        printf("lsa.domain-policy.%d: %#lx\n", classes[i], LsaQueryDomainInformationPolicy(policy, classes[i], &info));
    }
}

static void more_credentials(void) {
    CREDENTIALW c = {.Type = CRED_TYPE_GENERIC, .TargetName = (wchar_t *)L"LegacyGeneric:target=m11_probe_other",
                     .Persist = CRED_PERSIST_SESSION, .UserName = (wchar_t *)L"someone"};
    CREDENTIALW *got = NULL;
    CredWriteW(&c, 0);
    CredReadW(L"m11_probe_other", CRED_TYPE_GENERIC, 0, &got);
    printf("cred.written-with-namespace: read plainly as %ls\n", got ? got->TargetName : L"(none)");
    CredFree(got);
    CREDENTIALW **all;
    DWORD n;
    if (CredEnumerateW(L"m11_probe*", 0, &n, &all)) {
        for (DWORD i = 0; i < n; i++) printf("cred.enumerated: %ls\n", all[i]->TargetName);
        CredFree(all);
    } else printf("cred.enumerated: error %lu\n", GetLastError());
    CredDeleteW(L"m11_probe_other", CRED_TYPE_GENERIC, 0);
}

static void more_containers(void) {
    HCRYPTPROV p;
    BYTE room[600];
    DWORD size = sizeof room;
    CryptAcquireContextA(&p, NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT);
    memset(room, 0x55, sizeof room);
    DWORD e = error_of(CryptGetProvParam(p, PP_UNIQUE_CONTAINER, room, &size, 0));
    printf("crypt.unique-of-verify-context: error %#lx, a string of the size told %s, empty %s\n", e, yes(size == strlen((char *)room) + 1),
           yes(!room[0]));
    size = 0;
    e = error_of(CryptGetProvParam(p, PP_CONTAINER, NULL, &size, 0));
    printf("crypt.container-size-of-verify-context: error %#lx size %lu\n", e, size);
    CryptReleaseContext(p, 0);
    static const char *const names[] = {"m11\\probe", "m11_probe:*?<>|\"/"};
    for (int i = 0; i < 2; i++) {
        e = error_of(CryptAcquireContextA(&p, names[i], NULL, PROV_RSA_FULL, CRYPT_NEWKEYSET));
        printf("crypt.container.special-%d: error %#lx\n", i, e);
        if (e) continue;
        size = sizeof room;
        e = error_of(CryptGetProvParam(p, PP_CONTAINER, room, &size, 0));
        printf("crypt.container.special-%d.name: error %#lx the same %s\n", i, e, yes(!strcmp((char *)room, names[i])));
        int found = 0;
        for (DWORD first = CRYPT_FIRST;; first = 0) {
            size = sizeof room;
            if (!CryptGetProvParam(p, PP_ENUMCONTAINERS, room, &size, first)) break;
            found |= !strcmp((char *)room, names[i]);
        }
        printf("crypt.container.special-%d.enumerated: %s\n", i, yes(found));
        CryptReleaseContext(p, 0);
        CryptAcquireContextA(&p, names[i], NULL, PROV_RSA_FULL, CRYPT_DELETEKEYSET);
    }
}

/// BuildSecurityDescriptor over an old descriptor of either form, and ACLs at
/// addresses that are not a multiple of 4.
static void more_descriptors(void) {
    static DWORD room[256];
    ACL *acl = (ACL *)room;
    InitializeAcl(acl, 256, ACL_REVISION), AddAccessAllowedAce(acl, ACL_REVISION, 1, nobody());
    acl->AclSize = 8 + 8 + GetLengthSid(nobody());
    SECURITY_DESCRIPTOR absolute;
    InitializeSecurityDescriptor(&absolute, 1), SetSecurityDescriptorDacl(&absolute, TRUE, acl, FALSE);
    PSECURITY_DESCRIPTOR relative = NULL, made;
    ConvertStringSecurityDescriptorToSecurityDescriptorA("O:BAG:BAD:(A;;0x1;;;WD)", 1, &relative, NULL);
    EXPLICIT_ACCESSW e = {2, GRANT_ACCESS, 0, {0}};
    BuildTrusteeWithSidW(&e.Trustee, nobody());
    for (int i = 0; i < 4; i++) {
        ULONG size = 77;
        made = NULL;
        DWORD r = BuildSecurityDescriptorW(NULL, NULL, i / 2, i / 2 ? &e : NULL, 0, NULL, i % 2 ? relative : &absolute, &size, &made);
        printf("sec.build.%s.%d-entries: %lu\n", i % 2 ? "relative" : "absolute", i / 2, r);
        if (!r) sddl("sec.build.made", made, OGD), LocalFree(made);
    }
    LocalFree(relative);
    static DWORD moved[256];
    for (int at = 0; at < 5; at++) {
        ACL *there = (ACL *)((BYTE *)moved + at), *out = NULL;
        memcpy(there, acl, acl->AclSize);
        BOOL valid = IsValidAcl(there);
        DWORD error = error_of(valid);
        printf("sec.acl-at-%d: valid %s error %lu, set entries %lu\n", at, yes(valid), error, SetEntriesInAclW(1, &e, there, &out));
        LocalFree(out);
    }
}

static void more_parts_of(const char *name, const char *text) {
    PSECURITY_DESCRIPTOR sd = NULL;
    ConvertStringSecurityDescriptorToSecurityDescriptorA(text, 1, &sd, NULL);
    for (int i = 0; i < 4; i++) {
        TRUSTEEW *who = (void *)&sd;
        ULONG n = 77;
        EXPLICIT_ACCESSW *list = (void *)&sd;
        DWORD r = LookupSecurityDescriptorPartsW(i == 0 ? &who : NULL, i == 1 ? &who : NULL, i == 2 ? &n : NULL, i == 2 ? &list : NULL,
                                                 i == 3 ? &n : NULL, i == 3 ? &list : NULL, sd);
        printf("sec.parts.%s.%s: %lu", name, (const char *const[]){"owner", "group", "access", "audit"}[i], r);
        if (i < 2) printf(" touched %s NULL %s\n", yes((void *)who != (void *)&sd), yes(!who));
        else printf(" count %lu touched %s NULL %s\n", n, yes((void *)list != (void *)&sd), yes(!list));
    }
    LocalFree(sd);
}

static void more_parts(void) {
    more_parts_of("empty", "D:");
    more_parts_of("no-lists", "O:BAG:BA");
}

static void more_rights_null_both(void) {
    ACCESS_MASK m = 77;
    DWORD r = GetEffectiveRightsFromAclW(NULL, NULL, &m);
    printf("sec.rights.null-both: %lu mask %#lx\n", r, m);
}

static void more_rights_masks(void) {
    ACL empty;
    TRUSTEEW t;
    ACCESS_MASK m = 77, a = 77, b = 77;
    InitializeAcl(&empty, sizeof empty, ACL_REVISION);
    DWORD r = GetEffectiveRightsFromAclW(&empty, NULL, &m);
    printf("sec.rights.null-trustee: %lu mask %#lx\n", r, m);
    BuildTrusteeWithSidW(&t, nobody());
    r = GetAuditedPermissionsFromAclW(NULL, &t, &a, &b);
    printf("sec.audited.null-acl: %lu masks %#lx %#lx\n", r, a, b);
    r = GetAuditedPermissionsFromAclW(&empty, NULL, &a, &b);
    printf("sec.audited.null-trustee: %lu masks %#lx %#lx\n", r, a, b);
}

static void more_display_name(void) {
    wchar_t name[128];
    DWORD n = 128, language;
    printf("sec.privilege.display-of-null: error %lu\n", error_of(LookupPrivilegeDisplayNameW(NULL, NULL, name, &n, &language)));
}

static void more_display_size(void) {
    DWORD language;
    printf("sec.privilege.display-without-size: error %lu\n",
           error_of(LookupPrivilegeDisplayNameW(NULL, L"SeDebugPrivilege", NULL, NULL, &language)));
}

/// A trustee with a client: SIDs and names, known and not.
static void more_clients(void) {
    TRUSTEEW clients[4];
    BuildTrusteeWithSidW(&clients[0], nobody());
    BuildTrusteeWithNameW(&clients[1], (wchar_t *)L"Everyone");
    BuildTrusteeWithNameW(&clients[2], (wchar_t *)L"m11 nobody");
    BuildTrusteeWithNameW(&clients[3], NULL);
    static const char *const names[] = {"sid", "name", "unknown", "null-name", "absent"};
    for (int op = 0; op < 3; op++)
        for (int i = 0; i < 5; i++) {
            EXPLICIT_ACCESSW e = {1, GRANT_ACCESS, NO_INHERITANCE};
            ACL *acl = NULL;
            ACE_HEADER *ace = NULL;
            BuildTrusteeWithSidW(&e.Trustee, nobody());
            e.Trustee.pMultipleTrustee = i < 4 ? &clients[i] : NULL;
            e.Trustee.MultipleTrusteeOperation = op;
            printf("sec.client.%d.%s: %lu", op, names[i], SetEntriesInAclW(1, &e, NULL, &acl));
            if (acl && GetAce(acl, 0, (void **)&ace)) printf(" entries %d type %d size %d", acl->AceCount, ace->AceType, ace->AceSize);
            printf("\n");
            LocalFree(acl);
        }
}

static void more_condition_text(void) {
    BOOL(WINAPI *text_of)(BYTE *, DWORD, DWORD, WCHAR **) = (void *)GetProcAddress(dll, "GetStringConditionFromBinary");
    if (!text_of) return;
    // (Member_of {SID(BA)}), as [MS-DTYP] writes it, filled up to 4.
    static BYTE member[] = {'a', 'r', 't', 'x', 0x50, 21, 0, 0, 0, 0x51, 16, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0, 0x89, 0};
    for (int i = 0; i < 4; i++) {
        WCHAR *text = NULL;
        static const DWORD sizes[] = {32, 32, 31, 30};
        DWORD e = error_of(text_of(member, sizes[i], i == 1, &text));
        printf("sec.condition-text.member.%lu%s: error %lu text %ls\n", sizes[i], i == 1 ? ".reserved" : "", e, text ? text : L"(none)");
        LocalFree(text);
    }
    static BYTE exists[] = {'a', 'r', 't', 'x', 0xF9, 2, 0, 0, 0, 'a', 0, 0x87};
    for (int i = 0; i < 5; i++) {
        WCHAR *text = NULL;
        static const DWORD sizes[] = {12, 12, 11, 4, 0};
        DWORD e = error_of(text_of(exists, sizes[i], i == 1, &text));
        printf("sec.condition-text.%lu%s: error %lu text %ls\n", sizes[i], i == 1 ? ".reserved" : "", e, text ? text : L"(none)");
        LocalFree(text);
    }
}

/// Where an inherited entry of a file in the temporary directory is from: the
/// directory `GenerationGap` levels above it.
static void more_inheritance(void) {
    char dir[MAX_PATH], file[MAX_PATH];
    GetTempPathA(MAX_PATH, dir), strcat(dir, "m11_probe_dir"), CreateDirectoryA(dir, NULL);
    snprintf(file, sizeof file, "%s\\f", dir);
    CloseHandle(CreateFileA(file, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    static GENERIC_MAPPING map = {FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_GENERIC_EXECUTE, FILE_ALL_ACCESS};
    PSECURITY_DESCRIPTOR sd = NULL;
    ACL *acl = NULL;
    wchar_t name[MAX_PATH], above[MAX_PATH], none[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, file, -1, name, MAX_PATH);
    GetNamedSecurityInfoW(name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, &acl, NULL, &sd);
    INHERITED_FROMW *from = calloc(64, sizeof *from);
    DWORD r = GetInheritanceSourceW(name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, FALSE, NULL, 0, acl, NULL, &map, from);
    for (int i = 0; !r && acl && i < acl->AceCount && from[i].AncestorName; i++) {
        wcscpy(above, name);
        for (int gap = from[i].GenerationGap; gap > 0; gap--) *wcsrchr(above, '\\') = 0;
        wcscat(above, L"\\");
        printf("sec.source.%d.name: the directory so many levels above %s\n", i, yes(!_wcsicmp(above, from[i].AncestorName)));
    }
    memset(from, 0x55, 64 * sizeof *from);
    swprintf(none, MAX_PATH, L"%ls_none", name);
    r = GetInheritanceSourceW(none, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, FALSE, NULL, 0, acl, NULL, &map, from);
    for (int i = 0; acl && i <= acl->AceCount && i < 6; i++)
        printf("sec.source.no-object.%d: gap %ld name NULL %s\n", i, from[i].GenerationGap, yes(!from[i].AncestorName));
    LocalFree(sd), free(from), DeleteFileA(file), RemoveDirectoryA(dir);
}

static void more_logon(void) {
    static const DWORD ways[][2] = {{2, 0}, {2, 3}, {2, 4}, {1, 0}, {6, 0}, {10, 0}, {3, 0}};
    HANDLE t = NULL;
    for (int i = 0; i < 7; i++)
        printf("logon.type-%lu.provider-%lu: error %lu\n", ways[i][0], ways[i][1],
               error_of(LogonUserW(L"m11_probe_nobody", L".", L"x", ways[i][0], ways[i][1], &t)));
    printf("logon.null-user: error %lu\n", error_of(LogonUserW(NULL, L".", L"x", 2, 0, &t)));
    printf("logon.null-user.bad-type: error %lu\n", error_of(LogonUserW(NULL, L".", L"x", 6, 0, &t)));
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    wchar_t line[] = L"m11_no_such_program.exe";
    for (DWORD flags = 0; flags < 5; flags++)
        printf("logon.process.flags-%lu: error %lu\n", flags,
               error_of(CreateProcessWithLogonW(L"m11_probe_nobody", L".", L"x", flags, NULL, line, 0, NULL, NULL, &si, &pi)));
    printf("logon.process.nothing: error %lu\n",
           error_of(CreateProcessWithLogonW(L"m11_probe_nobody", L".", L"x", 0, NULL, NULL, 0, NULL, NULL, &si, &pi)));
    printf("logon.process.no-user: error %lu\n",
           error_of(CreateProcessWithLogonW(NULL, L".", L"x", 0, NULL, line, 0, NULL, NULL, &si, &pi)));
    printf("logon.as-user.null-token: error %lu\n",
           error_of(CreateProcessAsUserW(NULL, NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)));
    printf("logon.as-user.bad-token: error %lu\n",
           error_of(CreateProcessAsUserW((HANDLE)0x7777, NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)));
    printf("logon.with-token.null-token: error %lu\n",
           error_of(CreateProcessWithTokenW(NULL, 0, NULL, line, 0, NULL, NULL, &si, &pi)));
}

static void more_logon_null_token(void) {
    printf("logon.null-token: error %lu\n", error_of(LogonUserW(L"m11_probe_nobody", L".", L"x", 2, 0, NULL)));
}

static void more_logon_no_startup(void) {
    PROCESS_INFORMATION pi;
    wchar_t line[] = L"m11_no_such_program.exe";
    printf("logon.process.no-startup: error %lu\n",
           error_of(CreateProcessWithLogonW(L"m11_probe_nobody", L".", L"x", 0, NULL, line, 0, NULL, NULL, NULL, &pi)));
}

static void more_logon_no_info(void) {
    STARTUPINFOW si = {sizeof si};
    wchar_t line[] = L"m11_no_such_program.exe";
    printf("logon.process.no-info: error %lu\n",
           error_of(CreateProcessWithLogonW(L"m11_probe_nobody", L".", L"x", 0, NULL, line, 0, NULL, NULL, &si, NULL)));
}

static void more_encryption(void) {
    wchar_t file[MAX_PATH];
    DWORD status = 77;
    GetTempPathW(MAX_PATH, file), wcscat(file, L"m11_probe_encrypt");
    CloseHandle(CreateFileW(file, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_READONLY, NULL));
    printf("encrypt.read-only: error %lu\n", error_of(EncryptFileW(file)));
    printf("encrypt.status.read-only: error %lu", error_of(FileEncryptionStatusW(file, &status)));
    printf(" status %lu\n", status);
    SetFileAttributesW(file, FILE_ATTRIBUTE_NORMAL), DeleteFileW(file);
    printf("encrypt.none: error %lu\n", error_of(EncryptFileW(file)));
    printf("encrypt.null: error %lu\n", error_of(EncryptFileW(NULL)));
    printf("decrypt.none: error %lu\n", error_of(DecryptFileW(file, 0)));
    printf("decrypt.reserved: error %lu\n", error_of(DecryptFileW(file, 1)));
    printf("encrypt.status.none: error %lu\n", error_of(FileEncryptionStatusW(file, &status)));
}

static void more_encryption_null(void) {
    printf("encrypt.status.null: error %lu\n", error_of(FileEncryptionStatusW(L"C:\\Windows", NULL)));
}

static void more_profile_null(void) {
    printf("other.profile.null: error %lu\n", error_of(GetCurrentHwProfileW(NULL)));
}

static void more_audit(void) {
    PRIVILEGE_SET set = {0};
    printf("other.audit-service: error %lu\n", error_of(PrivilegedServiceAuditAlarmW(L"m11", L"m11", NULL, &set, TRUE)));
}

static ULONG WINAPI no_request(WMIDPREQUESTCODE code, void *context, ULONG *size, void *buffer) {
    (void)code, (void)context, (void)size, (void)buffer;
    return ERROR_SUCCESS;
}

static void more_instances(void) {
    static const GUID control = {0x6d31315f, 0x7072, 0x6f62, {9, 2, 3, 4, 5, 6, 7, 8}};
    static const GUID class = {0x6d31315f, 0x7072, 0x6f62, {8, 2, 3, 4, 5, 6, 7, 8}};
    TRACE_GUID_REGISTRATION reg = {&class, NULL};
    TRACEHANDLE provider = 0;
    ULONG r = RegisterTraceGuidsA(no_request, NULL, &control, 1, &reg, NULL, NULL, &provider);
    printf("other.trace.register: %lu, a class handle %s\n", r, yes(reg.RegHandle != NULL));
    if (r || !reg.RegHandle) return;
    EVENT_INSTANCE_INFO info;
    memset(&info, 0x55, sizeof info);
    r = CreateTraceInstanceId(reg.RegHandle, &info);
    ULONG first = info.InstanceId;
    printf("other.trace.instance: %lu, the first is %lu, the handle is kept %s\n", r, first, yes(info.RegHandle == reg.RegHandle));
    r = CreateTraceInstanceId(reg.RegHandle, &info);
    printf("other.trace.instance-again: %lu, one more %s\n", r, yes(info.InstanceId == first + 1));
    printf("other.trace.instance-null: %lu\n", CreateTraceInstanceId(NULL, &info));
    printf("other.trace.unregister: %lu\n", UnregisterTraceGuids(provider));
}

/// A name trustee without a name.
static void more_no_name(void) {
    EXPLICIT_ACCESSW e = {1, GRANT_ACCESS, NO_INHERITANCE};
    ACL *acl = NULL;
    BuildTrusteeWithNameW(&e.Trustee, NULL);
    printf("sec.trustee.null-name: %lu\n", SetEntriesInAclW(1, &e, NULL, &acl));
    if (!acl) return;
    PSECURITY_DESCRIPTOR sd = LocalAlloc(LPTR, sizeof(SECURITY_DESCRIPTOR));
    InitializeSecurityDescriptor(sd, 1), SetSecurityDescriptorDacl(sd, TRUE, acl, FALSE);
    sddl("sec.trustee.null-name", sd, DACL_SECURITY_INFORMATION);
    LocalFree(sd), LocalFree(acl);
}

/// What stays of the program's own bytes.
static void more_leftovers(void) {
    HW_PROFILE_INFOW w;
    HW_PROFILE_INFOA a;
    memset(&w, 0x55, sizeof w), memset(&a, 0x55, sizeof a);
    GetCurrentHwProfileW(&w), GetCurrentHwProfileA(&a);
    printf("other.profile.after-the-name: W %#x A %#x\n", w.szHwProfileName[79], (BYTE)a.szHwProfileName[79]);
    HANDLE t = (HANDLE)77;
    LogonUserW(L"m11_probe_nobody", L".", L"x", 2, 0, &t);
    printf("logon.token-of-a-refused: untouched %s NULL %s\n", yes(t == (HANDLE)77), yes(!t));
}

int main(int argc, char **argv) {
    only = argc > 1 ? argv[1] : NULL;
    setvbuf(stdout, NULL, _IONBF, 0);
    AddVectoredExceptionHandler(1, handler);
    dll = LoadLibraryA("advapi32.dll");
    manager = OpenSCManagerW(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    if (!only) printf("svc.manager: %s\n", yes(manager != NULL));
    if (manager) ASK(svc_names), ASK(svc_config), ASK(svc_wait), ASK(notify_buffer), ASK(notify_created);
    ASK(svc_dispatcher);
    ASK(log_write), ASK(log_null_strings), ASK(log_null_data), ASK(log_backup), ASK(log_notify);
    policy = open_policy();
    if (policy) ASK(lsa_odd_length), ASK(lsa_null_text), ASK(lsa_private_data), ASK(lsa_lookup), ASK(lsa_accounts), ASK(lsa_delete_policy);
    ASK(cred_names), ASK(cred_protect);
    ASK(crypt_salt), ASK(crypt_block_size), ASK(crypt_containers);
    ASK(sec_entries), ASK(sec_rights_null_acl), ASK(sec_rights_null_trustee), ASK(sec_rights_null_mask), ASK(sec_audited_null);
    ASK(sec_parts), ASK(sec_condition), ASK(sec_inheritance), ASK(sec_objects), ASK(sec_privileges), ASK(sec_privilege_null_name);
    ASK(sec_privilege_null_id), ASK(sec_privilege_null_size), ASK(sec_privilege_null_luid), ASK(sec_trustees), ASK(sec_trustee_null);
    ASK(sec_tree_ansi);
    ASK(other_rename), ASK(other_profile), ASK(other_text), ASK(other_tracing);
    if (manager) ASK(more_dependencies), ASK(more_service_owner);
    ASK(more_dispatcher);
    if (policy) ASK(more_domain_policy);
    ASK(more_credentials), ASK(more_containers), ASK(more_descriptors), ASK(more_parts), ASK(more_rights_null_both);
    ASK(more_rights_masks), ASK(more_display_name), ASK(more_display_size), ASK(more_clients), ASK(more_condition_text);
    ASK(more_inheritance), ASK(more_logon), ASK(more_logon_null_token), ASK(more_logon_no_startup), ASK(more_logon_no_info);
    ASK(more_encryption), ASK(more_encryption_null), ASK(more_profile_null), ASK(more_audit), ASK(more_instances);
    ASK(more_leftovers), ASK(more_no_name);
    // Last: each may take its time.
    ASK(svc_other_computer), ASK(log_other_computer), ASK(lsa_other_computer), ASK(sec_privilege_other_computer);
    if (!only) printf("done\n");
    return 0;
}
