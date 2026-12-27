// level: crt
//
// M11 (D1328): msvcrt's scanf family against Wine's
// (tests/conformance/m11_b_p19a_scanf): from strings (sscanf_s, _snscanf,
// _snwscanf and their forms), from a stream and from stdin, which is a file
// here. Each scan is shown once; every function that takes the same arguments
// runs it too and is named only when it gives something else. Then what a scan
// leaves in a stream, in text and in binary mode.
//
// Not here, but in m11_b_p19a_learn: only white space, a buffer too small for an _s form and bad
// arguments; the console's in m11_b_p19a_console; and in m11_b_p19_native a wide
// scan of nothing, where Wine's -1 is not Windows' 0.
#define MORE \
    X(int, sscanf_s, (S, S, ...)) \
    X(int, _sscanf_l, (S, S, _locale_t, ...)) \
    X(int, _sscanf_s_l, (S, S, _locale_t, ...)) \
    X(int, _snscanf, (S, size_t, S, ...)) \
    X(int, _snscanf_l, (S, size_t, S, _locale_t, ...)) \
    X(int, _snscanf_s, (S, size_t, S, ...)) \
    X(int, _snscanf_s_l, (S, size_t, S, _locale_t, ...)) \
    X(int, fscanf, (F *, S, ...)) \
    X(int, _fscanf_l, (F *, S, _locale_t, ...)) \
    X(int, fscanf_s, (F *, S, ...)) \
    X(int, _fscanf_s_l, (F *, S, _locale_t, ...)) \
    X(int, scanf, (S, ...)) \
    X(int, _scanf_l, (S, _locale_t, ...)) \
    X(int, scanf_s, (S, ...)) \
    X(int, _scanf_s_l, (S, _locale_t, ...)) \
    X(int, _snwscanf, (W, size_t, W, ...)) \
    X(int, _snwscanf_l, (W, size_t, W, _locale_t, ...)) \
    X(int, _snwscanf_s, (W, size_t, W, ...)) \
    X(int, _snwscanf_s_l, (W, size_t, W, _locale_t, ...)) \
    X(int, fwscanf, (F *, W, ...)) \
    X(int, _fwscanf_l, (F *, W, _locale_t, ...)) \
    X(int, fwscanf_s, (F *, W, ...)) \
    X(int, _fwscanf_s_l, (F *, W, _locale_t, ...)) \
    X(int, wscanf, (W, ...)) \
    X(int, _wscanf_l, (W, _locale_t, ...)) \
    X(int, wscanf_s, (W, ...)) \
    X(int, _wscanf_s_l, (W, _locale_t, ...)) \
    X(int, fgetc, (F *)) \
    X(wint_t, fgetwc, (F *))
#include "m11_b_p19a.h"

// What the scans store into: the first function's, then each other's.
static struct { int i[4]; short h; long long q; float f; double d; char s[3][24]; wchar_t w[3][24]; } v, first;
static F *stream;

// The file with the text of this scan, at its start.
static F *opened(void) {
    if (stream) p_fclose(stream);
    return stream = p_fopen("text", "r");
}

static void input(void) {
    if (p_freopen("text", "r", STD(0)) != STD(0)) printf("  freopen failed\n");
}

static void show(const char *format, const char *text, int r, const char *vars) {
    printf("%s on %s: %d", format, text, r);
    for (; *vars; vars++) switch (*vars) {
        case 'i': printf(" i %d %d %d %d", v.i[0], v.i[1], v.i[2], v.i[3]); break;
        case 'h': printf(" h %d", v.h); break;
        case 'q': printf(" q %lld", v.q); break;
        case 'f': printf(" f %.4f", v.f); break;
        case 'd': printf(" d %.4f", v.d); break;
        case 's': printf(" s %s %s %s", bytes(v.s[0], 8), bytes(v.s[1], 8), bytes(v.s[2], 8)); break;
        case 'w': printf(" w %s %s %s", units(v.w[0], 8), units(v.w[1], 8), units(v.w[2], 8)); break;
        }
    printf("\n");
}

#define CHECK(name, call) \
    memset(&v, '#', sizeof v), r = call; \
    if (r != want || memcmp(&v, &first, sizeof v)) printf("  %s differs: %d\n", name, r);
#define FIRST(call, format, text, vars) \
    memset(&v, '#', sizeof v); \
    want = call; \
    show(format, text, want, vars); \
    first = v;

