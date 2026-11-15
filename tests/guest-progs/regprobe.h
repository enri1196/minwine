// Shared by the M9 Task 19 registry probes (m9_registry_probe.c,
// m9_registry_hive_probe.c): output helpers, NT declarations, key helpers.
// Every program includes it once; not every program uses every helper.

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wunused-variable"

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

static WCHAR user_sid[256];

// ------------------------------------------------------------ runner

static DWORD WINAPI family_thread(void *f) {
    ((void (*)(void))f)();
    return 0;
}

/// Run one family in its own thread, at most 60 s, after a "begin" line.
/// False if it did not end: the probe stops there (a call stuck in the
/// kernel may hold locks the next families need).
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

#pragma clang diagnostic pop
