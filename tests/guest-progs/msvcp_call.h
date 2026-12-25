// Calls of msvcp140.dll's functions by their x64 names, for the C test
// programs that build for both machines (D1176).
//
// These programs call every function through one of the FnN types: the first
// argument is a pointer, each other one a 64-bit value, as registers and
// stack slots are on x64. A member takes `this` first; a class result's
// address comes next, and a class by value is the address of a copy. On x64
// that is the calling convention itself, and `need` is GetProcAddress.
//
// On x86 `need` looks the name up in guest-dlls/msvcp140/exports.x86.tsv
// (D1175) and returns a small stub, which takes the FnN form and makes the
// real call: `this` in ECX for a member, 4-byte arguments, 8 bytes for a
// 64-bit integer or a double, a class's own bytes. It then checks how much
// of the stack the function popped. `VF` does the same for a function read
// from a vftable, and `CF` for a C export, with the signature written out.
#ifndef MSVCP_CALL_H
#define MSVCP_CALL_H

#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef unsigned long long u64;
/// A pointer-sized field of an object.
typedef uintptr_t word;

/// An offset, size or count of the x64 ABI and of the x86 one.
#define AT(x64, x86) (sizeof(void *) == 8 ? (x64) : (x86))
#define P(x) ((u64)(uintptr_t)(x))

#pragma clang diagnostic ignored "-Wint-to-pointer-cast"
#pragma clang diagnostic ignored "-Wc23-extensions"

#ifdef _WIN64

#define MEMBER
#define VF(f, signature) (f)
#define CF(f, signature) (f)
/// The address at which the callee saw the class argument at `p`.
#define CLASS_ARG(p) ((void *)(p))
#define msvcp_find(dll, name) ((void *)GetProcAddress(dll, name))
#define msvcp_bad_pops 0

#else

#define MEMBER __thiscall

static const char msvcp_names[] = {
#embed "../../guest-dlls/msvcp140/exports.x86.tsv"
    , 0};

typedef struct {
    void *target;
    int member, argc;
    char result;
    /// 'w' four bytes, 'l' eight, 'c' a class of `size` bytes.
    char kind[8];
    int size[8];
} MsvcpCall;

int msvcp_bad_pops;
/// Where the last call's arguments were, what ESP was when it returned, and
/// the word to point at the class argument (0: none).
unsigned *msvcp_args, *msvcp_esp;
unsigned msvcp_local_at, msvcp_local_from;
static void *msvcp_class_arg;
#define CLASS_ARG(p) msvcp_class_arg

// msvcp_invoke(target, ecx, words, n): copies the words to the stack, calls,
// and copies them back, as the callee may have changed a class argument.
u64 msvcp_invoke(void *target, unsigned ecx, unsigned *words, unsigned n);
void msvcp_enter(void);
__asm__(".text\n"
        ".globl _msvcp_invoke\n"
        "_msvcp_invoke:\n"
        "  pushl %ebp\n"
        "  movl %esp, %ebp\n"
        "  pushl %ebx\n"
        "  pushl %esi\n"
        "  pushl %edi\n"
        "  movl 20(%ebp), %ecx\n"
        "  movl 16(%ebp), %esi\n"
        "  leal (,%ecx,4), %eax\n"
        "  subl %eax, %esp\n"
        "  movl %esp, %ebx\n"
        "  movl %esp, %edi\n"
        "  cld\n"
        "  rep movsl\n"
        "  movl %ebx, _msvcp_args\n"
        "  movl _msvcp_local_at, %ecx\n"
        "  testl %ecx, %ecx\n"
        "  jz 1f\n"
        "  movl _msvcp_local_from, %eax\n"
        "  leal (%ebx,%eax,4), %eax\n"
        "  movl %eax, (%ebx,%ecx,4)\n"
        "1:\n"
        "  movl 12(%ebp), %ecx\n"
        "  call *8(%ebp)\n"
        "  movl %esp, _msvcp_esp\n"
        "  movl %ebx, %esp\n"
        "  movl 20(%ebp), %ecx\n"
        "  movl %ebx, %esi\n"
        "  movl 16(%ebp), %edi\n"
        "  rep movsl\n"
        "  leal -12(%ebp), %esp\n"
        "  popl %edi\n"
        "  popl %esi\n"
        "  popl %ebx\n"
        "  popl %ebp\n"
        "  ret\n"
        // A stub's `push descriptor; jmp`: msvcp_call(descriptor, arguments).
        ".globl _msvcp_enter\n"
        "_msvcp_enter:\n"
        "  leal 8(%esp), %eax\n"
        "  pushl %eax\n"
        "  pushl 4(%esp)\n"
        "  call _msvcp_call\n"
        "  addl $12, %esp\n"
        "  ret\n");

