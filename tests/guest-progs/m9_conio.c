// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 40 slice 7 (D656, amended by D658 item 6 and D660 item 2):
// ucrtbase's conio, checked by the program itself against native runs r1,
// r2 and r3 of m9_console_probe (docs/m9-evidence/task40-console-r1-windows,
// -r2-windows, -r3-windows: the conio, ungetch-depth and cgets-sizes
// families). It needs no terminal: it leaves any console it has
// (FreeConsole) and makes a headless one (AllocConsole, D655), types into
// it with WriteConsoleInputW and reads what conio echoed and wrote back
// with ReadConsoleOutputCharacterW. Every ucrtbase conio export is called
// through GetProcAddress (the _o_ and _nolock forms too).
//
// Checks: the getch family on "k", "m", "g" (no echo, echo), _kbhit before
// and after a key and with pushback, and its dropping of records that give
// nothing; a pipe as stdin is not read (r1 pipe-stdin-getch); pushback
// depths 3 and 1, first in first out, separate (r2); e-acute under input
// code pages 437 and 65001 and as a wide character (r1); the two-call codes
// of Up, F1 and a few modifier columns (r1 getch-arrow, -f1); the output
// calls' returns and what reached the screen (r1 putter-*,
// screen-putters); __conio_common_vcscanf and its pushed-back terminator
// (r1 vcscanf); _cgets_s and _cgetws_s of sizes 1 to 8 and r1's sequence
// with the lone line feed a line read leaves (r3, D660 item 2); the legacy
// _cgets and _cgetws; invalid parameters (application and OS CRT state);
// _beep's wait; the console modes left as they were; and, in a child with
// no console (DETACHED_PROCESS), EOF/WEOF/-1 from every call.
//
// Prints "<check>: ok" or "<check>: FAIL ..." and "m9 conio: pass" (or
// "fail"); exits with the number of failures.

#include <windows.h>

static HANDLE so_;
static HANDLE WINAPI out_target_(DWORD which) {
    (void)which;
    return so_;
}
#define GetStdHandle out_target_
#include "k32.h"
#undef GetStdHandle

#define N_(a) (sizeof(a) / sizeof((a)[0]))
#ifndef EOF
#define EOF (-1)
#endif
#ifndef WEOF
#define WEOF ((unsigned short)0xFFFF)
#endif
#ifndef EINVAL
#define EINVAL 22
#endif

static int failures_;
static HANDLE cin_, cout_;
static HMODULE ucrt_;

static void nl(void) {
    out("\n");
}

static void ok_(const char *name) {
    out(name);
    out(": ok\n");
}

static void fail_(const char *name, const char *what, long long got, long long want) {
    failures_++;
    out(name);
    out(": FAIL ");
    out(what);
    out(" got ");
    hex((unsigned long long)got);
    out(" want ");
    hex((unsigned long long)want);
    nl();
}

/// Compare; report a difference.
static int eq_(const char *name, const char *what, long long got, long long want) {
    if (got != want) {
        fail_(name, what, got, want);
        return 0;
    }
    return 1;
}

// ------------------------------------------------------------ ucrtbase

typedef int(__cdecl *ci_v)(void);
typedef int(__cdecl *ci_i)(int);
typedef unsigned short(__cdecl *cw_v)(void);
typedef unsigned short(__cdecl *cw_w)(unsigned short);
typedef int(__cdecl *ci_s)(const char *);
typedef int(__cdecl *ci_ws)(const WCHAR *);
typedef int(__cdecl *cvf_f)(unsigned long long, const void *, void *, __builtin_va_list);
typedef int(__cdecl *cgets_s_f)(void *, size_t, size_t *);
typedef void *(__cdecl *cgets_f)(void *);
typedef void(__cdecl *beep_f)(unsigned, unsigned);
typedef void(__cdecl *iph_t)(const WCHAR *, const WCHAR *, const WCHAR *, unsigned, UINT_PTR);
typedef iph_t(__cdecl *set_iph_f)(iph_t);
typedef int *(__cdecl *errno_f)(void);

static const char *const names_[] = {
    "__conio_common_vcprintf", "__conio_common_vcprintf_p", "__conio_common_vcprintf_s", "__conio_common_vcscanf",
    "__conio_common_vcwprintf", "__conio_common_vcwprintf_p", "__conio_common_vcwprintf_s",
    "__conio_common_vcwscanf", "_beep", "_cgets", "_cgets_s", "_cgetws", "_cgetws_s", "_cputs", "_cputws", "_getch",
    "_getch_nolock", "_getche", "_getche_nolock", "_getwch", "_getwch_nolock", "_getwche", "_getwche_nolock",
    "_kbhit", "_putch", "_putch_nolock", "_putwch", "_putwch_nolock", "_ungetch", "_ungetch_nolock", "_ungetwch",
    "_ungetwch_nolock"};

static FARPROC fn_(const char *name) {
    return GetProcAddress(ucrt_, name);
}

/// `name`, or its `_o_` form when `o`.
static FARPROC fo_(const char *name, int o) {
    static char b[64];
    if (!o)
        return fn_(name);
    int k = 0;
    b[k++] = '_';
    b[k++] = 'o';
    b[k++] = '_';
    for (; *name && k < 62; name++)
        b[k++] = *name;
    b[k] = 0;
    return fn_(b);
}

