// level: crt
// output: dll
// link: uuid
// cflags: -Wl,--kill-at
//
// A COM server for the part `asked-meanwhile` of m11_typed_combase.c (D1496). Its
// CreateInstance counts the new object only when the program says so, and its
// DllCanUnloadNow takes its answer and gives it only when the program says so. The events are
// the program's.
#define COBJMACROS
#include <windows.h>
#include <objbase.h>
#include <stdio.h>
#include "m11_typed_unload_server.h"

#pragma clang diagnostic ignored "-Wdll-attribute-on-redeclaration"

static LONG objects;

static HRESULT STDMETHODCALLTYPE qi(void *o, REFIID iid, void **out) {
    const int known = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IClassFactory);
    *out = known ? o : NULL;
    if (known) IUnknown_AddRef((IUnknown *)o);
    return known ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE addref(void *o) { return (ULONG)InterlockedIncrement((LONG *)((void **)o + 1)); }
static ULONG STDMETHODCALLTYPE release(void *o) {
    const LONG n = InterlockedDecrement((LONG *)((void **)o + 1));
    if (!n) HeapFree(GetProcessHeap(), 0, o), InterlockedDecrement(&objects);
    return (ULONG)n;
}
static const void *const object_vtbl[] = {(void *)qi, (void *)addref, (void *)release};
/// The class object is not counted: it is this DLL's data.
static ULONG STDMETHODCALLTYPE one(void *o) { return (void)o, 1; }
static HRESULT STDMETHODCALLTYPE create(void *f, IUnknown *outer, REFIID iid, void **out) {
    void **o = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, 2 * sizeof(void *));
    (void)f, (void)outer;
    o[0] = (void *)object_vtbl;
    server_set(IN_CREATE), server_wait(CAN_COUNT);
    InterlockedIncrement(&objects);
    return qi(o, iid, out);
}
static HRESULT STDMETHODCALLTYPE lock(void *f, BOOL on) { return (void)f, (void)on, S_OK; }
static const void *const factory_vtbl[] = {(void *)qi, (void *)one, (void *)one, (void *)create, (void *)lock};
static const void *const *factory = factory_vtbl;

__declspec(dllexport) HRESULT WINAPI DllGetClassObject(REFCLSID clsid, REFIID iid, void **out) { return (void)clsid, qi((void *)&factory, iid, out); }
__declspec(dllexport) HRESULT WINAPI DllCanUnloadNow(void) {
    const LONG n = objects;
    server_set(CAN_COUNT), server_wait(IS_MADE);
    return n ? S_FALSE : S_OK;
}
