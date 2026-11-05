// level: crt
// cflags: -fms-extensions -fno-builtin
//
// M8b Task 21 math review (D184): the _except1 candidate where it
// deliberately differs from Wine 11.21 or where Wine shows nothing, checked
// by the program itself (oracle = no, D49). Unverified on Windows.
// - cw's DAZ, FTZ and rounding bits become MXCSR's (Wine drops DAZ/FTZ);
// - a masked exception sets its sticky flag under any cw (Wine sets none
//   when cw is not the default control word);
// - several flags: invalid, divide by zero, overflow, underflow, inexact
//   are taken in that order (Wine raises overflow for most combinations);
// - the single exception parameter is a D184 candidate _FPIEEE_RECORD.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef double(__cdecl *Except1)(unsigned long, int, double, double, unsigned long, void *);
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
static int failures;
static void expect(const char *what, uint64_t got, uint64_t want) {
    if (got != want) {
        printf("FAIL %s: got %llx want %llx\n", what, (unsigned long long)got, (unsigned long long)want);
        failures++;
    }
}

static DWORD seen_code, seen_params;
static unsigned char seen_record[112];
static int filter(EXCEPTION_POINTERS *p) {
    seen_code = p->ExceptionRecord->ExceptionCode;
    seen_params = p->ExceptionRecord->NumberParameters;
    if (seen_params) memcpy(seen_record, (void *)p->ExceptionRecord->ExceptionInformation[0], sizeof seen_record);
    return EXCEPTION_EXECUTE_HANDLER;
}
static uint32_t word(const unsigned char *r, unsigned at) {
    uint32_t w;
    memcpy(&w, r + at, 4);
    return w;
}
static uint64_t quad(const unsigned char *r, unsigned at) {
    uint64_t w;
    memcpy(&w, r + at, 8);
    return w;
}

int main(void) {
    HMODULE u = LoadLibraryA("ucrtbase.dll");
    if (!u) return 2;
    const char *names[] = {"_except1", "_o__except1"};
    for (unsigned n = 0; n < 2; n++) {
        Except1 f = (Except1)(void *)GetProcAddress(u, names[n]);
        if (!f) return 3;
        struct {
            unsigned long flags;
            unsigned cw;
            double result;
            uint64_t value;
            unsigned mx;
        } rows[] = {
            {0x1, 0x9fc0, 7.0, 0x7ff0000000000000ull, 0x9fc8},
            {0x2, 0x9fc0, -7.0, 0x8000000000000000ull, 0x9fd0},
            {0x1, 0x7f80, 7.0, 0x7ff0000000000000ull, 0x7f88},
            {0x2, 0x1b80, 7.0, 0, 0x1b90},
            {0x4, 0x1b80, 7.0, 0x401c000000000000ull, 0x1b84},
            {0x8, 0x5f80, 7.0, 0x401c000000000000ull, 0x5f81},
            {0x1f, 0x1f80, 7.0, 0x7ff0000000000000ull, 0x1fbd},
            {0x0f, 0x1f80, -7.0, 0xfff0000000000000ull, 0x1f9d},
            {0x0e, 0x3f80, 7.0, 0, 0x3f95},
            {0x06, 0x1f80, 7.0, 0, 0x1f94},
        };
        for (unsigned i = 0; i < sizeof rows / sizeof *rows; i++) {
            set_mxcsr(0x1f80);
            double v = f(rows[i].flags, 20, 2.5, rows[i].result, rows[i].cw, NULL);
            unsigned m = mxcsr();
            set_mxcsr(0x1f80);
            expect(names[n], bits(v), rows[i].value);
            expect("mxcsr", m, rows[i].mx);
        }
        // Several flags with some unmasked: the first unmasked in the order raises.
        struct {
            unsigned long flags;
            unsigned cw;
            DWORD code;
        } raises[] = {
            {0x1f, 0x1f80 & ~0x200u, 0xC000008E},
            {0x1f, 0x1f80 & ~0x880u, 0xC0000090},
            {0x1f, 0x1f80 & ~0x1800u, 0xC0000093},
            {0x13, 0x1f80 & ~0x1400u, 0xC0000091},
            {0x10, 0x1f80 & ~0x1000u, 0xC000008F},
        };
        for (unsigned i = 0; i < sizeof raises / sizeof *raises; i++) {
            seen_code = 0;
            set_mxcsr(0x1f80);
            __try {
                f(raises[i].flags, 20, 2.5, 7.0, raises[i].cw, NULL);
            } __except (filter(GetExceptionInformation())) {
            }
            set_mxcsr(0x1f80);
            expect("raised code", seen_code, raises[i].code);
        }
        // The parameter: Operation op, RoundingMode/Enable from cw,
        // Precision 53, Cause the raised exception, Status every flag,
        // Operand1 arg, Operand2 not valid, Result the given result.
        seen_code = seen_params = 0;
        memset(seen_record, 0xee, sizeof seen_record);
        __try {
            f(0x21, 27, 2.5, 7.0, 0x5b80, NULL);
        } __except (filter(GetExceptionInformation())) {
        }
        set_mxcsr(0x1f80);
        expect("record code", seen_code, 0xC0000091);
        expect("record params", seen_params, 1);
        expect("record word 0", word(seen_record, 0), 2 | (1 << 2) | (27 << 5));
        expect("record cause", word(seen_record, 4), 4);
        expect("record enable", word(seen_record, 8), 4);
        expect("record status", word(seen_record, 12), 4);
        expect("record operand1", quad(seen_record, 16), 0x4004000000000000ull);
        expect("record operand1 flags", word(seen_record, 32), 3);
        expect("record operand2 flags", word(seen_record, 64), 2);
        expect("record result", quad(seen_record, 80), 0x401c000000000000ull);
        expect("record result flags", word(seen_record, 96), 3);
    }
    if (failures) {
        printf("math_except1_windows: %d failures\n", failures);
        return 1;
    }
    printf("math_except1_windows: ok\n");
    return 0;
}
