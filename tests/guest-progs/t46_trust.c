// level: kernel32-only
// link: crypt32 wintrust advapi32 shlwapi version
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 46 step 3 (D739, D740): crypt32's signed-message subset,
// wintrust's Authenticode verification, and the functions the runs reached
// after them.
//
// - crypt32: CryptQueryObject on a signed image, its message
//   (CryptMsgGetParam: counts, CMSG_SIGNER_INFO) and store
//   (CertFindCertificateInStore, the contexts, CertCloseStore's check
//   flag), the names (CertNameToStrW, CertGetNameStringA/W) and the
//   properties (key identifier, SHA-1, a property never set).
// - wintrust: WinVerifyTrust(WINTRUST_ACTION_GENERIC_VERIFY_V2) on the
//   staged images, made by `cargo test -p certs fixtures` (a test root, a
//   P-256 code-signing leaf, a P-384 timestamping authority): valid,
//   tampered, unsigned, expired without a timestamp, expired with an
//   RFC 3161 timestamp, untrusted root, a missing file and a file that is
//   not a PE. The test root is trusted by adding it to the machine's root
//   store in the registry (HKLM\SOFTWARE\Microsoft\SystemCertificates\ROOT,
//   D739 §5) and removed at the end.
// - D740: VerQueryValueW, GetPrivateProfileSectionNamesW and
//   GetPrivateProfileIntW, the application-restart registration,
//   PathMatchSpecW, AssocQueryStringW (ASSOCSTR_COMMAND from HKCU's
//   classes), GetStringTypeExW/A.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Many rules are
// minwine's reading (D739's and D740's "inferred"), the registry blob form
// among them, and no native run has been made, so there are no goldens.
// Writing HKLM needs an administrator on Windows.

#include "k32.h"
#include <wincrypt.h>
#include <wintrust.h>
#include <softpub.h>
#include <shlwapi.h>
#include <winver.h>

static int failures;

