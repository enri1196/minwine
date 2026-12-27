// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1481: what the typing of combase found in the objects that ole32 and
// oleaut32 are made of. An enumerator whose Next fails when another call moved
// it meanwhile, and a method of an aggregated object that outlives the object
// it is a part of.
#include "m11_b_p14.h"
#include <oleauto.h>

// ------------------------------------------------------------ no more memory

static void *taken[8192];
static int n_taken;

/// Take all that is left of the address space, but for the smallest gaps.
static void exhaust(void) {
    for (SIZE_T size = (SIZE_T)1 << (sizeof(void *) == 8 ? 45 : 30); size >= 0x10000; size >>= 1)
        while (n_taken < 8192 && (taken[n_taken] = VirtualAlloc(NULL, size, MEM_RESERVE, PAGE_NOACCESS))) n_taken++;
}
static void give_back(void) {
    while (n_taken) VirtualFree(taken[--n_taken], 0, MEM_RELEASE);
}

// ------------------------------------------------------------ a sink that calls back

typedef struct {
    IAdviseSink s;
    LONG count;
    /// Run once, by the next AddRef.
    void (*then)(void);
} Sink;

static HRESULT STDMETHODCALLTYPE sink_qi(IAdviseSink *this, REFIID iid, void **out) {
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IAdviseSink)) return E_NOINTERFACE;
    IAdviseSink_AddRef(this);
    *out = this;
    return S_OK;
}
static ULONG STDMETHODCALLTYPE sink_addref(IAdviseSink *this) {
    Sink *s = (Sink *)this;
    ULONG n = InterlockedIncrement(&s->count);
    void (*then)(void) = s->then;
    s->then = NULL;
    if (then) then();
    return n;
}
static ULONG STDMETHODCALLTYPE sink_release(IAdviseSink *this) { return InterlockedDecrement(&((Sink *)this)->count); }
static void STDMETHODCALLTYPE sink_data(IAdviseSink *this UNUSED, FORMATETC *f UNUSED, STGMEDIUM *m UNUSED) {}
static void STDMETHODCALLTYPE sink_view(IAdviseSink *this UNUSED, DWORD aspect UNUSED, LONG lindex UNUSED) {}
static void STDMETHODCALLTYPE sink_rename(IAdviseSink *this UNUSED, IMoniker *m UNUSED) {}
static void STDMETHODCALLTYPE sink_save(IAdviseSink *this UNUSED) {}
static IAdviseSinkVtbl sink_vtbl = {sink_qi, sink_addref, sink_release, sink_data, sink_view, sink_rename, sink_save, sink_save};

static Sink sink = {{&sink_vtbl}, 1, NULL};
static IEnumSTATDATA *list;

static void exhaust_and_skip(void) {
    IEnumSTATDATA_Skip(list, 1);
    exhaust();
}

