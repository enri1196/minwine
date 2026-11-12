// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 11 (D260 to D263): overlapped file I/O through kernel32, checked
// by the program itself. Each family prints "<name>: ok" or "FAIL <name>
// <detail>"; what the documentation leaves open is printed as "observe
// <name> <value>" and never fails. The program prints "m9 uring: pass" (or
// "fail") and exits with the number of failures. Every byte is checked
// against a deterministic pattern, and the files are checked again through
// a second, synchronous handle and through a file-mapping view: an API's
// success alone proves nothing.
//
// Default mode (minwine and native Windows): every check accepts an
// immediate or a pending completion wherever Windows allows both.
// - read, partial, eof, zero: an overlapped read returns TRUE or FALSE with
//   ERROR_IO_PENDING; GetOverlappedResult(TRUE) gives the count, Internal
//   the status and InternalHigh the count (documented, OVERLAPPED); the end
//   of the file is ERROR_HANDLE_EOF from ReadFile or GetOverlappedResult
//   (documented, Testing for the End of a File); a read past the middle of
//   the last block returns what is left; zero bytes complete with 0.
// - write: overlapped writes at explicit offsets past the end, read back
//   through a synchronous handle and a mapping view.
// - events: the manual-reset event is signalled after completion; an event
//   whose low bit is set is still signalled (the low bit only suppresses a
//   completion packet, Task 12); with hEvent NULL GetOverlappedResult waits
//   on the file handle (documented).
// - reuse: one OVERLAPPED reused after each completion (documented valid).
// - incomplete: GetOverlappedResult(FALSE) right after the call gives
//   either the result or ERROR_IO_INCOMPLETE (documented).
// - ex: ReadFileEx/WriteFileEx run their routine on this thread only at an
//   alertable wait (documented), with the error, the count and the
//   OVERLAPPED; never in a non-alertable wait; a nonzero return from the
//   call (documented, and the last error is not promised to stay or clear);
//   at the end of the file ERROR_HANDLE_EOF, from the call or the routine.
// - cancel: CancelIoEx with nothing pending fails with ERROR_NOT_FOUND
//   (documented); a cancel of a request may lose the race: TRUE then
//   ERROR_OPERATION_ABORTED or the full result, or FALSE with ERROR_NOT_FOUND.
// - sync: an OVERLAPPED on a synchronous handle reads at its offset,
//   completes before the call returns, moves the file pointer (documented).
// - stress: 10,000 overlapped 64-byte writes at distinct offsets with 64 in
//   flight, then 10,000 overlapped reads, every byte checked, then the whole
//   file through a mapping view.
//
// --held (minwine only, MINWINE_IO_URING_HOLD_MS set, D262): every
// asynchronous request of nonzero length stays pending for the hold, so the
// pending-only behaviour is checked without timing luck: ERROR_IO_PENDING,
// Internal STATUS_PENDING, ERROR_IO_INCOMPLETE, WAIT_TIMEOUT and
// WAIT_IO_COMPLETION from GetOverlappedResultEx, the event and the file
// handle unsignalled until completion; no write reaches ReadFile's or
// WriteFile's frame after it returned (a pattern over that stack range
// survives the completion; D256's inherited kernelbase item); CancelIoEx by
// OVERLAPPED and for the whole file, CancelIo only from the issuing thread
// (D261), cancelled ReadFileEx routines; the last close cancels (D255);
// a freed buffer or OVERLAPPED faults only the publication (D255); a
// request outlives the thread that issued it, whose ReadFileEx routine is
// lost (D258); a reused pending OVERLAPPED; a zero-length read pends like any
// read, and a zero-length write completes at once (D264); 512 requests with
// every other one cancelled.
//
// --disabled (minwine only, MINWINE_IO_URING=off, D257): an overlapped read
// or write, a zero-length read and ReadFileEx fail with ERROR_NOT_SUPPORTED
// before anything happens; a zero-length write and synchronous handles still
// work (D264).

#include "k32.h"

#define LIMIT 5000
#define SIZE 65536
#define STRESS 10000
#define SLOTS 64
#define STATUS_PENDING_ 0x103
#define STATUS_END_OF_FILE_ 0xC0000011
#define STATUS_CANCELLED_ 0xC0000120
#define STATUS_ACCESS_VIOLATION_ 0xC0000005

