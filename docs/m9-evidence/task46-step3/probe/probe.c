#include <windows.h>
#include <wintrust.h>
#include <softpub.h>
#include <wincrypt.h>
#include <stdio.h>
int wmain(int argc, wchar_t **argv) {
    for (int i = 1; i < argc; i++) {
        WINTRUST_FILE_INFO fi = {sizeof fi};
        fi.pcwszFilePath = argv[i];
        WINTRUST_DATA wd = {sizeof wd};
        wd.dwUIChoice = WTD_UI_NONE; wd.dwUnionChoice = WTD_CHOICE_FILE; wd.pFile = &fi;
        GUID a = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        LONG r = WinVerifyTrust(0, &a, &wd);
        char name[256] = "";
        HCERTSTORE st; HCRYPTMSG msg;
        if (CryptQueryObject(CERT_QUERY_OBJECT_FILE, argv[i], CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY, 0, 0, 0, 0, &st, &msg, 0)) {
            DWORD n = 0; CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, 0, &n);
            CMSG_SIGNER_INFO *si = malloc(n); CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, si, &n);
            CERT_INFO ci = {0}; ci.Issuer = si->Issuer; ci.SerialNumber = si->SerialNumber;
            PCCERT_CONTEXT c = CertFindCertificateInStore(st, X509_ASN_ENCODING|PKCS_7_ASN_ENCODING, 0, CERT_FIND_SUBJECT_CERT, &ci, 0);
            if (c) CertGetNameStringA(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, name, 256);
        }
        printf("%ls: 0x%08lx signer=%s\n", argv[i], (unsigned long)r, name);
    }
    return 0;
}
