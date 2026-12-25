// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: advapi32
//
// Observation only (M11): what kernel32, ntdll, advapi32 and shlwapi do with
// calendars, formats, scripts and text where D1279 and D1324 infer, or know it
// from Wine alone. It checks nothing and changes no locale setting.
//
// The questions, the ones a wrong answer hurts most first:
//   calls       which calendar prototype holds: each argument order of the
//               undocumented functions, with answers that tell them apart
//   shlwapi     by how many characters StrNCat, StrCatBuff and StrCpyN cut,
//               also before a page that cannot be written
//   shell       sizes as text next to a unit and below 0, URLs with ".." above
//               the root, missing and opaque parts, StrRStrI across its end,
//               StrFromTimeInterval's rounding, StrToInt with blanks and "+"
//   unicode     IsTextUnicode and RtlIsTextUnicode, test by test
//   calendars   ranges and conversions of every calendar, eras, errors,
//               dates put right, the two-digit year's limit
//   umalqura    the length of each month Windows' table has
//   formats     GetCalendarDateFormat, GetDurationFormatEx, EnumDateFormats
//   scripts     GetStringScripts, VerifyScripts, IsNLSDefinedString, versions
//   types       GetStringType of the letters without a case
#include "m11_waves.h"
#include <shlwapi.h>

// In the SDK's winnls.h, not in the toolchain's.
typedef struct {
    UINT cal, era, year, month, day, weekday, hour, minute, second, tick;
} Date;
F(BOOL WINAPI, ConvertSystemTimeToCalDateTime, (const SYSTEMTIME *, UINT, Date *));
F(BOOL WINAPI, ConvertCalDateTimeToSystemTime, (const Date *, SYSTEMTIME *));
F(BOOL WINAPI, AdjustCalendarDate, (Date *, UINT, int));
F(BOOL WINAPI, GetCalendarSupportedDateRange, (UINT, Date *, Date *));
F(BOOL WINAPI, UpdateCalendarDayOfWeek, (Date *));

static int calendar_calls(void) {
    return HAS(k32, ConvertSystemTimeToCalDateTime) && HAS(k32, ConvertCalDateTimeToSystemTime) && HAS(k32, AdjustCalendarDate) && HAS(k32, GetCalendarSupportedDateRange) &&
           HAS(k32, UpdateCalendarDayOfWeek);
}
static void put_date(const Date *d) {
    printf("cal %u era %u %u-%u-%u weekday %u %u:%u:%u.%u", d->cal, d->era, d->year, d->month, d->day, d->weekday, d->hour, d->minute, d->second, d->tick);
}

// ---------------------------------------------------------------- undocumented calls

typedef ULONG_PTR A;
typedef int(WINAPI *Fn)(A, A, A, A, A, A);

static void calls(void) {
#ifdef __i386__
    printf("only a 64-bit program can ask with more arguments than a function takes\n");
#else
    static const struct {
        const char *name;
        int n;
        A a[5];
        const char *as;
    } q[] = {
        // February of a leap year, whose numbers do not fit the other order.
        {"GetCalendarDaysInMonth", 4, {1, 2024, 2, 1}, "cal, year, month, era"},
        {"GetCalendarDaysInMonth", 4, {1, 1, 2024, 2}, "cal, era, year, month"},
        {"GetCalendarDaysInMonth", 3, {1, 2024, 2, 0}, "cal, year, month, era 0"},
        {"GetCalendarDaysInMonth", 4, {8, 5784, 6, 1}, "Hebrew, year, month, era"},
        {"GetCalendarDaysInMonth", 4, {3, 5, 2, 5}, "Japanese, year, month, era 5"},
        {"GetCalendarDaysInMonth", 4, {1, 2024, 13, 1}, "month 13"},
        {"GetCalendarMonthsInYear", 3, {8, 5784, 1}, "Hebrew, year, era"},
        {"GetCalendarMonthsInYear", 3, {8, 1, 5784}, "Hebrew, era, year"},
        {"GetCalendarMonthsInYear", 3, {1, 2024, 1}, "cal, year, era"},
        {"IsCalendarLeapYear", 3, {1, 2024, 1}, "cal, year, era"},
        {"IsCalendarLeapYear", 3, {1, 1, 2024}, "cal, era, year"},
        {"IsCalendarLeapMonth", 4, {8, 5784, 6, 1}, "Hebrew, year, month 6, era"},
        {"IsCalendarLeapMonth", 4, {8, 5784, 7, 1}, "Hebrew, year, month 7, era"},
        {"IsCalendarLeapMonth", 4, {8, 1, 5784, 6}, "Hebrew, era, year, month 6"},
        {"IsCalendarLeapDay", 5, {1, 2024, 2, 29, 1}, "cal, year, month, day, era"},
        {"IsCalendarLeapDay", 5, {1, 1, 2024, 2, 29}, "cal, era, year, month, day"},
        {"IsCalendarLeapDay", 5, {1, 2024, 2, 28, 1}, "the 28th"},
        {"IsCalendarLeapDay", 5, {8, 5784, 6, 30, 1}, "Hebrew, month 6, the 30th"},
        {"IsCalendarLeapDay", 5, {6, 1445, 12, 30, 1}, "Hijri, month 12, the 30th"},
        {"ConvertNLSDayOfWeekToWin32DayOfWeek", 1, {0}, "0"},
        {"ConvertNLSDayOfWeekToWin32DayOfWeek", 1, {6}, "6"},
        {"ConvertNLSDayOfWeekToWin32DayOfWeek", 1, {7}, "7"},
    };
    for (int i = 0; i < COUNT(q); i++) {
        Fn f = (Fn)(void *)GetProcAddress(k32, q[i].name);
        if (!f) {
            missing(q[i].name);
            continue;
        }
        printf("%s(%s)", q[i].name, q[i].as);
        PL("", f(q[i].a[0], q[i].a[1], q[i].a[2], q[i].a[3], q[i].a[4], 0));
    }
#endif
    typedef BOOL(WINAPI * Two)(const Date *, const Date *, int *);
    static const char *const two[] = {"CompareCalendarDates", "GetCalendarDifferenceInDays"};
    Date a = {1, 1, 2024, 2, 28, 3, 0, 0, 0, 0}, b = {1, 1, 2024, 3, 2, 6, 5, 0, 0, 0}, later = a, other = {8, 1, 5784, 6, 19, 3, 0, 0, 0, 0};
    later.hour = 23;
    for (int k = 0; k < 2; k++) {
        Two f = (Two)(void *)GetProcAddress(k32, two[k]);
        if (!f) {
            missing(two[k]);
            continue;
        }
        int r = 777;
        printf("%s", two[k]);
        P("(28 February, 2 March)", f(&a, &b, &r));
        printf(" gives %d, ", r);
        r = 777;
        P("the other way", f(&b, &a, &r));
        printf(" gives %d, ", r);
        r = 777;
        P("same day, other hour", f(&a, &later, &r));
        printf(" gives %d, ", r);
        r = 777;
        P("the same day in the Hebrew calendar", f(&a, &other, &r));
        printf(" gives %d, ", r);
        PL("without a result", f(&a, &b, NULL));
    }
}

