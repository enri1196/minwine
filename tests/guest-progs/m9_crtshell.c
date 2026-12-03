// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 42 slice 4 (D674 item 2, D675 item 8, D676 items 2 and 3, D679):
// system, _wsystem, _popen, _wpopen, _pclose and their _o_ twins, run for
// real with this program as the command interpreter: ComSpec names this
// program, which, started as "<ComSpec> /c @interp <key> <status> <mode>
// [<hex>]", checks its own command line and standard handles and exits with
// <status>. Self-checking against native probe run r3 (GitHub run
// 47080069744, windows-2025, Windows Server 2025 10.0.26100.33828, built
// from bc9d0f6; docs/m9-evidence/task42-crtproc-r3-windows/
// m9_crtproc_probe/, families interp, popen, nocomspec, sysenv, osenv and
// twins; D675, D676) and the choices D679 records: no golden (D49). It
// starts no host program and never a real cmd.exe.
//
// The interpreter role compares GetCommandLineW() with M9S_EXPECT, which
// the caller sets with SetEnvironmentVariableW before each call (a leading
// "*" compares only the end: the fallback's argv[0] is not observed). It
// fails with 0x7E570000 | <reason>: 1 the command line, 2 an invalid
// standard handle, 3 the piped handle is not a pipe, 4 a short write, 5
// the bytes read differ from <hex>, 6 an unknown mode. Modes: std (system:
// valid stdout and stderr), out (writes "a\r\nb\n" to its piped stdout),
// in (reads its piped stdin to the end and compares it with <hex>).
// "<self> /c" without @interp, or @interp without " /c ", exits 0x7E570009
// at once.
//
// Families:
// - interp: ComSpec set to this program with _wputenv. system(NULL) is 1;
//   system and _wsystem return 0, 3 and 0x12345678 exactly, the command
//   line is "<ComSpec> /c <command>" with the command's spaces, quotes and
//   backslashes unchanged and non-ASCII text through _wsystem (r3
//   interp-*, sysenv-*-sys).
// - popen: _popen modes r, rt, rb, w, wt, wb with text translation both
//   ways (r3 popen-*), statuses 0, 3 and 0x12345678 from _pclose (r3
//   interp-pop*), _wpopen with non-ASCII text, the descriptor's mode and
//   the parent end not inheritable, two streams open at once, r+ (a stream,
//   the handler once, EINVAL), x, an empty mode, NULL arguments (NULL,
//   EINVAL, the handler), _pclose of an fopen stream (-1, EBADF, no
//   handler, the stream still open) and of NULL (-1, EINVAL, the handler).
// - nocomspec: ComSpec unset and PATH an empty directory: system(NULL) 0
//   with errno untouched, system and _wsystem -1 with ENOENT and
//   _doserrno 2, _popen and _wpopen NULL with EBADF, _doserrno 0 and the
//   handler (r3 nocomspec-unset-*); ComSpec naming a file in a missing
//   directory: system(NULL) 0 with ENOENT and _doserrno 3 (r3
//   nocomspec-missing-system-null), system -1 with ENOENT, _popen as
//   above; a missing file in an existing directory: system(NULL) 0 with
//   _doserrno 2. Then a copy of this program named cmd.exe in a directory
//   on PATH: with ComSpec unset or naming a missing file, system and
//   _wsystem find and run it (UCRT's fallback, D676 item 2); _popen does so
//   only with ComSpec unset (native run r1 of this case: a missing
//   ComSpec is NULL with EBADF, as r2 nocomspec-missing-popen showed).
// - twins: a child started with ComSpec naming this program and PATH
//   empty. _o__wsystem, _o__wpopen, _o__popen and _o__pclose run the
//   interpreter with the application's errno untouched; after _wputenv
//   names a missing ComSpec, system(NULL) is 0 while _o_system(NULL) is 1
//   and _o_system and _o__popen still run this program (the OS state's
//   narrow table is the startup snapshot, r3 osenv-wputenv); _o__pclose of
//   an fopen stream sets only the OS errno (EBADF), of NULL runs only the
//   OS handler (EINVAL).
// - osnone: a child started with ComSpec unset and PATH empty. _o_system
//   and _o__wsystem fail with the OS errno ENOENT, _o__popen with EBADF
//   and the OS handler, the application's errno untouched.
// - split: a fresh child started like osnone that first sets ComSpec with
//   SetEnvironmentVariableW only: it is invisible to system (the narrow
//   table made at startup: -1, ENOENT) and runs through _wsystem (the wide
//   table made on first use; r3 sysenv-setenv). Native run r1 had these
//   checks after osnone's OS-state wide calls, where _wsystem did not see
//   the change: when 26100 makes the wide tables is not settled (D680 item 2).
// No handle values or paths print. The program prints "m9 crtshell: pass"
// (or "fail") and exits with the number of failures.

