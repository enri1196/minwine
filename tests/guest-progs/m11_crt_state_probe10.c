// level: kernel32-only
// cflags: -fno-builtin
//
// The tenth round of m11_crt_state_probe (D1463): which UTF-16 units each class of
// ucrtbase and msvcrt has, `mbsrtowcs` of a character outside the first plane,
// `_searchenv_s` without room, `_setmbcp`'s special pages, the programs that `_spawnlpe`
// and its kin start with a small environment, and `__unDName` of what is no name. It
// judges nothing and prints no address.
#define TENTH_ROUND
#include "m11_crt_state_probe9.c"

__declspec(dllimport) DWORD __stdcall GetEnvironmentVariableA(const char *, char *, DWORD);
__declspec(dllimport) DWORD __stdcall GetTempPathA(DWORD, char *);

typedef int(__cdecl *Class)(int);

/// The units below 0x300 that a class has, then a sum for each 4096 of all of them.
static void units_of(const char *what, Class f, int narrow) {
    say(what), say(":");
    int from = -1, end = narrow ? 256 : 0x300;
    for (int c = 0; c <= end; c++) {
        int in = c < end && f(c) != 0;
        if (in && from < 0)
            from = c;
        if (!in && from >= 0) {
            put(' '), unit((unsigned)from);
            if (c - 1 > from)
                put('-'), unit((unsigned)c - 1);
            from = -1;
        }
    }
    say("\n");
    if (narrow)
        return;
    for (int page = 0; page < 16; page++) {
        unsigned sum = 0;
        for (int c = page << 12; c < (page + 1) << 12; c++)
            sum = sum * 31 + (f(c) != 0);
        put(' '), unit(sum >> 16), unit(sum);
    }
    say("\n");
}

static int mask;
static int(__cdecl *wide_type)(int, int);
static int __cdecl masked(int c) { return wide_type(c, mask); }

static void classes_of_units(void) {
    F(const char *, setlocale, (int, const char *));
    static const char *const wide_names[] = {"iswalnum", "iswalpha", "iswblank", "iswcntrl", "iswdigit", "iswgraph",
                                             "iswlower", "iswprint", "iswpunct", "iswspace", "iswupper", "iswxdigit",
                                             "iswascii", "__iswcsym", "__iswcsymf"};
    static const char *const names[] = {"isalnum", "isalpha", "isblank", "iscntrl", "isdigit", "isgraph",
                                        "islower", "isprint", "ispunct", "isspace", "isupper", "isxdigit"};
    for (int l = 0; l < 4; l++) {
        say(places[l]), say(" "), say(setlocale(0, places[l])), say("\n");
        for (int i = 0; i < 15 && l < 2; i++) {
            Class f = (Class)(void *)GetProcAddress(module, wide_names[i]);
            if (f)
                units_of(wide_names[i], f, 0);
        }
        *(void **)&wide_type = GetProcAddress(module, "iswctype");
        for (mask = 1; mask < 0x10000 && l < 2; mask <<= 1) {
            number(mask);
            units_of(" iswctype", masked, 0);
        }
        for (int i = 0; i < 12; i++) {
            Class f = (Class)(void *)GetProcAddress(module, names[i]);
            if (f)
                units_of(names[i], f, 1);
        }
    }
    setlocale(0, "C");
}

