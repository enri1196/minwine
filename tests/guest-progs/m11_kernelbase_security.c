// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// M11, D1445: kernelbase's security functions, where a SID changes while it is copied
// and where a pointer is bad. Both widths (the
// 32-bit program, m11_wow64_kernelbase_security.c, includes this file).
//
// Asked of Windows too:
//   observe Y-answers what the functions say of odd arguments
//   check Y-errors    their errors where they once differed
// minwine's own:
//   check Y-copy      a SID that is copied into its room says that it is no longer
//   check Y-ace       an entry whose SID changes leaves a list that is well formed
//   check L-security  what stays open or allocated when a pointer is bad
#include "edges.h"

#include <sddl.h>

// ------------------------------------------------------------ a SID that changes

// S-1-5-32-544 with room behind it. Its count becomes 15 when the page of the copy is
// first written: after it was read for the length, before it is copied.
static BYTE changing[SECURITY_MAX_SID_SIZE] = {1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2};
static void grows(void) { changing[1] = 15; }
static void y_copy(void) {
    BYTE *page = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    on_touch(page, grows);
    BOOL copied = CopySid(16, page, changing);
    check(copied && changing[1] == 15, "Y-copy the SID changes");
    check(GetLengthSid(page) == 16, "Y-copy the copy says how long it is");
}
static void y_ace(void) {
    BYTE *pages = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    // The list's head at the end of the first page, its entries in the second.
    ACL *acl = (ACL *)(pages + 4096 - sizeof(ACL));
    ACCESS_ALLOWED_ACE *ace = (ACCESS_ALLOWED_ACE *)(pages + 4096);
    InitializeAcl(acl, 1000, ACL_REVISION);
    on_touch(pages + 4096, grows);
    BOOL added = AddAccessAllowedAce(acl, ACL_REVISION, GENERIC_READ, changing);
    check(added && changing[1] == 15, "Y-ace the SID changes");
    check(ace->Header.AceSize == 8 + GetLengthSid((PSID)&ace->SidStart), "Y-ace the entry is as long as its SID");
}

// ------------------------------------------------------------ odd arguments

