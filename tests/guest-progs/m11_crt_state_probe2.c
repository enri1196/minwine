// level: kernel32-only
// cflags: -fno-builtin
//
// The second round of m11_crt_state_probe (D1463): what ucrtbase.dll and msvcrt.dll do
// - in a process that has no standard handles;
// - when the table of descriptors is full, with the standard handles as 0 to 2 change,
//   and with a file that something else has open;
// - with a stream's mode, wide formats on a binary stream, characters that the locale
//   has not, an end of file that goes away, and no buffer;
// - with times at their limits, buffers too small and results at NULL;
// - with a callback at the end of a thread, run by _cexit;
// - when a 32-bit polynomial's coefficients end with a fault.
// It only observes. Its files are its own, in the current directory, and are gone
// after it.
#define entry first_round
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
typedef struct {
    DWORD code, flags;
    void *next, *address;
    DWORD count;
    void *info[15];
} RECORD;
typedef struct {
    RECORD *record;
    void *context;
} POINTERS;

__declspec(dllimport) HANDLE __stdcall CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
__declspec(dllimport) int __stdcall ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
__declspec(dllimport) int __stdcall DeleteFileA(const char *);
__declspec(dllimport) int __stdcall CreateDirectoryA(const char *, void *);
__declspec(dllimport) int __stdcall RemoveDirectoryA(const char *);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) int __stdcall SetStdHandle(DWORD, HANDLE);
__declspec(dllimport) DWORD __stdcall GetLastError(void);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *, const char *,
                                                   STARTUPINFOA *, PROCESS_INFORMATION *);
__declspec(dllimport) void *__stdcall AddVectoredExceptionHandler(DWORD, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitThread(DWORD);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, void *, void *, DWORD, DWORD *);

static int ucrt;
static int calls;

static void __cdecl counting(const WCHAR *a, const WCHAR *b, const WCHAR *c, unsigned d, intptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    calls++;
}

static void seed(void) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    *_errno() = 77;
    *__doserrno() = 77;
    calls = 0;
}

/// `what` gave `v`, and what it left.
static void answer(const char *what, long long v) {
    F(int *, _errno, (void));
    F(DWORD *, __doserrno, (void));
    int e = *_errno();
    long long d = *__doserrno();
    say(dll), put(' '), say(what), say(" = "), number(v), say(" ("), number(e), put(' '), number(d);
    say(calls ? " handler)\n" : ")\n");
}

#define ASK(what, call) \
    do { \
        seed(); \
        long long v_ = (long long)(call); \
        answer(what, v_); \
    } while (0)

/// 1 for a pointer, 0 for NULL.
#define OK(p) ((p) != 0)

static void *stream(int i) {
    F(void *, __acrt_iob_func, (unsigned));
    F(char *, __iob_func, (void));
    return ucrt ? __acrt_iob_func((unsigned)i) : (void *)(__iob_func() + i * (sizeof(void *) == 8 ? 48 : 32));
}

static HANDLE bytes_of(const char *path) { return CreateFileA(path, 0x80000000, 7, 0, 3, 0, 0); }

/// The first bytes of a file.
static void holds(const char *what, const char *path) {
    char b[64];
    DWORD n = 0;
    HANDLE h = bytes_of(path);
    ReadFile(h, b, sizeof b, &n, 0);
    CloseHandle(h);
    say(dll), put(' '), say(what), say(" holds "), number(n), put(' ');
    for (DWORD i = 0; i < n; i++)
        unit((unsigned char)b[i]), put(' ');
    say("\n");
}

static void make(const char *path, const char *data, int n) {
    DWORD done;
    HANDLE h = CreateFileA(path, 0x40000000, 7, 0, 2, 0, 0);
    WriteFile(h, data, (DWORD)n, &done, 0);
    CloseHandle(h);
}

// ------------------------------------------------------------ standard handles

