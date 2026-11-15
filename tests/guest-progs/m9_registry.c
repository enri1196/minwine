// level: kernel32-only
// link: advapi32 ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 19 (D304 to D309): the registry, self-checking. Every expected
// value is one native runs r3 to r6 printed (docs/m9-evidence/task19-*).
// It prints "FAIL <name> <got> <expected>" for each failed check,
// "observe <name> <value>" for values left to compare, "<family>: ok|fail"
// per family and "m9 registry: pass|fail"; its exit code is the number of
// failures. Its keys are HKCU\Software\mwreg-<pid>, HKLM\SOFTWARE\mwreg-<pid>
// and HKCU/HKLM Classes\.mwreg-<pid>; each family removes what it made.
// Families:
// - values: create and open dispositions, REG_SZ sizes, ERROR_MORE_DATA,
//   argument errors, value order, the default value;
// - order: subkeys by upcased name then volatile ones, RegEnumKeyEx's
//   room for the NUL, the end;
// - times: a parent's last write time moves on a subkey's create and not
//   on the subkey's values;
// - limits: key and value name lengths, a leading backslash;
// - deleted: a deleted key's handle, a key with subkeys;
// - getvalue: RegGetValueW's sizes, terminators, types and expansion;
// - ansi: the A functions' conversions and sizes;
// - win31: RegQueryValue/RegSetValue/RegOpenKey/RegCreateKey;
// - predef: predefined handles, override, connect, HKCR's halves;
// - wow64: KEY_WOW64_32KEY's redirection;
// - notify: RegNotifyChangeKeyValue, asynchronous and synchronous, and a
//   change another process (a child of this one) makes;
// - hive: RegSaveKeyEx, RegLoadAppKey, RegRestoreKey, RegLoadKey and
//   NtUnloadKey (the privileges are enabled where the system has them);
// - misc: transactions, reflection, the predefined cache.
// No call blocks without a bound.

#include "k32.h"
#include <winternl.h>

NTSTATUS NTAPI NtQueryKey(HANDLE, ULONG, PVOID, ULONG, PULONG);
NTSTATUS NTAPI NtUnloadKey(POBJECT_ATTRIBUTES);

static WCHAR exe[MAX_PATH];
static WCHAR cmd[1024];
static WCHAR name[64];      // mwreg-<pid>
static WCHAR sw_name[96];   // Software\mwreg-<pid>
static WCHAR cls_name[64];  // .mwreg-<pid>
static WCHAR tmpdir[MAX_PATH];
static unsigned char big[4096];
static WCHAR wbuf[20000];
static int failures;

// ------------------------------------------------------------ helpers

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static void fill(void *p, unsigned n, unsigned char v) {
    for (unsigned i = 0; i < n; i++)
        ((unsigned char *)p)[i] = v;
}

static int same_bytes(const void *a, const void *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (((const unsigned char *)a)[i] != ((const unsigned char *)b)[i])
            return 0;
    return 1;
}

