// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 12 (D267): I/O completion ports through kernel32, checked by the
// program itself; the M9 exit fixture "overlapped file read with an IOCP".
// Each family prints "<name>: ok" or "FAIL <name> <detail>"; what the
// documentation leaves open is printed as "observe <name> <value>" and never
// fails. The program prints "m9 iocp: pass" (or "fail") and exits with the
// number of failures. Documented contract (Microsoft Learn: I/O Completion
// Ports, CreateIoCompletionPort, GetQueuedCompletionStatus(Ex),
// PostQueuedCompletionStatus, SetFileCompletionNotificationModes):
//
// - packets: a posted packet comes back with its full 64-bit key, its
//   OVERLAPPED pointer and its count; a timeout returns FALSE, WAIT_TIMEOUT
//   and *lpOverlapped NULL; one thread removing gets the packets in the
//   order they were queued (FIFO); GetQueuedCompletionStatusEx takes several
//   at once, in that order.
// - reads (the exit fixture): eight overlapped reads of a regular file
//   outstanding at once on an associated handle; every one posts exactly one
//   packet with the handle's key, its own OVERLAPPED and its count, and its
//   bytes and Internal/InternalHigh are checked against the file's pattern;
//   a read past the middle of the last block posts its short count; a read
//   at the end fails at once (no packet) or posts a failed packet
//   (GetQueuedCompletionStatus FALSE, ERROR_HANDLE_EOF, *lpOverlapped set).
// - lowbit: an event whose low bit is set is signalled and no packet is
//   queued.
// - skip: with FILE_SKIP_COMPLETION_PORT_ON_SUCCESS a request that succeeds
//   at once (a zero-length write, D264) queues nothing; without it, it does.
// - native observations of the first run (D269), now checked: a wait on a
//   port is satisfied while a packet is queued and takes none; the
//   IO_STATUS_BLOCK is written before the packet is removed; NtReadFile
//   with ApcContext NULL queues no packet; ReadFileEx on an associated
//   handle and associating a synchronous handle fail with
//   ERROR_INVALID_PARAMETER; queued APCs end an alertable removal before a
//   queued packet; INVALID_HANDLE_VALUE with a port and ulCount 0 fail with
//   ERROR_INVALID_PARAMETER.
// - associate: a handle is associated with one port only; a second
//   association fails; a duplicated handle's operations post with the key;
//   CreateIoCompletionPort(file, NULL) creates and associates in one call.
// - concurrency: with a concurrency value of 1 and three waiting threads,
//   at most one thread processes packets while it stays runnable (busy);
//   waiting threads are released last in, first out; a thread that exits
//   while counted lets a waiter take the next packet.
// - close: a GetQueuedCompletionStatus(Ex) blocked on a port whose handle
//   is closed returns FALSE with ERROR_ABANDONED_WAIT_0 and *lpOverlapped
//   NULL; closing a port while reads on its file are outstanding is safe;
//   the process exits with a thread still blocked on a live port.
// - apc: an alertable GetQueuedCompletionStatusEx with no packet ends with
//   WAIT_IO_COMPLETION after running the queued APC.
//
// --expect-pending (minwine, where the io_uring reactor runs every
// asynchronous read): every read of the reads family must pend, so the
// packets come from real pending work.

#include "k32.h"

#define LIMIT 10000
#define SIZE 65536
#define NREADS 8
#define BLOCK 4096
#define STATUS_PENDING_ 0x103
#define ERROR_ABANDONED_WAIT_0_ 735

static int failures;
static int expect_pending;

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
    return (unsigned char)(at * 151u + (at >> 8) * 11u + 7u);
}

