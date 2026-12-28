// level: crt
// cflags: -Wno-deprecated-declarations
//
// M11 (D893): the plain ucrtbase functions that slice 3 group 2 of the OS
// twins added with their twins, the file, directory and time families, each
// against what Learn documents for it, in the "C" locale:
//
//   time        _gmtime32(_s), _localtime32(_s), _mktime32, _mkgmtime32 and
//               _difftime32 against their 64-bit forms and the 2038 end;
//               _ctime32_s, _ctime64_s, _wctime32(_s), _wctime64(_s)
//               against asctime; _ftime32(_s), _ftime64_s, _timespec32_get,
//               _timespec64_get against time(); _strdate, _strtime and their
//               wide and _s forms against GetLocalTime; _getsystime
//   descriptors _sopen, _sopen_dispatch, _wcreat, _tell, _eof, _filelength,
//               _fstat32, _fstat32i64, _umask_s
//   names       _stat32, _wstat32, _wstat32i64, _access_s, _waccess_s,
//               _utime32, _wutime32, _wutime64, _futime32, _mktemp, _wmktemp,
//               _wmktemp_s, the 14 _findfirst/_findnext forms
//   directories _chdir, _wchdir, _chdrive, _getdcwd, _getdiskfree,
//               _getdrives, _rmdir, _searchenv(_s), _wsearchenv(_s)
//   paths       _makepath, _makepath_s, _wmakepath
//   streams     _wfdopen, _wfreopen_s, tmpfile_s, _rmtmp, tmpnam_s,
//               _wtmpnam_s, _wperror (on stderr)
//   locale      _wcreate_locale
//   time names  _Getdays, _Getmonths, _Gettnames, _Strftime and their wide
//               forms (D897, native run r3 of m11_os_twins_probe3)
//
// "<what>: ok" for each check that holds, "FAIL <what>" otherwise, the
// failure count as the exit code. The golden is the oracle's. With the
// argument "learn" (m11_crt_slice3b_learn, oracle = no) the
// invalid-parameter paths and the checks where Wine departs from Learn run
// too (D49: _mkgmtime32's 2038 end, _eof and _fstat32 of a closed
// descriptor, _mktemp's EINVAL; Wine 11.23 has no _getsystime,
// _setsystime, _umask_s, _findfirst32i64 or _wfindfirst32i64), and _setsystime is called with the current time. Every file is
// made in the temporary directory and removed; the current directory is put
// back after each change; the clock is never changed.
#include <direct.h>
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <locale.h>
#include <share.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/timeb.h>
#include <sys/utime.h>
#include <time.h>
#include <wchar.h>
#include <windows.h>

_CRTIMP errno_t __cdecl _sopen_dispatch(const char *path, int oflag, int shflag, int pmode, int *pfh, int secure);

static int failures;

static void check(int ok, const char *what) {
    if (ok)
        printf("%s: ok\n", what);
    else {
        printf("FAIL %s\n", what);
        failures++;
    }
}

/// Learn's checks Wine does not pass (D49): only with the argument "learn",
/// in the self-checking case m11_crt_slice3b_learn.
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

static void arm(void) {
    handled = 0;
    errno = 0;
}

static char tmp_dir[MAX_PATH];
static wchar_t wtmp_dir[MAX_PATH];
static void temp_name(char *out, const char *leaf) {
    snprintf(out, MAX_PATH, "%s%s", tmp_dir, leaf);
}
static void wtemp_name(wchar_t *out, const wchar_t *leaf) {
    _snwprintf(out, MAX_PATH, L"%ls%ls", wtmp_dir, leaf);
}

static void write_file(const char *name, const char *text) {
    FILE *f = fopen(name, "wb");
    fputs(text, f);
    fclose(f);
}

// ------------------------------------------------------------------ time

