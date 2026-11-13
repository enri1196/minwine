// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 step 2 (D284): named pipes and the zero-length pipe read,
// self-checking against Microsoft's documentation (CreateNamedPipeW,
// ConnectNamedPipe, DisconnectNamedPipe, WaitNamedPipeW, CallNamedPipeW,
// TransactNamedPipe, PeekNamedPipe, GetNamedPipeInfo,
// GetNamedPipeHandleStateW, SetNamedPipeHandleState, ReadFile) and the
// native observations of probe run r1 (docs/m9-evidence/task15-s2-r1-windows)
// where the documentation is silent. Families:
// - zero: a zero-length overlapped read of an empty pipe pends (still at
//   1 s); a write completes it with 0 and the data stays queued; a
//   zero-length write does not complete it; CancelIoEx ends it 995; the
//   writer's close ends it 109; with data queued it completes at once; in
//   message mode a message ends it 234 with 0 and an empty message with 0;
//   a blocking zero-length read waits for data;
// - names: case, the \\.\PIPE\ prefix, forward slashes, the empty name
//   (123), \\.\pipex (2), no server (2), 260 characters (3), instances (0,
//   256: 87; one too many: 231; FILE_FLAG_FIRST_PIPE_INSTANCE: 5; a later
//   instance: 183), another direction (5);
// - connect: a client connects without ConnectNamedPipe; overlapped
//   ConnectNamedPipe pends until a client; 535 when connected; 232 for a
//   client gone; 536 in PIPE_NOWAIT; I/O on a listening instance 536, peek
//   230; CancelIoEx and CancelIo of a pending connect 995, the instance still
//   listening; the server's close ends a pending connect 109 (Internal);
//   a blocking ConnectNamedPipe returns when a client comes;
// - disconnect: queued data discarded; a pending client read, then every
//   client read, write and peek, 233; a second disconnect 233; a client of a
//   disconnected instance 231; reconnect; client close: server read 109,
//   write 232; server close: what the client reads is printed (observe);
// - message: whole messages; a longer message ERROR_MORE_DATA with the rest
//   left (overlapped: FALSE with the count 0, InternalHigh the count); peek's
//   available and left-this-message; empty messages; byte read mode across
//   messages; message read mode on a byte pipe 87; GetNamedPipeInfo flags;
//   GetNamedPipeHandleStateW state;
// - call: TransactNamedPipe (230 on a byte pipe or byte read mode, 231 with
//   unread data, 234 with the count for a short buffer, overlapped pending
//   until the reply), CallNamedPipeW (2 with no server, 231 when busy after
//   its timeout), WaitNamedPipeW (2, TRUE, 121 after the timeout, 161 for a
//   bad name, TRUE when an instance comes back);
// - race: 200 rounds of two clients for the last instance: one wins, the
//   other gets 231;
// - stress: 1,000 rounds of connect, transact and disconnect with an echo
//   server thread, every reply checked;
// - quota (D285): a write that fits completes without the reader; a larger
//   one pends (still at 300 ms) with every byte visible to PeekNamedPipe,
//   and completes whole once read; a 1 MB message on a 4,096-byte pipe
//   reads as one message (234 with the count for a short buffer); when
//   exactly a pending write completes and what a reader's close gives it
//   are printed (observe).
// The program prints "m9 pipes: pass" (or "fail") and exits with the number
// of failures.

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

static create_pipe_fn NtCreateNamedPipeFile_;
static open_fn NtOpenFile_;

static int failures;
static unsigned char buf[65536];
static unsigned char big[65536];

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

/// A call that must fail with `err`.
static void expect_err(const char *what, BOOL ok, DWORD err) {
    DWORD e = GetLastError();
    if (ok || e != err)
        fail(what, ok ? -1 : (long long)e);
}

static void family(const char *name, int before) {
    out(name);
    out(failures == before ? ": ok\n" : ": fail\n");
}

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static int same_bytes(const void *a, const void *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (((const unsigned char *)a)[i] != ((const unsigned char *)b)[i])
            return 0;
    return 1;
}

static DWORD pid;

static void mkname(WCHAR *dst, const char *tag) {
    const char *p = "\\\\.\\pipe\\m9pipes-";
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

static int still_pending(OVERLAPPED *o, DWORD ms) {
    return WaitForSingleObject(o->hEvent, ms) == WAIT_TIMEOUT;
}

/// Overlapped I/O waited for (at most 5 s); a hang is cancelled.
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

static HANDLE server(const WCHAR *name, DWORD open_mode, DWORD pipe_mode, DWORD max, DWORD timeout) {
    return CreateNamedPipeW(name, open_mode, pipe_mode, max, 4096, 4096, timeout, 0);
}

static HANDLE client(const WCHAR *name, DWORD flags) {
    return CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, flags, 0);
}

static DWORD avail(HANDLE h, DWORD *left) {
    DWORD got = 0, total = 0, l = 0;
    if (!PeekNamedPipe(h, buf, 3, &got, &total, &l))
        return 0xFFFFFFFF;
    if (left)
        *left = l;
    return total;
}

// ---------------------------------------------------------------------

static WCHAR root_name[] = L"\\Device\\NamedPipe\\";
static WCHAR empty_name[] = L"";

/// An asynchronous anonymous pipe (read end, write end), 4 KiB quotas.
static BOOL async_pipe(HANDLE *r, HANDLE *w) {
    USTR_ rn = {sizeof root_name - 2, sizeof root_name, root_name};
    OA_ oa;
    IOSB_ io;
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.ObjectName = &rn;
    oa.Attributes = 0x40;
    HANDLE root;
    if (NtOpenFile_(&root, GENERIC_READ | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE, 0) < 0)
        return FALSE;
    USTR_ en = {0, 2, empty_name};
    oa.RootDirectory = root;
    oa.ObjectName = &en;
    LARGE_INTEGER timeout;
    timeout.QuadPart = -1200000000LL;
    NTSTATUS_ s = NtCreateNamedPipeFile_(r, GENERIC_READ | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE, &oa, &io,
                                         FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_CREATE, 0, 0, 0, 0, 1, 4096, 4096,
                                         &timeout);
    CloseHandle(root);
    if (s < 0)
        return FALSE;
    oa.RootDirectory = *r;
    if (NtOpenFile_(w, GENERIC_WRITE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE,
                    FILE_NON_DIRECTORY_FILE) < 0) {
        CloseHandle(*r);
        return FALSE;
    }
    return TRUE;
}

