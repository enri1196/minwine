// level: crt
//
// M8b Task 21 (D185, D49): CompareStringW comparisons where the oracle Wine
// and minwine differ. Self-checking; exits 1 on a failure.
// Learn (Windows behaviour Wine does not share):
// - CompareStringEx: NORM_IGNORECASE "ignores any tertiary distinction",
//   wide and narrow forms included, so FULLWIDTH LATIN CAPITAL LETTER B
//   equals "b" (Wine: greater).
// D214 replaces flags=0's DUCET choices with Windows BMP keys. CMP i=7
// observes hiragana > katakana; the WSX keys also give half-width < full-width.
// Thai/Hangul contextual equivalences were never observed on Windows here, and
// LOCALE_USE_CP_ACP is not a valid CompareString flag, so they are not asserted here:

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
    check("Windows run 42263530257 CMP 7: hiragana after katakana", cmp(0, L"\x3042", L"\x30a2"), CSTR_GREATER_THAN);
    check("Windows run 42263530257 WSX: half-width katakana before full-width", cmp(0, L"\xff75", L"\x30aa"), CSTR_LESS_THAN);
    return failed;
}
