// level: crt
// link: ntdll advapi32
// cflags: -fms-extensions
//
// M11, D1277: the file a name stands for in the active activation context,
// RtlAssert and verifier stops, the loader's failure data, silent process exits, a token's object
// directory, OWNER RIGHTS entries, and the calls minwine refuses. Checked by
// the program itself (D49): Wine lacks nearly all of them. Windows' answers are
// those of the native run 52106714478 (D1416); the checks marked "inferred" are
// minwine's.

#include "m11_b_p04.h"

typedef struct {
    ULONG Status;
    WCHAR DllName[0x20], AdditionalInfo[0x20];
} FailureData;

NTP(RtlDosApplyFileIsolationRedirection_Ustr, ULONG, const Unicode *, const Unicode *, Unicode *, Unicode *, Unicode **,
    ULONG *, SIZE_T *, SIZE_T *);
static void(NTAPI *RtlAssert)(void *, void *, ULONG, char *);
static FailureData *(NTAPI *LdrGetFailureData)(void);
NTP(RtlReportSilentProcessExit, HANDLE, ULONG);
NTP(RtlGetTokenNamedObjectPath, HANDLE, PSID, Unicode *);
static BOOLEAN(NTAPI *RtlOwnerAcesPresent)(PACL);
NTP(RtlAddAccessAllowedAceEx, PACL, ULONG, ULONG, ACCESS_MASK, PSID);

#define ST_KEY_NOT_FOUND 0xC0150008u
#define ST_BUFFER_TOO_SMALL 0xC0000023u
#define ST_NOT_SUPPORTED 0xC00000BBu
#define ST_INVALID_HANDLE 0xC0000008u

static HANDLE context(const char *text, char *path) {
    GetTempPathA(MAX_PATH, path);
    strcat(path, "p04_rest.manifest");
    FILE *f = fopen(path, "wb");
    CHECK(f && fputs(text, f) >= 0);
    fclose(f);
    ACTCTXA a = {.cbSize = sizeof a, .lpSource = path};
    HANDLE h = CreateActCtxA(&a);
    CHECK(h != INVALID_HANDLE_VALUE);
    DeleteFileA(path);
    return h;
}

