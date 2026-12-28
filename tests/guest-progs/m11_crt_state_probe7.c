// level: kernel32-only
// cflags: -fno-builtin
//
// The seventh round of m11_crt_state_probe (D1463): what ucrtbase.dll and msvcrt.dll do
// - with printf formats that end early or hold what no conversion knows, in the plain
//   functions, the _s ones and a stream;
// - with %s, %S, %c and %C in both kinds of printf and scanf, by the options word;
// - with scanf's %c that asks for more than there is, with conversions that store nothing,
//   with every size before a set or a string, and with formats that are none;
// - with a wide printf that a byte ends, in a buffer of every size, and with a count
//   below the size;
// - with the text before the character that ends mbstowcs, wcstombs and their like;
// - with the width and precision of %hs again (round six ended there), a call at a time;
// - with years before 1970 and far past the last that a month brings back.
// It only observes. Its files are its own, in the current directory, and are gone
// after it.
#define SEVENTH_ROUND
#include "m11_crt_state_probe6.c"

typedef struct {
    void *a, *b, *c, *d;
} FOUR;

static int widen(WCHAR *to, const char *from) {
    int n = 0;
    do
        to[n] = (WCHAR)(unsigned char)from[n];
    while (from[n++]);
    return n;
}

static int narrow_text(int secure, unsigned long long options, char *out, size_t size, size_t count, const char *format, void *va) {
    F(int, __stdio_common_vsprintf, (unsigned long long, char *, size_t, const char *, void *, VA));
    F(int, __stdio_common_vsprintf_s, (unsigned long long, char *, size_t, const char *, void *, VA));
    F(int, __stdio_common_vsnprintf_s, (unsigned long long, char *, size_t, size_t, const char *, void *, VA));
    F(int, _vsnprintf, (char *, size_t, const char *, VA));
    F(int, _vsnprintf_s, (char *, size_t, size_t, const char *, VA));
    if (secure == 2)
        return ucrt ? __stdio_common_vsnprintf_s(options, out, size, count, format, 0, va) : _vsnprintf_s(out, size, count, format, va);
    if (secure)
        return ucrt ? __stdio_common_vsprintf_s(options, out, size, format, 0, va) : _vsnprintf_s(out, size, size, format, va);
    return ucrt ? __stdio_common_vsprintf(options, out, size, format, 0, va) : _vsnprintf(out, size, format, va);
}

static int wide_text(int secure, unsigned long long options, WCHAR *out, size_t size, size_t count, const WCHAR *format, void *va) {
    F(int, __stdio_common_vswprintf, (unsigned long long, WCHAR *, size_t, const WCHAR *, void *, VA));
    F(int, __stdio_common_vswprintf_s, (unsigned long long, WCHAR *, size_t, const WCHAR *, void *, VA));
    F(int, __stdio_common_vsnwprintf_s, (unsigned long long, WCHAR *, size_t, size_t, const WCHAR *, void *, VA));
    F(int, _vsnwprintf, (WCHAR *, size_t, const WCHAR *, VA));
    F(int, _vsnwprintf_s, (WCHAR *, size_t, size_t, const WCHAR *, VA));
    if (secure == 2)
        return ucrt ? __stdio_common_vsnwprintf_s(options, out, size, count, format, 0, va) : _vsnwprintf_s(out, size, count, format, va);
    if (secure)
        return ucrt ? __stdio_common_vswprintf_s(options, out, size, format, 0, va) : _vsnwprintf_s(out, size, size, format, va);
    return ucrt ? __stdio_common_vswprintf(options, out, size, format, 0, va) : _vsnwprintf(out, size, format, va);
}

// --------------------------------------------------------------------- formats

