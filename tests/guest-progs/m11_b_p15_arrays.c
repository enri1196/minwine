// level: crt
// link: oleaut32 ole32 uuid
//
// M11 (D1320), safe arrays: descriptors with and without their data, a type
// for every element, copies into another array, new bounds, interface ids, the
// bytes of strings and vectors, locks, and what each function refuses.
// In native run r2 (52106714478) Windows faulted somewhere after "New bounds",
// most likely for a NULL that is no longer here: it says nothing of what comes
// after that.
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>
#include <string.h>

static const char *name(HRESULT hr) {
    static char b[16];
    switch (hr) {
    case S_OK: return "ok";
    case E_INVALIDARG: return "invalidarg";
    case E_OUTOFMEMORY: return "outofmemory";
    case E_UNEXPECTED: return "unexpected";
    case DISP_E_BADVARTYPE: return "badvartype";
    case DISP_E_ARRAYISLOCKED: return "locked";
    case DISP_E_BADINDEX: return "badindex";
    case DISP_E_TYPEMISMATCH: return "mismatch";
    }
    snprintf(b, sizeof b, "%#lx", (unsigned long)hr);
    return b;
}

// How large a pointer or a VARIANT is differs between the widths, so those are named.
static void show(const char *what, SAFEARRAY *a) {
    printf("%s:", what);
    if (!a) {
        printf(" none\n");
        return;
    }
    VARTYPE t = 0xAAAA;
    HRESULT hr = SafeArrayGetVartype(a, &t);
    BOOL pointer = t == VT_BSTR || t == VT_DISPATCH || t == VT_UNKNOWN || t == VT_INT_PTR || t == VT_UINT_PTR;
    // The size that a descriptor alone has: see arrays_own.
    if (!a->pvData && hr == S_OK) printf(" no data");
    else if (pointer && a->cbElements == sizeof(void *)) printf(" pointers");
    else if (t == VT_VARIANT && a->cbElements == sizeof(VARIANT)) printf(" variants");
    else printf(" size=%lu", a->cbElements);
    printf(" dims=%u features=%#x locks=%lu data=%d vartype=%s", a->cDims, a->fFeatures, a->cLocks, a->pvData != NULL, name(hr));
    if (hr == S_OK) printf(",%u", t);
    printf(" bounds=");
    for (int i = 0; i < a->cDims && i < 4; i++) printf("%ld+%lu ", a->rgsabound[i].lLbound, a->rgsabound[i].cElements);
    printf("\n");
}

static int alive;
static HRESULT STDMETHODCALLTYPE query(IUnknown *me, REFIID iid, void **out) {
    if (!IsEqualIID(iid, &IID_IUnknown)) return *out = NULL, E_NOINTERFACE;
    alive++;
    *out = me;
    return S_OK;
}
static ULONG STDMETHODCALLTYPE add(IUnknown *me) { return (void)me, ++alive; }
static ULONG STDMETHODCALLTYPE rel(IUnknown *me) { return (void)me, --alive; }
static IUnknownVtbl vtbl = {query, add, rel};
static IUnknown object = {&vtbl};

static void hold_data(SAFEARRAY *a) {
    for (LONG i = 0; i < (LONG)a->rgsabound[0].cElements; i++) ((LONG *)a->pvData)[i] = 100 + i;
}

static void longs(const char *what, SAFEARRAY *a, int n) {
    printf("%s:", what);
    for (int i = 0; i < n; i++) printf(" %ld", ((LONG *)a->pvData)[i]);
    printf("\n");
}

