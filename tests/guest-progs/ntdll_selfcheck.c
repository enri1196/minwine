// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// M3: the ntdll exports the pinned Wine (11.20) does not implement, so the
// oracle cannot record goldens for them, and the documented Windows
// behaviour where Wine differs (RtlFindCharInUnicodeString's
// case-insensitive flag). Each check states the documented result; the
// program prints "FAIL <check>" for each one that does not hold and exits
// with the number of failures. The case has `oracle = no` (D49).

#include "ntdll.h"

IMPORT NTSTATUS NTAPI RtlInitStringEx(STRING *, const char *);
IMPORT void NTAPI RtlInitUTF8String(STRING *, const char *);
IMPORT NTSTATUS NTAPI RtlInitUTF8StringEx(STRING *, const char *);
IMPORT NTSTATUS NTAPI RtlUTF8StringToUnicodeString(UNICODE_STRING *, const STRING *, BOOLEAN);
IMPORT NTSTATUS NTAPI RtlUnicodeStringToUTF8String(STRING *, const UNICODE_STRING *, BOOLEAN);
IMPORT void NTAPI RtlFreeUTF8String(STRING *);
IMPORT void NTAPI RtlFreeUnicodeString(UNICODE_STRING *);
IMPORT BOOLEAN NTAPI RtlIsZeroMemory(void *, u64);
IMPORT NTSTATUS NTAPI RtlValidateUnicodeString(u32, const UNICODE_STRING *);
IMPORT NTSTATUS NTAPI RtlInitializeCriticalSection(void *);
IMPORT NTSTATUS NTAPI RtlDeleteCriticalSection(void *);
IMPORT NTSTATUS NTAPI RtlEnterCriticalSection(void *);
IMPORT NTSTATUS NTAPI RtlLeaveCriticalSection(void *);
IMPORT u32 NTAPI RtlGetCriticalSectionRecursionCount(void *);
IMPORT NTSTATUS NTAPI RtlFindCharInUnicodeString(u32, const UNICODE_STRING *, const UNICODE_STRING *, u16 *);

#define STATUS_SUCCESS 0
#define STATUS_INVALID_PARAMETER ((NTSTATUS)0xC000000D)
#define STATUS_NAME_TOO_LONG ((NTSTATUS)0xC0000106)
#define STATUS_SOME_NOT_MAPPED 0x107
#define STATUS_BUFFER_OVERFLOW ((NTSTATUS)0x80000005)

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static int same(const void *a, const void *b, u32 n) {
    for (u32 i = 0; i < n; i++)
        if (((const u8 *)a)[i] != ((const u8 *)b)[i])
            return 0;
    return 1;
}

static void init_strings(void) {
    STRING s;
    expect("RtlInitStringEx status", RtlInitStringEx(&s, "abc") == STATUS_SUCCESS);
    expect("RtlInitStringEx lengths", s.Length == 3 && s.MaximumLength == 4);
    expect("RtlInitStringEx null", RtlInitStringEx(&s, 0) == STATUS_SUCCESS && s.Length == 0 && s.Buffer == 0);
    // A string longer than a STRING can describe.
    static char huge[70000];
    for (int i = 0; i < 69999; i++)
        huge[i] = 'x';
    expect("RtlInitStringEx too long", RtlInitStringEx(&s, huge) == STATUS_NAME_TOO_LONG);
    RtlInitUTF8String(&s, "\xc3\xa9t\xc3\xa9");
    expect("RtlInitUTF8String", s.Length == 5 && s.MaximumLength == 6);
    expect("RtlInitUTF8StringEx", RtlInitUTF8StringEx(&s, "ok") == STATUS_SUCCESS && s.Length == 2);
}

static void utf8_strings(void) {
    STRING s;
    UNICODE_STRING u = {0, 0, 0};
    RtlInitUTF8String(&s, "\xc3\xa9t\xc3\xa9");
    expect("RtlUTF8StringToUnicodeString", RtlUTF8StringToUnicodeString(&u, &s, 1) == STATUS_SUCCESS);
    static const u16 ete[] = {0xE9, 't', 0xE9, 0};
    expect("RtlUTF8StringToUnicodeString result", u.Length == 6 && same(u.Buffer, ete, 8));
    STRING back = {0, 0, 0};
    expect("RtlUnicodeStringToUTF8String", RtlUnicodeStringToUTF8String(&back, &u, 1) == STATUS_SUCCESS);
    expect("RtlUnicodeStringToUTF8String result", back.Length == 5 && same(back.Buffer, s.Buffer, 5) && back.Buffer[5] == 0);
    RtlFreeUTF8String(&back);
    expect("RtlFreeUTF8String", back.Buffer == 0 && back.Length == 0 && back.MaximumLength == 0);
    RtlFreeUnicodeString(&u);
    // Invalid UTF-8 is replaced and reported.
    RtlInitUTF8String(&s, "a\xff");
    expect("RtlUTF8StringToUnicodeString invalid", RtlUTF8StringToUnicodeString(&u, &s, 1) == STATUS_SOME_NOT_MAPPED);
    expect("RtlUTF8StringToUnicodeString replacement", u.Length == 4 && u.Buffer[1] == 0xFFFD);
    RtlFreeUnicodeString(&u);
    // A buffer too small for the result.
    static u16 small_buf[2];
    UNICODE_STRING small = {0, sizeof small_buf, small_buf};
    RtlInitUTF8String(&s, "long text");
    expect("RtlUTF8StringToUnicodeString overflow", RtlUTF8StringToUnicodeString(&small, &s, 0) == STATUS_BUFFER_OVERFLOW);
}

