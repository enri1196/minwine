// level: crt
//
// M11, D1171: the ANSI number, currency, location and calendar functions
// for English (United States), compared with the oracle: texts, sizes and
// errors. EnumDateFormatsExA is not here: Wine passes its callback the wide
// text, where Learn has LPSTR (m11_b_p06_formats checks it).
#include "m11_b_p06.h"

static char out[128];

/// The answer of a call that fills `out`: its result, its error or its text.
static void show(const char *what, int n) {
    if (n)
        printf("%s: %d [%s]\n", what, n, out);
    else
        printf("%s: 0 error %lu\n", what, GetLastError());
    memset(out, 0, sizeof out);
    SetLastError(0xdead);
}

static BOOL CALLBACK first(LPSTR text) {
    printf("enumerated: %s\n", text);
    return FALSE;
}

int main(void) {
    FN(int, GetNumberFormatA, LCID, DWORD, LPCSTR, const NUMBERFMTA *, LPSTR, int);
    FN(int, GetCurrencyFormatA, LCID, DWORD, LPCSTR, const CURRENCYFMTA *, LPSTR, int);
    FN(int, GetGeoInfoA, GEOID, GEOTYPE, LPSTR, int, LANGID);
    FN(int, GetCalendarInfoA, LCID, CALID, CALTYPE, LPSTR, int, LPDWORD);
    FN(int, GetCalendarInfoW, LCID, CALID, CALTYPE, LPWSTR, int, LPDWORD);
    FN(BOOL, EnumCalendarInfoA, CALINFO_ENUMPROCA, LCID, CALID, CALTYPE);
    FN(BOOL, EnumDateFormatsA, DATEFMT_ENUMPROCA, LCID, DWORD);
    FN(BOOL, EnumTimeFormatsA, TIMEFMT_ENUMPROCA, LCID, DWORD);
    const LCID us = 0x409;

    show("number", GetNumberFormatA(us, 0, "8765432.109", NULL, out, 128));
    show("number-size", GetNumberFormatA(us, 0, "8765432.109", NULL, NULL, 0));
    show("number-negative", GetNumberFormatA(us, 0, "-0.5", NULL, out, 128));
    NUMBERFMTA number = {3, 0, 3, (char *)",", (char *)"'", 2};
    show("number-own", GetNumberFormatA(us, 0, "-98765.4321", &number, out, 128));
    show("number-small", GetNumberFormatA(us, 0, "8765432.109", NULL, out, 5));
    show("number-text", GetNumberFormatA(us, 0, "8x", NULL, out, 128));
    show("number-buffer", GetNumberFormatA(us, 0, "8", NULL, NULL, 9));

    show("currency", GetCurrencyFormatA(us, 0, "4321.987", NULL, out, 128));
    show("currency-negative", GetCurrencyFormatA(us, 0, "-4321.987", NULL, out, 128));
    // 0x80 is the euro sign in code page 1252.
    CURRENCYFMTA currency = {2, 1, 3, (char *)",", (char *)".", 8, 3, (char *)"\x80"};
    int n = GetCurrencyFormatA(us, 0, "4321.987", &currency, out, 128);
    printf("currency-own: %d euro %s\n", n, n && (unsigned char)out[n - 2] == 0x80 ? "yes" : "no");
    show("currency-small", GetCurrencyFormatA(us, 0, "4321.987", NULL, out, 3));

    show("geo-iso2", GetGeoInfoA(94, GEO_ISO2, out, 128, 0));
    show("geo-name", GetGeoInfoA(244, GEO_FRIENDLYNAME, out, 128, 0));
    show("geo-size", GetGeoInfoA(122, GEO_ISO3, NULL, 0, 0));
    show("geo-small", GetGeoInfoA(122, GEO_ISO3, out, 2, 0));

    show("calendar-day", GetCalendarInfoA(us, 1, CAL_SDAYNAME4, out, 128, NULL));
    show("calendar-month", GetCalendarInfoA(us, 1, CAL_SABBREVMONTHNAME9, out, 128, NULL));
    show("calendar-size", GetCalendarInfoA(us, 1, CAL_SMONTHNAME9, NULL, 0, NULL));
    show("calendar-small", GetCalendarInfoA(us, 1, CAL_SMONTHNAME9, out, 3, NULL));
    DWORD value = 0;
    n = GetCalendarInfoW(us, 1, CAL_ICALINTVALUE | CAL_RETURN_NUMBER, NULL, 0, &value);
    printf("calendar-number: %d %lu\n", n, value);
    printf("calendars: %d\n", EnumCalendarInfoA(first, us, 1, CAL_SDAYNAME6));
    printf("dates: %d\n", EnumDateFormatsA(first, us, DATE_SHORTDATE));
    printf("times: %d\n", EnumTimeFormatsA(first, us, 0));
    return 0;
}
