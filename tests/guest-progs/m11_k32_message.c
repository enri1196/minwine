// level: crt
// rc: m11_k32_message.rc
//
// FormatMessageA and FormatMessageW with FORMAT_MESSAGE_FROM_HMODULE, over the
// message tables of m11_k32_message.rc, and FORMAT_MESSAGE_FROM_SYSTEM.
//
// Without an argument it prints what Learn documents and Wine gives alike
// (case m11_k32_message, a golden). With `selfcheck` it checks the system's
// texts itself (case m11_k32_message_selfcheck): they are Microsoft's
// documentation's (D1115), Wine has its own. The errors of the languages the
// system lacks are those of runs 51620172278 and 51756426351 (D1159, D1262).
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

#define FROM_TABLE FORMAT_MESSAGE_FROM_HMODULE
#define FROM_SYSTEM FORMAT_MESSAGE_FROM_SYSTEM
#define ARRAY FORMAT_MESSAGE_ARGUMENT_ARRAY
#define IGNORE_INSERTS FORMAT_MESSAGE_IGNORE_INSERTS

static void show(const char *what, DWORD n, const WCHAR *w) {
    printf("%s: ", what);
    if (n == 0) {
        printf("0, error %lu\n", GetLastError());
        return;
    }
    printf("%lu \"", n);
    for (DWORD i = 0; i < n; i++)
        if (w[i] >= 0x20 && w[i] < 0x7f)
            printf("%c", w[i]);
        else
            printf("<%x>", w[i]);
    printf("\"%s\n", w[n] ? " not terminated" : "");
}

static void wide(const char *what, DWORD flags, HMODULE from, DWORD id, DWORD lang, void *args) {
    WCHAR w[200];
    wmemset(w, 0x7a, 200);
    SetLastError(12345);
    show(what, FormatMessageW(flags, from, id, lang, w, 200, args), w);
}

static void ansi(const char *what, DWORD flags, HMODULE from, DWORD id, DWORD lang, void *args) {
    char a[200];
    WCHAR w[201] = {0};
    memset(a, 'z', 200);
    SetLastError(12345);
    DWORD n = FormatMessageA(flags, from, id, lang, a, 200, args);
    // The bytes as they are.
    for (int i = 0; i < 200; i++)
        w[i] = (unsigned char)a[i];
    show(what, n, w);
}

static DWORD va(DWORD flags, DWORD id, WCHAR *w, ...) {
    va_list list;
    va_start(list, w);
    DWORD n = FormatMessageW(flags, NULL, id, 0, w, 200, &list);
    va_end(list);
    return n;
}

static void tables(void) {
    HMODULE self = GetModuleHandleW(NULL);
    DWORD_PTR in[] = {(DWORD_PTR)L"World", (DWORD_PTR)-3, 7}, in_a[] = {(DWORD_PTR) "W\xf6rld", (DWORD_PTR)-3, 7};
    const DWORD en = MAKELANGID(LANG_ENGLISH, SUBLANG_ENGLISH_US), de = MAKELANGID(LANG_GERMAN, SUBLANG_GERMAN);
    wide("W, a message", FROM_TABLE, self, 1, 0, NULL);
    ansi("A, a message", FROM_TABLE, self, 1, 0, NULL);
    wide("the program's own table", FROM_TABLE, NULL, 1, 0, NULL);
    wide("in English", FROM_TABLE, self, 1, en, NULL);
    wide("in German", FROM_TABLE, self, 1, de, NULL);
    wide("one that German lacks", FROM_TABLE | IGNORE_INSERTS, self, 2, de, NULL);
    wide("W, inserts", FROM_TABLE | ARRAY, self, 2, 0, in);
    ansi("A, inserts", FROM_TABLE | ARRAY, self, 2, 0, in_a);
    wide("inserts ignored", FROM_TABLE | IGNORE_INSERTS, self, 2, 0, NULL);
    wide("inserts without arguments", FROM_TABLE, self, 2, 0, NULL);
    wide("without line breaks", FROM_TABLE | ARRAY | FORMAT_MESSAGE_MAX_WIDTH_MASK, self, 3, 0, in);
    wide("W, an ANSI entry", FROM_TABLE | ARRAY, self, 0x40000010, 0, in);
    ansi("A, an ANSI entry", FROM_TABLE | ARRAY, self, 0x40000010, 0, in_a);
    WCHAR w[200];
    show("a va_list", va(FROM_TABLE, 2, w, L"World", -3, 7), w);
    wide("no such message", FROM_TABLE, self, 99, 0, NULL);
    // 1812 if the module has no resources at all.
    SetLastError(12345);
    DWORD n = FormatMessageW(FROM_TABLE, GetModuleHandleW(L"ucrtbase.dll"), 1, 0, w, 200, NULL), e = GetLastError();
    printf("no table: %lu, its error %s\n", n,
           e == ERROR_RESOURCE_TYPE_NOT_FOUND || e == ERROR_RESOURCE_DATA_NOT_FOUND ? "yes" : "no");
    WCHAR *p = NULL;
    n = FormatMessageW(FROM_TABLE | FORMAT_MESSAGE_ALLOCATE_BUFFER, self, 1, 0, (WCHAR *)&p, 0, NULL);
    show("allocated", n, p);
    LocalFree(p);
    SetLastError(12345);
    show("a small buffer", FormatMessageW(FROM_TABLE, self, 1, 0, w, 5, NULL), w);
    // Without the module's message the system's, whatever its text.
    SetLastError(12345);
    n = FormatMessageW(FROM_TABLE | FROM_SYSTEM | IGNORE_INSERTS, self, ERROR_ACCESS_DENIED, 0, w, 200, NULL);
    printf("the system's after it: %s\n", n > 2 && w[n - 1] == '\n' ? "found" : "missing");
    n = FormatMessageW(FROM_TABLE | FROM_SYSTEM, self, 1, 0, w, 200, NULL);
    show("the module's before it", n, w);
    wide("in neither", FROM_TABLE | FROM_SYSTEM, self, 0x2abcdef0, 0, NULL);
    wide("no such system message", FROM_SYSTEM, NULL, 0x2abcdef0, 0, NULL);
}

