// level: crt
// link: shlwapi
// cflags: -fms-extensions -Wno-format
//
// M11, D1451: what was left of kernelbase: FormatMessage and the console. Both widths (the
// 32-bit program, m11_wow64_kernelbase_rest.c, includes this file).
//
// Asked of Windows too (runs B43 and B44):
//   F-answers   FormatMessage: what the DLL before gave other answers for
//   C-answers   the console's functions: bad pointers, a record that nobody got, a title
//               that just fits, many handlers
//   R-answers   a user-specific value deleted or as a Boolean, and the end of a key
// Ours, each a defect of the DLL before:
//   R-short     a binary value of less than four bytes as a Boolean (Windows looks at bytes
//               that are not its own, run B44)
//   T-title     a console's title that changes while it is asked for or set
//   T-utf8      FormatMessageA of a process whose code page is UTF-8
//   L-format    what FormatMessage with a bad pointer leaves behind
//   L-console   the same of the console's functions
#include "edges.h"

#include <shlwapi.h>

#define BAD ((void *)nowhere)
#define ARRAY FORMAT_MESSAGE_ARGUMENT_ARRAY
#define STRING FORMAT_MESSAGE_FROM_STRING
#define ALLOCATE FORMAT_MESSAGE_ALLOCATE_BUFFER

