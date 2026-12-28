// level: kernel32-only
// cflags: -fno-builtin
//
// What the typed rework repaired in the C runtime's files, streams, locale, times and
// exit (D1463, D1465), each line as native runs C8 and C11 to C28
// (docs/m11-evidence/typed/) have it. The program checks itself: one line for each thing, and the number of
// those that are wrong as the exit code. An exit case and the process without
// standard handles are children of it.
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

__declspec(dllimport) HANDLE __stdcall CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
__declspec(dllimport) int __stdcall ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
__declspec(dllimport) int __stdcall DeleteFileA(const char *);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) int __stdcall TerminateProcess(HANDLE, unsigned);
__declspec(dllimport) int __stdcall SetStdHandle(DWORD, HANDLE);
__declspec(dllimport) void __stdcall Sleep(DWORD);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *, const char *,
                                                   STARTUPINFOA *, PROCESS_INFORMATION *);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, void *, void *, DWORD, DWORD *);

__declspec(dllimport) HANDLE __stdcall CreateEventA(void *, int, int, const char *);
__declspec(dllimport) int __stdcall SetEvent(HANDLE);
__declspec(dllimport) int __stdcall GetExitCodeThread(HANDLE, DWORD *);

static int wrong;

static void check(const char *what, int ok) {
    say(what), say(ok ? ": ok\n" : ": WRONG\n");
    wrong += !ok;
    flush();
}

static int same(const char *a, const char *b) {
    if (!a || !b)
        return a == b;
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

/// The handler: how often it ran, and what `errno` was there.
static int calls, seen;

static void __cdecl counting(const WCHAR *a, const WCHAR *b, const WCHAR *c, unsigned d, intptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    F(int *, _errno, (void));
    calls++;
    seen = *_errno();
}

/// Before a call: `errno`, `_doserrno` and the count are something to see change.
static void seed(void) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    *_errno() = 77, *__doserrno() = 77, calls = 0, seen = -1;
}

/// After it: these are what it left.
static int left(int errno_, DWORD dos, int handler) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    return *_errno() == errno_ && *__doserrno() == dos && calls == handler;
}

static const char file[] = "m11_crt_repairs.tmp";

static void make(const char *data, int n) {
    DWORD done;
    HANDLE h = CreateFileA(file, 0x40000000, 7, 0, 2, 0, 0);
    WriteFile(h, data, (DWORD)n, &done, 0);
    CloseHandle(h);
}

static int holds(const char *data, int n) {
    char b[64];
    DWORD got = 0;
    HANDLE h = CreateFileA(file, 0x80000000, 7, 0, 3, 0, 0);
    ReadFile(h, b, sizeof b, &got, 0);
    CloseHandle(h);
    int ok = got == (DWORD)n;
    for (int i = 0; ok && i < n; i++)
        ok = b[i] == data[i];
    return ok;
}

static void *stream(int i) {
    F(void *, __acrt_iob_func, (unsigned));
    return __acrt_iob_func((unsigned)i);
}

// --------------------------------------------------------------------- arguments

static void bad_arguments(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, _read, (int, void *, unsigned));
    F(int, _unlink, (const char *));
    F(int, _mkdir, (const char *));
    F(int, rename, (const char *, const char *));
    F(int, _isatty, (int));
    F(long, _lseek, (int, long, int));
    F(int, _stat64, (const char *, void *));
    char b[256];
    seed();
    void *f = fopen(0, "r");
    check("fopen(NULL) sets errno before the handler", !f && calls == 1 && seen == 22 && left(22, 77, 1));
    seed();
    check("_read(99) sets errno before the handler", _read(99, b, 1) == -1 && seen == 9 && left(9, 0, 1));
    seed();
    check("_unlink(NULL) finds no path", _unlink(0) == -1 && left(2, 3, 0));
    seed();
    check("rename(NULL) finds no path", rename(0, "x") != 0 && left(2, 3, 0));
    seed();
    int made = _mkdir(0);
    check("_mkdir(NULL) finds no path", made == -1 && left(2, 3, 0));
    seed();
    check("_isatty(99)", _isatty(99) == 0 && left(9, 77, 1));
    int fd;
    {
        F(int, _open, (const char *, int, int));
        make("abc", 3);
        fd = _open(file, 0x8000, 0);
    }
    seed();
    check("_lseek from nowhere", _lseek(fd, 0, 5) == -1 && left(22, 87, 0));
    {
        F(int, _close, (int));
        _close(fd);
    }
    for (int i = 0; i < 256; i++)
        b[i] = (char)0xCC;
    _stat64("m11_crt_repairs.none", b);
    check("_stat64 of a missing file clears the structure", b[0] == 0 && b[16] == 0 && b[40] == 0);
    seed();
    f = fopen(file, "rbb");
    check("fopen(\"rbb\")", !f && left(22, 77, 1));
}

// ------------------------------------------------------------------------ streams

static void streams(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, fopen_s, (void **, const char *, const char *));
    F(int, fclose, (void *));
    F(int, _open, (const char *, int, int));
    F(int, _write, (int, const void *, unsigned));
    F(int, _close, (int));
    F(int, _dup, (int));
    F(int, _dup2, (int, int));
    F(int, _isatty, (int));
    F(int, _fileno, (void *));
    F(int, fgetc, (void *));
    F(int, fputc, (int, void *));
    F(int, feof, (void *));
    F(intptr_t, _get_osfhandle, (int));
    F(void, _set_app_type, (int));
    void *f = fopen("NUL", "r+");
    check("fopen(\"NUL\") is a device", f && _isatty(_fileno(f)) == 64);
    fclose(f);
    make("ab", 2);
    f = fopen(file, "r");
    fgetc(f), fgetc(f);
    int end = fgetc(f);
    int fd = _open(file, 0x8009, 0);
    _write(fd, "cd", 2);
    _close(fd);
    check("a file that grew is read on", end == -1 && feof(f) && fgetc(f) == 'c');
    fclose(f);
    make("ab\x1a", 3);
    f = fopen(file, "a+");
    fputc('c', f);
    fclose(f);
    check("fopen(\"a+\") takes the Ctrl+Z from the end", holds("abc", 3));
    fopen_s(&f, file, "w");
    HANDLE h = CreateFileA(file, 0x40000000, 7, 0, 3, 0, 0);
    check("fopen_s lets nobody else write", h == (HANDLE)-1);
    fclose(f);
    // The standard output of a console program is its descriptor 1.
    HANDLE was = GetStdHandle((DWORD)-11);
    _set_app_type(1);
    int kept = _dup(1);
    fd = _open(file, 0x8002, 0);
    _dup2(fd, 1);
    int its = GetStdHandle((DWORD)-11) == (HANDLE)_get_osfhandle(1) && GetStdHandle((DWORD)-11) != was;
    _close(1);
    int none = GetStdHandle((DWORD)-11) == 0;
    _dup2(kept, 1);
    SetStdHandle((DWORD)-11, was);
    _close(kept), _close(fd);
    _set_app_type(0);
    check("_dup2 changes a console program's standard output", its);
    check("_close leaves it none", none);
}

// ------------------------------------------------------------------------- locales

static void more_locales(void) {
    F(const char *, setlocale, (int, const char *));
    F(unsigned, ___lc_codepage_func, (void));
    F(int, _configthreadlocale, (int));
    F(WCHAR, towupper, (WCHAR));
    F(WCHAR *, _wcsupr, (WCHAR *));
    F(double, _dpoly, (double, const double *, int));
    static const char *const kept[] = {"en-US.UTF-8", "en-us.utf8", "en_US", "en"};
    int ok = 1;
    for (int i = 0; i < 4; i++) {
        const char *set = setlocale(0, kept[i]);
        ok &= same(set, kept[i]) && same(setlocale(0, 0), kept[i]) && same(setlocale(5, 0), kept[i]);
        ok &= ___lc_codepage_func() == (i < 2 ? 65001u : 1252u);
    }
    check("setlocale keeps en-US.UTF-8 and its like as written", ok);
    ok = same(setlocale(0, "english.utf-8"), "English_United States.utf8");
    ok &= same(setlocale(0, "American"), "English_United States.1252");
    ok &= same(setlocale(0, ".OCP"), "English_United States.437") && ___lc_codepage_func() == 437;
    check("setlocale gives the long names", ok);
    check("setlocale(\"nowhere\") leaves the locale", !setlocale(0, "nowhere") && ___lc_codepage_func() == 437);
    setlocale(0, "C");
    static const char mixed[] = "LC_COLLATE=C;LC_CTYPE=en-US.UTF-8;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=C";
    ok = same(setlocale(0, "LC_NOTHING=x;LC_CTYPE=en-US.UTF-8;"), mixed) && same(setlocale(0, mixed), mixed);
    check("setlocale takes a list", ok && ___lc_codepage_func() == 65001);
    setlocale(0, "English_United States.1252");
    WCHAR text_[] = {0xFF, 0x131, 0x17F, 0xB5, 0xE9, 0};
    _wcsupr(text_);
    ok = text_[0] == 0x178 && text_[1] == 0x131 && text_[2] == 0x17F && text_[3] == 0xB5 && text_[4] == 0xC9;
    check("_wcsupr by Windows' table", ok);
    check("towupper(U+00FF)", towupper(0xFF) == 0x9F && towupper(0x131) == 0x131);
    // A thread's own locale, and a polynomial of a high degree beside it.
    setlocale(0, "C");
    _configthreadlocale(1);
    setlocale(0, "English_United States.1252");
    static double ones[4096];
    for (int i = 0; i < 4096; i++)
        ones[i] = 1;
    _dpoly(0.5, ones, 4095);
    check("_dpoly leaves the thread's locale", ___lc_codepage_func() == 1252);
    _configthreadlocale(2);
    check("the program's locale is its own", ___lc_codepage_func() == 0);
}

