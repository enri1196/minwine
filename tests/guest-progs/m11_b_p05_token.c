// level: crt
// link: advapi32
//
// M11, D1300, self-checking (D49, oracle = no: Wine has no SeChangeNotify
// default, group list or restricted token as Learn describes): the token calls
// of ntdll, by Learn's contracts of the Win32 functions over them
// (DuplicateTokenEx, CreateRestrictedToken, AdjustTokenGroups,
// SetTokenInformation, PrivilegeCheck, AccessCheckByType), and what Windows
// gave (run 51923981536, D1401). "observe" lines are inferred rules, for a
// native run.
#include "m11_b_p05.h"

#ifndef CTMF_INCLUDE_APPCONTAINER
#define CTMF_INCLUDE_APPCONTAINER 1
#endif

typedef struct {
    DWORD count, control;
    LUID_AND_ATTRIBUTES p[2];
} Set;

typedef struct {
    ULONG_PTR count;
    SID_AND_ATTRIBUTES g[2];
} Groups;

FARPROC proc(const char *name) { return proc_of(name); }

static HANDLE open_token(ACCESS_MASK access) {
    HANDLE h = NULL;
    NT(ST, NtOpenProcessToken, HANDLE, ACCESS_MASK, HANDLE *)(GetCurrentProcess(), access, &h);
    return h;
}

static ULONG info[4096];
static ULONG need;

static ST ask(HANDLE t, int class, ULONG size) {
    return NT(ST, NtQueryInformationToken, HANDLE, int, void *, ULONG, ULONG *)(t, class, info, size, &need);
}

static ULONG number(HANDLE t, int class) { return ask(t, class, 4) == OK ? info[0] : 0xFFFFFFFF; }

/// The attributes of `sid` in `t`, or -1.
static LONG group(HANDLE t, void *sid, int class) {
    if (ask(t, class, sizeof info) != OK) return -2;
    TOKEN_GROUPS *g = (TOKEN_GROUPS *)info;
    for (DWORD i = 0; i < g->GroupCount; i++)
        if (EqualSid(g->Groups[i].Sid, sid)) return (LONG)g->Groups[i].Attributes;
    return -1;
}

static LONG privilege(HANDLE t, ULONG luid) {
    if (ask(t, TokenPrivileges, sizeof info) != OK) return -2;
    TOKEN_PRIVILEGES *p = (TOKEN_PRIVILEGES *)info;
    for (DWORD i = 0; i < p->PrivilegeCount; i++)
        if (p->Privileges[i].Luid.LowPart == luid) return (LONG)p->Privileges[i].Attributes;
    return -1;
}

static HANDLE copy(HANDLE t, ACCESS_MASK access, int level, int type, ST want) {
    SECURITY_QUALITY_OF_SERVICE qos = {sizeof qos, level, 0, 0};
    OBJECT_ATTRIBUTES oa;
    InitializeObjectAttributes(&oa, NULL, 0, NULL, NULL);
    oa.SecurityQualityOfService = &qos;
    HANDLE new = NULL;
    ST st = NT(ST, NtDuplicateToken, HANDLE, ACCESS_MASK, OBJECT_ATTRIBUTES *, BOOLEAN, int, HANDLE *)(
        t, access, &oa, FALSE, type, &new);
    if (st != want) printf("duplicate: 0x%08lx\n", st);
    check("duplicate", st == want);
    return new;
}

typedef struct {
    WORD level, sbz;
    GUID *type;
} Type;

static ACL *acl_of(BYTE *room, const DWORD (*aces)[2], AnySid **sids, GUID **types, int n) {
    ACL *acl = (ACL *)room;
    InitializeAcl(acl, 512, ACL_REVISION_DS);
    for (int i = 0; i < n; i++) {
        if (types[i])
            NT(ST, RtlAddAccessAllowedObjectAce, ACL *, ULONG, ULONG, ULONG, GUID *, GUID *, PSID)(
                acl, ACL_REVISION_DS, 0, aces[i][0], types[i], NULL, sids[i]);
        else
            AddAccessAllowedAce(acl, ACL_REVISION_DS, aces[i][0], sids[i]);
    }
    return acl;
}

