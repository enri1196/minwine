// arch: x86
// level: crt
// link: dbghelp
// cflags: -fno-omit-frame-pointer -fno-optimize-sibling-calls
//
// M11 WoW64 (D1193): dbghelp.dll in a 32-bit program. StackWalk64 over other
// threads, stopped while they run and while they wait, with a CONTEXT and
// without; the module callback, whose base takes two stack slots; and the
// minidump of an access violation, read back. Self-checking (oracle = no):
// "FAIL" and the exit code. Lines marked "(rule)" are minwine's rules, which
// no Windows run has shown.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
// After windows.h.
#include <cpuid.h>
#include <dbghelp.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

// ------------------------------------------------------------ the threads walked

static volatile LONG stop, waiting;
static HANDLE never;
// Where `outer` and `waits` return to.
static void *volatile outer_ret, *volatile waits_ret;

// A function whose every instruction is known: it calls `leaf` between its
// prologue and its epilogue.
__declspec(noinline) void leaf(void) {
    static volatile int n;
    n++;
}
void mid(void);
extern char mid_end[], mid_called[];
__asm__(".text\n"
        ".globl _mid, _mid_end, _mid_called\n"
        "_mid:\n"
        "    push %ebp\n"
        "    mov %esp, %ebp\n"
        "    sub $8, %esp\n"
        "    nop\n"
        "    call _leaf\n"
        "_mid_called:\n"
        "    nop\n"
        "    add $8, %esp\n"
        "    pop %ebp\n"
        "    ret\n"
        "_mid_end:\n");
void calls_mid(void);
extern char mid_ret[];
// Calls `mid` until `stop`.
__asm__(".text\n"
        ".globl _calls_mid, _mid_ret\n"
        "_calls_mid:\n"
        "    push %ebp\n"
        "    mov %esp, %ebp\n"
        "1:  call _mid\n"
        "_mid_ret:\n"
        "    cmpl $0, _stop\n"
        "    je 1b\n"
        "    pop %ebp\n"
        "    ret\n");

__declspec(noinline) static void outer(void) {
    outer_ret = __builtin_return_address(0);
    calls_mid();
}

static DWORD WINAPI runs(void *p) {
    (void)p;
    outer();
    return outer_ret != 0;
}

__declspec(noinline) static void waits(void) {
    waits_ret = __builtin_return_address(0);
    waiting = 1;
    WaitForSingleObject(never, INFINITE);
    waiting = 2;
}

static DWORD WINAPI blocks(void *p) {
    (void)p;
    waits();
    return waits_ret != 0;
}

#define MAX 32

// The PCs of `thread`'s frames, the thread suspended; 0 if its registers
// cannot be read. Without `with_context` only the STACKFRAME64 says where to
// start, which is all Learn asks for on x86.
static int walk(HANDLE thread, int with_context, DWORD64 *pc) {
    CONTEXT c = {0};
    c.ContextFlags = CONTEXT_FULL;
    if (!GetThreadContext(thread, &c))
        return 0;
    STACKFRAME64 f = {0};
    f.AddrPC.Offset = c.Eip, f.AddrPC.Mode = AddrModeFlat;
    f.AddrFrame.Offset = c.Ebp, f.AddrFrame.Mode = AddrModeFlat;
    f.AddrStack.Offset = c.Esp, f.AddrStack.Mode = AddrModeFlat;
    int n = 0;
    while (n < MAX && StackWalk64(IMAGE_FILE_MACHINE_I386, GetCurrentProcess(), thread, &f, with_context ? &c : NULL,
                                  NULL, SymFunctionTableAccess64, SymGetModuleBase64, NULL) &&
           f.AddrPC.Offset)
        pc[n++] = f.AddrPC.Offset;
    return n;
}

