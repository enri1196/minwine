// level: crt
// link: advapi32
//
// M11, D1281, self-checking (D49, oracle = no): the ANSI forms of advapi32's
// SID, descriptor, account and file security functions against their Unicode
// ones, privilege names, IsTextUnicode, and the ANSI audit functions without
// SeAuditPrivilege, by Learn's contracts. "observe" lines are inferred rules
// for a native run.
#include "m11_b_p08.h"

static void strings(void) {
    AnySid sid = sid_of(5, 5, 21, 40, 50, 60, 1234), *back = NULL;
    char *text = NULL;
    ULONG n = 0;
    check("sid-text", ConvertSidToStringSidA(&sid, &text) && !strcmp(text, "S-1-5-21-40-50-60-1234"));
    check("sid-back", ConvertStringSidToSidA(text, (PSID *)&back) && EqualSid(back, &sid));
    LocalFree(back);
    LocalFree(text);
    check("sid-bad", FAILS(ConvertStringSidToSidA("S-1", (PSID *)&back), ERROR_INVALID_SID));
    PSECURITY_DESCRIPTOR sd = parse(L"O:SYG:BAD:(A;;GR;;;WD)");
    SECURITY_INFORMATION all = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    check("sd-text", ConvertSecurityDescriptorToStringSecurityDescriptorA(sd, SDDL_REVISION_1, all, &text, &n) &&
                         !strcmp(text, "O:SYG:BAD:(A;;GR;;;WD)") && n >= strlen(text));
    LocalFree(text);
    check("sd-revision", FAILS(ConvertSecurityDescriptorToStringSecurityDescriptorA(sd, 9, all, &text, &n),
                               ERROR_UNKNOWN_REVISION));
    LocalFree(sd);
}

static void accounts(void) {
    AnySid system = sid_of(5, 1, 18, 0, 0, 0, 0), nobody = sid_of(5, 5, 21, 1, 2, 3, 4), out;
    char name[64], domain[64];
    WCHAR wname[64], wdomain[64];
    DWORD n = 64, d = 64, wn = 64, wd = 64;
    SID_NAME_USE use = 0, wuse = 0;
    check("account-of-sid", LookupAccountSidA(NULL, &system, name, &n, domain, &d, &use) &&
                                LookupAccountSidW(NULL, &system, wname, &wn, wdomain, &wd, &wuse) && use == wuse);
    char converted[64];
    WideCharToMultiByte(CP_ACP, 0, wname, -1, converted, 64, NULL, NULL);
    check("account-name", !strcmp(name, converted) && n == strlen(name) && d == strlen(domain));
    DWORD need_name = n + 1, need_domain = d + 1;
    n = d = 0;
    check("account-sizes", FAILS(LookupAccountSidA(NULL, &system, NULL, &n, NULL, &d, &use), ERROR_INSUFFICIENT_BUFFER) &&
                               n == need_name && d == need_domain);
    n = d = 64;
    check("account-none", FAILS(LookupAccountSidA(NULL, &nobody, name, &n, domain, &d, &use), ERROR_NONE_MAPPED));
    n = 0, d = 64;
    check("sid-size", FAILS(LookupAccountNameA(NULL, converted, NULL, &n, domain, &d, &use), ERROR_INSUFFICIENT_BUFFER) &&
                          n == GetLengthSid(&system));
    n = sizeof out, d = 64;
    check("sid-of-account", LookupAccountNameA(NULL, converted, &out, &n, domain, &d, &use) && EqualSid(&out, &system) &&
                                use == wuse && d == need_domain - 1);
    n = sizeof out, d = 64;
    check("no-account", FAILS(LookupAccountNameA(NULL, "m11_b_p08_nobody", &out, &n, domain, &d, &use), ERROR_NONE_MAPPED));
}

