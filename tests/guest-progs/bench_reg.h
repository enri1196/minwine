// Shared by the registry benchmarks (M9 Task 19, D307): a key of the run's
// own under HKCU\Software, named after the process, removed before the
// result line.

#include "bench.h"

static WCHAR bench_key[64];

static void bench_key_name(const WCHAR *prefix) {
    WCHAR *d = bench_key;
    while (*prefix)
        *d++ = *prefix++;
    DWORD pid = GetCurrentProcessId();
    WCHAR b[12];
    int n = 0;
    do {
        b[n++] = L'0' + pid % 10;
        pid /= 10;
    } while (pid);
    while (n)
        *d++ = b[--n];
    *d = 0;
}

__attribute__((unused)) static void bench_key_remove(HKEY root) {
    RegDeleteTreeW(root, bench_key);
    RegDeleteKeyW(root, bench_key);
}
