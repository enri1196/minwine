// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-powf` (D829): one ucrtbase `powf` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH2("math-powf", "powf", float, 0.01, 4.0, -3.0, 3.0, 0.0, 1e7)
