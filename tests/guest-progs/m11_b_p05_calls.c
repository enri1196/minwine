// level: crt
// link: advapi32 ntdll
//
// M11, D1301, self-checking (D49, oracle = no: Wine lacks most of these): the
// NT calls ntdll makes of others. Prototypes, and what a call answers where
// Learn does not have it, are phnt's; the rest is checked against what the
// documented calls say about the same thing. "observe" lines are inferred
// rules, for a native run. The program runs as a user who is not elevated.
#include "m11_b_p05.h"

#define E_RETRY ((ST)0xC000022D)
#define E_CONFLICT ((ST)0xC0000018)
#define E_DEVICE ((ST)0xC00000D4)
#define E_ADDRESS ((ST)0xC0000141)
#define E_NO_CLIENT ((ST)0xC000005C)
#define E_PARAM_3 ((ST)0xC00000F1)
#define E_PARAM_4 ((ST)0xC00000F2)
#define SELF GetCurrentProcess()

static WCHAR dir[MAX_PATH];

static HANDLE make(const WCHAR *name, WCHAR *path) {
    swprintf(path, MAX_PATH, L"%ls\\%ls", dir, name);
    return CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL,
                       CREATE_ALWAYS, 0, NULL);
}

static void *view_of(HANDLE f, DWORD protect, DWORD access) {
    HANDLE m = CreateFileMappingW(f, NULL, protect, 0, 0, NULL);
    void *p = MapViewOfFile(m, access, 0, 0, 0);
    CloseHandle(m);
    return p;
}

static void files(void) {
    FN(ST, NtFlushBuffersFileEx, HANDLE, ULONG, void *, ULONG, IO_STATUS_BLOCK *);
    FN(ST, NtQueryInformationByName, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, void *, ULONG, int);
    FN(BOOLEAN, RtlDosPathNameToNtPathName_U, const WCHAR *, UNICODE_STRING *, WCHAR **, void *);
    WCHAR path[MAX_PATH], other[MAX_PATH];
    HANDLE f = make(L"p05calls.bin", path);
    DWORD n;
    WriteFile(f, "twelve bytes", 12, &n, NULL);
    IO_STATUS_BLOCK io = {0};
    WANT(NtFlushBuffersFileEx(f, 0, NULL, 0, &io), OK);
    WANT(NtFlushBuffersFileEx(f, 1, NULL, 0, &io), OK);
    WANT(NtFlushBuffersFileEx(f, 0, &io, 0, &io), E_PARAM);
    WANT(NtFlushBuffersFileEx(f, 0, NULL, 8, &io), E_PARAM);
    WANT(NtFlushBuffersFileEx(STALE_HANDLE, 0, NULL, 0, &io), E_HANDLE_);
    WANT(NtFlushBuffersFileEx(f, 0x100, NULL, 0, &io), OK);

    UNICODE_STRING us;
    check("nt name", NtFlushBuffersFileEx && RtlDosPathNameToNtPathName_U(path, &us, NULL, NULL));
    OBJECT_ATTRIBUTES oa;
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, NULL, NULL);
    ULONG64 stat[13];
    BY_HANDLE_FILE_INFORMATION by;
    GetFileInformationByHandle(f, &by);
    memset(&io, 0xEE, sizeof io), memset(stat, 0xEE, sizeof stat);
    WANT(NtQueryInformationByName(&oa, &io, stat, sizeof stat, 68), OK);
    check("the status block", io.Status == 0 && io.Information == 72);
    check("file id", stat[0] == ((ULONG64)by.nFileIndexHigh << 32 | by.nFileIndexLow));
    check("size", stat[6] == 12);
    check("attributes", (ULONG)stat[7] == by.dwFileAttributes);
    check("links", (ULONG)stat[8] == 1);
    check("nothing past the end", stat[9] == 0xEEEEEEEEEEEEEEEEULL);
    WANT(NtQueryInformationByName(&oa, &io, stat, 96, 70), OK);
    WANT(NtQueryInformationByName(&oa, &io, stat, 104, 77), OK);
    check("volume", (ULONG)stat[10] == by.dwVolumeSerialNumber);
    WANT(NtQueryInformationByName(&oa, &io, stat, 71, 68), E_INFO_LENGTH);
    WANT(NtQueryInformationByName(&oa, &io, stat, sizeof stat, 4), E_PARAM);
    WANT(NtQueryInformationByName(&oa, &io, NULL, 72, 68), E_AV);
    CloseHandle(f);
    DeleteFileW(path);
    WANT(NtQueryInformationByName(&oa, &io, stat, sizeof stat, 68), E_NAME_NOT_FOUND);

    // An image as an image and as data; two files as data.
    FN(ST, NtAreMappedFilesTheSame, void *, void *);
    GetModuleFileNameW(NULL, path, MAX_PATH);
    f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    void *a = view_of(f, PAGE_READONLY, FILE_MAP_READ), *b = view_of(f, PAGE_READONLY, FILE_MAP_READ);
    CloseHandle(f);
    f = make(L"p05other.bin", other);
    WriteFile(f, "other", 5, &n, NULL);
    void *c = view_of(f, PAGE_READONLY, FILE_MAP_READ);
    void *private = VirtualAlloc(NULL, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    void *me = GetModuleHandleW(NULL);
    check("mapped", a && b && c && private);
    WANT(NtAreMappedFilesTheSame(me, a), OK);
    WANT(NtAreMappedFilesTheSame(me, c), E_DEVICE);
    WANT(NtAreMappedFilesTheSame(me, GetModuleHandleW(L"ntdll.dll")), E_DEVICE);
    WANT(NtAreMappedFilesTheSame(a, b), E_DEVICE);
    WANT(NtAreMappedFilesTheSame(me, private), E_CONFLICT);
    WANT(NtAreMappedFilesTheSame(me, NULL), E_ADDRESS);
    UnmapViewOfFile(a), UnmapViewOfFile(b), UnmapViewOfFile(c), CloseHandle(f), DeleteFileW(other);
    VirtualFree(private, 0, MEM_RELEASE);
}