// ---------------------------------------------------------------- shlwapi

static void shlwapi(void) {
    HMODULE m = LoadLibraryA("shlwapi.dll");
    for (int n = -1; n <= 8; n++) {
        static const char *const an[] = {"StrNCatA", "StrCatBuffA", "StrCpyNA", "StrNCpyA"};
        static const char *const wn[] = {"StrNCatW", "StrCatBuffW", "StrCpyNW", "StrNCpyW", "StrCatChainW"};
        for (int k = 0; k < 4; k++) {
            char to[16] = "ab\0~~~~~~~~~~~~";
            char *(WINAPI * f)(char *, const char *, int) = (void *)GetProcAddress(m, an[k]);
            if (!f) {
                if (!n)
                    missing(an[k]);
                continue;
            }
            char *r = NULL;
            GUARD(r = f(to, "cdefg", n));
            printf("%s of \"cdefg\" to \"ab\", %d: ", an[k], n);
            raised ? printf("exception %lx ", raised) : 0;
            put_a(to, 10);
            printf(" returns it %d\n", r == to);
        }
        for (int k = 0; k < 4; k++) {
            WCHAR to[16] = L"ab\0~~~~~~~~~~~~";
            WCHAR *(WINAPI * f)(WCHAR *, const WCHAR *, int) = (void *)GetProcAddress(m, wn[k]);
            if (!f) {
                if (!n)
                    missing(wn[k]);
                continue;
            }
            WCHAR *r = NULL;
            GUARD(r = f(to, L"cdefg", n));
            printf("%s of \"cdefg\" to \"ab\", %d: ", wn[k], n);
            raised ? printf("exception %lx ", raised) : 0;
            put_w(to, 10);
            printf(" returns it %d\n", r == to);
        }
    }
    DWORD(WINAPI * chain)(WCHAR *, DWORD, DWORD, const WCHAR *) = (void *)GetProcAddress(m, "StrCatChainW");
    if (chain)
        for (DWORD at = 0; at <= 9; at += 1) {
            WCHAR to[16] = L"ab\0~~~~~~~~~~~~";
            printf("StrCatChainW, room 6 at %lu: ", at);
            P("", chain(to, 6, at, L"cdefg"));
            put_w(to, 10);
            printf("\n");
        }
}

