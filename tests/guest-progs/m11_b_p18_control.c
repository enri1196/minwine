// level: crt
// link: ntdll
//
// M11, D1326, self-checking (D49, oracle = no): what a debugger does to its
// debuggee, a copy of this program: breakpoints it sets, registers it changes,
// single steps, memory it reads, writes, allocates, protects and asks about,
// threads it makes, suspends and ends, and the end it gives the process. And
// what the debuggee sees of its debugger (ProcessDebugPort, ProcessDebugFlags,
// ProcessDebugObjectHandle), and whose debuggees its own children are. The
// calls do what Learn says; the debuggee's three classes are as published
// descriptions have them.
#include "m11_b_p18.h"
#include <psapi.h>

NTSTATUS NTAPI NtSetInformationThread(HANDLE, THREADINFOCLASS, PVOID, ULONG);
NTSTATUS NTAPI NtWaitForDebugEvent(HANDLE, BOOLEAN, PLARGE_INTEGER, PVOID);
HANDLE NTAPI DbgUiGetThreadDebugObject(void);

#ifdef _WIN64
#define SP(c) ((c).Rsp)
#define RESULT(c) ((c).Rax)
#else
#define SP(c) ((c).Esp)
#define RESULT(c) ((c).Eax)
#endif

/// Where the debugger stops the debuggee, changes `x` and steps.
__attribute__((noinline)) int spot(volatile int x) {
    __asm__ volatile("" ::: "memory");
    return x + 1;
}

static volatile int word_ = 0x11223344;
static DWORD WINAPI remote(void *p) { return (DWORD)(ULONG_PTR)p + 1; }
static DWORD WINAPI sleeper(void *p) {
    Sleep(INFINITE);
    return 0;
}

static int in_debuggee(void) {
    int good = 0;
    ULONG_PTR port = 0;
    HANDLE object = NULL;
    ULONG flags = 9;
    HANDLE me = GetCurrentProcess();
    good += NtQueryInformationProcess(me, 7, &port, sizeof port, NULL) == 0 && port == (ULONG_PTR)-1;
    good += NtQueryInformationProcess(me, 31, &flags, sizeof flags, NULL) == 0 && flags == 0;
    good += NtQueryInformationProcess(me, 30, &object, sizeof object, NULL) == 0 && object != NULL;
    CloseHandle(object);
    return good;
}

static DWORD WINAPI hidden(void *p) {
    // ThreadHideFromDebugger: no event of this thread any more.
    NtSetInformationThread(GetCurrentThread(), 17, NULL, 0);
    OutputDebugStringA("unseen");
    return 0;
}

static int target(void) {
    int good = in_debuggee();
    int got = spot(4);
    HANDLE t = CreateThread(NULL, 0, hidden, NULL, 0, NULL);
    WaitForSingleObject(t, WAIT_MS);
    Sleep(word_ == 0x55 ? 0 : 1);
    HANDLE s = CreateThread(NULL, 0, sleeper, NULL, 0, NULL);
    DWORD code = 0;
    good += WaitForSingleObject(s, WAIT_MS) == WAIT_OBJECT_0 && GetExitCodeThread(s, &code) && code == 0x99;
    char text[16];
    snprintf(text, sizeof text, "%d %d", good, got);
    OutputDebugStringA(text);
    Sleep(WAIT_MS);
    return 1;
}

static char *image_;

static void *there(const void *here) { return image_ + ((char *)here - (char *)GetModuleHandleA(NULL)); }

static BYTE byte_at(void *at) {
    BYTE b = 0;
    if (!ReadProcessMemory(child_.hProcess, at, &b, 1, NULL)) printf("read %p: %lu\n", at, GetLastError());
    return b;
}