#define F_(t, n) ((t)(void *)fn_(n))

static int vcall_(FARPROC f, const void *fmt, ...) {
    __builtin_va_list ap;
    __builtin_va_start(ap, fmt);
    int r = ((cvf_f)(void *)f)(0, fmt, 0, ap);
    __builtin_va_end(ap);
    return r;
}

static volatile LONG iph_n_;
static void __cdecl iph_(const WCHAR *a, const WCHAR *b, const WCHAR *c, unsigned d, UINT_PTR e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&iph_n_);
}

// ------------------------------------------------------------ console input

static void zero(void *p, unsigned n) {
    volatile char *c = p;
    while (n--)
        *c++ = 0;
}

static void key_(INPUT_RECORD *r, int down, WORD vk, WORD scan, WCHAR ch, DWORD state) {
    zero(r, sizeof *r);
    r->EventType = KEY_EVENT;
    r->Event.KeyEvent.bKeyDown = down;
    r->Event.KeyEvent.wRepeatCount = 1;
    r->Event.KeyEvent.wVirtualKeyCode = vk;
    r->Event.KeyEvent.wVirtualScanCode = scan;
    r->Event.KeyEvent.uChar.UnicodeChar = ch;
    r->Event.KeyEvent.dwControlKeyState = state;
}

/// One key down and up.
static void press(WORD vk, WORD scan, WCHAR ch, DWORD state) {
    INPUT_RECORD ir[2];
    DWORD w = 0;
    key_(&ir[0], 1, vk, scan, ch, state);
    key_(&ir[1], 0, vk, scan, ch, state);
    WriteConsoleInputW(cin_, ir, 2, &w);
}

/// Each character of `s` as a key down and up (as the probe's inject).
static void type(const char *s) {
    for (; *s; s++) {
        WCHAR c = (WCHAR)(unsigned char)*s;
        WORD vk = c == '\r' ? VK_RETURN : (c >= 'a' && c <= 'z') ? (WORD)(c - 32) : (c >= '0' && c <= '9') ? c : 0;
        press(vk, 0, c, 0);
    }
}

static DWORD queued(void) {
    DWORD n = 0;
    GetNumberOfConsoleInputEvents(cin_, &n);
    return n;
}

static DWORD mode_in(void) {
    DWORD m = 0;
    GetConsoleMode(cin_, &m);
    return m;
}

// A watchdog: a read that has not returned in time gets "#\r" typed, and
// the check fails.
static HANDLE wd_ev_;
static volatile LONG wd_fired_;
static DWORD wd_ms_;
static HANDLE wd_t_;

static DWORD WINAPI wd_fn_(void *p) {
    (void)p;
    if (WaitForSingleObject(wd_ev_, wd_ms_) != WAIT_OBJECT_0) {
        wd_fired_ = 1;
        type("#\r");
    }
    return 0;
}

static void guard_(DWORD ms) {
    wd_fired_ = 0;
    wd_ms_ = ms;
    ResetEvent(wd_ev_);
    wd_t_ = CreateThread(0, 0, wd_fn_, 0, 0, 0);
}

/// End the guard: 1 if the read finished by itself.
static int unguard_(void) {
    SetEvent(wd_ev_);
    if (wd_t_) {
        WaitForSingleObject(wd_t_, 5000);
        CloseHandle(wd_t_);
        wd_t_ = 0;
    }
    return !wd_fired_;
}

// ------------------------------------------------------------ the screen

static void at_(SHORT row) {
    COORD c = {0, row};
    DWORD n = 0;
    FillConsoleOutputCharacterW(cout_, L' ', 80, c, &n);
    SetConsoleCursorPosition(cout_, c);
}

/// Row `row`'s first `n` cells equal `want`?
static int row_is_(SHORT row, const WCHAR *want) {
    static WCHAR got[96];
    unsigned n = 0;
    while (want[n])
        n++;
    COORD c = {0, row};
    DWORD r = 0;
    zero(got, sizeof got);
    ReadConsoleOutputCharacterW(cout_, got, n + 1, c, &r);
    for (unsigned i = 0; i < n; i++)
        if (got[i] != want[i])
            return 0;
    return got[n] == L' ';
}

// ------------------------------------------------------------ checks

static void check_exports(void) {
    int missing = 0;
    for (unsigned i = 0; i < N_(names_); i++) {
        for (int o = 0; o < 2; o++)
            if (!fo_(names_[i], o)) {
                out("exports: missing ");
                out(o ? "_o_" : "");
                out(names_[i]);
                nl();
                missing++;
            }
    }
    if (missing)
        fail_("exports", "missing", missing, 0);
    else
        ok_("exports");
}