static unsigned wlen(const WCHAR *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static WCHAR *wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static WCHAR *wnum(WCHAR *d, unsigned long long v) {
    WCHAR b[24];
    int n = 0;
    do {
        b[n++] = L'0' + v % 10;
        v /= 10;
    } while (v);
    while (n)
        *d++ = b[--n];
    *d = 0;
    return d;
}

static void expect(const char *what, long long got, long long want) {
    if (got == want)
        return;
    failures++;
    out("FAIL ");
    out(what);
    out(" ");
    dec(got);
    out(" ");
    dec(want);
    out("\n");
}

static void expect_bytes(const char *what, const void *got, const void *want, unsigned n) {
    if (same_bytes(got, want, n))
        return;
    failures++;
    out("FAIL ");
    out(what);
    out(" ");
    for (unsigned i = 0; i < n; i++) {
        const char *h = "0123456789abcdef";
        char c[2] = {h[((const unsigned char *)got)[i] >> 4], h[((const unsigned char *)got)[i] & 15]};
        out_n(c, 2);
    }
    out("\n");
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

static void family(const char *f, int before) {
    out(f);
    out(failures == before ? ": ok\n" : ": fail\n");
}

/// A key's NT name (KeyNameInformation) in `wbuf`; its units.
static unsigned nt_name(HKEY k) {
    ULONG rl = 0;
    zero(wbuf, sizeof wbuf);
    if (NtQueryKey(k, 3, wbuf, sizeof wbuf - 2, &rl) != 0)
        return 0;
    unsigned n = *(ULONG *)wbuf / 2;
    for (unsigned i = 0; i < n; i++)
        wbuf[i] = wbuf[2 + i];
    wbuf[n] = 0;
    return n;
}

/// Does `s` end with `tail`, ignoring ASCII case?
static int ends_with(const WCHAR *s, unsigned n, const WCHAR *tail) {
    unsigned t = wlen(tail);
    if (t > n)
        return 0;
    for (unsigned i = 0; i < t; i++) {
        WCHAR a = s[n - t + i], b = tail[i];
        if (a >= L'a' && a <= L'z')
            a -= 32;
        if (b >= L'a' && b <= L'z')
            b -= 32;
        if (a != b)
            return 0;
    }
    return 1;
}

static HKEY mk(HKEY root, const WCHAR *sub, DWORD options) {
    HKEY k = 0;
    LSTATUS r = RegCreateKeyExW(root, sub, 0, 0, options, KEY_ALL_ACCESS, 0, &k, 0);
    expect("mk", r, 0);
    return k;
}

static void set_sz(HKEY k, const WCHAR *n, const WCHAR *v) {
    RegSetValueExW(k, n, 0, REG_SZ, (const BYTE *)v, 2 * (wlen(v) + 1));
}

static void set_dw(HKEY k, const WCHAR *n, DWORD v) {
    RegSetValueExW(k, n, 0, REG_DWORD, (const BYTE *)&v, 4);
}

static HKEY cu;  // HKCU\Software\mwreg-<pid>

// ------------------------------------------------------------ families

static void values_family(void) {
    DWORD disp = 0;
    HKEY k = 0;
    expect("values-create", RegCreateKeyExW(cu, L"v", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, &disp), 0);
    expect("values-create-disposition", disp, REG_CREATED_NEW_KEY);
    HKEY again = 0;
    expect("values-open-existing", RegCreateKeyExW(cu, L"V", 0, 0, 0, KEY_READ, 0, &again, &disp), 0);
    expect("values-open-existing-disposition", disp, REG_OPENED_EXISTING_KEY);
    RegCloseKey(again);
    set_sz(k, L"sz", L"hello");
    // r3 buf-query-sz: 12 bytes; a smaller buffer copies nothing.
    DWORD t = 99, sz = 11;
    fill(big, 32, 0xCC);
    expect("values-query-small", RegQueryValueExW(k, L"sz", 0, &t, big, &sz), ERROR_MORE_DATA);
    expect("values-query-small-size", sz, 12);
    expect("values-query-small-type", t, REG_SZ);
    expect("values-query-small-untouched", big[0], 0xCC);
    sz = 12;
    expect("values-query", RegQueryValueExW(k, L"SZ", 0, &t, big, &sz), 0);
    expect_bytes("values-query-bytes", big, L"hello", 12);
    sz = 0;
    expect("values-query-size-only", RegQueryValueExW(k, L"sz", 0, 0, 0, &sz), 0);
    expect("values-query-size-only-size", sz, 12);
    sz = 77;
    expect("values-query-missing", RegQueryValueExW(k, L"missing", 0, 0, big, &sz), ERROR_FILE_NOT_FOUND);
    expect("values-query-missing-size", sz, 77);
    expect("values-query-data-no-size", RegQueryValueExW(k, L"sz", 0, 0, big, 0), ERROR_INVALID_PARAMETER);
    DWORD res = 0;
    sz = 64;
    expect("values-query-reserved", RegQueryValueExW(k, L"sz", &res, 0, big, &sz), ERROR_INVALID_PARAMETER);
    expect("values-set-null-data", RegSetValueExW(k, L"x", 0, REG_BINARY, 0, 4), ERROR_NOACCESS);
    // Values keep creation order; a replace keeps place and spelling (r3).
    set_dw(k, L"b", 1);
    set_dw(k, L"A", 2);
    set_dw(k, L"B", 3);
    const WCHAR *want[] = {L"sz", L"b", L"A"};
    for (DWORD i = 0; i < 3; i++) {
        DWORD cch = 64;
        WCHAR n[64];
        expect("values-enum", RegEnumValueW(k, i, n, &cch, 0, 0, 0, 0), 0);
        expect("values-enum-order", cch == wlen(want[i]) && same_bytes(n, want[i], 2 * cch), 1);
    }
    DWORD cch = 64, v = 0;
    WCHAR n[64];
    sz = 4;
    expect("values-enum-replaced", RegEnumValueW(k, 1, n, &cch, 0, &t, (BYTE *)&v, &sz), 0);
    expect("values-enum-replaced-data", v, 3);
    cch = 64;
    expect("values-enum-end", RegEnumValueW(k, 4, n, &cch, 0, 0, 0, 0), ERROR_NO_MORE_ITEMS);
    // The default value: absent, then set.
    sz = 64;
    expect("values-default-absent", RegQueryValueExW(k, 0, 0, 0, big, &sz), ERROR_FILE_NOT_FOUND);
    sz = 64;
    expect("values-default-absent-empty-name", RegQueryValueExW(k, L"", 0, 0, big, &sz), ERROR_FILE_NOT_FOUND);
    set_sz(k, 0, L"def");
    sz = 64;
    expect("values-default", RegQueryValueExW(k, L"", 0, 0, big, &sz), 0);
    expect("values-default-size", sz, 8);
    expect("values-delete", RegDeleteValueW(k, L"A"), 0);
    expect("values-delete-again", RegDeleteValueW(k, L"a"), ERROR_FILE_NOT_FOUND);
    // RegQueryInfoKey: counts and maxima (names in units).
    DWORD subkeys = 9, values = 9, maxname = 9, maxdata = 9;
    expect("values-info", RegQueryInfoKeyW(k, 0, 0, 0, &subkeys, 0, 0, &values, &maxname, &maxdata, 0, 0), 0);
    expect("values-info-subkeys", subkeys, 0);
    expect("values-info-values", values, 3);
    expect("values-info-maxname", maxname, 2);
    expect("values-info-maxdata", maxdata, 12);
    expect("values-info-reserved", RegQueryInfoKeyW(k, 0, 0, &res, 0, 0, 0, 0, 0, 0, 0, 0), ERROR_INVALID_PARAMETER);
    RegCloseKey(k);
    expect("values-open-null-result", RegOpenKeyExW(cu, L"v", 0, KEY_READ, 0), ERROR_INVALID_PARAMETER);
    expect("values-create-null-result", RegCreateKeyExW(cu, L"v", 0, 0, 0, KEY_READ, 0, 0, 0), ERROR_BADKEY);
    expect("values-create-null-name", RegCreateKeyExW(cu, 0, 0, 0, 0, KEY_READ, 0, &k, 0), ERROR_BADKEY);
    expect("values-delete-key", RegDeleteKeyW(cu, L"v"), 0);
}

static void order_family(void) {
    HKEY o = mk(cu, L"order", 0);
    static const WCHAR *const names[] = {L"b", L"a", L"c", L"a2", L"B1", L"0"};
    static const DWORD volatile_[] = {1, 0, 0, 1, 0, 1};
    for (int i = 0; i < 6; i++)
        RegCloseKey(mk(o, names[i], volatile_[i] ? REG_OPTION_VOLATILE : 0));
    // Persistent ones by upcased name, then volatile ones (r3, r4).
    static const WCHAR *const want[] = {L"a", L"B1", L"c", L"0", L"a2", L"b"};
    for (DWORD i = 0; i < 6; i++) {
        WCHAR n[16];
        DWORD cch = 16;
        LSTATUS r = RegEnumKeyExW(o, i, n, &cch, 0, 0, 0, 0);
        expect("order-enum", r, 0);
        expect("order-enum-name", r == 0 && cch == wlen(want[i]) && same_bytes(n, want[i], 2 * cch), 1);
    }
    WCHAR n[16];
    DWORD cch = 16;
    expect("order-end", RegEnumKeyExW(o, 6, n, &cch, 0, 0, 0, 0), ERROR_NO_MORE_ITEMS);
    // Room for the NUL is needed (r3 buf-enumkey-exact-no-nul).
    RegCloseKey(mk(o, L"zzzzzz", 0));
    cch = 6;
    expect("order-exact-no-nul", RegEnumKeyExW(o, 3, n, &cch, 0, 0, 0, 0), ERROR_MORE_DATA);
    cch = 7;
    expect("order-exact", RegEnumKeyExW(o, 3, n, &cch, 0, 0, 0, 0), 0);
    expect("order-exact-cch", cch, 6);
    HKEY v = 0;
    RegOpenKeyExW(o, L"b", 0, KEY_ALL_ACCESS, &v);
    HKEY p = 0;
    expect("order-child-of-volatile", RegCreateKeyExW(v, L"p", 0, 0, 0, KEY_ALL_ACCESS, 0, &p, 0), 1021);
    RegCloseKey(v);
    RegCloseKey(o);
    expect("order-delete-tree", RegDeleteTreeW(cu, L"order"), 0);
    expect("order-gone", RegOpenKeyExW(cu, L"order", 0, KEY_READ, &o), ERROR_FILE_NOT_FOUND);
}

static ULONGLONG write_time(HKEY k) {
    FILETIME ft = {0, 0};
    RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &ft);
    return ((ULONGLONG)ft.dwHighDateTime << 32) | ft.dwLowDateTime;
}

static void times_family(void) {
    HKEY t = mk(cu, L"times", 0);
    ULONGLONG t0 = write_time(t);
    Sleep(30);
    HKEY c = mk(t, L"child", 0);
    ULONGLONG t1 = write_time(t);
    expect("times-create-moves-parent", t1 > t0, 1);
    Sleep(30);
    set_dw(c, L"x", 1);
    expect("times-child-value-keeps-parent", write_time(t) == t1, 1);
    ULONGLONG c0 = write_time(c);
    Sleep(30);
    set_dw(c, L"x", 1);
    expect("times-identical-reset-keeps", write_time(c) == c0, 1);
    set_dw(c, L"x", 2);
    expect("times-value-moves-key", write_time(c) > c0, 1);
    RegCloseKey(c);
    RegCloseKey(t);
    RegDeleteTreeW(cu, L"times");
}

static void limits_family(void) {
    HKEY l = mk(cu, L"limits", 0), k = 0;
    for (int i = 0; i < 257; i++)
        wbuf[i] = L'k';
    wbuf[256] = 0;
    expect("limits-key-256", RegCreateKeyExW(l, wbuf, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0), 0);
    RegCloseKey(k);
    wbuf[256] = L'k';
    wbuf[257] = 0;
    expect("limits-key-257", RegCreateKeyExW(l, wbuf, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0), ERROR_INVALID_PARAMETER);
    for (int i = 0; i < 16384; i++)
        wbuf[i] = L'v';
    wbuf[16383] = 0;
    DWORD one = 1;
    expect("limits-value-16383", RegSetValueExW(l, wbuf, 0, REG_DWORD, (BYTE *)&one, 4), 0);
    wbuf[16383] = L'v';
    wbuf[16384] = 0;
    expect("limits-value-16384", RegSetValueExW(l, wbuf, 0, REG_DWORD, (BYTE *)&one, 4), ERROR_INVALID_PARAMETER);
    expect("limits-leading-backslash", RegOpenKeyExW(l, L"\\x", 0, KEY_READ, &k), ERROR_BAD_PATHNAME);
    expect("limits-create-leading-backslash", RegCreateKeyExW(l, L"\\x", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0),
          ERROR_BAD_PATHNAME);
    // Empty components are skipped (r3).
    expect("limits-double-separator", RegCreateKeyExW(l, L"a\\\\b\\", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0), 0);
    unsigned n = nt_name(k);
    expect("limits-double-separator-name", ends_with(wbuf, n, L"\\limits\\a\\b"), 1);
    RegCloseKey(k);
    RegCloseKey(l);
    RegDeleteTreeW(cu, L"limits");
}

static void deleted_family(void) {
    HKEY d = mk(cu, L"deleted", 0);
    HKEY c = mk(d, L"c", 0);
    expect("deleted-with-subkeys", RegDeleteKeyW(cu, L"deleted"), ERROR_ACCESS_DENIED);
    expect("deleted-child", RegDeleteKeyW(d, L"c"), 0);
    expect("deleted-set", RegSetValueExW(c, L"v", 0, REG_BINARY, (const BYTE *)"x", 1), 1018);
    expect("deleted-create-below", RegCreateKeyExW(c, L"x", 0, 0, 0, KEY_ALL_ACCESS, 0, &d, 0), 1018);
    RegCloseKey(c);
    expect("deleted-parent", RegDeleteKeyExW(cu, L"deleted", 0, 0), 0);
}

static void getvalue_family(void) {
    HKEY t = mk(cu, L"get", 0);
    set_sz(t, L"sz", L"abc");
    RegSetValueExW(t, L"sz-nonul", 0, REG_SZ, (const BYTE *)L"abc", 6);
    RegSetValueExW(t, L"exp", 0, REG_EXPAND_SZ, (const BYTE *)L"%SystemRoot%\\x", 30);
    set_dw(t, L"dw", 7);
    RegSetValueExW(t, L"qw", 0, REG_QWORD, (const BYTE *)"12345678", 8);
    RegSetValueExW(t, L"multi-nonul", 0, REG_MULTI_SZ, (const BYTE *)L"a\0b", 6);
    // r3 tree-getvalue: (status, type, size) with a buffer, then the size query.
    struct {
        const char *label;
        const WCHAR *name;
        DWORD flags, size;
        LSTATUS r;
        DWORD type, got, rq, query;
    } g[] = {
        {"sz-any", L"sz", RRF_RT_ANY, 64, 0, 1, 8, 0, 10},
        {"sz-as-dword", L"sz", RRF_RT_REG_DWORD, 64, 1630, 1, 8, 1630, 10},
        {"sz-nonul", L"sz-nonul", RRF_RT_REG_SZ, 64, 0, 1, 8, 0, 10},
        {"sz-nonul-exact", L"sz-nonul", RRF_RT_REG_SZ, 6, 234, 1, 10, 0, 10},
        {"sz-nonul-plus2", L"sz-nonul", RRF_RT_REG_SZ, 8, 0, 1, 8, 0, 10},
        {"sz-small", L"sz", RRF_RT_REG_SZ, 4, 234, 1, 10, 0, 10},
        {"exp", L"exp", RRF_RT_REG_SZ, 512, 0, 1, 30, 0, 30},
        {"exp-as-expand", L"exp", RRF_RT_REG_EXPAND_SZ, 512, 1630, 1, 30, 1630, 30},
        {"exp-noexpand", L"exp", RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, 512, 0, 2, 30, 0, 32},
        {"exp-small", L"exp", RRF_RT_REG_SZ, 10, 234, 1, 30, 0, 30},
        {"dw", L"dw", RRF_RT_DWORD, 64, 0, 4, 4, 0, 4},
        {"dw-small", L"dw", RRF_RT_DWORD, 2, 234, 4, 4, 0, 4},
        {"qw-as-dword", L"qw", RRF_RT_DWORD, 64, 1630, 11, 8, 1630, 8},
        {"multi-nonul", L"multi-nonul", RRF_RT_REG_MULTI_SZ, 64, 0, 7, 10, 0, 12},
        {"missing", L"missing", RRF_RT_ANY, 64, 2, 0, 64, 2, 0},
        {"no-flags", L"sz", 0, 64, 87, 99, 64, 87, 0},
        {"bad-flags", L"sz", 0x80000000 | RRF_RT_ANY, 64, 0, 1, 8, 0, 10},
    };
    for (unsigned i = 0; i < sizeof g / sizeof g[0]; i++) {
        DWORD ty = 99, sz = g[i].size;
        fill(big, 64, 0xCC);
        LSTATUS r = RegGetValueW(t, 0, g[i].name, g[i].flags, &ty, big, &sz);
        out("");
        if (r != g[i].r || ty != g[i].type || sz != g[i].got) {
            failures++;
            out("FAIL getvalue-");
            out(g[i].label);
            out(" ");
            dec(r);
            out(" ");
            dec(ty);
            out(" ");
            dec(sz);
            out("\n");
        }
        sz = 0;
        r = RegGetValueW(t, 0, g[i].name, g[i].flags, 0, 0, &sz);
        if (r != g[i].rq || sz != g[i].query) {
            failures++;
            out("FAIL getvalue-size-");
            out(g[i].label);
            out(" ");
            dec(r);
            out(" ");
            dec(sz);
            out("\n");
        }
    }
    DWORD sz = 64;
    fill(big, 64, 0xCC);
    RegGetValueW(t, 0, L"sz-nonul", RRF_RT_REG_SZ, 0, big, &sz);
    expect_bytes("getvalue-sz-nonul-bytes", big, L"abc", 8);
    sz = 64;
    RegGetValueW(t, 0, L"multi-nonul", RRF_RT_REG_MULTI_SZ, 0, big, &sz);
    expect_bytes("getvalue-multi-nonul-bytes", big, "a\0\0\0b\0\0\0\0\0", 10);
    sz = 4;
    fill(big, 16, 0xCC);
    expect("getvalue-zero-on-failure", RegGetValueW(t, 0, L"sz", RRF_RT_REG_SZ | RRF_ZEROONFAILURE, 0, big, &sz),
          ERROR_MORE_DATA);
    expect_bytes("getvalue-zero-on-failure-bytes", big, "\0\0\0\0\xCC", 5);
    // The expansion, the stored tail behind it (r3 tree-getvalue-exp).
    sz = 512;
    fill(big, 64, 0xCC);
    RegGetValueW(t, 0, L"exp", RRF_RT_REG_SZ, 0, big, &sz);
    WCHAR want[MAX_PATH];
    DWORD n = ExpandEnvironmentStringsW(L"%SystemRoot%\\x", want, MAX_PATH);
    expect_bytes("getvalue-exp-expanded", big, want, 2 * n);
    // A subkey path, its default value missing.
    RegCloseKey(mk(t, L"made\\by", 0));
    sz = 64;
    expect("getvalue-subkey-default-missing", RegGetValueW(t, L"made\\by", 0, RRF_RT_ANY, 0, big, &sz), 2);
    // RegQueryMultipleValuesW (r3 tree-query-multiple).
    VALENTW ve[3];
    zero(ve, sizeof ve);
    ve[0].ve_valuename = (LPWSTR)L"sz";
    ve[1].ve_valuename = (LPWSTR)L"dw";
    ve[2].ve_valuename = (LPWSTR)L"qw";
    DWORD tot = 64;
    expect("getvalue-multiple", RegQueryMultipleValuesW(t, ve, 3, (LPWSTR)big, &tot), 0);
    expect("getvalue-multiple-total", tot, 20);
    expect("getvalue-multiple-0", ve[0].ve_valuelen == 8 && (BYTE *)ve[0].ve_valueptr == big && ve[0].ve_type == 1, 1);
    expect("getvalue-multiple-1", ve[1].ve_valuelen == 4 && (BYTE *)ve[1].ve_valueptr == big + 8, 1);
    expect("getvalue-multiple-2", ve[2].ve_valuelen == 8 && (BYTE *)ve[2].ve_valueptr == big + 12, 1);
    tot = 4;
    expect("getvalue-multiple-small", RegQueryMultipleValuesW(t, ve, 3, (LPWSTR)big, &tot), ERROR_MORE_DATA);
    expect("getvalue-multiple-small-total", tot, 20);
    RegCloseKey(t);
    RegDeleteTreeW(cu, L"get");
}

static void ansi_family(void) {
    HKEY t = mk(cu, L"ansi", 0);
    expect("ansi-acp", GetACP(), 1252);
    // Writes convert, a missing NUL is added (r3 ansi-set-*).
    expect("ansi-set-sz", RegSetValueExA(t, "s", 0, REG_SZ, (const BYTE *)"abc\xe9", 5), 0);
    DWORD sz = 64;
    RegQueryValueExW(t, L"s", 0, 0, big, &sz);
    expect("ansi-set-sz-size", sz, 10);
    expect_bytes("ansi-set-sz-bytes", big, "a\0b\0c\0\xe9\0\0\0", 10);
    RegSetValueExA(t, "n", 0, REG_SZ, (const BYTE *)"abc", 3);
    sz = 64;
    RegQueryValueExW(t, L"n", 0, 0, big, &sz);
    expect("ansi-set-sz-no-nul-size", sz, 8);
    RegSetValueExA(t, "b", 0, REG_BINARY, (const BYTE *)"abc", 3);
    sz = 64;
    RegQueryValueExW(t, L"b", 0, 0, big, &sz);
    expect("ansi-set-bin-size", sz, 3);
    // Reads: the ANSI size with the NUL; converted in place when the
    // UTF-16 data fits (r3 ansi-query-w).
    RegSetValueExW(t, L"w", 0, REG_SZ, (const BYTE *)L"h\x00e9llo\x20ac", 14);
    struct {
        DWORD size;
        LSTATUS r;
    } q[] = {{1, 234}, {3, 234}, {7, 0}, {9, 0}, {100, 0}};
    for (unsigned i = 0; i < 5; i++) {
        sz = q[i].size;
        fill(big, 32, 0xCC);
        LSTATUS r = RegQueryValueExA(t, "w", 0, 0, big, &sz);
        expect("ansi-query", r, q[i].r);
        expect("ansi-query-size", sz, 7);
        if (r == 0)
            expect_bytes("ansi-query-bytes", big, "h\xe9llo\x80", 7);
        else
            expect("ansi-query-untouched", big[0], 0xCC);
    }
    sz = 100;
    fill(big, 32, 0xCC);
    RegQueryValueExA(t, "w", 0, 0, big, &sz);
    expect_bytes("ansi-query-in-place-tail", big + 7, "\0o\0\xac\x20\0\0", 7);
    sz = 0;
    expect("ansi-query-size-only", RegQueryValueExA(t, "w", 0, 0, 0, &sz), 0);
    expect("ansi-query-size-only-size", sz, 7);
    RegSetValueExW(t, L"odd", 0, REG_SZ, (const BYTE *)L"xy", 3);
    sz = 64;
    expect("ansi-query-odd", RegQueryValueExA(t, "odd", 0, 0, big, &sz), 0);
    // The odd byte is dropped and no NUL added (r3, r7).
    expect("ansi-query-odd-size", sz, 1);
    // Names: a key made through the A form reads back in UTF-16.
    HKEY c = 0;
    expect("ansi-create-key", RegCreateKeyExA(t, "Caf\xe9", 0, 0, 0, KEY_ALL_ACCESS, 0, &c, 0), 0);
    RegCloseKey(c);
    WCHAR n[16];
    DWORD cch = 16;
    RegEnumKeyExW(t, 0, n, &cch, 0, 0, 0, 0);
    expect_bytes("ansi-key-name-as-w", n, L"Caf\x00e9", 10);
    char an[16];
    cch = 16;
    expect("ansi-enum-key", RegEnumKeyExA(t, 0, an, &cch, 0, 0, 0, 0), 0);
    expect("ansi-enum-key-cch", cch, 4);
    expect_bytes("ansi-enum-key-bytes", an, "Caf\xe9", 5);
    cch = 2;
    expect("ansi-enum-key-small", RegEnumKeyExA(t, 0, an, &cch, 0, 0, 0, 0), ERROR_MORE_DATA);
    RegCloseKey(t);
    RegDeleteTreeW(cu, L"ansi");
}

static void win31_family(void) {
    HKEY t = mk(cu, L"old", 0), k = 0;
    // r3 default-old-*.
    LONG sz = 64;
    fill(big, 8, 0xCC);
    expect("win31-query-none", RegQueryValueW(t, 0, (LPWSTR)big, &sz), 0);
    expect("win31-query-none-size", sz, 2);
    expect("win31-query-none-bytes", big[0] | big[1], 0);
    sz = 64;
    expect("win31-query-missing-subkey", RegQueryValueW(t, L"missing", (LPWSTR)big, &sz), 2);
    expect("win31-query-missing-subkey-size", sz, 64);
    expect("win31-set-creates-path", RegSetValueW(t, L"made\\by", REG_SZ, L"val", 0), 0);
    sz = 64;
    expect("win31-query", RegQueryValueW(t, L"made\\by", (LPWSTR)big, &sz), 0);
    expect("win31-query-size", sz, 8);
    expect("win31-set-dword", RegSetValueW(t, 0, REG_DWORD, L"x", 4), ERROR_INVALID_PARAMETER);
    expect("win31-set-cbdata-ignored", RegSetValueW(t, 0, REG_SZ, L"abc", 1), 0);
    sz = 4;
    expect("win31-query-small", RegQueryValueW(t, 0, (LPWSTR)big, &sz), ERROR_MORE_DATA);
    expect("win31-query-small-size", sz, 8);
    DWORD dw = 5;
    RegSetValueExW(t, 0, 0, REG_DWORD, (BYTE *)&dw, 4);
    sz = 64;
    expect("win31-query-dword", RegQueryValueW(t, 0, (LPWSTR)big, &sz), ERROR_INVALID_DATA);
    expect("win31-query-dword-size", sz, 4);
    expect("win31-open-null", RegOpenKeyW(t, 0, &k), 0);
    expect("win31-open-null-same", k == t, 1);
    expect("win31-open-empty", RegOpenKeyW(t, L"", &k), 0);
    expect("win31-open-empty-same", k == t, 1);
    expect("win31-create-null", RegCreateKeyW(t, 0, &k), ERROR_BADKEY);
    WCHAR n[16];
    expect("win31-enumkey", RegEnumKeyW(t, 0, n, 16), 0);
    expect_bytes("win31-enumkey-name", n, L"made", 10);
    expect("win31-enumkey-small", RegEnumKeyW(t, 0, n, 2), ERROR_MORE_DATA);
    RegCloseKey(t);
    RegDeleteTreeW(cu, L"old");
}

static void predef_family(void) {
    // r3 predef-open: the predefined value itself, once it can be opened.
    HKEY k = 0;
    static const HKEY keys[] = {HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS,
                                HKEY_CURRENT_CONFIG};
    for (int i = 0; i < 5; i++) {
        expect("predef-open", RegOpenKeyExW(keys[i], 0, 0, KEY_READ, &k), 0);
        expect("predef-open-same", k == keys[i], 1);
    }
    expect("predef-open-perf", RegOpenKeyExW(HKEY_PERFORMANCE_DATA, 0, 0, KEY_READ, &k), ERROR_INVALID_HANDLE);
    DWORD n = 9;
    expect("predef-info-perf", RegQueryInfoKeyW(HKEY_PERFORMANCE_DATA, 0, 0, 0, &n, 0, 0, 0, 0, 0, 0, 0), 0);
    expect("predef-close", RegCloseKey(HKEY_LOCAL_MACHINE), 0);
    expect("predef-still-open", RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE", 0, KEY_READ, &k), 0);
    RegCloseKey(k);
    // HKCU is the user's hive; HKCC a link to Hardware Profiles\0001.
    expect("predef-hkcc", RegOpenKeyExW(HKEY_CURRENT_CONFIG, L"Software", 0, KEY_READ, &k), 0);
    RegCloseKey(k);
    // Override (r3 predef-override-*).
    HKEY o = mk(cu, L"override", 0);
    expect("predef-override", RegOverridePredefKey(HKEY_CURRENT_USER, o), 0);
    HKEY made = 0;
    expect("predef-override-create", RegCreateKeyExW(HKEY_CURRENT_USER, L"landed", 0, 0, 0, KEY_ALL_ACCESS, 0, &made, 0), 0);
    RegCloseKey(made);
    expect("predef-override-restore", RegOverridePredefKey(HKEY_CURRENT_USER, 0), 0);
    expect("predef-override-landed", RegOpenKeyExW(o, L"landed", 0, KEY_READ, &made), 0);
    RegCloseKey(made);
    expect("predef-override-not-in-real", RegOpenKeyExW(HKEY_CURRENT_USER, L"landed", 0, KEY_READ, &made), 2);
    expect("predef-override-non-predef", RegOverridePredefKey(o, 0), ERROR_INVALID_HANDLE);
    RegCloseKey(o);
    RegDeleteTreeW(cu, L"override");
    // Connect to this computer: a new handle (r3 predef-connect-*).
    expect("predef-connect-null", RegConnectRegistryW(0, HKEY_LOCAL_MACHINE, &k), 0);
    expect("predef-connect-new-handle", k != HKEY_LOCAL_MACHINE, 1);
    unsigned len = nt_name(k);
    expect("predef-connect-name", len == 17 && ends_with(wbuf, len, L"\\REGISTRY\\MACHINE"), 1);
    RegCloseKey(k);
    WCHAR own[64] = L"\\\\";
    DWORD on = 60;
    GetComputerNameW(own + 2, &on);
    expect("predef-connect-own-name", RegConnectRegistryW(own, HKEY_LOCAL_MACHINE, &k), 0);
    RegCloseKey(k);
    // HKCR (r3, r4): the user half wins an open; values and subkeys merge;
    // new subkeys go to the machine half.
    HKEY u = 0, m = 0;
    WCHAR path[128];
    wput(wput(path, L"Software\\Classes\\"), cls_name);
    expect("predef-hkcr-user", RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, 0, 0, KEY_ALL_ACCESS, 0, &u, 0), 0);
    wput(wput(path, L"SOFTWARE\\Classes\\"), cls_name);
    expect("predef-hkcr-machine", RegCreateKeyExW(HKEY_LOCAL_MACHINE, path, 0, 0, 0, KEY_ALL_ACCESS, 0, &m, 0), 0);
    set_sz(u, L"", L"user");
    set_sz(m, L"", L"m");
    set_sz(m, L"machine-only", L"m");
    set_sz(u, L"user-only", L"u");
    RegCloseKey(mk(m, L"msub", 0));
    RegCloseKey(mk(u, L"usub", 0));
    RegCloseKey(mk(m, L"both", 0));
    RegCloseKey(mk(u, L"both", 0));
    HKEY c = 0;
    expect("predef-hkcr-open", RegOpenKeyExW(HKEY_CLASSES_ROOT, cls_name, 0, KEY_ALL_ACCESS, &c), 0);
    len = nt_name(c);
    expect("predef-hkcr-open-user-half", len > 9 && ends_with(wbuf, len - wlen(cls_name) - 1, L"_Classes"), 1);
    DWORD sz = 64, ty = 0;
    expect("predef-hkcr-default", RegQueryValueExW(c, L"", 0, &ty, big, &sz), 0);
    expect_bytes("predef-hkcr-default-bytes", big, L"user", 10);
    sz = 64;
    expect("predef-hkcr-machine-only", RegQueryValueExW(c, L"machine-only", 0, &ty, big, &sz), 0);
    DWORD values = 0, subkeys = 0;
    RegQueryInfoKeyW(c, 0, 0, 0, &subkeys, 0, 0, &values, 0, 0, 0, 0);
    expect("predef-hkcr-counts-subkeys", subkeys, 3);
    expect("predef-hkcr-counts-values", values, 3);
    static const WCHAR *const vals[] = {L"", L"machine-only", L"user-only"};
    for (DWORD i = 0; i < 3; i++) {
        WCHAR vn[32];
        DWORD cch = 32;
        expect("predef-hkcr-values", RegEnumValueW(c, i, vn, &cch, 0, 0, 0, 0), 0);
        expect("predef-hkcr-values-name", cch == wlen(vals[i]) && same_bytes(vn, vals[i], 2 * cch), 1);
    }
    WCHAR vn[32];
    DWORD cch = 32;
    expect("predef-hkcr-values-end", RegEnumValueW(c, 3, vn, &cch, 0, 0, 0, 0), ERROR_NO_MORE_ITEMS);
    static const WCHAR *const subs[] = {L"both", L"msub", L"usub"};
    for (DWORD i = 0; i < 3; i++) {
        cch = 32;
        expect("predef-hkcr-subkeys", RegEnumKeyExW(c, i, vn, &cch, 0, 0, 0, 0), 0);
        expect("predef-hkcr-subkeys-name", cch == wlen(subs[i]) && same_bytes(vn, subs[i], 2 * cch), 1);
    }
    // A value set goes to the handle's own key (the user half).
    set_sz(c, L"w", L"w");
    sz = 64;
    expect("predef-hkcr-write-user", RegQueryValueExW(u, L"w", 0, 0, big, &sz), 0);
    sz = 64;
    expect("predef-hkcr-write-machine", RegQueryValueExW(m, L"w", 0, 0, big, &sz), 2);
    // A new subkey, even below the user half, lands in the machine half.
    HKEY ns = 0;
    DWORD disp = 0;
    expect("predef-hkcr-create-sub", RegCreateKeyExW(c, L"newsub", 0, 0, 0, KEY_ALL_ACCESS, 0, &ns, &disp), 0);
    expect("predef-hkcr-create-sub-disposition", disp, 1);
    RegCloseKey(ns);
    expect("predef-hkcr-newsub-in-user", RegOpenKeyExW(u, L"newsub", 0, KEY_READ, &ns), 2);
    expect("predef-hkcr-newsub-in-machine", RegOpenKeyExW(m, L"newsub", 0, KEY_READ, &ns), 0);
    RegCloseKey(ns);
    // Deleting a value only the machine half has.
    expect("predef-hkcr-delete-machine-only", RegDeleteValueW(c, L"machine-only"), 0);
    sz = 64;
    expect("predef-hkcr-machine-only-gone", RegQueryValueExW(m, L"machine-only", 0, 0, big, &sz), 2);
    // A key only the machine half has opens there.
    HKEY ms = 0;
    expect("predef-hkcr-open-machine-sub", RegOpenKeyExW(c, L"msub", 0, KEY_READ, &ms), 0);
    len = nt_name(ms);
    expect("predef-hkcr-machine-sub-name", len > 18 && same_bytes(wbuf, L"\\REGISTRY\\MACHINE\\", 36), 1);
    RegCloseKey(ms);
    RegCloseKey(c);
    RegCloseKey(u);
    RegCloseKey(m);
    wput(wput(path, L"Software\\Classes\\"), cls_name);
    RegDeleteTreeW(HKEY_CURRENT_USER, path);
    RegDeleteKeyW(HKEY_CURRENT_USER, path);
    wput(wput(path, L"SOFTWARE\\Classes\\"), cls_name);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, path);
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, path);
}