static void isolation(void) {
    char path[MAX_PATH];
    HANDLE h = context("<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'>"
                       "<file name='p04redir.dll'/><dependency><dependentAssembly>"
                       "<assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' "
                       "processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/>"
                       "</dependentAssembly></dependency></assembly>",
                       path);
    Unicode dll = us(L".dll"), name = us(L"P04Redir"), other = us(L"p04other.dll"), *used = &dll;
    WCHAR room[MAX_PATH] = {0}, wanted[MAX_PATH];
    Unicode fixed = {0, sizeof room, room}, dynamic = {0};
    ULONG flags = 9;
    SIZE_T size = 9, need = 9;
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, &dll, &fixed, NULL, &used, &flags, &size, &need),
          ST_KEY_NOT_FOUND);
    // One of these is not 0 on Windows.
    printf("not redirected: %d %u %u %lu\n", used != NULL, (unsigned)size, (unsigned)need, flags);

    ULONG_PTR cookie;
    CHECK(ActivateActCtx(h, &cookie));
    // The root's own files are beside its manifest.
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, &dll, &fixed, NULL, &used, &flags, &size, &need), 0);
    MultiByteToWideChar(CP_ACP, 0, path, -1, wanted, MAX_PATH);
    wcscpy(wcsrchr(wanted, '\\') + 1, L"P04Redir.dll");
    CHECK(used == &fixed && !wcsicmp(room, wanted) && fixed.Length == 2 * wcslen(wanted));
    // The characters before the file part, and the bytes of MAX_PATH.
    EQUAL(size, wcsrchr(wanted, '\\') + 1 - wanted);
    EQUAL(need, 2 * MAX_PATH);
    // Only a bare name is redirected, and with flag 1 one in the system
    // directory (known from ReactOS's tests of Windows, not observed by us); a
    // name with a dot gets no extension.
    WCHAR system[MAX_PATH], upper[MAX_PATH], below[MAX_PATH], beside[MAX_PATH];
    GetSystemDirectoryW(system, MAX_PATH);
    wsprintfW(upper, L"%s\\P04REDIR", system);
    CharUpperW(upper);
    wsprintfW(below, L"%s\\drivers\\p04redir.dll", system);
    wsprintfW(beside, L"%s2\\p04redir.dll", system);
    wcscat(system, L"\\p04redir.dll");
    const struct {
        const WCHAR *name;
        BOOL found;
        ULONG flags;
    } names[] = {{system, FALSE},
                 {upper, FALSE},
                 {system, TRUE, 1},
                 {upper, TRUE, 1},
                 {L"p04REDIR.dll", TRUE},
                 {below, FALSE},
                 {below, FALSE, 1},
                 {beside, FALSE},
                 {L"E:\\games\\p04redir.dll", FALSE},
                 {L"bin\\p04redir", FALSE},
                 {L".\\p04redir.dll", FALSE},
                 {L"E:p04redir.dll", FALSE},
                 {L"p04redir.", FALSE},
                 {L"p04redir.dll.dll", FALSE},
                 {L"p04redir\\", FALSE},
                 {L"", FALSE}};
    for (int i = 0; i < (int)COUNT(names); i++) {
        Unicode n = us(names[i].name);
        EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(names[i].flags, &n, &dll, &fixed, NULL, &used, NULL, NULL, NULL),
              names[i].found ? 0 : ST_KEY_NOT_FOUND);
    }
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &other, &dll, &fixed, NULL, &used, NULL, NULL, NULL),
          ST_KEY_NOT_FOUND);
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, NULL, &fixed, NULL, &used, NULL, NULL, NULL),
          ST_KEY_NOT_FOUND);
    // A built-in assembly's file is in System32 (D316), not in WinSxS.
    Unicode controls = us(L"comctl32"), little = {0, 10, room};
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &controls, &dll, &little, &dynamic, &used, NULL, NULL, &need), 0);
    EQUAL(need, 2 * MAX_PATH);
    CHECK(used == &dynamic && dynamic.Buffer && GetFileAttributesW(dynamic.Buffer) != INVALID_FILE_ATTRIBUTES);
    CHECK(dynamic.Buffer && !wcsicmp(wcsrchr(dynamic.Buffer, '\\'), L"\\comctl32.dll"));
    HeapFree(GetProcessHeap(), 0, dynamic.Buffer);
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &controls, &dll, &little, NULL, NULL, NULL, NULL, &need),
          ST_BUFFER_TOO_SMALL);
    EQUAL(need, 2 * MAX_PATH);
    // Refused for want of a name or a way to say which place, but not for want of
    // a place: which status that has is inferred.
    CHECK(OR_RAISES(RtlDosApplyFileIsolationRedirection_Ustr(0, NULL, &dll, &fixed, NULL, &used, NULL, NULL, NULL) ==
                    ST_INVALID_PARAMETER));
    ULONG nowhere = RtlDosApplyFileIsolationRedirection_Ustr(0, &name, &dll, NULL, NULL, &used, NULL, NULL, NULL);
    CHECK(nowhere != ST_INVALID_PARAMETER);
    printf("nowhere to go: %lx\n", nowhere);
    CHECK(OR_RAISES(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, &dll, &fixed, &dynamic, NULL, NULL, NULL, NULL) ==
                    ST_INVALID_PARAMETER));
    DeactivateActCtx(0, cookie);
    ReleaseActCtx(h);
}

static int breaks;

