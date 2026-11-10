// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 07 (D245): user APCs, checked by the program itself. Each family
// prints "<name>: ok" or "FAIL <name> <detail>"; the program exits with the
// number of failures. Thread ids and addresses are compared, never printed.
//
// - target: QueueUserAPC runs pfnAPC(dwData) on the target thread, with the
//   full 64-bit dwData, inside its alertable wait, which returns
//   WAIT_IO_COMPLETION.
// - non-alertable: a queued APC never runs in a non-alertable wait or
//   sleep; the next alertable call runs it.
// - order: pending APCs run first in, first out; an alertable wait inside an
//   APC runs the remaining ones (nested); an APC queued by an APC runs in
//   the same call.
// - outcomes: alertable SleepEx, WaitForSingleObjectEx,
//   WaitForMultipleObjectsEx and SignalObjectAndWait return
//   WAIT_IO_COMPLETION; a pending APC wins over a signaled object, which
//   the wait does not consume (D247). The native Windows run of 2026-11-10
//   (build 10.0.26300.9457, docs/m9-evidence/task07-windows/) ran the APC
//   first with a set manual-reset event; the auto-reset event, the
//   semaphore, wait-any and SignalObjectAndWait lines check the same rule
//   where Windows has not been observed yet.
// - thread-start: an APC queued to a suspended thread runs before its
//   start routine.
// - errors: THREAD_SET_CONTEXT is needed (ERROR_ACCESS_DENIED), a bad
//   handle fails (ERROR_INVALID_HANDLE), an exited thread refuses
//   (ERROR_GEN_FAILURE).
// - exception: an exception raised and handled inside an APC (software
//   and an access violation) leaves the wait to return normally.
// - registers: RBX, RBP, RSI, RDI, R12-R15 and XMM6-15 survive an
//   alertable SleepEx that ran an APC which uses every volatile register.
// - alert (D246): ntdll's NtAlertThread and NtTestAlert. NtTestAlert
//   returns STATUS_SUCCESS with nothing pending, STATUS_ALERTED once for an
//   alert, and STATUS_SUCCESS after running the queued APCs (observed on
//   native Windows, D248); with both pending the alert is reported first and
//   the APC runs at the next call.
//   NtAlertThread ends another thread's alertable NtWaitForSingleObject
//   with STATUS_ALERTED, needs THREAD_ALERT and rejects a bad handle. A
//   failed alert check prints the status returned, the APC count and the
//   last APC's data, in decimal, so a run shows whether the APC ran.
// - exit-race: 1,000 times, a thread waits alertably once and exits while
//   the main thread queues up to 64 APCs to it, stopping at the first one
//   refused. The first one wakes it, or runs at its start; APCs run only on
//   it, never after it exited, and queueing after its exit fails.
//
// With `--unhandled`, an APC raises 0xE0424200 and does not handle it: the
// process ends with that code (exit status byte 0), as on Windows when no
// frame of the waiting thread handles it. The line after the wait never
// prints.
//
// With `--caught` (D249), an exception an APC does not handle reaches the
// __except around the alertable wait on the main thread, as on Windows:
// - caught: an access violation in an APC, during SleepEx(INFINITE, TRUE)
//   under __try/__except: the filter sees the APC's exception record, the
//   handler runs, SleepEx does not return and the APC does not go on.
// - caught finally: the order is the outer filter (step 1), then the APC's
//   own __finally (step 2, the unwind), then the outer handler (step 4).
// - caught remaining (D251): an APC queued after the one that raised runs
//   once, at step 3, while the exception unwinds: after the raising APC's
//   __finally and before the outer handler, as the native Windows run r5
//   showed (docs/m9-evidence/task07-r5-caught-windows/). SleepEx did not
//   return; the next alertable SleepEx(0) finds nothing and returns 0. A
//   failure prints the steps (remaining, filter, __finally, handler), as
//   single digits.
// - caught software: RaiseException with one parameter in an APC, during
//   WaitForSingleObjectEx(INFINITE, TRUE), reaches the __except around it.
// - caught after: the thread goes on; alertable SleepEx(0) and
//   WaitForSingleObjectEx(0) with nothing queued return 0 and WAIT_TIMEOUT.
// The program prints "m9 apc caught: pass" and exits with the number of
// failures.
//
// With `--unhandled-remaining` (a diagnostic, D251), an APC raises
// 0xE0424200 and does not handle it, and a second APC is queued after it;
// no frame has an __except. The second APC's first action is to print
// "remaining ran", so the output shows whether it ran before the process
// ended; nothing is asserted about it. The process ends with 0xE0424200, as
// with `--unhandled`.

#include "k32.h"

