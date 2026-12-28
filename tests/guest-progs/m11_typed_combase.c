// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1481: what the typing of combase's apartments, marshal data, proxies,
// class objects and error objects found. Each part runs in a process of its
// own, which has twenty seconds: a lock that is never let go, or a call that is
// never answered, ends that part and no other.
//
// COM's rules, as Learn has them: a reference is given back once, on a thread
// of the object's apartment; normal marshal data is unmarshalled once; an
// object has one proxy in an apartment; a call is answered.
//
// With `ours`, also the parts that Windows' own COM does not pass (native run
// D2, 52150303458): it hangs or crashes where the program does what they do,
// or keeps an object that minwine releases.
#include "m11_typed.h"
#include "m11_typed_unload_server.h"

// ------------------------------------------------------------ an object that counts

typedef struct {
    IClassFactory f;
    LONG count;
    /// Run once, by the next AddRef and the next Release.
    void (*added)(void), (*released)(void);
    /// The thread that alone may release it, and how often another one did.
    DWORD home;
    LONG strangers;
    IUnknown *marshaler;
} Thing;

static HRESULT STDMETHODCALLTYPE thing_qi(IClassFactory *this, REFIID iid, void **out) {
    Thing *t = (Thing *)this;
    if (IsEqualIID(iid, &IID_IMarshal) && t->marshaler) return IUnknown_QueryInterface(t->marshaler, iid, out);
    if (IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IClassFactory)) {
        IClassFactory_AddRef(this);
        *out = this;
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE thing_addref(IClassFactory *this) {
    ULONG n = InterlockedIncrement(&((Thing *)this)->count);
    once(&((Thing *)this)->added);
    return n;
}
static ULONG STDMETHODCALLTYPE thing_release(IClassFactory *this) {
    Thing *t = (Thing *)this;
    if (t->home && t->home != GetCurrentThreadId()) InterlockedIncrement(&t->strangers);
    ULONG n = InterlockedDecrement(&t->count);
    once(&t->released);
    return n;
}
static HRESULT STDMETHODCALLTYPE thing_create(IClassFactory *this UNUSED, IUnknown *outer UNUSED, REFIID iid UNUSED, void **out) {
    *out = NULL;
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE thing_lock(IClassFactory *this UNUSED, BOOL lock UNUSED) { return S_OK; }
static IClassFactoryVtbl thing_vtbl = {thing_qi, thing_addref, thing_release, thing_create, thing_lock};
#define THING {.f = {&thing_vtbl}, .count = 1}

static Thing one = THING, two = THING;
#define U(t) ((IUnknown *)&(t)->f)

DEFINE_GUID(CLSID_Mine, 0x5a1c0de1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);

// ------------------------------------------------------------ threads and streams

/// A thread with an apartment that serves its calls until it is told to leave.
typedef struct {
    DWORD model;
    void (*begin)(void);
    HANDLE ready, leave, thread;
} Home;

static DWORD WINAPI home_main(void *data) {
    Home *h = data;
    DWORD i;
    CoInitializeEx(NULL, h->model);
    if (h->begin) h->begin();
    SetEvent(h->ready);
    CoWaitForMultipleHandles(0, INFINITE, 1, &h->leave, &i);
    CoUninitialize();
    return 0;
}
static void home_begin(Home *h, DWORD model, void (*begin)(void)) {
    *h = (Home){model, begin, event(), event(), NULL};
    h->thread = start(home_main, h);
    WaitForSingleObject(h->ready, INFINITE);
}
static int home_end(Home *h) {
    SetEvent(h->leave);
    return ends(h->thread);
}

static IStream *memory(void) {
    IStream *s = NULL;
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    return s;
}
static void rewind_stream(IStream *s) { IStream_Seek(s, (LARGE_INTEGER){0}, STREAM_SEEK_SET, NULL); }
static HRESULT put(IStream *s, IUnknown *u, DWORD flags) {
    rewind_stream(s);
    HRESULT hr = CoMarshalInterface(s, &IID_IUnknown, u, MSHCTX_INPROC, NULL, flags);
    rewind_stream(s);
    return hr;
}
static HRESULT take(IStream *s, IUnknown **out) {
    rewind_stream(s);
    return CoUnmarshalInterface(s, &IID_IUnknown, (void **)out);
}
static HRESULT forget(IStream *s) {
    rewind_stream(s);
    return CoReleaseMarshalData(s);
}

// ------------------------------------------------------------ class objects

static DWORD WINAPI finds_the_class(void *data UNUSED) {
    IUnknown *u = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CoGetClassObject(&CLSID_Mine, CLSCTX_INPROC_SERVER, NULL, &IID_IUnknown, (void **)&u);
    DROP(u);
    return 0;
}
static void bad_cookie(void) {
    CoRegisterClassObject(&CLSID_Mine, U(&one), CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, (DWORD *)16);
}
/// A crash in the caller's variable that the program catches holds up nobody.
static void crash_in_register(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    part("bad-cookie", bad_cookie);
    fails = 0; // the crash is the program's own
    expect("others-go-on", ends(start(finds_the_class, NULL)));
}

static HRESULT inner_answer = E_FAIL;
static void registers(void) {
    DWORD cookie;
    inner_answer = CoRegisterClassObject(&CLSID_Mine, U(&two), CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &cookie);
}
static DWORD WINAPI gets_it(void *data UNUSED) {
    DWORD cookie;
    IUnknown *u = NULL;
    CLSID id = CLSID_Mine;
    id.Data1++;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    CoRegisterClassObject(&id, U(&one), CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &cookie);
    one.added = registers;
    CoGetClassObject(&id, CLSCTX_INPROC_SERVER, NULL, &IID_IUnknown, (void **)&u);
    DROP(u);
    return 0;
}
/// The AddRef of a class object may register another one. Windows waits for
/// ever here.
static void addref_registers(void) {
    expect("get-answers", ends(start(gets_it, NULL)));
    expect("inner-registered", inner_answer == S_OK);
}

static void many_classes(void) {
    enum { N = 150 };
    DWORD cookie[N];
    int bad = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int i = 0; i < N; i++) {
        CLSID id = CLSID_Mine;
        id.Data1 += i;
        cookie[i] = 0;
        bad += CoRegisterClassObject(&id, U(&one), CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &cookie[i]) != S_OK;
    }
    expect("registered", !bad);
    for (int i = 0; i < N; i++) CoRevokeClassObject(cookie[i]);
    expect("given-back", one.count == 1);
}

static DWORD mine_cookie;
static void registers_mine(void) {
    one.home = GetCurrentThreadId();
    CoRegisterClassObject(&CLSID_Mine, U(&one), CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE, &mine_cookie);
}
/// A class object belongs to the apartment that registered it: another one's
/// revoke is S_OK and changes nothing (native run D3, 52155311013), and a
/// thread without one cannot (run D4, 52156716036).
static void revoke_elsewhere(void) {
    Home sta;
    home_begin(&sta, COINIT_APARTMENTTHREADED, registers_mine);
    result("revoke-without-apartment", CoRevokeClassObject(mine_cookie), CO_E_NOTINITIALIZED);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    result("revoke", CoRevokeClassObject(mine_cookie), S_OK);
    expect("still-registered", one.count == 2);
    home_end(&sta);
    expect("released-with-its-apartment", one.count == 1);
    expect("own-thread", !one.strangers);
}

// ------------------------------------------------------------ apartments

static HANDLE all_in;
static LONG refused;
static DWORD WINAPI enters(void *data UNUSED) {
    HRESULT hr = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    if (hr != S_OK) InterlockedIncrement(&refused);
    WaitForSingleObject(all_in, INFINITE);
    if (hr == S_OK) CoUninitialize();
    return 0;
}
static void many_apartments(void) {
    HANDLE t[100];
    all_in = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 100; i++) t[i] = start(enters, NULL);
    Sleep(300);
    SetEvent(all_in);
    int left = 0;
    for (int i = 0; i < 100; i++) left += !ends(t[i]);
    expect("all-entered", !refused && !left);
}

