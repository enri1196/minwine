// level: crt
//
// M11 (D1329): msvcrt's clock, calendar and time zone
// (tests/conformance/m11_b_p19_time). The scenarios are written from
// Microsoft Learn's pages of the functions and the calendar's own arithmetic,
// not from another implementation's tests.
//
//   default.*  the zone's variables before _tzset (Learn, "_tzset")
//   zone.*     TZ of three shapes; the variables and the names
//   utc.*      gmtime, mktime's inverse without a zone, the ends of both widths
//   local.*    localtime around the two changes of a year with daylight time
//   make.*     mktime completes and normalises
//   text.*     asctime, ctime and the wide ones; 26 characters, the
//              day with a leading zero (Learn, "asctime", Visual Studio 2012)
//   now.*      the clock's functions agree with each other
//   set.*      _setsystime of the time it is: 0 with the right to set the clock
//              (an administrator's, run 52106714478), else the documented error
//   names.*    _Getdays, _Getmonths, _Gettnames and the formats over them;
//              their text is inferred (no documentation), so is _Gettnames
//              being opaque
//   old.*      where msvcrt differs from ucrtbase, known only from Wine: the
//              block of _Gettnames and a block of the program's own, strftime
//              without a tm, asctime of a day or year there is not, what _tzset
//              leaves in _daylight and _dstbias
//   write.*    a value the program stores in _timezone counts
#ifdef _WIN64
typedef long long T;
#else
typedef long T;
#endif
#define FUNCTIONS \
    X(int *, _errno, (void)) X(int, _putenv, (const char *)) X(void, _tzset, (void)) X(void, free, (void *)) \
    X(T, time, (T *)) X(long, _time32, (long *)) X(long long, _time64, (long long *)) \
    X(struct tm *, gmtime, (const T *)) X(struct tm *, _gmtime32, (const long *)) \
    X(struct tm *, _gmtime64, (const long long *)) \
    X(struct tm *, localtime, (const T *)) X(struct tm *, _localtime32, (const long *)) \
    X(struct tm *, _localtime64, (const long long *)) \
    X(T, mktime, (struct tm *)) X(long, _mktime32, (struct tm *)) X(long long, _mktime64, (struct tm *)) \
    X(T, _mkgmtime, (struct tm *)) X(long long, _mkgmtime64, (struct tm *)) \
    X(double, difftime, (T, T)) X(double, _difftime32, (long, long)) \
    X(char *, asctime, (const struct tm *)) X(wchar_t *, _wasctime, (const struct tm *)) \
    X(char *, ctime, (const T *)) X(char *, _ctime32, (const long *)) X(char *, _ctime64, (const long long *)) \
    X(wchar_t *, _wctime, (const T *)) X(wchar_t *, _wctime32, (const long *)) \
    X(wchar_t *, _wctime64, (const long long *)) \
    X(void, _ftime, (void *)) X(void, _ftime32, (void *)) X(void, _ftime64, (void *)) \
    X(int, _ftime32_s, (void *)) X(int, _ftime64_s, (void *)) \
    X(unsigned, _getsystime, (struct tm *)) X(unsigned, _setsystime, (struct tm *, unsigned)) \
    X(char *, _Getdays, (void)) X(char *, _Getmonths, (void)) X(void *, _Gettnames, (void)) \
    X(wchar_t *, _W_Getdays, (void)) X(wchar_t *, _W_Getmonths, (void)) X(void *, _W_Gettnames, (void)) \
    X(size_t, strftime, (char *, size_t, const char *, const struct tm *)) \
    X(size_t, wcsftime, (wchar_t *, size_t, const wchar_t *, const struct tm *)) \
    X(size_t, _Strftime, (char *, size_t, const char *, const struct tm *, void *)) \
    X(size_t, _Wcsftime, (wchar_t *, size_t, const wchar_t *, const struct tm *, void *)) \
    X(wchar_t *, _wstrdate, (wchar_t *)) X(wchar_t *, _wstrtime, (wchar_t *))
