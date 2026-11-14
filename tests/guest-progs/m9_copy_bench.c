// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 17 (D302): CopyFileExW throughput, for the before/after
// measurement of the host range copy. It writes a 256 MiB file in the
// current directory, copies it with CopyFileExW four times (with a progress
// routine that counts its calls) and checks the last copy by an independent
// read, then does the same into the directory named by the environment
// variable M9_COPY_OTHER, if set (another host filesystem: the cross-device
// path). For each phase it prints "copy-bench <phase> bytes=B copies=N
// ticks=T frequency=F mib-per-s=M calls=C hash-ok=0|1". No verdict beyond
// its exit code (the number of failed copies or checks).

#include "k32.h"

#define SIZE (256ULL << 20)
#define COPIES 4

static unsigned char buf[65536];
static int failures;
static long long calls;

static unsigned char pattern(unsigned long long o) {
    return (unsigned char)((o * 131 + (o >> 13)) ^ 0x5a);
}

static WCHAR *wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static DWORD CALLBACK progress(LARGE_INTEGER a, LARGE_INTEGER b, LARGE_INTEGER c, LARGE_INTEGER d, DWORD e, DWORD f,
                               HANDLE g, HANDLE h, LPVOID i) {
    (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, (void)h, (void)i;
    calls++;
    return PROGRESS_CONTINUE;
}

static int verify(const WCHAR *p) {
    HANDLE f = CreateFileW(p, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    unsigned long long o = 0;
    int ok = 1;
    for (;;) {
        DWORD k = 0;
        if (!ReadFile(f, buf, sizeof buf, &k, 0) || k == 0)
            break;
        for (DWORD i = 0; i < k; i++, o++)
            ok &= buf[i] == pattern(o);
    }
    CloseHandle(f);
    return ok && o == SIZE;
}

static void phase(const char *name, const WCHAR *src, const WCHAR *dst) {
    LARGE_INTEGER freq, t0, t1;
    QueryPerformanceFrequency(&freq);
    calls = 0;
    QueryPerformanceCounter(&t0);
    for (int i = 0; i < COPIES; i++)
        if (!CopyFileExW(src, dst, progress, 0, 0, 0))
            failures++;
    QueryPerformanceCounter(&t1);
    long long ticks = t1.QuadPart - t0.QuadPart;
    int ok = verify(dst);
    failures += !ok;
    long long mibs = ticks > 0 ? (long long)((SIZE >> 20) * COPIES * freq.QuadPart / ticks) : 0;
    out("copy-bench ");
    out(name);
    out(" bytes=");
    dec((long long)SIZE);
    out(" copies=");
    dec(COPIES);
    out(" ticks=");
    dec(ticks);
    out(" frequency=");
    dec(freq.QuadPart);
    out(" mib-per-s=");
    dec(mibs);
    out(" calls=");
    dec(calls);
    out(" hash-ok=");
    dec(ok);
    out("\n");
    SetFileAttributesW(dst, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(dst);
}

void entry(void) {
    static const WCHAR src[] = L"m9cb.src";
    HANDLE f = CreateFileW(src, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    for (unsigned long long o = 0; o < SIZE; o += sizeof buf) {
        for (unsigned i = 0; i < sizeof buf; i++)
            buf[i] = pattern(o + i);
        DWORD w;
        WriteFile(f, buf, sizeof buf, &w, 0);
    }
    CloseHandle(f);
    phase("same-dir", src, L"m9cb.dst");
    static WCHAR other[MAX_PATH];
    DWORD n = GetEnvironmentVariableW(L"M9_COPY_OTHER", other, MAX_PATH - 16);
    if (n > 0 && n < MAX_PATH - 16) {
        WCHAR *d = other + n;
        if (d[-1] != L'\\')
            *d++ = L'\\';
        wput(d, L"m9cb.dst");
        phase("other-dir", src, other);
    }
    DeleteFileW(src);
    ExitProcess((UINT)failures);
}
