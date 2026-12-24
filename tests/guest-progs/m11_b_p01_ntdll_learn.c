// level: crt
//
// M11 (D1161): ntdll's C runtime functions where Wine has none or does
// otherwise than Microsoft Learn and D984 and D987 say, so there is no golden
// (tests/conformance/m11_b_p01_ntdll_learn, no native run). Each line names a
// value, what minwine gave and what the contract says; the exit code counts
// the differences.
//
//   upr.*   _strupr, _strupr_s: ASCII letters only (Wine's adds instead)
//   vsc.*   _vscprintf, _vscwprintf: the length (Wine's faults)
//   set.*   _strset_s, _strnset_s and the wide ones
//   sscan.* sscanf_s, swscanf_s, _snscanf_s, _snwscanf_s: a size after each
//           text argument; sscanf's I32
//   str.*   an empty needle; strncat_s's bad arguments; a count of 0, one
//           past the text and _TRUNCATE in every size; an appending call with
//           no terminator within the size, which writes nothing
//   num.*   a base or a string that is not one: *end is the string (D987);
//           a negative number out of an unsigned type's range (Learn)
//   fmt.*   a precision without the 0 flag's zeros, no %n, no floating
//           point (D187) but in _snwprintf_s (D984, D1162), counted strings,
//           _TRUNCATE in every size, %#.o of 0 as C has it, %$ (inferred),
//           I, z and t in each width
//   cls.*   the wide classes of Latin-1's other letters, its superscript
//           digits and the soft hyphen, by Unicode's categories and Learn's
//           iswdigit and iswpunct (D1199); the C1 controls to iswctype; toupper of -1; towupper as
//           RtlUpcaseUnicodeChar
//   tls.*   _errno takes no TLS index: all 1088 are a program's (D1162)
//
// Prints values and comparisons, never an address.
#define FUNCTIONS \
    X(char *, _strupr, (char *)) \
    X(int, _strupr_s, (char *, size_t)) \
    X(int, _vscprintf, (const char *, va_list)) \
    X(int, _vscwprintf, (const wchar_t *, va_list)) \
    X(int, _strset_s, (char *, size_t, int)) \
    X(int, _strnset_s, (char *, size_t, int, size_t)) \
    X(int, _wcsset_s, (wchar_t *, size_t, wchar_t)) \
    X(int, _wcsnset_s, (wchar_t *, size_t, wchar_t, size_t)) \
    X(int, sscanf, (const char *, const char *, ...)) \
    X(int, sscanf_s, (const char *, const char *, ...)) \
    X(int, swscanf_s, (const wchar_t *, const wchar_t *, ...)) \
    X(int, _snscanf_s, (const char *, size_t, const char *, ...)) \
    X(int, _snwscanf_s, (const wchar_t *, size_t, const wchar_t *, ...)) \
    X(char *, strstr, (const char *, const char *)) \
    X(wchar_t *, wcsstr, (const wchar_t *, const wchar_t *)) \
    X(int, strncat_s, (char *, size_t, const char *, size_t)) \
    X(int, strcat_s, (char *, size_t, const char *)) \
    X(long, strtol, (const char *, char **, int)) \
    X(__int64, _wcstoi64, (const wchar_t *, wchar_t **, int)) \
    X(int, _snprintf, (char *, size_t, const char *, ...)) \
    X(int, _snwprintf, (wchar_t *, size_t, const wchar_t *, ...)) \
    X(int, _snprintf_s, (char *, size_t, size_t, const char *, ...)) \
    X(int, _snwprintf_s, (wchar_t *, size_t, size_t, const wchar_t *, ...)) \
    X(int, _vsnwprintf_s, (wchar_t *, size_t, size_t, const wchar_t *, va_list)) \
    X(int, strcpy_s, (char *, size_t, const char *)) \
    X(wint_t, towupper, (wint_t)) \
    X(int, wcscat_s, (wchar_t *, size_t, const wchar_t *)) \
    X(int, strncpy_s, (char *, size_t, const char *, size_t)) \
    X(int, wcsncpy_s, (wchar_t *, size_t, const wchar_t *, size_t)) \
    X(int, wcsncat_s, (wchar_t *, size_t, const wchar_t *, size_t)) \
    X(unsigned long, strtoul, (const char *, char **, int)) \
    X(unsigned long, wcstoul, (const wchar_t *, wchar_t **, int)) \
    X(unsigned __int64, _wcstoui64, (const wchar_t *, wchar_t **, int)) \
    X(int, iswctype, (wint_t, wctype_t)) \
    X(int, iswalnum, (wint_t)) \
    X(int, iswalpha, (wint_t)) \
    X(int, iswdigit, (wint_t)) \
    X(int, iswgraph, (wint_t)) \
    X(int, iswlower, (wint_t)) \
    X(int, iswprint, (wint_t)) \
    X(int, iswspace, (wint_t)) \
    X(int, iswxdigit, (wint_t)) \
    X(int, tolower, (int)) \
    X(int, toupper, (int)) \
    X(int *, _errno, (void))
