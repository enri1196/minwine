// level: crt
// cflags: -Wno-deprecated-declarations
//
// M11 (D892): the 22 plain ucrtbase functions that slice 3 group 1 of the
// OS twins added with their twins, each against what Learn documents for
// it, in the "C" locale unless named:
//
//   rename                  a move; an existing target EEXIST, a missing
//                           source ENOENT
//   _stat64i32, _stat32i64, a file's size, mode and times against _stat64;
//   _fstat64i32             a directory; a missing name; a bad descriptor
//   _wtoi64                 the range ends, saturation
//   _heapchk                _HEAPOK
//   _ftime64                the clock, _timezone in minutes, the DST flag
//   _getcwd, _wgetdcwd      against GetCurrentDirectory; NULL buffers
//                           allocate; too small ERANGE
//   _creat                  creates and truncates
//   _create_locale,         the names setlocale takes; others NULL;
//   _free_locale            _strtod_l, _strtof_l, _strtol_l with a locale
//                           and with NULL
//   _chsize                 grows and shrinks; a bad descriptor EBADF
//   _wsopen_dispatch        opens and creates; a missing file ENOENT
//   __std_type_info_destroy_list  empties the list
//   _itow, _mbstrlen,       bases; UTF-8 characters, EILSEQ; NULs inside
//   _memicmp                the count
//
// "<what>: ok" for each check that holds, "FAIL <what>" otherwise, the
// failure count as the exit code. The golden is the oracle's. With the
// argument "learn" (m11_crt_slice3a_learn, oracle = no) the
// invalid-parameter paths, _wtoi64's saturation, the public _locale_t data and
// _purecall's SIGABRT run too (D49: Wine departs from Learn there).
#include <direct.h>
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <limits.h>
#include <locale.h>
#include <malloc.h>
#include <process.h>
#include <share.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/timeb.h>
#include <time.h>
#include <wchar.h>
#include <windows.h>

_CRTIMP errno_t __cdecl _wsopen_dispatch(const wchar_t *path, int oflag, int shflag, int pmode, int *pfh, int secure);
_CRTIMP void __cdecl __std_type_info_destroy_list(PSLIST_HEADER root);
_CRTIMP int __cdecl _purecall(void);
_CRTIMP size_t __cdecl _mbstrlen(const char *s);

static int failures;

static void check(int ok, const char *what) {
    if (ok)
        printf("%s: ok\n", what);
    else {
        printf("FAIL %s\n", what);
        failures++;
    }
}

/// Learn's checks Wine 11 does not pass (D49): only with the argument
/// "learn", in the self-checking case m11_crt_slice3a_learn.
static int learn;
#define LEARN_CHECK(cond, what)                                                                                      \
    do {                                                                                                             \
        if (learn)                                                                                                   \
            check((cond), (what));                                                                                   \
    } while (0)

static int handled;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

/// Reset the handler count and errno before a call that should fail.
static void arm(void) {
    handled = 0;
    errno = 0;
}

/// A name in the temporary directory, narrow and wide.
static char tmp_dir[MAX_PATH];
static void temp_name(char *out, const char *leaf) {
    snprintf(out, MAX_PATH, "%s%s", tmp_dir, leaf);
}

static void write_file(const char *name, const char *text) {
    FILE *f = fopen(name, "wb");
    fputs(text, f);
    fclose(f);
}

