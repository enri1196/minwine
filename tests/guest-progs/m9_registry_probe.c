// level: kernel32-only
// link: advapi32 ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 19: an observation-only probe of the registry on native Windows.
// It makes no verdict and has no golden: every line is
// "observe <name> <value...>". A Reg* call's value is its LSTATUS, an Nt*
// call's its NTSTATUS in hex. Names print as ASCII with \uXXXX for other
// units. Families:
// - env: elevation and the user SID's shape;
// - layout: HKLM and HKU roots, CurrentVersion, ProfileList, Select,
//   CurrentControlSet and HKCU\Software\Classes as links, key names;
// - order: case folding (dispositions of names that differ in case),
//   subkey enumeration order, value order after replace and delete, the
//   spelling kept;
// - lastwrite: which changes move a key's and its parent's last write time;
// - limits: name lengths, empty components, depth, data sizes;
// - volatile: volatile keys and their children;
// - deleted: a handle to a deleted key, deleting a key with subkeys;
// - access: granted access per requested mask, calls through narrow handles;
// - buffers: ERROR_MORE_DATA sizes and what is written, the NT
//   information classes' statuses and result lengths, RegQueryInfoKey;
// - ansi: the A functions' sizes and conversions;
// - default: the unnamed value and the old Win 3.1 functions;
// - predef: HKCR merging and where its writes land, predefined handles,
//   RegOverridePredefKey, RegOpenCurrentUser, RegConnectRegistry;
// - wow64: KEY_WOW64_32KEY and KEY_WOW64_64KEY;
// - notify: RegNotifyChangeKeyValue and NtNotifyChangeKey (filters,
//   subtree, one shot, close, the IOSB);
// - nt: NtCreateKey/NtOpenKey paths and options, NtRenameKey,
//   NtSetInformationKey, NtQueryMultipleValueKey, NtQueryObject;
// - tree: RegCopyTree, RegDeleteTree, RegSetKeyValue, RegDeleteKeyValue,
//   RegGetValue, RegQueryMultipleValues;
// - security: a new key's descriptor, RegSetKeySecurity;
// - hive: RegSaveKey(Ex) in each format with hex dumps of the files,
//   RegLoadAppKey, RegLoadKey/RegUnLoadKey, RegRestoreKey, RegReplaceKey,
//   NtCompactKeys, NtCompressKey, privileges;
// - misc: transacted functions, reflection, the predefined cache;
// - connect: RegConnectRegistry with this machine's own name.
// r2 (run 43700954994 hung in the kernel past run.ps1's kill and left no
// output): every family runs in its own thread, at most 60 s, after a
// "begin" line, and the probe stops at the first family that does not end;
// no 100 MiB value; the own-name RegConnectRegistry cases are last.
// Every key it makes is under HKCU\Software\mwprobe-<pid> or
// HKLM\SOFTWARE\mwprobe-<pid> and removed at the end. The probe exits 0.

#include "k32.h"
#include <winternl.h>
#include <sddl.h>

typedef LONG NTSTATUS_;

NTSTATUS NTAPI NtCreateKey(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, ULONG, PUNICODE_STRING, ULONG, PULONG);
NTSTATUS NTAPI NtOpenKey(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES);
NTSTATUS NTAPI NtOpenKeyEx(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES, ULONG);
NTSTATUS NTAPI NtQueryKey(HANDLE, ULONG, PVOID, ULONG, PULONG);
NTSTATUS NTAPI NtEnumerateKey(HANDLE, ULONG, ULONG, PVOID, ULONG, PULONG);
NTSTATUS NTAPI NtEnumerateValueKey(HANDLE, ULONG, ULONG, PVOID, ULONG, PULONG);
NTSTATUS NTAPI NtQueryValueKey(HANDLE, PUNICODE_STRING, ULONG, PVOID, ULONG, PULONG);
NTSTATUS NTAPI NtSetValueKey(HANDLE, PUNICODE_STRING, ULONG, ULONG, PVOID, ULONG);
NTSTATUS NTAPI NtDeleteKey(HANDLE);
NTSTATUS NTAPI NtDeleteValueKey(HANDLE, PUNICODE_STRING);
NTSTATUS NTAPI NtFlushKey(HANDLE);
NTSTATUS NTAPI NtNotifyChangeKey(HANDLE, HANDLE, PVOID, PVOID, PIO_STATUS_BLOCK, ULONG, BOOLEAN, PVOID, ULONG, BOOLEAN);
// Resolved at run time, so the probe also runs where they are missing.
typedef NTSTATUS(NTAPI *compact_fn)(ULONG, HANDLE *);
typedef NTSTATUS(NTAPI *compress_fn)(HANDLE);
typedef NTSTATUS(NTAPI *open_subkeys_fn)(POBJECT_ATTRIBUTES, PULONG);
static compact_fn NtCompactKeys_;
static compress_fn NtCompressKey_;
static open_subkeys_fn NtQueryOpenSubKeys_;
static NTSTATUS NtCompactKeys(ULONG n, HANDLE *h) { return NtCompactKeys_ ? NtCompactKeys_(n, h) : (NTSTATUS)0xC0000002; }
static NTSTATUS NtCompressKey(HANDLE h) { return NtCompressKey_ ? NtCompressKey_(h) : (NTSTATUS)0xC0000002; }
static NTSTATUS NtQueryOpenSubKeys(POBJECT_ATTRIBUTES o, PULONG c) {
    return NtQueryOpenSubKeys_ ? NtQueryOpenSubKeys_(o, c) : (NTSTATUS)0xC0000002;
}

#define REG_OPTION_OPEN_LINK_ 0x8
#define OBJ_CI 0x40

static WCHAR tmpdir[MAX_PATH];
static WCHAR probe_name[64];   // mwprobe-<pid>
static HKEY cu_root, lm_root;  // HKCU\Software\<probe>, HKLM\SOFTWARE\<probe>
static unsigned char big[1 << 17];
static unsigned char buf2[1 << 16];
static WCHAR wbuf[20000];
static WCHAR wbuf2[20000];
static char abuf[4096];

// ------------------------------------------------------------ output

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void fill(void *p, unsigned n, unsigned char v) {
    for (unsigned i = 0; i < n; i++)
        ((unsigned char *)p)[i] = v;
}

static void head(const char *a, const char *b) {
    out("observe ");
    out(a);
    if (b && *b) {
        out("-");
        out(b);
    }
    out(" ");
}

static void obs(const char *a, const char *b, long long v) {
    head(a, b);
    dec(v);
    out("\n");
}

static void obs_hex(const char *a, const char *b, unsigned long long v) {
    head(a, b);
    hex(v);
    out("\n");
}

static void obs2(const char *a, const char *b, long long v, long long w) {
    head(a, b);
    dec(v);
    out(" ");
    dec(w);
    out("\n");
}

static void put_hexbytes(const unsigned char *p, unsigned n) {
    static const char d[] = "0123456789abcdef";
    char t[2];
    for (unsigned i = 0; i < n; i++) {
        t[0] = d[p[i] >> 4];
        t[1] = d[p[i] & 15];
        out_n(t, 2);
    }
}

static unsigned long long fnv(const unsigned char *p, unsigned n) {
    unsigned long long h = 0xcbf29ce484222325ull;
    for (unsigned i = 0; i < n; i++) {
        h ^= p[i];
        h *= 0x100000001b3ull;
    }
    return h;
}

/// Bytes: hex if short, else "len=<n> fnv=<hash>".
static void put_bytes(const unsigned char *p, unsigned n) {
    if (n <= 96) {
        if (n == 0)
            out("-");
        put_hexbytes(p, n);
    } else {
        out("len=");
        dec(n);
        out(" fnv=");
        hex(fnv(p, n));
    }
}

static void obs_bytes(const char *a, const char *b, const void *p, unsigned n) {
    head(a, b);
    put_bytes((const unsigned char *)p, n);
    out("\n");
}

/// A name of `n` units: ASCII as is, other units as \uXXXX.
static void put_name(const WCHAR *s, unsigned n) {
    static const char d[] = "0123456789abcdef";
    if (n == 0)
        out("(empty)");
    for (unsigned i = 0; i < n; i++) {
        WCHAR c = s[i];
        if (c > 0x20 && c < 0x7f && c != '\\') {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            char t[6] = {'\\', 'u', d[(c >> 12) & 15], d[(c >> 8) & 15], d[(c >> 4) & 15], d[c & 15]};
            out_n(t, 6);
        }
    }
}

static unsigned wlen(const WCHAR *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static void obs_name(const char *a, const char *b, const WCHAR *s, unsigned n) {
    head(a, b);
    put_name(s, n);
    out("\n");
}

static WCHAR *wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static WCHAR *wnum(WCHAR *d, unsigned long long v) {
    WCHAR t[24];
    int n = 0;
    do {
        t[n++] = (WCHAR)(L'0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        *d++ = t[--n];
    *d = 0;
    return d;
}

static void us(UNICODE_STRING *u, const WCHAR *s) {
    unsigned n = wlen(s);
    u->Buffer = (PWSTR)s;
    u->Length = (USHORT)(2 * n);
    u->MaximumLength = (USHORT)(2 * n + 2);
}

static void oa(OBJECT_ATTRIBUTES *o, HANDLE root, UNICODE_STRING *name, ULONG attrs) {
    zero(o, sizeof *o);
    o->Length = sizeof *o;
    o->RootDirectory = root;
    o->ObjectName = name;
    o->Attributes = attrs;
}

// ------------------------------------------------------------ helpers

static HKEY mk(HKEY parent, const WCHAR *name) {
    HKEY k = 0;
    LONG r = RegCreateKeyExW(parent, name, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0);
    return r == 0 ? k : 0;
}

static void close_key(HKEY k) {
    if (k)
        RegCloseKey(k);
}

static void set_sz(HKEY k, const WCHAR *name, const WCHAR *v) {
    RegSetValueExW(k, name, 0, REG_SZ, (const BYTE *)v, 2 * (wlen(v) + 1));
}

static void set_dw(HKEY k, const WCHAR *name, DWORD v) {
    RegSetValueExW(k, name, 0, REG_DWORD, (const BYTE *)&v, 4);
}

/// The subkey names of `k` in enumeration order on one line.
static void obs_subkeys(const char *a, const char *b, HKEY k) {
    head(a, b);
    for (DWORD i = 0;; i++) {
        DWORD n = 512;
        LONG r = RegEnumKeyExW(k, i, wbuf, &n, 0, 0, 0, 0);
        if (r != 0) {
            out("end=");
            dec(r);
            break;
        }
        put_name(wbuf, n);
        out(" ");
    }
    out("\n");
}

/// The values of `k` in enumeration order: name:type:size, one line.
static void obs_values(const char *a, const char *b, HKEY k, int data) {
    head(a, b);
    for (DWORD i = 0;; i++) {
        DWORD n = 16384, t = 0, sz = sizeof big;
        LONG r = RegEnumValueW(k, i, wbuf, &n, 0, &t, big, &sz);
        if (r != 0) {
            out("end=");
            dec(r);
            break;
        }
        put_name(wbuf, n);
        out(":");
        dec(t);
        out(":");
        dec(sz);
        if (data) {
            out(":");
            put_bytes(big, sz);
        }
        out(" ");
    }
    out("\n");
}

static void obs_value(const char *a, const char *b, HKEY k, const WCHAR *name) {
    DWORD t = 0, sz = sizeof big;
    LONG r = RegQueryValueExW(k, name, 0, &t, big, &sz);
    head(a, b);
    dec(r);
    if (r == 0) {
        out(" type=");
        dec(t);
        out(" data=");
        put_bytes(big, sz);
    }
    out("\n");
}

static FILETIME last_write(HKEY k) {
    FILETIME ft;
    zero(&ft, sizeof ft);
    RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &ft);
    return ft;
}

static int ft_eq(FILETIME a, FILETIME b) {
    return a.dwLowDateTime == b.dwLowDateTime && a.dwHighDateTime == b.dwHighDateTime;
}

/// The key's full NT name (KeyNameInformation).
static void obs_key_name(const char *a, const char *b, HANDLE k) {
    ULONG len = 0;
    NTSTATUS s = NtQueryKey(k, 3, buf2, sizeof buf2, &len);
    head(a, b);
    hex((unsigned)s);
    if (s == 0) {
        ULONG n = *(ULONG *)buf2;
        out(" ");
        put_name((WCHAR *)(buf2 + 4), n / 2);
    }
    out("\n");
}

static ACCESS_MASK granted(HANDLE h) {
    ULONG len = 0;
    zero(buf2, 64);
    if (NtQueryObject(h, ObjectBasicInformation, buf2, 56, &len) != 0)
        return 0xFFFFFFFF;
    return *(ULONG *)(buf2 + 4);
}

static int enable_privilege(const WCHAR *name) {
    HANDLE tok;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &tok))
        return (int)GetLastError();
    TOKEN_PRIVILEGES tp;
    tp.PrivilegeCount = 1;
    tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    int r = 0;
    if (!LookupPrivilegeValueW(0, name, &tp.Privileges[0].Luid))
        r = (int)GetLastError();
    else if (!AdjustTokenPrivileges(tok, FALSE, &tp, sizeof tp, 0, 0))
        r = (int)GetLastError();
    else
        r = (int)GetLastError();
    CloseHandle(tok);
    return r;
}

// ------------------------------------------------------------ env

static WCHAR user_sid[256];

static void env_family(void) {
    HANDLE tok;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok)) {
        TOKEN_ELEVATION e;
        DWORD n = 0;
        if (GetTokenInformation(tok, TokenElevation, &e, sizeof e, &n))
            obs("env", "elevated", e.TokenIsElevated);
        if (GetTokenInformation(tok, TokenUser, big, sizeof big, &n)) {
            LPWSTR s = 0;
            PSID sid = ((TOKEN_USER *)big)->User.Sid;
            if (ConvertSidToStringSidW(sid, &s)) {
                wput(user_sid, s);
                LocalFree(s);
            }
            obs("env", "sid-subauthorities", *GetSidSubAuthorityCount(sid));
            obs("env", "sid-rid", *GetSidSubAuthority(sid, *GetSidSubAuthorityCount(sid) - 1));
            obs("env", "sid-is-s-1-5-21", user_sid[0] == 'S' && user_sid[6] == '2' && user_sid[7] == '1');
        }
        CloseHandle(tok);
    }
    OSVERSIONINFOEXW v;
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = sizeof v;
    typedef LONG(NTAPI * rgv)(OSVERSIONINFOEXW *);
    rgv f = (rgv)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "RtlGetVersion");
    if (f && f(&v) == 0) {
        obs("env", "build", v.dwBuildNumber);
        obs("env", "product-type", v.wProductType);
    }
}

// ------------------------------------------------------------ layout

static void layout_values(const char *label, HKEY root, const WCHAR *path) {
    HKEY k;
    LONG r = RegOpenKeyExW(root, path, 0, KEY_READ, &k);
    obs("layout-open", label, r);
    if (r == 0) {
        obs_values("layout-values", label, k, 1);
        obs_subkeys("layout-subkeys", label, k);
        RegCloseKey(k);
    }
}

static void layout_link(const char *label, HKEY root, const WCHAR *path) {
    HKEY k;
    LONG r = RegOpenKeyExW(root, path, REG_OPTION_OPEN_LINK_, KEY_QUERY_VALUE, &k);
    obs("layout-link-open", label, r);
    if (r == 0) {
        DWORD t = 0, sz = sizeof big;
        r = RegQueryValueExW(k, L"SymbolicLinkValue", 0, &t, big, &sz);
        head("layout-link-value", label);
        dec(r);
        out(" type=");
        dec(t);
        out(" size=");
        dec(sz);
        out(" ");
        if (r == 0)
            put_name((WCHAR *)big, sz / 2);
        out("\n");
        DWORD sk = 0, vals = 0;
        RegQueryInfoKeyW(k, 0, 0, 0, &sk, 0, 0, &vals, 0, 0, 0, 0);
        obs2("layout-link-counts", label, sk, vals);
        obs_key_name("layout-link-name", label, k);
        RegCloseKey(k);
    }
    r = RegOpenKeyExW(root, path, 0, KEY_READ, &k);
    obs("layout-follow-open", label, r);
    if (r == 0) {
        obs_key_name("layout-follow-name", label, k);
        RegCloseKey(k);
    }
}

