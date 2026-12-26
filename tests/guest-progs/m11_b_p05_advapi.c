// level: crt
// link: advapi32
//
// M11, D1301 (amends D1281), self-checking (D49, oracle = no: the token rules
// of D1300 are Learn's, which Wine does not follow in full): advapi32's
// functions over the token calls, by Learn's pages of DuplicateToken,
// DuplicateTokenEx, SetTokenInformation, PrivilegeCheck, AdjustTokenGroups,
// CreateRestrictedToken, ImpersonateAnonymousToken, ImpersonateLoggedOnUser,
// IsTokenRestricted, AccessCheckByType and AccessCheckByTypeResultList, and by
// what Windows gave (run 51923981536, D1331).
// "observe" lines are inferred rules, for a native run.
#include "m11_b_p08.h"

#define STALE ((HANDLE)(ULONG_PTR)0x7770)

static BYTE info[8192] __attribute__((aligned(16)));

static int ask(HANDLE t, TOKEN_INFORMATION_CLASS class) {
    DWORD n;
    return GetTokenInformation(t, class, info, sizeof info, &n);
}

static DWORD number(HANDLE t, TOKEN_INFORMATION_CLASS class) {
    DWORD v = 99, n;
    return GetTokenInformation(t, class, &v, sizeof v, &n) ? v : 0xFFFFFFFF;
}

/// The attributes of `sid` in `t`'s groups, or -1.
static LONG group(HANDLE t, void *sid) {
    if (!ask(t, TokenGroups)) return -2;
    TOKEN_GROUPS *g = (TOKEN_GROUPS *)info;
    for (DWORD i = 0; i < g->GroupCount; i++)
        if (EqualSid(g->Groups[i].Sid, sid)) return (LONG)g->Groups[i].Attributes;
    return -1;
}

static int has_privilege(HANDLE t, DWORD luid) {
    if (!ask(t, TokenPrivileges)) return -1;
    TOKEN_PRIVILEGES *p = (TOKEN_PRIVILEGES *)info;
    for (DWORD i = 0; i < p->PrivilegeCount; i++)
        if (p->Privileges[i].Luid.LowPart == luid) return 1;
    return 0;
}

static int inherits(HANDLE h) {
    DWORD flags = 0;
    return GetHandleInformation(h, &flags) && flags & HANDLE_FLAG_INHERIT;
}

/// The token this thread impersonates with, opened for a query, or NULL.
static HANDLE of_thread(void) {
    HANDLE t = NULL;
    return OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t) ? t : NULL;
}

/// A failure leaves the handle alone in a 64-bit program. In a 32-bit one
/// Windows wrote something there (run 51923981536, D1331).
static void no_handle(const char *what, HANDLE none) {
#ifdef _WIN64
    check(what, none == (HANDLE)1);
#else
    observe(what, (ULONG_PTR)none);
#endif
}

