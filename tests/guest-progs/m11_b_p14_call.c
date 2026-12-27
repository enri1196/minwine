// level: crt
// link: ole32 user32 uuid
//
// M11, D1319, self-checking: the small functions of the COM library,
// contexts, the context of a call, message filters, cancellation, locks and
// the standard marshaler. Calls go between two threads of this program.
// The answers are those of native run r2 (52106714478,
// docs/m11-evidence/base-api-waves/r2/cases) but where a line says otherwise.
#include "m11_b_p14.h"
#include <ctxtcall.h>
#include <ole2ver.h>

// Not in every SDK's headers.
typedef struct Server {
    DWORD pid, tid;
    UINT64 address;
} Server;
typedef HRESULT(WINAPI *Decode)(DWORD, UINT64, Server *);

DEFINE_GUID(own_iid, 0x7b1f0c55, 0x0030, 0x4a6e, 0x9c, 0x01, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab);
DEFINE_GUID(own_class, 0x7b1f0c55, 0x0031, 0x4a6e, 0x9c, 0x01, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab);
DEFINE_GUID(ole_proxies, 0x00000320, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);
DEFINE_GUID(standard_marshal, 0x00000017, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46);

// ---- a class object that looks at the call it serves, and is told of
// connections

typedef struct Factory {
    IClassFactory f;
    IExternalConnection x;
    LONG refs, connections, served;
    DWORD reserved;
    BOOL last;
    GUID thread;
    DWORD tid;
} Factory;
static Factory factory;

static HRESULT factory_query(REFIID iid, void **out) {
    if (IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IClassFactory))
        *out = &factory.f;
    else if (IsEqualIID(iid, &IID_IExternalConnection))
        *out = &factory.x;
    else
        return *out = NULL, E_NOINTERFACE;
    InterlockedIncrement(&factory.refs);
    return S_OK;
}
static HRESULT WINAPI f_query(IClassFactory *p, REFIID i, void **o) { return (void)p, factory_query(i, o); }
static ULONG WINAPI f_add(IClassFactory *p) { return (void)p, InterlockedIncrement(&factory.refs); }
static ULONG WINAPI f_release(IClassFactory *p) { return (void)p, InterlockedDecrement(&factory.refs); }
static HRESULT WINAPI f_lock(IClassFactory *p, BOOL l) { return (void)p, (void)l, S_OK; }

static HRESULT WINAPI f_create(IClassFactory *p, IUnknown *outer, REFIID iid, void **out) {
    IServerSecurity *s;
    IUnknown *old, *now;
    DWORD n = 77, z = 77, level = 77, caps = 77;
    OLECHAR *name = (OLECHAR *)-1;
    (void)p, (void)outer, (void)iid;
    *out = NULL;
    factory.served++;
    factory.tid = GetCurrentThreadId();
    result("served-logical", CoGetCurrentLogicalThreadId(&factory.thread), S_OK);
    result("served-context", CoGetCallContext(&IID_IServerSecurity, (void **)&s), S_OK);
    check("not-impersonating", !IServerSecurity_IsImpersonating(s));
    result("impersonate", CoImpersonateClient(), S_OK);
    check("impersonating", IServerSecurity_IsImpersonating(s));
    result("revert", CoRevertToSelf(), S_OK);
    check("reverted", !IServerSecurity_IsImpersonating(s));
    DROP(s);
    result("blanket", CoQueryClientBlanket(&n, &z, &name, &level, NULL, NULL, &caps), S_OK);
    check("blanket-values", n == RPC_C_AUTHN_WINNT && !z && !name && level == RPC_C_AUTHN_LEVEL_PKT_PRIVACY && !caps);
    // Learn wants no address there.
    result("blanket-level", CoQueryClientBlanket(NULL, NULL, NULL, NULL, &n, NULL, NULL), S_OK);
    result("test-cancel", CoTestCancel(), RPC_S_CALLPENDING);
    result("switch", CoSwitchCallContext((IUnknown *)&factory.x, &old), S_OK);
    check("old-context", old != NULL);
    result("switched", CoGetCallContext(&IID_IExternalConnection, (void **)&now), S_OK);
    check("switched-object", (void *)now == (void *)&factory.x);
    DROP(now);
    result("switch-back", CoSwitchCallContext(old, &now), S_OK);
    check("switched-from", (void *)now == (void *)&factory.x);
    result("own-again", CoGetCallContext(&IID_IServerSecurity, (void **)&s), S_OK);
    DROP(s);
    return CLASS_E_CLASSNOTAVAILABLE;
}
static const IClassFactoryVtbl factory_vt = {f_query, f_add, f_release, f_create, f_lock};