// --------------------------------------------------------------------------- times

static void times(void) {
    F(void *, _gmtime64, (const long long *));
    F(void *, _localtime64, (const long long *));
    F(int, _gcvt_s, (char *, size_t, double, int));
    F(double, remquo, (double, double, int *));
    long long t = -43200, before = -43201, last = 32536850399, after = 32536850400;
    check("_gmtime64 half a day before 1970", _gmtime64(&t) && !_gmtime64(&before));
    check("_gmtime64 of its last time", _gmtime64(&last) && !_gmtime64(&after));
    seed();
    check("_localtime64(-1) calls no handler", !_localtime64(&before) && left(22, 77, 0));
    char b[16];
    check("_gcvt_s in just enough", _gcvt_s(b, 8, 123.456, 6) == 0 && same(b, "123.456"));
    seed();
    check("remquo without a quotient", remquo(5, 3, 0) == -1 && left(77, 77, 0));
}

// ----------------------------------------------------------------------- the end

static int(__cdecl *register_)(void(__cdecl *)(void));
static void(__cdecl *exit_)(int);
static void(__cdecl *exit_now)(int);
static HANDLE pipe_;

/// One letter for each function that ran, in the child's own file.
static void letter(char c) {
    DWORD done;
    WriteFile(pipe_, &c, 1, &done, 0);
}

static void __cdecl first(void) { letter('a'); }
static void __cdecl again(void) { letter('b'), exit_(7); }
static void __cdecl third(void) { letter('c'); }
static void __cdecl slow(void) { letter('('), Sleep(500), letter(')'); }

static DWORD __stdcall ends_now(void *unused) {
    (void)unused;
    Sleep(150);
    letter('!');
    exit_now(9);
    return 0;
}

static HANDLE loader_;

/// Has the loader's lock, as a thread in a DllMain, while the process ends.
static DWORD __stdcall in_a_dll(void *unused) {
    (void)unused;
    __UINTPTR_TYPE__ cookie = 0;
    module = LoadLibraryA("ntdll.dll");
    long(__stdcall *LdrLockLoaderLock)(DWORD, DWORD *, size_t *) = find("LdrLockLoaderLock");
    long(__stdcall *LdrUnlockLoaderLock)(DWORD, size_t) = find("LdrUnlockLoaderLock");
    LdrLockLoaderLock(0, 0, &cookie);
    SetEvent(loader_);
    Sleep(300);
    register_(third);
    LdrUnlockLoaderLock(0, cookie);
    return 0;
}

static void ends(int which) {
    register_ = find("_crt_atexit"), exit_ = find("exit"), exit_now = find("_exit");
    pipe_ = CreateFileA(file, 0x40000000, 7, 0, 2, 0, 0);
    if (which == 2) {
        loader_ = CreateEventA(0, 0, 0, 0);
        CreateThread(0, 0, in_a_dll, 0, 0, 0);
        WaitForSingleObject(loader_, 5000);
        exit_(5);
    }
    register_(first), register_(which ? slow : again), register_(third);
    if (which)
        CreateThread(0, 0, ends_now, 0, 0, 0);
    exit_(5);
}

// ------------------------------------------------------------ what C13 answered

static void make_keep(char *b) {
    for (int i = 0; i < 5; i++)
        b[i] = "keep"[i];
}

static int is(const char *b, const char *want, int n) {
    int i = 0;
    while (i < n && b[i] == want[i])
        i++;
    return i == n;
}

static int scan(const char *in, size_t n, const char *format, ...) {
    F(int, __stdio_common_vsscanf, (unsigned long long, const char *, size_t, const char *, void *, __builtin_va_list));
    __builtin_va_list ap;
    __builtin_va_start(ap, format);
    int r = __stdio_common_vsscanf(1, in, n, format, 0, ap);
    __builtin_va_end(ap);
    return r;
}

static void short_buffers(void) {
    F(int, strcpy_s, (char *, size_t, const char *));
    F(int, strncpy_s, (char *, size_t, const char *, size_t));
    F(int, strcat_s, (char *, size_t, const char *));
    F(int, strncat_s, (char *, size_t, const char *, size_t));
    F(int, strerror_s, (char *, size_t, int));
    F(char *, _itoa, (int, char *, int));
    char b[16] = "keeper";
    seed();
    check("strcat_s clears a string without an end", strcat_s(b, 4, "x") == 22 && left(22, 77, 1) && is(b, "\0eeper", 6));
    make_keep(b), seed();
    check("strncat_s of NULL clears", strncat_s(b, 10, 0, 1) == 22 && left(22, 77, 1) && is(b, "\0eep", 4));
    make_keep(b), seed();
    check("strncat_s of none of NULL", strncat_s(b, 10, 0, 0) == 0 && left(77, 77, 0) && is(b, "keep", 5));
    seed();
    check("strncpy_s of none of NULL", strncpy_s(b, 10, 0, 0) == 0 && left(77, 77, 0) && !b[0]);
    make_keep(b), seed();
    check("strcpy_s leaves what fitted", strcpy_s(b, 3, "xyz") == 34 && left(34, 77, 1) && is(b, "\0yzp", 4));
    make_keep(b), seed();
    check("strerror_s cuts without an error", strerror_s(b, 8, 2) == 0 && left(77, 77, 0) && is(b, "No such", 8));
    make_keep(b), seed();
    check("a secure scan of a word into 4", scan("toolong 7", (size_t)-1, "%s", b, (void *)4) == 0 && left(12, 77, 0) &&
                                                is(b, "\0oop", 5));
    seed();
    check("a scan of nothing", scan("12", 0, "%s", b, (void *)4) == -1 && left(77, 77, 0));
    seed();
    check("_itoa in radix 37", _itoa(36 * 37 + 10, b, 37) == b && left(77, 77, 0) && is(b, "{a", 3));
}

static void characters(void) {
    F(const char *, setlocale, (int, const char *));
    F(int, toupper, (int));
    F(WCHAR, towupper, (WCHAR));
    F(const unsigned short *, __pctype_func, (void));
    F(size_t, _mbstrlen, (const char *));
    F(int, strcoll, (const char *, const char *));
    F(WCHAR **, ___lc_locale_name_func, (void));
    check("the class of A in C", __pctype_func()['A'] == 0x81);
    setlocale(0, ".437");
    check("bytes of page 437 without a capital", toupper(0x83) == 'A' && toupper(0x81) == 0x9A);
    check("towupper by page 437's bytes", towupper(0xE5) == 0xE4 && towupper(0xE1) == 0xE1);
    setlocale(0, ".UTF-8");
    check("lead bytes of UTF-8", __pctype_func()[0xC2] == 0x8000 && !__pctype_func()[0xC1] && __pctype_func()['A'] == 0x381);
    check("_mbstrlen in UTF-8", _mbstrlen("h\xc3\xa9\xe2\x82\xac") == 4);
    seed();
    check("strcoll of no text", strcoll("\x80", "a") == 0x7fffffff && left(22, 77, 0));
    setlocale(0, "en-us.utf-8");
    const WCHAR *w = ___lc_locale_name_func()[2];
    check("the locale's Windows name", w && w[3] == 'u' && w[4] == 's' && !w[5]);
    static char long_name[600];
    int n = 0;
    for (const char *s = "LC_NOTHING="; *s; s++)
        long_name[n++] = *s;
    while (n < 500)
        long_name[n++] = 'x';
    for (const char *s = ";LC_CTYPE=C"; *s; s++)
        long_name[n++] = *s;
    check("setlocale of a long text", setlocale(0, long_name) != 0);
    setlocale(0, "C");
}

