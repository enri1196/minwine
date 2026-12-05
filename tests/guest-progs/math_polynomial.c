// level: crt
// cflags: -fms-extensions -fno-builtin
// D157 (case math_polynomial, self-checking): ucrtbase's _dpoly, _ldpoly
// and _fdpoly, and their _o_ twins, evaluate table[0] + table[1] x + ...
// + table[n] x^n, the coefficients in ascending order (Microsoft's
// floating-point primitives page and its example). Only exact answers are
// checked, so any correctly rounded evaluation gives them:
// - a small table, where the descending order would give another answer;
// - degree 0, which reads table[0] alone;
// - all-ones tables at x = 1 of degree 800 (binary64) and 2000 (binary32),
//   whose exact sums need more than the 1920 words of ucrtbase's stack
//   workspace, so they run in its heap workspace.
// Prints "math_polynomial: ok" and exits 0, or names the first difference.
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef double (__cdecl *Poly64)(double, const double *, int);
typedef float (__cdecl *Poly32)(float, const float *, int);

#define LARGE64 800
#define LARGE32 2000
static double ones64[LARGE64 + 1];
static float ones32[LARGE32 + 1];

static uint64_t bits64(double v) { uint64_t b; memcpy(&b, &v, 8); return b; }
static uint32_t bits32(float v) { uint32_t b; memcpy(&b, &v, 4); return b; }

static int failure(const char *name, const char *what, uint64_t got, uint64_t want) {
    printf("math_polynomial %s %s: %08x%08x != %08x%08x\n", name, what, (unsigned)(got >> 32), (unsigned)got,
           (unsigned)(want >> 32), (unsigned)want);
    return 1;
}

static int check64(const char *name, Poly64 f) {
    static const double table[3] = {1.0, 2.0, 3.0};
    uint64_t got = bits64(f(2.0, table, 2));
    if (got != bits64(17.0)) return failure(name, "ascending", got, bits64(17.0));
    got = bits64(f(2.0, table, 0));
    if (got != bits64(1.0)) return failure(name, "degree 0", got, bits64(1.0));
    got = bits64(f(1.0, ones64, LARGE64));
    if (got != bits64(LARGE64 + 1.0)) return failure(name, "heap workspace", got, bits64(LARGE64 + 1.0));
    return 0;
}

static int check32(const char *name, Poly32 f) {
    static const float table[3] = {1.0f, 2.0f, 4.0f};
    uint64_t got = bits32(f(0.5f, table, 2));
    if (got != bits32(3.0f)) return failure(name, "ascending", got, bits32(3.0f));
    got = bits32(f(0.5f, table, 0));
    if (got != bits32(1.0f)) return failure(name, "degree 0", got, bits32(1.0f));
    got = bits32(f(1.0f, ones32, LARGE32));
    if (got != bits32(LARGE32 + 1.0f)) return failure(name, "heap workspace", got, bits32(LARGE32 + 1.0f));
    return 0;
}

int main(void) {
    HMODULE u = LoadLibraryA("ucrtbase.dll");
    if (!u) return 2;
    for (int i = 0; i <= LARGE64; i++) ones64[i] = 1.0;
    for (int i = 0; i <= LARGE32; i++) ones32[i] = 1.0f;
    static const char *const wide[] = {"_dpoly", "_ldpoly", "_o__dpoly", "_o__ldpoly"};
    static const char *const narrow[] = {"_fdpoly", "_o__fdpoly"};
    for (unsigned i = 0; i < sizeof wide / sizeof *wide; i++) {
        Poly64 f = (Poly64)(void *)GetProcAddress(u, wide[i]);
        if (!f) return failure(wide[i], "missing export", 0, 1);
        if (check64(wide[i], f)) return 1;
    }
    for (unsigned i = 0; i < sizeof narrow / sizeof *narrow; i++) {
        Poly32 f = (Poly32)(void *)GetProcAddress(u, narrow[i]);
        if (!f) return failure(narrow[i], "missing export", 0, 1);
        if (check32(narrow[i], f)) return 1;
    }
    puts("math_polynomial: ok");
    return 0;
}
