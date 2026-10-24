// What a C++ test program statically linked against libc++, libc++abi and
// libunwind needs from a CRT, over kernel32 (D82): the CRT is M8. Include
// it once, in the program, after k32.h, and give the program a TLS
// directory (K32_TLS_DIRECTORY): libc++abi keeps its exception globals in
// thread_local storage, which needs `_tls_index`.
//
// Output functions write only their format string, to stderr: libunwind
// and libc++abi print with them only when something is already wrong
// (and the demangler, for float literals, formats nothing).

#include <stdarg.h>
#include <stddef.h>

extern "C" {

void *memcpy(void *dst, const void *src, size_t n) {
    unsigned char *d = (unsigned char *)dst;
    const unsigned char *s = (const unsigned char *)src;
    while (n--)
        *d++ = *s++;
    return dst;
}

void *memset(void *dst, int c, size_t n) {
    unsigned char *d = (unsigned char *)dst;
    while (n--)
        *d++ = (unsigned char)c;
    return dst;
}

void *memmove(void *dst, const void *src, size_t n) {
    unsigned char *d = (unsigned char *)dst;
    const unsigned char *s = (const unsigned char *)src;
    if (d < s)
        while (n--)
            *d++ = *s++;
    else
        while (n--)
            d[n] = s[n];
    return dst;
}

int memcmp(const void *a, const void *b, size_t n) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (; n; n--, x++, y++)
        if (*x != *y)
            return *x - *y;
    return 0;
}

// C++ declares memchr as overloads: define the C symbol under another name.
void *cxxrt_memchr(const void *p, int c, size_t n) __asm__("memchr");
void *cxxrt_memchr(const void *p, int c, size_t n) {
    const unsigned char *s = (const unsigned char *)p;
    for (; n; n--, s++)
        if (*s == (unsigned char)c)
            return (void *)s;
    return 0;
}

size_t strlen(const char *s) {
    size_t n = 0;
    while (s[n])
        n++;
    return n;
}

int strcmp(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return (unsigned char)*a - (unsigned char)*b;
}

void *malloc(size_t n) {
    return HeapAlloc(GetProcessHeap(), 0, n ? n : 1);
}

void *calloc(size_t count, size_t n) {
    if (n && count > (size_t)-1 / n)
        return 0;
    return HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, count * n ? count * n : 1);
}

void *realloc(void *p, size_t n) {
    if (!p)
        return malloc(n);
    return HeapReAlloc(GetProcessHeap(), 0, p, n ? n : 1);
}

void free(void *p) {
    if (p)
        HeapFree(GetProcessHeap(), 0, p);
}

__attribute__((noreturn)) void abort(void) {
    out_n("abort\n", 6);
    ExitProcess(3);
}

char *getenv(const char *name) {
    (void)name;
    return 0;
}

static void cxxrt_err(const char *s) {
    DWORD written;
    WriteFile(GetStdHandle(STD_ERROR_HANDLE), s, (DWORD)strlen(s), &written, 0);
}

int fflush(void *f) {
    (void)f;
    return 0;
}

int __mingw_vfprintf(void *f, const char *fmt, va_list ap) {
    (void)f;
    (void)ap;
    cxxrt_err(fmt);
    return 0;
}

int __mingw_fprintf(void *f, const char *fmt, ...) {
    (void)f;
    cxxrt_err(fmt);
    return 0;
}

/// Formats nothing: only the demangler uses it, for float literals.
int __mingw_snprintf(char *buf, size_t n, const char *fmt, ...) {
    (void)fmt;
    if (n)
        buf[0] = 0;
    return 0;
}

// The CRT functions libc++ imports (`__imp_` pointers).
static char cxxrt_stderr[64];

static void *cxxrt_iob(unsigned i) {
    (void)i;
    return cxxrt_stderr;
}

static void *cxxrt_aligned_malloc(size_t n, size_t align) {
    if (align < 16)
        align = 16;
    char *raw = (char *)malloc(n + align + 8);
    if (!raw)
        return 0;
    char *p = (char *)(((ULONG_PTR)raw + 8 + align - 1) & ~(ULONG_PTR)(align - 1));
    ((char **)p)[-1] = raw;
    return p;
}

static void cxxrt_aligned_free(void *p) {
    if (p)
        free(((char **)p)[-1]);
}

static void cxxrt_assert(const char *what, const char *file, unsigned line) {
    (void)file;
    (void)line;
    cxxrt_err(what);
    abort();
}

static ULONG_PTR cxxrt_beginthreadex(void *security, unsigned stack, void *start, void *arg, unsigned flags,
                                     unsigned *id) {
    (void)security, (void)stack, (void)start, (void)arg, (void)flags, (void)id;
    return 0;
}

void *__imp___acrt_iob_func = (void *)cxxrt_iob;
void *__imp__aligned_malloc = (void *)cxxrt_aligned_malloc;
void *__imp__aligned_free = (void *)cxxrt_aligned_free;
void *__imp__assert = (void *)cxxrt_assert;
void *__imp__beginthreadex = (void *)cxxrt_beginthreadex;

// Control Flow Guard's indirect-call check: call RAX, unchecked.
void cxxrt_icall(void);
__asm__(".text\n"
        ".globl cxxrt_icall\n"
        "cxxrt_icall:\n"
        "    jmp *%rax\n");
void *__guard_dispatch_icall_fptr = (void *)cxxrt_icall;

// The stack probe: touch each page from RSP down to RSP - RAX.
__asm__(".text\n"
        ".globl ___chkstk_ms\n"
        "___chkstk_ms:\n"
        "    push %rcx\n"
        "    push %rax\n"
        "    lea 24(%rsp), %rcx\n"
        "1:  cmp $0x1000, %rax\n"
        "    jb 2f\n"
        "    sub $0x1000, %rcx\n"
        "    orq $0, (%rcx)\n"
        "    sub $0x1000, %rax\n"
        "    jmp 1b\n"
        "2:  sub %rax, %rcx\n"
        "    orq $0, (%rcx)\n"
        "    pop %rax\n"
        "    pop %rcx\n"
        "    ret\n");
}
