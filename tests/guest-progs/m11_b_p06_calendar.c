// level: crt
//
// M11, D1171, self-checking (D49, oracle = no): kernel32's calendar
// functions, by Learn's pages of the documented ones and the .NET calendars'
// rules. Wine has none of them. "observe" lines are inferred rules for a
// native run.
#include "m11_b_p06.h"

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
    const SYSTEMTIME st = {2001, 1, 5, 1, 13, 45, 30, 250};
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
            observe("monday", c.DayOfWeek);
            c.DayOfWeek = 77;
            check("update-day-of-week", UpdateCalendarDayOfWeek(&c) && c.DayOfWeek != 77 && c.DayOfWeek < 8);
        }
    }
    CalDate c = {1, 1, 2023, 2, 29}, out;
    SYSTEMTIME s, bad = {2023, 2, 0, 29}, early = {1600, 12, 0, 31};
    check("day-of-no-month", FAILS(ConvertCalDateTimeToSystemTime(&c, &s), ERROR_INVALID_PARAMETER));
    check("update-of-no-day", FAILS(UpdateCalendarDayOfWeek(&c), ERROR_INVALID_PARAMETER));
    c = (CalDate){99, 1, 2023, 2, 1};
    check("no-calendar", FAILS(ConvertCalDateTimeToSystemTime(&c, &s), ERROR_INVALID_PARAMETER));
    c = (CalDate){1, 1, 2023, 2, 1, 0, 24};
    check("no-hour", FAILS(ConvertCalDateTimeToSystemTime(&c, &s), ERROR_INVALID_PARAMETER));
    check("systemtime-bad", FAILS(ConvertSystemTimeToCalDateTime(&bad, 1, &out), ERROR_INVALID_PARAMETER));
    check("systemtime-early", FAILS(ConvertSystemTimeToCalDateTime(&early, 1, &out), ERROR_INVALID_PARAMETER));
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
    check("range-gregorian", GetCalendarSupportedDateRange(1, &min, &max) && is(&min, 1, 1, 1601, 1, 1));
    observe("gregorian-last-year", max.Year);
    check("range-taiwan", GetCalendarSupportedDateRange(4, &min, &max) && is(&min, 4, 1, 1, 1, 1));
    check("range-hebrew", GetCalendarSupportedDateRange(8, &min, &max));
    observe("hebrew-first-year", min.Year);
    observe("hebrew-last-year", max.Year);
    check("range-japan", GetCalendarSupportedDateRange(3, &min, &max) && min.Era == 1);
    observe("japan-first-month", min.Month);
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
    check("hour", AdjustCalendarDate(&c, HourUnit, 1) && is(&c, 1, 1, 2023, 3, 1) && c.Hour == 0 && c.Minute == 30);
    check("minute", AdjustCalendarDate(&c, MinuteUnit, -31) && is(&c, 1, 1, 2023, 2, 28) && c.Minute == 59);
    check("second", AdjustCalendarDate(&c, SecondUnit, 61) && is(&c, 1, 1, 2023, 3, 1) && c.Second == 1);
    check("tick", AdjustCalendarDate(&c, TickUnit, -10000001) && c.Day == 28 && c.Tick == 9999999 && c.Second == 59);
    c = (CalDate){8, 1, 5784, 5, 30};
    check("hebrew-months", AdjustCalendarDate(&c, MonthUnit, 9) && is(&c, 8, 1, 5785, 1, 30));
    c = (CalDate){3, 4, 31, 4, 30};
    check("era-change", AdjustCalendarDate(&c, DayUnit, 1) && is(&c, 3, 5, 1, 5, 1));
    CalDate last = {1, 1, 9999, 12, 31}, kept = last;
    observe("past-the-last-day", AdjustCalendarDate(&last, DayUnit, 1));
    CalDate first = {1, 1, 1601, 1, 1};
    kept = first;
    check("before-1601", FAILS(AdjustCalendarDate(&first, DayUnit, -1), ERROR_INVALID_PARAMETER) &&
                             !memcmp(&first, &kept, sizeof first));
    check("unit-9", FAILS(AdjustCalendarDate(&first, 9, 1), ERROR_INVALID_PARAMETER));
    check("adjust-null", FAILS(AdjustCalendarDate(NULL, DayUnit, 1), ERROR_INVALID_PARAMETER));
    observe("era-unit", AdjustCalendarDate(&first, EraUnit, 0));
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
    check("february", GetCalendarDaysInMonth(1, 2024, 2, 1) == 29 && GetCalendarDaysInMonth(1, 2023, 2, 1) == 28);
    check("ramadan", GetCalendarDaysInMonth(6, 1445, 9, 1) == 30 && GetCalendarDaysInMonth(6, 1446, 12, 1) == 29);
    check("months", GetCalendarMonthsInYear(8, 5784, 1) == 13 && GetCalendarMonthsInYear(8, 5785, 1) == 12);
    check("month-13", FAILS(GetCalendarDaysInMonth(1, 2024, 13, 1), ERROR_INVALID_PARAMETER));
    check("months-no-era", FAILS(GetCalendarMonthsInYear(1, 2024, 2), ERROR_INVALID_PARAMETER));
    check("leap-year", IsCalendarLeapYear(1, 2024, 1) == TRUE && !IsCalendarLeapYear(1, 1900, 1));
    check("leap-year-thai", IsCalendarLeapYear(7, 2567, 1) == TRUE && !IsCalendarLeapYear(7, 2566, 1));
    check("leap-year-not", FAILS(IsCalendarLeapYear(1, 2023, 1), 0));
    check("leap-year-no-calendar", FAILS(IsCalendarLeapYear(99, 2024, 1), ERROR_INVALID_PARAMETER));
    check("leap-month", IsCalendarLeapMonth(8, 5784, 7, 1) == TRUE && !IsCalendarLeapMonth(8, 5784, 6, 1) &&
                            !IsCalendarLeapMonth(1, 2024, 2, 1));
    check("leap-day", IsCalendarLeapDay(1, 2024, 2, 29, 1) == TRUE && !IsCalendarLeapDay(1, 2024, 2, 28, 1) &&
                          IsCalendarLeapDay(6, 1445, 12, 30, 1) == TRUE);
    check("leap-day-no-day", FAILS(IsCalendarLeapDay(1, 2023, 2, 29, 1), ERROR_INVALID_PARAMETER));
    // The same day in two calendars, then a day later.
    CalDate a = {1, 1, 2001, 1, 1}, b = {8, 1, 5761, 4, 6}, c = {6, 1, 1421, 10, 7};
    INT n = 77;
    check("compare-same", CompareCalendarDates(&a, &b, &n) && n == 0);
    check("compare-later", CompareCalendarDates(&a, &c, &n) && n != 0);
    observe("compare-earlier-first", n);
    check("compare-bad", FAILS(CompareCalendarDates(&a, NULL, &n), ERROR_INVALID_PARAMETER));
    CalDate d = {1, 1, 2000, 1, 1, 0, 23};
    check("difference", GetCalendarDifferenceInDays(&d, &a, &n) && (n == 366 || n == -366));
    observe("difference-later-second", n);
    check("difference-bad", FAILS(GetCalendarDifferenceInDays(&a, &d, NULL), ERROR_INVALID_PARAMETER));
    observe("nls-day-0", ConvertNLSDayOfWeekToWin32DayOfWeek(0));
    observe("nls-day-6", ConvertNLSDayOfWeekToWin32DayOfWeek(6));
}

