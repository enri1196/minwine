// level: crt
// link: oleaut32 ole32 uuid gdi32 user32 advapi32
//
// M11, P15 (D1320): the standard font where Learn's text and Wine differ, or
// Wine stops: errors of IFont, the ratio, a program's own device context, the
// handles that fonts share, damaged streams and oleaut32's own class objects.
// In native run r2
// (52106714478) Windows faulted in this program before it had written a line,
// most likely for a NULL that is no longer here. Native runs D24 (52278536349)
// and D25 (52299831369) have all of it, and what is here is what they answered
// (D1491). With an argument it checks what is minwine's own as well.
#include "m11_b_p15_check.h"
static int by_us;

static IFont *make(const WCHAR *name, LONGLONG size) {
    FONTDESC d = {sizeof d, (LPOLESTR)name, {{0}}, 400, 0, FALSE, FALSE, FALSE};
    IFont *f = NULL;
    d.cySize.int64 = size;
    OleCreateFontIndirect(&d, &IID_IFont, (void **)&f);
    return f;
}

static LONG height(IFont *f) {
    HFONT h = NULL;
    LOGFONTW l;
    memset(&l, 0, sizeof l);
    IFont_get_hFont(f, &h);
    GetObjectW(h, sizeof l, &l);
    return l.lfHeight;
}

static LONGLONG size_of(IFont *f) {
    CY c = {{0}};
    IFont_get_Size(f, &c);
    return c.int64;
}

static void creating(void) {
    IFont *f = NULL;
    FONTDESC d = {sizeof d, (LPOLESTR)L"Arial", {{120000}}, 100, 0, 0, 0, 0};
    check_hr("no description", OleCreateFontIndirect(NULL, &IID_IFont, (void **)&f), S_OK);
    check("it has a handle", f != NULL && height(f) < 0);
    IFont_Release(f);
    d.fItalic = 7;
    OleCreateFontIndirect(&d, &IID_IFont, (void **)&f);
    BOOL b = 9;
    IFont_get_Italic(f, &b);
    check("a flag is TRUE or FALSE", b == TRUE);
    SHORT weight = 0;
    IFont_get_Weight(f, &weight);
    check("a weight is normal or bold", weight == 400);
    static const SHORT puts[][2] = {{100, 400}, {300, 400}, {400, 400}, {700, 700}, {900, 700}};
    int same = 0;
    for (int i = 0; i < 5; i++) {
        IFont_put_Weight(f, puts[i][0]);
        IFont_get_Weight(f, &weight);
        same += weight == puts[i][1];
    }
    check("so it is when it is put (r2)", same == 5);
    IFont_Release(f);
}

static void errors(void) {
    IFont *f = make(L"Arial", 120000);
    CY c;
    c.int64 = 0;
    check_hr("size 0", IFont_put_Size(f, c), CTL_E_INVALIDPROPERTYVALUE);
    c.int64 = -120000;
    check_hr("size below 0", IFont_put_Size(f, c), CTL_E_INVALIDPROPERTYVALUE);
    check("size stays", size_of(f) == 120000);
    check_hr("no name", IFont_put_Name(f, NULL), CTL_E_INVALIDPROPERTYVALUE);
    check_hr("weight below 0", IFont_put_Weight(f, -1), CTL_E_INVALIDPROPERTYVALUE);
    check_hr("charset too large", IFont_put_Charset(f, 300), CTL_E_INVALIDPROPERTYVALUE);
    check_hr("get name", IFont_get_Name(f, NULL), E_POINTER);
    check_hr("get size", IFont_get_Size(f, NULL), E_POINTER);
    check_hr("get bold", IFont_get_Bold(f, NULL), E_POINTER);
    check_hr("get italic", IFont_get_Italic(f, NULL), E_POINTER);
    check_hr("get underline", IFont_get_Underline(f, NULL), E_POINTER);
    check_hr("get strike", IFont_get_Strikethrough(f, NULL), E_POINTER);
    check_hr("get weight", IFont_get_Weight(f, NULL), E_POINTER);
    check_hr("get charset", IFont_get_Charset(f, NULL), E_POINTER);
    check_hr("get handle", IFont_get_hFont(f, NULL), E_POINTER);
    check_hr("metrics", IFont_QueryTextMetrics(f, NULL), E_POINTER);
    check_hr("ratio 0", IFont_SetRatio(f, 0, 2540), E_FAIL);
    check_hr("ratio of 0", IFont_SetRatio(f, 96, 0), E_FAIL);
    check("height stays", height(f) == -16);
    IFont_Release(f);
}

