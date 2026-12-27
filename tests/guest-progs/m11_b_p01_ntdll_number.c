// level: crt
//
// M11 (D1271): ntdll's number conversions, sorting and path splitting,
// against Wine's (tests/conformance/m11_b_p01_ntdll_number). What Wine lacks
// or does otherwise than Microsoft Learn is in m11_b_p01_ntdll_learn.c.
// Prints results and offsets, never an address.
#define FUNCTIONS \
    X(int, atoi, (const char *)) \
    X(long, atol, (const char *)) \
    X(__int64, _atoi64, (const char *)) \
    X(int, _wtoi, (const wchar_t *)) \
    X(long, _wtol, (const wchar_t *)) \
    X(__int64, _wtoi64, (const wchar_t *)) \
    X(long, strtol, (const char *, char **, int)) \
    X(unsigned long, strtoul, (const char *, char **, int)) \
    X(long, wcstol, (const wchar_t *, wchar_t **, int)) \
    X(unsigned long, wcstoul, (const wchar_t *, wchar_t **, int)) \
    X(__int64, _wcstoi64, (const wchar_t *, wchar_t **, int)) \
    X(unsigned __int64, _wcstoui64, (const wchar_t *, wchar_t **, int)) \
    X(char *, _itoa, (int, char *, int)) \
    X(char *, _ltoa, (long, char *, int)) \
    X(char *, _ultoa, (unsigned long, char *, int)) \
    X(char *, _i64toa, (__int64, char *, int)) \
    X(char *, _ui64toa, (unsigned __int64, char *, int)) \
    X(wchar_t *, _itow, (int, wchar_t *, int)) \
    X(wchar_t *, _ltow, (long, wchar_t *, int)) \
    X(wchar_t *, _ultow, (unsigned long, wchar_t *, int)) \
    X(wchar_t *, _i64tow, (__int64, wchar_t *, int)) \
    X(wchar_t *, _ui64tow, (unsigned __int64, wchar_t *, int)) \
    X(int, _itoa_s, (int, char *, size_t, int)) \
    X(int, _ltoa_s, (long, char *, size_t, int)) \
    X(int, _ultoa_s, (unsigned long, char *, size_t, int)) \
    X(int, _i64toa_s, (__int64, char *, size_t, int)) \
    X(int, _ui64toa_s, (unsigned __int64, char *, size_t, int)) \
    X(int, _itow_s, (int, wchar_t *, size_t, int)) \
    X(int, _ltow_s, (long, wchar_t *, size_t, int)) \
    X(int, _ultow_s, (unsigned long, wchar_t *, size_t, int)) \
    X(int, _i64tow_s, (__int64, wchar_t *, size_t, int)) \
    X(int, _ui64tow_s, (unsigned __int64, wchar_t *, size_t, int)) \
    X(size_t, wcstombs, (char *, const wchar_t *, size_t)) \
    X(void, qsort, (void *, size_t, size_t, int(__cdecl *)(const void *, const void *))) \
    X(void, qsort_s, (void *, size_t, size_t, int(__cdecl *)(void *, const void *, const void *), void *)) \
    X(void *, bsearch, (const void *, const void *, size_t, size_t, int(__cdecl *)(const void *, const void *))) \
    X(void *, bsearch_s, \
      (const void *, const void *, size_t, size_t, int(__cdecl *)(void *, const void *, const void *), void *)) \
    X(void *, _lfind, \
      (const void *, const void *, unsigned *, unsigned, int(__cdecl *)(const void *, const void *))) \
    X(void, _splitpath, (const char *, char *, char *, char *, char *)) \
    X(int, _splitpath_s, (const char *, char *, size_t, char *, size_t, char *, size_t, char *, size_t)) \
    X(int, _wsplitpath_s, (const wchar_t *, wchar_t *, size_t, wchar_t *, size_t, wchar_t *, size_t, wchar_t *, size_t)) \
    X(int, _makepath_s, (char *, size_t, const char *, const char *, const char *, const char *)) \
    X(int, _wmakepath_s, (wchar_t *, size_t, const wchar_t *, const wchar_t *, const wchar_t *, const wchar_t *)) \
    X(int *, _errno, (void))
