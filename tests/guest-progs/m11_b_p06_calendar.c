// level: crt
//
// M11, D1279, D1404, self-checking (D49, oracle = no): kernel32's calendar
// functions, by Learn's pages of the documented ones, the .NET calendars'
// rules and what Windows showed (native run 51923981536, probe `text`,
// docs/m11-evidence/base-api-waves/r1). Wine has none of them. "observe"
// lines are inferred rules for another run.
#include "m11_b_p06.h"

// Learn's name; the SDK's headers do not give its value.
#define DATE_OUT_OF_RANGE 288

typedef struct {
    UINT CalId, Era, Year, Month, Day, DayOfWeek, Hour, Minute, Second, Tick;
} CalDate;

enum { EraUnit, YearUnit, MonthUnit, WeekUnit, DayUnit, HourUnit, MinuteUnit, SecondUnit, TickUnit };

static int is(const CalDate *c, UINT id, UINT era, UINT y, UINT m, UINT d) {
    return c->CalId == id && c->Era == era && c->Year == y && c->Month == m && c->Day == d;
}

static void conversions(void) {
    FN(BOOL, ConvertSystemTimeToCalDateTime, const SYSTEMTIME *, CALID, CalDate *);
    FN(BOOL, ConvertCalDateTimeToSystemTime, const CalDate *, SYSTEMTIME *);
    FN(BOOL, UpdateCalendarDayOfWeek, CalDate *);
    // January 1, 2001, a Monday, in each calendar (Learn, the .NET classes).
    static const struct {
        const char *name;
        UINT id, era, year, month, day;
    } same[] = {
        {"gregorian", 1, 1, 2001, 1, 1}, {"gregorian-us", 2, 1, 2001, 1, 1}, {"japan", 3, 4, 13, 1, 1},
        {"taiwan", 4, 1, 90, 1, 1},      {"korea", 5, 1, 4334, 1, 1},        {"hijri", 6, 1, 1421, 10, 6},
        {"thai", 7, 1, 2544, 1, 1},      {"hebrew", 8, 1, 5761, 4, 6},       {"me-french", 9, 1, 2001, 1, 1},
        {"arabic", 10, 1, 2001, 1, 1},   {"xlit-english", 11, 1, 2001, 1, 1}, {"xlit-french", 12, 1, 2001, 1, 1},
    };
    const SYSTEMTIME st = {2001, 1, 1, 1, 13, 45, 30, 250};
    for (unsigned i = 0; i < sizeof same / sizeof *same; i++) {
        CalDate c;
        SYSTEMTIME back;
        memset(&c, 0xCC, sizeof c);
        BOOL to = ConvertSystemTimeToCalDateTime(&st, same[i].id, &c);
        int ok = to && is(&c, same[i].id, same[i].era, same[i].year, same[i].month, same[i].day) && c.Hour == 13 &&
                 c.Minute == 45 && c.Second == 30 && c.Tick == 2500000;
        ok = ok && ConvertCalDateTimeToSystemTime(&c, &back) && back.wYear == 2001 && back.wMonth == 1 &&
             back.wDay == 1 && back.wDayOfWeek == 1 && back.wHour == 13 && back.wMilliseconds == 250;
        check(same[i].name, ok);
        if (i == 0) {
            check("monday", c.DayOfWeek == 1);
            c.DayOfWeek = 77;
            check("wrong-day-of-week", FAILS(ConvertCalDateTimeToSystemTime(&c, &back), ERROR_INVALID_PARAMETER));
            check("update-day-of-week", UpdateCalendarDayOfWeek(&c) && c.DayOfWeek == 1);
        }
    }
    CalDate c = {1, 1, 2023, 2, 29}, out;
    SYSTEMTIME s, bad = {2023, 2, 3, 29}, early = {1600, 12, 0, 31}, wrong = {2001, 1, 5, 1}, over = {2023, 2, 0, 30};
    check("day-of-no-month", FAILS(ConvertCalDateTimeToSystemTime(&c, &s), ERROR_INVALID_PARAMETER));
    check("update-of-no-day", FAILS(UpdateCalendarDayOfWeek(&c), ERROR_INVALID_PARAMETER));
    c = (CalDate){99, 1, 2023, 2, 1};
    check("no-calendar", FAILS(ConvertCalDateTimeToSystemTime(&c, &s), ERROR_INVALID_PARAMETER));
    c = (CalDate){1, 1, 2023, 2, 1, 3, 24};
    check("no-hour", FAILS(ConvertCalDateTimeToSystemTime(&c, &s), ERROR_INVALID_PARAMETER));
    check("systemtime-bad", FAILS(ConvertSystemTimeToCalDateTime(&bad, 1, &out), ERROR_INVALID_PARAMETER));
    check("systemtime-day-of-week", FAILS(ConvertSystemTimeToCalDateTime(&wrong, 1, &out), ERROR_INVALID_PARAMETER));
    // The Hijri calendar takes the day of the week as it is, and a February
    // of 30 days.
    check("hijri-day-of-week", ConvertSystemTimeToCalDateTime(&wrong, 6, &out) && is(&out, 6, 1, 1421, 10, 6) && out.DayOfWeek == 5);
    check("hijri-february", ConvertSystemTimeToCalDateTime(&over, 6, &out) && is(&out, 6, 1, 1444, 8, 10));
    // The year before a FILETIME's first (run 52106714478).
    check("systemtime-early", ConvertSystemTimeToCalDateTime(&early, 1, &out) && is(&out, 1, 1, 1600, 12, 31));
    // A date SYSTEMTIME cannot have, and dates their calendars do not have.
    c = (CalDate){1, 1, 23, 1, 1};
    check("before-systemtime", FAILS(ConvertCalDateTimeToSystemTime(&c, &s), DATE_OUT_OF_RANGE));
    check("a-sunday", UpdateCalendarDayOfWeek(&c) && c.DayOfWeek == 0);
    c = (CalDate){1, 1, 10000, 1, 1};
    check("year-10000", FAILS(ConvertCalDateTimeToSystemTime(&c, &s), ERROR_INVALID_PARAMETER));
    check("update-year-10000", FAILS(UpdateCalendarDayOfWeek(&c), DATE_OUT_OF_RANGE));
    c = (CalDate){1, 0, 2023, 1, 1};
    check("no-era", FAILS(UpdateCalendarDayOfWeek(&c), ERROR_INVALID_PARAMETER));
    c = (CalDate){3, 6, 6, 1, 1};
    check("no-era-japan", FAILS(UpdateCalendarDayOfWeek(&c), DATE_OUT_OF_RANGE));
    // January 1 of the year after Heisei's last is still a day.
    c = (CalDate){3, 4, 32, 1, 1};
    check("past-the-era", UpdateCalendarDayOfWeek(&c) && c.DayOfWeek == 3);
    check("to-no-calendar", FAILS(ConvertSystemTimeToCalDateTime(&st, 0, &out), ERROR_INVALID_PARAMETER));
    check("null-systemtime", FAILS(ConvertSystemTimeToCalDateTime(NULL, 1, &out), ERROR_INVALID_PARAMETER));
    check("null-date", FAILS(ConvertCalDateTimeToSystemTime(NULL, &s), ERROR_INVALID_PARAMETER));
    SetLastError(0);
    observe("um-al-qura", ConvertSystemTimeToCalDateTime(&st, 23, &out));
    observe("um-al-qura-error", GetLastError());
}

