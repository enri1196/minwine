// level: crt
// link: ntdll advapi32
//
// M11, D1167: the file a name stands for in the active activation context,
// RtlAssert, the loader's failure data, silent process exits, a token's object
// directory, OWNER RIGHTS entries, and the calls minwine refuses. Checked by
// the program itself (D49): Wine lacks nearly all of them. The checks marked
// "inferred" are minwine's, not Windows'.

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
#define ST_DLL_NOT_FOUND 0xC0000135u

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
    SIZE_T prefix = 9, need = 9;
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, &dll, &fixed, NULL, &used, &flags, &prefix, &need),
          ST_KEY_NOT_FOUND);
    CHECK(!used && !need);

    ULONG_PTR cookie;
    CHECK(ActivateActCtx(h, &cookie));
    // The root's own files are beside its manifest.
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, &dll, &fixed, NULL, &used, &flags, &prefix, &need), 0);
    MultiByteToWideChar(CP_ACP, 0, path, -1, wanted, MAX_PATH);
    WCHAR *file = wcsrchr(wanted, '\\') + 1;
    EQUAL(prefix, file - wanted);
    wcscpy(file, L"P04Redir.dll");
    CHECK(used == &fixed && !wcsicmp(room, wanted) && fixed.Length == 2 * wcslen(wanted));
    // A path's last component counts, a name with a dot gets no extension.
    static const struct {
        const WCHAR *name;
        BOOL found;
    } names[] = {{L"D:\\somewhere\\p04redir.dll", TRUE}, {L"p04redir.", FALSE}, {L"p04redir.dll.dll", FALSE},
                 {L"a.b\\p04redir", TRUE},             {L"p04redir\\", FALSE}, {L"", FALSE}};
    for (int i = 0; i < (int)COUNT(names); i++) {
        Unicode n = us(names[i].name);
        EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &n, &dll, &fixed, NULL, &used, NULL, NULL, NULL),
              names[i].found ? 0 : ST_KEY_NOT_FOUND);
    }
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &other, &dll, &fixed, NULL, &used, NULL, NULL, NULL),
          ST_KEY_NOT_FOUND);
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, NULL, &fixed, NULL, &used, NULL, NULL, NULL),
          ST_KEY_NOT_FOUND);
    // A built-in assembly's file is in System32 (D316).
    Unicode controls = us(L"comctl32"), little = {0, 10, room};
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &controls, &dll, &little, &dynamic, &used, NULL, NULL, &need), 0);
    CHECK(used == &dynamic && !need && dynamic.Buffer && GetFileAttributesW(dynamic.Buffer) != INVALID_FILE_ATTRIBUTES);
    CHECK(dynamic.Buffer && !wcsicmp(dynamic.Buffer, L"C:\\Windows\\System32\\comctl32.dll"));
    HeapFree(GetProcessHeap(), 0, dynamic.Buffer);
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &controls, &dll, &little, NULL, NULL, NULL, NULL, &need),
          ST_BUFFER_TOO_SMALL);
    EQUAL(need, sizeof L"C:\\Windows\\System32\\comctl32.dll");
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, NULL, &dll, &fixed, NULL, &used, NULL, NULL, NULL),
          ST_INVALID_PARAMETER);
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, &dll, NULL, NULL, &used, NULL, NULL, NULL),
          ST_INVALID_PARAMETER);
    EQUAL(RtlDosApplyFileIsolationRedirection_Ustr(0, &name, &dll, &fixed, &dynamic, NULL, NULL, NULL, NULL),
          ST_INVALID_PARAMETER);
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
    // A watched program: there is no monitor to report to.
    WCHAR key[MAX_PATH] = L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\";
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wcscat(key, wcsrchr(self, '\\') + 1);
    DWORD flag = 0x200;
    EQUAL(RegSetKeyValueW(HKEY_LOCAL_MACHINE, key, L"GlobalFlag", REG_DWORD, &flag, sizeof flag), 0);
    EQUAL(RtlReportSilentProcessExit(GetCurrentProcess(), 0), ST_NOT_SUPPORTED);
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
    // S-1-15-2-7-8.
    struct {
        BYTE revision, count, authority[6];
        DWORD parts[3];
    } container = {1, 3, {0, 0, 0, 0, 0, 15}, {2, 7, 8}};
    EQUAL(RtlGetTokenNamedObjectPath(token, &container, &got), 0);
    wsprintfW(wanted, L"\\Sessions\\%u\\AppContainerNamedObjects\\S-1-15-2-7-8", session);
    CHECK(got.Buffer && !wcscmp(got.Buffer, wanted));
    HeapFree(GetProcessHeap(), 0, got.Buffer);
    container.revision = 0;
    EQUAL(RtlGetTokenNamedObjectPath(token, &container, &got), 0xC0000078u);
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

static void refusals(void) {
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
#define REFUSES(name, type, ...)                                                                                       \
    do {                                                                                                               \
        ULONG(NTAPI * f) type = (void *)GetProcAddress(ntdll, #name);                                                  \
        CHECK(f);                                                                                                      \
        if (f)                                                                                                         \
            EQUAL(f(__VA_ARGS__), ST_NOT_SUPPORTED);                                                                   \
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
#ifdef _WIN64
    // phnt's two arguments; the i686 library says one.
    BOOL(NTAPI * shim)(void *, void *) = (void *)GetProcAddress(ntdll, "LdrInitShimEngineDynamic");
    CHECK(shim && !shim(ntdll, &at));
#else
    BOOL(NTAPI * shim)(void *) = (void *)GetProcAddress(ntdll, "LdrInitShimEngineDynamic");
    CHECK(shim && !shim(ntdll));
#endif
}

int main(void) {
    CHECK(IMPORT(RtlDosApplyFileIsolationRedirection_Ustr) && IMPORT(RtlAssert) && IMPORT(LdrGetFailureData) &&
          IMPORT(RtlReportSilentProcessExit) && IMPORT(RtlGetTokenNamedObjectPath) && IMPORT(RtlOwnerAcesPresent) && IMPORT(RtlAddAccessAllowedAceEx));
    isolation();

    void *handler = AddVectoredExceptionHandler(1, breaking);
    RtlAssert("1 == 2", "p04.c", 40, NULL);
    RtlAssert("x", "p04.c", 0, "message ");
    EQUAL(breaks, 2);
    RemoveVectoredExceptionHandler(handler);

    // The last failed load: inferred.
    CHECK(!LoadLibraryW(L"p04-there-is-no-dll-with-such-a-long-name.dll"));
    FailureData *failed = LdrGetFailureData();
    CHECK(failed && failed == LdrGetFailureData());
    EQUAL(failed->Status, ST_DLL_NOT_FOUND);
    CHECK(!wcscmp(failed->DllName, L"p04-there-is-no-dll-with-such-a"));
    CHECK(!failed->AdditionalInfo[0]);

    silent_exits();
    token_path();
    owner_entries();
    refusals();
    return checked();
}
