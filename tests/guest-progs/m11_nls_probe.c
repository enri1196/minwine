// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 three games (target/game-analysis/report.md, item 1): an
// observation-only probe of the locale-name NLS functions the three games
// import and minwine lacks, for the implementation slice that adds them.
// No verdict and no golden: every line is "observe <family>-<name>
// <values>" and the program exits 0. Every function under study is
// resolved at run time ("observe missing <name>" where it is absent).
//
// Already filed and not probed again: GetDateFormatW/GetTimeFormatW
// pictures, flags and buffer protocol, and CompareStringW's en-US
// collation, by tests/windows-probes/task21/probe_nls.c (D183, D185);
// GetLocaleInfoW/Ex by the same probe. Here only the Ex functions'
// own arguments and other locales.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
//   number    GetNumberFormatEx: fixed values in en-US, de-DE, ja-JP,
//             fr-FR, en-IN and the invariant locale; custom NUMBERFMTW
//             (grouping, negative orders, rounding); flags; the buffer
//             protocol; bad locale names
//   currency  GetCurrencyFormatEx: the same, with CURRENCYFMTW's positive
//             and negative orders
//   date      GetDateFormatEx: formats and pictures per locale, the
//             alternate calendar, lpCalendar, the buffer protocol
//   time      GetTimeFormatEx: formats and pictures per locale
//   compare   CompareStringEx: locale-dependent pairs, flags, its extra
//             arguments' checks, against CompareStringW
//   enum      EnumSystemLocalesEx: every name with its flags (LOCALE_ALL),
//             the other flag sets' counts and relations, stopping, errors
//   geo       GetUserGeoID, GetGeoInfoW, GetGeoInfoEx,
//             GetUserDefaultGeoName: three nations' data, the protocol
//   resolve   ResolveLocaleName: neutral, cased, script and bad names
//   defaults  GetSystemDefaultLCID and friends: relations only (the
//             runner's own locale is not minwine's model)
//
// For the user-default locale (NULL, LOCALE_NAME_USER_DEFAULT, the
// system default) only "same as en-US" is printed, not the text.

#include "m11probe.h"

static HMODULE k32_;

typedef int(WINAPI *numfmt_fn)(LPCWSTR, DWORD, LPCWSTR, const NUMBERFMTW *, LPWSTR, int);
typedef int(WINAPI *curfmt_fn)(LPCWSTR, DWORD, LPCWSTR, const CURRENCYFMTW *, LPWSTR, int);
typedef int(WINAPI *datefmt_fn)(LPCWSTR, DWORD, const SYSTEMTIME *, LPCWSTR, LPWSTR, int, LPCWSTR);
typedef int(WINAPI *timefmt_fn)(LPCWSTR, DWORD, const SYSTEMTIME *, LPCWSTR, LPWSTR, int);
typedef int(WINAPI *cmp_fn)(LPCWSTR, DWORD, LPCWCH, int, LPCWCH, int, LPNLSVERSIONINFO, LPVOID, LPARAM);
typedef BOOL(WINAPI *enumloc_fn)(LOCALE_ENUMPROCEX, DWORD, LPARAM, LPVOID);
typedef GEOID(WINAPI *ugeo_fn)(GEOCLASS);
typedef int(WINAPI *geoinfo_fn)(GEOID, GEOTYPE, LPWSTR, int, LANGID);
typedef int(WINAPI *geoinfoex_fn)(PWSTR, GEOTYPE, PWSTR, int);
typedef int(WINAPI *ugeoname_fn)(LPWSTR, int);
typedef int(WINAPI *resolve_fn)(LPCWSTR, LPWSTR, int);

static WCHAR w_[1024];
static WCHAR ref_[1024];

static const WCHAR *const locales_[] = {L"en-US", L"de-DE", L"ja-JP", L"fr-FR", L"en-IN", L""};
static const char *const lnames_[] = {"en-US", "de-DE", "ja-JP", "fr-FR", "en-IN", "invariant"};
#define NLOC 6

/// "<ret> <error> text=[...]" for a call into w_ (filled with 0xcccc
/// first); the text only when the return is within the buffer.
static void result_line(const char *fam_, const char *label, const char *loc, int r, DWORD e, int cch) {
    head(fam_, label);
    out(loc);
    out(" ");
    dec(r);
    out(" ");
    dec(r ? 0 : (long long)e);
    if (r > 0 && r <= cch) {
        out(" text=[");
        put_name(w_, (unsigned)(r - 1));
        out("] term=");
        out(yn(w_[r - 1] == 0));
    }
    out("\n");
}

/// For a user-default locale: whether the output equals en-US's.
static void same_line(const char *fam_, const char *label, const char *loc, int r, int rref) {
    head(fam_, label);
    out(loc);
    out(" same-as-en-US=");
    out(yn(r == rref && (r <= 0 || weq(w_, ref_))));
    out("\n");
}

static void wfill(void) {
    for (unsigned i = 0; i < sizeof w_ / 2; i++)
        w_[i] = 0xcccc;
}

// ------------------------------------------------------------ number

static numfmt_fn numf_;