static void wow64_family(void) {
    WCHAR path[128];
    wput(wput(wput(path, L"SOFTWARE\\"), name), L"-32");
    HKEY k = 0;
    expect("wow64-create-32",
          RegCreateKeyExW(HKEY_LOCAL_MACHINE, path, 0, 0, 0, KEY_ALL_ACCESS | KEY_WOW64_32KEY, 0, &k, 0), 0);
    unsigned len = nt_name(k);
    WCHAR tail[128];
    wput(wput(wput(tail, L"\\SOFTWARE\\Wow6432Node\\"), name), L"-32");
    expect("wow64-create-32-name", ends_with(wbuf, len, tail), 1);
    RegCloseKey(k);
    expect("wow64-not-in-64", RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &k), 2);
    WCHAR wpath[128];
    wput(wput(wput(wpath, L"SOFTWARE\\Wow6432Node\\"), name), L"-32");
    expect("wow64-in-wow6432node", RegOpenKeyExW(HKEY_LOCAL_MACHINE, wpath, 0, KEY_READ, &k), 0);
    RegCloseKey(k);
    // HKCU\Software is shared.
    expect("wow64-hkcu-shared", RegOpenKeyExW(HKEY_CURRENT_USER, sw_name, 0, KEY_READ | KEY_WOW64_32KEY, &k), 0);
    RegCloseKey(k);
    expect("wow64-delete-32", RegDeleteKeyExW(HKEY_LOCAL_MACHINE, path, KEY_WOW64_32KEY, 0), 0);
}

