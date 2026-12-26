// level: crt
// link: advapi32
//
// M11, D1308, self-checking (D49, oracle = no): the event log functions by
// Learn's contracts and its description of the .evt file: events written to
// a custom log of this program's own, read in both directions, backed up,
// cleared and waited for. "observe" lines are inferred rules for a native
// run.
#include "m11_b_p09.h"
#include <sddl.h>
#include <time.h>

#define LOGS L"SYSTEM\\CurrentControlSet\\Services\\EventLog\\"
#define LOG L"MinwineP09"
#define SOURCE L"MinwineP09Source"
#define FORWARDS (EVENTLOG_SEQUENTIAL_READ | EVENTLOG_FORWARDS_READ)
#define BACKWARDS (EVENTLOG_SEQUENTIAL_READ | EVENTLOG_BACKWARDS_READ)

static BYTE buf[0x7ffff];
static DWORD got, need;
static WCHAR backup[MAX_PATH], damaged[MAX_PATH];

static const EVENTLOGRECORD *first(void) {
    return (const EVENTLOGRECORD *)buf;
}

static const WCHAR *names(const EVENTLOGRECORD *r) {
    return (const WCHAR *)(r + 1);
}

/// The record's strings joined by '|'.
static const WCHAR *joined(const EVENTLOGRECORD *r) {
    static WCHAR s[512];
    const WCHAR *p = (const WCHAR *)((const BYTE *)r + r->StringOffset);
    s[0] = 0;
    for (WORD i = 0; i < r->NumStrings; i++, p += lstrlenW(p) + 1) {
        if (i)
            lstrcatW(s, L"|");
        lstrcatW(s, p);
    }
    return s;
}

static void writing(HANDLE src, PSID sid) {
    const WCHAR *two[] = {L"one", L"tw\x00f6"};
    const char *ansi[] = {"\xe9t\xe9"};
    check("report", ReportEventW(src, EVENTLOG_WARNING_TYPE, 7, 0x80000101, sid, 2, 5, two, "12345"));
    check("report.ansi", ReportEventA(src, EVENTLOG_ERROR_TYPE, 0, 2, NULL, 1, 0, ansi, NULL));
    check("report.plain", ReportEventW(src, EVENTLOG_SUCCESS, 0, 3, NULL, 0, 0, NULL, NULL));
    check("report.data-too-large", FAILS(ReportEventW(src, 1, 0, 9, NULL, 0, 61441, NULL, buf), RPC_S_INVALID_BOUND));
    SetLastError(0);
    observe("report-type-3", ReportEventW(src, 0x20, 0, 9, NULL, 0, 0, NULL, NULL) ? 0 : GetLastError());
    SetLastError(0);
    observe("report-null-strings", ReportEventW(src, 1, 0, 9, NULL, 1, 0, NULL, NULL) ? 0 : GetLastError());
    check("report.closed", FAILS(ReportEventW((HANDLE)(ULONG_PTR)0x1230, 1, 0, 9, NULL, 0, 0, NULL, NULL), ERROR_INVALID_HANDLE));
}

static int is_first(const EVENTLOGRECORD *r, PSID sid) {
    const BYTE *b = (const BYTE *)r;
    DWORD now = (DWORD)time(NULL);
    const WCHAR *computer = names(r) + lstrlenW(names(r)) + 1;
    WCHAR own[64];
    DWORD n = 64;
    GetComputerNameW(own, &n);
    return r->Reserved == 0x654c664c && r->EventID == 0x80000101 && r->EventType == EVENTLOG_WARNING_TYPE && r->EventCategory == 7 && r->NumStrings == 2 && !lstrcmpW(joined(r), L"one|tw\x00f6") && r->DataLength == 5 && !memcmp(b + r->DataOffset, "12345", 5) && r->UserSidLength == GetLengthSid(sid) && EqualSid((PSID)(b + r->UserSidOffset), sid) && !lstrcmpW(names(r), SOURCE) && !_wcsnicmp(computer, own, lstrlenW(own)) && r->Length % 4 == 0 && *(const DWORD *)(b + r->Length - 4) == r->Length && now - r->TimeGenerated < 300 && now - r->TimeWritten < 300;
}

