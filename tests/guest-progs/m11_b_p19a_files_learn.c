// level: crt
//
// M11 (D1328): what Learn says of msvcrt's streams, low-level files, names and
// temporary files where Wine does otherwise, has no such function, or prints
// nothing to compare. Each check names the rule; the program prints how many it
// made and those that failed (self-checking,
// tests/conformance/m11_b_p19a_files_learn). Rules that Learn does not have are
// marked (D1328).

// Windows' 32-bit msvcrt.dll has no _ungetc_nolock (run 52106714478).
#ifdef _WIN64
#define UNLOCKED X(int, _ungetc_nolock, (int, F *))
#else
#define UNLOCKED X(int, ungetc, (int, F *))
#define p__ungetc_nolock p_ungetc
#endif
#define MORE \
    X(errno_t, fopen_s, (F **, S, S)) \
    X(errno_t, _wfopen_s, (F **, W, W)) \
    X(F *, _wfopen, (W, W)) \
    X(F *, _fsopen, (S, S, int)) \
    X(F *, _wfsopen, (W, W, int)) \
    X(F *, _wfdopen, (int, W)) \
    X(errno_t, freopen_s, (F **, S, S, F *)) \
    X(errno_t, _wfreopen_s, (F **, W, W, F *)) \
    X(F *, _wfreopen, (W, W, F *)) \
    X(errno_t, tmpfile_s, (F **)) \
    X(errno_t, clearerr_s, (F *)) \
    X(int, fgetc, (F *)) \
    UNLOCKED \
    X(wint_t, fgetwc, (F *)) \
    X(wint_t, fputwc, (wchar_t, F *)) \
    X(wint_t, ungetwc, (wint_t, F *)) \
    X(wchar_t *, fgetws, (wchar_t *, int, F *)) \
    X(int, fputws, (W, F *)) \
    X(int, puts, (S)) \
    X(int, _putws, (W)) \
    X(char *, gets, (char *)) \
    X(wchar_t *, _getws, (wchar_t *)) \
    X(int, _getw, (F *)) \
    X(int, _putw, (int, F *)) \
    X(void, rewind, (F *)) \
    X(int, _fcloseall, (void)) \
    X(int, _setmaxstdio, (int)) \
    X(int, _wopen, (W, int, ...)) \
    X(int, _wcreat, (W, int)) \
    X(int, _sopen, (S, int, int, ...)) \
    X(int, _wsopen, (W, int, int, ...)) \
    X(errno_t, _wsopen_s, (int *, W, int, int, int)) \
    X(int, _write, (int, const void *, unsigned)) \
    X(int, _close, (int)) \
    X(int, _commit, (int)) \
    X(long, _lseek, (int, long, int)) \
    X(__int64, _lseeki64, (int, __int64, int)) \
    X(long, _tell, (int)) \
    X(long, _filelength, (int)) \
    X(int, _eof, (int)) \
    X(int, _chsize, (int, long)) \
    X(int, _locking, (int, int, long)) \
    X(int, _pipe, (int *, unsigned, int)) \
    X(intptr_t, _get_osfhandle, (int)) \
    X(unsigned long *, __doserrno, (void))
#include "m11_b_p19a.h"
#include <sys/locking.h>
#include <winioctl.h>

static int checks, failures;
#define IS(got, want, rule) { \
        long long got_ = (got), want_ = (want); \
        checks++; \
        if (got_ != want_) failures++, printf("WRONG: %s: %lld, not %lld\n", rule, got_, want_); \
    }
#define SAME(got, want, rule) { \
        const char *got_ = (got); \
        checks++; \
        if (strcmp(got_, want)) failures++, printf("WRONG: %s: %s, not %s\n", rule, got_, want); \
    }
// A call that fails with a value and an errno.
#define FAILS(call, value, error, rule) { \
        IS(ERR(call), value, rule); \
        SAME(errname(), error, rule); \
    }

static wchar_t w[40];

