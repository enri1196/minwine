// level: crt
// link: ntdll advapi32 m11_b_p04_dll
// cflags: -fms-extensions -Wl,-delayload=m11_b_p04_dll.dll
//
// M11, D1277: the loader's smaller functions, checked by the program itself:
// Wine has no most of them (D49). The rules are Learn's
// (LdrRegisterDllNotification, LdrFastFailInLoaderCallout,
// QueryOptionalDelayLoadedAPI, IsApiSetImplemented, the PE format's
// relocations) and phnt's; the ones marked "inferred" are minwine's.

#include "m11_b_p04.h"

#ifdef _WIN64
#define DLL "m11_b_p04_dll.dll"
#else
#define DLL "m11_b_p04_dll_x86.dll"
#endif
#define WIDE_(s) L##s
#define WIDE(s) WIDE_(s)
#define WDLL WIDE(DLL)

typedef struct {
    ULONG Flags;
    const Unicode *FullDllName, *BaseDllName;
    void *DllBase;
    ULONG SizeOfImage;
} Notification;
typedef void(CALLBACK *Notify)(ULONG, const Notification *, void *);
typedef struct {
    ULONG Size, Flags;
    void(NTAPI *Callback)(void *, const char *);
    void *Parameter;
    struct {
        HANDLE Section;
        ACCESS_MASK Access;
        void *Attributes;
        ULONG Protection, Allocation;
    } Info;
    USHORT Characteristics;
} VerifyInfo;

NT(WCHAR *) RtlGetNtSystemRoot(void);
NT(ULONG) LdrRegisterDllNotification(ULONG, Notify, void *, void **);
NT(ULONG) LdrUnregisterDllNotification(void *);
NT(void *) RtlFindExportedRoutineByName(void *, const char *);
NT(BOOLEAN) RtlIsThreadWithinLoaderCallout(void);
NT(void) LdrFastFailInLoaderCallout(void);
NT(ULONG) LdrGetProcedureAddressEx(void *, const Ansi *, ULONG, void **, ULONG);
NT(ULONG) LdrGetProcedureAddressForCaller(void *, const Ansi *, ULONG, void **, ULONG, void *);
NT(ULONG) LdrGetDllHandleByName(const Unicode *, const Unicode *, void **);
NT(ULONG) LdrGetDllHandleByMapping(void *, void **);
NT(BOOLEAN) LdrIsModuleSxsRedirected(void *);
NT(ULONG) LdrQueryModuleServiceTags(void *, ULONG *, ULONG *);
NTP(LdrGetKnownDllSectionHandle, const WCHAR *, BOOLEAN, HANDLE *);
NT(ULONG) LdrQueryOptionalDelayLoadedAPI(void *, const char *, const char *, ULONG);
NT(ULONG) LdrControlFlowGuardEnforced(void);
NTP(LdrSetAppCompatDllRedirectionCallback, ULONG, void *, void *);
NT(USHORT *) LdrProcessRelocationBlock(void *, ULONG, USHORT *, LONG_PTR);
NT(USHORT *) LdrProcessRelocationBlockEx(ULONG, void *, ULONG, USHORT *, LONG_PTR);
NT(ULONG) LdrVerifyImageMatchesChecksum(HANDLE, void(NTAPI *)(void *, const char *), void *, USHORT *);
NT(ULONG) LdrVerifyImageMatchesChecksumEx(HANDLE, VerifyInfo *);
NTP(LdrAddLoadAsDataTable, void *, const WCHAR *, SIZE_T, HANDLE, HANDLE); // five: run r1
NT(ULONG) LdrGetFileNameFromLoadAsDataTable(void *, WCHAR **);
NT(ULONG) LdrRemoveLoadAsDataTable(void *, void **, SIZE_T *, ULONG);
NT(ULONG) ApiSetQueryApiSetPresence(const Unicode *, BOOLEAN *);
NT(ULONG) ApiSetQueryApiSetPresenceEx(const Unicode *, BOOLEAN *, BOOLEAN *);
NT(ULONG) RtlIsApiSetImplemented(const char *);
__declspec(dllimport) int p04_delayed(void);
typedef struct {
    void *BaseAddress;
    SIZE_T SizeOfImage;
    ULONG Sequence, TimeDateStamp, CheckSum;
    WCHAR ImageName[32];
    ULONG Version[2];
} Unloaded;
NT(Unloaded *) RtlGetUnloadEventTrace(void);
NT(void) RtlGetUnloadEventTraceEx(ULONG **, ULONG **, void **);
NT(ULONG) RtlLockModuleSection(void *);
NT(ULONG) RtlUnlockModuleSection(void *);