static IStream *data[2];
static HANDLE dying;
static IUnknown *proxy[2];
static HRESULT late_answer = S_OK;

static void marshal_two(void) {
    for (int i = 0; i < 2; i++) put(data[i], U(i ? &two : &one), MSHLFLAGS_NORMAL);
}
static void slow_end(void) {
    SetEvent(dying);
    Sleep(500);
}
static DWORD WINAPI calls_late(void *data UNUSED) {
    IUnknown *u = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    WaitForSingleObject(dying, INFINITE);
    // The object is asked: no proxy knows this answer.
    late_answer = IUnknown_QueryInterface(proxy[1], &IID_IStream, (void **)&u);
    return 0;
}
/// An apartment ends: it releases its objects, and while the first one's
/// Release runs, another thread calls the second. It gets an answer.
static void dying_apartment(void) {
    Home sta;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int i = 0; i < 2; i++) data[i] = memory();
    dying = event();
    home_begin(&sta, COINIT_APARTMENTTHREADED, marshal_two);
    for (int i = 0; i < 2; i++) result("unmarshal", take(data[i], &proxy[i]), S_OK);
    one.released = slow_end;
    HANDLE t = start(calls_late, NULL);
    expect("apartment-ends", home_end(&sta));
    expect("call-is-answered", ends(t));
    expect("answer-is-a-failure", FAILED(late_answer));
}

static HANDLE second_in, second_go;
static HRESULT second_answer = E_FAIL;
static DWORD WINAPI second_mta(void *unused UNUSED) {
    IUnknown *u = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    put(data[1], U(&two), MSHLFLAGS_NORMAL);
    SetEvent(second_in);
    WaitForSingleObject(second_go, INFINITE);
    second_answer = take(data[1], &u);
    DROP(u);
    CoUninitialize();
    return 0;
}
static HANDLE second;
static void begin_second(void) {
    second = start(second_mta, NULL);
    // Windows lets it in only when the first apartment has ended (native run
    // D2), so it is not waited for long.
    WaitForSingleObject(second_in, 2000);
}
static DWORD WINAPI first_mta(void *unused UNUSED) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    put(data[0], U(&one), MSHLFLAGS_NORMAL);
    one.released = begin_second;
    CoUninitialize();
    return 0;
}
/// The last thread of the multithreaded apartment leaves, and before it has
/// let go of everything a thread begins the next one: what that marshals is
/// its own.
static void next_mta(void) {
    for (int i = 0; i < 2; i++) data[i] = memory();
    second_in = event(), second_go = event();
    expect("first-ends", ends(start(first_mta, NULL)));
    SetEvent(second_go);
    expect("second-ends", ends(second));
    result("second-unmarshals", second_answer, S_OK);
    expect("first-released", one.count == 1);
    expect("second-released", two.count == 1);
}

