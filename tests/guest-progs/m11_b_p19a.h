// M11 (D1328): what the m11_b_p19a_* programs share: the functions of
// msvcrt.dll by name (m11_b_p01.h), a directory of the program's own under the
// temporary one, and output that does not go through the standard streams of
// the msvcrt.dll under test, which the programs reopen.
#define _CRT_SECURE_NO_WARNINGS
#include <windows.h>
#include <stdarg.h>
#include <stdio.h>
#include <io.h>
#include <errno.h>
#include <wchar.h>
#include <fcntl.h>
#include <share.h>
#include <sys/stat.h>

typedef const char *S;
typedef const wchar_t *W;
typedef struct F F; // msvcrt's FILE

static FILE *report;
#define printf(...) fprintf(report, __VA_ARGS__)

#ifndef MODULE
#define MODULE L"msvcrt.dll"
#endif
#ifndef MORE
#define MORE
#endif
#define FUNCTIONS \
    X(int *, _errno, (void)) \
    X(F *, fopen, (S, S)) \
    X(F *, freopen, (S, S, F *)) \
    X(int, fclose, (F *)) \
    X(int, fflush, (F *)) \
    X(F *, __iob_func, (void)) \
    MORE
// Not every program needs every helper.
#pragma clang diagnostic ignored "-Wunused-function"
#include "m11_b_p01.h"

// The stream's place among the standard ones: FILE is 48 bytes on x64, 32 on
// x86 (stdio.h).
#define STD(n) ((F *)((char *)p___iob_func() + (n) * (sizeof(void *) == 8 ? 48 : 32)))

#define ERR(e) (*p__errno() = 0, (e))
static const char *errname(void) {
    static char other[16];
    switch (*p__errno()) {
    case 0: return "0";
    case ENOENT: return "ENOENT";
    case EBADF: return "EBADF";
    case ENOMEM: return "ENOMEM";
    case EACCES: return "EACCES";
    case EEXIST: return "EEXIST";
    case ENOTDIR: return "ENOTDIR";
    case EINVAL: return "EINVAL";
    case EMFILE: return "EMFILE";
    case ENOSPC: return "ENOSPC";
    case ERANGE: return "ERANGE";
    case EDEADLK: return "EDEADLK";
    case ENOTEMPTY: return "ENOTEMPTY";
    case EILSEQ: return "EILSEQ";
    case EOVERFLOW: return "EOVERFLOW";
    }
    sprintf(other, "%d", *p__errno());
    return other;
}

static wchar_t before[MAX_PATH], here[MAX_PATH + 32];
static int made; // whether this process created `here`

// Remove the directory `dir` with what is in it; links are not followed.
static void wipe(const wchar_t *dir) {
    wchar_t at[2 * MAX_PATH];
    WIN32_FIND_DATAW d;
    swprintf(at, 2 * MAX_PATH, L"%ls\\*", dir);
    HANDLE h = FindFirstFileW(at, &d);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            if (!wcscmp(d.cFileName, L".") || !wcscmp(d.cFileName, L"..")) continue;
            swprintf(at, 2 * MAX_PATH, L"%ls\\%ls", dir, d.cFileName);
            SetFileAttributesW(at, FILE_ATTRIBUTE_NORMAL);
            if (!(d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) DeleteFileW(at);
            else if (d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) RemoveDirectoryW(at);
            else wipe(at);
        } while (FindNextFileW(h, &d));
        FindClose(h);
    }
    RemoveDirectoryW(dir);
}

// Leave no directory behind when the program does not get to `end`.
static void give_up(const char *why) {
    printf("%s\n", why);
    SetCurrentDirectoryW(before);
    if (made) wipe(here);
}
static LONG CALLBACK crashed(EXCEPTION_POINTERS *e) {
    (void)e;
    give_up("crashed");
    return EXCEPTION_CONTINUE_SEARCH;
}
// Before the 60 seconds after which `cargo xtask conformance` kills a case.
static DWORD CALLBACK watch(void *unused) {
    (void)unused;
    Sleep(50000);
    give_up("still running after 50 seconds");
    ExitProcess(97);
}

// Load the functions and go to a new, empty directory named after `topic`.
static int begin(const wchar_t *topic) {
    // A handle of its own: msvcrt closes the standard one when it reopens
    // stdout.
    report = _fdopen(_dup(1), "w");
    setvbuf(report, NULL, _IONBF, 0); // whole even after a crash
    load();
    GetCurrentDirectoryW(MAX_PATH, before);
    GetTempPathW(MAX_PATH, here);
    swprintf(here + wcslen(here), 32, L"p19a_%ls_%lu", topic, GetCurrentProcessId());
    made = CreateDirectoryW(here, NULL);
    SetUnhandledExceptionFilter(crashed);
    CloseHandle(CreateThread(NULL, 0, watch, NULL, 0, NULL));
    if (!made || !SetCurrentDirectoryW(here)) {
        printf("no directory: %lu\n", GetLastError());
        missing++;
    }
    fflush(report);
    return missing == 0;
}

// Leave the directory and remove it; what is still in it is a mistake, and
// goes too.
static int end(int r) {
    SetCurrentDirectoryW(before);
    if (!RemoveDirectoryW(here)) printf("the directory is still there: %lu\n", GetLastError()), r = 1;
    if (made) wipe(here);
    fclose(report);
    return r;
}

// The bytes of the file `name`, at most n; how many.
static int slurp(const char *name, void *to, int n) {
    HANDLE h = CreateFileA(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    DWORD got = 0;
    if (h == INVALID_HANDLE_VALUE) return -1;
    ReadFile(h, to, n, &got, NULL);
    CloseHandle(h);
    return (int)got;
}

static void spill(const char *name, const void *from, int n) {
    HANDLE h = CreateFileA(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD put = 0;
    WriteFile(h, from, n, &put, NULL);
    CloseHandle(h);
}
#define TEXT_FILE(name, s) spill(name, s, sizeof(s) - 1)

static const char *file(const char *name) {
    static char b[400];
    int n = slurp(name, b, sizeof b);
    return n < 0 ? "(no file)" : bytes(b, n);
}
