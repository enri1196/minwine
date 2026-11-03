// level: kernel32-only
// link: vcruntime140_mem
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables
//
// M8b Task 12 (D164): vcruntime140.dll's memory and C SEH exports, imported
// directly (tests/guest-progs/vcruntime140_mem.def), checked by the program
// itself (D49) against the documented C and Win64 contracts:
// - memcpy, memmove, memset, memcmp and memchr: results and return values
//   for lengths 0 to 4096 at several alignments, guard bytes around every
//   destination, memmove's overlaps in both directions, memset's and
//   memchr's conversion of the value to unsigned char, memcmp's unsigned
//   sign, memchr stopping at the first match, and buffers that end exactly
//   at an inaccessible page (no byte past the length is touched; a length
//   of 0 touches nothing, even at that page);
// - the Win64 calling convention of each: RBX, RBP, RDI, RSI, R12 to R15
//   and XMM6 to XMM15 preserved, the direction flag clear on return (also
//   after memmove's backward copy), the result in RAX;
// - C SEH through vcruntime140's `__C_specific_handler`: the program's
//   unwind information names an import thunk that jumps through
//   vcruntime140's import slot, and that slot holds vcruntime140's
//   export; access violations inside memcpy, memset and memmove (read or
//   write, the address) caught by __except, a __finally run while
//   unwinding through vcruntime140's frame, the direction flag clear in
//   the handler, RaiseException, EXCEPTION_CONTINUE_SEARCH to an outer
//   handler, EXCEPTION_CONTINUE_EXECUTION;
// - the program's import table: these six names come from vcruntime140.dll
//   and from no other DLL, and each import slot equals GetProcAddress.
// Where our DLL lives and what it forwards to are minwine's ABI, checked by
// vcruntime140_image. It prints "FAIL <check>" for each check that does
// not hold and exits with the number of failures.

#include "k32.h"

typedef unsigned long long u64;
typedef unsigned char u8;

// vcruntime140's import slots. Calls go through them, so nothing is
// folded or inlined, and each slot holds the export's address.
extern void *(*__imp_memcpy)(void *, const void *, size_t);
extern void *(*__imp_memmove)(void *, const void *, size_t);
extern void *(*__imp_memset)(void *, int, size_t);
extern int (*__imp_memcmp)(const void *, const void *, size_t);
extern void *(*__imp_memchr)(const void *, int, size_t);
extern void *__imp___C_specific_handler;

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

/// `FAIL what a b` when `ok` is false: a check repeated over lengths and offsets.
static void expect2(const char *what, long long a, long long b, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out(" ");
        dec(a);
        out(" ");
        dec(b);
        out("\n");
        failures++;
    }
}

static int ieq(const char *a, const char *b) {
    for (;; a++, b++) {
        char x = *a >= 'A' && *a <= 'Z' ? *a + 32 : *a;
        char y = *b >= 'A' && *b <= 'Z' ? *b + 32 : *b;
        if (x != y)
            return 0;
        if (!x)
            return 1;
    }
}

static void fill(u8 *p, size_t n, u8 v) {
    for (size_t i = 0; i < n; i++)
        p[i] = v;
}

static void pattern(u8 *p, size_t n, unsigned seed) {
    for (size_t i = 0; i < n; i++)
        p[i] = (u8)(seed + i * 7 + (i >> 8));
}