static HRESULT WINAPI x_query(IExternalConnection *p, REFIID i, void **o) { return (void)p, factory_query(i, o); }
static ULONG WINAPI x_add(IExternalConnection *p) { return (void)p, InterlockedIncrement(&factory.refs); }
static ULONG WINAPI x_release(IExternalConnection *p) { return (void)p, InterlockedDecrement(&factory.refs); }
static DWORD WINAPI x_connect(IExternalConnection *p, DWORD kind, DWORD reserved) {
    (void)p;
    factory.reserved = reserved;
    return kind == EXTCONN_STRONG ? (DWORD)++factory.connections : 0;
}
static DWORD WINAPI x_disconnect(IExternalConnection *p, DWORD kind, DWORD reserved, BOOL last) {
    (void)p, (void)kind;
    factory.reserved = reserved;
    factory.last = last;
    return (DWORD)--factory.connections;
}
static const IExternalConnectionVtbl connection_vt = {x_query, x_add, x_release, x_connect, x_disconnect};

// ---- a message filter

typedef struct Filter {
    IMessageFilter f;
    LONG refs, answer, asked, retried;
    DWORD kind, wait, why;
    INTERFACEINFO info;
} Filter;
static Filter in, out_filter;
#define FILTER(p) CONTAINING_RECORD(p, Filter, f)

static HRESULT WINAPI m_query(IMessageFilter *p, REFIID iid, void **o) {
    *o = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IMessageFilter)) return E_NOINTERFACE;
    *o = p;
    InterlockedIncrement(&FILTER(p)->refs);
    return S_OK;
}
static ULONG WINAPI m_add(IMessageFilter *p) { return InterlockedIncrement(&FILTER(p)->refs); }
static ULONG WINAPI m_release(IMessageFilter *p) { return InterlockedDecrement(&FILTER(p)->refs); }
/// Lets nothing in while `answer` is not 0; the second time it does.
static DWORD WINAPI m_incoming(IMessageFilter *p, DWORD kind, HTASK task, DWORD ticks, LPINTERFACEINFO info) {
    Filter *m = FILTER(p);
    DWORD a = m->answer;
    (void)task, (void)ticks;
    m->asked++;
    m->kind = kind;
    if (info) m->info = *info;
    m->answer = SERVERCALL_ISHANDLED;
    return a;
}
static DWORD WINAPI m_retry(IMessageFilter *p, HTASK task, DWORD ticks, DWORD why) {
    (void)task, (void)ticks;
    FILTER(p)->retried++;
    FILTER(p)->why = why;
    return FILTER(p)->wait;
}
static DWORD WINAPI m_pending(IMessageFilter *p, HTASK t, DWORD k, DWORD y) {
    return (void)p, (void)t, (void)k, (void)y, PENDINGMSG_WAITDEFPROCESS;
}
static const IMessageFilterVtbl filter_vt = {m_query, m_add, m_release, m_incoming, m_retry, m_pending};
static void new_filter(Filter *f) {
    memset(f, 0, sizeof *f);
    f->f.lpVtbl = (IMessageFilterVtbl *)&filter_vt;
    f->refs = 1;
}

// ---- the calling thread

static IStream *passed;
static IContextCallback *main_context;
static DWORD main_thread;
static HANDLE ended;

static HRESULT WINAPI in_main(ComCallData *data) {
    data->dwReserved = GetCurrentThreadId();
    return data->dwDispid == 5 ? 0x80041234 : S_FALSE;
}

