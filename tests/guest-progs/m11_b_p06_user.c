// level: crt
//
// M11, D1279, D1280, self-checking (D49, oracle = no): what the user changes with
// SetLocaleInfo, SetCalendarInfo and SetUserGeoID, by Learn's pages, and
// what the other functions then answer. It puts every value back at its end.
// "observe" lines are inferred rules for a native run.
#include "m11_b_p06.h"
#include <oleauto.h>

static WCHAR buf[128];

typedef BOOL(WINAPI *Set)(LCID, LCTYPE, LPCWSTR);
static Set set;

static const LCTYPE touched[] = {
    LOCALE_SSHORTDATE, LOCALE_SLONGDATE, LOCALE_STIMEFORMAT, LOCALE_S1159,   LOCALE_S2359,     LOCALE_SDECIMAL,
    LOCALE_STHOUSAND,  LOCALE_SGROUPING, LOCALE_IDIGITS,     LOCALE_ILZERO,  LOCALE_INEGNUMBER, LOCALE_SCURRENCY,
    LOCALE_ICURRENCY,  LOCALE_INEGCURR,  LOCALE_IMEASURE,    LOCALE_SMONDECIMALSEP,
    LOCALE_SMONTHOUSANDSEP, LOCALE_SNEGATIVESIGN, LOCALE_ICALENDARTYPE,
};
enum { TOUCHED = sizeof touched / sizeof *touched };
static WCHAR before[TOUCHED][80];

static int is(LCTYPE type, const WCHAR *want) {
    return TEXT_IS(GetLocaleInfoW(0x409, type, buf, 128), want);
}

static DWORD number(LCTYPE type) {
    DWORD n = 0xdead;
    GetLocaleInfoW(0x409, type | LOCALE_RETURN_NUMBER, (LPWSTR)&n, 2);
    return n;
}

static void dates(void) {
    const SYSTEMTIME st = {2024, 3, 0, 5, 21, 4, 9, 0};
    check("set-short-date", set(0x409, LOCALE_SSHORTDATE, L"dd.MM.yyyy") && is(LOCALE_SSHORTDATE, L"dd.MM.yyyy"));
    check("short-date-format", TEXT_IS(GetDateFormatW(0x409, 0, &st, NULL, buf, 128), L"05.03.2024"));
    check("no-override", TEXT_IS(GetDateFormatW(0x409, LOCALE_NOUSEROVERRIDE, &st, NULL, buf, 128), L"3/5/2024"));
    check("no-override-info",
          TEXT_IS(GetLocaleInfoW(0x409, LOCALE_SSHORTDATE | LOCALE_NOUSEROVERRIDE, buf, 128), L"M/d/yyyy"));
    check("own-format", TEXT_IS(GetDateFormatW(0x409, 0, &st, L"yy-M-d", buf, 128), L"24-3-5"));
    check("invariant-date", TEXT_IS(GetDateFormatW(0x7f, 0, &st, NULL, buf, 128), L"03/05/2024"));
    // Learn's "Closely Related Locale Information Constants".
    check("follows-date", is(LOCALE_SDATE, L".") && number(LOCALE_IDATE) == 1 && number(LOCALE_IDAYLZERO) == 1 &&
                              number(LOCALE_IMONLZERO) == 1 && number(LOCALE_ICENTURY) == 1);
    check("set-separator", set(0x409, LOCALE_SDATE, L"-") && is(LOCALE_SDATE, L"-"));
    observe_text("short-date-after-separator", (is(LOCALE_SSHORTDATE, L""), buf));
    check("set-time", set(0x409, LOCALE_STIMEFORMAT, L"tt hh:mm") && set(0x409, LOCALE_S2359, L"nach") &&
                          TEXT_IS(GetTimeFormatW(0x409, 0, &st, NULL, buf, 128), L"nach 09:04"));
    check("follows-time", is(LOCALE_STIME, L":") && number(LOCALE_ITLZERO) == 1 && number(LOCALE_ITIMEMARKPOSN) == 1);
    check("set-24-hours", set(0x409, LOCALE_ITIME, L"1") && number(LOCALE_ITIME) == 1);
    observe_text("time-after-24-hours", (is(LOCALE_STIMEFORMAT, L""), buf));
}

