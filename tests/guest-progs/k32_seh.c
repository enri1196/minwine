// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: C structured exception handling through kernel32. Hardware faults
// (access violations of each kind, divide by zero, breakpoint, illegal and
// privileged instructions, a general-protection fault) and RaiseException,
// caught by __try/__except; filters, nesting, __finally on the normal and
// the unwinding path, __leave, continued execution, noncontinuable
// exceptions, an exception raised inside a filter, and the top-level
// filter, which last lets an unhandled exception end the process with its
// code. Each fault happens in a noinline function called inside the
// __try: clang only covers call sites (D82). -ffreestanding drops the
// unwind tables that every non-leaf function needs on x64, so they are
// asked for again.

#include "k32.h"

// What the last filter saw.
static DWORD code, flags, nparams;
static ULONG_PTR info[EXCEPTION_MAXIMUM_PARAMETERS];
static void *address;
static DWORD64 rip;
static DWORD full;

static int capture(EXCEPTION_POINTERS *ep, int verdict) {
    EXCEPTION_RECORD *r = ep->ExceptionRecord;
    code = r->ExceptionCode;
    flags = r->ExceptionFlags;
    nparams = r->NumberParameters;
    for (DWORD i = 0; i < EXCEPTION_MAXIMUM_PARAMETERS; i++)
        info[i] = i < nparams ? r->ExceptionInformation[i] : 0;
    address = r->ExceptionAddress;
    rip = ep->ContextRecord->Rip;
    full = (ep->ContextRecord->ContextFlags & CONTEXT_FULL) == CONTEXT_FULL;
    return verdict;
}

/// `name code=... flags=... params=N in_function=yes|no`
static void report(const char *name, void *fn) {
    out(name);
    out(" code=");
    hex(code);
    out(" flags=");
    hex(flags);
    out(" params=");
    dec(nparams);
    out(" in_function=");
    out((char *)address >= (char *)fn && (char *)address < (char *)fn + 64 ? "yes" : "no");
    out(" rip_is_address=");
    out(rip == (DWORD64)address ? "yes" : "no");
    out(" full_context=");
    out(full ? "yes" : "no");
    out("\n");
}

static volatile int sink;

__attribute__((noinline)) static void read_at(volatile int *p) {
    sink = *p;
}

__attribute__((noinline)) static void write_at(volatile int *p) {
    *p = 1;
}

__attribute__((noinline)) static void call_at(void *p) {
    ((void (*)(void))p)();
}

__attribute__((noinline)) static void divide(volatile int a, volatile int b) {
    sink = a / b;
}

__attribute__((noinline)) static void breakpoint(void) {
    __asm__ volatile("int3");
}

__attribute__((noinline)) static void illegal(void) {
    __asm__ volatile("ud2");
}

__attribute__((noinline)) static void privileged(void) {
    __asm__ volatile("hlt");
}

__attribute__((noinline)) static void noncanonical(void) {
    __asm__ volatile("movabs $0x8000000000000000, %%rax\n\tmovl $1, (%%rax)" ::: "rax", "memory");
}

__attribute__((noinline)) static void raise(DWORD c, DWORD f, DWORD n, const ULONG_PTR *args) {
    RaiseException(c, f, n, args);
}

static void faults(void) {
    __try {
        read_at(0);
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        report("read null", (void *)read_at);
        show("  kind", info[0]);
        show("  address", info[1]);
    }
    __try {
        read_at((volatile int *)0x1234);
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        show("read 0x1234 address", info[1]);
    }

    char *ro = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READONLY);
    __try {
        write_at((volatile int *)(ro + 8));
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        report("write read-only", (void *)write_at);
        show("  kind", info[0]);
        check("  address matches", info[1] == (ULONG_PTR)(ro + 8));
    }

    char *data = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    data[0] = (char)0xC3;
    __try {
        call_at(data);
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("execute data code=");
        hex(code);
        out("\n");
        show("  kind", info[0]);
        check("  address matches", info[1] == (ULONG_PTR)data);
        check("  at the data", address == data);
    }
    VirtualFree(data, 0, MEM_RELEASE);
    VirtualFree(ro, 0, MEM_RELEASE);

    __try {
        noncanonical();
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        report("general protection", (void *)noncanonical);
        show("  kind", info[0]);
        show("  address", info[1]);
    }
    __try {
        divide(7, 0);
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        report("divide by zero", (void *)divide);
    }
    __try {
        breakpoint();
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        report("breakpoint", (void *)breakpoint);
        check("  at the int3", *(unsigned char *)address == 0xCC);
        show("  info0", info[0]);
    }
    __try {
        illegal();
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        report("illegal", (void *)illegal);
    }
    __try {
        privileged();
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        report("privileged", (void *)privileged);
    }
}

/// Continue `c` only: continuing the exception that reports a
/// noncontinuable one would raise again, for ever.
static int continue_only(EXCEPTION_POINTERS *ep, DWORD c) {
    return capture(ep, ep->ExceptionRecord->ExceptionCode == c ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH);
}

