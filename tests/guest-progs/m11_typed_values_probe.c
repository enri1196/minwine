// level: crt
// link: ole32 oleaut32 gdi32 uuid
//
// M11, D1488, observation only: what oleaut32's values and pictures do that
// Microsoft does not document. In which order an object, a record and an array
// are let go, and what the program's code sees meanwhile; NULL as a BSTR; the
// locks of a SAFEARRAY; what a JPEG becomes; PropVariantCopy and
// PropVariantClear with values of the types that they half know.
// It prints names, counts, answers, types and colours.
//
// Each part runs in a process of its own (native run D11 ended early: Windows
// frees twice what a Release destroys that a destroy calls, and some types
// of a destination damage its heap).
#include "m11_typed.h"
#include <oleauto.h>
#include <olectl.h>
#include <propidl.h>
#include "m11_typed_jpeg.h"

#define COUNT(a) (sizeof(a) / sizeof *(a))

// ------------------------------------------------------------ what the program's code sees

/// What was called, with the type of `seen` and the locks of `array` as they
/// were then.
static char calls[2000];
static const VARIANT *seen;
static const SAFEARRAY *array;
static void said(const char *what) {
    char b[80];
    int n = snprintf(b, sizeof b, " %s", what);
    if (seen) n += snprintf(b + n, sizeof b - n, "[type %x%s]", seen->vt, seen->punkVal ? "" : ", NULL");
    if (array) n += snprintf(b + n, sizeof b - n, "[%lu locks]", (unsigned long)array->cLocks);
    if (strlen(calls) + n < sizeof calls) strcat(calls, b);
}
static void shows(const char *what, HRESULT hr) {
    printf("%s: %08lx%s\n", what, (unsigned long)hr, *calls ? calls : " nothing");
    fflush(stdout);
    *calls = 0;
}

typedef struct {
    const void *vtbl;
    const char *name;
    LONG count;
    void (*released)(void);
} Obj;
static HRESULT STDMETHODCALLTYPE obj_qi(Obj *o, REFIID iid, void **out) {
    const int known = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IDispatch);
    *out = known ? o : NULL;
    if (known) InterlockedIncrement(&o->count);
    return known ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE obj_addref(Obj *o) {
    char b[40];
    snprintf(b, sizeof b, "%s+", o->name);
    said(b);
    return InterlockedIncrement(&o->count);
}
static ULONG STDMETHODCALLTYPE obj_release(Obj *o) {
    char b[40];
    snprintf(b, sizeof b, "%s-", o->name);
    said(b);
    ULONG n = InterlockedDecrement(&o->count);
    void (*f)(void) = o->released;
    o->released = NULL;
    if (f) f();
    return n;
}
static HRESULT STDMETHODCALLTYPE obj_no(void) { return E_NOTIMPL; }
static const void *const obj_vtbl[] = {obj_qi, obj_addref, obj_release, obj_no, obj_no, obj_no, obj_no};
static Obj one = {obj_vtbl, "one", 1, NULL}, two = {obj_vtbl, "two", 1, NULL};
#define UNK(o) ((IUnknown *)&(o))

