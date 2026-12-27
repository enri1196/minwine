// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: advapi32
//
// Observation only (M11): what ntdll and advapi32 do with access lists, access
// checks and tokens where D1273, D1274, D1281, D1282 and D1300 infer, or know
// it from Wine alone. It checks nothing and changes only tokens and lists of
// its own. It names well-known accounts only, never the runner's.
//
// The questions, the ones a wrong answer hurts most first:
//   check       access checks: a short or missing privilege set, no access
//               asked, generic rights, no DACL, orders, owner's rights
//   conditions  entries with conditions, for objects, and integrity labels
//   entries     what SetEntriesInAcl merges and in which order it puts entries;
//               GetExplicitEntriesFromAcl
//   mandatory   RtlAddMandatoryAce's argument order and the entry it writes
//   filter      restricted tokens: which rights a write-restricted one checks
//               twice, no restricting SID left, what a filter leaves
//   linked      the linked token and elevation of an ordinary token; short
//               buffers of token classes
//   sidhash     RtlSidHashInitialize's words and what a lookup answers
//   lists       sizes and revisions of lists; conditions' text and errors
//   rids        RtlIsElevatedRid, RtlTestProtectedAccess
//   providers   what the CryptoAPI providers say of themselves: their
//               algorithms with sizes and long names, name, version, steps
//   provider-keys  short RSA keys; the salt of a 40-bit RC2 and RC4 key
//   services    which service types EnumServicesStatusEx takes
#include "m11_waves.h"
#include <aclapi.h>
#include <sddl.h>
#include <wincrypt.h>

typedef LONG ST;

static PSECURITY_DESCRIPTOR from(const char *sddl) {
    PSECURITY_DESCRIPTOR sd = NULL;
    SetLastError(12345);
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorA(sddl, 1, &sd, NULL))
        printf("(no descriptor of %s, error %lu) ", sddl, GetLastError());
    return sd;
}
static void put_acl(const char *name, PACL acl, SECURITY_INFORMATION what) {
    SECURITY_DESCRIPTOR sd;
    char *text = NULL;
    InitializeSecurityDescriptor(&sd, 1);
    if (what == DACL_SECURITY_INFORMATION)
        SetSecurityDescriptorDacl(&sd, TRUE, acl, FALSE);
    else
        SetSecurityDescriptorSacl(&sd, TRUE, acl, FALSE);
    if (ConvertSecurityDescriptorToStringSecurityDescriptorA(&sd, 1, what, &text, NULL))
        printf("%s: %s\n", name, text);
    else
        printf("%s: no text, error %lu\n", name, GetLastError());
    LocalFree(text);
}

static GENERIC_MAPPING map = {0x1, 0x2, 0x4, 0x1F00FF};

/// The process's token for impersonation.
static HANDLE own(void) {
    HANDLE p = NULL, t = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &p);
    DuplicateTokenEx(p, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenImpersonation, &t);
    CloseHandle(p);
    return t;
}
static void ask(const char *name, HANDLE t, const char *sddl, DWORD wanted) {
    PSECURITY_DESCRIPTOR sd = from(sddl);
    PRIVILEGE_SET set;
    DWORD n = sizeof set, got = 0xEEEE;
    BOOL ok = 77;
    printf("%s %s, %lx: ", name, sddl, wanted);
    if (sd) {
        P("", AccessCheck(sd, t, wanted, &map, &set, &n, &got, &ok));
        printf(", allowed %d, granted %lx", ok, got);
        LocalFree(sd);
    }
    printf("\n");
}

static void check(void) {
    HANDLE t = own();
    PSECURITY_DESCRIPTOR sd = from("O:SYG:SYD:(A;;0x3;;;WD)");
    if (!sd)
        return;
    static const DWORD sizes[] = {0, 1, 4, 8, 19, 20, 32, 100};
    for (int null = 0; null < 2; null++)
        for (int i = 0; i < COUNT(sizes); i++) {
            union {
                PRIVILEGE_SET s;
                BYTE raw[128];
            } u;
            DWORD n = sizes[i], got = 0xEEEE;
            BOOL ok = 77;
            memset(&u, 0xEE, sizeof u);
            printf("AccessCheck, %s of %lu bytes: ", null ? "no privilege set" : "a privilege set", n);
            P("", AccessCheck(sd, t, 1, &map, null ? NULL : &u.s, &n, &got, &ok));
            printf(", now %lu, allowed %d, granted %lx, set ", n, ok, got);
            put_bytes(&u, 8);
            printf("\n");
        }
    F(ST NTAPI, NtAccessCheck, (PSECURITY_DESCRIPTOR, HANDLE, ACCESS_MASK, GENERIC_MAPPING *, void *, ULONG *, ACCESS_MASK *, ST *));
    if (HAS(nt, NtAccessCheck))
        for (int null = 0; null < 2; null++)
            for (int i = 0; i < COUNT(sizes); i++) {
                BYTE raw[128];
                ULONG n = sizes[i];
                ACCESS_MASK got = 0xEEEE;
                ST ok = 77;
                memset(raw, 0xEE, sizeof raw);
                printf("NtAccessCheck, %s of %lu bytes: ", null ? "no privilege set" : "a privilege set", n);
                X("", pNtAccessCheck(sd, t, 1, &map, null ? NULL : raw, &n, &got, &ok));
                printf(", now %lu, status %lx, granted %lx\n", n, ok, got);
            }
    DWORD got, n = 32;
    BOOL ok;
    PRIVILEGE_SET set;
    PL("AccessCheck without a length", AccessCheck(sd, t, 1, &map, &set, NULL, &got, &ok));
    PL("AccessCheck without a descriptor", AccessCheck(NULL, t, 1, &map, &set, &n, &got, &ok));
    HANDLE primary = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &primary);
    PL("AccessCheck of a primary token", AccessCheck(sd, primary, 1, &map, &set, &n, &got, &ok));
    PL("AccessCheck without a token", AccessCheck(sd, NULL, 1, &map, &set, &n, &got, &ok));
    // What is asked. Everyone is in every token; SY owns, so that no right
    // comes from owning it.
    static const struct {
        const char *sd;
        DWORD wanted;
    } q[] = {{"O:SYG:SYD:(A;;0x3;;;WD)", 0},
             {"O:SYG:SYD:(A;;0x3;;;WD)", 0x3},
             {"O:SYG:SYD:(A;;0x3;;;WD)", 0x7},
             {"O:SYG:SYD:(A;;0x3;;;WD)", MAXIMUM_ALLOWED},
             {"O:SYG:SYD:(A;;0x3;;;WD)", MAXIMUM_ALLOWED | 1},
             {"O:SYG:SYD:(A;;0x3;;;WD)", MAXIMUM_ALLOWED | 4},
             {"O:SYG:SYD:(A;;0x3;;;WD)", GENERIC_READ},
             {"O:SYG:SYD:(A;;GR;;;WD)", 0x1},
             {"O:SYG:SYD:(A;;GR;;;WD)", MAXIMUM_ALLOWED},
             {"O:SYG:SYD:(A;;0x1;;;WD)(D;;0x1;;;WD)", 0x1},
             {"O:SYG:SYD:(D;;0x1;;;WD)(A;;0x3;;;WD)", 0x3},
             {"O:SYG:SYD:(D;;0x1;;;WD)(A;;0x3;;;WD)", MAXIMUM_ALLOWED},
             {"O:SYG:SYD:(A;;0x1;;;WD)(D;;0x1;;;WD)(A;;0x2;;;WD)", MAXIMUM_ALLOWED},
             {"O:SYG:SYD:(A;IO;0x3;;;WD)", 0x1},
             {"O:SYG:SYD:", 0x1},
             {"O:SYG:SYD:", MAXIMUM_ALLOWED},
             {"O:SYG:SYD:NO_ACCESS_CONTROL", 0x1},
             {"O:SYG:SYD:NO_ACCESS_CONTROL", MAXIMUM_ALLOWED},
             {"O:SYG:SY", 0x1},
             {"O:SYD:(A;;0x3;;;WD)", 0x1},
             {"D:(A;;0x3;;;WD)", 0x1},
             {"O:SYG:SYD:(A;;0x3;;;OW)", 0x1},
             {"O:WDG:WDD:", READ_CONTROL},
             {"O:WDG:WDD:(A;;0x1;;;WD)", MAXIMUM_ALLOWED},
             {"O:WDG:WDD:(A;;0x1;;;OW)", MAXIMUM_ALLOWED},
             {"O:SYG:SYD:(A;;0x3;;;PS)", 0x1},
             {"O:SYG:SYD:(A;;0x3;;;WD)", ACCESS_SYSTEM_SECURITY}};
    for (int i = 0; i < COUNT(q); i++)
        ask("own token,", t, q[i].sd, q[i].wanted);
}