static void surrogate_pairs(void) {
    F(const char *, setlocale, (int, const char *));
    F(size_t, mbsrtowcs, (WCHAR *, const char **, size_t, void *));
    F(size_t, wcsrtombs, (char *, const WCHAR **, size_t, void *));
    if (!mbsrtowcs)
        return;
    static const char *const texts[] = {"a\xf0\x9f\x98\x80" "b", "\xf0\x9f\x98\x80", "a\xf0\x9f", "a\x9f" "b"};
    static const WCHAR wide[][4] = {{'a', 0xD83D, 0xDE00, 0}, {0xD83D, 'b', 0}, {0xDE00, 'b', 0}, {'a', 0x20AC, 'b', 0}};
    setlocale(0, ".UTF-8");
    for (int t = 0; t < 4; t++)
        for (int count = 0; count < 6; count++) {
            unsigned state[2] = {0};
            const char *at = texts[t];
            say("text "), number(t), say(" count "), number(count), say("\n");
            WIDE("mbsrtowcs", (int)mbsrtowcs(w, &at, (size_t)count, state));
            say("   at "), number(at ? (int)(at - texts[t]) : -1), say("\n");
            const WCHAR *from = wide[t];
            state[0] = state[1] = 0;
            ANSWER("wcsrtombs", (int)wcsrtombs(b, &from, (size_t)count, state));
            say("   at "), number(from ? (int)(from - wide[t]) : -1), say("\n");
            at = texts[t], from = wide[t];
            if (!count) {
                ASK("mbsrtowcs of NULL", (int)mbsrtowcs(0, &at, 0, state));
                state[0] = state[1] = 0;
                ASK("wcsrtombs of NULL", (int)wcsrtombs(0, &from, 0, state));
            }
        }
    setlocale(0, "C");
}

static void searches(void) {
    F(int, _putenv, (const char *));
    F(int, _searchenv_s, (const char *, const char *, char *, size_t));
    F(int, _wsearchenv_s, (const WCHAR *, const WCHAR *, WCHAR *, size_t));
    F(void, _searchenv, (const char *, const char *, char *));
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, remove, (const char *));
    char folder[300], line[400];
    int n = 0, k = 0;
    GetTempPathA(sizeof folder, folder);
    for (const char *s = "TENTH_PATH="; *s; s++)
        line[k++] = *s;
    while (folder[n])
        line[k++] = folder[n++];
    line[k] = 0;
    _putenv(line);
    for (const char *s = "tenth.dat"; *s; s++)
        folder[n++] = *s;
    folder[n] = 0;
    void *made = fopen(folder, "w");
    if (made)
        fclose(made);
    static const int less[] = {0, 1, 2, 12, 400};
    static char into[300];
    for (int i = 0; i < 6 && _searchenv_s; i++) {
        // From the places that the path needs down to one, then none.
        size_t size = i == 5 ? 0 : less[i] >= n ? 1 : (size_t)(n + 1 - less[i]);
        say("places missing "), number(i == 5 ? -1 : less[i]), say("\n");
        for (int j = 0; j < 300; j++)
            into[j] = '#';
        ASK("_searchenv_s", _searchenv_s("tenth.dat", "TENTH_PATH", into, size));
        k = 0;
        while (k < 300 && into[k] == folder[k])
            k++;
        say("   as far as the path "), number(k - n), say(" then "), number(into[k]), say(" and first "), number(into[0]), say("\n");
        for (int j = 0; j < 300; j++)
            into[j] = '#';
        ASK("_searchenv_s, no file", _searchenv_s("none.dat", "TENTH_PATH", into, size));
        say("   first "), number(into[0]), say("\n");
        ASK("_searchenv_s, no variable", _searchenv_s("none.dat", "TENTH_NONE", into, size));
        ASK("_searchenv_s, no name", _searchenv_s("", "TENTH_PATH", into, size));
        WCHAR few[8] = {'#', '#', '#', '#'};
        ASK("_wsearchenv_s", _wsearchenv_s(L"tenth.dat", L"TENTH_PATH", few, i));
        say("   first "), number(few[0]), say("\n");
    }
    ASK("_searchenv", (_searchenv("none.dat", "TENTH_PATH", into), 0));
    say("   first "), number(into[0]), say("\n");
    remove(folder);
}

