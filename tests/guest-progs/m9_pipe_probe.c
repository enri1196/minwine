// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 step 1 (D282): an observation-only probe of anonymous pipes on
// native Windows. It makes no verdict and has no golden: every line is
// "observe <name> <value>" (values in decimal, NTSTATUS values in hex), and
// the values settle what D282 leaves to native observation, where Microsoft's
// documentation is silent: the error of a write whose reader has closed, the
// buffer sizes CreatePipe gives for nSize, the access of each end, the pipe
// information classes, PeekNamedPipe and SetNamedPipeHandleState on an
// anonymous pipe, and an asynchronous anonymous pipe made with
// NtCreateNamedPipeFile (the ntdll path a program can take to get one).
//
// No call here can block: a read is made only when data or end of file is
// known to be there, or the handle is in PIPE_NOWAIT mode, or it is
// asynchronous. The program prints "m9 pipe probe: done" and exits 0.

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
typedef NTSTATUS_(NTAPI *qif_fn)(HANDLE, IOSB_ *, void *, ULONG, ULONG);
typedef NTSTATUS_(NTAPI *qo_fn)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS_(NTAPI *fsctl_fn)(HANDLE, HANDLE, void *, void *, IOSB_ *, ULONG, void *, ULONG, void *, ULONG);
typedef NTSTATUS_(NTAPI *cancel_fn)(HANDLE, IOSB_ *, IOSB_ *);

static create_pipe_fn NtCreateNamedPipeFile_;
static open_fn NtOpenFile_;
static rw_fn NtReadFile_, NtWriteFile_;
static qif_fn NtQueryInformationFile_;
static qo_fn NtQueryObject_;
static fsctl_fn NtFsControlFile_;
static cancel_fn NtCancelIoFileEx_;

static unsigned char buf[65536];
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

/// A Win32 call's result and its last error.
static void observe_call(const char *what, BOOL ok) {
    DWORD e = GetLastError();
    out("observe ");
    out(what);
    out(ok ? " ok err=" : " fail err=");
    dec(e);
    out("\n");
}

static ULONG u32_at(const unsigned char *p, int at) {
    return (ULONG)p[at] | ((ULONG)p[at + 1] << 8) | ((ULONG)p[at + 2] << 16) | ((ULONG)p[at + 3] << 24);
}

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void label(char *dst, const char *a, const char *b) {
    int n = 0;
    while (*a)
        dst[n++] = *a++;
    while (*b)
        dst[n++] = *b++;
    dst[n] = 0;
}

/// ObjectBasicInformation: the granted access and attributes of a handle.
static void handle_info(const char *end, HANDLE h) {
    char name[96];
    ULONG len = 0;
    zero(info, sizeof info);
    NTSTATUS_ s = NtQueryObject_(h, 0, info, 56, &len);
    label(name, end, "-query-object-status");
    observe_hex(name, (ULONG)s);
    label(name, end, "-granted-access");
    observe_hex(name, u32_at(info, 4));
    label(name, end, "-object-attributes");
    observe_hex(name, u32_at(info, 0));
    DWORD flags = 0;
    GetHandleInformation(h, &flags);
    label(name, end, "-handle-flags");
    observe(name, flags);
    label(name, end, "-file-type");
    observe(name, GetFileType(h));
}

/// The pipe information classes (23, 24, 25), and the classes a file
/// handle usually answers.
static void info_classes(const char *end, HANDLE h) {
    char name[96];
    IOSB_ io;
    static const struct {
        ULONG cls, len;
        const char *n;
    } classes[] = {
        {23, 8, "-class23-pipe"},       {24, 40, "-class24-pipe-local"}, {25, 16, "-class25-pipe-remote"},
        {5, 24, "-class5-standard"},    {9, 256, "-class9-name"},        {14, 8, "-class14-position"},
        {16, 4, "-class16-mode"},       {11, 8, "-class11-link"},       {6, 8, "-class6-internal"},    {8, 4, "-class8-access"},
        {4, 40, "-class4-basic"},
    };
    for (unsigned c = 0; c < sizeof classes / sizeof classes[0]; c++) {
        zero(info, sizeof info);
        zero(&io, sizeof io);
        NTSTATUS_ s = NtQueryInformationFile_(h, &io, info, classes[c].len, classes[c].cls);
        label(name, end, classes[c].n);
        out("observe ");
        out(name);
        out(" status=");
        hex((ULONG)s);
        out(" info=");
        dec((long long)io.Information);
        if (s >= 0) {
            out(" words=");
            for (ULONG i = 0; i + 4 <= classes[c].len && i < 40; i += 4) {
                if (i)
                    out(",");
                dec(u32_at(info, (int)i));
            }
        }
        out("\n");
    }
    // A buffer one byte short of the local class.
    zero(&io, sizeof io);
    NTSTATUS_ s = NtQueryInformationFile_(h, &io, info, 39, 24);
    label(name, end, "-class24-short-status");
    observe_hex(name, (ULONG)s);
}

