/*
 * Stage-2 actual-Windows behaviour capture for cpow/cpowf (M8b Task 11, Q3).
 *
 * Calls ONLY public, documented UCRT functions whose C declarations are
 * Microsoft's own:
 *   cpow, cpowf  _Dcomplex cpow(_Dcomplex x, _Dcomplex y);
 *                _Fcomplex cpowf(_Fcomplex x, _Fcomplex y);
 *                https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cpow-cpowf-cpowl
 *                ("In a C program, cpow always takes and returns a _Dcomplex value.")
 *   fesetround   int fesetround(int round_mode);
 *                https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fegetround-fesetround2
 *   feclearexcept, fetestexcept (cited in docs/decisions/README.md D145).
 * No prototype is written by hand: the program is compiled by MSVC against the
 * runner's installed Windows SDK <complex.h>/<fenv.h>, so the declarations and
 * the x64 aggregate calling convention are the compiler's and the SDK's own
 * (Microsoft complex support: "the Microsoft implementation uses structure
 * types to represent complex numbers"). A build that does not see those
 * declarations fails to compile instead of guessing. It must be linked with
 * /MD so cpow resolves into ucrtbase.dll; the module that owns the called
 * address is recorded to show that.
 *
 * Inputs are the analytic boundary development probe's Pow set
 * (crates/crt/tests/math_reference/analytic.rs, analytic_boundary_development_probe
 * and analytic_critical): base and exponent start as (1, 0) and (0.5, 0.25),
 * coordinate c is replaced by x and coordinate c+1 (mod 4) by y, for every x, y
 * in the 21 critical encodings, c in 0..3, and the four rounding modes in the
 * DUT's order (nearest, down, up, toward zero). That set contains every
 * positive-real-base/real-exponent zero-imaginary case that commit 2acb890
 * changed.
 *
 * Output, one line per call:
 *   pow <precision> <mode> <a0> <a1> <a2> <a3> <re> <im> <fe> <errno> <mxcsr>
 * all hex except precision/mode/errno, where a0..a3 are base re/im and
 * exponent re/im bit patterns, re/im the result bits, fe the fetestexcept
 * (FE_ALL_EXCEPT) bits after the call (sticky flags cleared before it), and
 * mxcsr the raw register after the call. This records observations only; it
 * contains no expected values.
 *
 * Build (MSVC, Developer Command Prompt):
 *   cl /nologo /W4 /WX /O2 /MD cpow_probe.c /link version.lib
 * Run:
 *   cpow_probe.exe cpow-boundary.txt
 */

#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <errno.h>
#include <fenv.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <xmmintrin.h>

#if defined(_MSC_VER)
#include <complex.h>
#pragma fenv_access(on)
#pragma comment(lib, "version.lib")
#if !defined(_DLL)
#error "cpow_probe must be built with /MD so cpow is the ucrtbase.dll export"
#endif
#elif defined(CPOW_PROBE_SYNTAX_ONLY)
/* Syntax checking with a non-Microsoft compiler only. These stand-ins are
 * never linked or run; the real declarations come from the SDK under MSVC. */
typedef struct { double _Val[2]; } _Dcomplex;
typedef struct { float _Val[2]; } _Fcomplex;
_Dcomplex cpow_probe_syntax_cpow(_Dcomplex x, _Dcomplex y);
_Fcomplex cpow_probe_syntax_cpowf(_Fcomplex x, _Fcomplex y);
#define cpow cpow_probe_syntax_cpow
#define cpowf cpow_probe_syntax_cpowf
#else
#error "cpow_probe requires MSVC and the Windows SDK <complex.h>; no guessed ABI is used"
#endif

static const int modes[4] = {FE_TONEAREST, FE_DOWNWARD, FE_UPWARD, FE_TOWARDZERO};

