// level: crt
// link: advapi32
//
// M11, D1308, self-checking (D49, oracle = no): the credential functions by
// Learn's contracts: credentials written, read, listed and deleted, domain
// credentials chosen by a server's names, and the marshaled and protected
// text forms. In native run 52106714478 it ended with 0xC0000005 before any
// line was seen, so nothing here is confirmed; what could be the reason (a
// NULL target, a block freed twice after a refused call) is gone (D1417).
// Every credential's name is this program's own, and all are
// deleted again. "observe" lines are inferred rules for a native run.
#include "m11_b_p09.h"
#include <wincred.h>

#ifndef ERROR_NOT_CAPABLE
#define ERROR_NOT_CAPABLE 775
#endif
#define APP L"minwine_p09_App"
#define HOST L"minwine-p09.dev.example.com"
/// What a refused call left is not freed twice.
#define FREE(p) ((p) ? CredFree(p) : (void)0, (p) = NULL)

static CREDENTIALW cred(DWORD type, const WCHAR *target, const char *secret) {
    CREDENTIALW c = {0};
    c.Type = type;
    c.TargetName = (WCHAR *)target;
    c.CredentialBlobSize = (DWORD)strlen(secret);
    c.CredentialBlob = (BYTE *)secret;
    c.Persist = CRED_PERSIST_LOCAL_MACHINE;
    c.UserName = (WCHAR *)L"DOMAIN\\user";
    return c;
}

static int blob_is(const CREDENTIALW *c, const char *s) {
    return c->CredentialBlobSize == strlen(s) && !memcmp(c->CredentialBlob, s, strlen(s));
}

static int inside(const void *block, const void *p) {
    // One block: what it points to comes after it, and near.
    return (const char *)p > (const char *)block && (const char *)p < (const char *)block + 65536;
}

static void generic(void) {
    CREDENTIALW c = cred(CRED_TYPE_GENERIC, APP, "secret"), *r = NULL;
    CREDENTIAL_ATTRIBUTEW a[2] = {{(WCHAR *)L"minwine_one", 0, 3, (BYTE *)"abc"}, {(WCHAR *)L"minwine_two", 0, 0, NULL}};
    FILETIME before, after;
    c.Comment = (WCHAR *)L"a comment";
    c.TargetAlias = (WCHAR *)L"alias";
    c.AttributeCount = 2;
    c.Attributes = a;
    GetSystemTimeAsFileTime(&before);
    check("write", CredWriteW(&c, 0));
    GetSystemTimeAsFileTime(&after);
    int ok = CredReadW(APP, CRED_TYPE_GENERIC, 0, &r);
    check("read", ok);
    if (!ok)
        return;
    check("read.strings", !lstrcmpW(r->TargetName, APP) && !lstrcmpW(r->Comment, L"a comment") && !lstrcmpW(r->UserName, L"DOMAIN\\user"));
    check("read.blob", blob_is(r, "secret") && r->Type == CRED_TYPE_GENERIC && r->Persist == CRED_PERSIST_LOCAL_MACHINE && r->Flags == 0);
    check("read.attributes", r->AttributeCount == 2 && !lstrcmpW(r->Attributes[0].Keyword, L"minwine_one") && r->Attributes[0].ValueSize == 3 && !memcmp(r->Attributes[0].Value, "abc", 3) && r->Attributes[1].ValueSize == 0);
    check("read.time", CompareFileTime(&r->LastWritten, &before) >= 0 && CompareFileTime(&r->LastWritten, &after) <= 0);
    check("read.one-block", inside(r, r->TargetName) && inside(r, r->CredentialBlob) && inside(r, r->Attributes) && inside(r, r->Attributes[0].Value));
    observe("generic-alias", r->TargetAlias && !lstrcmpW(r->TargetAlias, L"alias"));
    FREE(r);

    CREDENTIALA *ra = NULL;
    check("read.ansi", CredReadA("MINWINE_P09_APP", CRED_TYPE_GENERIC, 0, &ra) && !strcmp(ra->TargetName, "minwine_p09_App") && !strcmp(ra->UserName, "DOMAIN\\user") && ra->CredentialBlobSize == 6 && !strcmp(ra->Attributes[1].Keyword, "minwine_two"));
    FREE(ra);

    c.CredentialBlobSize = 0;
    c.AttributeCount = 0;
    c.Comment = NULL;
    check("preserve", CredWriteW(&c, CRED_PRESERVE_CREDENTIAL_BLOB) && CredReadW(APP, CRED_TYPE_GENERIC, 0, &r) && blob_is(r, "secret") && !r->Comment && !r->AttributeCount);
    FREE(r);
    c.CredentialBlobSize = 1;
    check("preserve.with-blob", FAILS(CredWriteW(&c, CRED_PRESERVE_CREDENTIAL_BLOB), ERROR_INVALID_PARAMETER));
    c.CredentialBlobSize = 0;
    c.TargetName = (WCHAR *)L"minwine_p09_none";
    check("preserve.none", FAILS(CredWriteW(&c, CRED_PRESERVE_CREDENTIAL_BLOB), ERROR_NOT_FOUND));
    c.TargetName = (WCHAR *)APP;
    check("replace", CredWriteW(&c, 0) && CredReadW(APP, CRED_TYPE_GENERIC, 0, &r) && r->CredentialBlobSize == 0);
    observe("empty-blob-null", r && !r->CredentialBlob);
    FREE(r);

    // A session's credential takes the place of the stored one.
    c = cred(CRED_TYPE_GENERIC, APP, "session");
    c.Persist = CRED_PERSIST_SESSION;
    check("session", CredWriteW(&c, 0) && CredReadW(APP, CRED_TYPE_GENERIC, 0, &r) && blob_is(r, "session") && r->Persist == CRED_PERSIST_SESSION);
    FREE(r);
    check("read.other-type", FAILS(CredReadW(APP, CRED_TYPE_DOMAIN_PASSWORD, 0, &r), ERROR_NOT_FOUND));
    check("read.flags", FAILS(CredReadW(APP, CRED_TYPE_GENERIC, 1, &r), ERROR_INVALID_FLAGS));
    check("find-best", CredFindBestCredentialW(APP, CRED_TYPE_GENERIC, 0, &r) && blob_is(r, "session"));
    FREE(r);
    check("find-best.none", FAILS(CredFindBestCredentialA("minwine_p09_none", CRED_TYPE_GENERIC, 0, &ra), ERROR_NOT_FOUND));
    check("rename", FAILS(CredRenameW(APP, L"minwine_p09_new", CRED_TYPE_GENERIC, 0), ERROR_NOT_SUPPORTED) && FAILS(CredRenameA("a", "b", 1, 0), ERROR_NOT_SUPPORTED));
    check("delete.flags", FAILS(CredDeleteW(APP, CRED_TYPE_GENERIC, 1), ERROR_INVALID_FLAGS));
    check("delete", CredDeleteW(APP, CRED_TYPE_GENERIC, 0));
    check("delete.gone", FAILS(CredDeleteA("minwine_p09_App", CRED_TYPE_GENERIC, 0), ERROR_NOT_FOUND) && FAILS(CredReadW(APP, CRED_TYPE_GENERIC, 0, &r), ERROR_NOT_FOUND));
}

