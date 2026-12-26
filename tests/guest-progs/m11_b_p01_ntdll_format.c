// level: crt
//
// M11 (D1271): ntdll's printf and scanf families, against Wine's
// (tests/conformance/m11_b_p01_ntdll_format). What Wine lacks or does
// otherwise than Microsoft Learn is in m11_b_p01_ntdll_learn.c.
#define FUNCTIONS \
    X(int, sprintf, (char *, const char *, ...)) \
    X(int, swprintf, (wchar_t *, const wchar_t *, ...)) \
    X(int, _swprintf, (wchar_t *, const wchar_t *, ...)) \
    X(int, _snprintf, (char *, size_t, const char *, ...)) \
    X(int, _snwprintf, (wchar_t *, size_t, const wchar_t *, ...)) \
    X(int, sprintf_s, (char *, size_t, const char *, ...)) \
    X(int, swprintf_s, (wchar_t *, size_t, const wchar_t *, ...)) \
    X(int, _snprintf_s, (char *, size_t, size_t, const char *, ...)) \
    X(int, _snwprintf_s, (wchar_t *, size_t, size_t, const wchar_t *, ...)) \
    X(int, vsprintf, (char *, const char *, va_list)) \
    X(int, _vswprintf, (wchar_t *, const wchar_t *, va_list)) \
    X(int, _vsnprintf, (char *, size_t, const char *, va_list)) \
    X(int, _vsnwprintf, (wchar_t *, size_t, const wchar_t *, va_list)) \
    X(int, vsprintf_s, (char *, size_t, const char *, va_list)) \
    X(int, vswprintf_s, (wchar_t *, size_t, const wchar_t *, va_list)) \
    X(int, _vsnprintf_s, (char *, size_t, size_t, const char *, va_list)) \
    X(int, _vsnwprintf_s, (wchar_t *, size_t, size_t, const wchar_t *, va_list)) \
    X(int, sscanf, (const char *, const char *, ...))
#include "m11_b_p01.h"

// Learn's grammar, %[flags][width][.precision][size]type, part by part. The
// formats are put together here; each is printed with what it gave in a
// narrow and in a wide function.
static char format[64], narrow[256];
static wchar_t wide_format[64], wide[256];

static void widen(void) {
    int i = 0;
    do
        wide_format[i] = (unsigned char)format[i];
    while (format[i++]);
}

#define BOTH(...) \
    do { \
        int got, got_wide; \
        widen(); \
        got = p__snprintf(narrow, 256, format, __VA_ARGS__); \
        got_wide = p__snwprintf(wide, 256, wide_format, __VA_ARGS__); \
        printf(" %d[%s]%d[%s]", got, bytes(narrow, got), got_wide, units(wide, got_wide)); \
    } while (0)

// Each size prefix with each integer conversion.
static void sizes(void) {
    static const char *const prefix[] = {"", "hh", "h", "l", "I32", "ll", "I64", "j", "I", "z", "t"};
    static const char types[] = "diuoxX";
    static const unsigned __int64 values[] = {0xfedcba98f654b210, 0x0123456776541357, 0};
    for (int p = 0; p < 11; p++)
        for (int t = 0; t < 6; t++) {
            // What follows shows how much of the argument was taken.
            sprintf(format, "%%%s%c %%x", prefix[p], types[t]);
            printf("size %s:", format);
            for (int v = 0; v < 3; v++)
                if (p < 5)
                    BOTH((unsigned)values[v], 0x5a);
                else if (p < 8)
                    BOTH(values[v], 0x5a);
                else // A pointer's size: what both widths hold.
                    BOTH((size_t)(values[v] & 0x7fffffff), 0x5a);
            printf("\n");
        }
}

// Each set of flags with a width and a precision.
static void fields(void) {
    static const char flag[] = "-+ 0#", *const width[] = {"", "9"}, *const precision[] = {"", ".", ".0", ".6"};
    static const char types[] = "duxXo";
    for (int set = 0; set < 32; set++)
        for (int w = 0; w < 2; w++)
            for (int p = 0; p < 4; p++) {
                // The 0 flag with a precision is in m11_b_p01_ntdll_learn.c.
                if (set & 8 && p)
                    continue;
                for (int t = 0; t < 5; t++) {
                    char *f = format;
                    *f++ = '%';
                    for (int i = 0; i < 5; i++)
                        if (set >> i & 1)
                            *f++ = flag[i];
                    f += sprintf(f, "%s%s%c", width[w], precision[p], types[t]);
                    printf("field %s:", format);
                    BOTH(739);
                    BOTH(-739);
                    // %#.o of 0 is in m11_b_p01_ntdll_learn.c.
                    if (!(set & 16 && types[t] == 'o' && (p == 1 || p == 2)))
                        BOTH(0);
                    printf("\n");
                }
            }
    for (int n = -7; n <= 7; n += 7) {
        strcpy(format, "%*d|%-*d|%.*d|");
        printf("star %d:", n);
        BOTH(n, 64, n, 64, n, 64);
        printf("\n");
    }
}

