// level: crt
// link: advapi32
//
// M11, D1305: the computer's names. A change is for the next start: the program
// plays that start by removing the volatile key of the names in use, which
// a restart takes away, and only where that key was not there before it (it
// always is on Windows). It puts the names back. What says "the run" is native
// run 52106714478's (D1416); the names after a start and the other names were
// not reached there.
#include "m11_b_p07.h"

#define SET L"SYSTEM\\CurrentControlSet\\"
#define NEXT SET L"Control\\ComputerName\\ComputerName"
#define ACTIVE SET L"Control\\ComputerName\\ActiveComputerName"
#define TCPIP SET L"Services\\Tcpip\\Parameters"
#define DNSCACHE SET L"Services\\Dnscache\\Parameters"

typedef DWORD(WINAPI *Alt)(LPCWSTR, ULONG);
typedef DWORD(WINAPI *AltA)(LPCSTR, ULONG);
typedef DWORD(WINAPI *Enum)(int, ULONG, LPWSTR, LPDWORD);
typedef DWORD(WINAPI *EnumA)(int, ULONG, LPSTR, LPDWORD);
typedef BOOL(WINAPI *Dns)(LPCWSTR, LPWSTR, LPDWORD);
typedef BOOL(WINAPI *Set2)(COMPUTER_NAME_FORMAT, DWORD, LPCWSTR);

// The values the program changes, as they were.
static struct {
    const wchar_t *key, *name;
    BYTE data[2048];
    DWORD type, size;
    LSTATUS was;
} kept[] = {{NEXT, L"ComputerName"}, {TCPIP, L"NV Hostname"}, {TCPIP, L"NV Domain"}, {DNSCACHE, L"AlternateComputerNames"}};
static int had_active;

static void keep(void) {
    HKEY k;
    had_active = !RegOpenKeyExW(HKEY_LOCAL_MACHINE, ACTIVE, 0, KEY_READ, &k);
    if (had_active) RegCloseKey(k);
    for (int i = 0; i < 4; i++) {
        kept[i].size = sizeof kept[i].data;
        kept[i].was = RegGetValueW(HKEY_LOCAL_MACHINE, kept[i].key, kept[i].name, RRF_RT_ANY, &kept[i].type, kept[i].data,
                                   &kept[i].size);
    }
}
static void restart(void) {
    if (!had_active) RegDeleteKeyW(HKEY_LOCAL_MACHINE, ACTIVE);
}
static void put_back(void) {
    for (int i = 0; i < 4; i++) {
        if (!kept[i].was)
            RegSetKeyValueW(HKEY_LOCAL_MACHINE, kept[i].key, kept[i].name, kept[i].type, kept[i].data, kept[i].size);
        else RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, kept[i].key, kept[i].name);
    }
    restart();
}

// The name of a format, "?" when the call fails.
static const wchar_t *ex(int format) {
    static wchar_t turn[4][300];
    static int at;
    wchar_t *b = turn[at++ & 3];
    DWORD n = 300;
    if (!GetComputerNameExW((COMPUTER_NAME_FORMAT)format, b, &n) || n != wcslen(b)) wcscpy(b, L"?");
    return b;
}
static const wchar_t *next(const wchar_t *key, const wchar_t *value) {
    static wchar_t b[300];
    DWORD n = sizeof b;
    if (RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_SZ, NULL, b, &n)) wcscpy(b, L"?");
    return b;
}
#define IS(got, want) check(#got " is " #want, !wcscmp(got, want))

