// level: crt
//
// M11 (D1328): what Learn says of msvcrt's _popen and _pclose for bad arguments
// and a stream that is not _popen's, and what Windows showed for ucrtbase's
// (D674, D675, D679) when there is no interpreter; that msvcrt.dll does the
// same is inferred. The program checks itself
// (tests/conformance/m11_b_p19a_popen_learn); it is its own interpreter.
#define MORE \
    X(F *, _popen, (S, S)) \
    X(F *, _wpopen, (W, W)) \
    X(int, _pclose, (F *)) \
    X(int, _putenv, (S)) \
    X(int, fgetc, (F *)) \
    X(int, _fcloseall, (void)) \
    X(unsigned long *, __doserrno, (void))
#include "m11_b_p19a.h"

static int checks, failures;
#define IS(got, want, rule) { \
        long long got_ = (got), want_ = (want); \
        checks++; \
        if (got_ != want_) failures++, printf("WRONG: %s: %lld, not %lld\n", rule, got_, want_); \
    }
#define SAME(got, want, rule) { \
        const char *got_ = (got); \
        checks++; \
        if (strcmp(got_, want)) failures++, printf("WRONG: %s: %s, not %s\n", rule, got_, want); \
    }
// A call that fails with a value and an errno.
#define FAILS(call, value, error, rule) { \
        IS(ERR(call), value, rule); \
        SAME(errname(), error, rule); \
    }

static void arguments(void) {
    // "Returns a stream ..., or NULL on an error": EINVAL for NULL (Learn).
    FAILS(p__popen(NULL, "r") == NULL, 1, "EINVAL", "_popen, no command");
    FAILS(p__popen("x", NULL) == NULL, 1, "EINVAL", "_popen, no mode");
    FAILS(p__wpopen(L"x", L"a") == NULL, 1, "EINVAL", "_wpopen, a mode that is none");
    FAILS(p__popen("x", "") == NULL, 1, "EINVAL", "_popen, an empty mode");
    // "_pclose": -1 "if an error occurs".
    FAILS(p__pclose(NULL), -1, "EINVAL", "_pclose, no stream");
    TEXT_FILE("a", "ab");
    F *f = p_fopen("a", "r");
    FAILS(p__pclose(f), -1, "EBADF", "_pclose of a file");
    IS(p_fgetc(f), 'a', "the file is still open");
    p_fclose(f);
    DeleteFileA("a");
}

// Without _pclose nobody waits for the children, so they do not start in the
// directory that is removed.
static void closing(void) {
    SetCurrentDirectoryW(before);
    F *f = p__popen("x", "r");
    IS(p_fgetc(f), 'x', "_popen");
    IS(p_fclose(f), 0, "fclose of a pipe");
    f = p__popen("x", "r");
    IS(p__fcloseall(), 1, "_fcloseall closes a pipe");
    SetCurrentDirectoryW(here);
}

// No interpreter: NULL, errno as it was, and _doserrno ERROR_INVALID_NAME (run
// 52106714478; ucrtbase has EBADF and 0).
static void none(void) {
    p__putenv("ComSpec=C:\\none\\none.exe");
    *p___doserrno() = 5;
    FAILS(p__popen("x", "r") == NULL, 1, "0", "_popen, no interpreter");
    IS(*p___doserrno(), ERROR_INVALID_NAME, "_popen, no interpreter: _doserrno");
    IS(p__fcloseall(), 0, "_popen, no interpreter: no stream left");
}

int main(int argc, char **argv) {
    if (argc > 1) {
        DWORD n;
        WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), argv[2], (DWORD)strlen(argv[2]), &n, NULL);
        return 0;
    }
    if (!begin(L"popen_learn")) return end(1);
    char self[MAX_PATH + 8] = "ComSpec=";
    GetModuleFileNameA(NULL, self + 8, MAX_PATH);
    p__putenv(self);
    arguments();
    closing();
    none();
    printf("%d checks, %d failures\n", checks, failures);
    return end(failures != 0);
}
