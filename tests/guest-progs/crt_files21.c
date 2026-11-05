// level: crt
//
// M8b Task 21 phase 3 (D182): the corpus-required ucrtbase directory,
// search, descriptor and stream-opening exports: _getdrive, _mkdir,
// _wmkdir, _wrmdir, _wchmod, _wgetcwd, _wstat64i32, _findfirst64i32,
// _findnext64i32, _findclose, _dup, _dup2, _locking, _fsopen and
// freopen_s. One line per check; no addresses, times or host paths. Every
// file and directory it makes is removed again.
#include <direct.h>
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <share.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/locking.h>
#include <sys/stat.h>
#include <windows.h>

static int handled;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static void report(const char *what, long long r) {
    if (r == 0)
        printf("%s: ok handler %d\n", what, handled);
    else
        printf("%s: ret %lld handler %d errno %d\n", what, r, handled, errno);
    handled = 0;
    errno = 0;
}

// Only the result: the handler and errno for these differ from the oracle
// (crt_files21_windows checks D182's behaviour).
static void result(const char *what, long long r) {
    printf("%s: ret %lld\n", what, r);
    handled = 0;
    errno = 0;
}

static void put_file(const char *name, const char *text) {
    FILE *f = fopen(name, "wb");
    if (f) {
        fputs(text, f);
        fclose(f);
    }
}

static void read_back(const char *label, const char *name) {
    char buf[32] = {0};
    FILE *f = fopen(name, "rb");
    if (f) {
        size_t n = fread(buf, 1, sizeof buf - 1, f);
        buf[n] = 0;
        fclose(f);
    }
    printf("%s [%s]\n", label, f ? buf : "(cannot open)");
}

static void directories(void) {
    wchar_t cwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    int d = _getdrive();
    int letter = cwd[1] == L':' ? (int)(towupper(cwd[0]) - L'A' + 1) : 0;
    printf("_getdrive matches the current directory: %s\n", d == letter ? "yes" : "no");

    report("_mkdir new", _mkdir("t21dir"));
    report("_mkdir existing", _mkdir("t21dir"));
    report("_mkdir missing parent", _mkdir("t21none\\sub"));
    put_file("t21dir\\f.txt", "x");
    report("_wrmdir not empty", _wrmdir(L"t21dir"));
    remove("t21dir\\f.txt");
    report("_wrmdir empty", _wrmdir(L"t21dir"));
    report("_wrmdir missing", _wrmdir(L"t21dir"));
    report("_wmkdir", _wmkdir(L"t21wide"));
    struct _stat64i32 st;
    report("_wstat64i32 directory", _wstat64i32(L"t21wide", &st));
    printf("  directory bit %s\n", (st.st_mode & _S_IFDIR) ? "yes" : "no");
    report("_wrmdir wide", _wrmdir(L"t21wide"));
    result("_mkdir NULL", _mkdir(NULL));

    wchar_t buf[MAX_PATH];
    wchar_t *r = _wgetcwd(buf, MAX_PATH);
    printf("_wgetcwd buffer matches: %s\n", r == buf && wcscmp(buf, cwd) == 0 ? "yes" : "no");
    wchar_t *a = _wgetcwd(NULL, 0);
    printf("_wgetcwd allocated matches: %s\n", a && wcscmp(a, cwd) == 0 ? "yes" : "no");
    free(a);
    errno = 0;
    r = _wgetcwd(buf, 2);
    printf("_wgetcwd too small: %s errno %d\n", r ? "buffer" : "NULL", errno);
    errno = 0;
    r = _wgetcwd(buf, 0);
    printf("_wgetcwd maxlen 0: %s\n", r ? "buffer" : "NULL");
    handled = 0;
    errno = 0;

    put_file("t21attr.txt", "12345");
    report("_wstat64i32 file", _wstat64i32(L"t21attr.txt", &st));
    printf("  size %ld regular %s write %s mtime set %s\n", st.st_size, (st.st_mode & _S_IFREG) ? "yes" : "no",
           (st.st_mode & _S_IWRITE) ? "yes" : "no", st.st_mtime > 0 ? "yes" : "no");
    report("_wstat64i32 missing", _wstat64i32(L"t21nofile.txt", &st));
    report("_wchmod read-only", _wchmod(L"t21attr.txt", _S_IREAD));
    printf("  writable %s\n", _waccess(L"t21attr.txt", 2) == 0 ? "yes" : "no");
    _wstat64i32(L"t21attr.txt", &st);
    printf("  stat write bit %s\n", (st.st_mode & _S_IWRITE) ? "yes" : "no");
    report("_wchmod writable", _wchmod(L"t21attr.txt", _S_IREAD | _S_IWRITE));
    printf("  writable %s\n", _waccess(L"t21attr.txt", 2) == 0 ? "yes" : "no");
    report("_wchmod missing", _wchmod(L"t21nofile.txt", _S_IWRITE));
    remove("t21attr.txt");
}

static int cmp_name(const void *a, const void *b) { return strcmp((const char *)a, (const char *)b); }

