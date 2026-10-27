// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `file-open-read-close` (D99): open, read and close the
// runner's 4096-byte fixture `bench_file.dat` (byte i is (i * 31 + 7) mod
// 256) in the current directory. Every read is checked against the pattern.

#include "bench.h"

#define OPERATIONS 20000
#define SIZE 4096

static unsigned char buffer[SIZE + 1];

static unsigned long long weigh(const unsigned char *b) {
    unsigned long long sum = 0;
    for (unsigned i = 0; i < SIZE; i++)
        sum += (unsigned long long)b[i] * (i + 1);
    return sum;
}

void entry(void) {
    for (unsigned i = 0; i < SIZE; i++)
        buffer[i] = (unsigned char)(i * 31 + 7);
    unsigned long long expected = weigh(buffer);
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        HANDLE h = CreateFileA("bench_file.dat", GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
        if (h == INVALID_HANDLE_VALUE)
            bench_fail("CreateFileA");
        buffer[0] = buffer[SIZE - 1] = 0;
        DWORD n = 0;
        // One byte more than the file: a short read proves the size.
        if (!ReadFile(h, buffer, SIZE + 1, &n, 0) || n != SIZE || weigh(buffer) != expected)
            bench_fail("ReadFile");
        if (!CloseHandle(h))
            bench_fail("CloseHandle");
        checked++;
    }
    bench_report("file-open-read-close", OPERATIONS, frequency, start, bench_now(), checked);
}