static void ranges(void) {
    FN(BOOL, GetCalendarSupportedDateRange, CALID, CalDate *, CalDate *);
    CalDate min, max;
    check("range-gregorian", GetCalendarSupportedDateRange(1, &min, &max) && is(&min, 1, 1, 1, 1, 1) && min.DayOfWeek == 1 &&
                                 is(&max, 1, 1, 9999, 12, 31) && max.Hour == 23 && max.Tick == 9999999);
    check("range-taiwan", GetCalendarSupportedDateRange(4, &min, &max) && is(&min, 4, 1, 1, 1, 1));
    check("range-hebrew", GetCalendarSupportedDateRange(8, &min, &max) && is(&min, 8, 1, 5343, 4, 7) && is(&max, 8, 1, 5999, 13, 29));
    check("range-japan", GetCalendarSupportedDateRange(3, &min, &max) && is(&min, 3, 1, 1, 9, 8) && is(&max, 3, 5, 7981, 12, 31));
    check("range-hijri", GetCalendarSupportedDateRange(6, &min, &max) && is(&min, 6, 1, 1, 1, 1) && is(&max, 6, 1, 9666, 4, 3));
    check("range-no-calendar", FAILS(GetCalendarSupportedDateRange(13, &min, &max), ERROR_INVALID_PARAMETER));
    check("range-null", FAILS(GetCalendarSupportedDateRange(1, NULL, &max), ERROR_INVALID_PARAMETER));
}

