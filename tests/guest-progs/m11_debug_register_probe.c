// level: crt
// M11, D1656: what Windows does with the debug registers where D1656 infers.
// Observation only: no checks and no addresses, a value is named by what it is
// or compared with another. Each section is a process of its own, because some
// may end it.
#include <windows.h>
#include <stdio.h>
#include <string.h>
// Its sections are other probes'.
#pragma clang diagnostic ignored "-Wunused-function"
#include "m11_context_wait.h"

#define EXECUTE 0u
#define WRITE 1u
#define IO 2u
#define ACCESS 3u

typedef LONG(NTAPI *continue_t)(CONTEXT *, BOOLEAN);
typedef VOID(NTAPI *restore_t)(CONTEXT *, EXCEPTION_RECORD *);

// What the handler writes into the context it goes on with.
enum { AS_IT_IS, CLEAR, CLEAR_WITHOUT_FLAG, SET_WITH_FLAG, SET_WITHOUT_FLAG, CLEAR_RF, CLEAR_DR6 };

static volatile int action, quiet;
static volatile LONG hits, runs;
static volatile ULONGLONG buffer[4];
static LONG_PTR skip;

__attribute__((noinline)) static void target(void) {
    __asm__ volatile("nop; nop");
    runs++;
}
__attribute__((noinline)) static void other(void) {
    __asm__ volatile("nop; nop; nop");
    runs++;
}
static ULONG_PTR enabled(int slot, DWORD kind, DWORD bits) {
    return ((ULONG_PTR)1 << (slot * 2)) | ((ULONG_PTR)(kind | bits << 2) << (16 + slot * 4));
}
static const char *name(ULONG_PTR p) {
    if (p == 0)
        return "0";
    if (p == (ULONG_PTR)target)
        return "target";
    if (p == (ULONG_PTR)other)
        return "other";
    if (p >= (ULONG_PTR)buffer && p < (ULONG_PTR)(buffer + 4))
        return "buffer";
    return "elsewhere";
}
static void show(const char *what, const CONTEXT *c) {
    // Registers that the flags leave out may hold anything.
    if (!(c->ContextFlags & CONTEXT_DEBUG_REGISTERS & 0xFFFF)) {
        printf("%s: no debug registers\n", what);
        return;
    }
    printf("%s: Dr0 %s Dr1 %s Dr2 %s Dr3 %s Dr6 %#llx Dr7 %#llx\n", what, name(c->Dr0), name(c->Dr1), name(c->Dr2),
           name(c->Dr3), (unsigned long long)c->Dr6, (unsigned long long)c->Dr7);
}

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    CONTEXT *c = e->ContextRecord;
    DWORD code = e->ExceptionRecord->ExceptionCode;
    LONG n = InterlockedIncrement(&hits);
    if (!quiet && n <= 8) {
        printf("  exception %#lx at %s, parameters %lu, flags %#lx, ip at the address %d, TF %d RF %d, ", code,
               name((ULONG_PTR)e->ExceptionRecord->ExceptionAddress), e->ExceptionRecord->NumberParameters,
               c->ContextFlags, c->CW_IP == (ULONG_PTR)e->ExceptionRecord->ExceptionAddress, !!(c->EFlags & 0x100),
               !!(c->EFlags & 0x10000));
        show("context", c);
    }
    if (n > 50) {
        printf("  it hits for ever\n");
        ExitProcess(3);
    }
    if (code == EXCEPTION_ILLEGAL_INSTRUCTION)
        c->CW_IP += skip;
    switch (action) {
    case CLEAR_WITHOUT_FLAG:
        c->ContextFlags &= ~(DWORD)(CONTEXT_DEBUG_REGISTERS & 0xFFFF);
        c->Dr7 = 0;
        break;
    case CLEAR:
        c->Dr7 = 0;
        break;
    case SET_WITH_FLAG:
        c->ContextFlags |= CONTEXT_DEBUG_REGISTERS;
        c->Dr0 = (ULONG_PTR)other;
        c->Dr7 = 1;
        break;
    case SET_WITHOUT_FLAG:
        c->ContextFlags &= ~(DWORD)(CONTEXT_DEBUG_REGISTERS & 0xFFFF);
        c->Dr0 = (ULONG_PTR)other;
        c->Dr7 = 1;
        break;
    case CLEAR_RF:
        c->EFlags &= ~0x10000u;
        break;
    case CLEAR_DR6:
        c->Dr6 = 0;
        break;
    }
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void get(const char *what, HANDLE t) {
    CONTEXT c;
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    SetLastError(0);
    if (GetThreadContext(t, &c))
        show(what, &c);
    else
        printf("%s: get fails, error %lu\n", what, GetLastError());
}
static int set6(HANDLE t, ULONG_PTR d0, ULONG_PTR d1, ULONG_PTR d6, ULONG_PTR d7) {
    CONTEXT c;
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    c.Dr0 = d0;
    c.Dr1 = d1;
    c.Dr6 = d6;
    c.Dr7 = d7;
    SetLastError(0);
    int ok = SetThreadContext(t, &c);
    DWORD error = GetLastError();
    if (!ok)
        printf("set fails, error %lu\n", error);
    return ok;
}
static void set(ULONG_PTR d0, ULONG_PTR d1, ULONG_PTR d7) { set6(GetCurrentThread(), d0, d1, 0, d7); }
static void result(const char *what) {
    printf("%s: exceptions %ld, runs %ld\n", what, hits, runs);
    hits = runs = 0;
}