static void standard(void) {
    F(int, _fileno, (void *));
    F(intptr_t, _get_osfhandle, (int));
    F(int, _isatty, (int));
    F(int, _write, (int, const void *, unsigned));
    F(int, _open, (const char *, int, int));
    F(int, _close, (int));
    F(int, fputs, (const char *, void *));
    F(int, fputc, (int, void *));
    F(int, fgetc, (void *));
    F(int, fflush, (void *));
    F(int, ferror, (void *));
    F(int, puts, (const char *));
    F(size_t, fwrite, (const void *, size_t, size_t, void *));
    F(void *, freopen, (const char *, const char *, void *));
    for (int i = 0; i < 3; i++) {
        ASK("_fileno", _fileno(stream(i)));
        ASK("_get_osfhandle", _get_osfhandle(i));
        ASK("_isatty", _isatty(i));
        ASK("_write", _write(i, "x", 1));
    }
    ASK("fputs", fputs("x", stream(1)));
    ASK("fputc", fputc('x', stream(1)));
    ASK("puts", puts("x"));
    ASK("fwrite", fwrite("x", 1, 1, stream(1)));
    ASK("fflush", fflush(stream(1)));
    ASK("ferror", ferror(stream(1)));
    ASK("fgetc", fgetc(stream(0)));
    int fd = _open(name, 0x8302, 0x180);
    ASK("the first _open", fd);
    ASK("_close", _close(fd));
    ASK("freopen", OK(freopen(name, "w", stream(1))));
    ASK("_fileno", _fileno(stream(1)));
    ASK("fputs", fputs("x", stream(1)));
    ASK("fflush", fflush(stream(1)));
}

// ------------------------------------------------------------------ descriptors

