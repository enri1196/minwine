// level: crt
//
// M11, D1273, self-checking (D49, oracle = no): the SID and ACL functions of
// ntdll that Wine lacks or answers differently, by phnt's and Learn's
// contracts and what Windows gave (runs 51923981536, D1401, and 52106714478,
// D1417). "observe" lines are what those runs left open.
#include "m11_b_p02.h"

#define IS(call, want) ((call) == (want))

static void sids(void) {
    typedef ST(__cdecl * init_ex_t)(PSID, void *, UCHAR, ...);
    init_ex_t RtlInitializeSidEx = (init_ex_t)(void *)proc_of("RtlInitializeSidEx");
    FN(BOOLEAN, RtlEqualSid, PSID, PSID);
    FN(BOOLEAN, RtlValidSid, PSID);
    FN(ULONG, RtlLengthRequiredSid, ULONG);
    FN(ST, RtlAllocateAndInitializeSidEx, void *, UCHAR, DWORD *, PSID *);
    FN(void *, RtlFreeSid, PSID);
    FN(ST, RtlCopySidAndAttributesArray, ULONG, SID_AND_ATTRIBUTES *, ULONG, SID_AND_ATTRIBUTES *, PSID, PSID *, ULONG *);
    FN(ST, RtlLengthSidAsUnicodeString, PSID, ULONG *);
    FN(ST, RtlConvertSidToUnicodeString, UNICODE_STRING *, PSID, BOOLEAN);
    FN(ST, RtlCreateServiceSid, UNICODE_STRING *, PSID, ULONG *);
    FN(ST, RtlCreateVirtualAccountSid, UNICODE_STRING *, ULONG, PSID, ULONG *);
    SID_IDENTIFIER_AUTHORITY nt = {{0, 0, 0, 0, 0, 5}};
    AnySid s, want = sid_of(5, 5, 21, 1, 2);
    want.sub[3] = 3;
    want.sub[4] = 1001;
    memset(&s, 0xCC, sizeof s);
    check("initialize-ex", IS(RtlInitializeSidEx(&s, &nt, 5, 21, 1, 2, 3, 1001), OK) && RtlEqualSid(&s, &want));
    check("initialize-ex-bounds", s.sub[5] == 0xCCCCCCCC);
    check("initialize-ex-one", IS(RtlInitializeSidEx(&s, &nt, 1, 18), OK) && s.count == 1 && s.sub[0] == 18);
    check("initialize-ex-16", IS(RtlInitializeSidEx(&s, &nt, 16), E_PARAM));
    check("valid-null", !RtlValidSid(NULL));
    check("required-overflow", RtlLengthRequiredSid(0x3FFFFFF8) == 0xFFFFFFFF);
    DWORD subs[16] = {21, 1, 2, 3, 1001};
    PSID p = NULL;
    check("allocate-ex", IS(RtlAllocateAndInitializeSidEx(&nt, 5, subs, &p), OK) && RtlEqualSid(p, &want));
    check("free", RtlFreeSid(p) == NULL);
    check("allocate-ex-15", IS(RtlAllocateAndInitializeSidEx(&nt, 15, subs, &p), OK) && GetLengthSid(p) == 68);
    RtlFreeSid(p);
    check("allocate-ex-16", IS(RtlAllocateAndInitializeSidEx(&nt, 16, subs, &p), E_PARAM));
    // The low four bits of the revision are what counts, but in a string.
    AnySid high_bits = want;
    high_bits.revision = 0xF1;
    check("valid-low-bits", RtlValidSid(&high_bits) && IsValidSid(&high_bits));
    UNICODE_STRING none = {0};
    check("string-low-bits", IS(RtlConvertSidToUnicodeString(&none, &high_bits, TRUE), E_SID));
    high_bits.revision = 0x10;
    check("valid-low-bits-not", !RtlValidSid(&high_bits) && !IsValidSid(&high_bits));

    AnySid world = sid_of(1, 1, 0, 0, 0);
    SID_AND_ATTRIBUTES from[2] = {{&world, 7}, {&want, 9}}, to[2];
    BYTE area[64];
    PSID rest = NULL;
    ULONG left = 77;
    check("array", IS(RtlCopySidAndAttributesArray(2, from, 64, to, area, &rest, &left), OK) && left == 64 - 12 - 28 &&
                       rest == area + 40 && to[0].Sid == area && to[1].Sid == area + 12 && to[1].Attributes == 9 &&
                       RtlEqualSid(to[1].Sid, &want));
    left = 77;
    rest = NULL;
    to[0].Attributes = 0;
    check("array-short", IS(RtlCopySidAndAttributesArray(2, from, 39, to, area, &rest, &left), E_SMALL) && left == 77 &&
                             !rest && to[0].Attributes == 7);

    ULONG n = 0;
    check("string-length", IS(RtlLengthSidAsUnicodeString(&want, &n), OK) && n == 28 + 22 * 5);
    AnySid high = world;
    high.authority[1] = 1;
    check("string-length-high", IS(RtlLengthSidAsUnicodeString(&high, &n), OK) && n == 36 + 22);
    AnySid bad = world;
    bad.revision = 2;
    UNICODE_STRING u = {0};
    check("string-bad", IS(RtlConvertSidToUnicodeString(&u, &bad, TRUE), E_SID));
    observe("string-length-bad", RtlLengthSidAsUnicodeString(&bad, &n));

    UNICODE_STRING upper = {8, 8, (WCHAR *)L"ABCD"}, lower = {8, 8, (WCHAR *)L"abcd"};
    BYTE a[32], b[32];
    n = 32;
    ULONG m = 32;
    check("service-case", IS(RtlCreateServiceSid(&upper, a, &n), OK) && IS(RtlCreateServiceSid(&lower, b, &m), OK) &&
                              n == 32 && RtlEqualSid(a, b) && ((AnySid *)a)->sub[0] == 80);
    check("virtual-80", IS(RtlCreateVirtualAccountSid(&lower, 80, b, &m), OK) && RtlEqualSid(a, b));
    check("virtual-111", IS(RtlCreateVirtualAccountSid(&lower, 111, b, &m), OK) && ((AnySid *)b)->sub[0] == 111 &&
                             !memcmp(a + 12, b + 12, 20));
    check("virtual-79", IS(RtlCreateVirtualAccountSid(&lower, 79, b, &m), E_PARAM));
    check("virtual-112", IS(RtlCreateVirtualAccountSid(&lower, 112, b, &m), E_PARAM));
    m = 31;
    check("virtual-short", IS(RtlCreateVirtualAccountSid(&lower, 80, b, &m), E_SMALL) && m == 32);
}