static void sizes(void) {
    // A font of whole pixels: 8.25 points are 11 of the 96 to an inch.
    static const struct { LONG size, height, back; } all[] = {
        {82500, -11, 82500}, {80000, -11, 82500}, {97500, -13, 97500}, {120000, -16, 120000}, {720000, -96, 720000}};
    IFont *f = make(L"Arial", 120000);
    for (unsigned i = 0; i < ARRAYSIZE(all); i++) {
        char what[64];
        CY c;
        c.int64 = all[i].size;
        IFont_put_Size(f, c);
        LONG h = height(f);
        snprintf(what, sizeof what, "%ld is %ld pixels and %ld", (long)all[i].size, (long)-h, (long)size_of(f));
        check(what, h == all[i].height && size_of(f) == all[i].back);
    }
    IFont_Release(f);
}

static void properties(void) {
    // Windows tells the name of the font that GDI selects instead, which is
    // another one here (native run D24).
    IFont *f = make(L"No Font Has This Name", 120000), *g = NULL;
    BSTR name = NULL;
    short charset = 0;
    HFONT a = NULL, b = NULL;
    height(f);
    IFont_get_Name(f, &name);
    check("a font that is not there has a name", SysStringLen(name) != 0);
    SysFreeString(name);
    IFont_put_Charset(f, GREEK_CHARSET);
    height(f);
    IFont_get_Charset(f, &charset);
    check("the charset too", charset == GREEK_CHARSET);
    IFont_Clone(f, &g);
    IFont_get_hFont(f, &a);
    IFont_get_hFont(g, &b);
    check("a clone has the same handle", a && a == b);
    IFont_put_Bold(g, TRUE);
    IFont_get_hFont(g, &b);
    check("until it changes", b && a != b);
    IFont_Release(g);
    IFont_Release(f);
}

static void contexts(void) {
    IFont *f = make(L"Arial", 120000);
    HDC dc = CreateCompatibleDC(NULL);
    check_hr("no context", IFont_SetHdc(f, NULL), S_OK);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1440, 1440, NULL);
    SetViewportExtEx(dc, 96, 96, NULL);
    check_hr("a context in twips", IFont_SetHdc(f, dc), S_OK);
    LONG h = height(f);
    check("the height stays in pixels", h == -16);
    SetMapMode(dc, MM_TEXT);
    check_hr("a context in pixels", IFont_SetHdc(f, dc), S_OK);
    check("and here", height(f) == -16);
    check_hr("no context at all", IFont_SetHdc(f, (HDC)(LONG_PTR)0x1234), S_OK);
    check("is no fault either", height(f) == -16);
    IFont_put_Size(f, (CY){.int64 = 240000});
    check_hr("a ratio below 0", IFont_SetRatio(f, -96, 2540), S_OK);
    check("is of a pixel", height(f) == -1);
    IFont_Release(f);
    f = make(L"Arial", 120000);
    TEXTMETRICOLE m;
    memset(&m, 0, sizeof m);
    check_hr("metrics", IFont_QueryTextMetrics(f, &m), S_OK);
    check("they are this font's", m.tmHeight >= 12 && m.tmHeight <= 24 && m.tmWeight == 400 && !m.tmItalic);
    DeleteDC(dc);
    IFont_Release(f);
}

static void handles(void) {
    IFont *f = make(L"Arial", 180000), *g = make(L"Arial", 180000);
    HFONT a = NULL, b = NULL;
    LOGFONTW l;
    IFont_get_hFont(f, &a);
    IFont_get_hFont(g, &b);
    check("fonts that are the same have one handle", a && a == b);
    check_hr("hold it", IFont_AddRefHfont(f, a), S_OK);
    check_hr("not a font's", IFont_AddRefHfont(f, (HFONT)GetStockObject(SYSTEM_FONT)), S_FALSE);
    check_hr("none", IFont_AddRefHfont(f, NULL), E_INVALIDARG);
    IFont_Release(f);
    IFont_Release(g);
    for (int i = 0; i < 40; i++) {
        HFONT h;
        f = make(L"Arial", 200000 + 7500 * i);
        IFont_get_hFont(f, &h);
        IFont_Release(f);
    }
    // Windows has let it go: two fonts had it.
    const int lives = GetObjectW(a, sizeof l, &l) != 0 && l.lfHeight == -24;
    f = make(L"Arial", 120000);
    const HRESULT let_go = IFont_ReleaseHfont(f, a);
    if (by_us) check("held, it outlives its fonts", lives), check_hr("let it go", let_go, S_OK);
    check_hr("it is not held any more", IFont_ReleaseHfont(f, a), S_FALSE);
    IFont_get_hFont(f, &b);
    check_hr("hold the font's", IFont_AddRefHfont(f, b), S_OK);
    // The font's own hold counts, and is not let go (D26, 52313319036).
    for (int i = 0; i < 3; i++) check_hr("let it go more often", IFont_ReleaseHfont(f, b), i < 2 ? S_OK : S_FALSE);
    check("it is the font's still", height(f) == -16);
    check_hr("no handle to let go", IFont_ReleaseHfont(f, NULL), E_INVALIDARG);
    IFont_Release(f);
}