// The same by hand, as programs do: the chain of saved EBPs.
static int chain(HANDLE thread, DWORD64 *pc) {
    CONTEXT c = {0};
    c.ContextFlags = CONTEXT_CONTROL;
    if (!GetThreadContext(thread, &c))
        return 0;
    int n = 0;
    pc[n++] = c.Eip;
    DWORD ebp = c.Ebp, slots[2];
    while (n < MAX && ebp && !(ebp & 3) &&
           ReadProcessMemory(GetCurrentProcess(), (void *)ebp, slots, sizeof slots, NULL) && slots[1]) {
        pc[n++] = slots[1];
        ebp = slots[0];
    }
    return n;
}

static int find(const DWORD64 *pc, int n, const volatile void *what) {
    for (int i = 0; i < n; i++)
        if (pc[i] == (DWORD)(ULONG_PTR)what)
            return i;
    return -1;
}

static void running(void) {
    HANDLE t = CreateThread(0, 0, runs, 0, 0, 0);
    while (!outer_ret)
        Sleep(0);
    int unread = 0, lost = 0, in_mid = 0, wrong = 0, by_hand = 0, at_edge = 0;
    for (int i = 0; i < 6000; i++) {
        DWORD64 pc[MAX];
        SuspendThread(t);
        int n = walk(t, i & 1, pc);
        unread += n == 0;
        lost += find(pc, n, outer_ret) < 0;
        if (n > 1 && pc[0] >= (DWORD)mid && pc[0] < (DWORD)mid_end) {
            in_mid++;
            at_edge += pc[0] <= (DWORD)mid + 1 || pc[0] == (DWORD)mid_end - 1;
            wrong += pc[1] != (DWORD)mid_ret;
        }
        n = chain(t, pc);
        by_hand += find(pc, n, outer_ret) < 0;
        ResumeThread(t);
        if (i % 64 == 0)
            Sleep(0);
    }
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    if (unread || lost || wrong || by_hand)
        printf("observe unread %d, lost %d, wrong %d of %d, chain %d\n", unread, lost, wrong, in_mid, by_hand);
    check("a running thread is walked", !unread && !lost);
    check("a chain of EBPs read by hand", !by_hand);
    check("stopped in a known function, some at its edges", in_mid > 0 && at_edge > 0);
    check("its caller is right at every instruction", !wrong);
}

static void blocked(void) {
    never = CreateEventA(0, 0, 0, 0);
    HANDLE t = CreateThread(0, 0, blocks, 0, 0, 0);
    while (!waiting)
        Sleep(0);
    Sleep(20);
    DWORD64 pc[MAX], again[MAX];
    SuspendThread(t);
    int n = walk(t, 1, pc), m = walk(t, 0, again);
    ResumeThread(t);
    DWORD64 ntdll = (DWORD)GetModuleHandleA("ntdll.dll"), exe = (DWORD)GetModuleHandleA(NULL);
    int at = find(pc, n, waits_ret);
    check("a waiting thread is in ntdll", n > 2 && SymGetModuleBase64(GetCurrentProcess(), pc[0]) == ntdll);
    check("the function that waits and its caller are there",
          at > 0 && SymGetModuleBase64(GetCurrentProcess(), pc[at - 1]) == exe);
    check("the walk without a CONTEXT is the same", n == m && !memcmp(pc, again, n * sizeof *pc));
    check("still waiting", WaitForSingleObject(t, 0) == WAIT_TIMEOUT && waiting == 1);
    SetEvent(never);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}

// ------------------------------------------------------------ modules

typedef struct {
    int count, exe;
} SEEN;

static BOOL CALLBACK module(PCSTR name, DWORD64 base, ULONG size, void *context) {
    SEEN *s = context;
    s->count++;
    s->exe += base == (DWORD)GetModuleHandleA(NULL) && size && strstr(name, "m11_wow64_dbghelp");
    return TRUE;
}

static void modules(void) {
    SEEN s = {0};
    volatile DWORD before, after;
    __asm__ volatile("mov %%esp, %0" : "=r"(before));
    BOOL ok = EnumerateLoadedModules64(GetCurrentProcess(), module, &s);
    __asm__ volatile("mov %%esp, %0" : "=r"(after));
    check("each module with a 64-bit base", ok && s.count > 3 && s.exe == 1);
    check("the stack is kept", before == after);
}

