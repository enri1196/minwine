// level: crt
// cflags: -fms-extensions -fno-builtin
//
// M8b Task 21 math review (D184): the documented floating-point primitives
// _dexp/_ldexp/_fdexp (store y * 2^exp in *px, return fpclassify of y if
// it is a NaN or infinity, else of *px) and _dnorm/_fdnorm (normalize an
// underflowed value given as little-endian unsigned short words), with their
// _o_ exposures and API set names. Wine 11.21 does not implement them, so
// the program checks itself (oracle = no, D49):
// - _dexp against ucrtbase's scalbn/scalbnf in the same state (value,
//   MXCSR, errno: D184 gives _dexp D156's _dscale arithmetic), against
//   exact hand vectors, the class rule, canaries and the App/OS errno split;
// - _dnorm against an integer characteristic model corrected by D188.
// Native source: target/m8b/task21/windows-run/probe_math-stdout.txt:26-305,
// 312-591,598-752 (715 tuples; min subnormal returns -51/-22 at38/609).
// Seeded uncaptured tuples remain model checks, not Windows observations.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef short(__cdecl *Dexp)(void *, double, long);
typedef short(__cdecl *Fdexp)(void *, float, long);
typedef short(__cdecl *Norm)(unsigned short *);
typedef double(__cdecl *Scale64)(double, int);
typedef float(__cdecl *Scale32)(float, int);

static int *app_errno, *os_errno;
static Scale64 scale64;
static Scale32 scale32;
static uint64_t count;