static void layout_family(void) {
    obs_subkeys("layout-subkeys", "hklm", HKEY_LOCAL_MACHINE);
    head("layout-hku-count", "");
    {
        DWORD n = 0;
        RegQueryInfoKeyW(HKEY_USERS, 0, 0, 0, &n, 0, 0, 0, 0, 0, 0, 0);
        dec(n);
        out("\n");
    }
    for (DWORD i = 0;; i++) {
        DWORD n = 512;
        if (RegEnumKeyExW(HKEY_USERS, i, wbuf, &n, 0, 0, 0, 0) != 0)
            break;
        // Mark the user's own entries; others are well-known SIDs.
        int mine = 1;
        for (DWORD j = 0; user_sid[j] || j < n; j++)
            if (j >= n || user_sid[j] != wbuf[j]) {
                mine = j == wlen(user_sid) && wbuf[j] == L'_' ? 2 : 0;
                break;
            }
        head("layout-hku", "");
        if (mine == 1)
            out("<user>");
        else if (mine == 2) {
            out("<user>");
            put_name(wbuf + wlen(user_sid), n - wlen(user_sid));
        } else
            put_name(wbuf, n);
        out("\n");
    }
    layout_values("cv", HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    layout_values("cv-windows", HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion");
    {
        HKEY k;
        if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList", 0,
                          KEY_READ, &k) == 0) {
            obs_values("layout-values", "profilelist", k, 1);
            for (DWORD i = 0;; i++) {
                DWORD n = 512;
                if (RegEnumKeyExW(k, i, wbuf2, &n, 0, 0, 0, 0) != 0)
                    break;
                HKEY s;
                if (RegOpenKeyExW(k, wbuf2, 0, KEY_READ, &s) == 0) {
                    head("layout-profile", "");
                    int mine = n == wlen(user_sid);
                    for (DWORD j = 0; mine && j < n; j++)
                        mine = user_sid[j] == wbuf2[j];
                    if (mine)
                        out("<user>");
                    else
                        put_name(wbuf2, n);
                    out("\n");
                    obs_values("layout-profile-values", mine ? "user" : "other", s, 0);
                    RegCloseKey(s);
                }
            }
            RegCloseKey(k);
        }
    }
    layout_values("select", HKEY_LOCAL_MACHINE, L"SYSTEM\\Select");
    obs_subkeys("layout-subkeys", "system", HKEY_LOCAL_MACHINE);
    {
        HKEY k;
        if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SYSTEM", 0, KEY_READ, &k) == 0) {
            obs_subkeys("layout-subkeys", "system-children", k);
            RegCloseKey(k);
        }
        if (RegOpenKeyExW(HKEY_CURRENT_USER, L"", 0, KEY_READ, &k) == 0) {
            obs_subkeys("layout-subkeys", "hkcu", k);
            obs_key_name("layout-name", "hkcu", k);
            RegCloseKey(k);
        }
        if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_READ, &k) == 0) {
            obs_key_name("layout-name", "hkcu-software", k);
            RegCloseKey(k);
        }
        if (RegOpenKeyExW(HKEY_CLASSES_ROOT, L"", 0, KEY_READ, &k) == 0) {
            obs_key_name("layout-name", "hkcr", k);
            RegCloseKey(k);
        }
        if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"", 0, KEY_READ, &k) == 0) {
            obs_key_name("layout-name", "hklm", k);
            RegCloseKey(k);
        }
        if (RegOpenKeyExW(HKEY_USERS, L"", 0, KEY_READ, &k) == 0) {
            obs_key_name("layout-name", "hku", k);
            RegCloseKey(k);
        }
    }
    layout_link("ccs", HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet");
    layout_link("hkcu-classes", HKEY_CURRENT_USER, L"Software\\Classes");
    layout_link("software-not-link", HKEY_LOCAL_MACHINE, L"SOFTWARE");
}

// ------------------------------------------------------------ order

static const WCHAR *order_names[] = {
    L"b", L"C", L"a", L"_z", L"`x", L"[x", L"Z_", L"\u00e9", L"\u00c9", L"\u00df", L"\u1e9e", L"\u03c3",
    L"\u03a3", L"\u03c2", L"\u0131", L"I", L"i", L"\u0130", L"\u01c5", L"\u01c6", L"\u01c4", L"a1",
    L"A0", L"~", L"@", L"\u03a9", L"\u03c9", L"\uff41", L"\uff21", L"\u0434", L"\u0414", L"\u2c65",
    L"\u023a", L"\u00ff", L"\u0178", L"\u0101", L"\u0100", L"zz", L"ZZZ", L"a b", L"a.b", L"a-b",
    L"\x7f", L"\x01", L"\xd800x", L"\xdc00x", L"\x0000"};

static void order_family(void) {
    HKEY t = mk(cu_root, L"order");
    if (!t)
        return;
    int count = sizeof order_names / sizeof order_names[0];
    for (int i = 0; i < count; i++) {
        HKEY k = 0;
        DWORD disp = 0;
        LONG r = RegCreateKeyExW(t, order_names[i], 0, 0, 0, KEY_ALL_ACCESS, 0, &k, &disp);
        head("order-create", "");
        put_name(order_names[i], wlen(order_names[i]));
        out(" ");
        dec(r);
        out(" ");
        dec(disp);
        out("\n");
        close_key(k);
    }
    obs_subkeys("order-enum", "keys", t);
    // Spelling is kept when another case opens it.
    HKEY k = 0;
    DWORD disp = 0;
    RegCreateKeyExW(t, L"MiXed", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, &disp);
    close_key(k);
    RegCreateKeyExW(t, L"mixed", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, &disp);
    obs("order-reopen", "disposition", disp);
    close_key(k);
    // Values.
    HKEY v = mk(t, L"values");
    set_dw(v, L"v1", 1);
    set_dw(v, L"v2", 2);
    set_dw(v, L"v3", 3);
    obs_values("order-values", "initial", v, 0);
    RegSetValueExW(v, L"V1", 0, REG_SZ, (const BYTE *)L"x", 4);
    obs_values("order-values", "replaced-v1-as-V1", v, 0);
    RegDeleteValueW(v, L"v2");
    obs_values("order-values", "deleted-v2", v, 0);
    set_dw(v, L"v4", 4);
    set_dw(v, L"v2", 22);
    obs_values("order-values", "added-v4-v2", v, 0);
    set_dw(v, 0, 9);
    obs_values("order-values", "default-last", v, 0);
    obs("order-delete-value-other-case", "", RegDeleteValueW(v, L"V3"));
    obs_values("order-values", "deleted-V3", v, 0);
    // Many values: does order survive 40 values with deletes in the middle?
    HKEY m = mk(t, L"many");
    for (int i = 0; i < 40; i++) {
        WCHAR n[8] = {L'n', (WCHAR)(L'0' + i / 10), (WCHAR)(L'0' + i % 10), 0};
        set_dw(m, n, (DWORD)i);
    }
    for (int i = 5; i < 40; i += 7) {
        WCHAR n[8] = {L'n', (WCHAR)(L'0' + i / 10), (WCHAR)(L'0' + i % 10), 0};
        RegDeleteValueW(m, n);
    }
    set_dw(m, L"late", 1);
    obs_values("order-values", "many", m, 0);
    close_key(m);
    close_key(v);
    close_key(k);
    RegCloseKey(t);
}

// ------------------------------------------------------------ lastwrite

static void lastwrite_family(void) {
    HKEY p = mk(cu_root, L"lw");
    if (!p)
        return;
    FILETIME t0 = last_write(p), t1;
    Sleep(30);
    HKEY c = mk(p, L"child");
    t1 = last_write(p);
    obs("lastwrite-parent-after-create-child", "", !ft_eq(t0, t1));
    t0 = t1;
    Sleep(30);
    HKEY g = mk(c, L"grandchild");
    t1 = last_write(p);
    obs("lastwrite-parent-after-create-grandchild", "", !ft_eq(t0, t1));
    t0 = last_write(p);
    FILETIME c0 = last_write(c);
    Sleep(30);
    set_dw(c, L"x", 1);
    obs("lastwrite-parent-after-child-value", "", !ft_eq(t0, last_write(p)));
    obs("lastwrite-child-after-own-value", "", !ft_eq(c0, last_write(c)));
    c0 = last_write(c);
    Sleep(30);
    RegDeleteValueW(c, L"x");
    obs("lastwrite-child-after-delete-value", "", !ft_eq(c0, last_write(c)));
    c0 = last_write(c);
    Sleep(30);
    RegDeleteValueW(c, L"absent");
    obs("lastwrite-child-after-failed-delete", "", !ft_eq(c0, last_write(c)));
    c0 = last_write(c);
    Sleep(30);
    set_dw(c, L"same", 1);
    c0 = last_write(c);
    Sleep(30);
    set_dw(c, L"same", 1);
    obs("lastwrite-child-after-same-value", "", !ft_eq(c0, last_write(c)));
    close_key(g);
    c0 = last_write(c);
    t0 = last_write(p);
    Sleep(30);
    RegDeleteKeyW(c, L"grandchild");
    obs("lastwrite-child-after-delete-subkey", "", !ft_eq(c0, last_write(c)));
    obs("lastwrite-parent-after-delete-grandchild", "", !ft_eq(t0, last_write(p)));
    // NtRenameKey moves which times?
    t0 = last_write(p);
    c0 = last_write(c);
    Sleep(30);
    UNICODE_STRING nn;
    us(&nn, L"renamed");
    obs_hex("lastwrite-rename", "status", (unsigned)NtRenameKey(c, &nn));
    obs("lastwrite-parent-after-rename", "", !ft_eq(t0, last_write(p)));
    obs("lastwrite-child-after-rename", "", !ft_eq(c0, last_write(c)));
    // The class name and the time a new key gets.
    HKEY q = 0;
    RegCreateKeyExW(p, L"classed", 0, (LPWSTR)L"MyClass", 0, KEY_ALL_ACCESS, 0, &q, 0);
    DWORD cl = 64;
    obs("lastwrite-class", "query", RegQueryInfoKeyW(q, wbuf, &cl, 0, 0, 0, 0, 0, 0, 0, 0, 0));
    obs_name("lastwrite-class", "name", wbuf, cl);
    close_key(q);
    // A class given when opening an existing key is ignored?
    RegCreateKeyExW(p, L"classed", 0, (LPWSTR)L"Other", 0, KEY_ALL_ACCESS, 0, &q, 0);
    cl = 64;
    RegQueryInfoKeyW(q, wbuf, &cl, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    obs_name("lastwrite-class", "after-reopen", wbuf, cl);
    close_key(q);
    close_key(c);
    RegCloseKey(p);
}

// ------------------------------------------------------------ limits

static void name_of(WCHAR *d, WCHAR ch, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        d[i] = ch;
    d[n] = 0;
}

static void limits_family(void) {
    HKEY t = mk(cu_root, L"limits");
    if (!t)
        return;
    unsigned key_lens[] = {255, 256, 257, 512};
    for (unsigned i = 0; i < 4; i++) {
        name_of(wbuf, L'k', key_lens[i]);
        HKEY k = 0;
        LONG r = RegCreateKeyExW(t, wbuf, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0);
        obs2("limits-key-name", "", key_lens[i], r);
        close_key(k);
        UNICODE_STRING u;
        us(&u, wbuf);
        OBJECT_ATTRIBUTES o;
        oa(&o, t, &u, OBJ_CI);
        HANDLE h = 0;
        NTSTATUS s = NtCreateKey(&h, KEY_ALL_ACCESS, &o, 0, 0, 0, 0);
        head("limits-key-name-nt", "");
        dec(key_lens[i]);
        out(" ");
        hex((unsigned)s);
        out("\n");
        if (h)
            NtClose(h);
    }
    const WCHAR *paths[] = {L"a\\\\b", L"\\lead", L"trail\\", L"x\\y\\z", L"", L".", L"..", L"a/b", L"sp ",
                            L" sp", L"tab\t", L"nul\x00", L"q?*"};
    const char *pl[] = {"empty-component", "leading", "trailing", "three-levels", "empty", "dot", "dotdot",
                        "slash", "trailing-space", "leading-space", "tab", "nul", "wild"};
    for (unsigned i = 0; i < sizeof paths / sizeof paths[0]; i++) {
        HKEY k = 0;
        DWORD d = 0;
        LONG r = RegCreateKeyExW(t, paths[i], 0, 0, 0, KEY_ALL_ACCESS, 0, &k, &d);
        obs2("limits-path", pl[i], r, d);
        if (k && i != 4)
            obs_key_name("limits-path-name", pl[i], k);
        close_key(k);
    }
    obs_subkeys("limits-after-paths", "", t);
    // Value names.
    unsigned vlens[] = {16383, 16384, 16385, 20000 - 1};
    for (unsigned i = 0; i < 4; i++) {
        name_of(wbuf, L'v', vlens[i]);
        DWORD x = 7;
        LONG r = RegSetValueExW(t, wbuf, 0, REG_DWORD, (const BYTE *)&x, 4);
        obs2("limits-value-name", "", vlens[i], r);
        UNICODE_STRING u;
        u.Buffer = wbuf;
        u.Length = (USHORT)(vlens[i] * 2 > 65534 ? 65534 : vlens[i] * 2);
        u.MaximumLength = u.Length;
        NTSTATUS s = NtSetValueKey(t, &u, 0, REG_DWORD, &x, 4);
        head("limits-value-name-nt", "");
        dec(u.Length / 2);
        out(" ");
        hex((unsigned)s);
        out("\n");
    }
    {
        DWORD maxname = 0, maxdata = 0;
        RegQueryInfoKeyW(t, 0, 0, 0, 0, 0, 0, 0, &maxname, &maxdata, 0, 0);
        obs2("limits-info-max-value-name-and-data", "", maxname, maxdata);
    }
    // Class names.
    unsigned clens[] = {255, 256, 1000, 32767};
    for (unsigned i = 0; i < 4; i++) {
        name_of(wbuf, L'c', clens[i]);
        WCHAR kn[8] = {L'c', (WCHAR)(L'0' + i), 0};
        HKEY k = 0;
        LONG r = RegCreateKeyExW(t, kn, 0, wbuf, 0, KEY_ALL_ACCESS, 0, &k, 0);
        DWORD cl = 20000;
        if (k)
            RegQueryInfoKeyW(k, wbuf2, &cl, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        head("limits-class", "");
        dec(clens[i]);
        out(" ");
        dec(r);
        out(" ");
        dec(k ? cl : 0);
        out("\n");
        close_key(k);
    }
    // Depth.
    HKEY cur = mk(t, L"deep");
    int depth_of_t = 4; // \REGISTRY\USER\sid\Software\probe\limits\deep: counted by the probe below
    (void)depth_of_t;
    int made = 0;
    LONG last = 0;
    for (int i = 0; i < 600 && cur; i++) {
        HKEY n = 0;
        last = RegCreateKeyExW(cur, L"d", 0, 0, 0, KEY_ALL_ACCESS, 0, &n, 0);
        if (last != 0)
            break;
        RegCloseKey(cur);
        cur = n;
        made++;
    }
    obs2("limits-depth-made-and-error", "", made, last);
    if (cur)
        obs_key_name("limits-depth-name-len", "", cur);
    close_key(cur);
    obs("limits-delete-deep-tree", "", RegDeleteTreeW(t, L"deep"));
    // Data sizes.
    unsigned long long sizes[] = {0, 1, 4, 5, 16344, 16345, 1 << 20, 64ull << 20, (64ull << 20) + 1};
    unsigned char *mem = (unsigned char *)VirtualAlloc(0, (65u << 20) + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0] && mem; i++) {
        for (unsigned long long j = 0; j < sizes[i]; j += 4096)
            mem[j] = (unsigned char)j;
        LONG r = RegSetValueExW(t, L"data", 0, REG_BINARY, mem, (DWORD)sizes[i]);
        DWORD sz = 0, ty = 0;
        LONG q = RegQueryValueExW(t, L"data", 0, &ty, 0, &sz);
        head("limits-data", "");
        dec((long long)sizes[i]);
        out(" ");
        dec(r);
        out(" ");
        dec(q);
        out(" ");
        dec(sz);
        out("\n");
    }
    if (mem) {
        // Read the largest one back.
        DWORD sz = (65u << 20) + 4096;
        LONG q = RegQueryValueExW(t, L"data", 0, 0, mem, &sz);
        obs2("limits-data-readback", "", q, sz);
        VirtualFree(mem, 0, MEM_RELEASE);
    }
    RegDeleteValueW(t, L"data");
    // Odd sizes for typed data.
    {
        LONG r = RegSetValueExW(t, L"odd-sz", 0, REG_SZ, (const BYTE *)L"abc", 3);
        DWORD sz = 0;
        RegQueryValueExW(t, L"odd-sz", 0, 0, 0, &sz);
        obs2("limits-sz-3-bytes", "", r, sz);
        r = RegSetValueExW(t, L"short-dw", 0, REG_DWORD, (const BYTE *)"ab", 2);
        sz = 0;
        RegQueryValueExW(t, L"short-dw", 0, 0, 0, &sz);
        obs2("limits-dword-2-bytes", "", r, sz);
        r = RegSetValueExW(t, L"long-dw", 0, REG_DWORD, (const BYTE *)"abcdefgh", 8);
        sz = 0;
        RegQueryValueExW(t, L"long-dw", 0, 0, 0, &sz);
        obs2("limits-dword-8-bytes", "", r, sz);
        r = RegSetValueExW(t, L"odd-type", 0, 0x12345678, (const BYTE *)"z", 1);
        DWORD ty = 0;
        sz = 0;
        RegQueryValueExW(t, L"odd-type", 0, &ty, 0, &sz);
        obs2("limits-odd-type", "", r, ty);
        r = RegSetValueExW(t, L"null-data", 0, REG_BINARY, 0, 4);
        obs("limits-null-data-4", "", r);
        r = RegSetValueExW(t, L"null-data0", 0, REG_BINARY, 0, 0);
        obs("limits-null-data-0", "", r);
        r = RegSetValueExW(t, L"reserved", 1, REG_BINARY, (const BYTE *)"z", 1);
        obs("limits-reserved-1", "", r);
        r = RegSetValueExW(t, L"link-type", 0, REG_LINK, (const BYTE *)L"x", 2);
        obs("limits-reg-link-in-normal-key", "", r);
        r = RegSetValueExW(t, L"SymbolicLinkValue", 0, REG_LINK, (const BYTE *)L"\\Registry\\Machine", 34);
        obs("limits-symboliclinkvalue-in-normal-key", "", r);
    }
    RegCloseKey(t);
}

// ------------------------------------------------------------ volatile

static void volatile_family(void) {
    HKEY t = mk(cu_root, L"vol");
    if (!t)
        return;
    HKEY v = 0, c = 0;
    DWORD d = 0;
    LONG r = RegCreateKeyExW(t, L"v", 0, 0, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, 0, &v, &d);
    obs2("volatile-create", "", r, d);
    r = RegCreateKeyExW(v, L"persistent", 0, 0, 0, KEY_ALL_ACCESS, 0, &c, &d);
    obs("volatile-persistent-child", "", r);
    close_key(c);
    c = 0;
    r = RegCreateKeyExW(v, L"vchild", 0, 0, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, 0, &c, &d);
    obs("volatile-volatile-child", "", r);
    close_key(c);
    c = 0;
    r = RegCreateKeyExW(t, L"v", 0, 0, 0, KEY_ALL_ACCESS, 0, &c, &d);
    obs2("volatile-reopen-as-persistent", "", r, d);
    {
        ULONG len = 0;
        NTSTATUS s = NtQueryKey(c, 5, buf2, sizeof buf2, &len); // KeyFlagsInformation
        head("volatile-flags-info", "");
        hex((unsigned)s);
        out(" ");
        dec(len);
        out(" ");
        put_bytes(buf2, len < 64 ? len : 64);
        out("\n");
        s = NtQueryKey(c, 4, buf2, sizeof buf2, &len); // KeyCachedInformation
        head("volatile-cached-info", "");
        hex((unsigned)s);
        out(" ");
        dec(len);
        out("\n");
    }
    close_key(c);
    HKEY p = 0;
    RegCreateKeyExW(t, L"p", 0, 0, 0, KEY_ALL_ACCESS, 0, &p, 0);
    r = RegCreateKeyExW(t, L"p", 0, 0, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, 0, &c, &d);
    obs2("volatile-reopen-persistent-as-volatile", "", r, d);
    close_key(c);
    r = RegCreateKeyExW(p, L"vol-under-persistent", 0, 0, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, 0, &c, &d);
    obs("volatile-under-persistent", "", r);
    close_key(c);
    r = RegCreateKeyExW(t, L"bad-options", 0, 0, 0x80, KEY_ALL_ACCESS, 0, &c, &d);
    obs("volatile-bad-option-0x80", "", r);
    close_key(c);
    r = RegCreateKeyExW(t, L"two-options", 0, 0, REG_OPTION_VOLATILE | REG_OPTION_BACKUP_RESTORE, KEY_ALL_ACCESS, 0,
                        &c, &d);
    obs("volatile-backup-restore-option", "", r);
    close_key(c);
    // A link key.
    r = RegCreateKeyExW(t, L"link", 0, 0, REG_OPTION_CREATE_LINK, KEY_ALL_ACCESS | KEY_CREATE_LINK, 0, &c, &d);
    obs("volatile-create-link", "", r);
    if (r == 0) {
        r = RegSetValueExW(c, L"SymbolicLinkValue", 0, REG_LINK, (const BYTE *)L"\\Registry\\Machine\\SOFTWARE",
                           2 * 26);
        obs("volatile-link-set-target", "", r);
        r = RegSetValueExW(c, L"other", 0, REG_SZ, (const BYTE *)L"x", 4);
        obs("volatile-link-other-value", "", r);
        r = RegSetValueExW(c, L"SymbolicLinkValue", 0, REG_SZ, (const BYTE *)L"x", 4);
        obs("volatile-link-target-as-sz", "", r);
        RegSetValueExW(c, L"SymbolicLinkValue", 0, REG_LINK, (const BYTE *)L"\\Registry\\Machine\\SOFTWARE", 2 * 26);
        close_key(c);
        HKEY f = 0;
        r = RegOpenKeyExW(t, L"link", 0, KEY_READ, &f);
        obs("volatile-link-follow", "", r);
        if (f)
            obs_key_name("volatile-link-follow-name", "", f);
        close_key(f);
        f = 0;
        r = RegOpenKeyExW(t, L"link\\Microsoft", 0, KEY_READ, &f);
        obs("volatile-link-follow-below", "", r);
        if (f)
            obs_key_name("volatile-link-follow-below-name", "", f);
        close_key(f);
        f = 0;
        r = RegCreateKeyExW(t, L"link", 0, 0, 0, KEY_READ, 0, &f, &d);
        obs2("volatile-link-create-existing", "", r, d);
        if (f)
            obs_key_name("volatile-link-create-existing-name", "", f);
        close_key(f);
        f = 0;
        r = RegOpenKeyExW(t, L"link", REG_OPTION_OPEN_LINK_, DELETE, &f);
        obs("volatile-link-open-link-delete", "", r);
        if (f)
            obs("volatile-link-delete", "", (long long)(unsigned)NtDeleteKey(f));
        close_key(f);
        // A link to nowhere.
        c = 0;
        RegCreateKeyExW(t, L"dangling", 0, 0, REG_OPTION_CREATE_LINK, KEY_ALL_ACCESS | KEY_CREATE_LINK, 0, &c, 0);
        if (c) {
            RegSetValueExW(c, L"SymbolicLinkValue", 0, REG_LINK, (const BYTE *)L"\\Registry\\Machine\\NoSuch",
                           2 * 24);
            close_key(c);
            f = 0;
            obs("volatile-dangling-open", "", RegOpenKeyExW(t, L"dangling", 0, KEY_READ, &f));
            close_key(f);
            f = 0;
            r = RegCreateKeyExW(t, L"dangling", 0, 0, 0, KEY_ALL_ACCESS, 0, &f, &d);
            obs2("volatile-dangling-create", "", r, d);
            close_key(f);
            f = 0;
            if (RegOpenKeyExW(t, L"dangling", REG_OPTION_OPEN_LINK_, DELETE, &f) == 0)
                NtDeleteKey(f);
            close_key(f);
        }
    }
    close_key(p);
    close_key(v);
    RegCloseKey(t);
}

// ------------------------------------------------------------ deleted

static void deleted_family(void) {
    HKEY t = mk(cu_root, L"del");
    if (!t)
        return;
    HKEY k = mk(t, L"k");
    set_dw(k, L"x", 1);
    HKEY sub = mk(k, L"sub");
    close_key(sub);
    obs("deleted-with-subkey-regdeletekey", "", RegDeleteKeyW(t, L"k"));
    obs_hex("deleted-with-subkey-ntdeletekey", "", (unsigned)NtDeleteKey(k));
    RegDeleteKeyW(k, L"sub");
    HKEY other = 0;
    RegOpenKeyExW(t, L"k", 0, KEY_ALL_ACCESS, &other);
    obs_hex("deleted-ntdeletekey", "", (unsigned)NtDeleteKey(other));
    obs_hex("deleted-ntdeletekey-again", "", (unsigned)NtDeleteKey(other));
    DWORD sz = 4, val = 0;
    obs("deleted-query-value", "", RegQueryValueExW(k, L"x", 0, 0, (BYTE *)&val, &sz));
    obs("deleted-set-value", "", RegSetValueExW(k, L"y", 0, REG_DWORD, (const BYTE *)&val, 4));
    obs("deleted-delete-value", "", RegDeleteValueW(k, L"x"));
    DWORD n = 64;
    obs("deleted-enum-key", "", RegEnumKeyExW(k, 0, wbuf, &n, 0, 0, 0, 0));
    n = 64;
    obs("deleted-enum-value", "", RegEnumValueW(k, 0, wbuf, &n, 0, 0, 0, 0));
    HKEY c = 0;
    obs("deleted-create-subkey", "", RegCreateKeyExW(k, L"c", 0, 0, 0, KEY_ALL_ACCESS, 0, &c, 0));
    close_key(c);
    c = 0;
    obs("deleted-open-subkey-empty", "", RegOpenKeyExW(k, L"", 0, KEY_READ, &c));
    close_key(c);
    DWORD sk = 99;
    obs("deleted-query-info", "", RegQueryInfoKeyW(k, 0, 0, 0, &sk, 0, 0, 0, 0, 0, 0, 0));
    obs("deleted-flush", "", RegFlushKey(k));
    obs_key_name("deleted-key-name", "", k);
    {
        ULONG len = 0;
        obs_hex("deleted-ntquerykey-basic", "", (unsigned)NtQueryKey(k, 0, buf2, sizeof buf2, &len));
        HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
        obs("deleted-notify", "", RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE));
        CloseHandle(e);
        UNICODE_STRING u;
        us(&u, L"nn");
        obs_hex("deleted-rename", "", (unsigned)NtRenameKey(k, &u));
    }
    // A new key of the same name is another key.
    HKEY again = mk(t, L"k");
    sz = 4;
    obs("deleted-new-key-old-value", "", RegQueryValueExW(again, L"x", 0, 0, (BYTE *)&val, &sz));
    set_dw(again, L"fresh", 1);
    sz = 4;
    obs("deleted-old-handle-sees-new", "", RegQueryValueExW(k, L"fresh", 0, 0, (BYTE *)&val, &sz));
    obs("deleted-close-old", "", RegCloseKey(k));
    close_key(other);
    close_key(again);
    // Deleting predefined keys and roots.
    obs("deleted-hkcu-root", "", RegDeleteKeyW(HKEY_CURRENT_USER, L""));
    obs("deleted-hklm-software", "", RegDeleteKeyW(HKEY_LOCAL_MACHINE, L"SOFTWARE"));
    obs("deleted-missing", "", RegDeleteKeyW(t, L"nosuch"));
    obs("deleted-missing-value", "", RegDeleteValueW(t, L"nosuch"));
    RegCloseKey(t);
}

