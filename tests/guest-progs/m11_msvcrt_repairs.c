// level: kernel32-only
// cflags: -fno-builtin
//
// What the typed rework repaired in msvcrt.dll (D1464), each line as native runs C11 to
// C35 (docs/m11-evidence/typed/) have it: formatted text, numbers, names, streams, the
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
__declspec(dllimport) DWORD __stdcall GetCurrentProcessId(void);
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
    long long n = -1, kept = -1;
    check("sscanf %lln", sscanf("12x", "%*d%lln", &n) == 0 && n == 0);
    check("sscanf stops where the input ends", sscanf("12", "%*d%lln", &kept) == 0 && kept == -1 && sscanf("12", "%*d %n", &kept) == 0 &&
                                                   kept == -1 && sscanf("12", "%*d%n", &kept) == 0 && (int)kept == 2);
    n = -1;
    check("but not behind characters by number", sscanf("1", "%*c%hn", &n) == 0 && (short)n == 1);
    n = -1;
    check("and not where a field is full", sscanf("12", "%*2d%hn", &n) == 0 && (short)n == 2);
    n = -1;
    check("but for a floating one", sscanf("12", "%*2f%hn", &n) == 0 && (short)n == -1);
    fill(b, 64), seed();
    check("_snprintf_c counts without a buffer", _snprintf_c(0, 0, "abc") == 3 && left(77, 77));
    seed();
    check("_sprintf_p_l in too little", _sprintf_p_l(b, 3, "%2$s%1$s", 0, "a", "bcd") == -1 && left(34, 77) && is(b, "bc\0", 3));
    fill(b, 64), seed();
    check("_sprintf_p_l without room for the NUL", _sprintf_p_l(b, 4, "%2$s%1$s", 0, "a", "bcd") == -1 && left(34, 77) && is(b, "bcd\0#", 5));
    fill(b, 64), seed();
    check("_sprintf_p_l of one more", _sprintf_p_l(b, 5, "%2$s%1$s", 0, "a", "bcd") == 4 && left(0, 77) && is(b, "bcda\0#", 6));
    fill(b, 64), seed();
    check("_sprintf_p_l without a conversion", _sprintf_p_l(b, 5, "a%%b", 0) == 3 && left(77, 77) && is(b, "a%b\0#", 5));
    fill(b, 64), seed();
    check("_sprintf_p_l takes one argument as one type", _sprintf_p_l(b, 60, "%1$d%1$s", 0, "ab") == -1 && left(22, 77) && b[0] == '#');
    fill(b, 64), seed();
    check("_sprintf_p_l whose first conversion has no number", _sprintf_p_l(b, 60, "%s%1$s", 0, "ab") == -1 && left(22, 77) && is(b, "ab#", 3));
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
    F(int, atoi, (const char *));
    F(long, strtol, (const char *, char **, int));
    F(long long, _atoi64, (const char *));
    F(long long, _atoi64_l, (const char *, void *));
    F(double, atof, (const char *));
    seed();
    check("atoi clears errno", atoi("12") == 12 && left(0, 77));
    seed();
    check("_atoi_l of no text", _atoi_l(0, 0) == 0 && left(22, 77));
    seed();
    check("strtol clears errno", strtol("x", 0, 10) == 0 && left(0, 77));
    seed();
    check("strtod clears errno", strtod("1.5", 0) == 1.5 && left(0, 77));
    seed();
    check("atof and _atoi64 leave it", atof("1.5") == 1.5 && _atoi64("12") == 12 && _atoi64(0) == 0 && left(77, 77));
    seed();
    check("_atoi64_l of no text", _atoi64_l(0, 0) == 0 && left(22, 77));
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

/// The one case that Windows has beyond 0xFFFF, the Deseret letters'.
static void two_units(void) {
    F(const char *, setlocale, (int, const char *));
    F(WCHAR *, _wcslwr, (WCHAR *));
    WCHAR big[] = {0xD801, 0xDC00, 'A', 0xDC00, 0};
    _wcslwr(big);
    int ok = big[1] == 0xDC00 && big[2] == 'a';
    setlocale(0, "English_United States.1252");
    _wcslwr(big);
    check("_wcslwr of a pair, but not in C", ok && big[0] == 0xD801 && big[1] == 0xDC28 && big[3] == 0xDC00);
    setlocale(0, "C");
}

// -------------------------------------------------------------- files and names

/// A name of `tmpnam`'s kind: `letter`, letters or digits, a point and `behind`.
static int named(const char *name, char letter, const char *behind) {
    if (name[0] != '\\' || name[1] != letter)
        return 0;
    int i = 2;
    while ((name[i] >= '0' && name[i] <= '9') || (name[i] >= 'a' && name[i] <= 'z'))
        i++;
    if (i == 2 || name[i++] != '.')
        return 0;
    for (; *behind; behind++)
        if (name[i++] != *behind)
            return 0;
    return !name[i];
}

