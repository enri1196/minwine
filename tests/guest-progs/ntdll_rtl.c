// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// M3: ntdll's Rtl basics (strings, code page 1252 and UTF-8 conversions,
// integers, errors, memory, heaps, critical sections) and the Zw* aliases,
// printed so the oracle's output can be compared. Every export of our
// ntdll is called here, in ntdll_io.c, or, for the few the pinned Wine
// lacks, in ntdll_selfcheck.c. Nothing printed depends on addresses or on
// the heap implementation.

#include "ntdll.h"

// Prototypes beyond ntdll.h.
IMPORT void NTAPI RtlInitString(STRING *, const char *);
IMPORT NTSTATUS NTAPI RtlInitAnsiStringEx(STRING *, const char *);
IMPORT NTSTATUS NTAPI RtlInitUnicodeStringEx(UNICODE_STRING *, const u16 *);
IMPORT void NTAPI RtlCopyString(STRING *, const STRING *);
IMPORT void NTAPI RtlCopyUnicodeString(UNICODE_STRING *, const UNICODE_STRING *);
IMPORT int NTAPI RtlCompareString(const STRING *, const STRING *, BOOLEAN);
IMPORT BOOLEAN NTAPI RtlEqualString(const STRING *, const STRING *, BOOLEAN);
IMPORT int NTAPI RtlCompareUnicodeString(const UNICODE_STRING *, const UNICODE_STRING *, BOOLEAN);
IMPORT int NTAPI RtlCompareUnicodeStrings(const u16 *, u64, const u16 *, u64, BOOLEAN);
IMPORT BOOLEAN NTAPI RtlEqualUnicodeString(const UNICODE_STRING *, const UNICODE_STRING *, BOOLEAN);
IMPORT BOOLEAN NTAPI RtlPrefixString(const STRING *, const STRING *, BOOLEAN);
IMPORT BOOLEAN NTAPI RtlPrefixUnicodeString(const UNICODE_STRING *, const UNICODE_STRING *, BOOLEAN);
IMPORT char NTAPI RtlUpperChar(char);
IMPORT void NTAPI RtlUpperString(STRING *, const STRING *);
IMPORT u16 NTAPI RtlUpcaseUnicodeChar(u16);
IMPORT u16 NTAPI RtlDowncaseUnicodeChar(u16);
IMPORT NTSTATUS NTAPI RtlUpcaseUnicodeString(UNICODE_STRING *, const UNICODE_STRING *, BOOLEAN);
IMPORT NTSTATUS NTAPI RtlDowncaseUnicodeString(UNICODE_STRING *, const UNICODE_STRING *, BOOLEAN);
IMPORT NTSTATUS NTAPI RtlAppendStringToString(STRING *, const STRING *);
IMPORT NTSTATUS NTAPI RtlAppendAsciizToString(STRING *, const char *);
IMPORT NTSTATUS NTAPI RtlAppendUnicodeStringToString(UNICODE_STRING *, const UNICODE_STRING *);
IMPORT NTSTATUS NTAPI RtlAppendUnicodeToString(UNICODE_STRING *, const u16 *);
IMPORT BOOLEAN NTAPI RtlCreateUnicodeString(UNICODE_STRING *, const u16 *);
IMPORT BOOLEAN NTAPI RtlCreateUnicodeStringFromAsciiz(UNICODE_STRING *, const char *);
IMPORT NTSTATUS NTAPI RtlDuplicateUnicodeString(u32, const UNICODE_STRING *, UNICODE_STRING *);
IMPORT void NTAPI RtlFreeUnicodeString(UNICODE_STRING *);
IMPORT void NTAPI RtlFreeAnsiString(STRING *);
IMPORT void NTAPI RtlEraseUnicodeString(UNICODE_STRING *);
IMPORT NTSTATUS NTAPI RtlFindCharInUnicodeString(u32, const UNICODE_STRING *, const UNICODE_STRING *, u16 *);
IMPORT NTSTATUS NTAPI RtlHashUnicodeString(const UNICODE_STRING *, BOOLEAN, u32, u32 *);
IMPORT void *NTAPI RtlGetCurrentPeb(void);
IMPORT NTSTATUS NTAPI RtlMultiByteToUnicodeN(u16 *, u32, u32 *, const char *, u32);
IMPORT NTSTATUS NTAPI RtlMultiByteToUnicodeSize(u32 *, const char *, u32);
IMPORT NTSTATUS NTAPI RtlUnicodeToMultiByteN(char *, u32, u32 *, const u16 *, u32);
IMPORT NTSTATUS NTAPI RtlUpcaseUnicodeToMultiByteN(char *, u32, u32 *, const u16 *, u32);
IMPORT NTSTATUS NTAPI RtlUnicodeToMultiByteSize(u32 *, const u16 *, u32);
IMPORT u32 NTAPI RtlAnsiStringToUnicodeSize(const STRING *);
IMPORT u32 NTAPI RtlxAnsiStringToUnicodeSize(const STRING *);
IMPORT u32 NTAPI RtlUnicodeStringToAnsiSize(const UNICODE_STRING *);
IMPORT u32 NTAPI RtlxUnicodeStringToAnsiSize(const UNICODE_STRING *);
IMPORT NTSTATUS NTAPI RtlAnsiStringToUnicodeString(UNICODE_STRING *, const STRING *, BOOLEAN);
IMPORT NTSTATUS NTAPI RtlUnicodeStringToAnsiString(STRING *, const UNICODE_STRING *, BOOLEAN);
IMPORT NTSTATUS NTAPI RtlUpcaseUnicodeStringToAnsiString(STRING *, const UNICODE_STRING *, BOOLEAN);
IMPORT u16 NTAPI RtlAnsiCharToUnicodeChar(u8 **);
IMPORT NTSTATUS NTAPI RtlUTF8ToUnicodeN(u16 *, u32, u32 *, const char *, u32);
IMPORT NTSTATUS NTAPI RtlUnicodeToUTF8N(char *, u32, u32 *, const u16 *, u32);
IMPORT u64 NTAPI RtlCompareMemory(const void *, const void *, u64);
IMPORT u64 NTAPI RtlCompareMemoryUlong(void *, u64, u32);
IMPORT void NTAPI RtlCopyMemory(void *, const void *, u64);
IMPORT void NTAPI RtlMoveMemory(void *, const void *, u64);
IMPORT void NTAPI RtlFillMemory(void *, u64, u8);
IMPORT void NTAPI RtlZeroMemory(void *, u64);
IMPORT NTSTATUS NTAPI RtlCharToInteger(const char *, u32, u32 *);
IMPORT NTSTATUS NTAPI RtlUnicodeStringToInteger(const UNICODE_STRING *, u32, u32 *);
IMPORT NTSTATUS NTAPI RtlIntegerToChar(u32, u32, int, char *);
IMPORT NTSTATUS NTAPI RtlLargeIntegerToChar(const i64 *, u32, int, char *);
IMPORT NTSTATUS NTAPI RtlIntegerToUnicodeString(u32, u32, UNICODE_STRING *);
IMPORT NTSTATUS NTAPI RtlInt64ToUnicodeString(u64, u32, UNICODE_STRING *);
IMPORT u32 NTAPI RtlNtStatusToDosError(NTSTATUS);
IMPORT u32 NTAPI RtlNtStatusToDosErrorNoTeb(NTSTATUS);
IMPORT u32 NTAPI RtlGetLastWin32Error(void);
IMPORT void NTAPI RtlSetLastWin32Error(u32);
IMPORT void NTAPI RtlRestoreLastWin32Error(u32);
IMPORT NTSTATUS NTAPI RtlGetLastNtStatus(void);
IMPORT void NTAPI RtlSetLastWin32ErrorAndNtStatusFromNtStatus(NTSTATUS);
IMPORT void *NTAPI RtlCreateHeap(u32, void *, u64, u64, void *, void *);
IMPORT void *NTAPI RtlDestroyHeap(void *);
IMPORT void *NTAPI RtlAllocateHeap(void *, u32, u64);
IMPORT BOOLEAN NTAPI RtlFreeHeap(void *, u32, void *);
IMPORT void *NTAPI RtlReAllocateHeap(void *, u32, void *, u64);
IMPORT u64 NTAPI RtlSizeHeap(void *, u32, void *);
IMPORT BOOLEAN NTAPI RtlValidateHeap(void *, u32, void *);
IMPORT BOOLEAN NTAPI RtlLockHeap(void *);
IMPORT BOOLEAN NTAPI RtlUnlockHeap(void *);
IMPORT u32 NTAPI RtlGetProcessHeaps(u32, void **);
IMPORT NTSTATUS NTAPI RtlQueryHeapInformation(void *, u32, void *, u64, u64 *);
IMPORT NTSTATUS NTAPI RtlSetHeapInformation(void *, u32, void *, u64);
IMPORT NTSTATUS NTAPI RtlInitializeCriticalSection(void *);
IMPORT NTSTATUS NTAPI RtlInitializeCriticalSectionAndSpinCount(void *, u32);
IMPORT NTSTATUS NTAPI RtlInitializeCriticalSectionEx(void *, u32, u32);
IMPORT NTSTATUS NTAPI RtlDeleteCriticalSection(void *);
IMPORT NTSTATUS NTAPI RtlEnterCriticalSection(void *);
IMPORT NTSTATUS NTAPI RtlLeaveCriticalSection(void *);
IMPORT BOOLEAN NTAPI RtlTryEnterCriticalSection(void *);
IMPORT u32 NTAPI RtlIsCriticalSectionLocked(void *);
IMPORT u32 NTAPI RtlIsCriticalSectionLockedByThread(void *);
IMPORT u32 NTAPI RtlSetCriticalSectionSpinCount(void *, u32);
IMPORT NTSTATUS NTAPI ZwWriteFile(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, const void *, u32, i64 *, u32 *);
IMPORT NTSTATUS NTAPI ZwReadFile(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, u32, i64 *, u32 *);
IMPORT NTSTATUS NTAPI ZwCreateFile(HANDLE *, u32, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, i64 *, u32, u32, u32, u32,
                                   void *, u32);