static void levels(void) {
    FN(ST, RtlSidDominates, PSID, PSID, BOOLEAN *);
    FN(ST, RtlSidEqualLevel, PSID, PSID, BOOLEAN *);
    FN(ST, RtlSidIsHigherLevel, PSID, PSID, BOOLEAN *);
    FN(ST, RtlSidDominatesForTrust, PSID, PSID, BOOLEAN *);
    FN(BOOLEAN, RtlIsElevatedRid, SID_AND_ATTRIBUTES *);
    AnySid low = sid_of(16, 1, 0x1000, 0, 0), medium = sid_of(16, 1, 0x2000, 0, 0), world = sid_of(1, 1, 0, 0, 0);
    BOOLEAN r = 9;
    check("dominates", IS(RtlSidDominates(&medium, &low, &r), OK) && r == 1);
    check("dominates-itself", IS(RtlSidDominates(&low, &low, &r), OK) && r == 1);
    check("dominated", IS(RtlSidDominates(&low, &medium, &r), OK) && r == 0);
    r = 9;
    check("dominates-other", IS(RtlSidDominates(&world, &medium, &r), E_PARAM) && r == 0);
    check("equal-level", IS(RtlSidEqualLevel(&low, &low, &r), OK) && r == 1);
    check("unequal-level", IS(RtlSidEqualLevel(&low, &medium, &r), OK) && r == 0);
    check("higher", IS(RtlSidIsHigherLevel(&medium, &low, &r), OK) && r == 1);
    check("not-higher", IS(RtlSidIsHigherLevel(&medium, &medium, &r), OK) && r == 0);
    AnySid light = sid_of(19, 2, 512, 4096, 0), full = sid_of(19, 2, 1024, 8192, 0);
    check("trust", IS(RtlSidDominatesForTrust(&full, &light, &r), OK) && r == 1);
    check("trust-less", IS(RtlSidDominatesForTrust(&light, &full, &r), OK) && r == 0);
    check("trust-none", IS(RtlSidDominatesForTrust(&light, NULL, &r), OK) && r == 1);
    check("trust-both-none", IS(RtlSidDominatesForTrust(NULL, NULL, &r), OK) && r == 1);
    r = 9;
    check("trust-other", IS(RtlSidDominatesForTrust(&world, NULL, &r), E_PARAM) && r == 0);
    AnySid admins = sid_of(5, 2, 32, 544, 0), users = sid_of(5, 2, 32, 545, 0), service = sid_of(5, 2, 80, 544, 0);
    SID_AND_ATTRIBUTES e = {&admins, 7}, deny = {&admins, 0x10}, label = {&admins, 0x20}, u = {&users, 7},
                       s = {&service, 7};
    check("elevated", RtlIsElevatedRid(&e));
    static const DWORD listed[] = {498, 512, 516, 517, 518, 519, 520, 521, 544, 547, 548, 549, 550, 551, 553, 554, 556, 569};
    int wrong = 0;
    // Outside of 480 to 600 Windows finds others (run 52106714478); which is
    // not known.
    for (DWORD rid = 480, at = 0; rid <= 600; rid++) {
        AnySid sid = sid_of(5, 2, 32, rid, 0);
        SID_AND_ATTRIBUTES a = {&sid, 4};
        int want = at < 18 && listed[at] == rid;
        at += want;
        wrong += !!RtlIsElevatedRid(&a) != want;
    }
    check("elevated-rids", wrong == 0);
    check("elevated-not", !RtlIsElevatedRid(NULL) && !RtlIsElevatedRid(&deny) && !RtlIsElevatedRid(&label) &&
                              !RtlIsElevatedRid(&u) && !RtlIsElevatedRid(&s));
}

