// level: kernel32-only
// cflags: -fno-builtin
//
// What ucrtbase.dll and msvcrt.dll do where no documentation settles it
// (D1461). It only observes. Every line starts with the DLL's name.
//
//   handler.*   errno and _doserrno as the invalid-parameter handler finds
//               them, both 77 before the call, and after the call
//   module.*    whether _beginthread(ex) keeps the DLL loaded that the thread's
//               function is in: the thread stays suspended, and the DLL is freed
//   signal.*    what a second thread's signal() gives for a signal whose handler
//               the first one set, and the first one's afterwards
//   search.*    whether _searchenv and _wsearchenv know a variable that only
//               SetEnvironmentVariable set, and one that only _putenv set
//   surrogate.* a lone surrogate in wcsrtombs and wcstombs_s
//   tz.*        _timezone after a _tzset with the same TZ, when the program has
//               written another value to it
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
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitThread(DWORD);
__declspec(dllimport) HANDLE __stdcall AddVectoredExceptionHandler(DWORD, long(__stdcall *)(void *));
__declspec(dllimport) DWORD __stdcall RemoveVectoredExceptionHandler(HANDLE);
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

// --------------------------------------------------------------- the handler

typedef void(__cdecl *Invalid)(const WCHAR *, const WCHAR *, const WCHAR *, unsigned, __UINTPTR_TYPE__);

static int *(__cdecl *errno_)(void);
static DWORD *(__cdecl *doserrno_)(void);
static int calls, errno_inside, doserrno_inside;

static void __cdecl invalid(const WCHAR *a, const WCHAR *b, const WCHAR *c, unsigned d, __UINTPTR_TYPE__ e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    calls++;
    errno_inside = *errno_();
    doserrno_inside = (int)*doserrno_();
}

static void before(void) {
    calls = 0;
    errno_inside = doserrno_inside = -1;
    *errno_() = 77;
    *doserrno_() = 77;
}

static void after(const char *name, long long result) {
    int e = *errno_(), d = (int)*doserrno_();
    line("handler.");
    out(name);
    out("=");
    number(result);
    out(" calls ");
    number(calls);
    out(" inside ");
    number(errno_inside);
    out(" ");
    number(doserrno_inside);
    out(" after ");
    number(e);
    out(" ");
    number(d);
    out("\n");
}

#define TRY(name, type, ...)                                                                                           \
    if (at++ == step) {                                                                                                \
        type = get(name);                                                                                              \
        if (!f) {                                                                                                      \
            line(name);                                                                                                \
            out(" is not exported\n");                                                                                 \
        } else {                                                                                                       \
            before();                                                                                                  \
            long long r = (long long)f(__VA_ARGS__);                                                                   \
            after(name, r);                                                                                            \
        }                                                                                                              \
    }

/// A call with a bad argument may fault: each has a thread, which a fault ends.
static long __stdcall fault(void *pointers) {
    line("handler.fault 0x");
    DWORD code = **(DWORD **)pointers;
    char digits[9];
    for (int i = 0; i < 8; i++)
        digits[i] = "0123456789ABCDEF"[(code >> (28 - 4 * i)) & 15];
    digits[8] = 0;
    out(digits);
    out("\n");
    ExitThread(0);
}

static int calls_made;