static void check_kbhit_getch(void) {
    const char *n = "kbhit-getch";
    int good = 1;
    DWORD m0 = mode_in();
    FlushConsoleInputBuffer(cin_);
    ci_v kbhit = F_(ci_v, "_kbhit");
    ci_v getch = F_(ci_v, "_getch");
    good &= eq_(n, "kbhit-before", kbhit(), 0);
    type("k");
    good &= eq_(n, "kbhit-after", kbhit(), 1);
    at_(2);
    good &= eq_(n, "getch", getch(), 'k');
    good &= eq_(n, "no-echo", row_is_(2, L""), 1);
    good &= eq_(n, "mode", mode_in(), m0);
    // Records that give nothing are dropped: a Shift key down and a key up.
    FlushConsoleInputBuffer(cin_);
    INPUT_RECORD ir[2];
    DWORD w = 0;
    key_(&ir[0], 1, VK_SHIFT, 0x2a, 0, SHIFT_PRESSED);
    key_(&ir[1], 0, 'Q', 0x10, 'q', 0);
    WriteConsoleInputW(cin_, ir, 2, &w);
    good &= eq_(n, "kbhit-nothing", kbhit(), 0);
    good &= eq_(n, "kbhit-dropped", queued(), 0);
    // _getch skips them too.
    WriteConsoleInputW(cin_, ir, 2, &w);
    type("q");
    good &= eq_(n, "getch-skips", getch(), 'q');
    FlushConsoleInputBuffer(cin_);
    if (good)
        ok_(n);
}

static void check_pipe_stdin(void) {
    const char *n = "pipe-stdin-getch";
    HANDLE pr = 0, pw = 0, old = GetStdHandle(STD_INPUT_HANDLE);
    DWORD w = 0, avail = 0;
    CreatePipe(&pr, &pw, 0, 0);
    WriteFile(pw, "p", 1, &w, 0);
    SetStdHandle(STD_INPUT_HANDLE, pr);
    type("c");
    int good = eq_(n, "getch", F_(ci_v, "_getch")(), 'c');
    PeekNamedPipe(pr, 0, 0, 0, &avail, 0);
    good &= eq_(n, "pipe-left", avail, 1);
    SetStdHandle(STD_INPUT_HANDLE, old);
    CloseHandle(pr);
    CloseHandle(pw);
    if (good)
        ok_(n);
}

static void check_echo(void) {
    const char *n = "getche-echo";
    int good = 1;
    at_(4);
    type("m");
    good &= eq_(n, "getche", F_(ci_v, "_getche")(), 'm');
    good &= eq_(n, "screen", row_is_(4, L"m"), 1);
    at_(4);
    type("w");
    good &= eq_(n, "getwche", F_(cw_v, "_getwche")(), 'w');
    good &= eq_(n, "screen-w", row_is_(4, L"w"), 1);
    // A pushed-back character is not echoed.
    at_(4);
    F_(ci_i, "_ungetch")('z');
    good &= eq_(n, "getche-pushback", F_(ci_v, "_getche")(), 'z');
    good &= eq_(n, "screen-pushback", row_is_(4, L""), 1);
    if (good)
        ok_(n);
}

static void check_pushback(void) {
    const char *n = "pushback";
    int good = 1;
    ci_i ungetch = F_(ci_i, "_ungetch");
    cw_w ungetwch = F_(cw_w, "_ungetwch");
    ci_v getch = F_(ci_v, "_getch");
    cw_v getwch = F_(cw_v, "_getwch");
    ci_v kbhit = F_(ci_v, "_kbhit");
    FlushConsoleInputBuffer(cin_);
    // r1 conio-ungetch-u, -kbhit-pushback, -getch-pushback.
    good &= eq_(n, "ungetch-u", ungetch('u'), 'u');
    good &= eq_(n, "kbhit-pushback", kbhit(), 1);
    type("#");
    good &= eq_(n, "getch-pushback", getch(), 'u');
    good &= eq_(n, "getch-after", getch(), '#');
    // r1 -ungetch-v, -w, -getch-after-two.
    good &= eq_(n, "ungetch-v", ungetch('v'), 118);
    good &= eq_(n, "ungetch-w", ungetch('w'), 119);
    good &= eq_(n, "after-two-1", getch(), 'v');
    good &= eq_(n, "after-two-2", getch(), 'w');
    // r2 ungetch-depth-ungetch-push first-eof=4, -order.
    int first_eof = 0;
    for (int i = 0; i < 20; i++) {
        int r = ungetch('A' + i);
        if (r == EOF && !first_eof)
            first_eof = i + 1;
        else if (r != EOF && r != 'A' + i)
            good &= eq_(n, "ungetch-ret", r, 'A' + i);
    }
    good &= eq_(n, "ungetch-first-eof", first_eof, 4);
    type("#");
    good &= eq_(n, "order-1", getch(), 'A');
    good &= eq_(n, "order-2", getch(), 'B');
    good &= eq_(n, "order-3", getch(), 'C');
    good &= eq_(n, "order-4", getch(), '#');
    // r2 ungetwch-push first-eof=2, -order.
    first_eof = 0;
    for (int i = 0; i < 20; i++) {
        unsigned short r = ungetwch((unsigned short)('A' + i));
        if (r == WEOF && !first_eof)
            first_eof = i + 1;
    }
    good &= eq_(n, "ungetwch-first-eof", first_eof, 2);
    type("#");
    good &= eq_(n, "worder-1", getwch(), 'A');
    good &= eq_(n, "worder-2", getwch(), '#');
    // Separate buffers.
    good &= eq_(n, "sep-ungetch", ungetch('x'), 'x');
    good &= eq_(n, "sep-ungetwch", ungetwch('y'), 'y');
    good &= eq_(n, "sep-getwch", getwch(), 'y');
    good &= eq_(n, "sep-getch", getch(), 'x');
    // EOF is not pushed.
    good &= eq_(n, "ungetch-eof", ungetch(EOF), EOF);
    good &= eq_(n, "ungetwch-weof", ungetwch(WEOF), WEOF);
    good &= eq_(n, "kbhit-empty", kbhit(), 0);
    if (good)
        ok_(n);
}

