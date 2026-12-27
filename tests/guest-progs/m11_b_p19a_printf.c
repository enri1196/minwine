// level: crt
//
// M11 (D1328): msvcrt's printf family against Wine's
// (tests/conformance/m11_b_p19a_printf). Each line of output is what _snprintf
// (or _snwprintf) gives for a format; the 41 other forms, among them the ones
// with a va_list, are called with the same arguments and named only when they
// give something else. The 32 that write to a stream or to stdout, which is a
// file here, are each shown once, in text and in binary mode.
//
// Not here, but in m11_b_p19a_learn: the _l, _p and _s_l forms of printf and
// the _p and _s_l ones of wprintf, which Wine has not; _vswprintf_l, which
// crashes there with the count Learn gives it; output that does not fit, positional arguments, bad
// arguments; and the console's in m11_b_p19a_console.
#define MORE \
    X(int, _snprintf, (char *, size_t, S, ...)) \
    X(int, _snprintf_l, (char *, size_t, S, _locale_t, ...)) \
    X(int, _snprintf_c, (char *, size_t, S, ...)) \
    X(int, _snprintf_c_l, (char *, size_t, S, _locale_t, ...)) \
    X(int, _snprintf_s, (char *, size_t, size_t, S, ...)) \
    X(int, _snprintf_s_l, (char *, size_t, size_t, S, _locale_t, ...)) \
    X(int, _sprintf_l, (char *, S, _locale_t, ...)) \
    X(int, _sprintf_p_l, (char *, size_t, S, _locale_t, ...)) \
    X(int, _sprintf_s_l, (char *, size_t, S, _locale_t, ...)) \
    X(int, _scprintf, (S, ...)) \
    X(int, _scprintf_l, (S, _locale_t, ...)) \
    X(int, _scprintf_p_l, (S, _locale_t, ...)) \
    X(int, _vsnprintf_l, (char *, size_t, S, _locale_t, va_list)) \
    X(int, _vsnprintf_c, (char *, size_t, S, va_list)) \
    X(int, _vsnprintf_c_l, (char *, size_t, S, _locale_t, va_list)) \
    X(int, _vsnprintf_s, (char *, size_t, size_t, S, va_list)) \
    X(int, _vsnprintf_s_l, (char *, size_t, size_t, S, _locale_t, va_list)) \
    X(int, _vsprintf_l, (char *, S, _locale_t, va_list)) \
    X(int, _vsprintf_p, (char *, size_t, S, va_list)) \
    X(int, _vsprintf_p_l, (char *, size_t, S, _locale_t, va_list)) \
    X(int, _vsprintf_s_l, (char *, size_t, S, _locale_t, va_list)) \
    X(int, _vscprintf_l, (S, _locale_t, va_list)) \
    X(int, _vscprintf_p_l, (S, _locale_t, va_list)) \
    X(int, _snwprintf, (wchar_t *, size_t, W, ...)) \
    X(int, _snwprintf_l, (wchar_t *, size_t, W, _locale_t, ...)) \
    X(int, _snwprintf_s, (wchar_t *, size_t, size_t, W, ...)) \
    X(int, _snwprintf_s_l, (wchar_t *, size_t, size_t, W, _locale_t, ...)) \
    X(int, _scwprintf, (W, ...)) \
    X(int, _scwprintf_l, (W, _locale_t, ...)) \
    X(int, _scwprintf_p_l, (W, _locale_t, ...)) \
    X(int, _vsnwprintf, (wchar_t *, size_t, W, va_list)) \
    X(int, _vsnwprintf_l, (wchar_t *, size_t, W, _locale_t, va_list)) \
    X(int, _vsnwprintf_s, (wchar_t *, size_t, size_t, W, va_list)) \
    X(int, _vsnwprintf_s_l, (wchar_t *, size_t, size_t, W, _locale_t, va_list)) \
    X(int, vswprintf, (wchar_t *, W, va_list)) \
    X(int, _vswprintf_c, (wchar_t *, size_t, W, va_list)) \
    X(int, _vswprintf_c_l, (wchar_t *, size_t, W, _locale_t, va_list)) \
    X(int, _vswprintf_p_l, (wchar_t *, size_t, W, _locale_t, va_list)) \
    X(int, vswprintf_s, (wchar_t *, size_t, W, va_list)) \
    X(int, _vswprintf_s_l, (wchar_t *, size_t, W, _locale_t, va_list)) \
    X(int, _vscwprintf, (W, va_list)) \
    X(int, _vscwprintf_l, (W, _locale_t, va_list)) \
    X(int, _vscwprintf_p_l, (W, _locale_t, va_list)) \
    X(int, _fprintf_l, (F *, S, _locale_t, ...)) \
    X(int, _vfprintf_l, (F *, S, _locale_t, va_list)) \
    X(int, _fprintf_p, (F *, S, ...)) \
    X(int, _vfprintf_p, (F *, S, va_list)) \
    X(int, _fprintf_p_l, (F *, S, _locale_t, ...)) \
    X(int, _vfprintf_p_l, (F *, S, _locale_t, va_list)) \
    X(int, fprintf_s, (F *, S, ...)) \
    X(int, vfprintf_s, (F *, S, va_list)) \
    X(int, _fprintf_s_l, (F *, S, _locale_t, ...)) \
    X(int, _vfprintf_s_l, (F *, S, _locale_t, va_list)) \
    X(int, _fwprintf_l, (F *, W, _locale_t, ...)) \
    X(int, _vfwprintf_l, (F *, W, _locale_t, va_list)) \
    X(int, _fwprintf_p, (F *, W, ...)) \
    X(int, _vfwprintf_p, (F *, W, va_list)) \
    X(int, _fwprintf_p_l, (F *, W, _locale_t, ...)) \
    X(int, _vfwprintf_p_l, (F *, W, _locale_t, va_list)) \
    X(int, fwprintf_s, (F *, W, ...)) \
    X(int, vfwprintf_s, (F *, W, va_list)) \
    X(int, _fwprintf_s_l, (F *, W, _locale_t, ...)) \
    X(int, _vfwprintf_s_l, (F *, W, _locale_t, va_list)) \
    X(int, fwprintf, (F *, W, ...)) \
    X(int, vfwprintf, (F *, W, va_list)) \
    X(int, printf_s, (S, ...)) \
    X(int, vprintf_s, (S, va_list)) \
    X(int, printf, (S, ...)) \
    X(int, vprintf, (S, va_list)) \
    X(int, _wprintf_l, (W, _locale_t, ...)) \
    X(int, _vwprintf_l, (W, _locale_t, va_list)) \
    X(int, wprintf_s, (W, ...)) \
    X(int, vwprintf_s, (W, va_list)) \
    X(int, wprintf, (W, ...)) \
    X(int, vwprintf, (W, va_list)) \
    X(size_t, fread, (void *, size_t, size_t, F *))