/// The byte-mode zero-length read on reader `r`, writer `w` (observed).
static void zero_bytes(const char *what, HANDLE r, HANDLE w) {
    HANDLE ev = new_event(), wev = new_event();
    OVERLAPPED o;
    DWORD n = 0;
    ov_init(&o, ev);
    BOOL ok = ReadFile(r, buf, 0, &n, &o);
    expect(what, !ok && GetLastError() == ERROR_IO_PENDING, 1);
    expect(what, still_pending(&o, 1000), 2);
    expect(what, wr(w, "", 0, &n, wev), 3);
    expect(what, still_pending(&o, 300), 4);
    expect(what, wr(w, "hello", 5, &n, wev) && n == 5, 5);
    expect(what, !still_pending(&o, 2000), 6);
    expect(what, GetOverlappedResult(r, &o, &n, FALSE) && n == 0, 7);
    expect(what, avail(r, 0) == 5, 8);
    // With data queued: at once, nothing consumed.
    ov_init(&o, ev);
    n = 99;
    expect(what, ReadFile(r, buf, 0, &n, &o) && n == 0, 9);
    expect(what, avail(r, 0) == 5, 10);
    expect(what, rd(r, buf, 64, &n, wev) && n == 5 && same_bytes(buf, "hello", 5), 11);
    // A cancel ends a pending one.
    ov_init(&o, ev);
    expect(what, !ReadFile(r, buf, 0, &n, &o) && GetLastError() == ERROR_IO_PENDING, 12);
    expect(what, CancelIoEx(r, &o), 13);
    expect(what, !still_pending(&o, 2000), 14);
    expect_err(what, GetOverlappedResult(r, &o, &n, FALSE), ERROR_OPERATION_ABORTED);
    // The writer's close ends one with 109.
    ov_init(&o, ev);
    expect(what, !ReadFile(r, buf, 0, &n, &o) && GetLastError() == ERROR_IO_PENDING, 15);
    CloseHandle(w);
    expect(what, !still_pending(&o, 2000), 16);
    expect_err(what, GetOverlappedResult(r, &o, &n, FALSE), ERROR_BROKEN_PIPE);
    ov_init(&o, ev);
    expect_err(what, ReadFile(r, buf, 0, &n, &o), ERROR_BROKEN_PIPE);
    CloseHandle(r);
    CloseHandle(ev);
    CloseHandle(wev);
}

static HANDLE sync_r;
static volatile LONG sync_done;
static BOOL sync_ok;
static DWORD sync_n;

static DWORD WINAPI sync_zero_reader(void *arg) {
    (void)arg;
    DWORD n = 77;
    sync_ok = ReadFile(sync_r, buf, 0, &n, 0);
    sync_n = n;
    InterlockedExchange(&sync_done, 1);
    return 0;
}

static void zero_reads(void) {
    int before = failures;
    HANDLE r, w;
    if (async_pipe(&r, &w))
        zero_bytes("zero-anonymous", r, w);
    else
        fail("zero-anonymous-create", GetLastError());
    WCHAR nm[96];
    mkname(nm, "zero");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 0);
    HANDLE c = client(nm, FILE_FLAG_OVERLAPPED);
    expect("zero-named-setup", s != INVALID_HANDLE_VALUE && c != INVALID_HANDLE_VALUE, GetLastError());
    if (s != INVALID_HANDLE_VALUE && c != INVALID_HANDLE_VALUE)
        zero_bytes("zero-named", c, s);

    // Message mode: a message ends it 234 with 0, an empty message with 0.
    mkname(nm, "zero-msg");
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 0);
    c = client(nm, FILE_FLAG_OVERLAPPED);
    DWORD mode = PIPE_READMODE_MESSAGE, n;
    expect("zero-msg-mode", SetNamedPipeHandleState(c, &mode, 0, 0), GetLastError());
    HANDLE ev = new_event(), wev = new_event();
    OVERLAPPED o;
    ov_init(&o, ev);
    expect("zero-msg-pending", !ReadFile(c, buf, 0, &n, &o) && GetLastError() == ERROR_IO_PENDING, 0);
    expect("zero-msg-pending-1s", still_pending(&o, 1000), 0);
    wr(s, "hello", 5, &n, wev);
    expect("zero-msg-done", !still_pending(&o, 2000), 0);
    expect_err("zero-msg-more-data", GetOverlappedResult(c, &o, &n, FALSE), ERROR_MORE_DATA);
    expect("zero-msg-count", n == 0, n);
    ov_init(&o, ev);
    expect_err("zero-msg-queued", ReadFile(c, buf, 0, &n, &o), ERROR_MORE_DATA);
    expect("zero-msg-kept", rd(c, buf, 64, &n, wev) && n == 5, n);
    ov_init(&o, ev);
    expect("zero-msg-pending-2", !ReadFile(c, buf, 0, &n, &o) && GetLastError() == ERROR_IO_PENDING, 0);
    wr(s, "", 0, &n, wev);
    expect("zero-msg-empty-done", !still_pending(&o, 2000), 0);
    expect("zero-msg-empty", GetOverlappedResult(c, &o, &n, FALSE) && n == 0, GetLastError());
    CloseHandle(c);
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(wev);

    // A blocking zero-length read waits for data (observed).
    HANDLE sw;
    if (CreatePipe(&sync_r, &sw, 0, 0)) {
        HANDLE t = CreateThread(0, 0, sync_zero_reader, 0, 0, 0);
        expect("zero-sync-blocked", WaitForSingleObject(t, 500) == WAIT_TIMEOUT, 0);
        WriteFile(sw, "ab", 2, &n, 0);
        DWORD wt = WaitForSingleObject(t, 3000);
        expect("zero-sync-returned", wt == WAIT_OBJECT_0, wt);
        if (wt == WAIT_OBJECT_0)
            expect("zero-sync-result", sync_ok && sync_n == 0, sync_n);
        else
            TerminateThread(t, 0);
        DWORD a = 0;
        PeekNamedPipe(sync_r, 0, 0, 0, &a, 0);
        expect("zero-sync-kept", a == 2, a);
        CloseHandle(t);
        CloseHandle(sync_r);
        CloseHandle(sw);
    }
    family("zero", before);
}

// ---------------------------------------------------------------------