/// A record of two numbers, whose description says what is asked of it.
typedef struct {
    int a, b;
} Rec;
static LONG live;
static HRESULT STDMETHODCALLTYPE rec_qi(Obj *o, REFIID iid, void **out) {
    const int known = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IRecordInfo);
    *out = known ? o : NULL;
    if (known) said("query"), InterlockedIncrement(&o->count);
    return known ? S_OK : E_NOINTERFACE;
}
static HRESULT STDMETHODCALLTYPE rec_init(void *o UNUSED, Rec *r) { return said("init"), *r = (Rec){7, 7}, S_OK; }
static HRESULT STDMETHODCALLTYPE rec_clear(void *o UNUSED, Rec *r) {
    char b[20];
    return snprintf(b, sizeof b, "clear(%d)", r->a), said(b), *r = (Rec){0, 0}, S_OK;
}
static HRESULT STDMETHODCALLTYPE rec_copy(void *o UNUSED, Rec *from, Rec *to) {
    char b[30];
    return snprintf(b, sizeof b, "copy(%d over %d)", from->a, to->a), said(b), *to = *from, S_OK;
}
static HRESULT STDMETHODCALLTYPE rec_guid(void *o UNUSED, GUID *g) {
    static const GUID mine = {0x5a1c0de4, 1, 2, {3, 4, 5, 6, 7, 8, 9, 10}};
    return said("guid"), *g = mine, S_OK;
}
static HRESULT STDMETHODCALLTYPE rec_name(void *o UNUSED, BSTR *b) { return said("name"), *b = SysAllocString(L"Rec"), S_OK; }
static HRESULT STDMETHODCALLTYPE rec_size(void *o UNUSED, ULONG *n) { return said("size"), *n = sizeof(Rec), S_OK; }
static HRESULT STDMETHODCALLTYPE rec_no(void) { return said("other"), E_NOTIMPL; }
static BOOL STDMETHODCALLTYPE rec_same(void *o, void *p) { return said("matches"), o == p; }
static Rec *STDMETHODCALLTYPE rec_create(void *o UNUSED) {
    said("create");
    live++;
    return CoTaskMemAlloc(sizeof(Rec));
}
static HRESULT STDMETHODCALLTYPE rec_create_copy(void *o UNUSED, Rec *from, Rec **to) {
    char b[30];
    snprintf(b, sizeof b, "create-copy(%d)", from ? from->a : -1), said(b);
    live++;
    *to = CoTaskMemAlloc(sizeof(Rec));
    **to = *from;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE rec_destroy(void *o UNUSED, Rec *r) {
    char b[30];
    snprintf(b, sizeof b, "destroy(%d)", r ? r->a : -1), said(b);
    live--;
    CoTaskMemFree(r);
    return S_OK;
}
static const void *const rec_vtbl[] = {rec_qi, obj_addref, obj_release, rec_init, rec_clear, rec_copy, rec_guid, rec_name,
                                       rec_size, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_same, rec_create,
                                       rec_create_copy, rec_destroy};
static Obj info = {rec_vtbl, "info", 1, NULL};
#define INFO ((IRecordInfo *)&info)
static Rec *new_rec(int a) {
    Rec *r = CoTaskMemAlloc(sizeof *r);
    live++;
    return *r = (Rec){a, a}, r;
}
#ifdef _WIN64
#define SET_REC(v, r) ((v).pvRecord = (r), (v).pRecInfo = INFO)
#else
#define SET_REC(v, r) (((void **)&(v).llVal)[0] = (r), ((void **)&(v).llVal)[1] = INFO)
#endif

static void show_variant(const char *what, const VARIANT *v) {
    printf("  %s: type %04x, value %s\n", what, v->vt, v->punkVal ? "there" : "NULL");
}
static VARIANT var(VARTYPE t, void *p) {
    VARIANT v;
    VariantInit(&v);
    v.vt = t, v.byref = p;
    return v;
}

// ------------------------------------------------------------ VARIANTs

static VARIANT again;
static HRESULT inner;
static void clears_again(void) { inner = VariantClear(&again); }
static void clear_order(void) {
    again = var(VT_UNKNOWN, &one), seen = &again;
    one.released = clears_again, inner = 0xDEAD;
    HRESULT hr = VariantClear(&again);
    shows("clear of an object", hr);
    printf("  inner %08lx, references %ld\n", (unsigned long)inner, one.count);
    show_variant("after", &again);
    one.count = 1;

    again = var(VT_RECORD, NULL);
    SET_REC(again, new_rec(1)), info.released = clears_again;
    shows("clear of a record", VariantClear(&again));
    show_variant("after", &again);
    info.count = 1, info.released = NULL;

    SAFEARRAYBOUND b = {2, 0};
    SAFEARRAY *a = SafeArrayCreate(VT_UNKNOWN, 1, &b);
    LONG i = 0;
    SafeArrayPutElement(a, &i, UNK(one));
    again = var(VT_ARRAY | VT_UNKNOWN, a), array = a;
    shows("put of an object", 0);
    one.released = clears_again, inner = 0xDEAD;
    shows("clear of an array", VariantClear(&again));
    printf("  inner %08lx\n", (unsigned long)inner);
    show_variant("after", &again);
    array = NULL;
    one.count = 1, one.released = NULL;
    again = var(VT_BSTR, SysAllocString(L"text"));
    VariantClear(&again);
    show_variant("a string after", &again);
}
static void clear_no_record(void) {
    again = var(VT_RECORD, NULL), seen = &again;
    SET_REC(again, NULL);
    shows("clear of no record", VariantClear(&again));
    info.count = 1;
}
static void clear_no_info(void) {
    again = var(VT_RECORD, NULL);
    shows("clear of a record without a description", VariantClear(&again));
}
static void crashes(void) { *(volatile int *)16 = 1; }
/// A crash that belongs to the question.
static void meant(void (*f)(void)) {
    part("(a crash is meant here)", f);
    fails = 0;
}
static void clears(void) { VariantClear(&again); }
static void clear_crash(void) {
    again = var(VT_UNKNOWN, &one), seen = NULL;
    one.released = crashes;
    meant(clears);
    show_variant("after the crash", &again);
    one.count = 1;
}
static void copy_order(void) {
    VARIANT s = var(VT_UNKNOWN, &one);
    again = var(VT_UNKNOWN, &two), seen = &again;
    shows("copy of an object over another", VariantCopy(&again, &s));
    show_variant("after", &again);
    again = var(VT_UNKNOWN, &two);
    shows("copy of a reference over another", (s = var(VT_UNKNOWN | VT_BYREF, &(void *){&one}), VariantCopyInd(&again, &s)));
    again = var(VT_UNKNOWN, &two), s = var(VT_UNKNOWN, &one);
    shows("change over another", VariantChangeType(&again, &s, 0, VT_DISPATCH));
    show_variant("after", &again);
    again = var(VT_DISPATCH, &one);
    shows("change in place", VariantChangeType(&again, &again, 0, VT_UNKNOWN));
    show_variant("after", &again);
    again = var(VT_UNKNOWN, &two), s = var(VT_RECORD, NULL);
    SET_REC(s, new_rec(2));
    shows("copy of a record over an object", VariantCopy(&again, &s));
    printf("  the same record: %d, records %ld\n", again.byref == s.byref, live);
    shows("clear of the copy", VariantClear(&again));
    shows("clear of the first", VariantClear(&s));
    printf("  records %ld\n", live);
    one.count = two.count = info.count = 1;
}
static void copy_no_record(void) {
    VARIANT s = var(VT_RECORD, NULL);
    SET_REC(s, NULL);
    again = var(VT_EMPTY, NULL);
    shows("copy of no record", VariantCopy(&again, &s));
    show_variant("after", &again);
    info.count = 1;
}
static void over(VARTYPE t) {
    VARIANT s = var(VT_UNKNOWN, &one), d = var(t, &two);
    shows("copy", VariantCopy(&d, &s));
    show_variant("after", &d);
    one.count = two.count = 1, d = var(t, &two);
    shows("change", VariantChangeType(&d, &s, 0, VT_UNKNOWN));
    show_variant("after", &d);
}
static void over_unknown(void) { over(0x7FFF); }
static void over_15(void) { over(15); }
static void over_id(void) { over(VT_CLSID); }
static void over_byref(void) { over(VT_BYREF); }
static void over_vector(void) { over(VT_VECTOR | VT_I4); }
static void over_locked(void) {
    VARIANT s = var(VT_UNKNOWN, &one);
    SAFEARRAYBOUND b = {1, 0};
    SAFEARRAY *a = SafeArrayCreate(VT_I4, 1, &b);
    SafeArrayLock(a);
    VARIANT d = var(VT_ARRAY | VT_I4, a);
    shows("copy over a locked array", VariantCopy(&d, &s));
    show_variant("after", &d);
    s = var(VT_ARRAY | VT_I4, a);
    d = var(VT_UNKNOWN, &two);
    shows("copy of a locked array", VariantCopy(&d, &s));
    printf("  locks: source %lu, copy %lu\n", (unsigned long)a->cLocks, (unsigned long)(d.vt & VT_ARRAY ? d.parray->cLocks : 99));
    one.count = two.count = 1;
}
static VARIANT *nowhere = (VARIANT *)16;
static void copies_nowhere(void) {
    VARIANT s = var(VT_UNKNOWN, &one);
    VariantCopy(nowhere, &s);
}
static void copy_nowhere(void) {
    seen = NULL;
    meant(copies_nowhere);
    shows("copy to no memory", 0);
    one.count = 1;
}

static const char *kind(BSTR b) { return !b ? "NULL" : SysStringByteLen(b) ? "a text" : "an empty one"; }
/// NULL is the empty string; does a copy of it stay NULL?
static void null_text(void) {
    VARIANT s = var(VT_BSTR, NULL), d;
    BSTR none = NULL;
    HRESULT hr;
    seen = NULL;
#define NONE(what, call)                                                                                                \
    do {                                                                                                               \
        VariantInit(&d);                                                                                               \
        hr = call;                                                                                                     \
        printf("%s: %08lx, type %04x, %s\n", what, (unsigned long)hr, d.vt, d.vt == VT_BSTR ? kind(d.bstrVal) : "-");   \
    } while (0)
    NONE("VariantCopy", VariantCopy(&d, &s));
    NONE("VariantCopyInd", VariantCopyInd(&d, &s));
    s = var(VT_BSTR | VT_BYREF, &none);
    NONE("VariantCopyInd of a reference", VariantCopyInd(&d, &s));
    NONE("VariantChangeType of a reference", VariantChangeType(&d, &s, 0, VT_BSTR));
    VARIANT in = var(VT_BSTR, NULL);
    s = var(VT_VARIANT | VT_BYREF, &in);
    NONE("VariantCopyInd of a VARIANT", VariantCopyInd(&d, &s));
    NONE("VariantChangeType", VariantChangeType(&d, &in, 0, VT_BSTR));

    SAFEARRAYBOUND b = {2, 0};
    SAFEARRAY *a = SafeArrayCreate(VT_BSTR, 1, &b), *c = NULL, *t = SafeArrayCreate(VT_BSTR, 1, &b);
    LONG i = 1;
    BSTR out = (BSTR)L"mark", word = SysAllocString(L"word");
    hr = SafeArrayPutElement(a, &i, word);
    printf("put: %08lx\n", (unsigned long)hr);
    hr = SafeArrayPutElement(a, &i, NULL);
    printf("put of NULL: %08lx, %s\n", (unsigned long)hr, kind(((BSTR *)a->pvData)[1]));
    i = 0;
    hr = SafeArrayGetElement(a, &i, &out);
    printf("get of NULL: %08lx, %s\n", (unsigned long)hr, kind(out));
    hr = SafeArrayCopy(a, &c);
    printf("copy of an array: %08lx, %s\n", (unsigned long)hr, kind(((BSTR *)c->pvData)[0]));
    ((BSTR *)t->pvData)[0] = word;
    hr = SafeArrayCopyData(a, t);
    printf("copy of its data: %08lx, %s\n", (unsigned long)hr, kind(((BSTR *)t->pvData)[0]));
    a = SafeArrayCreate(VT_VARIANT, 1, &b);
    ((VARIANT *)a->pvData)[0] = var(VT_BSTR, NULL);
    hr = SafeArrayCopy(a, &c);
    printf("copy of an array of VARIANTs: %08lx, type %04x, %s\n", (unsigned long)hr, ((VARIANT *)c->pvData)[0].vt,
           kind(((VARIANT *)c->pvData)[0].bstrVal));
    NONE("get of a VARIANT", SafeArrayGetElement(a, &i, &d));
    in = var(VT_BSTR, NULL);
    i = 1;
    hr = SafeArrayPutElement(a, &i, &in);
    printf("put of a VARIANT: %08lx, %s\n", (unsigned long)hr, kind(((VARIANT *)a->pvData)[1].bstrVal));
}
static void compare_texts(void) {
    static const struct { const WCHAR *a, *b; } t[] = {{L"a", L"B"}, {L"a", L"A"}, {L"-a", L"b"}, {L"co-op", L"coop"}, {L"\u00e9", L"f"}};
    for (size_t i = 0; i < COUNT(t); i++) {
        BSTR a = SysAllocString(t[i].a), b = SysAllocString(t[i].b);
        printf("compare %u: %lx %lx %lx\n", (unsigned)i, (unsigned long)VarBstrCmp(a, b, 0, 0),
               (unsigned long)VarBstrCmp(a, b, 0, NORM_IGNORECASE), (unsigned long)VarBstrCmp(a, b, 0x409, 0));
    }
    BSTR odd = SysAllocStringByteLen("a\0b", 3), even = SysAllocStringLen(L"a", 1), nul = SysAllocStringLen(L"a\0b", 3);
    printf("an odd byte: %lx, NUL inside: %lx\n", (unsigned long)VarBstrCmp(odd, even, 0, 0), (unsigned long)VarBstrCmp(nul, even, 0, 0));
}

// ------------------------------------------------------------ SAFEARRAYs

static SAFEARRAY *shared;
static volatile LONG ready;
enum { TIMES = 200000 };
static DWORD WINAPI locks(void *data UNUSED) {
    InterlockedIncrement(&ready);
    while (ready < 2) YieldProcessor();
    for (int i = 0; i < TIMES; i++) SafeArrayLock(shared), SafeArrayUnlock(shared);
    return 0;
}
static void lock_race(void) {
    SAFEARRAYBOUND b = {1, 0};
    int odd = 0;
    shared = SafeArrayCreate(VT_I4, 1, &b);
    for (int r = 0; r < 5; r++) {
        HANDLE t[2];
        shared->cLocks = 1000, ready = 0;
        for (int i = 0; i < 2; i++) t[i] = CreateThread(NULL, 0, locks, NULL, 0, NULL);
        WaitForMultipleObjects(2, t, TRUE, INFINITE);
        odd += shared->cLocks != 1000;
    }
    printf("rounds in which two threads lost a lock: %s\n", odd ? "some" : "none");
}
static SAFEARRAY *of_type(VARTYPE t, ULONG n) {
    SAFEARRAYBOUND b = {n, 0};
    return SafeArrayCreateEx(t, 1, &b, t == VT_RECORD ? INFO : NULL);
}
static void element_order(void) {
    LONG i = 0;
    IUnknown *u = NULL;
    SAFEARRAY *a = of_type(VT_UNKNOWN, 2), *c = NULL;
    array = a, seen = NULL;
    shows("put of an object", SafeArrayPutElement(a, &i, UNK(one)));
    two.count = 1;
    // What the element is while the old one is let go.
    shows("put over it", SafeArrayPutElement(a, &i, UNK(two)));
    shows("get", SafeArrayGetElement(a, &i, &u));
    shows("copy", SafeArrayCopy(a, &c));
    shows("destroy of the copy", SafeArrayDestroy(c));
    shows("destroy", SafeArrayDestroy(a));
}
static void copies_meanwhile(void) {
    SAFEARRAY *c = NULL;
    inner = SafeArrayCopy((SAFEARRAY *)array, &c);
}
static void redims_meanwhile(void) {
    SAFEARRAYBOUND less = {1, 0};
    inner = SafeArrayRedim((SAFEARRAY *)array, &less);
}
/// The element's Release uses the array that is destroyed or made smaller.
static void element_again(void) {
    LONG i = 1;
    SAFEARRAY *a = of_type(VT_UNKNOWN, 2);
    array = a, seen = NULL;
    SafeArrayPutElement(a, &i, UNK(two));
    *calls = 0, inner = 0xDEAD;
    two.released = copies_meanwhile;
    SAFEARRAYBOUND less = {1, 0};
    shows("redim that lets an object go", SafeArrayRedim(a, &less));
    printf("  copied meanwhile: %08lx\n", (unsigned long)inner);
    i = 0;
    SafeArrayPutElement(a, &i, UNK(one));
    *calls = 0, inner = 0xDEAD;
    one.released = redims_meanwhile;
    shows("destroy", SafeArrayDestroy(a));
    printf("  redimensioned meanwhile: %08lx\n", (unsigned long)inner);
}
static void element_variants(void) {
    LONG i = 0;
    VARIANT v, w;
    SAFEARRAY *a = of_type(VT_VARIANT, 2);
    array = a;
    v = var(VT_UNKNOWN, &one);
    SafeArrayPutElement(a, &i, &v);
    v = var(VT_UNKNOWN, &two);
    *calls = 0;
    seen = a->pvData;
    shows("put of a VARIANT over another", SafeArrayPutElement(a, &i, &v));
    seen = NULL;
    w = var(VT_UNKNOWN, &one);
    shows("get of a VARIANT", SafeArrayGetElement(a, &i, &w));
    SAFEARRAYBOUND less = {0, 0};
    shows("redim to nothing", SafeArrayRedim(a, &less));
    one.count = two.count = 1, array = NULL;
}
static void record_order(void) {
    LONG i = 0;
    Rec r = {5, 5};
    SAFEARRAY *c = NULL, *a = NULL;
    array = NULL, seen = NULL;
    shows("nothing yet", 0);
    a = of_type(VT_RECORD, 2);
    shows("create", a ? S_OK : E_FAIL);
    array = a;
    shows("put", SafeArrayPutElement(a, &i, &r));
    r = (Rec){6, 6};
    shows("get", SafeArrayGetElement(a, &i, &r));
    shows("copy", SafeArrayCopy(a, &c));
    IRecordInfo *got = NULL;
    shows("description", SafeArrayGetRecordInfo(a, &got));
    shows("the same description again", SafeArraySetRecordInfo(a, INFO));
    shows("no description", SafeArraySetRecordInfo(a, NULL));
    shows("a description again", SafeArraySetRecordInfo(a, INFO));
    shows("destroy", SafeArrayDestroy(a));
    array = NULL;
    shows("destroy of the copy", SafeArrayDestroy(c));
    info.count = 1;
}
static SAFEARRAY *hurt;
static LONG zero_index;
static void puts_two(void) { SafeArrayPutElement(hurt, &zero_index, UNK(two)); }
static void destroys_hurt(void) { SafeArrayDestroy(hurt); }
static void element_crash(void) {
    hurt = of_type(VT_UNKNOWN, 2), array = NULL;
    SafeArrayPutElement(hurt, &zero_index, UNK(one));
    one.released = crashes;
    meant(puts_two);
    printf("a crash in a put: %lu locks, the element is %s\n", (unsigned long)hurt->cLocks,
           *(void **)hurt->pvData == &one ? "one" : *(void **)hurt->pvData == &two ? "two" : "gone");
    hurt->cLocks = 0, *(void **)hurt->pvData = &one;
    one.released = crashes;
    meant(destroys_hurt);
    printf("a crash in a destroy: %lu locks, the element is %s\n", (unsigned long)hurt->cLocks,
           *(void **)hurt->pvData == &one ? "one" : "gone");
    one.count = two.count = 1, *calls = 0;
}
static SAFEARRAY *empty_array;
static void *place;
static void of_index(void) {
    place = (void *)1;
    HRESULT hr = SafeArrayPtrOfIndex(empty_array, &zero_index, &place);
    printf("address without data: %08lx, %s\n", (unsigned long)hr, place == (void *)1 ? "not written" : place ? "somewhere" : "NULL");
}
static void gets_none(void) {
    int n = 77;
    HRESULT hr = SafeArrayGetElement(empty_array, &zero_index, &n);
    printf("get without data: %08lx, %d\n", (unsigned long)hr, n);
}
static void accesses_none(void) {
    void *p = (void *)1;
    HRESULT hr = SafeArrayAccessData(empty_array, &p);
    printf("access without data: %08lx, %s, %lu locks\n", (unsigned long)hr, p ? "somewhere" : "NULL", (unsigned long)empty_array->cLocks);
}
static void copies_none(void) {
    SAFEARRAY *c = NULL;
    HRESULT hr = SafeArrayCopy(empty_array, &c);
    printf("copy without data: %08lx, data %s\n", (unsigned long)hr, c && c->pvData ? "there" : "NULL");
}
static void without_data(void) {
    SafeArrayAllocDescriptorEx(VT_I4, 1, &empty_array);
    empty_array->rgsabound[0] = (SAFEARRAYBOUND){3, 0}, empty_array->cbElements = 4;
    part("of-index", of_index);
    part("gets-none", gets_none);
    part("accesses-none", accesses_none);
    part("copies-none", copies_none);
}
static void null_out(void) {
    hurt = of_type(VT_I4, 1);
    printf("access to nowhere: %08lx, %lu locks\n", (unsigned long)SafeArrayAccessData(hurt, NULL), (unsigned long)hurt->cLocks);
    hurt->cLocks = 0xFFFF;
    HRESULT hr = SafeArrayLock(hurt);
    printf("lock of 65535: %08lx, %lx locks\n", (unsigned long)hr, (unsigned long)hurt->cLocks);
    hurt->cLocks = 0xFFFFFFFF;
    hr = SafeArrayLock(hurt);
    printf("lock of the most: %08lx, %lx locks\n", (unsigned long)hr, (unsigned long)hurt->cLocks);
}

// ------------------------------------------------------------ records and libraries of oleaut32's own

/// A record with one of each that is let go.
typedef struct {
    IUnknown *object;
    VARIANT v;
    BSTR text;
} Mixed;
DEFINE_GUID(LIBID_Mine, 0x5a1c0de5, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Mixed, 0x5a1c0de6, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
static const WCHAR *library_file;
static void make_library(void) {
    static const struct { const WCHAR *name; VARTYPE t; } fields[] = {{L"object", VT_UNKNOWN}, {L"v", VT_VARIANT}, {L"text", VT_BSTR}};
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *t = NULL;
    library_file = temp_name(L"minwine typed values.tlb");
    DeleteFileW(library_file);
    HRESULT hr = CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, library_file, &l);
    if (hr == S_OK) hr = ICreateTypeLib2_SetGuid(l, &LIBID_Mine);
    if (hr == S_OK) hr = ICreateTypeLib2_SetName(l, (WCHAR *)L"Mine");
    if (hr == S_OK) hr = ICreateTypeLib2_CreateTypeInfo(l, (WCHAR *)L"Mixed", TKIND_RECORD, &t);
    if (hr == S_OK) hr = ICreateTypeInfo_SetGuid(t, &GUID_Mixed);
    // As a C compiler lays it out.
    if (hr == S_OK) hr = ICreateTypeInfo_SetAlignment(t, 8);
    for (UINT i = 0; hr == S_OK && i < COUNT(fields); i++) {
        VARDESC d;
        memset(&d, 0, sizeof d);
        d.memid = MEMBERID_NIL, d.varkind = VAR_PERINSTANCE, d.elemdescVar.tdesc.vt = fields[i].t;
        hr = ICreateTypeInfo_AddVarDesc(t, i, &d);
        if (hr == S_OK) hr = ICreateTypeInfo_SetVarName(t, i, (WCHAR *)fields[i].name);
    }
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(t);
    if (hr == S_OK) hr = ICreateTypeLib2_SaveAllChanges(l);
    printf("library: %08lx\n", (unsigned long)hr);
    DROP(t);
    DROP(l);
}
static IRecordInfo *mixed_info;
static Mixed *mixed;
static void open_library(void) {
    ITypeLib *l = NULL;
    ITypeInfo *t = NULL;
    ULONG n = 0;
    make_library();
    HRESULT hr = LoadTypeLibEx(library_file, REGKIND_NONE, &l);
    if (hr == S_OK) hr = ITypeLib_GetTypeInfoOfGuid(l, &GUID_Mixed, &t);
    if (hr == S_OK) hr = GetRecordInfoFromTypeInfo(t, &mixed_info);
    if (hr == S_OK) hr = IRecordInfo_GetSize(mixed_info, &n);
    printf("record: %08lx, %lu bytes of %u\n", (unsigned long)hr, (unsigned long)n, (unsigned)sizeof(Mixed));
    if (n != sizeof(Mixed)) ExitProcess(3);
    mixed = IRecordInfo_RecordCreate(mixed_info);
}
static void show_mixed(const char *what) {
    printf("  %s: object %s, type %x, text %s\n", what, !mixed->object ? "NULL" : mixed->object == UNK(one) ? "one" : "two", mixed->v.vt, kind(mixed->text));
}
static void again_record(void) {
    show_mixed("meanwhile");
    inner = IRecordInfo_RecordClear(mixed_info, mixed);
}
static void own_clear(void) {
    open_library();
    *mixed = (Mixed){UNK(one), var(VT_UNKNOWN, &two), SysAllocString(L"text")};
    one.released = two.released = again_record, inner = 0xDEAD;
    HRESULT hr = IRecordInfo_RecordClear(mixed_info, mixed);
    shows("RecordClear", hr);
    printf("  inner %08lx, one %ld, two %ld\n", (unsigned long)inner, one.count, two.count);
    show_mixed("after");
}
static void own_copy(void) {
    open_library();
    Mixed from = {UNK(one), var(VT_BSTR, NULL), NULL};
    *mixed = (Mixed){UNK(two), var(VT_UNKNOWN, &two), SysAllocString(L"text")};
    HRESULT hr = IRecordInfo_RecordCopy(mixed_info, &from, mixed);
    shows("RecordCopy", hr);
    show_mixed("after");
    printf("  the string in the VARIANT: %s\n", kind(mixed->v.bstrVal));
}
static void own_fields(void) {
    open_library();
    VARIANT v = var(VT_UNKNOWN, &one);
    *mixed = (Mixed){UNK(two), var(VT_UNKNOWN, &two), SysAllocString(L"text")};
    two.released = NULL;
    HRESULT hr = IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUTREF, mixed, L"object", &v);
    shows("PutField of an object", hr);
    show_mixed("after");
    hr = IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"v", &v);
    shows("PutField of a VARIANT", hr);
    show_mixed("after");
    v = var(VT_BSTR, NULL);
    hr = IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"text", &v);
    shows("PutField of no text", hr);
    show_mixed("after");
    VariantInit(&v);
    mixed->text = NULL;
    hr = IRecordInfo_GetField(mixed_info, mixed, L"text", &v);
    printf("GetField of no text: %08lx, type %x, %s\n", (unsigned long)hr, v.vt, kind(v.bstrVal));
}

