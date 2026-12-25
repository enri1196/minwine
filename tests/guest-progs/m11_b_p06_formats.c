// level: crt
//
// M11, D1279, D1280, self-checking (D49, oracle = no: Wine's lists of formats and
// its errors are its own): calendar information, the enumerations of
// calendars, dates and times, and durations, by Learn's pages, for English
// (United States) and the invariant locale. "observe" lines are inferred
// rules for a native run.
#include "m11_b_p06.h"

#ifndef DATE_MONTHDAY
#define DATE_MONTHDAY 0x80
#endif

static WCHAR buf[128];
static char bytes[256];

// What an enumeration passed: its texts with a '|' after each.
static struct {
    WCHAR texts[1024];
    int calls, stop_after, wrong;
    LPARAM parameter;
} seen;

static BOOL note(const WCHAR *text) {
    wcscat(seen.texts, text);
    wcscat(seen.texts, L"|");
    return ++seen.calls != seen.stop_after;
}

static BOOL note_a(const char *text) {
    WCHAR wide[128];
    MultiByteToWideChar(1252, 0, text, -1, wide, 128);
    return note(wide);
}

static void restart(int stop_after) {
    memset(&seen, 0, sizeof seen);
    seen.stop_after = stop_after;
    seen.parameter = 0x1234567;
}

static BOOL CALLBACK text_w(LPWSTR text) { return note(text); }
static BOOL CALLBACK text_a(LPSTR text) { return note_a(text); }
static BOOL CALLBACK calendar_w(LPWSTR text, CALID calendar) {
    seen.wrong += calendar != CAL_GREGORIAN;
    return note(text);
}
static BOOL CALLBACK calendar_a(LPSTR text, CALID calendar) {
    seen.wrong += calendar != CAL_GREGORIAN;
    return note_a(text);
}
static BOOL CALLBACK calendar_ex(LPWSTR text, CALID calendar, LPWSTR reserved, LPARAM parameter) {
    seen.wrong += calendar != CAL_GREGORIAN || reserved || parameter != seen.parameter;
    return note(text);
}
static BOOL CALLBACK date_ex(LPWSTR text, CALID calendar, LPARAM parameter) {
    seen.wrong += calendar != CAL_GREGORIAN || parameter != seen.parameter;
    return note(text);
}
static BOOL CALLBACK time_ex(LPWSTR text, LPARAM parameter) {
    seen.wrong += parameter != seen.parameter;
    return note(text);
}

/// The enumeration `call` succeeds and starts with `first`, right in every
/// argument.
#define LISTS(call, first) (restart(0), (call) && !seen.wrong && !wcsncmp(seen.texts, first L"|", wcslen(first) + 1))