static DWORD WINAPI unmarshals(void *unused UNUSED) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    take(data[0], &proxy[0]);
    CoUninitialize();
    return 0;
}
static HRESULT other_answer = S_OK;
static DWORD WINAPI uses_it(void *unused UNUSED) {
    IUnknown *u = NULL;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    other_answer = IUnknown_QueryInterface(proxy[0], &IID_IClassFactory, (void **)&u);
    DROP(u);
    CoUninitialize();
    return 0;
}
/// A proxy belongs to the apartment it was unmarshalled in, not to one that
/// begins after that has ended. Which failure it is, is minwine's.
static void other_apartment(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    data[0] = memory();
    put(data[0], U(&one), MSHLFLAGS_TABLESTRONG);
    expect("first", ends(start(unmarshals, NULL)));
    expect("second", ends(start(uses_it, NULL)));
    expect("not-its-proxy", FAILED(other_answer));
}

#ifdef _WIN64
/// m9_com_server.dll's plain class, whose DllCanUnloadNow goes by its objects.
DEFINE_GUID(CLSID_Server, 0x6d770001, 0, 0x4d77, 0x80, 0, 0, 0, 0, 0, 0, 1);
#define SERVER_KEY L"Software\\Classes\\CLSID\\{6d770001-0000-4d77-8000-000000000001}"

static void server_with(const WCHAR *model) {
    WCHAR path[MAX_PATH];
    HKEY k;
    GetModuleFileNameW(NULL, path, MAX_PATH);
    wcscpy(wcsrchr(path, '\\') + 1, L"m9_com_server.dll");
    RegCreateKeyExW(HKEY_LOCAL_MACHINE, SERVER_KEY L"\\InprocServer32", 0, NULL, 0, KEY_WRITE, NULL, &k, NULL);
    RegSetValueExW(k, NULL, 0, REG_SZ, (BYTE *)path, (DWORD)(2 * wcslen(path) + 2));
    RegSetValueExW(k, L"ThreadingModel", 0, REG_SZ, (BYTE *)model, (DWORD)(2 * wcslen(model) + 2));
    RegCloseKey(k);
}
static void server_gone(void) {
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, SERVER_KEY L"\\InprocServer32");
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, SERVER_KEY);
}

enum { MAKERS = 12, QI_TID = 23 };
static IUnknown *guests[MAKERS];
static HANDLE start_line;
static DWORD WINAPI creates(void *data) {
    IUnknown *u = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    // One that is not there first, so that all are equally fast afterwards.
    CoCreateInstance(&CLSID_Mine, NULL, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&u);
    WaitForSingleObject(start_line, INFINITE);
    result("made", CoCreateInstance(&CLSID_Server, NULL, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&guests[(ULONG_PTR)data]), S_OK);
    return 0;
}
/// Objects that want a single-threaded apartment, made in the multithreaded
/// one, share one that COM makes: Learn, "Choosing the Threading Model".
static void one_host(void) {
    HANDLE t[MAKERS];
    IUnknown *u;
    LONG first = 0;
    int same = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    server_with(L"Apartment");
    start_line = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < MAKERS; i++) t[i] = start(creates, (void *)(ULONG_PTR)i);
    Sleep(300);
    SetEvent(start_line);
    for (int i = 0; i < MAKERS; i++) ends(t[i]);
    // The server says which thread asks its objects, its `m9_state.qi_tid`.
    const LONG *state = (const LONG *)(void *)GetProcAddress(GetModuleHandleW(L"m9_com_server.dll"), "m9_state");
    for (int i = 0; i < MAKERS && guests[i]; i++) {
        IUnknown_QueryInterface(guests[i], &IID_IStream, (void **)&u);
        if (!i) first = state[QI_TID];
        same += state[QI_TID] == first;
    }
    expect("same-host", same == MAKERS);
    expect("not-this-thread", first != (LONG)GetCurrentThreadId());
    server_gone();
}
#endif

// ------------------------------------------------------------ marshal data

static IStream *own[2];
static IUnknown *got[2];
static int twice, wrong;

static void takes(int k) {
    got[k] = NULL;
    CoUnmarshalInterface(own[k], &IID_IUnknown, (void **)&got[k]);
}
static void takes0(int r UNUSED) { takes(0); }
static void takes1(int r UNUSED) { takes(1); }
static void one_datum(int r UNUSED) {
    put(data[0], U(&one), MSHLFLAGS_NORMAL);
    for (int k = 0; k < 2; k++) IStream_Clone(data[0], &own[k]);
}
static void one_taken(int r UNUSED) {
    twice += got[0] && got[1];
    for (int k = 0; k < 2; k++) {
        DROP(got[k]);
        IStream_Release(own[k]);
    }
    wrong += one.count != 1;
    one.count = 1;
}
/// Learn, CoUnmarshalInterface: normal data is unmarshalled once. Windows
/// gives it to both at one moment, or crashes.
static void taken_once(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    data[0] = memory();
    together(30000, takes0, takes1, one_datum, one_taken);
    expect("one-got-it", !twice);
    expect("count", !wrong);
}

