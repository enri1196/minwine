// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 step 2 (D284): an observation-only probe of named pipes and of
// the zero-length asynchronous pipe read on native Windows. It makes no
// verdict and has no golden: every line is "observe <name> <value>" (values
// in decimal, NTSTATUS values in hex; a Win32 call prints "ok" or "fail",
// GetLastError and RtlGetLastNtStatus). The values settle what Microsoft's
// documentation leaves open:
// - zero: how long a zero-length overlapped read of an empty pipe stays
//   pending (checked at 200 ms, 1 s, 5 s and 15 s), and what completes it
//   (a write of data, a zero-length write, a cancel, the writer's close),
//   with the count and whether the data stays queued; a zero-length read of
//   a pipe that holds data; a blocking zero-length read; the same for a
//   named byte pipe and a message pipe;
// - names: the \\.\pipe\ prefix, the length limit, case, backslashes;
// - instances: nMaxInstances, FILE_FLAG_FIRST_PIPE_INSTANCE, a second
//   instance with other settings, the buffer sizes reported;
// - client: CreateFileW with no server, with every instance busy, with an
//   access the pipe's direction does not give;
// - connect: overlapped and blocking ConnectNamedPipe, a client before the
//   call (with and without data, closed or not), PIPE_NOWAIT, a cancel, a
//   close while pending, reads and writes of a listening instance;
// - disconnect: what each end sees after DisconnectNamedPipe, a pending
//   read at the time, a client open of a disconnected instance;
// - message: framing, a message longer than the buffer (ERROR_MORE_DATA and
//   PeekNamedPipe), a zero-length message, byte read mode on a message pipe;
// - info: GetNamedPipeInfo, GetNamedPipeHandleStateW and the pipe local
//   information of each end in each state;
// - transact, call, wait: TransactNamedPipe, CallNamedPipeW and
//   WaitNamedPipeW with their timeouts and errors;
// - race: two clients for the last instance.
//
// No call here blocks without a bound: the servers are overlapped and every
// wait has a timeout; a blocking call runs on a thread that is waited for
// with a timeout. The program prints "m9 npipe probe: done" and exits 0.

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
typedef NTSTATUS_(NTAPI *fsctl_fn)(HANDLE, HANDLE, void *, void *, IOSB_ *, ULONG, void *, ULONG, void *, ULONG);
typedef NTSTATUS_(NTAPI *last_fn)(void);

static create_pipe_fn NtCreateNamedPipeFile_;
static open_fn NtOpenFile_;
static qif_fn NtQueryInformationFile_;
static fsctl_fn NtFsControlFile_;
static last_fn RtlGetLastNtStatus_;

#define OBJ_CASE_INSENSITIVE_ 0x40

static unsigned char buf[65536];
static unsigned char big[65536];
static unsigned char info[256];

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

/// A Win32 call's result, its last error and the thread's last NTSTATUS.
static void observe_call(const char *what, BOOL ok) {
    DWORD e = GetLastError();
    NTSTATUS_ s = RtlGetLastNtStatus_();
    out("observe ");
    out(what);
    out(ok ? " ok err=" : " fail err=");
    dec(e);
    out(" nt=");
    hex((ULONG)s);
    out("\n");
}

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static ULONG u32_at(const unsigned char *p, int at) {
    return (ULONG)p[at] | ((ULONG)p[at + 1] << 8) | ((ULONG)p[at + 2] << 16) | ((ULONG)p[at + 3] << 24);
}

static void label(char *dst, const char *a, const char *b) {
    int n = 0;
    while (*a)
        dst[n++] = *a++;
    while (*b)
        dst[n++] = *b++;
    dst[n] = 0;
}

static DWORD pid;