static void conditions(void) {
    HANDLE t = own();
    static const char *const sd[] = {
        "O:SYG:SYD:(XA;;0x3;;;WD;(1 == 1))", // No such literal comparison, perhaps.
        "O:SYG:SYD:(XA;;0x3;;;WD;(Member_of {SID(WD)}))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(Member_of {SID(PS)}))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(!(Member_of {SID(PS)})))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(Member_of_Any {SID(PS), SID(WD)}))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(@User.minwine == 5))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(!(@User.minwine == 5)))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(Exists @User.minwine))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(Not_Exists @User.minwine))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(Exists minwine))",
        "O:SYG:SYD:(XA;;0x3;;;WD;(@User.minwine == 5 || Member_of {SID(WD)}))",
        "O:SYG:SYD:(XD;;0x1;;;WD;(@User.minwine == 5))(A;;0x3;;;WD)",
        "O:SYG:SYD:(XD;;0x1;;;WD;(Member_of {SID(WD)}))(A;;0x3;;;WD)",
        "O:SYG:SYD:(OA;;0x3;11111111-2222-3333-4444-555555555555;;WD)",
        "O:SYG:SYD:(OA;;0x3;;;WD)",
        "O:SYG:SYD:(OD;;0x1;11111111-2222-3333-4444-555555555555;;WD)(A;;0x3;;;WD)",
        "O:SYG:SYD:(A;;0x1F00FF;;;WD)S:(ML;;NW;;;SI)",
        "O:SYG:SYD:(A;;0x1F00FF;;;WD)S:(ML;;NWNRNX;;;SI)",
        "O:SYG:SYD:(A;;0x1F00FF;;;WD)S:(ML;;NW;;;LW)",
        "O:SYG:SYD:(A;;0x1F00FF;;;WD)S:(ML;IO;NW;;;SI)",
        "O:SYG:SYD:NO_ACCESS_CONTROLS:(ML;;NW;;;SI)",
        "O:WDG:WDD:(A;;0x1;;;WD)S:(ML;;NW;;;SI)",
    };
    for (int i = 0; i < COUNT(sd); i++) {
        ask("own token,", t, sd[i], MAXIMUM_ALLOWED);
        ask("own token,", t, sd[i], 0x2);
    }
    // The object's type given.
    GUID g = {0x11111111, 0x2222, 0x3333, {0x44, 0x44, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55}};
    GUID other = {0x99999999, 0, 0, {0}};
    OBJECT_TYPE_LIST list[3] = {{0, 0, &other}, {1, 0, &g}, {1, 0, &other}};
    for (int i = 13; i <= 15; i++) {
        PSECURITY_DESCRIPTOR s = from(sd[i]);
        if (!s)
            continue;
        PRIVILEGE_SET set;
        DWORD n = sizeof set, got[3] = {7, 7, 7}, st[3] = {7, 7, 7};
        BOOL ok = 7;
        DWORD one = 7;
        P("AccessCheckByType", AccessCheckByType(s, NULL, t, 0x1, list, 2, &map, &set, &n, &one, &ok));
        printf(" allowed %d granted %lx; ", ok, one);
        P("AccessCheckByTypeResultList", AccessCheckByTypeResultList(s, NULL, t, MAXIMUM_ALLOWED, list, 2, &map, &set, &n, got, st));
        printf(" granted %lx %lx, statuses %lu %lu\n", got[0], got[1], st[0], st[1]);
    }
}

