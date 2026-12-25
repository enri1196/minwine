// arch: x86
// level: crt
// link: ws2_32
// cflags: -fno-omit-frame-pointer
//
// M11 (D1106, D1154): SuspendThread and TerminateThread on the threads of a
// 32-bit program: ones that run 32-bit code, wait, or hold a lock, and the
// exits after them; and GetThreadContext and SetThreadContext on them
// (D1190), what m11_wow64_k32_suspend does not try: every part of the
// registers, a change that must take effect exactly once wherever the thread
// was stopped, single steps across system calls, and a walk of the stack.
// Self-checking (oracle = no); it checks the documented contract, except the
// lines marked "(rule)", which D1106 and D1190 infer or decide for minwine.
// No addresses or ids.
// "registers <rounds>" repeats the register part and the allocating threads;
// the other arguments are the children of the exit cases.
#include <winsock2.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

#define MARK 0x5AFEC0DEu
#define LIMIT 20000

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

static int ended(HANDLE t, DWORD code) {
    DWORD got = 0;
    return WaitForSingleObject(t, LIMIT) == WAIT_OBJECT_0 && GetExitCodeThread(t, &got) && got == code;
}

static HANDLE start(LPTHREAD_START_ROUTINE f, void *arg) {
    HANDLE t = CreateThread(NULL, 0, f, arg, 0, NULL);
    if (!t)
        check("a thread starts", 0);
    return t;
}

typedef struct {
    volatile LONG count;
    volatile LONG stop, ready;
    HANDLE object;
} work;

// Count until told to stop, with the mark in EBX only; 0 if a stop changed
// it, the flags' direction bit or the x87 stack.
static DWORD WINAPI spin(void *arg) {
    work *w = arg;
    DWORD mark = MARK;
    double kept;
    w->ready = 1;
    __asm__ volatile("fldpi\n1: incl (%2)\n\tcmpl $0, (%3)\n\tje 1b\n\tfstpl %1"
                     : "+b"(mark), "=m"(kept)
                     : "r"(&w->count), "r"(&w->stop)
                     : "memory", "cc");
    return mark == MARK && kept > 3.14 && kept < 3.15 ? 3 : 0;
}

// Wait for the object, with the mark on the stack only.
static DWORD WINAPI wait_object(void *arg) {
    work *w = arg;
    volatile DWORD mark = MARK;
    w->ready = 1;
    DWORD r = WaitForSingleObject(w->object, INFINITE);
    return mark == MARK ? 100 + r : 0;
}

static void wait_ready(work *w) {
    for (int i = 0; !w->ready && i < LIMIT; i++)
        Sleep(1);
}

static void running(void) {
    printf("-- a thread that runs\n");
    work w = {0};
    HANDLE t = start(spin, &w);
    wait_ready(&w);
    while (!w.count)
        Sleep(0);
    check("suspends", SuspendThread(t) == 0);
    LONG n = w.count;
    Sleep(30);
    check("does not run", w.count == n);
    check("counts", SuspendThread(t) == 1 && ResumeThread(t) == 2 && ResumeThread(t) == 1);
    for (int i = 0; w.count == n && i < LIMIT; i++)
        Sleep(1);
    check("runs again", w.count != n);
    int ok = 1;
    for (int i = 0; i < 2000; i++)
        ok &= SuspendThread(t) == 0 && ResumeThread(t) == 1;
    check("stops many times", ok);
    w.stop = 1;
    check("and keeps its registers", ended(t, 3));
    SetLastError(0);
    check("an ended thread does not suspend", SuspendThread(t) == (DWORD)-1 && GetLastError() == ERROR_ACCESS_DENIED);
    CloseHandle(t);
}

static void waiting(void) {
    printf("-- a thread that waits\n");
    work w = {0};
    w.object = CreateEventA(NULL, FALSE, FALSE, NULL);
    HANDLE t = start(wait_object, &w);
    wait_ready(&w);
    Sleep(30);
    check("suspends", SuspendThread(t) == 0);
    SetEvent(w.object);
    Sleep(30);
    check("takes no signal while suspended (rule)", WaitForSingleObject(w.object, 0) == WAIT_OBJECT_0);
    ResumeThread(t);
    check("still waits", WaitForSingleObject(t, 30) == WAIT_TIMEOUT);
    SetEvent(w.object);
    check("and gets the next one", ended(t, 100));
    CloseHandle(t);
    CloseHandle(w.object);
}