static void closed_behind(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, fgetc, (void *));
    F(int, _fileno, (void *));
    F(int, _close, (int));
    F(int, _setmaxstdio, (int));
    F(int, _getmaxstdio, (void));
    F(long long, _mkgmtime64, (int *));
    make("abc", 3);
    void *f = fopen(file, "rNN");
    check("fopen(\"rNN\")", f != 0);
    if (f)
        fclose(f);
    f = fopen(file, "r");
    _close(_fileno(f));
    seed();
    check("fgetc of a stream whose descriptor is closed", fgetc(f) == -1 && left(9, 0, 1));
    seed();
    check("fclose of it", fclose(f) == -1 && left(9, 0, 1));
    check("_setmaxstdio(8192)", _setmaxstdio(8192) == 8192 && _getmaxstdio() == 8192);
    check("_setmaxstdio(3)", _setmaxstdio(3) == 3 && _setmaxstdio(2) == -1 && _setmaxstdio(512) == 512);
    int tm[9] = {59, 59, 23, 31, 11, 69, 0, 0, 0};
    seed();
    check("_mkgmtime64 of 1969's last second", _mkgmtime64(tm) == -1 && left(77, 77, 0) && tm[6] == 4 && tm[7] == 364);
    int far[9] = {0, 0, 0, 1, 14, 1102, 0, 0, 0}, farther[9] = {0, 0, 0, 1, 14, 2000, 0, 0, 0};
    seed();
    check("_mkgmtime64 out of range has the month", _mkgmtime64(far) == -1 && left(22, 77, 0) && far[4] == 2);
    check("but not of a year far out of range", _mkgmtime64(farther) == -1 && farther[4] == 14);
}

// ------------------------------------------------------------ what C14 answered

typedef struct {
    char *text[10], chars[8];
} LCONV;

static int secure_file_scan(void *f, const char *format, ...) {
    F(int, __stdio_common_vfscanf, (unsigned long long, void *, const char *, void *, __builtin_va_list));
    __builtin_va_list ap;
    __builtin_va_start(ap, format);
    int r = __stdio_common_vfscanf(1, f, format, 0, ap);
    __builtin_va_end(ap);
    return r;
}

static void conventions(void) {
    F(const char *, setlocale, (int, const char *));
    F(LCONV *, localeconv, (void));
    F(size_t, mbstowcs, (WCHAR *, const char *, size_t));
    F(size_t, wcstombs, (char *, const WCHAR *, size_t));
    F(size_t, _mbstrnlen, (const char *, size_t));
    F(WCHAR **, ___lc_locale_name_func, (void));
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, fgetc, (void *));
    setlocale(0, "C");
    LCONV *c = localeconv();
    setlocale(2, ".1252"), setlocale(5, ".1252");
    check("localeconv keeps its object for characters and times", localeconv() == c);
    setlocale(4, ".1252");
    LCONV *numbers = localeconv();
    check("other numbers are another object", numbers != c && same(numbers->text[1], ",") && same(c->text[1], ""));
    setlocale(3, ".1252");
    LCONV *money = localeconv();
    check("other money is another object", money != numbers && money->chars[1] == 2 && same(money->text[4], "$"));
    money->chars[1] = 5;
    setlocale(0, ".1252");
    check("the same conventions leave what a program wrote", localeconv() == money && money->chars[1] == 5);
    setlocale(0, "C");
    check("\"C\" has its first object again", localeconv() == c && c->chars[1] == 127);
    WCHAR w[4] = {0};
    char b[4] = {0};
    size_t more = (size_t)0x7fffffff + 1;
    seed();
    check("mbstowcs and wcstombs of any count",
          mbstowcs(w, "A", more) == 1 && w[0] == 'A' && wcstombs(b, L"A", (size_t)-1) == 1 && left(77, 77, 0));
    check("mbstowcs and wcstombs of no text and no room", !mbstowcs(w, 0, 0) && !wcstombs(b, 0, 0) && left(77, 77, 0));
    setlocale(0, ".1252");
    seed();
    check("mbstowcs of too many by a code page", mbstowcs(w, "A", more) == (size_t)-1 && left(42, 77, 0));
    setlocale(0, ".UTF-8");
    static const char text_[] = "h\xc3\xa9z";
    check("_mbstrnlen up to a character's end", _mbstrnlen(text_, 1) == 1 && _mbstrnlen(text_, 3) == 3);
    seed();
    check("_mbstrnlen into a character", _mbstrnlen(text_, 2) == (size_t)-1 && left(42, 77, 0));
    check("_mbstrnlen up to nothing", _mbstrnlen(text_, 0) == (size_t)-1);
    check("the name of .UTF-8", ___lc_locale_name_func()[2][2] == '-');
    setlocale(0, "american.utf8");
    check("american.utf8 after it is the same locale", ___lc_locale_name_func()[2][2] == '-');
    setlocale(0, "C"), setlocale(0, "american.utf8");
    check("the name of american.utf8", ___lc_locale_name_func()[2][2] == 0);
    setlocale(0, "en_US.utf8");
    check("the name of en_US.utf8", ___lc_locale_name_func()[2][2] == '-');
    setlocale(0, "EN_us.UTF-8");
    const WCHAR *name_ = ___lc_locale_name_func()[2];
    check("the name of EN_us.UTF-8", name_[0] == 'E' && name_[2] == '-' && name_[3] == 'u');
    setlocale(0, "C");
    make("abc", 3);
    void *f = fopen(file, "r");
    b[0] = '#';
    seed();
    check("a secure scan without any room", secure_file_scan(f, "%s", b, 0u) == 0 && b[0] == '#' && left(12, 77, 0));
    check("leaves the stream as it was", fgetc(f) == 'a');
    fclose(f);
}

// ------------------------------------------------------------ what C15 answered

static int print(char *out, const char *format, ...) {
    F(int, __stdio_common_vsprintf, (unsigned long long, char *, size_t, const char *, void *, __builtin_va_list));
    __builtin_va_list va;
    __builtin_va_start(va, format);
    int n = __stdio_common_vsprintf(1, out, 16, format, 0, va);
    __builtin_va_end(va);
    return n;
}

static void other_characters(void) {
    F(int, wctob, (WCHAR));
    F(int, _setmbcp, (int));
    F(unsigned char *, _mbsset, (unsigned char *, unsigned));
    char out[16] = "########";
    seed();
    check("%lc of a character that C has not", print(out, "<%lc>", 0x20AC) == 2 && left(42, 77, 0) && is(out, "<>", 3));
    WCHAR c = 0;
    seed();
    check("a scan for %lc in C", scan("\x80", (size_t)-1, "%lc", &c, 1u) == 1 && left(77, 77, 0) && c == 0xFF80);
    check("wctob gives a signed char", wctob(0xE4) == -28 && left(77, 77, 0));
    check("wctob of a character that C has not", wctob(0x20AC) == -1 && left(42, 77, 0));
    _setmbcp(932);
    seed();
    unsigned char text_[] = "ab";
    check("_mbsset with a lead byte", _mbsset(text_, 0x81) && text_[0] == 0x81 && text_[1] == 0x81 && left(77, 77, 0));
    _setmbcp(0);
}

// ------------------------------------------------------------ what C16 answered

static int print_s(char *out, const char *format, ...) {
    F(int, __stdio_common_vsprintf_s, (unsigned long long, char *, size_t, const char *, void *, __builtin_va_list));
    __builtin_va_list va;
    __builtin_va_start(va, format);
    int n = __stdio_common_vsprintf_s(0, out, 16, format, 0, va);
    __builtin_va_end(va);
    return n;
}

static int print_wide(void *f, const WCHAR *format, ...) {
    F(int, __stdio_common_vfwprintf, (unsigned long long, void *, const WCHAR *, void *, __builtin_va_list));
    __builtin_va_list va;
    __builtin_va_start(va, format);
    int n = __stdio_common_vfwprintf(0, f, format, 0, va);
    __builtin_va_end(va);
    return n;
}

static int scan_wide_s(const WCHAR *in, const WCHAR *format, ...) {
    F(int, __stdio_common_vswscanf, (unsigned long long, const WCHAR *, size_t, const WCHAR *, void *, __builtin_va_list));
    __builtin_va_list va;
    __builtin_va_start(va, format);
    int n = __stdio_common_vswscanf(1, in, (size_t)-1, format, 0, va);
    __builtin_va_end(va);
    return n;
}

static int scan_wide(const WCHAR *in, const WCHAR *format, ...) {
    F(int, __stdio_common_vswscanf, (unsigned long long, const WCHAR *, size_t, const WCHAR *, void *, __builtin_va_list));
    __builtin_va_list va;
    __builtin_va_start(va, format);
    int n = __stdio_common_vswscanf(0, in, (size_t)-1, format, 0, va);
    __builtin_va_end(va);
    return n;
}

static void fill(char *b) {
    for (int i = 0; i < 16; i++)
        b[i] = '#';
}