static void names(void) {
    int before = failures;
    WCHAR nm[300], other[96];
    mkname(nm, "Case");
    mkname(other, "case");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 2, 0);
    expect("names-first", s != INVALID_HANDLE_VALUE && GetLastError() == 0, GetLastError());
    HANDLE c = client(other, 0);
    expect("names-case", c != INVALID_HANDLE_VALUE, GetLastError());
    HANDLE s2 = server(other, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 2, 0);
    expect("names-later-183", s2 != INVALID_HANDLE_VALUE && GetLastError() == ERROR_ALREADY_EXISTS, GetLastError());
    HANDLE s3 = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 2, 0);
    expect_err("names-one-too-many", s3 != INVALID_HANDLE_VALUE, ERROR_PIPE_BUSY);
    // One instance alive of two, as the probe observed it.
    CloseHandle(s2);
    expect_err("names-first-instance",
               server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE, 2, 0) !=
                   INVALID_HANDLE_VALUE,
               ERROR_ACCESS_DENIED);
    expect_err("names-other-direction", server(nm, PIPE_ACCESS_INBOUND, PIPE_TYPE_BYTE, 2, 0) != INVALID_HANDLE_VALUE,
               ERROR_ACCESS_DENIED);
    CloseHandle(c);
    CloseHandle(s);
    // Spellings (observed).
    mkname(nm, "spell");
    nm[4] = 'P', nm[5] = 'I', nm[6] = 'P', nm[7] = 'E';
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0);
    expect("names-upper-prefix", s != INVALID_HANDLE_VALUE, GetLastError());
    mkname(other, "spell");
    for (int i = 0; other[i]; i++)
        if (other[i] == '\\')
            other[i] = '/';
    c = client(other, 0);
    expect("names-forward-slashes", c != INVALID_HANDLE_VALUE, GetLastError());
    CloseHandle(c);
    CloseHandle(s);
    expect_err("names-empty", server(L"\\\\.\\pipe\\", PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0) != INVALID_HANDLE_VALUE,
               ERROR_INVALID_NAME);
    expect_err("names-pipex", server(L"\\\\.\\pipex", PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0) != INVALID_HANDLE_VALUE,
               ERROR_FILE_NOT_FOUND);
    mkname(nm, "absent");
    expect_err("names-no-server", client(nm, 0) != INVALID_HANDLE_VALUE, ERROR_FILE_NOT_FOUND);
    mkname(nm, "len-");
    int n = 0;
    while (nm[n])
        n++;
    while (n < 257)
        nm[n++] = 'x';
    nm[n] = 0;
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0);
    expect("names-257", s != INVALID_HANDLE_VALUE, GetLastError());
    CloseHandle(s);
    while (n < 260)
        nm[n++] = 'x';
    nm[n] = 0;
    expect_err("names-260", server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0) != INVALID_HANDLE_VALUE,
               ERROR_PATH_NOT_FOUND);
    mkname(nm, "bad");
    expect_err("names-max-0", server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 0, 0) != INVALID_HANDLE_VALUE,
               ERROR_INVALID_PARAMETER);
    expect_err("names-max-256", server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 256, 0) != INVALID_HANDLE_VALUE,
               ERROR_INVALID_PARAMETER);
    expect_err("names-no-direction", server(nm, 0, PIPE_TYPE_BYTE, 1, 0) != INVALID_HANDLE_VALUE,
               ERROR_INVALID_PARAMETER);
    expect_err("names-byte-message-read",
               server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_READMODE_MESSAGE, 1, 0) != INVALID_HANDLE_VALUE,
               ERROR_INVALID_PARAMETER);
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, 0);
    DWORD maxi = 0;
    expect("names-unlimited", s != INVALID_HANDLE_VALUE && GetNamedPipeInfo(s, 0, 0, 0, &maxi) && maxi == 255, maxi);
    CloseHandle(s);
    // Directions: the client of an inbound pipe may only write.
    mkname(nm, "inbound");
    s = server(nm, PIPE_ACCESS_INBOUND, PIPE_TYPE_BYTE, 1, 0);
    expect_err("names-inbound-read", client(nm, 0) != INVALID_HANDLE_VALUE, ERROR_ACCESS_DENIED);
    c = CreateFileW(nm, GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    expect("names-inbound-write", c != INVALID_HANDLE_VALUE, GetLastError());
    DWORD w;
    expect_err("names-inbound-server-write", WriteFile(s, "x", 1, &w, 0), ERROR_ACCESS_DENIED);
    expect("names-inbound-data", WriteFile(c, "abc", 3, &w, 0) && ReadFile(s, buf, 10, &w, 0) && w == 3, w);
    CloseHandle(c);
    CloseHandle(s);
    family("names", before);
}

// ---------------------------------------------------------------------

static WCHAR thread_name[96];
static HANDLE thread_client;

static DWORD WINAPI late_client(void *arg) {
    Sleep((DWORD)(ULONG_PTR)arg);
    thread_client = client(thread_name, 0);
    return 0;
}

static HANDLE sync_server;
static BOOL sync_connect_ok;

static DWORD WINAPI sync_connector(void *arg) {
    (void)arg;
    sync_connect_ok = ConnectNamedPipe(sync_server, 0);
    return 0;
}

