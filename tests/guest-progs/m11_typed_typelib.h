// What the test and the probe of the type libraries share (M11, D1493): objects
// that say what is asked of them, and a library with two records and a
// dispinterface.
#ifndef M11_TYPED_TYPELIB_H
#define M11_TYPED_TYPELIB_H
#include "m11_typed.h"
#include <oleauto.h>

#define COUNT(a) (sizeof(a) / sizeof *(a))

/// What was called.
static char calls[2000];
static UNUSED void said(const char *what) {
    if (strlen(calls) + strlen(what) + 2 < sizeof calls) strcat(strcat(calls, *calls ? " " : ""), what);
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
    char b[20];
    snprintf(b, sizeof b, "%s+", o->name), said(b);
    return InterlockedIncrement(&o->count);
}
static ULONG STDMETHODCALLTYPE obj_release(Obj *o) {
    char b[20];
    snprintf(b, sizeof b, "%s-", o->name), said(b);
    ULONG n = InterlockedDecrement(&o->count);
    once(&o->released);
    return n;
}
static HRESULT STDMETHODCALLTYPE obj_no(void) { return E_NOTIMPL; }
static const void *const obj_vtbl[] = {obj_qi, obj_addref, obj_release, obj_no, obj_no, obj_no, obj_no};
static Obj one UNUSED = {obj_vtbl, "one", 1, NULL}, two UNUSED = {obj_vtbl, "two", 1, NULL};
#define UNK(o) ((IUnknown *)&(o))

static UNUSED VARIANT var(VARTYPE t, const void *p) {
    VARIANT v;
    VariantInit(&v);
    v.vt = t, v.byref = (void *)p;
    return v;
}

// ------------------------------------------------------------ the library

