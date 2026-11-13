// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 step 1 (D266, D282): the pipe traffic of the m9_uring family,
// through asynchronous anonymous pipe ends. An asynchronous anonymous pipe is
// made the way CreatePipe makes a synchronous one, without the synchronous
// option: NtCreateNamedPipeFile relative to a \Device\NamedPipe\ handle with
// an empty name (the read end, the server), then NtOpenFile relative to the
// read end with an empty name (the write end, the client). Under minwine the
// requests run on the io_uring reactor (D257). Self-checking against
// Microsoft's ReadFile, WriteFile, GetOverlappedResult, CancelIoEx,
// ReadFileEx and GetQueuedCompletionStatus documentation and the native
// observations of D282; what the documentation leaves open is printed as
// "observe <name> <value>". Families:
// - pending: an overlapped read of an empty pipe pends (ERROR_IO_PENDING,
//   Internal STATUS_PENDING, its event clear, its buffer untouched) until a
//   write; it then completes with what one read returned; NtReadFile with no
//   ByteOffset pends too;
// - cancel: CancelIoEx of a pending read, by OVERLAPPED and for the whole
//   handle, and NtCancelIoFileEx: ERROR_OPERATION_ABORTED, STATUS_CANCELLED,
//   the buffer untouched;
// - eof: a pending read when the write end closes completes with
//   ERROR_BROKEN_PIPE; a read at the end of file fails the same way at once;
// The pipes have 4,096-byte quotas, as CreatePipe's: a zero quota buffers
// nothing on Windows (D283), which a Linux pipe cannot do.
// - broken: a write whose reader has closed fails ERROR_NO_DATA (232) at
//   once; a write pending when the reader closes ends ERROR_BROKEN_PIPE;
// - large: an overlapped write larger than the pipe's quota pends until the
//   reader drains it; every byte arrives in order;
// - apc: ReadFileEx's routine runs at an alertable wait with the count;
// - port: a pending read of a pipe end associated with a completion port
//   posts its packet with the key and the count;
// - stress: 10,000 overlapped write/read pairs of 64 bytes, each checked.
// The program prints "m9 uring pipe: pass" (or "fail") and exits with the
// number of failures.

#include "k32.h"

typedef LONG NTSTATUS_;
typedef struct {
    NTSTATUS_ Status;
    ULONG_PTR Information;
} IOSB_;
typedef struct {
    USHORT Length, MaximumLength;
    WCHAR *Buffer;
} USTR_;
typedef struct {
    ULONG Length;
    HANDLE RootDirectory;
    USTR_ *ObjectName;
    ULONG Attributes;
    void *SecurityDescriptor, *SecurityQualityOfService;
} OA_;

typedef NTSTATUS_(NTAPI *create_pipe_fn)(HANDLE *, ULONG, OA_ *, IOSB_ *, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG,
                                         ULONG, ULONG, ULONG, LARGE_INTEGER *);
typedef NTSTATUS_(NTAPI *open_fn)(HANDLE *, ULONG, OA_ *, IOSB_ *, ULONG, ULONG);
typedef NTSTATUS_(NTAPI *rw_fn)(HANDLE, HANDLE, void *, void *, IOSB_ *, void *, ULONG, LARGE_INTEGER *, ULONG *);
typedef NTSTATUS_(NTAPI *cancel_fn)(HANDLE, IOSB_ *, IOSB_ *);

static create_pipe_fn NtCreateNamedPipeFile_;
static open_fn NtOpenFile_;
static rw_fn NtReadFile_;
static cancel_fn NtCancelIoFileEx_;

#define STATUS_PENDING_ 0x103
#define OBJ_CASE_INSENSITIVE 0x40
#define STATUS_CANCELLED_ ((NTSTATUS_)0xC0000120)
#define STATUS_PIPE_BROKEN_ ((NTSTATUS_)0xC000014B)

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

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static WCHAR root_name[] = L"\\Device\\NamedPipe\\";
static WCHAR empty_name[] = L"";
static HANDLE root;

