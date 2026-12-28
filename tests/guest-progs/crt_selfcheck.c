// level: crt
//
// M8b: CRT behaviour the pinned Wine (11.20) does not share with Windows,
// checked by the program itself (D49). It prints "FAIL <check>" for each
// check that does not hold and exits with the number of failures.
//
// - strerror and strerror_s give Windows' messages; Wine returns the
//   host's for several (0, ENOMEM, ERANGE, EILSEQ) and strerror_s does not
//   truncate.
// - A signaling NaN prints as "nan(snan)"; Wine prints "nan".
//
// Also, because mingw's printf never passes those options: without
// _CRT_INTERNAL_PRINTF_STANDARD_ROUNDING exact ties round away from zero,
// as UCRT did before Windows 10 2004 (D106), and the default NaN prints
// as "-nan(ind)". Wine agrees on these.
#include <errno.h>
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static void expect_str(const char *what, const char *got, const char *want) {
    if (strcmp(got, want) != 0) {
        printf("FAIL %s: [%s], want [%s]\n", what, got, want);
        failures++;
    }
}

// The raw UCRT entry point, with an explicit options word.
int __cdecl __stdio_common_vsprintf(unsigned long long, char *, size_t, const char *, _locale_t, va_list);

static const char *fmt_opts(unsigned long long options, const char *fmt, ...) {
    static char buf[128];
    va_list ap;
    va_start(ap, fmt);
    __stdio_common_vsprintf(options | 2, buf, sizeof buf, fmt, NULL, ap);
    va_end(ap);
    return buf;
}

static double from_bits(unsigned long long b) {
    double d;
    memcpy(&d, &b, sizeof d);
    return d;
}

int main(void) {
    expect_str("strerror(0)", strerror(0), "No error");
    expect_str("strerror(ENOENT)", strerror(ENOENT), "No such file or directory");
    expect_str("strerror(EBADF)", strerror(EBADF), "Bad file descriptor");
    expect_str("strerror(ENOMEM)", strerror(ENOMEM), "Not enough space");
    expect_str("strerror(EACCES)", strerror(EACCES), "Permission denied");
    expect_str("strerror(EINVAL)", strerror(EINVAL), "Invalid argument");
    expect_str("strerror(ERANGE)", strerror(ERANGE), "Result too large");
    expect_str("strerror(EILSEQ)", strerror(EILSEQ), "Illegal byte sequence");
    expect_str("strerror(15)", strerror(15), "Unknown error");
    expect_str("strerror(1000)", strerror(1000), "Unknown error");
    char small[8];
    expect("strerror_s truncates", strerror_s(small, sizeof small, ENOENT) == 0 && /* native run C13 */ strcmp(small, "No such") == 0);

    // 0x20 is _CRT_INTERNAL_PRINTF_STANDARD_ROUNDING; 2 (always added
    // above) is STANDARD_SNPRINTF_BEHAVIOR.
    expect_str("legacy %.0f 0.5", fmt_opts(0, "%.0f", 0.5), "1");
    expect_str("legacy %.0f 2.5", fmt_opts(0, "%.0f", 2.5), "3");
    expect_str("legacy %.2f 0.125", fmt_opts(0, "%.2f", 0.125), "0.13");
    expect_str("legacy %.1e 0.25", fmt_opts(0, "%.0e", 25.0), "3e+01");
    expect_str("standard %.0f 2.5", fmt_opts(0x20, "%.0f", 2.5), "2");
    expect_str("standard %.2f 0.125", fmt_opts(0x20, "%.2f", 0.125), "0.12");
    expect_str("not a tie 2.35", fmt_opts(0, "%.1f", 2.35), "2.4");

    expect_str("default NaN", fmt_opts(0x20, "%f", from_bits(0xfff8000000000000ull)), "-nan(ind)");
    expect_str("default NaN %E", fmt_opts(0x20, "%E", from_bits(0xfff8000000000000ull)), "-NAN(IND)");
    expect_str("quiet NaN", fmt_opts(0x20, "%f", from_bits(0x7ff8000000000000ull)), "nan");
    expect_str("signaling NaN", fmt_opts(0x20, "%f", from_bits(0x7ff0000000000001ull)), "nan(snan)");
    expect_str("infinity", fmt_opts(0x20, "%f %F", INFINITY, -INFINITY), "inf -INF");
    return failures;
}