static void memory(void) {
    typedef ST(NTAPI * read_t)(HANDLE, const void *, void *, SIZE_T, SIZE_T *, ULONG);
    typedef ST(NTAPI * map_t)(HANDLE, HANDLE, void **, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG, void *, ULONG);
    read_t read = (read_t)(void *)proc_of("NtReadVirtualMemoryEx");
    map_t map = (map_t)(void *)proc_of("NtMapViewOfSectionEx");
    FN(ST, NtUnmapViewOfSectionEx, HANDLE, void *, ULONG);
    char from[] = "to be read", to[16] = "";
    SIZE_T done = 0;
    WANT(read(SELF, from, to, sizeof from, &done, 0), OK);
    check("read", done == sizeof from && !strcmp(from, to));
    WANT(read(SELF, from, to, sizeof from, &done, 8), E_PARAM);
    memset(to, 0, sizeof to);
    WANT(read(SELF, from, to, sizeof from, &done, 1), OK);
    check("read with flag 1", done == sizeof from && !strcmp(from, to));

    HANDLE section = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x20000, NULL);
    void *p = NULL, *q = NULL;
    SIZE_T size = 0;
    WANT(map(section, SELF, &p, NULL, &size, 0, PAGE_READWRITE, NULL, 0), OK);
    check("the whole section", p && size == 0x20000);
    LARGE_INTEGER offset = {.QuadPart = 0x10000};
    size = 0x1000;
    // A preferred NUMA node.
    ULONG64 node[2] = {2, 0};
    WANT(map(section, SELF, &q, &offset, &size, 0, PAGE_READONLY, node, 1), OK);
    ((char *)p)[0x10000] = 7;
    check("one memory", *(char *)q == 7 && size == 0x1000);
    ULONG64 bad[2] = {200, 0};
    void *r = NULL;
    WANT(map(section, SELF, &r, NULL, &size, 0, PAGE_READWRITE, bad, 1), E_PARAM);
    WANT(map(section, SELF, &r, NULL, &size, 0, PAGE_READWRITE, NULL, 1), E_PARAM);
    WANT(map(STALE_HANDLE, SELF, &r, NULL, &size, 0, PAGE_READWRITE, NULL, 0), E_HANDLE_);
    WANT(NtUnmapViewOfSectionEx(SELF, q, 4), E_PARAM_3);
    WANT(NtUnmapViewOfSectionEx(SELF, q, 0), OK);
    WANT(NtUnmapViewOfSectionEx(SELF, p, 1), OK);
    MEMORY_BASIC_INFORMATION m;
    VirtualQuery(p, &m, sizeof m);
    check("unmapped", m.State == MEM_FREE);
    CloseHandle(section);
}

