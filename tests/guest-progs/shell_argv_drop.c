// level: crt
// link: shell32 user32
//
// M9 Task 46 (D435): the shell32 functions Chocolate Doom, Notepad++ and
// SumatraPDF import. The argument (the mode):
// - none: CommandLineToArgvW (Learn's backslash and quote rules, the
//   program name read without escapes, an empty line giving the module's
//   path, argv[argc] NULL, one LocalFree block) and the HDROP functions
//   over DROPFILES blocks this program builds (wide and ANSI names,
//   DragQueryPoint's client test, DragFinish);
// - `accept`: DragAcceptFiles on a message-only window, or a hidden one
//   under minwine, which needs a display there (no message-only windows
//   yet, D420);
// - `selfcheck`: what Learn documents and Wine 11.22 does otherwise:
//   DragQueryFileW into a short buffer returns the characters copied (Wine
//   returns the name's whole length).
// Relations only: no addresses or host paths.
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>

static void units(const WCHAR *s) {
    printf("[");
    for (; *s; s++) {
        if (*s >= 0x20 && *s < 0x7f && *s != '[' && *s != ']')
            printf("%c", (char)*s);
        else
            printf("<%04x>", *s);
    }
    printf("]");
}

static void argv_case(const WCHAR *line, const char *what) {
    int n = -1;
    SetLastError(0xdead);
    LPWSTR *v = CommandLineToArgvW(line, &n);
    printf("argv %s: ", what);
    if (!v) {
        printf("NULL error=%lu\n", GetLastError());
        return;
    }
    printf("argc=%d", n);
    for (int i = 0; i < n; i++) {
        printf(" ");
        units(v[i]);
    }
    printf(" end-null=%s inside-block=%s", v[n] == NULL ? "yes" : "no",
           (char *)v[0] > (char *)v && (char *)v[0] < (char *)v + LocalSize(v) ? "yes" : "no");
    printf(" freed=%s\n", LocalFree(v) == NULL ? "yes" : "no");
}

static void argv_tests(void) {
    argv_case(L"p \"abc\" d e", "learn-1");
    argv_case(L"p a\\\\b d\"e f\"g h", "learn-2");
    argv_case(L"p a\\\\\\\"b c d", "learn-3");
    argv_case(L"p a\\\\\\\\\"b c\" d e", "learn-4");
    argv_case(L"p a\"b\"\" c d", "doubled-quote-in-quotes");
    argv_case(L"\"C:\\a b\\x.exe\" 1 2", "quoted-name");
    argv_case(L"C:\\a\\x.exe 1", "plain-name");
    argv_case(L"a\\\"b c", "name-without-escapes");
    argv_case(L"\"a b\"c d", "name-ends-at-quote");
    argv_case(L" x", "leading-blank");
    argv_case(L"\"\"", "empty-quoted-name");
    argv_case(L"p\tq  ", "tabs-and-trailing-blanks");
    argv_case(L"p \"a\"\"b\"", "a-quote-b");
    argv_case(L"p \"\"\"\"", "four-quotes");
    argv_case(L"p \"\"\"\"\"", "five-quotes");
    argv_case(L"p \"\"\"\"\"\"", "six-quotes");
    argv_case(L"p a\"\"b", "empty-quotes-inside");
    argv_case(L"p \"\" \"\"", "empty-arguments");
    argv_case(L"p \"a b", "unterminated-quote");
    argv_case(L"p a\\\\", "trailing-backslashes");
    argv_case(L"p \\\\\\\"\"x\"", "escaped-quote-then-quote");
    int n = -1;
    LPWSTR *v = CommandLineToArgvW(L"", &n);
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    printf("argv empty-line: argc=%d module-path=%s end-null=%s\n", n, v && lstrcmpW(v[0], self) == 0 ? "yes" : "no",
           v && v[1] == NULL ? "yes" : "no");
    LocalFree(v);
    SetLastError(0xdead);
    v = CommandLineToArgvW(L"a b", NULL);
    printf("argv null-count: %s error=%lu\n", v ? "array" : "NULL", GetLastError());
}

static HDROP make_drop(const void *names, size_t bytes, BOOL wide, BOOL nc) {
    HGLOBAL h = GlobalAlloc(GHND, sizeof(DROPFILES) + bytes);
    DROPFILES *d = GlobalLock(h);
    d->pFiles = sizeof(DROPFILES);
    d->pt.x = 10;
    d->pt.y = -20;
    d->fNC = nc;
    d->fWide = wide;
    memcpy(d + 1, names, bytes);
    GlobalUnlock(h);
    return (HDROP)h;
}