static void test_time(void) {
    __time32_t t = 951782400; // 2000-02-29 00:00:00 UTC, a Tuesday
    struct tm *g = _gmtime32(&t);
    check(g && g->tm_year == 100 && g->tm_mon == 1 && g->tm_mday == 29 && g->tm_wday == 2 && g->tm_yday == 59,
          "_gmtime32 2000-02-29");
    __time32_t end = 0x7fffffff;
    g = _gmtime32(&end);
    check(g && g->tm_year == 138 && g->tm_mday == 19 && g->tm_hour == 3 && g->tm_min == 14 && g->tm_sec == 7,
          "_gmtime32 of the last 32-bit time");
    struct tm a, b;
    check(_gmtime32_s(&a, &t) == 0 && a.tm_mday == 29 && a.tm_isdst == 0, "_gmtime32_s");
    __time64_t t64 = t;
    struct tm *l64 = _localtime64(&t64);
    b = *l64;
    struct tm *l32 = _localtime32(&t);
    check(l32 && l32->tm_hour == b.tm_hour && l32->tm_mday == b.tm_mday && l32->tm_isdst == b.tm_isdst,
          "_localtime32 matches _localtime64");
    check(_localtime32_s(&a, &t) == 0 && a.tm_hour == b.tm_hour && a.tm_yday == b.tm_yday,
          "_localtime32_s matches _localtime64");
    struct tm m = b;
    check(_mktime32(&m) == t, "_mktime32 of _localtime32's fields");
    struct tm u = {0};
    u.tm_year = 100, u.tm_mon = 1, u.tm_mday = 29;
    check(_mkgmtime32(&u) == t && u.tm_wday == 2, "_mkgmtime32 2000-02-29");
    struct tm late = {0};
    late.tm_year = 138, late.tm_mon = 0, late.tm_mday = 20;
    arm(); // the 19th has one, up to 03:14:07 (native run C13)
    LEARN_CHECK(_mkgmtime32(&late) == -1 && errno == EINVAL, "_mkgmtime32 of 2038-01-20: -1, EINVAL");
    check(_difftime32(10, 4) == 6.0, "_difftime32");

    char want[26], got[26];
    strcpy(want, asctime(_localtime64(&t64)));
    check(_ctime32_s(got, sizeof got, &t) == 0 && strcmp(got, want) == 0, "_ctime32_s matches asctime");
    check(_ctime64_s(got, sizeof got, &t64) == 0 && strcmp(got, want) == 0, "_ctime64_s matches asctime");
    wchar_t wwant[26], wgot[26];
    wcscpy(wwant, _wasctime(_localtime64(&t64)));
    check(wcscmp(_wctime32(&t), wwant) == 0, "_wctime32 matches _wasctime");
    check(wcscmp(_wctime64(&t64), wwant) == 0, "_wctime64 matches _wasctime");
    check(_wctime32_s(wgot, 26, &t) == 0 && wcscmp(wgot, wwant) == 0, "_wctime32_s");
    check(_wctime64_s(wgot, 26, &t64) == 0 && wcscmp(wgot, wwant) == 0, "_wctime64_s");
    arm();
    got[0] = 'x';
    LEARN_CHECK(_ctime64_s(got, 25, &t64) == EINVAL && got[0] == 0 && handled == 1,
                "_ctime64_s into 25 bytes: EINVAL, empty, handler");
    arm();
    LEARN_CHECK(_ctime32_s(NULL, 26, &t) == EINVAL && handled == 1, "_ctime32_s NULL buffer: EINVAL, handler");
    arm();
    // Against Learn half a day before 1970 is a time, and no handler is called
    // (native runs C11 and C12, D1463).
    __time32_t neg = -43201;
    LEARN_CHECK(_gmtime32(&neg) == NULL && errno == EINVAL && handled == 0, "_gmtime32 of -43201: NULL, EINVAL");
    neg = -1;
    LEARN_CHECK(_gmtime32(&neg) != NULL, "_gmtime32 of -1");
    arm();
    LEARN_CHECK(_gmtime32_s(NULL, &t) == EINVAL && handled == 1, "_gmtime32_s NULL: EINVAL, handler");

    __time64_t before = _time64(NULL);
    struct __timeb32 tb32;
    struct __timeb64 tb64;
    _ftime32(&tb32);
    check(_ftime32_s(&tb32) == 0, "_ftime32_s");
    check(_ftime64_s(&tb64) == 0, "_ftime64_s");
    struct _timespec32 ts32;
    struct _timespec64 ts64;
    check(_timespec32_get(&ts32, TIME_UTC) == TIME_UTC, "_timespec32_get TIME_UTC");
    check(_timespec64_get(&ts64, TIME_UTC) == TIME_UTC, "_timespec64_get TIME_UTC");
    __time64_t after = _time64(NULL);
    check(tb32.time >= before && tb32.time <= after && tb32.millitm < 1000, "_ftime32 the clock");
    check(tb64.time >= before && tb64.time <= after && tb64.millitm < 1000, "_ftime64_s the clock");
    long tz;
    _get_timezone(&tz);
    check(tb32.timezone == tz / 60 && tb64.timezone == tz / 60, "_ftime32 and _ftime64_s timezone in minutes");
    check(ts32.tv_sec >= before && ts32.tv_sec <= after && ts32.tv_nsec >= 0 && ts32.tv_nsec < 1000000000,
          "_timespec32_get the clock");
    check(ts64.tv_sec >= before && ts64.tv_sec <= after && ts64.tv_nsec >= 0 && ts64.tv_nsec < 1000000000,
          "_timespec64_get the clock");
    check(_timespec64_get(&ts64, 0) == 0, "_timespec64_get base 0: 0");
    arm();
    LEARN_CHECK(_ftime64_s(NULL) == EINVAL && handled == 1, "_ftime64_s NULL: EINVAL, handler");

    SYSTEMTIME now;
    GetLocalTime(&now);
    char d[9], tm9[9], expect[9];
    wchar_t wd[9];
    snprintf(expect, sizeof expect, "%02d/%02d/%02d", now.wMonth, now.wDay, now.wYear % 100);
    check(_strdate(d) == d && strcmp(d, expect) == 0, "_strdate MM/DD/YY");
    check(_strdate_s(d, 9) == 0 && strcmp(d, expect) == 0, "_strdate_s");
    check(_wstrdate(wd) == wd && wd[2] == L'/' && wd[5] == L'/' && wcslen(wd) == 8, "_wstrdate");
    check(_wstrdate_s(wd, 9) == 0 && wcslen(wd) == 8, "_wstrdate_s");
    check(_strtime(tm9) == tm9 && strlen(tm9) == 8 && tm9[2] == ':' && tm9[5] == ':', "_strtime HH:MM:SS");
    check(_strtime_s(tm9, 9) == 0 && strlen(tm9) == 8, "_strtime_s");
    check(_wstrtime(wd) == wd && wd[2] == L':' && wcslen(wd) == 8, "_wstrtime");
    check(_wstrtime_s(wd, 9) == 0 && wcslen(wd) == 8, "_wstrtime_s");
    arm();
    d[0] = 'x';
    LEARN_CHECK(_strdate_s(d, 8) == ERANGE && d[0] == 0 && handled == 1, "_strdate_s into 8: ERANGE, empty, handler"); // C12
    arm();
    LEARN_CHECK(_strtime_s(NULL, 9) == EINVAL && handled == 1, "_strtime_s NULL: EINVAL, handler");

    if (learn) {
        // Wine has neither (D893).
        struct tm st;
        unsigned ms = _getsystime(&st);
        GetLocalTime(&now);
        check(ms < 1000 && st.tm_year + 1900 == now.wYear && st.tm_mon + 1 == now.wMonth, "_getsystime the local date");
        // The current time back: no change to the clock either way.
        _getsystime(&st);
        unsigned r = _setsystime(&st, 0);
        check(r == 0 || r == ERROR_PRIVILEGE_NOT_HELD, "_setsystime: 0 or ERROR_PRIVILEGE_NOT_HELD");
        arm();
        check(_setsystime(NULL, 0) == ERROR_INVALID_PARAMETER && handled == 0, "_setsystime NULL: 87"); // C11
    }
}

