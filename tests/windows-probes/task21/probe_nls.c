// M8b Task 21 (D183) native-Windows observation probe: kernel32's locale basics
// GetLocaleInfoA, GetLocaleInfoW, GetLocaleInfoEx, CompareStringW, GetDateFormatW
// and GetTimeFormatW. No CRT is linked. The probe holds no expected values and
// makes no verdicts. Build instructions and evidence limits are in README.md.
//
// Inputs: every call of tests/guest-progs/k32_nls_basics21.c (the D183 oracle
// case) and k32_nls_basics21_windows.c, each with the explicit English (United
// States) locale (LCID 0x409, name "en-US") and with the user default
// (LOCALE_USER_DEFAULT for the LCID functions, LOCALE_NAME_USER_DEFAULT for
// GetLocaleInfoEx); plus every retained LCTYPE with and without
// LOCALE_NOUSEROVERRIDE, `y`/`yy` year pictures, `g`/`gg` era pictures and the
// calendar's era strings, a matrix of time pictures and flags for the separators
// next to dropped seconds/minutes/markers, single-bit flag sweeps, and a
// CompareStringW pair matrix and sorted order for a fixed string list (the
// k32_nls_basics21 strings, crt::nls's tests, and more digit runs).
#include <windows.h>
#include <stddef.h>

#ifndef LOCALE_NAME_USER_DEFAULT
#define LOCALE_NAME_USER_DEFAULT NULL
#endif
#ifndef DATE_MONTHDAY
#define DATE_MONTHDAY 0x80 // Learn's GetDateFormatEx (Windows 10)
#endif
#ifndef CAL_SABBREVERASTRING
#define CAL_SABBREVERASTRING 0x39
#endif

void *__cdecl memset(void *d, int c, size_t n);
void *__cdecl memcpy(void *d, const void *s, size_t n);
#if defined(_MSC_VER)
#pragma function(memset, memcpy)
#endif
void *__cdecl memset(void *d, int c, size_t n) {
    volatile unsigned char *p = (volatile unsigned char *)d;
    while (n--) *p++ = (unsigned char)c;
    return d;
}
void *__cdecl memcpy(void *d, const void *s, size_t n) {
    volatile unsigned char *p = (volatile unsigned char *)d;
    const unsigned char *q = (const unsigned char *)s;
    while (n--) *p++ = *q++;
    return d;
}

// ---- line output
static char g_line[4096];
static unsigned g_len;
static int g_truncated;
static void ch(char c) {
    if (g_len < sizeof g_line - 32) g_line[g_len++] = c;
    else g_truncated = 1;
}
static void str(const char *s) {
    while (*s) ch(*s++);
}
static void dec(unsigned long long v) {
    char b[24];
    int n = 24;
    do b[--n] = (char)('0' + v % 10), v /= 10;
    while (v);
    while (n < 24) ch(b[n++]);
}
static void sdec(long long v) {
    if (v < 0) ch('-'), v = -v;
    dec((unsigned long long)v);
}
static void hex(unsigned long long v, unsigned digits) {
    char b[16];
    int n = 16;
    do b[--n] = "0123456789abcdef"[v & 15], v >>= 4;
    while (v || 16 - n < (int)digits);
    while (n < 16) ch(b[n++]);
}
static void endl(void) {
    DWORD w;
    if (g_truncated) str(" TRUNCATED"), g_truncated = 0;
    g_line[g_len++] = '\n';
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), g_line, g_len, &w, NULL);
    g_len = 0;
}
static void kv_dec(const char *k, long long v) {
    ch(' '), str(k), ch('='), sdec(v);
}
static void kv_hex(const char *k, unsigned long long v, unsigned digits) {
    ch(' '), str(k), ch('='), hex(v, digits);
}
static void wunit(WCHAR c) {
    if (c == '\\') str("\\\\");
    else if (c == '\r') str("\\r");
    else if (c == '\n') str("\\n");
    else if (c == '\t') str("\\t");
    else if (c >= 0x20 && c < 0x7f) ch((char)c);
    else str("\\u"), hex(c, 4);
}
// count < 0: up to the terminator (bounded); otherwise exactly count units.
static void wtext(const char *k, const WCHAR *s, int count) {
    ch(' '), str(k), ch('=');
    if (!s) {
        str("NULL");
        return;
    }
    ch('[');
    if (count < 0)
        for (int i = 0; i < 1024 && s[i]; i++) wunit(s[i]);
    else
        for (int i = 0; i < count; i++) wunit(s[i]);
    ch(']');
}
static void atext(const char *k, const char *s, int count) {
    ch(' '), str(k), str("=[");
    for (int i = 0; i < count; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '\\') str("\\\\");
        else if (c >= 0x20 && c < 0x7f) ch((char)c);
        else str("\\x"), hex(c, 2);
    }
    ch(']');
}
static void label(const char *kind, const char *what) {
    str(kind), str(" ["), str(what), ch(']');
}

static DWORD g_exception;
static int capture(EXCEPTION_POINTERS *ep) {
    g_exception = ep->ExceptionRecord->ExceptionCode;
    return EXCEPTION_EXECUTE_HANDLER;
}

#define UNITS 256
static WCHAR g_w[UNITS + 8];
static char g_a[UNITS * 2 + 8];
static void fill(void) {
    for (unsigned i = 0; i < UNITS + 8; i++) g_w[i] = 0xaaaa;
    // MSVC's signed char range includes -86; its stored byte is still 0xaa.
    for (unsigned i = 0; i < UNITS * 2 + 8; i++) g_a[i] = (char)(0xaa - 0x100);
}

