// level: kernel32-only
// cflags: -fno-builtin
//
// What run C2 (docs/m11-evidence/typed/C2) left open about ucrtbase.dll and
// msvcrt.dll (D1461). It only observes. Every line starts with the DLL's name.
//
//   late.*    whether the runtime has a variable that was set after the DLL was
//             loaded and before the first call
//   module.*  whether _beginthread and _beginthreadex keep the DLL loaded that
//             the thread's function is in, while it runs and after it
//   signal.*  SIG_GET, SIG_SGE and SIG_ACK as handlers
//   wcrtomb_s, wctomb_s: a size of 0 and no buffer
//   _cwait of the process handles -2 and 0
//   getenv_s, _putenv: errno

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
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, DWORD(__stdcall *)(void *), void *, DWORD,
                                                    DWORD *);
__declspec(dllimport) int __stdcall TerminateThread(HANDLE, DWORD);
__declspec(dllimport) void __stdcall Sleep(DWORD);
__declspec(dllimport) int __stdcall SetEnvironmentVariableA(const char *, const char *);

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

static void value(const char *name, long long v) {
    out(dll);
    out(" ");
    out(name);
    out("=");
    number(v);
    out("\n");
}

static void *get(const char *name) { return GetProcAddress(module, name); }

static int *(__cdecl *errno_)(void);
static int handled;
static void __cdecl ignore(void) { handled++; }

// --------------------------------------------------------------- the thread's module

/// `_sleep` of another runtime is the thread's function: it runs, and takes the
/// one argument that _beginthread gives.
static void module_runs(const char *other) {
    if (GetModuleHandleA(other)) {
        value("module.other is there already", 1);
        return;
    }
    HANDLE h = LoadLibraryA(other);
    void *sleep = GetProcAddress(h, "_sleep");
    intptr_t(__cdecl * begin)(void *, unsigned, void *) = get("_beginthread");
    HANDLE thread = (HANDLE)begin(sleep, 0, (void *)1000);
    value("module.thread made", thread && thread != (HANDLE)-1);
    Sleep(200);
    FreeLibrary(h);
    int held = GetModuleHandleA(other) != 0;
    // It has nowhere to go back to.
    if (!held)
        TerminateThread(thread, 0);
    value("module.loaded while it runs", held);
    Sleep(2000);
    value("module.loaded after it", GetModuleHandleA(other) != 0);
}

// --------------------------------------------------------------- signal

typedef void(__cdecl *Handler)(int);
static void __cdecl mine(int sig) { (void)sig; }

static long long which(Handler h) { return h == mine ? 1000 : (long long)(intptr_t)h; }

static void signals(void) {
    static const int all[] = {2, 4, 8, 11, 15, 21, 22, 6, 99};
    Handler(__cdecl * signal_)(int, Handler) = get("signal");
    for (int i = 0; i < 9; i++) {
        signal_(all[i], mine);
        for (intptr_t h = 2; h <= 5; h++) {
            *errno_() = 77, handled = 0;
            Handler before = signal_(all[i], (Handler)h);
            out(dll);
            out(" signal ");
            number(all[i]);
            out(" given ");
            number(h);
            out(" returns ");
            number(which(before));
            out(" errno ");
            number(*errno_());
            out(" handler ");
            number(handled);
            out("\n");
        }
        value("signal at the end", which(signal_(all[i], 0)));
    }
}

// --------------------------------------------------------------- one character