static HRESULT load(IPersistStream *p, const void *bytes, ULONG n) {
    IStream *s = NULL;
    LARGE_INTEGER zero = {{0}};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    IStream_Write(s, bytes, n, NULL);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    HRESULT hr = IPersistStream_Load(p, s);
    IStream_Release(s);
    return hr;
}

static void streams(void) {
    // [MS-OFORMS] 2.4.12: version, charset, flags, weight, height, name.
    static const BYTE good[] = {1, 0xCC, 0, 0x02, 0xBC, 0x02, 0xF8, 0x24, 1, 0, 5, 'A', 'r', 'i', 'a', 'l'};
    BYTE bad[sizeof good];
    IFont *f = make(L"Arial", 120000);
    IPersistStream *p = NULL;
    BSTR name = NULL;
    short charset = 0;
    BOOL italic = 0;
    IFont_QueryInterface(f, &IID_IPersistStream, (void **)&p);
    check_hr("loads", load(p, good, sizeof good), S_OK);
    IFont_get_Name(f, &name);
    IFont_get_Charset(f, &charset);
    IFont_get_Italic(f, &italic);
    check("as it says", name && !wcscmp(name, L"Arial") && charset == 0xCC && italic && size_of(f) == 75000);
    SysFreeString(name);
    check_hr("changed since, as always", IPersistStream_IsDirty(p), S_OK);
    memcpy(bad, good, sizeof good);
    bad[0] = 2;
    check_hr("another version", load(p, bad, sizeof bad), E_FAIL);
    check_hr("no name after its length", load(p, good, 12), E_FAIL);
    check_hr("nothing", load(p, good, 0), E_FAIL);
    static BYTE longer[11 + 32] = {1, 0, 0, 0, 0x90, 1, 0xC0, 0xD4, 1, 0, 32};
    memset(longer + 11, 'A', 32);
    check_hr("a name of 32", load(p, longer, sizeof longer), E_FAIL);
    longer[10] = 31;
    check("the font stays", size_of(f) == 75000);
    check_hr("one of 31", load(p, longer, sizeof longer - 1), S_OK);
    check_hr("the first again", load(p, good, sizeof good), S_OK);
    IFont_put_Italic(f, FALSE);
    check_hr("changed", IPersistStream_IsDirty(p), S_OK);
    IPersistStream_Release(p);
    IFont_Release(f);
}