#define ST_DLL_NOT_FOUND 0xC0000135u
#define ST_ENTRYPOINT_NOT_FOUND 0xC0000139u
#define ST_NAME_NOT_FOUND 0xC0000034u
#define ST_CHECKSUM 0xC0000221u
#define ST_NOT_FOUND 0xC0000225u

static struct Seen {
    ULONG reason, flags, size;
    void *base, *context;
    int named, attached;
} seen[8];
static int seen_count;

static void CALLBACK notified(ULONG reason, const Notification *n, void *context) {
    WCHAR name[] = WDLL;
    USHORT bytes = sizeof name - 2;
    if (n->BaseDllName->Length != bytes || _wcsnicmp(n->BaseDllName->Buffer, name, bytes / 2))
        return;
    int *attached = RtlFindExportedRoutineByName(n->DllBase, "p04_attached");
    const Unicode *full = n->FullDllName;
    int named = full->Length > bytes && full->Buffer[1] == ':' &&
                !_wcsnicmp(full->Buffer + (full->Length - bytes) / 2, name, bytes / 2);
    seen[seen_count++ % 8] =
        (struct Seen){reason, n->Flags, n->SizeOfImage, n->DllBase, context, named, attached ? *attached : -1};
}

static void notifications(void) {
    void *cookie = NULL, *second = NULL;
    int context;
    EQUAL(LdrRegisterDllNotification(1, notified, NULL, &cookie), ST_INVALID_PARAMETER);
    EQUAL(LdrRegisterDllNotification(0, notified, &context, &cookie), 0);
    CHECK(cookie != NULL);
    HMODULE dll = LoadLibraryA(DLL);
    CHECK(dll != NULL);
    EQUAL(seen_count, 1);
    // The notice comes before DllMain.
    EQUAL(seen[0].reason, 1);
    EQUAL(seen[0].attached, 0);
    EQUAL(seen[0].flags, 0);
    CHECK(seen[0].base == dll && seen[0].context == &context && seen[0].named);
    IMAGE_NT_HEADERS *nt = (void *)((char *)dll + ((IMAGE_DOS_HEADER *)dll)->e_lfanew);
    EQUAL(seen[0].size, nt->OptionalHeader.SizeOfImage);
    int *within = (int *)GetProcAddress(dll, "p04_within");
    CHECK(within && *within == 1);
    // A second load brings nothing.
    CHECK(LoadLibraryA(DLL) == dll);
    CHECK(FreeLibrary(dll));
    EQUAL(seen_count, 1);
    // The notice of the unload comes after DllMain, with every function told.
    EQUAL(LdrRegisterDllNotification(0, notified, NULL, &second), 0);
    CHECK(second != cookie);
    CHECK(FreeLibrary(dll));
    EQUAL(seen_count, 3);
    EQUAL(seen[1].reason, 2);
    EQUAL(seen[1].attached, 2);
    CHECK(seen[1].base == dll && seen[1].context == &context && seen[2].context == NULL);
    EQUAL(LdrUnregisterDllNotification(second), 0);
    EQUAL(LdrUnregisterDllNotification(cookie), 0);
    EQUAL(LdrUnregisterDllNotification(cookie), ST_DLL_NOT_FOUND);
    dll = LoadLibraryA(DLL);
    FreeLibrary(dll);
    EQUAL(seen_count, 3);
}

