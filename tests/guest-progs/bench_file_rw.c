// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `file-read-write` (M9 Task 15 step 3): one 64-byte
// WriteFile and one 64-byte ReadFile at an explicit offset of an open,
// synchronous handle to a 4,096-byte file in the run-owned working
// directory, which the program creates. Every read is checked against what
// was written. It measures the per-call cost of the data path, where the
// byte-range lock checks run.

#include "bench.h"

#define OPERATIONS 100000
#define SIZE 4096
#define BLOCK 64

static unsigned char page[SIZE];
static unsigned char block[BLOCK], back[BLOCK];

void entry(void) {
    HANDLE h = CreateFileA("bench_rw.dat", GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileA");
    DWORD n = 0;
    if (!WriteFile(h, page, SIZE, &n, 0) || n != SIZE)
        bench_fail("WriteFile (setup)");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        unsigned off = (unsigned)(i * BLOCK) % SIZE;
        for (int j = 0; j < BLOCK; j++)
            block[j] = (unsigned char)(i + j);
        OVERLAPPED o;
        for (unsigned k = 0; k < sizeof o; k++)
            ((char *)&o)[k] = 0;
        o.Offset = off;
        if (!WriteFile(h, block, BLOCK, &n, &o) || n != BLOCK)
            bench_fail("WriteFile");
        if (!ReadFile(h, back, BLOCK, &n, &o) || n != BLOCK)
            bench_fail("ReadFile");
        int same = 1;
        for (int j = 0; j < BLOCK; j++)
            same &= back[j] == block[j];
        if (!same)
            bench_fail("contents");
        checked++;
    }
    LONGLONG end = bench_now();
    CloseHandle(h);
    bench_report("file-read-write", OPERATIONS, frequency, start, end, checked);
}
