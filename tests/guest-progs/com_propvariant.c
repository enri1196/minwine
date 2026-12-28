// level: crt
// link: ole32 oleaut32
//
// M9 Task 46 (D435): PropVariantClear, which Chocolate Doom's SDL2.dll
// imports from ole32 (combase's on Windows 10). Each PROPVARIANT type SDL
// and the audio stack meet: the scalars, strings (VT_LPWSTR, VT_LPSTR
// from CoTaskMemAlloc, VT_BSTR), VT_CLSID, VT_BLOB, VT_UNKNOWN (Release
// counted), a few vectors, a SAFEARRAY; NULL; unknown types, which are
// zeroed too (VT_BYREF is left out: Wine refuses it). Relations
// only: the HRESULT (by name, statusname.h), whether the value became
// VT_EMPTY and zero, and the object's releases.
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <propidl.h>

#include "statusname.h"

static LONG refs, releases;

static HRESULT STDMETHODCALLTYPE qi(IUnknown *t, REFIID r, void **o) {
    (void)t;
    (void)r;
    *o = NULL;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE addref(IUnknown *t) {
    (void)t;
    return ++refs;
}
static ULONG STDMETHODCALLTYPE release(IUnknown *t) {
    (void)t;
    releases++;
    return --refs;
}
static IUnknownVtbl vtbl = {qi, addref, release};
static IUnknown obj = {&vtbl};

static int zeroed(const PROPVARIANT *v) {
    static const PROPVARIANT z;
    return memcmp(v, &z, sizeof z) == 0;
}

static void clear(PROPVARIANT *v, const char *what) {
    VARTYPE vt = v->vt;
    HRESULT hr = PropVariantClear(v);
    printf("%s (vt 0x%04x): hr=%s zeroed=%s vt-after=0x%04x\n", what, vt, hresult_name(hr), zeroed(v) ? "yes" : "no",
           v->vt);
}

static WCHAR *costr(const WCHAR *s) {
    WCHAR *p = CoTaskMemAlloc((lstrlenW(s) + 1) * sizeof(WCHAR));
    lstrcpyW(p, s);
    return p;
}

int main(void) {
    PROPVARIANT v;
    printf("null: hr=%s\n", hresult_name(PropVariantClear(NULL)));

    VARTYPE scalars[] = {VT_EMPTY, VT_NULL, VT_I1, VT_UI1, VT_I2, VT_UI2, VT_I4, VT_UI4, VT_I8, VT_UI8,
                         VT_R4, VT_R8, VT_BOOL, VT_ERROR, VT_CY, VT_DATE, VT_FILETIME, VT_INT, VT_UINT};
    for (unsigned i = 0; i < sizeof scalars / sizeof *scalars; i++) {
        memset(&v, 0x5a, sizeof v);
        v.vt = scalars[i];
        clear(&v, "scalar");
    }

    PropVariantInit(&v);
    v.vt = VT_LPWSTR;
    v.pwszVal = costr(L"Speakers");
    clear(&v, "lpwstr");
    v.vt = VT_LPSTR;
    v.pszVal = CoTaskMemAlloc(6);
    strcpy(v.pszVal, "hello");
    clear(&v, "lpstr");
    v.vt = VT_LPWSTR;
    v.pwszVal = NULL;
    clear(&v, "lpwstr-null");
    v.vt = VT_BSTR;
    v.bstrVal = SysAllocString(L"bstr");
    clear(&v, "bstr");
    v.vt = VT_CLSID;
    v.puuid = CoTaskMemAlloc(sizeof(CLSID));
    memset(v.puuid, 1, sizeof(CLSID));
    clear(&v, "clsid");
    v.vt = VT_BLOB;
    v.blob.cbSize = 16;
    v.blob.pBlobData = CoTaskMemAlloc(16);
    clear(&v, "blob");
    v.vt = VT_BLOB;
    v.blob.cbSize = 0;
    v.blob.pBlobData = NULL;
    clear(&v, "blob-empty");

    refs = 1;
    releases = 0;
    v.vt = VT_UNKNOWN;
    v.punkVal = &obj;
    clear(&v, "unknown");
    printf("unknown releases=%ld refs=%ld\n", releases, refs);
    v.vt = VT_UNKNOWN;
    v.punkVal = NULL;
    clear(&v, "unknown-null");

    v.vt = VT_VECTOR | VT_UI4;
    v.caul.cElems = 3;
    v.caul.pElems = CoTaskMemAlloc(12);
    clear(&v, "vector-ui4");
    v.vt = VT_VECTOR | VT_LPWSTR;
    v.calpwstr.cElems = 2;
    v.calpwstr.pElems = CoTaskMemAlloc(2 * sizeof(LPWSTR));
    v.calpwstr.pElems[0] = costr(L"a");
    v.calpwstr.pElems[1] = costr(L"bc");
    clear(&v, "vector-lpwstr");
    v.vt = VT_VECTOR | VT_VARIANT;
    v.capropvar.cElems = 2;
    v.capropvar.pElems = CoTaskMemAlloc(2 * sizeof(PROPVARIANT));
    PropVariantInit(&v.capropvar.pElems[0]);
    v.capropvar.pElems[0].vt = VT_LPWSTR;
    v.capropvar.pElems[0].pwszVal = costr(L"inner");
    PropVariantInit(&v.capropvar.pElems[1]);
    v.capropvar.pElems[1].vt = VT_I4;
    clear(&v, "vector-variant");

    SAFEARRAY *sa = SafeArrayCreateVector(VT_BSTR, 0, 2);
    BSTR *data;
    SafeArrayAccessData(sa, (void **)&data);
    data[0] = SysAllocString(L"x");
    data[1] = SysAllocString(L"yz");
    SafeArrayUnaccessData(sa);
    v.vt = VT_ARRAY | VT_BSTR;
    v.parray = sa;
    clear(&v, "array-bstr");
    v.vt = VT_ARRAY | VT_I4;
    v.parray = NULL;
    clear(&v, "array-null");

    // Windows takes VT_VARIANT and VT_VECTOR | VT_BSTR_BLOB (0x1fff; native run D12),
    // which m11_typed_combase checks (D1494); Wine refuses both.
    VARTYPE bad[] = {15, 0x7f, VT_VECTOR | VT_UNKNOWN, VT_VECTOR | VT_EMPTY};
    for (unsigned i = 0; i < sizeof bad / sizeof *bad; i++) {
        memset(&v, 0x5a, sizeof v);
        v.vt = bad[i];
        clear(&v, "bad");
    }
    return 0;
}