static HANDLE in, out;
static void own_console(void) {
    FreeConsole();
    check(AllocConsole(), "a console of its own");
    in = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    out = CreateFileW(L"CONOUT$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
}
// Blocks that the DLL gets next hold this.
static void dirty(void) {
    void *p[64];
    for (int size = 8; size < 40000; size *= 2) {
        for (int i = 0; i < 64; i++) p[i] = HeapAlloc(GetProcessHeap(), 0, size), p[i] ? memset(p[i], 'Z', size) : 0;
        for (int i = 0; i < 64; i++) HeapFree(GetProcessHeap(), 0, p[i]);
    }
}

// ---------------------------------------------------------------- F-answers
static DWORD error;
static WCHAR room_w[300];
static char room_a[300];
// Both forms of a message without another character than those of ASCII give `text` and
// `wanted`, its error or 777.
static void says(const char *format, DWORD flags, const void *w_args, const void *a_args, const char *text, DWORD wanted) {
    WCHAR w[300], expected[300];
    for (int i = 0; (w[i] = (BYTE)format[i]); i++) {}
    for (int i = 0; (expected[i] = (BYTE)text[i]); i++) {}
    SetLastError(777);
    DWORD n = FormatMessageW(STRING | flags, w, 0, 0, room_w, 300, (va_list *)w_args);
    error = GetLastError();
    int well = n == strlen(text) && error == wanted && (!n || !wcscmp(room_w, expected));
    if (!well) printf("  %s, %lx: W %lu, error %lu, %ls\n", format, flags, n, error, n ? room_w : L"");
    SetLastError(777);
    n = FormatMessageA(STRING | flags, format, 0, 0, room_a, 300, (va_list *)a_args);
    error = GetLastError();
    int same = n == strlen(text) && error == wanted && (!n || !strcmp(room_a, text));
    if (!same) printf("  %s, %lx: A %lu, error %lu, %s\n", format, flags, n, error, n ? room_a : "");
    check(well && same, "F-answers: a message");
}
static void lists(const char *format, const char *text, ...) {
    va_list w, a;
    va_start(w, text), va_start(a, text);
    says(format, 0, &w, &a, text, 777);
    va_end(w), va_end(a);
}
static void f_answers(void) {
    const DWORD_PTR values[] = {65, 7, 3, 4, 5}, w[] = {(DWORD_PTR)L"abc", 0}, a[] = {(DWORD_PTR) "abc", 0}, none[2] = {0};
    static const char *const same[][2] = {{"%1!I32x!", "41"}, {"%1!Ix!", "41"}, {"%1!zd!", "65"}, {"%1!*d! %3!d!", "                                                                7 3"}, {"%1!wc!", "A"},
        {"%1!e!", "e"}, {"%1!n!", "n"}, {"%1!q!", "q"}, {"%1!%!", "%"}, {"%1!!!", "!"}, {"%1!%d!", "%d"}, {"%1!dx!", "65x"}, {"%1!'5d!", "'5d"}, {"%1!I64x! %2!x!", "41 7"}};
    for (int i = 0; i < 14; i++) says(same[i][0], ARRAY, values, values, same[i][1], 777);
    says("%1!p!", ARRAY, values, values, sizeof(void *) == 8 ? "0000000000000041" : "00000041", 777);
    says("%1!ws!", ARRAY, w, w, "abc", 777), says("%1!ls!", ARRAY, w, w, "abc", 777), says("%1!hs!", ARRAY, a, a, "abc", 777), says("%1!hS!", ARRAY, a, a, "abc", 777);
    says("%1!08s!|", ARRAY, w, a, "00000abc|", 777), says("%1!10s!|", ARRAY, none, none, "    (null)|", 777), says("%1!.3s!|", ARRAY, none, none, "(nu|", 777);
    lists("%1!*d! %2!d! %3!d!", "    6 7 8", 5, 6, 7, 8, 9), lists("%1!*.*d! %2!d! %3!d!", "  006 6 7", 5, 3, 6, 7, 8, 9), lists("%2!d! %1!*d! %2!d!", "6     7 6", 5, 6, 7, 8, 9);
    lists("%1!I64d! %2!d!", "4294967298 7", 0x100000002LL, 7, 8, 9), lists("%1!I64d! %3!d!", "4294967298 8", 0x100000002LL, 7, 8, 9);
    // Nothing is a message, and an escape that is none stays when the inserts do.
    says("", 0, NULL, NULL, "", ERROR_NO_WORK_DONE), says("%0abc", 0, NULL, NULL, "", ERROR_NO_WORK_DONE), says("%1!5!", ARRAY, values, values, "", ERROR_NO_WORK_DONE);
    says("a%", 0, NULL, NULL, "", ERROR_INVALID_PARAMETER);
    says("%%%.%b%z", 0, NULL, NULL, "%. z", 777), says("%%%.%b%z%-1", FORMAT_MESSAGE_IGNORE_INSERTS, NULL, NULL, "%%%. %z%-1", 777);
    says("a\nb\rc\n\rd\n\n", 0, NULL, NULL, "a\r\nb\r\nc\r\nd\r\n\r\n", 777), says("a\n\rb", FORMAT_MESSAGE_IGNORE_INSERTS | 0xFF, NULL, NULL, "a b", 777);
    says("one two three", 7, NULL, NULL, "one\r\ntwo\r\nthree", 777);
    // Long ones, a room that is too small, and the block's size and place.
    static WCHAR longer[40001];
    static char long_a[40001];
    wmemset(longer, 'x', 40000), memset(long_a, 'x', 40000);
    WCHAR *p = NULL;
    char *q = (char *)7;
    check(FormatMessageW(STRING | ALLOCATE, longer, 0, 0, (WCHAR *)&p, 0, NULL) == 40000 && p && wcslen(p) == 40000, "F-answers: 40,000 units");
    LocalFree(p);
    FAILS(ERROR_INVALID_PARAMETER, FormatMessageA(STRING | ALLOCATE, long_a, 0, 0, (char *)&q, 0, NULL));
    long_a[32766] = 0, q = NULL;
    check(FormatMessageA(STRING | ALLOCATE, long_a, 0, 0, (char *)&q, 0, NULL) == 32766 && q && strlen(q) == 32766, "F-answers: 32,766 bytes");
    LocalFree(q);
    wmemset(room_w, 'z', 10), memset(room_a, 'z', 10);
    FAILS(ERROR_INSUFFICIENT_BUFFER, FormatMessageW(STRING, L"abcdef", 0, 0, room_w, 4, NULL));
    FAILS(ERROR_INSUFFICIENT_BUFFER, FormatMessageA(STRING, "abcdef", 0, 0, room_a, 4, NULL));
    check(!wcscmp(room_w, L"abc") && room_a[0] == 'z', "F-answers: what fits stays in W's room alone");
    p = (WCHAR *)7;
    FAILS(ERROR_NO_WORK_DONE, FormatMessageW(STRING | ALLOCATE, L"", 0, 0, (WCHAR *)&p, 0, NULL));
    check(!p, "F-answers: no message has no block");
    p = (WCHAR *)7;
    FAILS(ERROR_MR_MID_NOT_FOUND, FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | ALLOCATE, NULL, 0x2abcdef0, 0, (WCHAR *)&p, 0, NULL));
    check(!p, "F-answers: the place has NULL after an error");
    check(FormatMessageW(STRING | ALLOCATE, L"abc", 0, 0, (WCHAR *)&p, 100, NULL) == 3 && LocalSize(p) == 202, "F-answers: the size of W's block");
    LocalFree(p);
    check(FormatMessageA(STRING | ALLOCATE, "abc", 0, 0, (char *)&q, 100, NULL) == 3 && LocalSize(q) == 4, "F-answers: the size of A's block");
    LocalFree(q);
}