static void explicit_entry(EXPLICIT_ACCESSA *e, DWORD rights, ACCESS_MODE mode, DWORD inherit, WELL_KNOWN_SID_TYPE who) {
    static BYTE sids[16][SECURITY_MAX_SID_SIZE];
    static int k;
    DWORD n = SECURITY_MAX_SID_SIZE;
    BYTE *sid = sids[k++ % 16];
    CreateWellKnownSid(who, NULL, sid, &n);
    memset(e, 0, sizeof *e);
    e->grfAccessPermissions = rights;
    e->grfAccessMode = mode;
    e->grfInheritance = inherit;
    e->Trustee.TrusteeForm = TRUSTEE_IS_SID;
    e->Trustee.ptstrName = (LPSTR)sid;
}

static void entries(void) {
    static const char *const olds[] = {"D:(A;;0x1;;;WD)", "D:(A;OICI;0x1;;;WD)", "D:(D;;0x1;;;WD)(A;;0x2;;;WD)", "D:(A;;0x1;;;SY)(A;;0x1;;;WD)(D;;0x4;;;SY)", "D:(A;ID;0x1;;;WD)", "D:(A;;0x1;;;WD)(A;;0x8;;;WD)", "D:(OA;;0x1;11111111-2222-3333-4444-555555555555;;WD)(A;ID;0x1;;;SY)", "D:"};
    static const struct {
        const char *name;
        DWORD rights;
        ACCESS_MODE mode;
        DWORD inherit;
        WELL_KNOWN_SID_TYPE who;
    } news[] = {{"grant WD 2", 2, GRANT_ACCESS, 0, WinWorldSid},   {"grant WD 2 to children", 2, GRANT_ACCESS, SUB_CONTAINERS_AND_OBJECTS_INHERIT, WinWorldSid},
                {"set WD 2", 2, SET_ACCESS, 0, WinWorldSid},       {"deny WD 1", 1, DENY_ACCESS, 0, WinWorldSid},
                {"revoke WD", 0, REVOKE_ACCESS, 0, WinWorldSid},   {"grant BA 2", 2, GRANT_ACCESS, 0, WinBuiltinAdministratorsSid},
                {"grant WD 0", 0, GRANT_ACCESS, 0, WinWorldSid},   {"set WD 0", 0, SET_ACCESS, 0, WinWorldSid}, {"not used", 1, NOT_USED_ACCESS, 0, WinWorldSid}};
    for (int o = 0; o <= COUNT(olds); o++) {
        PACL old = NULL;
        BOOL present, defaulted;
        PSECURITY_DESCRIPTOR sd = o < COUNT(olds) ? from(olds[o]) : NULL;
        if (sd)
            GetSecurityDescriptorDacl(sd, &present, &old, &defaulted);
        for (int k = 0; k < COUNT(news); k++) {
            EXPLICIT_ACCESSA e;
            PACL to = NULL;
            char name[160];
            explicit_entry(&e, news[k].rights, news[k].mode, news[k].inherit, news[k].who);
            DWORD r = 0;
            GUARD(r = SetEntriesInAclA(1, &e, old, &to));
            sprintf(name, "%s, %s: %lu", o < COUNT(olds) ? olds[o] : "no list", news[k].name, raised ? raised : r);
            to ? put_acl(name, to, DACL_SECURITY_INFORMATION) : (void)printf("%s, no list\n", name);
        }
    }
    EXPLICIT_ACCESSA e[4];
    PACL to = NULL;
    explicit_entry(&e[0], 1, GRANT_ACCESS, 0, WinWorldSid);
    explicit_entry(&e[1], 2, DENY_ACCESS, 0, WinWorldSid);
    explicit_entry(&e[2], 4, GRANT_ACCESS, 0, WinWorldSid);
    explicit_entry(&e[3], 8, GRANT_ACCESS, 0, WinLocalSystemSid);
    printf("%lu ", SetEntriesInAclA(4, e, NULL, &to));
    put_acl("grant WD 1, deny WD 2, grant WD 4, grant SY 8", to, DACL_SECURITY_INFORMATION);
    to = NULL;
    explicit_entry(&e[0], 1, SET_AUDIT_SUCCESS, 0, WinWorldSid);
    explicit_entry(&e[1], 1, SET_AUDIT_FAILURE, 0, WinWorldSid);
    explicit_entry(&e[2], 2, SET_AUDIT_FAILURE, 0, WinWorldSid);
    printf("%lu ", SetEntriesInAclA(3, e, NULL, &to));
    put_acl("audit success WD 1, failure WD 1, failure WD 2", to, SACL_SECURITY_INFORMATION);
    // Back from a list.
    static const char *const lists[] = {"S:(AU;SAFA;0x3;;;WD)", "D:(A;OICIID;0x3;;;WD)(D;IO;0x1;;;SY)", "D:(XA;;0x3;;;WD;(Member_of {SID(WD)}))(A;;GR;;;WD)", "D:(OA;;0x1;11111111-2222-3333-4444-555555555555;;WD)"};
    for (int i = 0; i < COUNT(lists); i++) {
        PACL l = NULL;
        BOOL a, b;
        ULONG n = 0;
        EXPLICIT_ACCESSA *x = NULL;
        PSECURITY_DESCRIPTOR sd = from(lists[i]);
        if (!sd) {
            printf("\n");
            continue;
        }
        i ? GetSecurityDescriptorDacl(sd, &a, &l, &b) : GetSecurityDescriptorSacl(sd, &a, &l, &b);
        DWORD r = GetExplicitEntriesFromAclA(l, &n, &x);
        printf("GetExplicitEntriesFromAcl of %s: %lu, %lu entries", lists[i], r, n);
        for (ULONG k = 0; k < n; k++)
            printf("; %lx mode %d inherit %lx form %d type %d", x[k].grfAccessPermissions, x[k].grfAccessMode, x[k].grfInheritance, x[k].Trustee.TrusteeForm, x[k].Trustee.TrusteeType);
        printf("\n");
        ACCESS_MASK m = 0xEEEE, ok = 0xEEEE, bad = 0xEEEE;
        TRUSTEEA who = {.TrusteeForm = TRUSTEE_IS_SID, .ptstrName = e[0].Trustee.ptstrName};
        r = GetEffectiveRightsFromAclA(l, &who, &m);
        printf("  effective for WD: %lu %lx", r, m);
        r = GetAuditedPermissionsFromAclA(l, &who, &ok, &bad);
        printf(", audited %lu %lx %lx\n", r, ok, bad);
    }
}

