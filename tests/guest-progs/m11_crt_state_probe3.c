// level: kernel32-only
// cflags: -fno-builtin
//
// The third round of m11_crt_state_probe (D1463): what ucrtbase.dll and msvcrt.dll do
// - with more of fopen's modes, and a Ctrl+Z at the end of a file opened to append;
// - with a stream whose descriptor the program has closed;
// - with times next to the limits C12 found, by the functions that make them;
// - with characters, classes and case in code page 437 and in UTF-8;
// - with the locale names in _create_locale, and the names behind them;
// - with descriptors 0 to 2 of a console program (_set_app_type);
// - when numbers are written in a radix there is none of, and with _s functions that
//   have too little room or no text;
// and what ucrtbase's operating-system twins do with the environment, code page 932
// and characters their locale has not.
// It only observes. Its files are its own, in the current directory, and are gone
// after it.
#define THIRD_ROUND
#include "m11_crt_state_probe2.c"

// ---------------------------------------------------------------------- streams

static const char *const more_modes[] = {
    "rSR", "rRS", "rSS", "rTT", "rDD", "rNN", "rcc", "rnn", "rcn", "rnc", "rbb", "rtt", "r++", "rwb", "rw+", "rwt", "wr",
    "ww", "aw", "rbtx", "rbtb", "rb+b", "rb+t", "r +", "r+ b", "rb ,", "rb,ccs", "rb,ccs=", "rb,", "w+D", "w+T", "wS", "wR",
};

static void more_streams(void) {
    F(void *, fopen, (const char *, const char *));
    F(void *, _fdopen, (int, const char *));
    F(int, fclose, (void *));
    F(int, fflush, (void *));
    F(int, _open, (const char *, int, int));
    F(int, _close, (int));
    F(int, _fileno, (void *));
    F(int, fgetc, (void *));
    F(int, fputc, (int, void *));
    F(int, fseek, (void *, long, int));
    F(long, ftell, (void *));
    F(void, rewind, (void *));
    F(int, ferror, (void *));
    static const char other[] = "m11_crt_state.new";
    make(name, "ab\r\n12 x\r\n", 10);
    for (size_t i = 0; i < sizeof more_modes / sizeof *more_modes; i++) {
        DeleteFileA(other);
        seed();
        void *f = fopen(more_modes[i][0] == 'r' ? name : other, more_modes[i]);
        say("mode \""), say(more_modes[i]), say("\" ");
        answer("fopen", OK(f));
        if (f) {
            ASK("  fputc", fputc('z', f));
            ASK("  fclose", fclose(f));
        }
        int fd = _open(name, 0x8002, 0);
        seed();
        f = _fdopen(fd, more_modes[i]);
        answer("  _fdopen", OK(f));
        if (f)
            fclose(f);
        else
            _close(fd);
        make(name, "ab\r\n12 x\r\n", 10);
    }
    DeleteFileA(other);
    // The descriptor goes first.
    for (int i = 0; i < 2; i++) {
        make(name, "ab", 2);
        void *f = fopen(name, i ? "w" : "r");
        if (i)
            fputc('x', f);
        else
            fgetc(f);
        ASK("_close of a stream's", _close(_fileno(f)));
        ASK("fflush", fflush(f));
        ASK("ftell", ftell(f));
        ASK("fseek", fseek(f, 0, 0));
        ASK("rewind", (rewind(f), 0));
        ASK("fgetc", fgetc(f));
        ASK("ferror", ferror(f));
        ASK("fclose", fclose(f));
    }
    // Ctrl+Z at the end.
    static const char *const ending[] = {"a+", "a", "r+", "ab+", "w+", "r"};
    for (int i = 0; i < 6; i++) {
        say("mode "), say(ending[i]), say("\n");
        make(name, "ab\x1a", 3);
        void *f = fopen(name, ending[i]);
        ASK("fputc", fputc('c', f));
        ASK("fclose", fclose(f));
        holds("with ^Z", name);
        make(name, "a\x1a" "b", 3);
        f = fopen(name, ending[i]);
        ASK("fputc", fputc('c', f));
        ASK("fclose", fclose(f));
        holds("with ^Z within", name);
    }
}

// ------------------------------------------------------------------------ times

typedef struct {
    int sec, min, hour, day, mon, year, wday, yday, dst;
} TM;

static void a_time(const TM *t) {
    if (!t) {
        say("  none\n");
        return;
    }
    const int f[] = {t->year, t->mon, t->day, t->hour, t->min, t->sec, t->wday, t->yday, t->dst};
    say(" ");
    for (int i = 0; i < 9; i++)
        put(' '), number(f[i]);
    say("\n");
}

