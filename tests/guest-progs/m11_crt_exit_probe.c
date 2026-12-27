// level: kernel32-only
// cflags: -fno-builtin
//
// Observation (D1463): what the C runtimes do when `exit` is called again from an
// exit function or by another thread, what `_cexit` leaves for a later `exit`,
// which names `setlocale` knows, what the wide case functions do with letters
// whose other case is in another code page, and which descriptors are devices.
// Each part runs with ucrtbase.dll and with msvcrt.dll. An exit case is a child
// process of this program; its lines are followed by its exit code.

typedef unsigned long DWORD;
typedef unsigned short WCHAR;
typedef __SIZE_TYPE__ size_t;
typedef void *HANDLE;

typedef struct {
    DWORD cb;
    char *reserved, *desktop, *title;
    DWORD x, y, dx, dy, cx, cy, fill, flags;
    WCHAR show, cb2;
    void *reserved2;
    HANDLE in, out, err;
} STARTUPINFOA;

typedef struct {
    HANDLE process, thread;
    DWORD pid, tid;
} PROCESS_INFORMATION;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) int __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) int __stdcall TerminateProcess(HANDLE, unsigned);
__declspec(dllimport) void __stdcall Sleep(DWORD);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, DWORD(__stdcall *)(void *), void *, DWORD,
                                                    DWORD *);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *,
                                                   const char *, STARTUPINFOA *, PROCESS_INFORMATION *);

static HANDLE crt;
static int ucrt;
static int(__cdecl *atexit_)(void(__cdecl *)(void));
static void(__cdecl *exit_)(int);
static void(__cdecl *exit_now)(int);
static void(__cdecl *cexit)(void);
static void(__cdecl *c_exit)(void);

static void put(const char *s, DWORD n) {
    DWORD written;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &written, 0);
}

static void out(const char *s) {
    DWORD n = 0;
    while (s[n])
        n++;
    put(s, n);
}

static void number(unsigned v) {
    char digits[12];
    int i = 12;
    do
        digits[--i] = (char)('0' + v % 10);
    while (v /= 10);
    put(digits + i, (DWORD)(12 - i));
}

static void hex(unsigned v) {
    char digits[4];
    for (int i = 0; i < 4; i++)
        digits[i] = "0123456789ABCDEF"[v >> (12 - 4 * i) & 15];
    put(digits, 4);
}

