// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 fix (D285): an observation-only probe of a pipe write larger
// than the pipe's free quota, on native Windows. It makes no verdict and has
// no golden: every line is "observe <name> <value>" (values in decimal,
// NTSTATUS values in hex). The values settle what Microsoft's documentation
// leaves open, for anonymous pipes (CreatePipe, and asynchronous ends made
// with NtCreateNamedPipeFile) and named pipes (byte and message type),
// synchronous and overlapped writers:
// - drain: a write of N bytes (N = Q/2, Q, Q+1, Q+1024, 2Q, 10,000 and
//   1 MB for a quota Q of 4,096) completes at once or pends; while it pends,
//   the reader's PeekNamedPipe available count, the pending OVERLAPPED's
//   InternalHigh and the two ends' FilePipeLocalInformation; the reader then
//   reads in fixed chunks and, after each one, the probe checks whether the
//   write has completed ("done-after": the bytes read when it first was,
//   -1 for never); the write's final status and count; every byte checked
//   in order;
// - close: the reader closes with the write pending (after reading nothing,
//   or part of it): the write's status, error and count;
// - cancel: CancelIoEx of a pending write (after reading nothing, or part):
//   its status and count, then what the reader can still read, and where a
//   later write's bytes land;
// - disconnect: DisconnectNamedPipe with a client write pending;
// - nowait: PIPE_NOWAIT writes larger than the free quota, and ones that
//   fit, on synchronous and overlapped handles, byte and message pipes;
// - credit: a write while the reader has a read pending;
// - quotas: other quotas (0, 1,000), asymmetric inbound and outbound quotas;
// - order: two messages pending one after the other; two threads writing
//   messages through one synchronous handle (whether messages interleave).
//
// No call here blocks without a bound: every wait has a timeout, a blocking
// call runs on a thread waited for with a timeout, and a reader's
// synchronous read is made only when PeekNamedPipe reports data. The
// program prints "m9 pipe quota probe: done" and exits 0.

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
typedef NTSTATUS_(NTAPI *qif_fn)(HANDLE, IOSB_ *, void *, ULONG, ULONG);
typedef NTSTATUS_(NTAPI *last_fn)(void);

static create_pipe_fn NtCreateNamedPipeFile_;
static open_fn NtOpenFile_;
static qif_fn NtQueryInformationFile_;
static last_fn RtlGetLastNtStatus_;
typedef BOOL(WINAPI *csio_fn)(HANDLE);
/// CancelSynchronousIo, looked up so a runtime without it still runs the
/// rest of the probe.
static csio_fn CancelSynchronousIo_;

static BOOL cancel_sync(HANDLE thread) {
    if (!CancelSynchronousIo_) {
        SetLastError(ERROR_CALL_NOT_IMPLEMENTED);
        return FALSE;
    }
    return CancelSynchronousIo_(thread);
}

#define OBJ_CASE_INSENSITIVE_ 0x40
#define MB (1024 * 1024)

static unsigned char *src;  // the pattern, 2 MB
static unsigned char *dst;  // a reader's buffer, 1 MB
static unsigned char info[64];
static DWORD pid;
static int serial;

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

static void observe_hex(const char *what, unsigned long long v) {
    out("observe ");
    out(what);
    out(" ");
    hex(v);
    out("\n");
}

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

/// "<a>-<b>" into a static buffer (one at a time).
static char name_buf[160];
static const char *nm(const char *a, const char *b) {
    int n = 0;
    while (*a && n < 100)
        name_buf[n++] = *a++;
    name_buf[n++] = '-';
    while (*b && n < 158)
        name_buf[n++] = *b++;
    name_buf[n] = 0;
    return name_buf;
}

static void observe2(const char *a, const char *b, long long v) {
    observe(nm(a, b), v);
}

/// The result of a Win32 call: "<a>-<b> ok|fail err=E nt=S".
static void observe_call(const char *a, const char *b, BOOL ok) {
    DWORD e = GetLastError();
    NTSTATUS_ s = RtlGetLastNtStatus_();
    out("observe ");
    out(nm(a, b));
    out(ok ? " ok err=" : " fail err=");
    dec(ok ? 0 : e);
    out(" nt=");
    hex((ULONG)s);
    out("\n");
}