#include "m11_b_p19a.h"

// A variadic function that hands its va_list to msvcrt's `name`.
#define V(name, params, call) \
    static int v_##name params { \
        va_list ap; \
        va_start(ap, f); \
        int r = p_##name call; \
        va_end(ap); \
        return r; \
    }
V(_vsnprintf_l, (char *b, size_t n, S f, ...), (b, n, f, NULL, ap))
V(_vsnprintf_c, (char *b, size_t n, S f, ...), (b, n, f, ap))
V(_vsnprintf_c_l, (char *b, size_t n, S f, ...), (b, n, f, NULL, ap))
V(_vsnprintf_s, (char *b, size_t n, S f, ...), (b, n, n - 1, f, ap))
V(_vsnprintf_s_l, (char *b, size_t n, S f, ...), (b, n, _TRUNCATE, f, NULL, ap))
V(_vsprintf_l, (char *b, size_t n, S f, ...), (b, f, NULL, ap))
V(_vsprintf_p, (char *b, size_t n, S f, ...), (b, n, f, ap))
V(_vsprintf_p_l, (char *b, size_t n, S f, ...), (b, n, f, NULL, ap))
V(_vsprintf_s_l, (char *b, size_t n, S f, ...), (b, n, f, NULL, ap))
V(_vscprintf_l, (char *b, size_t n, S f, ...), (f, NULL, ap))
V(_vscprintf_p_l, (char *b, size_t n, S f, ...), (f, NULL, ap))
V(_vsnwprintf, (wchar_t *b, size_t n, W f, ...), (b, n, f, ap))
V(_vsnwprintf_l, (wchar_t *b, size_t n, W f, ...), (b, n, f, NULL, ap))
V(_vsnwprintf_s, (wchar_t *b, size_t n, W f, ...), (b, n, n - 1, f, ap))
V(_vsnwprintf_s_l, (wchar_t *b, size_t n, W f, ...), (b, n, _TRUNCATE, f, NULL, ap))
V(vswprintf, (wchar_t *b, size_t n, W f, ...), (b, f, ap))
V(_vswprintf_c, (wchar_t *b, size_t n, W f, ...), (b, n, f, ap))
V(_vswprintf_c_l, (wchar_t *b, size_t n, W f, ...), (b, n, f, NULL, ap))
V(_vswprintf_p_l, (wchar_t *b, size_t n, W f, ...), (b, n, f, NULL, ap))
V(vswprintf_s, (wchar_t *b, size_t n, W f, ...), (b, n, f, ap))
V(_vswprintf_s_l, (wchar_t *b, size_t n, W f, ...), (b, n, f, NULL, ap))
V(_vscwprintf, (wchar_t *b, size_t n, W f, ...), (f, ap))
V(_vscwprintf_l, (wchar_t *b, size_t n, W f, ...), (f, NULL, ap))
V(_vscwprintf_p_l, (wchar_t *b, size_t n, W f, ...), (f, NULL, ap))
V(_vfprintf_l, (S f, ...), (STD(1), f, NULL, ap))
V(_vfprintf_p, (S f, ...), (STD(1), f, ap))
V(_vfprintf_p_l, (S f, ...), (STD(1), f, NULL, ap))
V(vfprintf_s, (S f, ...), (STD(1), f, ap))
V(_vfprintf_s_l, (S f, ...), (STD(1), f, NULL, ap))
V(_vfwprintf_l, (W f, ...), (STD(1), f, NULL, ap))
V(_vfwprintf_p, (W f, ...), (STD(1), f, ap))
V(_vfwprintf_p_l, (W f, ...), (STD(1), f, NULL, ap))
V(vfwprintf_s, (W f, ...), (STD(1), f, ap))
V(_vfwprintf_s_l, (W f, ...), (STD(1), f, NULL, ap))
V(vfwprintf, (W f, ...), (STD(1), f, ap))
V(vprintf_s, (S f, ...), (f, ap))
V(vprintf, (S f, ...), (f, ap))
V(_vwprintf_l, (W f, ...), (f, NULL, ap))
V(vwprintf_s, (W f, ...), (f, ap))
V(vwprintf, (W f, ...), (f, ap))

