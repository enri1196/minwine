// level: crt
//
// M9 Task 46 (D435): CompareStringA, which Chocolate Doom's SDL2.dll
// imports: both strings widened through the locale's ANSI code page (1252
// for English-US and the invariant locale), or the process's with
// LOCALE_USE_CP_ACP, then CompareStringW's comparison. Counted strings
// (bytes, embedded NULs kept), NUL-terminated ones, and the errors.
// Plain letters and digits only: the cases where Windows' and Wine's
// sort keys agree.
#include <stdio.h>
#include <windows.h>

static const char *name(int r) {
    switch (r) {
    case CSTR_LESS_THAN:
        return "less";
    case CSTR_EQUAL:
        return "equal";
    case CSTR_GREATER_THAN:
        return "greater";
    }
    return "0";
}

static void cmp(const char *what, LCID lcid, DWORD flags, const char *a, int na, const char *b, int nb) {
    SetLastError(0xdead);
    int r = CompareStringA(lcid, flags, a, na, b, nb);
    printf("%s: %s", what, name(r));
    if (r == 0)
        printf(" error=%lu", GetLastError());
    printf("\n");
}

int main(void) {
    LCID us = MAKELCID(MAKELANGID(LANG_ENGLISH, SUBLANG_ENGLISH_US), SORT_DEFAULT);
    cmp("abc-abc", us, 0, "abc", -1, "abc", -1);
    cmp("abc-abd", us, 0, "abc", -1, "abd", -1);
    cmp("abd-abc", us, 0, "abd", -1, "abc", -1);
    cmp("abc-ABC", us, 0, "abc", -1, "ABC", -1);
    cmp("abc-ABC-ignorecase", us, NORM_IGNORECASE, "abc", -1, "ABC", -1);
    cmp("a-ab", us, 0, "a", -1, "ab", -1);
    cmp("counted-prefix", us, 0, "abcdef", 3, "abcxyz", 3);
    cmp("counted-vs-terminated", us, 0, "abcdef", 3, "abc", -1);
    cmp("empty-empty", us, 0, "", -1, "", 0);
    cmp("empty-a", us, 0, "", -1, "a", -1);
    cmp("digits", us, 0, "10", -1, "9", -1);
    cmp("user-default", LOCALE_USER_DEFAULT, 0, "b", -1, "a", -1);
    cmp("system-default", LOCALE_SYSTEM_DEFAULT, NORM_IGNORECASE, "Zed", -1, "zed", -1);
    cmp("invariant-ignorecase", LOCALE_INVARIANT, NORM_IGNORECASE, "Mixed", -1, "mixed", -1);
    cmp("use-cp-acp", us, LOCALE_USE_CP_ACP, "abc", -1, "abd", -1);
    cmp("e-acute-vs-e", us, 0, "\xe9", -1, "e", -1);
    cmp("e-acute-vs-f", us, 0, "\xe9", -1, "f", -1);
    cmp("e-acute-ignorecase-upper", us, NORM_IGNORECASE, "\xe9", -1, "\xc9", -1);
    cmp("null-first", us, 0, NULL, -1, "a", -1);
    cmp("null-second", us, 0, "a", -1, NULL, -1);
    return 0;
}
