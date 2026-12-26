// level: crt
// link: advapi32
//
// M11, D1308, self-checking (D49, oracle = no): the LSA's policy functions
// by Learn's contracts and the prototypes of ntlsa.h: names, SIDs and
// privileges looked up, accounts and their rights, private data, and the
// policy's information. Everything is this computer's; what is stored is
// removed again. "observe" lines are inferred rules for a native run.
#define UMDF_USING_NTSTATUS
#include "m11_b_p09.h"
#include <ntsecapi.h>
#include <ntstatus.h>
#include <sddl.h>

#define ST(call, want) returned((DWORD)(call), (DWORD)(want))

// ntlsa.h is not in the SDK.
typedef struct {
    LSA_UNICODE_STRING Name;
    LUID LocalValue;
} DEFINITION;
#define NT(name, ...) static NTSTATUS(WINAPI *p##name)(__VA_ARGS__)
NT(LsaCreateAccount, LSA_HANDLE, PSID, ACCESS_MASK, LSA_HANDLE *);
NT(LsaOpenAccount, LSA_HANDLE, PSID, ACCESS_MASK, LSA_HANDLE *);
NT(LsaEnumerateAccounts, LSA_HANDLE, ULONG *, void **, ULONG, ULONG *);
NT(LsaEnumeratePrivileges, LSA_HANDLE, ULONG *, void **, ULONG, ULONG *);
NT(LsaEnumeratePrivilegesOfAccount, LSA_HANDLE, PRIVILEGE_SET **);
NT(LsaAddPrivilegesToAccount, LSA_HANDLE, PRIVILEGE_SET *);
NT(LsaRemovePrivilegesFromAccount, LSA_HANDLE, BOOLEAN, PRIVILEGE_SET *);
NT(LsaGetSystemAccessAccount, LSA_HANDLE, ULONG *);
NT(LsaSetSystemAccessAccount, LSA_HANDLE, ULONG);
NT(LsaLookupPrivilegeValue, LSA_HANDLE, LSA_UNICODE_STRING *, LUID *);
NT(LsaLookupPrivilegeName, LSA_HANDLE, LUID *, LSA_UNICODE_STRING **);
NT(LsaLookupPrivilegeDisplayName, LSA_HANDLE, LSA_UNICODE_STRING *, LSA_UNICODE_STRING **, SHORT *);
NT(LsaLookupSids2, LSA_HANDLE, ULONG, ULONG, PSID *, LSA_REFERENCED_DOMAIN_LIST **, LSA_TRANSLATED_NAME **);
NT(LsaGetUserName, LSA_UNICODE_STRING **, LSA_UNICODE_STRING **);
NT(LsaGetRemoteUserName, LSA_UNICODE_STRING *, LSA_UNICODE_STRING **, LSA_UNICODE_STRING **);
NT(LsaOpenPolicySce, LSA_UNICODE_STRING *, LSA_OBJECT_ATTRIBUTES *, ACCESS_MASK, LSA_HANDLE *);
NT(LsaDelete, LSA_HANDLE);
NT(LsaQuerySecurityObject, LSA_HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR *);
NT(LsaSetSecurityObject, LSA_HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR);
NT(LsaClearAuditLog, LSA_HANDLE);
NT(LsaManageSidNameMapping, int, void *, void **);

static LSA_HANDLE policy;

static LSA_UNICODE_STRING us(const WCHAR *s) {
    LSA_UNICODE_STRING u = {(USHORT)(2 * lstrlenW(s)), (USHORT)(2 * lstrlenW(s) + 2), (WCHAR *)s};
    return u;
}

static int is(const LSA_UNICODE_STRING *u, const WCHAR *s) {
    return u->Length == 2 * lstrlenW(s) && !memcmp(u->Buffer, s, u->Length);
}

static LSA_HANDLE opened(ACCESS_MASK access) {
    LSA_OBJECT_ATTRIBUTES oa = {0};
    LSA_HANDLE h = NULL;
    return LsaOpenPolicy(NULL, &oa, access, &h) ? NULL : h;
}

static PSID sid_of(const WCHAR *s) {
    PSID p = NULL;
    ConvertStringSidToSidW(s, &p);
    return p;
}