static void mandatory(void) {
    typedef ST(NTAPI * A)(PACL, ULONG, ULONG, ULONG_PTR, ULONG_PTR, ULONG_PTR);
    A add = (A)(void *)GetProcAddress(nt, "RtlAddMandatoryAce");
    if (!add) {
        missing("RtlAddMandatoryAce");
        return;
    }
    static const SID sid = {1, 1, {{0, 0, 0, 0, 0, 16}}, {0x3000}};
    for (int k = 0; k < 4; k++) {
        static const char *const orders[] = {"list, revision, flags, SID, type, mask", "list, revision, flags, mask, SID, type", "list, revision, flags, type, mask, SID", "list, revision, flags, SID, mask, type"};
        _Alignas(8) BYTE raw[256] = {0};
        PACL l = (PACL)raw;
        InitializeAcl(l, sizeof raw, ACL_REVISION);
        ULONG_PTR s = (ULONG_PTR)&sid, type = 0x11, mask = 1;
        ST r = 0;
        GUARD(r = k == 0 ? add(l, 2, 3, s, type, mask) : k == 1 ? add(l, 2, 3, mask, s, type) : k == 2 ? add(l, 2, 3, type, mask, s) : add(l, 2, 3, s, mask, type));
        printf("RtlAddMandatoryAce(%s): ", orders[k]);
        raised ? printf("exception %lx", raised) : printf("%lx", (ULONG)r);
        printf(" %d entries: ", l->AceCount);
        put_bytes(raw + 8, 20);
        printf("\n");
    }
    static const struct {
        ULONG type, mask, flags;
    } q[] = {{0x11, 0, 0}, {0x11, 7, 0}, {0x11, 8, 0}, {0x12, 1, 0}, {0, 1, 0}, {0x11, 1, 0x10}, {0x11, 1, 0x40}, {0x11, 1, 0x100}};
    for (int k = 0; k < COUNT(q); k++) {
        _Alignas(8) BYTE raw[256] = {0};
        InitializeAcl((PACL)raw, sizeof raw, ACL_REVISION);
        printf("type %lx mask %lx flags %lx: ", q[k].type, q[k].mask, q[k].flags);
        XL("RtlAddMandatoryAce", add((PACL)raw, 2, q[k].flags, (ULONG_PTR)&sid, q[k].type, q[k].mask));
        printf("  ");
        PL("AddMandatoryAce", AddMandatoryAce((PACL)raw, 2, q[k].flags, q[k].mask, (PSID)&sid));
    }
}

static void put_groups(HANDLE t, TOKEN_INFORMATION_CLASS c, const char *name) {
    _Alignas(8) BYTE raw[4096];
    DWORD n = 0;
    if (!GetTokenInformation(t, c, raw, sizeof raw, &n)) {
        printf(" %s error %lu", name, GetLastError());
        return;
    }
    TOKEN_GROUPS *g = (TOKEN_GROUPS *)raw;
    printf(" %s", name);
    for (DWORD i = 0; i < g->GroupCount; i++)
        if (IsWellKnownSid(g->Groups[i].Sid, WinWorldSid))
            printf(" WD:%lx", g->Groups[i].Attributes);
        else if (IsWellKnownSid(g->Groups[i].Sid, WinBuiltinUsersSid))
            printf(" BU:%lx", g->Groups[i].Attributes);
    printf(";");
}

