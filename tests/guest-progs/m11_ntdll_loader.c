// level: crt
// cflags: -fms-extensions
//
// M11, D1428: ntdll's loader questions, resources and activation contexts when threads use
// them at once, when a pointer is bad and when a callback raises. Self-checking: Windows
// passes the same checks, but for the parts of `own`. Its DLLs are copies of version.dll
// and, in 64-bit code, images it writes, in a folder of its own in the temporary one.
#include "m11_ntdll_parts.h"
#include <winver.h>
#include "../fixtures/task41/pe_writer.h"

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
#define GET(name) name##_t name = (name##_t)nt(#name)

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
static void set(STRING16 *s, const WCHAR *text) {
    s->Buffer = (WCHAR *)text, s->Length = (USHORT)(2 * wcslen(text)), s->MaximumLength = s->Length + 2;
}

NT(LONG, LdrLockLoaderLock, ULONG, ULONG *, ULONG_PTR *);
NT(LONG, LdrUnlockLoaderLock, ULONG, ULONG_PTR);
NT(LONG, LdrEnumerateLoadedModules, BOOLEAN, void *, void *);
NT(LONG, LdrQueryProcessModuleInformation, void *, ULONG, ULONG *);
NT(LONG, LdrGetDllHandleEx, ULONG, WCHAR *, ULONG *, STRING16 *, void **);
NT(LONG, LdrGetDllHandleByName, STRING16 *, STRING16 *, void **);
NT(LONG, LdrGetDllHandleByMapping, void *, void **);
NT(LONG, LdrRegisterDllNotification, ULONG, void *, void *, void **);
NT(LONG, LdrVerifyImageMatchesChecksum, HANDLE, void *, void *, USHORT *);
NT(LONG, LdrVerifyImageMatchesChecksumEx, HANDLE, void *);
NT(void *, LdrResolveDelayLoadedAPI, void *, const void *, void *, void *, void *, ULONG);
NT(LONG, LdrFindEntryForAddress, void *, void **);
NT(LONG, RtlImageNtHeaderEx, ULONG, void *, ULONGLONG, void **);
NT(void *, RtlFindExportedRoutineByName, void *, const char *);
NT(LONG, LdrGetDllFullName, void *, STRING16 *);
NT(LONG, LdrFindResource_U, void *, const ULONG_PTR *, ULONG, void **);
NT(LONG, RtlFindMessage, void *, ULONG, ULONG, ULONG, void **);
NT(LONG, LdrEnumResources, void *, const ULONG_PTR *, ULONG, ULONG *, void *);

// ------------------------------------------------------- files of our own

static WCHAR folder[MAX_PATH];

