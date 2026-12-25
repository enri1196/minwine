// level: crt
// link: advapi32 ntdll
//
// M11, D1175: advapi32's access control lists, SIDs and security
// descriptors, as the oracle knows them: built, read back and converted.
#include "m11_b_p08.h"

NTSYSAPI ULONG NTAPI RtlNtStatusToDosError(LONG);

static void show(const char *what, ACL *a) {
    ACL_SIZE_INFORMATION size = {0};
    ACL_REVISION_INFORMATION revision = {0};
    void *ace;
    printf("%s: valid %d", what, IsValidAcl(a) != 0);
    printf(" size %d", GetAclInformation(a, &size, sizeof size, AclSizeInformation));
    printf(" %lu %lu %lu", size.AceCount, size.AclBytesInUse, size.AclBytesFree);
    printf(" revision %d %lu\n", GetAclInformation(a, &revision, sizeof revision, AclRevisionInformation),
           revision.AclRevision);
    for (DWORD i = 0; GetAce(a, i, &ace); i++) {
        BYTE *b = ace;
        printf("  %u flags %02x mask %lx rid %lu\n", b[0], b[1], *(DWORD *)(b + 4), last_rid(b + 8));
    }
}

static void sd_line(const char *what, SECURITY_DESCRIPTOR *sd) {
    SECURITY_DESCRIPTOR_CONTROL control = 0;
    DWORD revision = 0;
    PSID s = NULL;
    ACL *a = NULL;
    BOOL present = 9, defaulted = 9;
    printf("%s: valid %d control %d", what, IsValidSecurityDescriptor(sd) != 0,
           GetSecurityDescriptorControl(sd, &control, &revision));
    printf(" %04x revision %lu length %lu\n", control, revision, GetSecurityDescriptorLength(sd));
    printf("  owner %d", GetSecurityDescriptorOwner(sd, &s, &defaulted));
    printf(" %lu %d\n", last_rid(s), defaulted);
    s = NULL;
    printf("  group %d", GetSecurityDescriptorGroup(sd, &s, &defaulted));
    printf(" %lu %d\n", last_rid(s), defaulted);
    defaulted = 9;
    printf("  dacl %d", GetSecurityDescriptorDacl(sd, &present, &a, &defaulted));
    printf(" %d %d %d\n", present, a ? a->AceCount : -1, present ? defaulted : -1);
    a = NULL;
    defaulted = present = 9;
    printf("  sacl %d", GetSecurityDescriptorSacl(sd, &present, &a, &defaulted));
    printf(" %d %d %d\n", present, a ? a->AceCount : -1, present ? defaulted : -1);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    AnySid system = sid_of(5, 1, 18, 0, 0, 0, 0), user = sid_of(5, 5, 21, 7, 8, 9, 1005);
    AnySid domain = sid_of(5, 4, 21, 7, 8, 9, 0), medium = sid_of(16, 1, 0x2000, 0, 0, 0, 0);
    _Alignas(8) BYTE buffer[512], second[512];
    ACL *a = (ACL *)buffer, *b = (ACL *)second;
    void *p;

    InitializeAcl(a, sizeof buffer, ACL_REVISION);
    printf("allowed: %d\n", AddAccessAllowedAceEx(a, ACL_REVISION, CONTAINER_INHERIT_ACE, 0x10, &user));
    printf("denied: %d\n", AddAccessDeniedAce(a, ACL_REVISION, 0x20, &system));
    printf("denied ex: %d\n", AddAccessDeniedAceEx(a, ACL_REVISION, OBJECT_INHERIT_ACE, 0x40, &system));
    printf("audit: %d\n", AddAuditAccessAce(a, ACL_REVISION, 0x80, &user, TRUE, FALSE));
    printf("audit ex: %d\n", AddAuditAccessAceEx(a, ACL_REVISION, INHERIT_ONLY_ACE, 0x100, &user, FALSE, 7));
    show("plain", a);
    printf("delete: %d %d\n", DeleteAce(a, 1), DeleteAce(a, 7));
    show("deleted", a);
    InitializeAcl(b, sizeof second, ACL_REVISION_DS);
    GetAce(a, 0, &p);
    printf("add: %d\n", AddAce(b, ACL_REVISION_DS, MAXDWORD, p, ((ACE_HEADER *)p)->AceSize));
    AddAccessAllowedAce(b, ACL_REVISION, 1, &system);
    printf("free: %d", FindFirstFreeAce(b, &p));
    printf(" at %d\n", (int)((BYTE *)p - second));
    show("copied", b);
    InitializeAcl(b, sizeof second, ACL_REVISION);
    printf("mandatory: %d\n", AddMandatoryAce(b, ACL_REVISION, 0, SYSTEM_MANDATORY_LABEL_NO_WRITE_UP, &medium));
    show("label", b);

    printf("all: %d %d any: %d %d\n", AreAllAccessesGranted(7, 3), AreAllAccessesGranted(3, 7),
           AreAnyAccessesGranted(1, 3), AreAnyAccessesGranted(4, 3));
    printf("prefix: %d %d\n", EqualPrefixSid(&user, &domain), EqualPrefixSid(&user, &user));
    BOOL same = 9;
    AnySid other = domain;
    printf("domain: %d", EqualDomainSid(&user, &domain, &same));
    other.sub[2]++;
    printf(" %d %d", same, EqualDomainSid(&user, &other, &same));
    printf(" %d\n", same);
    printf("well known: %d %d %d\n", IsWellKnownSid(&system, WinLocalSystemSid), IsWellKnownSid(&system, WinWorldSid),
           IsWellKnownSid(&medium, WinMediumLabelSid));
    printf("required: %lu %lu\n", GetSidLengthRequired(1), GetSidLengthRequired(15));
    BYTE room[SECURITY_MAX_SID_SIZE];
    DWORD n = sizeof room;
    printf("account domain: %d", GetWindowsAccountDomainSid(&user, room, &n));
    printf(" %lu %d\n", n, EqualSid(room, &domain));
    printf("initialize: %d", InitializeSid(room, GetSidIdentifierAuthority(&medium), 2));
    printf(" %d %d %d\n", room[0], room[1], room[7]);

    SECURITY_DESCRIPTOR sd;
    InitializeSecurityDescriptor(&sd, SECURITY_DESCRIPTOR_REVISION);
    sd_line("empty", &sd);
    SetSecurityDescriptorOwner(&sd, &user, FALSE);
    SetSecurityDescriptorGroup(&sd, &system, TRUE);
    SetSecurityDescriptorDacl(&sd, TRUE, a, FALSE);
    printf("sacl: %d\n", SetSecurityDescriptorSacl(&sd, TRUE, b, 7));
    printf("control: %d\n", SetSecurityDescriptorControl(&sd, SE_DACL_PROTECTED, SE_DACL_PROTECTED));
    sd_line("absolute", &sd);
    _Alignas(8) BYTE relative[1200];
    n = 0;
    printf("size: %d", MakeSelfRelativeSD(&sd, NULL, &n));
    printf(" %lu\n", n);
    n = sizeof relative;
    printf("relative: %d\n", MakeSelfRelativeSD(&sd, relative, &n));
    sd_line("relative", (void *)relative);
    SECURITY_DESCRIPTOR abs;
    _Alignas(8) BYTE d[512], s[512], o[64], g[64];
    DWORD na = 0, nd = 0, ns = 0, no = 0, ng = 0;
    printf("sizes: %d", MakeAbsoluteSD(relative, NULL, &na, NULL, &nd, NULL, &ns, NULL, &no, NULL, &ng));
    printf(" %d %lu %lu\n", na == sizeof abs, no, ng);
    na = sizeof abs, nd = sizeof d, ns = sizeof s, no = sizeof o, ng = sizeof g;
    printf("absolute: %d\n", MakeAbsoluteSD(relative, &abs, &na, (ACL *)d, &nd, (ACL *)s, &ns, o, &no, g, &ng));
    sd_line("absolute again", &abs);

    static const LONG statuses[] = {0xC0000058, 0xC000005B, 0xC0000060, 0xC000007D, 0xC0000099, 0xC00000A4, 0xC00000E7};
    printf("errors:");
    for (int i = 0; i < 7; i++)
        printf(" %lu", RtlNtStatusToDosError(statuses[i]));
    printf("\n");
    return 0;
}