static DWORD WINAPI caller(void *arg) {
    IClassFactory *f;
    IUnknown *u;
    GUID mine;
    BOOL sta = arg != NULL;
    result("caller-init", CoInitializeEx(NULL, sta ? COINIT_APARTMENTTHREADED : COINIT_MULTITHREADED), S_OK);
    result("caller-unmarshal", CoGetInterfaceAndReleaseStream(passed, &IID_IClassFactory, (void **)&f), S_OK);
    if (!sta) {
        Server si;
        Decode decode = (Decode)(void *)GetProcAddress(GetModuleHandleW(L"ole32.dll"), "CoDecodeProxy");
        ComCallData d = {5, 0, NULL};
        IClassFactory *copy;
        IMessageFilter *old = (IMessageFilter *)-1;
        CoGetCurrentLogicalThreadId(&mine);
        result("mta-call", IClassFactory_CreateInstance(f, NULL, &IID_IUnknown, (void **)&u), CLASS_E_CLASSNOTAVAILABLE);
        check("one-logical-thread", IsEqualGUID(&mine, &factory.thread));
        check("served-by-main", factory.tid == main_thread);
        check("connected", CoIsHandlerConnected((IUnknown *)f));
        result("copy-proxy", CoCopyProxy((IUnknown *)f, (IUnknown **)&copy), S_OK);
        DROP(copy);
        // Without a developer license, as in run r2, it is denied (Learn).
        HRESULT hr = decode(GetCurrentProcessId(), (UINT_PTR)f, &si), other = decode(GetCurrentProcessId(), 0x1234, &si);
        check("decode", hr == E_ACCESSDENIED || (hr == S_OK && si.pid == GetCurrentProcessId() && si.tid == main_thread && si.address));
        result("decode-other", other, hr ? E_ACCESSDENIED : RPC_E_INVALID_IPID);
        // The callback, and its result, through the other apartment.
        result("callback", IContextCallback_ContextCallback(main_context, in_main, &d, &IID_IContextCallback, 5, NULL), 0x80041234);
        check("callback-thread", d.dwReserved == main_thread);
        d.dwDispid = 6;
        result("callback-result", IContextCallback_ContextCallback(main_context, in_main, &d, &IID_IContextCallback, 5, NULL), S_FALSE);
        result("mta-filter", CoRegisterMessageFilter(&in.f, &old), CO_E_NOT_SUPPORTED);
        check("mta-filter-old", old == (IMessageFilter *)-1);
        // Without a filter a call that is not let in fails.
        in.answer = SERVERCALL_REJECTED;
        in.asked = 0;
        result("rejected", IClassFactory_CreateInstance(f, NULL, &IID_IUnknown, (void **)&u), RPC_E_CALL_REJECTED);
        // Run r2 has another count or another kind.
        observe("filter-asked", in.asked), observe("filter-kind", in.kind);
        check("filter-info", IsEqualIID(&in.info.iid, &IID_IClassFactory) && in.info.wMethod == 3 && in.info.pUnk);
        // LockServer does not reach the filter.
        in.answer = SERVERCALL_RETRYLATER;
        in.asked = 0;
        result("lock-server", IClassFactory_LockServer(f, TRUE), S_OK);
        check("filter-method", in.info.wMethod == 3 && !in.asked);
        // By Learn; not seen on Windows.
        result("retry-later", IClassFactory_CreateInstance(f, NULL, &IID_IUnknown, (void **)&u), RPC_E_SERVERCALL_RETRYLATER);
    } else {
        IMessageFilter *old = (IMessageFilter *)-1;
        LONG served = factory.served;
        result("sta-filter", CoRegisterMessageFilter(&out_filter.f, &old), S_OK);
        check("no-filter-before", !old);
        check("filter-reference", out_filter.refs == 2);
        in.answer = SERVERCALL_RETRYLATER;
        out_filter.wait = 120;
        result("lock-server", IClassFactory_LockServer(f, TRUE), S_OK);
        check("no-retry", !out_filter.retried && in.answer == SERVERCALL_RETRYLATER);
        // By Learn; not seen on Windows.
        result("retried", IClassFactory_CreateInstance(f, NULL, &IID_IUnknown, (void **)&u), CLASS_E_CLASSNOTAVAILABLE);
        check("retry-asked", out_filter.retried == 1 && out_filter.why == SERVERCALL_RETRYLATER);
        served = factory.served;
        in.answer = SERVERCALL_REJECTED;
        out_filter.wait = (DWORD)-1;
        result("given-up", IClassFactory_CreateInstance(f, NULL, &IID_IUnknown, (void **)&u), RPC_E_CALL_REJECTED);
        check("reject-reason", out_filter.retried == 2 && out_filter.why == SERVERCALL_REJECTED);
        check("never-served", factory.served == served);
        result("take-filter", CoRegisterMessageFilter(NULL, &old), S_OK);
        check("given-back", old == &out_filter.f && out_filter.refs == 2);
        DROP(old);
    }
    DROP(f);
    CoUninitialize();
    SetEvent(ended);
    return 0;
}

