// level: kernel32-only
// cflags: -fno-builtin
//
// The fourth round of m11_crt_state_probe (D1463): what ucrtbase.dll and msvcrt.dll do
// - with the object of localeconv when setlocale runs and the program has written to it;
// - with a count past the largest int, and with the characters of UTF-8 up to a count;
// - with a stream after a secure scan that found no room, and in msvcrt's sscanf_s;
// - with error texts that do not fit, copies of nothing and strings without an end;
// - with a buffer they may not write to, and whether the stream or descriptor is free
//   for another thread after that fault;
// - with a table of environment variables that main was given, once a variable is set;
// and which Windows names the locales of ucrtbase have.
// It only observes. Its files are its own, in the current directory, and are gone
// after it.
#define FOURTH_ROUND
#include "m11_crt_state_probe3.c"

// ------------------------------------------------------------------- localeconv

typedef struct {
    char *decimal_point, *thousands_sep, *grouping, *int_curr_symbol, *currency_symbol, *rest[5];
    char int_frac_digits, frac_digits;
} LCONV;

static void a_lconv(const char *what, const LCONV *l) {
    say("  "), say(what), say(" "), show(l->decimal_point, 1), show(l->thousands_sep, *l->thousands_sep != 0);
    show(l->currency_symbol, *l->currency_symbol != 0), put(' '), number(l->frac_digits), say("\n");
}

static void conventions(void) {
    F(LCONV *, localeconv, (void));
    F(const char *, setlocale, (int, const char *));
    static const struct {
        const char *what, *name;
        int category;
    } steps[] = {{"all to C again", "C", 0},          {"what it is", 0, 0},
                 {"LC_CTYPE", ".1252", 2},            {"LC_NUMERIC", ".1252", 4},
                 {"LC_NUMERIC again", ".1252", 4},    {"LC_MONETARY", ".1252", 3},
                 {"LC_TIME", ".1252", 5},             {"all to English", ".1252", 0},
                 {"all to English again", ".1252", 0}, {"LC_NUMERIC to C", "C", 4},
                 {"all to C", "C", 0}};
    setlocale(0, "C");
    LCONV *first = localeconv();
    a_lconv("at first", first);
    for (size_t i = 0; i < sizeof steps / sizeof *steps; i++) {
        LCONV *before = localeconv();
        char was = before->frac_digits;
        before->frac_digits = 5;
        const char *is = setlocale(steps[i].category, steps[i].name);
        say(dll), put(' '), say(steps[i].what), say(" gives "), say(is), say("\n");
        LCONV *after = localeconv();
        say("  the same object: "), number(after == before), say(", the first: "), number(after == first), say("\n");
        a_lconv("now", after);
        if (after == before && after->frac_digits == 5)
            after->frac_digits = was;
    }
}

/// The objects that were given out before, in a part of its own: they may be gone.
static void old_conventions(void) {
    F(LCONV *, localeconv, (void));
    F(const char *, setlocale, (int, const char *));
    setlocale(0, "C");
    LCONV *c = localeconv();
    setlocale(4, ".1252");
    LCONV *n = localeconv();
    say("  C's was "), a_lconv("", c);
    setlocale(3, ".1252");
    say("  C's was "), a_lconv("", c);
    say("  the English numbers' was "), a_lconv("", n);
    setlocale(0, "C");
}

// ------------------------------------------------------------------- characters

