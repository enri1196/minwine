// level: crt
//
// M11 (D1329): msvcrt's mathematics and floating-point control
// (tests/conformance/m11_b_p19_math). The scenarios are written from the C
// standard's definitions (C99 7.12, 7.20.6) and Microsoft Learn's pages of the
// functions with an underscore, not from another implementation's tests.
//
//   exact.*    arguments whose results the definitions give exactly
//   near.*     published constants (e, pi, Bessel functions of 1 from DLMF
//              table 10.75(i)) to 1e-14 relatively, 1e-6 for the float forms
//   error.*    errno of a domain, a pole and a range error, and what the
//              _matherr function sees and changes (Learn, "_matherr")
//   old.*      errno where msvcrt differs from ucrtbase (native run
//              51923981536, [math])
//   The float forms are minwine's in 32-bit code: Windows' 32-bit msvcrt.dll has
//   none (run 52106714478, where the 32-bit program therefore crashed).
//   control.*  the control word's fields and the status bits
//   same.*     each function's results have the bits of ucrtbase's for the
//              same arguments, a rule of minwine's (D1329) and not of Windows',
//              where 12 of the 52 differ (run 52106714478); a NaN is any NaN,
//              and the 32-bit pow and fmod differ for the arguments named at
//              own_answer (the same run)
#define F1(n) X(double, n, (double))
#define F2(n) X(double, n, (double, double))
#define S1(n) X(float, n, (float))
#define S2(n) X(float, n, (float, float))
#define DOUBLES1(Y) \
    Y(acos) Y(asin) Y(atan) Y(ceil) Y(cos) Y(cosh) Y(exp) Y(fabs) Y(floor) Y(log) Y(log10) Y(sin) Y(sinh) Y(sqrt) \
    Y(tan) Y(tanh) Y(_j0) Y(_j1) Y(_y0) Y(_y1) Y(_logb) Y(_chgsign)
#define DOUBLES2(Y) Y(atan2) Y(fmod) Y(pow) Y(_hypot) Y(_nextafter) Y(_copysign)
#define FLOATS1(Y) \
    Y(acosf) Y(asinf) Y(atanf) Y(ceilf) Y(cosf) Y(coshf) Y(expf) Y(floorf) Y(logf) Y(log10f) Y(sinf) Y(sinhf) \
    Y(sqrtf) Y(tanf) Y(_logbf) Y(_chgsignf)
#define FLOATS2(Y) Y(atan2f) Y(fmodf) Y(powf) Y(_hypotf) Y(_nextafterf) Y(_copysignf)
#define FUNCTIONS \
    DOUBLES1(F1) DOUBLES2(F2) FLOATS1(S1) FLOATS2(S2) \
    X(int *, _errno, (void)) X(int *, __fpecode, (void)) \
    X(void, __setusermatherr, (void *)) \
    X(double, _cabs, (struct _complex)) \
    X(double, _jn, (int, double)) X(double, _yn, (int, double)) \
    X(double, ldexp, (double, int)) X(double, _scalb, (double, long)) X(float, _scalbf, (float, long)) \
    X(double, frexp, (double, int *)) X(double, modf, (double, double *)) X(float, modff, (float, float *)) \
    X(int, _finite, (double)) X(int, _finitef, (float)) X(int, _fpclass, (double)) X(int, _fpclassf, (float)) \
    X(int, abs, (int)) X(long, labs, (long)) X(__int64, _abs64, (__int64)) \
    X(unsigned, _rotl, (unsigned, int)) X(unsigned, _rotr, (unsigned, int)) \
    X(unsigned long, _lrotl, (unsigned long, int)) X(unsigned long, _lrotr, (unsigned long, int)) \
    X(unsigned __int64, _rotl64, (unsigned __int64, int)) X(unsigned __int64, _rotr64, (unsigned __int64, int)) \
    X(unsigned, _control87, (unsigned, unsigned)) X(unsigned, _controlfp, (unsigned, unsigned)) \
    X(void, _set_controlfp, (unsigned, unsigned)) X(unsigned, _statusfp, (void)) X(unsigned, _clearfp, (void)) \
    X(void, _fpreset, (void))
#include <float.h>
#include <math.h>
#include <stdlib.h>
#include "m11_b_p19.h"

