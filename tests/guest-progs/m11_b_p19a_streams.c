// level: crt
//
// M11 (D1328): msvcrt's wide, secure and older stream functions against Wine's
// (tests/conformance/m11_b_p19a_streams): opening by narrow and wide name,
// reopening, characters, lines, integers, pushback, the marks, the count of
// open streams, temporary files, and the functions on stdin and stdout, which
// are files here.
//
// Not here, but in m11_b_p19a_files_learn: _ungetc_nolock, sharing, bad arguments, and what
// Wine does otherwise.
#define MORE \
    X(errno_t, fopen_s, (F **, S, S)) \
    X(F *, _wfopen, (W, W)) \
    X(errno_t, _wfopen_s, (F **, W, W)) \
    X(F *, _fsopen, (S, S, int)) \
    X(F *, _wfsopen, (W, W, int)) \
    X(errno_t, freopen_s, (F **, S, S, F *)) \
    X(F *, _wfreopen, (W, W, F *)) \
    X(errno_t, _wfreopen_s, (F **, W, W, F *)) \
    X(F *, _wfdopen, (int, W)) \
    X(int, _wopen, (W, int, ...)) \
    X(int, _fileno, (F *)) \
    X(size_t, fread, (void *, size_t, size_t, F *)) \
    X(size_t, fwrite, (const void *, size_t, size_t, F *)) \
    X(int, fputs, (S, F *)) \
    X(int, fgetc, (F *)) \
    X(int, ferror, (F *)) \
    X(int, feof, (F *)) \
    X(long, ftell, (F *)) \
    X(int, fseek, (F *, long, int)) \
    X(wint_t, fputwc, (wchar_t, F *)) \
    X(wint_t, putwc, (wchar_t, F *)) \
    X(wint_t, putwchar, (wchar_t)) \
    X(wint_t, _fputwchar, (wchar_t)) \
    X(int, _fputchar, (int)) \
    X(int, fputws, (W, F *)) \
    X(int, _putws, (W)) \
    X(int, puts, (S)) \
    X(wint_t, fgetwc, (F *)) \
    X(wint_t, getwc, (F *)) \
    X(wint_t, getwchar, (void)) \
    X(wint_t, _fgetwchar, (void)) \
    X(int, _fgetchar, (void)) \
    X(wint_t, ungetwc, (wint_t, F *)) \
    X(int, ungetc, (int, F *)) \
    X(wchar_t *, fgetws, (wchar_t *, int, F *)) \
    X(char *, gets, (char *)) \
    X(wchar_t *, _getws, (wchar_t *)) \
    X(int, _getw, (F *)) \
    X(int, _putw, (int, F *)) \
    X(errno_t, clearerr_s, (F *)) \
    X(void, rewind, (F *)) \
    X(int, _flsbuf, (int, F *)) \
    X(int, _flushall, (void)) \
    X(int, _fcloseall, (void)) \
    X(errno_t, tmpfile_s, (F **)) \
    X(int, _rmtmp, (void)) \
    X(int, _getmaxstdio, (void)) \
    X(int, _setmaxstdio, (int)) \
    X(void, _wperror, (W))
#include "m11_b_p19a.h"

static wchar_t w[40];
static char b[80];

static void opening(void) {
    F *f = NULL;
    TEXT_FILE("one", "first");
    errno_t e = p_fopen_s(&f, "one", "r");
    printf("fopen_s r: %d %c\n", e, p_fgetc(f));
    p_fclose(f);
    e = p_fopen_s(&f, "none", "r");
    printf("fopen_s of nothing: %d %d %s\n", e, f == NULL, errname());
    e = p__wfopen_s(&f, L"two", L"w");
    printf("_wfopen_s w: %d %d", e, p_fputs("2\n", f));
    printf(" %d %s\n", p_fclose(f), file("two"));
    e = p__wfopen_s(&f, L"none", L"rb");
    printf("_wfopen_s of nothing: %d %d\n", e, f == NULL);
    f = p__wfopen(L"two", L"ab");
    p_fputs("a\n", f), p_fclose(f);
    printf("_wfopen ab: %s\n", file("two"));
    f = p__wfopen(L"two", L"r+t");
    p_fseek(f, 0, SEEK_END), p_fputs("+\n", f), p_fclose(f);
    printf("_wfopen r+t: %s\n", file("two"));
    printf("_wfopen of nothing: %d %s\n", p__wfopen(L"none", L"r") == NULL, errname());
    f = p__fsopen("two", "wb", _SH_DENYNO);
    p_fputs("s\n", f), p_fclose(f);
    printf("_fsopen wb: %s\n", file("two"));
    f = p__wfsopen(L"two", L"r", _SH_DENYWR);
    printf("_wfsopen r: %c\n", p_fgetc(f));
    F *g = NULL;
    e = p_freopen_s(&g, "one", "r", f);
    printf("freopen_s: %d same %d %c\n", e, g == f, p_fgetc(f));
    g = p__wfreopen(L"two", L"w", f);
    printf("_wfreopen: same %d %d", g == f, p_fputs("w", f));
    e = p__wfreopen_s(&g, L"one", L"r", f);
    printf(", _wfreopen_s: %d same %d %c %s\n", e, g == f, p_fgetc(f), file("two"));
    e = p__wfreopen_s(&g, L"none", L"r", f);
    printf("_wfreopen_s of nothing: %d %d\n", e, g == NULL);
    int fd = p__wopen(L"one", _O_RDONLY);
    f = p__wfdopen(fd, L"r");
    printf("_wfdopen: %d %c", p__fileno(f) == fd, p_fgetc(f));
    printf(" %d\n", p_fclose(f));
    DeleteFileA("one"), DeleteFileA("two");
}

