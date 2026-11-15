// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Common benchmark `directory-list`: asset discovery. One full
// FindFirstFileW/FindNextFileW/FindClose pass over a directory of 2,000
// empty files the program creates in the run's working directory; the
// count (with "." and "..") is checked.

#include "bench.h"

#define OPERATIONS 200
#define FILES 2000

static WCHAR path[64];

static void name(int i) {
    static const WCHAR dir[] = L"bench_dir\\asset";
    int n = 0;
    while (dir[n]) {
        path[n] = dir[n];
        n++;
    }
    for (int d = 1000; d; d /= 10)
        path[n++] = (WCHAR)(L'0' + (i / d) % 10);
    path[n++] = L'.';
    path[n++] = L'd';
    path[n] = 0;
}

void entry(void) {
    CreateDirectoryW(L"bench_dir", 0);
    for (int i = 0; i < FILES; i++) {
        name(i);
        HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
        if (h == INVALID_HANDLE_VALUE)
            bench_fail("setup");
        CloseHandle(h);
    }
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        WIN32_FIND_DATAW fd;
        HANDLE f = FindFirstFileW(L"bench_dir\\*", &fd);
        if (f == INVALID_HANDLE_VALUE)
            bench_fail("FindFirstFileW");
        int count = 1;
        while (FindNextFileW(f, &fd))
            count++;
        FindClose(f);
        if (count != FILES + 2)
            bench_fail("count");
        checked++;
    }
    LONGLONG end = bench_now();
    for (int i = 0; i < FILES; i++) {
        name(i);
        DeleteFileW(path);
    }
    RemoveDirectoryW(L"bench_dir");
    bench_report("directory-list", OPERATIONS, frequency, start, end, checked);
}