static void test_rename_stat(void) {
    char a[MAX_PATH], b[MAX_PATH];
    temp_name(a, "m11s3a_a.txt");
    temp_name(b, "m11s3a_b.txt");
    remove(a), remove(b);
    write_file(a, "12345");
    check(rename(a, b) == 0, "rename moves");
    check(_access(a, 0) != 0 && _access(b, 0) == 0, "rename: the old name gone, the new there");
    write_file(a, "x");
    arm();
    check(rename(a, b) == -1 && errno == EEXIST && handled == 0, "rename onto an existing file: -1, EEXIST");
    remove(a);
    arm();
    check(rename(a, b) == -1 && errno == ENOENT, "rename of a missing file: -1, ENOENT");

    struct _stat64 s64;
    struct _stat64i32 si;
    struct _stat32i64 s32;
    check(_stat64(b, &s64) == 0, "_stat64 of the file");
    check(_stat64i32(b, &si) == 0 && si.st_size == 5 && (si.st_mode & _S_IFREG), "_stat64i32: size 5, a regular file");
    check(si.st_mtime == s64.st_mtime && si.st_mode == s64.st_mode && si.st_dev == s64.st_dev,
          "_stat64i32 matches _stat64");
    check(_stat32i64(b, &s32) == 0 && s32.st_size == 5 && (s32.st_mode & _S_IFREG), "_stat32i64: size 5, a regular file");
    check(s32.st_mtime == (__time32_t)s64.st_mtime && s32.st_atime == (__time32_t)s64.st_atime &&
              s32.st_ctime == (__time32_t)s64.st_ctime,
          "_stat32i64 times match _stat64");
    check(_stat64i32(".", &si) == 0 && (si.st_mode & _S_IFDIR), "_stat64i32 of a directory");
    check(_stat32i64(".", &s32) == 0 && (s32.st_mode & _S_IFDIR), "_stat32i64 of a directory");
    arm();
    check(_stat64i32(a, &si) == -1 && errno == ENOENT, "_stat64i32 of a missing file: -1, ENOENT");
    arm();
    check(_stat32i64(a, &s32) == -1 && errno == ENOENT, "_stat32i64 of a missing file: -1, ENOENT");

    int fd = _open(b, _O_RDONLY | _O_BINARY);
    check(fd >= 0 && _fstat64i32(fd, &si) == 0 && si.st_size == 5 && (si.st_mode & _S_IFREG),
          "_fstat64i32: size 5, a regular file");
    _close(fd);

    arm();
    LEARN_CHECK(_stat64i32(NULL, &si) == -1 && errno == EINVAL && handled == 1, "_stat64i32 NULL: -1, EINVAL, handler");
    arm();
    LEARN_CHECK(_stat32i64(b, NULL) == -1 && errno == EINVAL && handled == 1, "_stat32i64 NULL buffer: -1, EINVAL, handler");
    arm();
    LEARN_CHECK(_fstat64i32(-1, &si) == -1 && errno == EBADF && handled == 1, "_fstat64i32 bad fd: -1, EBADF, handler");
    fd = _open(b, _O_RDONLY | _O_BINARY);
    arm();
    LEARN_CHECK(_fstat64i32(fd, NULL) == -1 && errno == EINVAL && handled == 1, "_fstat64i32 NULL: -1, EINVAL, handler");
    _close(fd);
    remove(b);
}

static void test_numbers(void) {
    check(_wtoi64(L"-9223372036854775808") == INT64_MIN, "_wtoi64 INT64_MIN");
    check(_wtoi64(L"  9223372036854775807x") == INT64_MAX, "_wtoi64 INT64_MAX, spaces, stops");
    check(_wtoi64(L"+42") == 42 && _wtoi64(L"abc") == 0, "_wtoi64 sign, no digits");
    arm();
    LEARN_CHECK(_wtoi64(L"99999999999999999999") == INT64_MAX && errno == ERANGE, "_wtoi64 overflow: INT64_MAX, ERANGE");
    arm();
    LEARN_CHECK(_wtoi64(NULL) == 0 && errno == EINVAL && handled == 1, "_wtoi64 NULL: 0, EINVAL, handler");

    wchar_t w[40];
    check(_itow(-123, w, 10) == w && wcscmp(w, L"-123") == 0, "_itow negative decimal");
    check(_itow(255, w, 16) == w && wcscmp(w, L"ff") == 0, "_itow hexadecimal");
    check(_itow(-1, w, 16) == w && wcscmp(w, L"ffffffff") == 0, "_itow negative in base 16 is unsigned");
    check(_itow(5, w, 2) == w && wcscmp(w, L"101") == 0, "_itow binary");
    check(_itow(35, w, 36) == w && wcscmp(w, L"z") == 0, "_itow base 36");
    arm();
    w[0] = L'q';
    LEARN_CHECK(_itow(5, w, 1) == w && w[0] == 0 && errno == EINVAL && handled == 1, "_itow radix 1: empty, EINVAL, handler");

    char *end;
    _locale_t c = _create_locale(LC_ALL, "C");
    check(c != NULL, "_create_locale C");
    check(_strtod_l("1.5x", &end, c) == 1.5 && *end == 'x', "_strtod_l C");
    check(_strtod_l("-2.25", &end, NULL) == -2.25 && *end == 0, "_strtod_l NULL locale");
    check(_strtof_l("0.5e1z", &end, c) == 5.0f && *end == 'z', "_strtof_l");
    check(_strtol_l("ff", &end, 16, c) == 255 && *end == 0, "_strtol_l base 16");
    check(_strtol_l(" -0x10", &end, 0, NULL) == -16, "_strtol_l base 0 prefix");
    arm();
    check(_strtol_l("99999999999", &end, 10, c) == LONG_MAX && errno == ERANGE, "_strtol_l overflow: LONG_MAX, ERANGE");
    arm();
    LEARN_CHECK(_strtol_l("1", &end, 1, c) == 0 && errno == EINVAL && handled == 1, "_strtol_l base 1: 0, EINVAL, handler");
    arm();
    LEARN_CHECK(_strtod_l(NULL, &end, c) == 0 && errno == EINVAL && handled == 1, "_strtod_l NULL: 0, EINVAL, handler");
    _free_locale(c);
}

