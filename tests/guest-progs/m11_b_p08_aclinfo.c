// level: crt
// link: advapi32
//
// M11, D1281, self-checking (D49, oracle = no): trustees, access lists
// described as EXPLICIT_ACCESS entries, the rights and audits they give a
// trustee, a descriptor's parts, and conditional entries, by Learn's
// contracts, [MS-DTYP] 2.4.4.17 and 2.5.1.1, and native run 51923981536
// (D1331). "observe" lines are inferred rules for a native run.
#include "m11_b_p08.h"

WINADVAPI BOOL WINAPI GetStringConditionFromBinary(PBYTE, DWORD, DWORD, LPWSTR *);

static void trustees(void) {
    AnySid system = sid_of(5, 1, 18, 0, 0, 0, 0);
    TRUSTEE_A a;
    TRUSTEE_W w, client;
    WCHAR name[] = L"somebody";
    BuildTrusteeWithNameW(&w, name);
    check("trustee-name", GetTrusteeFormW(&w) == TRUSTEE_IS_NAME && GetTrusteeNameW(&w) == name &&
                              GetTrusteeTypeW(&w) == TRUSTEE_IS_UNKNOWN);
    BuildTrusteeWithSidA(&a, &system);
    check("trustee-sid", GetTrusteeFormA(&a) == TRUSTEE_IS_SID && GetTrusteeTypeA(&a) == TRUSTEE_IS_UNKNOWN &&
                             (void *)a.ptstrName == &system);
    // Learn: NULL; that run had another answer, or another type above.
    observe("trustee-sid-name", GetTrusteeNameA(&a) == NULL ? 0 : (void *)GetTrusteeNameA(&a) == &system ? 1 : 2);
    a.TrusteeType = TRUSTEE_IS_GROUP;
    check("trustee-type", GetTrusteeTypeA(&a) == TRUSTEE_IS_GROUP);
    GUID g1 = {1, 2, 3, {4, 5, 6, 7, 8, 9, 10, 11}}, g2 = {12, 13, 14, {15}};
    OBJECTS_AND_SID os;
    memset(&os, 0xCC, sizeof os);
    BuildTrusteeWithObjectsAndSidW(&w, &os, NULL, &g2, &system);
    check("trustee-objects-sid", GetTrusteeFormW(&w) == TRUSTEE_IS_OBJECTS_AND_SID && (void *)w.ptstrName == &os &&
                                     os.ObjectsPresent == ACE_INHERITED_OBJECT_TYPE_PRESENT &&
                                     !memcmp(&os.InheritedObjectTypeGuid, &g2, sizeof g2) && os.pSid == (SID *)&system);
    // Learn: ptstrName, NULL for a SID trustee; for the object forms the
    // member points to their structure, by Learn's TRUSTEE page (inferred).
    check("trustee-objects-sid-name", (void *)GetTrusteeNameW(&w) == &os);
    BuildTrusteeWithObjectsAndSidA(&a, &os, &g1, &g2, &system);
    check("trustee-objects-both", GetTrusteeFormA(&a) == TRUSTEE_IS_OBJECTS_AND_SID && os.ObjectsPresent == 3 &&
                                      !memcmp(&os.ObjectTypeGuid, &g1, sizeof g1));
    OBJECTS_AND_NAME_W on;
    WCHAR type[] = L"User";
    memset(&on, 0xCC, sizeof on);
    BuildTrusteeWithObjectsAndNameW(&w, &on, SE_DS_OBJECT_ALL, type, NULL, name);
    check("trustee-objects-name", GetTrusteeFormW(&w) == TRUSTEE_IS_OBJECTS_AND_NAME && (void *)w.ptstrName == &on &&
                                      on.ObjectsPresent == ACE_OBJECT_TYPE_PRESENT && on.ObjectType == SE_DS_OBJECT_ALL &&
                                      on.ObjectTypeName == type && on.InheritedObjectTypeName == NULL && on.ptstrName == name);
    check("trustee-objects-name-name", (void *)GetTrusteeNameW(&w) == &on);
    OBJECTS_AND_NAME_A ona;
    char aname[] = "somebody";
    BuildTrusteeWithObjectsAndNameA(&a, &ona, SE_DS_OBJECT, NULL, NULL, aname);
    check("trustee-objects-name-a", GetTrusteeFormA(&a) == TRUSTEE_IS_OBJECTS_AND_NAME && ona.ObjectsPresent == 0 &&
                                        ona.ptstrName == aname && (void *)GetTrusteeNameA(&a) == &ona);
    // No Learn page: what they store is inferred.
    BuildTrusteeWithSidW(&client, &system);
    BuildTrusteeWithNameW(&w, name);
    BuildImpersonateTrusteeW(&w, &client);
    check("impersonate-trustee", w.pMultipleTrustee == &client && w.MultipleTrusteeOperation == TRUSTEE_IS_IMPERSONATE &&
                                     w.ptstrName == name);
    EXPLICIT_ACCESS_W e;
    BuildImpersonateExplicitAccessWithNameW(&e, name, &client, 0x12, GRANT_ACCESS, CONTAINER_INHERIT_ACE);
    check("impersonate-access", e.grfAccessPermissions == 0x12 && e.grfAccessMode == GRANT_ACCESS &&
                                    e.grfInheritance == CONTAINER_INHERIT_ACE && e.Trustee.pMultipleTrustee == &client &&
                                    e.Trustee.ptstrName == name);
    TRUSTEE_A client_a;
    EXPLICIT_ACCESS_A ea;
    BuildTrusteeWithSidA(&client_a, &system);
    BuildImpersonateTrusteeA(&a, &client_a);
    BuildImpersonateExplicitAccessWithNameA(&ea, aname, &client_a, 1, DENY_ACCESS, 0);
    check("impersonate-a", a.pMultipleTrustee == &client_a && ea.Trustee.pMultipleTrustee == &client_a &&
                               ea.grfAccessMode == DENY_ACCESS);
}

