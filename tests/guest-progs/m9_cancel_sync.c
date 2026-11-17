// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// D361, D362: cancelling synchronous I/O, self-checking against Microsoft's
// documentation (CancelSynchronousIo, Canceling Pending I/O Operations,
// ReadFile, ConnectNamedPipe). What the documentation leaves open is
// printed as "observe <name> <value>" and never fails. Families:
// - none: CancelSynchronousIo of the calling thread, and of a thread
//   waiting on an event (no I/O), fails with ERROR_NOT_FOUND (documented);
// - read: a thread blocked in a synchronous ReadFile of an anonymous pipe;
//   CancelSynchronousIo succeeds once the read waits, the read fails with
//   ERROR_OPERATION_ABORTED (documented), and the pipe still delivers
//   data written afterwards (nothing lost);
// - listen: a thread blocked in a synchronous ConnectNamedPipe; the cancel
//   ends it ERROR_OPERATION_ABORTED, and a client then connects
//   (ConnectNamedPipe: ERROR_PIPE_CONNECTED);
// - access: a thread handle without THREAD_TERMINATE is refused
//   (documented: "The handle must have the THREAD_TERMINATE access right"),
//   ERROR_ACCESS_DENIED;
// - nt: NtCancelSynchronousIoFile with an IoRequestToCancel that is not the
//   blocked request's, then with it: the statuses and both IO_STATUS_BLOCKs
//   are printed (observe), the read's status must be STATUS_CANCELLED;
// - cancelex: CancelIoEx of the pipe handle, from another thread, while a
//   synchronous read waits on it: whether it reaches the read (observe);
// - close: CloseHandle of the read end, from another thread, while a
//   synchronous read waits on it: whether the close returns before the
//   read ends, and what the read gets once data comes (observe);
// - flush: FlushFileBuffers of a written file succeeds.
// The program prints "m9 cancel sync: pass" (or "fail") and exits with the
// number of failures. A step that would wait for ever is bounded: a cancel
// is retried until the thread waits in its I/O, and every blocked thread is
// released by data within 5 s if a cancel does not reach it.

#include "k32.h"

typedef LONG NTSTATUS_;
typedef struct {
    NTSTATUS_ Status;
    ULONG_PTR Information;
} IOSB_;
typedef NTSTATUS_(NTAPI *read_fn)(HANDLE, HANDLE, void *, void *, IOSB_ *, void *, ULONG, LARGE_INTEGER *, ULONG *);
typedef NTSTATUS_(NTAPI *cancel_sync_fn)(HANDLE, IOSB_ *, IOSB_ *);

static read_fn NtReadFile_;
static cancel_sync_fn NtCancelSynchronousIoFile_;

static int failures;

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

/// What a blocked thread's call returned.
static volatile LONG result_ok;
static volatile LONG result_err;
static volatile LONG result_bytes;
static HANDLE target;
static char rbuf[64];

static DWORD WINAPI read_thread(void *unused) {
    (void)unused;
    DWORD n = 0xFFFF;
    BOOL ok = ReadFile(target, rbuf, sizeof rbuf, &n, NULL);
    result_err = ok ? 0 : (LONG)GetLastError();
    result_bytes = (LONG)n;
    result_ok = ok;
    return 0;
}

static DWORD WINAPI listen_thread(void *unused) {
    (void)unused;
    BOOL ok = ConnectNamedPipe(target, NULL);
    result_err = ok ? 0 : (LONG)GetLastError();
    result_ok = ok;
    return 0;
}

static HANDLE event_to_wait;

static DWORD WINAPI idle_thread(void *unused) {
    (void)unused;
    WaitForSingleObject(event_to_wait, INFINITE);
    return 0;
}

static IOSB_ nt_iosb;
static volatile NTSTATUS_ nt_status;