static void hashes(void) {
    typedef struct {
        DWORD count;
        SID_AND_ATTRIBUTES *entries;
        ULONG_PTR hash[32];
    } Hash;
    FN(ST, RtlSidHashInitialize, SID_AND_ATTRIBUTES *, ULONG, Hash *);
    FN(SID_AND_ATTRIBUTES *, RtlSidHashLookup, Hash *, PSID);
    static AnySid sids[80];
    static SID_AND_ATTRIBUTES entries[80];
    for (int i = 0; i < 80; i++) {
        sids[i] = sid_of(5, 2, 32, 1000 + 7 * i, 0);
        entries[i].Sid = &sids[i];
    }
    Hash h;
    memset(&h, 0xCC, sizeof h);
    check("hash", IS(RtlSidHashInitialize(entries, 80, &h), OK) && h.count == 80 && h.entries == entries);
    int found = 0;
    for (int i = 0; i < 80; i++) {
        AnySid copy = sids[i];
        found += RtlSidHashLookup(&h, &copy) == &entries[i];
    }
    check("hash-finds-all", found == 80);
    AnySid other = sid_of(5, 2, 32, 1001, 0), short_ = sid_of(5, 1, 32, 0, 0);
    check("hash-misses", !RtlSidHashLookup(&h, &other) && !RtlSidHashLookup(&h, &short_));
    check("hash-null", !RtlSidHashLookup(NULL, &other) && !RtlSidHashLookup(&h, NULL));
    check("hash-empty", IS(RtlSidHashInitialize(NULL, 0, &h), OK) && h.count == 0 && !RtlSidHashLookup(&h, &sids[0]));
    AnySid admins = sid_of(5, 2, 32, 544, 0);
    SID_AND_ATTRIBUTES one = {&admins, 7};
    RtlSidHashInitialize(&one, 1, &h);
    // By the low and the high four bits of 0x20.
    int words = 0;
    for (int i = 0; i < 32; i++) words += h.hash[i] != 0;
    check("hash-words-of-0x20", words == 2 && h.hash[0] == 1 && h.hash[18] == 1);
}

