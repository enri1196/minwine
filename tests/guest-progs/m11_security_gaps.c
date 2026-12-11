// level: kernel32-only
// link: advapi32 ws2_32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D801, D802): what native run 48656215886 showed of the security
// functions, and wsock32.
//
//   check sddl-*        ConvertStringSecurityDescriptorToSecurityDescriptorW
//                       takes a space after "D:" and a lowercase alias, and
//                       gives an object ACE (ACL revision 4); malformed
//                       strings give Windows' errors with the size set to 0
//   check wks-*         CreateWellKnownSid: BUILTIN\Users, LocalSystem, the
//                       size needed, a domain account in the domain given,
//                       none without a domain, a NULL pSid (D806)
//   check copysid-*     CopySid does not check the source (D806)
//   check owner/group   GetTokenInformation: the owner is the user, the
//                       primary group the user's domain's RID 513
//   check dacl          the default DACL: GENERIC_ALL for the user, then
//                       for LocalSystem
//   check wsock32-*     wsock32's setsockopt takes the Windows Sockets 1.1
//                       IP_TTL number (7), which ws2_32 reads back as its
//                       own (4); its ordinals 10, 11 and 12 are inet_addr,
//                       inet_ntoa and ioctlsocket
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code.

#include <winsock2.h>
#include <ws2tcpip.h>
#include "k32.h"
#include <sddl.h>

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static BYTE info[512];
static BYTE user[SECURITY_MAX_SID_SIZE];
static BYTE sid[SECURITY_MAX_SID_SIZE];

static int sddl_fails(const WCHAR *s, DWORD err) {
    PSECURITY_DESCRIPTOR sd = 0;
    ULONG size = 77;
    SetLastError(0);
    BOOL ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(s, 1, &sd, &size);
    return !ok && GetLastError() == err && size == 0;
}

static ACL *sddl_dacl(const WCHAR *s, ULONG *size) {
    PSECURITY_DESCRIPTOR sd = 0;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(s, 1, &sd, size))
        return 0;
    SECURITY_DESCRIPTOR_RELATIVE *r = (SECURITY_DESCRIPTOR_RELATIVE *)sd;
    return r->Dacl ? (ACL *)((BYTE *)sd + r->Dacl) : 0;
}

typedef int(WINAPI *setsockopt_t)(SOCKET, int, int, const char *, int);