static void *own;
static LONG told, late, over;
static void CALLBACK once(ULONG reason, const Notification *n, void *context) {
    (void)reason;
    (void)n;
    (void)context;
    told++;
    CHECK(!LdrUnregisterDllNotification(own));
}
static void CALLBACK slowly(ULONG reason, const Notification *n, void *context) {
    (void)reason;
    (void)n;
    (void)context;
    Sleep(1);
    if (over)
        InterlockedIncrement(&late);
}
static DWORD WINAPI loads(void *stop) {
    while (WaitForSingleObject(stop, 0))
        FreeLibrary(LoadLibraryA(DLL));
    return 0;
}
// A function may end its own notices, and gets none once another thread's call
// that ends them is back.
static void ending(void) {
    EQUAL(LdrRegisterDllNotification(0, once, NULL, &own), 0);
    FreeLibrary(LoadLibraryA(DLL));
    EQUAL(told, 1);
    HANDLE stop = CreateEventW(NULL, TRUE, FALSE, NULL), thread = CreateThread(NULL, 0, loads, stop, 0, NULL);
    for (int i = 0; i < 60; i++) {
        void *cookie;
        InterlockedExchange(&over, 0);
        EQUAL(LdrRegisterDllNotification(0, slowly, NULL, &cookie), 0);
        Sleep(i % 4);
        EQUAL(LdrUnregisterDllNotification(cookie), 0);
        InterlockedExchange(&over, 1);
        Sleep(3);
    }
    SetEvent(stop);
    WaitForSingleObject(thread, INFINITE);
    EQUAL(late, 0);
}

// The last 64 unloaded DLLs, the oldest replaced first.
static void unload_trace(void) {
    Unloaded *trace = RtlGetUnloadEventTrace();
    ULONG *size, *count, newest = 0;
    void *array;
    RtlGetUnloadEventTraceEx(&size, &count, &array);
    EQUAL(*size, sizeof *trace);
    EQUAL(*count, 64);
    // Not settled by the native run 52106714478 (D1416): the third answer is
    // the address of a pointer to an array, but not to this one, and no entry of
    // this one was the DLL's that was unloaded.
    int whole = *(Unloaded **)array == trace;
    HMODULE dll = LoadLibraryA(DLL);
    IMAGE_NT_HEADERS *nt = (void *)((char *)dll + ((IMAGE_DOS_HEADER *)dll)->e_lfanew);
    IMAGE_NT_HEADERS now = *nt;
    for (int i = 0; i < 64; i++)
        if (trace[i].BaseAddress && trace[i].Sequence > newest)
            newest = trace[i].Sequence;
    FreeLibrary(dll);
    Unloaded *e = &trace[(newest + 1) % 64];
    printf("unload trace: one array %d, its next entry the DLL's %d\n", whole,
           e->BaseAddress == dll && e->Sequence == newest + 1);
    if (e->BaseAddress != dll)
        return;
    EQUAL(e->SizeOfImage, now.OptionalHeader.SizeOfImage);
    EQUAL(e->TimeDateStamp, now.FileHeader.TimeDateStamp);
    EQUAL(e->CheckSum, now.OptionalHeader.CheckSum);
    CHECK(!lstrcmpiW(e->ImageName, WDLL));
}

static void locked_sections(void) {
    // The sections of a small DLL, which the working set has room for.
    HMODULE dll = LoadLibraryA(DLL);
    void *data = GetProcAddress(dll, "p04_attached"), *code = GetProcAddress(dll, "p04_delayed");
    EQUAL(RtlLockModuleSection(data), 0);
    CHECK(VirtualUnlock(data, 4));
    EQUAL(RtlLockModuleSection(code), 0);
    EQUAL(RtlUnlockModuleSection(code), 0);
    // No longer locked.
    CHECK(!VirtualUnlock(code, 1) && GetLastError() == ERROR_NOT_LOCKED);
    FreeLibrary(dll);
    // In no module: Windows gives another status (run 52106714478, D1416).
    int local;
    printf("in no module: %lx\n", RtlLockModuleSection(&local));
}