static void memory(void) {
    HANDLE p = child_.hProcess;
    int v = 0;
    SIZE_T n = 0;
    check("read", ReadProcessMemory(p, there((void *)&word_), &v, 4, &n) && n == 4 && v == 0x11223344);
    v = 0x55;
    check("write", WriteProcessMemory(p, there((void *)&word_), &v, 4, &n) && n == 4);
    v = 0;
    check("written", ReadProcessMemory(p, there((void *)&word_), &v, 4, NULL) && v == 0x55 && word_ == 0x11223344);
    SetLastError(0);
    check("read-nothing", !ReadProcessMemory(p, (void *)0x1000, &v, 4, &n) && GetLastError() == ERROR_PARTIAL_COPY && !n);
    SetLastError(0);
    check("write-nothing", !WriteProcessMemory(p, (void *)0x1000, &v, 4, &n) && GetLastError() == ERROR_NOACCESS);

    MEMORY_BASIC_INFORMATION m;
    is("query", VirtualQueryEx(p, image_, &m, sizeof m), sizeof m);
    check("query-image", m.BaseAddress == image_ && m.Type == MEM_IMAGE && m.State == MEM_COMMIT);
    char name[MAX_PATH] = {0};
    check("mapped-name", GetMappedFileNameA(p, image_, name, sizeof name) && strstr(name, "_control.exe"));

    // More than one request's worth.
    const SIZE_T big = 0x23456;
    char *at = VirtualAllocEx(p, NULL, big, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    check("alloc", at != NULL);
    // A read that runs out of the region may give what lies before (D1417).
    char *out = malloc(big), *in = calloc(1, 0x100000);
    for (SIZE_T i = 0; i < big; i++) out[i] = (char)(i * 7 >> 3);
    check("write-big", WriteProcessMemory(p, at, out, big, &n) && n == big);
    check("read-big", ReadProcessMemory(p, at, in, big, &n) && n == big && !memcmp(in, out, big));
    check("read-past", !ReadProcessMemory(p, at, in, 0x100000, &n) && GetLastError() == ERROR_PARTIAL_COPY);
    DWORD old = 0;
    check("protect", VirtualProtectEx(p, at, 0x1000, PAGE_READONLY, &old) && old == PAGE_READWRITE);
    is("query-private", VirtualQueryEx(p, at, &m, sizeof m), sizeof m);
    check("protected", m.Protect == PAGE_READONLY && m.RegionSize == 0x1000 && m.Type == MEM_PRIVATE);
    SetLastError(0);
    check("write-read-only", !WriteProcessMemory(p, at, out, 4, NULL) && GetLastError() == ERROR_NOACCESS);
    check("free", VirtualFreeEx(p, at, 0, MEM_RELEASE));
    is("query-free", VirtualQueryEx(p, at, &m, sizeof m), sizeof m);
    check("freed", m.State == MEM_FREE);
    free(in);
    free(out);
}

/// The debuggee stops at `spot`, whose argument becomes 40.
static BOOL breakpoint(DEBUG_EVENT *e) {
    void *at = there((void *)spot);
    BYTE was = byte_at(at), int3 = 0xCC;
    check("set-breakpoint", WriteProcessMemory(child_.hProcess, at, &int3, 1, NULL) && byte_at(at) == 0xCC);
    check("flush", FlushInstructionCache(child_.hProcess, at, 1));
    MEMORY_BASIC_INFORMATION m = {0};
    VirtualQueryEx(child_.hProcess, at, &m, sizeof m);
    check("still-code", m.Protect == PAGE_EXECUTE_READ);
    go_on(e, DBG_CONTINUE);
    if (!until(e, EXCEPTION_DEBUG_EVENT)) return FALSE;
    check("breakpoint", exception_is(e, STATUS_BREAKPOINT, 1));
    check("breakpoint-address", e->u.Exception.ExceptionRecord.ExceptionAddress == at);
    WriteProcessMemory(child_.hProcess, at, &was, 1, NULL);

    HANDLE thread = child_.hThread;
    CONTEXT c = {.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER};
    check("context", GetThreadContext(thread, &c));
    is("context-pc", PC(c), (ULONG_PTR)at + 1);
    ULONG_PTR back = 0;
    check("stack", ReadProcessMemory(child_.hProcess, (void *)SP(c), &back, sizeof back, NULL));
    PC(c)--;
#ifdef _WIN64
    is("argument", (DWORD)c.Rcx, 4);
    c.Rcx = 40;
#else
    int x = 0;
    ReadProcessMemory(child_.hProcess, (void *)(c.Esp + 4), &x, 4, NULL);
    is("argument", x, 4);
    x = 40;
    WriteProcessMemory(child_.hProcess, (void *)(c.Esp + 4), &x, 4, NULL);
#endif
    c.EFlags |= 0x100;
    check("set-context", SetThreadContext(thread, &c));

    // Step until it is back at its caller, with the result.
    int steps = 0;
    for (; steps < 100; steps++) {
        go_on(e, DBG_CONTINUE);
        if (!next(e) || e->dwDebugEventCode != EXCEPTION_DEBUG_EVENT) return FALSE;
        if (e->u.Exception.ExceptionRecord.ExceptionCode != STATUS_SINGLE_STEP) break;
        if (steps == 0) check("step-address", (ULONG_PTR)e->u.Exception.ExceptionRecord.ExceptionAddress > (ULONG_PTR)at);
        c.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
        GetThreadContext(thread, &c);
        if (PC(c) == back) break;
        c.EFlags |= 0x100;
        SetThreadContext(thread, &c);
    }
    check("steps", exception_is(e, STATUS_SINGLE_STEP, 1) && steps > 1 && steps < 100);
    is("result", (DWORD)RESULT(c), 41);
    return TRUE;
}

static void threads(DEBUG_EVENT *e) {
    // A thread the debugger makes; its handle and id are of the debuggee.
    DWORD tid = 0, code = 0;
    HANDLE t = CreateRemoteThread(child_.hProcess, NULL, 0, there((void *)remote), (void *)0x70, 0, &tid);
    check("remote-thread", t != NULL && GetThreadId(t) == tid && GetProcessIdOfThread(t) == child_.dwProcessId);
    is("remote-runs", WaitForSingleObject(t, 0), WAIT_TIMEOUT);
    go_on(e, DBG_CONTINUE);
    BOOL made = FALSE, ended = FALSE;
    DWORD others = 0;
    while (next(e) && e->dwDebugEventCode != EXIT_PROCESS_DEBUG_EVENT) {
        if (e->dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) {
            if (e->dwThreadId == tid) made = e->u.CreateThread.lpStartAddress == there((void *)remote);
            else if (e->u.CreateThread.lpStartAddress == there((void *)sleeper)) others = e->dwThreadId;
        } else if (e->dwDebugEventCode == EXIT_THREAD_DEBUG_EVENT) {
            if (e->dwThreadId == tid) ended = e->u.ExitThread.dwExitCode == 0x71;
        } else if (e->dwDebugEventCode == OUTPUT_DEBUG_STRING_EVENT) {
            char text[8] = {0};
            ReadProcessMemory(child_.hProcess, e->u.DebugString.lpDebugStringData, text, 7, NULL);
            if (strcmp(text, "4 41")) printf("debuggee: %s\n", text);
            is("debuggee", strcmp(text, "4 41"), 0);
            break;
        }
        if (others) {
            // Suspended and resumed, then ended by the debugger.
            HANDLE s = OpenThread(THREAD_ALL_ACCESS, FALSE, others);
            check("open-thread", s != NULL);
            is("suspend", SuspendThread(s), 0);
            is("suspend-again", SuspendThread(s), 1);
            // One more than was suspended, while an event holds the debuggee
            // (the debug probe of native run 52106714478, D1417).
            is("resume", ResumeThread(s), 3);
            is("resume-again", ResumeThread(s), 2);
            check("terminate-thread", TerminateThread(s, 0x99));
            go_on(e, DBG_CONTINUE);
            is("terminated", WaitForSingleObject(s, 200), WAIT_TIMEOUT); // its event is not continued
            check("its-end", next(e) && e->dwDebugEventCode == EXIT_THREAD_DEBUG_EVENT && e->dwThreadId == others &&
                                 e->u.ExitThread.dwExitCode == 0x99);
            go_on(e, DBG_CONTINUE);
            is("then-over", WaitForSingleObject(s, WAIT_MS), WAIT_OBJECT_0);
            check("its-code", GetExitCodeThread(s, &code) && code == 0x99);
            CloseHandle(s);
            others = 0;
            continue;
        }
        go_on(e, DBG_CONTINUE);
    }
    check("remote-made", made);
    check("remote-ended", ended);
    is("remote-over", WaitForSingleObject(t, WAIT_MS), WAIT_OBJECT_0);
    check("remote-code", GetExitCodeThread(t, &code) && code == 0x71);
    CloseHandle(t);
}

static void terminated(DEBUG_EVENT *e) {
    check("terminate", TerminateProcess(child_.hProcess, 0x4321));
    go_on(e, DBG_CONTINUE);
    if (!until(e, EXIT_PROCESS_DEBUG_EVENT)) return;
    is("terminate-event", e->u.ExitProcess.dwExitCode, 0x4321);
    go_on(e, DBG_CONTINUE);
    is("terminate-exit", finish(), 0x4321);
}

/// The parent starts a child, which is debugged only with DEBUG_PROCESS.
static int parent(void) {
    if (!start("child", 0)) return 1;
    return finish() == 6 ? 7 : 2;
}

static void children(DWORD flags, int want) {
    DEBUG_EVENT e;
    int made = 0, ended = 0, breaks = 0;
    if (!start("parent", flags)) {
        check("parent-start", FALSE);
        return;
    }
    while (ended < want && next(&e)) {
        if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) made++;
        if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) ended++;
        if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) breaks++;
        go_on(&e, DBG_CONTINUE);
    }
    is("children-made", made, want);
    is("children-breaks", breaks, want);
    is("parent-exit", finish(), 7);
}

