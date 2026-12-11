// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `file-read-1m` (D827): one synchronous 1 MiB ReadFile of a
// cached file at offset 0. See bench_file_read.h.

#define READ_SIZE (1024 * 1024)
#include "bench_file_read.h"

void entry(void) {
    read_workload("file-read-1m", "bench_read_1m.dat", 5000);
}