/// One file, loaded by two threads at one moment: one library or two?
static ITypeLib *loads[2];
static LONG libraries_differ, load_fails;
static void loads_it(int k) {
    if (LoadTypeLibEx(library_file, REGKIND_NONE, &loads[k]) != S_OK) InterlockedIncrement(&load_fails);
}
static void loads_0(int r UNUSED) { loads_it(0); }
static void loads_1(int r UNUSED) { loads_it(1); }
static void compares_libraries(int r UNUSED) {
    libraries_differ += loads[0] != loads[1];
    for (int k = 0; k < 2; k++) DROP(loads[k]);
}
static void library_twice(void) {
    make_library();
    loads_0(0), loads_1(0);
    printf("one after the other: %s\n", loads[0] == loads[1] ? "one library" : "two libraries");
    for (int k = 0; k < 2; k++) DROP(loads[k]);
    together(300, loads_0, loads_1, NULL, compares_libraries);
    printf("at one moment: %s, %ld failed\n", libraries_differ ? "sometimes two libraries" : "one library", load_fails);
}

// ------------------------------------------------------------ pictures

static void picture(const char *name, const void *bytes, ULONG n) {
    IStream *s = NULL;
    IPicture *p = NULL;
    LARGE_INTEGER zero = {{0}};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    IStream_Write(s, bytes, n, NULL);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    HRESULT hr = OleLoadPicture(s, 0, FALSE, &IID_IPicture, (void **)&p);
    printf("%s: %08lx\n", name, (unsigned long)hr);
    if (p) {
        OLE_HANDLE h = 0;
        short type = -9;
        LONG w = 0, t = 0, size = 0;
        DWORD bits = 99;
        BOOL keep = 9;
        DIBSECTION d;
        memset(&d, 0, sizeof d);
        IPicture_get_Handle(p, &h);
        IPicture_get_Type(p, &type);
        IPicture_get_Width(p, &w);
        IPicture_get_Height(p, &t);
        IPicture_get_Attributes(p, &bits);
        IPicture_get_KeepOriginalFormat(p, &keep);
        const HBITMAP b = (HBITMAP)(LONG_PTR)(LONG)h;
        const int got = GetObjectW(b, sizeof d, &d);
        HDC dc = CreateCompatibleDC(NULL);
        printf("  type %d, himetric %ldx%ld at %d dpi, attributes %lx, kept %d; %s of %ldx%ld, %u bits, header %ld\n", type, w, t,
               GetDeviceCaps(dc, LOGPIXELSX), (unsigned long)bits, keep, got == sizeof d ? "a section" : "a bitmap",
               d.dsBm.bmWidth, d.dsBm.bmHeight, d.dsBm.bmBitsPixel, d.dsBmih.biHeight);
        IStream *saved = NULL;
        CreateStreamOnHGlobal(NULL, TRUE, &saved);
        hr = IPicture_SaveAsFile(p, saved, TRUE, &size);
        printf("  as a file: %08lx, %ld bytes\n", (unsigned long)hr, size);
        BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), d.dsBm.bmWidth, -d.dsBm.bmHeight, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
        static DWORD px[64 * 64];
        if (d.dsBm.bmWidth <= 64 && d.dsBm.bmHeight <= 64 && GetDIBits(dc, b, 0, d.dsBm.bmHeight, px, &bi, DIB_RGB_COLORS))
            for (LONG y = 0; y < d.dsBm.bmHeight; y++) {
                printf("  ");
                for (LONG x = 0; x < d.dsBm.bmWidth; x++) printf(" %06lx", (unsigned long)(px[y * d.dsBm.bmWidth + x] & 0xFFFFFF));
                puts("");
            }
        DeleteDC(dc);
        IStream_Release(saved);
        IPicture_Release(p);
    }
    IStream_Release(s);
    fflush(stdout);
}
#define PICTURE(n) static void pic_##n(void) { picture(#n, file_##n, sizeof file_##n); }
PICTURE(colour) PICTURE(halved) PICTURE(progressive) PICTURE(grey) PICTURE(cmyk) PICTURE(ycck)
PICTURE(png) PICTURE(cut) PICTURE(spoilt) PICTURE(headless) PICTURE(noend)