static void memory(void) {
    static u8 buf[32];
    expect("RtlIsZeroMemory zero", RtlIsZeroMemory(buf, sizeof buf));
    expect("RtlIsZeroMemory empty", RtlIsZeroMemory(buf, 0));
    buf[31] = 1;
    expect("RtlIsZeroMemory last byte", !RtlIsZeroMemory(buf, sizeof buf));
    expect("RtlIsZeroMemory prefix", RtlIsZeroMemory(buf, 31));
}

static void validate(void) {
    static u16 b[4] = {'a', 'b', 0, 0};
    UNICODE_STRING ok = {4, 8, b}, odd = {3, 8, b}, long_ = {10, 8, b}, nobuf = {2, 2, 0}, empty = {0, 0, 0};
    expect("RtlValidateUnicodeString valid", RtlValidateUnicodeString(0, &ok) == STATUS_SUCCESS);
    expect("RtlValidateUnicodeString empty", RtlValidateUnicodeString(0, &empty) == STATUS_SUCCESS);
    expect("RtlValidateUnicodeString null", RtlValidateUnicodeString(0, 0) == STATUS_SUCCESS);
    expect("RtlValidateUnicodeString odd", RtlValidateUnicodeString(0, &odd) == STATUS_INVALID_PARAMETER);
    expect("RtlValidateUnicodeString length", RtlValidateUnicodeString(0, &long_) == STATUS_INVALID_PARAMETER);
    expect("RtlValidateUnicodeString buffer", RtlValidateUnicodeString(0, &nobuf) == STATUS_INVALID_PARAMETER);
    expect("RtlValidateUnicodeString flags", RtlValidateUnicodeString(1, &ok) == STATUS_INVALID_PARAMETER);
}

static void recursion_count(void) {
    u64 cs[5];
    RtlInitializeCriticalSection(cs);
    expect("RtlGetCriticalSectionRecursionCount free", RtlGetCriticalSectionRecursionCount(cs) == 0);
    RtlEnterCriticalSection(cs);
    RtlEnterCriticalSection(cs);
    expect("RtlGetCriticalSectionRecursionCount held", RtlGetCriticalSectionRecursionCount(cs) == 2);
    RtlLeaveCriticalSection(cs);
    RtlLeaveCriticalSection(cs);
    expect("RtlGetCriticalSectionRecursionCount released", RtlGetCriticalSectionRecursionCount(cs) == 0);
    RtlDeleteCriticalSection(cs);
}

static void find_char(void) {
    UNICODE_STRING s, set;
    u16 pos = 0;
    RtlInitUnicodeString(&s, L"a,b;c");
    RtlInitUnicodeString(&set, L"C");
    // RTL_FIND_CHAR_IN_UNICODE_STRING_CASE_INSENSITIVE (4): "c" is the
    // fifth character, and the position is the length of the prefix
    // including it, in bytes.
    expect("RtlFindCharInUnicodeString case insensitive",
           RtlFindCharInUnicodeString(4, &s, &set, &pos) == STATUS_SUCCESS && pos == 10);
    expect("RtlFindCharInUnicodeString case sensitive",
           RtlFindCharInUnicodeString(0, &s, &set, &pos) == (NTSTATUS)0xC0000225 && pos == 0);
    expect("RtlFindCharInUnicodeString bad flags", RtlFindCharInUnicodeString(8, &s, &set, &pos) == STATUS_INVALID_PARAMETER);
}

void entry(void) {
    init_strings();
    utf8_strings();
    memory();
    validate();
    recursion_count();
    find_char();
    out(failures ? "selfcheck failed\n" : "selfcheck ok\n");
    NtTerminateProcess(CURRENT_PROCESS, failures);
}