#include <windows.h>

#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <process.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#define BAD 0x7E570000u

static int failures;
static int ih_count;
static int os_ih_count;

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static void family(const char *name, int before) {
    printf("%s: %s\n", name, failures == before ? "ok" : "fail");
}

static void __cdecl counting(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    ih_count++;
}

static void __cdecl os_counting(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line,
                                uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    os_ih_count++;
}

static WCHAR self[MAX_PATH], scr[MAX_PATH], empty[MAX_PATH], shelldir[MAX_PATH], shellexe[MAX_PATH];
static WCHAR missing_dir[MAX_PATH], missing_file[MAX_PATH];

// ------------------------------------------------------------ the interpreter

static int valid(HANDLE h) {
    if (h == NULL || h == INVALID_HANDLE_VALUE)
        return 0;
    SetLastError(0);
    return GetFileType(h) != FILE_TYPE_UNKNOWN || GetLastError() == NO_ERROR;
}

static void to_hex(const unsigned char *b, size_t n, WCHAR *out) {
    static const WCHAR digits[] = L"0123456789abcdef";
    for (size_t i = 0; i < n; i++) {
        out[2 * i] = digits[b[i] >> 4];
        out[2 * i + 1] = digits[b[i] & 15];
    }
    out[2 * n] = 0;
}

static int interp_main(const WCHAR *cl) {
    static WCHAR want[8192];
    DWORD n = GetEnvironmentVariableW(L"M9S_EXPECT", want, 8192);
    if (n == 0 || n >= 8192)
        return (int)(BAD | 1);
    if (want[0] == L'*') {
        size_t lw = wcslen(want + 1), lc = wcslen(cl);
        if (lc < lw || wcscmp(cl + lc - lw, want + 1) != 0)
            return (int)(BAD | 1);
    } else if (wcscmp(cl, want) != 0) {
        return (int)(BAD | 1);
    }
    const WCHAR *p = wcsstr(cl, L" /c @interp ") + 12;
    WCHAR tok[4][256];
    for (int t = 0; t < 4; t++) {
        while (*p == L' ')
            p++;
        int k = 0;
        while (*p && *p != L' ' && k < 255)
            tok[t][k++] = *p++;
        tok[t][k] = 0;
    }
    unsigned long status = wcstoul(tok[1], NULL, 0);
    const WCHAR *mode = tok[2];
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE),
           err = GetStdHandle(STD_ERROR_HANDLE);
    if (!wcscmp(mode, L"std")) {
        if (!valid(out) || !valid(err))
            return (int)(BAD | 2);
    } else if (!wcscmp(mode, L"out")) {
        if (GetFileType(out) != FILE_TYPE_PIPE)
            return (int)(BAD | 3);
        if (!valid(err))
            return (int)(BAD | 2);
        DWORD w = 0;
        if (!WriteFile(out, "a\r\nb\n", 5, &w, NULL) || w != 5)
            return (int)(BAD | 4);
    } else if (!wcscmp(mode, L"in")) {
        if (GetFileType(in) != FILE_TYPE_PIPE)
            return (int)(BAD | 3);
        if (!valid(err))
            return (int)(BAD | 2);
        unsigned char buf[256];
        size_t got = 0;
        DWORD r;
        while (got < sizeof buf && ReadFile(in, buf + got, (DWORD)(sizeof buf - got), &r, NULL) && r)
            got += r;
        WCHAR hex[2 * sizeof buf + 1];
        to_hex(buf, got, hex);
        if (wcscmp(hex, tok[3]) != 0)
            return (int)(BAD | 5);
    } else {
        return (int)(BAD | 6);
    }
    return (int)status;
}

