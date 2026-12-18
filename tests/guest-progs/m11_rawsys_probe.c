// level: crt
//
// M11 native observation (D953, D975): what a raw `syscall` instruction
// returns with on Windows, for the four calls the PlayStation PC SDK's
// packed preloader makes right before its verdict 0xE111000D under minwine
// (docs/m11-evidence/pspc-appmgr/appmgr-trace.txt), plus ZwClose(NULL) as a
// control:
//
//   wait.self       ZwWaitForSingleObject(current process, FALSE, &0)
//   wait.badhandle  ZwWaitForSingleObject((HANDLE)-10000, FALSE, &0)
//   wait.badtimeout ZwWaitForSingleObject(current process, FALSE, (PLARGE_INTEGER)-10000)
//   nr.ffffffff     service number 0xFFFFFFFF
//   close.null      ZwClose(NULL)
//
// The calls are numbered as the packer numbers them: ntdll's `Zw*` exports
// sorted by address, a call's number its export's position (D953); the
// probe also reads that number from ntdll's own stub and prints whether the
// two agree. One stub of the probe's own issues each call: it fills the
// 4 KiB below the stack pointer with 0xA5, loads XMM0-XMM5 with a pattern,
// sets the flags to 0xAD7 (CF PF AF ZF SF IF OF), issues `syscall` and
// stores RAX, RCX, R11, the flags, RDX, R8, R9, R10 and XMM0-XMM5 as they
// came back, and counts the bytes below the stack pointer that changed.
//
// Observation only: it prints statuses, flag values and relations
// ("unchanged", "zero", "resume address"), never an address, handle or
// pointer value. Every check line is "<call>.<what>: <value>".
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef ULONG_PTR U;
typedef LONG(NTAPI *stub_fn)(U, U, U, U, U, U, U, U, U, U, U, U);

// The capture stub. Arguments as the packer's stub takes them: the call's
// own in RCX, RDX, R8, R9; the result buffer as the eleventh argument
// ([rsp + 0x58]) and the service number as the twelfth ([rsp + 0x60]).
// Buffer layout: +0x08 flags before, +0x10 RAX, +0x18 RCX, +0x20 R11,
// +0x28 flags after, +0x30 RDX, +0x38 R8, +0x40 R9, +0x48 R10, +0x58 the
// count of changed bytes below RSP, +0x100 XMM0-5 in, +0x200 XMM0-5 out.
__asm__(".intel_syntax noprefix\n"
        ".text\n"
        ".globl probe_stub\n"
        ".globl probe_resume\n"
        "probe_stub:\n"
        "  mov r10, rcx\n"
        "  mov [rsp + 0x18], rdi\n"
        "  lea rdi, [rsp - 0x1000]\n"
        "  mov ecx, 0x1000\n"
        "  mov al, 0xA5\n"
        "  cld\n"
        "  rep stosb\n"
        "  mov rdi, [rsp + 0x18]\n"
        "  mov r11, [rsp + 0x58]\n"
        "  movdqu xmm0, [r11 + 0x100]\n"
        "  movdqu xmm1, [r11 + 0x110]\n"
        "  movdqu xmm2, [r11 + 0x120]\n"
        "  movdqu xmm3, [r11 + 0x130]\n"
        "  movdqu xmm4, [r11 + 0x140]\n"
        "  movdqu xmm5, [r11 + 0x150]\n"
        "  push 0xAD7\n"
        "  popfq\n"
        "  pushfq\n"
        "  pop qword ptr [r11 + 0x08]\n"
        "  mov eax, [rsp + 0x60]\n"
        "  syscall\n"
        "probe_resume:\n"
        "  mov [rsp + 0x08], rcx\n"
        "  mov [rsp + 0x10], r11\n"
        "  pushfq\n"
        "  pop qword ptr [rsp + 0x20]\n"
        "  mov rcx, [rsp + 0x58]\n"
        "  mov [rcx + 0x10], rax\n"
        "  mov r11, [rsp + 0x08]\n"
        "  mov [rcx + 0x18], r11\n"
        "  mov r11, [rsp + 0x10]\n"
        "  mov [rcx + 0x20], r11\n"
        "  mov r11, [rsp + 0x20]\n"
        "  mov [rcx + 0x28], r11\n"
        "  mov [rcx + 0x30], rdx\n"
        "  mov [rcx + 0x38], r8\n"
        "  mov [rcx + 0x40], r9\n"
        "  mov [rcx + 0x48], r10\n"
        "  movdqu [rcx + 0x200], xmm0\n"
        "  movdqu [rcx + 0x210], xmm1\n"
        "  movdqu [rcx + 0x220], xmm2\n"
        "  movdqu [rcx + 0x230], xmm3\n"
        "  movdqu [rcx + 0x240], xmm4\n"
        "  movdqu [rcx + 0x250], xmm5\n"
        "  lea rdx, [rsp - 0x1000]\n"
        "  lea r9, [rsp - 0x10]\n"
        "  xor r8d, r8d\n"
        "1:\n"
        "  cmp byte ptr [rdx], 0xA5\n"
        "  je 2f\n"
        "  inc r8\n"
        "2:\n"
        "  inc rdx\n"
        "  cmp rdx, r9\n"
        "  jb 1b\n"
        "  mov [rcx + 0x58], r8\n"
        "  ret\n"
        ".att_syntax prefix\n");

