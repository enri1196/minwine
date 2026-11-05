// level: crt
// cflags: -fms-extensions -fno-builtin
//
// M8b Task 21 math review (D184): ucrtbase's undocumented _except1 and
// _o__except1, double _except1(flags, op, arg, result, cw, unknown). The
// D184 candidate from the oracle: flags 1 overflow, 2 underflow, 4 divide
// by zero, 8 invalid, 0x10 inexact; cw is an MXCSR image; an exception
// unmasked in cw is raised, a masked one sets its sticky flag (overflow
// returns infinity, underflow zero). Only rows where the candidate and the
// oracle agree are here; math_except1_windows checks the rest. Unverified
// on Windows; D188 splits disproved error/exception fields into the D49 case.
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef double(__cdecl *Except1)(unsigned long, int, double, double, unsigned long, void *);
struct exc {
    int type;
    char *name;
    double a1, a2, rv;
};
static int calls;
static int __cdecl on_matherr(struct exc *e) {
    (void)e;
    calls++;
    return 0;
}
static unsigned mxcsr(void) {
    unsigned m;
    __asm__ volatile("stmxcsr %0" : "=m"(m));
    return m;
}
static void set_mxcsr(unsigned m) { __asm__ volatile("ldmxcsr %0" : : "m"(m)); }
static uint64_t bits(double d) {
    uint64_t u;
    memcpy(&u, &d, 8);
    return u;
}

int main(void) {
    HMODULE u = LoadLibraryA("ucrtbase.dll");
    HMODULE r = LoadLibraryA("api-ms-win-crt-math-l1-1-0.dll");
    HMODULE p = LoadLibraryA("api-ms-win-crt-private-l1-1-0.dll");
    if (!u || !r || !p) return 2;
    void(__cdecl * set)(void *) = (void *)GetProcAddress(u, "__setusermatherr");
    const char *names[] = {"_except1", "_o__except1"};
    printf("api set _except1: %s\n", GetProcAddress(r, "_except1") == GetProcAddress(u, "_except1") ? "same" : "other");
    printf("api set _o__except1: %s\n",
           GetProcAddress(p, "_o__except1") == GetProcAddress(u, "_o__except1") ? "same" : "other");
    if (!set) return 3;
    set((void *)on_matherr);
    const unsigned long flags[] = {0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x100, 0x80000000};
    const double results[] = {7.0, -7.0, 0.0};
    for (unsigned n = 0; n < 2; n++) {
        Except1 f = (Except1)(void *)GetProcAddress(u, names[n]);
        if (!f) return 4;
        // Masked in the default control word.
        for (unsigned i = 0; i < sizeof flags / sizeof *flags; i++)
            for (unsigned j = 0; j < sizeof results / sizeof *results; j++)
                for (int op = 0; op <= 40; op += 20) {
                    // D188: Wine disagrees with App errno/callback categories.
                    // Native lines760-823; full observations checked by
                    // math_except1_windows. These are the surviving oracle rows.
                    if (n == 0 && (flags[i] == 1 || flags[i] == 4 || flags[i] == 8 ||
                                   ((flags[i] == 2 || flags[i] == 0x20) && op == 20))) continue;
                    if (n == 1 && flags[i] == 1 && results[j] == 0.0) continue;
                    errno = 0;
                    calls = 0;
                    set_mxcsr(0x1f80);
                    double v = f(flags[i], op, 2.5, results[j], 0x1f80, NULL);
                    unsigned m = mxcsr();
                    set_mxcsr(0x1f80);
                    printf("%s(%#lx, op %d, %g) masked -> %016llx mxcsr %04x errno %d matherr %d\n", names[n], flags[i], op,
                           results[j], (unsigned long long)bits(v), m, errno, calls);
                }
        // Overflow or underflow with inexact, masked.
        const unsigned long pairs[] = {0x11, 0x12};
        for (unsigned i = 0; i < 2; i++) {
            set_mxcsr(0x1f80);
            double v = f(pairs[i], 20, 2.5, -7.0, 0x1f80, NULL);
            unsigned m = mxcsr();
            set_mxcsr(0x1f80);
            printf("%s(%#lx) masked -> %016llx mxcsr %04x\n", names[n], pairs[i], (unsigned long long)bits(v), m);
        }
        // The caller's sticky flags stay; cw's own flag bits are not added.
        const unsigned cws[] = {0x1fa0, 0x1f81, 0x1f80};
        const unsigned before[] = {0x1f80, 0x1f82, 0x1fa2};
        for (unsigned i = 0; i < 3; i++)
            for (unsigned j = 0; j < 3; j++) {
                set_mxcsr(before[j]);
                double v = f(0x1, 20, 2.5, 7.0, cws[i], NULL);
                unsigned m = mxcsr();
                set_mxcsr(0x1f80);
                printf("%s cw %04x mxcsr before %04x -> %016llx mxcsr %04x\n", names[n], cws[i], before[j],
                       (unsigned long long)bits(v), m);
            }
    }
    set(NULL);
    return 0;
}
