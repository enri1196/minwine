// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D792): GetThreadContext and SetThreadContext on a thread created
// suspended that has not started, the pattern God of War Ragnarok's job
// threads use: create suspended, read the context, move RSP down, place
// data in the gap, set RDI, resume; the thread finds RDI and the data
// where they were put, and runs on the stack below the new RSP.
//
//   check initial rip      RIP is ntdll's RtlUserThreadStart
//   check initial rcx/rdx  RCX is the start routine, RDX its parameter
//   check set              SetThreadContext with CONTEXT_CONTROL |
//                          CONTEXT_INTEGER succeeds
//   check read back        GetThreadContext gives back the new RSP and RDI
//   check thread rdi       the start routine sees the RDI that was set
//   check thread data      the 64 bytes placed at the new RSP are intact
//   check thread stack     the start routine's RSP lies below the new RSP,
//                          within a page of it
//   check no wow64 context Wow64GetThreadContext and Wow64SetThreadContext
//                          fail with ERROR_INVALID_PARAMETER (inferred)
//   check no get access    a handle without THREAD_GET_CONTEXT is refused
//                          with ERROR_ACCESS_DENIED
//
// "observe" lines print what D792 infers and a native run would settle:
// the initial RSP modulo 16, how far below the TEB's StackBase it lies,
// and the ContextFlags GetThreadContext leaves.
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

static volatile DWORD64 seen_rdi, seen_rsp, seen_param;
// Static, so entry's frame stays under a page (no __chkstk).
static CONTEXT c, back, w, after;
static volatile int data_ok;

// The start routine: RDI and RSP as it is entered (RDI is nonvolatile, so
// RtlUserThreadStart and anything between keep the value that was set).
extern DWORD WINAPI start_stub(LPVOID);
DWORD WINAPI start_body(LPVOID p);
__asm__(".text\n"
        ".globl start_stub\n"
        "start_stub:\n"
        "    mov %rdi, seen_rdi(%rip)\n"
        "    mov %rsp, seen_rsp(%rip)\n"
        "    jmp start_body\n");

DWORD WINAPI start_body(LPVOID p) {
    seen_param = (DWORD64)p;
    const unsigned char *d = (const unsigned char *)seen_rdi;
    int ok = d != 0;
    for (int i = 0; ok && i < 64; i++)
        ok = d[i] == (unsigned char)(0xA0 + i);
    data_ok = ok;
    return 7;
}

void entry(void) {
    HANDLE t = CreateThread(0, 0, start_stub, (LPVOID)0x1234, CREATE_SUSPENDED, 0);
    verify("create suspended", t != 0);
    if (!t)
        ExitProcess(1);

    for (unsigned i = 0; i < sizeof c; i++)
        ((char *)&c)[i] = 0;
    c.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
    BOOL got = GetThreadContext(t, &c);
    result("GetThreadContext", got);
    verify("  got", got);
    FARPROC rtl_start = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlUserThreadStart");
    verify("  initial rip", rtl_start && c.Rip == (DWORD64)rtl_start);
    verify("  initial rcx", c.Rcx == (DWORD64)start_stub);
    verify("  initial rdx", c.Rdx == 0x1234);
    show("observe initial-rsp-mod-16", c.Rsp & 15);
    show("observe flags-after-get", c.ContextFlags);
    typedef LONG(NTAPI * query_t)(HANDLE, ULONG, PVOID, ULONG, PULONG);
    struct {
        LONG exit_status;
        PVOID teb;
        DWORD64 client_id[2];
        DWORD64 affinity;
        LONG priority, base_priority;
    } basic = {0};
    query_t query = (query_t)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationThread");
    if (query && query(t, 0, &basic, sizeof basic, 0) == 0 && basic.teb) {
        DWORD64 stack_base = ((NT_TIB *)basic.teb)->StackBase ? (DWORD64)((NT_TIB *)basic.teb)->StackBase : 0;
        show("observe stack-base-minus-rsp", stack_base - c.Rsp);
    }

    // Move RSP down, put 64 bytes in the gap, point RDI at them.
    DWORD64 old_rsp = c.Rsp;
    DWORD64 new_rsp = (old_rsp - 0x200) & ~(DWORD64)15;
    unsigned char *d = (unsigned char *)new_rsp;
    for (int i = 0; i < 64; i++)
        d[i] = (unsigned char)(0xA0 + i);
    c.Rsp = new_rsp;
    c.Rdi = new_rsp;
    c.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
    BOOL set = SetThreadContext(t, &c);
    result("SetThreadContext", set);
    verify("  set", set);

    for (unsigned i = 0; i < sizeof back; i++)
        ((char *)&back)[i] = 0;
    back.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
    verify("  read back", GetThreadContext(t, &back) && back.Rsp == new_rsp && back.Rdi == new_rsp
                              && back.Rip == (DWORD64)rtl_start && back.Rcx == (DWORD64)start_stub);

    HANDLE weak = 0;
    DuplicateHandle(GetCurrentProcess(), t, GetCurrentProcess(), &weak, SYNCHRONIZE, FALSE, 0);
    w.ContextFlags = CONTEXT_CONTROL;
    SetLastError(0);
    verify("  no get access", weak && !GetThreadContext(weak, &w) && GetLastError() == ERROR_ACCESS_DENIED);
    if (weak)
        CloseHandle(weak);

    // Inferred (D1191): a 64-bit thread has no 32-bit registers.
    static WOW64_CONTEXT w32;
    w32.ContextFlags = WOW64_CONTEXT_CONTROL;
    SetLastError(0);
    verify("  no wow64 context", !Wow64GetThreadContext(t, &w32) && GetLastError() == ERROR_INVALID_PARAMETER);
    verify("  none to set", !Wow64SetThreadContext(t, &w32) && GetLastError() == ERROR_INVALID_PARAMETER);

    verify("resume", ResumeThread(t) == 1);
    verify("wait", WaitForSingleObject(t, 10000) == WAIT_OBJECT_0);
    DWORD code = 0;
    GetExitCodeThread(t, &code);
    verify("  exit code", code == 7);
    verify("  thread param", seen_param == 0x1234);
    verify("  thread rdi", seen_rdi == new_rsp);
    verify("  thread data", data_ok);
    verify("  thread stack", seen_rsp < new_rsp && seen_rsp > new_rsp - 0x1000);

    after.ContextFlags = CONTEXT_CONTROL;
    SetLastError(0);
    BOOL late = GetThreadContext(t, &after);
    out("observe get-after-exit ");
    out(late ? "yes" : "no");
    out(" err=");
    dec(GetLastError());
    out("\n");
    CloseHandle(t);
    ExitProcess(failures);
}
