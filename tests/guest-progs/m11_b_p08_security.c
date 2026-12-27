// level: crt
// link: advapi32
//
// M11, D1281, self-checking (D49, oracle = no): the errors of advapi32's
// ACL, SID and descriptor functions, the rights a SECURITY_INFORMATION
// needs, the descriptors of a program's own objects and of files and kernel
// objects, thread tokens, and the audit functions without SeAuditPrivilege,
// by Learn's contracts. "observe" lines are inferred rules for a native run.
#include "m11_b_p08.h"

WINADVAPI VOID WINAPI QuerySecurityAccessMask(SECURITY_INFORMATION, LPDWORD);
WINADVAPI VOID WINAPI SetSecurityAccessMask(SECURITY_INFORMATION, LPDWORD);

static DWORD query_mask(SECURITY_INFORMATION i) {
    DWORD a = 0xDEAD;
    QuerySecurityAccessMask(i, &a);
    return a;
}

static DWORD set_mask(SECURITY_INFORMATION i) {
    DWORD a = 0xDEAD;
    SetSecurityAccessMask(i, &a);
    return a;
}

/// A descriptor's DACL has `count` entries, the first for `rid` with `mask`.
static int dacl_is(PSECURITY_DESCRIPTOR sd, int count, DWORD mask, DWORD rid) {
    BOOL present = FALSE, defaulted;
    ACL *a = NULL;
    ACCESS_ALLOWED_ACE *ace;
    if (!GetSecurityDescriptorDacl(sd, &present, &a, &defaulted) || !present || !a || a->AceCount != count)
        return printf("  %d entries\n", present && a ? a->AceCount : -1), 0;
    if (!GetAce(a, 0, (void **)&ace) || ace->Mask != mask || last_rid(&ace->SidStart) != rid)
        return printf("  entry 0 is %lx for %lu\n", ace->Mask, last_rid(&ace->SidStart)), 0;
    return 1;
}

/// Entry `i` of `a` is an object entry of `type` for `mask` and `rid`, with
/// the GUIDs `flags` says.
static int object_ace(ACL *a, DWORD i, BYTE type, DWORD mask, DWORD flags, DWORD rid) {
    BYTE *b;
    if (!GetAce(a, i, (void **)&b))
        return 0;
    DWORD at = 12 + (flags & ACE_OBJECT_TYPE_PRESENT ? 16 : 0) + (flags & ACE_INHERITED_OBJECT_TYPE_PRESENT ? 16 : 0);
    return b[0] == type && *(DWORD *)(b + 4) == mask && *(DWORD *)(b + 8) == flags && last_rid(b + at) == rid;
}

static void object_entries(void) {
    AnySid user = sid_of(5, 5, 21, 7, 8, 9, 1005);
    GUID g = {1, 2, 3, {4, 5, 6, 7, 8, 9, 10, 11}};
    _Alignas(8) BYTE buffer[512];
    ACL *a = (ACL *)buffer;
    InitializeAcl(a, sizeof buffer, ACL_REVISION_DS);
    check("object-allowed", AddAccessAllowedObjectAce(a, ACL_REVISION_DS, 0, 0x200, &g, NULL, &user) &&
                                object_ace(a, 0, ACCESS_ALLOWED_OBJECT_ACE_TYPE, 0x200, 1, 1005));
    check("object-denied", AddAccessDeniedObjectAce(a, ACL_REVISION_DS, 0, 0x400, NULL, &g, &user) &&
                               object_ace(a, 1, ACCESS_DENIED_OBJECT_ACE_TYPE, 0x400, 2, 1005));
    check("object-audit", AddAuditAccessObjectAce(a, ACL_REVISION_DS, 0, 0x800, &g, &g, &user, TRUE, FALSE) &&
                              object_ace(a, 2, SYSTEM_AUDIT_OBJECT_ACE_TYPE, 0x800, 3, 1005));
    // Without a GUID it is a plain entry (Learn).
    check("object-none", AddAccessAllowedObjectAce(a, ACL_REVISION_DS, 0, 1, NULL, NULL, &user) && a->AceCount == 4 &&
                             IsValidAcl(a));
}