/// Serve the other thread's calls until it ends.
static void serve(BOOL sta) {
    result("marshal", CoMarshalInterThreadInterfaceInStream(&IID_IClassFactory, (IUnknown *)&factory.f, &passed), S_OK);
    HANDLE t = CreateThread(NULL, 0, caller, sta ? &ended : NULL, 0, NULL);
    DWORD i;
    result("served-all", CoWaitForMultipleHandles(0, 20000, 1, &ended, &i), S_OK);
    ResetEvent(ended);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
}

static void calls(void) {
    factory.f.lpVtbl = (IClassFactoryVtbl *)&factory_vt;
    factory.x.lpVtbl = (IExternalConnectionVtbl *)&connection_vt;
    factory.refs = 1;
    main_thread = GetCurrentThreadId();
    ended = CreateEventW(NULL, TRUE, FALSE, NULL);
    new_filter(&in), new_filter(&out_filter);
    result("callback-context", CoGetObjectContext(&IID_IContextCallback, (void **)&main_context), S_OK);
    result("in-filter", CoRegisterMessageFilter(&in.f, NULL), S_OK);
    serve(FALSE);
    serve(TRUE);
    IMessageFilter *old;
    result("in-filter-back", CoRegisterMessageFilter(NULL, &old), S_OK);
    check("in-filter-object", old == &in.f);
    DROP(old);
    check("in-filter-references", in.refs == 1);
    // In its own apartment the function just runs.
    ComCallData d = {1, 0, NULL};
    result("callback-here", IContextCallback_ContextCallback(main_context, in_main, &d, &IID_IContextCallback, 5, NULL), S_FALSE);
    check("callback-here-thread", d.dwReserved == main_thread);
    DROP(main_context);
}

static void contexts(void) {
    IComThreadingInfo *i;
    IUnknown *a, *b, *u;
    APTTYPE at = 77;
    THDTYPE tt = 77;
    GUID g, h;
    result("context", CoGetObjectContext(&IID_IUnknown, (void **)&a), S_OK);
    result("default-context", CoGetDefaultContext(APTTYPE_CURRENT, &IID_IUnknown, (void **)&b), S_OK);
    check("one-context", a == b);
    DROP(b);
    result("main-context", CoGetDefaultContext(APTTYPE_MAINSTA, &IID_IUnknown, (void **)&b), S_OK);
    check("main-is-this", a == b);
    DROP(b);
    result("sta-context", CoGetDefaultContext(APTTYPE_STA, &IID_IUnknown, (void **)&b), E_INVALIDARG);
    result("no-mta", CoGetDefaultContext(APTTYPE_MTA, &IID_IUnknown, (void **)&b), CO_E_NOTINITIALIZED);
    result("no-interface", IUnknown_QueryInterface(a, &own_iid, (void **)&u), E_NOINTERFACE);
    result("threading", IUnknown_QueryInterface(a, &IID_IComThreadingInfo, (void **)&i), S_OK);
    DROP(a);
    result("apartment-type", IComThreadingInfo_GetCurrentApartmentType(i, &at), S_OK);
    check("main-sta", at == APTTYPE_MAINSTA);
    result("thread-type", IComThreadingInfo_GetCurrentThreadType(i, &tt), S_OK);
    check("messages", tt == THDTYPE_PROCESSMESSAGES);
    result("logical", CoGetCurrentLogicalThreadId(&g), S_OK);
    result("logical-info", IComThreadingInfo_GetCurrentLogicalThreadId(i, &h), S_OK);
    check("logical-same", IsEqualGUID(&g, &h) && !IsEqualGUID(&g, &zero_guid));
    result("set-logical", IComThreadingInfo_SetCurrentLogicalThreadId(i, &own_iid), S_OK);
    CoGetCurrentLogicalThreadId(&h);
    check("logical-set", IsEqualGUID(&h, &own_iid));
    IComThreadingInfo_SetCurrentLogicalThreadId(i, &g);
    DROP(i);
    result("disconnect-context", CoDisconnectContext(100), CO_E_NOT_SUPPORTED);
    // No call is being served.
    result("no-call", CoGetCallContext(&IID_IServerSecurity, (void **)&u), RPC_E_CALL_COMPLETE);
    check("no-call-null", !u);
    result("no-client", CoImpersonateClient(), RPC_E_CALL_COMPLETE);
    result("no-client-2", CoRevertToSelf(), RPC_E_CALL_COMPLETE);
    result("no-blanket", CoQueryClientBlanket(NULL, NULL, NULL, NULL, NULL, NULL, NULL), RPC_E_CALL_COMPLETE);
    result("no-cancel", CoTestCancel(), RPC_E_CALL_COMPLETE);
}

