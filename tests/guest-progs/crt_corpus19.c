// level: crt
//
// M8b Task 19 (D178): the ucrtbase functions the approved corpus reached
// as first blockers, each with its documented contract. Prints one line
// per check; no addresses, times of day or host paths.
//
// - streams: fgetpos/fsetpos, _get_stream_buffer_pointers, the _s printf
//   and _itoa_s forms, _callnewh and the new handler;
// - the Task 20 benchmark's stream path (setvbuf full buffering, fprintf,
//   fflush, fread readback);
// - threads: _beginthreadex's exit code, _beginthread;
// - rand/srand, rand_s, qsort, bsearch;
// - descriptors and names: _open, _sopen_s, _fstat64, _stat64, _chsize_s,
//   _futime64, _access, _unlink, remove, _fullpath;
// - calendar time: _gmtime64(_s), _localtime64(_s), _mktime64,
//   _mkgmtime64, _tzset's values in the run's zone, strftime.
//
// Where the oracle differs from Microsoft's documentation, the check is in
// crt_corpus19_windows instead (D49).
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <process.h>
#include <share.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/utime.h>
#include <time.h>
#include <windows.h>

static int handled;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static int __cdecl cmp_int(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    return x < y ? -1 : x > y;
}
static int __cdecl cmp_str(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }

static unsigned __stdcall worker(void *arg) { return 40u + (unsigned)(uintptr_t)arg; }
static HANDLE plain_done;
static void __cdecl plain(void *arg) {
    (void)arg;
    SetEvent(plain_done);
}

static void show_tm(const char *label, const struct tm *t) {
    if (!t) {
        printf("%s NULL\n", label);
        return;
    }
    printf("%s %d-%02d-%02d %02d:%02d:%02d wday %d yday %d dst %d\n", label, t->tm_year + 1900, t->tm_mon + 1, t->tm_mday,
           t->tm_hour, t->tm_min, t->tm_sec, t->tm_wday, t->tm_yday, t->tm_isdst);
}

typedef int(__cdecl *bufptr_fn)(FILE *, char ***, char ***, int **);
typedef int(__cdecl *newh_fn)(size_t);
typedef int(__cdecl *rands_fn)(unsigned *);
typedef int(__cdecl *chsize_fn)(int, __int64);

