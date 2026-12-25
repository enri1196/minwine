// level: crt
// link: shlwapi ole32 oleaut32
//
// M11, D1324: shlwapi's string functions by Learn's page of each. Its rules
// that Wine answers differently are in m11_b_p17_strings_learn.c.
#define _WIN32_IE 0x0700
#include "m11_b_p17.h"

static void searches(void) {
    const WCHAR *w = L"Red green, RED Green";
    const char *a = "Red green, RED Green";
    check("chr", AT(StrChrW(w, L'e'), w) == 1 && AT(StrChrA(a, 'e'), a) == 1);
    check("chr-none", !StrChrW(w, L'x') && !StrChrA(a, 'x'));
    check("chr-i", AT(StrChrIW(w, L'D'), w) == 2 && AT(StrChrIA(a, 'G'), a) == 4);
    check("rchr", AT(StrRChrW(w, NULL, L'G'), w) == 15 && AT(StrRChrA(a, NULL, 'g'), a) == 4);
    check("rchr-end", AT(StrRChrW(w, w + 11, L'R'), w) == 0 && AT(StrRChrA(a, a + 12, 'R'), a) == 11);
    check("str", AT(StrStrW(w, L"RED"), w) == 11 && AT(StrStrA(a, "Green"), a) == 15);
    check("str-none", !StrStrW(w, L"red") && !StrStrA(a, "greens"));
    check("str-i", AT(StrStrIW(w, L"GREEN"), w) == 4 && AT(StrStrIA(a, ", red"), a) == 9);
    check("rstr-i", AT(StrRStrIW(w, NULL, L"red"), w) == 11 && AT(StrRStrIA(a, NULL, "gReEn"), a) == 15);
    check("rstr-i-end", AT(StrRStrIW(w, w + 11, L"red"), w) == 0 && AT(StrRStrIA(a, a + 11, "GREEN"), a) == 4);
    // Known only from Wine's behaviour: an occurrence counts by where it
    // starts, and may go on past the end.
    check("rstr-i-over", AT(StrRStrIW(w, w + 12, L"red"), w) == 11 && AT(StrRStrIA(a, a + 1, "RED"), a) == 0);
    check("spn", StrSpnW(w, L"deR") == 3 && StrSpnA(a, "gRed ") == 5);
    check("spn-none", StrSpnW(w, L"x") == 0 && StrSpnA("", "x") == 0);
    check("cspn", StrCSpnW(w, L",g") == 4 && StrCSpnA(a, ",") == 9);
    check("cspn-all", StrCSpnW(w, L"xyz") == 20 && StrCSpnA(a, "") == 20);
    check("cspn-i", StrCSpnIW(w, L"DG") == 2 && StrCSpnIA(a, "GN") == 4);
    check("pbrk", AT(StrPBrkW(w, L", "), w) == 3 && AT(StrPBrkA(a, ",E"), a) == 9 && !StrPBrkW(w, L"xyz"));
}

static void copies(void) {
    // The terminator counts in cchMax: Learn's words read otherwise, and this
    // is known only from Wine's behaviour.
    WCHAR wb[12] = L"forty";
    char ab[9] = "fifth";
    check("ncat", StrNCatW(wb, L"-eight!", 7) == wb && same_w(wb, L"forty-eight"));
    check("ncat-room", StrNCatA(ab, "eenth", sizeof ab - 5) == ab && same_a(ab, "fiftheen"));
    check("ncat-one", StrNCatA(ab, "x", 1) == ab && same_a(ab, "fiftheen") && StrNCatW(wb, L"x", 0) == wb && same_w(wb, L"forty-eight"));
    WCHAR w[32], *dw;
    char a[32], *da;
    check("cpy", StrCpyW(w, L"seven") == w && same_w(w, L"seven"));
    check("cat", StrCatW(w, L"teen") == w && same_w(w, L"seventeen"));
    check("cpyn", StrCpyNW(w, L"forty-two", 6) == w && same_w(w, L"forty"));
    wcscpy(w, L"one");
    strcpy(a, "one");
    check("catbuff", StrCatBuffW(w, L", two", 7) == w && same_w(w, L"one, t") && StrCatBuffA(a, ", two", 32) == a
        && same_a(a, "one, two"));
    dw = StrDupW(L"copy me");
    da = StrDupA("");
    check("dup", same_w(dw, L"copy me") && same_a(da, ""));
    check("dup-free", LocalFree(dw) == NULL && LocalFree(da) == NULL);
    wcscpy(w, L"--=[ title ]=--");
    strcpy(a, "  padded");
    check("trim", StrTrimW(w, L"-=[] ") && same_w(w, L"title") && StrTrimA(a, " ") && same_a(a, "padded"));
    check("trim-none", !StrTrimW(w, L"xyz") && same_w(w, L"title"));
    wcscpy(w, L"abc");
    DWORD at = StrCatChainW(w, 32, (DWORD)-1, L"def");
    check("chain", at == 6 && StrCatChainW(w, 32, at, L"gh") == 8 && same_w(w, L"abcdefgh"));
    check("chain-cut", StrCatChainW(w, 10, 8, L"ijk") == 9 && same_w(w, L"abcdefghi"));
}

