// level: crt
//
// M8b Task 21 phase 3 (D182, D49): argument checks of the D182 directory,
// search, descriptor and stream exports where the oracle Wine skips the
// invalid-parameter handler or errno. Self-checking; exits 1 on a failure.
//
// Microsoft Learn titles cited by D182 (not all re-fetched; see D182):
// "_dup, _dup2" (an invalid descriptor runs the handler, EBADF),
// "_getcwd, _wgetcwd" (maxlen <= 0 runs the handler, EINVAL),
// "_findfirst functions" (NULL arguments: handler, EINVAL),
// "_locking" (a locking violation is EACCES; an invalid argument EINVAL).
// Labelled choices, not Windows observations: _mkdir(NULL) and a negative
// _locking count are invalid parameters; an unknown _fsopen share flag is
// an invalid parameter.
#include <direct.h>
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <share.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/locking.h>
#include <sys/stat.h>

static int handled, failed;
static void __cdecl handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    failed |= !ok;
    handled = 0;
    errno = 0;
}

int main(void) {
    _set_invalid_parameter_handler(handler);
    int r = _dup(-1);
    check("_dup bad descriptor: handler, EBADF", r == -1 && handled == 1 && errno == EBADF);
    r = _dup2(0, -1);
    check("_dup2 bad target: handler, EBADF", r == -1 && handled == 1 && errno == EBADF);
    wchar_t buf[8];
    wchar_t *w = _wgetcwd(buf, 0);
    check("_wgetcwd maxlen 0: NULL, handler, EINVAL", w == NULL && handled == 1 && errno == EINVAL);
    struct _finddata64i32_t fd;
    intptr_t h = _findfirst64i32(NULL, &fd);
    check("_findfirst64i32 NULL: -1, handler, EINVAL", h == -1 && handled == 1 && errno == EINVAL);
    h = _findfirst64i32("*", NULL);
    check("_findfirst64i32 NULL data: -1, handler, EINVAL", h == -1 && handled == 1 && errno == EINVAL);
    r = _findnext64i32(-1, &fd);
    check("_findnext64i32 handle -1: handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    r = _mkdir(NULL);
    check("choice: _mkdir(NULL): handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);

    FILE *f = fopen("t21w_lock.txt", "wb");
    fputs("0123456789", f);
    fclose(f);
    int a = _open("t21w_lock.txt", _O_RDWR | _O_BINARY), b = _open("t21w_lock.txt", _O_RDWR | _O_BINARY);
    r = _locking(a, _LK_NBLCK, 4);
    int c = _locking(b, _LK_NBLCK, 4);
    check("_locking conflict: EACCES, no handler", r == 0 && c == -1 && errno == EACCES && handled == 0);
    r = _locking(b, _LK_UNLCK, 4);
    check("_locking unlock of an unlocked region: EACCES", r == -1 && errno == EACCES);
    r = _locking(a, 9, 4);
    check("_locking bad mode: handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    r = _locking(a, _LK_NBLCK, -1);
    check("choice: _locking negative count: handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    _locking(a, _LK_UNLCK, 4);
    _close(a);
    _close(b);
    remove("t21w_lock.txt");

    f = _fsopen("t21w_share.txt", "w", 0x99);
    check("choice: _fsopen unknown share flag: NULL, handler, EINVAL", f == NULL && handled == 1 && errno == EINVAL);
    return failed;
}
