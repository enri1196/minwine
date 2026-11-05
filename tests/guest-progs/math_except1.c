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
// on Windows.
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

static DWORD seen_code, seen_flags, seen_params;
static int filter(EXCEPTION_POINTERS *p) {
    seen_code = p->ExceptionRecord->ExceptionCode;
    seen_flags = p->ExceptionRecord->ExceptionFlags;
    seen_params = p->ExceptionRecord->NumberParameters;
    return EXCEPTION_EXECUTE_HANDLER;
}

static int veh_hits;
static DWORD veh_code, veh_flags, veh_params, veh_mxcsr;
static ULONG_PTR veh_param0;
static LONG CALLBACK continue_float(EXCEPTION_POINTERS *p) {
    DWORD code = p->ExceptionRecord->ExceptionCode;
    if (code < 0xC000008D || code > 0xC0000093) return EXCEPTION_CONTINUE_SEARCH;
    veh_hits++;
    veh_code = code;
    veh_flags = p->ExceptionRecord->ExceptionFlags;
    veh_params = p->ExceptionRecord->NumberParameters;
    veh_param0 = veh_params ? p->ExceptionRecord->ExceptionInformation[0] : 0;
    veh_mxcsr = p->ContextRecord->MxCsr;
    return EXCEPTION_CONTINUE_EXECUTION;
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
                    errno = 0;
                    calls = 0;
                    set_mxcsr(0x1f80);
                    double v = f(flags[i], op, 2.5, results[j], 0x1f80, NULL);
                    unsigned m = mxcsr();
                    set_mxcsr(0x1f80);
                    printf("%s(%#lx, op %d, %g) masked -> %016llx mxcsr %04x errno %d matherr %d\n", names[n], flags[i], op,
                           results[j], (unsigned long long)bits(v), m, errno, calls);
                }
        // Unmasked: one exception per row.
        const unsigned long one[] = {0x1, 0x2, 0x4, 0x8, 0x10};
        const unsigned masks[] = {0x400, 0x800, 0x200, 0x080, 0x1000};
        for (unsigned i = 0; i < 5; i++) {
            seen_code = seen_flags = seen_params = 0;
            errno = 0;
            calls = 0;
            set_mxcsr(0x1f80);
            double v = 1.0;
            __try {
                v = f(one[i], 20, 2.5, 7.0, 0x1f80 & ~masks[i], NULL);
            } __except (filter(GetExceptionInformation())) {
            }
            set_mxcsr(0x1f80);
            printf("%s(%#lx) unmasked -> code %08lx flags %lu params %lu value %016llx errno %d matherr %d\n", names[n],
                   one[i], seen_code, seen_flags, seen_params, (unsigned long long)bits(v), errno, calls);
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
        // A vectored handler continues the raised exception.
        PVOID veh = AddVectoredExceptionHandler(1, continue_float);
        if (!veh) return 5;
        for (unsigned i = 0; i < 5; i++) {
            veh_hits = 0;
            veh_code = veh_flags = veh_params = 0;
            veh_mxcsr = 0;
            set_mxcsr(0x1f80);
            double v = f(one[i], 20, 2.5, 7.0, 0x1f80 & ~masks[i], NULL);
            unsigned m = mxcsr();
            set_mxcsr(0x1f80);
            printf("%s(%#lx) continued -> hits %d code %08lx flags %lu params %lu param0 %s context mxcsr %04lx value "
                   "%016llx mxcsr %04x\n",
                   names[n], one[i], veh_hits, veh_code, veh_flags, veh_params, veh_param0 ? "nonnull" : "null",
                   veh_mxcsr, (unsigned long long)bits(v), m);
        }
        RemoveVectoredExceptionHandler(veh);
    }
    set(NULL);
    return 0;
}