static void numbers(void) {
    int n = 0;
    LONGLONG big = 0;
    check("int", StrToIntW(L"1234") == 1234 && StrToIntA("-77 left") == -77);
    check("int-text", StrToIntW(L"none") == 0 && StrToIntA("") == 0);
    check("intex", StrToIntExW(L"-512", STIF_DEFAULT, &n) && n == -512);
    check("intex-hex", StrToIntExA("0x1fA", STIF_SUPPORT_HEX, &n) && n == 0x1fa);
    check("intex-no-hex", StrToIntExW(L"0x1f", STIF_DEFAULT, &n) && n == 0);
    check("int64", StrToInt64ExW(L"8589934593", STIF_DEFAULT, &big) && big == 8589934593LL);
    check("int64-hex", StrToInt64ExA("0xABCDEF0123", STIF_SUPPORT_HEX, &big) && big == 0xABCDEF0123LL);
    check("intex-none", !StrToIntExW(L"x9", STIF_SUPPORT_HEX, &n));
    check("space", IsCharSpaceW(L' ') && IsCharSpaceW(L'\t') && !IsCharSpaceW(L'_') && IsCharSpaceA('\n')
        && !IsCharSpaceA('0'));
}

static int sign(int n) {
    return (n > 0) - (n < 0);
}

static void order(void) {
    check("cmp", StrCmpW(L"pear", L"pear") == 0 && sign(StrCmpW(L"apple", L"pear")) == -1
        && sign(StrCmpW(L"plum", L"pear")) == 1);
    check("cmp-i", StrCmpIW(L"Pear", L"pEAR") == 0 && sign(StrCmpIW(L"PLUM", L"pear")) == 1);
    check("cmp-n", StrCmpNW(L"peach", L"pear", 3) == 0 && sign(StrCmpNA("peach", "pear", 4)) == -1);
    check("cmp-ni", StrCmpNIW(L"PEAch", L"pear", 3) == 0 && StrCmpNIA("Peach", "pEAR", 3) == 0
        && sign(StrCmpNIA("Peach", "pEAR", 4)) == -1);
    check("cmp-ic", StrCmpICW(L"Kiwi", L"kIWI") == 0 && sign(StrCmpICA("Kiwi", "KIWJ")) == -1);
    check("intl", StrIsIntlEqualW(TRUE, L"figs", L"figure", 3) && !StrIsIntlEqualW(TRUE, L"figs", L"Figs", 4)
        && StrIsIntlEqualA(FALSE, "figs", "FIGS", 4) && !StrIsIntlEqualA(FALSE, "figs", "FIGT", 4));
    check("intl-worker", IntlStrEqWorkerW(TRUE, L"lime", L"limb", 3) && !IntlStrEqWorkerA(TRUE, "lime", "Lime", 4)
        && IntlStrEqWorkerA(FALSE, "lime", "Lime", 4));
    check("chr-cmp-i", ChrCmpIW(L'z', L'Z') == 0 && ChrCmpIW(L'z', L'y') != 0 && ChrCmpIA('Q', 'q') == 0
        && ChrCmpIA('Q', 'R') != 0);
    // Learn: digits by their numerical value, case ignored.
    static const WCHAR *const files[] = {L"scan2.png", L"Scan3.png", L"scan10.png", L"SCAN21.png", L"scan100.png"};
    int ok = 1;
    for (int i = 0; i < 5; i++)
        for (int j = 0; j < 5; j++) ok &= sign(StrCmpLogicalW(files[i], files[j])) == sign(i - j);
    check("logical", ok);
}

