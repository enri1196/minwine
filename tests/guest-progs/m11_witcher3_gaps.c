// level: crt
//
// M11 (D880): the functions The Witcher 3's own DLLs import that minwine
// lacked, the ones D880 implements. Each DLL is loaded at run time and each
// function found by name, so a missing export is a FAIL line, not a load
// failure.
//
//   sd.*      kernelbase's absolute descriptor and ACL functions, through
//             advapi32's forwarders, and MapGenericMask, BuildTrusteeWithSidW
//   ev.*      RegisterEventSourceW, ReportEventW, DeregisterEventSource
//   svc.*     the service manager's client over an empty database
//   nls.*     LCMapStringA, GetStringTypeA, GetDateFormatA, GetTimeFormatA,
//             EnumSystemLocalesA
//   ip.*      GetAdaptersAddresses's argument checks
//   csp.*     cryptsp.dll's CryptoAPI forwarders: MD5 of "abc"
//   clog.*    msvcp140's std::clog is a constructed ostream
//
// "check" lines are Learn's rules or D880's choices, svc.no-such-database what
// native run 52106714478 shows (D1417); "observe" lines print what D880 marks
// inferred (Windows not observed) without failing.
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static FARPROC need(HMODULE m, const char *name) {
    FARPROC f = m ? GetProcAddress(m, name) : NULL;
    if (!f) {
        printf("FAIL missing %s\n", name);
        failures++;
    }
    return f;
}

typedef BOOL(WINAPI *InitSd)(void *, DWORD);
typedef BOOL(WINAPI *SetDacl)(void *, BOOL, void *, BOOL);
typedef BOOL(WINAPI *SetSid)(void *, void *, BOOL);
typedef BOOL(WINAPI *InitAcl)(void *, DWORD, DWORD);
typedef BOOL(WINAPI *AddAceFn)(void *, DWORD, DWORD, void *);
typedef void(WINAPI *MapMask)(DWORD *, GENERIC_MAPPING *);
typedef void(WINAPI *TrusteeSid)(void *, void *);

typedef struct {
    void *multiple;
    DWORD op, form, type, pad;
    void *name;
} Trustee;