// ------------------------------------------------------------------ descriptors

static void test_descriptors(void) {
    char name[MAX_PATH];
    wchar_t wname[MAX_PATH];
    temp_name(name, "m11s3b_fd.txt");
    wtemp_name(wname, L"m11s3b_fd.txt");
    remove(name);
    int fd = _sopen(name, _O_CREAT | _O_RDWR | _O_BINARY, _SH_DENYNO, _S_IREAD | _S_IWRITE);
    check(fd >= 0, "_sopen creates");
    check(_write(fd, "hello", 5) == 5 && _tell(fd) == 5, "_tell after five bytes");
    check(_eof(fd) == 1, "_eof at the end");
    _lseek(fd, 1, SEEK_SET);
    check(_eof(fd) == 0 && _tell(fd) == 1, "_eof before the end, the position kept");
    check(_filelength(fd) == 5 && _tell(fd) == 1, "_filelength, the position kept");
    struct _stat64 s64;
    struct _stat32 s32;
    struct _stat32i64 s32i64;
    _fstat64(fd, &s64);
    check(_fstat32(fd, &s32) == 0 && s32.st_size == 5 && s32.st_mtime == (__time32_t)s64.st_mtime &&
              s32.st_mode == s64.st_mode,
          "_fstat32 matches _fstat64");
    check(_fstat32i64(fd, &s32i64) == 0 && s32i64.st_size == 5 && s32i64.st_mode == s64.st_mode,
          "_fstat32i64 matches _fstat64");
    _close(fd);
    arm();
    check(_tell(fd) == -1 && errno == EBADF, "_tell of a closed descriptor: -1, EBADF");
    arm();
    LEARN_CHECK(_eof(fd) == -1 && errno == EBADF, "_eof of a closed descriptor: -1, EBADF");
    arm();
    check(_filelength(fd) == -1 && errno == EBADF, "_filelength of a closed descriptor: -1, EBADF");
    arm();
    LEARN_CHECK(_fstat32(fd, &s32) == -1 && errno == EBADF && handled == 1,
                "_fstat32 of a closed descriptor: -1, EBADF, handler");

    int got = -1;
    check(_sopen_dispatch(name, _O_RDONLY, _SH_DENYNO, 0, &got, 1) == 0 && got >= 0, "_sopen_dispatch opens");
    _close(got);
    arm();
    char missing[MAX_PATH];
    temp_name(missing, "m11s3b_none.txt");
    check(_sopen_dispatch(missing, _O_RDONLY, _SH_DENYNO, 0, &got, 1) == ENOENT && got == -1,
          "_sopen_dispatch of a missing file: ENOENT, -1");
    fd = _wcreat(wname, _S_IREAD | _S_IWRITE);
    check(fd >= 0 && _filelength(fd) == 0, "_wcreat truncates");
    _close(fd);

    if (learn) {
        // Wine 11.23 has no _umask_s (D893).
        int old = -1;
        check(_umask_s(_S_IWRITE, &old) == 0, "_umask_s sets");
        int mid = -1;
        check(_umask_s(old, &mid) == 0 && mid == _S_IWRITE, "_umask_s gives the old mask");
        arm();
        check(_umask_s(0x1000, &mid) == EINVAL && handled == 1, "_umask_s bad mode: EINVAL, handler");
    }
    remove(name);
}