// ---------------------------------------------------------------- C-answers
#define FAULT EXCEPTION_ACCESS_VIOLATION
// `call` raises `code`, or fails with `wanted`.
#define REFUSED(code, wanted, call)                                                                    \
    do {                                                                                               \
        DWORD c_ = 0, e_;                                                                              \
        volatile DWORD r_ = 0;                                                                         \
        SetLastError(777);                                                                             \
        FAULT_CODE(c_, r_ = (DWORD)(call));                                                            \
        e_ = GetLastError();                                                                           \
        int well_ = c_ == (DWORD)(code) && (c_ || (!r_ && e_ == (wanted)));                            \
        if (!well_) printf("  %s: exception %lx, %lu, error %lu\n", #call, c_, r_, e_);                \
        check(well_, "C-answers: a bad pointer");                                                      \
    } while (0)
#define FAULTS(call) REFUSED(FAULT, 0, call)
// The error of a place that is nowhere when the console itself looks there.
#define NO_ACCESS(call) REFUSED(0, ERROR_NOACCESS, call)
static DWORD queued(void) {
    DWORD n = 77;
    return GetNumberOfConsoleInputEvents(in, &n) ? n : 78;
}
static BOOL WINAPI quiet(DWORD event) { return FALSE; }
static volatile LONG said_by;
static BOOL WINAPI last_one(DWORD event) { return InterlockedAdd(&said_by, 0x100), TRUE; }
static BOOL WINAPI counts(DWORD event) { return InterlockedIncrement(&said_by), FALSE; }
static BOOL WINAPI leaves_itself(DWORD event) { return InterlockedAdd(&said_by, SetConsoleCtrlHandler(leaves_itself, FALSE) ? 0x1000 : 0x100000), FALSE; }
static void wait_for(LONG wanted) {
    for (int i = 0; i < 500 && said_by != wanted; i++) Sleep(10);
    Sleep(50);
    if (said_by != wanted) printf("  the handlers said %lx, not %lx\n", said_by, wanted);
    check(said_by == wanted, "C-answers: the handlers of an event"), said_by = 0;
}
static void c_pointers(void *p) {
    DWORD n;
    COORD zero = {0, 0}, two = {2, 2};
    SMALL_RECT rect = {0, 0, 1, 1};
    CHAR_INFO cells[4] = {{{L'a'}, 7}, {{L'b'}, 7}, {{L'c'}, 7}, {{L'd'}, 7}};
    INPUT_RECORD record = {KEY_EVENT};
    WCHAR w[10];
    FAULTS(GetConsoleMode(in, p)); FAULTS(GetConsoleScreenBufferInfo(out, p)); FAULTS(GetConsoleScreenBufferInfoEx(out, p));
    FAULTS(GetConsoleCursorInfo(out, p)); FAULTS(SetConsoleCursorInfo(out, p)); FAULTS(SetConsoleWindowInfo(out, TRUE, p)); FAULTS(GetNumberOfConsoleInputEvents(in, p));
    NO_ACCESS(GetConsoleTitleW(p, 10)); NO_ACCESS(GetConsoleTitleA(p, 10));
    NO_ACCESS(WriteConsoleW(out, p, 3, &n, NULL)); NO_ACCESS(WriteConsoleA(out, p, 3, &n, NULL));
    NO_ACCESS(ReadConsoleOutputCharacterW(out, p, 3, zero, &n)); NO_ACCESS(ReadConsoleOutputAttribute(out, p, 3, zero, &n));
    NO_ACCESS(WriteConsoleOutputCharacterW(out, p, 3, zero, &n)); NO_ACCESS(WriteConsoleOutputAttribute(out, p, 3, zero, &n));
    FAULTS(ReadConsoleOutputCharacterW(out, w, 3, zero, p)); FAULTS(WriteConsoleOutputCharacterW(out, L"abc", 3, zero, p)); FAULTS(FillConsoleOutputCharacterW(out, 'x', 3, zero, p));
    FAULTS(ReadConsoleOutputW(out, p, two, zero, &rect)); FAULTS(ReadConsoleOutputW(out, cells, two, zero, p));
    FAULTS(WriteConsoleOutputW(out, p, two, zero, &rect)); FAULTS(WriteConsoleOutputW(out, cells, two, zero, p));
    FAULTS(ScrollConsoleScreenBufferW(out, p, NULL, two, cells)); FAULTS(ScrollConsoleScreenBufferW(out, &rect, NULL, two, p));
    FlushConsoleInputBuffer(in);
    NO_ACCESS(PeekConsoleInputW(in, p, 1, &n));
    NO_ACCESS(WriteConsoleInputW(in, p, 1, &n));
    check(WriteConsoleInputW(in, &record, 1, &n) && n == 1, "C-answers: a record");
    NO_ACCESS(PeekConsoleInputW(in, p, 1, &n)); NO_ACCESS(ReadConsoleInputW(in, p, 1, &n));
    check(queued() == 1, "C-answers: a record that nobody got is still there");
    FAULTS(PeekConsoleInputW(in, &record, 1, p)); FAULTS(WriteConsoleInputW(in, &record, 1, p));
    // Its text is measured outside the console, in 64 bits under a handler of Windows' own.
#ifdef __i386__
    FAULTS(SetConsoleTitleW(p)); FAULTS(SetConsoleTitleA(p));
#else
    REFUSED(0, ERROR_INVALID_ACCESS, SetConsoleTitleW(p)); REFUSED(0, ERROR_INVALID_ACCESS, SetConsoleTitleA(p));
#endif
}
static DWORD WINAPI pressed(void *p) {
    INPUT_RECORD r[2] = {{KEY_EVENT}, {KEY_EVENT}};
    DWORD n;
    Sleep(200);
    r[0].Event.KeyEvent.bKeyDown = TRUE, r[0].Event.KeyEvent.wRepeatCount = r[1].Event.KeyEvent.wRepeatCount = 1;
    r[0].Event.KeyEvent.wVirtualKeyCode = r[1].Event.KeyEvent.wVirtualKeyCode = VK_RETURN;
    r[0].Event.KeyEvent.uChar.UnicodeChar = r[1].Event.KeyEvent.uChar.UnicodeChar = '\r';
    WriteConsoleInputW(in, r, 2, &n);
    return 0;
}
static void c_answers(void) {
    own_console();
    SetConsoleTitleW(L"abcdef");
    c_pointers(NULL), c_pointers(BAD);
    DWORD n = 0;
    SMALL_RECT rect = {0, 0, 1, 1};
    CHAR_INFO cell = {{L'a'}, 7};
    COORD two = {2, 2};
    check(WriteConsoleW(out, L"a", 1, NULL, NULL), "C-answers: WriteConsoleW without a count"); FAULTS(WriteConsoleW(out, L"a", 1, BAD, NULL));
    check(ScrollConsoleScreenBufferW(out, &rect, NULL, two, &cell), "C-answers: a scroll without a clip"); FAULTS(ScrollConsoleScreenBufferW(out, &rect, BAD, two, &cell));
    REFUSED(0, ERROR_INVALID_PARAMETER, GetConsoleProcessList(NULL, 1)); REFUSED(0, ERROR_INVALID_PARAMETER, GetConsoleProcessList(&n, 0)); NO_ACCESS(GetConsoleProcessList(BAD, 1));
    // A title of six characters.
    for (DWORD i = 0; i < 9; i++) {
        char a[10], wanted[10];
        memset(a, 'q', 10), memset(wanted, 'q', 10), SetLastError(777);
        n = GetConsoleTitleA(a, i);
        if (i >= 6) memcpy(wanted, "abcdef", 6 + (i > 6));
        else if (i) wanted[0] = 0;
        check(n == (i < 6 ? 0 : 6) && GetLastError() == 777 && !memcmp(a, wanted, 10), "C-answers: GetConsoleTitleA with little room");
    }
    // A control whose length is another one's is none, and one may not promise more than the room has.
    SetConsoleMode(in, ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT), FlushConsoleInputBuffer(in);
    for (int i = 0; i < 5; i++) {
        CONSOLE_READCONSOLE_CONTROL control = {i == 1 ? 1 : i == 2 ? 0 : sizeof control, i == 3 ? 50 : 0, 0, 77};
        WCHAR w[20] = {0};
        HANDLE t = run(pressed, NULL);
        n = 77, SetLastError(777);
        const BOOL r = ReadConsoleW(in, i == 4 ? NULL : w, 10, &n, &control);
        const DWORD e = GetLastError();
        join(t), FlushConsoleInputBuffer(in);
        const int well = i > 2 ? !r && e == (i == 3 ? ERROR_INVALID_PARAMETER : ERROR_NOACCESS) && n == 77 && control.dwControlKeyState == 77 : r && n == 2 && control.dwControlKeyState == (i ? 77 : 0);
        if (!well) printf("  control %d: %d, error %lu, %lu units, state %lx\n", i, r, e, n, control.dwControlKeyState);
        check(well, "C-answers: the control of ReadConsoleW");
    }
    int added = 0, gone = 0;
    SetConsoleCtrlHandler(NULL, FALSE), SetConsoleCtrlHandler(last_one, TRUE);
    for (int i = 0; i < 300; i++) added += SetConsoleCtrlHandler(counts, TRUE);
    GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0), wait_for(0x100 + 300);
    for (int i = 0; i < 300; i++) gone += SetConsoleCtrlHandler(counts, FALSE);
    if (added != 300 || gone != 300) printf("  of 300 handlers %d were added and %d removed\n", added, gone);
    check(added == 300 && gone == 300, "C-answers: 300 handlers");
    FAILS(ERROR_INVALID_PARAMETER, SetConsoleCtrlHandler(counts, FALSE));
    SetConsoleCtrlHandler(quiet, TRUE), SetConsoleCtrlHandler(leaves_itself, TRUE);
    GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0), wait_for(0x1100);
    GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0), wait_for(0x100);
}

