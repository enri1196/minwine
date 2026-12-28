// level: kernel32-only
// link: advapi32 shlwapi
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 46 step 2 (D738): the functions the targets and the corpus
// reached, and oleaut32's error-info entries.
//
// - oleaut32's GetErrorInfo, SetErrorInfo and CreateErrorInfo, by ordinal
//   (200 to 202) through GetProcAddress: they called themselves until the
//   stack overflowed (OpenTTD); an error object set is the one got back.
// - ucrtbase's wctype: the twelve names' masks, iswctype with them, and 0
//   for any other name.
// - IsDBCSLeadByte: FALSE for every byte, the last error unchanged.
// - PathIsNetworkPathA/W: UNC paths only (no network drives).
// - GetProcessAffinityMask: the masks against GetSystemInfo's, a bad
//   handle's error.
// - CryptAcquireContextA/W, CryptGenRandom, CryptReleaseContext,
//   SystemFunction036: verification contexts and their errors.
// - QueryInformationJobObject: ERROR_INVALID_HANDLE (no job objects).
// - CreateToolhelp32Snapshot, Module32FirstW/NextW: the process's own
//   modules; process snapshots are ERROR_NOT_SUPPORTED.
// - WerGetFlags/WerSetFlags: this process's flags.
// - AllocateAndInitializeSid, CheckTokenMembership, FreeSid: Notepad++'s
//   administrator check; the medium-level token's enabled groups.
// - ColorRGBToHLS, ColorHLSToRGB, ColorAdjustLuma.
// - msvcrt's _stricmp, _strnicmp, _wcsnicmp, strtol, strtoul, _strtoi64,
//   atoi, atof and strtok, through GetProcAddress.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Many rules are
// minwine's reading (D738's "inferred"), and no native run has been made,
// so there are no goldens.

#include "k32.h"
#include <oleauto.h>
#include <shlwapi.h>
#include <wincrypt.h>
#include <tlhelp32.h>

__declspec(dllimport) BOOLEAN WINAPI SystemFunction036(PVOID, ULONG);

static int failures;