// The result of a function that returns a count: ret, error (GetLastError after
// the call; SetLastError(0) before), exception; the text without its terminator
// when ret is within the buffer, and whether the unit at ret - 1 is a terminator.
static void wresult(int r, DWORD e, int cch, int number) {
    kv_dec("ret", r), kv_dec("error", r ? 0 : (long long)e), kv_hex("exception", g_exception, 8);
    if (number) {
        DWORD v;
        memcpy(&v, g_w, 4);
        kv_hex("raw4", v, 8), kv_dec("number", v);
    } else if (r > 0 && r <= cch) {
        wtext("text", g_w, r - 1), kv_dec("term", g_w[r - 1] == 0);
    }
    endl();
}

// ---- GetLocaleInfo*
static void gw(const char *what, LCID lcid, LCTYPE t, int cch, int null_buffer) {
    int r = 0;
    fill();
    g_exception = 0;
    SetLastError(0);
    __try {
        r = GetLocaleInfoW(lcid, t, null_buffer ? NULL : g_w, cch);
    } __except (capture(GetExceptionInformation())) {
    }
    DWORD e = GetLastError();
    label("GLIW", what), kv_hex("lcid", lcid, 4), kv_hex("type", t, 4), kv_dec("cch", cch), kv_dec("null_buffer", null_buffer);
    wresult(r, e, null_buffer ? 0 : cch, (t & LOCALE_RETURN_NUMBER) && r > 0 && !null_buffer);
}
static void gex(const char *what, const WCHAR *name, LCTYPE t, int cch, int null_buffer) {
    int r = 0;
    fill();
    g_exception = 0;
    SetLastError(0);
    __try {
        r = GetLocaleInfoEx(name, t, null_buffer ? NULL : g_w, cch);
    } __except (capture(GetExceptionInformation())) {
    }
    DWORD e = GetLastError();
    label("GLIEX", what), wtext("name", name, -1), kv_hex("type", t, 4), kv_dec("cch", cch), kv_dec("null_buffer", null_buffer);
    wresult(r, e, null_buffer ? 0 : cch, (t & LOCALE_RETURN_NUMBER) && r > 0 && !null_buffer);
}
static void ga(const char *what, LCID lcid, LCTYPE t, int cch, int null_buffer) {
    int r = 0;
    fill();
    g_exception = 0;
    SetLastError(0);
    __try {
        r = GetLocaleInfoA(lcid, t, null_buffer ? NULL : g_a, cch);
    } __except (capture(GetExceptionInformation())) {
    }
    DWORD e = GetLastError();
    label("GLIA", what), kv_hex("lcid", lcid, 4), kv_hex("type", t, 4), kv_dec("cch", cch), kv_dec("null_buffer", null_buffer);
    kv_dec("ret", r), kv_dec("error", r ? 0 : (long long)e), kv_hex("exception", g_exception, 8);
    if ((t & LOCALE_RETURN_NUMBER) && r > 0 && !null_buffer) {
        DWORD v;
        memcpy(&v, g_a, 4);
        kv_hex("raw4", v, 8), kv_dec("number", v);
    } else if (r > 0 && r <= cch && !null_buffer)
        atext("text", g_a, r - 1), kv_dec("term", g_a[r - 1] == 0);
    endl();
}