static void connects(void) {
    int before = failures;
    WCHAR nm[96];
    HANDLE ev = new_event(), ev2 = new_event();
    OVERLAPPED o;
    DWORD n = 0;
    mkname(nm, "conn");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 0);
    expect_err("connect-listen-read", rd(s, buf, 10, &n, ev2), ERROR_PIPE_LISTENING);
    expect_err("connect-listen-write", wr(s, "x", 1, &n, ev2), ERROR_PIPE_LISTENING);
    expect_err("connect-listen-peek", PeekNamedPipe(s, buf, 3, 0, 0, 0), ERROR_BAD_PIPE);
    ov_init(&o, ev);
    expect("connect-pending", !ConnectNamedPipe(s, &o) && GetLastError() == ERROR_IO_PENDING, GetLastError());
    expect("connect-pending-300", still_pending(&o, 300), 0);
    HANDLE c = client(nm, 0);
    expect("connect-client", c != INVALID_HANDLE_VALUE, GetLastError());
    expect("connect-done", !still_pending(&o, 2000), 0);
    expect("connect-result", GetOverlappedResult(s, &o, &n, FALSE), GetLastError());
    ov_init(&o, ev);
    expect_err("connect-again", ConnectNamedPipe(s, &o), ERROR_PIPE_CONNECTED);
    expect_err("connect-on-client", ConnectNamedPipe(c, 0), ERROR_INVALID_FUNCTION);
    expect_err("disconnect-on-client", DisconnectNamedPipe(c), ERROR_INVALID_FUNCTION);
    expect("connect-data", WriteFile(c, "abc", 3, &n, 0) && rd(s, buf, 10, &n, ev2) && n == 3, n);
    CloseHandle(c);
    CloseHandle(s);
    // A client before ConnectNamedPipe: data both ways, then 535.
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 0);
    c = client(nm, 0);
    WriteFile(c, "abc", 3, &n, 0);
    expect("connect-early-read", rd(s, buf, 10, &n, ev2) && n == 3, n);
    expect("connect-early-write", wr(s, "xy", 2, &n, ev2) && n == 2, n);
    ov_init(&o, ev);
    expect_err("connect-early", ConnectNamedPipe(s, &o), ERROR_PIPE_CONNECTED);
    CloseHandle(c);
    CloseHandle(s);
    // A client that wrote and closed before ConnectNamedPipe: 232, its
    // bytes still readable, then 109.
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 0);
    c = client(nm, 0);
    WriteFile(c, "abc", 3, &n, 0);
    CloseHandle(c);
    ov_init(&o, ev);
    expect_err("connect-gone", ConnectNamedPipe(s, &o), ERROR_NO_DATA);
    expect("connect-gone-data", rd(s, buf, 10, &n, ev2) && n == 3, n);
    expect_err("connect-gone-end", rd(s, buf, 10, &n, ev2), ERROR_BROKEN_PIPE);
    expect_err("connect-gone-write", wr(s, "x", 1, &n, ev2), ERROR_NO_DATA);
    CloseHandle(s);
    // Cancels of a pending connect.
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 0);
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    expect("cancel-connect", CancelIoEx(s, &o), GetLastError());
    expect("cancel-connect-done", !still_pending(&o, 2000), 0);
    expect_err("cancel-connect-result", GetOverlappedResult(s, &o, &n, FALSE), ERROR_OPERATION_ABORTED);
    c = client(nm, 0);
    expect("cancel-connect-still-listening", c != INVALID_HANDLE_VALUE, GetLastError());
    CloseHandle(c);
    DisconnectNamedPipe(s);
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    expect("cancelio-connect", CancelIo(s), GetLastError());
    expect("cancelio-connect-done", !still_pending(&o, 2000), 0);
    expect_err("cancelio-connect-result", GetOverlappedResult(s, &o, &n, FALSE), ERROR_OPERATION_ABORTED);
    // The server's close ends a pending connect (observed: PIPE_BROKEN).
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    CloseHandle(s);
    expect("close-connect-done", !still_pending(&o, 2000), 0);
    expect("close-connect-internal", (ULONG)o.Internal == 0xC000014B, (ULONG)o.Internal);
    // A connect cancelled while a client arrives: one of the two outcomes,
    // never both, and the pipe stays usable.
    for (int i = 0; i < 20; i++) {
        s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 0);
        ov_init(&o, ev);
        ConnectNamedPipe(s, &o);
        mkname(thread_name, "conn");
        HANDLE t = CreateThread(0, 0, late_client, (void *)0, 0, 0);
        CancelIoEx(s, &o);
        WaitForSingleObject(t, 5000);
        expect("race-cancel-done", !still_pending(&o, 2000), i);
        BOOL ok = GetOverlappedResult(s, &o, &n, FALSE);
        DWORD e = GetLastError();
        expect("race-cancel-outcome", ok || e == ERROR_OPERATION_ABORTED, e);
        expect("race-cancel-client", thread_client != INVALID_HANDLE_VALUE, i);
        if (thread_client != INVALID_HANDLE_VALUE) {
            DWORD k;
            expect("race-cancel-data", WriteFile(thread_client, "q", 1, &k, 0) && rd(s, buf, 4, &k, ev2) && k == 1, k);
            CloseHandle(thread_client);
        }
        CloseHandle(t);
        CloseHandle(s);
    }
    // A blocking ConnectNamedPipe returns when a client comes.
    mkname(thread_name, "sync");
    sync_server = server(thread_name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0);
    HANDLE t = CreateThread(0, 0, sync_connector, 0, 0, 0);
    expect("sync-connect-blocks", WaitForSingleObject(t, 300) == WAIT_TIMEOUT, 0);
    HANDLE t2 = CreateThread(0, 0, late_client, (void *)0, 0, 0);
    DWORD wt = WaitForSingleObject(t, 5000);
    expect("sync-connect-returns", wt == WAIT_OBJECT_0 && sync_connect_ok, wt);
    if (wt != WAIT_OBJECT_0)
        TerminateThread(t, 0);
    WaitForSingleObject(t2, 5000);
    if (thread_client != INVALID_HANDLE_VALUE)
        CloseHandle(thread_client);
    CloseHandle(t);
    CloseHandle(t2);
    CloseHandle(sync_server);
    // PIPE_NOWAIT.
    mkname(nm, "nowait");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_NOWAIT, 1, 0);
    expect_err("nowait-no-client", ConnectNamedPipe(s, 0), ERROR_PIPE_LISTENING);
    c = client(nm, 0);
    expect_err("nowait-client", ConnectNamedPipe(s, 0), ERROR_PIPE_CONNECTED);
    expect_err("nowait-read-empty", ReadFile(s, buf, 10, &n, 0), ERROR_NO_DATA);
    CloseHandle(c);
    expect_err("nowait-client-gone", ConnectNamedPipe(s, 0), ERROR_NO_DATA);
    expect_err("nowait-read-gone", ReadFile(s, buf, 10, &n, 0), ERROR_BROKEN_PIPE);
    DisconnectNamedPipe(s);
    expect_err("nowait-relisten", ConnectNamedPipe(s, 0), ERROR_PIPE_LISTENING);
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(ev2);
    family("connect", before);
}

// ---------------------------------------------------------------------

