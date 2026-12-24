// level: crt
//
// M11, D1163: ntdll's SIDs, LUIDs and access masks, and its access control
// lists, as the oracle knows them. Prints statuses, sizes and strings.
#include "m11_b_p02.h"

static void show(const char *what, const void *p, int n) {
    printf("%s:", what);
    for (int i = 0; i < n; i++)
        printf(" %02x", ((const BYTE *)p)[i]);
    printf("\n");
}

static void sids(void) {
    FN(ULONG, RtlLengthRequiredSid, ULONG);
    FN(ULONG, RtlLengthSid, PSID);
    FN(BOOLEAN, RtlValidSid, PSID);
    FN(ST, RtlInitializeSid, PSID, void *, UCHAR);
    FN(DWORD *, RtlSubAuthoritySid, PSID, ULONG);
    FN(UCHAR *, RtlSubAuthorityCountSid, PSID);
    FN(SID_IDENTIFIER_AUTHORITY *, RtlIdentifierAuthoritySid, PSID);
    FN(BOOLEAN, RtlEqualSid, PSID, PSID);
    FN(BOOLEAN, RtlEqualPrefixSid, PSID, PSID);
    FN(ST, RtlCopySid, ULONG, PSID, PSID);
    FN(ST, RtlAllocateAndInitializeSid, void *, UCHAR, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, PSID *);
    FN(void *, RtlFreeSid, PSID);
    FN(ST, RtlConvertSidToUnicodeString, UNICODE_STRING *, PSID, BOOLEAN);
    FN(void, RtlFreeUnicodeString, UNICODE_STRING *);
    FN(ST, RtlCreateServiceSid, UNICODE_STRING *, PSID, ULONG *);
    printf("required: %lu %lu %lu\n", RtlLengthRequiredSid(0), RtlLengthRequiredSid(1), RtlLengthRequiredSid(15));
    AnySid s, t;
    SID_IDENTIFIER_AUTHORITY nt = {{0, 0, 0, 0, 0, 5}};
    memset(&s, 0xCC, sizeof s);
    printf("initialize: %lx\n", RtlInitializeSid(&s, &nt, 2));
    show("header", &s, 8);
    *RtlSubAuthoritySid(&s, 0) = 32;
    *RtlSubAuthoritySid(&s, 1) = 544;
    printf("length %lu, count %u, authority %u, valid %d\n", RtlLengthSid(&s), *RtlSubAuthorityCountSid(&s),
           RtlIdentifierAuthoritySid(&s)->Value[5], RtlValidSid(&s));
    printf("copy short: %lx\n", RtlCopySid(15, &t, &s));
    printf("copy: %lx\n", RtlCopySid(16, &t, &s));
    printf("equal %d, prefix %d\n", RtlEqualSid(&s, &t), RtlEqualPrefixSid(&s, &t));
    t.sub[1] = 545;
    printf("last differs: equal %d, prefix %d\n", RtlEqualSid(&s, &t), RtlEqualPrefixSid(&s, &t));
    t.sub[0] = 33;
    printf("first differs: equal %d, prefix %d\n", RtlEqualSid(&s, &t), RtlEqualPrefixSid(&s, &t));
    t.revision = 2;
    printf("revision 2 valid: %d\n", RtlValidSid(&t));
    t = s;
    t.count = 16;
    printf("16 sub-authorities valid: %d\n", RtlValidSid(&t));

    PSID a = NULL;
    printf("allocate: %lx\n", RtlAllocateAndInitializeSid(&nt, 5, 21, 400, 500, 600, 1100, 0, 0, 0, &a));
    WCHAR buf[64];
    UNICODE_STRING u = {0, sizeof buf, buf};
    printf("string: %lx", RtlConvertSidToUnicodeString(&u, a, FALSE));
    printf(" %.*ls (%u of %u)\n", u.Length / 2, u.Buffer, u.Length, u.MaximumLength);
    u.MaximumLength = u.Length;
    printf("string without a NUL's room: %lx\n", RtlConvertSidToUnicodeString(&u, a, FALSE));
    memset(&u, 0, sizeof u);
    printf("string allocated: %lx", RtlConvertSidToUnicodeString(&u, a, TRUE));
    printf(" %.*ls\n", u.Length / 2, u.Buffer);
    RtlFreeUnicodeString(&u);
    printf("free returns NULL: %d\n", RtlFreeSid(a) == NULL);
    printf("allocate nine: %lx\n", RtlAllocateAndInitializeSid(&nt, 9, 21, 400, 500, 600, 1100, 0, 0, 0, &a));

    UNICODE_STRING name = {24, 26, (WCHAR *)L"MinwineProbe"};
    BYTE service[32];
    ULONG n = 0;
    printf("service size: %lx", RtlCreateServiceSid(&name, NULL, &n));
    printf(" %lu\n", n);
    printf("service: %lx", RtlCreateServiceSid(&name, service, &n));
    RtlConvertSidToUnicodeString(&u, service, TRUE);
    printf(" %.*ls\n", u.Length / 2, u.Buffer);
    RtlFreeUnicodeString(&u);
}