/// `\\.\pipe\m9np-<pid>-<tag>` into `dst`.
static void mkname(WCHAR *dst, const char *tag) {
    const char *p = "\\\\.\\pipe\\m9np-";
    int n = 0;
    while (*p)
        dst[n++] = (WCHAR)*p++;
    char d[16];
    int k = 0;
    DWORD v = pid;
    do {
        d[k++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (k)
        dst[n++] = (WCHAR)d[--k];
    dst[n++] = '-';
    while (*tag)
        dst[n++] = (WCHAR)*tag++;
    dst[n] = 0;
}

static HANDLE new_event(void) {
    return CreateEventW(0, TRUE, FALSE, 0);
}

static void ov_init(OVERLAPPED *o, HANDLE ev) {
    zero(o, sizeof *o);
    ResetEvent(ev);
    o->hEvent = ev;
}

/// Still pending after waiting `ms` more?
static int still_pending(OVERLAPPED *o, DWORD ms) {
    return WaitForSingleObject(o->hEvent, ms) == WAIT_TIMEOUT;
}

/// GetOverlappedResult without waiting: ok/err and the count.
static void ov_result(const char *what, HANDLE h, OVERLAPPED *o) {
    char name[96];
    DWORD n = 0;
    BOOL ok = GetOverlappedResult(h, o, &n, FALSE);
    observe_call(what, ok);
    label(name, what, "-n");
    observe(name, n);
}

/// An overlapped call's start: "ok", "pending" or "fail err".
static void started(const char *what, BOOL ok) {
    DWORD e = GetLastError();
    out("observe ");
    out(what);
    if (ok)
        out(" ok\n");
    else if (e == ERROR_IO_PENDING)
        out(" pending\n");
    else {
        out(" fail err=");
        dec(e);
        out(" nt=");
        hex((ULONG)RtlGetLastNtStatus_());
        out("\n");
    }
}

/// An overlapped write or read waited for (at most 5 s).
static BOOL wr(HANDLE h, const void *p, DWORD len, DWORD *n, HANDLE ev) {
    OVERLAPPED o;
    ov_init(&o, ev);
    *n = 0;
    if (WriteFile(h, p, len, n, &o))
        return TRUE;
    if (GetLastError() != ERROR_IO_PENDING)
        return FALSE;
    if (still_pending(&o, 5000)) {
        CancelIoEx(h, &o);
        GetOverlappedResult(h, &o, n, TRUE);
        SetLastError(ERROR_TIMEOUT);
        return FALSE;
    }
    return GetOverlappedResult(h, &o, n, FALSE);
}

static BOOL rd(HANDLE h, void *p, DWORD len, DWORD *n, HANDLE ev) {
    OVERLAPPED o;
    ov_init(&o, ev);
    *n = 0;
    if (ReadFile(h, p, len, n, &o))
        return TRUE;
    if (GetLastError() != ERROR_IO_PENDING)
        return FALSE;
    if (still_pending(&o, 5000)) {
        CancelIoEx(h, &o);
        GetOverlappedResult(h, &o, n, TRUE);
        SetLastError(ERROR_TIMEOUT);
        return FALSE;
    }
    return GetOverlappedResult(h, &o, n, FALSE);
}

/// FilePipeLocalInformation (class 24) of a handle.
static void local(const char *what, HANDLE h) {
    IOSB_ io;
    zero(&io, sizeof io);
    zero(info, sizeof info);
    NTSTATUS_ s = NtQueryInformationFile_(h, &io, info, 40, 24);
    out("observe ");
    out(what);
    out(" status=");
    hex((ULONG)s);
    out(" words=");
    for (int i = 0; i < 40; i += 4) {
        if (i)
            out(",");
        dec(u32_at(info, i));
    }
    out("\n");
}

/// FilePipeInformation (class 23).
static void pipeinfo(const char *what, HANDLE h) {
    IOSB_ io;
    zero(&io, sizeof io);
    zero(info, sizeof info);
    NTSTATUS_ s = NtQueryInformationFile_(h, &io, info, 8, 23);
    out("observe ");
    out(what);
    out(" status=");
    hex((ULONG)s);
    out(" words=");
    dec(u32_at(info, 0));
    out(",");
    dec(u32_at(info, 4));
    out("\n");
}

static void named_info(const char *what, HANDLE h) {
    char name[96];
    DWORD flags = 0, outs = 0, ins = 0, maxi = 0;
    BOOL ok = GetNamedPipeInfo(h, &flags, &outs, &ins, &maxi);
    label(name, what, "-info");
    observe_call(name, ok);
    out("observe ");
    out(what);
    out("-info-values flags=");
    dec(flags);
    out(" out=");
    dec(outs);
    out(" in=");
    dec(ins);
    out(" max=");
    dec(maxi);
    out("\n");
    DWORD state = 0, cur = 0;
    ok = GetNamedPipeHandleStateW(h, &state, &cur, 0, 0, 0, 0);
    label(name, what, "-handlestate");
    observe_call(name, ok);
    out("observe ");
    out(what);
    out("-handlestate-values state=");
    dec(state);
    out(" cur=");
    dec(cur);
    out("\n");
}

static void peek(const char *what, HANDLE h) {
    char name[96];
    DWORD got = 0, avail = 0, left = 0;
    BOOL ok = PeekNamedPipe(h, buf, 3, &got, &avail, &left);
    observe_call(what, ok);
    out("observe ");
    out(what);
    out("-values read=");
    dec(got);
    out(" avail=");
    dec(avail);
    out(" left=");
    dec(left);
    out("\n");
    (void)name;
}

/// A server instance (overlapped unless `sync`).
static HANDLE server(const WCHAR *name, DWORD open_mode, DWORD pipe_mode, DWORD max, DWORD outq, DWORD inq,
                     DWORD timeout) {
    return CreateNamedPipeW(name, open_mode, pipe_mode, max, outq, inq, timeout, 0);
}

static HANDLE client(const WCHAR *name, DWORD access, DWORD flags) {
    return CreateFileW(name, access, 0, 0, OPEN_EXISTING, flags, 0);
}

static void observe_handle(const char *what, HANDLE h) {
    observe_call(what, h != INVALID_HANDLE_VALUE);
}

static ULONGLONG now(void) {
    return GetTickCount64();
}

// ---------------------------------------------------------------------
// zero: the zero-length overlapped read.

static WCHAR root_name[] = L"\\Device\\NamedPipe\\";
static WCHAR empty_name[] = L"";

/// An asynchronous anonymous pipe (as m9_uring_pipe makes one), quota 4096.
static BOOL async_pipe(HANDLE *r, HANDLE *w) {
    USTR_ rn = {sizeof root_name - 2, sizeof root_name, root_name};
    OA_ oa;
    IOSB_ io;
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.ObjectName = &rn;
    oa.Attributes = OBJ_CASE_INSENSITIVE_;
    HANDLE root;
    NTSTATUS_ s = NtOpenFile_(&root, GENERIC_READ | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    if (s < 0) {
        observe_hex("zero-root-open", (ULONG)s);
        return FALSE;
    }
    USTR_ en = {0, 2, empty_name};
    oa.RootDirectory = root;
    oa.ObjectName = &en;
    LARGE_INTEGER timeout;
    timeout.QuadPart = -1200000000LL;
    s = NtCreateNamedPipeFile_(r, GENERIC_READ | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE, &oa, &io,
                               FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_CREATE, 0, 0, 0, 0, 1, 4096, 4096, &timeout);
    CloseHandle(root);
    if (s < 0) {
        observe_hex("zero-pipe-create", (ULONG)s);
        return FALSE;
    }
    oa.RootDirectory = *r;
    s = NtOpenFile_(w, GENERIC_WRITE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE,
                    FILE_NON_DIRECTORY_FILE);
    if (s < 0) {
        observe_hex("zero-pipe-open", (ULONG)s);
        CloseHandle(*r);
        return FALSE;
    }
    return TRUE;
}

/// The zero-length read on reader `r` with writer `w` (both overlapped).
/// `p` prefixes the names; `long_wait` checks up to 15 s.
static void zero_family(const char *p, HANDLE r, HANDLE w, int long_wait) {
    char name[96];
    HANDLE ev = new_event(), wev = new_event();
    OVERLAPPED o;
    DWORD n = 0;

    // 1. Empty pipe: pending, and for how long.
    ov_init(&o, ev);
    label(name, p, "-zero-read-empty");
    started(name, ReadFile(r, buf, 0, &n, &o));
    static const DWORD marks[] = {200, 1000, 5000, 15000};
    DWORD waited = 0;
    for (int i = 0; i < 4; i++) {
        if (!long_wait && marks[i] > 2000)
            break;
        int still = still_pending(&o, marks[i] - waited);
        waited = marks[i];
        out("observe ");
        out(p);
        out("-zero-read-pending-at-");
        dec(marks[i]);
        out(still ? " 1\n" : " 0\n");
        if (!still)
            break;
    }
    // 2. A write of five bytes: does it complete the zero read?
    label(name, p, "-zero-write-five");
    observe_call(name, wr(w, "hello", 5, &n, wev));
    int still = still_pending(&o, 1000);
    label(name, p, "-zero-read-completed-by-data");
    observe(name, !still);
    if (!still) {
        label(name, p, "-zero-read-by-data-result");
        ov_result(name, r, &o);
    }
    label(name, p, "-zero-peek-after-data");
    peek(name, r);
    if (still) {
        CancelIoEx(r, &o);
        GetOverlappedResult(r, &o, &n, TRUE);
    }
    // 3. A zero read with data queued.
    ov_init(&o, ev);
    label(name, p, "-zero-read-with-data");
    started(name, ReadFile(r, buf, 0, &n, &o));
    still = still_pending(&o, 1000);
    label(name, p, "-zero-read-with-data-pending-at-1000");
    observe(name, still);
    label(name, p, "-zero-read-with-data-result");
    if (!still)
        ov_result(name, r, &o);
    else {
        CancelIoEx(r, &o);
        GetOverlappedResult(r, &o, &n, TRUE);
    }
    label(name, p, "-zero-peek-after-zero-read");
    peek(name, r);
    // Drain.
    rd(r, buf, sizeof buf, &n, wev);
    label(name, p, "-zero-drained");
    observe(name, n);
    // 4. A zero-length write while a zero read is pending.
    ov_init(&o, ev);
    label(name, p, "-zero-read-for-zero-write");
    started(name, ReadFile(r, buf, 0, &n, &o));
    still_pending(&o, 200);
    label(name, p, "-zero-write-zero");
    observe_call(name, wr(w, "", 0, &n, wev));
    still = still_pending(&o, 1000);
    label(name, p, "-zero-read-completed-by-zero-write");
    observe(name, !still);
    if (!still) {
        label(name, p, "-zero-read-by-zero-write-result");
        ov_result(name, r, &o);
        ov_init(&o, ev);
        ReadFile(r, buf, 0, &n, &o);
        still_pending(&o, 200);
    }
    // 5. Cancel of a pending zero read.
    label(name, p, "-zero-cancel");
    observe_call(name, CancelIoEx(r, &o));
    still = still_pending(&o, 1000);
    label(name, p, "-zero-read-completed-by-cancel");
    observe(name, !still);
    label(name, p, "-zero-read-by-cancel-result");
    ov_result(name, r, &o);
    // 6. A nonzero read pending, then a zero-length write.
    ov_init(&o, ev);
    label(name, p, "-ten-read-for-zero-write");
    started(name, ReadFile(r, buf, 10, &n, &o));
    still_pending(&o, 200);
    wr(w, "", 0, &n, wev);
    still = still_pending(&o, 500);
    label(name, p, "-ten-read-completed-by-zero-write");
    observe(name, !still);
    if (!still) {
        label(name, p, "-ten-read-by-zero-write-result");
        ov_result(name, r, &o);
    } else {
        CancelIoEx(r, &o);
        GetOverlappedResult(r, &o, &n, TRUE);
    }
    // 7. A pending zero read when the writer closes.
    ov_init(&o, ev);
    label(name, p, "-zero-read-for-close");
    started(name, ReadFile(r, buf, 0, &n, &o));
    still_pending(&o, 200);
    CloseHandle(w);
    still = still_pending(&o, 1000);
    label(name, p, "-zero-read-completed-by-close");
    observe(name, !still);
    label(name, p, "-zero-read-by-close-result");
    if (!still)
        ov_result(name, r, &o);
    else {
        CancelIoEx(r, &o);
        GetOverlappedResult(r, &o, &n, TRUE);
    }
    // 8. A zero read after the writer closed.
    ov_init(&o, ev);
    label(name, p, "-zero-read-after-close");
    started(name, ReadFile(r, buf, 0, &n, &o));
    CloseHandle(r);
    CloseHandle(ev);
    CloseHandle(wev);
}

static HANDLE sync_r, sync_w;
static volatile LONG sync_done;
static BOOL sync_ok;
static DWORD sync_err, sync_n;

static DWORD WINAPI sync_zero_reader(void *arg) {
    (void)arg;
    DWORD n = 77;
    sync_ok = ReadFile(sync_r, buf, 0, &n, 0);
    sync_err = GetLastError();
    sync_n = n;
    InterlockedExchange(&sync_done, 1);
    return 0;
}

static void zero_reads(void) {
    HANDLE r, w;
    if (async_pipe(&r, &w))
        zero_family("anon", r, w, 1);

    // A named byte pipe: the client reads, the server writes.
    WCHAR nm[96];
    mkname(nm, "zero-byte");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE, 1, 4096,
                      4096, 0);
    HANDLE c = client(nm, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED);
    observe_call("named-zero-setup", s != INVALID_HANDLE_VALUE && c != INVALID_HANDLE_VALUE);
    if (s != INVALID_HANDLE_VALUE && c != INVALID_HANDLE_VALUE)
        zero_family("named", c, s, 0);

    // A message pipe: the client reads in message mode.
    mkname(nm, "zero-msg");
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 4096,
               4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED);
    DWORD mode = PIPE_READMODE_MESSAGE;
    observe_call("msg-zero-setmode", SetNamedPipeHandleState(c, &mode, 0, 0));
    if (s != INVALID_HANDLE_VALUE && c != INVALID_HANDLE_VALUE)
        zero_family("msg", c, s, 0);

    // A blocking zero-length read of an empty synchronous pipe.
    if (CreatePipe(&sync_r, &sync_w, 0, 0)) {
        HANDLE t = CreateThread(0, 0, sync_zero_reader, 0, 0, 0);
        DWORD wt = WaitForSingleObject(t, 500);
        observe("sync-zero-read-blocked-at-500", wt == WAIT_TIMEOUT);
        DWORD n;
        WriteFile(sync_w, "ab", 2, &n, 0);
        wt = WaitForSingleObject(t, 1000);
        observe("sync-zero-read-returned-after-data", wt == WAIT_OBJECT_0);
        if (wt == WAIT_OBJECT_0) {
            observe("sync-zero-read-ok", sync_ok);
            observe("sync-zero-read-err", sync_ok ? 0 : sync_err);
            observe("sync-zero-read-n", sync_n);
        }
        DWORD avail = 0;
        PeekNamedPipe(sync_r, 0, 0, 0, &avail, 0);
        observe("sync-zero-read-avail-after", avail);
        if (wt != WAIT_OBJECT_0) {
            CloseHandle(sync_w);
            sync_w = 0;
            wt = WaitForSingleObject(t, 1000);
            observe("sync-zero-read-returned-after-close", wt == WAIT_OBJECT_0);
            if (wt == WAIT_OBJECT_0)
                observe("sync-zero-read-close-err", sync_ok ? 0 : sync_err);
            else
                TerminateThread(t, 0);
        }
        CloseHandle(t);
        CloseHandle(sync_r);
        if (sync_w)
            CloseHandle(sync_w);
    }
}

// ---------------------------------------------------------------------
// names and instances.

static void names(void) {
    WCHAR nm[1100];
    HANDLE h;
    static const struct {
        const WCHAR *n;
        const char *what;
    } cases[] = {
        {L"\\\\.\\pipe\\", "name-empty"},
        {L"\\\\.\\pipex", "name-no-separator"},
        {L"\\\\.\\foo\\x", "name-not-pipe"},
        {L"\\\\.\\PIPE\\m9np-upper-prefix", "name-upper-prefix"},
        {L"\\\\.\\pipe\\m9np-a\\b", "name-backslash-inside"},
        {L"//./pipe/m9np-forward", "name-forward-slashes"},
        {L"\\\\?\\pipe\\m9np-question", "name-question-prefix"},
        {L"m9np-relative", "name-relative"},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        h = server(cases[i].n, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
        observe_handle(cases[i].what, h);
        if (h != INVALID_HANDLE_VALUE) {
            // Does the same name open as a client?
            HANDLE c = client(cases[i].n, GENERIC_READ | GENERIC_WRITE, 0);
            char name[96];
            label(name, cases[i].what, "-client");
            observe_handle(name, c);
            if (c != INVALID_HANDLE_VALUE)
                CloseHandle(c);
            CloseHandle(h);
        }
    }
    // Lengths of the whole string: 256, 257, 260, 300, 1000.
    static const int lengths[] = {256, 257, 260, 300, 1000};
    for (unsigned i = 0; i < sizeof lengths / sizeof lengths[0]; i++) {
        mkname(nm, "len-");
        int n = 0;
        while (nm[n])
            n++;
        while (n < lengths[i])
            nm[n++] = 'x';
        nm[n] = 0;
        h = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
        out("observe name-length-");
        dec(lengths[i]);
        out(h != INVALID_HANDLE_VALUE ? " ok err=0\n" : " fail err=");
        if (h == INVALID_HANDLE_VALUE) {
            dec(GetLastError());
            out(" nt=");
            hex((ULONG)RtlGetLastNtStatus_());
            out("\n");
        }
        if (h != INVALID_HANDLE_VALUE) {
            HANDLE c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
            out("observe name-length-");
            dec(lengths[i]);
            out("-client ");
            out(c != INVALID_HANDLE_VALUE ? "ok\n" : "fail\n");
            if (c != INVALID_HANDLE_VALUE)
                CloseHandle(c);
            CloseHandle(h);
        }
    }
    // Case: created mixed, opened lower.
    WCHAR upper[96], lower[96];
    mkname(upper, "CaseName");
    mkname(lower, "casename");
    h = server(upper, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    HANDLE c = client(lower, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("name-case-client", c);
    if (c != INVALID_HANDLE_VALUE)
        CloseHandle(c);
    // A second server instance through the other spelling.
    HANDLE h2 = server(lower, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    observe_handle("name-case-second-instance-of-one", h2);
    if (h2 != INVALID_HANDLE_VALUE)
        CloseHandle(h2);
    CloseHandle(h);
}

static void instances(void) {
    WCHAR nm[96];
    HANDLE h, h2;
    mkname(nm, "inst");
    static const struct {
        DWORD max;
        const char *what;
    } maxes[] = {{0, "max-0"}, {1, "max-1"}, {254, "max-254"}, {255, "max-255"}, {256, "max-256"}, {1000, "max-1000"}};
    for (unsigned i = 0; i < sizeof maxes / sizeof maxes[0]; i++) {
        h = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, maxes[i].max, 4096, 4096, 0);
        observe_handle(maxes[i].what, h);
        if (h != INVALID_HANDLE_VALUE) {
            char name[96];
            label(name, maxes[i].what, "-reported");
            DWORD flags = 0, o = 0, in = 0, m = 0;
            GetNamedPipeInfo(h, &flags, &o, &in, &m);
            observe(name, m);
            CloseHandle(h);
        }
    }
    observe_handle("open-mode-0", server(nm, 0, PIPE_TYPE_BYTE, 1, 4096, 4096, 0));
    observe_handle("byte-type-message-readmode",
                   server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_READMODE_MESSAGE, 1, 4096, 4096, 0));
    observe_handle("pipe-mode-bad-bit", server(nm, PIPE_ACCESS_DUPLEX, 0x10, 1, 4096, 4096, 0));
    observe_handle("open-mode-bad-bit", server(nm, PIPE_ACCESS_DUPLEX | 0x100, PIPE_TYPE_BYTE, 1, 4096, 4096, 0));
    h = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE, 2, 4096, 4096, 0);
    observe_handle("first-instance-alone", h);
    h2 = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE, 2, 4096, 4096, 0);
    observe_handle("first-instance-second", h2);
    if (h2 != INVALID_HANDLE_VALUE)
        CloseHandle(h2);
    // Second instances with other settings.
    h2 = server(nm, PIPE_ACCESS_INBOUND, PIPE_TYPE_BYTE, 2, 4096, 4096, 0);
    observe_handle("second-other-access", h2);
    if (h2 != INVALID_HANDLE_VALUE)
        CloseHandle(h2);
    h2 = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE, 2, 4096, 4096, 0);
    observe_handle("second-other-type", h2);
    if (h2 != INVALID_HANDLE_VALUE)
        CloseHandle(h2);
    h2 = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 3, 4096, 4096, 0);
    observe_handle("second-other-max", h2);
    if (h2 != INVALID_HANDLE_VALUE)
        CloseHandle(h2);
    h2 = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 2, 100, 100, 0);
    observe_handle("second-other-sizes", h2);
    HANDLE h3 = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 2, 4096, 4096, 0);
    observe_handle("third-of-two", h3);
    if (h3 != INVALID_HANDLE_VALUE)
        CloseHandle(h3);
    if (h2 != INVALID_HANDLE_VALUE)
        CloseHandle(h2);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
    // The sizes reported.
    static const DWORD sizes[][2] = {{0, 0}, {1, 1}, {1000, 3000}, {4096, 4096}, {65536, 65536}, {1000000, 1000000}};
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        h = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, sizes[i][0], sizes[i][1], 0);
        DWORD flags = 0, o = 0, in = 0, m = 0;
        BOOL ok = GetNamedPipeInfo(h, &flags, &o, &in, &m);
        out("observe size-");
        dec(sizes[i][0]);
        out("-");
        dec(sizes[i][1]);
        out(ok ? " out=" : " fail out=");
        dec(o);
        out(" in=");
        dec(in);
        out("\n");
        CloseHandle(h);
    }
}