static unsigned long long bits(double x) {
    unsigned long long b;
    memcpy(&b, &x, 8);
    return b;
}

// Exactly `want`, the sign of a zero included.
static void exact(const char *name, double got, double want) {
    int ok = bits(got) == bits(want);
    printf("exact.%s: %g%s\n", name, got, ok ? "" : " WRONG");
    if (!ok)
        printf("  wanted %.17g, was %.17g\n", want, got), failures++;
}

static void near_to(const char *name, double got, double want, double relative) {
    int ok = got >= want - relative * fabs(want) && got <= want + relative * fabs(want);
    printf("near.%s: %.5f%s\n", name, got, ok ? "" : " WRONG");
    if (!ok)
        printf("  wanted %.17g, was %.17g\n", want, got), failures++;
}

static void exact_values(void) {
    const double inf = INFINITY;
    int e;
    double whole;
    float whole_f;
    exact("ceil", p_ceil(-1.5), -1);
    exact("ceil.zero", p_ceil(-0.25), -0.0);
    exact("floor", p_floor(-1.5), -2);
    exact("ceilf", p_ceilf(2.25f), 3);
    exact("floorf", p_floorf(-2.25f), -3);
    exact("fabs", p_fabs(-0.0), 0);
    exact("sqrt", p_sqrt(144), 12);
    exact("sqrtf", p_sqrtf(0.25f), 0.5);
    exact("exp", p_exp(0), 1);
    exact("expf", p_expf(-inf), 0);
    exact("log", p_log(1), 0);
    exact("logf", p_logf(1), 0);
    exact("log10", p_log10(1000), 3);
    exact("log10f", p_log10f(100), 2);
    exact("sin", p_sin(-0.0), -0.0);
    exact("cos", p_cos(0), 1);
    exact("cosf", p_cosf(0), 1);
    exact("coshf", p_coshf(0), 1);
    exact("sinhf", p_sinhf(-0.0f), -0.0);
    exact("fmod", p_fmod(-7, 3), -1);
    exact("fmodf", p_fmodf(7.5f, 2), 1.5);
    exact("pow", p_pow(-2, 3), -8);
    // C99 says 1; the 32-bit msvcrt gives the NaN (native run 51923981536, [math]).
    if (sizeof(void *) == 8)
        exact("pow.zero", p_pow(NAN, 0), 1);
    else
        yes("exact.pow.zero-is-nan", p_pow(NAN, 0) != p_pow(NAN, 0));
    exact("powf", p_powf(2, -2), 0.25);
    exact("hypot", p__hypot(5, -12), 13);
    exact("hypotf", p__hypotf(3, 4), 5);
    exact("hypot.inf", p__hypot(-inf, 1), inf);
    struct _complex z = {8, 15};
    exact("cabs", p__cabs(z), 17);
    exact("ldexp", p_ldexp(0.75, 4), 12);
    exact("scalb", p__scalb(3, -1), 1.5);
    exact("scalbf", p__scalbf(3, 2), 12);
    exact("frexp", p_frexp(-12, &e), -0.75);
    check("exact.frexp.exponent", e, 4);
    exact("modf", p_modf(-3.25, &whole), -0.25);
    exact("modf.whole", whole, -3);
    exact("modff", p_modff(6.5f, &whole_f), 0.5);
    exact("modff.whole", whole_f, 6);
    exact("logb", p__logb(0.3), -2);
    exact("logbf", p__logbf(1000), 9);
    exact("nextafter", p__nextafter(1, 2), 1 + DBL_EPSILON);
    exact("nextafterf", p__nextafterf(1, 2), 1 + FLT_EPSILON);
    exact("copysign", p__copysign(3, -0.0), -3);
    exact("copysignf", p__copysignf(-3, 1), 3);
    exact("chgsign", p__chgsign(0), -0.0);
    exact("chgsignf", p__chgsignf(-2), 2);
    exact("jn.zero", p__jn(3, 0), 0);
    HMODULE m = GetModuleHandleW(MODULE);
    double *huge = (double *)(void *)GetProcAddress(m, "_HUGE");
    yes("exact.HUGE", huge && *huge == inf);
    check("exact.finite", p__finite(DBL_MAX) != 0 && !p__finite(-inf) && !p__finite(NAN), 1);
    check("exact.finitef", p__finitef(FLT_MIN) != 0 && !p__finitef((float)inf), 1);
    static const struct { double x; int want; } class[] = {
        {-INFINITY, _FPCLASS_NINF}, {-1, _FPCLASS_NN}, {-0x1p-1070, _FPCLASS_ND}, {-0.0, _FPCLASS_NZ},
        {0, _FPCLASS_PZ}, {0x1p-1070, _FPCLASS_PD}, {1, _FPCLASS_PN}, {INFINITY, _FPCLASS_PINF}, {NAN, _FPCLASS_QNAN}};
    int right = 0, right_f = 0;
    for (int i = 0; i < 9; i++) {
        right += p__fpclass(class[i].x) == class[i].want;
        float x = i == 2 ? -0x1p-140f : i == 5 ? 0x1p-140f : (float)class[i].x;
        right_f += p__fpclassf(x) == class[i].want;
    }
    check("exact.fpclass", right, 9);
    check("exact.fpclassf", right_f, 9);
    check("exact.abs", p_abs(-5), 5);
    check("exact.labs", p_labs(-70000), 70000);
    check("exact.abs64", p__abs64(-0x123456789a), 0x123456789a);
    div_t(__cdecl *divide)(int, int) = (void *)GetProcAddress(m, "div");
    ldiv_t(__cdecl *divide_long)(long, long) = (void *)GetProcAddress(m, "ldiv");
    div_t d = divide(-17, 5);
    ldiv_t l = divide_long(17, -5);
    check("exact.div", d.quot == -3 && d.rem == -2, 1);
    check("exact.ldiv", l.quot == -3 && l.rem == 2, 1);
    check("exact.rotl", p__rotl(0x80000001, 4), 0x18);
    check("exact.rotr", p__rotr(0x18, 4), 0x80000001);
    check("exact.lrotl", p__lrotl(0x80000001, 36), 0x18);
    check("exact.lrotr", p__lrotr(3, 1), 0x80000001);
    check("exact.rotl64", p__rotl64(0x8000000000000001, 4) == 0x18, 1);
    check("exact.rotr64", p__rotr64(0x18, 4) == 0x8000000000000001, 1);
}

