// level: crt
//
// M8b Task 21 phase 4 (D183): the corpus-required kernel32 locale basics
// GetLocaleInfoA, GetLocaleInfoW, GetLocaleInfoEx, GetDateFormatW,
// GetTimeFormatW and CompareStringW for English (United States), D107's
// only locale. Learn's contracts (GetLocaleInfoEx, GetDateFormatEx,
// GetTimeFormatEx, the format picture pages, CompareStringEx and "Handling
// Sorting in Your Applications"); errors through GetLastError. Behaviour
// the oracle does not share, and the subset's own limits, are in
// k32_nls_basics21_windows (D49).
#include <stdio.h>
#include <windows.h>

static void wide(const WCHAR *s) {
    for (; *s; s++) printf(*s < 128 ? "%c" : "\\u%04x", *s);
}

static void info(LCTYPE t) {
    WCHAR b[128];
    SetLastError(0);
    int r = GetLocaleInfoW(0x409, t, b, 128);
    printf("info %04lx: %d [", (unsigned long)t, r);
    if (r) wide(b);
    printf("] error %lu\n", r ? 0ul : GetLastError());
}

static void date(const char *what, DWORD flags, const SYSTEMTIME *st, const WCHAR *fmt) {
    WCHAR b[128];
    SetLastError(0);
    int r = GetDateFormatW(0x409, flags, st, fmt, b, 128);
    printf("date %s: %d [", what, r);
    if (r) wide(b);
    printf("] error %lu\n", r ? 0ul : GetLastError());
}

static void time_(const char *what, DWORD flags, const SYSTEMTIME *st, const WCHAR *fmt) {
    WCHAR b[128];
    SetLastError(0);
    int r = GetTimeFormatW(0x409, flags, st, fmt, b, 128);
    printf("time %s: %d [", what, r);
    if (r) wide(b);
    printf("] error %lu\n", r ? 0ul : GetLastError());
}

static void cmp(const char *what, LCID lcid, DWORD flags, const WCHAR *a, int na, const WCHAR *b, int nb) {
    SetLastError(0);
    int r = CompareStringW(lcid, flags, a, na, b, nb);
    printf("compare %s: %d error %lu\n", what, r, r ? 0ul : GetLastError());
}