static void expect(const char *name, long long got, long long want) {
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

// ------------------------------------------------------------ oleaut32

static const GUID iid_ierrorinfo = {0x1CF2B120, 0x547D, 0x101B, {0x8E, 0x65, 0x08, 0x00, 0x2B, 0x2B, 0xD1, 0x19}};

typedef HRESULT(WINAPI *get_fn)(ULONG, IErrorInfo **);
typedef HRESULT(WINAPI *set_fn)(ULONG, IErrorInfo *);
typedef HRESULT(WINAPI *create_fn)(ICreateErrorInfo **);

static void errorinfo(void) {
    HMODULE m = LoadLibraryA("oleaut32.dll");
    expect("oleaut32-loaded", m != 0, 1);
    if (!m)
        return;
    get_fn get = (get_fn)GetProcAddress(m, (LPCSTR)200);
    set_fn set = (set_fn)GetProcAddress(m, (LPCSTR)201);
    create_fn create = (create_fn)GetProcAddress(m, (LPCSTR)202);
    expect("errorinfo-exports", get && set && create, 1);
    if (!get || !set || !create)
        return;
    IErrorInfo *none = (IErrorInfo *)1;
    expect("errorinfo-none", get(0, &none), S_FALSE);
    expect("errorinfo-none-null", none == 0, 1);
    ICreateErrorInfo *cei = 0;
    expect("errorinfo-create", create(&cei), S_OK);
    if (!cei)
        return;
    IErrorInfo *ei = 0;
    expect("errorinfo-qi", cei->lpVtbl->QueryInterface(cei, &iid_ierrorinfo, (void **)&ei), S_OK);
    cei->lpVtbl->Release(cei);
    if (!ei)
        return;
    expect("errorinfo-set", set(0, ei), S_OK);
    IErrorInfo *got = 0;
    expect("errorinfo-get", get(0, &got), S_OK);
    expect("errorinfo-get-same", got == ei, 1);
    if (got)
        got->lpVtbl->Release(got);
    expect("errorinfo-get-again", get(0, &got), S_FALSE);
    ei->lpVtbl->Release(ei);
}

// ------------------------------------------------------------ wctype

typedef unsigned short(__cdecl *wctype_fn)(const char *);
typedef int(__cdecl *iswctype_fn)(unsigned short, unsigned short);

static void wctypes(void) {
    HMODULE m = LoadLibraryA("ucrtbase.dll");
    wctype_fn wctype_ = m ? (wctype_fn)GetProcAddress(m, "wctype") : 0;
    iswctype_fn iswctype_ = m ? (iswctype_fn)GetProcAddress(m, "iswctype") : 0;
    expect("wctype-exports", wctype_ && iswctype_, 1);
    if (!wctype_ || !iswctype_)
        return;
    static const struct {
        const char *name;
        int mask;
    } names[] = {
        {"alnum", 0x107}, {"alpha", 0x103}, {"blank", 0x40}, {"cntrl", 0x20}, {"digit", 0x4},  {"graph", 0x117},
        {"lower", 0x2},   {"print", 0x157}, {"punct", 0x10}, {"space", 0x8},  {"upper", 0x1}, {"xdigit", 0x80},
    };
    for (int i = 0; i < 12; i++)
        expect(names[i].name, wctype_(names[i].name), names[i].mask);
    expect("wctype-other-case", wctype_("Alpha"), 0);
    expect("wctype-unknown", wctype_("alphanum"), 0);
    expect("wctype-empty", wctype_(""), 0);
    expect("iswctype-alpha", iswctype_(L'q', wctype_("alpha")) != 0, 1);
    expect("iswctype-digit-not-alpha", iswctype_(L'7', wctype_("alpha")) != 0, 0);
    expect("iswctype-blank-tab", iswctype_(L' ', wctype_("blank")) != 0, 1);
    expect("iswctype-xdigit", iswctype_(L'F', wctype_("xdigit")) != 0, 1);
    expect("iswctype-unknown", iswctype_(L'q', wctype_("nonsense")), 0);
}

// ------------------------------------------------------------ IsDBCSLeadByte

static void dbcs(void) {
    int lead = 0;
    SetLastError(1234);
    for (int b = 0; b < 256; b++)
        lead |= IsDBCSLeadByte((BYTE)b) != 0;
    expect("dbcs-no-lead", lead, 0);
    expect("dbcs-error-kept", GetLastError(), 1234);
}

// ------------------------------------------------------------ PathIsNetworkPath

static void netpath(void) {
    expect("net-unc-w", PathIsNetworkPathW(L"\\\\server\\share\\f.txt") != 0, 1);
    expect("net-unc-root-w", PathIsNetworkPathW(L"\\\\server") != 0, 1);
    expect("net-drive-w", PathIsNetworkPathW(L"C:\\work\\f.txt"), 0);
    expect("net-z-w", PathIsNetworkPathW(L"Z:\\"), 0);
    expect("net-relative-w", PathIsNetworkPathW(L"f.txt"), 0);
    expect("net-null-w", PathIsNetworkPathW(0), 0);
    expect("net-ext-unc-w", PathIsNetworkPathW(L"\\\\?\\UNC\\server\\share") != 0, 1);
    expect("net-ext-drive-w", PathIsNetworkPathW(L"\\\\?\\C:\\work"), 0);
    expect("net-unc-a", PathIsNetworkPathA("\\\\server\\share") != 0, 1);
    expect("net-drive-a", PathIsNetworkPathA("C:\\work"), 0);
    expect("net-null-a", PathIsNetworkPathA(0), 0);
}

// ------------------------------------------------------------ affinity

static void affinity(void) {
    DWORD_PTR p = 0, s = 0;
    expect("affinity", GetProcessAffinityMask(GetCurrentProcess(), &p, &s), 1);
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    expect("affinity-system-is-active", s == si.dwActiveProcessorMask, 1);
    expect("affinity-process-is-system", p == s, 1);
    expect("affinity-nonzero", p != 0, 1);
    SetLastError(0);
    expect("affinity-bad-handle", GetProcessAffinityMask((HANDLE)(ULONG_PTR)0x7770, &p, &s), 0);
    expect("affinity-bad-handle-error", GetLastError(), ERROR_INVALID_HANDLE);
    HANDLE ev = CreateEventW(0, 0, 0, 0);
    expect("affinity-not-a-process", GetProcessAffinityMask(ev, &p, &s), 0);
    expect("affinity-not-a-process-error", GetLastError(), ERROR_INVALID_HANDLE);
    CloseHandle(ev);
}

// ------------------------------------------------------------ CryptoAPI

static void capi(void) {
    HCRYPTPROV h = 0;
    expect("acquire-verify", CryptAcquireContextA(&h, 0, 0, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT | CRYPT_SILENT), 1);
    unsigned char a[48], b[48];
    for (int i = 0; i < 48; i++)
        a[i] = b[i] = 0;
    expect("gen-a", CryptGenRandom(h, 48, a), 1);
    expect("gen-b", CryptGenRandom(h, 48, b), 1);
    int nonzero = 0, same = 1;
    for (int i = 0; i < 48; i++) {
        nonzero |= a[i];
        same &= a[i] == b[i];
    }
    expect("gen-filled", nonzero != 0, 1);
    expect("gen-differs", same, 0);
    expect("gen-zero", CryptGenRandom(h, 0, 0), 1);
    expect("release", CryptReleaseContext(h, 0), 1);
    expect("release-again", CryptReleaseContext(h, 0), 0);
    expect("release-again-error", GetLastError(), (DWORD)NTE_BAD_UID);
    expect("gen-released", CryptGenRandom(h, 4, a), 0);
    expect("gen-released-error", GetLastError(), (DWORD)NTE_BAD_UID);
    expect("gen-null-handle", CryptGenRandom(0, 4, a), 0);
    expect("gen-null-handle-error", GetLastError(), (DWORD)NTE_BAD_UID);

    HCRYPTPROV w = 0;
    expect("acquire-w-named",
           CryptAcquireContextW(&w, 0, L"Microsoft Enhanced RSA and AES Cryptographic Provider", PROV_RSA_AES,
                                CRYPT_VERIFYCONTEXT),
           1);
    expect("release-flags", CryptReleaseContext(w, 1), 0);
    expect("release-flags-error", GetLastError(), (DWORD)NTE_BAD_FLAGS);
    expect("release-flags-released", CryptReleaseContext(w, 0), 0);
    expect("acquire-a-named-case",
           CryptAcquireContextA(&w, 0, "microsoft strong cryptographic provider", PROV_RSA_FULL, CRYPT_VERIFYCONTEXT),
           1);
    CryptReleaseContext(w, 0);

    expect("acquire-null-out", CryptAcquireContextA(0, 0, 0, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT), 0);
    expect("acquire-null-out-error", GetLastError(), ERROR_INVALID_PARAMETER);
    expect("acquire-bad-flags", CryptAcquireContextA(&w, 0, 0, PROV_RSA_FULL, 0x100), 0);
    expect("acquire-bad-flags-error", GetLastError(), (DWORD)NTE_BAD_FLAGS);
    expect("acquire-verify-new", CryptAcquireContextA(&w, 0, 0, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT | CRYPT_NEWKEYSET), 0);
    expect("acquire-verify-new-error", GetLastError(), (DWORD)NTE_BAD_FLAGS);
    expect("acquire-dss", CryptAcquireContextA(&w, 0, 0, PROV_DSS, CRYPT_VERIFYCONTEXT), 0);
    expect("acquire-dss-error", GetLastError(), (DWORD)NTE_PROV_TYPE_NOT_DEF);
    expect("acquire-type-mismatch",
           CryptAcquireContextA(&w, 0, "Microsoft Base Cryptographic Provider v1.0", PROV_RSA_AES, CRYPT_VERIFYCONTEXT),
           0);
    expect("acquire-type-mismatch-error", GetLastError(), (DWORD)NTE_PROV_TYPE_NO_MATCH);
    expect("acquire-unknown", CryptAcquireContextA(&w, 0, "No Such Provider", PROV_RSA_FULL, CRYPT_VERIFYCONTEXT), 0);
    expect("acquire-unknown-error", GetLastError(), (DWORD)NTE_KEYSET_NOT_DEF);
    expect("acquire-verify-container", CryptAcquireContextA(&w, "c", 0, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT), 0);
    expect("acquire-verify-container-error", GetLastError(), (DWORD)NTE_BAD_KEYSET_PARAM);
    expect("acquire-container", CryptAcquireContextA(&w, "minwine-test", 0, PROV_RSA_FULL, 0), 0);
    expect("acquire-container-error", GetLastError(), (DWORD)NTE_BAD_KEYSET);
    expect("acquire-new-container", CryptAcquireContextA(&w, "minwine-test", 0, PROV_RSA_FULL, CRYPT_NEWKEYSET), 1);
    // A container is made and deleted (D1309).
    expect("release-new-container", CryptReleaseContext(w, 0), 1);
    expect("delete-container", CryptAcquireContextA(&w, "minwine-test", 0, PROV_RSA_FULL, CRYPT_DELETEKEYSET), 1);

    unsigned char r[32];
    for (int i = 0; i < 32; i++)
        r[i] = 0;
    expect("rtlgenrandom", SystemFunction036(r, 32), 1);
    int filled = 0;
    for (int i = 0; i < 32; i++)
        filled |= r[i];
    expect("rtlgenrandom-filled", filled != 0, 1);
    // The length is a ULONG: the upper half of its register is ignored.
    expect("rtlgenrandom-zero", SystemFunction036(0, 0), 1);
}

// ------------------------------------------------------------ jobs

static void jobs(void) {
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION info;
    DWORD ret = 77;
    SetLastError(0);
    expect("job-null", QueryInformationJobObject(0, JobObjectCpuRateControlInformation, &info, sizeof info, &ret), 0);
    expect("job-null-error", GetLastError(), ERROR_INVALID_HANDLE);
    expect("job-null-ret-kept", ret, 77);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION ext;
    expect("job-process", QueryInformationJobObject(GetCurrentProcess(), JobObjectExtendedLimitInformation, &ext,
                                                    sizeof ext, 0),
           0);
    expect("job-process-error", GetLastError(), ERROR_INVALID_HANDLE);
}

// ------------------------------------------------------------ Toolhelp

static int wsame_ci(const WCHAR *a, const WCHAR *b) {
    for (;; a++, b++) {
        WCHAR x = *a >= 'A' && *a <= 'Z' ? *a + 32 : *a, y = *b >= 'A' && *b <= 'Z' ? *b + 32 : *b;
        if (x != y)
            return 0;
        if (!x)
            return 1;
    }
}

static void toolhelp(void) {
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, 0);
    expect("snap-modules", s != INVALID_HANDLE_VALUE, 1);
    if (s == INVALID_HANDLE_VALUE)
        return;
    MODULEENTRY32W me;
    me.dwSize = sizeof me;
    expect("module-entry-size", sizeof me, 1080);
    // The entries follow the loader's load-order list, which starts with
    // the program on Windows and, since D771, in minwine; only its
    // presence is checked here (m10_witcher_imports checks the order).
    int n = 0, exe_in = 0, k32 = 0, ntdll = 0, ok = 1;
    HMODULE exe = GetModuleHandleW(0), kernel32 = GetModuleHandleW(L"kernel32.dll");
    for (BOOL more = Module32FirstW(s, &me); more; more = Module32NextW(s, &me)) {
        exe_in |= me.hModule == exe && me.modBaseAddr == (BYTE *)exe;
        k32 |= me.hModule == kernel32 && wsame_ci(me.szModule, L"kernel32.dll");
        ntdll |= wsame_ci(me.szModule, L"ntdll.dll");
        ok &= me.th32ProcessID == GetCurrentProcessId() && me.th32ModuleID == 1 && me.modBaseSize != 0;
        n++;
    }
    expect("modules-end-error", GetLastError(), ERROR_NO_MORE_FILES);
    expect("modules-some", n >= 3, 1);
    expect("modules-exe", exe_in, 1);
    expect("modules-kernel32", k32, 1);
    expect("modules-ntdll", ntdll, 1);
    expect("modules-fields", ok, 1);
    expect("modules-next-after-end", Module32NextW(s, &me), 0);
    expect("modules-first-again", Module32FirstW(s, &me), 1);
    me.dwSize = 8;
    expect("modules-small-size", Module32FirstW(s, &me), 0);
    expect("modules-small-size-error", GetLastError(), ERROR_BAD_LENGTH);
    expect("snap-close", CloseHandle(s), 1);
    HANDLE own = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, GetCurrentProcessId());
    expect("snap-own-pid", own != INVALID_HANDLE_VALUE, 1);
    CloseHandle(own);
    HANDLE empty = CreateToolhelp32Snapshot(0, 0);
    me.dwSize = sizeof me;
    expect("snap-empty", empty != INVALID_HANDLE_VALUE, 1);
    expect("snap-empty-first", Module32FirstW(empty, &me), 0);
    expect("snap-empty-first-error", GetLastError(), ERROR_NO_MORE_FILES);
    CloseHandle(empty);
    // Process snapshots exist since D832 (m11_sysinfo checks them); another
    // process's modules (System, pid 4) stay ERROR_NOT_SUPPORTED (D738 item 8).
    expect("snap-other-modules", CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, 4) == INVALID_HANDLE_VALUE, 1);
    expect("snap-other-modules-error", GetLastError(), ERROR_NOT_SUPPORTED);
}