#define REPEATS 1000
#define LIMIT 10000
#define DATA 0xFEDCBA9876543210ULL

static int failures;

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void report(const char *what, int bad) {
    if (!bad) {
        out(what);
        out(": ok\n");
    }
}

static int contains(const char *s, const char *word) {
    for (; *s; s++) {
        const char *a = s, *b = word;
        while (*b && *a == *b)
            a++, b++;
        if (!*b)
            return 1;
    }
    return 0;
}

static HANDLE never;

// ---- target ----

static volatile DWORD seen_tid;
static volatile ULONG_PTR seen_data;
volatile LONG runs; // also counted by clobber_volatile's assembly

static void CALLBACK record(ULONG_PTR data) {
    seen_tid = GetCurrentThreadId();
    seen_data = data;
    InterlockedIncrement(&runs);
}

// Failed checks with diagnostics, one FAIL line each, counted as fail()
// counts it: the value returned (decimal) and the APC count; for the alert
// checks also the last APC's data.
static void fail_ret(const char *what, long long ret) {
    out("FAIL ");
    out(what);
    out(" ret=");
    dec(ret);
    out(" runs=");
    dec(runs);
    out("\n");
    failures++;
}

static void fail_status(const char *what, long long status) {
    out("FAIL ");
    out(what);
    out(" status=");
    dec(status);
    out(" runs=");
    dec(runs);
    out(" seen_data=");
    dec((long long)seen_data);
    out("\n");
    failures++;
}

static DWORD WINAPI alertable_waiter(LPVOID p) {
    (void)p;
    return WaitForSingleObjectEx(never, LIMIT, TRUE);
}

static void target(void) {
    int bad = 0;
    DWORD tid = 0;
    HANDLE t = CreateThread(0, 0, alertable_waiter, 0, 0, &tid);
    Sleep(20);
    runs = 0;
    if (!QueueUserAPC(record, t, (ULONG_PTR)DATA))
        bad++, fail("target queue", GetLastError());
    DWORD code = 0;
    WaitForSingleObject(t, LIMIT);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    if (code != WAIT_IO_COMPLETION)
        bad++, fail("target wait result", code);
    if (runs != 1 || seen_tid != tid)
        bad++, fail("target thread", runs);
    if (seen_data != (ULONG_PTR)DATA)
        bad++, fail("target dwData", (long long)(seen_data >> 32));
    // To itself, through the pseudo-handle.
    runs = 0;
    if (!QueueUserAPC(record, GetCurrentThread(), 7))
        bad++, fail("target self queue", GetLastError());
    DWORD s = SleepEx(0, TRUE);
    if (s != WAIT_IO_COMPLETION || runs != 1 || seen_tid != GetCurrentThreadId() || seen_data != 7)
        bad++, fail("target self", s);
    report("target", bad);
}

// ---- non-alertable ----

static void non_alertable(void) {
    int bad = 0;
    runs = 0;
    QueueUserAPC(record, GetCurrentThread(), 1);
    if (WaitForSingleObject(never, 30) != WAIT_TIMEOUT)
        bad++, fail("non-alertable wait", 0);
    if (WaitForSingleObjectEx(never, 0, FALSE) != WAIT_TIMEOUT)
        bad++, fail("non-alertable wait ex", 0);
    if (SleepEx(10, FALSE) != 0)
        bad++, fail("non-alertable sleep", 0);
    Sleep(10);
    if (runs != 0)
        bad++, fail("non-alertable ran", runs);
    if (SleepEx(0, TRUE) != WAIT_IO_COMPLETION || runs != 1)
        bad++, fail("non-alertable then alertable", runs);
    report("non-alertable", bad);
}

// ---- order ----

static char order[16];
static volatile LONG order_n;
static DWORD nested_result;

static void CALLBACK mark(ULONG_PTR c) {
    if (order_n < 15)
        order[order_n++] = (char)c;
}

static void CALLBACK nesting(ULONG_PTR c) {
    mark(c);
    nested_result = SleepEx(0, TRUE);
    mark('e');
}

static void CALLBACK requeue(ULONG_PTR c) {
    mark(c);
    QueueUserAPC(mark, GetCurrentThread(), c + 1);
}

static int order_is(const char *want) {
    for (int i = 0; want[i] || i < order_n; i++)
        if (i >= order_n || order[i] != want[i])
            return 0;
    return 1;
}