// ------------------------------------------------------------ access

static void access_family(void) {
    HKEY t = mk(cu_root, L"acc");
    if (!t)
        return;
    set_dw(t, L"x", 1);
    HKEY s = mk(t, L"s");
    close_key(s);
    REGSAM masks[] = {KEY_READ,
                      KEY_WRITE,
                      KEY_EXECUTE,
                      KEY_ALL_ACCESS,
                      GENERIC_READ,
                      GENERIC_WRITE,
                      GENERIC_EXECUTE,
                      GENERIC_ALL,
                      MAXIMUM_ALLOWED,
                      0,
                      KEY_QUERY_VALUE,
                      KEY_READ | KEY_WOW64_64KEY,
                      KEY_READ | KEY_WOW64_32KEY,
                      KEY_READ | ACCESS_SYSTEM_SECURITY,
                      0x00010000u,
                      0x80000000u | 0x08000000u,
                      0x00000400u};
    for (unsigned i = 0; i < sizeof masks / sizeof masks[0]; i++) {
        HKEY k = 0;
        LONG r = RegOpenKeyExW(t, L"", 0, masks[i], &k);
        head("access-open", "");
        hex(masks[i]);
        out(" ");
        dec(r);
        out(" ");
        hex(k ? granted(k) : 0);
        out("\n");
        close_key(k);
        HANDLE h = 0;
        UNICODE_STRING u;
        us(&u, L"");
        OBJECT_ATTRIBUTES o;
        oa(&o, t, &u, OBJ_CI);
        NTSTATUS st = NtOpenKey(&h, masks[i], &o);
        head("access-ntopen", "");
        hex(masks[i]);
        out(" ");
        hex((unsigned)st);
        out(" ");
        hex(h ? granted(h) : 0);
        out("\n");
        if (h)
            NtClose(h);
    }
    struct {
        const char *label;
        REGSAM m;
    } narrow[] = {{"query-only", KEY_QUERY_VALUE},       {"set-only", KEY_SET_VALUE},
                  {"enum-only", KEY_ENUMERATE_SUB_KEYS}, {"create-only", KEY_CREATE_SUB_KEY},
                  {"notify-only", KEY_NOTIFY},           {"read-control", READ_CONTROL},
                  {"delete-only", DELETE},               {"none", 0}};
    for (unsigned i = 0; i < sizeof narrow / sizeof narrow[0]; i++) {
        HKEY k = 0;
        if (RegOpenKeyExW(t, L"", 0, narrow[i].m, &k) != 0)
            continue;
        DWORD sz = 4, v = 0, n = 64;
        obs("access-query", narrow[i].label, RegQueryValueExW(k, L"x", 0, 0, (BYTE *)&v, &sz));
        obs("access-set", narrow[i].label, RegSetValueExW(k, L"y", 0, REG_DWORD, (const BYTE *)&v, 4));
        obs("access-enum-key", narrow[i].label, RegEnumKeyExW(k, 0, wbuf, &n, 0, 0, 0, 0));
        n = 64;
        obs("access-enum-value", narrow[i].label, RegEnumValueW(k, 0, wbuf, &n, 0, 0, 0, 0));
        HKEY c = 0;
        obs("access-create-sub", narrow[i].label, RegCreateKeyExW(k, L"new", 0, 0, 0, KEY_READ, 0, &c, 0));
        close_key(c);
        RegDeleteKeyW(t, L"new");
        c = 0;
        obs("access-open-sub", narrow[i].label, RegOpenKeyExW(k, L"s", 0, KEY_READ, &c));
        close_key(c);
        obs("access-query-info", narrow[i].label, RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0));
        HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
        obs("access-notify", narrow[i].label, RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_NAME, e, TRUE));
        CloseHandle(e);
        obs("access-flush", narrow[i].label, RegFlushKey(k));
        obs("access-delete-value", narrow[i].label, RegDeleteValueW(k, L"y"));
        RegDeleteValueW(t, L"y");
        DWORD sdlen = 0;
        obs("access-get-security", narrow[i].label, RegGetKeySecurity(k, OWNER_SECURITY_INFORMATION, 0, &sdlen));
        ULONG len = 0;
        obs_hex("access-ntquerykey-basic", narrow[i].label, (unsigned)NtQueryKey(k, 0, buf2, sizeof buf2, &len));
        obs_hex("access-ntquerykey-name", narrow[i].label, (unsigned)NtQueryKey(k, 3, buf2, sizeof buf2, &len));
        close_key(k);
    }
    // Deleting a key needs DELETE on the key, not on the parent.
    HKEY ro = 0;
    RegOpenKeyExW(t, L"", 0, KEY_READ, &ro);
    obs("access-delete-subkey-through-read-parent", "", RegDeleteKeyW(ro, L"s"));
    close_key(ro);
    // Handles of other types.
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    DWORD sz = 4, v;
    obs("access-event-as-key", "", RegQueryValueExW((HKEY)ev, L"x", 0, 0, (BYTE *)&v, &sz));
    CloseHandle(ev);
    obs("access-bad-handle", "", RegQueryValueExW((HKEY)(ULONG_PTR)0x1234, L"x", 0, 0, (BYTE *)&v, &sz));
    obs("access-null-handle", "", RegQueryValueExW((HKEY)0, L"x", 0, 0, (BYTE *)&v, &sz));
    obs("access-close-bad", "", RegCloseKey((HKEY)(ULONG_PTR)0x1234));
    obs("access-close-null", "", RegCloseKey((HKEY)0));
    {
        ULONG len = 0;
        HKEY k = 0;
        RegOpenKeyExW(t, L"", 0, KEY_READ, &k);
        ULONG tl = 0;
        NTSTATUS s = NtQueryObject(k, ObjectTypeInformation, buf2, sizeof buf2, &tl);
        head("access-object-type", "");
        hex((unsigned)s);
        out(" ");
        if (s == 0)
            put_name(((UNICODE_STRING *)buf2)->Buffer, ((UNICODE_STRING *)buf2)->Length / 2);
        out("\n");
        s = NtQueryObject(k, ObjectNameInformation, buf2, sizeof buf2, &len);
        head("access-object-name", "");
        hex((unsigned)s);
        out(" ");
        if (s == 0) {
            UNICODE_STRING *u = (UNICODE_STRING *)buf2;
            int skip = 0;
            // Hide the SID.
            for (int j = 0; j + 4 < u->Length / 2; j++)
                if (u->Buffer[j] == 'S' && u->Buffer[j + 1] == '-' && u->Buffer[j + 2] == '1') {
                    skip = j;
                    break;
                }
            put_name(u->Buffer, skip ? skip : u->Length / 2);
            if (skip)
                out("<sid>...");
        }
        out("\n");
        // Duplicate with fewer rights.
        HANDLE d = 0;
        BOOL ok = DuplicateHandle(GetCurrentProcess(), k, GetCurrentProcess(), &d, KEY_QUERY_VALUE, FALSE, 0);
        obs_hex("access-dup-granted", "", ok ? granted(d) : 0);
        if (d)
            CloseHandle(d);
        ok = DuplicateHandle(GetCurrentProcess(), k, GetCurrentProcess(), &d, GENERIC_READ, FALSE, 0);
        obs_hex("access-dup-generic-read", "", ok ? granted(d) : GetLastError());
        if (ok)
            CloseHandle(d);
        ok = DuplicateHandle(GetCurrentProcess(), k, GetCurrentProcess(), &d, KEY_SET_VALUE, FALSE, 0);
        obs_hex("access-dup-more", "", ok ? granted(d) : GetLastError());
        if (ok)
            CloseHandle(d);
        // WaitForSingleObject on a key.
        obs_hex("access-wait-on-key", "", WaitForSingleObject(k, 0));
        obs("access-wait-error", "", GetLastError());
        close_key(k);
    }
    RegCloseKey(t);
}

// ------------------------------------------------------------ buffers