int main(void) {
    static const VARTYPE types[] = {VT_EMPTY, VT_NULL, VT_I2, VT_I4, VT_R4, VT_R8, VT_CY, VT_DATE, VT_BSTR, VT_DISPATCH, VT_ERROR, VT_BOOL, VT_VARIANT, VT_UNKNOWN, VT_DECIMAL, 15, VT_I1, VT_UI1, VT_UI2, VT_UI4,
        VT_I8, VT_UI8, VT_INT, VT_UINT, VT_VOID, VT_HRESULT, VT_PTR, VT_SAFEARRAY, VT_CARRAY, VT_USERDEFINED, VT_LPSTR, VT_INT_PTR, VT_UINT_PTR, VT_FILETIME, VT_CLSID, VT_BYREF | VT_I4, VT_ARRAY | VT_I4};
    char what[64];
    SAFEARRAY *a;
    HRESULT hr;
    SAFEARRAYBOUND b[2] = {{3, 1}, {2, -1}};
    for (size_t i = 0; i < sizeof types / sizeof *types; i++) {
        snprintf(what, sizeof what, "descriptor of %u", types[i]);
        // Strings, objects and VARIANTs: see arrays_own.
        BOOL owns = types[i] == VT_BSTR || types[i] == VT_DISPATCH || types[i] == VT_UNKNOWN || types[i] == VT_VARIANT;
        a = NULL;
        hr = owns ? E_ABORT : SafeArrayAllocDescriptorEx(types[i], 2, &a);
        if (!owns) printf("%s ", name(hr)), show(what, a);
        if (a) SafeArrayDestroyDescriptor(a);
        snprintf(what, sizeof what, "array of %u", types[i]);
        a = SafeArrayCreateEx(types[i], 2, b, NULL);
        show(what, a);
        SafeArrayDestroy(a);
        snprintf(what, sizeof what, "vector of %u", types[i]);
        a = SafeArrayCreateVectorEx(types[i], -5, 3, NULL);
        show(what, a);
        SafeArrayDestroy(a);
    }

    // A descriptor by hand.
    for (int i = 0; i < 3; i++) {
        a = (SAFEARRAY *)&a;
        hr = SafeArrayAllocDescriptor(i == 0 ? 0 : i == 1 ? 1 : 3, &a);
        printf("alloc %d: %s\n", i, name(hr));
        if (hr == S_OK) show("  it", a), printf("  %s\n", name(SafeArrayDestroyDescriptor(a)));
    }
    SafeArrayAllocDescriptor(1, &a);
    a->rgsabound[0].cElements = 4, a->cbElements = 12;
    printf("data: %s\n", name(SafeArrayAllocData(a)));
    int zero = 1;
    for (int i = 0; i < 48; i++) zero &= !((char *)a->pvData)[i];
    printf("zeros: %d\n", zero);
    show("with data", a);
    LONG at = 3;
    char *p = NULL;
    printf("element 3: %s", name(SafeArrayPtrOfIndex(a, &at, (void **)&p)));
    printf(" at %d\n", (int)(p - (char *)a->pvData));
    printf("lock %s,", name(SafeArrayLock(a)));
    printf(" data %s,", name(SafeArrayDestroyData(a)));
    printf(" descriptor %s,", name(SafeArrayDestroyDescriptor(a)));
    b[0].cElements = 9;
    printf(" redim %s,", name(SafeArrayRedim(a, b)));
    printf(" unlock %s\n", name(SafeArrayUnlock(a)));
    printf("destroy data %s\n", name(SafeArrayDestroyData(a)));
    show("without data", a);
    printf("destroy descriptor %s\n", name(SafeArrayDestroyDescriptor(a)));
    printf("null: %s", name(SafeArrayAllocData(NULL)));
    printf(" %s", name(SafeArrayDestroyDescriptor(NULL)));
    printf(" %s", name(SafeArrayRedim(NULL, b)));
    printf(" %s\n", name(SafeArrayCopyData(NULL, NULL)));

    // New bounds.
    SAFEARRAYBOUND two[2] = {{2, 0}, {3, 0}};
    a = SafeArrayCreate(VT_I4, 2, two);
    for (int i = 0; i < 6; i++) ((LONG *)a->pvData)[i] = i + 1;
    SAFEARRAYBOUND more = {4, 10}, less = {1, 7}, none = {0, 0};
    printf("more: %s\n", name(SafeArrayRedim(a, &more)));
    show("  it", a), longs("  holds", a, 8);
    printf("less: %s\n", name(SafeArrayRedim(a, &less)));
    show("  it", a), longs("  holds", a, 2);
    printf("none: %s\n", name(SafeArrayRedim(a, &none)));
    show("  it", a);
    printf("again: %s\n", name(SafeArrayRedim(a, &more)));
    show("  it", a), longs("  holds", a, 8);
    printf("destroy: %s\n", name(SafeArrayDestroy(a)));
    a = SafeArrayCreateVector(VT_I4, 0, 3), hold_data(a);
    SAFEARRAYBOUND five = {5, 0};
    printf("a vector: %s\n", name(SafeArrayRedim(a, &five)));
    show("  it", a);
    if (a->rgsabound[0].cElements == 5) longs("  holds", a, 5);
    printf("destroy: %s\n", name(SafeArrayDestroy(a)));

    // Objects and strings are released as the array shrinks.
    a = SafeArrayCreateVectorEx(VT_UNKNOWN, 0, 4, NULL);
    SAFEARRAYBOUND four = {4, 0};
    SafeArrayDestroy(a);
    a = SafeArrayCreateEx(VT_UNKNOWN, 1, &four, NULL);
    for (LONG i = 0; i < 4; i++) SafeArrayPutElement(a, &i, &object);
    printf("references: %d", alive);
    less.lLbound = 0;
    SafeArrayRedim(a, &less);
    printf(" %d", alive);
    SafeArrayDestroyData(a);
    printf(" %d", alive);
    show(", emptied", a);
    printf("destroy: %s\n", name(SafeArrayDestroy(a)));

    // Copies.
    SAFEARRAY *from = SafeArrayCreateVector(VT_UNKNOWN, 0, 2), *to = SafeArrayCreateVector(VT_UNKNOWN, 5, 2), *other = SafeArrayCreateVector(VT_I4, 0, 2), *longer = SafeArrayCreateVector(VT_UNKNOWN, 0, 3);
    LONG i0 = 0, i5 = 5;
    SafeArrayPutElement(from, &i0, &object);
    SafeArrayPutElement(to, &i5, &object);
    printf("references: %d", alive);
    printf(" copy %s", name(SafeArrayCopyData(from, to)));
    printf(" %d\n", alive);
    show("target", to);
    printf("longer: %s\n", name(SafeArrayCopyData(from, longer)));
    printf("no source: %s", name(SafeArrayCopyData(NULL, to)));
    printf(", no target: %s\n", name(SafeArrayCopyData(from, NULL)));
    SafeArrayDestroy(from), SafeArrayDestroy(to), SafeArrayDestroy(other), SafeArrayDestroy(longer);
    printf("references: %d\n", alive);
    SafeArrayAllocDescriptor(1, &a);
    a->rgsabound[0].cElements = 3, a->rgsabound[0].lLbound = 2, a->cbElements = 4;
    SafeArrayAllocData(a), hold_data(a);
    SAFEARRAY *c = (SAFEARRAY *)&c;
    printf("copy without a type: %s\n", name(SafeArrayCopy(a, &c)));
    if (c && c != (SAFEARRAY *)&c) show("  it", c), longs("  holds", c, 3), SafeArrayDestroy(c);
    c = (SAFEARRAY *)&c;
    SafeArrayDestroyData(a);
    printf("copy without data: %s\n", name(SafeArrayCopy(a, &c)));
    printf("  gives %s\n", c == NULL ? "NULL" : c == (SAFEARRAY *)&c ? "nothing" : "an array");
    SafeArrayDestroyDescriptor(a);
    c = (SAFEARRAY *)&c;
    printf("copy of NULL: %s", name(SafeArrayCopy(NULL, &c)));
    printf(" gives NULL: %d\n", c == NULL);

    // Interface ids.
    GUID id;
    a = SafeArrayCreateVectorEx(VT_UNKNOWN, 0, 1, (void *)&IID_IStream);
    printf("iid: %s", name(SafeArrayGetIID(a, &id)));
    printf(" IStream: %d\n", IsEqualGUID(&id, &IID_IStream));
    printf("set: %s", name(SafeArraySetIID(a, &IID_IStorage)));
    SafeArrayGetIID(a, &id);
    printf(" IStorage: %d\n", IsEqualGUID(&id, &IID_IStorage));
    SafeArrayCopy(a, &c), SafeArrayGetIID(c, &id);
    printf("the copy's IStorage: %d\n", IsEqualGUID(&id, &IID_IStorage));
    SafeArrayDestroy(c), SafeArrayDestroy(a);
    a = SafeArrayCreateVectorEx(VT_DISPATCH, 0, 1, NULL);
    SafeArrayGetIID(a, &id);
    printf("no iid given: IDispatch: %d\n", IsEqualGUID(&id, &IID_IDispatch));
    SafeArrayDestroy(a);
    a = SafeArrayCreateVector(VT_I4, 0, 1);
    printf("of numbers: %s", name(SafeArrayGetIID(a, &id)));
    printf(" %s", name(SafeArraySetIID(a, &id)));
    IRecordInfo *info = (IRecordInfo *)&info;
    printf(" record %s", name(SafeArrayGetRecordInfo(a, &info)));
    printf(" %s\n", name(SafeArraySetRecordInfo(a, NULL)));
    printf("null: %s", name(SafeArrayGetIID(NULL, &id)));
    printf(" %s", name(SafeArraySetIID(NULL, &id)));
    printf(" %s", name(SafeArrayGetRecordInfo(NULL, &info)));
    printf(" %s\n", name(SafeArraySetRecordInfo(NULL, NULL)));

    SafeArrayDestroy(a);

    // The bytes of strings.
    BSTR s = SysAllocString(L"ab\x263A"), t = NULL;
    printf("vector of a string: %s\n", name(VectorFromBstr(s, &a)));
    show("  it", a);
    for (int i = 0; i < 6; i++) printf(" %02x", ((BYTE *)a->pvData)[i]);
    printf("\nand back: %s", name(BstrFromVector(a, &t)));
    printf(" %d %u\n", !wcscmp(s, t), SysStringLen(t));
    SysFreeString(t), SafeArrayDestroy(a);
    a = SafeArrayCreateVector(VT_UI1, 0, 3);
    memcpy(a->pvData, "xyz", 3);
    printf("three bytes: %s", name(BstrFromVector(a, &t)));
    printf(" %u bytes %.3s\n", SysStringByteLen(t), (char *)t);
    SysFreeString(t), SafeArrayDestroy(a);
    a = NULL;
    printf("of an empty string: %s\n", name(VectorFromBstr(s = SysAllocString(L""), &a)));
    show("  it", a), SafeArrayDestroy(a);
    printf("null: %s\n", name(BstrFromVector(NULL, &t)));

    // Too much.
    SAFEARRAYBOUND huge[2] = {{0x80000000, 0}, {0x80000000, 0}};
    huge[1].cElements = 0;
    a = SafeArrayCreate(VT_I4, 2, huge);
    show("huge times none", a);
    SafeArrayDestroy(a);
    show("no dimensions", SafeArrayCreateEx(VT_I4, 0, huge, NULL));
    return 0;
}
