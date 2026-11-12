// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 12 (D268): thread-pool I/O through kernel32, checked by the program
// itself. Each family prints "<name>: ok" or "FAIL <name> <detail>"; what the
// documentation leaves open is printed as "observe <name> <value>" and never
// fails. The program prints "m9 tpio: pass" (or "fail") and exits with the
// number of failures. Documented contract (Microsoft Learn: CreateThreadpoolIo,
// StartThreadpoolIo, CancelThreadpoolIo, WaitForThreadpoolIoCallbacks,
// CloseThreadpoolIo, CloseThreadpoolCleanupGroupMembers):
//
// Callbacks (--callbacks, or no argument):
// - callbacks: eight overlapped reads of a regular file, each after
//   StartThreadpoolIo, run the callback once each on a worker thread (not
//   the issuing one) with the object's context, the TP_IO, the read's
//   OVERLAPPED, NO_ERROR and the count; the bytes are the file's pattern;
//   WaitForThreadpoolIoCallbacks(FALSE) returns after all of them. A read at
//   the end fails at once (CancelThreadpoolIo, no callback) or runs the
//   callback with ERROR_HANDLE_EOF and 0 bytes.
// - skip: with FILE_SKIP_COMPLETION_PORT_ON_SUCCESS a write that succeeds at
//   once (a zero-length write) runs no callback and is cancelled with
//   CancelThreadpoolIo; the cancellation does not undo the write (it is not
//   an I/O cancellation).
// - failed: a read that fails before it begins runs no callback once
//   CancelThreadpoolIo is called, and a wait then returns.
// - associated: CreateThreadpoolIo fails on a handle that already has a
//   completion port.
// - environment: a callback runs on its environment's pool.
//
// Teardown (--teardown, or no argument):
// - close-inside: the last callback closes its own TP_IO.
// - group: CloseThreadpoolCleanupGroupMembers(FALSE) on a group with an I/O
//   object waits for the queued callbacks of completed reads and releases it.
// - waits: whether WaitForThreadpoolIoCallbacks(FALSE) waits for a started
//   operation that has no I/O yet (observed; D268 says it does; --minwine
//   checks it), and that CancelThreadpoolIo then lets it return.
// - cancel-queued: with one worker held in a callback, the callbacks queued
//   behind it are dropped by WaitForThreadpoolIoCallbacks(TRUE) (observed;
//   --minwine checks D268's count).

#include "k32.h"

#define LIMIT 10000
#define SIZE 65536
#define NREADS 8
#define BLOCK 4096

static int failures;
static int minwine;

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

static unsigned char pat(unsigned long long at) {
    return (unsigned char)(at * 197u + (at >> 8) * 13u + 5u);
}