static void check_code_pages(void) {
    const char *n = "e-acute";
    int good = 1;
    UINT cp0 = GetConsoleCP();
    DWORD m0 = mode_in();
    ci_v getch = F_(ci_v, "_getch");
    type("\xe9");
    good &= eq_(n, "getwch", F_(cw_v, "_getwch")(), 0xe9);
    SetConsoleCP(437);
    type("\xe9");
    good &= eq_(n, "getch-437", getch(), 0x82);
    SetConsoleCP(65001);
    type("\xe9");
    good &= eq_(n, "getch-65001-1", getch(), 0xc3);
    good &= eq_(n, "getch-65001-2", getch(), 0xa9);
    type("\xe9");
    good &= eq_(n, "getwch-65001", F_(cw_v, "_getwch")(), 0xe9);
    SetConsoleCP(cp0);
    good &= eq_(n, "mode", mode_in(), m0);
    if (good)
        ok_(n);
}

static void check_extended(void) {
    const char *n = "extended";
    int good = 1;
    ci_v getch = F_(ci_v, "_getch");
    cw_v getwch = F_(cw_v, "_getwch");
    FlushConsoleInputBuffer(cin_);
    // r1 conio-getch-arrow, -f1.
    press(VK_UP, 0x48, 0, ENHANCED_KEY);
    good &= eq_(n, "kbhit-up", F_(ci_v, "_kbhit")(), 1);
    good &= eq_(n, "up-1", getch(), 0xe0);
    good &= eq_(n, "up-2", getch(), 0x48);
    press(VK_F1, 0x3b, 0, 0);
    good &= eq_(n, "f1-1", getch(), 0x00);
    good &= eq_(n, "f1-2", getch(), 0x3b);
    press(VK_UP, 0x48, 0, ENHANCED_KEY);
    good &= eq_(n, "wup-1", getwch(), 0xe0);
    good &= eq_(n, "wup-2", getwch(), 0x48);
    press(VK_F1, 0x3b, 0, LEFT_ALT_PRESSED);
    good &= eq_(n, "alt-f1-1", getch(), 0x00);
    good &= eq_(n, "alt-f1-2", getch(), 0x68);
    press(VK_HOME, 0x47, 0, ENHANCED_KEY | LEFT_CTRL_PRESSED);
    good &= eq_(n, "ctrl-home-1", getch(), 0xe0);
    good &= eq_(n, "ctrl-home-2", getch(), 0x77);
    press(VK_F1, 0x3b, 0, SHIFT_PRESSED);
    good &= eq_(n, "shift-f1-1", getch(), 0x00);
    good &= eq_(n, "shift-f1-2", getch(), 0x54);
    // The e form does not echo an extended key.
    at_(4);
    press(VK_UP, 0x48, 0, ENHANCED_KEY);
    good &= eq_(n, "getche-up-1", F_(ci_v, "_getche")(), 0xe0);
    good &= eq_(n, "getche-up-2", F_(ci_v, "_getche")(), 0x48);
    good &= eq_(n, "getche-screen", row_is_(4, L""), 1);
    FlushConsoleInputBuffer(cin_);
    if (good)
        ok_(n);
}