static void security(HMODULE adv) {
    InitSd init_sd = (InitSd)(void *)need(adv, "InitializeSecurityDescriptor");
    SetDacl set_dacl = (SetDacl)(void *)need(adv, "SetSecurityDescriptorDacl");
    SetSid set_owner = (SetSid)(void *)need(adv, "SetSecurityDescriptorOwner");
    SetSid set_group = (SetSid)(void *)need(adv, "SetSecurityDescriptorGroup");
    InitAcl init_acl = (InitAcl)(void *)need(adv, "InitializeAcl");
    AddAceFn add_ace = (AddAceFn)(void *)need(adv, "AddAccessAllowedAce");
    MapMask map_mask = (MapMask)(void *)need(adv, "MapGenericMask");
    TrusteeSid trustee_sid = (TrusteeSid)(void *)need(adv, "BuildTrusteeWithSidW");
    if (!init_sd || !set_dacl || !set_owner || !set_group || !init_acl || !add_ace || !map_mask || !trustee_sid)
        return;
    SECURITY_DESCRIPTOR sd;
    memset(&sd, 0xAA, sizeof sd);
    SetLastError(0);
    check(!init_sd(&sd, 2) && GetLastError() == ERROR_UNKNOWN_REVISION, "sd.init-revision-2");
    check(init_sd(&sd, 1) && sd.Revision == 1 && sd.Control == 0 && !sd.Owner && !sd.Dacl, "sd.init-empty");

    BYTE acl_buf[64];
    PACL acl = (PACL)acl_buf;
    SetLastError(0);
    check(!init_acl(acl, 7, ACL_REVISION) && GetLastError() == ERROR_INSUFFICIENT_BUFFER, "sd.acl-too-small");
    SetLastError(0);
    check(!init_acl(acl, 64, 1) && GetLastError() == ERROR_INVALID_PARAMETER, "sd.acl-revision-1");
    check(init_acl(acl, 64, ACL_REVISION) && acl->AclSize == 64 && acl->AceCount == 0, "sd.acl-init");

    SID_IDENTIFIER_AUTHORITY world = SECURITY_WORLD_SID_AUTHORITY;
    PSID everyone = NULL;
    check(AllocateAndInitializeSid(&world, 1, 0, 0, 0, 0, 0, 0, 0, 0, &everyone), "sd.world-sid");
    check(add_ace(acl, ACL_REVISION, GENERIC_ALL, everyone) && acl->AceCount == 1, "sd.ace-added");
    ACCESS_ALLOWED_ACE *ace = (ACCESS_ALLOWED_ACE *)(acl_buf + sizeof(ACL));
    check(ace->Header.AceType == ACCESS_ALLOWED_ACE_TYPE && ace->Header.AceSize == 20 && ace->Mask == GENERIC_ALL &&
              EqualSid((PSID)&ace->SidStart, everyone),
          "sd.ace-layout");
    BYTE small_buf[28];
    PACL small = (PACL)small_buf;
    init_acl(small, sizeof small_buf, ACL_REVISION);
    check(add_ace(small, ACL_REVISION, 1, everyone), "sd.ace-fits-exactly");
    SetLastError(0);
    check(!add_ace(small, ACL_REVISION, 1, everyone) && GetLastError() == ERROR_ALLOTTED_SPACE_EXCEEDED, "sd.ace-full");
    BYTE bad_sid[12] = {2, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0};
    SetLastError(0);
    BOOL bad = add_ace(acl, ACL_REVISION, 1, bad_sid);
    printf("observe sd.ace-bad-sid %d error %lu\n", bad, GetLastError());
    SetLastError(0);
    bad = add_ace(acl, 5, 1, everyone);
    printf("observe sd.ace-revision-5 %d error %lu\n", bad, GetLastError());

    check(set_dacl(&sd, TRUE, acl, FALSE) && sd.Dacl == acl && (sd.Control & SE_DACL_PRESENT) &&
              !(sd.Control & SE_DACL_DEFAULTED),
          "sd.dacl-set");
    check(set_dacl(&sd, FALSE, NULL, TRUE) && !(sd.Control & SE_DACL_PRESENT), "sd.dacl-cleared");
    check(set_owner(&sd, everyone, TRUE) && sd.Owner == everyone && (sd.Control & SE_OWNER_DEFAULTED), "sd.owner");
    check(set_group(&sd, everyone, FALSE) && sd.Group == everyone && !(sd.Control & SE_GROUP_DEFAULTED), "sd.group");
    sd.Control |= SE_SELF_RELATIVE;
    SetLastError(0);
    bad = set_owner(&sd, everyone, FALSE);
    printf("observe sd.self-relative %d error %lu\n", bad, GetLastError());

    GENERIC_MAPPING file = {FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_GENERIC_EXECUTE, FILE_ALL_ACCESS};
    DWORD mask = GENERIC_READ | SYNCHRONIZE;
    map_mask(&mask, &file);
    check(mask == (FILE_GENERIC_READ | SYNCHRONIZE), "sd.map-generic");

    Trustee t;
    memset(&t, 0xAA, sizeof t);
    trustee_sid(&t, everyone);
    check(t.multiple == NULL && t.op == 0 && t.form == 0 && t.type == 0 && t.name == everyone, "sd.trustee-sid");
    FreeSid(everyone);
}

typedef HANDLE(WINAPI *RegSource)(LPCWSTR, LPCWSTR);
typedef BOOL(WINAPI *Report)(HANDLE, WORD, WORD, DWORD, PSID, WORD, DWORD, LPCWSTR *, void *);
typedef BOOL(WINAPI *Deregister)(HANDLE);

static void eventlog(HMODULE adv) {
    RegSource reg = (RegSource)(void *)need(adv, "RegisterEventSourceW");
    Report report = (Report)(void *)need(adv, "ReportEventW");
    Deregister dereg = (Deregister)(void *)need(adv, "DeregisterEventSource");
    if (!reg || !report || !dereg)
        return;
    HANDLE h = reg(NULL, L"minwine-m11-witcher3-gaps");
    check(h != NULL, "ev.register");
    LPCWSTR strings[2] = {L"first string", L"second string"};
    check(report(h, EVENTLOG_INFORMATION_TYPE, 0, 1000, NULL, 2, 0, strings, NULL), "ev.report");
    check(report(h, EVENTLOG_WARNING_TYPE, 0, 1001, NULL, 0, 0, NULL, NULL), "ev.report-no-strings");
    check(dereg(h), "ev.deregister");
}

typedef SC_HANDLE(WINAPI *OpenScmW)(LPCWSTR, LPCWSTR, DWORD);
typedef SC_HANDLE(WINAPI *OpenScmA)(LPCSTR, LPCSTR, DWORD);
typedef SC_HANDLE(WINAPI *OpenSvcW)(SC_HANDLE, LPCWSTR, DWORD);
typedef SC_HANDLE(WINAPI *OpenSvcA)(SC_HANDLE, LPCSTR, DWORD);
typedef BOOL(WINAPI *CloseSvc)(SC_HANDLE);
typedef BOOL(WINAPI *Dispatcher)(const SERVICE_TABLE_ENTRYW *);
typedef BOOL(WINAPI *QueryStatus)(SC_HANDLE, SERVICE_STATUS *);

static void WINAPI service_main(DWORD argc, LPWSTR *argv) {
    (void)argc;
    (void)argv;
}

