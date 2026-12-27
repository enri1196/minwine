// level: crt
//
// M11 (D1328): msvcrt's searches, file status and file times against Wine's
// (tests/conformance/m11_b_p19a_find), in every structure: _finddata_t and
// _stat with the times msvcrt.dll's own plain names have (64-bit ones on x64,
// 32-bit ones on x86) and the i64 and 64 forms, narrow and wide.
//
// Not here, but in m11_b_p19a_names_learn: bad arguments, sizes and times that
// do not fit.
#include <time.h>
#include <sys/types.h>
#include <sys/stat.h>
#include <sys/utime.h>
#include <io.h>
#ifdef _WIN64
typedef struct _finddata64i32_t PLAIN;
typedef struct __finddata64_t PLAINI64;
typedef struct _wfinddata64i32_t WPLAIN;
typedef struct _wfinddata64_t WPLAINI64;
typedef struct _stat64i32 STAT;
typedef struct _stat64 STATI64;
typedef struct __utimbuf64 TIMES;
#else
typedef struct _finddata32_t PLAIN;
typedef struct _finddata32i64_t PLAINI64;
typedef struct _wfinddata32_t WPLAIN;
typedef struct _wfinddata32i64_t WPLAINI64;
typedef struct _stat32 STAT;
typedef struct _stat32i64 STATI64;
typedef struct __utimbuf32 TIMES;
#endif
#define MORE \
    X(intptr_t, _findfirst, (S, PLAIN *)) X(int, _findnext, (intptr_t, PLAIN *)) \
    X(intptr_t, _findfirsti64, (S, PLAINI64 *)) X(int, _findnexti64, (intptr_t, PLAINI64 *)) \
    X(intptr_t, _findfirst64, (S, struct __finddata64_t *)) X(int, _findnext64, (intptr_t, struct __finddata64_t *)) \
    X(intptr_t, _wfindfirst, (W, WPLAIN *)) X(int, _wfindnext, (intptr_t, WPLAIN *)) \
    X(intptr_t, _wfindfirsti64, (W, WPLAINI64 *)) X(int, _wfindnexti64, (intptr_t, WPLAINI64 *)) \
    X(intptr_t, _wfindfirst64, (W, struct _wfinddata64_t *)) X(int, _wfindnext64, (intptr_t, struct _wfinddata64_t *)) \
    X(int, _findclose, (intptr_t)) \
    X(int, _stat, (S, STAT *)) X(int, _wstat, (W, STAT *)) X(int, _fstat, (int, STAT *)) \
    X(int, _stati64, (S, STATI64 *)) X(int, _wstati64, (W, STATI64 *)) X(int, _fstati64, (int, STATI64 *)) \
    X(int, _wstat64, (W, struct _stat64 *)) \
    X(int, _utime, (S, TIMES *)) X(int, _wutime, (W, TIMES *)) X(int, _futime, (int, TIMES *)) \
    X(int, _utime32, (S, struct __utimbuf32 *)) X(int, _wutime32, (W, struct __utimbuf32 *)) \
    X(int, _futime32, (int, struct __utimbuf32 *)) \
    X(int, _wutime64, (W, struct __utimbuf64 *)) X(int, _futime64, (int, struct __utimbuf64 *)) \
    X(int, _wopen, (W, int, ...)) X(int, _close, (int))
#include "m11_b_p19a.h"