// ------------------------------------------------------------ helpers

// The interpreter's expected command line: "<interp> /c <command>"; a NULL
// interp compares only " /c <command>" at the end.
static void expect(const WCHAR *interp, const WCHAR *command) {
    static WCHAR line[8192];
    _snwprintf(line, 8192, L"%ls /c %ls", interp ? interp : L"*", command);
    line[8191] = 0;
    SetEnvironmentVariableW(L"M9S_EXPECT", line);
}

static void expect_a(const WCHAR *interp, const char *command) {
    WCHAR w[4096];
    MultiByteToWideChar(CP_ACP, 0, command, -1, w, 4096);
    expect(interp, w);
}

static void put(const WCHAR *name, const WCHAR *value) {
    WCHAR b[2 * MAX_PATH + 32];
    _snwprintf(b, sizeof b / sizeof b[0], L"%ls=%ls", name, value ? value : L"");
    b[sizeof b / sizeof b[0] - 1] = 0;
    _wputenv(b);
}

static WCHAR *saved(const WCHAR *name) {
    const wchar_t *v = _wgetenv(name);
    return v ? _wcsdup(v) : NULL;
}

static void pre(void) {
    errno = 0;
    _doserrno = 0;
    ih_count = 0;
}

// Read the stream to its end; the bytes read.
static size_t drain(FILE *f, char *buf, size_t cap) {
    size_t n = 0, r;
    while (n < cap && (r = fread(buf + n, 1, cap - n, f)) > 0)
        n += r;
    return n;
}

static int inheritable(FILE *f) {
    DWORD fl = 0;
    HANDLE h = (HANDLE)_get_osfhandle(_fileno(f));
    return GetHandleInformation(h, &fl) && (fl & HANDLE_FLAG_INHERIT);
}

// _popen(command, mode) for reading: the bytes and _pclose's result.
static void popen_read(const char *what, const char *command, const char *mode, const char *want, size_t want_n,
                       int want_text, int status) {
    char m[160];
    expect_a(self, command);
    pre();
    FILE *f = _popen(command, mode);
    snprintf(m, sizeof m, "%s open", what);
    check(m, f != NULL && errno == 0 && ih_count == 0);
    if (!f)
        return;
    snprintf(m, sizeof m, "%s parent end not inheritable", what);
    check(m, !inheritable(f));
    char buf[64];
    size_t n = drain(f, buf, sizeof buf);
    snprintf(m, sizeof m, "%s bytes", what);
    check(m, n == want_n && memcmp(buf, want, n) == 0);
    snprintf(m, sizeof m, "%s descriptor mode", what);
    check(m, _setmode(_fileno(f), want_text ? _O_TEXT : _O_BINARY) == (want_text ? _O_TEXT : _O_BINARY));
    pre();
    int r = _pclose(f);
    snprintf(m, sizeof m, "%s _pclose", what);
    check(m, r == status && errno == 0 && ih_count == 0);
}

// _popen(command, mode) for writing `data`: _pclose's result (the child
// compares what it reads with the command's hex).
static void popen_write(const char *what, const char *command, const char *mode, const char *data, int want_text,
                        int status) {
    char m[160];
    expect_a(self, command);
    pre();
    FILE *f = _popen(command, mode);
    snprintf(m, sizeof m, "%s open", what);
    check(m, f != NULL && errno == 0 && ih_count == 0);
    if (!f)
        return;
    snprintf(m, sizeof m, "%s parent end not inheritable", what);
    check(m, !inheritable(f));
    snprintf(m, sizeof m, "%s descriptor mode", what);
    check(m, _setmode(_fileno(f), want_text ? _O_TEXT : _O_BINARY) == (want_text ? _O_TEXT : _O_BINARY));
    fputs(data, f);
    pre();
    int r = _pclose(f);
    snprintf(m, sizeof m, "%s _pclose", what);
    check(m, r == status && errno == 0 && ih_count == 0);
}

// ------------------------------------------------------------ interp