// Runs the next instruction, and the one after it, with the trap flag set.
#ifdef _WIN64
#define STEP(next) __asm__ volatile("pushf; orl $0x100, (%%rsp); popf; " next "; nop" : : "r"(buffer) : "memory", "cc")
#else
#define STEP(next) __asm__ volatile("pushf; orl $0x100, (%%esp); popf; " next "; nop" : : "r"(buffer) : "memory", "cc")
#endif

static void start(void) {
    skip = 2;
    AddVectoredExceptionHandler(1, handler);
}

// Values written and read back, with nothing enabled that could hit.
static void values(void) {
    static const DWORD dr7[] = {0x400, 0x300, 0x2000, 0xC000, 0x2, 0xAA, 0xFFFF0000, 0x1000, 0x800};
    static const DWORD dr6[] = {0xF, 0x4000, 0x2000, 0x8000, 0xFFFF0FF0, 0xFFFFFFFF, 0x10000, 0x800};
    HANDLE me = GetCurrentThread();
    char line[64];
    get("at the start", me);
    for (size_t i = 0; i < sizeof dr7 / sizeof *dr7; i++) {
        snprintf(line, sizeof line, "Dr7 %#lx", dr7[i]);
        if (set6(me, 0, 0, 0, dr7[i]))
            get(line, me);
    }
    for (size_t i = 0; i < sizeof dr6 / sizeof *dr6; i++) {
        snprintf(line, sizeof line, "Dr6 %#lx", dr6[i]);
        if (set6(me, 0, 0, dr6[i], 0))
            get(line, me);
        snprintf(line, sizeof line, "Dr6 %#lx, a slot enabled", dr6[i]);
        if (set6(me, (ULONG_PTR)other, 0, dr6[i], 1))
            get(line, me);
    }
#ifdef _WIN64
    if (set6(me, 0, 0, 0xFFFFFFFF00000000ull, 0xFFFFFFFF00000000ull))
        get("upper halves", me);
#endif
    set(0, 0, 0);
    get("zeros", me);
}

static void addresses(void) {
    static const struct {
        const char *name;
        ULONG_PTR at;
    } a[] = {
#ifdef _WIN64
        {"kernel", 0xFFFF800000001000ull},
        {"kernel's last", 0xFFFFFFFFFFFFFFF8ull},
        {"not canonical", 0x0008000000000000ull},
        {"not canonical, upper", 0x8000000000000000ull},
        {"the user range's end", 0x00007FFFFFFF0000ull},
#else
        {"upper half", 0x80001000u},
        {"last", 0xFFFFFFF8u},
#endif
        {"1", 1},
        {"0x1000", 0x1000},
    };
    for (size_t i = 0; i < sizeof a / sizeof *a; i++)
        for (ULONG_PTR d7 = 0; d7 < 2; d7++) {
            CONTEXT c;
            memset(&c, 0, sizeof c);
            c.ContextFlags = CONTEXT_DEBUG_REGISTERS;
            if (!set6(GetCurrentThread(), a[i].at, 0, 0, d7))
                continue;
            GetThreadContext(GetCurrentThread(), &c);
            printf("%s, Dr7 %d: reads back the same %d, as 0 %d, Dr7 %#llx\n", a[i].name, (int)d7, c.Dr0 == a[i].at,
                   c.Dr0 == 0, (unsigned long long)c.Dr7);
        }
}

