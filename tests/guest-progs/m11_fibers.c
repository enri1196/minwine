// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D795): the fiber family God of War (2018) calls, from
// ConvertThreadToFiberEx to ConvertFiberToThread.
//
//   check before            IsThreadAFiber is FALSE on a plain thread
//   check convert           ConvertThreadToFiberEx returns the fiber;
//                           GetCurrentFiber (gs:[0x20]) is it, GetFiberData
//                           its parameter, IsThreadAFiber TRUE, and the FLS
//                           value set before is still there
//   check fiber a           a new fiber sees its own parameter, address and
//                           stack (NT_TIB StackBase/StackLimit), not the
//                           thread's
//   check ping-pong         three round trips between the thread's fiber
//                           and fiber a, each side loading its own values
//                           into RBX, RBP, RSI, RDI, R12-R15 and XMM6-15
//                           before switching: each finds its own values
//                           when it is switched back to
//   check float             each side keeps its own MXCSR and x87 control
//                           word (both fibers have FIBER_FLAG_FLOAT_SWITCH)
//   check stack restored    the thread's NT_TIB stack fields come back
//   check fls               a new fiber's FLS value starts at 0, its own
//                           value and the thread fiber's stay apart across
//                           switches, and DeleteFiber runs the callback
//                           for the deleted fiber's value only
//   check deep              fiber c recurses 768 KiB down its own stack
//                           (2 KiB frames, under the image's default
//                           reserve) and finishes by switching back
//   check fiber returns     a thread whose fiber's start routine returns
//                           ends (Learn, "Fibers")
//   check delete self       a thread whose running fiber deletes itself
//                           ends (Learn, DeleteFiber), and its FLS
//                           callback runs at the thread's exit
//   check to thread         ConvertFiberToThread succeeds and
//                           IsThreadAFiber is FALSE again
//
// "observe" lines print what D795 infers and a native run would settle: a
// second ConvertThreadToFiber and a ConvertFiberToThread on a plain thread
// (result and error), and the exit codes of the two ending threads.
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. Addresses are compared, never printed.

#include "k32.h"

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static NT_TIB *tib(void) {
    return (NT_TIB *)NtCurrentTeb();
}

// TEB.DeallocationStack (x64 offset 0x1478, phnt).
static DWORD64 deallocation_stack(void) {
    return *(DWORD64 *)((char *)NtCurrentTeb() + 0x1478);
}

static unsigned get_mxcsr(void) {
    unsigned v;
    __asm__ volatile("stmxcsr %0" : "=m"(v));
    return v;
}

static void set_mxcsr(unsigned v) {
    __asm__ volatile("ldmxcsr %0" : : "m"(v));
}

static unsigned short get_fpcw(void) {
    unsigned short v;
    __asm__ volatile("fnstcw %0" : "=m"(v));
    return v;
}

static void set_fpcw(unsigned short v) {
    __asm__ volatile("fldcw %0" : : "m"(v));
}

// ------------------------------------------------------------ the register round trip

// The nonvolatile registers: RBX, RBP, RSI, RDI, R12-R15, then XMM6-15.
struct regs {
    DWORD64 gp[8];
    DWORD64 xmm[20];
};

