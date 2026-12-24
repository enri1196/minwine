// level: kernel32-only
// link: msvcrt_state
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 07 (D118, D119): what the pinned Wine (11.20) does not do as Windows
// does, checked by the program itself (D49).
// - __dllonexit on a table from msvcrt's malloc: each registration returns
//   the function and appends it at *end, growing the block (which may move
//   *begin) as needed, starting from the empty table (begin == end) a DLL's
//   startup code makes. Where msvcrt's blocks live is not checked (D115).
// - realloc's failure sets errno to ENOMEM ("realloc", Microsoft Learn:
//   "realloc sets errno to ENOMEM if the memory allocation fails"), and
//   leaves the block; the pinned Wine's msvcrt leaves errno alone.
// - tmpfile makes its file in the root directory of the current drive
//   ("tmpfile", Microsoft Learn), keeps it while the stream is open and
//   deletes it when the stream is closed; the pinned Wine's msvcrt makes it
//   in the temporary directory. The path is checked here, never printed.
// It prints "FAIL <check>" for each check that does not hold and exits with
// the number of failures.

#include "k32.h"

typedef int(__cdecl *onexit_t)(void);
__declspec(dllimport) onexit_t __cdecl __dllonexit(onexit_t, onexit_t **, onexit_t **);
__declspec(dllimport) int *__cdecl _errno(void);
// malloc, realloc and free come from <windows.h>'s <stdlib.h>.

typedef struct {
    char *_ptr;
    int _cnt;
    char *_base;
    int _flag, _file, _charbuf, _bufsiz;
    char *_tmpfname;
} MFILE;
__declspec(dllimport) MFILE *__cdecl tmpfile(void);
__declspec(dllimport) int __cdecl fclose(MFILE *);
__declspec(dllimport) int __cdecl fputs(const char *, MFILE *);
__declspec(dllimport) int __cdecl _fileno(MFILE *);
__declspec(dllimport) intptr_t __cdecl _get_osfhandle(int);

#define ENOMEM 12

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static int __cdecl f0(void) { return 0; }
static int __cdecl f1(void) { return 1; }
static int __cdecl f2(void) { return 2; }
static onexit_t const funcs[3] = {f0, f1, f2};

#define COUNT 100

static void dllonexit(void) {
    onexit_t *table = malloc(4 * sizeof(onexit_t));
    expect("table allocated", table != 0);
    table[0] = 0;
    onexit_t *begin = table, *end = table;
    expect("first registration returns the function", __dllonexit(f1, &begin, &end) == f1);
    expect("first registration appends one entry", end - begin == 1 && begin[0] == f1);
    int all = 1;
    for (int i = 1; i < COUNT; i++)
        all &= __dllonexit(funcs[i % 3], &begin, &end) == funcs[i % 3];
    expect("each registration returns its function", all);
    expect("one entry per registration", end - begin == COUNT);
    int order = begin[0] == f1;
    for (int i = 1; i < COUNT; i++)
        order &= begin[i] == funcs[i % 3];
    expect("entries in registration order", order);

    onexit_t *b = begin, *e = begin - 1;
    expect("end before begin returns NULL", __dllonexit(f2, &b, &e) == 0);
    expect("end before begin leaves the table", b == begin && e == begin - 1);
    free(begin);
}

static void realloc_failure(void) {
    char *p = malloc(16);
    expect("block allocated", p != 0);
    p[0] = 'x';
    *_errno() = 0;
    expect("realloc to a huge size fails", realloc(p, ((size_t)-1 / 2 - 0xFFFF)) == 0);
    expect("realloc failure sets ENOMEM", *_errno() == ENOMEM);
    expect("realloc failure leaves the block", p[0] == 'x');
    free(p);
}

static void tmpfile_location(void) {
    char cwd[MAX_PATH], path[MAX_PATH + 8];
    DWORD n = GetCurrentDirectoryA(sizeof cwd, cwd);
    expect("the current directory has a drive letter", n > 2 && n < sizeof cwd && cwd[1] == ':');
    MFILE *f = tmpfile();
    expect("tmpfile returns a stream", f != 0);
    if (!f)
        return;
    expect("tmpfile is writable", fputs("x", f) >= 0);
    HANDLE h = (HANDLE)_get_osfhandle(_fileno(f));
    DWORD m = GetFinalPathNameByHandleA(h, path, sizeof path, 0);
    expect("tmpfile's path is known", m > 0 && m < sizeof path);
    // \\?\X:\name: the current directory's drive, then one component.
    const char *p = path;
    if (p[0] == '\\' && p[1] == '\\' && p[2] == '?' && p[3] == '\\')
        p += 4;
    int in_root = (p[0] | 32) == (cwd[0] | 32) && p[1] == ':' && p[2] == '\\' && p[3] != 0;
    for (const char *q = p + 3; *q; q++)
        in_root &= *q != '\\';
    expect("tmpfile is in the root directory of the current drive", in_root);
    expect("tmpfile exists while its stream is open", GetFileAttributesA(p) != INVALID_FILE_ATTRIBUTES);
    expect("tmpfile's fclose returns 0", fclose(f) == 0);
    expect("tmpfile is deleted when its stream is closed",
           GetFileAttributesA(p) == INVALID_FILE_ATTRIBUTES && GetLastError() == ERROR_FILE_NOT_FOUND);
}

void entry(void) {
    dllonexit();
    realloc_failure();
    tmpfile_location();
    out(failures ? "failures\n" : "all checks passed\n");
    ExitProcess(failures);
}
