// level: crt
//
// M11 (D1328): msvcrt's console functions on a console without a window that
// the program makes itself (FreeConsole, AllocConsole; D655): it types with
// WriteConsoleInputW and reads the screen with ReadConsoleOutputCharacterW. The
// rules are Learn's and those Windows showed for ucrtbase's functions of the
// same names (D656, D658, D660); that msvcrt.dll has them too is inferred. A
// second process, without a console, shows that each function fails. The
// program prints how many checks it made and those that failed (self-checking,
// tests/conformance/m11_b_p19a_console). _beep only waits: it makes no sound.
#define MORE \
    X(int, _cprintf, (S, ...)) X(int, _vcprintf, (S, va_list)) \
    X(int, _cprintf_l, (S, _locale_t, ...)) X(int, _vcprintf_l, (S, _locale_t, va_list)) \
    X(int, _cprintf_p, (S, ...)) X(int, _vcprintf_p, (S, va_list)) \
    X(int, _cprintf_p_l, (S, _locale_t, ...)) X(int, _vcprintf_p_l, (S, _locale_t, va_list)) \
    X(int, _cwprintf, (W, ...)) X(int, _vcwprintf, (W, va_list)) \
    X(int, _cwprintf_l, (W, _locale_t, ...)) X(int, _vcwprintf_l, (W, _locale_t, va_list)) \
    X(int, _cwprintf_p, (W, ...)) X(int, _vcwprintf_p, (W, va_list)) \
    X(int, _cwprintf_p_l, (W, _locale_t, ...)) X(int, _vcwprintf_p_l, (W, _locale_t, va_list)) \
    X(int, _cscanf, (S, ...)) \
    X(int, _cscanf_l, (S, _locale_t, ...)) \
    X(int, _cscanf_s, (S, ...)) \
    X(int, _cscanf_s_l, (S, _locale_t, ...)) \
    X(int, _cwscanf, (W, ...)) \
    X(int, _cwscanf_l, (W, _locale_t, ...)) \
    X(int, _cwscanf_s, (W, ...)) \
    X(int, _cwscanf_s_l, (W, _locale_t, ...)) \
    X(int, _getch, (void)) X(int, _getche, (void)) X(wint_t, _getwch, (void)) X(wint_t, _getwche, (void)) \
    X(int, _ungetch, (int)) X(wint_t, _ungetwch, (wint_t)) X(int, _kbhit, (void)) \
    X(int, _putch, (int)) X(wint_t, _putwch, (wchar_t)) X(int, _cputs, (S)) X(int, _cputws, (W)) \
    X(char *, _cgets, (char *)) X(wchar_t *, _cgetws, (wchar_t *)) X(void, _beep, (unsigned, unsigned)) \
    X(int, puts, (S))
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

#define V(name, params, call) \
    static int v_##name params { \
        va_list ap; \
        va_start(ap, f); \
        int r = p_##name call; \
        va_end(ap); \
        return r; \
    }
V(_vcprintf, (S f, ...), (f, ap))
V(_vcprintf_l, (S f, ...), (f, NULL, ap))
V(_vcprintf_p, (S f, ...), (f, ap))
V(_vcprintf_p_l, (S f, ...), (f, NULL, ap))
V(_vcwprintf, (W f, ...), (f, ap))
V(_vcwprintf_l, (W f, ...), (f, NULL, ap))
V(_vcwprintf_p, (W f, ...), (f, ap))
V(_vcwprintf_p_l, (W f, ...), (f, NULL, ap))

static HANDLE in, out;
static wchar_t w[16];
static char b[16];

static void press(WORD key, wchar_t c) {
    INPUT_RECORD r[2] = {0};
    DWORD n;
    for (int i = 0; i < 2; i++) {
        r[i].EventType = KEY_EVENT;
        r[i].Event.KeyEvent.bKeyDown = !i;
        r[i].Event.KeyEvent.wRepeatCount = 1;
        r[i].Event.KeyEvent.wVirtualKeyCode = key;
        r[i].Event.KeyEvent.wVirtualScanCode = key == VK_F1 ? 0x3b : 0;
        r[i].Event.KeyEvent.uChar.UnicodeChar = c;
    }
    WriteConsoleInputW(in, r, 2, &n);
}
static void type(const char *s) {
    for (; *s; s++) press(*s == '\r' ? VK_RETURN : *s >= 'a' && *s <= 'z' ? *s - 32 : *s, *s);
}

// An empty line at the top of the screen, and whether it is `want` now.
static void clean(void) {
    COORD top = {0, 0};
    DWORD n;
    FillConsoleOutputCharacterW(out, L' ', 160, top, &n);
    SetConsoleCursorPosition(out, top);
}
static int shows(const wchar_t *want) {
    COORD top = {0, 0};
    wchar_t got[40];
    DWORD n = 0;
    size_t len = wcslen(want);
    ReadConsoleOutputCharacterW(out, got, (DWORD)len + 1, top, &n);
    return n == len + 1 && !wcsncmp(got, want, len) && got[len] == L' ';
}

#define PRINTS(call, want, name) { \
        clean(); \
        IS(call, 5, name); \
        IS(shows(want), 1, name " on the screen"); \
    }
