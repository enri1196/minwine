// level: kernel32-only
// cflags: -fno-builtin -Wno-unused-function -Wno-format
//
// The seventeenth round of m11_crt_state_probe (D1464): what follows from run C32. The
// arguments of msvcrt.dll's __crtLCMapStringW, the characters beyond 0xFFFF that have another
// case, errno after the functions that read numbers and after setlocale, which formats one
// argument may have twice, scans at the end of the input, _tempnam's folders, tmpnam_s's
// names and fopen's modes. It judges nothing and prints no address.
#define LAST_ENTRY last_entry
#include "m11_crt_state_probe16.c"

#ifdef __i386__
typedef __builtin_va_list List;
#define BEGIN(list, last) __builtin_va_start(list, last)
#define END(list) __builtin_va_end(list)
#else
typedef __builtin_ms_va_list List;
#define BEGIN(list, last) __builtin_ms_va_start(list, last)
#define END(list) __builtin_ms_va_end(list)
#endif

__declspec(dllimport) DWORD __stdcall GetLastError(void);
__declspec(dllimport) void __stdcall SetLastError(DWORD);
__declspec(dllimport) DWORD __stdcall GetCurrentProcessId(void);
__declspec(dllimport) int __stdcall LCMapStringW(DWORD, DWORD, const WCHAR *, int, WCHAR *, int);
__declspec(dllimport) int __stdcall LCMapStringEx(const WCHAR *, DWORD, const WCHAR *, int, WCHAR *, int, void *, void *, intptr_t);

static const char english[] = "English_United States.1252";

// ---------------------------------------------------------- __crtLCMapStringW

/// One call in a process of its own: the locale may be the first argument or the second, a
/// number or a name.
static void maps(int how) {
    typedef int(__cdecl * First)(const void *, DWORD, const WCHAR *, int, WCHAR *, int, int, int);
    typedef int(__cdecl * Second)(void *, const void *, DWORD, const WCHAR *, int, WCHAR *, int, int, int);
    F(void *, _create_locale, (int, const char *));
    F(const char *, setlocale, (int, const char *));
    static const WCHAR in[] = {'a', 'B', 0xE4, 0}, us[] = {'e', 'n', '-', 'U', 'S', 0}, none[] = {0}, bad[] = {'q', 'q', 'q', 'q', '-', 'z', 0};
    First first = find("__crtLCMapStringW");
    Second second = (Second)first;
    void *made = _create_locale(0, english);
    int r = 0;
    fill(w, 32), seed(), SetLastError(77);
    switch (how) {
    case 0: r = second(0, (void *)0x409, 0x200, in, 4, w, 8, 0, 0); break;
    case 1: r = second(0, us, 0x200, in, 4, w, 8, 0, 0); break;
    case 2: r = second(0, 0, 0x200, in, 4, w, 8, 0, 0); break;
    case 3: r = second(made, (void *)0x409, 0x200, in, 4, w, 8, 0, 0); break;
    case 4: r = second(made, us, 0x200, in, 4, w, 8, 0, 0); break;
    case 5: r = second(0, us, 0x200, in, -1, w, 8, 0, 0); break;
    case 6: r = second(0, us, 0x200, in, 10, w, 16, 0, 0); break;
    case 7: r = second(0, us, 0x200, in, 3, w, 8, 0, 0); break;
    case 8: r = second(0, us, 0x200, in, 4, 0, 0, 0, 0); break;
    case 9: r = second(0, us, 0x200, in, 4, w, 2, 0, 0); break;
    case 10: r = first(us, 0x200, in, 4, w, 8, 0, 0); break;
    case 11: r = first(us, 0x200, in, 3, w, 8, 0, 0); break;
    case 12: r = first(us, 0x200, in, -1, w, 8, 0, 0); break;
    case 13: r = first(us, 0x200, in, 4, 0, 0, 0, 0); break;
    case 14: r = first(none, 0x100, in, 4, w, 8, 0, 0); break;
    case 15: r = first(0, 0x100, in, 4, w, 8, 0, 0); break;
    case 16: r = first(bad, 0x100, in, 4, w, 8, 0, 0); break;
    case 17: setlocale(0, english), r = first(us, 0x200, in, 4, w, 8, 0, 0); break;
    case 18: r = first(us, 0x400, in, 4, w, 32, 0, 0); break;
    case 19: r = second(0, (void *)0x409, 0x200, in, 0, w, 8, 0, 0); break;
    case 20: r = second(0, us, 0x200, in, 0, w, 8, 0, 0); break;
    }
    DWORD error = GetLastError();
    say(" = "), number(r), units(w, 5), say(", last error "), number(error), left();
    ExitProcess(3);
}

