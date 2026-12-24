// level: crt
//
// D1187, D1189: the functions of msvcrt.dll that Microsoft's own
// XAudio2_7.dll, X3DAudio1_7.dll and XAPOFX1_5.dll import beyond what Visual
// C++ 6 programs use, called through GetProcAddress. The checks are Microsoft's
// documentation's.
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

typedef double(__cdecl *math_fn)(double);
typedef void *(__cdecl *amalloc_fn)(size_t, size_t);
typedef void(__cdecl *afree_fn)(void *);
typedef double(__cdecl *math2_fn)(double, double);
typedef float(__cdecl *mathf_fn)(float);
typedef float(__cdecl *math2f_fn)(float, float);
typedef int(__cdecl *filter_fn)(unsigned long, void *);
typedef int(__cdecl *vsnw_fn)(wchar_t *, size_t, const wchar_t *, va_list);

static HMODULE crt;
static vsnw_fn vsnw;
static int bad;

static void check(const char *name, int ok)
{
    printf("%s: %s\n", name, ok ? "yes" : "NO");
    bad |= !ok;
}

static int fmt(wchar_t *b, size_t n, const wchar_t *f, ...)
{
    va_list va;
    va_start(va, f);
    int r = vsnw(b, n, f, va);
    va_end(va);
    return r;
}

static int near1(double a, double b)
{
    return a - b < 1e-15 && b - a < 1e-15;
}

static float callf(const char *name, float x)
{
    mathf_fn f = (mathf_fn)GetProcAddress(crt, name);
    return f ? f(x) : -99.0f;
}

static float call2f(const char *name, float x, float y)
{
    math2f_fn f = (math2f_fn)GetProcAddress(crt, name);
    return f ? f(x, y) : -99.0f;
}

static int near1f(float a, float b)
{
    return a - b < 1e-6f && b - a < 1e-6f;
}

int main(void)
{
    crt = LoadLibraryA("msvcrt.dll");
    math_fn msin = (math_fn)GetProcAddress(crt, "sin"), mcos = (math_fn)GetProcAddress(crt, "cos");
    math_fn msqrt = (math_fn)GetProcAddress(crt, "sqrt"), mceil = (math_fn)GetProcAddress(crt, "ceil");
    math_fn mfloor = (math_fn)GetProcAddress(crt, "floor");
    amalloc_fn am = (amalloc_fn)GetProcAddress(crt, "_aligned_malloc");
    afree_fn af = (afree_fn)GetProcAddress(crt, "_aligned_free");
    vsnw = (vsnw_fn)GetProcAddress(crt, "_vsnwprintf");
    int all = msin && mcos && msqrt && mceil && mfloor && am && af && vsnw;
    check("exports", all);
    if (!all)
        return 1;
    check("sin and cos", near1(msin(0.5), 0.479425538604203) && near1(mcos(0.5), 0.8775825618903728));
    check("sqrt, ceil and floor", msqrt(2.25) == 1.5 && mceil(-1.5) == -1.0 && mfloor(-1.5) == -2.0);

    math_fn mexp = (math_fn)GetProcAddress(crt, "exp"), mlog = (math_fn)GetProcAddress(crt, "log");
    math2_fn mpow = (math2_fn)GetProcAddress(crt, "pow");
    check("exp, log and pow", mexp && mlog && mpow && near1(mexp(-1.0), 0.36787944117144233) &&
                                  near1(mlog(2.0), 0.6931471805599453) && mpow(1.5, 3.0) == 3.375);
    check("float forms", near1f(callf("sinf", 0.5f), 0.47942554f) && near1f(callf("cosf", 0.5f), 0.87758256f) &&
                             near1f(callf("tanf", 0.5f), 0.54630249f) && near1f(callf("acosf", 0.5f), 1.0471976f) &&
                             near1f(callf("atanf", 0.5f), 0.46364761f) && callf("sqrtf", 2.25f) == 1.5f &&
                             callf("floorf", -1.5f) == -2.0f && call2f("powf", 1.5f, 3.0f) == 3.375f &&
                             near1f(call2f("atan2f", 1.0f, -1.0f), 2.3561945f));
    // An exception code the C runtime has no signal for: the search goes on.
    filter_fn filter = (filter_fn)GetProcAddress(crt, "_XcptFilter");
    check("exception filter", filter && filter(0xE0000001, NULL) == 0);
    check("_purecall is there", GetProcAddress(crt, "_purecall") != NULL);

    void *p = am(1000, 64);
    check("aligned block", p && !((uintptr_t)p & 63));
    if (p)
        memset(p, 1, 1000);
    af(p);
    af(NULL);

    wchar_t b[16];
    wmemset(b, L'#', 16);
    check("fits", fmt(b, 16, L"%d %s %hs", -7, L"wide", "ab") == 10 && !wcscmp(b, L"-7 wide ab"));
    wmemset(b, L'#', 16);
    check("fits without its NUL", fmt(b, 4, L"%04x", 0xabcd) == 4 && !wmemcmp(b, L"abcd##", 6));
    wmemset(b, L'#', 16);
    check("does not fit", fmt(b, 3, L"%s", L"longer") == -1 && !wmemcmp(b, L"lon##", 5));
    wchar_t c[32];
    check("two-slot arguments", fmt(c, 32, L"%.2f %I64d", 1.25, 1LL << 40) == 18 && !wcscmp(c, L"1.25 1099511627776"));
    return bad;
}