static void filter(void) {
    HANDLE p = NULL;
    BYTE wd[SECURITY_MAX_SID_SIZE], bu[SECURITY_MAX_SID_SIZE], rc[SECURITY_MAX_SID_SIZE];
    DWORD n = sizeof wd;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &p);
    CreateWellKnownSid(WinWorldSid, NULL, wd, &n);
    n = sizeof bu;
    CreateWellKnownSid(WinBuiltinUsersSid, NULL, bu, &n);
    n = sizeof rc;
    CreateWellKnownSid(WinRestrictedCodeSid, NULL, rc, &n);
    SID_AND_ATTRIBUTES w = {wd, 0}, b = {bu, 0}, r = {rc, 0}, bad = {wd, 4};
    static const char *const names[] = {"flags 0", "DISABLE_MAX_PRIVILEGE", "WD disabled", "restricted by RC", "write-restricted by RC", "restricted by WD", "LUA_TOKEN", "restricted by RC, then by WD", "write-restricted by RC, then restricted by RC", "restricted by RC, then write-restricted by RC", "WD disabled, then restricted by WD", "SANDBOX_INERT"};
    for (int k = 0; k < COUNT(names); k++) {
        HANDLE t = NULL, u = NULL, i = NULL;
        BOOL ok = 0;
        SetLastError(12345);
        switch (k) {
        case 0: ok = CreateRestrictedToken(p, 0, 0, NULL, 0, NULL, 0, NULL, &t); break;
        case 1: ok = CreateRestrictedToken(p, DISABLE_MAX_PRIVILEGE, 0, NULL, 0, NULL, 0, NULL, &t); break;
        case 2: ok = CreateRestrictedToken(p, 0, 1, &w, 0, NULL, 0, NULL, &t); break;
        case 3: case 7: case 9: ok = CreateRestrictedToken(p, 0, 0, NULL, 0, NULL, 1, &r, &t); break;
        case 4: case 8: ok = CreateRestrictedToken(p, WRITE_RESTRICTED, 0, NULL, 0, NULL, 1, &r, &t); break;
        case 5: ok = CreateRestrictedToken(p, 0, 0, NULL, 0, NULL, 1, &w, &t); break;
        case 6: ok = CreateRestrictedToken(p, LUA_TOKEN, 0, NULL, 0, NULL, 0, NULL, &t); break;
        case 10: ok = CreateRestrictedToken(p, 0, 1, &w, 0, NULL, 0, NULL, &t); break;
        case 11: ok = CreateRestrictedToken(p, SANDBOX_INERT, 0, NULL, 0, NULL, 0, NULL, &t); break;
        }
        printf("%s: %d error %lu", names[k], ok, GetLastError());
        if (k >= 7 && k <= 10) {
            SetLastError(12345);
            ok = k == 7 || k == 10 ? CreateRestrictedToken(t, 0, 0, NULL, 0, NULL, 1, &w, &u) : k == 8 ? CreateRestrictedToken(t, 0, 0, NULL, 0, NULL, 1, &r, &u) : CreateRestrictedToken(t, WRITE_RESTRICTED, 0, NULL, 0, NULL, 1, &r, &u);
            printf(", then %d error %lu", ok, GetLastError());
            t = u;
        }
        DWORD has = 7, type = 7;
        printf(", IsTokenRestricted %d", IsTokenRestricted(t));
        GetTokenInformation(t, TokenHasRestrictions, &has, sizeof has, &n);
        GetTokenInformation(t, TokenElevationType, &type, sizeof type, &n);
        printf(", TokenHasRestrictions %lu, elevation type %lu;", has, type);
        put_groups(t, TokenGroups, "groups");
        TOKEN_GROUPS one[8];
        if (GetTokenInformation(t, TokenRestrictedSids, one, sizeof one, &n))
            printf(" %lu restricting\n", one->GroupCount);
        else
            printf(" restricting error %lu\n", GetLastError());
        DuplicateTokenEx(t, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenImpersonation, &i);
        ask(" ", i, "O:SYG:SYD:(A;;0x1F00FF;;;WD)", MAXIMUM_ALLOWED);
        ask(" ", i, "O:SYG:SYD:(A;;0x1F00FF;;;WD)", 0x1);
        ask(" ", i, "O:SYG:SYD:(A;;0x1F00FF;;;WD)", 0x2);
        ask(" ", i, "O:SYG:SYD:(A;;0x1F00FF;;;WD)(A;;0x3;;;RC)", MAXIMUM_ALLOWED);
        ask(" ", i, "O:SYG:SYD:(A;;0x1F00FF;;;BU)(A;;0x10003;;;WD)", MAXIMUM_ALLOWED);
        ask(" ", i, "O:SYG:SYD:(D;;0x1;;;WD)(A;;0x3;;;BU)", MAXIMUM_ALLOWED);
        ask(" ", i, "O:SYG:SYD:NO_ACCESS_CONTROL", MAXIMUM_ALLOWED);
    }
    HANDLE t = NULL;
    PL("CreateRestrictedToken, a restricting SID with attributes", CreateRestrictedToken(p, 0, 0, NULL, 0, NULL, 1, &bad, &t));
    PL("CreateRestrictedToken, flags 0x100", CreateRestrictedToken(p, 0x100, 0, NULL, 0, NULL, 0, NULL, &t));
    PL("CreateRestrictedToken, a count without a list", CreateRestrictedToken(p, 0, 1, NULL, 0, NULL, 0, NULL, &t));
    PL("CreateRestrictedToken, the same SID twice", CreateRestrictedToken(p, 0, 0, NULL, 0, NULL, 2, (SID_AND_ATTRIBUTES[]){r, r}, &t));
    if (result) {
        TOKEN_GROUPS one[8];
        GetTokenInformation(t, TokenRestrictedSids, one, sizeof one, &n);
        printf("  %lu restricting\n", one->GroupCount);
    }
    (void)b;
    // Groups turned off.
    HANDLE c = NULL;
    DuplicateTokenEx(p, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenPrimary, &c);
    TOKEN_GROUPS g = {1, {{wd, 0}}};
    PL("AdjustTokenGroups, a mandatory group off", AdjustTokenGroups(c, FALSE, &g, 0, NULL, NULL));
    PL("AdjustTokenGroups, neither a state nor a reset", AdjustTokenGroups(c, FALSE, NULL, 0, NULL, NULL));
    PL("AdjustTokenGroups, reset", AdjustTokenGroups(c, TRUE, NULL, 0, NULL, NULL));
    PL("AdjustTokenPrivileges, neither", AdjustTokenPrivileges(c, FALSE, NULL, 0, NULL, NULL));
}

static void linked(void) {
    HANDLE p = NULL;
    DWORD n = 0, v = 0xEEEE;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &p);
    GetTokenInformation(p, TokenElevationType, &v, 4, &n);
    printf("elevation type %lu, ", v);
    GetTokenInformation(p, TokenElevation, &v, 4, &n);
    printf("elevated %lu\n", v);
    TOKEN_LINKED_TOKEN l = {NULL};
    P("TokenLinkedToken", GetTokenInformation(p, TokenLinkedToken, &l, sizeof l, &n));
    printf(", returned %lu, a handle %d\n", n, l.LinkedToken != NULL);
    n = 0xEEEE;
    P("TokenLinkedToken into nothing", GetTokenInformation(p, TokenLinkedToken, NULL, 0, &n));
    printf(", returned %lu\n", n);
    HANDLE t = NULL;
    CreateRestrictedToken(p, LUA_TOKEN, 0, NULL, 0, NULL, 0, NULL, &t);
    P("TokenLinkedToken of a LUA_TOKEN one", GetTokenInformation(t, TokenLinkedToken, &l, sizeof l, &n));
    printf(", a handle %d\n", l.LinkedToken != NULL);
    F(ST NTAPI, NtQueryInformationToken, (HANDLE, ULONG, void *, ULONG, ULONG *));
    F(ST NTAPI, NtSetInformationToken, (HANDLE, ULONG, void *, ULONG));
    if (!HAS(nt, NtQueryInformationToken) || !HAS(nt, NtSetInformationToken))
        return;
    // Fixed sizes only: others are the runner's.
    static const BYTE fixed[] = {8, 9, 10, 12, 15, 18, 19, 20, 21, 23, 24, 26, 27, 29, 40, 41};
    for (int i = 0; i < COUNT(fixed); i++) {
        BYTE raw[256];
        ULONG a = 0xEEEE, b = 0xEEEE, c = 0xEEEE;
        ST none = pNtQueryInformationToken(p, fixed[i], NULL, 0, &a);
        ST little = pNtQueryInformationToken(p, fixed[i], raw, 1, &b);
        ST all = pNtQueryInformationToken(p, fixed[i], raw, sizeof raw, &c);
        printf("class %d: into nothing %lx needs %lu, 1 byte %lx needs %lu, 256 bytes %lx gives %lu\n", fixed[i], (ULONG)none, a, (ULONG)little, b, (ULONG)all, c);
    }
    ULONG a = 0xEEEE;
    BYTE raw[256];
    XL("class 0", pNtQueryInformationToken(p, 0, raw, sizeof raw, &a));
    XL("class 13", pNtQueryInformationToken(p, 13, raw, sizeof raw, &a));
    XL("class 200", pNtQueryInformationToken(p, 200, raw, sizeof raw, &a));
    // On a copy: classes that cannot be set, short buffers.
    HANDLE c = NULL;
    DuplicateTokenEx(p, TOKEN_ALL_ACCESS, NULL, SecurityAnonymous, TokenPrimary, &c);
    static const BYTE set[] = {1, 2, 4, 5, 6, 8, 18, 20, 25, 27};
    for (int i = 0; i < COUNT(set); i++) {
        printf("set class %d: ", set[i]);
        XL("1 byte", pNtSetInformationToken(c, set[i], raw, 1));
    }
    F(ST NTAPI, NtCompareTokens, (HANDLE, HANDLE, BOOLEAN *));
    BOOLEAN same = 7;
    if (HAS(nt, NtCompareTokens)) {
        X("NtCompareTokens of a copy", pNtCompareTokens(p, c, &same));
        printf(" %d\n", same);
        X("NtCompareTokens of a LUA_TOKEN one", pNtCompareTokens(p, t, &same));
        printf(" %d\n", same);
    }
    F(ST NTAPI, NtOpenThreadToken, (HANDLE, ACCESS_MASK, BOOLEAN, HANDLE *));
    if (HAS(nt, NtOpenThreadToken)) {
        HANDLE h = NULL;
        XL("NtOpenThreadToken without one", pNtOpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &h));
        PL("ImpersonateAnonymousToken", ImpersonateAnonymousToken(GetCurrentThread()));
        ST s = pNtOpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &h);
        RevertToSelf();
        printf("  opened %lx;", (ULONG)s);
        put_groups(h, TokenGroups, "its groups");
        DWORD level = 7;
        GetTokenInformation(h, TokenImpersonationLevel, &level, 4, &n);
        printf(" level %lu\n", level);
    }
}

