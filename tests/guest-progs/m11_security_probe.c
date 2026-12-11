// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 slice 6: an observation-only probe of what both God of War games'
// crash client (crs-client.dll) asks of the security functions, for D793
// and D794:
//
//   sddl.*    ConvertStringSecurityDescriptorToSecurityDescriptorW over the
//             crash client's string and others: the parts' order (their
//             offsets), each ACL's ACEs, the bytes when no machine SID is
//             in them, and the errors of malformed strings.
//   token.*   the process token's user (TokenUser), owner, primary group
//             and default DACL, and CheckTokenMembership for the user.
//   wks.*     CreateWellKnownSid for types 0 to 99 and its argument
//             errors; copysid.* CopySid's errors (D802)
//   build.*   BuildExplicitAccessWithNameW("CURRENT_USER", ...) and
//             BuildSecurityDescriptorW, the crash client's call first, then
//             the ACCESS_MODE cases: the resulting descriptor's control
//             bits, parts and ACE order.
//
// No machine-specific value is printed. A SID under S-1-5-21 (the
// machine's account domain) prints as "user" when it is the token's user,
// "domain-<rid>" when it shares the user's domain, "other-domain-<rid>"
// otherwise; well-known SIDs print in full. The user's own RID is not
// printed. Every line is "observe <name> <values>". Exit code 0.

#include "k32.h"
#include <aclapi.h>
#include <sddl.h>

static BYTE user_sid[SECURITY_MAX_SID_SIZE];
static int have_user;

static void put(const char *s) {
    out(s);
}

static void putd(long long v) {
    dec(v);
}

static void puth(unsigned long long v) {
    hex(v);
}

/// The SID at p as a relation (see the header).
static void sid_rel(const BYTE *p) {
    const SID *s = (const SID *)p;
    unsigned long long auth = 0;
    for (int i = 0; i < 6; i++)
        auth = auth << 8 | s->IdentifierAuthority.Value[i];
    if (auth == 5 && s->SubAuthorityCount >= 1 && s->SubAuthority[0] == 21) {
        if (have_user && EqualSid((PSID)p, (PSID)user_sid)) {
            put("user");
            return;
        }
        const SID *u = (const SID *)user_sid;
        int same = have_user && s->SubAuthorityCount == u->SubAuthorityCount && s->SubAuthorityCount >= 4;
        for (int i = 0; same && i < s->SubAuthorityCount - 1; i++)
            same = s->SubAuthority[i] == u->SubAuthority[i];
        put(same ? "domain-" : "other-domain-");
        putd(s->SubAuthority[s->SubAuthorityCount - 1]);
        return;
    }
    put("S-");
    putd(s->Revision);
    put("-");
    putd((long long)auth);
    for (int i = 0; i < s->SubAuthorityCount; i++) {
        put("-");
        putd(s->SubAuthority[i]);
    }
}

static int has_machine_sid(const BYTE *p) {
    const SID *s = (const SID *)p;
    return s->IdentifierAuthority.Value[5] == 5 && s->SubAuthorityCount >= 1 && s->SubAuthority[0] == 21;
}

/// One ACL: revision, count, size, then each ACE.
static int acl_lines(const char *name, const char *which, const ACL *a) {
    int machine = 0;
    put("observe ");
    put(name);
    put(".");
    put(which);
    put(" rev=");
    putd(a->AclRevision);
    put(" size=");
    putd(a->AclSize);
    put(" count=");
    putd(a->AceCount);
    put("\n");
    const BYTE *p = (const BYTE *)a + sizeof(ACL);
    for (int i = 0; i < a->AceCount; i++) {
        const ACE_HEADER *h = (const ACE_HEADER *)p;
        const ACCESS_ALLOWED_ACE *e = (const ACCESS_ALLOWED_ACE *)p;
        put("observe ");
        put(name);
        put(".");
        put(which);
        put(".ace");
        putd(i);
        put(" type=");
        puth(h->AceType);
        put(" flags=");
        puth(h->AceFlags);
        put(" size=");
        putd(h->AceSize);
        put(" mask=");
        puth(e->Mask);
        put(" sid=");
        sid_rel((const BYTE *)&e->SidStart);
        put("\n");
        machine |= has_machine_sid((const BYTE *)&e->SidStart);
        p += h->AceSize;
    }
    return machine;
}

