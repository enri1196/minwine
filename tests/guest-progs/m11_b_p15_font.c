// level: crt
// link: oleaut32 ole32 uuid gdi32 user32
//
// M11, P15 (D1320): the standard font of oleaut32 as Learn describes IFont:
// its properties, the handles they make, clones, the stream of [MS-OFORMS]
// 2.4.12, its IDispatch and what it tells its connection points.
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <olectl.h>
#include <stdio.h>
#include <string.h>

// The name, size and charset are left out: Wine has those of the font that
// the handle selects, which depends on the fonts it finds.
static void show(const char *what, IFont *f) {
    BOOL bold = 9, italic = 9, under = 9, strike = 9;
    short weight = -9;
    IFont_get_Bold(f, &bold);
    IFont_get_Italic(f, &italic);
    IFont_get_Underline(f, &under);
    IFont_get_Strikethrough(f, &strike);
    IFont_get_Weight(f, &weight);
    printf("%s: bold %d italic %d underline %d strike %d weight %d\n", what, bold, !!italic, under, strike, weight);
}

static void handle(const char *what, IFont *f) {
    HFONT h = NULL;
    LOGFONTW l;
    memset(&l, 0, sizeof l);
    HRESULT hr = IFont_get_hFont(f, &h);
    GetObjectW(h, sizeof l, &l);
    printf("%s: %lx height %ld width %ld weight %ld italic %d underline %d strike %d\n", what, (unsigned long)hr,
           (long)l.lfHeight, (long)l.lfWidth, (long)l.lfWeight, l.lfItalic, l.lfUnderline, l.lfStrikeOut);
}

static IFont *make(const WCHAR *name, LONGLONG size, SHORT weight, SHORT charset, BOOL italic, BOOL under, BOOL strike) {
    FONTDESC d = {sizeof d, (LPOLESTR)name, {{0}}, weight, charset, italic, under, strike};
    IFont *f = NULL;
    d.cySize.int64 = size;
    HRESULT hr = OleCreateFontIndirect(&d, &IID_IFont, (void **)&f);
    if (hr) printf("make: %lx\n", (unsigned long)hr);
    return f;
}

static void interfaces(IFont *f) {
    static const struct { const char *name; const IID *iid; } all[] = {
        {"IUnknown", &IID_IUnknown}, {"IFont", &IID_IFont}, {"IFontDisp", &IID_IFontDisp}, {"IDispatch", &IID_IDispatch},
        {"IPersistStream", &IID_IPersistStream}, {"IPersist", &IID_IPersist},
        {"IConnectionPointContainer", &IID_IConnectionPointContainer}, {"IStream", &IID_IStream}};
    IUnknown *first = NULL;
    IFont_QueryInterface(f, &IID_IUnknown, (void **)&first);
    for (unsigned i = 0; i < ARRAYSIZE(all); i++) {
        IUnknown *u = NULL, *same = NULL;
        HRESULT hr = IFont_QueryInterface(f, all[i].iid, (void **)&u);
        if (u) IUnknown_QueryInterface(u, &IID_IUnknown, (void **)&same);
        printf("%s: %lx one object %d\n", all[i].name, (unsigned long)hr, same == first);
        if (same) IUnknown_Release(same);
        if (u) IUnknown_Release(u);
    }
    IUnknown_Release(first);
}

static void properties(void) {
    IFont *f = make(L"Arial", 120000, 400, 0, FALSE, FALSE, FALSE);
    show("made", f);
    handle("made", f);
    interfaces(f);
    static const LONG sizes[] = {80000, 90000, 100000, 120000, 200000, 480000};
    for (unsigned i = 0; i < ARRAYSIZE(sizes); i++) {
        CY c;
        c.int64 = sizes[i];
        printf("size %lx ", (unsigned long)IFont_put_Size(f, c));
        show("is", f);
        handle("  so", f);
    }
    // The other weights become one of these on Windows: see font_own.
    static const short weights[] = {400, 700};
    for (unsigned i = 0; i < ARRAYSIZE(weights); i++) {
        printf("weight %lx ", (unsigned long)IFont_put_Weight(f, weights[i]));
        show("is", f);
    }
    IFont_put_Bold(f, FALSE);
    show("not bold", f);
    IFont_put_Bold(f, TRUE);
    show("bold", f);
    handle("bold", f);
    IFont_put_Italic(f, TRUE);
    IFont_put_Underline(f, TRUE);
    IFont_put_Strikethrough(f, TRUE);
    IFont_put_Charset(f, GREEK_CHARSET);
    IFont_put_Name(f, (BSTR)L"Times New Roman");
    show("all", f);
    handle("all", f);
    IFont_Release(f);
}