static void handles(void) {
    LSA_OBJECT_ATTRIBUTES oa = {0};
    LSA_UNICODE_STRING far_away = us(L"p09-no-such-computer");
    LSA_HANDLE h = NULL;
    check("open", (policy = opened(POLICY_ALL_ACCESS)) != NULL);
    observe("open-other-computer", (DWORD)LsaOpenPolicy(&far_away, &oa, POLICY_LOOKUP_NAMES, &h));
    check("open.sce", ST(pLsaOpenPolicySce(NULL, &oa, POLICY_LOOKUP_NAMES, &h), 0) && ST(LsaClose(h), 0));
    check("closed", ST(LsaClose(h), STATUS_INVALID_HANDLE));
    check("close.null", ST(LsaClose(NULL), STATUS_INVALID_HANDLE));
    check("win-error", LsaNtStatusToWinError(STATUS_ACCESS_DENIED) == ERROR_ACCESS_DENIED && LsaNtStatusToWinError(STATUS_OBJECT_NAME_NOT_FOUND) == ERROR_FILE_NOT_FOUND && LsaNtStatusToWinError(STATUS_NONE_MAPPED) == ERROR_NONE_MAPPED && LsaNtStatusToWinError(STATUS_MORE_ENTRIES) == ERROR_MORE_DATA && LsaNtStatusToWinError(STATUS_TOO_MANY_NAMES) == ERROR_TOO_MANY_NAMES && !LsaNtStatusToWinError(0));
}

static void lookups(void) {
    LSA_REFERENCED_DOMAIN_LIST *d = NULL;
    LSA_TRANSLATED_SID *s1 = NULL;
    LSA_TRANSLATED_SID2 *s2 = NULL;
    LSA_TRANSLATED_NAME *n = NULL;
    PSID users = sid_of(L"S-1-5-32-545"), everyone = sid_of(L"S-1-1-0"), nobody = sid_of(L"S-1-5-21-1-2-3-4");
    LSA_UNICODE_STRING names[4] = {us(L"BUILTIN\\Users"), us(L"Everyone"), us(L"p09 nobody"), us(L"BUILTIN\\Administrators")};
    check("names2", ST(LsaLookupNames2(policy, 0, 4, names, &d, &s2), STATUS_SOME_NOT_MAPPED));
    check("names2.users", s2[0].Use == SidTypeAlias && EqualSid(s2[0].Sid, users) && s2[0].DomainIndex >= 0 && is(&d->Domains[s2[0].DomainIndex].Name, L"BUILTIN"));
    check("names2.everyone", s2[1].Use == SidTypeWellKnownGroup && EqualSid(s2[1].Sid, everyone));
    check("names2.nobody", s2[2].Use == SidTypeUnknown && s2[2].DomainIndex == -1);
    observe("names2-nobody-sid-null", s2[2].Sid == NULL);
    check("names2.shared-domain", s2[3].DomainIndex == s2[0].DomainIndex && d->Entries == 2);
    LsaFreeMemory(d), LsaFreeMemory(s2);
    check("names", ST(LsaLookupNames(policy, 1, names, &d, &s1), 0) && s1->Use == SidTypeAlias && s1->RelativeId == 545 && EqualPrefixSid(users, users) && d->Entries == 1 && GetLengthSid(d->Domains[0].Sid) == 12);
    LsaFreeMemory(d), LsaFreeMemory(s1);
    d = NULL;
    check("names.none", ST(LsaLookupNames(policy, 1, &names[2], &d, &s1), STATUS_NONE_MAPPED) && d && s1 && s1->Use == SidTypeUnknown && d->Entries == 0);
    LsaFreeMemory(d), LsaFreeMemory(s1);
    check("names.many", ST(LsaLookupNames(policy, 1001, names, &d, &s1), STATUS_TOO_MANY_NAMES));

    PSID sids[4] = {users, nobody, everyone, NULL};
    check("sids", ST(LsaLookupSids(policy, 3, sids, &d, &n), STATUS_SOME_NOT_MAPPED));
    check("sids.users", n[0].Use == SidTypeAlias && is(&n[0].Name, L"Users") && is(&d->Domains[n[0].DomainIndex].Name, L"BUILTIN"));
    check("sids.nobody", n[1].Use == SidTypeUnknown && n[1].DomainIndex == -1 && is(&n[1].Name, L"S-1-5-21-1-2-3-4"));
    check("sids.everyone", n[2].Use == SidTypeWellKnownGroup && is(&n[2].Name, L"Everyone"));
    LsaFreeMemory(d), LsaFreeMemory(n);
    check("sids2", ST(pLsaLookupSids2(policy, 0, 1, sids, &d, &n), 0) && is(&n->Name, L"Users"));
    LsaFreeMemory(d), LsaFreeMemory(n);

    // The computer's own domain, and a relative id in it that nobody has.
    POLICY_ACCOUNT_DOMAIN_INFO *own = NULL;
    BYTE unknown[SECURITY_MAX_SID_SIZE];
    WCHAR computer[MAX_COMPUTERNAME_LENGTH + 1];
    DWORD size = MAX_COMPUTERNAME_LENGTH + 1;
    GetComputerNameW(computer, &size);
    check("account-domain", ST(LsaQueryInformationPolicy(policy, PolicyAccountDomainInformation, (void **)&own), 0) && is(&own->DomainName, computer) && *GetSidSubAuthorityCount(own->DomainSid) == 4);
    memcpy(unknown, own->DomainSid, GetLengthSid(own->DomainSid));
    unknown[1] = 5;
    *GetSidSubAuthority(unknown, 4) = 0x1ABCD;
    sids[3] = unknown;
    check("sids.known-domain", ST(LsaLookupSids(policy, 1, &sids[3], &d, &n), STATUS_NONE_MAPPED) && d->Entries == 1 && n->DomainIndex == 0 && is(&d->Domains[0].Name, computer));
    observe("sids-rid-hex", is(&n->Name, L"0001ABCD"));
    LsaFreeMemory(d), LsaFreeMemory(n), LsaFreeMemory(own);
    check("sids.many", ST(LsaLookupSids(policy, 20481, sids, &d, &n), STATUS_TOO_MANY_SIDS));

    LSA_HANDLE weak = opened(POLICY_VIEW_LOCAL_INFORMATION);
    check("lookup.no-access", ST(LsaLookupNames(weak, 1, names, &d, &s1), STATUS_ACCESS_DENIED) && ST(LsaLookupSids(weak, 1, sids, &d, &n), STATUS_ACCESS_DENIED));
    LsaClose(weak);

    LSA_UNICODE_STRING *user = NULL, *domain = NULL;
    WCHAR me[257];
    size = 257;
    GetUserNameW(me, &size);
    check("user-name", ST(pLsaGetUserName(&user, &domain), 0) && is(user, me) && is(domain, computer));
    LsaFreeMemory(user), LsaFreeMemory(domain);
    check("remote-user-name", ST(pLsaGetRemoteUserName(NULL, &user, NULL), 0) && is(user, me));
    LsaFreeMemory(user);
}