/// A self-relative descriptor: control, the four offsets, each part, and
/// the bytes when no machine SID is in it.
static void sd_lines(const char *name, const BYTE *sd, DWORD size) {
    const SECURITY_DESCRIPTOR_RELATIVE *r = (const SECURITY_DESCRIPTOR_RELATIVE *)sd;
    put("observe ");
    put(name);
    put(".header rev=");
    putd(r->Revision);
    put(" control=");
    puth(r->Control);
    put(" owner@");
    putd(r->Owner);
    put(" group@");
    putd(r->Group);
    put(" sacl@");
    putd(r->Sacl);
    put(" dacl@");
    putd(r->Dacl);
    put(" size=");
    putd(size);
    put("\n");
    int machine = 0;
    if (!(r->Control & SE_SELF_RELATIVE))
        return;
    if (r->Owner) {
        put("observe ");
        put(name);
        put(".owner ");
        sid_rel(sd + r->Owner);
        put("\n");
        machine |= has_machine_sid(sd + r->Owner);
    }
    if (r->Group) {
        put("observe ");
        put(name);
        put(".group ");
        sid_rel(sd + r->Group);
        put("\n");
        machine |= has_machine_sid(sd + r->Group);
    }
    if (r->Sacl)
        machine |= acl_lines(name, "sacl", (const ACL *)(sd + r->Sacl));
    if (r->Dacl)
        machine |= acl_lines(name, "dacl", (const ACL *)(sd + r->Dacl));
    if (machine)
        return;
    put("observe ");
    put(name);
    put(".bytes");
    for (DWORD i = 0; i < size; i++) {
        put(" ");
        puth(sd[i]);
    }
    put("\n");
}

// ------------------------------------------------------------ sddl

static void sddl(const char *name, const WCHAR *s, DWORD revision) {
    PSECURITY_DESCRIPTOR sd = 0;
    ULONG size = 0xDEAD;
    SetLastError(0);
    BOOL ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(s, revision, &sd, &size);
    DWORD e = GetLastError();
    put("observe ");
    put(name);
    put(ok ? " TRUE err=" : " FALSE err=");
    putd(e);
    put(" size=");
    putd(ok ? (long long)size : (size == 0xDEAD ? -1 : (long long)size));
    put("\n");
    if (ok && sd) {
        sd_lines(name, (const BYTE *)sd, size);
        LocalFree(sd);
    }
}

static const WCHAR crash_client[] = L"D:(A;;GA;;;SY)(A;;GWGR;;;S-1-15-2-1)S:(ML;;;;;S-1-16-0)";

static void sddl_family(void) {
    sddl("sddl.crash-client", crash_client, 1);
    sddl("sddl.owner-group-flags", L"O:BAG:SYD:PAI(A;OICI;FA;;;WD)", 1);
    sddl("sddl.null-dacl", L"D:NO_ACCESS_CONTROL", 1);
    sddl("sddl.empty-dacl", L"D:", 1);
    sddl("sddl.ml-nw-low", L"S:(ML;;NW;;;LW)", 1);
    sddl("sddl.hex-rights", L"D:(A;;0x1200a9;;;BU)", 1);
    sddl("sddl.spaces", L"D: (A;;GA;;;SY)", 1);
    sddl("sddl.lowercase-alias", L"D:(A;;GA;;;sy)", 1);
    sddl("sddl.err.revision-2", crash_client, 2);
    sddl("sddl.err.empty", L"", 1);
    sddl("sddl.err.bad-tag", L"X:", 1);
    sddl("sddl.err.unclosed", L"D:(A;;GA;;;SY", 1);
    sddl("sddl.err.bad-right", L"D:(A;;QQ;;;SY)", 1);
    sddl("sddl.err.bad-type", L"D:(Z;;GA;;;SY)", 1);
    sddl("sddl.err.bad-sid", L"O:S-2-5", 1);
    sddl("sddl.err.unknown-alias", L"O:ZZ", 1);
    sddl("sddl.err.twice", L"D:(A;;GA;;;SY)D:(A;;GA;;;SY)", 1);
    sddl("sddl.err.too-few-fields", L"D:(A;;GA;;SY)", 1);
    sddl("sddl.domain-alias", L"O:DA", 1);
    sddl("sddl.object-ace", L"D:(OA;;CR;00000000-0000-0000-0000-000000000000;;WD)", 1);
}