static void print_file_identity(FILE *out, const char *path)
{
    DWORD handle = 0;
    DWORD size = GetFileVersionInfoSizeA(path, &handle);
    void *block;
    VS_FIXEDFILEINFO *ffi = NULL;
    UINT len = 0;

    if (size == 0) {
        fprintf(out, "#file\t%s\tversion=unavailable\terror=%lu\n", path,
                (unsigned long)GetLastError());
        return;
    }
    block = HeapAlloc(GetProcessHeap(), 0, size);
    if (block == NULL) {
        fprintf(out, "#file\t%s\tversion=allocation-failed\n", path);
        return;
    }
    if (GetFileVersionInfoA(path, 0, size, block) &&
        VerQueryValueA(block, "\\", (LPVOID *)&ffi, &len) && ffi != NULL) {
        fprintf(out, "#file\t%s\tversion=%lu.%lu.%lu.%lu\n", path,
                (unsigned long)HIWORD(ffi->dwFileVersionMS), (unsigned long)LOWORD(ffi->dwFileVersionMS),
                (unsigned long)HIWORD(ffi->dwFileVersionLS), (unsigned long)LOWORD(ffi->dwFileVersionLS));
    } else {
        fprintf(out, "#file\t%s\tversion=query-failed\terror=%lu\n", path,
                (unsigned long)GetLastError());
    }
    HeapFree(GetProcessHeap(), 0, block);
}

/* Records which module the called address belongs to; returns 0 if not ucrtbase.dll. */
static int record_owner(FILE *out, const char *name, ULONG_PTR address)
{
    HMODULE owner = NULL;
    char path[MAX_PATH];
    const char *base;

    if (!GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCSTR)address, &owner) ||
        GetModuleFileNameA(owner, path, sizeof path) == 0) {
        fprintf(out, "#owner\t%s\tunknown\terror=%lu\n", name, (unsigned long)GetLastError());
        return 0;
    }
    path[sizeof path - 1] = '\0';
    fprintf(out, "#owner\t%s\t%s\trva=0x%llx\n", name, path,
            (unsigned long long)(address - (ULONG_PTR)owner));
    print_file_identity(out, path);
    base = strrchr(path, '\\');
    base = base == NULL ? path : base + 1;
    return _stricmp(base, "ucrtbase.dll") == 0;
}

/* analytic_critical() for a format with the given fraction width and bias. */
static void critical(uint64_t out[21], int binary64)
{
    const unsigned fraction = binary64 ? 52u : 23u;
    const uint64_t sign = binary64 ? UINT64_C(0x8000000000000000) : UINT64_C(0x80000000);
    const uint64_t bias = binary64 ? 1023u : 127u;
    const uint64_t infinity = binary64 ? UINT64_C(0x7ff0000000000000) : UINT64_C(0x7f800000);
    const uint64_t quiet = UINT64_C(1) << (fraction - 1u);
    const uint64_t unit = bias << fraction;
    const uint64_t normal = UINT64_C(1) << fraction;
    const uint64_t pi2 = binary64 ? UINT64_C(0x3ff921fb54442d18) : UINT64_C(0x3fc90fdb);
    unsigned n = 0;

    /* Element-wise, in analytic_critical's order (a non-constant aggregate
     * initializer would raise MSVC C4204 under /W4). */
    out[n++] = 0;
    out[n++] = sign;
    out[n++] = 1;
    out[n++] = sign | 1;
    out[n++] = normal;
    out[n++] = sign | normal;
    out[n++] = unit - 1;
    out[n++] = unit;
    out[n++] = unit + 1;
    out[n++] = sign | unit;
    out[n++] = unit + normal;
    out[n++] = sign | (unit + normal);
    out[n++] = pi2 - 1;
    out[n++] = pi2;
    out[n++] = pi2 + 1;
    out[n++] = infinity - 1;
    out[n++] = sign | (infinity - 1);
    out[n++] = infinity;
    out[n++] = sign | infinity;
    out[n++] = infinity | quiet | 123;
    out[n++] = infinity | 1;
}

