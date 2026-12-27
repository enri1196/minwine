// level: crt
//
// M11 (D1328, D1329): msvcrt and ucrtbase where native run 51923981536 (Windows
// Server 2025, docs/m11-evidence/base-api-waves/r1, m11_waves_crt_probe and its
// 32-bit twin) decides, not Learn (tests/conformance/m11_b_p19_native). Each
// check names the section of the run it is from. Every check runs for both
// runtimes, msvcrt first; what differs between them says so.
//
//   stream.*  [streams]: short reads, a stream that is closed
//   file.*    [inherit]: which handles of fopen a child inherits
//   time.*    [asctime], [zones], [tnames]
//   heap.*    [sizes], [aligned]
//   signal.*  [signals]: which handler stays installed
//   digits.*  [ecvt]
//   math.*    [math]: errno
//   print.*   [printf-...], scan.* [scanf]: msvcrt only; ucrtbase's functions
//             have other names
#define FUNCTIONS \
    X(int *, _errno, (void)) X(void *, fopen, (const char *, const char *)) X(int, fclose, (void *)) \
    X(char *, fgets, (char *, int, void *)) X(wchar_t *, fgetws, (wchar_t *, int, void *)) X(int, fgetc, (void *)) \
    X(int, fputc, (int, void *)) X(size_t, fwrite, (const void *, size_t, size_t, void *)) X(int, fflush, (void *)) \
    X(int, fseek, (void *, long, int)) X(int, _fileno, (void *)) X(intptr_t, _get_osfhandle, (int)) \
    X(char *, asctime, (const struct tm *)) X(int, _putenv, (const char *)) X(void, _tzset, (void)) \
    X(struct tm *, _localtime64, (const long long *)) \
    X(void *, malloc, (size_t)) X(void *, realloc, (void *, size_t)) X(void *, calloc, (size_t, size_t)) \
    X(void, free, (void *)) X(void *, _aligned_malloc, (size_t, size_t)) X(void, _aligned_free, (void *)) \
    X(handler *, signal, (int, handler *)) X(int, raise, (int)) \
    X(char *, _ecvt, (double, int, int *, int *)) X(char *, _fcvt, (double, int, int *, int *)) \
    X(char *, _gcvt, (double, int, char *)) X(double, exp, (double)) X(double, sinh, (double)) X(double, log, (double))
#include <errno.h>
#include <math.h>
#include <signal.h>
#include <stdint.h>
#include <time.h>
typedef void __cdecl handler(int);
static int old; // msvcrt, else ucrtbase
#define MODULE (old ? L"msvcrt.dll" : L"ucrtbase.dll")
#include "m11_b_p19.h"

static HMODULE module;
static const char *runtime;
static const char *n(const char *name) {
    static char ring[4][64];
    static int at;
    char *out = ring[at++ & 3];
    snprintf(out, sizeof ring[0], "%s.%s", runtime, name);
    return out;
}

// Each line begins with its runtime.
#define check(name, got, want) (check)(n(name), got, want)
#define text(name, got, want) (text)(n(name), got, want)

static int handled; // calls of ucrtbase's invalid parameter handler
static void __cdecl invalid(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}
// Only ucrtbase has a handler to call, and only where the check says so.
#define QUIET(name, call, want, error) \
    do { \
        handled = 0; \
        ERR(name, call, want, error); \
        check(name ".handler", handled, 0); \
    } while (0)

