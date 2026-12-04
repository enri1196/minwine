// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: what the pinned Wine (11.20) does differently from Windows, checked
// by the program itself (D49): STATUS_NONCONTINUABLE_EXCEPTION chains the
// exception that was continued, and the vectored continue handlers run
// after a vectored or a frame handler continues an exception (Wine never
// calls them). A division fault with a nonzero divisor (INT_MIN / -1, a
// quotient too large) is STATUS_INTEGER_OVERFLOW, a zero divisor
// STATUS_INTEGER_DIVIDE_BY_ZERO (Wine reports the latter for both, D85).
// Also the non-goals, which fail closed (D78): another thread's context,
// and debug registers. Also RtlVirtualUnwind's context pointers (the step
// 7 audit's §D unit 7: the winnt.h layout, not a native observation). It
// prints "FAIL <check>" for each
// check that does not hold and exits with the number of failures. The
// case has `oracle = no`.

#include "k32.h"

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static DWORD chained_code, chained_flags, outer_flags;

static int continue_only(EXCEPTION_POINTERS *ep, DWORD c) {
    return ep->ExceptionRecord->ExceptionCode == c ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
}

static int note_chain(EXCEPTION_POINTERS *ep) {
    EXCEPTION_RECORD *r = ep->ExceptionRecord;
    outer_flags = r->ExceptionFlags;
    if (r->ExceptionRecord) {
        chained_code = r->ExceptionRecord->ExceptionCode;
        chained_flags = r->ExceptionRecord->ExceptionFlags;
    }
    return EXCEPTION_EXECUTE_HANDLER;
}

static int vectored_calls, continue_calls;
static DWORD continue_code;

static LONG CALLBACK vectored(EXCEPTION_POINTERS *ep) {
    vectored_calls++;
    return ep->ExceptionRecord->ExceptionCode == 0xE0000001 ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
}

static LONG CALLBACK on_continue(EXCEPTION_POINTERS *ep) {
    continue_calls++;
    continue_code = ep->ExceptionRecord->ExceptionCode;
    return EXCEPTION_CONTINUE_SEARCH;
}

// Each division faults with #DE in its own function, with the divisor in
// a register or in memory.
__attribute__((noinline)) static void idiv_reg32(int n, int d) {
    __asm__ volatile("cltd\n\tidivl %1" : "+a"(n) : "r"(d) : "edx");
}

__attribute__((noinline)) static void idiv_mem64(long long n, volatile long long *d) {
    __asm__ volatile("cqto\n\tidivq %1" : "+a"(n) : "m"(*d) : "rdx");
}

// EDX:EAX = 1:0 over d: the quotient does not fit in 32 bits for d = 1.
__attribute__((noinline)) static void div_reg32_wide(unsigned d) {
    __asm__ volatile("movl $1, %%edx\n\txorl %%eax, %%eax\n\tdivl %0" : : "r"(d) : "eax", "edx");
}

// div cl: only the low byte of ECX is the divisor.
__attribute__((noinline)) static void div_cl(unsigned ecx) {
    __asm__ volatile("movl $7, %%eax\n\tdivb %%cl" : : "c"(ecx) : "eax");
}

__attribute__((noinline)) static void idiv_mem32(int n, volatile int *d) {
    __asm__ volatile("cltd\n\tidivl %1" : "+a"(n) : "m"(*d) : "edx");
}

static volatile long long minus_one64 = -1;
static volatile int zero32;