int main(void) {
    HMODULE ucrt = GetModuleHandleW(L"ucrtbase.dll");
    _set_invalid_parameter_handler(handler);

    // ---- streams
    FILE *f = fopen("pos.txt", "w+b");
    fputs("0123456789", f);
    fpos_t pos;
    fseek(f, 3, SEEK_SET);
    printf("fgetpos %d %lld\n", fgetpos(f, &pos), (long long)pos);
    fseek(f, 0, SEEK_END);
    printf("fsetpos %d getc %c\n", fsetpos(f, &pos), getc(f));
    bufptr_fn bufptr = (bufptr_fn)(void *)GetProcAddress(ucrt, "_get_stream_buffer_pointers");
    char **base = NULL, **next = NULL;
    int *count = NULL;
    printf("buffer pointers %d %d\n", bufptr && bufptr(f, &base, &next, &count) == 0, base && next && count);
    fclose(f);
    char buf[16];
    printf("sprintf_s %d [%s]\n", sprintf_s(buf, sizeof buf, "%d-%s", 42, "ok"), buf);
    printf("_itoa_s %d [%s]", _itoa_s(255, buf, sizeof buf, 16), buf);
    printf(" %d [%s]", _itoa_s(-12, buf, sizeof buf, 10), buf);
    handled = 0;
    printf(" small %d [%s] handled %d", _itoa_s(12345, buf, 3, 10), buf, handled);
    printf(" radix %d\n", _itoa_s(1, buf, sizeof buf, 1));
    newh_fn callnewh = (newh_fn)(void *)GetProcAddress(ucrt, "_callnewh");
    printf("callnewh none %d\n", callnewh ? callnewh(7) : -9);

    // ---- the Task 20 benchmark's stream path: wb, a full 64 KiB buffer,
    // fprintf, the checked fflush, and readback
    static char big[65536];
    FILE *bench = fopen("bench.bin", "wb");
    printf("bench setvbuf %d", setvbuf(bench, big, _IOFBF, sizeof big));
    int total = 0;
    for (unsigned i = 0; i < 3; i++) total += fprintf(bench, "%08u %s %.6f\n", i, "minwine", 1.25);
    struct _stat64 bst;
    _stat64("bench.bin", &bst);
    printf(" wrote %d held %lld", total, (long long)bst.st_size);
    printf(" fflush %d", fflush(bench));
    _stat64("bench.bin", &bst);
    printf(" size %lld close %d\n", (long long)bst.st_size, fclose(bench));
    bench = fopen("bench.bin", "rb");
    char line[40];
    size_t got = fread(line, 1, 26, bench);
    printf("bench readback %zu [%.25s]", got, line);
    size_t rest = fread(line, 1, sizeof line, bench);
    rest += fread(line, 1, sizeof line, bench);
    printf(" rest %zu eof %d\n", rest, feof(bench) != 0);
    fclose(bench);
    remove("bench.bin");

    // ---- threads
    unsigned tid = 0;
    HANDLE t = (HANDLE)_beginthreadex(NULL, 0, worker, (void *)2, 0, &tid);
    DWORD code = 0;
    printf("beginthreadex %d", t != NULL && tid != 0);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    printf(" exit %lu\n", code);
    plain_done = CreateEventW(NULL, TRUE, FALSE, NULL);
    printf("beginthread %d", _beginthread(plain, 0, NULL) != (uintptr_t)-1);
    printf(" ran %d\n", WaitForSingleObject(plain_done, 10000) == WAIT_OBJECT_0);
    handled = 0;
    errno = 0;
    printf("beginthreadex null %d errno %d handled %d\n", _beginthreadex(NULL, 0, NULL, NULL, 0, NULL) == 0, errno, handled);

    // ---- rand, sorting
    srand(1);
    int a = rand(), b = rand(), c = rand(), d = rand();
    printf("rand %d %d %d %d\n", a, b, c, d);
    srand(1);
    printf("srand repeats %d\n", rand() == a);
    rands_fn rands = (rands_fn)(void *)GetProcAddress(ucrt, "rand_s");
    unsigned v1 = 0, v2 = 0;
    printf("rand_s %d %d\n", rands(&v1), rands(&v2));
    int nums[] = {5, -3, 9, 0, 9, 2, 7, -8};
    qsort(nums, 8, sizeof nums[0], cmp_int);
    printf("qsort");
    for (int i = 0; i < 8; i++) printf(" %d", nums[i]);
    int key = 7, miss = 4;
    int *hit = bsearch(&key, nums, 8, sizeof nums[0], cmp_int);
    printf(" bsearch %d %d\n", hit ? *hit : -1, bsearch(&miss, nums, 8, sizeof nums[0], cmp_int) == NULL);
    const char *words[] = {"pear", "apple", "fig", "banana"};
    qsort(words, 4, sizeof words[0], cmp_str);
    printf("qsort strings %s %s %s %s\n", words[0], words[1], words[2], words[3]);

    // ---- descriptors and names
    int fd = _open("io.bin", _O_CREAT | _O_TRUNC | _O_WRONLY | _O_BINARY, _S_IREAD | _S_IWRITE);
    printf("open %d write %d", fd >= 3, _write(fd, "abc\ndef", 7));
    struct _stat64 st;
    printf(" fstat %d size %lld reg %d\n", _fstat64(fd, &st), (long long)st.st_size, (st.st_mode & _S_IFMT) == _S_IFREG);
    chsize_fn chsize = (chsize_fn)(void *)GetProcAddress(ucrt, "_chsize_s");
    printf("chsize grow %d", chsize(fd, 12));
    _fstat64(fd, &st);
    printf(" %lld shrink %d", (long long)st.st_size, chsize(fd, 4));
    _fstat64(fd, &st);
    printf(" %lld\n", (long long)st.st_size);
    struct __utimbuf64 times = {1000000000, 1234567890};
    printf("futime %d", _futime64(fd, &times));
    printf(" close %d\n", _close(fd));
    printf("stat %d", _stat64("io.bin", &st));
    printf(" size %lld mtime %lld rw %o\n", (long long)st.st_size, (long long)st.st_mtime, st.st_mode & 0777);
    fd = _open("io.bin", _O_RDONLY | _O_TEXT);
    char text[16] = {0};
    printf("text read %d [", _read(fd, text, sizeof text - 1));
    for (char *p = text; *p; p++) printf(*p == '\n' ? "\\n" : "%c", *p);
    printf("] close %d\n", _close(fd));
    int sfd = -5;
    printf("sopen_s %d", _sopen_s(&sfd, "io.bin", _O_RDONLY, _SH_DENYNO, 0));
    printf(" fd %d close %d\n", sfd >= 3, _close(sfd));
    errno = 0;
    printf("sopen_s missing %d fd %d errno %d\n", _sopen_s(&sfd, "missing.bin", _O_RDONLY, _SH_DENYNO, 0), sfd, errno);
    errno = 0;
    printf("open missing %d errno %d\n", _open("missing.bin", _O_RDONLY), errno);
    errno = 0;
    printf("stat missing %d errno %d\n", _stat64("missing.bin", &st), errno);
    printf("access %d %d", _access("io.bin", 0), _access("io.bin", 6));
    errno = 0;
    printf(" missing %d errno %d\n", _access("missing.bin", 0), errno);
    char cwd[MAX_PATH], full[MAX_PATH], expected[MAX_PATH + 16];
    GetCurrentDirectoryA(sizeof cwd, cwd);
    snprintf(expected, sizeof expected, "%s\\io.bin", cwd);
    printf("fullpath %d", _fullpath(full, "sub\\..\\io.bin", sizeof full) == full && strcmp(full, expected) == 0);
    char *dyn = _fullpath(NULL, "io.bin", 0);
    printf(" alloc %d", dyn && strcmp(dyn, expected) == 0);
    free(dyn);
    errno = 0;
    printf(" small %d errno %d\n", _fullpath(full, "io.bin", 3) == NULL, errno);
    printf("unlink %d", _unlink("io.bin"));
    errno = 0;
    printf(" again %d errno %d", _unlink("io.bin"), errno);
    printf(" remove %d\n", remove("pos.txt"));

    // ---- calendar time
    __time64_t when = 795184889; // 1995-03-14 12:41:29 UTC
    show_tm("gmtime", _gmtime64(&when));
    __time64_t leap = 951782400;
    show_tm("gmtime leap", _gmtime64(&leap));
    __time64_t last = 32535215999LL;
    show_tm("gmtime last", _gmtime64(&last));
    struct tm out;
    handled = 0;
    __time64_t past = 32535215999LL + 86400 * 400;
    printf("gmtime_s range %d fields %d %d handled %d\n", _gmtime64_s(&out, &past), out.tm_year, out.tm_mday, handled);
    printf("gmtime_s %d", _gmtime64_s(&out, &when));
    show_tm("", &out);
    _tzset();
    long tz = -1;
    int dl = -1;
    _get_timezone(&tz);
    _get_daylight(&dl);
    printf("tzset timezone %ld daylight %d\n", tz, dl);
    show_tm("localtime", _localtime64(&when));
    printf("localtime_s %d", _localtime64_s(&out, &when));
    show_tm("", &out);
    struct tm in = {0};
    in.tm_year = 100;
    in.tm_mon = 1;
    in.tm_mday = 30;
    in.tm_hour = 25;
    in.tm_isdst = -1;
    printf("mktime %lld", (long long)_mktime64(&in));
    show_tm("", &in);
    struct tm g = {29, 41, 12, 14, 2, 95, 0, 0, 0};
    printf("mkgmtime %lld", (long long)_mkgmtime64(&g));
    show_tm("", &g);
    struct tm old = {0, 0, 0, 1, 0, 60, 0, 0, 0};
    printf("mkgmtime 1960 %lld\n", (long long)_mkgmtime64(&old));
    struct tm *t1 = _gmtime64(&when);
    char s[128];
    size_t n = strftime(s, sizeof s, "%a %A %b %B %d %H %I %j %m %M %p %S %U %w %W %y %Y %%", t1);
    printf("strftime %zu [%s]\n", n, s);
    n = strftime(s, sizeof s, "%x|%X|%D|%F|%T|%R|%e|%u|%V|%G|%g|%C|%h", t1);
    printf("strftime c99 %zu [%s]\n", n, s);
    n = strftime(s, sizeof s, "%#d %#j %#m %#H", t1);
    printf("strftime alt %zu [%s]\n", n, s);
    printf("strftime small %zu\n", strftime(s, 5, "%Y-%m", t1));
    handled = 0;
    printf("strftime bad %zu handled %d\n", strftime(s, sizeof s, "%Q", t1), handled);
    return 0;
}