static void special_pages(void) {
    F(int, _setmbcp, (int));
    F(int, _getmbcp, (void));
    F(int, _ismbblead, (unsigned));
    F(const char *, setlocale, (int, const char *));
    static const int pages[] = {-1, -2, -3, -4, -5, 0, 1, 2, 3, 4, 437, 932, 1252, 1251, 65001, 65000, 99999, 936, 1361};
    for (int l = 0; l < 4; l++) {
        say(places[l]), say("\n"), setlocale(0, places[l]);
        for (int i = 0; i < (int)(sizeof pages / sizeof *pages); i++) {
            _setmbcp(932);
            number(pages[i]), say("\n");
            ASK("_setmbcp", _setmbcp(pages[i]));
            ASK("  _getmbcp", _getmbcp());
            ASK("  _ismbblead", _ismbblead(0x81) != 0);
        }
    }
    _setmbcp(0);
    setlocale(0, "C");
}

static void small_environments(void) {
    F(intptr_t, _spawnlpe, (int, const char *, const char *, ...));
    F(intptr_t, _spawnle, (int, const char *, const char *, ...));
    F(intptr_t, _spawnvpe, (int, const char *, const char *const *, const char *const *));
    F(intptr_t, _spawnve, (int, const char *, const char *const *, const char *const *));
    char self[512];
    GetModuleFileNameA(0, self, sizeof self);
    static const char *const args[] = {"arg0", "tenth-child", 0};
    static const char *const one[] = {"TENTH=here", 0}, *const none[] = {0}, *const three[] = {"A=1", "TENTH=here", "=C:=C:\\", 0};
    const char *const *const lists[] = {one, none, three, 0};
    for (int i = 0; i < 4; i++) {
        say("list "), number(i), say("\n");
        ASK("_spawnve", (int)_spawnve(0, self, args, lists[i]));
        ASK("_spawnvpe", (int)_spawnvpe(0, self, args, lists[i]));
        ASK("_spawnle", (int)_spawnle(0, self, "arg0", "tenth-child", (char *)0, lists[i]));
        ASK("_spawnlpe", (int)_spawnlpe(0, self, "arg0", "tenth-child", (char *)0, lists[i]));
        ASK("_spawnlpe of no file", (int)_spawnlpe(0, "tenth_none", "arg0", (char *)0, lists[i]));
    }
}

static void no_names(void) {
    F(void *, malloc, (size_t));
    F(void, free, (void *));
    HANDLE of = ucrt ? LoadLibraryA("vcruntime140.dll") : module;
    typedef char *(__cdecl * Name)(char *, const char *, int, void *, void *, unsigned short);
    Name undecorate = (Name)(void *)GetProcAddress(of, "__unDName");
    if (!undecorate)
        return;
    static const char *const names[] = {"?junk", "?g@@YAHH@Z", "junk", "", "?", "??", "?g", "?g@@", "?g@@YAHH@", ".?AVx@@", "?g@@YAHH@Zjunk"};
    static const unsigned short flags[] = {0, 0x1000, 0x2000, 0x4000, 0x8000};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++)
        for (int k = 0; k < 5; k++) {
            char *s = undecorate(0, names[i], 0, (void *)malloc, (void *)free, flags[k]);
            say(names[i]), say(" with "), number(flags[k]), say(": "), say(s), say("\n");
        }
}

/// What a program that was spawned does: it says by its end whether it has a variable.
static void be_the_child(void) {
    const char *line = GetCommandLineA();
    int n = 0;
    while (line[n])
        n++;
    if (n > 11 && line[n - 11] == 't' && line[n - 5] == 'c') {
        char value[8];
        ExitProcess(GetEnvironmentVariableA("TENTH", value, sizeof value) ? 42 : 41);
    }
}

void tenth_round(void) {
    static const PART parts[] = {classes_of_units, surrogate_pairs, searches, special_pages, small_environments, no_names};
    in_children(parts, 6, 9);
}

#ifndef ELEVENTH_ROUND
void entry(void) {
    be_the_child();
    tenth_round();
}
#endif