static char want[300], out[300];
static wchar_t wwant[300], wout[300];

// One form against the first: its result, its text, and nothing after the NUL
// but what was there.
#define CHECK(name, call) \
    FILL(GOT); \
    { int r = call; if (r != len || memcmp(GOT, WANT, sizeof *GOT * (len + 1))) printf("  %s differs: %d %s\n", name, r, SHOW(GOT, 40)); }
#define LENGTH(name, call) \
    { int r = call; if (r != len) printf("  %s differs: %d\n", name, r); }

#define NARROW(format, ...) { \
    const char *f = format; \
    char *b = out; \
    size_t n = 300; \
    FILL(want); \
    int len = p__snprintf(want, n, f, ##__VA_ARGS__); \
    printf("%s: %d %s\n", #format, len, bytes(want, len < 0 ? 0 : len + 1)); \
    CHECK("_snprintf", p__snprintf(b, n, f, ##__VA_ARGS__)); \
    CHECK("_snprintf_l", p__snprintf_l(b, n, f, NULL, ##__VA_ARGS__)); \
    CHECK("_snprintf_c", p__snprintf_c(b, n, f, ##__VA_ARGS__)); \
    CHECK("_snprintf_c_l", p__snprintf_c_l(b, n, f, NULL, ##__VA_ARGS__)); \
    CHECK("_snprintf_s", p__snprintf_s(b, n, n - 1, f, ##__VA_ARGS__)); \
    CHECK("_snprintf_s_l", p__snprintf_s_l(b, n, _TRUNCATE, f, NULL, ##__VA_ARGS__)); \
    CHECK("_sprintf_l", p__sprintf_l(b, f, NULL, ##__VA_ARGS__)); \
    CHECK("_sprintf_p_l", p__sprintf_p_l(b, n, f, NULL, ##__VA_ARGS__)); \
    CHECK("_sprintf_s_l", p__sprintf_s_l(b, n, f, NULL, ##__VA_ARGS__)); \
    LENGTH("_scprintf", p__scprintf(f, ##__VA_ARGS__)); \
    LENGTH("_scprintf_l", p__scprintf_l(f, NULL, ##__VA_ARGS__)); \
    LENGTH("_scprintf_p_l", p__scprintf_p_l(f, NULL, ##__VA_ARGS__)); \
    CHECK("_vsnprintf_l", v__vsnprintf_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsnprintf_c", v__vsnprintf_c(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsnprintf_c_l", v__vsnprintf_c_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsnprintf_s", v__vsnprintf_s(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsnprintf_s_l", v__vsnprintf_s_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsprintf_l", v__vsprintf_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsprintf_p", v__vsprintf_p(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsprintf_p_l", v__vsprintf_p_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsprintf_s_l", v__vsprintf_s_l(b, n, f, ##__VA_ARGS__)); \
    LENGTH("_vscprintf_l", v__vscprintf_l(b, n, f, ##__VA_ARGS__)); \
    LENGTH("_vscprintf_p_l", v__vscprintf_p_l(b, n, f, ##__VA_ARGS__)); \
    }

#define WIDE(format, ...) { \
    const wchar_t *f = format; \
    wchar_t *b = wout; \
    size_t n = 300; \
    FILL(wwant); \
    int len = p__snwprintf(wwant, n, f, ##__VA_ARGS__); \
    printf("%s: %d %s\n", #format, len, units(wwant, len < 0 ? 0 : len + 1)); \
    CHECK("_snwprintf", p__snwprintf(b, n, f, ##__VA_ARGS__)); \
    CHECK("_snwprintf_l", p__snwprintf_l(b, n, f, NULL, ##__VA_ARGS__)); \
    CHECK("_snwprintf_s", p__snwprintf_s(b, n, n - 1, f, ##__VA_ARGS__)); \
    CHECK("_snwprintf_s_l", p__snwprintf_s_l(b, n, _TRUNCATE, f, NULL, ##__VA_ARGS__)); \
    LENGTH("_scwprintf", p__scwprintf(f, ##__VA_ARGS__)); \
    LENGTH("_scwprintf_l", p__scwprintf_l(f, NULL, ##__VA_ARGS__)); \
    LENGTH("_scwprintf_p_l", p__scwprintf_p_l(f, NULL, ##__VA_ARGS__)); \
    CHECK("_vsnwprintf", v__vsnwprintf(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsnwprintf_l", v__vsnwprintf_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsnwprintf_s", v__vsnwprintf_s(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vsnwprintf_s_l", v__vsnwprintf_s_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("vswprintf", v_vswprintf(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vswprintf_c", v__vswprintf_c(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vswprintf_c_l", v__vswprintf_c_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vswprintf_p_l", v__vswprintf_p_l(b, n, f, ##__VA_ARGS__)); \
    CHECK("vswprintf_s", v_vswprintf_s(b, n, f, ##__VA_ARGS__)); \
    CHECK("_vswprintf_s_l", v__vswprintf_s_l(b, n, f, ##__VA_ARGS__)); \
    LENGTH("_vscwprintf", v__vscwprintf(b, n, f, ##__VA_ARGS__)); \
    LENGTH("_vscwprintf_l", v__vscwprintf_l(b, n, f, ##__VA_ARGS__)); \
    LENGTH("_vscwprintf_p_l", v__vscwprintf_p_l(b, n, f, ##__VA_ARGS__)); \
    }

static void strings(void) {
#define GOT out
#define WANT want
#define SHOW bytes
    NARROW("%d items at %5.1f%%, %-6s|%6s|", 12, 99.55, "left", "right")
    NARROW("[%+08d] [% d] [%#010x] [%-#8o] [%.4u]", 77, 77, 0xfaceu, 0777u, 9u)
    NARROW("%c%c%c %hc %lc", 'x', 'y', 'z', 'q', L'w')
    NARROW("%s and %ls, %S, %.3s, %*.*s", "bytes", L"units", L"more", "cutting", 7, 2, "stars")
    NARROW("%I64d %I64u %I32d %hd %ld", -9000000000LL, 18000000000000000000ULL, -32, 70000, -8L)
    NARROW("%.10e|%G|%g|%f", 3.0e-7, 6.02e23, 100000.0, 1234567.891)
    NARROW("nothing to convert")
    NARROW("")
#undef GOT
#undef WANT
#undef SHOW
#define GOT wout
#define WANT wwant
#define SHOW units
    WIDE(L"%d items at %5.1f%%, %-6s|%6s|", 12, 99.55, L"left", L"right")
    WIDE(L"[%+08d] [% d] [%#010x] [%-#8o] [%.4u]", 77, 77, 0xfaceu, 0777u, 9u)
    WIDE(L"%c%c %hc %lc %C", 'x', 0x3b1, 'q', L'w', 'e')
    WIDE(L"%s and %hs, %S, %.3s, %*.*s", L"units", "bytes", "more", L"cutting", 7, 2, L"stars")
    WIDE(L"%I64d %I64u %I32d %hd %ld", -9000000000LL, 18000000000000000000ULL, -32, 70000, -8L)
    WIDE(L"%.10e|%G|%g|%f", 3.0e-7, 6.02e23, 100000.0, 1234567.891)
    WIDE(L"nothing to convert")
#undef GOT
#undef WANT
#undef SHOW
}

static int result[64], results;
static const char *result_of[64];
#define LINE(name, call) { int r = call; result_of[results] = name; result[results++] = r; }

#define NARROW_LINES(format, ...) { \
    const char *f = format; \
    LINE("_fprintf_l", p__fprintf_l(STD(1), f, NULL, ##__VA_ARGS__)); \
    LINE("_vfprintf_l", v__vfprintf_l(f, ##__VA_ARGS__)); \
    LINE("_fprintf_p", p__fprintf_p(STD(1), f, ##__VA_ARGS__)); \
    LINE("_vfprintf_p", v__vfprintf_p(f, ##__VA_ARGS__)); \
    LINE("_fprintf_p_l", p__fprintf_p_l(STD(1), f, NULL, ##__VA_ARGS__)); \
    LINE("_vfprintf_p_l", v__vfprintf_p_l(f, ##__VA_ARGS__)); \
    LINE("fprintf_s", p_fprintf_s(STD(1), f, ##__VA_ARGS__)); \
    LINE("vfprintf_s", v_vfprintf_s(f, ##__VA_ARGS__)); \
    LINE("_fprintf_s_l", p__fprintf_s_l(STD(1), f, NULL, ##__VA_ARGS__)); \
    LINE("_vfprintf_s_l", v__vfprintf_s_l(f, ##__VA_ARGS__)); \
    LINE("printf_s", p_printf_s(f, ##__VA_ARGS__)); \
    LINE("vprintf_s", v_vprintf_s(f, ##__VA_ARGS__)); \
    LINE("printf", p_printf(f, ##__VA_ARGS__)); \
    LINE("vprintf", v_vprintf(f, ##__VA_ARGS__)); \
    }
#define WIDE_LINES(format, ...) { \
    const wchar_t *f = format; \
    LINE("_fwprintf_l", p__fwprintf_l(STD(1), f, NULL, ##__VA_ARGS__)); \
    LINE("_vfwprintf_l", v__vfwprintf_l(f, ##__VA_ARGS__)); \
    LINE("_fwprintf_p", p__fwprintf_p(STD(1), f, ##__VA_ARGS__)); \
    LINE("_vfwprintf_p", v__vfwprintf_p(f, ##__VA_ARGS__)); \
    LINE("_fwprintf_p_l", p__fwprintf_p_l(STD(1), f, NULL, ##__VA_ARGS__)); \
    LINE("_vfwprintf_p_l", v__vfwprintf_p_l(f, ##__VA_ARGS__)); \
    LINE("fwprintf_s", p_fwprintf_s(STD(1), f, ##__VA_ARGS__)); \
    LINE("vfwprintf_s", v_vfwprintf_s(f, ##__VA_ARGS__)); \
    LINE("_fwprintf_s_l", p__fwprintf_s_l(STD(1), f, NULL, ##__VA_ARGS__)); \
    LINE("_vfwprintf_s_l", v__vfwprintf_s_l(f, ##__VA_ARGS__)); \
    LINE("fwprintf", p_fwprintf(STD(1), f, ##__VA_ARGS__)); \
    LINE("vfwprintf", v_vfwprintf(f, ##__VA_ARGS__)); \
    LINE("_wprintf_l", p__wprintf_l(f, NULL, ##__VA_ARGS__)); \
    LINE("_vwprintf_l", v__vwprintf_l(f, ##__VA_ARGS__)); \
    LINE("wprintf_s", p_wprintf_s(f, ##__VA_ARGS__)); \
    LINE("vwprintf_s", v_vwprintf_s(f, ##__VA_ARGS__)); \
    LINE("wprintf", p_wprintf(f, ##__VA_ARGS__)); \
    LINE("vwprintf", v_vwprintf(f, ##__VA_ARGS__)); \
    }

// Each function writes a line to the file `name`.
static void streams(const char *mode, int wide) {
    static char all[8000];
    results = 0;
    if (p_freopen("lines", mode, STD(1)) != STD(1)) printf("freopen failed\n");
    int i = 0;
    if (wide)
        WIDE_LINES(L"%c%d %s %.1f\n", 'a', results, L"wide", 0.5)
    else
        NARROW_LINES("%c%d %s %.1f\n", 'a', results, "narrow", 0.5)
    if (p_freopen("NUL", "w", STD(1)) != STD(1)) printf("freopen of NUL failed\n");
    int n = slurp("lines", all, sizeof all), at = 0;
    printf("%s, mode %s: %d functions, %d bytes\n", wide ? "wide" : "narrow", mode, results, n);
    for (i = 0; i < results; i++) {
        int from = at;
        int step = wide && mode[1] ? 2 : 1;
        while (at < n && all[at] != '\n') at += step;
        at += step;
        printf("%s: %d %s\n", result_of[i], result[i], bytes(all + from, at - from));
    }
    DeleteFileA("lines");
}

int main(void) {
    if (!begin(L"printf")) return end(1);
    strings();
    streams("w", 0);
    streams("wb", 0);
    streams("w", 1);
    streams("wb", 1);
    return end(0);
}
