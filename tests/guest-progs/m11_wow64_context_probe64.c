// level: crt
//
// Observation only: Wow64GetThreadContext, Wow64SetThreadContext and
// GetThreadContext of 64-bit code on a 64-bit thread and on the threads of a
// 32-bit process (D1191). Needs m11_wow64_context_probe.exe beside it, which it
// starts suspended and then lets run. Then what D1190, D1218 and D1219 infer
// of any thread, each section in a child of its own:
//
//   call         a 64-bit thread in a system call: which set registers arrive,
//                with the same RIP and with another (the 32-bit answers are
//                D1251's)
//   direct       NtGetContextThread and NtSetContextThread with a CONTEXT that
//                is not aligned, and on a thread that has ended
//   and those of m11_context_wait.h. No addresses.
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <tlhelp32.h>
#include "m11_context_wait.h"

#define ALL32 (WOW64_CONTEXT_FULL | WOW64_CONTEXT_FLOATING_POINT | WOW64_CONTEXT_EXTENDED_REGISTERS | WOW64_CONTEXT_SEGMENTS)

static DWORD WINAPI idle(void *arg) {
    (void)arg;
    Sleep(INFINITE);
    return 0;
}

static void both(const char *what, HANDLE t) {
    WOW64_CONTEXT w = {.ContextFlags = ALL32};
    SetLastError(0);
    int ok = Wow64GetThreadContext(t, &w);
    printf("%s: Wow64GetThreadContext %d error %lu flags %#lx cs %#lx ss %#lx fs %#lx eflags %#lx eip!=0 %d esp!=0 %d\n", what, ok,
           GetLastError(), w.ContextFlags, w.SegCs, w.SegSs, w.SegFs, w.EFlags, w.Eip != 0, w.Esp != 0);
    printf("  ebp %s ecx!=0 %d edx!=0 %d esi!=0 %d edi!=0 %d cw %#lx mxcsr %#lx\n", w.Ebp ? "not 0" : "0", w.Ecx != 0, w.Edx != 0, w.Esi != 0,
           w.Edi != 0, w.FloatSave.ControlWord, *(DWORD *)&w.ExtendedRegisters[24]);
    CONTEXT c = {.ContextFlags = CONTEXT_FULL | CONTEXT_SEGMENTS};
    SetLastError(0);
    ok = GetThreadContext(t, &c);
    printf("  GetThreadContext %d error %lu cs %#x rip above 4 GB %d, rip is eip %d\n", ok, GetLastError(), c.SegCs, c.Rip >> 32 != 0,
           (DWORD)c.Rip == w.Eip);
    SetLastError(0);
    ok = Wow64SetThreadContext(t, &w);
    printf("  Wow64SetThreadContext %d error %lu\n", ok, GetLastError());
}

// ------------------------------------------------------------ a thread in a call

// One call of NtWaitForSingleObject with marked registers; what comes back.
struct {
    ULONG64 r[16];         // 0: rax rcx rdx rbx rsp rbp rsi rdi r8 to r15
    BYTE xmm0[16], xmm6[16]; // 128, 144
    DWORD mxcsr;           // 160
    WORD cw, pad;          // 164
    volatile LONG landed;  // 168
} got;
_Static_assert(offsetof(__typeof__(got), landed) == 168, "the assembly's offsets");
ULONG64 wait_at;
LARGE_INTEGER timeout = {.QuadPart = -3000000};
HANDLE event;
DWORD marks[4] = {0x0A0A0A0A, 0x0B0B0B0B, 0x0C0C0C0C, 0x0D0D0D0D};

#define STORE                                                                                                          \
    "movq %rax, got(%rip)\n movq %rcx, got+8(%rip)\n movq %rdx, got+16(%rip)\n movq %rbx, got+24(%rip)\n"               \
    "movq %rsp, got+32(%rip)\n movq %rbp, got+40(%rip)\n movq %rsi, got+48(%rip)\n movq %rdi, got+56(%rip)\n"            \
    "movq %r8, got+64(%rip)\n movq %r9, got+72(%rip)\n movq %r10, got+80(%rip)\n movq %r11, got+88(%rip)\n"             \
    "movq %r12, got+96(%rip)\n movq %r13, got+104(%rip)\n movq %r14, got+112(%rip)\n movq %r15, got+120(%rip)\n"        \
    "movups %xmm0, got+128(%rip)\n movups %xmm6, got+144(%rip)\n stmxcsr got+160(%rip)\n fnstcw got+164(%rip)\n"