// ---------------------------------------------------------------------
// client opens.

static void clients(void) {
    WCHAR nm[96];
    mkname(nm, "absent");
    observe_handle("client-no-server", client(nm, GENERIC_READ | GENERIC_WRITE, 0));
    mkname(nm, "busy");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    HANDLE c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("client-listening-no-connect-call", c);
    observe("client-file-type", GetFileType(c));
    local("client-local-connected", c);
    local("server-local-client-before-connect-call", s);
    HANDLE c2 = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("client-all-busy", c2);
    if (c2 != INVALID_HANDLE_VALUE)
        CloseHandle(c2);
    CloseHandle(c);
    local("server-local-client-closed-before-connect-call", s);
    CloseHandle(s);
    // Create disposition other than OPEN_EXISTING.
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = CreateFileW(nm, GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    observe_handle("client-create-always", c);
    if (c != INVALID_HANDLE_VALUE)
        CloseHandle(c);
    CloseHandle(s);
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = CreateFileW(nm, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_ALWAYS, 0, 0);
    observe_handle("client-open-always", c);
    if (c != INVALID_HANDLE_VALUE)
        CloseHandle(c);
    CloseHandle(s);
    // Directions.
    static const struct {
        DWORD mode, access;
        const char *what;
    } dirs[] = {
        {PIPE_ACCESS_INBOUND, GENERIC_WRITE, "inbound-client-write"},
        {PIPE_ACCESS_INBOUND, GENERIC_READ, "inbound-client-read"},
        {PIPE_ACCESS_INBOUND, GENERIC_READ | GENERIC_WRITE, "inbound-client-rw"},
        {PIPE_ACCESS_OUTBOUND, GENERIC_READ, "outbound-client-read"},
        {PIPE_ACCESS_OUTBOUND, GENERIC_WRITE, "outbound-client-write"},
        {PIPE_ACCESS_OUTBOUND, GENERIC_READ | GENERIC_WRITE, "outbound-client-rw"},
    };
    for (unsigned i = 0; i < sizeof dirs / sizeof dirs[0]; i++) {
        s = server(nm, dirs[i].mode, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
        c = client(nm, dirs[i].access, 0);
        observe_handle(dirs[i].what, c);
        if (c != INVALID_HANDLE_VALUE)
            CloseHandle(c);
        CloseHandle(s);
    }
    // The data direction of an inbound pipe.
    s = server(nm, PIPE_ACCESS_INBOUND, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_WRITE | FILE_READ_ATTRIBUTES, 0);
    DWORD n = 0;
    observe_call("inbound-server-write", WriteFile(s, "x", 1, &n, 0));
    observe_call("inbound-client-write-data", WriteFile(c, "abc", 3, &n, 0));
    observe_call("inbound-server-read", ReadFile(s, buf, 10, &n, 0));
    observe("inbound-server-read-n", n);
    local("inbound-server-local", s);
    local("inbound-client-local", c);
    named_info("inbound-server", s);
    named_info("inbound-client", c);
    CloseHandle(c);
    CloseHandle(s);
    s = server(nm, PIPE_ACCESS_OUTBOUND, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_READ | FILE_WRITE_ATTRIBUTES, 0);
    local("outbound-server-local", s);
    local("outbound-client-local", c);
    CloseHandle(c);
    CloseHandle(s);
    // NT paths: \??\pipe\ and \Device\NamedPipe\ for a client open.
    mkname(nm, "ntpath");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 2, 4096, 4096, 0);
    WCHAR ntn[128];
    const char *pre = "\\Device\\NamedPipe\\";
    int k = 0;
    while (*pre)
        ntn[k++] = (WCHAR)*pre++;
    for (int i = 9; nm[i]; i++)
        ntn[k++] = nm[i];
    ntn[k] = 0;
    USTR_ us = {(USHORT)(2 * k), (USHORT)(2 * k + 2), ntn};
    OA_ oa;
    IOSB_ io;
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.ObjectName = &us;
    oa.Attributes = OBJ_CASE_INSENSITIVE_;
    HANDLE h = 0;
    NTSTATUS_ st = NtOpenFile_(&h, GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE, &oa, &io, 0,
                               FILE_SYNCHRONOUS_IO_NONALERT | FILE_NON_DIRECTORY_FILE);
    observe_hex("nt-open-device-path", (ULONG)st);
    if (st >= 0)
        CloseHandle(h);
    // \Device\NamedPipe\ + name of nothing.
    ntn[k - 1] = 'Q';
    st = NtOpenFile_(&h, GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE, &oa, &io, 0, FILE_SYNCHRONOUS_IO_NONALERT);
    observe_hex("nt-open-device-path-absent", (ULONG)st);
    CloseHandle(s);
}

// ---------------------------------------------------------------------
// connect.

static WCHAR thread_name[96];
static volatile LONG thread_client_ok;
static HANDLE thread_client;

static DWORD WINAPI late_client(void *arg) {
    Sleep((DWORD)(ULONG_PTR)arg);
    thread_client = client(thread_name, GENERIC_READ | GENERIC_WRITE, 0);
    InterlockedExchange(&thread_client_ok, thread_client != INVALID_HANDLE_VALUE);
    return 0;
}

static HANDLE sync_server;
static BOOL sync_connect_ok;
static DWORD sync_connect_err;

static DWORD WINAPI sync_connector(void *arg) {
    (void)arg;
    sync_connect_ok = ConnectNamedPipe(sync_server, 0);
    sync_connect_err = GetLastError();
    return 0;
}

static void connects(void) {
    WCHAR nm[96];
    HANDLE ev = new_event(), ev2 = new_event();
    OVERLAPPED o;
    DWORD n = 0;
    mkname(nm, "conn");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    local("listen-local-fresh", s);
    named_info("listen-fresh", s);
    // I/O on a listening instance.
    observe_call("listen-read", rd(s, buf, 10, &n, ev2));
    observe_call("listen-write", wr(s, "x", 1, &n, ev2));
    peek("listen-peek", s);
    observe_call("listen-disconnect", DisconnectNamedPipe(s));
    local("listen-local-after-disconnect", s);
    // A client after the disconnect of a listening instance.
    HANDLE c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("listen-client-after-disconnect", c);
    if (c != INVALID_HANDLE_VALUE)
        CloseHandle(c);
    // Overlapped connect, then a client.
    ov_init(&o, ev);
    started("connect-overlapped", ConnectNamedPipe(s, &o));
    local("connect-pending-local", s);
    observe("connect-pending-at-200", still_pending(&o, 200));
    OVERLAPPED o2;
    ov_init(&o2, ev2);
    started("connect-second-while-pending", ConnectNamedPipe(s, &o2));
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("connect-client", c);
    observe("connect-completed-by-client", !still_pending(&o, 1000));
    ov_result("connect-result", s, &o);
    local("connect-local-connected", s);
    named_info("connect-connected-server", s);
    named_info("connect-connected-client", c);
    // Connect again on a connected instance.
    ov_init(&o, ev);
    started("connect-again-connected", ConnectNamedPipe(s, &o));
    // On a client handle.
    ov_init(&o, ev);
    started("connect-on-client", ConnectNamedPipe(c, &o));
    observe_call("disconnect-on-client", DisconnectNamedPipe(c));
    CloseHandle(c);
    CloseHandle(s);

    // A client that arrives before ConnectNamedPipe, then closes.
    mkname(nm, "early");
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    CloseHandle(c);
    local("early-closed-local", s);
    ov_init(&o, ev);
    started("connect-after-client-closed", ConnectNamedPipe(s, &o));
    observe_call("early-closed-read", rd(s, buf, 10, &n, ev2));
    observe_call("early-closed-disconnect", DisconnectNamedPipe(s));
    ov_init(&o, ev);
    started("early-closed-connect-after-disconnect", ConnectNamedPipe(s, &o));
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("early-closed-new-client", c);
    observe("early-closed-new-connect-done", !still_pending(&o, 1000));
    ov_result("early-closed-new-connect", s, &o);
    if (c != INVALID_HANDLE_VALUE)
        CloseHandle(c);
    CloseHandle(s);
    // ... with data written before closing.
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    WriteFile(c, "abc", 3, &n, 0);
    CloseHandle(c);
    ov_init(&o, ev);
    started("connect-after-client-wrote-and-closed", ConnectNamedPipe(s, &o));
    observe_call("early-data-read", rd(s, buf, 10, &n, ev2));
    observe("early-data-read-n", n);
    observe_call("early-data-read-again", rd(s, buf, 10, &n, ev2));
    CloseHandle(s);
    // ... still open, with data.
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    WriteFile(c, "abc", 3, &n, 0);
    observe_call("early-server-read-before-connect", rd(s, buf, 10, &n, ev2));
    observe("early-server-read-before-connect-n", n);
    observe_call("early-server-write-before-connect", wr(s, "xy", 2, &n, ev2));
    ov_init(&o, ev);
    started("connect-after-client-open", ConnectNamedPipe(s, &o));
    CloseHandle(c);
    CloseHandle(s);

    // Cancel of a pending connect; a client after it.
    mkname(nm, "cancel");
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    ov_init(&o, ev);
    started("cancel-connect-start", ConnectNamedPipe(s, &o));
    observe_call("cancel-connect", CancelIoEx(s, &o));
    observe("cancel-connect-done", !still_pending(&o, 1000));
    ov_result("cancel-connect-result", s, &o);
    local("cancel-connect-local", s);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("cancel-connect-client-after", c);
    ov_init(&o, ev);
    started("cancel-connect-again", ConnectNamedPipe(s, &o));
    if (c != INVALID_HANDLE_VALUE)
        CloseHandle(c);
    CloseHandle(s);
    // CancelIo by the issuing thread.
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    ov_init(&o, ev);
    started("cancelio-connect-start", ConnectNamedPipe(s, &o));
    observe_call("cancelio-connect", CancelIo(s));
    observe("cancelio-connect-done", !still_pending(&o, 1000));
    ov_result("cancelio-connect-result", s, &o);
    // A pending connect when the server handle closes.
    ov_init(&o, ev);
    started("close-connect-start", ConnectNamedPipe(s, &o));
    CloseHandle(s);
    observe("close-connect-done", !still_pending(&o, 1000));
    observe_hex("close-connect-internal", (ULONG)o.Internal);

    // A blocking ConnectNamedPipe and a client from a thread.
    mkname(thread_name, "sync");
    sync_server = server(thread_name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    HANDLE t = CreateThread(0, 0, sync_connector, 0, 0, 0);
    observe("sync-connect-blocked-at-300", WaitForSingleObject(t, 300) == WAIT_TIMEOUT);
    HANDLE t2 = CreateThread(0, 0, late_client, (void *)0, 0, 0);
    DWORD wt = WaitForSingleObject(t, 2000);
    observe("sync-connect-returned", wt == WAIT_OBJECT_0);
    if (wt == WAIT_OBJECT_0) {
        observe("sync-connect-ok", sync_connect_ok);
        observe("sync-connect-err", sync_connect_ok ? 0 : sync_connect_err);
    } else {
        TerminateThread(t, 0);
    }
    WaitForSingleObject(t2, 2000);
    if (thread_client_ok)
        CloseHandle(thread_client);
    CloseHandle(t);
    CloseHandle(t2);
    CloseHandle(sync_server);

    // PIPE_NOWAIT server.
    mkname(nm, "nowait");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_NOWAIT, 1, 4096, 4096, 0);
    observe_call("nowait-connect-no-client", ConnectNamedPipe(s, 0));
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_call("nowait-connect-client", ConnectNamedPipe(s, 0));
    observe_call("nowait-read-empty", ReadFile(s, buf, 10, &n, 0));
    observe_call("nowait-connect-again", ConnectNamedPipe(s, 0));
    CloseHandle(c);
    observe_call("nowait-connect-client-gone", ConnectNamedPipe(s, 0));
    observe_call("nowait-read-client-gone", ReadFile(s, buf, 10, &n, 0));
    DisconnectNamedPipe(s);
    observe_call("nowait-connect-after-disconnect", ConnectNamedPipe(s, 0));
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(ev2);
}

// ---------------------------------------------------------------------
// disconnect.

static void disconnects(void) {
    WCHAR nm[96];
    HANDLE ev = new_event(), ev2 = new_event();
    OVERLAPPED o;
    DWORD n = 0;
    mkname(nm, "disc");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    HANDLE c = client(nm, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED);
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    // Data queued both ways, a read pending on the client.
    wr(c, "toserver", 8, &n, ev2);
    OVERLAPPED co;
    HANDLE cev = new_event();
    ov_init(&co, cev);
    started("disc-client-pending-read", ReadFile(c, buf, 10, &n, &co));
    // A server read pending too? No: data is there. A second client read
    // pends; the server disconnects.
    observe_call("disc-disconnect", DisconnectNamedPipe(s));
    observe("disc-client-read-done", !still_pending(&co, 1000));
    ov_result("disc-client-read-result", c, &co);
    local("disc-server-local", s);
    local("disc-client-local", c);
    named_info("disc-server", s);
    observe_call("disc-client-read", rd(c, buf, 10, &n, ev2));
    observe_call("disc-client-write", wr(c, "x", 1, &n, ev2));
    peek("disc-client-peek", c);
    observe_call("disc-server-read", rd(s, buf, 10, &n, ev2));
    observe_call("disc-server-write", wr(s, "x", 1, &n, ev2));
    observe_call("disc-disconnect-again", DisconnectNamedPipe(s));
    // A new client while the instance is disconnected.
    HANDLE c2 = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("disc-new-client-before-connect", c2);
    if (c2 != INVALID_HANDLE_VALUE)
        CloseHandle(c2);
    observe_call("disc-wait-before-connect", WaitNamedPipeW(nm, 100));
    // Reconnect: the old data is gone.
    ov_init(&o, ev);
    started("disc-reconnect", ConnectNamedPipe(s, &o));
    c2 = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_handle("disc-reconnect-client", c2);
    observe("disc-reconnect-done", !still_pending(&o, 1000));
    peek("disc-reconnect-server-peek", s);
    observe_call("disc-old-client-read-after-reconnect", rd(c, buf, 10, &n, ev2));
    CloseHandle(c);
    // The new client closes: what the server sees.
    CloseHandle(c2);
    local("closed-client-server-local", s);
    observe_call("closed-client-server-read", rd(s, buf, 10, &n, ev2));
    observe_call("closed-client-server-write", wr(s, "x", 1, &n, ev2));
    peek("closed-client-server-peek", s);
    named_info("closed-client-server", s);
    ov_init(&o, ev);
    started("closed-client-connect", ConnectNamedPipe(s, &o));
    // A pending server read when the client closes.
    DisconnectNamedPipe(s);
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED);
    still_pending(&o, 500);
    ov_init(&o, ev);
    started("pending-server-read-before-client-close", ReadFile(s, buf, 10, &n, &o));
    CloseHandle(c);
    observe("pending-server-read-done-by-client-close", !still_pending(&o, 1000));
    ov_result("pending-server-read-by-client-close", s, &o);
    // A pending server read when the server disconnects.
    DisconnectNamedPipe(s);
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED);
    still_pending(&o, 500);
    ov_init(&o, ev);
    started("pending-server-read-before-disconnect", ReadFile(s, buf, 10, &n, &o));
    DisconnectNamedPipe(s);
    observe("pending-server-read-done-by-disconnect", !still_pending(&o, 1000));
    ov_result("pending-server-read-by-disconnect", s, &o);
    // The server closes: what the client sees.
    ov_init(&co, cev);
    started("server-close-client-pending-read", ReadFile(c, buf, 10, &n, &co));
    CloseHandle(s);
    observe("server-close-client-read-done", !still_pending(&co, 1000));
    ov_result("server-close-client-read", c, &co);
    local("server-closed-client-local", c);
    observe_call("server-closed-client-read", rd(c, buf, 10, &n, ev2));
    observe_call("server-closed-client-write", wr(c, "x", 1, &n, ev2));
    CloseHandle(c);
    CloseHandle(ev);
    CloseHandle(ev2);
    CloseHandle(cev);
}

