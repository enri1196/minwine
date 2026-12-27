// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1480: an observation-only probe for a native run. It says what this
// system does where Learn says nothing and D1480 has only inferred it: a stream
// whose caller's buffer is bad, whose HGLOBAL the program made smaller, that is
// copied onto itself; a message filter registered from another one's AddRef;
// the references of the free-threaded marshaler's data; and for D1481 an
// enumerator whose Next fails, and the references a method takes on the object
// that aggregates its own. m11_typed_com.c, run beside it, says what several
// threads do to one stream.
#define main checks_of_objects
#include "m11_typed_object.c"
#undef main

static LARGE_INTEGER by(LONGLONG v) { return (LARGE_INTEGER){.QuadPart = v}; }

static ULONG place(IStream *s) {
    ULARGE_INTEGER at = {.QuadPart = 99};
    IStream_Seek(s, by(0), STREAM_SEEK_CUR, &at);
    return at.LowPart;
}
static ULONG length(IStream *s) {
    STATSTG st = {0};
    IStream_Stat(s, &st, STATFLAG_NONAME);
    return st.cbSize.LowPart;
}

static IStream *stream;
static void *const bad = (void *)16;

static void bad_read(void) { observe("bad read answers", IStream_Read(stream, bad, 4, NULL)); }
static void bad_write(void) { observe("bad write answers", IStream_Write(stream, bad, 4, NULL)); }
static void no_target(void) {
    observe("copy to NULL answers", IStream_CopyTo(stream, NULL, (ULARGE_INTEGER){.QuadPart = 4}, NULL, NULL));
}
static void no_iid(void) {
    void *out = NULL;
    observe("QueryInterface without an IID answers", IStream_QueryInterface(stream, NULL, &out));
}
static void after(const char *what) {
    printf("after %s: ", what);
    observe("place", place(stream));
    observe("size", length(stream));
}

static void bad_buffers(void) {
    CreateStreamOnHGlobal(NULL, TRUE, &stream);
    IStream_Write(stream, "0123456789", 10, NULL);
    IStream_Seek(stream, by(2), STREAM_SEEK_SET, NULL);
    part("bad read", bad_read);
    after("bad read");
    IStream_Seek(stream, by(8), STREAM_SEEK_SET, NULL);
    part("bad write", bad_write);
    after("bad write");
    IStream_Seek(stream, by(2), STREAM_SEEK_SET, NULL);
    part("copy to NULL", no_target);
    after("copy to NULL");
    part("no IID", no_iid);
    observe("references after all this", refs(stream));
}

static void smaller(void) {
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, 64), now = NULL;
    IStream *s = NULL;
    char b[64];
    ULONG n = 99;
    CreateStreamOnHGlobal(h, FALSE, &s);
    now = GlobalReAlloc(h, 4, GMEM_MOVEABLE);
    check("same handle", now == h);
    observe("size over a smaller HGLOBAL", length(s));
    observe("read of 8 over 4 answers", IStream_Read(s, b, 8, &n));
    observe("read of 8 over 4 gives", n);
    observe("place after it", place(s));
    IStream_Release(s);
    GlobalFree(h);
}

static void itself(void) {
    IStream *s = NULL;
    char b[17] = "";
    ULARGE_INTEGER got = {.QuadPart = 99}, put = {.QuadPart = 99};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    IStream_Write(s, "pear", 4, NULL);
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    observe("copy to itself answers", IStream_CopyTo(s, s, (ULARGE_INTEGER){.QuadPart = 4}, &got, &put));
    observe("copy to itself read", got.LowPart);
    observe("copy to itself wrote", put.LowPart);
    observe("copy to itself place", place(s));
    observe("copy to itself size", length(s));
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    IStream_Read(s, b, 16, NULL);
    printf("copy to itself bytes: \"%s\"\n", b);
    IStream_Release(s);
}

// ------------------------------------------------------------ an object that counts

typedef struct {
    IMessageFilter f;
    LONG count;
    void (*then)(void);
    IUnknown *marshaler;
} Thing;