// Values compare as 32-bit words (BOOL, DWORD, LONG and HRESULT alike).
static void expect(const char *name, long long got, long long want) {
    got = (unsigned)got;
    want = (unsigned)want;
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

static int asame(const char *a, const char *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

static DWORD read_all(const char *name, BYTE *buf, DWORD cap) {
    HANDLE h = CreateFileA(name, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD got = 0;
    ReadFile(h, buf, cap, &got, 0);
    CloseHandle(h);
    return got;
}

static void write_all(const char *name, const void *data, DWORD n) {
    HANDLE h = CreateFileA(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD done = 0;
    WriteFile(h, data, n, &done, 0);
    CloseHandle(h);
}

// ------------------------------------------------------------ crypt32

static void crypt32(void) {
    DWORD enc = 0, ct = 0, fmt = 0;
    HCERTSTORE store = 0;
    HCRYPTMSG msg = 0;
    BOOL ok = CryptQueryObject(CERT_QUERY_OBJECT_FILE, L"valid.exe", CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
                               CERT_QUERY_FORMAT_FLAG_BINARY, 0, &enc, &ct, &fmt, &store, &msg, 0);
    expect("query", ok, 1);
    if (!ok)
        return;
    expect("query-encoding", enc, X509_ASN_ENCODING | PKCS_7_ASN_ENCODING);
    expect("query-content", ct, CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED);
    expect("query-format", fmt, CERT_QUERY_FORMAT_BINARY);

    DWORD n = 0, cb = sizeof n;
    expect("msg-signers", CryptMsgGetParam(msg, CMSG_SIGNER_COUNT_PARAM, 0, &n, &cb), 1);
    expect("msg-signers-n", n, 1);
    cb = sizeof n;
    expect("msg-certs", CryptMsgGetParam(msg, CMSG_CERT_COUNT_PARAM, 0, &n, &cb), 1);
    expect("msg-certs-n", n, 2);
    DWORD size = 0;
    expect("signer-size", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, 0, &size), 1);
    expect("signer-size-big", size > sizeof(CMSG_SIGNER_INFO), 1);
    cb = 8;
    BYTE small[8];
    SetLastError(0);
    expect("signer-short", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, small, &cb), 0);
    expect("signer-short-error", GetLastError(), ERROR_MORE_DATA);
    expect("signer-short-size", cb, size);
    CMSG_SIGNER_INFO *si = HeapAlloc(GetProcessHeap(), 0, size);
    cb = size;
    expect("signer", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, si, &cb), 1);
    expect("signer-version", si->dwVersion, 1);
    expect("signer-serial-len", si->SerialNumber.cbData, 4);
    expect("signer-serial-0", si->SerialNumber.pbData[0], 0x01);
    expect("signer-serial-3", si->SerialNumber.pbData[3], 0x00);
    expect("signer-hash-oid", asame(si->HashAlgorithm.pszObjId, "2.16.840.1.101.3.4.2.1"), 1);
    expect("signer-auth-attrs", si->AuthAttrs.cAttr, 2);
    expect("signer-unauth-attrs", si->UnauthAttrs.cAttr, 0);
    cb = size;
    SetLastError(0);
    expect("signer-index", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 1, si, &cb), 0);
    expect("signer-index-error", GetLastError(), CRYPT_E_INVALID_INDEX);

    CERT_INFO ci = {0};
    ci.Issuer = si->Issuer;
    ci.SerialNumber = si->SerialNumber;
    PCCERT_CONTEXT ctx = CertFindCertificateInStore(store, X509_ASN_ENCODING | PKCS_7_ASN_ENCODING, 0,
                                                    CERT_FIND_SUBJECT_CERT, &ci, 0);
    expect("find", ctx != 0, 1);
    if (ctx) {
        static const WCHAR want[] = L"C=FR, S=\x00CEle-de-France, L=Paris, O=\"minwine+tests\", "
                                    L"CN=minwine Test Publisher, E=test@example.invalid";
        DWORD len = CertNameToStrW(X509_ASN_ENCODING, &ctx->pCertInfo->Subject, CERT_X500_NAME_STR, 0, 0);
        expect("name-to-str-size", len, sizeof want / 2);
        WCHAR name[128];
        expect("name-to-str", CertNameToStrW(X509_ASN_ENCODING, &ctx->pCertInfo->Subject, CERT_X500_NAME_STR, name, 128),
               sizeof want / 2);
        expect("name-to-str-text", wsame(name, want), 1);
        expect("name-to-str-cut", CertNameToStrW(X509_ASN_ENCODING, &ctx->pCertInfo->Subject, CERT_X500_NAME_STR, name, 5), 5);
        expect("name-to-str-cut-nul", name[4], 0);
        expect("display", CertGetNameStringW(ctx, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, name, 128), 23);
        expect("display-text", wsame(name, L"minwine Test Publisher"), 1);
        char aname[64];
        expect("display-a", CertGetNameStringA(ctx, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, aname, 64), 23);
        expect("display-a-text", asame(aname, "minwine Test Publisher"), 1);
        CertGetNameStringW(ctx, CERT_NAME_SIMPLE_DISPLAY_TYPE, CERT_NAME_ISSUER_FLAG, 0, name, 128);
        expect("display-issuer", wsame(name, L"minwine Test Root"), 1);
        CertGetNameStringW(ctx, CERT_NAME_EMAIL_TYPE, 0, 0, name, 128);
        expect("email", wsame(name, L"publisher@example.invalid"), 1);
        expect("url-empty", CertGetNameStringW(ctx, CERT_NAME_URL_TYPE, 0, 0, name, 128), 1);
        BYTE kid[32];
        cb = 0;
        expect("key-id-size", CertGetCertificateContextProperty(ctx, CERT_KEY_IDENTIFIER_PROP_ID, 0, &cb), 1);
        expect("key-id-size-n", cb, 20);
        cb = sizeof kid;
        CertGetCertificateContextProperty(ctx, CERT_KEY_IDENTIFIER_PROP_ID, kid, &cb);
        expect("key-id", kid[0] == 0xC1 && kid[19] == 0xC1, 1);
        cb = sizeof kid;
        SetLastError(0);
        expect("friendly-name", CertGetCertificateContextProperty(ctx, CERT_FRIENDLY_NAME_PROP_ID, kid, &cb), 0);
        expect("friendly-name-error", GetLastError(), CRYPT_E_NOT_FOUND);
        // The previous context is freed and the search goes on after it.
        SetLastError(0);
        PCCERT_CONTEXT again = CertFindCertificateInStore(store, X509_ASN_ENCODING, 0, CERT_FIND_SUBJECT_CERT, &ci, ctx);
        expect("find-next", again == 0, 1);
        expect("find-next-error", GetLastError(), CRYPT_E_NOT_FOUND);
    }
    // Every certificate: the leaf, then the root, whose SHA-1 names the
    // registry key below.
    PCCERT_CONTEXT first = CertFindCertificateInStore(store, X509_ASN_ENCODING, 0, CERT_FIND_ANY, 0, 0);
    PCCERT_CONTEXT second = first ? CertFindCertificateInStore(store, X509_ASN_ENCODING, 0, CERT_FIND_ANY, 0, first) : 0;
    expect("any-two", second != 0, 1);
    if (second) {
        BYTE sha1[20];
        cb = sizeof sha1;
        expect("sha1", CertGetCertificateContextProperty(second, CERT_SHA1_HASH_PROP_ID, sha1, &cb), 1);
        expect("sha1-bytes", sha1[0] == 0x91 && sha1[1] == 0xE3 && sha1[19] == 0x11, 1);
        PCCERT_CONTEXT third = CertFindCertificateInStore(store, X509_ASN_ENCODING, 0, CERT_FIND_ANY, 0, second);
        expect("any-end", third == 0, 1);
    }
    // A context still held: the check flag reports it, the store closes.
    PCCERT_CONTEXT held = CertFindCertificateInStore(store, X509_ASN_ENCODING, 0, CERT_FIND_ANY, 0, 0);
    SetLastError(0);
    expect("close-check", CertCloseStore(store, CERT_CLOSE_STORE_CHECK_FLAG), 0);
    expect("close-check-error", GetLastError(), CRYPT_E_PENDING_CLOSE);
    WCHAR name[64];
    expect("held-display", CertGetNameStringW(held, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, name, 64), 23);
    expect("free", CertFreeCertificateContext(held), 1);
    expect("free-null", CertFreeCertificateContext(0), 1);
    expect("msg-close", CryptMsgClose(msg), 1);
    expect("msg-close-null", CryptMsgClose(0), 1);
    HeapFree(GetProcessHeap(), 0, si);

    SetLastError(0);
    expect("query-unsigned", CryptQueryObject(CERT_QUERY_OBJECT_FILE, L"unsigned.exe",
                                              CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY,
                                              0, 0, 0, 0, 0, 0, 0),
           0);
    expect("query-unsigned-error", GetLastError(), CRYPT_E_NO_MATCH);
    SetLastError(0);
    expect("query-missing", CryptQueryObject(CERT_QUERY_OBJECT_FILE, L"missing.exe",
                                             CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY,
                                             0, 0, 0, 0, 0, 0, 0),
           0);
    expect("query-missing-error", GetLastError(), ERROR_FILE_NOT_FOUND);
}

