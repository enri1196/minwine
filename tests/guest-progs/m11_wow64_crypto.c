// level: kernel32-only
// arch: x86
// link: bcrypt crypt32 wintrust shlwapi version sensapi wininet mpr msimg32 dwmapi uxtheme imm32 dbghelp gdi32 user32
// cflags: -fno-omit-frame-pointer
//
// M11 WoW64 slice 5 (D1119): the DLLs installers import after the first
// set, called by a 32-bit program. Each call's structures are x86's, so a
// layout still x64's shows up as a wrong answer or a crash.
//
// Self-checking: published test vectors (FIPS 180 SHA-256 "abc", RFC 4231
// case 2, FIPS 197 C.1) and Learn's documented answers.

#define WIN32_LEAN_AND_MEAN
#undef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <bcrypt.h>
#include <dbghelp.h>
#include <dwmapi.h>
#include <imm.h>
#include <sensapi.h>
#include <shlwapi.h>
#include <softpub.h>
#include <uxtheme.h>
#include <wincrypt.h>
#include <wininet.h>
#include <winnetwk.h>
#include <wintrust.h>

#include "nocrt32.h"

static HANDLE out;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static BOOL is_hex(const BYTE *b, DWORD n, const char *hex) {
    char s[129];
    for (DWORD i = 0; i < n; i++)
        wsprintfA(s + 2 * i, "%02x", b[i]);
    return !lstrcmpA(s, hex);
}

