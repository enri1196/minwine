// level: kernel32-only
// link: crypt32 wintrust
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 Hogwarts Legacy (observation only, no golden): the signer checks a
// launcher makes on steam_api64.dll after WinVerifyTrust succeeds. Run from
// a directory laid out as Phoenix\Binaries\Win64 with a copy of
// steam_api64.dll at ..\..\..\Engine\Binaries\ThirdParty\Steamworks\
// Steamv165\Win64\. Prints the signer and issuer names and each call's
// result; no addresses or host paths.

#include "k32.h"
#include <wincrypt.h>
#include <wintrust.h>
#include <softpub.h>

static void name_line(const char *label, PCCERT_CONTEXT c, DWORD type, DWORD flags) {
    char b[256];
    DWORD n = CertGetNameStringA(c, type, flags, 0, b, sizeof b);
    out(label);
    out(" n=");
    dec(n);
    out(" ");
    out(n ? b : "");
    out("\n");
}

static int run(void) {
    WCHAR path[600];
    DWORD n = GetModuleFileNameW(0, path, 300);
    while (n && path[n - 1] != L'\\') n--;
    const WCHAR *rel = L"..\\..\\..\\Engine\\Binaries\\ThirdParty\\Steamworks\\Steamv165\\Win64\\steam_api64.dll";
    for (unsigned i = 0; rel[i]; i++) path[n++] = rel[i];
    path[n] = 0;

    GUID act = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    WINTRUST_FILE_INFO fi = {sizeof fi, path, 0, 0};
    WINTRUST_DATA wd = {0};
    wd.cbStruct = sizeof wd;
    wd.dwUIChoice = WTD_UI_NONE;
    wd.fdwRevocationChecks = WTD_REVOKE_NONE;
    wd.dwUnionChoice = WTD_CHOICE_FILE;
    wd.pFile = &fi;
    wd.dwStateAction = WTD_STATEACTION_VERIFY;
    LONG r = WinVerifyTrust(0, &act, &wd);
    show("wvt", (unsigned long)r);
    CRYPT_PROVIDER_DATA *pd = WTHelperProvDataFromStateData(wd.hWVTStateData);
    result("provdata", pd != 0);
    if (pd) {
        show("pd.csSigners", pd->csSigners);
        CRYPT_PROVIDER_SGNR *s = WTHelperGetProvSignerFromChain(pd, 0, FALSE, 0);
        result("sgnr", s != 0);
        if (s) {
            show("sgnr.csCertChain", s->csCertChain);
            show("sgnr.dwError", s->dwError);
            result("sgnr.psSigner", s->psSigner != 0);
            result("sgnr.pChainContext", s->pChainContext != 0);
            show("sgnr.csCounterSigners", s->csCounterSigners);
            CRYPT_PROVIDER_CERT *pc = WTHelperGetProvCertFromChain(s, 0);
            result("cert0", pc && pc->pCert);
            if (pc && pc->pCert) {
                name_line("wt.simple", pc->pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0);
                name_line("wt.attr-cn", pc->pCert, CERT_NAME_ATTR_TYPE, 0);
                name_line("wt.issuer", pc->pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, CERT_NAME_ISSUER_FLAG);
            }
        }
    }
    wd.dwStateAction = WTD_STATEACTION_CLOSE;
    show("wvt.close", (unsigned long)WinVerifyTrust(0, &act, &wd));

    HCERTSTORE store = 0;
    HCRYPTMSG msg = 0;
    DWORD enc = 0, ct = 0, fmt = 0;
    BOOL ok = CryptQueryObject(CERT_QUERY_OBJECT_FILE, path, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
                               CERT_QUERY_FORMAT_FLAG_BINARY, 0, &enc, &ct, &fmt, &store, &msg, 0);
    result("cqo", ok);
    if (!ok) {
        show("cqo.err", GetLastError());
        return 0;
    }
    show("cqo.enc", enc);
    show("cqo.ct", ct);
    DWORD cb = 0;
    result("signer-info.size", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, 0, &cb));
    static BYTE buf[16384];
    ok = cb <= sizeof buf && CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, buf, &cb);
    result("signer-info", ok);
    if (!ok) return 0;
    CMSG_SIGNER_INFO *si = (CMSG_SIGNER_INFO *)buf;
    show("si.authattrs", si->AuthAttrs.cAttr);
    show("si.unauthattrs", si->UnauthAttrs.cAttr);
    for (DWORD i = 0; i < si->UnauthAttrs.cAttr; i++) str("si.unauth.oid", si->UnauthAttrs.rgAttr[i].pszObjId);
    for (DWORD i = 0; i < si->AuthAttrs.cAttr; i++) str("si.auth.oid", si->AuthAttrs.rgAttr[i].pszObjId);
    CERT_INFO ci = {0};
    ci.Issuer = si->Issuer;
    ci.SerialNumber = si->SerialNumber;
    PCCERT_CONTEXT c = CertFindCertificateInStore(store, enc, 0, CERT_FIND_SUBJECT_CERT, &ci, 0);
    result("find", c != 0);
    if (c) {
        name_line("c32.simple", c, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0);
        name_line("c32.issuer", c, CERT_NAME_SIMPLE_DISPLAY_TYPE, CERT_NAME_ISSUER_FLAG);
        WCHAR w[256];
        DWORD m = CertGetNameStringW(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, w, 256);
        show("c32.simple.w.n", m);
        CertFreeCertificateContext(c);
    }
    int count = 0;
    for (PCCERT_CONTEXT e = 0; (e = CertEnumCertificatesInStore(store, e));) count++;
    show("store.count", count);
    CryptMsgClose(msg);
    CertCloseStore(store, 0);
    return 0;
}

void entry(void) { ExitProcess(run()); }
