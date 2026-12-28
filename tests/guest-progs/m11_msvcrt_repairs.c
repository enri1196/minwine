// level: kernel32-only
// cflags: -fno-builtin
//
// What the typed rework repaired in msvcrt.dll (D1464), each line as native runs C11 to
// C31 (docs/m11-evidence/typed/) have it: formatted text, numbers, names, streams, the
// texts of errors, and texts that another thread changes or that end with their page.
// The program checks itself: one line for each thing, and the number of those that are
// wrong as the exit code.
#define entry probe_entry
#include "m11_crt_state_probe.c"
#undef entry

__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, void *, void *, DWORD, DWORD *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) void *__stdcall VirtualAlloc(void *, size_t, DWORD, DWORD);
__declspec(dllimport) int __stdcall VirtualProtect(void *, size_t, DWORD, DWORD *);
__declspec(dllimport) int __stdcall DeleteFileA(const char *);
__declspec(dllimport) void __stdcall Sleep(DWORD);

static int wrong;

static void check(const char *what, int ok) {
    say(what), say(ok ? ": ok\n" : ": WRONG\n");
    wrong += !ok;
    flush();
}

/// Before a call: `errno` and `_doserrno` are something to see change.
static void seed(void) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    *_errno() = 77, *__doserrno() = 77;
}

/// After it: these are what it left.
static int left(int errno_, DWORD dos) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    return *_errno() == errno_ && *__doserrno() == dos;
}

static void fill(void *at, int n) {
    for (int i = 0; i < n; i++)
        ((char *)at)[i] = '#';
}

static int is(const void *at, const char *want, int n) {
    for (int i = 0; i < n; i++)
        if (((const char *)at)[i] != want[i])
            return 0;
    return 1;
}

static int is_wide(const WCHAR *at, const char *want, int n) {
    for (int i = 0; i < n; i++)
        if (at[i] != (want[i] == '#' ? 0x2323 : want[i]))
            return 0;
    return 1;
}

static const char file[] = "m11_msvcrt_repairs.tmp";
static char b[64];
static WCHAR w[64];

// -------------------------------------------------------------- formatted text

static void formats(void) {
    F(int, _snprintf, (char *, size_t, const char *, ...));
    F(int, _snprintf_s, (char *, size_t, size_t, const char *, ...));
    F(int, _snwprintf_s, (WCHAR *, size_t, size_t, const WCHAR *, ...));
    F(int, sprintf_s, (char *, size_t, const char *, ...));
    F(int, sprintf, (char *, const char *, ...));
    F(int, sscanf, (const char *, const char *, ...));
    F(int, _snprintf_c, (char *, size_t, const char *, ...));
    F(int, _sprintf_p_l, (char *, size_t, const char *, void *, ...));
    fill(b, 64), seed();
    check("_snprintf in too little", _snprintf(b, 3, "abcd") == -1 && left(34, 77) && is(b, "abc#", 4));
    fill(b, 64), seed();
    check("_snprintf without room for the NUL", _snprintf(b, 3, "abc") == 3 && left(34, 77) && is(b, "abc#", 4));
    fill(b, 64), seed();
    check("_snprintf_s cuts", _snprintf_s(b, 5, (size_t)-1, "abcdefg") == -1 && left(34, 77) && is(b, "abcd\0#", 6));
    fill(b, 64), seed();
    check("sprintf_s in too little", sprintf_s(b, 5, "abcdefg") == -1 && left(34, 77) && is(b, "\0bcd\0#", 6));
    static const WCHAR seven[] = {'a', 'b', 'c', 'd', 'e', 'f', 'g', 0}, four[] = {'a', 'b', 'c', 'd', 0};
    fill(w, 128), seed();
    check("_snwprintf_s cuts the text without an error", _snwprintf_s(w, 4, (size_t)-1, seven) == -1 && left(77, 77) &&
                                                             is_wide(w, "abc\0#", 5));
    fill(w, 128), seed();
    check("_snwprintf_s cuts the NUL with one", _snwprintf_s(w, 4, (size_t)-1, four) == -1 && left(34, 77) &&
                                                    is_wide(w, "abc\0#", 5));
    fill(b, 64), seed();
    check("sprintf_s of a bad format", sprintf_s(b, 5, "ab%5%") == -1 && left(22, 77) && is(b, "\0b##\0#", 6));
    sprintf_s(b, 32, "%I6 %zs %ts", 1);
    check("sprintf_s takes a size without a type for text", is(b, "I6 zs ts", 9));
    sprintf(b, "%.1a", 1.5);
    check("%.1a", is(b, "0x1.8p+0", 9));
    sprintf(b, "%012.0A", 1.0);
    check("%012.0A has its zeros before 0X", is(b, "0000000X1P+0", 13));
    long long n = -1;
    check("sscanf %lln", sscanf("12", "%*d%lln", &n) == 0 && n == 0);
    fill(b, 64), seed();
    check("_snprintf_c counts without a buffer", _snprintf_c(0, 0, "abc") == 3 && left(77, 77));
    seed();
    check("_sprintf_p_l in too little", _sprintf_p_l(b, 3, "%2$s%1$s", 0, "a", "bcd") == -1 && left(34, 77));
}