static void descriptors(void) {
    F(int, _open, (const char *, int, int));
    F(int, _close, (int));
    F(int, _dup, (int));
    F(int, _dup2, (int, int));
    F(int, _isatty, (int));
    F(int, _pipe, (int *, unsigned, int));
    F(int, _open_osfhandle, (intptr_t, int));
    F(intptr_t, _get_osfhandle, (int));
    F(int, _rmdir, (const char *));
    F(int, _unlink, (const char *));
    F(int, _mkdir, (const char *));
    F(int, _access, (const char *, int));
    F(void *, fopen, (const char *, const char *));
    F(int, _fstat32, (int, void *));
    F(int, _fstat64, (int, void *));
    F(int, _stat32, (const char *, void *));
    F(int, _stat64, (const char *, void *));
    make(name, "abc", 3);
    ASK("_isatty(50)", _isatty(50));
    ASK("_rmdir of a file", _rmdir(name));
    _mkdir("m11_crt_state.dir");
    ASK("_unlink of a folder", _unlink("m11_crt_state.dir"));
    ASK("_mkdir again", _mkdir("m11_crt_state.dir"));
    ASK("_open of a folder", _open("m11_crt_state.dir", 0, 0));
    ASK("fopen of a folder", OK(fopen("m11_crt_state.dir", "r")));
    ASK("_access of a folder", _access("m11_crt_state.dir", 2));
    _rmdir("m11_crt_state.dir");
    int fd = _open(name, 3, 0);
    ASK("_open with access 3", fd);
    if (fd >= 0)
        _close(fd);
    ASK("_open O_EXCL", _open(name, 0x502, 0x180));
    static const char *const stats[] = {"_fstat32(99)", "_fstat64(99)", "_stat32(missing)", "_stat64(missing)"};
    for (int k = 0; k < 4; k++) {
        unsigned char b[128];
        for (int i = 0; i < 128; i++)
            b[i] = 0xCC;
        seed();
        int r = -9;
        if (k == 0 && _fstat32)
            r = _fstat32(99, b);
        if (k == 1)
            r = _fstat64(99, b);
        if (k == 2 && _stat32)
            r = _stat32("m11_crt_state.none", b);
        if (k == 3)
            r = _stat64("m11_crt_state.none", b);
        answer(stats[k], r);
        say("  its first bytes "), unit(b[0]), put(' '), unit(b[8]), put(' '), unit(b[30]), say("\n");
    }
    // The standard handles and what stands at 0 to 2.
    HANDLE was = GetStdHandle((DWORD)-11), in = GetStdHandle((DWORD)-10);
    fd = _open(name, 0x8002, 0);
    int kept = _dup(1);
    ASK("_dup2 to 1", _dup2(fd, 1));
    say(dll), say(" the standard output is now that of 1: "), number(GetStdHandle((DWORD)-11) == (HANDLE)_get_osfhandle(1));
    say(", what it was: "), number(GetStdHandle((DWORD)-11) == was), say("\n");
    ASK("_dup2 back", _dup2(kept, 1));
    say(dll), say(" the standard output is now that of 1: "), number(GetStdHandle((DWORD)-11) == (HANDLE)_get_osfhandle(1)), say("\n");
    SetStdHandle((DWORD)-11, was);
    _close(kept);
    int zero = _dup(0);
    ASK("_close(0)", _close(0));
    say(dll), say(" the standard input is NULL: "), number(GetStdHandle((DWORD)-10) == 0), say(", what it was: ");
    number(GetStdHandle((DWORD)-10) == in), say("\n");
    int again = _open(name, 0x8000, 0);
    say(dll), say(" the next _open gives "), number(again), say(", the standard input is its: ");
    number(GetStdHandle((DWORD)-10) == (HANDLE)_get_osfhandle(again)), say("\n");
    if (zero >= 0) {
        _dup2(zero, 0);
        _close(zero);
    } else if (again == 0)
        _close(0);
    SetStdHandle((DWORD)-10, in);
    _close(fd);
    // A full table.
    static int open[16384];
    int n = 0;
    for (;;) {
        seed();
        int one = _open(name, 0x8000, 0);
        if (one < 0 || n == 16384) {
            answer("_open with a full table", one);
            break;
        }
        open[n++] = one;
    }
    say(dll), say(" the last is "), number(n ? open[n - 1] : -1), say("\n");
    ASK("_dup with a full table", _dup(open[0]));
    HANDLE h = bytes_of(name);
    ASK("_open_osfhandle with a full table", _open_osfhandle((intptr_t)h, 0));
    CloseHandle(h);
    int two[2] = {5, 5};
    ASK("_pipe with a full table", _pipe(two, 64, 0x8000));
    say("  its two "), number(two[0]), put(' '), number(two[1]), say("\n");
    ASK("fopen with a full table", OK(fopen(name, "r")));
    _close(open[--n]);
    two[0] = two[1] = 5;
    ASK("_pipe with one left", _pipe(two, 64, 0x8000));
    say("  its two "), number(two[0]), put(' '), number(two[1]), say("\n");
    int left = _open(name, 0x8000, 0);
    say(dll), say(" one is left after it: "), number(left >= 0), say("\n");
    if (left >= 0)
        _close(left);
    while (n)
        _close(open[--n]);
}

// ---------------------------------------------------------------------- streams

static const char *const modes[] = {
    " r",  "r ",  "r  ",  "r b",  "rb+", "r+b", "rt",  "rbt", "rr",   "rw",        "rx",           "wx",  "w+x",
    "rD",  "rT",  "rS",   "rR",   "rN",  "rc",  "rn",  "rcn", "r,",   "r+ ,b",     "r, ccs=UTF-8", "rb, ccs=UTF-8",
    "a+t", "w, ccs=x", "r, ccs = UTF-8", "r, CCS=UTF-8", "rq", "R", "+r", "",
};