static void lists_and_sids(void) {
    AnySid system = sid_of(5, 1, 18, 0, 0, 0, 0), user = sid_of(5, 5, 21, 7, 8, 9, 1005), bad = system;
    AnySid admins = sid_of(5, 2, 32, 544, 0, 0, 0), users = sid_of(5, 2, 32, 545, 0, 0, 0), out;
    AnySid other_admin = sid_of(5, 5, 21, 1, 2, 3, 500);
    _Alignas(8) BYTE buffer[64];
    ACL *a = (ACL *)buffer;
    void *ace = &fails;
    BOOL same = 9;
    DWORD n;
    bad.revision = 7;

    InitializeAcl(a, 28, ACL_REVISION);
    check("ace-fits", AddAccessDeniedAce(a, ACL_REVISION, 1, &system));
    check("ace-full", FAILS(AddAccessDeniedAce(a, ACL_REVISION, 1, &system), ERROR_ALLOTTED_SPACE_EXCEEDED));
    check("ace-bad-sid", FAILS(AddAccessAllowedAceEx(a, ACL_REVISION, 0, 1, &bad), ERROR_INVALID_SID));
    check("ace-revision", FAILS(AddAccessDeniedAce(a, 99, 1, &system), ERROR_REVISION_MISMATCH));
    check("add-full", FAILS(AddAce(a, ACL_REVISION, 0, a + 1, 20), ERROR_INSUFFICIENT_BUFFER));
    check("get-past-end", FAILS(GetAce(a, 1, &ace), ERROR_INVALID_PARAMETER));
    check("delete-past-end", FAILS(DeleteAce(a, 1), ERROR_INVALID_PARAMETER));
    check("free-of-full", FindFirstFreeAce(a, &ace) && ace == buffer + 28);
    ACL_REVISION_INFORMATION revision = {ACL_REVISION_DS};
    check("acl-set-revision", SetAclInformation(a, &revision, sizeof revision, AclRevisionInformation) &&
                                  a->AclRevision == ACL_REVISION_DS && a->AceCount == 1);
    a->AclRevision = 9;
    SetLastError(0xDEAD);
    // Learn: no extended error information; run 51923981536 (D1331) had some.
    check("invalid-acl", !IsValidAcl(a) && GetLastError() != 0xDEAD);
    observe("invalid-acl-error", GetLastError());
    a->AclRevision = ACL_REVISION;
    a->AceCount = 9;
    ace = &fails;
    SetLastError(0);
    check("free-of-invalid", !FindFirstFreeAce(a, &ace) && !ace);
    check("free-of-invalid-error", GetLastError() == ERROR_INVALID_ACL);

    check("domain-builtin", EqualDomainSid(&admins, &users, &same) && same == TRUE);
    check("domain-mixed", EqualDomainSid(&admins, &user, &same) && same == FALSE);
    check("domain-none", FAILS(EqualDomainSid(&system, &user, &same), ERROR_NON_DOMAIN_SID));
    check("well-known-any-domain", IsWellKnownSid(&other_admin, WinAccountAdministratorSid) &&
                                       !IsWellKnownSid(&user, WinAccountAdministratorSid));
    check("well-known-bad", !IsWellKnownSid(&bad, WinLocalSystemSid) && !IsWellKnownSid(&system, 5000));
    n = 4;
    check("account-domain-short", FAILS(GetWindowsAccountDomainSid(&user, &out, &n), ERROR_INSUFFICIENT_BUFFER) && n == 24);
    SetLastError(0);
    n = sizeof out;
    check("account-domain-other", !GetWindowsAccountDomainSid(&system, &out, &n));
    observe("account-domain-other-error", GetLastError());
    SetLastError(0);
    n = sizeof out;
    check("account-domain-null", !GetWindowsAccountDomainSid(&user, NULL, &n));
    observe("account-domain-null-error", GetLastError());
    observe("account-domain-null-size", n);

    check("query-masks", query_mask(OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION) == READ_CONTROL &&
                             query_mask(SACL_SECURITY_INFORMATION) == ACCESS_SYSTEM_SECURITY &&
                             query_mask(LABEL_SECURITY_INFORMATION) == READ_CONTROL && query_mask(0) == 0);
    check("set-masks", set_mask(OWNER_SECURITY_INFORMATION) == WRITE_OWNER &&
                           set_mask(DACL_SECURITY_INFORMATION) == WRITE_DAC &&
                           set_mask(SACL_SECURITY_INFORMATION) == ACCESS_SYSTEM_SECURITY &&
                           set_mask(LABEL_SECURITY_INFORMATION) == WRITE_OWNER);
}

