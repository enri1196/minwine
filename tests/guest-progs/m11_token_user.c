// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D794): the token's user is the prefix's own user SID, the one whose
// hive is HKEY_USERS\<sid>, and the crash client's BuildSecurityDescriptorW
// call over its SDDL descriptor grants it GENERIC_ALL.
//
//   check user          GetTokenInformation(TokenUser): S-1-5-21-a-b-c-1001
//   check hive          HKEY_USERS\<that SID> opens
//   check member        CheckTokenMembership(NULL, user) is TRUE
//   check explicit      BuildExplicitAccessWithNameW fills a name trustee
//   check build         BuildSecurityDescriptorW(CURRENT_USER, GENERIC_ALL,
//                       GRANT_ACCESS) over the crash client's descriptor:
//                       success, self-relative, the SACL kept, the DACL
//                       with three entries, the user's first (D794's
//                       inferred order; the native probe prints Windows')
//   check none-mapped   another trustee name is ERROR_NONE_MAPPED
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code.

#include "k32.h"
#include <aclapi.h>
#include <sddl.h>

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static BYTE info[512];
static WCHAR name[128];
static WCHAR current_user[] = L"CURRENT_USER";
static WCHAR someone[] = L"SomeoneElse";

static WCHAR *wnum(WCHAR *p, DWORD n) {
    WCHAR t[12];
    int k = 0;
    do {
        t[k++] = (WCHAR)('0' + n % 10);
        n /= 10;
    } while (n);
    while (k)
        *p++ = t[--k];
    *p = 0;
    return p;
}

void entry(void) {
    HANDLE t = 0;
    DWORD need = 0;
    verify("open-token", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t));
    BOOL got = GetTokenInformation(t, TokenUser, info, sizeof info, &need);
    TOKEN_USER *u = (TOKEN_USER *)info;
    SID *s = got ? (SID *)u->User.Sid : 0;
    verify("user", s && s->Revision == 1 && s->IdentifierAuthority.Value[5] == 5 && s->SubAuthorityCount == 5 &&
                       s->SubAuthority[0] == 21 && *GetSidSubAuthority(s, 4) == 1001 && u->User.Attributes == 0 &&
                       (BYTE *)s == info + sizeof(TOKEN_USER) && need == sizeof(TOKEN_USER) + 28);
    if (!s)
        ExitProcess(failures);
    WCHAR *p = name;
    const WCHAR *prefix = L"S-1-5";
    while (*prefix)
        *p++ = *prefix++;
    for (int i = 0; i < 5; i++) {
        *p++ = '-';
        p = wnum(p, *GetSidSubAuthority(s, i));
    }
    HKEY k = 0;
    verify("hive", RegOpenKeyExW(HKEY_USERS, name, 0, KEY_READ, &k) == ERROR_SUCCESS);
    if (k)
        RegCloseKey(k);
    BOOL member = FALSE;
    verify("member", CheckTokenMembership(0, s, &member) && member);

    EXPLICIT_ACCESS_W ea;
    BuildExplicitAccessWithNameW(&ea, current_user, GENERIC_ALL, GRANT_ACCESS, NO_INHERITANCE);
    verify("explicit", ea.grfAccessPermissions == GENERIC_ALL && ea.grfAccessMode == GRANT_ACCESS &&
                           ea.grfInheritance == 0 && ea.Trustee.TrusteeForm == TRUSTEE_IS_NAME &&
                           ea.Trustee.TrusteeType == TRUSTEE_IS_UNKNOWN && ea.Trustee.pMultipleTrustee == 0 &&
                           ea.Trustee.ptstrName == current_user);
    PSECURITY_DESCRIPTOR old = 0, sd = 0;
    verify("sddl", ConvertStringSecurityDescriptorToSecurityDescriptorW(
                       L"D:(A;;GA;;;SY)(A;;GWGR;;;S-1-15-2-1)S:(ML;;;;;S-1-16-0)", 1, &old, 0));
    ULONG size = 0;
    DWORD r = BuildSecurityDescriptorW(0, 0, 1, &ea, 0, 0, old, &size, &sd);
    verify("build", r == ERROR_SUCCESS && sd != 0);
    if (sd) {
        SECURITY_DESCRIPTOR_RELATIVE *h = (SECURITY_DESCRIPTOR_RELATIVE *)sd;
        verify("  self-relative", (h->Control & (SE_SELF_RELATIVE | SE_DACL_PRESENT | SE_SACL_PRESENT)) ==
                                      (SE_SELF_RELATIVE | SE_DACL_PRESENT | SE_SACL_PRESENT));
        ACL *sacl = (ACL *)((BYTE *)sd + h->Sacl);
        ACL *dacl = (ACL *)((BYTE *)sd + h->Dacl);
        verify("  sacl", h->Sacl && sacl->AceCount == 1);
        verify("  dacl", h->Dacl && dacl->AceCount == 3);
        ACCESS_ALLOWED_ACE *first = (ACCESS_ALLOWED_ACE *)(dacl + 1);
        verify("  user-first", first->Header.AceType == ACCESS_ALLOWED_ACE_TYPE && first->Mask == GENERIC_ALL &&
                                   EqualSid((PSID)&first->SidStart, s));
        verify("  size", size >= h->Dacl + dacl->AclSize);
        LocalFree(sd);
    }
    BuildExplicitAccessWithNameW(&ea, someone, GENERIC_READ, GRANT_ACCESS, NO_INHERITANCE);
    sd = 0;
    verify("none-mapped", BuildSecurityDescriptorW(0, 0, 1, &ea, 0, 0, old, &size, &sd) == ERROR_NONE_MAPPED && !sd);
    LocalFree(old);
    CloseHandle(t);
    ExitProcess(failures);
}
