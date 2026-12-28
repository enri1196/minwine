// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// M3, M4: the ntdll exports the pinned Wine (11.20) does not implement, so the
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
IMPORT BOOLEAN NTAPI RtlIsNameInExpression(UNICODE_STRING *, UNICODE_STRING *, BOOLEAN, u16 *);
IMPORT BOOLEAN NTAPI RtlDoesNameContainWildCards(UNICODE_STRING *);
IMPORT u32 NTAPI RtlGetCurrentProcessorNumber(void);
IMPORT u64 NTAPI RtlGetInterruptTimePrecise(u64 *);
IMPORT NTSTATUS NTAPI RtlImageNtHeaderEx(u32, void *, u64, void **);
IMPORT u32 NTAPI RtlTryAcquirePebLock(void);
IMPORT void NTAPI RtlReleasePebLock(void);
IMPORT void *NTAPI RtlGetFrame(void);
IMPORT void NTAPI RtlPushFrame(void *);
IMPORT void NTAPI RtlPopFrame(void *);
IMPORT NTSTATUS NTAPI NtQueryDirectoryFileEx(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, u32, u32, u32,
                                             UNICODE_STRING *);
IMPORT NTSTATUS NTAPI NtLockFile(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, i64 *, i64 *, u32, BOOLEAN, BOOLEAN);
IMPORT NTSTATUS NTAPI NtUnlockFile(HANDLE, IO_STATUS_BLOCK *, i64 *, i64 *, u32);
IMPORT NTSTATUS NTAPI ZwLockFile(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, i64 *, i64 *, u32, BOOLEAN, BOOLEAN);
IMPORT NTSTATUS NTAPI ZwUnlockFile(HANDLE, IO_STATUS_BLOCK *, i64 *, i64 *, u32);
IMPORT NTSTATUS NTAPI NtSetInformationObject(HANDLE, u32, void *, u32);
IMPORT NTSTATUS NTAPI NtQueryVolumeInformationFile(HANDLE, IO_STATUS_BLOCK *, void *, u32, u32);
IMPORT NTSTATUS NTAPI ZwQueryDirectoryFileEx(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, u32, u32, u32,
                                             UNICODE_STRING *);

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
    // RTL_CRITICAL_SECTION (winnt.h, x64) as the program reads it:
    // RecursionCount (LONG) at 12 and OwningThread (HANDLE) at 16, which
    // holds the owner's TEB.ClientId.UniqueThread (0x48). The SDK's layout;
    // the thread id in OwningThread is Wine's and ReactOS's reading of the
    // field, not observed on a native run.
    expect("RTL_CRITICAL_SECTION.RecursionCount held", ((u32 *)cs)[3] == 2);
    expect("RTL_CRITICAL_SECTION.OwningThread held", cs[2] == *(u64 *)(teb() + 0x48));
    RtlLeaveCriticalSection(cs);
    RtlLeaveCriticalSection(cs);
    expect("RtlGetCriticalSectionRecursionCount released", RtlGetCriticalSectionRecursionCount(cs) == 0);
    RtlDeleteCriticalSection(cs);
}

// TEB_ACTIVE_FRAME (phnt ntpebteb.h, x64): ULONG Flags, then Previous at 8
// and Context at 16; TEB.ActiveFrame at 0x17C0 heads the list. phnt's and
// ReactOS's layout and push/pop (Previous takes the old head, the TEB the
// frame); not observed on a native run.
typedef struct active_frame {
    u32 flags;
    struct active_frame *previous;
    void *context;
} active_frame;