static void streams(void) {
    F(void *, fopen, (const char *, const char *));
    F(int, fopen_s, (void **, const char *, const char *));
    F(void *, _fdopen, (int, const char *));
    F(int, fclose, (void *));
    F(int, _open, (const char *, int, int));
    F(int, _close, (int));
    F(int, _write, (int, const void *, unsigned));
    F(int, _fileno, (void *));
    F(int, _tell, (int));
    F(int, fgetc, (void *));
    F(int, feof, (void *));
    F(int, fputc, (int, void *));
    F(int, fputs, (const char *, void *));
    F(int, ferror, (void *));
    F(int, setvbuf, (void *, char *, int, size_t));
    F(WCHAR, fputwc, (WCHAR, void *));
    F(WCHAR, fgetwc, (void *));
    F(int, fputws, (const WCHAR *, void *));
    F(const char *, setlocale, (int, const char *));
    F(int, fwprintf, (void *, const WCHAR *, ...));
    F(int, fwscanf, (void *, const WCHAR *, ...));
    F(int, __stdio_common_vfwprintf, (unsigned long long, void *, const WCHAR *, void *, __builtin_va_list));
    F(int, __stdio_common_vfwscanf, (unsigned long long, void *, const WCHAR *, void *, __builtin_va_list));
    static const char other[] = "m11_crt_state.new";
    make(name, "ab\r\n12 x\r\n", 10);
    for (size_t i = 0; i < sizeof modes / sizeof *modes; i++) {
        DeleteFileA(other);
        seed();
        void *f = fopen(modes[i][0] == 'w' || modes[i][0] == 'a' ? other : name, modes[i]);
        say("mode \""), say(modes[i]), say("\" ");
        answer("fopen", OK(f));
        if (f) {
            ASK("  fputc", fputc('z', f));
            ASK("  fclose", fclose(f));
        }
        int fd = _open(name, 0x8002, 0);
        seed();
        f = _fdopen(fd, modes[i]);
        answer("  _fdopen", OK(f));
        if (f)
            fclose(f);
        else
            _close(fd);
        make(name, "ab\r\n12 x\r\n", 10);
    }
    DeleteFileA(other);
    // Who else may open it.
    static const char *const how[] = {"r", "w", "r+"};
    for (int i = 0; i < 3; i++) {
        make(name, "ab\r\n12 x\r\n", 10);
        void *f = 0;
        if (fopen_s) {
            ASK("fopen_s", fopen_s(&f, name, how[i]));
            for (int k = 1; k < 4; k++) {
                HANDLE h = CreateFileA(name, k == 1 ? 0x80000000 : k == 2 ? 0x40000000 : 0xC0000000, 7, 0, 3, 0, 0);
                say("  "), say(how[i]), say(k == 1 ? " read " : k == 2 ? " write " : " both "), number(h != (HANDLE)-1);
                if (h != (HANDLE)-1)
                    CloseHandle(h);
            }
            say("\n");
            if (f)
                fclose(f);
        }
        f = fopen(name, how[i]);
        HANDLE h = CreateFileA(name, 0xC0000000, 7, 0, 3, 0, 0);
        say(dll), say(" fopen "), say(how[i]), say(" both "), number(h != (HANDLE)-1), say("\n");
        if (h != (HANDLE)-1)
            CloseHandle(h);
        if (f)
            fclose(f);
    }
    // Wide formats and characters, on a text and on a binary stream.
    static const WCHAR format[] = {'a', '%', 'd', 0x20AC, '\n', 0}, plain[] = {'a', 0xE9, '\n', 0}, euro[] = {'b', 0x20AC, 'c', 0};
    static const WCHAR lc[] = {'<', '%', 'c', '>', 0}, in[] = {'%', 'd', 0};
    static const char *const kinds[] = {"w", "wb"};
    static const char *const where[] = {"C", "English_United States.1252"};
    for (int l = 0; l < 2; l++)
        for (int i = 0; i < 2; i++) {
            setlocale(0, where[l]);
            say("mode "), say(kinds[i]), say(" in "), say(where[l]), say("\n");
            struct {
                void *a, *b;
            } args = {(void *)7, (void *)8};
            void *f = fopen(name, kinds[i]);
            ASK("fwprintf of a missing character", ucrt ? __stdio_common_vfwprintf(0, f, format, 0, (void *)&args) : fwprintf(f, format, 7));
            args.a = (void *)0x20AC;
            ASK("ferror", ferror(f));
            ASK("fwprintf of it as an argument", ucrt ? __stdio_common_vfwprintf(0, f, lc, 0, (void *)&args) : fwprintf(f, lc, 0x20AC));
            ASK("fputws", fputws(euro, f));
            ASK("fputws", fputws(plain, f));
            ASK("fputwc", fputwc(0x20AC, f));
            ASK("fputwc", fputwc(0xE9, f));
            ASK("ferror", ferror(f));
            ASK("fclose", fclose(f));
            holds("the file", name);
            make(name, "4\0" "2\0 \0", 6);
            f = fopen(name, i ? "rb" : "r");
            int got = -1;
            args.a = &got;
            ASK("fwscanf of wide text", ucrt ? __stdio_common_vfwscanf(0, f, in, 0, (void *)&args) : fwscanf(f, in, &got));
            say("  it is "), number(got), say("\n");
            fclose(f);
            make(name, "4\0" "2\0 \0", 5);
            f = fopen(name, i ? "rb" : "r");
            for (int k = 0; k < 6; k++)
                ASK("fgetwc", (WCHAR)fgetwc(f));
            fclose(f);
        }
    setlocale(0, "C");
    // An end that goes away.
    make(name, "ab", 2);
    void *f = fopen(name, "r");
    fgetc(f), fgetc(f);
    ASK("fgetc at the end", fgetc(f));
    int fd = _open(name, 0x8009, 0);
    _write(fd, "cd", 2);
    _close(fd);
    ASK("fgetc with more there", fgetc(f));
    ASK("feof", feof(f));
    fclose(f);
    // No buffer.
    make(name, "a\r\nb\rc\x1a" "d", 8);
    static const char *const reading[] = {"r", "rb"};
    for (int i = 0; i < 2; i++) {
        f = fopen(name, reading[i]);
        ASK("setvbuf none", setvbuf(f, 0, 4, 0));
        for (int k = 0; k < 9; k++) {
            int c = fgetc(f);
            say("  "), number(c), put('@'), number(_tell(_fileno(f)));
        }
        say("\n");
        ASK("setvbuf 1", setvbuf(f, 0, 0, 1));
        ASK("setvbuf bad", setvbuf(f, 0, 3, 100));
        fclose(f);
    }
    ASK("_fileno of a closed stream", _fileno(f));
    ASK("fputs to a stream that reads", (f = fopen(name, "r"), fputs("x", f)));
    ASK("ferror", ferror(f));
    fclose(f);
}

