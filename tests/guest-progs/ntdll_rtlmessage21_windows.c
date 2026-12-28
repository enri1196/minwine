// level: crt
//
// M8b Task 21 phase 4 (D183, D49): the NT message functions where the
// oracle cannot speak. Self-checking; exits 1 on a failure.
// - D187 native wrapping (boundary equality, long-word splitting), literal
//   unsupported conversion letters and optional returned length.
// - RtlLoadString: native run r2 of m9_mui_probe (M9 Task 41 slice 3, D668
//   item 3) shows an empty entry succeeding with length 0, a language name
//   choosing the language and the language name output filled; flag 1
//   succeeds, any other is refused (native run A35, D1428).
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include "../fixtures/task21/string_fixture.h"

typedef LONG(NTAPI *format_fn)(const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, va_list *, WCHAR *, ULONG, ULONG *);
typedef LONG(NTAPI *load_fn)(PVOID, ULONG, PCWSTR, ULONG, PCWSTR *, PUSHORT, PWSTR, PULONG);
static int failed;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    failed |= !ok;
}

static format_fn F;

static int formats(const WCHAR *msg, ULONG width, const WCHAR *want) {
    WCHAR buf[128];
    ULONG ret = 0;
    LONG st = F(msg, width, 0, 0, 1, NULL, buf, sizeof buf, &ret);
    return st == 0 && lstrcmpW(buf, want) == 0 && ret == 2 * (lstrlenW(want) + 1);
}

int main(void) {
    HMODULE n = GetModuleHandleA("ntdll.dll");
    F = (format_fn)GetProcAddress(n, "RtlFormatMessage");
    load_fn L = (load_fn)GetProcAddress(n, "RtlLoadString");
    check("RtlFormatMessage and RtlLoadString exported", F && L);
    if (!F || !L) return 1;

    check("width 7: lines broken at a space", formats(L"aaa bbb ccc", 7, L"aaa\r\nbbb\r\nccc"));
    check("Windows width 5: a longer word splits", formats(L"aaa bbb ccc ddddddd e", 5, L"aaa\r\nbbb\r\nccc\r\nddddd\r\ndd e"));
    check("width 5: source line breaks are spaces, %n is kept", formats(L"ab\r\ncd ef%ngh", 5, L"ab\r\ncd\r\nef\r\ngh"));
    check("width 20: a short message is unchanged", formats(L"one two", 20, L"one two"));

    WCHAR buf[32];
    check("NULL returned length is allowed", F(L"abc", 0, 0, 0, 1, NULL, buf, sizeof buf, NULL) == 0 && lstrcmpW(buf, L"abc") == 0);
    ULONG_PTR one[] = {1};
    ULONG ret = 0;
    check("Windows floating-point insert emits the letter",
          F(L"%1!f!", 0, 0, 0, 1, (va_list *)one, buf, sizeof buf, &ret) == 0 && lstrcmpW(buf, L"f") == 0 && ret == 4);

    check("generate the string-table DLL", sf_write(L"C:\\work\\string-fixture.dll"));
    HMODULE m = LoadLibraryW(L"C:\\work\\string-fixture.dll");
    check("load it", m != 0);
    if (!m) return 1;
    PCWSTR s = 0;
    USHORT len = 0;
    check("string 1", L(m, 1, NULL, 0, &s, &len, NULL, NULL) == 0 && len == 5 && memcmp(s, L"Hello", 10) == 0);
    check("string 3", L(m, 3, NULL, 0, &s, &len, NULL, NULL) == 0 && len == 6 && memcmp(s, L"World!", 12) == 0);
    check("string 17, second block", L(m, 17, NULL, 0, &s, &len, NULL, NULL) == 0 && len == 9 && memcmp(s, L"seventeen", 18) == 0);
    check("length optional", L(m, 1, NULL, 0, &s, NULL, NULL, NULL) == 0 && memcmp(s, L"Hello", 10) == 0);
    check("the string is in the image", (ULONG_PTR)s > (ULONG_PTR)m && (ULONG_PTR)s < (ULONG_PTR)m + 0x2000);
    check("empty entry: success, length 0", L(m, 2, NULL, 0, &s, &len, NULL, NULL) == 0 && len == 0);
    check("missing block: STATUS_RESOURCE_NAME_NOT_FOUND", L(m, 40, NULL, 0, &s, &len, NULL, NULL) == (LONG)0xC000008B);
    check("NULL string pointer: STATUS_INVALID_PARAMETER", L(m, 1, NULL, 0, NULL, &len, NULL, NULL) == (LONG)0xC000000D);
    check("a language: en-US", L(m, 1, L"en-US", 0, &s, &len, NULL, NULL) == 0 && len == 5 && memcmp(s, L"Hello", 10) == 0);
    check("flag 1", L(m, 1, NULL, 1, &s, &len, NULL, NULL) == 0 && len == 5);
    check("flag 2: STATUS_INVALID_PARAMETER", L(m, 1, NULL, 2, &s, &len, NULL, NULL) == (LONG)0xC000000D);
    WCHAR lang[16];
    ULONG lang_len = 16;
    check("language name output: en-US", L(m, 1, NULL, 0, &s, &len, lang, &lang_len) == 0 && lang_len == 6 &&
                                             lstrcmpW(lang, L"en-US") == 0);
    FreeLibrary(m);
    DeleteFileW(L"C:\\work\\string-fixture.dll");
    return failed;
}