static void check_output(void) {
    const char *n = "output";
    int good = 1;
    at_(6);
    for (int o = 0; o < 2; o++) {
        good &= eq_(n, "putch", ((ci_i)(void *)fo_("_putch", o))('P'), 80);
        good &= eq_(n, "putch_nolock", ((ci_i)(void *)fo_("_putch_nolock", o))('P'), 80);
    }
    for (int o = 0; o < 2; o++) {
        good &= eq_(n, "putwch", ((cw_w)(void *)fo_("_putwch", o))(0xe9), 233);
        good &= eq_(n, "putwch_nolock", ((cw_w)(void *)fo_("_putwch_nolock", o))(0xe9), 233);
    }
    for (int o = 0; o < 2; o++)
        good &= eq_(n, "cputs", ((ci_s)(void *)fo_("_cputs", o))("cs"), 0);
    for (int o = 0; o < 2; o++)
        good &= eq_(n, "cputws", ((ci_ws)(void *)fo_("_cputws", o))(L"cw"), 0);
    good &= eq_(n, "screen", row_is_(6, L"PPPP\u00e9\u00e9\u00e9\u00e9cscscwcw"), 1);
    at_(7);
    static const char *const nv[] = {"__conio_common_vcprintf", "__conio_common_vcprintf_s"};
    for (unsigned i = 0; i < N_(nv); i++)
        for (int o = 0; o < 2; o++)
            good &= eq_(n, nv[i], vcall_(fo_(nv[i], o), "%d-%s", 42, "ab"), 5);
    for (int o = 0; o < 2; o++)
        good &= eq_(n, "vcprintf_p", vcall_(fo_("__conio_common_vcprintf_p", o), "%2$s-%1$d", 42, "ab"), 5);
    good &= eq_(n, "screen-printf", row_is_(7, L"42-ab42-ab42-ab42-abab-42ab-42"), 1);
    at_(8);
    static const char *const wv[] = {"__conio_common_vcwprintf", "__conio_common_vcwprintf_s"};
    for (unsigned i = 0; i < N_(wv); i++)
        for (int o = 0; o < 2; o++)
            good &= eq_(n, wv[i], vcall_(fo_(wv[i], o), L"%d-%ls\u00e9", 7, L"cd"), 5);
    for (int o = 0; o < 2; o++)
        good &= eq_(n, "vcwprintf_p", vcall_(fo_("__conio_common_vcwprintf_p", o), L"%2$ls-%1$d", 7, L"cd"), 4);
    good &= eq_(n, "screen-wprintf", row_is_(8, L"7-cd\u00e97-cd\u00e97-cd\u00e97-cd\u00e9cd-7cd-7"), 1);
    // Narrow output is in the CRT locale's code page: under ".UTF-8" a
    // character's bytes may come in separate _putch calls.
    typedef char *(__cdecl * setlocale_f)(int, const char *);
    setlocale_f setloc = F_(setlocale_f, "setlocale");
    at_(9);
    if (eq_(n, "setlocale-utf8", setloc(0, ".UTF-8") != 0, 1)) {
        good &= eq_(n, "putch-lead", F_(ci_i, "_putch")(0xc3), 0xc3);
        good &= eq_(n, "putch-trail", F_(ci_i, "_putch")(0xa9), 0xa9);
        good &= eq_(n, "cputs-utf8", F_(ci_s, "_cputs")("\xc3\xa9!"), 0);
        good &= eq_(n, "vcprintf-utf8", vcall_(fn_("__conio_common_vcprintf"), "%s", "\xc3\xa9"), 2);
        good &= eq_(n, "screen-utf8", row_is_(9, L"éé!é"), 1);
        setloc(0, "C");
    } else
        good = 0;
    // _kbhit with nothing queued (r1 putter-_kbhit 0).
    FlushConsoleInputBuffer(cin_);
    for (int o = 0; o < 2; o++)
        good &= eq_(n, "kbhit", ((ci_v)(void *)fo_("_kbhit", o))(), 0);
    if (good)
        ok_(n);
}

static void check_scanf(void) {
    const char *n = "vcscanf";
    int good = 1;
    DWORD m0 = mode_in();
    for (int o = 0; o < 2; o++) {
        at_(10);
        type("12 34\r");
        int a = -1, b = -1;
        good &= eq_(n, "ret", vcall_(fo_("__conio_common_vcscanf", o), "%d %d", &a, &b), 2);
        good &= eq_(n, "a", a, 12);
        good &= eq_(n, "b", b, 34);
        good &= eq_(n, "echo", row_is_(10, L"12 34"), 1);
        FlushConsoleInputBuffer(cin_);
        type("#");
        // r1 vcscanf left=0xd,#: the terminator was pushed back.
        good &= eq_(n, "left-1", F_(ci_v, "_getch")(), 0x0d);
        good &= eq_(n, "left-2", F_(ci_v, "_getch")(), '#');
    }
    for (int o = 0; o < 2; o++) {
        type("56 78\r");
        int a = -1, b = -1;
        good &= eq_(n, "wret", vcall_(fo_("__conio_common_vcwscanf", o), L"%d %d", &a, &b), 2);
        good &= eq_(n, "wa", a, 56);
        good &= eq_(n, "wb", b, 78);
        good &= eq_(n, "wleft", F_(cw_v, "_getwch")(), 0x0d);
    }
    good &= eq_(n, "mode", mode_in(), m0);
    FlushConsoleInputBuffer(cin_);
    if (good)
        ok_(n);
}

static char lb_[72];
static WCHAR lw_[72];

/// _cgets_s (or _cgetws_s when `w`) of `size` into lb_/lw_, filled with
/// 'Z' first, under the watchdog; the count in *cnt; -2 if it blocked.
static int cg_(int w, int o, size_t size, size_t *cnt) {
    for (int i = 0; i < 72; i++) {
        lb_[i] = 'Z';
        lw_[i] = 'Z';
    }
    *cnt = 99;
    guard_(2000);
    int e = ((cgets_s_f)(void *)fo_(w ? "_cgetws_s" : "_cgets_s", o))(w ? (void *)lw_ : (void *)lb_, size, cnt);
    if (!unguard_())
        return -2;
    return e;
}

/// The text cg_ left equals `want` (count, units, terminator)?
static int text_is_(int w, size_t cnt, const char *want) {
    size_t k = 0;
    while (want[k])
        k++;
    if (cnt != k)
        return 0;
    for (size_t i = 0; i < k; i++)
        if ((w ? lw_[i] : (unsigned char)lb_[i]) != (unsigned char)want[i])
            return 0;
    return (w ? lw_[k] : lb_[k]) == 0;
}