static void execute(void) {
    start();
    set((ULONG_PTR)target, 0, 1);
    get("set", GetCurrentThread());
    target();
    result("one call");
    get("afterwards", GetCurrentThread());
    target();
    result("a second call");
    set((ULONG_PTR)target, 0, 2);
    target();
    result("enabled with G alone");
    set((ULONG_PTR)target, 0, 0x301);
    target();
    result("with LE and GE");
    get("with LE and GE", GetCurrentThread());
    set((ULONG_PTR)target, (ULONG_PTR)target, 1 | 4);
    target();
    result("two slots at one instruction");
    set((ULONG_PTR)target, (ULONG_PTR)target, 1);
    target();
    result("the same, one enabled");
    set((ULONG_PTR)target, 0, enabled(0, EXECUTE, 3));
    target();
    result("execute with a length of 4");
    set((ULONG_PTR)target + 1, 0, 1);
    target();
    result("at the second instruction");
}

static void rf_cleared(void) {
    start();
    action = CLEAR_RF;
    set((ULONG_PTR)target, 0, 1);
    target();
    result("the handler clears RF");
}

static void handler_writes(void) {
    static const char *const what[] = {"as it is", "clears Dr7", "clears Dr7 and the flag", "sets with the flag",
                                       "sets without the flag"};
    start();
    for (int i = AS_IT_IS; i <= SET_WITHOUT_FLAG; i++) {
        for (int first = 0; first < 2; first++) {
            set(first ? (ULONG_PTR)target : 0, 0, first);
            printf("a handler that goes on %s, %s:\n", what[i], first ? "of a hit" : "of ud2 with none set");
            action = i;
            if (first)
                target();
            else
                __asm__ volatile("ud2" : : : "memory");
            action = AS_IT_IS;
            result("  exceptions");
            get("  afterwards", GetCurrentThread());
            target();
            other();
            result("  both functions again");
        }
    }
    set((ULONG_PTR)target, 0, 1);
    action = CLEAR_DR6;
    target();
    get("a handler that clears Dr6", GetCurrentThread());
}

// RaiseException with registers in use, and the two ways to load a context.
static void contexts(void) {
    continue_t go = (continue_t)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtContinue");
    restore_t restore = (restore_t)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlRestoreContext");
    start();
    set(0, (ULONG_PTR)other, 4);
    RaiseException(0xE0000001, 0, 0, NULL);
    result("RaiseException with Dr1 set");
    __asm__ volatile("ud2" : : : "memory");
    result("ud2 with Dr1 set");
    for (int i = 0; i < 2; i++) {
        volatile int again = 0;
        CONTEXT c;
        set(0, 0, 0);
        if (i && !restore) {
            printf("no RtlRestoreContext\n");
            break;
        }
        memset(&c, 0, sizeof c);
        c.ContextFlags = CONTEXT_FULL;
        RtlCaptureContext(&c);
        if (!again) {
            again = 1;
            printf("RtlCaptureContext: flags %#lx\n", c.ContextFlags);
            c.ContextFlags |= CONTEXT_DEBUG_REGISTERS;
            c.Dr0 = (ULONG_PTR)target;
            c.Dr1 = c.Dr2 = c.Dr3 = c.Dr6 = 0;
            c.Dr7 = 1;
            if (i)
                restore(&c, NULL);
            else
                go(&c, FALSE);
        }
        get(i ? "after RtlRestoreContext" : "after NtContinue", GetCurrentThread());
        target();
        result("  a call");
    }
}

static void data(void) {
    start();
    volatile BYTE *at = (volatile BYTE *)buffer;
    set((ULONG_PTR)at, 0, enabled(0, WRITE, 3));
    *(volatile DWORD *)at = 1;
    result("a write");
    *(volatile DWORD *)at = 1;
    result("the same value written");
    (void)*(volatile DWORD *)at;
    result("a read of a write breakpoint");
    set((ULONG_PTR)at, 0, enabled(0, ACCESS, 3));
    (void)*(volatile DWORD *)at;
    result("a read");
    set((ULONG_PTR)at, (ULONG_PTR)at, enabled(0, WRITE, 3) | enabled(1, ACCESS, 0));
    *(volatile DWORD *)at = 1;
    result("two slots at one write");
    set((ULONG_PTR)(at + 1), 0, enabled(0, WRITE, 3));
    get("an unaligned address", GetCurrentThread());
    at[0] = 1;
    result("a write below it");
    at[4] = 1;
    result("a write above its dword");
    set((ULONG_PTR)at, 0, enabled(0, WRITE, 2));
    at[7] = 1;
    result("a length of 8, its last byte");
    set((ULONG_PTR)at, 0, enabled(0, IO, 3));
    *(volatile DWORD *)at = 1;
    result("the I/O type");
    get("the I/O type", GetCurrentThread());
    set((ULONG_PTR)at, (ULONG_PTR)target, enabled(0, WRITE, 3) | 4);
    *(volatile DWORD *)at = 1;
    target();
    get("a write and a call", GetCurrentThread());
    result("a write and a call");
}