static void luids_and_masks(void) {
    FN(void, RtlCopyLuid, LUID *, const LUID *);
    FN(BOOLEAN, RtlEqualLuid, const LUID *, const LUID *);
    FN(void, RtlCopyLuidAndAttributesArray, ULONG, const LUID_AND_ATTRIBUTES *, LUID_AND_ATTRIBUTES *);
    FN(void, RtlMapGenericMask, ACCESS_MASK *, const GENERIC_MAPPING *);
    FN(BOOLEAN, RtlAreAllAccessesGranted, ACCESS_MASK, ACCESS_MASK);
    FN(BOOLEAN, RtlAreAnyAccessesGranted, ACCESS_MASK, ACCESS_MASK);
    LUID a = {20, 1}, b = {0, 0};
    printf("luid equal: %d", RtlEqualLuid(&a, &b));
    RtlCopyLuid(&b, &a);
    printf(" %d\n", RtlEqualLuid(&a, &b));
    LUID_AND_ATTRIBUTES from[2] = {{{1, 2}, 3}, {{4, 5}, 6}}, to[2];
    memset(to, 0, sizeof to);
    RtlCopyLuidAndAttributesArray(2, from, to);
    printf("luids: %lu %ld %lu %lu %ld %lu\n", to[0].Luid.LowPart, to[0].Luid.HighPart, to[0].Attributes,
           to[1].Luid.LowPart, to[1].Luid.HighPart, to[1].Attributes);
    GENERIC_MAPPING m = {1, 2, 4, 0xF};
    ACCESS_MASK masks[] = {GENERIC_READ, GENERIC_WRITE | 0x100, GENERIC_EXECUTE, GENERIC_ALL, 0x20000};
    for (int i = 0; i < 5; i++) {
        RtlMapGenericMask(&masks[i], &m);
        printf("mapped: %lx\n", masks[i]);
    }
    printf("all: %d %d %d, any: %d %d %d\n", RtlAreAllAccessesGranted(7, 3), RtlAreAllAccessesGranted(5, 3),
           RtlAreAllAccessesGranted(0, 0), RtlAreAnyAccessesGranted(5, 3), RtlAreAnyAccessesGranted(4, 3),
           RtlAreAnyAccessesGranted(7, 0));
}

