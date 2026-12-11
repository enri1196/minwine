// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `file-open-close` (D827): CreateFileA of an existing file for
// reading, then CloseHandle; nothing is read. The program creates the file
// in the run-owned working directory first.

#include "bench.h"

#define OPERATIONS 50000

void entry(void) {
    HANDLE w = CreateFileA("bench_open.dat", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD n = 0;
    if (w == INVALID_HANDLE_VALUE || !WriteFile(w, "minwine", 7, &n, 0) || n != 7 || !CloseHandle(w))
        bench_fail("writing the file");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        HANDLE h = CreateFileA("bench_open.dat", GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
        if (h == INVALID_HANDLE_VALUE)
            bench_fail("CreateFileA");
        if (!CloseHandle(h))
            bench_fail("CloseHandle");
        checked++;
    }
    bench_report("file-open-close", OPERATIONS, frequency, start, bench_now(), checked);
}