static void privileges(void) {
    LSA_UNICODE_STRING name = us(L"SeDebugPrivilege"), bad = us(L"SeP09Privilege"), *text = NULL;
    LUID luid = {0, 9};
    SHORT language = 0;
    check("privilege.value", ST(pLsaLookupPrivilegeValue(policy, &name, &luid), 0) && luid.LowPart == 20 && !luid.HighPart);
    check("privilege.no-value", ST(pLsaLookupPrivilegeValue(policy, &bad, &luid), STATUS_NO_SUCH_PRIVILEGE));
    check("privilege.name", ST(pLsaLookupPrivilegeName(policy, &luid, &text), 0) && is(text, L"SeDebugPrivilege"));
    LsaFreeMemory(text);
    luid.HighPart = 1;
    check("privilege.no-name", ST(pLsaLookupPrivilegeName(policy, &luid, &text), STATUS_NO_SUCH_PRIVILEGE));
    check("privilege.display", ST(pLsaLookupPrivilegeDisplayName(policy, &name, &text, &language), 0) && text->Length && language);
    LsaFreeMemory(text);

    ULONG at = 0, count = 0, all = 0, debug = 0;
    DEFINITION *list;
    NTSTATUS st;
    while (!(st = pLsaEnumeratePrivileges(policy, &at, (void **)&list, 200, &count)) || st == STATUS_MORE_ENTRIES) {
        for (ULONG i = 0; i < count; i++)
            debug += is(&list[i].Name, L"SeDebugPrivilege") && list[i].LocalValue.LowPart == 20;
        all += count;
        LsaFreeMemory(list);
    }
    check("privileges", ST(st, STATUS_NO_MORE_ENTRIES) && debug == 1 && all >= 34);
}

