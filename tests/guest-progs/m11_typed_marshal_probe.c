// level: crt
// link: ole32 oleaut32 propsys uuid
//
// M11, D1481: an observation-only probe for a native run. It says what this
// system does where Learn says nothing and D1481 has only inferred it: the
// bytes and the size of the free-threaded marshaler's data; the references that
// standard marshal data holds on its object; what is left of data, proxies and
// calls when an apartment ends; who releases an object that another apartment
// disconnects; what a variant holds while the object in it is released. Each
// part runs in a process of its own, as in m11_typed_combase.c.
#define main checks_of_combase
#include "m11_typed_combase.c"
#undef main

#include <propidl.h>

DEFINE_GUID(CLSID_InProcFreeMarshaler, 0x0000033A, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46);

static const struct {
    const char *name;
    DWORD flags;
} kinds[] = {{"normal", MSHLFLAGS_NORMAL}, {"strong", MSHLFLAGS_TABLESTRONG}, {"weak", MSHLFLAGS_TABLEWEAK}};

static void seen(const char *what, unsigned long v) {
    printf("%s: %#lx\n", what, v);
    fflush(stdout);
}
/// References on `one` over the test's own, once the apartments are quiet.
static void held(const char *what) {
    Sleep(200);
    seen(what, (unsigned long)(one.count - 1));
}

// ------------------------------------------------------------ the free-threaded marshaler's data

static DWORD marshal_bytes(IStream *s, BYTE *b) {
    ULONG n = 0;
    rewind_stream(s);
    memset(b, 0, 256);
    IStream_Read(s, b, 256, &n);
    return n;
}
static DWORD word(const BYTE *b, int at) {
    DWORD v;
    memcpy(&v, b + at, 4);
    return v;
}

/// A word as itself if it is small, else only as what it may be.
static void words(const char *kind, const BYTE *a, const BYTE *b, DWORD n) {
    const ULONG_PTR object = (ULONG_PTR)&one;
    for (DWORD at = 40; at + 4 <= n; at += 4) {
        const DWORD v = word(a, at);
        printf("%s: word at %lu: ", kind, (unsigned long)at);
        if (v < 0x10000)
            printf("%#lx", (unsigned long)v);
        else if (v == (DWORD)object)
            printf("the object");
#ifdef _WIN64
        else if (v == (DWORD)(object >> 32))
            printf("the object's upper half");
#endif
        else
            printf("another");
        printf(", %s in the next data\n", v == word(b, at) ? "the same" : "other");
    }
}

static void free_data(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CoCreateFreeThreadedMarshaler(U(&one), &one.marshaler);
    for (int i = 0; i < 3; i++) {
        BYTE b[2][256];
        DWORD n[2];
        for (int k = 0; k < 2; k++) {
            IStream *s = memory();
            put(s, U(&one), kinds[i].flags);
            n[k] = marshal_bytes(s, b[k]);
        }
        printf("%s: size %lu and %lu, form %lu, the class is the marshaler's: %s\n", kinds[i].name, (unsigned long)n[0],
               (unsigned long)n[1], (unsigned long)word(b[0], 4), !memcmp(b[0] + 24, &CLSID_InProcFreeMarshaler, 16) ? "yes" : "no");
        words(kinds[i].name, b[0], b[1], n[0]);
    }
    static const DWORD contexts[] = {MSHCTX_LOCAL, MSHCTX_NOSHAREDMEM, MSHCTX_DIFFERENTMACHINE, MSHCTX_INPROC, MSHCTX_CROSSCTX};
    for (int i = 0; i < 5; i++) {
        BYTE b[256];
        ULONG max = 0;
        IStream *s = memory();
        const HRESULT hr = CoGetMarshalSizeMax(&max, &IID_IClassFactory, U(&one), contexts[i], NULL, 0);
        printf("context %lu: CoGetMarshalSizeMax %#lx, %lu\n", (unsigned long)contexts[i], (unsigned long)hr, (unsigned long)max);
        seen("CoMarshalInterface", CoMarshalInterface(s, &IID_IClassFactory, U(&one), contexts[i], NULL, 0));
        const DWORD n = marshal_bytes(s, b);
        printf("size %lu, form %lu\n", (unsigned long)n, (unsigned long)word(b, 4));
    }
}