static void mkname(WCHAR *d, const char *tag) {
    const char *p = "\\\\.\\pipe\\m9pq-";
    int n = 0;
    while (*p)
        d[n++] = (WCHAR)*p++;
    char t[16];
    int k = 0;
    DWORD v = pid * 1000 + (DWORD)serial++;
    do {
        t[k++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (k)
        d[n++] = (WCHAR)t[--k];
    d[n++] = '-';
    while (*tag)
        d[n++] = (WCHAR)*tag++;
    d[n] = 0;
}

static HANDLE new_event(void) {
    return CreateEventW(0, TRUE, FALSE, 0);
}

static void ov_init(OVERLAPPED *o, HANDLE ev) {
    zero(o, sizeof *o);
    ResetEvent(ev);
    o->hEvent = ev;
}

static ULONG u32_at(const unsigned char *p, int at) {
    return (ULONG)p[at] | ((ULONG)p[at + 1] << 8) | ((ULONG)p[at + 2] << 16) | ((ULONG)p[at + 3] << 24);
}

/// A pipe of one kind: `r` reads what `w` writes.
typedef struct {
    HANDLE r, w;
    int named;   // a named pipe (the client writes, the server reads)
    int msg;     // message type, message read mode at the reader
    int sync_r;  // the reader is synchronous
    int sync_w;  // the writer is synchronous
} P;

static WCHAR root_name[] = L"\\Device\\NamedPipe\\";
static WCHAR empty_name[] = L"";
static HANDLE pipe_root;

/// An anonymous pipe with asynchronous ends (NtCreateNamedPipeFile).
static BOOL async_anon(P *p, ULONG quota) {
    zero(p, sizeof *p);
    USTR_ en = {0, 2, empty_name};
    OA_ oa;
    IOSB_ io;
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.RootDirectory = pipe_root;
    oa.ObjectName = &en;
    oa.Attributes = OBJ_CASE_INSENSITIVE_;
    LARGE_INTEGER timeout;
    timeout.QuadPart = -1200000000LL;
    NTSTATUS_ s = NtCreateNamedPipeFile_(&p->r, GENERIC_READ | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE, &oa, &io,
                                         FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_CREATE, 0, 0, 0, 0, 1, quota, quota,
                                         &timeout);
    if (s < 0) {
        observe_hex("async-anon-create", (ULONG)s);
        return FALSE;
    }
    oa.RootDirectory = p->r;
    s = NtOpenFile_(&p->w, GENERIC_WRITE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, &oa, &io,
                    FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_NON_DIRECTORY_FILE);
    if (s < 0) {
        observe_hex("async-anon-open", (ULONG)s);
        CloseHandle(p->r);
        return FALSE;
    }
    return TRUE;
}

static BOOL sync_anon(P *p, DWORD quota) {
    zero(p, sizeof *p);
    p->sync_r = p->sync_w = 1;
    if (!CreatePipe(&p->r, &p->w, 0, quota)) {
        observe("create-pipe-err", GetLastError());
        return FALSE;
    }
    return TRUE;
}

/// A named pipe: an overlapped server that reads (inbound quota `inq`) and
/// a client that writes (synchronous if `sync_w`); both directions open.
static BOOL named(P *p, int msg, int sync_w, DWORD inq, DWORD outq) {
    zero(p, sizeof *p);
    WCHAR name[96];
    mkname(name, msg ? "msg" : "byte");
    DWORD mode = msg ? PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE : PIPE_TYPE_BYTE;
    p->r = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, mode | PIPE_WAIT, 1, outq, inq, 0, 0);
    if (p->r == INVALID_HANDLE_VALUE) {
        observe("create-named-err", GetLastError());
        return FALSE;
    }
    p->w = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, sync_w ? 0 : FILE_FLAG_OVERLAPPED, 0);
    if (p->w == INVALID_HANDLE_VALUE) {
        observe("create-client-err", GetLastError());
        CloseHandle(p->r);
        return FALSE;
    }
    OVERLAPPED o;
    HANDLE ev = new_event();
    ov_init(&o, ev);
    ConnectNamedPipe(p->r, &o);  // ERROR_PIPE_CONNECTED
    CloseHandle(ev);
    p->named = 1;
    p->msg = msg;
    p->sync_w = sync_w;
    return TRUE;
}

static void close_pipe(P *p) {
    if (p->r)
        CloseHandle(p->r);
    if (p->w)
        CloseHandle(p->w);
    p->r = p->w = 0;
}

/// PeekNamedPipe's available count, -1 when it fails.
static long long avail_of(HANDLE h) {
    DWORD avail = 0;
    if (!PeekNamedPipe(h, 0, 0, 0, &avail, 0))
        return -1;
    return avail;
}

/// FilePipeLocalInformation's ReadDataAvailable and WriteQuotaAvailable.
static void local_words(const char *tag, const char *end, HANDLE h) {
    IOSB_ io;
    zero(info, sizeof info);
    NTSTATUS_ s = NtQueryInformationFile_(h, &io, info, 40, 24);
    char t[96];
    int n = 0;
    while (*tag && n < 60)
        t[n++] = *tag++;
    t[n++] = '-';
    while (*end && n < 90)
        t[n++] = *end++;
    t[n] = 0;
    if (s < 0) {
        observe_hex(nm(t, "local-status"), (ULONG)s);
        return;
    }
    observe2(t, "read-available", u32_at(info, 20));
    observe2(t, "write-quota-available", u32_at(info, 28));
}

// --- The synchronous writer thread -------------------------------------

static volatile struct {
    HANDLE h;
    const void *p;
    DWORD n;
    BOOL ok;
    DWORD err;
    DWORD done;
} sw;

static DWORD WINAPI sync_writer(void *x) {
    (void)x;
    DWORD done = 0;
    BOOL ok = WriteFile(sw.h, sw.p, sw.n, &done, 0);
    sw.err = ok ? 0 : GetLastError();
    sw.done = done;
    sw.ok = ok;
    return 0;
}

/// A write in progress: overlapped (its OVERLAPPED) or a thread's.
typedef struct {
    P *p;
    OVERLAPPED o;
    HANDLE ev;
    HANDLE thread;
    BOOL started_ok;
    DWORD started_err;
} W;