static void characters(void) {
    int(__cdecl * wcrtomb_s)(size_t *, char *, size_t, WCHAR, void *) = get("wcrtomb_s");
    int(__cdecl * wctomb_s)(int *, char *, size_t, WCHAR) = get("wctomb_s");
    for (int buffer = 0; buffer < 2; buffer++)
        for (size_t size = 0; size < 3; size++)
            for (int letter = 0; letter < 2; letter++) {
                char b[4] = {'z', 'z', 'z', 0};
                WCHAR c = letter ? 0x4E00 : 'a';
                size_t n = 55;
                int m = 55, state[2] = {0, 0};
                value("character", c);
                value("  buffer", buffer);
                value("  size", (long long)size);
                if (wcrtomb_s) {
                    *errno_() = 77, handled = 0;
                    value("  wcrtomb_s", wcrtomb_s(&n, buffer ? b : 0, size, c, state));
                    value("  wcrtomb_s count", (intptr_t)n);
                    value("  wcrtomb_s first", b[0]);
                    value("  wcrtomb_s errno", *errno_());
                    value("  wcrtomb_s handler", handled);
                }
                if (wctomb_s) {
                    b[0] = 'z';
                    *errno_() = 77, handled = 0;
                    value("  wctomb_s", wctomb_s(&m, buffer ? b : 0, size, c));
                    value("  wctomb_s count", m);
                    value("  wctomb_s first", b[0]);
                    value("  wctomb_s errno", *errno_());
                    value("  wctomb_s handler", handled);
                }
            }
}

static void environment(void) {
    int(__cdecl * getenv_s)(size_t *, char *, size_t, const char *) = get("getenv_s");
    int(__cdecl * putenv_)(const char *) = get("_putenv");
    int(__cdecl * putenv_s)(const char *, const char *) = get("_putenv_s");
    static const char *texts[] = {"PROBE", "=PROBE", "", "PROBE="};
    for (int i = 0; i < 4; i++) {
        *errno_() = 77, handled = 0;
        value("_putenv", putenv_(texts[i]));
        value("_putenv errno", *errno_());
        value("_putenv handler", handled);
    }
    if (putenv_s) {
        *errno_() = 77, handled = 0;
        value("_putenv_s with a =", putenv_s("PRO=BE", "1"));
        value("_putenv_s errno", *errno_());
        value("_putenv_s handler", handled);
    }
    if (getenv_s) {
        char b[2] = {'z', 0};
        size_t n = 55;
        putenv_("PROBE=long");
        *errno_() = 77, handled = 0;
        value("getenv_s", getenv_s(&n, b, 2, "PROBE"));
        value("getenv_s size", (intptr_t)n);
        value("getenv_s first", b[0]);
        value("getenv_s errno", *errno_());
        value("getenv_s handler", handled);
    }
}

static DWORD __stdcall waits(void *arg) {
    (void)arg;
    intptr_t(__cdecl * cwait)(int *, intptr_t, int) = get("_cwait");
    for (intptr_t h = -2; h <= 0; h += 2) {
        int code = 55;
        *errno_() = 77, handled = 0;
        value("_cwait of", h);
        value("  returns", cwait(&code, h, 0));
        value("  code", code);
        value("  errno", *errno_());
        value("  handler", handled);
    }
    return 0;
}

static void with(const char *name, const char *other) {
    dll = name;
    value("late.loaded before", GetModuleHandleA(name) != 0);
    SetEnvironmentVariableA("PROBEEARLY", "1");
    module = LoadLibraryA(name);
    SetEnvironmentVariableA("PROBELATE", "1");
    char *(__cdecl * getenv_)(const char *) = get("getenv");
    value("late.getenv of an earlier one", getenv_("PROBEEARLY") != 0);
    value("late.getenv of a later one", getenv_("PROBELATE") != 0);
    SetEnvironmentVariableA("PROBEEARLY", 0);
    SetEnvironmentVariableA("PROBELATE", 0);
    errno_ = get("_errno");
    void(__cdecl * set_handler)(void *) = get("_set_invalid_parameter_handler");
    if (set_handler)
        set_handler(ignore);
    module_runs(other);
    signals();
    characters();
    environment();
    // Its first call may never end.
    if (WaitForSingleObject(CreateThread(0, 0, waits, 0, 0, 0), 3000))
        value("  does not come back", 1);
}

void entry(void) {
    with("ucrtbase.dll", "msvcrt.dll");
    FreeLibrary(module);
    with("msvcrt.dll", "ucrtbase.dll");
    out("done\n");
    ExitProcess(0);
}