// Those of the second list have a string for their argument.
static const char *const malformed[] = {
    "a%",      "a%5",    "a%-",     "a%.",    "a%.3",     "a%h",      "a%l",     "a%I",     "a%I6",   "a%I64",   "a%I3",     "a%w",
    "a%yb",    "a%5yb",  "a%-5yb",  "a%.3yb", "a%hyb",    "a%lyb",    "a%I64yb", "a%5-db",  "a%.3.4db", "a%5 db", "a%5#xb",   "a%5$db",
    "a%1$db",  "a%*yb",  "a%\xe9" "b", "a%5\xe9" "b", "a%wdb", "a%Tdb", "a%Lcb", "a%5%b", "a%-%b", "a%.3%b", "a%h%b", "a%# b",
    "a% yb",   "a%Fb",   "a%Nb",    "a%Ndb",  "a%Fdb",    "a%hlhldb", "a%lhdb",  "a%llldb", "a%hhhdb", "a%hldb", "a%jdb",    "a%zdb",
    "a%tdb",   "a%kb",   "a%rb",    "a%bb",   "a%Bb",     "a%Db",     "a%Ub",    "a%Ob",    "a%{b",   "a%'db",   "a%5*db",   "a%.*db",
    "a%.-3db", "a%.5-db", "a%0-5db", "a%lIdb", "a%Ildb",  "a%I32hdb", "a%hI64db", "a%qdb",  "a%Lxb",  "a%wxb",   "a%hhcb",   "a%jcb"};
static const char *const of_strings[] = {"a%hhsb", "a%zsb", "a%jsb", "a%tsb", "a%Isb", "a%5-sb", "a%.2.3sb", "a%Tsb", "a%hTsb", "a%.-1sb", "a%.sb", "a%#sb", "a%0sb"};

static void one_format(const char *format, void *arg, int how) {
    FOUR args = {arg, (void *)65, (void *)66, (void *)67};
    say(format[2] == '\xe9' || format[3] == '\xe9' ? "a%*b" : format), say("\n");
    if (how == 0)
        for (int secure = 0; secure < 3; secure++) {
            char out[24];
            for (int i = 0; i < 24; i++)
                out[i] = '#';
            ASK(secure == 2 ? "  _TRUNCATE" : secure ? "  _s" : "  plain", narrow_text(secure, 0, out, 24, (size_t)-1, format, &args));
            bytes(out, 12);
        }
    else if (how == 1) {
        F(void *, fopen, (const char *, const char *));
        F(int, fclose, (void *));
        F(int, ferror, (void *));
        void *f = fopen(name, "w");
        ASK("  stream", to_stream(0, f, 0, format, &args));
        say("  error "), number(ferror(f) != 0), say("\n");
        fclose(f);
        holds("  the file", name);
    } else {
        WCHAR out[24], w[16];
        widen(w, format);
        for (int secure = 0; secure < 2; secure++) {
            for (int i = 0; i < 24; i++)
                out[i] = '#';
            ASK(secure ? "  wide _s" : "  wide", wide_text(secure, 0, out, 24, 0, w, &args));
            out[12] = 0;
            wide(out);
        }
    }
}

static void all_formats(int how) {
    for (int i = 0; i < (int)(sizeof malformed / sizeof *malformed); i++)
        one_format(malformed[i], (void *)5, how);
    for (int i = 0; i < (int)(sizeof of_strings / sizeof *of_strings); i++)
        one_format(of_strings[i], how == 2 ? (void *)L"xyz" : (void *)"xyz", how);
}
static void narrow_formats_(void) { all_formats(0); }
static void stream_formats(void) { all_formats(1); }
static void wide_formats_7(void) { all_formats(2); }

// ------------------------------------------------------------- strings by options

static void letters(void) {
    // Every string can be read as either kind: 'a' 0 'b' 0 0 0.
    static const WCHAR text[] = {'a', 'b', 0, 0};
    static const char *const forms[] = {"<%s>", "<%S>", "<%c>", "<%C>", "<%hS>", "<%lS>", "<%hC>", "<%wS>"};
    for (int k = 0; k < 8; k++)
        for (unsigned long long options = 0; options < 5; options += 4) {
            FOUR args = {k == 2 || k == 3 || k == 6 ? (void *)'a' : (void *)text, 0, 0, 0};
            char b[16];
            WCHAR w[16], f[8];
            say(forms[k]), say(" with "), number((long long)options), say("\n");
            for (int i = 0; i < 16; i++)
                b[i] = '#', w[i] = '#';
            ASK("  narrow", narrow_text(0, options, b, 16, 0, forms[k], &args));
            bytes(b, 10);
            widen(f, forms[k]);
            ASK("  wide", wide_text(0, options, w, 16, 0, f, &args));
            w[10] = 0;
            wide(w);
        }
}