static void disconnects(void) {
    int before = failures;
    WCHAR nm[96];
    HANDLE ev = new_event(), ev2 = new_event(), cev = new_event();
    OVERLAPPED o, co;
    DWORD n = 0;
    mkname(nm, "disc");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 0);
    HANDLE c = client(nm, FILE_FLAG_OVERLAPPED);
    wr(c, "toserver", 8, &n, ev2);
    ov_init(&co, cev);
    expect("disc-pending-read", !ReadFile(c, buf, 10, &n, &co) && GetLastError() == ERROR_IO_PENDING, 0);
    expect("disc-disconnect", DisconnectNamedPipe(s), GetLastError());
    expect("disc-pending-done", !still_pending(&co, 2000), 0);
    expect_err("disc-pending-result", GetOverlappedResult(c, &co, &n, FALSE), ERROR_PIPE_NOT_CONNECTED);
    expect_err("disc-client-read", rd(c, buf, 10, &n, ev2), ERROR_PIPE_NOT_CONNECTED);
    expect_err("disc-client-write", wr(c, "x", 1, &n, ev2), ERROR_PIPE_NOT_CONNECTED);
    expect_err("disc-client-peek", PeekNamedPipe(c, buf, 3, 0, 0, 0), ERROR_PIPE_NOT_CONNECTED);
    expect_err("disc-server-read", rd(s, buf, 10, &n, ev2), ERROR_PIPE_NOT_CONNECTED);
    expect_err("disc-server-write", wr(s, "x", 1, &n, ev2), ERROR_PIPE_NOT_CONNECTED);
    expect_err("disc-again", DisconnectNamedPipe(s), ERROR_PIPE_NOT_CONNECTED);
    expect_err("disc-new-client", client(nm, 0) != INVALID_HANDLE_VALUE, ERROR_PIPE_BUSY);
    expect_err("disc-wait", WaitNamedPipeW(nm, 100), ERROR_SEM_TIMEOUT);
    ov_init(&o, ev);
    expect("disc-reconnect", !ConnectNamedPipe(s, &o) && GetLastError() == ERROR_IO_PENDING, GetLastError());
    HANDLE c2 = client(nm, FILE_FLAG_OVERLAPPED);
    expect("disc-reconnect-client", c2 != INVALID_HANDLE_VALUE, GetLastError());
    expect("disc-reconnect-done", !still_pending(&o, 2000), 0);
    expect("disc-old-data-gone", avail(s, 0) == 0, avail(s, 0));
    expect_err("disc-old-client", rd(c, buf, 10, &n, ev2), ERROR_PIPE_NOT_CONNECTED);
    CloseHandle(c);
    // The client closes.
    CloseHandle(c2);
    expect_err("closed-client-read", rd(s, buf, 10, &n, ev2), ERROR_BROKEN_PIPE);
    expect_err("closed-client-write", wr(s, "x", 1, &n, ev2), ERROR_NO_DATA);
    expect_err("closed-client-peek", PeekNamedPipe(s, buf, 3, 0, 0, 0), ERROR_BROKEN_PIPE);
    ov_init(&o, ev);
    expect_err("closed-client-connect", ConnectNamedPipe(s, &o), ERROR_NO_DATA);
    // A pending server read: the client's close (109), the disconnect (233).
    DisconnectNamedPipe(s);
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    c = client(nm, FILE_FLAG_OVERLAPPED);
    still_pending(&o, 1000);
    ov_init(&o, ev);
    expect("pending-read-close", !ReadFile(s, buf, 10, &n, &o) && GetLastError() == ERROR_IO_PENDING, 0);
    CloseHandle(c);
    expect("pending-read-close-done", !still_pending(&o, 2000), 0);
    expect_err("pending-read-close-result", GetOverlappedResult(s, &o, &n, FALSE), ERROR_BROKEN_PIPE);
    DisconnectNamedPipe(s);
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    c = client(nm, FILE_FLAG_OVERLAPPED);
    still_pending(&o, 1000);
    ov_init(&o, ev);
    expect("pending-read-disc", !ReadFile(s, buf, 10, &n, &o) && GetLastError() == ERROR_IO_PENDING, 0);
    DisconnectNamedPipe(s);
    expect("pending-read-disc-done", !still_pending(&o, 2000), 0);
    expect_err("pending-read-disc-result", GetOverlappedResult(s, &o, &n, FALSE), ERROR_PIPE_NOT_CONNECTED);
    CloseHandle(c);
    // The server closes a connected instance: what the client reads.
    ov_init(&o, ev);
    ConnectNamedPipe(s, &o);
    c = client(nm, FILE_FLAG_OVERLAPPED);
    still_pending(&o, 1000);
    wr(s, "bye", 3, &n, ev2);
    CloseHandle(s);
    // Not observed by the probe (D284's default): printed, not asserted.
    BOOL got = rd(c, buf, 10, &n, ev2);
    out("observe server-close-data ");
    dec(got ? (long long)n : -(long long)GetLastError());
    out("\n");
    got = rd(c, buf, 10, &n, ev2);
    out("observe server-close-end ");
    dec(got ? (long long)n : -(long long)GetLastError());
    out("\n");
    CloseHandle(c);
    expect_err("server-close-gone", client(nm, 0) != INVALID_HANDLE_VALUE, ERROR_FILE_NOT_FOUND);
    CloseHandle(ev);
    CloseHandle(ev2);
    CloseHandle(cev);
    family("disconnect", before);
}

// ---------------------------------------------------------------------

static void messages(void) {
    int before = failures;
    WCHAR nm[96];
    HANDLE ev = new_event(), ev2 = new_event();
    OVERLAPPED o;
    DWORD n = 0, left = 0;
    mkname(nm, "msg");
    HANDLE s =
        server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 0);
    HANDLE c = client(nm, FILE_FLAG_OVERLAPPED);
    DWORD flags = 0, state = 9;
    expect("msg-info", GetNamedPipeInfo(c, &flags, 0, 0, 0) && flags == PIPE_TYPE_MESSAGE, flags);
    expect("msg-info-server", GetNamedPipeInfo(s, &flags, 0, 0, 0) && flags == (PIPE_TYPE_MESSAGE | 1), flags);
    expect("msg-client-byte-mode", GetNamedPipeHandleStateW(c, &state, 0, 0, 0, 0, 0) && state == 0, state);
    DWORD mode = PIPE_READMODE_MESSAGE;
    expect("msg-set-mode", SetNamedPipeHandleState(c, &mode, 0, 0), GetLastError());
    expect("msg-state", GetNamedPipeHandleStateW(c, &state, 0, 0, 0, 0, 0) && state == PIPE_READMODE_MESSAGE, state);
    wr(c, "hello", 5, &n, ev2);
    wr(c, "world!!", 7, &n, ev2);
    expect("msg-peek-avail", avail(s, &left) == 12 && left == 2, left);
    expect("msg-read-1", rd(s, buf, 100, &n, ev2) && n == 5 && same_bytes(buf, "hello", 5), n);
    // A longer message: 234, the rest left (observed: overlapped FALSE with
    // the count 0, InternalHigh 3).
    ov_init(&o, ev);
    n = 77;
    BOOL ok = ReadFile(s, buf, 3, &n, &o);
    DWORD e = GetLastError();
    if (!ok && e == ERROR_IO_PENDING) {
        still_pending(&o, 2000);
        ok = GetOverlappedResult(s, &o, &n, FALSE);
        e = GetLastError();
    } else {
        expect("msg-short-count-0", n == 0, n);
    }
    expect("msg-short", !ok && e == ERROR_MORE_DATA, e);
    expect("msg-short-internal", (ULONG)o.Internal == 0x80000005 && o.InternalHigh == 3, (long long)o.InternalHigh);
    expect("msg-short-bytes", same_bytes(buf, "wor", 3), buf[0]);
    expect("msg-peek-rest", avail(s, &left) == 4 && left == 1, left);
    expect("msg-rest", rd(s, buf, 100, &n, ev2) && n == 4 && same_bytes(buf, "ld!!", 4), n);
    // A pending short read completed by a long message.
    ov_init(&o, ev);
    expect("msg-pending-short", !ReadFile(s, buf, 4, &n, &o) && GetLastError() == ERROR_IO_PENDING, 0);
    wr(c, "abcdefghij", 10, &n, ev2);
    still_pending(&o, 2000);
    expect_err("msg-pending-short-result", GetOverlappedResult(s, &o, &n, FALSE), ERROR_MORE_DATA);
    expect("msg-pending-short-count", n == 4, n);
    expect("msg-pending-rest", rd(s, buf, 100, &n, ev2) && n == 6, n);
    // An empty message.
    expect("msg-write-empty", wr(c, "", 0, &n, ev2), GetLastError());
    expect("msg-read-empty", rd(s, buf, 100, &n, ev2) && n == 0, n);
    // Byte read mode reads across messages; a partly read message's rest
    // reads as a message again.
    mode = PIPE_READMODE_BYTE;
    expect("msg-server-byte", SetNamedPipeHandleState(s, &mode, 0, 0), GetLastError());
    wr(c, "abc", 3, &n, ev2);
    wr(c, "defgh", 5, &n, ev2);
    expect("msg-byte-across", rd(s, buf, 100, &n, ev2) && n == 8, n);
    wr(c, "abc", 3, &n, ev2);
    wr(c, "defgh", 5, &n, ev2);
    expect("msg-byte-part", rd(s, buf, 2, &n, ev2) && n == 2, n);
    mode = PIPE_READMODE_MESSAGE;
    SetNamedPipeHandleState(s, &mode, 0, 0);
    expect("msg-rest-as-message", rd(s, buf, 100, &n, ev2) && n == 1 && buf[0] == 'c', n);
    expect("msg-next-message", rd(s, buf, 100, &n, ev2) && n == 5, n);
    // Server to client.
    wr(s, "one", 3, &n, ev2);
    wr(s, "three", 5, &n, ev2);
    expect("msg-client-read", rd(c, buf, 100, &n, ev2) && n == 3, n);
    expect("msg-client-read-2", rd(c, buf, 100, &n, ev2) && n == 5, n);
    // Collection settings on a local pipe: 87.
    DWORD count = 10, timeout = 10;
    expect_err("msg-collection", SetNamedPipeHandleState(c, 0, &count, &timeout), ERROR_INVALID_PARAMETER);
    CloseHandle(c);
    CloseHandle(s);
    // Message read mode on a byte pipe: 87 at both ends.
    mkname(nm, "msg-byte");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0);
    c = client(nm, 0);
    expect_err("msg-on-byte-client", SetNamedPipeHandleState(c, &mode, 0, 0), ERROR_INVALID_PARAMETER);
    expect_err("msg-on-byte-server", SetNamedPipeHandleState(s, &mode, 0, 0), ERROR_INVALID_PARAMETER);
    CloseHandle(c);
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(ev2);
    family("message", before);
}