static void fam_interp(void) {
    int before = failures;
    put(L"ComSpec", self);
    pre();
    check("interp system(NULL) is 1", system(NULL) == 1 && errno == 0);
    static const struct {
        const char *cmd;
        int status;
    } cases[] = {
        {"@interp s0 0 std", 0},
        {"@interp s3 3 std", 3},
        {"@interp sbig 0x12345678 std", 0x12345678},
        {"@interp sq 5 std \"two words\" a\\\"b c\\\\ d", 5},
        {"@interp  spaced  7  std", 7},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        expect_a(self, cases[i].cmd);
        pre();
        int r = system(cases[i].cmd);
        char m[160];
        snprintf(m, sizeof m, "interp system \"%s\" (%d)", cases[i].cmd, r);
        check(m, r == cases[i].status && errno == 0 && _doserrno == 0 && ih_count == 0);
    }
    const WCHAR *wcmd = L"@interp ws 6 std é中 \"q q\"";
    expect(self, wcmd);
    pre();
    check("interp _wsystem non-ASCII", _wsystem(wcmd) == 6 && errno == 0);
    expect(self, L"@interp wsbig 0x12345678 std");
    check("interp _wsystem status", _wsystem(L"@interp wsbig 0x12345678 std") == 0x12345678);
    // A failing interpreter's code is the result, not a CRT error.
    SetEnvironmentVariableW(L"M9S_EXPECT", L"no such line");
    pre();
    check("interp failing interpreter", system("@interp wrong 0 std") == (int)(BAD | 1) && errno == 0);
    family("interp", before);
}

// ------------------------------------------------------------ popen