/// `f(to, from, n)` with "ab" in a buffer of `room` characters before a page
/// that cannot be touched.
static void at_the_end(HMODULE m, const char *name, int wide, int room, int n) {
    int unit = wide ? 2 : 1;
    void *(WINAPI * f)(void *, const void *, int) = (void *)GetProcAddress(m, name);
    if (!f)
        return;
    BYTE *page = VirtualAlloc(NULL, 0x2000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(page + 0x1000, 0x1000, PAGE_NOACCESS, &old);
    BYTE *to = page + 0x1000 - room * unit;
    wide ? memcpy(to, L"ab", 6) : memcpy(to, "ab", 3);
    GUARD(f(to, wide ? (const void *)L"cdefg" : "cdefg", n));
    printf("%s, room for %d, count %d: ", name, room, n);
    raised ? printf("exception %lx ", raised) : 0;
    wide ? put_w((WCHAR *)to, room) : put_a((char *)to, room);
    printf("\n");
    VirtualFree(page, 0, MEM_RELEASE);
}

static HMODULE shl;
#define S(type, name, args) type(WINAPI *name##_) args = (type(WINAPI *) args)(void *)GetProcAddress(shl, #name)

static void shell(void) {
    shl = LoadLibraryA("shlwapi.dll");
    static const char *const names[] = {"StrNCatA", "StrNCatW", "StrCatBuffA", "StrCatBuffW", "StrCpyNA", "StrCpyNW"};
    for (int k = 0; k < COUNT(names); k++)
        for (int room = 4; room <= 5; room++)
            for (int n = 1; n <= 5; n++)
                at_the_end(shl, names[k], k & 1, room, n);
    static const LONGLONG sizes[] = {0, 1, 999, 1000, 1001, 1023, 1024, 1025, 10239, 10240, 102399, 102400, 1000 * 1024, 1000 * 1024 - 1, 1023 * 1024, 1023 * 1024 + 1023, 1048576, 1000ll << 20, (1000ll << 20) - 1, (1023ll << 20) + 1048575, 1000ll << 30, 1023ll << 30, 1ll << 40, 1000ll << 40, 1000ll << 50, 0x7FFFFFFFFFFFFFFFll, -1, -1000, -1024, -1048576, 1536, 1587, 1597, 12345678};
    S(char *, StrFormatByteSizeA, (DWORD, char *, UINT));
    S(char *, StrFormatByteSize64A, (LONGLONG, char *, UINT));
    S(WCHAR *, StrFormatByteSizeW, (LONGLONG, WCHAR *, UINT));
    S(WCHAR *, StrFormatKBSizeW, (LONGLONG, WCHAR *, UINT));
    S(char *, StrFormatKBSizeA, (LONGLONG, char *, UINT));
    S(HRESULT, StrFormatByteSizeEx, (ULONGLONG, int, WCHAR *, UINT));
    for (int i = 0; i < COUNT(sizes); i++) {
        char a[64] = "";
        WCHAR w[64] = L"";
        printf("%lld:", sizes[i]);
        if (StrFormatByteSizeW_)
            StrFormatByteSizeW_(sizes[i], w, 64), printf(" ByteSizeW "), put_w(w, -1);
        if (StrFormatByteSize64A_)
            StrFormatByteSize64A_(sizes[i], a, 64), printf(" 64A "), put_a(a, -1);
        if (StrFormatByteSizeA_)
            StrFormatByteSizeA_((DWORD)sizes[i], a, 64), printf(" A "), put_a(a, -1);
        if (StrFormatKBSizeW_)
            StrFormatKBSizeW_(sizes[i], w, 64), printf(" KBSizeW "), put_w(w, -1);
        if (StrFormatKBSizeA_)
            StrFormatKBSizeA_(sizes[i], a, 64), printf(" KBSizeA "), put_a(a, -1);
        for (int flags = 1; StrFormatByteSizeEx_ && flags <= 2; flags++)
            w[0] = 0, printf(" Ex %d %lx ", flags, StrFormatByteSizeEx_(sizes[i], flags, w, 64)), put_w(w, -1);
        printf("\n");
    }
    S(HRESULT, UrlCanonicalizeA, (const char *, char *, DWORD *, DWORD));
    S(HRESULT, UrlCombineA, (const char *, const char *, char *, DWORD *, DWORD));
    S(HRESULT, UrlGetPartA, (const char *, char *, DWORD *, DWORD, DWORD));
    S(BOOL, UrlIsOpaqueA, (const char *));
    S(BOOL, UrlIsA, (const char *, int));
    static const char *const urls[] = {"http://shop.test/../a", "http://shop.test/a/../../b", "http://shop.test/a/./b/..", "http://shop.test/a/..", "http://shop.test/..", "http://shop.test/../../a?q=../x#../y", "ftp://shop.test/../a", "file:///c:/../a", "file:///c:/x/../../a", "file://host/share/../../a", "x-own://shop.test/../a", "../a", "/../a", "http:../a", "http:x", "HTTP://SHOP.test/A b"};
    static const DWORD url_flags[] = {0, URL_DONT_SIMPLIFY, 0x08000000 /* URL_WININET_COMPATIBILITY */, 0x20000000 /* URL_ESCAPE_UNSAFE */};
    for (int i = 0; UrlCanonicalizeA_ && i < COUNT(urls); i++)
        for (int k = 0; k < COUNT(url_flags); k++) {
            char to[256] = "";
            DWORD n = sizeof to;
            printf("UrlCanonicalize %s, flags %lx: ", urls[i], url_flags[k]);
            X("", UrlCanonicalizeA_(urls[i], to, &n, url_flags[k]));
            printf(" %lu ", n);
            put_a(to, -1);
            printf("\n");
        }
    static const char *const relative[][2] = {{"http://shop.test/a/b", "../../../c"}, {"http://shop.test/a/b", "../.."}, {"http://shop.test/a/b/", ".."}, {"http://shop.test", "../c"}, {"http://shop.test/a", "/../c"}, {"http://shop.test/a/b?q#f", "?r"}, {"http://shop.test/a/b?q#f", "#g"}, {"http://shop.test/a/b", ""}, {"http://shop.test/a/b", "//other.test/../c"}, {"http://shop.test/a/b", "http:c"}, {"mailto:a", "b"}, {"file:///c:/a/b", "../../../c"}};
    for (int i = 0; UrlCombineA_ && i < COUNT(relative); i++) {
        char to[256] = "";
        DWORD n = sizeof to;
        printf("UrlCombine %s with \"%s\": ", relative[i][0], relative[i][1]);
        X("", UrlCombineA_(relative[i][0], relative[i][1], to, &n, 0));
        printf(" %lu ", n);
        put_a(to, -1);
        printf("\n");
    }
    static const char *const whole[] = {"http://shop.test/a", "http://me:pw@shop.test:81/a?q", "http://:81/", "http:x", "file:///c:/a", "mailto:a@b", "a/b", "?q", "http://shop.test/a?"};
    for (int i = 0; UrlGetPartA_ && i < COUNT(whole); i++)
        for (DWORD part = 0; part <= 7; part++)
            for (DWORD flags = 0; flags <= 1; flags++) {
                char to[64] = "~~~";
                DWORD n = sizeof to;
                printf("UrlGetPart %lu of %s, flags %lx: ", part, whole[i], flags);
                X("", UrlGetPartA_(whole[i], to, &n, part, flags));
                printf(" %lu ", n);
                put_a(to, -1);
                printf("\n");
            }
    static const char *const kinds[] = {"http:x", "http://x", "mailto:a", "news:a", "x-own:a", "file:a", "about:blank", "javascript:a", "a", ""};
    for (int i = 0; UrlIsOpaqueA_ && UrlIsA_ && i < COUNT(kinds); i++) {
        printf("\"%s\": UrlIsOpaque %d, UrlIs", kinds[i], UrlIsOpaqueA_(kinds[i]));
        for (int k = 0; k <= 8; k++)
            printf(" %d", UrlIsA_(kinds[i], k));
        printf("\n");
    }
    S(char *, StrRStrIA, (const char *, const char *, const char *));
    const char *hay = "abcABCabc";
    for (int last = -1; StrRStrIA_ && last <= 9; last++) {
        const char *at = StrRStrIA_(hay, last < 0 ? NULL : hay + last, "bC");
        printf("StrRStrI of bC in %s, last %d: %d\n", hay, last, at ? (int)(at - hay) : -1);
    }
    S(int, StrFromTimeIntervalA, (char *, UINT, DWORD, int));
    static const DWORD ms[] = {0, 1, 499, 500, 999, 1000, 1499, 1500, 9999, 59499, 59500, 59999, 60000, 61500, 3599500, 3599999, 3600000, 3725999, 86400000, 0xFFFFFFFF};
    for (int i = 0; StrFromTimeIntervalA_ && i < COUNT(ms); i++) {
        printf("StrFromTimeInterval %lu:", ms[i]);
        for (int digits = 0; digits <= 7; digits++) {
            char to[64] = "";
            int n = StrFromTimeIntervalA_(to, sizeof to, ms[i], digits);
            printf(" %d ", n);
            put_a(to, -1);
        }
        printf("\n");
    }
    S(int, StrToIntA, (const char *));
    S(int, StrToIntW, (const WCHAR *));
    S(BOOL, StrToIntExA, (const char *, DWORD, int *));
    S(BOOL, StrToInt64ExA, (const char *, DWORD, LONGLONG *));
    static const char *const numbers[] = {"5", " 5", "\t5", "\n5", "+5", "-5", " -5", "- 5", "+-5", "--5", "0x1F", " 0x1F", "-0x1F", "+0x1F", "0x", "0X1f", "5x", "", "x", "4294967295", "2147483648", "99999999999", "0xFFFFFFFFF"};
    for (int i = 0; StrToIntA_ && StrToIntW_ && StrToIntExA_ && StrToInt64ExA_ && i < COUNT(numbers); i++) {
        WCHAR w[32] = {0};
        for (int k = 0; numbers[i][k]; k++)
            w[k] = numbers[i][k];
        put_a(numbers[i], -1);
        printf(": StrToInt %d %d", StrToIntA_(numbers[i]), StrToIntW_(w));
        for (DWORD hex = 0; hex <= 1; hex++) {
            int v = 777;
            LONGLONG l = 777;
            BOOL ok = StrToIntExA_(numbers[i], hex, &v);
            printf(", Ex %lu: %d %d", hex, ok, v);
            ok = StrToInt64ExA_(numbers[i], hex, &l);
            printf(", 64 %d %lld", ok, l);
        }
        printf("\n");
    }
}

// ---------------------------------------------------------------- is it Unicode?

static void unicode(void) {
    static const struct {
        const char *name;
        const char *bytes;
        int n;
    } q[] = {{"ASCII as UTF-16", "a\0b\0c\0 \0d\0e\0", 12},
             {"the same reversed", "\0a\0b\0c\0 \0d\0e", 12},
             {"ASCII", "abcdefghijkl", 12},
             {"ASCII, odd", "abcdefghijk", 11},
             {"signature", "\xFF\xFE" "a\0b\0", 6},
             {"reversed signature", "\xFE\xFF\0a\0b", 6},
             {"signature alone", "\xFF\xFE", 2},
             {"with U+FFFF", "a\0\xFF\xFF" "b\0", 6},
             {"with U+0000", "a\0\0\0b\0", 6},
             {"ends with U+0000", "a\0b\0\0\0", 6},
             {"with a line end", "a\0\r\0\n\0b\0", 8},
             {"with U+0A0D", "a\0\x0D\x0A" "b\0", 6},
             {"with U+2028", "a\0\x28\x20" "b\0", 6},
             {"Cyrillic", "\x1F\x04\x40\x04\x38\x04\x32\x04\x35\x04\x42\x04", 12},
             {"Japanese", "\x53\x30\x93\x30\x6B\x30\x61\x30\x6F\x30", 10},
             {"one letter", "a\0", 2},
             {"one byte", "a", 1},
             {"nothing", "", 0},
             {"zeroes", "\0\0\0\0\0\0\0\0", 8},
             {"eight letters of a small file", "this app", 8},
             {"ASCII with a NUL byte", "abc\0defg", 8}};
    F(BOOLEAN NTAPI, RtlIsTextUnicode, (const void *, ULONG, LONG *));
    int has = HAS(nt, RtlIsTextUnicode);
    for (int i = 0; i < COUNT(q); i++) {
        static BYTE copy[64];
        memcpy(copy, q[i].bytes, q[i].n);
        printf("%s:", q[i].name);
        P(" no tests given", IsTextUnicode(copy, q[i].n, NULL));
        printf("; each alone");
        for (int bit = 0; bit < 16; bit++) {
            int t = 1 << bit;
            BOOL r = IsTextUnicode(copy, q[i].n, &t);
            printf(" %d/%x", r, t);
        }
        static const int all[] = {-1, 0xFFFF, 0xF, 0xF0, 0xF00, 0};
        for (int k = 0; k < COUNT(all); k++) {
            int t = all[k];
            BOOL r = IsTextUnicode(copy, q[i].n, &t);
            LONG u = all[k];
            printf("; %x: %d/%x", all[k], r, t);
            if (has) {
                r = pRtlIsTextUnicode(copy, q[i].n, &u);
                printf(" ntdll %d/%lx", r, u);
            }
        }
        printf("\n");
    }
}

// ---------------------------------------------------------------- calendars

static const BYTE cals[] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23};