// Every LCTYPE k32_nls_basics21.c queries (D183's retained table).
static const LCTYPE k_types[] = {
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

static void locale_table(void) {
    for (unsigned i = 0; i < sizeof k_types / sizeof k_types[0]; i++) {
        LCTYPE t = k_types[i];
        gw("table en-US", 0x409, t, UNITS, 0);
        gw("table en-US no user override", 0x409, t | LOCALE_NOUSEROVERRIDE, UNITS, 0);
        gw("table user default", LOCALE_USER_DEFAULT, t, UNITS, 0);
        gex("table en-US", L"en-US", t, UNITS, 0);
        gex("table user default", LOCALE_NAME_USER_DEFAULT, t, UNITS, 0);
        ga("table en-US", 0x409, t, UNITS * 2, 0);
    }
}

static void locale_arguments(LCID lcid, const WCHAR *name) {
    gw("SNAME no user override", lcid, LOCALE_SNAME | LOCALE_NOUSEROVERRIDE, UNITS, 0);
    gw("genitive month 2", lcid, LOCALE_SMONTHNAME2 | LOCALE_RETURN_GENITIVE_NAMES, UNITS, 0);
    gw("number ACP", lcid, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, 2, 0);
    gw("number language", lcid, LOCALE_ILANGUAGE | LOCALE_RETURN_NUMBER, 2, 0);
    gw("number first day", lcid, LOCALE_IFIRSTDAYOFWEEK | LOCALE_RETURN_NUMBER, 2, 0);
    gw("number size", lcid, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, 0, 1);
    gw("number of a string field", lcid, LOCALE_SDECIMAL | LOCALE_RETURN_NUMBER, 2, 0);
    gw("number buffer too small", lcid, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, 1, 0);
    gw("size of SNAME", lcid, LOCALE_SNAME, 0, 1);
    gw("buffer too small", lcid, LOCALE_SNAME, 3, 0);
    gw("NULL buffer with a size", lcid, LOCALE_SNAME, 5, 1);
    gw("negative size", lcid, LOCALE_SNAME, -1, 0);
    gw("not an LCTYPE", lcid, 0xffff, 64, 0);
    gw("LCTYPE 0", lcid, 0, 64, 0);
    gw("LOCALE_FONTSIGNATURE", lcid, LOCALE_FONTSIGNATURE, 64, 0);
    gw("genitive day name", lcid, LOCALE_SDAYNAME1 | LOCALE_RETURN_GENITIVE_NAMES, 64, 0);
    ga("ISO 639", lcid, LOCALE_SISO639LANGNAME, 64, 0);
    ga("ISO 3166", lcid, LOCALE_SISO3166CTRYNAME, 64, 0);
    ga("long date", lcid, LOCALE_SLONGDATE, 64, 0);
    ga("size", lcid, LOCALE_SNAME, 0, 1);
    ga("number", lcid, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, 4, 0);
    ga("too small", lcid, LOCALE_SNAME, 2, 0);
    gex("Ex number", name, LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER, 2, 0);
    gex("Ex size of SNAME", name, LOCALE_SNAME, 0, 1);
    gex("Ex buffer too small", name, LOCALE_SNAME, 3, 0);
    gex("Ex genitive month 2", name, LOCALE_SMONTHNAME2 | LOCALE_RETURN_GENITIVE_NAMES, UNITS, 0);
}

static void locale_identities(void) {
    gw("bogus LCID", 0x12345, LOCALE_SNAME, 64, 0);
    static const LCID ids[] = {0, LOCALE_USER_DEFAULT, LOCALE_SYSTEM_DEFAULT, 0x409, LOCALE_INVARIANT, 0x407};
    for (unsigned i = 0; i < sizeof ids / sizeof ids[0]; i++) gw("LCID SNAME", ids[i], LOCALE_SNAME, 64, 0);
    static const WCHAR *const names[] = {NULL, L"en-US", L"en-us", L"EN-US", L"!x-sys-default-locale", L"", L"de-DE", L"xx-YY", L"en"};
    for (unsigned i = 0; i < sizeof names / sizeof names[0]; i++) {
        gex("name English language", names[i], LOCALE_SENGLISHLANGUAGENAME, 64, 0);
        gex("name SNAME", names[i], LOCALE_SNAME, 64, 0);
    }
}

// ---- GetDateFormatW / GetTimeFormatW
static SYSTEMTIME make(WORD y, WORD m, WORD dow, WORD d, WORD h, WORD mi, WORD s, WORD ms) {
    SYSTEMTIME t;
    t.wYear = y, t.wMonth = m, t.wDayOfWeek = dow, t.wDay = d, t.wHour = h, t.wMinute = mi, t.wSecond = s,
    t.wMilliseconds = ms;
    return t;
}
static void systemtime(const SYSTEMTIME *t) {
    if (!t) {
        str(" time=NULL");
        return;
    }
    str(" time="), dec(t->wYear), ch('-'), dec(t->wMonth), ch('-'), dec(t->wDay), str("/dow"), dec(t->wDayOfWeek),
        ch('/'), dec(t->wHour), ch(':'), dec(t->wMinute), ch(':'), dec(t->wSecond), ch('.'), dec(t->wMilliseconds);
}
static void gd(const char *what, LCID lcid, DWORD flags, const SYSTEMTIME *t, const WCHAR *fmt, int cch, int null_buffer) {
    int r = 0;
    fill();
    g_exception = 0;
    SetLastError(0);
    __try {
        r = GetDateFormatW(lcid, flags, t, fmt, null_buffer ? NULL : g_w, cch);
    } __except (capture(GetExceptionInformation())) {
    }
    DWORD e = GetLastError();
    label("DATE", what), kv_hex("lcid", lcid, 4), kv_hex("flags", flags, 8);
    systemtime(t), wtext("picture", fmt, -1), kv_dec("cch", cch), kv_dec("null_buffer", null_buffer);
    wresult(r, e, null_buffer ? 0 : cch, 0);
}
static void gt(const char *what, LCID lcid, DWORD flags, const SYSTEMTIME *t, const WCHAR *fmt, int cch, int null_buffer) {
    int r = 0;
    fill();
    g_exception = 0;
    SetLastError(0);
    __try {
        r = GetTimeFormatW(lcid, flags, t, fmt, null_buffer ? NULL : g_w, cch);
    } __except (capture(GetExceptionInformation())) {
    }
    DWORD e = GetLastError();
    label("TIME", what), kv_hex("lcid", lcid, 4), kv_hex("flags", flags, 8);
    systemtime(t), wtext("picture", fmt, -1), kv_dec("cch", cch), kv_dec("null_buffer", null_buffer);
    wresult(r, e, null_buffer ? 0 : cch, 0);
}

static void date_cases(LCID lcid) {
    // 2024-02-29 is a Thursday.
    SYSTEMTIME st = make(2024, 2, 0, 29, 13, 5, 9, 7), o;
    gd("short", lcid, 0, &st, NULL, UNITS, 0);
    gd("DATE_SHORTDATE", lcid, DATE_SHORTDATE, &st, NULL, UNITS, 0);
    gd("long", lcid, DATE_LONGDATE, &st, NULL, UNITS, 0);
    gd("year and month", lcid, DATE_YEARMONTH, &st, NULL, UNITS, 0);
    gd("no user override", lcid, LOCALE_NOUSEROVERRIDE, &st, NULL, UNITS, 0);
    gd("long no user override", lcid, DATE_LONGDATE | LOCALE_NOUSEROVERRIDE, &st, NULL, UNITS, 0);
    gd("alternate calendar", lcid, DATE_USE_ALT_CALENDAR, &st, NULL, UNITS, 0);
    gd("pictures", lcid, 0, &st, L"d dd ddd dddd ddddd M MM MMM MMMM MMMMM y yy yyy yyyy yyyyy", UNITS, 0);
    gd("Learn's example", lcid, 0, &st, L"ddd',' MMM dd yy", UNITS, 0);
    gd("quotes", lcid, 0, &st, L"'day' d 'it''s' '' x''y MMMM ''''yy", UNITS, 0);
    gd("other letters", lcid, 0, &st, L"h:m:s t abc", UNITS, 0);
    o = st, o.wDayOfWeek = 6;
    gd("wrong day of week", lcid, 0, &o, L"dddd", UNITS, 0);
    o = st, o.wHour = 99, o.wMilliseconds = 5000;
    gd("time members out of range", lcid, 0, &o, NULL, UNITS, 0);
    o = st, o.wYear = 1601, o.wMonth = 1, o.wDay = 1;
    gd("earliest date", lcid, 0, &o, L"dddd yyyy", UNITS, 0);
    o = st, o.wMonth = 13;
    gd("month 13", lcid, 0, &o, NULL, UNITS, 0);
    o = st, o.wDay = 0;
    gd("day 0", lcid, 0, &o, NULL, UNITS, 0);
    o = st, o.wYear = 1600;
    gd("year 1600", lcid, 0, &o, NULL, UNITS, 0);
    gd("a flag with a picture", lcid, DATE_LONGDATE, &st, L"d", UNITS, 0);
    gd("two format flags", lcid, DATE_LONGDATE | DATE_SHORTDATE, &st, NULL, UNITS, 0);
    gd("LOCALE_NOUSEROVERRIDE with a picture", lcid, LOCALE_NOUSEROVERRIDE, &st, L"d", UNITS, 0);
    gd("size", lcid, 0, &st, NULL, 0, 1);
    gd("buffer too small", lcid, 0, &st, NULL, 4, 0);
    gd("NULL buffer with a size", lcid, 0, &st, NULL, 5, 1);
    gd("negative size", lcid, 0, &st, NULL, -1, 0);
    gd("today", lcid, 0, NULL, L"yyyy", UNITS, 0);
    // k32_nls_basics21_windows.c
    o = make(2023, 2, 0, 29, 13, 5, 9, 0);
    gd("February 29, 2023", lcid, 0, &o, NULL, UNITS, 0);
    gd("unknown date flag 100", lcid, 0x100, &st, NULL, UNITS, 0);
    gd("DATE_LTRREADING", lcid, DATE_LTRREADING, &st, NULL, UNITS, 0);
    gd("DATE_RTLREADING", lcid, DATE_RTLREADING, &st, NULL, UNITS, 0);
    gd("DATE_AUTOLAYOUT", lcid, DATE_AUTOLAYOUT, &st, NULL, UNITS, 0);
    gd("DATE_MONTHDAY", lcid, DATE_MONTHDAY, &st, NULL, UNITS, 0);
}

static void time_cases(LCID lcid) {
    SYSTEMTIME st = make(2024, 2, 0, 29, 13, 5, 9, 7), o;
    SYSTEMTIME m = make(2024, 1, 1, 1, 0, 0, 0, 0);
    gt("default", lcid, 0, &st, NULL, UNITS, 0);
    gt("pictures", lcid, 0, &st, L"h hh hhh H HH m mm s ss t tt ttt", UNITS, 0);
    gt("midnight", lcid, 0, &m, NULL, UNITS, 0);
    m.wHour = 12;
    gt("noon", lcid, 0, &m, NULL, UNITS, 0);
    m.wHour = 23, m.wMinute = 59, m.wSecond = 59, m.wMilliseconds = 999;
    gt("last second", lcid, 0, &m, NULL, UNITS, 0);
    gt("TIME_NOSECONDS", lcid, TIME_NOSECONDS, &st, NULL, UNITS, 0);
    gt("TIME_NOMINUTESORSECONDS", lcid, TIME_NOMINUTESORSECONDS, &st, NULL, UNITS, 0);
    gt("TIME_NOTIMEMARKER", lcid, TIME_NOTIMEMARKER, &st, NULL, UNITS, 0);
    gt("TIME_FORCE24HOURFORMAT", lcid, TIME_FORCE24HOURFORMAT, &st, NULL, UNITS, 0);
    gt("24 hours without marker", lcid, TIME_FORCE24HOURFORMAT | TIME_NOTIMEMARKER, &st, NULL, UNITS, 0);
    gt("no seconds in a picture", lcid, TIME_NOSECONDS, &st, L"hh'h'mm'm'ss's' tt", UNITS, 0);
    gt("Learn's example", lcid, 0, &m, L"hh':'mm':'ss tt", UNITS, 0);
    gt("quoted", lcid, 0, &st, L"'at' h 'o''clock'", UNITS, 0);
    o = st, o.wMonth = 13, o.wYear = 1;
    gt("date members out of range", lcid, 0, &o, NULL, UNITS, 0);
    o = st, o.wHour = 24;
    gt("hour 24", lcid, 0, &o, NULL, UNITS, 0);
    o = st, o.wMinute = 60;
    gt("minute 60", lcid, 0, &o, NULL, UNITS, 0);
    o = st, o.wMilliseconds = 1000;
    gt("milliseconds 1000", lcid, 0, &o, NULL, UNITS, 0);
    gt("LOCALE_NOUSEROVERRIDE with a picture", lcid, LOCALE_NOUSEROVERRIDE, &st, L"h", UNITS, 0);
    gt("LOCALE_NOUSEROVERRIDE", lcid, LOCALE_NOUSEROVERRIDE, &st, NULL, UNITS, 0);
    gt("size", lcid, 0, &st, NULL, 0, 1);
    gt("buffer too small", lcid, 0, &st, NULL, 4, 0);
    gt("now", lcid, 0, NULL, L"HH", UNITS, 0);
    // k32_nls_basics21_windows.c
    gt("TIME_NOTIMEMARKER marker first", lcid, TIME_NOTIMEMARKER, &st, L"tt h:mm", UNITS, 0);
    gt("unknown time flag 10", lcid, 0x10, &st, NULL, UNITS, 0);
}

// `y` vs `yy`: years whose last digit and last two digits differ visibly.
static void year_pictures(void) {
    static const WORD years[] = {2024, 2009, 2010, 2000, 2001, 1999, 1601, 9999};
    static const WCHAR *const pics[] = {L"y", L"yy", L"yyy", L"yyyy", L"yyyyy", L"yyyyyy", L"'<'y'>'", L"M/d/y", L"y yy"};
    for (unsigned i = 0; i < sizeof years / sizeof years[0]; i++) {
        SYSTEMTIME t = make(years[i], 3, 0, 7, 0, 0, 0, 0);
        for (unsigned p = 0; p < sizeof pics / sizeof pics[0]; p++) gd("year picture", 0x409, 0, &t, pics[p], UNITS, 0);
    }
}

// The era: `g` pictures and the calendar's era strings ("A.D." in D183).
static void era(void) {
    static const WORD years[] = {2024, 1601, 30827};
    static const WCHAR *const pics[] = {L"g", L"gg", L"ggg", L"gggg", L"g yyyy", L"gg yyyy", L"yyyy g", L"'g'g"};
    for (unsigned i = 0; i < sizeof years / sizeof years[0]; i++) {
        SYSTEMTIME t = make(years[i], 3, 0, 7, 0, 0, 0, 0);
        for (unsigned p = 0; p < sizeof pics / sizeof pics[0]; p++) {
            gd("era picture", 0x409, 0, &t, pics[p], UNITS, 0);
            gd("era picture user default", LOCALE_USER_DEFAULT, 0, &t, pics[p], UNITS, 0);
        }
        gd("era picture alternate calendar", 0x409, DATE_USE_ALT_CALENDAR, &t, L"gg yyyy", UNITS, 0);
    }
    static const struct {
        const char *name;
        CALTYPE type;
    } cal[] = {{"CAL_SERASTRING", CAL_SERASTRING}, {"CAL_SABBREVERASTRING", CAL_SABBREVERASTRING}};
    static const LCID ids[] = {0x409, LOCALE_USER_DEFAULT};
    for (unsigned l = 0; l < 2; l++)
        for (unsigned i = 0; i < 2; i++) {
            int r = 0;
            fill();
            g_exception = 0;
            SetLastError(0);
            __try {
                r = GetCalendarInfoW(ids[l], CAL_GREGORIAN, cal[i].type, g_w, UNITS, NULL);
            } __except (capture(GetExceptionInformation())) {
            }
            DWORD e = GetLastError();
            label("CAL", cal[i].name), kv_hex("lcid", ids[l], 4), kv_dec("calendar", CAL_GREGORIAN);
            wresult(r, e, UNITS, 0);
        }
}

// Separators next to dropped seconds, minutes and markers.
static void time_separators(void) {
    static const DWORD flags[] = {0,
                                  TIME_NOSECONDS,
                                  TIME_NOMINUTESORSECONDS,
                                  TIME_NOTIMEMARKER,
                                  TIME_NOSECONDS | TIME_NOTIMEMARKER,
                                  TIME_NOMINUTESORSECONDS | TIME_NOTIMEMARKER,
                                  TIME_FORCE24HOURFORMAT,
                                  TIME_FORCE24HOURFORMAT | TIME_NOSECONDS,
                                  TIME_FORCE24HOURFORMAT | TIME_NOMINUTESORSECONDS};
    static const WCHAR *const pics[] = {
        NULL,          L"h:mm:ss tt",   L"hh'h'mm'm'ss's' tt", L"tt h:mm:ss", L"h:mm:ss",       L"h.mm.ss tt",
        L"h:mm:ss  tt", L"h:mm:ss' 'tt", L"h:mm:sstt",          L"h:mm tt",    L"h:ss tt",       L"ss:mm:h tt",
        L"HH:mm:ss",   L"tt h:mm",      L"h' h 'mm' m 'ss' s'", L"h:mm:ss 'x' tt", L"tt, h:mm:ss", L"h:mm:ss, tt",
        L"h mm ss tt", L"tt",           L"h-mm-ss-tt",
    };
    SYSTEMTIME st = make(2024, 2, 0, 29, 13, 5, 9, 7);
    for (unsigned f = 0; f < sizeof flags / sizeof flags[0]; f++)
        for (unsigned p = 0; p < sizeof pics / sizeof pics[0]; p++) gt("separators", 0x409, flags[f], &st, pics[p], UNITS, 0);
}

static void flag_sweeps(void) {
    SYSTEMTIME st = make(2024, 2, 0, 29, 13, 5, 9, 7);
    for (unsigned b = 0; b < 32; b++) {
        gd("date flag bit", 0x409, 1u << b, &st, NULL, UNITS, 0);
        gd("date flag bit with picture", 0x409, 1u << b, &st, L"d", UNITS, 0);
    }
    for (unsigned b = 0; b < 32; b++) {
        gt("time flag bit", 0x409, 1u << b, &st, NULL, UNITS, 0);
        gt("time flag bit with picture", 0x409, 1u << b, &st, L"h", UNITS, 0);
    }
}

// ---- CompareStringW
static int gc_quiet(LCID lcid, DWORD flags, const WCHAR *a, int na, const WCHAR *b, int nb, DWORD *e) {
    int r = 0;
    g_exception = 0;
    SetLastError(0);
    __try {
        r = CompareStringW(lcid, flags, a, na, b, nb);
    } __except (capture(GetExceptionInformation())) {
    }
    *e = GetLastError();
    return r;
}
static void gc(const char *what, LCID lcid, DWORD flags, const WCHAR *a, int na, const WCHAR *b, int nb) {
    DWORD e;
    int r = gc_quiet(lcid, flags, a, na, b, nb, &e);
    label("CMP", what), kv_hex("lcid", lcid, 4), kv_hex("flags", flags, 8);
    wtext("a", a, na), kv_dec("na", na), wtext("b", b, nb), kv_dec("nb", nb);
    kv_dec("ret", r), kv_dec("error", r ? 0 : (long long)e), kv_hex("exception", g_exception, 8);
    endl();
}

static void compare_cases(LCID lcid) {
    gc("equal", lcid, 0, L"abc", -1, L"abc", -1);
    gc("less", lcid, 0, L"abc", -1, L"abd", -1);
    gc("prefix", lcid, 0, L"ab", -1, L"abc", -1);
    gc("a A", lcid, 0, L"a", -1, L"A", -1);
    gc("A b", lcid, 0, L"A", -1, L"b", -1);
    gc("Ab ab", lcid, 0, L"Ab", -1, L"ab", -1);
    gc("aB Ab", lcid, 0, L"aB", -1, L"Ab", -1);
    gc("Ab ac", lcid, 0, L"Ab", -1, L"ac", -1);
    gc("NORM_IGNORECASE", lcid, NORM_IGNORECASE, L"ABC", -1, L"abc", -1);
    gc("LINGUISTIC_IGNORECASE", lcid, LINGUISTIC_IGNORECASE, L"ABC", -1, L"abc", -1);
    gc("digits before letters", lcid, 0, L"9", -1, L"a", -1);
    gc("10 9", lcid, 0, L"10", -1, L"9", -1);
    gc("SORT_DIGITSASNUMBERS 2 10", lcid, SORT_DIGITSASNUMBERS, L"2", -1, L"10", -1);
    static const WCHAR *const word[] = {L"billet", L"bills", L"bill's", L"cannot", L"cant", L"can't", L"con", L"coop", L"co-op"};
    static const WCHAR *const strs[] = {L"bill's", L"billet", L"bills", L"can't", L"cannot", L"cant", L"co-op", L"con", L"coop"};
    for (int i = 0; i < 9; i += 3) {
        gc("word sort 1", lcid, 0, word[i], -1, word[i + 1], -1);
        gc("word sort 2", lcid, 0, word[i + 1], -1, word[i + 2], -1);
        gc("string sort 1", lcid, SORT_STRINGSORT, strs[i], -1, strs[i + 1], -1);
        gc("string sort 2", lcid, SORT_STRINGSORT, strs[i + 1], -1, strs[i + 2], -1);
    }
    gc("NORM_IGNORESYMBOLS", lcid, NORM_IGNORESYMBOLS, L"co-op", -1, L"coop", -1);
    gc("hyphen positions", lcid, 0, L"a-bc", -1, L"ab-c", -1);
    gc("hyphen count", lcid, 0, L"a-b", -1, L"a--b", -1);
    gc("apostrophe hyphen", lcid, 0, L"a'", -1, L"a-", -1);
    gc("apostrophe hyphen, string sort", lcid, SORT_STRINGSORT, L"a'", -1, L"a-", -1);
    gc("empty", lcid, 0, L"", -1, L"", -1);
    gc("empty hyphen", lcid, 0, L"", -1, L"-", -1);
    gc("counted", lcid, 0, L"abcX", 3, L"abcY", 3);
    gc("ignorable flags", lcid, NORM_IGNORENONSPACE | NORM_IGNOREKANATYPE | NORM_IGNOREWIDTH | NORM_LINGUISTIC_CASING,
       L"Ab", -1, L"ab", -1);
    gc("LOCALE_USE_CP_ACP", lcid, LOCALE_USE_CP_ACP, L"a", -1, L"a", -1);
    gc("NULL", lcid, 0, NULL, -1, L"a", -1);
    gc("unknown flag", lcid, 0x100, L"a", -1, L"a", -1);
    // k32_nls_basics21_windows.c
    gc("space", lcid, 0, L"a b", -1, L"ab", -1);
    gc("Latin-1", lcid, 0, L"\x00e9", -1, L"e", -1);
    gc("embedded NUL", lcid, 0, L"a\0b", 3, L"a\0b", 3);
}

// The tie-break list: k32_nls_basics21's strings, crt::nls's word_and_string_sort
// strings and more digit runs (leading zeros for SORT_DIGITSASNUMBERS).
static const WCHAR *const k_sort[] = {
    L"",      L"-",     L"'",     L"a",      L"A",     L"b",     L"B",      L"ab",     L"aB",    L"Ab",
    L"AB",    L"abc",   L"ABC",   L"abd",    L"ac",    L"a-",    L"a'",     L"a-b",    L"a--b",  L"a'b",
    L"a-bc",  L"ab-c",  L"9",     L"10",     L"2",     L"02",    L"007",    L"7",      L"a2",    L"a10",
    L"a02",   L"billet", L"bills", L"bill's", L"cannot", L"cant", L"can't", L"con",    L"coop",  L"co-op",
};
#define NSORT (sizeof k_sort / sizeof k_sort[0])
static const DWORD k_sort_flags[] = {0, SORT_STRINGSORT, NORM_IGNORECASE, NORM_IGNORESYMBOLS, SORT_DIGITSASNUMBERS,
                                     SORT_STRINGSORT | SORT_DIGITSASNUMBERS};

static void compare_matrix(void) {
    for (unsigned f = 0; f < sizeof k_sort_flags / sizeof k_sort_flags[0]; f++) {
        DWORD flags = k_sort_flags[f];
        for (unsigned i = 0; i < NSORT; i++)
            for (unsigned j = i + 1; j < NSORT; j++) gc("pair", 0x409, flags, k_sort[i], -1, k_sort[j], -1);
        // Insertion sort by CompareStringW (stable; a failed compare counts as
        // equal and is counted), printed as one line per flag set.
        unsigned order[NSORT], failures = 0;
        for (unsigned i = 0; i < NSORT; i++) order[i] = i;
        for (unsigned i = 1; i < NSORT; i++) {
            unsigned v = order[i], j = i;
            while (j > 0) {
                DWORD e;
                int r = gc_quiet(0x409, flags, k_sort[order[j - 1]], -1, k_sort[v], -1, &e);
                if (r == 0) failures++;
                if (r != CSTR_GREATER_THAN) break;
                order[j] = order[j - 1], j--;
            }
            order[j] = v;
        }
        str("ORDER"), kv_hex("lcid", 0x409, 4), kv_hex("flags", flags, 8), kv_dec("failed_compares", failures), str(" list=[");
        for (unsigned i = 0; i < NSORT; i++) {
            if (i) ch(',');
            ch('"');
            for (const WCHAR *s = k_sort[order[i]]; *s; s++) wunit(*s);
            ch('"');
        }
        ch(']'), endl();
    }
}

static void environment(void) {
    WCHAR name[LOCALE_NAME_MAX_LENGTH];
    str("INFO format=1 probe=task21_nls"), endl();
    str("ENV"), kv_hex("user_lcid", GetUserDefaultLCID(), 4), kv_hex("system_lcid", GetSystemDefaultLCID(), 4),
        kv_hex("thread_locale", GetThreadLocale(), 4), kv_hex("user_ui_language", GetUserDefaultUILanguage(), 4),
        kv_hex("system_ui_language", GetSystemDefaultUILanguage(), 4), kv_dec("acp", GetACP()), kv_dec("oemcp", GetOEMCP());
    endl();
    int r = GetUserDefaultLocaleName(name, LOCALE_NAME_MAX_LENGTH);
    str("ENV user_locale_name"), kv_dec("ret", r);
    if (r) wtext("name", name, -1);
    endl();
    r = GetSystemDefaultLocaleName(name, LOCALE_NAME_MAX_LENGTH);
    str("ENV system_locale_name"), kv_dec("ret", r);
    if (r) wtext("name", name, -1);
    endl();
    SetLastError(0);
    LCID id = LocaleNameToLCID(L"en-US", 0);
    str("ENV LocaleNameToLCID en-US"), kv_hex("lcid", id, 4), kv_dec("error", id ? 0 : GetLastError()), endl();
    // The probe's explicit en-US LCID for the LCID functions is 0x409.
}


// D188 next-run observations. Original observations above retain their inputs.
static void next_time_hex(const WCHAR *picture, DWORD flags, WORD hour) {
    SYSTEMTIME st=make(2024,2,0,29,hour,5,9,7);
    int ret=0; fill(); g_exception=0; SetLastError(0);
    __try {ret=GetTimeFormatW(0x409,flags,&st,picture,g_w,UNITS);}
    __except(capture(GetExceptionInformation())) {}
    DWORD error=GetLastError();
    label("NEXT_TIME_HEX","D188 quotes/ttt"),wtext("picture",picture,-1);
    kv_dec("hour",hour),kv_hex("flags",flags,8),kv_dec("ret",ret),kv_dec("error",ret?0:error);
    kv_hex("exception",g_exception,8),str(" raw=[");
    unsigned n=ret>0 && ret<UNITS? (unsigned)ret+2:24;
    for(unsigned i=0;i<n;i++){if(i)ch(',');hex(g_w[i],4);}ch(']');endl();
}
static void next_nls(void) {
    static const struct {const char *name;const WCHAR *a,*b;} pairs[]={
        {"D185 Thai prevowel",L"\x0e40\x0e01",L"\x0e01\x0e40"},
        {"D185 Hangul jamo",L"\xac00",L"\x1100\x1161"},
        {"D185 hiragana katakana",L"\x3042",L"\x30a2"},
        {"D185 halfwidth fullwidth kana",L"\xff71",L"\x30a2"},
        {"D185 fullwidth B versus b",L"\xff22",L"b"},
    };
    static const DWORD compare_flags[]={0,NORM_IGNORECASE,NORM_IGNOREKANATYPE,NORM_IGNOREWIDTH,
        NORM_IGNORECASE|NORM_IGNOREWIDTH,NORM_IGNOREKANATYPE|NORM_IGNOREWIDTH,SORT_STRINGSORT};
    for(unsigned i=0;i<sizeof pairs/sizeof pairs[0];i++)
        for(unsigned f=0;f<sizeof compare_flags/sizeof compare_flags[0];f++) {
            gc(pairs[i].name,0x409,compare_flags[f],pairs[i].a,-1,pairs[i].b,-1);
            gc(pairs[i].name,0x409,compare_flags[f],pairs[i].b,-1,pairs[i].a,-1);
        }
    static const WCHAR *const pictures[]={L"t",L"tt",L"ttt",L"tttt",L"t tt ttt tttt",
        L"h hh hhh H HH m mm s ss t tt ttt",L"hh'h'mm'm'ss's' tt",L"h:mm:ss' 'tt",
        L"h' h 'mm' m 'ss' s'",L"h mm ss tt",L"hh'h'mm'm'ss'X' tt",L"hh'h'mm'm'ss's' ttt",
        L"h:mm:ss 'x' tt",L"h:mm:ss  tt",L"'tt' tt",L"tt 'tt'",L"h:mm:ss tt"};
    static const DWORD timeflags[]={0,1,2,4,6,5,8,10,9};
    static const WORD hours[]={0,1,11,12,13,23};
    for(unsigned h=0;h<sizeof hours/sizeof hours[0];h++)
        for(unsigned f=0;f<sizeof timeflags/sizeof timeflags[0];f++)
            for(unsigned i=0;i<sizeof pictures/sizeof pictures[0];i++)next_time_hex(pictures[i],timeflags[f],hours[h]);
    SYSTEMTIME st=make(2024,2,0,29,13,5,9,7);
    static const WCHAR *const datepics[]={NULL,L"d",L"yyyy-MM-dd",L"d 'abc' MMMM yyyy",L"d '\x0627' MMMM yyyy"};
    static const DWORD layout[]={DATE_LTRREADING,DATE_RTLREADING,DATE_AUTOLAYOUT,
        DATE_LTRREADING|DATE_RTLREADING,DATE_LONGDATE|DATE_LTRREADING,DATE_YEARMONTH|DATE_RTLREADING};
    for(unsigned f=0;f<sizeof layout/sizeof layout[0];f++)
        for(unsigned i=0;i<sizeof datepics/sizeof datepics[0];i++)gd("NEXT reading-layout partial",0x409,layout[f],&st,datepics[i],UNITS,0);
    // Binary FONTSIGNATURE has no text terminator: dump all16 returned units
    // plus guards. Retained locale/font-data scope remains partial.
    fill();int r=GetLocaleInfoW(0x409,LOCALE_FONTSIGNATURE,g_w,UNITS);
    label("NEXT_FONT_HEX","en-US partial"),kv_dec("ret",r),str(" raw=[");
    for(unsigned i=0;i<20;i++){if(i)ch(',');hex(g_w[i],4);}ch(']');endl();
    static const WCHAR *const names[]={L"",L"de-DE",L"xx-YY",L"en"};
    for(unsigned i=0;i<sizeof names/sizeof names[0];i++) {
        gex("NEXT additional-locale partial",names[i],LOCALE_SNAME,UNITS,0);
        gex("NEXT additional-locale partial",names[i],LOCALE_SENGLISHLANGUAGENAME,UNITS,0);
        gex("NEXT additional-locale size",names[i],LOCALE_SNAME,0,1);
    }
    SYSTEMTIME before,after;GetLocalTime(&before);
    gd("NEXT live-date bounded",0x409,0,NULL,L"yyyy-MM-dd",UNITS,0);
    gt("NEXT live-time bounded",0x409,0,NULL,L"HH:mm:ss",UNITS,0);GetLocalTime(&after);
    str("NEXT_CLOCK before"),systemtime(&before),endl();str("NEXT_CLOCK after"),systemtime(&after),endl();
}

void probe_entry(void) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    environment();
    locale_table();
    locale_arguments(0x409, L"en-US");
    locale_arguments(LOCALE_USER_DEFAULT, LOCALE_NAME_USER_DEFAULT);
    locale_identities();
    date_cases(0x409);
    date_cases(LOCALE_USER_DEFAULT);
    time_cases(0x409);
    time_cases(LOCALE_USER_DEFAULT);
    year_pictures();
    era();
    time_separators();
    flag_sweeps();
    compare_cases(0x409);
    compare_cases(LOCALE_USER_DEFAULT);
    compare_matrix();
    next_nls();
    str("END"), endl();
    ExitProcess(0);
}
