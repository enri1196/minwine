// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M11: what BioShock's d3dx9_33.dll and d3dx10_33.dll, and the setups of the
// redistributables, import from msvcrt.dll. m11_wow64_msvcrt_d3dx builds it
// for x86.
//
// Self-checking against Learn and float.h; every function is looked up, since
// llvm-mingw links programs to ucrtbase.

#define WIN32_LEAN_AND_MEAN
#include <stddef.h>
#include <windows.h>

// memcpy and memset, in both widths.
#include "nocrt32.h"

// The headers' own macros.
#undef iswalpha
#undef iswdigit
#undef iswpunct
#undef iswspace

static HANDLE out;
static HMODULE crt;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static void *proc(const char *name) {
    void *p = (void *)GetProcAddress(crt, name);

    if (!p) {
        put("missing: ");
        put(name);
        put("\r\n");
        ExitProcess(99);
    }
    return p;
}

#define GET(ret, name, args) ret(__cdecl *name) args = (ret(__cdecl *) args)proc(#name)

static double from_bits(ULONGLONG bits) {
    double d;
    memcpy(&d, &bits, sizeof d);
    return d;
}

static void numbers(void) {
    static const struct {
        ULONGLONG bits;
        int want;
    } classes[] = {
        {0x7FF0000000000001, 0x001}, {0x7FF8000000000000, 0x002}, {0xFFF0000000000000, 0x004},
        {0xBFF0000000000000, 0x008}, {0x8000000000000001, 0x010}, {0x8000000000000000, 0x020},
        {0, 0x040},                  {1, 0x080},                  {0x3FF0000000000000, 0x100},
        {0x7FF0000000000000, 0x200},
    };
    GET(int *, _errno, (void));
    GET(int, _fpclass, (double));
    GET(int, _finite, (double));
    GET(int, _isnan, (double));
    GET(double, modf, (double, double *));
    GET(double, strtod, (const char *, char **));
    GET(long, atol, (const char *));
    GET(char *, _ultoa, (unsigned long, char *, int));
    const char *text = " -12.5e1xyz";
    char buf[40], *end = NULL;
    double whole = 0;
    BOOL ok = TRUE;
    int i;

    for (i = 0; i < 10; i++)
        ok &= _fpclass(from_bits(classes[i].bits)) == classes[i].want;
    check("_fpclass", ok);
    check("_finite", _finite(1.5) && !_finite(from_bits(classes[2].bits)) && !_finite(from_bits(classes[1].bits)));
    check("_isnan", _isnan(from_bits(classes[1].bits)) && !_isnan(1.5) && !_isnan(from_bits(classes[2].bits)));
    check("modf", modf(-3.25, &whole) == -0.25 && whole == -3.0);
    check("strtod", strtod(text, &end) == -125.0 && end == text + 8);
    check("strtod without a number", strtod("xyz", &end) == 0.0 && *end == 'x');
    *_errno() = 0;
    check("strtod out of range", _fpclass(strtod("1e999", NULL)) == 0x200 && *_errno() == 34);
    check("atol", atol(" -123456abc") == -123456 && atol("none") == 0);
    check("_ultoa", _ultoa(4294967295u, buf, 10) == buf && !lstrcmpA(buf, "4294967295") &&
                        !lstrcmpA(_ultoa(255, buf, 16), "ff"));
}

