// level: crt
// link: oleaut32 ole32 uuid
//
// M11 (D1320), arrays of records, with an IRecordInfo of the
// program's own that tells what is asked of it: which of its methods the safe
// array functions call, with which records, and how the references to it are counted.
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { LONG number; BSTR text; } Rec;

static int refs = 1;
static void say(const char *what, const Rec *r) {
    printf(" %s(%ld)", what, r ? r->number : -1);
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
static IRecordInfoVtbl vtbl = {query, add, rel, init, clear, copy, guid, its_name, size, info, get, get2, put, put, names, matches, create};
static IRecordInfo me = {&vtbl};

static void done(const char *what, HRESULT hr) { printf("\n%s: %#lx, %d references\n", what, (unsigned long)hr, refs); }

static void show(SAFEARRAY *a) {
    if (!a) {
        printf("no array\n");
        return;
    }
    IRecordInfo *r = NULL;
    VARTYPE t = 0;
    HRESULT hr = SafeArrayGetVartype(a, &t), hr2 = SafeArrayGetRecordInfo(a, &r);
    printf("array: size %d, dims %u, features %#x, data %d, vartype %#lx %u, info %#lx %d, bounds %ld+%lu\n", a->cbElements == sizeof(Rec), a->cDims, a->fFeatures, a->pvData != NULL, (unsigned long)hr, t, (unsigned long)hr2, r == &me, a->rgsabound[0].lLbound, a->rgsabound[0].cElements);
    if (r) IRecordInfo_Release(r);
}

int main(void) {
    SAFEARRAYBOUND three = {3, 0}, four = {4, 0};
    SAFEARRAY *a = SafeArrayCreateEx(VT_RECORD, 1, &three, &me), *b = NULL;
    done("create", 0), show(a);
    Rec x = {1, SysAllocString(L"one")}, y = {0};
    HRESULT hr = S_OK;
    for (LONG i = 0; i < 3; i++) x.number = i + 1, hr = SafeArrayPutElement(a, &i, &x);
    done("put", hr);
    LONG i = 1;
    hr = SafeArrayGetElement(a, &i, &y);
    done("get", hr);
    printf("got %ld %ls\n", y.number, y.text);
    hr = SafeArrayCopy(a, &b);
    done("copy", hr), show(b);
    if (b) printf("its last: %ld %ls\n", ((Rec *)b->pvData)[2].number, ((Rec *)b->pvData)[2].text);
    hr = SafeArrayCopyData(a, b);
    done("copy data", hr);
    hr = SafeArrayRedim(b, &four);
    done("more", hr), show(b);
    if (b) printf("the new one: %ld %d\n", ((Rec *)b->pvData)[3].number, ((Rec *)b->pvData)[3].text != NULL);
    hr = SafeArrayDestroyData(b);
    done("destroy data", hr), show(b);
    hr = SafeArrayAllocData(b);
    done("alloc data", hr), show(b);
    hr = SafeArrayDestroy(b);
    done("destroy", hr);
    hr = SafeArraySetRecordInfo(a, &me);
    done("set", hr);
    hr = SafeArrayDestroy(a);
    done("destroy", hr);

    a = SafeArrayCreateVectorEx(VT_RECORD, 7, 2, &me);
    done("vector", 0), show(a);
    hr = SafeArrayDestroy(a);
    done("destroy", hr);
    a = SafeArrayCreateEx(VT_RECORD, 1, &three, NULL);
    done("without info", 0), show(a);
    if (a) SafeArrayDestroy(a);
    a = NULL;
    hr = SafeArrayAllocDescriptorEx(VT_RECORD, 1, &a);
    done("descriptor", hr);
    if (a) show(a), hr = SafeArraySetRecordInfo(a, &me), done("set", hr), show(a), hr = SafeArraySetRecordInfo(a, NULL), done("unset", hr), hr = SafeArrayDestroyDescriptor(a), done("destroy", hr);

    return 0;
}
