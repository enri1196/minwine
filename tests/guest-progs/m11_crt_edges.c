// level: kernel32-only
// cflags: -fno-builtin
//
// What the C runtimes do at the edges of their contract (D1461), as native runs C2
// (52145886854) and C4 (52148117732) show it: docs/m11-evidence/typed/. Each part
// runs with ucrtbase.dll and with msvcrt.dll, loaded by name. Checked by the
// program itself (D49): each line is `label yes|no`, and the exit code is the
// number of `no` lines.
//
//   environ   the narrow environment is the one the process had when the runtime
//             was loaded, and _environ is there from then
//   handler   whether errno is set when the invalid parameter handler runs
//   signal    SIG_GET and the values that are no function; whose handler it is
//   thread    ucrtbase's threads hold the DLL that their function is in
//   string    _strset_s and _strlwr_s of a string without an end
//   collate   strcoll and its family in a UTF-8 locale
//   character wctomb_s and wcrtomb_s without a buffer, a size or a character
//   putenv    texts that set nothing
//   cwait     handles that are no child

typedef unsigned long DWORD;
typedef unsigned short WCHAR;
typedef __SIZE_TYPE__ size_t;
typedef __INTPTR_TYPE__ intptr_t;
typedef void *HANDLE;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) HANDLE __stdcall GetModuleHandleA(const char *);
__declspec(dllimport) int __stdcall FreeLibrary(HANDLE);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) void __stdcall Sleep(DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) int __stdcall TerminateThread(HANDLE, DWORD);
__declspec(dllimport) HANDLE __stdcall CreateEventA(void *, int, int, const char *);
__declspec(dllimport) int __stdcall SetEvent(HANDLE);
__declspec(dllimport) int __stdcall SetEnvironmentVariableA(const char *, const char *);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, DWORD(__stdcall *)(void *), void *, DWORD,
                                                    DWORD *);

#ifdef __i386__
#define THREAD_DLL "m11_wow64_crt_edges_dll.dll"
#define WAITS_EX "waits_ex@4"
#else
#define THREAD_DLL "m11_crt_edges_dll.dll"
#define WAITS_EX "waits_ex"
#endif

#define EINVAL 22
#define ERANGE 34
#define EILSEQ 42
#define ECHILD 10
#define EACCES 13

static const char *dll;
static HANDLE module;
/// Whether it is msvcrt, which has no handler unless one is set, and sets no errno
/// for signal.
static int legacy;
static int failures;

static void out(const char *s) {
    DWORD n = 0, written;
    while (s[n])
        n++;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &written, 0);
}

static void check(const char *label, int ok) {
    out(dll);
    out(" ");
    out(label);
    out(ok ? " yes\n" : " no\n");
    failures += !ok;
}

static void *get(const char *name) { return GetProcAddress(module, name); }

static int *(__cdecl *errno_)(void);
/// How often the handler ran, and errno as it found it.
static int handled, found;
static void __cdecl handler(const WCHAR *e, const WCHAR *f, const WCHAR *file, unsigned line, size_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
    found = *errno_();
}

static void ready(void) { *errno_() = 77, handled = 0, found = 0; }

/// Whether the call left `code` in errno, and the handler, called once in ucrtbase,
/// found `seen` there.
static int left(int code, int seen) {
    return *errno_() == code && (legacy ? !handled : handled == 1 && found == seen);
}

/// Whether it left errno alone or set `code`, without the handler.
static int quiet(int code) { return *errno_() == code && !handled; }

// --------------------------------------------------------------- environ

static void environment_at_load(void) {
    char *(__cdecl * getenv_)(const char *) = get("getenv");
    WCHAR *(__cdecl * wgetenv)(const WCHAR *) = get("_wgetenv");
    char ***(__cdecl * narrow)(void) = get("__p__environ");
    WCHAR ***(__cdecl * wide)(void) = get("__p__wenviron");
    if (narrow)
        check("environ: _environ is there at once", *narrow() != 0);
    if (wide)
        check("environ: _wenviron is not", *wide() == 0);
    check("environ: a variable set before the runtime came", getenv_("EDGEEARLY") != 0);
    check("environ: not one set after it", getenv_("EDGELATE") == 0);
    check("environ: _wgetenv makes the wide one", wgetenv(L"EDGEEARLY") != 0);
    if (wide)
        check("environ: _wenviron is there then", *wide() != 0);
}

