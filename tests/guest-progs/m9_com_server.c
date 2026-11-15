// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 21: an original in-process COM server for the COM probe and
// fixture (m9_com_probe.c, m9_com.c). It serves every CLSID of the form
// {6d77xxxx-0000-4d77-8000-0000000000kk}; the last byte kk picks the
// class's behaviour (the threading model is the registration's, not the
// server's):
//   01..05  plain objects (IUnknown, IM9Probe);
//   06      DllGetClassObject refuses (CLASS_E_CLASSNOTAVAILABLE);
//   08      IClassFactory::CreateInstance raises 0xE0000008;
//   09      aggregatable (any other class refuses an outer unknown);
//   0a      also answers IAgileObject;
//   0b      aggregates the free-threaded marshaler (from ole32, at run time).
// QueryInterface for IID_M9Raise raises 0xE0000099. Every call is recorded
// in the exported `m9_state`, which the probe reads through GetProcAddress:
// counts, the calling thread, the arguments. It imports kernel32 only.

#define COBJMACROS
#define CINTERFACE
#include "k32.h"
#include <objbase.h>

// objbase.h declares the two entry points without dllexport.
#pragma clang diagnostic ignored "-Wdll-attribute-on-redeclaration"

struct m9_state {
    LONG attach, detach;
    LONG gco_calls, gco_tid, gco_kind;
    GUID gco_iid;
    LONG ci_calls, ci_tid, ci_outer;
    GUID ci_iid;
    LONG can_unload_calls, can_unload_tid, can_unload_result;
    LONG live, locks, factory_refs;
    LONG created_tid, qi_tid, addref_tid, release_tid, call_tid;
    LONG qi_calls, addref_calls, release_calls;
    GUID qi_iid;
    void *last_obj;
    LONG lock_calls;
};
__declspec(dllexport) struct m9_state m9_state;

