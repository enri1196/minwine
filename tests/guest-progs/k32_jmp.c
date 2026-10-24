// level: kernel32-only
// link: ntdll_jmp
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: setjmp and longjmp, ntdll's (D80). The values setjmp returns, a
// longjmp out of nested calls that unwinds through their __finally blocks,
// non-volatile state kept across the jump, and a longjmp out of an
// __except block.

#include "k32.h"
#include <setjmp.h>

static jmp_buf env;
static int depth_reached;

__attribute__((noinline)) static void dive(int n) {
    __try {
        depth_reached = n;
        if (n == 0)
            longjmp(env, 7);
        dive(n - 1);
    } __finally {
        out("  finally ");
        dec(n);
        out(AbnormalTermination() ? " abnormal\n" : " normal\n");
    }
}

__attribute__((noinline)) static void jump(int v) {
    longjmp(env, v);
}

__attribute__((noinline)) static void fault(void) {
    *(volatile int *)0 = 1;
}

int entry(void) {
    volatile int count = 0;
    int r = setjmp(env);
    out("setjmp returned ");
    dec(r);
    out("\n");
    count++;
    if (r == 0)
        jump(5);
    if (r == 5)
        jump(0);
    check("count kept across jumps", count == 3);

    out("through __finally blocks:\n");
    r = setjmp(env);
    if (r == 0)
        dive(3);
    out("  returned ");
    dec(r);
    out(" from depth ");
    dec(depth_reached);
    out("\n");

    out("out of an __except block:\n");
    r = setjmp(env);
    if (r == 0) {
        __try {
            fault();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            out("  handler\n");
            jump(9);
        }
    }
    out("  returned ");
    dec(r);
    out("\n");
    return 0;
}