// ------------------------------------------------------------------------ times

static void times(void) {
    F(void *, _gmtime64, (const long long *));
    F(void *, _localtime64, (const long long *));
    F(void *, _gmtime32, (const int *));
    F(void *, _localtime32, (const int *));
    F(char *, _ctime64, (const long long *));
    F(double, _difftime64, (long long, long long));
    F(double, _difftime32, (int, int));
    F(int, _gcvt_s, (char *, size_t, double, int));
    F(int, _ecvt_s, (char *, size_t, double, int, int *, int *));
    F(int, _fcvt_s, (char *, size_t, double, int, int *, int *));
    F(int, _strdate_s, (char *, size_t));
    F(char *, _strdate, (char *));
    F(int, tmpnam_s, (char *, size_t));
    F(char *, tmpnam, (char *));
    F(double, remquo, (double, double, int *));
    F(double, frexp, (double, int *));
    F(unsigned char *, _mbsupr, (unsigned char *));
    F(unsigned char *, _mbslwr, (unsigned char *));
    F(char *, _strlwr, (char *));
    F(WCHAR *, _wcslwr, (WCHAR *));
    F(int, _ftime64_s, (void *));
    F(DWORD, _setsystime, (void *, DWORD));
    static const long long at[] = {-1, -43199, -43200, -43201, -86400, 32535215999, 32535244799, 32535244800, 32536850399, 32536850400,
                                   910670515199, 910670515200};
    for (size_t i = 0; i < sizeof at / sizeof *at; i++) {
        say("at "), number(at[i]), say("\n");
        ASK("_gmtime64", OK(_gmtime64(&at[i])));
        ASK("_localtime64", OK(_localtime64(&at[i])));
        ASK("_ctime64", OK(_ctime64(&at[i])));
        int t = (int)at[i];
        if (t == at[i] && _gmtime32) {
            ASK("_gmtime32", OK(_gmtime32(&t)));
            ASK("_localtime32", OK(_localtime32(&t)));
        }
    }
    if (_difftime64) {
        ASK("_difftime64(-1, 0)", _difftime64(-1, 0));
        ASK("_difftime64(0, -1)", _difftime64(0, -1));
    }
    if (_difftime32)
        ASK("_difftime32(-1, 0)", _difftime32(-1, 0));
    char b[16];
#define TRY(what, call) \
    do { \
        for (int i_ = 0; i_ < 15; i_++) \
            b[i_] = '#'; \
        b[15] = 0; \
        ASK(what, call); \
        say("  it holds "), show(b, 15), say("\n"); \
    } while (0)
    int p, s;
    if (_gcvt_s) {
        TRY("_gcvt_s 4 of 123.456", _gcvt_s(b, 4, 123.456, 6));
        TRY("_gcvt_s 7 of 123.456", _gcvt_s(b, 7, 123.456, 6));
        TRY("_gcvt_s 8 of 123.456", _gcvt_s(b, 8, 123.456, 6));
        TRY("_gcvt_s 8 of 1e100", _gcvt_s(b, 8, 1e100, 5));
        TRY("_gcvt_s 8 of -1.5", _gcvt_s(b, 8, -1.5, 7));
        TRY("_gcvt_s 8 of -1.5", _gcvt_s(b, 8, -1.5, 8));
    }
    if (_ecvt_s) {
        TRY("_ecvt_s 3", _ecvt_s(b, 3, 123.456, 5, &p, &s));
        TRY("_ecvt_s 6", _ecvt_s(b, 6, 123.456, 5, &p, &s));
        TRY("_fcvt_s 3", _fcvt_s(b, 3, 123.456, 2, &p, &s));
        TRY("_fcvt_s 5", _fcvt_s(b, 5, 123.456, 2, &p, &s));
        TRY("_fcvt_s 6", _fcvt_s(b, 6, 123.456, 2, &p, &s));
    }
    if (_strdate_s)
        TRY("_strdate_s 8", _strdate_s(b, 8));
    ASK("_strdate(NULL)", OK(_strdate(0)));
    if (tmpnam_s) {
        TRY("tmpnam_s 2", tmpnam_s(b, 2));
        char t[260];
        ASK("tmpnam_s", tmpnam_s(t, 260));
    }
    ASK("tmpnam", OK(tmpnam(0)));
    if (remquo)
        ASK("remquo(NULL)", remquo(5, 3, 0));
    ASK("frexp(NULL)", 1000 * frexp(5, 0));
    ASK("_mbsupr(NULL)", OK(_mbsupr(0)));
    ASK("_mbslwr(NULL)", OK(_mbslwr(0)));
    ASK("_strlwr(NULL)", OK(_strlwr(0)));
    ASK("_wcslwr(NULL)", OK(_wcslwr(0)));
    if (_ftime64_s)
        ASK("_ftime64_s(NULL)", _ftime64_s(0));
    unsigned short bad[8] = {2024, 13, 0, 1, 0, 0, 0, 0};
    ASK("_setsystime of month 13", _setsystime(bad, 0));
}