static void query_all(HDROP h, const char *what) {
    UINT n = DragQueryFileW(h, 0xFFFFFFFF, NULL, 0);
    printf("drop %s: count=%u", what, n);
    for (UINT i = 0; i <= n; i++) {
        WCHAR buf[MAX_PATH];
        UINT need = DragQueryFileW(h, i, NULL, 0);
        memset(buf, 0x55, sizeof buf);
        UINT got = DragQueryFileW(h, i, buf, MAX_PATH);
        printf(" | %u: need=%u got=%u ", i, need, got);
        if (got)
            units(buf);
    }
    POINT pt = {0, 0};
    BOOL client = DragQueryPoint(h, &pt);
    printf(" | point=%ld,%ld client=%d\n", pt.x, pt.y, client);
}

static const WCHAR WIDE[] = L"C:\\a.txt\0C:\\dir\\b c.txt\0";
static const char ANSI[] = "C:\\x\xe9.txt\0D:\\y\0";

static void drop_tests(void) {
    HDROP w = make_drop(WIDE, sizeof WIDE, TRUE, FALSE);
    query_all(w, "wide");
    DragFinish(w);
    HDROP a = make_drop(ANSI, sizeof ANSI, FALSE, TRUE);
    query_all(a, "ansi-nonclient");
    DragFinish(a);
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

static void accept_tests(void) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m9drop";
    RegisterClassW(&wc);
    // A message-only window where there is one (Wine records the goldens
    // without a display), else a hidden top-level one (minwine, D420).
    HWND h = CreateWindowExW(0, L"m9drop", L"drop", 0, 0, 0, 100, 100, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    if (!h)
        h = CreateWindowExW(0, L"m9drop", L"drop", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, wc.hInstance, NULL);
    printf("window: %s\n", h ? "yes" : "no");
    printf("accept before: %d\n", (GetWindowLongW(h, GWL_EXSTYLE) & WS_EX_ACCEPTFILES) != 0);
    DragAcceptFiles(h, TRUE);
    printf("accept on: %d\n", (GetWindowLongW(h, GWL_EXSTYLE) & WS_EX_ACCEPTFILES) != 0);
    DragAcceptFiles(h, 2);
    printf("accept on again: %d\n", (GetWindowLongW(h, GWL_EXSTYLE) & WS_EX_ACCEPTFILES) != 0);
    DragAcceptFiles(h, FALSE);
    printf("accept off: %d\n", (GetWindowLongW(h, GWL_EXSTYLE) & WS_EX_ACCEPTFILES) != 0);
    SetWindowLongW(h, GWL_EXSTYLE, GetWindowLongW(h, GWL_EXSTYLE) | WS_EX_ACCEPTFILES | WS_EX_TOOLWINDOW);
    DragAcceptFiles(h, FALSE);
    LONG ex = GetWindowLongW(h, GWL_EXSTYLE);
    printf("accept off keeps others: accept=%d toolwindow=%d\n", (ex & WS_EX_ACCEPTFILES) != 0,
           (ex & WS_EX_TOOLWINDOW) != 0);
    DestroyWindow(h);
    SetLastError(0xdead);
    DragAcceptFiles(h, TRUE);
    printf("accept destroyed window: returned\n");
}

static int selfcheck(void) {
    int fails = 0;
    HDROP w = make_drop(WIDE, sizeof WIDE, TRUE, FALSE);
    WCHAR buf[8];
    memset(buf, 0x55, sizeof buf);
    UINT got = DragQueryFileW(w, 0, buf, 4);
    int ok = got == 3 && buf[0] == 'C' && buf[2] == '\\' && buf[3] == 0 && buf[4] == 0x5555;
    printf("short-buffer-wide: %s (got %u)\n", ok ? "ok" : "FAIL", got);
    fails += !ok;
    DragFinish(w);
    HDROP a = make_drop(ANSI, sizeof ANSI, FALSE, FALSE);
    memset(buf, 0x55, sizeof buf);
    got = DragQueryFileW(a, 0, buf, 6);
    ok = got == 5 && buf[4] == 0xe9 && buf[5] == 0 && buf[6] == 0x5555;
    printf("short-buffer-ansi: %s (got %u)\n", ok ? "ok" : "FAIL", got);
    fails += !ok;
    DragFinish(a);
    printf("shell selfcheck: %s\n", fails ? "fail" : "pass");
    return fails;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && strcmp(argv[1], "accept") == 0) {
        accept_tests();
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "selfcheck") == 0)
        return selfcheck();
    argv_tests();
    drop_tests();
    return 0;
}