static void wide(void) {
    // A text stream: the characters' bytes; "\n" as "\r\n".
    F *f = p__wfopen(L"text", L"w");
    wint_t r[3] = {p_fputwc(L'a', f), p_putwc(L'\n', f), p_fputwc(0xe9, f)};
    printf("fputwc, text: %#x %#x %#x", r[0], r[1], r[2]);
    int n = p_fputws(L"line\nmore", f);
    printf(", fputws %d", n);
    printf(" %d %s\n", p_fclose(f), file("text"));
    f = p_fopen("text", "r");
    r[0] = p_fgetwc(f), r[1] = p_getwc(f), r[2] = p_fgetwc(f);
    printf("fgetwc, text: %#x %#x %#x", r[0], r[1], r[2]);
    r[0] = p_ungetwc(L'Z', f), r[1] = p_fgetwc(f);
    printf(", ungetwc %#x %#x", r[0], r[1]);
    FILL(w);
    wchar_t *p = p_fgetws(w, 40, f);
    printf(", fgetws %d %s", p == w, units(w, 7));
    FILL(w);
    p = p_fgetws(w, 3, f);
    printf(", %d %s", p == w, units(w, 4));
    p = p_fgetws(w, 40, f);
    printf(", %d %s eof %d", p == w, units(w, 4), p_feof(f) != 0);
    p = p_fgetws(w, 40, f);
    printf(", then %d %#x\n", p == NULL, p_fgetwc(f));
    p_fclose(f);
    // A binary one: the units themselves.
    f = p_fopen("text", "wb");
    r[0] = p_fputwc(0x3b1, f), n = p_fputws(L"b\nc", f);
    printf("binary: %#x %d", r[0], n);
    printf(" %d %s\n", p_fclose(f), file("text"));
    f = p_fopen("text", "rb");
    FILL(w);
    p = p_fgetws(w, 40, f);
    printf("fgetws, binary: %d %s", p == w, units(w, 5));
    r[0] = p_ungetwc(0x3b2, f), r[1] = p_fgetwc(f), r[2] = p_fgetwc(f);
    printf(" ungetwc %#x %#x %#x at %ld\n", r[0], r[1], r[2], p_ftell(f));
    p_fclose(f);
    DeleteFileA("text");
}

static void marks(void) {
    F *f = p_fopen("data", "w+b");
    int r = p__putw(0x64636261, f), s = p__putw(-2, f);
    printf("_putw: %#x %d", r, s);
    p_rewind(f);
    r = p__getw(f), s = p__getw(f);
    printf(", _getw %#x %d", r, s);
    r = p__getw(f);
    printf(", %d eof %d", r, p_feof(f) != 0);
    p_rewind(f);
    printf(", rewind: eof %d at %ld\n", p_feof(f) != 0, p_ftell(f));
    r = p_fgetc(f), s = p_ungetc('Q', f);
    printf("ungetc: %c %c", r, s);
    r = p_fgetc(f), s = p_fgetc(f);
    printf(" %c %c\n", r, s);
    p_fclose(f);
    f = p_fopen("data", "r");
    r = ERR(p_fputs("x", f));
    printf("fputs to a stream only read: %d %s error %d", r, errname(), p_ferror(f) != 0);
    r = p_clearerr_s(f);
    printf(", clearerr_s %d error %d\n", r, p_ferror(f) != 0);
    p_fclose(f);
    DeleteFileA("data");
}