static LONG lost;
static void puts_and_takes(int k) {
    IUnknown *u = NULL;
    for (int i = 0; i < 40000; i++) {
        if (put(own[k], U(&one), MSHLFLAGS_NORMAL) != S_OK || take(own[k], &u) != S_OK) InterlockedIncrement(&lost);
        DROP(u);
    }
}
static void puts0(int r UNUSED) { puts_and_takes(0); }
static void puts1(int r UNUSED) { puts_and_takes(1); }
/// The data of two threads for one object: each is good until it is used.
static void two_data(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int k = 0; k < 2; k++) own[k] = memory();
    together(1, puts0, puts1, NULL, NULL);
    expect("every-one-good", !lost);
    expect("count", one.count == 1);
}

static void takes_here(int r UNUSED) {
    got[0] = NULL;
    take(data[0], &got[0]);
}
static void disconnects(int r UNUSED) { CoDisconnectObject(U(&one), 0); }
static void datum(int r UNUSED) { put(data[0], U(&one), MSHLFLAGS_NORMAL); }
static void dropped(int r UNUSED) {
    DROP(got[0]);
    forget(data[0]);
    wrong += one.count != 1;
    one.count = 1;
}
/// The data is unmarshalled while the object is disconnected. Windows crashed in
/// one of ten runs (D10, 52178669410).
static void disconnect_meanwhile(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    data[0] = memory();
    together(60000, takes_here, disconnects, datum, dropped);
    expect("count", !wrong);
}

static DWORD WINAPI marshals_it(void *p) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    put(p, U(&one), MSHLFLAGS_NORMAL);
    SetEvent(second_in);
    WaitForSingleObject(all_in, INFINITE);
    CoUninitialize();
    return 0;
}
/// Learn, CoDisconnectObject: "disconnects all remote process connections".
static void disconnect_all(void) {
    enum { N = 12 };
    HANDLE t[N];
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    second_in = event();
    all_in = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < N; i++) {
        t[i] = start(marshals_it, memory());
        WaitForSingleObject(second_in, INFINITE);
    }
    expect("held", one.count == 1 + N);
    result("disconnect", CoDisconnectObject(U(&one), 0), S_OK);
    // An apartment's reference is given back by the apartment.
    SetEvent(all_in);
    for (int i = 0; i < N; i++) ends(t[i]);
    expect("let-go", one.count == 1);
}

static void many_data(void) {
    enum { N = 700 };
    IStream *s[N];
    int bad = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int i = 0; i < N; i++) bad += put(s[i] = memory(), U(&one), MSHLFLAGS_TABLESTRONG) != S_OK;
    expect("marshalled", !bad);
    for (int i = 0; i < N; i++) {
        forget(s[i]);
        IStream_Release(s[i]);
    }
    expect("given-back", one.count == 1);
}

enum { OBJECTS = 300 };
static Thing things[OBJECTS];
static IStream *streams[OBJECTS];
static int unmarshalled;
static void marshal_many(void) {
    for (int i = 0; i < OBJECTS; i++) {
        things[i] = (Thing)THING;
        unmarshalled += put(streams[i] = memory(), U(&things[i]), MSHLFLAGS_TABLESTRONG) != S_OK;
    }
}
/// COM's identity rule: one object, one IUnknown, for its proxies too.
static void many_proxies(void) {
    static IUnknown *p[OBJECTS], *again;
    Home sta;
    int bad = 0;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    home_begin(&sta, COINIT_APARTMENTTHREADED, marshal_many);
    expect("marshalled", !unmarshalled);
    for (int i = 0; i < OBJECTS; i++) bad += take(streams[i], &p[i]) != S_OK;
    expect("unmarshalled", !bad);
    bad = 0;
    for (int i = 0; i < OBJECTS; i++) {
        take(streams[i], &again);
        bad += !again || again != p[i];
        DROP(again);
        DROP(p[i]);
    }
    expect("one-identity", !bad);
    home_end(&sta);
}

static void takes_and_drops(int k) {
    IUnknown *u = NULL;
    for (int i = 0; i < 150000; i++) {
        if (take(own[k], &u) != S_OK) InterlockedIncrement(&lost);
        DROP(u);
    }
}
static void drops0(int r UNUSED) { takes_and_drops(0); }
static void drops1(int r UNUSED) { takes_and_drops(1); }
static void marshal_one(void) {
    one.home = GetCurrentThreadId();
    put(data[0], U(&one), MSHLFLAGS_TABLESTRONG);
}
/// One thread gets the apartment's proxy while another lets go of it.
static void one_proxy(void) {
    Home sta;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    data[0] = memory();
    home_begin(&sta, COINIT_APARTMENTTHREADED, marshal_one);
    for (int k = 0; k < 2; k++) IStream_Clone(data[0], &own[k]);
    together(1, drops0, drops1, NULL, NULL);
    expect("every-one-good", !lost);
    forget(data[0]);
    expect("apartment-ends", home_end(&sta));
    expect("count", one.count == 1);
}

/// Learn, "Single-Threaded Apartments": the object is called on its thread
/// alone, whoever releases the data.
static void release_elsewhere(void) {
    Home sta;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    data[0] = memory();
    home_begin(&sta, COINIT_APARTMENTTHREADED, marshal_one);
    result("release", forget(data[0]), S_OK);
    expect("apartment-ends", home_end(&sta));
    expect("own-thread", !one.strangers);
    expect("count", one.count == 1);
}

// ------------------------------------------------------------ the free-threaded marshaler