// ---------------------------------------------------------------- R-answers
#define KEY L"Software\\m11 rest own"
static void put(HKEY root, const WCHAR *name, DWORD kind, const void *data, DWORD size) {
    HKEY key;
    if (RegCreateKeyExW(root, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL)) return;
    RegSetValueExW(key, name, 0, kind, data, size);
    RegCloseKey(key);
}
static BOOL there(HKEY root) { return RegGetValueW(root, KEY, L"v", RRF_RT_ANY, NULL, NULL, NULL) == 0; }
static void clear(void) { RegDeleteTreeW(HKEY_CURRENT_USER, KEY), RegDeleteTreeW(HKEY_LOCAL_MACHINE, KEY); }
// The value as a Boolean, when the caller says 0, 1 and 5 for one that is none.
static void truth(const char *what, int wanted) {
    char key[40];
    wsprintfA(key, "%ls", KEY);
    for (int i = 0; i < 3; i++) {
        const BOOL other = i == 2 ? 5 : i, w = SHRegGetBoolUSValueW(KEY, L"v", FALSE, other), a = SHRegGetBoolUSValueA(key, "v", FALSE, other);
        const BOOL right = wanted < 0 ? other : wanted;
        if (w != right || a != right) printf("  %s, else %x: %x %x\n", what, other, w, a);
        check(w == right && a == right, "R-answers: SHRegGetBoolUSValue");
    }
}
static void r_answers(void) {
    static const struct { const char *text; int is; } texts[] = {{"yes", 1}, {"NO", 0}, {"true", 1}, {"False", 0}, {"1", 1}, {"0", 0}, {"", -1}, {"y", -1}, {"00", -1}, {"01", -1}, {"2", -1}, {"10", -1}, {" 1", -1}, {"on", -1}};
    for (int i = 0; i < 14; i++) {
        WCHAR w[10];
        const int n = wsprintfW(w, L"%hs", texts[i].text);
        clear(), put(HKEY_CURRENT_USER, L"v", REG_SZ, w, 2 * n + 2), truth(texts[i].text, texts[i].is);
    }
    static const struct { DWORD kind, size; ULONGLONG value; int is; } raw[] = {{REG_DWORD, 4, 0, 0}, {REG_DWORD, 4, 0x100, 1}, {REG_DWORD, 2, 1, 1}, {REG_DWORD, 8, 1, 1}, {REG_BINARY, 4, 0, 0}, {REG_BINARY, 2, 0x100, 1},
        {REG_BINARY, 8, 1, 1}, {REG_BINARY, 8, 0x100000000, 0}, {REG_QWORD, 8, 1, -1}, {REG_NONE, 4, 1, -1}, {REG_MULTI_SZ, 6, 0x31, -1}, {77, 4, 1, -1}};
    for (int i = 0; i < 12; i++) {
        char what[40];
        wsprintfA(what, "type %lu, %lu bytes", raw[i].kind, raw[i].size);
        clear(), put(HKEY_CURRENT_USER, L"v", raw[i].kind, &raw[i].value, raw[i].size), truth(what, raw[i].is);
    }
    clear(), put(HKEY_CURRENT_USER, L"v", REG_SZ, L"perhaps", 16), put(HKEY_LOCAL_MACHINE, L"v", REG_SZ, L"yes", 8);
    check(SHRegGetBoolUSValueW(KEY, L"v", FALSE, 5) == 5 && SHRegGetBoolUSValueW(KEY, L"v", TRUE, 5) == 1, "R-answers: the user's value that is none hides the machine's");
    // The caller's answer comes back as it is only when there is a value.
    clear();
    for (int i = 0; i < 2; i++) {
        check(SHRegGetBoolUSValueW(KEY, L"v", FALSE, 5) == 1 && SHRegGetBoolUSValueA("Software\\m11 rest own", "v", TRUE, 0x100) == 1 && SHRegGetBoolUSValueW(KEY, L"v", FALSE, 0) == 0, "R-answers: a Boolean that is not there");
        put(HKEY_CURRENT_USER, L"other", REG_SZ, L"", 2), put(HKEY_LOCAL_MACHINE, L"other", REG_SZ, L"", 2);
    }
    // For each kind of flags the answers and what is left with no value, the user's, the machine's and both.
    static const struct { DWORD flags; const char *is; } deletes[] = {{0, "2 0 0 0m"}, {1, "2 0 0 0m"}, {3, "2 0 0 0m"}, {0x21, "2 0 0 0m"}, {0x10, "2 2u 0 0u"}, {0x12, "2 2u 0 0u"}, {0x11, "2 2 0 0"}, {2, "87 87u 87m 87um"}, {0x20, "87 87u 87m 87um"}};
    for (int f = 0; f < 9; f++) {
        char got[40] = "";
        for (int have = 0; have < 4; have++) {
            clear(), put(HKEY_CURRENT_USER, L"other", REG_SZ, L"", 2), put(HKEY_LOCAL_MACHINE, L"other", REG_SZ, L"", 2);
            if (have & 1) put(HKEY_CURRENT_USER, L"v", REG_SZ, L"", 2);
            if (have & 2) put(HKEY_LOCAL_MACHINE, L"v", REG_SZ, L"", 2);
            HUSKEY key;
            check(!SHRegOpenUSKeyW(KEY, KEY_ALL_ACCESS, NULL, &key, FALSE), "R-answers: a user-specific key");
            const LONG r = SHRegDeleteUSValueW(key, L"v", (SHREGDEL_FLAGS)deletes[f].flags);
            sprintf(got + strlen(got), "%s%ld%s%s", have ? " " : "", r, there(HKEY_CURRENT_USER) ? "u" : "", there(HKEY_LOCAL_MACHINE) ? "m" : "");
            SHRegCloseUSKey(key);
        }
        if (strcmp(got, deletes[f].is)) printf("  flags %lx: %s, not %s\n", deletes[f].flags, got, deletes[f].is);
        check(!strcmp(got, deletes[f].is), "R-answers: SHRegDeleteUSValue");
    }
    // Past the last value and the last key.
    clear(), put(HKEY_CURRENT_USER, L"v", REG_SZ, L"abc", 8);
    HKEY key;
    RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_ALL_ACCESS, &key);
    WCHAR name[10], data[10];
    char bytes[10];
    DWORD n = 10, kind = 77, size = 20, classes = 10;
    FILETIME time = {7, 7};
    check(RegEnumValueW(key, 1, name, &n, NULL, &kind, (BYTE *)data, &size) == ERROR_NO_MORE_ITEMS && n == 10 && kind == 0 && size == 20, "R-answers: RegEnumValueW past the end");
    check(RegEnumValueW(key, 1, name, &n, NULL, NULL, NULL, &size) == ERROR_NO_MORE_ITEMS && size == 0, "R-answers: RegEnumValueW past the end, the size alone");
    kind = 77, size = 10;
    check(RegEnumValueA(key, 1, bytes, &n, NULL, &kind, (BYTE *)data, &size) == ERROR_NO_MORE_ITEMS && n == 10 && kind == 77 && size == 10, "R-answers: RegEnumValueA past the end");
    check(RegEnumKeyExW(key, 0, name, &n, NULL, data, &classes, &time) == ERROR_NO_MORE_ITEMS && n == 10 && classes == 0 && time.dwLowDateTime == 7, "R-answers: RegEnumKeyExW past the end");
    classes = 10;
    check(RegEnumKeyExA(key, 0, bytes, &n, NULL, (char *)data, &classes, &time) == ERROR_NO_MORE_ITEMS && n == 10 && classes == 10 && time.dwLowDateTime == 7, "R-answers: RegEnumKeyExA past the end");
    RegCloseKey(key), clear();
}