static void buffers_family(void) {
    HKEY t = mk(cu_root, L"buf");
    if (!t)
        return;
    set_sz(t, L"sz", L"hello");
    set_dw(t, L"dw", 0x11223344);
    RegSetValueExW(t, L"bin", 0, REG_BINARY, (const BYTE *)"0123456789", 10);
    RegSetValueExW(t, L"nonul", 0, REG_SZ, (const BYTE *)L"abc", 6);
    // RegQueryValueExW, small buffers.
    unsigned sizes[] = {0, 1, 4, 11, 12, 13, 100};
    for (unsigned i = 0; i < 7; i++) {
        fill(big, 64, 0xCC);
        DWORD sz = sizes[i], ty = 77;
        LONG r = RegQueryValueExW(t, L"sz", 0, &ty, sizes[i] ? big : 0, &sz);
        head("buf-query-sz", "");
        dec(sizes[i]);
        out(" ");
        dec(r);
        out(" size=");
        dec(sz);
        out(" type=");
        dec(ty);
        out(" bytes=");
        put_bytes(big, 16);
        out("\n");
    }
    {
        DWORD ty = 0;
        LONG r = RegQueryValueExW(t, L"sz", 0, &ty, 0, 0);
        obs2("buf-query-no-size-no-data", "", r, ty);
        DWORD sz = 4;
        r = RegQueryValueExW(t, L"sz", 0, 0, big, 0);
        obs("buf-query-data-no-size", "", r);
        r = RegQueryValueExW(t, L"missing", 0, 0, 0, &sz);
        obs("buf-query-missing", "", r);
        DWORD res = 5;
        sz = 64;
        r = RegQueryValueExW(t, L"sz", &res, 0, big, &sz);
        obs("buf-query-reserved-nonnull", "", r);
    }
    // NtQueryValueKey classes and lengths.
    for (ULONG cls = 0; cls < 7; cls++) {
        ULONG lens[] = {0, 4, 8, 12, 15, 16, 20, 24, 30, 1000};
        for (unsigned i = 0; i < 10; i++) {
            UNICODE_STRING u;
            us(&u, L"sz");
            ULONG rl = 0xDEAD;
            fill(buf2, 64, 0xCC);
            NTSTATUS s = NtQueryValueKey(t, &u, cls, buf2, lens[i], &rl);
            head("buf-ntqueryvalue", "");
            dec(cls);
            out(" ");
            dec(lens[i]);
            out(" ");
            hex((unsigned)s);
            out(" rl=");
            dec(rl);
            out(" ");
            put_bytes(buf2, lens[i] < 48 ? lens[i] : 48);
            out("\n");
        }
    }
    {
        UNICODE_STRING u;
        us(&u, L"sz");
        ULONG rl = 0;
        NTSTATUS s = NtQueryValueKey(t, &u, 1, buf2, 64, 0);
        obs_hex("buf-ntqueryvalue-null-resultlength", "", (unsigned)s);
        s = NtQueryValueKey(t, &u, 99, buf2, 64, &rl);
        obs_hex("buf-ntqueryvalue-bad-class", "", (unsigned)s);
        s = NtQueryValueKey(t, &u, 2, buf2 + 1, 64, &rl);
        obs_hex("buf-ntqueryvalue-misaligned", "", (unsigned)s);
    }
    // NtQueryKey classes.
    for (ULONG cls = 0; cls < 10; cls++) {
        ULONG lens[] = {0, 4, 16, 24, 1000};
        for (unsigned i = 0; i < 5; i++) {
            ULONG rl = 0xDEAD;
            fill(buf2, 64, 0xCC);
            NTSTATUS s = NtQueryKey(t, cls, buf2, lens[i], &rl);
            head("buf-ntquerykey", "");
            dec(cls);
            out(" ");
            dec(lens[i]);
            out(" ");
            hex((unsigned)s);
            out(" rl=");
            dec(rl);
            if (s == 0 && cls != 3) {
                out(" ");
                put_bytes(buf2 + 8, rl > 8 ? (rl - 8 < 48 ? rl - 8 : 48) : 0);
            }
            out("\n");
        }
    }
    // NtEnumerateKey / NtEnumerateValueKey.
    HKEY sub = 0;
    RegCreateKeyExW(t, L"subkey", 0, (LPWSTR)L"cls", 0, KEY_ALL_ACCESS, 0, &sub, 0);
    close_key(sub);
    for (ULONG cls = 0; cls < 4; cls++) {
        ULONG rl = 0;
        NTSTATUS s = NtEnumerateKey(t, 0, cls, buf2, sizeof buf2, &rl);
        head("buf-ntenumkey", "");
        dec(cls);
        out(" ");
        hex((unsigned)s);
        out(" rl=");
        dec(rl);
        out(" ");
        put_bytes(buf2 + 8, rl > 8 ? (rl - 8 < 64 ? rl - 8 : 64) : 0);
        out("\n");
        s = NtEnumerateKey(t, 1, cls, buf2, sizeof buf2, &rl);
        obs_hex("buf-ntenumkey-past-end", "", (unsigned)s);
        s = NtEnumerateKey(t, 0, cls, buf2, 4, &rl);
        obs2("buf-ntenumkey-small", "", (long long)(unsigned)s, rl);
    }
    for (ULONG cls = 0; cls < 3; cls++) {
        ULONG rl = 0;
        NTSTATUS s = NtEnumerateValueKey(t, 0, cls, buf2, sizeof buf2, &rl);
        head("buf-ntenumvalue", "");
        dec(cls);
        out(" ");
        hex((unsigned)s);
        out(" rl=");
        dec(rl);
        out(" ");
        put_bytes(buf2, rl < 64 ? rl : 64);
        out("\n");
        s = NtEnumerateValueKey(t, 4, cls, buf2, sizeof buf2, &rl);
        obs_hex("buf-ntenumvalue-past-end", "", (unsigned)s);
    }
    // RegEnumKeyExW / RegEnumValueW with small buffers.
    {
        DWORD n = 3;
        fill(wbuf, 32, 0xCC);
        LONG r = RegEnumKeyExW(t, 0, wbuf, &n, 0, 0, 0, 0);
        obs2("buf-enumkey-small-name", "", r, n);
        obs_bytes("buf-enumkey-small-name-bytes", "", wbuf, 16);
        n = 6;
        r = RegEnumKeyExW(t, 0, wbuf, &n, 0, 0, 0, 0);
        obs2("buf-enumkey-exact-no-nul", "", r, n);
        n = 7;
        r = RegEnumKeyExW(t, 0, wbuf, &n, 0, 0, 0, 0);
        obs2("buf-enumkey-exact", "", r, n);
        DWORD cl = 1;
        n = 64;
        r = RegEnumKeyExW(t, 0, wbuf, &n, 0, wbuf2, &cl, 0);
        obs2("buf-enumkey-small-class", "", r, cl);
        n = 1;
        DWORD sz = 64;
        r = RegEnumValueW(t, 0, wbuf, &n, 0, 0, big, &sz);
        obs2("buf-enumvalue-small-name", "", r, n);
        n = 64;
        sz = 2;
        fill(big, 16, 0xCC);
        r = RegEnumValueW(t, 0, wbuf, &n, 0, 0, big, &sz);
        head("buf-enumvalue-small-data", "");
        dec(r);
        out(" ");
        dec(n);
        out(" ");
        dec(sz);
        out(" ");
        put_bytes(big, 16);
        out("\n");
        n = 64;
        r = RegEnumValueW(t, 99, wbuf, &n, 0, 0, 0, 0);
        obs("buf-enumvalue-past-end", "", r);
        n = 64;
        r = RegEnumKeyExW(t, 99, wbuf, &n, 0, 0, 0, 0);
        obs("buf-enumkey-past-end", "", r);
    }
    // RegQueryInfoKeyW.
    {
        DWORD cl = 64, sk = 0, msk = 0, mcl = 0, vals = 0, mvn = 0, mvd = 0, sd = 0;
        FILETIME ft;
        LONG r = RegQueryInfoKeyW(t, wbuf, &cl, 0, &sk, &msk, &mcl, &vals, &mvn, &mvd, &sd, &ft);
        head("buf-info", "");
        dec(r);
        out(" class=");
        dec(cl);
        out(" subkeys=");
        dec(sk);
        out(" maxsub=");
        dec(msk);
        out(" maxclass=");
        dec(mcl);
        out(" values=");
        dec(vals);
        out(" maxname=");
        dec(mvn);
        out(" maxdata=");
        dec(mvd);
        out(" sd=");
        dec(sd);
        out("\n");
        HKEY e = mk(t, L"empty");
        cl = 0;
        r = RegQueryInfoKeyW(e, wbuf, &cl, 0, &sk, &msk, &mcl, &vals, &mvn, &mvd, &sd, &ft);
        obs2("buf-info-empty-class-zero-buffer", "", r, cl);
        DWORD res = 1;
        r = RegQueryInfoKeyW(e, 0, 0, &res, 0, 0, 0, 0, 0, 0, 0, 0);
        obs("buf-info-reserved", "", r);
        close_key(e);
        // After deleting the longest value name the max stays?
        name_of(wbuf, L'L', 40);
        set_dw(t, wbuf, 1);
        RegQueryInfoKeyW(t, 0, 0, 0, 0, 0, 0, 0, &mvn, 0, 0, 0);
        obs("buf-info-maxname-with-40", "", mvn);
        RegDeleteValueW(t, wbuf);
        RegQueryInfoKeyW(t, 0, 0, 0, 0, 0, 0, 0, &mvn, 0, 0, 0);
        obs("buf-info-maxname-after-delete", "", mvn);
        // Maximum subkey name is in characters and counts which keys?
        HKEY l = mk(t, L"LongerSubkeyName12345");
        close_key(l);
        RegQueryInfoKeyW(t, 0, 0, 0, 0, &msk, 0, 0, 0, 0, 0, 0);
        obs("buf-info-maxsub-21", "", msk);
        RegDeleteKeyW(t, L"LongerSubkeyName12345");
        RegQueryInfoKeyW(t, 0, 0, 0, 0, &msk, 0, 0, 0, 0, 0, 0);
        obs("buf-info-maxsub-after-delete", "", msk);
        // Unicode length of a non-BMP name.
        HKEY u = mk(t, L"\U0001F600\U0001F600\U0001F600\U0001F600\U0001F600\U0001F600\U0001F600\U0001F600\U0001F600\U0001F600\U0001F600\U0001F600");
        close_key(u);
        RegQueryInfoKeyW(t, 0, 0, 0, 0, &msk, 0, 0, 0, 0, 0, 0);
        obs("buf-info-maxsub-24-units", "", msk);
    }
    RegCloseKey(t);
}

// ------------------------------------------------------------ ansi

static void ansi_family(void) {
    HKEY t = mk(cu_root, L"ansi");
    if (!t)
        return;
    obs("ansi-acp", "", GetACP());
    LONG r = RegSetValueExA(t, "sz", 0, REG_SZ, (const BYTE *)"abc\xe9", 5);
    DWORD sz = 0, ty = 0;
    RegQueryValueExW(t, L"sz", 0, &ty, big, (sz = sizeof big, &sz));
    head("ansi-set-sz-read-w", "");
    dec(r);
    out(" ");
    dec(sz);
    out(" ");
    put_bytes(big, sz);
    out("\n");
    r = RegSetValueExA(t, "sz-no-nul", 0, REG_SZ, (const BYTE *)"abc", 3);
    RegQueryValueExW(t, L"sz-no-nul", 0, &ty, big, (sz = sizeof big, &sz));
    head("ansi-set-sz-no-nul-read-w", "");
    dec(r);
    out(" ");
    dec(sz);
    out(" ");
    put_bytes(big, sz);
    out("\n");
    r = RegSetValueExA(t, "multi", 0, REG_MULTI_SZ, (const BYTE *)"a\0bc\0\0", 6);
    RegQueryValueExW(t, L"multi", 0, &ty, big, (sz = sizeof big, &sz));
    head("ansi-set-multi-read-w", "");
    dec(r);
    out(" ");
    put_bytes(big, sz);
    out("\n");
    r = RegSetValueExA(t, "expand", 0, REG_EXPAND_SZ, (const BYTE *)"%x%", 4);
    RegQueryValueExW(t, L"expand", 0, &ty, big, (sz = sizeof big, &sz));
    obs_bytes("ansi-set-expand-read-w", "", big, sz);
    r = RegSetValueExA(t, "bin", 0, REG_BINARY, (const BYTE *)"abc", 3);
    RegQueryValueExW(t, L"bin", 0, &ty, big, (sz = sizeof big, &sz));
    obs_bytes("ansi-set-bin-read-w", "", big, sz);
    r = RegSetValueExA(t, "dw", 0, REG_DWORD, (const BYTE *)"abcd", 4);
    RegQueryValueExW(t, L"dw", 0, &ty, big, (sz = sizeof big, &sz));
    obs_bytes("ansi-set-dword-read-w", "", big, sz);
    r = RegSetValueExA(t, "link", 0, REG_LINK, (const BYTE *)"ab", 2);
    obs("ansi-set-link", "", r);
    // W string read through A.
    set_sz(t, L"w", L"h\u00e9llo\u20ac");
    DWORD sizes[] = {0, 1, 3, 7, 8, 9, 100};
    for (int i = 0; i < 7; i++) {
        fill(abuf, 32, 0xCC);
        sz = sizes[i];
        r = RegQueryValueExA(t, "w", 0, &ty, sizes[i] ? (BYTE *)abuf : 0, &sz);
        head("ansi-query-w", "");
        dec(sizes[i]);
        out(" ");
        dec(r);
        out(" ");
        dec(sz);
        out(" ");
        put_bytes((unsigned char *)abuf, 16);
        out("\n");
    }
    RegSetValueExW(t, L"w-nonul", 0, REG_SZ, (const BYTE *)L"xyz", 6);
    sz = 100;
    r = RegQueryValueExA(t, "w-nonul", 0, &ty, (BYTE *)abuf, &sz);
    head("ansi-query-w-nonul", "");
    dec(r);
    out(" ");
    dec(sz);
    out(" ");
    put_bytes((unsigned char *)abuf, sz);
    out("\n");
    RegSetValueExW(t, L"w-odd", 0, REG_SZ, (const BYTE *)L"xyz", 5);
    sz = 100;
    r = RegQueryValueExA(t, "w-odd", 0, &ty, (BYTE *)abuf, &sz);
    obs2("ansi-query-w-odd", "", r, sz);
    RegSetValueExW(t, L"w-multi", 0, REG_MULTI_SZ, (const BYTE *)L"a\0b\0", 10);
    sz = 100;
    r = RegQueryValueExA(t, "w-multi", 0, &ty, (BYTE *)abuf, &sz);
    head("ansi-query-w-multi", "");
    dec(r);
    out(" ");
    put_bytes((unsigned char *)abuf, sz);
    out("\n");
    sz = 100;
    r = RegQueryValueExA(t, "bin", 0, &ty, (BYTE *)abuf, &sz);
    obs2("ansi-query-bin", "", r, sz);
    // Unrepresentable names.
    RegSetValueExW(t, L"\u20ac\u4e2d", 0, REG_DWORD, (const BYTE *)"abcd", 4);
    DWORD n = 64;
    sz = 64;
    // Enumerate in A: name of each value.
    for (DWORD i = 0;; i++) {
        n = 64;
        sz = 64;
        fill(abuf, 64, 0xCC);
        r = RegEnumValueA(t, i, abuf, &n, 0, &ty, big, &sz);
        if (r == ERROR_NO_MORE_ITEMS)
            break;
        head("ansi-enum-value", "");
        dec(r);
        out(" ");
        dec(n);
        out(" ");
        put_bytes((unsigned char *)abuf, n + 1);
        out(" ");
        dec(sz);
        out("\n");
        if (r != 0 && r != ERROR_MORE_DATA)
            break;
    }
    n = 2;
    r = RegEnumValueA(t, 0, abuf, &n, 0, 0, 0, 0);
    obs2("ansi-enum-value-small-name", "", r, n);
    HKEY k = 0;
    r = RegCreateKeyExA(t, "Caf\xe9", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0);
    obs("ansi-create-key-cp1252", "", r);
    close_key(k);
    n = 64;
    r = RegEnumKeyExW(t, 0, wbuf, &n, 0, 0, 0, 0);
    obs_name("ansi-key-name-as-w", "", wbuf, n);
    n = 64;
    r = RegEnumKeyExA(t, 0, abuf, &n, 0, 0, 0, 0);
    head("ansi-enum-key", "");
    dec(r);
    out(" ");
    dec(n);
    out(" ");
    put_bytes((unsigned char *)abuf, n + 1);
    out("\n");
    n = 2;
    r = RegEnumKeyExA(t, 0, abuf, &n, 0, 0, 0, 0);
    obs2("ansi-enum-key-small", "", r, n);
    DWORD cl = 64, mvn = 0, mvd = 0, msk = 0;
    r = RegQueryInfoKeyA(t, abuf, &cl, 0, 0, &msk, 0, 0, &mvn, &mvd, 0, 0);
    head("ansi-info", "");
    dec(r);
    out(" ");
    dec(msk);
    out(" ");
    dec(mvn);
    out(" ");
    dec(mvd);
    out("\n");
    RegCloseKey(t);
}

// ------------------------------------------------------------ default + old

