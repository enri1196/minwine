// level: kernel32-only
// cflags: -fno-builtin -Wno-unused-function
//
// The fifteenth round of m11_crt_state_probe (D1463): the value, not only the truth, of the
// functions that tell what a character is, for each byte and for the wide ones up to
// U+024F, by locale and code page. It judges nothing and prints no address.
#define FIFTEENTH_ROUND
#include "m11_crt_state_probe14.c"

static const char *const byte_classes[] = {
    "isalnum",      "isalpha",      "iscntrl",      "isdigit",      "isgraph",     "islower",     "isprint",     "ispunct",
    "isspace",      "isupper",      "isxdigit",     "isblank",      "_ismbbalnum", "_ismbbalpha", "_ismbbblank", "_ismbbgraph",
    "_ismbbkalnum", "_ismbbkana",   "_ismbbkprint", "_ismbbkpunct", "_ismbblead",  "_ismbbprint", "_ismbbpunct", "_ismbbtrail",
    "_ismbcalnum",  "_ismbcalpha",  "_ismbcblank",  "_ismbcdigit",  "_ismbcgraph", "_ismbclegal", "_ismbclower", "_ismbcprint",
    "_ismbcpunct",  "_ismbcspace",  "_ismbcupper",  "isleadbyte",   "_ismbchira",  "_ismbckata",  "_ismbcsymbol"};
static const char *const wide_classes[] = {"iswalnum", "iswalpha", "iswcntrl", "iswdigit", "iswgraph",  "iswlower", "iswprint",
                                       "iswpunct", "iswspace", "iswupper", "iswxdigit", "iswblank", "iswascii", "__iswcsym", "__iswcsymf"};

// The values of `f` from `from` on, in runs.
static void values(const char *what, unsigned from, unsigned to) {
    Class f = (Class)GetProcAddress(module, what);
    say(what), put(':');
    if (!f) {
        say(" none\n");
        return;
    }
    int now = f((int)from);
    unsigned start = from;
    for (unsigned c = from + 1; c <= to; c++) {
        int v = c < to ? f((int)c) : ~now;
        if (v != now) {
            if (now)
                put(' '), unit(start), put('-'), unit(c - 1), put('='), number(now);
            now = v, start = c;
        }
    }
    say("\n");
}

static void all_values(const char *when) {
    say(when), say("\n");
    for (int i = 0; i < 39; i++)
        values(byte_classes[i], 0, 0x100);
}

static void classes_of_bytes(void) {
    F(char *, setlocale, (int, const char *));
    F(int, _setmbcp, (int));
    all_values("at first");
    _setmbcp(0);
    all_values("page 0");
    _setmbcp(932);
    all_values("page 932");
    for (int i = 24; i < 39; i++)
        if (i != 35)
            values(byte_classes[i], 0x8100, 0x8500);
    setlocale(0, "en-US");
    all_values("page 932 in English");
    _setmbcp(-3);
    all_values("in English");
    setlocale(0, ".UTF8");
    all_values("in UTF-8");
}

static void classes_of_wides(void) {
    F(char *, setlocale, (int, const char *));
    for (int k = 0; k < 2; k++) {
        say(k ? "in English\n" : "in C\n");
        for (int i = 0; i < 15; i++)
            values(wide_classes[i], 0, 0x250);
        setlocale(0, "en-US");
    }
}

void entry(void) {
    be_the_child();
    static const PART parts[] = {classes_of_bytes, classes_of_wides};
    in_children(parts, 2, 12);
}