static void ordering(void) {
    int bad = 0;
    order_n = 0;
    QueueUserAPC(mark, GetCurrentThread(), 'a');
    QueueUserAPC(mark, GetCurrentThread(), 'b');
    QueueUserAPC(mark, GetCurrentThread(), 'c');
    if (SleepEx(0, TRUE) != WAIT_IO_COMPLETION || !order_is("abc"))
        bad++, fail("order fifo", order_n);
    order_n = 0;
    QueueUserAPC(nesting, GetCurrentThread(), 'n');
    QueueUserAPC(mark, GetCurrentThread(), 'x');
    QueueUserAPC(mark, GetCurrentThread(), 'y');
    if (SleepEx(0, TRUE) != WAIT_IO_COMPLETION || !order_is("nxye") || nested_result != WAIT_IO_COMPLETION)
        bad++, fail("order nested", order_n);
    order_n = 0;
    QueueUserAPC(requeue, GetCurrentThread(), 'p');
    if (SleepEx(0, TRUE) != WAIT_IO_COMPLETION || !order_is("pq"))
        bad++, fail("order requeue", order_n);
    if (SleepEx(0, TRUE) != 0)
        bad++, fail("order nothing left", 0);
    report("order", bad);
}

// ---- outcomes ----

static void outcomes(void) {
    int bad = 0;
    DWORD r;
    HANDLE e = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE s = CreateEventA(0, TRUE, FALSE, 0);
    runs = 0;
    QueueUserAPC(record, GetCurrentThread(), 1);
    if ((r = WaitForSingleObjectEx(e, INFINITE, TRUE)) != WAIT_IO_COMPLETION)
        bad++, fail_ret("outcomes single", r);
    QueueUserAPC(record, GetCurrentThread(), 2);
    HANDLE both[2] = {e, never};
    if ((r = WaitForMultipleObjectsEx(2, both, FALSE, INFINITE, TRUE)) != WAIT_IO_COMPLETION)
        bad++, fail_ret("outcomes multiple", r);
    QueueUserAPC(record, GetCurrentThread(), 3);
    if ((r = WaitForMultipleObjectsEx(2, both, TRUE, INFINITE, TRUE)) != WAIT_IO_COMPLETION)
        bad++, fail_ret("outcomes all", r);
    QueueUserAPC(record, GetCurrentThread(), 4);
    if ((r = SignalObjectAndWait(s, e, INFINITE, TRUE)) != WAIT_IO_COMPLETION)
        bad++, fail_ret("outcomes signal-and-wait", r);
    if ((r = WaitForSingleObject(s, 0)) != WAIT_OBJECT_0)
        bad++, fail_ret("outcomes signalled", r);
    QueueUserAPC(record, GetCurrentThread(), 5);
    if ((r = SleepEx(INFINITE, TRUE)) != WAIT_IO_COMPLETION)
        bad++, fail_ret("outcomes sleep", r);
    if (runs != 5)
        bad++, fail_ret("outcomes runs", runs);
    // A pending APC first (D247, as the native Windows run of 2026-11-10
    // showed): the alertable wait runs it and returns WAIT_IO_COMPLETION,
    // and the set event is not consumed, so the next wait takes it.
    SetEvent(e);
    QueueUserAPC(record, GetCurrentThread(), 6);
    if ((r = WaitForSingleObjectEx(e, INFINITE, TRUE)) != WAIT_IO_COMPLETION || runs != 6)
        bad++, fail_ret("outcomes apc first", r);
    if ((r = WaitForSingleObjectEx(e, 0, FALSE)) != WAIT_OBJECT_0 || runs != 6)
        bad++, fail_ret("outcomes event kept", r);
    // The same rule where Windows has not been observed yet (D247's
    // choices): an auto-reset event and a semaphore are not consumed, for
    // wait-any too, and SignalObjectAndWait keeps its signal.
    HANDLE a = CreateEventA(0, FALSE, TRUE, 0);
    HANDLE sem = CreateSemaphoreA(0, 1, 1, 0);
    QueueUserAPC(record, GetCurrentThread(), 7);
    if ((r = WaitForSingleObjectEx(a, INFINITE, TRUE)) != WAIT_IO_COMPLETION || runs != 7)
        bad++, fail_ret("outcomes auto-reset apc first", r);
    if ((r = WaitForSingleObject(a, 0)) != WAIT_OBJECT_0)
        bad++, fail_ret("outcomes auto-reset kept", r);
    HANDLE ready[2] = {never, sem};
    QueueUserAPC(record, GetCurrentThread(), 8);
    if ((r = WaitForMultipleObjectsEx(2, ready, FALSE, INFINITE, TRUE)) != WAIT_IO_COMPLETION || runs != 8)
        bad++, fail_ret("outcomes semaphore apc first", r);
    if ((r = WaitForSingleObject(sem, 0)) != WAIT_OBJECT_0)
        bad++, fail_ret("outcomes semaphore kept", r);
    ResetEvent(s);
    SetEvent(a);
    QueueUserAPC(record, GetCurrentThread(), 9);
    if ((r = SignalObjectAndWait(s, a, INFINITE, TRUE)) != WAIT_IO_COMPLETION || runs != 9)
        bad++, fail_ret("outcomes signal-and-wait apc first", r);
    if ((r = WaitForSingleObject(s, 0)) != WAIT_OBJECT_0)
        bad++, fail_ret("outcomes signal-and-wait signal kept", r);
    if ((r = WaitForSingleObject(a, 0)) != WAIT_OBJECT_0)
        bad++, fail_ret("outcomes signal-and-wait object kept", r);
    if ((r = WaitForSingleObjectEx(never, 0, TRUE)) != WAIT_TIMEOUT || runs != 9)
        bad++, fail_ret("outcomes nothing left", r);
    CloseHandle(a);
    CloseHandle(sem);
    CloseHandle(e);
    CloseHandle(s);
    report("outcomes", bad);
}

