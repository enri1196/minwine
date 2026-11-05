// level: crt
//
// M8b Task 21 (D185): CompareStringW's linguistic order beyond ASCII, for
// English (United States): punctuation and symbols, case (tertiary),
// diacritics (secondary), other scripts, ignorable code points and the
// CompareStringEx flags. Learn's CompareStringEx, CompareString and
// "Handling Sorting in Your Applications" give the contract; the order of
// individual characters comes from the root DUCET (unverified on Windows).
// Comparisons where the oracle and minwine's DUCET order differ are in
// k32_collation21_windows (oracle = no).
#include <stdio.h>
#include <windows.h>

static void cmp(const char *what, DWORD flags, const WCHAR *a, int na, const WCHAR *b, int nb) {
    SetLastError(0);
    int r = CompareStringW(0x409, flags, a, na, b, nb);
    printf("compare %s: %d error %lu\n", what, r, r ? 0ul : GetLastError());
}

int main(void) {
    // Punctuation and symbols sort before digits and letters (Learn).
    cmp("space bang", 0, L" ", -1, L"!", -1);
    cmp("bang digit", 0, L"!", -1, L"0", -1);
    cmp("plus digit", 0, L"+", -1, L"0", -1);
    cmp("dollar digit", 0, L"$", -1, L"0", -1);
    cmp("a b, ab", 0, L"a b", -1, L"ab", -1);
    cmp("a.b, ab", 0, L"a.b", -1, L"ab", -1);
    cmp("digit letter", 0, L"9", -1, L"a", -1);

    // Case is a tertiary difference.
    cmp("ab aB", 0, L"ab", -1, L"aB", -1);
    cmp("aB Ab", 0, L"aB", -1, L"Ab", -1);
    cmp("Ab ac", 0, L"Ab", -1, L"ac", -1);

    // Diacritics are secondary differences.
    cmp("e e-acute", 0, L"e", -1, L"\x00e9", -1);
    cmp("e-acute e-grave", 0, L"\x00e9", -1, L"\x00e8", -1);
    cmp("e-acute f", 0, L"\x00e9", -1, L"f", -1);
    cmp("precomposed decomposed", 0, L"\x00e9", -1, L"e\x0301", -1);
    cmp("u-diaeresis decomposed", 0, L"\x00fc", -1, L"u\x0308", -1);
    cmp("a-ring decomposed", 0, L"\x00e5", -1, L"a\x030a", -1);
    cmp("cab Cab", 0, L"cab", -1, L"Cab", -1);
    cmp("Cab cab-acute", 0, L"Cab", -1, L"c\x00e1" L"b", -1);
    cmp("cab-acute dab", 0, L"c\x00e1" L"b", -1, L"dab", -1);
    cmp("Ea e-acute-a", 0, L"Ea", -1, L"\x00e9" L"a", -1);
    cmp("NORM_IGNORENONSPACE", NORM_IGNORENONSPACE, L"\x00e9", -1, L"e", -1);
    cmp("LINGUISTIC_IGNOREDIACRITIC", LINGUISTIC_IGNOREDIACRITIC, L"\x00e9", -1, L"e", -1);
    cmp("NORM_IGNORENONSPACE E-acute e", NORM_IGNORENONSPACE, L"\x00c9", -1, L"e", -1);
    cmp("NORM_IGNORENONSPACE|NORM_IGNORECASE", NORM_IGNORENONSPACE | NORM_IGNORECASE, L"\x00c9", -1, L"e", -1);

    // Other scripts.
    cmp("z alpha", 0, L"z", -1, L"\x03b1", -1);
    cmp("alpha beta", 0, L"\x03b1", -1, L"\x03b2", -1);
    cmp("Alpha alpha", 0, L"\x0391", -1, L"\x03b1", -1);
    cmp("Alpha alpha, NORM_IGNORECASE", NORM_IGNORECASE, L"\x0391", -1, L"\x03b1", -1);
    cmp("alpha cyrillic a", 0, L"\x03b1", -1, L"\x0430", -1);
    cmp("cyrillic a be", 0, L"\x0430", -1, L"\x0431", -1);
    cmp("cyrillic A a", 0, L"\x0410", -1, L"\x0430", -1);
    cmp("cyrillic hebrew", 0, L"\x0431", -1, L"\x05d0", -1);
    cmp("hebrew arabic", 0, L"\x05d0", -1, L"\x0627", -1);
    cmp("arabic thai", 0, L"\x0627", -1, L"\x0e01", -1);
    cmp("thai prevowel order", 0, L"\x0e40\x0e01", -1, L"\x0e02", -1);
    cmp("hangul syllables", 0, L"\xac00", -1, L"\xac01", -1);
    cmp("hangul cjk", 0, L"\xac00", -1, L"\x4e00", -1);
    cmp("cjk", 0, L"\x4e00", -1, L"\x4e01", -1);
    cmp("cjk extension A", 0, L"\x9fa5", -1, L"\x3400", -1);
    cmp("cjk supplementary", 0, L"\x4e00", -1, L"\xd840\xdc00", -1);

    // Kana and width (Learn's examples table).
    cmp("hiragana katakana, NORM_IGNOREKANATYPE", NORM_IGNOREKANATYPE, L"\x3042", -1, L"\x30a2", -1);
    cmp("half-width katakana, NORM_IGNOREWIDTH", NORM_IGNOREWIDTH, L"\xff75", -1, L"\x30aa", -1);
    cmp("full-width B", 0, L"\xff22", -1, L"B", -1);
    cmp("full-width B, NORM_IGNOREWIDTH", NORM_IGNOREWIDTH, L"\xff22", -1, L"B", -1);

    // Code points without weight (Learn: ZWNJ, ZWJ, kashida).
    cmp("embedded NUL", 0, L"a\0b", 3, L"ab", 2);
    cmp("ZWNJ", 0, L"a\x200c" L"b", -1, L"ab", -1);
    cmp("ZWJ", 0, L"a\x200d" L"b", -1, L"ab", -1);
    cmp("kashida", 0, L"a\x0640" L"b", -1, L"ab", -1);

    // Flags.
    cmp("NORM_IGNORESYMBOLS equals", NORM_IGNORESYMBOLS, L"a = b", -1, L"ab", -1);
    cmp("NORM_IGNORESYMBOLS space", NORM_IGNORESYMBOLS, L"a b", -1, L"ab", -1);
    cmp("SORT_DIGITSASNUMBERS a2 a10", SORT_DIGITSASNUMBERS, L"a2", -1, L"a10", -1);
    cmp("SORT_DIGITSASNUMBERS 10 11", SORT_DIGITSASNUMBERS, L"10", -1, L"11", -1);
    cmp("SORT_DIGITSASNUMBERS 9 a", SORT_DIGITSASNUMBERS, L"9", -1, L"a", -1);
    cmp("word sort a-b ab", 0, L"a-b", -1, L"ab", -1);
    cmp("string sort a-b ab", SORT_STRINGSORT, L"a-b", -1, L"ab", -1);
    return 0;
}