static void missing_characters(void) {
    F(const char *, setlocale, (int, const char *));
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    static const WCHAR text[] = {'x', 0x20AC, 'y', 0};
    static const WCHAR one[] = {'<', '%', 'l', 'c', '>', 0}, all[] = {'<', '%', 'l', 's', '>', 0}, plain[] = {'<', 0x20AC, '>', 0};
    char b[16];
    fill(b);
    seed();
    check("%5lc is left out whole", print(b, "<%5lc>", 0x20AC) == 2 && left(42, 77, 0) && is(b, "<>", 3));
    fill(b);
    seed();
    check("%5ls writes what comes before", print(b, "<%5ls>", text) == -1 && left(42, 77, 0) && is(b, "<  x\0#", 6));
    fill(b);
    seed();
    check("%.1ls looks no further", print(b, "<%.1ls>", text) == 3 && left(77, 77, 0) && is(b, "<x>", 4));
    fill(b);
    check("the same in an _s function", print_s(b, "<%5ls>", text) == -1 && is(b, "\0  x\0#", 6));
    void *f = fopen(file, "w");
    seed();
    check("%lc to a stream is a question mark", print_wide(f, one, 0x20AC) == 3 && left(77, 77, 0));
    check("%ls to a stream", print_wide(f, all, text) == 5 && left(77, 77, 0));
    check("such a character in the format", print_wide(f, plain) == -1 && left(42, 77, 0));
    fclose(f);
    check("the file has them", holds("<?><x?y><", 9));

    static const WCHAR narrow_one[] = {'%', 'h', 'c', 0}, narrow_all[] = {'%', 'h', 's', 0};
    fill(b);
    seed();
    check("a scan for %hc", scan_wide(text + 1, narrow_one, b) == 1 && left(42, 77, 0) && b[0] == 0);
    fill(b);
    seed();
    check("a scan for %hs", scan_wide(text, narrow_all, b) == 1 && left(42, 77, 0) && is(b, "xy", 3));
    setlocale(0, ".1252");
    static const WCHAR other[] = {0x0436, 'z', 0};
    WCHAR wide[4] = {0};
    fill(b);
    seed();
    check("a scan for %hc in 1252", scan_wide(other, narrow_one, b) == 1 && left(42, 77, 0) && b[0] == '?');
    seed();
    check("a scan for %ls in 1252", scan("\x80z", (size_t)-1, "%ls", wide, 4u) == 1 && wide[0] == 0xFF80 && wide[1] == 'z');
    setlocale(0, "C");
}

static void one_character(void) {
    F(const char *, setlocale, (int, const char *));
    F(int, wctomb, (char *, WCHAR));
    F(int, wctomb_s, (int *, char *, size_t, WCHAR));
    F(int, wcrtomb_s, (size_t *, char *, size_t, WCHAR, void *));
    F(int, wctob, (WCHAR));
    F(WCHAR, btowc, (int));
    F(int, mbtowc, (WCHAR *, const char *, size_t));
    char b[16];
    int n = 0;
    size_t m = 0;
    fill(b);
    seed();
    check("wctomb in C", wctomb(b, 0x20AC) == -1 && left(42, 77, 0) && b[0] == 0 && b[1] == '#');
    fill(b);
    check("wctomb_s in C", wctomb_s(&n, b, 3, 0x20AC) == 42 && n == -1 && is(b, "\0\0\0#", 4));
    check("btowc takes a char", btowc(256) == 0 && btowc(0x161) == 'a');
    setlocale(0, ".1252");
    fill(b);
    check("wctomb in 1252", wctomb(b, 0x0436) == -1 && b[0] == '?' && b[1] == '#');
    fill(b);
    check("wctomb_s in 1252", wctomb_s(&n, b, 3, 0x0436) == 42 && n == -1 && b[0] == '?' && b[1] == '#');
    fill(b);
    check("wcrtomb_s in 1252", wcrtomb_s(&m, b, 3, 0x0436, 0) == 42 && m == (size_t)-1 && b[0] == '?' && b[1] == '#');
    fill(b);
    seed();
    check("wctomb_s without room in 1252", wctomb_s(&n, b, 0, 0x20AC) == 0 && n == 1 && b[0] == '#' && left(77, 77, 0));
    check("wcrtomb_s without room in 1252", wcrtomb_s(&m, b, 0, 0x20AC, 0) == 0 && m == 1 && b[0] == '#' && left(77, 77, 0));
    setlocale(0, ".UTF-8");
    seed();
    check("wctob of a character of three bytes", wctob(0x20AC) == -1 && left(77, 77, 0));
    check("btowc of a lead byte", btowc(0xE4) == 0xFFFF && left(77, 77, 0));
    check("mbtowc of a lead byte", mbtowc(0, "\xe4", 1) == -1 && left(77, 77, 0));
    check("btowc of a byte that begins none", btowc(0x80) == 0xFFFF && left(42, 77, 0));
    setlocale(0, "C");
}

static void names_and_texts(void) {
    F(int, getenv_s, (size_t *, char *, size_t, const char *));
    F(int, _strerror_s, (char *, size_t, const char *));
    F(char *, _strerror, (const char *));
    char b[32];
    size_t n = 9;
    fill(b);
    seed();
    check("getenv_s without a name", getenv_s(&n, b, 8, 0) == 0 && n == 0 && b[0] == 0 && left(77, 77, 0));
    fill(b);
    n = 9;
    check("getenv_s without room", getenv_s(&n, b, 0, "PATH") == 22 && n == 0 && b[0] == '#' && left(22, 77, 1));
    F(int *, _errno, (void));
    *_errno() = 2;
    check("_strerror of an empty text", is(_strerror(""), "No such file or directory\n", 27));
    check("_strerror_s of an empty text", _strerror_s(b, 32, "") == 0 && is(b, "No such file or directory", 26));
    check("_strerror_s in six", _strerror_s(b, 6, "a") == 0 && is(b, "a: No", 6));
}

static void multibyte_fills(void) {
    F(int, _setmbcp, (int));
    F(unsigned char *, _mbschr, (const unsigned char *, unsigned));
    F(unsigned char *, _mbsrchr, (const unsigned char *, unsigned));
    F(unsigned char *, _mbsset, (unsigned char *, unsigned));
    F(unsigned char *, _mbsnset, (unsigned char *, unsigned, size_t));
    F(int, _mbsset_s, (unsigned char *, size_t, unsigned));
    unsigned char b[] = "a\x81\\b\\";
    seed();
    check("_mbschr goes by the low byte", _mbschr(b, 0x15C) == b + 2 && _mbsrchr(b, 0x815C) == b + 4);
    check("_mbsset goes by the low byte", _mbsset(b, 0x82A0) && is((char *)b, "\xa0\xa0\xa0\xa0\xa0", 6) && left(77, 77, 0));
    _setmbcp(932);
    unsigned char c[] = "a\x81\\b\x81\\\\";
    check("_mbsnset counts new characters", _mbsnset(c, 0x82A0, 2) && is((char *)c, "\x82\xa0\x82\xa0\x81\\\\", 8));
    unsigned char d[] = "a\x81\\b";
    check("_mbsnset cuts an old one", _mbsnset(d, '*', 2) && is((char *)d, "** b", 5));
    seed();
    check("_mbsset with a lead byte that is none", _mbsset(d, 0x15C) && is((char *)d, "\1\\\1\\", 5) && left(77, 77, 0));
    check("_mbsset with a second byte 0", _mbsset(d, 0x8100) && is((char *)d, "    ", 5) && left(22, 77, 0));
    seed();
    check("_mbsset_s with no character", _mbsset_s(d, 5, 0x15C) == 42 && d[0] == 0 && d[1] == ' ' && left(42, 77, 0));
    unsigned char e[] = "abc";
    check("_mbsset_s in three", _mbsset_s(e, 4, 0x82A0) == 42 && is((char *)e, "\x82\xa0\0", 4) && left(42, 77, 0));
    _setmbcp(0);
}

// ------------------------------------------------------- what C17 and C18 answered

static int print_in(unsigned options, char *out, size_t count, const char *format, ...) {
    F(int, __stdio_common_vsprintf, (unsigned long long, char *, size_t, const char *, void *, __builtin_va_list));
    __builtin_va_list va;
    __builtin_va_start(va, format);
    int n = __stdio_common_vsprintf(options, out, count, format, 0, va);
    __builtin_va_end(va);
    return n;
}

static int print_n_s(char *out, size_t size, size_t count, const char *format, ...) {
    F(int, __stdio_common_vsnprintf_s,
      (unsigned long long, char *, size_t, size_t, const char *, void *, __builtin_va_list));
    __builtin_va_list va;
    __builtin_va_start(va, format);
    int n = __stdio_common_vsnprintf_s(0, out, size, count, format, 0, va);
    __builtin_va_end(va);
    return n;
}