static int equal(const u8 *a, const u8 *b, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static int all(const u8 *p, size_t n, u8 v) {
    for (size_t i = 0; i < n; i++)
        if (p[i] != v)
            return 0;
    return 1;
}

static int sign(int v) {
    return v < 0 ? -1 : v > 0;
}

static const size_t lens[] = {0, 1, 2, 3, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 255, 256, 1000, 4095, 4096};
#define NLENS (sizeof lens / sizeof lens[0])

#define GUARD 16
static u8 src[4096 + 64], dst[4096 + 64], want[4096 + 64];

// --------------------------------------------------------------- memcpy

static void test_memcpy(void) {
    static const int soffs[] = {0, 1, 7}, doffs[] = {0, 3, 8};
    for (size_t l = 0; l < NLENS; l++)
        for (int s = 0; s < 3; s++)
            for (int d = 0; d < 3; d++) {
                size_t n = lens[l];
                pattern(src, sizeof src, 11 + s);
                fill(dst, sizeof dst, 0xEE);
                u8 *to = dst + GUARD + doffs[d];
                void *r = __imp_memcpy(to, src + soffs[s], n);
                expect2("memcpy returns the destination", (long long)n, s * 3 + d, r == to);
                expect2("memcpy copies", (long long)n, s * 3 + d, equal(to, src + soffs[s], n));
                expect2("memcpy leaves the bytes before", (long long)n, s * 3 + d, all(dst, GUARD + doffs[d], 0xEE));
                expect2("memcpy leaves the bytes after", (long long)n, s * 3 + d,
                        all(to + n, sizeof dst - (GUARD + doffs[d] + n), 0xEE));
            }
}

// --------------------------------------------------------------- memmove

static u8 mbuf[16384], mwant[16384], mtmp[4096];

static void test_memmove(void) {
    for (size_t l = 0; l < NLENS; l++) {
        long long n = (long long)lens[l];
        long long deltas[] = {-17, -8, -1, 0, 1, 8, 17, n, -n, n - 1, 1 - n};
        for (int k = 0; k < (int)(sizeof deltas / sizeof deltas[0]); k++) {
            u8 *from = mbuf + 5000;
            u8 *to = from + deltas[k];
            pattern(mbuf, sizeof mbuf, 3 + k);
            // What memmove must leave: the source as it was, copied over the
            // destination; every other byte unchanged.
            for (long long i = 0; i < n; i++)
                mtmp[i] = from[i];
            for (size_t i = 0; i < sizeof mbuf; i++)
                mwant[i] = mbuf[i];
            for (long long i = 0; i < n; i++)
                mwant[5000 + deltas[k] + i] = mtmp[i];
            void *r = __imp_memmove(to, from, (size_t)n);
            expect2("memmove returns the destination", n, deltas[k], r == to);
            expect2("memmove result", n, deltas[k], equal(mbuf, mwant, sizeof mbuf));
        }
    }
}

// --------------------------------------------------------------- memset

static void test_memset(void) {
    static const int values[] = {0, 0x5A, 0xFF, -1, 0x1A5, 0x80, (int)0x80000000, 0x7FFFFF00};
    static const u8 bytes[] = {0, 0x5A, 0xFF, 0xFF, 0xA5, 0x80, 0x00, 0x00};
    for (size_t l = 0; l < NLENS; l++)
        for (int v = 0; v < 8; v++)
            for (int off = 0; off < 2; off++) {
                size_t n = lens[l];
                fill(dst, sizeof dst, 0xEE);
                u8 *to = dst + GUARD + off * 5;
                void *r = __imp_memset(to, values[v], n);
                expect2("memset returns the destination", (long long)n, v, r == to);
                expect2("memset fills with the unsigned char", (long long)n, v, all(to, n, bytes[v]));
                expect2("memset leaves the bytes before", (long long)n, v, all(dst, GUARD + off * 5, 0xEE));
                expect2("memset leaves the bytes after", (long long)n, v,
                        all(to + n, sizeof dst - (GUARD + off * 5 + n), 0xEE));
            }
}

// --------------------------------------------------------------- memcmp

static void test_memcmp(void) {
    for (size_t l = 0; l < NLENS; l++) {
        size_t n = lens[l];
        pattern(src, n + 8, 5);
        pattern(dst, n + 8, 5);
        dst[n] ^= 0x40; // past the length: never compared
        expect2("memcmp of equal bytes", (long long)n, 0, __imp_memcmp(src, dst, n) == 0);
        if (n == 0)
            continue;
        dst[n - 1] = (u8)(src[n - 1] + 1);
        if (dst[n - 1] == 0) {
            dst[n - 1] = 1;
            src[n - 1] = 0;
        }
        expect2("memcmp last byte less", (long long)n, 0, sign(__imp_memcmp(src, dst, n)) == -1);
        expect2("memcmp last byte greater", (long long)n, 0, sign(__imp_memcmp(dst, src, n)) == 1);
        pattern(dst, n, 5);
        pattern(src, n, 5);
        src[0] = 0x80;
        dst[0] = 0x7F;
        if (n > 1)
            dst[n - 1] ^= 0xFF; // after the first difference: does not decide
        expect2("memcmp compares unsigned chars", (long long)n, 0, sign(__imp_memcmp(src, dst, n)) == 1);
        expect2("memcmp compares unsigned chars (reversed)", (long long)n, 0, sign(__imp_memcmp(dst, src, n)) == -1);
    }
    u8 a = 0x00, b = 0xFF;
    expect("memcmp 0x00 below 0xFF", sign(__imp_memcmp(&a, &b, 1)) == -1);
    expect("memcmp of length 0 with different bytes", __imp_memcmp(&a, &b, 0) == 0);
    expect("memcmp of a buffer with itself", __imp_memcmp(src, src, 4096) == 0);
}

// --------------------------------------------------------------- memchr

static void test_memchr(void) {
    pattern(src, 4096, 1);
    for (size_t i = 0; i < 4096; i++)
        if (src[i] == 0x41)
            src[i] = 0x42;
    src[100] = 0x41;
    src[200] = 0x41;
    expect("memchr finds the first match", __imp_memchr(src, 0x41, 4096) == src + 100);
    expect("memchr converts the value to unsigned char", __imp_memchr(src, 0x141, 4096) == src + 100);
    expect("memchr converts a negative value", __imp_memchr(src, (int)0xFFFFFF41, 4096) == src + 100);
    expect("memchr match at the last byte", __imp_memchr(src + 1, 0x41, 100) == src + 100);
    expect("memchr match just past the length", __imp_memchr(src + 1, 0x41, 99) == 0);
    expect("memchr of length 0", __imp_memchr(src + 100, 0x41, 0) == 0);
    expect("memchr match at the first byte", __imp_memchr(src + 200, 0x41, 1) == src + 200);
    fill(dst, 64, 0x11);
    expect("memchr not found", __imp_memchr(dst, 0x12, 64) == 0);
    dst[63] = 0;
    expect("memchr of NUL", __imp_memchr(dst, 0, 64) == dst + 63);
    dst[10] = 0xFF;
    expect("memchr of -1", __imp_memchr(dst, -1, 64) == dst + 10);
    for (size_t l = 1; l < NLENS; l++) {
        size_t n = lens[l];
        fill(dst, n, 0x33);
        dst[n - 1] = 0x34;
        expect2("memchr finds the last byte", (long long)n, 0, __imp_memchr(dst, 0x34, n) == dst + n - 1);
        expect2("memchr stops at the length", (long long)n, 0, __imp_memchr(dst, 0x34, n - 1) == 0);
    }
}

// ---------------------------------------------------- the page boundary

static u8 *page;     // two read-write pages
static u8 *edge;     // the inaccessible page right after them
#define PAGE 4096

static void test_edges(void) {
    static const size_t ns[] = {1, 2, 7, 16, 17, 64, 4095, 4096};
    pattern(src, 4096, 9);
    for (int i = 0; i < (int)(sizeof ns / sizeof ns[0]); i++) {
        size_t n = ns[i];
        u8 *at = edge - n;
        pattern(page, 2 * PAGE, 21);
        expect2("memcpy to the page end", (long long)n, 0, __imp_memcpy(at, src, n) == at && equal(at, src, n));
        expect2("memcpy from the page end", (long long)n, 0, __imp_memcpy(dst, at, n) == dst && equal(dst, at, n));
        expect2("memset to the page end", (long long)n, 0, __imp_memset(at, 0x6C, n) == at && all(at, n, 0x6C));
        expect2("memcmp to the page end", (long long)n, 0, __imp_memcmp(at, at, n) == 0);
        // Overlapping moves of the last n bytes by d: forward (the
        // destination ends at the page end) and backward (the source does).
        size_t d = n < 2 ? 0 : n / 4 ? n / 4 : 1, m = n - d;
        pattern(page, 2 * PAGE, 23);
        for (size_t j = 0; j < m; j++)
            want[j] = at[j];
        expect2("memmove forward to the page end", (long long)n, 0,
                __imp_memmove(at + d, at, m) == at + d && equal(at + d, want, m));
        for (size_t j = 0; j < m; j++)
            want[j] = at[d + j];
        expect2("memmove backward from the page end", (long long)n, 0,
                __imp_memmove(at, at + d, m) == at && equal(at, want, m));
        fill(at, n, 0x5C);
        edge[-1] = 0x5D;
        expect2("memchr stops at a match on the last readable byte", (long long)n, 0,
                __imp_memchr(at, 0x5D, (size_t)1 << 20) == edge - 1);
    }
    // A match on the last readable byte, with a count far past it.
    fill(edge - 64, 64, 0);
    edge[-1] = 0x77;
    expect("memchr stops at the last readable byte", __imp_memchr(edge - 64, 0x77, (size_t)1 << 40) == edge - 1);
    // Length 0 at the first inaccessible byte touches nothing.
    expect("memcpy of 0 bytes to the inaccessible page", __imp_memcpy(edge, src, 0) == edge);
    expect("memcpy of 0 bytes from the inaccessible page", __imp_memcpy(dst, edge, 0) == dst);
    expect("memmove of 0 bytes at the inaccessible page", __imp_memmove(edge, edge - 8, 0) == edge);
    expect("memset of 0 bytes at the inaccessible page", __imp_memset(edge, 1, 0) == edge);
    expect("memcmp of 0 bytes at the inaccessible page", __imp_memcmp(edge, src, 0) == 0);
    expect("memchr of 0 bytes at the inaccessible page", __imp_memchr(edge, 0, 0) == 0);
}

// ---------------------------------------------------- calling convention

// Callee-saved values loaded before each call (RBX, RBP, RDI, RSI, R12 to
// R15), and XMM6 to XMM15 with both halves XMM_BASE + index.
#define GPR0 0x1111111111111111
#define GPR1 0x2222222222222222
#define GPR2 0x3333333333333333
#define GPR3 0x4444444444444444
#define GPR4 0x5555555555555555
#define GPR5 0x6666666666666666
#define GPR6 0x7777777777777777
#define GPR7 0x0888888888888888
#define XMM_BASE 0x0A5A5A5A5A5A5A50
#define STR_(x) #x
#define STR(x) STR_(x)

struct cc_state {
    u64 ret;      // RAX after the call
    u64 gpr[8];   // RBX, RBP, RDI, RSI, R12 to R15 after the call
    u64 flags;    // RFLAGS after the call
    u64 xmm[20];  // XMM6 to XMM15 after the call, two halves each
};

/// Call `fn(a, b, c)` with the callee-saved registers set to the values
/// above, record them after the call in `*s`, and restore the caller's.
u64 cc_call(const void *fn, u64 a, u64 b, u64 c, struct cc_state *s);

#define XMM_SET(n) "movq xmm" #n ", rax\n punpcklqdq xmm" #n ", xmm" #n "\n inc rax\n"
#define XMM_SAVE(n, off) "movdqa [rsp + " #off "], xmm" #n "\n"
#define XMM_LOAD(n, off) "movdqa xmm" #n ", [rsp + " #off "]\n"
#define XMM_OUT(n, off) "movdqu [r11 + " #off "], xmm" #n "\n"

__asm__(".intel_syntax noprefix\n"
        ".text\n"
        ".globl cc_call\n"
        ".def cc_call; .scl 2; .type 32; .endef\n"
        "cc_call:\n"
        " push rbx\n push rbp\n push rdi\n push rsi\n push r12\n push r13\n push r14\n push r15\n"
        " sub rsp, 200\n"
        " mov rax, [rsp + 304]\n"
        " mov [rsp + 192], rax\n"
        XMM_SAVE(6, 32) XMM_SAVE(7, 48) XMM_SAVE(8, 64) XMM_SAVE(9, 80) XMM_SAVE(10, 96)
        XMM_SAVE(11, 112) XMM_SAVE(12, 128) XMM_SAVE(13, 144) XMM_SAVE(14, 160) XMM_SAVE(15, 176)
        " mov r10, rcx\n mov rcx, rdx\n mov rdx, r8\n mov r8, r9\n"
        " movabs rbx, " STR(GPR0) "\n"
        " movabs rbp, " STR(GPR1) "\n"
        " movabs rdi, " STR(GPR2) "\n"
        " movabs rsi, " STR(GPR3) "\n"
        " movabs r12, " STR(GPR4) "\n"
        " movabs r13, " STR(GPR5) "\n"
        " movabs r14, " STR(GPR6) "\n"
        " movabs r15, " STR(GPR7) "\n"
        " movabs rax, " STR(XMM_BASE) "\n"
        XMM_SET(6) XMM_SET(7) XMM_SET(8) XMM_SET(9) XMM_SET(10)
        XMM_SET(11) XMM_SET(12) XMM_SET(13) XMM_SET(14) XMM_SET(15)
        " call r10\n"
        " mov r11, [rsp + 192]\n"
        " mov [r11], rax\n"
        " mov [r11 + 8], rbx\n mov [r11 + 16], rbp\n mov [r11 + 24], rdi\n mov [r11 + 32], rsi\n"
        " mov [r11 + 40], r12\n mov [r11 + 48], r13\n mov [r11 + 56], r14\n mov [r11 + 64], r15\n"
        " pushfq\n pop r10\n mov [r11 + 72], r10\n cld\n"
        XMM_OUT(6, 80) XMM_OUT(7, 96) XMM_OUT(8, 112) XMM_OUT(9, 128) XMM_OUT(10, 144)
        XMM_OUT(11, 160) XMM_OUT(12, 176) XMM_OUT(13, 192) XMM_OUT(14, 208) XMM_OUT(15, 224)
        XMM_LOAD(6, 32) XMM_LOAD(7, 48) XMM_LOAD(8, 64) XMM_LOAD(9, 80) XMM_LOAD(10, 96)
        XMM_LOAD(11, 112) XMM_LOAD(12, 128) XMM_LOAD(13, 144) XMM_LOAD(14, 160) XMM_LOAD(15, 176)
        " add rsp, 200\n"
        " pop r15\n pop r14\n pop r13\n pop r12\n pop rsi\n pop rdi\n pop rbp\n pop rbx\n"
        " ret\n"
        ".att_syntax prefix\n");

static void cc_check(const char *name, const void *fn, u64 a, u64 b, u64 c, u64 want) {
    static const u64 gpr[8] = {GPR0, GPR1, GPR2, GPR3, GPR4, GPR5, GPR6, GPR7};
    static const char *const regs[8] = {"rbx", "rbp", "rdi", "rsi", "r12", "r13", "r14", "r15"};
    struct cc_state s;
    u64 r = cc_call(fn, a, b, c, &s);
    if (r != want || s.ret != want) {
        out("FAIL ");
        out(name);
        out(" result in rax\n");
        failures++;
    }
    for (int i = 0; i < 8; i++)
        if (s.gpr[i] != gpr[i]) {
            out("FAIL ");
            out(name);
            out(" preserves ");
            out(regs[i]);
            out("\n");
            failures++;
        }
    for (int i = 0; i < 10; i++)
        if (s.xmm[2 * i] != XMM_BASE + (u64)i || s.xmm[2 * i + 1] != XMM_BASE + (u64)i) {
            out("FAIL ");
            out(name);
            out(" preserves xmm");
            dec(6 + i);
            out("\n");
            failures++;
        }
    if (s.flags & 0x400) {
        out("FAIL ");
        out(name);
        out(" returns with the direction flag clear\n");
        failures++;
    }
}

static void test_calling_convention(void) {
    pattern(src, 4096, 4);
    cc_check("memcpy", (const void *)__imp_memcpy, (u64)dst, (u64)src, 100, (u64)dst);
    cc_check("memmove backward", (const void *)__imp_memmove, (u64)(mbuf + 10), (u64)mbuf, 300, (u64)(mbuf + 10));
    cc_check("memmove forward", (const void *)__imp_memmove, (u64)mbuf, (u64)(mbuf + 10), 300, (u64)mbuf);
    cc_check("memset", (const void *)__imp_memset, (u64)dst, 0x41, 333, (u64)dst);
    cc_check("memcmp", (const void *)__imp_memcmp, (u64)dst, (u64)dst, 333, 0);
    dst[200] = 0x99;
    cc_check("memchr", (const void *)__imp_memchr, (u64)dst, 0x99, 333, (u64)(dst + 200));
}

// --------------------------------------------------------------- C SEH

static volatile DWORD seen_code;
static volatile ULONG_PTR seen_info[2];
static volatile DWORD seen_params;
static volatile void *seen_address;
static volatile int order[8], norder;

static void note(int step) {
    if (norder < 8)
        order[norder++] = step;
}

static int filter(EXCEPTION_POINTERS *ep, int verdict) {
    EXCEPTION_RECORD *r = ep->ExceptionRecord;
    seen_code = r->ExceptionCode;
    seen_params = r->NumberParameters;
    seen_info[0] = r->NumberParameters > 0 ? r->ExceptionInformation[0] : ~0ull;
    seen_info[1] = r->NumberParameters > 1 ? r->ExceptionInformation[1] : ~0ull;
    seen_address = r->ExceptionAddress;
    note(1);
    return verdict;
}

static u8 *vcrt_base;
static u64 vcrt_size;

static int in_vcrt(const volatile void *p) {
    return (const u8 *)p >= vcrt_base && (const u8 *)p < vcrt_base + vcrt_size;
}

static u64 flags_now(void) {
    u64 f;
    __asm__ volatile("pushfq\n\tpopq %0" : "=r"(f));
    return f;
}

__attribute__((noinline)) static int seh_memcpy_read(void) {
    int caught = 0;
    __try {
        __imp_memcpy(dst, edge, 16);
    } __except (filter(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        caught = 1;
    }
    return caught;
}

__attribute__((noinline)) static int seh_memset_write(void) {
    int caught = 0;
    __try {
        __imp_memset(edge, 0, 16);
    } __except (filter(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        caught = 1;
    }
    return caught;
}

/// A backward memmove that runs into the inaccessible page, inside a
/// __finally inside an __except: the filter, then the __finally while
/// unwinding through vcruntime140's frame, then the handler.
__attribute__((noinline)) static void memmove_into_edge(void) {
    __try {
        __imp_memmove(edge - 8, edge - 16, 16);
        note(9);
    } __finally {
        note(2);
    }
}

static volatile u64 handler_flags;

__attribute__((noinline)) static int seh_memmove_finally(void) {
    int caught = 0;
    norder = 0;
    __try {
        memmove_into_edge();
    } __except (filter(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        handler_flags = flags_now();
        note(3);
        caught = 1;
    }
    return caught;
}

__attribute__((noinline)) static void raise_it(DWORD c, DWORD f) {
    ULONG_PTR args[2] = {0x1234, 0x5678};
    RaiseException(c, f, 2, args);
}

__attribute__((noinline)) static int seh_nested(void) {
    int outer = 0;
    __try {
        __try {
            raise_it(0xE0000012, 0);
        } __except (filter(GetExceptionInformation(), EXCEPTION_CONTINUE_SEARCH)) {
            note(8);
        }
    } __except (filter(GetExceptionInformation(), EXCEPTION_EXECUTE_HANDLER)) {
        outer = 1;
    }
    return outer;
}

static volatile int resumed;

__attribute__((noinline)) static int seh_continue(void) {
    int handled = 0;
    __try {
        raise_it(0xE0000013, 0);
        resumed = 1;
    } __except (filter(GetExceptionInformation(), EXCEPTION_CONTINUE_EXECUTION)) {
        handled = 1;
    }
    return handled;
}

__attribute__((noinline)) static int seh_finally_normal(void) {
    int ran = 0;
    __try {
        __imp_memset(dst, 0, 8);
    } __finally {
        ran = 1;
    }
    return ran;
}

/// The language handler in `fn`'s unwind information: an import thunk
/// `jmp [rip + disp32]` whose slot is vcruntime140's `__C_specific_handler`.
static void handler_of(const char *name, void *fn) {
    DWORD64 base = 0;
    PRUNTIME_FUNCTION rf = RtlLookupFunctionEntry((DWORD64)fn, &base, 0);
    expect(name, rf != 0);
    if (!rf)
        return;
    const u8 *ui = (const u8 *)(base + rf->UnwindData);
    // Chained entries point at their primary; these functions have none.
    int flags = ui[0] >> 3;
    expect("the __try function has an exception handler", (flags & UNW_FLAG_EHANDLER) != 0);
    unsigned codes = ui[2];
    const DWORD *handler_rva = (const DWORD *)(ui + 4 + 2 * ((codes + 1) & ~1u));
    const u8 *thunk = (const u8 *)(base + *handler_rva);
    expect("the handler is an import thunk", thunk[0] == 0xFF && thunk[1] == 0x25);
    if (thunk[0] != 0xFF || thunk[1] != 0x25)
        return;
    int disp = *(const int *)(thunk + 2);
    void **slot = (void **)(thunk + 6 + disp);
    expect("the handler's thunk jumps through vcruntime140's import slot", slot == &__imp___C_specific_handler);
}

static void test_seh(void) {
    handler_of("memcpy's __try has unwind information", (void *)seh_memcpy_read);
    handler_of("memmove's __try has unwind information", (void *)seh_memmove_finally);
    handler_of("the nested __try has unwind information", (void *)seh_nested);

    seen_code = 0;
    expect("an access violation in memcpy is caught", seh_memcpy_read());
    expect("  its code", seen_code == EXCEPTION_ACCESS_VIOLATION);
    expect("  a read", seen_params == 2 && seen_info[0] == 0);
    expect("  at the first inaccessible byte", seen_info[1] == (ULONG_PTR)edge);
    expect("  raised in vcruntime140", in_vcrt(seen_address));

    seen_code = 0;
    expect("an access violation in memset is caught", seh_memset_write());
    expect("  its code", seen_code == EXCEPTION_ACCESS_VIOLATION);
    expect("  a write", seen_params == 2 && seen_info[0] == 1);
    expect("  at the first inaccessible byte", seen_info[1] == (ULONG_PTR)edge);
    expect("  raised in vcruntime140", in_vcrt(seen_address));

    seen_code = 0;
    expect("an access violation in a backward memmove is caught", seh_memmove_finally());
    expect("  its code", seen_code == EXCEPTION_ACCESS_VIOLATION);
    expect("  a write", seen_params == 2 && seen_info[0] == 1);
    expect("  raised in vcruntime140", in_vcrt(seen_address));
    expect("  filter, __finally, handler in that order", norder == 3 && order[0] == 1 && order[1] == 2 && order[2] == 3);
    expect("  the direction flag is clear in the handler", (handler_flags & 0x400) == 0);
    expect("  the direction flag is clear after it", (flags_now() & 0x400) == 0);

    norder = 0;
    expect("EXCEPTION_CONTINUE_SEARCH reaches the outer handler", seh_nested());
    expect("  both filters ran, no inner handler", norder == 2 && order[0] == 1 && order[1] == 1);
    expect("  RaiseException's code and arguments",
           seen_code == 0xE0000012 && seen_params == 2 && seen_info[0] == 0x1234 && seen_info[1] == 0x5678);

    resumed = 0;
    expect("EXCEPTION_CONTINUE_EXECUTION does not run the handler", !seh_continue());
    expect("  execution resumes after RaiseException", resumed == 1);

    expect("__finally runs on the normal path", seh_finally_normal());
}

// ----------------------------------------------------- the import table

static const char *const names[6] = {"__C_specific_handler", "memchr", "memcmp", "memcpy", "memmove", "memset"};

static void test_imports(void) {
    u8 *exe = (u8 *)GetModuleHandleA(0);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(exe + ((IMAGE_DOS_HEADER *)exe)->e_lfanew);
    IMAGE_DATA_DIRECTORY *dir = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    IMAGE_IMPORT_DESCRIPTOR *d = (IMAGE_IMPORT_DESCRIPTOR *)(exe + dir->VirtualAddress);
    int found[6] = {0}, elsewhere = 0, other = 0, vcrt_descriptors = 0;
    void **slot_of[6] = {0};
    for (; d->Name; d++) {
        int is_vcrt = ieq((const char *)(exe + d->Name), "vcruntime140.dll");
        vcrt_descriptors += is_vcrt;
        u64 *names_rva = (u64 *)(exe + (d->OriginalFirstThunk ? d->OriginalFirstThunk : d->FirstThunk));
        void **iat = (void **)(exe + d->FirstThunk);
        for (int i = 0; names_rva[i]; i++) {
            if (names_rva[i] >> 63) {
                other += is_vcrt;
                continue;
            }
            const char *n = (const char *)(exe + (DWORD)names_rva[i] + 2);
            int k = -1;
            for (int j = 0; j < 6; j++)
                if (ieq(n, names[j]))
                    k = j;
            if (k >= 0 && is_vcrt) {
                found[k]++;
                slot_of[k] = &iat[i];
            } else if (k >= 0) {
                elsewhere++;
            } else if (is_vcrt) {
                other++;
            }
        }
    }
    expect("one vcruntime140.dll import descriptor", vcrt_descriptors == 1);
    for (int j = 0; j < 6; j++)
        expect2(names[j], j, found[j], found[j] == 1);
    expect("no other DLL supplies these names", elsewhere == 0);
    expect("nothing else imported from vcruntime140", other == 0);
    expect("__C_specific_handler's import slot", slot_of[0] == &__imp___C_specific_handler);
    expect("memcpy's import slot", slot_of[3] == (void **)&__imp_memcpy);

    HMODULE vcrt = GetModuleHandleA("vcruntime140.dll");
    expect("vcruntime140.dll is loaded", vcrt != 0);
    if (!vcrt)
        return;
    vcrt_base = (u8 *)vcrt;
    IMAGE_NT_HEADERS64 *vnt = (IMAGE_NT_HEADERS64 *)(vcrt_base + ((IMAGE_DOS_HEADER *)vcrt_base)->e_lfanew);
    vcrt_size = vnt->OptionalHeader.SizeOfImage;
    for (int j = 0; j < 6; j++)
        expect2("import slot equals GetProcAddress", j, 0,
                slot_of[j] && *slot_of[j] == (void *)GetProcAddress(vcrt, names[j]));
    expect("the mem functions are vcruntime140's code", in_vcrt((void *)__imp_memcpy) && in_vcrt((void *)__imp_memmove) &&
                                                         in_vcrt((void *)__imp_memset) && in_vcrt((void *)__imp_memcmp) &&
                                                         in_vcrt((void *)__imp_memchr));
}

void entry(void) {
    page = VirtualAlloc(0, 3 * PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    expect("pages allocated", page != 0);
    if (!page)
        ExitProcess(1);
    edge = page + 2 * PAGE;
    expect("the guard page made inaccessible", VirtualProtect(edge, PAGE, PAGE_NOACCESS, &old));

    test_imports();
    test_memcpy();
    test_memmove();
    test_memset();
    test_memcmp();
    test_memchr();
    test_edges();
    test_calling_convention();
    test_seh();

    out(failures ? "failures\n" : "all checks passed\n");
    ExitProcess(failures);
}
