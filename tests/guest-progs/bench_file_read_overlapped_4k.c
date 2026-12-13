// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `file-read-4k-overlapped`: the paired workload of `file-read-4k`
// (D827). The same cached 4 KiB file, read at offset 0 again and again, but
// the handle is opened FILE_FLAG_OVERLAPPED and each read is an overlapped
// ReadFile whose OVERLAPPED is waited on with GetOverlappedResult. The data
// and its first, middle and last bytes are checked after each read, as in
// bench_file_read.h. Only one read is in flight at a time, so this measures
// the asynchronous file object's per-read cost, not a pipelined one.

#include "bench.h"

#define READ_SIZE 4096
#define OPERATIONS 200000
#define NAME "bench_read_overlapped_4k.dat"

static unsigned char data[READ_SIZE];

static unsigned char pattern(unsigned i) {
    return (unsigned char)(i * 31 + 7);
}

void entry(void) {
    for (unsigned i = 0; i < READ_SIZE; i++)
        data[i] = pattern(i);
    HANDLE w = CreateFileA(NAME, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD n = 0;
    if (w == INVALID_HANDLE_VALUE || !WriteFile(w, data, READ_SIZE, &n, 0) || n != READ_SIZE || !CloseHandle(w))
        bench_fail("writing the file");
    HANDLE h = CreateFileA(NAME, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, 0);
    if (h == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileA");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        OVERLAPPED at;
        at.Internal = at.InternalHigh = 0;
        at.Offset = at.OffsetHigh = 0;
        at.hEvent = 0;
        data[0] = data[READ_SIZE / 2] = data[READ_SIZE - 1] = 0;
        n = 0;
        if (!ReadFile(h, data, READ_SIZE, &n, &at)) {
            if (GetLastError() != ERROR_IO_PENDING)
                bench_fail("ReadFile");
            if (!GetOverlappedResult(h, &at, &n, TRUE))
                bench_fail("GetOverlappedResult");
        }
        if (n != READ_SIZE)
            bench_fail("count");
        if (data[0] != pattern(0) || data[READ_SIZE / 2] != pattern(READ_SIZE / 2) ||
            data[READ_SIZE - 1] != pattern(READ_SIZE - 1))
            bench_fail("contents");
        checked++;
    }
    LONGLONG end = bench_now();
    CloseHandle(h);
    bench_report("file-read-4k-overlapped", OPERATIONS, frequency, start, end, checked);
}
