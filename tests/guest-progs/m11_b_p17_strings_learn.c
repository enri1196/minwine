// level: crt
// link: shlwapi ole32 oleaut32
//
// M11, D1324, self-checking (D49, oracle = no): what Windows and Learn say of
// shlwapi's string functions where Wine may answer otherwise, and the rules
// D1324 marks inferred, as minwine's own answers. native() holds what the
// probe of run 51923981536 (Windows Server 2025, both widths) shows:
// docs/m11-evidence/base-api-waves/r1/probes/m11_waves_text_probe-stdout.txt.
// The "observe" lines are for a native run to compare.
// Native run 52106714478 confirmed nothing here: the program crashed on Windows
// before its buffered output was written (D1418).
#define _WIN32_IE 0x0700
#include "m11_b_p17.h"

/// All `n` units of a buffer, `.` for a terminator.
static void show_a(const char *b, int n, char *out) {
    for (int i = 0; i < n; i++) out[i] = b[i] ? b[i] : '.';
    out[n] = 0;
}

static void show_w(const WCHAR *b, int n, char *out) {
    for (int i = 0; i < n; i++) out[i] = b[i] ? (char)b[i] : '.';
    out[n] = 0;
}

/// Every unit that the counted copies write, for each count from -1 to 8.
static void counted(void) {
    static const char *const ncat[] = {
        "ab.~~~~~~~", "ab.~~~~~~~", "ab.~~~~~~~", "abc.~~~~~~", "abcd.~~~~~",
        "abcde.~~~~", "abcdef.~~~", "abcdefg.~~", "abcdefg.~~", "abcdefg.~~"};
    static const char *const buff[] = {
        "ab.~~~~~~~", "ab.~~~~~~~", "ab.~~~~~~~", "ab.~~~~~~~", "ab.~~~~~~~",
        "abc.~~~~~~", "abcd.~~~~~", "abcde.~~~~", "abcdef.~~~", "abcdefg.~~"};
    static const char *const copy[] = {
        "ab.~~~~~~~", "ab.~~~~~~~", ".b.~~~~~~~", "c..~~~~~~~", "cd.~~~~~~~",
        "cde.~~~~~~", "cdef.~~~~~", "cdefg.~~~~", "cdefg.~~~~", "cdefg.~~~~"};
    char got[16], name[32];
    for (int n = -1; n <= 8; n++) {
        char a[5][16];
        WCHAR w[5][16];
        for (int i = 0; i < 5; i++) {
            memcpy(a[i], "ab\0~~~~~~~~~~~~", 16);
            memcpy(w[i], L"ab\0~~~~~~~~~~~~", 32);
        }
        StrNCatA(a[0], "cdefg", n);
        StrNCatW(w[0], L"cdefg", n);
        StrCatBuffA(a[1], "cdefg", n);
        StrCatBuffW(w[1], L"cdefg", n);
        StrCpyNW(w[2], L"cdefg", n);
        int ok = 1;
        show_a(a[0], 10, got), ok &= same_a(got, ncat[n + 1]);
        show_w(w[0], 10, got), ok &= same_a(got, ncat[n + 1]);
        show_a(a[1], 10, got), ok &= same_a(got, buff[n + 1]);
        show_w(w[1], 10, got), ok &= same_a(got, buff[n + 1]);
        show_w(w[2], 10, got), ok &= same_a(got, copy[n + 1]);
        snprintf(name, sizeof name, "counted %d", n);
        check(name, ok);
    }
    // At the end of the buffer the text is cut, past it nothing happens.
    static const struct {
        DWORD at, end;
        const char *want;
    } chain[] = {{3, 5, "ab.cd.~~"}, {5, 5, "ab.~~.~~"}, {6, 5, "ab.~~.~~"}, {7, 7, "ab.~~~~~"}};
    for (int i = 0; i < 4; i++) {
        WCHAR w[16];
        memcpy(w, L"ab\0~~~~~~~~~~~~", 32);
        DWORD end = StrCatChainW(w, 6, chain[i].at, L"cdefg");
        show_w(w, 8, got);
        snprintf(name, sizeof name, "chain at %lu", chain[i].at);
        check(name, same_a(got, chain[i].want) && end == chain[i].end);
    }
}

static int size_ex(ULONGLONG size, SFBS_FLAGS flags, const WCHAR *want) {
    WCHAR w[32];
    return StrFormatByteSizeEx(size, flags, w, 32) == S_OK && same_w(w, want);
}

static int time_is(DWORD ms, int digits, const char *want) {
    char a[64];
    int n = StrFromTimeIntervalA(a, 64, ms, digits);
    return same_a(a, want) && n == (int)strlen(want);
}

