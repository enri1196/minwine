// level: crt
// M11, D1656: the debug registers of a thread, and the hardware breakpoints they
// hold: on execution, writes and accesses; of the calling thread, of one that
// runs, is suspended or has not started; what a handler does with them, and what
// does not hit one; and of a program that is debugged. Checks itself: "ok" or
// "FAIL" per line, and exits with the number of failures. Lines marked "(rule)"
// are minwine's rules, not Windows' observed ones; m11_debug_register_probe.c
// asks Windows for them.
#include <windows.h>
#include <stdio.h>
#include <string.h>

#ifdef _WIN64
#define IP Rip
#define KERNEL 0xFFFF800000001000ull
#else
#define IP Eip
#define KERNEL 0x80001000u
#endif
#define RF 0x10000u
#define EXECUTE 0u
#define WRITE 1u
#define ACCESS 3u

typedef LONG(NTAPI *continue_t)(CONTEXT *, BOOLEAN);

static int failures;

static void check(const char *what, int good) {
    printf("%s: %s\n", what, good ? "ok" : "FAIL");
    failures += !good;
}

// What the handler does with the breakpoints before it goes on.
enum { KEEP, CLEAR_ALL, MOVE };

struct seen {
    volatile LONG hits;
    ULONG_PTR address, ip, dr[4], dr6, dr7;
    DWORD parameters, eflags;
};
static struct seen mine, theirs;
static volatile LONG action;
static DWORD main_thread;
static volatile LONG ran_first, ran_second, finish, rounds;
static volatile ULONGLONG watched[2];

__attribute__((noinline)) static void first(void) {
    __asm__ volatile("nop");
    ran_first++;
}
__attribute__((noinline)) static void second(void) {
    __asm__ volatile("nop; nop");
    ran_second++;
}
static void store4(volatile void *p, LONG v) { __asm__ volatile("movl %1, (%0)" : : "r"(p), "r"(v) : "memory"); }
static LONG load4(volatile void *p) {
    LONG v;
    __asm__ volatile("movl (%1), %0" : "=r"(v) : "r"(p) : "memory");
    return v;
}

static ULONG_PTR enabled(int slot, DWORD kind, DWORD length) {
    DWORD bits = length == 8 ? 2 : length - 1;
    return ((ULONG_PTR)1 << (slot * 2)) | ((ULONG_PTR)(kind | bits << 2) << (16 + slot * 4));
}

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    CONTEXT *c = e->ContextRecord;
    if (e->ExceptionRecord->ExceptionCode == EXCEPTION_ILLEGAL_INSTRUCTION) {
        // A handler of any exception may set them (rule).
        c->IP += 2;
        c->ContextFlags |= CONTEXT_DEBUG_REGISTERS;
        c->Dr1 = (ULONG_PTR)second;
        c->Dr7 = enabled(1, EXECUTE, 1);
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (e->ExceptionRecord->ExceptionCode != EXCEPTION_SINGLE_STEP)
        return EXCEPTION_CONTINUE_SEARCH;
    struct seen *s = GetCurrentThreadId() == main_thread ? &mine : &theirs;
    s->address = (ULONG_PTR)e->ExceptionRecord->ExceptionAddress;
    s->parameters = e->ExceptionRecord->NumberParameters;
    s->ip = c->IP;
    s->dr[0] = c->Dr0;
    s->dr[1] = c->Dr1;
    s->dr[2] = c->Dr2;
    s->dr[3] = c->Dr3;
    s->dr6 = c->Dr6;
    s->dr7 = c->Dr7;
    s->eflags = c->EFlags;
    InterlockedIncrement(&s->hits);
    if (action == CLEAR_ALL)
        c->Dr7 = 0;
    if (action == MOVE) {
        c->Dr0 = (ULONG_PTR)second;
        action = CLEAR_ALL;
    }
    return EXCEPTION_CONTINUE_EXECUTION;
}