static void counted(void) {
    F(size_t, mbstowcs, (WCHAR *, const char *, size_t));
    F(size_t, wcstombs, (char *, const WCHAR *, size_t));
    F(size_t, _mbstrlen, (const char *));
    F(size_t, _mbstrnlen, (const char *, size_t));
    F(const char *, setlocale, (int, const char *));
    WCHAR w[8] = {0};
    char b[8] = {0};
    static const char *const names[] = {"C", ".1252", ".UTF-8"};
    for (int i = 0; i < 3; i++) {
        if (!setlocale(0, names[i]))
            continue;
        say("in "), say(names[i]), say("\n");
        ASK("mbstowcs of INT_MAX", mbstowcs(w, "A", 0x7fffffff));
        ASK("mbstowcs of more", mbstowcs(w, "A", (size_t)0x7fffffff + 1));
        ASK("mbstowcs of all", mbstowcs(w, "A", (size_t)-1));
        ASK("mbstowcs of NULL", mbstowcs(w, 0, 8));
        ASK("mbstowcs of NULL, none", mbstowcs(w, 0, 0));
        ASK("mbstowcs to NULL", mbstowcs(0, "abc", 0));
        ASK("wcstombs of INT_MAX", wcstombs(b, L"A", 0x7fffffff));
        ASK("wcstombs of more", wcstombs(b, L"A", (size_t)0x7fffffff + 1));
        ASK("wcstombs of all", wcstombs(b, L"A", (size_t)-1));
        ASK("wcstombs of NULL", wcstombs(b, 0, 8));
        ASK("wcstombs of NULL, none", wcstombs(b, 0, 0));
        static const char text[] = "h\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80z";
        if (_mbstrlen)
            ASK("_mbstrlen", _mbstrlen(text));
        for (int n = 0; _mbstrnlen && n < 14; n++) {
            say("to "), number(n), put(' ');
            ASK("_mbstrnlen", _mbstrnlen(text, (size_t)n));
        }
        static const char *const bad[] = {"\x80", "a\xc3", "\xc3z", "\xe2\x82", "\xc0\x80", "\xf5\x80\x80\x80"};
        for (int k = 0; k < 6; k++) {
            if (_mbstrlen)
                ASK("_mbstrlen of no text", _mbstrlen(bad[k]));
            if (_mbstrnlen)
                ASK("_mbstrnlen of no text", _mbstrnlen(bad[k], 10));
        }
    }
    setlocale(0, "C");
}

static void names_of_locales(void) {
    F(const char *, setlocale, (int, const char *));
    F(WCHAR **, ___lc_locale_name_func, (void));
    static const char *const from[] = {
        "American", "American.437", "English", "english", "ENU", "enu", "en_US", "en_US.utf8", "EN-US", "en-Us.1252",
        "english_us", "English_United States", "English_United States.1252", "english_united states.UTF-8", "usa",
        ".1252", ".437", ".UTF-8", "", "en.utf8", "english-american", "us",
    };
    if (!___lc_locale_name_func)
        return;
    for (size_t i = 0; i < sizeof from / sizeof *from; i++) {
        const char *is = setlocale(0, from[i]);
        put('"'), say(from[i]), say("\" is "), say(is);
        for (int c = 0; is && c < 6; c += 2) {
            const WCHAR *w = ___lc_locale_name_func()[c];
            put(' ');
            if (!w)
                say("NULL");
            for (; w && *w; w++)
                put((char)*w);
        }
        say("\n");
        setlocale(0, "C");
    }
}

// ------------------------------------------------------------------------ scans

static int scan_file(void *f, const char *format, ...) {
    F(int, __stdio_common_vfscanf, (unsigned long long, void *, const char *, void *, __builtin_va_list));
    F(int, fscanf_s, (void *, const char *, void *, void *, void *));
    __builtin_va_list ap;
    __builtin_va_start(ap, format);
    int r;
    if (ucrt)
        r = __stdio_common_vfscanf(1, f, format, 0, ap);
    else {
        void *a = __builtin_va_arg(ap, void *), *b = __builtin_va_arg(ap, void *), *c = __builtin_va_arg(ap, void *);
        r = fscanf_s(f, format, a, b, c);
    }
    __builtin_va_end(ap);
    return r;
}

