// Shared by m11_thread_entry.c and m11_thread_entry_dll.c: what a routine
// that Windows starts can see of who called it. Naked entries store the
// registers as the routine finds them; `look` then says what each points into
// and counts what is wrong. It prints module names and kinds of memory, no
// addresses.

#include "k32.h"

struct entry_state {
    ULONG64 rbx, rbp, rsi, rdi, r12, r13, r14, r15, rsp;
};

// `name`: a naked routine that stores the non-volatile registers and RSP in a
// `struct entry_state` on the stack and calls `body(state, rcx, rdx, r8)`,
// whose result it returns.
#define NAKED_ENTRY(name, body)                                                                                      \
    __asm__(".text\n.globl " #name "\n.def " #name "; .scl 2; .type 32; .endef\n.p2align 4\n" #name ":\n"           \
            ".seh_proc " #name "\n"                                                                                  \
            "subq $0x78, %rsp\n.seh_stackalloc 0x78\n.seh_endprologue\n"                                             \
            "movq %rbx, 0x20(%rsp)\nmovq %rbp, 0x28(%rsp)\nmovq %rsi, 0x30(%rsp)\nmovq %rdi, 0x38(%rsp)\n"          \
            "movq %r12, 0x40(%rsp)\nmovq %r13, 0x48(%rsp)\nmovq %r14, 0x50(%rsp)\nmovq %r15, 0x58(%rsp)\n"          \
            "leaq 0x78(%rsp), %rax\nmovq %rax, 0x60(%rsp)\n"                                                         \
            "movq %r8, %r9\nmovq %rdx, %r8\nmovq %rcx, %rdx\nleaq 0x20(%rsp), %rcx\n"                                \
            "call " #body "\n"                                                                                       \
            "addq $0x78, %rsp\nret\n.seh_endproc\n")

/// How many of the checks of this module failed.
static int wrong;

/// Can one read at `p`?
static int readable(ULONG64 p) {
    MEMORY_BASIC_INFORMATION m;
    if (!VirtualQuery((void *)p, &m, sizeof m) || m.State != MEM_COMMIT)
        return 0;
    return !(m.Protect & (PAGE_NOACCESS | PAGE_GUARD)) && m.Protect;
}

/// The name of what `v` is, a module's file name for one in a module.
static const char *what(ULONG64 v) {
    static char path[MAX_PATH];
    HMODULE module;
    MEMORY_BASIC_INFORMATION m;
    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    DWORD how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    if (!v)
        return "0";
    if (v < 0x10000 || v >= 0x7FFFFFFF0000)
        return "a number";
    if (v >= (ULONG64)tib->StackLimit && v <= (ULONG64)tib->StackBase)
        return "the stack";
    if (GetModuleHandleExA(how, (const char *)v, &module) && GetModuleFileNameA(module, path, MAX_PATH)) {
        const char *name = path;
        for (const char *p = path; *p; p++)
            if (*p == '\\')
                name = p + 1;
        return name;
    }
    if (!VirtualQuery((void *)v, &m, sizeof m) || m.State == MEM_FREE)
        return "no memory of the process";
    return "other memory";
}

/// Prints one item, and `WRONG` after it if it is.
static void item(const char *who, const char *name, const char *is, int right) {
    out(who);
    out(": ");
    out(name);
    out(" ");
    out(is);
    out(right ? "\n" : " WRONG\n");
    wrong += !right;
}

/// Whether going down from `v` in steps of 64 KB finds an `MZ` before memory
/// that is not there: how a program finds the module an address is in.
static int finds_header(ULONG64 v) {
    for (v &= ~0xFFFFull; readable(v); v -= 0x10000)
        if (*(const volatile WORD *)v == IMAGE_DOS_SIGNATURE)
            return 1;
    return 0;
}

/// What a routine entered with `s` sees: `modules` are those its callers are
/// in, from the nearest on (callers in one module are one item), NULL after
/// the last, which nothing has called.
static void look(const char *who, const struct entry_state *s, const char *const modules[]) {
    static const char *const names[] = {"rbx", "rbp", "rsi", "rdi", "r12", "r13", "r14", "r15"};
    const ULONG64 *registers = &s->rbx;
    ULONG64 back = *(ULONG64 *)s->rsp;
    int header = finds_header(back);
    item(who, "MZ below the return address:", header ? "yes" : "no", header);
    CONTEXT c;
    RtlCaptureContext(&c);
    c.Rip = back, c.Rsp = s->rsp + 8;
    c.Rbx = s->rbx, c.Rbp = s->rbp, c.Rsi = s->rsi, c.Rdi = s->rdi;
    c.R12 = s->r12, c.R13 = s->r13, c.R14 = s->r14, c.R15 = s->r15;
    ULONG64 last = 0, image, frame;
    void *data;
    for (int i = 0; i < 64; i++) {
        RUNTIME_FUNCTION *f = c.Rip ? RtlLookupFunctionEntry(c.Rip, &image, NULL) : NULL;
        if (!f || image != last) {
            const char *is = what(c.Rip);
            item(who, "called from", is, !lstrcmpiA(is, *modules ? *modules : "0"));
            if (!f || !*modules++)
                break;
        }
        last = image;
        RtlVirtualUnwind(0, image, c.Rip, f, &c, &data, &frame, NULL);
    }
    for (int i = 0; i < 8; i++) {
        const char *is = what(registers[i]);
        item(who, names[i], is, lstrcmpiA(is, "no memory of the process"));
    }
}

/// The callers of a thread's first function, and of what the loader calls.
static const char *const of_a_thread[] __attribute__((unused)) = {"kernel32.dll", "ntdll.dll", NULL};
static const char *const of_the_loader[] = {"ntdll.dll", NULL};