#include <windows.h>
#include <errno.h>
#include <time.h>
// p_time's type would have the C library's name.
#define time_t time_function_t
#include "m11_b_p19.h"

struct timeb32 { long time; unsigned short millitm; short timezone, dstflag; };
struct timeb64 { long long time; unsigned short millitm; short timezone, dstflag; };

static long *p_timezone, *p_dstbias;
static int *p_daylight;
static char **p_tzname;

static const char *show(const struct tm *t) {
    static char ring[4][96];
    static int at;
    char *out = ring[at++ & 3];
    if (!t) return "(null)";
    sprintf(out, "%d-%02d-%02d %02d:%02d:%02d wday %d yday %d dst %d", t->tm_year + 1900, t->tm_mon + 1, t->tm_mday,
            t->tm_hour, t->tm_min, t->tm_sec, t->tm_wday, t->tm_yday, t->tm_isdst);
    return out;
}

static void zone(const char *name, long timezone, int daylight, const char *standard, const char *summer) {
    char line[64];
    sprintf(line, "%s.timezone", name);
    check(line, *p_timezone, timezone);
    sprintf(line, "%s.daylight", name);
    check(line, !!*p_daylight, daylight);
    sprintf(line, "%s.name0", name);
    text(line, p_tzname[0], standard);
    sprintf(line, "%s.name1", name);
    text(line, p_tzname[1], summer);
}

static void set_zone(const char *tz) {
    p__putenv(tz);
    p__tzset();
}

static struct tm make(int y, int mo, int d, int h, int mi, int s, int dst) {
    struct tm t = {0};
    t.tm_year = y - 1900, t.tm_mon = mo - 1, t.tm_mday = d, t.tm_hour = h, t.tm_min = mi, t.tm_sec = s;
    t.tm_isdst = dst;
    t.tm_wday = t.tm_yday = -1;
    return t;
}

static void utc(void) {
    static const struct { long at; const char *want; } points[] = {
        {0, "1970-01-01 00:00:00 wday 4 yday 0 dst 0"},
        {86399, "1970-01-01 23:59:59 wday 4 yday 0 dst 0"},
        {951782400, "2000-02-29 00:00:00 wday 2 yday 59 dst 0"},
        {1230768000, "2009-01-01 00:00:00 wday 4 yday 0 dst 0"},
        {2147471999, "2038-01-18 23:59:59 wday 1 yday 17 dst 0"},
    };
    for (int i = 0; i < 5; i++) {
        T t = points[i].at;
        long narrow = points[i].at;
        long long wide_ = points[i].at;
        text("utc.gmtime", show(p_gmtime(&t)), points[i].want);
        text("utc.gmtime32", show(p__gmtime32(&narrow)), points[i].want);
        struct tm back = *p__gmtime64(&wide_);
        text("utc.gmtime64", show(&back), points[i].want);
        check("utc.mkgmtime", p__mkgmtime(&back), points[i].at);
        check("utc.mkgmtime64", p__mkgmtime64(&back), points[i].at);
    }
    long long at = 32535215999LL; // 23:59:59 December 31, 3000 UTC
    text("utc.last", show(p__gmtime64(&at)), "3000-12-31 23:59:59 wday 3 yday 364 dst 0");
    at = -1;
    // msvcrt converts the second before 1970 (run 52106714478), and calls that day a Thursday (run C13).
    ERR("utc.before", p__gmtime64(&at) != 0, 1, 0);
    text("utc.before.text", show(p__gmtime64(&at)), "1969-12-31 23:59:59 wday 4 yday 364 dst 0");
    long early = -1;
    ERR("utc.before32", p__gmtime32(&early) != 0, 1, 0);
    at = -86400;
    ERR("utc.day-before", p__gmtime64(&at) != 0, 0, EINVAL); // inferred: 12 hours at most
    ERR("utc.null", p_gmtime(0) != 0, 0, EINVAL);
    ERR("utc.mkgmtime-null", p__mkgmtime64(0), -1, EINVAL);
    check("utc.difftime", (long long)p_difftime(100, 40), 60);
    check("utc.difftime32", (long long)p__difftime32(2000000000, 5), 1999999995);
}

