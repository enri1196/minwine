// level: ntdll-only
// cflags: -ffreestanding -fno-builtin
//
// M4: the ntdll functions kernelbase needs, called directly and printed so
// the oracle's output can be compared: the version, time and environment
// functions, DOS paths, the image and loader helpers, pointer encoding,
// and the M4 file and object calls (attributes, directory listings, volume
// information, locks, handle duplication and flags, deletion). Values that
// differ between runs (addresses, times) are printed only as comparisons.
// It leaves kept.txt in C:\work and exits with 9 through
// RtlExitUserProcess.

#include "ntdll.h"

typedef struct {
    u32 size, major, minor, build, platform;
    u16 csd[128];
    u16 sp_major, sp_minor, suite;
    u8 product, reserved;
} OSVERSIONINFOEXW;

typedef struct {
    u16 year, month, day, hour, minute, second, milliseconds, weekday;
} TIME_FIELDS;

typedef struct {
    i64 creation, access, write, change;
    u32 attributes;
} FILE_BASIC_INFORMATION;

typedef struct {
    i64 creation, access, write, change, allocation, end_of_file;
    u32 attributes;
} FILE_NETWORK_OPEN_INFORMATION;

IMPORT NTSTATUS NTAPI RtlGetVersion(OSVERSIONINFOEXW *);
IMPORT void NTAPI RtlGetNtVersionNumbers(u32 *, u32 *, u32 *);
IMPORT BOOLEAN NTAPI RtlGetNtProductType(u32 *);
IMPORT u32 NTAPI RtlGetNtGlobalFlags(void);
IMPORT NTSTATUS NTAPI RtlVerifyVersionInfo(OSVERSIONINFOEXW *, u32, u64);
IMPORT u64 NTAPI VerSetConditionMask(u64, u32, u8);
IMPORT BOOLEAN NTAPI RtlIsProcessorFeaturePresent(u32);
IMPORT u32 NTAPI RtlGetThreadErrorMode(void);
IMPORT NTSTATUS NTAPI RtlSetThreadErrorMode(u32, u32 *);
IMPORT BOOLEAN NTAPI RtlDllShutdownInProgress(void);
IMPORT void NTAPI RtlGetCurrentProcessorNumberEx(void *);
IMPORT NTSTATUS NTAPI RtlGetNativeSystemInformation(u32, void *, u32, u32 *);
IMPORT void NTAPI RtlAcquirePebLock(void);
IMPORT void NTAPI RtlReleasePebLock(void);
IMPORT void *NTAPI RtlEncodePointer(void *);
IMPORT void *NTAPI RtlDecodePointer(void *);
IMPORT void *NTAPI RtlEncodeSystemPointer(void *);
IMPORT void *NTAPI RtlDecodeSystemPointer(void *);
IMPORT void NTAPI RtlExitUserProcess(u32);

IMPORT void NTAPI RtlTimeToTimeFields(const i64 *, TIME_FIELDS *);
IMPORT BOOLEAN NTAPI RtlTimeFieldsToTime(const TIME_FIELDS *, i64 *);
IMPORT BOOLEAN NTAPI RtlTimeToSecondsSince1970(const i64 *, u32 *);
IMPORT BOOLEAN NTAPI RtlTimeToSecondsSince1980(const i64 *, u32 *);
IMPORT void NTAPI RtlSecondsSince1970ToTime(u32, i64 *);
IMPORT void NTAPI RtlSecondsSince1980ToTime(u32, i64 *);
IMPORT NTSTATUS NTAPI RtlSystemTimeToLocalTime(const i64 *, i64 *);
IMPORT NTSTATUS NTAPI RtlLocalTimeToSystemTime(const i64 *, i64 *);
IMPORT BOOLEAN NTAPI RtlQueryPerformanceFrequency(i64 *);
IMPORT BOOLEAN NTAPI RtlQueryPerformanceCounter(i64 *);
IMPORT NTSTATUS NTAPI NtQueryPerformanceCounter(i64 *, i64 *);
IMPORT NTSTATUS NTAPI NtQuerySystemTime(i64 *);
IMPORT u32 NTAPI NtGetTickCount(void);
IMPORT i64 NTAPI RtlGetSystemTimePrecise(void);