// --------------------------------------------------------------- handler

static void handler_order(void) {
    char b[8] = "abcdefg";
    int(__cdecl * strlwr_s)(char *, size_t) = get("_strlwr_s");
    size_t(__cdecl * mbstowcs_)(WCHAR *, const char *, size_t) = get("mbstowcs");
    long(__cdecl * strtol_)(const char *, char **, int) = get("strtol");
    int(__cdecl * chdrive)(int) = get("_chdrive");
    unsigned(__cdecl * getdiskfree)(unsigned, void *) = get("_getdiskfree");
    int(__cdecl * itoa_s)(int, char *, size_t, int) = get("_itoa_s");
    int(__cdecl * raise_)(int) = get("raise");
    int(__cdecl * cputs)(const char *) = get("_cputs");
    int(__cdecl * findclose)(intptr_t) = get("_findclose");
    WCHAR w[4];
    ready();
    check("handler: _strlwr_s returns EINVAL", strlwr_s(0, 2) == EINVAL);
    check("handler: _strlwr_s has set errno before", left(EINVAL, EINVAL));
    ready();
    check("handler: mbstowcs returns -1", mbstowcs_(w, 0, 2) == (size_t)-1);
    check("handler: mbstowcs sets errno after", left(EINVAL, 77));
    ready();
    check("handler: strtol returns 0", strtol_(b, 0, 99) == 0);
    check("handler: strtol sets errno after", left(EINVAL, 77));
    ready();
    check("handler: _chdrive returns -1", chdrive(99) == -1);
    check("handler: _chdrive has set errno before", left(EACCES, EACCES));
    ready();
    check("handler: _getdiskfree returns the system's error", getdiskfree(99, w) == 87);
    check("handler: _getdiskfree has set errno before", left(EINVAL, EINVAL));
    ready();
    check("handler: _itoa_s returns ERANGE", itoa_s(12345, b, 2, 10) == ERANGE);
    check("handler: _itoa_s has set errno before", left(ERANGE, ERANGE));
    ready();
    check("handler: raise returns -1", raise_(99) == -1);
    check("handler: raise has set errno before", left(EINVAL, EINVAL));
    ready();
    check("handler: _cputs returns -1", cputs(0) == -1);
    check("handler: _cputs has set errno before", left(EINVAL, EINVAL));
    ready();
    check("handler: _findclose returns -1", findclose(-1) == -1);
    check("handler: _findclose has none", quiet(EINVAL));
}

// --------------------------------------------------------------- signal

typedef void(__cdecl *Handler)(int);
static Handler(__cdecl *signal_)(int, Handler);
static void __cdecl first(int sig) { (void)sig; }
static void __cdecl second(int sig) { (void)sig; }

static int sig;
static Handler other_found;
static DWORD __stdcall sets(void *arg) {
    (void)arg;
    other_found = signal_(sig, second);
    return 0;
}

static void signals(void) {
    static const int process[] = {2, 15, 21, 22}, thread[] = {4, 8, 11};
    signal_ = get("signal");
    int asks = 1, refuses = 1, stores = 1, silent = 1, shared = 1, own = 1;
    for (int i = 0; i < 7; i++) {
        sig = i < 4 ? process[i] : thread[i - 4];
        signal_(sig, first);
        ready();
        asks &= signal_(sig, (Handler)2) == first && signal_(sig, (Handler)2) == first && quiet(77);
        for (intptr_t h = 3; h <= 4; h++) {
            ready();
            refuses &= signal_(sig, (Handler)h) == (Handler)-1 && quiet(legacy ? 77 : EINVAL);
        }
        ready();
        stores &= signal_(sig, (Handler)5) == first && signal_(sig, (Handler)-1) == (Handler)5 &&
                  signal_(sig, first) == (Handler)-1;
        silent &= quiet(77);
        HANDLE t = CreateThread(0, 0, sets, 0, 0, 0);
        WaitForSingleObject(t, 0xFFFFFFFF);
        CloseHandle(t);
        Handler now = signal_(sig, 0);
        if (i < 4)
            shared &= other_found == first && now == second;
        else
            own &= other_found == 0 && now == first;
    }
    check("signal: SIG_GET gives the handler and leaves it", asks);
    check("signal: SIG_SGE and SIG_ACK are refused", refuses);
    check("signal: another number is a function", stores);
    check("signal: and no error", silent);
    check("signal: the process's signals have one handler", shared);
    check("signal: SIGILL, SIGFPE and SIGSEGV have one a thread", own);
    ready();
    check("signal: an unknown signal is SIG_ERR", signal_(99, first) == (Handler)-1);
    check("signal: without the handler", quiet(legacy ? 77 : EINVAL));
}

