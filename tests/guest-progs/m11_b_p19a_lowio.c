// level: crt
//
// M11 (D1328): msvcrt's low-level files against Wine's
// (tests/conformance/m11_b_p19a_lowio): opening by wide name and with a share
// flag, permissions, positions and lengths as a long, the end of the file,
// changing the size, locks between two descriptors, and pipes.
//
// Not here, but in m11_b_p19a_files_learn: the errors of _chsize,
// _commit and _locking, a file too long for a long, a lock that is waited for
// and bad arguments.
#define MORE \
    X(int, _wopen, (W, int, ...)) \
    X(int, _wcreat, (W, int)) \
    X(int, _sopen, (S, int, int, ...)) \
    X(int, _wsopen, (W, int, int, ...)) \
    X(errno_t, _wsopen_s, (int *, W, int, int, int)) \
    X(int, _read, (int, void *, unsigned)) \
    X(int, _write, (int, const void *, unsigned)) \
    X(int, _close, (int)) \
    X(int, _commit, (int)) \
    X(long, _lseek, (int, long, int)) \
    X(long, _tell, (int)) \
    X(long, _filelength, (int)) \
    X(int, _eof, (int)) \
    X(int, _chsize, (int, long)) \
    X(int, _locking, (int, int, long)) \
    X(int, _pipe, (int *, unsigned, int)) \
    X(intptr_t, _get_osfhandle, (int))
#include "m11_b_p19a.h"
#include <sys/locking.h>

static char b[80];

// 1 for an inheritable handle.
static int inherits(int fd) {
    DWORD flags = 99;
    GetHandleInformation((HANDLE)p__get_osfhandle(fd), &flags);
    return flags & HANDLE_FLAG_INHERIT;
}

static void opening(void) {
    int f = p__wopen(L"one", _O_CREAT | _O_WRONLY | _O_TEXT, _S_IREAD | _S_IWRITE);
    int n = p__write(f, "a\nb\n", 4);
    printf("_wopen: %d, _write %d, _commit %d", f >= 3, n, p__commit(f));
    printf(", _close %d, %s\n", p__close(f), file("one"));
    f = ERR(p__wopen(L"one", _O_CREAT | _O_EXCL | _O_RDWR, _S_IWRITE));
    printf("_O_EXCL: %d %s\n", f, errname());
    f = ERR(p__wopen(L"none", _O_RDONLY));
    printf("nothing there: %d %s\n", f, errname());
    f = p__wopen(L"one", _O_RDONLY | _O_TEXT);
    n = p__read(f, b, 40);
    printf("_wopen to read: %d %s", n, bytes(b, n));
    printf(", _write %d %s\n", ERR(p__write(f, "x", 1)), errname());
    p__close(f);
    f = p__wcreat(L"two", _S_IREAD);
    printf("_wcreat: %d %d", p__write(f, "ro", 2), p__close(f));
    DWORD a = GetFileAttributesA("two");
    printf(", read-only %d", (a & FILE_ATTRIBUTE_READONLY) != 0);
    f = ERR(p__wopen(L"two", _O_RDWR));
    printf(", to write %d %s\n", f, errname());
    SetFileAttributesA("two", FILE_ATTRIBUTE_NORMAL);
    f = p__sopen("one", _O_RDWR | _O_BINARY, _SH_DENYNO);
    int g = p__wsopen(L"one", _O_RDONLY, _SH_DENYNO);
    printf("_SH_DENYNO: %d %d inherited %d", f >= 0, g >= 0, inherits(f));
    p__close(f), p__close(g);
    f = p__sopen("one", _O_RDWR | _O_NOINHERIT, _SH_DENYRW);
    g = ERR(p__wsopen(L"one", _O_RDONLY, _SH_DENYNO));
    printf(", _SH_DENYRW: %d %d %s inherited %d\n", f >= 0, g, errname(), inherits(f));
    p__close(f);
    int e = p__wsopen_s(&f, L"one", _O_RDONLY, _SH_DENYWR, 0);
    g = ERR(p__sopen("one", _O_WRONLY, _SH_DENYNO));
    printf("_wsopen_s: %d %d, to write %d %s\n", e, f >= 0, g, errname());
    p__close(f);
    e = p__wsopen_s(&f, L"none", _O_RDONLY, _SH_DENYNO, 0);
    printf("_wsopen_s of nothing: %d %d\n", e, f);
    f = p__wopen(L"two", _O_CREAT | _O_RDWR | _O_TEMPORARY, _S_IREAD | _S_IWRITE);
    p__close(f);
    printf("_O_TEMPORARY: gone %d\n", GetFileAttributesA("two") == INVALID_FILE_ATTRIBUTES);
    DeleteFileA("one");
}