static const GUID IID_IUnknown_ = {0x00000000, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IClassFactory_ = {0x00000001, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IMarshal_ = {0x00000003, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IAgileObject_ = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};
// The probe's interface and the raising IID.
static const GUID IID_M9Probe = {0x6d770001, 0x0001, 0x4d77, {0x80, 0, 0, 0, 0, 0, 0, 0x01}};
static const GUID IID_M9Raise = {0x6d770001, 0x0001, 0x4d77, {0x80, 0, 0, 0, 0, 0, 0, 0x99}};

static int eq(const GUID *a, const GUID *b) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (int i = 0; i < 16; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

/// The class byte of one of ours, or -1.
static int kind_of(const GUID *c) {
    const unsigned char *b = (const unsigned char *)c;
    if ((c->Data1 >> 16) != 0x6d77 || c->Data2 != 0 || c->Data3 != 0x4d77 || b[8] != 0x80)
        return -1;
    for (int i = 9; i < 15; i++)
        if (b[i])
            return -1;
    return b[15];
}

static LONG tid(void) {
    return (LONG)GetCurrentThreadId();
}

// ------------------------------------------------------------ the object

typedef struct obj obj;
typedef struct {
    HRESULT(STDMETHODCALLTYPE *QueryInterface)(obj *, REFIID, void **);
    ULONG(STDMETHODCALLTYPE *AddRef)(obj *);
    ULONG(STDMETHODCALLTYPE *Release)(obj *);
    // IM9Probe
    HRESULT(STDMETHODCALLTYPE *Tid)(obj *, DWORD *);
    HRESULT(STDMETHODCALLTYPE *Raise)(obj *);
    HRESULT(STDMETHODCALLTYPE *Add)(obj *, int, int, int *);
} probe_vtbl;

typedef struct {
    HRESULT(STDMETHODCALLTYPE *QueryInterface)(void *, REFIID, void **);
    ULONG(STDMETHODCALLTYPE *AddRef)(void *);
    ULONG(STDMETHODCALLTYPE *Release)(void *);
} unk_vtbl;

struct obj {
    const probe_vtbl *vtbl;   // IM9Probe (and IUnknown when not aggregated)
    const unk_vtbl *inner;    // the non-delegating IUnknown
    const unk_vtbl *agile;    // IAgileObject
    LONG refs;
    IUnknown *outer;          // the controlling unknown when aggregated
    IUnknown *ftm;            // class 0b: the free-threaded marshaler
    int kind;
};

static obj *of_inner(void *p) {
    return (obj *)((char *)p - sizeof(void *));
}
static obj *of_agile(void *p) {
    return (obj *)((char *)p - 2 * sizeof(void *));
}

static HRESULT inner_qi(obj *o, REFIID riid, void **out) {
    m9_state.qi_calls++;
    m9_state.qi_tid = tid();
    m9_state.qi_iid = *riid;
    if (!out)
        return E_POINTER;
    *out = 0;
    if (eq(riid, &IID_M9Raise))
        RaiseException(0xE0000099, 0, 0, 0);
    if (eq(riid, &IID_IUnknown_))
        *out = o->outer ? (void *)&o->inner : (void *)o;
    else if (eq(riid, &IID_M9Probe))
        *out = o;
    else if (o->kind == 0x0a && eq(riid, &IID_IAgileObject_))
        *out = &o->agile;
    else if (o->kind == 0x0b && o->ftm && eq(riid, &IID_IMarshal_))
        return IUnknown_QueryInterface(o->ftm, riid, out);
    else
        return E_NOINTERFACE;
    IUnknown_AddRef((IUnknown *)*out);
    return S_OK;
}

static ULONG inner_addref(obj *o) {
    m9_state.addref_calls++;
    m9_state.addref_tid = tid();
    return (ULONG)InterlockedIncrement(&o->refs);
}

static ULONG inner_release(obj *o) {
    m9_state.release_calls++;
    m9_state.release_tid = tid();
    LONG r = InterlockedDecrement(&o->refs);
    if (r == 0) {
        if (o->ftm)
            IUnknown_Release(o->ftm);
        HeapFree(GetProcessHeap(), 0, o);
        InterlockedDecrement(&m9_state.live);
    }
    return (ULONG)r;
}

// The delegating IUnknown of IM9Probe.
static HRESULT STDMETHODCALLTYPE o_qi(obj *o, REFIID riid, void **out) {
    return o->outer ? IUnknown_QueryInterface(o->outer, riid, out) : inner_qi(o, riid, out);
}
static ULONG STDMETHODCALLTYPE o_addref(obj *o) {
    return o->outer ? IUnknown_AddRef(o->outer) : inner_addref(o);
}
static ULONG STDMETHODCALLTYPE o_release(obj *o) {
    return o->outer ? IUnknown_Release(o->outer) : inner_release(o);
}
static HRESULT STDMETHODCALLTYPE o_tid(obj *o, DWORD *t) {
    (void)o;
    m9_state.call_tid = tid();
    if (!t)
        return E_POINTER;
    *t = GetCurrentThreadId();
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE o_raise(obj *o) {
    (void)o;
    m9_state.call_tid = tid();
    RaiseException(0xE0000042, 0, 0, 0);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE o_add(obj *o, int a, int b, int *r) {
    (void)o;
    m9_state.call_tid = tid();
    if (!r)
        return E_POINTER;
    *r = a + b;
    return S_OK;
}
static const probe_vtbl probe_vt = {o_qi, o_addref, o_release, o_tid, o_raise, o_add};

static HRESULT STDMETHODCALLTYPE n_qi(void *p, REFIID riid, void **out) {
    return inner_qi(of_inner(p), riid, out);
}
static ULONG STDMETHODCALLTYPE n_addref(void *p) {
    return inner_addref(of_inner(p));
}
static ULONG STDMETHODCALLTYPE n_release(void *p) {
    return inner_release(of_inner(p));
}
static const unk_vtbl inner_vt = {n_qi, n_addref, n_release};

static HRESULT STDMETHODCALLTYPE a_qi(void *p, REFIID riid, void **out) {
    return o_qi(of_agile(p), riid, out);
}
static ULONG STDMETHODCALLTYPE a_addref(void *p) {
    return o_addref(of_agile(p));
}
static ULONG STDMETHODCALLTYPE a_release(void *p) {
    return o_release(of_agile(p));
}
static const unk_vtbl agile_vt = {a_qi, a_addref, a_release};

typedef HRESULT(WINAPI *ftm_fn)(IUnknown *, IUnknown **);

static HRESULT create(int kind, IUnknown *outer, REFIID riid, void **out) {
    obj *o = (obj *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof(obj));
    if (!o)
        return E_OUTOFMEMORY;
    o->vtbl = &probe_vt;
    o->inner = &inner_vt;
    o->agile = &agile_vt;
    o->refs = 1;
    o->outer = outer;
    o->kind = kind;
    InterlockedIncrement(&m9_state.live);
    m9_state.created_tid = tid();
    m9_state.last_obj = o;
    if (kind == 0x0b) {
        HMODULE ole = LoadLibraryW(L"ole32.dll");
        ftm_fn f = ole ? (ftm_fn)(void *)GetProcAddress(ole, "CoCreateFreeThreadedMarshaler") : 0;
        if (f)
            f((IUnknown *)o, &o->ftm);
    }
    // The creator's reference is the inner one; QueryInterface adds the
    // caller's, then the creator's goes.
    HRESULT hr = inner_qi(o, riid, out);
    inner_release(o);
    return hr;
}

// ------------------------------------------------------------ the factory

typedef struct {
    const IClassFactoryVtbl *vtbl;
    int kind;
} factory;

static HRESULT STDMETHODCALLTYPE f_qi(IClassFactory *f, REFIID riid, void **out) {
    if (!out)
        return E_POINTER;
    if (eq(riid, &IID_IUnknown_) || eq(riid, &IID_IClassFactory_)) {
        *out = f;
        IClassFactory_AddRef(f);
        return S_OK;
    }
    *out = 0;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE f_addref(IClassFactory *f) {
    (void)f;
    return (ULONG)InterlockedIncrement(&m9_state.factory_refs);
}
static ULONG STDMETHODCALLTYPE f_release(IClassFactory *f) {
    (void)f;
    return (ULONG)InterlockedDecrement(&m9_state.factory_refs);
}
static HRESULT STDMETHODCALLTYPE f_create(IClassFactory *f, IUnknown *outer, REFIID riid, void **out) {
    int kind = ((factory *)f)->kind;
    m9_state.ci_calls++;
    m9_state.ci_tid = tid();
    m9_state.ci_outer = outer != 0;
    m9_state.ci_iid = *riid;
    if (!out)
        return E_POINTER;
    *out = 0;
    if (kind == 0x08)
        RaiseException(0xE0000008, 0, 0, 0);
    if (outer && (kind != 0x09 || !eq(riid, &IID_IUnknown_)))
        return CLASS_E_NOAGGREGATION;
    return create(kind, outer, riid, out);
}
static HRESULT STDMETHODCALLTYPE f_lock(IClassFactory *f, BOOL lock) {
    (void)f;
    m9_state.lock_calls++;
    if (lock)
        InterlockedIncrement(&m9_state.locks);
    else
        InterlockedDecrement(&m9_state.locks);
    return S_OK;
}
static const IClassFactoryVtbl factory_vt = {f_qi, f_addref, f_release, f_create, f_lock};
static factory factories[0x20];

// ------------------------------------------------------------ exports

__declspec(dllexport) HRESULT WINAPI DllGetClassObject(REFCLSID clsid, REFIID riid, void **out) {
    int kind = kind_of(clsid);
    m9_state.gco_calls++;
    m9_state.gco_tid = tid();
    m9_state.gco_kind = kind;
    m9_state.gco_iid = *riid;
    if (!out)
        return E_POINTER;
    *out = 0;
    if (kind < 0 || kind >= 0x20 || kind == 0x06)
        return CLASS_E_CLASSNOTAVAILABLE;
    factories[kind].vtbl = &factory_vt;
    factories[kind].kind = kind;
    return f_qi((IClassFactory *)&factories[kind], riid, out);
}

__declspec(dllexport) HRESULT WINAPI DllCanUnloadNow(void) {
    m9_state.can_unload_calls++;
    m9_state.can_unload_tid = tid();
    HRESULT hr = m9_state.live == 0 && m9_state.locks == 0 ? S_OK : S_FALSE;
    m9_state.can_unload_result = hr;
    return hr;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH)
        m9_state.attach++;
    else if (reason == DLL_PROCESS_DETACH)
        m9_state.detach++;
    return TRUE;
}