// ------------------------------------------------------------ token

static BYTE info[4096];

static void token_family(void) {
    HANDLE t = 0;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t)) {
        put("observe token.open-failed ");
        putd(GetLastError());
        put("\n");
        return;
    }
    DWORD need = 0;
    SetLastError(0);
    BOOL ok = GetTokenInformation(t, TokenUser, 0, 0, &need);
    put("observe token.user.size-query ");
    put(ok ? "TRUE" : "FALSE");
    put(" err=");
    putd(GetLastError());
    put(" need=");
    putd(need);
    put("\n");
    if (GetTokenInformation(t, TokenUser, info, sizeof info, &need)) {
        TOKEN_USER *u = (TOKEN_USER *)info;
        const SID *s = (const SID *)u->User.Sid;
        DWORD len = GetLengthSid(u->User.Sid);
        for (DWORD i = 0; i < len && i < sizeof user_sid; i++)
            user_sid[i] = ((BYTE *)s)[i];
        have_user = 1;
        put("observe token.user.layout sid-offset=");
        putd((long long)((BYTE *)u->User.Sid - info));
        put(" attributes=");
        puth(u->User.Attributes);
        put(" sid-length=");
        putd(len);
        put(" authority=");
        putd(s->IdentifierAuthority.Value[5]);
        put(" subs=");
        putd(s->SubAuthorityCount);
        put(" first-sub=");
        putd(s->SubAuthority[0]);
        put("\n");
        BOOL member = FALSE;
        SetLastError(0);
        ok = CheckTokenMembership(0, u->User.Sid, &member);
        put("observe token.user.membership ");
        put(ok ? "TRUE" : "FALSE");
        put(" member=");
        putd(member);
        put(" err=");
        putd(GetLastError());
        put("\n");
    }
    if (GetTokenInformation(t, TokenOwner, info, sizeof info, &need)) {
        put("observe token.owner ");
        sid_rel((const BYTE *)((TOKEN_OWNER *)info)->Owner);
        put("\n");
    }
    if (GetTokenInformation(t, TokenPrimaryGroup, info, sizeof info, &need)) {
        put("observe token.primary-group ");
        sid_rel((const BYTE *)((TOKEN_PRIMARY_GROUP *)info)->PrimaryGroup);
        put("\n");
    }
    if (GetTokenInformation(t, TokenDefaultDacl, info, sizeof info, &need)) {
        const ACL *a = ((TOKEN_DEFAULT_DACL *)info)->DefaultDacl;
        if (a)
            acl_lines("token", "default-dacl", a);
        else
            put("observe token.default-dacl null\n");
    }
    CloseHandle(t);
}

// ------------------------------------------------------------ build

static WCHAR current_user[] = L"CURRENT_USER";

static void build(const char *name, const WCHAR *old_sddl, EXPLICIT_ACCESS_W *ea, ULONG n, TRUSTEE_W *owner) {
    PSECURITY_DESCRIPTOR old = 0;
    if (old_sddl && !ConvertStringSecurityDescriptorToSecurityDescriptorW(old_sddl, 1, &old, 0)) {
        put("observe ");
        put(name);
        put(" old-sd-failed\n");
        return;
    }
    PSECURITY_DESCRIPTOR sd = 0;
    ULONG size = 0xDEAD;
    DWORD r = BuildSecurityDescriptorW(owner, 0, n, ea, 0, 0, old, &size, &sd);
    put("observe ");
    put(name);
    put(" result=");
    putd(r);
    put(" size=");
    putd(size == 0xDEAD ? -1 : (long long)size);
    put("\n");
    if (r == ERROR_SUCCESS && sd) {
        sd_lines(name, (const BYTE *)sd, size);
        LocalFree(sd);
    }
    if (old)
        LocalFree(old);
}

static void explicit_name(EXPLICIT_ACCESS_W *ea, DWORD perms, ACCESS_MODE mode, DWORD inherit) {
    BYTE *b = (BYTE *)ea;
    for (unsigned i = 0; i < sizeof *ea; i++)
        b[i] = 0xCC;
    BuildExplicitAccessWithNameW(ea, current_user, perms, mode, inherit);
}

static BYTE users_sid[SECURITY_MAX_SID_SIZE], system_sid[SECURITY_MAX_SID_SIZE];