// ----------------------------------------------------------------------- scanf

static void too_little(void) {
    static const char *const forms[] = {"%1c%n", "%2c%n", "%3c%n", "%5c%n", "%*3c%n", "%*5c%n", "%3lc%n", "%5lc%n", "%*5lc%n", "%3hc%n", "%5hc%n", "%3C%n", "%5C%n"};
    static const char *const texts[] = {"abc", "ab", " a", ""};
    in_locale(1);
    for (int t = 0; t < 4; t++)
        for (int k = 0; k < 13; k++) {
            char b[16];
            WCHAR f[12], w[8];
            int n = -9;
            for (int i = 0; i < 16; i++)
                b[i] = '#';
            say("\""), say(texts[t]), say("\" by "), say(forms[k]), say("\n");
            int none = forms[k][1] == '*';
            ASK("  sscanf", scan_narrow(0, texts[t], forms[k], none ? (void *)&n : b, &n));
            bytes(b, 12), say("  takes "), number(n), say("\n");
            n = -9;
            for (int i = 0; i < 16; i++)
                b[i] = '#';
            widen(f, forms[k]), widen(w, texts[t]);
            ASK("  swscanf", scan_wide(0, w, f, none ? (void *)&n : b, &n));
            bytes(b, 12), say("  takes "), number(n), say("\n");
        }
}

static void nothing_stored(void) {
    static const char *const texts[] = {"\xc3\xa9\xe2\x82\xac z1", "\x82\x85 z1", "\xff\xc3z1", "a\x85z1"};
    static const char *const forms[] = {"%*ls%n", "%*2ls%n", "%*l[^z]%n", "%*3lc%n", "%*l[^1]%n", "%*2l[^z]%n"};
    for (int l = 2; l > 0; l--) {
        in_locale(l);
        for (int t = 0; t < 4; t++)
            for (int k = 0; k < 6; k++) {
                int n = -9;
                say("with"), bytes(texts[t], length_of(texts[t])), say("  "), say(forms[k]), say("\n");
                ASK("  sscanf", scan_narrow(0, texts[t], forms[k], &n, 0));
                say("  takes "), number(n), say("\n");
            }
    }
}

static void sizes_before(void) {
    static const char *const forms[] = {"%j[a-z]", "%z[a-z]", "%t[a-z]", "%I64[a-z]", "%I32[a-z]", "%I[a-z]", "%L[a-z]", "%hh[a-z]", "%ll[a-z]", "%l[a-z]", "%w[a-z]",
                                        "%js",     "%zs",     "%ts",     "%I64s",     "%I32s",     "%Is",     "%Ls",     "%hhs",     "%lls",     "%ls",     "%ws",
                                        "%jc",     "%zc",     "%I64c",   "%Ic",       "%Lc",       "%hhc",    "%llc",    "%lc",      "%S",       "%C",      "%hS",
                                        "%lS",     "%y",      "%",       "%5",        "%h",        "%hy",     "a%yb",    "%5yb",     "%hf",      "%hhf",    "%wd",
                                        "%hs",     "%hp",     "%lp",     "%Td",       "%Ts",       "%b",      "%Z",      "%[",       "%[]",      "%[^",     "%[a"};
    static const char *const texts[] = {"abcd", "0x12", "y5b1", "ayb"};
    for (unsigned long long options = 0; options < 3; options += 2)
        for (int k = 0; k < (int)(sizeof forms / sizeof *forms); k++)
            for (int t = 0; t < (k < 34 ? 1 : 4); t++) {
                char b[16];
                WCHAR w[8], f[14];
                for (int i = 0; i < 16; i++)
                    b[i] = '#';
                say("\""), say(texts[t]), say("\" by "), say(forms[k]), say(" and "), number((long long)options), say("\n");
                ASK("  sscanf", scan_narrow(options, texts[t], forms[k], b, b + 12));
                bytes(b, 12);
                for (int i = 0; i < 16; i++)
                    b[i] = '#';
                widen(w, texts[t]), widen(f, forms[k]);
                ASK("  swscanf", scan_wide(options, w, f, b, b + 12));
                bytes(b, 12);
            }
}