static void dates(void) {
    FN(BOOL, EnumDateFormatsW, DATEFMT_ENUMPROCW, LCID, DWORD);
    FN(BOOL, EnumDateFormatsA, DATEFMT_ENUMPROCA, LCID, DWORD);
    FN(BOOL, EnumDateFormatsExW, DATEFMT_ENUMPROCEXW, LCID, DWORD);
    FN(BOOL, EnumDateFormatsExA, DATEFMT_ENUMPROCEXA, LCID, DWORD);
    FN(BOOL, EnumDateFormatsExEx, DATEFMT_ENUMPROCEXEX, LPCWSTR, DWORD, LPARAM);
    check("short-dates", LISTS(EnumDateFormatsW(text_w, 0x409, DATE_SHORTDATE), L"M/d/yyyy"));
    observe_text("short-dates", seen.texts);
    check("short-dates-a", LISTS(EnumDateFormatsA(text_a, 0x409, DATE_SHORTDATE), L"M/d/yyyy"));
    check("long-dates", LISTS(EnumDateFormatsExW(calendar_w, 0x409, DATE_LONGDATE), L"dddd, MMMM d, yyyy"));
    observe_text("long-dates", seen.texts);
    check("long-dates-a", LISTS(EnumDateFormatsExA(calendar_a, 0x409, DATE_LONGDATE), L"dddd, MMMM d, yyyy"));
    check("year-months", LISTS(EnumDateFormatsExEx(date_ex, L"en-US", DATE_YEARMONTH, 0x1234567), L"MMMM yyyy"));
    check("month-days", LISTS(EnumDateFormatsExEx(date_ex, NULL, DATE_MONTHDAY, 0x1234567), L"MMMM d"));
    check("invariant-dates", LISTS(EnumDateFormatsExEx(date_ex, L"", DATE_SHORTDATE, 0x1234567), L"MM/dd/yyyy"));
    observe_text("invariant-dates", seen.texts);
    restart(1);
    check("dates-stop", EnumDateFormatsW(text_w, 0x409, DATE_SHORTDATE) && seen.calls == 1);
    restart(0);
    observe("dates-no-kind", EnumDateFormatsW(text_w, 0x409, 0) ? seen.calls : -(int)GetLastError());
    check("dates-two-kinds",
          FAILS(EnumDateFormatsW(text_w, 0x409, DATE_SHORTDATE | DATE_LONGDATE), ERROR_INVALID_FLAGS));
    check("dates-no-callback", FAILS(EnumDateFormatsW(NULL, 0x409, DATE_SHORTDATE), ERROR_INVALID_PARAMETER));
    check("dates-a-no-callback", FAILS(EnumDateFormatsA(NULL, 0x409, DATE_SHORTDATE), ERROR_INVALID_PARAMETER));
    check("dates-no-locale", FAILS(EnumDateFormatsA(text_a, 0xffff, DATE_SHORTDATE), ERROR_INVALID_PARAMETER));
}

static void times(void) {
    FN(BOOL, EnumTimeFormatsW, TIMEFMT_ENUMPROCW, LCID, DWORD);
    FN(BOOL, EnumTimeFormatsA, TIMEFMT_ENUMPROCA, LCID, DWORD);
    FN(BOOL, EnumTimeFormatsEx, TIMEFMT_ENUMPROCEX, LPCWSTR, DWORD, LPARAM);
    check("times", LISTS(EnumTimeFormatsW(text_w, 0x409, 0), L"h:mm:ss tt"));
    observe_text("times", seen.texts);
    check("times-a", LISTS(EnumTimeFormatsA(text_a, 0x409, 0), L"h:mm:ss tt"));
    check("short-times", LISTS(EnumTimeFormatsEx(time_ex, L"en-US", TIME_NOSECONDS, 0x1234567), L"h:mm tt"));
    observe_text("short-times", seen.texts);
    check("invariant-times", LISTS(EnumTimeFormatsEx(time_ex, L"", 0, 0x1234567), L"HH:mm:ss"));
    restart(1);
    check("times-stop", EnumTimeFormatsA(text_a, 0x409, 0) && seen.calls == 1);
    check("times-a-no-seconds", FAILS(EnumTimeFormatsA(text_a, 0x409, TIME_NOSECONDS), ERROR_INVALID_FLAGS));
    check("times-flags", FAILS(EnumTimeFormatsW(text_w, 0x409, 0x1000), ERROR_INVALID_FLAGS));
    check("times-no-callback", FAILS(EnumTimeFormatsEx(NULL, L"en-US", 0, 0), ERROR_INVALID_PARAMETER));
}

static void calendars(void) {
    FN(BOOL, EnumCalendarInfoA, CALINFO_ENUMPROCA, LCID, CALID, CALTYPE);
    FN(BOOL, EnumCalendarInfoExA, CALINFO_ENUMPROCEXA, LCID, CALID, CALTYPE);
    FN(BOOL, EnumCalendarInfoExEx, CALINFO_ENUMPROCEXEX, LPCWSTR, CALID, LPCWSTR, CALTYPE, LPARAM);
    const CALID all = ENUM_ALL_CALENDARS;
    check("calendars", LISTS(EnumCalendarInfoExEx(calendar_ex, L"en-US", all, NULL, CAL_SDAYNAME1, 0x1234567), L"Monday"));
    check("calendars-a", LISTS(EnumCalendarInfoA(text_a, 0x409, all, CAL_SMONTHNAME2), L"February"));
    check("calendars-ex-a", LISTS(EnumCalendarInfoExA(calendar_a, 0x409, 1, CAL_ICALINTVALUE), L"1"));
    check("calendars-reserved",
          FAILS(EnumCalendarInfoExEx(calendar_ex, L"en-US", 1, L"x", CAL_SDAYNAME1, 0), ERROR_INVALID_PARAMETER));
    check("calendars-no-callback", FAILS(EnumCalendarInfoA(NULL, 0x409, 1, CAL_SDAYNAME1), ERROR_INVALID_PARAMETER));
    check("calendars-no-locale", FAILS(EnumCalendarInfoA(text_a, 0xffff, 1, 1), ERROR_INVALID_PARAMETER));
}