static void local(void) {
    // The United States' rules since 2007: from 02:00 on the second Sunday of
    // March to 02:00 on the first of November.
    static const struct { long at; const char *want; } points[] = {
        {1173596399, "2007-03-11 01:59:59 wday 0 yday 69 dst 0"},
        {1173596400, "2007-03-11 03:00:00 wday 0 yday 69 dst 1"},
        {1194155999, "2007-11-04 01:59:59 wday 0 yday 307 dst 1"},
        {1194156000, "2007-11-04 01:00:00 wday 0 yday 307 dst 0"},
    };
    set_zone("TZ=EST5EDT");
    for (int i = 0; i < 4; i++) {
        T t = points[i].at;
        long narrow = points[i].at;
        long long wide_ = points[i].at;
        text("local.localtime", show(p_localtime(&t)), points[i].want);
        text("local.localtime32", show(p__localtime32(&narrow)), points[i].want);
        struct tm back = *p__localtime64(&wide_);
        text("local.localtime64", show(&back), points[i].want);
        check("local.mktime", p_mktime(&back), points[i].at);
        check("local.mktime32", p__mktime32(&back), points[i].at);
        check("local.mktime64", p__mktime64(&back), points[i].at);
    }
    // -1 lets mktime find out (Learn, "mktime").
    struct tm t = make(2007, 7, 4, 12, 0, 0, -1);
    check("local.july", p__mktime64(&t), 1183564800);
    check("local.july.dst", t.tm_isdst, 1);
    t = make(2007, 1, 4, 12, 0, 0, -1);
    check("local.january", p__mktime64(&t), 1167930000);
    check("local.january.dst", t.tm_isdst, 0);
}

static void making(void) {
    set_zone("TZ=UTC0");
    struct tm t = make(2023, 14, 0, 25, -1, 61, 0); // month 14, day 0, 25:-1:61
    check("make.value", p_mktime(&t), 1706749201); // February 1, 2024 01:00:01
    text("make.fields", show(&t), "2024-02-01 01:00:01 wday 4 yday 31 dst 0");
    // Learn: the last second of _mktime32 is that of January 18, 2038. msvcrt takes
    // the next one too (run 52106714478).
    t = make(2038, 1, 18, 23, 59, 59, 0);
    check("make.last32", p__mktime32(&t), 2147471999);
    t = make(2038, 1, 19, 0, 0, 0, 0);
    check("make.past32", p__mktime32(&t), 2147472000);
    t = make(2038, 1, 19, 3, 14, 8, 0);
    check("make.past32-as-64", p__mktime64(&t), 2147483648LL);
    t = make(1960, 1, 1, 0, 0, 0, 0);
    check("make.1960", p__mktime64(&t), -1);
    ERR("make.null", p__mktime64(0), -1, EINVAL);
}

static void texts(void) {
    struct tm t = make(1994, 2, 7, 5, 4, 9, 0);
    t.tm_wday = 1, t.tm_yday = 37;
    text("text.asctime", p_asctime(&t), "Mon Feb 07 05:04:09 1994\n");
    wide("text.wasctime", p__wasctime(&t), L"Mon Feb 07 05:04:09 1994\n");
    ERR("text.asctime-null", p_asctime(0) != 0, 0, EINVAL);
    ERR("text.wasctime-null", p__wasctime(0) != 0, 0, EINVAL);
    T at = 1000000000;
    long narrow = 1000000000;
    long long wide_ = 4102444800LL; // January 1, 2100
    text("text.ctime", p_ctime(&at), "Sun Sep 09 01:46:40 2001\n");
    text("text.ctime32", p__ctime32(&narrow), "Sun Sep 09 01:46:40 2001\n");
    text("text.ctime64", p__ctime64(&wide_), "Fri Jan 01 00:00:00 2100\n");
    wide("text.wctime", p__wctime(&at), L"Sun Sep 09 01:46:40 2001\n");
    wide("text.wctime32", p__wctime32(&narrow), L"Sun Sep 09 01:46:40 2001\n");
    wide("text.wctime64", p__wctime64(&wide_), L"Fri Jan 01 00:00:00 2100\n");
    yes("text.one-buffer", p_ctime(&at) == p_asctime(&t)); // Learn, "ctime"
    narrow = -1;
    ERR("text.ctime32-negative", p__ctime32(&narrow) != 0, 0, EINVAL);
    ERR("text.wctime64-null", p__wctime64(0) != 0, 0, EINVAL);
}