// -------------------------------------------------------- beyond 0xFFFF

typedef int (*Map)(WCHAR *);
static WCHAR *(__cdecl *whole)(WCHAR *);
static DWORD how_mapped;
static int by_function(WCHAR *at) { return whole(at) != 0; }
static int by_windows(WCHAR *at) {
    static const WCHAR us[] = {'e', 'n', '-', 'U', 'S', 0};
    WCHAR out[4] = {at[0], at[1], 0, 0};
    int r = LCMapStringEx(us, how_mapped, at, 3, out, 4, 0, 0, 0);
    at[0] = out[0], at[1] = out[1];
    return r;
}

/// The runs of characters that `map` changes by the same number.
static void beyond(const char *what, Map map) {
    say(what), say(":");
    int runs = 0;
    long from = 0, by = 0;
    for (long c = 0x10000; c <= 0x20000; c++) {
        long to = c;
        if (c < 0x20000) {
            WCHAR one[4] = {(WCHAR)(0xD800 + ((c - 0x10000) >> 10)), (WCHAR)(0xDC00 + (c & 0x3FF)), 0, 0};
            map(one);
            to = one[0] >= 0xD800 && one[0] < 0xDC00 ? 0x10000 + ((long)(one[0] - 0xD800) << 10) + (one[1] - 0xDC00) : -1;
        }
        if (to - c != by) {
            if (by)
                say(" "), number(from), say(".."), number(c - 1), say(by > 0 ? " +" : " "), number(by), runs++;
            from = c, by = to - c;
        }
    }
    say(runs ? "\n" : " none\n");
}

static void case_beyond(void) {
    F(const char *, setlocale, (int, const char *));
    setlocale(0, english);
    say(dll), whole = find("_wcslwr"), beyond(" _wcslwr", by_function);
    say(dll), whole = find("_wcsupr"), beyond(" _wcsupr", by_function);
    F(int, _wcsicmp, (const WCHAR *, const WCHAR *));
    F(int, _wcsnicmp, (const WCHAR *, const WCHAR *, size_t));
    F(int, _wcslwr_s, (WCHAR *, size_t));
    static const WCHAR small[] = {0xD801, 0xDC28, 0}, big[] = {0xD801, 0xDC00, 0};
    say(dll), say(" _wcsicmp of a pair in both cases "), number(_wcsicmp(small, big)), say(", _wcsnicmp "), number(_wcsnicmp(small, big, 2)), say("\n");
    for (int k = 0; k < 3; k++)
        w[k] = big[k];
    int r = _wcslwr_s(w, 3);
    say(dll), say(" _wcslwr_s "), number(r), units(w, 3), say("\n");
    setlocale(0, "C");
}

// ---------------------------------------------------------------- numbers

static void readers(void) {
    static const char *const texts[] = {" +7x", "", "x", "99999999999999999999", "1e999", "1e-999"};
    static const char *const names[] = {"atoi", "atol", "_atoi64", "strtol", "strtoul", "_strtoi64", "_strtoui64", "atof", "strtod"};
    static const char *const wides[] = {"_wtoi", "_wtol", "_wtoi64", "wcstol", "wcstoul", "_wcstoi64", "_wcstoui64", "_wtof", "wcstod"};
    static const char *const locales[] = {"_atoi_l", "_atol_l", "_atoi64_l", 0, 0, 0, 0, "_atof_l", 0};
    for (int i = 0; i < 9; i++)
        for (int kind = 0; kind < 3; kind++) {
            const char *name = kind == 2 ? locales[i] : kind ? wides[i] : names[i];
            void *f = name ? find(name) : 0;
            if (!f)
                continue;
            say(dll), put(' '), say(name), say(": errno");
            for (int k = 0; k < 7; k++) {
                WCHAR wide[32];
                for (int j = 0; k < 6 && (wide[j] = (unsigned char)texts[k][j]); j++)
                    ;
                const void *at = k == 6 ? 0 : kind == 1 ? (const void *)wide : texts[k];
                if (k == 6 && i > 2 && legacy)
                    continue;
                F(int *, _errno, (void));
                seed();
                if (kind == 2)
                    ((long long(__cdecl *)(const void *, void *))f)(at, 0);
                else if (i > 6)
                    ((double(__cdecl *)(const void *, void *))f)(at, 0);
                else
                    ((long long(__cdecl *)(const void *, void *, int))f)(at, 0, 10);
                put(' '), number(*_errno());
            }
            say("\n");
        }
}

