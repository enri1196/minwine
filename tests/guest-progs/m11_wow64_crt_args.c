// arch: x86
// level: crt
//
// Argument lists of 32-bit programs, whose slots are 4 bytes wide (D1150):
//
//   format      FormatMessageW and FormatMessageA with several inserts, from
//               an array and from a va_list
//   printf      _snwprintf_s, _vsnprintf_s and printf_s with mixed widths,
//               _scprintf, sscanf_s with buffer sizes
//   spawn       _spawnl, _spawnlpe, _wspawnl and _execl build argv from their
//               variable arguments; the child reads the parent's descriptors
//               and returns its exit code
//
// It is a self-check: each line is `label yes|no`, and the exit code is the
// number of `no` lines.
#include <fcntl.h>
#include <io.h>
#include <process.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <wchar.h>
#include <windows.h>

static int failures;
static void check(const char *label, int ok) {
    printf("%s %s\n", label, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

static DWORD list_w(wchar_t *buf, DWORD n, const wchar_t *f, ...) {
    va_list va;
    va_start(va, f);
    DWORD r = FormatMessageW(FORMAT_MESSAGE_FROM_STRING, f, 0, 0, buf, n, &va);
    va_end(va);
    return r;
}
static DWORD list_a(char *buf, DWORD n, const char *f, ...) {
    va_list va;
    va_start(va, f);
    DWORD r = FormatMessageA(FORMAT_MESSAGE_FROM_STRING, f, 0, 0, buf, n, &va);
    va_end(va);
    return r;
}

static void format(void) {
    wchar_t w[80];
    char a[80];
    DWORD_PTR args[] = {(DWORD_PTR)L"one", 22, (DWORD_PTR) "three"};
    DWORD n = FormatMessageW(FORMAT_MESSAGE_FROM_STRING | FORMAT_MESSAGE_ARGUMENT_ARRAY, L"%3!S! %2!04d! %1 %2!x!", 0,
                             0, w, 80, (va_list *)args);
    check("FormatMessageW, an array", n == 17 && !wcscmp(w, L"three 0022 one 16"));
    n = list_w(w, 80, L"%1 %2!u! %3", L"a", 7u, L"c");
    check("FormatMessageW, a va_list", n == 5 && !wcscmp(w, L"a 7 c"));
    n = list_a(a, 80, "%2 %1 %2", "x", "yy");
    check("FormatMessageA, a va_list", n == 7 && !strcmp(a, "yy x yy"));
}

static int vs(char *b, size_t n, size_t count, const char *f, ...) {
    va_list va;
    va_start(va, f);
    int r = _vsnprintf_s(b, n, count, f, va);
    va_end(va);
    return r;
}

static void print(void) {
    wchar_t w[64];
    char a[64];
    int r = _snwprintf_s(w, 64, _TRUNCATE, L"%d %I64d %s %.2f %p", 1, 0x123456789ALL, L"w", 2.5, (void *)0x1234);
    check("_snwprintf_s", r == (int)wcslen(w) && !wcscmp(w, L"1 78187493530 w 2.50 00001234"));
    r = _snwprintf_s(w, 4, _TRUNCATE, L"%s", L"abcdef");
    check("_snwprintf_s truncates", r == -1 && !wcscmp(w, L"abc"));
    r = vs(a, 64, _TRUNCATE, "%lld|%hhd|%g|%zu|%c", -5000000000LL, 300, 0.5, (size_t)-1, 'z');
    check("_vsnprintf_s", r > 0 && !strcmp(a, "-5000000000|44|0.5|4294967295|z"));
    int i = 0;
    double d = 0;
    long long q = 0;
    r = sscanf_s("12 word 1.25 -5000000000 xy", "%d %s %lf %lld %c", &i, a, 64u, &d, &q, a + 32, 1u);
    check("sscanf_s", r == 5 && i == 12 && !strcmp(a, "word") && d == 1.25 && q == -5000000000LL && a[32] == 'x');
}

static void spawn(const char *self) {
    const char *file = "wow64_args.txt";
    int fd = _open(file, _O_CREAT | _O_TRUNC | _O_RDWR | _O_BINARY, _S_IREAD | _S_IWRITE);
    char num[16];
    sprintf(num, "%d", fd);
    _write(fd, "parent ", 7);
    check("_spawnl", _spawnl(_P_WAIT, self, "arg0", "child", num, "last", NULL) == 41);
    //DBG
    char got[64] = {0};
    _lseek(fd, 0, SEEK_SET);
    _read(fd, got, 63);
    check("the child wrote the descriptor", !strcmp(got, "parent child last "));
    const char *env[] = {"WOW64_ARGS=here", NULL};
    check("_spawnlpe", _spawnlpe(_P_WAIT, self, "arg0", "env", NULL, env) == 42);
    wchar_t wself[MAX_PATH];
    GetModuleFileNameW(0, wself, MAX_PATH);
    check("_wspawnl", _wspawnl(_P_WAIT, wself, L"arg0", L"count", L"a", L"b", L"c", NULL) == 5);
    check("_execl in a child", _spawnl(_P_WAIT, self, "arg0", "exec", self, NULL) != -1);
    _close(fd);
    _unlink(file);
}

int main(int argc, char **argv) {
    if (argc >= 4 && !strcmp(argv[1], "child")) {
        int fd = atoi(argv[2]);
        _write(fd, "child ", 6);
        _write(fd, argv[3], (unsigned)strlen(argv[3]));
        return _write(fd, " ", 1) == 1 ? 41 : 1;
    }
    if (argc == 2 && !strcmp(argv[1], "env"))
        return getenv("WOW64_ARGS") && !strcmp(getenv("WOW64_ARGS"), "here") ? 42 : 1;
    if (argc >= 2 && !strcmp(argv[1], "count"))
        return argc;
    if (argc == 3 && !strcmp(argv[1], "exec")) {
        _execl(argv[2], "arg0", "count", "x", NULL);
        return 1;
    }
    char self[MAX_PATH];
    GetModuleFileNameA(0, self, MAX_PATH);
    format();
    print();
    spawn(self);
    return failures;
}