static void native(void) {
    char a[64];
    WCHAR w[64];
    int v = 777;
    LONGLONG big = 777;
    counted();
    // Learn has blanks and a sign before the digits of all four functions.
    check("int-blanks", !StrToIntW(L" \t31") && !StrToIntA("+31") && !StrToIntA(" -31") && StrToIntA("-31") == -31);
    check("intex-blanks", StrToIntExW(L" +31", STIF_DEFAULT, &v) && v == 31 && StrToIntExA("\n-31", STIF_SUPPORT_HEX, &v) && v == -31);
    check("intex-hex-none", !StrToIntExA("0x", STIF_SUPPORT_HEX, &v) && v == 0 && StrToIntExA("0x", STIF_DEFAULT, &v) && v == 0);
    check("intex-none", !StrToIntExW(L"none", STIF_DEFAULT, &v) && v == 0 && !StrToInt64ExA("--5", STIF_DEFAULT, &big) && big == 0);
    check("int-low-bits", StrToIntA("4294967295") == -1 && StrToInt64ExA("0xFFFFFFFFF", STIF_SUPPORT_HEX, &big) && big == 0xFFFFFFFFFll);
    check("size-1000", same_w(StrFormatByteSizeW(1000, w, 64), L"1000 bytes") && same_w(StrFormatByteSizeW(1023 << 10, w, 64), L"0.99 MB"));
    check("size-largest", same_w(StrFormatByteSizeW(MAXLONGLONG, w, 64), L"7.99 EB"));
    check("size-ex-unsigned", size_ex(~0ULL, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS, L"15.9 EB")
        && size_ex(~0ULL, SFBS_FLAGS_ROUND_TO_NEAREST_DISPLAYED_DIGIT, L"16.0 EB"));
    check("size-ex-next", size_ex((1000 << 10) - 1, SFBS_FLAGS_ROUND_TO_NEAREST_DISPLAYED_DIGIT, L"0.98 MB")
        && size_ex((1000 << 10) - 1, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS, L"999 KB"));
    check("kb-up", same_w(StrFormatKBSizeW(1025, w, 64), L"2 KB") && same_a(StrFormatKBSizeA(1, a, 64), "1 KB"));
    check("kb-negative", same_w(StrFormatKBSizeW(-1024, w, 64), L"0 KB") && same_w(StrFormatKBSizeW(-1048576, w, 64), L"(1,023) KB"));
    check("kb-largest", same_a(StrFormatKBSizeA(MAXLONGLONG, a, 64), "(9,007,199,254,740,991) KB"));
    // Learn: "Fractions of seconds are ignored".
    check("time-nearest", time_is(499, 3, " 0 sec") && time_is(500, 3, " 1 sec") && time_is(1500, 3, " 2 sec"));
    check("time-carry", time_is(59499, 1, " 50 sec") && time_is(59500, 1, " 1 min") && time_is(59500, 2, " 1 min 0 sec"));
    check("time-hours", time_is(3725999, 2, " 1 hr 2 min") && time_is(3725999, 3, " 1 hr 2 min 6 sec"));
    check("time-no-minutes", time_is(3600000, 2, " 1 hr 0 sec") && time_is(86400000, 1, " 20 hr"));
    check("time-wraps", time_is(MAXDWORD, 7, " 0 sec") && time_is(5000, 0, ""));
}