static void fam_popen(void) {
    int before = failures;
    put(L"ComSpec", self);
    popen_read("popen r", "@interp pr 0 out", "r", "a\nb\n", 4, 1, 0);
    popen_read("popen rt", "@interp prt 0 out", "rt", "a\nb\n", 4, 1, 0);
    popen_read("popen rb", "@interp prb 0 out", "rb", "a\r\nb\n", 5, 0, 0);
    popen_read("popen r status 3", "@interp pr3 3 out", "r", "a\nb\n", 4, 1, 3);
    popen_read("popen r status big", "@interp prbig 0x12345678 out \"a b\"", "r", "a\nb\n", 4, 1, 0x12345678);
    popen_write("popen w", "@interp pw 0 in 610d0a620d0a", "w", "a\nb\n", 1, 0);
    popen_write("popen wt", "@interp pwt 0 in 610d0a620d0a", "wt", "a\nb\n", 1, 0);
    popen_write("popen wb", "@interp pwb 0 in 610a620a", "wb", "a\nb\n", 0, 0);
    popen_write("popen w status big", "@interp pwbig 0x12345678 in 610d0a620d0a", "w", "a\nb\n", 1, 0x12345678);
    popen_write("popen w nothing", "@interp pw0 4 in", "w", "", 1, 4);

    // _wpopen, with non-ASCII text in the command.
    const WCHAR *wcmd = L"@interp wpr 0 out é";
    expect(self, wcmd);
    pre();
    FILE *f = _wpopen(wcmd, L"r");
    check("popen _wpopen r open", f != NULL && errno == 0);
    if (f) {
        char buf[16];
        size_t n = drain(f, buf, sizeof buf);
        check("popen _wpopen r bytes", n == 4 && memcmp(buf, "a\nb\n", 4) == 0);
        check("popen _wpopen r _pclose", _pclose(f) == 0);
    }
    expect(self, L"@interp wpw 9 in 6869");
    f = _wpopen(L"@interp wpw 9 in 6869", L"wb");
    check("popen _wpopen wb open", f != NULL);
    if (f) {
        fputs("hi", f);
        check("popen _wpopen wb _pclose", _pclose(f) == 9);
    }

    // Two streams at once: each _pclose waits for its own child.
    expect(self, L"@interp two1 7 out");
    FILE *a = _popen("@interp two1 7 out", "r");
    expect(self, L"@interp two2 11 in 6869");
    FILE *b = _popen("@interp two2 11 in 6869", "wb");
    check("popen two open", a != NULL && b != NULL);
    if (a && b) {
        fputs("hi", b);
        // The first child's output is read before its stream closes (a
        // closed read end would fail its write).
        char buf[16];
        size_t n = drain(a, buf, sizeof buf);
        check("popen two first bytes", n == 4 && memcmp(buf, "a\nb\n", 4) == 0);
        int ra = _pclose(a), rb = _pclose(b);
        char m[96];
        snprintf(m, sizeof m, "popen two _pclose (%#x, %#x)", ra, rb);
        check(m, ra == 7 && rb == 11);
    }

    // r+ (r3 popen-rplus): a stream, the handler once, EINVAL.
    expect(self, L"@interp prplus 0 out");
    pre();
    f = _popen("@interp prplus 0 out", "r+");
    check("popen r+ stream, handler, EINVAL", f != NULL && ih_count == 1 && errno == EINVAL);
    if (f) {
        char buf[16];
        size_t n = drain(f, buf, sizeof buf);
        check("popen r+ reads as r", n == 4 && memcmp(buf, "a\nb\n", 4) == 0);
        pre();
        check("popen r+ _pclose", _pclose(f) == 0 && ih_count == 0);
    }
    // x and an empty mode (r3 popen-x, popen-empty); NULL arguments (D679).
    static const char *const bad[] = {"x", "", "+r", "R"};
    for (unsigned i = 0; i < sizeof bad / sizeof bad[0]; i++) {
        pre();
        f = _popen("@interp never 0 out", bad[i]);
        char m[64];
        snprintf(m, sizeof m, "popen mode \"%s\" refused", bad[i]);
        check(m, f == NULL && errno == EINVAL && ih_count == 1);
    }
    pre();
    check("popen NULL command", _popen(NULL, "r") == NULL && errno == EINVAL && ih_count == 1);
    pre();
    check("popen NULL mode", _popen("@interp never 0 out", NULL) == NULL && errno == EINVAL && ih_count == 1);
    pre();
    check("popen _wpopen NULL mode", _wpopen(L"@interp never 0 out", NULL) == NULL && errno == EINVAL &&
                                         ih_count == 1);

    // _pclose of a stream _popen did not make, and of NULL (r3
    // interp-pclose-fopen, interp-pclose-null).
    WCHAR path[MAX_PATH];
    _snwprintf(path, MAX_PATH, L"%ls\\pclose.txt", scr);
    FILE *g = _wfopen(path, L"w");
    check("popen fopen setup", g != NULL);
    if (g) {
        pre();
        check("popen _pclose(fopen) -1 EBADF", _pclose(g) == -1 && errno == EBADF && ih_count == 0);
        check("popen fopen stream still open", fputs("x", g) >= 0 && fclose(g) == 0);
    }
    DeleteFileW(path);
    pre();
    check("popen _pclose(NULL) -1 EINVAL", _pclose(NULL) == -1 && errno == EINVAL && ih_count == 1);
    family("popen", before);
}

// ------------------------------------------------------------ nocomspec

static void no_interp(const char *what, int dos_null, int dos_x) {
    char m[160];
    pre();
    int r = system(NULL);
    snprintf(m, sizeof m, "%s system(NULL) (%d errno %d dos %lu)", what, r, errno, _doserrno);
    check(m, r == 0 && errno == (dos_null ? ENOENT : 0) && (int)_doserrno == dos_null && ih_count == 0);
    pre();
    r = system("x");
    snprintf(m, sizeof m, "%s system (%d errno %d dos %lu)", what, r, errno, _doserrno);
    check(m, r == -1 && errno == ENOENT && (int)_doserrno == dos_x && ih_count == 0);
    pre();
    r = _wsystem(L"x");
    snprintf(m, sizeof m, "%s _wsystem (%d errno %d dos %lu)", what, r, errno, _doserrno);
    check(m, r == -1 && errno == ENOENT && (int)_doserrno == dos_x && ih_count == 0);
    pre();
    FILE *f = _popen("x", "r");
    snprintf(m, sizeof m, "%s _popen (errno %d dos %lu ih %d)", what, errno, _doserrno, ih_count);
    check(m, f == NULL && errno == EBADF && _doserrno == 0 && ih_count == 1);
    pre();
    f = _wpopen(L"x", L"w");
    snprintf(m, sizeof m, "%s _wpopen (errno %d dos %lu ih %d)", what, errno, _doserrno, ih_count);
    check(m, f == NULL && errno == EBADF && _doserrno == 0 && ih_count == 1);
}

