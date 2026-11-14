// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 16 (D297, D298, D299): directory change notifications, self-checking.
// ReadDirectoryChangesW (overlapped with an event, with a completion
// routine, through a completion port, and synchronous), ReadDirectoryChangesExW
// and the FindFirst/Next/CloseChangeNotification handles watch directories
// that another process (a child of this one) changes. It prints "FAIL <name>
// <got> <expected>" for each failed check, "observe <name> <value>" for each
// value D297 marks a default (not yet observed on Windows), "<family>: ok|fail"
// per family and "m9 dirnotify: pass|fail"; its exit code is the number of
// failures. The checks compare the relations Windows permits (every name
// once, a rename's old name right before its new name, each name's changes
// in the order they were made), not one complete sequence. Families:
// - child: a child creates, renames, makes and removes names in the watched
//   directory and moves a file out of it and another into it;
// - subtree: a child makes a directory tree and moves a file between two of
//   its directories (removed, then added, D299); a second
//   handle without the subtree sees only the top name;
// - buffer: a first call's 64-byte buffer overflows (TRUE, 0 bytes) and the
//   next change is reported again; a request smaller than what is recorded;
//   FindFirst/Next/CloseChangeNotification;
// - endings: CancelIoEx, the last close, a completion routine, a completion
//   port, the directory removed by another process;
// - errors: the documented and the default error codes;
// - stress: 1,000 rounds of a pending request ended by a cancel or a close,
//   each with one outcome;
// - extended: ReadDirectoryChangesExW with ReadDirectoryNotifyExtendedInformation
//   (D300, D301): a file created, renamed and a file that existed before the
//   watch removed (its last known size, attributes, times and id are
//   checked, D301); every field of every record is printed as observe lines
//   (whether FileId and ParentFileId equal GetFileInformationByHandle's
//   index of the file and of the directory), for a native run to compare.
// No call blocks without a bound.

#include "k32.h"

#define SHARE_RWD (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
#define NAMES (FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME)
#define ADDED FILE_ACTION_ADDED
#define REMOVED FILE_ACTION_REMOVED
#define OLD FILE_ACTION_RENAMED_OLD_NAME
#define NEW FILE_ACTION_RENAMED_NEW_NAME

static WCHAR exe[MAX_PATH];
static WCHAR cmd[1024];
static WCHAR base_dir[MAX_PATH];
static DWORD rbuf[2048]; // 8 KiB of records, DWORD-aligned
static int failures;

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void fail(const char *what, long long got, long long want) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(got);
    out(" ");
    dec(want);
    out("\n");
    failures++;
}

