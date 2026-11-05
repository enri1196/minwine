// level: crt
//
// M8b Task 21 (D185, D49): CompareStringW comparisons where the oracle Wine
// and minwine differ. Self-checking; exits 1 on a failure.
// Learn (Windows behaviour Wine does not share):
// - CompareStringEx: NORM_IGNORECASE "ignores any tertiary distinction",
//   wide and narrow forms included, so FULLWIDTH LATIN CAPITAL LETTER B
//   equals "b" (Wine: greater).
// D185 choices from the root DUCET, unverified on Windows (Wine differs;
// the Windows probe decides):
// D187 corrects the string-sort punctuation order to native apostrophe
// before hyphen. The remaining four choices were not in the native probe:
// - a Thai prevowel contraction: SARA E + KO KAI equals KO KAI + SARA E
//   (Wine: less);
// - a Hangul syllable equals its conjoining jamo (canonical decomposition;
//   Wine: greater);
// - hiragana sorts before katakana, and the half-width katakana after the
//   full-width one (DUCET tertiary weights; Wine: the reverse).
#include <stdio.h>
#include <windows.h>

static int failed;

static void check(const char *what, int got, int want) {
    printf("%s: %s\n", what, got == want ? "ok" : "FAILED");
    if (got != want) printf("  got %d, want %d\n", got, want);
    failed |= got != want;
}

static int cmp(DWORD flags, const WCHAR *a, const WCHAR *b) {
    return CompareStringW(0x409, flags, a, -1, b, -1);
}

int main(void) {
    check("Learn: NORM_IGNORECASE ignores width", cmp(NORM_IGNORECASE, L"\xff22", L"b"), CSTR_EQUAL);
    check("Windows: string sort apostrophe before hyphen", cmp(SORT_STRINGSORT, L"a-", L"a'"), CSTR_GREATER_THAN);
    check("DUCET: Thai prevowel contraction", cmp(0, L"\x0e40\x0e01", L"\x0e01\x0e40"), CSTR_EQUAL);
    check("DUCET: Hangul syllable equals its jamo", cmp(0, L"\xac00", L"\x1100\x1161"), CSTR_EQUAL);
    check("DUCET: hiragana before katakana", cmp(0, L"\x3042", L"\x30a2"), CSTR_LESS_THAN);
    check("DUCET: half-width katakana after full-width", cmp(0, L"\xff75", L"\x30aa"), CSTR_GREATER_THAN);
    return failed;
}