static void start_write(const char *tag, W *w, P *p, const void *data, DWORD n) {
    zero(w, sizeof *w);
    w->p = p;
    if (p->sync_w) {
        sw.h = p->w;
        sw.p = data;
        sw.n = n;
        sw.ok = FALSE;
        sw.err = 0xFFFFFFFF;
        sw.done = 0;
        w->thread = CreateThread(0, 0, sync_writer, 0, 0, 0);
        return;
    }
    w->ev = new_event();
    ov_init(&w->o, w->ev);
    DWORD got = 0;
    BOOL ok = WriteFile(p->w, data, n, &got, &w->o);
    DWORD e = GetLastError();
    w->started_ok = ok;
    w->started_err = ok ? 0 : e;
    out("observe ");
    out(nm(tag, "start"));
    if (ok) {
        out(" ok n=");
        dec(got);
        out("\n");
    } else if (e == ERROR_IO_PENDING) {
        out(" pending\n");
    } else {
        out(" fail err=");
        dec(e);
        out("\n");
    }
}

/// Has the write completed (waiting at most `ms`)?
static int write_done(W *w, DWORD ms) {
    if (w->thread)
        return WaitForSingleObject(w->thread, ms) == WAIT_OBJECT_0;
    if (w->started_ok || w->started_err != ERROR_IO_PENDING)
        return 1;
    return WaitForSingleObject(w->ev, ms) == WAIT_OBJECT_0;
}

/// The write's result, once done (or "not done").
static void write_result(const char *tag, W *w) {
    if (!write_done(w, 0)) {
        observe(nm(tag, "result-not-done"), 1);
        return;
    }
    if (w->thread) {
        out("observe ");
        out(nm(tag, "result"));
        out(sw.ok ? " ok err=0" : " fail err=");
        if (!sw.ok)
            dec(sw.err);
        out(" n=");
        dec(sw.done);
        out("\n");
        return;
    }
    if (w->started_ok || w->started_err != ERROR_IO_PENDING) {
        observe(nm(tag, "result-at-start"), w->started_ok);
        return;
    }
    DWORD n = 0;
    BOOL ok = GetOverlappedResult(w->p->w, &w->o, &n, FALSE);
    DWORD e = GetLastError();
    out("observe ");
    out(nm(tag, "result"));
    out(ok ? " ok err=0" : " fail err=");
    if (!ok)
        dec(e);
    out(" n=");
    dec(n);
    out(" internal=");
    hex((ULONG)w->o.Internal);
    out(" high=");
    dec((long long)w->o.InternalHigh);
    out("\n");
}

/// Ends a write that is still running: cancel it (overlapped) or close the
/// writer's handle's reader so the thread returns; then frees it.
static void finish_write(W *w) {
    if (w->thread) {
        if (WaitForSingleObject(w->thread, 0) != WAIT_OBJECT_0) {
            cancel_sync(w->thread);
            if (WaitForSingleObject(w->thread, 2000) != WAIT_OBJECT_0) {
                if (w->p->r) {
                    CloseHandle(w->p->r);
                    w->p->r = 0;
                }
                if (WaitForSingleObject(w->thread, 2000) != WAIT_OBJECT_0)
                    observe("writer-thread-stuck", 1);
            }
        }
        CloseHandle(w->thread);
        w->thread = 0;
        return;
    }
    if (w->ev) {
        if (!write_done(w, 0)) {
            CancelIoEx(w->p->w, &w->o);
            WaitForSingleObject(w->ev, 2000);
        }
        CloseHandle(w->ev);
        w->ev = 0;
    }
}

// --- The reader --------------------------------------------------------

static HANDLE rev;

/// One read of at most `len` bytes from the reader: the count (>= 0), with
/// `*more` set for ERROR_MORE_DATA; -1 when nothing could be read (an
/// error, or no data within 2 s; `*err` the error).
static long long read_once(P *p, DWORD len, int *more, DWORD *err) {
    *more = 0;
    *err = 0;
    DWORD n = 0;
    if (p->sync_r) {
        for (int i = 0; i < 200; i++) {
            long long a = avail_of(p->r);
            if (a != 0)
                break;
            Sleep(10);
        }
        if (avail_of(p->r) <= 0) {
            *err = 0xFFFFFFFF;
            return -1;
        }
        if (ReadFile(p->r, dst, len, &n, 0))
            return n;
        *err = GetLastError();
        if (*err == ERROR_MORE_DATA) {
            *more = 1;
            return n;
        }
        return -1;
    }
    OVERLAPPED o;
    ov_init(&o, rev);
    if (!ReadFile(p->r, dst, len, &n, &o)) {
        DWORD e = GetLastError();
        if (e == ERROR_MORE_DATA) {
            GetOverlappedResult(p->r, &o, &n, FALSE);
            *more = 1;
            return n;
        }
        if (e != ERROR_IO_PENDING) {
            *err = e;
            return -1;
        }
        if (WaitForSingleObject(rev, 2000) != WAIT_OBJECT_0) {
            CancelIoEx(p->r, &o);
            GetOverlappedResult(p->r, &o, &n, TRUE);
            *err = ERROR_TIMEOUT;
            return -1;
        }
    }
    if (GetOverlappedResult(p->r, &o, &n, FALSE))
        return n;
    *err = GetLastError();
    if (*err == ERROR_MORE_DATA) {
        *more = 1;
        return n;
    }
    return -1;
}

