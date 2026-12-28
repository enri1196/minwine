// level: kernel32-only
// cflags: -fno-builtin -Wno-unused-function
//
// The sixteenth round of m11_crt_state_probe (D1464): what was still open of msvcrt.dll, and
// the same of ucrtbase.dll where it has the function. The case of whole strings, temporary
// names, the object of localeconv, __crtLCMapString*, errno after setlocale, _fmode,
// setvbuf, the texts of the _p and _c functions, scans that end early, and which threads
// wait for which. It judges nothing and prints no address.
#define entry probe_entry
#include "m11_crt_state_probe.c"
#undef entry

typedef struct {
    DWORD cb;
    void *a, *desktop, *title;
    DWORD x, y, w, h, cx, cy, fill, flags;
    unsigned short show, cb2;
    void *r2;
    HANDLE in, out, err;
} STARTUPINFOA;
typedef struct {
    HANDLE process, thread;
    DWORD pid, tid;
} PROCESS_INFORMATION;

__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) int __stdcall TerminateProcess(HANDLE, unsigned);
__declspec(dllimport) void __stdcall Sleep(DWORD);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *, const char *,
                                                   STARTUPINFOA *, PROCESS_INFORMATION *);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, void *, void *, DWORD, DWORD *);
__declspec(dllimport) void *__stdcall VirtualAlloc(void *, size_t, DWORD, DWORD);
__declspec(dllimport) int __stdcall VirtualProtect(void *, size_t, DWORD, DWORD *);
__declspec(dllimport) int __stdcall DeleteFileA(const char *);

static int legacy;
static char b[128];
static WCHAR w[128];

static void use(const char *name) {
    dll = name, module = LoadLibraryA(name), legacy = name[0] == 'm';
    F(void *, _set_invalid_parameter_handler, (void *));
    if (_set_invalid_parameter_handler)
        _set_invalid_parameter_handler(nothing);
}

static void seed(void) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    *_errno() = 77, *__doserrno() = 77;
}

/// ` (errno doserrno)` and the end of the line.
static void left(void) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    int e = *_errno();
    DWORD d = *__doserrno();
    say(" ("), number(e), put(' '), number(d), say(")\n");
}

static void units(const WCHAR *at, int n) {
    for (int i = 0; i < n; i++)
        put(' '), unit(at[i]);
}

static void fill(void *at, int n) {
    for (int i = 0; i < n; i++)
        ((char *)at)[i] = '#';
}

// ------------------------------------------------------------- whole strings

static void whole_strings(void) {
    F(const char *, setlocale, (int, const char *));
    F(WCHAR *, _wcsupr, (WCHAR *));
    F(WCHAR *, _wcslwr, (WCHAR *));
    static const WCHAR deseret[] = {0xD801, 0xDC28, 'a', 0xD801, 0xDC00, 'B', 0xD801, 'c', 0};
    static const char *const names[] = {"C", "English_United States.1252"};
    for (int i = 0; i < 2; i++) {
        setlocale(0, names[i]);
        for (int upper = 0; upper < 2; upper++) {
            for (int k = 0; k < 9; k++)
                w[k] = deseret[k];
            (upper ? _wcsupr : _wcslwr)(w);
            say(dll), say(upper ? " _wcsupr" : " _wcslwr"), say(" of pairs in "), say(names[i]), units(w, 9), say("\n");
        }
    }
    setlocale(0, "C");
}

// ------------------------------------------------------------- temporary names

/// A name `_tempnam` gave: which folder is in front, and what is behind the prefix.
static void temporary(const char *tmp, const char *dir, const char *prefix) {
    F(int, _putenv, (const char *));
    F(char *, _tempnam, (const char *, const char *));
    F(void, free, (void *));
    static char set[300] = "TMP=";
    int n = 4;
    for (int i = 0; tmp && tmp[i]; i++)
        set[n++] = tmp[i];
    set[n] = 0;
    _putenv(set);
    for (int times = 0; times < 2; times++) {
        seed();
        char *name = _tempnam(dir, prefix);
        say(dll), say(" _tempnam with TMP "), say(tmp ? tmp : "none"), say(", "), say(dir), say(", "), say(prefix), say(": ");
        if (name) {
            int last = 0, digits = 0, others = 0, i = 0;
            for (int k = 0; name[k]; k++)
                if (name[k] == '\\' || name[k] == '/')
                    last = k + 1;
            show(name, last);
            for (i = 0; prefix && prefix[i] && name[last + i] == prefix[i]; i++)
                put(name[last + i]);
            for (int k = last + i; name[k]; k++)
                (name[k] >= '0' && name[k] <= '9') ? digits++ : others++;
            say(" + "), say(digits ? "digits" : "no digits"), say(others ? " and others" : "");
        } else {
            say("NULL");
        }
        left();
        free(name);
    }
}