static void ratio(void) {
    IFont *f = make(L"Arial", 120000, 400, 0, FALSE, FALSE, FALSE);
    printf("ratio: %lx\n", (unsigned long)IFont_SetRatio(f, 1440, 2540));
    handle("twips", f);
    printf("ratio: %lx\n", (unsigned long)IFont_SetRatio(f, 96, 2540));
    handle("pixels", f);
    IFont_Release(f);
}

static void clones(void) {
    IFont *f = make(L"Arial", 100000, 400, 0, FALSE, TRUE, FALSE), *g = NULL;
    HFONT a = NULL, b = NULL;
    HRESULT hr = IFont_Clone(f, &g);
    printf("clone: %lx equal %lx\n", (unsigned long)hr, (unsigned long)IFont_IsEqual(f, g));
    IFont_get_hFont(f, &a);
    IFont_put_Italic(g, TRUE);
    IFont_get_hFont(g, &b);
    printf("changed: equal %lx, one handle %d\n", (unsigned long)IFont_IsEqual(f, g), a == b);
    show("first", f);
    show("second", g);
    printf("null: %lx %lx\n", (unsigned long)IFont_IsEqual(f, NULL), (unsigned long)IFont_Clone(f, NULL));
    printf("hold: %lx\n", (unsigned long)IFont_AddRefHfont(f, a));
    printf("let go: %lx\n", (unsigned long)IFont_ReleaseHfont(f, a));
    IFont_Release(g);
    IFont_Release(f);
}

static void to_start(IStream *s) {
    LARGE_INTEGER zero = {{0}};
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
}

static void streams(void) {
    IFont *f = make(L"T\x00e9st", 120000, 700, GREEK_CHARSET, TRUE, FALSE, TRUE), *g = NULL;
    IPersistStream *p = NULL, *q = NULL;
    IStream *s = NULL;
    CLSID id;
    ULARGE_INTEGER max;
    BYTE bytes[64];
    ULONG n = 0;
    IFont_QueryInterface(f, &IID_IPersistStream, (void **)&p);
    IPersistStream_GetClassID(p, &id);
    printf("class: %d\n", IsEqualGUID(&id, &CLSID_StdFont));
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    printf("save: %lx", (unsigned long)IPersistStream_Save(p, s, TRUE));
    to_start(s);
    IStream_Read(s, bytes, sizeof bytes, &n);
    for (ULONG i = 0; i < n; i++) printf(" %02x", bytes[i]);
    HRESULT hr = IPersistStream_GetSizeMax(p, &max);
    printf("\nmax: %lx enough %d\n", (unsigned long)hr, max.QuadPart >= n);
    g = make(L"Other", 80000, 400, 0, FALSE, TRUE, FALSE);
    IFont_QueryInterface(g, &IID_IPersistStream, (void **)&q);
    to_start(s);
    hr = IPersistStream_Load(q, s);
    printf("load: %lx equal %lx\n", (unsigned long)hr, (unsigned long)IFont_IsEqual(f, g));
    show("loaded", g);
    to_start(s);
    IStream_Write(s, "\x02", 1, NULL);
    to_start(s);
    printf("other version: %lx\n", (unsigned long)IPersistStream_Load(q, s));
    IPersistStream_Release(q);
    IPersistStream_Release(p);
    IFont_Release(g);
    IFont_Release(f);
    IStream_Release(s);
}

static void put(IFontDisp *d, DISPID id, VARIANT *v) {
    DISPID named = DISPID_PROPERTYPUT;
    DISPPARAMS p = {v, &named, 1, 1};
    printf("put %ld: %lx\n", (long)id,
           (unsigned long)IFontDisp_Invoke(d, id, &IID_NULL, 0x409, DISPATCH_PROPERTYPUT, &p, NULL, NULL, NULL));
}