// ---------------------------------------------------------------------
// message mode.

static void messages(void) {
    WCHAR nm[96];
    HANDLE ev = new_event(), ev2 = new_event();
    OVERLAPPED o;
    DWORD n = 0;
    mkname(nm, "msg");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1,
                      4096, 4096, 0);
    HANDLE c = client(nm, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED);
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    named_info("msg-client-default", c);
    pipeinfo("msg-client-class23", c);
    pipeinfo("msg-server-class23", s);
    local("msg-server-local", s);
    // The client writes two messages; the server reads each whole.
    wr(c, "hello", 5, &n, ev2);
    wr(c, "world!!", 7, &n, ev2);
    peek("msg-peek-two", s);
    observe_call("msg-read-1", rd(s, buf, 100, &n, ev2));
    observe("msg-read-1-n", n);
    // A message longer than the buffer.
    observe_call("msg-read-short", rd(s, buf, 3, &n, ev2));
    observe("msg-read-short-n", n);
    peek("msg-peek-rest", s);
    observe_call("msg-read-rest", rd(s, buf, 100, &n, ev2));
    observe("msg-read-rest-n", n);
    observe("msg-read-rest-byte0", buf[0]);
    // A short read, synchronous wording through ReadFile's own count.
    wr(c, "0123456789", 10, &n, ev2);
    ov_init(&o, ev);
    n = 0;
    BOOL ok = ReadFile(s, buf, 4, &n, &o);
    observe_call("msg-readfile-short-immediate", ok);
    observe("msg-readfile-short-immediate-n", n);
    if (!ok && GetLastError() == ERROR_IO_PENDING) {
        still_pending(&o, 1000);
    }
    ov_result("msg-readfile-short-overlapped", s, &o);
    observe_hex("msg-readfile-short-internal", (ULONG)o.Internal);
    observe("msg-readfile-short-internalhigh", (long long)o.InternalHigh);
    rd(s, buf, 100, &n, ev2);
    // A pending short read completed by a long message.
    ov_init(&o, ev);
    started("msg-pending-short-read", ReadFile(s, buf, 4, &n, &o));
    wr(c, "abcdefghij", 10, &n, ev2);
    still_pending(&o, 1000);
    ov_result("msg-pending-short-read-result", s, &o);
    rd(s, buf, 100, &n, ev2);
    observe("msg-pending-short-rest-n", n);
    // A zero-length message.
    observe_call("msg-write-zero", wr(c, "", 0, &n, ev2));
    peek("msg-peek-zero", s);
    local("msg-local-zero", s);
    ov_init(&o, ev);
    started("msg-read-zero-message", ReadFile(s, buf, 100, &n, &o));
    observe("msg-read-zero-message-done", !still_pending(&o, 500));
    ov_result("msg-read-zero-message-result", s, &o);
    if (still_pending(&o, 0)) {
        CancelIoEx(s, &o);
        GetOverlappedResult(s, &o, &n, TRUE);
    }
    // Byte read mode on a message pipe: the server switches.
    DWORD mode = PIPE_READMODE_BYTE;
    observe_call("msg-server-set-byte", SetNamedPipeHandleState(s, &mode, 0, 0));
    wr(c, "abc", 3, &n, ev2);
    wr(c, "defgh", 5, &n, ev2);
    observe_call("msg-byte-read", rd(s, buf, 100, &n, ev2));
    observe("msg-byte-read-n", n);
    wr(c, "abc", 3, &n, ev2);
    wr(c, "defgh", 5, &n, ev2);
    observe_call("msg-byte-read-2", rd(s, buf, 2, &n, ev2));
    observe("msg-byte-read-2-n", n);
    mode = PIPE_READMODE_MESSAGE;
    observe_call("msg-server-set-message", SetNamedPipeHandleState(s, &mode, 0, 0));
    observe_call("msg-read-after-mode", rd(s, buf, 100, &n, ev2));
    observe("msg-read-after-mode-n", n);
    rd(s, buf, 100, &n, ev2);
    // The client in message read mode reads server messages.
    mode = PIPE_READMODE_MESSAGE;
    observe_call("msg-client-set-message", SetNamedPipeHandleState(c, &mode, 0, 0));
    named_info("msg-client-message", c);
    wr(s, "one", 3, &n, ev2);
    wr(s, "three", 5, &n, ev2);
    observe_call("msg-client-read", rd(c, buf, 100, &n, ev2));
    observe("msg-client-read-n", n);
    rd(c, buf, 100, &n, ev2);
    // A message larger than the quota.
    for (unsigned i = 0; i < 10000; i++)
        big[i] = (unsigned char)i;
    OVERLAPPED wo;
    HANDLE wev = new_event();
    ov_init(&wo, wev);
    started("msg-large-write", WriteFile(c, big, 10000, &n, &wo));
    observe("msg-large-write-pending-at-300", still_pending(&wo, 300));
    peek("msg-large-peek", s);
    observe_call("msg-large-read", rd(s, buf, 20000, &n, ev2));
    observe("msg-large-read-n", n);
    observe("msg-large-write-done", !still_pending(&wo, 1000));
    ov_result("msg-large-write-result", c, &wo);
    // nowait message read of nothing.
    mode = PIPE_READMODE_MESSAGE | PIPE_NOWAIT;
    observe_call("msg-set-nowait", SetNamedPipeHandleState(s, &mode, 0, 0));
    observe_call("msg-nowait-read-empty", rd(s, buf, 10, &n, ev2));
    mode = PIPE_READMODE_MESSAGE | PIPE_WAIT;
    SetNamedPipeHandleState(s, &mode, 0, 0);
    // Collection count and timeout on a local pipe.
    DWORD count = 10, timeout = 10;
    observe_call("msg-set-collection", SetNamedPipeHandleState(c, 0, &count, &timeout));
    DWORD state = 0, cur = 0, mc = 0, to = 0;
    observe_call("msg-handlestate-collection-server", GetNamedPipeHandleStateW(s, &state, &cur, &mc, &to, 0, 0));
    observe_call("msg-handlestate-collection-client", GetNamedPipeHandleStateW(c, &state, &cur, &mc, &to, 0, 0));
    WCHAR user[64];
    observe_call("msg-handlestate-user-server", GetNamedPipeHandleStateW(s, 0, 0, 0, 0, user, 64));
    observe_call("msg-handlestate-user-client", GetNamedPipeHandleStateW(c, 0, 0, 0, 0, user, 64));
    CloseHandle(c);
    CloseHandle(s);
    // Byte pipe: message read mode refused?
    mkname(nm, "bytepipe");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    mode = PIPE_READMODE_MESSAGE;
    observe_call("byte-pipe-client-set-message", SetNamedPipeHandleState(c, &mode, 0, 0));
    observe_call("byte-pipe-server-set-message", SetNamedPipeHandleState(s, &mode, 0, 0));
    pipeinfo("byte-pipe-client-class23", c);
    CloseHandle(c);
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(ev2);
    CloseHandle(wev);
}