// ---- thread-start ----

static volatile LONG start_ran_first;
static volatile DWORD start_apc_tid;

static void CALLBACK at_start(ULONG_PTR p) {
    start_apc_tid = GetCurrentThreadId();
    InterlockedExchange((volatile LONG *)p, 1);
}

static DWORD WINAPI started(LPVOID p) {
    start_ran_first = *(volatile LONG *)p;
    return 0;
}

static void thread_start(void) {
    int bad = 0;
    static volatile LONG flag;
    flag = 0;
    DWORD tid = 0;
    HANDLE t = CreateThread(0, 0, started, (LPVOID)&flag, CREATE_SUSPENDED, &tid);
    if (!QueueUserAPC(at_start, t, (ULONG_PTR)&flag))
        bad++, fail("thread-start queue", GetLastError());
    ResumeThread(t);
    WaitForSingleObject(t, LIMIT);
    CloseHandle(t);
    if (!start_ran_first || start_apc_tid != tid)
        bad++, fail("thread-start", start_ran_first);
    report("thread-start", bad);
}

// ---- errors ----

static DWORD WINAPI quick(LPVOID p) {
    return (DWORD)(ULONG_PTR)p;
}

static DWORD WINAPI parked(LPVOID p) {
    return WaitForSingleObject((HANDLE)p, LIMIT);
}

static void errors(void) {
    int bad = 0;
    DWORD tid = 0;
    HANDLE go = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, parked, go, 0, &tid);
    HANDLE weak = OpenThread(SYNCHRONIZE | THREAD_QUERY_INFORMATION, FALSE, tid);
    SetLastError(0);
    if (QueueUserAPC(record, weak, 0) || GetLastError() != ERROR_ACCESS_DENIED)
        bad++, fail("errors access", GetLastError());
    SetLastError(0);
    if (QueueUserAPC(record, 0, 0) || GetLastError() != ERROR_INVALID_HANDLE)
        bad++, fail("errors null handle", GetLastError());
    HANDLE strong = OpenThread(THREAD_SET_CONTEXT, FALSE, tid);
    if (!QueueUserAPC(record, strong, 0))
        bad++, fail("errors set-context", GetLastError());
    SetEvent(go);
    WaitForSingleObject(t, LIMIT);
    CloseHandle(go);
    CloseHandle(weak);
    CloseHandle(strong);
    CloseHandle(t);
    HANDLE done = CreateThread(0, 0, quick, 0, 0, 0);
    WaitForSingleObject(done, LIMIT);
    SetLastError(0);
    if (QueueUserAPC(record, done, 0) || GetLastError() != ERROR_GEN_FAILURE)
        bad++, fail("errors exited", GetLastError());
    CloseHandle(done);
    report("errors", bad);
}

// ---- exception ----

static volatile LONG caught, resumed;

// Clang's __try covers calls (synchronous SEH): the fault is in a callee.
__attribute__((noinline)) static LONG load(ULONG_PTR p) {
    return *(volatile LONG *)p;
}

static void CALLBACK catching(ULONG_PTR p) {
    __try {
        RaiseException(0xE0424201, 0, 0, 0);
    } __except (GetExceptionCode() == 0xE0424201 ? EXCEPTION_EXECUTE_HANDLER : EXCEPTION_CONTINUE_SEARCH) {
        caught++;
    }
    __try {
        caught += load(p);
    } __except (GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION ? EXCEPTION_EXECUTE_HANDLER
                                                                  : EXCEPTION_CONTINUE_SEARCH) {
        caught++;
    }
    resumed++;
}