static void calendars(void) {
    if (!calendar_calls())
        return;
    static const SYSTEMTIME days[] = {{2024, 2, 0, 29, 13, 14, 15, 167}, {1900, 1, 0, 1, 0, 0, 0, 0}, {2019, 4, 0, 30, 0, 0, 0, 0}, {2019, 5, 0, 1, 0, 0, 0, 0}, {1868, 1, 0, 1, 0, 0, 0, 0}, {2077, 11, 0, 16, 0, 0, 0, 0}, {1601, 1, 0, 1, 0, 0, 0, 0}, {9999, 12, 0, 31, 23, 59, 59, 999}, {2023, 2, 0, 30, 0, 0, 0, 0}};
    for (int c = 0; c < COUNT(cals); c++) {
        Date low, high;
        memset(&low, 0xEE, sizeof low);
        memset(&high, 0xEE, sizeof high);
        printf("calendar %d: ", cals[c]);
        if (P("range", pGetCalendarSupportedDateRange(cals[c], &low, &high)) && result) {
            printf(" ");
            put_date(&low);
            printf(" to ");
            put_date(&high);
        }
        printf("\n");
        for (int i = 0; i < COUNT(days); i++) {
            Date d;
            memset(&d, 0, sizeof d);
            printf("  %d-%d-%d ", days[i].wYear, days[i].wMonth, days[i].wDay);
            if (P("", pConvertSystemTimeToCalDateTime(&days[i], cals[c], &d)) && result) {
                SYSTEMTIME s = {0};
                printf(" ");
                put_date(&d);
                P("; back", pConvertCalDateTimeToSystemTime(&d, &s));
                printf(" %d-%d-%d weekday %d ms %d", s.wYear, s.wMonth, s.wDay, s.wDayOfWeek, s.wMilliseconds);
            }
            printf("\n");
            if (c && raised)
                break;
        }
    }
}