/// Learn, MSHLFLAGS and CoReleaseMarshalData: strong data holds the object
/// until it is released, weak data does not, normal data until it is
/// unmarshalled or released.
static void free_threaded(void) {
    static const struct {
        const char *name;
        DWORD flags;
        LONG holds;
    } kinds[] = {{"normal", MSHLFLAGS_NORMAL, 1}, {"strong", MSHLFLAGS_TABLESTRONG, 1}, {"weak", MSHLFLAGS_TABLEWEAK, 0}};
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CoCreateFreeThreadedMarshaler(U(&one), &one.marshaler);
    const LONG base = one.count;
    for (int i = 0; i < 3; i++) {
        IStream *s = memory();
        IUnknown *u = NULL;
        printf("%s: ", kinds[i].name);
        result("marshal", put(s, U(&one), kinds[i].flags), S_OK);
        printf("%s: ", kinds[i].name);
        expect("holds", one.count == base + kinds[i].holds);
        for (int k = 0; k < 2 && kinds[i].flags != MSHLFLAGS_NORMAL; k++) {
            printf("%s: ", kinds[i].name);
            result("unmarshal", take(s, &u), S_OK);
            DROP(u);
        }
        printf("%s: ", kinds[i].name);
        expect("holds-still", one.count == base + kinds[i].holds);
        forget(s);
        printf("%s: ", kinds[i].name);
        expect("released", one.count == base);
        one.count = base;
        IStream_Release(s);
    }
}

// ------------------------------------------------------------ error objects

static void sets_another(void) { SetErrorInfo(0, (IErrorInfo *)&two); }
static DWORD WINAPI leaves_an_error(void *unused UNUSED) {
    SetErrorInfo(0, (IErrorInfo *)&one);
    one.released = sets_another;
    return 0;
}
/// A thread ends with an error object, whose Release sets another one: the
/// thread keeps neither. Windows keeps the first one.
static void error_at_the_end(void) {
    expect("thread-ends", ends(start(leaves_an_error, NULL)));
    expect("first", one.count == 1);
    expect("second", two.count == 1);
}

static void still_there(void) {
    APTTYPE kind;
    APTTYPEQUALIFIER more;
    result("released-in-it", CoGetApartmentType(&kind, &more), S_OK);
}
static DWORD WINAPI leaves_the_apartment(void *model) {
    CoInitializeEx(NULL, (DWORD)(ULONG_PTR)model);
    SetErrorInfo(0, (IErrorInfo *)&one);
    one.released = still_there;
    CoUninitialize();
    expect("released", one.count == 1);
    return 0;
}
/// The thread's error object goes with its apartment (native runs D3 and D4).
static void error_and_apartment(void) {
    expect("sta-ends", ends(start(leaves_the_apartment, (void *)COINIT_APARTMENTTHREADED)));
    expect("mta-ends", ends(start(leaves_the_apartment, (void *)COINIT_MULTITHREADED)));
}

static ICreateErrorInfo *made;
static IErrorInfo *error;
static LONG torn;
enum { LONG_TEXT = 20000 };
static WCHAR as[LONG_TEXT + 1], bs[LONG_TEXT + 1];
static void sets_source(int r UNUSED) {
    for (int i = 0; i < 6000; i++) ICreateErrorInfo_SetSource(made, i & 1 ? as : bs);
}
static void gets_source(int r UNUSED) {
    for (int i = 0; i < 6000; i++) {
        BSTR b = NULL;
        if (IErrorInfo_GetSource(error, &b) != S_OK || !b || wcscmp(b, b[0] == 'a' ? as : bs)) InterlockedIncrement(&torn);
        SysFreeString(b);
    }
}
/// Two threads and one error object. Windows' own crashes.
static void error_strings(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (int i = 0; i < LONG_TEXT; i++) as[i] = 'a', bs[i] = 'b';
    CreateErrorInfo(&made);
    ICreateErrorInfo_QueryInterface(made, &IID_IErrorInfo, (void **)&error);
    ICreateErrorInfo_SetSource(made, as);
    together(1, sets_source, gets_source, NULL, NULL);
    expect("whole-strings", !torn);
}

// ------------------------------------------------------------ calls

static volatile LONG stop;
static LONG stray;
static DWORD WINAPI watches(void *unused UNUSED) {
    while (!stop) {
        HANDLE e[8];
        for (int i = 0; i < 8; i++) e[i] = event();
        for (int i = 0; i < 8; i++) {
            // Nobody sets it.
            if (WaitForSingleObject(e[i], 0) != WAIT_TIMEOUT) InterlockedIncrement(&stray);
            CloseHandle(e[i]);
        }
    }
    return 0;
}
static DWORD WINAPI wakes(void *s) {
    IUnknown *p = NULL, *u = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    take(s, &p);
    while (!stop) IUnknown_QueryInterface(p, &IID_IStream, (void **)&u);
    DROP(p);
    CoUninitialize();
    return 0;
}
static void marshal_other(void) { put(data[1], U(&two), MSHLFLAGS_NORMAL); }
/// A call's reply wakes the caller and nothing else, however the caller found
/// out that it is there.
static void replies(void) {
    Home mta;
    HANDLE t[3];
    IUnknown *p = NULL, *u = NULL;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    for (int i = 0; i < 2; i++) data[i] = memory();
    put(data[0], U(&one), MSHLFLAGS_NORMAL);
    home_begin(&mta, COINIT_MULTITHREADED, marshal_other);
    take(data[1], &p);
    t[0] = start(watches, NULL), t[1] = start(watches, NULL), t[2] = start(wakes, data[0]);
    const ULONGLONG until = GetTickCount64() + 4000;
    while (GetTickCount64() < until) IUnknown_QueryInterface(p, &IID_IStream, (void **)&u);
    stop = 1;
    DWORD i;
    CoWaitForMultipleHandles(COWAIT_WAITALL, 8000, 3, t, &i);
    expect("no-stray-wake", !stray);
    DROP(p);
    home_end(&mta);
}