/// `__crt_locale_pointers` and `__crt_locale_data_public` (`corecrt.h`):
/// what the SDK's inline ctype functions read through a `_locale_t`.
struct data_public {
    const unsigned short *pctype;
    int mb_cur_max;
    unsigned int lc_codepage;
};
struct pointers {
    struct data_public *locinfo;
    void *mbcinfo;
};

static int public_data(_locale_t l, unsigned cp, int mb_max) {
    struct data_public *d = ((struct pointers *)l)->locinfo;
    return d->lc_codepage == cp && d->mb_cur_max == mb_max && (d->pctype['A'] & _UPPER) && (d->pctype['7'] & _DIGIT) &&
           d->pctype[-1] == 0;
}

static void test_locales(void) {
    const char *names[] = {"C", "", ".1252", "en-US", ".UTF8", "English_United States.1252"};
    for (unsigned i = 0; i < sizeof names / sizeof *names; i++) {
        _locale_t l = _create_locale(LC_ALL, names[i]);
        char what[80];
        snprintf(what, sizeof what, "_create_locale LC_ALL \"%s\"", names[i]);
        check(l != NULL, what);
        _free_locale(l);
    }
    _locale_t l = _create_locale(LC_NUMERIC, ".1252");
    check(l != NULL, "_create_locale one category");
    _free_locale(l);
    arm();
    check(_create_locale(LC_ALL, "Klingon_Qo'noS.123") == NULL, "_create_locale unknown name: NULL");
    _free_locale(NULL);
    check(1, "_free_locale NULL");

    if (learn) {
        l = _create_locale(LC_ALL, "C");
        check(l != NULL && public_data(l, 0, 1), "_locale_t C: code page 0, MB_CUR_MAX 1, classes");
        _free_locale(l);
        l = _create_locale(LC_ALL, ".1252");
        check(l != NULL && public_data(l, 1252, 1) && (((struct pointers *)l)->locinfo->pctype[0xE9] & _LOWER),
              "_locale_t .1252: code page 1252, MB_CUR_MAX 1, e-acute lower");
        _free_locale(l);
        l = _create_locale(LC_ALL, ".UTF8");
        check(l != NULL && public_data(l, 65001, 4), "_locale_t .UTF8: code page 65001, MB_CUR_MAX 4");
        _free_locale(l);
        l = _create_locale(LC_CTYPE, ".UTF8");
        check(l != NULL && public_data(l, 65001, 4), "_locale_t LC_CTYPE .UTF8");
        _free_locale(l);
        l = _create_locale(LC_NUMERIC, ".UTF8");
        check(l != NULL && public_data(l, 0, 1), "_locale_t LC_NUMERIC .UTF8 leaves LC_CTYPE C");
        _free_locale(l);
        arm();
        check(_create_locale(99, "C") == NULL && handled == 0, "_create_locale bad category: NULL");
        arm();
        check(_create_locale(LC_ALL, NULL) == NULL && handled == 0, "_create_locale NULL name: NULL");
    }

    check(_mbstrlen("abc") == 3 && _mbstrlen("") == 0, "_mbstrlen C");
    check(_mbstrlen("\xe9\xe8\xff") == 3, "_mbstrlen C counts bytes");
    check(setlocale(LC_ALL, ".UTF8") != NULL, "setlocale .UTF8");
    // Of characters of three bytes Wine and Windows answer differently: m11_crt_repairs has it (native run C13).
    arm();
    check(_mbstrlen("a\xff") == (size_t)-1 && errno == EILSEQ, "_mbstrlen invalid UTF-8: -1, EILSEQ");
    setlocale(LC_ALL, "C");
    arm();
    LEARN_CHECK(_mbstrlen(NULL) == (size_t)-1 && errno == EINVAL && handled == 1, "_mbstrlen NULL: -1, EINVAL, handler");

    check(_memicmp("ABCx", "abcy", 3) == 0, "_memicmp equal ignoring case");
    check(_memicmp("a\0b", "A\0c", 3) < 0 && _memicmp("a\0c", "A\0b", 3) > 0, "_memicmp passes NULs");
    check(_memicmp("[", "a", 1) < 0, "_memicmp folds to lowercase");
    check(_memicmp(NULL, NULL, 0) == 0, "_memicmp count 0");
    arm();
    LEARN_CHECK(_memicmp(NULL, "a", 1) == _NLSCMPERROR && errno == EINVAL && handled == 1,
                "_memicmp NULL: _NLSCMPERROR, EINVAL, handler");
}