static void learn(void) {
    const WCHAR *w = L"Red green, RED Green";
    const char *a = "Red green, RED Green";
    char ab[32];
    check("rchr-i", AT(StrRChrIW(w, NULL, L'g'), w) == 15 && AT(StrRChrIA(a, a + 15, 'G'), a) == 4);
    // The C run-time's ASCII order: "returns z - d".
    check("cmp-c", StrCmpCW(L"a", L"B") == 'a' - 'B' && StrCmpCA("a", "B") == 'a' - 'B' && !StrCmpCW(L"q", L"q"));
    check("cmp-nc", StrCmpNCW(L"figure", L"figs", 3) == 0 && StrCmpNCA("figure", "figs", 4) == 'u' - 's');
    check("cmp-nic", StrCmpNICW(L"FIGure", L"figs", 3) == 0 && StrCmpNICA("FIGURE", "figs", 4) == 'u' - 's');
    check("time-minutes", StrFromTimeIntervalA(ab, 32, 74000, 3) == 13 && same_a(ab, " 1 min 14 sec"));
    // " 34 sec", without the terminator (run C41 of docs/m11-evidence/typed).
    check("time-size", StrFromTimeIntervalW(NULL, 0, 34000, 2) == 7);
    check("chr-n", AT(StrChrNW(w, L'g', 5), w) == 4 && !StrChrNW(w, L'g', 4));
    check("chr-ni", AT(StrChrNIW(w, L'D', 3), w) == 2 && !StrChrNIW(w, L'D', 2));
    for (int n = 3; n < 13; n++) observe("str-n", AT(StrStrNW(w, L"green", n), w));
    for (int n = 3; n < 13; n++) observe("str-ni", AT(StrStrNIW(w, L"GREEN", n), w));
    // Whether the count bounds the whole match or where it begins: on Windows the second (C46 probe7,
    // "search 0"), in kernelbase's functions here the first.
    check("str-n", AT(StrStrNW(w, L"green", 9), w) == 4 && !StrStrNW(w, L"green", 4));
    check("str-ni", AT(StrStrNIW(w, L"GREEN", 9), w) == 4 && !StrStrNIW(w, L"GREEN", 4));
    WCHAR menu[32] = L"Pla&y list";
    char menu_a[32] = "&Tools";
    check("mnemonic", SHStripMneumonicW(menu) == L'y' && same_w(menu, L"Play list"));
    check("mnemonic-a", SHStripMneumonicA(menu_a) == 'T' && same_a(menu_a, "Tools"));
    wcscpy(menu, L"Exit (&E)");
    check("mnemonic-suffix", SHStripMneumonicW(menu) == L'E' && same_w(menu, L"Exit"));
    wcscpy(menu, L"plain");
    // The first character, where there is no mark (run C41, probe: "menu 20: 110 [none]").
    check("mnemonic-none", SHStripMneumonicW(menu) == L'p' && same_w(menu, L"plain"));
}

/// D1324's inferred rules.
static void inferred(void) {
    WCHAR w[32];
    char a[32];
    check("null-search", !StrChrW(NULL, L'a') && !StrStrA("text", NULL) && !StrStrW(L"text", L""));
    // Windows has -2 for each (C46 probe7, "compare none"), kernelbase's functions here another.
    check("null-compare", StrCmpW(NULL, L"") < 0);
    observe("null-compare both", StrCmpW(NULL, NULL));
    observe("null-compare first", StrCmpW(NULL, L""));
    observe("null-compare second", StrCmpIW(L"", NULL));
    check("null-dup", !StrDupW(NULL) && !StrDupA(NULL));
    check("chr-terminator", !StrChrW(L"text", 0));
    wcscpy(w, L"untouched");
    // Cut, and the buffer is the answer (run C41).
    check("size-small", StrFormatByteSizeW(1340, w, 7) == w && same_w(w, L"1.30 K"));
    check("size-just", same_w(StrFormatByteSizeW(1340, w, 8), L"1.30 KB"));
    check("size-ex-small", StrFormatByteSizeEx(1340, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS, w, 7)
        == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER));
    check("size-ex-flags", StrFormatByteSizeEx(1340, 0, w, 32) == E_INVALIDARG);
    check("time-cut", StrFromTimeIntervalW(w, 5, 7384000, 5) == 4 && same_w(w, L" 2 h"));
    check("print-no-room", wnsprintfA(a, 0, "x") < 0);
    STRRET r = {.uType = 9};
    // Run C41, probe: "type 5 in 7: 80004005 [.".
    check("ret-type", StrRetToBufW(&r, NULL, w, 32) == E_FAIL && !w[0]);
    r.uType = STRRET_CSTR;
    strcpy(r.cStr, "cut short");
    // Refused in the text's own width, "type 2 in 7: 8007007a [." of the same run.
    check("ret-cut", StrRetToBufA(&r, NULL, a, 4) == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER) && !a[0]);
}

static void observations(void) {
    WCHAR w[64] = L"x";
    observe("size small buffer", StrFormatByteSizeW(1340, w, 7) != NULL);
    observe("time small buffer", StrFromTimeIntervalW(w, 5, 7384000, 5));
    observe_text("time small buffer", w);
    wcscpy(w, L"abcdef");
    observe("chain in a longer text", StrCatChainW(w, 3, (DWORD)-1, L"x"));
    observe_text("chain in a longer text", w);
    observe("print cut", wnsprintfW(w, 4, L"longer"));
    wnsprintfW(w, 64, L"%05d %#x", 42, 42);
    observe_text("print flags", w);
    observe("cmp null", StrCmpW(NULL, L""));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    native();
    learn();
    inferred();
    observations();
    return fails != 0;
}