// ------------------------------------------------------------ server DLLs

#ifdef _WIN64
static LONG not_made;
static volatile LONG at_work;
static void makes(int r UNUSED) {
    got[0] = NULL;
    if (CoCreateInstance(&CLSID_Server, NULL, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&got[0]) != S_OK)
        InterlockedIncrement(&not_made);
    at_work = 0;
}
static void frees(int r UNUSED) {
    while (at_work) CoFreeUnusedLibraries();
}
static void unload_all(int r UNUSED) {
    CoFreeUnusedLibraries();
    at_work = 1;
}
static void uses(int r UNUSED) {
    if (got[0]) refs(got[0]);
    DROP(got[0]);
}
/// A server is not unloaded under the activation that is using it.
static void unload(void) {
    server_with(L"Both");
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    together(3000, makes, frees, unload_all, uses);
    expect("every-one-made", !not_made);
    server_gone();
}
#endif

#ifdef _WIN64
#define UNLOAD_SERVER L"m11_typed_unload_server.dll"
#else
#define UNLOAD_SERVER L"m11_wow64_typed_unload_server.dll"
#endif
DEFINE_GUID(CLSID_Unload, 0x6d770002, 0, 0x4d77, 0x80, 0, 0, 0, 0, 0, 0, 1);
#define UNLOAD_KEY L"Software\\Classes\\CLSID\\{6d770002-0000-4d77-8000-000000000001}"
static HRESULT slowly_made;
static DWORD WINAPI makes_slowly(void *unused UNUSED) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    slowly_made = CoCreateInstance(&CLSID_Unload, NULL, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&got[0]);
    server_set(IS_MADE);
    CoUninitialize();
    return 0;
}
/// A server is asked whether it can go while it makes its first object, which it has not
/// counted yet. The object is there when the answer comes: the server stays.
static void asked_meanwhile(void) {
    WCHAR path[MAX_PATH];
    HKEY k;
    HANDLE all[SERVER_EVENTS];
    // They are there as long as this process.
    for (int i = 0; i < SERVER_EVENTS; i++) all[i] = server_event(i);
    GetModuleFileNameW(NULL, path, MAX_PATH);
    wcscpy(wcsrchr(path, '\\') + 1, UNLOAD_SERVER);
    RegCreateKeyExW(HKEY_LOCAL_MACHINE, UNLOAD_KEY L"\\InprocServer32", 0, NULL, 0, KEY_WRITE, NULL, &k, NULL);
    RegSetValueExW(k, NULL, 0, REG_SZ, (BYTE *)path, (DWORD)(2 * wcslen(path) + 2));
    RegSetValueExW(k, L"ThreadingModel", 0, REG_SZ, (BYTE *)L"Both", 10), RegCloseKey(k);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HANDLE t = start(makes_slowly, NULL);
    expect("it-is-being-made", WaitForSingleObject(all[IN_CREATE], 8000) == WAIT_OBJECT_0);
    CoFreeUnusedLibraries();
    // When the server was not asked at all.
    SetEvent(all[CAN_COUNT]);
    expect("ended", ends(t)), result("made", slowly_made, S_OK);
    const int there = GetModuleHandleW(UNLOAD_SERVER) != NULL;
    expect("the-server-stays", there);
    if (there) {
        expect("the-object-works", refs(got[0]) == 1);
        DROP(got[0]);
        // Windows waits some minutes before it unloads one.
        CoFreeUnusedLibraries(), ours("goes-afterwards", !GetModuleHandleW(UNLOAD_SERVER));
    }
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, UNLOAD_KEY L"\\InprocServer32"), RegDeleteKeyW(HKEY_LOCAL_MACHINE, UNLOAD_KEY);
}

// ------------------------------------------------------------ the parts

// ------------------------------------------------------------ PROPVARIANTs