static void test_directories(void) {
    char cwd[MAX_PATH], got[MAX_PATH];
    wchar_t wcwd[MAX_PATH], wgot[MAX_PATH];
    GetCurrentDirectoryA(MAX_PATH, cwd);
    GetCurrentDirectoryW(MAX_PATH, wcwd);
    check(_getcwd(got, MAX_PATH) == got && strcmp(got, cwd) == 0, "_getcwd");
    char *p = _getcwd(NULL, 0);
    check(p != NULL && strcmp(p, cwd) == 0, "_getcwd NULL allocates");
    free(p);
    p = _getcwd(NULL, 1000);
    check(p != NULL && _msize(p) >= 1000, "_getcwd NULL allocates maxlen");
    free(p);
    arm();
    check(_getcwd(got, 2) == NULL && errno == ERANGE, "_getcwd too small: NULL, ERANGE");
    arm();
    LEARN_CHECK(_getcwd(got, 0) == NULL && errno == EINVAL && handled == 1, "_getcwd maxlen 0: NULL, EINVAL, handler");

    check(_wgetdcwd(0, wgot, MAX_PATH) == wgot && wcscmp(wgot, wcwd) == 0, "_wgetdcwd drive 0");
    int drive = (wcwd[0] | 0x20) - L'a' + 1;
    check(_wgetdcwd(drive, wgot, MAX_PATH) == wgot && wcscmp(wgot, wcwd) == 0, "_wgetdcwd the current drive");
    wchar_t *w = _wgetdcwd(drive, NULL, 0);
    check(w != NULL && wcscmp(w, wcwd) == 0, "_wgetdcwd NULL allocates");
    free(w);
    arm();
    check(_wgetdcwd(drive, wgot, 2) == NULL && errno == ERANGE, "_wgetdcwd too small: NULL, ERANGE");
    arm();
    LEARN_CHECK(_wgetdcwd(27, wgot, MAX_PATH) == NULL && errno == EACCES && handled == 1,
                "_wgetdcwd drive 27: NULL, EACCES, handler");
}