// ------------------------------------------------------------------------- ends

static void __stdcall at_end(void *a, DWORD reason, void *b) {
    (void)a, (void)b;
    say("  the callback runs with "), number(reason), say("\n");
}

static DWORD __stdcall ends_by_cexit(void *unused) {
    (void)unused;
    F(void, _register_thread_local_exe_atexit_callback, (void *));
    F(void, _cexit, (void));
    _register_thread_local_exe_atexit_callback(at_end);
    say("_cexit\n");
    _cexit();
    say("_cexit\n");
    _cexit();
    say("done\n");
    return 0;
}

static void __stdcall faulting(POINTERS *p) {
    if (p->record->code == 0xC0000005) {
        say("  a fault\n");
        flush();
        ExitThread(1);
    }
}

static long __stdcall on_fault(POINTERS *p) {
    faulting(p);
    return 0;
}

// _dpoly keeps a workspace of the thread's for a high degree.
static DWORD __stdcall polynomial(void *unused) {
    (void)unused;
    F(double, _dpoly, (double, const double *, int));
    static double table[4096];
    for (int i = 0; i < 4096; i++)
        table[i] = 1;
    ASK("_dpoly of 4095", 1000 * _dpoly(0.5, table, 4095));
    ASK("_dpoly of NULL", _dpoly(0.5, 0, 4095));
    return 0;
}