static void near_values(void) {
    const double pi = 3.14159265358979324, e = 2.71828182845904524, d = 1e-14, s = 1e-6;
    near_to("exp", p_exp(1), e, d);
    near_to("expf", p_expf(1), e, s);
    near_to("log", p_log(10), 2.30258509299404568, d);
    near_to("logf", p_logf(10), 2.30258509299404568, s);
    near_to("acos", p_acos(-1), pi, d);
    near_to("acosf", p_acosf(-1), pi, s);
    near_to("asin", p_asin(0.5), pi / 6, d);
    near_to("asinf", p_asinf(0.5f), pi / 6, s);
    near_to("atan", p_atan(1), pi / 4, d);
    near_to("atanf", p_atanf(1), pi / 4, s);
    near_to("atan2", p_atan2(1, -1), 3 * pi / 4, d);
    near_to("atan2f", p_atan2f(-1, -1), -3 * pi / 4, s);
    near_to("sin", p_sin(pi / 6), 0.5, d);
    near_to("sinf", p_sinf((float)(pi / 6)), 0.5, s);
    near_to("cos", p_cos(pi / 3), 0.5, d);
    near_to("tan", p_tan(pi / 4), 1, d);
    near_to("tanf", p_tanf((float)(pi / 4)), 1, s);
    near_to("sinh", p_sinh(1), (e - 1 / e) / 2, d);
    near_to("sinhf", p_sinhf(1), (e - 1 / e) / 2, s);
    near_to("cosh", p_cosh(1), (e + 1 / e) / 2, d);
    near_to("coshf", p_coshf(1), (e + 1 / e) / 2, s);
    near_to("tanh", p_tanh(1), (e * e - 1) / (e * e + 1), d);
    near_to("j0", p__j0(1), 0.76519768655796655, d);
    near_to("j1", p__j1(1), 0.44005058574493352, d);
    near_to("j2", p__jn(2, 1), 0.11490348493190048, d);
    near_to("y0", p__y0(1), 0.08825696421567696, 1e-13);
    near_to("y1", p__y1(1), -0.78121282130028872, d);
    near_to("y2", p__yn(2, 1), -1.65068260681625436, d);
}