// ---- cancellation

static LONG cancel_refs = 1, cancel_seconds = -1;
static HRESULT WINAPI c_query(ICancelMethodCalls *p, REFIID iid, void **o) {
    *o = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_ICancelMethodCalls)) return E_NOINTERFACE;
    *o = p;
    cancel_refs++;
    return S_OK;
}
static ULONG WINAPI c_add(ICancelMethodCalls *p) { return (void)p, ++cancel_refs; }
static ULONG WINAPI c_release(ICancelMethodCalls *p) { return (void)p, --cancel_refs; }
static HRESULT WINAPI c_cancel(ICancelMethodCalls *p, ULONG n) { return (void)p, cancel_seconds = (LONG)n, S_OK; }
static HRESULT WINAPI c_test(ICancelMethodCalls *p) { return (void)p, S_OK; }
static const ICancelMethodCallsVtbl cancel_vt = {c_query, c_add, c_release, c_cancel, c_test};

static void cancellation(void) {
    ICancelMethodCalls object = {(ICancelMethodCallsVtbl *)&cancel_vt}, *got;
    DWORD me = GetCurrentThreadId();
    result("not-enabled", CoGetCancelObject(0, &IID_ICancelMethodCalls, (void **)&got), RPC_E_NO_CONTEXT);
    result("disable-first", CoDisableCallCancellation(NULL), CO_E_CANCEL_DISABLED);
    result("enable-reserved", CoEnableCallCancellation(&me), E_INVALIDARG);
    result("enable", CoEnableCallCancellation(NULL), S_OK);
    result("enable-twice", CoEnableCallCancellation(NULL), S_OK);
    result("no-object", CoGetCancelObject(0, &IID_ICancelMethodCalls, (void **)&got), RPC_E_NO_CONTEXT);
    result("no-object-cancel", CoCancelCall(me, 3), RPC_E_NO_CONTEXT);
    result("set-object", CoSetCancelObject((IUnknown *)&object), S_OK);
    check("object-reference", cancel_refs == 2);
    result("get-object", CoGetCancelObject(me, &IID_ICancelMethodCalls, (void **)&got), S_OK);
    check("the-object", got == &object && cancel_refs == 3);
    DROP(got);
    result("get-wrong", CoGetCancelObject(me, &IID_IStream, (void **)&got), E_NOINTERFACE);
    result("cancel", CoCancelCall(0, 7), S_OK);
    check("cancel-seconds", cancel_seconds == 7);
    result("clear", CoSetCancelObject(NULL), S_OK);
    check("cleared", cancel_refs == 1);
    result("disable-one", CoDisableCallCancellation(NULL), S_OK);
    result("disable-all", CoDisableCallCancellation(NULL), S_OK);
    result("disabled", CoDisableCallCancellation(NULL), CO_E_CANCEL_DISABLED);
}

// More threads than any table of a fixed size would hold, without an
// apartment and at the same time.
enum { MANY = 200 };
static HANDLE all_in, go_on;
static LONG in_count, many_bad;
static DWORD many_tid[MANY];
static ICancelMethodCalls many_object = {(ICancelMethodCallsVtbl *)&cancel_vt};

static DWORD WINAPI one_of_many(void *arg) {
    many_tid[(UINT_PTR)arg] = GetCurrentThreadId();
    if (CoEnableCallCancellation(NULL) != S_OK) InterlockedIncrement(&many_bad);
    if (InterlockedIncrement(&in_count) == MANY) SetEvent(all_in);
    WaitForSingleObject(go_on, 30000);
    return 0;
}
/// Leaves with its cancel object set and cancellation enabled.
static DWORD WINAPI leaves_object(void *arg) {
    (void)arg;
    if (CoEnableCallCancellation(NULL) != S_OK || CoSetCancelObject((IUnknown *)&many_object) != S_OK)
        InterlockedIncrement(&many_bad);
    return 0;
}

