// level: crt
//
// M8b Task 21 phase 4 (D183): ntdll's undocumented RtlFormatMessage and
// RtlFormatMessageEx, found with GetProcAddress. FormatMessage's text rules
// (Learn) and the NT interface the oracle exposes: sizes and the returned
// length in bytes with the terminator, STATUS_BUFFER_OVERFLOW (80000005)
// and STATUS_INVALID_PARAMETER (c000000d). Unverified on Windows. Line
// wrapping at a width and RtlLoadString are in ntdll_rtlmessage21_windows.
#include <stdarg.h>
#include <stdio.h>
#include <windows.h>

typedef LONG(NTAPI *format_fn)(const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, va_list *, WCHAR *, ULONG, ULONG *);
typedef LONG(NTAPI *format_ex_fn)(const WCHAR *, ULONG, BOOLEAN, BOOLEAN, BOOLEAN, va_list *, WCHAR *, ULONG,
                                  ULONG *, ULONG);
static format_fn F;
static format_ex_fn FX;

static void show(const char *what, LONG st, const WCHAR *buf, ULONG ret) {
    printf("%s: status %08lx length %lu [", what, (unsigned long)st, (unsigned long)ret);
    if (st == 0)
        for (const WCHAR *p = buf; *p; p++) {
            if (*p == '\r') printf("\\r");
            else if (*p == '\n') printf("\\n");
            else if (*p == '\t') printf("\\t");
            else printf(*p < 128 ? "%c" : "\\u%04x", *p);
        }
    printf("]\n");
}

static void arr(const char *what, const WCHAR *f, ULONG width, BOOLEAN ignore, BOOLEAN ansi, ULONG_PTR *a,
                ULONG size) {
    WCHAR buf[256];
    ULONG ret = 12345;
    LONG st = F(f, width, ignore, ansi, a != 0, (va_list *)a, buf, size, &ret);
    show(what, st, buf, ret);
}

static void va(const char *what, const WCHAR *f, ...) {
    WCHAR buf[256];
    ULONG ret = 12345;
    va_list ap;
    va_start(ap, f);
    LONG st = F(f, 0, 0, 0, 0, &ap, buf, sizeof buf, &ret);
    va_end(ap);
    show(what, st, buf, ret);
}

int main(void) {
    HMODULE n = GetModuleHandleA("ntdll.dll");
    F = (format_fn)GetProcAddress(n, "RtlFormatMessage");
    FX = (format_ex_fn)GetProcAddress(n, "RtlFormatMessageEx");
    printf("found: %d %d\n", F != 0, FX != 0);
    if (!F || !FX) return 1;
    ULONG_PTR a[] = {(ULONG_PTR)L"one", 42, (ULONG_PTR)"ansi", 300, 0x41};
    arr("plain", L"hello", 0, 0, 0, NULL, 512);
    arr("default insert", L"<%1>", 0, 0, 0, a, 512);
    arr("printf inserts", L"<%2!d!> <%2!04x!> <%1!-6s!|> <%4!5.4u!> <%4!-5d!|>", 0, 0, 0, a, 512);
    arr("sizes", L"<%4!hd!> <%4!lu!> <%4!I64u!> <%4!+d!> <%4!#x!> <%4!X!> <%4!o!> <%4!p!>", 0, 0, 0, a, 512);
    arr("strings", L"<%3!hs!> <%1!ls!> <%1!ws!> <%1!.0s!> <%1!5s!> <%1!-020.10ls!|>", 0, 0, 0, a, 512);
    arr("character", L"<%5!c!> <%5!C!>", 0, 0, 0, a, 512);
    arr("ANSI arguments", L"<%3> <%1!S!> <%5!c!>", 0, 0, 1, a, 512);
    ULONG_PTR null_arg[] = {0};
    arr("NULL string", L"<%1>", 0, 0, 0, null_arg, 512);
    arr("escapes", L"a%%b%nc%td%rz%.%!%\\ e%0rest", 0, 0, 0, a, 512);
    arr("other character after %", L"a%qb", 0, 0, 0, a, 512);
    arr("%0 in the middle", L"ab%0cd", 0, 0, 0, a, 512);
    arr("%n at the end", L"line%n", 0, 0, 0, a, 512);
    arr("ignore inserts", L"<%1> <%2!d!> %n", 0, 1, 0, a, 512);
    arr("ignore inserts without arguments", L"<%1>", 0, 1, 0, NULL, 512);
    arr("inserts without arguments", L"<%1>", 0, 0, 0, NULL, 512);
    arr("trailing %", L"abc%", 0, 0, 0, a, 512);
    arr("unterminated !", L"<%1!d>", 0, 0, 0, a, 512);
    arr("width 0 keeps line breaks", L"a\r\nb\nc\rd", 0, 0, 0, a, 512);
    arr("width 0 CR CR LF", L"a\r\r\nb", 0, 0, 0, a, 512);
    arr("width ff joins lines", L"a\r\nb\nc %n d", 0xff, 0, 0, a, 512);
    arr("width ff keeps tabs", L"a\tb", 0xff, 0, 0, a, 512);
    // Learn's FormatMessage examples: * widths and precisions.
    ULONG_PTR learn[] = {4, 2, (ULONG_PTR)L"Bill", (ULONG_PTR)L"Bob", 6, (ULONG_PTR)L"Bill"};
    arr("Learn's argument array", L"%1!*.*s! %4 %5!*s!", 0, 0, 0, learn, 512);
    va("Learn's va_list", L"%1!*.*s! %3 %4!*s!", 4, 2, L"Bill", L"Bob", 6, L"Bill");
    va("va_list repeated", L"%1 %2 %1", L"Bill", L"Bob");
    va("va_list out of order", L"%2 %1", L"a", L"b");
    va("va_list numbers", L"<%1> <%2!d!> <%1>", L"x", 5);
    // Buffer sizes in bytes.
    arr("size exact", L"abc", 0, 0, 0, a, 8);
    arr("size odd", L"abc", 0, 0, 0, a, 9);
    arr("size one short", L"abc", 0, 0, 0, a, 7);
    arr("size 0", L"abc", 0, 0, 0, a, 0);
    {
        WCHAR buf[8] = {0x2a, 0x2a, 0x2a, 0x2a, 0x2a, 0x2a, 0x2a, 0x2a};
        ULONG ret = 77;
        LONG st = F(L"abcdef", 0, 0, 0, 1, (va_list *)a, buf, 6, &ret);
        printf("overflow writes what fits: %08lx %04x %04x %04x %04x length %lu\n", (unsigned long)st, buf[0],
               buf[1], buf[2], buf[3], (unsigned long)ret);
        ret = 0;
        st = FX(L"x%1y", 0, 0, 0, 1, (va_list *)a, buf, sizeof buf, &ret, 0);
        show("Ex flags 0", st, buf, ret);
        st = FX(L"x%1y", 0, 0, 0, 1, (va_list *)a, buf, sizeof buf, &ret, 1);
        show("Ex flags 1", st, buf, ret);
        st = FX(L"x%1y", 0, 0, 0, 1, (va_list *)a, buf, sizeof buf, &ret, 0xffffffff);
        show("Ex flags ffffffff", st, buf, ret);
    }
    return 0;
}
