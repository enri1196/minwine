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
// "_locking" (a locking violation is EACCES; an invalid argument EINVAL, but a
// mode there is none of locks like _LK_NBLCK: native run C11).
// D204 / run-42213276670-crt-unverified corrects _mkdir(NULL), freopen_s;
// confirms _dup, _wgetcwd, _wchmod, large stat, and _fsopen unknown mode.
// Labelled choices, not Windows observations: a negative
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
#include <windows.h>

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
    check("run 42213276670: _mkdir(NULL): ENOENT, error 3, no handler", r == -1 && handled == 0 && errno == ENOENT && GetLastError()==3);
    r=_mkdir(".");
    check("run 42213276670: _mkdir existing EEXIST",r==-1 && errno==EEXIST && handled==0);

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
    check("_locking bad mode: tries to lock, EACCES", r == -1 && handled == 0 && errno == EACCES);
    r = _locking(a, _LK_NBLCK, -1);
    check("choice: _locking negative count: handler, EINVAL", r == -1 && handled == 1 && errno == EINVAL);
    _locking(a, _LK_UNLCK, 4);
    _close(a);
    _close(b);
    remove("t21w_lock.txt");

    f = _fsopen("t21w_share.txt", "w", 0x99);
    check("choice: _fsopen unknown share flag: NULL, handler, EINVAL", f == NULL && handled == 1 && errno == EINVAL);
    f=_fsopen("t21w_observed.bin","wb",_SH_DENYNO);
    if(f)fclose(f);
    check("native fixture created",f!=NULL);
    f=_fsopen("t21w_observed.bin","rb?",_SH_DENYNO);
    check("run 42213276670: unknown flag string",f==NULL && errno==EINVAL && handled==1);
    f=_fsopen("t21w_observed.bin","r+b",_SH_DENYNO);
    FILE *reopened=(FILE *)(uintptr_t)0x1234;
    r=f?freopen_s(&reopened,NULL,"rb",f):-1;
    check("run 42213276670: freopen_s NULL path EBADF",r==EBADF && errno==EBADF && reopened==NULL && handled==0);
    // Probe leaves the original alone after this failure; lifetime stays open.
    const int modes[]={_S_IWRITE,0444,-1};
    for(unsigned i=0;i<3;i++) {
        SetFileAttributesW(L"t21w_observed.bin",FILE_ATTRIBUTE_READONLY);
        r=_wchmod(L"t21w_observed.bin",modes[i]);
        DWORD attrs=GetFileAttributesW(L"t21w_observed.bin");
        check("run 42213276670: wchmod independent attribute",r==0 && attrs!=INVALID_FILE_ATTRIBUTES &&
              !!(attrs&FILE_ATTRIBUTE_READONLY)==(i==1));
    }
    // Independent sparse file handle establishes the actual 3 GiB size.
    HANDLE large=CreateFileW(L"t21w_large.bin",GENERIC_READ|GENERIC_WRITE,FILE_SHARE_READ|FILE_SHARE_WRITE,NULL,CREATE_ALWAYS,FILE_ATTRIBUTE_NORMAL,NULL);
    LARGE_INTEGER size;size.QuadPart=3221225472LL;
    int setup=large!=INVALID_HANDLE_VALUE && SetFilePointerEx(large,size,NULL,FILE_BEGIN) && SetEndOfFile(large);
    LARGE_INTEGER actual;actual.QuadPart=0;
    setup=setup && GetFileSizeEx(large,&actual) && actual.QuadPart==size.QuadPart;
    if(large!=INVALID_HANDLE_VALUE)CloseHandle(large);
    check("3 GiB independent file size",setup);
    struct _stat64i32 st={0};
    r=_wstat64i32(L"t21w_large.bin",&st);
    check("run 42213276670: wstat64i32 overflow zero size",setup && r==-1 && errno==132 && st.st_size==0 && handled==0);
    DeleteFileW(L"t21w_large.bin");
    return failed;
}
