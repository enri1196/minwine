// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 11 (D258, D260, D261, D262): a native-Windows-only fixture that
// records what the documentation leaves open about overlapped I/O. It uses
// an overlapped named pipe to keep a read pending for as long as it needs;
// minwine exports no CreateNamedPipeW before Task 15, so it never runs
// under minwine (its case lists only the native-windows profile).
//
// What it asserts is documented (Microsoft Learn: CancelIo, CancelIoEx,
// GetOverlappedResultEx): CancelIo does not cancel another thread's
// request; a request this thread issued completes ERROR_OPERATION_ABORTED
// after CancelIo; CancelIoEx with nothing pending fails ERROR_NOT_FOUND;
// GetOverlappedResultEx gives ERROR_IO_INCOMPLETE for 0 ms and WAIT_TIMEOUT
// for an elapsed timeout. Each such family prints "<name>: ok" or "FAIL
// <name> <detail>".
//
// What it observes is printed as "observe <name> <value>" and never fails:
// - thread-exit-*: a thread issues an overlapped pipe read and exits; is
//   the request still pending 200 ms later, and does it complete with the
//   data written afterwards? (D258 rule 5)
// - cancelio-completed-on-return: is a request CancelIo reached already
//   complete when CancelIo returns? (D261 item 3)
// - cancelio-idle-pipe, cancelio-sync-file: CancelIo's result with nothing
//   pending and on a synchronous handle (D261 item 2).
// - pipe-handle-signalled-*: a pipe handle's state while a read is pending
//   and after it completed (D260 item 3).
// - fresh-file-signalled, eof-*, zero-*: an overlapped file handle's state
//   when opened and after a read at the end of the file; whether a zero-length
//   read pends (D260 items 2, 3); the count GetOverlappedResult writes for a
//   failed request (D260 item 5).
// - null-overlapped: ReadFile without an OVERLAPPED on an overlapped file
//   handle (D255 offset rule, D260 item 4).
// - sync-offset-after: OVERLAPPED.Offset after a synchronous handle's
//   overlapped read (D260 item 9).
// - close-pending-*: the outcome of a pending pipe read when its handle is
//   closed (D255, D258 rule 6).
// The program prints "m9 overlapped native: pass" (or "fail") and exits with
// the number of failures.

#include "k32.h"

#define LIMIT 5000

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