#include "m11_b_p01.h"
#include <errno.h>

static int failures;

static void check(const char *name, long long got, long long want) {
    int ok = got == want;
    printf("%s: %lld %s", name, got, ok ? "ok\n" : "FAIL");
    if (!ok)
        printf(" (want %lld)\n", want);
    failures += !ok;
}

static void text(const char *name, const char *got, const char *want) {
    int ok = !strcmp(got, want);
    printf("%s: [%s] %s", name, got, ok ? "ok\n" : "FAIL");
    if (!ok)
        printf(" (want [%s])\n", want);
    failures += !ok;
}

static void upper(void) {
    char b[8] = "aZ\xe4{";
    check("upr.returns", p__strupr(b) == b, 1);
    text("upr.text", bytes(b, 5), "AZ\\e4{\\00");
    strcpy(b, "aZz");
    check("upr.s", p__strupr_s(b, 4), 0);
    text("upr.s_text", b, "AZZ");
    check("upr.s_null", p__strupr_s(NULL, 4), 22);
    strcpy(b, "abc");
    check("upr.s_unterminated", p__strupr_s(b, 3), 22);
    text("upr.s_unterminated_text", bytes(b, 3), "\\00bc");
}

static int counted(const char *f, ...) {
    va_list v;
    va_start(v, f);
    int n = p__vscprintf(f, v);
    va_end(v);
    return n;
}

static int countedw(const wchar_t *f, ...) {
    va_list v;
    va_start(v, f);
    int n = p__vscwprintf(f, v);
    va_end(v);
    return n;
}

static void sets(void) {
    char b[8] = "hello";
    wchar_t w[8] = L"hello";
    check("vsc.narrow", counted("%d %s", 100, "abc"), 7);
    check("vsc.wide", countedw(L"%d %s", 100, L"abc"), 7);
    check("set.count", p__strnset_s(b, 8, 'x', 2), 0);
    text("set.count_text", bytes(b, 6), "xxllo\\00");
    check("set.all", p__strset_s(b, 6, 'y'), 0);
    text("set.all_text", bytes(b, 6), "yyyyy\\00");
    check("set.null", p__strset_s(NULL, 6, 'y'), 22);
    check("set.size_zero", p__strset_s(b, 0, 'z'), 22);
    check("set.wide_count", p__wcsnset_s(w, 8, 'x', 9), 0);
    text("set.wide_count_text", units(w, 6), "xxxxx\\0000");
    check("set.wide_all", p__wcsset_s(w, 6, 'y'), 0);
    text("set.wide_all_text", units(w, 6), "yyyyy\\0000");
    check("set.wide_null", p__wcsset_s(NULL, 6, 'y'), 22);
}

static void scans(void) {
    int a = -1, b = -1;
    char s[8] = "#######", c = '#';
    wchar_t w[8] = L"#######";
    check("sscan.text", p_sscanf_s("12 abc", "%d %s", &a, s, 8u), 2);
    check("sscan.text_number", a, 12);
    text("sscan.text_text", s, "abc");
    check("sscan.too_small", p_sscanf_s("12 abcdef", "%d %s", &a, s, 4u), 1);
    text("sscan.too_small_unwritten", s, "abc");
    check("sscan.char", p_sscanf_s("xy", "%c%*c%d", &c, 1u, &a), 1);
    check("sscan.char_value", c, 'x');
    check("sscan.wide", p_swscanf_s(L"abc 7", L"%s %d", w, 8u, &a), 2);
    text("sscan.wide_text", units(w, 4), "abc\\0000");
    check("sscan.wide_number", a, 7);
    check("sscan.count", p__snscanf_s("123456", 3, "%d", &b), 1);
    check("sscan.count_number", b, 123);
    check("sscan.wide_count", p__snwscanf_s(L"98765", 2, L"%d", &b), 1);
    check("sscan.wide_count_number", b, 98);
    // Four bytes and no more.
    __int64 v = 0x1111111111111111;
    check("sscan.i32", p_sscanf("-52", "%I32d", &v), 1);
    check("sscan.i32_number", v, 0x11111111ffffffcc);
    v = 0x1111111111111111;
    check("sscan.i32_hexadecimal", p_sscanf("0x52", "%I32x", &v), 1);
    check("sscan.i32_hexadecimal_number", v, 0x1111111100000052);
}