static void services(HMODULE adv) {
    OpenScmW scm_w = (OpenScmW)(void *)need(adv, "OpenSCManagerW");
    OpenScmA scm_a = (OpenScmA)(void *)need(adv, "OpenSCManagerA");
    OpenSvcW svc_w = (OpenSvcW)(void *)need(adv, "OpenServiceW");
    OpenSvcA svc_a = (OpenSvcA)(void *)need(adv, "OpenServiceA");
    CloseSvc close = (CloseSvc)(void *)need(adv, "CloseServiceHandle");
    Dispatcher dispatch = (Dispatcher)(void *)need(adv, "StartServiceCtrlDispatcherW");
    QueryStatus query = (QueryStatus)(void *)need(adv, "QueryServiceStatus");
    if (!scm_w || !scm_a || !svc_w || !svc_a || !close || !dispatch || !query)
        return;
    SC_HANDLE m = scm_w(NULL, NULL, SC_MANAGER_CONNECT);
    check(m != NULL, "svc.open-manager");
    SetLastError(0);
    check(!svc_w(m, L"minwine-no-such-service", SERVICE_QUERY_STATUS) &&
              GetLastError() == ERROR_SERVICE_DOES_NOT_EXIST,
          "svc.no-such-service-w");
    SetLastError(0);
    check(!svc_a(m, "minwine-no-such-service", SERVICE_QUERY_STATUS) &&
              GetLastError() == ERROR_SERVICE_DOES_NOT_EXIST,
          "svc.no-such-service-a");
    check(close(m), "svc.close-manager");
    SC_HANDLE ma = scm_a(NULL, "ServicesActive", SC_MANAGER_CONNECT);
    check(ma != NULL && close(ma), "svc.open-manager-a");
    SetLastError(0);
    check(!scm_w(NULL, L"minwine-no-such-database", SC_MANAGER_CONNECT) &&
              GetLastError() == ERROR_INVALID_NAME,
          "svc.no-such-database");
    SERVICE_TABLE_ENTRYW table[2] = {{L"", service_main}, {NULL, NULL}};
    SetLastError(0);
    check(!dispatch(table) && GetLastError() == ERROR_FAILED_SERVICE_CONTROLLER_CONNECT, "svc.not-a-service");
    SERVICE_STATUS st;
    SetLastError(0);
    check(!query(NULL, &st) && GetLastError() == ERROR_INVALID_HANDLE, "svc.query-null-handle");
}

static int saw_409;

static BOOL CALLBACK locale_cb(LPSTR name) {
    if (strcmp(name, "00000409") == 0)
        saw_409 = 1;
    return TRUE;
}

static void nls(void) {
    char buf[32];
    check(LCMapStringA(0x409, LCMAP_UPPERCASE, "abc", -1, NULL, 0) == 4, "nls.lcmap-size");
    check(LCMapStringA(0x409, LCMAP_UPPERCASE, "abc", -1, buf, sizeof buf) == 4 && strcmp(buf, "ABC") == 0,
          "nls.lcmap-upper");
    check(LCMapStringA(0x409, LCMAP_LOWERCASE, "XyZ", 3, buf, sizeof buf) == 3 && memcmp(buf, "xyz", 3) == 0,
          "nls.lcmap-lower-counted");
    SetLastError(0);
    check(LCMapStringA(0x409, LCMAP_UPPERCASE, "abc", -1, buf, 2) == 0 && GetLastError() == ERROR_INSUFFICIENT_BUFFER,
          "nls.lcmap-too-small");
    WORD types[3] = {0};
    check(GetStringTypeA(0x409, CT_CTYPE1, "a1 ", 3, types) && (types[0] & C1_LOWER) && (types[1] & C1_DIGIT) &&
              (types[2] & C1_SPACE),
          "nls.string-type");
    SYSTEMTIME st;
    memset(&st, 0, sizeof st);
    st.wYear = 2024;
    st.wMonth = 3;
    st.wDay = 14;
    st.wDayOfWeek = 4;
    st.wHour = 13;
    st.wMinute = 5;
    st.wSecond = 9;
    check(GetDateFormatA(0x409, 0, &st, "yyyy-MM-dd", buf, sizeof buf) == 11 && strcmp(buf, "2024-03-14") == 0,
          "nls.date");
    check(GetDateFormatA(0x409, 0, &st, "yyyy-MM-dd", NULL, 0) == 11, "nls.date-size");
    check(GetTimeFormatA(0x409, 0, &st, "HH:mm:ss", buf, sizeof buf) == 9 && strcmp(buf, "13:05:09") == 0,
          "nls.time");
    SetLastError(0);
    check(GetTimeFormatA(0x409, 0, &st, "HH:mm:ss", buf, 4) == 0 && GetLastError() == ERROR_INSUFFICIENT_BUFFER,
          "nls.time-too-small");
    check(EnumSystemLocalesA(locale_cb, LCID_INSTALLED) && saw_409, "nls.enum-locales-409");
}