// ------------------------------------------------------------ notify

static HKEY bg_key;

static DWORD WINAPI late_set(LPVOID p) {
    (void)p;
    Sleep(200);
    set_dw(bg_key, L"late", 1);
    return 0;
}

static PROCESS_INFORMATION pi;

static void notify_family(void) {
    HKEY k = mk(cu, L"notify", 0);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    expect("notify-async-no-event", RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, 0, TRUE),
          ERROR_INVALID_PARAMETER);
    expect("notify-arm", RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_LAST_SET, ev, TRUE), 0);
    RegCloseKey(mk(k, L"sub", 0));
    expect("notify-subkey-not-last-set", WaitForSingleObject(ev, 200), WAIT_TIMEOUT);
    set_dw(k, L"v", 1);
    expect("notify-value", WaitForSingleObject(ev, 5000), WAIT_OBJECT_0);
    // Changes after a completion are queued: the next request completes at once (r4).
    ResetEvent(ev);
    set_dw(k, L"v", 2);
    expect("notify-rearm", RegNotifyChangeKeyValue(k, FALSE, REG_NOTIFY_CHANGE_NAME, ev, TRUE), 0);
    expect("notify-queued", WaitForSingleObject(ev, 5000), WAIT_OBJECT_0);
    // A subtree watch sees a subkey's value.
    HKEY s = 0;
    RegOpenKeyExW(k, L"sub", 0, KEY_ALL_ACCESS, &s);
    HKEY k2 = 0;
    RegOpenKeyExW(cu, L"notify", 0, KEY_NOTIFY, &k2);
    ResetEvent(ev);
    expect("notify-tree-arm", RegNotifyChangeKeyValue(k2, TRUE, REG_NOTIFY_CHANGE_LAST_SET, ev, TRUE), 0);
    set_dw(s, L"deep", 1);
    expect("notify-tree", WaitForSingleObject(ev, 5000), WAIT_OBJECT_0);
    RegCloseKey(s);
    RegCloseKey(k2);
    // Synchronous: returns when another thread's change lands.
    HKEY k3 = 0;
    RegOpenKeyExW(cu, L"notify", 0, KEY_NOTIFY, &k3);
    bg_key = k;
    HANDLE th = CreateThread(0, 0, late_set, 0, 0, 0);
    expect("notify-sync", RegNotifyChangeKeyValue(k3, FALSE, REG_NOTIFY_CHANGE_LAST_SET, 0, FALSE), 0);
    WaitForSingleObject(th, 5000);
    CloseHandle(th);
    RegCloseKey(k3);
    // Another process: a child sets a value; the change and the data reach
    // this process.
    HKEY k4 = 0;
    RegOpenKeyExW(cu, L"notify", 0, KEY_ALL_ACCESS, &k4);
    ResetEvent(ev);
    expect("notify-child-arm", RegNotifyChangeKeyValue(k4, FALSE, REG_NOTIFY_CHANGE_LAST_SET, ev, TRUE), 0);
    WCHAR *d = wput(cmd, L"\"");
    d = wput(d, exe);
    d = wput(d, L"\" c ");
    wput(d, sw_name);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    zero(&pi, sizeof pi);
    expect("notify-child-spawn", CreateProcessW(exe, cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi) != 0, 1);
    expect("notify-child", WaitForSingleObject(ev, 10000), WAIT_OBJECT_0);
    DWORD code = 99;
    if (WaitForSingleObject(pi.hProcess, 10000) != WAIT_OBJECT_0)
        TerminateProcess(pi.hProcess, 9999);
    GetExitCodeProcess(pi.hProcess, &code);
    expect("notify-child-exit", code, 0);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    DWORD sz = 64;
    expect("notify-child-value", RegQueryValueExW(k4, L"from-child", 0, 0, big, &sz), 0);
    expect_bytes("notify-child-value-bytes", big, L"child", 12);
    RegCloseKey(k4);
    CloseHandle(ev);
    RegCloseKey(k);
    RegDeleteTreeW(cu, L"notify");
    RegDeleteKeyW(cu, L"notify");
}