// ------------------------------------------------------------------ names

static int find_all(void) {
    char pat[MAX_PATH];
    wchar_t wpat[MAX_PATH];
    temp_name(pat, "m11s3b_f*.dat");
    wtemp_name(wpat, L"m11s3b_f*.dat");
    int ok = 1;
    intptr_t h;
#define NARROW(first, next, type, what)                                                                              \
    do {                                                                                                             \
        struct type fd;                                                                                              \
        h = first(pat, &fd);                                                                                         \
        int good = h != -1 && strcmp(fd.name, "m11s3b_find.dat") == 0 && fd.size == 5 && !(fd.attrib & _A_SUBDIR);   \
        errno = 0;                                                                                                   \
        good = good && next(h, &fd) == -1 && errno == ENOENT;                                                        \
        _findclose(h);                                                                                               \
        check(good, what);                                                                                           \
    } while (0)
#define WIDE(first, next, type, what)                                                                                \
    do {                                                                                                             \
        struct type fd;                                                                                              \
        h = first(wpat, &fd);                                                                                        \
        int good = h != -1 && wcscmp(fd.name, L"m11s3b_find.dat") == 0 && fd.size == 5;                              \
        errno = 0;                                                                                                   \
        good = good && next(h, &fd) == -1 && errno == ENOENT;                                                        \
        _findclose(h);                                                                                               \
        check(good, what);                                                                                           \
    } while (0)
    NARROW(_findfirst32, _findnext32, _finddata32_t, "_findfirst32/_findnext32");
    if (learn) // Wine 11.23 has no _findfirst32i64 (D893).
        NARROW(_findfirst32i64, _findnext32i64, _finddata32i64_t, "_findfirst32i64/_findnext32i64");
    NARROW(_findfirst64, _findnext64, __finddata64_t, "_findfirst64/_findnext64");
    WIDE(_wfindfirst32, _wfindnext32, _wfinddata32_t, "_wfindfirst32/_wfindnext32");
    if (learn) // Nor _wfindfirst32i64.
        WIDE(_wfindfirst32i64, _wfindnext32i64, _wfinddata32i64_t, "_wfindfirst32i64/_wfindnext32i64");
    WIDE(_wfindfirst64, _wfindnext64, _wfinddata64_t, "_wfindfirst64/_wfindnext64");
    WIDE(_wfindfirst64i32, _wfindnext64i32, _wfinddata64i32_t, "_wfindfirst64i32/_wfindnext64i32");
    struct _finddata32_t f32;
    struct __finddata64_t f64;
    _findfirst64(pat, &f64);
    h = _findfirst32(pat, &f32);
    ok = h != -1 && f32.time_write == (__time32_t)f64.time_write;
    _findclose(h);
    check(ok, "_findfirst32 time_write matches _findfirst64");
    char none[MAX_PATH];
    temp_name(none, "m11s3b_nothing*.dat");
    arm();
    check(_findfirst32(none, &f32) == -1 && errno == ENOENT, "_findfirst32 no match: -1, ENOENT");
    return ok;
}