// -------------------------------------------------------------------- numbers

static void numbers(void) {
    F(int, _atoi_l, (const char *, void *));
    F(int, _wtoi_l, (const WCHAR *, void *));
    F(double, strtod, (const char *, char **));
    F(int, _itoa_s, (int, char *, size_t, int));
    static const WCHAR big[] = {'-', '9', '9', '9', '9', '9', '9', '9', '9', '9', '9', 0};
    seed();
    check("_atoi_l of a number too large", _atoi_l("4294967296", 0) == 0x7fffffff && left(34, 77));
    seed();
    check("_wtoi_l of one too small", _wtoi_l(big, 0) == (int)0x80000000 && left(34, 77));
    seed();
    double tiny = strtod("-1e-400", 0);
    check("strtod loses the sign of an underflow", left(34, 77) && is(&tiny, "\0\0\0\0\0\0\0\0", 8));
    fill(b, 64), seed();
    check("_itoa_s in one", _itoa_s(5, b, 1, 10) == 34 && left(34, 77) && is(b, "\0##", 3));
    fill(b, 64), seed();
    check("_itoa_s of a negative number in two", _itoa_s(-5, b, 2, 10) == 34 && left(34, 77) && is(b, "\0##", 3));
}

// ----------------------------------------------------------- errors and strings

static void errors(void) {
    F(int, _strerror_s, (char *, size_t, const char *));
    F(int, _wcsnicoll, (const WCHAR *, const WCHAR *, size_t));
    F(int, strncmp, (const char *, const char *, size_t));
    F(int, wcsncmp, (const WCHAR *, const WCHAR *, size_t));
    F(int *, _errno, (void));
    static const WCHAR a[] = {'a', 0}, k[] = {'k', 0};
    seed(), *_errno() = 2;
    fill(b, 64);
    check("_strerror_s whose prefix does not fit", _strerror_s(b, 2, "cB") == 0 && left(34, 77) && is(b, "R\0#", 3));
    check("_wcsnicoll of no characters compares all", _wcsnicoll(k, a, 0) == 10);
    int one = sizeof(void *) == 8 ? 1 : 10;
    check("strncmp gives a sign, in 32 bits the difference", strncmp("k", "a", 2) == one && strncmp("a", "k", 2) == -one);
    check("wcsncmp gives the difference", wcsncmp(k, a, 2) == 10 && wcsncmp(a, k, 2) == -10);
}

// -------------------------------------------------------------- files and names

static void files(void) {
    F(void *, fopen, (const char *, const char *));
    F(void *, freopen, (const char *, const char *, void *));
    F(int, fclose, (void *));
    F(int, setvbuf, (void *, char *, int, size_t));
    F(const char *, _getcwd, (char *, int));
    F(intptr_t, _get_osfhandle, (int));
    F(int, _dup, (int));
    F(int, _dup2, (int, int));
    F(int, _close, (int));
    F(const char *, setlocale, (int, const char *));
    F(int, fgetc, (void *));
    static const char *const modes[] = {"rwb", "aw", "ww"};
    int ok = 1;
    for (int i = 2; i >= 0; i--) {
        void *f = fopen(file, modes[i]);
        ok &= !!f;
        if (f)
            fclose(f);
    }
    check("fopen in the modes rwb, aw and ww", ok);
    seed();
    check("fopen of no name", !fopen("", "r") && left(22, 77));
    void *f = fopen(file, "w");
    seed();
    check("fgetc of a stream that writes", fgetc(f) == -1 && left(77, 77));
    static char own[64];
    check("setvbuf takes an even size", setvbuf(f, own, 0, 9) == 0 && *(int *)((char *)f + (sizeof(void *) == 8 ? 36 : 24)) == 8);
    seed();
    check("freopen without a name", !freopen(0, "r", f) && left(22, 77));
    fclose(f);
    seed();
    check("_getcwd in less than nothing", !_getcwd(b, -1) && left(34, 77));
    seed();
    check("_get_osfhandle(-1)", _get_osfhandle(-1) == -1 && left(9, 77));
    int kept = _dup(1);
    seed();
    check("_dup2 to a number too large", _dup2(kept, 99999) == -1 && left(9, 0));
    _close(kept);
    seed();
    check("setlocale leaves errno 0", !!setlocale(0, "English_United States.1252") && left(0, 77));
    setlocale(0, "C");
}

// ------------------------------------------------------- the end of a page

/// `text` without a NUL, at the end of the last page there is.
static char *at_the_end(const char *text, int n) {
    static char *pages;
    DWORD old;
    if (!pages) {
        pages = VirtualAlloc(0, 8192, 0x3000, 4);
        VirtualProtect(pages + 4096, 4096, 1, &old);
    }
    for (int i = 0; i < n; i++)
        pages[4096 - n + i] = text[i];
    return pages + 4096 - n;
}