// A `;` in the name of a directory of the search ends it (run 52106714478).
static void semicolon(void) {
    WCHAR dir[MAX_PATH], from[MAX_PATH], to[MAX_PATH + 16];
    GetTempPathW(MAX_PATH, dir);
    lstrcatW(dir, L"p04;dir");
    CreateDirectoryW(dir, NULL);
    GetModuleFileNameW(NULL, from, MAX_PATH);
    wsprintfW(to, L"%s\\p04data.dll", dir);
    CHECK(CopyFileW(from, to, FALSE));
    DLL_DIRECTORY_COOKIE cookie = AddDllDirectory(dir);
    HMODULE data = LoadLibraryExW(L"p04data.dll", NULL, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_SEARCH_USER_DIRS);
    CHECK(data == NULL);
    // What is before the `;` is searched: inferred.
    wcscpy(wcschr(to, L';'), L"\\p04data.dll");
    WCHAR first[MAX_PATH];
    wcscpy(first, dir);
    *wcschr(first, L';') = 0;
    CreateDirectoryW(first, NULL);
    CHECK(CopyFileW(from, to, FALSE));
    data = LoadLibraryExW(L"p04data.dll", NULL, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_SEARCH_USER_DIRS);
    CHECK(data != NULL);
    FreeLibrary(data);
    DeleteFileW(to);
    RemoveDirectoryW(first);
    RemoveDllDirectory(cookie);
    wsprintfW(to, L"%s\\p04data.dll", dir);
    DeleteFileW(to);
    RemoveDirectoryW(dir);
}

static void callouts(void) {
    EQUAL(RtlIsThreadWithinLoaderCallout(), 0);
    LdrFastFailInLoaderCallout();
    char command[MAX_PATH + 16];
    GetModuleFileNameA(NULL, command, MAX_PATH);
    lstrcatA(command, " fail");
    SetEnvironmentVariableA("P04_FAIL", "1");
    STARTUPINFOA si = {0};
    PROCESS_INFORMATION pi;
    CHECK(CreateProcessA(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi));
    SetEnvironmentVariableA("P04_FAIL", NULL);
    EQUAL(WaitForSingleObject(pi.hProcess, 30000), WAIT_OBJECT_0);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    EQUAL(code, 0xC0000409); // STATUS_STACK_BUFFER_OVERRUN, a fast fail
}