extern char probe_stub[], probe_resume[];

#define R9_SENTINEL 0x1111222233334444ull

typedef struct {
    U pad0, flags_in, rax, rcx, r11, flags_out, rdx, r8, r9, r10, pad1, changed;
    BYTE pad2[0x100 - 0x60];
    BYTE xmm_in[0x60];
    BYTE pad3[0x200 - 0x160];
    BYTE xmm_out[0x60];
} Capture;

typedef struct {
    DWORD rva;
    const char *name;
} ZW;

static ZW zw[4096];
static int zw_count;
static BYTE *ntdll;

static int by_rva(const void *a, const void *b) {
    DWORD x = ((const ZW *)a)->rva, y = ((const ZW *)b)->rva;
    return x < y ? -1 : x > y;
}

static void number_calls(void) {
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(ntdll + ((IMAGE_DOS_HEADER *)ntdll)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    IMAGE_EXPORT_DIRECTORY *e = (IMAGE_EXPORT_DIRECTORY *)(ntdll + d.VirtualAddress);
    DWORD *names = (DWORD *)(ntdll + e->AddressOfNames);
    WORD *ordinals = (WORD *)(ntdll + e->AddressOfNameOrdinals);
    DWORD *functions = (DWORD *)(ntdll + e->AddressOfFunctions);
    for (DWORD i = 0; i < e->NumberOfNames && zw_count < 4096; i++) {
        const char *n = (const char *)(ntdll + names[i]);
        DWORD rva = functions[ordinals[i]];
        if (n[0] == 'Z' && n[1] == 'w' && !(rva >= d.VirtualAddress && rva < d.VirtualAddress + d.Size)) {
            zw[zw_count].rva = rva;
            zw[zw_count].name = n;
            zw_count++;
        }
    }
    qsort(zw, zw_count, sizeof zw[0], by_rva);
}

static U number_of(const char *name) {
    for (int i = 0; i < zw_count; i++) {
        if (!strcmp(zw[i].name, name))
            return (U)i;
    }
    return 0xFFF;
}

// ntdll's own stub: `mov r10, rcx; mov eax, imm32` and its number.
static void stub_number(const char *name) {
    BYTE *p = (BYTE *)GetProcAddress((HMODULE)ntdll, name);
    int shape = p && p[0] == 0x4C && p[1] == 0x8B && p[2] == 0xD1 && p[3] == 0xB8;
    printf("%s.stub_shape: %s\n", name, shape ? "mov r10,rcx; mov eax,imm32" : "other");
    if (shape) {
        DWORD n = *(DWORD *)(p + 4);
        printf("%s.stub_number: 0x%lX\n", name, (unsigned long)n);
        printf("%s.address_order_matches: %s\n", name, n == number_of(name) ? "yes" : "no");
    }
}

// Touch the stack well below the caller, so the stub's 4 KiB fill is
// committed memory.
static __attribute__((noinline)) void touch_stack(void) {
    volatile BYTE big[64 * 1024];
    for (size_t i = 0; i < sizeof big; i += 512)
        big[i] = 0;
}

static void reg(const char *call, const char *name, U got, U in) {
    if (got == in)
        printf("%s.%s: unchanged\n", call, name);
    else if (got == 0)
        printf("%s.%s: zero\n", call, name);
    else if (got < 0x10000)
        printf("%s.%s: small 0x%llX\n", call, name, (unsigned long long)got);
    else
        printf("%s.%s: other\n", call, name);
}

static void probe(const char *call, U a1, U a2, U a3, U nr) {
    static Capture c;
    memset(&c, 0, sizeof c);
    for (int i = 0; i < 0x60; i++)
        c.xmm_in[i] = (BYTE)(0x5A ^ i);
    touch_stack();
    stub_fn f = (stub_fn)probe_stub;
    LONG s = f(a1, a2, a3, (U)R9_SENTINEL, 0, 0, 0, 0, 0, 0, (U)&c, nr);
    printf("%s.status: 0x%08lX\n", call, (unsigned long)s);
    printf("%s.rax_matches_return: %s\n", call, (LONG)c.rax == s ? "yes" : "no");
    printf("%s.rax_upper_half: %s\n", call, (c.rax >> 32) == 0 ? "zero" : "set");
    if (c.rcx == (U)probe_resume)
        printf("%s.rcx: resume address\n", call);
    else
        reg(call, "rcx", c.rcx, a1);
    printf("%s.flags_in: 0x%llX\n", call, (unsigned long long)c.flags_in);
    if (c.r11 == c.flags_in)
        printf("%s.r11: flags_in\n", call);
    else if ((c.r11 >> 32) == 0)
        printf("%s.r11: 0x%llX\n", call, (unsigned long long)c.r11);
    else
        printf("%s.r11: other\n", call);
    printf("%s.flags_out: 0x%llX\n", call, (unsigned long long)c.flags_out);
    reg(call, "rdx", c.rdx, a2);
    reg(call, "r8", c.r8, a3);
    reg(call, "r9", c.r9, (U)R9_SENTINEL);
    reg(call, "r10", c.r10, a1);
    for (int x = 0; x < 6; x++) {
        const BYTE *in = c.xmm_in + 16 * x, *out = c.xmm_out + 16 * x;
        static const BYTE zeros[16];
        char name[8];
        snprintf(name, sizeof name, "xmm%d", x);
        printf("%s.%s: %s\n", call, name,
               !memcmp(in, out, 16) ? "unchanged" : !memcmp(out, zeros, 16) ? "zero" : "other");
    }
    printf("%s.stack_bytes_changed_below_rsp: %llu\n", call, (unsigned long long)c.changed);
}

int main(void) {
    ntdll = (BYTE *)GetModuleHandleW(L"ntdll.dll");
    number_calls();
    stub_number("ZwWaitForSingleObject");
    stub_number("ZwClose");
    U wait = number_of("ZwWaitForSingleObject");
    static LARGE_INTEGER zero;
    probe("wait.self", (U)GetCurrentProcess(), 0, (U)&zero, wait);
    probe("wait.badhandle", (U)(LONG_PTR)-10000, 0, (U)&zero, wait);
    probe("wait.badtimeout", (U)GetCurrentProcess(), 0, (U)(LONG_PTR)-10000, wait);
    probe("nr.ffffffff", 0, 0, 0, 0xFFFFFFFFu);
    probe("close.null", 0, 0, 0, number_of("ZwClose"));
    printf("done\n");
    return 0;
}