static int calls, kind;
static char called[16];
static double args[2], answer;
static int result;
static int __cdecl handler(struct _exception *x) {
    calls++;
    kind = x->type;
    strncpy(called, x->name, 15);
    args[0] = x->arg1, args[1] = x->arg2;
    x->retval = answer;
    return result;
}

#define ERROR_OF(name, call, error) \
    do { \
        *p__errno() = 0; \
        volatile double r_ = call; \
        (void)r_; \
        check("error." name, *p__errno(), error); \
    } while (0)

static void errors(void) {
    ERROR_OF("sqrt", p_sqrt(-1), EDOM);
    ERROR_OF("sqrtf", p_sqrtf(-1), EDOM);
    ERROR_OF("log.zero", p_log(0), ERANGE);
    ERROR_OF("log.negative", p_log(-1), EDOM);
    ERROR_OF("logf.negative", p_logf(-1), EDOM);
    ERROR_OF("log10f.negative", p_log10f(-1), EDOM);
    ERROR_OF("acosf", p_acosf(2), EDOM);
    ERROR_OF("asinf", p_asinf(-2), EDOM);
    ERROR_OF("exp.over", p_exp(1000), ERANGE);
    ERROR_OF("expf.over", p_expf(1000), ERANGE);
    ERROR_OF("coshf.over", p_coshf(1000), ERANGE);
    ERROR_OF("sinhf.over", p_sinhf(1000), ERANGE);
    ERROR_OF("pow.over", p_pow(10, 400), ERANGE);
    ERROR_OF("powf.domain", p_powf(-1, 0.5f), EDOM);
    ERROR_OF("fmodf.zero", p_fmodf(1, 0), EDOM);
    ERROR_OF("hypot.over", p__hypot(1e308, 1.7e308), ERANGE);
    ERROR_OF("scalbf.over", p__scalbf(1, 1000), ERANGE);
    ERROR_OF("y0.negative", p__y0(-1), EDOM);
    ERROR_OF("yn.negative", p__yn(2, -1), EDOM);
    ERROR_OF("sin.none", p_sin(1), 0);
    p___setusermatherr((void *)handler);
    answer = 42, result = 1;
    *p__errno() = 0;
    double r = p__hypot(1e308, 1.7e308);
    check("matherr.handled", r == 42 && calls == 1 && *p__errno() == 0, 1);
    check("matherr.kind", kind, _OVERFLOW);
    text("matherr.name", called, "_hypot");
    // Something else on Windows (run 52106714478), which does not show it.
    printf("observe matherr.arguments: %g %g\n", args[0], args[1]);
    result = 0;
    r = p_logf(-1);
    // Two calls on Windows too, but one of the other three is not so there.
    check("matherr.declined", calls, 2);
    printf("observe matherr.declined: %d %d %d\n", r != r, kind, *p__errno());
    p___setusermatherr(NULL);
    p_logf(-1);
    check("matherr.removed", calls, 2);
}

static void old_errors(void) {
    volatile double inf = INFINITY, nan = NAN;
#define OLD(name, call, error) \
    do { \
        *p__errno() = 0; \
        volatile double r_ = call; \
        (void)r_; \
        check("old." name, *p__errno(), error); \
    } while (0)
    OLD("exp.infinity", p_exp(inf), 0);
    OLD("exp.minus-infinity", p_exp(-inf), 0);
    OLD("exp.nan", p_exp(nan), EDOM);
    OLD("atan.nan", p_atan(nan), EDOM);
    OLD("tanh.nan", p_tanh(-nan), EDOM);
    OLD("atan.infinity", p_atan(inf), 0);
    OLD("tanh.infinity", p_tanh(-inf), 0);
}