// ------------------------------------------------------------ minidump

static unsigned char d[8 << 20];
static DWORD size;

static const void *stream(ULONG32 type, ULONG32 *length) {
    const MINIDUMP_HEADER *h = (const void *)d;
    const MINIDUMP_DIRECTORY *e = (const void *)(d + h->StreamDirectoryRva);
    for (ULONG32 i = 0; i < h->NumberOfStreams; i++)
        if (e[i].StreamType == type && e[i].Location.Rva + e[i].Location.DataSize <= size) {
            *length = e[i].Location.DataSize;
            return d + e[i].Location.Rva;
        }
    return NULL;
}

static BOOL dump(MINIDUMP_EXCEPTION_INFORMATION *e) {
    char path[MAX_PATH];
    GetTempPathA(MAX_PATH, path);
    strcat(path, "m11_wow64_dbghelp.dmp");
    HANDLE f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    BOOL ok = MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId(), f, MiniDumpNormal, e, NULL, NULL);
    SetFilePointer(f, 0, NULL, FILE_BEGIN);
    size = 0;
    ReadFile(f, d, sizeof d, &size, NULL);
    CloseHandle(f);
    return ok && size > sizeof(MINIDUMP_HEADER) && ((MINIDUMP_HEADER *)d)->Signature == MINIDUMP_SIGNATURE;
}

static void system_information(void) {
    ULONG32 n = 0;
    const MINIDUMP_SYSTEM_INFO *s = stream(SystemInfoStream, &n);
    unsigned a, b, c, dx, a1, b1, c1, d1;
    __cpuid(0, a, b, c, dx);
    __cpuid(1, a1, b1, c1, d1);
    check("an x86 system",
          s && n == sizeof *s && s->ProcessorArchitecture == PROCESSOR_ARCHITECTURE_INTEL && s->MajorVersion >= 10);
    check("the processor by CPUID", s && s->Cpu.X86CpuInfo.VendorId[0] == b && s->Cpu.X86CpuInfo.VendorId[1] == dx
                                        && s->Cpu.X86CpuInfo.VendorId[2] == c && s->Cpu.X86CpuInfo.VersionInformation == a1
                                        && s->Cpu.X86CpuInfo.FeatureInformation == d1);
}

// The one thread: its CONTEXT, its TEB and its stack from ESP on.
static void thread_stream(DWORD esp, const CONTEXT *c) {
    ULONG32 n = 0;
    const MINIDUMP_THREAD_LIST *l = stream(ThreadListStream, &n);
    const MINIDUMP_THREAD *t = l ? l->Threads : NULL;
    check("this thread", t && l->NumberOfThreads >= 1 && t->ThreadId == GetCurrentThreadId()
                             && t->Teb == (DWORD)(ULONG_PTR)NtCurrentTeb());
    check("an x86 CONTEXT", t && t->ThreadContext.DataSize == sizeof(CONTEXT)
                                && (!c || !memcmp(d + t->ThreadContext.Rva, c, sizeof *c)));
    const NT_TIB *tib = (const void *)NtCurrentTeb();
    DWORD held = t ? t->Stack.Memory.DataSize : 0;
    DWORD to_top = t ? (DWORD)tib->StackBase - (DWORD)t->Stack.StartOfMemoryRange : 0;
    check("its stack", t && (!esp || t->Stack.StartOfMemoryRange == esp) && held && held == to_top
                           && t->Stack.Memory.Rva + held <= size);
    if (esp && t)
        check("the stack's contents", !memcmp(d + t->Stack.Memory.Rva, (void *)esp, held));
    const MINIDUMP_MEMORY_LIST *m = stream(MemoryListStream, &n);
    check("in the memory list", m && t && m->NumberOfMemoryRanges >= 1
                                    && m->MemoryRanges[0].StartOfMemoryRange == t->Stack.StartOfMemoryRange);
}