/// An asynchronous anonymous pipe: (read end, write end), or FALSE.
static BOOL async_pipe(HANDLE *r, HANDLE *w, ULONG quota) {
    USTR_ en = {0, 2, empty_name};
    OA_ oa;
    IOSB_ io;
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.RootDirectory = root;
    oa.ObjectName = &en;
    oa.Attributes = OBJ_CASE_INSENSITIVE;
    LARGE_INTEGER timeout;
    timeout.QuadPart = -1200000000LL;
    NTSTATUS_ s = NtCreateNamedPipeFile_(r, GENERIC_READ | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE, &oa, &io,
                                         FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_CREATE, 0, 0, 0, 0, 1, quota, quota,
                                         &timeout);
    if (s < 0) {
        fail("async-pipe-create", (ULONG)s);
        return FALSE;
    }
    oa.RootDirectory = *r;
    s = NtOpenFile_(w, GENERIC_WRITE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE,
                    FILE_NON_DIRECTORY_FILE);
    if (s < 0) {
        fail("async-pipe-open", (ULONG)s);
        CloseHandle(*r);
        return FALSE;
    }
    return TRUE;
}

static unsigned char buf[65536];
static unsigned char big[32768];

static void ov_init(OVERLAPPED *ov, HANDLE ev) {
    zero(ov, sizeof *ov);
    ov->hEvent = ev;
}

/// An overlapped write or read waited for to its end, with a fresh
/// OVERLAPPED.
static BOOL wr(HANDLE h, const void *p, DWORD len, DWORD *n, HANDLE ev) {
    OVERLAPPED o;
    ov_init(&o, ev);
    if (WriteFile(h, p, len, n, &o))
        return TRUE;
    return GetLastError() == ERROR_IO_PENDING && GetOverlappedResult(h, &o, n, TRUE);
}

static BOOL rd(HANDLE h, void *p, DWORD len, DWORD *n, HANDLE ev) {
    OVERLAPPED o;
    ov_init(&o, ev);
    if (ReadFile(h, p, len, n, &o))
        return TRUE;
    return GetLastError() == ERROR_IO_PENDING && GetOverlappedResult(h, &o, n, TRUE);
}

static void pending(HANDLE ev) {
    int before = failures;
    HANDLE r, w;
    if (!async_pipe(&r, &w, 4096))
        return;
    expect("pending-type", GetFileType(r) == FILE_TYPE_PIPE && GetFileType(w) == FILE_TYPE_PIPE, GetFileType(r));
    OVERLAPPED ov, wov;
    ov_init(&ov, ev);
    for (int i = 0; i < 16; i++)
        buf[i] = 0xEE;
    DWORD n = 0;
    BOOL ok = ReadFile(r, buf, 16, &n, &ov);
    expect("pending-read-pends", !ok && GetLastError() == ERROR_IO_PENDING, ok ? -1 : (long long)GetLastError());
    expect("pending-internal", ov.Internal == STATUS_PENDING_, (long long)ov.Internal);
    expect("pending-event-clear", WaitForSingleObject(ev, 100) == WAIT_TIMEOUT, 0);
    expect("pending-buffer-untouched", buf[0] == 0xEE, buf[0]);
    ok = GetOverlappedResult(r, &ov, &n, FALSE);
    expect("pending-incomplete", !ok && GetLastError() == ERROR_IO_INCOMPLETE, GetLastError());
    // A write completes the read with what was written.
    HANDLE wev = CreateEventW(0, TRUE, FALSE, 0);
    ov_init(&wov, wev);
    ok = WriteFile(w, "data!", 5, &n, &wov);
    if (!ok) {
        expect("pending-write", GetLastError() == ERROR_IO_PENDING, GetLastError());
        ok = GetOverlappedResult(w, &wov, &n, TRUE);
    }
    expect("pending-write-done", ok && n == 5, n);
    ok = GetOverlappedResult(r, &ov, &n, TRUE);
    expect("pending-read-done", ok && n == 5 && buf[0] == 'd' && buf[4] == '!', n);
    expect("pending-read-status", ov.Internal == 0 && ov.InternalHigh == 5, (long long)ov.Internal);
    // NtReadFile with no ByteOffset on an asynchronous pipe pends too.
    IOSB_ io;
    zero(&io, sizeof io);
    ResetEvent(ev);
    NTSTATUS_ s = NtReadFile_(r, ev, 0, 0, &io, buf, 16, 0, 0);
    expect("pending-nt-read-pends", s == STATUS_PENDING_, (ULONG)s);
    ok = wr(w, "xy", 2, &n, wev);
    expect("pending-nt-write", ok, GetLastError());
    expect("pending-nt-read-wait", WaitForSingleObject(ev, 5000) == WAIT_OBJECT_0, 0);
    expect("pending-nt-read-iosb", io.Status == 0 && io.Information == 2, (long long)io.Information);
    // A read of more than is there returns what one read got.
    ok = wr(w, "abc", 3, &n, wev) && rd(r, buf, 100, &n, ev);
    expect("pending-short-read", ok && n == 3, n);
    CloseHandle(wev);
    CloseHandle(r);
    CloseHandle(w);
    family("pending", before);
}