static HANDLE own_token(DWORD access) {
    HANDLE token = NULL;
    OpenProcessToken(GetCurrentProcess(), access, &token);
    return token;
}
static void y_answers(void) {
    BYTE sid[SECURITY_MAX_SID_SIZE], odd[SECURITY_MAX_SID_SIZE] = {9, 1}, many[SECURITY_MAX_SID_SIZE + 8] = {1, 16};
    DWORD size, n, granted, buffer[256];
    BOOL yes = 7, d = 7;
    PSID owner = (PSID)5;
    ACL *acl = (ACL *)buffer;
    SECURITY_DESCRIPTOR sd;
    void *wild = nowhere;
    memcpy(sid, changing, sizeof sid);
    SAY("Y-answers: IsValidSid(NULL)", IsValidSid(NULL));
    SAY("Y-answers: IsValidSid of a bad place", IsValidSid(wild));
    SAY("Y-answers: IsValidSid of revision 9", IsValidSid(odd));
    SAY("Y-answers: IsValidSid of 16 parts", IsValidSid(many));
    SAY("Y-answers: EqualSid(NULL, a SID)", EqualSid(NULL, sid));
    SAY("Y-answers: EqualSid(a SID, a bad place)", EqualSid(sid, wild));
    SAY("Y-answers: EqualSid of revision 9 with itself", EqualSid(odd, odd));
    SAY("Y-answers: EqualSid of revision 9 with 1", EqualSid(odd, sid));
    SAY("Y-answers: EqualSid of 16 parts with itself", EqualSid(many, many));
    SAY("Y-answers: EqualSid with itself", EqualSid(sid, sid));
    SAY("Y-answers: EqualPrefixSid with itself", EqualPrefixSid(sid, sid));
    SAY("Y-answers: EqualPrefixSid(NULL, a SID)", EqualPrefixSid(NULL, sid));
    SAY_NUMBER("Y-answers: GetLengthSid(NULL)", GetLengthSid(NULL));
    SAY_NUMBER("Y-answers: GetLengthSid of 16 parts", GetLengthSid(many));
    SAY_NUMBER("Y-answers: GetSidLengthRequired(255)", GetSidLengthRequired(255));
    SAY_NUMBER("Y-answers: GetSidSubAuthority(NULL, 0)", GetSidSubAuthority(NULL, 0));
    SAY_NUMBER("Y-answers: GetSidSubAuthority(NULL, 0x101)", GetSidSubAuthority(NULL, 0x101));
    SAY_NUMBER("Y-answers: GetSidSubAuthorityCount(NULL)", GetSidSubAuthorityCount(NULL));
    SAY_NUMBER("Y-answers: GetSidIdentifierAuthority(NULL)", GetSidIdentifierAuthority(NULL));
    SAY("Y-answers: CopySid with room for 4", CopySid(4, many, sid));
    SAY("Y-answers: CopySid to NULL", CopySid(100, NULL, sid));
    SAY("Y-answers: CopySid from NULL", CopySid(100, many, NULL));
    SAY("Y-answers: InitializeSid of 16", InitializeSid(many, GetSidIdentifierAuthority(sid), 16));
    SID_IDENTIFIER_AUTHORITY nt = SECURITY_NT_AUTHORITY;
    SAY("Y-answers: AllocateAndInitializeSid of 9", AllocateAndInitializeSid(&nt, 9, 0, 0, 0, 0, 0, 0, 0, 0, &owner));
    SAY("Y-answers: AllocateAndInitializeSid of 0", AllocateAndInitializeSid(&nt, 0, 0, 0, 0, 0, 0, 0, 0, 0, &owner));
    SAY("Y-answers: AllocateAndInitializeSid without a place", AllocateAndInitializeSid(&nt, 1, 0, 0, 0, 0, 0, 0, 0, 0, NULL));
    SAY("Y-answers: AllocateAndInitializeSid with a bad place", AllocateAndInitializeSid(&nt, 1, 0, 0, 0, 0, 0, 0, 0, 0, wild));
    SAY("Y-answers: AllocateAndInitializeSid without an authority", AllocateAndInitializeSid(NULL, 1, 0, 0, 0, 0, 0, 0, 0, 0, &owner));
    SAY_NUMBER("Y-answers: FreeSid(NULL)", FreeSid(NULL));
    SAY("Y-answers: CreateWellKnownSid without a size", CreateWellKnownSid(WinWorldSid, NULL, sid, NULL));
    size = 0;
    SAY("Y-answers: CreateWellKnownSid with size 0", CreateWellKnownSid(WinWorldSid, NULL, NULL, &size));
    printf("Y-answers: the size is then %lu\n", size);
    size = sizeof sid;
    SAY("Y-answers: CreateWellKnownSid of 5000", CreateWellKnownSid(5000, NULL, sid, &size));
    printf("Y-answers: the size is then %lu\n", size);
    SAY("Y-answers: CreateWellKnownSid with a bad domain", CreateWellKnownSid(WinAccountAdministratorSid, odd, sid, &size));
    SAY("Y-answers: CreateWellKnownSid with a domain that is not needed", CreateWellKnownSid(WinWorldSid, odd, sid, &size));
    memcpy(sid, changing, sizeof sid);
    size = 0;
    SAY("Y-answers: GetWindowsAccountDomainSid of BUILTIN", GetWindowsAccountDomainSid(sid, many, &size));
    SAY("Y-answers: GetWindowsAccountDomainSid of revision 9", GetWindowsAccountDomainSid(odd, many, &size));
    SAY("Y-answers: GetWindowsAccountDomainSid of NULL", GetWindowsAccountDomainSid(NULL, many, &size));
    SAY("Y-answers: EqualDomainSid without a place", EqualDomainSid(sid, sid, NULL));
    SAY("Y-answers: EqualDomainSid of BUILTIN", EqualDomainSid(sid, sid, &yes));
    SAY("Y-answers: EqualDomainSid of revision 9", EqualDomainSid(odd, sid, &yes));
    SAY("Y-answers: IsWellKnownSid(NULL)", IsWellKnownSid(NULL, WinWorldSid));
    SAY("Y-answers: IsWellKnownSid of type 5000", IsWellKnownSid(sid, 5000));

    SAY("Y-answers: InitializeAcl(NULL)", InitializeAcl(NULL, 100, ACL_REVISION));
    SAY("Y-answers: InitializeAcl of 7 bytes", InitializeAcl(acl, 7, ACL_REVISION));
    SAY("Y-answers: InitializeAcl of 0x10000 bytes", InitializeAcl(acl, 0x10000, ACL_REVISION));
    SAY("Y-answers: InitializeAcl of revision 5", InitializeAcl(acl, 100, 5));
    SAY("Y-answers: InitializeAcl of 101 bytes", InitializeAcl(acl, 101, ACL_REVISION));
    printf("Y-answers: the size is then %u\n", acl->AclSize);
    InitializeAcl(acl, 20, ACL_REVISION);
    SAY("Y-answers: AddAccessAllowedAce without room", AddAccessAllowedAce(acl, ACL_REVISION, 1, sid));
    InitializeAcl(acl, sizeof buffer, ACL_REVISION);
    SAY("Y-answers: AddAccessAllowedAce of revision 9", AddAccessAllowedAce(acl, ACL_REVISION, 1, odd));
    SAY("Y-answers: AddAccessAllowedAce of NULL", AddAccessAllowedAce(acl, ACL_REVISION, 1, NULL));
    SAY("Y-answers: AddAccessAllowedAce to NULL", AddAccessAllowedAce(NULL, ACL_REVISION, 1, sid));
    SAY("Y-answers: AddAccessAllowedAce of list revision 9", AddAccessAllowedAce(acl, 9, 1, sid));
    SAY("Y-answers: AddAccessAllowedAce of list revision 4", AddAccessAllowedAce(acl, 4, 1, sid));
    printf("Y-answers: the list's revision is then %u\n", acl->AclRevision);
    SAY("Y-answers: AddAccessDeniedAce of NULL", AddAccessDeniedAce(acl, ACL_REVISION, 1, NULL));
    SAY("Y-answers: AddMandatoryAce of NULL", AddMandatoryAce(acl, ACL_REVISION, 0, 1, NULL));
    SAY("Y-answers: GetAce 9", GetAce(acl, 9, &wild));
    SAY("Y-answers: GetAce without a place", GetAce(acl, 0, NULL));
    SAY("Y-answers: DeleteAce 9", DeleteAce(acl, 9));
    SAY("Y-answers: IsValidAcl(NULL)", IsValidAcl(NULL));
    SAY("Y-answers: IsValidAcl of a bad place", IsValidAcl((ACL *)nowhere));
    SAY("Y-answers: FindFirstFreeAce without a place", FindFirstFreeAce(acl, NULL));
    SAY("Y-answers: GetAclInformation of class 9", GetAclInformation(acl, &n, 4, 9));
    SAY("Y-answers: GetAclInformation with 1 byte", GetAclInformation(acl, &n, 1, AclRevisionInformation));

    SAY("Y-answers: InitializeSecurityDescriptor(NULL)", InitializeSecurityDescriptor(NULL, 1));
    SAY("Y-answers: InitializeSecurityDescriptor of revision 2", InitializeSecurityDescriptor(&sd, 2));
    InitializeSecurityDescriptor(&sd, 1);
    SAY("Y-answers: GetSecurityDescriptorOwner of none", GetSecurityDescriptorOwner(&sd, &owner, &d));
    printf("Y-answers: the owner is then %s, defaulted %d\n", owner ? "one" : "NULL", d);
    SAY("Y-answers: GetSecurityDescriptorOwner without a place", GetSecurityDescriptorOwner(&sd, NULL, &d));
    SAY("Y-answers: GetSecurityDescriptorOwner without a flag", GetSecurityDescriptorOwner(&sd, &owner, NULL));
    ACL *list = (ACL *)5;
    yes = 7, d = 7;
    SAY("Y-answers: GetSecurityDescriptorDacl of none", GetSecurityDescriptorDacl(&sd, &yes, &list, &d));
    printf("Y-answers: present %d, the list %s, defaulted %d\n", yes, list == (ACL *)5 ? "as it was" : list ? "one" : "NULL", d);
    SAY("Y-answers: GetSecurityDescriptorDacl without a flag", GetSecurityDescriptorDacl(&sd, NULL, &list, &d));
    SAY("Y-answers: SetSecurityDescriptorOwner of a bad place", SetSecurityDescriptorOwner(&sd, nowhere, 7));
    SAY("Y-answers: SetSecurityDescriptorOwner(NULL)", SetSecurityDescriptorOwner(&sd, NULL, 0));
    SAY("Y-answers: SetSecurityDescriptorDacl(NULL descriptor)", SetSecurityDescriptorDacl(NULL, 1, NULL, 0));
    SAY("Y-answers: IsValidSecurityDescriptor(NULL)", IsValidSecurityDescriptor(NULL));
    SAY("Y-answers: IsValidSecurityDescriptor of a bad place", IsValidSecurityDescriptor(nowhere));
    SAY_NUMBER("Y-answers: GetSecurityDescriptorLength(NULL)", GetSecurityDescriptorLength(NULL));
    n = 0;
    SAY("Y-answers: MakeSelfRelativeSD with size 0", MakeSelfRelativeSD(&sd, NULL, &n));
    printf("Y-answers: the size is then %lu\n", n);
    SAY("Y-answers: MakeSelfRelativeSD without a size", MakeSelfRelativeSD(&sd, buffer, NULL));

    HANDLE token = own_token(TOKEN_ALL_ACCESS), weak = own_token(TOKEN_QUERY), other = NULL;
    SAY("Y-answers: OpenProcessToken without a place", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, NULL));
    SAY("Y-answers: OpenProcessToken with a bad place", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, wild = nowhere));
    SAY("Y-answers: OpenProcessToken of access 0", OpenProcessToken(GetCurrentProcess(), 0, &other));
    SAY("Y-answers: OpenThreadToken of none", OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &other));
    SAY("Y-answers: GetTokenInformation of class 999", GetTokenInformation(token, 999, buffer, sizeof buffer, &n));
    SAY("Y-answers: GetTokenInformation without a length", GetTokenInformation(token, TokenUser, NULL, 0, NULL));
    SAY("Y-answers: GetTokenInformation with a bad place", GetTokenInformation(token, TokenUser, nowhere, 100, &n));
    SAY("Y-answers: GetTokenInformation of handle NULL", GetTokenInformation(NULL, TokenUser, buffer, sizeof buffer, &n));
    SAY("Y-answers: DuplicateToken of level 9", DuplicateToken(token, 9, &other));
    SAY("Y-answers: DuplicateToken without a place", DuplicateToken(token, 2, NULL));
    SAY("Y-answers: DuplicateTokenEx of type 9", DuplicateTokenEx(token, 0, NULL, 2, 9, &other));
    SAY("Y-answers: DuplicateTokenEx with bad attributes", DuplicateTokenEx(token, 0, (SECURITY_ATTRIBUTES *)nowhere, 2, 1, &other));
    SAY("Y-answers: ImpersonateSelf(9)", ImpersonateSelf(9));
    SAY("Y-answers: RevertToSelf of none", RevertToSelf());
    SAY("Y-answers: SetThreadToken(bad place)", SetThreadToken((HANDLE *)nowhere, NULL));
    SAY("Y-answers: SetThreadToken of a primary token", SetThreadToken(NULL, token));
    SAY("Y-answers: ImpersonateLoggedOnUser(NULL)", ImpersonateLoggedOnUser(NULL));
    SAY("Y-answers: ImpersonateLoggedOnUser of a weak handle", ImpersonateLoggedOnUser(weak));
    RevertToSelf();
    SAY("Y-answers: IsTokenRestricted(NULL)", IsTokenRestricted(NULL));
    SAY("Y-answers: ImpersonateAnonymousToken(NULL)", ImpersonateAnonymousToken(NULL));
    SAY("Y-answers: ImpersonateNamedPipeClient(NULL)", ImpersonateNamedPipeClient(NULL));
    SAY("Y-answers: CheckTokenMembership of a primary token", CheckTokenMembership(token, sid, &yes));
    SAY("Y-answers: CheckTokenMembership of revision 9", CheckTokenMembership(NULL, odd, &yes));
    SAY("Y-answers: CheckTokenMembership without a place", CheckTokenMembership(NULL, sid, NULL));
    SAY("Y-answers: CheckTokenMembership of NULL", CheckTokenMembership(NULL, NULL, &yes));
    SAY("Y-answers: CheckTokenMembershipEx with flags 0x80", CheckTokenMembershipEx(NULL, sid, 0x80, &yes));
    SAY("Y-answers: AdjustTokenPrivileges of nothing", AdjustTokenPrivileges(token, 0, NULL, 0, NULL, NULL));
    SAY("Y-answers: AdjustTokenPrivileges with a bad list", AdjustTokenPrivileges(token, 0, (TOKEN_PRIVILEGES *)nowhere, 0, NULL, NULL));
    TOKEN_PRIVILEGES none = {1, {{{0x7777, 0}, SE_PRIVILEGE_ENABLED}}};
    SAY("Y-answers: AdjustTokenPrivileges of an unknown one", AdjustTokenPrivileges(token, 0, &none, 0, NULL, NULL));
    SAY("Y-answers: AdjustTokenPrivileges with a short list for the old ones", AdjustTokenPrivileges(token, 1, NULL, 4, (TOKEN_PRIVILEGES *)buffer, &n));
    SAY("Y-answers: AdjustTokenGroups of nothing", AdjustTokenGroups(token, 0, NULL, 0, NULL, NULL));
    SAY("Y-answers: CreateRestrictedToken of flags 0x100", CreateRestrictedToken(token, 0x100, 0, NULL, 0, NULL, 0, NULL, &other));
    SAY("Y-answers: CreateRestrictedToken with a bad list", CreateRestrictedToken(token, 0, 1, (SID_AND_ATTRIBUTES *)nowhere, 0, NULL, 0, NULL, &other));
    SAY("Y-answers: CreateRestrictedToken without a place", CreateRestrictedToken(token, 0, 0, NULL, 0, NULL, 0, NULL, NULL));

    GENERIC_MAPPING map = {1, 2, 4, 7};
    PRIVILEGE_SET set;
    size = sizeof set;
    HANDLE client = NULL;
    DuplicateToken(token, SecurityImpersonation, &client);
    SetSecurityDescriptorDacl(&sd, 1, NULL, 0);
    SAY("Y-answers: AccessCheck of a descriptor without an owner", AccessCheck(&sd, client, 1, &map, &set, &size, &granted, &yes));
    SetSecurityDescriptorOwner(&sd, sid, 0), SetSecurityDescriptorGroup(&sd, sid, 0);
    SAY("Y-answers: AccessCheck", AccessCheck(&sd, client, 1, &map, &set, &size, &granted, &yes));
    printf("Y-answers: granted 0x%lX, status %d\n", granted, yes);
    SAY("Y-answers: AccessCheck of a generic right", AccessCheck(&sd, client, GENERIC_READ, &map, &set, &size, &granted, &yes));
    SAY("Y-answers: AccessCheck of a primary token", AccessCheck(&sd, token, 1, &map, &set, &size, &granted, &yes));
    SAY("Y-answers: AccessCheck without a status", AccessCheck(&sd, client, 1, &map, &set, &size, &granted, NULL));
    SAY("Y-answers: AccessCheck without a mapping", AccessCheck(&sd, client, 1, NULL, &set, &size, &granted, &yes));
    SAY("Y-answers: AccessCheck of a NULL descriptor", AccessCheck(NULL, client, 1, &map, &set, &size, &granted, &yes));
    size = 1;
    SAY("Y-answers: AccessCheck with room for 1 byte", AccessCheck(&sd, client, 1, &map, &set, &size, &granted, &yes));
    printf("Y-answers: the size is then %lu\n", size);
    SAY("Y-answers: PrivilegeCheck without a result", PrivilegeCheck(client, &set, NULL));
    SAY("Y-answers: MapGenericMask(NULL)", (MapGenericMask(NULL, &map), 1));

    spill(L"a-file.txt", "abc", 3);
    SAY("Y-answers: GetFileSecurityW(NULL)", GetFileSecurityW(NULL, 1, NULL, 0, &n));
    SAY("Y-answers: GetFileSecurityW of nothing", GetFileSecurityW(L"", 1, NULL, 0, &n));
    SAY("Y-answers: GetFileSecurityW of a missing file", GetFileSecurityW(L"no-such-file", 1, NULL, 0, &n));
    SAY("Y-answers: GetFileSecurityW of a missing directory", GetFileSecurityW(L"no-such\\file", 1, NULL, 0, &n));
    SAY("Y-answers: GetFileSecurityW without room", GetFileSecurityW(L"a-file.txt", 1, NULL, 0, &n));
    SAY("Y-answers: GetFileSecurityW without a place for the size", GetFileSecurityW(L"a-file.txt", 1, NULL, 0, NULL));
    SAY("Y-answers: GetFileSecurityW with a bad place", GetFileSecurityW(L"a-file.txt", 1, nowhere, 1000, &n));
    SAY("Y-answers: GetFileSecurityW of information 0", GetFileSecurityW(L"a-file.txt", 0, buffer, sizeof buffer, &n));
    SAY("Y-answers: SetFileSecurityW(NULL)", SetFileSecurityW(NULL, 4, &sd));
    SAY("Y-answers: SetFileSecurityW of a NULL descriptor", SetFileSecurityW(L"a-file.txt", 4, NULL));
    SAY("Y-answers: SetFileSecurityW of a bad descriptor", SetFileSecurityW(L"a-file.txt", 4, nowhere));
    SAY("Y-answers: GetKernelObjectSecurity of a bad place", GetKernelObjectSecurity(GetCurrentProcess(), 4, nowhere, 1000, &n));
    SAY("Y-answers: AllocateLocallyUniqueId(NULL)", AllocateLocallyUniqueId(NULL));
}

