// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `iocp-read`: asset streaming. One overlapped 4,096-byte
// ReadFile at a cycling offset of a 64 KiB file associated with an I/O
// completion port, and one GetQueuedCompletionStatus that returns its
// packet; the bytes and the block's first byte are checked.

#include "bench.h"

#define OPERATIONS 20000
#define BLOCK 4096
#define BLOCKS 16

static unsigned char data[BLOCK * BLOCKS];
static unsigned char buf[BLOCK];

void entry(void) {
    for (int i = 0; i < BLOCK * BLOCKS; i++)
        data[i] = (unsigned char)(i / BLOCK + 1);
    HANDLE w = CreateFileA("bench_iocp.dat", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD n = 0;
    if (w == INVALID_HANDLE_VALUE || !WriteFile(w, data, sizeof data, &n, 0) || n != sizeof data)
        bench_fail("setup");
    CloseHandle(w);
    HANDLE h = CreateFileA("bench_iocp.dat", GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, 0);
    if (h == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileA");
    HANDLE port = CreateIoCompletionPort(h, 0, 7, 1);
    if (!port)
        bench_fail("CreateIoCompletionPort");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        OVERLAPPED o;
        for (unsigned k = 0; k < sizeof o; k++)
            ((char *)&o)[k] = 0;
        o.Offset = (DWORD)(i % BLOCKS) * BLOCK;
        if (!ReadFile(h, buf, BLOCK, 0, &o) && GetLastError() != ERROR_IO_PENDING)
            bench_fail("ReadFile");
        DWORD bytes = 0;
        ULONG_PTR key = 0;
        LPOVERLAPPED done = 0;
        if (!GetQueuedCompletionStatus(port, &bytes, &key, &done, INFINITE) || done != &o || key != 7 ||
            bytes != BLOCK || buf[0] != (unsigned char)(i % BLOCKS + 1))
            bench_fail("GetQueuedCompletionStatus");
        checked++;
    }
    LONGLONG end = bench_now();
    CloseHandle(h);
    CloseHandle(port);
    DeleteFileA("bench_iocp.dat");
    bench_report("iocp-read", OPERATIONS, frequency, start, end, checked);
}