static void descriptors(void) {
    SECURITY_DESCRIPTOR sd;
    SECURITY_DESCRIPTOR_CONTROL control;
    DWORD revision = 0, n;
    UCHAR rm = 0xAA;
    InitializeSecurityDescriptor(&sd, SECURITY_DESCRIPTOR_REVISION);
    check("rm-none", GetSecurityDescriptorRMControl(&sd, &rm) == ERROR_INVALID_DATA);
    rm = 0x5A;
    check("rm-set", SetSecurityDescriptorRMControl(&sd, &rm) == ERROR_SUCCESS);
    rm = 0;
    check("rm-get", GetSecurityDescriptorRMControl(&sd, &rm) == ERROR_SUCCESS && rm == 0x5A);
    SetSecurityDescriptorRMControl(&sd, NULL);
    check("rm-gone", GetSecurityDescriptorRMControl(&sd, &rm) == ERROR_INVALID_DATA);
    check("control-other-bits",
          FAILS(SetSecurityDescriptorControl(&sd, SE_DACL_PRESENT, SE_DACL_PRESENT), ERROR_INVALID_PARAMETER));
    sd.Revision = 5;
    SetLastError(0xDEAD);
    check("invalid-descriptor", !IsValidSecurityDescriptor(&sd) && GetLastError() != 0xDEAD);
    observe("invalid-descriptor-error", GetLastError());
    check("control-revision",
          FAILS(GetSecurityDescriptorControl(&sd, &control, &revision), ERROR_UNKNOWN_REVISION) && revision == 5);
    PSECURITY_DESCRIPTOR rel = parse(L"O:SYG:BAD:(A;;0x3;;;WD)");
    _Alignas(8) BYTE room[256];
    n = sizeof room;
    check("relative-of-relative", FAILS(MakeSelfRelativeSD(rel, room, &n), ERROR_BAD_DESCRIPTOR_FORMAT));
}

static void private_objects(void) {
    GENERIC_MAPPING mapping = {1, 2, 4, 7};
    HANDLE token = NULL;
    PSECURITY_DESCRIPTOR o = NULL, converted = NULL;
    _Alignas(8) BYTE room[256];
    DWORD n = 0;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    PSECURITY_DESCRIPTOR parent = parse(L"O:SYG:SYD:(A;OICI;GR;;;WD)(A;;0x4;;;SY)"), mine = parse(L"O:BAG:BA");
    check("new", CreatePrivateObjectSecurity(parent, NULL, &o, FALSE, token, &mapping) && dacl_is(o, 1, 1, 0));
    check("get-size", FAILS(GetPrivateObjectSecurity(o, DACL_SECURITY_INFORMATION, NULL, 0, &n), ERROR_INSUFFICIENT_BUFFER) &&
                          n > sizeof(SECURITY_DESCRIPTOR_RELATIVE));
    check("get", GetPrivateObjectSecurity(o, DACL_SECURITY_INFORMATION, room, sizeof room, &n) && dacl_is(room, 1, 1, 0));
    check("set", SetPrivateObjectSecurity(DACL_SECURITY_INFORMATION, parse(L"D:(A;;GW;;;SY)"), &o, &mapping, token) &&
                     dacl_is(o, 1, 2, 18));
    check("set-ex", SetPrivateObjectSecurityEx(DACL_SECURITY_INFORMATION, parse(L"D:(A;;GA;;;SY)"), &o, 0, &mapping, token) &&
                        dacl_is(o, 1, 7, 18));
    check("destroy", DestroyPrivateObjectSecurity(&o));
    check("new-ex", CreatePrivateObjectSecurityEx(parent, mine, &o, NULL, TRUE, SEF_DACL_AUTO_INHERIT | SEF_AVOID_OWNER_CHECK,
                                                  token, &mapping) &&
                        dacl_is(o, 2, 1, 0));
    check("convert", ConvertToAutoInheritPrivateObjectSecurity(parent, o, &converted, NULL, TRUE, &mapping) &&
                         IsValidSecurityDescriptor(converted) && dacl_is(converted, 2, 1, 0));
    DestroyPrivateObjectSecurity(&converted);
    DestroyPrivateObjectSecurity(&o);
    check("new-multiple", CreatePrivateObjectSecurityWithMultipleInheritance(
                              parent, mine, &o, NULL, 0, FALSE, SEF_DACL_AUTO_INHERIT | SEF_AVOID_OWNER_CHECK, token, &mapping) &&
                              dacl_is(o, 1, 1, 0));
    DestroyPrivateObjectSecurity(&o);
    check("new-other-owner", FAILS(CreatePrivateObjectSecurity(NULL, parse(L"O:WDG:WD"), &o, FALSE, token, &mapping),
                                   ERROR_INVALID_OWNER));
    CloseHandle(token);
}