static void default_family(void) {
    HKEY t = mk(cu_root, L"def");
    if (!t)
        return;
    DWORD sz = 64, ty = 0;
    obs("default-query-none", "", RegQueryValueExW(t, 0, 0, &ty, big, &sz));
    sz = 64;
    obs("default-query-none-empty-name", "", RegQueryValueExW(t, L"", 0, &ty, big, &sz));
    LONG cb = 64;
    LONG r = RegQueryValueW(t, 0, wbuf, &cb);
    obs2("default-old-query-none", "", r, cb);
    cb = 64;
    r = RegQueryValueW(t, L"missing", wbuf, &cb);
    obs2("default-old-query-missing-subkey", "", r, cb);
    r = RegSetValueW(t, L"made\\deeper", REG_SZ, L"val", 3);
    obs("default-old-set-creates-path", "", r);
    cb = 64;
    r = RegQueryValueW(t, L"made\\deeper", wbuf, &cb);
    head("default-old-query", "");
    dec(r);
    out(" ");
    dec(cb);
    out(" ");
    put_bytes((unsigned char *)wbuf, cb);
    out("\n");
    r = RegSetValueW(t, 0, REG_DWORD, L"x", 1);
    obs("default-old-set-dword", "", r);
    r = RegSetValueW(t, 0, REG_SZ, L"abc", 1);
    obs("default-old-set-cbdata-ignored", "", r);
    sz = 64;
    RegQueryValueExW(t, 0, 0, &ty, big, &sz);
    obs_bytes("default-old-set-stored", "", big, sz);
    cb = 3;
    r = RegQueryValueW(t, 0, wbuf, &cb);
    obs2("default-old-query-small", "", r, cb);
    // Default value of non-string type through RegQueryValueW.
    DWORD d = 5;
    RegSetValueExW(t, 0, 0, REG_DWORD, (const BYTE *)&d, 4);
    cb = 64;
    r = RegQueryValueW(t, 0, wbuf, &cb);
    obs2("default-old-query-dword", "", r, cb);
    // RegOpenKeyW / RegCreateKeyW with NULL and empty names.
    HKEY k = 0;
    r = RegOpenKeyW(t, 0, &k);
    obs2("default-old-open-null", "", r, k == t);
    if (k != t)
        close_key(k);
    k = 0;
    r = RegOpenKeyW(t, L"", &k);
    obs2("default-old-open-empty", "", r, k == t);
    if (k != t)
        close_key(k);
    k = 0;
    r = RegCreateKeyW(t, 0, &k);
    obs2("default-old-create-null", "", r, k == t);
    if (k && k != t)
        close_key(k);
    k = 0;
    r = RegOpenKeyExW(t, 0, 0, KEY_READ, &k);
    obs2("default-openex-null", "", r, k == t);
    if (k && k != t)
        close_key(k);
    k = 0;
    r = RegOpenKeyW(HKEY_CURRENT_USER, 0, &k);
    obs2("default-old-open-predef-null", "", r, k == HKEY_CURRENT_USER);
    k = 0;
    r = RegOpenKeyExW(HKEY_CURRENT_USER, 0, 0, KEY_READ, &k);
    obs2("default-openex-predef-null", "", r, k == HKEY_CURRENT_USER);
    if (k && k != HKEY_CURRENT_USER)
        close_key(k);
    WCHAR nm[64];
    r = RegEnumKeyW(t, 0, nm, 64);
    obs("default-old-enumkey", "", r);
    obs_name("default-old-enumkey-name", "", nm, wlen(nm));
    r = RegEnumKeyW(t, 0, nm, 2);
    obs("default-old-enumkey-small", "", r);
    r = RegOpenKeyExW(t, L"made", 0, KEY_READ, 0);
    obs("default-openex-null-result", "", r);
    r = RegCreateKeyExW(t, L"x", 0, 0, 0, KEY_READ, 0, 0, 0);
    obs("default-createex-null-result", "", r);
    r = RegCreateKeyExW(t, 0, 0, 0, 0, KEY_READ, 0, &k, 0);
    obs("default-createex-null-name", "", r);
    if (r == 0)
        close_key(k);
    RegCloseKey(t);
}

// ------------------------------------------------------------ predef

static void predef_family(void) {
    // HKCR merging: user and machine halves.
    WCHAR path[128];
    WCHAR *e = wput(path, L"Software\\Classes\\.");
    wput(e, probe_name);
    HKEY u = mk(HKEY_CURRENT_USER, path);
    WCHAR *e2 = wput(wbuf2, L"SOFTWARE\\Classes\\.");
    wput(e2, probe_name);
    HKEY m = mk(HKEY_LOCAL_MACHINE, wbuf2);
    obs("predef-made-halves", "", u && m);
    if (u && m) {
        set_sz(u, 0, L"user");
        set_sz(m, 0, L"machine");
        set_sz(m, L"machine-only", L"m");
        set_sz(u, L"user-only", L"u");
        HKEY us_ = mk(u, L"usub");
        HKEY ms = mk(m, L"msub");
        HKEY both_u = mk(u, L"both");
        HKEY both_m = mk(m, L"both");
        set_sz(both_m, L"x", L"m");
        close_key(us_);
        close_key(ms);
        HKEY c = 0;
        WCHAR rel[64];
        WCHAR *q = wput(rel, L".");
        wput(q, probe_name);
        LONG r = RegOpenKeyExW(HKEY_CLASSES_ROOT, rel, 0, KEY_ALL_ACCESS, &c);
        obs("predef-hkcr-open", "", r);
        if (c) {
            obs_value("predef-hkcr-default", "", c, 0);
            obs_value("predef-hkcr-machine-only", "", c, L"machine-only");
            obs_value("predef-hkcr-user-only", "", c, L"user-only");
            obs_values("predef-hkcr-values", "", c, 0);
            obs_subkeys("predef-hkcr-subkeys", "", c);
            obs_key_name("predef-hkcr-name", "", c);
            DWORD sk = 0, vals = 0;
            RegQueryInfoKeyW(c, 0, 0, 0, &sk, 0, 0, &vals, 0, 0, 0, 0);
            obs2("predef-hkcr-counts", "", sk, vals);
            set_sz(c, L"written", L"w");
            obs_value("predef-hkcr-write-user", "", u, L"written");
            obs_value("predef-hkcr-write-machine", "", m, L"written");
            HKEY nk = 0;
            DWORD d = 0;
            r = RegCreateKeyExW(c, L"newsub", 0, 0, 0, KEY_ALL_ACCESS, 0, &nk, &d);
            obs2("predef-hkcr-create-sub", "", r, d);
            HKEY ch = 0;
            obs("predef-hkcr-newsub-in-user", "", RegOpenKeyExW(u, L"newsub", 0, KEY_READ, &ch));
            close_key(ch);
            ch = 0;
            obs("predef-hkcr-newsub-in-machine", "", RegOpenKeyExW(m, L"newsub", 0, KEY_READ, &ch));
            close_key(ch);
            close_key(nk);
            HKEY b = 0;
            RegOpenKeyExW(c, L"both", 0, KEY_ALL_ACCESS, &b);
            if (b) {
                obs_value("predef-hkcr-both-x", "", b, L"x");
                obs_key_name("predef-hkcr-both-name", "", b);
                set_sz(b, L"y", L"y");
                obs_value("predef-hkcr-both-write-user", "", both_u, L"y");
                obs_value("predef-hkcr-both-write-machine", "", both_m, L"y");
                close_key(b);
            }
            HKEY ms2 = 0;
            obs("predef-hkcr-open-machine-sub", "", RegOpenKeyExW(c, L"msub", 0, KEY_ALL_ACCESS, &ms2));
            if (ms2) {
                set_sz(ms2, L"z", L"z");
                obs_key_name("predef-hkcr-machine-sub-name", "", ms2);
                close_key(ms2);
            }
            obs("predef-hkcr-delete-value-machine-only", "", RegDeleteValueW(c, L"machine-only"));
            obs_value("predef-hkcr-machine-only-after-delete", "", m, L"machine-only");
            RegCloseKey(c);
        }
        // A key only in the machine half, opened through HKCR: where do writes go?
        WCHAR rel2[80];
        WCHAR *q2 = wput(rel2, L".");
        q2 = wput(q2, probe_name);
        wput(q2, L"-machine-only");
        WCHAR full[160];
        WCHAR *q3 = wput(full, L"SOFTWARE\\Classes\\");
        wput(q3, rel2);
        HKEY mo = mk(HKEY_LOCAL_MACHINE, full);
        close_key(mo);
        HKEY c2 = 0;
        if (RegOpenKeyExW(HKEY_CLASSES_ROOT, rel2, 0, KEY_ALL_ACCESS, &c2) == 0) {
            set_sz(c2, L"v", L"v");
            obs_key_name("predef-hkcr-machine-only-key-name", "", c2);
            HKEY back = 0;
            RegOpenKeyExW(HKEY_LOCAL_MACHINE, full, 0, KEY_READ, &back);
            obs_value("predef-hkcr-machine-only-key-write", "", back, L"v");
            close_key(back);
            close_key(c2);
        }
        RegDeleteTreeW(HKEY_LOCAL_MACHINE, full);
        RegDeleteKeyW(HKEY_LOCAL_MACHINE, full);
        // New key directly under HKCR: user or machine?
        WCHAR rel3[80];
        WCHAR *q4 = wput(rel3, L".");
        q4 = wput(q4, probe_name);
        wput(q4, L"-new");
        HKEY n = 0;
        DWORD d = 0;
        LONG r2 = RegCreateKeyExW(HKEY_CLASSES_ROOT, rel3, 0, 0, 0, KEY_ALL_ACCESS, 0, &n, &d);
        obs2("predef-hkcr-create-top", "", r2, d);
        if (n) {
            obs_key_name("predef-hkcr-create-top-name", "", n);
            close_key(n);
        }
        RegDeleteKeyW(HKEY_CLASSES_ROOT, rel3);
        close_key(both_u);
        close_key(both_m);
        RegDeleteTreeW(u, 0);
        RegDeleteTreeW(m, 0);
        RegCloseKey(u);
        RegCloseKey(m);
        RegDeleteKeyW(HKEY_CURRENT_USER, path);
        RegDeleteKeyW(HKEY_LOCAL_MACHINE, wbuf2);
    }
    // Predefined handles.
    HKEY pre[] = {HKEY_CLASSES_ROOT,   HKEY_CURRENT_USER,   HKEY_LOCAL_MACHINE,  HKEY_USERS,
                  HKEY_PERFORMANCE_DATA, HKEY_CURRENT_CONFIG, HKEY_DYN_DATA,       HKEY_PERFORMANCE_TEXT,
                  HKEY_PERFORMANCE_NLSTEXT, (HKEY)(ULONG_PTR)0x80000009, (HKEY)(ULONG_PTR)0x8000000F,
                  (HKEY)(ULONG_PTR)0x80000050};
    for (unsigned i = 0; i < sizeof pre / sizeof pre[0]; i++) {
        HKEY k = 0;
        LONG r = RegOpenKeyExW(pre[i], L"", 0, KEY_READ, &k);
        head("predef-open", "");
        hex((ULONG_PTR)pre[i]);
        out(" ");
        dec(r);
        out(" same=");
        dec(k == pre[i]);
        out("\n");
        if (r == 0 && i != 4 && i != 7 && i != 8)
            obs_key_name("predef-name", "", k);
        if (k && k != pre[i])
            RegCloseKey(k);
        DWORD sk = 0;
        r = RegQueryInfoKeyW(pre[i], 0, 0, 0, &sk, 0, 0, 0, 0, 0, 0, 0);
        head("predef-info", "");
        hex((ULONG_PTR)pre[i]);
        out(" ");
        dec(r);
        out("\n");
    }
    obs("predef-close-hkcu", "", RegCloseKey(HKEY_CURRENT_USER));
    obs("predef-close-hkcu-again", "", RegCloseKey(HKEY_CURRENT_USER));
    HKEY k = 0;
    obs("predef-usable-after-close", "", RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_READ, &k));
    close_key(k);
    // Current config.
    k = 0;
    if (RegOpenKeyExW(HKEY_CURRENT_CONFIG, L"", 0, KEY_READ, &k) == 0) {
        obs_key_name("predef-current-config-name", "", k);
        RegCloseKey(k);
    }
    // RegOpenCurrentUser / RegOpenUserClassesRoot.
    k = 0;
    LONG r = RegOpenCurrentUser(KEY_READ, &k);
    obs("predef-open-current-user", "", r);
    if (k) {
        head("predef-open-current-user-name", "");
        ULONG len = 0;
        NTSTATUS s = NtQueryKey(k, 3, buf2, sizeof buf2, &len);
        hex((unsigned)s);
        out(" len=");
        dec(*(ULONG *)buf2 / 2);
        out("\n");
        obs("predef-open-current-user-is-predef", "", k == HKEY_CURRENT_USER);
        RegCloseKey(k);
    }
    HANDLE tok;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok)) {
        k = 0;
        r = RegOpenUserClassesRoot(tok, 0, KEY_READ, &k);
        obs("predef-open-user-classes-root", "", r);
        if (k) {
            ULONG len = 0;
            NTSTATUS s = NtQueryKey(k, 3, buf2, sizeof buf2, &len);
            head("predef-user-classes-root-name-tail", "");
            hex((unsigned)s);
            out(" ");
            ULONG n = *(ULONG *)buf2 / 2;
            WCHAR *w = (WCHAR *)(buf2 + 4);
            put_name(w + (n > 8 ? n - 8 : 0), n > 8 ? 8 : n);
            out("\n");
            RegCloseKey(k);
        }
        k = 0;
        r = RegOpenUserClassesRoot(tok, 1, KEY_READ, &k);
        obs("predef-open-user-classes-root-options-1", "", r);
        close_key(k);
        CloseHandle(tok);
    }
    // RegOverridePredefKey: HKCU to another key.
    HKEY target = mk(cu_root, L"override");
    r = RegOverridePredefKey(HKEY_CURRENT_USER, target);
    obs("predef-override", "", r);
    HKEY w = mk(HKEY_CURRENT_USER, L"written-through-override");
    close_key(w);
    r = RegOverridePredefKey(HKEY_CURRENT_USER, 0);
    obs("predef-override-restore", "", r);
    w = 0;
    obs("predef-override-landed", "", RegOpenKeyExW(target, L"written-through-override", 0, KEY_READ, &w));
    close_key(w);
    obs("predef-override-not-in-real-hkcu", "",
        RegOpenKeyExW(HKEY_CURRENT_USER, L"written-through-override", 0, KEY_READ, &w));
    obs("predef-override-bad-key", "", RegOverridePredefKey((HKEY)(ULONG_PTR)0x80000009, target));
    obs("predef-override-non-predef", "", RegOverridePredefKey(target, target));
    close_key(target);
    // RegConnectRegistry, local.
    k = 0;
    r = RegConnectRegistryW(0, HKEY_LOCAL_MACHINE, &k);
    obs2("predef-connect-null", "", r, k == HKEY_LOCAL_MACHINE);
    if (k) {
        obs_key_name("predef-connect-null-name", "", k);
        if (k != HKEY_LOCAL_MACHINE)
            RegCloseKey(k);
    }
    k = 0;
    r = RegConnectRegistryW(L"", HKEY_LOCAL_MACHINE, &k);
    obs("predef-connect-empty", "", r);
    close_key(k);
    k = 0;
    r = RegConnectRegistryW(0, HKEY_CURRENT_USER, &k);
    obs("predef-connect-hkcu", "", r);
    close_key(k);
    k = 0;
    r = RegConnectRegistryW(0, HKEY_CLASSES_ROOT, &k);
    obs("predef-connect-hkcr", "", r);
    close_key(k);
    k = 0;
    r = RegConnectRegistryW(0, HKEY_USERS, &k);
    obs("predef-connect-hku", "", r);
    close_key(k);
    k = 0;
    typedef LONG(WINAPI * connect_ex_fn)(LPCWSTR, HKEY, ULONG, PHKEY);
    connect_ex_fn cx = (connect_ex_fn)GetProcAddress(GetModuleHandleW(L"advapi32.dll"), "RegConnectRegistryExW");
    r = cx ? cx(0, HKEY_LOCAL_MACHINE, 0, &k) : -1;
    obs("predef-connect-ex-null", "", r);
    close_key(k);
}

// ------------------------------------------------------------ wow64

static void wow64_family(void) {
    WCHAR p[128];
    WCHAR *e = wput(p, L"SOFTWARE\\");
    wput(e, probe_name);
    HKEY k = 0;
    DWORD d = 0;
    LONG r = RegCreateKeyExW(HKEY_LOCAL_MACHINE, p, 0, 0, 0, KEY_ALL_ACCESS | KEY_WOW64_32KEY, 0, &k, &d);
    obs2("wow64-create-32", "", r, d);
    if (k) {
        obs_key_name("wow64-create-32-name", "", k);
        set_sz(k, L"view", L"32");
        RegCloseKey(k);
    }
    WCHAR q[160];
    e = wput(q, L"SOFTWARE\\WOW6432Node\\");
    wput(e, probe_name);
    k = 0;
    obs("wow64-found-under-wow6432node", "", RegOpenKeyExW(HKEY_LOCAL_MACHINE, q, 0, KEY_READ, &k));
    close_key(k);
    k = 0;
    obs("wow64-not-in-64-view", "", RegOpenKeyExW(HKEY_LOCAL_MACHINE, p, 0, KEY_READ, &k));
    close_key(k);
    k = 0;
    obs("wow64-both-flags", "",
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE", 0, KEY_READ | KEY_WOW64_32KEY | KEY_WOW64_64KEY, &k));
    close_key(k);
    // Which keys are redirected or shared.
    const WCHAR *probes[] = {L"SOFTWARE",
                             L"SOFTWARE\\Classes",
                             L"SOFTWARE\\Classes\\CLSID",
                             L"SOFTWARE\\Classes\\Interface",
                             L"SOFTWARE\\Microsoft",
                             L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion",
                             L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
                             L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
                             L"SOFTWARE\\Microsoft\\Cryptography",
                             L"SYSTEM",
                             L"SYSTEM\\CurrentControlSet",
                             L"SOFTWARE\\WOW6432Node",
                             L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"};
    for (unsigned i = 0; i < sizeof probes / sizeof probes[0]; i++) {
        k = 0;
        r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, probes[i], 0, KEY_READ | KEY_WOW64_32KEY, &k);
        head("wow64-open-32", "");
        put_name(probes[i], wlen(probes[i]));
        out(" ");
        dec(r);
        out(" ");
        if (k) {
            ULONG len = 0;
            NtQueryKey(k, 3, buf2, sizeof buf2, &len);
            put_name((WCHAR *)(buf2 + 4), *(ULONG *)buf2 / 2);
            RegCloseKey(k);
        }
        out("\n");
    }
    // HKCU and HKCR.
    k = 0;
    r = RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_READ | KEY_WOW64_32KEY, &k);
    obs("wow64-hkcu-software", "", r);
    if (k) {
        obs_key_name("wow64-hkcu-software-name", "", k);
        RegCloseKey(k);
    }
    k = 0;
    r = RegOpenKeyExW(HKEY_CLASSES_ROOT, L"CLSID", 0, KEY_READ | KEY_WOW64_32KEY, &k);
    obs("wow64-hkcr-clsid", "", r);
    if (k) {
        obs_key_name("wow64-hkcr-clsid-name", "", k);
        RegCloseKey(k);
    }
    // The flag on a handle: opening a relative subkey through a 32-bit handle.
    k = 0;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE", 0, KEY_READ | KEY_WOW64_32KEY, &k) == 0) {
        HKEY s = 0;
        r = RegOpenKeyExW(k, probe_name, 0, KEY_READ, &s);
        obs("wow64-relative-through-32-handle", "", r);
        close_key(s);
        RegCloseKey(k);
    }
    obs("wow64-delete-ex-32", "", RegDeleteKeyExW(HKEY_LOCAL_MACHINE, p, KEY_WOW64_32KEY, 0));
    obs("wow64-delete-ex-bad-reserved", "", RegDeleteKeyExW(HKEY_LOCAL_MACHINE, p, 0, 1));
    BOOL dis = 7;
    k = 0;
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE", 0, KEY_READ, &k);
    obs2("wow64-query-reflection", "", RegQueryReflectionKey(k, &dis), dis);
    obs("wow64-disable-reflection", "", RegDisableReflectionKey(k));
    close_key(k);
}