/// `h` has the three events of `writing`, from `oldest`.
static void reading(const char *what, HANDLE h, PSID sid) {
    char name[64];
    DWORD count = 0, oldest = 0;
#define NAME(s) (snprintf(name, sizeof name, "%s.%s", what, s), name)
    check(NAME("count"), GetNumberOfEventLogRecords(h, &count) && count == 3 && GetOldestEventLogRecord(h, &oldest) && oldest);
    check(NAME("read-all"), ReadEventLogW(h, FORWARDS, 0, buf, sizeof buf, &got, &need) && first()->RecordNumber == oldest && is_first(first(), sid));
    const EVENTLOGRECORD *r = first();
    DWORD n = 0, total = 0;
    for (; total < got; n++, total += r->Length, r = (const EVENTLOGRECORD *)(buf + total))
        if (n == 1)
            check(NAME("second"), r->RecordNumber == oldest + 1 && !lstrcmpW(joined(r), L"\x00e9t\x00e9") && !r->UserSidLength && !r->DataLength);
    check(NAME("three"), n == 3 && total == got);
    check(NAME("end"), FAILS(ReadEventLogW(h, FORWARDS, 0, buf, sizeof buf, &got, &need), ERROR_HANDLE_EOF) && got == 0);
    check(NAME("seek"), ReadEventLogW(h, EVENTLOG_SEEK_READ | EVENTLOG_BACKWARDS_READ, oldest + 1, buf, sizeof buf, &got, &need) && first()->RecordNumber == oldest + 1 && got == first()->Length + ((const EVENTLOGRECORD *)(buf + first()->Length))->Length);
    SetLastError(0);
    snprintf(name, sizeof name, "%s-seek-too-far", what);
    observe(name, ReadEventLogW(h, EVENTLOG_SEEK_READ | EVENTLOG_FORWARDS_READ, oldest + 3, buf, sizeof buf, &got, &need) ? 0 : GetLastError());
}

static void one_by_one(void) {
    HANDLE h = OpenEventLogW(NULL, LOG);
    DWORD numbers[4] = {0}, n = 0;
    check("read.small", FAILS(ReadEventLogW(h, BACKWARDS, 0, buf, 8, &got, &need), ERROR_INSUFFICIENT_BUFFER) && need > sizeof(EVENTLOGRECORD) && !got);
    while (n < 4 && !ReadEventLogW(h, BACKWARDS, 0, buf, 0, &got, &need) && GetLastError() == ERROR_INSUFFICIENT_BUFFER && ReadEventLogW(h, BACKWARDS, 0, buf, need, &got, &need))
        numbers[n++] = first()->RecordNumber;
    check("read.backwards", n == 3 && numbers[0] == numbers[1] + 1 && numbers[1] == numbers[2] + 1);
    if (ReadEventLogW(h, FORWARDS, 0, buf, sizeof buf, &got, &need))
        observe("read-turned-round", first()->RecordNumber - numbers[2]);
    check("read.flags", FAILS(ReadEventLogW(h, EVENTLOG_FORWARDS_READ, 0, buf, 512, &got, &need), ERROR_INVALID_PARAMETER) && FAILS(ReadEventLogW(h, 3 | EVENTLOG_FORWARDS_READ, 0, buf, 512, &got, &need), ERROR_INVALID_PARAMETER));
    CloseEventLog(h);
    h = OpenEventLogA(NULL, "MinwineP09");
    check("read.ansi", ReadEventLogA(h, FORWARDS, 0, buf, sizeof buf, &got, &need) && !strcmp((char *)(first() + 1), "MinwineP09Source") && !strcmp((char *)buf + first()->StringOffset, "one") && !strcmp((char *)buf + first()->StringOffset + 4, "tw\xf6") && !memcmp(buf + first()->DataOffset, "12345", 5));
    check("close", CloseEventLog(h) && FAILS(CloseEventLog(h), ERROR_INVALID_HANDLE));
}

