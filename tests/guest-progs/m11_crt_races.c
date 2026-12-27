// level: kernel32-only
// cflags: -fno-builtin
//
// The C runtimes' process-wide state used by several threads at once, and
// strings that another thread changes during a call (D1461). Each part runs with
// ucrtbase.dll and with msvcrt.dll, loaded by name. Checked by the program itself
// (D49): each line is `label yes|no`, and the exit code is the number of `no`
// lines. With two arguments, a DLL and a part, only that part runs.
//
//   signal    a handler raised while another thread changes it to SIG_IGN
//   putenv    four threads set a variable each; the last values must all be there
//   getenv    a variable nobody changes is read while others are set
//   tzset     _timezone after _tzset, while other threads call _tzset too
//   bounded   _strlwr_s and _strset_s of a string whose end is changed
//   spawn     an argument that grows while the command line is put together

typedef unsigned long DWORD;
typedef unsigned short WCHAR;
typedef __SIZE_TYPE__ size_t;
typedef void *HANDLE;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) int __stdcall GetExitCodeThread(HANDLE, DWORD *);
__declspec(dllimport) HANDLE __stdcall GetProcessHeap(void);
__declspec(dllimport) int __stdcall HeapValidate(HANDLE, DWORD, const void *);
__declspec(dllimport) DWORD __stdcall GetTickCount(void);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, DWORD(__stdcall *)(void *), void *, DWORD,
                                                    DWORD *);

#define SIGTERM 15
#define SIG_IGN ((Handler)1)
/// How long a part runs, in milliseconds.
#define SPAN 400

typedef void(__cdecl *Handler)(int);

static Handler(__cdecl *signal_)(int, Handler);
static int(__cdecl *raise_)(int);
static int(__cdecl *putenv_)(const char *);
static char *(__cdecl *getenv_)(const char *);
static int(__cdecl *wgetenv_s)(size_t *, WCHAR *, size_t, const WCHAR *);
static void(__cdecl *tzset_)(void);
static long *timezone_;
static int(__cdecl *strlwr_s)(char *, size_t);
static int(__cdecl *strset_s)(char *, size_t, int);
static __INTPTR_TYPE__(__cdecl *wspawnv)(int, const WCHAR *, const WCHAR *const *);

typedef void(__cdecl *Invalid)(const WCHAR *, const WCHAR *, const WCHAR *, unsigned, __UINTPTR_TYPE__);

/// A string without its end is an invalid parameter; the calls go on.
static void __cdecl ignore_invalid(const WCHAR *expression, const WCHAR *function, const WCHAR *file, unsigned line,
                                   __UINTPTR_TYPE__ reserved) {
    (void)expression, (void)function, (void)file, (void)line, (void)reserved;
}

static int failures;

static void out(const char *s) {
    DWORD n = 0, written;
    while (s[n])
        n++;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &written, 0);
}

static void check(const char *dll, const char *label, int ok) {
    out(dll);
    out(" ");
    out(label);
    out(ok ? " yes\n" : " no\n");
    failures += !ok;
}