static HRESULT STDMETHODCALLTYPE thing_qi(IMessageFilter *this, REFIID iid, void **out) {
    Thing *t = (Thing *)this;
    if (IsEqualIID(iid, &IID_IMarshal) && t->marshaler) return IUnknown_QueryInterface(t->marshaler, iid, out);
    if (IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IMessageFilter)) {
        IMessageFilter_AddRef(this);
        *out = this;
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE thing_addref(IMessageFilter *this) {
    Thing *t = (Thing *)this;
    ULONG n = InterlockedIncrement(&t->count);
    void (*then)(void) = t->then;
    t->then = NULL;
    if (then) then();
    return n;
}
static ULONG STDMETHODCALLTYPE thing_release(IMessageFilter *this) { return InterlockedDecrement(&((Thing *)this)->count); }
static DWORD STDMETHODCALLTYPE thing_in(IMessageFilter *this UNUSED, DWORD kind UNUSED, HTASK task UNUSED, DWORD passed UNUSED,
                                        LPINTERFACEINFO info UNUSED) {
    return SERVERCALL_ISHANDLED;
}
static DWORD STDMETHODCALLTYPE thing_retry(IMessageFilter *this UNUSED, HTASK task UNUSED, DWORD passed UNUSED, DWORD why UNUSED) {
    return (DWORD)-1;
}
static DWORD STDMETHODCALLTYPE thing_pending(IMessageFilter *this UNUSED, HTASK task UNUSED, DWORD passed UNUSED,
                                             DWORD kind UNUSED) {
    return PENDINGMSG_WAITDEFPROCESS;
}
static IMessageFilterVtbl vtbl = {thing_qi, thing_addref, thing_release, thing_in, thing_retry, thing_pending};

static Thing first = {{&vtbl}, 1, NULL, NULL}, second = {{&vtbl}, 1, NULL, NULL};
static IMessageFilter *inner;

static void take_filter(void) { observe("filter: the inner call answers", CoRegisterMessageFilter(NULL, &inner)); }
static unsigned long which(IMessageFilter *f) { return f == &first.f ? 1 : f == &second.f ? 2 : f ? 9 : 0; }

static void filters(void) {
    IMessageFilter *outer = NULL, *last = NULL;
    CoRegisterMessageFilter(&first.f, NULL);
    observe("filter: references of a registered one", (unsigned long)first.count);
    second.then = take_filter;
    observe("filter: the outer call answers", CoRegisterMessageFilter(&second.f, &outer));
    observe("filter: the outer call's old one", which(outer));
    observe("filter: the inner call's old one", which(inner));
    observe("filter: references of the first", (unsigned long)first.count);
    observe("filter: references of the second", (unsigned long)second.count);
    CoRegisterMessageFilter(NULL, &last);
    observe("filter: the one that was left", which(last));
}

// ------------------------------------------------------------ the free-threaded marshaler

static DWORD marshal_flags;

/// The references that marshalling, two unmarshals and the release of the data
/// leave on the object, over those it had.
static void marshaled(void) {
    static Thing things[3] = {{{&vtbl}, 1, NULL, NULL}, {{&vtbl}, 1, NULL, NULL}, {{&vtbl}, 1, NULL, NULL}};
    static int next;
    Thing *t = &things[next++];
    IStream *s = NULL;
    IUnknown *u = NULL;
    CoCreateFreeThreadedMarshaler((IUnknown *)&t->f, &t->marshaler);
    const LONG base = t->count;
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    observe("CoMarshalInterface", CoMarshalInterface(s, &IID_IMessageFilter, (IUnknown *)&t->f, MSHCTX_INPROC, NULL, marshal_flags));
    observe("size", length(s));
    observe("references", (unsigned long)(t->count - base));
    // Normal data is unmarshalled once or released, never both.
    for (int i = 0; i < 2 && marshal_flags != MSHLFLAGS_NORMAL; i++) {
        IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
        observe("CoUnmarshalInterface", CoUnmarshalInterface(s, &IID_IMessageFilter, (void **)&u));
        observe("references", (unsigned long)(t->count - base));
        DROP(u);
        observe("references after Release", (unsigned long)(t->count - base));
    }
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    observe("CoReleaseMarshalData", CoReleaseMarshalData(s));
    observe("references", (unsigned long)(t->count - base));
    IStream_Release(s);
}

// ------------------------------------------------------------ enumerators and aggregated objects

/// A Next of two whose second item there is no memory for: with `then` run in
/// the AddRef of the first one's sink.
static void next_without_memory(void (*then)(void)) {
    IDataAdviseHolder *holder = NULL;
    DVTARGETDEVICE *small = calloc(1, 32), *large = calloc(1, 1 << 20);
    STATDATA got[2];
    ULONG n = 9;
    DWORD id = 0;
    small->tdSize = 32;
    large->tdSize = 1 << 20;
    CreateDataAdviseHolder(&holder);
    for (int i = 0; i < 3; i++) {
        FORMATETC f = {CF_TEXT, i == 1 ? large : i == 0 ? small : NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};
        observe("next: Advise", IDataAdviseHolder_Advise(holder, NULL, &f, 0, &sink.s, &id));
    }
    observe("next: EnumAdvise", IDataAdviseHolder_EnumAdvise(holder, &list));
    memset(got, 0xCC, sizeof got);
    const LONG before = sink.count;
    sink.then = then;
    HRESULT hr = IEnumSTATDATA_Next(list, 2, got, &n);
    give_back();
    observe("next: without memory", hr);
    observe("next: count", n);
    observe("next: references more", (unsigned long)(sink.count - before));
    observe("next: first sink is 0", !got[0].pAdvSink);
    observe("next: first sink is as it was", (ULONG_PTR)got[0].pAdvSink == (ULONG_PTR)0xCCCCCCCCCCCCCCCCull);
    observe("next: first device is 0", !got[0].formatetc.ptd);
    observe("next: second sink is as it was", (ULONG_PTR)got[1].pAdvSink == (ULONG_PTR)0xCCCCCCCCCCCCCCCCull);
    // Where it is now: the first item has a device of 32 bytes, the second one
    // of 1 MiB, the third none.
    if (FAILED(hr)) {
        memset(got, 0, sizeof got);
        observe("next: again", IEnumSTATDATA_Next(list, 1, got, &n));
        observe("next: again, device", got[0].formatetc.ptd ? got[0].formatetc.ptd->tdSize : 0);
    }
}
static void next_alone(void) { next_without_memory(exhaust); }
static void next_and_skip(void) { next_without_memory(exhaust_and_skip); }

static void a_part_of_another(void) {
    static OLECHAR name[] = L"Set", arg[] = L"v";
    static PARAMDATA param = {arg, VT_I4};
    static METHODDATA method = {name, &param, 7, 3, CC_STDCALL, 1, DISPATCH_METHOD, VT_EMPTY};
    static INTERFACEDATA data = {&method, 1};
    static Outer handled = {&outer_vtbl, 1, 1, 0, NULL};
    ITypeInfo *info = NULL;
    IDispatch *d = NULL;
    IOleObject *o = NULL;
    VARIANTARG v = {.vt = VT_DISPATCH, .pdispVal = &five};
    DISPPARAMS p = {&v, NULL, 1, 0};
    CreateDispTypeInfo(&data, LOCALE_USER_DEFAULT, &info);
    observe("part: CreateStdDispatch", CreateStdDispatch((IUnknown *)&outer, &outer, info, &outer.dispatch));
    outer_qi(&outer, &IID_IDispatch, (void **)&d);
    int before = outer.adds;
    observe("part: Invoke", IDispatch_Invoke(d, 7, &zero_guid, LOCALE_USER_DEFAULT, DISPATCH_METHOD, &p, NULL, NULL, NULL));
    observe("part: AddRefs of the outer object by Invoke", (unsigned long)(outer.adds - before));
    outer_release(&outer);
    lets_go = 1;
    observe("part: Invoke that lets go", IDispatch_Invoke(d, 7, &zero_guid, LOCALE_USER_DEFAULT, DISPATCH_METHOD, &p, NULL, NULL, NULL));
    observe("part: the outer object was there for the method", set_alive);

    observe("part: OleCreateDefaultHandler",
            OleCreateDefaultHandler(&zero_guid, (IUnknown *)&handled, &IID_IUnknown, (void **)&handled.dispatch));
    IUnknown_QueryInterface(handled.dispatch, &IID_IOleObject, (void **)&o);
    CLSID c;
    before = handled.adds;
    observe("part: GetUserClassID", IOleObject_GetUserClassID(o, &c));
    observe("part: AddRefs by GetUserClassID", (unsigned long)(handled.adds - before));
    before = handled.adds;
    observe("part: SetClientSite", IOleObject_SetClientSite(o, NULL));
    observe("part: AddRefs by SetClientSite", (unsigned long)(handled.adds - before));
    before = handled.adds;
    observe("part: Close", IOleObject_Close(o, OLECLOSE_NOSAVE));
    observe("part: AddRefs by Close", (unsigned long)(handled.adds - before));
}

int main(void) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    bad_buffers();
    part("smaller", smaller);
    part("itself", itself);
    part("filters", filters);
    static const struct {
        const char *name;
        DWORD flags;
    } kinds[] = {{"normal", MSHLFLAGS_NORMAL}, {"table strong", MSHLFLAGS_TABLESTRONG}, {"table weak", MSHLFLAGS_TABLEWEAK}};
    for (int i = 0; i < 3; i++) {
        printf("-- %s\n", kinds[i].name);
        marshal_flags = kinds[i].flags;
        part(kinds[i].name, marshaled);
    }
    part("next without memory", next_alone);
    part("next without memory, and a skip", next_and_skip);
    part("a part of another object", a_part_of_another);
    puts("done");
    return 0;
}