// ---------------------------------------------------------------- R-short
static void r_short(void) {
    static const BYTE zeroes[4];
    clear(), put(HKEY_CURRENT_USER, L"v", REG_BINARY, zeroes, 1), truth("one byte", 0);
    clear(), put(HKEY_CURRENT_USER, L"v", REG_BINARY, zeroes, 0), truth("no byte", 0), clear();
}

// ---------------------------------------------------------------- T-title
static volatile LONG over;
static WCHAR short_title[4], long_title[3001];
static DWORD WINAPI titles(void *p) {
    while (!over) SetConsoleTitleW(short_title), SetConsoleTitleW(long_title);
    return 0;
}
// 2,000 bytes that are 2,000 characters, or half as many.
static char changing[2001];
static DWORD WINAPI texts(void *p) {
    while (!over) {
        memset(changing, 'x', 2000);
        for (int i = 0; i < 2000; i += 2) changing[i] = (char)0xC3, changing[i + 1] = (char)0xA9;
    }
    return 0;
}
static void t_title(void) {
    static char got[4000];
    static WCHAR title[4000];
    own_console();
    wmemset(short_title, 'x', 3), wmemset(long_title, 'x', 3000);
    HANDLE t = run(titles, NULL);
    int wrong = 0;
    const DWORD end = GetTickCount() + 3000;
    while (GetTickCount() < end && !wrong) {
        dirty();
        for (int i = 0; i < 200 && !wrong; i++) {
            const DWORD n = GetConsoleTitleA(got, sizeof got);
            if (strspn(got, "x") != n || (n && n != 3 && n != 3000)) wrong = 1, printf("  a title of %lu, %u of it are its own\n", n, (unsigned)strspn(got, "x"));
        }
    }
    over = 1, join(t);
    check(!wrong, "T-title: a title that grows is one of the two");
    over = 0, SetConsoleCP(CP_UTF8);
    memset(changing, 'x', 2000), t = run(texts, NULL), wrong = 0;
    const DWORD later = GetTickCount() + 3000;
    while (GetTickCount() < later && !wrong) {
        dirty();
        for (int i = 0; i < 200 && !wrong; i++) {
            if (!SetConsoleTitleA(changing)) continue;
            const DWORD n = GetConsoleTitleW(title, 4000);
            for (DWORD k = 0; k < n && !wrong; k++)
                if (title[k] != 'x' && title[k] != 0xE9 && title[k] != 0xFFFD) wrong = 1, printf("  character %lu of %lu is %x\n", k, n, title[k]);
        }
    }
    over = 1, join(t);
    check(!wrong, "T-title: a text that changes is what the title is of");
}