#include "m11_b_p01.h"

// v in `base` after `before` and with `after` behind it, in both widths.
static char text[96];
static wchar_t wide[96];

static void make(const char *before, unsigned __int64 v, int base, const char *after) {
    char digits[65];
    int n = 0, k = 0;
    do
        digits[n++] = "0123456789abcdefghijklmnopqrstuvwxyz"[v % base];
    while (v /= base);
    while (*before)
        text[k++] = *before++;
    while (n)
        text[k++] = digits[--n];
    while (*after)
        text[k++] = *after++;
    text[k] = 0;
    for (n = 0; n <= k; n++)
        wide[n] = (unsigned char)text[n];
}

// Around the limits of the 32-bit and 64-bit types.
static const unsigned __int64 values[] = {
    0, 6, 47, 0x7ffffffe, 0x7fffffff, 0x80000000, 0x80000001, 0xffffffff, 0x100000000, 0x100000001,
    0x7fffffffffffffff, 0x8000000000000000, 0x8000000000000001, 0xffffffffffffffff,
};
enum { VALUE_COUNT = sizeof values / sizeof *values };

// Out of an __int64's range, _atoi64 and _wtoi64 are in
// m11_b_p01_ntdll_learn.c.
static void show_decimal(int fits) {
    printf("decimal '%s': %d %ld", bytes(text, (int)strlen(text)), p_atoi(text), p_atol(text));
    if (fits)
        printf(" %lld", (long long)p__atoi64(text));
    printf(" | %d %ld", p__wtoi(wide), p__wtol(wide));
    if (fits)
        printf(" %lld", (long long)p__wtoi64(wide));
    printf("\n");
}

static void decimals(void) {
    static const char *const before[] = {"", "+", "-", " ", "\t\n\v\f\r-", "+ ", "+-", "_"};
    static const char *const after[] = {" 1", ".5", "e2", "-", "\xb2"};
    for (int v = 0; v < VALUE_COUNT; v++) {
        make("", values[v], 10, "");
        show_decimal(values[v] < 0x8000000000000000);
        make("-", values[v], 10, "");
        show_decimal(values[v] <= 0x8000000000000000);
    }
    for (int i = 0; i < 8; i++) {
        make(before[i], 350, 10, "");
        show_decimal(1);
    }
    for (int i = 0; i < 5; i++) {
        make("", 350, 10, after[i]);
        show_decimal(1);
    }
    text[0] = 0, wide[0] = 0;
    show_decimal(1);
}

// Learn's grammar: [whitespace] [{+ | -}] [0 [{ x | X }]] [alphanumerics].
// An unsigned result of a number that is negative and too large is in
// m11_b_p01_ntdll_learn.c.
static void show_number(int base, int unsigned_too) {
    char *e = NULL;
    wchar_t *f = NULL;
    printf("number '%s' %d: %ld", bytes(text, (int)strlen(text)), base, p_strtol(text, &e, base));
    printf(" end %d", (int)(e - text));
    printf(" %ld", p_wcstol(wide, &f, base));
    printf(" end %d", (int)(f - wide));
    printf(" %lld", (long long)p__wcstoi64(wide, &f, base));
    printf(" end %d", (int)(f - wide));
    if (unsigned_too) {
        printf(" | %lu", p_strtoul(text, &e, base));
        printf(" end %d", (int)(e - text));
        printf(" %lu", p_wcstoul(wide, &f, base));
        printf(" end %d", (int)(f - wide));
        printf(" %llu", (unsigned long long)p__wcstoui64(wide, &f, base));
        printf(" end %d", (int)(f - wide));
    }
    printf("\n");
}

