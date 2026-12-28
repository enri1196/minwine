// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 slice 3c (D838): the locale functions The Last of Us Part I imports
// and minwine lacked (CompareStringEx, GetNumberFormatEx) and their
// neighbours, checked against native run 48995863837 of m11_nls_probe
// (docs/m11-evidence/three-games/run-48995863837/m11_nls_probe-stdout.txt).
// minwine has English (United States), its neutral "en" and the invariant
// locale (D107, D183); the rows for other locales are not compared.
//
//   number-*     GetNumberFormatEx/W: values, rounding, the size protocol,
//                flags and caller NUMBERFMTs
//   currency-*   GetCurrencyFormatEx/W: values, the orders, symbols
//   date-*/time-*  GetDateFormatEx/GetTimeFormatEx, the invariant pictures
//   compare-*    CompareStringEx's extra parameters
//   enum-*       EnumSystemLocalesEx's filters
//   geo-*        GetUserGeoID, GetGeoInfoW, GetGeoInfoEx, GetUserDefaultGeoName
//   resolve-*    ResolveLocaleName
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int failures;

static void verify(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

/// The call returned `want_ret` and, if `want_err` is not ~0, left it as the
/// last error; with a text, the buffer holds it.
static void answer(const char *what, int ret, DWORD err, int want_ret, DWORD want_err, const WCHAR *buf,
                   const WCHAR *want) {
    int ok = ret == want_ret && (want_err == (DWORD)~0u || err == want_err);
    if (want && ok) ok = lstrcmpW(buf, want) == 0;
    verify(what, ok);
    if (!ok) printf("  got %d err=%lu\n", ret, err);
}

#define CALL(what, expr, want_ret, want_err, want)                                                                     \
    do {                                                                                                               \
        WCHAR *b_ = b;                                                                                                 \
        b_[0] = 0;                                                                                                     \
        SetLastError(12345);                                                                                           \
        int r_ = (expr);                                                                                               \
        answer(what, r_, GetLastError(), want_ret, want_err, b_, want);                                                \
    } while (0)

static WCHAR b[128];

static int enum_count;
static int enum_stop;
static WCHAR enum_names[8][16];
static DWORD enum_flags[8];

static BOOL CALLBACK on_locale(LPWSTR name, DWORD flags, LPARAM param) {
    if (param != 0x1234) return FALSE;
    if (enum_count < 8) {
        lstrcpynW(enum_names[enum_count], name, 16);
        enum_flags[enum_count] = flags;
    }
    enum_count++;
    return !enum_stop;
}

/// Enumerate with `flags` and compare the names and flags with `want` ("name:flags ...").
static void enum_check(const char *what, DWORD flags, BOOL want_ret, DWORD want_err, const char *want) {
    enum_count = 0;
    SetLastError(12345);
    BOOL r = EnumSystemLocalesEx(on_locale, flags, 0x1234, NULL);
    DWORD e = GetLastError();
    char got[256] = "";
    for (int i = 0; i < enum_count && i < 8; i++) {
        char item[48];
        snprintf(item, sizeof item, "%s%ls:0x%lx", i ? " " : "", enum_names[i], enum_flags[i]);
        strcat(got, item);
    }
    int ok = r == want_ret && e == want_err && strcmp(got, want) == 0;
    verify(what, ok);
    if (!ok) printf("  got %d err=%lu [%s]\n", r, e, got);
}

typedef int(WINAPI *geo_ex_fn)(PWSTR, GEOTYPE, PWSTR, int);
typedef int(WINAPI *geo_name_fn)(LPWSTR, int);

int main(void) {
    const DWORD any = (DWORD)~0u;
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");

    // ---- GetNumberFormatEx (en-US rows of run 48995863837)
    static const struct {
        const WCHAR *value, *text;
    } numbers[] = {
        {L"1234567.891", L"1,234,567.89"}, {L"-1234.5", L"-1,234.50"}, {L".5", L"0.50"},  {L"-0", L"0.00"},
        {L"999.999", L"1,000.00"},         {L"-.25", L"-0.25"},        {L"00012.3400", L"12.34"},
        {L"1.005", L"1.01"},               {L"2.675", L"2.68"},        {L"9.995", L"10.00"},
        {L"123456789012345678901234567890.123", L"123,456,789,012,345,678,901,234,567,890.12"},
    };
    for (unsigned i = 0; i < sizeof numbers / sizeof *numbers; i++) {
        CALL("number-en-US-value", GetNumberFormatEx(L"en-US", 0, numbers[i].value, NULL, b, 128),
             lstrlenW(numbers[i].text) + 1, any, numbers[i].text);
    }
    static const WCHAR *bad_values[] = {L"12a", L"1e5", L" 12", L"+12"};
    for (unsigned i = 0; i < 4; i++) {
        CALL("number-bad-value", GetNumberFormatEx(L"en-US", 0, bad_values[i], NULL, b, 128), 0, 87, NULL);
    }
    // The ninth value of run 48995863837, and run B34.
    CALL("number-empty", GetNumberFormatEx(L"en-US", 0, L"", NULL, b, 128), 5, any, L"0.00");
    CALL("number-null", GetNumberFormatEx(NULL, 0, L"1234.5", NULL, b, 128), 9, any, L"1,234.50");
    CALL("number-user-default", GetNumberFormatEx(LOCALE_NAME_USER_DEFAULT, 0, L"1234.5", NULL, b, 128), 9, any,
         L"1,234.50");
    CALL("number-system-default", GetNumberFormatEx(LOCALE_NAME_SYSTEM_DEFAULT, 0, L"1234.5", NULL, b, 128), 9, any,
         L"1,234.50");
    CALL("number-name-en-us", GetNumberFormatEx(L"en-us", 0, L"1234.5", NULL, b, 128), 9, any, L"1,234.50");
    CALL("number-name-en", GetNumberFormatEx(L"en", 0, L"1234.5", NULL, b, 128), 9, any, L"1,234.50");
    CALL("number-name-en_US", GetNumberFormatEx(L"en_US", 0, L"1234.5", NULL, b, 128), 9, any, L"1,234.50");
    CALL("number-invariant", GetNumberFormatEx(L"", 0, L"-1234.5", NULL, b, 128), 10, any, L"-1,234.50");
    CALL("number-w-0x409", GetNumberFormatW(0x409, 0, L"1234567.891", NULL, b, 128), 13, any, L"1,234,567.89");
    CALL("number-flag-nouseroverride", GetNumberFormatEx(L"en-US", LOCALE_NOUSEROVERRIDE, L"1234.5", NULL, b, 128), 9,
         any, L"1,234.50");
    CALL("number-flag-use-cp-acp", GetNumberFormatEx(L"en-US", LOCALE_USE_CP_ACP, L"1234.5", NULL, b, 128), 9, any,
         L"1,234.50");
    CALL("number-flag-0x40", GetNumberFormatEx(L"en-US", 0x40, L"1234.5", NULL, b, 128), 0, 1004, NULL);
    CALL("number-size", GetNumberFormatEx(L"en-US", 0, L"1234567.891", NULL, NULL, 0), 13, 12345, NULL);
    CALL("number-short", GetNumberFormatEx(L"en-US", 0, L"1234567.891", NULL, b, 12), 0, 122, NULL);
    CALL("number-exact", GetNumberFormatEx(L"en-US", 0, L"1234567.891", NULL, b, 13), 13, any, L"1,234,567.89");
    CALL("number-null-buffer-with-size", GetNumberFormatEx(L"en-US", 0, L"1.5", NULL, NULL, 10), 0, 87, NULL);
    CALL("number-negative-size", GetNumberFormatEx(L"en-US", 0, L"1.5", NULL, b, -1), 0, 87, NULL);
    CALL("number-null-value", GetNumberFormatEx(L"en-US", 0, NULL, NULL, b, 128), 0, 87, NULL);

    NUMBERFMTW nf = {2, 1, 3, L".", L",", 1};
    static const WCHAR *negative_orders[] = {L"(1,234.50)", L"-1,234.50", L"- 1,234.50", L"1,234.50-", L"1,234.50 -"};
    for (UINT o = 0; o < 5; o++) {
        nf.NegativeOrder = o;
        CALL("number-fmt-negative-order", GetNumberFormatEx(L"en-US", 0, L"-1234.5", &nf, b, 128),
             lstrlenW(negative_orders[o]) + 1, any, negative_orders[o]);
    }
    nf.NegativeOrder = 5;
    CALL("number-fmt-negative-order-5", GetNumberFormatEx(L"en-US", 0, L"-1234.5", &nf, b, 128), 0, 87, NULL);
    nf.NegativeOrder = 1;
    static const struct {
        UINT grouping;
        const WCHAR *text;
    } groupings[] = {
        {0, L"12345678901.50"},     {3, L"12,345,678,901.50"},  {32, L"12,34,56,78,901.50"},
        {30, L"12345678,901.50"},   {320, L"123456,78,901.50"}, {330, L"12345,678,901.50"},
        {3210, L"12345,6,78,901.50"}, {4, L"123,4567,8901.50"}, {9, L"12,345678901.50"},
        {10, L"1234567890,1.50"},   {99, L"12,345678901.50"},
    };
    for (unsigned i = 0; i < sizeof groupings / sizeof *groupings; i++) {
        nf.Grouping = groupings[i].grouping;
        CALL("number-fmt-grouping", GetNumberFormatEx(L"en-US", 0, L"12345678901.5", &nf, b, 128),
             lstrlenW(groupings[i].text) + 1, any, groupings[i].text);
    }
    nf.Grouping = 3;
    nf.NumDigits = 0;
    CALL("number-fmt-digits-0", GetNumberFormatEx(L"en-US", 0, L"-2.5", &nf, b, 128), 3, any, L"-3");
    CALL("number-fmt-digits-0-zero", GetNumberFormatEx(L"en-US", 0, L"-0.004", &nf, b, 128), 2, any, L"0");
    nf.NumDigits = 3;
    CALL("number-fmt-digits-3", GetNumberFormatEx(L"en-US", 0, L"-0.004", &nf, b, 128), 7, any, L"-0.004");
    nf.NumDigits = 9;
    CALL("number-fmt-digits-9", GetNumberFormatEx(L"en-US", 0, L"0.0001", &nf, b, 128), 12, any, L"0.000100000");
    nf.NumDigits = 10;
    CALL("number-fmt-digits-10", GetNumberFormatEx(L"en-US", 0, L"0.5", &nf, b, 128), 0, 87, NULL);
    nf.NumDigits = 2;
    nf.LeadingZero = 0;
    CALL("number-fmt-no-leading-zero", GetNumberFormatEx(L"en-US", 0, L"0.5", &nf, b, 128), 4, any, L".50");
    CALL("number-fmt-no-leading-zero-negative", GetNumberFormatEx(L"en-US", 0, L"-0.5", &nf, b, 128), 5, any, L"-.50");
    nf.LeadingZero = 2;
    CALL("number-fmt-leading-zero-2", GetNumberFormatEx(L"en-US", 0, L"0.5", &nf, b, 128), 0, 87, NULL);
    nf.LeadingZero = 1;
    nf.lpDecimalSep = L"abcd";
    CALL("number-fmt-decimal-sep-4", GetNumberFormatEx(L"en-US", 0, L"0.5", &nf, b, 128), 0, 87, NULL);
    nf.lpDecimalSep = L"";
    CALL("number-fmt-empty-separators", GetNumberFormatEx(L"en-US", 0, L"0.5", &nf, b, 128), 0, 87, NULL);
    nf.lpDecimalSep = NULL;
    CALL("number-fmt-null-decimal-sep", GetNumberFormatEx(L"en-US", 0, L"0.5", &nf, b, 128), 0, 87, NULL);
    nf.lpDecimalSep = L".";
    nf.lpThousandSep = NULL;
    CALL("number-fmt-null-thousand-sep", GetNumberFormatEx(L"en-US", 0, L"0.5", &nf, b, 128), 0, 87, NULL);
    nf.lpThousandSep = L",";
    CALL("number-fmt-with-nouseroverride", GetNumberFormatEx(L"en-US", LOCALE_NOUSEROVERRIDE, L"0.5", &nf, b, 128), 0,
         1004, NULL);

    // ---- GetCurrencyFormatEx
    CALL("currency-en-US", GetCurrencyFormatEx(L"en-US", 0, L"1234567.891", NULL, b, 128), 14, any, L"$1,234,567.89");
    CALL("currency-en-US-negative", GetCurrencyFormatEx(L"en-US", 0, L"-1234.5", NULL, b, 128), 12, any,
         L"($1,234.50)");
    CALL("currency-en-US-negative-small", GetCurrencyFormatEx(L"en-US", 0, L"-.25", NULL, b, 128), 8, any, L"($0.25)");
    CALL("currency-invariant", GetCurrencyFormatEx(L"", 0, L"-1234.5", NULL, b, 128), 12, any, L"(\x00a4" L"1,234.50)");
    CALL("currency-w-invariant", GetCurrencyFormatW(LOCALE_INVARIANT, 0, L"0.5", NULL, b, 128), 6, any,
         L"\x00a4" L"0.50");
    CALL("currency-name-en", GetCurrencyFormatEx(L"en", 0, L"1234.5", NULL, b, 128), 10, any, L"$1,234.50");
    CALL("currency-flag-0x40", GetCurrencyFormatEx(L"en-US", 0x40, L"1234.5", NULL, b, 128), 0, 1004, NULL);
    CALL("currency-size", GetCurrencyFormatEx(L"en-US", 0, L"-1234567.891", NULL, NULL, 0), 16, 12345, NULL);
    CALL("currency-short", GetCurrencyFormatEx(L"en-US", 0, L"-1234567.891", NULL, b, 15), 0, 122, NULL);
    CALL("currency-null-buffer-with-size", GetCurrencyFormatEx(L"en-US", 0, L"1.5", NULL, NULL, 10), 0, 87, NULL);
    CALL("currency-negative-size", GetCurrencyFormatEx(L"en-US", 0, L"1.5", NULL, b, -1), 0, 87, NULL);
    CURRENCYFMTW cf = {2, 1, 3, L".", L",", 0, 0, L"$"};
    static const WCHAR *positive[] = {L"$1,234.50", L"1,234.50$", L"$ 1,234.50", L"1,234.50 $"};
    for (UINT o = 0; o < 4; o++) {
        cf.PositiveOrder = o;
        CALL("currency-fmt-positive-order", GetCurrencyFormatEx(L"en-US", 0, L"1234.5", &cf, b, 128),
             lstrlenW(positive[o]) + 1, any, positive[o]);
    }
    cf.PositiveOrder = 4;
    CALL("currency-fmt-positive-order-4", GetCurrencyFormatEx(L"en-US", 0, L"1234.5", &cf, b, 128), 0, 87, NULL);
    cf.PositiveOrder = 0;
    static const WCHAR *negative[] = {
        L"($1,234.50)", L"-$1,234.50",  L"$-1,234.50",   L"$1,234.50-",   L"(1,234.50$)",  L"-1,234.50$",
        L"1,234.50-$",  L"1,234.50$-",  L"-1,234.50 $",  L"-$ 1,234.50",  L"1,234.50 $-",  L"$ 1,234.50-",
        L"$ -1,234.50", L"1,234.50- $", L"($ 1,234.50)", L"(1,234.50 $)",
    };
    for (UINT o = 0; o < 16; o++) {
        cf.NegativeOrder = o;
        CALL("currency-fmt-negative-order", GetCurrencyFormatEx(L"en-US", 0, L"-1234.5", &cf, b, 128),
             lstrlenW(negative[o]) + 1, any, negative[o]);
    }
    cf.NegativeOrder = 16;
    CALL("currency-fmt-negative-order-16", GetCurrencyFormatEx(L"en-US", 0, L"-1234.5", &cf, b, 128), 0, 87, NULL);
    cf.NegativeOrder = 0;
    cf.PositiveOrder = 3;
    cf.lpCurrencySymbol = L"EUR";
    CALL("currency-fmt-symbol-eur", GetCurrencyFormatEx(L"en-US", 0, L"1234.5", &cf, b, 128), 13, any,
         L"1,234.50 EUR");
    cf.lpCurrencySymbol = L"";
    CALL("currency-fmt-symbol-empty", GetCurrencyFormatEx(L"en-US", 0, L"1234.5", &cf, b, 128), 10, any, L"1,234.50 ");
    cf.lpCurrencySymbol = NULL;
    CALL("currency-fmt-symbol-null", GetCurrencyFormatEx(L"en-US", 0, L"1234.5", &cf, b, 128), 0, 87, NULL);
    cf.lpCurrencySymbol = L"$";
    cf.NumDigits = 0;
    CALL("currency-fmt-digits-0", GetCurrencyFormatEx(L"en-US", 0, L"2.5", &cf, b, 128), 4, any, L"3 $");
    cf.NumDigits = 10;
    CALL("currency-fmt-digits-10", GetCurrencyFormatEx(L"en-US", 0, L"2.5", &cf, b, 128), 0, 87, NULL);

    // ---- GetDateFormatEx / GetTimeFormatEx
    SYSTEMTIME st = {2024, 2, 4, 29, 13, 5, 9, 0};
    CALL("date-flags-0", GetDateFormatEx(L"en-US", 0, &st, NULL, b, 128, NULL), 10, any, L"2/29/2024");
    CALL("date-longdate", GetDateFormatEx(L"en-US", DATE_LONGDATE, &st, NULL, b, 128, NULL), 28, any,
         L"Thursday, February 29, 2024");
    CALL("date-yearmonth", GetDateFormatEx(L"en-US", DATE_YEARMONTH, &st, NULL, b, 128, NULL), 14, any,
         L"February 2024");
    CALL("date-monthday", GetDateFormatEx(L"en-US", 0x80, &st, NULL, b, 128, NULL), 0, 1004, NULL);
    CALL("date-alt-calendar", GetDateFormatEx(L"en-US", DATE_USE_ALT_CALENDAR, &st, NULL, b, 128, NULL), 10, any,
         L"2/29/2024");
    CALL("date-invariant", GetDateFormatEx(L"", 0, &st, NULL, b, 128, NULL), 11, any, L"02/29/2024");
    CALL("date-invariant-long", GetDateFormatEx(L"", DATE_LONGDATE, &st, NULL, b, 128, NULL), 27, any,
         L"Thursday, 29 February 2024");
    CALL("date-invariant-yearmonth", GetDateFormatEx(L"", DATE_YEARMONTH, &st, NULL, b, 128, NULL), 14, any,
         L"2024 February");
    CALL("date-invariant-picture", GetDateFormatEx(L"", 0, &st, L"gg yyyy", b, 128, NULL), 10, any, L"A.D. 2024");
    CALL("date-name-en", GetDateFormatEx(L"en", 0, &st, NULL, b, 128, NULL), 10, any, L"2/29/2024");
    CALL("date-calendar-non-null", GetDateFormatEx(L"en-US", 0, &st, NULL, b, 128, L"1"), 0, 87, NULL);
    CALL("date-calendar-empty", GetDateFormatEx(L"en-US", 0, &st, NULL, b, 128, L""), 0, 87, NULL);
    CALL("date-size", GetDateFormatEx(L"en-US", DATE_LONGDATE, &st, NULL, NULL, 0, NULL), 28, any, NULL);
    CALL("date-short", GetDateFormatEx(L"en-US", DATE_LONGDATE, &st, NULL, b, 27, NULL), 0, 122, NULL);
    CALL("date-negative-size", GetDateFormatEx(L"en-US", 0, &st, NULL, b, -1, NULL), 0, 87, NULL);
    CALL("date-flag-with-picture", GetDateFormatEx(L"en-US", DATE_LONGDATE, &st, L"yyyy", b, 128, NULL), 0, 1004, NULL);
    CALL("date-two-format-flags", GetDateFormatEx(L"en-US", DATE_LONGDATE | DATE_SHORTDATE, &st, NULL, b, 128, NULL), 0,
         1004, NULL);
    st.wMonth = 13;
    CALL("date-month-13", GetDateFormatEx(L"en-US", 0, &st, NULL, b, 128, NULL), 0, 87, NULL);
    st.wMonth = 2;
    st.wDayOfWeek = 1;
    CALL("date-wrong-day-of-week", GetDateFormatEx(L"en-US", 0, &st, L"dddd", b, 128, NULL), 9, any, L"Thursday");

    SYSTEMTIME late = {2024, 2, 4, 29, 0, 30, 0, 0};
    CALL("time-flags-0", GetTimeFormatEx(L"en-US", 0, &st, NULL, b, 128), 11, any, L"1:05:09 PM");
    CALL("time-flags-0-am", GetTimeFormatEx(L"en-US", 0, &late, NULL, b, 128), 12, any, L"12:30:00 AM");
    CALL("time-force24", GetTimeFormatEx(L"en-US", TIME_FORCE24HOURFORMAT, &late, NULL, b, 128), 11, any,
         L"0:30:00 AM");
    CALL("time-invariant", GetTimeFormatEx(L"", 0, &st, NULL, b, 128), 9, any, L"13:05:09");
    CALL("time-invariant-am", GetTimeFormatEx(L"", 0, &late, NULL, b, 128), 9, any, L"00:30:00");
    CALL("time-invariant-noseconds", GetTimeFormatEx(L"", TIME_NOSECONDS, &st, NULL, b, 128), 6, any, L"13:05");
    CALL("time-invariant-nominutesorseconds", GetTimeFormatEx(L"", TIME_NOMINUTESORSECONDS, &late, NULL, b, 128), 3,
         any, L"00");
    // The shortest mark (run B37, m11_kernelbase_text_random).
    CALL("time-picture-ttt", GetTimeFormatEx(L"en-US", 0, &st, L"ttt", b, 128), 2, any, L"p");
    CALL("time-picture-ttt-am", GetTimeFormatEx(L"en-US", 0, &late, L"ttt", b, 128), 2, any, L"a");
    CALL("time-picture-tt-invariant", GetTimeFormatEx(L"", 0, &st, L"tt hh:mm", b, 128), 9, any, L"PM 01:05");
    CALL("time-flag-0x80", GetTimeFormatEx(L"en-US", 0x80, &st, NULL, b, 128), 0, 1004, NULL);
    CALL("time-nouseroverride-with-picture", GetTimeFormatEx(L"en-US", LOCALE_NOUSEROVERRIDE, &st, L"h", b, 128), 0,
         1004, NULL);
    CALL("time-size", GetTimeFormatEx(L"en-US", 0, &st, NULL, NULL, 0), 11, any, NULL);
    st.wHour = 24;
    CALL("time-hour-24", GetTimeFormatEx(L"en-US", 0, &st, NULL, b, 128), 0, 87, NULL);
    st.wHour = 13;

    // ---- CompareStringEx
    verify("compare-en-US-same-as-compare-string-w-0x409",
           CompareStringEx(L"en-US", 0, L"a", -1, L"B", -1, NULL, NULL, 0) ==
               CompareStringW(0x409, 0, L"a", -1, L"B", -1));
    verify("compare-null-locale-same-as-en-US", CompareStringEx(NULL, NORM_IGNORECASE, L"A", -1, L"a", -1, NULL, NULL,
                                                                0) == CSTR_EQUAL);
    NLSVERSIONINFO vi = {0};
    vi.dwNLSVersionInfoSize = 12;
    CALL("compare-version-info-size-12", CompareStringEx(L"en-US", 0, L"a", -1, L"B", -1, &vi, NULL, 0), 1, 12345, NULL);
    vi.dwNLSVersionInfoSize = 32;
    CALL("compare-version-info-size-32", CompareStringEx(L"en-US", 0, L"a", -1, L"B", -1, &vi, NULL, 0), 1, 12345, NULL);
    vi.dwNLSVersionInfoSize = 0;
    CALL("compare-version-info-size-0", CompareStringEx(L"en-US", 0, L"a", -1, L"B", -1, &vi, NULL, 0), 0, 122, NULL);
    CALL("compare-reserved-non-null", CompareStringEx(L"en-US", 0, L"a", -1, L"B", -1, NULL, &vi, 0), 1, 12345, NULL);
    CALL("compare-lparam-1", CompareStringEx(L"en-US", 0, L"a", -1, L"B", -1, NULL, NULL, 1), 0, 87, NULL);
    CALL("compare-neutral-en", CompareStringEx(L"en", 0, L"a", -1, L"B", -1, NULL, NULL, 0), 1, 12345, NULL);
    CALL("compare-flag-0x80000000", CompareStringEx(L"en-US", 0x80000000, L"a", -1, L"B", -1, NULL, NULL, 0), 0, 1004,
         NULL);
    CALL("compare-flag-use-cp-acp", CompareStringEx(L"en-US", LOCALE_USE_CP_ACP, L"a", -1, L"B", -1, NULL, NULL, 0), 1,
         12345, NULL);
    CALL("compare-null-string", CompareStringEx(L"en-US", 0, NULL, -1, L"B", -1, NULL, NULL, 0), 0, 87, NULL);
    CALL("compare-count-minus-2", CompareStringEx(L"en-US", 0, L"a", -2, L"B", -2, NULL, NULL, 0), 1, 12345, NULL);
    CALL("compare-counted-embedded-nul", CompareStringEx(L"en-US", 0, L"a\0b", 3, L"a\0c", 3, NULL, NULL, 0), 1, 12345,
         NULL);
    CALL("compare-both-empty-counted", CompareStringEx(L"en-US", 0, L"", 0, L"", 0, NULL, NULL, 0), 2, 12345, NULL);
    CALL("compare-invariant", CompareStringEx(L"", 0, L"a", -1, L"B", -1, NULL, NULL, 0), 1, 12345, NULL);

    // ---- EnumSystemLocalesEx: minwine's locales through Windows' filters.
    enum_check("enum-all", LOCALE_ALL, TRUE, 12345, ":0x21 en:0x11 en-US:0x21");
    enum_check("enum-windows", LOCALE_WINDOWS, TRUE, 12345, ":0x21 en:0x11 en-US:0x21");
    enum_check("enum-supplemental", LOCALE_SUPPLEMENTAL, TRUE, 12345, "");
    enum_check("enum-alternate-sorts", LOCALE_ALTERNATE_SORTS, TRUE, 12345, "");
    enum_check("enum-replacement", 0x8, FALSE, 1004, "");
    enum_check("enum-neutraldata", LOCALE_NEUTRALDATA, TRUE, 12345, ":0x21 en:0x11");
    enum_check("enum-specificdata", LOCALE_SPECIFICDATA, TRUE, 12345, "en-US:0x21");
    enum_check("enum-windows-neutraldata", LOCALE_WINDOWS | LOCALE_NEUTRALDATA, TRUE, 12345,
               ":0x21 en:0x11 en-US:0x21");
    enum_check("enum-flag-0x100", 0x100, FALSE, 1004, "");
    enum_stop = 1;
    enum_check("enum-stop-after-1", LOCALE_ALL, TRUE, 12345, ":0x21");
    enum_stop = 0;
    SetLastError(12345);
    verify("enum-null-callback", !EnumSystemLocalesEx(NULL, 0, 0, NULL) && GetLastError() == 87);
    SetLastError(12345);
    verify("enum-reserved-non-null", !EnumSystemLocalesEx(on_locale, 0, 0x1234, &vi) && GetLastError() == 87);

    // ---- geographical locations
    SetLastError(12345);
    verify("geo-user-nation-is-244", GetUserGeoID(GEOCLASS_NATION) == 244);
    verify("geo-user-region", GetUserGeoID(GEOCLASS_REGION) == 39070);
    verify("geo-user-class-all", GetUserGeoID(0) == GEOID_NOT_AVAILABLE && GetLastError() == 12345);
    static const struct {
        GEOID id;
        GEOTYPE type;
        const WCHAR *text;
    } geos[] = {
        {244, 1, L"244"},       {244, 2, L"39.450"},  {244, 3, L"-98.908"}, {244, 4, L"US"},
        {244, 5, L"USA"},       {244, 6, L"en-us"},   {244, 7, L"00000409"}, {244, 8, L"United States"},
        {244, 9, L"United States of America"},        {244, 12, L"840"},    {244, 13, L"23581"},
        {244, 14, L"1"},        {244, 15, L"USD"},    {244, 16, L"$"},      {244, 17, L"US"},
        {244, 18, L"244"},      {94, 4, L"DE"},       {94, 9, L"Federal Republic of Germany"},
        {94, 13, L"10210824"},  {94, 16, L"\x20ac"},  {122, 5, L"JPN"},     {122, 14, L"81"},
        {122, 16, L"\x00a5"},
    };
    for (unsigned i = 0; i < sizeof geos / sizeof *geos; i++) {
        CALL("geo-info", GetGeoInfoW(geos[i].id, geos[i].type, b, 128, 0), lstrlenW(geos[i].text) + 1, any,
             geos[i].text);
    }
    CALL("geo-info-timezones", GetGeoInfoW(244, 10, b, 128, 0), 0, 12345, NULL);
    CALL("geo-info-official-languages", GetGeoInfoW(244, 11, b, 128, 0), 0, 12345, NULL);
    CALL("geo-info-type-0", GetGeoInfoW(244, 0, b, 128, 0), 0, 1004, NULL);
    CALL("geo-info-type-19", GetGeoInfoW(244, 19, b, 128, 0), 0, 1004, NULL);
    CALL("geo-info-langid-0407", GetGeoInfoW(244, GEO_FRIENDLYNAME, b, 128, 0x407), 14, any, L"United States");
    CALL("geo-info-langid-0x9999", GetGeoInfoW(244, GEO_FRIENDLYNAME, b, 128, 0x9999), 0, 87, NULL);
    CALL("geo-info-bad-geo", GetGeoInfoW(99999, GEO_FRIENDLYNAME, b, 128, 0), 0, 87, NULL);
    CALL("geo-info-geo-0", GetGeoInfoW(0, GEO_FRIENDLYNAME, b, 128, 0), 0, 87, NULL);
    CALL("geo-info-size", GetGeoInfoW(244, GEO_FRIENDLYNAME, NULL, 0, 0), 14, 12345, NULL);
    CALL("geo-info-short", GetGeoInfoW(244, GEO_FRIENDLYNAME, b, 13, 0), 0, 122, NULL);
    CALL("geo-info-null-buffer-with-size", GetGeoInfoW(244, GEO_FRIENDLYNAME, NULL, 10, 0), 0, 87, NULL);
    CALL("geo-info-negative-size", GetGeoInfoW(244, GEO_FRIENDLYNAME, b, -1, 0), 0, 87, NULL);

    geo_ex_fn geo_ex = (geo_ex_fn)(void *)GetProcAddress(k32, "GetGeoInfoEx");
    geo_name_fn geo_name = (geo_name_fn)(void *)GetProcAddress(k32, "GetUserDefaultGeoName");
    verify("geo-ex-exported", geo_ex != NULL && geo_name != NULL);
    if (geo_ex && geo_name) {
        static const struct {
            const WCHAR *where;
            GEOTYPE type;
            int ret;
            DWORD err;
            const WCHAR *text;
        } exs[] = {
            {L"US", 4, 3, 0, L"US"},       {L"US", 5, 4, 0, L"USA"},     {L"US", 8, 14, 0, L"United States"},
            {L"US", 15, 4, 0, L"USD"},     {L"US", 17, 3, 0, L"US"},     {L"US", 18, 4, 0, L"244"},
            {L"US", 1, 0, 1004, NULL},     {L"US", 7, 0, 1004, NULL},    {L"US", 13, 4, 0, L"021"},
            {L"DE", 13, 4, 0, L"155"},     {L"JP", 13, 4, 0, L"030"},    {L"us", 18, 4, 0, L"244"},
            {L"001", 4, 3, 0, L"XX"},      {L"001", 8, 6, 0, L"World"},  {L"001", 15, 4, 0, L"XDR"},
            {L"XX", 17, 4, 0, L"001"},     {L"XX", 18, 6, 0, L"39070"},  {L"XX", 13, 4, 0, L"001"},
            {L"", 4, 0, 87, NULL},
        };
        for (unsigned i = 0; i < sizeof exs / sizeof *exs; i++) {
            CALL("geo-info-ex", geo_ex((PWSTR)exs[i].where, exs[i].type, b, 128), exs[i].ret,
                 exs[i].text ? any : exs[i].err, exs[i].text);
        }
        CALL("geo-default-name-size", geo_name(NULL, 0), 3, 12345, NULL);
        CALL("geo-default-name", geo_name(b, 128), 3, 12345, L"US");
        b[0] = L'?';
        SetLastError(12345);
        int r = geo_name(b, 1);
        verify("geo-default-name-short-1", r == 0 && GetLastError() == 122 && b[0] == L'?');
        CALL("geo-default-name-null-with-size", geo_name(NULL, 4), 0, 87, NULL);
        CALL("geo-default-name-negative", geo_name(b, -1), 0, 87, NULL);
    }

    // ---- ResolveLocaleName
    static const struct {
        const WCHAR *name, *text;
    } resolves[] = {
        {L"en", L"en-US"}, {L"en-US", L"en-US"}, {L"EN-us", L"en-US"}, {L"en-XX", L"en-US"}, {L"en_US", L"en-US"},
        {L"x-IV", L""},    {L"", L""},           {L"xx", L""},         {L"xx-YY", L""},      {L"und", L""},
    };
    for (unsigned i = 0; i < sizeof resolves / sizeof *resolves; i++) {
        CALL("resolve-name", ResolveLocaleName(resolves[i].name, b, 128), lstrlenW(resolves[i].text) + 1, any,
             resolves[i].text);
    }
    CALL("resolve-null-is-user-default", ResolveLocaleName(NULL, b, 128), 6, any, L"en-US");
    CALL("resolve-size", ResolveLocaleName(L"en", NULL, 0), 6, 12345, NULL);
    CALL("resolve-short", ResolveLocaleName(L"en", b, 5), 0, 122, NULL);
    CALL("resolve-null-buffer-with-size", ResolveLocaleName(L"en", NULL, 10), 6, 12345, NULL);
    CALL("resolve-negative", ResolveLocaleName(L"en", b, -1), 0, 122, NULL);

    printf("failures %d\n", failures);
    return failures;
}