static void modules(void) {
    HMODULE k32 = GetModuleHandleA("kernel32.dll");
    void *want = (void *)GetProcAddress(k32, "Sleep"), *got = NULL;
    Ansi name = as("Sleep"), none = as("NoSuchExport");
    EQUAL(LdrGetProcedureAddressEx(k32, &name, 0, &got, 0), 0);
    CHECK(got == want);
    got = NULL;
    EQUAL(LdrGetProcedureAddressForCaller(k32, &name, 0, &got, 1, modules), 0);
    CHECK(got == want);
    EQUAL(LdrGetProcedureAddressEx(k32, &none, 0, &got, 0), ST_ENTRYPOINT_NOT_FOUND);
    EQUAL(LdrGetProcedureAddressEx(k32, &name, 0, &got, 0x100), 0);
    // The program crashed after this on Windows, without a word more: what
    // follows, and the steps after this one, are not confirmed there.

    HMODULE dll = LoadLibraryA(DLL);
    Unicode base = us(WDLL), other = us(L"KERNEL32.DLL"), absent = us(L"nosuch.dll"), full;
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(dll, path, MAX_PATH);
    full = us(path);
    CHECK(OR_RAISES(LdrGetDllHandleByName(NULL, NULL, &got) == ST_INVALID_PARAMETER));
    EQUAL(LdrGetDllHandleByName(&absent, NULL, &got), ST_DLL_NOT_FOUND);
    EQUAL(LdrGetDllHandleByName(&other, &full, &got), ST_DLL_NOT_FOUND);
    EQUAL(LdrGetDllHandleByName(&other, NULL, &got), 0);
    CHECK(got == k32);
    // Each success is a reference: three more frees than loads unload it.
    EQUAL(LdrGetDllHandleByName(&base, &full, &got), 0);
    CHECK(got == dll);
    HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE mapping = CreateFileMappingW(file, NULL, PAGE_READONLY, 0, 0, NULL);
    void *data = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
    CHECK(data != NULL);
    got = NULL;
    EQUAL(LdrGetDllHandleByMapping(data, &got), 0);
    CHECK(got == dll);
    EQUAL(LdrGetDllHandleByMapping(dll, &got), 0);
    UnmapViewOfFile(data);
    CloseHandle(mapping);
    CloseHandle(file);
    static char nothing[0x1000];
    CHECK(OR_RAISES(LdrGetDllHandleByMapping(nothing, &got) == 0xC000007B)); // inferred
    for (int i = 0; i < 3; i++) {
        FreeLibrary(dll);
        CHECK(GetModuleHandleA(DLL) == dll);
    }
    FreeLibrary(dll);
    CHECK(GetModuleHandleA(DLL) == NULL);

    EQUAL(LdrIsModuleSxsRedirected(k32), 0);
    WCHAR windows[MAX_PATH];
    GetWindowsDirectoryW(windows, MAX_PATH);
    EQUAL(lstrcmpiW(RtlGetNtSystemRoot(), windows), 0);
    EQUAL(LdrControlFlowGuardEnforced(), 0);
    // None: Windows would call one for the loads that follow.
    CHECK(OR_RAISES(LdrSetAppCompatDllRedirectionCallback(0, NULL, NULL) == 0));
    ULONG tags[2], count = 2;
    EQUAL(LdrQueryModuleServiceTags(k32, tags, &count), 0);
    EQUAL(count, 0);
    CHECK(OR_RAISES(LdrQueryModuleServiceTags(nothing, tags, &count) == ST_DLL_NOT_FOUND)); // inferred

    // Windows' 32-bit ntdll does not have it (run 52106714478).
#ifdef _WIN64
    HANDLE section = NULL;
    EQUAL(LdrGetKnownDllSectionHandle(L"nosuch.dll", FALSE, &section), ST_NAME_NOT_FOUND);
    EQUAL(LdrGetKnownDllSectionHandle(L"kernel32.dll", FALSE, &section), 0);
    void *view = MapViewOfFile(section, FILE_MAP_READ, 0, 0, 0);
    CHECK(view && *(USHORT *)view == IMAGE_DOS_SIGNATURE);
    UnmapViewOfFile(view);
    CloseHandle(section);
#endif
}

static void delay_loads(void) {
    void *self = GetModuleHandleA(NULL);
    EQUAL(LdrQueryOptionalDelayLoadedAPI(self, DLL, "p04_delayed", 1), ST_INVALID_PARAMETER);
    EQUAL(LdrQueryOptionalDelayLoadedAPI(self, "nosuch.dll", "p04_delayed", 0), ST_DLL_NOT_FOUND); // inferred
    CHECK(GetModuleHandleA(DLL) == NULL);
    EQUAL(LdrQueryOptionalDelayLoadedAPI(self, DLL, "p04_nosuch", 0), ST_ENTRYPOINT_NOT_FOUND);
    char upper[] = DLL;
    for (char *c = upper; *c; c++)
        if (*c >= 'a' && *c <= 'z')
            *c -= 32;
    EQUAL(LdrQueryOptionalDelayLoadedAPI(self, upper, "p04_delayed", 0), 0);
    EQUAL(p04_delayed(), 1);
}