static void bcrypt(void) {
    BCRYPT_ALG_HANDLE a;
    BCRYPT_HASH_HANDLE h;
    BYTE d[32];
    DWORD len = 0, got = 0;
    BOOL ok = !BCryptOpenAlgorithmProvider(&a, BCRYPT_SHA256_ALGORITHM, NULL, 0) &&
              !BCryptGetProperty(a, BCRYPT_HASH_LENGTH, (BYTE *)&len, 4, &got, 0) && len == 32 && got == 4 &&
              !BCryptCreateHash(a, &h, NULL, 0, NULL, 0, 0) && !BCryptHashData(h, (BYTE *)"abc", 3, 0) &&
              !BCryptFinishHash(h, d, 32, 0) && !BCryptDestroyHash(h);
    check("bcrypt.sha256", ok && is_hex(d, 32, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    BCryptCloseAlgorithmProvider(a, 0);
    ok = !BCryptOpenAlgorithmProvider(&a, BCRYPT_SHA256_ALGORITHM, NULL, BCRYPT_ALG_HANDLE_HMAC_FLAG) &&
         !BCryptHash(a, (BYTE *)"Jefe", 4, (BYTE *)"what do ya want for nothing?", 28, d, 32);
    check("bcrypt.hmac", ok && is_hex(d, 32, "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"));
    BCryptCloseAlgorithmProvider(a, 0);

    BYTE key[16], text[16], enc[16];
    for (int i = 0; i < 16; i++)
        key[i] = i, text[i] = i * 0x11;
    BCRYPT_KEY_HANDLE k = NULL;
    ok = !BCryptOpenAlgorithmProvider(&a, BCRYPT_AES_ALGORITHM, NULL, 0) &&
         !BCryptSetProperty(a, BCRYPT_CHAINING_MODE, (BYTE *)BCRYPT_CHAIN_MODE_ECB, sizeof BCRYPT_CHAIN_MODE_ECB, 0) &&
         !BCryptGenerateSymmetricKey(a, &k, NULL, 0, key, 16, 0) &&
         !BCryptEncrypt(k, text, 16, NULL, NULL, 0, enc, 16, &got, 0);
    check("bcrypt.aes", ok && got == 16 && is_hex(enc, 16, "69c4e0d86a7b0430d8cdb78070b4c55a"));
    // GCM's parameters are a structure of pointers (64 bytes on x86).
    BYTE iv[12] = {0}, tag[16], back[16];
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO m;
    BCRYPT_INIT_AUTH_MODE_INFO(m);
    m.pbNonce = iv, m.cbNonce = 12, m.pbTag = tag, m.cbTag = 16;
    BCryptDestroyKey(k);
    ok = !BCryptSetProperty(a, BCRYPT_CHAINING_MODE, (BYTE *)BCRYPT_CHAIN_MODE_GCM, sizeof BCRYPT_CHAIN_MODE_GCM, 0) &&
         !BCryptGenerateSymmetricKey(a, &k, NULL, 0, key, 16, 0) &&
         !BCryptEncrypt(k, text, 16, &m, NULL, 0, enc, 16, &got, 0) &&
         !BCryptDecrypt(k, enc, 16, &m, NULL, 0, back, 16, &got, 0) && RtlEqualMemory(back, text, 16);
    tag[0] ^= 1;
    check("bcrypt.gcm", ok && BCryptDecrypt(k, enc, 16, &m, NULL, 0, back, 16, &got, 0) == (NTSTATUS)0xC000A002);
    BCryptDestroyKey(k);
    BCryptCloseAlgorithmProvider(a, 0);
    check("bcrypt.bad-handle", BCryptHashData(NULL, key, 1, 0) == (NTSTATUS)0xC0000008);
}

static void crypt(void) {
    // CN=minwine, C=IT in DER.
    BYTE der[] = "\x30\x1F\x31\x0B\x30\x09\x06\x03\x55\x04\x06\x13\x02IT"
                 "\x31\x10\x30\x0E\x06\x03\x55\x04\x03\x13\x07minwine";
    CERT_NAME_BLOB blob = {sizeof der - 1, der};
    WCHAR s[64];
    CertNameToStrW(X509_ASN_ENCODING, &blob, CERT_X500_NAME_STR, s, 64);
    check("crypt32.name", !lstrcmpW(s, L"C=IT, CN=minwine"));
    // CRYPT_DECODE_PARA is 12 bytes; the value is LocalAlloc's.
    static const BYTE utc[] = "\x17\x0D"
                              "261223120000Z";
    FILETIME *when = NULL;
    SYSTEMTIME st = {0};
    DWORD size = 0;
    CRYPT_DECODE_PARA para = {.cbSize = sizeof para};
    BOOL ok = CryptDecodeObjectEx(X509_ASN_ENCODING, PKCS_UTC_TIME, utc, sizeof utc - 1, CRYPT_DECODE_ALLOC_FLAG,
                                  &para, &when, &size) &&
              FileTimeToSystemTime(when, &st);
    check("crypt32.decode", ok && size == sizeof *when && st.wYear == 2026 && st.wMonth == 12 && st.wHour == 12);
    LocalFree(when);
    HCERTSTORE store = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, NULL);
    check("crypt32.store", store && !CertEnumCertificatesInStore(store, NULL) && CertCloseStore(store, 0));
}

static void trust(void) {
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    WINTRUST_FILE_INFO file = {.cbStruct = sizeof file, .pcwszFilePath = self};
    WINTRUST_DATA data = {.cbStruct = sizeof data,
                          .dwUIChoice = WTD_UI_NONE,
                          .dwUnionChoice = WTD_CHOICE_FILE,
                          .pFile = &file};
    GUID action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    check("wintrust.unsigned", WinVerifyTrust(NULL, &action, &data) == TRUST_E_NOSIGNATURE);
}

static void shell(void) {
    WCHAR p[MAX_PATH] = L"C:\\a\\b.txt";
    PathRemoveExtensionW(p);
    check("shlwapi.path", !lstrcmpW(p, L"C:\\a\\b") && PathIsRelativeW(L"x\\y") &&
                              PathMatchSpecW(L"a.TXT", L"*.exe;*.txt"));
    // DLLVERSIONINFO2's 64-bit member moves on x86.
    WCHAR sys[MAX_PATH];
    GetSystemDirectoryW(sys, MAX_PATH);
    lstrcatW(sys, L"\\kernel32.dll");
    DWORD zero, size = GetFileVersionInfoSizeW(sys, &zero);
    BYTE *v = HeapAlloc(GetProcessHeap(), 0, size + 1);
    VS_FIXEDFILEINFO *fixed = NULL;
    UINT n = 0;
    check("version", !size || (GetFileVersionInfoW(sys, 0, size, v) && VerQueryValueW(v, L"\\", (void **)&fixed, &n) &&
                               n == sizeof *fixed && fixed->dwSignature == 0xFEEF04BD));
    HeapFree(GetProcessHeap(), 0, v);
}

static void net(void) {
    WCHAR name[64];
    DWORD n = 64;
    check("mpr.connection", WNetGetConnectionW(L"C:", name, &n) == ERROR_NOT_CONNECTED &&
                                WNetGetConnectionW(L"nonsense", name, &n) == ERROR_BAD_DEVICE);
    HANDLE e = NULL;
    check("mpr.enum", WNetOpenEnumW(RESOURCE_GLOBALNET, RESOURCETYPE_ANY, 0, NULL, &e) == ERROR_NO_NETWORK);
    URL_COMPONENTSW u = {.dwStructSize = sizeof u, .dwHostNameLength = 1, .dwUrlPathLength = 1};
    check("wininet.crack", InternetCrackUrlW(L"https://example.com:8443/a?b", 0, 0, &u) && u.nPort == 8443 &&
                               u.nScheme == INTERNET_SCHEME_HTTPS && u.dwHostNameLength == 11 &&
                               u.dwUrlPathLength == 2);
    DWORD flags = 0;
    BOOL alive = IsNetworkAlive(&flags);
    check("sensapi", alive == (flags != 0));
}

static void screen(void) {
    BITMAPINFO bi = {{sizeof bi.bmiHeader, 4, 1, 1, 32}};
    DWORD *px;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bm = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&px, NULL, 0);
    SelectObject(dc, bm);
    TRIVERTEX t[2] = {{0, 0, 0, 0, 0, 0}, {4, 1, 0xFF00, 0xFF00, 0xFF00, 0}};
    GRADIENT_RECT r = {0, 1};
    BOOL ok = GradientFill(dc, t, 2, &r, 1, GRADIENT_FILL_RECT_H);
    check("msimg32.gradient", ok && (px[0] & 0xFF) < (px[3] & 0xFF));
    DeleteDC(dc);
    DeleteObject(bm);
    BOOL on = 9;
    check("dwmapi", SUCCEEDED(DwmIsCompositionEnabled(&on)) && (on == TRUE || on == FALSE));
    check("uxtheme", OpenThemeData(NULL, L"no-such-class") == NULL);
    HIMC c = ImmCreateContext();
    check("imm32", c && ImmDestroyContext(c));
}