static void now(void) {
    set_zone("TZ=EST5EDT");
    T stored = 0;
    long stored32 = 0;
    long long stored64 = 0, first = p__time64(&stored64);
    check("now.time64.stored", stored64 - first, 0);
    T plain = p_time(&stored);
    check("now.time.stored", plain - stored, 0);
    long narrow = p__time32(&stored32);
    check("now.time32.stored", narrow - stored32, 0);
    yes("now.time.near", plain >= first && plain - first < 30);
    yes("now.time32.near", narrow >= first && narrow - first < 30);
    yes("now.time.null", p_time(0) - first < 30);
    struct timeb32 a;
    struct timeb64 b;
    union { struct timeb32 narrow; struct timeb64 wide_; } c;
    memset(&a, 0xff, sizeof a);
    memset(&b, 0xff, sizeof b);
    memset(&c, 0xff, sizeof c);
    p__ftime32(&a);
    p__ftime64(&b);
    p__ftime(&c);
    yes("now.ftime32.time", a.time >= first && a.time - first < 30 && a.millitm < 1000);
    yes("now.ftime64.time", b.time >= first && b.time - first < 30 && b.millitm < 1000);
    check("now.ftime32.timezone", a.timezone, 300);
    check("now.ftime64.timezone", b.timezone, 300);
#ifdef _WIN64
    yes("now.ftime.time", c.wide_.time >= first && c.wide_.time - first < 30 && c.wide_.timezone == 300);
#else
    yes("now.ftime.time", c.narrow.time >= first && c.narrow.time - first < 30 && c.narrow.timezone == 300);
#endif
    struct tm local = *p__localtime64(&first);
    check("now.ftime64.dstflag", !!b.dstflag, local.tm_isdst);
    check("now.ftime32_s", p__ftime32_s(&a), 0);
    check("now.ftime64_s", p__ftime64_s(&b), 0);
    ERR("now.ftime32_s-null", p__ftime32_s(0), EINVAL, EINVAL);
    ERR("now.ftime64_s-null", p__ftime64_s(0), EINVAL, EINVAL);

    // _getsystime gives the system's local time, whatever TZ says.
    SYSTEMTIME s, e;
    struct tm t;
    GetLocalTime(&s);
    unsigned ms = p__getsystime(&t);
    GetLocalTime(&e);
    yes("now.getsystime.ms", ms < 1000);
    yes("now.getsystime.minute", (t.tm_min == s.wMinute && t.tm_hour == s.wHour && t.tm_mday == s.wDay) ||
                                     (t.tm_min == e.wMinute && t.tm_hour == e.wHour && t.tm_mday == e.wDay));
    yes("now.getsystime.date", t.tm_year + 1900 == e.wYear || t.tm_year + 1900 == s.wYear);
    unsigned set = p__setsystime(&t, ms);
    yes("set.setsystime", set == 0 || set == ERROR_PRIVILEGE_NOT_HELD);
    long long later = p__time64(0);
    yes("set.clock-stays", later >= first && later - first < 60);

    wchar_t date[9], clock[9];
    yes("now.wstrdate", p__wstrdate(date) == date && wcslen(date) == 8 && date[2] == '/' && date[5] == '/');
    yes("now.wstrtime", p__wstrtime(clock) == clock && wcslen(clock) == 8 && clock[2] == ':' && clock[5] == ':');
}

