// level: crt
// link: ntdll
//
// M11, D1645: the information classes of NtQuerySystemInformation,
// NtQuerySystemInformationEx, NtQueryInformationProcess and
// NtQueryInformationThread. The table's lengths are native run 52788880156's
// (docs/m11-evidence/ntclasses/, m11_ntclasses_probe's output for a normal
// user): the length a class takes, whether a longer one is taken too, and what
// ReturnLength receives. Then that the classes say what the Win32 functions
// say. Self-checking (D49); m11_wow64_ntclasses is the same in 32 bits.
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef LONG NTSTATUS_;
NTSTATUS_ NTAPI NtQuerySystemInformation(ULONG, void *, ULONG, ULONG *);
NTSTATUS_ NTAPI NtQuerySystemInformationEx(ULONG, void *, ULONG, void *, ULONG, ULONG *);
NTSTATUS_ NTAPI NtQueryInformationProcess(HANDLE, ULONG, void *, ULONG, ULONG *);
NTSTATUS_ NTAPI NtQueryInformationThread(HANDLE, ULONG, void *, ULONG, ULONG *);

enum : ULONG {
    BAD_CLASS = 0xC0000003,
    SHORT_ = 0xC0000004,
    BAD_HANDLE = 0xC0000008,
    BAD_PARAMETER = 0xC000000D,
    TOO_SMALL = 0xC0000023,
    MISALIGNED = 0x80000002,
    UNSET = 0xA5A5A5A5,
};

static int failed;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "yes" : "NO");
    failed += !ok;
}

enum kind { SYSTEM, PROCESS, THREAD_ };
static const char *const kinds[] = {"system", "process", "thread"};

/// The structures' sizes, 64 and 32 bit; ABSENT: 32-bit code has no such class.
#ifdef _WIN64
#define W(x64, x86) x64
#else
#define W(x64, x86) x86
#endif
enum { ABSENT = 0, EXACT = 0, MORE = 1, X64_ONLY = W(EXACT, 2) };

struct row {
    enum kind kind;
    ULONG class_, length;
    /// MORE: a longer buffer is as good. X64_ONLY: minwine has no 32-bit value.
    int more;
};

static const struct row rows[] = {
    {SYSTEM, 0, W(64, 44), EXACT},  {SYSTEM, 1, 12, MORE},           {SYSTEM, 9, 4, EXACT},
    {SYSTEM, 28, 24, EXACT},        {SYSTEM, 35, 2, MORE},           {SYSTEM, 37, W(16, 12), MORE},
    {SYSTEM, 44, 172, MORE},        {SYSTEM, 50, 8, X64_ONLY},    {SYSTEM, 58, 4, MORE},
    {SYSTEM, 63, 12, MORE},         {SYSTEM, 102, 432, MORE},        {SYSTEM, 105, 49, MORE},
    {SYSTEM, 114, W(64, 0), EXACT}, {SYSTEM, 123, W(32, 16), EXACT}, {SYSTEM, 149, W(3, 0), MORE},
    {SYSTEM, 163, W(1, 0), MORE},   {SYSTEM, 182, 56, EXACT},        {SYSTEM, 184, 24, EXACT},
    {SYSTEM, 207, 4, EXACT},        {SYSTEM, 253, 12, MORE},
    {PROCESS, 0, W(64, 32), EXACT}, {PROCESS, 1, W(48, 32), EXACT},  {PROCESS, 4, 32, EXACT},
    {PROCESS, 7, W(8, 4), EXACT},   {PROCESS, 20, 4, EXACT},         {PROCESS, 21, W(16, 0), EXACT},
    {PROCESS, 22, 4, EXACT},        {PROCESS, 24, 4, EXACT},         {PROCESS, 26, W(8, 4), EXACT},
    {PROCESS, 28, 4, EXACT},        {PROCESS, 29, 4, EXACT},         {PROCESS, 31, 4, EXACT},
    {PROCESS, 33, 4, EXACT},        {PROCESS, 37, W(64, 48), EXACT}, {PROCESS, 38, 16, EXACT},
    {PROCESS, 39, 4, EXACT},        {PROCESS, 45, 4, EXACT},         {PROCESS, 46, 4, EXACT},
    {PROCESS, 61, 1, MORE},         {PROCESS, 70, 1, EXACT},         {PROCESS, 71, 4, EXACT},
    {PROCESS, 73, W(3, 0), EXACT},  {PROCESS, 74, W(1, 0), EXACT},   {PROCESS, 75, W(4, 0), EXACT},
    {PROCESS, 77, 12, EXACT},       {PROCESS, 110, 4, EXACT},        {PROCESS, 111, 4, EXACT},
    {THREAD_, 0, W(48, 28), EXACT},  {THREAD_, 1, 32, EXACT},          {THREAD_, 9, W(8, 4), EXACT},
    {THREAD_, 11, 8, EXACT},         {THREAD_, 12, 4, EXACT},          {THREAD_, 14, 4, EXACT},
    {THREAD_, 16, 4, EXACT},         {THREAD_, 17, 1, EXACT},          {THREAD_, 18, 4, EXACT},
    {THREAD_, 20, 4, EXACT},         {THREAD_, 22, 4, EXACT},          {THREAD_, 23, 16, EXACT},
    {THREAD_, 24, 4, EXACT},         {THREAD_, 25, 4, EXACT},          {THREAD_, 30, W(16, 12), EXACT},
    {THREAD_, 32, 1, EXACT},         {THREAD_, 33, 4, EXACT},          {THREAD_, 34, 1, MORE},
    {THREAD_, 35, 4, EXACT},         {THREAD_, 40, W(80, 64), EXACT},  {THREAD_, 41, W(16, 0), EXACT},
    {THREAD_, 42, 4, EXACT},         {THREAD_, 43, W(4, 0), EXACT},    {THREAD_, 45, W(4, 0), EXACT},
    {THREAD_, 54, 4, EXACT},         {THREAD_, 55, 4, EXACT},
};