static void copies(HANDLE own, HANDLE query) {
    HANDLE h = NULL, event = CreateEventW(NULL, TRUE, FALSE, NULL);
    check("duplicate", DuplicateToken(own, SecurityIdentification, &h) && h && !inherits(h));
    check("duplicate-kind", number(h, TokenType) == TokenImpersonation &&
                                number(h, TokenImpersonationLevel) == SecurityIdentification);
    // The handle has TOKEN_IMPERSONATE and TOKEN_QUERY only.
    HANDLE none = (HANDLE)1;
    check("duplicate-rights", SetThreadToken(NULL, h) && RevertToSelf() &&
                                  FAILS(DuplicateToken(h, SecurityIdentification, &none), ERROR_ACCESS_DENIED));
    no_handle("duplicate-no-handle", none);
    check("duplicate-query-only", FAILS(DuplicateToken(query, SecurityImpersonation, &none), ERROR_ACCESS_DENIED));
    check("duplicate-stale", FAILS(DuplicateToken(STALE, SecurityImpersonation, &none), ERROR_INVALID_HANDLE));
    check("duplicate-event", FAILS(DuplicateToken(event, SecurityImpersonation, &none), ERROR_INVALID_HANDLE));
    check("duplicate-level", !DuplicateToken(own, 9, &none));
    observe("duplicate-level-error", GetLastError());
    CloseHandle(h);

    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE low = NULL, primary = NULL;
    check("ex", DuplicateTokenEx(own, 0, &sa, SecurityIdentification, TokenImpersonation, &low) && inherits(low));
    // Access 0 is that of the existing handle, TOKEN_DUPLICATE with it.
    check("ex-same-access", DuplicateTokenEx(low, TOKEN_QUERY, NULL, SecurityIdentification, TokenImpersonation, &h) &&
                                !inherits(h) && number(h, TokenImpersonationLevel) == SecurityIdentification);
    check("ex-access", FAILS(DuplicateTokenEx(h, 0, NULL, SecurityIdentification, TokenImpersonation, &none),
                             ERROR_ACCESS_DENIED));
    CloseHandle(h);
    check("ex-higher", FAILS(DuplicateTokenEx(low, 0, NULL, SecurityImpersonation, TokenImpersonation, &none),
                             ERROR_BAD_IMPERSONATION_LEVEL));
    check("ex-primary-of-low", FAILS(DuplicateTokenEx(low, 0, NULL, SecurityImpersonation, TokenPrimary, &none),
                                     ERROR_BAD_IMPERSONATION_LEVEL));
    check("ex-kind", FAILS(DuplicateTokenEx(own, 0, NULL, SecurityImpersonation, 7, &none), ERROR_INVALID_PARAMETER));
    check("ex-primary", DuplicateTokenEx(own, MAXIMUM_ALLOWED, NULL, SecurityImpersonation, TokenPrimary, &primary) &&
                            number(primary, TokenType) == TokenPrimary);
    CloseHandle(primary);
    CloseHandle(low);
    CloseHandle(event);
}

static void set(HANDLE own, HANDLE query) {
    AnySid users = sid_of(5, 2, 32, 545, 0, 0, 0), stranger = sid_of(5, 2, 32, 2457, 0, 0, 0),
           low = sid_of(16, 1, 0x1000, 0, 0, 0, 0), high = sid_of(16, 1, 0x4000, 0, 0, 0, 0);
    HANDLE t = NULL;
    DuplicateTokenEx(own, 0, NULL, SecurityImpersonation, TokenPrimary, &t);
    TOKEN_PRIMARY_GROUP primary = {&users};
    check("set-group", SetTokenInformation(t, TokenPrimaryGroup, &primary, sizeof primary) && ask(t, TokenPrimaryGroup) &&
                           EqualSid(((TOKEN_PRIMARY_GROUP *)info)->PrimaryGroup, &users));
    primary.PrimaryGroup = &stranger;
    check("set-group-stranger",
          FAILS(SetTokenInformation(t, TokenPrimaryGroup, &primary, sizeof primary), ERROR_INVALID_PRIMARY_GROUP));
    TOKEN_OWNER owner = {&stranger};
    check("set-owner-stranger", FAILS(SetTokenInformation(t, TokenOwner, &owner, sizeof owner), ERROR_INVALID_OWNER));
    check("set-short", !SetTokenInformation(t, TokenOwner, &owner, 2));
    observe("set-short-error", GetLastError());
    BYTE room[64];
    TOKEN_DEFAULT_DACL dacl = {(ACL *)room};
    InitializeAcl(dacl.DefaultDacl, sizeof room, ACL_REVISION);
    AddAccessAllowedAce(dacl.DefaultDacl, ACL_REVISION, GENERIC_ALL, &users);
    check("set-dacl", SetTokenInformation(t, TokenDefaultDacl, &dacl, sizeof dacl) && ask(t, TokenDefaultDacl) &&
                          ((TOKEN_DEFAULT_DACL *)info)->DefaultDacl->AceCount == 1);
    TOKEN_MANDATORY_LABEL label = {{&low, SE_GROUP_INTEGRITY}};
    check("set-low", SetTokenInformation(t, TokenIntegrityLevel, &label, sizeof label) && ask(t, TokenIntegrityLevel) &&
                         last_rid(((TOKEN_MANDATORY_LABEL *)info)->Label.Sid) == 0x1000);
    label.Label.Sid = &high;
    check("set-high",
          FAILS(SetTokenInformation(t, TokenIntegrityLevel, &label, sizeof label), ERROR_PRIVILEGE_NOT_HELD));
    DWORD session = 1;
    check("set-session", FAILS(SetTokenInformation(t, TokenSessionId, &session, sizeof session), ERROR_PRIVILEGE_NOT_HELD));
    check("set-type", FAILS(SetTokenInformation(t, TokenType, &session, sizeof session), ERROR_INVALID_PARAMETER));
    check("set-query-only",
          FAILS(SetTokenInformation(query, TokenOwner, &owner, sizeof owner), ERROR_ACCESS_DENIED));
    CloseHandle(t);
}