static LONG CALLBACK breaking(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != (DWORD)EXCEPTION_BREAKPOINT)
        return EXCEPTION_CONTINUE_SEARCH;
    breaks++;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void silent_exits(void) {
    EQUAL(RtlReportSilentProcessExit(GetCurrentProcess(), 0), 0);
    EQUAL(RtlReportSilentProcessExit((HANDLE)0x7770, 0), ST_INVALID_HANDLE);
    // A watched program: Windows says no more, whether it reports or not.
    WCHAR key[MAX_PATH] = L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\";
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wcscat(key, wcsrchr(self, '\\') + 1);
    DWORD flag = 0x200;
    EQUAL(RegSetKeyValueW(HKEY_LOCAL_MACHINE, key, L"GlobalFlag", REG_DWORD, &flag, sizeof flag), 0);
    EQUAL(RtlReportSilentProcessExit(GetCurrentProcess(), 0), 0);
    flag = 0x100;
    EQUAL(RegSetKeyValueW(HKEY_LOCAL_MACHINE, key, L"GlobalFlag", REG_DWORD, &flag, sizeof flag), 0);
    EQUAL(RtlReportSilentProcessExit(GetCurrentProcess(), 0), 0);
    EQUAL(RegDeleteKeyW(HKEY_LOCAL_MACHINE, key), 0);
}

static void token_path(void) {
    HANDLE token;
    CHECK(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token));
    DWORD session = 99;
    CHECK(ProcessIdToSessionId(GetCurrentProcessId(), &session));
    WCHAR wanted[200];
    Unicode got = {0};
    EQUAL(RtlGetTokenNamedObjectPath(token, NULL, &got), 0);
    wsprintfW(wanted, L"\\Sessions\\%u\\BaseNamedObjects", session);
    CHECK(got.Buffer && !wcscmp(got.Buffer, wanted) && got.Length == 2 * wcslen(wanted));
    HeapFree(GetProcessHeap(), 0, got.Buffer);
    // S-1-15-2-7-8, which is no package's SID: success, but not
    // AppContainerNamedObjects\S-1-15-2-7-8. One of revision 0 is taken too.
    struct {
        BYTE revision, count, authority[6];
        DWORD parts[8];
    } container = {1, 3, {0, 0, 0, 0, 0, 15}, {2, 7, 8, 9, 10, 11, 12, 13}};
    for (; container.revision != 0xFF; container.revision--) {
        EQUAL(RtlGetTokenNamedObjectPath(token, &container, &got), 0);
        CHECK(got.Buffer && !wcsstr(got.Buffer, L"S-1-15-2-7-8"));
        HeapFree(GetProcessHeap(), 0, got.Buffer);
    }
    // A package's: inferred, from Learn's GetAppContainerNamedObjectPath.
    container.revision = 1;
    container.count = 8;
    EQUAL(RtlGetTokenNamedObjectPath(token, &container, &got), 0);
    wsprintfW(wanted, L"\\Sessions\\%u\\AppContainerNamedObjects\\S-1-15-2-7-8-9-10-11-12-13", session);
    CHECK(got.Buffer && !wcscmp(got.Buffer, wanted));
    HeapFree(GetProcessHeap(), 0, got.Buffer);
    EQUAL(RtlGetTokenNamedObjectPath((HANDLE)0x7770, NULL, &got), ST_INVALID_HANDLE);
    CloseHandle(token);
}

static void owner_entries(void) {
    union {
        ACL acl;
        DWORD room[32];
    } a;
    struct {
        BYTE revision, count, authority[6];
        DWORD part;
    } owner = {1, 1, {0, 0, 0, 0, 0, 3}, 4}, everyone = {1, 1, {0, 0, 0, 0, 0, 1}, 0};
    CHECK(InitializeAcl(&a.acl, sizeof a, ACL_REVISION));
    CHECK(!RtlOwnerAcesPresent(&a.acl));
    CHECK(AddAccessAllowedAce(&a.acl, ACL_REVISION, READ_CONTROL, &everyone));
    CHECK(!RtlOwnerAcesPresent(&a.acl));
    // Only for inheritance: inferred.
    EQUAL(RtlAddAccessAllowedAceEx(&a.acl, ACL_REVISION, INHERIT_ONLY_ACE | OBJECT_INHERIT_ACE, READ_CONTROL, &owner), 0);
    CHECK(!RtlOwnerAcesPresent(&a.acl));
    EQUAL(RtlAddAccessAllowedAceEx(&a.acl, ACL_REVISION, 0, READ_CONTROL, &owner), 0);
    CHECK(RtlOwnerAcesPresent(&a.acl));
}

