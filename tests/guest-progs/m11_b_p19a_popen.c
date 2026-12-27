// level: crt
//
// M11 (D1328): msvcrt's _popen, _wpopen and _pclose against Wine's
// (tests/conformance/m11_b_p19a_popen). The interpreter ComSpec names is this
// program itself, which gets "/c" and the command: reading its output in text
// and in binary mode, writing its input, its exit code, the standard handles
// it shares with this process, and two at a time.
//
// Not here, but in m11_b_p19a_popen_learn: bad arguments, a stream that is not
// _popen's and an interpreter that is not there.
#define MORE \
    X(F *, _popen, (S, S)) \
    X(F *, _wpopen, (W, W)) \
    X(int, _pclose, (F *)) \
    X(int, _putenv, (S)) \
    X(int, fputs, (S, F *)) \
    X(int, fgetc, (F *)) \
    X(char *, fgets, (char *, int, F *)) \
    X(int, feof, (F *))
#include "m11_b_p19a.h"

// What the interpreter does with a command; its output is binary.
static int interpret(int argc, char **argv) {
    const char *command = argc > 2 ? argv[2] : "";
    DWORD n;
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE);
    if (strcmp(argv[1], "/c")) return 90;
    if (!strcmp(command, "say")) {
        for (int i = 3; i < argc; i++) WriteFile(out, argv[i], (DWORD)strlen(argv[i]), &n, NULL), WriteFile(out, "\r\n", 2, &n, NULL);
        return 7;
    }
    if (!strcmp(command, "keep")) { // stdin to a file
        char b[64];
        HANDLE h = CreateFileA(argv[3], GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        DWORD put;
        while (ReadFile(in, b, sizeof b, &n, NULL) && n) WriteFile(h, b, n, &put, NULL);
        CloseHandle(h);
        WriteFile(out, "kept", 4, &n, NULL);
        return -5;
    }
    if (!strcmp(command, "exit")) return atoi(argv[3]);
    return 91;
}

static char b[80];

// Everything the stream has.
static const char *all(F *f) {
    int n = 0, c;
    while (n < 79 && (c = p_fgetc(f)) != EOF) b[n++] = (char)c;
    return bytes(b, n);
}

static void reading(void) {
    F *f = p__popen("say one \"two words\"", "r");
    const char *s = all(f);
    int end = p_feof(f) != 0;
    printf("_popen r: %s eof %d", s, end);
    printf(" _pclose %d\n", p__pclose(f));
    f = p__popen("say one", "rb");
    s = all(f);
    printf("_popen rb: %s", s);
    printf(" _pclose %d\n", p__pclose(f));
    f = p__wpopen(L"say wide", L"rt");
    s = all(f);
    printf("_wpopen rt: %s", s);
    printf(" _pclose %d\n", p__pclose(f));
    f = p__popen("exit 300", "r");
    printf("exit 300: %d\n", p__pclose(f));
}

static void writing(void) {
    // The other end's output is this process's stdout.
    p_freopen("out", "w", STD(1));
    F *f = p__popen("keep text", "w");
    int r = p_fputs("a\nb\n", f);
    int c = p__pclose(f);
    printf("_popen w: %d _pclose %d %s", r >= 0, c, file("text"));
    f = p__wpopen(L"keep text", L"wb");
    r = p_fputs("a\nb\n", f), c = p__pclose(f);
    printf(", _wpopen wb: %d %d %s\n", r >= 0, c, file("text"));
    p_freopen("NUL", "w", STD(1));
    printf("its output: %s\n", file("out"));
    // Two at a time: neither child has the other's pipe, so that each sees the
    // end of its input when its own is closed.
    F *one = p__popen("keep one", "w"), *two = p__popen("keep two", "w");
    p_fputs("1", one), p_fputs("2", two);
    c = p__pclose(one), r = p__pclose(two);
    printf("two at a time: %d %s, %d %s\n", c, file("one"), r, file("two"));
    DeleteFileA("one"), DeleteFileA("two"), DeleteFileA("text"), DeleteFileA("out");
}

int main(int argc, char **argv) {
    if (argc > 1) return interpret(argc, argv);
    if (!begin(L"popen")) return end(1);
    char self[MAX_PATH + 8] = "ComSpec=";
    GetModuleFileNameA(NULL, self + 8, MAX_PATH);
    p__putenv(self);
    p_freopen("NUL", "r", STD(0));
    reading();
    writing();
    return end(0);
}
