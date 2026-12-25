// level: kernel32-only
// link: crypt32 wintrust advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, D1015: NVIDIA Streamline's check of its plug-ins' signatures, as God
// of War Ragnarok runs it, on an image of the same shape made by
// `cargo test -p certs fixtures` (nested.bin: a primary signature under the
// test root holding one szOID_NESTED_SIGNATURE attribute, whose value is a
// signature by a self-signed RSA-2048 certificate; nested-key.bin: that
// certificate's key as CNG_RSA_PUBLIC_KEY_BLOB).
//
// - wintrust: WinVerifyTrust with WINTRUST_SIGNATURE_SETTINGS
//   (WSS_GET_SECONDARY_SIG_COUNT, WSS_VERIFY_SPECIFIC, the
//   szOID_CERT_STRONG_SIGN_OS_1 policy): the secondary count, each index's
//   verdict, dwVerifiedSigIndex, the state of a secondary signature.
// - crypt32: the functions Streamline resolves with GetProcAddress, then
//   its walk: CryptQueryObject, the signer's unauthenticated attribute,
//   CryptMsgOpenToDecode and CryptMsgUpdate on its value, CryptMsgGetParam,
//   CertOpenStore(CERT_STORE_PROV_PKCS7), CertFindCertificateInStore,
//   CryptDecodeObjectEx(CNG_RSA_PUBLIC_KEY_BLOB, CRYPT_DECODE_ALLOC_FLAG).
// - issuer: CertGetIssuerCertificateFromStore (D1268), which NVIDIA's loaders
//   resolve too.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Learn's rules; the
// ones D1015 calls inferred (the count's scope, an index past the last
// signature, the statuses of bad arguments and of a message used before its
// final update) are minwine's reading, and no native run has been made, so
// there are no goldens. The status of a signature the strong policy refuses
// is not checked here (D1015). Writing HKLM needs an administrator on
// Windows.

#include "k32.h"
#include <wincrypt.h>
#include <wintrust.h>
#include <softpub.h>

#define NESTED_OID "1.3.6.1.4.1.311.2.4.1"
#define ENC (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING)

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

// ------------------------------------------------------------ wintrust

// WinVerifyTrust on nested.exe as Streamline calls it, with `settings`
// (none when NULL) and `action` for the state.
static LONG verify(WINTRUST_SIGNATURE_SETTINGS *settings, DWORD action, HANDLE *state) {
    GUID guid = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    WINTRUST_FILE_INFO fi = {0};
    fi.cbStruct = sizeof fi;
    fi.pcwszFilePath = L"nested.exe";
    WINTRUST_DATA wd = {0};
    wd.cbStruct = sizeof wd;
    wd.dwUIChoice = WTD_UI_NONE;
    wd.fdwRevocationChecks = WTD_REVOKE_NONE;
    wd.dwUnionChoice = WTD_CHOICE_FILE;
    wd.dwStateAction = action;
    wd.pFile = &fi;
    wd.pSignatureSettings = settings;
    LONG r = WinVerifyTrust(0, &guid, &wd);
    if (action == WTD_STATEACTION_VERIFY) {
        if (state)
            *state = wd.hWVTStateData;
        wd.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(0, &guid, &wd);
    }
    return r;
}