static void formats(void) {
    char b[16];
    fill(b);
    seed();
    check("a format that ends inside a specification", print(b, "a%5") == 1 && left(77, 77, 0) && is(b, "a", 2));
    check("a unit that is no conversion", print(b, "%5-d|%.3.4d|%y", 1) == 8 && left(77, 77, 0) && is(b, "-d|.4d|y", 9));
    check("a width before %%", print(b, "%5%") == 1 && is(b, "%", 2));
    check("an I that is no size", print(b, "%I6|%Ild", 5) == 3 && is(b, "6|5", 4));
    check("the sizes of integers", print(b, "%hd|%hhd", 5, 6) == 3 && left(77, 77, 0) && is(b, "5|6", 4));
    fill(b);
    seed();
    check("two sizes", print(b, "a%hld", 1) == -1 && left(22, 77, 1) && is(b, "a\0#", 3));
    seed();
    check("a w before %d", print(b, "a%wd", 1) == -1 && left(22, 77, 1));
    fill(b);
    seed();
    check("an _s function with a width before %%", print_s(b, "a%5%") == -1 && left(22, 77, 1) && b[0] == 0);
    check("and with a cut specification", print_s(b, "a%5") == -1 && b[0] == 0);
}

static void endings(void) {
    char b[16];
    fill(b);
    seed();
    check("a text as long as the buffer", print_in(0, b, 3, "abc") == -2 && left(77, 77, 0) && is(b, "ab\0#", 4));
    fill(b);
    check("the same for _snprintf", print_in(1, b, 3, "abc") == 3 && is(b, "abc#", 4));
    fill(b);
    check("the same for snprintf", print_in(2, b, 3, "abc") == 3 && is(b, "ab\0#", 4));
    fill(b);
    seed();
    check("a bad format behind the end", print_in(1, b, 2, "abc%hld", 1) == -1 && left(77, 77, 0) && is(b, "ab#", 3));
    fill(b);
    check("a bad format for snprintf", print_in(2, b, 8, "ab%hld", 1) == -1 && is(b, "\0b#", 3));
    fill(b);
    seed();
    check("a text and more than its place", print_n_s(b, 8, 8, "ab") == 2 && left(77, 77, 0) && is(b, "ab\0####\0#", 9));
    fill(b);
    check("and with a smaller count", print_n_s(b, 8, 3, "ab") == 2 && is(b, "ab\0#####", 8));
}

static void scans(void) {
    F(const char *, setlocale, (int, const char *));
    char b[16];
    fill(b);
    seed();
    check("%3c of two characters", scan("ab", (size_t)-1, "%3c", b, 9u) == -1 && left(77, 77, 0) && is(b, "ab#", 3));
    check("%*3c of two characters", scan("ab", (size_t)-1, "%*3c") == -1);
    fill(b);
    check("a size that text does not take", scan("a", (size_t)-1, "%hhs", b, 9u) == 0 && scan("a", (size_t)-1, "%zs", b, 9u) == 0 &&
                                                scan("a", (size_t)-1, "%h[a]", b, 9u) == 0 && b[0] == '#');
    check("%hf", scan("1", (size_t)-1, "%hf", b) == 0 && b[0] == '#');
    WCHAR w[4] = {'#', '#', '#', '#'};
    check("%Ls", scan("a", (size_t)-1, "%Ls", w, 4u) == 1 && w[0] == 'a' && w[1] == 0);
    static const WCHAR upper[] = {'%', 'S', 0}, in[] = {'a', 0};
    check("a wide scan for %S", scan_wide(in, upper, b) == 1 && is(b, "a\0#", 3));
    static const WCHAR missing[] = {0x0436, 0};
    static const WCHAR texts[][6] = {{'%', 'h', 's'}, {'%', '[', '^', 'a', ']'}, {'%', 'h', 'c'}};
    for (int i = 0; i < 3; i++) {
        // The result and `errno` are inferred from a character that C has.
        WCHAR format[7] = {0};
        for (int k = 0; k < 6; k++)
            format[k] = texts[i][k];
        fill(b);
        seed();
        int r = scan_wide_s(missing, format, b, 0u);
        check("a wide scan of a character that C has not into no room", r == 0 && left(12, 77, 0) && is(b, "####", 4));
    }
    setlocale(0, ".UTF-8");
    fill(b);
    check("%*lc goes on by one byte", scan("\xc3\xa9z", (size_t)-1, "%*lc%c", b, 1u) == 1 && b[0] == '\xa9');
    setlocale(0, "C");
}

static void surrogates(void) {
    F(const char *, setlocale, (int, const char *));
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, fgetc, (void *));
    F(WCHAR, fputwc, (WCHAR, void *));
    F(int, fputws, (const WCHAR *, void *));
    F(WCHAR, ungetwc, (WCHAR, void *));
    static const WCHAR pair[] = {'a', 0xD83D, 0xDE00, 'b', 0}, all[] = {'<', '%', 'l', 's', '>', 0};
    setlocale(0, ".UTF-8");
    void *f = fopen(file, "w");
    seed();
    check("fputwc of half a pair", fputwc(0xD83D, f) == 0xD83D && left(42, 77, 0));
    seed();
    check("fputws of a pair", fputws(pair, f) == 0 && left(42, 77, 0));
    seed();
    check("%ls of a pair", print_wide(f, all, pair) == 6 && left(77, 77, 0));
    fclose(f);
    check("the file has the rest", holds("ab<ab>", 6));
    f = fopen(file, "r");
    seed();
    check("ungetwc of half a pair", ungetwc(0xD83D, f) == 0xD83D && left(42, 77, 0) && fgetc(f) == 'a');
    fclose(f);
    setlocale(0, "C");
}

static void texts_in_a_code_page(void) {
    F(const char *, setlocale, (int, const char *));
    F(int, mbtowc, (WCHAR *, const char *, size_t));
    F(int, mblen, (const char *, size_t));
    F(size_t, mbrtowc, (WCHAR *, const char *, size_t, void *));
    F(size_t, mbstowcs, (WCHAR *, const char *, size_t));
    F(size_t, wcstombs, (char *, const WCHAR *, size_t));
    F(size_t, wcsrtombs, (char *, const WCHAR **, size_t, void *));
    F(int, wcstombs_s, (size_t *, char *, size_t, const WCHAR *, size_t));
    static const WCHAR other[] = {'a', 0x0436, 'b', 0}, euro[] = {'a', 0x20AC, 0};
    char b[16];
    size_t n;
    WCHAR w = 7;
    seed();
    check("mbtowc and mblen of no bytes", mbtowc(&w, "a", 0) == 0 && mblen("a", 0) == 0 && w == 7 && left(77, 77, 0));
    const WCHAR *at = other;
    fill(b);
    check("wcsrtombs stops at the last place", wcsrtombs(b, &at, 1, 0) == 1 && at == other + 1 && left(77, 77, 0) && is(b, "a#", 2));
    setlocale(0, ".1252");
    fill(b);
    check("wcstombs in 1252 goes on", wcstombs(b, other, 9) == (size_t)-1 && left(42, 77, 0) && is(b, "a?b\0#", 5));
    at = other, fill(b);
    check("wcsrtombs in 1252 stops", wcsrtombs(b, &at, 9, 0) == (size_t)-1 && at == other + 1 && is(b, "a?#", 3));
    setlocale(0, ".UTF-8");
    seed();
    check("mbtowc of a byte that does not go on", mbtowc(&w, "\xe2z", 2) == -1 && left(42, 77, 0));
    seed();
    check("mbtowc before the end is known", mbtowc(&w, "\xc0", 1) == -1 && left(77, 77, 0));
    unsigned state[2] = {0};
    w = 7;
    check("mbrtowc of a part stores 0", mbrtowc(&w, "\xe2", 1, state) == (size_t)-2 && w == 0);
    WCHAR out[4] = {7, 7, 7, 7};
    check("mbstowcs of no character stores 0", mbstowcs(out, "\x80", 4) == (size_t)-1 && out[0] == 0 && out[1] == 7);
    fill(b);
    check("wcstombs_s without room for the last", wcstombs_s(&n, b, 3, euro, (size_t)-1) == 0 && n == 2 && is(b, "a\0", 2));
    setlocale(0, "C");
}

static void small_things(void) {
    F(int, _setmbcp, (int));
    F(unsigned char *, _mbsset, (unsigned char *, unsigned));
    F(unsigned char *, _mbsnbset, (unsigned char *, unsigned, size_t));
    F(int, _isblank_l, (int, void *));
    F(int, isblank, (int));
    F(long long, _mktime64, (int *));
    F(int, _mktime32, (int *));
    int early[9] = {0, 0, 0, 2, 26, 68, 5, 5, 0}, late[9] = {0, 0, 0, 2, -14, 140, 5, 5, 0};
    seed();
    check("_mktime64 looks at the year first", _mktime64(early) == -1 && left(22, 77, 0) && early[4] == 26 && early[6] == 5);
    check("_mktime32 looks at the year first", _mktime32(late) == -1 && late[4] == -14 && late[5] == 140);
    check("_isblank_l has no tab", _isblank_l(9, 0) == 0 && _isblank_l(' ', 0) && isblank(9));
    _setmbcp(932);
    unsigned char a[] = "ab";
    seed();
    check("_mbsset with any second byte", _mbsset(a, 0x827F) && is((char *)a, "\x82\x7f", 3) && left(77, 77, 0));
    check("_mbsnbset of nothing by a bad character", _mbsnbset(a, 0x8100, 0) == a && left(22, 77, 0));
    _setmbcp(0);
}