static void formats(void) {
    WCHAR w[64];
    char a[64];
    check("size", same_w(StrFormatByteSizeW(100, w, 64), L"100 bytes") && same_a(StrFormatByteSizeA(100, a, 64), "100 bytes"));
    // The rows of Learn's table.
    check("size-kb", same_w(StrFormatByteSizeW(1340, w, 64), L"1.30 KB") && same_a(StrFormatByteSizeA(23506, a, 64), "22.9 KB"));
    check("size-mb", same_w(StrFormatByteSizeW(2400016, w, 64), L"2.28 MB"));
    check("size-gb", same_a(StrFormatByteSize64A(2400000000LL, a, 64), "2.23 GB"));
    check("size-tb", same_w(StrFormatByteSizeW(5LL << 42, w, 64), L"20.0 TB"));
    check("size-ex", StrFormatByteSizeEx(2147483647, SFBS_FLAGS_ROUND_TO_NEAREST_DISPLAYED_DIGIT, w, 64) == S_OK
        && same_w(w, L"2.00 GB"));
    check("size-ex-cut", StrFormatByteSizeEx(2147483647, SFBS_FLAGS_TRUNCATE_UNDISPLAYED_DECIMAL_DIGITS, w, 64) == S_OK
        && same_w(w, L"1.99 GB"));
    // Known only from Wine's behaviour: 1000 of a unit are the next one's, and
    // a negative size is bytes.
    check("size-next", same_w(StrFormatByteSizeW(1000 << 10, w, 64), L"0.97 MB")
        && same_a(StrFormatByteSize64A(1023LL << 30, a, 64), "0.99 TB"));
    check("size-last", same_w(StrFormatByteSizeW(999 << 10, w, 64), L"999 KB") && same_w(StrFormatByteSizeW(1023, w, 64), L"1023 bytes"));
    check("size-negative", same_w(StrFormatByteSizeW(-70000, w, 64), L"-70000 bytes")
        && same_a(StrFormatByteSize64A(-1, a, 64), "-1 bytes"));
    check("kb-negative", same_w(StrFormatKBSizeW(-1, w, 64), L"0 KB"));
    check("kb", same_w(StrFormatKBSizeW(2048, w, 64), L"2 KB") && same_a(StrFormatKBSizeA(3000000, a, 64), "2,930 KB"));
    // Learn's example prints the space before the number.
    check("time", StrFromTimeIntervalW(w, 64, 34000, 2) == 7 && same_w(w, L" 34 sec"));
    check("time-digits", StrFromTimeIntervalW(w, 64, 74000, 2) == 13 && same_w(w, L" 1 min 10 sec")
        && StrFromTimeIntervalW(w, 64, 74000, 1) == 6 && same_w(w, L" 1 min"));
}

static int WINAPIV list_w(WCHAR *out, int cch, const WCHAR *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = wvnsprintfW(out, cch, fmt, args);
    va_end(args);
    return n;
}

static int WINAPIV list_a(char *out, int cch, const char *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = wvnsprintfA(out, cch, fmt, args);
    va_end(args);
    return n;
}

static void printing(void) {
    WCHAR w[64];
    char a[64];
    check("print", wnsprintfW(w, 64, L"%d items in %s", 12, L"box") == 15 && same_w(w, L"12 items in box"));
    check("print-a", wnsprintfA(a, 64, "%u%% of %s", 40u, "it") == 9 && same_a(a, "40% of it"));
    check("print-left", wnsprintfW(w, 64, L"[%-6d]", 25) == 8 && same_w(w, L"[25    ]"));
    check("print-hex", list_w(w, 64, L"%x %X %lu", 0xbeef, 0xcafe, 7ul) == 11 && same_w(w, L"beef CAFE 7"));
    check("print-other-width", list_a(a, 64, "%S+%hs+%c", L"wide", "narrow", 'c') == 13 && same_a(a, "wide+narrow+c"));
    check("print-64", wnsprintfW(w, 64, L"%I64d|%I64u", -5000000000LL, 5000000000ULL) == 22
        && same_w(w, L"-5000000000|5000000000"));
    check("print-cut", wnsprintfW(w, 6, L"%s", L"overlong") == -1 && same_w(w, L"overl"));
    check("print-cut-a", list_a(a, 4, "%d", 12345) == -1 && same_a(a, "123"));
}

static void results(void) {
    STRRET r;
    WCHAR w[32], *dw = NULL;
    char a[32], *da = NULL;
    // An item whose third byte on is a string.
    static char item[] = "\x0c\x00offset\0\0\0\0";
    LPCITEMIDLIST pidl = (LPCITEMIDLIST)item;
    memset(&r, 0, sizeof r);
    r.uType = STRRET_CSTR;
    strcpy(r.cStr, "in place");
    check("ret-cstr", StrRetToBufW(&r, NULL, w, 32) == S_OK && same_w(w, L"in place"));
    check("ret-cstr-a", StrRetToBufA(&r, NULL, a, 32) == S_OK && same_a(a, "in place"));
    r.uType = STRRET_OFFSET;
    r.uOffset = 2;
    check("ret-offset", StrRetToBufW(&r, pidl, w, 32) == S_OK && same_w(w, L"offset"));
    check("ret-str-a", StrRetToStrA(&r, pidl, &da) == S_OK && same_a(da, "offset"));
    r.uType = STRRET_WSTR;
    r.pOleStr = CoTaskMemAlloc(12);
    wcscpy(r.pOleStr, L"owned");
    check("ret-wstr", StrRetToStrW(&r, NULL, &dw) == S_OK && same_w(dw, L"owned"));
    CoTaskMemFree(da);
    CoTaskMemFree(dw);
    BSTR b = NULL;
    r.uType = STRRET_CSTR;
    strcpy(r.cStr, "bstr");
    check("ret-bstr", StrRetToBSTR(&r, NULL, &b) == S_OK && same_w(b, L"bstr") && ((UINT *)b)[-1] == 8);
    SysFreeString(b);
}

int main(void) {
    searches();
    copies();
    numbers();
    order();
    formats();
    printing();
    results();
    return fails != 0;
}