// regs_switch(fiber, pat, out): load `pat` into the nonvolatile registers,
// SwitchToFiber(fiber), and when switched back store them to `out`; the
// caller's own values are saved around it.
extern void regs_switch(LPVOID fiber, struct regs *pat, struct regs *out);
__asm__(".text\n"
        ".globl regs_switch\n"
        "regs_switch:\n"
        "    push %rbx\n"
        "    push %rbp\n"
        "    push %rsi\n"
        "    push %rdi\n"
        "    push %r12\n"
        "    push %r13\n"
        "    push %r14\n"
        "    push %r15\n"
        "    sub $0xC8, %rsp\n"
        "    movups %xmm6, 0x20(%rsp)\n"
        "    movups %xmm7, 0x30(%rsp)\n"
        "    movups %xmm8, 0x40(%rsp)\n"
        "    movups %xmm9, 0x50(%rsp)\n"
        "    movups %xmm10, 0x60(%rsp)\n"
        "    movups %xmm11, 0x70(%rsp)\n"
        "    movups %xmm12, 0x80(%rsp)\n"
        "    movups %xmm13, 0x90(%rsp)\n"
        "    movups %xmm14, 0xA0(%rsp)\n"
        "    movups %xmm15, 0xB0(%rsp)\n"
        "    mov %r8, 0xC0(%rsp)\n"
        "    mov 0(%rdx), %rbx\n"
        "    mov 8(%rdx), %rbp\n"
        "    mov 16(%rdx), %rsi\n"
        "    mov 24(%rdx), %rdi\n"
        "    mov 32(%rdx), %r12\n"
        "    mov 40(%rdx), %r13\n"
        "    mov 48(%rdx), %r14\n"
        "    mov 56(%rdx), %r15\n"
        "    movups 64(%rdx), %xmm6\n"
        "    movups 80(%rdx), %xmm7\n"
        "    movups 96(%rdx), %xmm8\n"
        "    movups 112(%rdx), %xmm9\n"
        "    movups 128(%rdx), %xmm10\n"
        "    movups 144(%rdx), %xmm11\n"
        "    movups 160(%rdx), %xmm12\n"
        "    movups 176(%rdx), %xmm13\n"
        "    movups 192(%rdx), %xmm14\n"
        "    movups 208(%rdx), %xmm15\n"
        "    call SwitchToFiber\n"
        "    mov 0xC0(%rsp), %rax\n"
        "    mov %rbx, 0(%rax)\n"
        "    mov %rbp, 8(%rax)\n"
        "    mov %rsi, 16(%rax)\n"
        "    mov %rdi, 24(%rax)\n"
        "    mov %r12, 32(%rax)\n"
        "    mov %r13, 40(%rax)\n"
        "    mov %r14, 48(%rax)\n"
        "    mov %r15, 56(%rax)\n"
        "    movups %xmm6, 64(%rax)\n"
        "    movups %xmm7, 80(%rax)\n"
        "    movups %xmm8, 96(%rax)\n"
        "    movups %xmm9, 112(%rax)\n"
        "    movups %xmm10, 128(%rax)\n"
        "    movups %xmm11, 144(%rax)\n"
        "    movups %xmm12, 160(%rax)\n"
        "    movups %xmm13, 176(%rax)\n"
        "    movups %xmm14, 192(%rax)\n"
        "    movups %xmm15, 208(%rax)\n"
        "    movups 0x20(%rsp), %xmm6\n"
        "    movups 0x30(%rsp), %xmm7\n"
        "    movups 0x40(%rsp), %xmm8\n"
        "    movups 0x50(%rsp), %xmm9\n"
        "    movups 0x60(%rsp), %xmm10\n"
        "    movups 0x70(%rsp), %xmm11\n"
        "    movups 0x80(%rsp), %xmm12\n"
        "    movups 0x90(%rsp), %xmm13\n"
        "    movups 0xA0(%rsp), %xmm14\n"
        "    movups 0xB0(%rsp), %xmm15\n"
        "    add $0xC8, %rsp\n"
        "    pop %r15\n"
        "    pop %r14\n"
        "    pop %r13\n"
        "    pop %r12\n"
        "    pop %rdi\n"
        "    pop %rsi\n"
        "    pop %rbp\n"
        "    pop %rbx\n"
        "    ret\n");

static struct regs pat_main, out_main, pat_a, out_a;

static void fill(struct regs *r, DWORD64 seed) {
    for (int i = 0; i < 8; i++)
        r->gp[i] = seed * (DWORD64)(i + 1) ^ 0x0123456789ABCDEFULL;
    for (int i = 0; i < 20; i++)
        r->xmm[i] = seed * (DWORD64)(i + 11) ^ 0xFEDCBA9876543210ULL;
}

static int same_regs(const struct regs *a, const struct regs *b) {
    for (int i = 0; i < 8; i++)
        if (a->gp[i] != b->gp[i])
            return 0;
    for (int i = 0; i < 20; i++)
        if (a->xmm[i] != b->xmm[i])
            return 0;
    return 1;
}

// ------------------------------------------------------------ the fibers

static LPVOID main_fiber, fa, fb, fc;
static DWORD64 main_stack_base, main_stack_limit;
static DWORD fls_index;
static volatile int cb_count;
static volatile DWORD64 cb_last;
static volatile int cb_saw_3333;

static VOID WINAPI fls_callback(PVOID v) {
    if ((DWORD64)v == 0x3333) {
        cb_saw_3333 = 1;
        return;
    }
    cb_count++;
    cb_last = (DWORD64)v;
}

// Fiber a: its identity, then the register and float round trips.
static volatile DWORD64 a_param, a_data, a_self;
static volatile int a_is_fiber, a_own_stack, a_regs_bad, a_float_bad, a_done;

