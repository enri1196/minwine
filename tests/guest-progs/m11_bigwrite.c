// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// D985: reads with an event, an APC routine or a completion port, reads of
// an overlapped handle, and every write of a regular file move the caller's
// whole length, however long; 64 MiB is only minwine's internal round size.
// D983 did this for synchronous reads (m11_bigread). The program writes an
// 80 MiB + 123 byte file in one synchronous WriteFile, reads it back whole
// through an overlapped handle with an event (GetOverlappedResult), with
// ReadFileEx and its completion routine, and through a completion port;
// then writes 70 MiB in one overlapped WriteFile and reads that back. Every
// byte is checked against the pattern it was written with. Whether a call
// pends is not printed: Windows may complete a cached read at once; nor
// is the last error after a call that succeeds.

#include "k32.h"

#define MIB (1024u * 1024u)
#define SIZE (80u * MIB + 123u)

static unsigned char pattern(DWORD i) {
    return (unsigned char)(i * 7u + (i >> 20));
}

static unsigned char pattern2(DWORD i) {
    return (unsigned char)(i * 13u + 5u + (i >> 19));
}

/// The `n` bytes at `buf` are the pattern's from `from`.
static int matches(const unsigned char *buf, DWORD from, DWORD n, unsigned char (*p)(DWORD)) {
    for (DWORD i = 0; i < n; i++)
        if (buf[i] != p(from + i))
            return 0;
    return 1;
}

static void clear(unsigned char *buf, DWORD n) {
    for (DWORD i = 0; i < n; i += 4096)
        buf[i] = 0;
}

static void count(const char *label, DWORD n) {
    out(label);
    out(" count ");
    dec(n);
    out("\n");
}

/// A ReadFile or WriteFile on an overlapped handle started: TRUE now, or
/// FALSE with ERROR_IO_PENDING.
static int started(BOOL ok) {
    return ok || GetLastError() == ERROR_IO_PENDING;
}

static DWORD apc_calls, apc_error, apc_count;

static void CALLBACK done(DWORD error, DWORD n, LPOVERLAPPED ov) {
    (void)ov;
    apc_calls++;
    apc_error = error;
    apc_count = n;
}