static void positions(void) {
    int f = p__wopen(L"data", _O_CREAT | _O_RDWR | _O_BINARY, _S_IREAD | _S_IWRITE);
    p__write(f, "0123456789", 10);
    long r[4] = {p__tell(f), p__lseek(f, -3, SEEK_END), p__lseek(f, -2, SEEK_CUR), p__lseek(f, 4, SEEK_SET)};
    printf("_lseek: %ld %ld %ld %ld", r[0], r[1], r[2], r[3]);
    printf(", _tell %ld, _filelength %ld, _eof %d", p__tell(f), p__filelength(f), p__eof(f));
    r[0] = p__lseek(f, 0, SEEK_END);
    printf(", at %ld _eof %d", r[0], p__eof(f));
    r[0] = ERR(p__lseek(f, -1, SEEK_SET));
    printf(", before the start %ld %s", r[0], errname());
    printf(", then at %ld\n", p__tell(f));
    p__lseek(f, 2, SEEK_SET);
    int c = p__chsize(f, 5);
    printf("_chsize 5: %d, %ld at %ld", c, p__filelength(f), p__tell(f));
    c = p__chsize(f, 8);
    printf(", 8: %d, %ld at %ld", c, p__filelength(f), p__tell(f));
    p__close(f);
    printf(", %s\n", file("data"));
    f = p__wopen(L"data", _O_RDONLY);
    c = ERR(p__chsize(f, 1));
    printf("_chsize, only read: %d, %ld\n", c, p__filelength(f));
    p__close(f);
    DeleteFileA("data");
}

static void locks(void) {
    TEXT_FILE("lock", "0123456789");
    int f = p__wopen(L"lock", _O_RDWR | _O_BINARY), g = p__wopen(L"lock", _O_RDWR | _O_BINARY);
    p__lseek(f, 2, SEEK_SET), p__lseek(g, 5, SEEK_SET);
    int r = p__locking(f, _LK_NBLCK, 4);
    printf("_locking: %d at %ld", r, p__tell(f));
    r = p__locking(g, _LK_NBLCK, 1);
    printf(", taken %d", r);
    p__lseek(g, 6, SEEK_SET);
    r = p__locking(g, _LK_LOCK, 100);
    printf(", past it %d", r);
    r = p__locking(g, _LK_UNLCK, 100);
    printf(" %d", r);
    r = p__locking(f, _LK_UNLCK, 4);
    printf(", unlocked %d", r);
    p__lseek(g, 5, SEEK_SET);
    r = p__locking(g, _LK_NBRLCK, 1);
    printf(", free %d", r);
    r = p__locking(g, _LK_UNLCK, 1);
    printf(" %d", r);
    r = p__locking(g, _LK_UNLCK, 1);
    printf(", not locked %d\n", r);
    p__close(f), p__close(g);
    DeleteFileA("lock");
}

static void pipes(void) {
    int p[2] = {-1, -1};
    int r = p__pipe(p, 512, _O_BINARY);
    printf("_pipe: %d %d %d inherited %d %d", r, p[0] >= 3, p[1] >= 3, inherits(p[0]), inherits(p[1]));
    r = p__write(p[1], "a\r\nb", 4);
    int n = p__read(p[0], b, 40);
    printf(", %d %d %s", r, n, bytes(b, n));
    p__close(p[1]);
    n = p__read(p[0], b, 40);
    printf(", then %d\n", n);
    p__close(p[0]);
    r = p__pipe(p, 512, _O_TEXT | _O_NOINHERIT);
    printf("_pipe, text: %d inherited %d %d", r, inherits(p[0]), inherits(p[1]));
    r = p__write(p[1], "a\nb", 3);
    char raw[8];
    DWORD got = 0;
    PeekNamedPipe((HANDLE)p__get_osfhandle(p[0]), raw, 8, &got, NULL, NULL);
    printf(", %d %s", r, bytes(raw, (int)got));
    n = p__read(p[0], b, 40);
    printf(", %d %s\n", n, bytes(b, n));
    p__close(p[0]), p__close(p[1]);
}

int main(void) {
    if (!begin(L"lowio")) return end(1);
    opening();
    positions();
    locks();
    pipes();
    return end(0);
}