// ------------------------------------------------------------ wintrust

static LONG verify_ex(const WCHAR *file, const GUID *action, DWORD revocation, DWORD *last) {
    WINTRUST_FILE_INFO fi = {0};
    fi.cbStruct = sizeof fi;
    fi.pcwszFilePath = file;
    WINTRUST_DATA wd = {0};
    wd.cbStruct = sizeof wd;
    wd.dwUIChoice = WTD_UI_NONE;
    wd.fdwRevocationChecks = revocation;
    wd.dwUnionChoice = WTD_CHOICE_FILE;
    wd.dwStateAction = WTD_STATEACTION_IGNORE;
    wd.pFile = &fi;
    SetLastError(0x1234);
    LONG r = WinVerifyTrust(0, (GUID *)action, &wd);
    *last = GetLastError();
    return r;
}

static LONG verify(const WCHAR *file) {
    GUID action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    DWORD last;
    return verify_ex(file, &action, WTD_REVOKE_NONE, &last);
}

#define ROOT_KEY L"SOFTWARE\\Microsoft\\SystemCertificates\\ROOT\\Certificates\\91E3EF8A71AE0B8B172192D746B49465138ED711"

static void install_root(void) {
    static BYTE blob[4096];
    DWORD n = read_all("root.cer", blob + 12, sizeof blob - 12);
    expect("root-read", n > 100, 1);
    DWORD head[3] = {32, 1, n};
    for (int i = 0; i < 12; i++)
        blob[i] = ((BYTE *)head)[i];
    HKEY k;
    LONG r = RegCreateKeyExW(HKEY_LOCAL_MACHINE, ROOT_KEY, 0, 0, 0, KEY_WRITE, 0, &k, 0);
    expect("root-key", r, 0);
    if (r == 0) {
        expect("root-blob", RegSetValueExW(k, L"Blob", 0, REG_BINARY, blob, n + 12), 0);
        RegCloseKey(k);
    }
}