// ------------------------------------------------------------ PROPVARIANTs with a value

static PROPVARIANT from, to;
static void prop_calls(const char *what) {
    memset(&to, 0xCC, sizeof to);
    HRESULT hr = PropVariantCopy(&to, &from);
    printf("%s copy: %s\n", what, to.vt == from.vt ? to.punkVal == from.punkVal ? "the same pointer" : "another" : "not written");
    shows("  answers", hr);
    hr = PropVariantClear(&from);
    printf("  after the clear: type %04x, value %s\n", from.vt, from.punkVal ? "there" : "NULL");
    shows("  answers", hr);
}
/// The block is still one of the heap's.
static int stands(const void *p) { return HeapValidate(GetProcessHeap(), 0, p); }
static void prop_record(void) {
    Rec *r = new_rec(3);
    seen = NULL, array = NULL, live = 1;
    PropVariantInit(&from);
    from.vt = VT_RECORD;
    SET_REC(*(VARIANT *)&from, r);
    prop_calls("a record");
    printf("  records %ld, references %ld\n", live, info.count);
}
static void prop_blob(void) {
    PropVariantInit(&from);
    from.vt = 0x0FFF, from.blob.cbSize = 4, from.blob.pBlobData = CoTaskMemAlloc(4);
    memcpy(from.blob.pBlobData, "abc", 4);
    const void *p = from.blob.pBlobData;
    memset(&to, 0xCC, sizeof to);
    HRESULT hr = PropVariantCopy(&to, &from);
    printf("a BSTR_BLOB copy: %08lx, %s\n", (unsigned long)hr,
           to.vt != 0x0FFF ? "not written" : to.blob.pBlobData == p ? "the same block" : memcmp(to.blob.pBlobData, "abc", 4) ? "other bytes" : "a copy");
    hr = PropVariantClear(&from);
    printf("  clear: %08lx, type %04x, the block %s\n", (unsigned long)hr, from.vt, stands(p) ? "stands" : "is freed");
}
static void prop_blobs(void) {
    BLOB *v = CoTaskMemAlloc(2 * sizeof *v);
    for (int i = 0; i < 2; i++) v[i].cbSize = 4, v[i].pBlobData = CoTaskMemAlloc(4), memcpy(v[i].pBlobData, "xyz", 4);
    const void *p = v, *q = v[1].pBlobData;
    PropVariantInit(&from);
    from.vt = 0x1FFF, from.cal.cElems = 2, from.cal.pElems = (LONG *)v;
    memset(&to, 0xCC, sizeof to);
    HRESULT hr = PropVariantCopy(&to, &from);
    const BLOB *w = (const BLOB *)to.cal.pElems;
    printf("BSTR_BLOBs copy: %08lx, %s\n", (unsigned long)hr,
           to.vt != 0x1FFF ? "not written" : (const void *)w == p ? "the same block" : w[1].pBlobData == q ? "the same bytes" : memcmp(w[1].pBlobData, "xyz", 4) ? "other bytes" : "a copy");
    hr = PropVariantClear(&from);
    printf("  clear: %08lx, type %04x, the vector %s, the bytes %s\n", (unsigned long)hr, from.vt, stands(p) ? "stands" : "is freed",
           stands(q) ? "stand" : "are freed");
}
static void prop_variant(void) {
    PROPVARIANT *in = CoTaskMemAlloc(sizeof *in);
    PropVariantInit(in), in->vt = VT_UNKNOWN, in->punkVal = UNK(one);
    PropVariantInit(&from), from.vt = VT_VARIANT, from.pvarVal = in;
    prop_calls("a VARIANT");
    printf("  the block %s\n", stands(in) ? "stands" : "is freed");
    one.count = 1;
    // One that lies in the value itself, as far as it goes.
    PropVariantInit(&from), from.vt = VT_VARIANT, from.punkVal = UNK(one);
    printf("a pointer to an object as VT_VARIANT: %08lx\n", (unsigned long)PropVariantClear(&from));
    one.count = 1, *calls = 0;
}
static void prop_ids(VARTYPE t) {
    SAFEARRAY *a = of_type(VT_UNKNOWN, 1);
    CLSID *id = CoTaskMemAlloc(sizeof *id);
    SafeArrayPutElement(a, &zero_index, UNK(one));
    *id = IID_IUnknown, *calls = 0;
    PropVariantInit(&from), from.vt = t;
    if (t == (VT_BYREF | VT_CLSID) || t == 0xFFFF) from.puuid = id;
    if (t == (VT_ARRAY | VT_CLSID)) from.parray = a;
    if (t == (VT_BYREF | VT_ARRAY | VT_CLSID)) from.pparray = &a;
    prop_calls("an id");
    printf("  the id %s\n", stands(id) ? "stands" : "is freed");
}
static void prop_ids_array(void) { prop_ids(VT_ARRAY | VT_CLSID); }
static void prop_ids_byref(void) { prop_ids(VT_BYREF | VT_CLSID); }
static void prop_ids_both(void) { prop_ids(VT_BYREF | VT_ARRAY | VT_CLSID); }
static void prop_ids_ffff(void) { prop_ids(0xFFFF); }