static int call_modes(FILE *out, int binary64, const uint64_t a[4])
{
    unsigned m;
    int failures = 0;

    for (m = 0; m < 4; m++) {
        uint64_t re = 0, im = 0;
        int fe, err;
        unsigned mxcsr;

        if (fesetround(modes[m]) != 0) {
            fprintf(out, "#error\tfesetround\tmode=%u\n", m);
            failures++;
            continue;
        }
        if (binary64) {
            _Dcomplex base, exponent, result;
            memcpy(&base._Val[0], &a[0], 8);
            memcpy(&base._Val[1], &a[1], 8);
            memcpy(&exponent._Val[0], &a[2], 8);
            memcpy(&exponent._Val[1], &a[3], 8);
            feclearexcept(FE_ALL_EXCEPT);
            errno = 0;
            result = cpow(base, exponent);
            err = errno;
            fe = fetestexcept(FE_ALL_EXCEPT);
            mxcsr = _mm_getcsr();
            memcpy(&re, &result._Val[0], 8);
            memcpy(&im, &result._Val[1], 8);
        } else {
            _Fcomplex base, exponent, result;
            uint32_t bits[4], r0, r1;
            unsigned k;
            for (k = 0; k < 4; k++) {
                bits[k] = (uint32_t)a[k];
            }
            memcpy(&base._Val[0], &bits[0], 4);
            memcpy(&base._Val[1], &bits[1], 4);
            memcpy(&exponent._Val[0], &bits[2], 4);
            memcpy(&exponent._Val[1], &bits[3], 4);
            feclearexcept(FE_ALL_EXCEPT);
            errno = 0;
            result = cpowf(base, exponent);
            err = errno;
            fe = fetestexcept(FE_ALL_EXCEPT);
            mxcsr = _mm_getcsr();
            memcpy(&r0, &result._Val[0], 4);
            memcpy(&r1, &result._Val[1], 4);
            re = r0;
            im = r1;
        }
        fprintf(out, "pow %d %u %llx %llx %llx %llx %llx %llx %x %d %08x\n",
                binary64 ? 64 : 32, m, (unsigned long long)a[0],
                (unsigned long long)a[1], (unsigned long long)a[2],
                (unsigned long long)a[3], (unsigned long long)re,
                (unsigned long long)im, (unsigned)fe, err, mxcsr);
    }
    return failures;
}

static int run_format(FILE *out, int binary64)
{
    uint64_t crit[21];
    const unsigned fraction = binary64 ? 52u : 23u;
    const uint64_t unit = (binary64 ? UINT64_C(1023) : UINT64_C(127)) << fraction;
    unsigned x, y, c;
    int failures = 0;

    critical(crit, binary64);
    for (x = 0; x < 21; x++) {
        for (y = 0; y < 21; y++) {
            for (c = 0; c < 4; c++) {
                uint64_t a[4];
                a[0] = unit;
                a[1] = 0;
                a[2] = unit - (UINT64_C(1) << fraction);
                a[3] = unit - (UINT64_C(2) << fraction);
                a[c] = crit[x];
                a[(c + 1) % 4] = crit[y];
                failures += call_modes(out, binary64, a);
            }
        }
    }
    fesetround(FE_TONEAREST);
    return failures;
}

/* The D162 real-exponent grid (analytic_pow_grid in analytic.rs): every
 * finite base crossed with signed zero, 1, 2, 0.5, 3, 1.5, 4, the least
 * subnormal and the largest finite exponent, Im(y) = +-0. */
static int run_grid(FILE *out, int binary64)
{
    const unsigned fraction = binary64 ? 52u : 23u;
    const uint64_t sign = binary64 ? UINT64_C(0x8000000000000000) : UINT64_C(0x80000000);
    const uint64_t one = binary64 ? UINT64_C(1023) : UINT64_C(127);
    const uint64_t half = UINT64_C(1) << (fraction - 1u);
    uint64_t values[18];
    unsigned i, j, k, l;
    int failures = 0;

    values[0] = 0;
    values[1] = one << fraction;
    values[2] = (one + 1) << fraction;
    values[3] = (one - 1) << fraction;
    values[4] = ((one + 1) << fraction) | half;
    values[5] = (one << fraction) | half;
    values[6] = (one + 2) << fraction;
    values[7] = 1;
    values[8] = (binary64 ? UINT64_C(0x7ff0000000000000) : UINT64_C(0x7f800000)) - 1;
    for (i = 0; i < 9; i++) {
        values[9 + i] = sign | values[i];
    }
    for (i = 0; i < 18; i++) {
        for (j = 0; j < 18; j++) {
            for (k = 0; k < 18; k++) {
                for (l = 0; l < 2; l++) {
                    uint64_t a[4];
                    a[0] = values[i];
                    a[1] = values[j];
                    a[2] = values[k];
                    a[3] = l ? sign : 0;
                    failures += call_modes(out, binary64, a);
                }
            }
        }
    }
    fesetround(FE_TONEAREST);
    return failures;
}