static void fam_nocomspec(void) {
    int before = failures;
    put(L"PATH", empty);
    put(L"ComSpec", NULL);
    // r3 nocomspec-unset-*.
    no_interp("nocomspec unset", 0, 2);
    // A file in a missing directory: r3 nocomspec-missing-system-null.
    put(L"ComSpec", missing_file);
    no_interp("nocomspec missing", 3, 2);
    // A missing file in an existing directory.
    WCHAR in_empty[MAX_PATH];
    _snwprintf(in_empty, MAX_PATH, L"%ls\\nocmd.exe", empty);
    put(L"ComSpec", in_empty);
    no_interp("nocomspec missing file", 2, 2);

    // UCRT's fallback: cmd.exe found on PATH (a copy of this program).
    check("nocomspec copy setup", CopyFileW(self, shellexe, FALSE) != 0);
    put(L"PATH", shelldir);
    static const WCHAR *const comspecs[] = {NULL, L"missing"};
    for (int round = 0; round < 2; round++) {
        put(L"ComSpec", round ? missing_file : NULL);
        char m[96];
        expect(NULL, L"@interp fb 4 std");
        int r = system("@interp fb 4 std");
        snprintf(m, sizeof m, "nocomspec fallback %ls system (%d)", comspecs[round] ? comspecs[round] : L"unset", r);
        check(m, r == 4);
        expect(NULL, L"@interp wfb 5 std");
        r = _wsystem(L"@interp wfb 5 std");
        snprintf(m, sizeof m, "nocomspec fallback %ls _wsystem (%d)", comspecs[round] ? comspecs[round] : L"unset",
                 r);
        check(m, r == 5);
        expect(NULL, L"@interp pfb 6 out");
        pre();
        FILE *f = _popen("@interp pfb 6 out", "r");
        snprintf(m, sizeof m, "nocomspec fallback %ls _popen", comspecs[round] ? comspecs[round] : L"unset");
        // _popen falls back only when ComSpec is unset: one that names a
        // missing file is NULL, EBADF and the handler (native run r1 of
        // this case, 47096371227; r2 nocomspec-missing-popen).
        if (round)
            check(m, f == NULL && errno == EBADF && ih_count == 1);
        else
            check(m, f != NULL);
        if (f) {
            char buf[16];
            size_t n = drain(f, buf, sizeof buf);
            check("nocomspec fallback _popen bytes", n == 4 && memcmp(buf, "a\nb\n", 4) == 0);
            check("nocomspec fallback _pclose", _pclose(f) == 6);
        }
    }
    DeleteFileW(shellexe);
    family("nocomspec", before);
}

// ------------------------------------------------------------ the twins

typedef int *(__cdecl *errno_fn_t)(void);
typedef int(__cdecl *system_t)(const char *);
typedef int(__cdecl *wsystem_t)(const wchar_t *);
typedef FILE *(__cdecl *popen_t)(const char *, const char *);
typedef FILE *(__cdecl *wpopen_t)(const wchar_t *, const wchar_t *);
typedef int(__cdecl *pclose_t)(FILE *);
typedef _invalid_parameter_handler(__cdecl *set_ih_t)(_invalid_parameter_handler);

static errno_fn_t o_errno;
static system_t o_system;
static wsystem_t o_wsystem;
static popen_t o_popen;
static wpopen_t o_wpopen;
static pclose_t o_pclose;

