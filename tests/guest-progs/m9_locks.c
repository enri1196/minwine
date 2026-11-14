// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 step 3 (D288, D289, D290): byte-range locks within a process
// and across processes, self-checking. It asserts what Microsoft documents
// and what the native probe run r1 observed (docs/m9-evidence/
// task15-s3-r1-windows): it prints "FAIL <check> <detail>" for each failed
// check, "<family>: ok|fail" per family, "observe <name> <value>" for the
// rules r1 left open, and "m9 locks: pass|fail"; its exit code is the
// number of failures. Families:
// - rules: two handles of one file: exclusive and shared conflicts
//   (ERROR_LOCK_VIOLATION), a shared lock over the owner's own exclusive one,
//   unlock rules (ERROR_NOT_LOCKED), reads and writes into locked ranges
//   (nothing transferred), the same range twice, beyond the end, zero
//   length, offsets past 2^63 and a range ending at 2^64, a duplicate
//   handle, close, a directory, an append-only handle, a pipe;
// - child: a child process with the handle inherited is another owner; a
//   child's own open; a child that exits or is terminated holding a lock;
//   the parent's last close while a child holds the file object;
// - files: a deleted file keeps its locks, a new file under the name does
//   not share them; a full path and (where the system has CreateHardLinkW) a
//   hard link reach the same locks;
// - wait: a waiting lock granted when the holder unlocks or closes, in this
//   process and in a child; an overlapped waiting lock (observe lines:
//   Windows pends it, minwine waits on the calling thread, D288);
// - stress: 1,000 rounds in each of two processes of open, waiting lock,
//   counter increment, unlock and close: the counter must reach 2,000.
// Every wait is bounded; children are waited for with a timeout and
// terminated after it.

#include "k32.h"

typedef BOOL(WINAPI *hardlink_fn)(const WCHAR *, const WCHAR *, void *);

#define EX (LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY)
#define SH LOCKFILE_FAIL_IMMEDIATELY
#define SHARE_ALL (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
#define TOP 0xffffffffffffffffull
#define HALF 0x8000000000000000ull
#define ROUNDS 1000

static int failures;
static WCHAR exe[MAX_PATH];
static WCHAR cmd[1024];
static unsigned char buf[256];
static DWORD got, tag;

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void expect(const char *what, int ok, long long detail) {
    if (!ok)
        fail(what, detail);
}