// ---------------------------------------------------------------- T-utf8
#define EACUTE "\xC3\xA9"
#define EURO "\xE2\x82\xAC"
static void utf8_child(void) {
    char room[20];
    DWORD_PTR args[] = {(DWORD_PTR)EACUTE EURO, 0};
    DWORD n = FormatMessageA(STRING | ARRAY, EACUTE " %1", 0, 0, room, 20, (va_list *)args);
    check(n == 8 && !strcmp(room, EACUTE " " EACUTE EURO), "T-utf8: the text and what is inserted");
    FAILS(ERROR_INSUFFICIENT_BUFFER, FormatMessageA(STRING | ARRAY, EACUTE " %1", 0, 0, room, 8, (va_list *)args));
    // One character of three bytes, from a wide text.
    args[0] = (DWORD_PTR)L"\x20AC\x20AC";
    FAILS(ERROR_INSUFFICIENT_BUFFER, FormatMessageA(STRING | ARRAY, "%1!S!", 0, 0, room, 6, (va_list *)args));
    n = FormatMessageA(STRING | ARRAY, "%1!S!", 0, 0, room, 7, (va_list *)args);
    check(n == 6 && !strcmp(room, EURO EURO), "T-utf8: a wide text");
    dirty();
    char *p = NULL;
    n = FormatMessageA(STRING | ARRAY | ALLOCATE, "%1!S!", 0, 0, (char *)&p, 0, (va_list *)args);
    check(n == 6 && p && !strcmp(p, EURO EURO), "T-utf8: a text in a block");
    LocalFree(p);
}
static void t_utf8(void) { in_utf8("utf8-child", "T-utf8: in a process whose code page is UTF-8"); }