// ---------------------------------------------------------------------
// D285: a write larger than the free quota, and messages of any size.

static unsigned char *qsrc, *qdst;

static void qpattern(unsigned char *p, DWORD n, unsigned seed) {
    for (DWORD i = 0; i < n; i++)
        p[i] = (unsigned char)(i * 7 + seed + (i >> 8));
}

/// An overlapped read waited for (at most 5 s), whose count is the
/// OVERLAPPED's InternalHigh: an overlapped ReadFile that fails at once
/// with ERROR_MORE_DATA reports 0 bytes read (observed, D284).
static BOOL qrd(HANDLE h, void *p, DWORD len, DWORD *n, HANDLE ev) {
    OVERLAPPED o;
    ov_init(&o, ev);
    *n = 0;
    BOOL ok = ReadFile(h, p, len, n, &o);
    DWORD e = GetLastError();
    if (!ok && e == ERROR_IO_PENDING) {
        if (still_pending(&o, 5000)) {
            CancelIoEx(h, &o);
            GetOverlappedResult(h, &o, n, TRUE);
            SetLastError(ERROR_TIMEOUT);
            return FALSE;
        }
        ok = GetOverlappedResult(h, &o, n, FALSE);
        e = GetLastError();
    }
    *n = (DWORD)o.InternalHigh;
    SetLastError(ok ? 0 : e);
    return ok;
}

/// Overlapped reads of `total` bytes in reads of at most `step` into qdst;
/// `*done_after` the bytes read when the write `wo` was first seen done.
static DWORD qdrain(HANDLE r, DWORD total, DWORD step, OVERLAPPED *wo, long long *done_after, HANDLE ev) {
    DWORD got = 0, n = 0;
    *done_after = -1;
    for (int i = 0; got < total && i < 4096; i++) {
        DWORD want = total - got < step ? total - got : step;
        BOOL ok = qrd(r, qdst + got, want, &n, ev);
        if (!ok && GetLastError() != ERROR_MORE_DATA)
            break;
        got += n;
        if (*done_after < 0 && !still_pending(wo, 20))
            *done_after = got;
    }
    return got;
}