static int resolve_twins(void) {
    HMODULE u = GetModuleHandleW(L"ucrtbase.dll");
    o_errno = (errno_fn_t)GetProcAddress(u, "_o__errno");
    o_system = (system_t)GetProcAddress(u, "_o_system");
    o_wsystem = (wsystem_t)GetProcAddress(u, "_o__wsystem");
    o_popen = (popen_t)GetProcAddress(u, "_o__popen");
    o_wpopen = (wpopen_t)GetProcAddress(u, "_o__wpopen");
    o_pclose = (pclose_t)GetProcAddress(u, "_o__pclose");
    set_ih_t o_set = (set_ih_t)GetProcAddress(u, "_o__set_invalid_parameter_handler");
    int ok = o_errno && o_system && o_wsystem && o_popen && o_wpopen && o_pclose && o_set;
    check("twins resolved", ok);
    if (o_set)
        o_set(os_counting);
    return ok;
}

// The application's errno 77 and _doserrno 0, the OS errno 66.
static void pre_twin(void) {
    errno = 77;
    _doserrno = 0;
    *o_errno() = 66;
    ih_count = 0;
    os_ih_count = 0;
}

static int app_untouched(void) {
    return errno == 77 && _doserrno == 0 && ih_count == 0;
}

static void twin_read(const char *what, FILE *f, int status) {
    char m[96];
    snprintf(m, sizeof m, "%s open", what);
    check(m, f != NULL && app_untouched() && *o_errno() == 66);
    if (!f)
        return;
    char buf[16];
    size_t n = drain(f, buf, sizeof buf);
    snprintf(m, sizeof m, "%s bytes", what);
    check(m, n == 4 && memcmp(buf, "a\nb\n", 4) == 0);
    pre_twin();
    snprintf(m, sizeof m, "%s _o__pclose", what);
    check(m, o_pclose(f) == status && app_untouched() && *o_errno() == 66);
}

static int twins_main(void) {
    if (!resolve_twins())
        return failures;
    // Before any change: ComSpec names this program everywhere.
    expect(self, L"@interp tw1 3 std");
    pre_twin();
    check("twins _o__wsystem", o_wsystem(L"@interp tw1 3 std") == 3 && app_untouched() && *o_errno() == 66);
    expect(self, L"@interp tw2 4 out");
    pre_twin();
    twin_read("twins _o__wpopen", o_wpopen(L"@interp tw2 4 out", L"r"), 4);
    expect(self, L"@interp tw3 5 in 6869");
    pre_twin();
    FILE *f = o_popen("@interp tw3 5 in 6869", "wb");
    check("twins _o__popen wb open", f != NULL && app_untouched());
    if (f) {
        fputs("hi", f);
        check("twins _o__popen wb _o__pclose", o_pclose(f) == 5);
    }
    // ComSpec names a missing file for the application's tables and the
    // process environment; the OS state's narrow table keeps the startup
    // value (r3 osenv-wputenv).
    put(L"ComSpec", missing_file);
    pre();
    check("twins system(NULL) after _wputenv", system(NULL) == 0 && errno == ENOENT);
    pre_twin();
    check("twins _o_system(NULL) after _wputenv", o_system(NULL) == 1 && app_untouched() && *o_errno() == 66);
    expect(self, L"@interp tw4 6 std");
    pre_twin();
    check("twins _o_system after _wputenv", o_system("@interp tw4 6 std") == 6 && app_untouched() &&
                                                 *o_errno() == 66);
    expect(self, L"@interp tw5 7 out");
    pre_twin();
    twin_read("twins _o__popen after _wputenv", o_popen("@interp tw5 7 out", "r"), 7);
    // Failures set only the OS state.
    WCHAR path[MAX_PATH];
    _snwprintf(path, MAX_PATH, L"%ls\\twins.txt", scr);
    FILE *g = _wfopen(path, L"w");
    check("twins fopen setup", g != NULL);
    if (g) {
        pre_twin();
        check("twins _o__pclose(fopen)", o_pclose(g) == -1 && app_untouched() && *o_errno() == EBADF &&
                                             os_ih_count == 0);
        fclose(g);
    }
    DeleteFileW(path);
    pre_twin();
    check("twins _o__pclose(NULL)", o_pclose(NULL) == -1 && app_untouched() && *o_errno() == EINVAL &&
                                        os_ih_count == 1);
    return failures;
}