static DWORD WINAPI nt_read_thread(void *unused) {
    (void)unused;
    nt_iosb.Status = 0x7777;
    nt_iosb.Information = 0x7777;
    nt_status = NtReadFile_(target, NULL, NULL, NULL, &nt_iosb, rbuf, sizeof rbuf, NULL, NULL);
    return 0;
}

static HANDLE spawn(LPTHREAD_START_ROUTINE f) {
    result_ok = -1;
    result_err = -1;
    result_bytes = -1;
    return CreateThread(NULL, 0, f, NULL, 0, NULL);
}

/// Cancel `thread`'s synchronous I/O, retrying while it is not yet waiting
/// in it (ERROR_NOT_FOUND): TRUE once a cancel was requested.
static BOOL cancel_when_waiting(HANDLE thread, DWORD *last) {
    for (int i = 0; i < 250; i++) {
        if (CancelSynchronousIo(thread))
            return TRUE;
        *last = GetLastError();
        if (*last != ERROR_NOT_FOUND)
            return FALSE;
        Sleep(20);
    }
    return FALSE;
}

/// Wait for `thread`; if it is still blocked after 5 s, write a byte to
/// `release` (a pipe's write end) so it ends, and report the timeout.
static BOOL finished(HANDLE thread, HANDLE release) {
    if (WaitForSingleObject(thread, 5000) == WAIT_OBJECT_0)
        return TRUE;
    DWORD n;
    if (release)
        WriteFile(release, "!", 1, &n, NULL);
    WaitForSingleObject(thread, 5000);
    return FALSE;
}

static void fam_none(void) {
    int before = failures;
    BOOL ok = CancelSynchronousIo(GetCurrentThread());
    expect("none-self", !ok && GetLastError() == ERROR_NOT_FOUND, ok ? -1 : (long long)GetLastError());
    event_to_wait = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, idle_thread, NULL, 0, NULL);
    Sleep(100);
    ok = CancelSynchronousIo(t);
    expect("none-waiting-thread", !ok && GetLastError() == ERROR_NOT_FOUND, ok ? -1 : (long long)GetLastError());
    SetEvent(event_to_wait);
    expect("none-thread-ends", WaitForSingleObject(t, 5000) == WAIT_OBJECT_0, 0);
    CloseHandle(t);
    CloseHandle(event_to_wait);
    family("none", before);
}

static void fam_read(void) {
    int before = failures;
    HANDLE r, w;
    expect("read-pipe", CreatePipe(&r, &w, NULL, 0), (long long)GetLastError());
    target = r;
    for (int round = 0; round < 20; round++) {
        HANDLE t = spawn(read_thread);
        DWORD last = 0;
        BOOL cancelled = cancel_when_waiting(t, &last);
        expect("read-cancel-requested", cancelled, last);
        expect("read-thread-ends", finished(t, w), round);
        expect("read-aborted", result_ok == 0 && result_err == ERROR_OPERATION_ABORTED, result_err);
        if (round == 0)
            observe("read-aborted-bytes", result_bytes);
        CloseHandle(t);
    }
    // Nothing was consumed: data written now is read whole.
    DWORD n = 0;
    expect("read-write-after", WriteFile(w, "abc", 3, &n, NULL) && n == 3, (long long)GetLastError());
    char got[8] = {0};
    expect("read-after", ReadFile(r, got, sizeof got, &n, NULL) && n == 3, n);
    expect("read-after-bytes", got[0] == 'a' && got[1] == 'b' && got[2] == 'c', got[0]);
    CloseHandle(r);
    CloseHandle(w);
    family("read", before);
}