/// The marshaler asked itself, for an object that does not show it.
static void free_direct(void) {
    IUnknown *inner = NULL;
    IMarshal *m = NULL;
    BYTE b[256];
    ULONG max = 0;
    IStream *s = memory();
    IUnknown *u = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CoCreateFreeThreadedMarshaler(U(&one), &inner);
    IUnknown_QueryInterface(inner, &IID_IMarshal, (void **)&m);
    seen("GetMarshalSizeMax", IMarshal_GetMarshalSizeMax(m, &IID_IClassFactory, &one, MSHCTX_INPROC, NULL, 0, &max));
    seen("size max", max);
    seen("MarshalInterface", IMarshal_MarshalInterface(m, s, &IID_IClassFactory, &one, MSHCTX_INPROC, NULL, 0));
    const DWORD n = marshal_bytes(s, b);
    printf("size %lu, form %lu\n", (unsigned long)n, (unsigned long)word(b, 4));
    seen("CoUnmarshalInterface", take(s, &u));
    seen("it is the object", u == U(&one));
    DROP(u);
    held("references");
    for (int i = 0; i < 2; i++) {
        ULARGE_INTEGER at = {.QuadPart = 99};
        IStream *body = memory();
        IMarshal_MarshalInterface(m, body, &IID_IClassFactory, &one, MSHCTX_INPROC, NULL, MSHLFLAGS_NORMAL);
        held("references of the body");
        rewind_stream(body);
        if (i)
            seen("its ReleaseMarshalData", IMarshal_ReleaseMarshalData(m, body));
        else
            seen("its UnmarshalInterface", IMarshal_UnmarshalInterface(m, body, &IID_IClassFactory, (void **)&u));
        IStream_Seek(body, (LARGE_INTEGER){0}, STREAM_SEEK_CUR, &at);
        seen("place after it", at.LowPart);
        DROP(u);
        held("references then");
    }
}

// ------------------------------------------------------------ the references of standard data

static DWORD standard_flags;
static void marshal_kind(void) {
    one.home = GetCurrentThreadId();
    seen("marshal", put(data[0], U(&one), standard_flags));
}
static void standard(DWORD model) {
    CoInitializeEx(NULL, model == COINIT_MULTITHREADED ? COINIT_APARTMENTTHREADED : COINIT_MULTITHREADED);
    for (int i = 0; i < 3; i++) {
        Home h;
        IUnknown *u = NULL;
        printf("%s\n", kinds[i].name);
        one.count = 1;
        data[0] = memory();
        standard_flags = kinds[i].flags;
        home_begin(&h, model, marshal_kind);
        held("references of the data");
        for (int k = 0; k < 2; k++) {
            seen("unmarshal", take(data[0], &u));
            held("references with the proxy");
            DROP(u);
            held("references without it");
        }
        seen("release", forget(data[0]));
        held("references then");
        home_end(&h);
        held("references after the apartment");
    }
}
static void standard_sta(void) { standard(COINIT_APARTMENTTHREADED); }
static void standard_mta(void) { standard(COINIT_MULTITHREADED); }

/// Data that is unmarshalled in the apartment that marshalled it.
static void at_home(void) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    for (int i = 0; i < 3; i++) {
        IUnknown *u = NULL;
        printf("%s\n", kinds[i].name);
        one.count = 1;
        data[0] = memory();
        seen("marshal", put(data[0], U(&one), kinds[i].flags));
        for (int k = 0; k < 2; k++) {
            seen("unmarshal", take(data[0], &u));
            seen("it is the object", u == U(&one));
            seen("references with it", (unsigned long)(one.count - 1));
            DROP(u);
            seen("references without it", (unsigned long)(one.count - 1));
        }
        seen("release", forget(data[0]));
        seen("references then", (unsigned long)(one.count - 1));
    }
}