static void information(void) {
    FN(int, GetCalendarInfoW, LCID, CALID, CALTYPE, LPWSTR, int, LPDWORD);
    FN(int, GetCalendarInfoA, LCID, CALID, CALTYPE, LPSTR, int, LPDWORD);
    FN(int, GetCalendarInfoEx, LPCWSTR, CALID, LPCWSTR, CALTYPE, LPWSTR, int, LPDWORD);
    DWORD n = 0;
    check("info-day", TEXT_IS(GetCalendarInfoW(0x409, 1, CAL_SABBREVDAYNAME3, buf, 128, NULL), L"Wed"));
    check("info-shortest-day", TEXT_IS(GetCalendarInfoW(0x409, 1, CAL_SSHORTESTDAYNAME7, buf, 128, NULL), L"Su"));
    check("info-month", TEXT_IS(GetCalendarInfoEx(NULL, 1, NULL, CAL_SMONTHNAME12, buf, 128, NULL), L"December"));
    check("info-month-13", TEXT_IS(GetCalendarInfoEx(NULL, 1, NULL, CAL_SMONTHNAME13, buf, 128, NULL), L""));
    check("info-genitive", TEXT_IS(GetCalendarInfoW(0x409, 1, CAL_SMONTHNAME5 | CAL_RETURN_GENITIVE_NAMES, buf, 128, NULL), L"May"));
    check("info-short-date", TEXT_IS(GetCalendarInfoEx(L"", 1, NULL, CAL_SSHORTDATE, buf, 128, NULL), L"MM/dd/yyyy"));
    check("info-size", GetCalendarInfoW(0x409, 1, CAL_SDAYNAME1, NULL, 0, NULL) == 7);
    check("info-size-a", GetCalendarInfoA(0x409, 1, CAL_SDAYNAME1, NULL, 0, NULL) == 7);
    check("info-a", GetCalendarInfoA(0x409, 1, CAL_SLONGDATE, bytes, 256, NULL) == 19 && !strcmp(bytes, "dddd, MMMM d, yyyy"));
    const CALTYPE number = CAL_ICALINTVALUE | CAL_RETURN_NUMBER;
    check("info-number", GetCalendarInfoW(0x409, 1, number, NULL, 0, &n) == 2 && n == 1);
    n = 0;
    check("info-number-a", GetCalendarInfoA(0x409, 1, number, NULL, 0, &n) == 4 && n == 1);
    static const CALID ids[] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 23};
    for (unsigned i = 0; i < sizeof ids / sizeof *ids; i++) {
        char what[32];
        n = 0;
        int r = GetCalendarInfoW(0x409, ids[i], CAL_ITWODIGITYEARMAX | CAL_NOUSEROVERRIDE | CAL_RETURN_NUMBER, NULL, 0, &n);
        snprintf(what, sizeof what, "two-digit-max-%lu", ids[i]);
        observe(what, r ? (long long)n : -(long long)GetLastError());
        if (ids[i] == 3 || ids[i] == 4)
            check(what, r == 2 && n == 99);
    }
    check("info-small", FAILS(GetCalendarInfoW(0x409, 1, CAL_SDAYNAME1, buf, 6, NULL), ERROR_INSUFFICIENT_BUFFER));
    check("info-small-a", FAILS(GetCalendarInfoA(0x409, 1, CAL_SDAYNAME1, bytes, 6, NULL), ERROR_INSUFFICIENT_BUFFER));
    check("info-no-buffer", FAILS(GetCalendarInfoW(0x409, 1, CAL_SDAYNAME1, NULL, 6, NULL), ERROR_INVALID_PARAMETER));
    check("info-both", FAILS(GetCalendarInfoW(0x409, 1, number, buf, 128, &n), ERROR_INVALID_PARAMETER));
    check("info-no-value", FAILS(GetCalendarInfoW(0x409, 1, number, NULL, 0, NULL), ERROR_INVALID_PARAMETER));
    check("info-name-as-number", FAILS(GetCalendarInfoW(0x409, 1, CAL_SDAYNAME1 | CAL_RETURN_NUMBER, NULL, 0, &n), ERROR_INVALID_FLAGS));
    check("info-no-type", FAILS(GetCalendarInfoW(0x409, 1, 0x7f, buf, 128, NULL), ERROR_INVALID_FLAGS));
    check("info-no-calendar", FAILS(GetCalendarInfoW(0x409, 99, CAL_ICALINTVALUE, buf, 128, NULL), ERROR_INVALID_PARAMETER));
    check("info-no-locale", FAILS(GetCalendarInfoEx(L"no-such-locale", 1, NULL, 1, buf, 128, NULL), ERROR_INVALID_PARAMETER));
    check("info-reserved", FAILS(GetCalendarInfoEx(L"en-US", 1, L"x", 1, buf, 128, NULL), ERROR_INVALID_PARAMETER));
}