static void calendar_errors(void) {
    if (!calendar_calls())
        return;
    static const Date bad[] = {{1, 1, 2023, 2, 29, 0, 0, 0, 0, 0}, {1, 1, 2023, 13, 1, 0, 0, 0, 0, 0}, {1, 1, 2023, 0, 1, 0, 0, 0, 0, 0}, {1, 1, 10000, 1, 1, 0, 0, 0, 0, 0}, {1, 1, 1500, 1, 1, 0, 0, 0, 0, 0}, {1, 1, 1, 1, 1, 0, 0, 0, 0, 0}, {1, 1, 0, 1, 1, 0, 0, 0, 0, 0},
                                {1, 0, 2023, 1, 1, 0, 0, 0, 0, 0}, {1, 2, 2023, 1, 1, 0, 0, 0, 0, 0}, {1, 1, 2023, 1, 1, 0, 24, 0, 0, 0}, {1, 1, 2023, 1, 1, 0, 0, 60, 0, 0}, {1, 1, 2023, 1, 1, 0, 0, 0, 0, 10000000}, {1, 1, 2023, 1, 1, 3, 0, 0, 0, 0}, {1, 1, 23, 1, 1, 0, 0, 0, 0, 0},
                                {3, 5, 32, 1, 1, 0, 0, 0, 0, 0}, {3, 4, 32, 1, 1, 0, 0, 0, 0, 0}, {3, 0, 6, 1, 1, 0, 0, 0, 0, 0}, {3, 6, 6, 1, 1, 0, 0, 0, 0, 0}, {99, 1, 2023, 1, 1, 0, 0, 0, 0, 0}, {8, 1, 5783, 13, 1, 0, 0, 0, 0, 0}, {23, 1, 1300, 1, 1, 0, 0, 0, 0, 0}, {0, 1, 2023, 1, 1, 0, 0, 0, 0, 0}};
    for (int i = 0; i < COUNT(bad); i++) {
        SYSTEMTIME s = {0};
        Date d = bad[i];
        put_date(&d);
        P(": to system time", pConvertCalDateTimeToSystemTime(&d, &s));
        printf(" %d-%d-%d", s.wYear, s.wMonth, s.wDay);
        d = bad[i];
        P(", weekday", pUpdateCalendarDayOfWeek(&d));
        printf(" %u", d.weekday);
        d = bad[i];
        P(", a day later", pAdjustCalendarDate(&d, 4, 1));
        printf(" ");
        put_date(&d);
        printf("\n");
    }
    // The units are CALDATETIME_DATEUNIT's: era, year, month, week, day, hour, minute, second, tick.
    static const Date from[] = {{1, 1, 2024, 1, 31, 3, 23, 59, 59, 9999999}, {1, 1, 2024, 2, 29, 4, 0, 0, 0, 0}, {3, 4, 31, 4, 30, 2, 0, 0, 0, 0}, {8, 1, 5784, 6, 30, 0, 0, 0, 0, 0}, {6, 1, 1445, 12, 30, 0, 0, 0, 0, 0}, {1, 1, 9999, 12, 31, 5, 0, 0, 0, 0}};
    for (int i = 0; i < COUNT(from); i++)
        for (int unit = -1; unit <= 9; unit++)
            for (int by = -1; by <= 1; by++) {
                Date d = from[i];
                put_date(&d);
                printf(", unit %d by %d", unit, by);
                P("", pAdjustCalendarDate(&d, unit, by));
                printf(" ");
                put_date(&d);
                printf("\n");
            }
    for (int c = 0; c < COUNT(cals); c++) {
        DWORD max = 0xEEEE;
        P("two-digit year's limit", GetCalendarInfoEx(L"en-US", cals[c], NULL, CAL_ITWODIGITYEARMAX | CAL_RETURN_NUMBER, NULL, 0, &max));
        printf(" calendar %d %lu\n", cals[c], max);
    }
}