static void wintrust(void) {
    CERT_STRONG_SIGN_PARA policy = {sizeof policy, CERT_STRONG_SIGN_OID_INFO_CHOICE, {0}};
    policy.pszOID = szOID_CERT_STRONG_SIGN_OS_CURRENT;
    WINTRUST_SIGNATURE_SETTINGS s = {0};
    s.cbStruct = sizeof s;
    s.dwFlags = WSS_GET_SECONDARY_SIG_COUNT | WSS_VERIFY_SPECIFIC;
    s.dwIndex = 0;
    s.pCryptoPolicy = &policy;
    s.cSecondarySigs = 77;
    s.dwVerifiedSigIndex = 77;
    // Streamline's call: the primary signature, under the strong policy.
    expect("primary", verify(&s, WTD_STATEACTION_VERIFY, 0), 0);
    expect("primary-count", s.cSecondarySigs, 1);
    expect("primary-index", s.dwVerifiedSigIndex, 0);
    // Without WSS_VERIFY_SPECIFIC, dwIndex is not read: the primary one.
    s.dwFlags = WSS_GET_SECONDARY_SIG_COUNT;
    s.dwIndex = 1;
    s.cSecondarySigs = 77;
    expect("unspecific", verify(&s, WTD_STATEACTION_IGNORE, 0), 0);
    expect("unspecific-count", s.cSecondarySigs, 1);
    expect("unspecific-index", s.dwVerifiedSigIndex, 0);
    // The secondary one: its signer is a self-signed root no store holds.
    s.dwFlags = WSS_VERIFY_SPECIFIC;
    s.dwIndex = 1;
    s.cSecondarySigs = 77;
    s.pCryptoPolicy = 0;
    expect("secondary", verify(&s, WTD_STATEACTION_IGNORE, 0), CERT_E_UNTRUSTEDROOT);
    expect("secondary-count-untouched", s.cSecondarySigs, 77);
    expect("secondary-index", s.dwVerifiedSigIndex, 1);
    // Its state holds the secondary signature's signer and chain.
    HANDLE state = 0;
    expect("secondary-state", verify(&s, WTD_STATEACTION_VERIFY, &state), CERT_E_UNTRUSTEDROOT);
    expect("secondary-state-handle", state != 0, 1);
    // Past the last signature (inferred).
    s.dwIndex = 2;
    expect("past", verify(&s, WTD_STATEACTION_IGNORE, 0), TRUST_E_NOSIGNATURE);
    // A structure too short, an OID no policy has, a choice of neither kind
    // (inferred: E_INVALIDARG).
    s.dwIndex = 0;
    s.cbStruct = 8;
    expect("settings-short", verify(&s, WTD_STATEACTION_IGNORE, 0), E_INVALIDARG);
    s.cbStruct = sizeof s;
    s.pCryptoPolicy = &policy;
    policy.pszOID = "1.2.3";
    expect("policy-oid", verify(&s, WTD_STATEACTION_IGNORE, 0), E_INVALIDARG);
    policy.pszOID = szOID_CERT_STRONG_SIGN_OS_CURRENT;
    policy.dwInfoChoice = 7;
    expect("policy-choice", verify(&s, WTD_STATEACTION_IGNORE, 0), E_INVALIDARG);
    // The strong-key policy takes these signatures too.
    policy.dwInfoChoice = CERT_STRONG_SIGN_OID_INFO_CHOICE;
    policy.pszOID = szOID_CERT_STRONG_KEY_OS_1;
    expect("strong-key", verify(&s, WTD_STATEACTION_IGNORE, 0), 0);
    // No settings: as before D1015.
    expect("no-settings", verify(0, WTD_STATEACTION_IGNORE, 0), 0);
}

// ------------------------------------------------------------ crypt32

static void resolved(void) {
    static const char *const names[] = {
        "CryptMsgClose",     "CertOpenStore",       "CertCloseStore",   "CertFreeCertificateContext",
        "CertFindCertificateInStore", "CertGetIssuerCertificateFromStore", "CryptMsgGetParam", "CryptMsgUpdate",
        "CryptMsgOpenToDecode", "CryptQueryObject", "CryptDecodeObjectEx",
    };
    HMODULE m = LoadLibraryExW(L"crypt32.dll", 0, LOAD_LIBRARY_SEARCH_SYSTEM32);
    expect("crypt32", m != 0, 1);
    for (unsigned i = 0; i < sizeof names / sizeof *names; i++) {
        if (!m || !GetProcAddress(m, names[i])) {
            failures++;
            out("FAIL resolve ");
            out(names[i]);
            out("\n");
        }
    }
}

// The primary signer's CMSG_SIGNER_INFO (heap) from nested.exe.
static CMSG_SIGNER_INFO *primary_signer(void) {
    HCERTSTORE store = 0;
    HCRYPTMSG msg = 0;
    DWORD enc = 0, ct = 0, fmt = 0;
    BOOL ok = CryptQueryObject(CERT_QUERY_OBJECT_FILE, L"nested.exe", CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
                               CERT_QUERY_FORMAT_FLAG_BINARY, 0, &enc, &ct, &fmt, &store, &msg, 0);
    expect("query", ok, 1);
    if (!ok)
        return 0;
    DWORD size = 0;
    expect("signer-size", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, 0, &size), 1);
    CMSG_SIGNER_INFO *si = HeapAlloc(GetProcessHeap(), 0, size);
    expect("signer", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, si, &size), 1);
    CryptMsgClose(msg);
    CertCloseStore(store, 0);
    return si;
}