static void module_stream(void) {
    ULONG32 n = 0;
    const MINIDUMP_MODULE_LIST *l = stream(ModuleListStream, &n);
    BYTE *base = (BYTE *)GetModuleHandleA(NULL);
    const IMAGE_NT_HEADERS *h = (void *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    int exe = 0, high = 0;
    for (ULONG32 i = 0; l && i < l->NumberOfModules; i++) {
        const MINIDUMP_MODULE *m = &l->Modules[i];
        const MINIDUMP_STRING *s = (const void *)(d + m->ModuleNameRva);
        high += m->BaseOfImage >> 32 != 0;
        exe += m->BaseOfImage == (DWORD)base && m->SizeOfImage == h->OptionalHeader.SizeOfImage
               && m->CheckSum == h->OptionalHeader.CheckSum && m->TimeDateStamp == h->FileHeader.TimeDateStamp
               && wcsstr(s->Buffer, L"m11_wow64_dbghelp");
    }
    check("the modules", l && l->NumberOfModules > 3 && exe == 1 && !high);
}

extern char fault_at[], fault_after[];
__declspec(noinline) static void faults(void) {
    __asm__ volatile("xor %%ecx, %%ecx\n"
                     ".globl _fault_at, _fault_after\n"
                     "_fault_at:\n"
                     "    mov 0x24(%%ecx), %%eax\n"
                     "_fault_after:\n"
                     :
                     :
                     : "eax", "ecx");
}

static LONG CALLBACK handler(EXCEPTION_POINTERS *p) {
    if (p->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION)
        return EXCEPTION_CONTINUE_SEARCH;
    MINIDUMP_EXCEPTION_INFORMATION e = {GetCurrentThreadId(), p, FALSE};
    check("a dump of an access violation", dump(&e));
    ULONG32 n = 0;
    const MINIDUMP_EXCEPTION_STREAM *s = stream(ExceptionStream, &n);
    check("its record", s && s->ThreadId == GetCurrentThreadId()
                            && s->ExceptionRecord.ExceptionCode == (DWORD)STATUS_ACCESS_VIOLATION
                            && s->ExceptionRecord.ExceptionAddress == (DWORD)fault_at
                            && s->ExceptionRecord.NumberParameters == 2
                            && s->ExceptionRecord.ExceptionInformation[0] == 0
                            && s->ExceptionRecord.ExceptionInformation[1] == 0x24);
    const CONTEXT *c = s ? (const void *)(d + s->ThreadContext.Rva) : NULL;
    check("its registers", c && s->ThreadContext.DataSize == sizeof *c && c->Eip == (DWORD)fault_at && c->Ecx == 0
                               && c->Esp == p->ContextRecord->Esp);
    system_information();
    thread_stream(p->ContextRecord->Esp, p->ContextRecord);
    module_stream();
    const MINIDUMP_MISC_INFO *m = stream(MiscInfoStream, &n);
    check("the process", m && m->ProcessId == GetCurrentProcessId());
    p->ContextRecord->Eip = (DWORD)fault_after;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void dumps(void) {
    void *v = AddVectoredExceptionHandler(1, handler);
    faults();
    RemoveVectoredExceptionHandler(v);
    ULONG32 n = 0;
    check("a dump without an exception", dump(NULL) && !stream(ExceptionStream, &n));
    thread_stream(0, NULL);
    SetLastError(0);
    HANDLE f = CreateFileA("NUL", GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    check("another process is refused (rule)",
          !MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId() + 4, f, MiniDumpNormal, NULL, NULL, NULL)
              && GetLastError() == ERROR_NOT_SUPPORTED);
    CloseHandle(f);
}

int main(void) {
    SymInitialize(GetCurrentProcess(), NULL, TRUE);
    running();
    blocked();
    modules();
    dumps();
    SymCleanup(GetCurrentProcess());
    printf("%s\n", fails ? "FAILED" : "all ok");
    return fails != 0;
}