static ACL *dacl_of(PSECURITY_DESCRIPTOR sd) {
    BOOL present, defaulted;
    ACL *a = NULL;
    GetSecurityDescriptorDacl(sd, &present, &a, &defaulted);
    return a;
}

static ACL *sacl_of(PSECURITY_DESCRIPTOR sd) {
    BOOL present, defaulted;
    ACL *a = NULL;
    GetSecurityDescriptorSacl(sd, &present, &a, &defaulted);
    return a;
}

static int entry_is(const EXPLICIT_ACCESS_W *e, DWORD mask, ACCESS_MODE mode, DWORD inheritance, DWORD rid) {
    return e->grfAccessPermissions == mask && e->grfAccessMode == mode && e->grfInheritance == inheritance &&
           e->Trustee.TrusteeForm == TRUSTEE_IS_SID && last_rid(e->Trustee.ptstrName) == rid;
}

static void explicit_entries(void) {
    PSECURITY_DESCRIPTOR sd = parse(L"D:(D;;0x2;;;SY)(A;OICI;0x1f;;;BA)");
    PSECURITY_DESCRIPTOR object = parse(L"D:(OA;;0x100;00000001-0002-0003-0405-060708090a0b;;WD)");
    PSECURITY_DESCRIPTOR audit = parse(L"S:(AU;SA;0x4;;;WD)(AU;FA;0x8;;;WD)(AU;SAFA;0x10;;;WD)");
    EXPLICIT_ACCESS_W *list = NULL;
    EXPLICIT_ACCESS_A *list_a = NULL;
    ACL *again = NULL;
    ULONG n = 99;
    check("explicit", GetExplicitEntriesFromAclW(dacl_of(sd), &n, &list) == 0 && n == 2 &&
                          entry_is(&list[0], 2, DENY_ACCESS, 0, 18) &&
                          entry_is(&list[1], 0x1F, GRANT_ACCESS, OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE, 544));
    check("explicit-round", SetEntriesInAclW(n, list, NULL, &again) == 0 && again->AceCount == 2 &&
                                again->AclSize == dacl_of(sd)->AclSize && !memcmp(again + 1, dacl_of(sd) + 1, again->AclSize - 8));
    LocalFree(again);
    LocalFree(list);
    check("explicit-a", GetExplicitEntriesFromAclA(dacl_of(sd), &n, &list_a) == 0 && n == 2 &&
                            list_a[1].grfAccessPermissions == 0x1F && last_rid(list_a[1].Trustee.ptstrName) == 544);
    LocalFree(list_a);
    check("explicit-object", GetExplicitEntriesFromAclW(dacl_of(object), &n, &list) == 0 && n == 1 &&
                                 list[0].Trustee.TrusteeForm == TRUSTEE_IS_OBJECTS_AND_SID);
    OBJECTS_AND_SID *os = (OBJECTS_AND_SID *)list[0].Trustee.ptstrName;
    check("explicit-object-guid", os->ObjectsPresent == ACE_OBJECT_TYPE_PRESENT && os->ObjectTypeGuid.Data1 == 1 &&
                                      os->ObjectTypeGuid.Data4[7] == 11 && last_rid(os->pSid) == 0);
    check("explicit-object-round", SetEntriesInAclW(n, list, NULL, &again) == 0 && again->AceCount == 1 &&
                                       again->AclRevision == ACL_REVISION_DS && again->AclSize == dacl_of(object)->AclSize &&
                                       !memcmp(again + 1, dacl_of(object) + 1, again->AclSize - 8));
    // A deny entry for the same type goes before it, a plain one beside it.
    ACL *more = NULL;
    EXPLICIT_ACCESS_W two[2] = {list[0], list[0]};
    two[0].grfAccessMode = DENY_ACCESS;
    two[1].Trustee.TrusteeForm = TRUSTEE_IS_SID;
    two[1].Trustee.ptstrName = (WCHAR *)os->pSid;
    ACE_HEADER *first = NULL;
    check("explicit-object-merge", SetEntriesInAclW(2, two, again, &more) == 0 && more->AceCount == 3 && IsValidAcl(more) &&
                                       GetAce(more, 0, (void **)&first) && first->AceType == ACCESS_DENIED_OBJECT_ACE_TYPE);
    LocalFree(more);
    LocalFree(again);
    LocalFree(list);
    check("explicit-audit", GetExplicitEntriesFromAclW(sacl_of(audit), &n, &list) == 0 && n >= 3 &&
                                entry_is(&list[0], 4, SET_AUDIT_SUCCESS, 0, 0) && entry_is(&list[1], 8, SET_AUDIT_FAILURE, 0, 0));
    observe("explicit-audit-both", n);
    LocalFree(list);
    ACL empty = {ACL_REVISION, 0, sizeof empty, 0, 0};
    list = (void *)&n;
    DWORD e = GetExplicitEntriesFromAclW(&empty, &n, &list);
    observe("explicit-empty", e);
    check("explicit-empty-count", n == 0);
    empty.AceCount = 1;
    e = GetExplicitEntriesFromAclW(&empty, &n, &list);
    check("explicit-bad", e != 0 && e != ERROR_INVALID_ACL);
    observe("explicit-bad-error", e);
    LocalFree(audit);
    LocalFree(object);
    LocalFree(sd);
}