static void control(void) {
    unsigned first = p__control87(0, 0);
    check("control.exceptions", first & _MCW_EM & ~_EM_DENORMAL, _MCW_EM & ~_EM_DENORMAL);
    check("control.rounding", first & _MCW_RC, _RC_NEAR);
    check("control.up", p__controlfp(_RC_UP, _MCW_RC) & _MCW_RC, _RC_UP);
    volatile double one = 1, three = 3;
    check("control.up.divides", one / three > 0x1.5555555555555p-2, 1);
    p__set_controlfp(_RC_CHOP, _MCW_RC);
    check("control.chop", p__control87(0, 0) & _MCW_RC, _RC_CHOP);
    p__fpreset();
    check("control.reset", p__control87(0, 0) & (_MCW_RC | _MCW_EM), _RC_NEAR | (first & _MCW_EM));
    // Learn: _controlfp does not change the denormal exception's mask.
    unsigned before = p__control87(_EM_DENORMAL, _EM_DENORMAL);
    check("control.denormal", (p__controlfp(0, _EM_DENORMAL) ^ before) & _EM_DENORMAL, 0);
    p__clearfp();
    check("status.clear", p__statusfp(), 0);
    volatile double zero = 0;
    volatile double q = one / zero;
    (void)q;
    check("status.zerodivide", p__statusfp(), _SW_ZERODIVIDE);
    q = one / three;
    check("status.inexact", p__clearfp(), _SW_ZERODIVIDE | _SW_INEXACT);
    check("status.cleared", p__statusfp(), 0);
    int *code = p___fpecode();
    *code = _FPE_OVERFLOW;
    check("fpecode", *p___fpecode(), _FPE_OVERFLOW);
}

static int same(double a, double b) { return bits(a) == bits(b) || (a != a && b != b); }

// The 32-bit msvcrt's pow of a NaN and 0 or of 1 and a NaN is a NaN, its fmod by
// an infinity an error, and its fmod of -0 is 0.
static int own_answer(const char *name, double x, double y) {
    if (sizeof(void *) == 8)
        return 0;
    return !strncmp(name, "pow", 3) ? x != x || y != y : !strncmp(name, "fmod", 4) && (isinf(y) || x == 0);
}

static void ucrt(void) {
    static const double inputs[] = {0,    -0.0,  0.1,   0.5, 1,       1.5,     2,         3.7,       10,   100.25, 1e-5, 1e-300,
                                    1e10, 1e300, 710.5, 745, 1e-320, 0x1p-30, INFINITY, -INFINITY, NAN,  -0.3,   -1,   -2.5,
                                    -40,  -1e7,  -800,  88.9, 0x1p-149, 0x1p128, 0x1.fffffep127, 12345.678};
    const int count = sizeof inputs / sizeof *inputs;
    HMODULE u = LoadLibraryW(L"ucrtbase.dll");
    int functions = 0, wrong = 0;
#define FIND(n) n##_t f = (n##_t)(void *)GetProcAddress(u, #n); functions++; int bad = !f;
#define END(n) if (bad) printf("same.%s: no WRONG\n", #n), wrong++; }
#define D1(n) { FIND(n) for (int i = 0; f && i < count; i++) bad |= !same(f(inputs[i]), p_##n(inputs[i])); END(n)
#define D2(n) { FIND(n) for (int i = 0; f && i < count * count; i++) { \
    double x = inputs[i / count], y = inputs[i % count]; bad |= !own_answer(#n, x, y) && !same(f(x, y), p_##n(x, y)); } END(n)
#define G1(n) { FIND(n) for (int i = 0; f && i < count; i++) \
    bad |= !same(f((float)inputs[i]), p_##n((float)inputs[i])); END(n)
#define G2(n) { FIND(n) for (int i = 0; f && i < count * count; i++) { \
    float x = (float)inputs[i / count], y = (float)inputs[i % count]; bad |= !own_answer(#n, x, y) && !same(f(x, y), p_##n(x, y)); } END(n)
#define N2(n) { FIND(n) for (int i = 0; f && i < count * 5; i++) \
    bad |= !same(f(i % 5, inputs[i / 5]), p_##n(i % 5, inputs[i / 5])); END(n)
    DOUBLES1(D1) DOUBLES2(D2) FLOATS1(G1) FLOATS2(G2) N2(_jn) N2(_yn)
    printf("same.functions: %d\n", functions);
    check("same.wrong", wrong, 0);
}

int main(void) {
    load();
    exact_values();
    near_values();
    errors();
    old_errors();
    control();
    ucrt();
    return done();
}