static int same(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static void fill(char *p, char c, size_t n) {
    for (volatile char *v = p; n; n--)
        *v++ = c;
}

/// Whether the part still has time, looked at every 64th time.
static int lasts(DWORD start, unsigned i) {
    return i % 64 || GetTickCount() - start < SPAN;
}

static volatile long stop;

static HANDLE run(DWORD(__stdcall *f)(void *), void *arg) {
    return CreateThread(0, 0, f, arg, 0, 0);
}

static void join(HANDLE thread) {
    WaitForSingleObject(thread, 0xFFFFFFFF);
    CloseHandle(thread);
}

// --------------------------------------------------------------- signal

static volatile long handled;

static void __cdecl on_term(int sig) { handled += sig == SIGTERM; }

/// Never SIG_DFL, so a raise finds a handler or SIG_IGN.
static DWORD __stdcall ignores(void *arg) {
    (void)arg;
    while (!stop) {
        signal_(SIGTERM, SIG_IGN);
        signal_(SIGTERM, on_term);
    }
    return 0;
}

static int part_signal(void) {
    int ok = 1;
    handled = stop = 0;
    signal_(SIGTERM, on_term);
    HANDLE other = run(ignores, 0);
    DWORD start = GetTickCount();
    for (unsigned i = 0; lasts(start, i); i++) {
        ok &= raise_(SIGTERM) == 0;
        signal_(SIGTERM, on_term);
    }
    stop = 1;
    join(other);
    return ok && handled;
}

// --------------------------------------------------------------- environment

/// "RACEn=" and a value of `length` letters `c`.
static void setting(char *text, int n, char c, int length) {
    const char *name = "RACE";
    while (*name)
        *text++ = *name++;
    *text++ = (char)('0' + n);
    *text++ = '=';
    fill(text, c, (size_t)length);
    text[length] = 0;
}

static DWORD __stdcall sets(void *arg) {
    int n = (int)(__INTPTR_TYPE__)arg, ok = 1;
    char text[64];
    DWORD start = GetTickCount();
    for (unsigned i = 0; lasts(start, i); i++) {
        setting(text, n, (char)('a' + i % 26), 1 + (int)(i % 40));
        ok &= putenv_(text) == 0;
    }
    setting(text, n, 'Z', 5);
    ok &= putenv_(text) == 0;
    return (DWORD)ok;
}

static int part_putenv(void) {
    HANDLE threads[4];
    int ok = 1;
    for (int n = 0; n < 4; n++)
        threads[n] = run(sets, (void *)(__INTPTR_TYPE__)n);
    for (int n = 0; n < 4; n++)
        join(threads[n]);
    for (int n = 0; n < 4; n++) {
        char name[8] = "RACE";
        name[4] = (char)('0' + n);
        char *value = getenv_(name);
        ok &= value && same(value, "ZZZZZ");
    }
    return ok && HeapValidate(GetProcessHeap(), 0, 0);
}

static DWORD __stdcall reads(void *arg) {
    static const WCHAR name[] = {'S', 'T', 'A', 'Y', 'S', 0};
    int ok = 1;
    (void)arg;
    while (!stop) {
        WCHAR value[8] = {0};
        size_t need = 0;
        ok &= wgetenv_s(&need, value, 8, name) == 0 && need == 5 && value[0] == 'h' && value[3] == 'e' && !value[4];
    }
    return (DWORD)ok;
}

static int part_getenv(void) {
    HANDLE threads[3];
    char text[64];
    int ok = 1;
    // Many variables before the one that is read, so that reading takes a while.
    for (int n = 0; n < 40; n++) {
        setting(text, n, 'f', 1);
        ok &= putenv_(text) == 0;
    }
    ok &= putenv_("STAYS=here") == 0;
    stop = 0;
    for (int n = 0; n < 3; n++)
        threads[n] = run(reads, 0);
    ok &= sets((void *)0) == 1;
    stop = 1;
    for (int n = 0; n < 3; n++) {
        DWORD code = 0;
        WaitForSingleObject(threads[n], 0xFFFFFFFF);
        ok &= GetExitCodeThread(threads[n], &code) && code == 1;
        CloseHandle(threads[n]);
    }
    for (int n = 0; n < 40; n++) {
        setting(text, n, 'f', 0);
        ok &= putenv_(text) == 0;
    }
    return ok && HeapValidate(GetProcessHeap(), 0, 0);
}

// --------------------------------------------------------------- _tzset

static DWORD __stdcall calls_tzset(void *arg) {
    (void)arg;
    while (!stop)
        tzset_();
    return 0;
}

/// Once `_tzset` returned, `_timezone` is that of the `TZ` set before it: no
/// other `_tzset` may still store what it read earlier.
static int part_tzset(void) {
    HANDLE threads[3];
    int ok = 1;
    stop = 0;
    for (int n = 0; n < 3; n++)
        threads[n] = run(calls_tzset, 0);
    DWORD start = GetTickCount();
    for (unsigned i = 0; ok && lasts(start, i); i++) {
        putenv_(i % 2 ? "TZ=AAA-3" : "TZ=BBB9");
        tzset_();
        for (int n = 0; n < 20; n++)
            ok &= *(volatile long *)timezone_ == (i % 2 ? -3 : 9) * 3600;
    }
    stop = 1;
    for (int n = 0; n < 3; n++)
        join(threads[n]);
    putenv_("TZ=");
    return ok;
}

// --------------------------------------------------------------- bounded strings

#define SIZE 2048
/// SIZE bytes of the call, then as many that it must leave alone.
static char text[2 * SIZE + 1];

/// The terminator in the last byte of the string goes and comes back.
static DWORD __stdcall moves_end(void *arg) {
    (void)arg;
    volatile char *last = &text[SIZE - 1];
    while (!stop) {
        *last = 'A';
        *last = 0;
    }
    return 0;
}

static int part_bounded(void) {
    int ok = 1;
    stop = 0;
    fill(text, 'A', 2 * SIZE);
    text[SIZE - 1] = 0;
    HANDLE other = run(moves_end, 0);
    DWORD start = GetTickCount();
    for (unsigned i = 0; ok && lasts(start, i); i++) {
        fill(text, 'A', SIZE - 1);
        if (i % 2)
            strlwr_s(text, SIZE);
        else
            strset_s(text, SIZE, 'x');
        for (int k = SIZE; k < 2 * SIZE; k++)
            ok &= text[k] == 'A';
    }
    stop = 1;
    join(other);
    return ok;
}

// --------------------------------------------------------------- spawn

static DWORD __stdcall grows(void *arg) {
    volatile WCHAR *middle = arg;
    while (!stop) {
        *middle = 0;
        *middle = 'a';
    }
    return 0;
}

static int part_spawn(void) {
    static const WCHAR name[] = {'Z', ':', '\\', 'n', 'o', 'n', 'e', 0};
    static WCHAR longer[4096];
    const WCHAR *argv[] = {name, longer, longer, 0};
    int ok = 1;
    stop = 0;
    for (int i = 0; i < 4095; i++)
        longer[i] = 'a';
    HANDLE other = run(grows, longer + 8);
    DWORD start = GetTickCount();
    for (unsigned i = 0; ok && lasts(start, 64 * i); i++) {
        ok = wspawnv(1, name, argv) == -1;
        ok &= HeapValidate(GetProcessHeap(), 0, 0);
    }
    stop = 1;
    join(other);
    return ok;
}

static const struct {
    const char *name;
    int (*run)(void);
} parts[] = {
    {"signal", part_signal}, {"putenv", part_putenv},   {"getenv", part_getenv},
    {"tzset", part_tzset},   {"bounded", part_bounded}, {"spawn", part_spawn},
};

/// The next word of the command line.
static const char *word(char **line) {
    char *p = *line;
    while (*p == ' ')
        p++;
    char *start = p;
    while (*p && *p != ' ')
        p++;
    if (*p)
        *p++ = 0;
    *line = p;
    return start;
}

static void with(const char *dll, const char *only) {
    HANDLE h = LoadLibraryA(dll);
    int ucrt = dll[0] == 'u';
#define GET(name, export) name = (void *)GetProcAddress(h, export)
    GET(signal_, "signal");
    GET(raise_, "raise");
    GET(putenv_, "_putenv");
    GET(getenv_, "getenv");
    GET(wgetenv_s, "_wgetenv_s");
    GET(tzset_, "_tzset");
    GET(strlwr_s, "_strlwr_s");
    GET(strset_s, "_strset_s");
    GET(wspawnv, "_wspawnv");
    void *zone = GetProcAddress(h, ucrt ? "__timezone" : "_timezone");
    if (!signal_ || !raise_ || !putenv_ || !getenv_ || !wgetenv_s || !tzset_ || !strlwr_s || !strset_s || !wspawnv ||
        !zone) {
        check(dll, "has the functions", 0);
        return;
    }
    // ucrtbase.dll ends the program without a handler.
    Invalid(__cdecl *set_handler)(Invalid) = (void *)GetProcAddress(h, "_set_invalid_parameter_handler");
    if (set_handler)
        set_handler(ignore_invalid);
    timezone_ = ucrt ? ((long *(__cdecl *)(void))zone)() : zone;
    for (unsigned i = 0; i < sizeof parts / sizeof *parts; i++)
        if (!*only || same(only, parts[i].name))
            check(dll, parts[i].name, parts[i].run());
}

void entry(void) {
    char *line = GetCommandLineA();
    // The program's own name, in quotes or not.
    if (*line == '"')
        for (line++; *line && *line != '"'; line++)
            ;
    while (*line && *line != ' ')
        line++;
    const char *dll = word(&line), *only = word(&line);
    if (*dll) {
        with(dll, only);
    } else {
        with("ucrtbase.dll", "");
        with("msvcrt.dll", "");
    }
    out("done\n");
    ExitProcess((unsigned)failures);
}