// --------------------------------------------------------------- setlocale

static DWORD __stdcall names_there(void *unused) {
    (void)unused;
    F(const char *, setlocale, (int, const char *));
    F(void *, _create_locale, (int, const char *));
    static const char *const names[] = {"English", "English", english, ".437"};
    for (int i = 0; i < 4; i++) {
        seed();
        i & 1 ? (void)setlocale(0, names[i]) : (void)_create_locale(0, names[i]);
        say("  another thread "), say(names[i]), left();
    }
    return 0;
}

static void names_again(void) {
    F(const char *, setlocale, (int, const char *));
    F(void *, _create_locale, (int, const char *));
    static const char *const names[] = {".437", "English", english, "English", ".1252", english, ".1252", "nowhere", ".1252", english, "C", english,
        "", english, "", "English_United States.437", ".437", "English_United States.437", "LC_CTYPE=.1252", "LC_CTYPE=.1252;LC_TIME=.437",
        ".437", ".1252"};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        seed();
        const char *r = setlocale(i & 4 ? 2 : 0, names[i]);
        say(dll), say(" setlocale "), number(i & 4 ? 2 : 0), put(' '), say(names[i]), say(r ? " done" : " NULL"), left();
    }
    WaitForSingleObject(CreateThread(0, 0, names_there, 0, 0, 0), 5000);
    seed(), setlocale(0, ".1252"), say("  .1252 here again"), left();
    seed(), setlocale(0, "English"), say("  English"), left();
    seed(), setlocale(0, english), say("  its whole name"), left();
    setlocale(0, "C");
    seed();
    void *r = _create_locale(0, 0);
    say(dll), say(" _create_locale of NULL "), say(r ? "done" : "NULL"), left();
    seed(), r = _create_locale(9, "C");
    say(dll), say(" _create_locale of 9 "), say(r ? "done" : "NULL"), left();
    seed(), r = _create_locale(-1, "C");
    say(dll), say(" _create_locale of -1 "), say(r ? "done" : "NULL"), left();
}

// ------------------------------------------------------ one argument twice

static int format_p(const char *format, ...) {
    List list;
    BEGIN(list, format);
    F(int, _vsprintf_p, (char *, size_t, const char *, List));
    F(int, __stdio_common_vsprintf_p, (unsigned long long, char *, size_t, const char *, void *, List));
    int r = _vsprintf_p ? _vsprintf_p(b, 100, format, list) : __stdio_common_vsprintf_p(0, b, 100, format, 0, list);
    END(list);
    return r;
}