static void sidhash(void) {
    F(ST NTAPI, RtlSidHashInitialize, (SID_AND_ATTRIBUTES *, ULONG, SID_AND_ATTRIBUTES_HASH *));
    F(SID_AND_ATTRIBUTES *NTAPI, RtlSidHashLookup, (SID_AND_ATTRIBUTES_HASH *, PSID));
    if (!HAS(nt, RtlSidHashInitialize) || !HAS(nt, RtlSidHashLookup))
        return;
    static const WELL_KNOWN_SID_TYPE who[] = {WinWorldSid, WinLocalSystemSid, WinBuiltinAdministratorsSid, WinBuiltinUsersSid, WinInteractiveSid, WinAuthenticatedUserSid, WinRestrictedCodeSid, WinHighLabelSid};
    static BYTE sid[8][SECURITY_MAX_SID_SIZE];
    SID_AND_ATTRIBUTES a[8];
    for (int i = 0; i < 8; i++) {
        DWORD n = SECURITY_MAX_SID_SIZE;
        CreateWellKnownSid(who[i], NULL, sid[i], &n);
        a[i] = (SID_AND_ATTRIBUTES){sid[i], 0};
    }
    SID_AND_ATTRIBUTES_HASH h;
    for (int n = 0; n <= 8; n++) {
        memset(&h, 0xEE, sizeof h);
        printf("%d SIDs: ", n);
        X("RtlSidHashInitialize", pRtlSidHashInitialize(a, n, &h));
        printf(" count %lu words", h.SidCount);
        for (int i = 0; i < 32; i++)
            if (h.Hash[i])
                printf(" %d:%llx", i, (unsigned long long)h.Hash[i]);
        printf(" finds");
        for (int i = 0; i < 8; i++) {
            SID_AND_ATTRIBUTES *f = NULL;
            GUARD(f = pRtlSidHashLookup(&h, sid[i]));
            printf(" %d", raised ? -1 : f != NULL);
        }
        printf("\n");
    }
}

static void lists(void) {
    F(ST NTAPI, RtlCreateAcl, (PACL, ULONG, ULONG));
    static const DWORD sizes[] = {0, 7, 8, 9, 10, 12, 21, 65532, 65535, 65536};
    static _Alignas(8) BYTE raw[70000];
    int has = HAS(nt, RtlCreateAcl);
    for (int i = 0; i < COUNT(sizes); i++) {
        memset(raw, 0, 16);
        printf("%lu bytes: ", sizes[i]);
        P("InitializeAcl", InitializeAcl((PACL)raw, sizes[i], 2));
        printf(" size %u; ", ((PACL)raw)->AclSize);
        memset(raw, 0, 16);
        if (has)
            X("RtlCreateAcl", pRtlCreateAcl((PACL)raw, sizes[i], 2));
        printf(" size %u\n", ((PACL)raw)->AclSize);
    }
    for (DWORD r = 0; r <= 5; r++) {
        printf("revision %lu: ", r);
        PL("InitializeAcl", InitializeAcl((PACL)raw, 64, r));
    }
    PL("InitializeAcl at an odd address", InitializeAcl((PACL)(raw + 1), 64, 2));
    static const WCHAR *const texts[] = {L"(Member_of {SID(WD)})", L"(@User.a == 5)", L"(@User.a == \"x\")", L"(a == 5 && b != 6)", L"(a Contains {1, 2})", L"(Exists a)", L"(!(Exists a))", L"(a == #1234)", L"(a == 0x1F)", L"(a == 017)", L"(a == -5)", L"(a > 5 || !b)", L"(a", L"", L"a == 5", L"(5 == a)", L"(@Bad.a == 5)", L"(%0061 == 1)"};
    DWORD n = SECURITY_MAX_SID_SIZE;
    BYTE wd[SECURITY_MAX_SID_SIZE];
    CreateWellKnownSid(WinWorldSid, NULL, wd, &n);
    for (int i = 0; i < COUNT(texts); i++) {
        DWORD back = 0xEEEE;
        InitializeAcl((PACL)raw, 1024, 2);
        put_w(texts[i], -1);
        P(": AddConditionalAce", AddConditionalAce((PACL)raw, 2, 0, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 1, wd, (PWCHAR)texts[i], &back));
        printf(" length %lu ", back);
        if (((PACL)raw)->AceCount)
            put_bytes(raw + 8 + 20, ((ACE_HEADER *)(raw + 8))->AceSize - 20);
        printf("\n");
        PSECURITY_DESCRIPTOR sd = NULL;
        WCHAR line[128];
        lstrcpyW(line, L"D:(XA;;0x1;;;WD;");
        lstrcatW(line, texts[i]);
        lstrcatW(line, L")");
        P("  from SDDL", ConvertStringSecurityDescriptorToSecurityDescriptorW(line, 1, &sd, NULL));
        WCHAR *text = NULL;
        if (sd && ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, 1, DACL_SECURITY_INFORMATION, &text, NULL)) {
            printf(" and back ");
            put_w(text, -1);
        }
        printf("\n");
    }
}