// ---------------------------------------------------------------------
// transact, call, wait.

/// An echo server on an overlapped instance: connect, read one message,
/// reply "re:" + it, then wait for the client to leave and disconnect.
/// Every wait is bounded.
static HANDLE echo_handle;
static volatile LONG echo_rounds;
static DWORD echo_reply_extra;

static DWORD WINAPI echo_server(void *arg) {
    DWORD rounds = (DWORD)(ULONG_PTR)arg;
    HANDLE ev = new_event(), ev2 = new_event();
    for (DWORD r = 0; r < rounds; r++) {
        OVERLAPPED o;
        ov_init(&o, ev);
        if (!ConnectNamedPipe(echo_handle, &o)) {
            DWORD e = GetLastError();
            if (e == ERROR_IO_PENDING) {
                if (still_pending(&o, 5000)) {
                    CancelIoEx(echo_handle, &o);
                    DWORD n;
                    GetOverlappedResult(echo_handle, &o, &n, TRUE);
                    break;
                }
            } else if (e != ERROR_PIPE_CONNECTED) {
                break;
            }
        }
        DWORD n = 0;
        unsigned char in[300];
        BOOL ok = rd(echo_handle, in, sizeof in, &n, ev2);
        if (!ok && GetLastError() != ERROR_MORE_DATA) {
            DisconnectNamedPipe(echo_handle);
            continue;
        }
        unsigned char reply[400];
        reply[0] = 'r';
        reply[1] = 'e';
        reply[2] = ':';
        for (DWORD i = 0; i < n; i++)
            reply[3 + i] = in[i];
        DWORD len = 3 + n;
        for (DWORD i = 0; i < echo_reply_extra; i++)
            reply[len++] = '+';
        DWORD w = 0;
        wr(echo_handle, reply, len, &w, ev2);
        // Wait for the client to go (a read that fails), bounded.
        rd(echo_handle, in, sizeof in, &n, ev2);
        DisconnectNamedPipe(echo_handle);
        InterlockedIncrement(&echo_rounds);
    }
    CloseHandle(ev);
    CloseHandle(ev2);
    return 0;
}

