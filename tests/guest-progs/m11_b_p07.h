// M11 (D1304): what the m11_b_p07_* programs share: checks that print one
// line each, functions by name, and a directory of the program's own under the
// temporary one, which goes also when the program fails, crashes or hangs.
#ifndef M11_B_P07_H
#define M11_B_P07_H
#define _CRT_SECURE_NO_WARNINGS
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wunused-variable"

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}
// A value that must be `want`; the one found is told when it is not.
static void same(const char *what, unsigned long long got, unsigned long long want) {
    if (got != want) printf("%llu (0x%llx), not %llu: ", got, got, want);
    check(what, got == want);
}
#define SAME(call, want) same(#call, (unsigned long long)(call), (unsigned long long)(want))
// The last error of a call that must fail: `failed` is its failure value.
#define ERR(text, call, failed, want)                                                                                        \
    do {                                                                                                               \
        SetLastError(0xDEAD);                                                                                          \
        int bad_ = (call) == (failed);                                                                                 \
        DWORD e_ = GetLastError();                                                                                     \
        if (!bad_) printf("it succeeded: ");                                                                           \
        else if (e_ != (want)) printf("error %lu, not %lu: ", e_, (DWORD)(want));                                      \
        check(text, bad_ && e_ == (want));                                                               \
    } while (0)
#define FAILS(call, want) ERR(#call " -> " #want, call, 0, want)
#define BAD(call, want) ERR(#call " -> " #want, call, INVALID_HANDLE_VALUE, want)
// A call that must succeed; its error is told when it does not.
#define DOES(call)                                                                                                     \
    do {                                                                                                               \
        SetLastError(0xDEAD);                                                                                          \
        int ok_ = (call) != 0;                                                                                         \
        if (!ok_) printf("error %lu: ", GetLastError());                                                               \
        check(#call, ok_);                                                                                             \
    } while (0)
// A rule Microsoft does not document: what this system answers.
static void observe(const char *what, unsigned long long value) { printf("observe %s: %llu\n", what, value); }

// kernel32's function `name`, of the type `type`.
#define PROC(type, name)                                                                                               \
    __typeof__(type) p_##name = (__typeof__(type))(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), #name)

static wchar_t before[MAX_PATH], here[MAX_PATH + 32];
static int made; // whether this process created `here`
static void (*undo)(void); // what else must be put back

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
static void give_up(const char *why) {
    printf("%s\n", why);
    if (undo) undo();
    if (made) {
        SetCurrentDirectoryW(before);
        wipe(here);
    }
    fflush(stdout);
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
static void guard(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    SetUnhandledExceptionFilter(crashed);
    CloseHandle(CreateThread(NULL, 0, watch, NULL, 0, NULL));
}
// Go to a new, empty directory named after `topic`.
static void enter(const wchar_t *topic) {
    guard();
    GetCurrentDirectoryW(MAX_PATH, before);
    GetTempPathW(MAX_PATH, here);
    swprintf(here + wcslen(here), 32, L"p07_%ls_%lu", topic, GetCurrentProcessId());
    made = CreateDirectoryW(here, NULL);
    if (!made || !SetCurrentDirectoryW(here)) check("a directory for the test", 0);
}
// Put everything back; the exit code.
static int leave(void) {
    if (undo) undo();
    if (made) {
        SetCurrentDirectoryW(before);
        wipe(here);
        check("the directory is gone", GetFileAttributesW(here) == INVALID_FILE_ATTRIBUTES);
    }
    return fails != 0;
}

static void spill(const wchar_t *name, const void *from, DWORD n) {
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD put = 0;
    if (h == INVALID_HANDLE_VALUE || !WriteFile(h, from, n, &put, NULL) || put != n) check("a file for the test", 0);
    CloseHandle(h);
}
// The bytes of the file `name`, at most n; how many, or -1.
static int slurp(const wchar_t *name, void *to, DWORD n) {
    HANDLE h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    DWORD got = 0;
    if (h == INVALID_HANDLE_VALUE) return -1;
    ReadFile(h, to, n, &got, NULL);
    CloseHandle(h);
    return (int)got;
}
#endif