static void formats(void) {
    FN(int, GetCalendarDateFormatEx, const WCHAR *, DWORD, const CalDate *, const WCHAR *, WCHAR *, int);
    FN(int, GetCalendarDateFormat, LCID, DWORD, const CalDate *, const WCHAR *, WCHAR *, int);
    WCHAR buf[128];
    CalDate g = {1, 1, 2024, 2, 29}, j = {3, 5, 6, 2, 29}, h = {8, 1, 5784, 6, 20}, i = {6, 1, 1445, 9, 1};
#define EX(flags, date, fmt) GetCalendarDateFormatEx(L"en-US", flags, date, fmt, buf, 128)
    check("format-short", TEXT_IS(EX(DATE_SHORTDATE | LOCALE_NOUSEROVERRIDE, &g, NULL), L"2/29/2024"));
    check("format-long", TEXT_IS(EX(DATE_LONGDATE | LOCALE_NOUSEROVERRIDE, &g, NULL), L"Thursday, February 29, 2024"));
    check("format-year-month", TEXT_IS(EX(DATE_YEARMONTH | LOCALE_NOUSEROVERRIDE, &g, NULL), L"February 2024"));
    check("format-default", TEXT_IS(EX(LOCALE_NOUSEROVERRIDE, &g, NULL), L"2/29/2024"));
    check("format-picture", TEXT_IS(EX(0, &g, L"yy-MM-dd 'day' ddd"), L"24-02-29 day Thu"));
    // Learn: a one-digit year has a leading zero.
    check("format-japan", TEXT_IS(EX(0, &j, L"yyyy/M/d"), L"06/2/29"));
    check("format-lcid", TEXT_IS(GetCalendarDateFormat(0x409, 0, &g, L"d.M.yyyy", buf, 128), L"29.2.2024"));
    check("format-invariant", TEXT_IS(GetCalendarDateFormatEx(L"", DATE_LONGDATE, &g, NULL, buf, 128),
                                      L"Thursday, 29 February 2024"));
    check("format-size", GetCalendarDateFormatEx(L"en-US", 0, &g, L"yyyy", NULL, 0) == 5);
    check("format-small", FAILS(GetCalendarDateFormatEx(L"en-US", 0, &g, L"yyyy", buf, 4), ERROR_INSUFFICIENT_BUFFER));
    check("format-two-kinds", FAILS(EX(DATE_SHORTDATE | DATE_LONGDATE, &g, NULL), ERROR_INVALID_FLAGS));
    check("format-flags-with-picture", FAILS(EX(DATE_LONGDATE, &g, L"d"), ERROR_INVALID_FLAGS));
    check("format-unknown-flag", FAILS(EX(0x4000, &g, NULL), ERROR_INVALID_FLAGS));
    check("format-null-date", FAILS(EX(0, NULL, L"d"), ERROR_INVALID_PARAMETER));
    check("format-no-locale", FAILS(GetCalendarDateFormatEx(L"zz-zz-zz", 0, &g, L"d", buf, 128), ERROR_INVALID_PARAMETER));
    g.Day = 31;
    check("format-no-day", FAILS(EX(0, &g, L"d"), ERROR_INVALID_PARAMETER));
    EX(0, &j, L"gg y");
    observe_text("japan-era", buf);
    EX(0, &h, L"d MMMM yyyy|MMM|gg");
    observe_text("hebrew-names", buf);
    EX(0, &i, L"d MMMM yyyy|MMM|gg");
    observe_text("hijri-names", buf);
}

int main(void) {
    conversions();
    ranges();
    adjustments();
    questions();
    formats();
    printf("fails: %d\n", fails);
    return fails != 0;
}