typedef ULONG(WINAPI *Addresses)(ULONG, ULONG, void *, void *, ULONG *);

static void iphlpapi(void) {
    HMODULE ip = LoadLibraryA("iphlpapi.dll");
    Addresses addresses = (Addresses)(void *)need(ip, "GetAdaptersAddresses");
    if (!addresses)
        return;
    check(addresses(0 /* AF_UNSPEC */, 0, NULL, NULL, NULL) == ERROR_INVALID_PARAMETER, "ip.null-size");
    ULONG size = 0;
    check(addresses(99, 0, NULL, NULL, &size) == ERROR_INVALID_PARAMETER, "ip.bad-family");
    ULONG status = addresses(0 /* AF_UNSPEC */, 0, NULL, NULL, &size);
    printf("observe ip.status %lu size-nonzero %s\n", status, size ? "yes" : "no");
}

typedef BOOL(WINAPI *Acquire)(HCRYPTPROV *, LPCWSTR, LPCWSTR, DWORD, DWORD);
typedef BOOL(WINAPI *CreateHash)(HCRYPTPROV, ALG_ID, HCRYPTKEY, DWORD, HCRYPTHASH *);
typedef BOOL(WINAPI *HashData)(HCRYPTHASH, const BYTE *, DWORD, DWORD);
typedef BOOL(WINAPI *GetParam)(HCRYPTHASH, DWORD, BYTE *, DWORD *, DWORD);
typedef BOOL(WINAPI *DestroyHash)(HCRYPTHASH);
typedef BOOL(WINAPI *Release)(HCRYPTPROV, DWORD);

static void cryptsp(void) {
    HMODULE m = LoadLibraryA("cryptsp.dll");
    check(m != NULL, "csp.load");
    Acquire acquire = (Acquire)(void *)need(m, "CryptAcquireContextW");
    CreateHash create = (CreateHash)(void *)need(m, "CryptCreateHash");
    HashData hash = (HashData)(void *)need(m, "CryptHashData");
    GetParam param = (GetParam)(void *)need(m, "CryptGetHashParam");
    DestroyHash destroy = (DestroyHash)(void *)need(m, "CryptDestroyHash");
    Release release = (Release)(void *)need(m, "CryptReleaseContext");
    if (!acquire || !create || !hash || !param || !destroy || !release)
        return;
    HCRYPTPROV prov = 0;
    HCRYPTHASH h = 0;
    check(acquire(&prov, NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT), "csp.acquire");
    check(create(prov, CALG_MD5, 0, 0, &h), "csp.create-hash");
    check(hash(h, (const BYTE *)"abc", 3, 0), "csp.hash-data");
    BYTE digest[16];
    DWORD len = sizeof digest;
    static const BYTE md5_abc[16] = {0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0,
                                     0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1, 0x7f, 0x72};
    check(param(h, HP_HASHVAL, digest, &len, 0) && len == 16 && memcmp(digest, md5_abc, 16) == 0, "csp.md5-abc");
    check(destroy(h) && release(prov, 0), "csp.release");
}

typedef unsigned char(*Good)(const void *);
typedef void *(*Flush)(void *);
typedef void *(*Tie)(const void *);

static void clog(void) {
    HMODULE m = LoadLibraryA("msvcp140.dll");
    unsigned char *clog = (unsigned char *)(void *)need(m, "?clog@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A");
    unsigned char *cerr = (unsigned char *)(void *)need(m, "?cerr@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A");
    Good good = (Good)(void *)need(m, "?good@ios_base@std@@QEBA_NXZ");
    Flush flush = (Flush)(void *)need(m, "?flush@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@XZ");
    Tie tie = (Tie)(void *)need(
        m, "?tie@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_ostream@DU?$char_traits@D@std@@@2@XZ");
    if (!clog || !cerr || !good || !flush || !tie)
        return;
    check(clog != cerr, "clog.own-object");
    // The virtual base (basic_ios) is at the offset the vbtable's second
    // entry gives.
    const int *vbtable = *(const int **)clog;
    check(vbtable != NULL, "clog.constructed");
    if (!vbtable)
        return;
    unsigned char *ios = clog + vbtable[1];
    check(good(ios), "clog.good");
    check(flush(clog) == clog && good(ios), "clog.flush");
    printf("observe clog.tied %s\n", tie(ios) ? "yes" : "no");
}

int main(void) {
    HMODULE adv = LoadLibraryA("advapi32.dll");
    check(adv != NULL, "advapi32.load");
    security(adv);
    eventlog(adv);
    services(adv);
    nls();
    iphlpapi();
    cryptsp();
    clog();
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