/// The lists are in the canonical order: any other is `ERROR_INVALID_ACL`
/// (that run), and so is one with a conditional entry.
static void rights(void) {
    AnySid system = sid_of(5, 1, 18, 0, 0, 0, 0), everyone = sid_of(1, 1, 0, 0, 0, 0, 0);
    PSECURITY_DESCRIPTOR sd = parse(L"D:(D;;0x2;;;SY)(A;;0x1;;;WD)(A;;0x7;;;SY)(A;OIIO;0x80;;;SY)"
                                    L"S:(AU;SA;0x1;;;SY)(AU;FA;0x2;;;SY)(AU;SA;0x4;;;SY)(AU;FA;0x8;;;BA)");
    PSECURITY_DESCRIPTOR inherited = parse(L"D:(D;ID;0x1;;;SY)(A;ID;0x3;;;SY)");
    PSECURITY_DESCRIPTOR disordered = parse(L"D:(A;;0x1;;;WD)(D;;0x2;;;SY)S:(AU;SAFA;0x4;;;SY)");
    TRUSTEE_W w;
    TRUSTEE_A a;
    DWORD n = 0;
    ACCESS_MASK m = 0, f = 0;
    char name[] = "Everyone";
    BuildTrusteeWithSidW(&w, &everyone);
    check("effective", GetEffectiveRightsFromAclW(dacl_of(sd), &w, &m) == 0 && m == 0x1);
    check("effective-disordered", GetEffectiveRightsFromAclW(dacl_of(disordered), &w, &m) == ERROR_INVALID_ACL);
    BuildTrusteeWithNameA(&a, name);
    check("effective-a", (m = 0, GetEffectiveRightsFromAclA(dacl_of(sd), &a, &m)) == 0 && m == 0x1);
    BuildTrusteeWithSidW(&w, &system);
    check("effective-deny", GetEffectiveRightsFromAclW(dacl_of(sd), &w, &m) == 0 && (m & 0x86) == 0x4);
    observe("effective-of-system", m);
    // Learn says that it is refused; that run did not.
    check("effective-inherited-deny", GetEffectiveRightsFromAclW(dacl_of(inherited), &w, &m) == 0);
    observe("effective-inherited-deny", m);
    check("audited", GetAuditedPermissionsFromAclW(sacl_of(sd), &w, &m, &f) == 0 && m == 0x5 && f == 0x2);
    BuildTrusteeWithSidA(&a, &system);
    m = f = 0;
    check("audited-a", GetAuditedPermissionsFromAclA(sacl_of(sd), &a, &m, &f) == 0 && m == 0x5 && f == 0x2);
    // An entry for both outcomes counted for neither.
    check("audited-both", GetAuditedPermissionsFromAclW(sacl_of(disordered), &w, &m, &f) == 0 && m == 0 && f == 0);
    _Alignas(8) BYTE buffer[256];
    ACL *conditional = (ACL *)buffer;
    WCHAR condition[] = L"(Title==\"VP\")";
    InitializeAcl(conditional, sizeof buffer, ACL_REVISION);
    AddConditionalAce(conditional, ACL_REVISION, 0, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 0x4, &everyone, condition, &n);
    check("effective-conditional", GetEffectiveRightsFromAclW(conditional, &w, &m) == ERROR_INVALID_ACL);
    // The user's own account is one of Everyone's.
    WCHAR user[64];
    n = 64;
    GetUserNameW(user, &n);
    BuildTrusteeWithNameW(&w, user);
    check("effective-user", GetEffectiveRightsFromAclW(dacl_of(sd), &w, &m) == 0 && (m & 0x1));
    observe("effective-user", m);
    LocalFree(disordered);
    LocalFree(inherited);
    LocalFree(sd);
}

