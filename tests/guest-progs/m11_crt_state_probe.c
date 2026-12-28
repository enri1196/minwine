// level: kernel32-only
// cflags: -fno-builtin
//
// What ucrtbase.dll and msvcrt.dll do with (D1463):
// - locale names, one category's and all of them as setlocale gives them;
// - the case of every UTF-16 unit, by towupper and towlower and by _wcsupr and _wcslwr;
// - text files read a few bytes at a time, and where they say they are;
// - devices opened by name, and a handle that is closed behind the descriptor.
// It only observes. Its file is its own, in the current directory, and is gone after it.

typedef unsigned long DWORD;
typedef unsigned short WCHAR;
typedef __SIZE_TYPE__ size_t;
typedef __INTPTR_TYPE__ intptr_t;
typedef void *HANDLE;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) HANDLE __stdcall GetCurrentProcess(void);
__declspec(dllimport) int __stdcall DuplicateHandle(HANDLE, HANDLE, HANDLE, HANDLE *, DWORD, int, DWORD);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);

static char text[8192];
static int used;
/// The standard output of the start: what is done to descriptor 1 later may close it.
static HANDLE output;

static void flush(void) {
    DWORD written;
    WriteFile(output, text, (DWORD)used, &written, 0);
    used = 0;
}

static void put(char c) {
    if (!output)
        DuplicateHandle(GetCurrentProcess(), GetStdHandle((DWORD)-11), GetCurrentProcess(), &output, 0, 0, 2);
    if (used == (int)sizeof text)
        flush();
    text[used++] = c;
    // What a program that ends in the middle had to say is there up to its last line.
    if (c == '\n')
        flush();
}

static void say(const char *s) {
    if (!s)
        s = "NULL";
    while (*s)
        put(*s++);
}

/// `n` bytes of a file.
static void show(const char *s, int n) {
    put('"');
    for (int i = 0; i < n; i++)
        if (s[i] == '\n')
            say("\\n");
        else if (s[i] == '\r')
            say("\\r");
        else if (s[i] == 0x1a)
            say("^Z");
        else
            put(s[i]);
    put('"');
}