static int set(HANDLE t, ULONG_PTR d0, ULONG_PTR d1, ULONG_PTR d2, ULONG_PTR d3, ULONG_PTR d7) {
    CONTEXT c;
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    c.Dr0 = d0;
    c.Dr1 = d1;
    c.Dr2 = d2;
    c.Dr3 = d3;
    c.Dr7 = d7;
    return SetThreadContext(t, &c);
}
static int reads(HANDLE t, ULONG_PTR d0, ULONG_PTR d1, ULONG_PTR d2, ULONG_PTR d3, ULONG_PTR d7) {
    CONTEXT c;
    memset(&c, 0xCC, sizeof c);
    c.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    return GetThreadContext(t, &c) && c.Dr0 == d0 && c.Dr1 == d1 && c.Dr2 == d2 && c.Dr3 == d3 && c.Dr7 == d7;
}
static LONG count(struct seen *s) { return InterlockedExchange(&s->hits, 0); }

static void own_thread(void) {
    HANDLE me = GetCurrentThread();
    ULONG_PTR one = enabled(0, EXECUTE, 1);
    action = KEEP;

    check("execute: set", set(me, (ULONG_PTR)first, 0, 0, 0, one));
    check("execute: reads back", reads(me, (ULONG_PTR)first, 0, 0, 0, one));
    first();
    check("execute: one hit", mine.hits == 1);
    check("execute: at the instruction", mine.address == (ULONG_PTR)first && mine.ip == (ULONG_PTR)first);
    check("execute: no parameters", mine.parameters == 0);
    check("execute: RF is set", (mine.eflags & RF) != 0);
    check("execute: the context has the registers", mine.dr[0] == (ULONG_PTR)first && (mine.dr7 & 0xFF) == 1);
    check("execute: Dr6 names slot 0", (mine.dr6 & 15) == 1);
    check("execute: the function ran", ran_first == 1);
    first();
    first();
    check("execute: left set, it hits each time", count(&mine) == 3 && ran_first == 3);
    second();
    check("execute: another function does not hit", count(&mine) == 0);

    // Slot 3 alone, as protected programs use it.
    check("slot 3: set", set(me, 0, 0, 0, (ULONG_PTR)second, 0x40));
    first();
    check("slot 3: the old one is gone", count(&mine) == 0);
    second();
    check("slot 3: hits", count(&mine) == 1 && (mine.dr6 & 15) == 8 && mine.dr[3] == (ULONG_PTR)second);

    check("two slots: set", set(me, (ULONG_PTR)first, 0, (ULONG_PTR)second, 0, one | enabled(2, EXECUTE, 1)));
    first();
    check("two slots: the first", count(&mine) == 1 && (mine.dr6 & 15) == 1);
    second();
    check("two slots: the second", count(&mine) == 1 && (mine.dr6 & 15) == 4);

    check("disabled: set", set(me, (ULONG_PTR)first, 0, 0, 0, 0));
    first();
    check("disabled: no hit", count(&mine) == 0);
    check("disabled: the address stays", reads(me, (ULONG_PTR)first, 0, 0, 0, 0));

    set(me, (ULONG_PTR)first, 0, 0, 0, one);
    action = CLEAR_ALL;
    first();
    first();
    check("a handler clears Dr7: one hit", count(&mine) == 1);
    check("a handler clears Dr7: reads 0", reads(me, (ULONG_PTR)first, 0, 0, 0, 0));

    set(me, (ULONG_PTR)first, 0, 0, 0, one);
    action = MOVE;
    first();
    second();
    second();
    check("a handler moves it: both hit once", count(&mine) == 2 && mine.ip == (ULONG_PTR)second);

    action = KEEP;
    __asm__ volatile("ud2" : : : "memory");
    second();
    check("set in the handler of another exception (rule)", count(&mine) == 1 && (mine.dr6 & 15) == 2);
    check("cleared", set(me, 0, 0, 0, 0, 0) && reads(me, 0, 0, 0, 0, 0));
    second();
    check("cleared: no hit", count(&mine) == 0);
}