static void many_threads(void) {
    static HANDLE t[MANY];
    ICancelMethodCalls *got;
    int found = 0, ended_ones = 0;
    all_in = CreateEventW(NULL, TRUE, FALSE, NULL);
    go_on = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (UINT_PTR i = 0; i < MANY; i++) t[i] = CreateThread(NULL, 65536, one_of_many, (void *)i, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
    check("many-in", WaitForSingleObject(all_in, 30000) == WAIT_OBJECT_0);
    check("many-enabled", !many_bad);
    for (int i = 0; i < MANY; i++) found += CoGetCancelObject(many_tid[i], &IID_ICancelMethodCalls, (void **)&got) == RPC_E_NO_CONTEXT;
    check("many-each-its-own", found == MANY);
    SetEvent(go_on);
    for (int i = 0; i < MANY; i++) WaitForSingleObject(t[i], 30000), CloseHandle(t[i]);
    for (int i = 0; i < MANY; i++) ended_ones += CoGetCancelObject(many_tid[i], &IID_ICancelMethodCalls, (void **)&got) == RPC_E_NO_CONTEXT;
    check("many-ended", ended_ones == MANY);
    // One after another. An object a thread leaves behind keeps its reference.
    cancel_refs = 1;
    for (int i = 0; i < 2 * MANY; i++) {
        HANDLE one = CreateThread(NULL, 65536, leaves_object, NULL, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
        WaitForSingleObject(one, 30000);
        CloseHandle(one);
    }
    check("one-after-another", !many_bad);
    check("objects-stay", cancel_refs > 1);
    CloseHandle(all_in), CloseHandle(go_on);
}

// A thread that ends without CoUninitialize: its message filter is released
// then, and this one's Release enables cancellation. Nobody can cancel the
// calls of a thread that is gone.
static HRESULT late_enabled = E_FAIL;
static ULONG WINAPI late_release(IMessageFilter *p) {
    late_enabled = CoEnableCallCancellation(NULL);
    return m_release(p);
}
static const IMessageFilterVtbl late_vt = {m_query, m_add, late_release, m_incoming, m_retry, m_pending};

static DWORD WINAPI leaves_filter(void *arg) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    CoRegisterMessageFilter(arg, NULL);
    late_enabled = E_FAIL;
    return 0;
}

static void late_filter(void) {
    Filter f;
    ICancelMethodCalls *got;
    DWORD tid;
    new_filter(&f);
    f.f.lpVtbl = (IMessageFilterVtbl *)&late_vt;
    HANDLE t = CreateThread(NULL, 0, leaves_filter, &f.f, 0, &tid);
    WaitForSingleObject(t, 30000);
    check("late-filter-released", f.refs == 1);
    result("late-enabled", late_enabled, S_OK);
    result("late-gone", CoGetCancelObject(tid, &IID_ICancelMethodCalls, (void **)&got), RPC_E_NO_CONTEXT);
    CloseHandle(t);
}

// ---- marshaling

static void marshaling(void) {
    IMarshal *m;
    IUnknown *u, *inner;
    IStream *s;
    ULONG n = 77;
    CLSID c;
    LARGE_INTEGER zero = {{0, 0}};
    ULARGE_INTEGER end;
    IUnknown *o = (IUnknown *)&factory.f;
    LONG before = factory.refs;
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    result("size", CoGetMarshalSizeMax(&n, &IID_IClassFactory, o, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL), S_OK);
    result("size-no-object", CoGetMarshalSizeMax(&n, &IID_IClassFactory, NULL, MSHCTX_INPROC, NULL, 0), E_INVALIDARG);
    result("size-interface", CoGetMarshalSizeMax(&n, &IID_IStream, o, MSHCTX_INPROC, NULL, 0), S_OK);
    result("standard", CoGetStandardMarshal(&IID_IClassFactory, o, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL, &m), S_OK);
    result("standard-class", IMarshal_GetUnmarshalClass(m, &IID_IClassFactory, o, MSHCTX_INPROC, NULL, 0, &c), S_OK);
    check("standard-class-id", IsEqualCLSID(&c, &standard_marshal));
    result("standard-size", IMarshal_GetMarshalSizeMax(m, &IID_IClassFactory, o, MSHCTX_INPROC, NULL, 0, &n), S_OK);
    result("standard-marshal", IMarshal_MarshalInterface(m, s, &IID_IClassFactory, o, MSHCTX_INPROC, NULL, 0), S_OK);
    IStream_Seek(s, zero, STREAM_SEEK_CUR, &end);
    check("within-size", end.QuadPart && end.QuadPart <= n);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    result("standard-unmarshal", IMarshal_UnmarshalInterface(m, s, &IID_IClassFactory, (void **)&u), S_OK);
    check("own-object", u == o);
    DROP(u);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    IMarshal_MarshalInterface(m, s, &IID_IClassFactory, o, MSHCTX_INPROC, NULL, 0);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    result("standard-release", IMarshal_ReleaseMarshalData(m, s), S_OK);
    result("standard-disconnect", IMarshal_DisconnectObject(m, 0), S_OK);
    DROP(m);
    check("marshal-references", factory.refs == before);
    result("extended", CoGetStdMarshalEx(o, SMEXF_SERVER, &inner), S_OK);
    result("extended-query", IUnknown_QueryInterface(inner, &IID_IMarshal, (void **)&m), S_OK);
    result("extended-outer", IMarshal_QueryInterface(m, &IID_IClassFactory, (void **)&u), S_OK);
    check("extended-is-outer", u == o);
    DROP(u);
    DROP(m);
    DROP(inner);
    result("extended-flags", CoGetStdMarshalEx(o, 0, &inner), E_INVALIDARG);
    result("handler", CoGetStdMarshalEx(o, SMEXF_HANDLER, &inner), E_INVALIDARG);
    check("extended-references", factory.refs == before);

    // A lock keeps the object and tells it.
    factory.reserved = 77;
    result("lock", CoLockObjectExternal(o, TRUE, FALSE), S_OK);
    check("connection-arguments", !factory.reserved);
    check("locked", factory.connections == 1 && factory.refs > before);
    factory.reserved = 77;
    result("unlock", CoLockObjectExternal(o, FALSE, TRUE), S_OK);
    check("disconnection-arguments", !factory.reserved && factory.last == TRUE);
    check("unlocked", !factory.connections && factory.refs == before);
    result("unlock-again", CoLockObjectExternal(o, FALSE, TRUE), S_OK);
    check("unlock-again-references", factory.refs == before && !factory.connections);
    result("lock-null", CoLockObjectExternal(NULL, TRUE, FALSE), E_INVALIDARG);
    CoLockObjectExternal(o, TRUE, FALSE);
    CoDisconnectObject(o, 0);
    check("disconnect-unlocks", factory.refs == before);
    check("own-connected", CoIsHandlerConnected(o) && !CoIsHandlerConnected(NULL));
    result("copy-no-proxy", CoCopyProxy(o, &u), E_NOINTERFACE);

    // An HRESULT in a stream.
    HRESULT h = 1;
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    result("marshal-hresult", CoMarshalHresult(s, E_ABORT), S_OK);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    result("unmarshal-hresult", CoUnmarshalHresult(s, &h), S_OK);
    check("hresult", h == E_ABORT);
    result("no-stream", CoMarshalHresult(NULL, S_OK), E_INVALIDARG);
    ULARGE_INTEGER two = {{2, 0}};
    IStream_SetSize(s, two);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    result("short-hresult", CoUnmarshalHresult(s, &h), S_OK);
    DROP(s);
}

static void small(void) {
    FILETIME t, now, after;
    WORD d, m;
    SYSTEMTIME st;
    // Not the headers' `rmm` and `rup`, or not the same twice (run r2).
    observe("CoBuildVersion", CoBuildVersion()), observe("OleBuildVersion", OleBuildVersion());
    check("dos-to-file", CoDosDateTimeToFileTime((2003 - 1980) << 9 | 2 << 5 | 28, 13 << 11 | 5 << 5 | 9, &t));
    FileTimeToSystemTime(&t, &st);
    check("dos-time", st.wYear == 2003 && st.wMonth == 2 && st.wDay == 28 && st.wHour == 13 && st.wMinute == 5 && st.wSecond == 18);
    check("file-to-dos", CoFileTimeToDosDateTime(&t, &d, &m));
    check("dos-again", d == ((2003 - 1980) << 9 | 2 << 5 | 28) && m == (13 << 11 | 5 << 5 | 9));
    check("bad-month", !CoDosDateTimeToFileTime(13 << 5 | 1, 0, &t));
    memset(&t, 0, sizeof t);
    check("too-early", !CoFileTimeToDosDateTime(&t, &d, &m));
    GetSystemTimeAsFileTime(&t);
    result("now", CoFileTimeNow(&now), S_OK);
    GetSystemTimeAsFileTime(&after);
    // Not between the two, in run r2: its clock is a finer or a coarser one.
    LONGLONG away = *(LONGLONG *)&now - *(LONGLONG *)&t;
    check("now-near", away > -30000000 && away < 30000000);
    HINSTANCE l = CoLoadLibrary((LPOLESTR)L"kernel32.dll", TRUE);
    check("load", l && l == GetModuleHandleW(L"kernel32.dll"));
    CoFreeLibrary(l);
    check("load-missing", !CoLoadLibrary((LPOLESTR)L"minwine-no-such.dll", TRUE));
    CoFreeAllLibraries();

    CLSID c;
    result("register-proxy", CoRegisterPSClsid(&own_iid, &own_class), S_OK);
    result("own-proxy", CoGetPSClsid(&own_iid, &c), S_OK);
    check("own-proxy-id", IsEqualCLSID(&c, &own_class));
    result("suspend", CoSuspendClassObjects(), S_OK);
    result("resume", CoResumeClassObjects(), S_OK);
    DWORD n = 0;
    SOLE_AUTHENTICATION_SERVICE *a = NULL;
    result("services", CoQueryAuthenticationServices(&n, &a), S_OK);
    check("ntlm", n && a && a->dwAuthnSvc == RPC_C_AUTHN_WINNT);
    CoTaskMemFree(a);
    result("foreground-reserved", CoAllowSetForegroundWindow((IUnknown *)&factory.f, &n), E_INVALIDARG);
    result("foreground", CoAllowSetForegroundWindow((IUnknown *)&factory.f, NULL), E_NOINTERFACE);
}

static void unapartmented(void) {
    IMessageFilter *old = (IMessageFilter *)-1;
    CLSID c;
    memset(&c, 0xee, sizeof c);
    new_filter(&in);
    result("no-apartment-filter", CoRegisterMessageFilter(&in.f, &old), CO_E_NOT_SUPPORTED);
    check("no-apartment-old", old == (IMessageFilter *)-1 && in.refs == 1);
    result("no-apartment-proxy", CoGetPSClsid(&IID_IStream, &c), CO_E_NOTINITIALIZED);
    check("no-apartment-class", c.Data1 == 0xeeeeeeee);
    result("no-apartment-lock", CoLockObjectExternal((IUnknown *)&in.f, TRUE, FALSE), CO_E_NOTINITIALIZED);
    result("no-apartment-unlock", CoLockObjectExternal((IUnknown *)&in.f, FALSE, TRUE), CO_E_NOTINITIALIZED);
    result("never-enabled", CoDisableCallCancellation(NULL), CO_E_CANCEL_DISABLED);
    result("enable-early", CoEnableCallCancellation(NULL), S_OK);
    result("cancel-itself", CoCancelCall(GetCurrentThreadId(), 0), RPC_E_NO_CONTEXT);
    result("test-early", CoTestCancel(), RPC_E_CALL_COMPLETE);
    result("disable-early", CoDisableCallCancellation(NULL), S_OK);
}

static void proxies(void) {
    static const struct {
        const char *name;
        const IID *iid;
        DWORD class;
    } of[] = {{"IClassFactory", &IID_IClassFactory, 0x320}, {"IStream", &IID_IStream, 0x320},
              {"IPersist", &IID_IPersist, 0x320},           {"IDataObject", &IID_IDataObject, 0x320},
              {"IOleObject", &IID_IOleObject, 0x320},       {"IDispatch", &IID_IDispatch, 0x20420},
              {"IUnknown", &IID_IUnknown, 0},               {"IMarshal", &IID_IMarshal, 0},
              {"unknown", &own_iid, 0}};
    for (unsigned i = 0; i < sizeof of / sizeof *of; i++) {
        CLSID c, want = ole_proxies;
        want.Data1 = of[i].class;
        memset(&c, 0xee, sizeof c);
        printf("proxy class of ");
        result(of[i].name, CoGetPSClsid(of[i].iid, &c), of[i].class ? S_OK : REGDB_E_IIDNOTREG);
        check("  class", IsEqualCLSID(&c, of[i].class ? &want : &zero_guid));
    }
}

/// No page says what this does; it may not come back.
static void logical_null(void) { observe("logical-null", CoGetCurrentLogicalThreadId(NULL)); }

int main(void) {
    IUnknown *u;
    result("not-initialized", CoGetObjectContext(&IID_IUnknown, (void **)&u), CO_E_NOTINITIALIZED);
    part("unapartmented", unapartmented);
    result("init", CoInitializeEx(NULL, COINIT_APARTMENTTHREADED), S_OK);
    part("proxies", proxies);
    part("contexts", contexts);
    part("calls", calls);
    part("cancellation", cancellation);
    part("many-threads", many_threads);
    part("late-filter", late_filter);
    part("marshaling", marshaling);
    part("small", small);
    part("logical-null", logical_null);
    CoUninitialize();
    result("suspend-late", CoSuspendClassObjects(), S_OK);
    return finish();
}