static _Alignas(16) BYTE buffer[0x10000];
static ULONG told;

static ULONG query(enum kind kind, HANDLE h, ULONG class_, void *at, ULONG length) {
    told = UNSET;
    switch (kind) {
    case SYSTEM: return (ULONG)NtQuerySystemInformation(class_, at, length, &told);
    case PROCESS: return (ULONG)NtQueryInformationProcess(h, class_, at, length, &told);
    default: return (ULONG)NtQueryInformationThread(h, class_, at, length, &told);
    }
}

static HANDLE own(enum kind kind) { return kind == THREAD_ ? GetCurrentThread() : GetCurrentProcess(); }

static ULONG ask(enum kind kind, ULONG class_, ULONG length) {
    return query(kind, own(kind), class_, buffer, length);
}

/// Whether the classes with a whole-length rule keep it.
static void lengths(void) {
    for (unsigned i = 0; i < sizeof rows / sizeof *rows; i++) {
        const struct row *r = &rows[i];
        if (r->more == 2) continue;
        int ok;
        if (r->length == ABSENT) {
            ok = ask(r->kind, r->class_, 64) == BAD_CLASS && told == UNSET;
        } else {
            memset(buffer, 0xCC, sizeof buffer);
            ok = ask(r->kind, r->class_, r->length) == 0 && (told == r->length || told == UNSET);
            ok &= buffer[r->length] == 0xCC;
            ok &= ask(r->kind, r->class_, r->length - 1) == SHORT_;
            ok &= ask(r->kind, r->class_, r->length + 1) == (r->more ? 0 : SHORT_);
            ok &= ask(r->kind, r->class_, 0) == SHORT_;
        }
        printf("%s %lu: %s\n", kinds[r->kind], r->class_, ok ? "yes" : "NO");
        failed += !ok;
    }
}

struct memory_usage {
    ULONGLONG total, available, resident, committed, shared, limit, peak;
};

static ULONGLONG file_time(FILETIME t) { return (ULONGLONG)t.dwHighDateTime << 32 | t.dwLowDateTime; }

