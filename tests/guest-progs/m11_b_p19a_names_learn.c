// level: crt
//
// M11 (D1328): what Learn says of msvcrt's directories, paths, searches, file
// status and temporary names where Wine does otherwise or prints nothing to
// compare. Each check names the rule; the program prints how many it made and
// those that failed (self-checking, tests/conformance/m11_b_p19a_names_learn).
// Rules that Learn does not have are marked (D1328).
#include <sys/types.h>
#include <sys/stat.h>
#include <sys/utime.h>
#include <direct.h>
#include <io.h>
#ifdef _WIN64
typedef struct _finddata64i32_t FOUND;
typedef struct _stat64i32 STAT;
typedef struct _stat64 STATI64;
#else
typedef struct _finddata32_t FOUND;
typedef struct _stat32 STAT;
typedef struct _stat32i64 STATI64;
#endif
#define MORE \
    X(int, _chdrive, (int)) X(int, _getdrive, (void)) X(unsigned long, _getdrives, (void)) X(unsigned, _getdiskfree, (unsigned, struct _diskfree_t *)) \
    X(int, _wmkdir, (W)) X(int, _wrmdir, (W)) X(int, _wchdir, (W)) \
    X(wchar_t *, _wgetcwd, (wchar_t *, int)) X(char *, _getdcwd, (int, char *, int)) \
    X(wchar_t *, _wgetdcwd, (int, wchar_t *, int)) X(wchar_t *, _wfullpath, (wchar_t *, W, size_t)) \
    X(errno_t, _splitpath_s, (S, char *, size_t, char *, size_t, char *, size_t, char *, size_t)) \
    X(errno_t, _wsplitpath_s, (W, wchar_t *, size_t, wchar_t *, size_t, wchar_t *, size_t, wchar_t *, size_t)) \
    X(errno_t, _makepath_s, (char *, size_t, S, S, S, S)) X(errno_t, _wmakepath_s, (wchar_t *, size_t, W, W, W, W)) \
    X(errno_t, _searchenv_s, (S, S, char *, size_t)) X(errno_t, _wsearchenv_s, (W, W, wchar_t *, size_t)) \
    X(int, _putenv, (S)) \
    X(int, _waccess, (W, int)) X(int, _wchmod, (W, int)) X(int, _wunlink, (W)) X(int, _wremove, (W)) \
    X(int, _wrename, (W, W)) \
    X(intptr_t, _findfirst, (S, FOUND *)) X(int, _findnext, (intptr_t, FOUND *)) X(int, _findclose, (intptr_t)) \
    X(int, _stat, (S, STAT *)) X(int, _wstat, (W, STAT *)) X(int, _fstat, (int, STAT *)) \
    X(int, _stati64, (S, STATI64 *)) X(int, _fstati64, (int, STATI64 *)) \
    X(int, _wstat64, (W, struct _stat64 *)) \
    X(int, _wutime64, (W, struct __utimbuf64 *)) X(int, _futime64, (int, struct __utimbuf64 *)) \
    X(int, _utime32, (S, struct __utimbuf32 *)) \
    X(int, _wopen, (W, int, ...)) X(int, _close, (int)) X(__int64, _lseeki64, (int, __int64, int)) \
    X(intptr_t, _get_osfhandle, (int)) \
    X(char *, _mktemp, (char *)) X(wchar_t *, _wmktemp, (wchar_t *)) \
    X(char *, tmpnam, (char *)) X(wchar_t *, _wtmpnam, (wchar_t *)) \
    X(errno_t, tmpnam_s, (char *, size_t)) X(errno_t, _wtmpnam_s, (wchar_t *, size_t)) \
    X(wchar_t *, _wtempnam, (W, W)) X(char *, _tempnam, (S, S)) X(void, free, (void *))
#include "m11_b_p19a.h"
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

static wchar_t w[MAX_PATH];
static char b[MAX_PATH];