// A character given back by a wide function is for the wide functions (D656).
#define SCANS(next, call, got, want, name) { \
        int i = 0; \
        FILL(b), FILL(w); \
        type("12 ab\r"); \
        IS(call, 2, name); \
        IS(i, 12, name ", the number"); \
        SAME(got, want, name ", the word"); \
        IS(next(), '\r', name " leaves the character after"); \
        FlushConsoleInputBuffer(in); \
    }

static void keys(void) {
    FlushConsoleInputBuffer(in);
    IS(p__kbhit(), 0, "_kbhit, no key");
    type("k");
    IS(p__kbhit() != 0, 1, "_kbhit");
    clean();
    IS(p__getch(), 'k', "_getch");
    IS(shows(L""), 1, "_getch does not echo");
    type("m");
    IS(p__getche(), 'm', "_getche");
    IS(shows(L"m"), 1, "_getche echoes");
    clean();
    press(0, 0x3b1);
    IS(p__getwch(), 0x3b1, "_getwch");
    IS(shows(L""), 1, "_getwch does not echo");
    press(0, 0x3b2);
    IS(p__getwche(), 0x3b2, "_getwche");
    IS(shows(L"\x3b2"), 1, "_getwche echoes");
    // "When reading a function key or an arrow key, each function must be called
    // twice; the first call returns 0 or 0xE0, and the second the key code."
    press(VK_F1, 0);
    IS(p__getch(), 0, "_getch, F1");
    IS(p__getch(), 0x3b, "_getch, F1's code");
    // "_ungetch pushes c back ... causing c to be the next character read by
    // _getch or _getche."
    IS(p__ungetch('u'), 'u', "_ungetch");
    IS(p__kbhit() != 0, 1, "_kbhit after _ungetch");
    type("t");
    IS(p__getch(), 'u', "_getch after _ungetch");
    IS(p__getch(), 't', "then the key");
    IS(p__ungetch(EOF), EOF, "_ungetch of EOF");
    // Its low byte (run 52106714478, which hung after these two).
    IS(p__ungetwch(0x3b3), 0xb3, "_ungetwch");
    IS(p__getwch(), 0xb3, "_getwch after _ungetwch");
    IS(p__ungetwch(WEOF), WEOF, "_ungetwch of WEOF");
}

static void output(void) {
    clean();
    IS(p__putch('p'), 'p', "_putch");
    IS(p__putwch(0x3b4), 0x3b4, "_putwch");
    IS(p__cputs("str"), 0, "_cputs");
    IS(p__cputws(L"w\x3b5"), 0, "_cputws");
    IS(shows(L"p\x3b4strw\x3b5"), 1, "the characters on the screen");
    // "_cputs": "A newline ... isn't appended", and "\n" is not "\r\n".
    FAILS(p__cputs(NULL), -1, "EINVAL", "_cputs, no string");
    FAILS(p__cputws(NULL), -1, "EINVAL", "_cputws, no string");
    // stdout is another matter, even when it is a file.
    clean();
    p_freopen("NUL", "w", STD(1));
    p_puts("no");
    IS(p__cputs("yes"), 0, "_cputs, stdout redirected");
    IS(shows(L"yes"), 1, "_cputs, stdout redirected");
}

static void lines(void) {
    // "_cgets": the first element is the size, the second gets the count.
    FILL(b), b[0] = 10;
    type("line\r");
    IS(p__cgets(b) == b + 2, 1, "_cgets");
    IS(b[1], 4, "_cgets, the count");
    SAME(b + 2, "line", "_cgets, the text");
    // The line's own line feed is left, and is an empty line for the next read
    // (D660 item 2).
    b[0] = 10;
    IS(p__cgets(b) == b + 2 && !b[1], 1, "_cgets, the line feed left");
    FILL(w), w[0] = 10;
    type("wide\r");
    IS(p__cgetws(w) == w + 2, 1, "_cgetws");
    IS(w[1], 4, "_cgetws, the count");
    SAME(units(w + 2, 5), "wide\\0000", "_cgetws, the text");
    w[0] = 10;
    IS(p__cgetws(w) == w + 2 && !w[1], 1, "_cgetws, the line feed left");
    FAILS(p__cgets(NULL) == NULL, 1, "EINVAL", "_cgets, no buffer");
    FAILS(p__cgetws(NULL) == NULL, 1, "EINVAL", "_cgetws, no buffer");
    b[0] = 0;
    FAILS(p__cgets(b) == NULL, 1, "EINVAL", "_cgets, a size of 0");
}