// ------------------------------------------------------------ notify

static HANDLE notify_key;
static LONG notify_result;
static DWORD WINAPI sync_notifier(void *p) {
    (void)p;
    notify_result = RegNotifyChangeKeyValue((HKEY)notify_key, FALSE, REG_NOTIFY_CHANGE_LAST_SET, 0, FALSE);
    return 0;
}

static void notify_family(void) {
    HKEY t = mk(cu_root, L"notify");
    if (!t)
        return;
    HKEY sub = mk(t, L"sub");
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    struct {
        const char *label;
        DWORD filter;
        BOOL tree;
        int action; // 0 set value on t, 1 create subkey of t, 2 set value on sub, 3 create under sub, 4 delete value, 5 security
    } cases[] = {
        {"lastset-own-value", REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0},
        {"name-own-value", REG_NOTIFY_CHANGE_NAME, FALSE, 0},
        {"name-new-subkey", REG_NOTIFY_CHANGE_NAME, FALSE, 1},
        {"lastset-new-subkey", REG_NOTIFY_CHANGE_LAST_SET, FALSE, 1},
        {"lastset-sub-value-no-tree", REG_NOTIFY_CHANGE_LAST_SET, FALSE, 2},
        {"lastset-sub-value-tree", REG_NOTIFY_CHANGE_LAST_SET, TRUE, 2},
        {"name-under-sub-no-tree", REG_NOTIFY_CHANGE_NAME, FALSE, 3},
        {"name-under-sub-tree", REG_NOTIFY_CHANGE_NAME, TRUE, 3},
        {"lastset-delete-value", REG_NOTIFY_CHANGE_LAST_SET, FALSE, 4},
        {"security-own", REG_NOTIFY_CHANGE_SECURITY, FALSE, 5},
        {"attributes-own-value", REG_NOTIFY_CHANGE_ATTRIBUTES, FALSE, 0},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        ResetEvent(e);
        LONG r = RegNotifyChangeKeyValue(t, cases[i].tree, cases[i].filter, e, TRUE);
        DWORD before = WaitForSingleObject(e, 0);
        switch (cases[i].action) {
        case 0:
            set_dw(t, L"x", i);
            break;
        case 1: {
            WCHAR n[8] = {L'n', (WCHAR)(L'a' + i), 0};
            close_key(mk(t, n));
            break;
        }
        case 2:
            set_dw(sub, L"y", i);
            break;
        case 3: {
            WCHAR n[8] = {L'm', (WCHAR)(L'a' + i), 0};
            close_key(mk(sub, n));
            break;
        }
        case 4:
            set_dw(t, L"del", 1);
            ResetEvent(e);
            RegNotifyChangeKeyValue(t, cases[i].tree, cases[i].filter, e, TRUE);
            RegDeleteValueW(t, L"del");
            break;
        case 5: {
            DWORD n = sizeof big;
            if (RegGetKeySecurity(t, DACL_SECURITY_INFORMATION, big, &n) == 0)
                RegSetKeySecurity(t, DACL_SECURITY_INFORMATION, big);
            break;
        }
        }
        DWORD after = WaitForSingleObject(e, 200);
        head("notify", cases[i].label);
        dec(r);
        out(" before=");
        dec(before == WAIT_OBJECT_0);
        out(" after=");
        dec(after == WAIT_OBJECT_0);
        out("\n");
        // A notification that did not fire is still pending: let it fire.
        set_dw(t, L"flush", i);
        close_key(mk(t, L"flushkey"));
        RegDeleteKeyW(t, L"flushkey");
        WaitForSingleObject(e, 200);
    }
    // One shot: a second change without re-arming.
    ResetEvent(e);
    RegNotifyChangeKeyValue(t, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    set_dw(t, L"one", 1);
    WaitForSingleObject(e, 200);
    ResetEvent(e);
    set_dw(t, L"two", 2);
    obs("notify-one-shot-second-change", "", WaitForSingleObject(e, 200) == WAIT_OBJECT_0);
    // Two notifications on one handle, two events.
    HANDLE e2 = CreateEventW(0, TRUE, FALSE, 0);
    ResetEvent(e);
    LONG r1 = RegNotifyChangeKeyValue(t, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    LONG r2 = RegNotifyChangeKeyValue(t, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e2, TRUE);
    set_dw(t, L"three", 3);
    head("notify-two-on-one-handle", "");
    dec(r1);
    out(" ");
    dec(r2);
    out(" ");
    dec(WaitForSingleObject(e, 200) == WAIT_OBJECT_0);
    out(" ");
    dec(WaitForSingleObject(e2, 200) == WAIT_OBJECT_0);
    out("\n");
    // Close the handle with a notification pending.
    HKEY c = 0;
    RegOpenKeyExW(t, L"", 0, KEY_NOTIFY, &c);
    ResetEvent(e);
    RegNotifyChangeKeyValue(c, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    RegCloseKey(c);
    obs("notify-close-signals", "", WaitForSingleObject(e, 200) == WAIT_OBJECT_0);
    // Delete the key with a notification pending.
    HKEY dk = mk(t, L"todelete");
    ResetEvent(e);
    RegNotifyChangeKeyValue(dk, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
    RegDeleteKeyW(t, L"todelete");
    obs("notify-delete-signals", "", WaitForSingleObject(e, 200) == WAIT_OBJECT_0);
    close_key(dk);
    // Bad arguments.
    obs("notify-async-null-event", "", RegNotifyChangeKeyValue(t, FALSE, REG_NOTIFY_CHANGE_NAME, 0, TRUE));
    obs("notify-bad-filter", "", RegNotifyChangeKeyValue(t, FALSE, 0x100, e, TRUE));
    obs("notify-zero-filter", "", RegNotifyChangeKeyValue(t, FALSE, 0, e, TRUE));
    obs("notify-thread-agnostic", "",
        RegNotifyChangeKeyValue(t, FALSE, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_THREAD_AGNOSTIC, e, TRUE));
    close_key(mk(t, L"agn"));
    RegDeleteKeyW(t, L"agn");
    // Synchronous wait in another thread.
    notify_key = t;
    notify_result = -1;
    HANDLE th = CreateThread(0, 0, sync_notifier, 0, 0, 0);
    Sleep(100);
    DWORD still = WaitForSingleObject(th, 0);
    set_dw(t, L"sync", 1);
    DWORD done = WaitForSingleObject(th, 2000);
    head("notify-sync", "");
    dec(still == WAIT_TIMEOUT);
    out(" ");
    dec(done == WAIT_OBJECT_0);
    out(" ");
    dec(notify_result);
    out("\n");
    CloseHandle(th);
    // NtNotifyChangeKey: the IOSB.
    IO_STATUS_BLOCK io;
    fill(&io, sizeof io, 0xCC);
    ResetEvent(e);
    NTSTATUS s = NtNotifyChangeKey(t, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
    head("notify-nt-async", "");
    hex((unsigned)s);
    out(" iosb-before=");
    put_bytes((unsigned char *)&io, sizeof io);
    set_dw(t, L"nt", 1);
    WaitForSingleObject(e, 500);
    out(" iosb-after=");
    put_bytes((unsigned char *)&io, sizeof io);
    out("\n");
    s = NtNotifyChangeKey(t, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, buf2, 64, TRUE);
    obs_hex("notify-nt-with-buffer", "", (unsigned)s);
    set_dw(t, L"nt", 2);
    WaitForSingleObject(e, 200);
    s = NtNotifyChangeKey(t, 0, 0, 0, 0, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
    obs_hex("notify-nt-null-iosb", "", (unsigned)s);
    s = NtNotifyChangeKey(t, 0, 0, 0, &io, 0x80000000, FALSE, 0, 0, TRUE);
    obs_hex("notify-nt-bad-filter", "", (unsigned)s);
    // Synchronous NtNotifyChangeKey with a zero timeout is impossible; skip.
    // Close with an NT notification pending: the IOSB status.
    c = 0;
    RegOpenKeyExW(t, L"", 0, KEY_NOTIFY, &c);
    fill(&io, sizeof io, 0xCC);
    ResetEvent(e);
    s = NtNotifyChangeKey(c, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
    RegCloseKey(c);
    WaitForSingleObject(e, 500);
    head("notify-nt-close", "");
    hex((unsigned)s);
    out(" ");
    put_bytes((unsigned char *)&io, sizeof io);
    out("\n");
    // NtNotifyChangeMultipleKeys with one subordinate.
    typedef NTSTATUS(NTAPI * multi_fn)(HANDLE, ULONG, OBJECT_ATTRIBUTES *, HANDLE, PVOID, PVOID, PIO_STATUS_BLOCK,
                                       ULONG, BOOLEAN, PVOID, ULONG, BOOLEAN);
    multi_fn mf = (multi_fn)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtNotifyChangeMultipleKeys");
    if (mf) {
        UNICODE_STRING u;
        us(&u, L"sub");
        OBJECT_ATTRIBUTES o;
        oa(&o, t, &u, OBJ_CI);
        ResetEvent(e);
        fill(&io, sizeof io, 0xCC);
        s = mf(t, 1, &o, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
        set_dw(sub, L"multi", 1);
        DWORD w = WaitForSingleObject(e, 500);
        head("notify-multiple", "");
        hex((unsigned)s);
        out(" ");
        dec(w == WAIT_OBJECT_0);
        out(" ");
        put_bytes((unsigned char *)&io, sizeof io);
        out("\n");
        s = mf(t, 2, &o, e, 0, 0, &io, REG_NOTIFY_CHANGE_LAST_SET, FALSE, 0, 0, TRUE);
        obs_hex("notify-multiple-count-2", "", (unsigned)s);
    }
    CloseHandle(e);
    CloseHandle(e2);
    close_key(sub);
    RegCloseKey(t);
}

// ------------------------------------------------------------ nt

static void nt_family(void) {
    HKEY t = mk(cu_root, L"nt");
    if (!t)
        return;
    // Absolute paths.
    WCHAR abs_[400];
    WCHAR *e = wput(abs_, L"\\Registry\\User\\");
    e = wput(e, user_sid);
    e = wput(e, L"\\Software\\");
    e = wput(e, probe_name);
    wput(e, L"\\nt\\Abs");
    UNICODE_STRING u;
    us(&u, abs_);
    OBJECT_ATTRIBUTES o;
    oa(&o, 0, &u, OBJ_CI);
    HANDLE h = 0;
    ULONG disp = 0;
    NTSTATUS s = NtCreateKey(&h, KEY_ALL_ACCESS, &o, 0, 0, 0, &disp);
    obs2("nt-create-absolute", "", (long long)(unsigned)s, disp);
    if (h)
        NtClose(h);
    // The same name upcased, without OBJ_CASE_INSENSITIVE.
    for (WCHAR *p = abs_; *p; p++)
        if (*p >= 'a' && *p <= 'z')
            *p -= 32;
    us(&u, abs_);
    oa(&o, 0, &u, 0);
    h = 0;
    s = NtOpenKey(&h, KEY_READ, &o);
    obs_hex("nt-open-upcased-no-ci", "", (unsigned)s);
    if (h)
        NtClose(h);
    const WCHAR *names[] = {L"\\Registry", L"\\REGISTRY\\MACHINE", L"\\Registry\\Machine\\", L"\\Registry\\User",
                            L"\\Registry\\Machine\\SOFTWARE\\..\\SOFTWARE", L"\\Registry\\\\Machine",
                            L"\\??\\HKLM", L"\\Registry\\Nonexistent", L"Registry\\Machine", L"\\registry\\machine\\software\\classes"};
    for (unsigned i = 0; i < sizeof names / sizeof names[0]; i++) {
        us(&u, names[i]);
        oa(&o, 0, &u, OBJ_CI);
        h = 0;
        s = NtOpenKey(&h, KEY_READ, &o);
        head("nt-open", "");
        put_name(names[i], wlen(names[i]));
        out(" ");
        hex((unsigned)s);
        out("\n");
        if (h) {
            obs_key_name("nt-open-name", "", h);
            NtClose(h);
        }
    }
    // Relative multi-component names.
    us(&u, L"missing\\child");
    oa(&o, t, &u, OBJ_CI);
    h = 0;
    s = NtCreateKey(&h, KEY_ALL_ACCESS, &o, 0, 0, 0, &disp);
    obs_hex("nt-create-missing-parent", "", (unsigned)s);
    if (h)
        NtClose(h);
    HKEY a = mk(t, L"a");
    close_key(a);
    us(&u, L"a\\b");
    oa(&o, t, &u, OBJ_CI);
    h = 0;
    s = NtCreateKey(&h, KEY_ALL_ACCESS, &o, 0, 0, 0, &disp);
    obs2("nt-create-two-levels-existing-parent", "", (long long)(unsigned)s, disp);
    if (h)
        NtClose(h);
    // Options.
    ULONG opts[] = {0, 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x80, 0xFFFFFFFF};
    for (unsigned i = 0; i < sizeof opts / sizeof opts[0]; i++) {
        WCHAR n[8] = {L'o', (WCHAR)(L'a' + i), 0};
        us(&u, n);
        oa(&o, t, &u, OBJ_CI);
        h = 0;
        s = NtCreateKey(&h, KEY_ALL_ACCESS, &o, 0, 0, opts[i], &disp);
        head("nt-create-options", "");
        hex(opts[i]);
        out(" ");
        hex((unsigned)s);
        out("\n");
        if (h)
            NtClose(h);
        h = 0;
        s = NtOpenKeyEx(&h, KEY_READ, &o, opts[i]);
        head("nt-openex-options", "");
        hex(opts[i]);
        out(" ");
        hex((unsigned)s);
        out("\n");
        if (h)
            NtClose(h);
    }
    // Title index and class.
    us(&u, L"titled");
    oa(&o, t, &u, OBJ_CI);
    UNICODE_STRING cls;
    us(&cls, L"Klass");
    h = 0;
    s = NtCreateKey(&h, KEY_ALL_ACCESS, &o, 5, &cls, 0, &disp);
    obs_hex("nt-create-titleindex", "", (unsigned)s);
    if (h) {
        ULONG rl = 0;
        NtQueryKey(h, 1, buf2, sizeof buf2, &rl); // KeyNodeInformation
        obs_bytes("nt-node-info", "", buf2, rl);
        NtClose(h);
    }
    // Bad object attributes.
    s = NtCreateKey(&h, KEY_ALL_ACCESS, 0, 0, 0, 0, &disp);
    obs_hex("nt-create-null-oa", "", (unsigned)s);
    oa(&o, t, 0, OBJ_CI);
    h = 0;
    s = NtOpenKey(&h, KEY_READ, &o);
    obs_hex("nt-open-null-name", "", (unsigned)s);
    if (h)
        NtClose(h);
    us(&u, L"");
    oa(&o, 0, &u, OBJ_CI);
    s = NtOpenKey(&h, KEY_READ, &o);
    obs_hex("nt-open-empty-no-root", "", (unsigned)s);
    us(&u, L"x");
    oa(&o, t, &u, OBJ_CI);
    o.Length = 0;
    s = NtOpenKey(&h, KEY_READ, &o);
    obs_hex("nt-open-bad-length", "", (unsigned)s);
    oa(&o, t, &u, OBJ_CI | 0x80000000);
    s = NtOpenKey(&h, KEY_READ, &o);
    obs_hex("nt-open-bad-attributes", "", (unsigned)s);
    UNICODE_STRING odd;
    odd.Buffer = (PWSTR)L"abc";
    odd.Length = 3;
    odd.MaximumLength = 8;
    oa(&o, t, &odd, OBJ_CI);
    s = NtOpenKey(&h, KEY_READ, &o);
    obs_hex("nt-open-odd-length", "", (unsigned)s);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    us(&u, L"x");
    oa(&o, ev, &u, OBJ_CI);
    s = NtOpenKey(&h, KEY_READ, &o);
    obs_hex("nt-open-event-root", "", (unsigned)s);
    CloseHandle(ev);
    s = NtOpenKey(0, KEY_READ, 0);
    obs_hex("nt-open-null-handle-ptr", "", (unsigned)s);
    // NtRenameKey.
    HKEY r1 = mk(t, L"ren1");
    HKEY r2 = mk(t, L"ren2");
    us(&u, L"REN2");
    obs_hex("nt-rename-collision", "", (unsigned)NtRenameKey(r1, &u));
    us(&u, L"REN1");
    obs_hex("nt-rename-same-other-case", "", (unsigned)NtRenameKey(r1, &u));
    obs_subkeys("nt-after-rename", "", t);
    us(&u, L"a\\b");
    obs_hex("nt-rename-backslash", "", (unsigned)NtRenameKey(r1, &u));
    us(&u, L"");
    obs_hex("nt-rename-empty", "", (unsigned)NtRenameKey(r1, &u));
    obs_hex("nt-rename-null", "", (unsigned)NtRenameKey(r1, 0));
    HKEY ro = 0;
    RegOpenKeyExW(t, L"ren2", 0, KEY_READ, &ro);
    us(&u, L"ren3");
    obs_hex("nt-rename-read-only-handle", "", (unsigned)NtRenameKey(ro, &u));
    close_key(ro);
    HKEY wr = 0;
    RegOpenKeyExW(t, L"ren2", 0, KEY_WRITE, &wr);
    obs_hex("nt-rename-write-handle", "", (unsigned)NtRenameKey(wr, &u));
    close_key(wr);
    close_key(r1);
    close_key(r2);
    // NtSetInformationKey.
    LARGE_INTEGER lw;
    lw.QuadPart = 0x01D0000000000000LL;
    s = NtSetInformationKey(t, KeyWriteTimeInformation, &lw, 8);
    FILETIME ft = last_write(t);
    head("nt-set-write-time", "");
    hex((unsigned)s);
    out(" ");
    hex(((unsigned long long)ft.dwHighDateTime << 32) | ft.dwLowDateTime);
    out("\n");
    s = NtSetInformationKey(t, KeyWriteTimeInformation, &lw, 4);
    obs_hex("nt-set-write-time-short", "", (unsigned)s);
    ULONG flags = 3;
    for (ULONG cls2 = 0; cls2 < 8; cls2++) {
        s = NtSetInformationKey(t, (KEY_SET_INFORMATION_CLASS)cls2, &flags, 4);
        head("nt-set-info-class", "");
        dec(cls2);
        out(" ");
        hex((unsigned)s);
        out("\n");
    }
    // Flags back.
    {
        ULONG rl = 0;
        s = NtQueryKey(t, 5, buf2, sizeof buf2, &rl);
        head("nt-flags-after-set", "");
        hex((unsigned)s);
        out(" ");
        put_bytes(buf2, rl);
        out("\n");
    }
    // NtQueryMultipleValueKey.
    set_sz(t, L"m1", L"one");
    set_dw(t, L"m2", 2);
    {
        UNICODE_STRING n1, n2, n3;
        us(&n1, L"m1");
        us(&n2, L"m2");
        us(&n3, L"absent");
        KEY_VALUE_ENTRY ents[3] = {{&n1, 0, 0, 0}, {&n2, 0, 0, 0}, {&n3, 0, 0, 0}};
        ULONG bl = 64, req = 0;
        fill(buf2, 64, 0xCC);
        s = NtQueryMultipleValueKey(t, ents, 2, buf2, &bl, &req);
        head("nt-query-multiple", "");
        hex((unsigned)s);
        out(" bl=");
        dec(bl);
        out(" req=");
        dec(req);
        for (int i = 0; i < 2; i++) {
            out(" ");
            dec(ents[i].DataLength);
            out("/");
            dec(ents[i].DataOffset);
            out("/");
            dec(ents[i].Type);
        }
        out(" ");
        put_bytes(buf2, 16);
        out("\n");
        bl = 4;
        s = NtQueryMultipleValueKey(t, ents, 2, buf2, &bl, &req);
        obs2("nt-query-multiple-small", "", (long long)(unsigned)s, req);
        bl = 64;
        s = NtQueryMultipleValueKey(t, ents, 3, buf2, &bl, &req);
        obs_hex("nt-query-multiple-missing", "", (unsigned)s);
    }
    // NtFlushKey, NtCompressKey, NtCompactKeys, NtQueryOpenSubKeys.
    obs_hex("nt-flush", "", (unsigned)NtFlushKey(t));
    obs_hex("nt-compress-nonroot", "", (unsigned)NtCompressKey(t));
    HANDLE ks[1] = {t};
    obs_hex("nt-compact", "", (unsigned)NtCompactKeys(1, ks));
    {
        us(&u, abs_);
        oa(&o, 0, &u, OBJ_CI);
        ULONG cnt = 0;
        s = NtQueryOpenSubKeys(&o, &cnt);
        obs2("nt-query-open-subkeys-nonroot", "", (long long)(unsigned)s, cnt);
    }
    // NtSetValueKey title index, NtDeleteValueKey of the default value.
    {
        UNICODE_STRING vn;
        us(&vn, L"ti");
        DWORD v = 1;
        obs_hex("nt-set-value-titleindex", "", (unsigned)NtSetValueKey(t, &vn, 9, REG_DWORD, &v, 4));
        ULONG rl = 0;
        NtQueryValueKey(t, &vn, 1, buf2, sizeof buf2, &rl);
        obs_bytes("nt-value-full-info", "", buf2, rl);
        UNICODE_STRING empty;
        us(&empty, L"");
        obs_hex("nt-delete-default-absent", "", (unsigned)NtDeleteValueKey(t, &empty));
        obs_hex("nt-set-value-null-name", "", (unsigned)NtSetValueKey(t, 0, 0, REG_DWORD, &v, 4));
        obs_hex("nt-set-value-null-data", "", (unsigned)NtSetValueKey(t, &vn, 0, REG_DWORD, 0, 4));
        obs_hex("nt-set-value-null-data-0", "", (unsigned)NtSetValueKey(t, &vn, 0, REG_DWORD, 0, 0));
    }
    RegCloseKey(t);
}

// ------------------------------------------------------------ tree

static void tree_family(void) {
    HKEY t = mk(cu_root, L"tree");
    if (!t)
        return;
    HKEY src = mk(t, L"src");
    set_sz(src, 0, L"def");
    set_dw(src, L"d", 1);
    HKEY s1 = mk(src, L"s1");
    set_dw(s1, L"x", 2);
    HKEY s2 = 0;
    RegCreateKeyExW(s1, L"s2", 0, (LPWSTR)L"klass", 0, KEY_ALL_ACCESS, 0, &s2, 0);
    HKEY sv = 0;
    RegCreateKeyExW(src, L"vol", 0, 0, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, 0, &sv, 0);
    close_key(sv);
    close_key(s2);
    close_key(s1);
    HKEY dst = mk(t, L"dst");
    set_dw(dst, L"pre", 9);
    LONG r = RegCopyTreeW(src, 0, dst);
    obs("tree-copy", "", r);
    obs_values("tree-copy-values", "", dst, 1);
    obs_subkeys("tree-copy-subkeys", "", dst);
    HKEY cs = 0;
    if (RegOpenKeyExW(dst, L"s1\\s2", 0, KEY_READ, &cs) == 0) {
        DWORD cl = 64;
        RegQueryInfoKeyW(cs, wbuf, &cl, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        obs_name("tree-copy-class", "", wbuf, cl);
        RegCloseKey(cs);
    }
    cs = 0;
    if (RegOpenKeyExW(dst, L"vol", 0, KEY_READ, &cs) == 0) {
        ULONG rl = 0;
        NtQueryKey(cs, 5, buf2, sizeof buf2, &rl);
        obs_bytes("tree-copy-volatile-flags", "", buf2, rl);
        RegCloseKey(cs);
    }
    r = RegCopyTreeW(src, L"s1", dst);
    obs("tree-copy-subkey", "", r);
    obs_subkeys("tree-copy-subkey-subkeys", "", dst);
    r = RegCopyTreeW(src, L"missing", dst);
    obs("tree-copy-missing", "", r);
    // Into itself.
    r = RegCopyTreeW(src, 0, s1 ? src : src);
    obs("tree-copy-onto-self", "", r);
    // RegDeleteTree.
    r = RegDeleteTreeW(dst, 0);
    obs("tree-delete-null", "", r);
    obs_values("tree-after-delete-null-values", "", dst, 0);
    obs_subkeys("tree-after-delete-null-subkeys", "", dst);
    r = RegDeleteTreeW(t, L"src");
    obs("tree-delete-named", "", r);
    HKEY gone = 0;
    obs("tree-src-gone", "", RegOpenKeyExW(t, L"src", 0, KEY_READ, &gone));
    close_key(gone);
    obs("tree-delete-missing", "", RegDeleteTreeW(t, L"missing"));
    obs("tree-src-handle-after", "", RegQueryValueExW(src, L"d", 0, 0, 0, 0));
    close_key(src);
    // RegSetKeyValue / RegDeleteKeyValue.
    r = RegSetKeyValueW(t, L"made\\by\\setkeyvalue", L"v", REG_SZ, L"x", 4);
    obs("tree-setkeyvalue-creates-path", "", r);
    r = RegSetKeyValueW(t, 0, L"v", REG_DWORD, "abcd", 4);
    obs("tree-setkeyvalue-null-subkey", "", r);
    r = RegDeleteKeyValueW(t, L"made\\by\\setkeyvalue", L"v");
    obs("tree-deletekeyvalue", "", r);
    r = RegDeleteKeyValueW(t, L"nope", L"v");
    obs("tree-deletekeyvalue-missing-key", "", r);
    // RegGetValue.
    set_sz(t, L"sz", L"abc");
    RegSetValueExW(t, L"sz-nonul", 0, REG_SZ, (const BYTE *)L"abc", 6);
    RegSetValueExW(t, L"exp", 0, REG_EXPAND_SZ, (const BYTE *)L"%SystemRoot%\\x", 30);
    set_dw(t, L"dw", 7);
    RegSetValueExW(t, L"qw", 0, REG_QWORD, (const BYTE *)"12345678", 8);
    RegSetValueExW(t, L"multi-nonul", 0, REG_MULTI_SZ, (const BYTE *)L"a\0b", 6);
    struct {
        const char *label;
        const WCHAR *name;
        DWORD flags;
        DWORD size;
    } g[] = {
        {"sz-any", L"sz", RRF_RT_ANY, 64},
        {"sz-as-dword", L"sz", RRF_RT_REG_DWORD, 64},
        {"sz-nonul", L"sz-nonul", RRF_RT_REG_SZ, 64},
        {"sz-nonul-exact", L"sz-nonul", RRF_RT_REG_SZ, 6},
        {"sz-nonul-plus2", L"sz-nonul", RRF_RT_REG_SZ, 8},
        {"sz-small", L"sz", RRF_RT_REG_SZ, 4},
        {"sz-small-zero", L"sz", RRF_RT_REG_SZ | RRF_ZEROONFAILURE, 4},
        {"exp", L"exp", RRF_RT_REG_SZ, 512},
        {"exp-as-expand", L"exp", RRF_RT_REG_EXPAND_SZ, 512},
        {"exp-noexpand", L"exp", RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, 512},
        {"exp-any-noexpand", L"exp", RRF_RT_ANY | RRF_NOEXPAND, 512},
        {"exp-small", L"exp", RRF_RT_REG_SZ, 10},
        {"dw", L"dw", RRF_RT_DWORD, 64},
        {"dw-small", L"dw", RRF_RT_DWORD, 2},
        {"qw", L"qw", RRF_RT_QWORD, 64},
        {"qw-as-dword", L"qw", RRF_RT_DWORD, 64},
        {"multi-nonul", L"multi-nonul", RRF_RT_REG_MULTI_SZ, 64},
        {"missing", L"missing", RRF_RT_ANY, 64},
        {"no-flags", L"sz", 0, 64},
        {"bad-flags", L"sz", 0x80000000 | RRF_RT_ANY, 64},
        {"subkey-wow", L"sz", RRF_RT_ANY | RRF_SUBKEY_WOW6432KEY, 64},
    };
    for (unsigned i = 0; i < sizeof g / sizeof g[0]; i++) {
        DWORD ty = 99, sz = g[i].size;
        fill(big, 64, 0xCC);
        r = RegGetValueW(t, 0, g[i].name, g[i].flags, &ty, big, &sz);
        head("tree-getvalue", g[i].label);
        dec(r);
        out(" type=");
        dec(ty);
        out(" size=");
        dec(sz);
        out(" ");
        put_bytes(big, sz <= 64 && r == 0 ? sz : 16);
        out("\n");
        sz = 0;
        r = RegGetValueW(t, 0, g[i].name, g[i].flags, 0, 0, &sz);
        head("tree-getvalue-size", g[i].label);
        dec(r);
        out(" ");
        dec(sz);
        out("\n");
    }
    // RegGetValue with a subkey path.
    DWORD sz = 64;
    r = RegGetValueW(t, L"made\\by", 0, RRF_RT_ANY, 0, big, &sz);
    obs("tree-getvalue-subkey-default-missing", "", r);
    // RegQueryMultipleValuesW.
    VALENTW ve[3];
    zero(ve, sizeof ve);
    ve[0].ve_valuename = (LPWSTR)L"sz";
    ve[1].ve_valuename = (LPWSTR)L"dw";
    ve[2].ve_valuename = (LPWSTR)L"qw";
    DWORD tot = 64;
    fill(big, 64, 0xCC);
    r = RegQueryMultipleValuesW(t, ve, 3, (LPWSTR)big, &tot);
    head("tree-query-multiple", "");
    dec(r);
    out(" tot=");
    dec(tot);
    for (int i = 0; i < 3; i++) {
        out(" ");
        dec(ve[i].ve_valuelen);
        out("/");
        dec((long long)(ve[i].ve_valueptr ? (unsigned char *)ve[i].ve_valueptr - big : -1));
        out("/");
        dec(ve[i].ve_type);
    }
    out("\n");
    tot = 4;
    r = RegQueryMultipleValuesW(t, ve, 3, (LPWSTR)big, &tot);
    obs2("tree-query-multiple-small", "", r, tot);
    tot = 64;
    r = RegQueryMultipleValuesW(t, ve, 3, 0, &tot);
    obs2("tree-query-multiple-null-buffer", "", r, tot);
    ve[1].ve_valuename = (LPWSTR)L"missing";
    tot = 64;
    r = RegQueryMultipleValuesW(t, ve, 3, (LPWSTR)big, &tot);
    obs("tree-query-multiple-missing", "", r);
    close_key(dst);
    RegCloseKey(t);
}

// ------------------------------------------------------------ security

static void put_sd(const unsigned char *sd) {
    SECURITY_DESCRIPTOR_CONTROL ctl = 0;
    DWORD rev = 0;
    GetSecurityDescriptorControl((PSECURITY_DESCRIPTOR)sd, &ctl, &rev);
    out("ctl=");
    hex(ctl);
    LPWSTR s = 0;
    if (ConvertSecurityDescriptorToStringSecurityDescriptorW(
            (PSECURITY_DESCRIPTOR)sd, SDDL_REVISION_1,
            OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, &s, 0)) {
        // Replace the user's SID text.
        out(" sddl=");
        unsigned n = wlen(s), ul = wlen(user_sid);
        for (unsigned i = 0; i < n; i++) {
            int match = ul && i + ul <= n;
            for (unsigned j = 0; match && j < ul; j++)
                match = s[i + j] == user_sid[j];
            if (match) {
                out("<user>");
                i += ul - 1;
            } else
                put_name(s + i, 1);
        }
        LocalFree(s);
    }
}

static void security_family(void) {
    HKEY t = mk(cu_root, L"sec");
    if (!t)
        return;
    SECURITY_INFORMATION infos[] = {OWNER_SECURITY_INFORMATION, GROUP_SECURITY_INFORMATION, DACL_SECURITY_INFORMATION,
                                    SACL_SECURITY_INFORMATION,
                                    OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION};
    for (unsigned i = 0; i < 5; i++) {
        DWORD n = 0;
        LONG r = RegGetKeySecurity(t, infos[i], 0, &n);
        DWORD n2 = sizeof big;
        LONG r2 = RegGetKeySecurity(t, infos[i], big, &n2);
        head("security-get", "");
        hex(infos[i]);
        out(" ");
        dec(r);
        out(" ");
        dec(n);
        out(" ");
        dec(r2);
        out(" ");
        if (r2 == 0)
            put_sd(big);
        out("\n");
    }
    // HKLM\SOFTWARE's and the probe root's.
    DWORD n = sizeof big;
    HKEY k = 0;
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE", 0, READ_CONTROL, &k);
    if (k && RegGetKeySecurity(k, OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                               big, &n) == 0) {
        head("security-hklm-software", "");
        put_sd(big);
        out("\n");
    }
    close_key(k);
    // Set a DACL and read it back; a child created after it.
    PSECURITY_DESCRIPTOR sd = 0;
    if (ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;OICI;KA;;;WD)(A;;KR;;;BA)", SDDL_REVISION_1, &sd,
                                                               0)) {
        LONG r = RegSetKeySecurity(t, DACL_SECURITY_INFORMATION, sd);
        obs("security-set-dacl", "", r);
        n = sizeof big;
        RegGetKeySecurity(t, DACL_SECURITY_INFORMATION, big, &n);
        head("security-after-set", "");
        put_sd(big);
        out("\n");
        HKEY c = mk(t, L"child");
        n = sizeof big;
        if (c && RegGetKeySecurity(c, DACL_SECURITY_INFORMATION, big, &n) == 0) {
            head("security-child-inherits", "");
            put_sd(big);
            out("\n");
        }
        close_key(c);
        r = RegSetKeySecurity(t, OWNER_SECURITY_INFORMATION, sd);
        obs("security-set-owner-missing", "", r);
        r = RegSetKeySecurity(t, 0, sd);
        obs("security-set-nothing", "", r);
        LocalFree(sd);
    }
    obs("security-set-null", "", RegSetKeySecurity(t, DACL_SECURITY_INFORMATION, 0));
    n = 4;
    obs("security-get-small", "", RegGetKeySecurity(t, DACL_SECURITY_INFORMATION, big, &n));
    obs("security-get-small-size", "", n);
    RegCloseKey(t);
}

// ------------------------------------------------------------ hive

static void dump_file(const char *label, const WCHAR *path, int full) {
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE) {
        obs("hive-dump-open", label, GetLastError());
        return;
    }
    LARGE_INTEGER sz;
    GetFileSizeEx(f, &sz);
    obs("hive-dump-size", label, sz.QuadPart);
    unsigned long long off = 0;
    unsigned long long h = 0xcbf29ce484222325ull;
    while (off < (unsigned long long)sz.QuadPart) {
        DWORD got = 0;
        if (!ReadFile(f, big, 4096, &got, 0) || got == 0)
            break;
        for (DWORD i = 0; i < got; i++) {
            h ^= big[i];
            h *= 0x100000001b3ull;
        }
        if (full) {
            for (DWORD i = 0; i < got; i += 64) {
                // Skip all-zero lines to keep the output short.
                int nz = 0;
                DWORD n = got - i < 64 ? got - i : 64;
                for (DWORD j = 0; j < n; j++)
                    nz |= big[i + j];
                if (!nz)
                    continue;
                head("hive-hex", label);
                hex(off + i);
                out(" ");
                put_hexbytes(big + i, n);
                out("\n");
            }
        } else {
            head("hive-page", label);
            hex(off);
            out(" ");
            put_hexbytes(big, 64);
            out("\n");
        }
        off += got;
    }
    obs_hex("hive-dump-fnv", label, h);
    CloseHandle(f);
}

static WCHAR hive_paths[8][MAX_PATH];

static const WCHAR *hpath(int i, const WCHAR *name) {
    WCHAR *d = wput(hive_paths[i], tmpdir);
    d = wput(d, probe_name);
    d = wput(d, L"-");
    wput(d, name);
    DeleteFileW(hive_paths[i]);
    return hive_paths[i];
}

static void fill_save_tree(HKEY t) {
    set_sz(t, 0, L"root default");
    set_dw(t, L"dw", 0x01020304);
    RegSetValueExW(t, L"tiny", 0, REG_BINARY, (const BYTE *)"ab", 2);
    RegSetValueExW(t, L"zero", 0, REG_BINARY, 0, 0);
    RegSetValueExW(t, L"qw", 0, REG_QWORD, (const BYTE *)"12345678", 8);
    set_sz(t, L"\u00c9t\u00e9", L"unicode name");
    for (unsigned i = 0; i < 3000; i++)
        big[i] = (unsigned char)(i * 7);
    RegSetValueExW(t, L"medium", 0, REG_BINARY, big, 3000);
    for (unsigned i = 0; i < 20000; i++)
        big[i] = (unsigned char)(i * 13 + 1);
    RegSetValueExW(t, L"bigdata", 0, REG_BINARY, big, 20000);
    HKEY a = 0;
    RegCreateKeyExW(t, L"Alpha", 0, (LPWSTR)L"AlphaClass", 0, KEY_ALL_ACCESS, 0, &a, 0);
    set_dw(a, L"a", 1);
    HKEY b = mk(a, L"beta");
    set_sz(b, L"s", L"deep");
    close_key(b);
    close_key(a);
    HKEY v = 0;
    RegCreateKeyExW(t, L"VolatileOne", 0, 0, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, 0, &v, 0);
    close_key(v);
    for (int i = 0; i < 30; i++) {
        WCHAR n[8] = {L'k', (WCHAR)(L'0' + i / 10), (WCHAR)(L'0' + i % 10), 0};
        close_key(mk(t, n));
    }
    HKEY l = 0;
    RegCreateKeyExW(t, L"LinkKey", 0, 0, REG_OPTION_CREATE_LINK, KEY_ALL_ACCESS | KEY_CREATE_LINK, 0, &l, 0);
    if (l) {
        RegSetValueExW(l, L"SymbolicLinkValue", 0, REG_LINK, (const BYTE *)L"\\Registry\\Machine\\SOFTWARE", 52);
        close_key(l);
    }
}

static void hive_family(void) {
    HKEY t = mk(cu_root, L"hive");
    if (!t)
        return;
    fill_save_tree(t);
    // Without the privilege.
    LONG r = RegSaveKeyW(t, hpath(0, L"nopriv.hiv"), 0);
    obs("hive-save-without-privilege", "", r);
    obs("hive-enable-backup", "", enable_privilege(L"SeBackupPrivilege"));
    obs("hive-enable-restore", "", enable_privilege(L"SeRestorePrivilege"));
    r = RegSaveKeyW(t, hpath(1, L"std.hiv"), 0);
    obs("hive-save", "", r);
    dump_file("std", hive_paths[1], 1);
    r = RegSaveKeyW(t, hive_paths[1], 0);
    obs("hive-save-existing", "", r);
    r = RegSaveKeyExW(t, hpath(2, L"latest.hiv"), 0, REG_LATEST_FORMAT);
    obs("hive-save-latest", "", r);
    dump_file("latest", hive_paths[2], 1);
    r = RegSaveKeyExW(t, hpath(3, L"nocomp.hiv"), 0, REG_NO_COMPRESSION);
    obs("hive-save-nocompression", "", r);
    dump_file("nocomp", hive_paths[3], 0);
    r = RegSaveKeyExW(t, hpath(4, L"bad.hiv"), 0, 3);
    obs("hive-save-flags-3", "", r);
    r = RegSaveKeyExW(t, hpath(4, L"bad.hiv"), 0, 8);
    obs("hive-save-flags-8", "", r);
    HKEY v = 0;
    RegOpenKeyExW(t, L"VolatileOne", 0, KEY_READ, &v);
    r = RegSaveKeyW(v, hpath(5, L"vol.hiv"), 0);
    obs("hive-save-volatile-key", "", r);
    close_key(v);
    // A key opened read-only.
    HKEY ro = 0;
    RegOpenKeyExW(t, L"Alpha", 0, KEY_READ, &ro);
    r = RegSaveKeyW(ro, hpath(6, L"ro.hiv"), 0);
    obs("hive-save-read-handle", "", r);
    close_key(ro);
    // RegLoadAppKey of the saved file.
    HKEY app = 0;
    r = RegLoadAppKeyW(hive_paths[1], &app, KEY_ALL_ACCESS, 0, 0);
    obs("hive-load-app", "", r);
    if (app) {
        obs_values("hive-load-app-values", "", app, 0);
        obs_subkeys("hive-load-app-subkeys", "", app);
        obs_key_name("hive-load-app-name-len", "", app);
        HKEY a = 0;
        if (RegOpenKeyExW(app, L"Alpha", 0, KEY_READ, &a) == 0) {
            DWORD cl = 64;
            RegQueryInfoKeyW(a, wbuf, &cl, 0, 0, 0, 0, 0, 0, 0, 0, 0);
            obs_name("hive-load-app-class", "", wbuf, cl);
            RegCloseKey(a);
        }
        a = 0;
        obs("hive-load-app-link", "", RegOpenKeyExW(app, L"LinkKey", REG_OPTION_OPEN_LINK_, KEY_READ, &a));
        if (a) {
            obs_values("hive-load-app-link-values", "", a, 1);
            RegCloseKey(a);
        }
        HKEY w = mk(app, L"written");
        obs("hive-load-app-write", "", w != 0);
        close_key(w);
        HKEY app2 = 0;
        r = RegLoadAppKeyW(hive_paths[1], &app2, KEY_READ, 0, 0);
        obs("hive-load-app-twice", "", r);
        close_key(app2);
        app2 = 0;
        r = RegLoadAppKeyW(hive_paths[1], &app2, KEY_READ, REG_PROCESS_APPKEY, 0);
        obs("hive-load-app-twice-process", "", r);
        close_key(app2);
        RegCloseKey(app);
        dump_file("after-app-write", hive_paths[1], 0);
    }
    // RegLoadAppKey of a missing file: it is created.
    app = 0;
    r = RegLoadAppKeyW(hpath(7, L"new-app.hiv"), &app, KEY_ALL_ACCESS, 0, 0);
    obs("hive-load-app-new", "", r);
    if (app) {
        obs_subkeys("hive-load-app-new-subkeys", "", app);
        RegCloseKey(app);
        dump_file("new-app", hive_paths[7], 1);
    }
    app = 0;
    r = RegLoadAppKeyW(L"C:\\Windows\\win.ini", &app, KEY_READ, 0, 0);
    obs("hive-load-app-not-a-hive", "", r);
    close_key(app);
    // RegLoadKey / RegUnLoadKey.
    WCHAR mount[64];
    WCHAR *d = wput(mount, probe_name);
    wput(d, L"-load");
    r = RegLoadKeyW(HKEY_LOCAL_MACHINE, mount, hive_paths[2]);
    obs("hive-load", "", r);
    if (r == 0) {
        HKEY m = 0;
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, mount, 0, KEY_ALL_ACCESS, &m);
        if (m) {
            obs_values("hive-load-values", "", m, 0);
            obs_subkeys("hive-load-subkeys", "", m);
            obs_key_name("hive-load-name", "", m);
            UNICODE_STRING u;
            WCHAR np[128];
            WCHAR *q = wput(np, L"\\Registry\\Machine\\");
            wput(q, mount);
            us(&u, np);
            OBJECT_ATTRIBUTES o;
            oa(&o, 0, &u, OBJ_CI);
            ULONG cnt = 0;
            NTSTATUS s = NtQueryOpenSubKeys(&o, &cnt);
            obs2("hive-open-subkeys", "", (long long)(unsigned)s, cnt);
            obs_hex("hive-compress-root", "", (unsigned)NtCompressKey(m));
            r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
            obs("hive-unload-while-open", "", r);
            r = RegDeleteKeyW(HKEY_LOCAL_MACHINE, mount);
            obs("hive-delete-root", "", r);
            RegCloseKey(m);
        }
        r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
        obs("hive-unload", "", r);
        r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
        obs("hive-unload-again", "", r);
    }
    r = RegLoadKeyW(HKEY_CURRENT_USER, mount, hive_paths[2]);
    obs("hive-load-under-hkcu", "", r);
    r = RegLoadKeyW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\x", hive_paths[2]);
    obs("hive-load-nested", "", r);
    r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, L"SOFTWARE");
    obs("hive-unload-software", "", r);
    // RegRestoreKey.
    HKEY rt = mk(t, L"restored");
    set_dw(rt, L"old", 1);
    close_key(mk(rt, L"oldkey"));
    r = RegRestoreKeyW(rt, hive_paths[1], 0);
    obs("hive-restore", "", r);
    obs_values("hive-restore-values", "", rt, 0);
    obs_subkeys("hive-restore-subkeys", "", rt);
    r = RegRestoreKeyW(rt, hive_paths[1], REG_FORCE_RESTORE);
    obs("hive-restore-force", "", r);
    r = RegRestoreKeyW(rt, hive_paths[1], REG_WHOLE_HIVE_VOLATILE);
    obs("hive-restore-volatile-nonroot", "", r);
    r = RegRestoreKeyW(rt, hpath(5, L"missing.hiv"), 0);
    obs("hive-restore-missing-file", "", r);
    HKEY rro = 0;
    RegOpenKeyExW(t, L"restored", 0, KEY_READ, &rro);
    r = RegRestoreKeyW(rro, hive_paths[1], 0);
    obs("hive-restore-read-handle", "", r);
    close_key(rro);
    close_key(rt);
    // RegReplaceKey on a loaded hive.
    r = RegLoadKeyW(HKEY_LOCAL_MACHINE, mount, hive_paths[2]);
    if (r == 0) {
        r = RegReplaceKeyW(HKEY_LOCAL_MACHINE, mount, hive_paths[3], hpath(6, L"replaced-old.hiv"));
        obs("hive-replace", "", r);
        r = RegUnLoadKeyW(HKEY_LOCAL_MACHINE, mount);
        obs("hive-unload-after-replace", "", r);
    }
    r = RegReplaceKeyW(t, 0, hive_paths[3], hpath(6, L"replaced-old2.hiv"));
    obs("hive-replace-nonroot", "", r);
    for (int i = 0; i < 8; i++)
        DeleteFileW(hive_paths[i]);
    RegCloseKey(t);
}

// ------------------------------------------------------------ misc

static void misc_family(void) {
    HMODULE adv = GetModuleHandleW(L"advapi32.dll");
    typedef LONG(WINAPI * ctx_fn)(HKEY, LPCWSTR, DWORD, LPWSTR, DWORD, REGSAM, const LPSECURITY_ATTRIBUTES, PHKEY,
                                  LPDWORD, HANDLE, PVOID);
    typedef LONG(WINAPI * otx_fn)(HKEY, LPCWSTR, DWORD, REGSAM, PHKEY, HANDLE, PVOID);
    typedef LONG(WINAPI * dtx_fn)(HKEY, LPCWSTR, REGSAM, DWORD, HANDLE, PVOID);
    ctx_fn ctx = (ctx_fn)GetProcAddress(adv, "RegCreateKeyTransactedW");
    otx_fn otx = (otx_fn)GetProcAddress(adv, "RegOpenKeyTransactedW");
    dtx_fn dtx = (dtx_fn)GetProcAddress(adv, "RegDeleteKeyTransactedW");
    HKEY k = 0;
    DWORD d = 0;
    LONG r = ctx ? ctx(cu_root, L"tx", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, &d, (HANDLE)(ULONG_PTR)0x1234, 0) : -1;
    obs("misc-create-transacted-bad", "", r);
    close_key(k);
    k = 0;
    r = ctx ? ctx(cu_root, L"tx", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, &d, 0, 0) : -1;
    obs("misc-create-transacted-null", "", r);
    close_key(k);
    k = 0;
    r = otx ? otx(cu_root, L"", 0, KEY_READ, &k, 0, 0) : -1;
    obs("misc-open-transacted-null", "", r);
    close_key(k);
    r = dtx ? dtx(cu_root, L"tx", 0, 0, 0, 0) : -1;
    obs("misc-delete-transacted-null", "", r);
    obs("misc-disable-predefined-cache", "", RegDisablePredefinedCache());
    typedef LONG(WINAPI * dpc_fn)(void);
    dpc_fn dpc = (dpc_fn)GetProcAddress(adv, "RegDisablePredefinedCacheEx");
    obs("misc-disable-predefined-cache-ex", "", dpc ? dpc() : -1);
    // Flush of a predefined handle and of HKLM.
    obs("misc-flush-hkcu", "", RegFlushKey(HKEY_CURRENT_USER));
    obs("misc-flush-hklm", "", RegFlushKey(HKEY_LOCAL_MACHINE));
}

// ------------------------------------------------------------ connect

static void connect_family(void) {
    HKEY k = 0;
    LONG r;
    WCHAR cn[MAX_COMPUTERNAME_LENGTH + 4] = L"\\\\";
    DWORD cnl = MAX_COMPUTERNAME_LENGTH + 1;
    GetComputerNameW(cn + 2, &cnl);
    r = RegConnectRegistryW(cn, HKEY_LOCAL_MACHINE, &k);
    obs("predef-connect-own-name", "", r);
    close_key(k);
    k = 0;
    r = RegConnectRegistryW(cn + 2, HKEY_LOCAL_MACHINE, &k);
    obs("predef-connect-own-name-no-slashes", "", r);
    close_key(k);
    k = 0;
}

// ------------------------------------------------------------ runner

static DWORD WINAPI family_thread(void *f) {
    ((void (*)(void))f)();
    return 0;
}

/// Run one family in its own thread, at most 60 s. False if it did not end:
/// the probe stops there (a call stuck in the kernel may hold locks the
/// next families need).
static int family(const char *name, void (*f)(void)) {
    head("begin", name);
    out("\n");
    HANDLE th = CreateThread(0, 0, family_thread, (void *)f, 0, 0);
    if (!th) {
        obs("family-thread-error", name, GetLastError());
        return 1;
    }
    DWORD w = WaitForSingleObject(th, 60000);
    CloseHandle(th);
    if (w != WAIT_OBJECT_0) {
        obs("family-timeout", name, w);
        return 0;
    }
    return 1;
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    NtCompactKeys_ = (compact_fn)GetProcAddress(nt, "NtCompactKeys");
    NtCompressKey_ = (compress_fn)GetProcAddress(nt, "NtCompressKey");
    NtQueryOpenSubKeys_ = (open_subkeys_fn)GetProcAddress(nt, "NtQueryOpenSubKeys");
    DWORD n = GetTempPathW(MAX_PATH, tmpdir);
    (void)n;
    WCHAR *d = wput(probe_name, L"mwprobe-");
    wnum(d, GetCurrentProcessId());
    WCHAR p[128];
    WCHAR *e = wput(p, L"Software\\");
    wput(e, probe_name);
    cu_root = mk(HKEY_CURRENT_USER, p);
    e = wput(p, L"SOFTWARE\\");
    wput(e, probe_name);
    lm_root = mk(HKEY_LOCAL_MACHINE, p);
    obs("env-roots", "", (cu_root != 0) + 2 * (lm_root != 0));
    int ok = family("env", env_family) && family("layout", layout_family);
    if (ok && cu_root) {
        ok = family("order", order_family) && family("lastwrite", lastwrite_family) &&
             family("limits", limits_family) && family("volatile", volatile_family) &&
             family("deleted", deleted_family) && family("access", access_family) &&
             family("buffers", buffers_family) && family("ansi", ansi_family) &&
             family("default", default_family) && family("predef", predef_family) &&
             family("wow64", wow64_family) && family("notify", notify_family) && family("nt", nt_family) &&
             family("tree", tree_family) && family("security", security_family) &&
             family("hive", hive_family) && family("misc", misc_family) && family("connect", connect_family);
        RegCloseKey(cu_root);
    }
    if (!ok) {
        out("m9 registry probe: incomplete\n");
        ExitProcess(0);
    }
    // Cleanup.
    e = wput(p, L"Software\\");
    wput(e, probe_name);
    obs("cleanup-hkcu-tree", "", RegDeleteTreeW(HKEY_CURRENT_USER, p));
    obs("cleanup-hkcu-key", "", RegDeleteKeyW(HKEY_CURRENT_USER, p));
    if (lm_root)
        RegCloseKey(lm_root);
    e = wput(p, L"SOFTWARE\\");
    wput(e, probe_name);
    obs("cleanup-hklm-tree", "", RegDeleteTreeW(HKEY_LOCAL_MACHINE, p));
    obs("cleanup-hklm-key", "", RegDeleteKeyW(HKEY_LOCAL_MACHINE, p));
    out("m9 registry probe: done\n");
    ExitProcess(0);
}