int main(void) {
    // Every retained LCTYPE.
    static const LCTYPE types[] = {
        0x01,   0x02,   0x03,   0x04,   0x05,   0x06,   0x07,   0x08,   0x09,   0x0a,   0x0b,   0x0c,   0x0d,
        0x0e,   0x0f,   0x10,   0x11,   0x12,   0x13,   0x14,   0x15,   0x16,   0x17,   0x18,   0x19,   0x1a,
        0x1b,   0x1c,   0x1d,   0x1e,   0x1f,   0x20,   0x21,   0x22,   0x23,   0x24,   0x25,   0x26,   0x27,
        0x28,   0x29,   0x2a,   0x2b,   0x2c,   0x2d,   0x2e,   0x2f,   0x30,   0x31,   0x32,   0x33,   0x34,
        0x35,   0x36,   0x37,   0x38,   0x39,   0x3a,   0x3b,   0x3c,   0x3d,   0x3e,   0x3f,   0x40,   0x41,
        0x42,   0x43,   0x44,   0x45,   0x46,   0x47,   0x48,   0x49,   0x4a,   0x4b,   0x4c,   0x4d,   0x4e,
        0x4f,   0x50,   0x51,   0x52,   0x53,   0x54,   0x55,   0x56,   0x57,   0x59,   0x5a,   0x5c,   0x67,
        0x68,   0x6d,   0x79,   0x1001, 0x1002, 0x1003, 0x1004, 0x1005, 0x1006, 0x1007, 0x1008, 0x1009, 0x100a,
        0x100c, 0x100d, 0x100e, 0x100f, 0x1010, 0x1011,
    };
    for (unsigned i = 0; i < sizeof types / sizeof *types; i++) info(types[i]);
    info(LOCALE_SNAME | LOCALE_NOUSEROVERRIDE);
    info(LOCALE_SMONTHNAME2 | LOCALE_RETURN_GENITIVE_NAMES);

    // LOCALE_RETURN_NUMBER: a DWORD, 2 wide characters or 4 bytes.
    DWORD n = 0;
    int r = GetLocaleInfoW(0x409, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, (WCHAR *)&n, 2);
    printf("number ACP: %d %lu\n", r, n);
    r = GetLocaleInfoW(0x409, LOCALE_ILANGUAGE | LOCALE_RETURN_NUMBER, (WCHAR *)&n, 2);
    printf("number language: %d %lx\n", r, n);
    r = GetLocaleInfoW(0x409, LOCALE_IFIRSTDAYOFWEEK | LOCALE_RETURN_NUMBER, (WCHAR *)&n, 2);
    printf("number first day: %d %lu\n", r, n);
    printf("number size: %d\n", GetLocaleInfoW(0x409, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, NULL, 0));
    SetLastError(0);
    r = GetLocaleInfoW(0x409, LOCALE_SDECIMAL | LOCALE_RETURN_NUMBER, (WCHAR *)&n, 2);
    printf("number of a string field: %d error %lu\n", r, GetLastError());
    SetLastError(0);
    r = GetLocaleInfoW(0x409, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, (WCHAR *)&n, 1);
    printf("number buffer too small: %d error %lu\n", r, GetLastError());

    // Sizes and arguments.
    WCHAR b[64];
    printf("size of SNAME: %d\n", GetLocaleInfoW(0x409, LOCALE_SNAME, NULL, 0));
    SetLastError(0);
    r = GetLocaleInfoW(0x409, LOCALE_SNAME, b, 3);
    printf("buffer too small: %d error %lu\n", r, GetLastError());
    SetLastError(0);
    r = GetLocaleInfoW(0x409, LOCALE_SNAME, NULL, 5);
    printf("NULL buffer with a size: %d error %lu\n", r, GetLastError());
    SetLastError(0);
    r = GetLocaleInfoW(0x409, LOCALE_SNAME, b, -1);
    printf("negative size: %d error %lu\n", r, GetLastError());
    SetLastError(0);
    r = GetLocaleInfoW(0x409, 0xffff, b, 64);
    printf("not an LCTYPE: %d error %lu\n", r, GetLastError());
    SetLastError(0);
    r = GetLocaleInfoW(0x409, 0, b, 64);
    printf("LCTYPE 0: %d error %lu\n", r, GetLastError());
    SetLastError(0);
    r = GetLocaleInfoW(0x12345, LOCALE_SNAME, b, 64);
    printf("bogus LCID: %d error %lu\n", r, GetLastError());
    static const LCID defaults[] = {0, LOCALE_USER_DEFAULT, LOCALE_SYSTEM_DEFAULT};
    for (unsigned i = 0; i < 3; i++) {
        r = GetLocaleInfoW(defaults[i], LOCALE_SNAME, b, 64);
        printf("LCID %04lx: %d [", (unsigned long)defaults[i], r);
        wide(b);
        printf("]\n");
    }

    // The ANSI form counts bytes.
    char a[64];
    r = GetLocaleInfoA(0x409, LOCALE_SISO639LANGNAME, a, 64);
    printf("A ISO 639: %d [%s]\n", r, a);
    r = GetLocaleInfoA(0x409, LOCALE_SISO3166CTRYNAME, a, 64);
    printf("A ISO 3166: %d [%s]\n", r, a);
    r = GetLocaleInfoA(0x409, LOCALE_SLONGDATE, a, 64);
    printf("A long date: %d [%s]\n", r, a);
    printf("A size: %d\n", GetLocaleInfoA(0x409, LOCALE_SNAME, NULL, 0));
    n = 0;
    r = GetLocaleInfoA(0x409, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, (char *)&n, 4);
    printf("A number: %d %lu\n", r, n);
    SetLastError(0);
    r = GetLocaleInfoA(0x409, LOCALE_SNAME, a, 2);
    printf("A too small: %d error %lu\n", r, GetLastError());

    // The Ex form by name.
    static const WCHAR *names[] = {NULL, L"en-US", L"en-us", L"EN-US", L"!x-sys-default-locale"};
    for (unsigned i = 0; i < 5; i++) {
        r = GetLocaleInfoEx(names[i], LOCALE_SENGLISHLANGUAGENAME, b, 64);
        printf("Ex name %u: %d [", i, r);
        wide(b);
        printf("]\n");
    }
    r = GetLocaleInfoEx(L"en-US", LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, (WCHAR *)&n, 2);
    printf("Ex number: %d %lu\n", r, n);
    SetLastError(0);
    r = GetLocaleInfoEx(L"xx-YY", LOCALE_SNAME, b, 64);
    printf("Ex unknown name: %d error %lu\n", r, GetLastError());

    // GetDateFormatW: 2024-02-29 is a Thursday.
    SYSTEMTIME st = {2024, 2, 0, 29, 13, 5, 9, 7};
    date("short", 0, &st, NULL);
    date("DATE_SHORTDATE", DATE_SHORTDATE, &st, NULL);
    date("long", DATE_LONGDATE, &st, NULL);
    date("year and month", DATE_YEARMONTH, &st, NULL);
    date("no user override", LOCALE_NOUSEROVERRIDE, &st, NULL);
    date("alternate calendar (none in en-US)", DATE_USE_ALT_CALENDAR, &st, NULL);
    date("pictures", 0, &st, L"d dd ddd dddd ddddd M MM MMM MMMM MMMMM y yy yyy yyyy yyyyy");
    date("Learn's example", 0, &st, L"ddd',' MMM dd yy");
    date("quotes", 0, &st, L"'day' d 'it''s' '' x''y MMMM ''''yy");
    date("other letters", 0, &st, L"h:m:s t abc");
    SYSTEMTIME other = st;
    other.wDayOfWeek = 6;
    date("wrong day of week is corrected", 0, &other, L"dddd");
    other = st, other.wHour = 99, other.wMilliseconds = 5000;
    date("time members ignored", 0, &other, NULL);
    other = st, other.wYear = 1601, other.wMonth = 1, other.wDay = 1;
    date("earliest date", 0, &other, L"dddd yyyy");
    other = st, other.wMonth = 13;
    date("month 13", 0, &other, NULL);
    other = st, other.wDay = 0;
    date("day 0", 0, &other, NULL);
    other = st, other.wYear = 1600;
    date("year 1600", 0, &other, NULL);
    date("a flag with a picture", DATE_LONGDATE, &st, L"d");
    date("two format flags", DATE_LONGDATE | DATE_SHORTDATE, &st, NULL);
    date("LOCALE_NOUSEROVERRIDE with a picture", LOCALE_NOUSEROVERRIDE, &st, L"d");
    printf("date size: %d\n", GetDateFormatW(0x409, 0, &st, NULL, NULL, 0));
    SetLastError(0);
    r = GetDateFormatW(0x409, 0, &st, NULL, b, 4);
    printf("date buffer too small: %d error %lu\n", r, GetLastError());
    SetLastError(0);
    r = GetDateFormatW(0x409, 0, &st, NULL, NULL, 5);
    printf("date NULL buffer with a size: %d error %lu\n", r, GetLastError());
    SetLastError(0);
    r = GetDateFormatW(0x409, 0, &st, NULL, b, -1);
    printf("date negative size: %d error %lu\n", r, GetLastError());
    r = GetDateFormatW(0x409, 0, NULL, L"yyyy", b, 64);
    printf("date of today: %d plausible %s\n", r, r == 5 && b[0] == '2' ? "yes" : "no");

    // GetTimeFormatW.
    time_("default", 0, &st, NULL);
    // D188: native artifact806 disagrees with Wine. Checked by task21_native_windows.
    SYSTEMTIME m = {2024, 1, 1, 1, 0, 0, 0, 0};
    time_("midnight", 0, &m, NULL);
    m.wHour = 12;
    time_("noon", 0, &m, NULL);
    m.wHour = 23, m.wMinute = 59, m.wSecond = 59, m.wMilliseconds = 999;
    time_("last second", 0, &m, NULL);
    time_("TIME_NOSECONDS", TIME_NOSECONDS, &st, NULL);
    time_("TIME_NOMINUTESORSECONDS", TIME_NOMINUTESORSECONDS, &st, NULL);
    time_("TIME_NOTIMEMARKER", TIME_NOTIMEMARKER, &st, NULL);
    time_("TIME_FORCE24HOURFORMAT", TIME_FORCE24HOURFORMAT, &st, NULL);
    time_("24 hours without marker", TIME_FORCE24HOURFORMAT | TIME_NOTIMEMARKER, &st, NULL);
    // D188: native artifact815 disagrees with Wine; D49 replay pins it.
    time_("Learn's example", 0, &m, L"hh':'mm':'ss tt");
    time_("quoted", 0, &st, L"'at' h 'o''clock'");
    other = st, other.wMonth = 13, other.wYear = 1;
    time_("date members ignored", 0, &other, NULL);
    other = st, other.wHour = 24;
    time_("hour 24", 0, &other, NULL);
    other = st, other.wMinute = 60;
    time_("minute 60", 0, &other, NULL);
    other = st, other.wMilliseconds = 1000;
    time_("milliseconds 1000", 0, &other, NULL);
    time_("LOCALE_NOUSEROVERRIDE with a picture", LOCALE_NOUSEROVERRIDE, &st, L"h");
    printf("time size: %d\n", GetTimeFormatW(0x409, 0, &st, NULL, NULL, 0));
    SetLastError(0);
    r = GetTimeFormatW(0x409, 0, &st, NULL, b, 4);
    printf("time buffer too small: %d error %lu\n", r, GetLastError());
    r = GetTimeFormatW(0x409, 0, NULL, L"HH", b, 64);
    printf("time now: %d plausible %s\n", r, r == 3 && b[0] >= '0' && b[0] <= '2' ? "yes" : "no");

    // CompareStringW: word sort, string sort and flags.
    cmp("equal", 0x409, 0, L"abc", -1, L"abc", -1);
    cmp("less", 0x409, 0, L"abc", -1, L"abd", -1);
    cmp("prefix", 0x409, 0, L"ab", -1, L"abc", -1);
    cmp("a A", 0x409, 0, L"a", -1, L"A", -1);
    cmp("A b", 0x409, 0, L"A", -1, L"b", -1);
    cmp("Ab ab", 0x409, 0, L"Ab", -1, L"ab", -1);
    cmp("aB Ab", 0x409, 0, L"aB", -1, L"Ab", -1);
    cmp("Ab ac", 0x409, 0, L"Ab", -1, L"ac", -1);
    cmp("NORM_IGNORECASE", 0x409, NORM_IGNORECASE, L"ABC", -1, L"abc", -1);
    cmp("LINGUISTIC_IGNORECASE", 0x409, LINGUISTIC_IGNORECASE, L"ABC", -1, L"abc", -1);
    cmp("digits before letters", 0x409, 0, L"9", -1, L"a", -1);
    cmp("10 9", 0x409, 0, L"10", -1, L"9", -1);
    cmp("SORT_DIGITSASNUMBERS 2 10", 0x409, SORT_DIGITSASNUMBERS, L"2", -1, L"10", -1);
    static const WCHAR *word[] = {L"billet", L"bills", L"bill's", L"cannot", L"cant", L"can't", L"con", L"coop", L"co-op"};
    static const WCHAR *str[] = {L"bill's", L"billet", L"bills", L"can't", L"cannot", L"cant", L"co-op", L"con", L"coop"};
    for (int i = 0; i < 9; i += 3) {
        cmp("word sort 1", 0x409, 0, word[i], -1, word[i + 1], -1);
        cmp("word sort 2", 0x409, 0, word[i + 1], -1, word[i + 2], -1);
        cmp("string sort 1", 0x409, SORT_STRINGSORT, str[i], -1, str[i + 1], -1);
        cmp("string sort 2", 0x409, SORT_STRINGSORT, str[i + 1], -1, str[i + 2], -1);
    }
    cmp("NORM_IGNORESYMBOLS", 0x409, NORM_IGNORESYMBOLS, L"co-op", -1, L"coop", -1);
    cmp("hyphen positions", 0x409, 0, L"a-bc", -1, L"ab-c", -1);
    cmp("hyphen count", 0x409, 0, L"a-b", -1, L"a--b", -1);
    cmp("apostrophe hyphen", 0x409, 0, L"a'", -1, L"a-", -1);
    cmp("empty", 0x409, 0, L"", -1, L"", -1);
    cmp("empty hyphen", 0x409, 0, L"", -1, L"-", -1);
    cmp("counted", 0x409, 0, L"abcX", 3, L"abcY", 3);
    cmp("ignorable flags", 0x409, NORM_IGNORENONSPACE | NORM_IGNOREKANATYPE | NORM_IGNOREWIDTH | NORM_LINGUISTIC_CASING,
        L"Ab", -1, L"ab", -1);
    cmp("LOCALE_USE_CP_ACP", 0x409, LOCALE_USE_CP_ACP, L"a", -1, L"a", -1);
    cmp("LCID 0", 0, 0, L"a", -1, L"b", -1);
    cmp("invariant", LOCALE_INVARIANT, 0, L"a", -1, L"B", -1);
    cmp("NULL", 0x409, 0, NULL, -1, L"a", -1);
    cmp("unknown flag", 0x409, 0x100, L"a", -1, L"a", -1);
    return 0;
}
