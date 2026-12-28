// level: crt
//
// M11 (D1418): numbers, classes and comparisons of msvcrt and ucrtbase as native
// run 52106714478 (Windows Server 2025, docs/m11-evidence/base-api-waves/r2,
// m11_waves_open_probe's [numbers], [digits] and [lines], and [classes] of
// m11_waves_crt_probe, with their 32-bit twins) has them. Every check runs for
// both runtimes, msvcrt first; what differs between them, or in a 32-bit
// process, says so. m11_b_p16_wow64_native.c is this in 32 bits.
#define FUNCTIONS \
    X(int *, _errno, (void)) X(long, strtol, (const char *, char **, int)) \
    X(unsigned long, strtoul, (const char *, char **, int)) X(long, wcstol, (const wchar_t *, wchar_t **, int)) \
    X(double, atof, (const char *)) X(char *, setlocale, (int, const char *)) X(int, isprint, (int)) \
    X(int, iswprint, (wint_t)) X(void *, fopen, (const char *, const char *)) \
    X(int, fclose, (void *)) X(int, fputc, (int, void *)) X(int, fseek, (void *, long, int)) \
    X(wchar_t *, fgetws, (wchar_t *, int, void *))
#include <errno.h>
#include <limits.h>
#include <stdint.h>
static int old; // msvcrt, else ucrtbase
#define MODULE (old ? L"msvcrt.dll" : L"ucrtbase.dll")
#include "m11_b_p19.h"

static HMODULE module;
static const char *runtime;
static const char *n(const char *name) {
    static char ring[4][96];
    static int at;
    char *out = ring[at++ & 3];
    snprintf(out, sizeof ring[0], "%s.%s", runtime, name);
    return out;
}
#define check(name, got, want) (check)(n(name), got, want)
#define text(name, got, want) (text)(n(name), got, want)

