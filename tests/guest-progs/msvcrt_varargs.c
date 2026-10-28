// level: kernel32-only
// link: msvcrt_state
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 08 (D103, D119): msvcrt's variadic exports, which are assembly
// thunks spilling the four argument registers to the home area. sprintf,
// fprintf and sscanf with integers, doubles, strings and pointers mixed
// in every argument position, floating values in the register slots
// (Win64 passes them in both registers), more arguments than register
// slots, odd and even numbers of stack arguments, and values in
// callee-saved general and XMM registers that must survive the call; and
// the va_list entry points vfprintf, _vsnprintf (truncation, the exact
// fit without a NUL, the NULL size query) and _vscprintf, reached through
// this program's own variadic functions.

#include <stdarg.h>

#include "k32.h"

typedef struct iobuf MFILE;

__declspec(dllimport) int __cdecl sprintf(char *, const char *, ...);
__declspec(dllimport) int __cdecl fprintf(MFILE *, const char *, ...);
__declspec(dllimport) int __cdecl sscanf(const char *, const char *, ...);
__declspec(dllimport) int __cdecl vfprintf(MFILE *, const char *, va_list);
__declspec(dllimport) int __cdecl _vsnprintf(char *, size_t, const char *, va_list);
__declspec(dllimport) int __cdecl _vscprintf(const char *, va_list);
__declspec(dllimport) MFILE *__cdecl fopen(const char *, const char *);
__declspec(dllimport) int __cdecl fclose(MFILE *);
__declspec(dllimport) char *__cdecl fgets(char *, int, MFILE *);
int __cdecl remove(const char *);

static char buf[512];

static void line(const char *label, int r) {
    out(label);
    out(" ");
    dec(r);
    out(" [");
    out(buf);
    out("]\n");
}

static void mixed(void) {
    line("ints", sprintf(buf, "%d %i %u %x %X %o %c %%", -5, 6, 7u, 255, 255, 8, 'q'));
    line("floats first", sprintf(buf, "%f %f %e %g", 1.5, -2.25, 1e10, 0.0001));
    line("mixed", sprintf(buf, "%s %.2f %d %e %c %g %lld %.3f %x %5.1f|%-6s|%+d", "str", 3.14159, 42, -6.5e-7, 'Z',
                          123456789.0, -9000000000LL, 2.0 / 3, 0xbeef, 9.96, "left", 17));
    line("twenty", sprintf(buf, "%d %d %d %d %d %d %d %d %d %d %f %f %f %f %f %f %f %f %f %f", 1, 2, 3, 4, 5, 6, 7, 8,
                           9, 10, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0));
    line("odd stack", sprintf(buf, "%d %d %d", 1, 2, 3));
    line("even stack", sprintf(buf, "%d %d %d %d", 1, 2, 3, 4));
    line("star", sprintf(buf, "[%*d|%-*d|%.*f|%*.*e]", 6, 42, 5, 7, 2, 3.14159, 12, 3, 31415.9));
    line("sizes", sprintf(buf, "%I64d %I64x %lld %hd %hhx %ld %I32d", -1LL, 0x123456789abLL, 123456789012345LL,
                          70000, 0x1ff, 2147483647L, -2));
    line("pointer", sprintf(buf, "%p %p", (void *)0x1234, (void *)0));
    line("strings", sprintf(buf, "[%s|%10s|%-10s|%.3s|%S|%c%c]", "abc", "right", "left", "truncate", L"wide", 'a', 'b'));
    line("null string", sprintf(buf, "[%s]", (char *)0));
    line("empty", sprintf(buf, ""));
}

// Values held in callee-saved registers (RBX, RSI, RDI, R12 to R15, XMM6
// to XMM15 at -O1) across the call, checked against fresh loads after it.
static volatile long long seed_i = 3;
static volatile double seed_f = 1.25;