void marked_wait(void);
void landing(void);
__asm__(".text\n"
        ".globl marked_wait\n"
        "marked_wait:\n"
        "    pushq %rbx\n pushq %rsi\n pushq %rdi\n pushq %rbp\n pushq %r12\n pushq %r13\n pushq %r14\n pushq %r15\n"
        "    subq $56, %rsp\n"
        "    movups %xmm6, 32(%rsp)\n"
        "    movups marks(%rip), %xmm0\n movups marks(%rip), %xmm6\n"
        "    movq $0x22222222, %rbx\n movq $0x33333333, %rsi\n movq $0x44444444, %rdi\n movq $0x55555555, %rbp\n"
        "    movq $0x12121212, %r12\n movq $0x13131313, %r13\n movq $0x14141414, %r14\n movq $0x15151515, %r15\n"
        "    movq event(%rip), %rcx\n xorl %edx, %edx\n leaq timeout(%rip), %r8\n xorl %r9d, %r9d\n"
        "    call *wait_at(%rip)\n" STORE "    movups 32(%rsp), %xmm6\n"
        "    addq $56, %rsp\n"
        "    popq %r15\n popq %r14\n popq %r13\n popq %r12\n popq %rbp\n popq %rdi\n popq %rsi\n popq %rbx\n"
        "    ret\n"
        ".globl landing\n"
        "landing:\n" STORE "    lock incl got+168(%rip)\n"
        "    andq $-16, %rsp\n subq $32, %rsp\n"
        "    movl $9, %ecx\n"
        "    call ExitThread\n");

static DWORD WINAPI in_call(void *arg) {
    (void)arg;
    marked_wait();
    return 0;
}

// The value a set gives register `n`, in the order of `got.r`.
static ULONG64 given(int n) {
    return 0x0101010101010101ull * (0xA0 + n);
}

static void call(void) {
    static const char *const reg[] = {"rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi",
                                      "r8",  "r9",  "r10", "r11", "r12", "r13", "r14", "r15"};
    static const char *const names[] = {"read and written back", "other registers, same rip", "another rip", "another rip, signalled",
                                        "another rip, control only"};
    wait_at = (ULONG64)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtWaitForSingleObject");
    event = CreateEventA(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 5; i++) {
        memset((void *)&got, 0, sizeof got);
        ResetEvent(event);
        HANDLE t = CreateThread(NULL, 0, in_call, NULL, 0, NULL);
        Sleep(100);
        CONTEXT c = {.ContextFlags = CONTEXT_FULL};
        SuspendThread(t);
        int ok = GetThreadContext(t, &c);
        ULONG64 *of[] = {&c.Rax, &c.Rcx, &c.Rdx, &c.Rbx, &c.Rsp, &c.Rbp, &c.Rsi, &c.Rdi,
                         &c.R8,  &c.R9,  &c.R10, &c.R11, &c.R12, &c.R13, &c.R14, &c.R15};
        if (i == 0) {
            printf("get %d: rip-stub %lld, rax %#llx rbx %#llx rsi %#llx rdi %#llx rbp %#llx r12 %#llx r15 %#llx\n", ok,
                   (LONG64)(c.Rip - wait_at), c.Rax, c.Rbx, c.Rsi, c.Rdi, c.Rbp, c.R12, c.R15);
            printf("  not 0: rcx %d rdx %d r8 %d r9 %d r10 %d r11 %d, cw %#x mxcsr %#lx xmm0 %#llx xmm6 %#llx\n", c.Rcx != 0,
                   c.Rdx != 0, c.R8 != 0, c.R9 != 0, c.R10 != 0, c.R11 != 0, c.FltSave.ControlWord, c.MxCsr, c.Xmm0.Low, c.Xmm6.Low);
        } else {
            for (int n = 0; n < 16; n++)
                if (n != 4)
                    *of[n] = given(n);
            c.Xmm0.Low = c.Xmm6.Low = 0x9999999999999999ull;
            c.MxCsr = c.FltSave.MxCsr = 0x9F80;
            c.FltSave.ControlWord = 0x37F;
        }
        if (i >= 2) {
            c.Rip = (ULONG64)landing;
            c.Rsp = ((c.Rsp - 256) & ~15ull) - 8;
        }
        if (i == 4)
            c.ContextFlags = CONTEXT_CONTROL;
        ULONG64 rsp = c.Rsp;
        ok = SetThreadContext(t, &c);
        if (i == 3)
            SetEvent(event);
        ResumeThread(t);
        DWORD code = 0;
        WaitForSingleObject(t, 5000);
        GetExitCodeThread(t, &code);
        printf("%s: set %d, exit code %lu, landed %ld, rax %#llx\n  taken:", names[i], ok, code, got.landed, got.r[0]);
        for (int n = 0; n < 16; n++)
            if (n != 4 && got.r[n] == given(n))
                printf(" %s", reg[n]);
        printf("%s\n  as before:%s%s%s%s%s%s%s%s\n", got.r[4] == rsp ? " rsp" : "", got.r[3] == 0x22222222 ? " rbx" : "",
               got.r[5] == 0x55555555 ? " rbp" : "", got.r[6] == 0x33333333 ? " rsi" : "", got.r[7] == 0x44444444 ? " rdi" : "",
               got.r[12] == 0x12121212 ? " r12" : "", got.r[13] == 0x13131313 ? " r13" : "", got.r[14] == 0x14141414 ? " r14" : "",
               got.r[15] == 0x15151515 ? " r15" : "");
        printf("  xmm0 %#lx xmm6 %#lx mxcsr %#lx cw %#x\n", *(DWORD *)got.xmm0, *(DWORD *)got.xmm6, got.mxcsr, got.cw);
        CloseHandle(t);
    }
}