static PROPVARIANT texts(const BSTR *b, int n) {
    PROPVARIANT v = {.vt = VT_VECTOR | VT_VARIANT};
    v.capropvar.cElems = n;
    v.capropvar.pElems = CoTaskMemAlloc(n * sizeof *v.capropvar.pElems);
    for (int i = 0; i < n; i++) v.capropvar.pElems[i] = (PROPVARIANT){.vt = VT_BSTR, .bstrVal = b[i]};
    return v;
}
static int is_text(BSTR b, BSTR not, const WCHAR *want) {
    return b && b != not && SysStringByteLen(b) == 2 * wcslen(want) && !memcmp(b, want, 2 * wcslen(want) + 2);
}
/// A BSTR is copied up to its first NUL, and an odd last byte becomes a unit
/// (native run D9, 52177297165), wherever it is.
static void variant_texts(void) {
    const BSTR b[] = {SysAllocStringLen(L"a\0b", 3), SysAllocStringByteLen("abc", 3), SysAllocStringLen(L"", 0), NULL};
    static const WCHAR *const want[] = {L"a", L"\x6261\x0063", L"", NULL};
    PROPVARIANT s, d;
    int one = 1, inside = 1, listed = 1;
    for (int i = 0; i < 4; i++) {
        s = (PROPVARIANT){.vt = VT_BSTR, .bstrVal = b[i]};
        one &= PropVariantCopy(&d, &s) == S_OK && (want[i] ? is_text(d.bstrVal, b[i], want[i]) : !d.bstrVal);
        PropVariantClear(&d);
    }
    s = texts(b, 4);
    one &= PropVariantCopy(&d, &s) == S_OK;
    for (int i = 0; i < 3; i++) inside &= is_text(d.capropvar.pElems[i].bstrVal, b[i], want[i]);
    PropVariantClear(&d);
    s = (PROPVARIANT){.vt = VT_VECTOR | VT_BSTR, .cabstr = {4, (BSTR *)b}};
    one &= PropVariantCopy(&d, &s) == S_OK;
    for (int i = 0; i < 3; i++) listed &= is_text(d.cabstr.pElems[i], b[i], want[i]);
    PropVariantClear(&d);
    expect("copied-to-the-nul", one);
    expect("in-a-variant", inside);
    expect("in-a-vector", listed);
}
static HRESULT copy_over(PROPVARIANT *d, PROPVARIANT s, int *kept) {
    PROPVARIANT was;
    memset(d, 0xCC, sizeof *d), was = *d;
    HRESULT hr = PropVariantCopy(d, &s);
    *kept = !memcmp(d, &was, sizeof was);
    return hr;
}
/// A type PROPVARIANT has not is refused, and the destination stays; what was
/// copied before it is let go; clearing takes all and tells of it (run D9).
static void variant_types(void) {
    PROPVARIANT d, v = {.vt = 0x7FFF};
    int kept;
    result("unknown", copy_over(&d, v, &kept), DISP_E_BADVARTYPE);
    expect("unknown-stays", kept);
    v.vt = VT_VARIANT;
    result("variant", copy_over(&d, v, &kept), STG_E_INVALIDPARAMETER);
    expect("variant-stays", kept);
    v = (PROPVARIANT){.vt = VT_BLOB, .blob = {5, NULL}};
    result("blob-without-bytes", copy_over(&d, v, &kept), STG_E_INVALIDPARAMETER);
    expect("blob-stays", kept);
    static LONG some[2] = {1, 2};
    v = (PROPVARIANT){.vt = VT_VECTOR | VT_I4, .cal = {0, some}};
    result("vector-of-none", copy_over(&d, v, &kept), S_OK);
    expect("no-block-for-it", !d.cal.pElems);
    v = (PROPVARIANT){.vt = VT_BYREF | VT_LPWSTR};
    result("reference-to-a-string", copy_over(&d, v, &kept), DISP_E_BADVARTYPE);
    v = (PROPVARIANT){.vt = VT_ARRAY | VT_I8, .parray = SafeArrayCreateVector(VT_I8, 0, 2)};
    result("array-of-64-bits", copy_over(&d, v, &kept), S_OK);
    expect("another-array", d.parray && d.parray != v.parray);
    result("array-cleared", PropVariantClear(&d), S_OK);
    PropVariantClear(&v);

    v = texts((BSTR[3]){0}, 3);
    for (int i = 0; i < 3; i++) v.capropvar.pElems[i] = (PROPVARIANT){.vt = VT_UNKNOWN, .punkVal = U(&one)};
    v.capropvar.pElems[1] = (PROPVARIANT){.vt = 0x7FFF};
    one.count = 3;
    result("vector-with-one", copy_over(&d, v, &kept), DISP_E_BADVARTYPE);
    expect("vector-stays", kept);
    expect("first-copy-let-go", one.count == 3);
    result("vector-cleared", PropVariantClear(&v), STG_E_INVALIDPARAMETER);
    expect("all-let-go", one.count == 1 && v.vt == VT_EMPTY);
}

/// A record's description that says what is asked of it.
static char asked[100];
static void asks(const char *what, int n) { snprintf(asked + strlen(asked), sizeof asked - strlen(asked), "%s(%d) ", what, n); }
static HRESULT STDMETHODCALLTYPE rec_qi(IClassFactory *this UNUSED, REFIID iid UNUSED, void **out) { return *out = NULL, E_NOINTERFACE; }
static ULONG STDMETHODCALLTYPE rec_addref(IClassFactory *this) { return asks("add", 1), thing_addref(this); }
static ULONG STDMETHODCALLTYPE rec_release(IClassFactory *this) { return asks("release", 1), thing_release(this); }
static HRESULT STDMETHODCALLTYPE rec_clear(void *this UNUSED, int *r) { return asks("clear", *r), *r = 0, S_OK; }
static HRESULT STDMETHODCALLTYPE rec_copy(void *this UNUSED, int *from, int *to) { return asks("copy", *from), asks("over", *to), *to = *from, S_OK; }
static HRESULT STDMETHODCALLTYPE rec_size(void *this UNUSED, ULONG *n) { return asks("size", 4), *n = 4, S_OK; }
static HRESULT STDMETHODCALLTYPE rec_no(void) { return asks("another", 0), E_NOTIMPL; }
static const void *const rec_vtbl[19] = {rec_qi, rec_addref, rec_release, rec_no, rec_clear, rec_copy, rec_no, rec_no, rec_size, rec_no,
                                         rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no};
