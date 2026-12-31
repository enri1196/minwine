// level: crt
// link: shlwapi
// cflags: -fms-extensions -Wno-format
//
// D1451, an observation (run B43): what Windows answers where kernelbase's last functions to
// be typed are not documented: FormatMessage, console calls with odd pointers and many
// handlers, user-specific values and the end of a key's values. The 32-bit program,
// m11_wow64_kernelbase_rest_probe.c, includes this file.
#include "edges.h"

#include <shlwapi.h>

#define BAD ((void *)nowhere)
#define ARRAY FORMAT_MESSAGE_ARGUMENT_ARRAY
#define STRING FORMAT_MESSAGE_FROM_STRING

static void text_w(const WCHAR *w, DWORD n) {
    printf(" \"");
    for (DWORD i = 0; i < n && i < 200; i++) w[i] >= 0x20 && w[i] < 0x7F ? printf("%c", w[i]) : printf("<%x>", w[i]);
    printf("\"");
}
static void text_a(const char *a, DWORD n) {
    printf(" \"");
    for (DWORD i = 0; i < n && i < 200; i++) a[i] >= 0x20 && a[i] < 0x7F ? printf("%c", a[i]) : printf("<%x>", (BYTE)a[i]);
    printf("\"");
}

static DWORD said_code, said_error;
static WCHAR out_w[70000];
static char out_a[70000];
// The two forms of one message, side by side: the A form's strings are bytes.
static DWORD form_w(DWORD flags, const void *from, DWORD size, void *args) {
    volatile DWORD n = 0;
    said_code = 0, wmemset(out_w, 'z', 300), SetLastError(777);
    FAULT_CODE(said_code, n = FormatMessageW(flags, from, 0, 0, out_w, size, args));
    said_error = GetLastError();
    return n;
}
static DWORD form_a(DWORD flags, const void *from, DWORD size, void *args) {
    volatile DWORD n = 0;
    said_code = 0, memset(out_a, 'z', 300), SetLastError(777);
    FAULT_CODE(said_code, n = FormatMessageA(flags, from, 0, 0, out_a, size, args));
    said_error = GetLastError();
    return n;
}
static void both(const char *format, DWORD flags, DWORD size, void *args_w, void *args_a) {
    WCHAR w[400];
    for (int i = 0; (w[i] = (BYTE)format[i]); i++) {}
    printf("[");
    text_a(format, (DWORD)strlen(format));
    printf("] %lx %lu:", flags & 0xFF, size);
    DWORD n = form_w(STRING | flags, w, size, args_w);
    printf(" W %lu e%lu x%lx", n, said_error, said_code), text_w(out_w, n + 1);
    n = form_a(STRING | flags, format, size, args_a);
    printf(" A %lu e%lu x%lx", n, said_error, said_code), text_a(out_a, n + 1), printf("\n");
}
static DWORD listed(int wide, const void *format, ...) {
    va_list list;
    va_start(list, format);
    const DWORD n = wide ? form_w(STRING, format, 300, &list) : form_a(STRING, format, 300, &list);
    va_end(list);
    return n;
}