static VOID WINAPI fiber_a(LPVOID p) {
    a_param = (DWORD64)p;
    a_data = (DWORD64)GetFiberData();
    a_self = (DWORD64)GetCurrentFiber();
    a_is_fiber = IsThreadAFiber();
    DWORD64 here = (DWORD64)&p;
    a_own_stack = (DWORD64)tib()->StackBase != main_stack_base && here < (DWORD64)tib()->StackBase
                  && here >= (DWORD64)tib()->StackLimit && deallocation_stack() < (DWORD64)tib()->StackLimit;
    // Round toward zero, all exceptions masked; single precision.
    set_mxcsr(0x7F80);
    set_fpcw(0x007F);
    for (int i = 0; i < 3; i++) {
        regs_switch(main_fiber, &pat_a, &out_a);
        if (!same_regs(&pat_a, &out_a))
            a_regs_bad++;
        if ((get_mxcsr() & 0xFFC0) != 0x7F80 || get_fpcw() != 0x007F)
            a_float_bad++;
    }
    a_done = 1;
    for (;;)
        SwitchToFiber(main_fiber);
}

// Fiber b: FLS.
static volatile DWORD64 b_initial = 0xFFFF, b_after;

static VOID WINAPI fiber_b(LPVOID p) {
    (void)p;
    b_initial = (DWORD64)FlsGetValue(fls_index);
    FlsSetValue(fls_index, (PVOID)0x2222);
    SwitchToFiber(main_fiber);
    b_after = (DWORD64)FlsGetValue(fls_index);
    for (;;)
        SwitchToFiber(main_fiber);
}

// Fiber c: deep recursion on its own stack, then back by a switch.
static volatile DWORD64 c_base, c_limit, c_dealloc, c_min_sp = ~0ULL, c_limit_after;
static volatile int c_sum;

__attribute__((noinline)) static int recurse(int n) {
    volatile char buf[2048];
    for (int i = 0; i < 2048; i += 256)
        buf[i] = (char)n;
    DWORD64 sp = (DWORD64)&buf[0];
    if (sp < c_min_sp)
        c_min_sp = sp;
    if (n == 0)
        return buf[0];
    return recurse(n - 1) + buf[256];
}

static VOID WINAPI fiber_c(LPVOID p) {
    (void)p;
    c_base = (DWORD64)tib()->StackBase;
    c_limit = (DWORD64)tib()->StackLimit;
    c_dealloc = deallocation_stack();
    c_sum = recurse(384);
    c_limit_after = (DWORD64)tib()->StackLimit;
    SwitchToFiber(main_fiber);
}

// ------------------------------------------------------------ threads that end on a fiber

static volatile int t1_ran, t1_after, t2_ran, t2_after_delete, t2_after;

// Returns a value in RAX although a fiber routine is VOID, so the
// observed exit code tells whether Windows takes RAX (0x77) or its own.
static DWORD WINAPI fiber_returns(LPVOID p) {
    (void)p;
    t1_ran = 1;
    return 0x77;
}

static DWORD WINAPI thread_fiber_returns(LPVOID p) {
    (void)p;
    ConvertThreadToFiber(0);
    LPVOID f = CreateFiber(0, (LPFIBER_START_ROUTINE)(void *)fiber_returns, 0);
    SwitchToFiber(f);
    t1_after = 1;
    return 0x55;
}

static VOID WINAPI fiber_deletes_self(LPVOID p) {
    (void)p;
    t2_ran = 1;
    FlsSetValue(fls_index, (PVOID)0x3333);
    DeleteFiber(GetCurrentFiber());
    t2_after_delete = 1;
}

static DWORD WINAPI thread_delete_self(LPVOID p) {
    (void)p;
    ConvertThreadToFiber(0);
    LPVOID f = CreateFiber(0, fiber_deletes_self, 0);
    SwitchToFiber(f);
    t2_after = 1;
    return 0x66;
}

static void exit_code_line(const char *label, HANDLE t) {
    DWORD code = 0;
    GetExitCodeThread(t, &code);
    out(label);
    out(" ");
    dec(code);
    out("\n");
}