static void reads(void) {
    wchar_t w[300], other[300];
    char a[300];
    DWORD n = 300, m;
    DOES(GetComputerNameW(w, &n));
    SAME(n, wcslen(w));
    DWORD len = n;
    check("it is at most 15 characters", len >= 1 && len <= MAX_COMPUTERNAME_LENGTH);
    n = 300;
    DOES(GetComputerNameA(a, &n));
    SAME(n, strlen(a));
    n = len;
    FAILS(GetComputerNameW(other, &n), ERROR_BUFFER_OVERFLOW);
    SAME(n, len + 1);
    n = 1;
    FAILS(GetComputerNameA(a, &n), ERROR_BUFFER_OVERFLOW);
    SAME(n, len + 1);
    n = len + 1;
    DOES(GetComputerNameW(other, &n));
    check("the same name", n == len && !wcscmp(w, other));
    IS(ex(ComputerNameNetBIOS), w);
    IS(ex(ComputerNamePhysicalNetBIOS), w);
    for (int f = 0; f < ComputerNameMax; f++) {
        n = 300;
        int got = GetComputerNameExW((COMPUTER_NAME_FORMAT)f, w, &n);
        check("each format has a name", got && n == wcslen(w));
        m = 0;
        SetLastError(0);
        got = GetComputerNameExW((COMPUTER_NAME_FORMAT)f, NULL, &m);
        // The run had no domain, and more than this for the full name.
        check("its size with the NUL", !got && GetLastError() == ERROR_MORE_DATA &&
                                           (f % 4 == ComputerNameDnsFullyQualified ? m > n : m == n + 1));
        m = 0;
        got = GetComputerNameExA((COMPUTER_NAME_FORMAT)f, NULL, &m);
        check("its size in bytes", !got && GetLastError() == ERROR_MORE_DATA && m == n + 1);
        m = 300;
        check("its ANSI form", GetComputerNameExA((COMPUTER_NAME_FORMAT)f, a, &m) && m == n && strlen(a) == n);
        // The run's.
        m = 60;
        FAILS(GetComputerNameExW((COMPUTER_NAME_FORMAT)f, NULL, &m), ERROR_INVALID_PARAMETER);
        FAILS(GetComputerNameExA((COMPUTER_NAME_FORMAT)f, NULL, &m), ERROR_INVALID_PARAMETER);
        SAME(m, 60);
        FAILS(GetComputerNameExW((COMPUTER_NAME_FORMAT)f, w, NULL), ERROR_INVALID_PARAMETER);
        FAILS(GetComputerNameExA((COMPUTER_NAME_FORMAT)f, a, NULL), ERROR_INVALID_PARAMETER);
    }
    n = 300;
    FAILS(GetComputerNameExW(ComputerNameMax, w, &n), ERROR_INVALID_PARAMETER);
    FAILS(GetComputerNameExA((COMPUTER_NAME_FORMAT)-1, a, &n), ERROR_INVALID_PARAMETER);
}