static void strings(void) {
    char b[8] = "ab";
    static const char s[] = "abc", e[] = "";
    static const wchar_t w[] = L"";
    check("str.empty_needle", OFF(p_strstr(s, ""), s), 0);
    check("str.empty_both", OFF(p_strstr(e, ""), e), 0);
    check("str.wide_empty_both", OFF(p_wcsstr(w, L""), w), 0);
    check("str.ncat_null_src", p_strncat_s(b, 8, NULL, 1), 22);
    check("str.ncat_count_zero", p_strncat_s(b, 8, "x", 0), 0);
    text("str.ncat_text", b, "ab");
    memcpy(b, "abcd", 4);
    check("str.cat_unterminated", p_strcat_s(b, 4, "x"), 22);
    // A count of 0: an empty string copied, nothing appended.
    wchar_t v[8] = L"pq";
    strcpy(b, "pq");
    check("str.zero_append", p_strncat_s(b, 8, "x", 0) + p_wcsncat_s(v, 8, L"x", 0), 0);
    check("str.zero_append_text", !strcmp(b, "pq") && !wcscmp(v, L"pq"), 1);
    check("str.zero_copy", p_strncpy_s(b, 8, "x", 0) + p_wcsncpy_s(v, 8, L"x", 0), 0);
    check("str.zero_copy_text", b[0] + v[0], 0);
    check("str.zero_nowhere", p_strncpy_s(NULL, 0, NULL, 0) + p_wcsncpy_s(NULL, 0, NULL, 0), 0);
    check("str.wide_cat_null_src", p_wcscat_s(v, 8, NULL), 22);
}

// The secure copies of "pqr", alone and after "0", in buffers of 1 to 6 with
// counts up to one past the text: what fits is copied, _TRUNCATE cuts.
static void secured(void) {
    int copies = 0, appends = 0, cut = 0;
    for (int size = 1; size < 7; size++)
        for (int k = 1; k < 6; k++)
            for (int first = 0; first < 2; first++) {
                char b[12] = "0", want[12] = "0";
                wchar_t w[12] = L"0";
                size_t count = k == 5 ? _TRUNCATE : (size_t)k;
                int length = k < 3 ? k : 3, status = 0, got, got_wide;
                if (first && size == 1) {
                    status = 22; // "0" does not end within the size.
                } else if (first + length < size) {
                    memcpy(want + first, "pqr", length);
                    want[first + length] = 0;
                } else if (count == _TRUNCATE) {
                    status = STRUNCATE;
                    memcpy(want + first, "pqr", size - 1 - first);
                    want[size - 1] = 0;
                    cut++;
                } else {
                    status = ERANGE;
                    want[0] = 0;
                }
                got = first ? p_strncat_s(b, size, "pqr", count) : p_strncpy_s(b, size, "pqr", count);
                got_wide = first ? p_wcsncat_s(w, size, L"pqr", count) : p_wcsncpy_s(w, size, L"pqr", count);
                int wrong = got != status || got_wide != status || strcmp(b, want) ||
                            strcmp(units(w, (int)wcslen(w)), want);
                *(first ? &appends : &copies) += wrong;
            }
    check("str.sized_copies_wrong", copies, 0);
    check("str.sized_appends_wrong", appends, 0);
    check("str.sized_cut", cut, 6);
    char b[4] = "0";
    wchar_t w[4] = L"0";
    check("str.cat_no_end", p_strcat_s(b, 1, "x"), 22);
    check("str.wide_cat_no_end", p_wcscat_s(w, 1, L"x"), 22);
    check("str.cat_no_end_text", b[0] + w[0], 2 * '0');
}

static void numbers(void) {
    char *e = NULL;
    wchar_t *f = NULL;
    static const char s[] = "12";
    static const wchar_t w[] = L"12";
    check("num.base", p_strtol(s, &e, 1), 0);
    check("num.base_end", e == s, 1);
    check("num.wide_base", p__wcstoi64(w, &f, 37), 0);
    check("num.wide_base_end", f == w, 1);
    check("num.null", p_strtol(NULL, &e, 10), 0);
    check("num.null_end", e == NULL, 1);
    // 2^32, 2^64 and their negatives: the type's maximum.
    check("num.unsigned", p_strtoul("4294967296", NULL, 10), 0xffffffff);
    check("num.unsigned_negative", p_strtoul("-4294967296", NULL, 10), 0xffffffff);
    check("num.unsigned_wide_negative", p_wcstoul(L"-4294967296", NULL, 10), 0xffffffff);
    check("num.unsigned_64_negative", (long long)p__wcstoui64(L"-18446744073709551616", NULL, 10), -1);
}