static void files(void) {
    const char *name = "m11_b_p08_names.tmp";
    _Alignas(8) BYTE a[256], w[256];
    DWORD n = 0, wn = 0;
    CloseHandle(CreateFileA(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    PSECURITY_DESCRIPTOR sd = parse(L"D:P(A;;FA;;;WD)(A;;FR;;;SY)");
    check("file-set", SetFileSecurityA(name, DACL_SECURITY_INFORMATION, sd));
    LocalFree(sd);
    check("file-get", GetFileSecurityA(name, DACL_SECURITY_INFORMATION, a, sizeof a, &n) &&
                          GetFileSecurityW(L"m11_b_p08_names.tmp", DACL_SECURITY_INFORMATION, w, sizeof w, &wn) &&
                          GetSecurityDescriptorLength(a) == GetSecurityDescriptorLength(w) &&
                          !memcmp(a, w, GetSecurityDescriptorLength(a)));
    check("file-size", FAILS(GetFileSecurityA(name, DACL_SECURITY_INFORMATION, NULL, 0, &n), ERROR_INSUFFICIENT_BUFFER) && n);
    check("file-missing", FAILS(GetFileSecurityA("m11_b_p08_none.tmp", DACL_SECURITY_INFORMATION, a, sizeof a, &n),
                                ERROR_FILE_NOT_FOUND));
    DeleteFileA(name);
}

static void privileges(void) {
    static const char *const names[] = {"SeShutdownPrivilege", "SeDebugPrivilege", "SeChangeNotifyPrivilege",
                                        "SeAuditPrivilege", "SeCreateSymbolicLinkPrivilege"};
    int good = 1;
    LUID luid, none = {0x7777, 0};
    char name[64], text[128];
    WCHAR wide[64], wtext[128];
    DWORD n, language = 0;
    for (int i = 0; i < 5; i++) {
        n = 64;
        good &= LookupPrivilegeValueA(NULL, names[i], &luid) && LookupPrivilegeNameA(NULL, &luid, name, &n) &&
                !strcmp(name, names[i]) && n == strlen(name);
    }
    check("privilege-names", good);
    n = 64;
    check("privilege-name-w", LookupPrivilegeNameW(NULL, &luid, wide, &n) && !wcscmp(wide, L"SeCreateSymbolicLinkPrivilege") &&
                                  n == wcslen(wide));
    DWORD room = n;
    check("privilege-short", FAILS(LookupPrivilegeNameW(NULL, &luid, wide, &room), ERROR_INSUFFICIENT_BUFFER) && room == n + 1);
    n = 64;
    check("privilege-none", FAILS(LookupPrivilegeNameA(NULL, &none, name, &n), ERROR_NO_SUCH_PRIVILEGE));
    // The text of winnt.h's "User Right" in Learn's privilege constants.
    n = 128;
    check("display", LookupPrivilegeDisplayNameA(NULL, "SeShutdownPrivilege", text, &n, &language) && n == strlen(text) &&
                         !strcmp(text, "Shut down the system"));
    observe("display-language", language);
    n = 0;
    check("display-size", FAILS(LookupPrivilegeDisplayNameW(NULL, L"SeShutdownPrivilege", NULL, &n, &language),
                                ERROR_INSUFFICIENT_BUFFER) && n == strlen(text) + 1);
    check("display-w", LookupPrivilegeDisplayNameW(NULL, L"SeShutdownPrivilege", wtext, &n, &language) &&
                           !wcscmp(wtext, L"Shut down the system"));
    n = 128;
    check("display-none", FAILS(LookupPrivilegeDisplayNameA(NULL, "SeNothing", text, &n, &language), ERROR_NO_SUCH_PRIVILEGE));
}

static void text_tests(void) {
    static const WCHAR plain[] = L"Any text at all";
    static const char bytes[] = "Any text at all ";
    // As native run 51923981536 answered (D1404): blanks are not ASCII16's.
    INT r = IS_TEXT_UNICODE_ASCII16;
    check("text-ascii16", !IsTextUnicode(plain, sizeof plain - 2, &r) && r == 0);
    r = IS_TEXT_UNICODE_SIGNATURE;
    check("text-no-signature", !IsTextUnicode(plain, sizeof plain - 2, &r) && r == 0);
    r = IS_TEXT_UNICODE_SIGNATURE;
    check("text-signature", IsTextUnicode(L"\xFEFF" L"a", 4, &r) && r == IS_TEXT_UNICODE_SIGNATURE);
    r = IS_TEXT_UNICODE_REVERSE_SIGNATURE;
    check("text-reversed", !IsTextUnicode(L"\xFFFE\x6100", 4, &r) && r == IS_TEXT_UNICODE_REVERSE_SIGNATURE);
    r = IS_TEXT_UNICODE_ODD_LENGTH | IS_TEXT_UNICODE_NULL_BYTES;
    IsTextUnicode(plain, 5, &r);
    check("text-odd-and-nulls", r == (IS_TEXT_UNICODE_ODD_LENGTH | IS_TEXT_UNICODE_NULL_BYTES));
    r = IS_TEXT_UNICODE_ILLEGAL_CHARS;
    IsTextUnicode(L"a\xFFFF", 4, &r);
    check("text-illegal", r == IS_TEXT_UNICODE_ILLEGAL_CHARS);
    check("text-all-tests", IsTextUnicode(plain, sizeof plain - 2, NULL));
    observe("text-of-bytes", IsTextUnicode(bytes, sizeof bytes - 1, NULL));
}

static void audits(void) {
    PSECURITY_DESCRIPTOR sd = parse(L"O:SYG:SYD:(A;;0x3;;;WD)");
    GENERIC_MAPPING mapping = {1, 2, 4, 7};
    DWORD granted = 0;
    BOOL status = FALSE, on_close = FALSE;
    HANDLE token = NULL;
    int id;
    ImpersonateSelf(SecurityImpersonation);
    OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &token);
    check("audit-check", FAILS(AccessCheckAndAuditAlarmA("server", &id, "type", "name", sd, 1, &mapping, FALSE, &granted,
                                                         &status, &on_close),
                               ERROR_PRIVILEGE_NOT_HELD));
    check("audit-check-type",
          FAILS(AccessCheckByTypeAndAuditAlarmA("server", &id, "type", "name", sd, NULL, 1, AuditEventObjectAccess, 0, NULL, 0,
                                                &mapping, FALSE, &granted, &status, &on_close),
                ERROR_PRIVILEGE_NOT_HELD));
    check("audit-check-list",
          FAILS(AccessCheckByTypeResultListAndAuditAlarmA("server", &id, "type", "name", sd, NULL, 1, AuditEventObjectAccess, 0,
                                                          NULL, 0, &mapping, FALSE, &granted, (DWORD *)&status, &on_close),
                ERROR_INVALID_PARAMETER)); // no types (run 51923981536, D1401)
    check("audit-check-handle",
          FAILS(AccessCheckByTypeResultListAndAuditAlarmByHandleA("server", &id, token, "type", "name", sd, NULL, 1,
                                                                  AuditEventObjectAccess, 0, NULL, 0, &mapping, FALSE, &granted,
                                                                  (DWORD *)&status, &on_close),
                ERROR_INVALID_PARAMETER));
    check("audit-open", FAILS(ObjectOpenAuditAlarmA("server", &id, "type", "name", sd, token, 1, 1, NULL, FALSE, TRUE, &on_close),
                              ERROR_PRIVILEGE_NOT_HELD));
    // Nothing was to be audited (that run); and with an audit.
    check("audit-close", ObjectCloseAuditAlarmA("server", &id, FALSE));
    check("audit-delete", ObjectDeleteAuditAlarmA("server", &id, FALSE));
    check("audit-close-audited", FAILS(ObjectCloseAuditAlarmA("server", &id, TRUE), ERROR_PRIVILEGE_NOT_HELD));
    check("audit-delete-audited", FAILS(ObjectDeleteAuditAlarmA("server", &id, TRUE), ERROR_PRIVILEGE_NOT_HELD));
    PRIVILEGE_SET set = {0};
    check("audit-privilege", FAILS(ObjectPrivilegeAuditAlarmA("server", &id, token, 1, &set, TRUE), ERROR_PRIVILEGE_NOT_HELD));
    RevertToSelf();
    CloseHandle(token);
    LocalFree(sd);
}

int main(void) {
    strings();
    accounts();
    files();
    privileges();
    text_tests();
    audits();
    return finish();
}
