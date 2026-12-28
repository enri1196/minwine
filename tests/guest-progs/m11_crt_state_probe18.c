// level: kernel32-only
// cflags: -fno-builtin -Wno-unused-function -Wno-format
//
// The eighteenth round of m11_crt_state_probe (D1464): what follows from run C33. The names of
// tmpnam and its relatives, the terminate handler after NULL, errno after the _p functions
// and the _l functions that read numbers, setlocale of one category, %n behind each kind of
// conversion at the end of the input, and the case of UTF-8 text beyond 0xFFFF. It judges
// nothing and prints no address.
#define LAST_ENTRY17 the_last_entry
#include "m11_crt_state_probe17.c"

/// The letter a name begins with behind its folder, and what is behind its dot.
static void name_of(const char *what, const char *narrow, const WCHAR *wide) {
    char name[300];
    int last = 0, dot = 0, n = 0;
    for (; n < 299 && (name[n] = narrow ? narrow[n] : (char)wide[n]); n++)
        if (name[n] == '\\')
            last = n + 1;
        else if (name[n] == '.')
            dot = n;
    name[n] = 0;
    say(dll), put(' '), say(what), say(": "), put(name[last]), say(", "), number(dot - last), say(" before the dot, behind it \""), say(name + dot + 1), say("\"\n");
}

static void file_names(void) {
    F(char *, tmpnam, (char *));
    F(WCHAR *, _wtmpnam, (WCHAR *));
    F(int, tmpnam_s, (char *, size_t));
    F(int, _wtmpnam_s, (WCHAR *, size_t));
    static WCHAR wide[300];
    static char narrow[300];
    for (int i = 0; i < 3; i++) {
        _wtmpnam_s(wide, 260), name_of("_wtmpnam_s", 0, wide);
        tmpnam_s(narrow, 260), name_of("tmpnam_s", narrow, 0);
        name_of("_wtmpnam", 0, _wtmpnam(0));
        name_of("tmpnam", tmpnam(0), 0);
    }
}

static void __cdecl mine(void) { ExitProcess(9); }

static const char *whose(void *f) {
    return !f ? "NULL" : f == (void *)mine ? "mine" : f == find("abort") ? "abort" : f == find("terminate") || f == find("?terminate@@YAXXZ") ? "terminate" : "another";
}

static void handler_now(const char *when) {
    F(void *, _get_terminate, (void));
    F(void *, _get_unexpected, (void));
    say(dll), put(' '), say(when), say(": _get_terminate "), say(whose(_get_terminate())), say(", _get_unexpected "), say(whose(_get_unexpected())), say("\n");
}

static DWORD __stdcall handler_there(void *unused) {
    (void)unused;
    handler_now("in another thread");
    return 0;
}

static void handlers_again(void) {
    typedef void *(__cdecl * Set)(void *);
    Set set = find(legacy ? sizeof(void *) == 8 ? "?set_terminate@@YAP6AXXZP6AXXZ@Z" : "?set_terminate@@YAP6AXXZP6AXXZ@Z" : "set_terminate");
    handler_now("at the start");
    WaitForSingleObject(CreateThread(0, 0, handler_there, 0, 0, 0), 5000);
    if (!set)
        return;
    say("  set_terminate(mine) was "), say(whose(set((void *)mine))), say("\n"), handler_now("then");
    say("  set_terminate(NULL) was "), say(whose(set(0))), say("\n"), handler_now("then");
    say("  set_terminate(abort) was "), say(whose(set(find("abort")))), say("\n"), handler_now("then");
}

static void errno_of(const char *what) {
    F(int *, _errno, (void));
    say(dll), put(' '), say(what), say(": errno "), number(*_errno()), say("\n");
}

static void errno_of_positions(void) {
    static const char *const formats[] = {"abc", "", "%%", "a%%b", "%1$d", "%d", "%c", "%5d", "%.3d", "%1$5d", "abc%%%1$d"};
    F(int, _scprintf_p, (const char *, ...));
    for (int i = 0; i < (int)(sizeof formats / sizeof *formats); i++) {
        fill(b, 32), seed();
        int r = format_p(formats[i], 65);
        say(dll), say(" _vsprintf_p "), say(formats[i]), say(" = "), number(r), left();
        if (!_scprintf_p)
            continue;
        seed(), r = _scprintf_p(formats[i], 65);
        say(dll), say(" _scprintf_p "), say(formats[i]), say(" = "), number(r), left();
    }
    if (!legacy)
        return;
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, _fprintf_p, (void *, const char *, ...));
    F(int, fprintf, (void *, const char *, ...));
    F(int, sprintf_s, (char *, size_t, const char *, ...));
    F(int, _snprintf, (char *, size_t, const char *, ...));
    void *f = fopen("NUL", "w");
    if (_fprintf_p) {
        seed(), _fprintf_p(f, "%2$d%1$d", 1, 2), errno_of("_fprintf_p");
        seed(), _fprintf_p(f, "%d", 1), errno_of("_fprintf_p without positions");
        seed(), _fprintf_p(f, "%2$d", 1, 2), errno_of("_fprintf_p of a gap");
    }
    seed(), fprintf(f, "%5d", 1), errno_of("fprintf");
    seed(), sprintf_s(b, 32, "%5d", 1), errno_of("sprintf_s");
    seed(), _snprintf(b, 32, "%5d", 1), errno_of("_snprintf");
    fclose(f);
}