// ------------------------------------------------------------ what C19 answered

static void last_answers(void) {
    F(const char *, setlocale, (int, const char *));
    F(size_t, wcstombs, (char *, const WCHAR *, size_t));
    F(int, wcstombs_s, (size_t *, char *, size_t, const WCHAR *, size_t));
    static const WCHAR other[] = {'a', 0x0436, 'b', 0}, plain[] = {'a', 'b', 0};
    char b[16];
    size_t n;
    seed();
    check("the length without a buffer", print_in(0, 0, 0, "abc") == 3 && print_in(1, 0, 0, "abc") == 3 && left(77, 77, 0));
    check("a bad format without a buffer", print_in(0, 0, 0, "abc%hld", 1) == -1 && left(22, 77, 1));
    fill(b);
    seed();
    check("a buffer without any room", print_in(0, b, 0, "abc") == -1 && left(77, 77, 0) && b[0] == '#');
    check("_vsnprintf_s of an empty text and a count of 0", print_n_s(b, 4, 0, "") == 0 && b[0] == 0);
    fill(b);
    check("%If scans an int", scan("1.5", (size_t)-1, "%If", b) == 1 && is(b, "\1\0\0\0#", 5));
    fill(b);
    check("a scan for %I64f and %Ld", scan("1.5", (size_t)-1, "%I64f", b) == 0 && scan("1", (size_t)-1, "%Ld", b) == 0 && b[0] == '#');
    seed();
    check("wcstombs counts to a character that C has not", wcstombs(0, other, 0) == (size_t)-1 && left(42, 77, 0));
    fill(b);
    seed();
    check("wcstombs_s in two", wcstombs_s(&n, b, 2, plain, 2) == 34 && n == 0 && left(34, 77, 1) && is(b, "\0b#", 3));
    setlocale(0, ".1252");
    fill(b);
    seed();
    check("wcstombs_s in 1252 goes on", wcstombs_s(&n, b, 4, other, 3) == 42 && left(42, 77, 0) && is(b, "\0?b#", 4));
    setlocale(0, "C");
    // Native run C20.
    F(int, wcsrtombs_s, (size_t *, char *, size_t, const WCHAR **, size_t, void *));
    F(int, mbsrtowcs_s, (size_t *, WCHAR *, size_t, const char **, size_t, void *));
    unsigned state[2] = {0};
    const WCHAR *from = plain;
    fill(b);
    seed();
    check("wcsrtombs_s without room for the NUL", wcsrtombs_s(&n, b, 2, &from, (size_t)-1, state) == 34 && left(34, 77, 1) &&
          n == (size_t)-1 && from == plain + 2 && is(b, "\0b#", 3));
    const char *text = "ab", *at = text;
    WCHAR w[8] = {'#', '#', '#', '#'};
    seed();
    check("mbsrtowcs_s without room for the NUL", mbsrtowcs_s(&n, w, 2, &at, 2, state) == 0 && left(77, 77, 0) && n == 3 &&
          at == text + 2 && w[0] == 0 && w[1] == 'b' && w[2] == '#');
    at = text, n = 7;
    check("mbsrtowcs_s without a buffer's size", mbsrtowcs_s(&n, w, 0, &at, 2, state) == 22 && n == (size_t)-1 && at == text);
    setlocale(0, ".UTF-8");
    at = text = "a\xf0\x9f\x98\x80";
    check("mbsrtowcs_s of a surrogate pair", mbsrtowcs_s(&n, w, 8, &at, 7, state) == 0 && n == 4 && !at && w[1] == 0xD83D && w[2] == 0xDE00);
    at = text;
    // Native run C22.
    F(int, _searchenv_s, (const char *, const char *, char *, size_t));
    F(int, _putenv, (const char *));
    F(intptr_t, _spawnv, (int, const char *, const char *const *));
    char self[512], place[600];
    _putenv("M11_REPAIRS=C:\\none;C:\\Windows\\System32");
    seed();
    check("_searchenv_s leaves what an earlier folder answered", _searchenv_s("ucrtbase.dll", "M11_REPAIRS", place, sizeof place) == 0 && left(77, 3, 0));
    _putenv("M11_REPAIRS=");
    GetModuleFileNameA(0, self, sizeof self);
    static const char *const end_at_once[] = {"x", "-q", 0};
    seed();
    check("_spawnv leaves _doserrno 0", _spawnv(0, self, end_at_once) == 7 && left(77, 0, 0));
    // Native run C21.
    F(int, iswprint, (int));
    F(int, iswctype, (int, int));
    F(int, _setmbcp, (int));
    F(int, _getmbcp, (void));
    check("a no-break space is space, not blank or printable", !iswprint(0xa0) && !iswctype(0xa0, 0x40) && iswctype(0xa0, 8));
    check("iswctype of a defined character", iswctype(0x20ac, 0x200) && !iswctype(0xa9, 0x200) && !iswctype(0x378, 0x200));
    check("_getmbcp of single-byte pages", _setmbcp(-3) == 0 && _getmbcp() == 0 && _setmbcp(437) == 0 && _getmbcp() == 0 &&
          _setmbcp(932) == 0 && _getmbcp() == 932 && _setmbcp(0) == 0);
    check("mbsrtowcs_s parts no pair", mbsrtowcs_s(&n, w, 8, &at, 2, state) == 0 && n == 2 && at == text + 1 && w[1] == 0);
    setlocale(0, "C");
}

/// Without standard handles: what is wrong, as the exit code.
// `call` on a copy of `text`, and what it leaves there.
static char copy[16];
static char *copy_of(const char *text) {
    int n = 0;
    while ((copy[n] = text[n]))
        n++;
    copy[n + 1] = '#';
    return copy;
}

// What the random calls of native runs C24 to C27 found.
static void random_answers(void) {
    F(const char *, setlocale, (int, const char *));
    F(int, _setmbcp, (int));
    F(char *, _mbslwr, (char *));
    F(double, strtod, (const char *, char **));
    F(const char *, strerror, (int));
    F(char *, strtok_s, (char *, const char *, char **));
    F(int, _strnicmp, (const char *, const char *, size_t));
    F(int, _mbsnicmp, (const char *, const char *, size_t));
    F(int, _mbscoll, (const char *, const char *));
    F(char *, _strlwr, (char *));
    F(int, _strlwr_s, (char *, size_t));
    F(size_t, strxfrm, (char *, const char *, size_t));
    char b[16], *c = 0;
    _setmbcp(-3);
    check("_mbslwr maps by the page, not the locale", is(_mbslwr(copy_of("A\xc8")), "a\xe8", 3));
    _setmbcp(0);
    fill(b);
    print_in(1, b, 16, "%08f|", strtod("inf", 0));
    check("no zeros before an infinity", is(b, "     inf|", 10));
    seed();
    check("a scan for a number out of range", scan("9223372036854775808", (size_t)-1, "%lld", b) == 1 && left(34, 77, 0));
    double nan = strtod("nan(snan)", 0);
    check("the bits of nan(snan)", is((const char *)&nan + 6, sizeof(void *) == 8 ? "\xf0\x7f" : "\xf8\x7f", 2) && *(const char *)&nan == 1);
    check("the text of errno 100", is(strerror(100), "address in use", 15));
    seed();
    check("strtok_s goes on after the last token", !strtok_s(copy_of(",,"), ",", &c) && c == copy + 2 && !strtok_s(0, ",", &c) && left(77, 77, 0));
    setlocale(0, "en-US");
    check("_mbscoll by the locale", _mbscoll("ab", "AE") < 0);
    setlocale(0, "C");
    check("what _strnicmp says after a locale", _strnicmp("bcd", "zcd", 3) == -24 && _mbsnicmp("bcd", "zcd", 3) == -24);
    fill(b);
    check("strxfrm fills its buffer", strxfrm(b, "abc", 6) == 3 && is(b, "abc\0\0\0#", 7));
    setlocale(0, ".UTF-8");
    check("_strlwr of UTF-8", is(_strlwr(copy_of("A\xc3\x84Z")), "a\xc3\xa4z", 5));
    check("_strlwr of a letter with a longer one", is(_strlwr(copy_of("A\xc8\xbaz")), "a\xe2\xb1\xa5z", 6));
    seed();
    check("_strlwr_s without room for it", _strlwr_s(copy_of("A\xc8\xbaz"), 5) == 34 && left(34, 77, 1) && !copy[0]);
    seed();
    check("_strlwr_s of what is no UTF-8", _strlwr_s(copy_of("A\xc8z"), 16) == 42 && left(42, 77, 0));
    setlocale(0, "C");
}