static DWORD error_of(CREDENTIALW *c) {
    SetLastError(0);
    if (!CredWriteW(c, 0))
        return GetLastError();
    CredDeleteW(c->TargetName, c->Type, 0);
    return 0;
}

static void refused(void) {
    static BYTE big[5 * 512 + 1];
    CREDENTIALW c = cred(CRED_TYPE_GENERIC, APP, "x");
    CREDENTIALA ca = {0};
    ca.Type = CRED_TYPE_GENERIC;
    ca.TargetName = "minwine_p09_\xe9";
    ca.Persist = CRED_PERSIST_LOCAL_MACHINE;
    CREDENTIALW *r = NULL;
    check("write.ansi", CredWriteA(&ca, 0) && CredReadW(L"minwine_p09_\x00e9", CRED_TYPE_GENERIC, 0, &r) && !r->UserName);
    FREE(r);
    check("delete.ansi", CredDeleteA("minwine_p09_\xe9", CRED_TYPE_GENERIC, 0));
    check("write.flags", FAILS(CredWriteW(&c, 2), ERROR_INVALID_FLAGS));
    c.CredentialBlob = big;
    c.CredentialBlobSize = 5 * 512;
    check("blob.largest", returned(error_of(&c), 0));
    c.CredentialBlobSize++;
    observe("blob-too-large", error_of(&c));
    c = cred(CRED_TYPE_GENERIC, APP, "x");
    c.TargetName = (WCHAR *)L"";
    observe("target-empty", error_of(&c));
    c.TargetName = (WCHAR *)APP;
    c.Persist = 0;
    observe("persist-none", error_of(&c));
    c.Persist = CRED_PERSIST_LOCAL_MACHINE;
    c.Type = CRED_TYPE_DOMAIN_VISIBLE_PASSWORD;
    observe("type-visible-password", error_of(&c));
    c.Type = 99;
    observe("type-99", error_of(&c));
    c.Type = CRED_TYPE_GENERIC;
    c.Flags = 0x10;
    observe("flags-undefined", error_of(&c));
    c.Flags = CRED_FLAGS_USERNAME_TARGET;
    observe("flags-username-target", error_of(&c));
    c = cred(CRED_TYPE_DOMAIN_PASSWORD, HOST, "x");
    c.UserName = (WCHAR *)L"user";
    observe("user-plain", error_of(&c));
    c.UserName = NULL;
    check("user.null", returned(error_of(&c), ERROR_BAD_USERNAME));
    c = cred(CRED_TYPE_DOMAIN_CERTIFICATE, HOST, "x");
    check("user.not-certificate", returned(error_of(&c), ERROR_BAD_USERNAME));
}