static void temporary_names(void) {
    F(char *, tmpnam, (char *));
    F(int, tmpnam_s, (char *, size_t));
    F(char *, _tempnam, (const char *, const char *));
    F(int, _putenv, (const char *));
    F(void, free, (void *));
    int ok = named(tmpnam(0), 's', ""), checked = tmpnam_s(b, 14) == 0 && named(b, 's', "");
    ok &= named(tmpnam(0), 's', "1");
    checked &= tmpnam_s(b, 14) == 0 && named(b, 's', "1");
    check("tmpnam counts for itself", ok);
    check("tmpnam_s counts for itself", checked);
    char digits[8];
    int n = 0;
    for (DWORD pid = GetCurrentProcessId(); pid; pid /= 32)
        digits[n++] = "0123456789abcdefghijklmnopqrstuv"[pid % 32];
    ok = b[2 + n] == '.';
    for (int i = 2; n--; i++)
        ok &= b[i] == digits[n];
    check("their middle is the process's number in base 32", ok);
    _putenv("TMP=C:\\m11 none");
    seed();
    char *name = _tempnam("C:\\Windows\\", "ab");
    check("_tempnam in the caller's directory", left(2, 2) && name && is(name, "C:\\Windows\\ab", 13) && name[13] != '\\');
    free(name), seed();
    name = _tempnam("C:\\m11 none", "ab");
    check("_tempnam in the root", left(2, 2) && name && is(name, "\\ab", 3));
    free(name), _putenv("TMP=C:\\Windows\\System32\\kernel32.dll");
    seed();
    name = _tempnam("C:\\Windows", "ab");
    check("_tempnam takes a file for a directory", left(77, 3) && name && is(name, "C:\\Windows\\System32\\kernel32.dll\\ab", 34));
    free(name), _putenv("TMP=");
}

/// `errno` of a name that was asked for just before stays.
static void known_locales(void) {
    F(const char *, setlocale, (int, const char *));
    setlocale(0, ".437"), seed();
    int ok = setlocale(0, "English") && left(0, 77);
    seed();
    ok &= setlocale(0, "English_United States.1252") && setlocale(2, "English") && !setlocale(0, "nowhere") && left(77, 77);
    ok &= setlocale(0, "C") && setlocale(0, "English") && left(77, 77);
    check("setlocale of the last name again", ok);
    setlocale(0, "C");
}

/// What msvcrt_stdio does not print because Wine answers it differently (native run C11).
static void small_files(void) {
    F(int, _open, (const char *, int, ...));
    F(int, _close, (int));
    F(int, _setmode, (int, int));
    F(long long, _lseeki64, (int, long long, int));
    F(int, _access, (const char *, int));
    F(int, _stat64, (const char *, void *));
    F(void *, fopen, (const char *, const char *));
    F(int, fclose, (void *));
    F(int, setvbuf, (void *, char *, int, size_t));
    check("_fmode is 0 at first", *(int *)find("_fmode") == 0);
    seed();
    int fd = _open(file, 0x302, 0x180);
    check("_open looks for the end of an empty text", fd >= 3 && left(22, 131));
    seed();
    check("_setmode of no mode", _setmode(fd, 0x1234) == -1 && left(22, 77));
    seed();
    check("_lseeki64 from no origin", _lseeki64(fd, 0, 7) == -1 && left(22, 87));
    _close(fd), seed();
    check("_access of a file there is", _access(file, 0) == 0 && left(77, 77));
    void *f = fopen(file, "r");
    check("setvbuf of its own takes an even size", setvbuf(f, 0, 0, 101) == 0 && *(int *)((char *)f + (sizeof(void *) == 8 ? 36 : 24)) == 100);
    fclose(f), seed();
    check("_stat64 of no file", _stat64("m11 none.txt", w) == -1 && left(2, 2));
    seed();
    check("_stat64 of a pattern", _stat64("*.tmp", w) == -1 && left(2, 2));
}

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
    static const char *const modes[] = {"rwb", "aw", "rab", "ww", "wa"};
    int ok = 1;
    for (int i = 4; i >= 0; i--) {
        void *f = fopen(file, modes[i]);
        ok &= !!f;
        if (f)
            fclose(f);
    }
    check("fopen in the modes wa, ww, rab, aw and rwb", ok);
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
    setlocale(0, ".437"), seed();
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

/// The texts are of 40 characters or of 41: where the first ends, the second goes on.
static DWORD __stdcall changes(void *unused) {
    (void)unused;
    for (;;) {
        changing[40] = 0;
        changing[40] = 'x';
    }
}

/// A copy of a text that another thread changes ends somewhere. The wide functions of
/// Windows do not see to that (native run C32).
static void changing_texts(void) {
    F(char *, strcpy, (char *, const char *));
    F(char *, strcat, (char *, const char *));
    int bad[2] = {0, 0};
    for (int i = 0; i < 41; i++)
        changing[i] = 'x';
    CreateThread(0, 0, changes, 0, 0, 0);
    for (int i = 0; i < 2000000; i++) {
        b[40] = b[41] = '#';
        strcpy(b, (const char *)changing);
        bad[0] += b[40] && b[41];
        b[0] = 0, b[40] = b[41] = '#';
        strcat(b, (const char *)changing);
        bad[1] += b[40] && b[41];
    }
    check("strcpy of a text that changes has an end", !bad[0]);
    check("strcat of a text that changes has an end", !bad[1]);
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
    two_units();
    temporary_names();
    known_locales();
    small_files();
    files();
    ends_of_pages();
    changing_texts();
    streams_of_threads();
    DeleteFileA(file);
    say("wrong: "), number(wrong), say("\n");
    flush();
    ExitProcess((unsigned)wrong);
}