// ---- registers

typedef struct {
    volatile LONG count, stop;    // 0, 4
    volatile DWORD esi, ebx, esp; // 8, 12, 16
    volatile LONG hits;           // 20
    volatile DWORD xmm7;          // 24
    BYTE st0[12];                 // 28
} regs;
_Static_assert(offsetof(regs, st0) == 28, "the offsets below");

// roam: count in memory and in ESI, with EBX, ST(0) and XMM7 set once, until
// told to stop; then store them. caller: a system call in a loop, ESP
// published; whoever puts it at caller_hit, with EDI at the block and that
// ESP, is counted in `hits`, and the loop goes on.
DWORD WINAPI roam(void *);
DWORD WINAPI caller(void *);
void caller_hit(void);
void *volatile system_call;
__asm__(".text\n"
        ".globl _roam@4\n"
        "_roam@4:\n"
        "    push %ebx\n    push %esi\n    push %edi\n"
        "    mov 16(%esp), %edi\n"
        "    mov $0x5AFEC0DE, %ebx\n"
        "    xor %esi, %esi\n"
        "    fldpi\n"
        "    movd %ebx, %xmm7\n"
        "1:  add $1, %esi\n"
        "    lock incl (%edi)\n"
        "    cmpl $0, 4(%edi)\n"
        "    je 1b\n"
        "    mov %esi, 8(%edi)\n"
        "    mov %ebx, 12(%edi)\n"
        "    movd %xmm7, 24(%edi)\n"
        "    fstpt 28(%edi)\n"
        "    mov $3, %eax\n"
        "    pop %edi\n    pop %esi\n    pop %ebx\n"
        "    ret $4\n"
        ".globl _caller@4\n"
        "_caller@4:\n"
        "    push %ebx\n    push %esi\n    push %edi\n    push %ebp\n"
        "    mov 20(%esp), %edi\n"
        "2:  mov %esp, 16(%edi)\n"
        "    call *_system_call\n"
        "    lock incl (%edi)\n"
        "    cmpl $0, 4(%edi)\n"
        "    je 2b\n"
        "    mov $3, %eax\n"
        "    pop %ebp\n    pop %edi\n    pop %esi\n    pop %ebx\n"
        "    ret $4\n"
        ".globl _caller_hit\n"
        "_caller_hit:\n"
        "    lock incl 20(%edi)\n"
        "    jmp 2b\n");

static int in_module(const char *name, DWORD at) {
    BYTE *base = (BYTE *)GetModuleHandleA(name);
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    return at >= (DWORD)base && at < (DWORD)base + nt->OptionalHeader.SizeOfImage;
}

static void wait_past(volatile LONG *count, LONG n) {
    for (int i = 0; *count == n && i < LIMIT; i++)
        Sleep(i > 100);
}

#define EVERY_PART (CONTEXT_FULL | CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS)