static void listed(void) {
    const WCHAR *names[3] = {L"minwine_p09_List1", L"minwine_p09_list2", L"minwine_p09_Other"};
    CREDENTIALW c, **list = NULL;
    CREDENTIALA **ansi = NULL;
    DWORD n = 0, seen = 0;
    int ok = 1;
    check("enumerate.none", FAILS(CredEnumerateW(L"minwine_p09_*", 0, &n, &list), ERROR_NOT_FOUND));
    for (int i = 0; i < 3; i++) {
        c = cred(CRED_TYPE_GENERIC, names[i], i == 1 ? "two" : "one");
        c.Persist = i == 2 ? CRED_PERSIST_SESSION : CRED_PERSIST_LOCAL_MACHINE;
        ok &= CredWriteW(&c, 0);
    }
    check("enumerate.filter", ok && CredEnumerateW(L"MINWINE_p09_list*", 0, &n, &list) && n == 2);
    for (DWORD i = 0; list && i < n; i++)
        seen |= !lstrcmpW(list[i]->TargetName, names[0]) && blob_is(list[i], "one") ? 1 : !lstrcmpW(list[i]->TargetName, names[1]) && blob_is(list[i], "two") ? 2 : 8;
    check("enumerate.filter-both", seen == 3);
    FREE(list);
    check("enumerate.session", CredEnumerateA("minwine_p09_*", 0, &n, &ansi) && n == 3);
    FREE(ansi);
    check("enumerate.all", CredEnumerateW(NULL, 0, &n, &list) && n >= 3);
    FREE(list);
    check("enumerate.flags", FAILS(CredEnumerateW(L"x*", CRED_ENUMERATE_ALL_CREDENTIALS, &n, &list), ERROR_INVALID_FLAGS) && FAILS(CredEnumerateW(NULL, 2, &n, &list), ERROR_INVALID_FLAGS));
    seen = 0;
    if (CredEnumerateW(NULL, CRED_ENUMERATE_ALL_CREDENTIALS, &n, &list)) {
        for (DWORD i = 0; i < n; i++) {
            const WCHAR *colon = wcschr(list[i]->TargetName, L':'), *target = colon ? wcsstr(colon, L"target=") : NULL;
            if (target && !lstrcmpW(target + 7, names[0]))
                seen = 1 + 2 * !wcsncmp(list[i]->TargetName, L"LegacyGeneric:", 14);
        }
        FREE(list);
    }
    check("enumerate.namespace", seen != 0);
    observe("enumerate-legacy-generic", seen == 3);
    observe("delete-by-namespace", CredDeleteW(L"LegacyGeneric:target=minwine_p09_List1", CRED_TYPE_GENERIC, 0));
    CredDeleteW(names[0], CRED_TYPE_GENERIC, 0);
    check("enumerate.delete", CredDeleteW(names[1], CRED_TYPE_GENERIC, 0) && CredDeleteW(names[2], CRED_TYPE_GENERIC, 0) && FAILS(CredEnumerateA("minwine_p09_*", 0, &n, &ansi), ERROR_NOT_FOUND));
}