static void parsed(void) {
    static const int bases[] = {2, 8, 10, 16, 36};
    for (int v = 0; v < VALUE_COUNT; v++)
        for (int b = 0; b < 5; b++) {
            make("", values[v], bases[b], "");
            show_number(bases[b], 1);
            make("-", values[v], bases[b], "");
            show_number(bases[b], values[v] <= 0xffffffff);
        }
    // 65 bits, in the base that has them exactly.
    make("1", 0x8000000000000000, 2, "0");
    show_number(2, 1);
    // The base from the text: 0, 0x and 0X, with a sign and white space.
    static const char *const before[] = {"", "0", "0x", "0X", "+0x", "-0x", "-0", " \t", "\v\f\r\n+", "- ", "+-", "00x"};
    static const int from[] = {0, 8, 10, 16, 36};
    for (int i = 0; i < 12; i++)
        for (int b = 0; b < 5; b++) {
            make(before[i], 052, 8, "");
            show_number(from[b], 1);
        }
    // The first digit the base does not have ends the number.
    for (int b = 2; b <= 36; b++) {
        make("", 1, 2, "0123456789AbCdEfGhIjKlMnOpQrStUvWxYz");
        show_number(b, 1);
    }
    for (int i = 0; i < 4; i++) {
        make("", 7, 10, (const char *[]){"/", ":", "@", "\xe9"}[i]);
        show_number(36, 1);
    }
    text[0] = 0, wide[0] = 0;
    show_number(0, 1);
}