/// `name` in a folder of this process, which goes with its last file.
static WCHAR *file(const WCHAR *name) {
    static WCHAR at[4][MAX_PATH];
    static int next;
    WCHAR *p = at[next++ % 4];
    if (!folder[0]) {
        GetTempPathW(MAX_PATH - 80, folder);
        swprintf(folder + wcslen(folder), 40, L"m11ldr%lu", GetCurrentProcessId());
        CreateDirectoryW(folder, NULL);
    }
    swprintf(p, MAX_PATH, L"%ls\\%ls", folder, name);
    return p;
}
static void no_files(void) {
    WIN32_FIND_DATAW d;
    HANDLE f = FindFirstFileW(file(L"*"), &d);
    while (f != INVALID_HANDLE_VALUE) {
        if (!(d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) DeleteFileW(file(d.cFileName));
        if (!FindNextFileW(f, &d)) FindClose(f), f = INVALID_HANDLE_VALUE;
    }
    RemoveDirectoryW(folder);
}
/// Copies of a DLL of the system, which are DLLs of their own and as large as each other.
static void copies(void) {
    WCHAR from[MAX_PATH];
    GetSystemDirectoryW(from, MAX_PATH - 20), wcscat(from, L"\\version.dll");
    check(CopyFileW(from, file(L"m11ldra.dll"), FALSE) && CopyFileW(from, file(L"m11ldrb.dll"), FALSE), "copies");
}

// ------------------------------------------------------- the loader's lock

/// Can another thread have the loader's lock? The thread is made, and the functions are looked
/// up, before the lock is taken: a new thread needs the lock to start, and so may a look-up.
static HANDLE ask, answered;
static volatile LONG held;
static LdrLockLoaderLock_t take_lock;
static LdrUnlockLoaderLock_t free_lock;
static DWORD WINAPI asker(void *p) {
    (void)p;
    for (;;) {
        ULONG how = 0;
        ULONG_PTR cookie = 0;
        WaitForSingleObject(ask, INFINITE);
        take_lock(2, &how, &cookie);
        if (how == 1) free_lock(0, cookie);
        held = how != 1, SetEvent(answered);
    }
}
static BOOL lock_held(void) {
    if (!ask) {
        take_lock = (LdrLockLoaderLock_t)nt("LdrLockLoaderLock"), free_lock = (LdrUnlockLoaderLock_t)nt("LdrUnlockLoaderLock");
        ask = event(FALSE), answered = event(FALSE), start(asker, NULL);
    }
    SetEvent(ask);
    return !ends(answered, 5000) || held;
}

static int seen;
static BOOL held_then;
static void CALLBACK looks(const void *entry, void *context, BOOLEAN *stop) {
    (void)entry;
    if (!seen++) held_then = lock_held();
    if (context) RaiseException(0xE0000001, 0, 0, NULL);
    *stop = seen == 2;
}
static void modules_listed(void) {
    GET(LdrEnumerateLoadedModules);
    check(!lock_held(), "list.free-before");
    LdrEnumerateLoadedModules(FALSE, looks, NULL);
    check(seen == 2 && held_then, "list.under-the-lock");
    check(!lock_held(), "list.free-after");
    CAUGHT(LdrEnumerateLoadedModules(FALSE, looks, &seen));
    check(raised == 0xE0000001 && !lock_held(), "list.free-after-an-exception");
}
static void modules_told(void) {
    GET(LdrQueryProcessModuleInformation);
    ULONG needed = 0;
    lock_held();
    check(LdrQueryProcessModuleInformation(NULL, 0, &needed) == (LONG)0xC0000004 && needed > 300, "told.size");
    CAUGHT(LdrQueryProcessModuleInformation(no_page(), needed + 4096, NULL));
    check(raised == STATUS_ACCESS_VIOLATION, "told.bad-place-raises");
    check(!lock_held(), "told.free-after-a-bad-place");
}
static void modules_told_size(void) {
    GET(LdrQueryProcessModuleInformation);
    lock_held();
    CAUGHT(LdrQueryProcessModuleInformation(NULL, 0, no_page()));
    check(raised == STATUS_ACCESS_VIOLATION, "told.bad-size-raises");
    check(!lock_held(), "told.free-after-a-bad-size");
}

// ------------------------------------------------------- modules by name

/// Two DLLs come and go, one in the place of the other.
static volatile LONG over;
static DWORD WINAPI comes_and_goes(void *p) {
    (void)p;
    while (!over) {
        FreeLibrary(LoadLibraryW(file(L"m11ldra.dll")));
        FreeLibrary(LoadLibraryW(file(L"m11ldrb.dll")));
    }
    return 0;
}
static BOOL is_named(HMODULE m, const WCHAR *name) {
    WCHAR path[MAX_PATH] = L"";
    GetModuleFileNameW(m, path, MAX_PATH);
    WCHAR *last = wcsrchr(path, '\\');
    return last && !_wcsicmp(last + 1, name);
}
static void found_by_name(void) {
    GET(LdrGetDllHandleEx); GET(LdrGetDllHandleByName);
    copies();
    STRING16 name;
    set(&name, L"m11ldra.dll");
    int got[2] = {0}, wrong[2] = {0};
    HANDLE t = start(comes_and_goes, NULL);
    ULONGLONG end = GetTickCount64() + 12000;
    for (int i = 0; GetTickCount64() < end; i++) {
        void *m = NULL;
        if (i & 1 ? LdrGetDllHandleEx(0, NULL, NULL, &name, &m) : LdrGetDllHandleByName(&name, NULL, &m)) continue;
        // It stays now.
        got[i & 1]++, wrong[i & 1] += !is_named(m, L"m11ldra.dll");
        FreeLibrary(m);
    }
    over = 1;
    check(ends(t, 20000), "name.ends");
    SAY(!wrong[0], "%d of %d are another module", wrong[0], got[0]);
    check(got[0] > 20 && !wrong[0], "name.by-name");
    SAY(!wrong[1], "%d of %d are another module", wrong[1], got[1]);
    check(got[1] > 20 && !wrong[1], "name.handle-ex");
    no_files();
}
/// A call whose answer cannot be written leaves no reference.
#define NO_REFERENCE(what, call)                                                \
    do {                                                                        \
        HMODULE m = LoadLibraryW(file(L"m11ldra.dll"));                         \
        CAUGHT(call);                                                           \
        SAY(raised == STATUS_ACCESS_VIOLATION, "raises %#lx", raised);          \
        FreeLibrary(m);                                                         \
        BOOL gone = !GetModuleHandleW(L"m11ldra.dll");                          \
        check(raised == STATUS_ACCESS_VIOLATION && gone, "reference." what);    \
        while ((m = GetModuleHandleW(L"m11ldra.dll"))) FreeLibrary(m);          \
    } while (0)
static void reference_ex(void) {
    GET(LdrGetDllHandleEx);
    copies();
    STRING16 name;
    set(&name, L"m11ldra.dll");
    NO_REFERENCE("handle-ex", LdrGetDllHandleEx(0, NULL, NULL, &name, no_page()));
    no_files();
}
static void reference_by_name(void) {
    GET(LdrGetDllHandleByName);
    copies();
    STRING16 name;
    set(&name, L"m11ldra.dll");
    NO_REFERENCE("by-name", LdrGetDllHandleByName(&name, NULL, no_page()));
    no_files();
}
static void reference_by_mapping(void) {
    GET(LdrGetDllHandleByMapping);
    copies();
    NO_REFERENCE("by-mapping", LdrGetDllHandleByMapping(m, no_page()));
    no_files();
}
/// The time stamp of a loaded DLL, which is another each time it is looked at.
static DWORD WINAPI stamps(void *stamp) {
    for (DWORD n = 1; !over; n++) *(volatile DWORD *)stamp = n;
    return 0;
}
static volatile LONG rounds;
static DWORD WINAPI maps(void *m) {
    GET(LdrGetDllHandleByMapping);
    for (void *h = NULL; rounds < 5000; rounds++)
        if (!LdrGetDllHandleByMapping(m, &h)) FreeLibrary(h);
    return 0;
}
/// The search ends although what is mapped there is not what it was.
static void changed_mapping(void) {
    GET(LdrGetDllHandleByMapping);
    copies();
    HMODULE m = LoadLibraryW(file(L"m11ldra.dll"));
    DWORD old, *stamp = (DWORD *)((BYTE *)m + pr32((BYTE *)m, 0x3C) + 8);
    check(VirtualProtect(stamp, 4, PAGE_READWRITE, &old), "mapping.written");
    HANDLE changes = start(stamps, stamp), t = start(maps, m);
    BOOL ended = ends(t, 30000);
    over = 1;
    SAY(ended, "the search does not end, after %ld that did", rounds);
    check(ended && ends(changes, 5000), "mapping.ends");
    // Windows does not find a DLL whose time stamp is no longer its file's (run A40).
    void *h = NULL;
    check(!LdrGetDllHandleByMapping(m, &h) && h == m, "mapping.found-again");
    no_files();
}
static void CALLBACK hears(ULONG reason, const void *data, void *context) { (void)reason, (void)data, ++*(int *)context; }
/// The function is registered although its cookie cannot be written, as on Windows (run A35).
static void notified(void) {
    GET(LdrRegisterDllNotification);
    copies();
    int heard = 0, heard_well = 0;
    void *cookie;
    CAUGHT(LdrRegisterDllNotification(0, hears, &heard, no_page()));
    check(raised == STATUS_ACCESS_VIOLATION, "notice.bad-place-raises");
    check(!LdrRegisterDllNotification(0, hears, &heard_well, &cookie), "notice.registered");
    FreeLibrary(LoadLibraryW(file(L"m11ldra.dll")));
    SAY(heard == 2 && heard_well == 2, "%d and %d notices", heard, heard_well);
    check(heard == 2 && heard_well == 2, "notice.registered-all-the-same");
    no_files();
}

/// A module that stays is found while others come and go.
static void found_by_address(void) {
    GET(LdrFindEntryForAddress);
    copies();
    HANDLE t = start(comes_and_goes, NULL);
    LoadLibraryA("winmm.dll");
    void *own = GetProcAddress(GetModuleHandleA("winmm.dll"), "timeGetTime"), *entry;
    int missed = 0;
    for (ULONGLONG end = GetTickCount64() + 5000; GetTickCount64() < end;)
        for (int i = 0; i < 1000; i++) missed += LdrFindEntryForAddress(own, &entry) != 0;
    over = 1;
    SAY(!missed, "%d times not found", missed);
    check(ends(t, 20000) && !missed, "address.found");
    no_files();
}

// ------------------------------------------------------- checksums

static int mapped(void) {
    MEMORY_BASIC_INFORMATION m;
    int n = 0;
    for (BYTE *at = NULL; VirtualQuery(at, &m, sizeof m); at = (BYTE *)m.BaseAddress + m.RegionSize) n += m.State != MEM_FREE && m.Type == MEM_MAPPED;
    return n;
}
static void CALLBACK import_raises(void *p, const char *name) { (void)name, ++*(int *)p, RaiseException(0xE0000002, 0, 0, NULL); }
/// The first `length` bytes at most of a copy of this program, with the checksum the header is
/// to have.
static HANDLE summed_file(DWORD length) {
    static BYTE bytes[1 << 20];
    WCHAR from[MAX_PATH];
    DWORD n = 0;
    GetModuleFileNameW(NULL, from, MAX_PATH), CopyFileW(from, file(L"m11ldrs.exe"), FALSE);
    HANDLE f = CreateFileW(file(L"m11ldrs.exe"), GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(f, bytes, sizeof bytes, &n, NULL);
    if (n > length) n = length, SetFilePointer(f, (LONG)n, NULL, FILE_BEGIN), SetEndOfFile(f);
    unsigned at = pr32(bytes, 0x3C) + 0x58, sum = pw_checksum(bytes, n, at);
    SetFilePointer(f, (LONG)at, NULL, FILE_BEGIN), WriteFile(f, &sum, 4, &n, NULL), CloseHandle(f);
    return CreateFileW(file(L"m11ldrs.exe"), GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
}
static void verified(void) {
    GET(LdrVerifyImageMatchesChecksum);
    HANDLE f = summed_file(MAXDWORD);
    int called = 0, before = mapped();
    for (int i = 0; i < 32; i++) CAUGHT(LdrVerifyImageMatchesChecksum(f, import_raises, &called, NULL));
    int left = mapped() - before;
    SAY(called == 32 && left < 8, "%d calls, %d views are left", called, left);
    check(called == 32 && left < 8, "verify.no-view-left");
    CloseHandle(f), DeleteFileW(file(L"m11ldrs.exe")), no_files();
}
/// A file that ends before the section with its imports. Windows reads what lies behind the
/// file's view, so its answer changes (native runs A37 and A38).
static void verified_cut(void) {
    GET(LdrVerifyImageMatchesChecksum);
    HANDLE f = summed_file(4096);
    LONG status = 0;
    int called = 0;
    CAUGHT(status = LdrVerifyImageMatchesChecksum(f, import_raises, &called, NULL));
    SAY(!raised && status == (LONG)0xC0000221 && !called, "status %#lx, raises %#lx, %d calls", status, raised, called);
    check(!raised && status == (LONG)0xC0000221 && !called, "verify.a-cut-file");
    CloseHandle(f), DeleteFileW(file(L"m11ldrs.exe")), no_files();
}
typedef struct { HANDLE Section; ULONG Access; void *Attributes; ULONG Protection, Allocation; } SECTION_INFO;
typedef struct { ULONG Size, Flags; void *Callback, *Parameter; SECTION_INFO Section; USHORT Characteristics; } VERIFY_INFO;
static void verified_section(void) {
    GET(LdrVerifyImageMatchesChecksumEx);
    HANDLE f = summed_file(MAXDWORD);
    DWORD before, after, old;
    VERIFY_INFO *info = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    *info = (VERIFY_INFO){.Size = sizeof *info, .Flags = 2, .Section = {.Access = SECTION_ALL_ACCESS, .Protection = PAGE_READONLY, .Allocation = SEC_COMMIT}};
    info->Section.Access = SECTION_MAP_READ | SECTION_QUERY;
    LONG status = LdrVerifyImageMatchesChecksumEx(f, info);
    SAY(!status, "status %#lx", status);
    check(!status && info->Section.Section, "verify.section"), CloseHandle(info->Section.Section);
    VirtualProtect(info, 4096, PAGE_READONLY, &old);
    GetProcessHandleCount(GetCurrentProcess(), &before);
    for (int i = 0; i < 32; i++) CAUGHT(LdrVerifyImageMatchesChecksumEx(f, info));
    GetProcessHandleCount(GetCurrentProcess(), &after);
    SAY(after < before + 8, "%lu handles are left", after - before);
    check(after < before + 8, "verify.no-section-left");
    CloseHandle(f), DeleteFileW(file(L"m11ldrs.exe")), no_files();
}

// ------------------------------------------------------- delay-loaded functions

extern IMAGE_DOS_HEADER __ImageBase;
#define EACH 16
#define THREADS 8
static __attribute__((aligned(4096))) IMAGE_THUNK_DATA slots[4096 / sizeof(IMAGE_THUNK_DATA)];
static __attribute__((aligned(4096))) IMAGE_THUNK_DATA names[EACH * THREADS + 1];
static HMODULE delayed;
static struct { WORD hint; char name[22]; } by_name = {0, "GetCurrentProcessId"};
static char dll[] = "kernel32.dll";
static IMAGE_DELAYLOAD_DESCRIPTOR delay;
static volatile LONG faults_seen, unresolved;

static DWORD WINAPI resolves(void *p) {
    GET(LdrResolveDelayLoadedAPI);
    void *right = GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetCurrentProcessId");
    for (int round = 0; round < 3000 && !faults_seen; round++)
        for (int i = 0; i < EACH && !faults_seen; i++) {
            void *volatile is = NULL;
            GUARD(is = LdrResolveDelayLoadedAPI(&__ImageBase, &delay, NULL, NULL, &slots[(ULONG_PTR)p * EACH + i], 0));
            if (raised) InterlockedIncrement(&faults_seen);
            else if (is != right) InterlockedIncrement(&unresolved);
        }
    return 0;
}
/// Functions of one read-only page, resolved by eight threads.
static void delay_loaded(void) {
#define RVA(p) ((DWORD)((BYTE *)(p) - (BYTE *)&__ImageBase))
    delay.Attributes.AllAttributes = 1;
    delay.DllNameRVA = RVA(dll), delay.ModuleHandleRVA = RVA(&delayed);
    delay.ImportAddressTableRVA = RVA(slots), delay.ImportNameTableRVA = RVA(names);
    for (int i = 0; i < EACH * THREADS; i++) names[i].u1.AddressOfData = RVA(&by_name), slots[i].u1.Function = 1;
    DWORD old;
    HANDLE t[THREADS];
    MEMORY_BASIC_INFORMATION m;
    VirtualProtect(slots, 4096, PAGE_READONLY, &old);
    for (ULONG_PTR i = 0; i < THREADS; i++) t[i] = start(resolves, (void *)i);
    BOOL ended = WaitForMultipleObjects(THREADS, t, TRUE, 50000) < THREADS;
    VirtualQuery(slots, &m, sizeof m);
    SAY(ended && !faults_seen && !unresolved, "%ld access violations, %ld not resolved", faults_seen, unresolved);
    check(ended && !faults_seen && !unresolved, "delay.resolved");
    SAY(m.Protect == PAGE_READONLY, "protection %#lx", m.Protect);
    check(m.Protect == PAGE_READONLY, "delay.read-only-again");
    BOOL ok = TRUE;
    for (int i = 0; i < EACH * THREADS; i++) ok &= slots[i].u1.Function == slots[0].u1.Function && slots[i].u1.Function != 1;
    check(ok, "delay.slots");
}

// ------------------------------------------------------- satellites

#ifdef _WIN64
NT(BOOLEAN, LdrFlushAlternateResourceModules, void);
static void unit(BYTE *d, unsigned *at, unsigned pair, const WCHAR *text, unsigned units, unsigned told) {
    *at = pw_align(*at, 8);
    pw32(d, pair, *at), pw32(d, pair + 4, 2 * told);
    memcpy(d + *at, text, 2 * units);
    *at += 2 * told;
}
/// An RT_MUI configuration (docs/m9-evidence, m9_mui_probe): of a file without language, or
/// of its satellite for `lang`.
static unsigned configuration(BYTE *d, const WCHAR *lang) {
    memset(d, 0, 256);
    pw32(d, 0, 0xFECDFECD), pw32(d, 8, 0x10000), pw32(d, 0x10, lang ? 0x12 : 0x11), pw32(d, 0x18, 1);
    for (int i = 0; i < 16; i++) d[0x1C + i] = (BYTE)(0x80 + i), d[0x2C + i] = (BYTE)(0x40 + i);
    unsigned at = 0x88;
    if (!lang) unit(d, &at, 0x54, L"MUI", 4, 7);
    unit(d, &at, 0x64, L"TAG\0MUI", 8, 11);
    unit(d, &at, lang ? 0x74 : 0x7C, lang ? lang : L"en-US", 6, 6);
    at = pw_align(at, 8);
    pw32(d, 4, at);
    return at;
}
static BOOL written(const WCHAR *path) {
    DWORD n = 0;
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, pw_file, pw_len, &n, NULL), CloseHandle(f);
    return n && n == pw_len;
}
/// `name` in the folder, its resource TAG 1 in German in a satellite.
static BOOL localized(const WCHAR *name) {
    BYTE c[256];
    WCHAR in[MAX_PATH], sub[60];
    pw_res r[2] = {{L"MUI", 0, NULL, 1, 0x409, c, configuration(c, NULL)}, {L"TAG", 0, NULL, 1, 0x409, "english", 7}};
    BOOL ok = pw_build(0, 0x180000000ull, r, 1) && written(wcscpy(in, file(name)));
    pw_res s[2] = {{L"MUI", 0, NULL, 1, 0x407, c, configuration(c, L"de-DE")}, {L"TAG", 0, NULL, 1, 0x407, "deutsch", 7}};
    CreateDirectoryW(file(L"de-DE"), NULL);
    swprintf(sub, 60, L"de-DE\\%ls.mui", name);
    return ok && pw_build(0, 0x180000000ull, s, 2) && written(file(sub));
}
static BOOL german(HMODULE m) {
    HRSRC r = FindResourceExW(m, L"TAG", MAKEINTRESOURCEW(1), 0x407);
    return r != NULL;
}
static void unlocalized(const WCHAR *name) {
    WCHAR sub[60];
    swprintf(sub, 60, L"de-DE\\%ls.mui", name);
    DeleteFileW(file(sub)), DeleteFileW(file(name));
}
static HMODULE one;
static DWORD WINAPI looks_up(void *p) {
    (void)p;
    int n = 0;
    while (!over && !faults_seen) {
        GUARD(n += german(one));
        if (raised) InterlockedIncrement(&faults_seen);
    }
    return (DWORD)n;
}
/// Four threads look a resource up, while the satellites are let go of again and again.
static void satellites_flushed(void) {
    GET(LdrFlushAlternateResourceModules);
    HANDLE t[4];
    check(localized(L"m11sat.dll"), "satellite.written");
    one = LoadLibraryW(file(L"m11sat.dll"));
    check(one && german(one), "satellite.found");
    for (int i = 0; i < 4; i++) t[i] = start(looks_up, NULL);
    for (ULONGLONG end = GetTickCount64() + 5000; GetTickCount64() < end && !faults_seen;) LdrFlushAlternateResourceModules();
    over = 1;
    check(WaitForMultipleObjects(4, t, TRUE, 20000) < 4 && !faults_seen, "satellite.flushed");
    check(german(one), "satellite.found-again");
    FreeLibrary(one), unlocalized(L"m11sat.dll"), RemoveDirectoryW(file(L"de-DE")), no_files();
}
#define MANY 80
static void satellites_many(void) {
    static HMODULE m[MANY];
    WCHAR name[40];
    int found = 0, loaded = 0;
    for (int i = 0; i < MANY; i++) {
        swprintf(name, 40, L"m11sat%d.dll", i);
        loaded += localized(name) && (m[i] = LoadLibraryW(file(name)));
    }
    for (int i = 0; i < MANY; i++) found += m[i] && german(m[i]);
    SAY(found == MANY, "%d of %d", found, loaded);
    check(loaded == MANY && found == MANY, "satellite.many");
    for (int i = 0; i < MANY; i++) swprintf(name, 40, L"m11sat%d.dll", i), FreeLibrary(m[i]), unlocalized(name);
    RemoveDirectoryW(file(L"de-DE")), no_files();
}
#else
// The images that pe_writer.h writes are 64-bit ones.
static void satellites_flushed(void) {}
static void satellites_many(void) {}
#endif

/// Types 6 and 0x60000000 of a file mapped as data: there is no type FIVE, and an ID as large as
/// an address is no address.
static void large_ids(void) {
    GET(LdrFindResource_U);
    pw_res r[] = {{NULL, 6, NULL, 1, 0, "six", 3}, {NULL, 7, NULL, 1, 0, "other", 5}};
    pw_build(0, 0x180000000ull, r, 2);
    // The second entry of the root directory.
    check(pr32(pw_file, 0x618) == 7, "resource.written"), pw32(pw_file, 0x618, 0x60000000);
    VirtualAlloc((void *)0x60000000, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_NOACCESS);
    BYTE *b = VirtualAlloc(NULL, pw_len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    memcpy(b, pw_file, pw_len);
    const ULONG_PTR six[] = {6, 1, 0}, five[] = {(ULONG_PTR)L"FIVE", 1, 0};
    void *at;
    check(!LdrFindResource_U(b + 1, six, 3, &at), "resource.id");
    // The first look-up that fails in such a mapping has a status of its own on Windows (0xC0000141,
    // run A37).
    const ULONG_PTR nine[] = {9, 1, 0};
    check(LdrFindResource_U(b + 1, nine, 3, &at) != 0, "resource.no-type");
    LONG status = 0;
    CAUGHT(status = LdrFindResource_U(b + 1, five, 3, &at));
    SAY(!raised && status == (LONG)0xC000008A, "status %#lx, raises %#lx", status, raised);
    check(!raised && status == (LONG)0xC000008A, "resource.large-id");
}

/// A name with a NUL inside is not the text that ends there, and nothing behind the text is read.
static void nul_in_a_name(void) {
    GET(LdrFindResource_U);
    static const WCHAR long_name[] = L"AXBC";
    pw_res r[] = {{long_name, 0, NULL, 1, 0, "one", 3}};
    pw_build(0, 0x180000000ull, r, 1);
    int patched = 0;
    for (unsigned i = 0; i + 8 <= pw_len; i++)
        if (!memcmp(pw_file + i, long_name, 8)) pw_file[i + 2] = 0, patched++;
    check(patched == 1, "resource.name-written");
    BYTE *b = VirtualAlloc(NULL, pw_len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    memcpy(b, pw_file, pw_len);
    BYTE *end = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(end + 4096, 4096, PAGE_NOACCESS, &old);
    WCHAR *text = (WCHAR *)(end + 4096) - 2;
    text[0] = 'A', text[1] = 0;
    const ULONG_PTR behind[] = {(ULONG_PTR)L"A\0BC", 1, 0}, last[] = {(ULONG_PTR)text, 1, 0};
    void *at;
    LONG status = 0;
    check(LdrFindResource_U(b + 1, behind, 3, &at) != 0, "resource.nul-in-a-name");
    CAUGHT(status = LdrFindResource_U(b + 1, last, 3, &at));
    SAY(!raised && status, "status %#lx, raises %#lx", status, raised);
    check(!raised && status, "resource.ends-with-its-text");
}

// ------------------------------------------------------- places

/// What is asked for a place that is not all there.
static void places(void) {
    GET(RtlImageNtHeaderEx); GET(LdrGetDllFullName); GET(LdrFindEntryForAddress); GET(RtlFindMessage);
    GET(LdrEnumResources);
    HMODULE k = GetModuleHandleA("kernel32.dll");
    void *at = NULL;
    // The headers start within the size, and end behind it.
    BYTE *b = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old, head = 4096 - 8;
    VirtualProtect(b + 4096, 4096, PAGE_NOACCESS, &old);
    *(WORD *)b = IMAGE_DOS_SIGNATURE, ((IMAGE_DOS_HEADER *)b)->e_lfanew = (LONG)head, *(DWORD *)(b + head) = IMAGE_NT_SIGNATURE;
    LONG status = 0;
    CAUGHT(status = RtlImageNtHeaderEx(0, b, 4096, &at));
    check(!raised && status == (LONG)0xC000007B && !at, "headers.end-behind-the-size");
    WCHAR text[4] = {0x7777, 0x7777, 0x7777, 0x7777};
    for (USHORT room = 0; room < 2; room++) {
        STRING16 s = {0, room, text};
        LdrGetDllFullName(k, &s);
    }
    check(text[0] >> 8 == 0x77 && text[1] == 0x7777, "name.within-its-room");
    check(LdrFindEntryForAddress((void *)0x10, &at) == (LONG)0xC0000135, "address.nowhere");
    static const struct { ULONG blocks, low, high, offset; USHORT length, flags; WCHAR text[6]; } table = {1, 0x101, 0x101, 16, 16, 1, L"told\n"};
    pw_res r[] = {{NULL, 11, NULL, 1, 0, &table, sizeof table}};
    pw_build(0, 0x180000000ull, r, 1);
    BYTE *file = VirtualAlloc(NULL, pw_len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    memcpy(file, pw_file, pw_len);
    check(!RtlFindMessage(file + 1, 11, 0, 0x101, &at), "message.found");
    CAUGHT(RtlFindMessage(file + 1, 11, 0, 0x101, NULL));
    check(raised == STATUS_ACCESS_VIOLATION, "message.no-place");
    CAUGHT(LdrEnumResources(file + 1, NULL, 0, NULL, NULL));
    check(raised == STATUS_ACCESS_VIOLATION, "resource.no-count");
}

// ------------------------------------------------------- activation contexts

NT(LONG, RtlCreateActivationContext, ULONG, const void *, ULONG, void *, void *, HANDLE *);
NT(LONG, RtlActivateActivationContext, ULONG, HANDLE, ULONG_PTR *);
NT(LONG, RtlGetActiveActivationContext, HANDLE *);
NT(LONG, RtlQueryInformationActivationContext, ULONG, HANDLE, void *, ULONG, void *, SIZE_T, SIZE_T *);
NT(LONG, RtlFindActivationContextSectionString, ULONG, const GUID *, ULONG, const STRING16 *, void *);
NT(LONG, RtlFindActivationContextSectionGuid, ULONG, const GUID *, ULONG, const GUID *, void *);
NT(LONG, RtlQueryActivationContextApplicationSettings, ULONG, HANDLE, const WCHAR *, const WCHAR *, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlAllocateActivationContextStack, void **);

static const char manifest[] =
    "<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'>"
    "<assemblyIdentity type='win32' name='m11.loader' version='1.0.0.0'/>"
    "<file name='m11ldrx.dll'><windowClass versioned='no'>M11LoaderClass</windowClass></file>"
    "<application xmlns='urn:schemas-microsoft-com:asm.v3'><windowsSettings>"
    "<longPathAware xmlns='http://schemas.microsoft.com/SMI/2016/WindowsSettings'>true</longPathAware>"
    "</windowsSettings></application></assembly>";
static HANDLE context(void) {
    static BOOL made;
    if (!made) {
        DWORD n;
        HANDLE f = CreateFileW(file(L"m11ldr.manifest"), GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        WriteFile(f, manifest, sizeof manifest - 1, &n, NULL), CloseHandle(f), made = TRUE;
    }
    ACTCTXW a = {.cbSize = sizeof a, .lpSource = file(L"m11ldr.manifest")};
    return CreateActCtxW(&a);
}
/// A context of its own, active, for each of 64 rounds of `call`, which raises: all of it
/// is gone after them.
#define CONTEXT_GOES(what, call)                                                                    \
    do {                                                                                            \
        int before_ = 0, raises_ = 0;                                                               \
        for (int i_ = 0; i_ < 72; i_++) {                                                           \
            ULONG_PTR cookie_ = 0;                                                                  \
            h = context();                                                                          \
            ActivateActCtx(h, &cookie_);                                                            \
            CAUGHT(call);                                                                           \
            raises_ += raised == STATUS_ACCESS_VIOLATION;                                           \
            DeactivateActCtx(0, cookie_), ReleaseActCtx(h);                                         \
            if (i_ == 7) before_ = blocks();                                                        \
        }                                                                                           \
        int left_ = blocks() - before_;                                                             \
        SAY(raises_ == 72 && left_ < 32, "%d of 72 raise, %d blocks are left", raises_, left_);     \
        check(raises_ == 72 && left_ < 32, "context." what);                                        \
    } while (0)

static void contexts(void) {
    GET(RtlGetActiveActivationContext); GET(RtlQueryInformationActivationContext); GET(RtlFindActivationContextSectionString);
    GET(RtlQueryActivationContextApplicationSettings);
    HANDLE h = context();
    void *bad = no_page();
    BYTE b[600];
    SIZE_T n;
    ULONG first = 1;
    check(h != INVALID_HANDLE_VALUE, "context.made"), ReleaseActCtx(h);
    CONTEXT_GOES("active", RtlGetActiveActivationContext(bad));
    CONTEXT_GOES("basic", RtlQueryInformationActivationContext(0, h, NULL, 1, bad, 64, NULL));
    CONTEXT_GOES("basic-size", RtlQueryInformationActivationContext(0, h, NULL, 1, b, sizeof b, bad));
    CONTEXT_GOES("detailed", RtlQueryInformationActivationContext(0, h, NULL, 2, bad, 4096, NULL));
    CONTEXT_GOES("assembly", RtlQueryInformationActivationContext(0, h, &first, 3, bad, 4096, NULL));
    CONTEXT_GOES("assembly-index", RtlQueryInformationActivationContext(0, h, bad, 3, b, sizeof b, &n));
    STRING16 name = {22, 24, bad}, right;
    ACTCTX_SECTION_KEYED_DATA d = {.cbSize = sizeof d};
    CONTEXT_GOES("string", RtlFindActivationContextSectionString(0, NULL, 2, &name, &d));
    set(&right, L"m11ldrx.dll");
    DWORD old;
    ACTCTX_SECTION_KEYED_DATA *fixed = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    *fixed = d, VirtualProtect(fixed, 4096, PAGE_READONLY, &old);
    CONTEXT_GOES("data", RtlFindActivationContextSectionString(1, NULL, 2, &right, fixed));
    CONTEXT_GOES("setting-name", RtlQueryActivationContextApplicationSettings(0, h, NULL, bad, (WCHAR *)b, 100, &n));
    static const WCHAR space[] = L"http://schemas.microsoft.com/SMI/2016/WindowsSettings";
    CONTEXT_GOES("setting", RtlQueryActivationContextApplicationSettings(0, h, space, L"longPathAware", bad, 100, &n));
    no_files();
}
static void contexts_made(void) {
    GET(RtlCreateActivationContext); GET(RtlActivateActivationContext); GET(RtlGetActiveActivationContext);
    void *bad = no_page(), *active = NULL;
    BYTE *peb = *(BYTE **)((BYTE *)NtCurrentTeb() + (sizeof(void *) == 8 ? 0x60 : 0x30));
    const void *data = *(void **)(peb + (sizeof(void *) == 8 ? 0x308 : 0x200));
    check(data != NULL, "context.system-default");
    LEAVES_NOTHING("context", RtlCreateActivationContext(0, data, 0, NULL, NULL, bad));
    HANDLE h = context();
    CAUGHT(RtlActivateActivationContext(0, h, bad));
    check(raised == STATUS_ACCESS_VIOLATION, "context.bad-cookie-raises");
    RtlGetActiveActivationContext(&active);
    check(!active, "context.not-active");
    no_files();
}
static void context_stacks(void) {
    GET(RtlAllocateActivationContextStack);
    void **fixed = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READONLY);
    LEAVES_NOTHING("context-stack", RtlAllocateActivationContextStack(fixed));
}
/// The handle of a file mapped flat is no loaded module's. Windows reads the module as if it
/// were flat, and raises (run A36).
static void flat_exports(void) {
    GET(RtlFindExportedRoutineByName);
    check(!RtlFindExportedRoutineByName((BYTE *)GetModuleHandleA("kernel32.dll") + 1, "GetTickCount"), "export.of-a-flat-file");
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"modules-listed", modules_listed, FALSE}, {"modules-told", modules_told, FALSE}, {"modules-told-size", modules_told_size, FALSE},
        {"found-by-name", found_by_name, FALSE}, {"reference-ex", reference_ex, TRUE},
        {"reference-by-name", reference_by_name, TRUE}, {"reference-by-mapping", reference_by_mapping, TRUE},
        {"changed-mapping", changed_mapping, TRUE}, {"notified", notified, FALSE},
        {"found-by-address", found_by_address, FALSE}, {"verified", verified, FALSE}, {"verified-section", verified_section, TRUE},
        {"verified-cut", verified_cut, TRUE},
        {"delay-loaded", delay_loaded, TRUE}, {"satellites-flushed", satellites_flushed, FALSE}, {"satellites-many", satellites_many, FALSE},
        {"contexts", contexts, FALSE}, {"contexts-made", contexts_made, FALSE}, {"context-stacks", context_stacks, TRUE},
        {"large-ids", large_ids, FALSE}, {"nul-in-a-name", nul_in_a_name, FALSE}, {"places", places, FALSE}, {"flat-exports", flat_exports, TRUE},
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