static int qsame(const unsigned char *a, const unsigned char *b, DWORD n) {
    for (DWORD i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static void quota_case(const char *tag, DWORD type) {
    WCHAR nm[96];
    char label[64];
    HANDLE ev = new_event(), wev = new_event();
    DWORD n = 0, left = 0;
    mkname(nm, tag);
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                      type | (type == PIPE_TYPE_MESSAGE ? PIPE_READMODE_MESSAGE : 0), 1, 0);
    HANDLE c = client(nm, FILE_FLAG_OVERLAPPED);
    expect(tag, s != INVALID_HANDLE_VALUE && c != INVALID_HANDLE_VALUE, GetLastError());
    // A write that fits completes without the reader (observed: 4,096 into
    // an empty 4,096-byte pipe).
    qpattern(qsrc, 4096, 1);
    expect("quota-fits", wr(c, qsrc, 4096, &n, ev) && n == 4096, n);
    expect("quota-fits-read", qrd(s, qdst, 8192, &n, ev) && n == 4096 && qsame(qsrc, qdst, 4096), n);
    // A larger write pends with every byte visible, and completes whole
    // once read (observed: pending at 300 ms, 10,000 available, 10,000).
    qpattern(qsrc, 10000, 2);
    OVERLAPPED wo;
    ov_init(&wo, wev);
    BOOL ok = WriteFile(c, qsrc, 10000, &n, &wo);
    expect("quota-large-pends", !ok && GetLastError() == ERROR_IO_PENDING, ok ? -1 : (long long)GetLastError());
    expect("quota-large-pending-at-300", still_pending(&wo, 300), 0);
    expect("quota-large-avail", avail(s, &left) == 10000, left);
    if (type == PIPE_TYPE_MESSAGE)
        expect("quota-large-left", left == 9997, left);
    long long done_after;
    DWORD got = qdrain(s, 10000, 512, &wo, &done_after, ev);
    expect("quota-large-read", got == 10000 && qsame(qsrc, qdst, 10000), got);
    expect("quota-large-done", !still_pending(&wo, 2000), 0);
    expect("quota-large-result", GetOverlappedResult(c, &wo, &n, FALSE) && n == 10000, n);
    // When exactly it completes is printed (D285's default: once what is
    // unread fits the quota, after 6,144 of 10,000 read in 512-byte steps).
    label[0] = 0;
    out("observe quota-");
    out(tag);
    out("-done-after ");
    dec(done_after);
    out("\n");
    // The reader closes with a write pending (D285's default: 109).
    ov_init(&wo, wev);
    ok = WriteFile(c, qsrc, 10000, &n, &wo);
    expect("quota-close-pends", !ok && GetLastError() == ERROR_IO_PENDING, 0);
    CloseHandle(s);
    still_pending(&wo, 2000);
    ok = GetOverlappedResult(c, &wo, &n, FALSE);
    out("observe quota-");
    out(tag);
    out("-reader-close ");
    dec(ok ? 0 : (long long)GetLastError());
    out(" n=");
    dec(n);
    out("\n");
    CloseHandle(c);
    (void)label;
    CloseHandle(ev);
    CloseHandle(wev);
}

static void quotas(void) {
    int before = failures;
    qsrc = (unsigned char *)VirtualAlloc(0, 2 << 20, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    qdst = (unsigned char *)VirtualAlloc(0, 2 << 20, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!qsrc || !qdst) {
        fail("quota-memory", GetLastError());
        return;
    }
    quota_case("byte", PIPE_TYPE_BYTE);
    quota_case("msg", PIPE_TYPE_MESSAGE);
    // A message far above the quota and above 65,536 bytes is one message:
    // a short read is ERROR_MORE_DATA with the buffer filled, the rest
    // follows (D285: Windows takes any size).
    WCHAR nm[96];
    HANDLE ev = new_event(), wev = new_event();
    DWORD n = 0, left = 0;
    mkname(nm, "huge");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 0);
    HANDLE c = client(nm, FILE_FLAG_OVERLAPPED);
    const DWORD big = 1 << 20;
    qpattern(qsrc, big, 3);
    OVERLAPPED wo;
    ov_init(&wo, wev);
    BOOL ok = WriteFile(c, qsrc, big, &n, &wo);
    expect("quota-huge-pends", !ok && GetLastError() == ERROR_IO_PENDING, ok ? -1 : (long long)GetLastError());
    expect("quota-huge-pending-at-100", still_pending(&wo, 100), 0);
    expect("quota-huge-avail", avail(s, &left) == big && left == big - 3, left);
    ok = qrd(s, qdst, 70000, &n, ev);
    expect("quota-huge-short", !ok && GetLastError() == ERROR_MORE_DATA && n == 70000, n);
    expect("quota-huge-short-bytes", qsame(qsrc, qdst, 70000), 0);
    expect("quota-huge-rest", qrd(s, qdst + 70000, big, &n, ev) && n == big - 70000, n);
    expect("quota-huge-bytes", qsame(qsrc, qdst, big), 0);
    expect("quota-huge-done", !still_pending(&wo, 2000) && GetOverlappedResult(c, &wo, &n, FALSE) && n == big, n);
    // Read whole in one read.
    qpattern(qsrc, big, 4);
    ov_init(&wo, wev);
    ok = WriteFile(c, qsrc, big, &n, &wo);
    expect("quota-huge-2-pends", !ok && GetLastError() == ERROR_IO_PENDING, 0);
    expect("quota-huge-whole", qrd(s, qdst, big + 16, &n, ev) && n == big && qsame(qsrc, qdst, big), n);
    expect("quota-huge-2-done", !still_pending(&wo, 2000) && GetOverlappedResult(c, &wo, &n, FALSE) && n == big, n);
    CloseHandle(c);
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(wev);
    family("quota", before);
}

// ---------------------------------------------------------------------

static HANDLE echo_handle;
static volatile LONG echo_rounds;
static volatile LONG echo_bad;

/// Connect, read one message, reply "re:" + it, wait for the client to go,
/// disconnect; `rounds` times. Every wait is bounded.
static DWORD WINAPI echo_server(void *arg) {
    DWORD rounds = (DWORD)(ULONG_PTR)arg;
    HANDLE ev = new_event(), ev2 = new_event();
    unsigned char in[300], reply[400];
    for (DWORD r = 0; r < rounds; r++) {
        OVERLAPPED o;
        ov_init(&o, ev);
        if (!ConnectNamedPipe(echo_handle, &o)) {
            DWORD e = GetLastError();
            if (e == ERROR_IO_PENDING) {
                if (still_pending(&o, 10000)) {
                    CancelIoEx(echo_handle, &o);
                    DWORD n;
                    GetOverlappedResult(echo_handle, &o, &n, TRUE);
                    InterlockedIncrement(&echo_bad);
                    break;
                }
            } else if (e != ERROR_PIPE_CONNECTED) {
                InterlockedIncrement(&echo_bad);
                break;
            }
        }
        DWORD n = 0;
        if (!rd(echo_handle, in, sizeof in, &n, ev2)) {
            DisconnectNamedPipe(echo_handle);
            InterlockedIncrement(&echo_bad);
            continue;
        }
        reply[0] = 'r', reply[1] = 'e', reply[2] = ':';
        for (DWORD i = 0; i < n; i++)
            reply[3 + i] = in[i];
        DWORD w = 0;
        wr(echo_handle, reply, 3 + n, &w, ev2);
        // The client goes: a read that ends.
        rd(echo_handle, in, sizeof in, &n, ev2);
        DisconnectNamedPipe(echo_handle);
        InterlockedIncrement(&echo_rounds);
    }
    CloseHandle(ev);
    CloseHandle(ev2);
    return 0;
}

static void calls(void) {
    int before = failures;
    WCHAR nm[96];
    DWORD n = 0;
    mkname(nm, "call");
    echo_handle =
        server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 0);
    echo_rounds = 0;
    HANDLE t = CreateThread(0, 0, echo_server, (void *)4, 0, 0);
    expect("call-ok", CallNamedPipeW(nm, "ping", 4, buf, 100, &n, 5000) && n == 7 && same_bytes(buf, "re:ping", 7), n);
    n = 0;
    expect_err("call-short", CallNamedPipeW(nm, "pong", 4, buf, 3, &n, 5000), ERROR_MORE_DATA);
    expect("call-short-count", n == 3, n);
    expect("call-wait", WaitNamedPipeW(nm, 5000), GetLastError());
    HANDLE c = client(nm, 0);
    DWORD mode = PIPE_READMODE_MESSAGE;
    SetNamedPipeHandleState(c, &mode, 0, 0);
    expect("transact-ok", TransactNamedPipe(c, "abc", 3, buf, 100, &n, 0) && n == 6, n);
    CloseHandle(c);
    expect("call-wait-2", WaitNamedPipeW(nm, 5000), GetLastError());
    c = client(nm, 0);
    SetNamedPipeHandleState(c, &mode, 0, 0);
    expect_err("transact-short", TransactNamedPipe(c, "abcdef", 6, buf, 4, &n, 0), ERROR_MORE_DATA);
    expect("transact-short-count", n == 4, n);
    expect("transact-short-rest", ReadFile(c, buf, 100, &n, 0) && n == 5, n);
    CloseHandle(c);
    WaitForSingleObject(t, 20000);
    CloseHandle(t);
    expect("echo-rounds", echo_rounds == 4 && echo_bad == 0, echo_rounds);
    CloseHandle(echo_handle);
    // TransactNamedPipe's refusals (observed).
    mkname(nm, "transact");
    HANDLE s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 0);
    c = client(nm, 0);
    expect_err("transact-byte-mode", TransactNamedPipe(c, "x", 1, buf, 10, &n, 0), ERROR_BAD_PIPE);
    SetNamedPipeHandleState(c, &mode, 0, 0);
    WriteFile(s, "unread", 6, &n, 0);
    expect_err("transact-unread", TransactNamedPipe(c, "x", 1, buf, 10, &n, 0), ERROR_PIPE_BUSY);
    CloseHandle(c);
    CloseHandle(s);
    mkname(nm, "transact-byte");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0);
    c = client(nm, 0);
    expect_err("transact-byte-pipe", TransactNamedPipe(c, "x", 1, buf, 10, &n, 0), ERROR_BAD_PIPE);
    CloseHandle(c);
    CloseHandle(s);
    // Overlapped: pending until the reply.
    mkname(nm, "transact-ov");
    s = server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 0);
    c = client(nm, FILE_FLAG_OVERLAPPED);
    SetNamedPipeHandleState(c, &mode, 0, 0);
    HANDLE ev = new_event(), ev2 = new_event();
    OVERLAPPED o;
    ov_init(&o, ev);
    BOOL ok = TransactNamedPipe(c, "q", 1, buf, 10, &n, &o);
    expect("transact-ov-pending", !ok && GetLastError() == ERROR_IO_PENDING, GetLastError());
    expect("transact-ov-pending-300", still_pending(&o, 300), 0);
    expect("transact-ov-server", rd(s, big, 10, &n, ev2) && n == 1, n);
    wr(s, "answer", 6, &n, ev2);
    expect("transact-ov-done", !still_pending(&o, 2000), 0);
    expect("transact-ov-result", GetOverlappedResult(c, &o, &n, FALSE) && n == 6, n);
    CloseHandle(c);
    CloseHandle(s);
    // CallNamedPipeW with no server; busy.
    mkname(nm, "call-absent");
    expect_err("call-no-server", CallNamedPipeW(nm, "x", 1, buf, 10, &n, 500), ERROR_FILE_NOT_FOUND);
    mkname(nm, "call-busy");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 0);
    c = client(nm, 0);
    ULONGLONG t0 = GetTickCount64();
    expect_err("call-busy", CallNamedPipeW(nm, "x", 1, buf, 10, &n, 300), ERROR_PIPE_BUSY);
    expect("call-busy-waited", GetTickCount64() - t0 >= 250, (long long)(GetTickCount64() - t0));
    // WaitNamedPipeW.
    t0 = GetTickCount64();
    expect_err("wait-busy", WaitNamedPipeW(nm, 300), ERROR_SEM_TIMEOUT);
    expect("wait-busy-waited", GetTickCount64() - t0 >= 250, (long long)(GetTickCount64() - t0));
    CloseHandle(c);
    CloseHandle(s);
    mkname(nm, "wait-absent");
    expect_err("wait-absent", WaitNamedPipeW(nm, 1000), ERROR_FILE_NOT_FOUND);
    expect_err("wait-bad-name", WaitNamedPipeW(L"C:\\m9pipes-not-a-pipe", 100), ERROR_BAD_PATHNAME);
    mkname(nm, "wait-listening");
    s = server(nm, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0);
    expect("wait-listening", WaitNamedPipeW(nm, 1000), GetLastError());
    CloseHandle(s);
    CloseHandle(ev);
    CloseHandle(ev2);
    family("call", before);
}