// ---------------------------------------------------------------- L-format
static void format_leaves(int which) {
    static WCHAR room[100];
    static char bytes[100];
    static DWORD_PTR bad[2], good[2];
    bad[0] = (DWORD_PTR)BAD, good[0] = (DWORD_PTR)L"abc";
    va_list *const args = (va_list *)bad;
    switch (which) {
    case 0: FormatMessageW(STRING, BAD, 0, 0, room, 100, NULL); break;
    case 1: FormatMessageW(STRING, L"%1", 0, 0, room, 100, BAD); break;
    case 2: FormatMessageW(STRING | ARRAY, L"%1", 0, 0, room, 100, args); break;
    case 3: FormatMessageW(STRING, L"abc", 0, 0, BAD, 100, NULL); break;
    case 4: FormatMessageW(STRING | ALLOCATE, L"abc", 0, 0, BAD, 0, NULL); break;
    case 5: FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM, NULL, 5, 0, BAD, 100, NULL); break;
    case 6: FormatMessageA(STRING, BAD, 0, 0, bytes, 100, NULL); break;
    case 7: FormatMessageA(STRING, "%1", 0, 0, bytes, 100, BAD); break;
    case 8: FormatMessageA(STRING | ARRAY, "%1", 0, 0, bytes, 100, args); break;
    case 9: FormatMessageA(STRING, "abc", 0, 0, BAD, 100, NULL); break;
    case 10: FormatMessageA(STRING | ALLOCATE, "abc", 0, 0, BAD, 0, NULL); break;
    case 11: FormatMessageA(FORMAT_MESSAGE_FROM_SYSTEM, NULL, 5, 0, BAD, 100, NULL); break;
    }
}
static void l_format(void) {
    static const char *const names[] = {"W, the text", "W, the arguments", "W, an argument", "W, the room", "W, the place", "W, the room for a system's message",
                                        "A, the text", "A, the arguments", "A, an argument", "A, the room", "A, the place", "A, the room for a system's message"};
    for (int i = 0; i < 12; i++) leaves("L-format: a call with a bad pointer leaves nothing", names[i], format_leaves, i);
}