static void access_checks(HANDLE client, AnySid *users, AnySid *stranger) {
    typedef ST(NTAPI * by_type_t)(void *, void *, HANDLE, ACCESS_MASK, Type *, ULONG, GENERIC_MAPPING *, PRIVILEGE_SET *,
                                  ULONG *, ACCESS_MASK *, ST *);
    by_type_t one = (by_type_t)(void *)proc("NtAccessCheckByType"),
              list = (by_type_t)(void *)proc("NtAccessCheckByTypeResultList");
    GUID root = {1, 0, 0, {0}}, name = {2, 0, 0, {0}}, phone = {3, 0, 0, {0}};
    Type types[3] = {{0, 0, &root}, {1, 0, &name}, {1, 0, &phone}};
    AnySid world = sid_of(1, 1, 0, 0, 0), self = sid_of(5, 1, 10, 0, 0);
    // Everyone reads (1), Users write (2) the name alone, and the object
    // itself does what 4 is.
    const DWORD masks[3][2] = {{1}, {2}, {4}};
    AnySid *sids[3] = {&world, users, &self};
    GUID *of[3] = {NULL, &name, NULL};
    BYTE room[512];
    SECURITY_DESCRIPTOR sd;
    InitializeSecurityDescriptor(&sd, SECURITY_DESCRIPTOR_REVISION);
    SetSecurityDescriptorOwner(&sd, stranger, FALSE);
    SetSecurityDescriptorGroup(&sd, stranger, FALSE);
    SetSecurityDescriptorDacl(&sd, TRUE, acl_of(room, masks, sids, of, 3), FALSE);
    GENERIC_MAPPING map = {1, 2, 0, 7};
    BYTE privileges[64];
    ULONG size = sizeof privileges;
    ACCESS_MASK granted[3] = {9, 9, 9};
    ST status[3] = {9, 9, 9};
    WANT(list(&sd, stranger, client, 3, types, 3, &map, (void *)privileges, &size, granted, status), OK);
    check("list", status[0] == E_DENIED && status[1] == OK && granted[1] == 3 && status[2] == E_DENIED);
    granted[1] = 9;
    WANT(one(&sd, stranger, client, 3, types, 3, &map, (void *)privileges, &size, granted, status), OK);
    check("one", status[0] == E_DENIED && granted[1] == 9);
    WANT(one(&sd, stranger, client, 1, types, 3, &map, (void *)privileges, &size, granted, status), OK);
    check("one-read", status[0] == OK && granted[0] == 1);
    WANT(one(&sd, stranger, client, 5, NULL, 0, &map, (void *)privileges, &size, granted, status), OK);
    check("not-self", status[0] == E_DENIED);
    WANT(one(&sd, users, client, 5, NULL, 0, &map, (void *)privileges, &size, granted, status), OK);
    check("self", status[0] == OK && granted[0] == 5);
    types[2].level = 3;
    WANT(one(&sd, NULL, client, 1, types, 3, &map, (void *)privileges, &size, granted, status), E_PARAM);
    types[2].level = 1;
    size = 4;
    WANT(one(&sd, NULL, client, 1, types, 3, &map, (void *)privileges, &size, granted, status), E_SMALL);
    check("privilege-size", size == 20);
    WANT(one(&sd, NULL, STALE_HANDLE, 1, types, 3, &map, (void *)privileges, &size, granted, status), E_HANDLE_);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    static const char *const names[] = {"DuplicateToken",    "SetInformationToken",
                                        "FilterToken",       "AdjustGroupsToken",
                                        "PrivilegeCheck",    "AccessCheckByType",
                                        "CompareTokens",     "AccessCheckByTypeResultList",
                                        "ImpersonateAnonymousToken"};
    twins(names, 9);
    FN(ST, NtFilterToken, HANDLE, ULONG, void *, void *, void *, HANDLE *);
    FN(ST, NtAdjustGroupsToken, HANDLE, BOOLEAN, void *, ULONG, void *, ULONG *);
    FN(ST, NtSetInformationToken, HANDLE, int, void *, ULONG);
    FN(ST, NtPrivilegeCheck, HANDLE, void *, BOOLEAN *);
    FN(ST, NtCompareTokens, HANDLE, HANDLE, BOOLEAN *);
    FN(ST, NtImpersonateAnonymousToken, HANDLE);
    AnySid world = sid_of(1, 1, 0, 0, 0), users = sid_of(5, 2, 32, 545, 0), stranger = sid_of(5, 2, 32, 2457, 0);
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);

    // The process's own token, with every right.
    HANDLE own = open_token(TOKEN_ALL_ACCESS), query = open_token(TOKEN_QUERY);
    check("open-all-access", own && query);

    // What it says of itself.
    TOKEN_STATISTICS *st = (TOKEN_STATISTICS *)info;
    WANT(ask(own, TokenStatistics, sizeof info), OK);
    DWORD groups = st->GroupCount, privileges = st->PrivilegeCount;
    LUID modified = st->ModifiedId;
    check("statistics", need == sizeof *st && st->TokenType == TokenPrimary && groups && privileges);
    WANT(ask(own, TokenGroups, 4), E_SMALL);
    WANT(ask(own, TokenGroups, need), OK);
    check("group-count", info[0] == groups);
    check("group-world", group(own, &world, TokenGroups) == 7);
    check("group-stranger", group(own, &stranger, TokenGroups) == -1);
    check("privilege-notify", privilege(own, 23) == 3);
    WANT(ask(own, TokenGroupsAndPrivileges, sizeof info), OK);
    TOKEN_GROUPS_AND_PRIVILEGES *both = (TOKEN_GROUPS_AND_PRIVILEGES *)info;
    // Not all of this on Windows (run 52106714478): perhaps the user's SID is
    // counted with the groups', as minwine now does (inferred, D1417).
    observe("groups-only", both->SidCount == groups && both->PrivilegeCount == privileges &&
                               IsValidSid(both->Sids[0].Sid) && IsValidSid(both->Sids[groups - 1].Sid) &&
                               both->RestrictedSidCount == 0);
    check("no-restricted-sids", both->RestrictedSids == NULL);
    check("sids-length", both->SidLength != 0);
    check("privileges-length-is-their-entries", both->PrivilegeLength == 12 * privileges);
    int notify = 0;
    for (DWORD i = 0; i < privileges; i++) notify |= both->Privileges[i].Luid.LowPart == 23;
    check("privileges-of-both", notify);
    WANT(ask(own, TokenLogonSid, sizeof info), OK);
    check("logon-sid", info[0] == 1 && (((TOKEN_GROUPS *)info)->Groups[0].Attributes & SE_GROUP_LOGON_ID) ==
                                           (DWORD)SE_GROUP_LOGON_ID);
    check("numbers", number(own, TokenType) == TokenPrimary && ask(own, TokenHasRestrictions, 1) == OK && *(BYTE *)info == 0 &&
                         number(own, TokenIsAppContainer) == 0 && number(own, TokenUIAccess) == 0);
    WANT(ask(own, TokenImpersonationLevel, 4), E_INFO_CLASS);
    WANT(ask(own, 0, 4), E_INFO_CLASS);
    observe("origin", ask(own, TokenOrigin, 8) == OK ? info[0] : 0);
    observe("mandatory-policy", number(own, TokenMandatoryPolicy));
    observe("source", (DWORD)ask(query, TokenSource, 16));
    // A TOKEN_ELEVATION's length only, and one byte.
    check("elevation-length", ask(own, TokenElevation, sizeof info) == E_INFO_LENGTH && need == 4);
    check("has-restrictions-length", ask(own, TokenHasRestrictions, sizeof info) == OK && need == 1);

    // Copies.
    HANDLE client = copy(own, 0, SecurityImpersonation, TokenImpersonation, OK);
    check("copy-kind", number(client, TokenType) == TokenImpersonation &&
                           number(client, TokenImpersonationLevel) == SecurityImpersonation);
    copy(query, 0, SecurityImpersonation, TokenImpersonation, E_DENIED);
    copy(event, 0, SecurityImpersonation, TokenImpersonation, E_TYPE);
    copy(STALE_HANDLE, 0, SecurityImpersonation, TokenImpersonation, E_HANDLE_);
    copy(own, 0, SecurityImpersonation, 7, E_PARAM);
    HANDLE identify = copy(client, 0, SecurityIdentification, TokenImpersonation, OK);
    copy(identify, 0, SecurityImpersonation, TokenImpersonation, E_LEVEL);
    copy(identify, 0, SecurityAnonymous, TokenPrimary, E_LEVEL);
    BOOLEAN equal = 9;
    WANT(NtCompareTokens(own, client, &equal), OK);
    check("compare-copy", equal == 1);
    WANT(NtCompareTokens(own, event, &equal), E_TYPE);

    // Privileges.
    Set set = {2, PRIVILEGE_SET_ALL_NECESSARY, {{{23, 0}, 0}, {{19, 0}, 0}}};
    BOOLEAN yes = 9;
    WANT(NtPrivilegeCheck(client, &set, &yes), OK);
    check("all-necessary", yes == 0 && set.p[0].Attributes == SE_PRIVILEGE_USED_FOR_ACCESS && !set.p[1].Attributes);
    set.control = 0;
    WANT(NtPrivilegeCheck(client, &set, &yes), OK);
    check("any", yes == 1);
    WANT(NtPrivilegeCheck(event, &set, &yes), E_TYPE);
    WANT(NtPrivilegeCheck(client, NULL, &yes), E_AV);
    TOKEN_PRIVILEGES on = {1, {{{19, 0}, SE_PRIVILEGE_ENABLED}}};
    check("adjust-copy", AdjustTokenPrivileges(client, FALSE, &on, 0, NULL, NULL) && privilege(client, 19) == 2 &&
                             privilege(own, 19) == 0);
    WANT(NtCompareTokens(own, client, &equal), OK);
    check("compare-changed", equal == 0);

    // Filtered.
    Groups disable = {2, {{&users, 0}, {&stranger, 0}}}, restrict_to = {2, {{&world, 0}, {&users, 0}}};
    TOKEN_PRIVILEGES gone = {1, {{{19, 0}, 0}}};
    HANDLE r = NULL;
    WANT(NtFilterToken(own, 0, &disable, &gone, &restrict_to, &r), OK);
    check("deny-only", group(r, &users, TokenGroups) == SE_GROUP_USE_FOR_DENY_ONLY &&
                           group(own, &users, TokenGroups) == 7);
    check("deleted", privilege(r, 19) == -1 && privilege(r, 23) == 3);
    // Windows' 32-bit ntdll does not have TokenIsRestricted (40).
    check("restricted-sids", ask(r, TokenRestrictedSids, sizeof info) == OK && info[0] == 2 &&
                                 (sizeof(void *) == 8 ? number(r, 40) == 1 : ask(r, 40, 4) == E_INFO_CLASS));
    HANDLE least = NULL;
    WANT(NtFilterToken(own, DISABLE_MAX_PRIVILEGE, NULL, NULL, NULL, &least), OK);
    check("max-privilege", ask(least, TokenPrivileges, sizeof info) == OK && info[0] == 1);
    restrict_to.g[0].Attributes = 4;
    WANT(NtFilterToken(own, 0, NULL, NULL, &restrict_to, &r), E_PARAM);
    // Nothing in both lists: no such token.
    Groups none = {1, {{&stranger, 0}}};
    restrict_to.g[0].Attributes = 0;
    HANDLE strict = NULL;
    WANT(NtFilterToken(own, 0, NULL, NULL, &restrict_to, &strict), OK);
    WANT(NtFilterToken(strict, 0, NULL, NULL, &none, &r), E_PARAM);
    WANT(NtFilterToken(strict, WRITE_RESTRICTED, NULL, NULL, &restrict_to, &r), E_PARAM);
    WANT(NtFilterToken(query, 0, NULL, NULL, NULL, &r), E_DENIED);
    WANT(NtFilterToken(event, 0, NULL, NULL, NULL, &r), E_TYPE);

    // Groups adjusted.
    Groups off = {1, {{&users, 0}}}, enable = {2, {{&users, SE_GROUP_ENABLED}, {&stranger, SE_GROUP_ENABLED}}};
    BYTE before[256];
    WANT(NtAdjustGroupsToken(own, FALSE, &off, 0, NULL, NULL), E_MANDATORY);
    WANT(NtAdjustGroupsToken(own, FALSE, &enable, sizeof before, before, &need), S_NOT_ALL);
    check("previous", *(DWORD *)before == 0);
    WANT(NtAdjustGroupsToken(least, TRUE, NULL, 0, NULL, NULL), OK);
    WANT(NtAdjustGroupsToken(query, TRUE, NULL, 0, NULL, NULL), E_DENIED);

    // Set.
    TOKEN_PRIMARY_GROUP primary = {&users};
    WANT(NtSetInformationToken(own, TokenPrimaryGroup, &primary, sizeof primary), OK);
    check("primary-group", ask(own, TokenPrimaryGroup, sizeof info) == OK &&
                               EqualSid(((TOKEN_PRIMARY_GROUP *)info)->PrimaryGroup, &users));
    primary.PrimaryGroup = &stranger;
    WANT(NtSetInformationToken(own, TokenPrimaryGroup, &primary, sizeof primary), E_PRIMARY_GROUP);
    TOKEN_OWNER owner = {&stranger};
    WANT(NtSetInformationToken(own, TokenOwner, &owner, sizeof owner), E_OWNER);
    ask(own, TokenUser, sizeof info);
    AnySid user;
    CopySid(sizeof user, &user, ((TOKEN_USER *)info)->User.Sid);
    owner.Owner = &user;
    WANT(NtSetInformationToken(own, TokenOwner, &owner, sizeof owner), OK);
    BYTE room[64];
    TOKEN_DEFAULT_DACL dacl = {(ACL *)room};
    InitializeAcl(dacl.DefaultDacl, sizeof room, ACL_REVISION);
    AddAccessAllowedAce(dacl.DefaultDacl, ACL_REVISION, GENERIC_ALL, &user);
    WANT(NtSetInformationToken(own, TokenDefaultDacl, &dacl, sizeof dacl), OK);
    check("default-dacl", ask(own, TokenDefaultDacl, sizeof info) == OK &&
                              ((TOKEN_DEFAULT_DACL *)info)->DefaultDacl->AceCount == 1);
    WANT(ask(own, TokenStatistics, sizeof info), OK);
    check("modified", memcmp(&modified, &st->ModifiedId, sizeof modified) != 0);
    AnySid low = sid_of(16, 1, 0x1000, 0, 0), high = sid_of(16, 1, 0x4000, 0, 0);
    TOKEN_MANDATORY_LABEL label = {{&low, SE_GROUP_INTEGRITY}};
    WANT(NtSetInformationToken(least, TokenIntegrityLevel, &label, sizeof label), OK);
    check("low", ask(least, TokenIntegrityLevel, sizeof info) == OK &&
                     *GetSidSubAuthority(((TOKEN_MANDATORY_LABEL *)info)->Label.Sid, 0) == 0x1000);
    label.Label.Sid = &high;
    WANT(NtSetInformationToken(least, TokenIntegrityLevel, &label, sizeof label), E_NOT_HELD);
    DWORD session = 1;
    WANT(NtSetInformationToken(own, TokenSessionId, &session, sizeof session), E_NOT_HELD);
    WANT(NtSetInformationToken(own, TokenStatistics, info, 56), E_INFO_CLASS);
    WANT(NtSetInformationToken(own, TokenOwner, &owner, 2), E_INFO_LENGTH);
    WANT(NtSetInformationToken(query, TokenOwner, &owner, sizeof owner), E_DENIED);

    // Access by type, and by a restricted token.
    access_checks(client, &users, &stranger);

    // Impersonating.
    WANT(NtImpersonateAnonymousToken(GetCurrentThread()), OK);
    HANDLE thread = NULL;
    check("anonymous", OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &thread) &&
                           ask(thread, TokenUser, sizeof info) == OK &&
                           *GetSidSubAuthority(((TOKEN_USER *)info)->User.Sid, 0) == 7);
    BOOL member = 9;
    check("anonymous-member", CheckTokenMembership(NULL, &users, &member) && member == 0);
    RevertToSelf();
    WANT(NtImpersonateAnonymousToken(event), E_TYPE);
    WANT(NT(ST, NtSetInformationThread, HANDLE, int, void *, ULONG)(GetCurrentThread(), 5, &client, sizeof client), OK);
    check("set-thread-token", CheckTokenMembership(NULL, &users, &member) && member == 1);
    RevertToSelf();
    check("member", CheckTokenMembership(client, &users, &member) && member == 1);
    member = 9;
    check("member-primary", !CheckTokenMembership(own, &users, &member) && GetLastError() == ERROR_NO_IMPERSONATION_TOKEN);
    BOOL(WINAPI * ex)(HANDLE, PSID, DWORD, BOOL *) =
        (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "CheckTokenMembershipEx");
    check("member-ex", ex(client, &users, CTMF_INCLUDE_APPCONTAINER, &member) && member == 1);
    check("member-ex-flags", !ex(client, &users, 0x80, &member) && GetLastError() == ERROR_INVALID_PARAMETER);
    check("close", CloseHandle(own) && CloseHandle(query) && CloseHandle(client));
    return fails != 0;
}