static void expect(const char *what, long long got, long long want) {
    if (got != want)
        fail(what, got, want);
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

static void family(const char *name, int before) {
    out(name);
    out(failures == before ? ": ok\n" : ": fail\n");
}

static WCHAR *wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static WCHAR *wnum(WCHAR *d, unsigned long long v) {
    WCHAR t[24];
    int n = 0;
    do {
        t[n++] = (WCHAR)(L'0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        *d++ = t[--n];
    *d = 0;
    return d;
}

static int weq(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

/// `<base>\<rel>` in one of four static buffers.
static WCHAR paths[4][MAX_PATH];
static const WCHAR *at(int which, const WCHAR *rel) {
    WCHAR *d = wput(paths[which], base_dir);
    if (*rel) {
        *d++ = L'\\';
        wput(d, rel);
    }
    return paths[which];
}

static void touch(const WCHAR *p) {
    HANDLE h = CreateFileW(p, GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
}

static HANDLE open_dir(const WCHAR *rel, DWORD access, BOOL overlapped) {
    DWORD flags = FILE_FLAG_BACKUP_SEMANTICS | (overlapped ? FILE_FLAG_OVERLAPPED : 0);
    return CreateFileW(at(3, rel), access, SHARE_RWD, 0, OPEN_EXISTING, flags, 0);
}

// ------------------------------------------------------------ records

#define MAX_RECORDS 64

static struct {
    DWORD action;
    WCHAR name[64];
} got[MAX_RECORDS];
static int ngot;

/// Append the records of `bytes` bytes at `rbuf`; 0 if their layout is bad
/// (an offset not a multiple of 4, a record past the data, the last one's
/// NextEntryOffset not 0).
static int parse(DWORD bytes) {
    unsigned char *b = (unsigned char *)rbuf;
    DWORD off = 0;
    if (bytes == 0)
        return 1;
    for (;;) {
        if (off % 4 != 0 || off + 12 > bytes)
            return 0;
        FILE_NOTIFY_INFORMATION *r = (FILE_NOTIFY_INFORMATION *)(b + off);
        if (off + 12 + r->FileNameLength > bytes)
            return 0;
        if (ngot < MAX_RECORDS) {
            DWORD n = r->FileNameLength / 2;
            if (n > 63)
                n = 63;
            got[ngot].action = r->Action;
            for (DWORD i = 0; i < n; i++)
                got[ngot].name[i] = r->FileName[i];
            got[ngot].name[n] = 0;
            ngot++;
        }
        if (r->NextEntryOffset == 0)
            return off + 12 + r->FileNameLength == bytes;
        off += r->NextEntryOffset;
    }
}

/// The index of the first record `action name` at or after `from`, or -1.
static int find(DWORD action, const WCHAR *name, int from) {
    for (int i = from; i < ngot; i++)
        if (got[i].action == action && weq(got[i].name, name))
            return i;
    return -1;
}

/// Overlapped requests on `h` until `want` records came or 5 s passed.
static void collect(HANDLE h, BOOL tree, DWORD filter, int want) {
    OVERLAPPED ov;
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    DWORD start = GetTickCount();
    while (ngot < want && GetTickCount() - start < 5000) {
        zero(&ov, sizeof ov);
        ov.hEvent = e;
        if (!ReadDirectoryChangesW(h, rbuf, sizeof rbuf, tree, filter, 0, &ov, 0)) {
            fail("collect-call", GetLastError(), 0);
            break;
        }
        DWORD n = 0;
        if (WaitForSingleObject(e, 5000) != WAIT_OBJECT_0) {
            CancelIoEx(h, &ov);
            GetOverlappedResult(h, &ov, &n, TRUE);
            break;
        }
        if (!GetOverlappedResult(h, &ov, &n, FALSE)) {
            fail("collect-result", GetLastError(), 0);
            break;
        }
        if (!parse(n))
            fail("record-layout", n, 0);
    }
    CloseHandle(e);
}

/// Print every record, for the log.
static void dump(const char *family_name) {
    for (int i = 0; i < ngot; i++) {
        out(family_name);
        out(" record ");
        dec(got[i].action);
        out(" ");
        char b[64];
        int n = 0;
        for (; got[i].name[n] && n < 63; n++)
            b[n] = (char)got[i].name[n];
        out_n(b, n);
        out("\n");
    }
}

// ------------------------------------------------------------ the child

static PROCESS_INFORMATION pi;

static BOOL spawn(const WCHAR *what) {
    WCHAR *d = wput(cmd, L"\"");
    d = wput(d, exe);
    d = wput(d, L"\" c ");
    d = wput(d, what);
    d = wput(d, L" ");
    wput(d, base_dir);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    zero(&pi, sizeof pi);
    return CreateProcessW(exe, cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi);
}

static long long finish(void) {
    long long code;
    if (WaitForSingleObject(pi.hProcess, 30000) != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 9999);
        WaitForSingleObject(pi.hProcess, 5000);
        code = -2;
    } else {
        DWORD c = 0;
        GetExitCodeProcess(pi.hProcess, &c);
        code = c;
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

static long long run_child(const WCHAR *what) {
    if (!spawn(what))
        return -1;
    return finish();
}

/// The child's operations; its exit code is the number of failed calls.
static void child(const WCHAR *p) {
    WCHAR what = *p;
    while (*p && *p != L' ')
        p++;
    while (*p == L' ')
        p++;
    wput(base_dir, p);
    UINT bad = 0;
    switch (what) {
    case L'n': // names: create, rename, directory, delete, out and in
        touch(at(0, L"w\\a"));
        bad += !MoveFileW(at(0, L"w\\a"), at(1, L"w\\b"));
        bad += !CreateDirectoryW(at(0, L"w\\d"), 0);
        bad += !DeleteFileW(at(0, L"w\\b"));
        bad += !RemoveDirectoryW(at(0, L"w\\d"));
        touch(at(0, L"w\\c"));
        bad += !MoveFileW(at(0, L"w\\c"), at(1, L"other\\c"));
        bad += !MoveFileW(at(0, L"other\\e"), at(1, L"w\\e"));
        break;
    case L't': // a tree, a step at a time: a new subdirectory's watch is
               // made when minwine reads its creation, and what happens
               // inside it before that is reported by its state then (D298)
        bad += !CreateDirectoryW(at(0, L"t\\s"), 0);
        Sleep(100);
        bad += !CreateDirectoryW(at(0, L"t\\s\\u"), 0);
        Sleep(100);
        touch(at(0, L"t\\s\\u\\f"));
        bad += !MoveFileW(at(0, L"t\\s\\u\\f"), at(1, L"t\\s\\g"));
        break;
    case L'm': // many long names
        for (int i = 0; i < 20; i++) {
            WCHAR rel[32];
            wnum(wput(rel, L"b\\overflowing-name-"), (unsigned)i);
            touch(at(0, rel));
        }
        break;
    case L'f': // one new file each
        touch(at(0, L"b\\one"));
        break;
    case L'g':
        touch(at(0, L"b\\two"));
        break;
    case L'h':
        touch(at(0, L"b\\three"));
        break;
    case L'r': // remove the watched directory
        bad += !RemoveDirectoryW(at(0, L"gone"));
        break;
    }
    ExitProcess(bad);
}

// ------------------------------------------------------------ families

static void names_family(void) {
    CreateDirectoryW(at(0, L"w"), 0);
    CreateDirectoryW(at(0, L"other"), 0);
    touch(at(0, L"other\\e"));
    HANDLE h = open_dir(L"w", FILE_LIST_DIRECTORY, TRUE);
    expect("names-open", h != INVALID_HANDLE_VALUE, 1);
    // The first call makes the buffer; it pends.
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    ngot = 0;
    expect("names-first-call", ReadDirectoryChangesW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0), 1);
    expect("names-first-pends", WaitForSingleObject(ov.hEvent, 0), WAIT_TIMEOUT);
    expect("names-child", run_child(L"n"), 0);
    DWORD n = 0;
    if (WaitForSingleObject(ov.hEvent, 5000) == WAIT_OBJECT_0 && GetOverlappedResult(h, &ov, &n, FALSE)) {
        if (!parse(n))
            fail("record-layout", n, 0);
    } else {
        fail("names-first-result", GetLastError(), 0);
    }
    CloseHandle(ov.hEvent);
    collect(h, FALSE, NAMES, 9);
    dump("names");
    expect("names-count", ngot, 9);
    int a = find(ADDED, L"a", 0), o = find(OLD, L"a", 0), b = find(NEW, L"b", 0);
    int d = find(ADDED, L"d", 0), rb = find(REMOVED, L"b", 0), rd = find(REMOVED, L"d", 0);
    int c = find(ADDED, L"c", 0), rc = find(REMOVED, L"c", 0), e = find(ADDED, L"e", 0);
    expect("names-all-found", a >= 0 && o >= 0 && b >= 0 && d >= 0 && rb >= 0 && rd >= 0 && c >= 0 && rc >= 0 && e >= 0, 1);
    expect("names-rename-pair-adjacent", b == o + 1, 1);
    expect("names-order", a < o && b < rb && d < rd && c < rc, 1);
    CloseHandle(h);
}

static void subtree_family(void) {
    CreateDirectoryW(at(0, L"t"), 0);
    HANDLE h = open_dir(L"t", FILE_LIST_DIRECTORY, TRUE);
    // A second handle on the directory, without the subtree.
    HANDLE flat_async = open_dir(L"t", FILE_LIST_DIRECTORY, TRUE);
    expect("tree-open", h != INVALID_HANDLE_VALUE && flat_async != INVALID_HANDLE_VALUE, 1);
    OVERLAPPED fov;
    zero(&fov, sizeof fov);
    fov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    static DWORD flat_buf[256];
    expect("tree-flat-call", ReadDirectoryChangesW(flat_async, flat_buf, sizeof flat_buf, FALSE, NAMES, 0, &fov, 0), 1);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    ngot = 0;
    expect("tree-first-call", ReadDirectoryChangesW(h, rbuf, sizeof rbuf, TRUE, NAMES, 0, &ov, 0), 1);
    expect("tree-child", run_child(L"t"), 0);
    DWORD n = 0;
    if (WaitForSingleObject(ov.hEvent, 5000) == WAIT_OBJECT_0 && GetOverlappedResult(h, &ov, &n, FALSE)) {
        if (!parse(n))
            fail("record-layout", n, 0);
    } else {
        fail("tree-first-result", GetLastError(), 0);
    }
    collect(h, TRUE, NAMES, 5);
    dump("tree");
    expect("tree-count", ngot, 5);
    int s = find(ADDED, L"s", 0), u = find(ADDED, L"s\\u", 0), f = find(ADDED, L"s\\u\\f", 0);
    // A move between two directories of the tree: removed, then added
    // (observed natively, run 43601710163, D299).
    int o = find(REMOVED, L"s\\u\\f", 0), g = find(ADDED, L"s\\g", 0);
    expect("tree-all-found", s >= 0 && u >= 0 && f >= 0 && o >= 0 && g >= 0, 1);
    expect("tree-order", s < u && u < f && f < o && o < g, 1);
    // The flat handle: the top name only.
    n = 0;
    if (WaitForSingleObject(fov.hEvent, 5000) == WAIT_OBJECT_0 && GetOverlappedResult(flat_async, &fov, &n, FALSE)) {
        FILE_NOTIFY_INFORMATION *r = (FILE_NOTIFY_INFORMATION *)flat_buf;
        WCHAR one[2] = {r->FileName[0], 0};
        expect("tree-flat-first", n >= 14 && r->Action == ADDED && r->FileNameLength == 2 && weq(one, L"s"), 1);
        expect("tree-flat-only-one", r->NextEntryOffset, 0);
    } else {
        fail("tree-flat-result", GetLastError(), 0);
    }
    CloseHandle(fov.hEvent);
    CloseHandle(ov.hEvent);
    CloseHandle(flat_async);
    CloseHandle(h);
}

static void buffer_family(void) {
    CreateDirectoryW(at(0, L"b"), 0);
    HANDLE h = open_dir(L"b", FILE_LIST_DIRECTORY, TRUE);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    // The first call's length (64) is the buffer kept between calls.
    expect("buf-first-call", ReadDirectoryChangesW(h, rbuf, 64, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, 0, &ov, 0), 1);
    expect("buf-child-one", run_child(L"f"), 0);
    DWORD n = 0;
    expect("buf-first-wait", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    expect("buf-first-result", GetOverlappedResult(h, &ov, &n, FALSE), 1);
    expect("buf-first-bytes", n, 12 + 6);
    // 20 records of 34 or 36 bytes cannot be kept in 64: an overflow is
    // TRUE with 0 bytes (documented).
    expect("buf-child-many", run_child(L"m"), 0);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    BOOL ok = ReadDirectoryChangesW(h, rbuf, 64, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, 0, &ov, 0);
    expect("buf-overflow-call", ok, 1);
    n = 77;
    expect("buf-overflow-wait", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    BOOL r = GetOverlappedResult(h, &ov, &n, FALSE);
    observe("buf-overflow-result", r ? 0 : (long long)GetLastError());
    expect("buf-overflow-bytes", n, 0);
    observe("buf-overflow-status", (long long)ov.Internal);
    // The next change is reported again.
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    expect("buf-after-call", ReadDirectoryChangesW(h, rbuf, 64, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, 0, &ov, 0), 1);
    expect("buf-child-again", run_child(L"g"), 0);
    n = 0;
    expect("buf-after-wait", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    GetOverlappedResult(h, &ov, &n, FALSE);
    ngot = 0;
    expect("buf-after-layout", parse(n), 1);
    expect("buf-after-two", ngot == 1 && find(ADDED, L"two", 0) == 0, 1);
    CloseHandle(h);

    // A call smaller than the recorded change: TRUE, 0 bytes. The call has
    // no OVERLAPPED; the change is recorded before it, so it does not wait.
    DWORD got_bytes = 99;
    HANDLE twin = open_dir(L"b", FILE_LIST_DIRECTORY, TRUE);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    expect("small-twin-call", ReadDirectoryChangesW(twin, rbuf, sizeof rbuf, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, 0, &ov, 0), 1);
    touch(at(0, L"b\\a-rather-long-name-for-a-small-buffer"));
    expect("small-twin-wait", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    GetOverlappedResult(twin, &ov, &n, FALSE);
    touch(at(0, L"b\\another-rather-long-name"));
    // The recorded change is larger than 16 bytes: TRUE, 0 bytes.
    expect("small-call", ReadDirectoryChangesW(twin, rbuf, 16, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, &got_bytes, 0, 0), 1);
    expect("small-bytes", got_bytes, 0);
    CloseHandle(twin);

    // FindFirst/Next/CloseChangeNotification.
    HANDLE c = FindFirstChangeNotificationW(at(0, L"b"), FALSE, FILE_NOTIFY_CHANGE_FILE_NAME);
    expect("find-first", c != INVALID_HANDLE_VALUE, 1);
    expect("find-quiet", WaitForSingleObject(c, 0), WAIT_TIMEOUT);
    expect("find-child", run_child(L"h"), 0);
    expect("find-signalled", WaitForSingleObject(c, 5000), WAIT_OBJECT_0);
    // A change recorded before FindNextChangeNotification satisfies the
    // next wait at once (documented).
    touch(at(0, L"b\\between"));
    expect("find-next", FindNextChangeNotification(c), 1);
    expect("find-recorded", WaitForSingleObject(c, 2000), WAIT_OBJECT_0);
    expect("find-next-again", FindNextChangeNotification(c), 1);
    expect("find-quiet-again", WaitForSingleObject(c, 50), WAIT_TIMEOUT);
    expect("find-close", FindCloseChangeNotification(c), 1);
    HANDLE missing = FindFirstChangeNotificationW(at(0, L"no-such-dir"), FALSE, FILE_NOTIFY_CHANGE_FILE_NAME);
    expect("find-missing", missing == INVALID_HANDLE_VALUE, 1);
    observe("find-missing-error", GetLastError());
}

static DWORD routine_error = 12345, routine_bytes = 12345;
static void WINAPI routine(DWORD error, DWORD bytes, OVERLAPPED *ov) {
    (void)ov;
    routine_error = error;
    routine_bytes = bytes;
}

static void endings_family(void) {
    CreateDirectoryW(at(0, L"e"), 0);
    HANDLE h = open_dir(L"e", FILE_LIST_DIRECTORY, TRUE);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    DWORD n = 0;
    // CancelIoEx: ERROR_OPERATION_ABORTED.
    expect("cancel-call", ReadDirectoryChangesW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0), 1);
    expect("cancel", CancelIoEx(h, &ov), 1);
    expect("cancel-result", GetOverlappedResult(h, &ov, &n, TRUE), 0);
    expect("cancel-error", GetLastError(), ERROR_OPERATION_ABORTED);
    // A completion routine at an alertable wait.
    expect("apc-call", ReadDirectoryChangesW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, routine), 1);
    touch(at(0, L"e\\apc"));
    expect("apc-wait", SleepEx(5000, TRUE), WAIT_IO_COMPLETION);
    expect("apc-error", routine_error, 0);
    expect("apc-bytes", routine_bytes, 12 + 6);
    // A completion port.
    HANDLE port = CreateIoCompletionPort(h, 0, 7, 1);
    expect("port", port != 0, 1);
    zero(&ov, sizeof ov);
    expect("port-call", ReadDirectoryChangesW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0), 1);
    touch(at(0, L"e\\port"));
    ULONG_PTR key = 0;
    OVERLAPPED *pov = 0;
    BOOL ok = GetQueuedCompletionStatus(port, &n, &key, &pov, 5000);
    expect("port-packet", ok && key == 7 && pov == &ov && n == 12 + 8, 1);
    CloseHandle(h);
    CloseHandle(port);
    // The last close of a handle with a request waiting: its OVERLAPPED
    // gets a status (D297's default: STATUS_NOTIFY_CLEANUP).
    h = open_dir(L"e", FILE_LIST_DIRECTORY, TRUE);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    expect("close-call", ReadDirectoryChangesW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0), 1);
    CloseHandle(h);
    expect("close-signalled", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    observe("close-status", (long long)ov.Internal);
    expect("close-bytes", ov.InternalHigh, 0);
    // The watched directory removed by another process while a request
    // waits (a default: observed, not checked).
    CreateDirectoryW(at(0, L"gone"), 0);
    h = open_dir(L"gone", FILE_LIST_DIRECTORY, TRUE);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    expect("rmdir-call", ReadDirectoryChangesW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0), 1);
    observe("rmdir-child", run_child(L"r"));
    DWORD w = WaitForSingleObject(ov.hEvent, 2000);
    observe("rmdir-signalled", w == WAIT_OBJECT_0);
    observe("rmdir-status", w == WAIT_OBJECT_0 ? (long long)ov.Internal : -1);
    if (w != WAIT_OBJECT_0) {
        CancelIoEx(h, &ov);
        WaitForSingleObject(ov.hEvent, 5000);
    }
    CloseHandle(h);
    RemoveDirectoryW(at(0, L"gone"));
}

static void errors_family(void) {
    CreateDirectoryW(at(0, L"x"), 0);
    touch(at(0, L"x\\file"));
    DWORD n = 0;
    // An asynchronous handle: a call that the system accepts pends (and is
    // cancelled) instead of blocking the fixture.
    HANDLE h = open_dir(L"x", FILE_LIST_DIRECTORY, TRUE);
    // A buffer not DWORD-aligned: ERROR_NOACCESS (documented).
    unsigned char *odd = (unsigned char *)rbuf + 2;
    expect("misaligned", ReadDirectoryChangesW(h, odd, 64, FALSE, NAMES, &n, 0, 0), 0);
    expect("misaligned-error", GetLastError(), ERROR_NOACCESS);
    // An invalid handle.
    expect("bad-handle", ReadDirectoryChangesW((HANDLE)0x1234, rbuf, 64, FALSE, NAMES, &n, 0, 0), 0);
    expect("bad-handle-error", GetLastError(), ERROR_INVALID_HANDLE);
    // Defaults (D297): a zero filter, a file, no listing access, the
    // extended class.
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    BOOL ok = ReadDirectoryChangesW(h, rbuf, 64, FALSE, 0, 0, &ov, 0);
    observe("zero-filter", ok ? 0 : (long long)GetLastError());
    if (ok) {
        CancelIoEx(h, &ov);
        WaitForSingleObject(ov.hEvent, 5000);
    }
    HANDLE f = CreateFileW(at(0, L"x\\file"), GENERIC_READ, SHARE_RWD, 0, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, 0);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    ok = ReadDirectoryChangesW(f, rbuf, 64, FALSE, NAMES, 0, &ov, 0);
    observe("on-a-file", ok ? 0 : (long long)GetLastError());
    if (ok) {
        CancelIoEx(f, &ov);
        WaitForSingleObject(ov.hEvent, 5000);
    }
    CloseHandle(f);
    HANDLE blind = open_dir(L"x", FILE_READ_ATTRIBUTES, TRUE);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    ok = ReadDirectoryChangesW(blind, rbuf, 64, FALSE, NAMES, 0, &ov, 0);
    observe("no-list-access", ok ? 0 : (long long)GetLastError());
    if (ok) {
        CancelIoEx(blind, &ov);
        WaitForSingleObject(ov.hEvent, 5000);
    }
    CloseHandle(blind);
    HANDLE a = open_dir(L"x", FILE_LIST_DIRECTORY, TRUE);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    ok = ReadDirectoryChangesExW(a, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0, ReadDirectoryNotifyExtendedInformation);
    observe("extended-class", ok ? 0 : (long long)GetLastError());
    if (ok) {
        CancelIoEx(a, &ov);
        WaitForSingleObject(ov.hEvent, 5000);
    }
    // ReadDirectoryChangesExW with the plain class works as the W call.
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE a2 = open_dir(L"x", FILE_LIST_DIRECTORY, TRUE);
    expect("ex-call", ReadDirectoryChangesExW(a2, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0, ReadDirectoryNotifyInformation), 1);
    touch(at(0, L"x\\ex"));
    expect("ex-wait", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    expect("ex-result", GetOverlappedResult(a2, &ov, &n, FALSE) && n == 12 + 4, 1);
    CloseHandle(a2);
    // A later call's filter (D297's default: the first call's stays). The
    // first call watches file names only; the second asks for directory
    // names; a directory is made.
    HANDLE a3 = open_dir(L"x", FILE_LIST_DIRECTORY, TRUE);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    expect("later-first-call", ReadDirectoryChangesW(a3, rbuf, sizeof rbuf, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, 0, &ov, 0), 1);
    touch(at(0, L"x\\later-file"));
    expect("later-first-wait", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    expect("later-filter-call", ReadDirectoryChangesW(a3, rbuf, sizeof rbuf, FALSE, FILE_NOTIFY_CHANGE_DIR_NAME, 0, &ov, 0), 1);
    CreateDirectoryW(at(0, L"x\\later"), 0);
    DWORD w = WaitForSingleObject(ov.hEvent, 500);
    observe("later-filter-dir-reported", w == WAIT_OBJECT_0);
    if (w != WAIT_OBJECT_0) {
        CancelIoEx(a3, &ov);
        WaitForSingleObject(ov.hEvent, 5000);
    }
    CloseHandle(a3);
    CloseHandle(a);
    CloseHandle(h);
}

#define ROUNDS 1000

static void stress_family(void) {
    CreateDirectoryW(at(0, L"s"), 0);
    OVERLAPPED ov;
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    DWORD bad = 0, cancelled = 0, cleaned = 0, changed = 0;
    for (DWORD i = 0; i < ROUNDS; i++) {
        HANDLE h = open_dir(L"s", FILE_LIST_DIRECTORY, TRUE);
        if (h == INVALID_HANDLE_VALUE) {
            bad++;
            continue;
        }
        zero(&ov, sizeof ov);
        ov.hEvent = e;
        if (!ReadDirectoryChangesW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0)) {
            bad++;
            CloseHandle(h);
            continue;
        }
        if (i % 3 == 0)
            touch(at(0, L"s\\churn"));
        if (i % 2 == 0) {
            CancelIoEx(h, &ov);
            if (WaitForSingleObject(e, 5000) != WAIT_OBJECT_0)
                bad++;
            CloseHandle(h);
        } else {
            CloseHandle(h);
            if (WaitForSingleObject(e, 5000) != WAIT_OBJECT_0)
                bad++;
        }
        DWORD s = (DWORD)ov.Internal;
        if (s == 0)
            changed++;
        else if (s == 0xC0000120)
            cancelled++;
        else if (s == 0x10B)
            cleaned++;
        else if (s == 0x103)
            bad++;
    }
    CloseHandle(e);
    expect("stress-bad", bad, 0);
    expect("stress-ended", cancelled + cleaned + changed > ROUNDS / 2, 1);
    observe("stress-cancelled", cancelled);
    observe("stress-cleaned", cleaned);
    observe("stress-changed", changed);
    DeleteFileW(at(0, L"s\\churn"));
}

// ------------------------------------------------------------ extended

/// `nFileIndexHigh:nFileIndexLow` of a handle.
static unsigned long long file_index(HANDLE h) {
    BY_HANDLE_FILE_INFORMATION i;
    zero(&i, sizeof i);
    if (!GetFileInformationByHandle(h, &i))
        return 0;
    return ((unsigned long long)i.nFileIndexHigh << 32) | i.nFileIndexLow;
}

static void observe_field(int i, const char *field, long long v) {
    char name[48];
    int n = 0;
    const char *pre = "ext-";
    while (*pre)
        name[n++] = *pre++;
    name[n++] = (char)('0' + i / 10);
    name[n++] = (char)('0' + i % 10);
    name[n++] = '-';
    while (*field && n < 46)
        name[n++] = *field++;
    name[n] = 0;
    observe(name, v);
}

static void extended_family(void) {
    CreateDirectoryW(at(0, L"xe"), 0);
    HANDLE pre = CreateFileW(at(0, L"xe\\pre"), GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    DWORD w = 0;
    WriteFile(pre, "hello", 5, &w, 0);
    unsigned long long pre_id = file_index(pre);
    CloseHandle(pre);
    HANDLE h = open_dir(L"xe", FILE_LIST_DIRECTORY, TRUE);
    unsigned long long dir_id = file_index(h);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    expect("ext-call", ReadDirectoryChangesExW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0, ReadDirectoryNotifyExtendedInformation), 1);
    HANDLE f = CreateFileW(at(0, L"xe\\f"), GENERIC_WRITE, SHARE_RWD, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    static unsigned char data[3000];
    WriteFile(f, data, sizeof data, &w, 0);
    unsigned long long f_id = file_index(f);
    CloseHandle(f);
    MoveFileW(at(0, L"xe\\f"), at(1, L"xe\\g"));
    DeleteFileW(at(0, L"xe\\pre"));
    // Records until four came or 5 s passed: added f, the rename's two
    // names, removed pre (in whatever calls they come).
    DWORD start = GetTickCount();
    int records = 0;
    for (;;) {
        DWORD n = 0;
        if (WaitForSingleObject(ov.hEvent, 5000) != WAIT_OBJECT_0 || !GetOverlappedResult(h, &ov, &n, FALSE)) {
            fail("ext-result", GetLastError(), 0);
            break;
        }
        observe("ext-call-bytes", n);
        unsigned char *b = (unsigned char *)rbuf;
        DWORD off = 0;
        while (n && off + 84 <= n) {
            FILE_NOTIFY_EXTENDED_INFORMATION *r = (FILE_NOTIFY_EXTENDED_INFORMATION *)(b + off);
            observe_field(records, "offset-mod-8", off % 8);
            observe_field(records, "action", r->Action);
            WCHAR one = r->FileNameLength >= 2 ? r->FileName[0] : 0;
            observe_field(records, "name-first-char", one);
            observe_field(records, "name-bytes", r->FileNameLength);
            observe_field(records, "size", r->FileSize.QuadPart);
            observe_field(records, "allocated", r->AllocatedLength.QuadPart);
            observe_field(records, "attributes", r->FileAttributes);
            observe_field(records, "times-nonzero",
                          (r->CreationTime.QuadPart != 0) + (r->LastModificationTime.QuadPart != 0) +
                              (r->LastChangeTime.QuadPart != 0) + (r->LastAccessTime.QuadPart != 0));
            unsigned long long id = (unsigned long long)r->FileId.QuadPart;
            observe_field(records, "id-is-f", id == f_id);
            observe_field(records, "id-is-pre", id == pre_id);
            observe_field(records, "parent-is-dir", (unsigned long long)r->ParentFileId.QuadPart == dir_id);
            if (r->Action == FILE_ACTION_REMOVED) {
                // A removed name keeps its last known state (observed
                // natively, run 43623819638, D301); its allocation stays
                // an observe line (NTFS's small-file allocation, D301's
                // recorded difference).
                expect("ext-removed-size", r->FileSize.QuadPart, 5);
                expect("ext-removed-attributes", r->FileAttributes, FILE_ATTRIBUTE_ARCHIVE);
                expect("ext-removed-times-nonzero",
                       (r->CreationTime.QuadPart != 0) + (r->LastModificationTime.QuadPart != 0) +
                           (r->LastChangeTime.QuadPart != 0) + (r->LastAccessTime.QuadPart != 0),
                       4);
                expect("ext-removed-id-is-pre", (unsigned long long)r->FileId.QuadPart == pre_id, 1);
            }
            records++;
            if (r->NextEntryOffset == 0)
                break;
            off += r->NextEntryOffset;
        }
        if (records >= 4 || GetTickCount() - start > 5000)
            break;
        zero(&ov, sizeof ov);
        ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
        if (!ReadDirectoryChangesExW(h, rbuf, sizeof rbuf, FALSE, NAMES, 0, &ov, 0, ReadDirectoryNotifyExtendedInformation)) {
            fail("ext-again", GetLastError(), 0);
            break;
        }
    }
    observe("ext-records", records);
    expect("ext-four-records", records, 4);
    CloseHandle(h);
    DeleteFileW(at(0, L"xe\\g"));
    RemoveDirectoryW(at(0, L"xe"));
}

// ------------------------------------------------------------ main

static void cleanup(void) {
    static const WCHAR *const files[] = {
        L"w\\e", L"other\\c", L"t\\s\\g", L"b\\one", L"b\\two", L"b\\three", L"b\\between",
        L"b\\a-rather-long-name-for-a-small-buffer", L"b\\another-rather-long-name", L"e\\apc",
        L"e\\port", L"x\\file", L"x\\ex", L"x\\later-file",
    };
    for (unsigned i = 0; i < sizeof files / sizeof files[0]; i++)
        DeleteFileW(at(0, files[i]));
    for (int i = 0; i < 20; i++) {
        WCHAR rel[32];
        wnum(wput(rel, L"b\\overflowing-name-"), (unsigned)i);
        DeleteFileW(at(0, rel));
    }
    static const WCHAR *const dirs[] = {
        L"x\\later", L"t\\s\\u", L"t\\s", L"w", L"other", L"t", L"b", L"e", L"x", L"s", L"",
    };
    for (unsigned i = 0; i < sizeof dirs / sizeof dirs[0]; i++)
        RemoveDirectoryW(at(0, dirs[i]));
}

void entry(void) {
    GetModuleFileNameW(0, exe, MAX_PATH);
    const WCHAR *p = GetCommandLineW();
    if (*p == L'"') {
        p++;
        while (*p && *p != L'"')
            p++;
        if (*p)
            p++;
    } else {
        while (*p && *p != L' ')
            p++;
    }
    while (*p == L' ')
        p++;
    if (p[0] == L'c' && p[1] == L' ') {
        child(p + 2);
        ExitProcess(1000);
    }
    WCHAR here[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, here);
    WCHAR *d = wput(base_dir, here);
    if (d > base_dir && d[-1] == L'\\')
        d--;
    d = wput(d, L"\\m9dn-");
    wnum(d, GetCurrentProcessId());
    CreateDirectoryW(base_dir, 0);
    int before = failures;
    names_family();
    family("child", before);
    before = failures;
    subtree_family();
    family("subtree", before);
    before = failures;
    buffer_family();
    family("buffer", before);
    before = failures;
    endings_family();
    family("endings", before);
    before = failures;
    errors_family();
    family("errors", before);
    before = failures;
    stress_family();
    family("stress", before);
    before = failures;
    extended_family();
    family("extended", before);
    cleanup();
    out(failures ? "m9 dirnotify: fail\n" : "m9 dirnotify: pass\n");
    ExitProcess((UINT)failures);
}
