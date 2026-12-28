// level: crt
// link: ole32 oleaut32 gdi32 user32 uuid
//
// M11, D1491: what the typing of oleaut32's font and picture found. Each part
// runs in a process of its own, which has twenty seconds (m11_typed.h).
//
// The answers of Windows are those of native runs D24 (52278536349,
// m11_typed_font_probe and m11_typed_picture_probe), D25 (52299831369, this
// program and m11_typed_controls_probe) , D26 (52313319036, this program and
// m11_typed_rest_probe) and D27 (52317025655, this program and
// m11_typed_last_probe). `ours` is what we do and Windows does not, or has not
// shown.
#include "m11_typed.h"
#include <ocidl.h>
#include <oleauto.h>
#include <olectl.h>
DEFINE_GUID(CLSID_StdFont, 0x0be35203, 0x8f91, 0x11ce, 0x9d, 0xe3, 0x00, 0xaa, 0x00, 0x4b, 0xb8, 0x51);

#define COUNT(a) (sizeof(a) / sizeof *(a))
static const GUID none_id;
#undef GUID_NULL
#define GUID_NULL none_id
static void *const nowhere = (void *)16;
static LONG objects(void) { return (LONG)GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS); }
static LONG blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    LONG n = 0;
    while (HeapWalk(GetProcessHeap(), &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    return n;
}

// ------------------------------------------------------------ streams

static IStream *stream_of(const void *b, ULONG n) {
    IStream *s = NULL;
    LARGE_INTEGER zero = {{0}};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    if (n) IStream_Write(s, b, n, NULL);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    return s;
}
static HRESULT load_into(IPersistStream *p, const void *b, ULONG n) {
    IStream *s = stream_of(b, n);
    HRESULT hr = IPersistStream_Load(p, s);
    IStream_Release(s);
    return hr;
}

// ------------------------------------------------------------ a font and who listens

static IFont *font;
static IPersistStream *saver;
static IFont *make(const WCHAR *name, LONGLONG size) {
    FONTDESC d = {sizeof d, (LPOLESTR)name, {{0}}, 400, 0, FALSE, FALSE, FALSE};
    IFont *f = NULL;
    d.cySize.int64 = size;
    OleCreateFontIndirect(&d, &IID_IFont, (void **)&f);
    return f;
}
static LOGFONTW logfont(IFont *f) {
    HFONT h = NULL;
    LOGFONTW l;
    memset(&l, 0, sizeof l);
    IFont_get_hFont(f, &h), GetObjectW(h, sizeof l, &l);
    return l;
}
static LONGLONG size_of(IFont *f) {
    CY c = {{0}};
    IFont_get_Size(f, &c);
    return c.int64;
}
static int named(IFont *f, const WCHAR *name) {
    BSTR b = NULL;
    IFont_get_Name(f, &b);
    const int same = b && !wcscmp(b, name);
    if (!same) printf("  [%ls]\n", b ? b : L"(NULL)");
    SysFreeString(b);
    return same;
}

static char calls[600];
static void said(const char *what) {
    if (strlen(calls) + strlen(what) + 2 < sizeof calls) strcat(strcat(calls, *calls ? " " : ""), what);
}
static void called(const char *what, const char *want) {
    printf("%s: %s", what, strcmp(calls, want) ? "FAIL" : "ok\n");
    if (strcmp(calls, want)) printf(" (%s, not %s)\n", *calls ? calls : "nothing", want), fails++;
    fflush(stdout);
    *calls = 0;
}
typedef struct {
    const void *vtbl;
    const char *name;
    LONG refs;
    void (*then)(void);
} Sink;
static HRESULT STDMETHODCALLTYPE sink_qi(Sink *s, REFIID iid, void **out) {
    const int events = IsEqualIID(iid, &IID_IFontEventsDisp) || IsEqualIID(iid, &IID_IDispatch);
    const int ok = IsEqualIID(iid, &IID_IUnknown) || (*s->name == 'e' ? events : IsEqualIID(iid, &IID_IPropertyNotifySink));
    *out = ok ? s : NULL;
    if (ok) InterlockedIncrement(&s->refs);
    return ok ? S_OK : E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE sink_addref(Sink *s) { return InterlockedIncrement(&s->refs); }
static ULONG STDMETHODCALLTYPE sink_release(Sink *s) { return InterlockedDecrement(&s->refs); }
static HRESULT hears(Sink *s, LONG id, const WCHAR *text) {
    char b[60];
    snprintf(b, sizeof b, "%s:%ld%ls", s->name, id, text);
    said(b), once(&s->then);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE sink_changed(Sink *s, DISPID id) { return hears(s, id, L""); }
static HRESULT STDMETHODCALLTYPE sink_no(void) { return said("other"), E_NOTIMPL; }
static const void *const notify_vtbl[] = {sink_qi, sink_addref, sink_release, sink_changed, sink_no};
static HRESULT STDMETHODCALLTYPE sink_invoke(Sink *s, DISPID id, REFIID iid UNUSED, LCID lcid, WORD flags, DISPPARAMS *p, VARIANT *r,
                                             EXCEPINFO *e, UINT *wrong) {
    if (lcid || flags != DISPATCH_METHOD || r || e || wrong || p->cArgs != 1 || p->rgvarg->vt != VT_BSTR) said("(others)");
    return hears(s, id, p->rgvarg->bstrVal);
}
static const void *const event_vtbl[] = {sink_qi, sink_addref, sink_release, sink_no, sink_no, sink_no, sink_invoke};
static Sink n1 = {notify_vtbl, "n1", 1, NULL}, n2 = {notify_vtbl, "n2", 1, NULL}, e1 = {event_vtbl, "e1", 1, NULL};
static IConnectionPoint *notify, *events;
static DWORD c1, c2, c3;
static IConnectionPoint *point_of(void *object, REFIID iid) {
    IConnectionPointContainer *c = NULL;
    IConnectionPoint *p = NULL;
    IUnknown_QueryInterface((IUnknown *)object, &IID_IConnectionPointContainer, (void **)&c);
    IConnectionPointContainer_FindConnectionPoint(c, iid, &p);
    IConnectionPointContainer_Release(c);
    return p;
}
static void a_font(void) {
    font = make(L"Arial", 120000);
    IFont_QueryInterface(font, &IID_IPersistStream, (void **)&saver);
}
static void listens(void) {
    notify = point_of(font, &IID_IPropertyNotifySink), events = point_of(font, &IID_IFontEventsDisp);
    IConnectionPoint_Advise(notify, (IUnknown *)&n1, &c1);
    IConnectionPoint_Advise(events, (IUnknown *)&e1, &c3);
    IConnectionPoint_Advise(notify, (IUnknown *)&n2, &c2);
}
static const BYTE abcd[] = {1, 0xCC, 0, 0x02, 0xBC, 0x02, 0xF8, 0x24, 1, 0, 4, 'A', 'b', 'c', 'd'};

/// Who is told what. Nobody hears of what did not change, nor of a load.
static void told(void) {
    a_font(), listens();
    IFont_put_Name(font, (BSTR)L"Courier New"), called("a-name", "n1:0 n2:0 e1:9Name");
    IFont_put_Name(font, (BSTR)L"Courier New"), called("the-same-name", "");
    IFont_put_Italic(font, FALSE), called("the-same-flag", "");
    // Of what is neither 0 nor 1 they hear always.
    IFont_put_Italic(font, 2), called("an-odd-flag", "n1:4 n2:4 e1:9Italic");
    IFont_put_Italic(font, TRUE), called("a-flag", "n1:4 n2:4 e1:9Italic");
    IFont_put_Italic(font, TRUE), called("the-same-flag-again", "");
    IFont_put_Italic(font, -1), called("the-same-as-minus-1", "n1:4 n2:4 e1:9Italic");
    IFont_put_Underline(font, 2), called("an-odd-line", "n1:5 n2:5 e1:9Underline");
    IFont_put_Strikethrough(font, 2), called("another", "n1:6 n2:6 e1:9Strikethrough");
    IFont_put_Name(font, (BSTR)L"COURIER NEW"), called("in-capitals", "");
    IFont_put_Bold(font, FALSE), called("not-bold-as-before", "");
    IFont_put_Bold(font, TRUE), called("bold", "n1:3 n2:3 e1:9Bold");
    IFont_put_Bold(font, TRUE), called("bold-as-before", "");
    IFont_put_Bold(font, FALSE), called("not-bold", "n1:3 n2:3 e1:9Bold");
    IFont_put_Weight(font, 401), called("a-weight", "n1:7 n2:7 e1:9Weight");
    IFont_put_Size(font, (CY){.int64 = 120001}), called("a-size", "n1:2 n2:2 e1:9Size");
    result("a-wrong-charset", IFont_put_Charset(font, 300), CTL_E_INVALIDPROPERTYVALUE), called("of-it", "");
    IFont_SetRatio(font, 1440, 2540), called("a-ratio", "");
    result("a-load", load_into(saver, abcd, sizeof abcd), S_OK), called("of-the-load", "");
}
static void puts_bold(void) { said("("), IFont_put_Bold(font, TRUE), said(")"); }
static void leaves(void) { IConnectionPoint_Unadvise(notify, c2); }
static void joins(void) { IConnectionPoint_Advise(notify, (IUnknown *)&n2, &c2); }
/// Who leaves while they are told is not told any more, who joins is.
static void meanwhile(void) {
    a_font(), listens();
    n1.then = puts_bold;
    IFont_put_Italic(font, TRUE), called("changed-meanwhile", "n1:4 ( n1:3 n2:3 e1:9Bold ) n2:4 e1:9Italic");
    n1.then = leaves;
    IFont_put_Italic(font, FALSE), called("one-leaves", "n1:4 e1:9Italic");
    expect("it-is-let-go", n2.refs == 1);
    n1.then = joins;
    IFont_put_Italic(font, TRUE), called("one-joins", "n1:4 n2:4 e1:9Italic");
}
/// A connection point does not keep its font.
static void lets_go(void) { IPersistStream_Release(saver), IFont_Release(font); }
static void point_alone(void) {
    a_font(), listens();
    IPersistStream_Release(saver);
    expect("the-last-reference", IFont_Release(font) == 0);
    expect("the-listeners-are-let-go", n1.refs == 1 && n2.refs == 1 && e1.refs == 1);
    IConnectionPointContainer *c = nowhere;
    IID iid;
    result("its-interface", IConnectionPoint_GetConnectionInterface(notify, &iid), S_OK);
    // Windows gives a pointer to what it has freed.
    if (GetEnvironmentVariableA("TYPED_OURS", NULL, 0)) {
        ours("no-container", FAILED(IConnectionPoint_GetConnectionPointContainer(notify, &c)) && !c);
        ours("nobody-can-join", FAILED(IConnectionPoint_Advise(notify, (IUnknown *)&n1, &c1)) && n1.refs == 1);
    }
    IConnectionPoint_Release(notify), IConnectionPoint_Release(events);
}
/// The last reference goes while its listeners are told.
static void last_reference(void) {
    a_font(), listens();
    IConnectionPoint_Release(notify), IConnectionPoint_Release(events);
    n1.then = lets_go;
    IFont_put_Italic(font, TRUE), called("all-are-told", "n1:4 n2:4 e1:9Italic");
    expect("nothing-is-left", n1.refs == 1 && n2.refs == 1 && e1.refs == 1);
}

// ------------------------------------------------------------ a font's values

static void create(const char *what, const WCHAR *name, LONGLONG size, SHORT weight, SHORT charset, HRESULT want) {
    FONTDESC d = {sizeof d, (LPOLESTR)name, {{0}}, weight, charset, FALSE, FALSE, FALSE};
    d.cySize.int64 = size, font = NULL;
    result(what, OleCreateFontIndirect(&d, &IID_IFont, (void **)&font), want);
}
static SHORT weight_of(void) {
    SHORT n = -9;
    return IFont_get_Weight(font, &n), n;
}
static SHORT charset_of(void) {
    SHORT n = -9;
    return IFont_get_Charset(font, &n), n;
}
static const WCHAR LONG_NAME[] = L"A name of 32 characters, 1 more.";
static void values(void) {
    create("no-name", NULL, 120000, 400, 0, CTL_E_INVALIDPROPERTYVALUE);
    create("a-long-name", LONG_NAME, 120000, 400, 0, CTL_E_INVALIDPROPERTYVALUE);
    create("size-0", L"Arial", 0, 400, 0, S_OK), expect("is-a-pixel", size_of(font) == 15000 && logfont(font).lfHeight == -1);
    create("size-1000", L"Arial", 10000000, 400, 0, S_OK), expect("as-pixels", size_of(font) == 9997500 && logfont(font).lfHeight == -1333);
    create("weight--1", L"Arial", 120000, -1, 0, S_OK), expect("is-normal", weight_of() == 400);
    create("weight-32767", L"Arial", 120000, 32767, 0, S_OK), expect("is-bold", weight_of() == 700);
    create("charset-255", L"Arial", 120000, 400, -1, S_OK), expect("is-a-byte", charset_of() == 255);
    a_font();
    static const struct { SHORT put; HRESULT hr; SHORT get, handle; } w[] = {
        {-1, CTL_E_INVALIDPROPERTYVALUE, 400, 400}, {0, S_OK, 400, 0}, {1, S_OK, 400, 1}, {550, S_OK, 400, 550},
        {551, S_OK, 700, 551}, {1000, S_OK, 700, 1000}, {32767, CTL_E_INVALIDPROPERTYVALUE, 400, 400}};
    for (size_t i = 0; i < COUNT(w); i++) {
        char what[40];
        IFont_put_Weight(font, 400);
        snprintf(what, sizeof what, "put-weight-%d", w[i].put);
        result(what, IFont_put_Weight(font, w[i].put), w[i].hr);
        const SHORT get = weight_of();
        const LONG handle = logfont(font).lfWeight;
        printf("  it says %d, its handle %ld\n", get, handle);
        // What a refused one leaves Windows has answered in two ways.
        if (w[i].hr) ours("  what-there-is", get == w[i].get && handle == w[i].handle);
        else expect("  what-there-is", get == w[i].get && handle == w[i].handle);
    }
    static const struct { LONGLONG put; HRESULT hr; LONG get; } s[] = {
        {1, S_OK, 15000}, {0, CTL_E_INVALIDPROPERTYVALUE, 15000}, {-120000, CTL_E_INVALIDPROPERTYVALUE, 15000}, {82500, S_OK, 82500},
        {1ll << 33, CTL_E_OVERFLOW, 82500}, {0x7FFFFFFFFFFFFFFF, CTL_E_OVERFLOW, 82500}};
    for (size_t i = 0; i < COUNT(s); i++) {
        result("put-size", IFont_put_Size(font, (CY){.int64 = s[i].put}), s[i].hr);
        expect("  what-there-is", size_of(font) == s[i].get);
    }
    result("put-no-name", IFont_put_Name(font, NULL), CTL_E_INVALIDPROPERTYVALUE);
    result("put-a-long-name", IFont_put_Name(font, (BSTR)LONG_NAME), CTL_E_INVALIDPROPERTYVALUE);
    result("put-charset--1", IFont_put_Charset(font, -1), CTL_E_INVALIDPROPERTYVALUE);
    result("ratio-0", IFont_SetRatio(font, 0, 2540), E_FAIL);
    result("ratio-of-0", IFont_SetRatio(font, 96, 0), E_FAIL);
    result("no-context", IFont_SetHdc(font, NULL), S_OK);
    result("no-context-at-all", IFont_SetHdc(font, nowhere), S_OK);
    expect("the-height-stays", logfont(font).lfHeight == -11);
    result("a-ratio-below-0", IFont_SetRatio(font, -96, 2540), S_OK), expect("a-pixel", logfont(font).lfHeight == -1);
    // "Bold" is a weight that is written whatever there was.
    static const struct { SHORT was; BOOL bold; LONG is; } b[] = {{800, TRUE, 700}, {300, FALSE, 400}, {300, TRUE, 700}, {800, FALSE, 400}, {400, 2, 700}};
    for (size_t i = 0; i < COUNT(b); i++) {
        IFont_put_Weight(font, b[i].was), IFont_put_Bold(font, b[i].bold);
        expect("bold", logfont(font).lfWeight == b[i].is);
    }
    // Of the others the lowest bit counts.
    BOOL is = 9;
    IFont_put_Italic(font, 2), IFont_get_Italic(font, &is), expect("italic-of-2", !is && !logfont(font).lfItalic);
    // After a 2, 64-bit Windows does not say so of -1 (D26, D27); after a 0 it does.
    IFont_put_Italic(font, -1), IFont_get_Italic(font, &is), printf("italic: %d, %d\n", is, logfont(font).lfItalic);
    ours("italic-of--1", is && logfont(font).lfItalic);
}
/// A font's name is that of the font which GDI has for it, or what the program said,
/// and the same in other letters is no other one.
static void realized(void) {
    a_font();
    expect("its-name", named(font, L"Arial"));    a_font();
    expect("its-name", named(font, L"Arial"));
    IFont_put_Name(font, (BSTR)L"ARIAL"), expect("in-capitals", named(font, L"Arial"));
    IFont *g = make(L"arial", 120000);
    result("equal", IFont_IsEqual(font, g), S_OK);
    IFont_SetRatio(g, 1440, 2540), result("another-ratio", IFont_IsEqual(font, g), S_FALSE);
    font = NULL, result("no-description", OleCreateFontIndirect(NULL, &IID_IFont, (void **)&font), S_OK);
    expect("its-size", size_of(font) == 82500 && weight_of() == 400);
    IUnknown *u = NULL;
    result("no-class", CoCreateInstance(&CLSID_StdFont, NULL, CLSCTX_INPROC_SERVER, &IID_IFont, (void **)&u), S_OK);
}
/// A font is always dirty, and a failed load leaves it.
static void streams(void) {
    BYTE b[sizeof abcd];
    a_font();
    result("dirty", IPersistStream_IsDirty(saver), S_OK);
    result("load", load_into(saver, abcd, sizeof abcd), S_OK);
    result("dirty-after-it", IPersistStream_IsDirty(saver), S_OK);
    expect("what-it-says", size_of(font) == 75000 && weight_of() == 700 && charset_of() == 204);
    memcpy(b, abcd, sizeof b), b[0] = 2;
    result("version-2", load_into(saver, b, sizeof b), E_FAIL);
    result("a-short-name", load_into(saver, abcd, 13), E_FAIL);
    static BYTE longer[11 + 32] = {1, 0, 0, 0, 0x90, 1, 0xC0, 0xD4, 1, 0, 32};
    memset(longer + 11, 'A', 32);
    result("a-name-of-32", load_into(saver, longer, sizeof longer), E_FAIL);
    expect("it-stays", size_of(font) == 75000);
    memcpy(b, abcd, sizeof b), b[4] = 0x26, b[5] = 2;
    load_into(saver, b, sizeof b), expect("550-is-bold-here", weight_of() == 700);
    ULARGE_INTEGER n = {{0}};
    IPersistStream_GetSizeMax(saver, &n), expect("the-largest-size", n.QuadPart == 43);
}
static void dispatch(void) {
    IFontDisp *d = NULL;
    static WCHAR *two[] = {(WCHAR *)L"name", (WCHAR *)L"Size"}, *odd[] = {(WCHAR *)L"Nam\x0259"}, *longer[] = {(WCHAR *)L"Names"};
    DISPID id[2] = {77, 77};
    a_font();
    IFont_QueryInterface(font, &IID_IFontDisp, (void **)&d);
    result("two-names", IFontDisp_GetIDsOfNames(d, &IID_NULL, two, 2, 0x409, id), S_OK);
    expect("the-first-and-none", id[0] == 0 && id[1] == -1);
    result("no-such", IFontDisp_GetIDsOfNames(d, &IID_NULL, odd, 1, 0x409, id), DISP_E_UNKNOWNNAME);
    result("a-longer-one", IFontDisp_GetIDsOfNames(d, &IID_NULL, longer, 1, 0x409, id), DISP_E_UNKNOWNNAME);
    static const struct { const char *what; WORD flags; int args; VARTYPE t; HRESULT want; } all[] = {
        {"put", DISPATCH_PROPERTYPUT, 1, VT_BOOL, S_OK}, {"put-by-reference", DISPATCH_PROPERTYPUTREF, 1, VT_BOOL, DISP_E_MEMBERNOTFOUND},
        {"put-and-get", DISPATCH_PROPERTYPUT | DISPATCH_PROPERTYGET, 1, VT_BOOL, S_OK}, {"put-of-NULL", DISPATCH_PROPERTYPUT, 1, VT_NULL, DISP_E_TYPEMISMATCH},
        {"put-of-two", DISPATCH_PROPERTYPUT, 2, VT_BOOL, DISP_E_BADPARAMCOUNT}, {"get-with-one", DISPATCH_PROPERTYGET, 1, VT_BOOL, S_OK},
        {"call", DISPATCH_METHOD, 0, VT_BOOL, DISP_E_MEMBERNOTFOUND}};
    for (size_t i = 0; i < COUNT(all); i++) {
        VARIANT a[2], r;
        DISPID name = DISPID_PROPERTYPUT;
        VariantInit(&r), VariantInit(&a[0]), VariantInit(&a[1]);
        a[0].vt = a[1].vt = all[i].t, a[0].lVal = a[1].lVal = -1;
        DISPPARAMS p = {a, all[i].args ? &name : NULL, (UINT)all[i].args, all[i].args != 0};
        result(all[i].what, IFontDisp_Invoke(d, DISPID_FONT_ITALIC, &IID_NULL, 0x409, all[i].flags, &p, &r, NULL, NULL), all[i].want);
    }
    IFontDisp_Release(d);
}

// ------------------------------------------------------------ a font's handles

static void measures(void) { IFont_QueryTextMetrics(font, nowhere); }
static void metrics_nowhere(void) {
    a_font(), logfont(font);
    TEXTMETRICOLE m;
    IFont_QueryTextMetrics(font, &m);
    const LONG before = objects();
    for (int i = 0; i < 20; i++) caught("metrics-to-nowhere", measures);
    ours("no-context-is-left", objects() == before);
    result("metrics", IFont_QueryTextMetrics(font, &m), S_OK);
}
static LONG bad;
static void resizes(int r) { IFont_put_Size(font, (CY){.int64 = 400000 + 7500 * (r % 60)}); }
static void measured(int r UNUSED) {
    TEXTMETRICOLE m = {0};
    // The font of a context without one is of 16 pixels.
    if (IFont_QueryTextMetrics(font, &m) != S_OK || m.tmHeight < 40) InterlockedIncrement(&bad);
}
/// The handle that is measured is not one that another thread has let go.
static void metrics_race(void) {
    a_font(), IFont_put_Size(font, (CY){.int64 = 400000}), logfont(font);
    together(3000, resizes, measured, NULL, NULL);
    // 22 are another font's on Windows.
    printf("wrong: %ld\n", bad), ours("each-is-this-font's", bad == 0);
}

// ------------------------------------------------------------ pictures

#pragma pack(push, 1)
static const struct {
    BITMAPFILEHEADER f;
    BITMAPINFOHEADER i;
    BYTE bits[24];
} bmp = {{0x4D42, 78, 0, 0, 54}, {40, 3, 2, 1, 24, 0, 24, 2835, 2835, 0, 0},
         {1, 2, 3, 40, 50, 60, 0xFF, 0, 0, 0, 0, 0, 10, 11, 12, 0, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0}};
#pragma pack(pop)

static IPicture *pic;
static HRESULT loads(const void *b, ULONG n, IPicture **p) {
    IStream *s = stream_of(b, n);
    *p = NULL;
    HRESULT hr = OleLoadPicture(s, 0, FALSE, &IID_IPicture, (void **)p);
    IStream_Release(s);
    return hr;
}
static void a_picture(void) {
    loads(&bmp, sizeof bmp, &pic);
    IPicture_QueryInterface(pic, &IID_IPersistStream, (void **)&saver);
}
static HANDLE handle_of(IPicture *p) {
    OLE_HANDLE h = 0;
    IPicture_get_Handle(p, &h);
    return (HANDLE)(LONG_PTR)(LONG)h;
}
static HDC surface(DWORD **px) {
    BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 8, -8, 1, 32, BI_RGB, 0, 0, 0, 0, 0}};
    HDC dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)px, NULL, 0));
    PatBlt(dc, 0, 0, 8, 8, WHITENESS);
    return dc;
}
static HRESULT draws(IPicture *p, HDC dc) {
    LONG w = 0, h = 0;
    IPicture_get_Width(p, &w), IPicture_get_Height(p, &h);
    return IPicture_Render(p, dc, 0, 0, 3, 2, 0, h, w, -h, NULL);
}
static LONG saved(IPicture *p, BOOL copy, BYTE *b, ULONG room) {
    IStream *s = stream_of("", 0);
    LARGE_INTEGER zero = {{0}};
    LONG n = -1;
    if (IPicture_SaveAsFile(p, s, copy, &n)) n = -2;
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    if (b) IStream_Read(s, b, room, NULL);
    IStream_Release(s);
    return n;
}