static void transacts(void) {
    WCHAR nm[96];
    DWORD n = 0;
    mkname(nm, "call");
    echo_handle = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1,
                         4096, 4096, 0);
    echo_reply_extra = 0;
    HANDLE t = CreateThread(0, 0, echo_server, (void *)4, 0, 0);
    Sleep(100);
    // CallNamedPipeW: room for the reply.
    ULONGLONG t0 = now();
    BOOL ok = CallNamedPipeW(nm, "ping", 4, buf, 100, &n, 2000);
    observe_call("call-ok", ok);
    observe("call-ok-n", n);
    observe("call-ok-ms-under-1000", now() - t0 < 1000);
    // Too small for the reply.
    Sleep(100);
    n = 0;
    ok = CallNamedPipeW(nm, "pong", 4, buf, 3, &n, 2000);
    observe_call("call-short", ok);
    observe("call-short-n", n);
    // TransactNamedPipe on an open client in message mode.
    Sleep(100);
    HANDLE c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    DWORD mode = PIPE_READMODE_MESSAGE;
    SetNamedPipeHandleState(c, &mode, 0, 0);
    ok = TransactNamedPipe(c, "abc", 3, buf, 100, &n, 0);
    observe_call("transact-ok", ok);
    observe("transact-ok-n", n);
    CloseHandle(c);
    Sleep(100);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    SetNamedPipeHandleState(c, &mode, 0, 0);
    ok = TransactNamedPipe(c, "abcdef", 6, buf, 4, &n, 0);
    observe_call("transact-short", ok);
    observe("transact-short-n", n);
    ok = ReadFile(c, buf, 100, &n, 0);
    observe_call("transact-short-rest", ok);
    observe("transact-short-rest-n", n);
    CloseHandle(c);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    observe("echo-rounds", echo_rounds);
    CloseHandle(echo_handle);

    // TransactNamedPipe in byte read mode; with data unread.
    mkname(nm, "transact-mode");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_call("transact-byte-readmode", TransactNamedPipe(c, "x", 1, buf, 10, &n, 0));
    mode = PIPE_READMODE_MESSAGE;
    SetNamedPipeHandleState(c, &mode, 0, 0);
    WriteFile(s, "unread", 6, &n, 0);
    observe_call("transact-data-unread", TransactNamedPipe(c, "x", 1, buf, 10, &n, 0));
    CloseHandle(c);
    CloseHandle(s);
    // On a byte pipe.
    mkname(nm, "transact-byte");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    observe_call("transact-byte-pipe", TransactNamedPipe(c, "x", 1, buf, 10, &n, 0));
    CloseHandle(c);
    CloseHandle(s);
    // Overlapped TransactNamedPipe: pending until the reply.
    mkname(nm, "transact-ov");
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 4096,
               4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED);
    SetNamedPipeHandleState(c, &mode, 0, 0);
    HANDLE ev = new_event(), ev2 = new_event();
    OVERLAPPED o;
    ov_init(&o, ev);
    started("transact-overlapped", TransactNamedPipe(c, "q", 1, buf, 10, &n, &o));
    observe("transact-overlapped-pending-at-300", still_pending(&o, 300));
    rd(s, big, 10, &n, ev2);
    observe("transact-overlapped-server-got", n);
    wr(s, "answer", 6, &n, ev2);
    observe("transact-overlapped-done", !still_pending(&o, 1000));
    ov_result("transact-overlapped-result", c, &o);
    CloseHandle(c);
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(ev2);
    // CallNamedPipeW with no server; on a byte pipe; busy with a timeout.
    mkname(nm, "call-absent");
    t0 = now();
    observe_call("call-no-server", CallNamedPipeW(nm, "x", 1, buf, 10, &n, 500));
    observe("call-no-server-ms-under-400", now() - t0 < 400);
    mkname(nm, "call-byte");
    echo_handle = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    echo_rounds = 0;
    t = CreateThread(0, 0, echo_server, (void *)1, 0, 0);
    Sleep(100);
    observe_call("call-byte-pipe", CallNamedPipeW(nm, "x", 1, buf, 10, &n, 500));
    observe("call-byte-pipe-n", n);
    if (WaitForSingleObject(t, 6000) != WAIT_OBJECT_0)
        TerminateThread(t, 0);
    CloseHandle(t);
    CloseHandle(echo_handle);
    mkname(nm, "call-busy");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 4096, 4096, 0);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    t0 = now();
    observe_call("call-busy", CallNamedPipeW(nm, "x", 1, buf, 10, &n, 300));
    observe("call-busy-ms", (long long)(now() - t0));
    CloseHandle(c);
    CloseHandle(s);
}