static void wintrust(void) {
    GUID action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    DWORD last;
    expect("untrusted-before", verify(L"valid.exe"), CERT_E_UNTRUSTEDROOT);
    install_root();
    expect("valid", verify_ex(L"valid.exe", &action, WTD_REVOKE_NONE, &last), 0);
    expect("valid-last", last, 0);
    expect("valid-revocation", verify_ex(L"valid.exe", &action, WTD_REVOKE_WHOLECHAIN, &last), 0);
    expect("tampered", verify(L"tampered.exe"), TRUST_E_BAD_DIGEST);
    expect("unsigned", verify_ex(L"unsigned.exe", &action, WTD_REVOKE_NONE, &last), TRUST_E_NOSIGNATURE);
    expect("unsigned-last", last, TRUST_E_NOSIGNATURE);
    expect("expired", verify(L"expired.exe"), CERT_E_EXPIRED);
    expect("stamped", verify(L"stamped.exe"), 0);
    expect("untrusted", verify(L"untrusted.exe"), CERT_E_UNTRUSTEDROOT);
    // As native run 52106714478 answered for a file that does not open and
    // for one that is empty (D1417).
    expect("missing", verify_ex(L"missing.exe", &action, WTD_REVOKE_NONE, &last), 0x80092003); // CRYPT_E_FILE_ERROR
    expect("missing-last", last, 0x80092003);
    expect("not-pe", verify_ex(L"root.cer", &action, WTD_REVOKE_NONE, &last), TRUST_E_SUBJECT_FORM_UNKNOWN);
    expect("not-pe-last", last, TRUST_E_SUBJECT_FORM_UNKNOWN);
    GUID other = {0x12345678, 0, 0, {0}};
    expect("provider", verify_ex(L"valid.exe", &other, WTD_REVOKE_NONE, &last), TRUST_E_PROVIDER_UNKNOWN);

    // Verify, then close the state (Notepad++'s pattern).
    WINTRUST_FILE_INFO fi = {0};
    fi.cbStruct = sizeof fi;
    fi.pcwszFilePath = L"valid.exe";
    WINTRUST_DATA wd = {0};
    wd.cbStruct = sizeof wd;
    wd.dwUIChoice = WTD_UI_NONE;
    wd.dwUnionChoice = WTD_CHOICE_FILE;
    wd.dwStateAction = WTD_STATEACTION_VERIFY;
    wd.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;
    wd.pFile = &fi;
    expect("state-verify", WinVerifyTrust(0, &action, &wd), 0);
    expect("state-handle", wd.hWVTStateData != 0, 1);
    wd.dwStateAction = WTD_STATEACTION_CLOSE;
    expect("state-close", WinVerifyTrust(0, &action, &wd), 0);
    expect("state-closed", wd.hWVTStateData == 0, 1);

    expect("root-delete", RegDeleteKeyW(HKEY_LOCAL_MACHINE, ROOT_KEY), 0);
    expect("untrusted-after", verify(L"valid.exe"), CERT_E_UNTRUSTEDROOT);
}

// ------------------------------------------------------------ D740