static void machine(void) {
    FN(ST, NtFlushWriteBuffer, void);
    FN(ULONG, NtGetCurrentProcessorNumber, void);
    FN(ST, NtGetCurrentProcessorNumberEx, PROCESSOR_NUMBER *);
    FN(ST, NtQueryDefaultLocale, BOOLEAN, LCID *);
    FN(ST, NtSetDefaultLocale, BOOLEAN, LCID);
    FN(ST, NtAllocateUuids, ULONG64 *, ULONG *, ULONG *, BYTE *);
    FN(ST, NtSetUuidSeed, BYTE *);
    FN(ST, NtQueryAuxiliaryCounterFrequency, ULONG64 *);
    typedef ST(NTAPI * convert_t)(BOOLEAN, ULONG64 *, ULONG64 *, ULONG64 *);
    convert_t convert = (convert_t)(void *)proc_of("NtConvertBetweenAuxiliaryCounterAndPerformanceCounter");
    FN(ST, NtSetSystemInformation, int, void *, ULONG);
    WANT(NtFlushWriteBuffer(), OK);
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    check("a processor", NtGetCurrentProcessorNumber() < si.dwNumberOfProcessors);
    PROCESSOR_NUMBER pn = {99, 99, 99};
    WANT(NtGetCurrentProcessorNumberEx(&pn), OK);
    check("in a group", pn.Group == 0 && pn.Number < si.dwNumberOfProcessors && pn.Reserved == 0);
    WANT(NtGetCurrentProcessorNumberEx(NULL), E_AV);
    LCID user = 0, system = 0;
    WANT(NtQueryDefaultLocale(TRUE, &user), OK);
    WANT(NtQueryDefaultLocale(FALSE, &system), OK);
    check("the locales", user == GetUserDefaultLCID() && system == GetSystemDefaultLCID());
    WANT(NtQueryDefaultLocale(TRUE, NULL), E_AV);
    WANT(NtSetDefaultLocale(TRUE, user), OK);

    ULONG64 time[2], now;
    ULONG range[2] = {0}, sequence[2] = {0};
    BYTE seed[2][6] = {{0}};
    WANT(NtAllocateUuids(&time[0], &range[0], &sequence[0], seed[0]), OK);
    ST s;
    int tries = 0;
    while ((s = NtAllocateUuids(&time[1], &range[1], &sequence[1], seed[1])) == E_RETRY && ++tries < 1000) Sleep(1);
    WANT(s, OK);
    check("some of each", range[0] && range[1]);
    check("one node", !memcmp(seed[0], seed[1], 6) && sequence[0] == sequence[1]);
    check("ranges apart", time[1] >= time[0] + range[0]);
    GetSystemTimeAsFileTime((FILETIME *)&now);
    now += 0x01B21DD213814000ULL;
    // Not so on Windows (run 52106714478), whose time there is not known.
    observe("a UUID's time", time[1] + range[1] <= now + 10000000 && time[1] + 600000000ULL > now);
    WANT(NtAllocateUuids(NULL, &range[0], &sequence[0], seed[0]), E_AV);
    observe("set the seed", (ULONG)NtSetUuidSeed(seed[0]));

    ULONG64 hz = 0, error = 0;
    WANT(NtQueryAuxiliaryCounterFrequency(&hz), E_NOT_SUPPORTED);
    WANT(convert(TRUE, &now, &hz, &error), E_NOT_SUPPORTED);
    // SystemTimeAdjustmentInformation needs a privilege, class 3 can only be
    // asked.
    ULONG64 info[8] = {0};
    WANT(NtSetSystemInformation(28, info, 8), E_NOT_HELD);
    WANT(NtSetSystemInformation(21, info, sizeof info), E_DENIED);
    WANT(NtSetSystemInformation(3, info, sizeof info), E_INFO_CLASS);
}