static void active_frames(void) {
    active_frame *outer = RtlGetFrame();
    active_frame a = {1, (active_frame *)0x1111, (void *)0xA}, b = {2, (active_frame *)0x2222, (void *)0xB};
    RtlPushFrame(&a);
    expect("RtlPushFrame: Previous at 8 is the old head", a.previous == outer);
    expect("RtlGetFrame: the pushed frame", RtlGetFrame() == &a);
    expect("TEB.ActiveFrame at 0x17C0: the pushed frame", *(active_frame **)(teb() + 0x17C0) == &a);
    RtlPushFrame(&b);
    expect("RtlPushFrame twice: chains the first", b.previous == &a && RtlGetFrame() == &b);
    expect("RtlPushFrame: Flags and Context untouched", a.flags == 1 && a.context == (void *)0xA && b.flags == 2 &&
                                                            b.context == (void *)0xB);
    RtlPopFrame(&b);
    expect("RtlPopFrame: the previous frame again", RtlGetFrame() == &a);
    RtlPopFrame(&a);
    expect("RtlPopFrame: the old head again", RtlGetFrame() == outer);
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

static void wildcards(void) {
    UNICODE_STRING e, n;
    RtlInitUnicodeString(&e, L"*.TXT");
    RtlInitUnicodeString(&n, L"notes.txt");
    expect("RtlIsNameInExpression ignoring case", RtlIsNameInExpression(&e, &n, 1, 0));
    // With IgnoreCase FALSE the name is compared as given; the expression
    // must already be upper case for a case-insensitive match.
    expect("RtlIsNameInExpression case sensitive", !RtlIsNameInExpression(&e, &n, 0, 0));
    RtlInitUnicodeString(&e, L"a?c");
    RtlInitUnicodeString(&n, L"abc");
    expect("RtlIsNameInExpression ?", RtlIsNameInExpression(&e, &n, 0, 0));
    RtlInitUnicodeString(&n, L"ac");
    expect("RtlIsNameInExpression ? needs a character", !RtlIsNameInExpression(&e, &n, 0, 0));
    // DOS_STAR (<) matches up to the last dot, DOS_DOT (") a dot or the end.
    static const u16 dos[] = {'<', '"', 'T', 'X', 'T', 0};
    RtlInitUnicodeString(&e, dos);
    RtlInitUnicodeString(&n, L"A.B.TXT");
    expect("RtlIsNameInExpression DOS_STAR DOS_DOT", RtlIsNameInExpression(&e, &n, 0, 0));
    RtlInitUnicodeString(&e, L"a*b");
    expect("RtlDoesNameContainWildCards *", RtlDoesNameContainWildCards(&e));
    RtlInitUnicodeString(&e, L"plain.txt");
    expect("RtlDoesNameContainWildCards none", !RtlDoesNameContainWildCards(&e));
}

static void process_bits(void) {
    expect("RtlGetCurrentProcessorNumber", RtlGetCurrentProcessorNumber() < 64);
    u64 qpc = 0, t1 = RtlGetInterruptTimePrecise(&qpc), t2 = RtlGetInterruptTimePrecise(0);
    expect("RtlGetInterruptTimePrecise", t1 > 0 && t2 >= t1 && qpc > 0);
    // The interrupt time is KUSER_SHARED_DATA's, give or take a tick.
    u64 kusd = *(volatile u64 *)0x7FFE0008;
    expect("RtlGetInterruptTimePrecise matches the shared page", kusd + 200000 > t1 && t1 + 200000 > kusd);
    expect("RtlTryAcquirePebLock", RtlTryAcquirePebLock());
    RtlReleasePebLock();

    void *base = *(void **)(peb() + 0x10), *nt = 0;
    expect("RtlImageNtHeaderEx", RtlImageNtHeaderEx(0, base, 0x1000, &nt) == STATUS_SUCCESS &&
                                     nt == (char *)base + *(u32 *)((char *)base + 0x3C));
    expect("RtlImageNtHeaderEx size check", RtlImageNtHeaderEx(0, base, 0x40, &nt) == (NTSTATUS)0xC000007B);
    expect("RtlImageNtHeaderEx no size check", RtlImageNtHeaderEx(1, base, 0x40, &nt) == STATUS_SUCCESS);
    // 2 is a flag of Windows' (native run A35, D1428).
    expect("RtlImageNtHeaderEx bad flags", RtlImageNtHeaderEx(4, base, 0x1000, &nt) == STATUS_INVALID_PARAMETER);
}

static void directory_ex(void) {
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK io;
    HANDLE dir = 0;
    RtlInitUnicodeString(&name, L"\\??\\C:\\work");
    attrs(&oa, &name, 0);
    // FILE_LIST_DIRECTORY | SYNCHRONIZE; FILE_DIRECTORY_FILE |
    // FILE_SYNCHRONOUS_IO_NONALERT.
    expect("open C:\\work", NtOpenFile(&dir, 0x100001, &oa, &io, 7, 0x21) == STATUS_SUCCESS);
    static u32 info[64];
    // FileNamesInformation (12), SL_RESTART_SCAN | SL_RETURN_SINGLE_ENTRY.
    NTSTATUS s = NtQueryDirectoryFileEx(dir, 0, 0, 0, &io, info, sizeof info, 12, 3, 0);
    expect("NtQueryDirectoryFileEx first entry", s == STATUS_SUCCESS && info[0] == 0 && info[2] == 2 &&
                                                     *(u16 *)&info[3] == '.');
    s = ZwQueryDirectoryFileEx(dir, 0, 0, 0, &io, info, sizeof info, 12, 2, 0);
    expect("ZwQueryDirectoryFileEx second entry", s == STATUS_SUCCESS && info[2] == 4);
    s = NtQueryDirectoryFileEx(dir, 0, 0, 0, &io, info, sizeof info, 12, 0, 0);
    expect("NtQueryDirectoryFileEx end", s == (NTSTATUS)0x80000006);
    UNICODE_STRING pattern;
    RtlInitUnicodeString(&pattern, L"*.none");
    s = NtQueryDirectoryFileEx(dir, 0, 0, 0, &io, info, sizeof info, 12, 1, &pattern);
    expect("NtQueryDirectoryFileEx no match", s == (NTSTATUS)0xC000000F);
    // SL_INDEX_SPECIFIED is not supported.
    s = NtQueryDirectoryFileEx(dir, 0, 0, 0, &io, info, sizeof info, 12, 4, 0);
    expect("NtQueryDirectoryFileEx index", s != STATUS_SUCCESS);
    NtClose(dir);
}

// The pinned Wine's NtLockFile refuses an IO_STATUS_BLOCK (Windows
// requires one), and it differs on the statuses and the device type below.
static void files(void) {
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK io;
    HANDLE a = 0, b = 0;
    RtlInitUnicodeString(&name, L"\\??\\C:\\work\\lock.bin");
    attrs(&oa, &name, 0);
    // GENERIC_READ | GENERIC_WRITE | DELETE, share all, FILE_OPEN_IF,
    // synchronous, delete on close.
    expect("create lock.bin", NtCreateFile(&a, 0xC0110000, &oa, &io, 0, 0x80, 7, 3, 0x1020, 0, 0) == STATUS_SUCCESS);
    expect("open it again", NtOpenFile(&b, 0xC0100000, &oa, &io, 7, 0x20) == STATUS_SUCCESS);
    i64 off = 2, len = 3, inside = 3, one = 1;
    expect("NtLockFile", NtLockFile(a, 0, 0, 0, &io, &off, &len, 0, 1, 1) == STATUS_SUCCESS && io.Status == 0);
    expect("ZwLockFile overlapping", ZwLockFile(b, 0, 0, 0, &io, &inside, &one, 0, 1, 0) == (NTSTATUS)0xC0000055);
    expect("NtLockFile without an IO_STATUS_BLOCK", NtLockFile(a, 0, 0, 0, 0, &off, &len, 0, 1, 1) == (NTSTATUS)0xC0000005);
    expect("NtUnlockFile another range", NtUnlockFile(a, &io, &inside, &one, 0) == (NTSTATUS)0xC000007E);
    expect("NtUnlockFile another handle", NtUnlockFile(b, &io, &off, &len, 0) == (NTSTATUS)0xC000007E);
    expect("NtUnlockFile", NtUnlockFile(a, &io, &off, &len, 0) == STATUS_SUCCESS);
    expect("ZwUnlockFile again", ZwUnlockFile(a, &io, &off, &len, 0) == (NTSTATUS)0xC000007E);
    expect("ZwLockFile after the unlock", ZwLockFile(b, 0, 0, 0, &io, &inside, &one, 0, 1, 0) == STATUS_SUCCESS);
    u8 flags[2] = {0, 0};
    expect("NtSetInformationObject bad class", NtSetInformationObject(a, 99, flags, 2) == (NTSTATUS)0xC0000003);
    u32 dev[2] = {0, 0};
    expect("FileFsDeviceInformation", NtQueryVolumeInformationFile(a, &io, dev, sizeof dev, 4) == STATUS_SUCCESS);
    expect("a file is on a FILE_DEVICE_DISK", dev[0] == 7);
    expect("volume class 0", NtQueryVolumeInformationFile(a, &io, dev, sizeof dev, 0) == (NTSTATUS)0xC0000003);
    NtClose(b);
    NtClose(a);
}

void entry(void) {
    init_strings();
    utf8_strings();
    memory();
    validate();
    recursion_count();
    active_frames();
    find_char();
    wildcards();
    process_bits();
    directory_ex();
    files();
    out(failures ? "selfcheck failed\n" : "selfcheck ok\n");
    NtTerminateProcess(CURRENT_PROCESS, failures);
}