static void domain(void) {
    // Best last: each new one takes the place of the one before.
    const WCHAR *targets[] = {L"*.example.com", L"*.dev.example.com", HOST};
    CREDENTIAL_TARGET_INFORMATIONW t = {0}, *info = NULL;
    CREDENTIAL_TARGET_INFORMATIONA ta = {0}, *infoa = NULL;
    CREDENTIALW **list = NULL, c;
    DWORD n = 0, types[2] = {CRED_TYPE_DOMAIN_PASSWORD, CRED_TYPE_DOMAIN_CERTIFICATE};
    t.TargetName = (WCHAR *)L"minwine-p09";
    check("domain.no-name", FAILS(CredReadDomainCredentialsW(&t, 0, &n, &list), ERROR_INVALID_PARAMETER));
    t.DnsServerName = (WCHAR *)HOST;
    t.CredTypeCount = 2;
    t.CredTypes = types;
    check("domain.flags", FAILS(CredReadDomainCredentialsW(&t, 2, &n, &list), ERROR_INVALID_FLAGS));
    check("target-info.none", FAILS(CredGetTargetInfoW(L"minwine-p09", 0, &info), ERROR_NOT_FOUND) && FAILS(CredGetTargetInfoW(L"minwine-p09", 2, &info), ERROR_INVALID_FLAGS));
    check("domain.none", FAILS(CredReadDomainCredentialsW(&t, CRED_CACHE_TARGET_INFORMATION, &n, &list), ERROR_NOT_FOUND));
    check("target-info", CredGetTargetInfoW(L"MINWINE-P09", 0, &info) && !lstrcmpW(info->DnsServerName, HOST) && !info->NetbiosDomainName && info->CredTypeCount == 2 && info->CredTypes[1] == CRED_TYPE_DOMAIN_CERTIFICATE);
    FREE(info);
    check("target-info.ansi", CredGetTargetInfoA("minwine-p09", 0, &infoa) && !strcmp(infoa->TargetName, "minwine-p09"));
    FREE(infoa);
    int ok = 1;
    for (int i = 0; i < 3; i++) {
        c = cred(CRED_TYPE_DOMAIN_PASSWORD, targets[i], "p\0w\0");
        ok &= CredWriteDomainCredentialsW(&t, &c, 0) && CredReadDomainCredentialsW(&t, 0, &n, &list) && n == 1 && !lstrcmpW(list[0]->TargetName, targets[i]);
        FREE(list);
        list = NULL;
    }
    check("domain.most-specific", ok);
    CREDENTIALW *r = NULL;
    check("domain.no-blob", CredReadW(HOST, CRED_TYPE_DOMAIN_PASSWORD, 0, &r) && r->CredentialBlobSize == 0);
    FREE(r);
    ta.NetbiosServerName = "OTHER";
    ta.DnsServerName = "other.example.com";
    CREDENTIALA **lista = NULL;
    check("domain.ansi", CredReadDomainCredentialsA(&ta, 0, &n, &lista) && n == 1 && !strcmp(lista[0]->TargetName, "*.example.com"));
    FREE(lista);
    c = cred(CRED_TYPE_DOMAIN_PASSWORD, L"other.example.org", "x");
    check("domain.no-match", FAILS(CredWriteDomainCredentialsW(&t, &c, 0), ERROR_INVALID_PARAMETER));
    c = cred(CRED_TYPE_GENERIC, HOST, "x");
    check("domain.generic", FAILS(CredWriteDomainCredentialsW(&t, &c, 0), ERROR_INVALID_PARAMETER));
    CREDENTIALA ca = {0};
    ca.Type = CRED_TYPE_DOMAIN_PASSWORD;
    ca.TargetName = "other";
    ca.UserName = "user@example.com";
    ca.Persist = CRED_PERSIST_SESSION;
    check("domain.write-ansi", CredWriteDomainCredentialsA(&ta, &ca, 0) && CredDeleteA("OTHER", CRED_TYPE_DOMAIN_PASSWORD, 0));

    // A certificate credential: its PIN is never given back.
    CERT_CREDENTIAL_INFO cert = {sizeof cert, {1, 2, 3}};
    WCHAR *user = NULL;
    c = cred(CRED_TYPE_DOMAIN_CERTIFICATE, HOST, "");
    check("domain.marshal", CredMarshalCredentialW(CertCredential, &cert, &user));
    c.UserName = user;
    ok = CredWriteW(&c, 0);
    observe("certificate-credential", ok);
    if (ok) {
        check("domain.order", CredReadDomainCredentialsW(&t, 0, &n, &list) && n == 2 && list[0]->Type == CRED_TYPE_DOMAIN_PASSWORD && list[1]->Type == CRED_TYPE_DOMAIN_CERTIFICATE);
        FREE(list);
        t.CredTypeCount = 0;
        check("domain.default-order", CredReadDomainCredentialsW(&t, 0, &n, &list) && n == 2 && list[0]->Type == CRED_TYPE_DOMAIN_CERTIFICATE && list[1]->Type == CRED_TYPE_DOMAIN_PASSWORD);
        if (list)
            observe("certificate-flags", list[0]->Flags);
        FREE(list);
        CredDeleteW(HOST, CRED_TYPE_DOMAIN_CERTIFICATE, 0);
    }
    FREE(user);
    ok = 1;
    for (int i = 0; i < 3; i++)
        ok &= CredDeleteW(targets[i], CRED_TYPE_DOMAIN_PASSWORD, 0);
    check("domain.deleted", ok);
}