static void cancel(HANDLE ev) {
    int before = failures;
    HANDLE r, w;
    if (!async_pipe(&r, &w, 4096))
        return;
    for (int round = 0; round < 3; round++) {
        OVERLAPPED ov;
        ov_init(&ov, ev);
        for (int i = 0; i < 16; i++)
            buf[i] = 0xEE;
        DWORD n = 0;
        BOOL ok = ReadFile(r, buf, 16, &n, &ov);
        expect("cancel-pends", !ok && GetLastError() == ERROR_IO_PENDING, GetLastError());
        if (round == 0)
            ok = CancelIoEx(r, &ov);
        else if (round == 1)
            ok = CancelIoEx(r, 0);
        else
            ok = CancelIo(r);
        expect("cancel-call", ok, GetLastError());
        ok = GetOverlappedResult(r, &ov, &n, TRUE);
        expect("cancel-result", !ok && GetLastError() == ERROR_OPERATION_ABORTED, GetLastError());
        expect("cancel-internal", ov.Internal == (ULONG_PTR)(ULONG)STATUS_CANCELLED_, (long long)ov.Internal);
        expect("cancel-buffer-untouched", buf[0] == 0xEE, buf[0]);
    }
    // NtCancelIoFileEx: the cancel has its own status block; the request
    // ends with its own.
    IOSB_ io, cio;
    zero(&io, sizeof io);
    zero(&cio, sizeof cio);
    ResetEvent(ev);
    NTSTATUS_ s = NtReadFile_(r, ev, 0, 0, &io, buf, 16, 0, 0);
    expect("cancel-nt-pends", s == STATUS_PENDING_, (ULONG)s);
    s = NtCancelIoFileEx_(r, &io, &cio);
    expect("cancel-nt-call", s == 0 && cio.Status == 0, (ULONG)s);
    expect("cancel-nt-wait", WaitForSingleObject(ev, 5000) == WAIT_OBJECT_0, 0);
    expect("cancel-nt-iosb", io.Status == STATUS_CANCELLED_ && io.Information == 0, (ULONG)io.Status);
    // Nothing pending: not found.
    s = NtCancelIoFileEx_(r, &io, &cio);
    expect("cancel-nt-not-found", (ULONG)s == 0xC0000225, (ULONG)s);
    // The pipe still works after the cancels.
    DWORD n = 0;
    HANDLE wev = CreateEventW(0, TRUE, FALSE, 0);
    BOOL ok = wr(w, "ok", 2, &n, wev) && rd(r, buf, 16, &n, ev);
    expect("cancel-after", ok && n == 2 && buf[0] == 'o', n);
    CloseHandle(wev);
    CloseHandle(r);
    CloseHandle(w);
    family("cancel", before);
}

static void eof(HANDLE ev) {
    int before = failures;
    HANDLE r, w;
    if (!async_pipe(&r, &w, 4096))
        return;
    OVERLAPPED ov;
    ov_init(&ov, ev);
    DWORD n = 0;
    BOOL ok = ReadFile(r, buf, 16, &n, &ov);
    expect("eof-pends", !ok && GetLastError() == ERROR_IO_PENDING, GetLastError());
    CloseHandle(w);
    ok = GetOverlappedResult(r, &ov, &n, TRUE);
    expect("eof-pending-read", !ok && GetLastError() == ERROR_BROKEN_PIPE, GetLastError());
    expect("eof-internal", ov.Internal == (ULONG_PTR)(ULONG)STATUS_PIPE_BROKEN_, (long long)ov.Internal);
    // At the end of file: the same error at once, not pending (observed,
    // D283).
    ov_init(&ov, ev);
    SetLastError(0);
    ok = ReadFile(r, buf, 16, &n, &ov);
    DWORD e = GetLastError();
    expect("eof-read-at-end", !ok && e == ERROR_BROKEN_PIPE, e);
    if (!ok && e == ERROR_IO_PENDING)
        GetOverlappedResult(r, &ov, &n, TRUE);
    CloseHandle(r);
    family("eof", before);
}

