// level: kernel32-only
// link: ntdll advapi32 user32 ole32 oleaut32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 21: an observation-only probe of COM on native Windows. No
// verdict and no golden: every line is "observe <name> <value...>" and the
// program exits 0. An HRESULT is printed in hex; a relation ("same", "self")
// replaces any address or thread id.
//
// It needs m9_com_server.dll (m9_com_server.c) next to the exe, and
// registers its classes per user (HKCU\Software\Classes, removed at the
// end). Families, each in its own thread, at most 60 s (regprobe.h):
// - exports: which DLL each ole32/combase/oleaut32 function resolves to,
//   oleaut32's ordinals, the COM API sets;
// - init: CoInitializeEx/CoUninitialize counts, RPC_E_CHANGED_MODE,
//   CoGetApartmentType, the implicit MTA, MTA usage cookies, process and
//   context tokens, server-process counts;
// - memory: CoTaskMem*, IMalloc;
// - guid: CoCreateGuid, StringFromGUID2/CLSID/IID, CLSIDFromString,
//   IIDFromString and ProgID lookups on well-formed and malformed input;
// - activate: CoCreateInstance(Ex)/CoGetClassObject for each threading
//   model from an STA and from the MTA, class contexts, registration
//   errors, CoRegisterClassObject, factory calls and DLL unloading;
// - actctx: a manifest's comClass and progid against the registry;
// - aggregate: outer unknowns;
// - marshal: CoMarshalInterface/CoUnmarshalInterface, thread streams,
//   proxies of IUnknown, IClassFactory and IStream, disconnection, the
//   wrong apartment, blankets, CoGetCallerTID, exceptions in calls;
// - wait: CoWaitForMultipleHandles/Objects flags and results;
// - bstr, variant, safearray, errorinfo: oleaut32;
// - stream: CreateStreamOnHGlobal, GetHGlobalFromStream;
// - ole: OleInitialize, OleRun, ReleaseStgMedium, Register/RevokeDragDrop.

#define COBJMACROS
#define CINTERFACE
#include "regprobe.h"
#include <objbase.h>
#include <oleauto.h>
#include <ole2.h>

#pragma clang diagnostic ignored "-Wunused-function"

// Resolved at run time, so the probe also runs where they are missing
// (the local Wine smoke run); a missing one answers 0xdead0001.
static FARPROC dyn(const char *n) {
    HMODULE m = GetModuleHandleW(L"ole32.dll");
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (!p) {
        HMODULE c = LoadLibraryW(L"combase.dll");
        p = c ? GetProcAddress(c, n) : 0;
    }
    return p;
}
#define MISSING ((HRESULT)0xDEAD0001)
#define DYN(name, type, ...) (dyn(#name) ? ((type)(void *)dyn(#name))(__VA_ARGS__) : MISSING)
/// Wine's export of it is a stub that raises.
static HRESULT cancel_object(IUnknown *u) {
    __try {
        return DYN(CoSetCancelObject, HRESULT(WINAPI *)(IUnknown *), u);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return (HRESULT)0xDEAD0002;
    }
}
#define CoSetCancelObject(u) cancel_object(u)
#define CoGetCallerTID(t) DYN(CoGetCallerTID, HRESULT(WINAPI *)(DWORD *), t)
#define CoIncrementMTAUsage(c) DYN(CoIncrementMTAUsage, HRESULT(WINAPI *)(CO_MTA_USAGE_COOKIE *), c)
#define CoDecrementMTAUsage(c) DYN(CoDecrementMTAUsage, HRESULT(WINAPI *)(CO_MTA_USAGE_COOKIE), c)
#define CoWaitForMultipleObjects(f, t, n, h, i) \
    DYN(CoWaitForMultipleObjects, HRESULT(WINAPI *)(DWORD, DWORD, ULONG, const HANDLE *, LPDWORD), f, t, n, h, i)
#define CLSIDFromProgIDEx(s, g) DYN(CLSIDFromProgIDEx, HRESULT(WINAPI *)(LPCOLESTR, LPCLSID), s, g)

// ------------------------------------------------------------ GUIDs