static void twice(void) {
    static const char *const kinds[] = {"d", "i", "u", "x", "o", "c", "C", "hc", "lc", "hd", "ld", "I32d", "lld", "I64d", "Id", "p", "s", "S", "hs", "ls", "f", "e", "Lf", "a", "n"};
    enum { COUNT = sizeof kinds / sizeof *kinds };
    static const WCHAR same[] = {'A', 0, 0};
    (void)same;
    for (int i = 0; i < COUNT; i++) {
        say(dll), say(" %1$"), say(kinds[i]), say(" goes with");
        for (int k = 0; k < COUNT; k++) {
            char format[32];
            int n = 0;
            format[n++] = '%', format[n++] = '1', format[n++] = '$';
            for (const char *s = kinds[i]; *s; s++)
                format[n++] = *s;
            format[n++] = '%', format[n++] = '1', format[n++] = '$';
            for (const char *s = kinds[k]; *s; s++)
                format[n++] = *s;
            format[n] = 0;
            // The text is empty for each kind of character: nothing behind it is read.
            static const WCHAR empty[4];
            int text_ = kinds[i][0] == 's' || kinds[i][0] == 'S' || kinds[i][1] == 's' || kinds[k][0] == 's' || kinds[k][0] == 'S' || kinds[k][1] == 's';
            int r = text_ ? format_p(format, empty, 0, 0) : format_p(format, 65, 0, 0);
            if (r >= 0)
                put(' '), say(kinds[k]);
        }
        say("\n");
    }
    static const char *const stars[] = {"%2$*1$s%1$d", "%2$*1$s%1$x", "%2$*1$s%1$hd", "%2$*1$s%1$c", "%2$.*1$s%1$u", "%2$*1$.*1$s", "%1$d%1$d%2$s", "%3$d", "%1$d%3$d"};
    for (int i = 0; i < (int)(sizeof stars / sizeof *stars); i++) {
        fill(b, 32), seed();
        int r = format_p(stars[i], 5, "ab", 7);
        say(dll), put(' '), say(stars[i]), say(" = "), number(r), put(' '), show(b, 12), left();
    }
}

// ------------------------------------------------------------------ scans

static int scan(const char *in, const char *format, void *one, void *two) {
    F(int, sscanf, (const char *, const char *, ...));
    F(int, __stdio_common_vsscanf, (unsigned long long, const char *, size_t, const char *, void *, void *));
    void *list[] = {one, two};
    return sscanf ? sscanf(in, format, one, two) : __stdio_common_vsscanf(0, in, (size_t)-1, format, 0, list);
}

static void ends_of_input(void) {
    static const char *const formats[] = {"%d%n", "%d%hn", "%d%hhn", "%d%ln", "%d%lln", "%d%I64n", "%d%In", "%d %n", "%d %hn", "%d %lln", "%dx%n", "%dx%hn", "%d%%%n",
        "%d%*n", "%d%c", "%d%3n", "%d%5hn", "%*d%n", "%*d%hn"};
    static const char *const ins[] = {"12", "12 ", "12x", "12%"};
    for (int i = 0; i < (int)(sizeof formats / sizeof *formats); i++)
        for (int k = 0; k < 4; k++) {
            fill(b, 32), seed();
            int one = i > 16;
            int r = one ? scan(ins[k], formats[i], b, 0) : scan(ins[k], formats[i], b + 16, b);
            say(dll), say(" scan "), say(formats[i]), say(" of "), show(ins[k], ins[k][2] ? 3 : 2), say(" = "), number(r);
            for (int j = 0; j < 9; j++)
                put(' '), number((unsigned char)b[j]);
            left();
        }
    if (!legacy)
        return;
    F(int, swscanf, (const WCHAR *, const WCHAR *, ...));
    static const WCHAR in[] = {'1', '2', 0};
    for (int i = 0; i < 6; i++) {
        WCHAR format[16];
        for (int j = 0; (format[j] = (unsigned char)formats[i][j]); j++)
            ;
        fill(b, 32), seed();
        int r = swscanf(in, format, b + 16, b);
        say(dll), say(" swscanf "), say(formats[i]), say(" = "), number(r);
        for (int j = 0; j < 9; j++)
            put(' '), number((unsigned char)b[j]);
        left();
    }
}

// ---------------------------------------------------------- names and modes

/// The kinds of the characters of a name behind its folder: `a` for a letter, `1` for a digit.
static void kinds_of(const char *s) {
    for (const char *at = s; *at; at++)
        if (*at == '\\')
            s = at;
    for (; *s; s++)
        put(*s >= 'a' && *s <= 'z' ? 'a' : *s >= 'A' && *s <= 'Z' ? 'A' : *s >= '0' && *s <= '9' ? '1' : *s);
}