static int fails;

static void text(DWORD id, DWORD lang, const WCHAR *want) {
    WCHAR w[600] = {0};
    char a[600] = {0}, want_a[600] = {0};
    DWORD n = FormatMessageW(FROM_SYSTEM | IGNORE_INSERTS, NULL, id, lang, w, 600, NULL);
    DWORD m = FormatMessageA(FROM_SYSTEM | IGNORE_INSERTS, NULL, id, lang, a, 600, NULL);
    WideCharToMultiByte(CP_ACP, 0, want, -1, want_a, 600, NULL, NULL);
    int ok = n == wcslen(want) && wcscmp(w, want) == 0 && m == strlen(want_a) && strcmp(a, want_a) == 0;
    printf("%lx: %s\n", id, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void failed(const char *what, DWORD flags, DWORD id, DWORD lang, DWORD error) {
    WCHAR w[600];
    SetLastError(12345);
    DWORD n = FormatMessageW(FROM_SYSTEM | flags, NULL, id, lang, w, 600, NULL), e = GetLastError();
    int ok = n == 0 && e == error;
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static int selfcheck(void) {
    const DWORD en = MAKELANGID(LANG_ENGLISH, SUBLANG_ENGLISH_US);
    text(ERROR_SUCCESS, 0, L"The operation completed successfully.\r\n");
    text(ERROR_FILE_NOT_FOUND, 0, L"The system cannot find the file specified.\r\n");
    text(ERROR_FILE_NOT_FOUND, en, L"The system cannot find the file specified.\r\n");
    text(ERROR_ACCESS_DENIED, MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT), L"Access is denied.\r\n");
    text(ERROR_BAD_EXE_FORMAT, 0, L"%1 is not a valid Win32 application.\r\n");
    text(E_NOINTERFACE, 0, L"No such interface supported\r\n");
    text(HRESULT_FROM_WIN32(ERROR_ACCESS_DENIED), 0, L"Access is denied.\r\n");
    failed("inserts without arguments", 0, ERROR_BAD_EXE_FORMAT, 0, ERROR_INVALID_PARAMETER);
    text(ERROR_ACCESS_DENIED, MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT), L"Access is denied.\r\n");
    failed("another language", 0, ERROR_ACCESS_DENIED, MAKELANGID(LANG_ITALIAN, SUBLANG_ITALIAN),
           ERROR_MUI_FILE_NOT_FOUND);
    failed("English of no country", 0, ERROR_ACCESS_DENIED, MAKELANGID(LANG_ENGLISH, SUBLANG_NEUTRAL),
           ERROR_MUI_FILE_NOT_FOUND);
    failed("British English", 0, ERROR_ACCESS_DENIED, MAKELANGID(LANG_ENGLISH, SUBLANG_ENGLISH_UK),
           ERROR_MUI_FILE_NOT_LOADED);
    failed("Australian English", 0, ERROR_ACCESS_DENIED, MAKELANGID(LANG_ENGLISH, SUBLANG_ENGLISH_AUS),
           ERROR_MUI_FILE_NOT_LOADED);
    failed("no language", 0, ERROR_ACCESS_DENIED, 0xffff, ERROR_INVALID_PARAMETER);
    failed("the last primary language", 0, ERROR_ACCESS_DENIED, 0x3ff, ERROR_INVALID_PARAMETER);
    failed("an unused language", 0, ERROR_ACCESS_DENIED, 0x3333, ERROR_INVALID_PARAMETER);
    failed("an NTSTATUS", 0, 0xc0000005, 0, ERROR_MR_MID_NOT_FOUND);
    printf("m11 k32 message: %s\n", fails ? "fail" : "pass");
    return fails;
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "selfcheck") == 0)
        return selfcheck();
    tables();
    return 0;
}