static void pipe_info(const char *end, HANDLE h) {
    char name[96];
    DWORD flags = 0xAAAA, outsz = 0xAAAA, insz = 0xAAAA, maxinst = 0xAAAA;
    SetLastError(0);
    BOOL ok = GetNamedPipeInfo(h, &flags, &outsz, &insz, &maxinst);
    label(name, end, "-getnamedpipeinfo");
    observe_call(name, ok);
    label(name, end, "-info-flags");
    observe(name, flags);
    label(name, end, "-info-out");
    observe(name, outsz);
    label(name, end, "-info-in");
    observe(name, insz);
    label(name, end, "-info-maxinst");
    observe(name, maxinst);
    DWORD state = 0xAAAA, cur = 0xAAAA;
    SetLastError(0);
    ok = GetNamedPipeHandleStateW(h, &state, &cur, 0, 0, 0, 0);
    label(name, end, "-handlestate");
    observe_call(name, ok);
    label(name, end, "-state");
    observe(name, state);
    label(name, end, "-curinst");
    observe(name, cur);
}

static void sizes(void) {
    static const DWORD asks[] = {0, 1, 512, 4095, 4096, 4097, 65536, 65537, 1048576};
    for (unsigned i = 0; i < sizeof asks / sizeof asks[0]; i++) {
        HANDLE r, w;
        if (!CreatePipe(&r, &w, 0, asks[i])) {
            out("observe size-create ");
            dec(asks[i]);
            out(" fail err=");
            dec(GetLastError());
            out("\n");
            continue;
        }
        DWORD f1, o1, i1, m1, f2, o2, i2, m2;
        GetNamedPipeInfo(r, &f1, &o1, &i1, &m1);
        GetNamedPipeInfo(w, &f2, &o2, &i2, &m2);
        IOSB_ io;
        zero(info, sizeof info);
        NtQueryInformationFile_(r, &io, info, 40, 24);
        ULONG rin = u32_at(info, 16), rout = u32_at(info, 24);
        zero(info, sizeof info);
        NtQueryInformationFile_(w, &io, info, 40, 24);
        ULONG wquota = u32_at(info, 28);
        out("observe size ask=");
        dec(asks[i]);
        out(" read-out=");
        dec(o1);
        out(" read-in=");
        dec(i1);
        out(" write-out=");
        dec(o2);
        out(" write-in=");
        dec(i2);
        out(" local-inbound=");
        dec(rin);
        out(" local-outbound=");
        dec(rout);
        out(" write-quota-available=");
        dec(wquota);
        out("\n");
        // How much a nonblocking writer gets in before the pipe is full.
        DWORD mode = PIPE_NOWAIT;
        BOOL nowait_set = SetNamedPipeHandleState(w, &mode, 0, 0);
        DWORD total = 0, n = 0;
        for (int k = 0; nowait_set && k < 64; k++) {
            n = 0;
            SetLastError(0);
            BOOL ok = WriteFile(w, buf, 4096, &n, 0);
            total += n;
            if (!ok || n == 0)
                break;
        }
        out("observe size-fill ask=");
        dec(asks[i]);
        out(" total=");
        dec(total);
        out(" last-n=");
        dec(n);
        out(" err=");
        dec(GetLastError());
        out("\n");
        CloseHandle(r);
        CloseHandle(w);
    }
}