int entry(void) {
    // SDDL.
    ULONG a = 0, b = 0;
    ACL *plain = sddl_dacl(L"D:(A;;GA;;;SY)", &a);
    ACL *spaced = sddl_dacl(L"D: (A;;GA;;;sy)", &b);
    verify("sddl-space-lowercase", plain && spaced && a == 48 && b == 48 && plain->AclSize == spaced->AclSize);
    ULONG c = 0;
    ACL *object = sddl_dacl(L"D:(OA;;CR;00000000-0000-0000-0000-000000000000;;WD)", &c);
    ACE_HEADER *oa = object ? (ACE_HEADER *)(object + 1) : 0;
    verify("sddl-object-ace", object && c == 68 && object->AclRevision == 4 && object->AclSize == 48 && oa &&
                                  oa->AceType == ACCESS_ALLOWED_OBJECT_ACE_TYPE && oa->AceSize == 40);
    verify("sddl-err-unclosed", sddl_fails(L"D:(A;;GA;;;SY", ERROR_INVALID_ACL));
    verify("sddl-err-bad-right", sddl_fails(L"D:(A;;QQ;;;SY)", ERROR_INVALID_ACL));
    verify("sddl-err-bad-type", sddl_fails(L"D:(Z;;GA;;;SY)", ERROR_INVALID_DATATYPE));
    verify("sddl-err-bad-sid", sddl_fails(L"O:S-2-5", ERROR_INVALID_SID));
    verify("sddl-err-domain-alias", sddl_fails(L"O:DA", ERROR_INVALID_SID));
    verify("sddl-err-bad-tag", sddl_fails(L"X:", ERROR_INVALID_PARAMETER));
    verify("sddl-err-few-fields", sddl_fails(L"D:(A;;GA;;SY)", ERROR_INVALID_PARAMETER));

    // The token's user, owner, primary group and default DACL.
    HANDLE tok = 0;
    DWORD n = 0;
    verify("token", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok));
    BOOL got = GetTokenInformation(tok, TokenUser, info, sizeof info, &n);
    PSID u = ((TOKEN_USER *)info)->User.Sid;
    verify("user", got && CopySid(sizeof user, user, u));
    got = GetTokenInformation(tok, TokenOwner, info, sizeof info, &n);
    verify("owner", got && n == 8 + GetLengthSid(user) && EqualSid(((TOKEN_OWNER *)info)->Owner, user));
    got = GetTokenInformation(tok, TokenPrimaryGroup, info, sizeof info, &n);
    PSID g = ((TOKEN_PRIMARY_GROUP *)info)->PrimaryGroup;
    BYTE count = *GetSidSubAuthorityCount(user);
    int same_domain = got && *GetSidSubAuthorityCount(g) == count;
    for (BYTE i = 0; same_domain && i + 1 < count; i++)
        same_domain = *GetSidSubAuthority(g, i) == *GetSidSubAuthority(user, i);
    verify("group", same_domain && *GetSidSubAuthority(g, count - 1) == DOMAIN_GROUP_RID_USERS);
    got = GetTokenInformation(tok, TokenDefaultDacl, info, sizeof info, &n);
    ACL *dacl = got ? ((TOKEN_DEFAULT_DACL *)info)->DefaultDacl : 0;
    ACCESS_ALLOWED_ACE *first = 0, *second = 0;
    int dacl_ok = dacl && dacl->AclRevision == 2 && dacl->AceCount == 2;
    if (dacl_ok) {
        first = (ACCESS_ALLOWED_ACE *)(dacl + 1);
        second = (ACCESS_ALLOWED_ACE *)((BYTE *)first + first->Header.AceSize);
    }
    BYTE system[SECURITY_MAX_SID_SIZE];
    DWORD ss = sizeof system;
    verify("wks-system", CreateWellKnownSid(WinLocalSystemSid, 0, system, &ss) && ss == 12);
    verify("dacl", dacl_ok && first->Mask == GENERIC_ALL && EqualSid(&first->SidStart, user) &&
                       second->Mask == GENERIC_ALL && EqualSid(&second->SidStart, system));
    CloseHandle(tok);

    // CreateWellKnownSid.
    DWORD size = 4;
    SetLastError(0);
    verify("wks-size", !CreateWellKnownSid(WinBuiltinUsersSid, 0, sid, &size) &&
                           GetLastError() == ERROR_INSUFFICIENT_BUFFER && size == 16);
    size = sizeof sid;
    verify("wks-users", CreateWellKnownSid(WinBuiltinUsersSid, 0, sid, &size) && size == 16 &&
                            *GetSidSubAuthority(sid, 0) == 32 && *GetSidSubAuthority(sid, 1) == 545);
    // A domain account: in the domain given (the user's SID less its RID);
    // with no domain, ERROR_INVALID_PARAMETER as native run 48735496584
    // showed (D806).
    static BYTE domain[SECURITY_MAX_SID_SIZE];
    CopySid(sizeof domain, domain, user);
    domain[1] = (BYTE)(count - 1);
    size = sizeof sid;
    int admin = CreateWellKnownSid(WinAccountAdministratorSid, domain, sid, &size) &&
                *GetSidSubAuthorityCount(sid) == count && *GetSidSubAuthority(sid, count - 1) == 500;
    for (BYTE i = 0; admin && i + 1 < count; i++)
        admin = *GetSidSubAuthority(sid, i) == *GetSidSubAuthority(user, i);
    verify("wks-domain-account", admin);
    size = sizeof sid;
    SetLastError(0);
    verify("wks-no-domain", !CreateWellKnownSid(WinAccountAdministratorSid, 0, sid, &size) &&
                                GetLastError() == ERROR_INVALID_PARAMETER);
    size = sizeof sid;
    SetLastError(0);
    verify("wks-null-sid", !CreateWellKnownSid(WinBuiltinUsersSid, 0, 0, &size) &&
                               GetLastError() == ERROR_INVALID_PARAMETER && size == 16);
    static BYTE bad[12] = {9, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0};
    SetLastError(0);
    verify("copysid-unchecked", CopySid(sizeof domain, domain, bad) && GetLastError() == 0 && domain[0] == 9);
    size = sizeof sid;
    SetLastError(0);
    verify("wks-unknown", !CreateWellKnownSid((WELL_KNOWN_SID_TYPE)1000, 0, sid, &size) &&
                              GetLastError() == ERROR_INVALID_PARAMETER);

    // wsock32.
    HMODULE w = LoadLibraryW(L"wsock32.dll");
    verify("wsock32-load", w != 0);
    if (w) {
        verify("wsock32-ordinals", GetProcAddress(w, (LPCSTR)10) == GetProcAddress(w, "inet_addr") &&
                                       GetProcAddress(w, (LPCSTR)11) == GetProcAddress(w, "inet_ntoa") &&
                                       GetProcAddress(w, (LPCSTR)12) == GetProcAddress(w, "ioctlsocket") &&
                                       GetProcAddress(w, "inet_addr") != 0);
        setsockopt_t set11 = (setsockopt_t)(void *)GetProcAddress(w, (LPCSTR)21);
        WSADATA wd;
        int ttl_ok = 0;
        if (set11 && WSAStartup(MAKEWORD(2, 2), &wd) == 0) {
            SOCKET s = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
            int ttl = 33, back = 0, len = sizeof back;
            ttl_ok = s != INVALID_SOCKET && set11(s, IPPROTO_IP, 7, (const char *)&ttl, sizeof ttl) == 0 &&
                     getsockopt(s, IPPROTO_IP, IP_TTL, (char *)&back, &len) == 0 && back == 33;
            closesocket(s);
            WSACleanup();
        }
        verify("wsock32-ip-ttl", ttl_ok);
    }

    if (failures)
        out("m11 security gaps: failures\n");
    ExitProcess((UINT)failures);
}