static void acls(void) {
    FN(ST, RtlCreateAcl, ACL *, ULONG, ULONG);
    FN(BOOLEAN, RtlValidAcl, ACL *);
    FN(ST, RtlAddAccessAllowedAceEx, ACL *, ULONG, ULONG, ACCESS_MASK, PSID);
    FN(ST, RtlAddAccessDeniedAceEx, ACL *, ULONG, ULONG, ACCESS_MASK, PSID);
    FN(ST, RtlAddAuditAccessAceEx, ACL *, ULONG, ULONG, ACCESS_MASK, PSID, BOOLEAN, BOOLEAN);
    FN(ST, RtlAddAccessAllowedObjectAce, ACL *, ULONG, ULONG, ACCESS_MASK, GUID *, GUID *, PSID);
    FN(ST, RtlAddCompoundAce, ACL *, ULONG, UCHAR, ACCESS_MASK, PSID, PSID);
    FN(ST, RtlAddMandatoryAce, ACL *, ULONG, ULONG, PSID, UCHAR, ACCESS_MASK);
    FN(ST, RtlAddAccessFilterAce, ACL *, ULONG, ULONG, PSID, UCHAR, ACCESS_MASK, void *, USHORT);
    FN(ST, RtlAddResourceAttributeAce, ACL *, ULONG, ULONG, ULONG, PSID, void *, ULONG *);
    FN(ST, RtlAddAce, ACL *, ULONG, ULONG, void *, ULONG);
    FN(ST, RtlGetAce, ACL *, ULONG, void **);
    FN(ST, RtlDeleteAce, ACL *, ULONG);
    FN(BYTE *, RtlFindAceByType, ACL *, UCHAR, ULONG *);
    FN(ST, RtlQueryInformationAcl, ACL *, void *, ULONG, ULONG);
    FN(ST, RtlSetInformationAcl, ACL *, void *, ULONG, ULONG);
    _Alignas(8) BYTE buf[512];
    ACL *acl = (ACL *)buf;
    AnySid world = sid_of(1, 1, 0, 0, 0), user = sid_of(5, 3, 21, 7, 9), label = sid_of(16, 1, 0x1000, 0, 0), bad = world;
    bad.count = 16;
    GUID g = {0x11111111, 1, 1, {1}};
    memset(buf, 0, sizeof buf);
    // One rule for ntdll and the Win32 form: down to a multiple of 4.
    check("size-rounded", IS(RtlCreateAcl(acl, 63, 2), OK) && acl->AclSize == 60 && RtlValidAcl(acl));
    memset(buf, 0, sizeof buf);
    check("size-rounded-win32", InitializeAcl(acl, 63, 2) && acl->AclSize == 60 && RtlValidAcl(acl));
    static ACL large[8192];
    check("size-most", IS(RtlCreateAcl(large, 65532, 2), OK) && RtlValidAcl(large) &&
                           IS(RtlCreateAcl(large, 65533, 2), E_PARAM) && !InitializeAcl(large, 65533, 2));
    RtlCreateAcl(acl, 512, 2);
    check("bad-sid", IS(RtlAddAccessAllowedAceEx(acl, 2, 0, 1, &bad), E_SID));
    check("bad-flags", IS(RtlAddAccessDeniedAceEx(acl, 2, 0x40, 1, &world), E_PARAM));
    check("bad-revision", IS(RtlAddAccessAllowedAceEx(acl, 5, 0, 1, &world), E_REVISION));
    check("object-revision", IS(RtlAddAccessAllowedObjectAce(acl, 2, 0, 1, &g, NULL, &world), E_REVISION));
    check("audit-flags", IS(RtlAddAuditAccessAceEx(acl, 2, 0x40, 1, &world, FALSE, TRUE), OK) && buf[9] == 0xC0);
    check("compound-revision", IS(RtlAddCompoundAce(acl, 2, 1, 1, &world, &user), E_REVISION));
    check("compound", IS(RtlAddCompoundAce(acl, 3, 1, 0x55, &world, &user), OK) && acl->AclRevision == 3);
    BYTE *ace = NULL;
    RtlGetAce(acl, 1, (void **)&ace);
    check("compound-layout", ace[0] == 4 && *(WORD *)(ace + 2) == 44 && *(DWORD *)(ace + 4) == 0x55 &&
                                 *(WORD *)(ace + 8) == 1 && !memcmp(ace + 12, &world, 12) &&
                                 !memcmp(ace + 24, &user, 20));
    check("mandatory", IS(RtlAddMandatoryAce(acl, 2, 0, &label, 0x11, 1), OK));
    check("mandatory-type", IS(RtlAddMandatoryAce(acl, 2, 0, &label, 0x10, 1), E_PARAM));
    check("mandatory-mask", IS(RtlAddMandatoryAce(acl, 2, 0, &label, 0x11, 8), E_PARAM));
    check("mandatory-no-sid", IS(RtlAddMandatoryAce(acl, 2, 0, (PSID)1, 0x10, 1), E_PARAM));
    check("mandatory-sid", IS(RtlAddMandatoryAce(acl, 2, 0, &world, 0x11, 1), E_PARAM));
    // A condition is needed, whatever it is, and no flag but the inheritance ones.
    static const struct {
        ULONG flags;
        ACCESS_MASK mask;
        const char *condition;
        USHORT length;
    } filters[] = {{0x40, 3, "artxabcd", 8},          {0, 3, "artxabcd", 8}, {0x40, 3, NULL, 0}, {0, 3, NULL, 0}, {0, 0, NULL, 0},
                   {0, 3, "artx\xF8\2\0\0\0a\0\x87", 12}, {0x40, 3, "artx\xF8\2\0\0\0a\0\x87", 12}};
    for (int i = 0; i < 7; i++) {
        char what[32];
        ST st = RtlAddAccessFilterAce(acl, 2, filters[i].flags, &world, 0x15, filters[i].mask, (void *)filters[i].condition,
                                      filters[i].length);
        sprintf(what, "filter-%d", i);
        check(what, st == (i == 1 || i == 5 ? OK : E_PARAM));
        if (st != OK) continue;
        RtlGetAce(acl, 3, (void **)&ace);
        check("filter-layout", acl->AceCount == 4 && ace[0] == 0x15 && ace[1] == filters[i].flags &&
                                   *(WORD *)(ace + 2) == 20 + filters[i].length &&
                                   (!filters[i].length || !memcmp(ace + 20, filters[i].condition, filters[i].length)));
        RtlDeleteAce(acl, 3);
    }
    check("filter-mask", IS(RtlAddAccessFilterAce(acl, 2, 0, &world, 0x15, 0x01000000, NULL, 0), E_PARAM));

    // One claim of two strings.
    const WCHAR *strings[2] = {L"ab", L"c"};
    struct {
        const WCHAR *name;
        WORD type, reserved;
        DWORD flags, count;
        const void *values;
    } attribute = {L"Tag", 3, 0, 0, 2, strings};
    struct {
        WORD version, reserved;
        DWORD count;
        void *attribute;
    } info = {1, 0, 1, &attribute};
    ULONG used = 0;
    check("claim", IS(RtlAddResourceAttributeAce(acl, 2, 0, 0, &world, &info, &used), OK));
    check("claim-place", acl->AceCount == 4);
    RtlGetAce(acl, 3, (void **)&ace);
    BYTE *c = ace + 20;
    DWORD *w = (DWORD *)c;
    check("claim-layout", ace[0] == 0x12 && *(WORD *)(c + 4) == 3 && w[3] == 2 && !wcscmp((WCHAR *)(c + w[0]), L"Tag") &&
                              !wcscmp((WCHAR *)(c + w[4]), L"ab") && !wcscmp((WCHAR *)(c + w[5]), L"c"));
    DWORD size[3];
    RtlQueryInformationAcl(acl, size, 12, 2);
    check("claim-length", used == size[1]);
    check("claim-sid", IS(RtlAddResourceAttributeAce(acl, 2, 0, 0, &user, &info, &used), E_PARAM));
    check("claim-mask", IS(RtlAddResourceAttributeAce(acl, 2, 0, 1, &world, &info, &used), E_PARAM));
    info.version = 2;
    check("claim-version", IS(RtlAddResourceAttributeAce(acl, 2, 0, 0, &world, &info, &used), E_PARAM));
    info.version = 1;
    // A binary's name: no entry.
    struct {
        ULONG64 version;
        const WCHAR *name;
    } fqbn = {1, L"O=MINWINE\\PROBE\\PROBE.EXE"};
    attribute.type = 4;
    attribute.count = 1;
    attribute.values = &fqbn;
    BYTE kept[512];
    memcpy(kept, buf, sizeof buf);
    check("claim-fqbn", IS(RtlAddResourceAttributeAce(acl, 2, 0, 0, &world, &info, &used), E_PARAM) && acl->AceCount == 4);
    memcpy(buf, kept, sizeof buf);
    attribute.type = 3;
    attribute.count = 2;
    attribute.values = strings;
    check("valid", RtlValidAcl(acl) && acl->AceCount == 4);

    ULONG at = 0;
    BYTE *found = RtlFindAceByType(acl, 0x11, &at);
    // On x64 Windows found neither, and left the index (run 52106714478): why
    // is not known, as on x86 it does.
    if (sizeof(void *) == 8) {
        observe("find", found ? found - buf : 0);
        observe("find-index", at);
    } else {
        check("find", found && found[0] == 0x11 && at == 2);
    }
    at = 3;
    check("find-from", !RtlFindAceByType(acl, 0x11, &at));
    at = 2;
    found = RtlFindAceByType(acl, 0x11, &at);
    if (sizeof(void *) == 8) {
        observe("find-inclusive", found ? found - buf : 0);
        observe("find-inclusive-index", at);
    } else {
        check("find-inclusive", found && at == 2);
    }

    check("query-short", IS(RtlQueryInformationAcl(acl, size, 11, 2), E_SMALL) &&
                             IS(RtlQueryInformationAcl(acl, size, 3, 1), E_SMALL));
    check("query-class", IS(RtlQueryInformationAcl(acl, size, 12, 3), E_INFO_CLASS));
    size[0] = 4;
    check("set-revision", IS(RtlSetInformationAcl(acl, size, 4, 1), OK) && acl->AclRevision == 4);
    size[0] = 5;
    check("set-bad-revision", IS(RtlSetInformationAcl(acl, size, 4, 1), OK) && acl->AclRevision == 5);
    acl->AclRevision = 4;
    BYTE list[20] = {1, 0, 20, 0, 5, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1};
    check("add-malformed", IS(RtlAddAce(acl, 2, 0, list, 19), E_PARAM));
    check("delete", IS(RtlDeleteAce(acl, 3), OK) && acl->AceCount == 3 && c[0] == 0 && c[5] == 0);

    RtlCreateAcl(acl, 28, 2);
    used = 0;
    check("no-room-claim", IS(RtlAddResourceAttributeAce(acl, 2, 0, 0, &world, &info, &used), E_SPACE) && used == 0x48);
    RtlAddAccessAllowedAceEx(acl, 2, 0, 1, &world);
    check("no-room", IS(RtlAddAccessAllowedAceEx(acl, 2, 0, 1, &world), E_SPACE));
    check("no-room-add", IS(RtlAddAce(acl, 2, 0, list, 20), E_SMALL));
    acl->AceCount = 2;
    check("invalid", !RtlValidAcl(acl) && IS(RtlQueryInformationAcl(acl, size, 12, 2), E_PARAM));
    check("invalid-append", IS(RtlAddAccessAllowedAceEx(acl, 2, 0, 1, &world), E_ACL));
}

