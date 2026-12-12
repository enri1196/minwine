// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-pow` (D829): one ucrtbase `pow` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH2("math-pow", "pow", double, 0.01, 4.0, -3.0, 3.0, 0.0, 1e7)
