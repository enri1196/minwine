// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `file-read-4k` (D827): one synchronous 4 KiB ReadFile of a
// cached file at offset 0. See bench_file_read.h.

#define READ_SIZE 4096
#include "bench_file_read.h"

void entry(void) {
    read_workload("file-read-4k", "bench_read_4k.dat", 200000);
}