// ---------------------------------------------------------------- L-console
static HRESULT(WINAPI *create)(COORD, HANDLE, HANDLE, DWORD, void **);
static HANDLE from, to;
static void console_leaves(int which) {
    DWORD n;
    COORD zero = {0, 0}, two = {2, 2};
    SMALL_RECT rect = {0, 0, 1, 1};
    CONSOLE_READCONSOLE_CONTROL control = {sizeof control, 2};
    switch (which) {
    case 0: GetConsoleTitleA(BAD, 100); break;
    case 1: WriteConsoleOutputCharacterW(out, BAD, 3, zero, &n); break;
    case 2: WriteConsoleOutputCharacterA(out, BAD, 3, zero, &n); break;
    case 3: WriteConsoleOutputAttribute(out, BAD, 3, zero, &n); break;
    case 4: ReadConsoleOutputW(out, BAD, two, zero, &rect); break;
    case 5: WriteConsoleOutputW(out, BAD, two, zero, &rect); break;
    case 6: WriteConsoleInputW(in, BAD, 1, &n); break;
    case 7: ReadConsoleW(in, BAD, 10, &n, &control); break;
    case 8: create(two, from, to, 0, BAD); break;
    }
}
static void l_console(void) {
    static const char *const names[] = {"GetConsoleTitleA", "WriteConsoleOutputCharacterW", "WriteConsoleOutputCharacterA", "WriteConsoleOutputAttribute", "ReadConsoleOutputW", "WriteConsoleOutputW",
                                        "WriteConsoleInputW", "ReadConsoleW", "CreatePseudoConsole"};
    HANDLE unused;
    own_console(), SetConsoleTitleW(L"a title");
    create = (void *)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "CreatePseudoConsole");
    CreatePipe(&from, &unused, NULL, 0), CreatePipe(&unused, &to, NULL, 0);
    for (int i = 0; i < 9; i++) leaves("L-console: a call with a bad pointer leaves nothing", names[i], console_leaves, i);
}

static const struct part parts[] = {
    {"F-answers", f_answers, ASKED}, {"C-answers", c_answers, ASKED}, {"R-answers", r_answers, ASKED}, {"R-short", r_short, OWN},
    {"T-title", t_title, OWN}, {"T-utf8", t_utf8, OWN}, {"utf8-child", utf8_child, INNER}, {"L-format", l_format, OWN}, {"L-console", l_console, OWN}};
EDGES("m11_kernelbase_rest", parts)