static HANDLE wait_server;

static DWORD WINAPI late_disconnect(void *arg) {
    Sleep((DWORD)(ULONG_PTR)arg);
    DisconnectNamedPipe(wait_server);
    OVERLAPPED o;
    HANDLE ev = new_event();
    ov_init(&o, ev);
    ConnectNamedPipe(wait_server, &o);
    Sleep(2000);
    CancelIoEx(wait_server, &o);
    DWORD n;
    GetOverlappedResult(wait_server, &o, &n, TRUE);
    CloseHandle(ev);
    return 0;
}

static void waits(void) {
    WCHAR nm[96];
    mkname(nm, "wait-absent");
    ULONGLONG t0 = now();
    observe_call("wait-no-pipe", WaitNamedPipeW(nm, 1000));
    observe("wait-no-pipe-ms-under-500", now() - t0 < 500);
    observe_call("wait-bad-name", WaitNamedPipeW(L"C:\\m9np-not-a-pipe", 100));
    observe_call("wait-not-pipe-device", WaitNamedPipeW(L"\\\\.\\foo\\x", 100));
    mkname(nm, "wait");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
    t0 = now();
    observe_call("wait-listening", WaitNamedPipeW(nm, 1000));
    observe("wait-listening-ms-under-500", now() - t0 < 500);
    HANDLE c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    t0 = now();
    observe_call("wait-busy-300", WaitNamedPipeW(nm, 300));
    observe("wait-busy-300-ms", (long long)(now() - t0));
    t0 = now();
    observe_call("wait-busy-default-0", WaitNamedPipeW(nm, NMPWAIT_USE_DEFAULT_WAIT));
    observe("wait-busy-default-0-ms", (long long)(now() - t0));
    t0 = now();
    observe_call("wait-busy-nowait", WaitNamedPipeW(nm, NMPWAIT_NOWAIT));
    observe("wait-busy-nowait-ms", (long long)(now() - t0));
    // The instance becomes available while waiting.
    wait_server = s;
    HANDLE t = CreateThread(0, 0, late_disconnect, (void *)200, 0, 0);
    t0 = now();
    observe_call("wait-becomes-free", WaitNamedPipeW(nm, 3000));
    observe("wait-becomes-free-ms", (long long)(now() - t0));
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    CloseHandle(c);
    CloseHandle(s);
    // A pipe with a default timeout of 400 ms.
    mkname(nm, "wait-default");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 400);
    c = client(nm, GENERIC_READ | GENERIC_WRITE, 0);
    t0 = now();
    observe_call("wait-busy-default-400", WaitNamedPipeW(nm, NMPWAIT_USE_DEFAULT_WAIT));
    observe("wait-busy-default-400-ms", (long long)(now() - t0));
    CloseHandle(c);
    CloseHandle(s);
}