static void temporary_names(void) {
    static const char here[] = "C:\\Windows", there[] = "C:\\Windows\\System32", nowhere[] = "C:\\m11 none";
    temporary(here, there, "abc");
    temporary(nowhere, there, "abc");
    temporary(nowhere, nowhere, "abc");
    temporary(here, nowhere, "abc");
    temporary(0, there, "abc");
    temporary(0, nowhere, "abc");
    temporary(0, 0, "abc");
    temporary(here, 0, 0);
    temporary(0, "C:\\Windows\\", "abc");
    temporary(0, "C:/Windows/", "abc");
    temporary("C:\\Windows\\", 0, "a\\b");
    temporary("\"C:\\Windows\"", there, "abcdefghijkl");
    temporary("C:\\Windows;C:\\", there, "abc");
    temporary(0, "", "abc");
}

// ----------------------------------------------------------------- localeconv

typedef struct {
    char *text[10];
    signed char number[8];
} Lconv;

static Lconv *others;

static DWORD __stdcall asks(void *unused) {
    (void)unused;
    F(Lconv *, localeconv, (void));
    others = localeconv();
    return 0;
}

static void conventions(void) {
    F(const char *, setlocale, (int, const char *));
    F(Lconv *, localeconv, (void));
    F(int, __lconv_init, (void));
    F(int, _configthreadlocale, (int));
    Lconv *first = localeconv();
    char *point = first->text[0], *currency = first->text[4];
    setlocale(0, "English_United States.1252");
    Lconv *second = localeconv();
    say(dll), say(" localeconv after setlocale: "), say(first == second ? "the same object" : "another");
    say(", its point "), say(point == second->text[0] ? "the same text" : "another");
    say(", its currency "), say(currency == second->text[4] ? "the same text " : "another "), say(second->text[4]);
    say(", the first object's now "), say(first->text[4]), say("\n");
    WaitForSingleObject(CreateThread(0, 0, asks, 0, 0, 0), 5000);
    say("  in another thread "), say(others == second ? "the same object" : "another"), say("\n");
    setlocale(4, "German_Germany.1252");
    Lconv *third = localeconv();
    say("  after LC_NUMERIC "), say(third == second ? "the same object" : "another"), say(", point "), say(third->text[0]);
    say(", the one before has "), say(second->text[0]), say("\n");
    setlocale(0, "C");
    Lconv *last = localeconv();
    say("  in C again "), say(last == first ? "the first object" : last == third ? "the one before" : "another");
    say(", digits "), number(last->number[0]), say("\n");
    if (__lconv_init) {
        int r = __lconv_init();
        say("  __lconv_init = "), number(r), say(", digits "), number(last->number[0]), say(", localeconv ");
        say(localeconv() == last ? "the same object" : "another"), say(", digits "), number(localeconv()->number[0]);
        setlocale(0, "English_United States.1252");
        say(", in English "), number(localeconv()->number[0]), say("\n");
        setlocale(0, "C");
        say("  and in C "), number(localeconv()->number[0]), say("\n");
    }
    if (_configthreadlocale) {
        _configthreadlocale(1);
        setlocale(0, "English_United States.1252");
        Lconv *own = localeconv();
        WaitForSingleObject(CreateThread(0, 0, asks, 0, 0, 0), 5000);
        say("  a thread's own locale: another thread has "), say(others == own ? "the same object" : "another");
        say(", currency "), say(others->text[4]), say("|"), say(own->text[4]), say("\n");
        _configthreadlocale(2);
    }
}

// ----------------------------------------------------------------- mapped text