/* D163: the public order functions at both infinities, where D142 keeps +0. */
static void run_bessel_infinity(FILE *out)
{
    static const int orders[] = {-4097, -3, -2, -1, 1, 2, 3, 4097};
    static const uint64_t infinities[] = {UINT64_C(0x7ff0000000000000), UINT64_C(0xfff0000000000000)};
    unsigned i, j;

    fprintf(out, "# bessel: function order x_bits result_bits errno fe\n");
    for (i = 0; i < 2; i++) {
        for (j = 0; j < sizeof(orders) / sizeof(orders[0]); j++) {
            uint64_t x_bits = infinities[i], result_bits;
            double x, result;
            int observed;

            memcpy(&x, &x_bits, sizeof(x));
            feclearexcept(FE_ALL_EXCEPT);
            errno = 0;
            result = _jn(orders[j], x);
            observed = errno;
            memcpy(&result_bits, &result, sizeof(result_bits));
            fprintf(out, "_jn\t%d\t%016llx\t%016llx\t%d\t%x\n", orders[j], (unsigned long long)x_bits,
                    (unsigned long long)result_bits, observed, (unsigned)fetestexcept(FE_ALL_EXCEPT));
            feclearexcept(FE_ALL_EXCEPT);
            errno = 0;
            result = _yn(orders[j], x);
            observed = errno;
            memcpy(&result_bits, &result, sizeof(result_bits));
            fprintf(out, "_yn\t%d\t%016llx\t%016llx\t%d\t%x\n", orders[j], (unsigned long long)x_bits,
                    (unsigned long long)result_bits, observed, (unsigned)fetestexcept(FE_ALL_EXCEPT));
        }
    }
    feclearexcept(FE_ALL_EXCEPT);
}

int main(int argc, char **argv)
{
    FILE *out;
    HMODULE ntdll = GetModuleHandleA("ntdll.dll");
    int failures = 0;
    int write_error;

    if (argc != 2) {
        fprintf(stderr, "usage: cpow_probe <output.txt>\n");
        return 2;
    }
    /* Existence check only; the export is never called. */
    if (ntdll != NULL && GetProcAddress(ntdll, "wine_get_version") != NULL) {
        fprintf(stderr, "Wine is not an actual-Windows oracle\n");
        return 77;
    }
    out = fopen(argv[1], "w");
    if (out == NULL) {
        fprintf(stderr, "cannot open %s\n", argv[1]);
        return 2;
    }
    fprintf(out, "# cpow_probe: Pow boundary set through the public cpow/cpowf; observations only\n");
    fprintf(out, "# modes: 0 FE_TONEAREST=0x%x 1 FE_DOWNWARD=0x%x 2 FE_UPWARD=0x%x 3 FE_TOWARDZERO=0x%x\n",
            (unsigned)modes[0], (unsigned)modes[1], (unsigned)modes[2], (unsigned)modes[3]);
    fprintf(out, "# fe bits: FE_INEXACT=0x%x FE_UNDERFLOW=0x%x FE_OVERFLOW=0x%x FE_DIVBYZERO=0x%x FE_INVALID=0x%x\n",
            (unsigned)FE_INEXACT, (unsigned)FE_UNDERFLOW, (unsigned)FE_OVERFLOW,
            (unsigned)FE_DIVBYZERO, (unsigned)FE_INVALID);
    fprintf(out, "# mxcsr before: %08x\n", _mm_getcsr());
    if (!record_owner(out, "cpow", (ULONG_PTR)&cpow)) {
        failures++;
    }
    if (!record_owner(out, "cpowf", (ULONG_PTR)&cpowf)) {
        failures++;
    }
    if (failures == 0) {
        failures += run_format(out, 1);
        failures += run_format(out, 0);
        failures += run_grid(out, 1);
        failures += run_grid(out, 0);
        run_bessel_infinity(out);
    } else {
        fprintf(out, "#error\tcpow is not the ucrtbase.dll export; nothing called\n");
    }
    fprintf(out, "# summary: failures=%d\n", failures);
    write_error = ferror(out);
    if (fclose(out) != 0) {
        write_error = 1;
    }
    if (write_error) {
        fprintf(stderr, "error writing %s\n", argv[1]);
        return 2;
    }
    return failures == 0 ? 0 : 1;
}
