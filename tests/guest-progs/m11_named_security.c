// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D844): GetNamedSecurityInfoW/A, GetSecurityInfo,
// SetNamedSecurityInfoW, SetSecurityInfo and SetEntriesInAclW/A over a
// temporary folder and a registry key, as The Last of Us Part I uses them on
// its save folder. SetEntriesInAclW gives Everyone (S-1-1-0) GENERIC_ALL
// inherited by subfolders and files; SetNamedSecurityInfoW sets it as a
// protected DACL; the folder and the key read it back, and a file and a
// folder created afterwards inherit it. Bad arguments return their Win32
// errors.
//
// Self-checking (D49, oracle = no): Wine 11.23 is not Windows here (D844:
// its file DACLs follow the host mode bits, a protected DACL reads back as
// three entries, nothing is inherited, SACL requests succeed or are
// ERROR_ACCESS_DENIED, and SetEntriesInAclW with a NULL NewAcl faults). The
// expected values are Learn's where it documents them (the "ACE inheritance
// rules": a file's inherited entry mapped and marked INHERITED_ACE, a
// folder's split into an effective entry and an inherit-only one; explicit
// entries before inherited ones) and D844's inferences otherwise (marked
// "inferred" below). No native run has observed them yet.
//
// Prints result lines (counts, masks, flags, and whether a SID is Everyone
// or the token's user; never a SID, an address or a path), "FAIL <what>"
// for each difference, and the failure count as the exit code. It removes
// what it creates.

#include "k32.h"
#include <aclapi.h>

static int failures;
static WCHAR dir_[MAX_PATH], file_[MAX_PATH + 32], sub_[MAX_PATH + 32], miss_[MAX_PATH + 32];
static char dira_[MAX_PATH];
static BYTE everyone[12] = {1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0};
static BYTE user_buf[256];
static PSID user;

static const WCHAR *KEY = L"CURRENT_USER\\Software\\mw_named_security";

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

/// `label err=N`, and whether it is `want`.
static void err_is(const char *label, DWORD got, DWORD want) {
    out(label);
    out(" err=");
    dec(got);
    out("\n");
    if (got != want) {
        out("FAIL ");
        out(label);
        out(" want ");
        dec(want);
        out("\n");
        failures++;
    }
}

/// `dir_\name` in `buf`.
static WCHAR *path(WCHAR *buf, const WCHAR *name) {
    unsigned n = 0;
    for (unsigned i = 0; dir_[i]; i++)
        buf[n++] = dir_[i];
    buf[n++] = '\\';
    for (unsigned i = 0; name[i]; i++)
        buf[n++] = name[i];
    buf[n] = 0;
    return buf;
}

/// 'e' Everyone, 'u' the token's user, 'o' another SID.
static char who(PSID s) {
    if (EqualSid(s, (PSID)everyone))
        return 'e';
    if (user && EqualSid(s, user))
        return 'u';
    return 'o';
}

/// Entry `i` of `acl`, walked by `AceSize` (0 past the end).
static ACCESS_ALLOWED_ACE *ace_at(PACL acl, DWORD i) {
    BYTE *p = (BYTE *)(acl + 1);
    for (DWORD j = 0; j < i; j++)
        p += ((ACE_HEADER *)p)->AceSize;
    return p + sizeof(ACE_HEADER) <= (BYTE *)acl + acl->AclSize ? (ACCESS_ALLOWED_ACE *)p : 0;
}

/// One expected entry: type, flags, mask, and whose SID ('e', 'u').
struct want {
    BYTE type, flags;
    DWORD mask;
    char who;
};

/// Print `acl`'s entries (those of Everyone only when `only_everyone`) and
/// check them against `n` entries `w`.
static void acl_is(const char *label, PACL acl, int only_everyone, int n, const struct want *w) {
    out(label);
    if (!acl) {
        out(" null\n");
        verify(label, n < 0);
        return;
    }
    out("\n");
    int seen = 0, ok = 1;
    for (DWORD i = 0; i < acl->AceCount; i++) {
        ACCESS_ALLOWED_ACE *a = ace_at(acl, i);
        if (!a)
            break;
        char s = who((PSID)&a->SidStart);
        if (only_everyone && s != 'e')
            continue;
        out("  type=");
        dec(a->Header.AceType);
        out(" flags=");
        hex(a->Header.AceFlags);
        out(" mask=");
        hex(a->Mask);
        out(s == 'e' ? " sid=everyone\n" : s == 'u' ? " sid=user\n" : " sid=other\n");
        if (seen < n)
            ok = ok && a->Header.AceType == w[seen].type && a->Header.AceFlags == w[seen].flags &&
                 a->Mask == w[seen].mask && s == w[seen].who;
        seen++;
    }
    out(label);
    out(" aces=");
    dec(seen);
    out("\n");
    verify(label, ok && seen == n);
}