static void keys(void) {
    typedef ST(NTAPI * open_t)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, HANDLE);
    typedef ST(NTAPI * open_ex_t)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG, HANDLE);
    open_t open = (open_t)(void *)proc_of("NtOpenKeyTransacted");
    open_ex_t open_ex = (open_ex_t)(void *)proc_of("NtOpenKeyTransactedEx");
    FN(ST, NtLoadKey2, OBJECT_ATTRIBUTES *, OBJECT_ATTRIBUTES *, ULONG);
    FN(ST, NtLoadKey3, OBJECT_ATTRIBUTES *, OBJECT_ATTRIBUTES *, ULONG, void *, ULONG, ACCESS_MASK, HANDLE *, void *);
    FN(ST, NtUnloadKey2, OBJECT_ATTRIBUTES *, ULONG);
    FN(ST, NtLockRegistryKey, HANDLE);
    FN(BOOLEAN, RtlDosPathNameToNtPathName_U, const WCHAR *, UNICODE_STRING *, WCHAR **, void *);
    UNICODE_STRING us, file;
    OBJECT_ATTRIBUTES oa, foa;
    HANDLE k = NULL;
    RtlInitUnicodeString(&us, L"\\Registry\\Machine\\Software");
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, NULL, NULL);
    WANT(open(&k, KEY_READ, &oa, NULL), E_HANDLE_);
    WANT(open(&k, KEY_READ, &oa, STALE_HANDLE), E_HANDLE_);
    WANT(open_ex(&k, KEY_READ, &oa, 0, STALE_HANDLE), E_HANDLE_);

    // A hive made by RegLoadAppKeyW, loaded again.
    WCHAR path[MAX_PATH];
    swprintf(path, MAX_PATH, L"%ls\\p05calls.hiv", dir);
    HKEY app = NULL;
    DWORD v = 41, size = sizeof v;
    check("a hive", RegLoadAppKeyW(path, &app, KEY_ALL_ACCESS, 0, 0) == 0);
    RegSetValueExW(app, L"v", 0, REG_DWORD, (BYTE *)&v, sizeof v);
    RegCloseKey(app);
    RtlDosPathNameToNtPathName_U(path, &file, NULL, NULL);
    InitializeObjectAttributes(&foa, &file, OBJ_CASE_INSENSITIVE, NULL, NULL);
    RtlInitUnicodeString(&us, L"\\Registry\\A\\{8E3F64D2-90C1-4D5B-9A55-0A1B2C3D4E5F}");
    WANT(NtLoadKey3(&oa, &foa, 0x10, NULL, 0, KEY_READ, &k, NULL), OK);
    v = 0;
    check("its value", RegQueryValueExW(k, L"v", NULL, NULL, (BYTE *)&v, &size) == 0 && v == 41);
    NtClose(k);
    ULONG64 two[4] = {1, 0, 1, 0}, unknown[2] = {77, 0};
    WANT(NtLoadKey3(&oa, &foa, 0x10, two, 2, KEY_READ, &k, NULL), E_PARAM_4);
    WANT(NtLoadKey3(&oa, &foa, 0x10, unknown, 1, KEY_READ, &k, NULL), E_PARAM_4);
    // Under the machine's key: Windows asks for SeRestorePrivilege, minwine
    // does not (D308), so each call must answer what the older one does.
    FN(ST, NtLoadKey, OBJECT_ATTRIBUTES *, OBJECT_ATTRIBUTES *);
    FN(ST, NtUnloadKey, OBJECT_ATTRIBUTES *);
    RtlInitUnicodeString(&us, L"\\Registry\\Machine\\P05Calls");
    const ST plain = NtLoadKey(&oa, &foa);
    observe("load a hive", (ULONG)plain);
    WANT(NtUnloadKey(&oa), plain);
    WANT(NtLoadKey2(&oa, &foa, 0), plain);
    // The privilege is asked for before the flags are looked at.
    WANT(NtUnloadKey2(&oa, 2), plain ? plain : E_PARAM);
    WANT(NtUnloadKey2(&oa, 0), plain);
    WANT(NtLoadKey2(&oa, &foa, 0), plain);
    WANT(NtUnloadKey2(&oa, 1), plain);
    observe("lock a key", (ULONG)NtLockRegistryKey(k));
    DeleteFileW(path);
}