static DWORD division_fault(int which) {
    DWORD code = 0;
    __try {
        switch (which) {
        case 0: idiv_reg32((int)0x80000000, -1); break;
        case 1: idiv_mem64((long long)0x8000000000000000ull, &minus_one64); break;
        case 2: div_reg32_wide(1); break;
        case 3: div_cl(0x100); break;
        case 4: idiv_mem32(7, &zero32); break;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    return code;
}

// RtlVirtualUnwind's ContextPointers (the step 7 audit's §D unit 7): the
// KNONVOLATILE_CONTEXT_POINTERS layout is winnt.h's (IntegerContext[3] is
// Rbx, FloatingContext[6] is Xmm6), and each slot of a register the
// function saved points at the value the unwound context took. The
// layout is the SDK's and the pointers are the documented contract; this
// is not a native observation.
static int rbx_slot_found, rbx_slot_matches, xmm6_slot_found, xmm6_slot_matches;

__attribute__((noinline)) static void saves_nonvolatiles(void) {
    // The clobbers make the prologue save RBX and XMM6.
    __asm__ volatile("" ::: "rbx", "xmm6");
    CONTEXT c;
    RtlCaptureContext(&c);
    DWORD64 base = 0;
    PRUNTIME_FUNCTION f = RtlLookupFunctionEntry(c.Rip, &base, 0);
    if (!f)
        return;
    KNONVOLATILE_CONTEXT_POINTERS p;
    for (unsigned i = 0; i < sizeof p; i++)
        ((char *)&p)[i] = 0;
    void *data = 0;
    DWORD64 frame = 0;
    RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, c.Rip, f, &c, &data, &frame, &p);
    rbx_slot_found = p.IntegerContext[3] != 0;
    rbx_slot_matches = rbx_slot_found && *p.IntegerContext[3] == c.Rbx;
    xmm6_slot_found = p.FloatingContext[6] != 0;
    xmm6_slot_matches = xmm6_slot_found && p.FloatingContext[6]->Low == c.Xmm6.Low &&
                        p.FloatingContext[6]->High == c.Xmm6.High;
}

static DWORD WINAPI idle(LPVOID p) {
    (void)p;
    return 0;
}

int entry(void) {
    // Continuing a noncontinuable exception.
    DWORD code = 0;
    __try {
        __try {
            RaiseException(0xE0000005, EXCEPTION_NONCONTINUABLE, 0, 0);
        } __except (continue_only(GetExceptionInformation(), 0xE0000005)) {
        }
    } __except (note_chain(GetExceptionInformation())) {
        code = GetExceptionCode();
    }
    expect("noncontinuable: STATUS_NONCONTINUABLE_EXCEPTION", code == STATUS_NONCONTINUABLE_EXCEPTION);
    expect("noncontinuable: itself noncontinuable", outer_flags & EXCEPTION_NONCONTINUABLE);
    expect("noncontinuable: chains the original", chained_code == 0xE0000005);
    expect("noncontinuable: the original's flags", chained_flags & EXCEPTION_NONCONTINUABLE);

    // Continue handlers.
    void *v = AddVectoredExceptionHandler(0, vectored);
    void *c = AddVectoredContinueHandler(0, on_continue);
    RaiseException(0xE0000001, 0, 0, 0);
    expect("continue handler after a vectored handler continues", continue_calls == 1 && continue_code == 0xE0000001);
    __try {
        RaiseException(0xE0000002, 0, 0, 0);
    } __except (continue_only(GetExceptionInformation(), 0xE0000002)) {
    }
    expect("continue handler after a frame filter continues", continue_calls == 2 && continue_code == 0xE0000002);
    __try {
        RaiseException(0xE0000003, 0, 0, 0);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    expect("no continue handler for a handled exception", continue_calls == 2);
    expect("vectored handler saw every exception", vectored_calls == 3);
    RemoveVectoredContinueHandler(c);
    RemoveVectoredExceptionHandler(v);

    // Division faults: Linux reports both kinds as a divide error.
    expect("INT_MIN / -1 in a register: integer overflow", division_fault(0) == EXCEPTION_INT_OVERFLOW);
    expect("INT64_MIN / -1 in memory: integer overflow", division_fault(1) == EXCEPTION_INT_OVERFLOW);
    expect("unsigned quotient too large: integer overflow", division_fault(2) == EXCEPTION_INT_OVERFLOW);
    expect("zero byte divisor: divide by zero", division_fault(3) == EXCEPTION_INT_DIVIDE_BY_ZERO);
    expect("zero divisor in memory: divide by zero", division_fault(4) == EXCEPTION_INT_DIVIDE_BY_ZERO);

    // Where RtlVirtualUnwind found the saved registers.
    saves_nonvolatiles();
    expect("context pointers: Rbx's slot filled", rbx_slot_found);
    expect("context pointers: Rbx's slot holds the unwound Rbx", rbx_slot_matches);
    expect("context pointers: Xmm6's slot filled", xmm6_slot_found);
    expect("context pointers: Xmm6's slot holds the unwound Xmm6", xmm6_slot_matches);

    // Another thread's context is a non-goal (plan §1, D78).
    HANDLE t = CreateThread(0, 0, idle, 0, CREATE_SUSPENDED, 0);
    CONTEXT ctx;
    ctx.ContextFlags = CONTEXT_FULL;
    SetLastError(0);
    expect("another thread's context fails closed", !GetThreadContext(t, &ctx) && GetLastError() == ERROR_INVALID_FUNCTION);
    expect("setting another thread's context fails closed", !SetThreadContext(t, &ctx) && GetLastError() == ERROR_INVALID_FUNCTION);
    ResumeThread(t);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);

    // Debug registers read as zero; setting one is not supported.
    ctx.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    ctx.Dr0 = 1;
    expect("debug registers read", GetThreadContext(GetCurrentThread(), &ctx));
    expect("debug registers read as zero", ctx.Dr0 == 0 && ctx.Dr7 == 0);
    ctx.Dr0 = 0x1000;
    ctx.Dr7 = 1;
    SetLastError(0);
    expect("setting a debug register fails", !SetThreadContext(GetCurrentThread(), &ctx) && GetLastError() == ERROR_NOT_SUPPORTED);

    out(failures ? "m7 selfcheck: failures\n" : "m7 selfcheck: ok\n");
    return failures;
}
