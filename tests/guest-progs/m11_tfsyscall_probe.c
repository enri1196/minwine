// level: crt
//
// M11 native observation (D981): a raw `syscall` executed with the trap
// flag (TF) set. The PS PC SDK's packer (runtime.dll in the SDK helpers)
// resumes from its own exception handler with TF set and then single-steps
// `mov eax, 0xFFF; syscall` (traced under minwine with gdb, run am67).
//
// Each case sets TF and runs a short stub of the probe's own; a vectored
// handler records every STATUS_SINGLE_STEP it gets while the stub runs
// (which named point of the stub the exception address is, RAX there) and
// sets TF again until execution has left the stub, then prints the
// sequence. Points: `mov_r10` (after the first instruction), `mov_eax`,
// `syscall` (the syscall instruction itself), `after` (the instruction
// after the syscall), `ret`, `caller` (back in the caller), `other`.
//
//   raw.close.null    ZwClose(NULL)'s number (Zw* exports by address)
//   raw.fff           number 0xFFF (the packer's)
//   raw.ffffffff      number 0xFFFFFFFF
//   stub.close.null   ntdll's own ZwClose stub, called with TF set
//
// Each case runs in a child process of its own; the parent prints each
// child's exit status. Observation only: statuses and named points, never
// an address.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef ULONG_PTR U;

// tf_stub(nr): sets TF, then `mov r10, rcx; mov eax, nr; syscall; ret`.
// The labels name the points the handler reports.
__asm__(".intel_syntax noprefix\n"
        ".text\n"
        ".globl tf_stub\n"
        ".globl tf_mov_r10\n"
        ".globl tf_mov_eax\n"
        ".globl tf_syscall\n"
        ".globl tf_after\n"
        ".globl tf_ret\n"
        ".globl tf_end\n"
        "tf_stub:\n"
        "  mov r11, rcx\n"          // the number
        "  xor ecx, ecx\n"          // ZwClose(NULL)'s handle
        "  pushfq\n"
        "  or qword ptr [rsp], 0x100\n"
        "  popfq\n"
        "tf_mov_r10:\n"
        "  mov r10, rcx\n"
        "tf_mov_eax:\n"
        "  mov eax, r11d\n"
        "tf_syscall:\n"
        "  syscall\n"
        "tf_after:\n"
        "  nop\n"
        "tf_ret:\n"
        "  ret\n"
        "tf_end:\n"
        ".att_syntax\n");
extern char tf_stub[], tf_mov_r10[], tf_mov_eax[], tf_syscall[], tf_after[], tf_ret[], tf_end[];
LONG tf_stub_call(U nr) __asm__("tf_stub");

// tf_call_stub(fn): sets TF and calls ntdll's ZwClose(NULL) through `fn`.
__asm__(".intel_syntax noprefix\n"
        ".text\n"
        ".globl tf_call\n"
        ".globl tf_call_back\n"
        ".globl tf_call_end\n"
        "tf_call:\n"
        "  sub rsp, 0x28\n"
        "  mov rax, rcx\n"
        "  xor ecx, ecx\n"
        "  pushfq\n"
        "  or qword ptr [rsp], 0x100\n"
        "  popfq\n"
        "  call rax\n"
        "tf_call_back:\n"
        "  nop\n"
        "  add rsp, 0x28\n"
        "  ret\n"
        "tf_call_end:\n"
        ".att_syntax\n");
extern char tf_call[], tf_call_back[], tf_call_end[];
LONG tf_call_fn(void *fn) __asm__("tf_call");

static BYTE *ntdll;
static BYTE *stub_lo, *stub_hi; // ntdll's ZwClose stub, for stub.close.null
static int mode_ntdll;
static char seq[2048];
static int steps;

static const char *point(BYTE *a) {
    if (mode_ntdll) {
        if (a >= stub_lo && a < stub_hi) {
            static char b[32];
            snprintf(b, sizeof b, "ntdll_stub+%u", (unsigned)(a - stub_lo));
            return b;
        }
        if (a == (BYTE *)tf_call_back)
            return "caller";
        if (a >= ntdll && a < ntdll + 0x400000)
            return "ntdll_other";
        return "other";
    }
    if (a == (BYTE *)tf_mov_r10)
        return "mov_r10";
    if (a == (BYTE *)tf_mov_eax)
        return "mov_eax";
    if (a == (BYTE *)tf_syscall)
        return "syscall";
    if (a == (BYTE *)tf_after)
        return "after";
    if (a == (BYTE *)tf_ret)
        return "ret";
    return "other";
}