static void numbers(void) {
    check("set-number", set(0x409, LOCALE_SDECIMAL, L",") && set(0x409, LOCALE_STHOUSAND, L".") &&
                            set(0x409, LOCALE_SGROUPING, L"3;2;0") && set(0x409, LOCALE_IDIGITS, L"1") &&
                            set(0x409, LOCALE_INEGNUMBER, L"3"));
    check("number-format",
          TEXT_IS(GetNumberFormatW(0x409, 0, L"-1234567.89", NULL, buf, 128), L"12.34.567,9-"));
    check("number-no-override",
          TEXT_IS(GetNumberFormatW(0x409, LOCALE_NOUSEROVERRIDE, L"-1234567.89", NULL, buf, 128), L"-1,234,567.89"));
    check("set-currency", set(0x409, LOCALE_SCURRENCY, L"\x20ac") && set(0x409, LOCALE_ICURRENCY, L"3") &&
                              set(0x409, LOCALE_INEGCURR, L"8") && set(0x409, LOCALE_SMONDECIMALSEP, L",,"));
    check("currency-format", TEXT_IS(GetCurrencyFormatW(0x409, 0, L"1234.5", NULL, buf, 128), L"1,234,,50 \x20ac"));
    check("currency-negative", TEXT_IS(GetCurrencyFormatW(0x409, 0, L"-1.5", NULL, buf, 128), L"-1,,50 \x20ac"));
    check("follows-currency", number(LOCALE_IPOSSYMPRECEDES) == 0 && number(LOCALE_IPOSSEPBYSPACE) == 1);
    char bytes[8] = "";
    check("currency-a", GetLocaleInfoA(0x409, LOCALE_SCURRENCY, bytes, 8) == 2 && (unsigned char)bytes[0] == 0x80);
}

// An empty separator of groups, and a negative sign of one's own. What the
// calls without a format answer after them is not known: run 52106714478
// refuted "7654321,0", "7654321,,00 \x20ac", "5,0neg" and "neg5,,00 \x20ac",
// and did not print what it had.
#define OBSERVE(what, call)                                                                                            \
    do {                                                                                                               \
        buf[0] = 0;                                                                                                    \
        SetLastError(0);                                                                                               \
        int n = call;                                                                                                  \
        printf("observe %s: %d, error %lu, ", what, n, n ? 0 : GetLastError());                                         \
        units(n ? buf : L"");                                                                                          \
    } while (0)
static void units(const WCHAR *s) {
    printf("\"");
    for (; *s; s++)
        printf(*s < 0x80 ? "%c" : "\\x%x", *s);
    printf("\"\n");
}
static void separators(void) {
    check("set-no-thousand", set(0x409, LOCALE_STHOUSAND, L"") && set(0x409, LOCALE_SMONTHOUSANDSEP, L"") &&
                                 is(LOCALE_STHOUSAND, L"") && is(LOCALE_SMONTHOUSANDSEP, L""));
    OBSERVE("number-no-thousand", GetNumberFormatW(0x409, 0, L"7654321", NULL, buf, 128));
    OBSERVE("currency-no-thousand", GetCurrencyFormatW(0x409, 0, L"7654321", NULL, buf, 128));
    check("set-sign", set(0x409, LOCALE_SNEGATIVESIGN, L"neg") && is(LOCALE_SNEGATIVESIGN, L"neg"));
    OBSERVE("number-sign", GetNumberFormatW(0x409, 0, L"-5", NULL, buf, 128));
    OBSERVE("currency-sign", GetCurrencyFormatW(0x409, 0, L"-5", NULL, buf, 128));
    check("number-sign-no-override",
          TEXT_IS(GetNumberFormatW(0x409, LOCALE_NOUSEROVERRIDE, L"-5", NULL, buf, 128), L"-5.00"));
    // Learn, GetCurrencyFormat: a caller's format leaves the negative sign to
    // the locale. GetNumberFormat's does too, and the user's sign is the
    // locale's here (run 52106714478).
    NUMBERFMTW own = {0, 1, 3, (LPWSTR)L".", (LPWSTR)L",", 1};
    check("own-number-sign", TEXT_IS(GetNumberFormatW(0x409, 0, L"-6000", &own, buf, 128), L"neg6,000"));
    CURRENCYFMTW money = {0, 1, 3, (LPWSTR)L".", (LPWSTR)L",", 5, 1, (LPWSTR)L"F"};
    check("own-currency-sign", TEXT_IS(GetCurrencyFormatW(0x409, 0, L"-6000", &money, buf, 128), L"neg6,000F"));
    own.lpThousandSep = (LPWSTR)L"";
    check("own-no-thousand", !FAILS(GetNumberFormatW(0x409, 0, L"6000", &own, buf, 128), ERROR_INVALID_PARAMETER));
    OBSERVE("own-no-thousand-text", GetNumberFormatW(0x409, 0, L"6000", &own, buf, 128));
}