static void each_part(void) {
    static const BYTE pi[10] = {0x35, 0xC2, 0x68, 0x21, 0xA2, 0xDA, 0x0F, 0xC9, 0x00, 0x40};
    static const BYTE one[10] = {0, 0, 0, 0, 0, 0, 0, 0x80, 0xFF, 0x3F};
    regs w = {0};
    CONTEXT c, d;
    HANDLE t = start(roam, &w);
    wait_past(&w.count, 0);
    memset(&c, 0, sizeof c);
    c.ContextFlags = EVERY_PART;
    SuspendThread(t);
    int ok = GetThreadContext(t, &c);
    DWORD ahead = c.Esi - w.count;
    check("the integer and control registers", ok && c.Ebx == MARK && ahead <= 1 && in_module(NULL, c.Eip));
    check("the selectors", (c.SegCs & 3) == 3 && c.SegSs == c.SegDs && c.SegFs && c.SegFs != c.SegDs);
    check("the x87 state", !memcmp(c.FloatSave.RegisterArea, pi, 10) && (c.FloatSave.TagWord & 0xFFFF) == 0x3FFF);
    check("the SSE state", *(DWORD *)&c.ExtendedRegisters[160 + 7 * 16] == MARK && *(DWORD *)&c.ExtendedRegisters[24] == 0x1F80);
    // Only the parts asked for, and only as much memory as they need.
    BYTE *pages = VirtualAlloc(NULL, 0x2000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(pages + 0x1000, 0x1000, PAGE_NOACCESS, &old);
    CONTEXT *edge = (CONTEXT *)(pages + 0x1000 - offsetof(CONTEXT, ExtendedRegisters));
    memset(edge, 0x11, offsetof(CONTEXT, ExtendedRegisters));
    edge->ContextFlags = CONTEXT_CONTROL;
    check("only the parts asked for", GetThreadContext(t, edge) && edge->Eip == c.Eip && edge->Ebp == c.Ebp
                                          && edge->Ebx == 0x11111111 && edge->SegFs == 0x11111111
                                          && edge->FloatSave.ControlWord == 0x11111111);
    edge->ContextFlags = CONTEXT_FULL | CONTEXT_EXTENDED_REGISTERS;
    SetLastError(0);
    check("and no memory it cannot write", !GetThreadContext(t, edge) && GetLastError() == ERROR_NOACCESS);
    VirtualFree(pages, 0, MEM_RELEASE);
    memset(&d, 0x11, sizeof d);
    d.ContextFlags = 7;
    // Native run 51756426351 (D1250).
    check("the parts without CONTEXT_i386, too", GetThreadContext(t, &d) && d.ContextFlags == CONTEXT_FULL && d.Eip == c.Eip
                                                     && d.Ebx == c.Ebx && d.FloatSave.ControlWord == 0x11111111);
    d.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    check("no debug registers are set", GetThreadContext(t, &d) && !d.Dr0 && !d.Dr3 && !d.Dr7);

    c.Ebx = ~MARK;
    memcpy(c.FloatSave.RegisterArea, one, 10);
    *(DWORD *)&c.ExtendedRegisters[160 + 7 * 16] = 7;
    check("every part changes", SetThreadContext(t, &c));
    memset(&d, 0, sizeof d);
    d.ContextFlags = EVERY_PART;
    check("and reads back", GetThreadContext(t, &d) && d.Ebx == ~MARK && d.Eip == c.Eip && d.Esp == c.Esp
                                && !memcmp(d.FloatSave.RegisterArea, one, 10)
                                && *(DWORD *)&d.ExtendedRegisters[160 + 7 * 16] == 7);
    ResumeThread(t);
    ok = 1;
    for (int i = 0; i < 100; i++) {
        wait_past(&w.count, w.count);
        SuspendThread(t);
        c.ContextFlags = CONTEXT_INTEGER;
        ok &= GetThreadContext(t, &c);
        c.Esi += 0x01000000;
        ok &= SetThreadContext(t, &c);
        ok &= ResumeThread(t) == 1;
    }
    w.stop = 1;
    check("a thread that runs goes on with them", ok && ended(t, 3) && w.ebx == ~MARK && w.xmm7 == 7 && !memcmp(w.st0, one, 10));
    check("each change once", w.esi - (DWORD)w.count == 100 * 0x01000000u);
    CloseHandle(t);
}

// Put the thread at caller_hit again and again, wherever it is.
static void exactly_once(int rounds) {
    regs w = {0};
    CONTEXT c;
    int ok = 1, inside = 0;
    HANDLE t = start(caller, &w);
    wait_past(&w.count, 0);
    for (int i = 0; i < rounds; i++) {
        for (volatile int k = (i * 37) % 500; k; k--)
            ;
        ok &= SuspendThread(t) == 0;
        c.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
        ok &= GetThreadContext(t, &c);
        inside += in_module("ntdll", c.Eip);
        c.Eip = (DWORD)caller_hit;
        c.Esp = w.esp;
        c.Edi = (DWORD)&w;
        ok &= SetThreadContext(t, &c);
        ok &= ResumeThread(t) == 1;
        wait_past(&w.hits, i);
        ok &= w.hits == i + 1;
    }
    w.stop = 1;
    check("a new EIP takes effect once, in and out of calls", ok && ended(t, 3) && w.hits == rounds);
    check("it was stopped in calls, too", inside > 0);
    CloseHandle(t);
}

static volatile LONG steps, astray;
static LONG step_limit;

static LONG CALLBACK on_step(EXCEPTION_POINTERS *p) {
    if (p->ExceptionRecord->ExceptionCode != EXCEPTION_SINGLE_STEP)
        return EXCEPTION_CONTINUE_SEARCH;
    DWORD eip = p->ContextRecord->Eip;
    // The program, ntdll, or the way out of 32-bit code it calls (WOW32Reserved).
    int known = in_module(NULL, eip) || in_module("ntdll", eip) || (eip ^ __readfsdword(0xC0)) < 0x1000;
    astray += (DWORD)p->ExceptionRecord->ExceptionAddress != eip || !known;
    if (++steps < step_limit)
        p->ContextRecord->EFlags |= 0x100;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void single_steps(void) {
    regs w = {0};
    CONTEXT c;
    void *veh = AddVectoredExceptionHandler(1, on_step);
    HANDLE t = start(caller, &w);
    wait_past(&w.count, 0);
    steps = astray = 0;
    step_limit = 5000;
    SuspendThread(t);
    c.ContextFlags = CONTEXT_CONTROL;
    int ok = GetThreadContext(t, &c);
    c.EFlags |= 0x100;
    ok &= SetThreadContext(t, &c);
    ResumeThread(t);
    for (int i = 0; steps < step_limit && i < LIMIT; i++)
        Sleep(1);
    LONG n = w.count;
    wait_past(&w.count, n);
    w.stop = 1;
    check("the trap flag steps a thread, across calls", ok && ended(t, 3) && steps == step_limit);
    check("one instruction at a time", !astray);
    CloseHandle(t);
    RemoveVectoredExceptionHandler(veh);
}

// The floating-point state a handler finds and leaves.
static volatile int state_seen;

static LONG CALLBACK on_ud2(EXCEPTION_POINTERS *p) {
    CONTEXT *c = p->ContextRecord;
    if (p->ExceptionRecord->ExceptionCode != EXCEPTION_ILLEGAL_INSTRUCTION)
        return EXCEPTION_CONTINUE_SEARCH;
    state_seen = (c->ContextFlags & EVERY_PART) == EVERY_PART && (c->FloatSave.TagWord & 0xFFFF) == 0x3FFF
                 && c->FloatSave.RegisterArea[9] == 0x40 && *(DWORD *)&c->ExtendedRegisters[160 + 7 * 16] == MARK;
    c->FloatSave.RegisterArea[8]++; // the exponent: twice pi
    *(DWORD *)&c->ExtendedRegisters[160 + 7 * 16] = 7;
    c->Eip += 2;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void handler_state(void) {
    void *veh = AddVectoredExceptionHandler(1, on_ud2);
    double st;
    DWORD xmm = MARK;
    __asm__ volatile("movd %1, %%xmm7\n\tfldpi\n\tud2\n\tfstpl %0\n\tmovd %%xmm7, %1" : "=m"(st), "+r"(xmm) : : "xmm7", "memory");
    check("a handler sees the x87 and SSE state", state_seen);
    check("and changes it", xmm == 7 && st > 6.28 && st < 6.29);
    RemoveVectoredExceptionHandler(veh);
}

static void *volatile above[2];

static __attribute__((noinline)) DWORD walked_inner(void *arg) {
    above[0] = __builtin_return_address(0);
    DWORD r = ((work *)arg)->object ? wait_object(arg) : spin(arg);
    return r + (above[0] == NULL);
}

static __attribute__((noinline)) DWORD WINAPI walked_outer(void *arg) {
    above[1] = __builtin_return_address(0);
    DWORD r = walked_inner(arg);
    return r + (above[1] == NULL);
}

// The chain of EBP frames: does it lead through both return addresses?
static int walk(HANDLE t) {
    CONTEXT c;
    DWORD frame[2], ebp;
    SIZE_T n;
    int found = 0;
    c.ContextFlags = CONTEXT_CONTROL;
    if (!GetThreadContext(t, &c))
        return 0;
    ebp = c.Ebp;
    for (int i = 0; i < 64 && ReadProcessMemory(GetCurrentProcess(), (void *)ebp, frame, sizeof frame, &n); i++) {
        if (found < 2 && frame[1] == (DWORD)above[found])
            found++;
        if (frame[0] <= ebp)
            break;
        ebp = frame[0];
    }
    return found == 2;
}

static void walks(void) {
    for (int waits = 0; waits < 2; waits++) {
        work w = {0};
        w.object = waits ? CreateEventA(NULL, FALSE, FALSE, NULL) : NULL;
        HANDLE t = start(walked_outer, &w);
        wait_ready(&w);
        Sleep(waits ? 30 : 0);
        SuspendThread(t);
        int ok = walk(t);
        ResumeThread(t);
        w.stop = 1;
        if (waits)
            SetEvent(w.object);
        check(waits ? "its stack is walked while it waits" : "its stack is walked while it runs", ok && ended(t, waits ? 100 : 3));
        CloseHandle(t);
        if (waits)
            CloseHandle(w.object);
    }
}

static void __cdecl landed(DWORD code) {
    ExitThread(code);
}

static void __cdecl landed_forever(DWORD arg) {
    *(volatile LONG *)arg = 1;
    for (;;)
        ;
}

static void redirect(CONTEXT *c, void (*to)(DWORD), DWORD arg) {
    c->Esp = ((c->Esp - 256) & ~15u) - 4;
    c->Eip = (DWORD)to;
    ((DWORD *)c->Esp)[1] = arg;
}

static DWORD WINAPI change_self(void *arg) {
    CONTEXT c;
    char here;
    (void)arg;
    c.ContextFlags = CONTEXT_FULL;
    if (!GetThreadContext(GetCurrentThread(), &c) || !in_module("ntdll", c.Eip) || c.Esp > (DWORD)&here
        || c.Esp < (DWORD)&here - 0x1000)
        return 1;
    // In this function's frame: below ESP, SetThreadContext's own calls would
    // write over the argument.
    DWORD room[256];
    c.Esp = (DWORD)(room + 256);
    redirect(&c, landed, 43);
    SetThreadContext(GetCurrentThread(), &c);
    return 2;
}

static DWORD WINAPI wait_address(void *arg) {
    typedef BOOL(WINAPI * wait_t)(volatile void *, void *, SIZE_T, DWORD);
    work *w = arg;
    LONG zero = 0;
    wait_t wait = (wait_t)(void *)GetProcAddress(GetModuleHandleA("kernelbase"), "WaitOnAddress");
    w->ready = 1;
    while (!w->stop)
        wait(&w->stop, &zero, sizeof zero, INFINITE);
    return 9;
}

static void elsewhere(void) {
    HANDLE t = start(change_self, NULL);
    check("a thread changes its own", ended(t, 43));
    CloseHandle(t);

    typedef void(WINAPI * wake_t)(void *);
    wake_t wake = (wake_t)(void *)GetProcAddress(GetModuleHandleA("kernelbase"), "WakeByAddressAll");
    work w = {0};
    volatile LONG there = 0;
    CONTEXT c;
    t = start(wait_address, &w);
    wait_ready(&w);
    Sleep(30);
    SuspendThread(t);
    c.ContextFlags = CONTEXT_FULL;
    int ok = GetThreadContext(t, &c);
    redirect(&c, landed_forever, (DWORD)&there);
    ok &= SetThreadContext(t, &c);
    ResumeThread(t);
    w.stop = 1;
    wake((void *)&w.stop);
    wait_past(&there, 0);
    ok &= there == 1 && SuspendThread(t) == 0 && ResumeThread(t) == 1;
    check("a thread taken out of an address wait still ends", ok && TerminateThread(t, 26) && ended(t, 26));
    CloseHandle(t);
}

// Threads sent elsewhere while they start: before their first instruction and
// in the program. One that is stopped in a DLL's attach may hold a lock (the
// heap's), which it would take along; it gets its registers back as they are.
static void while_it_starts(void) {
    DWORD first = (DWORD)GetProcAddress(GetModuleHandleA("ntdll"), "RtlUserThreadStart");
    int ok = 1, sent = 0;
    for (int i = 0; i < 300; i++) {
        work w = {0};
        CONTEXT c;
        HANDLE t = start(spin, &w);
        if (i % 4 == 3)
            wait_ready(&w);
        else
            for (volatile int k = (i * 997) % 60000; k; k--)
                ;
        ok &= SuspendThread(t) == 0;
        c.ContextFlags = CONTEXT_CONTROL;
        ok &= GetThreadContext(t, &c);
        int away = c.Eip == first || in_module(NULL, c.Eip);
        if (away)
            redirect(&c, landed, 1000 + i);
        ok &= SetThreadContext(t, &c);
        w.stop = !away;
        ok &= ResumeThread(t) == 1 && ended(t, away ? 1000 + i : 3);
        sent += away;
        CloseHandle(t);
    }
    check("threads sent elsewhere as they start (rule)", ok && sent >= 75);
}

static void registers(int rounds) {
    printf("-- registers\n");
    system_call = (void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtYieldExecution");
    each_part();
    exactly_once(rounds);
    single_steps();
    handler_state();
    walks();
    elsewhere();
    while_it_starts();
}

static DWORD WINAPI suspend_self(void *arg) {
    (void)arg;
    return 10 + SuspendThread(GetCurrentThread());
}

static volatile LONG mutual_done;
static HANDLE pair[2];

static DWORD WINAPI suspend_other(void *arg) {
    int me = (int)(INT_PTR)arg;
    for (int i = 0; i < 500; i++) {
        SuspendThread(pair[!me]);
        ResumeThread(pair[!me]);
    }
    InterlockedIncrement(&mutual_done);
    return 0;
}

static void counts(void) {
    printf("-- counts\n");
    HANDLE t = start(suspend_self, NULL);
    DWORD n = 0;
    for (int i = 0; !n && i < LIMIT; i++) {
        Sleep(1);
        n = ResumeThread(t);
    }
    check("a thread suspends itself", n == 1 && ended(t, 10));
    CloseHandle(t);

    for (int i = 0; i < 2; i++)
        pair[i] = CreateThread(NULL, 0, suspend_other, (void *)(INT_PTR)i, CREATE_SUSPENDED, NULL);
    // Each may stop the other; this thread keeps both going.
    for (int i = 0; mutual_done < 2 && i < LIMIT; i++) {
        ResumeThread(pair[0]);
        ResumeThread(pair[1]);
        Sleep(i > 100);
    }
    ResumeThread(pair[0]);
    ResumeThread(pair[1]);
    check("two threads suspend each other", WaitForMultipleObjects(2, pair, TRUE, LIMIT) == WAIT_OBJECT_0);

    work w = {0};
    t = start(spin, &w);
    int ok = 1;
    for (DWORD i = 0; i < 127; i++)
        ok &= SuspendThread(t) == i;
    check("127 levels", ok);
    SetLastError(0);
    check("and no more", SuspendThread(t) == (DWORD)-1 && GetLastError() == ERROR_SIGNAL_REFUSED);
    w.stop = 1;
    while (ResumeThread(t) > 1)
        ;
    check("are undone", ended(t, 3));
    CloseHandle(t);
}

static DWORD WINAPI hold_mutex(void *arg) {
    work *w = arg;
    WaitForSingleObject(w->object, INFINITE);
    w->ready = 1;
    Sleep(INFINITE);
    return 0;
}

static CRITICAL_SECTION section;
static volatile LONG entered;

static DWORD WINAPI enter(void *arg) {
    InterlockedIncrement((volatile LONG *)arg);
    EnterCriticalSection(&section);
    entered++;
    LeaveCriticalSection(&section);
    return 5;
}

static void killed(void) {
    printf("-- a thread that is ended\n");
    work w = {0};
    HANDLE t = start(spin, &w);
    wait_ready(&w);
    check("while it runs", TerminateThread(t, 21) && ended(t, 21));
    CloseHandle(t);
    int all = 1;
    for (DWORD i = 0; i < 200; i++) {
        memset(&w, 0, sizeof w);
        t = start(spin, &w);
        if (i & 1)
            wait_ready(&w);
        all &= TerminateThread(t, 1000 + i) && ended(t, 1000 + i);
        CloseHandle(t);
    }
    check("again and again, also as it starts", all);

    memset(&w, 0, sizeof w);
    t = start(spin, &w);
    wait_ready(&w);
    SuspendThread(t);
    LONG n = w.count;
    check("while it is suspended", TerminateThread(t, 22) && ended(t, 22) && w.count == n);
    CloseHandle(t);

    memset(&w, 0, sizeof w);
    w.object = CreateMutexA(NULL, FALSE, NULL);
    t = start(hold_mutex, &w);
    wait_ready(&w);
    Sleep(10);
    check("while it sleeps", TerminateThread(t, 23) && ended(t, 23));
    check("abandons its mutex", WaitForSingleObject(w.object, LIMIT) == WAIT_ABANDONED);
    CloseHandle(t);
    w.ready = 0;
    t = start(wait_object, &w);
    wait_ready(&w);
    Sleep(10);
    check("while it waits", TerminateThread(t, 24) && ended(t, 24));
    ReleaseMutex(w.object);
    check("and takes nothing afterwards", WaitForSingleObject(w.object, 0) == WAIT_OBJECT_0);
    CloseHandle(t);
    CloseHandle(w.object);

    // Waiters of one critical section: the others get it.
    HANDLE many[6];
    volatile LONG arrived = 0;
    InitializeCriticalSection(&section);
    EnterCriticalSection(&section);
    for (int i = 0; i < 6; i++)
        many[i] = start(enter, (void *)&arrived);
    while (arrived < 6)
        Sleep(1);
    Sleep(50);
    int ok = 1;
    for (int i = 0; i < 6; i += 2)
        ok &= TerminateThread(many[i], 25) && ended(many[i], 25);
    LeaveCriticalSection(&section);
    for (int i = 1; i < 6; i += 2)
        ok &= ended(many[i], 5);
    check("while it waits for a critical section", ok && entered == 3);
    check("which stays usable", TryEnterCriticalSection(&section));
    LeaveCriticalSection(&section);
    for (int i = 0; i < 6; i++)
        CloseHandle(many[i]);
}

static DWORD WINAPI call_accept(void *arg) {
    accept((SOCKET)arg, NULL, NULL);
    return 0;
}

static DWORD WINAPI call_recv(void *arg) {
    char b[16];
    recv((SOCKET)arg, b, sizeof b, 0);
    return 0;
}

static void sockets(void) {
    printf("-- a thread in a socket call\n");
    WSADATA d;
    WSAStartup(MAKEWORD(2, 2), &d);
    struct sockaddr_in a = {0};
    int len = sizeof a;
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    SOCKET l = socket(AF_INET, SOCK_STREAM, 0), c = socket(AF_INET, SOCK_STREAM, 0);
    bind(l, (struct sockaddr *)&a, sizeof a);
    listen(l, 1);
    getsockname(l, (struct sockaddr *)&a, &len);
    HANDLE t = start(call_accept, (void *)l);
    Sleep(50);
    check("ends in accept", TerminateThread(t, 31) && ended(t, 31));
    CloseHandle(t);
    if (connect(c, (struct sockaddr *)&a, sizeof a)) {
        // accept would wait for good.
        printf("connect: error %d\n", WSAGetLastError());
        check("the listener still accepts", 0);
        return;
    }
    SOCKET s = accept(l, NULL, NULL);
    check("the listener still accepts", s != INVALID_SOCKET);
    t = start(call_recv, (void *)s);
    Sleep(50);
    check("ends in recv", TerminateThread(t, 32) && ended(t, 32));
    CloseHandle(t);
    char b[4] = {0};
    send(c, "abc", 3, 0);
    check("the socket still receives", recv(s, b, 3, 0) == 3 && !memcmp(b, "abc", 3));
    closesocket(s);
    closesocket(c);
    closesocket(l);
}

// Threads that allocate, take locks and wait, while this one stops them.
static SRWLOCK shared = SRWLOCK_INIT;
static volatile LONG stress_stop;

static DWORD WINAPI churn(void *arg) {
    unsigned seed = (unsigned)(UINT_PTR)arg;
    void *kept[16] = {0};
    HANDLE event = CreateEventA(NULL, FALSE, FALSE, NULL);
    while (!stress_stop) {
        seed = seed * 1103515245 + 12345;
        void **slot = &kept[seed >> 16 & 15];
        HeapFree(GetProcessHeap(), 0, *slot);
        *slot = HeapAlloc(GetProcessHeap(), 0, seed >> 20 & 1023);
        EnterCriticalSection(&section);
        entered++;
        LeaveCriticalSection(&section);
        AcquireSRWLockExclusive(&shared);
        entered--;
        ReleaseSRWLockExclusive(&shared);
        SetEvent(event);
        WaitForSingleObject(event, INFINITE);
        if (!(seed >> 16 & 255))
            WaitForSingleObject(event, 1);
    }
    CloseHandle(event);
    for (int i = 0; i < 16; i++)
        HeapFree(GetProcessHeap(), 0, kept[i]);
    return 6;
}

static void stress(int rounds) {
    HANDLE t[4];
    CONTEXT c;
    int ok = 1;
    stress_stop = 0;
    for (int i = 0; i < 4; i++)
        t[i] = start(churn, (void *)(UINT_PTR)(i + 1));
    for (int i = 0; i < rounds; i++) {
        HANDLE h = t[i & 3];
        ok &= SuspendThread(h) == 0;
        // Its registers as they are, put back: in a call the change waits.
        c.ContextFlags = CONTEXT_CONTROL | CONTEXT_SEGMENTS | CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS;
        ok &= GetThreadContext(h, &c) && c.Eip && c.Esp;
        if (i & 4)
            ok &= SetThreadContext(h, &c);
        ok &= ResumeThread(h) == 1;
    }
    stress_stop = 1;
    for (int i = 0; i < 4; i++) {
        ok &= ended(t[i], 6);
        CloseHandle(t[i]);
    }
    check("stopped, read and changed while they allocate", ok);
}

static DWORD WINAPI lock_heap(void *arg) {
    HeapLock(GetProcessHeap());
    *(volatile LONG *)arg = 1;
    Sleep(INFINITE);
    return 0;
}

static DWORD WINAPI lock_loader(void *arg) {
    typedef LONG(NTAPI * lock_t)(ULONG, ULONG *, ULONG_PTR *);
    ULONG_PTR cookie;
    ((lock_t)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "LdrLockLoaderLock"))(0, NULL, &cookie);
    *(volatile LONG *)arg = 1;
    Sleep(INFINITE);
    return 0;
}

static DWORD WINAPI end_main(void *arg) {
    TerminateThread((HANDLE)arg, 50);
    WaitForSingleObject((HANDLE)arg, INFINITE);
    ExitThread(64);
}

// A child: the exit code tells the parent that the exit happened.
static int child(const char *how) {
    volatile LONG held = 0;
    HANDLE t, me;
    if (!strcmp(how, "main")) {
        DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &me, 0, FALSE,
                        DUPLICATE_SAME_ACCESS);
        CreateThread(NULL, 0, end_main, me, 0, NULL);
        Sleep(INFINITE);
    }
    t = CreateThread(NULL, 0, strcmp(how, "loader") ? lock_heap : lock_loader, (void *)&held, 0, NULL);
    while (!held)
        Sleep(1);
    if (!strcmp(how, "suspended")) {
        SuspendThread(t);
        ExitProcess(63);
    }
    TerminateThread(t, 0);
    WaitForSingleObject(t, INFINITE);
    if (!strcmp(how, "loader"))
        ExitProcess(LoadLibraryA("version.dll") ? 62 : 1);
    ExitProcess(61);
}

static void exits(void) {
    printf("-- exits\n");
    static const struct {
        const char *how, *what;
        DWORD code;
    } cases[] = {
        {"heap", "after a thread ended with the heap's lock (rule)", 61},
        {"loader", "after one ended with the loader's lock, and a load (rule)", 62},
        {"suspended", "while a suspended thread has the heap's lock (rule)", 63},
        {"main", "by the last thread, after the first was ended", 64},
    };
    char self[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (int i = 0; i < 4; i++) {
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        snprintf(line, sizeof line, "\"%s\" %s", self, cases[i].how);
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
            check("a child starts", 0);
            return;
        }
        if (WaitForSingleObject(pi.hProcess, LIMIT) != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 99);
        WaitForSingleObject(pi.hProcess, LIMIT);
        GetExitCodeProcess(pi.hProcess, &code);
        if (code != cases[i].code)
            printf("  exit code %lu\n", (unsigned long)code);
        check(cases[i].what, code == cases[i].code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
}

int main(int argc, char **argv) {
    if (argc == 2)
        return child(argv[1]);
    if (argc == 3) {
        InitializeCriticalSection(&section);
        registers(atoi(argv[2]));
        stress(atoi(argv[2]));
        return fails != 0;
    }
    running();
    waiting();
    registers(2000);
    counts();
    killed();
    sockets();
    printf("-- threads that allocate\n");
    stress(2000);
    exits();
    printf("done: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