static void files_and_objects(void) {
    const WCHAR *name = L"m11_b_p08_security.tmp";
    _Alignas(8) BYTE room[512];
    DWORD n = 0;
    HANDLE f = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CloseHandle(f);
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;;FA;;;WD)");
    check("file-set", SetFileSecurityW(name, DACL_SECURITY_INFORMATION, sd));
    check("file-get", GetFileSecurityW(name, DACL_SECURITY_INFORMATION, room, sizeof room, &n) &&
                          dacl_is(room, 1, FILE_ALL_ACCESS, 0));
    check("file-missing", FAILS(SetFileSecurityW(L"m11_b_p08_none.tmp", DACL_SECURITY_INFORMATION, sd), ERROR_FILE_NOT_FOUND));
    f = CreateFileW(name, READ_CONTROL | WRITE_DAC, 0, NULL, OPEN_EXISTING, 0, NULL);
    check("kernel-set", SetKernelObjectSecurity(f, DACL_SECURITY_INFORMATION, parse(L"D:P(A;;FA;;;WD)(A;;FR;;;SY)")));
    n = 0;
    check("kernel-size", FAILS(GetKernelObjectSecurity(f, DACL_SECURITY_INFORMATION, NULL, 0, &n), ERROR_INSUFFICIENT_BUFFER) && n);
    check("kernel-get", GetKernelObjectSecurity(f, DACL_SECURITY_INFORMATION, room, sizeof room, &n) &&
                            dacl_is(room, 2, FILE_ALL_ACCESS, 0));
    CloseHandle(f);
    f = CreateFileW(name, READ_CONTROL, 0, NULL, OPEN_EXISTING, 0, NULL);
    check("kernel-no-right", FAILS(SetKernelObjectSecurity(f, DACL_SECURITY_INFORMATION, sd), ERROR_ACCESS_DENIED));
    CloseHandle(f);
    // A symbolic link is acted on, not followed (Learn, "Symbolic Link
    // Effects on File Systems Functions").
    const WCHAR *link = L"m11_b_p08_security.lnk";
    PSECURITY_DESCRIPTOR other = parse(L"D:P(A;;FR;;;SY)");
    links_allowed(1);
    check("link", symbolic_link(link, name, 0));
    links_allowed(0);
    SetFileSecurityW(name, DACL_SECURITY_INFORMATION, sd);
    SetLastError(0);
    // It succeeds on Windows; minwine has nowhere to keep a link's own.
    observe("link-set", SetFileSecurityW(link, DACL_SECURITY_INFORMATION, other));
    observe("link-set-error", GetLastError());
    check("link-target-kept", GetFileSecurityW(name, DACL_SECURITY_INFORMATION, room, sizeof room, &n) &&
                                  dacl_is(room, 1, FILE_ALL_ACCESS, 0));
    check("link-get", GetFileSecurityW(link, DACL_SECURITY_INFORMATION, room, sizeof room, &n) &&
                          !dacl_is(room, 1, FILE_ALL_ACCESS, 0));
    DeleteFileW(link);
    check("kernel-bad-handle",
          FAILS(GetKernelObjectSecurity((HANDLE)0x7770, DACL_SECURITY_INFORMATION, room, sizeof room, &n), ERROR_INVALID_HANDLE));
    DeleteFileW(name);
}

