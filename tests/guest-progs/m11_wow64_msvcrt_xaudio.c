// arch: x86
// level: crt
//
// D1187: the functions of the 32-bit msvcrt.dll that Microsoft's own
// XAudio2_7.dll and XAPOFX1_5.dll import beyond what Visual C++ 6 programs
// use, called through GetProcAddress. The checks are Microsoft's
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