// ------------------------------------------------------------ the end of an apartment

/// The home ends while its data and a proxy are there.
static void end_of_home(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int i = 0; i < 3; i++) {
        Home h;
        IUnknown *u = NULL, *more = NULL;
        printf("%s\n", kinds[i].name);
        one.count = 1;
        data[0] = memory();
        standard_flags = kinds[i].flags;
        home_begin(&h, COINIT_APARTMENTTHREADED, marshal_kind);
        if (i) seen("unmarshal", take(data[0], &u));
        held("references before");
        home_end(&h);
        held("references after");
        if (u) {
            seen("a call then", IUnknown_QueryInterface(u, &IID_IClassFactory, (void **)&more));
            DROP(more);
            DROP(u);
        }
        seen("unmarshal then", take(data[0], &u));
        DROP(u);
        seen("release then", forget(data[0]));
        held("references then");
    }
}

static HRESULT call_of(IUnknown *p, REFIID iid) {
    IUnknown *u = NULL;
    HRESULT hr = IUnknown_QueryInterface(p, iid, (void **)&u);
    DROP(u);
    return hr;
}
static DWORD user_model;
static DWORD WINAPI comes_back(void *unused UNUSED) {
    IUnknown *p = NULL;
    CoInitializeEx(NULL, user_model);
    seen("unmarshal", take(data[0], &p));
    seen("a call", call_of(p, &IID_IClassFactory));
    CoUninitialize();
    held("references after its apartment");
    seen("a call without an apartment", call_of(p, &IID_IClassFactory));
    CoInitializeEx(NULL, user_model);
    seen("a call in the next apartment", call_of(p, &IID_IClassFactory));
    seen("another call there", call_of(p, &IID_IStream));
    seen("Release there", IUnknown_Release(p));
    CoUninitialize();
    return 0;
}
/// A proxy is used after the apartment it was unmarshalled in.
static void end_of_user(DWORD home, DWORD user) {
    Home h;
    data[0] = memory();
    standard_flags = MSHLFLAGS_TABLESTRONG;
    user_model = user;
    home_begin(&h, home, marshal_kind);
    ends(start(comes_back, NULL));
    home_end(&h);
}
static void end_of_user_sta(void) { end_of_user(COINIT_MULTITHREADED, COINIT_APARTMENTTHREADED); }
static void end_of_user_mta(void) { end_of_user(COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED); }

/// What the call of `dying-apartment` is answered.
static void late_call(void) {
    dying_apartment();
    seen("the call to an apartment that ends", late_answer);
    seen("a call after it", call_of(proxy[1], &IID_IStream));
}

// ------------------------------------------------------------ calls

static void other_disconnects(void) {
    Home h;
    IUnknown *u = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    data[0] = memory();
    standard_flags = MSHLFLAGS_TABLESTRONG;
    home_begin(&h, COINIT_APARTMENTTHREADED, marshal_kind);
    seen("unmarshal", take(data[0], &u));
    seen("disconnect", CoDisconnectObject(U(&one), 0));
    seen("released on another thread", (unsigned long)one.strangers);
    held("references then");
    seen("released on another thread", (unsigned long)one.strangers);
    seen("a call then", call_of(u, &IID_IStream));
    seen("unmarshal then", take(data[0], &u));
    home_end(&h);
    seen("released on another thread", (unsigned long)one.strangers);
}