static void data(void) {
    HANDLE me = GetCurrentThread();
    volatile BYTE *at = (volatile BYTE *)watched;
    action = KEEP;

    check("write: set", set(me, (ULONG_PTR)at, 0, 0, 0, enabled(0, WRITE, 4)));
    load4(at);
    check("write: a read does not hit", count(&mine) == 0);
    store4(at, 5);
    check("write: a write hits", count(&mine) == 1 && (mine.dr6 & 15) == 1);
    check("write: after the instruction", load4(at) == 5 && mine.ip != (ULONG_PTR)at);
    store4(at + 4, 6);
    check("write: the next dword does not hit", count(&mine) == 0);
    at[3] = 1;
    check("write: a byte of it hits", count(&mine) == 1);

    check("access: set", set(me, 0, (ULONG_PTR)(at + 8), 0, 0, enabled(1, ACCESS, 4)));
    load4(at + 8);
    check("access: a read hits", count(&mine) == 1 && (mine.dr6 & 15) == 2);
    store4(at + 8, 1);
    check("access: a write hits", count(&mine) == 1);

    check("one byte: set", set(me, 0, 0, (ULONG_PTR)(at + 5), 0, enabled(2, WRITE, 1)));
    at[4] = 1;
    at[6] = 1;
    check("one byte: its neighbours do not hit", count(&mine) == 0);
    at[5] = 1;
    check("one byte: hits", count(&mine) == 1 && (mine.dr6 & 15) == 4);

    // The processor ignores the address bits below the length.
    check("unaligned: set", set(me, (ULONG_PTR)(at + 2), 0, 0, 0, enabled(0, WRITE, 4)));
    check("unaligned: reads back", reads(me, (ULONG_PTR)(at + 2), 0, 0, 0, enabled(0, WRITE, 4)));
    at[0] = 1;
    check("unaligned: the whole dword hits", count(&mine) == 1);
    at[4] = 1;
    check("unaligned: no more than it", count(&mine) == 0);

    check("code and data: set",
          set(me, (ULONG_PTR)at, (ULONG_PTR)first, 0, 0, enabled(0, WRITE, 4) | enabled(1, EXECUTE, 1)));
    first();
    check("code and data: the code", count(&mine) == 1 && (mine.dr6 & 15) == 2);
    store4(at, 1);
    check("code and data: the data", count(&mine) == 1 && (mine.dr6 & 15) == 1);
    set(me, 0, 0, 0, 0, 0);
}

// The kernel's own accesses are no hits.
static void system_call(void) {
    HANDLE r, w;
    DWORD n = 0;
    action = KEEP;
    if (!CreatePipe(&r, &w, NULL, 0) || !WriteFile(w, "12345678", 8, &n, NULL)) {
        check("system call: a pipe", 0);
        return;
    }
    watched[0] = 0;
    set(GetCurrentThread(), (ULONG_PTR)watched, 0, 0, 0, enabled(0, ACCESS, 4));
    int ok = ReadFile(r, (void *)watched, 8, &n, NULL);
    LONG hits = count(&mine);
    set(GetCurrentThread(), 0, 0, 0, 0, 0);
    check("system call: writes the watched buffer", ok && n == 8 && !memcmp((void *)watched, "12345678", 8));
    check("system call: no hit", hits == 0);
    CloseHandle(r);
    CloseHandle(w);
}

static DWORD WINAPI looper(void *arg) {
    (void)arg;
    while (!finish) {
        first();
        InterlockedIncrement(&rounds);
        Sleep(1);
    }
    return 0;
}
static DWORD WINAPI once(void *arg) {
    (void)arg;
    first();
    return 0;
}
static DWORD WINAPI its_own(void *arg) {
    *(int *)arg = reads(GetCurrentThread(), 0, 0, 0, 0, 0);
    first();
    return 0;
}
// Until the looper has been round `n` more times.
static void more(LONG n) {
    LONG until = rounds + n;
    for (int i = 0; rounds < until && i < 10000; i++)
        Sleep(1);
}
static int hit_within(struct seen *s) {
    for (int i = 0; !s->hits && i < 10000; i++)
        Sleep(1);
    return s->hits > 0;
}