static void dispatch(void) {
    IFont *f = make(L"Arial", 120000);
    IFontDisp *d = NULL;
    DISPPARAMS none = {NULL, NULL, 0, 0};
    VARIANT v;
    DISPID id = 0, put = DISPID_PROPERTYPUT;
    WCHAR *name = (WCHAR *)L"Name";
    IFont_QueryInterface(f, &IID_IFontDisp, (void **)&d);
    VariantInit(&v);
#define INVOKE(id, iid, flags, p) IFontDisp_Invoke(d, id, iid, 0x409, flags, p, &v, NULL, NULL)
    check_hr("no such member", INVOKE(77, &IID_NULL, DISPATCH_PROPERTYGET, &none), DISP_E_MEMBERNOTFOUND);
    check_hr("no method", INVOKE(DISPID_FONT_NAME, &IID_NULL, DISPATCH_METHOD, &none), DISP_E_MEMBERNOTFOUND);
    check_hr("the reserved interface id", INVOKE(DISPID_FONT_NAME, &IID_IFont, DISPATCH_PROPERTYGET, &none), DISP_E_UNKNOWNINTERFACE);
    check_hr("of names too", IFontDisp_GetIDsOfNames(d, &IID_IFont, &name, 1, 0x409, &id), DISP_E_UNKNOWNINTERFACE);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocString(L"yes and no");
    DISPPARAMS one = {&v, &put, 1, 1}, two = {&v, NULL, 1, 0};
    check_hr("a get with an argument", INVOKE(DISPID_FONT_SIZE, &IID_NULL, DISPATCH_PROPERTYGET, &two), S_OK);
    check_hr("text for a flag", IFontDisp_Invoke(d, DISPID_FONT_BOLD, &IID_NULL, 0x409, DISPATCH_PROPERTYPUT, &one, NULL, NULL, NULL), S_OK);
    VariantClear(&v);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocString(L"9.75");
    check_hr("text for a size", IFontDisp_Invoke(d, DISPID_FONT_SIZE, &IID_NULL, 0x409, DISPATCH_PROPERTYPUT, &one, NULL, NULL, NULL), S_OK);
    check("is that size", size_of(f) == 97500);
    VariantClear(&v);
    IFontDisp_Release(d);
    IFont_Release(f);
}

static void classes(void) {
    HMODULE m = GetModuleHandleW(L"oleaut32.dll");
    typedef HRESULT(WINAPI * GetClass)(REFCLSID, REFIID, void **);
    typedef HRESULT(WINAPI * Plain)(void);
    GetClass get = (GetClass)(void *)GetProcAddress(m, "DllGetClassObject");
    Plain unload = (Plain)(void *)GetProcAddress(m, "DllCanUnloadNow");
    IClassFactory *c = NULL;
    IFont *f = NULL;
    void *none = &c;
    check_hr("its class object", get(&CLSID_StdFont, &IID_IClassFactory, (void **)&c), S_OK);
    check_hr("makes a font", IClassFactory_CreateInstance(c, NULL, &IID_IFont, (void **)&f), S_OK);
    check("one", f != NULL);
    IFont_Release(f);
    check_hr("no aggregation", IClassFactory_CreateInstance(c, (IUnknown *)c, &IID_IUnknown, &none), CLASS_E_NOAGGREGATION);
    check("and nothing", none == NULL);
    IClassFactory_Release(c);
    none = &c;
    check_hr("the proxies' is no class factory", get(&IID_IFont, &IID_IClassFactory, &none), E_NOINTERFACE);
    check_hr("nobody's", get(&IID_IStream, &IID_IClassFactory, &none), CLASS_E_CLASSNOTAVAILABLE);
    check_hr("it stays loaded", unload(), S_FALSE);
}

static LONG server(WCHAR *name, DWORD bytes) {
    return RegGetValueW(HKEY_CLASSES_ROOT, L"CLSID\\{0BE35203-8F91-11CE-9DE3-00AA004BB851}\\InprocServer32", NULL,
                        RRF_RT_REG_SZ, NULL, name, &bytes);
}

static void registration(void) {
    HMODULE m = GetModuleHandleW(L"oleaut32.dll");
    typedef HRESULT(WINAPI * Plain)(void);
    Plain on = (Plain)(void *)GetProcAddress(m, "DllRegisterServer"), off = (Plain)(void *)GetProcAddress(m, "DllUnregisterServer");
    WCHAR name[MAX_PATH] = L"";
    IFont *f = NULL;
    // Its keys are Windows' own there: 80070005.
    const HRESULT hr = on();
    if (!by_us && hr == E_ACCESSDENIED) return;
    check_hr("register", hr, S_OK);
    check("the class has its server", server(name, sizeof name) == ERROR_SUCCESS && !_wcsicmp(name, L"oleaut32.dll"));
    check_hr("a font of it", CoCreateInstance(&CLSID_StdFont, NULL, CLSCTX_INPROC_SERVER, &IID_IFont, (void **)&f), S_OK);
    if (f) IFont_Release(f);
    check_hr("unregister", off(), S_OK);
    check("it is gone", server(name, sizeof name) == ERROR_FILE_NOT_FOUND);
    check_hr("twice", off(), S_OK);
}

int main(int argc, char **argv) {
    (void)argv;
    by_us = argc > 1;
    CoInitialize(NULL);
    creating();
    errors();
    sizes();
    properties();
    contexts();
    handles();
    streams();
    dispatch();
    classes();
    registration();
    CoUninitialize();
    return finish();
}
