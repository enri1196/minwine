// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// The default locale identifiers, FindNLSString and FindNLSStringEx,
// FindStringOrdinal, FoldStringA and FoldStringW, NormalizeString,
// IsNormalizedString and the internationalized domain names.
//
// Without an argument it prints what Learn documents and Wine gives alike
// (case m11_k32_text, a golden). With `selfcheck` it checks itself what Learn,
// or the RFC it names, has and Wine does not (case m11_k32_text_selfcheck).
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

static const WCHAR *const en = L"en-US";

static void print(const WCHAR *w, int n) {
    printf("\"");
    for (int i = 0; i < n; i++)
        if (w[i] >= 0x20 && w[i] < 0x7f)
            printf("%c", w[i]);
        else
            printf("<%x>", w[i]);
    printf("\"");
}

// ------------------------------------------------------------ searches

static void find(const char *what, DWORD flags, const WCHAR *text, const WCHAR *value) {
    int len = -7;
    SetLastError(12345);
    int at = FindNLSString(LOCALE_USER_DEFAULT, flags, text, -1, value, -1, &len);
    DWORD e = GetLastError();
    int ex = FindNLSStringEx(en, flags, text, -1, value, -1, NULL, NULL, NULL, 0);
    if (at >= 0)
        printf("%s: %d, %d long, Ex %d\n", what, at, len, ex);
    else
        printf("%s: %d, error %lu, length %d, Ex %d\n", what, at, e, len, ex);
}

static void ordinal(const char *what, DWORD flags, const WCHAR *text, int n, const WCHAR *value, int m, BOOL ignore) {
    SetLastError(12345);
    int at = FindStringOrdinal(flags, text, n, value, m, ignore);
    printf("%s: %d", what, at);
    if (at < 0)
        printf(", error %lu", GetLastError());
    printf("\n");
}

static void searches(void) {
    find("the first", FIND_FROMSTART, L"one two Two", L"two");
    find("no flag", 0, L"one two Two", L"two");
    find("the last", FIND_FROMEND | LINGUISTIC_IGNORECASE, L"one two Two", L"two");
    find("at the start", FIND_STARTSWITH, L"one two", L"one");
    find("at the end", FIND_ENDSWITH, L"one two", L"two");
    find("a longer match", 0, L"xA\u030ay", L"\u00c5");
    find("a shorter match", 0, L"x\u00c5y", L"A\u030a");
    find("ignoring accents", NORM_IGNORENONSPACE, L"caf\u00e9", L"cafe");
    ordinal("ordinal, the last", FIND_FROMEND, L"abcabc", -1, L"bc", -1, FALSE);
    ordinal("ordinal, at the start", FIND_STARTSWITH, L"abcabc", 6, L"bc", 2, FALSE);
    ordinal("ordinal, at the end", FIND_ENDSWITH, L"abcabc", 6, L"bc", 2, FALSE);
    ordinal("ordinal, case", FIND_FROMSTART, L"xA\u00c9y", -1, L"a\u00e9", -1, FALSE);
    ordinal("ordinal, ignoring it", FIND_FROMSTART, L"xA\u00c9y", -1, L"a\u00e9", -1, TRUE);
    ordinal("ordinal, a decomposed one", FIND_FROMSTART, L"A\u030a", -1, L"\u00c5", -1, TRUE);
    ordinal("ordinal, a longer value", FIND_FROMSTART, L"ab", -1, L"abc", -1, FALSE);
    ordinal("ordinal, no text", 0, NULL, -1, L"abc", -1, FALSE);
    ordinal("ordinal, a bad flag", NORM_IGNORECASE, L"abc", -1, L"abc", -1, FALSE);
}

// ------------------------------------------------------------ folding

static void fold(const char *what, DWORD flags, const WCHAR *s) {
    WCHAR w[64];
    SetLastError(12345);
    int n = FoldStringW(flags, s, -1, w, 64);
    printf("%s: ", what);
    if (n)
        print(w, n), printf(" %d\n", n);
    else
        printf("0, error %lu\n", GetLastError());
}