static LONG locks;
static HRESULT STDMETHODCALLTYPE counts_locks(IClassFactory *this UNUSED, BOOL lock UNUSED) {
    InterlockedIncrement(&locks);
    return S_FALSE;
}
static void marshal_factory(void) { put(data[0], U(&one), MSHLFLAGS_TABLESTRONG); }
static void proxy_answers(void) {
    Home h;
    IClassFactory *f = NULL;
    IUnknown *u = NULL;
    void *nothing = &u;
    thing_vtbl.LockServer = counts_locks;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    data[0] = memory();
    home_begin(&h, COINIT_APARTMENTTHREADED, marshal_factory);
    seen("unmarshal", take(data[0], &u));
    seen("QueryInterface for what the object has not", call_of(u, &IID_IStream));
    seen("QueryInterface for what nobody knows", call_of(u, &CLSID_Mine));
    seen("QueryInterface for the class factory", IUnknown_QueryInterface(u, &IID_IClassFactory, (void **)&f));
    if (!f) return;
    seen("LockServer", IClassFactory_LockServer(f, TRUE));
    seen("the object heard of it", (unsigned long)locks);
    seen("CreateInstance", IClassFactory_CreateInstance(f, NULL, &IID_IStream, &nothing));
    seen("it cleared the pointer", !nothing);
    nothing = &u;
    seen("CreateInstance with an outer object", IClassFactory_CreateInstance(f, U(&two), &IID_IStream, &nothing));
    seen("it cleared the pointer", !nothing);
    IClassFactory_Release(f);
    IUnknown_Release(u);
    home_end(&h);
}

// ------------------------------------------------------------ class objects and error objects

static DWORD revoke_cookie;
static void registers_one(void) {
    one.home = GetCurrentThreadId();
    seen("register", CoRegisterClassObject(&CLSID_Mine, U(&one), CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &revoke_cookie));
}
/// A class object is revoked by a thread of another apartment: when, and on
/// which thread, it is released.
static void revoke_from(DWORD home, DWORD other) {
    Home h;
    DWORD i;
    CoInitializeEx(NULL, other);
    home_begin(&h, home, registers_one);
    // Its thread serves nothing meanwhile.
    seen("suspended", SuspendThread(h.thread));
    seen("references of the registration", (unsigned long)(one.count - 1));
    seen("revoke", CoRevokeClassObject(revoke_cookie));
    seen("references at once", (unsigned long)(one.count - 1));
    seen("released on another thread", (unsigned long)one.strangers);
    ResumeThread(h.thread);
    CoWaitForMultipleHandles(0, 300, 1, &h.thread, &i);
    seen("references when its apartment serves", (unsigned long)(one.count - 1));
    home_end(&h);
    seen("references after the apartment", (unsigned long)(one.count - 1));
    seen("released on another thread", (unsigned long)one.strangers);
}
static void revoke_sta(void) { revoke_from(COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED); }
static void revoke_mta(void) { revoke_from(COINIT_MULTITHREADED, COINIT_APARTMENTTHREADED); }