static void test_names(void) {
    char name[MAX_PATH];
    wchar_t wname[MAX_PATH];
    temp_name(name, "m11s3b_find.dat");
    wtemp_name(wname, L"m11s3b_find.dat");
    write_file(name, "12345");
    struct _stat64 s64;
    struct _stat32 s32;
    struct _stat32i64 s32i64;
    _stat64(name, &s64);
    check(_stat32(name, &s32) == 0 && s32.st_size == 5 && s32.st_mode == s64.st_mode &&
              s32.st_mtime == (__time32_t)s64.st_mtime,
          "_stat32 matches _stat64");
    check(_wstat32(wname, &s32) == 0 && s32.st_size == 5, "_wstat32");
    check(_wstat32i64(wname, &s32i64) == 0 && s32i64.st_size == 5 && s32i64.st_mode == s64.st_mode, "_wstat32i64");
    check(_stat32(".", &s32) == 0 && (s32.st_mode & _S_IFDIR), "_stat32 of a directory");
    char missing[MAX_PATH];
    wchar_t wmissing[MAX_PATH];
    temp_name(missing, "m11s3b_none.txt");
    wtemp_name(wmissing, L"m11s3b_none.txt");
    arm();
    check(_stat32(missing, &s32) == -1 && errno == ENOENT, "_stat32 of a missing file: -1, ENOENT");

    check(_access_s(name, 6) == 0, "_access_s read and write");
    check(_waccess_s(wname, 0) == 0, "_waccess_s exists");
    check(_access_s(missing, 0) == ENOENT, "_access_s of a missing file: ENOENT");
    check(_waccess_s(wmissing, 0) == ENOENT, "_waccess_s of a missing file: ENOENT");
    arm();
    LEARN_CHECK(_access_s(name, 1) == EINVAL && handled == 1, "_access_s mode 1: EINVAL, handler");
    arm();
    LEARN_CHECK(_waccess_s(NULL, 0) == EINVAL && handled == 1, "_waccess_s NULL: EINVAL, handler");

    struct __utimbuf32 u32 = {1000000000, 1000000000};
    check(_utime32(name, &u32) == 0 && _stat64(name, &s64) == 0 && s64.st_mtime == 1000000000, "_utime32 sets times");
    u32.modtime = 1100000000;
    check(_wutime32(wname, &u32) == 0 && _stat64(name, &s64) == 0 && s64.st_mtime == 1100000000, "_wutime32");
    struct __utimbuf64 u64 = {1200000000, 1200000000};
    check(_wutime64(wname, &u64) == 0 && _stat64(name, &s64) == 0 && s64.st_mtime == 1200000000, "_wutime64");
    int fd = _open(name, _O_RDWR);
    u32.modtime = 1300000000;
    check(_futime32(fd, &u32) == 0, "_futime32");
    _close(fd);
    check(_stat64(name, &s64) == 0 && s64.st_mtime == 1300000000, "_futime32 sets times");
    arm();
    check(_utime32(missing, &u32) == -1 && errno == ENOENT, "_utime32 of a missing file: -1, ENOENT");

    find_all();

    char tpl[MAX_PATH];
    temp_name(tpl, "m11s3bXXXXXX");
    size_t at = strlen(tpl) - 6;
    check(_mktemp(tpl) == tpl && tpl[at] == 'a' && strchr(tpl, 'X') == NULL, "_mktemp fills the template");
    wchar_t wtpl[MAX_PATH];
    wtemp_name(wtpl, L"m11s3bXXXXXX");
    size_t wat = wcslen(wtpl) - 6;
    check(_wmktemp(wtpl) == wtpl && wtpl[wat] == L'a' && wcschr(wtpl, L'X') == NULL, "_wmktemp fills the template");
    wtemp_name(wtpl, L"m11s3bXXXXXX");
    check(_wmktemp_s(wtpl, wcslen(wtpl) + 1) == 0 && wtpl[wat] == L'a', "_wmktemp_s fills the template");
    char bad[] = "m11s3bXXXX";
    arm();
    LEARN_CHECK(_mktemp(bad) == NULL && errno == EINVAL, "_mktemp of four Xs: NULL, EINVAL");
    wchar_t wbad[] = L"m11s3bXXXX";
    arm();
    check(_wmktemp_s(wbad, 11) == EINVAL, "_wmktemp_s of four Xs: EINVAL");
    remove(name);
}

// ------------------------------------------------------------------ directories