static void adjustments(void) {
    FN(BOOL, AdjustCalendarDate, CalDate *, UINT, INT);
    CalDate c = {1, 1, 2024, 1, 31, 3, 23, 30};
    check("month", AdjustCalendarDate(&c, MonthUnit, 1) && is(&c, 1, 1, 2024, 2, 29) && c.Hour == 23);
    check("year", AdjustCalendarDate(&c, YearUnit, -1) && is(&c, 1, 1, 2023, 2, 28));
    check("week", AdjustCalendarDate(&c, WeekUnit, 2) && is(&c, 1, 1, 2023, 3, 14));
    check("day", AdjustCalendarDate(&c, DayUnit, -14) && is(&c, 1, 1, 2023, 2, 28));
    // It moves by no other unit, which is no error.
    for (UINT unit = HourUnit; unit <= TickUnit + 1; unit++) {
        char what[32];
        snprintf(what, sizeof what, "unit-%u", unit);
        check(what, FAILS(AdjustCalendarDate(&c, unit, 1), ERROR_SUCCESS) && is(&c, 1, 1, 2023, 2, 28));
    }
    check("era-unit", FAILS(AdjustCalendarDate(&c, EraUnit, 0), ERROR_SUCCESS));
    c.DayOfWeek++;
    check("adjust-wrong-day-of-week", FAILS(AdjustCalendarDate(&c, DayUnit, 1), ERROR_INVALID_PARAMETER));
    c = (CalDate){8, 1, 5784, 6, 30, 0};
    check("hebrew-month", AdjustCalendarDate(&c, MonthUnit, 1) && is(&c, 8, 1, 5784, 7, 29) && c.DayOfWeek == 1);
    check("hebrew-months", AdjustCalendarDate(&c, MonthUnit, 7) && is(&c, 8, 1, 5785, 1, 29));
    c = (CalDate){3, 4, 31, 4, 30, 2};
    check("era-change", AdjustCalendarDate(&c, DayUnit, 1) && is(&c, 3, 5, 1, 5, 1) && c.DayOfWeek == 3);
    CalDate last = {1, 1, 9999, 12, 31, 5}, kept = last;
    check("past-the-last-day", FAILS(AdjustCalendarDate(&last, DayUnit, 1), DATE_OUT_OF_RANGE) &&
                                   !memcmp(&last, &kept, sizeof last));
    check("adjust-null", FAILS(AdjustCalendarDate(NULL, DayUnit, 1), ERROR_INVALID_PARAMETER));
}