/// A VS_VERSIONINFO node: header, key, value, children (each 4-aligned).
static DWORD node(BYTE *at, const WCHAR *key, int text, const void *value, WORD value_len, DWORD value_bytes,
                  const BYTE *kids, DWORD kids_len) {
    DWORD n = 6;
    for (const WCHAR *k = key;; k++) {
        at[n++] = (BYTE)*k;
        at[n++] = (BYTE)(*k >> 8);
        if (!*k)
            break;
    }
    while (n % 4)
        at[n++] = 0;
    for (DWORD i = 0; i < value_bytes; i++)
        at[n++] = ((const BYTE *)value)[i];
    while (n % 4)
        at[n++] = 0;
    for (DWORD i = 0; i < kids_len; i++)
        at[n++] = kids[i];
    at[0] = (BYTE)n;
    at[1] = (BYTE)(n >> 8);
    at[2] = (BYTE)value_len;
    at[3] = (BYTE)(value_len >> 8);
    at[4] = (BYTE)text;
    at[5] = 0;
    return n;
}

static void version(void) {
    static BYTE s1[128], table[256], sfi[384], root[640];
    BYTE fixed[52] = {0xBD, 0x04, 0xEF, 0xFE};
    DWORD a = node(s1, L"FileVersion", 1, L"8.9.9", 6, 12, 0, 0);
    DWORD b = node(table, L"040904b0", 0, 0, 0, 0, s1, a);
    DWORD c = node(sfi, L"StringFileInfo", 1, 0, 0, 0, table, b);
    node(root, L"VS_VERSION_INFO", 0, fixed, 52, 52, sfi, c);
    void *p = 0;
    UINT len = 0;
    expect("verquery-root", VerQueryValueW(root, L"\\", &p, &len), 1);
    expect("verquery-root-len", len, 52);
    expect("verquery-root-sig", p && ((BYTE *)p)[0] == 0xBD, 1);
    expect("verquery-string", VerQueryValueW(root, L"\\StringFileInfo\\040904B0\\fileversion", &p, &len), 1);
    expect("verquery-string-len", len, 6);
    expect("verquery-string-text", p && wsame(p, L"8.9.9"), 1);
    expect("verquery-missing", VerQueryValueW(root, L"\\StringFileInfo\\040904b0\\Nope", &p, &len), 0);
}

static void profile(void) {
    static const char ini[] = "[Main]\r\nsize = 0x10\r\nname=x\r\n[Other]\r\nk=-3\r\n";
    write_all("t46.ini", ini, sizeof ini - 1);
    WCHAR buf[32];
    expect("sections", GetPrivateProfileSectionNamesW(buf, 32, L".\\t46.ini"), 11);
    expect("sections-list", wsame(buf, L"Main") && wsame(buf + 5, L"Other") && buf[11] == 0, 1);
    expect("sections-cut", GetPrivateProfileSectionNamesW(buf, 6, L".\\t46.ini"), 4);
    expect("sections-cut-end", buf[4] == 0 && buf[5] == 0, 1);
    expect("sections-none", GetPrivateProfileSectionNamesW(buf, 32, L".\\missing.ini"), 0);
    expect("int-hex", GetPrivateProfileIntW(L"main", L"SIZE", 7, L".\\t46.ini"), 16);
    expect("int-negative", (int)GetPrivateProfileIntW(L"Other", L"k", 7, L".\\t46.ini"), -3);
    expect("int-default", GetPrivateProfileIntW(L"Main", L"none", 7, L".\\t46.ini"), 7);
    expect("int-text", GetPrivateProfileIntW(L"Main", L"name", 7, L".\\t46.ini"), 0);
    DeleteFileA("t46.ini");
}

static void restart(void) {
    WCHAR buf[64];
    DWORD size = 64, flags = 0;
    expect("restart-none", GetApplicationRestartSettings(GetCurrentProcess(), buf, &size, &flags),
           HRESULT_FROM_WIN32(ERROR_NOT_FOUND));
    expect("restart-register", RegisterApplicationRestart(L"/restart", RESTART_NO_PATCH), S_OK);
    size = 64;
    expect("restart-get", GetApplicationRestartSettings(GetCurrentProcess(), buf, &size, &flags), S_OK);
    expect("restart-get-text", wsame(buf, L"/restart"), 1);
    expect("restart-get-size", size, 9);
    expect("restart-get-flags", flags, RESTART_NO_PATCH);
    size = 2;
    expect("restart-short", GetApplicationRestartSettings(GetCurrentProcess(), buf, &size, &flags),
           HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER));
    expect("restart-short-size", size, 9);
    // Windows takes flags without a name (native run 52289337856).
    expect("restart-odd-flags", RegisterApplicationRestart(L"/x", 0x100), S_OK);
    expect("restart-unregister", UnregisterApplicationRestart(), S_OK);
    size = 64;
    expect("restart-gone", GetApplicationRestartSettings(GetCurrentProcess(), buf, &size, &flags),
           HRESULT_FROM_WIN32(ERROR_NOT_FOUND));
}