static void relocations(void) {
    BYTE page[24];
    for (int i = 0; i < 24; i++)
        page[i] = (BYTE)i;
    USHORT block[] = {0xA000, 0x3008, 0x100C, 0x200E, 0x0010, 0x7010};
    CHECK(LdrProcessRelocationBlock(page, 5, block, 0x20003) == block + 5);
    EQUAL(*(UNALIGNED ULONGLONG *)page, 0x0706050403020100 + 0x20003);
    EQUAL(*(UNALIGNED ULONG *)(page + 8), 0x0B0A0908 + 0x20003);
    EQUAL(*(UNALIGNED USHORT *)(page + 12), 0x0D0C + 2);
    EQUAL(*(UNALIGNED USHORT *)(page + 14), 0x0F0E + 3);
    EQUAL(page[16], 16);
    CHECK(LdrProcessRelocationBlock(page, 6, block, 0) == NULL);
    CHECK(LdrProcessRelocationBlockEx(0x8664, page, 1, block, -1) == block + 1);
    EQUAL(*(UNALIGNED ULONGLONG *)page, 0x0706050403020100 + 0x20002);
    CHECK(OR_RAISES(LdrProcessRelocationBlockEx(0x1234, page, 1, block, 1) == NULL));
}

static int imports, kernel32_seen;
static void NTAPI import(void *parameter, const char *name) {
    CHECK(parameter == (void *)&imports);
    imports++;
    kernel32_seen |= !_stricmp(name, "kernel32.dll");
}