static void mapped(int how) {
    F(int, __crtLCMapStringW, (const void *, DWORD, const WCHAR *, int, WCHAR *, int));
    F(int, __crtLCMapStringA, (void *, const void *, DWORD, const char *, int, char *, int, int, int));
    static const WCHAR in[] = {'a', 'B', 0xE4, 0}, us[] = {'e', 'n', '-', 'U', 'S', 0}, none[] = {0};
    static const void *const locales[] = {0, none, us, (void *)0x409, (void *)0x400, "en-US"};
    fill(w, 32), fill(b, 32), seed();
    int r = how < 8 ? __crtLCMapStringW(locales[how], 0x200, in, 4, w, 8)
                    : __crtLCMapStringA(0, locales[how - 8], 0x200, "aB\xe4", 4, b, 8, 1252, 1);
    say(" = "), number(r), say(how < 8 ? "" : " "), how < 8 ? units(w, 5) : show(b, 5);
    left();
    ExitProcess(3);
}

// -------------------------------------------------------------------- numbers

static void errno_of_locales(void) {
    F(const char *, setlocale, (int, const char *));
    F(void *, _create_locale, (int, const char *));
    static const char *const names[] = {"C", "English_United States.1252", "English_United States.1252", "English_United States.437",
        "English_United States.1252", "English", "English", "German", "C", "German", ".1252", ".1252", ".437", ".437", "nowhere", "German",
        "", "", "C", "C", "", "LC_CTYPE=C", "LC_COLLATE=C;LC_CTYPE=German;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=C"};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        seed();
        const char *r = setlocale(0, names[i]);
        say(dll), say(" setlocale "), say(names[i]), say(r ? " done" : " NULL"), left();
    }
    setlocale(0, "C");
    for (int i = 0; i < 8; i++) {
        seed();
        void *r = _create_locale(0, names[i]);
        say(dll), say(" _create_locale "), say(names[i]), say(r ? " done" : " NULL"), left();
    }
}

static void numbers(void) {
    static const char *const names[] = {"_atoi_l", "_atol_l", "atoi", "atol"}, *const wide[] = {"_wtoi_l", "_wtol_l", "_wtoi", "_wtol"};
    static const char *const texts[] = {0, "", "4294967296", "-4294967296", "2147483648", "-2147483649", " +7x"};
    for (int i = 0; i < 4; i++)
        for (int k = 0; k < 7; k++) {
            int(__cdecl * narrow)(const char *, void *) = find(names[i]);
            int(__cdecl * wider)(const WCHAR *, void *) = find(wide[i]);
            int n = 0;
            do
                w[n] = texts[k] ? texts[k][n] : 0;
            while (w[n++]);
            say(dll), put(' '), say(names[i]), put(' '), say(texts[k]);
            if (narrow)
                seed(), say(" = "), number(narrow(texts[k], 0)), left();
            if (wider)
                seed(), say("  wide = "), number(wider(texts[k] ? w : 0, 0)), left();
        }
}

// ----------------------------------------------------------- streams and files

static void buffers(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, setvbuf, (void *, char *, int, size_t));
    F(int, fputs, (const char *, void *));
    static const char *const modes[] = {"rww", "rbw", "wbw", "rwt", "rtw", "wtw", "abw", "awb", "rw+", "ww+", "aw+", "r+w", "w+w",
                                        "rbwb", "rwbw", "wwb", "rr", "aa", "ra", "wa", "ar"};
    if (legacy) {
        int *fmode = find("_fmode");
        say("_fmode at the start "), number(*fmode), say("\n");
        void *f = fopen("m11_crt_state_probe.tmp", "w");
        for (int size = 0; size < 12; size++) {
            seed();
            int r = setvbuf(f, b, 0, (size_t)size);
            say("setvbuf of "), number(size), say(" = "), number(r), say(", its size "),
                number(*(int *)((char *)f + (sizeof(void *) == 8 ? 36 : 24))), left();
        }
        fclose(f);
    }
    for (int i = 0; i < (int)(sizeof modes / sizeof *modes); i++) {
        fclose(fopen("m11_crt_state_probe.tmp", "w"));
        seed();
        void *f = fopen("m11_crt_state_probe.tmp", modes[i]);
        say(dll), say(" fopen "), say(modes[i]), say(f ? " done" : " NULL"), left();
        if (f) {
            seed();
            int r = fputs("a\nb", f);
            say("  fputs = "), number(r), left();
            fclose(f);
        }
    }
    DeleteFileA("m11_crt_state_probe.tmp");
    F(char *, _getdcwd, (int, char *, int));
    for (int size = -1; size < 3; size++) {
        seed();
        char *r = _getdcwd(0, b, size);
        say(dll), say(" _getdcwd in "), number(size), say(r ? " done" : " NULL"), left();
    }
}