/// A line read that must return `want` at once (or after typed input).
static int line_(const char *n, const char *what, int w, size_t size, const char *want) {
    size_t cnt = 0;
    int e = cg_(w, 0, size, &cnt);
    if (e == -2)
        return eq_(n, what, 0, 1);  // blocked
    if (e != 0 || !text_is_(w, cnt, want)) {
        out(n);
        out(": text ");
        out(what);
        out(" n=");
        dec((long long)cnt);
        out(" '");
        for (size_t i = 0; i < cnt && i < 64; i++) {
            char c[2] = {w ? (char)lw_[i] : lb_[i], 0};
            out(c);
        }
        out("' want '");
        out(want);
        out("'\n");
        return eq_(n, what, e == 0 ? 1 : e, 0);
    }
    return 1;
}

static void check_lines(void) {
    const char *n = "cgets-r1";
    int good = 1;
    DWORD m0 = mode_in();
    FlushConsoleInputBuffer(cin_);
    // r1: cgets-s into 4, the rest, the lone line feed, "#".
    type("abcdefg\r");
    good &= line_(n, "cgets-s-4", 0, 4, "abc");
    good &= eq_(n, "cgets-s-4-buf3", lb_[3], 0);
    type("#\r");
    good &= line_(n, "left-0", 0, 64, "defg");
    good &= line_(n, "left-1", 0, 64, "");
    good &= line_(n, "left-2", 0, 64, "#");
    // r1 cgetws-s: the lone line feed, only element 0 cleared.
    type("uvwxyz\r");
    size_t cnt = 0;
    good &= eq_(n, "cgetws-s-4", cg_(1, 0, 4, &cnt), 0);
    good &= eq_(n, "cgetws-s-4-n", (long long)cnt, 0);
    good &= eq_(n, "cgetws-s-4-buf", lw_[0] == 0 && lw_[1] == 'Z', 1);
    type("#\r");
    good &= line_(n, "wleft-0", 0, 64, "uvwxyz");
    good &= line_(n, "wleft-1", 0, 64, "");
    good &= line_(n, "wleft-2", 0, 64, "#");
    good &= eq_(n, "mode", mode_in(), m0);
    // The lone line feed after "#".
    good &= line_(n, "settle", 0, 64, "");
    FlushConsoleInputBuffer(cin_);
    if (good)
        ok_(n);

    // r3 cgets-sizes 2 to 8, both functions.
    for (int w = 0; w < 2; w++) {
        n = w ? "cgetws-sizes" : "cgets-sizes";
        good = 1;
        for (size_t k = 1; k <= 8; k++) {
            static char want[8];
            for (size_t i = 0; i + 1 < k; i++)
                want[i] = (char)('a' + i);
            want[k - 1] = 0;
            if (k == 1 && !w)
                continue;  // at the end (it leaves UCRT's handle a remainder)
            FlushConsoleInputBuffer(cin_);
            type("abcdefg\r");
            if (k == 1) {
                // r3 cgetws-s-1-call: nothing read, all 16 records queued.
                good &= eq_(n, "size-1", cg_(1, 0, 1, &cnt), 0);
                good &= eq_(n, "size-1-n", (long long)cnt, 0);
                good &= eq_(n, "size-1-buf", lw_[0], 0);
                good &= eq_(n, "size-1-records", queued(), 16);
                type("#\r");
                good &= line_(n, "size-1-left-0", 0, 64, "abcdefg");
                good &= line_(n, "size-1-left-1", 0, 64, "");
                good &= line_(n, "size-1-left-2", 0, 64, "#");
                good &= line_(n, "size-1-settle", 0, 64, "");
                continue;
            }
            good &= line_(n, "call", w, k, want);
            good &= eq_(n, "records", queued(), 1);
            type("#\r");
            if (k < 8)
                good &= line_(n, "left-0", 0, 64, &"abcdefg"[k - 1]);
            else
                good &= line_(n, "left-0", 0, 64, "");
            good &= line_(n, "left-1", 0, 64, "");
            good &= line_(n, "left-2", 0, 64, "#");
            good &= line_(n, "settle", 0, 64, "");
        }
        if (good)
            ok_(n);
    }

    // The _o_ forms and the legacy forms.
    n = "cgets-forms";
    good = 1;
    FlushConsoleInputBuffer(cin_);
    for (int o = 0; o < 2; o++) {
        for (int w = 0; w < 2; w++) {
            type("hij\r");
            good &= eq_(n, "o-call", cg_(w, o, 8, &cnt), 0);
            good &= eq_(n, "o-text", text_is_(w, cnt, "hij"), 1);
            good &= line_(n, "o-settle", 0, 64, "");
        }
    }
    static char legacy[16];
    static WCHAR wlegacy[16];
    for (int o = 0; o < 2; o++) {
        type("abcdefg\r");
        legacy[0] = 4;
        char *r = ((cgets_f)(void *)fo_("_cgets", o))(legacy);
        good &= eq_(n, "cgets-ret", r == legacy + 2, 1);
        good &= eq_(n, "cgets-len", legacy[1], 3);
        good &= eq_(n, "cgets-text", legacy[2] == 'a' && legacy[4] == 'c' && legacy[5] == 0, 1);
        good &= line_(n, "cgets-rest", 0, 64, "defg");
        good &= line_(n, "cgets-settle", 0, 64, "");
        type("abcdefg\r");
        wlegacy[0] = 4;
        WCHAR *wr = ((cgets_f)(void *)fo_("_cgetws", o))(wlegacy);
        good &= eq_(n, "cgetws-ret", wr == wlegacy + 2, 1);
        good &= eq_(n, "cgetws-len", wlegacy[1], 3);
        good &= eq_(n, "cgetws-text", wlegacy[2] == 'a' && wlegacy[4] == 'c' && wlegacy[5] == 0, 1);
        good &= line_(n, "cgetws-rest", 0, 64, "defg");
        good &= line_(n, "cgetws-settle", 0, 64, "");
    }
    if (good)
        ok_(n);
}