/// Learn, IEnumConnections::Next: "If an error value is returned, no entries in
/// the array are valid on exit"; its IEnumVARIANT::Next clears them, and stays
/// where it was. The second of three connections has a target device that there
/// is no memory for. On Windows there always was some (native run D1,
/// 52144094260), so only a program that is given an argument needs it to fail.
static int must_fail;
static void failing_next(void) {
    IDataAdviseHolder *holder = NULL;
    DVTARGETDEVICE *small = calloc(1, 32), *large = calloc(1, 1 << 20);
    small->tdSize = 32;
    large->tdSize = 1 << 20;
    result("holder", CreateDataAdviseHolder(&holder), S_OK);
    for (int i = 0; i < 3; i++) {
        FORMATETC f = {CF_TEXT, i == 1 ? large : i == 0 ? small : NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
        DWORD id = 0;
        result("advise", IDataAdviseHolder_Advise(holder, NULL, &f, 0, &sink.s, &id), S_OK);
    }
    for (int others = 0; others < 2; others++) {
        STATDATA got[2];
        ULONG n = 9;
        memset(got, 0xCC, sizeof got);
        result("enum", IDataAdviseHolder_EnumAdvise(holder, &list), S_OK);
        const LONG before = sink.count;
        sink.then = others ? exhaust_and_skip : exhaust;
        HRESULT hr = IEnumSTATDATA_Next(list, 2, got, &n);
        give_back();
        if (!must_fail && SUCCEEDED(hr)) {
            puts("next: this system found memory");
            for (ULONG k = 0; k < n; k++) {
                DROP(got[k].pAdvSink);
                CoTaskMemFree(got[k].formatetc.ptd);
            }
            check("next-references", sink.count == before);
            DROP(list);
            continue;
        }
        result("next-fails", hr, E_OUTOFMEMORY);
        check("next-count", n == 0);
        check("next-references", sink.count == before);
        check("next-empty", !got[0].pAdvSink && !got[0].formatetc.ptd);
        memset(got, 0, sizeof got);
        hr = IEnumSTATDATA_Next(list, 1, got, &n);
        // The failed call gives back what it took, but not what the other did.
        if (others)
            result("next-skipped", hr, S_FALSE);
        else
            check("next-again", hr == S_OK && got[0].formatetc.ptd && got[0].formatetc.ptd->tdSize == 32);
        DROP(got[0].pAdvSink);
        CoTaskMemFree(got[0].formatetc.ptd);
        DROP(list);
    }
    IDataAdviseHolder_Release(holder);
    check("sink-gone", sink.count == 1);
    free(small);
    free(large);
}

// ------------------------------------------------------------ an object that aggregates an IDispatch

typedef struct Outer Outer;
typedef struct {
    HRESULT(STDMETHODCALLTYPE *QueryInterface)(Outer *, REFIID, void **);
    ULONG(STDMETHODCALLTYPE *AddRef)(Outer *);
    ULONG(STDMETHODCALLTYPE *Release)(Outer *);
    void(STDMETHODCALLTYPE *Set)(Outer *, long);
} OuterVtbl;
struct Outer {
    const OuterVtbl *v;
    LONG count;
    int alive, adds;
    IUnknown *dispatch;
};

static long set_to;
static int set_alive;

static ULONG STDMETHODCALLTYPE outer_addref(Outer *o) {
    o->adds++;
    return InterlockedIncrement(&o->count);
}
static ULONG STDMETHODCALLTYPE outer_release(Outer *o) {
    ULONG n = InterlockedDecrement(&o->count);
    if (!n) {
        o->alive = 0;
        // Its end is not to begin again.
        o->count = 1000;
        DROP(o->dispatch);
    }
    return n;
}
static HRESULT STDMETHODCALLTYPE outer_qi(Outer *o, REFIID iid, void **out) {
    if (IsEqualIID(iid, &IID_IDispatch)) return IUnknown_QueryInterface(o->dispatch, iid, out);
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown)) return E_NOINTERFACE;
    outer_addref(o);
    *out = o;
    return S_OK;
}
static void STDMETHODCALLTYPE outer_set(Outer *o, long v) {
    set_to = v;
    set_alive = o->alive;
}
static const OuterVtbl outer_vtbl = {outer_qi, outer_addref, outer_release, outer_set};
static Outer outer = {&outer_vtbl, 1, 1, 0, NULL};

// An object whose value is 5, and which lets the outer object go when asked.
static HRESULT STDMETHODCALLTYPE five_qi(IDispatch *this, REFIID iid, void **out) {
    *out = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IDispatch) ? this : NULL;
    return *out ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE five_count(IDispatch *this UNUSED) { return 2; }