static LONG gone;
static HDC mine[2];
static void loads_it(int r UNUSED) {
    if (load_into(saver, &bmp, sizeof bmp) != S_OK) InterlockedIncrement(&bad);
}
static void changes_it(int r UNUSED) { IPicture_PictureChanged(pic); }
static DWORD *seen;
static void draws_it(int r UNUSED) {
    PatBlt(mine[0], 0, 0, 8, 8, WHITENESS);
    const HRESULT hr = draws(pic, mine[0]);
    GdiFlush();
    if (hr != S_OK || (seen[0] & 0xFFFFFF) != 0x0C0B0A) InterlockedIncrement(&bad);
}
static void saves_it(int r UNUSED) {
    if (saved(pic, TRUE, NULL, 0) != sizeof bmp) InterlockedIncrement(&bad);
}
static void still_there(int r UNUSED) { gone += GetObjectType(handle_of(pic)) != OBJ_BITMAP; }
static void picture_race(void (*a)(int), void (*b)(int), int windows) {
    DWORD *px;
    a_picture(), mine[0] = surface(&px), mine[1] = CreateCompatibleDC(NULL);
    draws(pic, mine[0]), seen = px;
    const LONG before = objects();
    together(4000, a, b, NULL, still_there);
    printf("wrong: %ld, its bitmap gone: %ld, more objects: %ld\n", bad, gone, objects() - before);
    if (windows) expect("every-call-worked", bad == 0);
    else ours("every-call-worked", bad == 0);
    expect("its-bitmap-is-there", gone == 0);
    ours("nothing-is-left-behind", objects() == before);
}
/// "It changed" does not bring back a bitmap that a load has destroyed.
static void race_changed(void) { picture_race(loads_it, changes_it, 1); }
static void race_load(void) { picture_race(loads_it, draws_it, 1); }
static void race_loads(void) { picture_race(loads_it, loads_it, 1); }
/// Windows refuses 55 of 4000, and leaves 487 GDI objects.
static void race_save(void) { picture_race(loads_it, saves_it, 0); }