static void directories(void) {
    FAILS(p__chdrive(27), -1, "EACCES", "_chdrive, past Z:");
    // ENOENT and not EINVAL for these two and two below (run 52106714478).
    FAILS(p__wmkdir(NULL), -1, "ENOENT", "_wmkdir, no name");
    FAILS(p__wrmdir(NULL), -1, "ENOENT", "_wrmdir, no name");
    FAILS(p__wchdir(NULL), -1, "EINVAL", "_wchdir, no name");
    FAILS(p__wgetcwd(w, 3) == NULL, 1, "ERANGE", "_wgetcwd, a small buffer");
    FAILS(p__wgetdcwd(0, w, 3) == NULL, 1, "ERANGE", "_wgetdcwd, a small buffer");
    FAILS(p__getdcwd(0, b, 0) == NULL, 1, "ERANGE", "_getdcwd, a buffer of 0");
    FAILS(p__wfullpath(w, L"some.name", 5) == NULL, 1, "ERANGE", "_wfullpath, a small buffer");
    IS(p__getdrives(), GetLogicalDrives(), "_getdrives");
    // "_getdiskfree": what GetDiskFreeSpace says of the drive; 0 is this one.
    struct _diskfree_t d = {0};
    DWORD sectors, bytes_, avail, total;
    GetDiskFreeSpaceA(NULL, &sectors, &bytes_, &avail, &total);
    IS(p__getdiskfree(0, &d), 0, "_getdiskfree");
    IS(d.total_clusters, total, "_getdiskfree, total_clusters");
    IS(d.sectors_per_cluster, sectors, "_getdiskfree, sectors_per_cluster");
    IS(d.bytes_per_sector, bytes_, "_getdiskfree, bytes_per_sector");
    IS(p__getdiskfree(p__getdrive(), &d), 0, "_getdiskfree of the drive by number");
    IS(p__getdiskfree(27, &d), ERROR_INVALID_PARAMETER, "_getdiskfree, past Z:");
    IS(p__getdiskfree(0, NULL), ERROR_INVALID_PARAMETER, "_getdiskfree, no structure");
}

static void paths(void) {
    char drive[3], dir[8];
    wchar_t name[8];
    // "_splitpath_s": a buffer too small, or one of NULL and a size, clears
    // them all.
    FILL(drive), FILL(dir);
    IS(p__splitpath_s("C:\\longer\\x", drive, 3, dir, 8, NULL, 0, NULL, 0), ERANGE, "_splitpath_s, a small buffer");
    IS(drive[0] | dir[0], 0, "_splitpath_s, all buffers empty");
    IS(p__splitpath_s("x", drive, 3, NULL, 8, NULL, 0, NULL, 0), EINVAL, "_splitpath_s, a size without a buffer");
    IS(p__splitpath_s("x", drive, 0, NULL, 0, NULL, 0, NULL, 0), EINVAL, "_splitpath_s, a buffer without a size");
    IS(p__splitpath_s(NULL, drive, 3, NULL, 0, NULL, 0, NULL, 0), EINVAL, "_splitpath_s, no path");
    IS(p__wsplitpath_s(L"longname.c", NULL, 0, NULL, 0, name, 8, NULL, 0), ERANGE, "_wsplitpath_s, a small buffer");
    IS(name[0], 0, "_wsplitpath_s, the buffer empty");
    FILL(b);
    IS(p__makepath_s(b, 8, "C", "dir", "name", "x"), ERANGE, "_makepath_s, a small buffer");
    IS(b[0], 0, "_makepath_s, the buffer empty");
    IS(p__makepath_s(NULL, 8, "C", "dir", "name", "x"), EINVAL, "_makepath_s, no buffer");
    IS(p__makepath_s(b, 0, "C", "dir", "name", "x"), EINVAL, "_makepath_s, a size of 0");
    IS(p__wmakepath_s(w, 3, NULL, NULL, L"name", NULL), ERANGE, "_wmakepath_s, a small buffer");
}

static void searching(void) {
    // "If varname doesn't match the name of an environment variable ... the
    // function returns zero, and the pathname variable is unchanged."
    FILL(b), FILL(w);
    IS(p__searchenv_s("none", "P19A_NONE", b, MAX_PATH), ENOENT, "_searchenv_s, no such variable");
    IS(b[0], 0, "_searchenv_s, no such variable");
    IS(p__wsearchenv_s(L"none", L"P19A_NONE", w, MAX_PATH), ENOENT, "_wsearchenv_s, no such variable");
    IS(w[0], 0, "_wsearchenv_s, no such variable");
    IS(p__searchenv_s("", "PATH", b, MAX_PATH), ENOENT, "_searchenv_s, an empty name");
    IS(p__searchenv_s(NULL, "PATH", b, MAX_PATH), EINVAL, "_searchenv_s, no name");
    IS(p__searchenv_s("x", "PATH", NULL, MAX_PATH), EINVAL, "_searchenv_s, no buffer");
    IS(p__searchenv_s("x", "PATH", b, 0), EINVAL, "_searchenv_s, a size of 0");
    TEXT_FILE("here", "");
    p__putenv("P19A=C:\\");
    IS(p__searchenv_s("here", "P19A", b, 4), ERANGE, "_searchenv_s, a small buffer (D1328)");
    IS(b[0], 0, "_searchenv_s, a small buffer (D1328)");
    p__putenv("P19A=");
    DeleteFileA("here");
}