static HRESULT STDMETHODCALLTYPE five_info_count(IDispatch *this UNUSED, UINT *n) {
    *n = 0;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE five_info(IDispatch *this UNUSED, UINT i UNUSED, LCID l UNUSED, ITypeInfo **t) {
    *t = NULL;
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE five_ids(IDispatch *this UNUSED, REFIID i UNUSED, LPOLESTR *s UNUSED, UINT n UNUSED,
                                          LCID l UNUSED, DISPID *d UNUSED) {
    return DISP_E_UNKNOWNNAME;
}
static int lets_go;
static HRESULT STDMETHODCALLTYPE five_invoke(IDispatch *this UNUSED, DISPID id UNUSED, REFIID iid UNUSED, LCID l UNUSED,
                                             WORD flags UNUSED, DISPPARAMS *p UNUSED, VARIANT *v, EXCEPINFO *e UNUSED,
                                             UINT *wrong UNUSED) {
    if (lets_go) outer_release(&outer);
    V_VT(v) = VT_I4;
    V_I4(v) = 5;
    return S_OK;
}
static IDispatchVtbl five_vtbl = {five_qi, five_count, five_count, five_info_count, five_info, five_ids, five_invoke};
static IDispatch five = {&five_vtbl};

static void aggregated(void) {
    static OLECHAR name[] = L"Set", arg[] = L"v";
    static PARAMDATA param = {arg, VT_I4};
    static METHODDATA method = {name, &param, 7, 3, CC_STDCALL, 1, DISPATCH_METHOD, VT_EMPTY};
    static INTERFACEDATA data = {&method, 1};
    ITypeInfo *info = NULL;
    IDispatch *d = NULL;
    result("info", CreateDispTypeInfo(&data, LOCALE_USER_DEFAULT, &info), S_OK);
    result("std-dispatch", CreateStdDispatch((IUnknown *)&outer, &outer, info, &outer.dispatch), S_OK);
    DROP(info);
    result("dispatch", outer_qi(&outer, &IID_IDispatch, (void **)&d), S_OK);
    // The counts are the outer object's, and no more than the program's own.
    check("outer-counts", IDispatch_AddRef(d) == 3 && IDispatch_Release(d) == 2 && outer_release(&outer) == 1);

    VARIANTARG v;
    V_VT(&v) = VT_DISPATCH;
    V_DISPATCH(&v) = &five;
    DISPPARAMS p = {&v, NULL, 1, 0};
    result("invoke", IDispatch_Invoke(d, 7, &zero_guid, LOCALE_USER_DEFAULT, DISPATCH_METHOD, &p, NULL, NULL, NULL), S_OK);
    check("invoke-set", set_to == 5 && set_alive && outer.count == 1);

    // The argument's code lets the last reference go. Invoke takes none on
    // Windows either (native run D1): the method is still called, and the
    // object that aggregates is no longer there.
    const int adds = outer.adds;
    lets_go = 1;
    set_to = 0;
    result("invoke-last", IDispatch_Invoke(d, 7, &zero_guid, LOCALE_USER_DEFAULT, DISPATCH_METHOD, &p, NULL, NULL, NULL), S_OK);
    check("last-set", set_to == 5);
    check("last-counts", outer.adds == adds && !outer.alive);
}

// ------------------------------------------------------------ an object that aggregates the default handler

static Outer handled = {&outer_vtbl, 1, 1, 0, NULL};
static int site_alive;
static LONG site_count = 1;

static HRESULT STDMETHODCALLTYPE site_qi(IOleClientSite *this, REFIID iid, void **out) {
    *out = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IOleClientSite) ? this : NULL;
    if (*out) IOleClientSite_AddRef(this);
    return *out ? S_OK : E_NOINTERFACE;
}
/// Lets the last reference of the object it is given to go, once.
static ULONG STDMETHODCALLTYPE site_addref(IOleClientSite *this UNUSED) {
    if (lets_go) {
        lets_go = 0;
        outer_release(&handled);
        site_alive = handled.alive;
    }
    return InterlockedIncrement(&site_count);
}
static ULONG STDMETHODCALLTYPE site_release(IOleClientSite *this UNUSED) { return InterlockedDecrement(&site_count); }
static HRESULT STDMETHODCALLTYPE site_none(IOleClientSite *this UNUSED) { return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE site_moniker(IOleClientSite *this UNUSED, DWORD a UNUSED, DWORD w UNUSED, IMoniker **m) {
    *m = NULL;
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE site_container(IOleClientSite *this UNUSED, IOleContainer **c) {
    *c = NULL;
    return E_NOINTERFACE;
}
static HRESULT STDMETHODCALLTYPE site_show(IOleClientSite *this UNUSED, BOOL show UNUSED) { return S_OK; }
static IOleClientSiteVtbl site_vtbl = {site_qi,        site_addref, site_release, site_none, site_moniker,
                                       site_container, site_none,   site_show,    site_none};
static IOleClientSite site = {&site_vtbl};

/// The default handler's methods hold the object it is a part of (native run
/// D1): when the last reference goes meanwhile, that object is still there, and
/// its end lets go of the handler and the site after the method.
static void handler(void) {
    IOleObject *o = NULL;
    result("handler", OleCreateDefaultHandler(&zero_guid, (IUnknown *)&handled, &IID_IUnknown, (void **)&handled.dispatch), S_OK);
    result("ole-object", IUnknown_QueryInterface(handled.dispatch, &IID_IOleObject, (void **)&o), S_OK);
    check("handler-counts", IOleObject_AddRef(o) == 3 && IOleObject_Release(o) == 2 && outer_release(&handled) == 1);
    lets_go = 1;
    result("site", IOleObject_SetClientSite(o, &site), S_OK);
    check("site-alive", site_alive);
    check("site-gone", !handled.alive && site_count == 1);
}

int main(int argc, char **argv UNUSED) {
    must_fail = argc > 1;
    OleInitialize(NULL);
    part("next", failing_next);
    part("aggregated", aggregated);
    lets_go = 0;
    part("handler", handler);
    OleUninitialize();
    return finish();
}