static void umalqura(void) {
    if (!calendar_calls())
        return;
    // Each month as the days between its first and the next one's.
    for (UINT y = 1318; y <= 1500; y++) {
        printf("%u", y);
        LONGLONG before = 0;
        for (UINT m = 1; m <= 13; m++) {
            Date d = {23, 1, m == 13 ? y + 1 : y, m == 13 ? 1 : m, 1, 0, 0, 0, 0, 0};
            SYSTEMTIME s = {0};
            FILETIME f = {0};
            SetLastError(0);
            if (!pConvertCalDateTimeToSystemTime(&d, &s)) {
                printf(" error %lu", GetLastError());
                before = 0;
                continue;
            }
            SystemTimeToFileTime(&s, &f);
            LONGLONG now = ((LONGLONG)f.dwHighDateTime << 32 | f.dwLowDateTime) / 864000000000ll;
            if (m == 1)
                printf(" from %d-%d-%d", s.wYear, s.wMonth, s.wDay);
            else if (before)
                printf(" %d", (int)(now - before));
            before = now;
        }
        printf("\n");
    }
}

// ---------------------------------------------------------------- formats

static int listed;
static BOOL CALLBACK list_format(WCHAR *s, CALID c, LPARAM p) {
    (void)p;
    if (listed++ < 40) {
        printf(" %lu:", c);
        put_w(s, -1);
    }
    return TRUE;
}
static BOOL CALLBACK list_time(WCHAR *s, LPARAM p) {
    return list_format(s, 0, p);
}