static void family(const char *name, int before) {
    out(name);
    out(failures == before ? ": ok\n" : ": fail\n");
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

/// A call's Win32 error, 0 for success.
static long long err_of(BOOL ok) {
    return ok ? 0 : (long long)GetLastError();
}

/// Expect a call's error to be `want` (0: success).
static void is(const char *what, BOOL ok, long long want) {
    long long e = err_of(ok);
    expect(what, e == want, e);
}

static HANDLE open_file(const WCHAR *p, DWORD access, DWORD flags, BOOL inherit) {
    SECURITY_ATTRIBUTES sa;
    zero(&sa, sizeof sa);
    sa.nLength = sizeof sa;
    sa.bInheritHandle = inherit;
    return CreateFileW(p, access, SHARE_ALL, &sa, OPEN_ALWAYS, flags, 0);
}

static HANDLE rw(const WCHAR *p) {
    return open_file(p, GENERIC_READ | GENERIC_WRITE, FILE_ATTRIBUTE_NORMAL, FALSE);
}

static void make(const WCHAR *p, unsigned n) {
    HANDLE h = CreateFileW(p, GENERIC_WRITE, SHARE_ALL, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    for (unsigned i = 0; i < n && i < sizeof buf; i++)
        buf[i] = (unsigned char)i;
    DWORD w = 0;
    WriteFile(h, buf, n, &w, 0);
    CloseHandle(h);
}

static void at(OVERLAPPED *o, unsigned long long off) {
    zero(o, sizeof *o);
    o->Offset = (DWORD)off;
    o->OffsetHigh = (DWORD)(off >> 32);
}

static BOOL lk(HANDLE h, unsigned long long off, unsigned long long len, DWORD flags) {
    OVERLAPPED o;
    at(&o, off);
    return LockFileEx(h, flags, 0, (DWORD)len, (DWORD)(len >> 32), &o);
}

static BOOL ul(HANDLE h, unsigned long long off, unsigned long long len) {
    OVERLAPPED o;
    at(&o, off);
    return UnlockFileEx(h, 0, (DWORD)len, (DWORD)(len >> 32), &o);
}

static BOOL rd(HANDLE h, unsigned long long off, DWORD n) {
    OVERLAPPED o;
    at(&o, off);
    got = 0;
    return ReadFile(h, buf, n, &got, &o);
}

static BOOL wr(HANDLE h, unsigned long long off, DWORD n) {
    OVERLAPPED o;
    at(&o, off);
    got = 0;
    return WriteFile(h, buf, n, &got, &o);
}

// ------------------------------------------------------------ children

static unsigned long long num(const WCHAR **p) {
    while (**p == L' ')
        (*p)++;
    unsigned long long v = 0;
    while (**p >= L'0' && **p <= L'9')
        v = v * 10 + (unsigned long long)(*(*p)++ - L'0');
    return v;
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

static WCHAR ready_name[64], go_name[64];

static void event_names(DWORD t) {
    wnum(wput(ready_name, L"m9locks-ready-"), t);
    wnum(wput(go_name, L"m9locks-go-"), t);
}

#define CHILD_FILE L"lk-child.dat"
#define STRESS_FILE L"lk-stress.dat"

/// `count` rounds on the stress file: open, wait for `[0, 8)`, add one to
/// the counter there, unlock, close. 0, or the round's failure.
static DWORD stress_rounds(int count) {
    for (int i = 0; i < count; i++) {
        HANDLE h = rw(STRESS_FILE);
        if (h == INVALID_HANDLE_VALUE)
            return 2001;
        if (!lk(h, 0, 8, LOCKFILE_EXCLUSIVE_LOCK))
            return 2002;
        unsigned long long v = 0;
        OVERLAPPED o;
        DWORD n = 0;
        at(&o, 0);
        if (!ReadFile(h, &v, 8, &n, &o) || n != 8)
            return 2003;
        v++;
        at(&o, 0);
        if (!WriteFile(h, &v, 8, &n, &o) || n != 8)
            return 2004;
        if (!ul(h, 0, 8))
            return 2005;
        CloseHandle(h);
    }
    return 0;
}

/// A child: `c <op> <handle> <offset> <length> <tag>`; its exit code is the
/// operation's Win32 error (0 for success) or 1000 + a setup failure.
static void child(const WCHAR *p) {
    WCHAR op = *p++;
    HANDLE h = (HANDLE)(ULONG_PTR)num(&p);
    unsigned long long off = num(&p), len = num(&p);
    DWORD t = (DWORD)num(&p);
    event_names(t);
    BOOL ok = FALSE;
    switch (op) {
    case L'r':
        ok = rd(h, off, (DWORD)len);
        break;
    case L'w':
        ok = wr(h, off, (DWORD)len);
        break;
    case L'u':
        ok = ul(h, off, len);
        break;
    case L'l':
        ok = lk(h, off, len, EX);
        break;
    case L'R':
    case L'L': {
        HANDLE own = rw(CHILD_FILE);
        if (own == INVALID_HANDLE_VALUE)
            ExitProcess(1001);
        ok = op == L'R' ? rd(own, off, (DWORD)len) : lk(own, off, len, EX);
        break;
    }
    case L'S':
        ExitProcess(stress_rounds((int)len));
    case L'W': {
        // Its own open, a waiting lock: 0 if granted after at least 100 ms.
        HANDLE own = rw(CHILD_FILE);
        HANDLE ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, ready_name);
        if (own == INVALID_HANDLE_VALUE || !ready)
            ExitProcess(1001);
        SetEvent(ready);
        ULONGLONG start = GetTickCount64();
        if (!lk(own, off, len, LOCKFILE_EXCLUSIVE_LOCK))
            ExitProcess(GetLastError());
        ExitProcess(GetTickCount64() - start >= 100 ? 0 : 3000);
    }
    case L'h':
    case L'k':
    case L'n':
    case L'O': {
        HANDLE own = op == L'O' ? rw(CHILD_FILE) : h;
        if (op != L'n' && !lk(own, off, len, EX))
            ExitProcess(GetLastError());
        HANDLE ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, ready_name);
        HANDLE go = OpenEventW(SYNCHRONIZE, FALSE, go_name);
        if (!ready || !go)
            ExitProcess(1002);
        SetEvent(ready);
        if (op == L'k')
            Sleep(30000);
        else if (WaitForSingleObject(go, 30000) != WAIT_OBJECT_0)
            ExitProcess(1003);
        ExitProcess(0);
    }
    default:
        ExitProcess(1000);
    }
    ExitProcess(ok ? 0 : GetLastError());
}

static PROCESS_INFORMATION pi;

static BOOL spawn(WCHAR op, HANDLE h, unsigned long long off, unsigned long long len) {
    WCHAR *d = wput(cmd, L"\"");
    d = wput(d, exe);
    d = wput(d, L"\" c ");
    *d++ = op;
    *d++ = L' ';
    d = wnum(d, (ULONG_PTR)h);
    *d++ = L' ';
    d = wnum(d, off);
    *d++ = L' ';
    d = wnum(d, len);
    *d++ = L' ';
    wnum(d, tag);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    zero(&pi, sizeof pi);
    return CreateProcessW(exe, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi);
}

/// The exit code of a child that ends by itself within `ms`; -2 if it had to
/// be terminated.
static long long finish(DWORD ms) {
    long long code;
    if (WaitForSingleObject(pi.hProcess, ms) != WAIT_OBJECT_0) {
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

static long long run_child(WCHAR op, HANDLE h, unsigned long long off, unsigned long long len) {
    if (!spawn(op, h, off, len))
        return -1;
    return finish(15000);
}

static HANDLE ready_ev, go_ev;

/// Start a child that reports ready (named events); 1 once it did.
static int hold(WCHAR op, HANDLE h, unsigned long long off, unsigned long long len) {
    tag++;
    event_names(tag);
    ready_ev = CreateEventW(0, TRUE, FALSE, ready_name);
    go_ev = CreateEventW(0, TRUE, FALSE, go_name);
    if (!spawn(op, h, off, len))
        return -1;
    HANDLE both[2] = {ready_ev, pi.hProcess};
    return WaitForMultipleObjects(2, both, FALSE, 15000) == WAIT_OBJECT_0;
}

static long long release(void) {
    SetEvent(go_ev);
    long long code = finish(15000);
    CloseHandle(ready_ev);
    CloseHandle(go_ev);
    return code;
}

// ------------------------------------------------------------ rules

static void rules(void) {
    int before = failures;
    const WCHAR *f = L"lk-rules.dat";
    make(f, 100);
    HANDLE h1 = rw(f), h2 = rw(f);
    expect("rules-open", h1 != INVALID_HANDLE_VALUE && h2 != INVALID_HANDLE_VALUE, GetLastError());
    is("ex-h1-10-10", lk(h1, 10, 10, EX), 0);
    is("sh-h2-15-5", lk(h2, 15, 5, SH), ERROR_LOCK_VIOLATION);
    is("lockfile-h2-15-1", LockFile(h2, 15, 0, 1, 0), ERROR_LOCK_VIOLATION);
    is("ex-h1-15-1-own", lk(h1, 15, 1, EX), ERROR_LOCK_VIOLATION);
    is("sh-h1-15-1-over-own-exclusive", lk(h1, 15, 1, SH), 0);
    is("unlock-h1-15-1", ul(h1, 15, 1), 0);
    is("read-h2-12-2", rd(h2, 12, 2), ERROR_LOCK_VIOLATION);
    is("write-h2-12-2", wr(h2, 12, 2), ERROR_LOCK_VIOLATION);
    is("read-h1-12-2-owner", rd(h1, 12, 2), 0);
    is("write-h1-12-2-owner", wr(h1, 12, 2), 0);
    is("read-h2-8-4-over-start", rd(h2, 8, 4), ERROR_LOCK_VIOLATION);
    expect("read-h2-8-4-nothing", got == 0, got);
    // Shared locks.
    is("sh-h1-40-10", lk(h1, 40, 10, SH), 0);
    is("sh-h2-45-10", lk(h2, 45, 10, SH), 0);
    is("write-h1-41-1-own-shared", wr(h1, 41, 1), ERROR_LOCK_VIOLATION);
    is("read-h2-41-1-shared", rd(h2, 41, 1), 0);
    is("ex-h2-46-1-over-shared", lk(h2, 46, 1, EX), ERROR_LOCK_VIOLATION);
    is("unlock-h1-40-10", ul(h1, 40, 10), 0);
    is("unlock-h2-45-10", ul(h2, 45, 10), 0);
    // Unlock exactly what was locked.
    is("unlock-h1-10-5-part", ul(h1, 10, 5), ERROR_NOT_LOCKED);
    is("unlock-h2-10-10-not-owner", ul(h2, 10, 10), ERROR_NOT_LOCKED);
    is("unlock-h1-10-10", ul(h1, 10, 10), 0);
    is("unlock-h1-10-10-again", ul(h1, 10, 10), ERROR_NOT_LOCKED);
    // The same range twice.
    is("sh-h1-60-5-first", lk(h1, 60, 5, SH), 0);
    is("sh-h1-60-5-second", lk(h1, 60, 5, SH), 0);
    is("unlock-h1-60-5-one", ul(h1, 60, 5), 0);
    is("ex-h2-61-1-one-left", lk(h2, 61, 1, EX), ERROR_LOCK_VIOLATION);
    is("unlock-h1-60-5-two", ul(h1, 60, 5), 0);
    is("ex-h2-61-1-none-left", lk(h2, 61, 1, EX), 0);
    ul(h2, 61, 1);
    // Beyond the end of the file.
    is("ex-h1-1000-10", lk(h1, 1000, 10, EX), 0);
    is("ex-h2-1005-1", lk(h2, 1005, 1, EX), ERROR_LOCK_VIOLATION);
    is("read-h2-1000-4", rd(h2, 1000, 4), ERROR_LOCK_VIOLATION);
    ul(h1, 1000, 10);
    // Zero length.
    is("ex-h1-70-0", lk(h1, 70, 0, EX), 0);
    is("ex-h1-70-0-again", lk(h1, 70, 0, EX), 0);
    is("ex-h2-70-0", lk(h2, 70, 0, EX), 0);
    is("write-h2-70-1-over-zero", wr(h2, 70, 1), 0);
    is("unlock-h1-70-0", ul(h1, 70, 0), 0);
    is("unlock-h1-70-0-again", ul(h1, 70, 0), 0);
    is("unlock-h1-70-0-third", ul(h1, 70, 0), ERROR_NOT_LOCKED);
    // Only h2's zero-length lock at 70 is left: an exclusive range over it.
    observe("ex-h1-65-10-over-other-zero", err_of(lk(h1, 65, 10, EX)));
    ul(h1, 65, 10);
    ul(h2, 70, 0);
    is("ex-h1-10-10-again", lk(h1, 10, 10, EX), 0);
    is("ex-h2-15-0-inside", lk(h2, 15, 0, EX), ERROR_LOCK_VIOLATION);
    is("ex-h2-10-0-at-start", lk(h2, 10, 0, EX), 0);
    is("ex-h2-20-0-at-end", lk(h2, 20, 0, EX), 0);
    observe("sh-h1-15-0-inside-own-exclusive", err_of(lk(h1, 15, 0, SH)));
    ul(h1, 15, 0);
    ul(h2, 10, 0);
    ul(h2, 20, 0);
    ul(h1, 10, 10);
    // Offsets past 2^63 and a range ending at 2^64.
    is("ex-h1-half", lk(h1, HALF, 1, EX), 0);
    is("ex-h2-half", lk(h2, HALF, 1, EX), ERROR_LOCK_VIOLATION);
    is("ex-h2-half-plus-1", lk(h2, HALF + 1, 1, EX), 0);
    is("ex-h1-top-16", lk(h1, TOP - 15, 16, EX), 0);
    is("unlock-h1-half", ul(h1, HALF, 1), 0);
    is("unlock-h2-half-plus-1", ul(h2, HALF + 1, 1), 0);
    is("unlock-h1-top-16", ul(h1, TOP - 15, 16), 0);
    // A duplicate is the same owner; the last close releases.
    HANDLE d = 0;
    is("ex-h1-10-10-dup", lk(h1, 10, 10, EX), 0);
    is("duplicate", DuplicateHandle(GetCurrentProcess(), h1, GetCurrentProcess(), &d, 0, FALSE, DUPLICATE_SAME_ACCESS),
       0);
    is("read-dup-12-2", rd(d, 12, 2), 0);
    CloseHandle(h1);
    is("ex-h2-10-10-dup-open", lk(h2, 10, 10, EX), ERROR_LOCK_VIOLATION);
    CloseHandle(d);
    is("ex-h2-10-10-closed", lk(h2, 10, 10, EX), 0);
    ul(h2, 10, 10);
    CloseHandle(h2);
    // A directory, an append-only handle, a pipe.
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY | GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS, 0);
    is("directory", lk(dir, 0, 1, EX), ERROR_INVALID_PARAMETER);
    CloseHandle(dir);
    HANDLE ap = open_file(f, FILE_APPEND_DATA, 0, FALSE);
    is("append-only", lk(ap, 0, 1, EX), ERROR_ACCESS_DENIED);
    CloseHandle(ap);
    HANDLE pr = 0, pw = 0;
    CreatePipe(&pr, &pw, 0, 0);
    is("pipe", lk(pr, 0, 1, EX), ERROR_INVALID_FUNCTION);
    CloseHandle(pr);
    CloseHandle(pw);
    family("rules", before);
}

// ------------------------------------------------------------ child processes

static void children(void) {
    int before = failures;
    make(CHILD_FILE, 100);
    HANDLE hi = open_file(CHILD_FILE, GENERIC_READ | GENERIC_WRITE, FILE_ATTRIBUTE_NORMAL, TRUE);
    HANDLE hp = rw(CHILD_FILE);
    is("parent-ex-10-10", lk(hi, 10, 10, EX), 0);
    long long c;
    c = run_child(L'r', hi, 12, 2);
    expect("child-read-inherited", c == ERROR_LOCK_VIOLATION, c);
    c = run_child(L'w', hi, 12, 2);
    expect("child-write-inherited", c == ERROR_LOCK_VIOLATION, c);
    c = run_child(L'r', hi, 30, 2);
    expect("child-read-inherited-free", c == 0, c);
    c = run_child(L'u', hi, 10, 10);
    expect("child-unlock-inherited", c == ERROR_NOT_LOCKED, c);
    c = run_child(L'l', hi, 12, 2);
    expect("child-lock-inherited", c == ERROR_LOCK_VIOLATION, c);
    c = run_child(L'R', hi, 12, 2);
    expect("child-own-read", c == ERROR_LOCK_VIOLATION, c);
    c = run_child(L'L', hi, 12, 2);
    expect("child-own-lock", c == ERROR_LOCK_VIOLATION, c);
    c = run_child(L'l', hi, 90, 2);
    expect("child-lock-free-then-exit", c == 0, c);
    is("parent-ex-90-2-after-child-exit", lk(hp, 90, 2, EX), 0);
    ul(hp, 90, 2);
    is("parent-unlock-10-10", ul(hi, 10, 10), 0);

    // A child holds a lock through the inherited handle, then exits.
    expect("hold-ready", hold(L'h', hi, 30, 5) == 1, 0);
    is("hold-parent-read-same-object", rd(hi, 31, 1), ERROR_LOCK_VIOLATION);
    is("hold-parent-unlock-same-object", ul(hi, 30, 5), ERROR_NOT_LOCKED);
    is("hold-parent-ex", lk(hp, 30, 5, EX), ERROR_LOCK_VIOLATION);
    c = release();
    expect("hold-exit", c == 0, c);
    is("hold-parent-ex-after-exit", lk(hp, 30, 5, EX), 0);
    ul(hp, 30, 5);

    // A child holding a lock is terminated.
    expect("kill-ready", hold(L'k', hi, 40, 5) == 1, 0);
    is("kill-parent-ex-before", lk(hp, 40, 5, EX), ERROR_LOCK_VIOLATION);
    TerminateProcess(pi.hProcess, 77);
    c = finish(15000);
    expect("kill-exit", c == 77, c);
    CloseHandle(ready_ev);
    CloseHandle(go_ev);
    is("kill-parent-ex-after", lk(hp, 40, 5, EX), 0);
    ul(hp, 40, 5);

    // The parent's last close while a child still holds the file object.
    is("close-parent-ex-50-5", lk(hi, 50, 5, EX), 0);
    expect("close-ready", hold(L'n', hi, 0, 0) == 1, 0);
    CloseHandle(hi);
    is("close-parent-lock-released", lk(hp, 50, 5, EX), 0);
    ul(hp, 50, 5);
    c = release();
    expect("close-exit", c == 0, c);
    CloseHandle(hp);
    family("child", before);
}

// ------------------------------------------------------------ files

static void files(hardlink_fn hardlink) {
    int before = failures;
    // A deleted file keeps its locks for its open handles.
    make(L"lk-del.dat", 100);
    HANDLE a1 = rw(L"lk-del.dat"), a2 = rw(L"lk-del.dat");
    is("del-lock", lk(a1, 0, 10, EX), 0);
    is("del-delete", DeleteFileW(L"lk-del.dat"), 0);
    is("del-other-handle", lk(a2, 0, 10, EX), ERROR_LOCK_VIOLATION);
    is("del-read", rd(a2, 2, 2), ERROR_LOCK_VIOLATION);
    HANDLE n = CreateFileW(L"lk-del.dat", GENERIC_READ | GENERIC_WRITE, SHARE_ALL, 0, CREATE_NEW, 0, 0);
    expect("del-create-new", n != INVALID_HANDLE_VALUE, GetLastError());
    is("del-new-file-free", lk(n, 0, 10, EX), 0);
    CloseHandle(n);
    CloseHandle(a1);
    is("del-after-close", lk(a2, 0, 10, EX), 0);
    CloseHandle(a2);
    DeleteFileW(L"lk-del.dat");
    // Aliases.
    make(L"lk-link.dat", 100);
    HANDLE c1 = rw(L"lk-link.dat");
    is("alias-lock", lk(c1, 0, 10, EX), 0);
    static WCHAR full[MAX_PATH + 8];
    WCHAR *d = wput(full, L"\\\\?\\");
    DWORD len = GetFullPathNameW(L"lk-link.dat", MAX_PATH, d, 0);
    expect("alias-fullpath", len > 0 && len < MAX_PATH, len);
    HANDLE c2 = rw(full);
    is("alias-fullpath-lock", lk(c2, 0, 10, EX), ERROR_LOCK_VIOLATION);
    is("alias-fullpath-read", rd(c2, 2, 2), ERROR_LOCK_VIOLATION);
    CloseHandle(c2);
    if (hardlink && hardlink(L"lk-link2.dat", L"lk-link.dat", 0)) {
        HANDLE c3 = rw(L"lk-link2.dat");
        is("alias-hardlink-lock", lk(c3, 0, 10, EX), ERROR_LOCK_VIOLATION);
        CloseHandle(c3);
        DeleteFileW(L"lk-link2.dat");
    } else {
        observe("alias-hardlink-skipped", hardlink ? (long long)GetLastError() : -1);
    }
    CloseHandle(c1);
    family("files", before);
}

// ------------------------------------------------------------ waiting

struct job {
    HANDLE h, ev, back, stay;
    unsigned long long off, len;
    DWORD flags;
    BOOL ok;
    DWORD err;
};

static DWORD WINAPI lock_thread(void *p) {
    struct job *j = (struct job *)p;
    OVERLAPPED o;
    at(&o, j->off);
    o.hEvent = j->ev;
    j->ok = LockFileEx(j->h, j->flags, 0, (DWORD)j->len, (DWORD)(j->len >> 32), &o);
    j->err = j->ok ? 0 : GetLastError();
    SetEvent(j->back);
    // Stay until the case ends: a pending request ends with its thread.
    if (j->stay)
        WaitForSingleObject(j->stay, 30000);
    return 0;
}

static HANDLE start_job(struct job *j) {
    j->back = CreateEventW(0, TRUE, FALSE, 0);
    return CreateThread(0, 0, lock_thread, j, 0, 0);
}

static void end_job(struct job *j, HANDLE t) {
    if (j->stay)
        SetEvent(j->stay);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    CloseHandle(j->back);
    if (j->stay)
        CloseHandle(j->stay);
}

static void waiting(void) {
    int before = failures;
    const WCHAR *f = L"lk-wait.dat";
    make(f, 100);
    HANDLE h1 = rw(f), h2 = rw(f);
    static struct job j;
    // Granted when the holder unlocks.
    lk(h1, 10, 10, EX);
    zero(&j, sizeof j);
    j.h = h2, j.off = 12, j.len = 2, j.flags = LOCKFILE_EXCLUSIVE_LOCK;
    HANDLE t = start_job(&j);
    expect("wait-blocked", WaitForSingleObject(j.back, 300) == WAIT_TIMEOUT, 0);
    ul(h1, 10, 10);
    expect("wait-granted", WaitForSingleObject(j.back, 5000) == WAIT_OBJECT_0 && j.ok, j.err);
    end_job(&j, t);
    is("wait-holder-refused", lk(h1, 12, 2, EX), ERROR_LOCK_VIOLATION);
    ul(h2, 12, 2);
    // Granted when the holder closes its handle.
    lk(h1, 30, 5, EX);
    zero(&j, sizeof j);
    j.h = h2, j.off = 30, j.len = 5, j.flags = LOCKFILE_EXCLUSIVE_LOCK;
    t = start_job(&j);
    expect("close-blocked", WaitForSingleObject(j.back, 300) == WAIT_TIMEOUT, 0);
    CloseHandle(h1);
    expect("close-granted", WaitForSingleObject(j.back, 5000) == WAIT_OBJECT_0 && j.ok, j.err);
    end_job(&j, t);
    ul(h2, 30, 5);
    CloseHandle(h2);
    // A child waits for this process's lock.
    make(CHILD_FILE, 100);
    HANDLE hp = rw(CHILD_FILE);
    lk(hp, 20, 10, EX);
    tag++;
    event_names(tag);
    ready_ev = CreateEventW(0, TRUE, FALSE, ready_name);
    go_ev = CreateEventW(0, TRUE, FALSE, go_name);
    expect("child-wait-start", spawn(L'W', 0, 25, 1), GetLastError());
    expect("child-wait-ready", WaitForSingleObject(ready_ev, 15000) == WAIT_OBJECT_0, 0);
    Sleep(200);
    ul(hp, 20, 10);
    long long c = finish(15000);
    expect("child-wait-granted-after-unlock", c == 0, c);
    CloseHandle(ready_ev);
    CloseHandle(go_ev);
    CloseHandle(hp);
    // An overlapped waiting lock: observe lines only (D288).
    HANDLE o1 = open_file(f, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED, FALSE);
    HANDLE o2 = open_file(f, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED, FALSE);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    OVERLAPPED a;
    at(&a, 40);
    a.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    LockFileEx(o1, EX, 0, 10, 0, &a);
    WaitForSingleObject(a.hEvent, 2000);
    zero(&j, sizeof j);
    j.h = o2, j.ev = ev, j.off = 45, j.len = 1, j.flags = LOCKFILE_EXCLUSIVE_LOCK;
    j.stay = CreateEventW(0, TRUE, FALSE, 0);
    t = start_job(&j);
    BOOL back = WaitForSingleObject(j.back, 1000) == WAIT_OBJECT_0;
    observe("ov-wait-call-returned", back);
    if (back)
        observe("ov-wait-call", j.err);
    UnlockFileEx(o1, 0, 10, 0, &a);
    expect("ov-wait-ends", WaitForSingleObject(back ? ev : j.back, 5000) == WAIT_OBJECT_0, 0);
    if (!back)
        observe("ov-wait-call-after-unlock", j.err);
    HANDLE s3 = rw(f);
    is("ov-wait-taken", lk(s3, 45, 1, EX), ERROR_LOCK_VIOLATION);
    CloseHandle(s3);
    end_job(&j, t);
    CloseHandle(a.hEvent);
    CloseHandle(ev);
    CloseHandle(o1);
    CloseHandle(o2);
    family("wait", before);
}

// ------------------------------------------------------------ stress

static void stress(void) {
    int before = failures;
    HANDLE h = CreateFileW(STRESS_FILE, GENERIC_WRITE, SHARE_ALL, 0, CREATE_ALWAYS, 0, 0);
    zero(buf, 16);
    DWORD n = 0;
    WriteFile(h, buf, 16, &n, 0);
    CloseHandle(h);
    BOOL started = spawn(L'S', 0, 0, ROUNDS);
    expect("stress-child-start", started, GetLastError());
    DWORD mine = stress_rounds(ROUNDS);
    expect("stress-parent-rounds", mine == 0, mine);
    long long c = started ? finish(120000) : -1;
    expect("stress-child-rounds", c == 0, c);
    h = rw(STRESS_FILE);
    unsigned long long v = 0;
    OVERLAPPED o;
    at(&o, 0);
    ReadFile(h, &v, 8, &n, &o);
    CloseHandle(h);
    expect("stress-counter", v == 2 * ROUNDS, (long long)v);
    family("stress", before);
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
    tag = GetCurrentProcessId() * 100;
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    hardlink_fn hardlink = k32 ? (hardlink_fn)GetProcAddress(k32, "CreateHardLinkW") : 0;
    rules();
    children();
    files(hardlink);
    waiting();
    stress();
    out(failures ? "m9 locks: fail\n" : "m9 locks: pass\n");
    ExitProcess(failures);
}