static void readers_l(void) {
    static const char *const names[] = {"_strtol_l", "_strtoul_l", "_strtoi64_l", "_strtoui64_l", "_strtod_l"};
    static const char *const wides[] = {"_wcstol_l", "_wcstoul_l", "_wcstoi64_l", "_wcstoui64_l", "_wcstod_l"};
    static const char five[] = "5";
    static const WCHAR wide[] = {'5', 0};
    for (int i = 0; i < 5; i++)
        for (int k = 0; k < 2; k++) {
            const char *name = k ? wides[i] : names[i];
            void *f = find(name);
            if (!f)
                continue;
            seed();
            if (i == 4)
                ((double(__cdecl *)(const void *, void *, void *))f)(k ? (const void *)wide : five, 0, 0);
            else
                ((long long(__cdecl *)(const void *, void *, int, void *))f)(k ? (const void *)wide : five, 0, 10, 0);
            errno_of(name);
        }
}

static void one_category(void) {
    F(const char *, setlocale, (int, const char *));
    static const char *const names[] = {english, ".1252", "English", "", ".437", "English_United States.437"};
    for (int category = 0; category < 6; category++) {
        setlocale(0, ".437"), setlocale(0, english);
        for (int i = 0; i < 6; i++) {
            seed();
            const char *r = setlocale(category, names[i]);
            say(dll), say(" setlocale "), number(category), put(' '), say(names[i]), say(r ? " done" : " NULL"), left();
        }
    }
    setlocale(0, "C");
}

static void counts_at_the_end(void) {
    static const char *const formats[] = {"%*c%n", "%*c%hn", "%*s%n", "%*s%hn", "%*[0-9]%n", "%*[0-9]%hn", "%*f%n", "%*f%hn", "%*p%hn", "%*x%hn", "%*d %n", "x%hn", "%%%hn",
        "%*n%hn", "%*d%*n%n", "%*d%*n%hn", "%*d%*d%hn", " %hn", "%*2d%n", "%*2d%hn", "%*d%*hn%n", "%*dx%hn", "%*d %hn"};
    static const char *const ins[] = {"1", "x", "%", "1x", "", "1 "};
    for (int i = 0; i < (int)(sizeof formats / sizeof *formats); i++)
        for (int k = 0; k < 6; k++) {
            fill(b, 8), seed();
            int r = scan(ins[k], formats[i], b, 0);
            say(dll), say(" scan "), say(formats[i]), say(" of \""), say(ins[k]), say("\" = "), number(r), say(b[0] == '#' ? " nothing\n" : " a count\n");
        }
    if (!legacy)
        return;
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, fputs, (const char *, void *));
    F(int, fscanf, (void *, const char *, ...));
    static const char file[] = "m11_state18.tmp", *const some[] = {"%*d%n", "%*d%hn", "%*d %n", "%*d%*d", "%*d"};
    for (int i = 0; i < 5; i++) {
        F(int, feof, (void *));
        void *f = fopen(file, "wb");
        fputs("12", f), fclose(f), f = fopen(file, "rb"), fill(b, 8);
        int r = fscanf(f, some[i], b);
        say(dll), say(" fscanf "), say(some[i]), say(" = "), number(r), say(b[0] == '#' ? " nothing" : " a count"), say(feof(f) ? ", at the end\n" : "\n"), fclose(f);
    }
    DeleteFileA(file);
}

/// Letters of other scripts beyond 0xFFFF, in UTF-8.
static void beyond_in_utf8(void) {
    F(const char *, setlocale, (int, const char *));
    F(char *, _strupr, (char *));
    F(char *, _strlwr, (char *));
    if (!setlocale(0, ".UTF-8"))
        return;
    static const long letters[] = {0x10428, 0x104D8, 0x10CC0, 0x118C0, 0x1E922, 0x16E60, 0x10400, 0x104B0, 0x10C80, 0x118A0, 0x1E900, 0x16E40, 0x10597, 0x10570};
    for (int i = 0; i < 14; i++) {
        long c = letters[i];
        char s[8] = {(char)(0xF0 | c >> 18), (char)(0x80 | (c >> 12 & 63)), (char)(0x80 | (c >> 6 & 63)), (char)(0x80 | (c & 63)), 0};
        int upper = i < 6 || i == 12;
        (upper ? _strupr : _strlwr)(s);
        long to = (s[0] & 7l) << 18 | (s[1] & 63l) << 12 | (s[2] & 63l) << 6 | (s[3] & 63l);
        say(dll), say(upper ? " _strupr " : " _strlwr "), number(c), say(to == c ? " stays" : " becomes "), to == c ? (void)0 : number(to), say("\n");
    }
    setlocale(0, "C");
}

#ifndef LAST_ENTRY18
#define LAST_ENTRY18 entry
#endif
void LAST_ENTRY18(void) {
    static const char *const dlls[] = {"msvcrt.dll", "ucrtbase.dll"};
    for (int i = 0; i < 2; i++) {
        use(dlls[i]);
        file_names();
        handlers_again();
        errno_of_positions();
        readers_l();
        if (legacy)
            one_category();
        counts_at_the_end();
        beyond_in_utf8();
    }
    ExitProcess(0);
}