static void ends_of_pages(void) {
    static const char *const dlls[] = {"msvcrt.dll", "ucrtbase.dll"};
    const char *was = dll;
    HANDLE its = module;
    for (int i = 0; i < 2; i++) {
        dll = dlls[i], module = LoadLibraryA(dll);
        F(int, _setmbcp, (int));
        F(int, _mbsncmp, (const char *, const char *, size_t));
        F(char *, _mbsncpy, (char *, const char *, size_t));
        F(char *, _mbsncat, (char *, const char *, size_t));
        F(char *, _mbsninc, (const char *, size_t));
        F(size_t, _mbsnbcnt, (const char *, size_t));
        F(size_t, _mbsnccnt, (const char *, size_t));
        F(int, _mbsncpy_s, (char *, size_t, const char *, size_t));
        F(int, _mbsncat_s, (char *, size_t, const char *, size_t));
        _setmbcp(932);
        char *s = at_the_end("a\x82\x60", 3);
        int ok = _mbsnbcnt(s, 2) == 3;
        ok &= _mbsnccnt(s, 3) == 2;
        ok &= _mbsninc(s, 2) == s + 3;
        ok &= _mbsncmp(s, "a\x82\x60", 2) == 0;
        fill(b, 64);
        ok &= _mbsncpy(b, s, 2) == b && is(b, "a\x82\x60#", 4);
        b[0] = 'x', b[1] = 0;
        ok &= _mbsncat(b, s, 2) == b && is(b, "xa\x82\x60\0", 5);
        fill(b, 64);
        ok &= _mbsncpy_s(b, 8, s, 2) == 0 && is(b, "a\x82\x60\0", 4);
        b[1] = 0;
        ok &= _mbsncat_s(b, 8, s, 2) == 0 && is(b, "aa\x82\x60\0", 5);
        _setmbcp(0);
        say(dll), check(" reads no multibyte text behind the count", ok);
    }
    dll = was, module = its;
}

// ------------------------------------------------------- texts that change

static volatile char changing[64];
static volatile WCHAR changing_wide[64];

/// The texts are of 40 characters or of 41: where the first ends, the second goes on.
static DWORD __stdcall changes(void *unused) {
    (void)unused;
    for (;;) {
        changing[40] = 0, changing_wide[40] = 0;
        changing[40] = 'x', changing_wide[40] = 'x';
    }
}

/// A copy of a text that another thread changes ends somewhere.
static void changing_texts(void) {
    F(char *, strcpy, (char *, const char *));
    F(char *, strcat, (char *, const char *));
    F(WCHAR *, wcscpy, (WCHAR *, const WCHAR *));
    F(WCHAR *, wcscat, (WCHAR *, const WCHAR *));
    int bad[4] = {0, 0, 0, 0};
    for (int i = 0; i < 41; i++)
        changing[i] = 'x', changing_wide[i] = 'x';
    CreateThread(0, 0, changes, 0, 0, 0);
    for (int i = 0; i < 2000000; i++) {
        b[40] = b[41] = '#';
        strcpy(b, (const char *)changing);
        bad[0] += b[40] && b[41];
        b[0] = 0, b[40] = b[41] = '#';
        strcat(b, (const char *)changing);
        bad[1] += b[40] && b[41];
        w[40] = w[41] = '#';
        wcscpy(w, (const WCHAR *)changing_wide);
        bad[2] += w[40] && w[41];
        w[0] = 0, w[40] = w[41] = '#';
        wcscat(w, (const WCHAR *)changing_wide);
        bad[3] += w[40] && w[41];
    }
    check("strcpy of a text that changes has an end", !bad[0]);
    check("strcat of a text that changes has an end", !bad[1]);
    check("wcscpy of a text that changes has an end", !bad[2]);
    check("wcscat of a text that changes has an end", !bad[3]);
}

// ------------------------------------------------------------- waiting threads

static volatile long stop;

static DWORD __stdcall opens(void *unused) {
    (void)unused;
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, fputs, (const char *, void *));
    for (int i = 0; i < 3000 && !stop; i++) {
        void *f = fopen("NUL", "w");
        if (f)
            fputs("text", f), fclose(f);
    }
    return 0;
}

static DWORD __stdcall flushes(void *unused) {
    (void)unused;
    F(int, fflush, (void *));
    F(int, _flushall, (void));
    for (int i = 0; i < 3000 && !stop; i++)
        fflush(0), _flushall();
    return 0;
}

static void streams_of_threads(void) {
    HANDLE threads[4];
    for (int i = 0; i < 4; i++)
        threads[i] = CreateThread(0, 0, i & 1 ? flushes : opens, 0, 0, 0);
    int ok = 1;
    for (int i = 0; i < 4; i++)
        ok &= WaitForSingleObject(threads[i], 20000) == 0;
    stop = 1;
    check("threads that open and flush streams end", ok);
}

void entry(void) {
    dll = "msvcrt.dll";
    module = LoadLibraryA(dll);
    formats();
    numbers();
    errors();
    files();
    ends_of_pages();
    changing_texts();
    streams_of_threads();
    DeleteFileA(file);
    say("wrong: "), number(wrong), say("\n");
    flush();
    ExitProcess((unsigned)wrong);
}