static long long mismatches;

/// Reads up to `n` bytes in chunks of `chunk`, checking each byte against
/// the pattern from `base`; returns the bytes read; `*done_after` the bytes
/// read when the write was first seen complete (-1 never).
static long long drain(P *p, W *w, DWORD n, DWORD chunk, DWORD base, long long *done_after, DWORD *last_err) {
    long long total = 0;
    *done_after = write_done(w, 0) ? 0 : -1;
    *last_err = 0;
    for (int i = 0; total < n && i < 4096; i++) {
        DWORD want = chunk;
        if ((long long)want > n - total)
            want = (DWORD)(n - total);
        int more;
        DWORD err;
        long long got = read_once(p, want, &more, &err);
        if (got < 0) {
            *last_err = err;
            break;
        }
        for (long long k = 0; k < got; k++)
            if (dst[k] != src[base + total + k])
                mismatches++;
        total += got;
        if (*done_after < 0 && write_done(w, 20))
            *done_after = total;
        if (got == 0 && !more)
            break;
    }
    if (*done_after < 0 && write_done(w, 1000))
        *done_after = -2;  // done only after the reads ended
    return total;
}

/// The core scenario: write `n` bytes, look while it may pend, drain it in
/// `chunk`-byte reads, report.
static void scenario(const char *tag, P *p, DWORD n, DWORD chunk) {
    W w;
    mismatches = 0;
    start_write(tag, &w, p, src, n);
    observe2(tag, "pending-at-200", !write_done(&w, 200));
    observe2(tag, "peek-available", avail_of(p->r));
    if (!w.thread && !write_done(&w, 0))
        observe2(tag, "pending-internal-high", (long long)w.o.InternalHigh);
    local_words(tag, "reader", p->r);
    // A synchronous handle's query waits behind its write in progress (the
    // I/O of a synchronous file object is serialized): skip it then.
    if (!p->sync_w || write_done(&w, 0))
        local_words(tag, "writer", p->w);
    else
        observe2(tag, "writer-query-skipped", 1);
    long long done_after;
    DWORD err;
    long long total = drain(p, &w, n, chunk, 0, &done_after, &err);
    observe2(tag, "done-after", done_after);
    observe2(tag, "read-total", total);
    if (err)
        observe2(tag, "read-last-err", err);
    observe2(tag, "mismatches", mismatches);
    write_result(tag, &w);
    finish_write(&w);
}

/// The reader closes with the write pending, after reading `pre` bytes.
static void close_scenario(const char *tag, P *p, DWORD n, DWORD pre) {
    W w;
    start_write(tag, &w, p, src, n);
    observe2(tag, "pending-at-200", !write_done(&w, 200));
    long long got = 0;
    if (pre) {
        int more;
        DWORD err;
        got = read_once(p, pre, &more, &err);
    }
    observe2(tag, "pre-read", got);
    observe2(tag, "pending-after-pre", !write_done(&w, 100));
    CloseHandle(p->r);
    p->r = 0;
    observe2(tag, "done-after-close", write_done(&w, 2000));
    write_result(tag, &w);
    // A write after the reader's close (on a synchronous handle only once
    // the first write has returned: it would wait behind it).
    if (p->sync_w && !write_done(&w, 0)) {
        observe2(tag, "write-after-close-skipped", 1);
        finish_write(&w);
        return;
    }
    finish_write(&w);
    if (!p->sync_w) {
        OVERLAPPED o;
        HANDLE ev = new_event();
        ov_init(&o, ev);
        DWORD k = 0;
        BOOL ok = WriteFile(p->w, src, 10, &k, &o);
        if (!ok && GetLastError() == ERROR_IO_PENDING) {
            WaitForSingleObject(ev, 2000);
            ok = GetOverlappedResult(p->w, &o, &k, FALSE);
        }
        observe_call(tag, "write-after-close", ok);
        CloseHandle(ev);
    } else {
        DWORD k = 0;
        observe_call(tag, "write-after-close", WriteFile(p->w, src, 10, &k, 0));
    }
}

static volatile struct {
    HANDLE h;
    HANDLE thread;
    BOOL ok;
} mw;

static DWORD WINAPI marker_writer(void *x) {
    DWORD k = 0;
    mw.ok = WriteFile(mw.h, x, 6, &k, 0);
    return 0;
}