static void sets(void) {
    wchar_t before_w[300], host[300], domain[300];
    PROC(Set2, SetComputerNameEx2W);
    wcscpy(before_w, ex(0));
    wcscpy(host, ex(1));
    wcscpy(domain, ex(2));
    // What is no name, and what no format takes.
    FAILS(SetComputerNameW(L"sixteen-letters-"), ERROR_INVALID_PARAMETER);
    FAILS(SetComputerNameA("a/b"), ERROR_INVALID_PARAMETER);
    for (const wchar_t *c = L"\"/\\[]:|<>+=;,?\t"; *c; c++) {
        wchar_t name[] = {L'a', *c, L'b', 0};
        int bad = 0;
        for (int f = ComputerNamePhysicalNetBIOS; f <= ComputerNamePhysicalDnsDomain; f++)
            bad += !SetComputerNameExW((COMPUTER_NAME_FORMAT)f, name);
        check("a character no name may have", bad == 3);
    }
    observe("the error of such a name", (SetComputerNameExW(ComputerNamePhysicalDnsHostname, L"a:b"), GetLastError()));
    check("a leading space", !SetComputerNameExW(ComputerNamePhysicalDnsHostname, L" a"));
    check("a trailing space", !SetComputerNameExW(ComputerNamePhysicalDnsHostname, L"a "));
    check("16 characters of NetBIOS", !SetComputerNameExW(ComputerNamePhysicalNetBIOS, L"sixteen-letters-"));
    check("a full name is no host", !SetComputerNameExW(ComputerNamePhysicalDnsHostname, L"a.b"));
    for (int f = 0; f <= ComputerNameMax; f++) {
        if (f >= ComputerNamePhysicalNetBIOS && f <= ComputerNamePhysicalDnsDomain) continue;
        check("a format that cannot be set", !SetComputerNameExW((COMPUTER_NAME_FORMAT)f, L"lathe"));
        check("nor in ANSI", !SetComputerNameExA((COMPUTER_NAME_FORMAT)f, "lathe"));
    }
    check("a flag nobody knows", !p_SetComputerNameEx2W(ComputerNamePhysicalDnsHostname, 0x80, L"lathe"));
    // Its meaning is not documented.
    if (!had_active) FAILS(p_SetComputerNameEx2W(ComputerNamePhysicalDnsHostname, 1, L"lathe"), ERROR_NOT_SUPPORTED);
    IS(ex(0), before_w);
    // More than Learn's standard set (the run).
    DOES(SetComputerNameW(L"two words"));
    DOES(SetComputerNameW(L"a*b"));
    DOES(SetComputerNameW(L"a\x3b1"));

    // A host name, its NetBIOS name and a suffix: for the next start.
    DOES(SetComputerNameExW(ComputerNamePhysicalDnsHostname, L"lathe-in-the-old-shop"));
    IS(next(TCPIP, L"NV Hostname"), L"lathe-in-the-old-shop");
    IS(next(NEXT, L"ComputerName"), L"LATHE-IN-THE-OL");
    DOES(SetComputerNameExA(ComputerNamePhysicalDnsDomain, "shop.test"));
    IS(next(TCPIP, L"NV Domain"), L"shop.test");
    IS(ex(0), before_w);
    IS(ex(1), host);
    IS(ex(2), domain);
    if (!had_active) {
        restart();
        IS(ex(0), L"LATHE-IN-THE-OL");
        IS(ex(1), L"lathe-in-the-old-shop");
        IS(ex(2), L"shop.test");
        IS(ex(3), L"lathe-in-the-old-shop.shop.test");
        IS(ex(5), L"lathe-in-the-old-shop");
        IS(ex(7), L"lathe-in-the-old-shop.shop.test");
        // The names in use are kept once, at the first change.
        DOES(SetComputerNameW(L"PLANER"));
        DOES(SetComputerNameA("SANDER"));
        IS(ex(0), L"LATHE-IN-THE-OL");
        restart();
        IS(ex(0), L"SANDER");
        IS(ex(1), L"lathe-in-the-old-shop");
        DOES(SetComputerNameExW(ComputerNamePhysicalNetBIOS, L"BENCH"));
        DOES(p_SetComputerNameEx2W(ComputerNamePhysicalDnsHostname, 0, L"saw"));
        DOES(SetComputerNameExW(ComputerNamePhysicalDnsDomain, L""));
        restart();
        IS(ex(0), L"SAW");
        IS(ex(3), L"saw");
        // What another program left there is not trusted.
        wchar_t junk[600];
        for (int i = 0; i < 600; i++) junk[i] = L'x';
        RegSetKeyValueW(HKEY_LOCAL_MACHINE, TCPIP, L"NV Domain", REG_SZ, junk, sizeof junk);
        RegSetKeyValueW(HKEY_LOCAL_MACHINE, NEXT, L"ComputerName", REG_DWORD, junk, 4);
        check("a domain too long, a name of another type", !*ex(2) && wcslen(ex(0)) <= MAX_COMPUTERNAME_LENGTH);
        RegSetKeyValueW(HKEY_LOCAL_MACHINE, TCPIP, L"NV Domain", REG_SZ, L"shop", 6); // no NUL
        IS(ex(2), L"sho");
    }
}