static void streams(void) {
    char b[8];
    wchar_t w[8];
    void *f = p_fopen("native.txt", "w+");
    p_fwrite("xy", 1, 2, f);
    p_fseek(f, 0, 0);
    FILL(b);
    QUIET("stream.fgets-1", p_fgets(b, 1, f) == b, 1, 0);
    check("stream.fgets-1.text", b[0] == 0 && b[1] == '#', 1);
    FILL(b);
    QUIET("stream.fgets-0", p_fgets(b, 0, f) == NULL, 1, 0);
    check("stream.fgets-0.text", b[0], '#');
    handled = 0;
    ERR("stream.fgets-negative", p_fgets(b, -1, f) == NULL, 1, EINVAL);
    check("stream.fgets-negative.handler", handled, !old);
    QUIET("stream.fgetws-1", p_fgetws(w, 1, f) == w && !w[0], 1, 0);
    check("stream.none-read", p_fgetc(f), 'x');
    QUIET("stream.fclose", p_fclose(f), 0, 0);
    QUIET("stream.closed.fputc", p_fputc('a', f), -1, EBADF);
    QUIET("stream.closed.fwrite", p_fwrite("a", 1, 1, f), 0, EBADF);
    QUIET("stream.closed.fclose", p_fclose(f), -1, 0);
    QUIET("stream.closed.fflush", p_fflush(f), 0, 0);
    QUIET("stream.closed.fgetc", p_fgetc(f), -1, 0);
    QUIET("stream.closed.fseek", p_fseek(f, 0, 0), -1, EINVAL);
    // msvcrt leaves the number in the stream.
    QUIET("stream.closed.fileno", p__fileno(f) == -1, !old, 0);

    static const struct { const char *mode; int inherited; } modes[] = {{"w", 1}, {"wD", 1}, {"wN", 0}, {"r+N", 0}};
    for (int i = 0; i < 4; i++) {
        char name[32];
        DWORD flags = 9;
        f = p_fopen("native.txt", modes[i].mode);
        GetHandleInformation((HANDLE)p__get_osfhandle(p__fileno(f)), &flags);
        snprintf(name, sizeof name, "file.inherited.%s", modes[i].mode);
        check(name, flags & HANDLE_FLAG_INHERIT, modes[i].inherited);
        p_fclose(f);
    }
    DeleteFileA("native.txt");
}

// asctime of the date, "" for NULL.
static const char *day(int year, int month, int mday, int sec) {
    struct tm t = {.tm_year = year - 1900, .tm_mon = month - 1, .tm_mday = mday, .tm_hour = 15, .tm_min = 4,
                   .tm_sec = sec, .tm_wday = 2};
    *p__errno() = 0;
    const char *s = p_asctime(&t);
    check("time.asctime.errno", *p__errno(), s ? 0 : EINVAL);
    return s ? s : "";
}

static int *light;
static long *zone, *dstbias;
static char **names;

// The variables and noon UTC of 3 July 2024 in the zone, after _tzset.
static void zoned(const char *name, int summer, long bias, long seconds, const char *first, const char *second, int hour,
                  int min, int dst) {
    char line[128], want[128];
    long long at = 1720008000;
    p__tzset();
    struct tm *t = p__localtime64(&at);
    snprintf(line, sizeof line, "%d %ld %ld %s/%s %d:%02d/%d", *light, *dstbias, *zone, names[0], names[1], t->tm_hour,
             t->tm_min, t->tm_isdst);
    snprintf(want, sizeof want, "%d %ld %ld %s/%s %d:%02d/%d", summer, bias, seconds, first, second, hour, min, dst);
    text(name, line, want);
}