static void num1(const char *label, LPCWSTR loc, const char *lname, DWORD flags, LPCWSTR v, const NUMBERFMTW *f,
                 int cch, int null_buf) {
    wfill();
    SetLastError(12345);
    int r = 0;
    DWORD x = 0;
    __try {
        r = numf_(loc, flags, v, f, null_buf ? 0 : w_, cch);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    if (x) {
        head("number", label);
        out(lname), out(" exception "), hex(x), out("\n");
        return;
    }
    result_line("number", label, lname, r, e, null_buf ? 0 : cch);
}

static const WCHAR *const values_[] = {L"1234567.891", L"-1234.5", L"0.5", L".5", L"-0", L"1000", L"12a", L"1e5", L"",
                                       L" 12", L"+12", L"-.25", L"123456789012345678901234567890.123456789", L"0",
                                       L"00012.3400", L"1.005", L"2.675", L"-0.004", L"999.999", L"9.995"};
#define NVAL (sizeof values_ / sizeof values_[0])

static void number(void) {
    numf_ = OPT(numfmt_fn, k32_, "GetNumberFormatEx");
    if (!numf_)
        return;
    for (unsigned i = 0; i < NVAL; i++)
        num1("en-US-value", L"en-US", "en-US", 0, values_[i], 0, 256, 0);
    for (unsigned l = 1; l < NLOC; l++)
        for (unsigned i = 0; i < 4; i++)
            num1("value", locales_[l], lnames_[l], 0, values_[i], 0, 256, 0);
    // User-default names: only whether they format as en-US does.
    static const WCHAR *const user[] = {0, LOCALE_NAME_USER_DEFAULT, LOCALE_NAME_SYSTEM_DEFAULT};
    static const char *const uname[] = {"NULL", "user-default", "system-default"};
    for (unsigned u = 0; u < 3; u++) {
        wfill();
        int rref = numf_(L"en-US", 0, values_[0], 0, ref_, 256);
        int r = numf_(user[u], 0, values_[0], 0, w_, 256);
        same_line("number", "user", uname[u], r, rref);
    }
    static const WCHAR *const odd[] = {L"en-us", L"EN-US", L"en", L"de", L"xx-YY", L"de-DE_phoneb", L"en_US", L"x-IV"};
    static const char *const oname[] = {"en-us", "EN-US", "en", "de", "xx-YY", "de-DE_phoneb", "en_US", "x-IV"};
    for (unsigned i = 0; i < sizeof odd / sizeof odd[0]; i++)
        num1("name", odd[i], oname[i], 0, L"1234.5", 0, 256, 0);
    num1("flag-nouseroverride", L"en-US", "en-US", LOCALE_NOUSEROVERRIDE, L"1234.5", 0, 256, 0);
    num1("flag-use-cp-acp", L"en-US", "en-US", LOCALE_USE_CP_ACP, L"1234.5", 0, 256, 0);
    num1("flag-0x40", L"en-US", "en-US", 0x40, L"1234.5", 0, 256, 0);
    num1("flag-0x80000000", L"en-US", "en-US", 0x80000000, L"1234.5", 0, 256, 0);
    // Buffer protocol.
    num1("size", L"en-US", "en-US", 0, L"1234567.891", 0, 0, 1);
    num1("size-buffer-0", L"en-US", "en-US", 0, L"1234567.891", 0, 0, 0);
    num1("short", L"en-US", "en-US", 0, L"1234567.891", 0, 4, 0);
    num1("exact", L"en-US", "en-US", 0, L"1234567.891", 0, 13, 0);
    num1("one-short", L"en-US", "en-US", 0, L"1234567.891", 0, 12, 0);
    num1("null-buffer-with-size", L"en-US", "en-US", 0, L"1", 0, 5, 1);
    num1("negative-size", L"en-US", "en-US", 0, L"1", 0, -1, 0);
    num1("null-value", L"en-US", "en-US", 0, 0, 0, 256, 0);
    // Custom formats.
    NUMBERFMTW f;
    f.NumDigits = 2, f.LeadingZero = 1, f.Grouping = 3, f.lpDecimalSep = L".", f.lpThousandSep = L",";
    f.NegativeOrder = 1;
    for (unsigned o = 0; o <= 5; o++) {
        f.NegativeOrder = o;
        num1("fmt-negative-order", L"en-US", num(o), 0, L"-1234.5", &f, 256, 0);
    }
    f.NegativeOrder = 1;
    static const UINT groupings[] = {0, 3, 32, 30, 320, 330, 3210, 4, 9, 10, 99};
    for (unsigned g = 0; g < sizeof groupings / sizeof groupings[0]; g++) {
        f.Grouping = groupings[g];
        head("number", "fmt-grouping");
        dec(groupings[g]);
        out(" ");
        wfill();
        SetLastError(12345);
        int r = numf_(L"en-US", 0, L"12345678901.5", &f, w_, 256);
        DWORD e = GetLastError();
        dec(r), out(" "), dec(r ? 0 : e);
        if (r > 0)
            out(" text=["), put_name(w_, (unsigned)r - 1), out("]");
        out("\n");
    }
    f.Grouping = 3;
    static const UINT digits[] = {0, 1, 2, 3, 9, 10, 11};
    static const WCHAR *const rounding[] = {L"0.5", L"1.5", L"2.5", L"-2.5", L"1.005", L"1.015", L"2.675", L"-0.004",
                                            L"999.999", L"9.995", L"0.0001"};
    for (unsigned d = 0; d < sizeof digits / sizeof digits[0]; d++)
        for (unsigned v = 0; v < sizeof rounding / sizeof rounding[0]; v++) {
            f.NumDigits = digits[d];
            head("number", "fmt-digits");
            dec(digits[d]), out(" value=["), put_w(rounding[v], 32), out("] ");
            wfill();
            SetLastError(12345);
            int r = numf_(L"en-US", 0, rounding[v], &f, w_, 256);
            DWORD e = GetLastError();
            dec(r), out(" "), dec(r ? 0 : e);
            if (r > 0)
                out(" text=["), put_name(w_, (unsigned)r - 1), out("]");
            out("\n");
        }
    f.NumDigits = 2;
    f.LeadingZero = 0;
    num1("fmt-no-leading-zero", L"en-US", "en-US", 0, L"0.5", &f, 256, 0);
    num1("fmt-no-leading-zero-negative", L"en-US", "en-US", 0, L"-0.5", &f, 256, 0);
    f.LeadingZero = 2;
    num1("fmt-leading-zero-2", L"en-US", "en-US", 0, L"0.5", &f, 256, 0);
    f.LeadingZero = 1;
    f.lpDecimalSep = L"<dec>", f.lpThousandSep = L" ' ";
    num1("fmt-long-separators", L"en-US", "en-US", 0, L"1234567.5", &f, 256, 0);
    f.lpDecimalSep = L"", f.lpThousandSep = L"";
    num1("fmt-empty-separators", L"en-US", "en-US", 0, L"1234567.5", &f, 256, 0);
    f.lpDecimalSep = L"abcd", f.lpThousandSep = L",";
    num1("fmt-decimal-sep-4", L"en-US", "en-US", 0, L"1.5", &f, 256, 0);
    f.lpDecimalSep = 0;
    num1("fmt-null-decimal-sep", L"en-US", "en-US", 0, L"1.5", &f, 256, 0);
    f.lpDecimalSep = L".", f.lpThousandSep = 0;
    num1("fmt-null-thousand-sep", L"en-US", "en-US", 0, L"1.5", &f, 256, 0);
    f.lpThousandSep = L",";
    num1("fmt-with-nouseroverride", L"en-US", "en-US", LOCALE_NOUSEROVERRIDE, L"1.5", &f, 256, 0);
    num1("fmt-bad-locale", L"xx-YY", "xx-YY", 0, L"1.5", &f, 256, 0);
    num1("fmt-de-DE", L"de-DE", "de-DE", 0, L"1234.5", &f, 256, 0);
}

// ------------------------------------------------------------ currency

static curfmt_fn curf_;

static void cur1(const char *label, LPCWSTR loc, const char *lname, DWORD flags, LPCWSTR v, const CURRENCYFMTW *f,
                 int cch, int null_buf) {
    wfill();
    SetLastError(12345);
    int r = 0;
    DWORD x = 0;
    __try {
        r = curf_(loc, flags, v, f, null_buf ? 0 : w_, cch);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    if (x) {
        head("currency", label);
        out(lname), out(" exception "), hex(x), out("\n");
        return;
    }
    result_line("currency", label, lname, r, e, null_buf ? 0 : cch);
}

static void currency(void) {
    curf_ = OPT(curfmt_fn, k32_, "GetCurrencyFormatEx");
    if (!curf_)
        return;
    for (unsigned i = 0; i < NVAL; i++)
        cur1("en-US-value", L"en-US", "en-US", 0, values_[i], 0, 256, 0);
    for (unsigned l = 1; l < NLOC; l++)
        for (unsigned i = 0; i < 4; i++)
            cur1("value", locales_[l], lnames_[l], 0, values_[i], 0, 256, 0);
    static const WCHAR *const user[] = {0, LOCALE_NAME_USER_DEFAULT, LOCALE_NAME_SYSTEM_DEFAULT};
    static const char *const uname[] = {"NULL", "user-default", "system-default"};
    for (unsigned u = 0; u < 3; u++) {
        wfill();
        int rref = curf_(L"en-US", 0, values_[1], 0, ref_, 256);
        int r = curf_(user[u], 0, values_[1], 0, w_, 256);
        same_line("currency", "user", uname[u], r, rref);
    }
    cur1("name-en", L"en", "en", 0, L"1234.5", 0, 256, 0);
    cur1("name-bad", L"xx-YY", "xx-YY", 0, L"1234.5", 0, 256, 0);
    cur1("flag-nouseroverride", L"en-US", "en-US", LOCALE_NOUSEROVERRIDE, L"1234.5", 0, 256, 0);
    cur1("flag-0x40", L"en-US", "en-US", 0x40, L"1234.5", 0, 256, 0);
    cur1("size", L"en-US", "en-US", 0, L"-1234567.891", 0, 0, 1);
    cur1("short", L"en-US", "en-US", 0, L"-1234567.891", 0, 4, 0);
    cur1("null-buffer-with-size", L"en-US", "en-US", 0, L"1", 0, 5, 1);
    cur1("negative-size", L"en-US", "en-US", 0, L"1", 0, -1, 0);
    CURRENCYFMTW f;
    f.NumDigits = 2, f.LeadingZero = 1, f.Grouping = 3, f.lpDecimalSep = L".", f.lpThousandSep = L",";
    f.NegativeOrder = 0, f.PositiveOrder = 0, f.lpCurrencySymbol = L"$";
    for (unsigned o = 0; o <= 4; o++) {
        f.PositiveOrder = o;
        head("currency", "fmt-positive-order");
        dec(o), out(" ");
        wfill();
        SetLastError(12345);
        int r = curf_(L"en-US", 0, L"1234.5", &f, w_, 256);
        DWORD e = GetLastError();
        dec(r), out(" "), dec(r ? 0 : e);
        if (r > 0)
            out(" text=["), put_name(w_, (unsigned)r - 1), out("]");
        out("\n");
    }
    f.PositiveOrder = 0;
    for (unsigned o = 0; o <= 16; o++) {
        f.NegativeOrder = o;
        head("currency", "fmt-negative-order");
        dec(o), out(" ");
        wfill();
        SetLastError(12345);
        int r = curf_(L"en-US", 0, L"-1234.5", &f, w_, 256);
        DWORD e = GetLastError();
        dec(r), out(" "), dec(r ? 0 : e);
        if (r > 0)
            out(" text=["), put_name(w_, (unsigned)r - 1), out("]");
        out("\n");
    }
    f.NegativeOrder = 0;
    f.lpCurrencySymbol = L"EUR";
    f.PositiveOrder = 3;
    cur1("fmt-symbol-eur", L"en-US", "en-US", 0, L"1234.5", &f, 256, 0);
    f.lpCurrencySymbol = L"";
    cur1("fmt-symbol-empty", L"en-US", "en-US", 0, L"1234.5", &f, 256, 0);
    f.lpCurrencySymbol = 0;
    cur1("fmt-symbol-null", L"en-US", "en-US", 0, L"1234.5", &f, 256, 0);
    f.lpCurrencySymbol = L"$";
    f.NumDigits = 0;
    cur1("fmt-digits-0", L"en-US", "en-US", 0, L"2.5", &f, 256, 0);
    f.NumDigits = 10;
    cur1("fmt-digits-10", L"en-US", "en-US", 0, L"2.5", &f, 256, 0);
}

// ------------------------------------------------------------ date and time

static datefmt_fn datef_;
static timefmt_fn timef_;

static SYSTEMTIME systime(WORD y, WORD m, WORD dow, WORD d, WORD h, WORD mi, WORD s, WORD ms) {
    SYSTEMTIME t;
    t.wYear = y, t.wMonth = m, t.wDayOfWeek = dow, t.wDay = d, t.wHour = h, t.wMinute = mi, t.wSecond = s;
    t.wMilliseconds = ms;
    return t;
}

static void date1(const char *label, LPCWSTR loc, const char *lname, DWORD flags, const SYSTEMTIME *t, LPCWSTR pic,
                  int cch, int null_buf, LPCWSTR cal) {
    wfill();
    SetLastError(12345);
    int r = 0;
    DWORD x = 0;
    __try {
        r = datef_(loc, flags, t, pic, null_buf ? 0 : w_, cch, cal);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    if (x) {
        head("date", label);
        out(lname), out(" exception "), hex(x), out("\n");
        return;
    }
    result_line("date", label, lname, r, e, null_buf ? 0 : cch);
}

static void time1(const char *label, LPCWSTR loc, const char *lname, DWORD flags, const SYSTEMTIME *t, LPCWSTR pic,
                  int cch, int null_buf) {
    wfill();
    SetLastError(12345);
    int r = 0;
    DWORD x = 0;
    __try {
        r = timef_(loc, flags, t, pic, null_buf ? 0 : w_, cch);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    if (x) {
        head("time", label);
        out(lname), out(" exception "), hex(x), out("\n");
        return;
    }
    result_line("time", label, lname, r, e, null_buf ? 0 : cch);
}

static void date(void) {
    datef_ = OPT(datefmt_fn, k32_, "GetDateFormatEx");
    if (!datef_)
        return;
    SYSTEMTIME st = systime(2024, 2, 4, 29, 13, 5, 9, 7), o;
    static const DWORD flags[] = {0, DATE_SHORTDATE, DATE_LONGDATE, DATE_YEARMONTH, DATE_MONTHDAY,
                                  DATE_USE_ALT_CALENDAR, DATE_LONGDATE | DATE_USE_ALT_CALENDAR};
    static const char *const fname[] = {"flags-0", "shortdate", "longdate", "yearmonth", "monthday", "alt-calendar",
                                        "longdate-alt-calendar"};
    for (unsigned l = 0; l < NLOC; l++)
        for (unsigned i = 0; i < sizeof flags / sizeof flags[0]; i++)
            date1(fname[i], locales_[l], lnames_[l], flags[i], &st, 0, 256, 0, 0);
    static const WCHAR *const pics[] = {L"dddd, MMMM d, yyyy", L"ddd MMM dd yy", L"gg yyyy", L"d MMMM", L"MMMM yyyy"};
    for (unsigned l = 0; l < NLOC; l++)
        for (unsigned i = 0; i < sizeof pics / sizeof pics[0]; i++)
            date1("picture", locales_[l], lnames_[l], 0, &st, pics[i], 256, 0, 0);
    // de-DE genitive months (d MMMM) are covered above; ja-JP's era with
    // the alternate calendar and a picture.
    date1("picture-alt-calendar-gg", L"ja-JP", "ja-JP", DATE_USE_ALT_CALENDAR, &st, L"gg y'\x5e74'", 256, 0, 0);
    static const WCHAR *const user[] = {0, LOCALE_NAME_USER_DEFAULT, LOCALE_NAME_SYSTEM_DEFAULT};
    static const char *const uname[] = {"NULL", "user-default", "system-default"};
    for (unsigned u = 0; u < 3; u++) {
        wfill();
        int rref = datef_(L"en-US", DATE_LONGDATE, &st, 0, ref_, 256, 0);
        int r = datef_(user[u], DATE_LONGDATE, &st, 0, w_, 256, 0);
        same_line("date", "user", uname[u], r, rref);
    }
    date1("calendar-non-null", L"en-US", "en-US", 0, &st, 0, 256, 0, L"1");
    date1("calendar-empty", L"en-US", "en-US", 0, &st, 0, 256, 0, L"");
    date1("name-bad", L"xx-YY", "xx-YY", 0, &st, 0, 256, 0, 0);
    date1("name-en", L"en", "en", 0, &st, 0, 256, 0, 0);
    date1("size", L"en-US", "en-US", DATE_LONGDATE, &st, 0, 0, 1, 0);
    date1("short", L"en-US", "en-US", DATE_LONGDATE, &st, 0, 3, 0, 0);
    date1("null-buffer-with-size", L"en-US", "en-US", 0, &st, 0, 5, 1, 0);
    date1("negative-size", L"en-US", "en-US", 0, &st, 0, -1, 0, 0);
    date1("flag-with-picture", L"en-US", "en-US", DATE_LONGDATE, &st, L"d", 256, 0, 0);
    date1("two-format-flags", L"en-US", "en-US", DATE_LONGDATE | DATE_SHORTDATE, &st, 0, 256, 0, 0);
    date1("flag-0x10000", L"en-US", "en-US", 0x10000, &st, 0, 256, 0, 0);
    o = st, o.wMonth = 13;
    date1("month-13", L"en-US", "en-US", 0, &o, 0, 256, 0, 0);
    o = st, o.wDayOfWeek = 0;
    date1("wrong-day-of-week", L"en-US", "en-US", 0, &o, L"dddd", 256, 0, 0);
    wfill();
    int r = datef_(L"en-US", 0, 0, L"yyyy", w_, 256, 0);
    obs_yn("date", "null-date-is-today-year", r == 5);
}

static void timef(void) {
    timef_ = OPT(timefmt_fn, k32_, "GetTimeFormatEx");
    if (!timef_)
        return;
    SYSTEMTIME st = systime(2024, 2, 4, 29, 13, 5, 9, 7);
    SYSTEMTIME am = systime(2024, 2, 4, 29, 0, 30, 0, 0);
    static const DWORD flags[] = {0, TIME_NOSECONDS, TIME_NOMINUTESORSECONDS, TIME_NOTIMEMARKER,
                                  TIME_FORCE24HOURFORMAT};
    static const char *const fname[] = {"flags-0", "noseconds", "nominutesorseconds", "notimemarker", "force24"};
    for (unsigned l = 0; l < NLOC; l++)
        for (unsigned i = 0; i < sizeof flags / sizeof flags[0]; i++) {
            time1(fname[i], locales_[l], lnames_[l], flags[i], &st, 0, 256, 0);
            time1(fname[i], locales_[l], lnames_[l], flags[i], &am, 0, 256, 0);
        }
    for (unsigned l = 0; l < NLOC; l++) {
        time1("picture-tt", locales_[l], lnames_[l], 0, &st, L"tt hh:mm", 256, 0);
        time1("picture-t", locales_[l], lnames_[l], 0, &am, L"t h:mm", 256, 0);
    }
    static const WCHAR *const user[] = {0, LOCALE_NAME_USER_DEFAULT, LOCALE_NAME_SYSTEM_DEFAULT};
    static const char *const uname[] = {"NULL", "user-default", "system-default"};
    for (unsigned u = 0; u < 3; u++) {
        wfill();
        int rref = timef_(L"en-US", 0, &st, 0, ref_, 256);
        int r = timef_(user[u], 0, &st, 0, w_, 256);
        same_line("time", "user", uname[u], r, rref);
    }
    time1("name-bad", L"xx-YY", "xx-YY", 0, &st, 0, 256, 0);
    time1("size", L"en-US", "en-US", 0, &st, 0, 0, 1);
    time1("short", L"en-US", "en-US", 0, &st, 0, 3, 0);
    time1("null-buffer-with-size", L"en-US", "en-US", 0, &st, 0, 5, 1);
    time1("flag-0x80", L"en-US", "en-US", 0x80, &st, 0, 256, 0);
    time1("nouseroverride-with-picture", L"en-US", "en-US", LOCALE_NOUSEROVERRIDE, &st, L"h", 256, 0);
    SYSTEMTIME bad = st;
    bad.wHour = 24;
    time1("hour-24", L"en-US", "en-US", 0, &bad, 0, 256, 0);
}

// ------------------------------------------------------------ compare

static void compare(void) {
    cmp_fn f = OPT(cmp_fn, k32_, "CompareStringEx");
    if (!f)
        return;
    static const struct {
        const char *name;
        const WCHAR *a, *b;
        DWORD flags;
    } pairs[] = {
        {"a-B", L"a", L"B", 0},
        {"a-umlaut-ae", L"\x00e4", L"ae", 0},
        {"a-umlaut-z", L"\x00e4", L"z", 0},
        {"o-umlaut-z", L"\x00f6", L"z", 0},
        {"sharp-s-ss", L"\x00df", L"ss", 0},
        {"AE-ligature-AE", L"\x00c6", L"AE", 0},
        {"hiragana-katakana", L"\x3042", L"\x30a2", 0},
        {"hiragana-katakana-ignorekanatype", L"\x3042", L"\x30a2", NORM_IGNOREKANATYPE},
        {"fullwidth-A-ignorewidth", L"\xff21", L"A", NORM_IGNOREWIDTH},
        {"coop", L"co-op", L"coop", 0},
        {"10-9-digitsasnumbers", L"10", L"9", SORT_DIGITSASNUMBERS},
        {"A-a-ignorecase", L"A", L"a", NORM_IGNORECASE},
        {"A-a-linguistic-ignorecase", L"A", L"a", LINGUISTIC_IGNORECASE},
        {"e-acute-e-ignorediacritic", L"\x00e9", L"e", LINGUISTIC_IGNOREDIACRITIC},
        {"e-acute-e-ignorenonspace", L"\x00e9", L"e", NORM_IGNORENONSPACE},
        {"I-dotless-i-ignorecase", L"I", L"\x0131", NORM_IGNORECASE},
        {"I-dotless-i-linguistic-casing", L"I", L"\x0131", NORM_IGNORECASE | NORM_LINGUISTIC_CASING},
        {"ch-h", L"ch", L"h", 0},
        {"ll-m", L"ll", L"m", 0},
        {"empty-empty", L"", L"", 0},
    };
    static const WCHAR *const locs[] = {L"en-US", L"de-DE", L"de-DE_phoneb", L"ja-JP", L"sv-SE", L"tr-TR",
                                        L"es-ES_tradnl", L"cs-CZ", L""};
    static const char *const lnm[] = {"en-US", "de-DE", "de-DE_phoneb", "ja-JP", "sv-SE", "tr-TR",
                                      "es-ES_tradnl", "cs-CZ", "invariant"};
    for (unsigned l = 0; l < sizeof locs / sizeof locs[0]; l++) {
        head("compare", "row");
        out(lnm[l]);
        for (unsigned i = 0; i < sizeof pairs / sizeof pairs[0]; i++) {
            SetLastError(12345);
            int r = f(locs[l], pairs[i].flags, pairs[i].a, -1, pairs[i].b, -1, 0, 0, 0);
            out(" "), out(pairs[i].name), out("="), dec(r);
            if (!r)
                out("/"), dec(GetLastError());
        }
        out("\n");
    }
    int same_w = 1;
    for (unsigned i = 0; i < sizeof pairs / sizeof pairs[0]; i++)
        same_w &= f(L"en-US", pairs[i].flags, pairs[i].a, -1, pairs[i].b, -1, 0, 0, 0) ==
                  CompareStringW(0x409, pairs[i].flags, pairs[i].a, -1, pairs[i].b, -1);
    obs_yn("compare", "en-US-same-as-compare-string-w-0x409", same_w);
    int same_user = 1;
    for (unsigned i = 0; i < sizeof pairs / sizeof pairs[0]; i++)
        same_user &= f(0, pairs[i].flags, pairs[i].a, -1, pairs[i].b, -1, 0, 0, 0) ==
                     f(L"en-US", pairs[i].flags, pairs[i].a, -1, pairs[i].b, -1, 0, 0, 0);
    obs_yn("compare", "null-locale-same-as-en-US", same_user);
    // The extra arguments.
    NLSVERSIONINFOEX v;
    zero(&v, sizeof v);
    v.dwNLSVersionInfoSize = sizeof(NLSVERSIONINFO);
    GRE("compare", "version-info-size-of-nlsversioninfo", f(L"en-US", 0, L"a", -1, L"b", -1, (LPNLSVERSIONINFO)&v, 0, 0));
    v.dwNLSVersionInfoSize = sizeof(NLSVERSIONINFOEX);
    GRE("compare", "version-info-size-of-ex", f(L"en-US", 0, L"a", -1, L"b", -1, (LPNLSVERSIONINFO)&v, 0, 0));
    v.dwNLSVersionInfoSize = 0;
    GRE("compare", "version-info-size-0", f(L"en-US", 0, L"a", -1, L"b", -1, (LPNLSVERSIONINFO)&v, 0, 0));
    GRE("compare", "reserved-non-null", f(L"en-US", 0, L"a", -1, L"b", -1, 0, (LPVOID)&v, 0));
    GRE("compare", "lparam-1", f(L"en-US", 0, L"a", -1, L"b", -1, 0, 0, 1));
    GRE("compare", "bad-locale", f(L"xx-YY", 0, L"a", -1, L"b", -1, 0, 0, 0));
    GRE("compare", "neutral-en", f(L"en", 0, L"a", -1, L"b", -1, 0, 0, 0));
    GRE("compare", "flag-0x80000000", f(L"en-US", 0x80000000, L"a", -1, L"b", -1, 0, 0, 0));
    GRE("compare", "flag-use-cp-acp", f(L"en-US", LOCALE_USE_CP_ACP, L"a", -1, L"b", -1, 0, 0, 0));
    GRE("compare", "null-string", f(L"en-US", 0, 0, -1, L"b", -1, 0, 0, 0));
    GRE("compare", "count-minus-2", f(L"en-US", 0, L"a", -2, L"b", -1, 0, 0, 0));
    GRE("compare", "counted-embedded-nul", f(L"en-US", 0, L"a\0b", 3, L"a\0c", 3, 0, 0, 0));
    GRE("compare", "both-empty-counted", f(L"en-US", 0, L"x", 0, L"y", 0, 0, 0, 0));
}

// ------------------------------------------------------------ enum

static enumloc_fn enumf_;
typedef struct {
    unsigned count, stop_after;
    int print, has_en_us, has_en, has_invariant, has_phoneb, sorted, underscore;
    DWORD en_us_flags, flags_or, flags_and;
    WCHAR first[16], prev[96];
} ctx_t;

static int wcmp(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return (int)*a - (int)*b;
}

static BOOL CALLBACK enum_cb(LPWSTR name, DWORD flags, LPARAM lp) {
    ctx_t *c = (ctx_t *)lp;
    if (c->count == 0) {
        for (unsigned i = 0; i < 15 && name[i]; i++)
            c->first[i] = name[i];
    } else if (wcmp(c->prev, name) > 0) {
        c->sorted = 0;
    }
    unsigned i = 0;
    for (; i < 95 && name[i]; i++)
        c->prev[i] = name[i];
    c->prev[i] = 0;
    c->count++;
    c->flags_or |= flags;
    c->flags_and &= flags;
    if (weq(name, L"en-US"))
        c->has_en_us = 1, c->en_us_flags = flags;
    if (weq(name, L"en"))
        c->has_en = 1;
    if (!name[0])
        c->has_invariant = 1;
    if (weq(name, L"de-DE_phoneb"))
        c->has_phoneb = 1;
    for (unsigned k = 0; name[k]; k++)
        if (name[k] == '_')
            c->underscore = 1;
    if (c->print) {
        out(" ");
        put_w(name, 96);
        out(":");
        out(numx(flags));
    }
    return !(c->stop_after && c->count >= c->stop_after);
}

static ctx_t ctx_;

static void enum_one(const char *label, DWORD flags, int print) {
    zero(&ctx_, sizeof ctx_);
    ctx_.sorted = 1;
    ctx_.flags_and = 0xffffffff;
    ctx_.print = print;
    if (print)
        head("enum", label), out("list");
    SetLastError(12345);
    BOOL r = enumf_(enum_cb, flags, (LPARAM)&ctx_, 0);
    DWORD e = GetLastError();
    if (print)
        out("\n");
    head("enum", label);
    dec(r), out(" "), dec(e), out(" count="), dec(ctx_.count), out(" en-US="), out(yn(ctx_.has_en_us));
    out(" en-US-flags="), out(numx(ctx_.en_us_flags)), out(" en="), out(yn(ctx_.has_en)), out(" invariant=");
    out(yn(ctx_.has_invariant)), out(" de-DE_phoneb="), out(yn(ctx_.has_phoneb)), out(" sorted="), out(yn(ctx_.sorted));
    out(" underscore="), out(yn(ctx_.underscore)), out(" flags-or="), out(numx(ctx_.flags_or)), out(" flags-and=");
    out(numx(ctx_.count ? ctx_.flags_and : 0)), out(" first=[");
    put_w(ctx_.first, 15);
    out("]\n");
}

static void enumerate(void) {
    enumf_ = OPT(enumloc_fn, k32_, "EnumSystemLocalesEx");
    if (!enumf_)
        return;
    enum_one("all", LOCALE_ALL, 1);
    enum_one("windows", LOCALE_WINDOWS, 0);
    enum_one("supplemental", LOCALE_SUPPLEMENTAL, 0);
    enum_one("alternate-sorts", LOCALE_ALTERNATE_SORTS, 1);
    enum_one("replacement", LOCALE_REPLACEMENT, 0);
    enum_one("neutraldata", LOCALE_NEUTRALDATA, 0);
    enum_one("specificdata", LOCALE_SPECIFICDATA, 0);
    enum_one("windows-neutraldata", LOCALE_WINDOWS | LOCALE_NEUTRALDATA, 0);
    enum_one("windows-alternate-sorts", LOCALE_WINDOWS | LOCALE_ALTERNATE_SORTS, 0);
    enum_one("flag-0x100", 0x100, 0);
    zero(&ctx_, sizeof ctx_);
    ctx_.stop_after = 1;
    SetLastError(12345);
    BOOL r = enumf_(enum_cb, LOCALE_ALL, (LPARAM)&ctx_, 0);
    head("enum", "stop-after-1");
    dec(r), out(" "), dec(GetLastError()), out(" count="), dec(ctx_.count), out("\n");
    GRE("enum", "null-callback", enumf_(0, LOCALE_ALL, 0, 0));
    zero(&ctx_, sizeof ctx_);
    GRE("enum", "reserved-non-null", enumf_(enum_cb, LOCALE_ALL, (LPARAM)&ctx_, (LPVOID)&ctx_));
}

// ------------------------------------------------------------ geo

static void geo(void) {
    ugeo_fn ug = OPT(ugeo_fn, k32_, "GetUserGeoID");
    geoinfo_fn gi = OPT(geoinfo_fn, k32_, "GetGeoInfoW");
    geoinfoex_fn gx = OPT(geoinfoex_fn, k32_, "GetGeoInfoEx");
    ugeoname_fn un = OPT(ugeoname_fn, k32_, "GetUserDefaultGeoName");
    GEOID nation = -1;
    if (ug) {
        nation = ug(GEOCLASS_NATION);
        obs_yn("geo", "user-nation-is-244", nation == 244);
        obs_yn("geo", "user-nation-positive", nation > 0);
        GEOID region = ug(GEOCLASS_REGION);
        obs("geo", "user-region", region);
        RK("geo", "user-class-all", ug(GEOCLASS_ALL));
        RK("geo", "user-class-5", ug((GEOCLASS)5));
    }
    if (gi) {
        static const GEOID ids[] = {244, 94, 122};
        static const char *const gname[] = {"244", "94", "122"};
        for (unsigned g = 0; g < 3; g++)
            for (int t = 0; t <= 19; t++) {
                wfill();
                SetLastError(12345);
                int r = gi(ids[g], (GEOTYPE)t, w_, 512, 0);
                DWORD e = GetLastError();
                head("geo", "info");
                out(gname[g]), out(" type="), dec(t), out(" "), dec(r), out(" "), dec(r ? 0 : e);
                if (r > 0 && r <= 512)
                    out(" text=["), put_name(w_, (unsigned)r - 1), out("]");
                out("\n");
            }
        wfill();
        int r = gi(244, GEO_FRIENDLYNAME, w_, 512, 0x407);
        head("geo", "info-244-friendlyname-langid-0407");
        dec(r);
        if (r > 0)
            out(" text=["), put_name(w_, (unsigned)r - 1), out("]");
        out("\n");
        RK("geo", "info-langid-0x9999", gi(244, GEO_FRIENDLYNAME, w_, 512, 0x9999));
        RK("geo", "info-bad-geo", gi(99999, GEO_ISO2, w_, 512, 0));
        RK("geo", "info-geo-0", gi(0, GEO_ISO2, w_, 512, 0));
        RK("geo", "info-size", gi(244, GEO_FRIENDLYNAME, 0, 0, 0));
        RK("geo", "info-short", gi(244, GEO_FRIENDLYNAME, w_, 3, 0));
        RK("geo", "info-null-buffer-with-size", gi(244, GEO_FRIENDLYNAME, 0, 10, 0));
        RK("geo", "info-negative-size", gi(244, GEO_FRIENDLYNAME, w_, -1, 0));
    }
    if (gx) {
        static const WCHAR *const loc[] = {L"US", L"DE", L"JP", L"us", L"001", L"XX", L""};
        static const char *const lnm[] = {"US", "DE", "JP", "us", "001", "XX", "empty"};
        static const int types[] = {GEO_ISO2, GEO_ISO3, GEO_FRIENDLYNAME, GEO_CURRENCYCODE, GEO_NAME, GEO_ID, GEO_NATION,
                                    GEO_LCID, GEO_PARENT};
        for (unsigned l = 0; l < sizeof loc / sizeof loc[0]; l++)
            for (unsigned t = 0; t < sizeof types / sizeof types[0]; t++) {
                wfill();
                SetLastError(12345);
                int r = gx((PWSTR)loc[l], (GEOTYPE)types[t], w_, 512);
                DWORD e = GetLastError();
                head("geo", "info-ex");
                out(lnm[l]), out(" type="), dec(types[t]), out(" "), dec(r), out(" "), dec(r ? 0 : e);
                if (r > 0 && r <= 512)
                    out(" text=["), put_name(w_, (unsigned)r - 1), out("]");
                out("\n");
            }
    }
    if (un) {
        RK("geo", "default-name-size", un(0, 0));
        wfill();
        int r = un(w_, 512);
        int r2 = 0;
        if (gi && nation > 0)
            r2 = gi(nation, GEO_ISO2, ref_, 512, 0);
        obs_yn("geo", "default-name-is-user-nation-iso2", r > 0 && r == r2 && weq(w_, ref_));
        obs_yn("geo", "default-name-returns-length-with-nul", r > 0 && w_[r - 1] == 0);
        wfill();
        RK("geo", "default-name-short-1", un(w_, 1));
        obs_yn("geo", "default-name-short-1-untouched", w_[0] == 0xcccc);
        RK("geo", "default-name-null-with-size", un(0, 10));
        RK("geo", "default-name-negative", un(w_, -1));
    }
}

// ------------------------------------------------------------ resolve

static void resolve_names(void) {
    resolve_fn f = OPT(resolve_fn, k32_, "ResolveLocaleName");
    if (!f)
        return;
    static const WCHAR *const names[] = {L"en",      L"de",          L"ja",      L"fr",       L"zh",
                                         L"zh-Hans", L"zh-Hant",     L"zh-TW",   L"zh-CN",    L"sr",
                                         L"sr-Latn", L"en-US",       L"en-us",   L"EN-us",    L"en-GB",
                                         L"en-XX",   L"de-DE_phoneb", L"de-AT",  L"pt",       L"es",
                                         L"es-419",  L"x-IV",        L"",        L"xx",       L"xx-YY",
                                         L"en_US",   L"iw",          L"no",      L"nb-NO",    L"az-Cyrl",
                                         L"qps-ploc", L"und",        L"ja-JP-u-ca-japanese"};
    for (unsigned i = 0; i < sizeof names / sizeof names[0]; i++) {
        wfill();
        SetLastError(12345);
        int r = f(names[i], w_, LOCALE_NAME_MAX_LENGTH);
        DWORD e = GetLastError();
        head("resolve", "name");
        out("["), put_w(names[i], 64), out("] "), dec(r), out(" "), dec(r ? 0 : e);
        if (r > 0 && r <= LOCALE_NAME_MAX_LENGTH)
            out(" text=["), put_name(w_, (unsigned)r - 1), out("]");
        out("\n");
    }
    wfill();
    int r = f(0, w_, LOCALE_NAME_MAX_LENGTH);
    int r2 = GetUserDefaultLocaleName(ref_, LOCALE_NAME_MAX_LENGTH);
    obs_yn("resolve", "null-is-user-default-locale-name", r == r2 && weq(w_, ref_));
    RK("resolve", "size", f(L"en", 0, 0));
    RK("resolve", "short", f(L"en", w_, 3));
    RK("resolve", "null-buffer-with-size", f(L"en", 0, 10));
    RK("resolve", "negative", f(L"en", w_, -1));
}

// ------------------------------------------------------------ defaults

static void defaults(void) {
    typedef LCID(WINAPI * lcid_fn)(void);
    typedef LANGID(WINAPI * lang_fn)(void);
    typedef int(WINAPI * name_fn)(LPWSTR, int);
    typedef LCID(WINAPI * n2l_fn)(LPCWSTR, DWORD);
    lcid_fn sys = OPT(lcid_fn, k32_, "GetSystemDefaultLCID");
    lcid_fn usr = OPT(lcid_fn, k32_, "GetUserDefaultLCID");
    lang_fn slang = OPT(lang_fn, k32_, "GetSystemDefaultLangID");
    lang_fn ulang = OPT(lang_fn, k32_, "GetUserDefaultLangID");
    lang_fn uil = OPT(lang_fn, k32_, "GetUserDefaultUILanguage");
    lang_fn suil = OPT(lang_fn, k32_, "GetSystemDefaultUILanguage");
    name_fn sname = OPT(name_fn, k32_, "GetSystemDefaultLocaleName");
    n2l_fn n2l = OPT(n2l_fn, k32_, "LocaleNameToLCID");
    lcid_fn thr = OPT(lcid_fn, k32_, "GetThreadLocale");
    if (sys && usr)
        obs_yn("defaults", "system-lcid-is-user-lcid", sys() == usr());
    if (sys && slang)
        obs_yn("defaults", "system-langid-is-system-lcid-low", slang() == LANGIDFROMLCID(sys()));
    if (usr && ulang)
        obs_yn("defaults", "user-langid-is-user-lcid-low", ulang() == LANGIDFROMLCID(usr()));
    if (sys && sname && n2l) {
        sname(w_, LOCALE_NAME_MAX_LENGTH);
        obs_yn("defaults", "system-name-maps-to-system-lcid", n2l(w_, 0) == sys());
    }
    if (sys)
        obs_yn("defaults", "system-lcid-sort-id-0", SORTIDFROMLCID(sys()) == 0);
    if (uil && ulang)
        obs_yn("defaults", "ui-language-is-user-langid", uil() == ulang());
    if (suil && slang)
        obs_yn("defaults", "system-ui-language-is-system-langid", suil() == slang());
    if (thr && usr)
        obs_yn("defaults", "thread-locale-is-user-lcid", thr() == usr());
    if (sys)
        obs_yn("defaults", "system-lcid-is-0x409", sys() == 0x409);
    if (n2l) {
        GRE("defaults", "name-to-lcid-system-default", n2l(LOCALE_NAME_SYSTEM_DEFAULT, 0) == (sys ? sys() : 0));
        GREX("defaults", "name-to-lcid-invariant", n2l(L"", 0));
    }
}

void entry(void) {
    k32_ = GetModuleHandleA("kernel32.dll");
    if (!fam("number", number))
        goto end;
    if (!fam("currency", currency))
        goto end;
    if (!fam("date", date))
        goto end;
    if (!fam("time", timef))
        goto end;
    if (!fam("compare", compare))
        goto end;
    if (!fam("enum", enumerate))
        goto end;
    if (!fam("geo", geo))
        goto end;
    if (!fam("resolve", resolve_names))
        goto end;
    fam("defaults", defaults);
end:
    out("observe done 1\n");
    ExitProcess(0);
}
