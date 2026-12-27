// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1482, observation only: what is behind the bytes of a BSTR when their
// count is odd, and what a BSTR without a source holds, in memory that held
// 0xFF before. It prints counts and bytes.
#include "m11_b_p14.h"
#include <oleauto.h>
#include <propidl.h>

/// Blocks of the sizes a BSTR of `n` bytes may have, full of 0xFF and freed,
/// in the heap and in OLE's allocator.
static void dirty(UINT n) {
    enum { MANY = 24 };
    void *p[MANY], *q[MANY];
    for (UINT size = n; size <= n + 40; size += 4) {
        for (int i = 0; i < MANY; i++) {
            p[i] = HeapAlloc(GetProcessHeap(), 0, size), memset(p[i], 0xFF, size);
            q[i] = CoTaskMemAlloc(size), memset(q[i], 0xFF, size);
        }
        for (int i = 0; i < MANY; i += 2) HeapFree(GetProcessHeap(), 0, p[i]), CoTaskMemFree(q[i]);
        for (int i = 1; i < MANY; i += 2) HeapFree(GetProcessHeap(), 0, p[i]), CoTaskMemFree(q[i]);
    }
}
static void show(const char *what, BSTR b, UINT n) {
    printf("%s %u: length %u, last", what, n, b ? SysStringByteLen(b) : 0);
    const BYTE *p = (const BYTE *)b;
    for (UINT i = n > 2 ? n - 2 : 0; b && i < ((n + 1) & ~1u) + 2; i++) printf(i == n ? " | %02x" : " %02x", p[i]);
    puts("");
}

int main(void) {
    static const UINT counts[] = {1, 3, 5, 15, 31, 2, 4, 30, 201, 1001};
    static char bytes[1200];
    static WCHAR units[1200];
    memset(bytes, 0x61, sizeof bytes);
    for (int i = 0; i < 1200; i++) units[i] = 0x6161;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    // Freed strings are not to come back from oleaut32's own cache.
    void (WINAPI *no_cache)(void) = (void *)GetProcAddress(GetModuleHandleW(L"oleaut32"), "SetOaNoCache");
    if (no_cache) no_cache();
    for (size_t i = 0; i < sizeof counts / sizeof *counts; i++) {
        const UINT n = counts[i];
        for (int again = 0; again < 3; again++) {
            dirty(n);
            BSTR b = SysAllocStringByteLen(bytes, n);
            show("bytes", b, n);
            PROPVARIANT from = {.vt = VT_BSTR, .bstrVal = b}, to = {.vt = VT_EMPTY};
            dirty(n);
            PropVariantCopy(&to, &from);
            show("propvariant-copy", to.bstrVal, n);
            VARIANT v = {.vt = VT_BSTR, .bstrVal = b}, w = {.vt = VT_EMPTY};
            dirty(n);
            VariantCopy(&w, &v);
            show("variant-copy", w.bstrVal, n);
            dirty(n);
            BSTR none = SysAllocStringByteLen(NULL, n);
            show("no-bytes", none, n);
            dirty(2 * n);
            BSTR wide = SysAllocStringLen(NULL, n);
            show("no-units", wide, 2 * n);
            dirty(2 * n);
            BSTR grown = SysAllocStringByteLen(bytes, n);
            SysReAllocStringLen(&grown, NULL, n);
            show("realloc-without", grown, 2 * n);
            SysFreeString(b), SysFreeString(to.bstrVal), SysFreeString(w.bstrVal);
            SysFreeString(none), SysFreeString(wide), SysFreeString(grown);
        }
    }
    return 0;
}
