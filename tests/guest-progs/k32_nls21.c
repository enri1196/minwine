// level: crt
//
// M8b Task 21 phase 3 (D182): the corpus-required kernel32 NLS functions
// CompareStringOrdinal, GetUserDefaultLCID and IsValidLocale. Results by
// number; errors through GetLastError.
#include <stdio.h>
#include <windows.h>

static void cmp(const char *what, const wchar_t *a, int na, const wchar_t *b, int nb, BOOL ic) {
    SetLastError(0);
    int r = CompareStringOrdinal(a, na, b, nb, ic);
    printf("%s: %d error %lu\n", what, r, r ? 0ul : GetLastError());
}

int main(void) {
    cmp("equal", L"abc", -1, L"abc", -1, FALSE);
    cmp("less", L"abc", -1, L"abd", -1, FALSE);
    cmp("greater", L"b", -1, L"a", -1, FALSE);
    cmp("prefix shorter", L"ab", -1, L"abc", -1, FALSE);
    cmp("case differs", L"ABC", -1, L"abc", -1, FALSE);
    cmp("ignore case", L"ABC", -1, L"abc", -1, TRUE);
    cmp("ignore case Latin-1", L"\x00c9t\x00c9", -1, L"\x00e9t\x00e9", -1, TRUE);
    cmp("counted", L"abcX", 3, L"abcY", 3, FALSE);
    cmp("counted embedded NUL", L"a\0b", 3, L"a\0c", 3, FALSE);
    cmp("code-unit order, not linguistic", L"a", -1, L"B", -1, FALSE);
    cmp("NULL string", NULL, -1, L"a", -1, FALSE);
    cmp("count -2", L"a", -2, L"a", -1, FALSE);
    printf("GetUserDefaultLCID %04lx\n", (unsigned long)GetUserDefaultLCID());
    printf("IsValidLocale 0409 installed %d supported %d\n", IsValidLocale(0x409, LCID_INSTALLED),
           IsValidLocale(0x409, LCID_SUPPORTED));
    return 0;
}