static void fam_listen(void) {
    int before = failures;
    WCHAR name[64];
    const char *base = "\\\\.\\pipe\\m9-cancel-sync-";
    int k = 0;
    while (*base)
        name[k++] = (WCHAR)*base++;
    DWORD pid = GetCurrentProcessId();
    char d[16];
    int m = 0;
    do {
        d[m++] = (char)('0' + pid % 10);
        pid /= 10;
    } while (pid);
    while (m)
        name[k++] = (WCHAR)d[--m];
    name[k] = 0;
    HANDLE srv = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 1, 4096, 4096, 0, NULL);
    expect("listen-pipe", srv != INVALID_HANDLE_VALUE, (long long)GetLastError());
    target = srv;
    HANDLE t = spawn(listen_thread);
    DWORD last = 0;
    expect("listen-cancel-requested", cancel_when_waiting(t, &last), last);
    expect("listen-thread-ends", WaitForSingleObject(t, 5000) == WAIT_OBJECT_0, 0);
    expect("listen-aborted", result_ok == 0 && result_err == ERROR_OPERATION_ABORTED, result_err);
    CloseHandle(t);
    // Still listening: a client connects.
    HANDLE cl = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    expect("listen-client", cl != INVALID_HANDLE_VALUE, (long long)GetLastError());
    BOOL ok = ConnectNamedPipe(srv, NULL);
    expect("listen-connected", !ok && GetLastError() == ERROR_PIPE_CONNECTED, ok ? -1 : (long long)GetLastError());
    CloseHandle(cl);
    CloseHandle(srv);
    family("listen", before);
}

static void fam_access(void) {
    int before = failures;
    HANDLE r, w;
    CreatePipe(&r, &w, NULL, 0);
    target = r;
    DWORD tid = 0;
    result_ok = -1;
    HANDLE t = CreateThread(NULL, 0, read_thread, NULL, 0, &tid);
    Sleep(200);
    HANDLE weak = OpenThread(SYNCHRONIZE, FALSE, tid);
    expect("access-open", weak != NULL, (long long)GetLastError());
    BOOL ok = CancelSynchronousIo(weak);
    expect("access-denied", !ok && GetLastError() == ERROR_ACCESS_DENIED, ok ? -1 : (long long)GetLastError());
    HANDLE strong = OpenThread(THREAD_TERMINATE | SYNCHRONIZE, FALSE, tid);
    expect("access-open-terminate", strong != NULL, (long long)GetLastError());
    DWORD last = 0;
    expect("access-terminate-cancels", cancel_when_waiting(strong, &last), last);
    expect("access-thread-ends", finished(t, w), 0);
    expect("access-aborted", result_err == ERROR_OPERATION_ABORTED, result_err);
    CloseHandle(weak);
    CloseHandle(strong);
    CloseHandle(t);
    CloseHandle(r);
    CloseHandle(w);
    family("access", before);
}

static void fam_nt(void) {
    int before = failures;
    HANDLE r, w;
    CreatePipe(&r, &w, NULL, 0);
    target = r;
    nt_status = 0x7777;
    HANDLE t = CreateThread(NULL, 0, nt_read_thread, NULL, 0, NULL);
    Sleep(200);
    IOSB_ other = {0x5555, 0x5555}, own = {0x6666, 0x6666};
    NTSTATUS_ s = NtCancelSynchronousIoFile_(t, &other, &own);
    observe("nt-other-request-status", (unsigned long)s);
    observe("nt-other-request-iosb-status", (unsigned long)own.Status);
    observe("nt-other-request-iosb-information", (long long)own.Information);
    // The request to cancel is the blocked read's IO_STATUS_BLOCK.
    for (int i = 0; i < 250; i++) {
        own.Status = 0x6666;
        own.Information = 0x6666;
        s = NtCancelSynchronousIoFile_(t, &nt_iosb, &own);
        if (s == 0)
            break;
        Sleep(20);
    }
    expect("nt-cancel", s == 0, (unsigned long)s);
    observe("nt-cancel-iosb-status", (unsigned long)own.Status);
    observe("nt-cancel-iosb-information", (long long)own.Information);
    expect("nt-thread-ends", finished(t, w), 0);
    expect("nt-read-cancelled", (unsigned long)nt_status == 0xC0000120, (unsigned long)nt_status);
    observe("nt-read-iosb-status", (unsigned long)nt_iosb.Status);
    observe("nt-read-iosb-information", (long long)nt_iosb.Information);
    // Nothing waits now: NULL finds nothing.
    own.Status = 0x6666;
    s = NtCancelSynchronousIoFile_(t, NULL, &own);
    observe("nt-ended-thread-status", (unsigned long)s);
    CloseHandle(t);
    CloseHandle(r);
    CloseHandle(w);
    family("nt", before);
}

