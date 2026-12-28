// level: crt
// link: oleaut32 ole32 uuid
//
// M11 (D1320), safe arrays where Wine answers otherwise than Learn: the
// descriptors of strings, objects and VARIANTs, a locked array in a VARIANT,
// vectors that are none of bytes, sizes past any memory, the record that goes
// as an array shrinks, arrays in memory of the program's own, an array that
// is put into itself, and arrays of many elements that nobody wrote.
//
// A record in a VARIANT is copied with RecordCopy into a block of oleaut32's own,
// and cleared with RecordClear (native runs 52180115920 and 52181547404, D1489;
// until then this program had RecordCreateCopy and RecordDestroy, inferred). In
// native run r2 (52106714478) Windows faulted in it before it had written a line,
// as an array of strings was made of a descriptor whose elements have no size yet
// (its m11_b_p15_arrays shows that they have none), so it says nothing of the
// rest.
#include "m11_b_p15_check.h"
#include <psapi.h>
#include <stdlib.h>

typedef struct { LONG number; BSTR text; } Rec;

static int refs = 1;
static char said[200];
static void say(const char *what, const Rec *r) {
    snprintf(said + strlen(said), sizeof said - strlen(said), "%s%ld ", what, r ? r->number : -1);
}
static HRESULT STDMETHODCALLTYPE query(IRecordInfo *me, REFIID iid, void **out) {
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IRecordInfo)) return *out = NULL, E_NOINTERFACE;
    refs++, *out = me;
    return S_OK;
}
static ULONG STDMETHODCALLTYPE add(IRecordInfo *me) { return (void)me, ++refs; }
static ULONG STDMETHODCALLTYPE rel(IRecordInfo *me) { return (void)me, --refs; }
static HRESULT STDMETHODCALLTYPE init(IRecordInfo *me, void *p) { return (void)me, say("init", NULL), memset(p, 0, sizeof(Rec)), S_OK; }
static HRESULT STDMETHODCALLTYPE clear(IRecordInfo *me, void *p) {
    Rec *r = p;
    say("clear", r);
    SysFreeString(r->text), r->text = NULL;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE copy(IRecordInfo *me, void *from, void *to) {
    Rec *f = from, *t = to;
    say("copy", f);
    SysFreeString(t->text);
    t->number = f->number, t->text = SysAllocString(f->text);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE guid(IRecordInfo *me, GUID *g) { return *g = GUID_NULL, S_OK; }
static HRESULT STDMETHODCALLTYPE its_name(IRecordInfo *me, BSTR *s) { return *s = SysAllocString(L"Rec"), S_OK; }
static HRESULT STDMETHODCALLTYPE size(IRecordInfo *me, ULONG *n) { return *n = sizeof(Rec), S_OK; }
static HRESULT STDMETHODCALLTYPE info(IRecordInfo *me, ITypeInfo **t) { return *t = NULL, E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE get(IRecordInfo *me, void *p, LPCOLESTR f, VARIANT *v) { return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE get2(IRecordInfo *me, void *p, LPCOLESTR f, VARIANT *v, void **c) { return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE put(IRecordInfo *me, ULONG k, void *p, LPCOLESTR f, VARIANT *v) { return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE names(IRecordInfo *me, ULONG *n, BSTR *s) { return *n = 0, S_OK; }
static BOOL STDMETHODCALLTYPE matches(IRecordInfo *me, IRecordInfo *o) { return me == o; }
static void *STDMETHODCALLTYPE create(IRecordInfo *me) { return say("create", NULL), calloc(1, sizeof(Rec)); }
static HRESULT STDMETHODCALLTYPE create_copy(IRecordInfo *me, void *from, void **out) {
    say("create-copy", from);
    Rec *r = calloc(1, sizeof *r), *f = from;
    r->number = f->number, r->text = SysAllocString(f->text);
    *out = r;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE destroy(IRecordInfo *me, void *p) {
    say("destroy", p);
    SysFreeString(((Rec *)p)->text), free(p);
    return S_OK;
}
static IRecordInfoVtbl vtbl = {query, add, rel, init, clear, copy, guid, its_name, size, info, get, get2, put, put, names, matches, create, create_copy, destroy};
static IRecordInfo me = {&vtbl};

// What the record info was asked since the last time.
static void asked(const char *what, const char *want) {
    check(what, !strcmp(said, want));
    if (strcmp(said, want)) printf("    [%s]\n", said);
    said[0] = 0;
}

// The most memory that this process had, in MiB.
static long peak(void) {
    PROCESS_MEMORY_COUNTERS c = {sizeof c};
    K32GetProcessMemoryInfo(GetCurrentProcess(), &c, sizeof c);
    return (long)(c.PeakWorkingSetSize >> 20);
}

// Elements that own nothing are not written, so that memory which the program
// never used is not taken: a wrong implementation takes all of these arrays'.
static void many(const char *what, VARTYPE t, ULONG n) {
    SAFEARRAYBOUND all = {n, 0}, less = {n - 1, 0}, more = {n + 1, 0};
    SAFEARRAY *a = SafeArrayCreate(t, 1, &all), *b = NULL, *c;
    long before = peak();
    printf("%s:\n", what);
    check("made", a != NULL);
    if (!a) return;
    check_hr("  one fewer", SafeArrayRedim(a, &less), S_OK);
    check_hr("  two more", SafeArrayRedim(a, &more), S_OK);
    check_hr("  copy", SafeArrayCopy(a, &b), S_OK);
    check_hr("  copy the data", SafeArrayCopyData(a, b), S_OK);
    check_hr("  destroy the copy", SafeArrayDestroy(b), S_OK);
    check_hr("  none", SafeArrayRedim(a, &(SAFEARRAYBOUND){0, 0}), S_OK);
    check_hr("  destroy", SafeArrayDestroy(a), S_OK);
    c = SafeArrayCreateVector(t, 0, n);
    check("  a vector", c != NULL);
    check_hr("  destroy its data", SafeArrayDestroyData(c), S_OK);
    check_hr("  destroy it", SafeArrayDestroy(c), S_OK);
    long taken = peak() - before;
    check("  hardly any memory was taken", taken < 64);
    if (taken >= 64) printf("    [%ld MiB]\n", taken);
}

int main(void) {
    // The size of an element is the program's to say, even of one with a type:
    // seen for the types that own nothing, inferred for these.
    static const struct { VARTYPE t; WORD features; ULONG size; } own[] = {{VT_BSTR, 0x180, sizeof(BSTR)}, {VT_DISPATCH, 0x440, sizeof(void *)}, {VT_UNKNOWN, 0x240, sizeof(void *)}, {VT_VARIANT, 0x880, sizeof(VARIANT)}};
    SAFEARRAY *a, *b = NULL;
    for (int i = 0; i < 4; i++) {
        VARTYPE t = 0;
        HRESULT hr = SafeArrayAllocDescriptorEx(own[i].t, 1, &a);
        check("a descriptor that says what its elements own", hr == S_OK && a->fFeatures == own[i].features && !a->cbElements && SafeArrayGetVartype(a, &t) == S_OK && t == own[i].t);
        a->rgsabound[0].cElements = 2, a->cbElements = own[i].size;
        check_hr("its data", SafeArrayAllocData(a), S_OK);
        check_hr("destroy", SafeArrayDestroy(a), S_OK);
    }
    check("so has one of numbers (r2)", SafeArrayAllocDescriptorEx(VT_I4, 1, &a) == S_OK && !a->cbElements && a->fFeatures == FADF_HAVEVARTYPE);
    SafeArrayDestroyDescriptor(a);
    check_hr("no data of no array (r2)", SafeArrayDestroyData(NULL), S_OK);
    check_hr("more dimensions than fit", SafeArrayAllocDescriptor(0x10000, &a), E_INVALIDARG);

    // "Variants containing arrays with outstanding references cannot be cleared."
    VARIANT v, w;
    VariantInit(&v), VariantInit(&w);
    V_VT(&v) = VT_ARRAY | VT_I4, V_ARRAY(&v) = a = SafeArrayCreateVector(VT_I4, 0, 2);
    SafeArrayLock(a);
    check_hr("clear a locked array", VariantClear(&v), DISP_E_ARRAYISLOCKED);
    check("it stays", V_VT(&v) == (VT_ARRAY | VT_I4) && V_ARRAY(&v) == a);
    check_hr("copy it", VariantCopy(&w, &v), S_OK);
    check("the copy is not locked", V_VT(&w) == (VT_ARRAY | VT_I4) && V_ARRAY(&w) != a && V_ARRAY(&w)->cLocks == 0);
    check_hr("copy over it", VariantCopy(&v, &w), DISP_E_ARRAYISLOCKED);
    SafeArrayUnlock(a);
    check_hr("clear it unlocked", VariantClear(&v), S_OK);
    check_hr("and the copy", VariantClear(&w), S_OK);

    BSTR s = (BSTR)&s;
    a = SafeArrayCreateVector(VT_I2, 0, 3);
    check_hr("a string of shorts", BstrFromVector(a, &s), DISP_E_TYPEMISMATCH);
    check("no string", s == NULL);
    SafeArrayDestroy(a);
    SAFEARRAYBOUND three = {3, 0}, two = {2, 0}, huge[2] = {{0x80000000, 0}, {0x80000000, 0}}, pair[2] = {{2, 0}, {3, 0}};
    a = SafeArrayCreate(VT_UI1, 2, pair);
    check_hr("a string of two dimensions", BstrFromVector(a, &s), DISP_E_TYPEMISMATCH);
    SafeArrayDestroy(a);
    check_hr("a vector of no string", VectorFromBstr(NULL, &a), E_INVALIDARG);

    // 2^62 elements, whose size in bytes does not fit 64 bits.
    check("too many elements", SafeArrayCreate(VT_VARIANT, 2, huge) == NULL && SafeArrayCreate(VT_UI1, 2, huge) == NULL);
    a = SafeArrayCreate(VT_I4, 2, pair);
    SAFEARRAYBOUND most = {0xFFFFFFFF, 0};
    a->rgsabound[1].cElements = 0xFFFFFFFF;
    check_hr("too large a bound", SafeArrayRedim(a, &most), E_OUTOFMEMORY);
    a->rgsabound[1].cElements = 2;
    SafeArrayDestroy(a);

    many("texts", VT_BSTR, 20000000);
    many("objects", VT_UNKNOWN, 20000000);
    many("VARIANTs", VT_VARIANT, 10000000);
    many("numbers", VT_I4, 20000000);

    // An array in itself: the element is a copy of what the array was.
    a = SafeArrayCreateVector(VT_VARIANT, 0, 2);
    LONG first = 0, second = 1;
    V_VT(&v) = VT_BSTR, V_BSTR(&v) = SysAllocString(L"first");
    SafeArrayPutElement(a, &first, &v);
    VariantClear(&v);
    V_VT(&v) = VT_ARRAY | VT_VARIANT, V_ARRAY(&v) = a;
    check_hr("an array into itself", SafeArrayPutElement(a, &second, &v), S_OK);
    check_hr("and again", SafeArrayPutElement(a, &second, &v), S_OK);
    VARIANT *in = a->pvData;
    in = V_VT(&in[1]) == (VT_ARRAY | VT_VARIANT) ? V_ARRAY(&in[1])->pvData : NULL;
    check("it has the array as it was", in && V_VT(&in[0]) == VT_BSTR && !wcscmp(V_BSTR(&in[0]), L"first") && V_VT(&in[1]) == (VT_ARRAY | VT_VARIANT));
    in = in ? V_ARRAY(&in[1])->pvData : NULL;
    check("and that the one before", in && V_VT(&in[0]) == VT_BSTR && V_VT(&in[1]) == VT_EMPTY);
    check_hr("copy an element over its array", VariantCopy(&v, &((VARIANT *)a->pvData)[1]), S_OK);
    check("the element's copy", V_VT(&v) == (VT_ARRAY | VT_VARIANT) && V_ARRAY(&v)->rgsabound[0].cElements == 2);
    check_hr("clear it", VariantClear(&v), S_OK);

    // A copy that cannot be made leaves the target as it was.
    V_VT(&v) = 0x1234;
    V_VT(&w) = VT_I4, V_I4(&w) = 5;
    check_hr("copy no type", VariantCopy(&w, &v), DISP_E_BADVARTYPE);
    check("the target stays", V_VT(&w) == VT_I4 && V_I4(&w) == 5);

    // A reference to a VARIANT that is a reference; and to itself.
    LONG number = 41;
    VARIANT ref;
    V_VT(&ref) = VT_BYREF | VT_I4, V_I4REF(&ref) = &number;
    V_VT(&v) = VT_BYREF | VT_VARIANT, V_VARIANTREF(&v) = &ref;
    check_hr("copy through two references", VariantCopyInd(&w, &v), S_OK);
    check("the number", V_VT(&w) == VT_I4 && V_I4(&w) == 41);
    check_hr("change the type through two", VariantChangeType(&w, &v, 0, VT_R8), S_OK);
    check("the number as another", V_VT(&w) == VT_R8 && V_R8(&w) == 41);
    V_VARIANTREF(&v) = &v;
    check_hr("a reference to itself", VariantCopyInd(&w, &v), E_INVALIDARG);
    VariantInit(&v), VariantInit(&w);

    // Records.
    a = SafeArrayCreateEx(VT_RECORD, 1, &three, &me);
    Rec x = {1, SysAllocString(L"one")};
    for (LONG i = 0; i < 3; i++) x.number = i + 1, SafeArrayPutElement(a, &i, &x);
    asked("three records", "copy1 copy2 copy3 ");
    check_hr("one fewer", SafeArrayRedim(a, &two), S_OK);
    asked("the last one goes", "clear3 ");
    check_hr("destroy", SafeArrayDestroy(a), S_OK);
    asked("the others go", "clear1 clear2 ");
    V_VT(&v) = VT_RECORD, V_RECORDINFO(&v) = &me, V_RECORD(&v) = create(&me), refs++;
    copy(&me, &x, V_RECORD(&v));
    said[0] = 0;
    check_hr("copy a record's VARIANT", VariantCopy(&w, &v), S_OK);
    asked("a new record", "copy3 ");
    check("another one", V_RECORD(&w) != V_RECORD(&v) && !wcscmp(((Rec *)V_RECORD(&w))->text, L"one") && refs == 3);
    check_hr("clear it", VariantClear(&w), S_OK);
    asked("its fields go", "clear3 ");
    VARIANT r;
    VariantInit(&r);
    V_VT(&r) = VT_RECORD | VT_BYREF, V_RECORDINFO(&r) = &me, V_RECORD(&r) = V_RECORD(&v);
    check_hr("copy through a reference", VariantCopyInd(&w, &r), S_OK);
    check("a record of its own", V_VT(&w) == VT_RECORD && V_RECORD(&w) != V_RECORD(&v));
    asked("copied", "copy3 ");
    VariantClear(&w), said[0] = 0;
    check_hr("clear the reference", VariantClear(&r), S_OK);
    asked("the record stays", "");
    VariantClear(&v);
    check("every reference is back", refs == 1);

    // An array in the program's own memory.
    static struct { char before[16]; SAFEARRAY a; } mine;
    static LONG data[4] = {1, 2, 3, 4};
    for (int i = 0; i < 3; i++) {
        static const WORD flags[] = {FADF_AUTO, FADF_STATIC, FADF_EMBEDDED};
        a = &mine.a;
        for (int k = 0; k < 4; k++) data[k] = k + 1;
        a->cDims = 1, a->fFeatures = flags[i], a->cbElements = 4, a->pvData = data, a->rgsabound[0].cElements = 4, a->rgsabound[0].lLbound = 0;
        check_hr("copy an array of the program's memory", SafeArrayCopy(a, &b), S_OK);
        check("the copy is oleaut32's", b->fFeatures == 0 && b->pvData != data && ((LONG *)b->pvData)[3] == 4);
        check_hr("destroy the copy", SafeArrayDestroy(b), S_OK);
        check_hr("destroy it", SafeArrayDestroy(a), S_OK);
        check("its memory is zero", a->pvData == data && !data[0] && !data[3]);
    }
    a = SafeArrayCreateVector(VT_I4, 0, 2), b = SafeArrayCreateVector(VT_R4, 0, 2);
    SafeArrayDestroyData(a);
    check("a vector's data stays in its block", a->pvData != NULL);
    check_hr("copy between types that own nothing", SafeArrayCopyData(a, b), S_OK);
    SafeArrayDestroy(b), b = SafeArrayCreateVector(VT_I8, 0, 2);
    check_hr("but not between sizes", SafeArrayCopyData(a, b), E_INVALIDARG);
    a->fFeatures |= FADF_FIXEDSIZE;
    check_hr("a fixed size", SafeArrayRedim(a, &three), DISP_E_ARRAYISLOCKED);
    SafeArrayDestroy(a), SafeArrayDestroy(b);

    // An array of a fixed size in the program's memory, as in the section redim
    // of m11_waves_open_probe (r2). Without FADF_FIXEDSIZE Windows takes such
    // memory for its heap's, and the process ends: no program does that.
    a = &mine.a;
    for (int k = 0; k < 4; k++) data[k] = k + 1;
    a->cDims = 1, a->fFeatures = FADF_STATIC | FADF_FIXEDSIZE, a->cbElements = 4, a->pvData = data, a->rgsabound[0].cElements = 4, a->rgsabound[0].lLbound = 0;
    check_hr("fewer in the program's memory", SafeArrayRedim(a, &two), DISP_E_ARRAYISLOCKED);
    check("nothing is changed", a->pvData == data && a->rgsabound[0].cElements == 4 && data[3] == 4);
    check_hr("no data there", SafeArrayDestroyData(a), S_OK);
    check("it is zero and stays", a->pvData == data && !data[0] && !data[3]);
    return finish();
}