static void streams(void) {
    F *f = NULL, *g = (F *)1;
    TEXT_FILE("a", "abc");
    // "Files opened by fopen_s and _wfopen_s aren't sharable."
    IS(p_fopen_s(&f, "a", "w"), 0, "fopen_s");
    IS(p_fopen_s(&g, "a", "r"), EACCES, "fopen_s of a file open for writing");
    IS(g == NULL, 1, "fopen_s stores NULL");
    IS(p__wfopen(L"a", L"r") == NULL, 1, "_wfopen of a file fopen_s writes");
    p_fclose(f);
    // "_fsopen": _SH_DENYRW, _SH_DENYWR, _SH_DENYRD.
    f = p__fsopen("a", "w", _SH_DENYWR);
    IS(p__wfopen(L"a", L"a") == NULL, 1, "_SH_DENYWR keeps writers out");
    p_fclose(f);
    f = p__wfsopen(L"a", L"r", _SH_DENYRD);
    IS(p__wfsopen(L"a", L"r", _SH_DENYNO) == NULL, 1, "_SH_DENYRD keeps readers out");
    p_fclose(f);
    // "If pFile, filename or mode is NULL: EINVAL."
    IS(p_fopen_s(NULL, "a", "r"), EINVAL, "fopen_s, no result");
    IS(p_fopen_s(&f, NULL, "r"), EINVAL, "fopen_s, no name");
    IS(p__wfopen_s(&f, L"a", NULL), EINVAL, "_wfopen_s, no mode");
    FAILS(p__wfopen(L"a", L"q") == NULL, 1, "EINVAL", "_wfopen, a mode that is none");
    FAILS(p__fsopen("a", "", _SH_DENYNO) == NULL, 1, "EINVAL", "_fsopen, an empty mode");
    FAILS(p__wfdopen(77, L"r") == NULL, 1, "EBADF", "_wfdopen, no descriptor");
    // No Unicode streams: refused, not opened as something else (D1328). Windows
    // has them (run 52106714478).
    f = p__wfopen(L"a", L"r, ccs=UTF-8");
    printf("observe _wfopen, ccs=: %d\n", f != NULL);
    if (f) p_fclose(f);
    // "freopen_s": "EINVAL" for a NULL pointer.
    TEXT_FILE("a", "abc");
    f = p_fopen("a", "r");
    IS(p_freopen_s(NULL, "a", "r", f), EINVAL, "freopen_s, no result");
    IS(p_freopen_s(&g, "a", NULL, f), EINVAL, "freopen_s, no mode");
    IS(p__wfreopen_s(&g, L"a", L"r", NULL), EINVAL, "_wfreopen_s, no stream");
    IS(p_fgetc(f), 'a', "after a freopen_s that was refused");
    // "The stream is closed even if the new one cannot be opened."
    IS(p__wfreopen(L"none", L"r", f) == NULL, 1, "_wfreopen of nothing");
    IS(p__fcloseall(), 0, "no stream left open");
    IS(p_tmpfile_s(NULL), EINVAL, "tmpfile_s, no result");
    IS(p_clearerr_s(NULL), EINVAL, "clearerr_s, no stream");

    f = p_fopen("a", "r");
    IS(p_fgetc(f), 'a', "fgetc");
    IS(p__ungetc_nolock('z', f), 'z', "_ungetc_nolock");
    IS(p_fgetc(f), 'z', "what _ungetc_nolock gave back");
    IS(p_fgetc(f), 'b', "then the file");
    IS(p__ungetc_nolock(EOF, f), EOF, "_ungetc_nolock of EOF");
    IS(p_ungetwc(WEOF, f), WEOF, "ungetwc of WEOF");
    FAILS(p_fgetws(NULL, 4, f) == NULL, 1, "EINVAL", "fgetws, no buffer");
    // 0 is no error, though Learn says so (native run 51923981536, [streams]).
    FILL(w);
    FAILS(p_fgetws(w, 0, f) == NULL && w[0] == 0x2323, 1, "0", "fgetws of 0");
    FILL(w);
    IS(p_fgetws(w, 1, f) == w, 1, "fgetws of 1: an empty string");
    IS(w[0], 0, "fgetws of 1: an empty string");
    IS(p_fgetc(f), 'c', "fgetws of 1 reads nothing");
    IS(p__getw(f), EOF, "_getw at the end");
    p_fclose(f);
    FAILS(p_fgetwc(NULL), WEOF, "EINVAL", "fgetwc, no stream");
    FAILS(p_fputwc(L'x', NULL), WEOF, "EINVAL", "fputwc, no stream");
    FAILS(p_fputws(NULL, STD(1)), WEOF, "EINVAL", "fputws, no string"); // run 52106714478
    FAILS(p_puts(NULL), EOF, "EINVAL", "puts, no string");
    IS(ERR(p__putws(NULL)) == 0, 0, "_putws, no string");
    SAME(errname(), "EINVAL", "_putws, no string");
    FAILS(p_gets(NULL) == NULL, 1, "EINVAL", "gets, no buffer");
    FAILS(p__getws(NULL) == NULL, 1, "EINVAL", "_getws, no buffer");
    f = p_fopen("a", "w");
    // A character the code page has not: "WEOF", here with EILSEQ (D1328).
    FAILS(p_fputwc(0x3b1, f), WEOF, "EILSEQ", "fputwc, not in the code page");
    p_fclose(f);
    f = p_fopen("a", "r");
    FAILS(p__putw(1, f), EOF, "EBADF", "_putw to a stream only read");
    p_fclose(f);

    // "_setmaxstdio": the limit counts the standard streams.
    static F *many[40];
    int n = 0;
    IS(p__setmaxstdio(20), 20, "_setmaxstdio");
    while (n < 40 && (many[n] = ERR(p_fopen("a", "r")))) n++;
    IS(n, 17, "streams besides the standard ones under a limit of 20");
    SAME(errname(), "EMFILE", "past the limit");
    IS(p__fcloseall(), 17, "_fcloseall");
    IS(p__setmaxstdio(512), 512, "_setmaxstdio");
    DeleteFileA("a");
}

