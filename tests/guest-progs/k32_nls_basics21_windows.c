// level: crt
//
// M8b Task 21 phase 4 (D183, D49): locale-basics behaviour the oracle Wine
// does not share, and the limits of D183's subset. Self-checking; exits 1
// on a failure.
// Learn (Windows behaviour Wine does not share):
// - GetDateFormatEx: a day outside its month fails with
//   ERROR_INVALID_PARAMETER (Wine formats February 29, 2023 as March 1);
// - GetTimeFormatEx: TIME_NOTIMEMARKER removes the separators preceding
//   and following the marker (Wine keeps the one that follows);
// - flags outside the documented ones are ERROR_INVALID_FLAGS (Wine
//   ignores them).
// The invariant locale's data and the marks of reading direction are those of
// native run B35 (docs/m11-evidence/typed/B35, D1448).
// D183 subset choices (not Windows observations): other locales and
// LOCALE_FONTSIGNATURE fail visibly. CompareStringW orders every character since D185
// (k32_collation21, k32_collation21_windows).
#include <stdio.h>
#include <windows.h>

#ifndef DATE_MONTHDAY
#define DATE_MONTHDAY 0x80 // Learn's GetDateFormatEx (Windows 10)
#endif

static int failed;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    failed |= !ok;
}

static int fails_with(int r, DWORD error) {
    return r == 0 && GetLastError() == error;
}

int main(void) {
    WCHAR b[64];
    SYSTEMTIME st = {2023, 2, 0, 29, 13, 5, 9, 0};
    SetLastError(0);
    check("February 29, 2023: ERROR_INVALID_PARAMETER",
          fails_with(GetDateFormatW(0x409, 0, &st, NULL, b, 64), ERROR_INVALID_PARAMETER));
    st.wYear = 2024;
    int r = GetTimeFormatW(0x409, TIME_NOTIMEMARKER, &st, L"tt h:mm", b, 64);
    check("TIME_NOTIMEMARKER removes the separator after the marker", r == 5 && lstrcmpW(b, L"1:05") == 0);
    check("unknown date flag: ERROR_INVALID_FLAGS",
          fails_with(GetDateFormatW(0x409, 0x100, &st, NULL, b, 64), ERROR_INVALID_FLAGS));
    check("unknown time flag: ERROR_INVALID_FLAGS",
          fails_with(GetTimeFormatW(0x409, 0x10, &st, NULL, b, 64), ERROR_INVALID_FLAGS));

    check("Windows: the invariant locale's name is empty",
          GetLocaleInfoW(LOCALE_INVARIANT, LOCALE_SNAME, b, 64) == 1 && !*b && GetLocaleInfoEx(L"", LOCALE_SNAME, b, 64) == 1 && !*b);
    check("Windows: the invariant locale's currency",
          GetLocaleInfoW(LOCALE_INVARIANT, LOCALE_SINTLSYMBOL, b, 64) == 4 && !wcscmp(b, L"XDR"));
    check("subset: other locales are not installed",
          fails_with(GetLocaleInfoW(0x407, LOCALE_SNAME, b, 64), ERROR_INVALID_PARAMETER));
    check("subset: other locale names", fails_with(GetLocaleInfoEx(L"de-DE", LOCALE_SNAME, b, 64), ERROR_INVALID_PARAMETER));
    check("subset: unretained LCTYPE (LOCALE_FONTSIGNATURE)",
          fails_with(GetLocaleInfoW(0x409, LOCALE_FONTSIGNATURE, b, 64), ERROR_CALL_NOT_IMPLEMENTED));
    check("Windows: genitive flag accepted on day name",
          GetLocaleInfoW(0x409, LOCALE_SDAYNAME1 | LOCALE_RETURN_GENITIVE_NAMES, b, 64) == 7 && lstrcmpW(b, L"Monday") == 0);
    check("Windows: DATE_LTRREADING marks",
          GetDateFormatW(0x409, DATE_LTRREADING, &st, L"d", b, 64) == 4 && !wcscmp(b, L"\x200E" L"29"));
    check("Windows: DATE_MONTHDAY invalid for W", fails_with(GetDateFormatW(0x409, DATE_MONTHDAY, &st, NULL, b, 64), ERROR_INVALID_FLAGS));
    // D838: the invariant pictures of native run 48995863837 (m11_nls_probe).
    check("Windows: invariant dates",
          GetDateFormatW(LOCALE_INVARIANT, 0, &st, NULL, b, 64) == 11 && lstrcmpW(b, L"02/29/2024") == 0);
    check("Windows: invariant times",
          GetTimeFormatW(LOCALE_INVARIANT, 0, &st, NULL, b, 64) == 9 && lstrcmpW(b, L"13:05:09") == 0);
    check("subset: other locales' dates", fails_with(GetDateFormatW(0x407, 0, &st, NULL, b, 64), ERROR_INVALID_PARAMETER));
    check("subset: other locales' order", fails_with(CompareStringW(0x407, 0, L"a", -1, L"a", -1), ERROR_INVALID_PARAMETER));
    return failed;
}