// Windows has these, and none answered STATUS_NOT_SUPPORTED: known limits of
// minwine's, which are printed. (LdrInitShimEngineDynamic crashed there with
// these arguments.)
static void refusals(void) {
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
#define REFUSES(name, type, ...)                                                                                       \
    do {                                                                                                               \
        ULONG(NTAPI * f) type = (void *)GetProcAddress(ntdll, #name);                                                  \
        CHECK(f);                                                                                                      \
        printf(#name ": refused %d\n", f && OR_RAISES(f(__VA_ARGS__) == ST_NOT_SUPPORTED));                            \
    } while (0)
    DWORD policy = 0;
    void *at = NULL;
    LARGE_INTEGER size;
    BYTE hash[16];
    LCID locale;
    REFUSES(RtlSetImageMitigationPolicy, (const WCHAR *, ULONG, ULONG, void *, ULONG), NULL, 0, 0, &policy, 4);
    REFUSES(RtlQueryImageMitigationPolicy, (const WCHAR *, ULONG, ULONG, void *, ULONG), NULL, 0, 0, &policy, 4);
    REFUSES(RtlLockCurrentThread, (void), );
    REFUSES(RtlUnlockCurrentThread, (void), );
    REFUSES(RtlDebugPrintTimes, (void), );
    REFUSES(RtlGetLocaleFileMappingAddress, (void **, LCID *, LARGE_INTEGER *), &at, &locale, &size);
    REFUSES(LdrSetImplicitPathOptions, (void *, ULONG), ntdll, 0);
    REFUSES(RtlComputeImportTableHash, (HANDLE, void *, ULONG), NULL, hash, 1);
    REFUSES(LdrProcessInitializationComplete, (void), );
    CHECK(GetProcAddress(ntdll, "LdrInitShimEngineDynamic"));
}

static void stops(void) {
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    // A variable of ntdll's. What the 32-bit one has was not that text.
    const WCHAR *const *name = (void *)GetProcAddress(ntdll, "RtlNtdllName");
    CHECK(name);
#ifdef _WIN64
    CHECK(!wcscmp(*name, L"ntdll.dll"));
#endif
    ULONG(NTAPI * deployment)(ULONG) = (void *)GetProcAddress(ntdll, "RtlOsDeploymentState");
    CHECK(deployment && deployment(0) == 1); // OS_DEPLOYMENT_STANDARD

    // Without a debugger there is no breakpoint, and the program goes on.
    void *handler = AddVectoredExceptionHandler(1, breaking);
    RtlAssert("1 == 2", "p04.c", 40, NULL);
    RtlAssert("x", "p04.c", 0, "message ");
    VOID(NTAPI * stop)(ULONG_PTR, PSTR, ULONG_PTR, PSTR, ULONG_PTR, PSTR, ULONG_PTR, PSTR, ULONG_PTR, PSTR) =
        (void *)GetProcAddress(ntdll, "RtlApplicationVerifierStop");
    CHECK(stop);
    if (stop)
        stop(0xAB, "p04 stops", 1, "one", ~(ULONG_PTR)0, "all", 0, NULL, 0, NULL);
    EQUAL(breaks, 0);
    RemoveVectoredExceptionHandler(handler);
}

// A failed load leaves it all zero.
static void failure_data(void) {
    CHECK(!LoadLibraryW(L"p04-there-is-no-dll-with-such-a-long-name.dll"));
    FailureData *failed = LdrGetFailureData();
    CHECK(failed && failed == LdrGetFailureData());
    CHECK(!failed->Status && !failed->DllName[0]);
    CHECK(!failed->AdditionalInfo[0]);
}

int main(void) {
    CHECK(IMPORT(RtlDosApplyFileIsolationRedirection_Ustr) && IMPORT(RtlAssert) && IMPORT(LdrGetFailureData) &&
          IMPORT(RtlReportSilentProcessExit) && IMPORT(RtlGetTokenNamedObjectPath) && IMPORT(RtlOwnerAcesPresent) && IMPORT(RtlAddAccessAllowedAceEx));
    STEP(isolation());
    STEP(stops());
    STEP(failure_data());
    STEP(silent_exits());
    STEP(token_path());
    STEP(owner_entries());
    STEP(refusals());
    return checked();
}
