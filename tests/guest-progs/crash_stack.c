// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// D843: a process that ends on a fatal fault three calls deep, for
// minwine's guest stack report on stderr (frames as `crash_stack.exe+0x...`).
// The argument picks the end: `fastfail` (`__fastfail(5)`,
// FAST_FAIL_INVALID_ARG, as the CRT's `_invoke_watson` raises it: the host's
// fault handler reports) or `null` (an unhandled read through NULL: ntdll's
// unhandled-exception path reports). stdout shows only that the calls ran.

#include "k32.h"

static volatile int depth;

__attribute__((noinline)) static int crash(const WCHAR *mode);

__attribute__((noinline)) static int level3(const WCHAR *mode) {
    depth = 3;
    return crash(mode) + 1;
}

__attribute__((noinline)) static int level2(const WCHAR *mode) {
    depth = 2;
    return level3(mode) + 1;
}

__attribute__((noinline)) static int level1(const WCHAR *mode) {
    depth = 1;
    return level2(mode) + 1;
}

/// The last word of the command line.
static const WCHAR *last_arg(void) {
    const WCHAR *s = GetCommandLineW(), *word = s;
    for (; *s; s++)
        if (*s == L' ' && s[1] && s[1] != L' ')
            word = s + 1;
    return word;
}

static int is(const WCHAR *a, const char *b) {
    while (*a && *a == (WCHAR)*b)
        a++, b++;
    return *a == 0 && *b == 0;
}

__attribute__((noinline)) static int crash(const WCHAR *mode) {
    out("depth 3\n");
    if (is(mode, "fastfail")) {
        __asm__ volatile("movl $5, %%ecx\n\tint $0x29" ::: "rcx", "memory");
    } else if (is(mode, "null")) {
        volatile int *p;
        __asm__ volatile("" : "=r"(p) : "0"(0));
        return *p;
    }
    return 0;
}

int entry(void) {
    out("start\n");
    int r = level1(last_arg());
    out("unreachable: returned\n");
    return r;
}