// The strings of a list with `|` between them.
static const char *listed(const wchar_t *b, DWORD n) {
    static char out[600];
    char *to = out;
    for (DWORD i = 0; i < n && b[i];) {
        if (to != out) *to++ = '|';
        while (b[i]) *to++ = (char)b[i++];
        i++;
    }
    *to = 0;
    return out;
}

static void others(void) {
    wchar_t w[600];
    char a[600];
    DWORD n;
    PROC(Alt, AddLocalAlternateComputerNameW);
    PROC(AltA, AddLocalAlternateComputerNameA);
    PROC(Alt, RemoveLocalAlternateComputerNameW);
    PROC(AltA, RemoveLocalAlternateComputerNameA);
    PROC(Alt, SetLocalPrimaryComputerNameW);
    PROC(AltA, SetLocalPrimaryComputerNameA);
    PROC(Enum, EnumerateLocalComputerNamesW);
    PROC(EnumA, EnumerateLocalComputerNamesA);
    if (had_active) return; // Undocumented on Windows: only what minwine does is known.
    SAME(p_AddLocalAlternateComputerNameW(L"a..b", 0), ERROR_INVALID_PARAMETER);
    SAME(p_AddLocalAlternateComputerNameW(L"", 0), ERROR_INVALID_PARAMETER);
    SAME(p_AddLocalAlternateComputerNameW(L"mill.shop.test", 1), ERROR_INVALID_PARAMETER);
    SAME(p_AddLocalAlternateComputerNameA("a:b", 0), ERROR_INVALID_PARAMETER);
    n = 600;
    SAME(p_EnumerateLocalComputerNamesW(1, 0, w, &n), 0);
    check("no other names", !*listed(w, n));
    SAME(p_AddLocalAlternateComputerNameW(L"mill.shop.test", 0), 0);
    SAME(p_AddLocalAlternateComputerNameA("drill.shop.test", 0), 0);
    SAME(p_AddLocalAlternateComputerNameW(L"MILL.shop.test", 0), 0);
    n = 600;
    SAME(p_EnumerateLocalComputerNamesW(1, 0, w, &n), 0);
    SAME(n, 15 + 16 + 1);
    check("two other names", !strcmp(listed(w, n), "mill.shop.test|drill.shop.test"));
    n = 31;
    SAME(p_EnumerateLocalComputerNamesW(1, 0, w, &n), ERROR_MORE_DATA);
    SAME(n, 32);
    SAME(p_EnumerateLocalComputerNamesA(1, 0, NULL, &n), ERROR_MORE_DATA);
    SAME(n, 32);
    SAME(p_EnumerateLocalComputerNamesA(1, 0, a, &n), 0);
    check("in ANSI", !memcmp(a, "mill.shop.test\0drill.shop.test\0", 32));
    SAME(p_EnumerateLocalComputerNamesW(3, 0, w, &n), ERROR_INVALID_PARAMETER);
    SAME(p_EnumerateLocalComputerNamesW(0, 1, w, &n), ERROR_INVALID_PARAMETER);

    DOES(SetComputerNameExW(ComputerNamePhysicalDnsHostname, L"saw"));
    DOES(SetComputerNameExW(ComputerNamePhysicalDnsDomain, L"old.test"));
    SAME(p_SetLocalPrimaryComputerNameW(L"nobody.shop.test", 0), ERROR_NOT_FOUND);
    SAME(p_SetLocalPrimaryComputerNameA("drill.shop.test", 0), 0);
    n = 600;
    SAME(p_EnumerateLocalComputerNamesW(2, 0, w, &n), 0);
    check("the old name is another now", !strcmp(listed(w, n), "drill.shop.test|mill.shop.test|saw.old.test"));
    IS(next(TCPIP, L"NV Domain"), L"shop.test");
    IS(next(NEXT, L"ComputerName"), L"DRILL");
    SAME(p_RemoveLocalAlternateComputerNameW(L"Mill.Shop.Test", 0), 0);
    SAME(p_RemoveLocalAlternateComputerNameW(L"mill.shop.test", 0), ERROR_NOT_FOUND);
    SAME(p_RemoveLocalAlternateComputerNameA("saw.old.test", 0), 0);
    n = 600;
    SAME(p_EnumerateLocalComputerNamesW(2, 0, w, &n), 0);
    check("one name", !strcmp(listed(w, n), "drill.shop.test"));
}