static void explicit_sid(EXPLICIT_ACCESS_W *ea, BYTE *sid, DWORD perms, ACCESS_MODE mode, DWORD inherit) {
    BYTE *b = (BYTE *)ea;
    for (unsigned i = 0; i < sizeof *ea; i++)
        b[i] = 0;
    ea->grfAccessPermissions = perms;
    ea->grfAccessMode = mode;
    ea->grfInheritance = inherit;
    ea->Trustee.TrusteeForm = TRUSTEE_IS_SID;
    ea->Trustee.TrusteeType = TRUSTEE_IS_UNKNOWN;
    ea->Trustee.ptstrName = (LPWSTR)sid;
}

static void build_family(void) {
    DWORD n = sizeof users_sid;
    CreateWellKnownSid(WinBuiltinUsersSid, 0, users_sid, &n);
    n = sizeof system_sid;
    CreateWellKnownSid(WinLocalSystemSid, 0, system_sid, &n);

    EXPLICIT_ACCESS_W ea[3];
    explicit_name(&ea[0], GENERIC_ALL, GRANT_ACCESS, NO_INHERITANCE);
    put("observe build.explicit perms=");
    puth(ea[0].grfAccessPermissions);
    put(" mode=");
    putd(ea[0].grfAccessMode);
    put(" inherit=");
    puth(ea[0].grfInheritance);
    put(" multiple=");
    puth((unsigned long long)ea[0].Trustee.pMultipleTrustee);
    put(" multiple-op=");
    putd(ea[0].Trustee.MultipleTrusteeOperation);
    put(" form=");
    putd(ea[0].Trustee.TrusteeForm);
    put(" type=");
    putd(ea[0].Trustee.TrusteeType);
    put(" name-is-argument=");
    putd(ea[0].Trustee.ptstrName == current_user);
    put("\n");

    // The crash client's call: GENERIC_ALL to CURRENT_USER over its SDDL.
    build("build.crash-client", crash_client, ea, 1, 0);
    build("build.no-old", 0, ea, 1, 0);
    build("build.no-entries", crash_client, 0, 0, 0);
    explicit_name(&ea[0], GENERIC_READ, SET_ACCESS, NO_INHERITANCE);
    build("build.set", crash_client, ea, 1, 0);
    explicit_name(&ea[0], GENERIC_WRITE, DENY_ACCESS, NO_INHERITANCE);
    build("build.deny", crash_client, ea, 1, 0);
    explicit_name(&ea[0], GENERIC_ALL, GRANT_ACCESS, SUB_CONTAINERS_AND_OBJECTS_INHERIT);
    build("build.grant-inherit", crash_client, ea, 1, 0);
    explicit_sid(&ea[0], system_sid, 0, REVOKE_ACCESS, NO_INHERITANCE);
    build("build.revoke-system", crash_client, ea, 1, 0);
    explicit_sid(&ea[0], users_sid, GENERIC_WRITE, GRANT_ACCESS, NO_INHERITANCE);
    build("build.grant-merge", L"D:(A;;GR;;;BU)", ea, 1, 0);
    explicit_sid(&ea[0], users_sid, GENERIC_WRITE, SET_ACCESS, NO_INHERITANCE);
    build("build.set-replaces", L"D:(A;;GR;;;BU)(D;;GX;;;BU)", ea, 1, 0);
    explicit_sid(&ea[0], users_sid, GENERIC_READ, GRANT_ACCESS, NO_INHERITANCE);
    explicit_sid(&ea[1], system_sid, GENERIC_WRITE, DENY_ACCESS, NO_INHERITANCE);
    explicit_name(&ea[2], GENERIC_EXECUTE, GRANT_ACCESS, NO_INHERITANCE);
    build("build.three-order", L"D:(A;;GA;;;WD)", ea, 3, 0);
    build("build.keeps-owner-group", L"O:BAG:SYD:(A;;GA;;;SY)", ea, 1, 0);
    build("build.inherited-old", L"D:AI(A;ID;GA;;;SY)(A;;GR;;;WD)", ea, 2, 0);
    build("build.null-dacl-old", L"D:NO_ACCESS_CONTROL", ea, 1, 0);
    build("build.protected-old", L"D:P(A;;GA;;;SY)", ea, 1, 0);
    TRUSTEE_W owner;
    BuildTrusteeWithNameW(&owner, current_user);
    build("build.owner-current-user", crash_client, ea, 1, &owner);
}