static void account_rights(void) {
    PSID who = sid_of(L"S-1-5-21-9-8-7-1234");
    LSA_UNICODE_STRING two[2] = {us(L"SeServiceLogonRight"), us(L"SeBackupPrivilege")}, bad = us(L"SeP09Right"), *held;
    ULONG count = 0;
    LSA_ENUMERATION_INFORMATION *list;
    check("rights.none", ST(LsaEnumerateAccountRights(policy, who, &held, &count), STATUS_OBJECT_NAME_NOT_FOUND));
    check("rights.bad", ST(LsaAddAccountRights(policy, who, &bad, 1), STATUS_NO_SUCH_PRIVILEGE));
    LSA_HANDLE weak = opened(POLICY_LOOKUP_NAMES);
    check("rights.no-create", ST(LsaAddAccountRights(weak, who, two, 2), STATUS_ACCESS_DENIED));
    LsaClose(weak);
    check("rights.add", ST(LsaAddAccountRights(policy, who, two, 2), 0) && ST(LsaAddAccountRights(policy, who, two, 1), 0));
    check("rights.list", ST(LsaEnumerateAccountRights(policy, who, &held, &count), 0) && count == 2 && (is(&held[0], two[0].Buffer) || is(&held[1], two[0].Buffer)) && (is(&held[0], two[1].Buffer) || is(&held[1], two[1].Buffer)));
    LsaFreeMemory(held);
    check("rights.who", ST(LsaEnumerateAccountsWithUserRight(policy, &two[1], (void **)&list, &count), 0));
    int found = 0;
    for (ULONG i = 0; i < count; i++)
        found += EqualSid(list[i].Sid, who);
    check("rights.who-found", found == 1);
    LsaFreeMemory(list);
    check("rights.who-bad", ST(LsaEnumerateAccountsWithUserRight(policy, &bad, (void **)&list, &count), STATUS_NO_SUCH_PRIVILEGE));
    check("rights.remove", ST(LsaRemoveAccountRights(policy, who, FALSE, &two[0], 1), 0) && ST(LsaEnumerateAccountRights(policy, who, &held, &count), 0) && count == 1 && is(held, two[1].Buffer));
    LsaFreeMemory(held);
    check("rights.remove-null", ST(LsaRemoveAccountRights(policy, who, FALSE, NULL, 0), STATUS_INVALID_PARAMETER));
    check("rights.remove-all", ST(LsaRemoveAccountRights(policy, who, TRUE, NULL, 0), 0) && ST(LsaEnumerateAccountRights(policy, who, &held, &count), STATUS_OBJECT_NAME_NOT_FOUND));
    LocalFree(who);
}