static void more_times(void) {
    F(TM *, _gmtime64, (const long long *));
    F(TM *, _localtime64, (const long long *));
    F(TM *, _gmtime32, (const int *));
    F(TM *, _localtime32, (const int *));
    F(TM *, gmtime, (const int *));
    F(long long, _mktime64, (TM *));
    F(long long, _mkgmtime64, (TM *));
    F(int, _mktime32, (TM *));
    F(int, _mkgmtime32, (TM *));
    F(char *, _getdcwd, (int, char *, int));
    static const long long wide[] = {32535291598, 32535291599, 32535291600, 32535295199, 32535295200, 32535298799, 32535298800,
                                     32536789599, 32536850399, 32536853999, 32536857600, 253402300799, -43200, -43201};
    for (size_t i = 0; i < sizeof wide / sizeof *wide; i++) {
        say("at "), number(wide[i]), say("\n");
        TM *t;
        ASK("_gmtime64", OK(t = _gmtime64(&wide[i])));
        a_time(t);
        ASK("_localtime64", OK(t = _localtime64(&wide[i])));
        a_time(t);
    }
    static const int narrow[] = {2147471998, 2147471999, 2147472000, 2147483647, -1, -43200, -43201};
    for (size_t i = 0; i < sizeof narrow / sizeof *narrow; i++) {
        say("at "), number(narrow[i]), say("\n");
        if (_gmtime32) {
            ASK("_gmtime32", OK(_gmtime32(&narrow[i])));
            ASK("_localtime32", OK(_localtime32(&narrow[i])));
        } else if (sizeof(void *) == 4)
            ASK("gmtime", OK(gmtime(&narrow[i])));
    }
    static const TM made[] = {
        {59, 59, 23, 31, 11, 1100}, {0, 0, 0, 1, 0, 1101},     {59, 59, 13, 1, 0, 1101},   {59, 59, 23, 18, 0, 1101},
        {59, 59, 7, 19, 0, 1101},   {0, 0, 8, 19, 0, 1101},    {59, 59, 21, 19, 0, 1101},  {0, 0, 22, 19, 0, 1101},
        {0, 0, 0, 1, 0, 1102},      {0, 0, 0, 1, 0, 8100},     {7, 14, 3, 19, 0, 138},     {8, 14, 3, 19, 0, 138},
        {59, 59, 23, 18, 0, 138},   {0, 0, 0, 19, 0, 138},     {0, 0, 0, 1, 0, 139},       {0, 0, 0, 1, 0, 70},
        {59, 59, 23, 31, 11, 69},   {0, 0, 12, 31, 11, 69},    {59, 59, 11, 31, 11, 69},   {0, 0, 0, 1, 0, 69},
        {0, 0, 0, 1, 0, -2000000},  {0, 0, 0, 1, 2147483647, 70}, {0, 0, 0, 1, -2147483647 - 1, 70},
    };
    for (size_t i = 0; i < sizeof made / sizeof *made; i++) {
        TM t = made[i];
        say("from"), a_time(&t);
        ASK("_mktime64", _mktime64(&t));
        a_time(&t);
        t = made[i];
        if (_mkgmtime64) {
            ASK("_mkgmtime64", _mkgmtime64(&t));
            a_time(&t);
        }
        t = made[i];
        if (_mktime32)
            ASK("_mktime32", _mktime32(&t));
        t = made[i];
        if (_mkgmtime32)
            ASK("_mkgmtime32", _mkgmtime32(&t));
    }
    if (_mktime64)
        ASK("_mktime64(NULL)", _mktime64(0));
    if (_mkgmtime64)
        ASK("_mkgmtime64(NULL)", _mkgmtime64(0));
    char b[300];
    ASK("_getdcwd of drive 27", OK(_getdcwd(27, b, 300)));
    say(dll), say(" the handler ran "), number(calls), say(" times\n");
}

// ------------------------------------------------------------------- characters