static void parts(void) {
    PSECURITY_DESCRIPTOR sd = parse(L"O:SYG:BAD:(A;;0x1f;;;WD)(D;;0x2;;;SY)S:(AU;SA;0x4;;;WD)");
    PSECURITY_DESCRIPTOR unknown = parse(L"O:S-1-5-21-1-2-3-4");
    TRUSTEE_W *owner = NULL, *group = NULL;
    TRUSTEE_A *owner_a = NULL;
    EXPLICIT_ACCESS_W *access = NULL, *audit = NULL;
    EXPLICIT_ACCESS_A *access_a = NULL;
    ULONG n = 0, na = 0;
    check("parts", LookupSecurityDescriptorPartsW(&owner, &group, &n, &access, &na, &audit, sd) == 0 && n == 2 && na == 1);
    check("parts-owner", owner->TrusteeForm == TRUSTEE_IS_NAME && wcsstr(owner->ptstrName, L"SYSTEM") != NULL);
    check("parts-group", group->TrusteeForm == TRUSTEE_IS_NAME && wcsstr(group->ptstrName, L"Administrators") != NULL);
    // That run had something else than the list's order and the name
    // "Everyone": which of the two is not known.
    int allow = access[0].grfAccessMode != GRANT_ACCESS;
    check("parts-access", access[allow].grfAccessPermissions == 0x1F && access[allow].grfAccessMode == GRANT_ACCESS &&
                              access[!allow].grfAccessPermissions == 0x2 && access[!allow].grfAccessMode == DENY_ACCESS);
    observe("parts-access-allow-at", allow);
    observe("parts-access-form", access[allow].Trustee.TrusteeForm);
    if (access[allow].Trustee.TrusteeForm == TRUSTEE_IS_NAME)
        printf("observe parts-access-name: %ls\n", access[allow].Trustee.ptstrName);
    check("parts-audit", audit[0].grfAccessPermissions == 4 && audit[0].grfAccessMode == SET_AUDIT_SUCCESS);
    LocalFree(audit);
    LocalFree(access);
    LocalFree(group);
    LocalFree(owner);
    check("parts-a", LookupSecurityDescriptorPartsA(&owner_a, NULL, &n, &access_a, NULL, NULL, sd) == 0 && n == 2 &&
                         strstr(owner_a->ptstrName, "SYSTEM"));
    allow = access_a[0].grfAccessMode != GRANT_ACCESS;
    if (access_a[allow].Trustee.TrusteeForm == TRUSTEE_IS_NAME)
        printf("observe parts-a-name: %s\n", access_a[allow].Trustee.ptstrName);
    LocalFree(access_a);
    LocalFree(owner_a);
    owner = NULL;
    check("parts-no-name", LookupSecurityDescriptorPartsW(&owner, NULL, NULL, NULL, NULL, NULL, unknown) == 0);
    if (owner && owner->TrusteeForm == TRUSTEE_IS_NAME)
        printf("observe parts-no-name: %ls\n", owner->ptstrName);
    LocalFree(owner);
    observe("parts-count-alone", LookupSecurityDescriptorPartsW(NULL, NULL, &n, NULL, NULL, NULL, sd));
    LocalFree(unknown);
    LocalFree(sd);
}