static void child(const WCHAR *sub) {
    HKEY k = 0;
    WCHAR path[128];
    wput(wput(path, sub), L"\\notify");
    if (RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_SET_VALUE, &k) != 0)
        ExitProcess(1);
    set_sz(k, L"from-child", L"child");
    RegCloseKey(k);
    ExitProcess(0);
}

// ------------------------------------------------------------ hive

/// Enable a privilege where the system has the functions (natively);
/// minwine treats backup and restore as held (D307).
static void enable(const WCHAR *priv) {
    HMODULE a = GetModuleHandleW(L"advapi32.dll");
    typedef BOOL(WINAPI * open_fn)(HANDLE, DWORD, PHANDLE);
    typedef BOOL(WINAPI * lookup_fn)(LPCWSTR, LPCWSTR, PLUID);
    typedef BOOL(WINAPI * adjust_fn)(HANDLE, BOOL, PTOKEN_PRIVILEGES, DWORD, PTOKEN_PRIVILEGES, PDWORD);
    open_fn open = (open_fn)(void *)GetProcAddress(a, "OpenProcessToken");
    lookup_fn lookup = (lookup_fn)(void *)GetProcAddress(a, "LookupPrivilegeValueW");
    adjust_fn adjust = (adjust_fn)(void *)GetProcAddress(a, "AdjustTokenPrivileges");
    if (!open || !lookup || !adjust)
        return;
    HANDLE tok = 0;
    if (!open(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &tok))
        return;
    TOKEN_PRIVILEGES tp;
    tp.PrivilegeCount = 1;
    tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    if (lookup(0, priv, &tp.Privileges[0].Luid))
        adjust(tok, FALSE, &tp, 0, 0, 0);
    CloseHandle(tok);
}