static int same(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

// --------------------------------------------------------------- exit cases

static void __cdecl a(void) { out("  a\n"); }
static void __cdecl b(void) { out("  b\n"); }
static void __cdecl c(void) { out("  c\n"); }

static void __cdecl exits_again(void) {
    out("  exits again\n");
    exit_(7);
    out("  after exit\n");
}

static void __cdecl exits_now(void) {
    out("  _exit\n");
    exit_now(8);
}

static void __cdecl cleans_again(void) {
    out("  _cexit in\n");
    cexit();
    out("  _cexit out\n");
}

static void __cdecl registers(void) {
    out("  registers\n");
    atexit_(c);
}

static void __cdecl slow(void) {
    out("  slow in\n");
    Sleep(600);
    out("  slow out\n");
}

static DWORD __stdcall second_exit(void *arg) {
    (void)arg;
    Sleep(200);
    out("  second thread exits\n");
    exit_(9);
    return 0;
}

static DWORD __stdcall second_exit_now(void *arg) {
    (void)arg;
    Sleep(200);
    out("  second thread _exits\n");
    exit_now(9);
    return 0;
}

static DWORD __stdcall second_registers(void *arg) {
    (void)arg;
    Sleep(200);
    out(atexit_(c) == 0 ? "  registered\n" : "  not registered\n");
    return 0;
}

static void again_from_function(void) {
    atexit_(a), atexit_(exits_again), atexit_(b);
    exit_(5);
}

static void now_from_function(void) {
    atexit_(a), atexit_(exits_now), atexit_(b);
    exit_(5);
}

static void cexit_from_function(void) {
    atexit_(a), atexit_(cleans_again), atexit_(b);
    exit_(5);
}

static void register_from_function(void) {
    atexit_(a), atexit_(registers), atexit_(b);
    exit_(5);
}

static void from_second_thread(void) {
    atexit_(a), atexit_(slow), atexit_(b);
    CreateThread(0, 0, second_exit, 0, 0, 0);
    exit_(5);
}

static void now_from_second_thread(void) {
    atexit_(a), atexit_(slow), atexit_(b);
    CreateThread(0, 0, second_exit_now, 0, 0, 0);
    exit_(5);
}

static void register_from_second_thread(void) {
    atexit_(a), atexit_(slow), atexit_(b);
    CreateThread(0, 0, second_registers, 0, 0, 0);
    exit_(5);
}

static void cexit_then_exit(void) {
    atexit_(a);
    cexit();
    out("  cleaned once\n");
    atexit_(b);
    cexit();
    out("  cleaned twice\n");
    atexit_(c);
    exit_(3);
}

static void c_exit_then_exit(void) {
    atexit_(a);
    c_exit();
    out("  _c_exit returned\n");
    exit_(3);
}

static const struct {
    const char *name;
    void (*run)(void);
} cases[] = {
    {"exit-in-function", again_from_function},
    {"_exit-in-function", now_from_function},
    {"_cexit-in-function", cexit_from_function},
    {"atexit-in-function", register_from_function},
    {"exit-in-second-thread", from_second_thread},
    {"_exit-in-second-thread", now_from_second_thread},
    {"atexit-in-second-thread", register_from_second_thread},
    {"_cexit-then-exit", cexit_then_exit},
    {"_c_exit-then-exit", c_exit_then_exit},
};

static void child(const char *dll, const char *name) {
    static char self[600], line[800];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0, n = 0;
    GetModuleFileNameA(0, self, sizeof self);
    const char *pieces[] = {"\"", self, "\" ", dll, " ", name, 0};
    for (int i = 0; pieces[i]; i++)
        for (const char *p = pieces[i]; *p; p++)
            line[n++] = *p;
    line[n] = 0;
    out(dll);
    out(" ");
    out(name);
    out("\n");
    if (!CreateProcessA(0, line, 0, 0, 1, 0, 0, 0, &si, &pi)) {
        out("  not started\n");
        return;
    }
    if (WaitForSingleObject(pi.process, 5000)) {
        out("  hangs\n");
        TerminateProcess(pi.process, 99);
        WaitForSingleObject(pi.process, 5000);
    }
    GetExitCodeProcess(pi.process, &code);
    out("  code ");
    number(code);
    out("\n");
}

// --------------------------------------------------------------- locales

static void locales(const char *dll) {
    static const char *const names[] = {
        "en-US.UTF-8", "en-US.utf8", "en-US",  "en-us",   "en-US.1252", "en_US.UTF-8", "en_US", "English",
        "English.utf8", "English_United States.utf8", "English_United States.UTF-8", ".UTF-8",     ".UTF8",
        ".utf8",       ".65001",     ".1252",  "en-GB",   "en",         "de-DE",       "C.UTF-8", "POSIX", "",
    };
    char *(__cdecl *setlocale)(int, const char *) = (void *)GetProcAddress(crt, "setlocale");
    unsigned(__cdecl *codepage)(void) = (void *)GetProcAddress(crt, "___lc_codepage_func");
    for (unsigned i = 0; i < sizeof names / sizeof *names; i++) {
        setlocale(0, "C");
        out(dll);
        out(" setlocale \"");
        out(names[i]);
        out("\" -> ");
        const char *r = setlocale(0, names[i]);
        out(r ? r : "NULL");
        out(" | LC_ALL ");
        r = setlocale(0, 0);
        out(r ? r : "NULL");
        out(" | LC_CTYPE ");
        r = setlocale(2, 0);
        out(r ? r : "NULL");
        if (codepage) {
            out(" | code page ");
            number(codepage());
        }
        out("\n");
    }
    setlocale(0, "C");
}

static void units(const WCHAR *s) {
    for (; *s; s++) {
        out(" ");
        hex(*s);
    }
    out("\n");
}

static void cases_of_letters(const char *dll) {
    static const WCHAR letters[] = {'a', 'Z', 0xE9, 0xC9, 0xFF, 0x178, 0x131, 0x130, 0x17F, 0xB5, 0x3BC, 0x39C, 0};
    static const char *const plain[] = {"_wcsupr", "_wcslwr"}, *const bounded[] = {"_wcsupr_s", "_wcslwr_s"},
                             *const with_l[] = {"_wcsupr_l", "_wcslwr_l"}, *const one[] = {"towupper", "towlower"};
    char *(__cdecl *setlocale)(int, const char *) = (void *)GetProcAddress(crt, "setlocale");
    void *(__cdecl *create)(int, const char *) = (void *)GetProcAddress(crt, "_create_locale");
    for (int english = 0; english < 2; english++) {
        const char *name = english ? "English_United States.1252" : "C";
        setlocale(0, name);
        void *locale = create ? create(0, name) : 0;
        for (int i = 0; i < 2; i++) {
            WCHAR text[16];
            for (int form = 0; form < 4; form++) {
                const char *export = form == 0 ? plain[i] : form == 1 ? bounded[i] : form == 2 ? with_l[i] : one[i];
                void *f = GetProcAddress(crt, export);
                out(dll);
                out(" ");
                out(name);
                out(" ");
                out(export);
                if (!f || (form == 2 && !locale)) {
                    out(" missing\n");
                    continue;
                }
                int n = 0;
                for (; letters[n]; n++)
                    text[n] = form == 3 ? ((WCHAR(__cdecl *)(WCHAR))f)(letters[n]) : letters[n];
                text[n] = 0;
                if (form == 0)
                    ((WCHAR * (__cdecl *)(WCHAR *)) f)(text);
                if (form == 1)
                    ((int(__cdecl *)(WCHAR *, size_t))f)(text, 16);
                // The other locale is the thread's, so the argument decides.
                if (form == 2) {
                    setlocale(0, english ? "C" : "English_United States.1252");
                    ((WCHAR * (__cdecl *)(WCHAR *, void *)) f)(text, locale);
                    setlocale(0, name);
                }
                units(text);
            }
        }
    }
    setlocale(0, "C");
}

static void devices(const char *dll) {
    int(__cdecl *isatty)(int) = (void *)GetProcAddress(crt, "_isatty");
    int(__cdecl *open)(const char *, int, ...) = (void *)GetProcAddress(crt, "_open");
    int(__cdecl *fileno)(void *) = (void *)GetProcAddress(crt, "_fileno");
    void *(__cdecl *fopen)(const char *, const char *) = (void *)GetProcAddress(crt, "fopen");
    void *(__cdecl *freopen)(const char *, const char *, void *) = (void *)GetProcAddress(crt, "freopen");
    out(dll);
    out(" NUL is a device: _open ");
    number((unsigned)isatty(open("NUL", 1)));
    void *f = fopen("NUL", "w");
    out(" fopen ");
    number((unsigned)isatty(fileno(f)));
    f = freopen("NUL", "r", f);
    out(" freopen ");
    number((unsigned)isatty(fileno(f)));
    out("\n");
}

static void with(const char *dll) {
    ucrt = dll[0] == 'u';
    crt = LoadLibraryA(dll);
    atexit_ = (void *)GetProcAddress(crt, ucrt ? "_crt_atexit" : "_onexit");
    exit_ = (void *)GetProcAddress(crt, "exit");
    exit_now = (void *)GetProcAddress(crt, "_exit");
    cexit = (void *)GetProcAddress(crt, "_cexit");
    c_exit = (void *)GetProcAddress(crt, "_c_exit");
}

static void observe(const char *dll) {
    with(dll);
    for (unsigned i = 0; i < sizeof cases / sizeof *cases; i++)
        child(dll, cases[i].name);
    locales(dll);
    cases_of_letters(dll);
    devices(dll);
}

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

void entry(void) {
    char *line = GetCommandLineA();
    // The program's own name, in quotes or not.
    if (*line == '"')
        for (line++; *line && *line != '"'; line++)
            ;
    while (*line && *line != ' ')
        line++;
    const char *dll = word(&line), *name = word(&line);
    if (*name) {
        with(dll);
        for (unsigned i = 0; i < sizeof cases / sizeof *cases; i++)
            if (same(cases[i].name, name))
                cases[i].run();
        out("  returned\n");
        ExitProcess(98);
    }
    observe("ucrtbase.dll");
    observe("msvcrt.dll");
    out("done\n");
    ExitProcess(0);
}