static int handled; // calls of ucrtbase's invalid parameter handler
static void __cdecl invalid(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static void numbers(void) {
    static const struct { const char *s; int base; long value; int end; } bases[] = {
        {"0x", 0, 0, 0}, {"0x", 16, 0, 0}, {"0x", 10, 0, 1}, {"0xg", 0, 0, 0}, {"0xg", 16, 0, 0},
        {"0b11", 0, 0, 1}, {"0b11", 16, 0xb11, 4}, {"08", 0, 0, 1}, {"+-1", 10, 0, 0},
    };
    for (int i = 0; i < (int)(sizeof bases / sizeof *bases); i++) {
        char name[48], *end = NULL;
        snprintf(name, sizeof name, "strtol.%s.%d", bases[i].s, bases[i].base);
        *p__errno() = 0;
        long v = p_strtol(bases[i].s, &end, bases[i].base);
        check("strtol.errno", *p__errno(), 0);
        check(name, v, bases[i].value);
        check("strtol.end", end - bases[i].s, bases[i].end);
    }
    char *end;
    ERR("strtoul.-5000000000", p_strtoul("-5000000000", &end, 10), old ? 1 : ULONG_MAX, ERANGE);
    ERR("atof.1e999", p_atof("1e999") > 1e308, 1, 0);
}

// wcstol of every unit: the digits that begin ten, and what it skips.
static void digits(void) {
    char line[512];
    int k = 0;
    for (int c = 1; c < 0x10000; c++) {
        int all = 1;
        for (int d = 0; d < 10 && all; d++) {
            wchar_t s[2] = {(wchar_t)(c + d), 0}, *end = s;
            all = p_wcstol(s, &end, 10) == d && end == s + 1;
        }
        if (all)
            k += snprintf(line + k, sizeof line - k, " %x", c);
    }
    text("wcstol.digits", line,
         " 30 660 6f0 966 9e6 a66 ae6 b66 c66 ce6 d66 e50 ed0 f20 1040 17e0 1810 ff10");
    k = 0;
    for (int c = 1; c < 0x10000; c++) {
        wchar_t s[3] = {(wchar_t)c, '7', 0}, one[2] = {(wchar_t)c, 0}, *end = s, *stop = one;
        if (p_wcstol(s, &end, 10) == 7 && end == s + 2 && c != '+' && !p_wcstol(one, &stop, 10) && stop == one)
            k += snprintf(line + k, sizeof line - k, " %x", c);
    }
    text("wcstol.skips", line,
         old ? " 9 a b c d 20 a0 1680 180e 2000 2001 2002 2003 2004 2005 2006 2007 2008 2009 200a 2028 2029 202f 205f 3000"
             : " 9 a b c d 20 85 a0 1680 180e 2000 2001 2002 2003 2004 2005 2006 2007 2008 2009 200a 2028 2029 202f 205f "
               "3000");
}

// Each function of eight pairs, those with a count of one character.
static void compares(const char *where, const char *function, const char *want) {
    static const char *const pairs[][2] = {{"a", "b"}, {"a", "z"},    {"A", "b"},   {"a", "B"},
                                           {"ab", "AE"}, {"a", "\xE9"}, {"a", "abc"}, {"_", "A"}};
    int(__cdecl * compare)(const char *, const char *, size_t) = (void *)GetProcAddress(module, function);
    char name[64], line[96];
    int k = 0;
    for (int i = 0; compare && i < 8; i++)
        k += snprintf(line + k, sizeof line - k, " %d", compare(pairs[i][0], pairs[i][1], 1));
    snprintf(name, sizeof name, "%s.%s", where, function);
    text(name, compare ? line : NULL, want);
}

static void comparisons(void) {
#define SIGNS " -1 -1 -1 -1 -1 -1 -1 -1"
#define SIGNS1 " -1 -1 -1 -1 0 -1 0 -1"
#define FOLDED " -1 -25 -1 -1 -3 -136 -98 -2"
#define FOLDED1 " -1 -25 -1 -1 0 -136 0 -2"
#define BYTES " -1 -1 -1 1 1 -1 -1 1"
    // In 32 bits the functions that need no table for "C" give a sign.
    const int x86 = sizeof(void *) == 4;
    compares("C", "strcmp", BYTES);
    compares("C", "_stricmp", x86 && old ? SIGNS : FOLDED);
    compares("C", "_strnicmp", x86 ? SIGNS1 : FOLDED1);
    compares("C", "_memicmp", x86 ? SIGNS1 : FOLDED1);
    compares("C", "strcoll", BYTES);
    compares("C", "_stricoll", x86 && old ? SIGNS : FOLDED);
    compares("C", "_strncoll", x86 && old ? " -1 -25 -33 31 32 -136 0 30" : " -1 -1 -1 1 1 -1 0 1");
    compares("C", "_mbscmp", BYTES);
    compares("C", "_mbsicmp", x86 && old ? SIGNS : FOLDED);
    check("C.isprint.tab", p_isprint(9) != 0, 0);
    text("setlocale", p_setlocale(0, "English_United States.1252"), "English_United States.1252");
    compares("English", "strcmp", BYTES);
    compares("English", "_stricmp", FOLDED);
    compares("English", "_strnicmp", FOLDED1);
    compares("English", "_memicmp", FOLDED1);
    compares("English", "strcoll", SIGNS);
    compares("English", "_stricoll", SIGNS);
    compares("English", "_strncoll", " -1 -1 -1 -1 -1 -1 0 -1");
    compares("English", "_mbscmp", BYTES);
    compares("English", "_mbsicmp", FOLDED);
    check("English.isprint.tab", p_isprint(9) != 0, 1);
    p_setlocale(0, "C");
}

static void wide_classes(void) {
    // "9 20-7e a0-2b8": a tab prints too. The probe asked msvcrt only.
    if (old)
        check("iswprint.tab", p_iswprint(9) != 0, 1);
    check("iswprint.line-feed", p_iswprint(0xa) != 0, 0);
    check("iswprint.space", p_iswprint(0x20) != 0, 1);
    check("iswprint.7f", p_iswprint(0x7f) != 0, 0);
    // Of ucrtbase native run 52258090154 (docs/m11-evidence/typed/C21).
    check("iswprint.a0", p_iswprint(0xa0) != 0, old);
    check("iswprint.2b9", p_iswprint(0x2b9) != 0, 0);
}

static void lines(void) {
    wchar_t w[4] = L"~~~";
    void *f = p_fopen("native16.txt", "w+");
    p_fputc('x', f);
    p_fseek(f, 0, 0);
    handled = 0;
    ERR("fgetws.0", p_fgetws(w, 0, f) == NULL, 1, 0);
    check("fgetws.0.handler", handled, 0);
    ERR("fgetws.-1", p_fgetws(w, -1, f) == NULL, 1, EINVAL);
    check("fgetws.-1.handler", handled, !old);
    (wide)(n("fgetws.buffer"), w, L"~~~");
    p_fclose(f);
    DeleteFileA("native16.txt");
}

int main(void) {
    for (old = 1; old >= 0; old--) {
        runtime = old ? "msvcrt" : "ucrtbase";
        load();
        module = LoadLibraryW(MODULE);
        void(__cdecl * handler)(void *) = (void *)GetProcAddress(module, "_set_invalid_parameter_handler");
        if (handler)
            handler(invalid);
        numbers();
        digits();
        comparisons();
        wide_classes();
        lines();
    }
    return done();
}