static void basics(void) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE r, w;
    SetLastError(0);
    BOOL ok = CreatePipe(&r, &w, &sa, 0);
    observe_call("createpipe-inherit", ok);
    handle_info("read", r);
    handle_info("write", w);
    info_classes("read", r);
    info_classes("write", w);
    pipe_info("read", r);
    pipe_info("write", w);

    DWORD n = 0, avail = 0xAAAA, left = 0xAAAA;
    SetLastError(0);
    ok = PeekNamedPipe(r, buf, 16, &n, &avail, &left);
    observe_call("peek-empty", ok);
    observe("peek-empty-read", n);
    observe("peek-empty-avail", avail);
    observe("peek-empty-left", left);

    SetLastError(0);
    ok = WriteFile(w, "hello", 5, &n, 0);
    observe_call("write-five", ok);
    observe("write-five-n", n);
    {
        IOSB_ sio;
        zero(info, sizeof info);
        NtQueryInformationFile_(r, &sio, info, 24, 5);
        out("observe standard-read-after-five words=");
        for (int i = 0; i < 24; i += 4) {
            if (i)
                out(",");
            dec(u32_at(info, i));
        }
        out("\n");
        zero(info, sizeof info);
        NtQueryInformationFile_(w, &sio, info, 24, 5);
        out("observe standard-write-after-five words=");
        for (int i = 0; i < 24; i += 4) {
            if (i)
                out(",");
            dec(u32_at(info, i));
        }
        out("\n");
    }

    n = 0xAAAA, avail = 0xAAAA, left = 0xAAAA;
    SetLastError(0);
    ok = PeekNamedPipe(r, buf, 3, &n, &avail, &left);
    observe_call("peek-three", ok);
    observe("peek-three-read", n);
    observe("peek-three-avail", avail);
    observe("peek-three-left", left);
    observe("peek-three-byte0", buf[0]);
    n = 0xAAAA, avail = 0xAAAA;
    SetLastError(0);
    ok = PeekNamedPipe(r, 0, 0, 0, &avail, 0);
    observe_call("peek-null-buffer", ok);
    observe("peek-null-buffer-avail", avail);
    avail = 0xAAAA;
    SetLastError(0);
    ok = PeekNamedPipe(w, 0, 0, 0, &avail, 0);
    observe_call("peek-write-end", ok);
    observe("peek-write-end-avail", avail);

    zero(info, sizeof info);
    IOSB_ io;
    NtQueryInformationFile_(r, &io, info, 40, 24);
    observe("local-read-available-after-five", u32_at(info, 20));
    observe("local-read-write-quota-after-five", u32_at(info, 28));
    zero(info, sizeof info);
    NtQueryInformationFile_(w, &io, info, 40, 24);
    observe("local-write-read-available-after-five", u32_at(info, 20));
    observe("local-write-write-quota-after-five", u32_at(info, 28));
    observe("local-write-state", u32_at(info, 32));
    observe("local-write-end", u32_at(info, 36));

    // Wrong direction.
    SetLastError(0);
    ok = WriteFile(r, "x", 1, &n, 0);
    observe_call("write-on-read-end", ok);
    SetLastError(0);
    ok = ReadFile(w, buf, 1, &n, 0);
    observe_call("read-on-write-end", ok);
    zero(&io, sizeof io);
    NTSTATUS_ s = NtWriteFile_(r, 0, 0, 0, &io, (void *)"x", 1, 0, 0);
    observe_hex("nt-write-on-read-end", (ULONG)s);
    s = NtReadFile_(w, 0, 0, 0, &io, buf, 1, 0, 0);
    observe_hex("nt-read-on-write-end", (ULONG)s);

    // A read asks more than there is: it returns what is there.
    n = 0;
    SetLastError(0);
    ok = ReadFile(r, buf, 100, &n, 0);
    observe_call("read-more-than-there", ok);
    observe("read-more-than-there-n", n);

    // Zero-length write and read with a peer.
    SetLastError(0);
    ok = WriteFile(w, buf, 0, &n, 0);
    observe_call("write-zero", ok);
    observe("write-zero-n", n);

    // Explicit offsets on a synchronous pipe handle.
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.Offset = 12345;
    SetLastError(0);
    ok = WriteFile(w, "ab", 2, &n, &ov);
    observe_call("write-with-offset", ok);
    observe("write-with-offset-n", n);
    observe("write-with-offset-internalhigh", (long long)ov.InternalHigh);
    zero(&ov, sizeof ov);
    ov.Offset = 999;
    SetLastError(0);
    ok = ReadFile(r, buf, 2, &n, &ov);
    observe_call("read-with-offset", ok);
    observe("read-with-offset-n", n);

    // A duplicate keeps the write end open after the original closes.
    HANDLE w2 = 0;
    ok = DuplicateHandle(GetCurrentProcess(), w, GetCurrentProcess(), &w2, 0, FALSE, DUPLICATE_SAME_ACCESS);
    observe_call("dup-write", ok);
    CloseHandle(w);
    SetLastError(0);
    ok = WriteFile(w2, "abc", 3, &n, 0);
    observe_call("write-through-dup", ok);
    CloseHandle(w2);
    // Buffered data first, then end of file.
    n = 0;
    SetLastError(0);
    ok = ReadFile(r, buf, 10, &n, 0);
    observe_call("read-buffered-after-writer-closed", ok);
    observe("read-buffered-after-writer-closed-n", n);
    n = 0xAAAA;
    SetLastError(0);
    ok = ReadFile(r, buf, 10, &n, 0);
    observe_call("read-after-writer-closed", ok);
    observe("read-after-writer-closed-n", n);
    zero(&io, sizeof io);
    s = NtReadFile_(r, 0, 0, 0, &io, buf, 10, 0, 0);
    observe_hex("nt-read-after-writer-closed", (ULONG)s);
    observe_hex("nt-read-after-writer-closed-iosb", (ULONG)io.Status);
    n = 0xAAAA;
    SetLastError(0);
    ok = ReadFile(r, buf, 0, &n, 0);
    observe_call("read-zero-after-writer-closed", ok);
    n = 0xAAAA, avail = 0xAAAA;
    SetLastError(0);
    ok = PeekNamedPipe(r, buf, 4, &n, &avail, 0);
    observe_call("peek-after-writer-closed", ok);
    zero(info, sizeof info);
    s = NtQueryInformationFile_(r, &io, info, 40, 24);
    observe_hex("local-after-writer-closed-status", (ULONG)s);
    observe("local-after-writer-closed-state", u32_at(info, 32));
    pipe_info("read-after-writer-closed", r);
    CloseHandle(r);

    // A write whose reader has closed.
    if (!CreatePipe(&r, &w, 0, 0)) {
        observe_call("createpipe-2", FALSE);
        return;
    }
    CloseHandle(r);
    n = 0xAAAA;
    SetLastError(0);
    ok = WriteFile(w, "x", 1, &n, 0);
    observe_call("write-after-reader-closed", ok);
    observe("write-after-reader-closed-n", n);
    zero(&io, sizeof io);
    s = NtWriteFile_(w, 0, 0, 0, &io, (void *)"x", 1, 0, 0);
    observe_hex("nt-write-after-reader-closed", (ULONG)s);
    observe_hex("nt-write-after-reader-closed-iosb", (ULONG)io.Status);
    SetLastError(0);
    ok = WriteFile(w, buf, 0, &n, 0);
    observe_call("write-zero-after-reader-closed", ok);
    zero(info, sizeof info);
    s = NtQueryInformationFile_(w, &io, info, 40, 24);
    observe_hex("local-after-reader-closed-status", (ULONG)s);
    observe("local-after-reader-closed-state", u32_at(info, 32));
    CloseHandle(w);

    // A write with data still in the pipe when the reader closes.
    if (!CreatePipe(&r, &w, 0, 0))
        return;
    WriteFile(w, "abc", 3, &n, 0);
    CloseHandle(r);
    SetLastError(0);
    ok = WriteFile(w, "x", 1, &n, 0);
    observe_call("write-after-reader-closed-with-data", ok);
    CloseHandle(w);
}