static void rids(void) {
    typedef BOOLEAN(NTAPI * R)(SID_AND_ATTRIBUTES *);
    R elevated = (R)(void *)GetProcAddress(nt, "RtlIsElevatedRid");
    F(BOOLEAN NTAPI, RtlTestProtectedAccess, (UCHAR, UCHAR));
    if (elevated)
        for (int kind = 0; kind < 2; kind++)
            for (int at = 0; at < 3; at++) {
                printf("RtlIsElevatedRid, %s, attributes %s:", kind ? "S-1-5-21-1-2-3-x" : "S-1-5-32-x", at == 0 ? "0" : at == 1 ? "enabled" : "deny only");
                for (DWORD rid = 480; rid <= 600; rid++) {
                    BYTE raw[32] = {1, kind ? 5 : 2, 0, 0, 0, 0, 0, 5};
                    DWORD *sub = (DWORD *)(raw + 8);
                    sub[0] = kind ? 21 : 32;
                    sub[1] = 1, sub[2] = 2, sub[3] = 3;
                    sub[kind ? 4 : 1] = rid;
                    SID_AND_ATTRIBUTES a = {raw, at == 0 ? 0 : at == 1 ? 7 : 0x10};
                    if (elevated(&a))
                        printf(" %lu", rid);
                }
                printf("\n");
            }
    else
        missing("RtlIsElevatedRid");
    if (HAS(nt, RtlTestProtectedAccess))
        for (int type = 0; type < 3; type++)
            for (int signer = 0; signer < 9; signer++) {
                printf("RtlTestProtectedAccess, source %d/%d:", type, signer);
                for (int t = 0; t < 3; t++) {
                    printf(" %d/", t);
                    for (int s = 0; s < 9; s++)
                        printf("%d", pRtlTestProtectedAccess((UCHAR)(type | signer << 4), (UCHAR)(t | s << 4)) != 0);
                }
                printf("\n");
            }
}

/// A context without a container: nothing is stored.
static const struct {
    const char *name;
    DWORD type;
} csps[] = {{MS_DEF_PROV_A, PROV_RSA_FULL}, {MS_ENHANCED_PROV_A, PROV_RSA_FULL}, {MS_STRONG_PROV_A, PROV_RSA_FULL}, {MS_ENH_RSA_AES_PROV_A, PROV_RSA_AES}, {NULL, PROV_RSA_FULL}, {NULL, PROV_RSA_AES}};
static HCRYPTPROV csp(void) {
    HCRYPTPROV p = 0;
    printf("-- %s, type %lu\n", csps[which].name ? csps[which].name : "(no name)", csps[which].type);
    PL("CryptAcquireContext", CryptAcquireContextA(&p, NULL, csps[which].name, csps[which].type, CRYPT_VERIFYCONTEXT));
    return p;
}
static int lesser(int a, int b) { return a < b ? a : b; }

static void providers(void) {
    HCRYPTPROV p = csp();
    if (!p)
        return;
    union {
        BYTE raw[1024];
        PROV_ENUMALGS a;
        PROV_ENUMALGS_EX x;
        DWORD d;
    } u;
    for (int ex = 0; ex < 2; ex++) {
        DWORD flag = CRYPT_FIRST;
        for (int i = 0; i < 64; i++, flag = 0) {
            DWORD n = sizeof u;
            memset(&u, 0xEE, sizeof u);
            if (!P(ex ? "PP_ENUMALGS_EX" : "PP_ENUMALGS", CryptGetProvParam(p, ex ? PP_ENUMALGS_EX : PP_ENUMALGS, u.raw, &n, flag)) || !result) {
                printf("\n");
                break;
            }
            printf(", %lu bytes: ", n);
            if (ex) {
                printf("%x, default %lu, %lu to %lu bits, protocols %lx, name %lu ", u.x.aiAlgid, u.x.dwDefaultLen, u.x.dwMinLen, u.x.dwMaxLen, u.x.dwProtocols, u.x.dwNameLen);
                put_a(u.x.szName, lesser(u.x.dwNameLen, 20));
                printf(", long name %lu ", u.x.dwLongNameLen);
                put_a(u.x.szLongName, lesser(u.x.dwLongNameLen, 40));
            } else {
                printf("%x, %lu bits, name %lu ", u.a.aiAlgid, u.a.dwBitLen, u.a.dwNameLen);
                put_a(u.a.szName, lesser(u.a.dwNameLen, 20));
            }
            printf("\n");
        }
    }
    static const struct {
        const char *name;
        DWORD param;
        int text;
    } asked[] = {{"PP_NAME", PP_NAME, 1}, {"PP_VERSION", PP_VERSION, 0}, {"PP_KEYX_KEYSIZE_INC", PP_KEYX_KEYSIZE_INC, 0}, {"PP_SIG_KEYSIZE_INC", PP_SIG_KEYSIZE_INC, 0}, {"PP_IMPTYPE", PP_IMPTYPE, 0}, {"PP_PROVTYPE", PP_PROVTYPE, 0}, {"PP_KEYSPEC", PP_KEYSPEC, 0}};
    for (int i = 0; i < COUNT(asked); i++) {
        DWORD n = 0;
        P(asked[i].name, CryptGetProvParam(p, asked[i].param, NULL, &n, 0));
        printf(", %lu bytes; ", n);
        n = sizeof u;
        memset(&u, 0, sizeof u);
        P("read", CryptGetProvParam(p, asked[i].param, u.raw, &n, 0));
        printf(", %lu bytes ", n);
        if (asked[i].text)
            put_a((char *)u.raw, lesser(n, 200));
        else
            printf("%lx", u.d);
        printf("\n");
    }
    CryptReleaseContext(p, 0);
}