static void status(void) {
    STAT s;
    STATI64 i;
    struct _stat64 l;
    FOUND d;
    FAILS(p__stat("a", NULL), -1, "EINVAL", "_stat, no buffer");
    FAILS(p__wstat(NULL, &s), -1, "EINVAL", "_wstat, no name");
    FAILS(p__fstat(77, &s), -1, "EBADF", "_fstat, no descriptor");
    FAILS(p__stat("*", &s), -1, "ENOENT", "_stat of a wildcard");
    FAILS((int)p__findfirst(NULL, &d), -1, "EINVAL", "_findfirst, no name");
    FAILS((int)p__findfirst("*", NULL), -1, "EINVAL", "_findfirst, no buffer");
    FAILS(p__findnext(-1, &d), -1, "EINVAL", "_findnext, no handle");
    // A size that st_size cannot hold is an error (D1328); the 64-bit forms say
    // it. A time before 1970 is refused.
    TEXT_FILE("a", "1");
    int f = p__wopen(L"a", _O_RDWR | _O_BINARY);
    DWORD n;
    DeviceIoControl((HANDLE)p__get_osfhandle(f), FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &n, NULL);
    p__lseeki64(f, 0x90000000LL, SEEK_SET);
    SetEndOfFile((HANDLE)p__get_osfhandle(f));
    FAILS(p__stat("a", &s), 0, "0", "_stat of 2.25 GiB");
    printf("observe _stat of 2.25 GiB: %ld\n", (long)s.st_size);
    FAILS(p__fstat(f, &s), 0, "0", "_fstat of 2.25 GiB");
    IS(p__stati64("a", &i), 0, "_stati64 of 2.25 GiB");
    IS(i.st_size, 0x90000000LL, "_stati64 of 2.25 GiB");
    IS(p__fstati64(f, &i), 0, "_fstati64 of 2.25 GiB");
    IS(i.st_size, 0x90000000LL, "_fstati64 of 2.25 GiB");
    IS(p__wstat64(L"a", &l), 0, "_wstat64 of 2.25 GiB");
    IS(l.st_size, 0x90000000LL, "_wstat64 of 2.25 GiB");
    struct __utimbuf64 t = {-1, 5};
    FAILS(p__wutime64(L"a", &t), -1, "EINVAL", "_wutime64, before 1970");
    FAILS(p__futime64(f, &t), -1, "EINVAL", "_futime64, before 1970");
    FAILS(p__futime64(77, NULL), -1, "EBADF", "_futime64, no descriptor");
    t.actime = 0x200000000LL;
    IS(p__futime64(f, &t), 0, "_futime64, after 2038");
    IS(p__wstat64(L"a", &l), 0, "_wstat64, after 2038");
    IS(l.st_atime, 0x200000000LL, "_wstat64, after 2038");
    p__close(f);
    f = p__wopen(L"a", _O_RDONLY);
    FAILS(p__futime64(f, NULL), -1, "EINVAL", "_futime64, not open for writing");
    p__close(f);
    FAILS(p__utime32(NULL, NULL), -1, "EINVAL", "_utime32, no name");
    FAILS(p__waccess(NULL, 0), -1, "EINVAL", "_waccess, no name");
    FAILS(p__wchmod(NULL, 0), -1, "EINVAL", "_wchmod, no name");
    FAILS(p__wunlink(NULL), -1, "ENOENT", "_wunlink, no name");
    FAILS(p__wremove(NULL), -1, "ENOENT", "_wremove, no name");
    // Without a new name it crashes on Windows (native runs r1 and C11).
    FAILS(p__wrename(NULL, L"b"), -1, "ENOENT", "_wrename, no old name");
    DeleteFileA("a");
}

// 1 for a name as tmpnam's: "\\s", letters and digits, a dot, digits; `first`
// for one that ends with the dot.
static int form(const char *s, int first) {
    if (s[0] != '\\' || s[1] != 's') return 0;
    size_t n = strspn(s + 2, "0123456789abcdefghijklmnopqrstuvwxyz");
    s += 2 + n;
    if (!n || *s++ != '.') return 0;
    return first ? !*s : *s && !s[strspn(s, "0123456789abcdefghijklmnopqrstuvwxyz")];
}