static void short_scans(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, fgetc, (void *));
    F(int, sscanf_s, (const char *, const char *, void *, void *, void *));
    F(int, _snscanf_s, (const char *, size_t, const char *, void *, void *, void *));
    F(int, swscanf_s, (const WCHAR *, const WCHAR *, void *, void *, void *));
    static const char keep[] = "keep";
    static const struct {
        const char *what, *format;
        int room;
    } some[] = {{"a word in 4", "%s", 4},           {"a word in 1", "%s", 1},       {"a word in 0", "%s", 0},
                {"3 characters in 2", "%3c", 2},    {"3 characters in 0", "%3c", 0}, {"2 characters in 2", "%2c", 2},
                {"a set in 2", "%[a-f]", 2},        {"4 of a word in 4", "%4s", 4}, {"3 of a word in 4", "%3s", 4},
                {"a number and a word in 2", "%*d%s", 2}};
    char b[16];
    int after = 5;
    for (size_t i = 0; i < sizeof some / sizeof *some; i++) {
        make(name, i == 9 ? "12abcdef 7" : "abcdef 7", i == 9 ? 10 : 8);
        void *f = fopen(name, "r");
        say("file ");
        WITH(some[i].what, keep, scan_file(f, some[i].format, b, (void *)(intptr_t)some[i].room, &after));
        ASK("  then", fgetc(f));
        fclose(f);
        if (!ucrt) {
            say("text ");
            WITH(some[i].what, keep, sscanf_s("abcdef 7", some[i].format, b, (void *)(intptr_t)some[i].room, &after));
            say("counted ");
            WITH(some[i].what, keep,
                 _snscanf_s("abcdef 7", 8, some[i].format, b, (void *)(intptr_t)some[i].room, &after));
        }
    }
    if (!ucrt)
        WITH("wide word in 4", keep, swscanf_s(L"abcdef 7", L"%S", b, (void *)4, 0));
}

// ----------------------------------------------------------------- short buffers

static void more_room(void) {
    F(int, strncpy_s, (char *, size_t, const char *, size_t));
    F(int, strncat_s, (char *, size_t, const char *, size_t));
    F(int, strcat_s, (char *, size_t, const char *));
    F(int, wcscpy_s, (WCHAR *, size_t, const WCHAR *));
    F(int, wcsncat_s, (WCHAR *, size_t, const WCHAR *, size_t));
    F(int, _strerror_s, (char *, size_t, const char *));
    F(int, _wcserror_s, (WCHAR *, size_t, int));
    F(int, __wcserror_s, (WCHAR *, size_t, const WCHAR *));
    F(int, _strlwr_s, (char *, size_t));
    F(int, _strset_s, (char *, size_t, int));
    F(int, _strnset_s, (char *, size_t, int, size_t));
    F(int, _mbscpy_s, (char *, size_t, const char *));
    F(int, _mbscat_s, (char *, size_t, const char *));
    F(int, _mbsncpy_s, (char *, size_t, const char *, size_t));
    F(int, _mbsnbcpy_s, (char *, size_t, const char *, size_t));
    F(int, _mbsnbcat_s, (char *, size_t, const char *, size_t));
    char b[64];
    static const char full[] = {'k', 'e', 'e', 'p', 'e', 'r'}, keep[] = "keep";
    WITH("strncpy_s nowhere, none", keep, strncpy_s(0, 0, 0, 0));
    WITH("strncpy_s nowhere, none of a text", keep, strncpy_s(0, 0, "x", 0));
    WITH("strncpy_s in 0, none", keep, strncpy_s(b, 0, "x", 0));
    WITH("strncat_s without an end, none of NULL", full, strncat_s(b, 4, 0, 0));
    WITH("strcat_s without an end of NULL", full, strcat_s(b, 4, 0));
    WITH("wcscpy_s too small", keep, wcscpy_s((WCHAR *)b, 3, L"xyz"));
    WITH("wcsncat_s of NULL", keep, wcsncat_s((WCHAR *)b, 8, 0, 1));
    WITH("_strlwr_s without an end", full, _strlwr_s(b, 4));
    WITH("_strset_s without an end", full, _strset_s(b, 4, 'x'));
    WITH("_strset_s in 0", full, _strset_s(b, 0, 'x'));
    WITH("_strnset_s without an end", full, _strnset_s(b, 4, 'x', 2));
    WITH("_strnset_s without an end, none", full, _strnset_s(b, 4, 'x', 0));
    WITH("_mbscpy_s too small", keep, _mbscpy_s(b, 3, "xyz"));
    WITH("_mbscpy_s of NULL", keep, _mbscpy_s(b, 10, 0));
    WITH("_mbscat_s without an end", full, _mbscat_s(b, 4, "x"));
    WITH("_mbscat_s too small", keep, _mbscat_s(b, 6, "xyz"));
    WITH("_mbsncpy_s of NULL, none", keep, _mbsncpy_s(b, 10, 0, 0));
    WITH("_mbsnbcpy_s too small", keep, _mbsnbcpy_s(b, 3, "xyz", 3));
    WITH("_mbsnbcpy_s of NULL, none", keep, _mbsnbcpy_s(b, 10, 0, 0));
    WITH("_mbsnbcat_s of NULL", keep, _mbsnbcat_s(b, 10, 0, 1));
    WITH("_mbsnbcat_s too small", keep, _mbsnbcat_s(b, 6, "xyz", 3));
    static const size_t sizes[] = {1, 8, 25, 26, 27, 28, 40};
    for (int i = 0; i < 7; i++) {
        size_t n = sizes[i];
        F(int *, _errno, (void));
        say("size "), number((long long)n), say("\n");
#define TEXT(what, units, call) \
    do { \
        for (int i_ = 0; i_ < 64; i_++) \
            b[i_] = '#'; \
        seed(), *_errno() = 2; \
        answer(what, call); \
        say("  "); \
        for (int i_ = 0; i_ < 34; i_++) \
            put(b[i_ * units % 64] ? b[i_ * units % 64] : '.'); \
        say("\n"); \
    } while (0)
        TEXT("_strerror_s", 1, _strerror_s(b, n, 0));
        TEXT("_strerror_s of a", 1, _strerror_s(b, n, "a"));
        if (n < 30) {
            TEXT("_wcserror_s", 2, _wcserror_s((WCHAR *)b, n, 2));
            TEXT("__wcserror_s", 2, __wcserror_s((WCHAR *)b, n, 0));
            TEXT("__wcserror_s of a", 2, __wcserror_s((WCHAR *)b, n, L"a"));
        }
    }
}