static void of_key(HCRYPTKEY k, int bytes) {
    BYTE salt[64], text[16] = "12345678";
    DWORD bits = 0, n = sizeof bits;
    P("  KP_KEYLEN", CryptGetKeyParam(k, KP_KEYLEN, (BYTE *)&bits, &n, 0));
    printf(", %lu\n", bits);
    bits = 0, n = sizeof bits;
    P("  KP_EFFECTIVE_KEYLEN", CryptGetKeyParam(k, KP_EFFECTIVE_KEYLEN, (BYTE *)&bits, &n, 0));
    printf(", %lu\n", bits);
    n = sizeof salt;
    memset(salt, 0xEE, sizeof salt);
    P("  KP_SALT", CryptGetKeyParam(k, KP_SALT, salt, &n, 0));
    printf(", %lu bytes ", n);
    // The salt of a key that is generated is a new one every time.
    if (bytes && result && !raised)
        put_bytes(salt, lesser(n, 64));
    printf("\n");
    if (bytes) {
        n = 8;
        P("  encrypts", CryptEncrypt(k, 0, FALSE, 0, text, &n, sizeof text));
        printf(", %lu bytes ", n);
        put_bytes(text, 8);
        printf("\n");
    }
}
static void provider_keys(void) {
    HCRYPTPROV p = csp();
    if (!p)
        return;
    char name[96];
    static const DWORD sizes[] = {256, 376, 384, 392, 512, 520};
    for (int spec = AT_KEYEXCHANGE; spec <= AT_SIGNATURE; spec++)
        for (int i = 0; i < COUNT(sizes); i++) {
            HCRYPTKEY k = 0;
            DWORD bits = 0, n = sizeof bits;
            sprintf(name, "CryptGenKey %s, %lu bits", spec == AT_KEYEXCHANGE ? "AT_KEYEXCHANGE" : "AT_SIGNATURE", sizes[i]);
            P(name, CryptGenKey(p, spec, sizes[i] << 16, &k));
            if (k) {
                CryptGetKeyParam(k, KP_KEYLEN, (BYTE *)&bits, &n, 0);
                printf(", KP_KEYLEN %lu", bits);
                CryptDestroyKey(k);
            }
            printf("\n");
        }
    static const DWORD flags[] = {0, CRYPT_CREATE_SALT, CRYPT_NO_SALT, CRYPT_CREATE_SALT | CRYPT_NO_SALT};
    static const char *const words[] = {"no flag", "CRYPT_CREATE_SALT", "CRYPT_NO_SALT", "both"};
    for (int a = 0; a < 2; a++)
        for (int length = 0; length < 2; length++)
            for (int f = 0; f < COUNT(flags); f++)
                for (int made = 0; made < 2; made++) {
                    HCRYPTHASH h = 0;
                    HCRYPTKEY k = 0;
                    sprintf(name, "%s %s, %s, %s", made ? "CryptGenKey" : "CryptDeriveKey", a ? "RC4" : "RC2", length ? "no length" : "40 bits", words[f]);
                    DWORD flag = flags[f] | (length ? 0 : 40 << 16);
                    CryptCreateHash(p, CALG_MD5, 0, 0, &h);
                    CryptHashData(h, (const BYTE *)"what the key is made of", 23, 0);
                    PL(name, made ? CryptGenKey(p, a ? CALG_RC4 : CALG_RC2, flag, &k) : CryptDeriveKey(p, a ? CALG_RC4 : CALG_RC2, h, flag, &k));
                    if (k) {
                        of_key(k, !made);
                        CryptDestroyKey(k);
                    }
                    CryptDestroyHash(h);
                }
    CryptReleaseContext(p, 0);
}

/// Which types are taken: neither names nor how many there are.
static void services(void) {
    static const DWORD types[] = {0x3FF, 0x30, 0x3F, 0x33F, 0xFF, 0x7FF, 0x400, 0x800, 0, 0xFFFFFFFF};
    SC_HANDLE m = OpenSCManagerA(NULL, NULL, SC_MANAGER_ENUMERATE_SERVICE);
    printf("the manager: %d\n", m != NULL);
    BYTE *to = malloc(1 << 20);
    if (!m || !to)
        return;
    DWORD of_programs = 0;
    for (int i = 0; i < COUNT(types); i++) {
        DWORD need = 0, n = 0, resume = 0;
        char name[64];
        sprintf(name, "EnumServicesStatusEx, type %lx", types[i]);
        P(name, EnumServicesStatusExW(m, SC_ENUM_PROCESS_INFO, types[i], SERVICE_STATE_ALL, NULL, 0, &need, &n, &resume, NULL));
        printf(", needs more %d; with room", need != 0);
        need = n = resume = 0;
        P("", EnumServicesStatusExW(m, SC_ENUM_PROCESS_INFO, types[i], SERVICE_STATE_ALL, to, 1 << 18, &need, &n, &resume, NULL));
        printf(", some %d, needs more %d", n != 0, need != 0);
        DWORD all = 0;
        for (DWORD k = 0; result && !raised && k < n; k++)
            all |= ((ENUM_SERVICE_STATUS_PROCESSW *)to)[k].ServiceStatusProcess.dwServiceType;
        if (types[i] == 0x30)
            of_programs = n;
        printf(", the types of all together %lx%s\n", all, i > 1 && n > of_programs ? ", more than 30 gives" : "");
    }
    CloseServiceHandle(m);
}

static const Section sections[] = {
    {"check", check, 0, 0},   {"conditions", conditions, 0, 0}, {"entries", entries, 0, 0}, {"mandatory", mandatory, 0, 0}, {"filter", filter, 0, 0},
    {"linked", linked, 0, 0}, {"sidhash", sidhash, 0, 0},       {"lists", lists, 0, 0},     {"rids", rids, 0, 0},
    {"providers", providers, COUNT(csps), 0}, {"provider-keys", provider_keys, COUNT(csps), 0}, {"services", services, 0, 0},
};

int main(int argc, char **argv) {
    return main_of("m11_waves_token", sections, COUNT(sections), argc, argv);
}