// What native runs C28 and C29 say of scans that end early, and of the values of the character functions.
/// `memcmp` answers -1, 0 or 1 in every DLL that has it (run C26, D1465), wherever the
/// bytes differ and by how much.
static void signs(void) {
    static const char *const dlls[] = {"ucrtbase.dll", "msvcrt.dll", "vcruntime140.dll", "ntdll.dll"};
    static const unsigned char pairs[][2] = {{0, 1}, {0, 255}, {127, 128}, {1, 200}};
    unsigned char a[80], b[80];
    for (int d = 0; d < 4; d++) {
        int(__cdecl * compare)(const void *, const void *, size_t);
        *(void **)&compare = GetProcAddress(LoadLibraryA(dlls[d]), "memcmp");
        int bad = !compare;
        for (int n = 0; n <= 66 && !bad; n++) {
            for (int i = 0; i < 80; i++)
                a[i] = b[i] = (unsigned char)(i * 37);
            b[n + 1] ^= 1; // behind the end: not compared
            bad |= compare(a + 1, b + 1, (size_t)n) != 0;
            for (int at = 0; at < n; at++) {
                unsigned char before = a[at + 1];
                for (int k = 0; k < 4; k++) {
                    a[at + 1] = pairs[k][0], b[at + 1] = pairs[k][1];
                    bad |= compare(a + 1, b + 1, (size_t)n) != -1;
                    bad |= compare(b + 1, a + 1, (size_t)n) != 1;
                }
                a[at + 1] = b[at + 1] = before;
            }
        }
        say(dlls[d]), check(" memcmp gives -1, 0 or 1", !bad);
    }
}

__declspec(dllimport) int __stdcall GetStringTypeW(DWORD, const WCHAR *, int, unsigned short *);

/// The letters that the table had wrong, and their neighbours (run C22, D1465).
static void letters(void) {
    static const struct {
        WCHAR first, last;
        int is;
    } runs[] = {{0x372, 0x373, 1}, {0x374, 0x375, 0}, {0x376, 0x377, 1}, {0xE01, 0xE3A, 1}, {0xE3F, 0xE3F, 0},
                {0xE40, 0xE4E, 1}, {0xE4F, 0xE5B, 0}, {0x2E2F, 0x2E2F, 0}, {0xA67F, 0xA67F, 0}, {0xA680, 0xA697, 1},
                {0xA700, 0xA721, 0}, {0xA722, 0xA787, 1}, {0xA788, 0xA78A, 0}, {0xA78B, 0xA78C, 1}};
    HANDLE old = LoadLibraryA("msvcrt.dll");
    int(__cdecl * of[2])(unsigned short, unsigned short);
    *(void **)&of[0] = GetProcAddress(module, "iswctype");
    *(void **)&of[1] = GetProcAddress(old, "iswctype");
    int bad[3] = {0, 0, 0};
    for (int i = 0; i < (int)(sizeof runs / sizeof *runs); i++) {
        for (int c = runs[i].first; c <= runs[i].last; c++) {
            WCHAR one = (WCHAR)c;
            unsigned short type = 0;
            bad[0] += !GetStringTypeW(1, &one, 1, &type) || !!(type & 0x100) != runs[i].is;
            for (int k = 0; k < 2; k++)
                bad[k + 1] += !!of[k]((unsigned short)c, 0x100) != runs[i].is;
        }
    }
    check("letters of GetStringTypeW", !bad[0]);
    check("letters of ucrtbase's iswctype", !bad[1]);
    check("letters of msvcrt's iswctype", !bad[2]);
}

static void early_ends(void) {
    F(const char *, setlocale, (int, const char *));
    F(int, _setmbcp, (int));
    F(int, _ismbbalpha, (unsigned));
    F(int, _ismbbblank, (unsigned));
    F(int, _ismbcupper, (unsigned));
    F(int, _ismbcspace, (unsigned));
    F(int, _ismbcpunct, (unsigned));
    float f = 5;
    int i = 5;
    check("a scan of an exponent without digits", scan("0e", (size_t)-1, "%g", &f) == -1 && f == 5);
    check("a scan of 0x without digits", scan("0x", (size_t)-1, "%g", &f) == -1 && f == 5);
    check("a scan that ends behind a skipped field", scan("12", (size_t)-1, "%*d%d", &i) == -1 && i == 5);
    check("a scan that ends before a bad format", scan("12", (size_t)-1, "%*i%0d", &i) == -1 && scan("12 ", (size_t)-1, "%*i%0d", &i) == 0 && i == 5);
    F(int, _getmbcp, (void));
    // Native runs C20 and C21: a page of single bytes is no multibyte page.
    check("_getmbcp after _setmbcp(-3)", _setmbcp(-3) == 0 && _getmbcp() == 0);
    check("_ismbbalpha answers 1", _ismbbalpha('a') == 1);
    check("_ismbbblank answers 1, and 64 for a tab", _ismbbblank(' ') == 1 && _ismbbblank('\t') == 64);
    check("_ismbcupper goes by the page", _ismbcupper(0xc8) == 1);
    setlocale(0, "English_United States.1252");
    check("_ismbcspace goes by the locale", _ismbcspace(0xa0) == 8);
    setlocale(0, "C");
    _setmbcp(932);
    check("932: the signs that are punctuation", _ismbcpunct(0x8149) == 1 && !_ismbcpunct(0x819b));
    _setmbcp(0);
}

// The same of page 932, and of halves of its characters.
static void halves(void) {
    F(int, _setmbcp, (int));
    F(char *, _mbslwr, (char *));
    F(int, _mbsicmp, (const char *, const char *));
    F(int, _mbsbtype, (const char *, size_t));
    F(char *, _mbsinc, (const char *));
    F(char *, _mbsstr, (const char *, const char *));
    F(size_t, _mbsspn, (const char *, const char *));
    F(char *, _mbsrev, (char *));
    F(char *, _mbstok_s, (char *, const char *, char **));
    F(int, _mbscpy_s, (char *, size_t, const char *));
    F(int, _mbsnbcpy_s, (char *, size_t, const char *, size_t));
    F(int, _mbscat_s, (char *, size_t, const char *));
    F(int, _makepath_s, (char *, size_t, const char *, const char *, const char *, const char *));
    char b[16], *c = 0;
    _setmbcp(932);
    check("932: _mbslwr of a wide letter", is(_mbslwr(copy_of("\x82\x60")), "\x82\x81", 3));
    check("932: _mbsicmp of wide letters", !_mbsicmp("\x82\x60\x83\x9f", "\x82\x81\x83\xbf"));
    seed();
    check("932: _mbslwr of no character", !_mbslwr(copy_of("A\x85\x40")) && left(42, 77, 0) && !copy[0]);
    seed();
    check("932: _mbsicmp of no character", _mbsicmp("\x85\x40", "a") == 0x7fffffff && left(22, 77, 0));
    seed();
    check("932: _mbsbtype behind the end", _mbsbtype("ab", 3) == -1 && left(22, 77, 1));
    const char *half = "\x82";
    check("932: _mbsinc of half a character", _mbsinc(half) == half + 1);
    const char *s = "aB\x82\x60";
    check("932: _mbsstr of half a character", _mbsstr(s, half) == s + 2);
    check("932: _mbsspn with half a character", _mbsspn("aB", "q\x82") == 2);
    seed();
    check("932: _mbsrev of half a character", is(_mbsrev(copy_of("ab\x82")), "ba", 3) && left(22, 77, 0));
    seed();
    check("932: _mbstok_s with half a delimiter", _mbstok_s(copy_of("ab"), ",\x82", &c) == copy && left(42, 77, 0));
    fill(b);
    seed();
    check("932: _mbscpy_s of half a character", _mbscpy_s(b, 16, "ab\x82") == 42 && left(42, 77, 0) && is(b, "ab\0\0#", 5));
    fill(b);
    check("932: _mbsnbcpy_s to half a character", _mbsnbcpy_s(b, 16, "a\x82\x60", 2) == 42 && is(b, "a\0\0#", 4));
    fill(b);
    b[0] = 'a', b[1] = (char)0x82, b[2] = 0;
    check("932: _mbscat_s behind half a character", _mbscat_s(b, 16, "bc") == 42 && is(b, "abc", 4));
    fill(b);
    check("932: a folder's name that ends in 5C", _makepath_s(b, 16, 0, "\x81\x5c", "a", 0) == 0 && is(b, "\x81\x5c\x5c" "a", 5));
    _setmbcp(0);
}