IMPORT NTSTATUS NTAPI ZwOpenFile(HANDLE *, u32, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, u32, u32);
IMPORT NTSTATUS NTAPI ZwClose(HANDLE);
IMPORT NTSTATUS NTAPI ZwQueryInformationFile(HANDLE, IO_STATUS_BLOCK *, void *, u32, u32);
IMPORT NTSTATUS NTAPI ZwSetInformationFile(HANDLE, IO_STATUS_BLOCK *, void *, u32, u32);
IMPORT NTSTATUS NTAPI ZwQueryInformationProcess(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI ZwQuerySystemInformation(u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI ZwAllocateVirtualMemory(HANDLE, void **, u64, u64 *, u32, u32);
IMPORT NTSTATUS NTAPI ZwFreeVirtualMemory(HANDLE, void **, u64 *, u32);
IMPORT NTSTATUS NTAPI ZwProtectVirtualMemory(HANDLE, void **, u64 *, u32, u32 *);
IMPORT NTSTATUS NTAPI ZwQueryVirtualMemory(HANDLE, void *, u32, void *, u64, u64 *);
IMPORT NTSTATUS NTAPI ZwTerminateProcess(HANDLE, NTSTATUS);

static void *process_heap(void) { return *(void **)(peb() + 0x30); }

/// `label "text"` for a counted byte string.
static void show_str(const char *label, const STRING *s) {
    out(label);
    out(" \"");
    out_n(s->Buffer, s->Length);
    out("\" len ");
    dec(s->Length);
    out(" max ");
    dec(s->MaximumLength);
    out("\n");
}

/// `label "text"` for a UNICODE_STRING, non-ASCII units as \uXXXX.
static void show_us(const char *label, const UNICODE_STRING *s) {
    out(label);
    out(" \"");
    for (int i = 0; i < s->Length / 2; i++) {
        u16 c = s->Buffer[i];
        if (c >= 0x20 && c < 0x7F) {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            out("\\u");
            hex(c);
        }
    }
    out("\" len ");
    dec(s->Length);
    out(" max ");
    dec(s->MaximumLength);
    out("\n");
}

static void show_dec(const char *label, i64 v) {
    out(label);
    out(" ");
    dec(v);
    out("\n");
}

static void strings(void) {
    STRING a, b;
    UNICODE_STRING u, v;
    static char abuf[32];
    static u16 ubuf[32];

    RtlInitString(&a, "Hello");
    show_str("init string", &a);
    RtlInitAnsiString(&a, 0);
    show_dec("init ansi null len", a.Length);
    RtlInitAnsiString(&a, "abc");
    show("init ansi string ex", RtlInitAnsiStringEx(&b, "ABD"));
    RtlInitUnicodeString(&u, L"Wide");
    show_us("init unicode", &u);
    show("init unicode ex", RtlInitUnicodeStringEx(&v, L"WIDE"));

    show_dec("compare string", RtlCompareString(&a, &b, 0));
    show_dec("compare string ci", RtlCompareString(&a, &b, 1));
    RtlInitAnsiString(&b, "ABC");
    show_dec("equal string ci", RtlEqualString(&a, &b, 1));
    show_dec("equal string", RtlEqualString(&a, &b, 0));
    RtlInitAnsiString(&b, "abcdef");
    show_dec("prefix string", RtlPrefixString(&a, &b, 0));
    show_dec("prefix string reversed", RtlPrefixString(&b, &a, 0));
    show_dec("compare unicode", RtlCompareUnicodeString(&u, &v, 0));
    show_dec("compare unicode ci", RtlCompareUnicodeString(&u, &v, 1));
    show_dec("equal unicode ci", RtlEqualUnicodeString(&u, &v, 1));
    show_dec("compare unicode strings", RtlCompareUnicodeStrings(L"abc", 3, L"abcd", 4, 0));
    show_dec("compare unicode strings ci", RtlCompareUnicodeStrings(L"ABc", 3, L"abC", 3, 1));
    RtlInitUnicodeString(&v, L"wi");
    show_dec("prefix unicode ci", RtlPrefixUnicodeString(&v, &u, 1));
    show_dec("prefix unicode", RtlPrefixUnicodeString(&v, &u, 0));

    show("upper char", (u8)RtlUpperChar('q'));
    show("upper char e acute", (u8)RtlUpperChar((char)0xE9));
    show("upper char sharp s", (u8)RtlUpperChar((char)0xDF));
    static const u16 up[] = {'a', 0xE9, 0xFF, 0xDF, 0x3B1, 0x430, 0x101, '5'};
    for (int i = 0; i < 8; i++) {
        out("upcase ");
        hex(up[i]);
        show("", RtlUpcaseUnicodeChar(up[i]));
    }
    static const u16 down[] = {'A', 0xC9, 0x391, 0x410, 0x100, 0x178, '#'};
    for (int i = 0; i < 7; i++) {
        out("downcase ");
        hex(down[i]);
        show("", RtlDowncaseUnicodeChar(down[i]));
    }

    // Copy, upper, append.
    STRING d = {0, sizeof abuf, abuf};
    RtlInitAnsiString(&a, "copy me");
    RtlCopyString(&d, &a);
    show_str("copy string", &d);
    RtlCopyString(&d, 0);
    show_dec("copy null string", d.Length);
    STRING small = {0, 4, abuf};
    RtlCopyString(&small, &a);
    show_str("copy truncated", &small);
    RtlInitAnsiString(&a, "upper ME");
    d.Length = 0;
    RtlUpperString(&d, &a);
    show_str("upper string", &d);
    show("append string", RtlAppendStringToString(&d, &a));
    show_str("appended", &d);
    show("append asciiz", RtlAppendAsciizToString(&d, "!!"));
    show("append too long", RtlAppendAsciizToString(&d, "0123456789abcdef"));
    show_str("unchanged", &d);

    UNICODE_STRING w = {0, sizeof ubuf, ubuf};
    RtlInitUnicodeString(&u, L"Unicode");
    RtlCopyUnicodeString(&w, &u);
    show_us("copy unicode", &w);
    show("terminated", ubuf[7]);
    show("append unicode string", RtlAppendUnicodeStringToString(&w, &u));
    show("append unicode", RtlAppendUnicodeToString(&w, L"!"));
    show_us("appended unicode", &w);
    show("append unicode too long", RtlAppendUnicodeToString(&w, L"0123456789abcdef0123"));

    UNICODE_STRING x = {0, 0, 0};
    RtlInitUnicodeString(&u, L"MiXeD \x00e9t\x00c9");
    show("upcase unicode string alloc", RtlUpcaseUnicodeString(&x, &u, 1));
    show_us("upcased", &x);
    RtlFreeUnicodeString(&x);
    show_dec("freed len", x.Length);
    w.Length = 0;
    show("downcase unicode string", RtlDowncaseUnicodeString(&w, &u, 0));
    show_us("downcased", &w);
    UNICODE_STRING tiny = {0, 4, ubuf};
    show("downcase too small", RtlDowncaseUnicodeString(&tiny, &u, 0));

    show_dec("create unicode", RtlCreateUnicodeString(&x, L"created"));
    show_us("created", &x);
    RtlFreeUnicodeString(&x);
    show_dec("create from asciiz", RtlCreateUnicodeStringFromAsciiz(&x, "from ascii"));
    show_us("created from ascii", &x);
    RtlEraseUnicodeString(&x);
    show_dec("erased len", x.Length);
    show("erased first unit", x.Buffer[0]);
    RtlFreeUnicodeString(&x);

    RtlInitUnicodeString(&u, L"dup");
    show("duplicate", RtlDuplicateUnicodeString(1, &u, &x));
    show_us("duplicated", &x);
    show("duplicate terminated", x.Buffer[3]);
    RtlFreeUnicodeString(&x);
    UNICODE_STRING empty = {0, 0, 0};
    show("duplicate empty", RtlDuplicateUnicodeString(0, &empty, &x));
    show_dec("duplicate empty len", x.Length);
    check("duplicate empty buffer null", x.Buffer == 0);
    show("duplicate bad flags", RtlDuplicateUnicodeString(4, &u, &x));

    // Find, hash, validate.
    u16 pos = 0xFFFF;
    RtlInitUnicodeString(&u, L"a,b;c");
    RtlInitUnicodeString(&v, L";,");
    show("find", RtlFindCharInUnicodeString(0, &u, &v, &pos));
    show_dec("find position", pos);
    show("find from end", RtlFindCharInUnicodeString(1, &u, &v, &pos));
    show_dec("find from end position", pos);
    show("find complement", RtlFindCharInUnicodeString(2, &u, &v, &pos));
    show_dec("find complement position", pos);
    RtlInitUnicodeString(&v, L"Z");
    show("find missing", RtlFindCharInUnicodeString(0, &u, &v, &pos));
    show_dec("find missing position", pos);

    u32 h = 0;
    RtlInitUnicodeString(&u, L"Hello");
    show("hash", RtlHashUnicodeString(&u, 0, 1, &h));
    show("hash value", h);
    RtlHashUnicodeString(&u, 1, 0, &h);
    show("hash case insensitive", h);
    show("hash bad algorithm", RtlHashUnicodeString(&u, 0, 7, &h));
    check("current peb", RtlGetCurrentPeb() == peb());
}

static void conversions(void) {
    static u16 wbuf[32];
    static char cbuf[32];
    u32 n = 0;
    static const char ansi[] = "A\x80\xE9\x81z";
    show("mb to unicode", RtlMultiByteToUnicodeN(wbuf, sizeof wbuf, &n, ansi, 5));
    show("mb to unicode bytes", n);
    for (int i = 0; i < 5; i++)
        show("  unit", wbuf[i]);
    show("mb to unicode short", RtlMultiByteToUnicodeN(wbuf, 4, &n, ansi, 5));
    show("mb to unicode short bytes", n);
    show("mb to unicode size", RtlMultiByteToUnicodeSize(&n, ansi, 5));
    show("mb to unicode size bytes", n);
    static const u16 wide[] = {'a', 0x20AC, 0xE9, 0x4E00, 0x153, 'Z'};
    show("unicode to mb", RtlUnicodeToMultiByteN(cbuf, sizeof cbuf, &n, wide, sizeof wide));
    show("unicode to mb bytes", n);
    for (u32 i = 0; i < n; i++)
        show("  byte", (u8)cbuf[i]);
    show("upcase unicode to mb", RtlUpcaseUnicodeToMultiByteN(cbuf, 3, &n, wide, sizeof wide));
    show("upcase unicode to mb bytes", n);
    for (u32 i = 0; i < n; i++)
        show("  byte", (u8)cbuf[i]);
    show("unicode to mb size", RtlUnicodeToMultiByteSize(&n, wide, sizeof wide));
    show("unicode to mb size bytes", n);

    STRING a;
    UNICODE_STRING u, x = {0, 0, 0};
    RtlInitAnsiString(&a, "Caf\xE9");
    show("ansi to unicode size", RtlAnsiStringToUnicodeSize(&a));
    show("x ansi to unicode size", RtlxAnsiStringToUnicodeSize(&a));
    show("ansi to unicode alloc", RtlAnsiStringToUnicodeString(&x, &a, 1));
    show_us("ansi to unicode", &x);
    show("ansi to unicode terminated", x.Buffer[4]);
    RtlFreeUnicodeString(&x);
    UNICODE_STRING tiny = {0, 6, wbuf};
    show("ansi to unicode too small", RtlAnsiStringToUnicodeString(&tiny, &a, 0));
    show_dec("ansi to unicode too small len", tiny.Length);

    STRING s = {0, 0, 0};
    RtlInitUnicodeString(&u, L"Na\x00efve \x20ac");
    show("unicode to ansi size", RtlUnicodeStringToAnsiSize(&u));
    show("x unicode to ansi size", RtlxUnicodeStringToAnsiSize(&u));
    show("unicode to ansi alloc", RtlUnicodeStringToAnsiString(&s, &u, 1));
    show_str("unicode to ansi", &s);
    RtlFreeAnsiString(&s);
    STRING small = {0, 4, cbuf};
    show("unicode to ansi truncated", RtlUnicodeStringToAnsiString(&small, &u, 0));
    show_str("truncated", &small);
    show("truncated terminator", (u8)cbuf[3]);
    show("upcase unicode to ansi alloc", RtlUpcaseUnicodeStringToAnsiString(&s, &u, 1));
    show_str("upcased ansi", &s);
    RtlFreeAnsiString(&s);

    u8 *p = (u8 *)"\x80z";
    u16 c1 = RtlAnsiCharToUnicodeChar(&p);
    u16 c2 = RtlAnsiCharToUnicodeChar(&p);
    show("ansi char 1", c1);
    show("ansi char 2", c2);

    // UTF-8.
    static const char utf8[] = "a\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80";
    show("utf8 to unicode", RtlUTF8ToUnicodeN(wbuf, sizeof wbuf, &n, utf8, sizeof utf8 - 1));
    show("utf8 to unicode bytes", n);
    for (u32 i = 0; i < n / 2; i++)
        show("  unit", wbuf[i]);
    show("utf8 count", RtlUTF8ToUnicodeN(0, 0, &n, utf8, sizeof utf8 - 1));
    show("utf8 count bytes", n);
    show("utf8 invalid", RtlUTF8ToUnicodeN(wbuf, sizeof wbuf, &n, "x\xffy", 3));
    show("utf8 invalid bytes", n);
    show("  replaced", wbuf[1]);
    show("utf8 short", RtlUTF8ToUnicodeN(wbuf, 4, &n, utf8, sizeof utf8 - 1));
    show("utf8 short bytes", n);
    show("utf8 null source", RtlUTF8ToUnicodeN(wbuf, 4, &n, 0, 3));
    show("utf8 null length", RtlUTF8ToUnicodeN(wbuf, 4, 0, utf8, 3));
    static const u16 w2[] = {'a', 0xE9, 0x20AC, 0xD83D, 0xDE00};
    show("unicode to utf8", RtlUnicodeToUTF8N(cbuf, sizeof cbuf, &n, w2, sizeof w2));
    show("unicode to utf8 bytes", n);
    for (u32 i = 0; i < n; i++)
        show("  byte", (u8)cbuf[i]);
    static const u16 lone[] = {'a', 0xD800, 'b'};
    show("unicode to utf8 lone surrogate", RtlUnicodeToUTF8N(cbuf, sizeof cbuf, &n, lone, sizeof lone));
    show("lone surrogate bytes", n);
    show("unicode to utf8 count", RtlUnicodeToUTF8N(0, 0, &n, w2, sizeof w2));
    show("unicode to utf8 count bytes", n);
    show("unicode to utf8 short", RtlUnicodeToUTF8N(cbuf, 4, &n, w2, sizeof w2));
    show("unicode to utf8 short bytes", n);

}

static void numbers(void) {
    static const struct {
        const char *s;
        u32 base;
    } in[] = {{"  123", 0}, {"-42", 10}, {"+0x1F", 0}, {"0b101", 0}, {"0o17", 0}, {"ff", 16},
              {"0x1F", 16}, {"12abc", 10}, {"", 0}, {"4294967296", 10}, {"7", 7}};
    for (int i = 0; i < 11; i++) {
        u32 v = 0xDEAD;
        NTSTATUS s = RtlCharToInteger(in[i].s, in[i].base, &v);
        out("char to integer \"");
        out(in[i].s);
        out("\" base ");
        dec(in[i].base);
        out(": ");
        hex((u32)s);
        out(" ");
        dec((int)v);
        out("\n");
    }
    UNICODE_STRING u;
    u32 v = 0;
    RtlInitUnicodeString(&u, L" -0x10");
    show("unicode to integer", RtlUnicodeStringToInteger(&u, 0, &v));
    show_dec("unicode to integer value", (int)v);

    static char buf[40];
    for (int i = 0; i < 40; i++)
        buf[i] = '#';
    show("integer to char", RtlIntegerToChar(255, 16, 8, buf));
    out_n(buf, 4);
    out("\n");
    show("integer to char exact", RtlIntegerToChar(1234, 10, 4, buf + 10));
    out_n(buf + 10, 5);
    out("\n");
    show("integer to char short", RtlIntegerToChar(12345, 0, 3, buf + 20));
    show("integer to char base", RtlIntegerToChar(5, 3, 8, buf));
    i64 big = -1;
    show("large integer to char", RtlLargeIntegerToChar(&big, 10, 40, buf));
    out(buf);
    out("\n");
    big = 0x123456789ALL;
    RtlLargeIntegerToChar(&big, 2, 40, buf);
    out(buf);
    out("\n");

    static u16 wbuf[24];
    UNICODE_STRING w = {0, sizeof wbuf, wbuf};
    show("integer to unicode", RtlIntegerToUnicodeString(4096, 8, &w));
    show_us("integer to unicode", &w);
    show("int64 to unicode", RtlInt64ToUnicodeString(0xFFFFFFFFFFFFFFFFULL, 16, &w));
    show_us("int64 to unicode", &w);
    UNICODE_STRING small = {0, 6, wbuf};
    show("integer to unicode short", RtlIntegerToUnicodeString(123, 10, &small));
    show_dec("short len", small.Length);
}

static void errors(void) {
    static const u32 statuses[] = {
        0x00000000, 0x00000102, 0x00000103, 0x00000107, 0x40000000, 0x80000002, 0x80000005, 0x80000006,
        0x8000001A, 0xC0000001, 0xC0000002, 0xC0000003, 0xC0000004, 0xC0000005, 0xC0000008, 0xC000000B,
        0xC000000D, 0xC000000E, 0xC000000F, 0xC0000010, 0xC0000011, 0xC0000017, 0xC0000018, 0xC0000019,
        0xC000001A, 0xC000001B, 0xC0000022, 0xC0000023, 0xC0000024, 0xC000002D, 0xC0000030, 0xC0000033,
        0xC0000034, 0xC0000035, 0xC0000039, 0xC000003A, 0xC000003B, 0xC0000043, 0xC0000045, 0xC0000056,
        0xC0000061, 0xC000007A, 0xC000007B, 0xC000007F, 0xC000009A, 0xC000009F, 0xC00000A0, 0xC00000BA,
        0xC00000BB, 0xC00000D4, 0xC00000E5, 0xC00000EF, 0xC00000F1, 0xC00000FA, 0xC00000FD, 0xC0000101,
        0xC0000103, 0xC0000106, 0xC0000120, 0xC0000121, 0xC0000123, 0xC0000135, 0xC0000138, 0xC0000139,
        0xC000014B, 0xC0000225, 0xC0070057, 0xC0FFEE00, 0xE0000001,
        // M4
        0x4000000E, 0xC000001D, 0xC0000054, 0xC0000055, 0xC0000059, 0xC000007E, 0xC0000094, 0xC0000100, 0xC0000141,
        0xC0000142, 0xC00001A1, 0xC0000235,
    };
    for (unsigned i = 0; i < sizeof statuses / sizeof statuses[0]; i++) {
        out("status ");
        hex(statuses[i]);
        out(" -> ");
        dec(RtlNtStatusToDosErrorNoTeb((NTSTATUS)statuses[i]));
        out("\n");
    }
    show_dec("to dos error", RtlNtStatusToDosError((NTSTATUS)0xC0000034));
    show("last status", (u32)RtlGetLastNtStatus());
    RtlSetLastWin32Error(42);
    show_dec("last error", RtlGetLastWin32Error());
    check("last error in the teb", *(u32 *)(teb() + 0x68) == 42);
    RtlRestoreLastWin32Error(43);
    show_dec("restored", RtlGetLastWin32Error());
    RtlSetLastWin32ErrorAndNtStatusFromNtStatus((NTSTATUS)0xC000003A);
    show_dec("error from status", RtlGetLastWin32Error());
    show("status from status", (u32)RtlGetLastNtStatus());
}

static void memory(void) {
    static u8 a[16], b[16];
    for (int i = 0; i < 16; i++)
        a[i] = b[i] = (u8)i;
    b[11] = 99;
    show_dec("compare memory", RtlCompareMemory(a, b, 16));
    static u32 pat[4] = {7, 7, 7, 8};
    show_dec("compare memory ulong", RtlCompareMemoryUlong(pat, 14, 7));
    show_dec("compare memory ulong all", RtlCompareMemoryUlong(pat, 11, 7));
    RtlCopyMemory(b, a, 16);
    show_dec("copied", RtlCompareMemory(a, b, 16));
    RtlMoveMemory(a + 2, a, 8);
    show_dec("moved", a[9]);
    RtlFillMemory(a, 4, 0x5A);
    show("filled", a[3]);
    RtlZeroMemory(a, 16);
    show_dec("zeroed", RtlCompareMemoryUlong(a, 16, 0));
}

static void heaps(void) {
    void *ph = process_heap();
    check("process heap", ph != 0);
    void *heaps[16];
    u32 n = RtlGetProcessHeaps(16, heaps);
    int found = 0;
    for (u32 i = 0; i < n && i < 16; i++)
        found |= heaps[i] == ph;
    check("process heap listed", n >= 1 && found);
    void *h = RtlCreateHeap(2, 0, 0, 0, 0, 0);
    check("created", h != 0);
    char *p = RtlAllocateHeap(h, 8, 100);
    check("allocated", p != 0);
    int zero = 1;
    for (int i = 0; i < 100; i++)
        zero &= p[i] == 0;
    check("zeroed", zero);
    show_dec("size", RtlSizeHeap(h, 0, p));
    for (int i = 0; i < 100; i++)
        p[i] = (char)i;
    p = RtlReAllocateHeap(h, 0, p, 5000);
    check("reallocated", p != 0 && p[99] == 99);
    show_dec("reallocated size", RtlSizeHeap(h, 0, p));
    p = RtlReAllocateHeap(h, 0, p, 10);
    show_dec("shrunk size", RtlSizeHeap(h, 0, p));
    check("still there", p[9] == 9);
    char *big = RtlAllocateHeap(h, 0, 3 << 20);
    check("big", big != 0);
    big[(3 << 20) - 1] = 1;
    show_dec("big size", RtlSizeHeap(h, 0, big));
    show_dec("validate", RtlValidateHeap(h, 0, 0) != 0);
    show_dec("validate block", RtlValidateHeap(h, 0, p) != 0);
    show_dec("lock", RtlLockHeap(h) != 0);
    show_dec("unlock", RtlUnlockHeap(h) != 0);
    show_dec("free", RtlFreeHeap(h, 0, p) != 0);
    show_dec("free big", RtlFreeHeap(h, 0, big) != 0);
    show_dec("free null", RtlFreeHeap(h, 0, 0) != 0);
    u32 info = 0xFF;
    u64 rl = 0;
    show("query heap information", RtlQueryHeapInformation(h, 0, &info, sizeof info, &rl));
    show_dec("query heap information length", rl);
    show("query heap information short", RtlQueryHeapInformation(h, 0, &info, 2, &rl));
    show("set termination on corruption", RtlSetHeapInformation(0, 1, 0, 0));
    u32 lfh = 2;
    show("set compatibility", RtlSetHeapInformation(h, 0, &lfh, sizeof lfh));
    check("destroyed", RtlDestroyHeap(h) == 0);
    check("process heap not destroyed", RtlDestroyHeap(ph) == ph);
    // Allocations in the process heap after all that.
    char *q = RtlAllocateHeap(ph, 0, 64);
    check("process heap works", q != 0 && RtlFreeHeap(ph, 0, q));
}

static void critical_sections(void) {
    u64 cs[5];
    u64 tid = *(u64 *)(teb() + 0x48);
    show("init", RtlInitializeCriticalSection(cs));
    show_dec("locked", RtlIsCriticalSectionLocked(cs));
    show("enter", RtlEnterCriticalSection(cs));
    show("enter again", RtlEnterCriticalSection(cs));
    show_dec("recursion field", ((int *)cs)[3]);
    check("owner", cs[2] == tid);
    show_dec("locked", RtlIsCriticalSectionLocked(cs) != 0);
    show_dec("locked by thread", RtlIsCriticalSectionLockedByThread(cs) != 0);
    show_dec("try enter", RtlTryEnterCriticalSection(cs) != 0);
    show_dec("recursion field", ((int *)cs)[3]);
    for (int i = 0; i < 3; i++)
        show("leave", RtlLeaveCriticalSection(cs));
    show_dec("locked after leave", RtlIsCriticalSectionLocked(cs));
    show_dec("locked by thread after leave", RtlIsCriticalSectionLockedByThread(cs));
    show_dec("try enter free", RtlTryEnterCriticalSection(cs) != 0);
    RtlLeaveCriticalSection(cs);
    show("delete", RtlDeleteCriticalSection(cs));
    show("init with spin count", RtlInitializeCriticalSectionAndSpinCount(cs, 4000));
    show_dec("set spin count", RtlSetCriticalSectionSpinCount(cs, 10));
    show_dec("spin count", RtlSetCriticalSectionSpinCount(cs, 0));
    RtlDeleteCriticalSection(cs);
    show("init ex", RtlInitializeCriticalSectionEx(cs, 0, 0));
    RtlDeleteCriticalSection(cs);
}

static void zw_aliases(void) {
    IO_STATUS_BLOCK io;
    HANDLE h = 0;
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    static char buf[16];
    RtlInitUnicodeString(&name, L"\\??\\C:\\work\\zw.txt");
    attrs(&oa, &name, 0);
    show("zw create", ZwCreateFile(&h, 0xC0100000, &oa, &io, 0, 0x80, 0, 2, 0x60, 0, 0));
    show("zw write", ZwWriteFile(h, 0, 0, 0, &io, "zw ok\n", 6, 0, 0));
    i64 pos = 3;
    show("zw set information", ZwSetInformationFile(h, &io, &pos, 8, 14));
    show("zw read", ZwReadFile(h, 0, 0, 0, &io, buf, 16, 0, 0));
    out_n(buf, (u32)io.Information);
    show("zw query information", ZwQueryInformationFile(h, &io, &pos, 8, 14));
    show_dec("zw position", pos);
    show("zw close", ZwClose(h));
    show("zw open", ZwOpenFile(&h, 0x80100000, &oa, &io, 7, 0x60));
    ZwClose(h);
    u64 pbi[6];
    u32 len;
    show("zw query process", ZwQueryInformationProcess(CURRENT_PROCESS, 0, pbi, sizeof pbi, &len));
    u32 sbi[16];
    show("zw query system", ZwQuerySystemInformation(0, sbi, sizeof sbi, &len));
    void *base = 0;
    u64 size = 0x1000;
    show("zw allocate", ZwAllocateVirtualMemory(CURRENT_PROCESS, &base, 0, &size, 0x3000, 4));
    u32 old;
    show("zw protect", ZwProtectVirtualMemory(CURRENT_PROCESS, &base, &size, 2, &old));
    u64 mbi[6];
    show("zw query", ZwQueryVirtualMemory(CURRENT_PROCESS, base, 0, mbi, sizeof mbi, 0));
    size = 0;
    show("zw free", ZwFreeVirtualMemory(CURRENT_PROCESS, &base, &size, 0x8000));
}

void entry(void) {
    strings();
    conversions();
    numbers();
    errors();
    memory();
    heaps();
    critical_sections();
    zw_aliases();
    out("done\n");
    ZwTerminateProcess(CURRENT_PROCESS, 0);
}