static void questions(void) {
    FN(UINT, GetCalendarDaysInMonth, CALID, UINT, UINT, UINT);
    FN(UINT, GetCalendarMonthsInYear, CALID, UINT, UINT);
    FN(BOOL, IsCalendarLeapYear, CALID, UINT, UINT);
    FN(BOOL, IsCalendarLeapMonth, CALID, UINT, UINT, UINT);
    FN(BOOL, IsCalendarLeapDay, CALID, UINT, UINT, UINT, UINT);
    FN(BOOL, CompareCalendarDates, const CalDate *, const CalDate *, INT *);
    FN(BOOL, GetCalendarDifferenceInDays, const CalDate *, const CalDate *, INT *);
    FN(DWORD, ConvertNLSDayOfWeekToWin32DayOfWeek, DWORD);
    // The month before the year.
    check("february", GetCalendarDaysInMonth(1, 2, 2024, 1) == 29 && GetCalendarDaysInMonth(1, 2, 2023, 1) == 28);
    check("japan-may", GetCalendarDaysInMonth(3, 5, 2, 5) == 31);
    check("ramadan", GetCalendarDaysInMonth(6, 9, 1445, 1) == 30 && GetCalendarDaysInMonth(6, 12, 1446, 1) == 29);
    check("months", GetCalendarMonthsInYear(8, 5784, 1) == 13 && GetCalendarMonthsInYear(8, 5785, 1) == 12);
    check("month-13", FAILS(GetCalendarDaysInMonth(1, 13, 2024, 1), ERROR_INVALID_PARAMETER));
    check("days-no-year", FAILS(GetCalendarDaysInMonth(8, 5784, 6, 1), DATE_OUT_OF_RANGE));
    check("months-no-era", FAILS(GetCalendarMonthsInYear(1, 2024, 2), ERROR_INVALID_PARAMETER));
    check("leap-year", IsCalendarLeapYear(1, 2024, 1) == TRUE && !IsCalendarLeapYear(1, 1900, 1));
    check("leap-year-thai", IsCalendarLeapYear(7, 2567, 1) == TRUE && !IsCalendarLeapYear(7, 2566, 1));
    check("leap-year-not", FAILS(IsCalendarLeapYear(1, 2023, 1), 0));
    check("leap-year-no-calendar", FAILS(IsCalendarLeapYear(99, 2024, 1), ERROR_INVALID_PARAMETER));
    check("leap-month", IsCalendarLeapMonth(8, 7, 5784, 1) == TRUE && !IsCalendarLeapMonth(8, 6, 5784, 1) &&
                            !IsCalendarLeapMonth(1, 2, 2024, 1));
    check("leap-month-no-year", FAILS(IsCalendarLeapMonth(8, 5784, 6, 1), DATE_OUT_OF_RANGE));
    // Whether the day is before the month or after it, the run does not show.
    observe("leap-day", IsCalendarLeapDay(1, 29, 2, 2024, 1));
    observe("leap-day-month-first", IsCalendarLeapDay(1, 2, 29, 2024, 1));
    check("leap-day-not", FAILS(IsCalendarLeapDay(1, 2, 2, 2024, 1), 0));
    check("leap-day-no-year", FAILS(IsCalendarLeapDay(8, 5784, 6, 30, 1), DATE_OUT_OF_RANGE));
    CalDate a = {1, 1, 2024, 2, 28, 3}, b = {1, 1, 2024, 3, 2, 6, 5}, later = a, other = {8, 1, 5784, 6, 19, 3};
    INT n = 77;
    later.Hour = 23;
    check("compare-earlier", CompareCalendarDates(&a, &b, &n) && n == -1);
    check("compare-later", CompareCalendarDates(&b, &a, &n) && n == 1);
    check("compare-same-day", CompareCalendarDates(&a, &later, &n) && n == 0);
    check("compare-other-calendar", FAILS(CompareCalendarDates(&a, &other, &n), ERROR_INVALID_PARAMETER));
    check("compare-null", FAILS(CompareCalendarDates(&a, NULL, &n), ERROR_INVALID_PARAMETER));
    check("difference", GetCalendarDifferenceInDays(&a, &b, &n) && n == 3);
    check("difference-back", GetCalendarDifferenceInDays(&b, &a, &n) && n == -3);
    check("difference-same-day", GetCalendarDifferenceInDays(&a, &later, &n) && n == 0);
    check("difference-other-calendar", FAILS(GetCalendarDifferenceInDays(&a, &other, &n), ERROR_INVALID_PARAMETER));
    check("difference-null", FAILS(GetCalendarDifferenceInDays(&a, &b, NULL), ERROR_INVALID_PARAMETER));
    check("nls-days", ConvertNLSDayOfWeekToWin32DayOfWeek(0) == 1 && ConvertNLSDayOfWeekToWin32DayOfWeek(6) == 0);
    SetLastError(0);
    check("nls-day-7", ConvertNLSDayOfWeekToWin32DayOfWeek(7) == (DWORD)-1 && GetLastError() == ERROR_INVALID_PARAMETER);
}

/// The call answers TRUE, not a length, with `want` in `buf`.
#define WRITES(call, want) (memset(buf, 0xAA, sizeof buf), (call) == TRUE && wcscmp(buf, want) == 0)