static void number(long long v) {
    char b[24];
    int n = 0;
    unsigned long long u = v < 0 ? 0ull - (unsigned long long)v : (unsigned long long)v;
    if (v < 0)
        put('-');
    do {
        b[n++] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    while (n)
        put(b[--n]);
}

static void unit(unsigned c) {
    for (int i = 12; i >= 0; i -= 4)
        put("0123456789ABCDEF"[(c >> i) & 15]);
}

static const char *dll;
static HANDLE module;

static void *find(const char *name) { return GetProcAddress(module, name); }

#define F(ret, name, args) ret(__cdecl * name) args = find(#name)

// ------------------------------------------------------------------ locales

static const char *const locale_names[] = {
    ".utf-8",
    ".Utf8",
    ".UTF-16",
    ".ACP",
    ".OCP",
    ".1252",
    ".437",
    ".0",
    ".99",
    "C.1252",
    "c",
    "en-us.UTF-8",
    "en-US.Utf8",
    "en-US.utf-8",
    "EN-US",
    "EN_US.utf8",
    "en-US.ACP",
    "en-US.65001",
    "en-US.1252",
    "en_US.1252",
    "en_US.65001",
    "english",
    "ENGLISH",
    "american",
    "us",
    "English_United States",
    "english_united states.1252",
    "English_United States.437",
    "English_US",
    "English_USA.1252",
    "enu",
    "ENU_USA",
    "_United States",
    "English.1252",
    "English.UTF-8",
    "english.65001",
    "en",
    "en-",
    "en-US ",
    " en-US",
    "x",
    "en-US;C",
    "LC_ALL=C",
    "LC_CTYPE=C",
    "LC_CTYPE=en-US",
    "LC_CTYPE=en-US;",
    "LC_CTYPE=en-US;LC_TIME=C",
    "LC_TIME=C;LC_CTYPE=en-US",
    "LC_COLLATE=C;LC_CTYPE=en-US.UTF-8;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=C",
    "LC_COLLATE=C;LC_CTYPE=en-US.UTF-8;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=C;",
    "LC_COLLATE=C;LC_CTYPE=nowhere;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=C",
    "LC_COLLATE=English_United States.1252;LC_CTYPE=C;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=English_United States.1252",
    "LC_NOTHING=C;LC_CTYPE=en-US",
    "LC_CTYPE=;LC_TIME=C",
    "LC_CTYPE",
    "LC_CTYPE=en-US,LC_TIME=C",
};

static void locales(void) {
    F(const char *, setlocale, (int, const char *));
    F(int *, _errno, (void));
    static const int categories[] = {0, 2, 5};
    for (int k = 0; k < 3; k++) {
        int category = categories[k];
        for (size_t i = 0; i < sizeof locale_names / sizeof *locale_names; i++) {
            setlocale(0, "C");
            *_errno() = 77;
            say(dll), say(" setlocale("), number(category), say(", \""), say(locale_names[i]), say("\") ");
            say(setlocale(category, locale_names[i]));
            say(" errno "), number(*_errno());
            if (category == 0) {
                say(" all "), say(setlocale(0, 0));
                for (int c = 1; c <= 5; c++)
                    say(" | "), say(setlocale(c, 0));
            }
            say("\n");
        }
    }
    // What setlocale(LC_ALL, NULL) gives is a name for setlocale(LC_ALL, ...).
    static const char *const one[] = {"en-US", "en-US.UTF-8", ".UTF-8", "English_United States.1252", ".1252"};
    for (int i = 0; i < 5; i++)
        for (int c = 1; c <= 5; c++) {
            char all[512];
            int n = 0;
            setlocale(0, "C");
            const char *first = setlocale(c, one[i]);
            const char *now = setlocale(0, 0);
            while (now && now[n] && n < 511)
                all[n] = now[n], n++;
            all[n] = 0;
            say(dll), say(" category "), number(c), say(" to "), say(one[i]), say(first ? " done" : " NULL");
            say(": all is "), say(all);
            setlocale(0, "C");
            say(", set back "), say(setlocale(0, all)), say(", of category 2 "), say(setlocale(2, all)), say("\n");
        }
    setlocale(0, "C");
}

// --------------------------------------------------------------------- case

static WCHAR upper[65536], lower[65536];

/// The pairs of `now` that `before` has not.
static void pairs(const char *what, const char *locale, const WCHAR *before, const WCHAR *now) {
    int n = 0;
    say(dll), say(" "), say(what), say(" in "), say(locale);
    for (unsigned c = 1; c < 65536; c++)
        if (now[c] != (before ? before[c] : c)) {
            say(n++ % 12 ? " " : "\n  ");
            unit(c), put('>'), unit(now[c]);
        }
    say("\n  "), number(n), say(before ? " differ\n" : " mapped\n");
}

static void cases(void) {
    F(const char *, setlocale, (int, const char *));
    F(WCHAR, towupper, (WCHAR));
    F(WCHAR, towlower, (WCHAR));
    F(WCHAR *, _wcsupr, (WCHAR *));
    F(WCHAR *, _wcslwr, (WCHAR *));
    static const char *const where[] = {"English_United States.1252", "C", ".UTF-8"};
    static WCHAR now[65536];
    static int first = 1;
    for (int i = 0; i < 3; i++) {
        if (!setlocale(0, where[i]))
            continue;
        for (unsigned c = 0; c < 65536; c++)
            now[c] = towupper((WCHAR)c);
        pairs("towupper", where[i], first ? 0 : upper, now);
        if (first)
            for (unsigned c = 0; c < 65536; c++)
                upper[c] = now[c];
        for (unsigned c = 0; c < 65536; c++)
            now[c] = towlower((WCHAR)c);
        pairs("towlower", where[i], first ? 0 : lower, now);
        if (first)
            for (unsigned c = 0; c < 65536; c++)
                lower[c] = now[c];
        first = 0;
        for (unsigned c = 0; c < 65536; c++) {
            WCHAR s[2] = {(WCHAR)c, 0};
            _wcsupr(s);
            now[c] = s[0];
        }
        pairs("_wcsupr beside towupper", where[i], upper, now);
        for (unsigned c = 0; c < 65536; c++) {
            WCHAR s[2] = {(WCHAR)c, 0};
            _wcslwr(s);
            now[c] = s[0];
        }
        pairs("_wcslwr beside towlower", where[i], lower, now);
    }
    setlocale(0, "C");
}

// -------------------------------------------------------------------- files

static const char name[] = "m11_crt_state.tmp";

static void reads(void) {
    F(int, _open, (const char *, int, int));
    F(int, _close, (int));
    F(int, _read, (int, void *, unsigned));
    F(int, _write, (int, const void *, unsigned));
    F(long, _tell, (int));
    F(int, _eof, (int));
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, fgetc, (void *));
    F(int, ungetc, (int, void *));
    F(long, ftell, (void *));
    F(int, fseek, (void *, long, int));
    F(size_t, fread, (void *, size_t, size_t, void *));
    F(int, feof, (void *));
    static const struct {
        const char *text;
        int len;
    } files[] = {
        {"a\r\nbb\r\nccc\r\n", 12}, {"a\nbb\nccc\n", 9},   {"\r\r\n\rx\r", 6},
        {"ab\x1a" "cd", 5},         {"a\r\n\x1a", 4},      {"ab\r", 3},
        {"\r\n\r\n\r\n", 6},        {"abcdefgh\r\n", 10},
    };
    for (size_t i = 0; i < sizeof files / sizeof *files; i++) {
        int fd = _open(name, 0x8302, 0x180);
        _write(fd, files[i].text, (unsigned)files[i].len);
        _close(fd);
        for (unsigned size = 1; size <= 9; size += size < 5 ? 1 : 4) {
            fd = _open(name, 0x4000, 0);
            say(dll), say(" file "), number((int)i), say(" by "), number(size), put(':');
            for (int k = 0; k < 16; k++) {
                char b[16] = {0};
                int n = _read(fd, b, size);
                say(" "), number(n), show(b, n), put('@'), number(_tell(fd));
                if (_eof(fd))
                    say("e");
                if (n <= 0)
                    break;
            }
            say("\n");
            _close(fd);
        }
        void *f = fopen(name, "r");
        say(dll), say(" stream "), number((int)i), put(':');
        for (int k = 0; k < 14; k++) {
            say(" "), number(ftell(f));
            int c = fgetc(f);
            say("="), number(c);
            if (c < 0)
                break;
        }
        say(" "), number(ftell(f)), say("\n");
        // Back over a character, then on from where it says it is.
        fseek(f, 0, 0);
        int a = fgetc(f), b = fgetc(f);
        say(dll), say(" ungetc "), number(a), put(' '), number(b), say(" at "), number(ftell(f));
        ungetc(b, f);
        long at = ftell(f);
        say(" then "), number(at);
        fseek(f, at, 0);
        say(" there is "), number(fgetc(f));
        char rest[16] = {0};
        fseek(f, 0, 0);
        size_t n = fread(rest, 1, 5, f);
        say(", fread "), number((long long)n), show(rest, (int)n), say(" at "), number(ftell(f));
        n = fread(rest, 1, 15, f);
        say(", rest "), number((long long)n), say(" at "), number(ftell(f)), say(feof(f) ? " end" : ""), say("\n");
        fclose(f);
    }
}