__declspec(noinline) static DWORD walk(DWORD64 *frames, DWORD max) {
    CONTEXT c = {0};
    c.ContextFlags = CONTEXT_FULL;
    c.Eip = (DWORD)(ULONG_PTR)walk;
    c.Ebp = (DWORD)(ULONG_PTR)__builtin_frame_address(0);
    c.Esp = c.Ebp;
    STACKFRAME64 f = {0};
    f.AddrPC.Offset = c.Eip, f.AddrPC.Mode = AddrModeFlat;
    f.AddrFrame.Offset = c.Ebp, f.AddrFrame.Mode = AddrModeFlat;
    f.AddrStack.Offset = c.Esp, f.AddrStack.Mode = AddrModeFlat;
    DWORD n = 0;
    while (n < max && StackWalk64(IMAGE_FILE_MACHINE_I386, GetCurrentProcess(), GetCurrentThread(), &f, &c, NULL,
                                  SymFunctionTableAccess64, SymGetModuleBase64, NULL) &&
           f.AddrPC.Offset)
        frames[n++] = f.AddrPC.Offset;
    return n;
}

__declspec(noinline) static void symbols(void) {
    SymInitialize(GetCurrentProcess(), NULL, TRUE);
    DWORD64 frames[16];
    DWORD n = walk(frames, 16);
    DWORD64 here = (DWORD64)(ULONG_PTR)__builtin_return_address(0);
    DWORD64 base = (DWORD64)(ULONG_PTR)GetModuleHandleW(NULL);
    BOOL seen = FALSE;
    for (DWORD i = 0; i < n; i++)
        seen |= frames[i] == here;
    check("dbghelp.walk", n >= 3 && seen && SymGetModuleBase64(GetCurrentProcess(), here) == base);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    bcrypt();
    crypt();
    trust();
    shell();
    net();
    screen();
    symbols();
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails != 0);
}