static uint64_t next(uint64_t *state) {
    uint64_t z = (*state += UINT64_C(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}
static unsigned mxcsr(void) {
    unsigned m;
    __asm__ volatile("stmxcsr %0" : "=m"(m));
    return m;
}
static void set_mxcsr(unsigned m) { __asm__ volatile("ldmxcsr %0" : : "m"(m)); }
static short classify(uint64_t bits, int single) {
    unsigned fraction = single ? 23 : 52, width = single ? 8 : 11;
    unsigned exponent = (unsigned)(bits >> fraction) & ((1u << width) - 1);
    uint64_t trailing = bits & ((UINT64_C(1) << fraction) - 1);
    return exponent == (1u << width) - 1 ? (trailing ? 2 : 1) : !exponent ? (trailing ? -2 : 0) : -1;
}
static int fail(const char *name, const char *why, uint64_t y, long e, uint64_t got, uint64_t want) {
    set_mxcsr(0x1f80);
    printf("math_dexp_dnorm %s %s y=%016llx exp=%ld got=%016llx want=%016llx\n", name, why, (unsigned long long)y, e,
           (unsigned long long)got, (unsigned long long)want);
    return 1;
}

// One _dexp-family call against scalbn in the same state.
static int check_dexp(const char *name, FARPROC f, int single, int os, uint64_t y, long e, unsigned raw) {
    unsigned width = single ? 4 : 8;
    uint64_t want;
    *app_errno = 71;
    set_mxcsr(raw);
    if (single) {
        float in, out;
        uint32_t u = (uint32_t)y;
        memcpy(&in, &u, 4);
        out = scale32(in, (int)e);
        memcpy(&u, &out, 4);
        want = u;
    } else {
        double in, out;
        memcpy(&in, &y, 8);
        out = scale64(in, (int)e);
        memcpy(&want, &out, 8);
    }
    unsigned want_mx = mxcsr();
    int want_errno = *app_errno;
    unsigned char cell[10];
    memset(cell, 0x93, sizeof cell);
    *app_errno = 71;
    *os_errno = 74;
    set_mxcsr(raw);
    short r;
    if (single) {
        float in;
        uint32_t u = (uint32_t)y;
        memcpy(&in, &u, 4);
        r = ((Fdexp)(void *)f)(cell + 1, in, e);
    } else {
        double in;
        memcpy(&in, &y, 8);
        r = ((Dexp)(void *)f)(cell + 1, in, e);
    }
    unsigned got_mx = mxcsr();
    set_mxcsr(0x1f80);
    uint64_t got = 0;
    memcpy(&got, cell + 1, width);
    if (got != want) return fail(name, "value", y, e, got, want);
    if (got_mx != want_mx) return fail(name, "mxcsr", y, e, got_mx, want_mx);
    uint64_t magnitude = y & ((UINT64_C(1) << (single ? 31 : 63)) - 1);
    uint64_t infinity = single ? 0x7f800000u : UINT64_C(0x7ff0000000000000);
    short want_class = classify(magnitude >= infinity ? y : want, single);
    if (r != want_class) return fail(name, "class", y, e, (uint64_t)(int64_t)r, (uint64_t)(int64_t)want_class);
    if (cell[0] != 0x93 || cell[width + 1] != 0x93) return fail(name, "canary", y, e, 0, 1);
    int app = os ? 71 : want_errno, osv = os ? (want_errno == 71 ? 74 : want_errno) : 74;
    if (*app_errno != app) return fail(name, "app errno", y, e, *app_errno, app);
    if (*os_errno != osv) return fail(name, "OS errno", y, e, *os_errno, osv);
    count++;
    return 0;
}

// Independent model of the observed characteristic rule (D188).
static uint64_t norm_model(uint64_t bits, int single) {
    unsigned fraction = single ? 23 : 52;
    uint64_t sign = UINT64_C(1) << (single ? 31 : 63), mask = (UINT64_C(1) << fraction) - 1;
    uint64_t frac = bits & mask;
    if (frac == 0) return bits & sign;
    while (!(frac & (UINT64_C(1) << fraction))) frac <<= 1;
    return (bits & sign) | (frac & mask);
}
static int check_norm(const char *name, Norm f, int single, uint64_t bits) {
    unsigned words = single ? 2 : 4;
    unsigned short cell[6] = {0xa5a5, 0, 0, 0, 0, 0xa5a5};
    for (unsigned k = 0; k < words; k++) cell[1 + k] = (unsigned short)(bits >> (16 * k));
    cell[1 + words] = 0xa5a5;
    unsigned raw = 0x1f80 | (unsigned)(bits & 0x3f);
    set_mxcsr(raw);
    *app_errno = 71;
    short r = f(cell + 1);
    unsigned m = mxcsr();
    set_mxcsr(0x1f80);
    uint64_t got = 0;
    for (unsigned k = 0; k < words; k++) got |= (uint64_t)cell[1 + k] << (16 * k);
    uint64_t want = norm_model(bits, single);
    if (got != want) return fail(name, "words", bits, 0, got, want);
    uint64_t fraction = bits & ((UINT64_C(1) << (single ? 23 : 52)) - 1);
    short characteristic = 1;
    while (fraction && !(fraction & (UINT64_C(1) << (single ? 23 : 52)))) {
        fraction <<= 1;
        characteristic--;
    }
    if (r != characteristic) return fail(name, "characteristic", bits, 0, (uint64_t)(int64_t)r, (uint64_t)(int64_t)characteristic);
    if (cell[0] != 0xa5a5 || cell[1 + words] != 0xa5a5) return fail(name, "canary", bits, 0, 0, 1);
    if (m != raw || *app_errno != 71) return fail(name, "state", bits, 0, m, raw);
    count++;
    return 0;
}

static FARPROC find(HMODULE m, const char *name) {
    FARPROC p = GetProcAddress(m, name);
    if (!p) {
        printf("math_dexp_dnorm: missing %s\n", name);
        ExitProcess(3);
    }
    return p;
}

int main(void) {
    HMODULE u = LoadLibraryA("ucrtbase.dll");
    HMODULE s = LoadLibraryA("api-ms-win-crt-math-l1-1-0.dll");
    HMODULE p = LoadLibraryA("api-ms-win-crt-private-l1-1-0.dll");
    if (!u || !s || !p) return 2;
    int *(__cdecl * app)(void) = (void *)find(u, "_errno"), *(__cdecl * os)(void) = (void *)find(u, "_o__errno");
    app_errno = app();
    os_errno = os();
    scale64 = (Scale64)(void *)find(u, "scalbn");
    scale32 = (Scale32)(void *)find(u, "scalbnf");

    // API set names resolve to the same entry points.
    const char *math_names[] = {"_dexp", "_fdexp", "_ldexp", "_dnorm", "_fdnorm"};
    const char *private_names[] = {"_o__dnorm", "_o__fdexp", "_o__ldexp"};
    for (unsigned i = 0; i < 5; i++)
        if (find(s, math_names[i]) != find(u, math_names[i])) return fail(math_names[i], "api set", 0, 0, 0, 1);
    for (unsigned i = 0; i < 3; i++)
        if (find(p, private_names[i]) != find(u, private_names[i])) return fail(private_names[i], "api set", 0, 0, 0, 1);

    // Exact hand vectors (y bits, exp, stored bits, class).
    struct {
        uint64_t y;
        long e;
        uint64_t out;
        short cls;
    } exact64[] = {
        {0x3ff0000000000000ull, 1, 0x4000000000000000ull, -1},
        {0xbff8000000000000ull, -1, 0xbfe8000000000000ull, -1},
        {0x3ff0000000000000ull, -1074, 0x0000000000000001ull, -2},
        {0x3ff0000000000000ull, -1075, 0, 0},
        {0x0000000000000001ull, 1074, 0x3ff0000000000000ull, -1},
        {0x7fefffffffffffffull, 1, 0x7ff0000000000000ull, 1},
        {0x7ff0000000000000ull, -2000, 0x7ff0000000000000ull, 1},
        {0x7ff8000000000000ull, 5, 0x7ff8000000000000ull, 2},
        {0x8000000000000000ull, 100, 0x8000000000000000ull, 0},
        {0x3ff0000000000000ull, (long)0x80000000, 0, 0},
        {0x3ff0000000000000ull, 0x7fffffff, 0x7ff0000000000000ull, 1},
    };
    const char *d_names[] = {"_dexp", "_ldexp", "_o__ldexp"};
    for (unsigned n = 0; n < 3; n++) {
        Dexp f = (Dexp)(void *)find(u, d_names[n]);
        for (unsigned i = 0; i < sizeof exact64 / sizeof *exact64; i++) {
            uint64_t out = 0x5a5a5a5a5a5a5a5aull;
            double y;
            memcpy(&y, &exact64[i].y, 8);
            set_mxcsr(0x1f80);
            short r = f(&out, y, exact64[i].e);
            set_mxcsr(0x1f80);
            if (out != exact64[i].out) return fail(d_names[n], "exact value", exact64[i].y, exact64[i].e, out, exact64[i].out);
            if (r != exact64[i].cls) return fail(d_names[n], "exact class", exact64[i].y, exact64[i].e, r, exact64[i].cls);
        }
    }
    struct {
        uint32_t y;
        long e;
        uint32_t out;
        short cls;
    } exact32[] = {
        {0x3f800000u, 1, 0x40000000u, -1},       {0xbfc00000u, 2, 0xc0c00000u, -1},
        {0x3f800000u, -149, 0x00000001u, -2},    {0x3f800000u, -150, 0, 0},
        {0x7f7fffffu, 1, 0x7f800000u, 1},        {0xff800000u, -9, 0xff800000u, 1},
        {0x7fc00000u, 3, 0x7fc00000u, 2},        {0x00000001u, 149, 0x3f800000u, -1},
    };
    const char *f_names[] = {"_fdexp", "_o__fdexp"};
    for (unsigned n = 0; n < 2; n++) {
        Fdexp f = (Fdexp)(void *)find(u, f_names[n]);
        for (unsigned i = 0; i < sizeof exact32 / sizeof *exact32; i++) {
            uint32_t out = 0x5a5a5a5au;
            float y;
            memcpy(&y, &exact32[i].y, 4);
            set_mxcsr(0x1f80);
            short r = f(&out, y, exact32[i].e);
            set_mxcsr(0x1f80);
            if (out != exact32[i].out) return fail(f_names[n], "exact value", exact32[i].y, exact32[i].e, out, exact32[i].out);
            if (r != exact32[i].cls) return fail(f_names[n], "exact class", exact32[i].y, exact32[i].e, r, exact32[i].cls);
        }
    }

    // Seeded comparison with scalbn in every rounding mode, with old flags,
    // DAZ and FTZ (D122 seeds).
    struct {
        const char *name;
        int single, os;
    } exposures[] = {{"_dexp", 0, 0}, {"_ldexp", 0, 0}, {"_o__ldexp", 0, 1}, {"_fdexp", 1, 0}, {"_o__fdexp", 1, 1}};
    const long exponents[] = {(long)0x80000000, 0x7fffffff, -2200, -1100, -1075, -1074, -1022, -150, -149, -126,
                              -53, -1, 0, 1, 52, 53, 127, 128, 1023, 1024, 2200};
    for (unsigned x = 0; x < 5; x++) {
        FARPROC f = find(u, exposures[x].name);
        int single = exposures[x].single;
        uint64_t sign = UINT64_C(1) << (single ? 31 : 63);
        for (unsigned mode = 0; mode < 4; mode++) {
            uint64_t rng = single ? UINT64_C(0x4d38425f46333221) : UINT64_C(0x4d38425f4d415448);
            uint64_t state = UINT64_C(0x454e565f41424921);
            for (unsigned n = 0; n < 100000; n++) {
                uint64_t y = next(&rng) & ((sign - 1) | sign), st = next(&state);
                long e = n % 3 == 0 ? (long)(int32_t)st : exponents[(n / 3) % (sizeof exponents / sizeof *exponents)];
                unsigned raw = 0x1f80 | (mode << 13) | ((unsigned)st & 63) | ((unsigned)st & 0x8040);
                if (check_dexp(exposures[x].name, f, single, exposures[x].os, y, e, raw)) return 1;
            }
        }
    }

    // _dnorm: every single-bit and every 2^k-1 subnormal, seeded patterns
    // (half forced subnormal) and the special classes.
    const char *n_names[] = {"_dnorm", "_o__dnorm"};
    for (unsigned n = 0; n < 2; n++) {
        Norm f = (Norm)(void *)find(u, n_names[n]);
        for (unsigned k = 0; k < 52; k++)
            for (unsigned sgn = 0; sgn < 2; sgn++) {
                uint64_t sb = (uint64_t)sgn << 63;
                if (check_norm(n_names[n], f, 0, sb | (UINT64_C(1) << k))) return 1;
                if (check_norm(n_names[n], f, 0, sb | ((UINT64_C(2) << k) - 1))) return 1;
            }
        const uint64_t specials[] = {0, 0x8000000000000000ull, 0x0010000000000000ull, 0x3ff0000000000000ull,
                                     0x7fefffffffffffffull, 0x7ff0000000000000ull, 0xfff0000000000000ull,
                                     0x7ff8000000000000ull, 0x7ff0000000000001ull};
        for (unsigned i = 0; i < sizeof specials / sizeof *specials; i++)
            if (check_norm(n_names[n], f, 0, specials[i])) return 1;
        uint64_t rng = UINT64_C(0x424f554e44415259);
        for (unsigned i = 0; i < 200000; i++) {
            uint64_t bits = next(&rng);
            if (i & 1) bits &= UINT64_C(0x800fffffffffffff);
            if (check_norm(n_names[n], f, 0, bits)) return 1;
        }
    }
    Norm fn = (Norm)(void *)find(u, "_fdnorm");
    for (uint32_t frac = 0; frac < 0x800000u; frac++)
        if (check_norm("_fdnorm", fn, 1, frac | ((frac % 7 == 0) ? 0x80000000u : 0))) return 1;
    const uint32_t fspecials[] = {0x00800000u, 0x3f800000u, 0x7f7fffffu, 0x7f800000u, 0xff800000u, 0x7fc00000u, 0x7f800001u};
    for (unsigned i = 0; i < sizeof fspecials / sizeof *fspecials; i++)
        if (check_norm("_fdnorm", fn, 1, fspecials[i])) return 1;

    printf("math_dexp_dnorm: ok (%llu calls)\n", (unsigned long long)count);
    return 0;
}