#define M9CLSID(k) {0x6d770000, 0, 0x4d77, {0x80, 0, 0, 0, 0, 0, 0, k}}
static const GUID IID_IUnknown_ = {0x00000000, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IClassFactory_ = {0x00000001, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IMarshal_ = {0x00000003, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IStream_ = {0x0000000c, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IDropTarget_ = {0x00000122, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IClientSecurity_ = {0x0000013D, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IErrorInfo_ = {0x1CF2B120, 0x547D, 0x101B, {0x8E, 0x65, 0x08, 0x00, 0x2B, 0x2B, 0xD1, 0x19}};
static const GUID IID_IRunnableObject_ = {0x00000126, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_M9Probe = {0x6d770001, 0x0001, 0x4d77, {0x80, 0, 0, 0, 0, 0, 0, 0x01}};
static const GUID IID_M9Raise = {0x6d770001, 0x0001, 0x4d77, {0x80, 0, 0, 0, 0, 0, 0, 0x99}};

static GUID clsid(int k) {
    GUID g = M9CLSID(0);
    g.Data4[7] = (unsigned char)k;
    return g;
}

static int geq(const GUID *a, const GUID *b) {
    const unsigned char *x = (const unsigned char *)a, *y = (const unsigned char *)b;
    for (int i = 0; i < 16; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` written here, not by COM.
static void guid_text(WCHAR *d, const GUID *g) {
    static const char x[] = "0123456789ABCDEF";
    const unsigned char *b = (const unsigned char *)g;
    int order[16] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    int n = 0;
    d[n++] = '{';
    for (int i = 0; i < 16; i++) {
        if (i == 4 || i == 6 || i == 8 || i == 10)
            d[n++] = '-';
        d[n++] = x[b[order[i]] >> 4];
        d[n++] = x[b[order[i]] & 15];
    }
    d[n++] = '}';
    d[n] = 0;
}

// ------------------------------------------------------------ output

static void obs_hr(const char *a, const char *b, HRESULT hr) {
    head(a, b);
    hex((unsigned)hr);
    out("\n");
}

/// "<hr> <word>" where word is a relation.
static void obs_hr_s(const char *a, const char *b, HRESULT hr, const char *w) {
    head(a, b);
    hex((unsigned)hr);
    out(" ");
    out(w);
    out("\n");
}

static void obs_hr_n(const char *a, const char *b, HRESULT hr, long long v) {
    head(a, b);
    hex((unsigned)hr);
    out(" ");
    dec(v);
    out("\n");
}

static void obs_s(const char *a, const char *b, const char *w) {
    head(a, b);
    out(w);
    out("\n");
}

static const char *yn(int v) {
    return v ? "yes" : "no";
}

static void obs_w(const char *a, const char *b, const WCHAR *s) {
    head(a, b);
    if (!s)
        out("(null)");
    else
        put_name(s, wlen(s));
    out("\n");
}

// ------------------------------------------------------------ threads

typedef struct {
    void (*fn)(void *);
    void *arg;
    int init;       // 0 none, else CoInitializeEx with `model`
    DWORD model;
    DWORD tid;
} job;

static DWORD WINAPI job_main(void *p) {
    job *j = (job *)p;
    j->tid = GetCurrentThreadId();
    if (j->init)
        CoInitializeEx(0, j->model);
    j->fn(j->arg);
    if (j->init)
        CoUninitialize();
    return 0;
}

static HANDLE start(job *j) {
    return CreateThread(0, 0, job_main, j, 0, &j->tid);
}

/// Run `fn(arg)` on a new thread (0: no COM, else COINIT_* + 1) and wait at
/// most 20 s; its thread id.
static DWORD run_on(int init, void (*fn)(void *), void *arg) {
    // On the heap: a thread that outlives the wait still owns it (run r4).
    job *j = (job *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof(job));
    j->fn = fn;
    j->arg = arg;
    j->init = init != 0;
    j->model = init ? (DWORD)(init - 1) : 0;
    HANDLE h = start(j);
    if (!h)
        return 0;
    if (WaitForSingleObject(h, 40000) != WAIT_OBJECT_0)
        obs_s("run-on", "timeout", "yes");
    CloseHandle(h);
    return j->tid;
}
#define STA (1 + COINIT_APARTMENTTHREADED)
#define MTA (1 + COINIT_MULTITHREADED)

// ------------------------------------------------------------ a local object

// IUnknown + IM9Probe + IDropTarget + IRunnableObject (when `runnable`),
// recording what is asked of it.
typedef struct lobj lobj;
typedef struct {
    HRESULT(STDMETHODCALLTYPE *QueryInterface)(void *, REFIID, void **);
    ULONG(STDMETHODCALLTYPE *AddRef)(void *);
    ULONG(STDMETHODCALLTYPE *Release)(void *);
    void *m[7];
} anyvt;

struct lobj {
    const anyvt *probe;
    const anyvt *drop;
    const anyvt *run;
    LONG refs;
    int runnable;
    LONG qi_calls, qi_tid, addref_tid, release_tid, call_tid, run_calls;
    GUID qi_iid;
    HRESULT caller_hr;
    DWORD caller_tid;
    int caller_local;
    LONG in_drop_qi;
};

static lobj *lof(void *p, int slot) {
    return (lobj *)((char *)p - slot * sizeof(void *));
}

static HRESULT l_qi(lobj *o, REFIID riid, void **out) {
    o->qi_calls++;
    o->qi_tid = (LONG)GetCurrentThreadId();
    o->qi_iid = *riid;
    o->caller_tid = 0;
    o->caller_hr = CoGetCallerTID(&o->caller_tid);
    if (!out)
        return E_POINTER;
    *out = 0;
    if (geq(riid, &IID_M9Raise))
        RaiseException(0xE0000099, 0, 0, 0);
    if (geq(riid, &IID_IUnknown_) || geq(riid, &IID_M9Probe))
        *out = &o->probe;
    else if (geq(riid, &IID_IDropTarget_)) {
        o->in_drop_qi++;
        *out = &o->drop;
    } else if (o->runnable && geq(riid, &IID_IRunnableObject_))
        *out = &o->run;
    else
        return E_NOINTERFACE;
    InterlockedIncrement(&o->refs);
    return S_OK;
}
static ULONG l_addref(lobj *o) {
    o->addref_tid = (LONG)GetCurrentThreadId();
    return (ULONG)InterlockedIncrement(&o->refs);
}
static ULONG l_release(lobj *o) {
    o->release_tid = (LONG)GetCurrentThreadId();
    return (ULONG)InterlockedDecrement(&o->refs);
}

#define THUNKS(n, slot)                                                                                    \
    static HRESULT STDMETHODCALLTYPE n##_qi(void *p, REFIID r, void **o) { return l_qi(lof(p, slot), r, o); } \
    static ULONG STDMETHODCALLTYPE n##_ar(void *p) { return l_addref(lof(p, slot)); }                       \
    static ULONG STDMETHODCALLTYPE n##_rl(void *p) { return l_release(lof(p, slot)); }
THUNKS(pv, 0)
THUNKS(dv, 1)
THUNKS(rv, 2)

static HRESULT STDMETHODCALLTYPE pv_tid(void *p, DWORD *t) {
    lof(p, 0)->call_tid = (LONG)GetCurrentThreadId();
    if (t)
        *t = GetCurrentThreadId();
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE pv_raise(void *p) {
    lof(p, 0)->call_tid = (LONG)GetCurrentThreadId();
    RaiseException(0xE0000042, 0, 0, 0);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE notimpl(void *p) {
    (void)p;
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE rv_run(void *p, void *bc) {
    (void)bc;
    lof(p, 2)->run_calls++;
    return S_OK;
}
static const anyvt probe_vt = {pv_qi, pv_ar, pv_rl, {(void *)pv_tid, (void *)pv_raise, (void *)notimpl}};
static const anyvt drop_vt = {dv_qi, dv_ar, dv_rl, {(void *)notimpl, (void *)notimpl, (void *)notimpl, (void *)notimpl}};
static const anyvt run_vt = {rv_qi,
                             rv_ar,
                             rv_rl,
                             {(void *)notimpl, (void *)rv_run, (void *)notimpl, (void *)notimpl, (void *)notimpl}};

static void lobj_init(lobj *o) {
    zero(o, sizeof *o);
    o->probe = &probe_vt;
    o->drop = &drop_vt;
    o->run = &run_vt;
    o->refs = 1;
}

static IUnknown *unk(lobj *o) {
    return (IUnknown *)&o->probe;
}

// ------------------------------------------------------------ the server

static WCHAR exe_dir[MAX_PATH];
/// "<exe> fixture": run for m9_com.exe, without what needs Task 23.
static int fixture_mode;
/// "<exe> fixture nowindow": no window either (m9_com --no-window runs
/// where there is no display).
static int nowindow_mode;
static WCHAR server_path[MAX_PATH];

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

static struct m9_state *st(void) {
    HMODULE m = GetModuleHandleW(L"m9_com_server.dll");
    return m ? (struct m9_state *)(void *)GetProcAddress(m, "m9_state") : 0;
}

static int server_loaded(void) {
    return GetModuleHandleW(L"m9_com_server.dll") != 0;
}

/// "self", "other" or "none" for a recorded thread id.
static const char *who(LONG t, DWORD self) {
    return t == 0 ? "none" : (DWORD)t == self ? "self" : "other";
}

static const WCHAR *const MODELS[] = {0, L"Apartment", L"Free", L"Both", L"Neutral", 0};

static void class_key(WCHAR *d, int k) {
    d = wput(d, L"Software\\Classes\\CLSID\\");
    GUID g = clsid(k);
    guid_text(d, &g);
}

/// Register class `k` per user: InprocServer32 = `dll`, ThreadingModel
/// `model` (none if NULL), and a ProgID if `progid`.
static void reg_class(int k, const WCHAR *dll, const WCHAR *model, const WCHAR *progid) {
    WCHAR path[200];
    class_key(path, k);
    HKEY c = mk(HKEY_CURRENT_USER, path);
    HKEY s = mk(c, L"InprocServer32");
    if (dll)
        set_sz(s, 0, dll);
    if (model)
        set_sz(s, L"ThreadingModel", model);
    if (progid) {
        HKEY p = mk(c, L"ProgID");
        set_sz(p, 0, progid);
        close_key(p);
        WCHAR pk[120];
        wput(wput(pk, L"Software\\Classes\\"), progid);
        HKEY q = mk(HKEY_CURRENT_USER, pk);
        HKEY qc = mk(q, L"CLSID");
        WCHAR t[40];
        GUID g = clsid(k);
        guid_text(t, &g);
        set_sz(qc, 0, t);
        close_key(qc);
        close_key(q);
    }
    close_key(s);
    close_key(c);
}

static void unreg_all(void) {
    WCHAR path[200];
    for (int k = 0; k < 0x20; k++) {
        class_key(path, k);
        RegDeleteTreeW(HKEY_CURRENT_USER, path);
    }
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\Classes\\Minwine.ComProbe.1");
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\Classes\\Minwine.ComProbe");
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\Classes\\Minwine.Free.1");
}

static void setup_registry(void) {
    unreg_all();
    for (int k = 1; k <= 5; k++)
        reg_class(k, server_path, MODELS[k], k == 1 ? L"Minwine.ComProbe.1" : 0);
    reg_class(6, server_path, L"Both", 0);
    reg_class(8, server_path, L"Both", 0);
    reg_class(9, server_path, L"Both", 0);
    reg_class(0x0a, server_path, L"Apartment", 0);
    reg_class(0x0b, server_path, L"Both", 0);
    // A missing DLL, a DLL without DllGetClassObject, no default value.
    WCHAR missing[MAX_PATH];
    wput(wput(missing, exe_dir), L"no_such_server.dll");
    reg_class(0x10, missing, L"Both", 0);
    reg_class(0x11, L"kernel32.dll", L"Both", 0);
    reg_class(0x12, 0, L"Both", 0);
    // Apartment in the registry, Free in the manifest (actctx family).
    reg_class(0x13, server_path, L"Apartment", 0);
    // The version-independent ProgID.
    HKEY q = mk(HKEY_CURRENT_USER, L"Software\\Classes\\Minwine.ComProbe");
    HKEY cv = mk(q, L"CurVer");
    set_sz(cv, 0, L"Minwine.ComProbe.1");
    close_key(cv);
    close_key(q);
}

// ------------------------------------------------------------ exports

static void mod_name(char *d, FARPROC p) {
    HMODULE m = 0;
    if (!p) {
        d[0] = '-';
        d[1] = 0;
        return;
    }
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       (LPCWSTR)(void *)p, &m);
    WCHAR w[MAX_PATH];
    DWORD n = GetModuleFileNameW(m, w, MAX_PATH);
    DWORD s = 0;
    for (DWORD i = 0; i < n; i++)
        if (w[i] == '\\')
            s = i + 1;
    int j = 0;
    for (DWORD i = s; i < n && j < 40; i++)
        d[j++] = (char)(w[i] >= 'A' && w[i] <= 'Z' ? w[i] + 32 : w[i]);
    d[j] = 0;
}

static const char *const COM_NAMES[] = {
    "CoInitialize", "CoInitializeEx", "CoUninitialize", "CoGetClassObject", "CoCreateInstance",
    "CoCreateInstanceEx", "CoRegisterClassObject", "CoRevokeClassObject", "CoGetMalloc", "CoTaskMemAlloc",
    "CoTaskMemFree", "CoTaskMemRealloc", "CoMarshalInterface", "CoUnmarshalInterface",
    "CoMarshalInterThreadInterfaceInStream", "CoGetInterfaceAndReleaseStream", "CoReleaseMarshalData",
    "CoDisconnectObject", "CoCreateGuid", "CoIncrementMTAUsage", "CoDecrementMTAUsage",
    "CoWaitForMultipleHandles", "CoWaitForMultipleObjects", "CoGetApartmentType", "CoSetProxyBlanket",
    "CoQueryProxyBlanket", "CoFreeUnusedLibraries", "CoFreeUnusedLibrariesEx", "CLSIDFromString",
    "CLSIDFromProgID", "CLSIDFromProgIDEx", "ProgIDFromCLSID", "IIDFromString", "StringFromGUID2",
    "StringFromCLSID", "StringFromIID", "OleInitialize", "OleUninitialize", "CoAddRefServerProcess",
    "CoReleaseServerProcess", "CoGetCallerTID", "CoGetCurrentProcess", "CoGetContextToken", "CoSetCancelObject",
    "CreateStreamOnHGlobal", "GetHGlobalFromStream", "CreateErrorInfo", "GetErrorInfo", "SetErrorInfo",
    "OleRun", "ReleaseStgMedium", "RegisterDragDrop", "RevokeDragDrop", "DoDragDrop",
    "CoCreateFreeThreadedMarshaler", "CoGetMarshalSizeMax", "CoGetStandardMarshal", "CoLockObjectExternal",
    "CoGetObjectContext", "CoInitializeSecurity", "CoGetCurrentLogicalThreadId", "CoFileTimeNow",
    "IsEqualGUID", "CoTreatAsClass", "CoGetTreatAsClass", "CoLoadLibrary", "CoFreeLibrary", "CoRegisterMessageFilter",
    0};

static const char *const OA_NAMES[] = {
    "SysAllocString", "SysAllocStringLen", "SysAllocStringByteLen", "SysFreeString", "SysReAllocString",
    "SysReAllocStringLen", "SysStringLen", "SysStringByteLen", "SysAddRefString", "SysReleaseString",
    "VariantInit", "VariantClear", "VariantCopy", "VariantCopyInd", "VariantChangeType", "VariantChangeTypeEx",
    "SafeArrayCreate", "SafeArrayCreateEx", "SafeArrayCreateVector", "SafeArrayCreateVectorEx",
    "SafeArrayDestroy", "SafeArrayGetDim", "SafeArrayGetElemsize", "SafeArrayGetUBound", "SafeArrayGetLBound",
    "SafeArrayLock", "SafeArrayUnlock", "SafeArrayAccessData", "SafeArrayUnaccessData", "SafeArrayGetElement",
    "SafeArrayPutElement", "SafeArrayCopy", "SafeArrayCopyData", "SafeArrayAllocDescriptor",
    "SafeArrayAllocDescriptorEx", "SafeArrayAllocData", "SafeArrayDestroyDescriptor", "SafeArrayDestroyData",
    "SafeArrayGetVartype", "SafeArrayRedim", "SafeArrayPtrOfIndex", "GetErrorInfo", "SetErrorInfo",
    "CreateErrorInfo", "VarBstrCmp", "VarBstrCat", "SystemTimeToVariantTime", "VariantTimeToSystemTime",
    "VarI4FromStr", "VarR8FromStr", "VarBstrFromR8", "VarBstrFromI4", "DispGetParam", "LoadTypeLib",
    "LoadRegTypeLib", "OaBuildVersion", "VariantClear", 0};

static void family_exports(void) {
    HMODULE ole = LoadLibraryW(L"ole32.dll");
    HMODULE cb = LoadLibraryW(L"combase.dll");
    HMODULE oa = LoadLibraryW(L"oleaut32.dll");
    obs("exports-loaded", "", (ole != 0) + 2 * (cb != 0) + 4 * (oa != 0));
    char a[48], b[48], c[48];
    for (int i = 0; COM_NAMES[i]; i++) {
        mod_name(a, ole ? GetProcAddress(ole, COM_NAMES[i]) : 0);
        mod_name(b, cb ? GetProcAddress(cb, COM_NAMES[i]) : 0);
        mod_name(c, oa ? GetProcAddress(oa, COM_NAMES[i]) : 0);
        head("export", COM_NAMES[i]);
        out("ole32=");
        out(a);
        out(" combase=");
        out(b);
        out(" oleaut32=");
        out(c);
        out("\n");
    }
    for (int i = 0; OA_NAMES[i]; i++) {
        FARPROC p = oa ? GetProcAddress(oa, OA_NAMES[i]) : 0;
        mod_name(a, p);
        mod_name(b, cb ? GetProcAddress(cb, OA_NAMES[i]) : 0);
        int ord = 0;
        for (int n = 1; p && n < 1200 && !ord; n++)
            if (GetProcAddress(oa, (LPCSTR)(ULONG_PTR)n) == p)
                ord = n;
        head("oleaut32", OA_NAMES[i]);
        out("ordinal=");
        dec(ord);
        out(" in=");
        out(a);
        out(" combase=");
        out(b);
        out("\n");
    }
    // The ordinals the targets import, by name.
    static const int ords[] = {2, 4, 6, 7, 8, 9, 10, 26, 149, 150, 200, 201, 411, 0};
    for (int i = 0; ords[i]; i++) {
        FARPROC p = oa ? GetProcAddress(oa, (LPCSTR)(ULONG_PTR)ords[i]) : 0;
        head("oleaut32-ordinal", "");
        dec(ords[i]);
        out(" ");
        const char *name = "?";
        for (int j = 0; OA_NAMES[j] && p; j++)
            if (GetProcAddress(oa, OA_NAMES[j]) == p) {
                name = OA_NAMES[j];
                break;
            }
        out(p ? name : "-");
        out("\n");
    }
    // API sets.
    static const WCHAR *const sets[] = {L"api-ms-win-core-com-l1-1-0.dll", L"api-ms-win-core-com-l1-1-1.dll",
                                        L"api-ms-win-core-com-l1-1-2.dll", L"api-ms-win-downlevel-ole32-l1-1-0.dll",
                                        0};
    for (int i = 0; sets[i]; i++) {
        HMODULE m = LoadLibraryW(sets[i]);
        head("apiset", "");
        put_name(sets[i], wlen(sets[i]));
        out(m == cb ? " combase" : m == ole ? " ole32" : m ? " other" : " none");
        out("\n");
    }
}

// ------------------------------------------------------------ init

static void apt(const char *tag, const char *sub) {
    APTTYPE t = (APTTYPE)0xAA;
    APTTYPEQUALIFIER q = (APTTYPEQUALIFIER)0xAA;
    HRESULT hr = CoGetApartmentType(&t, &q);
    head(tag, sub);
    hex((unsigned)hr);
    out(" type=");
    dec((int)t);
    out(" qualifier=");
    dec((int)q);
    out("\n");
}

static HANDLE mta_hold_go, mta_hold_stop;
static void hold_mta(void *p) {
    (void)p;
    SetEvent(mta_hold_go);
    WaitForSingleObject(mta_hold_stop, 20000);
}

static void implicit(void *p) {
    apt("init-implicit", (const char *)p);
    CO_MTA_USAGE_COOKIE ck = 0;
    ULONG_PTR tok = 0;
    obs_hr("init-implicit-context-token", (const char *)p, CoGetContextToken(&tok));
    (void)ck;
}

static void mta_usage(void *p) {
    (void)p;
    CO_MTA_USAGE_COOKIE c1 = 0, c2 = 0;
    apt("init-usage-before", "");
    obs_hr_s("init-usage-inc", "", CoIncrementMTAUsage(&c1), c1 ? "cookie" : "null");
    apt("init-usage-after-inc", "");
    obs_hr_s("init-usage-inc2", "", CoIncrementMTAUsage(&c2), c2 == c1 ? "same" : c2 ? "other" : "null");
    obs_hr("init-usage-dec", "", CoDecrementMTAUsage(c1));
    apt("init-usage-after-dec1", "");
    obs_hr("init-usage-dec2", "", CoDecrementMTAUsage(c2));
    apt("init-usage-after-dec2", "");
    // A released cookie and a NULL one: in child processes (run r1: the
    // released cookie ends the process with a fail-fast), see fatal().
}

static void sta_second(void *p) {
    (void)p;
    obs_hr("init-sta2", "", CoInitializeEx(0, COINIT_APARTMENTTHREADED));
    apt("init-sta2-type", "");
    CoUninitialize();
}

static void family_init(void) {
    apt("init-none", "");
    __try {
        obs_hr("init-type-null", "", CoGetApartmentType(0, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("init-type-null-exception", "", GetExceptionCode());
    }
    ULONG_PTR tok = 0;
    obs_hr("init-none-context-token", "", CoGetContextToken(&tok));
    DWORD caller = 0xAAAA;
    HRESULT hr = CoGetCallerTID(&caller);
    obs_hr_s("init-none-caller-tid", "", hr, caller == 0xAAAA ? "untouched" : caller == GetCurrentThreadId() ? "self" : caller == 0 ? "zero" : "other");
    obs_hr("init-reserved", "", CoInitializeEx((void *)1, COINIT_MULTITHREADED));
    obs_hr("init-bad-flags", "", CoInitializeEx(0, 0x100));
    obs_hr("init-bad-flags-high", "", CoInitializeEx(0, 0x80000000));
    obs_hr("init-mta", "", CoInitializeEx(0, COINIT_MULTITHREADED));
    obs_hr("init-mta-again", "", CoInitializeEx(0, COINIT_MULTITHREADED));
    obs_hr("init-mta-then-sta", "", CoInitializeEx(0, COINIT_APARTMENTTHREADED));
    obs_hr("init-mta-then-coinitialize", "", CoInitialize(0));
    obs_hr("init-mta-then-ole", "", OleInitialize(0));
    apt("init-mta-type", "");
    obs_hr("init-mta-context-token", "", CoGetContextToken(&tok));
    caller = 0xAAAA;
    hr = CoGetCallerTID(&caller);
    obs_hr_s("init-mta-caller-tid", "", hr, caller == 0xAAAA ? "untouched" : caller == GetCurrentThreadId() ? "self" : caller == 0 ? "zero" : "other");
    // Another thread sees the implicit MTA while this one holds it.
    run_on(0, implicit, (void *)"with-mta");
    CoUninitialize();
    apt("init-after-one-uninit", "");
    CoUninitialize();
    apt("init-after-two-uninit", "");
    CoUninitialize();
    apt("init-after-extra-uninit", "");
    run_on(0, implicit, (void *)"without-mta");
    // Four failed inits above count nothing: changed mode does not count.
    obs_hr("init-sta", "", CoInitializeEx(0, COINIT_APARTMENTTHREADED));
    apt("init-sta-type", "");
    obs_hr("init-sta-again", "", CoInitializeEx(0, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE));
    obs_hr("init-sta-then-mta", "", CoInitializeEx(0, COINIT_MULTITHREADED));
    obs_hr("init-sta-coinitialize", "", CoInitialize(0));
    obs_hr("init-sta-coinitialize-reserved", "", CoInitialize((void *)1));
    run_on(0, sta_second, 0);
    // The implicit MTA appears only while some thread is in the MTA.
    run_on(0, implicit, (void *)"sta-only");
    mta_hold_go = CreateEventW(0, TRUE, FALSE, 0);
    mta_hold_stop = CreateEventW(0, TRUE, FALSE, 0);
    job j;
    zero(&j, sizeof j);
    j.fn = hold_mta;
    j.init = 1;
    j.model = COINIT_MULTITHREADED;
    HANDLE h = start(&j);
    WaitForSingleObject(mta_hold_go, 5000);
    run_on(0, implicit, (void *)"other-thread-mta");
    SetEvent(mta_hold_stop);
    WaitForSingleObject(h, 5000);
    CloseHandle(h);
    for (int i = 0; i < 3; i++)
        CoUninitialize();
    apt("init-sta-after-three-uninit", "");
    CoUninitialize();
    apt("init-sta-after-four-uninit", "");
    run_on(0, mta_usage, 0);
    // The process token and server-process counts.
    DWORD p1 = CoGetCurrentProcess();
    DWORD p2 = CoGetCurrentProcess();
    head("init-current-process", "");
    out(p1 == 0 ? "zero" : p1 == p2 ? "stable" : "changes");
    out(p1 == GetCurrentProcessId() ? " pid" : " not-pid");
    out("\n");
    obs("init-addref-server", "1", CoAddRefServerProcess());
    obs("init-addref-server", "2", CoAddRefServerProcess());
    obs("init-release-server", "1", CoReleaseServerProcess());
    obs("init-release-server", "2", CoReleaseServerProcess());
    obs("init-release-server", "3", CoReleaseServerProcess());
    obs_hr("init-cancel-object-none", "", CoSetCancelObject(0));
    lobj o;
    lobj_init(&o);
    obs_hr("init-cancel-object-uninit", "", CoSetCancelObject(unk(&o)));
    CoInitializeEx(0, COINIT_MULTITHREADED);
    obs_hr("init-cancel-object-mta", "", CoSetCancelObject(unk(&o)));
    obs_hr("init-cancel-object-mta-null", "", CoSetCancelObject(0));
    obs("init-cancel-object-refs", "", o.refs);
    CoUninitialize();
}

// ------------------------------------------------------------ memory

static void family_memory(void) {
    void *p = CoTaskMemAlloc(0);
    obs_s("memory-alloc-0", "", p ? "nonnull" : "null");
    CoTaskMemFree(p);
    p = CoTaskMemAlloc(10);
    obs("memory-align", "", (long long)((ULONG_PTR)p & 15));
    SIZE_T hs = HeapSize(GetProcessHeap(), 0, p);
    obs("memory-heap-size", "", (long long)hs);
    for (int i = 0; i < 10; i++)
        ((char *)p)[i] = (char)i;
    void *q = CoTaskMemRealloc(p, 5000);
    obs_s("memory-realloc-keeps", "", q && ((char *)q)[9] == 9 ? "yes" : "no");
    void *r = CoTaskMemRealloc(q, 0);
    obs_s("memory-realloc-0", "", r ? "nonnull" : "null");
    if (r)
        CoTaskMemFree(r);
    p = CoTaskMemRealloc(0, 8);
    obs_s("memory-realloc-null", "", p ? "nonnull" : "null");
    CoTaskMemFree(p);
    CoTaskMemFree(0);
    p = CoTaskMemAlloc((SIZE_T)1 << 62);
    obs_s("memory-huge", "", p ? "nonnull" : "null");
    IMalloc *m = 0, *m2 = 0;
    obs_hr("memory-getmalloc-0", "", CoGetMalloc(0, &m));
    obs_s("memory-getmalloc-0-out", "", m ? "set" : "null");
    obs_hr("memory-getmalloc-1", "", CoGetMalloc(1, &m));
    CoGetMalloc(1, &m2);
    obs_s("memory-getmalloc-stable", "", m && m == m2 ? "yes" : "no");
    __try {
        obs_hr("memory-getmalloc-null", "", CoGetMalloc(1, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("memory-getmalloc-null-exception", "", GetExceptionCode());
    }
    if (m) {
        p = IMalloc_Alloc(m, 24);
        obs("memory-imalloc-getsize", "", (long long)IMalloc_GetSize(m, p));
        obs("memory-imalloc-didalloc", "", IMalloc_DidAlloc(m, p));
        int local = 0;
        obs("memory-imalloc-didalloc-stack", "", IMalloc_DidAlloc(m, &local));
        obs("memory-imalloc-didalloc-null", "", IMalloc_DidAlloc(m, 0));
        obs("memory-imalloc-getsize-null", "", (long long)IMalloc_GetSize(m, 0));
        void *t = CoTaskMemAlloc(7);
        obs("memory-imalloc-getsize-cotask", "", (long long)IMalloc_GetSize(m, t));
        CoTaskMemFree(t);
        IMalloc_Free(m, p);
        obs("memory-imalloc-addref", "", IMalloc_AddRef(m));
        obs("memory-imalloc-release", "", IMalloc_Release(m));
        IMalloc *x = 0;
        obs_hr("memory-imalloc-qi-unknown", "", IMalloc_QueryInterface(m, &IID_IUnknown_, (void **)&x));
        if (x)
            IUnknown_Release((IUnknown *)x);
        IMalloc_Release(m);
        IMalloc_Release(m2);
    }
}

// ------------------------------------------------------------ guid

static void put_guid_bytes(const GUID *g) {
    put_hexbytes((const unsigned char *)g, 16);
}

static void parse_case(const char *tag, const WCHAR *s, int iid) {
    GUID g;
    fill(&g, sizeof g, 0xAA);
    HRESULT hr;
    __try {
        hr = iid ? IIDFromString(s, &g) : CLSIDFromString(s, &g);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex(iid ? "guid-iid-exception" : "guid-clsid-exception", tag, GetExceptionCode());
        return;
    }
    head(iid ? "guid-iid" : "guid-clsid", tag);
    hex((unsigned)hr);
    out(" ");
    put_guid_bytes(&g);
    out("\n");
}

static void family_guid(void) {
    CoInitializeEx(0, COINIT_MULTITHREADED);
    GUID g, h;
    obs_hr("guid-create", "", CoCreateGuid(&g));
    CoCreateGuid(&h);
    head("guid-create-bits", "");
    out("version=");
    dec(g.Data3 >> 12);
    out(" variant=");
    dec(g.Data4[0] >> 6);
    out(geq(&g, &h) ? " repeats" : " differs");
    out("\n");
    __try {
        obs_hr("guid-create-null", "", CoCreateGuid(0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("guid-create-null-exception", "", GetExceptionCode());
    }
    GUID c = clsid(1);
    WCHAR buf[64];
    fill(buf, sizeof buf, 0x55);
    obs("guid-string2-38", "", StringFromGUID2(&c, buf, 38));
    obs("guid-string2-38-first", "", buf[0]);
    obs("guid-string2-39", "", StringFromGUID2(&c, buf, 39));
    obs_w("guid-string2-text", "", buf);
    obs("guid-string2-0", "", StringFromGUID2(&c, buf, 0));
    LPOLESTR s = 0;
    obs_hr("guid-from-clsid", "", StringFromCLSID(&c, &s));
    obs_w("guid-from-clsid-text", "", s);
    IMalloc *m = 0;
    CoGetMalloc(1, &m);
    if (m && s)
        obs("guid-from-clsid-cotask", "", IMalloc_DidAlloc(m, s));
    CoTaskMemFree(s);
    s = 0;
    obs_hr("guid-from-iid", "", StringFromIID(&IID_IStream_, &s));
    obs_w("guid-from-iid-text", "", s);
    CoTaskMemFree(s);
    __try {
        obs_hr("guid-from-clsid-null-out", "", StringFromCLSID(&c, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("guid-from-clsid-null-out-exception", "", GetExceptionCode());
    }
    __try {
        obs_hr("guid-from-clsid-null-in", "", StringFromCLSID(0, &s));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("guid-from-clsid-null-in-exception", "", GetExceptionCode());
    }
    if (m)
        IMalloc_Release(m);
    static const struct {
        const char *tag;
        const WCHAR *s;
    } cases[] = {
        {"upper", L"{6D770000-0000-4D77-8000-000000000001}"},
        {"lower", L"{6d770000-0000-4d77-8000-000000000001}"},
        {"no-braces", L"6D770000-0000-4D77-8000-000000000001"},
        {"no-close", L"{6D770000-0000-4D77-8000-000000000001"},
        {"no-open", L"6D770000-0000-4D77-8000-000000000001}"},
        {"trailing", L"{6D770000-0000-4D77-8000-000000000001}x"},
        {"leading-space", L" {6D770000-0000-4D77-8000-000000000001}"},
        {"trailing-space", L"{6D770000-0000-4D77-8000-000000000001} "},
        {"inner-space", L"{6D770000-0000-4D77-8000-00000000000 1}"},
        {"bad-hex", L"{6D770000-0000-4D77-8000-00000000000G}"},
        {"bad-hex-first", L"{GD770000-0000-4D77-8000-000000000001}"},
        {"short", L"{6D770000-0000-4D77-8000-00000000001}"},
        {"long", L"{6D770000-0000-4D77-8000-0000000000001}"},
        {"no-dashes", L"{6D77000000004D778000000000000001}"},
        {"dash-moved", L"{6D7700000-000-4D77-8000-000000000001}"},
        {"parens", L"(6D770000-0000-4D77-8000-000000000001)"},
        {"plus", L"{+D770000-0000-4D77-8000-000000000001}"},
        {"zero", L"{00000000-0000-0000-0000-000000000000}"},
        {"empty", L""},
        {"progid", L"Minwine.ComProbe.1"},
        {"progid-vi", L"Minwine.ComProbe"},
        {"progid-unknown", L"No.Such.ProgId"},
        {"brace-only", L"{"},
        {0, 0}};
    for (int i = 0; cases[i].tag; i++) {
        parse_case(cases[i].tag, cases[i].s, 0);
        parse_case(cases[i].tag, cases[i].s, 1);
    }
    parse_case("null", 0, 0);
    parse_case("null", 0, 1);
    __try {
        obs_hr("guid-clsid-null-out", "", CLSIDFromString(L"{6D770000-0000-4D77-8000-000000000001}", 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("guid-clsid-null-out-exception", "", GetExceptionCode());
    }
    static const struct {
        const char *tag;
        const WCHAR *s;
    } progids[] = {{"versioned", L"Minwine.ComProbe.1"},
                   {"independent", L"Minwine.ComProbe"},
                   {"case", L"MINWINE.COMPROBE.1"},
                   {"unknown", L"No.Such.ProgId"},
                   {"empty", L""},
                   {"guid-text", L"{6D770000-0000-4D77-8000-000000000001}"},
                   {0, 0}};
    for (int i = 0; progids[i].tag; i++) {
        fill(&g, sizeof g, 0xAA);
        HRESULT hr = CLSIDFromProgID(progids[i].s, &g);
        head("guid-progid", progids[i].tag);
        hex((unsigned)hr);
        out(" ");
        put_guid_bytes(&g);
        out("\n");
        fill(&g, sizeof g, 0xAA);
        hr = CLSIDFromProgIDEx(progids[i].s, &g);
        head("guid-progid-ex", progids[i].tag);
        hex((unsigned)hr);
        out(" ");
        put_guid_bytes(&g);
        out("\n");
    }
    __try {
        obs_hr("guid-progid-null", "", CLSIDFromProgID(0, &g));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("guid-progid-null-exception", "", GetExceptionCode());
    }
    __try {
        obs_hr("guid-progid-null-out", "", CLSIDFromProgID(L"Minwine.ComProbe.1", 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("guid-progid-null-out-exception", "", GetExceptionCode());
    }
    for (int k = 1; k <= 2; k++) {
        GUID x = clsid(k);
        s = 0;
        HRESULT hr = ProgIDFromCLSID(&x, &s);
        head("guid-progid-from-clsid", k == 1 ? "registered" : "none");
        hex((unsigned)hr);
        out(" ");
        if (s)
            put_name(s, wlen(s));
        else
            out("(null)");
        out("\n");
        CoTaskMemFree(s);
    }
    GUID unknown = clsid(0x1f);
    s = (LPOLESTR)1;
    obs_hr("guid-progid-from-unknown", "", ProgIDFromCLSID(&unknown, &s));
    obs_s("guid-progid-from-unknown-out", "", s == (LPOLESTR)1 ? "untouched" : s ? "set" : "null");
    CoUninitialize();
    // Without COM.
    fill(&g, sizeof g, 0xAA);
    obs_hr("guid-uninit-clsid", "", CLSIDFromString(L"{6D770000-0000-4D77-8000-000000000001}", &g));
    obs_hr("guid-uninit-progid", "", CLSIDFromProgID(L"Minwine.ComProbe.1", &g));
    obs_hr("guid-uninit-clsid-progid", "", CLSIDFromString(L"Minwine.ComProbe.1", &g));
}

// ------------------------------------------------------------ activate

static void create_one(const char *tag, int k, REFIID riid, DWORD ctx) {
    GUID c = clsid(k);
    IUnknown *p = (IUnknown *)1;
    struct m9_state *s = st();
    LONG ci = s ? s->ci_calls : 0, gco = s ? s->gco_calls : 0;
    HRESULT hr;
    __try {
        hr = CoCreateInstance(&c, 0, ctx, riid, (void **)&p);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("activate-exception", tag, GetExceptionCode());
        return;
    }
    s = st();
    head("activate", tag);
    hex((unsigned)hr);
    out(" out=");
    out(p == (IUnknown *)1 ? "untouched" : p ? "set" : "null");
    if (s) {
        out(" gco=");
        dec(s->gco_calls - gco);
        out(" ci=");
        dec(s->ci_calls - ci);
        out(" created=");
        out(s->ci_calls != ci ? who(s->created_tid, GetCurrentThreadId()) : "none");
        out(" direct=");
        out(yn(SUCCEEDED(hr) && p == s->last_obj));
    } else {
        out(" server=unloaded");
    }
    out("\n");
    if (SUCCEEDED(hr) && p && p != (IUnknown *)1) {
        IUnknown *q = 0;
        HRESULT h2 = IUnknown_QueryInterface(p, &IID_M9Probe, (void **)&q);
        obs_hr_s("activate-qi-probe", tag, h2, q ? "set" : "null");
        if (q) {
            DWORD t = 0;
            HRESULT h3 = ((HRESULT(STDMETHODCALLTYPE *)(void *, DWORD *))((void **)(*(void ***)q))[3])(q, &t);
            obs_hr_s("activate-call", tag, h3, t == GetCurrentThreadId() ? "self" : t ? "other" : "none");
            IUnknown_Release(q);
        }
        obs("activate-release", tag, IUnknown_Release(p));
    }
}

static void activations(void *p) {
    const char *apt_name = (const char *)p;
    char tag[64];
    static const char *const names[] = {"", "apartment", "free", "both", "neutral", "none"};
    for (int k = 1; k <= 5; k++) {
        int n = 0;
        for (const char *a = apt_name; *a; a++)
            tag[n++] = *a;
        tag[n++] = '-';
        for (const char *a = names[k]; *a; a++)
            tag[n++] = *a;
        tag[n] = 0;
        create_one(tag, k, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
        int m = n;
        for (const char *a = "-probe"; *a; a++)
            tag[m++] = *a;
        tag[m] = 0;
        create_one(tag, k, &IID_M9Probe, CLSCTX_INPROC_SERVER);
    }
}

static void unload_steps(void *p) {
    (void)p;
    create_one("unload-create", 1, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
    struct m9_state *s = st();
    obs_s("unload-loaded-after-release", "", yn(server_loaded()));
    LONG cu = s ? s->can_unload_calls : 0;
    CoFreeUnusedLibraries();
    s = st();
    obs_s("unload-free-1", "", yn(server_loaded()));
    if (s)
        obs("unload-free-1-can-unload-calls", "", s->can_unload_calls - cu);
    CoFreeUnusedLibrariesEx(0, 0);
    obs_s("unload-free-ex-0", "", yn(server_loaded()));
    CoFreeUnusedLibrariesEx(0, 0);
    obs_s("unload-free-ex-0-again", "", yn(server_loaded()));
    Sleep(100);
    CoFreeUnusedLibrariesEx(0, 0);
    obs_s("unload-free-ex-0-third", "", yn(server_loaded()));
    // Held objects keep it.
    GUID c = clsid(3);
    IUnknown *o = 0;
    CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&o);
    for (int i = 0; i < 3; i++)
        CoFreeUnusedLibrariesEx(0, 0);
    s = st();
    obs_s("unload-held", "", yn(server_loaded()));
    if (s)
        obs("unload-held-can-unload-result", "", s->can_unload_result);
    if (o)
        IUnknown_Release(o);
    // A factory with LockServer.
    IClassFactory *f = 0;
    HRESULT hr = CoGetClassObject(&c, CLSCTX_INPROC_SERVER, 0, &IID_IClassFactory_, (void **)&f);
    obs_hr("unload-getclassobject", "", hr);
    s = st();
    if (s)
        obs("unload-factory-refs", "", s->factory_refs);
    if (f) {
        IClassFactory_LockServer(f, TRUE);
        IClassFactory_Release(f);
        s = st();
        if (s)
            obs("unload-factory-refs-released", "", s->factory_refs);
        for (int i = 0; i < 3; i++)
            CoFreeUnusedLibrariesEx(0, 0);
        obs_s("unload-locked", "", yn(server_loaded()));
        CoGetClassObject(&c, CLSCTX_INPROC_SERVER, 0, &IID_IClassFactory_, (void **)&f);
        IClassFactory_LockServer(f, FALSE);
        IClassFactory_Release(f);
    }
    for (int i = 0; i < 3; i++)
        CoFreeUnusedLibrariesEx(0, 0);
    obs_s("unload-unlocked", "", yn(server_loaded()));
    // Load it again and keep it to the thread's last CoUninitialize.
    create_one("unload-recreate", 1, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
    s = st();
    if (s)
        obs("unload-recreate-attach", "", s->attach);
}

static void after_uninit(void *p) {
    (void)p;
    obs_s("unload-after-thread-uninit", "", yn(server_loaded()));
}

// CoRegisterClassObject: a factory of local objects.
static lobj reg_objs[4];
static LONG reg_ci_calls, reg_ci_tid;
static HRESULT STDMETHODCALLTYPE rf_qi(IClassFactory *f, REFIID riid, void **out) {
    if (geq(riid, &IID_IUnknown_) || geq(riid, &IID_IClassFactory_)) {
        *out = f;
        IClassFactory_AddRef(f);
        return S_OK;
    }
    *out = 0;
    return E_NOINTERFACE;
}
static LONG rf_refs = 1;
static ULONG STDMETHODCALLTYPE rf_ar(IClassFactory *f) {
    (void)f;
    return (ULONG)InterlockedIncrement(&rf_refs);
}
static ULONG STDMETHODCALLTYPE rf_rl(IClassFactory *f) {
    (void)f;
    return (ULONG)InterlockedDecrement(&rf_refs);
}
static HRESULT STDMETHODCALLTYPE rf_ci(IClassFactory *f, IUnknown *outer, REFIID riid, void **out) {
    (void)f;
    reg_ci_calls++;
    reg_ci_tid = (LONG)GetCurrentThreadId();
    if (outer)
        return CLASS_E_NOAGGREGATION;
    lobj *o = &reg_objs[reg_ci_calls & 3];
    lobj_init(o);
    HRESULT hr = l_qi(o, riid, out);
    l_release(o);
    return hr;
}
static HRESULT STDMETHODCALLTYPE rf_lock(IClassFactory *f, BOOL l) {
    (void)f;
    (void)l;
    return S_OK;
}
static const IClassFactoryVtbl rf_vt = {rf_qi, rf_ar, rf_rl, rf_ci, rf_lock};
static IClassFactory reg_factory = {(IClassFactoryVtbl *)&rf_vt};
static DWORD reg_cookie;
static DWORD reg_owner;

static void reg_from_other(void *p) {
    GUID c = clsid(0x0c);
    IUnknown *u = 0;
    LONG before = reg_ci_calls;
    HRESULT hr = CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&u);
    head("register-other", (const char *)p);
    hex((unsigned)hr);
    out(" ci=");
    dec(reg_ci_calls - before);
    out(" in=");
    out(reg_ci_calls != before ? ((DWORD)reg_ci_tid == reg_owner ? "owner" : (DWORD)reg_ci_tid == GetCurrentThreadId() ? "self" : "other") : "none");
    out("\n");
    if (u)
        IUnknown_Release(u);
    obs_hr("register-revoke-other-thread", (const char *)p, CoRevokeClassObject(reg_cookie));
}

static void reg_uninit(void *p) {
    (void)p;
    DWORD ck = 0;
    GUID c = clsid(0x0d);
    obs_hr("register-uninit", "", CoRegisterClassObject(&c, (IUnknown *)&reg_factory, CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &ck));
}

static void family_register(void) {
    // In an STA (this thread).
    reg_owner = GetCurrentThreadId();
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    GUID c = clsid(0x0c);
    LONG r0 = rf_refs;
    obs_hr("register", "", CoRegisterClassObject(&c, (IUnknown *)&reg_factory, CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &reg_cookie));
    obs("register-factory-refs", "", rf_refs - r0);
    obs_s("register-cookie", "", reg_cookie ? "nonzero" : "zero");
    DWORD ck2 = 0;
    obs_hr("register-twice", "", CoRegisterClassObject(&c, (IUnknown *)&reg_factory, CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &ck2));
    if (ck2)
        CoRevokeClassObject(ck2);
    IUnknown *u = 0;
    LONG before = reg_ci_calls;
    obs_hr("register-create", "", CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&u));
    obs("register-create-ci", "", reg_ci_calls - before);
    if (u)
        IUnknown_Release(u);
    IClassFactory *f = 0;
    obs_hr_s("register-getclassobject", "", CoGetClassObject(&c, CLSCTX_INPROC_SERVER, 0, &IID_IClassFactory_, (void **)&f),
             f == &reg_factory ? "same" : f ? "other" : "null");
    if (f)
        IClassFactory_Release(f);
    u = 0;
    obs_hr("register-local-server-ctx", "", CoCreateInstance(&c, 0, CLSCTX_LOCAL_SERVER, &IID_IUnknown_, (void **)&u));
    if (u)
        IUnknown_Release(u);
    run_on(MTA, reg_from_other, (void *)"mta");
    obs_hr("register-revoke", "", CoRevokeClassObject(reg_cookie));
    obs("register-factory-refs-after-revoke", "", rf_refs - r0);
    obs_hr("register-revoke-again", "", CoRevokeClassObject(reg_cookie));
    obs_hr("register-revoke-zero", "", CoRevokeClassObject(0));
    u = 0;
    obs_hr("register-create-after-revoke", "", CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&u));
    // Single use.
    DWORD ck = 0;
    obs_hr("register-single", "", CoRegisterClassObject(&c, (IUnknown *)&reg_factory, CLSCTX_INPROC_SERVER, REGCLS_SINGLEUSE, &ck));
    for (int i = 0; i < 2; i++) {
        u = 0;
        before = reg_ci_calls;
        HRESULT hr = CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&u);
        obs_hr_n("register-single-create", i ? "2" : "1", hr, reg_ci_calls - before);
        if (u)
            IUnknown_Release(u);
    }
    obs_hr("register-single-revoke", "", CoRevokeClassObject(ck));
    // Errors.
    obs_hr("register-null-factory", "", CoRegisterClassObject(&c, 0, CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &ck));
    __try {
        obs_hr("register-null-cookie", "", CoRegisterClassObject(&c, (IUnknown *)&reg_factory, CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("register-null-cookie-exception", "", GetExceptionCode());
    }
    ck = 0;
    obs_hr("register-bad-flags", "", CoRegisterClassObject(&c, (IUnknown *)&reg_factory, CLSCTX_INPROC_SERVER, 0x100, &ck));
    if (ck)
        CoRevokeClassObject(ck);
    ck = 0;
    obs_hr("register-bad-ctx", "", CoRegisterClassObject(&c, (IUnknown *)&reg_factory, 0x80000000, REGCLS_MULTIPLEUSE, &ck));
    if (ck)
        CoRevokeClassObject(ck);
    // Left registered across CoUninitialize.
    ck = 0;
    CoRegisterClassObject(&c, (IUnknown *)&reg_factory, CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &ck);
    LONG refs = rf_refs;
    CoUninitialize();
    obs("register-uninit-releases", "", refs - rf_refs);
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    obs_hr("register-revoke-after-uninit", "", CoRevokeClassObject(ck));
    CoUninitialize();
    run_on(0, reg_uninit, 0);
}

static void family_activate(void) {
    GUID c = clsid(1);
    IUnknown *p = (IUnknown *)1;
    obs_hr_s("activate-uninit", "", CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&p),
             p == (IUnknown *)1 ? "untouched" : p ? "set" : "null");
    // From an STA (this thread, after another STA exists: not the main one).
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    apt("activate-sta-type", "");
    activations((void *)"sta");
    create_one("ctx-local", 1, &IID_IUnknown_, CLSCTX_LOCAL_SERVER);
    create_one("ctx-handler", 1, &IID_IUnknown_, CLSCTX_INPROC_HANDLER);
    create_one("ctx-all", 1, &IID_IUnknown_, CLSCTX_ALL);
    create_one("ctx-zero", 1, &IID_IUnknown_, 0);
    create_one("ctx-bad", 1, &IID_IUnknown_, 0x80000000);
    create_one("ctx-server", 1, &IID_IUnknown_, CLSCTX_SERVER);
    create_one("unregistered", 0x1f, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
    create_one("refuses", 6, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
    // Class 08 raises in CreateInstance: in a child (run r2), see fatal().
    create_one("missing-dll", 0x10, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
    create_one("no-entry", 0x11, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
    create_one("no-path", 0x12, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
    create_one("bad-iid", 1, &IID_IStream_, CLSCTX_INPROC_SERVER);
    __try {
        obs_hr("activate-null-out", "", CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("activate-null-out-exception", "", GetExceptionCode());
    }
    __try {
        p = 0;
        obs_hr("activate-null-clsid", "", CoCreateInstance(0, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&p));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("activate-null-clsid-exception", "", GetExceptionCode());
    }
    // CoGetClassObject: factory caching, server info.
    struct m9_state *s = st();
    LONG gco = s ? s->gco_calls : 0;
    IClassFactory *f1 = 0, *f2 = 0;
    obs_hr("activate-gco-1", "", CoGetClassObject(&c, CLSCTX_INPROC_SERVER, 0, &IID_IClassFactory_, (void **)&f1));
    obs_hr("activate-gco-2", "", CoGetClassObject(&c, CLSCTX_INPROC_SERVER, 0, &IID_IClassFactory_, (void **)&f2));
    s = st();
    if (s)
        obs("activate-gco-server-calls", "", s->gco_calls - gco);
    obs_s("activate-gco-same", "", yn(f1 && f1 == f2));
    if (f1)
        IClassFactory_Release(f1);
    if (f2)
        IClassFactory_Release(f2);
    COSERVERINFO si;
    zero(&si, sizeof si);
    f1 = 0;
    obs_hr("activate-gco-serverinfo", "", CoGetClassObject(&c, CLSCTX_INPROC_SERVER, &si, &IID_IClassFactory_, (void **)&f1));
    if (f1)
        IClassFactory_Release(f1);
    f1 = 0;
    obs_hr("activate-gco-unknown-iid", "", CoGetClassObject(&c, CLSCTX_INPROC_SERVER, 0, &IID_IUnknown_, (void **)&f1));
    if (f1)
        IUnknown_Release((IUnknown *)f1);
    // CoCreateInstanceEx.
    MULTI_QI mq[3];
    zero(mq, sizeof mq);
    mq[0].pIID = &IID_IUnknown_;
    mq[1].pIID = &IID_M9Probe;
    mq[2].pIID = &IID_IStream_;
    HRESULT hr = CoCreateInstanceEx(&c, 0, CLSCTX_INPROC_SERVER, 0, 3, mq);
    head("activate-ex", "");
    hex((unsigned)hr);
    for (int i = 0; i < 3; i++) {
        out(" ");
        hex((unsigned)mq[i].hr);
        out(mq[i].pItf ? ":set" : ":null");
        if (mq[i].pItf)
            IUnknown_Release(mq[i].pItf);
    }
    out("\n");
    obs_hr("activate-ex-zero", "", CoCreateInstanceEx(&c, 0, CLSCTX_INPROC_SERVER, 0, 0, mq));
    zero(mq, sizeof mq);
    mq[0].pIID = &IID_IUnknown_;
    hr = CoCreateInstanceEx(&c, 0, CLSCTX_INPROC_SERVER, &si, 1, mq);
    obs_hr_s("activate-ex-serverinfo", "", hr, mq[0].pItf ? "set" : "null");
    if (mq[0].pItf)
        IUnknown_Release(mq[0].pItf);
    zero(mq, sizeof mq);
    mq[0].pIID = &IID_IStream_;
    hr = CoCreateInstanceEx(&c, 0, CLSCTX_INPROC_SERVER, 0, 1, mq);
    obs_hr_n("activate-ex-none", "", hr, (unsigned)mq[0].hr);
    CoUninitialize();
    // From the MTA.
    run_on(MTA, activations, (void *)"mta");
    // Unloading, then the thread's own uninitialization.
    run_on(STA, unload_steps, 0);
    run_on(0, after_uninit, 0);
    family_register();
}

// ------------------------------------------------------------ actctx

static const char MANIFEST[] =
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
    "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"
    "  <assemblyIdentity name=\"m9.com.probe\" version=\"1.0.0.0\" type=\"win32\" processorArchitecture=\"amd64\"/>\r\n"
    "  <file name=\"m9_com_server.dll\">\r\n"
    "    <comClass clsid=\"{6D770000-0000-4D77-8000-000000000007}\" threadingModel=\"Both\" progid=\"Minwine.Manifest.1\"/>\r\n"
    "    <comClass clsid=\"{6D770000-0000-4D77-8000-000000000013}\" threadingModel=\"Free\"/>\r\n"
    "    <comClass clsid=\"{6D770000-0000-4D77-8000-000000000014}\">\r\n"
    "      <progid>Minwine.Element.1</progid>\r\n"
    "    </comClass>\r\n"
    "  </file>\r\n"
    "  <file name=\"no_such_server.dll\">\r\n"
    "    <comClass clsid=\"{6D770000-0000-4D77-8000-000000000015}\" threadingModel=\"Apartment\"/>\r\n"
    "  </file>\r\n"
    "</assembly>\r\n";

static void actctx_creates(void *p) {
    const char *t = (const char *)p;
    char tag[48];
    static const struct {
        const char *n;
        int k;
    } cls[] = {{"manifest-only", 7}, {"both-registry-apartment", 0x13}, {"progid-element", 0x14}, {"missing-dll", 0x15}, {0, 0}};
    for (int i = 0; cls[i].n; i++) {
        // Class 14 has no threading model: from the MTA it waits for the
        // main STA, which is this family's blocked thread (run r4).
        if (t[0] == 't' && cls[i].k == 0x14)
            continue;
        int n = 0;
        for (const char *a = t; *a; a++)
            tag[n++] = *a;
        tag[n++] = '-';
        for (const char *a = cls[i].n; *a; a++)
            tag[n++] = *a;
        tag[n] = 0;
        create_one(tag, cls[i].k, &IID_IUnknown_, CLSCTX_INPROC_SERVER);
    }
}

static void actctx_in_thread(void *p) {
    (void)p;
    // A new thread starts with its creator's context (D315).
    actctx_creates((void *)"thread");
}

static void family_actctx(void) {
    // Next to the exe and the server (run r3: from the temporary
    // directory, the file was looked for beside the manifest).
    WCHAR path[MAX_PATH];
    wput(wput(path, exe_dir), L"m9_com_probe_");
    WCHAR *e = path + wlen(path);
    wnum(e, GetCurrentProcessId());
    wput(path + wlen(path), L".manifest");
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD w = 0;
    WriteFile(f, MANIFEST, sizeof MANIFEST - 1, &w, 0);
    CloseHandle(f);
    ACTCTXW ac;
    zero(&ac, sizeof ac);
    ac.cbSize = sizeof ac;
    ac.dwFlags = ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID;
    ac.lpSource = path;
    ac.lpAssemblyDirectory = exe_dir;
    HANDLE h = CreateActCtxW(&ac);
    obs_s("actctx-create", "", h != INVALID_HANDLE_VALUE ? "ok" : "failed");
    if (h == INVALID_HANDLE_VALUE) {
        obs("actctx-create-error", "", GetLastError());
        DeleteFileW(path);
        return;
    }
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    // Not active: only the registry.
    actctx_creates((void *)"inactive");
    ULONG_PTR cookie = 0;
    ActivateActCtx(h, &cookie);
    actctx_creates((void *)"active");
    GUID g;
    static const struct {
        const char *n;
        const WCHAR *s;
    } pids[] = {{"attribute", L"Minwine.Manifest.1"}, {"element", L"Minwine.Element.1"}, {"registry", L"Minwine.ComProbe.1"}, {0, 0}};
    for (int i = 0; pids[i].n; i++) {
        fill(&g, sizeof g, 0xAA);
        HRESULT hr = CLSIDFromProgID(pids[i].s, &g);
        head("actctx-progid", pids[i].n);
        hex((unsigned)hr);
        out(" ");
        put_guid_bytes(&g);
        out("\n");
        fill(&g, sizeof g, 0xAA);
        hr = CLSIDFromString(pids[i].s, &g);
        head("actctx-clsidfromstring", pids[i].n);
        hex((unsigned)hr);
        out(" ");
        put_guid_bytes(&g);
        out("\n");
    }
    for (int k = 7; k <= 0x14; k += 0x0d) {
        GUID c = clsid(k);
        LPOLESTR s = 0;
        HRESULT hr = ProgIDFromCLSID(&c, &s);
        head("actctx-progid-from-clsid", k == 7 ? "manifest" : "element");
        hex((unsigned)hr);
        out(" ");
        if (s)
            put_name(s, wlen(s));
        else
            out("(null)");
        out("\n");
        CoTaskMemFree(s);
    }
    // Which copy of the server: the manifest's directory is the exe's, so
    // the path must be the same file.
    HMODULE m = GetModuleHandleW(L"m9_com_server.dll");
    WCHAR mp[MAX_PATH];
    DWORD n = m ? GetModuleFileNameW(m, mp, MAX_PATH) : 0;
    obs_s("actctx-server-path", "", n == 0 ? "unloaded" : CompareStringOrdinal(mp, -1, server_path, -1, TRUE) == CSTR_EQUAL ? "registered-path" : "other");
    run_on(MTA, actctx_in_thread, 0);
    DeactivateActCtx(0, cookie);
    actctx_creates((void *)"deactivated");
    CoUninitialize();
    ReleaseActCtx(h);
    DeleteFileW(path);
}

// ------------------------------------------------------------ aggregate

static void family_aggregate(void) {
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    lobj outer;
    lobj_init(&outer);
    static const struct {
        const char *n;
        int k;
        const GUID *iid;
    } cases[] = {{"aggregatable-iunknown", 9, &IID_IUnknown_},
                 {"aggregatable-probe", 9, &IID_M9Probe},
                 {"plain-iunknown", 1, &IID_IUnknown_},
                 {"plain-probe", 1, &IID_M9Probe},
                 {"free-iunknown", 2, &IID_IUnknown_},
                 {0, 0, 0}};
    for (int i = 0; cases[i].n; i++) {
        GUID c = clsid(cases[i].k);
        IUnknown *p = (IUnknown *)1;
        struct m9_state *s = st();
        LONG ci = s ? s->ci_calls : 0;
        HRESULT hr = CoCreateInstance(&c, unk(&outer), CLSCTX_INPROC_SERVER, cases[i].iid, (void **)&p);
        s = st();
        head("aggregate", cases[i].n);
        hex((unsigned)hr);
        out(" out=");
        out(p == (IUnknown *)1 ? "untouched" : p ? "set" : "null");
        if (s) {
            out(" ci=");
            dec(s->ci_calls - ci);
            out(" outer-seen=");
            out(yn(s->ci_calls != ci && s->ci_outer));
        }
        out("\n");
        if (SUCCEEDED(hr) && p && p != (IUnknown *)1) {
            // The inner unknown: QI for the probe goes to the inner object,
            // whose delegating QI asks the outer.
            IUnknown *q = 0;
            LONG oq = outer.qi_calls;
            HRESULT h2 = IUnknown_QueryInterface(p, &IID_M9Probe, (void **)&q);
            obs_hr_s("aggregate-inner-qi", cases[i].n, h2, q ? "set" : "null");
            if (q) {
                IUnknown *r = 0;
                IUnknown_QueryInterface(q, &IID_IDropTarget_, (void **)&r);
                obs("aggregate-delegates-to-outer", cases[i].n, outer.qi_calls - oq);
                if (r)
                    IUnknown_Release(r);
                IUnknown_Release(q);
            }
            obs("aggregate-inner-release", cases[i].n, IUnknown_Release(p));
        }
    }
    // A NULL outer with an IID other than IUnknown is ordinary.
    CoUninitialize();
}

// ------------------------------------------------------------ marshal

static HANDLE srv_ready, srv_quit, srv_call, srv_done;
static IStream *srv_stream, *srv_stream_probe, *srv_stream_istream, *srv_stream_factory, *srv_stream_ftm,
    *srv_stream_agile, *srv_stream_table;
static HRESULT srv_hr_unk, srv_hr_probe, srv_hr_istream, srv_hr_factory, srv_hr_ftm, srv_hr_agile;
static lobj srv_obj;
static void *srv_ftm_obj, *srv_agile_obj;
static DWORD srv_tid;
static volatile int srv_action;

static void obs_stream_head(const char *tag, IStream *s) {
    LARGE_INTEGER z;
    z.QuadPart = 0;
    ULARGE_INTEGER end;
    IStream_Seek(s, z, STREAM_SEEK_CUR, &end);
    IStream_Seek(s, z, STREAM_SEEK_SET, 0);
    unsigned char b[44];
    zero(b, sizeof b);
    ULONG got = 0;
    IStream_Read(s, b, sizeof b, &got);
    IStream_Seek(s, z, STREAM_SEEK_SET, 0);
    head("marshal-data", tag);
    out("size=");
    dec((long long)end.QuadPart);
    out(" signature=");
    put_hexbytes(b, 4);
    out(" flags=");
    put_hexbytes(b + 4, 4);
    out(" iid=");
    put_hexbytes(b + 8, 16);
    out(" std-flags=");
    put_hexbytes(b + 24, 4);
    out(" refs=");
    put_hexbytes(b + 28, 4);
    out("\n");
}

/// The STA server thread: make objects, marshal them, pump calls.
static DWORD WINAPI srv_main(void *p) {
    (void)p;
    srv_tid = GetCurrentThreadId();
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    lobj_init(&srv_obj);
    srv_hr_unk = CoMarshalInterThreadInterfaceInStream(&IID_IUnknown_, unk(&srv_obj), &srv_stream);
    srv_hr_probe = CoMarshalInterThreadInterfaceInStream(&IID_M9Probe, unk(&srv_obj), &srv_stream_probe);
    IStream *hs = 0;
    CreateStreamOnHGlobal(0, TRUE, &hs);
    if (hs) {
        IStream_Write(hs, "hello", 5, 0);
        srv_hr_istream = CoMarshalInterThreadInterfaceInStream(&IID_IStream_, (IUnknown *)hs, &srv_stream_istream);
        IStream_Release(hs);
    }
    GUID c = clsid(1);
    IClassFactory *f = 0;
    CoGetClassObject(&c, CLSCTX_INPROC_SERVER, 0, &IID_IClassFactory_, (void **)&f);
    if (f) {
        srv_hr_factory = CoMarshalInterThreadInterfaceInStream(&IID_IClassFactory_, (IUnknown *)f, &srv_stream_factory);
        IClassFactory_Release(f);
    }
    GUID cf = clsid(0x0b);
    IUnknown *u = 0;
    CoCreateInstance(&cf, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&u);
    srv_ftm_obj = u;
    if (u) {
        srv_hr_ftm = CoMarshalInterThreadInterfaceInStream(&IID_IUnknown_, u, &srv_stream_ftm);
    }
    GUID ca = clsid(0x0a);
    IUnknown *a = 0;
    CoCreateInstance(&ca, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&a);
    srv_agile_obj = a;
    if (a)
        srv_hr_agile = CoMarshalInterThreadInterfaceInStream(&IID_IUnknown_, a, &srv_stream_agile);
    // Table-strong marshaling into an HGLOBAL stream.
    CreateStreamOnHGlobal(0, TRUE, &srv_stream_table);
    if (srv_stream_table) {
        HRESULT hr = CoMarshalInterface(srv_stream_table, &IID_IUnknown_, unk(&srv_obj), MSHCTX_INPROC, 0, MSHLFLAGS_TABLESTRONG);
        obs_hr("marshal-table-strong", "", hr);
        LARGE_INTEGER z;
        z.QuadPart = 0;
        IStream_Seek(srv_stream_table, z, STREAM_SEEK_SET, 0);
    }
    SetEvent(srv_ready);
    for (;;) {
        HANDLE hs2[2] = {srv_quit, srv_call};
        DWORD idx = 99;
        HRESULT hr = CoWaitForMultipleHandles(0, 30000, 2, hs2, &idx);
        if (hr != S_OK || idx == 0)
            break;
        // An action asked by the client thread.
        if (srv_action == 1)
            obs_hr("marshal-disconnect", "", CoDisconnectObject(unk(&srv_obj), 0));
        srv_action = 0;
        SetEvent(srv_done);
    }
    if (u)
        IUnknown_Release(u);
    if (a)
        IUnknown_Release(a);
    if (srv_stream_table) {
        LARGE_INTEGER z;
        z.QuadPart = 0;
        IStream_Seek(srv_stream_table, z, STREAM_SEEK_SET, 0);
        obs_hr("marshal-release-table", "", CoReleaseMarshalData(srv_stream_table));
        IStream_Release(srv_stream_table);
    }
    CoUninitialize();
    return 0;
}

static void srv_do(int action) {
    srv_action = action;
    SetEvent(srv_call);
    WaitForSingleObject(srv_done, 10000);
}

static IUnknown *wrong_apt_proxy;
static void wrong_apartment(void *p) {
    (void)p;
    IUnknown *q = 0;
    __try {
        HRESULT hr = IUnknown_QueryInterface(wrong_apt_proxy, &IID_IUnknown_, (void **)&q);
        obs_hr("marshal-wrong-apartment-qi", "", hr);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("marshal-wrong-apartment-exception", "", GetExceptionCode());
    }
    if (q)
        IUnknown_Release(q);
}

static void marshal_client(void *p) {
    const char *t = (const char *)p;
    DWORD self = GetCurrentThreadId();
    IUnknown *u = 0;
    HRESULT hr = CoGetInterfaceAndReleaseStream(srv_stream, &IID_IUnknown_, (void **)&u);
    srv_stream = 0;
    head("marshal-unmarshal", t);
    hex((unsigned)hr);
    out(u == unk(&srv_obj) ? " direct" : u ? " proxy" : " null");
    out("\n");
    if (u) {
        IUnknown *q = 0;
        LONG qc = srv_obj.qi_calls;
        hr = IUnknown_QueryInterface(u, &IID_M9Probe, (void **)&q);
        head("marshal-proxy-qi-probe", t);
        hex((unsigned)hr);
        out(" server-qi=");
        dec(srv_obj.qi_calls - qc);
        out(" on=");
        out(srv_obj.qi_calls != qc ? ((DWORD)srv_obj.qi_tid == srv_tid ? "server" : (DWORD)srv_obj.qi_tid == self ? "self" : "other") : "none");
        out("\n");
        if (q)
            IUnknown_Release(q);
        q = 0;
        qc = srv_obj.qi_calls;
        hr = IUnknown_QueryInterface(u, &IID_IUnknown_, (void **)&q);
        obs_hr_s("marshal-proxy-qi-unknown", t, hr, q == u ? "same" : q ? "other" : "null");
        obs("marshal-proxy-qi-unknown-server-calls", t, srv_obj.qi_calls - qc);
        if (q)
            IUnknown_Release(q);
        q = 0;
        qc = srv_obj.qi_calls;
        hr = IUnknown_QueryInterface(u, &IID_IDropTarget_, (void **)&q);
        head("marshal-proxy-qi-droptarget", t);
        hex((unsigned)hr);
        out(" server-qi=");
        dec(srv_obj.qi_calls - qc);
        out(" caller-tid=");
        out(srv_obj.qi_calls != qc ? (srv_obj.caller_tid == self ? "self" : srv_obj.caller_tid ? "other" : "zero") : "none");
        out(" caller-hr=");
        hex((unsigned)srv_obj.caller_hr);
        out("\n");
        if (q)
            IUnknown_Release(q);
        q = 0;
        hr = IUnknown_QueryInterface(u, &IID_IMarshal_, (void **)&q);
        obs_hr("marshal-proxy-qi-imarshal", t, hr);
        if (q)
            IUnknown_Release(q);
        q = 0;
        hr = IUnknown_QueryInterface(u, &IID_IClientSecurity_, (void **)&q);
        obs_hr("marshal-proxy-qi-clientsecurity", t, hr);
        if (q)
            IUnknown_Release(q);
        q = 0;
        __try {
            hr = IUnknown_QueryInterface(u, &IID_M9Raise, (void **)&q);
            obs_hr("marshal-proxy-qi-raise", t, hr);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("marshal-proxy-qi-raise-exception", t, GetExceptionCode());
        }
        // The server still answers.
        q = 0;
        hr = IUnknown_QueryInterface(u, &IID_IDropTarget_, (void **)&q);
        obs_hr("marshal-proxy-after-raise", t, hr);
        if (q)
            IUnknown_Release(q);
        // Blankets.
        DWORD authn = 0xAA, authz = 0xAA, level = 0xAA, imp = 0xAA, caps = 0xAA;
        hr = CoQueryProxyBlanket(u, &authn, &authz, 0, &level, &imp, 0, &caps);
        head("marshal-query-blanket", t);
        hex((unsigned)hr);
        out(" authn=");
        dec((int)authn);
        out(" authz=");
        dec((int)authz);
        out(" level=");
        dec((int)level);
        out(" imp=");
        dec((int)imp);
        out(" caps=");
        dec((int)caps);
        out("\n");
        obs_hr("marshal-set-blanket", t, CoSetProxyBlanket(u, RPC_C_AUTHN_DEFAULT, RPC_C_AUTHZ_DEFAULT, 0, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE, 0, EOAC_DEFAULT));
        lobj plain;
        lobj_init(&plain);
        obs_hr("marshal-query-blanket-plain", t, CoQueryProxyBlanket(unk(&plain), &authn, 0, 0, 0, 0, 0, 0));
        obs_hr("marshal-set-blanket-plain", t, CoSetProxyBlanket(unk(&plain), RPC_C_AUTHN_DEFAULT, RPC_C_AUTHZ_DEFAULT, 0, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE, 0, EOAC_DEFAULT));
        // A proxy used from another apartment.
        wrong_apt_proxy = u;
        run_on(STA, wrong_apartment, 0);
        // Disconnection on the server.
        srv_do(1);
        q = 0;
        hr = IUnknown_QueryInterface(u, &IID_IDropTarget_, (void **)&q);
        obs_hr("marshal-after-disconnect-qi", t, hr);
        if (q)
            IUnknown_Release(q);
        // An IID never asked (run r3: a cached answer succeeded).
        q = 0;
        hr = IUnknown_QueryInterface(u, &IID_IRunnableObject_, (void **)&q);
        obs_hr("marshal-after-disconnect-qi-new", t, hr);
        if (q)
            IUnknown_Release(q);
        obs("marshal-proxy-release", t, IUnknown_Release(u));
    }
    // The custom interface: no proxy/stub.
    obs_hr("marshal-probe-stream-hr", t, srv_hr_probe);
    if (srv_stream_probe) {
        u = 0;
        hr = CoGetInterfaceAndReleaseStream(srv_stream_probe, &IID_M9Probe, (void **)&u);
        obs_hr_s("marshal-probe-unmarshal", t, hr, u ? "set" : "null");
        if (u)
            IUnknown_Release(u);
    }
    // IStream.
    obs_hr("marshal-istream-stream-hr", t, srv_hr_istream);
    if (srv_stream_istream) {
        IStream *s = 0;
        hr = CoGetInterfaceAndReleaseStream(srv_stream_istream, &IID_IStream_, (void **)&s);
        obs_hr("marshal-istream-unmarshal", t, hr);
        if (s) {
            LARGE_INTEGER z;
            z.QuadPart = 0;
            ULARGE_INTEGER pos;
            pos.QuadPart = 99;
            hr = IStream_Seek(s, z, STREAM_SEEK_SET, &pos);
            obs_hr_n("marshal-istream-seek", t, hr, (long long)pos.QuadPart);
            char b[8];
            zero(b, sizeof b);
            ULONG got = 0;
            hr = IStream_Read(s, b, 8, &got);
            head("marshal-istream-read", t);
            hex((unsigned)hr);
            out(" ");
            dec(got);
            out(" ");
            out_n(b, got);
            out("\n");
            ULONG wr = 0;
            hr = IStream_Write(s, "!!", 2, &wr);
            obs_hr_n("marshal-istream-write", t, hr, wr);
            STATSTG ss;
            zero(&ss, sizeof ss);
            hr = IStream_Stat(s, &ss, STATFLAG_NONAME);
            obs_hr_n("marshal-istream-stat", t, hr, (long long)ss.cbSize.QuadPart);
            IStream *cl = 0;
            hr = IStream_Clone(s, &cl);
            obs_hr_s("marshal-istream-clone", t, hr, cl ? "set" : "null");
            if (cl)
                IStream_Release(cl);
            obs("marshal-istream-release", t, IStream_Release(s));
        }
    }
    // IClassFactory.
    obs_hr("marshal-factory-stream-hr", t, srv_hr_factory);
    if (srv_stream_factory) {
        IClassFactory *f = 0;
        hr = CoGetInterfaceAndReleaseStream(srv_stream_factory, &IID_IClassFactory_, (void **)&f);
        obs_hr("marshal-factory-unmarshal", t, hr);
        if (f) {
            struct m9_state *s = st();
            LONG ci = s ? s->ci_calls : 0;
            IUnknown *o = 0;
            hr = IClassFactory_CreateInstance(f, 0, &IID_IUnknown_, (void **)&o);
            s = st();
            head("marshal-factory-create", t);
            hex((unsigned)hr);
            if (s) {
                out(" ci=");
                dec(s->ci_calls - ci);
                out(" on=");
                out((DWORD)s->ci_tid == srv_tid ? "server" : (DWORD)s->ci_tid == self ? "self" : "other");
                out(o == s->last_obj ? " direct" : o ? " proxy" : " null");
            }
            out("\n");
            if (o)
                IUnknown_Release(o);
            o = 0;
            hr = IClassFactory_CreateInstance(f, 0, &IID_M9Probe, (void **)&o);
            obs_hr("marshal-factory-create-probe", t, hr);
            if (o)
                IUnknown_Release(o);
            obs_hr("marshal-factory-lock", t, IClassFactory_LockServer(f, TRUE));
            IClassFactory_LockServer(f, FALSE);
            IClassFactory_Release(f);
        }
    }
    // The free-threaded marshaler and IAgileObject.
    obs_hr("marshal-ftm-stream-hr", t, srv_hr_ftm);
    if (srv_stream_ftm) {
        IUnknown *o = 0;
        hr = CoGetInterfaceAndReleaseStream(srv_stream_ftm, &IID_IUnknown_, (void **)&o);
        obs_hr_s("marshal-ftm-unmarshal", t, hr, o == srv_ftm_obj ? "direct" : o ? "proxy" : "null");
        if (o)
            IUnknown_Release(o);
    }
    obs_hr("marshal-agile-stream-hr", t, srv_hr_agile);
    if (srv_stream_agile) {
        IUnknown *o = 0;
        hr = CoGetInterfaceAndReleaseStream(srv_stream_agile, &IID_IUnknown_, (void **)&o);
        obs_hr_s("marshal-agile-unmarshal", t, hr, o == srv_agile_obj ? "direct" : o ? "proxy" : "null");
        if (o)
            IUnknown_Release(o);
    }
    // Table-strong data: unmarshal twice.
    if (srv_stream_table) {
        for (int i = 0; i < 2; i++) {
            LARGE_INTEGER z;
            z.QuadPart = 0;
            IStream_Seek(srv_stream_table, z, STREAM_SEEK_SET, 0);
            IUnknown *o = 0;
            hr = CoUnmarshalInterface(srv_stream_table, &IID_IUnknown_, (void **)&o);
            obs_hr_s("marshal-table-unmarshal", i ? "2" : "1", hr, o == unk(&srv_obj) ? "direct" : o ? "proxy" : "null");
            if (o)
                IUnknown_Release(o);
        }
    }
}

static void marshal_local(void *p) {
    (void)p;
    lobj o;
    lobj_init(&o);
    IStream *s = 0;
    CreateStreamOnHGlobal(0, TRUE, &s);
    static const struct {
        const char *n;
        DWORD ctx, flags;
    } forms[] = {{"inproc-normal", MSHCTX_INPROC, MSHLFLAGS_NORMAL},
                 {"inproc-tablestrong", MSHCTX_INPROC, MSHLFLAGS_TABLESTRONG},
                 {"inproc-tableweak", MSHCTX_INPROC, MSHLFLAGS_TABLEWEAK},
                 {"inproc-noping", MSHCTX_INPROC, MSHLFLAGS_NOPING},
                 {"local-normal", MSHCTX_LOCAL, MSHLFLAGS_NORMAL},
                 {"nosharedmem-normal", MSHCTX_NOSHAREDMEM, MSHLFLAGS_NORMAL},
                 {"differentmachine-normal", MSHCTX_DIFFERENTMACHINE, MSHLFLAGS_NORMAL},
                 {"bad-ctx", 0x77, MSHLFLAGS_NORMAL},
                 {"bad-flags", MSHCTX_INPROC, 0x100},
                 {0, 0, 0}};
    for (int i = 0; forms[i].n && s; i++) {
        LARGE_INTEGER z;
        z.QuadPart = 0;
        ULARGE_INTEGER zero_size;
        zero_size.QuadPart = 0;
        IStream_SetSize(s, zero_size);
        IStream_Seek(s, z, STREAM_SEEK_SET, 0);
        HRESULT hr = CoMarshalInterface(s, &IID_IUnknown_, unk(&o), forms[i].ctx, 0, forms[i].flags);
        obs_hr("marshal-form", forms[i].n, hr);
        if (FAILED(hr))
            continue;
        obs_stream_head(forms[i].n, s);
        // The same apartment unmarshals the object itself.
        IUnknown *u = 0;
        hr = CoUnmarshalInterface(s, &IID_IUnknown_, (void **)&u);
        obs_hr_s("marshal-form-unmarshal", forms[i].n, hr, u == unk(&o) ? "direct" : u ? "proxy" : "null");
        if (u)
            IUnknown_Release(u);
        if (forms[i].flags != MSHLFLAGS_NORMAL) {
            IStream_Seek(s, z, STREAM_SEEK_SET, 0);
            obs_hr("marshal-form-release", forms[i].n, CoReleaseMarshalData(s));
        }
    }
    LONG before = o.refs;
    LARGE_INTEGER z;
    z.QuadPart = 0;
    ULARGE_INTEGER zs;
    zs.QuadPart = 0;
    if (s) {
        IStream_SetSize(s, zs);
        IStream_Seek(s, z, STREAM_SEEK_SET, 0);
        CoMarshalInterface(s, &IID_IUnknown_, unk(&o), MSHCTX_INPROC, 0, MSHLFLAGS_NORMAL);
        obs("marshal-normal-holds-refs", "", o.refs - before);
        IStream_Seek(s, z, STREAM_SEEK_SET, 0);
        obs_hr("marshal-release-normal", "", CoReleaseMarshalData(s));
        obs("marshal-normal-after-release", "", o.refs - before);
        IStream_Seek(s, z, STREAM_SEEK_SET, 0);
        obs_hr("marshal-release-again", "", CoReleaseMarshalData(s));
        IStream_SetSize(s, zs);
        IStream_Write(s, "garbage-garbage-garbage-garbage-garbage", 40, 0);
        IStream_Seek(s, z, STREAM_SEEK_SET, 0);
        IUnknown *u = 0;
        obs_hr("marshal-unmarshal-garbage", "", CoUnmarshalInterface(s, &IID_IUnknown_, (void **)&u));
        IStream_SetSize(s, zs);
        IStream_Seek(s, z, STREAM_SEEK_SET, 0);
        obs_hr("marshal-unmarshal-empty", "", CoUnmarshalInterface(s, &IID_IUnknown_, (void **)&u));
        obs_hr("marshal-null-stream", "", CoMarshalInterface(0, &IID_IUnknown_, unk(&o), MSHCTX_INPROC, 0, MSHLFLAGS_NORMAL));
        obs_hr("marshal-null-object", "", CoMarshalInterface(s, &IID_IUnknown_, 0, MSHCTX_INPROC, 0, MSHLFLAGS_NORMAL));
        IStream_Release(s);
    }
    IStream *t = 0;
    obs_hr("marshal-thread-stream-null-object", "", CoMarshalInterThreadInterfaceInStream(&IID_IUnknown_, 0, &t));
    obs_hr("marshal-disconnect-unmarshaled", "", CoDisconnectObject(unk(&o), 0));
    obs_hr("marshal-disconnect-null", "", CoDisconnectObject(0, 0));
}

static void marshal_uninit(void *p) {
    (void)p;
    lobj o;
    lobj_init(&o);
    IStream *t = 0;
    obs_hr("marshal-uninit-thread-stream", "", CoMarshalInterThreadInterfaceInStream(&IID_IUnknown_, unk(&o), &t));
    if (t)
        IStream_Release(t);
}

// An MTA object called from an STA proxy.
static IStream *mta_stream;
static lobj mta_obj;
static DWORD mta_tid;
static void mta_to_sta(void *p) {
    (void)p;
    IUnknown *u = 0;
    HRESULT hr = CoGetInterfaceAndReleaseStream(mta_stream, &IID_IUnknown_, (void **)&u);
    obs_hr_s("marshal-mta-to-sta-unmarshal", "", hr, u == unk(&mta_obj) ? "direct" : u ? "proxy" : "null");
    if (u) {
        IUnknown *q = 0;
        LONG qc = mta_obj.qi_calls;
        hr = IUnknown_QueryInterface(u, &IID_IDropTarget_, (void **)&q);
        head("marshal-mta-to-sta-qi", "");
        hex((unsigned)hr);
        out(" on=");
        out(mta_obj.qi_calls == qc ? "none" : (DWORD)mta_obj.qi_tid == GetCurrentThreadId() ? "self" : (DWORD)mta_obj.qi_tid == mta_tid ? "creator" : "other-mta");
        out("\n");
        if (q)
            IUnknown_Release(q);
        IUnknown_Release(u);
    }
}

static void mta_side(void *p) {
    (void)p;
    mta_tid = GetCurrentThreadId();
    lobj_init(&mta_obj);
    obs_hr("marshal-mta-stream", "", CoMarshalInterThreadInterfaceInStream(&IID_IUnknown_, unk(&mta_obj), &mta_stream));
    run_on(STA, mta_to_sta, 0);
}

static void family_marshal(void) {
    srv_ready = CreateEventW(0, FALSE, FALSE, 0);
    srv_quit = CreateEventW(0, FALSE, FALSE, 0);
    srv_call = CreateEventW(0, FALSE, FALSE, 0);
    srv_done = CreateEventW(0, FALSE, FALSE, 0);
    HANDLE th = CreateThread(0, 0, srv_main, 0, 0, 0);
    if (WaitForSingleObject(srv_ready, 10000) != WAIT_OBJECT_0) {
        obs_s("marshal-server", "", "not-ready");
        return;
    }
    obs_hr("marshal-stream-unknown", "", srv_hr_unk);
    run_on(MTA, marshal_client, (void *)"mta");
    SetEvent(srv_quit);
    WaitForSingleObject(th, 10000);
    CloseHandle(th);
    run_on(STA, marshal_local, 0);
    run_on(0, marshal_uninit, 0);
    run_on(MTA, mta_side, 0);
    // A proxy whose server apartment ended.
    srv_ready = CreateEventW(0, FALSE, FALSE, 0);
    th = CreateThread(0, 0, srv_main, 0, 0, 0);
    if (WaitForSingleObject(srv_ready, 10000) == WAIT_OBJECT_0) {
        IUnknown *u = 0;
        CoInitializeEx(0, COINIT_MULTITHREADED);
        CoGetInterfaceAndReleaseStream(srv_stream, &IID_IUnknown_, (void **)&u);
        SetEvent(srv_quit);
        WaitForSingleObject(th, 10000);
        if (u) {
            IUnknown *q = 0;
            obs_hr("marshal-server-gone-qi", "", IUnknown_QueryInterface(u, &IID_IDropTarget_, (void **)&q));
            obs("marshal-server-gone-release", "", IUnknown_Release(u));
        }
        CoUninitialize();
    }
    CloseHandle(th);
}

// ------------------------------------------------------------ wait

static LONG apc_runs;
static void CALLBACK count_apc(ULONG_PTR p) {
    (void)p;
    apc_runs++;
}

static void waits(void *p) {
    const char *t = (const char *)p;
    char tag[64];
    HANDLE on = CreateEventW(0, TRUE, TRUE, 0);
    HANDLE off = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE both[2] = {off, on};
    DWORD idx;
#define W(name, call)                                                                                                  \
    do {                                                                                                               \
        int n_ = 0;                                                                                                    \
        for (const char *a = t; *a; a++)                                                                               \
            tag[n_++] = *a;                                                                                            \
        tag[n_++] = '-';                                                                                               \
        for (const char *a = name; *a; a++)                                                                            \
            tag[n_++] = *a;                                                                                            \
        tag[n_] = 0;                                                                                                   \
        idx = 0xAAAA;                                                                                                  \
        HRESULT hr_;                                                                                                   \
        __try {                                                                                                        \
            hr_ = call;                                                                                                \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            obs_hex("wait-exception", tag, GetExceptionCode());                                                        \
            break;                                                                                                     \
        }                                                                                                              \
        head("wait", tag);                                                                                             \
        hex((unsigned)hr_);                                                                                            \
        out(" index=");                                                                                                \
        if (idx == 0xAAAA)                                                                                             \
            out("untouched");                                                                                          \
        else                                                                                                           \
            hex(idx);                                                                                                  \
        out("\n");                                                                                                     \
    } while (0)
    W("signaled", CoWaitForMultipleHandles(0, 0, 1, &on, &idx));
    W("second", CoWaitForMultipleHandles(0, 0, 2, both, &idx));
    W("timeout", CoWaitForMultipleHandles(0, 10, 1, &off, &idx));
    W("waitall-one", CoWaitForMultipleHandles(COWAIT_WAITALL, 10, 2, both, &idx));
    SetEvent(off);
    W("waitall-both", CoWaitForMultipleHandles(COWAIT_WAITALL, 10, 2, both, &idx));
    ResetEvent(off);
    W("count-0", CoWaitForMultipleHandles(0, 0, 0, &on, &idx));
    W("null-handles", CoWaitForMultipleHandles(0, 0, 1, 0, &idx));
    W("null-index", CoWaitForMultipleHandles(0, 0, 1, &on, 0));
    W("bad-flags", CoWaitForMultipleHandles(0x80000000, 0, 1, &on, &idx));
    HANDLE bad = (HANDLE)(ULONG_PTR)0x1234;
    W("bad-handle", CoWaitForMultipleHandles(0, 0, 1, &bad, &idx));
    static HANDLE many[70];
    for (int i = 0; i < 70; i++)
        many[i] = on;
    W("count-56", CoWaitForMultipleHandles(0, 0, 56, many, &idx));
    W("count-63", CoWaitForMultipleHandles(0, 0, 63, many, &idx));
    W("count-64", CoWaitForMultipleHandles(0, 0, 64, many, &idx));
    W("count-65", CoWaitForMultipleHandles(0, 0, 65, many, &idx));
    HANDLE mx = CreateMutexW(0, FALSE, 0);
    W("mutex", CoWaitForMultipleHandles(0, 0, 1, &mx, &idx));
    ReleaseMutex(mx);
    apc_runs = 0;
    QueueUserAPC(count_apc, GetCurrentThread(), 0);
    W("apc-not-alertable", CoWaitForMultipleHandles(0, 10, 1, &off, &idx));
    obs("wait-apc-runs-not-alertable", t, apc_runs);
    W("apc-alertable", CoWaitForMultipleHandles(COWAIT_ALERTABLE, 10, 1, &off, &idx));
    obs("wait-apc-runs-alertable", t, apc_runs);
    W("objects-signaled", CoWaitForMultipleObjects(CWMO_DEFAULT, 0, 1, &on, &idx));
    W("objects-timeout", CoWaitForMultipleObjects(CWMO_DEFAULT, 10, 1, &off, &idx));
    W("objects-dispatch-calls", CoWaitForMultipleObjects(CWMO_DISPATCH_CALLS, 0, 1, &on, &idx));
    W("objects-dispatch-window", CoWaitForMultipleObjects(CWMO_DISPATCH_WINDOW_MESSAGES, 0, 1, &on, &idx));
    W("objects-bad-flags", CoWaitForMultipleObjects(0x100, 0, 1, &on, &idx));
    W("objects-count-0", CoWaitForMultipleObjects(CWMO_DEFAULT, 0, 0, &on, &idx));
    W("objects-null-index", CoWaitForMultipleObjects(CWMO_DEFAULT, 0, 1, &on, 0));
    W("objects-count-64", CoWaitForMultipleObjects(CWMO_DEFAULT, 0, 64, many, &idx));
#undef W
    CloseHandle(on);
    CloseHandle(off);
    CloseHandle(mx);
}

// A posted thread message during a wait: dispatched, kept or removed?
// Each case on its own thread, at most 5 s (run r3: in an STA, the
// COWAIT_INPUTAVAILABLE case did not return).
typedef struct {
    const char *apt;
    const char *name;
    DWORD flags;
    int quit;
} posted_case;

static void posted_run(void *p) {
    posted_case *c = (posted_case *)p;
    char tag[64];
    int n = 0;
    for (const char *a = c->apt; *a; a++)
        tag[n++] = *a;
    tag[n++] = '-';
    for (const char *a = c->name; *a; a++)
        tag[n++] = *a;
    tag[n] = 0;
    HANDLE off = CreateEventW(0, TRUE, FALSE, 0);
    MSG msg;
    PeekMessageW(&msg, 0, 0, 0, PM_NOREMOVE); // make the queue
    if (c->quit)
        PostQuitMessage(3);
    else
        PostThreadMessageW(GetCurrentThreadId(), WM_USER + 7, 0, 0);
    DWORD idx = 0xAAAA;
    HRESULT hr = CoWaitForMultipleHandles(c->flags, 10, 1, &off, &idx);
    head("wait-posted", tag);
    hex((unsigned)hr);
    out(" index=");
    if (idx == 0xAAAA)
        out("untouched");
    else
        hex(idx);
    UINT m = c->quit ? WM_QUIT : WM_USER + 7;
    out(" still-queued=");
    out(yn(PeekMessageW(&msg, 0, m, m, PM_REMOVE)));
    out("\n");
    CloseHandle(off);
}

static void posted_cases(int init, const char *apt) {
    static const struct {
        const char *n;
        DWORD flags;
        int quit;
    } cs[] = {{"default", 0, 0},
              {"dispatch-calls", COWAIT_DISPATCH_CALLS, 0},
              {"dispatch-window", COWAIT_DISPATCH_WINDOW_MESSAGES, 0},
              {"inputavailable", COWAIT_INPUTAVAILABLE, 0},
              {"quit", 0, 1},
              {"quit-dispatch-window", COWAIT_DISPATCH_WINDOW_MESSAGES, 1},
              {0, 0, 0}};
    static posted_case pc[8];
    for (int i = 0; cs[i].n; i++) {
        pc[i].apt = apt;
        pc[i].name = cs[i].n;
        pc[i].flags = cs[i].flags;
        pc[i].quit = cs[i].quit;
        job *j = (job *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof(job));
        j->fn = posted_run;
        j->arg = &pc[i];
        j->init = init != 0;
        j->model = init ? (DWORD)(init - 1) : 0;
        HANDLE h = start(j);
        if (h && WaitForSingleObject(h, 5000) != WAIT_OBJECT_0) {
            head("wait-posted-hung", apt);
            out(cs[i].n);
            out("\n");
        }
        if (h)
            CloseHandle(h);
    }
}

static void family_wait(void) {
    run_on(0, waits, (void *)"uninit");
    run_on(MTA, waits, (void *)"mta");
    run_on(STA, waits, (void *)"sta");
    // The fixture (m9_com.c) runs the probe without them: posted thread
    // messages are Task 23's.
    if (fixture_mode)
        return;
    posted_cases(0, "uninit");
    posted_cases(MTA, "mta");
    posted_cases(STA, "sta");
}

// ------------------------------------------------------------ bstr

static void obs_bstr(const char *a, const char *b, BSTR s) {
    head(a, b);
    if (!s) {
        out("null\n");
        return;
    }
    out("len=");
    dec(SysStringLen(s));
    out(" bytes=");
    dec(SysStringByteLen(s));
    out(" prefix=");
    dec(((DWORD *)s)[-1]);
    out(" align=");
    dec((long long)((ULONG_PTR)s & 15));
    out(" data=");
    put_bytes((const unsigned char *)s, SysStringByteLen(s) + 2);
    out("\n");
}

static void family_bstr(void) {
    BSTR b = SysAllocString(L"hello");
    obs_bstr("bstr-alloc", "", b);
    obs_bstr("bstr-alloc-null", "", SysAllocString(0));
    BSTR e = SysAllocString(L"");
    obs_bstr("bstr-alloc-empty", "", e);
    SysFreeString(e);
    BSTR l = SysAllocStringLen(L"abcdef", 3);
    obs_bstr("bstr-alloclen", "", l);
    BSTR u = SysAllocStringLen(0, 4);
    head("bstr-alloclen-null", "");
    out(u ? "set" : "null");
    if (u) {
        out(" len=");
        dec(SysStringLen(u));
        out(" terminator=");
        dec(u[4]);
    }
    out("\n");
    BSTR y = SysAllocStringByteLen("abc", 3);
    obs_bstr("bstr-alloc-bytes-odd", "", y);
    if (y) {
        head("bstr-alloc-bytes-odd-tail", "");
        put_hexbytes((const unsigned char *)y, 6);
        out("\n");
    }
    BSTR y0 = SysAllocStringByteLen(0, 5);
    head("bstr-alloc-bytes-null", "");
    out(y0 ? "set" : "null");
    if (y0) {
        out(" bytes=");
        dec(SysStringByteLen(y0));
        out(" tail=");
        put_hexbytes((const unsigned char *)y0 + 5, 3);
    }
    out("\n");
    static const struct {
        const char *n;
        int bytes;
        UINT len;
    } huge[] = {{"alloclen-huge", 0, 0x7FFFFFFF}, {"alloclen-limit", 0, 0x7FFFFFF0}, {"allocbytes-huge", 1, 0xFFFFFFFF},
                {"allocbytes-limit", 1, 0xFFFFFFF0}, {"allocbytes-2g", 1, 0x80000000}, {0, 0, 0}};
    for (int i = 0; huge[i].n; i++) {
        __try {
            BSTR h = huge[i].bytes ? SysAllocStringByteLen(0, huge[i].len) : SysAllocStringLen(0, huge[i].len);
            obs_s("bstr", huge[i].n, h ? "set" : "null");
            SysFreeString(h);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("bstr-exception", huge[i].n, GetExceptionCode());
        }
    }
    obs("bstr-len-null", "", SysStringLen(0));
    obs("bstr-bytelen-null", "", SysStringByteLen(0));
    BSTR old = b;
    INT r = SysReAllocString(&b, L"a much longer string than before");
    obs("bstr-realloc", "", r);
    obs_bstr("bstr-realloc-value", "", b);
    obs_s("bstr-realloc-moved", "", b == old ? "same" : "moved");
    r = SysReAllocString(&b, 0);
    obs("bstr-realloc-null-source", "", r);
    obs_bstr("bstr-realloc-null-source-value", "", b);
    r = SysReAllocStringLen(&l, 0, 6);
    obs("bstr-realloclen-null-source", "", r);
    if (l) {
        head("bstr-realloclen-null-source-head", "");
        put_hexbytes((const unsigned char *)l, 6);
        out(" len=");
        dec(SysStringLen(l));
        out(" terminator=");
        dec(l[6]);
        out("\n");
    }
    BSTR self = SysAllocString(L"abcdef");
    r = SysReAllocString(&self, self + 2);
    obs("bstr-realloc-overlap", "", r);
    obs_bstr("bstr-realloc-overlap-value", "", self);
    __try {
        obs("bstr-realloc-null-ptr", "", SysReAllocString(0, L"x"));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("bstr-realloc-null-ptr-exception", "", GetExceptionCode());
    }
    BSTR n = 0;
    r = SysReAllocString(&n, L"from null");
    obs("bstr-realloc-from-null", "", r);
    obs_bstr("bstr-realloc-from-null-value", "", n);
    SysFreeString(n);
    SysFreeString(0);
    // The cache: free, then allocate the same size.
    BSTR c1 = SysAllocString(L"cache-test");
    BSTR p1 = c1;
    SysFreeString(c1);
    BSTR c2 = SysAllocString(L"cache-TEST");
    obs_s("bstr-cache-reuse", "", c2 == p1 ? "same" : "other");
    SysFreeString(c2);
    // Embedded NULs.
    BSTR z = SysAllocStringLen(L"a\0b", 3);
    obs_bstr("bstr-embedded-nul", "", z);
    SysFreeString(z);
    SysFreeString(b);
    SysFreeString(l);
    SysFreeString(u);
    SysFreeString(y);
    SysFreeString(y0);
    SysFreeString(self);
    // Add/release references (newer exports).
    HMODULE oa = GetModuleHandleW(L"oleaut32.dll");
    obs_s("bstr-addref-export", "", yn(oa && GetProcAddress(oa, "SysAddRefString")));
}

// ------------------------------------------------------------ variant

static void put_variant(const VARIANT *v) {
    out("vt=");
    hex(V_VT(v));
    out(" ");
    switch (V_VT(v)) {
    case VT_BSTR:
        if (V_BSTR(v))
            put_name(V_BSTR(v), SysStringLen(V_BSTR(v)));
        else
            out("(null)");
        break;
    case VT_EMPTY:
    case VT_NULL:
        out("-");
        break;
    default:
        put_hexbytes((const unsigned char *)&v->llVal, 8);
    }
}

static void obs_variant(const char *a, const char *b, HRESULT hr, const VARIANT *v) {
    head(a, b);
    hex((unsigned)hr);
    out(" ");
    put_variant(v);
    out("\n");
}

typedef struct {
    const char *n;
    VARTYPE vt;
    long long i;
    double d;
    const WCHAR *s;
} vsrc;

static void make(VARIANT *v, const vsrc *s) {
    VariantInit(v);
    V_VT(v) = s->vt;
    switch (s->vt) {
    case VT_R4:
        V_R4(v) = (float)s->d;
        break;
    case VT_R8:
    case VT_DATE:
        V_R8(v) = s->d;
        break;
    case VT_BSTR:
        V_BSTR(v) = SysAllocString(s->s);
        break;
    case VT_CY:
        V_CY(v).int64 = s->i;
        break;
    default:
        v->llVal = s->i;
    }
}

static void family_variant(void) {
    VARIANT v, w;
    fill(&v, sizeof v, 0x5A);
    VariantInit(&v);
    head("variant-init", "");
    put_hexbytes((const unsigned char *)&v, sizeof v);
    out("\n");
    // Clear.
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocString(L"x");
    obs_variant("variant-clear-bstr", "", VariantClear(&v), &v);
    V_VT(&v) = 0x7F;
    obs_variant("variant-clear-bad", "", VariantClear(&v), &v);
    V_VT(&v) = 0xFFFF;
    obs_variant("variant-clear-ffff", "", VariantClear(&v), &v);
    V_VT(&v) = VT_I4 | VT_BYREF;
    LONG ref = 5;
    V_I4REF(&v) = &ref;
    obs_variant("variant-clear-byref", "", VariantClear(&v), &v);
    lobj o;
    lobj_init(&o);
    V_VT(&v) = VT_UNKNOWN;
    V_UNKNOWN(&v) = unk(&o);
    IUnknown_AddRef(unk(&o));
    obs_variant("variant-clear-unknown", "", VariantClear(&v), &v);
    obs("variant-clear-unknown-refs", "", o.refs);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = 0;
    obs_variant("variant-clear-null-bstr", "", VariantClear(&v), &v);
    V_VT(&v) = VT_ARRAY | VT_I4;
    V_ARRAY(&v) = SafeArrayCreateVector(VT_I4, 0, 3);
    obs_variant("variant-clear-array", "", VariantClear(&v), &v);
    V_VT(&v) = VT_I4;
    V_I4(&v) = 9;
    v.wReserved1 = 0x1111;
    obs_variant("variant-clear-i4", "", VariantClear(&v), &v);
    obs("variant-clear-reserved", "", v.wReserved1);
    __try {
        obs_hr("variant-clear-null", "", VariantClear(0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("variant-clear-null-exception", "", GetExceptionCode());
    }
    // Copy.
    VariantInit(&v);
    VariantInit(&w);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocString(L"copy");
    HRESULT hr = VariantCopy(&w, &v);
    obs_variant("variant-copy-bstr", "", hr, &w);
    obs_s("variant-copy-bstr-deep", "", V_BSTR(&w) != V_BSTR(&v) ? "yes" : "no");
    VariantClear(&w);
    hr = VariantCopy(&v, &v);
    obs_variant("variant-copy-self", "", hr, &v);
    VariantClear(&v);
    V_VT(&v) = VT_UNKNOWN;
    V_UNKNOWN(&v) = unk(&o);
    LONG r0 = o.refs;
    hr = VariantCopy(&w, &v);
    obs_hr_n("variant-copy-unknown", "", hr, o.refs - r0);
    VariantClear(&w);
    V_VT(&v) = 0x7F;
    hr = VariantCopy(&w, &v);
    obs_variant("variant-copy-bad", "", hr, &w);
    V_VT(&v) = VT_I4 | VT_BYREF;
    V_I4REF(&v) = &ref;
    hr = VariantCopy(&w, &v);
    obs_s("variant-copy-byref", "", V_VT(&w) == (VT_I4 | VT_BYREF) && V_I4REF(&w) == &ref ? "shallow" : "other");
    VariantInit(&w);
    hr = VariantCopyInd(&w, &v);
    obs_variant("variant-copyind-byref", "", hr, &w);
    BSTR bs = SysAllocString(L"byref");
    V_VT(&v) = VT_BSTR | VT_BYREF;
    V_BSTRREF(&v) = &bs;
    VariantInit(&w);
    hr = VariantCopyInd(&w, &v);
    obs_variant("variant-copyind-bstr", "", hr, &w);
    obs_s("variant-copyind-bstr-deep", "", V_VT(&w) == VT_BSTR && V_BSTR(&w) != bs ? "yes" : "no");
    VariantClear(&w);
    hr = VariantCopyInd(&v, &v);
    obs_variant("variant-copyind-self", "", hr, &v);
    VariantClear(&v);
    SysFreeString(bs);
    V_VT(&v) = VT_ARRAY | VT_I4;
    V_ARRAY(&v) = SafeArrayCreateVector(VT_I4, 0, 3);
    VariantInit(&w);
    hr = VariantCopy(&w, &v);
    obs_hr_s("variant-copy-array", "", hr, V_ARRAY(&w) && V_ARRAY(&w) != V_ARRAY(&v) ? "deep" : "shallow");
    VariantClear(&w);
    VariantClear(&v);
    // Destination holding a BSTR is cleared first.
    V_VT(&w) = VT_BSTR;
    V_BSTR(&w) = SysAllocString(L"old");
    V_VT(&v) = VT_I4;
    V_I4(&v) = 4;
    obs_variant("variant-copy-over-bstr", "", VariantCopy(&w, &v), &w);
    // ChangeType.
    static const vsrc srcs[] = {
        {"i2", VT_I2, -5, 0, 0},
        {"i4", VT_I4, 70000, 0, 0},
        {"i4-neg", VT_I4, -1, 0, 0},
        {"i8", VT_I8, 1LL << 40, 0, 0},
        {"ui1", VT_UI1, 200, 0, 0},
        {"ui4", VT_UI4, 0xFFFFFFFFLL, 0, 0},
        {"r4", VT_R4, 0, 1.5, 0},
        {"r8-2.5", VT_R8, 0, 2.5, 0},
        {"r8-3.5", VT_R8, 0, 3.5, 0},
        {"r8-neg-2.5", VT_R8, 0, -2.5, 0},
        {"r8-big", VT_R8, 0, 1e20, 0},
        {"r8-frac", VT_R8, 0, 0.1, 0},
        {"bool-true", VT_BOOL, -1, 0, 0},
        {"bool-false", VT_BOOL, 0, 0, 0},
        {"bstr-12", VT_BSTR, 0, 0, L"12"},
        {"bstr-spaces", VT_BSTR, 0, 0, L"  12  "},
        {"bstr-1.5", VT_BSTR, 0, 0, L"1.5"},
        {"bstr-1,5", VT_BSTR, 0, 0, L"1,5"},
        {"bstr-abc", VT_BSTR, 0, 0, L"abc"},
        {"bstr-empty", VT_BSTR, 0, 0, L""},
        {"bstr-true", VT_BSTR, 0, 0, L"True"},
        {"bstr-hash-true", VT_BSTR, 0, 0, L"#TRUE#"},
        {"bstr-1e3", VT_BSTR, 0, 0, L"1e3"},
        {"bstr-hex", VT_BSTR, 0, 0, L"&H10"},
        {"bstr-0x", VT_BSTR, 0, 0, L"0x10"},
        {"bstr-plus", VT_BSTR, 0, 0, L"+7"},
        {"bstr-neg", VT_BSTR, 0, 0, L"-3"},
        {"bstr-thousands", VT_BSTR, 0, 0, L"1,234"},
        {"bstr-big", VT_BSTR, 0, 0, L"99999999999"},
        {"empty", VT_EMPTY, 0, 0, 0},
        {"null", VT_NULL, 0, 0, 0},
        {"cy", VT_CY, 12345, 0, 0},
        {"date", VT_DATE, 0, 1.5, 0},
        {"error", VT_ERROR, (long long)0x80004005, 0, 0},
        {0, 0, 0, 0, 0}};
    static const struct {
        const char *n;
        VARTYPE vt;
    } dsts[] = {{"i2", VT_I2},     {"i4", VT_I4},     {"i8", VT_I8},     {"ui1", VT_UI1},     {"ui4", VT_UI4},
                {"r4", VT_R4},     {"r8", VT_R8},     {"bool", VT_BOOL}, {"bstr", VT_BSTR},   {"cy", VT_CY},
                {"date", VT_DATE}, {"empty", VT_EMPTY}, {"null", VT_NULL}, {"error", VT_ERROR}, {0, 0}};
    char tag[64];
    for (int i = 0; srcs[i].n; i++)
        for (int j = 0; dsts[j].n; j++) {
            make(&v, &srcs[i]);
            VariantInit(&w);
            hr = VariantChangeType(&w, &v, 0, dsts[j].vt);
            int n = 0;
            for (const char *a = srcs[i].n; *a; a++)
                tag[n++] = *a;
            tag[n++] = '-';
            tag[n++] = 't';
            tag[n++] = 'o';
            tag[n++] = '-';
            for (const char *a = dsts[j].n; *a; a++)
                tag[n++] = *a;
            tag[n] = 0;
            obs_variant("variant-change", tag, hr, &w);
            VariantClear(&w);
            VariantClear(&v);
        }
    // Flags and locales.
    static const struct {
        const char *n;
        int src;
        VARTYPE to;
        USHORT flags;
        LCID lcid;
    } ex[] = {{"alphabool", 12, VT_BSTR, VARIANT_ALPHABOOL, 0x409},
              {"localbool-de", 12, VT_BSTR, VARIANT_ALPHABOOL | VARIANT_LOCALBOOL, 0x407},
              {"r8-to-bstr-de", 7, VT_BSTR, 0, 0x407},
              {"r8-to-bstr-us", 7, VT_BSTR, 0, 0x409},
              {"bstr-1,5-to-r8-de", 17, VT_R8, 0, 0x407},
              {"bstr-1.5-to-r8-de", 16, VT_R8, 0, 0x407},
              {"bstr-1,5-to-r8-us", 17, VT_R8, 0, 0x409},
              {"bstr-thousands-to-i4-us", 27, VT_I4, 0, 0x409},
              {"date-to-bstr-us", 32, VT_BSTR, 0, 0x409},
              {"date-to-bstr-de", 32, VT_BSTR, 0, 0x407},
              {"cy-to-bstr-us", 31, VT_BSTR, 0, 0x409},
              {"r8-frac-to-bstr-us", 11, VT_BSTR, 0, 0x409},
              {"r4-to-bstr-us", 6, VT_BSTR, 0, 0x409},
              {"bstr-true-to-bool-nouser", 20, VT_BOOL, VARIANT_NOUSEROVERRIDE, 0x409},
              {"novalueprop", 1, VT_I2, VARIANT_NOVALUEPROP, 0x409},
              {"bad-flags", 1, VT_I2, 0x8000, 0x409},
              {0, 0, 0, 0, 0}};
    for (int i = 0; ex[i].n; i++) {
        make(&v, &srcs[ex[i].src]);
        VariantInit(&w);
        hr = VariantChangeTypeEx(&w, &v, ex[i].lcid, ex[i].flags, ex[i].to);
        obs_variant("variant-change-ex", ex[i].n, hr, &w);
        VariantClear(&w);
        VariantClear(&v);
    }
    // In place, bad target types, byref sources.
    make(&v, &srcs[1]);
    obs_variant("variant-change-in-place", "", VariantChangeType(&v, &v, 0, VT_BSTR), &v);
    VariantClear(&v);
    make(&v, &srcs[1]);
    VariantInit(&w);
    obs_variant("variant-change-to-bad", "", VariantChangeType(&w, &v, 0, 0x7F), &w);
    obs_variant("variant-change-to-byref", "", VariantChangeType(&w, &v, 0, VT_I4 | VT_BYREF), &w);
    obs_variant("variant-change-to-array", "", VariantChangeType(&w, &v, 0, VT_I4 | VT_ARRAY), &w);
    obs_variant("variant-change-to-unknown", "", VariantChangeType(&w, &v, 0, VT_UNKNOWN), &w);
    V_VT(&v) = VT_I4 | VT_BYREF;
    V_I4REF(&v) = &ref;
    obs_variant("variant-change-from-byref", "", VariantChangeType(&w, &v, 0, VT_BSTR), &w);
    VariantClear(&w);
    V_VT(&v) = VT_UNKNOWN;
    V_UNKNOWN(&v) = unk(&o);
    obs_variant("variant-change-unknown-to-i4", "", VariantChangeType(&w, &v, 0, VT_I4), &w);
    V_VT(&v) = 0x7F;
    obs_variant("variant-change-from-bad", "", VariantChangeType(&w, &v, 0, VT_I4), &w);
}

// ------------------------------------------------------------ safearray

static void obs_sa(const char *a, const char *b, SAFEARRAY *s) {
    head(a, b);
    if (!s) {
        out("null\n");
        return;
    }
    out("dims=");
    dec(s->cDims);
    out(" features=");
    hex(s->fFeatures);
    out(" elemsize=");
    dec(s->cbElements);
    out(" locks=");
    dec(s->cLocks);
    out(" data=");
    out(s->pvData ? "set" : "null");
    out(" bounds=");
    for (int i = 0; i < s->cDims; i++) {
        dec(s->rgsabound[i].lLbound);
        out(":");
        dec(s->rgsabound[i].cElements);
        out(" ");
    }
    if (s->fFeatures & FADF_HAVEVARTYPE) {
        out("vt-before=");
        dec(((DWORD *)s)[-1]);
    }
    out("\n");
}

static void family_safearray(void) {
    SAFEARRAY *a = SafeArrayCreateVector(VT_I4, 5, 4);
    obs_sa("safearray-vector-i4", "", a);
    LONG idx, val = 77, got = 0;
    for (idx = 4; idx <= 9; idx++) {
        HRESULT hr = SafeArrayPutElement(a, &idx, &val);
        char t[4] = {(char)('0' + idx), 0};
        obs_hr("safearray-put", t, hr);
        got = 0;
        hr = SafeArrayGetElement(a, &idx, &got);
        obs_hr_n("safearray-get", t, hr, got);
    }
    LONG lb = 99, ub = 99;
    obs_hr_n("safearray-lbound", "", SafeArrayGetLBound(a, 1, &lb), lb);
    obs_hr_n("safearray-ubound", "", SafeArrayGetUBound(a, 1, &ub), ub);
    obs_hr("safearray-lbound-dim0", "", SafeArrayGetLBound(a, 0, &lb));
    obs_hr("safearray-lbound-dim2", "", SafeArrayGetLBound(a, 2, &lb));
    obs("safearray-dim", "", SafeArrayGetDim(a));
    obs("safearray-elemsize", "", SafeArrayGetElemsize(a));
    VARTYPE vt = 0;
    obs_hr_n("safearray-vartype", "", SafeArrayGetVartype(a, &vt), vt);
    void *data = 0;
    obs_hr("safearray-access", "", SafeArrayAccessData(a, &data));
    obs_sa("safearray-accessed", "", a);
    obs_hr("safearray-destroy-locked", "", SafeArrayDestroy(a));
    obs_hr("safearray-unaccess", "", SafeArrayUnaccessData(a));
    obs_hr("safearray-unaccess-again", "", SafeArrayUnaccessData(a));
    obs_hr("safearray-lock", "", SafeArrayLock(a));
    obs_hr("safearray-unlock", "", SafeArrayUnlock(a));
    obs_hr("safearray-unlock-again", "", SafeArrayUnlock(a));
    SAFEARRAY *c = 0;
    obs_hr("safearray-copy", "", SafeArrayCopy(a, &c));
    obs_sa("safearray-copied", "", c);
    obs_hr("safearray-destroy", "", SafeArrayDestroy(a));
    SafeArrayDestroy(c);
    obs_hr("safearray-destroy-null", "", SafeArrayDestroy(0));
    // BSTR elements copy.
    a = SafeArrayCreateVector(VT_BSTR, 0, 2);
    obs_sa("safearray-vector-bstr", "", a);
    BSTR s = SysAllocString(L"elem");
    idx = 0;
    obs_hr("safearray-put-bstr", "", SafeArrayPutElement(a, &idx, s));
    BSTR g = 0;
    obs_hr("safearray-get-bstr", "", SafeArrayGetElement(a, &idx, &g));
    obs_s("safearray-bstr-copies", "", g && g != s && SysStringLen(g) == 4 ? "yes" : "no");
    SysFreeString(g);
    SysFreeString(s);
    SafeArrayDestroy(a);
    // Interface elements reference.
    lobj o;
    lobj_init(&o);
    a = SafeArrayCreateVector(VT_UNKNOWN, 0, 1);
    obs_sa("safearray-vector-unknown", "", a);
    idx = 0;
    LONG r0 = o.refs;
    obs_hr_n("safearray-put-unknown", "", SafeArrayPutElement(a, &idx, unk(&o)), o.refs - r0);
    SafeArrayDestroy(a);
    obs("safearray-destroy-unknown-refs", "", o.refs - r0);
    a = SafeArrayCreateVector(VT_VARIANT, 0, 1);
    obs_sa("safearray-vector-variant", "", a);
    SafeArrayDestroy(a);
    obs_sa("safearray-vector-empty", "", SafeArrayCreateVector(VT_EMPTY, 0, 1));
    obs_sa("safearray-vector-zero", "", SafeArrayCreateVector(VT_I4, 0, 0));
    obs_sa("safearray-vector-bad", "", SafeArrayCreateVector(0x7F, 0, 1));
    SAFEARRAYBOUND bounds[2] = {{2, 1}, {3, -1}};
    a = SafeArrayCreate(VT_I2, 2, bounds);
    obs_sa("safearray-create-2d", "", a);
    LONG ix[2] = {-1, 2};
    SHORT sv = 5;
    obs_hr("safearray-put-2d", "", SafeArrayPutElement(a, ix, &sv));
    ix[0] = 2;
    obs_hr("safearray-put-2d-bad", "", SafeArrayPutElement(a, ix, &sv));
    SafeArrayDestroy(a);
    obs_sa("safearray-create-0d", "", SafeArrayCreate(VT_I4, 0, bounds));
    __try {
        obs_hr("safearray-put-null", "", SafeArrayPutElement(0, &idx, &val));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("safearray-put-null-exception", "", GetExceptionCode());
    }
}

// ------------------------------------------------------------ errorinfo

static void errorinfo_other(void *p) {
    (void)p;
    IErrorInfo *e = (IErrorInfo *)1;
    obs_hr_s("errorinfo-other-thread", "", GetErrorInfo(0, &e), e == (IErrorInfo *)1 ? "untouched" : e ? "set" : "null");
    if (e && e != (IErrorInfo *)1)
        IErrorInfo_Release(e);
}

static void family_errorinfo(void) {
    IErrorInfo *e = (IErrorInfo *)1;
    obs_hr_s("errorinfo-none", "", GetErrorInfo(0, &e), e == (IErrorInfo *)1 ? "untouched" : e ? "set" : "null");
    ICreateErrorInfo *c = 0;
    obs_hr("errorinfo-create", "", CreateErrorInfo(&c));
    if (!c)
        return;
    ICreateErrorInfo_SetDescription(c, L"description");
    ICreateErrorInfo_SetSource(c, L"source");
    IErrorInfo *ei = 0;
    obs_hr("errorinfo-qi", "", ICreateErrorInfo_QueryInterface(c, &IID_IErrorInfo_, (void **)&ei));
    obs_hr("errorinfo-set-reserved", "", SetErrorInfo(1, ei));
    obs_hr("errorinfo-set", "", SetErrorInfo(0, ei));
    run_on(0, errorinfo_other, 0);
    e = 0;
    obs_hr_s("errorinfo-get", "", GetErrorInfo(0, &e), e == ei ? "same" : e ? "other" : "null");
    if (e) {
        BSTR d = 0;
        IErrorInfo_GetDescription(e, &d);
        obs_w("errorinfo-description", "", d);
        SysFreeString(d);
        IErrorInfo_Release(e);
    }
    e = (IErrorInfo *)1;
    obs_hr_s("errorinfo-get-again", "", GetErrorInfo(0, &e), e == (IErrorInfo *)1 ? "untouched" : e ? "set" : "null");
    obs_hr("errorinfo-get-reserved", "", GetErrorInfo(1, &e));
    obs_hr("errorinfo-set-null", "", SetErrorInfo(0, 0));
    __try {
        obs_hr("errorinfo-get-null", "", GetErrorInfo(0, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("errorinfo-get-null-exception", "", GetExceptionCode());
    }
    obs("errorinfo-release", "", IErrorInfo_Release(ei));
    obs("errorinfo-release-create", "", ICreateErrorInfo_Release(c));
    __try {
        obs_hr("errorinfo-create-null", "", CreateErrorInfo(0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("errorinfo-create-null-exception", "", GetExceptionCode());
    }
}

// ------------------------------------------------------------ stream

static void family_stream(void) {
    IStream *s = 0;
    obs_hr("stream-create", "", CreateStreamOnHGlobal(0, TRUE, &s));
    if (!s)
        return;
    ULONG n = 0;
    obs_hr_n("stream-write", "", IStream_Write(s, "0123456789", 10, &n), n);
    LARGE_INTEGER z;
    z.QuadPart = 0;
    ULARGE_INTEGER pos;
    obs_hr_n("stream-seek-cur", "", IStream_Seek(s, z, STREAM_SEEK_CUR, &pos), (long long)pos.QuadPart);
    LARGE_INTEGER off;
    off.QuadPart = -3;
    obs_hr_n("stream-seek-end-neg", "", IStream_Seek(s, off, STREAM_SEEK_END, &pos), (long long)pos.QuadPart);
    off.QuadPart = -100;
    pos.QuadPart = 99;
    obs_hr_n("stream-seek-before", "", IStream_Seek(s, off, STREAM_SEEK_SET, &pos), (long long)pos.QuadPart);
    off.QuadPart = 20;
    obs_hr_n("stream-seek-past", "", IStream_Seek(s, off, STREAM_SEEK_SET, &pos), (long long)pos.QuadPart);
    char b[16];
    zero(b, sizeof b);
    n = 99;
    obs_hr_n("stream-read-past", "", IStream_Read(s, b, 4, &n), n);
    obs_hr("stream-seek-bad-origin", "", IStream_Seek(s, z, 7, &pos));
    IStream_Seek(s, z, STREAM_SEEK_SET, 0);
    n = 0;
    obs_hr_n("stream-read", "", IStream_Read(s, b, 16, &n), n);
    STATSTG ss;
    zero(&ss, sizeof ss);
    HRESULT hr = IStream_Stat(s, &ss, STATFLAG_NONAME);
    head("stream-stat", "");
    hex((unsigned)hr);
    out(" type=");
    dec(ss.type);
    out(" size=");
    dec((long long)ss.cbSize.QuadPart);
    out(" mode=");
    hex(ss.grfMode);
    out(" locks=");
    hex(ss.grfLocksSupported);
    out(" name=");
    out(ss.pwcsName ? "set" : "null");
    out("\n");
    zero(&ss, sizeof ss);
    hr = IStream_Stat(s, &ss, STATFLAG_DEFAULT);
    obs_hr_s("stream-stat-default", "", hr, ss.pwcsName ? "name" : "noname");
    CoTaskMemFree(ss.pwcsName);
    obs_hr("stream-stat-bad-flag", "", IStream_Stat(s, &ss, 7));
    ULARGE_INTEGER sz;
    sz.QuadPart = 4;
    obs_hr("stream-setsize", "", IStream_SetSize(s, sz));
    IStream_Stat(s, &ss, STATFLAG_NONAME);
    obs("stream-setsize-size", "", (long long)ss.cbSize.QuadPart);
    IStream_Seek(s, z, STREAM_SEEK_CUR, &pos);
    obs("stream-setsize-pos", "", (long long)pos.QuadPart);
    IStream *cl = 0;
    obs_hr("stream-clone", "", IStream_Clone(s, &cl));
    if (cl) {
        IStream_Seek(cl, z, STREAM_SEEK_CUR, &pos);
        obs("stream-clone-pos", "", (long long)pos.QuadPart);
        IStream_Seek(cl, z, STREAM_SEEK_SET, 0);
        IStream_Write(cl, "AB", 2, 0);
        IStream_Seek(s, z, STREAM_SEEK_SET, 0);
        zero(b, sizeof b);
        IStream_Read(s, b, 4, &n);
        head("stream-clone-shares", "");
        out_n(b, n);
        out("\n");
        IStream_Release(cl);
    }
    obs_hr("stream-commit", "", IStream_Commit(s, 0));
    obs_hr("stream-revert", "", IStream_Revert(s));
    ULARGE_INTEGER lo, ll;
    lo.QuadPart = 0;
    ll.QuadPart = 1;
    obs_hr("stream-lock", "", IStream_LockRegion(s, lo, ll, LOCK_WRITE));
    obs_hr("stream-unlock", "", IStream_UnlockRegion(s, lo, ll, LOCK_WRITE));
    IStream *t = 0;
    CreateStreamOnHGlobal(0, TRUE, &t);
    ULARGE_INTEGER rd, wr;
    IStream_Seek(s, z, STREAM_SEEK_SET, 0);
    ll.QuadPart = 100;
    obs_hr("stream-copyto", "", IStream_CopyTo(s, t, ll, &rd, &wr));
    obs2("stream-copyto-counts", "", (long long)rd.QuadPart, (long long)wr.QuadPart);
    if (t)
        IStream_Release(t);
    HGLOBAL hg = 0;
    obs_hr("stream-gethglobal", "", GetHGlobalFromStream(s, &hg));
    obs("stream-hglobal-size", "", hg ? (long long)GlobalSize(hg) : -1);
    lobj o;
    lobj_init(&o);
    obs_hr("stream-gethglobal-foreign", "", GetHGlobalFromStream((IStream *)unk(&o), &hg));
    obs_hr("stream-gethglobal-null", "", GetHGlobalFromStream(0, &hg));
    obs("stream-release", "", IStream_Release(s));
    // On a caller's HGLOBAL, not freed at release.
    HGLOBAL mine = GlobalAlloc(GMEM_MOVEABLE, 7);
    s = 0;
    obs_hr("stream-create-on-hglobal", "", CreateStreamOnHGlobal(mine, FALSE, &s));
    if (s) {
        IStream_Stat(s, &ss, STATFLAG_NONAME);
        obs("stream-create-on-hglobal-size", "", (long long)ss.cbSize.QuadPart);
        IStream_Release(s);
    }
    obs("stream-hglobal-kept", "", (long long)GlobalSize(mine));
    GlobalFree(mine);
    __try {
        obs_hr("stream-create-null-out", "", CreateStreamOnHGlobal(0, TRUE, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("stream-create-null-out-exception", "", GetExceptionCode());
    }
    HGLOBAL fixed = GlobalAlloc(GMEM_FIXED, 4);
    s = 0;
    obs_hr("stream-create-on-fixed", "", CreateStreamOnHGlobal(fixed, TRUE, &s));
    if (s)
        IStream_Release(s);
}

// ------------------------------------------------------------ ole

static LRESULT CALLBACK wndproc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return DefWindowProcW(h, m, w, l);
}

static void ole_mta(void *p) {
    (void)p;
    obs_hr("ole-initialize-in-mta", "", OleInitialize(0));
}

static void ole_coinit(void *p) {
    (void)p;
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = wndproc;
    wc.lpszClassName = L"m9_com_probe_win2";
    RegisterClassExW(&wc);
    HWND h = CreateWindowExW(0, L"m9_com_probe_win2", L"", 0, 0, 0, 10, 10, 0, 0, 0, 0);
    lobj o;
    lobj_init(&o);
    obs_hr("ole-register-drag-coinit-only", "", RegisterDragDrop(h, (IDropTarget *)&o.drop));
    RevokeDragDrop(h);
    DestroyWindow(h);
}

static void family_ole(void) {
    obs_hr("ole-initialize", "", OleInitialize(0));
    apt("ole-initialize-type", "");
    obs_hr("ole-initialize-again", "", OleInitialize(0));
    obs_hr("ole-coinit-after", "", CoInitializeEx(0, COINIT_APARTMENTTHREADED));
    CoUninitialize();
    obs_hr("ole-initialize-reserved", "", OleInitialize((void *)1));
    run_on(MTA, ole_mta, 0);
    lobj o;
    lobj_init(&o);
    obs_hr("ole-run-plain", "", OleRun(unk(&o)));
    o.runnable = 1;
    obs_hr("ole-run-runnable", "", OleRun(unk(&o)));
    obs("ole-run-calls", "", o.run_calls);
    __try {
        obs_hr("ole-run-null", "", OleRun(0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("ole-run-null-exception", "", GetExceptionCode());
    }
    // ReleaseStgMedium.
    STGMEDIUM m;
    zero(&m, sizeof m);
    m.tymed = TYMED_HGLOBAL;
    m.hGlobal = GlobalAlloc(GMEM_MOVEABLE, 8);
    HGLOBAL hg = m.hGlobal;
    ReleaseStgMedium(&m);
    SetLastError(0);
    SIZE_T gs = GlobalSize(hg);
    head("ole-release-hglobal", "");
    out(gs == 0 ? "freed" : "kept");
    out(" medium=");
    dec(m.tymed);
    out(m.hGlobal ? " handle-set" : " handle-null");
    out("\n");
    lobj rel;
    lobj_init(&rel);
    zero(&m, sizeof m);
    m.tymed = TYMED_HGLOBAL;
    m.hGlobal = GlobalAlloc(GMEM_MOVEABLE, 8);
    hg = m.hGlobal;
    m.pUnkForRelease = unk(&rel);
    ReleaseStgMedium(&m);
    head("ole-release-unk", "");
    out(GlobalSize(hg) ? "kept" : "freed");
    out(" released=");
    dec(1 - rel.refs);
    out(" medium=");
    dec(m.tymed);
    out("\n");
    GlobalFree(hg);
    zero(&m, sizeof m);
    m.tymed = TYMED_ISTREAM;
    CreateStreamOnHGlobal(0, TRUE, &m.pstm);
    ReleaseStgMedium(&m);
    obs("ole-release-istream-medium", "", m.tymed);
    zero(&m, sizeof m);
    m.tymed = TYMED_NULL;
    ReleaseStgMedium(&m);
    obs_s("ole-release-null", "", "returned");
    zero(&m, sizeof m);
    m.tymed = 0x80;
    ReleaseStgMedium(&m);
    obs("ole-release-bad", "", m.tymed);
    // Drag and drop registration (a window: not without a display).
    if (nowindow_mode)
        goto uninit;
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = wndproc;
    wc.lpszClassName = L"m9_com_probe_win";
    RegisterClassExW(&wc);
    HWND h = CreateWindowExW(0, L"m9_com_probe_win", L"", 0, 0, 0, 10, 10, 0, 0, 0, 0);
    lobj d;
    lobj_init(&d);
    LONG r0 = d.refs;
    HRESULT hr = RegisterDragDrop(h, (IDropTarget *)&d.drop);
    head("ole-register-drag", "");
    hex((unsigned)hr);
    out(" refs=");
    dec(d.refs - r0);
    out(" qi=");
    dec(d.qi_calls);
    out("\n");
    obs_hr("ole-register-drag-twice", "", RegisterDragDrop(h, (IDropTarget *)&d.drop));
    // Window properties are not in minwine's user32 yet (D321).
    if (!fixture_mode)
        obs_s("ole-register-drag-prop", "", GetPropW(h, L"OleDropTargetInterface") ? "set" : "none");
    obs_hr("ole-register-drag-null-hwnd", "", RegisterDragDrop(0, (IDropTarget *)&d.drop));
    obs_hr("ole-register-drag-null-target", "", RegisterDragDrop(h, 0));
    obs_hr("ole-revoke-drag", "", RevokeDragDrop(h));
    obs("ole-revoke-drag-refs", "", d.refs - r0);
    obs_hr("ole-revoke-drag-again", "", RevokeDragDrop(h));
    obs_hr("ole-revoke-drag-null", "", RevokeDragDrop(0));
    DestroyWindow(h);
    run_on(STA, ole_coinit, 0);
uninit:
    OleUninitialize();
    apt("ole-after-one-uninit", "");
    OleUninitialize();
    apt("ole-after-two-uninit", "");
    OleUninitialize();
    apt("ole-after-three-uninit", "");
}

// ------------------------------------------------------------ fatal

/// Calls that may end the process (run r1: a released MTA usage cookie
/// fails fast, which no handler sees): each runs in a child, `<exe> fatal
/// <n>`, and the parent prints the child's exit code.
static void fatal_case(int n) {
    CO_MTA_USAGE_COOKIE c = 0;
    switch (n) {
    case 1:
        CoIncrementMTAUsage(&c);
        CoDecrementMTAUsage(c);
        obs_hr("fatal-dec-released", "", CoDecrementMTAUsage(c));
        break;
    case 2:
        obs_hr("fatal-inc-null", "", CoIncrementMTAUsage(0));
        break;
    case 3:
        obs_hr("fatal-dec-null", "", CoDecrementMTAUsage(0));
        break;
    case 4:
        obs_hr("fatal-dec-bogus", "", CoDecrementMTAUsage((CO_MTA_USAGE_COOKIE)(ULONG_PTR)0x1234));
        break;
    case 5:
    case 6: {
        // Run r2: an exception leaving CreateInstance under CoCreateInstance
        // ended the process. 5 repeats it under __try; 6 is the control,
        // the factory called directly.
        CoInitializeEx(0, COINIT_APARTMENTTHREADED);
        GUID c = clsid(8);
        IUnknown *u = 0;
        __try {
            if (n == 5) {
                obs_hr("fatal-create-raises", "", CoCreateInstance(&c, 0, CLSCTX_INPROC_SERVER, &IID_IUnknown_, (void **)&u));
            } else {
                IClassFactory *f = 0;
                CoGetClassObject(&c, CLSCTX_INPROC_SERVER, 0, &IID_IClassFactory_, (void **)&f);
                if (f)
                    obs_hr("fatal-factory-raises", "", IClassFactory_CreateInstance(f, 0, &IID_IUnknown_, (void **)&u));
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("fatal-caught", n == 5 ? "create" : "factory", GetExceptionCode());
        }
        break;
    }
    }
}

static void family_fatal(void) {
    static WCHAR cmd[MAX_PATH + 32];
    for (int n = 1; n <= 6; n++) {
        WCHAR *d = wput(cmd, L"\"");
        GetModuleFileNameW(0, d, MAX_PATH);
        d = wput(d + wlen(d), L"\" fatal ");
        wnum(d, n);
        STARTUPINFOW si;
        zero(&si, sizeof si);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
        si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
        si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
        SetHandleInformation(si.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        SetHandleInformation(si.hStdError, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        PROCESS_INFORMATION pi;
        zero(&pi, sizeof pi);
        char t[4] = {(char)('0' + n), 0};
        if (!CreateProcessW(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
            obs("fatal-create-error", t, GetLastError());
            continue;
        }
        DWORD exit = 0;
        if (WaitForSingleObject(pi.hProcess, 20000) != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 1);
        GetExitCodeProcess(pi.hProcess, &exit);
        obs_hex("fatal-exit", t, exit);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
}

// ------------------------------------------------------------ main

/// A family under an exception guard: a fault is an observation, and the
/// next family still runs.
static const char *guard_name;
static void (*guard_fn)(void);
static void guarded(void) {
    __try {
        guard_fn();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("family-exception", guard_name, GetExceptionCode());
    }
}
static int fam(const char *name, void (*f)(void)) {
    guard_name = name;
    guard_fn = f;
    return family(name, guarded);
}

void entry(void) {
    // "<exe> fatal <n>": one call that may end the process.
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++)
        if (cl[i] == 'f' && cl[i + 1] == 'a' && cl[i + 2] == 't' && cl[i + 3] == 'a' && cl[i + 4] == 'l' &&
            cl[i + 5] == ' ') {
            fatal_case(cl[i + 6] - '0');
            out("observe fatal-returned\n");
            ExitProcess(0);
        }
    for (unsigned i = 0; cl[i]; i++)
        if (cl[i] == 'f' && cl[i + 1] == 'i' && cl[i + 2] == 'x' && cl[i + 3] == 't' && cl[i + 4] == 'u' &&
            cl[i + 5] == 'r' && cl[i + 6] == 'e')
            fixture_mode = 1;
    for (unsigned i = 0; cl[i]; i++)
        if (cl[i] == 'n' && cl[i + 1] == 'o' && cl[i + 2] == 'w' && cl[i + 3] == 'i' && cl[i + 4] == 'n' &&
            cl[i + 5] == 'd' && cl[i + 6] == 'o' && cl[i + 7] == 'w')
            nowindow_mode = 1;
    GetModuleFileNameW(0, exe_dir, MAX_PATH);
    unsigned n = wlen(exe_dir);
    while (n && exe_dir[n - 1] != '\\')
        n--;
    exe_dir[n] = 0;
    wput(wput(server_path, exe_dir), L"m9_com_server.dll");
    obs_s("server-present", "", GetFileAttributesW(server_path) != INVALID_FILE_ATTRIBUTES ? "yes" : "no");
    setup_registry();
    // The init family first: its STA is the process's first (main) STA.
    if (fam("init", family_init) && fam("exports", family_exports) && fam("memory", family_memory) &&
        fam("guid", family_guid) && fam("activate", family_activate) && fam("actctx", family_actctx) &&
        fam("aggregate", family_aggregate) && fam("marshal", family_marshal) && fam("wait", family_wait) &&
        fam("bstr", family_bstr) && fam("variant", family_variant) && fam("safearray", family_safearray) &&
        fam("errorinfo", family_errorinfo) && fam("stream", family_stream) && fam("ole", family_ole) &&
        fam("fatal", family_fatal))
        out("observe done\n");
    unreg_all();
    ExitProcess(0);
}