// ---------------------------------------------------------------- short buffers

static void wide_ends(void) {
    in_locale(2);
    for (int secure = 0; secure < 3; secure++)
        for (unsigned long long options = 0; options < (ucrt && !secure ? 3 : 1); options++)
            for (size_t size = 1; size < 25; size = size == 6 ? 24 : size + 1)
                for (int count = 2; count < (secure == 2 ? 8 : 3); count++) {
                    FOUR args = {"ab\x80" "c", 0, 0, 0};
                    WCHAR out[24];
                    for (int i = 0; i < 24; i++)
                        out[i] = '#';
                    say("size "), number((long long)size), say(" options "), number((long long)options), say(" count ");
                    number(count), say(secure ? " _s\n" : "\n");
                    ASK("  wide", wide_text(secure, options, out, size, count == 7 ? (size_t)-1 : (size_t)count, L"<%hs>", &args));
                    say(" ");
                    for (int i = 0; i < 8; i++)
                        unit(out[i]), put(' ');
                    say("last "), unit(out[size - 1]), say("\n");
                }
}

static void counted(void) {
    static const WCHAR text[] = {'a', 'b', 0x20AC, 'c', 0};
    in_locale(0);
    for (int bad = 0; bad < 3; bad++)
        for (size_t size = 1; size < 9; size++)
            for (int count = 1; count < 8; count++) {
                FOUR args = {(void *)text, 0, 0, 0};
                char out[16];
                for (int i = 0; i < 16; i++)
                    out[i] = '#';
                say(bad == 1 ? "ab%yc" : bad ? "abcd" : "<%ls>"), say(" size "), number((long long)size), say(" count "), number(count), say("\n");
                ASK("  _vsnprintf_s", narrow_text(2, 0, out, size, count == 7 ? (size_t)-1 : (size_t)count, bad == 1 ? "ab%yc" : bad ? "abcd" : "<%ls>", &args));
                bytes(out, 10);
            }
}

// ------------------------------------------------------------- the text before

static void before_the_bad(void) {
    F(size_t, mbstowcs, (WCHAR *, const char *, size_t));
    F(size_t, wcstombs, (char *, const WCHAR *, size_t));
    F(int, mbstowcs_s, (size_t *, WCHAR *, size_t, const char *, size_t));
    F(int, wcstombs_s, (size_t *, char *, size_t, const WCHAR *, size_t));
    F(size_t, mbsrtowcs, (WCHAR *, const char **, size_t, void *));
    F(size_t, wcsrtombs, (char *, const WCHAR **, size_t, void *));
    static const char *const narrow[] = {"ab\x80" "c", "ab\xe2\x82", "ab\xe2\x82\xac" "c", "\x81" "ab"};
    static const WCHAR wides[][5] = {{'a', 'b', 0x0436, 'c'}, {'a', 'b', 0xD83D, 'c'}, {'a', 0xD83D, 0xDE00, 'c'}, {0x0436, 'a'}};
    for (int l = 0; l < 3; l++) {
        in_locale(l);
        for (int t = 0; t < 4; t++)
            for (int n = 1; n < 9; n += n == 4 ? 4 : 1) {
                WCHAR w[10];
                char b[12];
                size_t got = 99;
                say("text "), number(t), say(" count "), number(n), say("\n");
                for (int i = 0; i < 12; i++)
                    b[i] = '#', w[i < 10 ? i : 0] = '#';
                ASK("  mbstowcs", mbstowcs(w, narrow[t], (size_t)n));
                w[8] = 0, wide(w);
                ASK("  wcstombs", wcstombs(b, wides[t], (size_t)n));
                bytes(b, 9);
                for (int i = 0; i < 12; i++)
                    b[i] = '#', w[i < 10 ? i : 0] = '#';
                if (mbstowcs_s) {
                    ASK("  mbstowcs_s", mbstowcs_s(&got, w, (size_t)n, narrow[t], (size_t)-1));
                    say("  gives "), number((long long)got), say(" ");
                    for (int i = 0; i < 6; i++)
                        put(' '), unit(w[i]);
                    say("\n");
                }
                got = 99;
                if (wcstombs_s) {
                    ASK("  wcstombs_s", wcstombs_s(&got, b, (size_t)n, wides[t], (size_t)-1));
                    say("  gives "), number((long long)got), bytes(b, 9);
                }
                for (int i = 0; i < 12; i++)
                    b[i] = '#', w[i < 10 ? i : 0] = '#';
                if (mbsrtowcs) {
                    unsigned state[2] = {0};
                    const char *from = narrow[t];
                    ASK("  mbsrtowcs", mbsrtowcs(w, &from, (size_t)n, state));
                    say("  at "), number(from ? from - narrow[t] : -1), w[8] = 0, wide(w);
                }
                if (wcsrtombs) {
                    unsigned state[2] = {0};
                    const WCHAR *from = wides[t];
                    ASK("  wcsrtombs", wcsrtombs(b, &from, (size_t)n, state));
                    say("  at "), number(from ? from - wides[t] : -1), bytes(b, 9);
                }
            }
    }
}