static void other_threads(void) {
    ULONG_PTR one = enabled(0, EXECUTE, 1);
    DWORD id;
    action = KEEP;
    HANDLE t = CreateThread(NULL, 0, looper, NULL, 0, &id);
    more(2);
    SuspendThread(t);
    check("suspended thread: starts with none", reads(t, 0, 0, 0, 0, 0));
    check("suspended thread: set", set(t, (ULONG_PTR)first, 0, 0, 0, one));
    check("suspended thread: reads back", reads(t, (ULONG_PTR)first, 0, 0, 0, one));
    check("suspended thread: the others' are their own", reads(GetCurrentThread(), 0, 0, 0, 0, 0));
    first();
    check("suspended thread: no hit in another thread", count(&mine) == 0);
    ResumeThread(t);
    check("suspended thread: hits when it goes on", hit_within(&theirs) && theirs.ip == (ULONG_PTR)first);
    SuspendThread(t);
    check("suspended thread: cleared", set(t, 0, 0, 0, 0, 0));
    ResumeThread(t);
    more(2);
    count(&theirs);
    more(3);
    check("suspended thread: cleared, no hit", count(&theirs) == 0);

    check("running thread: set", set(t, 0, (ULONG_PTR)first, 0, 0, enabled(1, EXECUTE, 1)));
    check("running thread: hits", hit_within(&theirs) && (theirs.dr6 & 15) == 2);
    check("running thread: cleared", set(t, 0, 0, 0, 0, 0));
    more(2);
    count(&theirs);
    more(3);
    check("running thread: cleared, no hit", count(&theirs) == 0);
    finish = 1;
    check("the thread ends", WaitForSingleObject(t, 10000) == WAIT_OBJECT_0);
    CloseHandle(t);

    t = CreateThread(NULL, 0, once, NULL, CREATE_SUSPENDED, &id);
    check("thread not started: set", set(t, (ULONG_PTR)first, 0, 0, 0, one));
    check("thread not started: reads back", reads(t, (ULONG_PTR)first, 0, 0, 0, one));
    ResumeThread(t);
    check("thread not started: ends", WaitForSingleObject(t, 10000) == WAIT_OBJECT_0);
    check("thread not started: one hit", count(&theirs) == 1);
    CloseHandle(t);

    int none = 0;
    set(GetCurrentThread(), (ULONG_PTR)first, 0, 0, 0, one);
    t = CreateThread(NULL, 0, its_own, &none, 0, &id);
    WaitForSingleObject(t, 10000);
    set(GetCurrentThread(), 0, 0, 0, 0, 0);
    check("new thread: has none of its creator's", none && count(&theirs) == 0);
    CloseHandle(t);

    t = CreateThread(NULL, 0, once, NULL, CREATE_SUSPENDED, &id);
    HANDLE less = OpenThread(THREAD_QUERY_INFORMATION, FALSE, id);
    SetLastError(0);
    check("a handle without the right: refused",
          less && !set(less, (ULONG_PTR)first, 0, 0, 0, one) && GetLastError() == ERROR_ACCESS_DENIED);
    CloseHandle(less);
    ResumeThread(t);
    WaitForSingleObject(t, 10000);
    check("a handle without the right: no hit", count(&theirs) == 0);
    CloseHandle(t);
    SetLastError(0);
    check("no handle: refused", !set(NULL, 0, 0, 0, 0, 0) && GetLastError() == ERROR_INVALID_HANDLE);
}

static void others(void) {
    HANDLE me = GetCurrentThread();
    ULONG_PTR one = enabled(0, EXECUTE, 1);
    action = KEEP;
    check("a kernel address: set", set(me, KERNEL, 0, 0, 0, one));
    check("a kernel address: reads back", reads(me, KERNEL, 0, 0, 0, one));
    set(me, 0, 0, 0, 0, 0);

    continue_t go = (continue_t)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtContinue");
    volatile int again = 0;
    CONTEXT c;
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_FULL;
    RtlCaptureContext(&c);
    if (!again) {
        again = 1;
        c.ContextFlags |= CONTEXT_DEBUG_REGISTERS;
        c.Dr0 = (ULONG_PTR)first;
        c.Dr1 = c.Dr2 = c.Dr3 = c.Dr6 = 0;
        c.Dr7 = one;
        go(&c, FALSE);
    }
    first();
    check("NtContinue sets them (rule)", count(&mine) == 1);

    // One more instruction with the trap flag, while registers are in use.
    __asm__ volatile("pushf; orl $0x100, (%%" 
#ifdef _WIN64
                     "rsp"
#else
                     "esp"
#endif
                     "); popf; nop; nop"
                     : : : "memory", "cc");
    check("a trap-flag step: one exception", count(&mine) == 1);
    check("a trap-flag step: no slot's bit, BS (rule)", (mine.dr6 & 0x400F) == 0x4000);
    first();
    check("a trap-flag step: the breakpoint still hits", count(&mine) == 1);
    set(me, 0, 0, 0, 0, 0);
}