static void dns(void) {
    wchar_t w[32];
    char a[32];
    DWORD n = 32;
    PROC(Dns, DnsHostnameToComputerNameExW);
    DOES(DnsHostnameToComputerNameW(L"planing-mill-in-the-yard.shop.test", w, &n));
    check("15 characters of the first label", n == 15 && !_wcsicmp(w, L"planing-mill-in"));
    n = 32;
    DOES(DnsHostnameToComputerNameA("lathe.shop.test", a, &n));
    check("a short label", n == 5 && !_stricmp(a, "lathe"));
    n = 32;
    DOES(p_DnsHostnameToComputerNameExW(L"lathe", w, &n));
    check("a host name alone", n == 5 && !_wcsicmp(w, L"lathe"));
    n = 5;
    FAILS(DnsHostnameToComputerNameW(L"lathe.shop.test", w, &n), ERROR_MORE_DATA);
    SAME(n, 5);
    n = 2;
    FAILS(DnsHostnameToComputerNameA("lathe.shop.test", a, &n), ERROR_MORE_DATA);
    SAME(n, 2); // only the wide one tells it (the run)
    n = 6;
    DOES(DnsHostnameToComputerNameA("lathe.shop.test", a, &n));
    n = 32;
    check("no label", !DnsHostnameToComputerNameW(L".test", w, &n));
    observe("its error", GetLastError());
    // The run's m11_waves_open_probe [names].
    static const struct { const wchar_t *host, *name; } all[] = {
        {L"abc.", L"ABC"}, {L"x y", L"X Y"}, {L" abc", L" ABC"}, {L"abc ", L"ABC "}, {L"-", L"-"}, {L"a*b", L"A*B"},
        {L"a:b", L"A:B"}, {L"\xe4", L"\xc4"}, {L"\x3b1", L"\x3b1"}, {L"\xdf", L"\xdf"}, {L"", NULL}, {L".", NULL},
        {L"\x3042", NULL}, {NULL, NULL}};
    for (int i = 0; i < 14; i++) {
        n = 32;
        SetLastError(0);
        BOOL ok = DnsHostnameToComputerNameW(all[i].host, w, &n);
        check("the run's names", all[i].name ? ok && n == wcslen(all[i].name) && !wcscmp(w, all[i].name)
                                             : !ok && GetLastError() == 1210 /* ERROR_INVALID_COMPUTERNAME */ && n == 32);
    }
    n = 0;
    FAILS(DnsHostnameToComputerNameW(L"abc", NULL, &n), ERROR_MORE_DATA);
    SAME(n, 3);
}

static void pipes(void) {
    wchar_t w[300], name[64];
    char a[300];
    swprintf(name, 64, L"\\\\.\\pipe\\m11-b-p07-names-%lu", GetCurrentProcessId());
    HANDLE server = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX, 0, 1, 64, 64, 0, NULL);
    check("a pipe without a client", !GetNamedPipeClientComputerNameW(server, w, sizeof w));
    HANDLE client = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    ConnectNamedPipe(server, NULL);
    FAILS(GetNamedPipeClientComputerNameW(server, w, sizeof w), ERROR_PIPE_LOCAL);
    FAILS(GetNamedPipeClientComputerNameA(server, a, sizeof a), ERROR_PIPE_LOCAL);
    FAILS(GetNamedPipeClientComputerNameW(NULL, w, sizeof w), ERROR_INVALID_HANDLE);
    CloseHandle(client);
    CloseHandle(server);
}

int main(void) {
    enter(L"names");
    keep();
    undo = put_back;
    reads();
    sets();
    put_back();
    others();
    put_back();
    dns();
    pipes();
    return leave();
}