static void dispatch(void) {
    static const WCHAR *names[] = {L"Name", L"Size", L"Bold", L"Italic", L"Underline", L"Strikethrough", L"Weight", L"Charset",
                                   L"nAmE", L"Missing"};
    IFont *f = make(L"Arial", 97500, 700, 0, FALSE, TRUE, FALSE);
    IFontDisp *d = NULL;
    IFont_QueryInterface(f, &IID_IFontDisp, (void **)&d);
    for (unsigned i = 0; i < ARRAYSIZE(names); i++) {
        DISPID id = 77;
        DISPPARAMS none = {NULL, NULL, 0, 0};
        VARIANT v, text;
        HRESULT hr = IFontDisp_GetIDsOfNames(d, &IID_NULL, (LPOLESTR *)&names[i], 1, 0x409, &id);
        printf("%ls: %lx %ld", names[i], (unsigned long)hr, (long)id);
        if (!hr) {
            VariantInit(&v);
            VariantInit(&text);
            hr = IFontDisp_Invoke(d, id, &IID_NULL, 0x409, DISPATCH_PROPERTYGET, &none, &v, NULL, NULL);
            VariantChangeTypeEx(&text, &v, 0x409, VARIANT_NOUSEROVERRIDE, VT_BSTR);
            printf(" get %lx type %d %ls", (unsigned long)hr, V_VT(&v), i % 8 ? V_BSTR(&text) : L"");
            VariantClear(&v);
            VariantClear(&text);
        }
        printf("\n");
    }
    VARIANT v;
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocString(L"Courier New");
    put(d, DISPID_FONT_NAME, &v);
    VariantClear(&v);
    V_VT(&v) = VT_CY;
    V_CY(&v).int64 = 110000;
    put(d, DISPID_FONT_SIZE, &v);
    V_VT(&v) = VT_BOOL;
    V_BOOL(&v) = VARIANT_FALSE;
    put(d, DISPID_FONT_BOLD, &v);
    V_BOOL(&v) = VARIANT_TRUE;
    put(d, DISPID_FONT_ITALIC, &v);
    V_VT(&v) = VT_I2;
    V_I2(&v) = 700;
    put(d, DISPID_FONT_WEIGHT, &v);
    V_I2(&v) = SYMBOL_CHARSET;
    put(d, DISPID_FONT_CHARSET, &v);
    show("put", f);
    IFontDisp_Release(d);
    IFont_Release(f);
}

// A listener for both of the font's connection points.
typedef struct {
    IPropertyNotifySink notify;
    IFontEventsDisp events;
    LONG refs;
} Sink;

static Sink sink;

static HRESULT WINAPI query(void *This, REFIID iid, void **out) {
    if (IsEqualIID(iid, &IID_IPropertyNotifySink)) *out = &sink.notify;
    else if (IsEqualIID(iid, &IID_IFontEventsDisp) || IsEqualIID(iid, &IID_IDispatch)) *out = &sink.events;
    else if (IsEqualIID(iid, &IID_IUnknown)) *out = This;
    else {
        *out = NULL;
        return E_NOINTERFACE;
    }
    sink.refs++;
    return S_OK;
}
static HRESULT WINAPI notify_query(IPropertyNotifySink *This, REFIID iid, void **out) { return query(This, iid, out); }
static ULONG WINAPI notify_addref(IPropertyNotifySink *This) { (void)This; return ++sink.refs; }
static ULONG WINAPI notify_release(IPropertyNotifySink *This) { (void)This; return --sink.refs; }
static HRESULT WINAPI notify_changed(IPropertyNotifySink *This, DISPID id) {
    (void)This;
    printf("  changed %ld\n", (long)id);
    return S_OK;
}
static HRESULT WINAPI notify_edit(IPropertyNotifySink *This, DISPID id) {
    (void)This;
    printf("  asked for %ld\n", (long)id);
    return S_OK;
}
static const IPropertyNotifySinkVtbl notify_vt = {notify_query, notify_addref, notify_release, notify_changed, notify_edit};

static HRESULT WINAPI events_query(IFontEventsDisp *This, REFIID iid, void **out) { return query(This, iid, out); }
static ULONG WINAPI events_addref(IFontEventsDisp *This) { (void)This; return ++sink.refs; }
static ULONG WINAPI events_release(IFontEventsDisp *This) { (void)This; return --sink.refs; }
static HRESULT WINAPI events_count(IFontEventsDisp *This, UINT *n) { (void)This; *n = 0; return S_OK; }
static HRESULT WINAPI events_info(IFontEventsDisp *This, UINT i, LCID l, ITypeInfo **out) {
    (void)This; (void)i; (void)l;
    *out = NULL;
    return E_NOTIMPL;
}
static HRESULT WINAPI events_ids(IFontEventsDisp *This, REFIID iid, LPOLESTR *names, UINT n, LCID l, DISPID *ids) {
    (void)This; (void)iid; (void)names; (void)n; (void)l; (void)ids;
    return E_NOTIMPL;
}
static HRESULT WINAPI events_invoke(IFontEventsDisp *This, DISPID id, REFIID iid, LCID l, WORD flags, DISPPARAMS *p,
                                    VARIANT *result, EXCEPINFO *e, UINT *wrong) {
    (void)This; (void)iid; (void)l; (void)result; (void)e; (void)wrong;
    printf("  event %ld flags %d arguments %u %u", (long)id, flags, p->cArgs, p->cNamedArgs);
    if (p->cArgs) printf(" type %d %ls", V_VT(p->rgvarg), V_VT(p->rgvarg) == VT_BSTR ? V_BSTR(p->rgvarg) : L"");
    printf("\n");
    return S_OK;
}
static const IFontEventsDispVtbl events_vt = {events_query, events_addref, events_release, events_count, events_info, events_ids, events_invoke};