static void f_specs(void) {
    static const char *const numbers[] = {
        "%1!p!", "%1!16p!", "%1!016p!", "%1!#p!", "%1!d! %2!d!", "%1!ld!", "%1!hd!", "%1!hhd!", "%1!I64d!", "%1!I64x! %2!x!", "%1!I32x!", "%1!Ix!", "%1!lld! %2!d!", "%1!zd!",
        "%1!#x!", "%1!#X!", "%1!#o!", "%1!+d!", "%1! d!", "%1!05d!|", "%1!-5d!|", "%1!.3d!", "%1!8.3d!", "%1!.0d!", "%1!*d! %3!d!", "%1!*d! %2!d!", "%1!*.*d! %4!d!", "%1!c!", "%1!C!",
        "%1!5c!", "%1!-5c!|", "%1!hc!", "%1!lc!", "%1!wc!", "%1!e!", "%1!f!", "%1!g!", "%1!a!", "%1!n!", "%1!q!", "%1!k!", "%1!%!", "%1!!", "%1!!!", "%1!5!", "%1!d", "%1!", "%1!%d!",
        "%1!dx!", "%1!xd!", "%3!d! %2!d! %1!d!", "%01!d!", "%10!d!", "%12!d!3", "%1!u!", "%1!i!", "%1!B!", "%1!Z!", "%1! 5d!", "%1!'5d!", "%1!300d!", "%1!12345678901234567890123456789012345d!"};
    DWORD_PTR values[] = {65, 7, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13};
    for (int i = 0; i < (int)(sizeof numbers / sizeof *numbers); i++) both(numbers[i], ARRAY, 300, values, values);
    static const char *const strings[] = {"%1", "%1!s!", "%1!S!", "%1!hs!", "%1!ls!", "%1!ws!", "%1!hS!", "%1!lS!", "%1!8s!|", "%1!-8s!|", "%1!.2s!|", "%1!8.2s!|", "%1!08s!|", "%1!0.2s!", "%1!tS!", "%1!s%!", "a%1b%2c", "%2%1"};
    // Bytes that are three units and three bytes that are characters: a wrong width shows, and ends.
    static const DWORD both_widths[] = {0x00620061, 0x00000063, 0, 0};
    DWORD_PTR same[] = {(DWORD_PTR)both_widths, (DWORD_PTR)both_widths, 0};
    for (int i = 0; i < (int)(sizeof strings / sizeof *strings); i++) both(strings[i], ARRAY, 300, same, same);
    DWORD_PTR none[] = {0, 0, 0};
    both("%1", ARRAY, 300, none, none), both("%1!S!", ARRAY, 300, none, none), both("%1!10s!|", ARRAY, 300, none, none), both("%1!.3s!|", ARRAY, 300, none, none);
    DWORD_PTR bad[] = {(DWORD_PTR)BAD, 0};
    both("%1", ARRAY, 300, bad, bad), both("%1!.0s!", ARRAY, 300, bad, bad);
    // The latin letter and what is not in the code page.
    DWORD_PTR latin[] = {(DWORD_PTR)L"\xE9\x416\x20AC", 0}, latin_a[] = {(DWORD_PTR) "\xE9\x80\x81", 0};
    both("\xE9 %1", ARRAY, 300, latin, latin_a);
    // Lists that a call walks.
    DWORD n;
#define LISTED(format, ...)                                                                                              \
    n = listed(1, L##format, __VA_ARGS__), printf("list [%s] W %lu e%lu", format, n, said_error), text_w(out_w, n + 1),  \
    n = listed(0, format, __VA_ARGS__), printf(" A %lu e%lu", n, said_error), text_a(out_a, n + 1), printf("\n")
    LISTED("%1!I64d! %2!d!", 0x100000002LL, 7, 8, 9);
    LISTED("%1!I64d! %3!d!", 0x100000002LL, 7, 8, 9);
    LISTED("%2!d! %1!I64x!", 0x100000002LL, 7, 8, 9);
    LISTED("%1!*d! %2!d! %3!d!", 5, 6, 7, 8, 9);
    LISTED("%1!*.*d! %2!d! %3!d!", 5, 3, 6, 7, 8, 9);
    LISTED("%2!d! %1!*d! %2!d!", 5, 6, 7, 8, 9);
    LISTED("%3!d! %1!d! %2!d!", 5, 6, 7, 8);
}

static void f_text(void) {
    static const char *const texts[] = {"", "%", "a%", "%%", "%.", "%!", "% x", "%t|", "%r|", "%b|", "%z", "%\xE9", "a%0b", "%0", "a%n b", "a%n", "%n%n", "a\nb", "a\r\nb", "a\rb", "a\n\rb", "a\n", "\n\n", "a\tb", "%1", "%99", "%-1", "%A"};
    for (int i = 0; i < (int)(sizeof texts / sizeof *texts); i++)
        both(texts[i], 0, 300, NULL, NULL), both(texts[i], FORMAT_MESSAGE_IGNORE_INSERTS, 300, NULL, NULL), both(texts[i], FORMAT_MESSAGE_IGNORE_INSERTS | 0xFF, 300, NULL, NULL);
    both("%1!d! %2!s!|%1!", FORMAT_MESSAGE_IGNORE_INSERTS, 300, NULL, NULL), both("%1!d", FORMAT_MESSAGE_IGNORE_INSERTS, 300, NULL, NULL);
    static const char lines[] = "one two three four%nfive six seven\r\neight nine-ten eleventwelvethirteen %1 %tx  y";
    DWORD_PTR in[] = {(DWORD_PTR)L"in sert ed", 0}, in_a[] = {(DWORD_PTR) "in sert ed", 0};
    static const DWORD widths[] = {0, 1, 2, 5, 10, 13, 20, 0xFE, 0xFF};
    for (int i = 0; i < 9; i++) both(lines, ARRAY | widths[i], 300, in, in_a);
    static const DWORD sizes[] = {0, 1, 3, 4, 5, 0x7FFF, 0x8000, 0x8001, 0xFFFF, 0x10000, 0x10001, 0x7FFFFFFF, 0xFFFFFFFF};
    for (int i = 0; i < 13; i++) both("abcd", 0, sizes[i], NULL, NULL);
    // A character of two bytes would need more room than one; here all have one.
    both("ab\xE9", 0, 4, NULL, NULL), both("ab\xE9", 0, 3, NULL, NULL);
}

static void f_edges(void) {
    static WCHAR w[70001];
    static char a[70001];
    static const DWORD lengths[] = {32000, 32765, 32766, 32767, 32768, 33000, 40000, 65534, 65535, 65536, 69990};
    for (int i = 0; i < 11; i++) {
        wmemset(w, 'x', lengths[i]), w[lengths[i]] = 0, memset(a, 'x', lengths[i]), a[lengths[i]] = 0;
        DWORD n = form_w(STRING, w, 70000, NULL);
        printf("long %lu: W %lu e%lu x%lx", lengths[i], n, said_error, said_code);
        n = form_a(STRING, a, 70000, NULL), printf(", A %lu e%lu x%lx", n, said_error, said_code);
        WCHAR *p = (WCHAR *)7;
        char *q = (char *)7;
        SetLastError(777), n = FormatMessageW(STRING | FORMAT_MESSAGE_ALLOCATE_BUFFER, w, 0, 0, (WCHAR *)&p, 0, NULL);
        printf(", allocated W %lu e%lu %s", n, GetLastError(), !p ? "NULL" : p == (WCHAR *)7 ? "as it was" : "there"), LocalFree(p == (WCHAR *)7 ? NULL : p);
        SetLastError(777), n = FormatMessageA(STRING | FORMAT_MESSAGE_ALLOCATE_BUFFER, a, 0, 0, (char *)&q, 0, NULL);
        printf(", A %lu e%lu %s\n", n, GetLastError(), !q ? "NULL" : q == (char *)7 ? "as it was" : "there"), LocalFree(q == (char *)7 ? NULL : q);
    }
    // What an allocated block is, and what its place gets.
    static const DWORD least[] = {0, 1, 3, 4, 100, 40000, 0x10000, 0x7FFFFFFF, 0xFFFFFFFF};
    for (int i = 0; i < 9; i++) {
        WCHAR *p = (WCHAR *)7;
        char *q = (char *)7;
        SetLastError(777);
        DWORD n = FormatMessageW(STRING | FORMAT_MESSAGE_ALLOCATE_BUFFER, L"abc", 0, 0, (WCHAR *)&p, least[i], NULL), e = GetLastError();
        printf("least %lx: W %lu e%lu, %ld bytes, flags %x", least[i], n, e, p > (WCHAR *)7 ? (long)LocalSize(p) : p ? -1 : 0, p > (WCHAR *)7 ? LocalFlags(p) : 0);
        SetLastError(777), n = FormatMessageA(STRING | FORMAT_MESSAGE_ALLOCATE_BUFFER, "abc", 0, 0, (char *)&q, least[i], NULL), e = GetLastError();
        printf(", A %lu e%lu, %ld bytes\n", n, e, q > (char *)7 ? (long)LocalSize(q) : q ? -1 : 0);
        LocalFree(p > (WCHAR *)7 ? p : NULL), LocalFree(q > (char *)7 ? q : NULL);
    }
#define PLACED(what, flags, from, id, args)                                                                                            \
    do {                                                                                                                               \
        WCHAR *p = (WCHAR *)7;                                                                                                         \
        char *q = (char *)7;                                                                                                           \
        DWORD c1 = 0, c2 = 0, e1, e2;                                                                                                  \
        volatile DWORD n1 = 0, n2 = 0;                                                                                                 \
        SetLastError(777);                                                                                                             \
        FAULT_CODE(c1, n1 = FormatMessageW(FORMAT_MESSAGE_ALLOCATE_BUFFER | (flags), (const void *)L##from, id, 0, (WCHAR *)&p, 0, args)); \
        e1 = GetLastError(), SetLastError(777);                                                                                        \
        FAULT_CODE(c2, n2 = FormatMessageA(FORMAT_MESSAGE_ALLOCATE_BUFFER | (flags), (const void *)from, id, 0, (char *)&q, 0, args));  \
        e2 = GetLastError();                                                                                                           \
        printf("%s: W %lu e%lu x%lx %s, A %lu e%lu x%lx %s\n", what, n1, e1, c1, !p ? "NULL" : p == (WCHAR *)7 ? "as it was" : "there", n2, e2, c2, \
               !q ? "NULL" : q == (char *)7 ? "as it was" : "there");                                                                  \
    } while (0)
    PLACED("an empty text", STRING, "", 0, NULL);
    PLACED("an insert without arguments", STRING, "%1", 0, NULL);
    PLACED("no source is named", 0, "abc", 0, NULL);
    PLACED("arguments that are nowhere", STRING, "%1", 0, BAD);
    PLACED("an array that is nowhere", STRING | ARRAY, "%1", 0, BAD);
    PLACED("two sources", STRING | FORMAT_MESSAGE_FROM_SYSTEM, "abc", 5, NULL);
    PLACED("three sources", STRING | FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_FROM_HMODULE, "abc", 5, NULL);
    PLACED("an unknown flag", STRING | 0x4000, "abc", 5, NULL);
    PLACED("a flag above", STRING | 0x80000000, "abc", 5, NULL);
    PLACED("a module that is none", FORMAT_MESSAGE_FROM_HMODULE, "abc", 5, NULL);
    PLACED("a system message that is none", FORMAT_MESSAGE_FROM_SYSTEM, "abc", 0x2abcdef0, NULL);
#define WHERE(what, call) SAY_NUMBER(what, call)
    WHERE("W, text NULL", FormatMessageW(STRING, NULL, 0, 0, out_w, 100, NULL));
    WHERE("A, text NULL", FormatMessageA(STRING, NULL, 0, 0, out_a, 100, NULL));
    WHERE("W, text nowhere", FormatMessageW(STRING, BAD, 0, 0, out_w, 100, NULL));
    WHERE("A, text nowhere", FormatMessageA(STRING, BAD, 0, 0, out_a, 100, NULL));
    WHERE("W, room NULL", FormatMessageW(STRING, L"abc", 0, 0, NULL, 100, NULL));
    WHERE("A, room NULL", FormatMessageA(STRING, "abc", 0, 0, NULL, 100, NULL));
    WHERE("W, room NULL, size 0", FormatMessageW(STRING, L"abc", 0, 0, NULL, 0, NULL));
    WHERE("W, room nowhere", FormatMessageW(STRING, L"abc", 0, 0, BAD, 100, NULL));
    WHERE("A, room nowhere", FormatMessageA(STRING, "abc", 0, 0, BAD, 100, NULL));
    WHERE("W, room nowhere, too small", FormatMessageW(STRING, L"abc", 0, 0, BAD, 2, NULL));
    WHERE("A, room nowhere, too small", FormatMessageA(STRING, "abc", 0, 0, BAD, 2, NULL));
    WHERE("W, place NULL", FormatMessageW(STRING | FORMAT_MESSAGE_ALLOCATE_BUFFER, L"abc", 0, 0, NULL, 0, NULL));
    WHERE("W, place nowhere", FormatMessageW(STRING | FORMAT_MESSAGE_ALLOCATE_BUFFER, L"abc", 0, 0, BAD, 0, NULL));
    WHERE("A, place nowhere", FormatMessageA(STRING | FORMAT_MESSAGE_ALLOCATE_BUFFER, "abc", 0, 0, BAD, 0, NULL));
    WHERE("W, module nowhere", FormatMessageW(FORMAT_MESSAGE_FROM_HMODULE, BAD, 1, 0, out_w, 100, NULL));
    // What is left in a room that is too small.
    DWORD n = form_w(STRING, L"abcdef", 4, NULL);
    printf("too small: W %lu e%lu", n, said_error), text_w(out_w, 6);
    n = form_a(STRING, "abcdef", 4, NULL), printf(" A %lu e%lu", n, said_error), text_a(out_a, 6), printf("\n");
}

// ---------------------------------------------------------------- the console
static HANDLE in, out;
static BOOL own_console(void) {
    FreeConsole();
    if (!AllocConsole()) return printf("no console: %lu\n", GetLastError()), FALSE;
    in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    out = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    return TRUE;
}
#define SPOTS(name, call_null, call_bad)      \
    do {                                      \
        SAY_NUMBER(name " NULL", call_null);  \
        SAY_NUMBER(name " nowhere", call_bad); \
    } while (0)
static BOOL WINAPI quiet(DWORD event) { return FALSE; }
static volatile LONG said_by;
static BOOL WINAPI yes_1(DWORD event) { return InterlockedOr(&said_by, 1 << event), FALSE; }
static BOOL WINAPI yes_2(DWORD event) { return InterlockedOr(&said_by, 0x100 << event), TRUE; }
static BOOL WINAPI leaves_itself(DWORD event) {
    InterlockedOr(&said_by, 0x10000);
    InterlockedOr(&said_by, SetConsoleCtrlHandler(leaves_itself, FALSE) ? 0x20000 : 0x40000);
    return FALSE;
}
static DWORD WINAPI pressed(void *p) {
    Sleep(500);
    INPUT_RECORD r[2] = {{KEY_EVENT}, {KEY_EVENT}};
    DWORD n;
    r[0].Event.KeyEvent.bKeyDown = TRUE, r[0].Event.KeyEvent.wRepeatCount = r[1].Event.KeyEvent.wRepeatCount = 1;
    r[0].Event.KeyEvent.wVirtualKeyCode = r[1].Event.KeyEvent.wVirtualKeyCode = VK_RETURN;
    r[0].Event.KeyEvent.uChar.UnicodeChar = r[1].Event.KeyEvent.uChar.UnicodeChar = '\r';
    WriteConsoleInputW(in, r, 2, &n);
    return 0;
}
static void c_console(void) {
    if (!own_console()) return;
    DWORD n = 0, mode = 0;
    COORD zero = {0, 0}, two = {2, 2};
    SMALL_RECT rect = {0, 0, 1, 1};
    CHAR_INFO cells[4] = {{{L'a'}, 7}, {{L'b'}, 7}, {{L'c'}, 7}, {{L'd'}, 7}};
    INPUT_RECORD record = {KEY_EVENT};
    WCHAR w[100];
    char a[100];
    SPOTS("GetConsoleMode", GetConsoleMode(in, NULL), GetConsoleMode(in, BAD));
    SPOTS("GetConsoleTitleW", GetConsoleTitleW(NULL, 10), GetConsoleTitleW(BAD, 10));
    SPOTS("GetConsoleTitleA", GetConsoleTitleA(NULL, 10), GetConsoleTitleA(BAD, 10));
    SPOTS("SetConsoleTitleW", SetConsoleTitleW(NULL), SetConsoleTitleW(BAD));
    SPOTS("SetConsoleTitleA", SetConsoleTitleA(NULL), SetConsoleTitleA(BAD));
    SPOTS("GetConsoleScreenBufferInfo", GetConsoleScreenBufferInfo(out, NULL), GetConsoleScreenBufferInfo(out, BAD));
    SPOTS("GetConsoleScreenBufferInfoEx", GetConsoleScreenBufferInfoEx(out, NULL), GetConsoleScreenBufferInfoEx(out, BAD));
    SPOTS("GetConsoleCursorInfo", GetConsoleCursorInfo(out, NULL), GetConsoleCursorInfo(out, BAD));
    SPOTS("SetConsoleCursorInfo", SetConsoleCursorInfo(out, NULL), SetConsoleCursorInfo(out, BAD));
    SPOTS("SetConsoleWindowInfo", SetConsoleWindowInfo(out, TRUE, NULL), SetConsoleWindowInfo(out, TRUE, BAD));
    SPOTS("WriteConsoleW", WriteConsoleW(out, NULL, 3, &n, NULL), WriteConsoleW(out, BAD, 3, &n, NULL));
    SPOTS("WriteConsoleW, count", WriteConsoleW(out, L"a", 1, NULL, NULL), WriteConsoleW(out, L"a", 1, BAD, NULL));
    SPOTS("WriteConsoleA", WriteConsoleA(out, NULL, 3, &n, NULL), WriteConsoleA(out, BAD, 3, &n, NULL));
    SPOTS("ReadConsoleOutputCharacterW", ReadConsoleOutputCharacterW(out, NULL, 3, zero, &n), ReadConsoleOutputCharacterW(out, BAD, 3, zero, &n));
    SPOTS("ReadConsoleOutputCharacterW, count", ReadConsoleOutputCharacterW(out, w, 3, zero, NULL), ReadConsoleOutputCharacterW(out, w, 3, zero, BAD));
    SPOTS("ReadConsoleOutputAttribute", ReadConsoleOutputAttribute(out, NULL, 3, zero, &n), ReadConsoleOutputAttribute(out, BAD, 3, zero, &n));
    SPOTS("WriteConsoleOutputCharacterW", WriteConsoleOutputCharacterW(out, NULL, 3, zero, &n), WriteConsoleOutputCharacterW(out, BAD, 3, zero, &n));
    SPOTS("WriteConsoleOutputCharacterW, count", WriteConsoleOutputCharacterW(out, L"abc", 3, zero, NULL), WriteConsoleOutputCharacterW(out, L"abc", 3, zero, BAD));
    SPOTS("WriteConsoleOutputAttribute", WriteConsoleOutputAttribute(out, NULL, 3, zero, &n), WriteConsoleOutputAttribute(out, BAD, 3, zero, &n));
    SPOTS("FillConsoleOutputCharacterW", FillConsoleOutputCharacterW(out, 'x', 3, zero, NULL), FillConsoleOutputCharacterW(out, 'x', 3, zero, BAD));
    SPOTS("ReadConsoleOutputW", ReadConsoleOutputW(out, NULL, two, zero, &rect), ReadConsoleOutputW(out, BAD, two, zero, &rect));
    SPOTS("ReadConsoleOutputW, region", ReadConsoleOutputW(out, cells, two, zero, NULL), ReadConsoleOutputW(out, cells, two, zero, BAD));
    rect = (SMALL_RECT){0, 0, 1, 1};
    SPOTS("WriteConsoleOutputW", WriteConsoleOutputW(out, NULL, two, zero, &rect), WriteConsoleOutputW(out, BAD, two, zero, &rect));
    SPOTS("WriteConsoleOutputW, region", WriteConsoleOutputW(out, cells, two, zero, NULL), WriteConsoleOutputW(out, cells, two, zero, BAD));
    rect = (SMALL_RECT){0, 0, 1, 1};
    SPOTS("ScrollConsoleScreenBufferW", ScrollConsoleScreenBufferW(out, NULL, NULL, two, cells), ScrollConsoleScreenBufferW(out, BAD, NULL, two, cells));
    SPOTS("ScrollConsoleScreenBufferW, clip", ScrollConsoleScreenBufferW(out, &rect, NULL, two, cells), ScrollConsoleScreenBufferW(out, &rect, BAD, two, cells));
    SPOTS("ScrollConsoleScreenBufferW, fill", ScrollConsoleScreenBufferW(out, &rect, NULL, two, NULL), ScrollConsoleScreenBufferW(out, &rect, NULL, two, BAD));
    FlushConsoleInputBuffer(in);
    SPOTS("PeekConsoleInputW", PeekConsoleInputW(in, NULL, 1, &n), PeekConsoleInputW(in, BAD, 1, &n));
    WriteConsoleInputW(in, &record, 1, &n);
    SPOTS("PeekConsoleInputW of one", PeekConsoleInputW(in, NULL, 1, &n), PeekConsoleInputW(in, BAD, 1, &n));
    SPOTS("PeekConsoleInputW, count", PeekConsoleInputW(in, &record, 1, NULL), PeekConsoleInputW(in, &record, 1, BAD));
    n = 77, GetNumberOfConsoleInputEvents(in, &n), printf("still there: %lu\n", n);
    SAY_NUMBER("ReadConsoleInputW nowhere", ReadConsoleInputW(in, BAD, 1, &n));
    n = 77, GetNumberOfConsoleInputEvents(in, &n), printf("still there: %lu\n", n);
    FlushConsoleInputBuffer(in);
    SPOTS("GetNumberOfConsoleInputEvents", GetNumberOfConsoleInputEvents(in, NULL), GetNumberOfConsoleInputEvents(in, BAD));
    SPOTS("WriteConsoleInputW", WriteConsoleInputW(in, NULL, 1, &n), WriteConsoleInputW(in, BAD, 1, &n));
    SPOTS("WriteConsoleInputW, count", WriteConsoleInputW(in, &record, 1, NULL), WriteConsoleInputW(in, &record, 1, BAD));
    FlushConsoleInputBuffer(in);
    SPOTS("GetConsoleProcessList", GetConsoleProcessList(NULL, 1), GetConsoleProcessList(BAD, 1));
    SAY_NUMBER("GetConsoleProcessList, 0", GetConsoleProcessList(&n, 0));
    HRESULT(WINAPI * create)(COORD, HANDLE, HANDLE, DWORD, void **) = (void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "CreatePseudoConsole");
    HANDLE r1, w1, r2, w2;
    CreatePipe(&r1, &w1, NULL, 0), CreatePipe(&r2, &w2, NULL, 0);
    COORD size = {80, 25};
    if (create) SPOTS("CreatePseudoConsole", create(size, r1, w2, 0, NULL), create(size, r1, w2, 0, BAD));
    // Reads of a line, with an odd control.
    SetConsoleMode(in, ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT);
    for (int i = 0; i < 6; i++) {
        CONSOLE_READCONSOLE_CONTROL c = {sizeof c, 0, 0, 77};
        static const char *const what[] = {"a control", "its length 0", "its length 1", "2 units before", "more units than room", "no buffer"};
        if (i == 1 || i == 2) c.nLength = i - 1;
        if (i == 3) c.nInitialChars = 2;
        if (i == 4) c.nInitialChars = 50;
        DWORD code = 0, e;
        volatile BOOL r = 0;
        wmemset(w, 'q', 20), n = 77;
        HANDLE t = CreateThread(NULL, 0, pressed, NULL, 0, NULL);
        SetLastError(777);
        FAULT_CODE(code, r = ReadConsoleW(in, i == 5 ? NULL : w, 10, &n, &c));
        e = GetLastError();
        WaitForSingleObject(t, 5000), CloseHandle(t);
        printf("ReadConsoleW, %s: %d e%lu x%lx, %lu units, state %lx,", what[i], r, r ? 0 : e, code, n, c.dwControlKeyState), text_w(w, 6), printf("\n");
        FlushConsoleInputBuffer(in);
    }
    SetConsoleTitleW(L"abcdef");
    for (DWORD i = 0; i < 9; i++) {
        memset(a, 'q', 10), wmemset(w, 'q', 10), SetLastError(777);
        n = GetConsoleTitleA(a, i), mode = GetLastError(), printf("title in %lu: A %lu e%lu", i, n, mode), text_a(a, 8);
        SetLastError(777), n = GetConsoleTitleW(w, i), mode = GetLastError(), printf(", W %lu e%lu", n, mode), text_w(w, 8), printf("\n");
    }
    // Handlers.
    int added = 0, gone = 0;
    for (int i = 0; i < 300; i++) added += SetConsoleCtrlHandler(quiet, TRUE);
    SetLastError(777);
    for (int i = 0; i < 300; i++) gone += SetConsoleCtrlHandler(quiet, FALSE);
    printf("of 300 handlers %d are added and %d removed\n", added, gone);
    SAY_NUMBER("one more removed", SetConsoleCtrlHandler(quiet, FALSE));
    SetConsoleCtrlHandler(yes_2, TRUE), SetConsoleCtrlHandler(yes_1, TRUE), SetConsoleCtrlHandler(leaves_itself, TRUE);
    SetConsoleCtrlHandler(NULL, FALSE);
    SAY_NUMBER("ctrl+break", GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0));
    Sleep(1000);
    printf("handlers said %lx\n", said_by), said_by = 0;
    SAY_NUMBER("ctrl+break", GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0));
    Sleep(1000);
    printf("handlers said %lx\n", said_by);
}

// ---------------------------------------------------------------- the registry
#define KEY L"Software\\m11 rest"
static void put(HKEY root, const WCHAR *name, DWORD kind, const void *data, DWORD size) {
    HKEY key;
    if (RegCreateKeyExW(root, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL)) return;
    RegSetValueExW(key, name, 0, kind, data, size);
    RegCloseKey(key);
}
static BOOL there(HKEY root) { return RegGetValueW(root, KEY, L"v", RRF_RT_ANY, NULL, NULL, NULL) == 0; }
static void clear(void) { RegDeleteTreeW(HKEY_CURRENT_USER, KEY), RegDeleteTreeW(HKEY_LOCAL_MACHINE, KEY); }
static void r_values(void) {
    static const WCHAR *const texts[] = {L"yes", L"no", L"true", L"false", L"TRUE", L"1", L"0", L"y", L"n", L"", L"perhaps", L"YES", L"noon", L"00", L"-1", L"2", L"01", L"10", L" 1", L"on", L"off"};
    for (int i = 0; i < (int)(sizeof texts / sizeof *texts); i++) {
        for (int kind = REG_SZ; kind <= REG_EXPAND_SZ; kind++) {
            clear(), put(HKEY_CURRENT_USER, L"v", kind, texts[i], (DWORD)(2 * wcslen(texts[i]) + 2));
            char a[20], key[40];
            wsprintfA(a, "v"), wsprintfA(key, "%ls", KEY);
            printf("%s \"%ls\": W %x %x %x, A %x %x %x\n", kind == REG_SZ ? "text" : "expanded", texts[i], SHRegGetBoolUSValueW(KEY, L"v", FALSE, 0), SHRegGetBoolUSValueW(KEY, L"v", FALSE, 1), SHRegGetBoolUSValueW(KEY, L"v", FALSE, 5),
                   SHRegGetBoolUSValueA(key, a, FALSE, 0), SHRegGetBoolUSValueA(key, a, FALSE, 1), SHRegGetBoolUSValueA(key, a, FALSE, 5));
        }
    }
    static const struct { DWORD kind, size; ULONGLONG value; } raw[] = {{REG_DWORD, 4, 0}, {REG_DWORD, 4, 1}, {REG_DWORD, 4, 0x100}, {REG_DWORD, 2, 1}, {REG_DWORD, 8, 1}, {REG_BINARY, 4, 0}, {REG_BINARY, 4, 7}, {REG_BINARY, 1, 1}, {REG_BINARY, 1, 0}, {REG_BINARY, 2, 0x100},
        {REG_BINARY, 0, 0}, {REG_BINARY, 8, 1}, {REG_BINARY, 8, 0}, {REG_BINARY, 8, 0x100000000}, {REG_QWORD, 8, 1}, {REG_QWORD, 8, 0}, {REG_QWORD, 8, 0x100000000}, {REG_NONE, 4, 1}, {REG_NONE, 4, 0}, {REG_MULTI_SZ, 6, 0x31}, {REG_DWORD_BIG_ENDIAN, 4, 1}, {77, 4, 1}};
    for (int i = 0; i < (int)(sizeof raw / sizeof *raw); i++) {
        clear(), put(HKEY_CURRENT_USER, L"v", raw[i].kind, &raw[i].value, raw[i].size);
        printf("type %lu, %lu bytes, %llx: %x %x %x\n", raw[i].kind, raw[i].size, raw[i].value, SHRegGetBoolUSValueW(KEY, L"v", FALSE, 0), SHRegGetBoolUSValueW(KEY, L"v", FALSE, 1), SHRegGetBoolUSValueW(KEY, L"v", FALSE, 5));
    }
    clear();
    // The user's that is no Boolean before the machine's that is one, and one that is not asked.
    put(HKEY_CURRENT_USER, L"v", REG_SZ, L"perhaps", 16), put(HKEY_LOCAL_MACHINE, L"v", REG_SZ, L"yes", 8);
    printf("the machine's behind another: %x, without the user's %x\n", SHRegGetBoolUSValueW(KEY, L"v", FALSE, 5), SHRegGetBoolUSValueW(KEY, L"v", TRUE, 5));
    clear();
    SAY_NUMBER("no key", SHRegGetBoolUSValueW(KEY, L"v", FALSE, 5));
    SAY_NUMBER("key NULL", SHRegGetBoolUSValueW(NULL, L"v", FALSE, 5));
    SAY_NUMBER("key nowhere", SHRegGetBoolUSValueW(BAD, L"v", FALSE, 5));
    static const DWORD flags[] = {0, 1, 2, 0x10, 0x11, 0x12, 0x20, 0x21, 3, 0x100};
    for (int f = 0; f < 10; f++)
        for (int have = 0; have < 4; have++) {
            clear();
            put(HKEY_CURRENT_USER, L"other", REG_SZ, L"", 2), put(HKEY_LOCAL_MACHINE, L"other", REG_SZ, L"", 2);
            if (have & 1) put(HKEY_CURRENT_USER, L"v", REG_SZ, L"", 2);
            if (have & 2) put(HKEY_LOCAL_MACHINE, L"v", REG_SZ, L"", 2);
            HUSKEY key;
            LONG opened = SHRegOpenUSKeyW(KEY, KEY_ALL_ACCESS, NULL, &key, FALSE);
            LONG r = opened ? opened : SHRegDeleteUSValueW(key, L"v", (SHREGDEL_FLAGS)flags[f]);
            printf("delete, flags %lx, there %d: %ld user%c machine%c\n", flags[f], have, r, there(HKEY_CURRENT_USER) ? '+' : '-', there(HKEY_LOCAL_MACHINE) ? '+' : '-');
            if (!opened) SHRegCloseUSKey(key);
        }
    clear();
    // Past the last value and the last key.
    put(HKEY_CURRENT_USER, L"v", REG_SZ, L"abc", 8);
    HKEY key;
    RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_ALL_ACCESS, &key);
    for (DWORD i = 0; i < 4; i++) {
        WCHAR name[10] = L"qqqqqqqqq", data[10] = L"qqqqqqqqq";
        char name_a[10] = "qqqqqqqqq", data_a[20] = "qqqqqqqqq";
        DWORD names = 10, kind = 77, size = 20, index = i == 3 ? 0xFFFFFFFF : i;
        LONG r = RegEnumValueW(key, index, name, &names, NULL, &kind, (BYTE *)data, &size);
        printf("value %lx: W %ld, name %lu type %lu size %lu", index, r, names, kind, size), text_w(name, 3), text_w(data, 4);
        names = 10, kind = 77, size = 20;
        r = RegEnumValueA(key, index, name_a, &names, NULL, &kind, (BYTE *)data_a, &size);
        printf(", A %ld, name %lu type %lu size %lu", r, names, kind, size), text_a(name_a, 3), text_a(data_a, 4);
        names = 10, size = 20;
        r = RegEnumValueW(key, index, name, &names, NULL, NULL, NULL, &size), printf(", size alone %ld %lu", r, size);
        names = 10;
        FILETIME time = {7, 7};
        DWORD classes = 10;
        WCHAR class_name[10] = L"qq";
        r = RegEnumKeyExW(key, index, name, &names, NULL, class_name, &classes, &time);
        printf(", key %ld, name %lu class %lu time %lu\n", r, names, classes, time.dwLowDateTime);
    }
    RegCloseKey(key), clear();
}

static const struct part parts[] = {{"F-specs", f_specs, ASKED}, {"F-text", f_text, ASKED}, {"F-edges", f_edges, ASKED}, {"R-values", r_values, ASKED}, {"C-console", c_console, ASKED}};
EDGES("m11_kernelbase_rest_probe", parts)