/// Runs of the bytes 0 to 255 for which `f` gives something else than for "C".
static void characters(void) {
    F(const char *, setlocale, (int, const char *));
    F(unsigned short *, __pctype_func, (void));
    F(int, toupper, (int));
    F(int, tolower, (int));
    F(WCHAR, towupper, (WCHAR));
    F(WCHAR, towlower, (WCHAR));
    F(int, isalpha, (int));
    F(int, wctomb, (char *, WCHAR));
    F(int, mbtowc, (WCHAR *, const char *, size_t));
    F(size_t, wcstombs, (char *, const WCHAR *, size_t));
    F(size_t, mbstowcs, (WCHAR *, const char *, size_t));
    F(int, strcoll, (const char *, const char *));
    F(int, ___mb_cur_max_func, (void));
    F(unsigned, ___lc_codepage_func, (void));
    static const char *const where[] = {"C", "English_United States.1252", "English_United States.437", ".UTF-8"};
    for (int l = 0; l < 4; l++) {
        if (!setlocale(0, where[l]))
            continue;
        say(dll), say(" in "), say(where[l]), say("\n");
        if (___mb_cur_max_func)
            say("  mb_cur_max "), number(___mb_cur_max_func()), say(" page "), number(___lc_codepage_func()), say("\n");
        const unsigned short *table = __pctype_func();
        say("  classes, and by isalpha\n");
        for (int c = -1; c < 256; c++) {
            unit(table[c]), put(' ');
            if (c >= 0)
                number(isalpha(c) != 0), put(c % 16 == 15 ? '\n' : ' ');
        }
        say("  toupper and tolower\n");
        for (int c = 128; c < 256; c++)
            if (toupper(c) != c || tolower(c) != c)
                unit(c), put('>'), unit(toupper(c)), put('<'), unit(tolower(c)), put(' ');
        say("\n  wide ones\n");
        for (int c = 128; c < 256; c++)
            if (towupper(c) != c || towlower(c) != c)
                unit(c), put('>'), unit(towupper(c)), put('<'), unit(towlower(c)), put(' ');
        say("\n  mbtowc\n");
        for (int c = 128; c < 256; c++) {
            const char b[2] = {(char)c, 0};
            WCHAR w = 0xEEEE;
            int r = mbtowc(&w, b, 1);
            unit(w), say(r == 1 ? " " : r < 0 ? "- " : "? ");
        }
        // Letters that the page has only without their accent, and others.
        static const WCHAR odd[] = {0x80, 0xC0, 0xC1, 0xE3, 0xFF, 0x100, 0x101, 0x131, 0x178, 0x192, 0x391, 0x3B1, 0x3C0,
                                    0x2013, 0x2018, 0x2026, 0x20AC, 0x2122, 0x2502, 0xFF21, 0xFFFD, 0xD83D};
        say("\n  wctomb and wcstombs\n");
        for (size_t i = 0; i < sizeof odd / sizeof *odd; i++) {
            char b[8] = {0}, d[8] = {0};
            WCHAR s[2] = {odd[i], 0};
            int r = wctomb(b, odd[i]);
            int n = (int)wcstombs(d, s, 8);
            say("  "), unit(odd[i]), say(" = "), number(r), put(' '), unit((unsigned char)b[0]);
            say(", "), number(n), put(' '), unit((unsigned char)d[0]), say("\n");
        }
        WCHAR w[8] = {0};
        ASK("mbstowcs", mbstowcs(w, "a\x84\x80z", 8));
        say("  "), unit(w[0]), put(' '), unit(w[1]), put(' '), unit(w[2]), put(' '), unit(w[3]), say("\n");
        ASK("strcoll", strcoll("a\x84", "a\xE4"));
        ASK("strcoll", strcoll("a", "B"));
    }
    setlocale(0, "C");
}

typedef struct {
    unsigned short *pctype;
    int mb_cur_max;
    unsigned codepage;
} LOCINFO;

static void made_locales(void) {
    F(void *, _create_locale, (int, const char *));
    F(void, _free_locale, (void *));
    F(const char *, setlocale, (int, const char *));
    F(int, _configthreadlocale, (int));
    F(WCHAR **, ___lc_locale_name_func, (void));
    F(int, _isalpha_l, (int, void *));
    if (!_create_locale)
        return;
    static const char *const from[] = {"C", "", "en-US", "en-us.utf-8", "en", "english", ".OCP", "en-US.1252", "x",
                                       "LC_CTYPE=en-US;LC_TIME=C", "LC_CTYPE=C", "LC_CTYPE=x"};
    for (int c = 0; c < 3; c += 2)
        for (size_t i = 0; i < sizeof from / sizeof *from; i++) {
            seed();
            void *l = _create_locale(c, from[i]);
            say(from[i]), put(' ');
            answer("_create_locale", OK(l));
            if (l) {
                const LOCINFO *info = *(void **)l;
                if (ucrt)
                    say("  mb_cur_max "), number(info->mb_cur_max), say(" page "), number(info->codepage), say("\n");
                if (_isalpha_l)
                    say("  E4 is a letter: "), number(_isalpha_l(0xE4, l) != 0), say("\n");
                if (_free_locale)
                    _free_locale(l);
            }
        }
    ASK("_create_locale(6)", OK(_create_locale(6, "C")));
    ASK("_create_locale(-1)", OK(_create_locale(-1, "C")));
    ASK("_create_locale(0, NULL)", OK(_create_locale(0, 0)));
    // The names Windows has for them.
    if (___lc_locale_name_func)
        for (size_t i = 0; i < sizeof from / sizeof *from; i++) {
            if (!setlocale(0, from[i]))
                continue;
            WCHAR **n = ___lc_locale_name_func();
            say(from[i]), say(" is");
            for (int c = 0; c < 6; c++) {
                put(' ');
                for (const WCHAR *w = n[c]; w && *w; w++)
                    put((char)*w);
                if (!n[c])
                    say("NULL");
            }
            say("\n");
            setlocale(0, "C");
        }
    // Long ones.
    static char far_too_long[4000];
    for (int n = 100; n < 4000; n += n) {
        int at = 0;
        for (const char *s = "LC_NOTHING="; *s; s++)
            far_too_long[at++] = *s;
        while (at < n)
            far_too_long[at++] = 'x';
        for (const char *s = ";LC_CTYPE=.1252"; *s; s++)
            far_too_long[at++] = *s;
        far_too_long[at] = 0;
        seed();
        const char *is = setlocale(0, far_too_long);
        say("a name of "), number(at), put(' '), say(is), put(' ');
        answer("setlocale", OK(is));
        setlocale(0, "C");
    }
    ASK("setlocale(6)", OK(setlocale(6, "C")));
    if (_configthreadlocale) {
        const char *is;
        _configthreadlocale(1);
        ASK("setlocale of the thread's", OK(is = setlocale(2, "en-US.UTF-8")));
        say("  "), say(is), say("\n");
        _configthreadlocale(2);
        say("  the program's "), say(setlocale(2, 0)), say("\n");
    }
}