static void crypt32(void) {
    resolved();
    static BYTE want[1024];
    DWORD want_len = read_all("nested-key.bin", want, sizeof want);
    expect("key-read", want_len, 283);
    CMSG_SIGNER_INFO *si = primary_signer();
    if (!si)
        return;
    expect("unauth-attrs", si->UnauthAttrs.cAttr, 1);
    CRYPT_ATTRIBUTE *nested = 0;
    for (DWORD i = 0; i < si->UnauthAttrs.cAttr; i++)
        if (asame(si->UnauthAttrs.rgAttr[i].pszObjId, NESTED_OID))
            nested = &si->UnauthAttrs.rgAttr[i];
    expect("nested-attr", nested != 0, 1);
    if (!nested)
        return;
    expect("nested-values", nested->cValue, 1);
    CRYPT_DATA_BLOB *value = &nested->rgValue[0];

    // The nested message, decoded from its value.
    HCRYPTMSG msg = CryptMsgOpenToDecode(ENC, 0, 0, 0, 0, 0);
    expect("open", msg != 0, 1);
    DWORD size = 0;
    SetLastError(0);
    expect("param-early", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, 0, &size), 0);
    expect("param-early-error", GetLastError(), CRYPT_E_STREAM_MSG_NOT_READY);
    // In two parts: the last one decodes.
    expect("update-1", CryptMsgUpdate(msg, value->pbData, 100, FALSE), 1);
    expect("update-2", CryptMsgUpdate(msg, value->pbData + 100, value->cbData - 100, TRUE), 1);
    SetLastError(0);
    expect("update-after", CryptMsgUpdate(msg, value->pbData, 1, TRUE), 0);
    expect("update-after-error", GetLastError(), CRYPT_E_MSG_ERROR);
    size = 0;
    expect("nested-signer-size", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, 0, &size), 1);
    CMSG_SIGNER_INFO *inner = HeapAlloc(GetProcessHeap(), 0, size);
    expect("nested-signer", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, inner, &size), 1);
    expect("nested-unauth", inner->UnauthAttrs.cAttr, 0);

    // Its certificates, as a store.
    HCERTSTORE store = CertOpenStore(CERT_STORE_PROV_PKCS7, ENC, 0, 0, value);
    expect("store", store != 0, 1);
    CERT_INFO ci = {0};
    ci.Issuer = inner->Issuer;
    ci.SerialNumber = inner->SerialNumber;
    PCCERT_CONTEXT ctx = store ? CertFindCertificateInStore(store, ENC, 0, CERT_FIND_SUBJECT_CERT, &ci, 0) : 0;
    expect("find", ctx != 0, 1);
    if (ctx) {
        CRYPT_BIT_BLOB *key = &ctx->pCertInfo->SubjectPublicKeyInfo.PublicKey;
        void *blob = 0;
        DWORD len = 0;
        expect("decode", CryptDecodeObjectEx(ENC, CNG_RSA_PUBLIC_KEY_BLOB, key->pbData, key->cbData,
                                             CRYPT_DECODE_ALLOC_FLAG, 0, &blob, &len),
               1);
        expect("decode-len", len, want_len);
        int same = blob && len == want_len;
        for (DWORD i = 0; same && i < len; i++)
            same = ((BYTE *)blob)[i] == want[i];
        expect("decode-key", same, 1);
        expect("decode-free", LocalFree(blob) == 0, 1);
        // The size protocol without the allocation flag.
        len = 0;
        expect("decode-size", CryptDecodeObjectEx(ENC, CNG_RSA_PUBLIC_KEY_BLOB, key->pbData, key->cbData, 0, 0, 0, &len),
               1);
        expect("decode-size-n", len, want_len);
        static BYTE buf[1024];
        len = sizeof buf;
        expect("decode-buffer", CryptDecodeObjectEx(ENC, CNG_RSA_PUBLIC_KEY_BLOB, key->pbData, key->cbData, 0, 0, buf, &len),
               1);
        expect("decode-buffer-same", len == want_len && buf[0] == 'R' && buf[3] == '1', 1);
        // Self-signed certificate: CertGetIssuerCertificateFromStore reports CRYPT_E_SELF_SIGNED.
        DWORD iflags = CERT_STORE_SIGNATURE_FLAG;
        SetLastError(0);
        expect("issuer-self", CertGetIssuerCertificateFromStore(store, ctx, 0, &iflags) == 0, 1);
        expect("issuer-self-error", GetLastError(), CRYPT_E_SELF_SIGNED);
        expect("issuer-self-flags", iflags, 0);
        CertFreeCertificateContext(ctx);
    }
    if (store)
        CertCloseStore(store, 0);
    expect("msg-close", CryptMsgClose(msg), 1);

    // CertGetIssuerCertificateFromStore on the primary leaf against root.cer.
    {
        HCERTSTORE pstore = 0;
        HCRYPTMSG pmsg = 0;
        DWORD enc = 0, ct = 0, fmt = 0;
        BOOL pok = CryptQueryObject(CERT_QUERY_OBJECT_FILE, L"nested.exe", CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
                                    CERT_QUERY_FORMAT_FLAG_BINARY, 0, &enc, &ct, &fmt, &pstore, &pmsg, 0);
        expect("issuer-query", pok, 1);
        CERT_INFO pci = {0};
        pci.Issuer = si->Issuer;
        pci.SerialNumber = si->SerialNumber;
        PCCERT_CONTEXT leaf = pstore ? CertFindCertificateInStore(pstore, ENC, 0, CERT_FIND_SUBJECT_CERT, &pci, 0) : 0;
        expect("issuer-leaf", leaf != 0, 1);
        HCERTSTORE mem = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, 0);
        expect("issuer-mem", mem != 0, 1);
        static BYTE root_der[4096];
        DWORD root_n = read_all("root.cer", root_der, sizeof root_der);
        PCCERT_CONTEXT root_ctx = CertCreateContext(CERT_STORE_CERTIFICATE_CONTEXT, X509_ASN_ENCODING, root_der, root_n, 0, 0);
        expect("issuer-root-ctx", root_ctx != 0, 1);
        if (leaf && mem && root_ctx) {
            // Empty store: CRYPT_E_NOT_FOUND with CERT_STORE_NO_ISSUER_FLAG.
            DWORD fl = CERT_STORE_SIGNATURE_FLAG | CERT_STORE_REVOCATION_FLAG;
            SetLastError(0);
            expect("issuer-empty", CertGetIssuerCertificateFromStore(mem, leaf, 0, &fl) == 0, 1);
            expect("issuer-empty-error", GetLastError(), CRYPT_E_NOT_FOUND);
            expect("issuer-empty-no-issuer", (fl & CERT_STORE_NO_ISSUER_FLAG) != 0, 1);

            expect("issuer-add-root", CertAddCertificateContextToStore(mem, root_ctx, CERT_STORE_ADD_ALWAYS, 0), 1);
            fl = CERT_STORE_SIGNATURE_FLAG;
            PCCERT_CONTEXT iss = CertGetIssuerCertificateFromStore(mem, leaf, 0, &fl);
            expect("issuer-found", iss != 0, 1);
            expect("issuer-sig-cleared", fl, 0);
            // Next call frees `iss` and reports CRYPT_E_NOT_FOUND.
            fl = CERT_STORE_SIGNATURE_FLAG;
            SetLastError(0);
            expect("issuer-next", CertGetIssuerCertificateFromStore(mem, leaf, iss, &fl) == 0, 1);
            expect("issuer-next-error", GetLastError(), CRYPT_E_NOT_FOUND);
            expect("issuer-next-no-issuer", (fl & CERT_STORE_NO_ISSUER_FLAG) != 0, 1);

            // Offline revocation keeps CERT_STORE_REVOCATION_FLAG and sets CERT_STORE_NO_CRL_FLAG.
            fl = CERT_STORE_REVOCATION_FLAG;
            iss = CertGetIssuerCertificateFromStore(mem, leaf, 0, &fl);
            expect("issuer-rev", iss != 0, 1);
            expect("issuer-rev-flags", fl, CERT_STORE_REVOCATION_FLAG | CERT_STORE_NO_CRL_FLAG);

            // Bad arguments (frees `iss` on error).
            fl = 0x100;
            SetLastError(0);
            expect("issuer-bad-flag", CertGetIssuerCertificateFromStore(mem, leaf, iss, &fl) == 0, 1);
            expect("issuer-bad-flag-error", GetLastError(), E_INVALIDARG);
            // A previous context of another store.
            fl = 0;
            SetLastError(0);
            expect("issuer-foreign-prev", CertGetIssuerCertificateFromStore(mem, leaf, CertDuplicateCertificateContext(leaf), &fl) == 0, 1);
            expect("issuer-foreign-prev-error", GetLastError(), E_INVALIDARG);
            // The time check agrees with CertVerifyTimeValidity.
            fl = CERT_STORE_TIME_VALIDITY_FLAG;
            iss = CertGetIssuerCertificateFromStore(mem, leaf, 0, &fl);
            expect("issuer-time", iss != 0, 1);
            expect("issuer-time-flags", fl, CertVerifyTimeValidity(0, leaf->pCertInfo) == 0 ? 0 : CERT_STORE_TIME_VALIDITY_FLAG);
            if (iss)
                CertFreeCertificateContext(iss);
            SetLastError(0);
            expect("issuer-null-flags", CertGetIssuerCertificateFromStore(mem, leaf, 0, 0) == 0, 1);
            expect("issuer-null-flags-error", GetLastError(), E_INVALIDARG);
        }
        // A root whose own signature does not verify is not its own issuer
        // (D1268): the walk up the chain ends, with the signature flag set.
        if (root_n) {
            root_der[root_n - 1] ^= 1;
            HCERTSTORE bad = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, 0);
            PCCERT_CONTEXT bad_ctx = CertCreateContext(CERT_STORE_CERTIFICATE_CONTEXT, X509_ASN_ENCODING, root_der, root_n, 0, 0);
            expect("issuer-bad-root-add", CertAddCertificateContextToStore(bad, bad_ctx, CERT_STORE_ADD_ALWAYS, 0), 1);
            DWORD fl = CERT_STORE_SIGNATURE_FLAG;
            SetLastError(0);
            expect("issuer-bad-root", CertGetIssuerCertificateFromStore(bad, bad_ctx, 0, &fl) == 0, 1);
            expect("issuer-bad-root-error", GetLastError(), CRYPT_E_SELF_SIGNED);
            expect("issuer-bad-root-flags", fl, CERT_STORE_SIGNATURE_FLAG);
            if (bad_ctx)
                CertFreeCertificateContext(bad_ctx);
            expect("issuer-bad-root-close", CertCloseStore(bad, CERT_CLOSE_STORE_CHECK_FLAG), 1);
        }
        if (root_ctx)
            CertFreeCertificateContext(root_ctx);
        if (mem)
            expect("issuer-mem-close", CertCloseStore(mem, CERT_CLOSE_STORE_CHECK_FLAG), 1);
        if (leaf)
            CertFreeCertificateContext(leaf);
        if (pmsg)
            CryptMsgClose(pmsg);
        if (pstore)
            CertCloseStore(pstore, 0);
    }

    // Bad arguments (inferred: E_INVALIDARG).
    SetLastError(0);
    expect("open-x509-only", CryptMsgOpenToDecode(X509_ASN_ENCODING, 0, 0, 0, 0, 0) == 0, 1);
    expect("open-x509-only-error", GetLastError(), E_INVALIDARG);
    SetLastError(0);
    expect("store-x509-only", CertOpenStore(CERT_STORE_PROV_PKCS7, X509_ASN_ENCODING, 0, 0, value) == 0, 1);
    expect("store-x509-only-error", GetLastError(), E_INVALIDARG);
    // Not a message.
    CRYPT_DATA_BLOB junk = {4, (BYTE *)"junk"};
    SetLastError(0);
    expect("store-junk", CertOpenStore(CERT_STORE_PROV_PKCS7, ENC, 0, 0, &junk) == 0, 1);
    expect("store-junk-error", GetLastError() != 0, 1);
    msg = CryptMsgOpenToDecode(ENC, 0, 0, 0, 0, 0);
    SetLastError(0);
    expect("update-junk", CryptMsgUpdate(msg, junk.pbData, junk.cbData, TRUE), 0);
    expect("update-junk-error", GetLastError() != 0, 1);
    CryptMsgClose(msg);
    HeapFree(GetProcessHeap(), 0, inner);
    HeapFree(GetProcessHeap(), 0, si);
}

void entry(void) {
    install_root();
    wintrust();
    crypt32();
    expect("root-delete", RegDeleteKeyW(HKEY_LOCAL_MACHINE, ROOT_KEY), 0);
    out(failures ? "m11 nested signature: failures\n" : "m11 nested signature: ok\n");
    ExitProcess(failures);
}