static void classes(void) {
    int controls = 0, others = 0;
    for (int c = 0x80; c < 0xa0; c++) {
        controls += p_iswctype(c, 0x20) == 0x20;
        others += p_iswctype(c, 0xffdf) != 0;
    }
    check("cls.c1_controls", controls, 0x20);
    check("cls.c1_nothing_else", others, 0);
    // The ordinal indicators are letters with no case, the micro sign a small
    // letter. A superscript digit is no decimal digit, but printable. The
    // soft hyphen is a format character.
    static const struct {
        const char *name;
        wchar_t c;
        int alpha, lower, print;
    } wide[] = {
        {"cls.feminine_ordinal", 0xaa, 1, 0, 1}, {"cls.soft_hyphen", 0xad, 0, 0, 0},
        {"cls.superscript_two", 0xb2, 0, 0, 1},  {"cls.superscript_three", 0xb3, 0, 0, 1},
        {"cls.micro_sign", 0xb5, 1, 1, 1},       {"cls.superscript_one", 0xb9, 0, 0, 1},
        {"cls.masculine_ordinal", 0xba, 1, 0, 1},
    };
    for (int i = 0; i < 7; i++) {
        wchar_t c = wide[i].c;
        int none = p_iswdigit(c) | p_iswspace(c) | p_iswxdigit(c);
        // The bits a letter, a small one and a sign have.
        int mask = wide[i].alpha ? _ALPHA & ~(_UPPER | _LOWER) : wide[i].print ? _PUNCT : 0;
        mask |= wide[i].lower ? _LOWER : 0;
        check(wide[i].name, !none && !!p_iswalpha(c) == wide[i].alpha && !!p_iswalnum(c) == wide[i].alpha &&
              !!p_iswlower(c) == wide[i].lower && !!p_iswprint(c) == wide[i].print &&
              !!p_iswgraph(c) == wide[i].print && p_iswctype(c, 0xffff) == mask, 1);
    }
    check("cls.toupper_eof", p_toupper(-1), -1);
    check("cls.tolower_eof", p_tolower(-1), -1);
    // Windows-1252's small letters above 0x7F and their capitals (inferred).
    int wrong = 0;
    for (int c = 0x80; c < 0x100; c++) {
        int want = c == 0x9a || c == 0x9c || c == 0x9e ? c - 0x10 : c == 0xff ? 0x9f
                 : c >= 0xe0 && c != 0xf7 ? c - 0x20 : c;
        wrong += p_toupper(c) != want;
    }
    check("cls.toupper_above_ascii_wrong", wrong, 0);
    // NTAPI, so not in FUNCTIONS.
    wchar_t(NTAPI * upcase)(wchar_t) = (void *)GetProcAddress(GetModuleHandleW(MODULE), "RtlUpcaseUnicodeChar");
    wrong = 0;
    for (int c = 0; c < 0x10000; c++)
        wrong += p_towupper(c) != upcase(c);
    check("cls.towupper_wrong", wrong, 0);
}

static void indexes(void) {
    static DWORD got[1100];
    int n = 0, wrong = 0, seen = 0;
    int *e = p__errno();
    *e = 0x5a5a;
    // One no one has: the last an empty process gives out.
    SetLastError(0);
    check("tls.free_unallocated", TlsFree(1087), 0);
    check("tls.free_unallocated_error", GetLastError(), ERROR_INVALID_PARAMETER);
    SetLastError(0);
    check("tls.free_unallocated_in_teb", TlsFree(63), 0);
    check("tls.free_unallocated_in_teb_error", GetLastError(), ERROR_INVALID_PARAMETER);
    while (n < 1100 && (got[n] = TlsAlloc()) != TLS_OUT_OF_INDEXES)
        n++;
    // The program's DLLs have some: every index is theirs or ours.
    static char used[1088];
    for (int i = 0; i < n; i++) {
        wrong += got[i] >= 1088 || used[got[i]];
        used[got[i] % 1088] = 1;
        TlsSetValue(got[i], (void *)(size_t)(i + 1));
        seen += got[i] == 63;
    }
    int theirs = 0;
    for (DWORD i = 0; i < 1088; i++)
        theirs += !used[i] && TlsFree(i);
    check("tls.indexes", n + theirs, 1088);
    check("tls.index_63", seen, 1);
    check("tls.errno_kept", *e, 0x5a5a);
    *e = 0;
    for (int i = 0; i < n; i++)
        wrong += TlsGetValue(got[i]) != (void *)(size_t)(i + 1);
    check("tls.values_wrong", wrong, 0);
    check("tls.same_errno", p__errno() == e, 1);
}