/// A self-relative descriptor's control.
static SECURITY_DESCRIPTOR_CONTROL control_of(PSECURITY_DESCRIPTOR sd) {
    return ((SECURITY_DESCRIPTOR_RELATIVE *)sd)->Control;
}

static void token_user(void) {
    HANDLE t;
    DWORD n = 0;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t)) {
        if (GetTokenInformation(t, TokenUser, user_buf, sizeof user_buf, &n))
            user = ((TOKEN_USER *)user_buf)->User.Sid;
        CloseHandle(t);
    }
}

static EXPLICIT_ACCESS_W entry_for(DWORD mask, ACCESS_MODE mode, DWORD inherit, TRUSTEE_FORM form, void *name) {
    EXPLICIT_ACCESS_W e;
    e.grfAccessPermissions = mask;
    e.grfAccessMode = mode;
    e.grfInheritance = inherit;
    e.Trustee.pMultipleTrustee = 0;
    e.Trustee.MultipleTrusteeOperation = NO_MULTIPLE_TRUSTEE;
    e.Trustee.TrusteeForm = form;
    e.Trustee.TrusteeType = TRUSTEE_IS_UNKNOWN;
    e.Trustee.ptstrName = (LPWSTR)name;
    return e;
}

/// The DACL of file `name` (its descriptor at `*sd`, freed by the caller).
static PACL file_dacl(const char *label, const WCHAR *name, PSECURITY_DESCRIPTOR *sd) {
    PACL dacl = 0;
    *sd = 0;
    err_is(label, GetNamedSecurityInfoW(name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, 0, 0, &dacl, 0, sd), 0);
    return dacl;
}

static const DWORD FILE_ALL = 0x1F01FF;
/// Everyone GENERIC_ALL, inherited by subfolders and files (OI | CI).
static const struct want EVERYONE_GA_OICI = {0, 0x3, GENERIC_ALL, 'e'};