static void exception(void) {
    int bad = 0;
    caught = resumed = 0;
    QueueUserAPC(catching, GetCurrentThread(), 0);
    QueueUserAPC(catching, GetCurrentThread(), 0);
    if (SleepEx(0, TRUE) != WAIT_IO_COMPLETION || caught != 4 || resumed != 2)
        bad++, fail("exception", caught);
    report("exception", bad);
}

// ---- registers ----

volatile DWORD sleep_result; // written by call_preserved's assembly

static DWORD alertable_sleep(void) {
    return SleepEx(0, TRUE);
}

// Sets RBX, RBP, RSI, RDI, R12-R15 and XMM6-15 to sentinels, calls `fn`,
// stores its EAX in sleep_result and returns 0 if every sentinel survived.
extern DWORD call_preserved(DWORD (*fn)(void));
__asm__(
    ".text\n.globl call_preserved\n"
    ".seh_proc call_preserved\ncall_preserved:\n"
    "pushq %rbx\n.seh_pushreg %rbx\npushq %rbp\n.seh_pushreg %rbp\n"
    "pushq %rsi\n.seh_pushreg %rsi\npushq %rdi\n.seh_pushreg %rdi\n"
    "pushq %r12\n.seh_pushreg %r12\npushq %r13\n.seh_pushreg %r13\n"
    "pushq %r14\n.seh_pushreg %r14\npushq %r15\n.seh_pushreg %r15\n"
    "subq $200,%rsp\n.seh_stackalloc 200\n"
    "movdqu %xmm6,32(%rsp)\n.seh_savexmm %xmm6,32\n"
    "movdqu %xmm7,48(%rsp)\n.seh_savexmm %xmm7,48\n"
    "movdqu %xmm8,64(%rsp)\n.seh_savexmm %xmm8,64\n"
    "movdqu %xmm9,80(%rsp)\n.seh_savexmm %xmm9,80\n"
    "movdqu %xmm10,96(%rsp)\n.seh_savexmm %xmm10,96\n"
    "movdqu %xmm11,112(%rsp)\n.seh_savexmm %xmm11,112\n"
    "movdqu %xmm12,128(%rsp)\n.seh_savexmm %xmm12,128\n"
    "movdqu %xmm13,144(%rsp)\n.seh_savexmm %xmm13,144\n"
    "movdqu %xmm14,160(%rsp)\n.seh_savexmm %xmm14,160\n"
    "movdqu %xmm15,176(%rsp)\n.seh_savexmm %xmm15,176\n.seh_endprologue\n"
    "movq %rcx,192(%rsp)\n"
    "movabsq $0x1111111111111111,%rbx\nmovabsq $0x2222222222222222,%rbp\n"
    "movabsq $0x3333333333333333,%rsi\nmovabsq $0x4444444444444444,%rdi\n"
    "movabsq $0x5555555555555555,%r12\nmovabsq $0x6666666666666666,%r13\n"
    "movabsq $0x7777777777777777,%r14\nmovabsq $0x8888888888888888,%r15\n"
    ".irp reg,6,7,8,9,10,11,12,13,14,15\nmovl $0x5a00+\\reg,%edx\nmovd %edx,%xmm\\reg\npshufd $0,%xmm\\reg,%xmm\\reg\n.endr\n"
    "callq *192(%rsp)\n"
    "movl %eax,sleep_result(%rip)\n"
    "movabsq $0x1111111111111111,%rax\ncmpq %rax,%rbx\njne 8f\n"
    "movabsq $0x2222222222222222,%rax\ncmpq %rax,%rbp\njne 8f\n"
    "movabsq $0x3333333333333333,%rax\ncmpq %rax,%rsi\njne 8f\n"
    "movabsq $0x4444444444444444,%rax\ncmpq %rax,%rdi\njne 8f\n"
    "movabsq $0x5555555555555555,%rax\ncmpq %rax,%r12\njne 8f\n"
    "movabsq $0x6666666666666666,%rax\ncmpq %rax,%r13\njne 8f\n"
    "movabsq $0x7777777777777777,%rax\ncmpq %rax,%r14\njne 8f\n"
    "movabsq $0x8888888888888888,%rax\ncmpq %rax,%r15\njne 8f\n"
    ".irp reg,6,7,8,9,10,11,12,13,14,15\nmovl $0x5a00+\\reg,%edx\nmovd %edx,%xmm0\npshufd $0,%xmm0,%xmm0\npcmpeqb %xmm\\reg,%xmm0\npmovmskb %xmm0,%edx\ncmpl $65535,%edx\njne 8f\n.endr\n"
    "xorl %eax,%eax\njmp 9f\n8: movl $1,%eax\n9:\n"
    "movdqu 32(%rsp),%xmm6\nmovdqu 48(%rsp),%xmm7\nmovdqu 64(%rsp),%xmm8\nmovdqu 80(%rsp),%xmm9\n"
    "movdqu 96(%rsp),%xmm10\nmovdqu 112(%rsp),%xmm11\nmovdqu 128(%rsp),%xmm12\nmovdqu 144(%rsp),%xmm13\n"
    "movdqu 160(%rsp),%xmm14\nmovdqu 176(%rsp),%xmm15\n"
    "addq $200,%rsp\npopq %r15\npopq %r14\npopq %r13\npopq %r12\npopq %rdi\npopq %rsi\npopq %rbp\npopq %rbx\nret\n"
    ".seh_endproc\n");