static void raising(void) {
    ULONG_PTR args[20];
    for (int i = 0; i < 20; i++)
        args[i] = 100 + i;
    __try {
        raise(0xE0000001, 0, 3, args);
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("raise code=");
        hex(code);
        out(" flags=");
        hex(flags);
        out(" params=");
        dec(nparams);
        out(" info=");
        dec(info[0]);
        out(",");
        dec(info[2]);
        out("\n");
        check("  address in kernel32 or kernelbase", (char *)address < (char *)raise || (char *)address > (char *)raise + 64);
    }
    __try {
        raise(0xE0000002, 0xFFFFFFFE, 20, args);
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("raise 20 args: flags=");
        hex(flags);
        out(" params=");
        dec(nparams);
        out(" last=");
        dec(info[14]);
        out("\n");
    }
    __try {
        raise(0xE0000003, 0, 2, 0);
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("raise without args: params=");
        dec(nparams);
        out("\n");
    }
    __try {
        RaiseException(0xE0000004, 0, 0, 0);
        out("continued after a continuable exception\n");
    } __except (capture(GetExceptionInformation(), EXCEPTION_CONTINUE_EXECUTION)) {
        out("unreachable\n");
    }
    __try {
        __try {
            RaiseException(0xE0000005, EXCEPTION_NONCONTINUABLE, 0, 0);
            out("unreachable\n");
        } __except (continue_only(GetExceptionInformation(), 0xE0000005)) {
            out("unreachable\n");
        }
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        // Windows chains the original record; the pinned Wine does not
        // (m7_selfcheck checks it).
        out("continuing a noncontinuable exception: code=");
        hex(code);
        out("\n");
    }
}

static int inner_filter(EXCEPTION_POINTERS *ep) {
    out("  inner filter\n");
    return capture(ep, EXCEPTION_CONTINUE_SEARCH);
}

static int outer_filter(EXCEPTION_POINTERS *ep) {
    out("  outer filter\n");
    return capture(ep, EXCEPTION_EXECUTE_HANDLER);
}

/// Raises once: the nested exception searches the same frames again, this
/// filter's scope included (a filter that always raised would recurse).
static int raising_filter(EXCEPTION_POINTERS *ep) {
    static int raised;
    out("  filter sees ");
    hex(ep->ExceptionRecord->ExceptionCode);
    out("\n");
    if (!raised++)
        RaiseException(0xE0000011, 0, 0, 0);
    return capture(ep, EXCEPTION_EXECUTE_HANDLER);
}

__attribute__((noinline)) static void deep(int n) {
    __try {
        if (n == 0)
            read_at(0);
        else
            deep(n - 1);
    } __finally {
        out("  finally ");
        dec(n);
        out(AbnormalTermination() ? " abnormal\n" : " normal\n");
    }
}

static void nesting(void) {
    out("nested:\n");
    __try {
        __try {
            __try {
                raise(0xE0000010, 0, 0, 0);
            } __finally {
                out("  inner finally\n");
            }
        } __except (inner_filter(GetExceptionInformation())) {
            out("unreachable\n");
        }
    } __except (outer_filter(GetExceptionInformation())) {
        out("  outer handler code=");
        hex(GetExceptionCode());
        out("\n");
    }

    out("unwinding through frames:\n");
    __try {
        deep(3);
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("  handler code=");
        hex(code);
        out("\n");
    }

    out("finally without an exception:\n");
    __try {
        out("  body\n");
    } __finally {
        out(AbnormalTermination() ? "  finally abnormal\n" : "  finally normal\n");
    }

    out("leave:\n");
    __try {
        __try {
            out("  before leave\n");
            if (sink == 0)
                __leave;
            out("unreachable\n");
        } __finally {
            out(AbnormalTermination() ? "  finally abnormal\n" : "  finally normal\n");
        }
        out("  after the try\n");
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        out("unreachable\n");
    }

    out("raise in a filter:\n");
    __try {
        __try {
            raise(0xE0000012, 0, 0, 0);
        } __except (raising_filter(GetExceptionInformation())) {
            out("  inner handler code=");
            hex(code);
            out("\n");
        }
    } __except (capture(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        out("  outer handler code=");
        hex(code);
        out("\n");
    }
}

static LONG WINAPI top_filter(EXCEPTION_POINTERS *ep) {
    out("top-level filter code=");
    hex(ep->ExceptionRecord->ExceptionCode);
    out("\n");
    if (ep->ExceptionRecord->ExceptionCode == 0xE0000020)
        return EXCEPTION_CONTINUE_EXECUTION;
    return EXCEPTION_CONTINUE_SEARCH;
}

int entry(void) {
    faults();
    raising();
    nesting();

    LPTOP_LEVEL_EXCEPTION_FILTER prev = SetUnhandledExceptionFilter(top_filter);
    check("first previous filter is null", prev == 0);
    prev = SetUnhandledExceptionFilter(top_filter);
    check("second previous filter is ours", prev == top_filter);
    RaiseException(0xE0000020, 0, 0, 0);
    out("continued by the top-level filter\n");
    __try {
        RaiseException(0xE0000042, 0, 0, 0);
    } __finally {
        out("finally of the unhandled exception\n");
    }
    out("unreachable\n");
    return 0;
}