static WCHAR *in_tmp(WCHAR *d, const WCHAR *leaf) {
    WCHAR *e = wput(d, tmpdir);
    e = wput(e, name);
    return wput(e, leaf);
}

/// Remove a hive file and the logs Windows keeps beside a loaded one.
static void remove_hive(WCHAR *f) {
    DeleteFileW(f);
    WCHAR *e = f + wlen(f);
    wput(e, L".LOG1");
    DeleteFileW(f);
    wput(e, L".LOG2");
    DeleteFileW(f);
    *e = 0;
}

static void hive_family(void) {
    enable(L"SeBackupPrivilege");
    enable(L"SeRestorePrivilege");
    HKEY src = mk(cu, L"hive", 0);
    set_sz(src, L"s", L"saved");
    HKEY sub = mk(src, L"sub", 0);
    set_dw(sub, L"n", 5);
    RegCloseKey(sub);
    RegCloseKey(mk(src, L"vol", REG_OPTION_VOLATILE));
    WCHAR f1[MAX_PATH], f2[MAX_PATH], f3[MAX_PATH];
    in_tmp(f1, L"-std.hiv");
    in_tmp(f2, L"-latest.hiv");
    in_tmp(f3, L"-not.hiv");
    remove_hive(f1);
    remove_hive(f2);
    // r4: formats 1 and 2; an existing file; bad flags.
    expect("hive-save-standard", RegSaveKeyExW(src, f1, 0, REG_STANDARD_FORMAT), 0);
    expect("hive-save-latest", RegSaveKeyExW(src, f2, 0, REG_LATEST_FORMAT), 0);
    expect("hive-save-existing", RegSaveKeyExW(src, f2, 0, REG_LATEST_FORMAT), ERROR_ALREADY_EXISTS);
    expect("hive-save-no-compression-alone", RegSaveKeyExW(src, f3, 0, REG_NO_COMPRESSION), ERROR_INVALID_PARAMETER);
    // The file is made before the flags are checked, and stays (r7).
    expect("hive-save-refused-leaves-file", GetFileAttributesW(f3) != INVALID_FILE_ATTRIBUTES, 1);
    expect("hive-save-bad-flags", RegSaveKeyExW(src, f3, 0, 0x100), ERROR_ALREADY_EXISTS);
    DeleteFileW(f3);
    expect("hive-save-bad-flags-new-file", RegSaveKeyExW(src, f3, 0, 0x100), ERROR_INVALID_PARAMETER);
    HANDLE fh = CreateFileW(f2, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    DWORD got = 0;
    ReadFile(fh, big, 512, &got, 0);
    CloseHandle(fh);
    expect_bytes("hive-save-signature", big, "regf", 4);
    expect("hive-save-latest-minor", *(DWORD *)(big + 0x18), 5);
    // An application hive of the saved file (r4).
    HKEY app = 0, app2 = 0;
    expect("hive-appkey", RegLoadAppKeyW(f2, &app, KEY_ALL_ACCESS, 0, 0), 0);
    DWORD sz = 64, n = 0;
    expect("hive-appkey-value", RegQueryValueExW(app, L"s", 0, 0, big, &sz), 0);
    expect_bytes("hive-appkey-value-bytes", big, L"saved", 12);
    HKEY s2 = 0;
    expect("hive-appkey-sub", RegOpenKeyExW(app, L"sub", 0, KEY_READ, &s2), 0);
    sz = 4;
    RegQueryValueExW(s2, L"n", 0, 0, (BYTE *)&n, &sz);
    expect("hive-appkey-sub-value", n, 5);
    RegCloseKey(s2);
    expect("hive-appkey-no-volatile", RegOpenKeyExW(app, L"vol", 0, KEY_READ, &s2), 2);
    unsigned len = nt_name(app);
    expect("hive-appkey-name", len > 12 && same_bytes(wbuf, L"\\REGISTRY\\A\\{", 26), 1);
    expect("hive-appkey-private-second", RegLoadAppKeyW(f2, &app2, KEY_ALL_ACCESS, REG_PROCESS_APPKEY, 0),
          ERROR_SHARING_VIOLATION);
    RegCloseKey(app);
    // Not a hive (r4: 1016).
    fh = CreateFileW(f3, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    WriteFile(fh, "[fonts]\r\n", 9, &got, 0);
    CloseHandle(fh);
    expect("hive-appkey-not-a-hive", RegLoadAppKeyW(f3, &app2, KEY_ALL_ACCESS, 0, 0), 1016);
    // Restore replaces a key's contents.
    HKEY dst = mk(cu, L"restored", 0);
    set_dw(dst, L"old", 1);
    RegCloseKey(mk(dst, L"gone", 0));
    expect("hive-restore", RegRestoreKeyW(dst, f1, 0), 0);
    sz = 64;
    expect("hive-restore-value", RegQueryValueExW(dst, L"s", 0, 0, big, &sz), 0);
    sz = 64;
    expect("hive-restore-old-gone", RegQueryValueExW(dst, L"old", 0, 0, big, &sz), 2);
    expect("hive-restore-key-gone", RegOpenKeyExW(dst, L"gone", 0, KEY_READ, &s2), 2);
    RegCloseKey(dst);
    // RegLoadKey below HKLM, then NtUnloadKey (r6).
    expect("hive-load", RegLoadKeyW(HKEY_LOCAL_MACHINE, name, f1), 0);
    WCHAR lp[96];
    wput(wput(lp, name), L"\\sub");
    HKEY l = 0;
    expect("hive-load-open", RegOpenKeyExW(HKEY_LOCAL_MACHINE, lp, 0, KEY_READ, &l), 0);
    UNICODE_STRING us;
    WCHAR target[96];
    wput(wput(target, L"\\Registry\\Machine\\"), name);
    us.Buffer = target;
    us.Length = (USHORT)(2 * wlen(target));
    us.MaximumLength = us.Length + 2;
    OBJECT_ATTRIBUTES oa;
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, 0, 0);
    expect("hive-unload-busy", (ULONG)NtUnloadKey(&oa), 0xC0000121);
    RegCloseKey(l);
    expect("hive-unload", NtUnloadKey(&oa), 0);
    expect("hive-unload-again", (ULONG)NtUnloadKey(&oa), 0xC000000D);
    RegCloseKey(src);
    RegDeleteTreeW(cu, L"hive");
    RegDeleteKeyW(cu, L"hive");
    RegDeleteKeyW(cu, L"restored");
    remove_hive(f1);
    remove_hive(f2);
    remove_hive(f3);
}

static void misc_family(void) {
    HKEY k = 0;
    expect("misc-create-transacted-null",
          RegCreateKeyTransactedW(cu, L"t", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0, 0, 0), ERROR_INVALID_TRANSACTION);
    expect("misc-create-transacted-bad",
          RegCreateKeyTransactedW(cu, L"t", 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0, (HANDLE)0x44, 0), ERROR_INVALID_HANDLE);
    expect("misc-open-transacted-null", RegOpenKeyTransactedW(cu, L"t", 0, KEY_READ, &k, 0, 0), ERROR_INVALID_TRANSACTION);
    expect("misc-delete-transacted-null", RegDeleteKeyTransactedW(cu, L"t", 0, 0, 0, 0), ERROR_INVALID_TRANSACTION);
    BOOL disabled = 0;
    expect("misc-query-reflection", RegQueryReflectionKey(cu, &disabled), 0);
    expect("misc-query-reflection-value", disabled, 1);
    expect("misc-disable-reflection", RegDisableReflectionKey(cu), 0);
    expect("misc-disable-predefined-cache", RegDisablePredefinedCache(), 0);
    expect("misc-disable-predefined-cache-ex", RegDisablePredefinedCacheEx(), 0);
    // RegCopyTree and RegDeleteKeyValue/RegSetKeyValue.
    HKEY a = mk(cu, L"copy-src", 0);
    set_dw(a, L"x", 9);
    HKEY b = mk(a, L"deep", 0);
    set_sz(b, L"y", L"yy");
    RegCloseKey(b);
    HKEY d = mk(cu, L"copy-dst", 0);
    expect("misc-copy-tree", RegCopyTreeW(a, 0, d), 0);
    DWORD sz = 64;
    expect("misc-copy-tree-deep", RegGetValueW(d, L"deep", L"y", RRF_RT_REG_SZ, 0, big, &sz), 0);
    expect("misc-set-key-value", RegSetKeyValueW(d, L"new\\path", L"z", REG_DWORD, &sz, 4), 0);
    expect("misc-delete-key-value", RegDeleteKeyValueW(d, L"new\\path", L"z"), 0);
    expect("misc-delete-key-value-again", RegDeleteKeyValueW(d, L"new\\path", L"z"), 2);
    RegCloseKey(a);
    RegCloseKey(d);
    RegDeleteTreeW(cu, L"copy-src");
    RegDeleteKeyW(cu, L"copy-src");
    RegDeleteTreeW(cu, L"copy-dst");
    RegDeleteKeyW(cu, L"copy-dst");
    // Observed, not checked: the seeded values Task 18 left to compare.
    HKEY cv = 0;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", 0, KEY_READ, &cv) == 0) {
        DWORD maj = 0;
        sz = 4;
        RegQueryValueExW(cv, L"CurrentMajorVersionNumber", 0, 0, (BYTE *)&maj, &sz);
        observe("seed-major-version", maj);
        RegCloseKey(cv);
    }
    DWORD sel = 0;
    sz = 4;
    observe("seed-select-current", RegGetValueW(HKEY_LOCAL_MACHINE, L"SYSTEM\\Select", L"Current", RRF_RT_DWORD, 0, &sel, &sz));
    observe("seed-select-current-value", sel);
}