/// CreateWellKnownSid for each WELL_KNOWN_SID_TYPE 0 to 99 with a NULL
/// DomainSid, then its argument errors, and CopySid's (D802). A SID prints
/// as a relation (sid_rel); a logon session's SID (S-1-5-5-x-y) prints as
/// "logon-session".
static BYTE wks_buf[SECURITY_MAX_SID_SIZE];

static void wks_family(void) {
    for (DWORD t = 0; t < 100; t++) {
        DWORD n = sizeof wks_buf;
        SetLastError(0);
        BOOL ok = CreateWellKnownSid((WELL_KNOWN_SID_TYPE)t, 0, wks_buf, &n);
        put("observe wks.");
        putd(t);
        if (ok) {
            const SID *s = (const SID *)wks_buf;
            put(" ok size=");
            putd(n);
            put(" sid=");
            if (s->IdentifierAuthority.Value[5] == 5 && s->SubAuthorityCount >= 1 && s->SubAuthority[0] == 5)
                put("logon-session");
            else
                sid_rel(wks_buf);
        } else {
            put(" fail err=");
            putd(GetLastError());
            put(" size=");
            putd(n);
        }
        put("\n");
    }
    // A domain account in a given domain (S-1-5-21-1-2-3: a constant).
    static BYTE domain[SECURITY_MAX_SID_SIZE];
    SID_IDENTIFIER_AUTHORITY nt = SECURITY_NT_AUTHORITY;
    PSID d = 0;
    if (AllocateAndInitializeSid(&nt, 4, 21, 1, 2, 3, 0, 0, 0, 0, &d)) {
        CopySid(sizeof domain, domain, d);
        FreeSid(d);
        DWORD n = sizeof wks_buf;
        BOOL ok = CreateWellKnownSid(WinAccountAdministratorSid, domain, wks_buf, &n);
        const SID *s = (const SID *)wks_buf;
        put("observe wks.given-domain-admin ");
        put(ok ? "ok" : "fail");
        put(" size=");
        putd(n);
        if (ok) {
            put(" subs=");
            putd(s->SubAuthorityCount);
            put(" last=");
            putd(s->SubAuthority[s->SubAuthorityCount - 1]);
        }
        put("\n");
        n = sizeof wks_buf;
        SetLastError(0);
        ok = CreateWellKnownSid(WinBuiltinUsersSid, domain, wks_buf, &n);
        put("observe wks.users-with-domain ");
        put(ok ? "ok sid=" : "fail");
        if (ok)
            sid_rel(wks_buf);
        put(" err=");
        putd(GetLastError());
        put("\n");
    }
    DWORD n = 4;
    SetLastError(0);
    BOOL ok = CreateWellKnownSid(WinBuiltinUsersSid, 0, wks_buf, &n);
    put("observe wks.too-small ");
    put(ok ? "TRUE" : "FALSE");
    put(" err=");
    putd(GetLastError());
    put(" size=");
    putd(n);
    put("\n");
    n = sizeof wks_buf;
    SetLastError(0);
    ok = CreateWellKnownSid(WinBuiltinUsersSid, 0, 0, &n);
    put("observe wks.null-sid ");
    put(ok ? "TRUE" : "FALSE");
    put(" err=");
    putd(GetLastError());
    put(" size=");
    putd(n);
    put("\n");
    // CopySid: too small, and a source that is not valid.
    static BYTE bad[12] = {9, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0};
    n = sizeof wks_buf;
    CreateWellKnownSid(WinLocalSystemSid, 0, wks_buf, &n);
    static BYTE copy[SECURITY_MAX_SID_SIZE];
    SetLastError(0);
    ok = CopySid(8, copy, wks_buf);
    put("observe copysid.too-small ");
    put(ok ? "TRUE" : "FALSE");
    put(" err=");
    putd(GetLastError());
    put("\n");
    SetLastError(0);
    ok = CopySid(sizeof copy, copy, bad);
    put("observe copysid.invalid ");
    put(ok ? "TRUE" : "FALSE");
    put(" err=");
    putd(GetLastError());
    put("\n");
}

void entry(void) {
    token_family(); // first: the user's SID for the relations
    sddl_family();
    build_family();
    wks_family();
    put("observe done 1\n");
    ExitProcess(0);
}