static void formats(void) {
    typedef BOOL(WINAPI * G)(LCID, DWORD, const Date *, const WCHAR *, WCHAR *, int);
    G get = (G)(void *)GetProcAddress(k32, "GetCalendarDateFormat");
    static const WCHAR *const pictures[] = {NULL, L"yyyy-MM-dd", L"d dd ddd dddd", L"M MM MMM MMMM", L"y yy yyyy yyyyy", L"g gg", L"'x''y' d", L"dd MMMM", L"HH:mm", L"", L"MMMM"};
    static const Date dates[] = {{1, 1, 2024, 2, 29, 4, 13, 14, 15, 0}, {3, 5, 6, 2, 29, 4, 0, 0, 0, 0}, {8, 1, 5784, 6, 20, 4, 0, 0, 0, 0}, {6, 1, 1445, 8, 19, 4, 0, 0, 0, 0}, {7, 1, 2567, 2, 29, 4, 0, 0, 0, 0}, {1, 1, 2023, 2, 30, 0, 0, 0, 0, 0}};
    if (get)
        for (int l = 0; l < 3; l++)
            for (int d = 0; d < COUNT(dates); d++)
                for (int i = 0; i < COUNT(pictures); i++) {
                    if (l && i > 3)
                        continue;
                    static const LCID ids[] = {0x409, 0x411, 0x419};
                    WCHAR w[128] = {0};
                    printf("GetCalendarDateFormat %lx, cal %u, ", ids[l], dates[d].cal);
                    pictures[i] ? put_w(pictures[i], -1) : (void)printf("no picture");
                    P("", get(ids[l], 0, &dates[d], pictures[i], w, 128));
                    printf(" ");
                    put_w(w, -1);
                    printf("\n");
                }
    else
        missing("GetCalendarDateFormat");
    if (get) {
        WCHAR w[128] = {0};
        for (int n = 0; n <= 11; n++) {
            memset(w, 0, sizeof w);
            printf("room %d: ", n);
            P("GetCalendarDateFormat", get(0x409, 0, &dates[0], L"yyyy-MM-dd", w, n));
            printf(" ");
            put_w(w, 11);
            printf("\n");
        }
        static const DWORD flags[] = {1, 2, 4, 8, 0x10, 0x20, 0x80000000};
        for (int i = 0; i < COUNT(flags); i++) {
            memset(w, 0, sizeof w);
            printf("flags %lx: ", flags[i]);
            P("GetCalendarDateFormat", get(0x409, flags[i], &dates[0], NULL, w, 128));
            printf(" ");
            put_w(w, -1);
            printf("\n");
        }
    }
    F(int WINAPI, GetDurationFormatEx, (const WCHAR *, DWORD, const SYSTEMTIME *, ULONGLONG, const WCHAR *, WCHAR *, int));
    if (HAS(k32, GetDurationFormatEx)) {
        static const WCHAR *const f[] = {NULL, L"d:hh:mm:ss", L"ss mm hh d", L"h:mm", L"hh", L"s.f", L"s.fff", L"s.fffffffff", L"s.ffffffffff", L"mm:ss 'min'", L"hhh", L"m'm'", L"x", L"", L"f", L"ss.ff d"};
        static const ULONGLONG t[] = {0, 1234567890123, 599999999, 9ull * 864000000000 + 36001234567};
        for (int i = 0; i < COUNT(f); i++)
            for (int k = 0; k < COUNT(t); k++) {
                WCHAR w[128] = {0};
                f[i] ? put_w(f[i], -1) : (void)printf("no format");
                P(" GetDurationFormatEx", pGetDurationFormatEx(L"en-US", 0, NULL, t[k], f[i], w, 128));
                printf(" of %llu ", t[k]);
                put_w(w, -1);
                printf("\n");
            }
        SYSTEMTIME s = {0, 0, 0, 1, 26, 61, 5, 7};
        WCHAR w[128] = {0};
        P("GetDurationFormatEx of a SYSTEMTIME", pGetDurationFormatEx(L"en-US", 0, &s, 5, L"d hh:mm:ss.fff", w, 128));
        put_w(w, -1);
        printf("\n");
        PL("GetDurationFormatEx, flags 1", pGetDurationFormatEx(L"en-US", 1, NULL, 5, L"s", w, 128));
        PL("GetDurationFormatEx, LOCALE_NOUSEROVERRIDE with a format", pGetDurationFormatEx(L"en-US", LOCALE_NOUSEROVERRIDE, NULL, 5, L"s", w, 128));
        PL("GetDurationFormatEx, room 1", pGetDurationFormatEx(L"en-US", 0, NULL, 5, L"ss", w, 1));
    }
    static const WCHAR *const names[] = {L"en-US", L"de-DE", L"ja-JP"};
    static const DWORD date_flags[] = {DATE_SHORTDATE, DATE_LONGDATE, DATE_YEARMONTH, 0x10, 0, 3};
    for (int l = 0; l < 3; l++) {
        for (int i = 0; i < COUNT(date_flags); i++) {
            listed = 0;
            put_w(names[l], -1);
            printf(" EnumDateFormatsExEx %lx:", date_flags[i]);
            P("", EnumDateFormatsExEx(list_format, names[l], date_flags[i], 0));
            printf(", %d\n", listed);
        }
        static const DWORD time_flags[] = {0, TIME_NOSECONDS, 1};
        for (int i = 0; i < COUNT(time_flags); i++) {
            listed = 0;
            put_w(names[l], -1);
            printf(" EnumTimeFormatsEx %lx:", time_flags[i]);
            P("", EnumTimeFormatsEx(list_time, names[l], time_flags[i], 0));
            printf(", %d\n", listed);
        }
    }
}

// ---------------------------------------------------------------- scripts and types