static void standard(void) {
    p_freopen("out", "w", STD(1));
    int r[6] = {p_puts("puts"), p__putws(L"_putws"), p_putwchar(L'p'), p__fputwchar(L'f'), p__fputchar('c'), p__fputchar('\n')};
    p_freopen("NUL", "w", STD(1));
    printf("stdout: %d %d %#x %#x %#x %#x %s\n", r[0] >= 0, r[1] >= 0, r[2], r[3], r[4], r[5], file("out"));
    p_freopen("out", "w", STD(2));
    *p__errno() = ENOENT;
    p__wperror(L"prefix");
    *p__errno() = EACCES;
    p__wperror(L"");
    p__wperror(NULL);
    p_freopen("NUL", "w", STD(2));
    printf("_wperror: %s\n", file("out"));
    TEXT_FILE("out", "abcd\r\ngets\r\n\r\nwide\r\nlast");
    p_freopen("out", "r", STD(0));
    int c = p__fgetchar(), d = p_getwchar(), e = p__fgetwchar();
    printf("stdin: %c%c%c", c, d, e);
    FILL(b);
    char *p = p_gets(b);
    printf(", gets %d %s", p == b, bytes(b, 3));
    FILL(b);
    p = p_gets(b);
    printf(", %d %s", p == b, bytes(b, 6));
    FILL(w);
    wchar_t *q = p__getws(w);
    printf(", _getws %d %s", q == w, units(w, 2));
    q = p__getws(w);
    printf(", %d %s", q == w, units(w, 5));
    q = p__getws(w);
    printf(", %d %s", q == w, units(w, 5));
    q = p__getws(w), p = p_gets(b);
    printf(", then %d %d\n", q == NULL, p == NULL);
    p_freopen("NUL", "r", STD(0));
    DeleteFileA("out");
}

// putc as the old <stdio.h> wrote it into programs: straight into the buffer of
// the FILE, and _flsbuf when it is full or not there yet.
static void inlined(const char *mode, int n) {
    struct old { char *ptr; int cnt; char *base; int flag, file, charbuf, bufsiz; char *tmpfname; };
    F *f = p_fopen("put", mode);
    struct old *o = (struct old *)f;
    int calls = 0, wrong = 0;
    for (int i = 0; i < n; i++) {
        int c = i % 64 == 63 ? '\n' : 'A' + i % 26;
        if (--o->cnt >= 0) *o->ptr++ = (char)c;
        else calls++, wrong += p__flsbuf(c, f) != c;
    }
    p_fclose(f);
    static char all[12000];
    int size = slurp("put", all, sizeof all), at = 0;
    for (int i = 0; i < n; i++) {
        int c = i % 64 == 63 ? '\n' : 'A' + i % 26;
        if (c == '\n' && !mode[1]) wrong += all[at++] != '\r';
        wrong += all[at++] != c;
    }
    printf("_flsbuf, mode %s: called %d, %d bytes, %d wrong\n", mode, calls > 0 && calls < n, size, wrong);
    f = p_fopen("put", "r");
    int r = ERR(p__flsbuf('x', f));
    printf("  of a stream only read: %d %s error %d\n", r, errname(), p_ferror(f) != 0);
    p_fclose(f);
    DeleteFileA("put");
}

static void counting(void) {
    // From here on, stdin, stdout and stderr are the only streams.
    int none = p__flushall();
    F *f = p_fopen("a", "w"), *g = p_fopen("b", "w");
    p_fputs("kept", f);
    int two = p__flushall();
    printf("_flushall: %d more, %s", two - none, file("a"));
    int closed = p__fcloseall();
    printf(", _fcloseall %d", closed);
    printf(", then %d more\n", p__flushall() - none);
    (void)g;
    F *t = NULL, *u = NULL;
    int e = p_tmpfile_s(&t), d = p_tmpfile_s(&u);
    printf("tmpfile_s: %d %d %d", e, d, t && u && t != u);
    int n = (int)p_fwrite("temporary", 1, 9, t);
    p_rewind(t);
    FILL(b);
    int m = (int)p_fread(b, 1, 20, t);
    printf(", %d %d %s", n, m, bytes(b, 10));
    n = p__rmtmp(), m = p__rmtmp();
    printf(", _rmtmp %d %d\n", n, m);
    int max = p__getmaxstdio();
    n = p__setmaxstdio(1024);
    printf("streams: %d, _setmaxstdio %d", max, n);
    printf(" %d", p__getmaxstdio());
    n = p__setmaxstdio(10), m = p__setmaxstdio(100000);
    printf(", %d %d", n, m);
    printf(" %d\n", p__setmaxstdio(max));
    DeleteFileA("a"), DeleteFileA("b");
}

int main(void) {
    if (!begin(L"streams")) return end(1);
    opening();
    wide();
    marks();
    standard();
    inlined("w", 10000);
    inlined("wb", 10000);
    counting();
    return end(0);
}