// ---------------------------------------------------------------------- numbers

static void numbers(void) {
    F(char *, _itoa, (int, char *, int));
    F(char *, _ltoa, (long, char *, int));
    F(char *, _ultoa, (unsigned long, char *, int));
    F(char *, _i64toa, (long long, char *, int));
    F(char *, _ui64toa, (unsigned long long, char *, int));
    F(WCHAR *, _itow, (int, WCHAR *, int));
    F(WCHAR *, _ultow, (unsigned long, WCHAR *, int));
    F(int, _itoa_s, (int, char *, size_t, int));
    F(int, _ui64toa_s, (unsigned long long, char *, size_t, int));
    char b[80];
    WCHAR w[80];
    static const int radix[] = {37, 100, 1, 0, -1};
#define TEXT_OF(what, call) \
    do { \
        for (int i_ = 0; i_ < 80; i_++) \
            b[i_] = '#', w[i_] = '#'; \
        ASK(what, OK(call)); \
        say("  "); \
        for (int i_ = 0; i_ < 8; i_++) \
            unit((unsigned char)b[i_]), put(' '), unit(w[i_]), put(' '); \
        say("\n"); \
    } while (0)
    for (int i = 0; i < 2; i++) {
        say("radix "), number(radix[i]), say("\n");
        TEXT_OF("_itoa", _itoa(-1234, b, radix[i]));
        TEXT_OF("_ltoa", _ltoa(1234, b, radix[i]));
        TEXT_OF("_ultoa", _ultoa(1234, b, radix[i]));
        TEXT_OF("_i64toa", _i64toa(1234, b, radix[i]));
        TEXT_OF("_ui64toa", _ui64toa(1234, b, radix[i]));
        TEXT_OF("_itow", _itow(1234, w, radix[i]));
        TEXT_OF("_ultow", _ultow(1234, w, radix[i]));
    }
    if (_itoa_s)
        for (int i = 0; i < 5; i++) {
            say("radix "), number(radix[i]), say("\n");
            TEXT_OF("_itoa_s", !_itoa_s(1234, b, 80, radix[i]));
            TEXT_OF("_ui64toa_s", !_ui64toa_s(1234, b, 80, radix[i]));
        }
}

// ------------------------------------------------- texts that do not fit

static void bytes(const char *s, int n) {
    say("  ");
    for (int i = 0; i < n; i++)
        unit((unsigned char)s[i]), put(' ');
    say("\n");
}

static int scan(unsigned long long options, const char *in, size_t n, const char *format, ...) {
    F(int, __stdio_common_vsscanf, (unsigned long long, const char *, size_t, const char *, void *, __builtin_va_list));
    F(int, _snscanf_s, (const char *, size_t, const char *, void *, void *, void *));
    __builtin_va_list ap;
    __builtin_va_start(ap, format);
    int r;
    if (ucrt)
        r = __stdio_common_vsscanf(options, in, n, format, 0, ap);
    else {
        void *a = __builtin_va_arg(ap, void *), *b = __builtin_va_arg(ap, void *), *c = __builtin_va_arg(ap, void *);
        r = _snscanf_s(in, n, format, a, b, c);
    }
    __builtin_va_end(ap);
    return r;
}