static void durations(void) {
    FN(int, GetDurationFormat, LCID, DWORD, const SYSTEMTIME *, ULONGLONG, LPCWSTR, LPWSTR, int);
    FN(int, GetDurationFormatEx, LPCWSTR, DWORD, const SYSTEMTIME *, ULONGLONG, LPCWSTR, LPWSTR, int);
    const ULONGLONG second = 10000000, value = (26 * 3600 + 3 * 60 + 7) * second + 1234567;
    const SYSTEMTIME st = {0, 0, 0, 2, 5, 6, 7, 80};
    check("duration", TEXT_IS(GetDurationFormatEx(L"en-US", 0, NULL, value, L"d:hh:mm:ss", buf, 128), L"1:02:03:07"));
    check("duration-hours", TEXT_IS(GetDurationFormatEx(L"en-US", 0, NULL, value, L"h'h 'm'm'", buf, 128), L"26h 3m"));
    check("duration-fraction", TEXT_IS(GetDurationFormat(0x409, 0, NULL, value, L"ss.fff", buf, 128), L"93787.123"));
    check("duration-systemtime", TEXT_IS(GetDurationFormat(0x409, 0, &st, value, L"d hh:mm:ss.ff", buf, 128), L"2 05:06:07.08"));
    check("duration-default", TEXT_IS(GetDurationFormatEx(NULL, 0, NULL, value, NULL, buf, 128), L"26:03:07"));
    check("duration-zero", TEXT_IS(GetDurationFormatEx(NULL, LOCALE_NOUSEROVERRIDE, NULL, 0, NULL, buf, 128), L"0:00:00"));
    check("duration-size", GetDurationFormatEx(NULL, 0, NULL, 0, NULL, NULL, 0) == 8);
    check("duration-small", FAILS(GetDurationFormatEx(NULL, 0, NULL, 0, NULL, buf, 7), ERROR_INSUFFICIENT_BUFFER));
    check("duration-flags", FAILS(GetDurationFormatEx(NULL, 1, NULL, 0, NULL, buf, 128), ERROR_INVALID_PARAMETER));
    check("duration-format-and-flag",
          FAILS(GetDurationFormatEx(NULL, LOCALE_NOUSEROVERRIDE, NULL, 0, L"h", buf, 128), ERROR_INVALID_PARAMETER));
    check("duration-no-locale", FAILS(GetDurationFormat(0xffff, 0, NULL, 0, NULL, buf, 128), ERROR_INVALID_PARAMETER));
    check("duration-no-buffer", FAILS(GetDurationFormatEx(NULL, 0, NULL, 0, NULL, NULL, 5), ERROR_INVALID_PARAMETER));
}

int main(void) {
    dates();
    times();
    calendars();
    information();
    durations();
    printf("failures: %d\n", fails);
    return fails != 0;
}