/// CancelIoEx of a pending write after the reader read `pre` bytes; then
/// what the reader can still read, and a later write.
static void cancel_scenario(const char *tag, P *p, DWORD n, DWORD pre) {
    W w;
    start_write(tag, &w, p, src, n);
    observe2(tag, "pending-at-200", !write_done(&w, 200));
    long long got = 0;
    if (pre) {
        int more;
        DWORD err;
        got = read_once(p, pre, &more, &err);
    }
    observe2(tag, "pre-read", got);
    if (w.thread) {
        observe_call(tag, "cancel", cancel_sync(w.thread));
    } else {
        observe_call(tag, "cancel", CancelIoEx(p->w, &w.o));
    }
    observe2(tag, "done-after-cancel", write_done(&w, 2000));
    write_result(tag, &w);
    observe2(tag, "peek-after-cancel", avail_of(p->r));
    // A marker write: does it land after the cancelled write's rest?
    DWORD k = 0;
    static const char marker[] = "MARKER";
    if (p->sync_w) {
        // On a thread: a synchronous write waits behind the cancelled one if
        // that one still runs.
        mw.h = p->w;
        mw.ok = FALSE;
        HANDLE t = CreateThread(0, 0, marker_writer, (void *)marker, 0, 0);
        int done = WaitForSingleObject(t, 2000) == WAIT_OBJECT_0;
        observe2(tag, "marker-write-returned", done);
        if (done)
            observe2(tag, "marker-write-ok", mw.ok);
        mw.thread = t;
    } else {
        OVERLAPPED o;
        HANDLE ev = new_event();
        ov_init(&o, ev);
        BOOL ok = WriteFile(p->w, marker, 6, &k, &o);
        if (!ok && GetLastError() == ERROR_IO_PENDING) {
            WaitForSingleObject(ev, 2000);
            ok = GetOverlappedResult(p->w, &o, &k, FALSE);
        }
        observe_call(tag, "marker-write", ok);
        CloseHandle(ev);
    }
    observe2(tag, "peek-after-marker", avail_of(p->r));
    // Read what is left: the bytes before the marker, then the marker.
    long long before = 0, reads = 0, marker_at = -1, msgs = 0;
    for (int i = 0; i < 64; i++) {
        int more;
        DWORD err;
        long long r = read_once(p, 65536, &more, &err);
        if (r < 0)
            break;
        reads++;
        if (!more)
            msgs++;
        if (r >= 6 && dst[r - 6] == 'M' && dst[r - 5] == 'A' && dst[r - 1] == 'R') {
            marker_at = before + r - 6;
            break;
        }
        before += r;
        if (avail_of(p->r) == 0)
            break;
    }
    observe2(tag, "left-before-marker", marker_at);
    observe2(tag, "left-reads", reads);
    observe2(tag, "left-whole-messages", msgs);
    finish_write(&w);
    if (mw.thread) {
        if (WaitForSingleObject(mw.thread, 2000) != WAIT_OBJECT_0) {
            cancel_sync(mw.thread);
            if (p->r) {
                CloseHandle(p->r);
                p->r = 0;
            }
            if (WaitForSingleObject(mw.thread, 2000) != WAIT_OBJECT_0)
                observe("marker-thread-stuck", 1);
        }
        CloseHandle(mw.thread);
        mw.thread = 0;
    }
}

/// PIPE_NOWAIT writes: a fill of `fill` bytes, then writes of `a`, `b`.
static void nowait_scenario(const char *tag, P *p, DWORD q, DWORD fill) {
    DWORD mode = PIPE_NOWAIT | PIPE_READMODE_BYTE;
    observe_call(tag, "set-nowait", SetNamedPipeHandleState(p->w, &mode, 0, 0));
    DWORD sizes[6];
    sizes[0] = fill;
    sizes[1] = q - fill + 1;  // one more than free
    sizes[2] = q - fill;      // exactly free
    sizes[3] = 1;             // into a full pipe
    sizes[4] = 2 * q;         // larger than the quota
    sizes[5] = 0;
    const char *labels[] = {"fill", "free-plus-1", "free", "full-plus-1", "twice-quota", "zero"};
    for (int i = 0; i < 6; i++) {
        DWORD k = 0xFFFF;
        BOOL ok;
        if (p->sync_w) {
            ok = WriteFile(p->w, src, sizes[i], &k, 0);
        } else {
            OVERLAPPED o;
            HANDLE ev = new_event();
            ov_init(&o, ev);
            ok = WriteFile(p->w, src, sizes[i], &k, &o);
            if (!ok && GetLastError() == ERROR_IO_PENDING) {
                observe2(nm(tag, labels[i]), "pended", 1);
                WaitForSingleObject(ev, 2000);
                ok = GetOverlappedResult(p->w, &o, &k, FALSE);
            }
            CloseHandle(ev);
        }
        char t[96];
        int n = 0;
        const char *a = tag;
        while (*a && n < 60)
            t[n++] = *a++;
        t[n++] = '-';
        a = labels[i];
        while (*a && n < 90)
            t[n++] = *a++;
        t[n] = 0;
        observe_call(t, "write", ok);
        observe2(t, "n", k);
        observe2(t, "available", avail_of(p->r));
    }
    mode = PIPE_WAIT | PIPE_READMODE_BYTE;
    SetNamedPipeHandleState(p->w, &mode, 0, 0);
}