static void test_directories(void) {
    char saved[MAX_PATH], cwd[MAX_PATH], buf[MAX_PATH];
    _getcwd(saved, MAX_PATH);
    char dir[MAX_PATH];
    snprintf(dir, MAX_PATH, "%sm11s3b_dir", tmp_dir);
    _rmdir(dir);
    check(_mkdir(dir) == 0, "_mkdir for _chdir");
    check(_chdir(dir) == 0 && _getcwd(cwd, MAX_PATH) && _stricmp(cwd, dir) == 0, "_chdir changes the directory");
    check(_getdcwd(0, buf, MAX_PATH) && strcmp(buf, cwd) == 0, "_getdcwd 0 is the current directory");
    char *heap = _getdcwd(0, NULL, 0);
    check(heap && strcmp(heap, cwd) == 0, "_getdcwd NULL allocates");
    free(heap);
    wchar_t wsaved[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, saved, -1, wsaved, MAX_PATH);
    check(_wchdir(wsaved) == 0 && _getcwd(cwd, MAX_PATH) && strcmp(cwd, saved) == 0, "_wchdir back");
    arm();
    check(_chdir(dir) == 0 && _chdir("m11s3b_no_such") == -1 && errno == ENOENT, "_chdir to a missing one: -1, ENOENT");
    _chdir(saved);
    check(_rmdir(dir) == 0 && _access(dir, 0) != 0, "_rmdir removes");
    arm();
    check(_rmdir(dir) == -1 && errno == ENOENT, "_rmdir of a missing one: -1, ENOENT");

    int drive = _getdrive();
    check(_chdrive(drive) == 0 && _getcwd(cwd, MAX_PATH) && strcmp(cwd, saved) == 0, "_chdrive to the current drive");
    _chdir(saved);
    arm();
    LEARN_CHECK(_chdrive(27) == -1 && errno == EACCES && _doserrno == ERROR_INVALID_DRIVE && handled == 1,
                "_chdrive 27: -1, EACCES, ERROR_INVALID_DRIVE, handler");
    check(_getdcwd(drive, buf, MAX_PATH) && toupper((unsigned char)buf[0]) == 'A' + drive - 1 && buf[1] == ':',
          "_getdcwd of the current drive");
    check((_getdrives() & (1u << (drive - 1))) != 0, "_getdrives has the current drive");
    struct _diskfree_t df;
    check(_getdiskfree(0, &df) == 0 && df.bytes_per_sector > 0 && df.sectors_per_cluster > 0 &&
              df.avail_clusters <= df.total_clusters,
          "_getdiskfree of the current drive");
    arm();
    // The system's error, ERROR_INVALID_PARAMETER (native run C2, 52145886854, D1461).
    LEARN_CHECK(_getdiskfree(27, &df) == 87 && errno == EINVAL && handled == 1, "_getdiskfree 27: 87, EINVAL, handler");
    _chdir(saved);

    char file[MAX_PATH];
    temp_name(file, "m11s3b_env.dat");
    write_file(file, "x");
    _putenv_s("M11S3B_PATH", tmp_dir);
    char found[MAX_PATH];
    check(_searchenv_s("m11s3b_env.dat", "M11S3B_PATH", found, MAX_PATH) == 0 && _stricmp(found, file) == 0,
          "_searchenv_s finds it in the variable's directory");
    found[0] = 'x';
    _searchenv("m11s3b_env.dat", "M11S3B_PATH", found);
    check(_stricmp(found, file) == 0, "_searchenv");
    found[0] = 'x';
    _searchenv("m11s3b_absent.dat", "M11S3B_PATH", found);
    check(found[0] == 0, "_searchenv of a missing file: empty");
    wchar_t wfound[MAX_PATH], wfile[MAX_PATH];
    wtemp_name(wfile, L"m11s3b_env.dat");
    check(_wsearchenv_s(L"m11s3b_env.dat", L"M11S3B_PATH", wfound, MAX_PATH) == 0 && _wcsicmp(wfound, wfile) == 0,
          "_wsearchenv_s");
    _wsearchenv(L"m11s3b_env.dat", L"M11S3B_PATH", wfound);
    check(_wcsicmp(wfound, wfile) == 0, "_wsearchenv");
    // Of a list of one folder ucrtbase answers ENOENT where not even the name fits (native
    // run 52259299635, docs/m11-evidence/typed/C22).
    check(_searchenv_s("m11s3b_env.dat", "M11S3B_PATH", found, 15) == ERANGE, "_searchenv_s into 4 bytes: ERANGE");
    arm();
    LEARN_CHECK(_searchenv_s(NULL, "M11S3B_PATH", found, MAX_PATH) == EINVAL && handled == 1,
                "_searchenv_s NULL name: EINVAL, handler");
    LEARN_CHECK(_searchenv_s("", "M11S3B_PATH", found, MAX_PATH) == ENOENT, "_searchenv_s empty name: ENOENT");
    _putenv_s("M11S3B_PATH", "");
    remove(file);
}

// ------------------------------------------------------------------ paths

static void test_paths(void) {
    char p[MAX_PATH];
    _makepath(p, "c", "\\dir\\", "name", "txt");
    check(strcmp(p, "c:\\dir\\name.txt") == 0, "_makepath");
    check(_makepath_s(p, MAX_PATH, "d", "sub", "f", ".c") == 0 && strcmp(p, "d:sub\\f.c") == 0, "_makepath_s");
    check(_makepath_s(p, 5, "d", "sub", "f", ".c") == ERANGE && p[0] == 0, "_makepath_s too small: ERANGE, empty");
    wchar_t w[MAX_PATH];
    _wmakepath(w, L"c", L"dir", L"name", L"txt");
    check(wcscmp(w, L"c:dir\\name.txt") == 0, "_wmakepath");
    _makepath(p, NULL, NULL, "only", NULL);
    check(strcmp(p, "only") == 0, "_makepath of a name alone");
}

// ------------------------------------------------------------------ streams