// ------------------------------------------------- a fault while something is held

static void *held_stream;
static int held_fd, reached;

static DWORD __stdcall use_stream(void *unused) {
    (void)unused;
    F(int, fgetc, (void *));
    F(int, _close, (int));
    if (held_stream)
        fgetc(held_stream);
    else
        _close(held_fd);
    reached = 1;
    return 0;
}

static DWORD __stdcall reads_badly(void *unused) {
    (void)unused;
    F(size_t, fread, (void *, size_t, size_t, void *));
    F(int, _read, (int, void *, unsigned));
    if (held_stream)
        fread((void *)16, 1, 3, held_stream);
    else
        _read(held_fd, (void *)16, 3);
    return 0;
}

static void faults(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, _open, (const char *, int, int));
    make(name, "abcdef", 6);
    for (int which = 0; which < 3; which++) {
        held_stream = which == 0 ? fopen(name, "r") : 0;
        // Binary, then text.
        held_fd = which ? _open(name, which == 1 ? 0x8000 : 0x4000, 0) : -1;
        WaitForSingleObject(CreateThread(0, 0, reads_badly, 0, 0, 0), 10000);
        reached = 0;
        WaitForSingleObject(CreateThread(0, 0, use_stream, 0, 0, 0), 3000);
        say(dll), say(which == 0 ? " a stream" : which == 1 ? " a binary file" : " a text file");
        say(" is free after a fault: "), number(reached), say("\n");
    }
}

// ----------------------------------------------------------------- main's tables