/// The calls a user has no privilege for, and those Windows has emptied.
static void refused(void) {
    typedef ST(NTAPI * f3)(void *, void *, BOOLEAN);
    typedef ST(NTAPI * f5)(void *, void *, HANDLE, void *, BOOLEAN);
    typedef ST(NTAPI * f6)(void *, void *, HANDLE, ACCESS_MASK, void *, BOOLEAN);
    typedef ST(NTAPI * f11)(void *, void *, void *, void *, void *, ACCESS_MASK, void *, BOOLEAN, void *, void *,
                            void *);
    typedef ST(NTAPI * f12)(void *, void *, void *, void *, void *, HANDLE, ACCESS_MASK, ACCESS_MASK, void *, BOOLEAN,
                            BOOLEAN, void *);
    typedef ST(NTAPI * f16)(void *, void *, void *, void *, void *, void *, ACCESS_MASK, int, ULONG, void *, ULONG,
                            void *, BOOLEAN, void *, void *, void *);
    typedef ST(NTAPI * f17)(void *, void *, HANDLE, void *, void *, void *, void *, ACCESS_MASK, int, ULONG, void *,
                            ULONG, void *, BOOLEAN, void *, void *, void *);
    typedef ST(NTAPI * t13)(HANDLE *, ACCESS_MASK, void *, int, void *, void *, void *, void *, void *, void *, void *,
                            void *, void *);
    typedef ST(NTAPI * t14)(HANDLE, ULONG, void *, void *, void *, ULONG, void *, ULONG, void *, void *, void *, void *,
                            void *, HANDLE *);
    typedef ST(NTAPI * t17)(HANDLE *, ACCESS_MASK, void *, int, void *, void *, void *, void *, void *, void *, void *,
                            void *, void *, void *, void *, void *, void *);
#define P(type, name) ((type)(void *)proc_of(#name))
    UNICODE_STRING us;
    RtlInitUnicodeString(&us, L"P05");
    GENERIC_MAPPING map = {1, 2, 4, 7};
    BYTE sd[SECURITY_DESCRIPTOR_MIN_LENGTH], id = 0;
    InitializeSecurityDescriptor(sd, SECURITY_DESCRIPTOR_REVISION);
    DWORD granted = 0;
    ST status = 0;
    BOOLEAN on_close = 0;
    HANDLE token = NULL, h = NULL;
    OpenProcessToken(SELF, TOKEN_ALL_ACCESS, &token);
    OBJECT_TYPE_LIST type = {0, 0, &(GUID){1, 2, 3, {4}}};
    PRIVILEGE_SET ps = {0};
    // Of the client this thread impersonates: there is none.
    WANT(P(f11, NtAccessCheckAndAuditAlarm)(&us, &id, &us, &us, sd, 1, &map, 0, &granted, &status, &on_close),
         E_NO_CLIENT);
    WANT(P(f16, NtAccessCheckByTypeAndAuditAlarm)(&us, &id, &us, &us, sd, NULL, 1, 0, 0, &type, 1, &map, 0, &granted,
                                                  &status, &on_close),
         E_NO_CLIENT);
    WANT(P(f16, NtAccessCheckByTypeResultListAndAuditAlarm)(&us, &id, &us, &us, sd, NULL, 1, 0, 0, &type, 1, &map, 0,
                                                            &granted, &status, &on_close),
         E_NO_CLIENT);
    WANT(P(f17, NtAccessCheckByTypeResultListAndAuditAlarmByHandle)(&us, &id, token, &us, &us, sd, NULL, 1, 0, 0, &type,
                                                                    1, &map, 0, &granted, &status, &on_close),
         E_NOT_HELD);
    WANT(P(f12, NtOpenObjectAuditAlarm)(&us, &id, &us, &us, sd, token, 1, 1, &ps, 0, 1, &on_close), E_NOT_HELD);
    WANT(P(f6, NtPrivilegeObjectAuditAlarm)(&us, &id, token, 1, &ps, 1), E_NOT_HELD);
    WANT(P(f5, NtPrivilegedServiceAuditAlarm)(&us, &us, token, &ps, 1), E_NOT_HELD);
    WANT(P(f3, NtCloseObjectAuditAlarm)(&us, &id, 0), OK);
    WANT(P(f3, NtDeleteObjectAuditAlarm)(&us, &id, 0), OK);
    WANT(P(f3, NtCloseObjectAuditAlarm)(&us, &id, 1), E_NOT_HELD);
    WANT(P(f3, NtDeleteObjectAuditAlarm)(&us, &id, 1), E_NOT_HELD);

    // A token made of this one's own parts.
    static ULONG64 user[64], groups[1024], privileges[256], primary[64], dacl[512], source[4];
    LUID luid = {999, 0};
    LARGE_INTEGER never = {.QuadPart = MAXLONGLONG};
    DWORD n;
    GetTokenInformation(token, TokenUser, user, sizeof user, &n);
    GetTokenInformation(token, TokenGroups, groups, sizeof groups, &n);
    GetTokenInformation(token, TokenPrivileges, privileges, sizeof privileges, &n);
    GetTokenInformation(token, TokenPrimaryGroup, primary, sizeof primary, &n);
    GetTokenInformation(token, TokenDefaultDacl, dacl, sizeof dacl, &n);
    memcpy(source, "P05test", 8);
    WANT(P(t13, NtCreateToken)(&h, TOKEN_ALL_ACCESS, NULL, 1, &luid, &never, user, groups, privileges, NULL, primary,
                               dacl, source),
         E_NOT_HELD);
    WANT(P(t17, NtCreateTokenEx)(&h, TOKEN_ALL_ACCESS, NULL, 1, &luid, &never, user, groups, privileges, NULL, NULL,
                                 NULL, NULL, NULL, primary, dacl, source),
         E_NOT_HELD);
    WANT(P(t14, NtFilterTokenEx)(token, 1, NULL, NULL, NULL, 0, NULL, 0, NULL, NULL, NULL, NULL, NULL, &h),
         E_NOT_IMPLEMENTED);
    WANT(((ST(NTAPI *)(ULONG, void *, ULONG))(void *)proc_of("NtCreateJobSet"))(0, NULL, 0), E_NOT_SUPPORTED);
    typedef ST(NTAPI * register_t_)(HANDLE, GUID *, ULONG, void *, ULONG);
    register_t_ reg = P(register_t_, NtRegisterProtocolAddressInformation);
    GUID protocol = {1, 2, 3, {4}};
    WANT(reg(STALE_HANDLE, &protocol, 4, &id, 0), E_HANDLE_);
    WANT(reg(token, &protocol, 4, &id, 0), E_TYPE);

    FN(ST, NtQuerySecurityAttributesToken, HANDLE, UNICODE_STRING *, ULONG, void *, ULONG, ULONG *);
    struct {
        USHORT version, reserved;
        ULONG count;
        void *first;
    } none = {9, 9, 9, &none};
    ULONG need = 0;
#ifdef _WIN64
    WANT(NtQuerySecurityAttributesToken(token, NULL, 0, &none, 0, &need), E_PARAM);
    check("no size", need == 0);
#else
    WANT(NtQuerySecurityAttributesToken(token, NULL, 0, &none, 0, &need), E_SMALL);
#endif
    ST s = NtQuerySecurityAttributesToken(token, NULL, 0, &none, sizeof none, &need);
    // Windows' own tokens may have some (TSA://ProcUnique).
    check("the attributes", s == OK ? none.version == 1 && none.reserved == 0 : s == E_SMALL);
    observe("how many", none.count);
    observe("one by name", (ULONG)NtQuerySecurityAttributesToken(token, &us, 1, &none, sizeof none, &need));
    WANT(NtQuerySecurityAttributesToken(STALE_HANDLE, NULL, 0, &none, sizeof none, &need), E_HANDLE_);
    CloseHandle(token);
}