// Each text conversion with each prefix Learn gives it, then its fields.
static void texts(void) {
    static const char types[] = "sScC", *const prefix[] = {"", "h", "l", "w"};
    static const char s[] = "p\xe9q";
    static const wchar_t w[] = L"p\xe9q";
    for (int t = 0; t < 4; t++)
        for (int p = 0; p < 4; p++) {
            // Whether the argument is wide, in the narrow and the wide one.
            int capital = types[t] <= 'Z', in_narrow = p ? p > 1 : capital, in_wide = p ? p > 1 : !capital;
            sprintf(format, "<%%%s%c>", prefix[p], types[t]);
            widen();
            printf("text %s:", format);
            for (int null = 0; null < 2; null++) {
                int n, m;
                if (t < 2) {
                    n = p__snprintf(narrow, 256, format, null ? NULL : in_narrow ? (const void *)w : s);
                    m = p__snwprintf(wide, 256, wide_format, null ? NULL : in_wide ? (const void *)w : s);
                } else {
                    // A letter the code page has, and one it lacks.
                    n = p__snprintf(narrow, 256, format, null ? 0x416 : 0xe9);
                    m = p__snwprintf(wide, 256, wide_format, null ? 0x416 : 0xe9);
                }
                printf(" %d[%s]%d[%s]", n, bytes(narrow, n), m, units(wide, m));
            }
            printf("\n");
        }
    static const char *const fields[] = {"%6hs|", "%-6hs|", "%.0hs|", "%.2hs|", "%.9hs|", "%6.1hs|", "%-6.1hs|", "%*.*hs|"};
    for (int i = 0; i < 8; i++) {
        strcpy(format, fields[i]);
        printf("text %s:", format);
        if (i < 7)
            BOTH("key");
        else
            BOTH(6, 2, "key");
        printf("\n");
    }
    strcpy(format, "%4hc|%-4hc|%hc|");
    printf("characters:");
    BOTH('k', 'k', 0);
    printf("\n");
}

// Characters that are no part of a specification, and formats that end in
// one. %n, %$, %N and the floating-point letters are in
// m11_b_p01_ntdll_learn.c.
static void others(void) {
    for (int c = '!'; c <= '~'; c++) {
        if (strchr("$-+ 0#123456789.*hlLwjztIFNdiuoxXpcCsSZnaAeEfgG", c))
            continue;
        sprintf(format, "%%%c%%d", c);
        printf("other %s:", format);
        BOTH(3);
        printf("\n");
    }
    static const char *const ends[] = {"a%", "a%-", "a%8", "a%.8", "a%l", "a%h", "a%ll", "a%w"};
    for (int i = 0; i < 8; i++) {
        strcpy(format, ends[i]);
        printf("end %s:", format);
        BOTH(3);
        printf("\n");
    }
    // A pointer has all its digits: 16 or 8.
    char want[64];
    int digits = 2 * sizeof(void *), wrong = 0;
    for (unsigned i = 0; i < 28; i += 4) {
        void *p = (void *)(size_t)(0xbu << i);
        strcpy(format, "%p|%19p|%-19p|");
        widen();
        p__snprintf(narrow, 256, format, p, p, p);
        p__snwprintf(wide, 256, wide_format, p, p, p);
        sprintf(want, "%0*X|%*s%0*X|%0*X%*s|", digits, 0xbu << i, 19 - digits, "", digits, 0xbu << i, digits, 0xbu << i,
                19 - digits, "");
        wrong += strcmp(narrow, want) || strcmp(units(wide, (int)wcslen(wide)), want);
    }
    printf("pointers: %d wrong\n", wrong);
}

static void ends_v(int line, size_t size, size_t count, ...) {
    char b[12];
    wchar_t w[12];
    va_list v;
#define V(call, show, d) \
    FILL(d); \
    d[8] = 0; \
    va_start(v, count); \
    printf(" %d", call); \
    va_end(v); \
    printf("[%s]", show)
    // Up to the terminator when the call empties or terminates the buffer.
#define TEXT_N bytes(b, (int)strlen(b))
#define TEXT_W units(w, (int)wcslen(w))
    if (line == 0) {
        V(p__vsnprintf(b, count, "%d", v), TEXT_N, b);
        V(p__vsnwprintf(w, count, L"%d", v), TEXT_W, w);
    } else if (line == 1) {
        V(p_vsprintf_s(b, size, "%d", v), TEXT_N, b);
        V(p_vswprintf_s(w, size, L"%d", v), TEXT_W, w);
    } else {
        V(p__vsnprintf_s(b, size, count, "%d", v), TEXT_N, b);
        V(p__vsnwprintf_s(w, size, count, L"%d", v), TEXT_W, w);
    }
}