static Thing described = {.f = {(IClassFactoryVtbl *)rec_vtbl}, .count = 1};
static BLOB bytes_of(const char *text) {
    BLOB b = {4, CoTaskMemAlloc(4)};
    return memcpy(b.pBlobData, text, 4), b;
}
/// The types that D1487 had left (native runs D12, 52181547404, and D27,
/// 52317025655).
static void variant_more(void) {
    PROPVARIANT d, v = {.vt = VT_RECORD};
    int kept, *r = CoTaskMemAlloc(4);
    *r = 3, v.pvarVal = (PROPVARIANT *)r, ((void **)&v.pvarVal)[1] = &described;
    result("record", copy_over(&d, v, &kept), S_OK);
    expect("as-windows-asks", !strcmp(asked, "size(4) copy(3) over(0) add(1) ") && (int *)d.pvarVal != r && *(int *)d.pvarVal == 3);
    *asked = 0;
    result("record-cleared", PropVariantClear(&d), S_OK);
    expect("cleared-and-let-go", !strcmp(asked, "clear(3) release(1) ") && described.count == 1 && d.vt == VT_EMPTY && !d.pvarVal);
    // Without a description a record is copied when it has no value.
    v = (PROPVARIANT){.vt = VT_RECORD}, v.pvarVal = (PROPVARIANT *)CoTaskMemAlloc(4);
    result("undescribed", copy_over(&d, v, &kept), E_INVALIDARG), expect("  it-stays", kept);
    result("undescribed-cleared", PropVariantClear(&v), S_OK);
    v = (PROPVARIANT){.vt = VT_RECORD};
    result("nothing-at-all", copy_over(&d, v, &kept), S_OK), expect("  a-record", d.vt == VT_RECORD && !d.pvarVal);
    v = (PROPVARIANT){.vt = VT_BSTR_BLOB, .blob = bytes_of("abc")};
    result("bytes", copy_over(&d, v, &kept), S_OK);
    expect("other-bytes", d.vt == VT_BSTR_BLOB && d.blob.pBlobData != v.blob.pBlobData && !memcmp(d.blob.pBlobData, "abc", 4));
    result("bytes-cleared", PropVariantClear(&d), S_OK);
    PropVariantClear(&v);
    BLOB *all = CoTaskMemAlloc(2 * sizeof *all);
    all[0] = bytes_of("abc"), all[1] = bytes_of("xyz");
    v = (PROPVARIANT){.vt = VT_VECTOR | VT_BSTR_BLOB, .cal = {2, (LONG *)all}};
    result("many-bytes", copy_over(&d, v, &kept), S_OK);
    const BLOB *b = (const BLOB *)d.cal.pElems;
    expect("other-many", b != all && b[1].cbSize == 4 && b[1].pBlobData != all[1].pBlobData && !memcmp(b[1].pBlobData, "xyz", 4));
    result("many-cleared", PropVariantClear(&d), S_OK);
    PropVariantClear(&v);
    // What cannot be copied, and is cleared.
    static const VARTYPE none[] = {VT_VARIANT, 0xFFFF, VT_BYREF | VT_CLSID, VT_BYREF | VT_ARRAY | VT_CLSID, VT_ARRAY | VT_CLSID};
    int refused = 1, cleared = 1;
    for (int i = 0; i < 5; i++) {
        v = (PROPVARIANT){.vt = none[i]};
        refused &= copy_over(&d, v, &kept) == (i ? DISP_E_BADVARTYPE : STG_E_INVALIDPARAMETER) && kept;
        cleared &= PropVariantClear(&v) == S_OK && v.vt == VT_EMPTY;
    }
    expect("not-copied", refused);
    expect("but-cleared", cleared);
}

static const Part parts[] = {
    {"variant-more", variant_more, 0},
    {"variant-texts", variant_texts, 0},
    {"variant-types", variant_types, 0},
    {"crash-in-register", crash_in_register, 0},
    {"addref-registers", addref_registers, 1},
    {"many-classes", many_classes, 0},
    {"revoke-elsewhere", revoke_elsewhere, 0},
    {"many-apartments", many_apartments, 0},
    {"dying-apartment", dying_apartment, 0},
    {"next-mta", next_mta, 0},
    {"other-apartment", other_apartment, 0},
    {"taken-once", taken_once, 1},
    {"two-data", two_data, 0},
    {"disconnect-meanwhile", disconnect_meanwhile, 1},
    {"disconnect-all", disconnect_all, 0},
    {"many-data", many_data, 0},
    {"many-proxies", many_proxies, 0},
    {"one-proxy", one_proxy, 0},
    {"release-elsewhere", release_elsewhere, 0},
    {"free-threaded", free_threaded, 0},
    {"error-at-the-end", error_at_the_end, 1},
    {"error-and-apartment", error_and_apartment, 0},
    {"error-strings", error_strings, 1},
    {"replies", replies, 0},
#ifdef _WIN64
    {"one-host", one_host, 0},
    {"unload", unload, 0},
#endif
    {"asked-meanwhile", asked_meanwhile, 0},
};

int main(int argc, char **argv) { return run_parts(parts, sizeof parts / sizeof *parts, argc, argv); }