/// A write while the reader has a read of `pending_len` pending.
static void credit_scenario(const char *tag, P *p, DWORD pending_len, DWORD n) {
    OVERLAPPED ro;
    HANDLE ev = new_event();
    ov_init(&ro, ev);
    DWORD k = 0;
    BOOL rok = ReadFile(p->r, dst, pending_len, &k, &ro);
    observe2(tag, "read-pended", !rok && GetLastError() == ERROR_IO_PENDING);
    W w;
    mismatches = 0;
    start_write(tag, &w, p, src, n);
    observe2(tag, "pending-at-200", !write_done(&w, 200));
    observe2(tag, "pending-read-done", WaitForSingleObject(ev, 1000) == WAIT_OBJECT_0);
    DWORD rn = 0;
    BOOL got = GetOverlappedResult(p->r, &ro, &rn, FALSE);
    observe_call(tag, "pending-read", got);
    observe2(tag, "pending-read-n", rn);
    observe2(tag, "peek-available", avail_of(p->r));
    long long done_after;
    DWORD err;
    long long total = drain(p, &w, n - rn, 512, rn, &done_after, &err);
    observe2(tag, "done-after", done_after);
    observe2(tag, "read-total", total + rn);
    write_result(tag, &w);
    finish_write(&w);
    CloseHandle(ev);
}

// --- Families ----------------------------------------------------------

static const DWORD Q = 4096;

static void sizes_for(const char *kind, int which, int sync_w) {
    static const DWORD ns[] = {2048, 4096, 4097, 5120, 8192, 10000, MB};
    static const char *labels[] = {"half", "quota", "quota-plus-1", "quota-plus-1024", "twice", "10000", "1mb"};
    for (int i = 0; i < 7; i++) {
        P p;
        BOOL ok;
        switch (which) {
        case 0:
            ok = sync_anon(&p, Q);
            break;
        case 1:
            ok = async_anon(&p, Q);
            break;
        case 2:
            ok = named(&p, 0, sync_w, Q, Q);
            break;
        default:
            ok = named(&p, 1, sync_w, Q, Q);
            break;
        }
        if (!ok)
            continue;
        char tag[64];
        int n = 0;
        const char *a = kind;
        while (*a)
            tag[n++] = *a++;
        tag[n++] = '-';
        a = labels[i];
        while (*a)
            tag[n++] = *a++;
        tag[n] = 0;
        scenario(tag, &p, ns[i], ns[i] >= MB ? 65536 : 512);
        close_pipe(&p);
    }
}

static void drains(void) {
    sizes_for("anon-sync", 0, 1);
    sizes_for("anon-ov", 1, 0);
    sizes_for("byte-ov", 2, 0);
    sizes_for("byte-sync", 2, 1);
    sizes_for("msg-ov", 3, 0);
    sizes_for("msg-sync", 3, 1);
}

