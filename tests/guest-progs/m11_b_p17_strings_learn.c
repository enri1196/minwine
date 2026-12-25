// level: crt
// link: shlwapi ole32 oleaut32
//
// M11, D1324, self-checking (D49, oracle = no): what Learn says of
// shlwapi's string functions where Wine answers otherwise, and the rules
// D1324 marks inferred, as minwine's own answers. The "observe" lines are
// for a native run to compare.
#define _WIN32_IE 0x0700
#include "m11_b_p17.h"

static void learn(void) {
    const WCHAR *w = L"Red green, RED Green";
    const char *a = "Red green, RED Green";
    char ab[32];
    int v = 0;
    check("rchr-i", AT(StrRChrIW(w, NULL, L'g'), w) == 15 && AT(StrRChrIA(a, a + 15, 'G'), a) == 4);
    // "(optional white space)(optional sign)(one or more decimal digits)", of
    // StrToInt too; Wine takes them in StrToIntEx alone.
    check("int-blanks", StrToIntW(L" \t31") == 31 && StrToIntA("+31") == 31 && StrToIntA(" -31") == -31);
    check("intex-blanks", StrToIntExW(L" +31", STIF_DEFAULT, &v) && v == 31);
    // "Fractions of seconds are ignored"; Wine rounds.
    check("time-fraction", StrFromTimeIntervalA(ab, 32, 34999, 3) == 7 && same_a(ab, " 34 sec"));
    // The C run-time's ASCII order: "returns z - d".
    check("cmp-c", StrCmpCW(L"a", L"B") == 'a' - 'B' && StrCmpCA("a", "B") == 'a' - 'B' && !StrCmpCW(L"q", L"q"));
    check("cmp-nc", StrCmpNCW(L"figure", L"figs", 3) == 0 && StrCmpNCA("figure", "figs", 4) == 'u' - 's');
    check("cmp-nic", StrCmpNICW(L"FIGure", L"figs", 3) == 0 && StrCmpNICA("FIGURE", "figs", 4) == 'u' - 's');
    check("time-minutes", StrFromTimeIntervalA(ab, 32, 74000, 3) == 13 && same_a(ab, " 1 min 14 sec"));
    check("time-size", StrFromTimeIntervalW(NULL, 0, 34000, 2) == 8);
    check("chr-n", AT(StrChrNW(w, L'g', 5), w) == 4 && !StrChrNW(w, L'g', 4));
    check("chr-ni", AT(StrChrNIW(w, L'D', 3), w) == 2 && !StrChrNIW(w, L'D', 2));
    check("str-n", AT(StrStrNW(w, L"green", 9), w) == 4 && !StrStrNW(w, L"green", 8));
    check("str-ni", AT(StrStrNIW(w, L"GREEN", 9), w) == 4 && !StrStrNIW(w, L"GREEN", 8));
    WCHAR menu[32] = L"Pla&y list";
    char menu_a[32] = "&Tools";
    check("mnemonic", SHStripMneumonicW(menu) == L'y' && same_w(menu, L"Play list"));
    check("mnemonic-a", SHStripMneumonicA(menu_a) == 'T' && same_a(menu_a, "Tools"));
    wcscpy(menu, L"Exit (&E)");
    check("mnemonic-suffix", SHStripMneumonicW(menu) == L'E' && same_w(menu, L"Exit"));
    wcscpy(menu, L"plain");
    check("mnemonic-none", SHStripMneumonicW(menu) == 0 && same_w(menu, L"plain"));
}

/// D1324's inferred rules.
static void inferred(void) {
    WCHAR w[32];
    char a[32];
    int n = 5;
    check("null-search", !StrChrW(NULL, L'a') && !StrStrA("text", NULL) && !StrStrW(L"text", L""));
    check("null-compare", StrCmpW(NULL, NULL) == 0 && StrCmpW(NULL, L"") < 0 && StrCmpIW(L"", NULL) > 0);
    check("null-dup", !StrDupW(NULL) && !StrDupA(NULL));
    check("chr-terminator", !StrChrW(L"text", 0));
    check("intex-none", !StrToIntExW(L"none", STIF_DEFAULT, &n) && n == 0);
    wcscpy(w, L"untouched");
    check("size-small", !StrFormatByteSizeW(1340, w, 7) && same_w(w, L"untouched"));
    check("size-just", same_w(StrFormatByteSizeW(1340, w, 8), L"1.30 KB"));
    check("size-ex-small", StrFormatByteSizeEx(1340, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS, w, 7)
        == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER));
    check("size-ex-flags", StrFormatByteSizeEx(1340, 0, w, 32) == E_INVALIDARG);
    check("size-ex-unsigned", StrFormatByteSizeEx(~0ULL, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS, w, 32) == S_OK
        && same_w(w, L"15.9 EB"));
    check("size-ex-next", StrFormatByteSizeEx((1000 << 10) - 1, SFBS_FLAGS_ROUND_TO_NEAREST_DISPLAYED_DIGIT, w, 32) == S_OK
        && same_w(w, L"0.98 MB"));
    check("kb-negative", same_w(StrFormatKBSizeW(-70000, w, 32), L"0 KB"));
    check("kb-up", same_w(StrFormatKBSizeW(2049, w, 32), L"3 KB"));
    check("time-zero", StrFromTimeIntervalW(w, 32, 999, 3) == 6 && same_w(w, L" 0 sec"));
    check("time-hours", StrFromTimeIntervalW(w, 32, 7384000, 5) == 17 && same_w(w, L" 2 hr 3 min 4 sec"));
    check("print-no-room", wnsprintfA(a, 0, "x") < 0 && wnsprintfW(NULL, 9, L"x") < 0);
    STRRET r = {.uType = 9};
    check("ret-type", StrRetToBufW(&r, NULL, w, 32) == E_INVALIDARG);
    r.uType = STRRET_CSTR;
    strcpy(r.cStr, "cut short");
    check("ret-cut", StrRetToBufA(&r, NULL, a, 4) == S_OK && same_a(a, "cut"));
}

static void observations(void) {
    WCHAR w[64] = L"x";
    char a[64] = "x";
    const WCHAR *text = L"abcabc";
    StrNCatA(a, "abcdef", 3);
    printf("observe ncat 3: %s\n", a);
    observe("int blank", StrToIntA(" 7"));
    observe("int plus", StrToIntA("+7"));
    StrFormatByteSizeW(-70000, w, 64);
    observe_text("size negative", w);
    StrFormatKBSizeW(-70000, w, 64);
    observe_text("kb negative", w);
    StrFormatByteSizeEx(~0ULL, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS, w, 64);
    observe_text("size ex largest", w);
    StrFromTimeIntervalW(w, 64, 34500, 3);
    observe_text("time half", w);
    StrFormatByteSizeW(1000, w, 64);
    observe_text("size 1000", w);
    StrFormatByteSizeW(1023 << 10, w, 64);
    observe_text("size 1023 KB", w);
    observe("size small buffer", StrFormatByteSizeW(1340, w, 7) != NULL);
    StrFormatKBSizeW(1, w, 64);
    observe_text("kb 1", w);
    StrFromTimeIntervalW(w, 64, 7384000, 5);
    observe_text("time hours", w);
    observe("print cut", wnsprintfW(w, 4, L"longer"));
    wnsprintfW(w, 64, L"%05d %#x", 42, 42);
    observe_text("print flags", w);
    observe("cmp null", StrCmpW(NULL, L""));
    observe("rstr overlapping the end", StrRStrIW(text, text + 4, L"abc") - text);
}

int main(void) {
    learn();
    inferred();
    observations();
    return fails != 0;
}