// The four digits of 6091 in buffers of every size, with every count.
static void bounds(void) {
    char b[12];
    wchar_t w[12];
#define ONE(call, show, d) \
    FILL(d); \
    d[8] = 0; \
    printf(" %d", call); \
    printf("[%s]", show)
    for (int count = 1; count < 7; count++) {
        printf("count %d:", count);
        ONE(p__snprintf(b, count, "%d", 6091), TEXT_N, b);
        ONE(p__snwprintf(w, count, L"%d", 6091), TEXT_W, w);
        ends_v(0, 0, count, 6091);
        printf("\n");
    }
    printf("no buffer: %d %d\n", p__snprintf(NULL, 0, "%d", 6091), p__snwprintf(NULL, 0, L"%d", 6091));
    for (int size = 1; size < 7; size++) {
        printf("size %d:", size);
        ONE(p_sprintf_s(b, size, "%d", 6091), TEXT_N, b);
        ONE(p_swprintf_s(w, size, L"%d", 6091), TEXT_W, w);
        ends_v(1, size, 0, 6091);
        printf("\n");
        // _TRUNCATE is in m11_b_p01_ntdll_learn.c.
        for (int count = 1; count < 7; count++) {
            printf("size %d count %d:", size, count);
            ONE(p__snprintf_s(b, size, count, "%d", 6091), TEXT_N, b);
            ONE(p__snwprintf_s(w, size, count, L"%d", 6091), TEXT_W, w);
            ends_v(2, size, count, 6091);
            printf("\n");
        }
    }
    printf("unbounded:");
    ONE(p_sprintf(b, "%d", 6091), TEXT_N, b);
    ONE(p_swprintf(w, L"%d", 6091), TEXT_W, w);
    ONE(p__swprintf(w, L"%d", 6091), TEXT_W, w);
    printf("\n");
}

static void unbounded_v(int unused, ...) {
    char b[16];
    wchar_t w[16];
    va_list v;
    va_start(v, unused);
    printf("va: %d", p_vsprintf(b, "%d,%x", v));
    va_end(v);
    va_start(v, unused);
    printf(" %d %s %ls\n", p__vswprintf(w, L"%d,%x", v), b, w);
    va_end(v);
}

// scanf's %[*][width][size]type over text of the same grammar. I32 is in
// m11_b_p01_ntdll_learn.c.
static void scans(void) {
    static const char types[] = "diuox", *const prefix[] = {"h", "", "l", "ll", "I64"};
    static const char *const text[] = {"52", "-52", " \t052", "0x52", "52x", "99", "x", "", "70000", "5000000000"};
    for (int i = 0; i < 10; i++)
        for (int t = 0; t < 5; t++) {
            printf("scan '%s' %c:", text[i], types[t]);
            for (int p = 0; p < 5; p++) {
                __int64 v = 0x1111111111111111;
                sprintf(format, "%%%s%c", prefix[p], types[t]);
                int n = p_sscanf(text[i], format, &v);
                printf(" %d %llx", n, (unsigned long long)v);
            }
            printf("\n");
        }
    int a, b, n;
    for (int width = 1; width < 6; width++) {
        a = b = -1;
        sprintf(format, "%%%dd%%d", width);
        n = p_sscanf("6091 7", format, &a, &b);
        printf("scan %s: %d %d %d\n", format, n, a, b);
    }
    char s[3][16];
    static const char *const words[] = {"%s %s %s", "%*s %s", "%2s%s", "%c%c", "%3c", "%[a-m]%s", "%[^ ]", "%s%%%s", "%s ,%s"};
    for (int i = 0; i < 9; i++) {
        FILL(s);
        n = p_sscanf("black, 40% grey", words[i], s[0], s[1], s[2]);
        printf("scan %s: %d %s %s %s\n", words[i], n, bytes(s[0], 8), bytes(s[1], 8), bytes(s[2], 8));
    }
}

int main(void) {
    load();
    if (missing)
        return 100;
    sizes();
    fields();
    texts();
    others();
    bounds();
    unbounded_v(0, 6091, 0x5a);
    scans();
    return 0;
}