// ---------------------------------------------------------------------
// race: two clients for the last instance.

static HANDLE race_go;
static HANDLE race_h[2];
static DWORD race_err[2];
static WCHAR race_name[96];

static DWORD WINAPI racer(void *arg) {
    int i = (int)(ULONG_PTR)arg;
    WaitForSingleObject(race_go, 5000);
    race_h[i] = client(race_name, GENERIC_READ | GENERIC_WRITE, 0);
    race_err[i] = race_h[i] == INVALID_HANDLE_VALUE ? GetLastError() : 0;
    return 0;
}

static void races(void) {
    mkname(race_name, "race");
    int both = 0, one = 0, none = 0;
    DWORD other_err = 0;
    for (int round = 0; round < 50; round++) {
        HANDLE s = server(race_name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0);
        race_go = CreateEventW(0, TRUE, FALSE, 0);
        HANDLE t0 = CreateThread(0, 0, racer, (void *)0, 0, 0);
        HANDLE t1 = CreateThread(0, 0, racer, (void *)1, 0, 0);
        Sleep(5);
        SetEvent(race_go);
        WaitForSingleObject(t0, 5000);
        WaitForSingleObject(t1, 5000);
        int ok = (race_h[0] != INVALID_HANDLE_VALUE) + (race_h[1] != INVALID_HANDLE_VALUE);
        if (ok == 2)
            both++;
        else if (ok == 1) {
            one++;
            other_err = race_err[0] | race_err[1];
        } else
            none++;
        for (int i = 0; i < 2; i++)
            if (race_h[i] != INVALID_HANDLE_VALUE)
                CloseHandle(race_h[i]);
        CloseHandle(t0);
        CloseHandle(t1);
        CloseHandle(race_go);
        CloseHandle(s);
    }
    observe("race-rounds-both", both);
    observe("race-rounds-one", one);
    observe("race-rounds-none", none);
    observe("race-loser-err", other_err);
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    NtCreateNamedPipeFile_ = (create_pipe_fn)(void *)GetProcAddress(nt, "NtCreateNamedPipeFile");
    NtOpenFile_ = (open_fn)(void *)GetProcAddress(nt, "NtOpenFile");
    NtQueryInformationFile_ = (qif_fn)(void *)GetProcAddress(nt, "NtQueryInformationFile");
    NtFsControlFile_ = (fsctl_fn)(void *)GetProcAddress(nt, "NtFsControlFile");
    RtlGetLastNtStatus_ = (last_fn)(void *)GetProcAddress(nt, "RtlGetLastNtStatus");
    if (!NtCreateNamedPipeFile_ || !NtOpenFile_ || !NtQueryInformationFile_ || !NtFsControlFile_ ||
        !RtlGetLastNtStatus_) {
        out("m9 npipe probe: missing ntdll export\n");
        ExitProcess(1);
    }
    pid = GetCurrentProcessId();
    out("m9 npipe probe: zero\n");
    zero_reads();
    out("m9 npipe probe: names\n");
    names();
    out("m9 npipe probe: instances\n");
    instances();
    out("m9 npipe probe: clients\n");
    clients();
    out("m9 npipe probe: connects\n");
    connects();
    out("m9 npipe probe: disconnects\n");
    disconnects();
    out("m9 npipe probe: messages\n");
    messages();
    out("m9 npipe probe: transacts\n");
    transacts();
    out("m9 npipe probe: waits\n");
    waits();
    out("m9 npipe probe: races\n");
    races();
    out("m9 npipe probe: done\n");
    ExitProcess(0);
}