static void state(int(__cdecl *f)(int), int fd, const char *what) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    *_errno() = 77;
    *__doserrno() = 77;
    int r = f(fd);
    say(" "), say(what), put(' '), number(r), put('/'), number(*_errno()), put('/'), number((long long)*__doserrno());
}

static void devices(void) {
    F(int, _open, (const char *, int, int));
    F(int, _close, (int));
    F(int, _read, (int, void *, unsigned));
    F(int, _write, (int, const void *, unsigned));
    F(intptr_t, _get_osfhandle, (int));
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, _fileno, (void *));
    F(void *, _fdopen, (int, const char *));
    F(void *, freopen, (const char *, const char *, void *));
    F(int, _pipe, (int *, unsigned, int));
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    int(__cdecl * tests[])(int) = {find("_isatty"), find("_tell"), find("_eof"), find("_filelength"), find("_commit")};
    static const char *const what[] = {"_isatty", "_tell", "_eof", "_filelength", "_commit"};
    int pipes[2] = {-1, -1};
    _pipe(pipes, 512, 0x8000);
    for (int i = 0; i < 7; i++) {
        void *f = 0;
        int fd = -1;
        say(dll);
        switch (i) {
        case 0: say(" _open NUL"), fd = _open("NUL", 2, 0); break;
        case 1: say(" fopen NUL"), f = fopen("NUL", "r+"); break;
        case 2: say(" _fdopen NUL"), f = _fdopen(_open("NUL", 2, 0), "r+"); break;
        case 3: say(" freopen NUL"), f = fopen(name, "r"), f = freopen("NUL", "w", f); break;
        case 4: say(" a file"), fd = _open(name, 0, 0); break;
        case 5: say(" reading pipe"), fd = pipes[0]; break;
        case 6: say(" writing pipe"), fd = pipes[1]; break;
        }
        if (f)
            fd = _fileno(f);
        for (int k = 0; k < 5; k++)
            state(tests[k], fd, what[k]);
        say("\n");
        if (f)
            fclose(f);
        else
            _close(fd);
    }
    // The handle goes, the descriptor stays.
    int fd = _open(name, 0x8002, 0);
    CloseHandle((HANDLE)_get_osfhandle(fd));
    say(dll), say(" without its handle");
    char b[4];
    *_errno() = 77, *__doserrno() = 77;
    int n = _read(fd, b, 1);
    say(" _read "), number(n), put('/'), number(*_errno()), put('/'), number((long long)*__doserrno());
    *_errno() = 77, *__doserrno() = 77;
    n = _write(fd, b, 1);
    say(" _write "), number(n), put('/'), number(*_errno()), put('/'), number((long long)*__doserrno());
    for (int k = 0; k < 5; k++)
        state(tests[k], fd, what[k]);
    state(_close, fd, "_close");
    state(_close, fd, "_close");
    say("\n");
}

static void with(const char *name_) {
    dll = name_;
    module = LoadLibraryA(name_);
    F(void, _set_invalid_parameter_handler, (void *));
    extern void __cdecl nothing(const WCHAR *, const WCHAR *, const WCHAR *, unsigned, intptr_t);
    if (_set_invalid_parameter_handler)
        _set_invalid_parameter_handler(nothing);
    F(int, _unlink, (const char *));
    locales();
    flush();
    reads();
    flush();
    devices();
    flush();
    _unlink(name);
    cases();
    flush();
}

void __cdecl nothing(const WCHAR *a, const WCHAR *b, const WCHAR *c, unsigned d, intptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
}

void entry(void) {
    with("ucrtbase.dll");
    with("msvcrt.dll");
    say("done\n");
    flush();
    ExitProcess(0);
}