static void descriptors(void) {
    TEXT_FILE("a", "0123456789");
    int f = p__wopen(L"a", _O_RDONLY | _O_BINARY);
    FAILS(p__write(f, "x", 1), -1, "EBADF", "_write, not open for writing");
    FAILS(p__chsize(f, 1), -1, "EACCES", "_chsize, only read");
    IS(p__filelength(f), 10, "_chsize, only read, changes nothing");
    FAILS(p__commit(f), -1, "EBADF", "_commit, only read");
    p__close(f);
    FAILS(p__commit(77), -1, "EBADF", "_commit, no descriptor");
    FAILS(p__lseek(77, 0, 0), -1, "EBADF", "_lseek, no descriptor");
    FAILS(p__tell(77), -1, "EBADF", "_tell, no descriptor");
    FAILS(p__filelength(77), -1, "EBADF", "_filelength, no descriptor");
    FAILS(p__eof(77), -1, "EBADF", "_eof, no descriptor");
    FAILS(p__chsize(77, 1), -1, "EBADF", "_chsize, no descriptor");
    FAILS(p__locking(77, _LK_NBLCK, 1), -1, "EBADF", "_locking, no descriptor");
    FAILS(p__wopen(NULL, _O_RDONLY), -1, "EINVAL", "_wopen, no name");
    FAILS(p__wcreat(NULL, _S_IWRITE), -1, "EINVAL", "_wcreat, no name");
    FAILS(p__sopen(NULL, _O_RDONLY, _SH_DENYNO), -1, "EINVAL", "_sopen, no name");
    FAILS(p__sopen("a", _O_RDONLY, 0x77), -1, "EINVAL", "_sopen, a share flag that is none");
    int u = p__wsopen(L"a", _O_RDONLY | _O_U8TEXT, _SH_DENYNO); // as ccs=
    printf("observe _wsopen, Unicode text: %d\n", u != -1);
    if (u != -1) p__close(u);
    IS(p__wsopen_s(NULL, L"a", _O_RDONLY, _SH_DENYNO, 0), EINVAL, "_wsopen_s, no result");
    IS(p__wsopen_s(&f, NULL, _O_RDONLY, _SH_DENYNO, 0), EINVAL, "_wsopen_s, no name");
    IS(f, -1, "_wsopen_s stores -1");
    FAILS(p__pipe(NULL, 512, _O_BINARY), -1, "EINVAL", "_pipe, no array");
    int p[2] = {7, 7};
    FAILS(p__pipe(p, 512, _O_APPEND), -1, "EINVAL", "_pipe, a mode that is none");

    // "_locking": EACCES for "file already locked or unlocked"; _LK_LOCK tries
    // ten times, a second apart, and then fails with EDEADLOCK.
    f = p__wopen(L"a", _O_RDWR | _O_BINARY);
    int g = p__wopen(L"a", _O_RDWR | _O_BINARY);
    FAILS(p__locking(f, _LK_UNLCK, 1), -1, "EACCES", "_locking, not locked");
    IS(p__locking(f, _LK_RLCK, 5), 0, "_locking");
    FAILS(p__locking(g, _LK_NBLCK, 5), -1, "EACCES", "_locking, taken");
    // Tried like any other (run 52106714478).
    FAILS(p__locking(g, 9, 5), -1, "EACCES", "_locking, a mode that is none");
    FAILS(p__locking(g, _LK_NBLCK, -5), -1, "EACCES", "_locking, a count below 0");
    ULONGLONG t = GetTickCount64();
    FAILS(p__locking(g, _LK_LOCK, 5), -1, "EDEADLK", "_locking, taken for ten seconds");
    t = GetTickCount64() - t;
    IS(t >= 8500 && t < 20000, 1, "_locking waits nine seconds between ten tries");
    p__close(g), p__close(f);

    // What a long does not hold comes as its low half, without an error (run
    // 52106714478); a sparse file has the length without the blocks.
    f = p__wopen(L"a", _O_RDWR | _O_BINARY);
    DWORD n;
    DeviceIoControl((HANDLE)p__get_osfhandle(f), FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &n, NULL);
    p__lseeki64(f, 0x90000000LL, SEEK_SET);
    SetEndOfFile((HANDLE)p__get_osfhandle(f));
    FAILS(p__tell(f), (long)0x90000000, "0", "_tell past a long");
    FAILS(p__filelength(f), (long)0x90000000, "0", "_filelength past a long");
    FAILS(p__lseek(f, 0, SEEK_CUR), (long)0x90000000, "0", "_lseek past a long");
    IS(p__eof(f), 1, "_eof past a long");
    FAILS(p__chsize(f, -1), -1, "EINVAL", "_chsize below 0");
    IS(p__chsize(f, 3), 0, "_chsize");
    IS(p__filelength(f), 3, "_chsize");
    p__close(f);
    DeleteFileA("a");
}

int main(void) {
    if (!begin(L"files_learn")) return end(1);
    p_freopen("NUL", "r", STD(0));
    p_freopen("NUL", "w", STD(1));
    streams();
    descriptors();
    printf("%d checks, %d failures\n", checks, failures);
    return end(failures != 0);
}