static void conditions(void) {
    AnySid users = sid_of(5, 2, 32, 545, 0, 0, 0);
    _Alignas(8) BYTE buffer[512];
    ACL *a = (ACL *)buffer;
    ACCESS_ALLOWED_CALLBACK_ACE *ace;
    // [MS-DTYP] 2.4.4.17.9's dump of (Title=="VP"), padding included.
    static const BYTE dump[] = {0x61, 0x72, 0x74, 0x78, 0xF8, 0x0A, 0,    0,    0,    0x54, 0,
                                0x69, 0,    0x74, 0,    0x6C, 0,    0x65, 0,    0x10, 4,    0,
                                0,    0,    0x56, 0,    0x50, 0,    0x80, 0,    0,    0};
    WCHAR text[] = L"(Title==\"VP\")", bad[] = L"(Title==)", *back = NULL;
    DWORD n = 0;
    InitializeAcl(a, sizeof buffer, ACL_REVISION);
    check("condition", AddConditionalAce(a, ACL_REVISION, OBJECT_INHERIT_ACE, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 0x21, &users, text, &n));
    check("condition-length", n == sizeof(ACL) + 8 + 16 + sizeof dump);
    int got = a->AceCount == 1 && GetAce(a, 0, (void **)&ace);
    check("condition-entry", got && ace->Header.AceType == ACCESS_ALLOWED_CALLBACK_ACE_TYPE &&
                                 ace->Header.AceFlags == OBJECT_INHERIT_ACE && ace->Mask == 0x21 &&
                                 EqualSid(&ace->SidStart, &users) && ace->Header.AceSize == 8 + 16 + sizeof dump);
    check("condition-bytes", got && !memcmp((BYTE *)&ace->SidStart + 16, dump, sizeof dump) && IsValidAcl(a));
    WCHAR deny[] = L"(!(Member_of {SID(BA)}) || @User.Level < 3)";
    check("condition-deny", AddConditionalAce(a, ACL_REVISION, 0, ACCESS_DENIED_CALLBACK_ACE_TYPE, 1, &users, deny, &n) &&
                                a->AceCount == 2 && IsValidAcl(a));
    check("condition-type", FAILS(AddConditionalAce(a, ACL_REVISION, 0, ACCESS_ALLOWED_ACE_TYPE, 1, &users, text, &n),
                                  ERROR_INVALID_PARAMETER));
    SetLastError(0);
    check("condition-bad", !AddConditionalAce(a, ACL_REVISION, 0, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 1, &users, bad, &n));
    check("condition-bad-error", GetLastError() == ERROR_INVALID_ACL);
    InitializeAcl(a, 32, ACL_REVISION);
    check("condition-room", FAILS(AddConditionalAce(a, ACL_REVISION, 0, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 1, &users, text, &n),
                                  ERROR_INSUFFICIENT_BUFFER) &&
                                n == sizeof(ACL) + 8 + 16 + sizeof dump && a->AceCount == 0);
    // GetStringConditionFromBinary has no Learn page; its text is observed.
    check("condition-text", GetStringConditionFromBinary((BYTE *)dump, sizeof dump, 0, &back));
    printf("observe condition-text: %ls\n", back);
    InitializeAcl(a, sizeof buffer, ACL_REVISION);
    check("condition-round", AddConditionalAce(a, ACL_REVISION, 0, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 1, &users, back, &n) &&
                                 GetAce(a, 0, (void **)&ace) && !memcmp((BYTE *)&ace->SidStart + 16, dump, sizeof dump));
    LocalFree(back);
    check("condition-not-one", !GetStringConditionFromBinary((BYTE *)dump + 1, sizeof dump - 1, 0, &back));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    trustees();
    explicit_entries();
    rights();
    parts();
    conditions();
    return finish();
}