static int is_pat(const unsigned char *p, SIZE_T n, unsigned long long at) {
    for (SIZE_T i = 0; i < n; i++)
        if (p[i] != pat(at + i))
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

static const WCHAR NAME[] = L"m9_tpio.bin";
static const WCHAR NAME_W[] = L"m9_tpio_w.bin";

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

/// What the callbacks saw.
static struct {
    volatile LONG runs, bad, eof;
    volatile LONG last_error;
    DWORD main_tid;
    PTP_IO io;
    void *context;
    OVERLAPPED *ov;
    unsigned char *buf;
    HANDLE hold;
    volatile LONG close_inside;
} cb;

static void reset(PTP_IO io, void *context, OVERLAPPED *ov, unsigned char *buf) {
    cb.runs = cb.bad = cb.eof = 0;
    cb.last_error = 0;
    cb.io = io;
    cb.context = context;
    cb.ov = ov;
    cb.buf = buf;
}

/// The reads' callback: everything checked against the read it completes.
static VOID CALLBACK on_read(PTP_CALLBACK_INSTANCE inst, PVOID context, PVOID overlapped, ULONG result,
                             ULONG_PTR count, PTP_IO io) {
    (void)inst;
    if (cb.hold)
        WaitForSingleObject(cb.hold, LIMIT);
    OVERLAPPED *o = (OVERLAPPED *)overlapped;
    int i = (int)(o - cb.ov);
    int ok = GetCurrentThreadId() != cb.main_tid && context == cb.context && (cb.io == 0 || io == cb.io);
    if (result == ERROR_HANDLE_EOF) {
        ok = ok && count == 0;
        InterlockedIncrement(&cb.eof);
    } else {
        unsigned long long at = ((unsigned long long)o->OffsetHigh << 32) | o->Offset;
        ok = ok && i >= 0 && i < NREADS && result == NO_ERROR && count == BLOCK &&
             is_pat(cb.buf + i * BLOCK, BLOCK, at);
    }
    if (!ok) {
        InterlockedIncrement(&cb.bad);
        cb.last_error = (LONG)result;
    }
    InterlockedIncrement(&cb.runs);
    if (cb.close_inside && cb.runs == cb.close_inside)
        CloseThreadpoolIo(io);
}

/// Start, then issue a read; on an immediate failure cancel the start.
/// 1 completed at once, 0 pending, -1 failed (*err).
static int start_read(PTP_IO io, HANDLE h, void *buf, DWORD n, OVERLAPPED *ov, DWORD *err) {
    StartThreadpoolIo(io);
    DWORD got = 0;
    if (ReadFile(h, buf, n, &got, ov))
        return 1;
    *err = GetLastError();
    if (*err == ERROR_IO_PENDING)
        return 0;
    CancelThreadpoolIo(io);
    return -1;
}

// ---- callbacks ----

static void callbacks(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    unsigned char *b = big(NREADS * BLOCK);
    OVERLAPPED ov[NREADS];
    PTP_IO io = CreateThreadpoolIo(h, on_read, (void *)0x5A5A, 0);
    if (!io)
        return (void)fail("callbacks create", GetLastError());
    reset(io, (void *)0x5A5A, ov, b);
    int pended = 0;
    for (int i = 0; i < NREADS; i++) {
        ov_at(&ov[i], (unsigned long long)((i * 3) % NREADS) * BLOCK + 1, 0);
        DWORD err = 0;
        int r = start_read(io, h, b + i * BLOCK, BLOCK, &ov[i], &err);
        if (r < 0)
            bad++, fail("callbacks issue", err);
        pended += r == 0;
    }
    observe("callbacks-pended", pended);
    WaitForThreadpoolIoCallbacks(io, FALSE);
    if (cb.runs != NREADS || cb.bad)
        bad++, fail("callbacks", cb.runs * 100 + cb.bad);
    // The end of the file: an immediate failure (cancelled, no callback) or
    // a callback with ERROR_HANDLE_EOF.
    OVERLAPPED e;
    ov_at(&e, SIZE, 0);
    cb.ov = &e;
    DWORD err = 0;
    int r = start_read(io, h, b, 16, &e, &err);
    WaitForThreadpoolIoCallbacks(io, FALSE);
    if (r == 1)
        bad++, fail("callbacks eof succeeded", 0);
    else if (r < 0 ? err != ERROR_HANDLE_EOF || cb.eof != 0 : cb.eof != 1 || cb.bad)
        bad++, fail("callbacks eof", err);
    observe("callbacks-eof-pended", r == 0);
    CloseThreadpoolIo(io);
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    report("callbacks", bad);
}

// ---- skip, failed, associated, environment ----

static void others(void) {
    int bad = 0;
    // A zero-length write that succeeds at once posts nothing with the mode:
    // no callback; CancelThreadpoolIo; the write itself stands.
    if (!make_file(NAME_W, 4))
        return (void)fail("skip create", GetLastError());
    HANDLE h = open_async(NAME_W, GENERIC_READ | GENERIC_WRITE);
    PTP_IO io = CreateThreadpoolIo(h, on_read, (void *)7, 0);
    if (!io || !SetFileCompletionNotificationModes(h, FILE_SKIP_COMPLETION_PORT_ON_SUCCESS))
        return (void)fail("skip setup", GetLastError());
    reset(io, (void *)7, 0, 0);
    OVERLAPPED ov;
    ov_at(&ov, 0, 0);
    DWORD n = 0;
    StartThreadpoolIo(io);
    if (!WriteFile(h, "", 0, &n, &ov))
        bad++, fail("skip write", GetLastError());
    CancelThreadpoolIo(io);
    // A write that pends still runs its callback with the mode set.
    static const unsigned char four[4] = {9, 8, 7, 6};
    ov_at(&ov, 4, 0);
    StartThreadpoolIo(io);
    cb.ov = &ov;
    BOOL now = WriteFile(h, four, 4, &n, &ov);
    if (now)
        CancelThreadpoolIo(io);
    else if (GetLastError() != ERROR_IO_PENDING)
        bad++, fail("skip pending write", GetLastError());
    WaitForThreadpoolIoCallbacks(io, FALSE);
    observe("skip-write-pended", !now);
    // The callback above checks reads; a write's callback counts as run.
    if (cb.runs != (now ? 0 : 1))
        bad++, fail("skip callbacks", cb.runs);
    LARGE_INTEGER size;
    if (!GetFileSizeEx(h, &size) || size.QuadPart != 8)
        bad++, fail("skip file size", size.QuadPart);
    CloseThreadpoolIo(io);
    CloseHandle(h);
    report("skip", bad);

    bad = 0;
    // A read that fails before it begins: cancelled, no callback.
    h = open_async(NAME, GENERIC_READ);
    io = CreateThreadpoolIo(h, on_read, (void *)8, 0);
    reset(io, (void *)8, 0, 0);
    StartThreadpoolIo(io);
    ov_at(&ov, 0, 0);
    if (WriteFile(h, "x", 1, &n, &ov) || GetLastError() == ERROR_IO_PENDING)
        bad++, fail("failed write on a read-only handle", GetLastError());
    else
        CancelThreadpoolIo(io);
    WaitForThreadpoolIoCallbacks(io, FALSE);
    if (cb.runs != 0)
        bad++, fail("failed callback ran", cb.runs);
    CloseThreadpoolIo(io);
    // The handle stays associated with the pool's port after
    // CloseThreadpoolIo (an association ends with the file object): a port
    // cannot be added; and a handle that already has a port cannot be used.
    if (CreateIoCompletionPort(h, 0, 1, 0))
        bad++, fail("associated after close", 0);
    CloseHandle(h);
    h = open_async(NAME, GENERIC_READ);
    HANDLE port = CreateIoCompletionPort(h, 0, 1, 0);
    SetLastError(0);
    PTP_IO again = CreateThreadpoolIo(h, on_read, 0, 0);
    if (again || !port)
        bad++, fail("associated", GetLastError());
    observe("associated-error", GetLastError());
    CloseHandle(h);
    if (port)
        CloseHandle(port);
    // A synchronous handle.
    HANDLE s = CreateFileW(NAME, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    SetLastError(0);
    PTP_IO sio = CreateThreadpoolIo(s, on_read, 0, 0);
    observe("synchronous-result", sio != 0);
    observe("synchronous-error", GetLastError());
    if (sio)
        CloseThreadpoolIo(sio);
    CloseHandle(s);
    report("failed-associated", bad);
}

/// The environment's pool runs the callback.
static volatile LONG env_ok;
static VOID CALLBACK on_env(PTP_CALLBACK_INSTANCE inst, PVOID context, PVOID overlapped, ULONG result,
                            ULONG_PTR count, PTP_IO io) {
    (void)inst, (void)overlapped, (void)io;
    env_ok = context == (void *)9 && result == NO_ERROR && count == 32 && GetCurrentThreadId() != cb.main_tid;
}

static void environment(void) {
    int bad = 0;
    PTP_POOL pool = CreateThreadpool(0);
    TP_CALLBACK_ENVIRON env;
    InitializeThreadpoolEnvironment(&env);
    SetThreadpoolCallbackPool(&env, pool);
    SetThreadpoolThreadMaximum(pool, 2);
    HANDLE h = open_async(NAME, GENERIC_READ);
    PTP_IO io = CreateThreadpoolIo(h, on_env, (void *)9, &env);
    if (!io)
        return (void)fail("environment create", GetLastError());
    unsigned char b[32];
    OVERLAPPED ov;
    ov_at(&ov, 64, 0);
    DWORD n;
    StartThreadpoolIo(io);
    if (!ReadFile(h, b, 32, &n, &ov) && GetLastError() != ERROR_IO_PENDING) {
        CancelThreadpoolIo(io);
        bad++, fail("environment read", GetLastError());
    }
    WaitForThreadpoolIoCallbacks(io, FALSE);
    if (!env_ok || !is_pat(b, 32, 64))
        bad++, fail("environment callback", env_ok);
    CloseThreadpoolIo(io);
    CloseHandle(h);
    DestroyThreadpoolEnvironment(&env);
    CloseThreadpool(pool);
    report("environment", bad);
}

// ---- teardown ----

static void close_inside(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    unsigned char *b = big(NREADS * BLOCK);
    OVERLAPPED ov[NREADS];
    PTP_IO io = CreateThreadpoolIo(h, on_read, (void *)0x77, 0);
    reset(io, (void *)0x77, ov, b);
    cb.close_inside = NREADS;
    for (int i = 0; i < NREADS; i++) {
        ov_at(&ov[i], (unsigned long long)i * BLOCK, CreateEventW(0, TRUE, FALSE, 0));
        DWORD err;
        if (start_read(io, h, b + i * BLOCK, BLOCK, &ov[i], &err) < 0)
            bad++, fail("close-inside issue", err);
    }
    // Wait for the I/O itself, then for the callbacks to have run.
    for (int i = 0; i < NREADS; i++) {
        DWORD n;
        if (!GetOverlappedResult(h, &ov[i], &n, TRUE) || n != BLOCK)
            bad++, fail("close-inside result", i);
        CloseHandle(ov[i].hEvent);
    }
    for (int k = 0; k < LIMIT / 10 && cb.runs < NREADS; k++)
        Sleep(10);
    if (cb.runs != NREADS || cb.bad)
        bad++, fail("close-inside callbacks", cb.runs);
    cb.close_inside = 0;
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    report("close-inside", bad);
}

static void group(void) {
    int bad = 0;
    PTP_CLEANUP_GROUP g = CreateThreadpoolCleanupGroup();
    TP_CALLBACK_ENVIRON env;
    InitializeThreadpoolEnvironment(&env);
    SetThreadpoolCallbackCleanupGroup(&env, g, 0);
    HANDLE h = open_async(NAME, GENERIC_READ);
    unsigned char *b = big(NREADS * BLOCK);
    OVERLAPPED ov[NREADS];
    PTP_IO io = CreateThreadpoolIo(h, on_read, (void *)0x66, &env);
    if (!io)
        return (void)fail("group create", GetLastError());
    reset(io, (void *)0x66, ov, b);
    for (int i = 0; i < NREADS; i++) {
        ov_at(&ov[i], (unsigned long long)i * BLOCK, CreateEventW(0, TRUE, FALSE, 0));
        DWORD err;
        if (start_read(io, h, b + i * BLOCK, BLOCK, &ov[i], &err) < 0)
            bad++, fail("group issue", err);
    }
    for (int i = 0; i < NREADS; i++) {
        DWORD n;
        if (!GetOverlappedResult(h, &ov[i], &n, TRUE) || n != BLOCK)
            bad++, fail("group result", i);
        CloseHandle(ov[i].hEvent);
    }
    // Every read has completed: the members' release waits for the
    // callbacks still outstanding and releases the object.
    CloseThreadpoolCleanupGroupMembers(g, FALSE, 0);
    if (cb.runs != NREADS || cb.bad)
        bad++, fail("group callbacks", cb.runs);
    CloseThreadpoolCleanupGroup(g);
    DestroyThreadpoolEnvironment(&env);
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    report("group", bad);
}

static PTP_IO wait_io;
static DWORD WINAPI waiter(LPVOID cancel) {
    WaitForThreadpoolIoCallbacks(wait_io, (BOOL)(ULONG_PTR)cancel);
    return 0;
}

static void waits(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    wait_io = CreateThreadpoolIo(h, on_read, (void *)1, 0);
    reset(wait_io, (void *)1, 0, 0);
    // A start with no I/O issued yet: does a wait wait for it?
    StartThreadpoolIo(wait_io);
    HANDLE t = CreateThread(0, 0, waiter, (LPVOID)0, 0, 0);
    DWORD w = WaitForSingleObject(t, 300);
    observe("wait-for-unissued-start-blocks", w == WAIT_TIMEOUT);
    if (minwine && w != WAIT_TIMEOUT)
        bad++, fail("wait returned before the start was cancelled", w);
    CancelThreadpoolIo(wait_io);
    if (WaitForSingleObject(t, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("wait after cancel", 0);
    CloseHandle(t);
    CloseThreadpoolIo(wait_io);
    CloseHandle(h);
    report("waits", bad);
}

static void cancel_queued(void) {
    int bad = 0;
    PTP_POOL pool = CreateThreadpool(0);
    SetThreadpoolThreadMaximum(pool, 1);
    TP_CALLBACK_ENVIRON env;
    InitializeThreadpoolEnvironment(&env);
    SetThreadpoolCallbackPool(&env, pool);
    HANDLE h = open_async(NAME, GENERIC_READ);
    unsigned char *b = big(NREADS * BLOCK);
    OVERLAPPED ov[NREADS];
    PTP_IO io = CreateThreadpoolIo(h, on_read, (void *)0x44, &env);
    if (!io)
        return (void)fail("cancel-queued create", GetLastError());
    reset(io, (void *)0x44, ov, b);
    cb.hold = CreateEventW(0, TRUE, FALSE, 0);
    for (int i = 0; i < 5; i++) {
        ov_at(&ov[i], (unsigned long long)i * BLOCK, CreateEventW(0, TRUE, FALSE, 0));
        DWORD err;
        if (start_read(io, h, b + i * BLOCK, BLOCK, &ov[i], &err) < 0)
            bad++, fail("cancel-queued issue", err);
    }
    for (int i = 0; i < 5; i++) {
        DWORD n;
        if (!GetOverlappedResult(h, &ov[i], &n, TRUE) || n != BLOCK)
            bad++, fail("cancel-queued result", i);
        CloseHandle(ov[i].hEvent);
    }
    // The one worker is held in the first callback; the others queue.
    Sleep(200);
    wait_io = io;
    HANDLE t = CreateThread(0, 0, waiter, (LPVOID)1, 0, 0);
    Sleep(200);
    SetEvent(cb.hold);
    if (WaitForSingleObject(t, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("cancel-queued wait", 0);
    LONG ran = cb.runs;
    observe("cancel-queued-callbacks-run", ran);
    if (minwine && ran != 1)
        bad++, fail("cancel-queued ran", ran);
    if (cb.bad)
        bad++, fail("cancel-queued callback", cb.bad);
    Sleep(100);
    if (cb.runs != ran)
        bad++, fail("cancel-queued ran after the wait", cb.runs);
    CloseHandle(t);
    CloseHandle(cb.hold);
    cb.hold = 0;
    CloseThreadpoolIo(io);
    CloseHandle(h);
    DestroyThreadpoolEnvironment(&env);
    CloseThreadpool(pool);
    VirtualFree(b, 0, MEM_RELEASE);
    report("cancel-queued", bad);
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
    const char *cl = GetCommandLineA();
    minwine = has(cl, "--minwine");
    int only_callbacks = has(cl, "--callbacks"), only_teardown = has(cl, "--teardown");
    cb.main_tid = GetCurrentThreadId();
    if (!make_file(NAME, SIZE)) {
        fail("setup", GetLastError());
        ExitProcess(1);
    }
    if (!only_teardown) {
        callbacks();
        others();
        environment();
    }
    if (!only_callbacks) {
        close_inside();
        group();
        waits();
        cancel_queued();
    }
    out(failures ? "m9 tpio: fail\n" : "m9 tpio: pass\n");
    ExitProcess(failures);
}
