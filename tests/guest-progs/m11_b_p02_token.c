// level: crt
// link: advapi32
//
// M11, D1163, self-checking (D49, oracle = no): ntdll's functions on tokens
// and privileges, by Learn's and phnt's contracts. "observe" lines are
// inferred rules, or what depends on the user, for a native run.
#include "m11_b_p02.h"

#define IS(call, want) ((call) == (want))
#define SHUTDOWN 19
#define NOTIFY 23
#define SECURITY 8
#define TIME_ZONE 34

/// Is `privilege` enabled? The question RtlNewSecurityGrantedAccess asks of
/// SeSecurityPrivilege: enabling it with no room for its previous state
/// changes nothing, and fails if it is disabled.
static int enabled(HANDLE token, DWORD privilege) {
    TOKEN_PRIVILEGES new = {1, {{{privilege, 0}, SE_PRIVILEGE_ENABLED}}};
    DWORD none = 9, need = 0;
    ST st = NT(ST, NtAdjustPrivilegesToken, HANDLE, BOOLEAN, void *, ULONG, void *, ULONG *)(token, FALSE, &new, 4, &none,
                                                                                             &need);
    return st == OK ? 1 : st == E_SMALL ? 0 : -1;
}

typedef ST(NTAPI *acquire_t)(ULONG *, ULONG, ULONG, void **);
typedef struct {
    ULONG privilege;
    ST st;
    void *state;
} Acquire;

static DWORD WINAPI acquire_there(void *p) {
    Acquire *a = p;
    a->st = ((acquire_t)(void *)proc_of("RtlAcquirePrivilege"))(&a->privilege, 1, 2, &a->state);
    return 0;
}

