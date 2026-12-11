// The cached-read workloads (D827): the program writes its own file of
// READ_SIZE bytes in the run-owned working directory (byte i is
// (i * 31 + 7) mod 256), opens it read-only, and reads all of it from
// offset 0 again and again with one synchronous ReadFile through an
// OVERLAPPED offset. After the first read the file is in the page cache.
// Every read's count and its first, middle and last bytes are checked.

#include "bench.h"

static unsigned char data[READ_SIZE];

static unsigned char pattern(unsigned i) {
    return (unsigned char)(i * 31 + 7);
}

static void read_workload(const char *id, const char *name, int operations) {
    for (unsigned i = 0; i < READ_SIZE; i++)
        data[i] = pattern(i);
    HANDLE w = CreateFileA(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD n = 0;
    if (w == INVALID_HANDLE_VALUE || !WriteFile(w, data, READ_SIZE, &n, 0) || n != READ_SIZE || !CloseHandle(w))
        bench_fail("writing the file");
    HANDLE h = CreateFileA(name, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileA");
    OVERLAPPED at;
    at.Internal = at.InternalHigh = 0;
    at.Offset = at.OffsetHigh = 0;
    at.hEvent = 0;
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < operations; i++) {
        data[0] = data[READ_SIZE / 2] = data[READ_SIZE - 1] = 0;
        at.Offset = 0;
        if (!ReadFile(h, data, READ_SIZE, &n, &at) || n != READ_SIZE)
            bench_fail("ReadFile");
        if (data[0] != pattern(0) || data[READ_SIZE / 2] != pattern(READ_SIZE / 2) ||
            data[READ_SIZE - 1] != pattern(READ_SIZE - 1))
            bench_fail("contents");
        checked++;
    }
    LONGLONG end = bench_now();
    CloseHandle(h);
    bench_report(id, operations, frequency, start, end, checked);
}