IMPORT NTSTATUS NTAPI RtlCreateEnvironment(BOOLEAN, void **);
IMPORT NTSTATUS NTAPI RtlDestroyEnvironment(void *);
IMPORT NTSTATUS NTAPI RtlSetCurrentEnvironment(void *, void **);
IMPORT NTSTATUS NTAPI RtlSetEnvironmentVariable(void **, UNICODE_STRING *, UNICODE_STRING *);
IMPORT NTSTATUS NTAPI RtlQueryEnvironmentVariable_U(void *, UNICODE_STRING *, UNICODE_STRING *);
IMPORT NTSTATUS NTAPI RtlQueryEnvironmentVariable(void *, const u16 *, u64, u16 *, u64, u64 *);
IMPORT NTSTATUS NTAPI RtlExpandEnvironmentStrings_U(void *, UNICODE_STRING *, UNICODE_STRING *, u32 *);

IMPORT u32 NTAPI RtlDetermineDosPathNameType_U(const u16 *);
IMPORT u32 NTAPI RtlIsDosDeviceName_U(const u16 *);
IMPORT u32 NTAPI RtlGetFullPathName_U(const u16 *, u32, u16 *, u16 **);
IMPORT u32 NTAPI RtlGetFullPathName_UEx(const u16 *, u32, u16 *, u16 **, u32 *);
IMPORT BOOLEAN NTAPI RtlDosPathNameToNtPathName_U(const u16 *, UNICODE_STRING *, u16 **, void *);
IMPORT NTSTATUS NTAPI RtlDosPathNameToNtPathName_U_WithStatus(const u16 *, UNICODE_STRING *, u16 **, void *);
IMPORT BOOLEAN NTAPI RtlDosPathNameToRelativeNtPathName_U(const u16 *, UNICODE_STRING *, u16 **, void *);
IMPORT NTSTATUS NTAPI RtlDosPathNameToRelativeNtPathName_U_WithStatus(const u16 *, UNICODE_STRING *, u16 **, void *);
IMPORT void NTAPI RtlReleaseRelativeName(void *);
IMPORT u32 NTAPI RtlGetLongestNtPathLength(void);
IMPORT u32 NTAPI RtlGetCurrentDirectory_U(u32, u16 *);
IMPORT NTSTATUS NTAPI RtlSetCurrentDirectory_U(UNICODE_STRING *);
IMPORT BOOLEAN NTAPI RtlDoesFileExists_U(const u16 *);
IMPORT void NTAPI RtlFreeUnicodeString(UNICODE_STRING *);
IMPORT BOOLEAN NTAPI RtlEqualUnicodeString(const UNICODE_STRING *, const UNICODE_STRING *, BOOLEAN);

IMPORT void *NTAPI RtlImageNtHeader(void *);
IMPORT void *NTAPI RtlImageDirectoryEntryToData(void *, BOOLEAN, u16, u32 *);
IMPORT void *NTAPI RtlImageRvaToSection(void *, void *, u32);
IMPORT void *NTAPI RtlImageRvaToVa(void *, void *, u32, void **);
IMPORT void *NTAPI RtlPcToFileHeader(void *, void **);
IMPORT void *NTAPI RtlFindExportedRoutineByName(void *, const char *);
IMPORT NTSTATUS NTAPI LdrFindEntryForAddress(void *, void **);
IMPORT NTSTATUS NTAPI LdrGetDllFullName(void *, UNICODE_STRING *);
IMPORT NTSTATUS NTAPI LdrGetDllHandleEx(u32, u16 *, u32 *, UNICODE_STRING *, void **);
IMPORT NTSTATUS NTAPI LdrAddRefDll(u32, void *);
IMPORT NTSTATUS NTAPI LdrDisableThreadCalloutsForDll(void *);
IMPORT NTSTATUS NTAPI NtFlushInstructionCache(HANDLE, void *, u64);

IMPORT NTSTATUS NTAPI NtQueryAttributesFile(OBJECT_ATTRIBUTES *, FILE_BASIC_INFORMATION *);
IMPORT NTSTATUS NTAPI NtQueryFullAttributesFile(OBJECT_ATTRIBUTES *, FILE_NETWORK_OPEN_INFORMATION *);
IMPORT NTSTATUS NTAPI NtQueryDirectoryFile(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, u32, u32, BOOLEAN,
                                           UNICODE_STRING *, BOOLEAN);