static void shlwapi(void) {
    expect("match-ext", PathMatchSpecW(L"readme.TXT", L"*.txt"), 1);
    expect("match-list", PathMatchSpecW(L"a.doc", L"*.txt; *.doc"), 1);
    expect("match-no", PathMatchSpecW(L"a.doc", L"*.txt"), 0);
    expect("match-star-dot-star", PathMatchSpecW(L"makefile", L"*.*"), 1);
    expect("match-question", PathMatchSpecW(L"ab", L"a?"), 1);

    WCHAR out[MAX_PATH];
    DWORD n = MAX_PATH;
    expect("assoc-none", AssocQueryStringW(0, ASSOCSTR_COMMAND, L".t46none", 0, out, &n),
           HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION));
    HKEY k;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\.t46test", 0, 0, 0, KEY_WRITE, 0, &k, 0);
    RegSetValueExW(k, 0, 0, REG_SZ, (const BYTE *)L"t46test.file", 26);
    RegCloseKey(k);
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\t46test.file\\shell\\open\\command", 0, 0, 0, KEY_WRITE, 0,
                    &k, 0);
    static const WCHAR cmd[] = L"\"C:\\t46\\viewer.exe\" \"%1\"";
    RegSetValueExW(k, 0, 0, REG_SZ, (const BYTE *)cmd, sizeof cmd);
    RegCloseKey(k);
    n = MAX_PATH;
    expect("assoc", AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_COMMAND, L".t46test", 0, out, &n), S_OK);
    expect("assoc-text", wsame(out, cmd), 1);
    expect("assoc-count", n, sizeof cmd / 2);
    n = 0;
    expect("assoc-size", AssocQueryStringW(0, ASSOCSTR_COMMAND, L".t46test", 0, 0, &n), S_FALSE);
    expect("assoc-size-n", n, sizeof cmd / 2);
    n = 4;
    expect("assoc-short", AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_COMMAND, L".t46test", 0, out, &n), E_POINTER);
    expect("assoc-short-n", n, sizeof cmd / 2);
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\Classes\\t46test.file\\shell\\open\\command");
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\Classes\\t46test.file\\shell\\open");
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\Classes\\t46test.file\\shell");
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\Classes\\t46test.file");
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\Classes\\.t46test");
}

static void string_types(void) {
    WORD w[4], ex[4], a[4];
    expect("ctype-w", GetStringTypeW(CT_CTYPE1, L"a1 ", 3, w), 1);
    expect("ctype-ex-w", GetStringTypeExW(LOCALE_USER_DEFAULT, CT_CTYPE1, L"a1 ", 3, ex), 1);
    expect("ctype-ex-a", GetStringTypeExA(LOCALE_USER_DEFAULT, CT_CTYPE1, "a1 ", 3, a), 1);
    expect("ctype-same", w[0] == ex[0] && w[1] == ex[1] && w[2] == ex[2], 1);
    expect("ctype-same-a", w[0] == a[0] && w[1] == a[1] && w[2] == a[2], 1);
    expect("ctype-alpha", (w[0] & (C1_ALPHA | C1_LOWER)) == (C1_ALPHA | C1_LOWER), 1);
    expect("ctype-digit", (w[1] & C1_DIGIT) != 0, 1);
    SetLastError(0);
    expect("ctype-a-same-buffer", GetStringTypeExA(LOCALE_USER_DEFAULT, CT_CTYPE1, (LPCSTR)a, 2, a), 0);
    expect("ctype-a-same-buffer-error", GetLastError(), ERROR_INVALID_PARAMETER);
}

void entry(void) {
    crypt32();
    wintrust();
    version();
    profile();
    restart();
    shlwapi();
    string_types();
    out(failures ? "t46 trust: failures\n" : "t46 trust: ok\n");
    ExitProcess(failures);
}