static void ov_at(OVERLAPPED *ov, DWORD at, HANDLE ev) {
    zero(ov, sizeof *ov);
    ov->Offset = at;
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

static long long err_or_ok(BOOL ok) {
    return ok ? 0 : (long long)GetLastError() + 1;
}

static WCHAR pipe_name[64];

static void make_name(void) {
    const WCHAR *base = L"\\\\.\\pipe\\m9_overlapped_";
    int n = 0;
    while (base[n])
        pipe_name[n] = base[n], n++;
    DWORD pid = GetCurrentProcessId();
    WCHAR d[12];
    int k = 0;
    do {
        d[k++] = (WCHAR)(L'0' + pid % 10);
        pid /= 10;
    } while (pid);
    while (k)
        pipe_name[n++] = d[--k];
    pipe_name[n] = 0;
}

static HANDLE server, client;

/// A fresh connected pair: an overlapped server end and an overlapped client.
static int connect_pipe(void) {
    server = CreateNamedPipeW(pipe_name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE | PIPE_WAIT, 1,
                              4096, 4096, 0, 0);
    if (server == INVALID_HANDLE_VALUE)
        return fail("pipe create", GetLastError()), 0;
    HANDLE ev = event();
    OVERLAPPED ov;
    ov_at(&ov, 0, ev);
    BOOL c = ConnectNamedPipe(server, &ov);
    DWORD e = GetLastError();
    client = CreateFileW(pipe_name, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, 0);
    if (client == INVALID_HANDLE_VALUE)
        return fail("pipe client", GetLastError()), 0;
    if (!c && e == ERROR_IO_PENDING && WaitForSingleObject(ev, LIMIT) != WAIT_OBJECT_0)
        return fail("pipe connect", e), 0;
    if (!c && e != ERROR_IO_PENDING && e != ERROR_PIPE_CONNECTED)
        return fail("pipe connect error", e), 0;
    CloseHandle(ev);
    return 1;
}

/// Write `n` bytes from the client and wait for the write.
static int client_write(const char *s, DWORD n) {
    HANDLE ev = event();
    OVERLAPPED ov;
    ov_at(&ov, 0, ev);
    DWORD w = 0;
    BOOL ok = WriteFile(client, s, n, 0, &ov) || GetLastError() == ERROR_IO_PENDING;
    ok = ok && GetOverlappedResult(client, &ov, &w, TRUE) && w == n;
    CloseHandle(ev);
    return ok;
}

// ---- thread exit (D258 rule 5) ----

static OVERLAPPED exit_ov;
static char exit_buf[32];

static DWORD WINAPI read_and_exit(LPVOID unused) {
    (void)unused;
    if (ReadFile(server, exit_buf, 16, 0, &exit_ov))
        return 1;
    return GetLastError() == ERROR_IO_PENDING ? 0 : 2;
}

static void thread_exit(void) {
    HANDLE ev = event();
    ov_at(&exit_ov, 0, ev);
    HANDLE t = CreateThread(0, 0, read_and_exit, 0, 0, 0);
    DWORD code = 99;
    WaitForSingleObject(t, LIMIT);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    observe("thread-exit-issue", code);
    Sleep(200);
    int pending = (DWORD)internal(&exit_ov) == 0x103;
    observe("thread-exit-still-pending", pending);
    observe("thread-exit-status-before-data", (DWORD)internal(&exit_ov));
    if (pending) {
        client_write("after-exit", 10);
        DWORD w = WaitForSingleObject(ev, 2000);
        observe("thread-exit-completed-after-data", w == WAIT_OBJECT_0);
        observe("thread-exit-final-status", (DWORD)internal(&exit_ov));
        observe("thread-exit-final-count", (long long)exit_ov.InternalHigh);
        // If the request was cancelled after all, drain what was written.
        if ((DWORD)internal(&exit_ov) != 0) {
            OVERLAPPED ov;
            ov_at(&ov, 0, ev);
            char b[16];
            DWORD n = 0;
            if (ReadFile(server, b, 10, 0, &ov) || GetLastError() == ERROR_IO_PENDING)
                GetOverlappedResult(server, &ov, &n, TRUE);
        }
    }
    CloseHandle(ev);
}

// ---- CancelIo (D261) ----

static DWORD WINAPI cancel_io_other(LPVOID unused) {
    (void)unused;
    return CancelIo(server) ? 0 : GetLastError() + 1;
}

static void cancel_io(void) {
    int bad = 0;
    HANDLE ev = event();
    OVERLAPPED ov;
    char b[16];
    DWORD n = 0;
    observe("cancelio-idle-pipe", err_or_ok(CancelIo(server)));
    if (CancelIoEx(server, 0) || GetLastError() != ERROR_NOT_FOUND)
        bad++, fail("cancelioex nothing pending", GetLastError());
    ov_at(&ov, 0, ev);
    if (ReadFile(server, b, 8, 0, &ov) || GetLastError() != ERROR_IO_PENDING)
        bad++, fail("pipe read pending", GetLastError());
    observe("pipe-handle-signalled-pending", signalled(server));
    if (GetOverlappedResultEx(server, &ov, &n, 0, FALSE) || GetLastError() != ERROR_IO_INCOMPLETE)
        bad++, fail("result ex 0", GetLastError());
    if (GetOverlappedResultEx(server, &ov, &n, 10, FALSE) || GetLastError() != WAIT_TIMEOUT)
        bad++, fail("result ex timeout", GetLastError());
    // Another thread's CancelIo does not reach this thread's request.
    HANDLE t = CreateThread(0, 0, cancel_io_other, 0, 0, 0);
    DWORD code = 99;
    WaitForSingleObject(t, LIMIT);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    observe("cancelio-other-thread-result", code);
    Sleep(100);
    if ((DWORD)internal(&ov) != 0x103)
        bad++, fail("cancelio reached another thread's request", internal(&ov));
    // This thread's does.
    if (!CancelIo(server))
        bad++, fail("cancelio", GetLastError());
    observe("cancelio-completed-on-return", (DWORD)internal(&ov) != 0x103);
    if (GetOverlappedResult(server, &ov, &n, TRUE) || GetLastError() != ERROR_OPERATION_ABORTED)
        bad++, fail("cancelio aborted", GetLastError());
    observe("cancelio-aborted-count", n);
    // A completed read: the handle afterwards.
    ov_at(&ov, 0, ev);
    if (!ReadFile(server, b, 4, 0, &ov) && GetLastError() != ERROR_IO_PENDING)
        bad++, fail("pipe read 2", GetLastError());
    client_write("data", 4);
    if (!GetOverlappedResult(server, &ov, &n, TRUE) || n != 4)
        bad++, fail("pipe read 2 result", n);
    observe("pipe-handle-signalled-after", signalled(server));
    // The low bit of hEvent: is the event still signalled?
    ResetEvent(ev);
    ov_at(&ov, 0, (HANDLE)((ULONG_PTR)ev | 1));
    if (!ReadFile(server, b, 4, 0, &ov) && GetLastError() != ERROR_IO_PENDING)
        bad++, fail("pipe read lowbit", GetLastError());
    client_write("more", 4);
    observe("lowbit-event-signalled", WaitForSingleObject(ev, 2000) == WAIT_OBJECT_0);
    GetOverlappedResult(server, &ov, &n, TRUE);
    CloseHandle(ev);
    report("cancelio", bad);
}

// ---- files (D260) ----

static void files(void) {
    HANDLE w = CreateFileW(L"m9_overlapped_native.bin", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    static char data[4096];
    for (int i = 0; i < 4096; i++)
        data[i] = (char)i;
    DWORD n = 0;
    WriteFile(w, data, 4096, &n, 0);
    CloseHandle(w);
    HANDLE h = CreateFileW(L"m9_overlapped_native.bin", GENERIC_READ | SYNCHRONIZE, FILE_SHARE_READ, 0, OPEN_EXISTING,
                           FILE_FLAG_OVERLAPPED, 0);
    observe("fresh-file-signalled", signalled(h));
    HANDLE ev = event();
    OVERLAPPED ov;
    char b[64];
    // Zero length.
    ov_at(&ov, 10, ev);
    BOOL r = ReadFile(h, b, 0, 0, &ov);
    observe("zero-read", err_or_ok(r));
    n = 77;
    observe("zero-result", err_or_ok(GetOverlappedResult(h, &ov, &n, TRUE)));
    observe("zero-count", n);
    observe("zero-file-signalled", signalled(h));
    // At the end.
    ov_at(&ov, 4096, ev);
    r = ReadFile(h, b, 16, 0, &ov);
    observe("eof-read", err_or_ok(r));
    observe("eof-internal", (DWORD)internal(&ov));
    n = 77;
    if (!r && GetLastError() == ERROR_IO_PENDING) {
        observe("eof-result", err_or_ok(GetOverlappedResult(h, &ov, &n, TRUE)));
        observe("eof-count", n);
    }
    observe("eof-event-signalled", signalled(ev));
    observe("eof-file-signalled", signalled(h));
    // A failed request's count from GetOverlappedResult.
    n = 77;
    observe("eof-result-again", err_or_ok(GetOverlappedResult(h, &ov, &n, FALSE)));
    observe("eof-result-again-count", n);
    // No OVERLAPPED on an overlapped handle.
    n = 77;
    r = ReadFile(h, b, 16, &n, 0);
    observe("null-overlapped", err_or_ok(r));
    observe("null-overlapped-count", n);
    CloseHandle(h);
    // A synchronous handle's OVERLAPPED.
    h = CreateFileW(L"m9_overlapped_native.bin", GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    ov_at(&ov, 100, ev);
    r = ReadFile(h, b, 50, &n, &ov);
    observe("sync-read", err_or_ok(r));
    observe("sync-offset-after", ov.Offset);
    observe("sync-file-pointer", SetFilePointer(h, 0, 0, FILE_CURRENT));
    observe("cancelio-sync-file", err_or_ok(CancelIo(h)));
    CloseHandle(h);
    CloseHandle(ev);
}

// ---- close with a pending read (last) ----

static void close_pending(void) {
    HANDLE ev = event();
    OVERLAPPED ov;
    char b[16];
    ov_at(&ov, 0, ev);
    BOOL r = ReadFile(server, b, 8, 0, &ov);
    observe("close-pending-issue", err_or_ok(r));
    CloseHandle(server);
    DWORD w = WaitForSingleObject(ev, 2000);
    observe("close-pending-completed", w == WAIT_OBJECT_0);
    observe("close-pending-status", (DWORD)internal(&ov));
    CloseHandle(ev);
    CloseHandle(client);
}

void entry(void) {
    make_name();
    if (!connect_pipe())
        ExitProcess(1);
    thread_exit();
    cancel_io();
    files();
    close_pending();
    out(failures ? "m9 overlapped native: fail\n" : "m9 overlapped native: pass\n");
    ExitProcess(failures);
}