static void broken(HANDLE ev) {
    int before = failures;
    HANDLE r, w;
    if (!async_pipe(&r, &w, 4096))
        return;
    CloseHandle(r);
    OVERLAPPED ov;
    ov_init(&ov, ev);
    DWORD n = 0;
    SetLastError(0);
    BOOL ok = WriteFile(w, "x", 1, &n, &ov);
    DWORD e = GetLastError();
    // At once, not pending (observed, D283).
    expect("broken-write", !ok && e == ERROR_NO_DATA, e);
    if (!ok && e == ERROR_IO_PENDING)
        GetOverlappedResult(w, &ov, &n, TRUE);
    CloseHandle(w);
    // A write already pending when the reader closes ends with
    // ERROR_BROKEN_PIPE (observed, D283).
    if (async_pipe(&r, &w, 4096)) {
        ov_init(&ov, ev);
        ok = WriteFile(w, big, 20000, &n, &ov);
        expect("broken-pending-write-pends", !ok && GetLastError() == ERROR_IO_PENDING, GetLastError());
        CloseHandle(r);
        ok = GetOverlappedResult(w, &ov, &n, TRUE);
        expect("broken-pending-write", !ok && GetLastError() == ERROR_BROKEN_PIPE, GetLastError());
        CloseHandle(w);
    }
    family("broken", before);
}

static void large(HANDLE ev) {
    int before = failures;
    HANDLE r, w;
    if (!async_pipe(&r, &w, 4096))
        return;
    for (DWORD i = 0; i < sizeof big; i++)
        big[i] = (unsigned char)(i * 13 + 1);
    HANDLE wev = CreateEventW(0, TRUE, FALSE, 0);
    OVERLAPPED wov;
    ov_init(&wov, wev);
    DWORD n = 0;
    BOOL ok = WriteFile(w, big, 20000, &n, &wov);
    expect("large-write-pends", !ok && GetLastError() == ERROR_IO_PENDING, ok ? -1 : (long long)GetLastError());
    expect("large-write-waits", WaitForSingleObject(wev, 100) == WAIT_TIMEOUT, 0);
    DWORD total = 0;
    int reads = 0, same = 1;
    while (total < 20000 && reads < 1000) {
        ok = rd(r, buf + total, 8192, &n, ev);
        if (!ok) {
            fail("large-read", GetLastError());
            break;
        }
        total += n;
        reads++;
    }
    for (DWORD i = 0; i < total; i++)
        same = same && buf[i] == big[i];
    expect("large-total", total == 20000, total);
    expect("large-bytes", same, 0);
    expect("large-several-reads", reads > 1, reads);
    ok = GetOverlappedResult(w, &wov, &n, TRUE);
    expect("large-write-done", ok && n == 20000, n);
    CloseHandle(wev);
    CloseHandle(r);
    CloseHandle(w);
    family("large", before);
}

static DWORD apc_count, apc_error, apc_calls;
static OVERLAPPED *apc_ov;

static void WINAPI routine(DWORD error, DWORD count, OVERLAPPED *ov) {
    apc_error = error;
    apc_count = count;
    apc_ov = ov;
    apc_calls++;
}

static void apc(void) {
    int before = failures;
    HANDLE r, w;
    if (!async_pipe(&r, &w, 4096))
        return;
    static OVERLAPPED ov;
    zero(&ov, sizeof ov);
    BOOL ok = ReadFileEx(r, buf, 16, &ov, routine);
    expect("apc-read", ok, GetLastError());
    expect("apc-not-yet", SleepEx(50, TRUE) == 0 && apc_calls == 0, apc_calls);
    DWORD n = 0;
    HANDLE wev = CreateEventW(0, TRUE, FALSE, 0);
    ok = wr(w, "apc!", 4, &n, wev);
    expect("apc-write", ok, GetLastError());
    DWORD slept = SleepEx(5000, TRUE);
    expect("apc-ran", slept == WAIT_IO_COMPLETION && apc_calls == 1, slept);
    expect("apc-args", apc_error == 0 && apc_count == 4 && apc_ov == &ov && buf[0] == 'a', apc_count);
    CloseHandle(wev);
    CloseHandle(r);
    CloseHandle(w);
    family("apc", before);
}