static void names(void) {
    char *days = p__Getdays(), *months = p__Getmonths();
    wchar_t *wdays = p__W_Getdays(), *wmonths = p__W_Getmonths();
    text("names.days", days,
         ":Sun:Sunday:Mon:Monday:Tue:Tuesday:Wed:Wednesday:Thu:Thursday:Fri:Friday:Sat:Saturday");
    text("names.months", months,
         ":Jan:January:Feb:February:Mar:March:Apr:April:May:May:Jun:June:Jul:July:Aug:August:Sep:September"
         ":Oct:October:Nov:November:Dec:December");
    wide("names.wdays", wdays,
         L":Sun:Sunday:Mon:Monday:Tue:Tuesday:Wed:Wednesday:Thu:Thursday:Fri:Friday:Sat:Saturday");
    wide("names.wmonths", wmonths,
         L":Jan:January:Feb:February:Mar:March:Apr:April:May:May:Jun:June:Jul:July:Aug:August:Sep:September"
         L":Oct:October:Nov:November:Dec:December");
    p_free(days), p_free(months), p_free(wdays), p_free(wmonths);
    void *all = p__Gettnames(), *wall = p__W_Gettnames();
    struct tm t = make(1994, 2, 7, 5, 4, 9, 0);
    t.tm_wday = 1, t.tm_yday = 37;
    char out[64];
    wchar_t wout[64];
    check("names.strftime", p__Strftime(out, 64, "%A %b %d %Y %p", &t, all), 21);
    text("names.strftime.text", out, "Monday Feb 07 1994 AM");
    check("names.wcsftime", p__Wcsftime(wout, 64, L"%a %B %I %x", &t, wall), 24);
    wide("names.wcsftime.text", wout, L"Mon February 05 02/07/94");
    check("names.strftime-short", p__Strftime(out, 4, "%A", &t, all), 0);
    p_free(all), p_free(wall);
}

struct names { char *narrow[43]; unsigned language, calendar, users; wchar_t *wide_[43]; };