static void test_descriptors(void) {
    char a[MAX_PATH];
    wchar_t wa[MAX_PATH];
    temp_name(a, "m11s3a_c.txt");
    remove(a);
    MultiByteToWideChar(CP_ACP, 0, a, -1, wa, MAX_PATH);

    int fd = _creat(a, _S_IREAD | _S_IWRITE);
    check(fd >= 0 && _write(fd, "hello", 5) == 5, "_creat creates, writes");
    check(_chsize(fd, 10) == 0 && _filelengthi64(fd) == 10, "_chsize grows");
    check(_chsize(fd, 2) == 0 && _filelengthi64(fd) == 2, "_chsize shrinks");
    arm();
    LEARN_CHECK(_chsize(fd, -1) == -1 && errno == EINVAL && handled == 1, "_chsize negative: -1, EINVAL, handler");
    _close(fd);
    arm();
    LEARN_CHECK(_chsize(fd, 1) == -1 && errno == EBADF && handled == 1, "_chsize closed fd: -1, EBADF, handler");
    fd = _creat(a, _S_IREAD | _S_IWRITE);
    check(fd >= 0 && _filelengthi64(fd) == 0, "_creat truncates");
    _close(fd);
    arm();
    LEARN_CHECK(_creat(NULL, _S_IWRITE) == -1 && errno == EINVAL && handled == 1, "_creat NULL: -1, EINVAL, handler");

    fd = -2;
    check(_wsopen_dispatch(wa, _O_RDWR | _O_BINARY, _SH_DENYNO, 0, &fd, 1) == 0 && fd >= 0, "_wsopen_dispatch opens");
    _close(fd);
    remove(a);
    fd = -2;
    arm();
    check(_wsopen_dispatch(wa, _O_RDONLY, _SH_DENYNO, 0, &fd, 0) == ENOENT && fd == -1 && errno == ENOENT,
          "_wsopen_dispatch missing: ENOENT, -1");
    check(_wsopen_dispatch(wa, _O_RDWR | _O_CREAT, _SH_DENYNO, _S_IREAD | _S_IWRITE, &fd, 1) == 0 && fd >= 0,
          "_wsopen_dispatch creates");
    _close(fd);
    remove(a);
    arm();
    LEARN_CHECK(_wsopen_dispatch(NULL, _O_RDONLY, _SH_DENYNO, 0, &fd, 1) == EINVAL && fd == -1 && handled == 1,
                "_wsopen_dispatch NULL: EINVAL, -1, handler");
}

static void test_misc(void) {
    check(_heapchk() == _HEAPOK, "_heapchk _HEAPOK");

    struct __timeb64 tb;
    _tzset();
    __time64_t before = _time64(NULL);
    _ftime64(&tb);
    __time64_t after = _time64(NULL);
    check(tb.time >= before && tb.time <= after && tb.millitm < 1000, "_ftime64 the clock");
    long tz;
    _get_timezone(&tz);
    check(tb.timezone == tz / 60, "_ftime64 timezone in minutes");
    struct tm *lt = _localtime64(&tb.time);
    check((tb.dstflag != 0) == (lt->tm_isdst > 0), "_ftime64 dstflag");
    arm();
    LEARN_CHECK((_ftime64(NULL), errno == EINVAL && handled == 1), "_ftime64 NULL: EINVAL, handler");

    SLIST_HEADER *list = _aligned_malloc(sizeof(SLIST_HEADER), 16);
    InitializeSListHead(list);
    for (int i = 0; i < 3; i++)
        InterlockedPushEntrySList(list, (PSLIST_ENTRY)malloc(32));
    check(QueryDepthSList(list) == 3, "type_info list: three nodes");
    __std_type_info_destroy_list(list);
    check(QueryDepthSList(list) == 0 && InterlockedPopEntrySList(list) == NULL, "__std_type_info_destroy_list empties it");
    __std_type_info_destroy_list(list);
    check(1, "__std_type_info_destroy_list of an empty list");
    _aligned_free(list);
}

/// `_purecall` in a child: its SIGABRT handler exits 42 (D892).
static void __cdecl on_abort(int sig) {
    (void)sig;
    _exit(42);
}

static void test_purecall(void) {
    if (!learn)
        return;
    char self[MAX_PATH];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    intptr_t code = _spawnl(_P_WAIT, self, self, "purecall", NULL);
    check(code == 42, "_purecall runs SIGABRT's handler");
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "purecall") == 0) {
        _set_abort_behavior(0, _WRITE_ABORT_MSG | _CALL_REPORTFAULT);
        signal(SIGABRT, on_abort);
        _purecall();
        return 7;
    }
    learn = argc > 1 && strcmp(argv[1], "learn") == 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    _set_invalid_parameter_handler(handler);
    GetTempPathA(MAX_PATH, tmp_dir);
    test_rename_stat();
    test_numbers();
    test_locales();
    test_directories();
    test_descriptors();
    test_misc();
    test_purecall();
    printf("failures: %d\n", failures);
    return failures;
}