static void acls(void) {
    FN(ST, RtlCreateAcl, ACL *, ULONG, ULONG);
    FN(BOOLEAN, RtlValidAcl, ACL *);
    FN(ST, RtlAddAccessAllowedAce, ACL *, ULONG, ACCESS_MASK, PSID);
    FN(ST, RtlAddAccessAllowedAceEx, ACL *, ULONG, ULONG, ACCESS_MASK, PSID);
    FN(ST, RtlAddAccessDeniedAce, ACL *, ULONG, ACCESS_MASK, PSID);
    FN(ST, RtlAddAccessDeniedAceEx, ACL *, ULONG, ULONG, ACCESS_MASK, PSID);
    FN(ST, RtlAddAuditAccessAce, ACL *, ULONG, ACCESS_MASK, PSID, BOOLEAN, BOOLEAN);
    FN(ST, RtlAddAuditAccessAceEx, ACL *, ULONG, ULONG, ACCESS_MASK, PSID, BOOLEAN, BOOLEAN);
    FN(ST, RtlAddAce, ACL *, ULONG, ULONG, void *, ULONG);
    FN(ST, RtlDeleteAce, ACL *, ULONG);
    FN(ST, RtlGetAce, ACL *, ULONG, void **);
    FN(BOOLEAN, RtlFirstFreeAce, ACL *, void **);
    FN(ST, RtlQueryInformationAcl, ACL *, void *, ULONG, ULONG);
    _Alignas(8) BYTE buf[512];
    ACL *acl = (ACL *)buf;
    AnySid world = sid_of(1, 1, 0, 0, 0), user = sid_of(5, 3, 21, 7, 9);
    memset(buf, 0, sizeof buf);
    printf("create: %lx %lx %lx\n", RtlCreateAcl(acl, 4, 2), RtlCreateAcl(acl, 64, 9), RtlCreateAcl(acl, 512, 2));
    show("empty", buf, 8);
    printf("allowed: %lx\n", RtlAddAccessAllowedAce(acl, 2, 0x1234, &world));
    printf("allowed ex: %lx\n", RtlAddAccessAllowedAceEx(acl, 2, 3, 0x10, &user));
    printf("denied: %lx\n", RtlAddAccessDeniedAce(acl, 2, 0x20, &world));
    printf("denied ex: %lx\n", RtlAddAccessDeniedAceEx(acl, 2, 9, 0x40, &user));
    printf("audit: %lx\n", RtlAddAuditAccessAce(acl, 2, 0x80, &world, TRUE, FALSE));
    printf("audit ex: %lx\n", RtlAddAuditAccessAceEx(acl, 2, 2, 0x80, &world, TRUE, TRUE));
    printf("valid %d, revision %u, count %u\n", RtlValidAcl(acl), acl->AclRevision, acl->AceCount);
    for (ULONG i = 0; i < acl->AceCount; i++) {
        ACE_HEADER *h = NULL;
        printf("get %lu: %lx", i, RtlGetAce(acl, i, (void **)&h));
        show("", h, h->AceSize);
    }
    void *free_ = NULL;
    printf("get past: %lx\n", RtlGetAce(acl, acl->AceCount, &free_));
    int first = RtlFirstFreeAce(acl, &free_);
    printf("first free: %d %d\n", first, (int)((BYTE *)free_ - buf));
    DWORD info[3] = {0};
    printf("size: %lx", RtlQueryInformationAcl(acl, info, sizeof info, 2));
    printf(" %lu %lu %lu\n", info[0], info[1], info[2]);
    printf("revision: %lx", RtlQueryInformationAcl(acl, info, 4, 1));
    printf(" %lu\n", info[0]);
    printf("delete: %lx %lx\n", RtlDeleteAce(acl, 1), RtlDeleteAce(acl, 9));
    ACE_HEADER *h = NULL;
    RtlGetAce(acl, 1, (void **)&h);
    printf("then: count %u, entry 1 type %u\n", acl->AceCount, h->AceType);
    BYTE list[20] = {1, 0, 20, 0, 5, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1};
    printf("add at end: %lx\n", RtlAddAce(acl, 2, MAXDWORD, list, 20));
    RtlGetAce(acl, acl->AceCount - 1, (void **)&h);
    printf("then: count %u, last type %u, valid %d\n", acl->AceCount, h->AceType, RtlValidAcl(acl));
    printf("small: %lx", RtlCreateAcl(acl, 28, 2));
    printf(" %lx", RtlAddAccessAllowedAce(acl, 2, 1, &world));
    printf(" %lx\n", RtlAddAccessAllowedAce(acl, 2, 1, &world));
    first = RtlFirstFreeAce(acl, &free_);
    printf("full: %d %d\n", first, free_ ? (int)((BYTE *)free_ - buf) : -1);
}

int main(void) {
    sids();
    luids_and_masks();
    acls();
    return 0;
}