static void backups(HANDLE h, PSID sid) {
    DWORD n = 0;
    check("backup", BackupEventLogW(h, backup));
    SetLastError(0);
    observe("backup-again", BackupEventLogW(h, backup) ? 0 : GetLastError());
    HANDLE b = OpenBackupEventLogW(NULL, backup);
    check("backup.open", b != NULL);
    reading("backup", b, sid);
    SetLastError(0);
    observe("backup-clear", ClearEventLogW(b, NULL) ? 0 : GetLastError());
    CloseEventLog(b);
    check("backup.none", FAILS(OpenBackupEventLogA(NULL, "minwine-p09-none.evt"), ERROR_FILE_NOT_FOUND));
    // Not a log at all.
    HANDLE f = CreateFileW(damaged, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, "This is no event log, only a text that is long enough to be one.", 64, &n, NULL);
    CloseHandle(f);
    SetLastError(0);
    b = OpenBackupEventLogW(NULL, damaged);
    check("backup.damaged", !b);
    observe("backup-damaged", GetLastError());
    DeleteFileW(damaged);
}

static DWORD WINAPI waiter(void *event) {
    return WaitForSingleObject(event, 20000);
}

static void notified(HANDLE src) {
    HANDLE h = OpenEventLogW(NULL, LOG), event = CreateEventW(NULL, FALSE, FALSE, NULL), thread;
    check("notify", NotifyChangeEventLog(h, event));
    observe("notify-null", FAILS(NotifyChangeEventLog(h, NULL), ERROR_INVALID_HANDLE));
    thread = CreateThread(NULL, 0, waiter, event, 0, NULL);
    // The event is pulsed: only a thread that waits already sees it.
    for (int i = 0; i < 300 && WaitForSingleObject(thread, 20) == WAIT_TIMEOUT; i++)
        ReportEventW(src, EVENTLOG_INFORMATION_TYPE, 0, 4, NULL, 0, 0, NULL, NULL);
    DWORD code = 99;
    WaitForSingleObject(thread, 20000);
    GetExitCodeThread(thread, &code);
    check("notify.told", code == WAIT_OBJECT_0);
    CloseHandle(thread);
    CloseEventLog(h);
    CloseHandle(event);
}

static void cleared(HANDLE src) {
    HANDLE h = OpenEventLogW(NULL, LOG);
    DWORD full = 9, count = 9;
    check("information", FAILS(GetEventLogInformation(h, EVENTLOG_FULL_INFO, &full, 2, &need), ERROR_INSUFFICIENT_BUFFER) && need == 4 && GetEventLogInformation(h, EVENTLOG_FULL_INFO, &full, 4, &need) && !full);
    SetLastError(0);
    observe("information-level-1", GetEventLogInformation(h, 1, &full, 4, &need) ? 0 : GetLastError());
    check("clear.backup-exists", !ClearEventLogW(h, backup) && GetNumberOfEventLogRecords(h, &count) && count);
    DeleteFileW(backup);
    check("clear", ClearEventLogW(h, backup) && GetFileAttributesW(backup) != INVALID_FILE_ATTRIBUTES);
    SetLastError(0);
    observe("read-after-clear", ReadEventLogW(h, FORWARDS, 0, buf, sizeof buf, &got, &need) ? 0 : GetLastError());
    CloseEventLog(h);
    h = OpenEventLogW(NULL, LOG);
    check("clear.empty", GetNumberOfEventLogRecords(h, &count) && !count && FAILS(ReadEventLogW(h, FORWARDS, 0, buf, sizeof buf, &got, &need), ERROR_HANDLE_EOF));
    if (GetOldestEventLogRecord(h, &count))
        observe("oldest-of-empty", count);
    check("clear.report", ReportEventW(src, EVENTLOG_INFORMATION_TYPE, 0, 5, NULL, 0, 0, NULL, NULL) && ReadEventLogW(h, FORWARDS, 0, buf, sizeof buf, &got, &need) && first()->EventID == 5);
    observe("number-after-clear", first()->RecordNumber);
    CloseEventLog(h);
}

/// Past the log's size the oldest events go.
static void full(HANDLE src) {
    HANDLE h = OpenEventLogW(NULL, LOG);
    DWORD oldest = 0, count = 0;
    int ok = 1;
    for (DWORD i = 0; i < 40; i++)
        ok &= ReportEventW(src, EVENTLOG_INFORMATION_TYPE, 0, 100 + i, NULL, 0, 60000, NULL, buf);
    check("full.report", ok);
    check("full.oldest", GetOldestEventLogRecord(h, &oldest) && oldest > 1 && GetNumberOfEventLogRecords(h, &count) && count < 40);
    check("full.newest", ReadEventLogW(h, BACKWARDS, 0, buf, 70000, &got, &need) && first()->EventID == 139 && first()->RecordNumber == oldest + count - 1);
    ClearEventLogW(h, NULL);
    CloseEventLog(h);
}