static void no_room(void) {
    F(int, strcpy_s, (char *, size_t, const char *));
    F(int, strncpy_s, (char *, size_t, const char *, size_t));
    F(int, strcat_s, (char *, size_t, const char *));
    F(int, strncat_s, (char *, size_t, const char *, size_t));
    F(int, strerror_s, (char *, size_t, int));
    F(size_t, _mbstrlen, (const char *));
    F(const char *, setlocale, (int, const char *));
    F(int, _setmaxstdio, (int));
    F(int, _getmaxstdio, (void));
    char b[16];
#define WITH(what, start, call) \
    do { \
        for (int i_ = 0; i_ < 16; i_++) \
            b[i_] = '#'; \
        for (int i_ = 0; i_ < (int)sizeof start; i_++) \
            b[i_] = start[i_]; \
        ASK(what, call); \
        bytes(b, 10); \
    } while (0)
    static const char full[] = {'k', 'e', 'e', 'p', 'e', 'r'}, keep[] = "keep";
    WITH("strcat_s without an end", full, strcat_s(b, 4, "x"));
    WITH("strncat_s without an end", full, strncat_s(b, 4, "x", 1));
    WITH("strncat_s without an end, none", full, strncat_s(b, 4, "x", 0));
    WITH("strcat_s of NULL", keep, strcat_s(b, 10, 0));
    WITH("strcat_s in 0", keep, strcat_s(b, 0, "x"));
    WITH("strcat_s too small", keep, strcat_s(b, 6, "xyz"));
    WITH("strncat_s of NULL", keep, strncat_s(b, 10, 0, 1));
    WITH("strncat_s of NULL, none", keep, strncat_s(b, 10, 0, 0));
    WITH("strncat_s in 0", keep, strncat_s(b, 0, "x", 1));
    WITH("strncat_s in 0, none", keep, strncat_s(b, 0, "x", 0));
    WITH("strncat_s too small", keep, strncat_s(b, 6, "xyz", 3));
    WITH("strncat_s of what fits", keep, strncat_s(b, 6, "xyz", (size_t)-1));
    WITH("strncat_s nowhere, none", keep, strncat_s(0, 0, 0, 0));
    WITH("strcpy_s of NULL", keep, strcpy_s(b, 10, 0));
    WITH("strcpy_s in 0", keep, strcpy_s(b, 0, "x"));
    WITH("strcpy_s too small", keep, strcpy_s(b, 3, "xyz"));
    WITH("strncpy_s of NULL", keep, strncpy_s(b, 10, 0, 1));
    WITH("strncpy_s of NULL, none", keep, strncpy_s(b, 10, 0, 0));
    WITH("strncpy_s too small", keep, strncpy_s(b, 3, "xyz", 3));
    if (strerror_s) {
        WITH("strerror_s in 8", keep, strerror_s(b, 8, 2));
        WITH("strerror_s in 1", keep, strerror_s(b, 1, 2));
        WITH("strerror_s in 0", keep, strerror_s(b, 0, 2));
        ASK("strerror_s of NULL", strerror_s(0, 8, 2));
    }
    // Scans into too little.
    int number_read = 5;
    WITH("a scan of a word into 4", keep, scan(1, "toolong 7", (size_t)-1, "%s %d", b, (void *)4, &number_read));
    WITH("a scan of 3 characters into 2", keep, scan(1, "abcd", (size_t)-1, "%3c", b, (void *)2, 0));
    WITH("a scan of a set into 2", keep, scan(1, "abcd", (size_t)-1, "%[a-c]", b, (void *)2, 0));
    WITH("a scan of a word into 0", keep, scan(1, "abcd", (size_t)-1, "%s", b, (void *)0, 0));
    WITH("a scan of 1 character into 0", keep, scan(1, "abcd", (size_t)-1, "%c", b, (void *)0, 0));
    ASK("a scan of nothing", scan(0, "12", 0, "%d", &number_read, 0, 0));
    ASK("a scan of one unit", scan(0, "12", 1, "%d", &number_read, 0, 0));
    say("  it is "), number(number_read), say("\n");
    setlocale(0, ".UTF8");
    ASK("_mbstrlen in UTF-8", _mbstrlen("h\xc3\xa9\xe2\x82\xac"));
    ASK("_mbstrlen of a part", _mbstrlen("h\xc3"));
    setlocale(0, "C");
    ASK("_getmaxstdio", _getmaxstdio());
    static const int limits[] = {2, 3, 19, 20, 600, 2048, 2049, 8192, 8193, 0, -1, 512};
    for (int i = 0; i < 12; i++) {
        say("limit "), number(limits[i]), put(' ');
        ASK("_setmaxstdio", _setmaxstdio(limits[i]));
        ASK("  _getmaxstdio", _getmaxstdio());
    }
}

// ----------------------------------------------------------- a console program

static HANDLE standard_of(int fd) { return GetStdHandle((DWORD)(-10 - fd)); }

static void console_program(void) {
    F(void, _set_app_type, (int));
    F(void, __set_app_type, (int));
    F(int, _open, (const char *, int, int));
    F(int, _dup, (int));
    F(int, _dup2, (int, int));
    F(int, _close, (int));
    F(intptr_t, _get_osfhandle, (int));
    make(name, "abc", 3);
    for (int type = 1; type < 3; type++) {
        if (_set_app_type)
            _set_app_type(type);
        else
            __set_app_type(type);
        say("app type "), number(type), say("\n");
        for (int fd = 0; fd < 3; fd++) {
            HANDLE was = standard_of(fd);
            int kept = _dup(fd), file = _open(name, 0x8002, 0);
            ASK("_dup2", _dup2(file, fd));
            int changed = standard_of(fd) != was, its = standard_of(fd) == (HANDLE)_get_osfhandle(fd);
            ASK("_close", _close(fd));
            int none = standard_of(fd) == 0;
            int again = _open(name, 0x8002, 0);
            int its_again = standard_of(fd) == (HANDLE)_get_osfhandle(again);
            _close(again);
            _dup2(kept, fd);
            int back = standard_of(fd) == (HANDLE)_get_osfhandle(fd);
            _close(kept), _close(file);
            SetStdHandle((DWORD)(-10 - fd), was);
            say("  "), number(fd), say(" changed "), number(changed), say(" its "), number(its), say(" none "), number(none);
            say(" open gives "), number(again), say(" its "), number(its_again), say(" back "), number(back), say("\n");
        }
    }
}