static void times(void) {
    text("time.asctime.day", day(2013, 7, 2, 5), old ? "Tue Jul 02 15:04:05 2013\n" : "Tue Jul  2 15:04:05 2013\n");
    text("time.asctime.february-31", day(2013, 2, 31, 5), "");
    text("time.asctime.second-60", day(2013, 7, 12, 60), old ? "" : "Tue Jul 12 15:04:60 2013\n");
    text("time.asctime.year-10000", day(10000, 7, 12, 5), "Tue Jul 12 15:04:05 :000\n");
    text("time.asctime.year-1899", day(1899, 7, 12, 5), "");

    if (old) {
        light = (void *)GetProcAddress(module, "_daylight");
        zone = (void *)GetProcAddress(module, "_timezone");
        dstbias = (void *)GetProcAddress(module, "_dstbias");
        names = (void *)GetProcAddress(module, "_tzname");
    } else {
        light = ((int *(__cdecl *)(void))(void *)GetProcAddress(module, "__daylight"))();
        zone = ((long *(__cdecl *)(void))(void *)GetProcAddress(module, "__timezone"))();
        dstbias = ((long *(__cdecl *)(void))(void *)GetProcAddress(module, "__dstbias"))();
        names = ((char **(__cdecl *)(void))(void *)GetProcAddress(module, "__tzname"))();
    }
    p__putenv("TZ=ABC5DEF");
    zoned("time.zone.first", old ? 'D' : 1, -3600, 18000, "ABC", "DEF", 8, 0, 1);
    *light = 7, *dstbias = 1234;
    zoned("time.zone.again", 7, 1234, 18000, "ABC", "DEF", 6, 39, 1);
    p__putenv("TZ=ABC5");
    zoned("time.zone.other", 0, 1234, 18000, "ABC", "", 7, 0, 0);
    *light = 7;
    zoned("time.zone.other-again", 7, 1234, 18000, "ABC", "", 6, 39, 1);
    p__putenv("TZ=A5");
    zoned("time.zone.short", 0, 1234, 0, "A5", "", 12, 0, 0);
    p__putenv("TZ=ABCDE5FGHIJ");
    zoned("time.zone.long", old ? 'D' : 1, 1234, 0, "ABC", "DE5", 11, 39, 1);
    p__putenv("TZ=");

    if (!old)
        return;
    struct names { char *narrow[43]; unsigned language, calendar, users; wchar_t *wide_[43]; } *b;
    b = ((void *(__cdecl *)(void))(void *)GetProcAddress(module, "_Gettnames"))();
    // Not in the process heap on Windows (run 52106714478).
    size_t size = HeapSize((HANDLE)((intptr_t(__cdecl *)(void))(void *)GetProcAddress(module, "_get_heap_handle"))(), 0, b);
    char *start = (char *)b;
    check("time.names.size", size, sizeof *b + 263);
    check("time.names.pairs", b->narrow[0] == start + sizeof *b && b->narrow[7] == b->narrow[0] + 4 &&
                                         b->narrow[1] == b->narrow[7] + 7 && b->narrow[42] + 9 == start + size, 1);
    int outside = 0, same = 0;
    for (int i = 0; i < 43; i++) {
        outside += (char *)b->wide_[i] < start || (char *)b->wide_[i] >= start + size;
        same += !strcmp(units(b->wide_[i], (int)wcslen(b->wide_[i])), b->narrow[i]);
    }
    check("time.names.wide-outside", outside, 43);
    check("time.names.wide", same, 43);
    p_free(b);
}

static void heap(void) {
    void *volatile p = p__aligned_malloc(0, 16);
    check("heap.aligned-0", p != NULL && (uintptr_t)p % 16 == 0, 1);
    p__aligned_free(p);
    // Above _HEAP_MAXREQ the heap is not asked, so the last error stays.
    volatile size_t big = SIZE_MAX;
    p = p_malloc(8);
    static const struct { int less; DWORD error; } sizes[] = {{0, 12345}, {17, 12345}, {31, 8}, {4096, 8}};
    for (int i = 0; i < 4; i++) {
        char name[32];
        snprintf(name, sizeof name, "heap.max-%d", sizes[i].less);
        SetLastError(12345);
        *p__errno() = 0;
        int ok = p_malloc(big - sizes[i].less) == NULL && GetLastError() == sizes[i].error && *p__errno() == ENOMEM;
        SetLastError(12345);
        *p__errno() = 0;
        ok += p_realloc(p, big - sizes[i].less) == NULL && GetLastError() == sizes[i].error && *p__errno() == ENOMEM;
        check(name, ok, 2);
    }
    p_free(p);
    SetLastError(12345);
    ERR("heap.calloc-over", p_calloc(big / 2, 3) == NULL && GetLastError() == 12345, 1, ENOMEM);
}