static DWORD WINAPI faulter(void *p) {
    *(volatile int *)8 = 1;
    return 0;
}

/// Threads that fault, each time they are continued.
static int faults(void) {
    for (int i = 0; i < 4; i++) CloseHandle(CreateThread(NULL, 0, faulter, NULL, 0, NULL));
    Sleep(WAIT_MS);
    return 1;
}

/// A process ended while an exception of it is pending: its threads end, and
/// nothing comes after its own end.
static void end_at_exception(void) {
    DEBUG_EVENT e;
    check("faults", start("faults", DEBUG_ONLY_THIS_PROCESS) && to_breakpoint(&e));
    go_on(&e, DBG_CONTINUE);
    if (!until(&e, EXCEPTION_DEBUG_EVENT)) return;
    check("fault", exception_is(&e, STATUS_ACCESS_VIOLATION, 1));
    check("end-at-fault", TerminateProcess(child_.hProcess, 0x4322));
    go_on(&e, DBG_CONTINUE);
    check("fault-end", until(&e, EXIT_PROCESS_DEBUG_EVENT) && e.u.ExitProcess.dwExitCode == 0x4322);
    go_on(&e, DBG_CONTINUE);
    SetLastError(0);
    check("nothing-after", !WaitForDebugEvent(&e, 300) && GetLastError() == ERROR_SEM_TIMEOUT);
    is("fault-exit", finish(), 0x4322);
}