static void check_invalid(void) {
    const char *n = "invalid";
    int good = 1;
    size_t cnt = 7;
    cgets_s_f cg = F_(cgets_s_f, "_cgets_s");
    cgets_s_f ocg = F_(cgets_s_f, "_o__cgets_s");
    errno_f err = F_(errno_f, "_errno");
    iph_n_ = 0;
    good &= eq_(n, "null-buf", cg(0, 4, &cnt), EINVAL);
    good &= eq_(n, "null-buf-iph", iph_n_, 1);
    good &= eq_(n, "size-0", cg(lb_, 0, &cnt), EINVAL);
    lb_[0] = 'Z';
    good &= eq_(n, "null-count", cg(lb_, 4, 0), EINVAL);
    good &= eq_(n, "null-count-cleared", lb_[0], 0);
    good &= eq_(n, "iph-3", iph_n_, 3);
    good &= eq_(n, "errno", *err(), EINVAL);
    good &= eq_(n, "wnull-buf", F_(cgets_s_f, "_cgetws_s")(0, 4, &cnt), EINVAL);
    good &= eq_(n, "cputs-null", F_(ci_s, "_cputs")(0), -1);
    good &= eq_(n, "cputws-null", F_(ci_ws, "_cputws")(0), -1);
    good &= eq_(n, "cgets-null", F_(cgets_f, "_cgets")(0) == 0, 1);
    good &= eq_(n, "vcprintf-null", vcall_(fn_("__conio_common_vcprintf"), 0), -1);
    good &= eq_(n, "vcscanf-null", vcall_(fn_("__conio_common_vcscanf"), 0), EOF);
    good &= eq_(n, "iph-9", iph_n_, 9);
    // The _o_ forms report in the OS CRT state: its default handler
    // returns, and the application's handler is not called (D154).
    good &= eq_(n, "o-null-buf", ocg(0, 4, &cnt), EINVAL);
    good &= eq_(n, "o-cputs-null", F_(ci_s, "_o__cputs")(0), -1);
    good &= eq_(n, "o-iph", iph_n_, 9);
    if (good)
        ok_(n);
}

static void check_getters(void) {
    static const struct {
        const char *name;
        int wide;
    } g[] = {{"_getch", 0},         {"_getche", 0},         {"_getwch", 1},        {"_getwche", 1},
             {"_getch_nolock", 0},  {"_getche_nolock", 0},  {"_getwch_nolock", 1}, {"_getwche_nolock", 1},
             {"_o__getch", 0},      {"_o__getche", 0},      {"_o__getwch", 1},     {"_o__getwche", 1},
             {"_o__getch_nolock", 0}, {"_o__getche_nolock", 0}, {"_o__getwch_nolock", 1}, {"_o__getwche_nolock", 1}};
    const char *n = "getters";
    int good = 1;
    DWORD m0 = mode_in();
    for (unsigned i = 0; i < N_(g); i++) {
        FARPROC f = fn_(g[i].name);
        if (!f)
            continue;
        type("g");
        unsigned v = g[i].wide ? ((cw_v)(void *)f)() : (unsigned)((ci_v)(void *)f)();
        good &= eq_(n, g[i].name, v, 'g');
        good &= eq_(n, "mode", mode_in(), m0);
    }
    static const struct {
        const char *name;
        int wide;
    } u[] = {{"_ungetch", 0},      {"_ungetch_nolock", 0},      {"_o__ungetch", 0},     {"_o__ungetch_nolock", 0},
             {"_ungetwch", 1},     {"_ungetwch_nolock", 1},     {"_o__ungetwch", 1},    {"_o__ungetwch_nolock", 1}};
    for (unsigned i = 0; i < N_(u); i++) {
        FARPROC f = fn_(u[i].name);
        if (!f)
            continue;
        unsigned c = 'a' + i;
        unsigned v = u[i].wide ? ((cw_w)(void *)f)((unsigned short)c) : (unsigned)((ci_i)(void *)f)((int)c);
        good &= eq_(n, u[i].name, v, c);
        type("#");
        unsigned back = u[i].wide ? F_(cw_v, "_getwch")() : (unsigned)F_(ci_v, "_getch")();
        good &= eq_(n, u[i].name, back, c);
        unsigned hash = u[i].wide ? F_(cw_v, "_getwch")() : (unsigned)F_(ci_v, "_getch")();
        good &= eq_(n, u[i].name, hash, '#');
    }
    FlushConsoleInputBuffer(cin_);
    if (good)
        ok_(n);
}