static void formats(void) {
    FN(int, GetCalendarDateFormatEx, const WCHAR *, DWORD, const CalDate *, const WCHAR *, WCHAR *, int);
    FN(int, GetCalendarDateFormat, LCID, DWORD, const CalDate *, const WCHAR *, WCHAR *, int);
    WCHAR buf[128];
    CalDate g = {1, 1, 2024, 2, 29, 4}, us = {2, 1, 2024, 2, 29, 4}, j = {3, 5, 6, 2, 29, 4}, h = {8, 1, 5784, 6, 20, 4};
#define EX(flags, date, fmt) GetCalendarDateFormatEx(L"en-US", flags, date, fmt, buf, 128)
    check("format-short", WRITES(EX(DATE_SHORTDATE | LOCALE_NOUSEROVERRIDE, &g, NULL), L"2/29/2024"));
    check("format-long", WRITES(EX(DATE_LONGDATE | LOCALE_NOUSEROVERRIDE, &g, NULL), L"Thursday, February 29, 2024"));
    check("format-year-month", WRITES(EX(DATE_YEARMONTH | LOCALE_NOUSEROVERRIDE, &g, NULL), L"February 2024"));
    check("format-default", WRITES(EX(LOCALE_NOUSEROVERRIDE, &g, NULL), L"2/29/2024"));
    check("format-picture", WRITES(EX(0, &g, L"yy-MM-dd 'day' ddd g"), L"24-02-29 day Thu A.D."));
    check("format-ltr", WRITES(EX(DATE_LTRREADING, &g, NULL), L"\x200e" L"2/\x200e" L"29/\x200e" L"2024"));
    check("format-rtl", WRITES(EX(DATE_RTLREADING, &g, NULL), L"\x200f" L"2/\x200f" L"29/\x200f" L"2024"));
    check("format-lcid", WRITES(GetCalendarDateFormat(0x409, 0, &g, L"d.M.yyyy", buf, 128), L"29.2.2024"));
    check("format-invariant", WRITES(GetCalendarDateFormatEx(L"", DATE_LONGDATE, &g, NULL, buf, 128),
                                     L"Thursday, 29 February 2024"));
    // The locale has the two Gregorian calendars and no other.
    observe("format-us", EX(0, &us, L"yyyy"));
    check("format-japan", FAILS(EX(0, &j, L"yyyy/M/d"), ERROR_INVALID_PARAMETER));
    check("format-hebrew", FAILS(EX(0, &h, NULL), ERROR_INVALID_PARAMETER));
    check("format-size", FAILS(GetCalendarDateFormatEx(L"en-US", 0, &g, L"yyyy", buf, 0), ERROR_INSUFFICIENT_BUFFER));
    check("format-small", FAILS(GetCalendarDateFormatEx(L"en-US", 0, &g, L"yyyy", buf, 4), ERROR_INSUFFICIENT_BUFFER));
    check("format-fits", WRITES(GetCalendarDateFormatEx(L"en-US", 0, &g, L"yyyy", buf, 5), L"2024"));
    check("format-unknown-flag", FAILS(EX(4, &g, NULL), ERROR_INVALID_FLAGS));
    EX(DATE_SHORTDATE | DATE_LONGDATE, &g, NULL);
    observe("format-two-kinds", GetLastError());
    EX(DATE_LONGDATE, &g, L"d");
    observe("format-flags-with-picture", GetLastError());
    SetLastError(0);
    observe("format-no-buffer", GetCalendarDateFormatEx(L"en-US", 0, &g, L"yyyy", NULL, 0));
    observe("format-no-buffer-error", GetLastError());
    check("format-null-date", FAILS(EX(0, NULL, L"d"), ERROR_INVALID_PARAMETER));
    // Run 52106714478 does otherwise with a locale "zz-zz-zz", without saying
    // what: minwine refuses every name that it has no data for.
    observe("format-no-locale", GetCalendarDateFormatEx(L"zz-zz-zz", 0, &g, L"d", buf, 128));
    // The date is looked at before the flags.
    g.DayOfWeek = 3;
    check("format-wrong-day-of-week", FAILS(EX(DATE_SHORTDATE | DATE_LONGDATE, &g, NULL), ERROR_INVALID_PARAMETER));
    g.Day = 31;
    check("format-no-day", FAILS(EX(0, &g, L"d"), ERROR_INVALID_PARAMETER));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    conversions();
    ranges();
    adjustments();
    questions();
    formats();
    printf("fails: %d\n", fails);
    return fails != 0;
}