static void old(void) {
    struct names *own = p__Gettnames(), mine;
    check("old.block.strings-at", own->narrow[0] - (char *)own, sizeof mine); // 0x164 or 0x2c0 bytes
    check("old.block.language", own->language, 0x409); // native run 51923981536, [tnames]
    check("old.block.calendar", own->calendar, CAL_GREGORIAN);
    text("old.block.wednesday", own->narrow[10], "Wednesday");
    text("old.block.time", own->narrow[42], "HH:mm:ss");
    wide("old.block.wide-first", own->wide_[0], L"Sun");
    wide("old.block.wide-wednesday", own->wide_[10], L"Wednesday");
    wide("old.block.wide-last", own->wide_[42], L"HH:mm:ss");
    struct tm t = make(2011, 11, 23, 0, 7, 3, 0);
    t.tm_wday = 3, t.tm_yday = 326;
    mine = *own;
    mine.narrow[3] = "mer", mine.narrow[10] = "mercredi", mine.narrow[24] = "nov", mine.narrow[36] = "novembre";
    mine.narrow[38] = "matin", mine.narrow[39] = "soir";
    mine.narrow[40] = "dd-MM-yyyy", mine.narrow[41] = "dddd d MMMM yyyy", mine.narrow[42] = "H'h'mm";
    static const char *formats[][2] = {
        {"%a %A", "mer mercredi"}, {"%b %B", "nov novembre"}, {"%I %p", "12 matin"},
        {"%x", "23-11-2011"}, {"%#x", "mercredi 23 novembre 2011"}, {"%X", "0h07"},
        {"%c", "23-11-2011 0h07"}, {"%#c", "mercredi 23 novembre 2011 0h07"}, {"%d.%m.%Y", "23.11.2011"},
    };
    static const char *pictures[][2] = {
        {"d M yy", "23 11 11"}, {"ddd MMM", "mer nov"}, {"h:m:s t", "12:7:3 m"}, {"hh:ss tt", "12:03 matin"},
        {"MMMMM", "Mnovembre"}, {"yyy y", "y11 y"}, {"'d'' M' d", "d M 23"}, {"%d/'d", "%23/d"},
    };
    char out[64];
    for (int i = 0; i < 9; i++) {
        p__Strftime(out, 64, formats[i][0], &t, &mine);
        text("old.own-block", out, formats[i][1]);
    }
    for (int i = 0; i < 8; i++) {
        mine.narrow[40] = (char *)pictures[i][0];
        p__Strftime(out, 64, "%x", &t, &mine);
        text("old.picture", out, pictures[i][1]);
    }
    p__Strftime(out, 64, "%c", &t, own);
    text("old.its-block", out, "11/23/11 00:07:03");
    p_free(own);

    wchar_t wout[16];
    check("old.no-tm", p_strftime(out, 64, "no fields", 0), 9);
    text("old.no-tm.text", out, "no fields");
    check("old.no-tm.empty", p_strftime(out, 64, "", 0), 0);
    ERR("old.no-tm.conversion", p_strftime(out, 64, "it is %H", 0), 0, EINVAL);
    text("old.no-tm.conversion-text", out, "it is lds"); // over the "no fields" of before (run 52106714478)
    ERR("old.no-tm.short", p_strftime(out, 5, "no fields", 0), 0, ERANGE);
    check("old.no-tm.wide", p_wcsftime(wout, 16, L"none", 0), 4);
    wide("old.no-tm.wide-text", wout, L"none");
    ERR("old.no-tm.wide-conversion", p_wcsftime(wout, 16, L"%H", 0), 0, EINVAL);

    t = make(2010, 2, 30, 1, 2, 3, 0);
    t.tm_wday = 2;
    ERR("old.asctime.february-30", p_asctime(&t) != 0, 0, EINVAL);
    t.tm_mday = 29;
    ERR("old.asctime.no-leap-year", p_asctime(&t) != 0, 0, EINVAL);
    t.tm_year = 112;
    text("old.asctime.leap-year", p_asctime(&t), "Tue Feb 29 01:02:03 2012\n");
    t.tm_mon = 8, t.tm_mday = 31;
    ERR("old.asctime.september-31", p__wasctime(&t) != 0, 0, EINVAL);
    t.tm_mday = 30, t.tm_year = 10000 - 1900;
    text("old.asctime.year-10000", p_asctime(&t), "Tue Sep 30 01:02:03 :000\n");

    *p_dstbias = -1800;
    set_zone("TZ=ABC4DEF");
    check("old.tzset.daylight", *p_daylight, 'D');
    check("old.tzset.dstbias", *p_dstbias, -1800);
    long long july = 1310731200; // July 15, 2011 12:00 UTC
    check("old.tzset.july", p__localtime64(&july)->tm_min, 30);
    set_zone("TZ=ABC4");
    check("old.tzset.no-daylight", *p_daylight, 0);
    check("old.tzset.no-dstbias", *p_dstbias, -1800);
    *p_dstbias = -3600;
}

int main(void) {
    load();
    HMODULE m = GetModuleHandleW(MODULE);
    p_timezone = (long *)GetProcAddress(m, "_timezone");
    p_dstbias = (long *)GetProcAddress(m, "_dstbias");
    p_daylight = (int *)GetProcAddress(m, "_daylight");
    p_tzname = (char **)GetProcAddress(m, "_tzname");
    zone("default", 28800, 1, "PST", "PDT");
    check("default.dstbias", *p_dstbias, -3600);
    set_zone("TZ=XYZ-2:30");
    zone("zone.ahead", -9000, 0, "XYZ", "");
    set_zone("TZ=EST5EDT");
    zone("zone.east", 18000, 1, "EST", "EDT");
    set_zone("TZ=UTC0");
    zone("zone.utc", 0, 0, "UTC", "");
    utc();
    local();
    making();
    texts();
    now();
    names();
    old();
    set_zone("TZ=UTC0");
    *p_timezone = -3600;
    long long at = 0;
    text("write.timezone", show(p__localtime64(&at)), "1970-01-01 01:00:00 wday 4 yday 0 dst 0");
    return done();
}