// An APC that writes every volatile register (RAX, RCX, RDX, R8-R11,
// XMM0-5) before it returns, as the Win64 convention allows.
extern void CALLBACK clobber_volatile(ULONG_PTR p);
__asm__(
    ".text\n.globl clobber_volatile\n"
    ".seh_proc clobber_volatile\nclobber_volatile:\n.seh_endprologue\n"
    "lock incl runs(%rip)\n"
    "movq $-1,%rax\nmovq $-1,%rcx\nmovq $-1,%rdx\nmovq $-1,%r8\nmovq $-1,%r9\nmovq $-1,%r10\nmovq $-1,%r11\n"
    ".irp reg,0,1,2,3,4,5\npcmpeqb %xmm\\reg,%xmm\\reg\n.endr\n"
    "ret\n.seh_endproc\n");

static void registers(void) {
    int bad = 0;
    runs = 0;
    QueueUserAPC(clobber_volatile, GetCurrentThread(), 0);
    QueueUserAPC(record, GetCurrentThread(), 0);
    if (call_preserved(alertable_sleep) != 0)
        bad++, fail("registers clobbered", 0);
    if (sleep_result != WAIT_IO_COMPLETION || runs != 2)
        bad++, fail("registers apcs", runs);
    report("registers", bad);
}

// ---- exit-race ----

static volatile LONG race_runs, race_foreign;
static volatile DWORD race_tid;

static void CALLBACK race_apc(ULONG_PTR p) {
    (void)p;
    if (GetCurrentThreadId() != race_tid)
        InterlockedIncrement(&race_foreign);
    InterlockedIncrement(&race_runs);
}

static DWORD WINAPI wait_once(LPVOID p) {
    (void)p;
    // APCs queued before the thread ran have run at its start (D245).
    if (race_runs > 0)
        return WAIT_IO_COMPLETION;
    return WaitForSingleObjectEx(never, LIMIT, TRUE);
}

static void exit_race(void) {
    int bad = 0;
    for (int i = 0; i < REPEATS && !bad; i++) {
        race_runs = race_foreign = 0;
        DWORD tid = 0;
        HANDLE t = CreateThread(0, 0, wait_once, 0, CREATE_SUSPENDED, &tid);
        race_tid = tid;
        ResumeThread(t);
        long queued = 0;
        for (int n = 0; n < 64; n++) {
            if (!QueueUserAPC(race_apc, t, 0)) {
                if (GetLastError() != ERROR_GEN_FAILURE)
                    bad++, fail("exit-race error", GetLastError());
                break;
            }
            queued++;
            if (i & 1)
                SwitchToThread();
        }
        WaitForSingleObject(t, LIMIT);
        DWORD code = 0;
        GetExitCodeThread(t, &code);
        LONG after = race_runs;
        Sleep(i % 50 == 0 ? 5 : 0);
        if (code != WAIT_IO_COMPLETION)
            bad++, fail("exit-race wake", code);
        if (race_runs < 1 || race_runs > queued || race_runs != after)
            bad++, fail("exit-race runs", race_runs);
        if (race_foreign)
            bad++, fail("exit-race foreign thread", race_foreign);
        if (QueueUserAPC(race_apc, t, 0) || GetLastError() != ERROR_GEN_FAILURE)
            bad++, fail("exit-race after exit", GetLastError());
        CloseHandle(t);
    }
    report("exit-race", bad);
}

// ---- alert (D246) ----

typedef LONG(NTAPI *test_alert_fn)(void);
typedef LONG(NTAPI *alert_thread_fn)(HANDLE);
typedef LONG(NTAPI *nt_wait_fn)(HANDLE, BOOLEAN, LARGE_INTEGER *);

static nt_wait_fn nt_wait;

static DWORD WINAPI nt_alertable_waiter(LPVOID p) {
    (void)p;
    LARGE_INTEGER t;
    t.QuadPart = -(LONGLONG)LIMIT * 10000;
    return (DWORD)nt_wait(never, TRUE, &t);
}