static void nowait(void) {
    HANDLE r, w;
    if (!CreatePipe(&r, &w, 0, 0))
        return;
    DWORD mode = PIPE_NOWAIT, n = 0;
    SetLastError(0);
    BOOL ok = SetNamedPipeHandleState(r, &mode, 0, 0);
    observe_call("set-nowait-read", ok);
    pipe_info("read-nowait", r);
    IOSB_ io;
    zero(info, sizeof info);
    NtQueryInformationFile_(r, &io, info, 8, 23);
    observe("nowait-class23-readmode", u32_at(info, 0));
    observe("nowait-class23-completion", u32_at(info, 4));
    n = 0xAAAA;
    SetLastError(0);
    ok = ReadFile(r, buf, 4, &n, 0);
    observe_call("nowait-read-empty", ok);
    observe("nowait-read-empty-n", n);
    zero(&io, sizeof io);
    NTSTATUS_ s = NtReadFile_(r, 0, 0, 0, &io, buf, 4, 0, 0);
    observe_hex("nt-nowait-read-empty", (ULONG)s);
    SetLastError(0);
    ok = ReadFile(r, buf, 0, &n, 0);
    observe_call("nowait-read-zero-empty", ok);
    WriteFile(w, "hi", 2, &n, 0);
    n = 0;
    SetLastError(0);
    ok = ReadFile(r, buf, 4, &n, 0);
    observe_call("nowait-read-data", ok);
    observe("nowait-read-data-n", n);
    mode = PIPE_WAIT;
    SetLastError(0);
    ok = SetNamedPipeHandleState(r, &mode, 0, 0);
    observe_call("set-wait-read", ok);
    mode = PIPE_READMODE_MESSAGE;
    SetLastError(0);
    ok = SetNamedPipeHandleState(r, &mode, 0, 0);
    observe_call("set-message-read", ok);
    mode = PIPE_READMODE_BYTE | PIPE_NOWAIT;
    SetLastError(0);
    ok = SetNamedPipeHandleState(w, &mode, 0, 0);
    observe_call("set-nowait-write", ok);
    DWORD count = 4;
    SetLastError(0);
    ok = SetNamedPipeHandleState(w, 0, &count, 0);
    observe_call("set-collect-count", ok);
    mode = 0x10;
    SetLastError(0);
    ok = SetNamedPipeHandleState(w, &mode, 0, 0);
    observe_call("set-bad-mode", ok);
    SetLastError(0);
    ok = SetNamedPipeHandleState(w, 0, 0, 0);
    observe_call("set-nothing", ok);
    // Nonblocking write larger than the buffer.
    n = 0xAAAA;
    SetLastError(0);
    ok = WriteFile(w, buf, 65536, &n, 0);
    observe_call("nowait-write-large", ok);
    observe("nowait-write-large-n", n);
    n = 0xAAAA;
    SetLastError(0);
    ok = WriteFile(w, buf, 16, &n, 0);
    observe_call("nowait-write-full", ok);
    observe("nowait-write-full-n", n);
    // 16 queued of 4,096: a write larger than the free quota, then one that fits.
    n = 0xAAAA;
    SetLastError(0);
    ok = WriteFile(w, buf, 4090, &n, 0);
    observe_call("nowait-write-partly-free", ok);
    observe("nowait-write-partly-free-n", n);
    n = 0xAAAA;
    SetLastError(0);
    ok = WriteFile(w, buf, 4080, &n, 0);
    observe_call("nowait-write-rest", ok);
    observe("nowait-write-rest-n", n);
    CloseHandle(r);
    CloseHandle(w);

    // On a file that is not a pipe.
    HANDLE f = CreateFileW(L"probe-not-a-pipe.txt", GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS,
                           FILE_ATTRIBUTE_NORMAL, 0);
    DWORD flags = 0;
    SetLastError(0);
    ok = GetNamedPipeInfo(f, &flags, 0, 0, 0);
    observe_call("info-on-file", ok);
    mode = PIPE_NOWAIT;
    SetLastError(0);
    ok = SetNamedPipeHandleState(f, &mode, 0, 0);
    observe_call("set-on-file", ok);
    DWORD avail = 0;
    SetLastError(0);
    ok = PeekNamedPipe(f, 0, 0, 0, &avail, 0);
    observe_call("peek-on-file", ok);
    zero(&io, sizeof io);
    s = NtQueryInformationFile_(f, &io, info, 40, 24);
    observe_hex("class24-on-file", (ULONG)s);
    CloseHandle(f);
    SetLastError(0);
    ok = PeekNamedPipe((HANDLE)(ULONG_PTR)0x123456, 0, 0, 0, &avail, 0);
    observe_call("peek-bad-handle", ok);
    // CreatePipe(NULL, ...) faults natively (run 43416024254 ended there
    // with 0xC0000005); it is not called again.
}