// What run B28 said.
static void y_errors(void) {
    BYTE sid[SECURITY_MAX_SID_SIZE], odd[SECURITY_MAX_SID_SIZE] = {9, 1}, many[SECURITY_MAX_SID_SIZE + 8] = {1, 16};
    DWORD size = sizeof sid, buffer[64];
    BOOL yes = 7, d = 7;
    ACL *acl = (ACL *)buffer, *list = (ACL *)5;
    SECURITY_DESCRIPTOR sd;
    memcpy(sid, changing, sizeof sid);
    FAILS(1337, IsValidSid(NULL));
    FAILS(1337, IsValidSid(odd));
    FAILS(1337, IsValidSid(many));
    check(EqualSid(odd, odd) && !GetLastError(), "Y-errors a SID of revision 9 is itself");
    check(EqualSid(many, many), "Y-errors a SID of 16 parts is itself");
    FAILS(0, EqualSid(odd, sid));
    check(GetLengthSid(sid) == 16 && !GetLastError(), "Y-errors the length leaves no error");
    FAILS(87, CreateWellKnownSid(WinWorldSid, odd, buffer, &size));
    FAILS(1337, GetWindowsAccountDomainSid(NULL, many, &size));
    check(!IsWellKnownSid(NULL, WinWorldSid), "Y-errors NULL is no well-known SID");
    InitializeAcl(acl, sizeof buffer, ACL_REVISION);
    FAILS(1337, AddAccessAllowedAce(acl, ACL_REVISION, 1, NULL));
    InitializeSecurityDescriptor(&sd, SECURITY_DESCRIPTOR_REVISION);
    check(GetSecurityDescriptorDacl(&sd, &yes, &list, &d) && !yes && !d && list == (ACL *)5, "Y-errors no list");
    FAILS(87, CheckTokenMembership(NULL, sid, NULL));
    FAILS(87, CheckTokenMembership(NULL, NULL, &yes));
}