static void fam_cancelex(void) {
    int before = failures;
    HANDLE r, w;
    CreatePipe(&r, &w, NULL, 0);
    target = r;
    HANDLE t = spawn(read_thread);
    Sleep(200);
    BOOL ok = CancelIoEx(r, NULL);
    observe("cancelex-returned", ok);
    observe("cancelex-error", ok ? 0 : (long long)GetLastError());
    // If it did not reach the read, data ends it.
    if (WaitForSingleObject(t, 1000) != WAIT_OBJECT_0) {
        DWORD n;
        WriteFile(w, "x", 1, &n, NULL);
    }
    expect("cancelex-thread-ends", WaitForSingleObject(t, 5000) == WAIT_OBJECT_0, 0);
    observe("cancelex-read-ok", result_ok);
    observe("cancelex-read-error", result_err);
    CloseHandle(t);
    CloseHandle(r);
    CloseHandle(w);
    family("cancelex", before);
}

static HANDLE to_close;

static DWORD WINAPI close_thread(void *unused) {
    (void)unused;
    CloseHandle(to_close);
    return 0;
}

static void fam_close(void) {
    int before = failures;
    HANDLE r, w;
    CreatePipe(&r, &w, NULL, 0);
    target = r;
    to_close = r;
    HANDLE t = spawn(read_thread);
    Sleep(200);
    HANDLE c = CreateThread(NULL, 0, close_thread, NULL, 0, NULL);
    observe("close-returns-while-read-waits", WaitForSingleObject(c, 500) == WAIT_OBJECT_0);
    observe("close-read-still-waiting", WaitForSingleObject(t, 0) == WAIT_TIMEOUT);
    DWORD n;
    WriteFile(w, "xyz", 3, &n, NULL);
    expect("close-read-ends", WaitForSingleObject(t, 5000) == WAIT_OBJECT_0, 0);
    expect("close-closer-ends", WaitForSingleObject(c, 5000) == WAIT_OBJECT_0, 0);
    observe("close-read-ok", result_ok);
    observe("close-read-error", result_err);
    observe("close-read-bytes", result_bytes);
    CloseHandle(t);
    CloseHandle(c);
    CloseHandle(w);
    family("close", before);
}

static void fam_flush(void) {
    int before = failures;
    HANDLE f = CreateFileW(L"m9_cancel_sync.tmp", GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_NORMAL | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    expect("flush-open", f != INVALID_HANDLE_VALUE, (long long)GetLastError());
    DWORD n = 0;
    expect("flush-write", WriteFile(f, "durable", 7, &n, NULL) && n == 7, (long long)GetLastError());
    expect("flush", FlushFileBuffers(f), (long long)GetLastError());
    CloseHandle(f);
    family("flush", before);
}

void entry(void) {
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    NtReadFile_ = (read_fn)(void *)GetProcAddress(ntdll, "NtReadFile");
    NtCancelSynchronousIoFile_ = (cancel_sync_fn)(void *)GetProcAddress(ntdll, "NtCancelSynchronousIoFile");
    if (!NtReadFile_ || !NtCancelSynchronousIoFile_) {
        out("m9 cancel sync: missing ntdll export\n");
        ExitProcess(1);
    }
    fam_none();
    fam_read();
    fam_listen();
    fam_access();
    fam_nt();
    fam_cancelex();
    fam_close();
    fam_flush();
    out(failures ? "m9 cancel sync: fail\n" : "m9 cancel sync: pass\n");
    ExitProcess(failures);
}