/// kernel32's AddResourceAttributeAce.
static void attribute_ace(void) {
    typedef BOOL(WINAPI * add_t)(ACL *, DWORD, DWORD, DWORD, SID *, CLAIM_SECURITY_ATTRIBUTES_INFORMATION *, DWORD *);
    add_t add = (add_t)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "AddResourceAttributeAce");
    check("exported", add != NULL);
    if (!add) return;
    LONG64 value = 7;
    WCHAR name[] = L"Secrecy";
    CLAIM_SECURITY_ATTRIBUTE_V1 one = {
        .Name = name, .ValueType = CLAIM_SECURITY_ATTRIBUTE_TYPE_INT64, .ValueCount = 1, .Values.pInt64 = &value};
    CLAIM_SECURITY_ATTRIBUTES_INFORMATION info = {
        .Version = CLAIM_SECURITY_ATTRIBUTES_INFORMATION_VERSION_V1, .AttributeCount = 1, .Attribute.pAttributeV1 = &one};
    AnySid world = sid_of(1, 1, 0, 0, 0), users = sid_of(5, 2, 32, 545, 0);
    static DWORD buffer[64];
    ACL *acl = (ACL *)buffer;
    DWORD need = 0;
    InitializeAcl(acl, sizeof(ACL) + 8, ACL_REVISION_DS);
    SetLastError(0);
    check("too small", !add(acl, ACL_REVISION_DS, 0, 0, (SID *)&world, &info, &need) &&
                           GetLastError() == ERROR_ALLOTTED_SPACE_EXCEEDED && need > sizeof(ACL) + 8);
    InitializeAcl(acl, need, ACL_REVISION_DS);
    check("it fits", add(acl, ACL_REVISION_DS, 0, 0, (SID *)&world, &info, &need));
    ACE_HEADER *ace = NULL;
    check("its type", get_ace(acl, 0, (void **)&ace) && ace->AceType == SYSTEM_RESOURCE_ATTRIBUTE_ACE_TYPE);
    SetLastError(0);
    check("another SID", !add(acl, ACL_REVISION_DS, 0, 0, (SID *)&users, &info, &need) &&
                             GetLastError() == ERROR_INVALID_PARAMETER);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    static const char *const names[] = {
        "FlushBuffersFileEx",
        "FlushWriteBuffer",
        "GetCurrentProcessorNumber",
        "GetCurrentProcessorNumberEx",
        "QueryInformationByName",
        "QueryDefaultLocale",
        "SetDefaultLocale",
        "AllocateUuids",
        "SetUuidSeed",
        "QueryAuxiliaryCounterFrequency",
        "ConvertBetweenAuxiliaryCounterAndPerformanceCounter",
        "SetSystemInformation",
        "CreateJobSet",
        "RegisterProtocolAddressInformation",
        "AreMappedFilesTheSame",
        "ReadVirtualMemoryEx",
        "MapViewOfSectionEx",
        "UnmapViewOfSectionEx",
        "OpenKeyTransacted",
        "OpenKeyTransactedEx",
        "LoadKey2",
        "LoadKey3",
        "UnloadKey2",
        "LockRegistryKey",
        "AccessCheckAndAuditAlarm",
        "AccessCheckByTypeAndAuditAlarm",
        "AccessCheckByTypeResultListAndAuditAlarm",
        "AccessCheckByTypeResultListAndAuditAlarmByHandle",
        "OpenObjectAuditAlarm",
        "CloseObjectAuditAlarm",
        "DeleteObjectAuditAlarm",
        "PrivilegeObjectAuditAlarm",
        "PrivilegedServiceAuditAlarm",
        "CreateToken",
        "CreateTokenEx",
        "FilterTokenEx",
        "QuerySecurityAttributesToken",    };
    twins(names, sizeof names / sizeof *names);
    GetTempPathW(MAX_PATH, dir);
    dir[wcslen(dir) - 1] = 0;
    files();
    memory();
    machine();
    keys();
    refused();
    attribute_ace();
    printf("failures: %d\n", fails);
    return fails != 0;
}