static DWORD level_of(HANDLE t) {
    DWORD level = 99, n;
    GetTokenInformation(t, TokenImpersonationLevel, &level, sizeof level, &n);
    return level;
}

static void tokens(void) {
    HANDLE primary = NULL, own = NULL, low = NULL, now = NULL, me = GetCurrentThread();
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &primary);
    check("restricted-no", FAILS(IsTokenRestricted(primary), 0xDEAD));
    check("restricted-bad-handle", FAILS(IsTokenRestricted((HANDLE)0x7770), ERROR_INVALID_HANDLE));
    check("impersonate-no-duplicate", FAILS(ImpersonateLoggedOnUser(primary), ERROR_ACCESS_DENIED));
    check("thread-primary", FAILS(SetThreadToken(NULL, primary), ERROR_ACCESS_DENIED));
    ImpersonateSelf(SecurityIdentification);
    OpenThreadToken(me, TOKEN_QUERY | TOKEN_IMPERSONATE, TRUE, &low);
    RevertToSelf();
    // Given to the thread as it is (that run). A thread that identifies only
    // cannot open its process, so it ends before the next part.
    check("impersonate-low", ImpersonateLoggedOnUser(low) && OpenThreadToken(me, TOKEN_QUERY, TRUE, &now) &&
                                 level_of(now) == SecurityIdentification);
    CloseHandle(now);
    RevertToSelf();
    ImpersonateSelf(SecurityImpersonation);
    OpenThreadToken(me, TOKEN_QUERY | TOKEN_IMPERSONATE, TRUE, &own);
    RevertToSelf();
    check("reverted", FAILS(OpenThreadToken(me, TOKEN_QUERY, TRUE, &now), ERROR_NO_TOKEN));
    check("impersonate", ImpersonateLoggedOnUser(own) && OpenThreadToken(me, TOKEN_QUERY, TRUE, &now) &&
                             level_of(now) == SecurityImpersonation);
    CloseHandle(now);
    check("thread-none", SetThreadToken(NULL, NULL) && FAILS(OpenThreadToken(me, TOKEN_QUERY, TRUE, &now), ERROR_NO_TOKEN));
    check("thread-given", SetThreadToken(&me, low) && OpenThreadToken(me, TOKEN_QUERY, TRUE, &now) &&
                              level_of(now) == SecurityIdentification);
    CloseHandle(now);
    RevertToSelf();
    CloseHandle(own);
    CloseHandle(low);
    CloseHandle(primary);
}

/// What AccessCheck grants the user of 0x3, by an access list that ends with
/// Everyone allowed 0x3.
static DWORD granted_of(ACL *a) {
    AnySid system = sid_of(5, 1, 18, 0, 0, 0, 0), everyone = sid_of(1, 1, 0, 0, 0, 0, 0);
    GENERIC_MAPPING mapping = {1, 2, 4, 7};
    PRIVILEGE_SET privileges;
    SECURITY_DESCRIPTOR sd;
    HANDLE token = NULL;
    DWORD n = sizeof privileges, granted = 0;
    BOOL ok = FALSE;
    AddAccessAllowedAce(a, ACL_REVISION_DS, 0x3, &everyone);
    InitializeSecurityDescriptor(&sd, SECURITY_DESCRIPTOR_REVISION);
    SetSecurityDescriptorOwner(&sd, &system, FALSE);
    SetSecurityDescriptorGroup(&sd, &system, FALSE);
    SetSecurityDescriptorDacl(&sd, TRUE, a, FALSE);
    ImpersonateSelf(SecurityImpersonation);
    OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &token);
    RevertToSelf();
    int done = AccessCheck(&sd, token, MAXIMUM_ALLOWED, &mapping, &privileges, &n, &granted, &ok);
    CloseHandle(token);
    return done && ok ? granted : 0;
}