typedef struct {
    int n;
    IUnknown *object;
} Inner;
typedef struct {
    IUnknown *object;
    VARIANT v;
    BSTR text;
    SAFEARRAY *array;
    Inner inner;
} Mixed;
DEFINE_GUID(LIBID_Mine, 0x5a1c0de7, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Inner, 0x5a1c0de8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Mixed, 0x5a1c0de9, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Thing, 0x5a1c0dea, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
/// How many parameters `Thing.DoIt` has.
enum { PARAMS = 40 };
static WCHAR *do_names[1 + PARAMS];

static HRESULT add_field(ICreateTypeInfo *t, UINT i, const WCHAR *name, TYPEDESC of) {
    VARDESC d;
    memset(&d, 0, sizeof d);
    d.memid = MEMBERID_NIL, d.varkind = VAR_PERINSTANCE, d.elemdescVar.tdesc = of;
    HRESULT hr = ICreateTypeInfo_AddVarDesc(t, i, &d);
    return hr == S_OK ? ICreateTypeInfo_SetVarName(t, i, (WCHAR *)name) : hr;
}
static HRESULT add_do_it(ICreateTypeInfo *t) {
    static ELEMDESC params[PARAMS];
    for (int i = 0; i < PARAMS; i++) params[i].tdesc.vt = VT_I4;
    FUNCDESC f;
    memset(&f, 0, sizeof f);
    f.memid = 1, f.funckind = FUNC_DISPATCH, f.invkind = INVOKE_FUNC, f.callconv = CC_STDCALL;
    f.cParams = PARAMS, f.lprgelemdescParam = params, f.elemdescFunc.tdesc.vt = VT_VOID;
    HRESULT hr = ICreateTypeInfo_AddFuncDesc(t, 0, &f);
    if (hr == S_OK) hr = ICreateTypeInfo_SetFuncAndParamNames(t, 0, do_names, 1 + PARAMS);
    return hr == S_OK ? ICreateTypeInfo_SetFuncDocString(t, 0, (WCHAR *)L"What it does") : hr;
}
static TYPEDESC of_vt(VARTYPE t) {
    TYPEDESC d;
    memset(&d, 0, sizeof d);
    d.vt = t;
    return d;
}
/// A new type, with its GUID.
static HRESULT new_type(ICreateTypeLib2 *l, const WCHAR *name, TYPEKIND kind, const GUID *guid, ICreateTypeInfo **t) {
    HRESULT hr = ICreateTypeLib2_CreateTypeInfo(l, (WCHAR *)name, kind, t);
    return hr == S_OK ? ICreateTypeInfo_SetGuid(*t, guid) : hr;
}
/// Make the library, which is not saved yet; `thing` is its dispinterface.
static UNUSED ICreateTypeLib2 *new_library(const WCHAR *file, const WCHAR *name, ICreateTypeInfo **thing) {
    static WCHAR texts[1 + PARAMS][8];
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *inner = NULL, *mixed = NULL, *t = NULL;
    ITypeInfo *seen = NULL;
    HREFTYPE ref = 0;
    for (int i = 0; i <= PARAMS; i++) swprintf(texts[i], 8, i ? L"p%d" : L"DoIt", i), do_names[i] = texts[i];
    HRESULT hr = CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    if (hr == S_OK) hr = ICreateTypeLib2_SetGuid(l, &LIBID_Mine);
    if (hr == S_OK) hr = ICreateTypeLib2_SetName(l, (WCHAR *)name);
    if (hr == S_OK) hr = ICreateTypeLib2_SetDocString(l, (WCHAR *)L"A library");
    if (hr == S_OK) hr = ICreateTypeLib2_SetHelpFileName(l, (WCHAR *)L"help.chm");
    if (hr == S_OK) hr = new_type(l, L"Inner", TKIND_RECORD, &GUID_Inner, &inner);
    if (hr == S_OK) hr = ICreateTypeInfo_SetAlignment(inner, 8);
    if (hr == S_OK) hr = add_field(inner, 0, L"n", of_vt(VT_I4));
    if (hr == S_OK) hr = add_field(inner, 1, L"object", of_vt(VT_UNKNOWN));
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(inner);
    if (hr == S_OK) hr = ICreateTypeInfo_QueryInterface(inner, &IID_ITypeInfo, (void **)&seen);
    if (hr == S_OK) hr = new_type(l, L"Mixed", TKIND_RECORD, &GUID_Mixed, &mixed);
    if (hr == S_OK) hr = ICreateTypeInfo_SetAlignment(mixed, 8);
    if (hr == S_OK) hr = add_field(mixed, 0, L"object", of_vt(VT_UNKNOWN));
    if (hr == S_OK) hr = add_field(mixed, 1, L"v", of_vt(VT_VARIANT));
    if (hr == S_OK) hr = add_field(mixed, 2, L"text", of_vt(VT_BSTR));
    TYPEDESC long_type = of_vt(VT_I4), array = of_vt(VT_SAFEARRAY), user = of_vt(VT_USERDEFINED);
    array.lptdesc = &long_type;
    if (hr == S_OK) hr = add_field(mixed, 3, L"array", array);
    if (hr == S_OK) hr = ICreateTypeInfo_AddRefTypeInfo(mixed, seen, &ref);
    user.hreftype = ref;
    if (hr == S_OK) hr = add_field(mixed, 4, L"inner", user);
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(mixed);
    if (hr == S_OK) hr = new_type(l, L"Thing", TKIND_DISPATCH, &GUID_Thing, &t);
    if (hr == S_OK) hr = add_do_it(t);
    if (hr != S_OK) printf("the library: %08lx\n", (unsigned long)hr), ExitProcess(3);
    DROP(seen);
    DROP(inner);
    DROP(mixed);
    if (thing) *thing = t;
    else DROP(t);
    return l;
}
/// Make it, save it, and say where.
static UNUSED const WCHAR *save_library(const WCHAR *name) {
    const WCHAR *file = temp_name(name);
    ICreateTypeLib2 *l = new_library(file, L"Mine", NULL);
    HRESULT hr = ICreateTypeLib2_SaveAllChanges(l);
    if (hr != S_OK) printf("the library's file: %08lx\n", (unsigned long)hr), ExitProcess(3);
    DROP(l);
    return file;
}
static UNUSED ITypeLib *load(const WCHAR *file) {
    ITypeLib *l = NULL;
    HRESULT hr = LoadTypeLibEx(file, REGKIND_NONE, &l);
    if (hr != S_OK) printf("the library again: %08lx\n", (unsigned long)hr);
    return l;
}
static UNUSED ITypeInfo *type_of(ITypeLib *l, const GUID *guid) {
    ITypeInfo *t = NULL;
    ITypeLib_GetTypeInfoOfGuid(l, guid, &t);
    return t;
}

static IRecordInfo *mixed_info;
static Mixed *mixed;
/// The description of `Mixed`, and one of it.
static UNUSED void open_record(void) {
    ITypeLib *l = load(save_library(L"minwine typed record.tlb"));
    ITypeInfo *t = type_of(l, &GUID_Mixed);
    ULONG n = 0;
    HRESULT hr = GetRecordInfoFromTypeInfo(t, &mixed_info);
    if (hr == S_OK) hr = IRecordInfo_GetSize(mixed_info, &n);
    if (hr != S_OK || n != sizeof(Mixed)) printf("the record: %08lx, %lu bytes\n", (unsigned long)hr, (unsigned long)n), ExitProcess(3);
    mixed = IRecordInfo_RecordCreate(mixed_info);
    DROP(t);
    DROP(l);
}

/// How many blocks the process' heap has given out.
static UNUSED int heap_blocks(void) {
    PROCESS_HEAP_ENTRY e = {.lpData = NULL};
    int n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    HeapUnlock(GetProcessHeap());
    return n;
}
#endif