static handler *inside;
static void __cdecl second(int sig) { (void)sig; }
static void __cdecl first(int sig) { inside = p_signal(sig, second); }

static void signals(void) {
    // The handler of the first two is not SIG_DFL inside (run 51923981536), nor is
    // it the one that runs (run 52106714478): what signal() returns there is not
    // known. minwine leaves it.
    static const struct { const char *name; int sig, stays; } all[] = {
        {"segv", SIGSEGV, 1}, {"ill", SIGILL, 1}, {"fpe", SIGFPE, 0}, {"int", SIGINT, 0}, {"term", SIGTERM, 0},
        {"abrt", SIGABRT, 0}};
    for (int i = 0; i < 6; i++) {
        char name[32];
        snprintf(name, sizeof name, "signal.%s", all[i].name);
        p_signal(all[i].sig, first);
        p_raise(all[i].sig);
        check(name, inside == SIG_DFL, !all[i].stays);
        if (all[i].stays) printf("observe %s: %d\n", n(name), inside == first);
        p_signal(all[i].sig, SIG_DFL);
    }
}

static void digits(void) {
    static const struct { double value; int count; const char *e; int edec; const char *f; int fdec; const char *g; } all[] = {
        {1.5, -2, "", 1, "", 1, "000"}, {1.5, 0, "", 1, "2", 1, "e+000"}, {1.5, 2, "15", 1, "150", 1, "1.5"},
        {9.996, -1, "", 1, "1", 2, NULL}, {9.996, 0, "", 2, "10", 2, "e+001"}, {9.996, 1, "1", 2, "100", 2, "10"},
        {9.996, 2, "10", 2, "1000", 2, "10."}, {9.996, 5, "99960", 1, "999600", 1, "9.996"}};
    for (int i = 0; i < 8; i++) {
        char room[32], *b = room + 8, name[32];
        int dec, sign;
        const char *s = p__ecvt(all[i].value, all[i].count, &dec, &sign);
        snprintf(name, sizeof name, "digits.%g/%d", all[i].value, all[i].count);
        text(name, s, all[i].e);
        check(name, dec, all[i].edec);
        text(name, p__fcvt(all[i].value, all[i].count, &dec, &sign), all[i].f);
        check(name, dec, all[i].fdec);
        s = p__gcvt(all[i].value, all[i].count, b);
        text(name, s ? s : "NULL", all[i].g ? all[i].g : "NULL");
    }
    int dec, sign;
    text("digits.25", p__ecvt(-123.456, 25, &dec, &sign),
         old ? "1234560000000000000000000" : "1234560000000000030695446");
    text("digits.infinity", p__ecvt(INFINITY, 3, &dec, &sign), "1#J");
}

static void math(void) {
    volatile double inf = INFINITY, nan = NAN;
    ERR("math.exp-under", p_exp(-1000) == 0, 1, 0);
    ERR("math.exp-infinity", p_exp(inf) == inf, 1, 0);
    ERR("math.exp-nan", p_exp(nan) != p_exp(nan), 1, old ? EDOM : 0);
    ERR("math.log-nan", p_log(nan) != p_log(nan), 1, old ? EDOM : 0);
    ERR("math.sinh-denormal", p_sinh(1e-310) == 1e-310, 1, 0);
}