/// A wait whose answer could not be written takes no event. WoW64 looks at the
/// address behind the wait, but for NULL (native run 52106714478, D1417).
static void unwritable(void) {
    HANDLE debug = DbgUiGetThreadDebugObject();
    is("wait-null", (DWORD)NtWaitForDebugEvent(debug, FALSE, NULL, NULL), STATUS_ACCESS_VIOLATION);
    if (sizeof(void *) == 4) return;
    void *page = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READONLY);
    is("wait-read-only", (DWORD)NtWaitForDebugEvent(debug, FALSE, NULL, page), STATUS_ACCESS_VIOLATION);
    VirtualFree(page, 0, MEM_RELEASE);
    is("wait-freed", (DWORD)NtWaitForDebugEvent(debug, FALSE, NULL, page), STATUS_ACCESS_VIOLATION);
}

static int child(void) {
    return 6;
}

int main(int argc, char **argv) {
    const char *role = argc > 1 ? argv[1] : "";
    if (!strcmp(role, "target")) return target();
    if (!strcmp(role, "parent")) return parent();
    if (!strcmp(role, "child")) return child();
    if (!strcmp(role, "faults")) return faults();
    DEBUG_EVENT e;
    check("start", start("target", DEBUG_ONLY_THIS_PROCESS));
    unwritable();
    if (!until(&e, CREATE_PROCESS_DEBUG_EVENT)) return 1;
    image_ = e.u.CreateProcessInfo.lpBaseOfImage;
    CloseHandle(e.u.CreateProcessInfo.hFile);
    go_on(&e, DBG_CONTINUE);
    if (!until(&e, EXCEPTION_DEBUG_EVENT)) return 1;
    memory();
    if (breakpoint(&e)) {
        threads(&e);
        terminated(&e);
    }
    end_at_exception();
    children(DEBUG_PROCESS, 2);
    children(DEBUG_ONLY_THIS_PROCESS, 1);
    printf("failures: %d\n", failures);
    return failures != 0;
}
