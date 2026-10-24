// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: what ends a process past every handler. The argument picks one:
// `fastfail` (int 0x29: STATUS_STACK_BUFFER_OVERRUN, D76), `raise`
// (RaiseFailFastException without a record: STATUS_FAIL_FAST_EXCEPTION),
// `record` (RaiseFailFastException with a record: its code). Each runs
// inside __try with a handler and a vectored handler that would report
// it; neither may run.

#include "k32.h"

static LONG CALLBACK vectored(EXCEPTION_POINTERS *ep) {
    (void)ep;
    out("unreachable: vectored handler\n");
    return EXCEPTION_CONTINUE_SEARCH;
}

__attribute__((noinline)) static void fastfail(void) {
    __asm__ volatile("movl $7, %%ecx\n\tint $0x29" ::: "rcx", "memory");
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

int entry(void) {
    const WCHAR *mode = last_arg();
    AddVectoredExceptionHandler(1, vectored);
    out("start\n");
    __try {
        if (is(mode, "fastfail")) {
            fastfail();
        } else if (is(mode, "raise")) {
            RaiseFailFastException(0, 0, 0);
        } else if (is(mode, "record")) {
            EXCEPTION_RECORD r = {0};
            r.ExceptionCode = 0xE0000077;
            RaiseFailFastException(&r, 0, 0);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        out("unreachable: handler\n");
    }
    out("unreachable: returned\n");
    return 0;
}