static void formatted(void) {
    PRINTS(p__cprintf("%d=%s", 42, "ab"), L"42=ab", "_cprintf")
    PRINTS(v__vcprintf("%d=%s", 42, "ab"), L"42=ab", "_vcprintf")
    PRINTS(p__cprintf_l("%d=%s", NULL, 42, "ab"), L"42=ab", "_cprintf_l")
    PRINTS(v__vcprintf_l("%d=%s", 42, "ab"), L"42=ab", "_vcprintf_l")
    PRINTS(p__cprintf_p("%2$s=%1$d", 42, "ab"), L"ab=42", "_cprintf_p")
    PRINTS(v__vcprintf_p("%2$s=%1$d", 42, "ab"), L"ab=42", "_vcprintf_p")
    PRINTS(p__cprintf_p_l("%2$s=%1$d", NULL, 42, "ab"), L"ab=42", "_cprintf_p_l")
    PRINTS(v__vcprintf_p_l("%2$s=%1$d", 42, "ab"), L"ab=42", "_vcprintf_p_l")
    PRINTS(p__cwprintf(L"%d=%s", 42, L"ab"), L"42=ab", "_cwprintf")
    PRINTS(v__vcwprintf(L"%d=%s", 42, L"ab"), L"42=ab", "_vcwprintf")
    PRINTS(p__cwprintf_l(L"%d=%s", NULL, 42, L"ab"), L"42=ab", "_cwprintf_l")
    PRINTS(v__vcwprintf_l(L"%d=%s", 42, L"ab"), L"42=ab", "_vcwprintf_l")
    PRINTS(p__cwprintf_p(L"%2$s=%1$d", 42, L"ab"), L"ab=42", "_cwprintf_p")
    PRINTS(v__vcwprintf_p(L"%2$s=%1$d", 42, L"ab"), L"ab=42", "_vcwprintf_p")
    PRINTS(p__cwprintf_p_l(L"%2$s=%1$d", NULL, 42, L"ab"), L"ab=42", "_cwprintf_p_l")
    PRINTS(v__vcwprintf_p_l(L"%2$s=%1$d", 42, L"ab"), L"ab=42", "_vcwprintf_p_l")
    FAILS(p__cprintf(NULL), -1, "EINVAL", "_cprintf, no format");
    FAILS(p__cwprintf(NULL), -1, "EINVAL", "_cwprintf, no format");
    SCANS(p__getch, p__cscanf("%d %s", &i, b), bytes(b, 4), "ab\\00#", "_cscanf")
    SCANS(p__getch, p__cscanf_l("%d %s", NULL, &i, b), bytes(b, 4), "ab\\00#", "_cscanf_l")
    SCANS(p__getch, p__cscanf_s("%d %s", &i, b, 8u), bytes(b, 4), "ab\\00#", "_cscanf_s")
    SCANS(p__getch, p__cscanf_s_l("%d %s", NULL, &i, b, 8u), bytes(b, 4), "ab\\00#", "_cscanf_s_l")
    SCANS(p__getwch, p__cwscanf(L"%d %s", &i, w), units(w, 4), "ab\\0000\\2323", "_cwscanf")
    SCANS(p__getwch, p__cwscanf_l(L"%d %s", NULL, &i, w), units(w, 4), "ab\\0000\\2323", "_cwscanf_l")
    SCANS(p__getwch, p__cwscanf_s(L"%d %s", &i, w, 8u), units(w, 4), "ab\\0000\\2323", "_cwscanf_s")
    SCANS(p__getwch, p__cwscanf_s_l(L"%d %s", NULL, &i, w, 8u), units(w, 4), "ab\\0000\\2323", "_cwscanf_s_l")
    FAILS(p__cscanf(NULL), EOF, "EINVAL", "_cscanf, no format");
}

// In a process that has no console; its exit code is the number of mistakes.
static int without(void) {
    int bad = 0, i;
    bad += p__getch() != EOF;
    bad += p__getche() != EOF;
    bad += p__getwch() != WEOF;
    bad += p__getwche() != WEOF;
    bad += p__kbhit() != 0;
    bad += p__putch('x') != EOF;
    bad += p__putwch('x') != WEOF;
    bad += p__cputs("x") != -1;
    bad += p__cputws(L"x") != -1;
    bad += p__cprintf("x%d", 1) >= 0;
    bad += p__cwprintf(L"x%d", 1) >= 0;
    bad += p__cscanf("%d", &i) != EOF;
    b[0] = 8;
    bad += p__cgets(b) != NULL;
    bad += p__ungetch('q') != 'q';
    bad += p__getch() != 'q';
    return bad;
}

int main(int argc, char **argv) {
    if (argc > 1) {
        report = stderr;
        load();
        return missing ? 99 : without();
    }
    if (!begin(L"console")) return end(1);
    FreeConsole();
    if (!AllocConsole()) printf("no console: %lu\n", GetLastError()), failures++;
    in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    out = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    keys();
    output();
    lines();
    formatted();
    ULONGLONG t = GetTickCount64();
    p__beep(440, 100);
    t = GetTickCount64() - t;
    IS(t >= 80 && t < 5000, 1, "_beep waits as long as the tone would sound");

    wchar_t self[MAX_PATH], line[MAX_PATH + 8];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    swprintf(line, MAX_PATH + 8, L"\"%ls\" x", self);
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 98;
    if (CreateProcessW(self, line, NULL, NULL, FALSE, DETACHED_PROCESS, NULL, NULL, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, 20000);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hProcess), CloseHandle(pi.hThread);
    }
    IS(code, 0, "mistakes in a process without a console");
    printf("%d checks, %d failures\n", checks, failures);
    return end(failures != 0);
}