void entry(void) {
    GetModuleFileNameW(0, exe, MAX_PATH);
    const WCHAR *p = GetCommandLineW();
    if (*p == L'"') {
        p++;
        while (*p && *p != L'"')
            p++;
        if (*p)
            p++;
    } else {
        while (*p && *p != L' ')
            p++;
    }
    while (*p == L' ')
        p++;
    if (p[0] == L'c' && p[1] == L' ')
        child(p + 2);
    WCHAR *d = wput(name, L"mwreg-");
    wnum(d, GetCurrentProcessId());
    wput(wput(sw_name, L"Software\\"), name);
    wput(wput(cls_name, L"."), name);
    GetTempPathW(MAX_PATH, tmpdir);
    if (RegCreateKeyExW(HKEY_CURRENT_USER, sw_name, 0, 0, 0, KEY_ALL_ACCESS, 0, &cu, 0) != 0) {
        out("m9 registry: fail (no test key)\n");
        ExitProcess(1);
    }
    int before = failures;
    values_family();
    family("values", before);
    before = failures;
    order_family();
    family("order", before);
    before = failures;
    times_family();
    family("times", before);
    before = failures;
    limits_family();
    family("limits", before);
    before = failures;
    deleted_family();
    family("deleted", before);
    before = failures;
    getvalue_family();
    family("getvalue", before);
    before = failures;
    ansi_family();
    family("ansi", before);
    before = failures;
    win31_family();
    family("win31", before);
    before = failures;
    predef_family();
    family("predef", before);
    before = failures;
    wow64_family();
    family("wow64", before);
    before = failures;
    notify_family();
    family("notify", before);
    before = failures;
    hive_family();
    family("hive", before);
    before = failures;
    misc_family();
    family("misc", before);
    RegCloseKey(cu);
    RegDeleteTreeW(HKEY_CURRENT_USER, sw_name);
    RegDeleteKeyW(HKEY_CURRENT_USER, sw_name);
    out(failures ? "m9 registry: fail\n" : "m9 registry: pass\n");
    ExitProcess(failures);
}