static int failures;

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void report(const char *what, int bad) {
    if (!bad) {
        out(what);
        out(": ok\n");
    }
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

static void zero(void *p, SIZE_T n) {
    volatile unsigned char *b = (volatile unsigned char *)p;
    for (SIZE_T i = 0; i < n; i++)
        b[i] = 0;
}

static void fill(void *p, SIZE_T n, unsigned char v) {
    volatile unsigned char *b = (volatile unsigned char *)p;
    for (SIZE_T i = 0; i < n; i++)
        b[i] = v;
}

static unsigned char pat(unsigned long long at) {
    return (unsigned char)(at * 131u + (at >> 8) * 7u + 13u);
}

static unsigned char pat2(unsigned long long at) {
    return (unsigned char)(at * 17u + 101u);
}

/// Does `p[0..n)` hold the pattern of file offset `at`?
static int is_pat(const unsigned char *p, SIZE_T n, unsigned long long at) {
    for (SIZE_T i = 0; i < n; i++)
        if (p[i] != pat(at + i))
            return 0;
    return 1;
}

static int is_pat2(const unsigned char *p, SIZE_T n, unsigned long long at) {
    for (SIZE_T i = 0; i < n; i++)
        if (p[i] != pat2(at + i))
            return 0;
    return 1;
}

static int all(const unsigned char *p, SIZE_T n, unsigned char v) {
    for (SIZE_T i = 0; i < n; i++)
        if (p[i] != v)
            return 0;
    return 1;
}

static unsigned char *big(SIZE_T n) {
    return (unsigned char *)VirtualAlloc(0, n, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
}

static void ov_at(OVERLAPPED *ov, unsigned long long at, HANDLE ev) {
    zero(ov, sizeof *ov);
    ov->Offset = (DWORD)at;
    ov->OffsetHigh = (DWORD)(at >> 32);
    ov->hEvent = ev;
}

static HANDLE event(void) {
    return CreateEventW(0, TRUE, FALSE, 0);
}

static int signalled(HANDLE h) {
    return WaitForSingleObject(h, 0) == WAIT_OBJECT_0;
}

static LONG_PTR internal(OVERLAPPED *ov) {
    return *(volatile ULONG_PTR *)&ov->Internal;
}

static const WCHAR NAME[] = L"m9_uring.bin";
static const WCHAR NAME_W[] = L"m9_uring_w.bin";
static const WCHAR NAME_S[] = L"m9_uring_s.bin";

/// Make `name` hold `n` bytes of the pattern, through a synchronous handle.
static int make_file(const WCHAR *name, DWORD n) {
    HANDLE h = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_NORMAL, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    unsigned char *b = big(n ? n : 1);
    for (DWORD i = 0; i < n; i++)
        b[i] = pat(i);
    DWORD w = 0;
    BOOL ok = n == 0 || (WriteFile(h, b, n, &w, 0) && w == n);
    VirtualFree(b, 0, MEM_RELEASE);
    CloseHandle(h);
    return ok;
}

static HANDLE open_async(const WCHAR *name, DWORD access) {
    return CreateFileW(name, access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING,
                       FILE_FLAG_OVERLAPPED, 0);
}

/// Issue an overlapped read; 1 if it completed at once, 0 if pending, -1
/// on a failure (its error in *err).
static int issue_read(HANDLE h, void *buf, DWORD n, OVERLAPPED *ov, DWORD *err) {
    DWORD got = 0xFFFFFFFF;
    if (ReadFile(h, buf, n, &got, ov))
        return 1;
    *err = GetLastError();
    return *err == ERROR_IO_PENDING ? 0 : -1;
}

static int issue_write(HANDLE h, const void *buf, DWORD n, OVERLAPPED *ov, DWORD *err) {
    DWORD got = 0xFFFFFFFF;
    if (WriteFile(h, buf, n, &got, ov))
        return 1;
    *err = GetLastError();
    return *err == ERROR_IO_PENDING ? 0 : -1;
}

/// The independent check: the whole file through a second, synchronous
/// handle and through a mapping view, against `expect(offset)`.
static int check_file(const WCHAR *name, DWORD n, unsigned char (*expect)(unsigned long long), const char *what) {
    int bad = 0;
    HANDLE h = CreateFileW(name, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                           OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
    if (h == INVALID_HANDLE_VALUE)
        return fail(what, GetLastError()), 1;
    LARGE_INTEGER size;
    if (!GetFileSizeEx(h, &size) || size.QuadPart != n)
        bad++, fail(what, size.QuadPart);
    unsigned char *b = big(n);
    DWORD got = 0;
    if (!ReadFile(h, b, n, &got, 0) || got != n)
        bad++, fail(what, got);
    for (DWORD i = 0; i < n && !bad; i++)
        if (b[i] != expect(i))
            bad++, fail(what, i);
    VirtualFree(b, 0, MEM_RELEASE);
    HANDLE m = CreateFileMappingW(h, 0, PAGE_READONLY, 0, 0, 0);
    const unsigned char *v = m ? (const unsigned char *)MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0) : 0;
    if (!v)
        bad++, fail(what, GetLastError());
    for (DWORD i = 0; v && i < n; i++)
        if (v[i] != expect(i)) {
            bad++, fail(what, -(long long)i);
            break;
        }
    if (v)
        UnmapViewOfFile(v);
    if (m)
        CloseHandle(m);
    CloseHandle(h);
    return bad;
}

// ---- read, partial, eof, zero ----

static void reads(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    if (h == INVALID_HANDLE_VALUE)
        return (void)fail("read open", GetLastError());
    HANDLE ev = event();
    unsigned char *b = big(SIZE);
    OVERLAPPED ov;
    DWORD err = 0, n = 0;
    int pended = 0;

    // A whole block in the middle.
    fill(b, 8192, 0xEE);
    ov_at(&ov, 1000, ev);
    int r = issue_read(h, b, 4096, &ov, &err);
    if (r < 0)
        bad++, fail("read issue", err);
    pended += r == 0;
    if (!GetOverlappedResult(h, &ov, &n, TRUE) || n != 4096)
        bad++, fail("read result", n);
    if (internal(&ov) != 0 || ov.InternalHigh != 4096)
        bad++, fail("read internal", internal(&ov));
    if (!is_pat(b, 4096, 1000) || !all(b + 4096, 4096, 0xEE))
        bad++, fail("read bytes", 0);
    if (!signalled(ev))
        bad++, fail("read event", 0);

    // Past the middle of the last block: what is left.
    fill(b, 256, 0xEE);
    ov_at(&ov, SIZE - 100, ev);
    r = issue_read(h, b, 4096, &ov, &err);
    if (r < 0)
        bad++, fail("partial issue", err);
    pended += r == 0;
    if (!GetOverlappedResult(h, &ov, &n, TRUE) || n != 100 || !is_pat(b, 100, SIZE - 100) || !all(b + 100, 156, 0xEE))
        bad++, fail("partial", n);

    // At and past the end: ERROR_HANDLE_EOF from the call or from the result.
    for (int k = 0; k < 2; k++) {
        ov_at(&ov, SIZE + 10 * k, ev);
        r = issue_read(h, b, 16, &ov, &err);
        if (r == 1)
            bad++, fail("eof read succeeded", k);
        else if (r < 0 && err != ERROR_HANDLE_EOF)
            bad++, fail("eof call error", err);
        else if (r == 0) {
            pended++;
            n = 77;
            if (GetOverlappedResult(h, &ov, &n, TRUE) || GetLastError() != ERROR_HANDLE_EOF)
                bad++, fail("eof result", GetLastError());
            if ((DWORD)internal(&ov) != STATUS_END_OF_FILE_)
                bad++, fail("eof internal", internal(&ov));
        }
    }

    // Zero bytes.
    ov_at(&ov, 5, ev);
    r = issue_read(h, b, 0, &ov, &err);
    observe("zero-read-pended", r == 0);
    if (r < 0)
        bad++, fail("zero issue", err);
    n = 77;
    if (!GetOverlappedResult(h, &ov, &n, TRUE) || n != 0)
        bad++, fail("zero result", n);
    observe("reads-pended", pended);

    VirtualFree(b, 0, MEM_RELEASE);
    CloseHandle(ev);
    CloseHandle(h);
    report("reads", bad);
}

// ---- write ----

static void writes(void) {
    int bad = 0;
    if (!make_file(NAME_W, 0))
        return (void)fail("write create", GetLastError());
    HANDLE h = open_async(NAME_W, GENERIC_READ | GENERIC_WRITE);
    if (h == INVALID_HANDLE_VALUE)
        return (void)fail("write open", GetLastError());
    unsigned char *b = big(SIZE);
    for (DWORD i = 0; i < SIZE; i++)
        b[i] = pat2(i);
    // Four writes, last block first, each at its own offset.
    HANDLE ev[4];
    OVERLAPPED ov[4];
    for (int k = 3; k >= 0; k--) {
        ev[k] = event();
        ov_at(&ov[k], (unsigned long long)k * (SIZE / 4), ev[k]);
        DWORD err = 0;
        if (issue_write(h, b + k * (SIZE / 4), SIZE / 4, &ov[k], &err) < 0)
            bad++, fail("write issue", err);
    }
    for (int k = 0; k < 4; k++) {
        DWORD n = 0;
        if (!GetOverlappedResult(h, &ov[k], &n, TRUE) || n != SIZE / 4)
            bad++, fail("write result", n);
        if (internal(&ov[k]) != 0 || ov[k].InternalHigh != SIZE / 4)
            bad++, fail("write internal", k);
        CloseHandle(ev[k]);
    }
    // Zero bytes.
    HANDLE e = event();
    OVERLAPPED z;
    ov_at(&z, 3, e);
    DWORD err = 0, n = 77;
    int r = issue_write(h, b, 0, &z, &err);
    observe("zero-write-pended", r == 0);
    if (r < 0 || !GetOverlappedResult(h, &z, &n, TRUE) || n != 0)
        bad++, fail("zero write", n);
    CloseHandle(e);
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    bad += check_file(NAME_W, SIZE, pat2, "write independent");
    report("writes", bad);
}

// ---- events ----

static void events(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    unsigned char *b = big(4096);
    HANDLE ev = event();
    OVERLAPPED ov;
    DWORD err = 0, n = 0;
    // The low bit set: the event is still the one signalled.
    fill(b, 64, 0xEE);
    ov_at(&ov, 64, (HANDLE)((ULONG_PTR)ev | 1));
    if (issue_read(h, b, 32, &ov, &err) < 0)
        bad++, fail("lowbit issue", err);
    if (WaitForSingleObject(ev, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("lowbit event", 0);
    if (!GetOverlappedResult(h, &ov, &n, TRUE) || n != 32 || !is_pat(b, 32, 64))
        bad++, fail("lowbit result", n);
    // hEvent NULL: GetOverlappedResult waits on the file handle.
    fill(b, 64, 0xEE);
    ov_at(&ov, 128, 0);
    if (issue_read(h, b, 48, &ov, &err) < 0)
        bad++, fail("nullevent issue", err);
    if (!GetOverlappedResult(h, &ov, &n, TRUE) || n != 48 || !is_pat(b, 48, 128))
        bad++, fail("nullevent result", n);
    if (!signalled(h))
        bad++, fail("nullevent handle", 0);
    // Reuse after completion: each call starts the request again.
    for (int k = 0; k < 3; k++) {
        fill(b, 64, 0xEE);
        ov_at(&ov, 200 + 10 * k, ev);
        if (issue_read(h, b, 20, &ov, &err) < 0)
            bad++, fail("reuse issue", err);
        if (!GetOverlappedResult(h, &ov, &n, TRUE) || n != 20 || !is_pat(b, 20, 200 + 10 * k))
            bad++, fail("reuse", k);
    }
    // GetOverlappedResult(FALSE) at once: the result or ERROR_IO_INCOMPLETE.
    ov_at(&ov, 300, ev);
    if (issue_read(h, b, 10, &ov, &err) < 0)
        bad++, fail("incomplete issue", err);
    if (!GetOverlappedResult(h, &ov, &n, FALSE) && GetLastError() != ERROR_IO_INCOMPLETE)
        bad++, fail("incomplete", GetLastError());
    if (!GetOverlappedResult(h, &ov, &n, TRUE) || n != 10 || !is_pat(b, 10, 300))
        bad++, fail("incomplete then wait", n);
    CloseHandle(ev);
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    report("events", bad);
}

// ---- ex ----

static volatile LONG routine_runs;
static volatile DWORD routine_error, routine_count, routine_tid;
static volatile OVERLAPPED *routine_ov;

static VOID CALLBACK routine(DWORD error, DWORD count, LPOVERLAPPED ov) {
    routine_error = error;
    routine_count = count;
    routine_ov = ov;
    routine_tid = GetCurrentThreadId();
    InterlockedIncrement(&routine_runs);
}

static void routine_reset(void) {
    routine_runs = 0;
    routine_error = routine_count = routine_tid = 0xFFFFFFFF;
    routine_ov = 0;
}

static void ex(void) {
    int bad = 0;
    HANDLE h = open_async(NAME_W, GENERIC_READ | GENERIC_WRITE);
    unsigned char *b = big(4096);
    OVERLAPPED ov;
    routine_reset();
    fill(b, 128, 0xEE);
    ov_at(&ov, 512, (HANDLE)0x1234); // hEvent is the application's
    SetLastError(1234);
    // Only the return value is checked: a success does not promise that the
    // last error is cleared (the native run kept the 1234 set above).
    if (!ReadFileEx(h, b, 64, &ov, routine))
        bad++, fail("readex call", GetLastError());
    Sleep(50);
    if (routine_runs != 0)
        bad++, fail("readex ran without an alertable wait", routine_runs);
    if (SleepEx(LIMIT, TRUE) != WAIT_IO_COMPLETION)
        bad++, fail("readex alertable", 0);
    if (routine_runs != 1 || routine_error != 0 || routine_count != 64 || routine_ov != &ov ||
        routine_tid != GetCurrentThreadId())
        bad++, fail("readex routine", routine_runs);
    if (!is_pat2(b, 64, 512) || !all(b + 64, 64, 0xEE))
        bad++, fail("readex bytes", 0);
    // WriteFileEx, then an independent read.
    routine_reset();
    for (int i = 0; i < 32; i++)
        b[i] = pat2(i + 4000);
    ov_at(&ov, 4000, 0);
    if (!WriteFileEx(h, b, 32, &ov, routine))
        bad++, fail("writeex call", GetLastError());
    if (SleepEx(LIMIT, TRUE) != WAIT_IO_COMPLETION || routine_runs != 1 || routine_count != 32 || routine_error)
        bad++, fail("writeex routine", routine_runs);
    // At the end: from the call, or the routine.
    routine_reset();
    ov_at(&ov, SIZE + 1, 0);
    if (ReadFileEx(h, b, 16, &ov, routine)) {
        if (SleepEx(LIMIT, TRUE) != WAIT_IO_COMPLETION || routine_error != ERROR_HANDLE_EOF || routine_count != 0)
            bad++, fail("readex eof routine", routine_error);
    } else {
        if (GetLastError() != ERROR_HANDLE_EOF)
            bad++, fail("readex eof call", GetLastError());
        if (SleepEx(0, TRUE) == WAIT_IO_COMPLETION)
            bad++, fail("readex eof ran a routine", 0);
    }
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    bad += check_file(NAME_W, SIZE, pat2, "writeex independent");
    report("ex", bad);
}

// ---- cancel ----

static void cancel(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    unsigned char *b = big(4096);
    HANDLE ev = event();
    OVERLAPPED ov;
    DWORD err = 0, n = 0;
    if (CancelIoEx(h, 0) || GetLastError() != ERROR_NOT_FOUND)
        bad++, fail("cancel nothing pending", GetLastError());
    ov_at(&ov, 0, 0);
    if (CancelIoEx(h, &ov) || GetLastError() != ERROR_NOT_FOUND)
        bad++, fail("cancel unknown overlapped", GetLastError());
    // A cancel may lose: either outcome, never a mix.
    for (int k = 0; k < 20; k++) {
        fill(b, 64, 0xEE);
        ov_at(&ov, 64 * k, ev);
        if (issue_read(h, b, 64, &ov, &err) < 0)
            bad++, fail("cancel issue", err);
        BOOL c = CancelIoEx(h, &ov);
        if (!c && GetLastError() != ERROR_NOT_FOUND)
            bad++, fail("cancel error", GetLastError());
        BOOL ok = GetOverlappedResult(h, &ov, &n, TRUE);
        if (ok ? (n != 64 || !is_pat(b, 64, 64 * k)) : GetLastError() != ERROR_OPERATION_ABORTED)
            bad++, fail("cancel outcome", k);
        if (!ok && (DWORD)internal(&ov) != STATUS_CANCELLED_)
            bad++, fail("cancel internal", internal(&ov));
    }
    observe("cancelio-idle", CancelIo(h) ? 0 : (long long)GetLastError() + 1);
    HANDLE s = CreateFileW(NAME, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    observe("cancelio-synchronous", CancelIo(s) ? 0 : (long long)GetLastError() + 1);
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    report("cancel", bad);
}

// ---- sync ----

static void sync_handle(void) {
    int bad = 0;
    HANDLE h = CreateFileW(NAME, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    unsigned char *b = big(4096);
    HANDLE ev = event();
    OVERLAPPED ov;
    DWORD n = 0;
    fill(b, 128, 0xEE);
    ov_at(&ov, 2000, ev);
    if (!ReadFile(h, b, 100, &n, &ov) || n != 100 || !is_pat(b, 100, 2000) || !all(b + 100, 28, 0xEE))
        bad++, fail("sync read", n);
    if (internal(&ov) != 0 || ov.InternalHigh != 100 || !signalled(ev))
        bad++, fail("sync internal", internal(&ov));
    if (SetFilePointer(h, 0, 0, FILE_CURRENT) != 2100)
        bad++, fail("sync file pointer", SetFilePointer(h, 0, 0, FILE_CURRENT));
    observe("sync-offset-after", ov.Offset);
    n = 7;
    if (!GetOverlappedResult(h, &ov, &n, FALSE) || n != 100)
        bad++, fail("sync result", n);
    // At the end with an OVERLAPPED: ERROR_HANDLE_EOF.
    ov_at(&ov, SIZE, ev);
    if (ReadFile(h, b, 10, &n, &ov) || GetLastError() != ERROR_HANDLE_EOF)
        bad++, fail("sync eof", GetLastError());
    // Without one: TRUE with nothing (documented).
    SetFilePointer(h, 0, 0, FILE_END);
    n = 7;
    if (!ReadFile(h, b, 10, &n, 0) || n != 0)
        bad++, fail("sync eof plain", n);
    CloseHandle(ev);
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    report("sync", bad);
}

// ---- stress ----

static void stress(void) {
    int bad = 0;
    if (!make_file(NAME_S, 0))
        return (void)fail("stress create", GetLastError());
    HANDLE h = open_async(NAME_S, GENERIC_READ | GENERIC_WRITE);
    unsigned char *src = big(STRESS * 64);
    unsigned char *dst = big(STRESS * 64);
    for (DWORD i = 0; i < STRESS * 64; i++)
        src[i] = pat2(i), dst[i] = 0xEE;
    static OVERLAPPED ov[SLOTS];
    static HANDLE ev[SLOTS];
    static int busy[SLOTS];
    for (int s = 0; s < SLOTS; s++)
        ev[s] = event(), busy[s] = 0;
    int pended = 0;
    for (int pass = 0; pass < 2 && !bad; pass++) {
        for (DWORD i = 0; i < STRESS + SLOTS && !bad; i++) {
            int s = i % SLOTS;
            if (busy[s]) {
                DWORD n = 0;
                DWORD at = (i - SLOTS) * 64;
                if (!GetOverlappedResult(h, &ov[s], &n, TRUE) || n != 64)
                    bad++, fail(pass ? "stress read" : "stress write", (long long)i);
                if (pass && !is_pat2(dst + at, 64, at))
                    bad++, fail("stress read bytes", (long long)i);
                busy[s] = 0;
            }
            if (i >= STRESS)
                continue;
            ov_at(&ov[s], (unsigned long long)i * 64, ev[s]);
            DWORD err = 0;
            int r = pass ? issue_read(h, dst + i * 64, 64, &ov[s], &err) : issue_write(h, src + i * 64, 64, &ov[s], &err);
            if (r < 0)
                bad++, fail("stress issue", err);
            pended += r == 0;
            busy[s] = 1;
        }
    }
    observe("stress-pended", pended);
    for (int s = 0; s < SLOTS; s++)
        CloseHandle(ev[s]);
    CloseHandle(h);
    VirtualFree(src, 0, MEM_RELEASE);
    VirtualFree(dst, 0, MEM_RELEASE);
    if (!bad)
        bad += check_file(NAME_S, STRESS * 64, pat2, "stress independent");
    report("stress", bad);
}

// ---- observations of what the documentation leaves open ----

static void open_questions(void) {
    HANDLE h = open_async(NAME, GENERIC_READ | SYNCHRONIZE);
    observe("fresh-handle-signalled", signalled(h));
    unsigned char b[16];
    DWORD n = 0;
    BOOL ok = ReadFile(h, b, 16, &n, 0);
    observe("null-overlapped-on-async", ok ? 0 : (long long)GetLastError() + 1);
    CloseHandle(h);
}

// ==== --held: forced pending (minwine, D262) ====

static HANDLE held_h;
static unsigned char *held_b;

/// Issue a read and return; the request must outlive this frame.
__attribute__((noinline)) static int issue_and_return(int write, OVERLAPPED *ov, unsigned char *buf, DWORD n) {
    DWORD err = 0;
    return write ? issue_write(held_h, buf, n, ov, &err) : issue_read(held_h, buf, n, ov, &err);
}

/// Cover the stack below the caller's frame (where ReadFile's frame was)
/// with a pattern, wait for `ev` inside it, and check the pattern.
__attribute__((noinline)) static int guard_while_waiting(HANDLE ev, int alertable) {
    volatile unsigned char cover[1536];
    for (int i = 0; i < (int)sizeof cover; i++)
        cover[i] = (unsigned char)(0x5A ^ i);
    DWORD w = alertable ? SleepEx(LIMIT, TRUE) : WaitForSingleObject(ev, LIMIT);
    int broken = 0;
    for (int i = 0; i < (int)sizeof cover; i++)
        broken += cover[i] != (unsigned char)(0x5A ^ i);
    if (w != (alertable ? WAIT_IO_COMPLETION : WAIT_OBJECT_0))
        return -1;
    return broken;
}

static void held_pending(void) {
    int bad = 0;
    HANDLE ev = event();
    OVERLAPPED ov;
    DWORD n = 0;
    fill(held_b, 64, 0xEE);
    ov_at(&ov, 3000, ev);
    SetEvent(ev);
    if (issue_and_return(0, &ov, held_b, 40) != 0)
        bad++, fail("held not pending", GetLastError());
    if ((DWORD)internal(&ov) != STATUS_PENDING_ || HasOverlappedIoCompleted(&ov))
        bad++, fail("held internal", internal(&ov));
    if (signalled(ev))
        bad++, fail("held event not reset", 0);
    if (signalled(held_h))
        bad++, fail("held handle signalled", 0);
    if (GetOverlappedResult(held_h, &ov, &n, FALSE) || GetLastError() != ERROR_IO_INCOMPLETE)
        bad++, fail("held incomplete", GetLastError());
    if (GetOverlappedResultEx(held_h, &ov, &n, 0, FALSE) || GetLastError() != ERROR_IO_INCOMPLETE)
        bad++, fail("held ex zero", GetLastError());
    if (GetOverlappedResultEx(held_h, &ov, &n, 10, FALSE) || GetLastError() != WAIT_TIMEOUT)
        bad++, fail("held ex timeout", GetLastError());
    if (!all(held_b, 64, 0xEE))
        bad++, fail("held buffer early", 0);
    if (!GetOverlappedResult(held_h, &ov, &n, TRUE) || n != 40 || !is_pat(held_b, 40, 3000))
        bad++, fail("held result", n);
    if (!signalled(ev) || !signalled(held_h))
        bad++, fail("held signalled after", 0);
    CloseHandle(ev);
    report("held-pending", bad);
}

static void CALLBACK user_apc(ULONG_PTR p) {
    *(volatile LONG *)p += 1;
}

static void held_alertable(void) {
    int bad = 0;
    HANDLE ev = event();
    OVERLAPPED ov;
    DWORD n = 0;
    volatile LONG ran = 0;
    ov_at(&ov, 10, ev);
    if (issue_and_return(0, &ov, held_b, 8) != 0)
        bad++, fail("alertable not pending", GetLastError());
    QueueUserAPC(user_apc, GetCurrentThread(), (ULONG_PTR)&ran);
    if (GetOverlappedResultEx(held_h, &ov, &n, LIMIT, TRUE) || GetLastError() != WAIT_IO_COMPLETION || ran != 1)
        bad++, fail("alertable", GetLastError());
    if (!GetOverlappedResultEx(held_h, &ov, &n, LIMIT, TRUE) || n != 8 || !is_pat(held_b, 8, 10))
        bad++, fail("alertable then result", n);
    CloseHandle(ev);
    report("held-alertable", bad);
}

static void held_frame(void) {
    int bad = 0;
    for (int write = 0; write < 2; write++) {
        HANDLE ev = event();
        OVERLAPPED ov;
        DWORD n = 0;
        fill(held_b, 256, 0xEE);
        if (write)
            for (int i = 0; i < 200; i++)
                held_b[i] = pat(5000 + i);
        ov_at(&ov, 5000, ev);
        if (issue_and_return(write, &ov, held_b, 200) != 0)
            bad++, fail("frame not pending", write);
        int broken = guard_while_waiting(ev, 0);
        if (broken != 0)
            bad++, fail("frame written after return", broken);
        if (!GetOverlappedResult(held_h, &ov, &n, FALSE) || n != 200 || !is_pat(held_b, 200, 5000))
            bad++, fail("frame result", n);
        CloseHandle(ev);
    }
    // ReadFileEx: the routine runs over the guarded frame's callee.
    routine_reset();
    OVERLAPPED ov;
    ov_at(&ov, 6000, 0);
    fill(held_b, 64, 0xEE);
    if (!ReadFileEx(held_h, held_b, 50, &ov, routine))
        bad++, fail("frame readex", GetLastError());
    int broken = guard_while_waiting(0, 1);
    if (broken != 0 || routine_runs != 1 || routine_count != 50 || !is_pat(held_b, 50, 6000))
        bad++, fail("frame readex after", broken);
    report("held-frame", bad);
}

static DWORD WINAPI cancel_io_thread(LPVOID h) {
    return CancelIo((HANDLE)h) ? 0 : GetLastError() + 1;
}

static void held_cancel(void) {
    int bad = 0;
    HANDLE ev[3];
    OVERLAPPED ov[3];
    DWORD n = 0;
    // By OVERLAPPED: only that one.
    for (int k = 0; k < 3; k++) {
        ev[k] = event();
        ov_at(&ov[k], 100 * k, ev[k]);
        fill(held_b + 64 * k, 64, 0xEE);
        if (issue_and_return(0, &ov[k], held_b + 64 * k, 64) != 0)
            bad++, fail("cancel not pending", k);
    }
    if (!CancelIoEx(held_h, &ov[1]))
        bad++, fail("cancel by overlapped", GetLastError());
    if (GetOverlappedResult(held_h, &ov[1], &n, TRUE) || GetLastError() != ERROR_OPERATION_ABORTED || n != 0)
        bad++, fail("cancel aborted", GetLastError());
    if ((DWORD)internal(&ov[1]) != STATUS_CANCELLED_ || !all(held_b + 64, 64, 0xEE))
        bad++, fail("cancel internal", internal(&ov[1]));
    for (int k = 0; k < 3; k += 2)
        if (!GetOverlappedResult(held_h, &ov[k], &n, TRUE) || n != 64 || !is_pat(held_b + 64 * k, 64, 100 * k))
            bad++, fail("cancel others complete", k);
    // The whole file.
    for (int k = 0; k < 3; k++) {
        ov_at(&ov[k], 100 * k, ev[k]);
        if (issue_and_return(0, &ov[k], held_b + 64 * k, 64) != 0)
            bad++, fail("cancel all not pending", k);
    }
    if (!CancelIoEx(held_h, 0))
        bad++, fail("cancel all", GetLastError());
    for (int k = 0; k < 3; k++)
        if (GetOverlappedResult(held_h, &ov[k], &n, TRUE) || GetLastError() != ERROR_OPERATION_ABORTED)
            bad++, fail("cancel all aborted", k);
    // CancelIo from another thread does not reach this thread's request.
    ov_at(&ov[0], 400, ev[0]);
    fill(held_b, 64, 0xEE);
    if (issue_and_return(0, &ov[0], held_b, 30) != 0)
        bad++, fail("cancelio not pending", 0);
    HANDLE t = CreateThread(0, 0, cancel_io_thread, held_h, 0, 0);
    DWORD code = 99;
    if (WaitForSingleObject(t, LIMIT) != WAIT_OBJECT_0 || !GetExitCodeThread(t, &code) || code != 0)
        bad++, fail("cancelio other thread", code);
    CloseHandle(t);
    if (!GetOverlappedResult(held_h, &ov[0], &n, TRUE) || n != 30 || !is_pat(held_b, 30, 400))
        bad++, fail("cancelio other thread completed", GetLastError());
    // From this thread it does; it does not wait (D261).
    ov_at(&ov[0], 400, ev[0]);
    if (issue_and_return(0, &ov[0], held_b, 30) != 0)
        bad++, fail("cancelio mine not pending", 0);
    if (!CancelIo(held_h))
        bad++, fail("cancelio mine", GetLastError());
    if (GetOverlappedResult(held_h, &ov[0], &n, TRUE) || GetLastError() != ERROR_OPERATION_ABORTED)
        bad++, fail("cancelio mine aborted", GetLastError());
    // A cancelled ReadFileEx: its routine runs with the abort.
    routine_reset();
    ov_at(&ov[2], 0, 0);
    if (!ReadFileEx(held_h, held_b, 10, &ov[2], routine) || !CancelIoEx(held_h, &ov[2]))
        bad++, fail("cancel readex", GetLastError());
    if (SleepEx(LIMIT, TRUE) != WAIT_IO_COMPLETION || routine_error != ERROR_OPERATION_ABORTED || routine_count != 0)
        bad++, fail("cancel readex routine", routine_error);
    // Nothing pending any more.
    if (CancelIoEx(held_h, 0) || GetLastError() != ERROR_NOT_FOUND)
        bad++, fail("cancel none left", GetLastError());
    for (int k = 0; k < 3; k++)
        CloseHandle(ev[k]);
    report("held-cancel", bad);
}

static void held_close(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    HANDLE ev[4];
    OVERLAPPED ov[4];
    DWORD n = 0, err = 0;
    for (int k = 0; k < 4; k++) {
        ev[k] = event();
        ov_at(&ov[k], 10 * k, ev[k]);
        fill(held_b + 64 * k, 64, 0xEE);
        if (issue_read(h, held_b + 64 * k, 16, &ov[k], &err) != 0)
            bad++, fail("close not pending", k);
    }
    CloseHandle(h);
    // The last close asks them to cancel (D255): each completes aborted.
    for (int k = 0; k < 4; k++) {
        if (WaitForSingleObject(ev[k], LIMIT) != WAIT_OBJECT_0)
            bad++, fail("close never completed", k);
        if ((DWORD)internal(&ov[k]) != STATUS_CANCELLED_ || !all(held_b + 64 * k, 64, 0xEE))
            bad++, fail("close internal", internal(&ov[k]));
        if (GetOverlappedResult(INVALID_HANDLE_VALUE, &ov[k], &n, FALSE) || GetLastError() != ERROR_OPERATION_ABORTED)
            bad++, fail("close result", GetLastError());
        CloseHandle(ev[k]);
    }
    report("held-close", bad);
}

static void held_unmap(void) {
    int bad = 0;
    HANDLE ev = event();
    OVERLAPPED ov;
    // The buffer freed while the read is pending: the publication faults,
    // the IOSB says so, the event is set (D255).
    unsigned char *b = big(4096);
    ov_at(&ov, 0, ev);
    if (issue_and_return(0, &ov, b, 100) != 0)
        bad++, fail("unmap not pending", 0);
    VirtualFree(b, 0, MEM_RELEASE);
    if (WaitForSingleObject(ev, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("unmap event", 0);
    if ((DWORD)internal(&ov) != STATUS_ACCESS_VIOLATION_ || ov.InternalHigh != 0)
        bad++, fail("unmap internal", internal(&ov));
    // The OVERLAPPED itself freed: only its event says it is over.
    OVERLAPPED *o = (OVERLAPPED *)big(4096);
    ov_at(o, 0, ev);
    if (issue_and_return(0, o, held_b, 100) != 0)
        bad++, fail("unmap ov not pending", 0);
    VirtualFree(o, 0, MEM_RELEASE);
    if (WaitForSingleObject(ev, LIMIT) != WAIT_OBJECT_0 || !is_pat(held_b, 100, 0))
        bad++, fail("unmap ov", 0);
    CloseHandle(ev);
    report("held-unmap", bad);
}

static OVERLAPPED exit_ov[2];
static HANDLE exit_ev;

static DWORD WINAPI issue_and_exit(LPVOID p) {
    DWORD err = 0;
    if ((ULONG_PTR)p == 0)
        return issue_read(held_h, held_b, 70, &exit_ov[0], &err) == 0 ? 0 : 1;
    return ReadFileEx(held_h, held_b + 128, 20, &exit_ov[1], routine) ? 0 : 1;
}

static void held_thread_exit(void) {
    int bad = 0;
    exit_ev = event();
    ov_at(&exit_ov[0], 7000, exit_ev);
    ov_at(&exit_ov[1], 7100, 0);
    fill(held_b, 256, 0xEE);
    routine_reset();
    for (ULONG_PTR k = 0; k < 2; k++) {
        HANDLE t = CreateThread(0, 0, issue_and_exit, (LPVOID)k, 0, 0);
        DWORD code = 99;
        if (WaitForSingleObject(t, LIMIT) != WAIT_OBJECT_0 || !GetExitCodeThread(t, &code) || code != 0)
            bad++, fail("exit issue", code);
        CloseHandle(t);
    }
    // The thread is gone; its requests are not (D258).
    DWORD n = 0;
    if (!GetOverlappedResult(held_h, &exit_ov[0], &n, TRUE) || n != 70 || !is_pat(held_b, 70, 7000))
        bad++, fail("exit survives", n);
    for (int i = 0; i < LIMIT / 10 && (DWORD)internal(&exit_ov[1]) == STATUS_PENDING_; i++)
        Sleep(10);
    if (internal(&exit_ov[1]) != 0 || exit_ov[1].InternalHigh != 20 || !is_pat(held_b + 128, 20, 7100))
        bad++, fail("exit readex survives", internal(&exit_ov[1]));
    SleepEx(0, TRUE);
    if (routine_runs != 0)
        bad++, fail("exit routine ran on another thread", routine_runs);
    CloseHandle(exit_ev);
    report("held-thread-exit", bad);
}

static void held_reused(void) {
    int bad = 0;
    HANDLE ev = event();
    OVERLAPPED ov;
    ov_at(&ov, 0, ev);
    fill(held_b, 128, 0xEE);
    // Undefined use: a second request on a pending OVERLAPPED. No
    // diagnostic (D260); one CancelIoEx with it reaches both.
    if (issue_and_return(0, &ov, held_b, 10) != 0 || issue_and_return(0, &ov, held_b + 64, 10) != 0)
        bad++, fail("reused not pending", 0);
    if (!CancelIoEx(held_h, &ov))
        bad++, fail("reused cancel", GetLastError());
    for (int i = 0; i < LIMIT / 10 && CancelIoEx(held_h, 0); i++)
        Sleep(10);
    if (CancelIoEx(held_h, 0) || GetLastError() != ERROR_NOT_FOUND)
        bad++, fail("reused both ended", GetLastError());
    if ((DWORD)internal(&ov) != STATUS_CANCELLED_ || !all(held_b, 128, 0xEE) || !signalled(ev))
        bad++, fail("reused outcome", internal(&ov));
    CloseHandle(ev);
    report("held-reused", bad);
}

static void held_zero(void) {
    int bad = 0;
    HANDLE ev = event();
    OVERLAPPED ov;
    DWORD n = 77;
    ov_at(&ov, 0, ev);
    // A zero-length read pends like any read (D264, native Windows), is held
    // by the reactor, and completes with 0 bytes.
    if (ReadFile(held_h, held_b, 0, &n, &ov) || GetLastError() != ERROR_IO_PENDING)
        bad++, fail("zero pended", GetLastError());
    if (!GetOverlappedResult(held_h, &ov, &n, TRUE) || n != 0 || internal(&ov) != 0 || !signalled(ev))
        bad++, fail("zero result", n);
    CloseHandle(ev);
    report("held-zero", bad);
}

static void held_many(void) {
    int bad = 0;
    enum { M = 512 };
    static OVERLAPPED ov[M];
    static HANDLE ev[M];
    unsigned char *b = big(M * 32);
    fill(b, M * 32, 0xEE);
    for (int k = 0; k < M; k++) {
        ev[k] = event();
        ov_at(&ov[k], (unsigned long long)k * 32, ev[k]);
        if (issue_and_return(0, &ov[k], b + 32 * k, 32) != 0)
            bad++, fail("many not pending", k);
    }
    for (int k = 1; k < M; k += 2)
        if (!CancelIoEx(held_h, &ov[k]))
            bad++, fail("many cancel", k);
    for (int k = 0; k < M; k++) {
        DWORD n = 0;
        BOOL ok = GetOverlappedResult(held_h, &ov[k], &n, TRUE);
        if (k % 2 ? ok || GetLastError() != ERROR_OPERATION_ABORTED || !all(b + 32 * k, 32, 0xEE)
                  : !ok || n != 32 || !is_pat(b + 32 * k, 32, 32 * k))
            bad++, fail("many outcome", k);
        CloseHandle(ev[k]);
    }
    VirtualFree(b, 0, MEM_RELEASE);
    report("held-many", bad);
}

static void held(void) {
    held_h = open_async(NAME, GENERIC_READ | GENERIC_WRITE);
    if (held_h == INVALID_HANDLE_VALUE)
        return (void)fail("held open", GetLastError());
    held_b = big(SIZE);
    held_pending();
    held_alertable();
    held_frame();
    held_cancel();
    held_close();
    held_unmap();
    held_thread_exit();
    held_reused();
    held_zero();
    held_many();
    CloseHandle(held_h);
    // The frame family wrote the file's own pattern back: still intact.
    if (check_file(NAME, SIZE, pat, "held independent") == 0)
        report("held-independent", 0);
}

// ==== --disabled: the ring is off (minwine, D257) ====

static void disabled(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ | GENERIC_WRITE);
    if (h == INVALID_HANDLE_VALUE)
        return (void)fail("disabled open", GetLastError());
    unsigned char *b = big(4096);
    HANDLE ev = event();
    OVERLAPPED ov;
    DWORD err = 0, n = 0;
    fill(b, 64, 0xEE);
    ov_at(&ov, 0, ev);
    if (issue_read(h, b, 16, &ov, &err) != -1 || err != ERROR_NOT_SUPPORTED || !all(b, 64, 0xEE))
        bad++, fail("disabled read", err);
    ov_at(&ov, 0, ev);
    if (issue_write(h, b, 16, &ov, &err) != -1 || err != ERROR_NOT_SUPPORTED)
        bad++, fail("disabled write", err);
    routine_reset();
    if (ReadFileEx(h, b, 16, &ov, routine) || GetLastError() != ERROR_NOT_SUPPORTED)
        bad++, fail("disabled readex", GetLastError());
    if (SleepEx(0, TRUE) == WAIT_IO_COMPLETION || routine_runs)
        bad++, fail("disabled readex routine", routine_runs);
    // A zero-length read needs the ring like any read (D264).
    ov_at(&ov, 0, ev);
    if (issue_read(h, b, 0, &ov, &err) != -1 || err != ERROR_NOT_SUPPORTED)
        bad++, fail("disabled zero read", err);
    // A zero-length write never needs the ring: it completes at once (D264).
    ov_at(&ov, 0, ev);
    if (!WriteFile(h, b, 0, &n, &ov))
        bad++, fail("disabled zero write", GetLastError());
    CloseHandle(h);
    // A synchronous handle is unaffected.
    h = CreateFileW(NAME, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    if (!ReadFile(h, b, 32, &n, 0) || n != 32 || !is_pat(b, 32, 0))
        bad++, fail("disabled synchronous", n);
    CloseHandle(h);
    CloseHandle(ev);
    VirtualFree(b, 0, MEM_RELEASE);
    report("disabled", bad);
}

static int has(const char *s, const char *what) {
    for (; *s; s++) {
        const char *a = s, *b = what;
        while (*a && *a == *b)
            a++, b++;
        if (!*b)
            return 1;
    }
    return 0;
}

void entry(void) {
    if (!make_file(NAME, SIZE)) {
        fail("setup", GetLastError());
        ExitProcess(1);
    }
    const char *cl = GetCommandLineA();
    if (has(cl, "--held")) {
        held();
    } else if (has(cl, "--disabled")) {
        disabled();
    } else {
        reads();
        writes();
        events();
        ex();
        cancel();
        sync_handle();
        stress();
        open_questions();
    }
    out(failures ? "m9 uring: fail\n" : "m9 uring: pass\n");
    ExitProcess(failures);
}