static void files(void) {
    PSID owner = 0, group = 0;
    PACL dacl = 0;
    PSECURITY_DESCRIPTOR sd = 0;
    DWORD r = GetNamedSecurityInfoW(dir_, SE_FILE_OBJECT,
                                    OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                                    &owner, &group, &dacl, 0, &sd);
    err_is("dir-get", r, 0);
    if (r == ERROR_SUCCESS) {
        // A folder the user created is the user's (Learn: the creator owns
        // a new object).
        verify("dir-owner-is-user", owner && user && EqualSid(owner, user));
        verify("dir-group-present", group != 0);
        verify("dir-dacl-present", dacl != 0);
        verify("dir-parts-inside", (BYTE *)owner > (BYTE *)sd && (BYTE *)dacl > (BYTE *)sd);
        verify("dir-self-relative", (control_of(sd) & SE_SELF_RELATIVE) != 0);
        LocalFree(sd);
    }
    // The DACL alone, without the descriptor pointer (Wine's tests, which
    // ran on Windows).
    dacl = 0;
    err_is("dir-get-dacl-only",
           GetNamedSecurityInfoW(dir_, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, 0, 0, &dacl, 0, 0), 0);
    verify("dir-dacl-only-present", dacl != 0);
    owner = 0;
    sd = 0;
    err_is("dir-get-a", GetNamedSecurityInfoA(dira_, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, &owner, 0, 0, 0, &sd),
           0);
    verify("dir-get-a-owner-is-user", owner && user && EqualSid(owner, user));
    LocalFree(sd);

    EXPLICIT_ACCESS_W ea =
        entry_for(GENERIC_ALL, SET_ACCESS, SUB_CONTAINERS_AND_OBJECTS_INHERIT, TRUSTEE_IS_SID, everyone);
    PACL acl = 0;
    err_is("set-entries", SetEntriesInAclW(1, &ea, 0, &acl), 0);
    acl_is("new-acl", acl, 0, 1, &EVERYONE_GA_OICI);
    err_is("dir-set-protected",
           SetNamedSecurityInfoW(dir_, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                                 0, 0, acl, 0),
           0);
    // Read back as set, protected; the explicit entry keeps its generic
    // mask (inferred).
    dacl = file_dacl("dir-get-after", dir_, &sd);
    if (sd) {
        verify("dir-protected", (control_of(sd) & SE_DACL_PROTECTED) != 0);
        acl_is("dir-dacl", dacl, 0, 1, &EVERYONE_GA_OICI);
        LocalFree(sd);
    }

    // What a file and a folder created afterwards inherit (Learn's "ACE
    // inheritance rules").
    HANDLE h = CreateFileW(file_, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    verify("child-file-created", h != INVALID_HANDLE_VALUE);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
    verify("child-dir-created", CreateDirectoryW(sub_, 0));
    static const struct want file_wants[] = {{0, INHERITED_ACE, FILE_ALL, 'e'}};
    dacl = file_dacl("child-file-get", file_, &sd);
    acl_is("child-file-everyone", dacl, 1, 1, file_wants);
    LocalFree(sd);
    static const struct want dir_wants[] = {
        {0, INHERITED_ACE, FILE_ALL, 'e'},
        {0, INHERITED_ACE | INHERIT_ONLY_ACE | CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE, GENERIC_ALL, 'e'},
    };
    dacl = file_dacl("child-dir-get", sub_, &sd);
    acl_is("child-dir-everyone", dacl, 1, 2, dir_wants);
    LocalFree(sd);

    // An unprotected DACL on the child folder: its explicit entry, then what
    // the folder inherits (Learn: explicit entries first), the DACL marked
    // auto-inherited (inferred).
    PACL own = 0;
    EXPLICIT_ACCESS_W mine = entry_for(GENERIC_READ, SET_ACCESS, NO_INHERITANCE, TRUSTEE_IS_SID, user);
    err_is("child-dir-entries", SetEntriesInAclW(1, &mine, 0, &own), 0);
    err_is("child-dir-set-unprotected",
           SetNamedSecurityInfoW(sub_, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
                                 0, 0, own, 0),
           0);
    LocalFree(own);
    dacl = file_dacl("child-dir-get-after", sub_, &sd);
    if (sd) {
        verify("child-dir-auto-inherited", (control_of(sd) & SE_DACL_AUTO_INHERITED) != 0);
        verify("child-dir-not-protected", (control_of(sd) & SE_DACL_PROTECTED) == 0);
        static const struct want wants[] = {{0, 0, GENERIC_READ, 'u'}, dir_wants[0], dir_wants[1]};
        acl_is("child-dir-dacl", dacl, 0, 3, wants);
        LocalFree(sd);
    }

    // GetSecurityInfo on a handle opened with READ_CONTROL; its SACL needs
    // ACCESS_SYSTEM_SECURITY, which the handle lacks (inferred).
    h = CreateFileW(dir_, READ_CONTROL, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS, 0);
    sd = 0;
    dacl = 0;
    err_is("handle-get", GetSecurityInfo(h, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, 0, 0, &dacl, 0, &sd), 0);
    acl_is("handle-dacl", dacl, 0, 1, &EVERYONE_GA_OICI);
    LocalFree(sd);
    sd = 0;
    err_is("handle-get-sacl", GetSecurityInfo(h, SE_FILE_OBJECT, SACL_SECURITY_INFORMATION, 0, 0, 0, 0, &sd),
           ERROR_ACCESS_DENIED);
    CloseHandle(h);

    // SetSecurityInfo through a WRITE_DAC handle.
    h = CreateFileW(dir_, READ_CONTROL | WRITE_DAC, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                    OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0);
    err_is("handle-set",
           SetSecurityInfo(h, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, 0, 0,
                           acl, 0),
           0);
    CloseHandle(h);

    // Bad arguments. A NULL name, no out pointer and the object types are
    // ERROR_INVALID_PARAMETER (inferred; Wine's tests on Windows for the
    // first two); a SACL needs SeSecurityPrivilege, which the token does not
    // hold (inferred: ERROR_PRIVILEGE_NOT_HELD).
    sd = 0;
    err_is("get-null-name", GetNamedSecurityInfoW(0, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, 0, 0, 0, 0, &sd),
           ERROR_INVALID_PARAMETER);
    err_is("get-type-unknown",
           GetNamedSecurityInfoW(dir_, SE_UNKNOWN_OBJECT_TYPE, OWNER_SECURITY_INFORMATION, 0, 0, 0, 0, &sd),
           ERROR_INVALID_PARAMETER);
    err_is("get-type-bad", GetNamedSecurityInfoW(dir_, (SE_OBJECT_TYPE)99, OWNER_SECURITY_INFORMATION, 0, 0, 0, 0, &sd),
           ERROR_INVALID_PARAMETER);
    err_is("get-no-outs", GetNamedSecurityInfoW(dir_, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, 0, 0, 0, 0, 0),
           ERROR_INVALID_PARAMETER);
    err_is("get-missing", GetNamedSecurityInfoW(miss_, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, 0, 0, 0, 0, &sd),
           ERROR_PATH_NOT_FOUND);
    err_is("get-sacl", GetNamedSecurityInfoW(dir_, SE_FILE_OBJECT, SACL_SECURITY_INFORMATION, 0, 0, 0, 0, &sd),
           ERROR_PRIVILEGE_NOT_HELD);
    err_is("set-null-name", SetNamedSecurityInfoW(0, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, 0, 0, acl, 0),
           ERROR_INVALID_PARAMETER);
    err_is("set-sacl", SetNamedSecurityInfoW(dir_, SE_FILE_OBJECT, SACL_SECURITY_INFORMATION, 0, 0, 0, acl),
           ERROR_PRIVILEGE_NOT_HELD);
    LocalFree(acl);
}

static void entries(void) {
    // No entries and no old ACL: success and no ACL (Wine's tests on
    // Windows).
    PACL acl = (PACL)1;
    err_is("entries-none", SetEntriesInAclW(0, 0, 0, &acl), 0);
    verify("entries-none-null", acl == 0);
    EXPLICIT_ACCESS_W ea[2];
    ea[0] = entry_for(GENERIC_READ, GRANT_ACCESS, NO_INHERITANCE, TRUSTEE_IS_SID, everyone);
    err_is("entries-null-out", SetEntriesInAclW(1, ea, 0, 0), ERROR_INVALID_PARAMETER);
    // Names: a well-known account and the special CURRENT_USER; the deny
    // entry first (Learn's canonical order).
    ea[0] = entry_for(GENERIC_READ, GRANT_ACCESS, NO_INHERITANCE, TRUSTEE_IS_NAME, L"Everyone");
    ea[1] = entry_for(FILE_GENERIC_WRITE, DENY_ACCESS, OBJECT_INHERIT_ACE, TRUSTEE_IS_NAME, L"CURRENT_USER");
    acl = 0;
    err_is("entries-names", SetEntriesInAclW(2, ea, 0, &acl), 0);
    static const struct want names[] = {{1, OBJECT_INHERIT_ACE, FILE_GENERIC_WRITE, 'u'}, {0, 0, GENERIC_READ, 'e'}};
    acl_is("names-acl", acl, 0, 2, names);
    // Into an old ACL: a grant adds its rights to the old entry, a revoke
    // drops the allowed ones, no entries copy it (inferred, D794's merge).
    PACL acl2 = 0;
    ea[0] = entry_for(GENERIC_WRITE, GRANT_ACCESS, NO_INHERITANCE, TRUSTEE_IS_SID, everyone);
    err_is("entries-merge", SetEntriesInAclW(1, ea, acl, &acl2), 0);
    static const struct want merged[] = {names[0], {0, 0, GENERIC_READ | GENERIC_WRITE, 'e'}};
    acl_is("merged-acl", acl2, 0, 2, merged);
    LocalFree(acl2);
    acl2 = 0;
    ea[0] = entry_for(0, REVOKE_ACCESS, NO_INHERITANCE, TRUSTEE_IS_SID, everyone);
    err_is("entries-revoke", SetEntriesInAclW(1, ea, acl, &acl2), 0);
    acl_is("revoked-acl", acl2, 0, 1, names);
    LocalFree(acl2);
    acl2 = 0;
    err_is("entries-copy", SetEntriesInAclW(0, 0, acl, &acl2), 0);
    acl_is("copied-acl", acl2, 0, 2, names);
    LocalFree(acl2);
    LocalFree(acl);
    acl = 0;
    ea[0] = entry_for(GENERIC_READ, GRANT_ACCESS, NO_INHERITANCE, TRUSTEE_IS_NAME, L"mw no such account");
    err_is("entries-unknown-name", SetEntriesInAclW(1, ea, 0, &acl), ERROR_NONE_MAPPED);
    EXPLICIT_ACCESS_A eaa;
    eaa.grfAccessPermissions = GENERIC_READ;
    eaa.grfAccessMode = GRANT_ACCESS;
    eaa.grfInheritance = NO_INHERITANCE;
    eaa.Trustee.pMultipleTrustee = 0;
    eaa.Trustee.MultipleTrusteeOperation = NO_MULTIPLE_TRUSTEE;
    eaa.Trustee.TrusteeForm = TRUSTEE_IS_NAME;
    eaa.Trustee.TrusteeType = TRUSTEE_IS_UNKNOWN;
    eaa.Trustee.ptstrName = "Everyone";
    acl = 0;
    err_is("entries-a", SetEntriesInAclA(1, &eaa, 0, &acl), 0);
    acl_is("entries-a-acl", acl, 0, 1, &names[1]);
    LocalFree(acl);
}

static void keys(void) {
    HKEY k = 0;
    DWORD r = RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\mw_named_security", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0);
    err_is("key-create", r, 0);
    if (r != ERROR_SUCCESS)
        return;
    PSID owner = 0;
    PACL dacl = 0;
    PSECURITY_DESCRIPTOR sd = 0;
    r = GetNamedSecurityInfoW(KEY, SE_REGISTRY_KEY, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, &owner, 0,
                              &dacl, 0, &sd);
    err_is("key-get", r, 0);
    verify("key-owner-present", owner != 0);
    verify("key-dacl-present", dacl != 0);
    LocalFree(sd);
    EXPLICIT_ACCESS_W ea =
        entry_for(GENERIC_ALL, SET_ACCESS, SUB_CONTAINERS_AND_OBJECTS_INHERIT, TRUSTEE_IS_SID, everyone);
    PACL acl = 0;
    err_is("key-set-entries", SetEntriesInAclW(1, &ea, 0, &acl), 0);
    err_is("key-set-protected",
           SetNamedSecurityInfoW((LPWSTR)KEY, SE_REGISTRY_KEY,
                                 DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, 0, 0, acl, 0),
           0);
    LocalFree(acl);
    sd = 0;
    dacl = 0;
    err_is("key-get-after",
           GetNamedSecurityInfoW(KEY, SE_REGISTRY_KEY, DACL_SECURITY_INFORMATION, 0, 0, &dacl, 0, &sd), 0);
    if (sd) {
        verify("key-protected", (control_of(sd) & SE_DACL_PROTECTED) != 0);
        acl_is("key-dacl", dacl, 0, 1, &EVERYONE_GA_OICI);
        LocalFree(sd);
    }
    sd = 0;
    dacl = 0;
    err_is("key-handle-get", GetSecurityInfo(k, SE_REGISTRY_KEY, DACL_SECURITY_INFORMATION, 0, 0, &dacl, 0, &sd), 0);
    acl_is("key-handle-dacl", dacl, 0, 1, &EVERYONE_GA_OICI);
    LocalFree(sd);
    sd = 0;
    err_is("key-root-get",
           GetNamedSecurityInfoW(L"CURRENT_USER", SE_REGISTRY_KEY, DACL_SECURITY_INFORMATION, 0, 0, 0, 0, &sd), 0);
    LocalFree(sd);
    sd = 0;
    err_is("key-missing",
           GetNamedSecurityInfoW(L"CURRENT_USER\\Software\\mw_named_security_missing", SE_REGISTRY_KEY,
                                 DACL_SECURITY_INFORMATION, 0, 0, 0, 0, &sd),
           ERROR_FILE_NOT_FOUND);
    RegCloseKey(k);
    verify("key-cleanup", RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\mw_named_security") == ERROR_SUCCESS);
}

void entry(void) {
    token_user();
    DWORD n = GetTempPathW(MAX_PATH, dir_);
    if (n == 0 || n > MAX_PATH - 40)
        ExitProcess(100);
    const WCHAR *leaf = L"mw_named_security";
    for (unsigned i = 0; leaf[i]; i++)
        dir_[n++] = leaf[i];
    dir_[n] = 0;
    for (unsigned i = 0; i <= n; i++)
        dira_[i] = (char)dir_[i];
    verify("setup", CreateDirectoryW(dir_, 0));
    path(file_, L"child.txt");
    path(sub_, L"sub");
    path(miss_, L"missing\\x");
    verify("user", user != 0);
    files();
    entries();
    keys();
    DeleteFileW(file_);
    RemoveDirectoryW(sub_);
    verify("cleanup", RemoveDirectoryW(dir_));
    ExitProcess(failures);
}