static void privileges(HANDLE own) {
    struct {
        PRIVILEGE_SET set;
        LUID_AND_ATTRIBUTES more;
    } two = {{2, PRIVILEGE_SET_ALL_NECESSARY, {{{23, 0}, 0}}}, {{19, 0}, 0}};
    HANDLE client = NULL;
    DuplicateToken(own, SecurityIdentification, &client);
    BOOL yes = 99;
    check("privileges-all", PrivilegeCheck(client, &two.set, &yes) && yes == FALSE &&
                                two.set.Privilege[0].Attributes == SE_PRIVILEGE_USED_FOR_ACCESS);
    two.set.Control = 0;
    check("privileges-any", PrivilegeCheck(client, &two.set, &yes) && yes == TRUE);
    yes = 99;
    // The result is written on failure too.
    check("privileges-stale", FAILS(PrivilegeCheck(STALE, &two.set, &yes), ERROR_INVALID_HANDLE) && yes != 99);
    observe("privileges-stale-result", yes);
    CloseHandle(client);
    DuplicateToken(own, SecurityAnonymous, &client);
    check("privileges-anonymous-level", FAILS(PrivilegeCheck(client, &two.set, &yes), ERROR_BAD_IMPERSONATION_LEVEL));
    CloseHandle(client);
    observe("privileges-primary", PrivilegeCheck(own, &two.set, &yes));
}

static void groups(HANDLE own, HANDLE query) {
    AnySid users = sid_of(5, 2, 32, 545, 0, 0, 0), stranger = sid_of(5, 2, 32, 2457, 0, 0, 0);
    TOKEN_GROUPS one = {1, {{&users, 0}}};
    DWORD need = 0;
    BYTE before[256];
    check("groups-mandatory", FAILS(AdjustTokenGroups(own, FALSE, &one, 0, NULL, NULL), ERROR_CANT_DISABLE_MANDATORY));
    one.Groups[0].Attributes = SE_GROUP_ENABLED;
    SetLastError(0xDEAD);
    check("groups-enabled", AdjustTokenGroups(own, FALSE, &one, sizeof before, (void *)before, &need) &&
                                ((TOKEN_GROUPS *)before)->GroupCount == 0);
    observe("groups-enabled-error", GetLastError());
    check("groups-previous-size", need == sizeof(void *));
    one.Groups[0].Sid = &stranger;
    check("groups-stranger", AdjustTokenGroups(own, FALSE, &one, 0, NULL, NULL));
    observe("groups-stranger-error", GetLastError());
    check("groups-reset", AdjustTokenGroups(own, TRUE, NULL, 0, NULL, NULL));
    check("groups-query-only", FAILS(AdjustTokenGroups(query, TRUE, NULL, 0, NULL, NULL), ERROR_ACCESS_DENIED));
}

typedef struct {
    WORD level, reserved;
    GUID *type;
} Type;

/// Client `t`'s access `want` to `sd`: granted, or 0 with the last error.
static DWORD access(HANDLE t, PSECURITY_DESCRIPTOR sd, DWORD want) {
    GENERIC_MAPPING map = {1, 2, 0, 7};
    BYTE set[64];
    DWORD size = sizeof set, got = 0;
    BOOL ok = 99;
    if (!AccessCheckByType(sd, NULL, t, want, NULL, 0, &map, (void *)set, &size, &got, &ok)) return 0xFFFFFFFF;
    return ok ? got : 0;
}