// ------------------------------------------------------------ WER flags

__declspec(dllimport) HRESULT WINAPI WerGetFlags(HANDLE, PDWORD);
__declspec(dllimport) HRESULT WINAPI WerSetFlags(DWORD);

static void wer(void) {
    DWORD f = 77;
    expect("wer-get-initial", WerGetFlags(GetCurrentProcess(), &f), S_OK);
    expect("wer-initial", f, 0);
    expect("wer-set", WerSetFlags(0x20 | 0x4), S_OK);
    expect("wer-get", WerGetFlags(GetCurrentProcess(), &f), S_OK);
    expect("wer-flags", f, 0x24);
    expect("wer-null", WerGetFlags(GetCurrentProcess(), 0), E_INVALIDARG);
    expect("wer-bad-handle", WerGetFlags((HANDLE)(ULONG_PTR)0x7770, &f), HRESULT_FROM_WIN32(ERROR_INVALID_HANDLE));
    WerSetFlags(0);
}

// ------------------------------------------------------------ SIDs and membership

static long long member(BYTE authority, BYTE count, DWORD a, DWORD b) {
    SID_IDENTIFIER_AUTHORITY auth = {{0, 0, 0, 0, 0, authority}};
    PSID sid = 0;
    if (!AllocateAndInitializeSid(&auth, count, a, b, 0, 0, 0, 0, 0, 0, &sid))
        return -1;
    BOOL is = 7;
    long long r = CheckTokenMembership(0, sid, &is) ? is : -2;
    if (FreeSid(sid) != 0)
        r = -3;
    return r;
}

