// level: crt
// link: wintrust crypt32 advapi32
//
// M11, D1362: WinVerifyTrust on the program's own open file, and the state it
// keeps while files change and threads verify at once.
//
//   check T-handle    hFile is the file that is verified (Learn): one that is
//                     open for this program alone, one opened for overlapped
//                     reads, one that the path does not name (inferred); its
//                     file pointer stays where it was (inferred);
//                     INVALID_HANDLE_VALUE is as NULL (inferred)
//   check T-opened    fOpenedFile: whether the provider opened the file (Learn)
//   check T-swap      a file that is replaced again and again: the state's
//                     message is the signature that was verified
//   check T-threads   four threads that verify, read the state and close it
//   check T-close     a closed state is closed once
//   check T-refused   what cannot be read or is no image, and the helpers' ends
//
// Self-checking (D49), on t46_trust's staged images, whose root it trusts
// while it runs. No native run.
#include <windows.h>
#include <wincrypt.h>
#include <wintrust.h>
#include <softpub.h>
#include <stdio.h>
#include <string.h>

static int ok, failures;

static void check(int cond, const char *what) {
    if (cond) {
        ok++;
    } else {
        failures++;
        printf("FAIL %s (error %#lx)\n", what, GetLastError());
    }
}

static GUID action = WINTRUST_ACTION_GENERIC_VERIFY_V2;

typedef struct {
    WINTRUST_FILE_INFO file;
    WINTRUST_DATA data;
} Trust;

static LONG verify(Trust *t, const WCHAR *path, HANDLE h) {
    memset(t, 0, sizeof *t);
    t->file.cbStruct = sizeof t->file;
    t->file.pcwszFilePath = path;
    t->file.hFile = h;
    t->data.cbStruct = sizeof t->data;
    t->data.dwUIChoice = WTD_UI_NONE;
    t->data.dwUnionChoice = WTD_CHOICE_FILE;
    t->data.dwStateAction = WTD_STATEACTION_VERIFY;
    t->data.pFile = &t->file;
    return WinVerifyTrust(NULL, &action, &t->data);
}

static LONG closed(Trust *t) {
    t->data.dwStateAction = WTD_STATEACTION_CLOSE;
    return WinVerifyTrust(NULL, &action, &t->data);
}

static CRYPT_PROVIDER_DATA *provider(Trust *t) { return WTHelperProvDataFromStateData(t->data.hWVTStateData); }

static CRYPT_PROVIDER_SGNR *signer(Trust *t) { return WTHelperGetProvSignerFromChain(provider(t), 0, FALSE, 0); }

// Whether the state is whole: a signer with a chain that ends at the test root,
// and a message whose signer has the signature that the state's signer has.
static int whole(Trust *t) {
    CRYPT_PROVIDER_DATA *d = provider(t);
    CRYPT_PROVIDER_SGNR *s = signer(t);
    if (!s || !s->psSigner || !d->hMsg || d->chStores != 1 || !d->pahStores[0])
        return 0;
    CRYPT_PROVIDER_CERT *root = WTHelperGetProvCertFromChain(s, s->csCertChain - 1);
    if (!root || !root->fTrustedRoot || !root->pCert)
        return 0;
    BYTE raw[2048], mine[256];
    DWORD n = sizeof raw, cb = s->psSigner->EncryptedHash.cbData;
    if (!CryptMsgGetParam(d->hMsg, CMSG_SIGNER_INFO_PARAM, 0, raw, &n) || cb > sizeof mine)
        return 0;
    CMSG_SIGNER_INFO *i = (CMSG_SIGNER_INFO *)raw;
    memcpy(mine, s->psSigner->EncryptedHash.pbData, cb);
    return i->EncryptedHash.cbData == cb && !memcmp(i->EncryptedHash.pbData, mine, cb);
}

static HANDLE opened(const WCHAR *path, DWORD access, DWORD share, DWORD flags) {
    return CreateFileW(path, access, share, NULL, OPEN_EXISTING, flags, NULL);
}