static int run(void) {
    char path[MAX_PATH + 32], path2[MAX_PATH + 32];
    DWORD len = GetTempPathA(MAX_PATH, path);
    const char *name = "m11_bigwrite.tmp";
    for (DWORD i = 0; i <= len; i++)
        path2[i] = path[i];
    DWORD len2 = len;
    for (DWORD i = 0; name[i]; i++)
        path[len++] = name[i];
    path[len] = 0;
    const char *name2 = "m11_bigwrite2.tmp";
    for (DWORD i = 0; name2[i]; i++)
        path2[len2++] = name2[i];
    path2[len2] = 0;

    unsigned char *buf = VirtualAlloc(0, 100u * MIB, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    check("buffer", buf != 0);
    if (!buf)
        return 1;
    for (DWORD i = 0; i < SIZE; i++)
        buf[i] = pattern(i);

    // The whole file in one synchronous WriteFile.
    HANDLE w = CreateFileA(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    check("create", w != INVALID_HANDLE_VALUE);
    if (w == INVALID_HANDLE_VALUE)
        return 1;
    DWORD n = 0;
    BOOL ok = WriteFile(w, buf, SIZE, &n, 0);
    check("WriteFile whole file", ok);
    count("WriteFile whole file", n);
    check("file position after it", SetFilePointer(w, 0, 0, FILE_CURRENT) == SIZE);
    CloseHandle(w);

    HANDLE h = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, 0);
    check("open overlapped", h != INVALID_HANDLE_VALUE);
    if (h == INVALID_HANDLE_VALUE)
        return 1;
    check("size", GetFileSize(h, 0) == SIZE);

    // With an event: 100 MiB asked from 0, the whole file comes back.
    clear(buf, SIZE);
    OVERLAPPED ov = {0};
    ov.hEvent = CreateEventA(0, TRUE, FALSE, 0);
    ok = ReadFile(h, buf, 100u * MIB, 0, &ov);
    check("ReadFile with an event started", started(ok));
    n = 0;
    ok = GetOverlappedResult(h, &ov, &n, TRUE);
    check("GetOverlappedResult", ok);
    count("ReadFile with an event", n);
    check("event read matches", n == SIZE && matches(buf, 0, n, pattern));
    check("event signaled", WaitForSingleObject(ov.hEvent, 0) == WAIT_OBJECT_0);

    // ReadFileEx: 72 MiB from 1 MiB, one call of the completion routine.
    clear(buf, SIZE);
    OVERLAPPED ox = {0};
    ox.Offset = MIB;
    ok = ReadFileEx(h, buf, 72u * MIB, &ox, done);
    check("ReadFileEx", ok);
    DWORD slept = SleepEx(INFINITE, TRUE);
    check("SleepEx ran the routine", slept == WAIT_IO_COMPLETION);
    while (SleepEx(0, TRUE) == WAIT_IO_COMPLETION)
        ;
    out("routine calls ");
    dec(apc_calls);
    out(" error ");
    dec(apc_error);
    out("\n");
    count("ReadFileEx", apc_count);
    check("ReadFileEx matches", apc_count == 72u * MIB && matches(buf, MIB, apc_count, pattern));
    CloseHandle(h);

    // A completion port: the last 70 MiB + 123 from 10 MiB, one packet.
    h = CreateFileA(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, 0);
    HANDLE port = CreateIoCompletionPort(h, 0, 0x4B, 0);
    check("port", port != 0);
    clear(buf, SIZE);
    OVERLAPPED op = {0};
    op.Offset = 10u * MIB;
    ok = ReadFile(h, buf, 90u * MIB, 0, &op);
    check("ReadFile on a port started", started(ok));
    ULONG_PTR key = 0;
    LPOVERLAPPED got = 0;
    n = 0;
    ok = GetQueuedCompletionStatus(port, &n, &key, &got, 60000);
    check("GetQueuedCompletionStatus", ok);
    count("ReadFile on a port", n);
    check("packet key and OVERLAPPED", key == 0x4B && got == &op);
    check("port read matches", n == SIZE - 10u * MIB && matches(buf, 10u * MIB, n, pattern));
    ok = GetQueuedCompletionStatus(port, &n, &key, &got, 0);
    check("one packet only", !ok && GetLastError() == WAIT_TIMEOUT && got == 0);
    CloseHandle(h);
    CloseHandle(port);

    // One overlapped WriteFile of 70 MiB at 3, then read back.
    for (DWORD i = 0; i < 70u * MIB; i++)
        buf[i] = pattern2(i);
    h = CreateFileA(path2, GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_FLAG_OVERLAPPED, 0);
    check("create overlapped", h != INVALID_HANDLE_VALUE);
    OVERLAPPED ow = {0};
    ow.Offset = 3;
    ow.hEvent = CreateEventA(0, TRUE, FALSE, 0);
    ok = WriteFile(h, buf, 70u * MIB, 0, &ow);
    check("overlapped WriteFile started", started(ok));
    n = 0;
    ok = GetOverlappedResult(h, &ow, &n, TRUE);
    check("GetOverlappedResult", ok);
    count("overlapped WriteFile", n);
    check("size after it", GetFileSize(h, 0) == 70u * MIB + 3u);
    clear(buf, 70u * MIB);
    OVERLAPPED orb = {0};
    orb.Offset = 3;
    orb.hEvent = ov.hEvent;
    ResetEvent(ov.hEvent);
    ok = ReadFile(h, buf, 70u * MIB, 0, &orb);
    n = 0;
    ok = started(ok) && GetOverlappedResult(h, &orb, &n, TRUE);
    check("read back", ok);
    check("written bytes match", n == 70u * MIB && matches(buf, 0, n, pattern2));
    CloseHandle(h);
    CloseHandle(ov.hEvent);
    CloseHandle(ow.hEvent);

    check("delete", DeleteFileA(path));
    check("delete 2", DeleteFileA(path2));
    out("done\n");
    return 0;
}

void entry(void) {
    ExitProcess(run());
}