static void no_handles(void) {
    F(int, _open, (const char *, int, int));
    F(int, _fileno, (void *));
    F(int, _isatty, (int));
    F(int, fputs, (const char *, void *));
    int bad = _open(file, 0x8000, 0) != 3;
    bad |= (_fileno(stream(1)) != -2) << 1;
    bad |= (_isatty(1) != 64) << 2;
    bad |= (fputs("x", stream(1)) < 0) << 3;
    ExitProcess(40 + (unsigned)bad);
}

// ------------------------------------------------------- texts that change

static volatile char changing[4097];

/// The last character is `b`, then the first byte of one of two.
static DWORD __stdcall cut_short(void *unused) {
    (void)unused;
    for (;;)
        changing[4095] = (char)0xC3, changing[4095] = 'b';
}

/// Characters of two bytes, then of one.
static DWORD __stdcall widen_and_narrow(void *unused) {
    (void)unused;
    for (;;)
        for (int c = 0; c < 2; c++)
            for (int i = 0; i < 4096; i++)
                changing[i] = c ? 'a' : (char)0x81;
}

/// Another thread writes the text that a function reads, which goes past neither of its
/// ends nor of its own copy's. The ends of the process with 40.
static void changed_meanwhile(char how) {
    static char out[4096 * 3];
    for (int i = 0; i < 4096; i++)
        changing[i] = 'b';
    CreateThread(0, 0, how == 'u' ? cut_short : widen_and_narrow, 0, 0, 0);
    if (how == 'u') {
        F(const char *, setlocale, (int, const char *));
        F(int, strcoll, (const char *, const char *));
        F(size_t, strxfrm, (char *, const char *, size_t));
        if (!setlocale(0, ".UTF-8"))
            ExitProcess(41);
        for (int i = 0; i < 2000; i++)
            strcoll("a", (const char *)changing);
        for (int i = 0; i < 200; i++)
            strxfrm(out, (const char *)changing, sizeof out);
        ExitProcess(40);
    }
    F(int, _setmbcp, (int));
    F(char *, _mbsncpy, (char *, const char *, size_t));
    _setmbcp(932);
    for (int i = 0; i < 4096 * 3; i++)
        out[i] = '#';
    for (int i = 0; i < 5000; i++)
        _mbsncpy(out, (const char *)changing, 2048);
    for (int i = 4096; i < 4096 * 3; i++)
        if (out[i] != '#')
            ExitProcess(42);
    ExitProcess(40);
}

static DWORD child(char how) {
    char self[512], line[600];
    int n = 0;
    GetModuleFileNameA(0, self, sizeof self);
    line[n++] = '"';
    for (int i = 0; self[i]; i++)
        line[n++] = self[i];
    line[n++] = '"', line[n++] = ' ', line[n++] = '-', line[n++] = how, line[n] = 0;
    STARTUPINFOA si = {0};
    PROCESS_INFORMATION pi = {0};
    si.cb = sizeof si;
    // DETACHED_PROCESS for the one without handles.
    if (!CreateProcessA(self, line, 0, 0, 0, how == 'n' ? 8 : 0, 0, 0, &si, &pi))
        return 1000;
    DWORD code = 1001;
    if (WaitForSingleObject(pi.process, 20000))
        TerminateProcess(pi.process, 1002), WaitForSingleObject(pi.process, 5000);
    GetExitCodeProcess(pi.process, &code);
    CloseHandle(pi.process), CloseHandle(pi.thread);
    return code;
}

// ------------------------------------------- temporary names, set_terminate (C32 to C34)

/// The letter that the last part of `path` begins with, and in `behind` what its point has
/// behind it.
static char letter_of(const char *path, const char **behind) {
    const char *last = path;
    for (; *path; path++)
        if (*path == '\\')
            last = path + 1;
    for (*behind = last; **behind && **behind != '.';)
        ++*behind;
    *behind += **behind == '.';
    return *last;
}

static DWORD __stdcall its_terminate(void *unused) {
    (void)unused;
    F(void *, _get_terminate, (void));
    return _get_terminate() == find("abort");
}

static void of_its_own(void) {}

/// The one case that Windows has beyond 0xFFFF, the Deseret letters'.
static void beyond_two_bytes(void) {
    F(const char *, setlocale, (int, const char *));
    F(char *, _strupr, (char *));
    char deseret[] = "\xF0\x90\x90\xA8", osage[] = "\xF0\x90\x93\x98";
    int ok = !!setlocale(0, ".UTF-8");
    _strupr(deseret), _strupr(osage);
    check("_strupr of UTF-8 beyond 0xFFFF", ok && is(deseret, "\xF0\x90\x90\x80", 5) && is(osage, "\xF0\x90\x93\x98", 5));
    setlocale(0, "C");
}

static void temporary_names(void) {
    F(char *, tmpnam, (char *));
    F(int, tmpnam_s, (char *, size_t));
    F(char *, _tempnam, (const char *, const char *));
    F(int, _putenv, (const char *));
    F(void, free, (void *));
    F(void *, set_terminate, (void *));
    F(void *, _get_terminate, (void));
    static char a[300], b[300];
    const char *x = 0, *y = 0;
    check("tmpnam and tmpnam_s have letters of their own", tmpnam(a) == a && !tmpnam_s(b, 300) && letter_of(a, &x) == 's' && letter_of(b, &y) == 'u');
    check("and each counts for itself", same(x, "0") && same(y, "0") && !tmpnam_s(b, 300) && letter_of(b, &y) == 'u' && same(y, "1"));
    _putenv("TMP=C:\\m11 none"), seed();
    char *name = _tempnam("C:\\Windows", "ab");
    check("_tempnam says what it looked for", left(2, 2, 0) && name && is(name, "C:\\Windows\\ab", 13));
    free(name), _putenv("TMP=C:\\Windows\\System32\\kernel32.dll"), seed();
    name = _tempnam("C:\\Windows", "ab");
    check("_tempnam takes a file for a directory", left(77, 3, 0) && name && is(name, "C:\\Windows\\System32\\kernel32.dll\\ab", 34));
    free(name), _putenv("TMP=\"C:\\Windows\""), seed();
    name = _tempnam("C:\\Windows\\System32", "ab");
    check("_tempnam takes quotation marks off TMP", left(22, 2, 0) && name && is(name, "C:\\Windows\\ab", 13));
    free(name), _putenv("TMP=");
    void *end = find("abort");
    check("_get_terminate is abort at the start", _get_terminate() == end);
    DWORD code = 0;
    HANDLE t = CreateThread(0, 0, its_terminate, 0, 0, 0);
    WaitForSingleObject(t, 5000), GetExitCodeThread(t, &code), CloseHandle(t);
    check("and in a new thread", code == 1);
    check("set_terminate gives it back", set_terminate(of_its_own) == end && set_terminate(0) == (void *)of_its_own && _get_terminate() == end);
}

void entry(void) {
    const char *line = GetCommandLineA();
    int n = 0;
    while (line[n])
        n++;
    dll = "ucrtbase.dll";
    module = LoadLibraryA(dll);
    F(void *, _set_invalid_parameter_handler, (void *));
    _set_invalid_parameter_handler(counting);
    if (n > 2 && line[n - 2] == '-') {
        if (line[n - 1] == 'n')
            no_handles();
        if (line[n - 1] == 'q')
            ExitProcess(7);
        if (line[n - 1] == 'u' || line[n - 1] == 'm')
            changed_meanwhile(line[n - 1]);
        ends(line[n - 1] == 's' ? 1 : line[n - 1] == 'l' ? 2 : 0);
    }
    bad_arguments();
    streams();
    more_locales();
    times();
    short_buffers();
    characters();
    closed_behind();
    conventions();
    other_characters();
    missing_characters();
    one_character();
    names_and_texts();
    multibyte_fills();
    formats();
    endings();
    scans();
    surrogates();
    texts_in_a_code_page();
    small_things();
    last_answers();
    random_answers();
    halves();
    signs();
    letters();
    early_ends();
    beyond_two_bytes();
    temporary_names();
    make("abc", 3);
    DWORD code = child('n');
    say("without standard handles it ends with "), number(code), say("\n");
    check("a process without standard handles", code == 40);
    check("a UTF-8 text that changes while strcoll reads it", child('u') == 40);
    check("a text of page 932 that changes while _mbsncpy reads it", child('m') == 40);
    code = child('a');
    check("exit in an exit function runs the rest", code == 7 && holds("cba", 3));
    code = child('s');
    // Which of the two ends the process then is a race.
    check("_exit of another thread waits for exit", (code == 5 || code == 9) && holds("c(!)a", 5));
    code = child('l');
    say("beside a thread in a DllMain it ends with "), number(code), say("\n");
    check("exit beside a thread in a DllMain", code == 5);
    DeleteFileA(file);
    say("wrong: "), number(wrong), say("\n");
    flush();
    ExitProcess((unsigned)wrong);
}
