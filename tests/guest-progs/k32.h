// Shared by the `kernel32-only` test programs and test DLLs (plan §3.2):
// output helpers over WriteFile and a TLS directory for programs built
// without the CRT. They link with -nostdlib -lkernel32, so the only
// functions they import are kernel32's.
//
// Build with -ffreestanding -fno-builtin so the compiler does not call
// memset/memcpy (there is no CRT), and keep stack frames under 4 KiB (no
// __chkstk).

#include <windows.h>

// The symbol of the C function `s`, for an asm label.
#ifdef __i386__
#define CSYM(s) "_" s
#else
#define CSYM(s) s
#endif

static void out_n(const char *s, DWORD n) {
    DWORD written;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, n, &written, 0);
}

static void out(const char *s) {
    DWORD n = 0;
    while (s[n])
        n++;
    out_n(s, n);
}

__attribute__((unused)) static void hex(unsigned long long v) {
    char b[18];
    int n = 0;
    b[n++] = '0';
    b[n++] = 'x';
    int started = 0;
    for (int i = 15; i >= 0; i--) {
        int d = (v >> (4 * i)) & 15;
        if (d || started || i == 0) {
            b[n++] = "0123456789abcdef"[d];
            started = 1;
        }
    }
    out_n(b, n);
}

__attribute__((unused)) static void dec(long long v) {
    char b[24];
    int n = 24;
    unsigned long long u = v < 0 ? (unsigned long long)-v : (unsigned long long)v;
    do {
        b[--n] = '0' + u % 10;
        u /= 10;
    } while (u);
    if (v < 0)
        b[--n] = '-';
    out_n(b + n, 24 - n);
}

/// `label value\n` with the value in hex.
__attribute__((unused)) static void show(const char *label, unsigned long long v) {
    out(label);
    out(" ");
    hex(v);
    out("\n");
}

/// `label yes|no\n`.
__attribute__((unused)) static void check(const char *label, int ok) {
    out(label);
    out(ok ? " yes\n" : " no\n");
}

/// `label result err=N\n`: a call's result (as yes/no) and the last error.
__attribute__((unused)) static void result(const char *label, int ok) {
    DWORD e = GetLastError();
    out(label);
    out(ok ? " yes err=" : " no err=");
    dec(e);
    out("\n");
}

/// `label "text"\n`.
__attribute__((unused)) static void str(const char *label, const char *s) {
    out(label);
    out(" \"");
    out(s);
    out("\"\n");
}

__attribute__((unused)) static int same(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

// C linkage for what the linker and the CRT look up by name, in C++ too.
#ifdef __cplusplus
#define K32_C extern "C"
#else
#define K32_C
#endif

// A TLS directory, as the CRT's tlssup.c provides one: the linker points
// the image's TLS data directory at `_tls_used`. The template is the
// `.tls` section (`__thread` variables) between `_tls_start` and
// `_tls_end`; `callbacks` is a NULL-terminated array.
#define K32_TLS_DIRECTORY(...)                                                                                  \
    K32_C char _tls_start __attribute__((section(".tls"), used)) = 0;                                          \
    K32_C char _tls_end __attribute__((section(".tls$ZZZ"), used)) = 0;                                        \
    K32_C ULONG _tls_index = 0;                                                                                 \
    static PIMAGE_TLS_CALLBACK k32_tls_callbacks[] __attribute__((used)) = {__VA_ARGS__, 0};                   \
    K32_C const IMAGE_TLS_DIRECTORY64 _tls_used __attribute__((used)) = {                                       \
        (ULONGLONG)&_tls_start, (ULONGLONG)&_tls_end, (ULONGLONG)&_tls_index, (ULONGLONG)k32_tls_callbacks, 0, 0, \
    }