static void temporary(void) {
    // "tmpnam": a name in the root; "a file extension of sequential numbers is
    // appended ... after the first call"; L_tmpnam is 14 in the SDK's headers
    // for msvcrt.dll. The buffer for NULL is static.
    char one[14], two[14];
    char *p = p_tmpnam(NULL);
    IS(p != NULL, 1, "tmpnam");
    strcpy(one, p);
    IS(form(one, 1), 1, "tmpnam, the first");
    IS(p_tmpnam(two) == two, 1, "tmpnam into a buffer");
    IS(form(two, 0), 1, "tmpnam, the second");
    IS(GetFileAttributesA(two), INVALID_FILE_ATTRIBUTES, "tmpnam makes no file");
    IS(p_tmpnam(NULL) == p, 1, "tmpnam's own buffer");
    IS(strcmp(p, one) != 0 && strcmp(p, two) != 0, 1, "tmpnam, the third is another");
    wchar_t *q = p__wtmpnam(NULL);
    WideCharToMultiByte(CP_ACP, 0, q, -1, two, 14, NULL, NULL);
    IS(form(two, 1), 1, "_wtmpnam, the first");
    IS(p__wtmpnam(w) == w && wcscmp(w, q) != 0, 1, "_wtmpnam into a buffer");
    IS(p_tmpnam_s(b, 14), 0, "tmpnam_s");
    // It counts for itself (native run C34).
    IS(form(b, 1), 1, "tmpnam_s");
    // "tmpnam_s": ERANGE for a buffer too small, EINVAL for none.
    IS(p_tmpnam_s(b, 3), ERANGE, "tmpnam_s, a small buffer");
    IS(p_tmpnam_s(NULL, 14), EINVAL, "tmpnam_s, no buffer");
    IS(p__wtmpnam_s(w, 14), 0, "_wtmpnam_s");
    IS(p__wtmpnam_s(w, 3), ERANGE, "_wtmpnam_s, a small buffer");
    IS(p__wtmpnam_s(NULL, 14), EINVAL, "_wtmpnam_s, no buffer");

    // "_mktemp": NULL for "a badly formed template"; 26 names, then NULL and
    // EEXIST.
    char bad[] = "tXXX", many[] = "zXXXXXX";
    FAILS(p__mktemp(bad) == NULL, 1, "EINVAL", "_mktemp, too few X");
    FAILS(p__mktemp(NULL) == NULL, 1, "EINVAL", "_mktemp, no template");
    FAILS(p__wmktemp(NULL) == NULL, 1, "EINVAL", "_wmktemp, no template");
    int made = 0;
    char names[40][8];
    while (made < 40) {
        strcpy(many, "zXXXXXX");
        if (!ERR(p__mktemp(many))) break;
        spill(many, "", 0);
        strcpy(names[made++], many);
    }
    IS(made >= 26 && made <= 27, 1, "_mktemp, the names of one template");
    SAME(errname(), "EEXIST", "_mktemp, no name left");
    while (made) DeleteFileA(names[--made]);

    // "_tempnam": TMP's directory before the caller's; one that is not there is
    // passed over; a prefix of NULL is none.
    CreateDirectoryA("tmp", NULL);
    p__putenv("TMP=tmp");
    wchar_t *n = p__wtempnam(L"none", L"ab");
    IS(wcsncmp(n, L"tmp\\ab", 6), 0, "_wtempnam, TMP's directory");
    p_free(n);
    p__putenv("TMP=none");
    n = p__wtempnam(L"tmp\\", NULL);
    IS(wcsncmp(n, L"tmp\\", 4) == 0 && n[4] >= '0' && n[4] <= '9', 1, "_wtempnam, the caller's directory, no prefix");
    p_free(n);
    // The root then (native run C32).
    FAILS(wcsncmp(p__wtempnam(L"none", L"ab"), L"\\ab", 3), 0, "ENOENT", "_wtempnam, both directories missing");
    n = p__wtempnam(NULL, L"ab");
    IS(wcsncmp(n, L"\\ab", 3), 0, "_wtempnam, the root");
    p_free(n);
    p__putenv("TMP=");
    n = p__wtempnam(L"none", L"ab");
    IS(wcsncmp(n, L"\\ab", 3), 0, "_wtempnam, no TMP and a directory missing");
    p_free(n);
    p = p__tempnam("tmp", "cd");
    IS(strncmp(p, "tmp\\cd", 6), 0, "_tempnam, the caller's directory");
    p_free(p);
    RemoveDirectoryA("tmp");
}

int main(void) {
    if (!begin(L"names_learn")) return end(1);
    directories();
    paths();
    searching();
    status();
    temporary();
    printf("%d checks, %d failures\n", checks, failures);
    return end(failures != 0);
}