static HGDIOBJ first[2];
static LONG lost;
static void selects(int k) { IPicture_SelectPicture(pic, mine[k], NULL, NULL); }
static void selects_0(int r UNUSED) { selects(0); }
static void selects_1(int r UNUSED) { selects(1); }
static void in_one(int r UNUSED) {
    HDC now = NULL;
    const HANDLE b = handle_of(pic);
    const int in[2] = {GetCurrentObject(mine[0], OBJ_BITMAP) == b, GetCurrentObject(mine[1], OBJ_BITMAP) == b};
    IPicture_get_CurDC(pic, &now);
    if (in[0] + in[1] != 1 || !now || now != mine[in[1]]) bad++;
    IPicture_SelectPicture(pic, NULL, NULL, NULL);
    for (int k = 0; k < 2; k++)
        if (GetCurrentObject(mine[k], OBJ_BITMAP) != first[k]) lost++, SelectObject(mine[k], first[k]);
}
/// Two threads select the bitmap, each into a context of its own: it is in one
/// of them, which the picture knows, and the other has what it had.
static void race_select(void) {
    a_picture();
    for (int k = 0; k < 2; k++) mine[k] = CreateCompatibleDC(NULL), first[k] = GetCurrentObject(mine[k], OBJ_BITMAP);
    together(4000, selects_0, selects_1, NULL, in_one);
    printf("not in one: %ld, not given back: %ld\n", bad, lost);
    ours("it-is-in-one", bad == 0);
    ours("each-has-its-own-again", lost == 0);
}
static void selected(void) {
    DWORD *px;
    HDC dc = CreateCompatibleDC(NULL), other = CreateCompatibleDC(NULL), was = nowhere, to = surface(&px);
    OLE_HANDLE h = 9;
    a_picture();
    HGDIOBJ before = GetCurrentObject(dc, OBJ_BITMAP);
#define IS_IN(dc) (GetCurrentObject(dc, OBJ_BITMAP) == handle_of(pic))
    result("select", IPicture_SelectPicture(pic, dc, &was, &h), S_OK);
    expect("no-context-and-the-bitmap-before", !was && h == (OLE_HANDLE)(ULONG_PTR)before && IS_IN(dc));
    result("draw", draws(pic, to), S_OK), GdiFlush();
    expect("drawn-and-still-selected", (px[0] & 0xFFFFFF) == 0x0C0B0A && IS_IN(dc));
    result("draw-where-it-is", draws(pic, dc), S_OK);
    expect("saved-and-still-selected", saved(pic, TRUE, NULL, 0) == sizeof bmp && IS_IN(dc));
    result("into-another", IPicture_SelectPicture(pic, other, &was, &h), S_OK);
    expect("moved", was == dc && IS_IN(other) && !IS_IN(dc) && GetCurrentObject(dc, OBJ_BITMAP) == before);
    result("again", IPicture_SelectPicture(pic, other, NULL, NULL), S_OK);
    const HANDLE old = handle_of(pic);
    const LONG there = objects();
    load_into(saver, &bmp, sizeof bmp);
    printf("objects: %ld more, the old one %s\n", objects() - there, GetCurrentObject(other, OBJ_BITMAP) == old ? "there" : "gone");
    ours("a-load-destroys-it", objects() == there && GetCurrentObject(other, OBJ_BITMAP) != old);
    IPicture_SelectPicture(pic, dc, NULL, NULL);
    const HANDLE last = handle_of(pic);
    IPersistStream_Release(saver);
    expect("the-last-reference", IPicture_Release(pic) == 0 && GetCurrentObject(dc, OBJ_BITMAP) != last);
}