static int secure(wchar_t *b, size_t size, size_t count, const wchar_t *f, ...) {
    va_list v;
    va_start(v, f);
    int n = p__vsnwprintf_s(b, size, count, f, v);
    va_end(v);
    return n;
}

// _snwprintf_s formats floating point, and takes its argument.
static void floats(void) {
    wchar_t w[64];
    check("fmt.wide_float", p__snwprintf_s(w, 64, _TRUNCATE, L"%f %d", 2.5, 9), 10);
    text("fmt.wide_float_text", units(w, (int)wcslen(w)), "2.500000 9");
    check("fmt.wide_float_v", secure(w, 64, _TRUNCATE, L"%.2e|%g %s", 1250.0, 0.375, L"z"), 16);
    text("fmt.wide_float_v_text", units(w, (int)wcslen(w)), "1.25e+03|0.375 z");
    check("fmt.wide_float_cut", p__snwprintf_s(w, 4, _TRUNCATE, L"%f", 2.5), -1);
    text("fmt.wide_float_cut_text", units(w, (int)wcslen(w)), "2.5");
    w[0] = '#';
    check("fmt.wide_count_zero", p__snwprintf_s(w, 4, 0, L"x") + w[0], -1);
}

static const char *format(const char *f, ...) {
    static char b[64];
    va_list v;
    va_start(v, f);
    int n = p__vscprintf(f, v);
    va_end(v);
    long long a = 0, c = 0;
    va_start(v, f);
    a = va_arg(v, long long), c = va_arg(v, long long);
    va_end(v);
    int m = p__snprintf(b, sizeof b, f, a, c);
    check("fmt.length", m, n);
    return b;
}

static void formats(void) {
    struct {
        USHORT Length, MaximumLength;
        void *Buffer;
    } ansi = {3, 4, "abcdef"}, unicode = {4, 6, L"wxyz"};
    char b[64];
    int n = 77;
    text("fmt.precision_and_zero", format("%08.3d|", 5ll, 0ll), "     005|");
    p__snprintf(b, 64, "a%nb%d", 5, 6);
    text("fmt.no_n", b, "anb5");
    check("fmt.n_untouched", n, 77);
    p__snprintf(b, 64, "%f %d", 5, 6);
    text("fmt.no_float", b, "f 5");
    p__snprintf(b, 64, "%Z|%wZ|", &ansi, &unicode);
    text("fmt.counted", b, "abc|wx|");
    memset(b, '#', 4);
    check("fmt.s_count_zero", p__snprintf_s(b, 4, 0, "x"), -1);
    check("fmt.s_count_zero_text", b[0], 0);
    b[0] = '#';
    check("fmt.s_truncate", p__snprintf_s(b, 4, (size_t)-1, "%s", "abcdef"), -1);
    text("fmt.s_truncate_text", bytes(b, 4), "abc\\00");
    check("fmt.s_null", p__snprintf_s(NULL, 4, 2, "x"), -1);
    int wrong = 0;
    for (int size = 1; size < 7; size++) {
        wchar_t w[8];
        char want[8] = "";
        int fits = size > 4;
        memcpy(want, "6091", fits ? 4 : size - 1);
        int length = p__snprintf_s(b, size, _TRUNCATE, "%d", 6091);
        wrong += length != (fits ? 4 : -1) || strcmp(b, want);
        length = p__snwprintf_s(w, size, _TRUNCATE, L"%d", 6091);
        wrong += length != (fits ? 4 : -1) || strcmp(units(w, (int)wcslen(w)), want);
    }
    check("fmt.s_truncate_sizes_wrong", wrong, 0);
    p__snprintf(b, 64, "%#.o|%#.0o|%#3.0o|%.0o|", 0, 0, 0, 0);
    text("fmt.octal_zero", b, "0|0|  0||");
    p__snprintf(b, 64, "%Ix %zx %tx|", ~(size_t)0, ~(size_t)0, ~(size_t)0);
    check("fmt.pointer_sized", strspn(b, "f "), 6 * sizeof(void *) + 2);
    p__snprintf(b, 64, "%$%d", 3);
    text("fmt.dollar", b, "$3");
}

int main(void) {
    load();
    if (missing)
        return 100;
    upper();
    sets();
    scans();
    strings();
    secured();
    numbers();
    formats();
    floats();
    classes();
    indexes();
    printf("failures: %d\n", failures);
    return failures;
}