static void sids(void) {
    SID_IDENTIFIER_AUTHORITY nt = {SECURITY_NT_AUTHORITY};
    PSID admins = 0;
    expect("sid-alloc", AllocateAndInitializeSid(&nt, 2, SECURITY_BUILTIN_DOMAIN_RID, DOMAIN_ALIAS_RID_ADMINS, 0, 0, 0,
                                                 0, 0, 0, &admins),
           1);
    if (!admins)
        return;
    expect("sid-count", *GetSidSubAuthorityCount(admins), 2);
    expect("sid-sub1", *GetSidSubAuthority(admins, 1), DOMAIN_ALIAS_RID_ADMINS);
    expect("sid-revision", ((BYTE *)admins)[0], 1);
    expect("sid-authority", ((BYTE *)admins)[7], 5);
    // A medium-level process is not an enabled member of Administrators.
    BOOL is = 7;
    expect("member-admins-call", CheckTokenMembership(0, admins, &is), 1);
    expect("member-admins", is, 0);
    HANDLE tok = 0;
    expect("member-token-open", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok), 1);
    expect("member-primary-token", CheckTokenMembership(tok, admins, &is), 0);
    expect("member-primary-token-error", GetLastError(), ERROR_NO_IMPERSONATION_TOKEN);
    CloseHandle(tok);
    HANDLE ev = CreateEventW(0, 0, 0, 0);
    expect("member-not-a-token", CheckTokenMembership(ev, admins, &is), 0);
    expect("member-not-a-token-error", GetLastError(), ERROR_INVALID_HANDLE);
    CloseHandle(ev);
    expect("sid-free", FreeSid(admins) == 0, 1);
    expect("member-everyone", member(1, 1, 0, 0), 1);
    expect("member-users", member(5, 2, 32, 545), 1);
    expect("member-authenticated", member(5, 1, 11, 0), 1);
    expect("member-interactive", member(5, 1, 4, 0), 1);
    expect("member-system", member(5, 1, 18, 0), 0);
    expect("member-zero-subs", member(5, 0, 0, 0), 0);
    PSID many = 0;
    SetLastError(0);
    expect("sid-nine", AllocateAndInitializeSid(&nt, 9, 1, 2, 3, 4, 5, 6, 7, 8, &many), 0);
    expect("sid-nine-error", GetLastError(), ERROR_INVALID_SID);
    BYTE bad[12] = {2, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0};
    expect("member-bad-sid", CheckTokenMembership(0, (PSID)bad, &is), 0);
    expect("member-bad-sid-error", GetLastError(), ERROR_INVALID_SID);
}