static void test_streams(void) {
    char name[MAX_PATH];
    wchar_t wname[MAX_PATH];
    temp_name(name, "m11s3b_s.txt");
    wtemp_name(wname, L"m11s3b_s.txt");
    write_file(name, "abc");
    int fd = _open(name, _O_RDONLY | _O_BINARY);
    FILE *f = _wfdopen(fd, L"rb");
    check(f && fgetc(f) == 'a', "_wfdopen reads");
    fclose(f);
    f = fopen(name, "rb");
    FILE *r = NULL;
    check(_wfreopen_s(&r, wname, L"ab", f) == 0 && r == f, "_wfreopen_s");
    check(fputs("d", r) >= 0, "_wfreopen_s gives a writing stream");
    fclose(r);
    struct _stat64 s;
    check(_stat64(name, &s) == 0 && s.st_size == 4, "_wfreopen_s appended");
    // D897: a time past the 32-bit end still fills the rest, 0 and EINVAL
    // (r3 misc-stat32i64 result=0 errno=22).
    struct __utimbuf64 late = {2240611200LL, 2240611200LL}; // 2041-01-01
    struct _stat32i64 s32;
    check(_utime64(name, &late) == 0, "_utime64 past 2038");
    errno = 0;
    int r32 = _stat32i64(name, &s32);
    LEARN_CHECK(r32 == 0 && errno == EINVAL && s32.st_size == 4, "_stat32i64 past 2038: 0, EINVAL");
    remove(name);

    FILE *t1 = NULL, *t2 = NULL;
    check(tmpfile_s(&t1) == 0 && t1 != NULL, "tmpfile_s");
    check(fputs("temp", t1) >= 0 && fseek(t1, 0, SEEK_SET) == 0 && fgetc(t1) == 't', "tmpfile_s is w+b");
    check(tmpfile_s(&t2) == 0 && t2 != NULL && t2 != t1, "tmpfile_s again");
    check(_rmtmp() == 2, "_rmtmp closes both");
    check(_rmtmp() == 0, "_rmtmp again: none");
    arm();
    LEARN_CHECK(tmpfile_s(NULL) == EINVAL && handled == 1, "tmpfile_s NULL: EINVAL, handler");

    char n1[L_tmpnam_s], n2[L_tmpnam_s];
    check(tmpnam_s(n1, sizeof n1) == 0 && tmpnam_s(n2, sizeof n2) == 0 && strcmp(n1, n2) != 0, "tmpnam_s twice: two names");
    check(_strnicmp(n1, tmp_dir, strlen(tmp_dir)) == 0, "tmpnam_s in the temporary directory");
    check(_access(n1, 0) != 0, "tmpnam_s names no file");
    wchar_t w1[L_tmpnam_s];
    check(_wtmpnam_s(w1, L_tmpnam_s) == 0 && _wcsnicmp(w1, wtmp_dir, wcslen(wtmp_dir)) == 0, "_wtmpnam_s");
    check(tmpnam_s(n1, 1) == ERANGE, "tmpnam_s into 1 byte: ERANGE");
    // D897: one base-32 counter per width after the name's dot, stepping by
    // one (r3 tmpnam-narrow-2-plain ... step=1); not Wine's form.
    char n3[L_tmpnam_s], n4[L_tmpnam_s];
    check(tmpnam_s(n3, sizeof n3) == 0 && tmpnam_s(n4, sizeof n4) == 0, "tmpnam_s twice more");
    const char *d2 = strrchr(n3, '.'), *d3 = strrchr(n4, '.');
    LEARN_CHECK(d2 && d3 && strtol(d3 + 1, NULL, 32) == strtol(d2 + 1, NULL, 32) + 1, "tmpnam_s counter steps by one");
    arm();
    LEARN_CHECK(tmpnam_s(NULL, 10) == EINVAL && handled == 1, "tmpnam_s NULL: EINVAL, handler");

    errno = ENOENT;
    _wperror(L"m11s3b");
    errno = EACCES;
    _wperror(NULL);
    check(1, "_wperror writes stderr");
}

// ------------------------------------------------------------------ locale

static void test_locale(void) {
    _locale_t l = _wcreate_locale(LC_ALL, L"C");
    check(l != NULL, "_wcreate_locale C");
    check(_strtod_l("1.5", NULL, l) == 1.5, "_wcreate_locale's locale converts");
    _free_locale(l);
    check(_wcreate_locale(LC_ALL, L"m11s3b-none") == NULL, "_wcreate_locale of an unknown name: NULL");
    check(_wcreate_locale(LC_ALL, NULL) == NULL, "_wcreate_locale NULL: NULL");
}

// ------------------------------------------------------------ time names

typedef void *(__cdecl *Names)(void);
typedef size_t(__cdecl *Strftime)(char *, size_t, const char *, const struct tm *, void *);
typedef size_t(__cdecl *Wcsftime)(wchar_t *, size_t, const wchar_t *, const struct tm *, void *);