static void session_types(void) {
    DWORD types[CRED_TYPE_MAXIMUM + 1];
    memset(types, 0xEE, sizeof types);
    check("session-types", CredGetSessionTypes(CRED_TYPE_MAXIMUM, types) && types[CRED_TYPE_GENERIC] >= CRED_PERSIST_SESSION && types[CRED_TYPE_MAXIMUM] == 0xEEEEEEEE);
    for (int i = 0; i < CRED_TYPE_MAXIMUM; i++)
        printf("observe session-type.%d: 0x%lx\n", i, types[i]);
}

static void marshaling(void) {
    CERT_CREDENTIAL_INFO cert = {sizeof cert, {0}}, *back = NULL;
    USERNAME_TARGET_CREDENTIAL_INFO name = {(WCHAR *)L"DOMAIN\\us\x00e9r"}, *named = NULL;
    WCHAR *w = NULL;
    char *a = NULL;
    CRED_MARSHAL_TYPE type = 0;
    for (int i = 0; i < CERT_HASH_LENGTH; i++)
        cert.rgbHashOfCert[i] = (UCHAR)(i * 13);
    check("marshal", CredMarshalCredentialW(CertCredential, &cert, &w) && CredIsMarshaledCredentialW(w));
    printf("observe marshaled-certificate: %ls\n", w);
    check("unmarshal", CredUnmarshalCredentialW(w, &type, (void **)&back) && type == CertCredential && back->cbSize == sizeof cert && !memcmp(back, &cert, sizeof cert));
    FREE(back);
    FREE(w);
    check("marshal.ansi", CredMarshalCredentialA(UsernameTargetCredential, &name, &a) && CredIsMarshaledCredentialA(a));
    printf("observe marshaled-user: %s\n", a);
    check("unmarshal.ansi", CredUnmarshalCredentialA(a, &type, (void **)&named) && type == UsernameTargetCredential && !lstrcmpW(named->UserName, name.UserName));
    FREE(named);
    FREE(a);
    check("marshal.type", FAILS(CredMarshalCredentialW(99, &cert, &w), ERROR_INVALID_PARAMETER));
    check("unmarshal.other", FAILS(CredUnmarshalCredentialW(L"DOMAIN\\user", &type, (void **)&back), ERROR_INVALID_PARAMETER));
    check("is-marshaled.other", !CredIsMarshaledCredentialW(L"DOMAIN\\user") && !CredIsMarshaledCredentialA("@@") && !CredIsMarshaledCredentialA(""));
}

static void protection(void) {
    static WCHAR out[4096], back[64];
    static char outa[4096], backa[64];
    WCHAR plain[] = L"pass word";
    CRED_PROTECTION_TYPE type = 9;
    DWORD n = 0, need;
    check("protect.size", FAILS(CredProtectW(FALSE, plain, 10, NULL, &n, NULL), ERROR_INSUFFICIENT_BUFFER) && n > 10);
    need = n = 4096;
    check("protect", CredProtectW(FALSE, plain, 10, out, &need, &type) && type == CredUserProtection && lstrcmpW(out, plain) && !wcsstr(out, L"pass"));
    observe("protect-count", need == (DWORD)lstrlenW(out) + 1);
    check("is-protected", CredIsProtectedW(out, &type) && type == CredUserProtection && CredIsProtectedW(plain, &type) && type == CredUnprotected);
    n = 3;
    check("unprotect.small", FAILS(CredUnprotectW(FALSE, out, lstrlenW(out) + 1, back, &n), ERROR_INSUFFICIENT_BUFFER) && n == 10);
    n = 64;
    check("unprotect", CredUnprotectW(FALSE, out, lstrlenW(out) + 1, back, &n) && !lstrcmpW(back, plain));
    observe("unprotect-count", n);
    n = 4096;
    check("protect.ansi", CredProtectA(FALSE, "secret", 7, outa, &n, &type) && CredIsProtectedA(outa, &type) && type == CredUserProtection);
    n = 64;
    check("unprotect.ansi", CredUnprotectA(FALSE, outa, (DWORD)strlen(outa) + 1, backa, &n) && !strcmp(backa, "secret"));
    n = 64;
    SetLastError(0);
    CredUnprotectW(FALSE, plain, 10, back, &n);
    observe("unprotect-plain", GetLastError());
}

int main(void) {
    generic();
    refused();
    listed();
    domain();
    session_types();
    marshaling();
    protection();
    return finish();
}