// ------------------------------------------------------------ what a bad pointer leaves

static HANDLE a_token;
static void bad_call(int which) {
    SID_IDENTIFIER_AUTHORITY nt = SECURITY_NT_AUTHORITY;
    SID_AND_ATTRIBUTES groups[4] = {{changing, 0}, {changing, 0}, {changing, 0}, {changing, 0}};
    HANDLE made;
    DWORD n;
    switch (which) {
    case 0: AllocateAndInitializeSid(&nt, 1, 0, 0, 0, 0, 0, 0, 0, 0, (PSID *)nowhere); break;
    case 1: CreateRestrictedToken(a_token, 0, 4, groups, 1, (LUID_AND_ATTRIBUTES *)nowhere, 0, NULL, &made); break;
    case 2: CreateRestrictedToken(a_token, 0, 4, groups, 0, NULL, 1, (SID_AND_ATTRIBUTES *)nowhere, &made); break;
    case 3: DuplicateTokenEx(a_token, 0, NULL, 2, 1, (HANDLE *)nowhere); break;
    case 4: GetFileSecurityW(L"a-file.txt", 1, nowhere, 1000, &n); break;
    case 5: SetFileSecurityW(L"a-file.txt", 4, nowhere); break;
    case 6: OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, (HANDLE *)nowhere); break;
    case 7: CheckTokenMembership(NULL, changing, (BOOL *)nowhere); break;
    }
}
static void l_security(void) {
    static const char *const names[] = {"AllocateAndInitializeSid", "CreateRestrictedToken (privileges)",
                                        "CreateRestrictedToken (restricting)", "DuplicateTokenEx", "GetFileSecurityW",
                                        "SetFileSecurityW", "OpenProcessToken", "CheckTokenMembership"};
    a_token = own_token(TOKEN_ALL_ACCESS);
    spill(L"a-file.txt", "abc", 3);
    for (int i = 0; i < 8; i++)
        leaves("L-security", names[i], bad_call, i);
}

static const struct part parts[] = {
    {"Y-answers", y_answers, ASKED}, {"Y-errors", y_errors, ASKED},
    {"Y-copy", y_copy, OWN},
    {"Y-ace", y_ace, OWN},           {"L-security", l_security, OWN},
};
EDGES("m11_kernelbase_security", parts)