static void texts_of_p(void) {
    F(int, _sprintf_p_l, (char *, size_t, const char *, void *, ...));
    F(int, _swprintf_p_l, (WCHAR *, size_t, const WCHAR *, void *, ...));
    F(int, _snprintf_c, (char *, size_t, const char *, ...));
    F(int, _swprintf_c, (WCHAR *, size_t, const WCHAR *, ...));
    F(int, _scprintf_p_l, (const char *, void *, ...));
    static const WCHAR both[] = {'%', '2', '$', 's', '%', '1', '$', 's', 0}, plain[] = {'%', 's', '%', 's', 0};
    static const WCHAR ab[] = {'a', 'b', 0}, cd[] = {'c', 'd', 0};
    for (int size = 0; size < 7; size++) {
        fill(b, 16), seed();
        int r = _sprintf_p_l(b, (size_t)size, "%2$s%1$s", 0, "ab", "cd");
        say("_sprintf_p_l in "), number(size), say(" = "), number(r), put(' '), show(b, 7), left();
        fill(b, 16), seed();
        r = _sprintf_p_l(b, (size_t)size, "%s%s", 0, "ab", "cd");
        say("  without positions = "), number(r), put(' '), show(b, 7), left();
        fill(b, 16), seed();
        r = _snprintf_c(b, (size_t)size, "%s%s", "ab", "cd");
        say("_snprintf_c in "), number(size), say(" = "), number(r), put(' '), show(b, 7), left();
        fill(w, 32), seed();
        r = _swprintf_p_l(w, (size_t)size, both, 0, ab, cd);
        say("_swprintf_p_l in "), number(size), say(" = "), number(r), units(w, 7), left();
        fill(w, 32), seed();
        r = _swprintf_c(w, (size_t)size, plain, ab, cd);
        say("_swprintf_c in "), number(size), say(" = "), number(r), units(w, 7), left();
    }
    static const char *const formats[] = {"%2$s", "%1$s%s", "%s%1$s", "%1$s%3$s", "%0$s", "%100$s", "%101$s", "%1$%",
                                          "%1$", "%1$s%1$s", "%1$n", "%2$.3s%1$s"};
    for (int i = 0; i < (int)(sizeof formats / sizeof *formats); i++) {
        fill(b, 16), seed();
        int r = _sprintf_p_l(b, 16, formats[i], 0, "ab", "cdef", "gh");
        say("_sprintf_p_l "), say(formats[i]), say(" = "), number(r), put(' '), show(b, 9), left();
        seed(), say("  its length "), number(_scprintf_p_l(formats[i], 0, "ab", "cdef", "gh")), left();
    }
    fill(b, 32), seed();
    int r = _sprintf_p_l(b, 32, "%1$d%1$s", 0, "ab");
    say("_sprintf_p_l one argument as two types "), say(r > 0 ? "succeeds" : r ? "fails" : "is 0"), left();
    fill(b, 16), seed();
    r = _sprintf_p_l(b, 16, "%1$*2$s", 0, "ab", 5);
    say("_sprintf_p_l width of another argument = "), number(r), put(' '), show(b, 9), left();
    fill(b, 16), seed();
    r = _sprintf_p_l(b, 16, "%2$.*1$s", 0, 2, "abcd");
    say("_sprintf_p_l precision of another argument = "), number(r), put(' '), show(b, 9), left();
}