// ---------------------------------------------------------------------- widths

static void widths_of(int locale, int from, int to) {
    static const char *const narrow[] = {"\xc3\xa9x\xc3\xa9", "x\xc3", "x\x80y", "\xe2\x82\xacx", "\xf0\x9f\x98\x80x", "\xe9x"};
    static const char *const forms[] = {"<%hs>", "<%5hs>", "<%-5hs>", "<%5hc>", "<%.4hs>", "<%.3hs>", "<%.2hs>", "<%5.2hs>", "<%.1hs>"};
    if (!in_locale(locale))
        return;
    for (int t = from; t < to; t++)
        for (int k = 0; k < 9; k++) {
            WCHAR f[12], out[16];
            FOUR args = {k == 3 ? (void *)(size_t)(unsigned char)narrow[t][0] : (void *)narrow[t], 0, 0, 0};
            widen(f, forms[k]);
            for (int i = 0; i < 16; i++)
                out[i] = '#';
            say("text "), number(t), say(" by "), say(forms[k]), say("\n");
            ASK("  wide", wide_text(0, 0, out, 16, 0, f, &args));
            out[13] = 0;
            wide(out);
        }
}
static void widths_in_1252(void) { widths_of(1, 0, 6); }
static void widths_1(void) { widths_of(2, 1, 2); }
static void widths_2(void) { widths_of(2, 2, 3); }
static void widths_3(void) { widths_of(2, 3, 4); }
static void widths_4(void) { widths_of(2, 4, 5); }
static void widths_5(void) { widths_of(2, 5, 6); }

// ----------------------------------------------------------------------- years

static void first_years(void) {
    F(long long, _mkgmtime64, (TM *));
    F(long long, _mktime64, (TM *));
    F(int, _mktime32, (TM *));
    static const int years[] = {-1, 0, 60, 66, 67, 68, 69, 70, 1099, 1100, 1101, 1102, 1103, 1110, 2147483647};
    static const int months[] = {-2147483647, -100, -26, -14, 0, 11, 14, 26, 38, 100, 2147483647};
    for (int i = 0; i < 15; i++)
        for (int m = 0; m < 11; m++) {
            const TM given = {0, 0, 0, 2, months[m], years[i]};
            TM t = given;
            say("from"), a_time(&t);
            ASK("_mktime64", _mktime64(&t));
            a_time(&t);
            if (_mkgmtime64) {
                t = given;
                ASK("_mkgmtime64", _mkgmtime64(&t));
                a_time(&t);
            }
            if (_mktime32) {
                t = given;
                ASK("_mktime32", _mktime32(&t));
                a_time(&t);
            }
        }
}

void seventh_round(void) {
    static const PART parts[] = {narrow_formats_, stream_formats, wide_formats_7, letters,  too_little, nothing_stored, sizes_before, wide_ends, counted,
                                 before_the_bad,  widths_in_1252, widths_1,       widths_2, widths_3,   widths_4,       widths_5,     first_years};
    in_children(parts, 17, 17);
}

#ifndef EIGHTH_ROUND
void entry(void) { seventh_round(); }
#endif