/// Acquire on another thread, which is gone when this returns.
static void on_a_thread(Acquire *a) {
    HANDLE t = CreateThread(NULL, 0, acquire_there, a, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    FN(ST, RtlAdjustPrivilege, ULONG, BOOLEAN, BOOLEAN, BOOLEAN *);
    FN(ST, RtlAcquirePrivilege, ULONG *, ULONG, ULONG, void **);
    FN(void, RtlReleasePrivilege, void *);
    FN(ST, RtlRemovePrivileges, HANDLE, ULONG *, ULONG);
    FN(ST, RtlImpersonateSelf, int);
    FN(ST, RtlImpersonateSelfEx, int, ACCESS_MASK, HANDLE *);
    FN(ST, RtlCheckTokenMembership, HANDLE, PSID, BOOLEAN *);
    FN(ST, RtlCheckTokenMembershipEx, HANDLE, PSID, ULONG, BOOLEAN *);
    FN(ST, RtlCheckSandboxedToken, HANDLE, BOOLEAN *);
    FN(ST, RtlIsUntrustedObject, HANDLE, void *, BOOLEAN *);
    FN(ST, RtlQueryTokenHostIdAsUlong64, HANDLE, ULONG64 *);
    FN(ST, RtlMapSecurityErrorToNtStatus, LONG);
    FN(BOOLEAN, RtlTestProtectedAccess, UCHAR, UCHAR);
    FN(ST, RtlNewSecurityGrantedAccess, ACCESS_MASK, PRIVILEGE_SET *, ULONG *, HANDLE, GENERIC_MAPPING *, ACCESS_MASK *);
    FN(ST, RtlDefaultNpAcl, ACL **);
    FN(BOOLEAN, RtlFreeHeap, HANDLE, ULONG, void *);
    BOOLEAN was = 9;
    // SeShutdownPrivilege is held by users, and disabled at first.
    check("adjust-on", IS(RtlAdjustPrivilege(SHUTDOWN, TRUE, FALSE, &was), OK) && was == 0);
    check("adjust-on-again", IS(RtlAdjustPrivilege(SHUTDOWN, TRUE, FALSE, &was), OK) && was == 1);
    check("adjust-off", IS(RtlAdjustPrivilege(SHUTDOWN, FALSE, FALSE, &was), OK) && was == 1);
    check("adjust-off-again", IS(RtlAdjustPrivilege(SHUTDOWN, FALSE, FALSE, &was), OK) && was == 0);
    // SeCreateTokenPrivilege is no user's.
    check("adjust-not-held", IS(RtlAdjustPrivilege(2, TRUE, FALSE, &was), E_NOT_HELD));
    check("adjust-no-thread-token", IS(RtlAdjustPrivilege(SHUTDOWN, TRUE, TRUE, &was), E_NO_TOKEN));

    ULONG two[2] = {SHUTDOWN, NOTIFY}, unheld[2] = {SHUTDOWN, 2};
    void *state = NULL;
    check("acquire", IS(RtlAcquirePrivilege(two, 2, 2, &state), OK) && state);
    RtlAdjustPrivilege(SHUTDOWN, TRUE, FALSE, &was);
    observe("acquired-on-process", was);
    RtlReleasePrivilege(state);
    RtlAdjustPrivilege(SHUTDOWN, FALSE, FALSE, &was);
    check("released", was == 0);
    check("acquire-not-held", IS(RtlAcquirePrivilege(unheld, 2, 2, &state), E_NOT_HELD));
    RtlAdjustPrivilege(SHUTDOWN, FALSE, FALSE, &was);
    check("acquire-undone", was == 0);
    HANDLE own = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, &own);
    check("ask-enabled", enabled(own, NOTIFY) == 1);
    check("ask-disabled", enabled(own, SHUTDOWN) == 0 && enabled(own, SHUTDOWN) == 0);

    // Two holders: the privilege goes off with the last one, whichever.
    for (int first = 0; first < 2; first++) {
        ULONG again[2] = {SHUTDOWN, SHUTDOWN};
        void *states[2];
        Acquire there = {SHUTDOWN, 9, NULL};
        ST st = RtlAcquirePrivilege(again, 2, 2, &states[0]);
        on_a_thread(&there);
        states[1] = there.state;
        check("overlap", st == OK && there.st == OK && enabled(own, SHUTDOWN) == 1);
        RtlReleasePrivilege(states[first]);
        check("overlap-one-released", enabled(own, SHUTDOWN) == 1);
        RtlReleasePrivilege(states[!first]);
        check("overlap-both-released", enabled(own, SHUTDOWN) == 0);
    }
    // One that was on stays on.
    ULONG notify = NOTIFY;
    check("acquire-on", IS(RtlAcquirePrivilege(&notify, 1, 2, &state), OK));
    RtlReleasePrivilege(state);
    check("release-keeps-on", enabled(own, NOTIFY) == 1);
    CloseHandle(own);
    check("acquire-flags", IS(RtlAcquirePrivilege(two, 2, 4, &state), E_PARAM));

    // Membership.
    AnySid world = sid_of(1, 1, 0, 0, 0), dialup = sid_of(5, 1, 1, 0, 0), bad = world;
    bad.revision = 3;
    BOOLEAN member = 9;
    check("member-world", IS(RtlCheckTokenMembership(NULL, &world, &member), OK) && member == 1);
    check("member-dialup", IS(RtlCheckTokenMembership(NULL, &dialup, &member), OK) && member == 0);
    check("member-bad-sid", IS(RtlCheckTokenMembership(NULL, &bad, &member), E_SID));
    check("member-ex", IS(RtlCheckTokenMembershipEx(NULL, &world, 1, &member), OK) && member == 1);
    check("member-ex-flags", IS(RtlCheckTokenMembershipEx(NULL, &world, 8, &member), E_PARAM));
    HANDLE process = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, &process);
    union {
        TOKEN_USER u;
        BYTE b[128];
    } user;
    DWORD n;
    GetTokenInformation(process, TokenUser, &user, sizeof user, &n);
    check("member-user", IS(RtlCheckTokenMembership(NULL, user.u.User.Sid, &member), OK) && member == 1);
    check("member-primary", IS(RtlCheckTokenMembership(process, &world, &member), E_NO_IMPERSONATION));

    // Impersonating the process itself.
    HANDLE thread = NULL;
    check("impersonate-level", RtlImpersonateSelf(9) < 0);
    check("impersonate", IS(RtlImpersonateSelf(SecurityImpersonation), OK) &&
                             OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &thread));
    check("member-impersonation", IS(RtlCheckTokenMembership(thread, &world, &member), OK) && member == 1);
    CloseHandle(thread);
    RevertToSelf();
    thread = NULL;
    check("impersonate-ex", IS(RtlImpersonateSelfEx(SecurityImpersonation, TOKEN_QUERY, &thread), OK) && thread);
    TOKEN_TYPE type = 0;
    check("impersonate-ex-token",
          GetTokenInformation(thread, TokenType, &type, sizeof type, &n) && type == TokenImpersonation);
    CloseHandle(thread);
    RevertToSelf();
    check("reverted", !OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &thread));
    check("impersonate-ex-no-token", IS(RtlImpersonateSelfEx(SecurityImpersonation, 0, NULL), OK));
    RevertToSelf();

    // What is asked of a token or an object.
    BOOLEAN yes = 9;
    check("sandboxed", IS(RtlCheckSandboxedToken(NULL, &yes), OK) && yes == 0);
    yes = 9;
    check("sandboxed-process", IS(RtlCheckSandboxedToken(process, &yes), OK) && yes == 0);
    check("sandboxed-handle", RtlCheckSandboxedToken((HANDLE)(ULONG_PTR)0x1230, &yes) < 0);
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(NULL, path, MAX_PATH);
    HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    yes = 9;
    check("untrusted-file", IS(RtlIsUntrustedObject(file, NULL, &yes), OK) && yes == 0);
    CloseHandle(file);
    observe("untrusted-event", (DWORD)RtlIsUntrustedObject(CreateEventW(NULL, TRUE, FALSE, NULL), NULL, &yes));
    observe("untrusted-nothing", (DWORD)RtlIsUntrustedObject(NULL, NULL, &yes));
    check("untrusted-handle", RtlIsUntrustedObject((HANDLE)(ULONG_PTR)0x1230, NULL, &yes) < 0);
    ULONG64 id = 9;
    observe("host-id", (DWORD)RtlQueryTokenHostIdAsUlong64(process, &id));

    // Tables.
    check("security-error", IS(RtlMapSecurityErrorToNtStatus(0), OK) &&
                                IS(RtlMapSecurityErrorToNtStatus((LONG)0x8009030C), (ST)0xC000006D) &&
                                IS(RtlMapSecurityErrorToNtStatus((LONG)0x80090321), E_SMALL));
    for (LONG e = (LONG)0x80090300; e <= (LONG)0x80090369; e++) {
        char what[32];
        sprintf(what, "security-error-%lx", e);
        observe(what, (DWORD)RtlMapSecurityErrorToNtStatus(e));
    }
    check("protection", RtlTestProtectedAccess(0, 0) && !RtlTestProtectedAccess(0, 0x31) &&
                            RtlTestProtectedAccess(0x31, 0x31) && RtlTestProtectedAccess(0x62, 0x41) &&
                            !RtlTestProtectedAccess(0x41, 0x62));
    for (int signer = 0; signer <= 8; signer++) {
        unsigned mask = 0;
        char what[32];
        for (int target = 0; target <= 8; target++)
            mask |= (unsigned)!!RtlTestProtectedAccess((UCHAR)(signer << 4 | 2), (UCHAR)(target << 4 | 2)) << target;
        sprintf(what, "protection-signer-%d", signer);
        observe(what, mask);
    }

    // The access left to check, and the privilege used for the rest.
    GENERIC_MAPPING m = {0x120089, 0x120116, 0x1200A0, 0x1F01FF};
    BYTE set[32];
    ULONG len = 4;
    ACCESS_MASK rest = 0;
    check("granted-size",
          IS(RtlNewSecurityGrantedAccess(GENERIC_READ, (PRIVILEGE_SET *)set, &len, process, &m, &rest), E_SMALL) &&
              len == 20);
    check("granted", IS(RtlNewSecurityGrantedAccess(GENERIC_READ, (PRIVILEGE_SET *)set, &len, process, &m, &rest), OK) &&
                         rest == 0x120089 && ((PRIVILEGE_SET *)set)->PrivilegeCount == 0);
    RtlAdjustPrivilege(SECURITY, FALSE, FALSE, &was);
    len = 20;
    check("granted-security", IS(RtlNewSecurityGrantedAccess(ACCESS_SYSTEM_SECURITY | 1, (PRIVILEGE_SET *)set, &len,
                                                             process, &m, &rest),
                                 E_NOT_HELD));
    check("granted-security-own", IS(RtlNewSecurityGrantedAccess(ACCESS_SYSTEM_SECURITY | 1, (PRIVILEGE_SET *)set, &len,
                                                                 NULL, &m, &rest),
                                     E_NOT_HELD));
    // Windows asks with TOKEN_QUERY alone; here the NT layer cannot yet.
    HANDLE query_only = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &query_only);
    check("granted-query-only", IS(RtlNewSecurityGrantedAccess(GENERIC_READ, (PRIVILEGE_SET *)set, &len, query_only, &m,
                                                               &rest),
                                   OK));
    check("granted-security-query-only",
          IS(RtlNewSecurityGrantedAccess(ACCESS_SYSTEM_SECURITY | 1, (PRIVILEGE_SET *)set, &len, query_only, &m, &rest),
             E_NOT_IMPLEMENTED));
    CloseHandle(query_only);

    ACL *acl = NULL;
    check("pipe-acl", IS(RtlDefaultNpAcl(&acl), OK) && valid_acl(acl) && acl->AceCount == 5);
    int system = 0, everyone = 0;
    for (DWORD i = 0; acl && i < acl->AceCount; i++) {
        ACCESS_ALLOWED_ACE *a;
        get_ace(acl, i, (void **)&a);
        AnySid *s = (AnySid *)&a->SidStart;
        system |= s->authority[5] == 5 && s->sub[0] == 18 && a->Mask == GENERIC_ALL;
        everyone |= s->authority[5] == 1 && a->Mask == GENERIC_READ;
        observe("pipe-acl-entry-authority", s->authority[5]);
    }
    check("pipe-acl-entries", system && everyone);
    RtlFreeHeap(GetProcessHeap(), 0, acl);

    // Last: what is removed does not come back.
    ULONG keep[1] = {NOTIFY};
    check("remove", IS(RtlRemovePrivileges(process, keep, 1), OK));
    check("removed", IS(RtlAdjustPrivilege(TIME_ZONE, TRUE, FALSE, &was), E_NOT_HELD) &&
                         IS(RtlAdjustPrivilege(NOTIFY, TRUE, FALSE, &was), OK));
    return fails != 0;
}