void entry(void) {
    verify("before", !IsThreadAFiber());
    fls_index = FlsAlloc(fls_callback);
    verify("fls alloc", fls_index != FLS_OUT_OF_INDEXES);
    FlsSetValue(fls_index, (PVOID)0x1111);

    // The thread becomes a fiber.
    main_fiber = ConvertThreadToFiberEx((LPVOID)0x5678, FIBER_FLAG_FLOAT_SWITCH);
    verify("convert", main_fiber != 0);
    if (!main_fiber)
        ExitProcess(failures);
    verify("  is a fiber", IsThreadAFiber());
    verify("  current fiber", GetCurrentFiber() == main_fiber);
    verify("  fiber data", GetFiberData() == (PVOID)0x5678);
    verify("  fls kept", FlsGetValue(fls_index) == (PVOID)0x1111);
    SetLastError(0);
    LPVOID again = ConvertThreadToFiber((LPVOID)1);
    out("observe convert-again ");
    out(again ? (again == main_fiber ? "same" : "other") : "null");
    out(" err=");
    dec(GetLastError());
    out("\n");
    main_stack_base = (DWORD64)tib()->StackBase;
    main_stack_limit = (DWORD64)tib()->StackLimit;

    // Fiber a: identity, registers, float state.
    fa = CreateFiberEx(0, 0, FIBER_FLAG_FLOAT_SWITCH, fiber_a, (LPVOID)0xA1);
    verify("create a", fa != 0 && fa != main_fiber);
    fill(&pat_main, 0x1001);
    fill(&pat_a, 0x7007);
    set_mxcsr(0x1F80);
    set_fpcw(0x027F);
    int main_regs_bad = 0, main_float_bad = 0, stack_bad = 0;
    for (int i = 0; i < 3; i++) {
        regs_switch(fa, &pat_main, &out_main);
        if (!same_regs(&pat_main, &out_main))
            main_regs_bad++;
        if ((get_mxcsr() & 0xFFC0) != 0x1F80 || get_fpcw() != 0x027F)
            main_float_bad++;
        if ((DWORD64)tib()->StackBase != main_stack_base || (DWORD64)tib()->StackLimit != main_stack_limit)
            stack_bad++;
        if (GetCurrentFiber() != main_fiber)
            stack_bad++;
    }
    SwitchToFiber(fa);
    verify("fiber a param", a_param == 0xA1);
    verify("  data", a_data == 0xA1);
    verify("  self", a_self == (DWORD64)fa);
    verify("  is a fiber", a_is_fiber);
    verify("  own stack", a_own_stack);
    verify("ping-pong main", main_regs_bad == 0);
    verify("ping-pong a", a_done && a_regs_bad == 0);
    verify("float main", main_float_bad == 0);
    verify("float a", a_done && a_float_bad == 0);
    verify("stack restored", stack_bad == 0);

    // Fiber b: FLS.
    fb = CreateFiber(0, fiber_b, (LPVOID)0xB2);
    verify("create b", fb != 0);
    SwitchToFiber(fb);
    verify("fls new fiber 0", b_initial == 0);
    verify("fls main kept", FlsGetValue(fls_index) == (PVOID)0x1111);
    SwitchToFiber(fb);
    verify("fls b kept", b_after == 0x2222);
    cb_count = 0;
    DeleteFiber(fb);
    verify("fls callback on delete", cb_count == 1 && cb_last == 0x2222);
    verify("fls main after delete", FlsGetValue(fls_index) == (PVOID)0x1111);

    // Fiber c: deep recursion, finishing by a switch.
    fc = CreateFiber(0, fiber_c, 0);
    verify("create c", fc != 0);
    SwitchToFiber(fc);
    verify("deep own stack", c_base != main_stack_base && c_dealloc < c_limit && c_limit < c_base);
    verify("deep depth", c_min_sp < c_base && c_base - c_min_sp >= 384 * 2048);
    verify("deep in reserve", c_min_sp > c_dealloc);
    verify("deep limit", c_limit_after <= c_min_sp);
    verify("back from c", GetCurrentFiber() == main_fiber && (DWORD64)tib()->StackBase == main_stack_base);
    DeleteFiber(fc);
    DeleteFiber(fa);

    // Threads that end on a fiber.
    HANDLE t1 = CreateThread(0, 0, thread_fiber_returns, 0, 0, 0);
    verify("fiber returns", t1 && WaitForSingleObject(t1, 10000) == WAIT_OBJECT_0 && t1_ran && !t1_after);
    if (t1) {
        exit_code_line("observe fiber-returns-exit-code", t1);
        CloseHandle(t1);
    }
    HANDLE t2 = CreateThread(0, 0, thread_delete_self, 0, 0, 0);
    verify("delete self", t2 && WaitForSingleObject(t2, 10000) == WAIT_OBJECT_0 && t2_ran && !t2_after_delete
                              && !t2_after);
    verify("  fls callback at exit", cb_saw_3333);
    if (t2) {
        exit_code_line("observe delete-self-exit-code", t2);
        CloseHandle(t2);
    }

    // Back to a thread.
    verify("to thread", ConvertFiberToThread());
    verify("  not a fiber", !IsThreadAFiber());
    SetLastError(0);
    BOOL twice = ConvertFiberToThread();
    out("observe to-thread-again ");
    out(twice ? "yes" : "no");
    out(" err=");
    dec(GetLastError());
    out("\n");
    ExitProcess(failures);
}