static HANDLE go_on, went_on;
static HRESULT finds_mine(void) {
    IUnknown *u = NULL;
    HRESULT hr = CoGetClassObject(&CLSID_Mine, CLSCTX_INPROC_SERVER, NULL, &IID_IUnknown, (void **)&u);
    DROP(u);
    return hr;
}
static DWORD WINAPI owner_of_one(void *model) {
    CoInitializeEx(NULL, (DWORD)(ULONG_PTR)model);
    registers_one();
    SetEvent(went_on);
    WaitForSingleObject(go_on, INFINITE);
    seen("its apartment still finds it", finds_mine());
    seen("its own revoke", CoRevokeClassObject(revoke_cookie));
    seen("references then", (unsigned long)(one.count - 1));
    seen("its apartment finds it then", finds_mine());
    CoUninitialize();
    return 0;
}
static DWORD WINAPI revokes_without(void *unused UNUSED) {
    seen("revoke without an apartment", CoRevokeClassObject(revoke_cookie));
    seen("references", (unsigned long)(one.count - 1));
    return 0;
}
/// What another apartment's revoke has changed for the one that registered.
static void revoke_twice(void) {
    static const DWORD models[] = {COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
    go_on = event(), went_on = event();
    for (int i = 0; i < 2; i++) {
        printf("registered in %s\n", i ? "the MTA" : "an STA");
        one.count = 1;
        HANDLE t = start(owner_of_one, (void *)(ULONG_PTR)models[i]);
        WaitForSingleObject(went_on, INFINITE);
        ends(start(revokes_without, NULL));
        CoInitializeEx(NULL, models[!i]);
        if (one.count > 1) seen("revoke from another apartment", CoRevokeClassObject(revoke_cookie));
        seen("references", (unsigned long)(one.count - 1));
        SetEvent(go_on);
        ends(t);
        CoUninitialize();
    }
}

static void where(void) {
    APTTYPE kind;
    APTTYPEQUALIFIER more;
    IErrorInfo *e = NULL;
    seen("CoGetApartmentType in the error's Release", CoGetApartmentType(&kind, &more));
    seen("GetErrorInfo in it", GetErrorInfo(0, &e));
}
static DWORD WINAPI leaves_one(void *model) {
    CoInitializeEx(NULL, (DWORD)(ULONG_PTR)model);
    CoInitializeEx(NULL, (DWORD)(ULONG_PTR)model);
    SetErrorInfo(0, (IErrorInfo *)&one);
    seen("references of the error", (unsigned long)(one.count - 1));
    CoUninitialize();
    seen("references after the first CoUninitialize", (unsigned long)(one.count - 1));
    one.released = where;
    CoUninitialize();
    seen("references after CoUninitialize", (unsigned long)(one.count - 1));
    return 0;
}
/// A thread that was in an apartment ends with an error object.
static void error_ends(void) {
    ends(start(leaves_one, (void *)COINIT_APARTMENTTHREADED));
    seen("references after an STA's thread", (unsigned long)(one.count - 1));
    one.count = 1;
    ends(start(leaves_one, (void *)COINIT_MULTITHREADED));
    seen("references after an MTA's thread", (unsigned long)(one.count - 1));
}

// ------------------------------------------------------------ variants

static PROPVARIANT variant;
static void looks(void) {
    seen("its kind while the object is released", variant.vt);
    seen("the object is in it then", variant.punkVal == U(&one));
}
static void clears(void) {
    variant.vt = VT_UNKNOWN;
    variant.punkVal = U(&one);
    one.count = 2;
    one.released = looks;
    seen("PropVariantClear", PropVariantClear(&variant));
    seen("its kind", variant.vt);
    seen("the object is in it", variant.punkVal == U(&one));
    variant.vt = VT_UNKNOWN;
    variant.punkVal = U(&one);
    one.count = 2;
    one.released = looks;
    seen("VariantClear", VariantClear((VARIANTARG *)&variant));
    seen("its kind", variant.vt);
    seen("the object is in it", variant.punkVal == U(&one));
}

static const struct {
    const char *name;
    void (*run)(void);
} questions[] = {
    {"free-data", free_data},
    {"free-direct", free_direct},
    {"standard-sta", standard_sta},
    {"standard-mta", standard_mta},
    {"at-home", at_home},
    {"end-of-home", end_of_home},
    {"end-of-user-sta", end_of_user_sta},
    {"end-of-user-mta", end_of_user_mta},
    {"late-call", late_call},
    {"other-disconnects", other_disconnects},
    {"proxy-answers", proxy_answers},
    {"variant-clears", clears},
    {"revoke-sta", revoke_sta},
    {"revoke-mta", revoke_mta},
    {"revoke-twice", revoke_twice},
    {"error-ends", error_ends},
};

int main(int argc, char **argv) {
    for (size_t i = 0; i < sizeof questions / sizeof *questions; i++) {
        if (argc < 2)
            apart(questions[i].name);
        else if (!strcmp(argv[1], questions[i].name)) {
            part(questions[i].name, questions[i].run);
            fflush(stdout);
            TerminateProcess(GetCurrentProcess(), 0);
        }
    }
    puts("done");
    return 0;
}