static void scripts(void) {
    F(int WINAPI, GetStringScripts, (DWORD, const WCHAR *, int, WCHAR *, int));
    F(BOOL WINAPI, VerifyScripts, (DWORD, const WCHAR *, int, const WCHAR *, int));
    if (HAS(k32, GetStringScripts) && HAS(k32, VerifyScripts)) {
        static const WCHAR *const texts[] = {L"abc", L"a\x0431", L"123", L"a1", L"\x3042\x30A2\x4E00", L"\x0301", L"", L"\x0378", L"\xD83D\xDE00", L"\xD800", L"\x0640", L"\x1100", L"\xAA"};
        for (int i = 0; i < COUNT(texts); i++)
            for (DWORD flags = 0; flags <= 1; flags++) {
                WCHAR w[64] = {0};
                put_w(texts[i], -1);
                printf(", flags %lx", flags);
                P(": GetStringScripts", pGetStringScripts(flags, texts[i], -1, w, 64));
                printf(" ");
                put_w(w, -1);
                printf(", size %d\n", pGetStringScripts(flags, texts[i], -1, NULL, 0));
            }
        WCHAR w[64];
        PL("GetStringScripts, room 3", pGetStringScripts(0, L"abc", 3, w, 3));
        PL("GetStringScripts, flags 8", pGetStringScripts(8, L"abc", 3, w, 64));
        PL("GetStringScripts of length 0", pGetStringScripts(0, L"abc", 0, w, 64));
        PL("VerifyScripts, Latn; of Latn;Cyrl;", pVerifyScripts(0, L"Latn;Cyrl;", -1, L"Latn;", -1));
        PL("VerifyScripts, the other way", pVerifyScripts(0, L"Latn;", -1, L"Latn;Cyrl;", -1));
        PL("VerifyScripts, small letters", pVerifyScripts(0, L"latn;", -1, L"Latn;", -1));
        PL("VerifyScripts, no semicolon", pVerifyScripts(0, L"Latn", -1, L"Latn;", -1));
        PL("VerifyScripts of nothing", pVerifyScripts(0, L"Latn;", -1, L"", -1));
        PL("VerifyScripts with nothing", pVerifyScripts(0, L"", -1, L"Latn;", -1));
        PL("VerifyScripts, VS_ALLOW_LATIN", pVerifyScripts(1, L"Cyrl;", -1, L"Latn;Cyrl;", -1));
        PL("VerifyScripts, five letters", pVerifyScripts(0, L"Latin;", -1, L"Latn;", -1));
    }
    F(BOOL WINAPI, IsNLSDefinedString, (int, DWORD, void *, const WCHAR *, int));
    F(BOOL WINAPI, IsValidNLSVersion, (int, const WCHAR *, void *));
    F(BOOL WINAPI, GetNLSVersionEx, (int, const WCHAR *, void *));
    struct {
        DWORD size, version, defined, effective;
        GUID custom;
    } v = {sizeof v, 0, 0, 0, {0}};
    if (HAS(k32, GetNLSVersionEx)) {
        static const WCHAR *const names[] = {L"en-US", L"tr-TR", L"ja-JP", L"de-DE_phoneb", L"", L"xx-XX", L"nope"};
        for (int i = 0; i < COUNT(names); i++) {
            memset(&v, 0, sizeof v);
            v.size = sizeof v;
            put_w(names[i], -1);
            P(" GetNLSVersionEx", pGetNLSVersionEx(1, names[i], &v));
            printf(" version %lx defined %lx effective %lx custom ", v.version, v.defined, v.effective);
            put_bytes(&v.custom, 16);
            printf("\n");
        }
        v.size = 16;
        PL("GetNLSVersionEx, the old size", pGetNLSVersionEx(1, L"en-US", &v));
        v.size = 5;
        PL("GetNLSVersionEx, size 5", pGetNLSVersionEx(1, L"en-US", &v));
        v.size = sizeof v;
        PL("GetNLSVersionEx, function 2", pGetNLSVersionEx(2, L"en-US", &v));
        if (HAS(k32, IsValidNLSVersion)) {
            v.size = sizeof v;
            pGetNLSVersionEx(1, L"en-US", &v);
            PL("IsValidNLSVersion of its own", pIsValidNLSVersion(1, L"en-US", &v));
            v.version ^= 0x10000;
            PL("IsValidNLSVersion of another", pIsValidNLSVersion(1, L"en-US", &v));
        }
    }
    if (HAS(k32, IsNLSDefinedString)) {
        static const WCHAR *const texts[] = {L"abc", L"\x0378", L"\xD800", L"\xE000", L"\xFFFF", L"\xD83D\xDE00", L"\x20BF", L"\x1C80", L""};
        for (int i = 0; i < COUNT(texts); i++) {
            put_w(texts[i], -1);
            PL(" IsNLSDefinedString", pIsNLSDefinedString(1, 0, NULL, texts[i], lstrlenW(texts[i])));
        }
    }
}

static void types(void) {
    for (int kind = 1; kind <= 4; kind <<= 1) {
        printf("GetStringTypeW, CT_CTYPE%d:", kind == 4 ? 3 : kind);
        for (int c = 0x80; c < 0x100; c++) {
            WCHAR w = (WCHAR)c;
            WORD t = 0;
            GetStringTypeW(kind, &w, 1, &t);
            printf(" %x", t);
        }
        printf("\n");
        static const WCHAR more[] = {0x131, 0x1C5, 0x2B0, 0x345, 0x660, 0x966, 0x2028, 0x2122, 0x2160, 0x2170, 0x24D0, 0x3000, 0x4E00, 0xD800, 0xE000, 0xFEFF, 0xFF11, 0xFFFF, 0x200B, 0x180E, 0x378, 0x2DC};
        printf("  above:");
        for (int i = 0; i < COUNT(more); i++) {
            WORD t = 0;
            GetStringTypeW(kind, &more[i], 1, &t);
            printf(" %x:%x", more[i], t);
        }
        // All of them, as a sum of their own.
        ULONG sum = 0;
        for (int c = 0; c < 0x10000; c++) {
            WCHAR w = (WCHAR)c;
            WORD t = 0;
            GetStringTypeW(kind, &w, 1, &t);
            sum = sum * 31 + t;
        }
        printf("; sum %lx\n", sum);
    }
    // How many characters have each combination, to find where a table differs.
    static WORD seen[128];
    static int count[128], first[128];
    int n = 0;
    for (int c = 0; c < 0x10000; c++) {
        WCHAR w = (WCHAR)c;
        WORD t = 0;
        int i = 0;
        GetStringTypeW(CT_CTYPE1, &w, 1, &t);
        while (i < n && seen[i] != t)
            i++;
        if (i == 128)
            continue;
        if (i == n)
            seen[n] = t, first[n++] = c;
        count[i]++;
    }
    printf("CTYPE1 combinations:");
    for (int i = 0; i < n; i++)
        printf(" %x: %d from %x;", seen[i], count[i], first[i]);
    printf("\n");
}

static const Section sections[] = {
    {"calls", calls, 0, 0},       {"shlwapi", shlwapi, 0, 0}, {"shell", shell, 0, 0}, {"unicode", unicode, 0, 0}, {"calendars", calendars, 0, 0}, {"calendar-errors", calendar_errors, 0, 0},
    {"umalqura", umalqura, 0, 0}, {"formats", formats, 0, 0}, {"scripts", scripts, 0, 0}, {"types", types, 0, 0},
};

int main(int argc, char **argv) {
    return main_of("m11_waves_text", sections, COUNT(sections), argc, argv);
}