// The forms without buffer sizes, and those with them.
#define SCAN(vars, text, format, ...) { \
    static const char T[] = text; \
    const char *f = format; \
    int r, want, N = sizeof T - 1; \
    TEXT_FILE("text", text); \
    FIRST(p__snscanf(T, N, f, ##__VA_ARGS__), #format, #text, vars) \
    CHECK("_sscanf_l", p__sscanf_l(T, f, NULL, ##__VA_ARGS__)); \
    CHECK("_snscanf", p__snscanf(T, N, f, ##__VA_ARGS__)); \
    CHECK("_snscanf_l", p__snscanf_l(T, N, f, NULL, ##__VA_ARGS__)); \
    CHECK("fscanf", p_fscanf(opened(), f, ##__VA_ARGS__)); \
    CHECK("_fscanf_l", p__fscanf_l(opened(), f, NULL, ##__VA_ARGS__)); \
    CHECK("scanf", p_scanf((input(), f), ##__VA_ARGS__)); \
    CHECK("_scanf_l", p__scanf_l((input(), f), NULL, ##__VA_ARGS__)); \
    }
#define SCAN_S(vars, text, format, ...) { \
    static const char T[] = text; \
    const char *f = format; \
    int r, want, N = sizeof T - 1; \
    TEXT_FILE("text", text); \
    FIRST(p__snscanf_s(T, N, f, ##__VA_ARGS__), #format, #text, vars) \
    CHECK("sscanf_s", p_sscanf_s(T, f, ##__VA_ARGS__)); \
    CHECK("_sscanf_s_l", p__sscanf_s_l(T, f, NULL, ##__VA_ARGS__)); \
    CHECK("_snscanf_s", p__snscanf_s(T, N, f, ##__VA_ARGS__)); \
    CHECK("_snscanf_s_l", p__snscanf_s_l(T, N, f, NULL, ##__VA_ARGS__)); \
    CHECK("fscanf_s", p_fscanf_s(opened(), f, ##__VA_ARGS__)); \
    CHECK("_fscanf_s_l", p__fscanf_s_l(opened(), f, NULL, ##__VA_ARGS__)); \
    CHECK("scanf_s", p_scanf_s((input(), f), ##__VA_ARGS__)); \
    CHECK("_scanf_s_l", p__scanf_s_l((input(), f), NULL, ##__VA_ARGS__)); \
    }
#define WSCAN(vars, text, format, ...) { \
    static const wchar_t T[] = L##text; \
    const wchar_t *f = L##format; \
    int r, want, N = sizeof T / 2 - 1; \
    TEXT_FILE("text", text); \
    FIRST(p__snwscanf(T, N, f, ##__VA_ARGS__), "L" #format, #text, vars) \
    CHECK("_snwscanf", p__snwscanf(T, N, f, ##__VA_ARGS__)); \
    CHECK("_snwscanf_l", p__snwscanf_l(T, N, f, NULL, ##__VA_ARGS__)); \
    CHECK("fwscanf", p_fwscanf(opened(), f, ##__VA_ARGS__)); \
    CHECK("_fwscanf_l", p__fwscanf_l(opened(), f, NULL, ##__VA_ARGS__)); \
    CHECK("wscanf", p_wscanf((input(), f), ##__VA_ARGS__)); \
    CHECK("_wscanf_l", p__wscanf_l((input(), f), NULL, ##__VA_ARGS__)); \
    }
#define WSCAN_S(vars, text, format, ...) { \
    static const wchar_t T[] = L##text; \
    const wchar_t *f = L##format; \
    int r, want, N = sizeof T / 2 - 1; \
    TEXT_FILE("text", text); \
    FIRST(p__snwscanf_s(T, N, f, ##__VA_ARGS__), "L" #format, #text, vars) \
    CHECK("_snwscanf_s", p__snwscanf_s(T, N, f, ##__VA_ARGS__)); \
    CHECK("_snwscanf_s_l", p__snwscanf_s_l(T, N, f, NULL, ##__VA_ARGS__)); \
    CHECK("fwscanf_s", p_fwscanf_s(opened(), f, ##__VA_ARGS__)); \
    CHECK("_fwscanf_s_l", p__fwscanf_s_l(opened(), f, NULL, ##__VA_ARGS__)); \
    CHECK("wscanf_s", p_wscanf_s((input(), f), ##__VA_ARGS__)); \
    CHECK("_wscanf_s_l", p__wscanf_s_l((input(), f), NULL, ##__VA_ARGS__)); \
    }

static void scans(void) {
    SCAN("i", "7 0x2A 052 beef", "%d%i%i%x", v.i, v.i + 1, v.i + 2, v.i + 3)
    SCAN("ihq", "  -12,300:9876543210", "%d,%hd:%I64d", v.i, &v.h, &v.q)
    SCAN("fd", "2.75e2 -.5", "%f %lf", &v.f, &v.d)
    SCAN("si", "alpha beta42", "%s %[a-z]%d", v.s[0], v.s[1], v.i)
    SCAN("s", "xyzzy", "%c%2c%s", v.s[0], v.s[1], v.s[2])
    SCAN("ws", "wide narrow", "%ls %hs", v.w[0], v.s[0])
    SCAN("i", "10 of twenty", "%d of %d", v.i, v.i + 1)
    SCAN("i", "35% off", "%d%% off%n", v.i, v.i + 1)
    SCAN("s", "key=value;rest", "%*[^=]=%[^;]", v.s[0])
    SCAN("s", "[a]-z", "%[][a]%[z-]", v.s[0], v.s[1])
    SCAN_S("si", "alpha beta42", "%s %[a-z]%d", v.s[0], 24u, v.s[1], 5u, v.i)
    SCAN_S("s", "xyzzy", "%c%2c%s", v.s[0], 1u, v.s[1], 2u, v.s[2], 3u)
    SCAN_S("iq", "8 -8", "%d%I64d", v.i, &v.q)
    WSCAN("i", "7 0x2A 052 beef", "%d%i%i%x", v.i, v.i + 1, v.i + 2, v.i + 3)
    WSCAN("w", "alpha beta", "%s%3s%c", v.w[0], v.w[1], v.w[2])
    WSCAN("sw", "narrow wide", "%hs %ls", v.s[0], v.w[0])
    WSCAN("wi", "id:77 left", "%[^:]:%d%n", v.w[0], v.i, v.i + 1)
    WSCAN("d", "1e3", "%lf", &v.d)
    WSCAN_S("wi", "alpha beta42", "%s %[a-z]%d", v.w[0], 24u, v.w[1], 5u, v.i)
    WSCAN_S("w", "xyzzy", "%c%2c%s", v.w[0], 1u, v.w[1], 2u, v.w[2], 3u)
    // Only the first characters.
    int i = -1;
    printf("_snscanf of 3: %d", p__snscanf("123456", 3, "%d", &i));
    printf(" %d\n", i);
    printf("_snwscanf of 2: %d", p__snwscanf(L"123456", 2, L"%d", &i));
    printf(" %d\n", i);
    p_fclose(stream), stream = NULL;
}

// One stream scanned piece by piece.
static void rest(void) {
    int a = -1, b = -1, r;
    char word[16];
    TEXT_FILE("text", "12abc 0x\r\n34 end");
    F *s = p_fopen("text", "rb");
    r = p_fscanf(s, "%d", &a);
    printf("fscanf: %d %d then '%c'", r, a, p_fgetc(s));
    r = p_fscanf(s, "%s", word);
    printf(", %d %s then %#x", r, word, p_fgetc(s));
    r = p_fscanf(s, "x%d", &b);
    printf(", %d then '%c'", r, p_fgetc(s));
    r = p_fscanf(s, "x %d %15s", &b, word);
    printf(", %d %d %s", r, b, word);
    r = p_fscanf(s, "%d", &a);
    printf(", %d\n", r);
    p_fclose(s);

    static const wchar_t w[] = L"12\x3b1 x";
    wchar_t c = 0;
    spill("text", w, 10);
    s = p_fopen("text", "rb");
    r = p_fwscanf(s, L"%d", &a);
    printf("fwscanf, binary: %d %d", r, a);
    r = p_fwscanf(s, L"%c", &c);
    printf(", %d %#x then %#x\n", r, c, p_fgetwc(s));
    p_fclose(s);
    DeleteFileA("text");
}

int main(void) {
    if (!begin(L"scanf")) return end(1);
    scans();
    if (p_freopen("NUL", "r", STD(0)) != STD(0)) printf("freopen of NUL failed\n");
    rest();
    return end(0);
}