// msvcrt's own formatted functions.
static void formats(void) {
    int(__cdecl *print)(char *, const char *, ...) = (void *)GetProcAddress(module, "sprintf");
    int(__cdecl *scan)(const char *, const char *, ...) = (void *)GetProcAddress(module, "sscanf");
    int(__cdecl *count)(wchar_t *, size_t, const wchar_t *, ...) = (void *)GetProcAddress(module, "_swprintf_c");
    char b[32];
    wchar_t w[8];
    int stored = 77;
    ERR("print.n", print(b, "abc%nd", &stored), -1, EINVAL);
    check("print.n.stored", stored, 77);
    ERR("print.j", print(b, "[%j] %d %d", 41, 42), 8, 0);
    text("print.j.text", b, "[] 41 42");
    memset(b, 0, sizeof b);
    ERR("print.wide-lost", print(b, "%ls!", L"a\x436"), -1, EILSEQ);
    text("print.wide-lost.text", b, "a");
    ERR("print.character-lost", print(b, "%lc!", 0x436), 1, EILSEQ);
    text("print.character-lost.text", b, "!");
    FILL(w);
    check("print.count", count(w, 4, L"%d", 12345), -1);
    text("print.count.text", units(w, 5), "\\0000234\\2323");
    // The buffer after a text that does not fit, and without a format.
    int(__cdecl *safe)(wchar_t *, size_t, const wchar_t *, ...) = (void *)GetProcAddress(module, "swprintf_s");
    int(__cdecl *safe_n)(char *, size_t, size_t, const char *, ...) = (void *)GetProcAddress(module, "_snprintf_s");
    FILL(w);
    ERR("print.s", safe(w, 3, L"%d", 12345), -1, ERANGE);
    text("print.s.text", units(w, 5), "\\00002\\0000\\2323\\2323");
    FILL(w);
    ERR("print.s.format", safe(w, 3, NULL), -1, EINVAL);
    text("print.s.format.text", units(w, 2), "\\2323\\2323");
    int(__cdecl *safe_a)(char *, size_t, const char *, ...) = (void *)GetProcAddress(module, "sprintf_s");
    check("print.sprintf_s.exported", safe_a != NULL, 1);
    if (safe_a) {
        ERR("print.sprintf_s", safe_a(b, sizeof b, "%d %s", 12, "x"), 4, 0);
        text("print.sprintf_s.text", b, "12 x");
        memset(b, '#', sizeof b);
        ERR("print.sprintf_s.short", safe_a(b, 3, "%d", 12345), -1, ERANGE);
        yes("print.sprintf_s.short.text", !memcmp(b, "\0" "2\0###", 6));
    }
    memset(b, '#', sizeof b);
    ERR("print.sn", safe_n(b, 3, 9, "%d", 12345), -1, ERANGE);
    yes("print.sn.text", !memcmp(b, "\0" "2\0###", 6));
    memset(b, '#', sizeof b);
    ERR("print.sn-cut", safe_n(b, 3, (size_t)-1, "%d", 12345), -1, ERANGE);
    yes("print.sn-cut.text", !memcmp(b, "12\0###", 6));
    int(__cdecl *wide)(const wchar_t *, const wchar_t *, ...) = (void *)GetProcAddress(module, "swscanf");
    ERR("scan.nothing", scan("", "%d", &stored), -1, 0);
    ERR("scan.spaces", scan("  ", "%d", &stored), -1, 0);
    ERR("scan.wide-nothing", wide(L"", L"%d", &stored), 0, 0);
    ERR("scan.prefix-end", scan("0x", "%i", &stored), -1, 0);
    ERR("scan.prefix", scan("0xg", "%x", &stored), 0, 0);
    ERR("scan.F", scan("1.5", "%F", b), 0, 0);
    ERR("scan.point", scan(".", "%lf", b), -1, 0);
    check("scan.stored", stored, 77);
}

int main(void) {
    for (old = 1; old >= 0; old--) {
        runtime = old ? "msvcrt" : "ucrtbase";
        module = LoadLibraryW(MODULE);
        load();
        if (missing)
            break;
        void *(__cdecl *set)(void *) = (void *)GetProcAddress(module, "_set_invalid_parameter_handler");
        if (set)
            set((void *)invalid);
        streams();
        times();
        heap();
        signals();
        digits();
        math();
        if (old)
            formats();
    }
    return done();
}
