// level: kernel32-only
// link: msimg32 gdi32 sensapi wininet userenv bcryptprimitives advapi32 shell32 wldap32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 46 step 1 (D735 to D737): absent DLLs and the small DLLs.
//
// - Absent DLLs (D735): wldap32.dll is imported statically and never
//   called, so the program loads and the import is a (fail-closed) thunk;
//   normaliz.dll loads with LoadLibrary from System32, where its file
//   exists, and GetProcAddress of a name (IdnToAscii, a function Windows'
//   normaliz exports) or an ordinal in it is NULL with ERROR_PROC_NOT_FOUND
//   or ERROR_INVALID_ORDINAL. (winspool.drv served here until comdlg32's
//   slice 2 made it a guest DLL, D753 §8; iphlpapi until D808 and dsound
//   until D818 made them guest DLLs; opengl32 until D1087 made it Mesa's.)
// - msimg32 (D737): its exports are gdi32's Gdi* functions; AlphaBlend,
//   TransparentBlt and GradientFill draw into a 32-bpp DIB section.
// - sensapi: IsNetworkAlive's arguments and a consistent answer (the
//   host's network is not printed); IsDestinationReachableA/W are
//   ERROR_CALL_NOT_IMPLEMENTED (Learn, Vista and later).
// - wininet: InternetCrackUrlA/W, pointers into the URL, copies, decoding,
//   too-small buffers and the errors.
// - userenv: GetUserProfileDirectoryW with a token and with the
//   current-process pseudo-token, the size query, the errors, and the path
//   against shell32's CSIDL_PROFILE (the conformance environment sets
//   USERPROFILE to C:\work, D41).
// - bcryptprimitives: ProcessPrng fills buffers and returns TRUE.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Many rules are
// minwine's reading (D737's "inferred"), and no native run has been made,
// so there are no goldens.

#include "k32.h"
#include <wininet.h>
#include <sensapi.h>
#include <userenv.h>
#include <shlobj.h>

__declspec(dllimport) unsigned long __cdecl LdapGetLastError(void);
__declspec(dllimport) BOOL WINAPI ProcessPrng(PBYTE, SIZE_T);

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

static int wlen(const WCHAR *s) {
    int n = 0;
    while (s[n])
        n++;
    return n;
}