static void folding(void) {
    fold("composed", MAP_PRECOMPOSED, L"A\u0308e\u0301x");
    fold("decomposed", MAP_COMPOSITE, L"\u00c4\u00e9x");
    fold("compatibility", MAP_FOLDCZONE, L"\uff21\ufb01\u2460\u00e9");
    fold("both", MAP_FOLDCZONE | MAP_COMPOSITE, L"\uff21\u00e9");
    fold("digits", MAP_FOLDDIGITS, L"\u0661\u0967 7x");
    fold("ligatures", MAP_EXPAND_LIGATURES, L"\u00e6\u00c6\u0153");
    fold("composed and decomposed", MAP_PRECOMPOSED | MAP_COMPOSITE, L"x");
    fold("ligatures and composed", MAP_EXPAND_LIGATURES | MAP_PRECOMPOSED, L"x");
    fold("no flag", 0, L"x");
    WCHAR same[8] = L"abc", w[8];
    SetLastError(12345);
    int n = FoldStringW(MAP_FOLDDIGITS, same, -1, same, 8);
    printf("into itself: %d, error %lu\n", n, GetLastError());
    n = FoldStringW(MAP_FOLDDIGITS, same, 0, w, 8);
    printf("no text: %d, error %lu\n", n, GetLastError());
    char a[16];
    n = FoldStringA(MAP_EXPAND_LIGATURES, "\xe6x", -1, a, 16);
    printf("A: %d \"%s\"\n", n, a);
}

// ------------------------------------------------------------ normalization

static void normal(const char *what, NORM_FORM form, const WCHAR *s) {
    WCHAR w[64];
    SetLastError(12345);
    int n = NormalizeString(form, s, -1, w, 64);
    DWORD e = GetLastError();
    printf("%s: ", what);
    if (n > 0)
        print(w, n);
    else
        printf("%d", n);
    printf(", error %lu, normalized %d %d\n", e, IsNormalizedString(form, s, -1),
           n > 0 && IsNormalizedString(form, w, -1));
}

static void normalization(void) {
    static const WCHAR text[] = L"\u1e69 s\u0307\u0323 \ufb01 \u212b \uac01 \u2460";
    normal("C", NormalizationC, text);
    normal("D", NormalizationD, text);
    normal("KC", NormalizationKC, text);
    normal("KD", NormalizationKD, text);
    normal("another plane", NormalizationD, L"\U0001d15e\U0002f800");
    WCHAR w[8];
    // The size is an estimate, but enough.
    int need = NormalizeString(NormalizationD, L"\u00e9", -1, NULL, 0);
    printf("the size: %s\n", need >= 3 ? "enough" : "too small");
    int n = NormalizeString(NormalizationD, L"\u00e9\u00e9", 2, w, 8);
    print(w, n), printf(" of a counted string\n");
    SetLastError(12345);
    n = NormalizeString(NormalizationD, L"\u00e9\u00e9", -1, w, 3);
    printf("a small buffer: %s, error %lu\n", n < 0 ? "negative" : "not negative", GetLastError());
}

// ------------------------------------------------------------ domain names

typedef int WINAPI convert(DWORD, LPCWSTR, int, LPWSTR, int);

static void name(const char *what, convert *f, DWORD flags, const WCHAR *s) {
    WCHAR w[300];
    SetLastError(12345);
    int n = f(flags, s, -1, w, 300);
    printf("%s: ", what);
    if (n)
        print(w, n), printf(" size %d\n", f(flags, s, -1, NULL, 0));
    else
        printf("0, error %lu\n", GetLastError());
}

static void names(void) {
    name("to ASCII", IdnToAscii, 0, L"B\u00fccher.example");
    name("an ideographic dot", IdnToAscii, 0, L"\u4e2d\u6587\u3002com");
    name("ASCII already", IdnToAscii, 0, L"www.example.com");
    name("nameprep", IdnToNameprepUnicode, 0, L"Stra\u00dfe.\u212bB");
    name("to Unicode", IdnToUnicode, 0, L"xn--bcher-kva.example");
    name("a prohibited character", IdnToAscii, 0, L"a\u2028\u00e9.com");
    name("an empty label", IdnToAscii, 0, L"a..b");
    name("a space", IdnToAscii, IDN_USE_STD3_ASCII_RULES, L"a b\u00fc.com");
    name("a hyphen first", IdnToAscii, IDN_USE_STD3_ASCII_RULES, L"-b\u00fc.com");
    name("unassigned, allowed", IdnToAscii, IDN_ALLOW_UNASSIGNED, L"a\u0221b");
    name("bad Punycode", IdnToUnicode, 0, L"xn--\u00fc.com");
    WCHAR w[8];
    SetLastError(12345);
    int n = IdnToAscii(0, L"b\u00fccher", 6, w, 4);
    printf("a small buffer: %d, error %lu\n", n, GetLastError());
}