static void restricted(HANDLE own, HANDLE query) {
    AnySid world = sid_of(1, 1, 0, 0, 0, 0, 0), users = sid_of(5, 2, 32, 545, 0, 0, 0),
           stranger = sid_of(5, 2, 32, 2457, 0, 0, 0);
    SID_AND_ATTRIBUTES off[2] = {{&users, 0}, {&stranger, 0}}, only[1] = {{&world, 0}};
    LUID_AND_ATTRIBUTES gone[1] = {{{19, 0}, 0}};
    HANDLE r = NULL, client = NULL, none = (HANDLE)1;
    check("restrict-off", CreateRestrictedToken(own, 0, 2, off, 1, gone, 0, NULL, &r) &&
                              group(r, &users) == SE_GROUP_USE_FOR_DENY_ONLY && has_privilege(own, 19) == 1 &&
                              has_privilege(r, 19) == 0 && has_privilege(r, 23) == 1 &&
                              number(r, TokenType) == TokenPrimary);
    // FALSE is an answer, and leaves the last error alone.
    SetLastError(0xDEAD);
    check("restrict-off-not-restricted", !IsTokenRestricted(r) && GetLastError() == 0xDEAD);
    // A deny-only group is not enabled again (Learn).
    TOKEN_GROUPS on = {1, {{&users, SE_GROUP_ENABLED}}};
    check("restrict-deny-only", FAILS(AdjustTokenGroups(r, FALSE, &on, 0, NULL, NULL), ERROR_CANT_ENABLE_DENY_ONLY));
    DuplicateToken(r, SecurityImpersonation, &client);
    PSECURITY_DESCRIPTOR sd = parse(L"O:SYG:SYD:(A;;0x1;;;WD)(A;;0x2;;;BU)"), denied = parse(L"O:SYG:SYD:(D;;0x1;;;BU)(A;;0x1;;;WD)");
    check("restrict-off-access", access(client, sd, 1) == 1 && FAILS(access(client, sd, 2), ERROR_ACCESS_DENIED) &&
                                     FAILS(access(client, denied, 1), ERROR_ACCESS_DENIED));
    CloseHandle(client);
    CloseHandle(r);
    check("restrict-only", CreateRestrictedToken(own, 0, 0, off, 0, gone, 1, only, &r) && IsTokenRestricted(r) &&
                               group(r, &users) == 7);
    DuplicateToken(r, SecurityImpersonation, &client);
    check("restrict-only-access", access(client, sd, 1) == 1 && FAILS(access(client, sd, 2), ERROR_ACCESS_DENIED));
    // What a restricted token is copied to is restricted, for a thread too.
    HANDLE now = NULL;
    check("restrict-thread", ImpersonateLoggedOnUser(r) && (now = of_thread()) && IsTokenRestricted(now));
    RevertToSelf();
    CloseHandle(now);
    CloseHandle(client);
    CloseHandle(r);
    check("restrict-max", CreateRestrictedToken(own, DISABLE_MAX_PRIVILEGE, 0, NULL, 0, NULL, 0, NULL, &r) &&
                              has_privilege(r, 23) == 1 && has_privilege(r, 19) == 0);
    CloseHandle(r);
    only[0].Attributes = SE_GROUP_ENABLED;
    check("restrict-attributes",
          FAILS(CreateRestrictedToken(own, 0, 0, NULL, 0, NULL, 1, only, &none), ERROR_INVALID_PARAMETER));
    // A flag that has no meaning is ignored.
    check("restrict-flags", CreateRestrictedToken(own, 0x100, 0, NULL, 0, NULL, 0, NULL, &r) && CloseHandle(r));
    check("restrict-query-only",
          FAILS(CreateRestrictedToken(query, 0, 0, NULL, 0, NULL, 0, NULL, &none), ERROR_ACCESS_DENIED));
    no_handle("restrict-no-handle", none);
    LocalFree(sd);
    LocalFree(denied);
}

static void impersonate(HANDLE own) {
    HANDLE now = NULL, event = CreateEventW(NULL, TRUE, FALSE, NULL);
    // A primary token is duplicated, at SecurityImpersonation.
    check("logged-on", ImpersonateLoggedOnUser(own) && (now = of_thread()) && number(now, TokenType) == TokenImpersonation &&
                           number(now, TokenImpersonationLevel) == SecurityImpersonation);
    CloseHandle(now);
    RevertToSelf();
    check("anonymous", ImpersonateAnonymousToken(GetCurrentThread()) && (now = of_thread()) && ask(now, TokenUser) &&
                           last_rid(((TOKEN_USER *)info)->User.Sid) == 7);
    observe("anonymous-level", number(now, TokenImpersonationLevel));
    CloseHandle(now);
    RevertToSelf();
    check("anonymous-over", !of_thread() && GetLastError() == ERROR_NO_TOKEN);
    check("anonymous-event", FAILS(ImpersonateAnonymousToken(event), ERROR_INVALID_HANDLE));
    CloseHandle(event);
}