// ------------------------------------------------------- the system's own state

__declspec(dllimport) int __stdcall SetEnvironmentVariableA(const char *, const char *);

static int handled;

static void __cdecl os_counting(const WCHAR *a, const WCHAR *b, const WCHAR *c, unsigned d, intptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    handled++;
}

static void os_seed(void) {
    F(int *, _o__errno, (void));
    F(int, _o__set_doserrno, (DWORD));
    *_o__errno() = 77;
    _o__set_doserrno(77);
    handled = 0;
}

static void os_answer(const char *what, long long v) {
    F(int *, _o__errno, (void));
    F(int, _o__get_doserrno, (DWORD *));
    int e = *_o__errno();
    DWORD d = 0;
    _o__get_doserrno(&d);
    say(what), say(" = "), number(v), say(" ("), number(e), put(' '), number(d), say(handled ? " handler)\n" : ")\n");
}

#define OS(what, call) \
    do { \
        seed(); \
        os_seed(); \
        long long v_ = (long long)(call); \
        os_answer(what, v_); \
        answer("  the program's", 0); \
    } while (0)

static void wide(const WCHAR *w) {
    if (!w)
        say("  NULL");
    else
        for (say("  "); *w; w++)
            unit(*w), put(' ');
    say("\n");
}

static void system_state(void) {
    F(void, _o__set_invalid_parameter_handler, (void *));
    F(int, _o__putenv, (const char *));
    F(int, _o__putenv_s, (const char *, const char *));
    F(int, _o__wputenv_s, (const WCHAR *, const WCHAR *));
    F(int, _putenv, (const char *));
    F(WCHAR *, _wgetenv, (const WCHAR *));
    F(char *, getenv, (const char *));
    F(WCHAR *, _o__wgetenv, (const WCHAR *));
    F(char *, _o_getenv, (const char *));
    F(int, _o__wgetenv_s, (size_t *, WCHAR *, size_t, const WCHAR *));
    F(int, _o_getenv_s, (size_t *, char *, size_t, const char *));
    F(int, _o__wdupenv_s, (WCHAR **, size_t *, const WCHAR *));
    F(int, _o__setmbcp, (int));
    F(unsigned char *, _o__mbsrchr, (const unsigned char *, unsigned));
    F(unsigned char *, _mbsrchr, (const unsigned char *, unsigned));
    F(unsigned char *, _o__mbsset, (unsigned char *, unsigned));
    F(unsigned char *, _mbsset, (unsigned char *, unsigned));
    F(int, _setmbcp, (int));
    F(int, _o___stdio_common_vfwprintf, (unsigned long long, void *, const WCHAR *, void *, __builtin_va_list));
    F(int, _o___stdio_common_vsscanf, (unsigned long long, const char *, size_t, const char *, void *, __builtin_va_list));
    F(int, __stdio_common_vsscanf, (unsigned long long, const char *, size_t, const char *, void *, __builtin_va_list));
    F(int, _o___stdio_common_vsprintf, (unsigned long long, char *, size_t, const char *, void *, __builtin_va_list));
    F(void *, _o_fopen, (const char *, const char *));
    F(int, _o_fclose, (void *));
    F(int, _o_wctob, (WCHAR));
    F(int, wctob, (WCHAR));
    F(int, _o_wctomb_s, (int *, char *, size_t, WCHAR));
    F(int, _o__wctomb_s_l, (int *, char *, size_t, WCHAR, void *));
    F(int, wctomb_s, (int *, char *, size_t, WCHAR));
    F(int, _o__strerror_s, (char *, size_t, const char *));
    F(int, _strerror_s, (char *, size_t, const char *));
    F(int, _o_strerror_s, (char *, size_t, int));
    F(char *, _o__getdcwd, (int, char *, int));
    F(char *, _o__ultoa, (unsigned long, char *, int));
    F(WCHAR *, _o__ultow, (unsigned long, WCHAR *, int));
    _o__set_invalid_parameter_handler(os_counting);
    static const WCHAR one[] = {'M', '1', '1', '_', 'O', 'N', 'E', 0}, two[] = {'M', '1', '1', '_', 'T', 'W', 'O', 0};
    static const WCHAR three[] = {'M', '1', '1', '_', '3', 0}, value[] = {'v', 'a', 'l', 0};
    WCHAR w[16];
    size_t n = 99;
    WCHAR *made = 0;
    // Before the system's wide environment was ever used, and after each way to set one.
    const WCHAR *r;
    OS("_o__putenv", _o__putenv("M11_ONE=1"));
    OS("_o__wgetenv of it", OK(r = _o__wgetenv(one)));
    wide(r);
    OS("_o_getenv of it", OK(_o_getenv("M11_ONE")));
    OS("_wgetenv of it", OK(_wgetenv(one)));
    OS("getenv of it", OK(getenv("M11_ONE")));
    OS("_o__wputenv_s", _o__wputenv_s(two, value));
    OS("_o__wgetenv of it", OK(r = _o__wgetenv(two)));
    wide(r);
    OS("_o_getenv of it", OK(_o_getenv("M11_TWO")));
    SetEnvironmentVariableA("M11_3", "x");
    OS("_o__wgetenv of the process's", OK(_o__wgetenv(three)));
    OS("_o_getenv of the process's", OK(_o_getenv("M11_3")));
    OS("_putenv", _putenv("M11_3=y"));
    OS("_o__wgetenv of the program's", OK(_o__wgetenv(three)));
    OS("_o_getenv of the program's", OK(_o_getenv("M11_3")));
    for (int size = 0; size < 5; size += 2) {
        for (int i = 0; i < 16; i++)
            w[i] = '#';
        n = 99;
        OS("_o__wgetenv_s", _o__wgetenv_s(&n, size ? w : 0, size, two));
        say("  size "), number(size), say(" n "), number((long long)n), say("\n");
        w[4] = 0;
        wide(w);
    }
    n = 99;
    OS("_o__wgetenv_s of the first", _o__wgetenv_s(&n, w, 16, one));
    say("  n "), number((long long)n), say("\n");
    char c[16];
    n = 99;
    OS("_o_getenv_s of it", _o_getenv_s(&n, c, 16, "M11_TWO"));
    say("  n "), number((long long)n), say("\n");
    OS("_o__wdupenv_s of it", _o__wdupenv_s(&made, &n, two));
    wide(made);
    OS("_o__putenv_s to remove", _o__putenv_s("M11_TWO", ""));
    OS("_o__wgetenv of it", OK(_o__wgetenv(two)));
    // Code page 932.
    static const unsigned char text932[] = {'a', 0x81, 0x5C, 'b', 0x81, 0x5C, '\\', 0};
    OS("_o__setmbcp", _o__setmbcp(932));
    ASK("_setmbcp", _setmbcp(932));
    const unsigned char *found;
    OS("_o__mbsrchr of 815C", OK(found = _o__mbsrchr(text932, 0x815C)));
    say("  at "), number(found ? found - text932 : -1), say("\n");
    OS("_mbsrchr of 815C", OK(found = _mbsrchr(text932, 0x815C)));
    say("  at "), number(found ? found - text932 : -1), say("\n");
    OS("_o__mbsrchr of 5C", OK(found = _o__mbsrchr(text932, 0x5C)));
    say("  at "), number(found ? found - text932 : -1), say("\n");
    for (int k = 0; k < 4; k++) {
        static const unsigned with[] = {0x81, 0x815C, 0x8100, 0x100};
        unsigned char b[8];
        for (int twin = 0; twin < 2; twin++) {
            for (int i = 0; i < 8; i++)
                b[i] = text932[i];
            say("with "), unit(with[k]), put(' ');
            if (twin)
                OS("_o__mbsset", OK(_o__mbsset(b, with[k])));
            else
                OS("_mbsset", OK(_mbsset(b, with[k])));
            bytes((char *)b, 8);
        }
    }
    _o__setmbcp(0), _setmbcp(0);
    // Characters that "C" has not.
    struct {
        void *a, *b;
    } args = {(void *)0x20AC, 0};
    static const WCHAR lc[] = {'<', '%', 'l', 'c', '>', 0};
    void *f = _o_fopen(name, "w");
    OS("_o_ vfwprintf %lc of 20AC", _o___stdio_common_vfwprintf(0, f, lc, 0, (void *)&args));
    OS("_o_fclose", _o_fclose(f));
    holds("the file", name);
    char out[16] = "########";
    OS("_o_ vsprintf %lc of 20AC", _o___stdio_common_vsprintf(1, out, 16, "<%lc>", 0, (void *)&args));
    bytes(out, 8);
    WCHAR in = 0xEEEE;
    args.a = &in;
    OS("_o_ vsscanf %lc of 80", _o___stdio_common_vsscanf(0, "\x80z", 2, "%lc", 0, (void *)&args));
    say("  "), unit(in), say("\n");
    in = 0xEEEE;
    ASK("vsscanf %lc of 80", __stdio_common_vsscanf(0, "\x80z", 2, "%lc", 0, (void *)&args));
    say("  "), unit(in), say("\n");
    OS("_o_wctob of 20AC", _o_wctob(0x20AC));
    ASK("wctob of 20AC", wctob(0x20AC));
    OS("_o_wctob of E4", _o_wctob(0xE4));
    ASK("wctob of E4", wctob(0xE4));
    for (int size = 0; size < 2; size++) {
        int got = 99;
        char b[4] = "###";
        OS("_o_wctomb_s", _o_wctomb_s(&got, b, size, 'a'));
        say("  size "), number(size), say(" gives "), number(got), bytes(b, 2);
        got = 99, b[0] = '#';
        OS("_o__wctomb_s_l", _o__wctomb_s_l(&got, b, size, 'a', 0));
        say("  gives "), number(got), bytes(b, 2);
        got = 99, b[0] = '#';
        OS("_o_wctomb_s of 20AC", _o_wctomb_s(&got, b, size, 0x20AC));
        say("  gives "), number(got), bytes(b, 2);
        got = 99, b[0] = '#';
        ASK("wctomb_s", wctomb_s(&got, b, size, 'a'));
        say("  gives "), number(got), bytes(b, 2);
    }
    static const size_t sizes[] = {0, 1, 5, 94, 95, 200};
    for (int i = 0; i < 6; i++) {
        char b[200];
        for (int k = 0; k < 200; k++)
            b[k] = '#';
        say("size "), number((long long)sizes[i]), say("\n");
        OS("_o__strerror_s", _o__strerror_s(b, sizes[i], "said"));
        say("  "), show(b, 40), say("\n");
        b[0] = '#';
        ASK("_strerror_s", _strerror_s(b, sizes[i], 0));
        say("  "), show(b, 40), say("\n");
        b[0] = '#';
        OS("_o_strerror_s", _o_strerror_s(b, sizes[i], 2));
        say("  "), show(b, 40), say("\n");
    }
    char dir[300];
    OS("_o__getdcwd of drive 27", OK(_o__getdcwd(27, dir, 300)));
    say("  its handler ran "), number(handled), say(" times\n");
    char t[80];
    WCHAR tw[80];
    OS("_o__ultoa radix 37", OK(_o__ultoa(1234, t, 37)));
    OS("_o__ultow radix 37", OK(_o__ultow(1234, tw, 37)));
}

