// level: kernel32-only
// cflags: -fno-builtin
//
// What ucrtbase.dll and msvcrt.dll do where no documentation settles it
// (D1461). It only observes. Every line starts with the DLL's name.
//
//   module.*    whether _beginthread(ex) keeps the DLL loaded that the thread's
//               function is in: the thread stays suspended, and the DLL is freed
//               (suspended), or that ran and ended (ends)
//   signal.*    what a second thread's signal() gives for a signal whose handler
//               the first one set, and the first one's afterwards
//   search.*    whether _searchenv and _wsearchenv know a variable that only
//               SetEnvironmentVariable set, and one that only _putenv set
//   surrogate.* a lone surrogate in wcsrtombs and wcstombs_s
//   tz.*        _timezone after a _tzset with the same TZ, when the program has
//               written another value to it
//   first.*     the environment's tables before and after the first question
//   strings.*   _strlwr_s and _strset_s of a string without an end
//   tempnam     whether _tempnam takes the process's TMP or the runtime's

typedef unsigned long DWORD;
typedef unsigned short WCHAR;
typedef __SIZE_TYPE__ size_t;
typedef __INTPTR_TYPE__ intptr_t;
typedef void *HANDLE;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) int __stdcall FreeLibrary(HANDLE);
__declspec(dllimport) HANDLE __stdcall GetModuleHandleA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) void __stdcall Sleep(DWORD);
__declspec(dllimport) int __stdcall SetEnvironmentVariableW(const WCHAR *, const WCHAR *);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *,
                                                   const char *, void *, void *);
__declspec(dllimport) DWORD __stdcall GetSystemDirectoryA(char *, unsigned);
__declspec(dllimport) int __stdcall SetEnvironmentVariableA(const char *, const char *);
__declspec(dllimport) DWORD __stdcall GetEnvironmentVariableA(const char *, char *, DWORD);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, DWORD(__stdcall *)(void *), void *, DWORD,
                                                    DWORD *);

static const char *dll;
static HANDLE module;

static void out(const char *s) {
    DWORD n = 0, written;
    while (s[n])
        n++;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &written, 0);
}