static void by_type(HANDLE own) {
    GUID root = {1, 0, 0, {0}}, name = {2, 0, 0, {0}}, phone = {3, 0, 0, {0}};
    Type types[3] = {{0, 0, &root}, {1, 0, &name}, {1, 0, &phone}};
    AnySid stranger = sid_of(5, 2, 32, 2457, 0, 0, 0), users = sid_of(5, 2, 32, 545, 0, 0, 0);
    // Everyone reads (1), Users write (2) the name alone, and the object
    // itself does what 4 is.
    PSECURITY_DESCRIPTOR sd = parse(L"O:SYG:SYD:(A;;0x1;;;WD)(OA;;0x2;00000002-0000-0000-0000-000000000000;;BU)(A;;0x4;;;PS)");
    GENERIC_MAPPING map = {1, 2, 0, 7};
    BYTE set[64];
    DWORD size = sizeof set, got[3] = {9, 9, 9}, status[3] = {9, 9, 9};
    BOOL ok = 99;
    OBJECT_TYPE_LIST *list = (OBJECT_TYPE_LIST *)types;
    HANDLE client = NULL;
    DuplicateToken(own, SecurityIdentification, &client);
    check("types-read", AccessCheckByType(sd, NULL, client, 1, list, 3, &map, (void *)set, &size, got, &ok) && ok == TRUE &&
                            got[0] == 1 && got[1] == 9);
    SetLastError(0);
    check("types-denied", AccessCheckByType(sd, NULL, client, 2, list, 3, &map, (void *)set, &size, got, &ok) &&
                              ok == FALSE && GetLastError() == ERROR_ACCESS_DENIED);
    check("types-self", AccessCheckByType(sd, &users, client, 4, NULL, 0, &map, (void *)set, &size, got, &ok) && ok == TRUE &&
                            got[0] == 4);
    check("types-not-self", AccessCheckByType(sd, &stranger, client, 4, NULL, 0, &map, (void *)set, &size, got, &ok) &&
                                ok == FALSE);
    check("list", AccessCheckByTypeResultList(sd, NULL, client, 3, list, 3, &map, (void *)set, &size, got, status) &&
                      status[1] == 0 && got[1] == 3 && status[0] && status[2]);
    observe("list-status", status[0]);
    check("list-granted", got[0] == 1);
    status[0] = got[0] = 9;
    types[2].level = 3;
    check("list-no-tree",
          FAILS(AccessCheckByTypeResultList(sd, NULL, client, 3, list, 3, &map, (void *)set, &size, got, status),
                ERROR_INVALID_PARAMETER) && status[0] == 9 && got[0] == 9);
    ok = 99;
    check("types-no-tree", FAILS(AccessCheckByType(sd, NULL, client, 3, list, 3, &map, (void *)set, &size, got, &ok),
                                 ERROR_INVALID_PARAMETER) && ok == 99);
    types[2].level = 1;
    check("types-primary", FAILS(AccessCheckByType(sd, NULL, own, 1, list, 3, &map, (void *)set, &size, got, &ok),
                                 ERROR_NO_IMPERSONATION_TOKEN));
    size = 4;
    check("types-small", FAILS(AccessCheckByType(sd, NULL, client, 1, list, 3, &map, (void *)set, &size, got, &ok),
                               ERROR_INSUFFICIENT_BUFFER) && size == sizeof(PRIVILEGE_SET));
    CloseHandle(client);
    LocalFree(sd);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    HANDLE own = NULL, query = NULL;
    check("open", OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &own) &&
                      OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &query));
    copies(own, query);
    set(own, query);
    privileges(own);
    groups(own, query);
    restricted(own, query);
    impersonate(own);
    by_type(own);
    check("close", CloseHandle(own) && CloseHandle(query));
    return finish();
}