static void same_as_win32(void) {
    SYSTEM_INFO si;
    GetNativeSystemInfo(&si);
    MEMORYSTATUSEX m = {.dwLength = sizeof m};
    GlobalMemoryStatusEx(&m);
    struct memory_usage u;
    check("memory usage is GlobalMemoryStatusEx's total",
          query(SYSTEM, 0, 182, &u, sizeof u) == 0 && u.total == m.ullTotalPhys && u.available <= u.total);

    DWORD adjustment, increment;
    BOOL disabled;
    GetSystemTimeAdjustment(&adjustment, &increment, &disabled);
    ULONG t[3];
    check("time adjustment is GetSystemTimeAdjustment's", query(SYSTEM, 0, 28, t, sizeof t) == 0 &&
          t[0] == adjustment && t[1] == increment && !!t[2] == !!disabled);

    ULONGLONG day[6];
    FILETIME now;
    int ok = query(SYSTEM, 0, 3, day, sizeof day) == 0;
    GetSystemTimeAsFileTime(&now);
    check("time of day: started before now, which is the system's time",
          ok && day[0] < day[1] && day[1] < file_time(now) + 10000000 && file_time(now) < day[1] + 100000000);

    TIME_ZONE_INFORMATION z, y;
    GetTimeZoneInformation(&z);
    check("time zone is GetTimeZoneInformation's", query(SYSTEM, 0, 44, &y, sizeof y) == 0 && y.Bias == z.Bias &&
          !wcscmp(y.StandardName, z.StandardName));

#ifdef _WIN64
    static BYTE a[0x8000];
    DWORD n = sizeof a;
    ok = GetLogicalProcessorInformation((SYSTEM_LOGICAL_PROCESSOR_INFORMATION *)a, &n);
    ok &= ask(SYSTEM, 73, 0) == SHORT_ && ask(SYSTEM, 73, sizeof buffer) == 0;
    check("processor records are GetLogicalProcessorInformation's", ok && told == n && !memcmp(a, buffer, n));
    check("processor: AMD64", ask(SYSTEM, 1, 12) == 0 && *(WORD *)buffer == PROCESSOR_ARCHITECTURE_AMD64);
#else
    check("processor records: no class for 32-bit code", ask(SYSTEM, 73, 0) == BAD_CLASS);
#endif
    check("emulated processor: x86", ask(SYSTEM, 63, 12) == 0 && *(WORD *)buffer == PROCESSOR_ARCHITECTURE_INTEL);

    // Without a kernel debugger, as KUSER_SHARED_DATA.KdDebuggerEnabled says.
    BYTE enabled = *(volatile BYTE *)0x7FFE02D4;
    check("kernel debugger: as the shared page says", ask(SYSTEM, 35, 2) == 0 && !!buffer[0] == !!(enabled & 1) &&
          !!buffer[1] == !(enabled & 2));

    ok = ask(PROCESS, 60, 0) == SHORT_ && ask(PROCESS, 60, sizeof buffer) == 0;
    struct {
        USHORT length, maximum;
        WCHAR *text;
    } *s = (void *)buffer;
    const WCHAR *line = GetCommandLineW();
    check("command line is GetCommandLineW's", ok && s->length == 2 * wcslen(line) && !memcmp(s->text, line, s->length));

    BYTE *base = (BYTE *)GetModuleHandleW(NULL);
    IMAGE_NT_HEADERS *nt = (void *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    ok = ask(PROCESS, 37, W(64, 48)) == 0;
    check("image information has the entry point and the subsystem",
          ok && *(BYTE **)buffer == base + nt->OptionalHeader.AddressOfEntryPoint &&
          *(ULONG *)(buffer + W(32, 16)) == nt->OptionalHeader.Subsystem);

    ok = ask(PROCESS, 0, W(64, 32)) == 0 && *(SIZE_T *)buffer == W(64, 32) && *(ULONG *)(buffer + W(56, 28)) == W(0, 2);
    BYTE basic[64];
    memcpy(basic, buffer + sizeof(void *), sizeof basic - sizeof(void *));
    check("extended basic information has the basic one, and the width",
          ok && ask(PROCESS, 0, W(48, 24)) == 0 && !memcmp(basic, buffer, W(48, 24)));

    GROUP_AFFINITY g, h;
    PROCESSOR_NUMBER p, q;
    check("thread group is GetThreadGroupAffinity's", GetThreadGroupAffinity(GetCurrentThread(), &g) &&
          query(THREAD_, GetCurrentThread(), 30, &h, sizeof h) == 0 && g.Mask == h.Mask && g.Group == h.Group);
    check("ideal processor is GetThreadIdealProcessorEx's", GetThreadIdealProcessorEx(GetCurrentThread(), &p) &&
          query(THREAD_, GetCurrentThread(), 33, &q, sizeof q) == 0 && !memcmp(&p, &q, sizeof p));
}

static void order(void) {
    HANDLE none = (HANDLE)(ULONG_PTR)0x7FFC;
    // With a bad handle and a bad length.
    check("process 0: the length first", query(PROCESS, none, 0, buffer, 5) == SHORT_);
    check("process 27: the handle first", query(PROCESS, none, 27, buffer, 5) == BAD_HANDLE);
    check("process 5000: the class first", query(PROCESS, none, 5000, buffer, 5) == BAD_CLASS);
    check("system 28: the alignment first", query(SYSTEM, 0, 28, buffer + 2, 5) == MISALIGNED);
    // The three calls whose length is a number of records.
    ULONG all;
    int ok = ask(SYSTEM, 8, 47) == SHORT_;
    all = told;
    ok &= all && all % 48 == 0 && ask(SYSTEM, 8, 48) == 0 && told == 48 && ask(SYSTEM, 8, all) == 0 && told == all;
    check("system 8: a record for each processor", ok);
    check("system 8: a length between two records", ask(SYSTEM, 8, 49) == W(SHORT_, 0));
    check("process 66: no buffer needs 8 bytes, and succeeds", query(PROCESS, own(PROCESS), 66, NULL, 0) == 0 && told == 8);

    ULONGLONG input = 0;
    told = UNSET;
    ULONG s = (ULONG)NtQuerySystemInformationEx(5000, NULL, 0, NULL, 0, &told);
    check("Ex 5000 without input", s == W(BAD_PARAMETER, BAD_CLASS));
    s = (ULONG)NtQuerySystemInformationEx(175, &input, sizeof(void *), NULL, 0, &told);
    all = told;
    check("Ex 175: too small", s == TOO_SMALL && all && all % 32 == 0);
    s = (ULONG)NtQuerySystemInformationEx(175, &input, sizeof(void *), buffer, all, &told);
    check("Ex 175: a CPU set for each processor", s == 0 && told == all);
    s = (ULONG)NtQuerySystemInformationEx(181, &input, sizeof(void *), buffer, sizeof buffer, &told);
    ULONG *m = (ULONG *)buffer;
    check("Ex 181: AMD64, i386, the end", s == 0 && told == 12 && (WORD)m[0] == 0x8664 && (WORD)m[1] == 0x14C && !m[2]);
}

int main(void) {
    lengths();
    same_as_win32();
    order();
    printf("failed: %d\n", failed);
    return failed != 0;
}