static int __attribute__((noinline)) kept(void) {
    long long a = seed_i * 11, b = seed_i * 13, c = seed_i * 17, d = seed_i * 19;
    long long e = seed_i * 23, f = seed_i * 29, g = seed_i * 31;
    double x = seed_f * 3, y = seed_f * 5, z = seed_f * 7, w = seed_f * 9, v = seed_f * 11;
    sprintf(buf, "%d %f %d %f %d %f %d %f", 1, 1.0, 2, 2.0, 3, 3.0, 4, 4.0);
    return a == seed_i * 11 && b == seed_i * 13 && c == seed_i * 17 && d == seed_i * 19 && e == seed_i * 23 &&
           f == seed_i * 29 && g == seed_i * 31 && x == seed_f * 3 && y == seed_f * 5 && z == seed_f * 7 &&
           w == seed_f * 9 && v == seed_f * 11;
}

static void scanning(void) {
    int a = 0, b = 0, n = 0;
    unsigned x = 0;
    long long big = 0;
    double d = 0;
    float f = 0;
    char s[16] = {0}, c = 0, set[16] = {0};
    int r = sscanf("  -12 0x1F ff 3.5e2 2.25 word ! abc123 9876543210", "%d %i %x %lf %f %15s %c %[a-z]%*d %I64d%n",
                   &a, &b, &x, &d, &f, s, &c, set, &big, &n);
    out("sscanf ");
    dec(r);
    sprintf(buf, " a=%d b=%d x=%x d=%g f=%g s=%s c=%c set=%s big=%I64d n=%d", a, b, x, d, (double)f, s, c, set, big, n);
    out(buf);
    out("\n");
    out("sscanf empty ");
    dec(sscanf("", "%d", &a));
    out("\nsscanf no match ");
    dec(sscanf("abc", "%d", &a));
    out("\nsscanf literal ");
    a = b = 0;
    dec(sscanf("7,8", "%d,%d", &a, &b));
    out(" ");
    dec(a + b);
    out("\n");
}

static int vsn(char *dst, size_t n, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = _vsnprintf(dst, n, fmt, ap);
    va_end(ap);
    return r;
}

static int vsc(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = _vscprintf(fmt, ap);
    va_end(ap);
    return r;
}

static int vfp(MFILE *f, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = vfprintf(f, fmt, ap);
    va_end(ap);
    return r;
}

static void va_lists(void) {
    char small[8];
    for (int i = 0; i < 8; i++)
        small[i] = '#';
    int r = vsn(small, 5, "%s-%d", "abcdef", 1);
    out("_vsnprintf short ");
    dec(r);
    out(" ");
    out_n(small, 6);
    out("\n");
    r = vsn(small, 4, "%d%d", 12, 34);
    out("_vsnprintf exact ");
    dec(r);
    out(" ");
    out_n(small, 5);
    out("\n");
    r = vsn(small, 8, "%c%.1f", 'v', 2.5);
    out("_vsnprintf fits ");
    dec(r);
    out(" ");
    out(small);
    out("\n");
    out("_vsnprintf size query ");
    dec(vsn(0, 0, "%s %d %f", "query", 12345, 1.0));
    out("\n_vscprintf ");
    dec(vsc("%s %d %e %d %d %d", "count", 1, 2.0, 3, 4, 5));
    out("\n");
}

static void files(void) {
    MFILE *f = fopen("varargs.txt", "w");
    out("fprintf ");
    dec(fprintf(f, "%s|%d|%.2f|%c|%lld|%e|%x|%s\n", "file", -1, 0.125, 'k', 1LL << 40, 1.0 / 3, 0xabc, "end"));
    out("\nvfprintf ");
    dec(vfp(f, "%d %f %s %d %d %d\n", 9, 0.5, "va", 1, 2, 3));
    out("\n");
    fclose(f);
    f = fopen("varargs.txt", "r");
    char l[128];
    while (fgets(l, sizeof l, f)) {
        out("read: ");
        out(l);
    }
    fclose(f);
    remove("varargs.txt");
}

void entry(void) {
    mixed();
    check("callee-saved registers kept", kept());
    out(buf);
    out("\n");
    scanning();
    va_lists();
    files();
    ExitProcess(0);
}