static void searches(void) {
    _mkdir("t21find");
    put_file("t21find\\b.txt", "bb");
    put_file("t21find\\a.txt", "a");
    put_file("t21find\\c.dat", "ccc");
    _mkdir("t21find\\sub.txt");
    struct _finddata64i32_t fd;
    intptr_t h = _findfirst64i32("t21find\\*.txt", &fd);
    printf("_findfirst64i32 handle %s\n", h != -1 ? "valid" : "invalid");
    char names[8][64];
    int n = 0;
    if (h != -1) {
        do {
            if (n < 8)
                snprintf(names[n++], 64, "%s size %lu dir %s", fd.name, fd.attrib & _A_SUBDIR ? 0ul : (unsigned long)fd.size,
                         fd.attrib & _A_SUBDIR ? "yes" : "no");
        } while (_findnext64i32(h, &fd) == 0);
        printf("_findnext64i32 end errno %d\n", errno);
        errno = 0;
        qsort(names, n, 64, cmp_name);
        for (int i = 0; i < n; i++) printf("  found %s\n", names[i]);
        report("_findclose", _findclose(h));
    }
    h = _findfirst64i32("t21find\\*.none", &fd);
    printf("_findfirst64i32 no match: %s errno %d\n", h == -1 ? "-1" : "handle", errno);
    errno = 0;
    h = _findfirst64i32(NULL, &fd);
    printf("_findfirst64i32 NULL: %s\n", h == -1 ? "-1" : "handle");
    handled = 0;
    errno = 0;
    remove("t21find\\a.txt");
    remove("t21find\\b.txt");
    remove("t21find\\c.dat");
    _wrmdir(L"t21find\\sub.txt");
    _wrmdir(L"t21find");
}

static void descriptors(void) {
    int fd = _open("t21dup.txt", _O_WRONLY | _O_CREAT | _O_TRUNC | _O_BINARY, _S_IREAD | _S_IWRITE);
    _write(fd, "ab", 2);
    int d = _dup(fd);
    printf("_dup new descriptor %s\n", d >= 0 && d != fd ? "yes" : "no");
    _write(d, "cd", 2);
    int other = _open("t21other.txt", _O_WRONLY | _O_CREAT | _O_TRUNC | _O_BINARY, _S_IREAD | _S_IWRITE);
    report("_dup2 over an open descriptor", _dup2(fd, other));
    _write(other, "ef", 2);
    report("_dup2 to a closed descriptor", _dup2(fd, 60));
    _write(60, "gh", 2);
    report("_dup2 same descriptor", _dup2(fd, fd));
    _close(60);
    _close(other);
    _close(d);
    _close(fd);
    read_back("  t21dup.txt", "t21dup.txt");
    read_back("  t21other.txt", "t21other.txt");
    result("_dup bad descriptor", _dup(-1));
    result("_dup2 bad target", _dup2(0, -1));
    remove("t21dup.txt");
    remove("t21other.txt");

    put_file("t21lock.txt", "0123456789");
    int a = _open("t21lock.txt", _O_RDWR | _O_BINARY);
    int b = _open("t21lock.txt", _O_RDWR | _O_BINARY);
    report("_locking LK_NBLCK", _locking(a, _LK_NBLCK, 4));
    result("_locking LK_NBLCK conflict", _locking(b, _LK_NBLCK, 4));
    _lseek(b, 4, SEEK_SET);
    report("_locking LK_NBRLCK after the region", _locking(b, _LK_NBRLCK, 2));
    report("_locking LK_UNLCK", _locking(b, _LK_UNLCK, 2));
    report("_locking LK_UNLCK first", _locking(a, _LK_UNLCK, 4));
    _lseek(b, 0, SEEK_SET);
    report("_locking LK_LOCK after unlock", _locking(b, _LK_LOCK, 4));
    report("_locking LK_UNLCK second", _locking(b, _LK_UNLCK, 4));
    result("_locking LK_UNLCK not locked", _locking(b, _LK_UNLCK, 4));
    result("_locking bad mode", _locking(a, 9, 4));
    _close(a);
    _close(b);
    remove("t21lock.txt");
}

static void streams(void) {
    FILE *f = _fsopen("t21share.txt", "w", _SH_DENYWR);
    printf("_fsopen deny-write: %s\n", f ? "opened" : "NULL");
    FILE *w = fopen("t21share.txt", "a");
    printf("  second writer: %s errno %d\n", w ? "opened" : "NULL", w ? 0 : errno);
    if (w) fclose(w);
    errno = 0;
    FILE *r = fopen("t21share.txt", "r");
    printf("  reader: %s\n", r ? "opened" : "NULL");
    if (r) fclose(r);
    if (f) fclose(f);
    f = _fsopen("t21share.txt", "w", _SH_DENYNO);
    w = fopen("t21share.txt", "a");
    printf("_fsopen deny-none, second writer: %s\n", w ? "opened" : "NULL");
    if (w) fclose(w);
    if (f) fclose(f);
    f = _fsopen("t21share.txt", "w", 0x99);
    printf("_fsopen bad share flag: %s\n", f ? "opened" : "NULL");
    handled = 0;
    errno = 0;
    remove("t21share.txt");

    FILE *one = fopen("t21first.txt", "w");
    fputs("one", one);
    FILE *got = NULL;
    report("freopen_s", freopen_s(&got, "t21second.txt", "w", one));
    printf("  same FILE %s\n", got == one ? "yes" : "no");
    fputs("two", got);
    fclose(got);
    read_back("  t21first.txt", "t21first.txt");
    read_back("  t21second.txt", "t21second.txt");
    got = (FILE *)1;
    FILE *three = fopen("t21first.txt", "r");
    report("freopen_s missing file", freopen_s(&got, "t21none\\x.txt", "r", three));
    printf("  result NULL %s\n", got == NULL ? "yes" : "no");
    report("freopen_s NULL mode", freopen_s(&got, "t21first.txt", NULL, stdout));
    remove("t21first.txt");
    remove("t21second.txt");
}

int main(void) {
    _set_invalid_parameter_handler(handler);
    directories();
    searches();
    descriptors();
    streams();
    return 0;
}