// ------------------------------------------------------------ shlwapi colours

static void colours(void) {
    WORD h = 1, l = 1, s = 1;
    ColorRGBToHLS(RGB(255, 0, 0), &h, &l, &s);
    expect("hls-red", h * 1000000 + l * 1000 + s, 0 * 1000000 + 120 * 1000 + 240);
    ColorRGBToHLS(RGB(0, 0, 255), &h, &l, &s);
    expect("hls-blue", h * 1000000 + l * 1000 + s, 160 * 1000000 + 120 * 1000 + 240);
    ColorRGBToHLS(RGB(128, 128, 128), &h, &l, &s);
    expect("hls-grey", h * 1000000 + l * 1000 + s, 160 * 1000000 + 120 * 1000 + 0);
    expect("rgb-green", ColorHLSToRGB(80, 120, 240), RGB(0, 255, 0));
    // Runs C41 and C43 (docs/m11-evidence/typed, D1467): a grey has the hue 160, any other
    // hue without a saturation is black; the scale goes to 241, one past the range.
    expect("rgb-grey", ColorHLSToRGB(160, 60, 0), RGB(63, 63, 63));
    expect("rgb-no-saturation", ColorHLSToRGB(0, 240, 0), 0);
    expect("luma-unchanged", ColorAdjustLuma(RGB(1, 2, 3), 0, TRUE), RGB(1, 2, 3));
    expect("luma-up", ColorAdjustLuma(RGB(255, 0, 0), 1000, TRUE), RGB(255, 1, 1));
    expect("luma-down", ColorAdjustLuma(RGB(255, 0, 0), -1000, TRUE), 0);
    expect("luma-absolute", ColorAdjustLuma(RGB(255, 0, 0), 100, FALSE), RGB(255, 51, 51));
}