static void system_call(void) {
    HANDLE r, w;
    DWORD n = 0;
    start();
    CreatePipe(&r, &w, NULL, 0);
    WriteFile(w, "12345678", 8, &n, NULL);
    set((ULONG_PTR)buffer, 0, enabled(0, ACCESS, 3));
    int ok = ReadFile(r, (void *)buffer, 8, &n, NULL);
    result("ReadFile into the buffer");
    printf("ReadFile %d, %lu bytes\n", ok, n);
    ok = WriteFile(w, (void *)buffer, 8, &n, NULL);
    result("WriteFile from the buffer");
    FILETIME *when = (FILETIME *)buffer;
    GetSystemTimeAsFileTime(when);
    result("GetSystemTimeAsFileTime into it");
    QueryPerformanceCounter((LARGE_INTEGER *)buffer);
    result("QueryPerformanceCounter into it");
    VirtualProtect((void *)buffer, 8, PAGE_READWRITE, (DWORD *)buffer);
    result("VirtualProtect's old protection into it");
    get("afterwards", GetCurrentThread());
}

static void stepping(void) {
    start();
    STEP("nop");
    result("a step with no registers in use");
    get("afterwards", GetCurrentThread());
    set((ULONG_PTR)other, 0, 1);
    STEP("nop");
    result("a step with a breakpoint elsewhere");
    get("afterwards", GetCurrentThread());
    set((ULONG_PTR)buffer, 0, enabled(0, WRITE, 3));
    STEP("movl $1, (%0)");
    result("a step over a write that hits");
    get("afterwards", GetCurrentThread());
    set((ULONG_PTR)target, 0, 1);
    target();
    STEP("nop");
    result("a hit, then a step");
    get("afterwards", GetCurrentThread());
}

static DWORD WINAPI idle(void *arg) {
    while (!*(volatile LONG *)arg) {
        target();
        Sleep(5);
    }
    return 0;
}
static DWORD WINAPI call_once(void *arg) {
    (void)arg;
    get("the new thread", GetCurrentThread());
    target();
    return 0;
}

static void threads(void) {
    volatile LONG stop = 0;
    start();
    HANDLE t = CreateThread(NULL, 0, idle, (void *)&stop, 0, NULL);
    Sleep(100);
    get("a running thread", t);
    action = CLEAR;
    set6(t, (ULONG_PTR)target, 0, 0, 1);
    Sleep(200);
    printf("set on a running thread: exceptions %ld\n", hits);
    get("afterwards", t);
    hits = 0;
    SuspendThread(t);
    set6(t, (ULONG_PTR)target, 0, 0xF, 1);
    get("set while suspended", t);
    ResumeThread(t);
    Sleep(200);
    printf("set on a suspended thread: exceptions %ld\n", hits);
    hits = 0;
    stop = 1;
    WaitForSingleObject(t, 5000);
    get("an ended thread", t);
    printf("set on an ended thread: %d\n", set6(t, (ULONG_PTR)target, 0, 0, 1));
    action = AS_IT_IS;
    hits = runs = 0;
    set((ULONG_PTR)other, 0, 1);
    t = CreateThread(NULL, 0, call_once, NULL, CREATE_SUSPENDED, NULL);
    get("a thread not started", t);
    ResumeThread(t);
    WaitForSingleObject(t, 5000);
    result("its creator has one set");
    t = CreateThread(NULL, 0, call_once, NULL, CREATE_SUSPENDED, NULL);
    set6(t, (ULONG_PTR)target, 0, 0, 1);
    get("a thread not started, set", t);
    ResumeThread(t);
    WaitForSingleObject(t, 5000);
    result("that one");
}

int main(int argc, char **argv) {
    static const struct cw_section sections[] = {
        {"values", values},     {"addresses", addresses}, {"execute", execute},          {"rf-cleared", rf_cleared},
        {"handler", handler_writes}, {"contexts", contexts}, {"data", data},             {"system-call", system_call},
        {"stepping", stepping}, {"threads", threads},
    };
    setvbuf(stdout, NULL, _IONBF, 0);
    cw_run(sections, sizeof sections / sizeof *sections, argc > 1 ? argv[1] : NULL);
    return 0;
}