static void number(long long v) {
    char b[24];
    int n = 23;
    unsigned long long u = v < 0 ? 0ull - (unsigned long long)v : (unsigned long long)v;
    b[n] = 0;
    do {
        b[--n] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    if (v < 0)
        b[--n] = '-';
    out(b + n);
}

static void line(const char *name) {
    out(dll);
    out(" ");
    out(name);
}

static void value(const char *name, long long v) {
    line(name);
    out("=");
    number(v);
    out("\n");
}

static void *get(const char *name) { return GetProcAddress(module, name); }

static int *(__cdecl *errno_)(void);

// --------------------------------------------------------------- the thread's module

static void thread_module(const char *label, int ex) {
    static const char other[] = "msimg32.dll";
    intptr_t(__cdecl * begin_ex)(void *, unsigned, void *, void *, unsigned, void *) = get("_beginthreadex");
    line(label);
    out("\n");
    value("  loaded before", GetModuleHandleA(other) != 0);
    HANDLE h = LoadLibraryA(other);
    void *function = GetProcAddress(h, "GradientFill");
    // Suspended, and never resumed: the function takes other arguments.
    HANDLE thread = ex ? (HANDLE)begin_ex(0, 0, function, 0, 4, 0)
                       : CreateThread(0, 0, (DWORD(__stdcall *)(void *))function, 0, 4, 0);
    value("  thread made", thread && thread != (HANDLE)-1);
    FreeLibrary(h);
    value("  loaded after one FreeLibrary", GetModuleHandleA(other) != 0);
    if (GetModuleHandleA(other))
        FreeLibrary(h);
    value("  loaded after two", GetModuleHandleA(other) != 0);
}

/// The same with a function that a thread can run, of one argument, which it
/// refuses.
static void thread_ends(int ex) {
    static const char other[] = "avrt.dll";
    HANDLE h = LoadLibraryA(other);
    void *function = GetProcAddress(h, "AvRevertMmThreadCharacteristics");
    HANDLE thread = 0;
    line(ex ? "module.ends _beginthreadex" : "module.ends _beginthread");
    out("\n");
    if (ex) {
        intptr_t(__cdecl * begin)(void *, unsigned, void *, void *, unsigned, void *) = get("_beginthreadex");
        thread = (HANDLE)begin(0, 0, function, 0, 0, 0);
        WaitForSingleObject(thread, 0xFFFFFFFF);
    } else {
        // It closes its handle itself.
        intptr_t(__cdecl * begin)(void *, unsigned, void *) = get("_beginthread");
        thread = (HANDLE)begin(function, 0, 0);
        Sleep(1000);
    }
    value("  thread made", thread && thread != (HANDLE)-1);
    value("  loaded after it", GetModuleHandleA(other) != 0);
    FreeLibrary(h);
    value("  loaded after one FreeLibrary", GetModuleHandleA(other) != 0);
}

// --------------------------------------------------------------- signal

typedef void(__cdecl *Handler)(int);
static Handler(__cdecl *signal_)(int, Handler);
static void __cdecl first(int sig) { (void)sig; }
static void __cdecl second(int sig) { (void)sig; }
static const int signals[] = {2, 4, 8, 11, 15, 21, 22};
static long long theirs[7];

static long long which(Handler h) {
    return h == first ? 1000 : h == second ? 2000 : (long long)(intptr_t)h;
}

static DWORD __stdcall sets(void *arg) {
    (void)arg;
    for (int i = 0; i < 7; i++)
        theirs[i] = which(signal_(signals[i], second));
    return 0;
}

static void threads_signals(void) {
    static const char *names[] = {"signal.SIGINT",  "signal.SIGILL",   "signal.SIGFPE", "signal.SIGSEGV",
                                  "signal.SIGTERM", "signal.SIGBREAK", "signal.SIGABRT"};
    signal_ = get("signal");
    for (int i = 0; i < 7; i++)
        signal_(signals[i], first);
    HANDLE t = CreateThread(0, 0, sets, 0, 0, 0);
    WaitForSingleObject(t, 0xFFFFFFFF);
    // 1000 is the first thread's handler, 2000 the second's.
    for (int i = 0; i < 7; i++) {
        line(names[i]);
        out(" second thread found ");
        number(theirs[i]);
        out(", first thread then ");
        number(which(signal_(signals[i], 0)));
        out("\n");
    }
}

// --------------------------------------------------------------- the environment

static void searches(void) {
    static const WCHAR file[] = {'k', 'e', 'r', 'n', 'e', 'l', '3', '2', '.', 'd', 'l', 'l', 0};
    static const WCHAR wos[] = {'P', 'R', 'O', 'B', 'E', 'O', 'S', 0};
    static const WCHAR wcrt[] = {'P', 'R', 'O', 'B', 'E', 'C', 'R', 'T', 0};
    static const WCHAR wtmp[] = {'T', 'M', 'P', 0};
    char dir[260], found[260];
    static char text[300];
    WCHAR wfound[260];
    void(__cdecl * search)(const char *, const char *, char *) = get("_searchenv");
    void(__cdecl * wsearch)(const WCHAR *, const WCHAR *, WCHAR *) = get("_wsearchenv");
    char *(__cdecl * getenv_)(const char *) = get("getenv");
    WCHAR *(__cdecl * wgetenv_)(const WCHAR *) = get("_wgetenv");
    int(__cdecl * putenv_)(const char *) = get("_putenv");
    DWORD n = GetSystemDirectoryA(dir, sizeof dir);
    for (DWORD i = 0; i < 9; i++)
        text[i] = "PROBECRT="[i];
    for (DWORD i = 0; i <= n; i++)
        text[9 + i] = dir[i];
    // Only the process's variable.
    SetEnvironmentVariableA("PROBEOS", dir);
    value("search.os getenv", getenv_("PROBEOS") != 0);
    value("search.os _wgetenv", wgetenv_(wos) != 0);
    found[0] = 0, wfound[0] = 0;
    search("kernel32.dll", "PROBEOS", found);
    wsearch(file, wos, wfound);
    value("search.os _searchenv", found[0] != 0);
    value("search.os _wsearchenv", wfound[0] != 0);
    // The runtime's, and no longer the process's.
    putenv_(text);
    value("search.crt the process has it", GetEnvironmentVariableA("PROBECRT", found, sizeof found) != 0);
    SetEnvironmentVariableA("PROBECRT", 0);
    value("search.crt getenv", getenv_("PROBECRT") != 0);
    value("search.crt _wgetenv", wgetenv_(wcrt) != 0);
    found[0] = 0, wfound[0] = 0;
    search("kernel32.dll", "PROBECRT", found);
    wsearch(file, wcrt, wfound);
    value("search.crt _searchenv", found[0] != 0);
    value("search.crt _wsearchenv", wfound[0] != 0);
    // _tempnam and _wtempnam take TMP: the process's or the runtime's?
    char *(__cdecl * tempnam)(const char *, const char *) = get("_tempnam");
    WCHAR *(__cdecl * wtempnam)(const WCHAR *, const WCHAR *) = get("_wtempnam");
    text[0] = 'T', text[1] = 'M', text[2] = 'P', text[3] = '=';
    for (DWORD i = 0; i <= n; i++)
        text[4 + i] = dir[i];
    putenv_(text);
    SetEnvironmentVariableA("TMP", "C:\\");
    char *a = tempnam(0, "p");
    WCHAR *w = wtempnam(0, wtmp);
    // 1 is C:\, the process's; 2 C:\Windows\System32, the runtime's.
    value("tempnam directory", a ? (long long)(a[3] == 'p' ? 1 : 2) : 0);
    value("wtempnam directory", w ? (long long)(w[3] == 'T' ? 1 : 2) : 0);
    SetEnvironmentVariableA("PROBEOS", 0);
    SetEnvironmentVariableA("PROBECRT", 0);
}

// --------------------------------------------------------------- conversions

static void surrogates(void) {
    static const WCHAR lone[] = {'a', 0xD800, 'b', 0}, last[] = {'a', 0xD800, 0}, low[] = {0xDC00, 0},
                       pair[] = {0xD83D, 0xDE00, 0}, latin[] = {'a', 0xE9, 0}, far[] = {'a', 0x4E00, 0};
    static const struct {
        const char *name;
        const WCHAR *text;
    } texts[] = {{"lone", lone}, {"last", last}, {"low", low}, {"pair", pair}, {"latin", latin}, {"far", far}};
    size_t(__cdecl * wcsrtombs)(char *, const WCHAR **, size_t, void *) = get("wcsrtombs");
    int(__cdecl * wcsrtombs_s)(size_t *, char *, size_t, const WCHAR **, size_t, void *) = get("wcsrtombs_s");
    size_t(__cdecl * wcstombs)(char *, const WCHAR *, size_t) = get("wcstombs");
    char *(__cdecl * setlocale)(int, const char *) = get("setlocale");
    static const char *locales[] = {"C", ".1252", ".UTF8"};
    for (int l = 0; l < 3; l++) {
        value(locales[l], setlocale(0, locales[l]) != 0);
        for (int i = 0; i < 6; i++) {
            char b[16];
            line("surrogate.");
            out(texts[i].name);
            for (int count = 0; count < 2; count++) {
                const WCHAR *at = texts[i].text;
                int state[2] = {0, 0};
                *errno_() = 0;
                size_t r = wcsrtombs ? wcsrtombs(count ? 0 : b, &at, sizeof b, state) : 0;
                out(count ? " count " : " wcsrtombs ");
                number((intptr_t)r);
                out(" errno ");
                number(*errno_());
                out(" state ");
                number(state[0]);
                out(" at ");
                number(at ? at - texts[i].text : -1);
            }
            *errno_() = 0;
            out(" wcstombs ");
            number((intptr_t)wcstombs(b, texts[i].text, sizeof b));
            out(" errno ");
            number(*errno_());
            if (wcsrtombs_s) {
                const WCHAR *at = texts[i].text;
                size_t n = 99;
                int state[2] = {0, 0};
                b[0] = 'z', b[1] = 0;
                int e = wcsrtombs_s(&n, b, sizeof b, &at, (size_t)-1, state);
                out(" wcsrtombs_s ");
                number(e);
                out(" size ");
                number((intptr_t)n);
                out(" first ");
                number(b[0]);
            }
            out("\n");
        }
    }
    setlocale(0, "C");
}

// --------------------------------------------------------------- _tzset

static void zones(int ucrt) {
    void(__cdecl * tzset)(void) = get("_tzset");
    int(__cdecl * putenv_)(const char *) = get("_putenv");
    void *variable = get(ucrt ? "__timezone" : "_timezone");
    long *zone = ucrt ? ((long *(__cdecl *)(void))variable)() : variable;
    putenv_("TZ=ABC5DEF");
    tzset();
    value("tz.first", *zone);
    *zone = 1234;
    tzset();
    value("tz.same-again", *zone);
    putenv_("TZ=ABC6DEF");
    tzset();
    value("tz.another", *zone);
    putenv_("TZ=");
}

// --------------------------------------------------------------- strings without an end

static void strings(void) {
    int(__cdecl * strlwr_s)(char *, size_t) = get("_strlwr_s");
    int(__cdecl * strset_s)(char *, size_t, int) = get("_strset_s");
    int(__cdecl * strnset_s)(char *, size_t, int, size_t) = get("_strnset_s");
    char text[] = "ABCDEF";
    if (strlwr_s) {
        value("strings.lwr", strlwr_s(text, 3));
        value("strings.lwr first", text[0]);
        value("strings.lwr second", text[1]);
        value("strings.lwr fourth", text[3]);
    }
    if (strset_s) {
        char other[] = "ABCDEF";
        value("strings.set", strset_s(other, 3, 'x'));
        value("strings.set first", other[0]);
        value("strings.set second", other[1]);
        value("strings.set fourth", other[3]);
    }
    int(__cdecl * wcsset_s)(WCHAR *, size_t, WCHAR) = get("_wcsset_s");
    int(__cdecl * wcsnset_s)(WCHAR *, size_t, WCHAR, size_t) = get("_wcsnset_s");
    if (wcsset_s && wcsnset_s) {
        WCHAR other[] = {'A', 'B', 'C', 'D', 0}, more[] = {'A', 'B', 'C', 'D', 0}, ends[] = {'A', 'B', 'C', 0};
        value("strings.wset", wcsset_s(other, 3, 'x'));
        value("strings.wset first", other[0]);
        value("strings.wset third", other[2]);
        value("strings.wnset", wcsnset_s(more, 3, 'x', 1));
        value("strings.wnset second", more[1]);
        value("strings.wnset 0", wcsnset_s(ends, 0, 'x', 1));
        value("strings.wnset 0 first", ends[0]);
    }
    if (strnset_s) {
        char other[] = "ABCDEF";
        value("strings.nset", strnset_s(other, 3, 'x', 2));
        value("strings.nset first", other[0]);
        value("strings.nset second", other[1]);
    }
}

static void __cdecl ignore(void) {}

/// The tables before anything asked for one, and what a program gets of a
/// variable that the code page has no letters for: PROBEFAR is U+4E00 and
/// PROBEACUTE U+00E9, in the environment the process began with.
static void first_environment(void) {
    static const WCHAR far[] = {'P', 'R', 'O', 'B', 'E', 'F', 'A', 'R', 0};
    int ucrt = dll[0] == 'u';
    void *narrow = get(ucrt ? "__p__environ" : "_environ"), *wide = get(ucrt ? "__p__wenviron" : "_wenviron");
    void **n = ucrt ? ((void **(__cdecl *)(void))narrow)() : narrow;
    void **w = ucrt ? ((void **(__cdecl *)(void))wide)() : wide;
    value("first _environ", *n != 0);
    value("first _wenviron", *w != 0);
    char *(__cdecl * getenv_)(const char *) = get("getenv");
    WCHAR *(__cdecl * wgetenv_)(const WCHAR *) = get("_wgetenv");
    value("first getenv", getenv_("PATH") != 0);
    value("first _environ after getenv", *n != 0);
    const WCHAR *v = wgetenv_(far);
    value("first _wgetenv", v ? v[0] : -1);
    value("first _wenviron after _wgetenv", *w != 0);
    const char *c = getenv_("PROBEFAR"), *acute = getenv_("PROBEACUTE");
    value("first getenv of U+4E00", c ? (unsigned char)c[0] : -1);
    value("first getenv of U+00E9", acute ? (unsigned char)acute[0] : -1);
}

static void with(const char *name) {
    dll = name;
    module = LoadLibraryA(name);
    errno_ = get("_errno");
    void(__cdecl * set_handler)(void *) = get("_set_invalid_parameter_handler");
    if (set_handler)
        set_handler(ignore);
    first_environment();
    thread_module("module.CreateThread", 0);
    thread_module("module._beginthreadex", 1);
    thread_ends(1);
    // _beginthread's function leaves its argument to its caller, another
    // convention on x86.
    if (sizeof(void *) == 8)
        thread_ends(0);
    threads_signals();
    surrogates();
    zones(name[0] == 'u');
    strings();
    searches();
}

/// Again in a process that has the variables from its beginning.
static int child(void) {
    static const WCHAR far[] = {'P', 'R', 'O', 'B', 'E', 'F', 'A', 'R', 0}, one[] = {0x4E00, 0};
    static const WCHAR acute[] = {'P', 'R', 'O', 'B', 'E', 'A', 'C', 'U', 'T', 'E', 0}, e[] = {0xE9, 0};
    static char exe[1024];
    // STARTUPINFOA and PROCESS_INFORMATION.
    static unsigned long long startup[16];
    struct {
        HANDLE process, thread;
        DWORD ids[2];
    } info;
    char it[8];
    if (GetEnvironmentVariableA("PROBEFAR", it, sizeof it))
        return 1;
    SetEnvironmentVariableW(far, one);
    SetEnvironmentVariableW(acute, e);
    GetModuleFileNameA(0, exe, sizeof exe);
    *(volatile DWORD *)startup = sizeof(void *) == 8 ? 104 : 68;
    if (!CreateProcessA(exe, 0, 0, 0, 0, 0, 0, 0, startup, &info))
        return 1;
    WaitForSingleObject(info.process, 0xFFFFFFFF);
    return 0;
}

void entry(void) {
    if (!child())
        ExitProcess(0);
    with("ucrtbase.dll");
    with("msvcrt.dll");
    out("done\n");
    ExitProcess(0);
}
