// level: kernel32-only
// arch: x86
// link: wsock32 iphlpapi psapi powrprof userenv wtsapi32 secur32 ncrypt imagehlp cfgmgr32 advapi32 user32
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 WoW64 (D1146): the small DLLs beside ws2_32 that 32-bit programs
// import, called by one. Every call checks that ESP comes back where it
// was: a callee that pops another number of bytes than its prototype says
// is x86's own failure. Self-checking against the SDK's sizes and Learn's
// documented answers.

#include <winsock2.h>
#include <iphlpapi.h>
#include <icmpapi.h>
#include <windows.h>
#include <cfgmgr32.h>
#include <imagehlp.h>
#include <ncrypt.h>
#include <powrprof.h>
#include <psapi.h>
#define SECURITY_WIN32
#include <security.h>
#include <userenv.h>
#include <wincrypt.h>
#include <wtsapi32.h>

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

__attribute__((always_inline)) static inline ULONG_PTR esp(void) {
    ULONG_PTR v;
    __asm__ volatile("movl %%esp, %0" : "=r"(v));
    return v;
}

// winsock.h's 1.1 names, whose options wsock32 renumbers.
static void sockets(void) {
    WSADATA d;
    ZeroMemory(&d, sizeof d);
    check("wsock32.startup", sizeof d == 400 && !WSAStartup(0x0101, &d) && d.wVersion == 0x0101 &&
                                 d.wHighVersion == 0x0202 && !lstrcmpA(d.szSystemStatus, "Running"));
    SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
    int ttl = 7, got = 0, len = sizeof got;
    check("wsock32.option", !setsockopt(s, IPPROTO_IP, 7, (char *)&ttl, sizeof ttl) &&
                                !getsockopt(s, IPPROTO_IP, 7, (char *)&got, &len) && got == 7);
    check("wsock32.close", !closesocket(s) && closesocket(s) == SOCKET_ERROR && WSAGetLastError() == WSAENOTSOCK);
    WSACleanup();
}

static void network(void) {
    ULONG size = 0;
    check("iphlpapi.adapters", GetAdaptersInfo(NULL, &size) == ERROR_NO_DATA &&
                                   GetAdaptersAddresses(AF_INET, 0, NULL, NULL, &size) == ERROR_NO_DATA);
    HANDLE h = IcmpCreateFile();
    char reply[sizeof(ICMP_ECHO_REPLY) + 4 + 8];
    // The reply structure is 28 bytes on x86: this buffer is long enough.
    SetLastError(0);
    DWORD n = IcmpSendEcho(h, 0x0100007F, "ping", 4, NULL, reply, sizeof reply, 1);
    BOOL room = n || GetLastError() != IP_GENERAL_FAILURE;
    // Without the data's 4 bytes it is not (native run L1, D1442).
    n = IcmpSendEcho(h, 0x0100007F, "ping", 4, NULL, reply, sizeof(ICMP_ECHO_REPLY), 1);
    check("iphlpapi.icmp", sizeof(ICMP_ECHO_REPLY) == 28 && h != INVALID_HANDLE_VALUE && room && !n &&
                               GetLastError() == IP_GENERAL_FAILURE && IcmpCloseHandle(h));
}

static void processes(void) {
    HMODULE m[64], self = GetModuleHandleW(NULL);
    DWORD need = 0;
    WCHAR a[MAX_PATH], b[MAX_PATH];
    MODULEINFO mi;
    PROCESS_MEMORY_COUNTERS pc;
    check("psapi", EnumProcessModules(GetCurrentProcess(), m, sizeof m, &need) && need >= 8 && m[0] == self &&
                       GetModuleFileNameExW(GetCurrentProcess(), self, a, MAX_PATH) &&
                       GetModuleFileNameW(NULL, b, MAX_PATH) && !lstrcmpiW(a, b) &&
                       GetModuleInformation(GetCurrentProcess(), self, &mi, sizeof mi) && mi.lpBaseOfDll == self &&
                       GetProcessMemoryInfo(GetCurrentProcess(), &pc, sizeof pc) && pc.WorkingSetSize);
    // PROCESSOR_POWER_INFORMATION (Learn; no header declares it): 6 ULONGs
    // for each processor.
    static ULONG power[64][6];
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    DWORD cpus = si.dwNumberOfProcessors;
    check("powrprof", cpus > 64 || (!CallNtPowerInformation(ProcessorInformation, NULL, 0, power, cpus * 24) &&
                                    power[cpus - 1][0] == cpus - 1 &&
                                    CallNtPowerInformation(ProcessorInformation, NULL, 0, power, 4)));
    HANDLE token;
    WCHAR profile[MAX_PATH];
    DWORD size = 0;
    BOOL ok = OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token) &&
              !GetUserProfileDirectoryW(token, NULL, &size) && GetLastError() == ERROR_INSUFFICIENT_BUFFER && size > 3;
    size = MAX_PATH;
    check("userenv", ok && GetUserProfileDirectoryW(token, profile, &size) && lstrlenW(profile) + 1 == (int)size &&
                         profile[1] == ':');
    CloseHandle(token);
    check("wtsapi32", !WTSRegisterSessionNotification((HWND)0x1234, 0) && GetLastError() == ERROR_INVALID_PARAMETER);
}

