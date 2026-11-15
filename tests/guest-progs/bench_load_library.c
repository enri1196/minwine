// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `load-library-loaded`: what plugin and middleware code
// does over and over. One LoadLibraryW of a DLL the process already holds
// (kernelbase's search and reference count, not a mapping), one
// GetProcAddress of one of eight exports (checked non-NULL) and one
// FreeLibrary.

#include "bench.h"

#define OPERATIONS 50000

static const char *const names[8] = {
    "CreateFileW", "ReadFile", "WriteFile", "CloseHandle", "GetLastError", "Sleep", "VirtualAlloc", "SetEvent",
};

void entry(void) {
    HMODULE held = LoadLibraryW(L"kernel32.dll");
    if (!held)
        bench_fail("setup");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        HMODULE m = LoadLibraryW(L"kernel32.dll");
        if (m != held)
            bench_fail("LoadLibraryW");
        if (!GetProcAddress(m, names[i % 8]))
            bench_fail("GetProcAddress");
        if (!FreeLibrary(m))
            bench_fail("FreeLibrary");
        checked++;
    }
    LONGLONG end = bench_now();
    bench_report("load-library-loaded", OPERATIONS, frequency, start, end, checked);
}