static void scans(void) {
    F(int, sscanf, (const char *, const char *, ...));
    F(int, sprintf, (char *, const char *, ...));
    static const char *const kinds[] = {"%n", "%hn", "%hhn", "%ln", "%lln", "%I64n", "%*n", "%d%n", "%d%hn", "%d%lln", " %n", "x%n"};
    for (int i = 0; i < (int)(sizeof kinds / sizeof *kinds); i++)
        for (int k = 0; k < 2; k++) {
            fill(b, 16), seed();
            int r = i < 7 || i > 9 ? sscanf(k ? "12" : "", kinds[i], b) : sscanf(k ? "12" : "", kinds[i], b + 8, b);
            say("sscanf "), say(kinds[i]), say(k ? " of 12 = " : " of nothing = "), number(r);
            for (int j = 0; j < 9; j++)
                put(' '), number((unsigned char)b[j]);
            left();
        }
    static const char *const forms[] = {"%020a", "%-20a|", "%+a", "%#a", "%020.3a", "%020f", "%020e", "%020g", "%+020f", "% 020a", "%.0a", "%#.0a", "%20.15a"};
    static double values[3] = {0, -1.5, 0};
    values[0] = 1e300, values[0] *= 1e300, values[2] = values[0] - values[0];
    for (int i = 0; i < (int)(sizeof forms / sizeof *forms); i++)
        for (int k = 0; k < 3; k++) {
            int r = sprintf(b, forms[i], values[k]);
            say("sprintf "), say(forms[i]), say(" = "), number(r), put(' '), say(b), say("\n");
        }
}

// ------------------------------------------------------------- waiting threads

static HANDLE went[3];
static void *blocked;
static int pipe_[2];

static DWORD __stdcall waits_for_input(void *unused) {
    (void)unused;
    F(int, fgetc, (void *));
    fgetc(blocked);
    return 0;
}
static DWORD __stdcall flushes(void *unused) {
    (void)unused;
    F(int, fflush, (void *));
    fflush(0);
    return 0;
}
static DWORD __stdcall opens(void *unused) {
    (void)unused;
    F(void *, fopen, (const char *, const char *));
    fopen("NUL", "r");
    return 0;
}

/// A thread waits for input in one stream; another flushes every stream, and a third opens one.
static void waiting_streams(void) {
    F(int, _pipe, (int *, unsigned, int));
    F(void *, _fdopen, (int, const char *));
    F(int, _write, (int, const void *, unsigned));
    _pipe(pipe_, 512, 0x8000);
    blocked = _fdopen(pipe_[0], "r");
    went[0] = CreateThread(0, 0, waits_for_input, 0, 0, 0);
    Sleep(200);
    went[1] = CreateThread(0, 0, flushes, 0, 0, 0);
    Sleep(200);
    went[2] = CreateThread(0, 0, opens, 0, 0, 0);
    int flushed = WaitForSingleObject(went[1], 1000) == 0, open = WaitForSingleObject(went[2], 1000) == 0;
    say(dll), say(" beside a stream that waits for input: fflush(NULL) "), say(flushed ? "ends" : "waits");
    say(", fopen "), say(open ? "ends" : "waits");
    _write(pipe_[1], "x\n", 2);
    int all = 1;
    for (int i = 0; i < 3; i++)
        all &= WaitForSingleObject(went[i], 2000) == 0;
    say(", after it "), say(all ? "all end" : "some wait"), say("\n");
}

typedef int(__cdecl *Function)(void);
static void *(__cdecl *onexit_)(Function);
static int(__cdecl *crt_atexit)(Function);

static void registers(Function f) { onexit_ ? (void)onexit_(f) : (void)crt_atexit(f); }
static int __cdecl late(void) { return say("  the late one runs\n"), 0; }
static DWORD __stdcall registers_late(void *unused) {
    (void)unused;
    registers(late);
    say("  registered\n");
    return 0;
}
static int __cdecl waits(void) {
    HANDLE t = CreateThread(0, 0, registers_late, 0, 0, 0);
    say(WaitForSingleObject(t, 1000) == 0 ? "  atexit in another thread ends\n" : "  atexit in another thread waits\n");
    return 0;
}