// Every slot of the table with its own number of arguments.
static void security(void) {
    PSecurityFunctionTableW t = InitSecurityInterfaceW();
    CtxtHandle c = {0};
    ULONG count = 9;
    PSecPkgInfoW info = (PSecPkgInfoW)8;
    ULONG_PTR sp = esp();
    BOOL ok = t && t->dwVersion == 1 && t->EnumerateSecurityPackagesW(&count, &info) == SEC_E_OK && !count && !info;
    ok &= t->AcquireCredentialsHandleW(NULL, (LPWSTR)L"Schannel", 2, NULL, NULL, NULL, NULL, &c, NULL) ==
          SEC_E_SECPKG_NOT_FOUND;
    ok &= t->QuerySecurityPackageInfoW((LPWSTR)L"NTLM", &info) == SEC_E_SECPKG_NOT_FOUND;
    ok &= t->QueryCredentialsAttributesW(&c, 1, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->FreeCredentialsHandle(&c) == SEC_E_INVALID_HANDLE;
    ok &= t->InitializeSecurityContextW(&c, NULL, NULL, 0, 0, 0, NULL, 0, &c, NULL, NULL, NULL) ==
          SEC_E_INVALID_HANDLE;
    ok &= t->AcceptSecurityContext(&c, NULL, NULL, 0, 0, &c, NULL, NULL, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->CompleteAuthToken(&c, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->DeleteSecurityContext(&c) == SEC_E_INVALID_HANDLE;
    ok &= t->ApplyControlToken(&c, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->QueryContextAttributesW(&c, 0, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->ImpersonateSecurityContext(&c) == SEC_E_INVALID_HANDLE;
    ok &= t->RevertSecurityContext(&c) == SEC_E_INVALID_HANDLE;
    ok &= t->MakeSignature(&c, 0, NULL, 0) == SEC_E_INVALID_HANDLE;
    ok &= t->VerifySignature(&c, NULL, 0, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->FreeContextBuffer(NULL) == SEC_E_OK;
    ok &= t->EncryptMessage(&c, 0, NULL, 0) == SEC_E_INVALID_HANDLE;
    ok &= t->DecryptMessage(&c, NULL, 0, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->QuerySecurityContextToken(&c, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->ExportSecurityContext(&c, 0, NULL, NULL) == SEC_E_INVALID_HANDLE;
    ok &= t->ImportSecurityContextW((LPWSTR)L"NTLM", NULL, NULL, &c) == SEC_E_SECPKG_NOT_FOUND;
    ok &= t->AddCredentialsW(&c, NULL, NULL, 0, NULL, NULL, NULL, NULL) == SEC_E_INVALID_HANDLE;
    check("secur32.table", ok);
    check("secur32.stack", esp() == sp);
}

static void rest(void) {
    check("ncrypt", NCryptFreeObject(0x1234) == NTE_INVALID_HANDLE);
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    HANDLE f = CreateFileW(self, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    DWORD n = 9;
    check("imagehlp", ImageEnumerateCertificates(f, CERT_SECTION_TYPE_ANY, &n, NULL, 0) && n == 0);
    CloseHandle(f);
    DEVINST root = 0;
    ULONG len = 0;
    check("cfgmgr32", CM_Locate_DevNodeW(&root, NULL, 0) == CR_SUCCESS && root &&
                          CM_Get_Device_ID_List_SizeW(&len, NULL, 0) == CR_SUCCESS && len == 1 &&
                          CM_MapCrToWin32Err(CR_NO_SUCH_DEVNODE, 1) == ERROR_NOT_FOUND);
    // cryptsp only forwards to advapi32.
    HMODULE m = LoadLibraryW(L"cryptsp.dll");
    BOOL(WINAPI * acquire)(HCRYPTPROV *, LPCWSTR, LPCWSTR, DWORD, DWORD) =
        (void *)GetProcAddress(m, "CryptAcquireContextW");
    BOOL(WINAPI * release)(HCRYPTPROV, DWORD) = (void *)GetProcAddress(m, "CryptReleaseContext");
    HCRYPTPROV p = 0;
    check("cryptsp", acquire && release && acquire(&p, NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT) &&
                         release(p, 0));
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    ULONG_PTR sp = esp();
    sockets();
    network();
    processes();
    security();
    rest();
    check("stack", esp() == sp);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails != 0);
}