static void handles(void) {
    Trust t;
    HANDLE h = opened(L"valid.exe", GENERIC_READ | GENERIC_WRITE, 0, 0);
    check(h != INVALID_HANDLE_VALUE, "T-handle open alone");
    SetFilePointer(h, 100, NULL, FILE_BEGIN);
    check(verify(&t, L"valid.exe", h) == 0 && GetLastError() == 0, "T-handle a file open for us alone");
    check(whole(&t), "T-handle its state");
    check(provider(&t) && !provider(&t)->fOpenedFile, "T-opened not with hFile");
    closed(&t);
    check(SetFilePointer(h, 0, NULL, FILE_CURRENT) == 100, "T-handle the file pointer");
    BYTE two[2] = {0};
    DWORD got = 0;
    SetFilePointer(h, 0, NULL, FILE_BEGIN);
    check(ReadFile(h, two, 2, &got, NULL) && got == 2 && two[0] == 'M' && two[1] == 'Z', "T-handle it is still open");
    CloseHandle(h);

    h = opened(L"valid.exe", GENERIC_READ, FILE_SHARE_READ, FILE_FLAG_OVERLAPPED);
    check(verify(&t, L"valid.exe", h) == 0 && whole(&t), "T-handle an overlapped file");
    closed(&t);
    check(verify(&t, L"tampered.exe", h) == 0, "T-handle not the path");
    closed(&t);
    CloseHandle(h);

    h = opened(L"tampered.exe", GENERIC_READ, FILE_SHARE_READ, 0);
    check(verify(&t, L"valid.exe", h) == TRUST_E_BAD_DIGEST, "T-handle another file");
    check(whole(&t) == 1, "T-handle a bad digest's state");
    closed(&t);
    CloseHandle(h);

    check(verify(&t, L"valid.exe", INVALID_HANDLE_VALUE) == 0 && whole(&t), "T-handle INVALID_HANDLE_VALUE");
    check(provider(&t) && provider(&t)->fOpenedFile == TRUE, "T-opened with the path");
    closed(&t);
}