// ------------------------------------------------------------ selfcheck

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static int finds(DWORD flags, const WCHAR *text, const WCHAR *value, int at, int len, DWORD error) {
    int n = 99;
    SetLastError(12345);
    return FindNLSString(LOCALE_USER_DEFAULT, flags, text, -1, value, -1, &n) == at && n == len &&
           (at >= 0 || GetLastError() == error);
}

static int selfcheck(void) {
    check("ignoring case, the first", finds(NORM_IGNORECASE, L"one Two two", L"two", 4, 3, 0));
    // "The action completed successfully but yielded no results" (Learn).
    check("not found", finds(FIND_STARTSWITH, L"one two", L"two", -1, 99, 0) &&
                           finds(FIND_ENDSWITH, L"one two", L"one", -1, 99, 0));
    check("two places", finds(FIND_FROMSTART | FIND_FROMEND, L"one", L"one", -1, 99, ERROR_INVALID_FLAGS));
    check("an unknown flag", finds(0x40, L"one", L"one", -1, 99, ERROR_INVALID_FLAGS));
    // Learn's example of CompareInfo.IndexOf, .NET's name for this search.
    check("an ignored character", finds(0, L"ani\u00admal", L"\u00adm", 4, 1, 0));
    SetLastError(12345);
    check("no text", FindNLSString(LOCALE_USER_DEFAULT, 0, L"", 0, L"a", 1, NULL) == -1 &&
                         GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(12345);
    check("a version", FindNLSStringEx(en, 0, L"a", 1, L"a", 1, NULL, (void *)en, NULL, 0) == -1 &&
                           GetLastError() == ERROR_INVALID_PARAMETER);
    // Learn: FIND_FROMSTART is the default.
    check("ordinal without a flag", FindStringOrdinal(0, L"abcabc", -1, L"bc", -1, FALSE) == 1);
    SetLastError(12345);
    check("ordinal, a bad count", FindStringOrdinal(0, L"abc", -2, L"abc", -1, FALSE) == -1 &&
                                      GetLastError() == ERROR_INVALID_PARAMETER);
    WCHAR w[64];
    SetLastError(12345);
    check("folding, a small buffer",
          FoldStringW(MAP_FOLDDIGITS, L"abc", -1, w, 2) == 0 && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
    // Minus the index of what is wrong (Learn).
    SetLastError(12345);
    check("a lone surrogate", NormalizeString(NormalizationC, L"ab\xd800z", -1, w, 64) == -2 &&
                                  GetLastError() == ERROR_NO_UNICODE_TRANSLATION);
    SetLastError(12345);
    check("no such form",
          NormalizeString((NORM_FORM)3, L"ab", -1, w, 64) == 0 && GetLastError() == ERROR_INVALID_PARAMETER);
    // RFC 3454, table A.1: U+0221 is unassigned in Unicode 3.2.
    SetLastError(12345);
    check("unassigned", IdnToAscii(0, L"a\u0221b", -1, w, 64) == 0 && GetLastError() == ERROR_INVALID_NAME);
    SetLastError(12345);
    check("a bad flag of a name", IdnToAscii(0x100, L"ab", -1, w, 64) == 0 && GetLastError() == ERROR_INVALID_FLAGS);
    printf("m11 k32 text: %s\n", fails ? "fail" : "pass");
    return fails;
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "selfcheck") == 0)
        return selfcheck();
    printf("default identifiers: %lx %x %x\n", GetSystemDefaultLCID(), GetSystemDefaultLangID(), GetUserDefaultLangID());
    printf("converted: %lx %lx %lx\n", ConvertDefaultLocale(LOCALE_USER_DEFAULT),
           ConvertDefaultLocale(LOCALE_SYSTEM_DEFAULT), ConvertDefaultLocale(0x407));
    searches();
    folding();
    normalization();
    names();
    return 0;
}