// ---------------------------------------------------------------------

static HANDLE race_go;
static HANDLE race_h[2];
static DWORD race_err[2];
static WCHAR race_name[96];

static DWORD WINAPI racer(void *arg) {
    int i = (int)(ULONG_PTR)arg;
    WaitForSingleObject(race_go, 5000);
    race_h[i] = client(race_name, 0);
    race_err[i] = race_h[i] == INVALID_HANDLE_VALUE ? GetLastError() : 0;
    return 0;
}

static void races(void) {
    int before = failures;
    mkname(race_name, "race");
    for (int round = 0; round < 200; round++) {
        HANDLE s = server(race_name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0);
        race_go = CreateEventW(0, TRUE, FALSE, 0);
        HANDLE t0 = CreateThread(0, 0, racer, (void *)0, 0, 0);
        HANDLE t1 = CreateThread(0, 0, racer, (void *)1, 0, 0);
        SetEvent(race_go);
        WaitForSingleObject(t0, 5000);
        WaitForSingleObject(t1, 5000);
        int ok = (race_h[0] != INVALID_HANDLE_VALUE) + (race_h[1] != INVALID_HANDLE_VALUE);
        expect("race-one-winner", ok == 1, round);
        expect("race-loser-231", (race_err[0] | race_err[1]) == ERROR_PIPE_BUSY, race_err[0] | race_err[1]);
        for (int i = 0; i < 2; i++)
            if (race_h[i] != INVALID_HANDLE_VALUE)
                CloseHandle(race_h[i]);
        CloseHandle(t0);
        CloseHandle(t1);
        CloseHandle(race_go);
        CloseHandle(s);
    }
    family("race", before);
}

static void stress(void) {
    int before = failures;
    WCHAR nm[96];
    mkname(nm, "stress");
    echo_handle =
        server(nm, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 0);
    echo_rounds = 0;
    echo_bad = 0;
    const DWORD rounds = 1000;
    HANDLE t = CreateThread(0, 0, echo_server, (void *)(ULONG_PTR)rounds, 0, 0);
    int bad = 0;
    for (DWORD r = 0; r < rounds; r++) {
        unsigned char msg[16], want[19];
        for (int i = 0; i < 16; i++)
            msg[i] = (unsigned char)(r * 7 + i);
        want[0] = 'r', want[1] = 'e', want[2] = ':';
        for (int i = 0; i < 16; i++)
            want[3 + i] = msg[i];
        DWORD n = 0;
        if (!CallNamedPipeW(nm, msg, 16, buf, 64, &n, 10000) || n != 19 || !same_bytes(buf, want, 19))
            bad++;
    }
    expect("stress-replies", bad == 0, bad);
    expect("stress-server-done", WaitForSingleObject(t, 20000) == WAIT_OBJECT_0, 0);
    expect("stress-rounds", echo_rounds == (LONG)rounds && echo_bad == 0, echo_rounds);
    CloseHandle(t);
    CloseHandle(echo_handle);
    family("stress", before);
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    NtCreateNamedPipeFile_ = (create_pipe_fn)(void *)GetProcAddress(nt, "NtCreateNamedPipeFile");
    NtOpenFile_ = (open_fn)(void *)GetProcAddress(nt, "NtOpenFile");
    if (!NtCreateNamedPipeFile_ || !NtOpenFile_) {
        out("m9 pipes: missing ntdll export\n");
        ExitProcess(1);
    }
    pid = GetCurrentProcessId();
    zero_reads();
    names();
    connects();
    disconnects();
    messages();
    quotas();
    calls();
    races();
    stress();
    out(failures ? "m9 pipes: fail\n" : "m9 pipes: pass\n");
    ExitProcess(failures);
}