static void port(HANDLE ev) {
    int before = failures;
    HANDLE r, w;
    if (!async_pipe(&r, &w, 4096))
        return;
    HANDLE p = CreateIoCompletionPort(r, 0, 0x1234, 1);
    expect("port-create", p != 0, GetLastError());
    OVERLAPPED ov;
    ov_init(&ov, 0);
    DWORD n = 0;
    BOOL ok = ReadFile(r, buf, 16, &n, &ov);
    expect("port-pends", !ok && GetLastError() == ERROR_IO_PENDING, GetLastError());
    ULONG_PTR key = 0;
    OVERLAPPED *got = 0;
    ok = GetQueuedCompletionStatus(p, &n, &key, &got, 0);
    expect("port-empty", !ok && GetLastError() == WAIT_TIMEOUT && got == 0, GetLastError());
    HANDLE wev = CreateEventW(0, TRUE, FALSE, 0);
    expect("port-write", wr(w, "port", 4, &n, wev), GetLastError());
    ok = GetQueuedCompletionStatus(p, &n, &key, &got, 5000);
    expect("port-packet", ok && n == 4 && key == 0x1234 && got == &ov, n);
    CloseHandle(wev);
    CloseHandle(r);
    CloseHandle(w);
    CloseHandle(p);
    (void)ev;
    family("port", before);
}

static void stress(HANDLE ev) {
    int before = failures;
    HANDLE r, w;
    if (!async_pipe(&r, &w, 4096))
        return;
    HANDLE wev = CreateEventW(0, TRUE, FALSE, 0);
    int pended = 0;
    for (DWORD i = 0; i < 10000 && failures - before < 5; i++) {
        OVERLAPPED ov;
        ov_init(&ov, ev);
        DWORD n = 0;
        // The read first: it pends until the write.
        BOOL rok = ReadFile(r, buf, 64, &n, &ov);
        if (!rok && GetLastError() == ERROR_IO_PENDING)
            pended++;
        else if (!rok) {
            fail("stress-read", GetLastError());
            break;
        }
        for (int k = 0; k < 64; k++)
            big[k] = (unsigned char)(i + k);
        BOOL wok = wr(w, big, 64, &n, wev);
        if (!wok || n != 64) {
            fail("stress-write", i);
            break;
        }
        if (!GetOverlappedResult(r, &ov, &n, TRUE) || n != 64) {
            fail("stress-read-done", i);
            break;
        }
        for (int k = 0; k < 64; k++)
            if (buf[k] != (unsigned char)(i + k)) {
                fail("stress-bytes", i);
                break;
            }
    }
    expect("stress-pended", pended > 0, pended);
    observe("stress-reads-pended-of-10000", pended);
    CloseHandle(wev);
    CloseHandle(r);
    CloseHandle(w);
    family("stress", before);
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    NtCreateNamedPipeFile_ = (create_pipe_fn)(void *)GetProcAddress(nt, "NtCreateNamedPipeFile");
    NtOpenFile_ = (open_fn)(void *)GetProcAddress(nt, "NtOpenFile");
    NtReadFile_ = (rw_fn)(void *)GetProcAddress(nt, "NtReadFile");
    NtCancelIoFileEx_ = (cancel_fn)(void *)GetProcAddress(nt, "NtCancelIoFileEx");
    if (!NtCreateNamedPipeFile_ || !NtOpenFile_ || !NtReadFile_ || !NtCancelIoFileEx_) {
        out("m9 uring pipe: fail (ntdll exports)\n");
        ExitProcess(1);
    }
    USTR_ rn = {sizeof root_name - 2, sizeof root_name, root_name};
    OA_ oa;
    IOSB_ io;
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.ObjectName = &rn;
    oa.Attributes = OBJ_CASE_INSENSITIVE;
    NTSTATUS_ s = NtOpenFile_(&root, GENERIC_READ | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    if (s < 0) {
        fail("open-pipe-root", (ULONG)s);
        out("m9 uring pipe: fail\n");
        ExitProcess(failures);
    }
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    pending(ev);
    cancel(ev);
    eof(ev);
    broken(ev);
    large(ev);
    apc();
    port(ev);
    stress(ev);
    CloseHandle(root);
    out(failures ? "m9 uring pipe: fail\n" : "m9 uring pipe: pass\n");
    ExitProcess(failures);
}