/// An exit function waits for a thread that registers another.
static void waiting_exit(int how) {
    F(void, _cexit, (void));
    F(void, exit, (int));
    onexit_ = find("_onexit"), crt_atexit = find("_crt_atexit");
    registers(waits);
    say(dll), say(how ? " exit:\n" : " _cexit:\n");
    if (!how) {
        _cexit();
        Sleep(200);
        say("  _cexit is done\n");
        _cexit();
        ExitProcess(6);
    }
    exit(5);
}

static void handlers(void) {
    F(void *, _get_terminate, (void));
    F(void *, _get_unexpected, (void));
    void *t = _get_terminate(), *u = _get_unexpected();
    say(dll), say(" _get_terminate at the start "), say(t ? "a function" : "NULL"), say(t && t == find("abort") ? ", abort" : "");
    say(t && t == find(legacy ? "?terminate@@YAXXZ" : "terminate") ? ", terminate" : "");
    say(", _get_unexpected "), say(u ? "a function" : "NULL"), say("\n");
}

/// Whether writing the same letters again needs a page that can be written.
static void read_only(int how) {
    F(WCHAR *, _wcsupr, (WCHAR *));
    F(char *, _strupr, (char *));
    F(char *, _strrev, (char *));
    F(char *, _strset, (char *, int));
    DWORD old;
    WCHAR *page = VirtualAlloc(0, 4096, 0x3000, 4);
    if (how == 0)
        page[0] = 'A', page[1] = '1';
    else
        ((char *)page)[0] = 'A';
    VirtualProtect(page, 4096, 2, &old);
    how == 0 ? (void)_wcsupr(page) : how == 1 ? (void)_strupr((char *)page) : how == 2 ? (void)_strrev((char *)page) : (void)_strset((char *)page, 'A');
    say(" done\n");
    ExitProcess(3);
}

/// This program again, for one thing that may end it.
static void child(char what, int how) {
    char self[512], line[600];
    int n = 0;
    GetModuleFileNameA(0, self, sizeof self);
    line[n++] = '"';
    for (int i = 0; self[i]; i++)
        line[n++] = self[i];
    line[n++] = '"', line[n++] = ' ', line[n++] = '-', line[n++] = legacy ? 'm' : 'u', line[n++] = what, line[n++] = (char)('a' + how), line[n] = 0;
    STARTUPINFOA si = {0};
    PROCESS_INFORMATION pi = {0};
    si.cb = sizeof si;
    say(dll), put(' '), put(what), number(how), flush();
    if (!CreateProcessA(self, line, 0, 0, 1, 0, 0, 0, &si, &pi)) {
        say(" no process\n");
        return;
    }
    DWORD code = 1001;
    if (WaitForSingleObject(pi.process, 10000))
        TerminateProcess(pi.process, 1002), WaitForSingleObject(pi.process, 5000);
    GetExitCodeProcess(pi.process, &code);
    CloseHandle(pi.process), CloseHandle(pi.thread);
    say("  ends with "), number((int)code), say("\n");
}

#ifndef LAST_ENTRY
#define LAST_ENTRY entry
#endif
void LAST_ENTRY(void) {
    const char *line = GetCommandLineA();
    int n = 0;
    while (line[n])
        n++;
    if (n > 5 && line[n - 4] == '-' && line[n - 5] == ' ') {
        int how = line[n - 1] - 'a';
        use(line[n - 3] == 'm' ? "msvcrt.dll" : "ucrtbase.dll");
        if (line[n - 2] == 'L')
            mapped(how);
        if (line[n - 2] == 'R')
            read_only(how);
        if (line[n - 2] == 'E')
            waiting_exit(how);
        if (line[n - 2] == 'S') {
            waiting_streams();
            ExitProcess(4);
        }
        ExitProcess(1);
    }
    static const char *const dlls[] = {"msvcrt.dll", "ucrtbase.dll"};
    for (int i = 0; i < 2; i++) {
        use(dlls[i]);
        handlers();
        buffers();
        conventions();
        whole_strings();
        temporary_names();
        errno_of_locales();
        numbers();
        if (legacy) {
            texts_of_p();
            scans();
            for (int k = 0; k < 6; k++)
                child('L', k), child('L', 8 + k);
        }
        for (int k = 0; k < 4; k++)
            child('R', k);
        child('E', 0), child('E', 1), child('S', 0);
    }
    ExitProcess(0);
}
