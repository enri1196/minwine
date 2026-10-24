// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: vectored exception and continue handlers. Call order (first and
// last), handlers that see an exception before the frame handlers, that
// continue execution after fixing the context (a breakpoint, a fault on a
// bad pointer), that pass it on to __except, and removal of both kinds.
// The pinned Wine never calls continue handlers, so m7_selfcheck checks
// those calls (D49).

#include "k32.h"

static int phase;

static void say(const char *who, EXCEPTION_POINTERS *ep) {
    out("  ");
    out(who);
    out(" ");
    hex(ep->ExceptionRecord->ExceptionCode);
    out("\n");
}

static LONG CALLBACK first(EXCEPTION_POINTERS *ep) {
    say("first", ep);
    return EXCEPTION_CONTINUE_SEARCH;
}

static LONG CALLBACK last(EXCEPTION_POINTERS *ep) {
    say("last", ep);
    EXCEPTION_RECORD *r = ep->ExceptionRecord;
    CONTEXT *c = ep->ContextRecord;
    if (phase == 1 && r->ExceptionCode == EXCEPTION_BREAKPOINT) {
        check("  rip is the int3", c->Rip == (DWORD64)r->ExceptionAddress && *(unsigned char *)c->Rip == 0xCC);
        c->Rip++;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (phase == 2 && r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION) {
        static int fixed = 41;
        check("  rcx is the bad pointer", c->Rcx == 8 && r->ExceptionInformation[1] == 8);
        c->Rcx = (DWORD64)&fixed;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (phase == 3 && r->ExceptionCode == 0xE0000003)
        return EXCEPTION_CONTINUE_EXECUTION;
    return EXCEPTION_CONTINUE_SEARCH;
}

static LONG CALLBACK on_continue(EXCEPTION_POINTERS *ep) {
    (void)ep;
    return EXCEPTION_CONTINUE_SEARCH;
}

__attribute__((noinline)) static void breakpoint(void) {
    __asm__ volatile("int3");
}

__attribute__((noinline)) static int load(int *p) {
    int v;
    __asm__ volatile("movl (%%rcx), %%eax" : "=a"(v) : "c"(p) : "memory");
    return v + 1;
}

static int filter(EXCEPTION_POINTERS *ep, int verdict) {
    say("frame filter", ep);
    return verdict;
}

int entry(void) {
    void *h_last = AddVectoredExceptionHandler(0, last);
    void *h_first = AddVectoredExceptionHandler(1, first);
    check("registered", h_last && h_first && h_last != h_first);

    out("breakpoint continued by a vectored handler:\n");
    phase = 1;
    breakpoint();
    out("  after the breakpoint\n");

    out("fault fixed by a vectored handler:\n");
    phase = 2;
    out("  loaded ");
    dec(load((int *)8));
    out("\n");

    out("raise continued by a vectored handler:\n");
    phase = 3;
    __try {
        RaiseException(0xE0000003, 0, 0, 0);
        out("  after the raise\n");
    } __except (filter(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("unreachable\n");
    }

    out("passed on to the frames:\n");
    phase = 4;
    __try {
        RaiseException(0xE0000004, 0, 0, 0);
    } __except (filter(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("  handler\n");
    }

    out("continued by a frame filter:\n");
    __try {
        RaiseException(0xE0000005, 0, 0, 0);
        out("  after the raise\n");
    } __except (filter(GetExceptionInformation(), EXCEPTION_CONTINUE_EXECUTION)) {
        out("unreachable\n");
    }

    out("removed:\n");
    void *h_cont = AddVectoredContinueHandler(0, on_continue);
    check("  continue handler registered", h_cont != 0);
    check("  remove first", RemoveVectoredExceptionHandler(h_first) != 0);
    check("  remove first again", RemoveVectoredExceptionHandler(h_first) != 0);
    check("  remove continue handler", RemoveVectoredContinueHandler(h_cont) != 0);
    check("  remove the continue handler as an exception handler", RemoveVectoredExceptionHandler(h_cont) != 0);
    __try {
        RaiseException(0xE0000006, 0, 0, 0);
    } __except (filter(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("  handler\n");
    }
    check("  remove last", RemoveVectoredExceptionHandler(h_last) != 0);
    __try {
        RaiseException(0xE0000007, 0, 0, 0);
    } __except (filter(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("  handler\n");
    }
    return 0;
}