// 2001-09-09 01:46:40 UTC; the files are written a day before it and read a day
// after it. When they were created is the file system's to say (created).
#define MADE 1000000000LL
#define DAY 86400
static void stamp(const char *name, DWORD attributes) {
    HANDLE h = CreateFileA(name, GENERIC_WRITE, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    FILETIME t[2];
    for (int i = 0; i < 2; i++) {
        ULONGLONG v = (MADE + (i ? DAY : -DAY) + 11644473600LL) * 10000000;
        t[i].dwLowDateTime = (DWORD)v, t[i].dwHighDateTime = (DWORD)(v >> 32);
    }
    SetFileTime(h, NULL, &t[1], &t[0]);
    CloseHandle(h);
    if (attributes) SetFileAttributesA(name, attributes);
}

static int created(const char *name, long long t) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    GetFileAttributesExA(name, GetFileExInfoStandard, &d);
    ULONGLONG v = (ULONGLONG)d.ftCreationTime.dwHighDateTime << 32 | d.ftCreationTime.dwLowDateTime;
    return (long long)(v / 10000000) - 11644473600LL == t;
}

// Every file of the directory, in the order of its name: the searches give them
// in the file system's.
static char lines[8][120];
static int count;
static void add(const char *name, unsigned attrib, long long size, long long c, long long a, long long w) {
    char line[120];
    int dots = name[0] == '.';
    // The directories' own times are the day's.
    sprintf(line, "%s %#x", name, attrib);
    if (!dots) sprintf(line + strlen(line), " %lld bytes, created ok %d, read %+lld, written %+lld", size, created(name, c), (a - MADE) / DAY, (w - MADE) / DAY);
    int at = count++;
    while (at > 0 && strcmp(lines[at - 1], line) > 0) strcpy(lines[at], lines[at - 1]), at--;
    strcpy(lines[at], line);
}
static const char *narrowed(const wchar_t *w) {
    static char b[260];
    WideCharToMultiByte(1252, 0, w, -1, b, 260, NULL, NULL);
    return b;
}
#define SEARCH(first, next, type, spec, NAME) { \
        type d; \
        memset(&d, 0, sizeof d); \
        count = 0; \
        intptr_t h = p_##first(spec, &d); \
        int r = h == -1 ? -1 : 0; \
        for (; r == 0; r = ERR(p_##next(h, &d))) add(NAME(d.name), d.attrib, d.size, d.time_create, d.time_access, d.time_write); \
        printf(#first ": %d, then %d %s, _findclose %d\n", count, r, errname(), p__findclose(h)); \
        for (int i = 0; i < count; i++) if (!shown) printf("  %s\n", lines[i]); \
        else if (strcmp(all[i], lines[i])) printf("  DIFFERS: %s\n", lines[i]); \
        if (!shown) memcpy(all, lines, sizeof all); \
        shown = 1; \
    }

static void searches(void) {
    static char all[8][120];
    int shown = 0;
    SEARCH(_findfirst, _findnext, PLAIN, "*", )
    SEARCH(_findfirsti64, _findnexti64, PLAINI64, "*", )
    SEARCH(_findfirst64, _findnext64, struct __finddata64_t, "*.*", )
    SEARCH(_wfindfirst, _wfindnext, WPLAIN, L"*", narrowed)
    SEARCH(_wfindfirsti64, _wfindnexti64, WPLAINI64, L"*", narrowed)
    SEARCH(_wfindfirst64, _wfindnext64, struct _wfinddata64_t, L"*", narrowed)
    PLAIN d;
    intptr_t h = p__findfirst("f?ve.txt", &d);
    printf("one: %d %s", h != -1, d.name);
    printf(" %d\n", p__findclose(h));
    WPLAIN e;
    h = ERR(p__wfindfirst(L"*.none", &e));
    printf("none: %d %s\n", (int)h, errname());
    h = ERR(p__findfirst("none\\*", &d));
    printf("no directory: %d %s\n", (int)h, errname());
}

#define SHOW(name, call, buffer) { \
        memset(&buffer, '#', sizeof buffer); \
        int r = ERR(call); \
        printf(#call ": %d", r); \
        if (r) printf(" %s\n", errname()); \
        else \
            printf(" mode %#o links %d size %lld created ok %d read %+d written %+d\n", buffer.st_mode, buffer.st_nlink, \
                   (long long)buffer.st_size, created(name, buffer.st_ctime), (int)((buffer.st_atime - MADE) / DAY), \
                   (int)((buffer.st_mtime - MADE) / DAY)); \
    }

static void status(void) {
    STAT s;
    STATI64 i;
    struct _stat64 l;
    SHOW("five.txt", p__stat("five.txt", &s), s)
    SHOW("five.txt", p__wstat(L"five.txt", &s), s)
    SHOW("five.txt", p__stati64("five.txt", &i), i)
    SHOW("five.txt", p__wstati64(L"five.txt", &i), i)
    SHOW("five.txt", p__wstat64(L"five.txt", &l), l)
    SHOW("fixed.bat", p__stat("fixed.bat", &s), s)
    SHOW("dir", p__wstati64(L"dir", &i), i)
    SHOW("none", p__stat("none", &s), s)
    SHOW("none", p__wstat64(L"none", &l), l)
    int fd = p__wopen(L"five.txt", _O_RDONLY);
    SHOW("five.txt", p__fstat(fd, &s), s)
    SHOW("five.txt", p__fstati64(fd, &i), i)
    p__close(fd);
    printf("devices: %d %d\n", s.st_dev == s.st_rdev, i.st_dev == i.st_rdev);
}

// How far from MADE five.txt's times are now.
static void times(const char *what, int r) {
    struct _stat64 s;
    p__wstat64(L"five.txt", &s);
    printf("%s: %d read %+lld written %+lld\n", what, r, s.st_atime - MADE, s.st_mtime - MADE);
}

static void setting(void) {
    TIMES t = {MADE + 1, MADE + 2};
    struct __utimbuf32 s = {MADE + 3, MADE + 4};
    struct __utimbuf64 l = {MADE + 5, MADE + 6};
    times("_utime", p__utime("five.txt", &t));
    times("_utime32", p__utime32("five.txt", &s));
    t.actime += 10, s.actime += 10, l.actime += 10;
    times("_wutime", p__wutime(L"five.txt", &t));
    times("_wutime32", p__wutime32(L"five.txt", &s));
    times("_wutime64", p__wutime64(L"five.txt", &l));
    t.modtime += 20, s.modtime += 20, l.modtime += 20;
    int fd = p__wopen(L"five.txt", _O_RDWR);
    times("_futime", p__futime(fd, &t));
    times("_futime32", p__futime32(fd, &s));
    times("_futime64", p__futime64(fd, &l));
    __time64_t before = _time64(NULL);
    int r = p__futime(fd, NULL);
    p__close(fd);
    struct _stat64 now;
    p__wstat64(L"five.txt", &now);
    printf("_futime, now: %d %d", r, now.st_mtime >= before && now.st_mtime <= before + 5);
    times(", _utime", p__utime("five.txt", &t));
    r = p__utime("five.txt", NULL);
    p__wstat64(L"five.txt", &now);
    printf("_utime, now: %d %d\n", r, now.st_mtime >= before && now.st_mtime <= before + 5);
    r = ERR(p__wutime(L"none", &t));
    printf("_wutime of nothing: %d %s\n", r, errname());
}

int main(void) {
    if (!begin(L"find")) return end(1);
    TEXT_FILE("five.txt", "12345");
    TEXT_FILE("empty", "");
    TEXT_FILE("fixed.bat", "rem");
    CreateDirectoryA("dir", NULL);
    stamp("five.txt", FILE_ATTRIBUTE_ARCHIVE);
    stamp("empty", FILE_ATTRIBUTE_ARCHIVE);
    stamp("fixed.bat", FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_ARCHIVE);
    stamp("dir", 0);
    searches();
    status();
    setting();
    SetFileAttributesA("fixed.bat", FILE_ATTRIBUTE_NORMAL);
    DeleteFileA("five.txt"), DeleteFileA("empty"), DeleteFileA("fixed.bat"), RemoveDirectoryA("dir");
    return end(0);
}