static void refused(void) {
    Trust t;
    HANDLE h = opened(L"valid.exe", FILE_READ_ATTRIBUTES, FILE_SHARE_READ, 0);
    check(verify(&t, L"valid.exe", h) == TRUST_E_NOSIGNATURE && GetLastError() == ERROR_ACCESS_DENIED,
          "T-refused no read access");
    check(provider(&t) && provider(&t)->csSigners == 0 && !signer(&t), "T-refused its state has no signer");
    closed(&t);
    CloseHandle(h);

    h = CreateEventW(NULL, TRUE, FALSE, NULL);
    check(verify(&t, L"valid.exe", h) == TRUST_E_NOSIGNATURE && GetLastError() == ERROR_INVALID_HANDLE,
          "T-refused no file");
    closed(&t);
    CloseHandle(h);

    h = CreateFileW(L"empty.exe", GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    check(verify(&t, L"empty.exe", h) == TRUST_E_NOSIGNATURE && GetLastError() == (DWORD)TRUST_E_SUBJECT_FORM_UNKNOWN,
          "T-refused an empty file");
    closed(&t);
    CloseHandle(h);

    h = opened(L"valid.exe", GENERIC_READ, 0, 0);
    check(verify(&t, L"valid.exe", NULL) == TRUST_E_NOSIGNATURE && GetLastError() == ERROR_SHARING_VIOLATION,
          "T-refused the path of a file open alone");
    closed(&t);
    CloseHandle(h);

    check(verify(&t, NULL, NULL) == E_INVALIDARG && !t.data.hWVTStateData, "T-refused no path");
    check(!WTHelperProvDataFromStateData(NULL) && !WTHelperGetProvSignerFromChain(NULL, 0, FALSE, 0) &&
              !WTHelperGetProvCertFromChain(NULL, 0),
          "T-refused NULL");
    verify(&t, L"valid.exe", NULL);
    check(!WTHelperGetProvSignerFromChain(provider(&t), 1, FALSE, 0) &&
              !WTHelperGetProvSignerFromChain(provider(&t), 0, TRUE, 0) &&
              !WTHelperGetProvCertFromChain(signer(&t), signer(&t)->csCertChain) &&
              !WTHelperGetProvCertFromChain(signer(&t), ~0u),
          "T-refused past the end");
    Trust twin = t;
    check(closed(&t) == 0 && !t.data.hWVTStateData, "T-close");
    check(closed(&twin) == 0 && !twin.data.hWVTStateData, "T-close a second time");
    t.data.hWVTStateData = (HANDLE)&twin;
    check(closed(&t) == 0 && !t.data.hWVTStateData, "T-close no state");
}

static volatile LONG stop;

// swap.exe is one of two signed files in turn, each put in place in one step.
static DWORD WINAPI swapper(void *arg) {
    (void)arg;
    for (int i = 0; !stop; i++) {
        CopyFileW(i & 1 ? L"valid.exe" : L"stamped.exe", L"next.exe", FALSE);
        MoveFileExW(L"next.exe", L"swap.exe", MOVEFILE_REPLACE_EXISTING);
    }
    return 0;
}

static void swapped(void) {
    CopyFileW(L"valid.exe", L"swap.exe", FALSE);
    HANDLE th = CreateThread(NULL, 0, swapper, NULL, 0, NULL);
    int bad = 0, seen = 0;
    for (int i = 0; i < 40; i++) {
        Trust t;
        if (verify(&t, L"swap.exe", NULL) == 0) {
            seen++;
            bad += !whole(&t);
        }
        closed(&t);
    }
    stop = 1;
    WaitForSingleObject(th, INFINITE);
    CloseHandle(th);
    // One whose file cannot be opened just then is not counted.
    check(seen >= 10, "T-swap verified");
    check(bad == 0, "T-swap the message is what was verified");
    if (bad)
        printf("  %d of %d states had another file's message\n", bad, seen);
    DeleteFileW(L"next.exe");
    DeleteFileW(L"swap.exe");
}

static DWORD WINAPI verifier(void *arg) {
    static const WCHAR *const files[4] = {L"valid.exe", L"stamped.exe", L"tampered.exe", L"valid.exe"};
    int me = (int)(INT_PTR)arg;
    HANDLE h = me == 3 ? opened(files[me], GENERIC_READ, FILE_SHARE_READ, 0) : NULL;
    DWORD bad = 0;
    for (int i = 0; i < 25; i++) {
        Trust t;
        bad += verify(&t, files[me], h) != (me == 2 ? (LONG)TRUST_E_BAD_DIGEST : 0);
        bad += !whole(&t);
        bad += closed(&t) != 0 || t.data.hWVTStateData;
    }
    if (h)
        CloseHandle(h);
    return bad;
}

static void threads(void) {
    HANDLE th[4];
    DWORD bad = 0;
    for (int i = 0; i < 4; i++)
        th[i] = CreateThread(NULL, 0, verifier, (void *)(INT_PTR)i, 0, NULL);
    WaitForMultipleObjects(4, th, TRUE, INFINITE);
    for (int i = 0; i < 4; i++) {
        DWORD c = 1;
        GetExitCodeThread(th[i], &c);
        bad += c;
        CloseHandle(th[i]);
    }
    check(bad == 0, "T-threads");
}

#define ROOT_KEY L"SOFTWARE\\Microsoft\\SystemCertificates\\ROOT\\Certificates\\91E3EF8A71AE0B8B172192D746B49465138ED711"

static int trust_root(void) {
    BYTE blob[4096];
    DWORD n = 0;
    HANDLE h = opened(L"root.cer", GENERIC_READ, FILE_SHARE_READ, 0);
    ReadFile(h, blob + 12, sizeof blob - 12, &n, NULL);
    CloseHandle(h);
    DWORD head[3] = {32, 1, n};
    memcpy(blob, head, 12);
    HKEY k;
    if (n < 100 || RegCreateKeyExW(HKEY_LOCAL_MACHINE, ROOT_KEY, 0, NULL, 0, KEY_WRITE, NULL, &k, NULL))
        return 0;
    LONG r = RegSetValueExW(k, L"Blob", 0, REG_BINARY, blob, n + 12);
    RegCloseKey(k);
    return r == 0;
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    int trusted = trust_root();
    check(trusted, "the test root");
    if (trusted) {
        handles();
        refused();
        swapped();
        threads();
        RegDeleteKeyW(HKEY_LOCAL_MACHINE, ROOT_KEY);
    }
    printf("trust edges: %d ok, %d failures\n", ok, failures);
    return failures != 0;
}
