// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 step 3: an observation-only probe of byte-range locks
// (LockFile, LockFileEx, UnlockFile, UnlockFileEx) on native Windows, within
// one process and across processes. It makes no verdict and has no golden:
// every line is "observe <name> <value>". For a call the value is its Win32
// error (0 for success) and, after a failure, "st=" and RtlGetLastNtStatus
// in hex. The values settle what Microsoft's documentation leaves open:
// - basic: exclusive and shared locks of two handles of one file; the same
//   handle's overlapping locks (exclusive over its own exclusive or shared,
//   shared over its own shared, the same range twice); adjacent ranges;
// - io: reads and writes into a locked range by another handle, by the
//   owner, by a read-only third handle; a read that overlaps a range's start
//   or end (and how many bytes it returned);
// - unlock: a partial range, a range inside a lock, another handle's lock,
//   twice, never locked; what one unlock leaves of two overlapping locks;
// - ranges: beyond the end of the file, zero length, offsets past 2^32 and
//   at 2^63 and 2^64 - 1, a length that overflows, the whole-file idiom;
// - handles: close releases; a duplicate in the same process (reads, writes,
//   unlock, close of one of the two);
// - access: a directory, attributes-only, read-only, write-only and
//   append-only handles, a pipe, a nonzero reserved argument;
// - wait: a waiting lock on a synchronous handle (granted, cancelled with
//   CancelSynchronousIo); on an overlapped handle (pending, granted,
//   cancelled with CancelIoEx, the handle closed); an overlapped read into
//   a locked range;
// - child: a child process with the handle inherited (reads, writes, unlock
//   and lock of the parent's range), a child that opens the file itself, a
//   child holding a lock that exits or is terminated, the parent's own lock
//   after it closes its handle while a child still holds the file object;
// - files: a locked file deleted, replaced by a rename, opened through a
//   hard link, a symbolic link and its full path.
// - added for run r2: zero-length locks of one owner against another's
//   ranges, ends past 2^64; the overlapped waiting lock's issuing thread
//   now stays alive until its case ends (r1's helper thread exited at once,
//   and Windows ended the pending request with it).
//
// No call blocks without a bound: a lock that may wait runs on a thread
// waited for with a timeout, a child is waited for with a timeout and then
// terminated. The program runs children of itself ("c <op> ..."), prints
// "m9 lock probe: done" and exits 0.

#include "k32.h"

typedef LONG(NTAPI *last_fn)(void);
typedef BOOL(WINAPI *csio_fn)(HANDLE);
typedef BOOL(WINAPI *hardlink_fn)(const WCHAR *, const WCHAR *, void *);
typedef BOOLEAN(WINAPI *symlink_fn)(const WCHAR *, const WCHAR *, DWORD);

static last_fn RtlGetLastNtStatus_;
static csio_fn CancelSynchronousIo_;
static hardlink_fn CreateHardLinkW_;
static symlink_fn CreateSymbolicLinkW_;

#define EX (LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY)
#define SH LOCKFILE_FAIL_IMMEDIATELY
#define SHARE_ALL (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)

static WCHAR exe[MAX_PATH];
static WCHAR cmd[1024];
static unsigned char buf[256];
static DWORD tag;

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

/// A call's outcome: its error (0 on success), and the NTSTATUS on failure.
static void rec(const char *what, BOOL ok) {
    DWORD e = ok ? 0 : GetLastError();
    out("observe ");
    out(what);
    out(" ");
    dec(e);
    if (!ok && RtlGetLastNtStatus_) {
        out(" st=");
        hex((unsigned long)RtlGetLastNtStatus_());
    }
    out("\n");
}

// ------------------------------------------------------------ helpers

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

/// A file of `n` bytes (byte i is i), made afresh.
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

static DWORD got;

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
    wnum(wput(ready_name, L"m9lockprobe-ready-"), t);
    wnum(wput(go_name, L"m9lockprobe-go-"), t);
}

#define CHILD_FILE L"lp-child.dat"