static const Part parts[] = {
    {"clear-order", clear_order, 0},
    {"clear-no-record", clear_no_record, 0},
    {"clear-no-info", clear_no_info, 0},
    {"clear-crash", clear_crash, 0},
    {"copy-order", copy_order, 0},
    {"copy-no-record", copy_no_record, 0},
    {"over-unknown", over_unknown, 0},
    {"over-15", over_15, 0},
    {"over-id", over_id, 0},
    {"over-byref", over_byref, 0},
    {"over-vector", over_vector, 0},
    {"over-locked", over_locked, 0},
    {"copy-nowhere", copy_nowhere, 0},
    {"null-text", null_text, 0},
    {"compare-texts", compare_texts, 0},
    {"lock-race", lock_race, 0},
    {"element-order", element_order, 0},
    {"element-again", element_again, 0},
    {"element-variants", element_variants, 0},
    {"record-order", record_order, 0},
    {"element-crash", element_crash, 0},
    {"without-data", without_data, 0},
    {"null-out", null_out, 0},
    {"own-clear", own_clear, 0},
    {"own-copy", own_copy, 0},
    {"own-fields", own_fields, 0},
    {"library-twice", library_twice, 0},
    {"colour", pic_colour, 0},
    {"halved", pic_halved, 0},
    {"progressive", pic_progressive, 0},
    {"grey", pic_grey, 0},
    {"cmyk", pic_cmyk, 0},
    {"ycck", pic_ycck, 0},
    {"png", pic_png, 0},
    {"cut", pic_cut, 0},
    {"spoilt", pic_spoilt, 0},
    {"headless", pic_headless, 0},
    {"noend", pic_noend, 0},
    {"prop-record", prop_record, 0},
    {"prop-blob", prop_blob, 0},
    {"prop-blobs", prop_blobs, 0},
    {"prop-variant", prop_variant, 0},
    {"prop-ids-array", prop_ids_array, 0},
    {"prop-ids-byref", prop_ids_byref, 0},
    {"prop-ids-both", prop_ids_both, 0},
    {"prop-ids-ffff", prop_ids_ffff, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