// ------------------------------------------------------------ msvcrt

typedef int(__cdecl *cmp_fn)(const char *, const char *);
typedef int(__cdecl *ncmp_fn)(const char *, const char *, size_t);
typedef int(__cdecl *wncmp_fn)(const WCHAR *, const WCHAR *, size_t);
typedef long(__cdecl *strtol_fn)(const char *, char **, int);
typedef long long(__cdecl *strtoi64_fn)(const char *, char **, int);
typedef int(__cdecl *atoi_fn)(const char *);
typedef double(__cdecl *atof_fn)(const char *);
typedef char *(__cdecl *strtok_fn)(char *, const char *);
typedef int *(__cdecl *errno_fn)(void);

static void msvcrt(void) {
    HMODULE m = LoadLibraryA("msvcrt.dll");
    cmp_fn stricmp_ = (cmp_fn)GetProcAddress(m, "_stricmp");
    ncmp_fn strnicmp_ = (ncmp_fn)GetProcAddress(m, "_strnicmp");
    wncmp_fn wcsnicmp_ = (wncmp_fn)GetProcAddress(m, "_wcsnicmp");
    strtol_fn strtol_ = (strtol_fn)GetProcAddress(m, "strtol");
    strtol_fn strtoul_ = (strtol_fn)GetProcAddress(m, "strtoul");
    strtoi64_fn strtoi64_ = (strtoi64_fn)GetProcAddress(m, "_strtoi64");
    atoi_fn atoi_ = (atoi_fn)GetProcAddress(m, "atoi");
    atof_fn atof_ = (atof_fn)GetProcAddress(m, "atof");
    strtok_fn strtok_ = (strtok_fn)GetProcAddress(m, "strtok");
    errno_fn errno_ = (errno_fn)GetProcAddress(m, "_errno");
    expect("msvcrt-exports",
           stricmp_ && strnicmp_ && wcsnicmp_ && strtol_ && strtoul_ && strtoi64_ && atoi_ && atof_ && strtok_ && errno_, 1);
    if (!stricmp_ || !strnicmp_ || !wcsnicmp_ || !strtol_ || !strtoul_ || !strtoi64_ || !atoi_ || !atof_ || !strtok_ ||
        !errno_)
        return;
    expect("stricmp-same", stricmp_("WC", "wc"), 0);
    expect("stricmp-less", stricmp_("abc", "ABD") < 0, 1);
    expect("stricmp-greater", stricmp_("b", "A") > 0, 1);
    *errno_() = 0;
    expect("stricmp-null", stricmp_(0, "a"), 0x7FFFFFFF);
    expect("stricmp-null-errno", *errno_(), 22);
    expect("strnicmp", strnicmp_("HELLOx", "hellOy", 5), 0);
    expect("strnicmp-zero", strnicmp_(0, 0, 0), 0);
    expect("wcsnicmp", wcsnicmp_(L"ABCx", L"abcY", 3), 0);
    expect("wcsnicmp-diff", wcsnicmp_(L"ABC", L"abd", 3) < 0, 1);
    char *end = 0;
    const char *num = "  -42xyz";
    expect("strtol", strtol_(num, &end, 10), -42);
    expect("strtol-end", end - num, 5);
    expect("strtol-hex", strtol_("0x1F", 0, 16), 31);
    *errno_() = 0;
    expect("strtol-range", strtol_("99999999999", 0, 10), 0x7FFFFFFF);
    expect("strtol-range-errno", *errno_(), 34);
    expect("strtoul", strtoul_("4294967295", 0, 10), (long)0xFFFFFFFF);
    expect("strtoi64", strtoi64_("-9000000000", 0, 0), -9000000000LL);
    *errno_() = 0;
    expect("strtol-bad-base", strtol_("1", 0, 1), 0);
    expect("strtol-bad-base-errno", *errno_(), 22);
    expect("atoi", atoi_(" 123abc"), 123);
    expect("atof", (long long)(atof_("2.5e2") * 4), 1000);
    char text[] = " wc -l  data ";
    char *a = strtok_(text, " "), *b = strtok_(0, " "), *c = strtok_(0, " "), *d = strtok_(0, " ");
    expect("strtok-1", a && a[0] == 'w' && a[2] == 0, 1);
    expect("strtok-2", b && b[0] == '-' && b[1] == 'l', 1);
    expect("strtok-3", c && c[0] == 'd' && c[4] == 0, 1);
    expect("strtok-end", d == 0, 1);
}

void entry(void) {
    errorinfo();
    wctypes();
    dbcs();
    netpath();
    affinity();
    capi();
    jobs();
    toolhelp();
    wer();
    sids();
    colours();
    msvcrt();
    out(failures ? "t46 step2: failures\n" : "t46 step2: ok\n");
    ExitProcess(failures);
}