static WCHAR root_name[] = L"\\Device\\NamedPipe\\";
static WCHAR empty_name[] = L"";

/// An asynchronous anonymous pipe through ntdll.
static void ntpath(void) {
    USTR_ rn = {sizeof root_name - 2, sizeof root_name, root_name};
    USTR_ en = {0, 2, empty_name};
    OA_ oa;
    IOSB_ io;
    HANDLE root = 0, r = 0, w = 0;
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.ObjectName = &rn;
    NTSTATUS_ s = NtOpenFile_(&root, GENERIC_READ | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE, 0);
    observe_hex("nt-open-root", (ULONG)s);
    observe("nt-open-root-info", (long long)io.Information);
    if (s >= 0) {
        handle_info("root", root);
        observe("root-file-type", GetFileType(root));
    }
    LARGE_INTEGER timeout;
    timeout.QuadPart = -1200000000LL;

    // The absolute root path with no root handle.
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.ObjectName = &rn;
    HANDLE x = 0;
    s = NtCreateNamedPipeFile_(&x, GENERIC_READ | SYNCHRONIZE | FILE_WRITE_ATTRIBUTES, &oa, &io,
                               FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_CREATE, 0, 0, 0, 0, 1, 4096, 4096, &timeout);
    observe_hex("nt-create-absolute-root", (ULONG)s);
    if (s >= 0)
        CloseHandle(x);
    if (!root)
        return;

    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.RootDirectory = root;
    oa.ObjectName = &en;
    zero(&io, sizeof io);
    s = NtCreateNamedPipeFile_(&r, GENERIC_READ | SYNCHRONIZE | FILE_WRITE_ATTRIBUTES, &oa, &io,
                               FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_CREATE, 0, 0, 0, 0, 1, 4096, 4096, &timeout);
    observe_hex("nt-create-anon-async", (ULONG)s);
    observe("nt-create-anon-async-info", (long long)io.Information);
    if (s < 0)
        return;
    handle_info("async-read", r);
    info_classes("async-read", r);

    // A second create on the root with other parameters.
    static const struct {
        ULONG type, readmode, completion, maxinst, disposition, share, options;
        const char *n;
    } variants[] = {
        {1, 1, 0, 1, FILE_CREATE, 3, 0, "nt-create-anon-message"},
        {0, 0, 1, 1, FILE_CREATE, 3, 0, "nt-create-anon-complete-op"},
        {0, 0, 0, 2, FILE_CREATE, 3, 0, "nt-create-anon-maxinst2"},
        {0, 0, 0, 0xFFFFFFFF, FILE_CREATE, 3, 0, "nt-create-anon-maxinst-unlimited"},
        {0, 0, 0, 1, FILE_OPEN_IF, 3, 0, "nt-create-anon-open-if"},
        {0, 0, 0, 1, FILE_OPEN, 3, 0, "nt-create-anon-open"},
        {0, 0, 0, 1, FILE_CREATE, 0, 0, "nt-create-anon-share0"},
        {0, 0, 0, 1, FILE_CREATE, 3, FILE_SYNCHRONOUS_IO_NONALERT, "nt-create-anon-sync"},
        {0, 0, 0, 1, FILE_CREATE, 3, FILE_DIRECTORY_FILE, "nt-create-anon-dirfile"},
        {0, 0, 0, 1, FILE_CREATE, 3, FILE_DELETE_ON_CLOSE, "nt-create-anon-delete-on-close"},
        {2, 0, 0, 1, FILE_CREATE, 3, 0, "nt-create-anon-bad-type"},
        {0, 1, 0, 1, FILE_CREATE, 3, 0, "nt-create-anon-byte-type-message-read"},
    };
    for (unsigned i = 0; i < sizeof variants / sizeof variants[0]; i++) {
        x = 0;
        zero(&io, sizeof io);
        s = NtCreateNamedPipeFile_(&x, GENERIC_READ | SYNCHRONIZE | FILE_WRITE_ATTRIBUTES, &oa, &io, variants[i].share,
                                   variants[i].disposition, variants[i].options, variants[i].type,
                                   variants[i].readmode, variants[i].completion, variants[i].maxinst, 4096, 4096,
                                   &timeout);
        observe_hex(variants[i].n, (ULONG)s);
        if (s >= 0) {
            observe("nt-create-variant-info", (long long)io.Information);
            CloseHandle(x);
        }
    }
    x = 0;
    s = NtCreateNamedPipeFile_(&x, GENERIC_READ | SYNCHRONIZE, &oa, &io, 3, FILE_CREATE, 0, 0, 0, 0, 1, 4096, 4096,
                               0);
    observe_hex("nt-create-anon-null-timeout", (ULONG)s);
    if (s >= 0)
        CloseHandle(x);
    x = 0;
    s = NtCreateNamedPipeFile_(&x, GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE, &oa, &io, 3, FILE_CREATE, 0, 0, 0, 0,
                               1, 0, 0, &timeout);
    observe_hex("nt-create-anon-duplex-zero-quota", (ULONG)s);
    if (s >= 0) {
        info_classes("duplex", x);
        CloseHandle(x);
    }

    // The write end: an open relative to the read end with an empty name.
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.RootDirectory = r;
    oa.ObjectName = &en;
    zero(&io, sizeof io);
    s = NtOpenFile_(&w, GENERIC_WRITE | SYNCHRONIZE | FILE_READ_ATTRIBUTES, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE,
                    FILE_NON_DIRECTORY_FILE);
    observe_hex("nt-open-write-end-async", (ULONG)s);
    observe("nt-open-write-end-async-info", (long long)io.Information);
    if (s < 0)
        return;
    handle_info("async-write", w);
    info_classes("async-write", w);
    HANDLE w2 = 0;
    s = NtOpenFile_(&w2, GENERIC_WRITE | SYNCHRONIZE, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE,
                    FILE_NON_DIRECTORY_FILE);
    observe_hex("nt-open-second-client", (ULONG)s);
    if (s >= 0)
        CloseHandle(w2);

    // A zero-length read of an empty asynchronous pipe.
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    zero(&io, sizeof io);
    s = NtReadFile_(r, ev, 0, 0, &io, buf, 0, 0, 0);
    observe_hex("async-read-zero-empty", (ULONG)s);
    if (s == 0x103) {
        observe("async-read-zero-empty-wait", WaitForSingleObject(ev, 200));
        CancelIoEx(r, 0);
        WaitForSingleObject(ev, 5000);
        observe_hex("async-read-zero-empty-iosb", (ULONG)io.Status);
    }
    ResetEvent(ev);
    // A read with no offset pends until data comes.
    zero(&io, sizeof io);
    io.Status = 0x1234;
    s = NtReadFile_(r, ev, 0, 0, &io, buf, 16, 0, 0);
    observe_hex("async-read-empty", (ULONG)s);
    observe("async-read-empty-wait", WaitForSingleObject(ev, 50));
    observe("async-read-empty-handle-wait", WaitForSingleObject(r, 0));
    DWORD n = 0;
    BOOL ok = WriteFile(w, "data!", 5, &n, 0);
    observe_call("async-write-sync-call", ok);
    observe("async-write-sync-call-n", n);
    observe("async-read-after-write-wait", WaitForSingleObject(ev, 5000));
    observe_hex("async-read-iosb-status", (ULONG)io.Status);
    observe("async-read-iosb-info", (long long)io.Information);

    // An overlapped ReadFile pending, cancelled by CancelIoEx.
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = ev;
    ResetEvent(ev);
    SetLastError(0);
    ok = ReadFile(r, buf, 16, &n, &ov);
    observe_call("overlapped-read-empty", ok);
    SetLastError(0);
    ok = CancelIoEx(r, &ov);
    observe_call("cancelioex", ok);
    observe("cancelled-wait", WaitForSingleObject(ev, 5000));
    SetLastError(0);
    ok = GetOverlappedResult(r, &ov, &n, FALSE);
    observe_call("cancelled-result", ok);
    observe_hex("cancelled-internal", (ULONG)ov.Internal);
    observe("cancelled-n", n);

    // NtCancelIoFileEx of a pending NtReadFile.
    IOSB_ cio;
    ResetEvent(ev);
    zero(&io, sizeof io);
    s = NtReadFile_(r, ev, 0, 0, &io, buf, 16, 0, 0);
    observe_hex("async-read-2", (ULONG)s);
    zero(&cio, sizeof cio);
    s = NtCancelIoFileEx_(r, &io, &cio);
    observe_hex("nt-cancel-ex", (ULONG)s);
    observe_hex("nt-cancel-ex-iosb", (ULONG)cio.Status);
    WaitForSingleObject(ev, 5000);
    observe_hex("nt-cancelled-iosb-status", (ULONG)io.Status);
    observe("nt-cancelled-iosb-info", (long long)io.Information);

    // An overlapped write larger than the buffer pends until read.
    zero(&ov, sizeof ov);
    HANDLE ev2 = CreateEventW(0, TRUE, FALSE, 0);
    ov.hEvent = ev2;
    SetLastError(0);
    ok = WriteFile(w, buf, 20000, &n, &ov);
    observe_call("overlapped-write-large", ok);
    observe("overlapped-write-large-wait", WaitForSingleObject(ev2, 50));
    DWORD got = 0, total = 0;
    for (int k = 0; total < 20000 && k < 100; k++) {
        zero(&io, sizeof io);
        ResetEvent(ev);
        s = NtReadFile_(r, ev, 0, 0, &io, buf + 30000, 8192, 0, 0);
        if (s == 0x103)
            WaitForSingleObject(ev, 5000);
        if (io.Status < 0)
            break;
        got++;
        total += (DWORD)io.Information;
    }
    observe("overlapped-write-large-reads", got);
    observe("overlapped-write-large-total", total);
    observe("overlapped-write-large-done-wait", WaitForSingleObject(ev2, 5000));
    ok = GetOverlappedResult(w, &ov, &n, FALSE);
    observe_call("overlapped-write-large-result", ok);
    observe("overlapped-write-large-n", n);

    // PIPE_NOWAIT on an asynchronous end: an overlapped read of nothing.
    {
        DWORD mode = PIPE_NOWAIT;
        SetLastError(0);
        ok = SetNamedPipeHandleState(r, &mode, 0, 0);
        observe_call("async-set-nowait", ok);
        zero(&ov, sizeof ov);
        ov.hEvent = ev;
        SetLastError(0);
        ok = ReadFile(r, buf, 16, &n, &ov);
        observe_call("async-nowait-read-empty", ok);
        if (!ok && GetLastError() == ERROR_IO_PENDING) {
            CancelIoEx(r, &ov);
            WaitForSingleObject(ev, 5000);
        }
        mode = PIPE_WAIT;
        SetNamedPipeHandleState(r, &mode, 0, 0);
    }

    // A pending read when the writer closes; then a read at end of file.
    ResetEvent(ev);
    zero(&io, sizeof io);
    s = NtReadFile_(r, ev, 0, 0, &io, buf, 16, 0, 0);
    observe_hex("async-read-3", (ULONG)s);
    CloseHandle(w);
    observe("async-read-3-wait", WaitForSingleObject(ev, 5000));
    observe_hex("async-read-3-iosb", (ULONG)io.Status);
    ResetEvent(ev);
    zero(&io, sizeof io);
    s = NtReadFile_(r, ev, 0, 0, &io, buf, 16, 0, 0);
    observe_hex("async-read-at-eof", (ULONG)s);
    observe_hex("async-read-at-eof-iosb", (ULONG)io.Status);
    zero(&ov, sizeof ov);
    ov.hEvent = ev;
    SetLastError(0);
    ok = ReadFile(r, buf, 16, &n, &ov);
    observe_call("overlapped-read-at-eof", ok);
    CloseHandle(r);

    // A pending write when the reader closes.
    zero(&oa, sizeof oa);
    oa.Length = sizeof oa;
    oa.RootDirectory = root;
    oa.ObjectName = &en;
    s = NtCreateNamedPipeFile_(&r, GENERIC_READ | SYNCHRONIZE | FILE_WRITE_ATTRIBUTES, &oa, &io, 3, FILE_CREATE, 0, 0,
                               0, 0, 1, 4096, 4096, &timeout);
    if (s >= 0) {
        oa.RootDirectory = r;
        s = NtOpenFile_(&w, GENERIC_WRITE | SYNCHRONIZE | FILE_READ_ATTRIBUTES, &oa, &io, 3, FILE_NON_DIRECTORY_FILE);
        if (s >= 0) {
            zero(&ov, sizeof ov);
            ov.hEvent = ev2;
            ResetEvent(ev2);
            SetLastError(0);
            ok = WriteFile(w, buf, 20000, &n, &ov);
            observe_call("overlapped-write-reader-closes", ok);
            CloseHandle(r);
            observe("overlapped-write-reader-closes-wait", WaitForSingleObject(ev2, 5000));
            SetLastError(0);
            ok = GetOverlappedResult(w, &ov, &n, FALSE);
            observe_call("overlapped-write-reader-closes-result", ok);
            observe_hex("overlapped-write-reader-closes-internal", (ULONG)ov.Internal);
            observe("overlapped-write-reader-closes-n", n);
            zero(&io, sizeof io);
            s = NtWriteFile_(w, 0, 0, 0, &io, buf, 4, 0, 0);
            observe_hex("async-write-after-reader-closed", (ULONG)s);
            CloseHandle(w);
        } else {
            CloseHandle(r);
        }
    }
    CloseHandle(ev);
    CloseHandle(ev2);
    CloseHandle(root);
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    NtCreateNamedPipeFile_ = (create_pipe_fn)(void *)GetProcAddress(nt, "NtCreateNamedPipeFile");
    NtOpenFile_ = (open_fn)(void *)GetProcAddress(nt, "NtOpenFile");
    NtReadFile_ = (rw_fn)(void *)GetProcAddress(nt, "NtReadFile");
    NtWriteFile_ = (rw_fn)(void *)GetProcAddress(nt, "NtWriteFile");
    NtQueryInformationFile_ = (qif_fn)(void *)GetProcAddress(nt, "NtQueryInformationFile");
    NtQueryObject_ = (qo_fn)(void *)GetProcAddress(nt, "NtQueryObject");
    NtFsControlFile_ = (fsctl_fn)(void *)GetProcAddress(nt, "NtFsControlFile");
    NtCancelIoFileEx_ = (cancel_fn)(void *)GetProcAddress(nt, "NtCancelIoFileEx");
    if (!NtCreateNamedPipeFile_ || !NtOpenFile_ || !NtReadFile_ || !NtWriteFile_ || !NtQueryInformationFile_ ||
        !NtQueryObject_ || !NtFsControlFile_ || !NtCancelIoFileEx_) {
        out("m9 pipe probe: missing ntdll export\n");
        ExitProcess(1);
    }
    for (unsigned i = 0; i < sizeof buf; i++)
        buf[i] = (unsigned char)i;
    basics();
    nowait();
    sizes();

    // FSCTL_PIPE_PEEK through NtFsControlFile, as PeekNamedPipe uses it.
    HANDLE r, w;
    if (CreatePipe(&r, &w, 0, 0)) {
        DWORD n;
        WriteFile(w, "peek!", 5, &n, 0);
        IOSB_ io;
        zero(&io, sizeof io);
        zero(info, sizeof info);
        NTSTATUS_ s = NtFsControlFile_(r, 0, 0, 0, &io, 0x11400C, 0, 0, info, 24);
        observe_hex("fsctl-peek-status", (ULONG)s);
        observe("fsctl-peek-info", (long long)io.Information);
        out("observe fsctl-peek-words ");
        for (int i = 0; i < 24; i += 4) {
            if (i)
                out(",");
            dec(u32_at(info, i));
        }
        out("\n");
        zero(&io, sizeof io);
        s = NtFsControlFile_(r, 0, 0, 0, &io, 0x11400C, 0, 0, info, 15);
        observe_hex("fsctl-peek-short-status", (ULONG)s);
        zero(&io, sizeof io);
        s = NtFsControlFile_(r, 0, 0, 0, &io, 0x11400C, 0, 0, info, 16);
        observe_hex("fsctl-peek-header-only-status", (ULONG)s);
        observe("fsctl-peek-header-only-info", (long long)io.Information);
        zero(&io, sizeof io);
        s = NtFsControlFile_(w, 0, 0, 0, &io, 0x11400C, 0, 0, info, 24);
        observe_hex("fsctl-peek-write-end-status", (ULONG)s);
        CloseHandle(r);
        CloseHandle(w);
    }
    ntpath();
    out("m9 pipe probe: done\n");
    ExitProcess(0);
}