static int osnone_main(void) {
    if (!resolve_twins())
        return failures;
    pre_twin();
    check("osnone _o_system(NULL)", o_system(NULL) == 0 && app_untouched() && *o_errno() == 66);
    pre_twin();
    check("osnone _o_system", o_system("x") == -1 && app_untouched() && *o_errno() == ENOENT);
    pre_twin();
    check("osnone _o__wsystem", o_wsystem(L"x") == -1 && app_untouched() && *o_errno() == ENOENT);
    pre_twin();
    check("osnone _o__popen", o_popen("x", "r") == NULL && app_untouched() && *o_errno() == EBADF &&
                                  os_ih_count == 1);
    pre_twin();
    check("osnone _o__wpopen", o_wpopen(L"x", L"w") == NULL && app_untouched() && *o_errno() == EBADF &&
                                   os_ih_count == 1);
    return failures;
}

/// r3 sysenv-setenv, in a fresh child that has made no other CRT call
/// first: SetEnvironmentVariableW alone is invisible to the narrow table
/// made at startup and seen by the wide table made later. Native run r1
/// (47096371227) of this case ran these checks after osnone's OS-state
/// wide calls, and there _wsystem did not see the change.
static int split_main(void) {
    SetEnvironmentVariableW(L"ComSpec", self);
    check("split getenv after SetEnvironmentVariableW", getenv("ComSpec") == NULL);
    pre();
    check("split system without the narrow ComSpec", system("@interp ns1 3 std") == -1 && errno == ENOENT);
    expect(self, L"@interp ns2 5 std");
    pre();
    check("split _wsystem with the wide ComSpec", _wsystem(L"@interp ns2 5 std") == 5 && errno == 0);
    return failures;
}

static void fam_child(const char *role) {
    int before = failures;
    WCHAR wrole[16];
    MultiByteToWideChar(CP_ACP, 0, role, -1, wrole, 16);
    intptr_t r = _wspawnl(_P_WAIT, self, L"m9cs", wrole, NULL);
    char m[64];
    snprintf(m, sizeof m, "%s child (%d)", role, (int)r);
    check(m, r == 0);
    family(role, before);
}

int main(int argc, char **argv) {
    const WCHAR *cl = GetCommandLineW();
    if (wcsstr(cl, L" /c @interp "))
        return interp_main(cl);
    if (wcsstr(cl, L" /c ") || wcsstr(cl, L"@interp"))
        return (int)(BAD | 9);
    _set_invalid_parameter_handler(counting);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    WCHAR dir[MAX_PATH];
    wcscpy(dir, self);
    WCHAR *slash = wcsrchr(dir, L'\\');
    if (slash)
        *slash = 0;
    _snwprintf(scr, MAX_PATH, L"%ls\\m9cs.tmp", dir);
    _snwprintf(empty, MAX_PATH, L"%ls\\empty", scr);
    _snwprintf(shelldir, MAX_PATH, L"%ls\\shell", scr);
    _snwprintf(shellexe, MAX_PATH, L"%ls\\cmd.exe", shelldir);
    _snwprintf(missing_dir, MAX_PATH, L"%ls\\missing", scr);
    _snwprintf(missing_file, MAX_PATH, L"%ls\\nocmd.exe", missing_dir);
    if (argc > 1 && !strcmp(argv[1], "twins"))
        return twins_main();
    if (argc > 1 && !strcmp(argv[1], "osnone"))
        return osnone_main();
    if (argc > 1 && !strcmp(argv[1], "split"))
        return split_main();
    CreateDirectoryW(scr, NULL);
    CreateDirectoryW(empty, NULL);
    CreateDirectoryW(shelldir, NULL);
    WCHAR *comspec = saved(L"ComSpec"), *path = saved(L"PATH");
    fam_interp();
    fam_popen();
    fam_nocomspec();
    // The children inherit ComSpec and PATH.
    put(L"PATH", empty);
    put(L"ComSpec", self);
    fam_child("twins");
    put(L"ComSpec", NULL);
    fam_child("osnone");
    fam_child("split");
    put(L"ComSpec", comspec);
    put(L"PATH", path);
    RemoveDirectoryW(shelldir);
    RemoveDirectoryW(empty);
    RemoveDirectoryW(scr);
    printf("m9 crtshell: %s\n", failures ? "fail" : "pass");
    return failures;
}