static void alert(void) {
    int bad = 0;
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    test_alert_fn test = (test_alert_fn)GetProcAddress(nt, "NtTestAlert");
    alert_thread_fn alert_thread = (alert_thread_fn)GetProcAddress(nt, "NtAlertThread");
    nt_wait = (nt_wait_fn)GetProcAddress(nt, "NtWaitForSingleObject");
    if (!test || !alert_thread || !nt_wait) {
        fail("alert exports", 0);
        return;
    }
    LONG s = test();
    if (s != 0)
        bad++, fail_status("alert nothing pending", s);
    if ((s = alert_thread(GetCurrentThread())) != 0)
        bad++, fail_status("alert self", s);
    if ((s = test()) != 0x101)
        bad++, fail_status("alert test", s);
    if ((s = test()) != 0)
        bad++, fail_status("alert consumed", s);
    runs = 0;
    QueueUserAPC(record, GetCurrentThread(), 9);
    if ((s = test()) != 0 || runs != 1 || seen_data != 9 || seen_tid != GetCurrentThreadId())
        bad++, fail_status("alert apcs", s);
    // Both pending: the alert first, the APC at the next call.
    QueueUserAPC(record, GetCurrentThread(), 10);
    alert_thread(GetCurrentThread());
    if ((s = test()) != 0x101 || runs != 1)
        bad++, fail_status("alert both", s);
    if ((s = test()) != 0 || runs != 2 || seen_data != 10)
        bad++, fail_status("alert then the apc", s);
    // Another thread's alertable wait.
    DWORD tid = 0;
    HANDLE t = CreateThread(0, 0, nt_alertable_waiter, 0, 0, &tid);
    Sleep(20);
    if ((s = alert_thread(t)) != 0)
        bad++, fail_status("alert other", s);
    DWORD code = 0;
    WaitForSingleObject(t, LIMIT);
    GetExitCodeThread(t, &code);
    if (code != 0x101)
        bad++, fail_status("alert other wait", code);
    // THREAD_ALERT is needed; a bad handle fails.
    HANDLE weak = OpenThread(SYNCHRONIZE | THREAD_QUERY_INFORMATION | THREAD_SET_CONTEXT, FALSE, GetCurrentThreadId());
    if ((s = alert_thread(weak)) != (LONG)0xC0000022)
        bad++, fail_status("alert access", s);
    if ((s = alert_thread((HANDLE)(ULONG_PTR)0x7770)) != (LONG)0xC0000008)
        bad++, fail_status("alert bad handle", s);
    if ((s = test()) != 0)
        bad++, fail_status("alert none left", s);
    CloseHandle(weak);
    CloseHandle(t);
    report("alert", bad);
}

// ---- caught (D249) ----

static volatile LONG cg_step, cg_filter_at, cg_finally_at, cg_handler_at;
static volatile LONG cg_returned, cg_went_on, cg_remaining;
static volatile LONG cg_remaining_at;  // step at which the first remaining APC ran (diagnostic)
static volatile DWORD cg_code, cg_params;
static volatile ULONG_PTR cg_info0, cg_info1;

static void CALLBACK cg_raise_av(ULONG_PTR p) {
    __try {
        load(p);
        cg_went_on = 1;
    } __finally {
        cg_finally_at = ++cg_step;
    }
}

static void CALLBACK cg_raise_software(ULONG_PTR p) {
    ULONG_PTR param = (ULONG_PTR)DATA;
    (void)p;
    RaiseException(0xE0424201, 0, 1, &param);
    cg_went_on = 1;
}

static void CALLBACK cg_count(ULONG_PTR p) {
    (void)p;
    if (cg_remaining == 0)
        cg_remaining_at = ++cg_step;
    cg_remaining++;
}

static LONG cg_filter(EXCEPTION_POINTERS *ep) {
    cg_filter_at = ++cg_step;
    cg_code = ep->ExceptionRecord->ExceptionCode;
    cg_params = ep->ExceptionRecord->NumberParameters;
    cg_info0 = cg_params > 0 ? ep->ExceptionRecord->ExceptionInformation[0] : 0xBAD;
    cg_info1 = cg_params > 1 ? ep->ExceptionRecord->ExceptionInformation[1] : 0xBAD;
    return EXCEPTION_EXECUTE_HANDLER;
}

static void cg_reset(void) {
    cg_step = cg_filter_at = cg_finally_at = cg_handler_at = 0;
    cg_returned = cg_went_on = 0;
    cg_code = cg_params = 0;
    cg_info0 = cg_info1 = 0;
}