static void check_beep(void) {
    const char *n = "beep";
    int good = 1;
    for (int o = 0; o < 2; o++) {
        ULONGLONG t0 = GetTickCount64();
        ((beep_f)(void *)fo_("_beep", o))(440, 100);
        ULONGLONG dt = GetTickCount64() - t0;
        good &= eq_(n, "waited", dt >= 80, 1);
    }
    if (good)
        ok_(n);
}

/// Last: _cgets_s of size 1 (r3 cgets-s-1-call). What Windows returns
/// after it depends on UCRT's internal buffer and is not compared (D660).
static void check_cgets_size_1(void) {
    const char *n = "cgets-size-1";
    int good = 1;
    FlushConsoleInputBuffer(cin_);
    type("abcdefg\r");
    iph_n_ = 0;
    size_t cnt = 0;
    good &= eq_(n, "ret", cg_(0, 0, 1, &cnt), 0);
    good &= eq_(n, "n", (long long)cnt, 0);
    good &= eq_(n, "buf", lb_[0], 0);
    good &= eq_(n, "iph", iph_n_, 1);
    good &= eq_(n, "records", queued(), 1);
    if (good)
        ok_(n);
}

// ------------------------------------------------------------ no console

static int nocons_main(void) {
    int bad = 0;
    bad += F_(ci_v, "_getch")() != EOF;
    bad += F_(ci_v, "_getche")() != EOF;
    bad += F_(cw_v, "_getwch")() != WEOF;
    bad += F_(cw_v, "_getwche")() != WEOF;
    bad += F_(ci_v, "_kbhit")() != 0;
    bad += F_(ci_i, "_putch")('x') != EOF;
    bad += F_(cw_w, "_putwch")('x') != WEOF;
    bad += F_(ci_s, "_cputs")("x") != -1;
    bad += F_(ci_ws, "_cputws")(L"x") != -1;
    bad += vcall_(fn_("__conio_common_vcprintf"), "x%d", 1) != -1;
    size_t cnt = 9;
    bad += F_(cgets_s_f, "_cgets_s")(lb_, 8, &cnt) == 0;
    bad += cnt != 0;
    // Pushback still works without a console.
    bad += F_(ci_i, "_ungetch")('q') != 'q';
    bad += F_(ci_v, "_kbhit")() != 1;
    bad += F_(ci_v, "_getch")() != 'q';
    return bad;
}

static void check_nocons(void) {
    const char *n = "no-console";
    static WCHAR path[MAX_PATH + 16], cmd[MAX_PATH + 32];
    DWORD k = GetModuleFileNameW(0, path, MAX_PATH);
    path[k] = 0;
    int c = 0;
    cmd[c++] = '"';
    for (DWORD i = 0; i < k; i++)
        cmd[c++] = path[i];
    const WCHAR *tail = L"\" nocons";
    while (*tail)
        cmd[c++] = *tail++;
    cmd[c] = 0;
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    if (!CreateProcessW(path, cmd, 0, 0, FALSE, DETACHED_PROCESS, 0, 0, &si, &pi)) {
        fail_(n, "create", GetLastError(), 0);
        return;
    }
    DWORD code = 99;
    WaitForSingleObject(pi.hProcess, 30000);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    if (eq_(n, "child-failures", code, 0))
        ok_(n);
}

static int is_nocons_child(void) {
    const WCHAR *c = GetCommandLineW();
    const WCHAR *t = L"nocons";
    for (; *c; c++) {
        int i = 0;
        while (t[i] && c[i] == t[i])
            i++;
        if (!t[i])
            return 1;
    }
    return 0;
}

void entry(void) {
    so_ = GetStdHandle(STD_OUTPUT_HANDLE);
    ucrt_ = LoadLibraryW(L"ucrtbase.dll");
    if (!ucrt_) {
        out("m9 conio: fail (no ucrtbase)\n");
        ExitProcess(1);
    }
    if (is_nocons_child())
        ExitProcess((UINT)nocons_main());
    F_(set_iph_f, "_set_invalid_parameter_handler")(iph_);
    FreeConsole();
    if (!AllocConsole()) {
        out("m9 conio: fail (AllocConsole)\n");
        ExitProcess(1);
    }
    cin_ = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING,
                       0, 0);
    cout_ = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0,
                        OPEN_EXISTING, 0, 0);
    wd_ev_ = CreateEventW(0, TRUE, FALSE, 0);
    check_exports();
    check_kbhit_getch();
    check_pipe_stdin();
    check_echo();
    check_pushback();
    check_code_pages();
    check_extended();
    check_output();
    check_scanf();
    check_lines();
    check_invalid();
    check_getters();
    check_beep();
    check_cgets_size_1();
    check_nocons();
    out(failures_ ? "m9 conio: fail\n" : "m9 conio: pass\n");
    ExitProcess((UINT)failures_);
}