static LONG CALLBACK on_step(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != STATUS_SINGLE_STEP)
        return EXCEPTION_CONTINUE_SEARCH;
    BYTE *a = (BYTE *)e->ExceptionRecord->ExceptionAddress;
    CONTEXT *c = e->ContextRecord;
    char item[96];
    snprintf(item, sizeof item, "%s%s(rax=0x%llX%s%s)", steps ? " " : "", point(a),
             (unsigned long long)(c->Rax & 0xFFFFFFFF), (c->Rax >> 32) ? ",upper set" : "",
             (BYTE *)c->Rip == a ? "" : ",rip differs");
    if (strlen(seq) + strlen(item) < sizeof seq - 1)
        strcat(seq, item);
    steps++;
    int inside = mode_ntdll ? (a >= stub_lo && a < stub_hi) || (a >= ntdll && a < ntdll + 0x400000)
                            : (a >= (BYTE *)tf_stub && a < (BYTE *)tf_end);
    if (inside && steps < 64)
        c->EFlags |= 0x100;
    else
        c->EFlags &= ~0x100u;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static LONG WINAPI on_unhandled(EXCEPTION_POINTERS *e) {
    printf("unhandled: 0x%08lX\n", (unsigned long)e->ExceptionRecord->ExceptionCode);
    fflush(stdout);
    ExitProcess(0xE0000001);
    return EXCEPTION_CONTINUE_SEARCH;
}

typedef struct {
    DWORD rva;
    const char *name;
} ZW;
static ZW zw[4096];
static int zw_count;

static int by_rva(const void *a, const void *b) {
    DWORD x = ((const ZW *)a)->rva, y = ((const ZW *)b)->rva;
    return x < y ? -1 : x > y;
}

// A Zw* export's number as the packer computes it: its position among
// ntdll's Zw* exports sorted by address (D953).
static U number_of(const char *name) {
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(ntdll + ((IMAGE_DOS_HEADER *)ntdll)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    IMAGE_EXPORT_DIRECTORY *ex = (IMAGE_EXPORT_DIRECTORY *)(ntdll + d.VirtualAddress);
    DWORD *names = (DWORD *)(ntdll + ex->AddressOfNames);
    WORD *ords = (WORD *)(ntdll + ex->AddressOfNameOrdinals);
    DWORD *funcs = (DWORD *)(ntdll + ex->AddressOfFunctions);
    for (DWORD i = 0; i < ex->NumberOfNames && zw_count < 4096; i++) {
        const char *n = (const char *)(ntdll + names[i]);
        DWORD rva = funcs[ords[i]];
        if (n[0] == 'Z' && n[1] == 'w' && !(rva >= d.VirtualAddress && rva < d.VirtualAddress + d.Size))
            zw[zw_count++] = (ZW){rva, n};
    }
    qsort(zw, zw_count, sizeof zw[0], by_rva);
    for (int i = 0; i < zw_count; i++)
        if (!strcmp(zw[i].name, name))
            return (U)i;
    return 0xFFF;
}

static void run_case(const char *name) {
    LONG s;
    if (!strcmp(name, "stub.close.null")) {
        stub_lo = (BYTE *)GetProcAddress((HMODULE)ntdll, "ZwClose");
        stub_hi = stub_lo + 0x20;
        mode_ntdll = 1;
        s = tf_call_fn(stub_lo);
    } else {
        U nr = !strcmp(name, "raw.close.null") ? number_of("ZwClose")
               : !strcmp(name, "raw.fff")      ? 0xFFF
                                               : 0xFFFFFFFF;
        s = tf_stub_call(nr);
    }
    printf("%s.status: 0x%08lX\n", name, (unsigned long)s);
    printf("%s.steps: %d\n", name, steps);
    printf("%s.sequence: %s\n", name, seq);
}

static const char *const CASES[] = {"raw.close.null", "raw.fff", "raw.ffffffff", "stub.close.null"};

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    ntdll = (BYTE *)GetModuleHandleW(L"ntdll.dll");
    if (argc > 1) {
        AddVectoredExceptionHandler(1, on_step);
        SetUnhandledExceptionFilter(on_unhandled);
        run_case(argv[1]);
        return 0;
    }
    char self[MAX_PATH];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    for (size_t i = 0; i < sizeof CASES / sizeof CASES[0]; i++) {
        char line[MAX_PATH + 64];
        snprintf(line, sizeof line, "\"%s\" %s", self, CASES[i]);
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            printf("%s.started: no (error %lu)\n", CASES[i], (unsigned long)GetLastError());
            continue;
        }
        DWORD code = 0;
        if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0) {
            TerminateProcess(pi.hProcess, 1);
            printf("%s.exit: timeout\n", CASES[i]);
        } else {
            GetExitCodeProcess(pi.hProcess, &code);
            printf("%s.exit: 0x%08lX\n", CASES[i], (unsigned long)code);
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    printf("done\n");
    return 0;
}