static void caught_family(void) {
    int bad;
    DWORD r;
    // An access violation (a read of address 0) with an APC queued after it.
    cg_reset();
    cg_remaining = 0;
    cg_remaining_at = 0;
    QueueUserAPC(cg_raise_av, GetCurrentThread(), 0);
    QueueUserAPC(cg_count, GetCurrentThread(), 0);
    __try {
        SleepEx(INFINITE, TRUE);
        cg_returned = 1;
    } __except (cg_filter(GetExceptionInformation())) {
        cg_handler_at = ++cg_step;
    }
    bad = 0;
    if (cg_handler_at == 0 || cg_returned || cg_went_on)
        bad++, fail("caught", cg_handler_at * 100 + cg_returned * 10 + cg_went_on);
    if (cg_code != EXCEPTION_ACCESS_VIOLATION || cg_params != 2 || cg_info0 != 0 || cg_info1 != 0)
        bad++, fail("caught record", (long long)cg_code);
    report("caught", bad);
    // The steps, as the native Windows run r5 numbered them (D251): the
    // filter 1, the APC's __finally 2, the remaining APC 3, the handler 4.
    bad = 0;
    if (cg_filter_at != 1 || cg_finally_at != 2 || cg_handler_at != 4)
        bad++, fail("caught finally", cg_filter_at * 100 + cg_finally_at * 10 + cg_handler_at);
    report("caught finally", bad);
    bad = 0;
    if (cg_remaining != 1 || cg_remaining_at != 3)
        // Diagnostic: one digit per step (remaining APC, filter, __finally, handler).
        bad++, fail("caught remaining ran in the wait", cg_remaining_at * 1000 + cg_filter_at * 100 + cg_finally_at * 10 + cg_handler_at);
    if ((r = SleepEx(0, TRUE)) != 0 || cg_remaining != 1)
        bad++, fail("caught remaining", (long long)r * 10 + cg_remaining);
    report("caught remaining", bad);
    // A software exception with one parameter.
    cg_reset();
    QueueUserAPC(cg_raise_software, GetCurrentThread(), 0);
    __try {
        WaitForSingleObjectEx(never, INFINITE, TRUE);
        cg_returned = 1;
    } __except (cg_filter(GetExceptionInformation())) {
        cg_handler_at = ++cg_step;
    }
    bad = 0;
    if (cg_handler_at != 2 || cg_filter_at != 1 || cg_returned || cg_went_on)
        bad++, fail("caught software", cg_handler_at * 100 + cg_returned * 10 + cg_went_on);
    if (cg_code != 0xE0424201 || cg_params != 1 || cg_info0 != (ULONG_PTR)DATA)
        bad++, fail("caught software record", (long long)cg_code);
    report("caught software", bad);
    // The thread goes on: alertable calls with nothing queued.
    bad = 0;
    if ((r = SleepEx(0, TRUE)) != 0)
        bad++, fail("caught after sleep", r);
    if ((r = WaitForSingleObjectEx(never, 0, TRUE)) != WAIT_TIMEOUT)
        bad++, fail("caught after wait", r);
    report("caught after", bad);
}

// ---- unhandled ----

static void CALLBACK unhandled(ULONG_PTR p) {
    (void)p;
    RaiseException(0xE0424200, 0, 0, 0);
}

static void CALLBACK remaining_ran(ULONG_PTR p) {
    (void)p;
    out("remaining ran\n");
}

void entry(void) {
    never = CreateEventA(0, TRUE, FALSE, 0);
    // Before "--unhandled", which it contains.
    if (contains(GetCommandLineA(), "--unhandled-remaining")) {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        QueueUserAPC(unhandled, GetCurrentThread(), 0);
        QueueUserAPC(remaining_ran, GetCurrentThread(), 0);
        out("m9 apc unhandled-remaining: raising\n");
        SleepEx(0, TRUE);
        out("FAIL unhandled-remaining: the wait returned\n");
        ExitProcess(1);
    }
    if (contains(GetCommandLineA(), "--unhandled")) {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        QueueUserAPC(unhandled, GetCurrentThread(), 0);
        out("m9 apc unhandled: raising\n");
        SleepEx(0, TRUE);
        out("FAIL unhandled: the wait returned\n");
        ExitProcess(1);
    }
    if (contains(GetCommandLineA(), "--caught")) {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        caught_family();
        out(failures ? "m9 apc caught: fail\n" : "m9 apc caught: pass\n");
        ExitProcess(failures);
    }
    target();
    non_alertable();
    ordering();
    outcomes();
    thread_start();
    errors();
    exception();
    registers();
    alert();
    exit_race();
    out(failures ? "m9 apc: fail\n" : "m9 apc: pass\n");
    ExitProcess(failures);
}