__attribute__((used)) u64 msvcp_call(const MsvcpCall *c, const unsigned *in) {
    unsigned words[32], n = 0, ecx = c->member ? in[0] : 0;
    unsigned at[8];
    msvcp_local_at = 0;
    for (int i = 0; i < c->argc; i++) {
        // The first FnN argument is 4 bytes, each other one 8.
        int k = i + c->member;
        const unsigned *slot = k ? in + 2 * k - 1 : in;
        at[i] = n;
        if (c->kind[i] == 'c') {
            const unsigned *from = (const unsigned *)slot[0];
            unsigned count = c->size[i] / 4;
            memcpy(words + n, from, c->size[i]);
            // A std::function that holds its callable itself: the copy does.
            if (c->size[i] == 40 && from[9] == (unsigned)from) {
                msvcp_local_from = n;
                msvcp_local_at = n + 9;
            }
            n += count;
        } else {
            words[n++] = slot[0];
            if (c->kind[i] == 'l')
                words[n++] = slot[1];
        }
    }
    u64 r = msvcp_invoke(c->target, ecx, words, n);
    if (msvcp_esp != msvcp_args + (c->member ? n : 0)) {
        printf("FAIL a call popped %d bytes of %u\n", (int)((char *)msvcp_esp - (char *)msvcp_args), 4 * n);
        msvcp_bad_pops++;
    }
    for (int i = 0; i < c->argc; i++)
        if (c->kind[i] == 'c') {
            int k = i + c->member;
            memcpy((void *)(k ? in + 2 * k - 1 : in)[0], words + at[i], c->size[i]);
            msvcp_class_arg = msvcp_args + at[i];
        }
    switch (c->result) {
    case 'v':
        return 0;
    case 'b':
        return (unsigned char)r;
    case 'h':
        return (unsigned short)r;
    case 'l':
        return r;
    default:
        return (unsigned)r;
    }
}

static int msvcp_is(const char *s, const char *word_) {
    size_t n = strlen(word_);
    return strncmp(s, word_, n) == 0 && !(s[n] >= 'a' && s[n] <= 'z');
}

/// A stub for `target`; `result` and `args` as exports.x86.tsv writes them.
static void *msvcp_stub(void *target, int member, const char *result, const char *args) {
    static char *room;
    static size_t used;
    if (!target)
        return NULL;
    if (!room)
        room = VirtualAlloc(NULL, 0x10000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    size_t need_ = ((sizeof(MsvcpCall) + 15) & ~15u) + 16;
    if (!room || used + need_ > 0x10000) {
        printf("FAIL no room for a stub\n");
        ExitProcess(2);
    }
    MsvcpCall *c = (MsvcpCall *)(room + used);
    unsigned char *code = (unsigned char *)room + used + need_ - 16;
    used += need_;
    c->target = target;
    c->member = member;
    c->result = msvcp_is(result, "void")   ? 'v'
                : msvcp_is(result, "byte") ? 'b'
                : msvcp_is(result, "half") ? 'h'
                : msvcp_is(result, "long") ? 'l'
                                           : 'w';
    while (*args && !strchr(")\r\n", *args)) {
        int i = c->argc++;
        c->kind[i] = msvcp_is(args, "long") || msvcp_is(args, "double") ? 'l' : 'w';
        if (*args >= '0' && *args <= '9') {
            c->kind[i] = 'c';
            c->size[i] = strtol(args, NULL, 10);
        }
        while (*args && !strchr(",)\r\n", *args))
            args++;
        if (*args == ',')
            args++;
    }
    unsigned d = (unsigned)c, to = (unsigned)msvcp_enter - (unsigned)(code + 10);
    code[0] = 0x68;
    memcpy(code + 1, &d, 4);
    code[5] = 0xE9;
    memcpy(code + 6, &to, 4);
    return code;
}

/// A stub from a signature `result(arguments)`.
static __attribute__((unused)) void *msvcp_signature(void *target, int member, const char *signature) {
    return msvcp_stub(target, member, signature, strchr(signature, '(') + 1);
}
#define VF(f, signature) msvcp_signature((void *)(f), 1, signature)
#define CF(f, signature) msvcp_signature((void *)(f), 0, signature)

/// The export with this x64 name: a stub for a C++ function, the address
/// itself for data and for a C name.
static void *msvcp_find(HMODULE dll, const char *name) {
    if (name[0] != '?')
        return (void *)GetProcAddress(dll, name);
    size_t n = strlen(name);
    for (const char *line = msvcp_names; line; line = strchr(line, '\n')) {
        line += *line == '\n';
        if (strncmp(line, name, n) != 0 || line[n] != '\t')
            continue;
        const char *x86 = line + n + 1, *kind = strchr(x86, '\t') + 1;
        const char *result = strchr(kind, '\t') + 1, *args = strchr(result, '\t') + 1;
        char buf[512];
        size_t len = kind - 1 - x86;
        if (len >= sizeof buf)
            return NULL;
        memcpy(buf, x86, len);
        buf[len] = 0;
        void *f = (void *)GetProcAddress(dll, buf);
        return strncmp(kind, "data", 4) == 0 ? f : msvcp_stub(f, strncmp(kind, "thiscall", 8) == 0, result, args);
    }
    return NULL;
}

#endif

/// The name in the thrown type's first type descriptor: image-relative on
/// x64 (`base` is the image), addresses on x86.
static __attribute__((unused)) const char *thrown_type_name(word info, word base) {
    if (sizeof(void *) == 4)
        base = 0;
    word cta = base + *(unsigned *)(info + 12);
    word ct = base + *(unsigned *)(cta + 4);
    word td = base + *(unsigned *)(ct + 4);
    return (const char *)(td + 2 * sizeof(void *));
}

/// A C++ exception's ExceptionInformation: no image base on x86.
#define CXX_PARAMETERS ((DWORD)AT(4, 3))

/// End the thread whose context this is: ExitThread(0), as if called.
static __attribute__((unused)) void leave_thread(CONTEXT *c) {
    word f = (word)GetProcAddress(GetModuleHandleA("kernel32.dll"), "ExitThread");
#ifdef _WIN64
    c->Rip = f;
    c->Rsp = (c->Rsp & ~(DWORD64)15) - 8;
    c->Rcx = 0;
#else
    c->Eip = f;
    c->Esp = (c->Esp & ~15u) - 8;
    ((unsigned *)c->Esp)[0] = 0;
    ((unsigned *)c->Esp)[1] = 0;
#endif
}

#endif