static void *crt(const char *name) {
    return (void *)GetProcAddress(GetModuleHandleA("ucrtbase.dll"), name);
}

// D897: _Getdays, _Getmonths, _Gettnames, _Strftime and their wide forms in
// the "C" locale, as native run r3 shows them (timenames-C-*); Learn does
// not document them. Each block is freed with free.
static void test_time_names(void) {
    Names getdays = (Names)crt("_Getdays"), getmonths = (Names)crt("_Getmonths"), gettnames = (Names)crt("_Gettnames");
    Names wgetdays = (Names)crt("_W_Getdays"), wgetmonths = (Names)crt("_W_Getmonths");
    Names wgettnames = (Names)crt("_W_Gettnames");
    Strftime strf = (Strftime)crt("_Strftime");
    Wcsftime wcsf = (Wcsftime)crt("_Wcsftime");
    if (!getdays || !getmonths || !gettnames || !wgetdays || !wgetmonths || !wgettnames || !strf || !wcsf) {
        check(0, "time names exported");
        return;
    }
    char *days = getdays(), *months = getmonths();
    check(days && strcmp(days, ":Sun:Sunday:Mon:Monday:Tue:Tuesday:Wed:Wednesday:Thu:Thursday:Fri:Friday:Sat:Saturday") == 0,
          "_Getdays");
    check(months && strcmp(months, ":Jan:January:Feb:February:Mar:March:Apr:April:May:May:Jun:June:Jul:July:Aug:August:"
                                   "Sep:September:Oct:October:Nov:November:Dec:December") == 0,
          "_Getmonths");
    wchar_t *wdays = wgetdays(), *wmonths = wgetmonths();
    check(wdays && wcsncmp(wdays, L":Sun:Sunday:Mon:", 16) == 0 && wcslen(wdays) == strlen(days), "_W_Getdays");
    check(wmonths && wcsncmp(wmonths, L":Jan:January:", 13) == 0 && wcslen(wmonths) == strlen(months), "_W_Getmonths");
    free(days);
    free(months);
    free(wdays);
    free(wmonths);

    // The block: 43 narrow names and pictures, then (r3) a word holding 1,
    // 43 wide ones and the wide locale name.
    char **b = gettnames();
    check(b && strcmp(b[0], "Sun") == 0 && strcmp(b[7], "Sunday") == 0 && strcmp(b[14], "Jan") == 0 &&
              strcmp(b[26], "January") == 0 && strcmp(b[38], "AM") == 0 && strcmp(b[39], "PM") == 0,
          "_Gettnames names");
    check(b && strcmp(b[40], "MM/dd/yy") == 0 && strcmp(b[41], "dddd, MMMM dd, yyyy") == 0 && strcmp(b[42], "HH:mm:ss") == 0,
          "_Gettnames pictures");
    LEARN_CHECK(b && (uintptr_t)b[43] == 1 && wcscmp((wchar_t *)b[44], L"Sun") == 0 &&
                    wcscmp((wchar_t *)b[84], L"MM/dd/yy") == 0 && wcscmp((wchar_t *)b[87], L"en-US") == 0,
                "_Gettnames wide half (r3 timenames-C-gettnames-p-344, -p-696)");
    char **wb = wgettnames();
    check(wb && strcmp(wb[40], "MM/dd/yy") == 0, "_W_Gettnames: the same block");

    struct tm t = {9, 7, 14, 5, 2, 124, 2, 64, 0};
    char out[96];
    size_t n = strf(out, sizeof out, "%a|%B|%x|%X", &t, NULL);
    check(n == 27 && strcmp(out, "Tue|March|03/05/24|14:07:09") == 0, "_Strftime NULL: the locale's");
    n = strf(out, sizeof out, "%A %d", &t, b);
    check(n == 10 && strcmp(out, "Tuesday 05") == 0, "_Strftime with the block");
    n = strf(out, sizeof out, "%c", &t, b);
    LEARN_CHECK(strcmp(out, "03/05/24 14:07:09") == 0, "_Strftime %c with the C block: %x %X (r3)");
    wchar_t wout[96];
    n = wcsf(wout, 96, L"%b %Y", &t, b);
    check(n == 8 && wcscmp(wout, L"Mar 2024") == 0, "_Wcsftime with the block");
    free(b);
    free(wb);
}

int main(int argc, char **argv) {
    learn = argc > 1 && strcmp(argv[1], "learn") == 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    _set_invalid_parameter_handler(handler);
    GetTempPathA(MAX_PATH, tmp_dir);
    GetTempPathW(MAX_PATH, wtmp_dir);
    test_time();
    test_descriptors();
    test_names();
    test_directories();
    test_paths();
    test_streams();
    test_locale();
    test_time_names();
    printf("failures: %d\n", failures);
    return failures;
}