// --------------------------------------------------------------- thread

static int there(void) { return GetModuleHandleA(THREAD_DLL) != 0; }

/// A thread over a function of the DLL, which is freed while it runs.
static void thread_holds(const char *held, const char *freed, int ex) {
    intptr_t(__cdecl * begin)(void *, unsigned, void *) = get("_beginthread");
    intptr_t(__cdecl * begin_ex)(void *, unsigned, void *, void *, unsigned, unsigned *) = get("_beginthreadex");
    HANDLE events[2] = {CreateEventA(0, 0, 0, 0), CreateEventA(0, 0, 0, 0)};
    HANDLE h = LoadLibraryA(THREAD_DLL);
    void *function = GetProcAddress(h, ex ? WAITS_EX : "waits");
    if (!function)
        function = GetProcAddress(h, "waits_ex");
    HANDLE thread = (HANDLE)(ex ? begin_ex(0, 0, function, events, 0, 0) : begin(function, 0, events));
    int runs = WaitForSingleObject(events[0], 10000) == 0;
    FreeLibrary(h);
    int stays = there();
    check(held, runs && stays == !legacy);
    if (!stays) {
        // Its code is gone: it must not come back to it.
        TerminateThread(thread, 0);
        return;
    }
    SetEvent(events[1]);
    if (ex)
        WaitForSingleObject(thread, 10000), CloseHandle(thread);
    for (int i = 0; i < 100 && there(); i++)
        Sleep(50);
    check(freed, !there());
}

// --------------------------------------------------------------- string

static void strings(void) {
    int(__cdecl * strset_s)(char *, size_t, int) = get("_strset_s");
    int(__cdecl * strlwr_s)(char *, size_t) = get("_strlwr_s");
    char b[] = "ABCDEF";
    ready();
    check("string: _strset_s returns EINVAL", strset_s(b, 3, 'x') == EINVAL && left(EINVAL, EINVAL));
    check("string: _strset_s wrote what it passed", b[0] == 0 && b[1] == 'x');
    check("string: _strset_s and not the last one it may", b[2] == 'C');
    check("string: _strset_s and no more", b[3] == 'D' && b[4] == 'E');
    char c[] = "ABCDEF";
    ready();
    check("string: _strlwr_s returns EINVAL", strlwr_s(c, 3) == EINVAL && left(EINVAL, EINVAL));
    check("string: _strlwr_s only empties it", c[0] == 0 && c[1] == 'B' && c[2] == 'C' && c[3] == 'D');
}

// --------------------------------------------------------------- collate

static void collations(void) {
    char *(__cdecl * setlocale_)(int, const char *) = get("setlocale");
    int(__cdecl * coll)(const char *, const char *) = get("strcoll");
    int(__cdecl * icoll)(const char *, const char *) = get("_stricoll");
    int(__cdecl * ncoll)(const char *, const char *, size_t) = get("_strncoll");
    // msvcrt has no such locale.
    if (legacy)
        return;
    check("collate: a UTF-8 locale", setlocale_(0, ".UTF8") != 0);
    check("collate: strcoll of plain letters", coll("a", "B") < 0 && coll("a", "a") == 0 && coll("b", "a") > 0);
    // U+00E9 and U+00E8, U+00C9.
    check("collate: strcoll of accents", coll("\xC3\xA9", "f") < 0 && coll("\xC3\xA9", "e") > 0);
    check("collate: _stricoll", icoll("\xC3\xA9", "\xC3\x89") == 0 && icoll("A", "b") < 0);
    check("collate: _strncoll", ncoll("ab", "aC", 1) == 0 && ncoll("ab", "aC", 2) < 0);
    setlocale_(0, "C");
}

// --------------------------------------------------------------- character