static void checksums(void) {
    static BYTE file[1 << 20];
    DWORD size = 0, done;
    char dir[MAX_PATH], temp[MAX_PATH];
    GetModuleFileNameA(NULL, dir, MAX_PATH);
    lstrcpyA(strrchr(dir, '\\') + 1, DLL);
    HANDLE h = CreateFileA(dir, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    CHECK(ReadFile(h, file, sizeof file, &size, NULL) && size && size < sizeof file);
    CloseHandle(h);
    IMAGE_NT_HEADERS *nt = (void *)(file + ((IMAGE_DOS_HEADER *)file)->e_lfanew);
    nt->OptionalHeader.CheckSum = 0;
    ULONGLONG sum = 0;
    for (DWORD i = 0; i < size; i += 2)
        sum += file[i] | file[i + 1] << 8;
    while (sum >> 16)
        sum = (sum & 0xFFFF) + (sum >> 16);
    nt->OptionalHeader.CheckSum = (ULONG)sum + size;
    GetTempPathA(MAX_PATH, dir);
    GetTempFileNameA(dir, "p04", 0, temp);
    h = CreateFileA(temp, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    WriteFile(h, file, size, &done, NULL);
    USHORT characteristics = 0;
    EQUAL(LdrVerifyImageMatchesChecksum(h, import, &imports, &characteristics), 0);
    EQUAL(characteristics, nt->FileHeader.Characteristics);
    CHECK(imports >= 1 && kernel32_seen);
    int before = imports;
    VerifyInfo info = {sizeof info, 4, import, &imports, {NULL, SECTION_MAP_READ, NULL, PAGE_READONLY, SEC_COMMIT}, 0};
    EQUAL(LdrVerifyImageMatchesChecksumEx(h, &info), 0);
    EQUAL(info.Characteristics, characteristics);
    CHECK(imports == before && !info.Info.Section);
    info.Flags = 3;
    EQUAL(LdrVerifyImageMatchesChecksumEx(h, &info), 0);
    CHECK(imports == 2 * before && info.Info.Section);
    CloseHandle(info.Info.Section);
    info.Size--;
    EQUAL(LdrVerifyImageMatchesChecksumEx(h, &info), 0xC00000F0); // native run A35
    BYTE changed = file[size - 1] ^ 1;
    SetFilePointer(h, (LONG)size - 1, NULL, FILE_BEGIN);
    WriteFile(h, &changed, 1, &done, NULL);
    EQUAL(LdrVerifyImageMatchesChecksum(h, NULL, NULL, NULL), ST_CHECKSUM);
    SetFilePointer(h, 0, NULL, FILE_BEGIN);
    WriteFile(h, &changed, 1, &done, NULL);
    CHECK(LdrVerifyImageMatchesChecksum(h, NULL, NULL, NULL) != 0);
    CloseHandle(h);
}

static void data_table(void) {
    static char view[16];
    WCHAR path[] = L"C:\\dir\\file.dll", *name = NULL;
    void *handle = view + 1, *base = NULL;
    SIZE_T size = 0;
    // The statuses are those of native runs A35 and A36, and the places stay as they are (D1428).
    EQUAL(LdrAddLoadAsDataTable(handle, path, 0x1234, NULL, NULL), 0);
    path[0] = 'D';
    EQUAL(LdrGetFileNameFromLoadAsDataTable(handle, &name), 0);
    CHECK(name && !lstrcmpW(name, L"C:\\dir\\file.dll"));
    EQUAL(LdrGetFileNameFromLoadAsDataTable(view + 8, &name), 0xC0000001);
    EQUAL(LdrRemoveLoadAsDataTable(handle, &base, &size, 0), 0);
    CHECK(!base && !size);
    EQUAL(LdrRemoveLoadAsDataTable(handle, &base, &size, 0), ST_ENTRYPOINT_NOT_FOUND);
}

static void api_sets(void) {
    static const struct {
        const char *name;
        ULONG status, implemented;
        BOOLEAN known, present;
    } sets[] = {
        {"api-ms-win-core-file-l1-2-0", 0, 0, 1, 1},
        // With the ending one function refuses it (native run 52290304004).
        {"API-MS-Win-Core-File-L1-2-1.dll", 0, ST_INVALID_PARAMETER, 1, 1},
        {"api-ms-win-no-such-contract-l1-1-0", 0, ST_NOT_FOUND, 0, 0},
        // The schema has it, without a host.
        {"api-ms-win-coremessaging-host-l1-1-0", 0, ST_NOT_FOUND, 1, 0},
        {"kernel32.dll", ST_INVALID_PARAMETER, ST_INVALID_PARAMETER, 0, 0},
        {"", ST_INVALID_PARAMETER, ST_INVALID_PARAMETER, 0, 0},
    };
    for (size_t i = 0; i < COUNT(sets); i++) {
        WCHAR wide[64];
        MultiByteToWideChar(CP_ACP, 0, sets[i].name, -1, wide, 64);
        Unicode name = us(wide);
        BOOLEAN known = 9, present = 9;
        EQUAL(ApiSetQueryApiSetPresenceEx(&name, &known, &present), sets[i].status);
        EQUAL(known, sets[i].known);
        EQUAL(present, sets[i].present);
        present = 9;
        EQUAL(ApiSetQueryApiSetPresence(&name, &present), sets[i].status);
        EQUAL(present, sets[i].present);
        EQUAL(RtlIsApiSetImplemented(sets[i].name), sets[i].implemented); // STATUS_NOT_FOUND is inferred
    }
}

int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) {
        SetErrorMode(SEM_NOGPFAULTERRORBOX);
        LoadLibraryA(DLL);
        return 1;
    }
    CHECK(IMPORT(LdrAddLoadAsDataTable) && IMPORT(LdrSetAppCompatDllRedirectionCallback));
#ifdef _WIN64
    CHECK(IMPORT(LdrGetKnownDllSectionHandle));
#endif
    STEP(notifications());
    STEP(semicolon());
    STEP(unload_trace());
    STEP(locked_sections());
    STEP(callouts());
    STEP(modules());
    STEP(relocations());
    STEP(checksums());
    STEP(data_table());
    STEP(api_sets());
    // Late: a function that ends its own notices may upset Windows' list. The
    // delay load, which keeps the DLL, is after it.
    STEP(ending());
    STEP(delay_loads());
    return checked();
}