/// A part in a thread of its own, which a fault ends.
static DWORD __stdcall part(void *run) {
    ((void (*)(void))run)();
    return 0;
}

static void apart(void (*run)(void), int which) {
    static const char *const dlls[] = {"msvcrt.dll", "ucrtbase.dll"};
    ucrt = which;
    dll = dlls[which];
    module = LoadLibraryA(dll);
    F(void, _set_invalid_parameter_handler, (void *));
    if (_set_invalid_parameter_handler)
        _set_invalid_parameter_handler(counting);
    WaitForSingleObject(CreateThread(0, 0, part, (void *)run, 0, 0), 30000);
    flush();
}

typedef void (*PART)(void);

/// Runs each part for ucrtbase.dll, then for msvcrt.dll (unless it is `alone`), in a
/// process of its own, as a fast fail ends it: this program with the part's
/// letter, and `u` or `m`, at the end of its command line.
static void in_children(const PART *run, int count, int alone) {
    const char *line = GetCommandLineA();
    int n = 0;
    while (line[n])
        n++;
    if (n > 3 && line[n - 3] == '-') {
        AddVectoredExceptionHandler(1, on_fault);
        apart(run[line[n - 2] - 'a'], line[n - 1] == 'u');
        DeleteFileA(name);
        ExitProcess(0);
    }
    for (int i = 0; i < 2 * count; i++) {
        if (i % 2 && i / 2 == alone)
            continue;
        char self[512], child[600];
        int k = 0;
        GetModuleFileNameA(0, self, sizeof self);
        child[k++] = '"';
        for (int c = 0; self[c]; c++)
            child[k++] = self[c];
        child[k++] = '"', child[k++] = ' ', child[k++] = '-';
        child[k++] = (char)('a' + i / 2), child[k++] = i % 2 ? 'm' : 'u', child[k] = 0;
        STARTUPINFOA si = {0};
        PROCESS_INFORMATION pi = {0};
        si.cb = sizeof si;
        DWORD code = 1000;
        if (CreateProcessA(self, child, 0, 0, 1, 0, 0, 0, &si, &pi)) {
            WaitForSingleObject(pi.process, 60000);
            GetExitCodeProcess(pi.process, &code);
        }
        say("part "), number(i / 2), say(i % 2 ? " of msvcrt ends with " : " of ucrtbase ends with ");
        number(code), say("\n");
    }
    DeleteFileA(name);
    say("done\n");
    ExitProcess(0);
}

void third_round(void) {
    static const PART parts[] = {more_streams, more_times,      characters,  made_locales,
                                 numbers,      no_room,         console_program, system_state};
    in_children(parts, 8, 7);
}

#ifndef FOURTH_ROUND
void entry(void) { third_round(); }
#endif