static void accounts(void) {
    PSID who = sid_of(L"S-1-5-21-9-8-7-1235");
    LSA_HANDLE h = NULL, again = NULL;
    PRIVILEGE_SET set = {1, 0, {{{17, 0}, 0}}}, *held = NULL;
    ULONG access = 1, at = 0, count = 0;
    LSA_ENUMERATION_INFORMATION *list;
    check("account.none", ST(pLsaOpenAccount(policy, who, 1, &h), STATUS_OBJECT_NAME_NOT_FOUND));
    check("account.create", ST(pLsaCreateAccount(policy, who, 0xF000F, &h), 0));
    check("account.collision", ST(pLsaCreateAccount(policy, who, 1, &again), STATUS_OBJECT_NAME_COLLISION));
    check("account.empty", ST(pLsaEnumeratePrivilegesOfAccount(h, &held), 0) && held->PrivilegeCount == 0);
    LsaFreeMemory(held);
    check("account.add", ST(pLsaAddPrivilegesToAccount(h, &set), 0) && ST(pLsaEnumeratePrivilegesOfAccount(h, &held), 0) && held->PrivilegeCount == 1 && held->Privilege[0].Luid.LowPart == 17);
    LsaFreeMemory(held);
    set.Privilege[0].Luid.HighPart = 5;
    check("account.add-bad", ST(pLsaAddPrivilegesToAccount(h, &set), STATUS_NO_SUCH_PRIVILEGE));
    check("account.access", ST(pLsaGetSystemAccessAccount(h, &access), 0) && !access && ST(pLsaSetSystemAccessAccount(h, 0x11), 0) && ST(pLsaGetSystemAccessAccount(h, &access), 0) && access == 0x11);
    observe("account-access-undefined", (DWORD)pLsaSetSystemAccessAccount(h, 0x80000000));
    check("account.remove", ST(pLsaRemovePrivilegesFromAccount(h, TRUE, NULL), 0) && ST(pLsaEnumeratePrivilegesOfAccount(h, &held), 0) && held->PrivilegeCount == 0);
    LsaFreeMemory(held);
    check("account.enumerate", ST(pLsaEnumerateAccounts(policy, &at, (void **)&list, 0x10000, &count), 0) && count >= 1);
    LsaFreeMemory(list);
    check("account.enumerate-end", ST(pLsaEnumerateAccounts(policy, &at, (void **)&list, 0x10000, &count), STATUS_NO_MORE_ENTRIES));
    check("account.open", ST(pLsaOpenAccount(policy, who, 1, &again), 0) && ST(pLsaAddPrivilegesToAccount(again, &set), STATUS_ACCESS_DENIED) && ST(pLsaDelete(again), STATUS_ACCESS_DENIED) && ST(LsaClose(again), 0));

    PSECURITY_DESCRIPTOR sd = NULL;
    BOOL present = FALSE, defaulted;
    PACL dacl = NULL;
    check("account.sd", ST(pLsaQuerySecurityObject(h, DACL_SECURITY_INFORMATION, &sd), 0) && IsValidSecurityDescriptor(sd) && GetSecurityDescriptorDacl(sd, &present, &dacl, &defaulted) && present && dacl);
    LsaFreeMemory(sd);
    SECURITY_DESCRIPTOR none;
    InitializeSecurityDescriptor(&none, 1);
    SetSecurityDescriptorDacl(&none, TRUE, NULL, FALSE);
    check("account.set-sd", ST(pLsaSetSecurityObject(h, DACL_SECURITY_INFORMATION, &none), 0) && ST(pLsaQuerySecurityObject(h, DACL_SECURITY_INFORMATION, &sd), 0) && GetSecurityDescriptorDacl(sd, &present, &dacl, &defaulted) && present && !dacl);
    LsaFreeMemory(sd);
    check("account.delete", ST(pLsaDelete(h), 0) && ST(pLsaOpenAccount(policy, who, 1, &again), STATUS_OBJECT_NAME_NOT_FOUND));
    observe("handle-after-delete", (DWORD)LsaClose(h));
    check("policy.sd", ST(pLsaQuerySecurityObject(policy, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, &sd), 0) && IsValidSecurityDescriptor(sd));
    LsaFreeMemory(sd);
    LocalFree(who);
}

static void private_data(void) {
    LSA_UNICODE_STRING name = us(L"L$p09\\test"), same = us(L"l$P09\\TEST"), machine = us(L"M$p09"), data = us(L"not a real secret"), empty = {0, 0, NULL}, *got = NULL;
    check("private.none", ST(LsaRetrievePrivateData(policy, &name, &got), STATUS_OBJECT_NAME_NOT_FOUND));
    check("private.store", ST(LsaStorePrivateData(policy, &name, &data), 0));
    check("private.read", ST(LsaRetrievePrivateData(policy, &name, &got), 0) && is(got, data.Buffer));
    LsaFreeMemory(got);
    got = NULL;
    observe("private-case", (DWORD)LsaRetrievePrivateData(policy, &same, &got));
    LsaFreeMemory(got);
    check("private.empty", ST(LsaStorePrivateData(policy, &name, &empty), 0) && ST(LsaRetrievePrivateData(policy, &name, &got), 0) && got->Length == 0);
    LsaFreeMemory(got);
    observe("private-machine", (DWORD)LsaRetrievePrivateData(policy, &machine, &got));
    LSA_HANDLE weak = opened(POLICY_LOOKUP_NAMES);
    check("private.no-access", ST(LsaStorePrivateData(weak, &name, &data), STATUS_ACCESS_DENIED) && ST(LsaRetrievePrivateData(weak, &name, &got), STATUS_ACCESS_DENIED));
    LsaClose(weak);
    check("private.delete", ST(LsaStorePrivateData(policy, &name, NULL), 0) && ST(LsaRetrievePrivateData(policy, &name, &got), STATUS_OBJECT_NAME_NOT_FOUND));
}