static void characters(void) {
    int(__cdecl * wctomb_s)(int *, char *, size_t, WCHAR) = get("wctomb_s");
    int(__cdecl * wcrtomb_s)(size_t *, char *, size_t, WCHAR, void *) = get("wcrtomb_s");
    char b[4] = "zzz";
    int n = 55;
    ready();
    check("character: wctomb_s without a buffer and with a size", wctomb_s(&n, 0, 2, 'a') == 0 && quiet(77));
    int(__cdecl * wctomb_s_l)(int *, char *, size_t, WCHAR, void *) = get("_wctomb_s_l");
    if (wctomb_s_l) {
        n = 55;
        ready();
        check("character: _wctomb_s_l likewise", wctomb_s_l(&n, 0, 2, 'a', 0) == 0 && quiet(77) && n == 0);
    }
    b[0] = 'z', n = 55;
    ready();
    check("character: wctomb_s of one the code page lacks", wctomb_s(&n, b, 2, 0x4E00) == EILSEQ && quiet(EILSEQ));
    check("character: wctomb_s clears the buffer then", b[0] == 0 && n == -1);
    if (wcrtomb_s) {
        size_t m = 55;
        int state[2] = {0, 0};
        ready();
        check("character: wcrtomb_s without a buffer and with a size",
              wcrtomb_s(&m, 0, 2, 'a', state) == EINVAL && *errno_() == EINVAL);
        ready();
        check("character: wcrtomb_s without either measures", wcrtomb_s(&m, 0, 0, 'a', state) == 0 && m == 1);
    }
}

// --------------------------------------------------------------- putenv

static void putenvs(void) {
    int(__cdecl * putenv_)(const char *) = get("_putenv");
    int(__cdecl * putenv_s)(const char *, const char *) = get("_putenv_s");
    char *(__cdecl * getenv_)(const char *) = get("getenv");
    ready();
    check("putenv: a text without =", putenv_("EDGE") == -1 && quiet(EINVAL));
    ready();
    check("putenv: a text without a name", putenv_("=EDGE") == -1 && quiet(EINVAL));
    if (putenv_s) {
        ready();
        check("putenv: a name with = ends there", putenv_s("EDG=E", "1") == 0 && quiet(77));
        check("putenv: and is set", getenv_("EDG") != 0);
        ready();
        check("putenv: an empty name", putenv_s("", "1") == EINVAL && quiet(EINVAL));
    }
}

// --------------------------------------------------------------- cwait

static volatile long waited;
static DWORD __stdcall waits(void *arg) {
    (void)arg;
    intptr_t(__cdecl * cwait)(int *, intptr_t, int) = get("_cwait");
    for (intptr_t h = -2; h <= 0; h++) {
        int code = 55;
        ready();
        if (cwait(&code, h, 0) == -1 && quiet(ECHILD) && code == (legacy && h < 0 ? 55 : -1))
            waited++;
    }
    return 0;
}

static void cwaits(void) {
    waited = 0;
    HANDLE t = CreateThread(0, 0, waits, 0, 0, 0);
    // A wait for the thread itself has no end.
    int ends = WaitForSingleObject(t, 3000) == 0;
    check("cwait: a handle that is no child is ECHILD", ends && waited == 3);
}

static void with(const char *name, HANDLE runtime) {
    dll = name, legacy = name[0] == 'm', module = runtime;
    errno_ = get("_errno");
    void(__cdecl * set_handler)(void *) = get("_set_invalid_parameter_handler");
    if (set_handler && !legacy)
        set_handler(handler);
    environment_at_load();
    handler_order();
    signals();
    thread_holds("thread: _beginthreadex as to the DLL", "thread: which goes with the thread", 1);
    thread_holds("thread: _beginthread as to the DLL", "thread: which goes with this one too", 0);
    strings();
    collations();
    characters();
    putenvs();
    cwaits();
}

void entry(void) {
    // Both at once: what follows may load msvcrt.dll (native run C5).
    dll = "both";
    check("environ: neither runtime is there yet", !GetModuleHandleA("ucrtbase.dll") && !GetModuleHandleA("msvcrt.dll"));
    SetEnvironmentVariableA("EDGEEARLY", "1");
    HANDLE ucrt = LoadLibraryA("ucrtbase.dll"), old = LoadLibraryA("msvcrt.dll");
    SetEnvironmentVariableA("EDGELATE", "1");
    with("ucrtbase.dll", ucrt);
    with("msvcrt.dll", old);
    ExitProcess(failures);
}
