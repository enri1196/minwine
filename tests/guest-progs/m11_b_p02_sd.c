// level: crt
//
// M11, D1273: ntdll's security descriptors in both forms, as the oracle
// knows them: built, read back, converted, checked. The order of a
// self-relative descriptor's components is not shown.
#include "m11_b_p02.h"

typedef SECURITY_DESCRIPTOR *SD;

static void show(const char *what, SD sd) {
    FN(ST, RtlGetControlSecurityDescriptor, SD, WORD *, ULONG *);
    FN(ST, RtlGetOwnerSecurityDescriptor, SD, PSID *, BOOLEAN *);
    FN(ST, RtlGetGroupSecurityDescriptor, SD, PSID *, BOOLEAN *);
    FN(ST, RtlGetDaclSecurityDescriptor, SD, BOOLEAN *, ACL **, BOOLEAN *);
    FN(ST, RtlGetSaclSecurityDescriptor, SD, BOOLEAN *, ACL **, BOOLEAN *);
    FN(BOOLEAN, RtlValidSecurityDescriptor, SD);
    FN(ULONG, RtlLengthSecurityDescriptor, SD);
    WORD control = 0;
    ULONG revision = 0;
    PSID s = NULL;
    ACL *a = NULL;
    BOOLEAN present = 9, defaulted = 9;
    printf("%s: control %lx", what, RtlGetControlSecurityDescriptor(sd, &control, &revision));
    printf(" %04x revision %lu valid %d length %lu\n", control, revision, RtlValidSecurityDescriptor(sd),
           RtlLengthSecurityDescriptor(sd));
    printf("  owner %lx", RtlGetOwnerSecurityDescriptor(sd, &s, &defaulted));
    printf(" %lu %d\n", s ? ((AnySid *)s)->sub[0] : 0, defaulted);
    s = NULL;
    printf("  group %lx", RtlGetGroupSecurityDescriptor(sd, &s, &defaulted));
    printf(" %lu %d\n", s ? ((AnySid *)s)->sub[0] : 0, defaulted);
    defaulted = 9;
    printf("  dacl %lx", RtlGetDaclSecurityDescriptor(sd, &present, &a, &defaulted));
    printf(" %d %d %d\n", present, a ? a->AceCount : -1, present && defaulted);
    a = NULL;
    defaulted = present = 9;
    printf("  sacl %lx", RtlGetSaclSecurityDescriptor(sd, &present, &a, &defaulted));
    printf(" %d %d %d\n", present, a ? a->AceCount : -1, present && defaulted);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    FN(ST, RtlCreateSecurityDescriptor, SD, ULONG);
    FN(ST, RtlSetOwnerSecurityDescriptor, SD, PSID, BOOLEAN);
    FN(ST, RtlSetGroupSecurityDescriptor, SD, PSID, BOOLEAN);
    FN(ST, RtlSetDaclSecurityDescriptor, SD, BOOLEAN, ACL *, BOOLEAN);
    FN(ST, RtlSetSaclSecurityDescriptor, SD, BOOLEAN, ACL *, BOOLEAN);
    FN(ST, RtlSetControlSecurityDescriptor, SD, WORD, WORD);
    FN(ST, RtlMakeSelfRelativeSD, SD, SD, ULONG *);
    FN(ST, RtlAbsoluteToSelfRelativeSD, SD, SD, ULONG *);
    FN(ST, RtlSelfRelativeToAbsoluteSD, SD, SD, ULONG *, ACL *, ULONG *, ACL *, ULONG *, PSID, ULONG *, PSID, ULONG *);
    FN(ST, RtlCreateAcl, ACL *, ULONG, ULONG);
    FN(ST, RtlAddAccessAllowedAce, ACL *, ULONG, ACCESS_MASK, PSID);
    FN(ST, RtlAddAuditAccessAce, ACL *, ULONG, ACCESS_MASK, PSID, BOOLEAN, BOOLEAN);
    SECURITY_DESCRIPTOR sd;
    _Alignas(8) BYTE dacl[64], sacl[64];
    AnySid system = sid_of(5, 1, 18, 0, 0), user = sid_of(5, 3, 21, 7, 9);
    RtlCreateAcl((ACL *)dacl, 64, 2);
    RtlAddAccessAllowedAce((ACL *)dacl, 2, 1, &system);
    RtlAddAccessAllowedAce((ACL *)dacl, 2, 2, &user);
    RtlCreateAcl((ACL *)sacl, 40, 2);
    RtlAddAuditAccessAce((ACL *)sacl, 2, 1, &system, TRUE, FALSE);
    memset(&sd, 0xCC, sizeof sd);
    printf("create: %lx %lx\n", RtlCreateSecurityDescriptor(&sd, 2), RtlCreateSecurityDescriptor(&sd, 1));
    show("empty", &sd);
    printf("owner: %lx\n", RtlSetOwnerSecurityDescriptor(&sd, &user, FALSE));
    printf("group: %lx\n", RtlSetGroupSecurityDescriptor(&sd, &system, TRUE));
    printf("dacl: %lx\n", RtlSetDaclSecurityDescriptor(&sd, TRUE, (ACL *)dacl, FALSE));
    printf("sacl: %lx\n", RtlSetSaclSecurityDescriptor(&sd, TRUE, (ACL *)sacl, TRUE));
    printf("control: %lx\n", RtlSetControlSecurityDescriptor(&sd, SE_DACL_PROTECTED, SE_DACL_PROTECTED));
    show("absolute", &sd);

    _Alignas(8) BYTE relative[512];
    SD rel = (SD)relative;
    ULONG n = 0;
    printf("relative size: %lx", RtlMakeSelfRelativeSD(&sd, NULL, &n));
    printf(" %lu\n", n);
    printf("relative: %lx\n", RtlMakeSelfRelativeSD(&sd, rel, &n));
    show("relative", rel);
    printf("relative again: %lx\n", RtlAbsoluteToSelfRelativeSD(rel, rel, &n));
    printf("set on relative: %lx\n", RtlSetOwnerSecurityDescriptor(rel, &user, FALSE));

    SECURITY_DESCRIPTOR abs;
    _Alignas(8) BYTE d[64], s[64], o[32], g[32];
    ULONG na = 0, nd = 0, ns = 0, no = 0, ng = 0;
    printf("absolute sizes: %lx",
           RtlSelfRelativeToAbsoluteSD(rel, NULL, &na, NULL, &nd, NULL, &ns, NULL, &no, NULL, &ng));
    printf(" %lu %lu %lu %lu %lu\n", na, nd, ns, no, ng);
    printf("absolute: %lx\n", RtlSelfRelativeToAbsoluteSD(rel, &abs, &na, (ACL *)d, &nd, (ACL *)s, &ns, o, &no, g, &ng));
    show("absolute again", &abs);

    RtlSetDaclSecurityDescriptor(&sd, TRUE, NULL, FALSE);
    RtlSetSaclSecurityDescriptor(&sd, FALSE, NULL, FALSE);
    show("null dacl", &sd);
    return 0;
}