// oleaut32's dates as text go through the user's formats too.
static void automation(void) {
    typedef HRESULT(WINAPI * Change)(VARIANT *, const VARIANT *, LCID, USHORT, VARTYPE);
    HMODULE dll = LoadLibraryA("oleaut32.dll");
    Change change = (Change)(void *)GetProcAddress(dll, "VariantChangeTypeEx");
    void(WINAPI * release)(BSTR) = (void(WINAPI *)(BSTR))(void *)GetProcAddress(dll, "SysFreeString");
    check("oleaut32", change && release);
    if (!change || !release)
        return;
    // March 5, 2024, 18:00: 45356 days after December 30, 1899.
    VARIANT date = {0}, text = {0};
    V_VT(&date) = VT_DATE;
    V_DATE(&date) = 45356.75;
#define CONVERTS(flags, want)                                                                                          \
    (V_VT(&text) = VT_EMPTY, change(&text, &date, 0x409, flags, VT_BSTR) == S_OK && V_VT(&text) == VT_BSTR &&          \
                                 !wcscmp(V_BSTR(&text), want) && (release(V_BSTR(&text)), 1))
    set(0x409, LOCALE_STIMEFORMAT, L"HH.mm");
    set(0x409, LOCALE_SSHORTDATE, L"yyyy-MM-dd");
    // Not "2024-03-05 18.00", nor the long date with its time in run
    // 52106714478, which did not print what they were.
#define SHOW(what)                                                                                                     \
    do {                                                                                                               \
        V_VT(&text) = VT_EMPTY;                                                                                        \
        HRESULT hr = change(&text, &date, 0x409, 0, VT_BSTR);                                                          \
        printf("observe %s: %#lx, ", what, (unsigned long)hr);                                                         \
        units(hr == S_OK ? V_BSTR(&text) : L"");                                                                       \
        if (hr == S_OK)                                                                                                \
            release(V_BSTR(&text));                                                                                    \
    } while (0)
    SHOW("variant-date");
    check("variant-date-no-override", CONVERTS(VARIANT_NOUSEROVERRIDE, L"3/5/2024 6:00:00 PM"));
    set(0x409, LOCALE_SSHORTDATE, L"dddd MMMM dddd MMMM dddd MMMM dddd MMMM dddd MMMM dddd MMMM dddd MMMM yyyy");
    SHOW("variant-long-date");
}

static void refusals(void) {
    FN(BOOL, SetLocaleInfoA, LCID, LCTYPE, LPCSTR);
    check("set-a", SetLocaleInfoA(0x409, LOCALE_IMEASURE, "0") && number(LOCALE_IMEASURE) == 0);
    check("set-null", FAILS(set(0x409, LOCALE_IMEASURE, NULL), ERROR_INVALID_PARAMETER));
    check("set-null-a", FAILS(SetLocaleInfoA(0x409, LOCALE_IMEASURE, NULL), ERROR_INVALID_PARAMETER));
    check("set-read-only", FAILS(set(0x409, LOCALE_SENGLANGUAGE, L"x"), ERROR_INVALID_FLAGS));
    check("set-not-a-number", FAILS(set(0x409, LOCALE_IMEASURE, L"x"), ERROR_INVALID_PARAMETER));
    check("set-too-large", FAILS(set(0x409, LOCALE_IMEASURE, L"7"), ERROR_INVALID_PARAMETER));
    check("set-calendar", set(0x409, LOCALE_ICALENDARTYPE, L"1") && number(LOCALE_ICALENDARTYPE) == 1);
    // Learn: only a calendar that the locale has.
    check("set-no-calendar", FAILS(set(0x409, LOCALE_ICALENDARTYPE, L"3"), ERROR_INVALID_PARAMETER));
    check("set-too-long", FAILS(set(0x409, LOCALE_SDECIMAL, L"abcd"), ERROR_INVALID_PARAMETER));
}