static void information(void) {
    POLICY_LSA_SERVER_ROLE_INFO *role = NULL, backup = {PolicyServerRoleBackup};
    POLICY_DNS_DOMAIN_INFO *dns = NULL;
    POLICY_PRIMARY_DOMAIN_INFO *primary = NULL;
    POLICY_AUDIT_EVENTS_INFO *audit = NULL;
    void *any = NULL;
    check("role", ST(LsaQueryInformationPolicy(policy, PolicyLsaServerRoleInformation, (void **)&role), 0) && role->LsaServerRole == PolicyServerRolePrimary);
    LsaFreeMemory(role);
    check("role.set", ST(LsaSetInformationPolicy(policy, PolicyLsaServerRoleInformation, &backup), 0) && ST(LsaQueryInformationPolicy(policy, PolicyLsaServerRoleInformation, (void **)&role), 0) && role->LsaServerRole == PolicyServerRolePrimary);
    LsaFreeMemory(role);
    check("dns", ST(LsaQueryInformationPolicy(policy, PolicyDnsDomainInformation, (void **)&dns), 0) && !dns->Sid && dns->DnsDomainName.Length == 0);
    LsaFreeMemory(dns);
    check("primary", ST(LsaQueryInformationPolicy(policy, PolicyPrimaryDomainInformation, (void **)&primary), 0) && !primary->Sid && primary->Name.Length);
    LsaFreeMemory(primary);
    check("audit", ST(LsaQueryInformationPolicy(policy, PolicyAuditEventsInformation, (void **)&audit), 0) && audit->MaximumAuditEventCount >= 9 && audit->EventAuditingOptions);
    LsaFreeMemory(audit);
    check("class", ST(LsaQueryInformationPolicy(policy, 99, &any), STATUS_INVALID_PARAMETER));
    observe("efs-policy", (DWORD)LsaQueryDomainInformationPolicy(policy, PolicyDomainEfsInformation, &any));
    check("domain-class", ST(LsaQueryDomainInformationPolicy(policy, 77, &any), STATUS_INVALID_PARAMETER) && ST(LsaSetDomainInformationPolicy(policy, 77, &backup), STATUS_INVALID_PARAMETER));
    observe("clear-audit-log", (DWORD)pLsaClearAuditLog(policy));
    LSA_HANDLE weak = opened(POLICY_LOOKUP_NAMES);
    check("information.no-access", ST(LsaQueryInformationPolicy(weak, PolicyLsaServerRoleInformation, (void **)&role), STATUS_ACCESS_DENIED) && ST(LsaSetInformationPolicy(weak, PolicyLsaServerRoleInformation, &backup), STATUS_ACCESS_DENIED));
    LsaClose(weak);
    check("mapping", ST(pLsaManageSidNameMapping(9, NULL, &any), STATUS_INVALID_PARAMETER));
    check("free.null", ST(LsaFreeMemory(NULL), 0));
    check("close", ST(LsaClose(policy), 0) && ST(LsaLookupNames(policy, 0, NULL, NULL, NULL), STATUS_INVALID_HANDLE));
}

int main(void) {
    HMODULE m = GetModuleHandleW(L"advapi32.dll");
    int all = 1;
#define GET(name) all &= (p##name = (void *)GetProcAddress(m, #name)) != NULL
    GET(LsaCreateAccount), GET(LsaOpenAccount), GET(LsaEnumerateAccounts), GET(LsaEnumeratePrivileges);
    GET(LsaEnumeratePrivilegesOfAccount), GET(LsaAddPrivilegesToAccount), GET(LsaRemovePrivilegesFromAccount);
    GET(LsaGetSystemAccessAccount), GET(LsaSetSystemAccessAccount), GET(LsaLookupPrivilegeValue);
    GET(LsaLookupPrivilegeName), GET(LsaLookupPrivilegeDisplayName), GET(LsaLookupSids2), GET(LsaGetUserName);
    GET(LsaGetRemoteUserName), GET(LsaOpenPolicySce), GET(LsaDelete), GET(LsaQuerySecurityObject);
    GET(LsaSetSecurityObject), GET(LsaClearAuditLog), GET(LsaManageSidNameMapping);
    check("exports", all);
    if (!all)
        return finish();
    handles();
    lookups();
    privileges();
    account_rights();
    accounts();
    private_data();
    information();
    return finish();
}