static void tables(void) {
    F(int, __getmainargs, (int *, char ***, char ***, int, int *));
    F(int, _putenv, (const char *));
    F(char ***, __p__environ, (void));
    F(char *, getenv, (const char *));
    if (!__getmainargs)
        return;
    char ***now = __p__environ ? __p__environ() : (char ***)GetProcAddress(module, "_environ");
    int argc, mode = 0;
    char **argv, **first, **second;
    __getmainargs(&argc, &argv, &first, 0, &mode);
    say("the first is _environ: "), number(*now == first), say("\n");
    int n = 0;
    while (first[n])
        n++;
    _putenv("M11_FOURTH=1");
    say("_environ moved: "), number(*now != first), say("\n");
    int m = 0;
    while (first[m])
        m++;
    say("the first grew by "), number(m - n), say("\n");
    __getmainargs(&argc, &argv, &second, 0, &mode);
    say("the second is the first: "), number(second == first), say(", _environ: "), number(*now == second);
    say("\n");
    for (m = 0; second[m];)
        m++;
    say("it has "), number(m - n), say(" more\n");
    _putenv("M11_FIFTH=1");
    say("_environ is the second: "), number(*now == second), say("\n");
    for (m = 0; second[m];)
        m++;
    say("it has "), number(m - n), say(" more\n");
    say("getenv "), say(getenv("M11_FOURTH")), say("\n");
}

// ------------------------------------------------------- what C14 left open

static void *seen_there;

static DWORD __stdcall there(void *unused) {
    (void)unused;
    F(void *, localeconv, (void));
    seen_there = localeconv();
    return 0;
}

static void open_questions(void) {
    F(LCONV *, localeconv, (void));
    F(const char *, setlocale, (int, const char *));
    F(size_t, mbstowcs, (WCHAR *, const char *, size_t));
    F(size_t, wcstombs, (char *, const WCHAR *, size_t));
    F(long long, _mkgmtime64, (TM *));
    F(long long, _mktime64, (TM *));
    F(int, _mkgmtime32, (TM *));
    F(WCHAR **, ___lc_locale_name_func, (void));
    static const char *const names[] = {"C", ".1252", ".UTF-8"};
    for (int i = 0; i < 3; i++) {
        if (!setlocale(0, names[i]))
            continue;
        say("in "), say(names[i]), say("\n");
        ASK("mbstowcs to NULL of all", mbstowcs(0, "abc", (size_t)-1));
        ASK("wcstombs to NULL of all", wcstombs(0, L"abc", (size_t)-1));
        ASK("mbstowcs of NULL to NULL, none", mbstowcs(0, 0, 0));
        ASK("wcstombs of NULL to NULL, none", wcstombs(0, 0, 0));
        WaitForSingleObject(CreateThread(0, 0, there, 0, 0, 0), 10000);
        say("another thread has the same object: "), number(seen_there == (void *)localeconv()), say("\n");
    }
    static const TM far[] = {
        {0, 0, 0, 1, 14, 68},   {0, 0, 0, 1, -14, 69},  {0, 0, 0, 1, 14, 138}, {0, 0, 0, 1, 14, 139}, {0, 0, 0, 1, 14, 140},
        {0, 0, 0, 1, 14, 1100}, {0, 0, 0, 1, 14, 1101}, {0, 0, 0, 1, 14, 1102}, {0, 0, 0, 1, 26, 1099}, {0, 0, 0, 1, 14, 2000},
    };
    for (size_t i = 0; i < sizeof far / sizeof *far; i++) {
        TM t = far[i];
        say("from"), a_time(&t);
        ASK("_mktime64", _mktime64(&t));
        a_time(&t);
        t = far[i];
        ASK("_mkgmtime64", _mkgmtime64(&t));
        a_time(&t);
        t = far[i];
        if (_mkgmtime32)
            ASK("_mkgmtime32", _mkgmtime32(&t));
        a_time(&t);
    }
    static const char *const spelled[] = {"EN_us.UTF-8", "en_us", "en-us.utf8", "en-US.UTF-8", "En.utf-8"};
    for (int i = 0; ___lc_locale_name_func && i < 5; i++) {
        const char *is = setlocale(0, spelled[i]);
        say(spelled[i]), say(" is "), say(is), put(' ');
        for (const WCHAR *w = is ? ___lc_locale_name_func()[2] : 0; w && *w; w++)
            put((char)*w);
        say("\n");
    }
    setlocale(0, "C");
}

void entry(void) {
    static const PART parts[] = {conventions, old_conventions, counted, names_of_locales, short_scans,
                                 more_room,   faults,          tables,  open_questions};
    in_children(parts, 9, -1);
}