IMPORT NTSTATUS NTAPI NtDeleteFile(OBJECT_ATTRIBUTES *);
IMPORT NTSTATUS NTAPI NtFlushBuffersFile(HANDLE, IO_STATUS_BLOCK *);
IMPORT NTSTATUS NTAPI NtQueryVolumeInformationFile(HANDLE, IO_STATUS_BLOCK *, void *, u32, u32);
IMPORT NTSTATUS NTAPI NtDuplicateObject(HANDLE, HANDLE, HANDLE, HANDLE *, u32, u32, u32);
IMPORT NTSTATUS NTAPI NtQueryObject(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI NtSetInformationObject(HANDLE, u32, void *, u32);
IMPORT NTSTATUS NTAPI ZwQueryAttributesFile(OBJECT_ATTRIBUTES *, FILE_BASIC_INFORMATION *);
IMPORT NTSTATUS NTAPI ZwQueryFullAttributesFile(OBJECT_ATTRIBUTES *, FILE_NETWORK_OPEN_INFORMATION *);
IMPORT NTSTATUS NTAPI ZwQueryDirectoryFile(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, u32, u32, BOOLEAN,
                                           UNICODE_STRING *, BOOLEAN);
IMPORT NTSTATUS NTAPI ZwDeleteFile(OBJECT_ATTRIBUTES *);
IMPORT NTSTATUS NTAPI ZwFlushBuffersFile(HANDLE, IO_STATUS_BLOCK *);
IMPORT NTSTATUS NTAPI ZwQueryVolumeInformationFile(HANDLE, IO_STATUS_BLOCK *, void *, u32, u32);
IMPORT NTSTATUS NTAPI ZwDuplicateObject(HANDLE, HANDLE, HANDLE, HANDLE *, u32, u32, u32);
IMPORT NTSTATUS NTAPI ZwQueryObject(HANDLE, u32, void *, u32, u32 *);
IMPORT NTSTATUS NTAPI ZwSetInformationObject(HANDLE, u32, void *, u32);
IMPORT NTSTATUS NTAPI ZwQueryPerformanceCounter(i64 *, i64 *);
IMPORT NTSTATUS NTAPI ZwQuerySystemTime(i64 *);
IMPORT NTSTATUS NTAPI ZwFlushInstructionCache(HANDLE, void *, u64);

static u16 wbuf[300];

static void show_dec(const char *label, i64 v) {
    out(label);
    out(" ");
    dec(v);
    out("\n");
}

/// `label "text"` for a NUL-terminated wide string of ASCII.
static void show_w(const char *label, const u16 *s) {
    out(label);
    out(" \"");
    for (; *s; s++) {
        char c = *s < 0x7F ? (char)*s : '?';
        out_n(&c, 1);
    }
    out("\"\n");
}

static void show_us(const char *label, const UNICODE_STRING *u) {
    out(label);
    out(" \"");
    for (int i = 0; i < u->Length / 2; i++) {
        char c = u->Buffer[i] < 0x7F ? (char)u->Buffer[i] : '?';
        out_n(&c, 1);
    }
    out("\"\n");
}

static void version(void) {
    out("-- version\n");
    static OSVERSIONINFOEXW v;
    v.size = sizeof v;
    show("RtlGetVersion", (u32)RtlGetVersion(&v));
    out("  ");
    dec(v.major);
    out(".");
    dec(v.minor);
    out(".");
    dec(v.build);
    out(" platform ");
    dec(v.platform);
    out(" product ");
    dec(v.product);
    // The suite mask is not printed: Wine's registry-set version (the
    // oracle's 10.0.26100, D602) reports 0, where minwine reports the
    // client's 0x100. k32_selfcheck checks it (D49).
    out("\n");
    u32 major = 0, minor = 0, build = 0;
    RtlGetNtVersionNumbers(&major, &minor, &build);
    out("RtlGetNtVersionNumbers ");
    dec(major);
    out(".");
    dec(minor);
    out(" ");
    hex(build);
    out("\n");
    u32 product = 0;
    check("RtlGetNtProductType", RtlGetNtProductType(&product) && product == 1);
    show("RtlGetNtGlobalFlags", RtlGetNtGlobalFlags());
    static OSVERSIONINFOEXW want;
    want.size = sizeof want;
    want.major = 10;
    u64 mask = VerSetConditionMask(0, 2, 3); // VER_MAJORVERSION, VER_GREATER_EQUAL
    show("VerSetConditionMask", mask);
    show("RtlVerifyVersionInfo 10", (u32)RtlVerifyVersionInfo(&want, 2, mask));
    want.major = 11;
    show("RtlVerifyVersionInfo 11", (u32)RtlVerifyVersionInfo(&want, 2, mask));
    show("RtlVerifyVersionInfo no mask", (u32)RtlVerifyVersionInfo(&want, 0, mask));
}

static void process(void) {
    out("-- process\n");
    show("RtlIsProcessorFeaturePresent SSE2", RtlIsProcessorFeaturePresent(10));
    show("RtlIsProcessorFeaturePresent 64", RtlIsProcessorFeaturePresent(64));
    u32 old = 7;
    show("RtlSetThreadErrorMode", (u32)RtlSetThreadErrorMode(0x10, &old));
    show("  old", old);
    show("RtlGetThreadErrorMode", RtlGetThreadErrorMode());
    show("RtlSetThreadErrorMode bad", (u32)RtlSetThreadErrorMode(0x1, 0));
    RtlSetThreadErrorMode(0, 0);
    show("RtlDllShutdownInProgress", RtlDllShutdownInProgress());
    u16 pn[2] = {9, 9};
    RtlGetCurrentProcessorNumberEx(pn);
    check("RtlGetCurrentProcessorNumberEx group 0", pn[0] == 0);
    static u8 sbi[64];
    u32 ret = 0;
    show("RtlGetNativeSystemInformation", (u32)RtlGetNativeSystemInformation(0, sbi, sizeof sbi, &ret));
    show("  length", ret);
    show("  page size", *(u32 *)(sbi + 8));
    RtlAcquirePebLock();
    RtlReleasePebLock();
    void *p = (void *)0x12345678;
    void *e = RtlEncodePointer(p);
    check("RtlEncodePointer changes it", e != p);
    check("RtlDecodePointer", RtlDecodePointer(e) == p);
    check("RtlDecodeSystemPointer", RtlDecodeSystemPointer(RtlEncodeSystemPointer(p)) == p);
    check("RtlEncodePointer NULL round trip", RtlDecodePointer(RtlEncodePointer(0)) == 0);
}

static void times(void) {
    out("-- time\n");
    i64 t = 0x01DA6B158F3D5EA0LL;
    TIME_FIELDS f;
    RtlTimeToTimeFields(&t, &f);
    out("RtlTimeToTimeFields ");
    dec(f.year);
    out("-");
    dec(f.month);
    out("-");
    dec(f.day);
    out(" ");
    dec(f.hour);
    out(":");
    dec(f.minute);
    out(":");
    dec(f.second);
    out(".");
    dec(f.milliseconds);
    out(" weekday ");
    dec(f.weekday);
    out("\n");
    i64 back = 0;
    check("RtlTimeFieldsToTime", RtlTimeFieldsToTime(&f, &back) && back == t);
    f.day = 30;
    check("RtlTimeFieldsToTime Feb 30", !RtlTimeFieldsToTime(&f, &back));
    u32 s = 0;
    check("RtlTimeToSecondsSince1970", RtlTimeToSecondsSince1970(&t, &s));
    show_dec("  seconds", s);
    check("RtlTimeToSecondsSince1980", RtlTimeToSecondsSince1980(&t, &s));
    show_dec("  seconds", s);
    i64 early = 0;
    check("RtlTimeToSecondsSince1970 before 1970", !RtlTimeToSecondsSince1970(&early, &s));
    RtlSecondsSince1970ToTime(86400, &back);
    show("RtlSecondsSince1970ToTime", back);
    RtlSecondsSince1980ToTime(86400, &back);
    show("RtlSecondsSince1980ToTime", back);
    i64 local = 0;
    show("RtlSystemTimeToLocalTime", (u32)RtlSystemTimeToLocalTime(&t, &local));
    check("  UTC", local == t);
    show("RtlLocalTimeToSystemTime", (u32)RtlLocalTimeToSystemTime(&local, &back));
    check("  UTC", back == t);
    i64 freq = 0, c1 = 0, c2 = 0, f2 = 0;
    check("RtlQueryPerformanceFrequency", RtlQueryPerformanceFrequency(&freq));
    show_dec("  frequency", freq);
    check("RtlQueryPerformanceCounter", RtlQueryPerformanceCounter(&c1) && c1 > 0);
    show("NtQueryPerformanceCounter", (u32)NtQueryPerformanceCounter(&c2, &f2));
    check("  advances", c2 >= c1 && f2 == freq);
    show("ZwQueryPerformanceCounter", (u32)ZwQueryPerformanceCounter(&c2, 0));
    i64 now = 0;
    show("NtQuerySystemTime", (u32)NtQuerySystemTime(&now));
    check("  after 2020", now > 0x01D5C00000000000LL);
    show("ZwQuerySystemTime", (u32)ZwQuerySystemTime(&now));
    check("RtlGetSystemTimePrecise", RtlGetSystemTimePrecise() >= now);
    u32 tick = NtGetTickCount();
    check("NtGetTickCount matches the shared page", tick - *(volatile u32 *)0x7FFE0320 < 1000 ||
                                                        *(volatile u32 *)0x7FFE0320 - tick < 1000);
}

static void environment(void) {
    out("-- environment\n");
    void *env = 0;
    show("RtlCreateEnvironment", (u32)RtlCreateEnvironment(0, &env));
    UNICODE_STRING name, value, got;
    RtlInitUnicodeString(&name, L"MW_ONE");
    RtlInitUnicodeString(&value, L"first");
    show("RtlSetEnvironmentVariable", (u32)RtlSetEnvironmentVariable(&env, &name, &value));
    RtlInitUnicodeString(&name, L"MW_TWO");
    RtlInitUnicodeString(&value, L"[%MW_ONE%]");
    RtlSetEnvironmentVariable(&env, &name, &value);
    got.Buffer = wbuf;
    got.Length = 0;
    got.MaximumLength = sizeof wbuf;
    RtlInitUnicodeString(&name, L"mw_one");
    show("RtlQueryEnvironmentVariable_U", (u32)RtlQueryEnvironmentVariable_U(env, &name, &got));
    show_us("  value", &got);
    got.MaximumLength = 4;
    show("  too small", (u32)RtlQueryEnvironmentVariable_U(env, &name, &got));
    show_dec("  needed", got.Length);
    got.MaximumLength = sizeof wbuf;
    u64 len = 0;
    show("RtlQueryEnvironmentVariable", (u32)RtlQueryEnvironmentVariable(env, L"MW_TWO", 6, wbuf, 300, &len));
    show_dec("  length", (i64)len);
    UNICODE_STRING src;
    RtlInitUnicodeString(&src, L"<%MW_TWO%> <%MW_NONE%>");
    u32 need = 0;
    show("RtlExpandEnvironmentStrings_U", (u32)RtlExpandEnvironmentStrings_U(env, &src, &got, &need));
    show_us("  expanded", &got);
    show_dec("  bytes", need);
    RtlInitUnicodeString(&name, L"MW_NONE");
    show("RtlQueryEnvironmentVariable_U missing", (u32)RtlQueryEnvironmentVariable_U(env, &name, &got));
    RtlInitUnicodeString(&name, L"MW_ONE");
    show("RtlSetEnvironmentVariable delete", (u32)RtlSetEnvironmentVariable(&env, &name, 0));
    show("  then", (u32)RtlQueryEnvironmentVariable_U(env, &name, &got));
    void *old = 0;
    show("RtlSetCurrentEnvironment", (u32)RtlSetCurrentEnvironment(env, &old));
    RtlInitUnicodeString(&name, L"MW_TWO");
    show("  current has MW_TWO", (u32)RtlQueryEnvironmentVariable_U(0, &name, &got));
    RtlSetCurrentEnvironment(old, &env);
    show("  restored", (u32)RtlQueryEnvironmentVariable_U(0, &name, &got));
    show("RtlDestroyEnvironment", (u32)RtlDestroyEnvironment(env));
}

static void paths(void) {
    out("-- paths\n");
    show_dec("RtlDetermineDosPathNameType_U drive", RtlDetermineDosPathNameType_U(L"C:\\x"));
    show_dec("RtlDetermineDosPathNameType_U UNC", RtlDetermineDosPathNameType_U(L"\\\\s\\x"));
    show_dec("RtlDetermineDosPathNameType_U relative", RtlDetermineDosPathNameType_U(L"x\\y"));
    show_dec("RtlDetermineDosPathNameType_U device", RtlDetermineDosPathNameType_U(L"\\\\.\\x"));
    // NUL in a directory is the device on 26100 and under Wine alike; with an
    // extension it is an ordinary file on 26100 (console probe r2 dosnames,
    // D658 item 2), where Wine still answers a device.
    show("RtlIsDosDeviceName_U", RtlIsDosDeviceName_U(L"C:\\work\\nul"));
    show("RtlIsDosDeviceName_U plain", RtlIsDosDeviceName_U(L"C:\\work\\null.txt"));
    u16 *part = 0;
    u32 n = RtlGetFullPathName_U(L"a\\..\\b\\c.txt", sizeof wbuf, wbuf, &part);
    show_dec("RtlGetFullPathName_U", n);
    show_w("  path", wbuf);
    show_w("  file part", part ? part : L"(null)");
    u32 kind = 0;
    show_dec("RtlGetFullPathName_UEx too small", RtlGetFullPathName_UEx(L"abc", 8, wbuf, 0, &kind));
    show_dec("  path type", kind);
    UNICODE_STRING nt;
    check("RtlDosPathNameToNtPathName_U", RtlDosPathNameToNtPathName_U(L"C:\\work\\x.txt", &nt, &part, 0));
    show_us("  nt", &nt);
    show_w("  file part", part);
    RtlFreeUnicodeString(&nt);
    show("RtlDosPathNameToNtPathName_U_WithStatus", (u32)RtlDosPathNameToNtPathName_U_WithStatus(L"\\\\srv\\sh\\f", &nt, 0, 0));
    show_us("  nt", &nt);
    RtlFreeUnicodeString(&nt);
    show("RtlDosPathNameToNtPathName_U_WithStatus empty", (u32)RtlDosPathNameToNtPathName_U_WithStatus(L"", &nt, 0, 0));
    static u8 rel[32];
    check("RtlDosPathNameToRelativeNtPathName_U", RtlDosPathNameToRelativeNtPathName_U(L"y.txt", &nt, 0, rel));
    show_us("  nt", &nt);
    RtlReleaseRelativeName(rel);
    RtlFreeUnicodeString(&nt);
    show("RtlDosPathNameToRelativeNtPathName_U_WithStatus",
         (u32)RtlDosPathNameToRelativeNtPathName_U_WithStatus(L"\\\\?\\C:\\z", &nt, 0, rel));
    show_us("  nt", &nt);
    RtlReleaseRelativeName(rel);
    RtlFreeUnicodeString(&nt);
    show_dec("RtlGetLongestNtPathLength", RtlGetLongestNtPathLength());
    n = RtlGetCurrentDirectory_U(sizeof wbuf, wbuf);
    show_dec("RtlGetCurrentDirectory_U", n);
    show_w("  directory", wbuf);
    UNICODE_STRING dir;
    RtlInitUnicodeString(&dir, L"C:\\app\\");
    show("RtlSetCurrentDirectory_U", (u32)RtlSetCurrentDirectory_U(&dir));
    RtlGetCurrentDirectory_U(sizeof wbuf, wbuf);
    show_w("  now", wbuf);
    RtlInitUnicodeString(&dir, L"C:\\nodir");
    show("RtlSetCurrentDirectory_U missing", (u32)RtlSetCurrentDirectory_U(&dir));
    RtlInitUnicodeString(&dir, L"C:\\work");
    RtlSetCurrentDirectory_U(&dir);
    show("RtlDoesFileExists_U directory", RtlDoesFileExists_U(L"C:\\work"));
    show("RtlDoesFileExists_U missing", RtlDoesFileExists_U(L"C:\\work\\missing.txt"));
}

static void images(void) {
    out("-- images\n");
    char *base = *(char **)(peb() + 0x10);
    char *nt = RtlImageNtHeader(base);
    check("RtlImageNtHeader", nt == base + *(u32 *)(base + 0x3C));
    check("RtlImageNtHeader NULL", RtlImageNtHeader(0) == 0);
    u32 size = 0;
    char *imports = RtlImageDirectoryEntryToData(base, 1, 1, &size);
    u32 *dirs = (u32 *)(nt + 24 + 112);
    check("RtlImageDirectoryEntryToData", imports == base + dirs[2] && size == dirs[3]);
    check("RtlImageDirectoryEntryToData empty", RtlImageDirectoryEntryToData(base, 1, 14, &size) == 0);
    u32 entry_rva = *(u32 *)(nt + 24 + 16);
    char *sec = RtlImageRvaToSection(nt, base, entry_rva);
    check("RtlImageRvaToSection", sec != 0);
    out("  section \"");
    out_n(sec, 5);
    out("\"\n");
    u32 va = *(u32 *)(sec + 12), raw = *(u32 *)(sec + 20);
    check("RtlImageRvaToVa is file-relative", RtlImageRvaToVa(nt, base, entry_rva, 0) == base + raw + entry_rva - va);
    check("RtlImageRvaToSection outside", RtlImageRvaToSection(nt, base, 0x7FFFFFF0) == 0);
    void *found = 0;
    check("RtlPcToFileHeader", RtlPcToFileHeader(base + entry_rva, &found) == base && found == base);
    check("RtlPcToFileHeader nowhere", RtlPcToFileHeader((void *)0x10, &found) == 0 && found == 0);
    char *ldr = 0;
    show("LdrFindEntryForAddress", (u32)LdrFindEntryForAddress(base + entry_rva, (void **)&ldr));
    check("  DllBase", ldr && *(char **)(ldr + 0x30) == base);
    show("LdrFindEntryForAddress nowhere", (u32)LdrFindEntryForAddress((void *)0x10, (void **)&ldr));

    UNICODE_STRING name, full, expect;
    void *ntdll = 0;
    RtlInitUnicodeString(&name, L"ntdll.dll");
    show("LdrGetDllHandleEx", (u32)LdrGetDllHandleEx(0, 0, 0, &name, &ntdll));
    full.Buffer = wbuf;
    full.Length = 0;
    full.MaximumLength = sizeof wbuf;
    show("LdrGetDllFullName", (u32)LdrGetDllFullName(ntdll, &full));
    RtlInitUnicodeString(&expect, L"C:\\Windows\\System32\\ntdll.dll");
    check("  is System32's", RtlEqualUnicodeString(&full, &expect, 1));
    show("LdrGetDllFullName exe", (u32)LdrGetDllFullName(0, &full));
    RtlInitUnicodeString(&expect, L"C:\\app\\ntdll_m4.exe");
    check("  is the exe", RtlEqualUnicodeString(&full, &expect, 1));
    STRING proc;
    void *addr = 0;
    RtlInitAnsiString(&proc, "RtlGetVersion");
    LdrGetProcedureAddress(ntdll, &proc, 0, &addr);
    check("RtlFindExportedRoutineByName", RtlFindExportedRoutineByName(ntdll, "RtlGetVersion") == addr && addr);
    check("RtlFindExportedRoutineByName missing", RtlFindExportedRoutineByName(ntdll, "NoSuchRoutine") == 0);
    show("LdrAddRefDll", (u32)LdrAddRefDll(0, ntdll));
    show("LdrAddRefDll pin", (u32)LdrAddRefDll(1, ntdll));
    show("LdrDisableThreadCalloutsForDll", (u32)LdrDisableThreadCalloutsForDll(ntdll));
    show("NtFlushInstructionCache", (u32)NtFlushInstructionCache(CURRENT_PROCESS, 0, 0));
    show("ZwFlushInstructionCache", (u32)ZwFlushInstructionCache(CURRENT_PROCESS, base, 16));
}

static void files(void) {
    out("-- files\n");
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK io;
    HANDLE h = 0, dup = 0;
    RtlInitUnicodeString(&name, L"\\??\\C:\\work\\m4.txt");
    attrs(&oa, &name, 0);
    // GENERIC_READ | GENERIC_WRITE | DELETE, FILE_CREATE, synchronous.
    show("NtCreateFile", (u32)NtCreateFile(&h, 0xC0110000, &oa, &io, 0, 0x80, 7, 2, 0x20, 0, 0));
    NtWriteFile(h, 0, 0, 0, &io, "0123456789", 10, 0, 0);
    show("NtFlushBuffersFile", (u32)NtFlushBuffersFile(h, &io));
    show("ZwFlushBuffersFile", (u32)ZwFlushBuffersFile(h, &io));
    FILE_BASIC_INFORMATION basic;
    show("NtQueryAttributesFile", (u32)NtQueryAttributesFile(&oa, &basic));
    show("  attributes", basic.attributes);
    show("ZwQueryAttributesFile", (u32)ZwQueryAttributesFile(&oa, &basic));
    FILE_NETWORK_OPEN_INFORMATION open;
    show("NtQueryFullAttributesFile", (u32)NtQueryFullAttributesFile(&oa, &open));
    show_dec("  end of file", open.end_of_file);
    show("ZwQueryFullAttributesFile", (u32)ZwQueryFullAttributesFile(&oa, &open));

    // NtLockFile and NtUnlockFile are in ntdll_selfcheck: the pinned Wine
    // refuses an IO_STATUS_BLOCK, which Windows requires.

    // DUPLICATE_SAME_ACCESS
    show("NtDuplicateObject", (u32)NtDuplicateObject(CURRENT_PROCESS, h, CURRENT_PROCESS, &dup, 0, 0, 2));
    u8 flags[2] = {9, 9};
    u32 ret = 0;
    // ObjectHandleFlagInformation: Inherit, ProtectFromClose.
    show("NtQueryObject handle flags", (u32)NtQueryObject(dup, 4, flags, 2, &ret));
    show("  inherit", flags[0]);
    show("  length", ret);
    flags[0] = 1;
    flags[1] = 0;
    show("NtSetInformationObject", (u32)NtSetInformationObject(dup, 4, flags, 2));
    flags[0] = 0;
    ZwQueryObject(dup, 4, flags, 2, 0);
    show("  inherit now", flags[0]);
    HANDLE dup2 = 0;
    // DUPLICATE_CLOSE_SOURCE | DUPLICATE_SAME_ACCESS. The new handle may
    // reuse the source's value, so only it is closed afterwards.
    show("ZwDuplicateObject closing the source", (u32)ZwDuplicateObject(CURRENT_PROCESS, dup, CURRENT_PROCESS, &dup2, 0, 0, 3));
    show("  close the new one", (u32)NtClose(dup2));

    // The device type is in ntdll_selfcheck (Wine says
    // FILE_DEVICE_DISK_FILE_SYSTEM, Windows FILE_DEVICE_DISK).
    static u8 dev[8];
    // FileFsDeviceInformation
    show("NtQueryVolumeInformationFile device", (u32)NtQueryVolumeInformationFile(h, &io, dev, sizeof dev, 4));
    static u8 size[24];
    show("ZwQueryVolumeInformationFile size", (u32)ZwQueryVolumeInformationFile(h, &io, size, sizeof size, 3));
    show("  bytes per sector", *(u32 *)(size + 20));
    NtClose(h);

    HANDLE dir = 0;
    UNICODE_STRING dname;
    OBJECT_ATTRIBUTES doa;
    RtlInitUnicodeString(&dname, L"\\??\\C:\\work");
    attrs(&doa, &dname, 0);
    NtOpenFile(&dir, 0x100001, &doa, &io, 7, 0x21);
    static u32 info[128];
    UNICODE_STRING pattern;
    RtlInitUnicodeString(&pattern, L"*.txt");
    // FileNamesInformation, one entry per call.
    NTSTATUS s = NtQueryDirectoryFile(dir, 0, 0, 0, &io, info, sizeof info, 12, 1, &pattern, 1);
    show("NtQueryDirectoryFile *.txt", (u32)s);
    if (s == 0) {
        UNICODE_STRING e = {(u16)info[2], (u16)info[2], (u16 *)&info[3]};
        show_us("  entry", &e);
    }
    show("  next", (u32)ZwQueryDirectoryFile(dir, 0, 0, 0, &io, info, sizeof info, 12, 1, 0, 0));
    show("NtQueryDirectoryFile small buffer", (u32)NtQueryDirectoryFile(dir, 0, 0, 0, &io, info, 8, 12, 1, 0, 1));
    NtClose(dir);

    show("NtDeleteFile", (u32)NtDeleteFile(&oa));
    show("  then", (u32)NtQueryAttributesFile(&oa, &basic));
    show("ZwDeleteFile missing", (u32)ZwDeleteFile(&oa));
    RtlInitUnicodeString(&name, L"\\??\\C:\\work\\kept.txt");
    attrs(&oa, &name, 0);
    NtCreateFile(&h, 0x40100000, &oa, &io, 0, 0x80, 0, 2, 0x20, 0, 0);
    NtWriteFile(h, 0, 0, 0, &io, "kept\r\n", 6, 0, 0);
    NtClose(h);
}

void entry(void) {
    version();
    process();
    times();
    environment();
    paths();
    images();
    files();
    out("-- exit\n");
    RtlExitUserProcess(9);
}