/// Only minwine keeps the log where this program can damage it: a damaged one
/// is started again by the next event (D1308).
static void broken(HANDLE src) {
    static const struct {
        const char *what;
        DWORD at, value;
        int cut;
    } how[] = {{"broken.header", 4, 0, 0},     {"broken.end", 20, 0xFFFFFFF0, 0}, {"broken.length", 48, 60, 0},
               {"broken.number", 48 + 8, 9, 0}, {"broken.strings", 48 + 36, 0xFFFFFFFF, 0}, {"broken.sid", 48 + 40, 0x7FFFFFFF, 0},
               {"broken.data", 48 + 48, 0xFFFFFFFF, 0}, {"broken.cut", 0, 48, 1}};
    WCHAR path[MAX_PATH];
    DWORD n, count;
    GetSystemWindowsDirectoryW(path, MAX_PATH);
    lstrcatW(path, L"\\minwine\\EventLog\\" LOG L".evt");
    if (GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES)
        return;
    for (int i = 0; i < 8; i++) {
        const WCHAR *two[] = {L"one", L"two"};
        ReportEventW(src, EVENTLOG_WARNING_TYPE, 0, 20, NULL, 2, 5, two, "12345");
        HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
        SetFilePointer(f, how[i].at + how[i].cut * how[i].value, NULL, FILE_BEGIN);
        int ok = how[i].cut ? SetEndOfFile(f) : WriteFile(f, &how[i].value, 4, &n, NULL);
        CloseHandle(f);
        ok = ok && ReportEventW(src, EVENTLOG_WARNING_TYPE, 0, 30 + i, NULL, 2, 5, two, "12345");
        HANDLE h = OpenEventLogW(NULL, LOG);
        ok = ok && GetNumberOfEventLogRecords(h, &count) && count == 1 && ReadEventLogW(h, FORWARDS, 0, buf, sizeof buf, &got, &need) && first()->EventID == 30u + i && !lstrcmpW(joined(first()), L"one|two");
        if (!ok)
            printf("  error %lu, %lu events\n", GetLastError(), count);
        check(how[i].what, ok);
        CloseEventLog(h);
    }
}

int main(void) {
    HKEY key;
    PSID sid = NULL;
    WCHAR dir[MAX_PATH];
    GetTempPathW(MAX_PATH, dir);
    wsprintfW(backup, L"%sminwine-p09-backup.evt", dir);
    wsprintfW(damaged, L"%sminwine-p09-damaged.evt", dir);
    DeleteFileW(backup);
    ConvertStringSidToSidW(L"S-1-5-32-545", &sid);
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, LOGS LOG L"\\" SOURCE, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL)) {
        printf("skipped: no access to the registry\n");
        return 1;
    }
    RegCloseKey(key);
    // Windows' service needs a moment to see a new log.
    HANDLE h = OpenEventLogW(NULL, LOG);
    DWORD count = 0;
    if (GetNumberOfEventLogRecords(h, &count) && count)
        ClearEventLogW(h, NULL);
    CloseEventLog(h);
    h = OpenEventLogW(NULL, LOG);
    check("open", h != NULL);
    HANDLE src = RegisterEventSourceW(NULL, SOURCE);
    check("register", src != NULL);
    HANDLE a = RegisterEventSourceA(NULL, "a source that no log has");
    check("register.ansi", a && DeregisterEventSource(a) && FAILS(DeregisterEventSource(a), ERROR_INVALID_HANDLE));
    check("register.security", FAILS(RegisterEventSourceW(NULL, L"Security"), ERROR_ACCESS_DENIED));
    SetLastError(0);
    observe("open-other-computer", OpenEventLogW(L"\\\\minwine-p09.invalid", LOG) ? 0 : GetLastError());
    writing(src, sid);
    reading("log", h, sid);
    one_by_one();
    backups(h, sid);
    CloseEventLog(h);
    notified(src);
    cleared(src);
    full(src);
    broken(src);
    DeregisterEventSource(src);
    DeleteFileW(backup);
    LocalFree(sid);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, LOGS LOG);
    return finish();
}