static void listeners(void) {
    IFont *f = make(L"Arial", 120000, 400, 0, FALSE, FALSE, FALSE);
    IConnectionPointContainer *c = NULL;
    IConnectionPoint *a = NULL, *b = NULL, *none = NULL;
    IConnectionPointContainer *back = NULL;
    DWORD ca = 0, cb = 0;
    IID iid;
    CY size;
    sink.notify.lpVtbl = (IPropertyNotifySinkVtbl *)&notify_vt;
    sink.events.lpVtbl = (IFontEventsDispVtbl *)&events_vt;
    IFont_QueryInterface(f, &IID_IConnectionPointContainer, (void **)&c);
    printf("points: %lx", (unsigned long)IConnectionPointContainer_FindConnectionPoint(c, &IID_IPropertyNotifySink, &a));
    printf(" %lx", (unsigned long)IConnectionPointContainer_FindConnectionPoint(c, &IID_IFontEventsDisp, &b));
    printf(" %lx %d\n", (unsigned long)IConnectionPointContainer_FindConnectionPoint(c, &IID_IStream, &none), none != NULL);
    IConnectionPoint_GetConnectionInterface(a, &iid);
    printf("interface: %d\n", IsEqualIID(&iid, &IID_IPropertyNotifySink));
    IConnectionPoint_GetConnectionPointContainer(a, &back);
    printf("container: %d\n", back == c);
    IConnectionPointContainer_Release(back);
    printf("advise: %lx", (unsigned long)IConnectionPoint_Advise(a, (IUnknown *)&sink.notify, &ca));
    printf(" %lx cookies %d\n", (unsigned long)IConnectionPoint_Advise(b, (IUnknown *)&sink.events, &cb), ca != 0 && cb != 0);
    printf("name\n");
    IFont_put_Name(f, (BSTR)L"Courier New");
    printf("size\n");
    size.int64 = 90000;
    IFont_put_Size(f, size);
    printf("italic\n");
    IFont_put_Italic(f, TRUE);
    printf("underline\n");
    IFont_put_Underline(f, TRUE);
    printf("strike\n");
    IFont_put_Strikethrough(f, TRUE);
    printf("weight\n");
    IFont_put_Weight(f, 700);
    printf("bold\n");
    IFont_put_Bold(f, FALSE);
    printf("charset\n");
    IFont_put_Charset(f, 2);
    printf("unadvise: %lx", (unsigned long)IConnectionPoint_Unadvise(a, ca));
    printf(" %lx\n", (unsigned long)IConnectionPoint_Unadvise(b, cb));
    IFont_put_Italic(f, FALSE);
    printf("references left: %ld\n", (long)sink.refs);
    IConnectionPoint_Release(a);
    IConnectionPoint_Release(b);
    IConnectionPointContainer_Release(c);
    printf("last: %lu\n", (unsigned long)IFont_Release(f));
}

static void creating(void) {
    IFont *f = NULL;
    FONTDESC d = {sizeof d, (LPOLESTR)L"Arial", {{120000}}, 400, 0, 0, 0, 0};
    void *none = &d;
    printf("no place: %lx\n", (unsigned long)OleCreateFontIndirect(&d, &IID_IFont, NULL));
    printf("no such interface: %lx %d\n", (unsigned long)OleCreateFontIndirect(&d, &IID_IStream, &none), none != NULL);
    HRESULT hr = CoCreateInstance(&CLSID_StdFont, NULL, CLSCTX_INPROC_SERVER, &IID_IFont, (void **)&f);
    printf("class: %lx %d\n", (unsigned long)hr, f != NULL);
    if (f) IFont_Release(f);
}

int main(void) {
    CoInitialize(NULL);
    creating();
    properties();
    ratio();
    clones();
    streams();
    dispatch();
    listeners();
    CoUninitialize();
    return 0;
}