static HMETAFILE a_metafile(void) {
    HDC dc = CreateMetaFileW(NULL);
    SetMapMode(dc, MM_ANISOTROPIC), SetWindowExtEx(dc, 100, 100, NULL);
    SelectObject(dc, GetStockObject(BLACK_BRUSH)), Rectangle(dc, 0, 0, 100, 100);
    return CloseMetaFile(dc);
}
static HENHMETAFILE an_enhanced(void) {
    RECT r = {0, 0, 2540, 1270};
    HDC dc = CreateEnhMetaFileW(NULL, NULL, &r, NULL);
    // The pixels of the frame: a screen's millimetres are not always 96 in an inch.
    const int w = MulDiv(2540, GetDeviceCaps(dc, HORZRES), 100 * GetDeviceCaps(dc, HORZSIZE));
    const int h = MulDiv(1270, GetDeviceCaps(dc, VERTRES), 100 * GetDeviceCaps(dc, VERTSIZE));
    SelectObject(dc, GetStockObject(BLACK_BRUSH)), Rectangle(dc, 0, 0, w, h);
    return CloseEnhMetaFile(dc);
}
static void shows(const char *what, IPicture *p, SHORT type, LONG w, LONG h) {
    SHORT t = -9;
    LONG x = 0, y = 0;
    DWORD bits = 9;
    IPicture_get_Type(p, &t), IPicture_get_Width(p, &x), IPicture_get_Height(p, &y), IPicture_get_Attributes(p, &bits);
    if (t != type || x != w || y != h) printf("  [type %d, %ldx%ld]\n", t, x, y);
    expect(what, t == type && x == w && y == h && bits == (type == PICTYPE_BITMAP ? 0u : type == PICTYPE_ICON ? 2u : 3u));
}
/// The three pixels that `draws` fills are black, and pixel `next` is not.
static void is_drawn(const char *what, const DWORD *px, int next) {
    if (px[2] & 0xFFFFFF || (px[next] & 0xFFFFFF) != 0xFFFFFF) printf("  [%06lx %06lx %06lx %06lx]\n", px[0], px[1], px[2], px[3]);
    expect(what, !(px[0] & 0xFFFFFF) && !(px[2] & 0xFFFFFF) && (px[next] & 0xFFFFFF) == 0xFFFFFF);
}
static void metafiles(void) {
    DWORD *px;
    HDC to = surface(&px);
    IPicture *p = NULL, *q = NULL;
    HMETAFILE m = a_metafile();
    static BYTE b[4096], back[4096];
    WORD *w = (WORD *)b;
    UINT n = GetMetaFileBitsEx(m, sizeof b - 22, b + 22);
    w[0] = 0xCDD7, w[1] = 0x9AC6, w[5] = 1440, w[6] = 720, w[7] = 1440;
    for (int i = 0; i < 10; i++) w[10] ^= w[i];
    result("a-placeable-one", loads(b, n + 22, &p), S_OK), shows("its-size", p, PICTYPE_METAFILE, 2540, 1270);
    result("draw", draws(p, to), S_OK), GdiFlush();
    is_drawn("black", px, 3);
    expect("its-file", saved(p, FALSE, back, sizeof back) == (LONG)n + 22 && !memcmp(b, back, n + 22));
    // Windows' has 20 bytes more than the first.
    const LONG anew = saved(p, TRUE, back, sizeof back);
    expect("made-anew-it-loads", anew >= (LONG)n + 22 && loads(back, (ULONG)anew, &q) == S_OK);
    result("without-its-header", loads(b + 22, n, &p), E_FAIL);
    b[20] ^= 1, result("a-wrong-checksum", loads(b, n + 22, &p), S_OK);
    n = GetEnhMetaFileBits(an_enhanced(), sizeof b, b);
    result("an-enhanced-one", loads(b, n, &p), S_OK), shows("its-size", p, PICTYPE_ENHMETAFILE, 2540, 1270);
    PatBlt(to, 0, 0, 8, 8, WHITENESS), result("draw", draws(p, to), S_OK), GdiFlush();
    // Our PlayEnhMetaFile fills one pixel more than it should.
    is_drawn("black", px, 4);
    expect("its-file", saved(p, FALSE, back, sizeof back) == (LONG)n && !memcmp(b, back, n));
    expect("made-anew", saved(p, TRUE, back, sizeof back) == (LONG)n);
    PICTDESC d = {sizeof d, PICTYPE_METAFILE, {.wmf = {m, 1440, 720}}};
    result("the-program's", OleCreatePictureIndirect(&d, &IID_IPicture, TRUE, (void **)&p), S_OK);
    shows("its-size", p, PICTYPE_METAFILE, 2540, 1270);
    PatBlt(to, 0, 0, 8, 8, WHITENESS), result("draw", draws(p, to), S_OK), GdiFlush();
    is_drawn("black", px, 3);
    const LONG whole = saved(p, TRUE, back, sizeof back);
    expect("saved", back[0] == 0xD7 && back[1] == 0xCD), ours("no-more-than-it-has", whole == 100);
    IPicture_Release(p);
    // D24 has it gone, D25 not.
    ours("and-destroyed", !GetMetaFileBitsEx(m, 0, NULL));
}
/// An own handle is destroyed with the picture, also when there was no such
/// interface; one of the program's is not.
static void owned(void) {
    for (int own = 0; own < 2; own++) {
        for (int round = 0; round < 2; round++) {
            ICONINFO i = {0};
            IPicture *p = NULL;
            HICON icon = CreateIcon(NULL, 8, 8, 1, 1, bmp.bits, bmp.bits);
            PICTDESC d = {sizeof d, PICTYPE_ICON, {.icon = {icon}}};
            result("make", OleCreatePictureIndirect(&d, round ? &IID_IPicture : &IID_IStream, own, (void **)&p), round ? S_OK : E_NOINTERFACE);
            if (p) IPicture_Release(p);
            expect(own ? "gone" : "there", GetIconInfo(icon, &i) != own);
            HENHMETAFILE e = an_enhanced();
            d = (PICTDESC){sizeof d, PICTYPE_ENHMETAFILE, {.emf = {e}}}, p = NULL;
            OleCreatePictureIndirect(&d, round ? &IID_IPicture : &IID_IStream, own, (void **)&p);
            if (p) IPicture_Release(p);
            expect(own ? "gone" : "there", (GetEnhMetaFileBits(e, 0, NULL) != 0) != own);
        }
    }
}
/// The same of bitmaps and palettes, by the number of GDI objects.
static void owned_objects(void) {
    LOGPALETTE l = {0x300, 1, {{1, 2, 3, 0}}};
    // Windows' first picture makes one or two for itself.
    a_picture(), IPersistStream_Release(saver), IPicture_Release(pic);
    for (int k = 0; k < 8; k++) {
        const int own = k & 1, palette = k >> 1 & 1, refused = k >> 2 & 1;
        const LONG before = objects();
        for (int i = 0; i < 20; i++) {
            IPicture *p = NULL;
            PICTDESC d = {sizeof d, PICTYPE_BITMAP, {.bmp = {CreateBitmap(5, 4, 1, 1, NULL), palette ? CreatePalette(&l) : NULL}}};
            OleCreatePictureIndirect(&d, refused ? &IID_IStream : &IID_IPicture, own, (void **)&p);
            if (p) IPicture_Release(p);
        }
        const LONG more = objects() - before, want = own ? 0 : palette ? 40 : 20;
        printf("own %d, a palette %d, refused %d: %ld more\n", own, palette, refused, more);
        expect("as-many-as-the-program-has", more >= want && more <= want + 2);
    }
}
/// Which file is saved, and when there is none.
static void files(void) {
    BYTE b[256];
    HDC dc = CreateCompatibleDC(NULL);
    a_picture(), IPicture_SelectPicture(pic, dc, NULL, NULL);
    SetPixel(dc, 0, 0, RGB(0x99, 0x88, 0x77)), GdiFlush();
    result("changed", IPicture_PictureChanged(pic), S_OK);
    expect("the-file-stays", saved(pic, FALSE, b, sizeof b) == sizeof bmp && !memcmp(b, &bmp, sizeof bmp));
    expect("a-copy-has-the-pixel", saved(pic, TRUE, b, sizeof b) == sizeof bmp && b[54 + 12] == 0x77);
    IPicture_put_KeepOriginalFormat(pic, FALSE);
    IStream *s = stream_of("", 0);
    LONG n = 7;
    result("not-kept", IPicture_SaveAsFile(pic, s, FALSE, &n), E_FAIL);
    result("it-does-not-come-back", IPicture_put_KeepOriginalFormat(pic, TRUE), E_FAIL);
    expect("a-copy-is-made", saved(pic, TRUE, b, sizeof b) == sizeof bmp && b[54 + 12] == 0x77);
    // A cursor is saved as an icon.
    BYTE file[22 + 40 + 8 + 64] = {0, 0, 2, 0, 1, 0, 8, 8, 0, 0, 3, 0, 2, 0, 112, 0, 0, 0, 22};
    BITMAPINFOHEADER h = {40, 8, 16, 1, 1, 0, 0, 0, 0, 0, 0};
    IPicture *p;
    static const BYTE icon[] = {0, 0, 1, 0, 1, 0, 8, 8};
    memcpy(file + 22, &h, 40), file[66] = file[67] = file[68] = 0xFF, memset(file + 70, 0xF0, 64);
    result("a-cursor", loads(file, sizeof file, &p), S_OK);
    expect("its-file", saved(p, FALSE, b, sizeof b) == sizeof file && !memcmp(b, file, sizeof file));
    expect("a-copy-is-an-icon", saved(p, TRUE, b, sizeof b) > 22 && !memcmp(b, icon, sizeof icon) && !(b[10] | b[11] | b[12] | b[13]));
    PICTDESC d = {sizeof d, PICTYPE_ICON, {.icon = {CreateIcon(NULL, 8, 8, 1, 1, bmp.bits, bmp.bits)}}};
    BOOL keep = 9;
    OLE_HANDLE pal = 9;
    OleCreatePictureIndirect(&d, &IID_IPicture, TRUE, (void **)&p);
    IPicture_get_KeepOriginalFormat(p, &keep), expect("the-program's-icon-has-no-file", !keep);
    result("nor-gets-one", IPicture_put_KeepOriginalFormat(p, TRUE), E_FAIL);
    // 32-bit Windows writes something else (D26).
    result("its-palette", IPicture_get_hPal(p, &pal), E_FAIL), ours("is-0", !pal);
}
/// A picture of nothing yet can be saved, which writes no picture.
static void nothing_yet(void) {
    static const BYTE empty[] = {0x6C, 0x74, 0, 0, 0, 0, 0, 0};
    BYTE b[64] = {0};
    ULONG n = 0;
    SHORT type = 9;
    LARGE_INTEGER zero = {{0}};
    result("make", OleCreatePictureIndirect(NULL, &IID_IPicture, FALSE, (void **)&pic), S_OK);
    IPicture_QueryInterface(pic, &IID_IPersistStream, (void **)&saver);
    IStream *s = stream_of("", 0);
    result("save", IPersistStream_Save(saver, s, TRUE), S_OK);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL), IStream_Read(s, b, sizeof b, &n);
    expect("has-no-bytes", n == sizeof empty && !memcmp(b, empty, n));
    result("load", loads(b, n, &pic), S_OK), IPicture_get_Type(pic, &type), expect("is-none", type == PICTYPE_NONE);
    for (int copy = 0; copy < 2; copy++) {
        LONG size = 77;
        OleCreatePictureIndirect(NULL, &IID_IPicture, FALSE, (void **)&pic);
        result("as-a-file", IPicture_SaveAsFile(pic, s, copy, &size), S_OK), expect("says-no-size", size == 77);
    }
    // Before anything else is asked of it (native run D29).
    OleCreatePictureIndirect(NULL, &IID_IPicture, FALSE, (void **)&pic);
    result("a-file-to-come", IPicture_put_KeepOriginalFormat(pic, TRUE), S_OK);
    result("none-to-come", IPicture_put_KeepOriginalFormat(pic, FALSE), S_OK);
    result("nor-later", IPicture_put_KeepOriginalFormat(pic, TRUE), E_FAIL);
    // An empty one that is loaded leaves the size that was there.
    LONG w = 0;
    a_picture(), result("loaded-into-a-picture", load_into(saver, empty, sizeof empty), S_OK);
    IPicture_get_Type(pic, &type), IPicture_get_Width(pic, &w), expect("keeps-its-size", type == PICTYPE_NONE && w == 79);
    result("changed", IPicture_PictureChanged(pic), S_OK);
}
static HRESULT picture_of(const WCHAR *path) {
    IPicture *p = nowhere;
    HRESULT hr = OleLoadPicturePath((LPOLESTR)path, NULL, 0, 0, &IID_IPicture, (void **)&p);
    if (!hr) IPicture_Release(p);
    return hr;
}
static HRESULT file_of(VARTYPE t, const WCHAR *path, IDispatch **d) {
    VARIANT v = {{{.vt = t}}};
    if (t == VT_BSTR) V_BSTR(&v) = SysAllocString(path);
    if (t == VT_ERROR) V_ERROR(&v) = DISP_E_PARAMNOTFOUND;
    *d = nowhere;
    HRESULT hr = OleLoadPictureFile(v, d);
    VariantClear(&v);
    return hr;
}
static void paths(void) {
    WCHAR folder[MAX_PATH], text[2 * MAX_PATH], *c;
    DWORD n;
    IDispatch *d;
    GetTempPathW(MAX_PATH, folder), SetCurrentDirectoryW(folder);
    HANDLE f = CreateFileW(L"m11 typed picture.bmp", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, &bmp, sizeof bmp, &n, NULL), CloseHandle(f);
    swprintf(text, COUNT(text), L"%lsm11 typed picture.bmp", folder), result("a-path", picture_of(text), S_OK);
    result("a-file", file_of(VT_BSTR, text, &d), S_OK), IDispatch_Release(d);
    swprintf(text, COUNT(text), L"%lsm11%%20typed%%20picture.bmp", folder), result("a-path-with-%20", picture_of(text), S_OK);
    swprintf(text, COUNT(text), L"file:///%lsm11%%20typed%%20picture.bmp", folder), result("a-url", picture_of(text), S_OK);
    for (c = text; *c; c++) *c = *c == '\\' ? '/' : *c;
    result("a-url-with-slashes", picture_of(text), S_OK);
    result("a-name-alone", picture_of(L"m11 typed picture.bmp"), INET_E_UNKNOWN_PROTOCOL);
    result("no-text", picture_of(L""), INET_E_UNKNOWN_PROTOCOL);
    result("no-such-file", file_of(VT_BSTR, L"C:\\no such picture.bmp", &d), 0x800A0035), expect("the-place-stays", d == nowhere);
    static const VARTYPE none[] = {VT_BSTR, VT_ERROR, VT_EMPTY};
    for (int i = 0; i < 3; i++) {
        result("no-file", file_of(none[i], L"", &d), S_OK), expect("is-a-picture", d && d != nowhere);
        if (d && d != nowhere) IDispatch_Release(d);
    }
    DeleteFileW(L"m11 typed picture.bmp");
}
static void class_objects(void) {
    typedef HRESULT(WINAPI * GetClass)(REFCLSID, REFIID, void **);
    GetClass get = (GetClass)(void *)GetProcAddress(GetModuleHandleW(L"oleaut32.dll"), "DllGetClassObject");
    static const GUID nobody = {0x12345678, 0x1234, 0x1234, {1, 2, 3, 4, 5, 6, 7, 8}}, automation = {0x00020424, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    void *p = nowhere;
    result("nobody's", get(&nobody, &IID_IClassFactory, &p), CLASS_E_CLASSNOTAVAILABLE), expect("is-none", !p);
    // Those of the proxies are there, and no class factories.
    result("automation's", get(&automation, &IID_IClassFactory, &p), E_NOINTERFACE);
    result("IDispatch's", get(&IID_IDispatch, &IID_IClassFactory, &p), E_NOINTERFACE);
    result("IFont's", get(&IID_IFont, &IID_IClassFactory, &p), E_NOINTERFACE);
    IConnectionPointContainer *c = NULL;
    IEnumConnectionPoints *e = nowhere;
    a_font(), IFont_QueryInterface(font, &IID_IConnectionPointContainer, (void **)&c);
    result("no-list-of-points", IConnectionPointContainer_EnumConnectionPoints(c, &e), E_NOTIMPL);
}
static void palettes(void) {
    LOGPALETTE l = {0x300, 1, {{1, 2, 3, 0}}};
    HPALETTE a = CreatePalette(&l);
    OLE_HANDLE h = 9;
    a_picture();
    result("none", IPicture_get_hPal(pic, &h), S_OK), expect("is-0", h == 0);
    result("one", IPicture_set_hPal(pic, (OLE_HANDLE)(ULONG_PTR)a), S_OK);
    result("get", IPicture_get_hPal(pic, &h), S_OK), expect("that-one", h == (OLE_HANDLE)(ULONG_PTR)a);
    WORD entries = 0;
    result("none-again", IPicture_set_hPal(pic, 0), S_OK), expect("it-is-the-program's", GetObjectW(a, sizeof entries, &entries) && entries == 1);
    IPicture_set_hPal(pic, (OLE_HANDLE)(ULONG_PTR)a), IPersistStream_Release(saver), IPicture_Release(pic);
    // A picture that was loaded owns every palette it had, until its end.
    expect("it-went-with-the-picture", !GetObjectW(a, sizeof entries, &entries));
    for (int owned = 0; owned < 2; owned++) {
        HPALETTE b[2] = {CreatePalette(&l), CreatePalette(&l)};
        PICTDESC d = {sizeof d, PICTYPE_BITMAP, {.bmp = {CreateBitmap(8, 8, 1, 1, NULL), NULL}}};
        OleCreatePictureIndirect(&d, &IID_IPicture, owned, (void **)&pic);
        for (int i = 0; i < 2; i++) IPicture_set_hPal(pic, (OLE_HANDLE)(ULONG_PTR)b[i]);
        expect("both-are-there", GetObjectW(b[0], sizeof entries, &entries) && GetObjectW(b[1], sizeof entries, &entries));
        IPicture_Release(pic);
        expect(owned ? "both-are-gone" : "both-stay", (GetObjectW(b[0], sizeof entries, &entries) == 0) == owned && (GetObjectW(b[1], sizeof entries, &entries) == 0) == owned);
    }
}
/// A picture's listeners hear that it changed, and nothing else.
static void picture_told(void) {
    a_picture();
    IConnectionPoint *p = point_of(pic, &IID_IPropertyNotifySink);
    HDC dc = CreateCompatibleDC(NULL);
    LONG w = 0;
    IConnectionPoint_Advise(p, (IUnknown *)&n1, &c1);
    IPicture_set_hPal(pic, 0), IPicture_put_KeepOriginalFormat(pic, FALSE), IPicture_SelectPicture(pic, dc, NULL, NULL);
    result("a-load", load_into(saver, &bmp, sizeof bmp), S_OK), called("nothing", "");
    IPicture_PictureChanged(pic), called("changed", "n1:-1");
    result("no-picture", load_into(saver, "no picture at all", 17), CTL_E_INVALIDPICTURE), called("nothing-either", "");
    IPicture_get_Width(pic, &w), expect("it-stays", w == 79);
    result("dirty", IPersistStream_IsDirty(saver), S_OK);
}
static void size_nowhere(void) {
    IStream *s = stream_of("", 0);
    IPicture_SaveAsFile(pic, s, FALSE, nowhere);
}
/// The file is freed when the place of its size is none.
static void saves_nowhere(void) {
    a_picture(), caught("a-size-to-nowhere", size_nowhere);
    // The streams are the test's.
    LONG before = blocks();
    for (int i = 0; i < 20; i++) stream_of("", 0);
    const LONG streams_have = blocks() - before;
    before = blocks();
    for (int i = 0; i < 20; i++) caught("a-size-to-nowhere", size_nowhere);
    printf("blocks: %ld, of the streams %ld\n", blocks() - before, streams_have);
    ours("nothing-is-left-behind", blocks() - before == streams_have);
}
/// Windows' answers to files that are none, and to arguments.
static void refused(void) {
    BYTE b[sizeof bmp];
    IPicture *p;
    memcpy(b, &bmp, sizeof b), b[10] = 255;
    result("an-offset-past-the-end", loads(b, sizeof b, &p), E_INVALIDARG);
    result("an-empty-stream", loads("", 0, &p), CTL_E_INVALIDPICTURE);
    static const BYTE std[] = {0x6C, 0x74, 0, 0, 0xFF, 0xFF, 0xFF, 0x7F, 'B', 'M'};
    result("fewer-bytes-than-it-says", loads(std, sizeof std, &p), E_UNEXPECTED);
    static const BYTE ico[] = {0, 0, 1, 0, 1, 0, 8, 8, 0, 0, 1, 0, 24, 0, 255, 255, 0, 0, 22, 0, 0, 0};
    result("an-icon-past-the-end", loads(ico, sizeof ico, &p), E_UNEXPECTED);
    IStream *s = stream_of(&bmp, sizeof bmp);
    result("fewer-bytes-than-none", OleLoadPicture(s, -1, FALSE, &IID_IPicture, (void **)&p), E_FAIL);
    result("no-file", OleLoadPicturePath((LPOLESTR)L"C:\\no such picture.bmp", NULL, 0, 0, &IID_IPicture, (void **)&p), INET_E_RESOURCE_NOT_FOUND);
    VARIANT v = {{{.vt = VT_NULL}}};
    IDispatch *d;
    result("no-name", OleLoadPictureFile(v, &d), DISP_E_TYPEMISMATCH);
}

static const Part parts[] = {
    {"told", told, 0}, {"meanwhile", meanwhile, 0}, {"point-alone", point_alone, 0}, {"last-reference", last_reference, 0},
    {"values", values, 0}, {"realized", realized, 0}, {"streams", streams, 0}, {"dispatch", dispatch, 0},
    {"metrics-nowhere", metrics_nowhere, 0}, {"metrics-race", metrics_race, 0}, {"race-changed", race_changed, 0},
    {"race-load", race_load, 0}, {"race-loads", race_loads, 1}, {"race-save", race_save, 0}, {"race-select", race_select, 0},
    {"selected", selected, 0}, {"metafiles", metafiles, 0}, {"owned", owned, 0}, {"owned-objects", owned_objects, 0}, {"files", files, 0}, {"nothing-yet", nothing_yet, 0}, {"paths", paths, 0},
    {"class-objects", class_objects, 0}, {"palettes", palettes, 0},
    {"picture-told", picture_told, 0}, {"saves-nowhere", saves_nowhere, 0}, {"refused", refused, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