/// A child: `c <op> <handle> <offset> <length> <tag>`. Its exit code is the
/// operation's Win32 error (0 for success), or 1000 + a setup failure.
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
    case L'R': // open the file itself, then read
    case L'L': // open the file itself, then lock
    {
        HANDLE own = rw(CHILD_FILE);
        if (own == INVALID_HANDLE_VALUE)
            ExitProcess(1001);
        ok = op == L'R' ? rd(own, off, (DWORD)len) : lk(own, off, len, EX);
        break;
    }
    case L'h': // lock through the inherited handle, hold until told
    case L'k': // the same, until terminated
    case L'n': // hold the inherited handle only, no lock
    case L'O': // lock through its own open, hold until told
    {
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

static BOOL spawn(const char *op, HANDLE h, unsigned long long off, unsigned long long len) {
    WCHAR *d = wput(cmd, L"\"");
    d = wput(d, exe);
    d = wput(d, L"\" c ");
    *d++ = (WCHAR)op[0];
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

/// The exit code of a child that ends by itself (bounded): -1 if it could
/// not start, -2 if it had to be terminated.
static long long finish(void) {
    long long code;
    if (WaitForSingleObject(pi.hProcess, 15000) != WAIT_OBJECT_0) {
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

static long long run_child(const char *op, HANDLE h, unsigned long long off, unsigned long long len) {
    if (!spawn(op, h, off, len))
        return -1;
    return finish();
}

static HANDLE ready_ev, go_ev;

/// Start a holding child; 1 once it reports ready, 0 if it exited first
/// (its code is then observed), -1 if it could not start.
static int hold(const char *name, const char *op, HANDLE h, unsigned long long off, unsigned long long len) {
    tag++;
    event_names(tag);
    ready_ev = CreateEventW(0, TRUE, FALSE, ready_name);
    go_ev = CreateEventW(0, TRUE, FALSE, go_name);
    if (!spawn(op, h, off, len)) {
        observe(name, -1);
        return -1;
    }
    HANDLE both[2] = {ready_ev, pi.hProcess};
    DWORD w = WaitForMultipleObjects(2, both, FALSE, 15000);
    if (w == WAIT_OBJECT_0) {
        observe(name, 1);
        return 1;
    }
    observe(name, w == WAIT_OBJECT_0 + 1 ? 0 : -2);
    return 0;
}

static void release(const char *name) {
    SetEvent(go_ev);
    observe(name, finish());
    CloseHandle(ready_ev);
    CloseHandle(go_ev);
}

// ------------------------------------------------------------ threads

struct job {
    HANDLE h;
    unsigned long long off, len;
    DWORD flags;
    BOOL ok;
    DWORD err;
    LONG st;
};

static DWORD WINAPI lock_thread(void *p) {
    struct job *j = (struct job *)p;
    j->ok = lk(j->h, j->off, j->len, j->flags);
    j->err = j->ok ? 0 : GetLastError();
    j->st = RtlGetLastNtStatus_ ? RtlGetLastNtStatus_() : 0;
    return 0;
}

static void job_result(const char *what, struct job *j) {
    out("observe ");
    out(what);
    out(" ");
    dec(j->err);
    if (!j->ok) {
        out(" st=");
        hex((unsigned long)j->st);
    }
    out("\n");
}

// ------------------------------------------------------------ basic

static void basic(void) {
    const WCHAR *f = L"lp-basic.dat";
    make(f, 100);
    HANDLE h1 = rw(f), h2 = rw(f);
    HANDLE h3 = open_file(f, GENERIC_READ, FILE_ATTRIBUTE_NORMAL, FALSE);
    observe("basic-open", h1 != INVALID_HANDLE_VALUE && h2 != INVALID_HANDLE_VALUE && h3 != INVALID_HANDLE_VALUE);

    rec("ex-h1-10-10", lk(h1, 10, 10, EX));
    rec("sh-h2-15-5", lk(h2, 15, 5, SH));
    rec("ex-h2-15-5", lk(h2, 15, 5, EX));
    rec("lockfile-h2-15-1", LockFile(h2, 15, 0, 1, 0));
    rec("ex-h1-15-1-same-handle", lk(h1, 15, 1, EX));
    BOOL own_shared = lk(h1, 15, 1, SH);
    rec("sh-h1-15-1-over-own-exclusive", own_shared);
    if (own_shared)
        rec("unlock-h1-15-1-own-shared", ul(h1, 15, 1));
    rec("ex-h2-20-10-adjacent-above", lk(h2, 20, 10, EX));
    rec("ex-h2-0-10-adjacent-below", lk(h2, 0, 10, EX));

    // Reads and writes against h1's exclusive [10, 20).
    rec("read-h2-12-2", rd(h2, 12, 2));
    rec("write-h2-12-2", wr(h2, 12, 2));
    rec("read-h1-12-2-owner", rd(h1, 12, 2));
    rec("write-h1-12-2-owner", wr(h1, 12, 2));
    rec("read-h3-12-2-readonly-handle", rd(h3, 12, 2));
    rec("read-h1-5-10-owner-over-two-owners", rd(h1, 5, 10));
    observe("read-h1-5-10-got", got);
    BOOL ok = rd(h2, 25, 10);
    rec("read-h2-25-10-own-and-free", ok);
    observe("read-h2-25-10-got", got);
    ok = rd(h3, 8, 4);
    rec("read-h3-8-4-overlaps-start", ok);
    observe("read-h3-8-4-got", got);
    ok = rd(h3, 19, 4);
    rec("read-h3-19-4-overlaps-end", ok);
    observe("read-h3-19-4-got", got);
    rec("write-h3-30-1-readonly", wr(h3, 30, 1));
    rec("unlock-h2-0-10", ul(h2, 0, 10));
    rec("unlock-h2-20-10", ul(h2, 20, 10));

    // Shared locks: h1 [40, 50), h2 [45, 55).
    rec("sh-h1-40-10", lk(h1, 40, 10, SH));
    rec("sh-h2-45-10", lk(h2, 45, 10, SH));
    BOOL second = lk(h1, 42, 2, SH);
    rec("sh-h1-42-2-over-own-shared", second);
    rec("ex-h1-42-2-over-own-shared", lk(h1, 42, 2, EX));
    rec("ex-h2-46-2-over-shared", lk(h2, 46, 2, EX));
    rec("ex-h2-52-2-over-own-shared-only", lk(h2, 52, 2, EX));
    rec("read-h3-46-2-shared", rd(h3, 46, 2));
    rec("read-h1-41-2-own-shared", rd(h1, 41, 2));
    rec("write-h1-41-1-own-shared", wr(h1, 41, 1));
    rec("write-h2-41-1-other-shared", wr(h2, 41, 1));
    rec("write-h2-53-1-own-shared-only", wr(h2, 53, 1));

    // Unlock rules against h1's [10, 20).
    rec("unlock-h1-10-5-partial", ul(h1, 10, 5));
    rec("unlock-h1-12-4-inside", ul(h1, 12, 4));
    rec("ex-h2-12-1-after-inside-unlock", lk(h2, 12, 1, EX));
    rec("unlock-h1-10-30-wider", ul(h1, 10, 30));
    rec("unlock-h2-10-10-not-owner", ul(h2, 10, 10));
    rec("unlock-h1-10-10", ul(h1, 10, 10));
    rec("unlock-h1-10-10-again", ul(h1, 10, 10));
    rec("unlock-h1-70-5-never", ul(h1, 70, 5));
    rec("unlockfile-h1-70-5-never", UnlockFile(h1, 70, 0, 5, 0));
    rec("ex-h2-10-10-after-unlock", lk(h2, 10, 10, EX));
    rec("unlock-h2-10-10", ul(h2, 10, 10));

    // What one unlock leaves of two overlapping shared locks of one handle.
    rec("unlock-h1-40-10-first-of-two", ul(h1, 40, 10));
    rec("write-h3-41-1-after-first-unlock", wr(h3, 41, 1));
    rec("ex-h3-41-1-after-first-unlock", lk(h3, 41, 1, EX));
    ul(h3, 41, 1);
    rec("ex-h3-42-1-in-second", lk(h3, 42, 1, EX));
    if (second)
        rec("unlock-h1-42-2-second", ul(h1, 42, 2));
    rec("unlock-h2-45-10", ul(h2, 45, 10));

    // The same shared range twice through one handle.
    rec("sh-h1-60-5-first", lk(h1, 60, 5, SH));
    rec("sh-h1-60-5-second", lk(h1, 60, 5, SH));
    rec("unlock-h1-60-5-one", ul(h1, 60, 5));
    rec("ex-h2-61-1-after-one-unlock", lk(h2, 61, 1, EX));
    ul(h2, 61, 1);
    rec("unlock-h1-60-5-two", ul(h1, 60, 5));
    rec("unlock-h1-60-5-three", ul(h1, 60, 5));
    // The same exclusive range twice: refused above; the same shared range
    // after an exclusive one of another handle went.

    // Beyond the end of the file (100 bytes).
    rec("ex-h1-1000-10-beyond-eof", lk(h1, 1000, 10, EX));
    rec("ex-h2-1005-1-beyond-eof", lk(h2, 1005, 1, EX));
    ok = rd(h2, 1000, 4);
    rec("read-h2-1000-4-beyond-eof-locked", ok);
    observe("read-h2-1000-4-got", got);
    ok = rd(h2, 98, 4);
    rec("read-h2-98-4-short-no-lock", ok);
    observe("read-h2-98-4-got", got);
    rec("write-h2-1000-4-beyond-eof-locked", wr(h2, 1000, 4));
    rec("unlock-h1-1000-10", ul(h1, 1000, 10));

    // Zero length.
    rec("ex-h1-70-0-zero", lk(h1, 70, 0, EX));
    rec("ex-h2-70-0-zero-same-offset", lk(h2, 70, 0, EX));
    rec("ex-h1-70-0-zero-same-handle", lk(h1, 70, 0, EX));
    BOOL cover = lk(h2, 65, 10, EX);
    rec("ex-h2-65-10-over-zero", cover);
    rec("write-h2-70-1-over-own-and-zero", wr(h2, 70, 1));
    if (cover)
        ul(h2, 65, 10);
    rec("unlock-h1-70-0-zero", ul(h1, 70, 0));
    rec("unlock-h1-70-0-zero-again", ul(h1, 70, 0));
    rec("unlock-h1-70-0-zero-third", ul(h1, 70, 0));
    rec("unlock-h2-70-0-zero", ul(h2, 70, 0));
    rec("ex-h1-10-10-for-zero", lk(h1, 10, 10, EX));
    rec("ex-h2-15-0-zero-inside-exclusive", lk(h2, 15, 0, EX));
    rec("sh-h2-15-0-zero-inside-exclusive", lk(h2, 15, 0, SH));
    rec("ex-h2-10-0-zero-at-start", lk(h2, 10, 0, EX));
    rec("ex-h2-20-0-zero-at-end", lk(h2, 20, 0, EX));
    ok = rd(h2, 15, 0);
    rec("read-h2-15-0-zero-in-locked", ok);
    rec("write-h2-15-0-zero-in-locked", wr(h2, 15, 0));
    ul(h2, 15, 0);
    ul(h2, 15, 0);
    ul(h2, 10, 0);
    ul(h2, 20, 0);
    rec("unlock-h1-10-10-zero-done", ul(h1, 10, 10));

    // High offsets and lengths.
    rec("ex-h1-4g5-10", lk(h1, 0x100000005ull, 10, EX));
    rec("ex-h2-4g10-1", lk(h2, 0x10000000aull, 1, EX));
    rec("ex-h2-4g15-1-adjacent", lk(h2, 0x10000000full, 1, EX));
    ul(h2, 0x10000000full, 1);
    rec("unlock-h1-4g5-10", ul(h1, 0x100000005ull, 10));
    rec("ex-h1-7fff-1", lk(h1, 0x7fffffffffffffffull, 1, EX));
    rec("ex-h2-7fff-1", lk(h2, 0x7fffffffffffffffull, 1, EX));
    rec("ex-h1-8000-1", lk(h1, 0x8000000000000000ull, 1, EX));
    rec("ex-h2-8000-1", lk(h2, 0x8000000000000000ull, 1, EX));
    rec("ex-h2-8000-1-plus-1", lk(h2, 0x8000000000000001ull, 1, EX));
    rec("ex-h1-fff0-16-to-2^64", lk(h1, 0xfffffffffffffff0ull, 16, EX));
    rec("ex-h1-ffff-1", lk(h1, 0xffffffffffffffffull, 1, EX));
    rec("ex-h1-1-max-overflow", lk(h1, 1, 0xffffffffffffffffull, EX));
    rec("ex-h1-ffff-0-zero-at-top", lk(h1, 0xffffffffffffffffull, 0, EX));
    rec("unlock-h1-7fff-1", ul(h1, 0x7fffffffffffffffull, 1));
    rec("unlock-h1-8000-1", ul(h1, 0x8000000000000000ull, 1));
    rec("unlock-h2-8000-1-plus-1", ul(h2, 0x8000000000000001ull, 1));
    rec("unlock-h1-fff0-16", ul(h1, 0xfffffffffffffff0ull, 16));
    rec("unlock-h1-ffff-1", ul(h1, 0xffffffffffffffffull, 1));
    rec("unlock-h1-ffff-0", ul(h1, 0xffffffffffffffffull, 0));
    rec("ex-h2-0-max-whole-file", lk(h2, 0, 0xffffffffffffffffull, EX));
    rec("ex-h1-8000-1-vs-whole", lk(h1, 0x8000000000000000ull, 1, EX));
    rec("ex-h1-fffe-1-vs-whole", lk(h1, 0xfffffffffffffffeull, 1, EX));
    rec("ex-h1-ffff-1-vs-whole", lk(h1, 0xffffffffffffffffull, 1, EX));
    rec("read-h1-50-1-vs-whole", rd(h1, 50, 1));
    rec("unlock-h2-0-max", ul(h2, 0, 0xffffffffffffffffull));
    ul(h1, 0xffffffffffffffffull, 1);
    ul(h1, 0xfffffffffffffffeull, 1);
    ul(h1, 0x8000000000000000ull, 1);

    // Close releases; a duplicate in the same process.
    rec("ex-h1-80-5", lk(h1, 80, 5, EX));
    CloseHandle(h1);
    rec("ex-h2-80-5-after-close", lk(h2, 80, 5, EX));
    ul(h2, 80, 5);
    h1 = rw(f);
    HANDLE d = 0;
    lk(h1, 10, 10, EX);
    rec("duplicate", DuplicateHandle(GetCurrentProcess(), h1, GetCurrentProcess(), &d, 0, FALSE, DUPLICATE_SAME_ACCESS));
    rec("read-dup-12-2", rd(d, 12, 2));
    rec("write-dup-12-2", wr(d, 12, 2));
    rec("unlock-dup-10-10", ul(d, 10, 10));
    rec("ex-h2-10-10-after-dup-unlock", lk(h2, 10, 10, EX));
    ul(h2, 10, 10);
    rec("ex-dup-10-10", lk(d, 10, 10, EX));
    rec("unlock-h1-10-10-dup-lock", ul(h1, 10, 10));
    lk(h1, 10, 10, EX);
    CloseHandle(h1);
    rec("ex-h2-10-10-after-close-dup-open", lk(h2, 10, 10, EX));
    CloseHandle(d);
    rec("ex-h2-10-10-after-both-closed", lk(h2, 10, 10, EX));
    ul(h2, 10, 10);
    CloseHandle(h2);
    CloseHandle(h3);
}

// ------------------------------------------------------------ zero length and range ends (r2)

/// Added for run r2 (D288 rules 5 and 6): whose zero-length lock refuses a
/// range over it, the zero-length lock of one owner inside another's shared
/// range or its own exclusive one, and ends past 2^64.
static void zero_and_ends(void) {
    const WCHAR *f = L"lp-zero.dat";
    make(f, 100);
    HANDLE h1 = rw(f), h2 = rw(f);
    rec("z2-ex-h1-70-0", lk(h1, 70, 0, EX));
    rec("z2-ex-h2-65-10-over-other-zero", lk(h2, 65, 10, EX));
    rec("z2-sh-h2-65-10-over-other-zero", lk(h2, 65, 10, SH));
    ul(h2, 65, 10);
    ul(h2, 65, 10);
    ul(h1, 70, 0);
    rec("z2-ex-h2-80-0", lk(h2, 80, 0, EX));
    rec("z2-ex-h2-75-10-over-own-zero", lk(h2, 75, 10, EX));
    rec("z2-sh-h2-75-10-over-own-zero", lk(h2, 75, 10, SH));
    ul(h2, 75, 10);
    ul(h2, 75, 10);
    ul(h2, 80, 0);
    rec("z2-ex-h1-10-10", lk(h1, 10, 10, EX));
    rec("z2-sh-h1-15-0-inside-own-exclusive", lk(h1, 15, 0, SH));
    ul(h1, 15, 0);
    ul(h1, 10, 10);
    rec("z2-sh-h1-40-10", lk(h1, 40, 10, SH));
    rec("z2-ex-h2-45-0-inside-other-shared", lk(h2, 45, 0, EX));
    rec("z2-sh-h2-45-0-inside-other-shared", lk(h2, 45, 0, SH));
    rec("z2-ex-h1-45-0-inside-own-shared", lk(h1, 45, 0, EX));
    ul(h2, 45, 0);
    ul(h2, 45, 0);
    ul(h1, 45, 0);
    ul(h1, 40, 10);
    rec("z2-ex-h1-2-max-end-past-2^64", lk(h1, 2, 0xffffffffffffffffull, EX));
    rec("z2-ex-h1-max-2-end-past-2^64", lk(h1, 0xffffffffffffffffull, 2, EX));
    rec("z2-unlock-h1-2-max", ul(h1, 2, 0xffffffffffffffffull));
    rec("z2-ex-h1-max-1-free", lk(h1, 0xffffffffffffffffull, 1, EX));
    ul(h1, 0xffffffffffffffffull, 1);
    CloseHandle(h1);
    CloseHandle(h2);
}

// ------------------------------------------------------------ access

static void access_rules(void) {
    const WCHAR *f = L"lp-access.dat";
    make(f, 100);
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY | GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS, 0);
    observe("dir-open", dir != INVALID_HANDLE_VALUE);
    rec("dir-ex-0-1", lk(dir, 0, 1, EX));
    CloseHandle(dir);
    HANDLE a = open_file(f, FILE_READ_ATTRIBUTES, 0, FALSE);
    rec("attributes-ex-0-1", lk(a, 0, 1, EX));
    rec("attributes-sh-0-1", lk(a, 0, 1, SH));
    CloseHandle(a);
    HANDLE r = open_file(f, GENERIC_READ, 0, FALSE);
    rec("readonly-ex-0-1", lk(r, 0, 1, EX));
    rec("readonly-sh-2-1", lk(r, 2, 1, SH));
    CloseHandle(r);
    HANDLE w = open_file(f, GENERIC_WRITE, 0, FALSE);
    rec("writeonly-ex-0-1", lk(w, 0, 1, EX));
    CloseHandle(w);
    HANDLE ap = open_file(f, FILE_APPEND_DATA, 0, FALSE);
    rec("appendonly-ex-0-1", lk(ap, 0, 1, EX));
    CloseHandle(ap);
    HANDLE rd_only_data = open_file(f, FILE_READ_DATA, 0, FALSE);
    rec("readdata-ex-0-1", lk(rd_only_data, 0, 1, EX));
    CloseHandle(rd_only_data);
    HANDLE pr = 0, pw = 0;
    observe("pipe-create", CreatePipe(&pr, &pw, 0, 0));
    rec("pipe-read-end-ex-0-1", lk(pr, 0, 1, EX));
    rec("pipe-write-end-ex-0-1", lk(pw, 0, 1, EX));
    CloseHandle(pr);
    CloseHandle(pw);
    HANDLE h = rw(f);
    OVERLAPPED o;
    at(&o, 0);
    rec("reserved-1", LockFileEx(h, EX, 1, 1, 0, &o));
    rec("unlock-reserved-1", UnlockFileEx(h, 1, 1, 0, &o));
    rec("flags-only-exclusive-no-fail-flag-free", LockFileEx(h, LOCKFILE_EXCLUSIVE_LOCK, 0, 1, 0, &o));
    ul(h, 0, 1);
    rec("flags-unknown-0x100", LockFileEx(h, EX | 0x100, 0, 1, 0, &o));
    ul(h, 0, 1);
    CloseHandle(h);
}

// ------------------------------------------------------------ waiting locks

static void wait_sync(void) {
    const WCHAR *f = L"lp-wait.dat";
    make(f, 100);
    HANDLE h1 = rw(f), h2 = rw(f), h3 = rw(f);
    static struct job j;

    lk(h1, 10, 10, EX);
    zero(&j, sizeof j);
    j.h = h2, j.off = 12, j.len = 2, j.flags = LOCKFILE_EXCLUSIVE_LOCK;
    HANDLE t = CreateThread(0, 0, lock_thread, &j, 0, 0);
    observe("sync-wait-done-at-300ms", WaitForSingleObject(t, 300) == WAIT_OBJECT_0);
    rec("sync-wait-holder-unlock", ul(h1, 10, 10));
    observe("sync-wait-done-after-unlock", WaitForSingleObject(t, 5000) == WAIT_OBJECT_0);
    job_result("sync-wait-result", &j);
    CloseHandle(t);
    rec("sync-wait-ex-h3-12-2-taken", lk(h3, 12, 2, EX));
    rec("sync-wait-unlock-h2-12-2", ul(h2, 12, 2));

    // A waiting lock whose holder closes its handle.
    lk(h1, 30, 5, EX);
    zero(&j, sizeof j);
    j.h = h2, j.off = 30, j.len = 5, j.flags = 0;
    t = CreateThread(0, 0, lock_thread, &j, 0, 0);
    observe("sync-close-done-at-300ms", WaitForSingleObject(t, 300) == WAIT_OBJECT_0);
    CloseHandle(h1);
    observe("sync-close-done-after-close", WaitForSingleObject(t, 5000) == WAIT_OBJECT_0);
    job_result("sync-close-result", &j);
    CloseHandle(t);
    ul(h2, 30, 5);

    // A waiting lock cancelled with CancelSynchronousIo.
    h1 = rw(f);
    lk(h1, 50, 5, EX);
    zero(&j, sizeof j);
    j.h = h2, j.off = 50, j.len = 5, j.flags = LOCKFILE_EXCLUSIVE_LOCK;
    t = CreateThread(0, 0, lock_thread, &j, 0, 0);
    observe("sync-cancel-done-at-300ms", WaitForSingleObject(t, 300) == WAIT_OBJECT_0);
    if (CancelSynchronousIo_) {
        rec("sync-cancel-call", CancelSynchronousIo_(t));
    } else {
        observe("sync-cancel-call", -1);
    }
    BOOL done = WaitForSingleObject(t, 2000) == WAIT_OBJECT_0;
    observe("sync-cancel-done-after-cancel", done);
    ul(h1, 50, 5);
    if (!done)
        observe("sync-cancel-done-after-unlock", WaitForSingleObject(t, 5000) == WAIT_OBJECT_0);
    job_result("sync-cancel-result", &j);
    CloseHandle(t);
    rec("sync-cancel-ex-h3-50-5", lk(h3, 50, 5, EX));
    ul(h3, 50, 5);
    if (j.ok)
        ul(h2, 50, 5);
    CloseHandle(h1);
    CloseHandle(h2);
    CloseHandle(h3);
}

static BOOL ov_lock(HANDLE h, OVERLAPPED *o, HANDLE ev, unsigned long long off, unsigned long long len,
                    DWORD flags) {
    at(o, off);
    o->hEvent = ev;
    ResetEvent(ev);
    return LockFileEx(h, flags, 0, (DWORD)len, (DWORD)(len >> 32), o);
}

static void ov_result(const char *what, HANDLE h, OVERLAPPED *o) {
    DWORD n = 0;
    BOOL ok = GetOverlappedResult(h, o, &n, FALSE);
    rec(what, ok);
}

/// An overlapped LockFileEx that may wait, issued on a thread.
struct ovjob {
    HANDLE h, ev, back, stay;
    OVERLAPPED *o;
    unsigned long long off, len;
    BOOL ok, returned;
    DWORD err;
    LONG st;
};

/// Issue the lock, report that the call returned, then stay alive until the
/// case ends: Windows ends a pending lock request when the thread that
/// issued it exits (observed in r1), so the thread must outlive the request.
static DWORD WINAPI ov_thread(void *p) {
    struct ovjob *j = (struct ovjob *)p;
    j->ok = ov_lock(j->h, j->o, j->ev, j->off, j->len, LOCKFILE_EXCLUSIVE_LOCK);
    j->err = j->ok ? 0 : GetLastError();
    j->st = RtlGetLastNtStatus_ ? RtlGetLastNtStatus_() : 0;
    SetEvent(j->back);
    WaitForSingleObject(j->stay, 30000);
    return 0;
}

static HANDLE ov_issue(const char *returned, struct ovjob *j, HANDLE h, OVERLAPPED *o, HANDLE ev,
                       unsigned long long off, unsigned long long len) {
    zero(j, sizeof *j);
    j->h = h, j->o = o, j->ev = ev, j->off = off, j->len = len;
    j->back = CreateEventW(0, TRUE, FALSE, 0);
    j->stay = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, ov_thread, j, 0, 0);
    j->returned = WaitForSingleObject(j->back, 1000) == WAIT_OBJECT_0;
    observe(returned, j->returned);
    return t;
}

static void ov_call(const char *what, struct ovjob *j) {
    out("observe ");
    out(what);
    out(" ");
    dec(j->err);
    if (!j->ok) {
        out(" st=");
        hex((unsigned long)j->st);
    }
    out("\n");
}

/// At the end of a case: a call that had not returned after 1 s is waited
/// for once more (its holder has unlocked by now) and its outcome observed;
/// then the issuing thread may exit.
static void ov_join(const char *what, struct ovjob *j, HANDLE t) {
    if (!j->returned) {
        observe(what, WaitForSingleObject(j->back, 5000) == WAIT_OBJECT_0);
        out("observe ");
        out(what);
        out("-call ");
        dec(j->err);
        out("\n");
    }
    SetEvent(j->stay);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    CloseHandle(j->back);
    CloseHandle(j->stay);
}

static void wait_overlapped(void) {
    const WCHAR *f = L"lp-ov.dat";
    make(f, 100);
    HANDLE o1 = open_file(f, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED, FALSE);
    HANDLE o2 = open_file(f, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED, FALSE);
    HANDLE s3 = rw(f);
    HANDLE ev1 = CreateEventW(0, TRUE, FALSE, 0), ev2 = CreateEventW(0, TRUE, FALSE, 0);
    static OVERLAPPED a, b;

    BOOL ok = ov_lock(o1, &a, ev1, 10, 10, EX);
    rec("ov-ex-o1-10-10-free", ok);
    if (!ok && GetLastError() == ERROR_IO_PENDING) {
        observe("ov-free-signalled", WaitForSingleObject(ev1, 2000) == WAIT_OBJECT_0);
        ov_result("ov-free-result", o1, &a);
    }
    ok = ov_lock(o2, &b, ev2, 12, 2, EX);
    rec("ov-ex-o2-12-2-fail-immediately", ok);
    if (!ok && GetLastError() == ERROR_IO_PENDING) {
        observe("ov-fi-signalled", WaitForSingleObject(ev2, 2000) == WAIT_OBJECT_0);
        ov_result("ov-fi-result", o2, &b);
    }
    observe("ov-fi-internal", (long long)(LONG)b.Internal);

    // A waiting lock: pending, then granted when the holder unlocks. The
    // call runs on a thread, so a runtime that blocks in it cannot hang the
    // probe ("-returned" 0: still in the call after 1 s).
    static struct ovjob j;
    HANDLE t = ov_issue("ov-wait-returned", &j, o2, &b, ev2, 12, 2);
    BOOL pending = j.returned && !j.ok && j.err == ERROR_IO_PENDING;
    if (j.returned)
        ov_call("ov-ex-o2-12-2-wait", &j);
    observe("ov-wait-signalled-at-300ms", WaitForSingleObject(ev2, 300) == WAIT_OBJECT_0);
    rec("ov-wait-holder-unlock", ul(o1, 10, 10));
    if (pending) {
        observe("ov-wait-signalled-after-unlock", WaitForSingleObject(ev2, 5000) == WAIT_OBJECT_0);
        ov_result("ov-wait-result", o2, &b);
    }
    rec("ov-wait-ex-s3-12-2-taken", lk(s3, 12, 2, EX));
    rec("ov-wait-unlock-o2", ul(o2, 12, 2));
    ov_join("ov-wait-returned-after-unlock", &j, t);

    // A waiting lock cancelled with CancelIoEx.
    ov_lock(o1, &a, ev1, 30, 5, EX);
    WaitForSingleObject(ev1, 2000);
    t = ov_issue("ov-cancel-returned", &j, o2, &b, ev2, 30, 5);
    pending = j.returned && !j.ok && j.err == ERROR_IO_PENDING;
    if (j.returned)
        ov_call("ov-cancel-lock", &j);
    if (pending) {
        rec("ov-cancel-call", CancelIoEx(o2, &b));
        observe("ov-cancel-signalled", WaitForSingleObject(ev2, 5000) == WAIT_OBJECT_0);
        ov_result("ov-cancel-result", o2, &b);
    }
    rec("ov-cancel-holder-unlock", ul(o1, 30, 5));
    rec("ov-cancel-ex-s3-30-5-free", lk(s3, 30, 5, EX));
    ul(s3, 30, 5);
    rec("ov-cancel-unlock-o2-not-granted", ul(o2, 30, 5));
    ov_join("ov-cancel-returned-after-unlock", &j, t);

    // A waiting lock whose own handle closes.
    HANDLE o3 = open_file(f, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED, FALSE);
    ov_lock(o1, &a, ev1, 50, 5, EX);
    WaitForSingleObject(ev1, 2000);
    t = ov_issue("ov-close-returned", &j, o3, &b, ev2, 50, 5);
    pending = j.returned && !j.ok && j.err == ERROR_IO_PENDING;
    if (j.returned)
        ov_call("ov-close-lock", &j);
    if (pending) {
        CloseHandle(o3);
        observe("ov-close-signalled", WaitForSingleObject(ev2, 5000) == WAIT_OBJECT_0);
        out("observe ov-close-internal ");
        hex((unsigned long)b.Internal);
        out("\n");
    }
    ul(o1, 50, 5);
    ov_join("ov-close-returned-after-unlock", &j, t);
    if (!pending)
        CloseHandle(o3);

    // An overlapped read and write into another handle's locked range.
    ov_lock(o1, &a, ev1, 70, 5, EX);
    WaitForSingleObject(ev1, 2000);
    at(&b, 71);
    b.hEvent = ev2;
    DWORD n = 0;
    ok = ReadFile(o2, buf, 2, &n, &b);
    rec("ov-read-locked", ok);
    if (!ok && GetLastError() == ERROR_IO_PENDING) {
        WaitForSingleObject(ev2, 2000);
        ov_result("ov-read-locked-result", o2, &b);
    }
    at(&b, 71);
    b.hEvent = ev2;
    ok = WriteFile(o2, buf, 2, &n, &b);
    rec("ov-write-locked", ok);
    if (!ok && GetLastError() == ERROR_IO_PENDING) {
        WaitForSingleObject(ev2, 2000);
        ov_result("ov-write-locked-result", o2, &b);
    }
    ul(o1, 70, 5);
    CloseHandle(o1);
    CloseHandle(o2);
    CloseHandle(s3);
    CloseHandle(ev1);
    CloseHandle(ev2);
}

// ------------------------------------------------------------ child processes

static void children(void) {
    make(CHILD_FILE, 100);
    HANDLE hi = open_file(CHILD_FILE, GENERIC_READ | GENERIC_WRITE, FILE_ATTRIBUTE_NORMAL, TRUE);
    HANDLE hp = rw(CHILD_FILE);
    rec("child-parent-ex-10-10", lk(hi, 10, 10, EX));
    observe("child-read-inherited-12-2", run_child("r", hi, 12, 2));
    observe("child-write-inherited-12-2", run_child("w", hi, 12, 2));
    observe("child-read-inherited-30-2-free", run_child("r", hi, 30, 2));
    observe("child-unlock-inherited-10-10", run_child("u", hi, 10, 10));
    rec("child-parent-hp-ex-10-10-after-child-unlock", lk(hp, 10, 10, EX));
    observe("child-lock-inherited-12-2", run_child("l", hi, 12, 2));
    observe("child-lock-inherited-90-2-free", run_child("l", hi, 90, 2));
    rec("child-parent-hp-ex-90-2-after-child-exit", lk(hp, 90, 2, EX));
    ul(hp, 90, 2);
    observe("child-own-open-read-12-2", run_child("R", hi, 12, 2));
    observe("child-own-open-lock-12-2", run_child("L", hi, 12, 2));
    rec("child-parent-unlock-hi-10-10", ul(hi, 10, 10));

    // A child holds a lock through the inherited handle.
    if (hold("child-hold-ready", "h", hi, 30, 5) == 1) {
        rec("child-hold-parent-read-hi-31-1", rd(hi, 31, 1));
        rec("child-hold-parent-write-hi-31-1", wr(hi, 31, 1));
        rec("child-hold-parent-unlock-hi-30-5", ul(hi, 30, 5));
        BOOL got_hi = lk(hi, 30, 5, EX);
        rec("child-hold-parent-ex-hi-30-5", got_hi);
        if (got_hi)
            ul(hi, 30, 5);
        BOOL got_hp = lk(hp, 30, 5, EX);
        rec("child-hold-parent-ex-hp-30-5", got_hp);
        if (got_hp)
            ul(hp, 30, 5);
        release("child-hold-exit");
        rec("child-hold-parent-ex-hp-30-5-after-exit", lk(hp, 30, 5, EX));
        ul(hp, 30, 5);
    } else {
        release("child-hold-exit");
    }

    // A child holding a lock is terminated.
    if (hold("child-kill-ready", "k", hi, 40, 5) == 1) {
        BOOL before = lk(hp, 40, 5, EX);
        rec("child-kill-parent-ex-hp-40-5-before", before);
        if (before)
            ul(hp, 40, 5);
        rec("child-kill-terminate", TerminateProcess(pi.hProcess, 77));
        observe("child-kill-exit", finish());
        rec("child-kill-parent-ex-hp-40-5-after", lk(hp, 40, 5, EX));
        ul(hp, 40, 5);
    } else {
        observe("child-kill-exit", finish());
    }
    CloseHandle(ready_ev);
    CloseHandle(go_ev);

    // A child with its own open holds a lock, then exits.
    if (hold("child-own-ready", "O", hi, 60, 5) == 1) {
        BOOL during = lk(hp, 60, 5, EX);
        rec("child-own-parent-ex-hp-60-5", during);
        if (during)
            ul(hp, 60, 5);
        rec("child-own-parent-read-hi-61-1", rd(hi, 61, 1));
        release("child-own-exit");
        rec("child-own-parent-ex-hp-60-5-after-exit", lk(hp, 60, 5, EX));
        ul(hp, 60, 5);
    } else {
        release("child-own-exit");
    }

    // The parent's lock when it closes its handle while a child still holds
    // the file object.
    rec("child-close-parent-ex-hi-50-5", lk(hi, 50, 5, EX));
    if (hold("child-close-ready", "n", hi, 0, 0) == 1) {
        CloseHandle(hi);
        rec("child-close-parent-ex-hp-50-5-after-parent-close", lk(hp, 50, 5, EX));
        ul(hp, 50, 5);
        release("child-close-exit");
        rec("child-close-parent-ex-hp-50-5-after-child-exit", lk(hp, 50, 5, EX));
        ul(hp, 50, 5);
    } else {
        release("child-close-exit");
        CloseHandle(hi);
    }
    CloseHandle(hp);
}

// ------------------------------------------------------------ files

static void files(void) {
    // A locked file deleted.
    make(L"lp-del.dat", 100);
    HANDLE a1 = rw(L"lp-del.dat"), a2 = rw(L"lp-del.dat");
    rec("del-lock-a1-0-10", lk(a1, 0, 10, EX));
    rec("del-delete", DeleteFileW(L"lp-del.dat"));
    DWORD attr = GetFileAttributesW(L"lp-del.dat");
    rec("del-name-after", attr != INVALID_FILE_ATTRIBUTES);
    rec("del-a2-ex-0-10", lk(a2, 0, 10, EX));
    rec("del-a2-read-2-2", rd(a2, 2, 2));
    rec("del-a2-ex-20-5-free", lk(a2, 20, 5, EX));
    HANDLE n = CreateFileW(L"lp-del.dat", GENERIC_READ | GENERIC_WRITE, SHARE_ALL, 0, CREATE_NEW, 0, 0);
    rec("del-create-new", n != INVALID_HANDLE_VALUE);
    if (n != INVALID_HANDLE_VALUE) {
        rec("del-new-ex-0-10", lk(n, 0, 10, EX));
        CloseHandle(n);
    }
    CloseHandle(a1);
    rec("del-a2-ex-0-10-after-a1-close", lk(a2, 0, 10, EX));
    CloseHandle(a2);
    DeleteFileW(L"lp-del.dat");

    // A locked file replaced by a rename.
    make(L"lp-rep.dat", 100);
    make(L"lp-src.dat", 50);
    HANDLE b1 = rw(L"lp-rep.dat"), b2 = rw(L"lp-rep.dat");
    rec("rep-lock-b1-0-10", lk(b1, 0, 10, EX));
    rec("rep-move", MoveFileExW(L"lp-src.dat", L"lp-rep.dat", MOVEFILE_REPLACE_EXISTING));
    HANDLE b3 = rw(L"lp-rep.dat");
    observe("rep-open-new", b3 != INVALID_HANDLE_VALUE);
    rec("rep-new-ex-0-10", lk(b3, 0, 10, EX));
    rec("rep-old-b2-ex-0-10", lk(b2, 0, 10, EX));
    CloseHandle(b1);
    CloseHandle(b2);
    CloseHandle(b3);

    // Aliases: a hard link, a symbolic link, the full path.
    make(L"lp-link.dat", 100);
    HANDLE c1 = rw(L"lp-link.dat");
    rec("alias-lock-c1-0-10", lk(c1, 0, 10, EX));
    if (CreateHardLinkW_) {
        BOOL ok = CreateHardLinkW_(L"lp-link2.dat", L"lp-link.dat", 0);
        rec("alias-hardlink-create", ok);
        if (ok) {
            HANDLE c2 = rw(L"lp-link2.dat");
            rec("alias-hardlink-ex-0-10", lk(c2, 0, 10, EX));
            rec("alias-hardlink-read-2-2", rd(c2, 2, 2));
            CloseHandle(c2);
        }
    } else {
        observe("alias-hardlink-create", -1);
    }
    if (CreateSymbolicLinkW_) {
        BOOL ok = CreateSymbolicLinkW_(L"lp-sym.dat", L"lp-link.dat", 2) != 0;
        rec("alias-symlink-create", ok);
        if (ok) {
            HANDLE c3 = rw(L"lp-sym.dat");
            observe("alias-symlink-open", c3 != INVALID_HANDLE_VALUE);
            rec("alias-symlink-ex-0-10", lk(c3, 0, 10, EX));
            CloseHandle(c3);
        }
    } else {
        observe("alias-symlink-create", -1);
    }
    static WCHAR full[MAX_PATH + 8];
    WCHAR *d = wput(full, L"\\\\?\\");
    DWORD len = GetFullPathNameW(L"lp-link.dat", MAX_PATH, d, 0);
    observe("alias-fullpath", len > 0 && len < MAX_PATH);
    HANDLE c4 = rw(full);
    rec("alias-fullpath-ex-0-10", lk(c4, 0, 10, EX));
    CloseHandle(c4);
    CloseHandle(c1);
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    if (nt)
        RtlGetLastNtStatus_ = (last_fn)GetProcAddress(nt, "RtlGetLastNtStatus");
    if (k32) {
        CancelSynchronousIo_ = (csio_fn)GetProcAddress(k32, "CancelSynchronousIo");
        CreateHardLinkW_ = (hardlink_fn)GetProcAddress(k32, "CreateHardLinkW");
        CreateSymbolicLinkW_ = (symlink_fn)GetProcAddress(k32, "CreateSymbolicLinkW");
    }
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
    basic();
    zero_and_ends();
    access_rules();
    wait_sync();
    wait_overlapped();
    children();
    files();
    out("m9 lock probe: done\n");
    ExitProcess(0);
}