static void temporary_more(void) {
    F(char *, tmpnam, (char *));
    F(int, tmpnam_s, (char *, size_t));
    F(char *, _tempnam, (const char *, const char *));
    F(int, _putenv, (const char *));
    for (int i = 0; i < 3; i++)
        say(dll), say(" tmpnam "), kinds_of(tmpnam(0)), say("\n");
    for (int i = 0; i < 3; i++) {
        fill(b, 60), b[59] = 0;
        int r = tmpnam_s(b, legacy ? 14 : 40);
        say(dll), say(" tmpnam_s "), number(r), put(' '), kinds_of(b), say("\n");
    }
    for (int size = 0; size < 20; size++) {
        fill(b, 60), b[59] = 0;
        int r = tmpnam_s(b, (size_t)size);
        say(dll), say(" tmpnam_s in "), number(size), say(" = "), number(r), put(' '), b[0] == '#' ? say("untouched") : kinds_of(b), say("\n");
    }
    static const char file[] = "C:\\Windows\\System32\\kernel32.dll", dir[] = "C:\\Windows";
    temporary(file, dir, "a"), temporary(0, file, "a"), temporary(dir, 0, "*"), temporary(dir, 0, "a:b"), temporary(" ", dir, "a");
    temporary("\"C:\\Windows", dir, "a"), temporary("\"C:\\m11 none\"", dir, "a"), temporary("\"\"", dir, "a"), temporary("\"C:\\Win\"dows", dir, "a");
    static char set[] = "TMP=";
    _putenv(set);
    char *one = _tempnam(dir, "zz"), *two = _tempnam(dir, "zz");
    long long first = 0, second = 0;
    for (int i = 13; one && one[i] >= '0' && one[i] <= '9'; i++)
        first = first * 10 + one[i] - '0';
    for (int i = 13; two && two[i] >= '0' && two[i] <= '9'; i++)
        second = second * 10 + two[i] - '0';
    say(dll), say(" _tempnam's number: "), say(first < 1000 ? "small" : first >= GetCurrentProcessId() && first < GetCurrentProcessId() + 1000ll ? "the process's" : "another");
    say(", the next is "), number(second - first), say(" more\n");
}

static void modes_more(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, fputs, (const char *, void *));
    F(int, fflush, (void *));
    F(int, fgetc, (void *));
    static const char *const modes[] = {"ra+", "r+a", "wa+", "w+a", "aa+", "rab", "rba", "waa", "wab", "aaa", "rwa", "raw", "rar", "r a", "ra b", "raa", "aw", "a a", "ab+a", "rat", "raS"};
    static const char file[] = "m11_state17.tmp";
    for (int i = 0; i < (int)(sizeof modes / sizeof *modes); i++) {
        void *f = fopen(file, "wb");
        fputs("old", f), fclose(f);
        seed();
        f = fopen(file, modes[i]);
        say(dll), say(" fopen "), say(modes[i]), say(f ? " done" : " NULL"), left();
        if (!f)
            continue;
        seed();
        int r = fputs("N", f), e = fflush(f);
        say("  fputs = "), number(r), put(' '), number(e), left();
        fclose(f);
        f = fopen(file, "rb");
        say("  the file: ");
        for (int c; (c = fgetc(f)) >= 0;)
            put((char)c);
        say("\n"), fclose(f);
    }
    DeleteFileA(file);
}

#ifndef LAST_ENTRY17
#define LAST_ENTRY17 entry
#endif
void LAST_ENTRY17(void) {
    const char *line = GetCommandLineA();
    int n = 0;
    while (line[n])
        n++;
    if (n > 5 && line[n - 4] == '-' && line[n - 5] == ' ') {
        use("msvcrt.dll"), maps(line[n - 1] - 'a');
        ExitProcess(1);
    }
    say("the case of characters beyond 0xFFFF\n");
    how_mapped = 0x100, beyond("LCMAP_LOWERCASE", by_windows);
    how_mapped = 0x200, beyond("LCMAP_UPPERCASE", by_windows);
    how_mapped = 0x1000100, beyond("LCMAP_LOWERCASE in the language's way", by_windows);
    how_mapped = 0x1000200, beyond("LCMAP_UPPERCASE in the language's way", by_windows);
    static const char *const dlls[] = {"msvcrt.dll", "ucrtbase.dll"};
    for (int i = 0; i < 2; i++) {
        use(dlls[i]);
        case_beyond();
        readers();
        names_again();
        twice();
        ends_of_input();
        temporary_more();
        modes_more();
        for (int k = 0; legacy && k < 21; k++)
            child('M', k);
    }
    ExitProcess(0);
}