static int weq(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

/// `n` units of `a` and `b` agree.
static int wneq(const WCHAR *a, const WCHAR *b, int n) {
    for (int i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static int aeq(const char *a, const char *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

static WCHAR lower(WCHAR c) {
    return c >= 'A' && c <= 'Z' ? c + 32 : c;
}

/// Does `s` end with `tail`, ignoring ASCII case?
static int ends_with_ci(const WCHAR *s, const WCHAR *tail) {
    int n = wlen(s), m = wlen(tail);
    if (m > n)
        return 0;
    for (int i = 0; i < m; i++)
        if (lower(s[n - m + i]) != lower(tail[i]))
            return 0;
    return 1;
}

// ------------------------------------------------------------ absent DLLs

static void absent_dlls(void) {
    // The static import is bound (to a thunk) and the module is loaded.
    void *volatile import = (void *)LdapGetLastError;
    expect("absent-static-bound", import != 0, 1);
    expect("absent-static-loaded", GetModuleHandleW(L"wldap32.dll") != 0, 1);
    WCHAR path[MAX_PATH];
    DWORD n = GetModuleFileNameW(GetModuleHandleW(L"wldap32.dll"), path, MAX_PATH);
    expect("absent-static-path", n > 0 && ends_with_ci(path, L"\\System32\\wldap32.dll"), 1);
    expect("absent-static-proc", GetProcAddress(GetModuleHandleW(L"wldap32.dll"), "ldap_initW") == 0, 1);
    expect("absent-static-proc-error", GetLastError(), ERROR_PROC_NOT_FOUND);
    // The file is there, as on Windows.
    expect("absent-file", GetFileAttributesW(L"C:\\Windows\\System32\\normaliz.dll") != INVALID_FILE_ATTRIBUTES, 1);
    HMODULE w = LoadLibraryW(L"normaliz.dll");
    expect("absent-load", w != 0, 1);
    if (!w)
        return;
    n = GetModuleFileNameW(w, path, MAX_PATH);
    expect("absent-load-path", n > 0 && ends_with_ci(path, L"\\System32\\normaliz.dll"), 1);
    SetLastError(0);
    expect("absent-proc-name", GetProcAddress(w, "IdnToAscii") == 0, 1);
    expect("absent-proc-name-error", GetLastError(), ERROR_PROC_NOT_FOUND);
    // The absent image has no export table, so every ordinal misses; no
    // record of Windows' normaliz ordinals is on file, so 1 stands for any.
    SetLastError(0);
    expect("absent-proc-ordinal", GetProcAddress(w, (LPCSTR)1) == 0, 1);
    expect("absent-proc-ordinal-error", GetLastError(), ERROR_INVALID_ORDINAL);
    expect("absent-again", LoadLibraryW(L"NORMALIZ.DLL") == w, 1);
    expect("absent-free", FreeLibrary(w) && FreeLibrary(w), 1);
}

// ------------------------------------------------------------ msimg32

/// A memory DC on an 8x8 32-bpp top-down DIB section filled with `color`
/// (0x00RRGGBB); its bits in `*bits`.
static HDC dib_dc(DWORD color, DWORD **bits) {
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof(bi.bmiHeader);
    bi.bmiHeader.biWidth = 8;
    bi.bmiHeader.biHeight = -8;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    HDC dc = CreateCompatibleDC(0);
    HBITMAP bm = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)bits, 0, 0);
    SelectObject(dc, bm);
    for (int i = 0; i < 64; i++)
        (*bits)[i] = color;
    return dc;
}

static void msimg32(void) {
    HMODULE m = GetModuleHandleW(L"msimg32.dll"), g = GetModuleHandleW(L"gdi32.dll");
    expect("msimg-alpha-is-gdi", GetProcAddress(m, "AlphaBlend") == GetProcAddress(g, "GdiAlphaBlend"), 1);
    expect("msimg-transparent-is-gdi", GetProcAddress(m, "TransparentBlt") == GetProcAddress(g, "GdiTransparentBlt"), 1);
    expect("msimg-gradient-is-gdi", GetProcAddress(m, "GradientFill") == GetProcAddress(g, "GdiGradientFill"), 1);
    expect("msimg-no-vsetddrawflag", GetProcAddress(m, "vSetDdrawflag") == 0, 1);

    DWORD *d, *s;
    HDC dst = dib_dc(0x000000, &d), src = dib_dc(0xFFFFFF, &s);
    for (int y = 0; y < 8; y++)
        for (int x = 0; x < 4; x++)
            s[y * 8 + x] = 0xFF0000;
    expect("transparent-ok", TransparentBlt(dst, 0, 0, 8, 8, src, 0, 0, 8, 8, RGB(255, 255, 255)), 1);
    expect("transparent-drawn", d[3 * 8 + 1] & 0xFFFFFF, 0xFF0000);
    expect("transparent-key-skipped", d[3 * 8 + 6] & 0xFFFFFF, 0x000000);
    expect("transparent-negative", TransparentBlt(dst, 0, 0, -1, 8, src, 0, 0, 8, 8, 0), 0);

    BLENDFUNCTION bf = {AC_SRC_OVER, 0, 255, 0};
    expect("alpha-ok", AlphaBlend(dst, 0, 0, 8, 8, src, 0, 0, 8, 8, bf), 1);
    expect("alpha-copied", d[7] & 0xFFFFFF, 0xFFFFFF);

    for (int i = 0; i < 64; i++)
        d[i] = 0xFFFFFF;
    TRIVERTEX v[3] = {{0, 0, 0, 0, 0, 0}, {8, 8, 0xFF00, 0, 0, 0}, {0, 8, 0, 0, 0xFF00, 0}};
    GRADIENT_RECT r = {0, 1};
    expect("gradient-rect-ok", GradientFill(dst, v, 2, &r, 1, GRADIENT_FILL_RECT_H), 1);
    expect("gradient-rect-left", d[0] & 0xFFFFFF, 0x000000);
    expect("gradient-rect-mid", d[4] & 0xFFFFFF, 0x7F0000);
    expect("gradient-rect-right", d[7] & 0xFFFFFF, 0xDF0000);
    GRADIENT_TRIANGLE t = {0, 1, 2};
    for (int i = 0; i < 64; i++)
        d[i] = 0xFFFFFF;
    expect("gradient-tri-ok", GradientFill(dst, v, 3, &t, 1, GRADIENT_FILL_TRIANGLE), 1);
    expect("gradient-tri-outside", d[0 * 8 + 7] & 0xFFFFFF, 0xFFFFFF);
    expect("gradient-tri-inside-blue", (d[7 * 8 + 0] & 0xFF) > 0xC0, 1);
    SetLastError(0);
    expect("gradient-bad-mode", GradientFill(dst, v, 3, &t, 1, 7), 0);
    expect("gradient-bad-mode-error", GetLastError(), ERROR_INVALID_PARAMETER);
    GRADIENT_TRIANGLE bad = {0, 1, 3};
    expect("gradient-bad-index", GradientFill(dst, v, 3, &bad, 1, GRADIENT_FILL_TRIANGLE), 0);
    expect("gradient-none", GradientFill(dst, v, 3, &t, 0, GRADIENT_FILL_TRIANGLE), 1);
}

// ------------------------------------------------------------ sensapi

static void sensapi(void) {
    SetLastError(0);
    expect("alive-null", IsNetworkAlive(0), 0);
    expect("alive-null-error", GetLastError(), ERROR_INVALID_PARAMETER);
    DWORD flags = 0xdead;
    SetLastError(5);
    BOOL r = IsNetworkAlive(&flags);
    DWORD e = GetLastError();
    // The host's answer is not printed: only that it is consistent.
    expect("alive-consistent", (e == 0 && r == (flags != 0) && (flags & ~3u) == 0) || (e == ERROR_NOT_SUPPORTED && !r), 1);
    SetLastError(0);
    expect("reachable-w", IsDestinationReachableW(L"http://example.com", 0), 0);
    expect("reachable-w-error", GetLastError(), ERROR_CALL_NOT_IMPLEMENTED);
    QOCINFO q = {sizeof q, 7, 7, 7};
    SetLastError(0);
    expect("reachable-a", IsDestinationReachableA("example.com", &q), 0);
    expect("reachable-a-error", GetLastError(), ERROR_CALL_NOT_IMPLEMENTED);
    expect("reachable-a-untouched", q.dwFlags == 7 && q.dwInSpeed == 7, 1);
}

// ------------------------------------------------------------ wininet

static void zero(void *p, int n) {
    for (int i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void wininet(void) {
    static const WCHAR url[] = L"https://user:p%41ss@example.com:8443/dir/a%20b.html?q=1#top";
    URL_COMPONENTSW c;
    zero(&c, sizeof c);
    c.dwStructSize = sizeof c;
    c.dwSchemeLength = c.dwHostNameLength = c.dwUserNameLength = c.dwPasswordLength = 1;
    c.dwUrlPathLength = c.dwExtraInfoLength = 1;
    expect("crack-pointers", InternetCrackUrlW(url, 0, 0, &c), 1);
    expect("crack-scheme", c.lpszScheme == url && c.dwSchemeLength == 5, 1);
    expect("crack-nscheme", c.nScheme, INTERNET_SCHEME_HTTPS);
    expect("crack-user", c.lpszUserName == url + 8 && c.dwUserNameLength == 4, 1);
    expect("crack-password", c.dwPasswordLength, 6);
    expect("crack-host", c.lpszHostName == url + 20 && c.dwHostNameLength == 11, 1);
    expect("crack-port", c.nPort, 8443);
    expect("crack-path", wneq(c.lpszUrlPath, L"/dir/a%20b.html", 15) && c.dwUrlPathLength == 15, 1);
    expect("crack-extra", wneq(c.lpszExtraInfo, L"?q=1#top", 8) && c.dwExtraInfoLength == 8, 1);

    WCHAR host[64], path[64], pass[8];
    zero(&c, sizeof c);
    c.dwStructSize = sizeof c;
    c.lpszHostName = host;
    c.dwHostNameLength = 64;
    c.lpszUrlPath = path;
    c.dwUrlPathLength = 64;
    c.lpszPassword = pass;
    c.dwPasswordLength = 8;
    expect("crack-decode", InternetCrackUrlW(url, 0, ICU_DECODE, &c), 1);
    expect("crack-decode-host", weq(host, L"example.com") && c.dwHostNameLength == 11, 1);
    expect("crack-decode-path", weq(path, L"/dir/a b.html") && c.dwUrlPathLength == 13, 1);
    expect("crack-decode-password", weq(pass, L"pAss"), 1);
    expect("crack-default-port-scheme-null", c.lpszScheme == 0 && c.nPort == 8443, 1);

    zero(&c, sizeof c);
    c.dwStructSize = sizeof c;
    c.lpszHostName = host;
    c.dwHostNameLength = 5;
    SetLastError(0);
    expect("crack-small", InternetCrackUrlW(L"http://example.com/", 0, 0, &c), 0);
    expect("crack-small-error", GetLastError(), ERROR_INSUFFICIENT_BUFFER);
    expect("crack-small-needed", c.dwHostNameLength, 12);
    expect("crack-default-port", c.nPort, INTERNET_DEFAULT_HTTP_PORT);

    zero(&c, sizeof c);
    c.dwStructSize = sizeof c;
    c.dwHostNameLength = 1;
    SetLastError(0);
    expect("crack-no-scheme", InternetCrackUrlW(L"example.com/x", 0, 0, &c), 0);
    expect("crack-no-scheme-error", GetLastError(), ERROR_INTERNET_UNRECOGNIZED_SCHEME);
    expect("crack-bad-port", InternetCrackUrlW(L"http://h:99999/", 0, 0, &c), 0);
    expect("crack-bad-port-error", GetLastError(), ERROR_INTERNET_INVALID_URL);
    expect("crack-length", InternetCrackUrlW(L"http://abc/def", 10, 0, &c), 1);
    expect("crack-length-host", c.dwHostNameLength, 3);
    c.dwStructSize = 8;
    SetLastError(0);
    expect("crack-struct-size", InternetCrackUrlW(L"http://h/", 0, 0, &c), 0);
    expect("crack-struct-size-error", GetLastError(), ERROR_INVALID_PARAMETER);

    URL_COMPONENTSA a;
    char ahost[32];
    zero(&a, sizeof a);
    a.dwStructSize = sizeof a;
    a.lpszHostName = ahost;
    a.dwHostNameLength = sizeof ahost;
    a.dwUrlPathLength = 1;
    expect("crack-a", InternetCrackUrlA("ftp://files.example.org/pub", 0, 0, &a), 1);
    expect("crack-a-host", aeq(ahost, "files.example.org"), 1);
    expect("crack-a-port", a.nPort, INTERNET_DEFAULT_FTP_PORT);
    expect("crack-a-path", a.dwUrlPathLength, 4);
    // InternetOpenW is exported since D835; InternetOpenUrlW is still absent.
    expect("wininet-no-open-url", GetProcAddress(GetModuleHandleW(L"wininet.dll"), "InternetOpenUrlW") == 0, 1);
}

// ------------------------------------------------------------ userenv

static void userenv(void) {
    HANDLE t = 0;
    expect("token-open", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t), 1);
    DWORD n = 0;
    SetLastError(0);
    expect("profile-size-query", GetUserProfileDirectoryW(t, 0, &n), 0);
    expect("profile-size-query-error", GetLastError(), ERROR_INSUFFICIENT_BUFFER);
    WCHAR want[MAX_PATH], got[MAX_PATH];
    expect("profile-shell", SHGetFolderPathW(0, CSIDL_PROFILE, 0, 0, want), S_OK);
    expect("profile-size", n, wlen(want) + 1);
    DWORD k = MAX_PATH;
    expect("profile", GetUserProfileDirectoryW(t, got, &k), 1);
    expect("profile-is-shells", weq(got, want), 1);
    expect("profile-written", k, n);
    DWORD small = n - 1;
    SetLastError(0);
    expect("profile-small", GetUserProfileDirectoryW(t, got, &small), 0);
    expect("profile-small-needed", small, n);
    k = MAX_PATH;
    expect("profile-pseudo", GetUserProfileDirectoryW((HANDLE)(LONG_PTR)-4, got, &k), 1);
    expect("profile-pseudo-same", weq(got, want), 1);
    SetLastError(0);
    expect("profile-null-token", GetUserProfileDirectoryW(0, got, &k), 0);
    expect("profile-null-token-error", GetLastError(), ERROR_INVALID_HANDLE);
    expect("profile-null-size", GetUserProfileDirectoryW(t, got, 0), 0);
    expect("profile-null-size-error", GetLastError(), ERROR_INVALID_PARAMETER);
    HANDLE ev = CreateEventW(0, 0, 0, 0);
    k = MAX_PATH;
    expect("profile-not-a-token", GetUserProfileDirectoryW(ev, got, &k), 0);
    expect("profile-not-a-token-error", GetLastError(), ERROR_INVALID_HANDLE);
    CloseHandle(ev);
    CloseHandle(t);
}

// ------------------------------------------------------------ ProcessPrng

static void prng(void) {
    unsigned char a[64], b[64];
    zero(a, 64);
    zero(b, 64);
    expect("prng-zero", ProcessPrng(a, 0), 1);
    expect("prng-a", ProcessPrng(a, 64), 1);
    expect("prng-b", ProcessPrng(b, 64), 1);
    int nonzero = 0, same = 1;
    for (int i = 0; i < 64; i++) {
        nonzero |= a[i];
        same &= a[i] == b[i];
    }
    expect("prng-filled", nonzero != 0, 1);
    expect("prng-differs", same, 0);
}

void entry(void) {
    absent_dlls();
    msimg32();
    sensapi();
    wininet();
    userenv();
    prng();
    out(failures ? "t46 dlls: failures\n" : "t46 dlls: ok\n");
    ExitProcess(failures);
}