static int is_pat(const unsigned char *p, SIZE_T n, unsigned long long at) {
    for (SIZE_T i = 0; i < n; i++)
        if (p[i] != pat(at + i))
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

static LONG_PTR internal(OVERLAPPED *ov) {
    return *(volatile ULONG_PTR *)&ov->Internal;
}

static const WCHAR NAME[] = L"m9_iocp.bin";
static const WCHAR NAME_W[] = L"m9_iocp_w.bin";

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

static HANDLE new_port(DWORD threads) {
    return CreateIoCompletionPort(INVALID_HANDLE_VALUE, 0, 0, threads);
}

/// Remove one packet within `ms`: 1 if TRUE, 0 if FALSE with a packet
/// (*ov set), -1 with none (*ov NULL); the last error in *err.
static int take(HANDLE port, DWORD ms, DWORD *n, ULONG_PTR *key, OVERLAPPED **ov, DWORD *err) {
    *n = 0xDEAD;
    *key = 0xDEAD;
    *ov = (OVERLAPPED *)(ULONG_PTR)0xDEAD;
    SetLastError(0);
    BOOL ok = GetQueuedCompletionStatus(port, n, key, ov, ms);
    *err = GetLastError();
    if (ok)
        return 1;
    return *ov ? 0 : -1;
}

/// No packet is queued: a removal with timeout 0 times out.
static int empty(HANDLE port) {
    DWORD n, err;
    ULONG_PTR key;
    OVERLAPPED *ov;
    return take(port, 0, &n, &key, &ov, &err) == -1 && err == WAIT_TIMEOUT && ov == 0;
}

static const ULONG_PTR KEY = (ULONG_PTR)0xFFEEDDCCBBAA9988ull;
static const ULONG_PTR KEY2 = (ULONG_PTR)0x8000000000000001ull;
#define FAKE_OV(n) ((OVERLAPPED *)(ULONG_PTR)(0x8765432100FEDC00ull + 8 * (n)))

// ---- packets: posting, removing, key and pointer width, FIFO, batches ----

static void packets(void) {
    int bad = 0;
    HANDLE port = new_port(0);
    if (!port)
        return (void)fail("packets create", GetLastError());
    // INVALID_HANDLE_VALUE with an existing port: "must be NULL"; Windows
    // fails it with ERROR_INVALID_PARAMETER (observed, D269).
    SetLastError(0);
    HANDLE again = CreateIoCompletionPort(INVALID_HANDLE_VALUE, port, 0, 0);
    if (again || GetLastError() != ERROR_INVALID_PARAMETER)
        bad++, fail("packets invalid handle with port", GetLastError());
    if (again && again != port)
        CloseHandle(again);
    DWORD n, err;
    ULONG_PTR key;
    OVERLAPPED *ov;
    if (take(port, 0, &n, &key, &ov, &err) != -1 || err != WAIT_TIMEOUT || ov != 0)
        bad++, fail("packets timeout", err);
    if (!PostQueuedCompletionStatus(port, 0xFFFFFFFFu, KEY, FAKE_OV(1)))
        bad++, fail("packets post", GetLastError());
    if (take(port, LIMIT, &n, &key, &ov, &err) != 1 || n != 0xFFFFFFFFu || key != KEY || ov != FAKE_OV(1))
        bad++, fail("packets width", (long long)key);
    // A packet with no OVERLAPPED is a packet too.
    PostQueuedCompletionStatus(port, 3, 4, 0);
    if (take(port, LIMIT, &n, &key, &ov, &err) != 1 || n != 3 || key != 4 || ov != 0)
        bad++, fail("packets null overlapped", n);
    // One remover gets the packets in the order they were queued.
    for (int i = 0; i < 6; i++)
        PostQueuedCompletionStatus(port, 100 + i, KEY2 + i, FAKE_OV(i));
    for (int i = 0; i < 2; i++)
        if (take(port, LIMIT, &n, &key, &ov, &err) != 1 || n != 100u + i || key != KEY2 + i || ov != FAKE_OV(i))
            bad++, fail("packets fifo", i);
    OVERLAPPED_ENTRY e[8];
    ULONG got = 77;
    zero(e, sizeof e);
    if (!GetQueuedCompletionStatusEx(port, e, 3, &got, LIMIT, FALSE) || got != 3)
        bad++, fail("packets batch", got);
    for (ULONG i = 0; i < got && i < 3; i++)
        if (e[i].lpCompletionKey != KEY2 + 2 + i || e[i].lpOverlapped != FAKE_OV(2 + i) ||
            e[i].dwNumberOfBytesTransferred != 102 + i)
            bad++, fail("packets batch entry", i);
    got = 77;
    if (!GetQueuedCompletionStatusEx(port, e, 8, &got, LIMIT, FALSE) || got != 1 || e[0].lpOverlapped != FAKE_OV(5))
        bad++, fail("packets batch rest", got);
    got = 77;
    SetLastError(0);
    if (GetQueuedCompletionStatusEx(port, e, 8, &got, 0, FALSE) || GetLastError() != WAIT_TIMEOUT || got != 0)
        bad++, fail("packets batch timeout", GetLastError());
    // ulCount 0: ERROR_INVALID_PARAMETER (observed, D269).
    SetLastError(0);
    if (GetQueuedCompletionStatusEx(port, e, 0, &got, 0, FALSE) || GetLastError() != ERROR_INVALID_PARAMETER)
        bad++, fail("packets batch count zero", GetLastError());
    // A wait on the port handle is satisfied while a packet is queued and
    // takes none (observed, D269).
    PostQueuedCompletionStatus(port, 9, 9, FAKE_OV(9));
    if (WaitForSingleObject(port, 0) != WAIT_OBJECT_0)
        bad++, fail("packets port wait", 0);
    if (take(port, 0, &n, &key, &ov, &err) != 1 || ov != FAKE_OV(9))
        bad++, fail("packets port wait took the packet", err);
    if (WaitForSingleObject(port, 0) != WAIT_TIMEOUT)
        bad++, fail("packets port wait empty", 0);
    CloseHandle(port);
    report("packets", bad);
}

// ---- reads: the exit fixture ----

static void reads(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    if (h == INVALID_HANDLE_VALUE)
        return (void)fail("reads open", GetLastError());
    HANDLE port = CreateIoCompletionPort(h, 0, KEY, 0);
    if (!port || port == h)
        return (void)fail("reads associate", GetLastError());
    unsigned char *b = big(NREADS * BLOCK);
    fill(b, NREADS * BLOCK, 0xEE);
    OVERLAPPED ov[NREADS];
    int pended = 0, seen[NREADS];
    // Distinct, out-of-order offsets, all outstanding at once.
    for (int i = 0; i < NREADS; i++) {
        seen[i] = 0;
        ov_at(&ov[i], (unsigned long long)((i * 5) % NREADS) * BLOCK + 3, 0);
        DWORD got = 0;
        if (ReadFile(h, b + i * BLOCK, BLOCK, &got, &ov[i])) {
            if (got != BLOCK)
                bad++, fail("reads immediate count", got);
        } else if (GetLastError() == ERROR_IO_PENDING) {
            pended++;
        } else {
            bad++, fail("reads issue", GetLastError());
        }
    }
    observe("reads-pended", pended);
    if (expect_pending && pended != NREADS)
        bad++, fail("reads not all pending", pended);
    for (int k = 0; k < NREADS; k++) {
        DWORD n, err;
        ULONG_PTR key;
        OVERLAPPED *o;
        if (take(port, LIMIT, &n, &key, &o, &err) != 1) {
            bad++, fail("reads packet", err);
            break;
        }
        int i = (int)(o - ov);
        if (i < 0 || i >= NREADS || seen[i]++)
            bad++, fail("reads overlapped", i);
        else if (key != KEY || n != BLOCK)
            bad++, fail("reads key or count", n);
        else if (internal(o) != 0 || o->InternalHigh != BLOCK)
            bad++, fail("reads internal", internal(o));
        else if (!is_pat(b + i * BLOCK, BLOCK, ((unsigned long long)((i * 5) % NREADS)) * BLOCK + 3))
            bad++, fail("reads bytes", i);
    }
    if (!empty(port))
        bad++, fail("reads extra packet", 0);
    // A read past the middle of the last block posts its short count.
    OVERLAPPED one;
    ov_at(&one, SIZE - 100, 0);
    DWORD n = 0, err;
    ULONG_PTR key;
    OVERLAPPED *o;
    fill(b, 256, 0xEE);
    if (!ReadFile(h, b, BLOCK, &n, &one) && GetLastError() != ERROR_IO_PENDING)
        bad++, fail("short issue", GetLastError());
    if (take(port, LIMIT, &n, &key, &o, &err) != 1 || o != &one || n != 100 || !is_pat(b, 100, SIZE - 100) ||
        !all(b + 100, 156, 0xEE))
        bad++, fail("short packet", n);
    // At the end: an immediate failure posts nothing; a pended one posts a
    // failed packet.
    ov_at(&one, SIZE, 0);
    if (ReadFile(h, b, 16, &n, &one)) {
        bad++, fail("eof read succeeded", n);
    } else if (GetLastError() == ERROR_IO_PENDING) {
        int r = take(port, LIMIT, &n, &key, &o, &err);
        if (r != 0 || o != &one || err != ERROR_HANDLE_EOF || key != KEY || n != 0)
            bad++, fail("eof packet", err);
        observe("eof-pended", 1);
    } else {
        if (GetLastError() != ERROR_HANDLE_EOF)
            bad++, fail("eof error", GetLastError());
        if (!empty(port))
            bad++, fail("eof immediate packet", 0);
        observe("eof-pended", 0);
    }
    // The IO_STATUS_BLOCK of a completed request is written before its
    // packet is removed (observed, D269; the I/O Completion Ports page says
    // it is not updated until then).
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    ov_at(&one, 0, ev);
    if (!ReadFile(h, b, 64, &n, &one) && GetLastError() != ERROR_IO_PENDING)
        bad++, fail("iosb issue", GetLastError());
    if (WaitForSingleObject(ev, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("iosb event", 0);
    if (internal(&one) != 0 || one.InternalHigh != 64)
        bad++, fail("iosb before dequeue", internal(&one));
    if (take(port, LIMIT, &n, &key, &o, &err) != 1 || o != &one || n != 64 || !is_pat(b, 64, 0))
        bad++, fail("iosb packet", n);
    if (internal(&one) != 0 || one.InternalHigh != 64)
        bad++, fail("iosb after dequeue", internal(&one));
    CloseHandle(ev);
    VirtualFree(b, 0, MEM_RELEASE);
    CloseHandle(h);
    CloseHandle(port);
    report("reads", bad);
}

// ---- lowbit and skip ----

static void lowbit_and_skip(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    HANDLE port = CreateIoCompletionPort(h, 0, KEY, 0);
    if (!port)
        return (void)fail("lowbit associate", GetLastError());
    unsigned char *b = big(BLOCK);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    OVERLAPPED ov;
    DWORD n = 0;
    ov_at(&ov, 10, (HANDLE)((ULONG_PTR)ev | 1));
    if (!ReadFile(h, b, 32, &n, &ov) && GetLastError() != ERROR_IO_PENDING)
        bad++, fail("lowbit issue", GetLastError());
    if (WaitForSingleObject(ev, LIMIT) != WAIT_OBJECT_0 || !GetOverlappedResult(h, &ov, &n, TRUE) || n != 32 ||
        !is_pat(b, 32, 10))
        bad++, fail("lowbit result", n);
    Sleep(50);
    if (!empty(port))
        bad++, fail("lowbit packet", 0);
    CloseHandle(ev);
    CloseHandle(h);
    CloseHandle(port);

    // A zero-length write completes at once (D264): a packet without the
    // mode, none with it.
    if (!make_file(NAME_W, 16))
        return (void)fail("skip create", GetLastError());
    for (int skip = 0; skip < 2; skip++) {
        h = open_async(NAME_W, GENERIC_READ | GENERIC_WRITE);
        port = CreateIoCompletionPort(h, 0, KEY2, 0);
        if (skip && !SetFileCompletionNotificationModes(
                        h, FILE_SKIP_COMPLETION_PORT_ON_SUCCESS | FILE_SKIP_SET_EVENT_ON_HANDLE))
            bad++, fail("skip set", GetLastError());
        ov_at(&ov, 0, 0);
        if (!WriteFile(h, b, 0, &n, &ov))
            bad++, fail("skip zero write", GetLastError());
        DWORD err;
        ULONG_PTR key;
        OVERLAPPED *o;
        int r = take(port, skip ? 50 : LIMIT, &n, &key, &o, &err);
        if (skip ? r != -1 : (r != 1 || o != &ov || key != KEY2 || n != 0))
            bad++, fail(skip ? "skip packet posted" : "noskip packet missing", r);
        // A request that pends still posts with the mode.
        ov_at(&ov, 0, 0);
        BOOL now = ReadFile(h, b, 16, &n, &ov);
        if (!now && GetLastError() != ERROR_IO_PENDING)
            bad++, fail("skip read", GetLastError());
        r = take(port, now && skip ? 50 : LIMIT, &n, &key, &o, &err);
        if (now && skip ? r != -1 : (r != 1 || o != &ov || n != 16))
            bad++, fail("skip read packet", r);
        if (skip)
            observe("skip-read-pended", !now);
        CloseHandle(h);
        CloseHandle(port);
    }
    VirtualFree(b, 0, MEM_RELEASE);
    report("lowbit-skip", bad);
}

// ---- association ----

typedef LONG(WINAPI *NtReadFile_t)(HANDLE, HANDLE, void *, void *, void *, void *, ULONG, LARGE_INTEGER *, ULONG *);

static VOID CALLBACK ex_routine(DWORD e, DWORD n, LPOVERLAPPED o) {
    (void)e;
    (void)n;
    (void)o;
}

static void associate(void) {
    int bad = 0;
    HANDLE h = open_async(NAME, GENERIC_READ);
    HANDLE port = new_port(0), other = new_port(0);
    if (CreateIoCompletionPort(h, port, KEY, 0) != port)
        bad++, fail("associate", GetLastError());
    SetLastError(0);
    if (CreateIoCompletionPort(h, other, KEY2, 0) != 0 || GetLastError() != ERROR_INVALID_PARAMETER)
        bad++, fail("associate twice", GetLastError());
    SetLastError(0);
    if (CreateIoCompletionPort(h, port, KEY2, 0) != 0)
        bad++, fail("associate same twice", 0);
    // A duplicated handle shares the association.
    HANDLE dup = 0;
    if (!DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &dup, 0, FALSE, DUPLICATE_SAME_ACCESS))
        bad++, fail("associate dup", GetLastError());
    unsigned char b[64];
    OVERLAPPED ov;
    DWORD n = 0, err;
    ULONG_PTR key;
    OVERLAPPED *o;
    ov_at(&ov, 7, 0);
    if (!ReadFile(dup, b, 8, &n, &ov) && GetLastError() != ERROR_IO_PENDING)
        bad++, fail("associate dup read", GetLastError());
    if (take(port, LIMIT, &n, &key, &o, &err) != 1 || key != KEY || o != &ov || n != 8 || !is_pat(b, 8, 7))
        bad++, fail("associate dup packet", (long long)key);
    if (!empty(other))
        bad++, fail("associate other port", 0);
    // NtReadFile with ApcContext NULL (what kernelbase passes for an event
    // whose low bit is set) queues no packet (observed, D269).
    NtReadFile_t nt_read = (NtReadFile_t)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtReadFile");
    if (nt_read) {
        HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
        ULONG_PTR iosb[2] = {0, 0};
        LARGE_INTEGER at;
        at.QuadPart = 1;
        LONG s = nt_read(h, ev, 0, 0, iosb, b, 8, &at, 0);
        if (s != STATUS_PENDING_ && s != 0)
            bad++, fail("ntread null context status", s);
        else if (WaitForSingleObject(ev, LIMIT) != WAIT_OBJECT_0 || iosb[0] != 0 || iosb[1] != 8)
            bad++, fail("ntread null context result", (long long)iosb[0]);
        Sleep(50);
        if (!empty(port))
            bad++, fail("ntread null context packet", 0);
        CloseHandle(ev);
    }
    // ReadFileEx on an associated handle "cannot be used": it fails with
    // ERROR_INVALID_PARAMETER and nothing happens (observed, D269).
    ov_at(&ov, 0, 0);
    SetLastError(0);
    if (ReadFileEx(h, b, 8, &ov, ex_routine) || GetLastError() != ERROR_INVALID_PARAMETER)
        bad++, fail("readex associated", GetLastError());
    if (SleepEx(100, TRUE) == WAIT_IO_COMPLETION || !empty(port))
        bad++, fail("readex associated routine or packet", 0);
    CloseHandle(dup);
    CloseHandle(h);
    // A synchronous handle cannot be associated (the documentation asks for
    // an overlapped one; ERROR_INVALID_PARAMETER observed, D269), and a
    // failed CreateIoCompletionPort(file, NULL) leaves no port behind.
    HANDLE s = CreateFileW(NAME, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    SetLastError(0);
    if (CreateIoCompletionPort(s, other, 5, 0) || GetLastError() != ERROR_INVALID_PARAMETER)
        bad++, fail("associate synchronous", GetLastError());
    SetLastError(0);
    if (CreateIoCompletionPort(s, 0, 5, 0) || GetLastError() != ERROR_INVALID_PARAMETER)
        bad++, fail("associate synchronous new port", GetLastError());
    CloseHandle(s);
    CloseHandle(port);
    CloseHandle(other);
    report("associate", bad);
}

// ---- concurrency ----

static HANDLE cport;
static volatile LONG active, max_active, processed, order[4], order_n;

/// Spin for about `ms` milliseconds without waiting: the thread stays
/// runnable.
static void busy(DWORD ms) {
    LARGE_INTEGER f, t0, t;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&t0);
    do
        QueryPerformanceCounter(&t);
    while ((t.QuadPart - t0.QuadPart) * 1000 < (LONGLONG)ms * f.QuadPart);
}

/// A worker: process packets until one with key 0; each packet's key is
/// how long to be busy (ms); key 1000+ms means wait on an event instead.
static DWORD WINAPI worker(LPVOID p) {
    (void)p;
    for (;;) {
        DWORD n;
        ULONG_PTR key;
        OVERLAPPED *o;
        if (!GetQueuedCompletionStatus(cport, &n, &key, &o, LIMIT) || key == 0)
            return 0;
        LONG now = InterlockedIncrement(&active);
        LONG m = max_active;
        while (now > m && InterlockedCompareExchange(&max_active, now, m) != m)
            m = max_active;
        if (key >= 1000) {
            HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
            WaitForSingleObject(ev, (DWORD)(key - 1000));
            CloseHandle(ev);
        } else {
            busy((DWORD)key);
        }
        InterlockedDecrement(&active);
        InterlockedIncrement(&processed);
    }
}

/// Take one packet, record which thread (its parameter) got it, exit.
static DWORD WINAPI once(LPVOID p) {
    DWORD n;
    ULONG_PTR key;
    OVERLAPPED *o;
    if (GetQueuedCompletionStatus(cport, &n, &key, &o, LIMIT))
        order[InterlockedIncrement(&order_n) - 1] = (LONG)(ULONG_PTR)p;
    return 0;
}

static void wait_processed(LONG n) {
    for (int i = 0; i < LIMIT / 10 && processed < n; i++)
        Sleep(10);
}

static void concurrency(void) {
    int bad = 0;
    // Concurrency 1, three workers, busy handlers: one at a time.
    cport = new_port(1);
    HANDLE t[3];
    for (int i = 0; i < 3; i++)
        t[i] = CreateThread(0, 0, worker, 0, 0, 0);
    Sleep(100);
    active = max_active = processed = 0;
    for (int i = 0; i < 12; i++)
        PostQueuedCompletionStatus(cport, 0, 5, 0);
    wait_processed(12);
    if (processed != 12 || max_active != 1)
        bad++, fail("concurrency busy", max_active * 100 + processed);
    // Handlers that wait: another worker may take a packet (documented).
    max_active = processed = 0;
    for (int i = 0; i < 6; i++)
        PostQueuedCompletionStatus(cport, 0, 1000 + 100, 0);
    wait_processed(6);
    if (processed != 6)
        bad++, fail("concurrency waiting", processed);
    observe("concurrency-waiting-max", max_active);
    for (int i = 0; i < 3; i++)
        PostQueuedCompletionStatus(cport, 0, 0, 0);
    if (WaitForMultipleObjects(3, t, TRUE, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("concurrency end", 0);
    for (int i = 0; i < 3; i++)
        CloseHandle(t[i]);
    CloseHandle(cport);

    // Waiting threads are released last in, first out.
    cport = new_port(8);
    order_n = 0;
    for (int i = 0; i < 3; i++) {
        t[i] = CreateThread(0, 0, once, (LPVOID)(ULONG_PTR)(i + 1), 0, 0);
        Sleep(200);
    }
    for (int i = 0; i < 3; i++) {
        PostQueuedCompletionStatus(cport, 0, 7, 0);
        for (int k = 0; k < 500 && order_n <= i; k++)
            Sleep(10);
    }
    if (order_n != 3 || order[0] != 3 || order[1] != 2 || order[2] != 1)
        bad++, fail("concurrency lifo", order[0] * 100 + order[1] * 10 + order[2]);
    WaitForMultipleObjects(3, t, TRUE, LIMIT);
    for (int i = 0; i < 3; i++)
        CloseHandle(t[i]);
    CloseHandle(cport);

    // Concurrency 1: a thread that took a packet and exits frees the slot.
    cport = new_port(1);
    order_n = 0;
    PostQueuedCompletionStatus(cport, 0, 7, 0);
    HANDLE a = CreateThread(0, 0, once, (LPVOID)1, 0, 0);
    if (WaitForSingleObject(a, LIMIT) != WAIT_OBJECT_0 || order_n != 1)
        bad++, fail("concurrency exit first", order_n);
    HANDLE c = CreateThread(0, 0, once, (LPVOID)2, 0, 0);
    Sleep(100);
    PostQueuedCompletionStatus(cport, 0, 7, 0);
    if (WaitForSingleObject(c, LIMIT) != WAIT_OBJECT_0 || order_n != 2 || order[1] != 2)
        bad++, fail("concurrency exit", order_n);
    CloseHandle(a);
    CloseHandle(c);
    CloseHandle(cport);
    report("concurrency", bad);
}

// ---- close and shutdown ----

static volatile LONG close_result[4];

static DWORD WINAPI blocked_single(LPVOID p) {
    DWORD n;
    ULONG_PTR key;
    OVERLAPPED *o = FAKE_OV(1);
    SetLastError(0);
    BOOL ok = GetQueuedCompletionStatus((HANDLE)p, &n, &key, &o, INFINITE);
    close_result[0] = ok;
    close_result[1] = (LONG)GetLastError();
    close_result[2] = o == 0;
    return 0;
}

static DWORD WINAPI blocked_many(LPVOID p) {
    OVERLAPPED_ENTRY e[2];
    ULONG got = 77;
    SetLastError(0);
    BOOL ok = GetQueuedCompletionStatusEx((HANDLE)p, e, 2, &got, INFINITE, FALSE);
    close_result[3] = ok ? -1 : (LONG)GetLastError();
    return 0;
}

static DWORD WINAPI forever(LPVOID p) {
    DWORD n;
    ULONG_PTR key;
    OVERLAPPED *o;
    GetQueuedCompletionStatus((HANDLE)p, &n, &key, &o, INFINITE);
    return 0;
}

static void close_and_shutdown(void) {
    int bad = 0;
    HANDLE port = new_port(0);
    HANDLE t = CreateThread(0, 0, blocked_single, port, 0, 0);
    Sleep(200);
    CloseHandle(port);
    if (WaitForSingleObject(t, LIMIT) != WAIT_OBJECT_0)
        bad++, fail("close single still blocked", 0);
    else if (close_result[0] || close_result[1] != ERROR_ABANDONED_WAIT_0_ || !close_result[2])
        bad++, fail("close single", close_result[1]);
    CloseHandle(t);
    port = new_port(0);
    t = CreateThread(0, 0, blocked_many, port, 0, 0);
    Sleep(200);
    CloseHandle(port);
    if (WaitForSingleObject(t, LIMIT) != WAIT_OBJECT_0 || close_result[3] != ERROR_ABANDONED_WAIT_0_)
        bad++, fail("close many", close_result[3]);
    CloseHandle(t);
    // Close a port while reads on its file are outstanding, then the file.
    HANDLE h = open_async(NAME, GENERIC_READ);
    port = CreateIoCompletionPort(h, 0, KEY, 0);
    unsigned char *b = big(NREADS * BLOCK);
    OVERLAPPED ov[NREADS];
    HANDLE ev[NREADS];
    for (int i = 0; i < NREADS; i++) {
        ev[i] = CreateEventW(0, TRUE, FALSE, 0);
        ov_at(&ov[i], (unsigned long long)i * BLOCK, ev[i]);
        DWORD n;
        if (!ReadFile(h, b + i * BLOCK, BLOCK, &n, &ov[i]) && GetLastError() != ERROR_IO_PENDING)
            bad++, fail("close read issue", GetLastError());
    }
    CloseHandle(port);
    for (int i = 0; i < NREADS; i++) {
        DWORD n = 0;
        if (!GetOverlappedResult(h, &ov[i], &n, TRUE) || n != BLOCK || !is_pat(b + i * BLOCK, BLOCK, i * BLOCK))
            bad++, fail("close read result", i);
        CloseHandle(ev[i]);
    }
    CloseHandle(h);
    VirtualFree(b, 0, MEM_RELEASE);
    report("close", bad);
}

// ---- apc ----

static volatile LONG apc_runs;

static VOID CALLBACK apc(ULONG_PTR p) {
    (void)p;
    apc_runs++;
}

static void alertable(void) {
    int bad = 0;
    HANDLE port = new_port(0);
    OVERLAPPED_ENTRY e[2];
    ULONG got = 77;
    apc_runs = 0;
    QueueUserAPC(apc, GetCurrentThread(), 0);
    SetLastError(0);
    if (GetQueuedCompletionStatusEx(port, e, 2, &got, LIMIT, TRUE) || GetLastError() != WAIT_IO_COMPLETION ||
        apc_runs != 1 || got != 0)
        bad++, fail("apc", GetLastError());
    // An APC and a packet both queued: the APC comes first and the packet
    // stays (observed, D269; not documented).
    PostQueuedCompletionStatus(port, 1, 2, FAKE_OV(3));
    QueueUserAPC(apc, GetCurrentThread(), 0);
    apc_runs = 0;
    SetLastError(0);
    if (GetQueuedCompletionStatusEx(port, e, 2, &got, LIMIT, TRUE) || GetLastError() != WAIT_IO_COMPLETION ||
        apc_runs != 1)
        bad++, fail("apc and packet", GetLastError());
    got = 0;
    if (!GetQueuedCompletionStatusEx(port, e, 2, &got, 0, TRUE) || got != 1 || e[0].lpOverlapped != FAKE_OV(3))
        bad++, fail("apc and packet left", got);
    CloseHandle(port);
    report("apc", bad);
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
    expect_pending = has(GetCommandLineA(), "--expect-pending");
    if (!make_file(NAME, SIZE)) {
        fail("setup", GetLastError());
        ExitProcess(1);
    }
    packets();
    reads();
    lowbit_and_skip();
    associate();
    concurrency();
    close_and_shutdown();
    alertable();
    // Shutdown: a thread stays blocked on a live port while the process
    // exits.
    HANDLE port = new_port(0);
    CreateThread(0, 0, forever, port, 0, 0);
    Sleep(50);
    out(failures ? "m9 iocp: fail\n" : "m9 iocp: pass\n");
    ExitProcess(failures);
}