static void both(void (*run)(void)) {
    static const char *const dlls[] = {"ucrtbase.dll", "msvcrt.dll"};
    for (ucrt = 1; ucrt >= 0; ucrt--) {
        dll = dlls[!ucrt];
        module = LoadLibraryA(dll);
        F(void, _set_invalid_parameter_handler, (void *));
        if (_set_invalid_parameter_handler)
            _set_invalid_parameter_handler(counting);
        run();
        flush();
    }
}

static const char results[] = "m11_crt_state.out";

static void without_handles(void) {
    char self[512], line[600];
    int n = 0;
    GetModuleFileNameA(0, self, sizeof self);
    line[n++] = '"';
    for (int i = 0; self[i]; i++)
        line[n++] = self[i];
    static const char rest[] = "\" detached";
    for (int i = 0; rest[i]; i++)
        line[n++] = rest[i];
    line[n] = 0;
    // DETACHED_PROCESS, without STARTF_USESTDHANDLES: there are none.
    for (DWORD flags = 0; flags <= 0x100; flags += 0x100) {
        STARTUPINFOA si = {0};
        PROCESS_INFORMATION pi = {0};
        si.cb = sizeof si;
        si.flags = flags;
        DeleteFileA(results);
        if (!CreateProcessA(self, line, 0, 0, 0, 8, 0, 0, &si, &pi))
            say("no child\n");
        WaitForSingleObject(pi.process, 30000);
        DWORD code = 0, got = 0;
        GetExitCodeProcess(pi.process, &code);
        say("a child without standard handles, flags "), number(flags), say(", ended with "), number(code), say("\n");
        HANDLE h = bytes_of(results);
        flush();
        while (ReadFile(h, text, sizeof text, &got, 0) && got) {
            used = (int)got;
            flush();
        }
        CloseHandle(h);
    }
    DeleteFileA(results);
}

static int detached(void) {
    const char *c = GetCommandLineA();
    int n = 0;
    while (c[n])
        n++;
    return n > 8 && c[n - 1] == 'd' && c[n - 2] == 'e' && c[n - 3] == 'h';
}

static void handles(void) {
    for (int i = 0; i < 3; i++)
        say("GetStdHandle "), number((long long)(intptr_t)GetStdHandle((DWORD)(-10 - i))), say("\n");
}

void second_round(void) {
    if (detached()) {
        handles();
        // The standard handles are looked at when each DLL starts: both are there now.
        static const char *const dlls[] = {"ucrtbase.dll", "msvcrt.dll"};
        for (int i = 0; i < 2; i++)
            LoadLibraryA(dlls[i]);
        HANDLE h = CreateFileA(results, 0x40000000, 7, 0, 2, 0, 0);
        for (ucrt = 1; ucrt >= 0; ucrt--) {
            dll = dlls[!ucrt];
            module = LoadLibraryA(dll);
            standard();
        }
        DWORD done;
        WriteFile(h, text, (DWORD)used, &done, 0);
        CloseHandle(h);
        DeleteFileA(name);
        ExitProcess(3);
    }
    without_handles();
    both(streams);
    both(times);
    both(descriptors);
    dll = "ucrtbase.dll";
    module = LoadLibraryA(dll);
    HANDLE t = CreateThread(0, 0, ends_by_cexit, 0, 0, 0);
    WaitForSingleObject(t, 30000);
    AddVectoredExceptionHandler(1, on_fault);
    t = CreateThread(0, 0, polynomial, 0, 0, 0);
    WaitForSingleObject(t, 30000);
    DeleteFileA(name);
    say("done\n");
    flush();
    ExitProcess(0);
}

#ifndef THIRD_ROUND
void entry(void) { second_round(); }
#endif