// A debugger sets one in the first thread of a program it starts, which is this
// one again and calls first() twice.
static void debugger(void) {
    char self[MAX_PATH], line[MAX_PATH + 16];
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DEBUG_EVENT e;
    ULONG_PTR at = 0;
    int was_set = 0, stops = 0, right = 1, ended = 0;
    DWORD code = ~0u;
    GetModuleFileNameA(NULL, self, sizeof self);
    snprintf(line, sizeof line, "\"%s\" child", self);
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, DEBUG_ONLY_THIS_PROCESS, NULL, NULL, &si, &pi)) {
        check("debugger: starts a program", 0);
        return;
    }
    while (!ended && WaitForDebugEvent(&e, 20000)) {
        DWORD answer = DBG_CONTINUE;
        switch (e.dwDebugEventCode) {
        case CREATE_PROCESS_DEBUG_EVENT:
            at = (ULONG_PTR)e.u.CreateProcessInfo.lpBaseOfImage + ((ULONG_PTR)first - (ULONG_PTR)GetModuleHandleA(NULL));
            CloseHandle(e.u.CreateProcessInfo.hFile);
            break;
        case LOAD_DLL_DEBUG_EVENT:
            CloseHandle(e.u.LoadDll.hFile);
            break;
        case EXCEPTION_DEBUG_EVENT:
            if (e.u.Exception.ExceptionRecord.ExceptionCode == EXCEPTION_BREAKPOINT) {
                was_set = set(pi.hThread, at, 0, 0, 0, enabled(0, EXECUTE, 1)) &&
                          reads(pi.hThread, at, 0, 0, 0, enabled(0, EXECUTE, 1));
            } else if (e.u.Exception.ExceptionRecord.ExceptionCode == EXCEPTION_SINGLE_STEP) {
                CONTEXT c = {.ContextFlags = CONTEXT_CONTROL | CONTEXT_DEBUG_REGISTERS};
                stops++;
                right &= (ULONG_PTR)e.u.Exception.ExceptionRecord.ExceptionAddress == at;
                right &= GetThreadContext(pi.hThread, &c) && c.IP == at && c.Dr0 == at && (c.Dr6 & 15) == 1;
                // The second time it goes, and the program runs on.
                if (stops == 2)
                    right &= set(pi.hThread, 0, 0, 0, 0, 0);
            } else {
                answer = DBG_EXCEPTION_NOT_HANDLED;
            }
            break;
        case EXIT_PROCESS_DEBUG_EVENT:
            code = e.u.ExitProcess.dwExitCode;
            ended = 1;
            break;
        }
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, answer);
    }
    check("debugger: sets one in the program", was_set);
    check("debugger: two stops at the function", stops == 2 && right);
    check("debugger: the program runs on without it", ended && code == 3);
    if (!ended)
        TerminateProcess(pi.hProcess, 1);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) {
        first();
        first();
        first();
        return ran_first;
    }
    setvbuf(stdout, NULL, _IONBF, 0);
    main_thread = GetCurrentThreadId();
    HANDLE me = GetCurrentThread();
    check("a thread starts with none", reads(me, 0, 0, 0, 0, 0));
    SetLastError(0);
    if (!set(me, (ULONG_PTR)first, 0, 0, 0, enabled(0, EXECUTE, 1)) && GetLastError() == ERROR_NOT_SUPPORTED) {
        // A Linux host whose perf_event_paranoid is 3 or more (D1656).
        check("refused as a whole", reads(me, 0, 0, 0, 0, 0));
        first();
        check("refused: no exception", ran_first == 1);
        printf("SKIPPED: this host refuses hardware breakpoints\n");
        return failures;
    }
    set(me, 0, 0, 0, 0, 0);
    void *h = AddVectoredExceptionHandler(1, handler);
    own_thread();
    data();
    system_call();
    other_threads();
    others();
    RemoveVectoredExceptionHandler(h);
    debugger();
    printf("failures: %d\n", failures);
    return failures;
}