static void calendar(void) {
    FN(BOOL, SetCalendarInfoW, LCID, CALID, CALTYPE, LPCWSTR);
    FN(BOOL, SetCalendarInfoA, LCID, CALID, CALTYPE, LPCSTR);
    FN(int, GetCalendarInfoW, LCID, CALID, CALTYPE, LPWSTR, int, LPDWORD);
    WCHAR old[16];
    DWORD n = 0;
    const CALTYPE max = CAL_ITWODIGITYEARMAX;
    check("year-max", GetCalendarInfoW(0x409, 1, max, old, 16, NULL) == 5);
    check("set-year-max", SetCalendarInfoW(0x409, 1, max, L"2075") &&
                              GetCalendarInfoW(0x409, 1, max | CAL_RETURN_NUMBER, NULL, 0, &n) == 2 && n == 2075);
    check("set-year-max-a", SetCalendarInfoA(0x409, 1, max, "2081") &&
                                TEXT_IS(GetCalendarInfoW(0x409, 1, max, buf, 128, NULL), L"2081"));
    n = 0;
    GetCalendarInfoW(0x409, 1, max | CAL_RETURN_NUMBER | CAL_NOUSEROVERRIDE, NULL, 0, &n);
    check("year-max-no-override", n != 2081 && n != 0);
    check("year-max-restore", SetCalendarInfoW(0x409, 1, max, old));
    check("year-max-text", FAILS(SetCalendarInfoW(0x409, 1, max, L"soon"), ERROR_INVALID_PARAMETER));
    check("year-max-null", FAILS(SetCalendarInfoW(0x409, 1, max, NULL), ERROR_INVALID_PARAMETER));
    check("set-day-name", FAILS(SetCalendarInfoW(0x409, 1, CAL_SDAYNAME1, L"x"), ERROR_INVALID_FLAGS));
}

static void location(void) {
    FN(BOOL, SetUserGeoID, GEOID);
    FN(BOOL, SetUserGeoName, LPCWSTR);
    FN(int, GetUserDefaultGeoName, LPWSTR, int);
    const GEOID old = GetUserGeoID(GEOCLASS_NATION);
    check("set-geo", SetUserGeoID(94) && GetUserGeoID(GEOCLASS_NATION) == 94);
    check("geo-name", TEXT_IS(GetUserDefaultGeoName(buf, 128), L"DE"));
    check("set-geo-name", SetUserGeoName(L"JP") && GetUserGeoID(GEOCLASS_NATION) == 122);
    check("no-geo", FAILS(SetUserGeoID(-5), ERROR_INVALID_PARAMETER));
    check("no-geo-name", FAILS(SetUserGeoName(L"QQQ"), ERROR_INVALID_PARAMETER));
    check("geo-restore", SetUserGeoID(old) && GetUserGeoID(GEOCLASS_NATION) == old);
}

int main(void) {
    set = (Set)(void *)proc_of("SetLocaleInfoW");
    for (int i = 0; i < TOUCHED; i++)
        GetLocaleInfoW(0x409, touched[i], before[i], 80);
    dates();
    numbers();
    separators();
    automation();
    refusals();
    int restored = 1;
    for (int i = 0; i < TOUCHED; i++)
        restored &= set(0x409, touched[i], before[i]) && is(touched[i], before[i]);
    check("restored", restored);
    calendar();
    location();
    printf("failures: %d\n", fails);
    return fails != 0;
}