static void closes(void) {
    P p;
    if (async_anon(&p, Q)) {
        close_scenario("close-anon-ov-0", &p, 10000, 0);
        close_pipe(&p);
    }
    if (async_anon(&p, Q)) {
        close_scenario("close-anon-ov-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (sync_anon(&p, Q)) {
        close_scenario("close-anon-sync-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (named(&p, 0, 0, Q, Q)) {
        close_scenario("close-byte-ov-0", &p, 10000, 0);
        close_pipe(&p);
    }
    if (named(&p, 0, 0, Q, Q)) {
        close_scenario("close-byte-ov-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (named(&p, 0, 1, Q, Q)) {
        close_scenario("close-byte-sync-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (named(&p, 1, 0, Q, Q)) {
        close_scenario("close-msg-ov-0", &p, 10000, 0);
        close_pipe(&p);
    }
    if (named(&p, 1, 0, Q, Q)) {
        close_scenario("close-msg-ov-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (named(&p, 1, 1, Q, Q)) {
        close_scenario("close-msg-sync-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
}

static void cancels(void) {
    P p;
    if (async_anon(&p, Q)) {
        cancel_scenario("cancel-anon-ov-0", &p, 10000, 0);
        close_pipe(&p);
    }
    if (async_anon(&p, Q)) {
        cancel_scenario("cancel-anon-ov-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (named(&p, 0, 0, Q, Q)) {
        cancel_scenario("cancel-byte-ov-0", &p, 10000, 0);
        close_pipe(&p);
    }
    if (named(&p, 0, 0, Q, Q)) {
        cancel_scenario("cancel-byte-ov-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (named(&p, 0, 0, Q, Q)) {
        cancel_scenario("cancel-byte-ov-7000", &p, 10000, 7000);
        close_pipe(&p);
    }
    if (named(&p, 0, 1, Q, Q)) {
        cancel_scenario("cancel-byte-sync-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (named(&p, 1, 0, Q, Q)) {
        cancel_scenario("cancel-msg-ov-0", &p, 10000, 0);
        close_pipe(&p);
    }
    if (named(&p, 1, 0, Q, Q)) {
        cancel_scenario("cancel-msg-ov-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
    if (sync_anon(&p, Q)) {
        cancel_scenario("cancel-anon-sync-1000", &p, 10000, 1000);
        close_pipe(&p);
    }
}

static void disconnects(void) {
    for (int msg = 0; msg < 2; msg++) {
        P p;
        if (!named(&p, msg, 0, Q, Q))
            continue;
        const char *tag = msg ? "disconnect-msg-ov" : "disconnect-byte-ov";
        W w;
        start_write(tag, &w, &p, src, 10000);
        observe2(tag, "pending-at-200", !write_done(&w, 200));
        observe_call(tag, "disconnect", DisconnectNamedPipe(p.r));
        observe2(tag, "done-after-disconnect", write_done(&w, 2000));
        write_result(tag, &w);
        finish_write(&w);
        close_pipe(&p);
    }
    // The server writes to the client and the client closes.
    P p;
    if (named(&p, 0, 0, Q, Q)) {
        HANDLE t = p.r;
        p.r = p.w;
        p.w = t;  // the server writes now (outbound quota)
        W w;
        start_write("server-write-client-close", &w, &p, src, 10000);
        observe2("server-write-client-close", "pending-at-200", !write_done(&w, 200));
        CloseHandle(p.r);
        p.r = 0;
        observe2("server-write-client-close", "done-after-close", write_done(&w, 2000));
        write_result("server-write-client-close", &w);
        finish_write(&w);
        close_pipe(&p);
    }
}

static void nowaits(void) {
    P p;
    if (sync_anon(&p, Q)) {
        nowait_scenario("nowait-anon-sync", &p, Q, 1000);
        close_pipe(&p);
    }
    if (async_anon(&p, Q)) {
        nowait_scenario("nowait-anon-ov", &p, Q, 1000);
        close_pipe(&p);
    }
    if (named(&p, 0, 1, Q, Q)) {
        nowait_scenario("nowait-byte-sync", &p, Q, 1000);
        close_pipe(&p);
    }
    if (named(&p, 0, 0, Q, Q)) {
        nowait_scenario("nowait-byte-ov", &p, Q, 1000);
        close_pipe(&p);
    }
    if (named(&p, 1, 1, Q, Q)) {
        nowait_scenario("nowait-msg-sync", &p, Q, 1000);
        close_pipe(&p);
    }
    if (named(&p, 1, 0, Q, Q)) {
        nowait_scenario("nowait-msg-ov", &p, Q, 1000);
        close_pipe(&p);
    }
}

static void credits(void) {
    P p;
    if (named(&p, 0, 0, Q, Q)) {
        credit_scenario("credit-byte-10000", &p, 10000, 10000);
        close_pipe(&p);
    }
    if (named(&p, 0, 0, Q, Q)) {
        credit_scenario("credit-byte-1000", &p, 1000, 10000);
        close_pipe(&p);
    }
    if (named(&p, 1, 0, Q, Q)) {
        credit_scenario("credit-msg-10000", &p, 10000, 10000);
        close_pipe(&p);
    }
    if (async_anon(&p, Q)) {
        credit_scenario("credit-anon-10000", &p, 10000, 10000);
        close_pipe(&p);
    }
}

static void quotas(void) {
    P p;
    // A zero quota.
    if (named(&p, 0, 0, 0, 0)) {
        scenario("q0-byte-10", &p, 10, 5);
        close_pipe(&p);
    }
    if (named(&p, 1, 0, 0, 0)) {
        scenario("q0-msg-10", &p, 10, 5);
        close_pipe(&p);
    }
    if (async_anon(&p, 0)) {
        scenario("q0-anon-10", &p, 10, 5);
        close_pipe(&p);
    }
    // A quota that is not a page.
    static const DWORD ns[] = {1000, 1001, 2000};
    static const char *labels[] = {"q1000-byte-1000", "q1000-byte-1001", "q1000-byte-2000"};
    static const char *alabels[] = {"q1000-anon-1000", "q1000-anon-1001", "q1000-anon-2000"};
    for (int i = 0; i < 3; i++) {
        if (named(&p, 0, 0, 1000, 1000)) {
            scenario(labels[i], &p, ns[i], 100);
            close_pipe(&p);
        }
        if (async_anon(&p, 1000)) {
            scenario(alabels[i], &p, ns[i], 100);
            close_pipe(&p);
        }
    }
    // Asymmetric: inbound 4096 (client to server), outbound 16384.
    if (named(&p, 0, 0, 4096, 16384)) {
        scenario("asym-client-writes-8192", &p, 8192, 512);
        HANDLE t = p.r;
        p.r = p.w;
        p.w = t;
        scenario("asym-server-writes-8192", &p, 8192, 512);
        scenario("asym-server-writes-20000", &p, 20000, 1024);
        close_pipe(&p);
    }
    // A large quota: 1 MB inbound, a write of 1 MB.
    if (named(&p, 0, 0, MB, MB)) {
        scenario("q1mb-byte-1mb", &p, MB, 65536);
        close_pipe(&p);
    }
    if (named(&p, 1, 0, MB, MB)) {
        scenario("q1mb-msg-1mb", &p, MB, MB);
        close_pipe(&p);
    }
    // A 1 MB message read whole into one buffer with a 4096 quota.
    if (named(&p, 1, 0, Q, Q)) {
        scenario("msg-1mb-whole-read", &p, MB, MB);
        close_pipe(&p);
    }
}

// Two messages pending one after the other.
static void two_pending(void) {
    P p;
    if (!named(&p, 1, 0, Q, Q))
        return;
    W a, b;
    start_write("two-first", &a, &p, src, 10000);
    start_write("two-second", &b, &p, src + 10000, 100);
    observe2("two-second", "pending-at-200", !write_done(&b, 200));
    observe2("two", "peek-available", avail_of(p.r));
    int more;
    DWORD err;
    long long r1 = read_once(&p, 20000, &more, &err);
    observe2("two", "read-1", r1);
    observe2("two-first", "done-after-read-1", write_done(&a, 500));
    observe2("two-second", "done-after-read-1", write_done(&b, 500));
    long long r2 = read_once(&p, 20000, &more, &err);
    observe2("two", "read-2", r2);
    observe2("two-second", "done-after-read-2", write_done(&b, 500));
    write_result("two-first", &a);
    write_result("two-second", &b);
    finish_write(&a);
    finish_write(&b);
    close_pipe(&p);
}

// Two threads write 3,000-byte messages through one synchronous handle.
static volatile HANDLE inter_h;
static DWORD WINAPI inter_writer(void *x) {
    unsigned char *m = (unsigned char *)x;
    DWORD k;
    for (int i = 0; i < 50; i++)
        if (!WriteFile(inter_h, m, 3000, &k, 0))
            return 1;
    return 0;
}

static void interleave(void) {
    P p;
    if (!named(&p, 1, 1, Q, Q))
        return;
    unsigned char *ma = src + MB, *mb = src + MB + 4096;
    for (int i = 0; i < 3000; i++) {
        ma[i] = 'a';
        mb[i] = 'b';
    }
    inter_h = p.w;
    HANDLE t1 = CreateThread(0, 0, inter_writer, ma, 0, 0);
    HANDLE t2 = CreateThread(0, 0, inter_writer, mb, 0, 0);
    long long msgs = 0, bad = 0, partial = 0;
    for (int i = 0; i < 200 && msgs < 100; i++) {
        int more;
        DWORD err;
        long long r = read_once(&p, 4096, &more, &err);
        if (r < 0)
            break;
        msgs++;
        if (r != 3000 || more)
            partial++;
        for (long long k = 1; k < r; k++)
            if (dst[k] != dst[0]) {
                bad++;
                break;
            }
    }
    observe("interleave-messages", msgs);
    observe("interleave-mixed", bad);
    observe("interleave-not-3000", partial);
    observe("interleave-writers-done",
            (WaitForSingleObject(t1, 2000) == WAIT_OBJECT_0) + (WaitForSingleObject(t2, 2000) == WAIT_OBJECT_0));
    CloseHandle(p.r);
    p.r = 0;
    WaitForSingleObject(t1, 2000);
    WaitForSingleObject(t2, 2000);
    CloseHandle(t1);
    CloseHandle(t2);
    close_pipe(&p);
    for (int i = 0; i < 8192; i++)
        src[MB + i] = (unsigned char)((MB + i) * 7 + ((MB + i) >> 8));
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    NtCreateNamedPipeFile_ = (create_pipe_fn)(void *)GetProcAddress(nt, "NtCreateNamedPipeFile");
    NtOpenFile_ = (open_fn)(void *)GetProcAddress(nt, "NtOpenFile");
    NtQueryInformationFile_ = (qif_fn)(void *)GetProcAddress(nt, "NtQueryInformationFile");
    RtlGetLastNtStatus_ = (last_fn)(void *)GetProcAddress(nt, "RtlGetLastNtStatus");
    CancelSynchronousIo_ = (csio_fn)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "CancelSynchronousIo");
    if (!NtCreateNamedPipeFile_ || !NtOpenFile_ || !NtQueryInformationFile_ || !RtlGetLastNtStatus_) {
        out("m9 pipe quota probe: missing ntdll export\n");
        ExitProcess(1);
    }
    pid = GetCurrentProcessId();
    src = (unsigned char *)VirtualAlloc(0, 2 * MB, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    dst = (unsigned char *)VirtualAlloc(0, MB, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!src || !dst) {
        out("m9 pipe quota probe: no memory\n");
        ExitProcess(1);
    }
    for (DWORD i = 0; i < 2 * MB; i++)
        src[i] = (unsigned char)(i * 7 + (i >> 8));
    rev = new_event();
    USTR_ rn = {sizeof root_name - 2, sizeof root_name, root_name};
    OA_ oa;
    IOSB_ io;
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.ObjectName = &rn;
    oa.Attributes = OBJ_CASE_INSENSITIVE_;
    NTSTATUS_ s = NtOpenFile_(&pipe_root, GENERIC_READ | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    if (s < 0) {
        observe_hex("pipe-root-open", (ULONG)s);
        ExitProcess(1);
    }
    (void)empty_name;
    out("m9 pipe quota probe: drains\n");
    drains();
    out("m9 pipe quota probe: closes\n");
    closes();
    out("m9 pipe quota probe: cancels\n");
    cancels();
    out("m9 pipe quota probe: disconnects\n");
    disconnects();
    out("m9 pipe quota probe: nowaits\n");
    nowaits();
    out("m9 pipe quota probe: credits\n");
    credits();
    out("m9 pipe quota probe: quotas\n");
    quotas();
    out("m9 pipe quota probe: order\n");
    two_pending();
    interleave();
    out("m9 pipe quota probe: done\n");
    ExitProcess(0);
}
