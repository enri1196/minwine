// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// A handle of a user-specific registry key that is closed, given to each function of
// shlwapi's own (D1449, D1467): each answers ERROR_INVALID_HANDLE and does nothing, also when
// the program has got the handle's memory since and it holds what it held. Windows does not
// check these handles, so this is stricter than it and is not run there. Checked by the
// program itself (D49): each line is `label: ok` or `label: FAIL`, and the exit code says
// whether one failed.
#ifndef WIDE
#include "m11_shlwapi_ask.h"

static int fails;
#define KEY L"Software\\m11-shlwapi-closed-key"

static void check(const char *what, long long is, long long want) {
    if (is == want) printf("%s: ok\n", what);
    else printf("%s: FAIL (%lld)\n", what, is), fails++;
}

/// What became of the handle, which the lines begin with.
static const char *state;
static HUSKEY key;

#define WIDE 0
#include "m11_shlwapi_closed_key.c"
#undef WIDE
#define WIDE 1
#include "m11_shlwapi_closed_key.c"
#undef WIDE

static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}

static void both(const char *of) {
    state = of;
    DWORD had = handles();
    allA(), allW();
    char line[80];
    sprintf(line, "%s, handles left", state), check(line, (long long)handles() - had, 0);
    HKEY k;
    LSTATUS r = RegOpenKeyExW(HKEY_CURRENT_USER, KEY L"\\below", 0, KEY_READ, &k);
    sprintf(line, "%s, a key below", state), check(line, r, ERROR_FILE_NOT_FOUND);
    DWORD values = 77;
    r = RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &k);
    if (!r) RegQueryInfoKeyW(k, NULL, NULL, NULL, NULL, NULL, NULL, &values, NULL, NULL, NULL, NULL), RegCloseKey(k);
    sprintf(line, "%s, values", state), check(line, values, 0);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    F(LONG, SHRegCreateUSKeyW, (LPCWSTR, REGSAM, HUSKEY, HUSKEY *, DWORD));
    F(LONG, SHRegCloseUSKey, (HUSKEY));
    check("a handle", pSHRegCreateUSKeyW(KEY, KEY_ALL_ACCESS, NULL, &key, SHREGSET_FORCE_HKCU), 0);
    // What the handle's memory holds, if it is a block of the process heap.
    static BYTE held[4096];
    HANDLE heap = GetProcessHeap();
    SIZE_T size = HeapValidate(heap, 0, key) ? HeapSize(heap, 0, key) : 0;
    if (size > sizeof held) size = 0;
    memcpy(held, key, size);
    check("closed", pSHRegCloseUSKey(key), 0);
    both("closed");
    // The block again, for the program.
    static BYTE *got[4000];
    int n = 0;
    while (size && n < 4000 && (n == 0 || got[n - 1] != (BYTE *)key)) got[n++] = HeapAlloc(heap, 0, size);
    if (n && got[n - 1] == (BYTE *)key) memcpy(key, held, size), both("its memory again");
    while (n) HeapFree(heap, 0, got[--n]);
    // A place that was never one, which holds the same.
    static BYTE copy[4096] __attribute__((aligned(16)));
    memcpy(copy, held, size), key = (HUSKEY)copy, both("a copy of it");
    RegDeleteKeyW(HKEY_CURRENT_USER, KEY L"\\below");
    RegDeleteKeyW(HKEY_CURRENT_USER, KEY);
    printf("failures: %d\n", fails);
    return fails != 0;
}
#else
#include "m11_shlwapi_ask.h"

static __attribute__((noinline)) void NAME(all)(void) {
    FT(LONG, SHRegCreateUSKey, (const T *, REGSAM, HUSKEY, HUSKEY *, DWORD));
    FT(LONG, SHRegDeleteEmptyUSKey, (HUSKEY, const T *, DWORD));
    FT(LONG, SHRegEnumUSValue, (HUSKEY, DWORD, T *, DWORD *, DWORD *, void *, DWORD *, DWORD));
    FT(LONG, SHRegQueryInfoUSKey, (HUSKEY, DWORD *, DWORD *, DWORD *, DWORD *, DWORD));
    FT(LONG, SHRegWriteUSValue, (HUSKEY, const T *, DWORD, const void *, DWORD, DWORD));
    char line[80];
    T name[20];
    BYTE data[20];
    DWORD n = 20, size = 20, kind = 0, counts[4];
    HUSKEY made = NULL;
#define CLOSED(what, call)                                                                                             \
    GUARDED(answer = (call));                                                                                          \
    sprintf(line, "%s, %s of %s", state, what, WIDE ? "units" : "bytes"), check(line, fault ? (long long)fault : answer, ERROR_INVALID_HANDLE)
    CLOSED("create", pSHRegCreateUSKey(T_("below"), KEY_READ, key, &made, SHREGSET_FORCE_HKCU));
    CLOSED("delete", pSHRegDeleteEmptyUSKey(key, T_("below"), SHREGDEL_HKCU));
    CLOSED("enum", pSHRegEnumUSValue(key, 0, name, &n, &kind, data, &size, SHREGENUM_HKCU));
    CLOSED("info", pSHRegQueryInfoUSKey(key, counts, counts + 1, counts + 2, counts + 3, SHREGENUM_HKCU));
    CLOSED("write", pSHRegWriteUSValue(key, T_("v"), REG_SZ, T_("x"), 2 * sizeof(T), SHREGSET_FORCE_HKCU));
}
#endif