/// What the check cannot work out does not grant (D1282).
static void unevaluated(void) {
    AnySid everyone = sid_of(1, 1, 0, 0, 0, 0, 0);
    GUID g = {1, 2, 3, {4, 5, 6, 7, 8, 9, 10, 11}};
    WCHAR condition[] = L"(Title==\"VP\")";
    _Alignas(8) BYTE buffer[256];
    ACL *a = (ACL *)buffer;
    DWORD n;
    InitializeAcl(a, sizeof buffer, ACL_REVISION_DS);
    check("check-plain", granted_of(a) == 0x3);
    InitializeAcl(a, sizeof buffer, ACL_REVISION_DS);
    AddConditionalAce(a, ACL_REVISION_DS, 0, ACCESS_DENIED_CALLBACK_ACE_TYPE, 0x2, &everyone, condition, &n);
    AddConditionalAce(a, ACL_REVISION_DS, 0, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 0x4, &everyone, condition, &n);
    check("check-conditional", granted_of(a) == 0x1); // [MS-DTYP] 2.4.4.17.3
    InitializeAcl(a, sizeof buffer, ACL_REVISION_DS);
    AddAccessDeniedObjectAce(a, ACL_REVISION_DS, 0, 0x2, &g, NULL, &everyone);
    AddAccessAllowedObjectAce(a, ACL_REVISION_DS, 0, 0x4, &g, NULL, &everyone);
    observe("check-object", granted_of(a));
}

static void audits(void) {
    PSECURITY_DESCRIPTOR sd = parse(L"O:SYG:SYD:(A;;0x3;;;WD)S:(AU;SA;0x1;;;WD)");
    GENERIC_MAPPING mapping = {1, 2, 4, 7};
    DWORD granted = 0;
    BOOL status = FALSE, on_close = FALSE;
    HANDLE token = NULL;
    WCHAR server[] = L"server", type[] = L"type", name[] = L"name";
    int id;
    ImpersonateSelf(SecurityImpersonation);
    OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &token);
    check("audit-check", FAILS(AccessCheckAndAuditAlarmW(server, &id, type, name, sd, 1, &mapping, FALSE, &granted, &status, &on_close),
                               ERROR_PRIVILEGE_NOT_HELD));
    check("audit-check-type", FAILS(AccessCheckByTypeAndAuditAlarmW(server, &id, type, name, sd, NULL, 1, AuditEventObjectAccess, 0, NULL, 0, &mapping, FALSE, &granted, &status, &on_close),
                                    ERROR_PRIVILEGE_NOT_HELD));
    // Without types (that run).
    check("audit-check-list", FAILS(AccessCheckByTypeResultListAndAuditAlarmW(server, &id, type, name, sd, NULL, 1, AuditEventObjectAccess, 0, NULL, 0, &mapping, FALSE, &granted, (DWORD *)&status, &on_close),
                                    ERROR_INVALID_PARAMETER));
    check("audit-check-handle", FAILS(AccessCheckByTypeResultListAndAuditAlarmByHandleW(server, &id, token, type, name, sd, NULL, 1, AuditEventObjectAccess, 0, NULL, 0, &mapping, FALSE, &granted, (DWORD *)&status, &on_close),
                                      ERROR_INVALID_PARAMETER));
    check("audit-open", FAILS(ObjectOpenAuditAlarmW(server, &id, type, name, sd, token, 1, 1, NULL, FALSE, TRUE, &on_close),
                              ERROR_PRIVILEGE_NOT_HELD));
    check("audit-close", FAILS(ObjectCloseAuditAlarmW(server, &id, TRUE), ERROR_PRIVILEGE_NOT_HELD));
    check("audit-delete", FAILS(ObjectDeleteAuditAlarmW(server, &id, TRUE), ERROR_PRIVILEGE_NOT_HELD));
    PRIVILEGE_SET held = {1, 0, {{{8, 0}, 0}}};
    check("audit-privilege", FAILS(ObjectPrivilegeAuditAlarmW(server, &id, token, 1, &held, TRUE), ERROR_PRIVILEGE_NOT_HELD));
    RevertToSelf();
    CloseHandle(token);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    object_entries();
    lists_and_sids();
    descriptors();
    private_objects();
    files_and_objects();
    tokens();
    unevaluated();
    audits();
    return finish();
}