typedef LONG(NTAPI *context_t)(HANDLE, CONTEXT *);

static void direct(void) {
    HMODULE m = GetModuleHandleA("ntdll.dll");
    context_t get = (context_t)(void *)GetProcAddress(m, "NtGetContextThread");
    context_t set = (context_t)(void *)GetProcAddress(m, "NtSetContextThread");
    HANDLE t = CreateThread(NULL, 0, idle, NULL, CREATE_SUSPENDED, NULL);
    static BYTE raw[sizeof(CONTEXT) + 32];
    static const int off[] = {0, 1, 4, 8};
    for (int i = 0; i < 4; i++) {
        BYTE *at = (BYTE *)(((ULONG_PTR)raw + 15) & ~(ULONG_PTR)15) + off[i];
        DWORD flags = CONTEXT_FULL;
        memcpy(at + offsetof(CONTEXT, ContextFlags), &flags, 4);
        LONG g = get(t, (CONTEXT *)at);
        printf("aligned+%d: get %#lx", off[i], g);
        printf(" set %#lx\n", g ? g : set(t, (CONTEXT *)at));
    }
    static CONTEXT c;
    c.ContextFlags = CONTEXT_FULL;
    get(t, &c);
    TerminateThread(t, 0);
    WaitForSingleObject(t, 5000);
    printf("ended: get %#lx", get(t, &c));
    printf(" set %#lx\n", set(t, &c));
}

static const struct cw_section sections[] = {{"call", call}, {"direct", direct}, CW_SECTIONS};

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1) {
        cw_run(sections, sizeof sections / sizeof *sections, argv[1]);
        return 0;
    }
    HANDLE t = CreateThread(NULL, 0, idle, NULL, CREATE_SUSPENDED, NULL);
    both("a 64-bit thread, not started", t);
    ResumeThread(t);
    Sleep(50);
    SuspendThread(t);
    both("a 64-bit thread in a call", t);
    WOW64_CONTEXT w = {.ContextFlags = ALL32};
    SetLastError(0);
    int ok = Wow64GetThreadContext((HANDLE)0x9998, &w);
    printf("a bad handle: %d error %lu\n", ok, GetLastError());

    char path[MAX_PATH], line[MAX_PATH + 16];
    GetModuleFileNameA(NULL, path, sizeof path);
    strcpy(strrchr(path, '\\') + 1, "m11_wow64_context_probe.exe");
    snprintf(line, sizeof line, "\"%s\" idle", path);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(path, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) {
        printf("no 32-bit process: error %lu\n", GetLastError());
        goto sections;
    }
    both("the main thread of a 32-bit process, not started", pi.hThread);
    ResumeThread(pi.hThread);
    Sleep(1000);
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    THREADENTRY32 e = {.dwSize = sizeof e};
    for (int more = Thread32First(snap, &e); more; more = Thread32Next(snap, &e)) {
        if (e.th32OwnerProcessID != pi.dwProcessId)
            continue;
        t = OpenThread(THREAD_ALL_ACCESS, FALSE, e.th32ThreadID);
        SuspendThread(t);
        both(e.th32ThreadID == pi.dwThreadId ? "its main thread, asleep" : "another of its threads", t);
        ResumeThread(t);
        CloseHandle(t);
    }
    TerminateProcess(pi.hProcess, 0);
sections:
    cw_run(sections, sizeof sections / sizeof *sections, NULL);
    return 0;
}