static void strings(void) {
    GET(int *, _errno, (void));
    GET(int, _snprintf, (char *, size_t, const char *, ...));
    GET(char *, _strlwr, (char *));
    GET(size_t, wcstombs, (char *, const WCHAR *, size_t));
    GET(int, iswalpha, (WCHAR));
    GET(int, iswdigit, (WCHAR));
    GET(int, iswpunct, (WCHAR));
    GET(int, iswspace, (WCHAR));
    char buf[64], upper[] = "MiXeD 12";

    memset(buf, 'x', sizeof buf);
    check("_snprintf", _snprintf(buf, sizeof buf, "%s %d %.2f %I64x %c", "ab", -7, 1.5, 0x123456789ABll, 'z') == 24 &&
                           !lstrcmpA(buf, "ab -7 1.50 123456789ab z"));
    memset(buf, 'x', sizeof buf);
    check("_snprintf fills without a terminator", _snprintf(buf, 4, "%d", 1234) == 4 && buf[3] == '4' && buf[4] == 'x');
    check("_snprintf cut off", _snprintf(buf, 3, "%d", 9876) == -1 && buf[2] == '7' && buf[3] == '4');
    check("_strlwr", _strlwr(upper) == upper && !lstrcmpA(upper, "mixed 12"));
    memset(buf, 'x', sizeof buf);
    check("wcstombs", wcstombs(buf, L"wide", sizeof buf) == 4 && !lstrcmpA(buf, "wide"));
    check("wcstombs, the size", wcstombs(NULL, L"wide", 0) == 4);
    memset(buf, 'x', sizeof buf);
    check("wcstombs cut off", wcstombs(buf, L"wide", 2) == 2 && buf[1] == 'i' && buf[2] == 'x');
    *_errno() = 0;
    check("wcstombs, no such character", wcstombs(buf, L"\x4E00", sizeof buf) == (size_t)-1 && *_errno() == 42);
    check("iswalpha", iswalpha('a') && iswalpha('Z') && !iswalpha('1') && !iswalpha(' '));
    check("iswdigit", iswdigit('7') && !iswdigit('a'));
    check("iswpunct", iswpunct('!') && !iswpunct('a') && !iswpunct(' '));
    check("iswspace", iswspace(' ') && iswspace('\t') && !iswspace('a'));
}

static BOOL two(const char *s) {
    return s[0] >= '0' && s[0] <= '9' && s[1] >= '0' && s[1] <= '9';
}

static void others(void) {
    GET(char *, _strdate, (char *));
    GET(char *, _strtime, (char *));
    GET(char *, _tempnam, (const char *, const char *));
    GET(int, _putenv, (const char *));
    GET(void, free, (void *));
    char buf[9], dir[MAX_PATH], given[MAX_PATH + 8], *a, *b;
    int n;

    check("_strdate", _strdate(buf) == buf && two(buf) && buf[2] == '/' && two(buf + 3) && buf[5] == '/' &&
                          two(buf + 6) && !buf[8]);
    check("_strtime", _strtime(buf) == buf && two(buf) && buf[2] == ':' && two(buf + 3) && buf[5] == ':' &&
                          two(buf + 6) && !buf[8]);

    n = GetTempPathA(MAX_PATH, dir);
    lstrcpyA(given, "TMP=");
    lstrcatA(given, dir);
    _putenv(given);
    a = _tempnam("C:\\windows", "m11");
    check("_tempnam in TMP", a && CompareStringA(LOCALE_INVARIANT, NORM_IGNORECASE, a, n, dir, n) == CSTR_EQUAL &&
                                 a[n] == 'm' && a[n + 1] == '1' && a[n + 2] == '1');
    check("nothing has the name", a && GetFileAttributesA(a) == INVALID_FILE_ATTRIBUTES);
    if (a)
        CloseHandle(CreateFileA(a, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL));
    b = _tempnam(NULL, "m11");
    check("the next is another", a && b && lstrcmpA(a, b));
    if (a)
        DeleteFileA(a);
    free(a);
    free(b);
    _putenv("TMP=C:\\none such");
    a = _tempnam("C:\\windows", "m11");
    check("else in dir", a && CompareStringA(LOCALE_INVARIANT, NORM_IGNORECASE, a, 14, "C:\\windows\\m11", 14) ==
                                  CSTR_EQUAL);
    free(a);
    a = _tempnam(NULL, "m11");
    check("else in the root", a && a[0] == '\\' && a[1] == 'm');
    free(a);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    crt = LoadLibraryA("msvcrt.dll");
    if (!crt)
        ExitProcess(98);
    numbers();
    strings();
    others();
    ExitProcess(fails);
}