/// Object entries, which the oracle does not implement, and entries added in
/// the middle, which it puts at the end.
static void object_aces(void) {
    FN(ST, RtlAddAccessAllowedObjectAce, ACL *, ULONG, ULONG, ACCESS_MASK, GUID *, GUID *, PSID);
    FN(ST, RtlAddAccessDeniedObjectAce, ACL *, ULONG, ULONG, ACCESS_MASK, GUID *, GUID *, PSID);
    FN(ST, RtlAddAuditAccessObjectAce, ACL *, ULONG, ULONG, ACCESS_MASK, GUID *, GUID *, PSID, BOOLEAN, BOOLEAN);
    FN(ST, RtlAddAce, ACL *, ULONG, ULONG, void *, ULONG);
    _Alignas(8) BYTE buf[512];
    ACL *acl = (ACL *)buf;
    AnySid world = sid_of(1, 1, 0, 0, 0), user = sid_of(5, 3, 21, 7, 9);
    GUID g1 = {0x11111111, 1, 1, {1}}, g2 = {0x22222222, 2, 2, {2}};
    BYTE *e = buf + 8;
    InitializeAcl(acl, sizeof buf, 4);
    check("object-allowed", IS(RtlAddAccessAllowedObjectAce(acl, 4, 3, 1, &g1, NULL, &world), OK) && e[0] == 5 &&
                                e[1] == 3 && *(WORD *)(e + 2) == 40 && *(DWORD *)(e + 8) == 1 &&
                                !memcmp(e + 12, &g1, 16) && EqualSid(e + 28, &world));
    e += 40;
    check("object-denied", IS(RtlAddAccessDeniedObjectAce(acl, 4, 0, 2, NULL, &g2, &world), OK) && e[0] == 6 &&
                               *(DWORD *)(e + 8) == 2 && !memcmp(e + 12, &g2, 16) && EqualSid(e + 28, &world));
    e += 40;
    check("object-audit", IS(RtlAddAuditAccessObjectAce(acl, 4, 0, 4, &g1, &g2, &user, FALSE, TRUE), OK) && e[0] == 7 &&
                              e[1] == 0x80 && *(WORD *)(e + 2) == 64 && *(DWORD *)(e + 8) == 3 &&
                              !memcmp(e + 12, &g1, 16) && !memcmp(e + 28, &g2, 16) && EqualSid(e + 44, &user));
    e += 64;
    check("object-no-guids", IS(RtlAddAccessAllowedObjectAce(acl, 2, 0, 1, NULL, NULL, &world), OK) && e[0] == 0 &&
                                 *(WORD *)(e + 2) == 20 && valid_acl(acl));
    BYTE list[20] = {1, 0, 20, 0, 5, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1};
    check("add-first", IS(RtlAddAce(acl, 4, 0, list, 20), OK) && acl->AceCount == 5 && buf[8] == 1 && buf[28] == 5 &&
                           valid_acl(acl));
    check("add-second", IS(RtlAddAce(acl, 4, 1, list, 20), OK) && buf[28] == 1 && buf[48] == 5 && valid_acl(acl));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    object_aces();
    sids();
    levels();
    hashes();
    acls();
    return fails != 0;
}