static DWORD __stdcall handlers(void *arg) {
    int step = (int)(intptr_t)arg, at = 0;
    static const WCHAR wide[] = {'a', 'b', 'c', 0};
    char small[2];
    WCHAR wsmall[2];
    size_t n = 0;
    TRY("strcpy_s", int(__cdecl * f)(char *, size_t, const char *), 0, 2, "abc");
    TRY("strcpy_s", int(__cdecl * f)(char *, size_t, const char *), small, 2, "abc");
    TRY("strcat_s", int(__cdecl * f)(char *, size_t, const char *), small, 2, 0);
    TRY("wcscpy_s", int(__cdecl * f)(WCHAR *, size_t, const WCHAR *), wsmall, 2, wide);
    TRY("memcpy_s", int(__cdecl * f)(void *, size_t, const void *, size_t), small, 2, "abc", 3);
    TRY("_itoa_s", int(__cdecl * f)(int, char *, size_t, int), 12345, small, 2, 10);
    TRY("_itoa_s", int(__cdecl * f)(int, char *, size_t, int), 1, small, 2, 99);
    TRY("_strlwr_s", int(__cdecl * f)(char *, size_t), 0, 2);
    TRY("strtol", long(__cdecl * f)(const char *, char **, int), "1", 0, 99);
    TRY("atoi", int(__cdecl * f)(const char *), 0);
    TRY("signal", intptr_t(__cdecl * f)(int, void *), 99, 0);
    TRY("raise", int(__cdecl * f)(int), 99);
    TRY("_putenv_s", int(__cdecl * f)(const char *, const char *), 0, "x");
    TRY("_putenv", int(__cdecl * f)(const char *), 0);
    TRY("getenv", intptr_t(__cdecl * f)(const char *), 0);
    TRY("getenv_s", int(__cdecl * f)(size_t *, char *, size_t, const char *), &n, 0, 2, "PATH");
    TRY("_wfullpath", intptr_t(__cdecl * f)(WCHAR *, const WCHAR *, size_t), wsmall, wide, 2);
    TRY("_searchenv", int(__cdecl * f)(const char *, const char *, char *), "x", "PATH", 0);
    TRY("_wfindfirst64", intptr_t(__cdecl * f)(const WCHAR *, void *), 0, 0);
    TRY("_wsplitpath_s", int(__cdecl * f)(const WCHAR *, void *, size_t, void *, size_t, void *, size_t, void *, size_t), 0,
        0, 0, 0, 0, 0, 0, 0, 0);
    TRY("mbstowcs_s", int(__cdecl * f)(size_t *, WCHAR *, size_t, const char *, size_t), &n, wsmall, 2, "abc", 3);
    TRY("_beginthreadex", intptr_t(__cdecl * f)(void *, unsigned, void *, void *, unsigned, void *), 0, 0, 0, 0, 0, 0);
    TRY("_beginthread", intptr_t(__cdecl * f)(void *, unsigned, void *), 0, 0, 0);
    TRY("_spawnv", intptr_t(__cdecl * f)(int, const char *, void *), 0, 0, 0);
    TRY("_popen", intptr_t(__cdecl * f)(const char *, const char *), 0, "r");
    TRY("_mktime64", long long(__cdecl * f)(void *), 0);
    TRY("_get_osfhandle", intptr_t(__cdecl * f)(int), 99);
    TRY("_close", int(__cdecl * f)(int), 99);
    TRY("fopen", intptr_t(__cdecl * f)(const char *, const char *), 0, "r");
    calls_made = at;
    return 0;
}

static void all_handlers(void) {
    calls_made = 1;
    HANDLE filter = AddVectoredExceptionHandler(1, fault);
    for (int i = 0; i < calls_made || i < 29; i++) {
        HANDLE t = CreateThread(0, 0, handlers, (void *)(intptr_t)i, 0, 0);
        WaitForSingleObject(t, 0xFFFFFFFF);
    }
    RemoveVectoredExceptionHandler(filter);
}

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
    if (strnset_s) {
        char other[] = "ABCDEF";
        value("strings.nset", strnset_s(other, 3, 'x', 2));
        value("strings.nset first", other[0]);
        value("strings.nset second", other[1]);
    }
}

static void with(const char *name) {
    dll = name;
    module = LoadLibraryA(name);
    errno_ = get("_errno");
    doserrno_ = get("__doserrno");
    Invalid(__cdecl * set_handler)(Invalid) = get("_set_invalid_parameter_handler");
    value("has a handler", set_handler != 0);
    if (set_handler)
        set_handler(invalid);
    all_handlers();
    thread_module("module.CreateThread", 0);
    thread_module("module._beginthreadex", 1);
    threads_signals();
    surrogates();
    zones(name[0] == 'u');
    strings();
    searches();
}

void entry(void) {
    with("ucrtbase.dll");
    with("msvcrt.dll");
    out("done\n");
    ExitProcess(0);
}