static void texts(void) {
    static const int radixes[] = {2, 8, 10, 16, 36};
    for (int v = 0; v < 2 * VALUE_COUNT; v++)
        for (int r = 0; r < 5; r++) {
            char b[70];
            wchar_t w[70];
            __int64 x = (__int64)(v & 1 ? 0 - values[v / 2] : values[v / 2]);
            int n = radixes[r];
            printf("text %d %d:", v, n);
            printf(" %s", p__itoa((int)x, b, n));
            printf(" %s", p__ltoa((long)x, b, n));
            printf(" %s", p__ultoa((unsigned long)x, b, n));
            printf(" %s", p__i64toa(x, b, n));
            printf(" %s", p__ui64toa((unsigned __int64)x, b, n));
            printf(" | %ls", p__itow((int)x, w, n));
            printf(" %ls", p__ltow((long)x, w, n));
            printf(" %ls", p__ultow((unsigned long)x, w, n));
            printf(" %ls", p__i64tow(x, w, n));
            printf(" %ls\n", p__ui64tow((unsigned __int64)x, w, n));
        }
    char b[12];
    wchar_t w[12];
    FILL(b), FILL(w);
    printf("exact: %d %s", p__itoa(-903, b, 10) == b, bytes(b, 6));
    printf(" %d %s\n", p__itow(-903, w, 10) == w, units(w, 6));
// Every size up to one more than the text needs, then the bad radixes.
#define SECURE(f, v, d, show) \
    for (int size = 0; size < 7; size++) { \
        FILL(d); \
        d[0] = 0; \
        printf(#f " %d: %d", size, p_##f(v, d, size, 10)); \
        printf(" %s\n", show(d, size && size < 5 ? 1 : 6)); \
    } \
    for (int r = -1; r < 39; r += r == 1 ? 35 : 1) \
        printf(#f " radix %d: %d\n", r, p_##f(1, d, 12, r)); \
    printf(#f " null: %d\n", p_##f(v, NULL, 5, 10));
    SECURE(_itoa_s, -903, b, bytes)
    SECURE(_ltoa_s, -903, b, bytes)
    SECURE(_ultoa_s, 9035, b, bytes)
    SECURE(_i64toa_s, -903, b, bytes)
    SECURE(_ui64toa_s, 9035, b, bytes)
    SECURE(_itow_s, -903, w, units)
    SECURE(_ltow_s, -903, w, units)
    SECURE(_ultow_s, 9035, w, units)
    SECURE(_i64tow_s, -903, w, units)
    SECURE(_ui64tow_s, 9035, w, units)
}

// What wcstombs returns with a buffer is in m11_b_p01_ntdll_learn.c.
static void multibyte(void) {
    char b[8];
    for (int n = 0; n < 7; n++) {
        FILL(b);
        p_wcstombs(b, L"dr\xf4le", n);
        printf("wcstombs %d: %s", n, bytes(b, 7));
        printf(" size %d\n", (int)p_wcstombs(NULL, L"dr\xf4le", n));
    }
}

static int calls;

static int __cdecl by_value(const void *a, const void *b) {
    calls++;
    return (*(const int *)a > *(const int *)b) - (*(const int *)a < *(const int *)b);
}

static int __cdecl by_context(void *context, const void *a, const void *b) {
    return *(int *)context * by_value(a, b);
}

static int __cdecl by_last(const void *a, const void *b) {
    return ((const unsigned char *)a)[4] - ((const unsigned char *)b)[4];
}

// Arrays of 0 to 20 numbers of a linear congruence, some of them equal.
static void sorting(void) {
    int a[20], down = -1, up = 1;
    for (int n = 0; n <= 20; n++) {
        unsigned x = 5, wrong = 0, count = n;
        for (int i = 0; i < n; i++)
            a[i] = (int)((x = (x * 29 + 11) % 61) / 3);
        calls = 0;
        p_qsort(a, n, sizeof *a, by_value);
        printf("sorted %d:", n);
        for (int i = 0; i < n; i++)
            printf(" %d", a[i]);
        for (int key = -1; key <= 21; key++) {
            int in = 0;
            for (int i = 0; i < n; i++)
                in |= a[i] == key;
            int *f = p_bsearch(&key, a, n, sizeof *a, by_value);
            int *g = p_bsearch_s(&key, a, n, sizeof *a, by_context, &up);
            int *h = p__lfind(&key, a, &count, sizeof *a, by_value);
            wrong += (f ? *f == key && in : !in) + (g ? *g == key && in : !in) + (h ? *h == key && in : !in) != 3;
            wrong += h && h > a && h[-1] == key;
        }
        p_qsort_s(a, n, sizeof *a, by_context, &down);
        for (int i = 1; i < n; i++)
            wrong += a[i - 1] < a[i];
        printf(" wrong %u count %u%s\n", wrong, count, n < 2 && !calls ? "" : " called");
    }
    char rows[][5] = {"5th9", "4th1", "3rd7", "2nd3", "1st5"};
    for (int i = 0; i < 5; i++)
        rows[i][4] = rows[i][3];
    p_qsort(rows, 5, 5, by_last);
    for (int i = 0; i < 5; i++)
        printf("row %d: %.4s\n", i, rows[i]);
}

// Every drive, directory, name and extension together.
static void paths(void) {
    static const char *const drives[] = {"", "q:"}, *const dirs[] = {"", "\\", "u\\", "\\u.v\\w\\", "u/"},
                      *const names[] = {"", "file", "file.old"}, *const extensions[] = {"", ".", ".txt"};
    for (int k = 0; k < 2 * 5 * 3 * 3; k++) {
        char path[64], d[8], r[32], n[32], e[32], back[64];
        sprintf(path, "%s%s%s%s", drives[k / 45], dirs[k / 9 % 5], names[k / 3 % 3], extensions[k % 3]);
        p__splitpath(path, d, r, n, e);
        printf("path '%s': '%s' '%s' '%s' '%s'", path, d, r, n, e);
        printf(" %d '%s' '%s' '%s' '%s'", p__splitpath_s(path, d, 8, r, 32, n, 32, e, 32), d, r, n, e);
        printf(" %d '%s'\n", p__makepath_s(back, 64, d, r, n, e), back);
    }
    // One part at a time, one unit too small and just large enough.
    for (int size = 3; size < 5; size++) {
        char p[8];
        wchar_t w[8];
        printf("part of %d:", size);
        printf(" %d", p__splitpath_s("q:\\u\\nam.ext", NULL, 0, p, size - 1, NULL, 0, NULL, 0));
        printf(" %d", p__splitpath_s("q:\\u\\nam.ext", NULL, 0, NULL, 0, p, size, NULL, 0));
        printf(" %d", p__splitpath_s("q:\\u\\nam.ext", NULL, 0, NULL, 0, NULL, 0, p, size + 1));
        printf(" %d", p__wsplitpath_s(L"q:\\u\\nam.ext", NULL, 0, w, size - 1, NULL, 0, NULL, 0));
        printf(" %d", p__wsplitpath_s(L"q:\\u\\nam.ext", NULL, 0, NULL, 0, w, size, NULL, 0));
        printf(" %d\n", p__wsplitpath_s(L"q:\\u\\nam.ext", NULL, 0, NULL, 0, NULL, 0, w, size + 1));
    }
    char d[4];
    printf("bad: %d %d %d\n", p__splitpath_s(NULL, d, 4, NULL, 0, NULL, 0, NULL, 0),
           p__splitpath_s("q:", d, 0, NULL, 0, NULL, 0, NULL, 0), p__splitpath_s("q:", NULL, 4, NULL, 0, NULL, 0, NULL, 0));
    // The separators _makepath adds or not, and every size of the result.
    static const char *const more[][4] = {
        {"q", "u", "file", "txt"}, {"q:", "\\u\\", "file", ".txt"}, {"q", "u/", NULL, NULL},
        {NULL, "u", NULL, "txt"},  {"", "", "", ""},                {NULL, NULL, NULL, NULL},
    };
    for (int i = 0; i < 6; i++) {
        char b[32];
        wchar_t w[32], part[4][8], *arg[4];
        for (int k = 0; k < 4; k++) {
            arg[k] = more[i][k] ? part[k] : NULL;
            for (int c = 0; arg[k] && (!c || more[i][k][c - 1]); c++)
                part[k][c] = more[i][k][c];
        }
        printf("made %d: %d", i, p__makepath_s(b, 32, more[i][0], more[i][1], more[i][2], more[i][3]));
        printf(" '%s'", b);
        printf(" %d", p__wmakepath_s(w, 32, arg[0], arg[1], arg[2], arg[3]));
        printf(" '%ls'\n", w);
    }
    for (int size = 0; size < 7; size++) {
        char b[8] = "#";
        wchar_t w[8] = L"#";
        printf("made of %d: %d", size, p__makepath_s(b, size, "q", NULL, "n", "x"));
        printf(" '%s'", b);
        printf(" %d", p__wmakepath_s(w, size, L"q", NULL, L"n", L"x"));
        printf(" '%ls'\n", w);
    }
    printf("made nowhere: %d %d\n", p__makepath_s(NULL, 5, "q", NULL, NULL, NULL),
           p__wmakepath_s(NULL, 5, L"q", NULL, NULL, NULL));
}

static DWORD WINAPI other(void *mine) {
    int *e = p__errno();
    int fresh = *e;
    *e = 7;
    return e != mine && fresh == 0 && *e == 7;
}

static void thread_errno(void) {
    DWORD ok = 0;
    int *e = p__errno();
    *e = 5;
    HANDLE h = CreateThread(NULL, 0, other, e, 0, NULL);
    WaitForSingleObject(h, INFINITE);
    GetExitCodeThread(h, &ok);
    make("", 0x7fffffff, 10, "");
    p_strtol(text, NULL, 10); // Out of range: m11_b_p01_ntdll_learn.c.
    printf("_errno: per thread %lu kept %d same %d\n", ok, *p__errno(), p__errno() == e);
}

int main(void) {
    load();
    if (missing)
        return 100;
    decimals();
    parsed();
    texts();
    multibyte();
    sorting();
    paths();
    thread_errno();
    return 0;
}
