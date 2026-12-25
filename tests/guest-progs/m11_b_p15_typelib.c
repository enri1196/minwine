// level: crt
// link: oleaut32 ole32 uuid
//
// M11, P15 (D1321): a type library made with ICreateTypeLib2 and
// ICreateTypeInfo2, laid out, saved and loaded again: what ITypeLib2 and
// ITypeInfo2 say of every kind of type in it, before and after.
#include "m11_b_p15_tldump.h"

static const GUID LIB = {0x5B1C0001, 0x7A11, 0x4F00, {1, 2, 3, 4, 5, 6, 7, 8}};
#define ID(n) {0x5B1C0000 + (n), 0x7A11, 0x4F01, {1, 2, 3, 4, 5, 6, 7, 8}}
static const GUID ENUM = ID(1), REC = ID(2), ALIAS = ID(3), FACE = ID(4), DUAL = ID(5), DISP = ID(6), MOD = ID(7), CO = ID(8), CUSTOM = ID(9),
                  CUSTOM2 = ID(10), UNION = ID(11), CHILD = ID(12);

static ICreateTypeLib2 *lib;

static void say(const char *what, HRESULT hr) {
    if (hr) printf("%s: %lx\n", what, (unsigned long)hr);
}
#define DO(call) say(#call, call)

static ICreateTypeInfo2 *new_type(const WCHAR *name, TYPEKIND kind, const GUID *g) {
    ICreateTypeInfo *a = NULL;
    ICreateTypeInfo2 *b = NULL;
    say("CreateTypeInfo", ICreateTypeLib2_CreateTypeInfo(lib, (LPOLESTR)name, kind, &a));
    if (!a) return NULL;
    ICreateTypeInfo_QueryInterface(a, &IID_ICreateTypeInfo2, (void **)&b);
    ICreateTypeInfo_Release(a);
    if (g) say("SetGuid", ICreateTypeInfo2_SetGuid(b, g));
    return b;
}

// The handle by which `t` knows `other`, which is in the same library.
static HREFTYPE ref(ICreateTypeInfo2 *t, ICreateTypeInfo2 *other) {
    ITypeInfo *info = NULL;
    HREFTYPE h = 0;
    ICreateTypeInfo2_QueryInterface(other, &IID_ITypeInfo, (void **)&info);
    say("AddRefTypeInfo", ICreateTypeInfo2_AddRefTypeInfo(t, info, &h));
    ITypeInfo_Release(info);
    return h;
}

static HREFTYPE std_ref(ICreateTypeInfo2 *t, REFIID iid) {
    static const GUID STDOLE = {0x00020430, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
    ITypeLib *std = NULL;
    ITypeInfo *info = NULL;
    HREFTYPE h = 0;
    say("LoadRegTypeLib", LoadRegTypeLib(&STDOLE, 2, 0, 0, &std));
    if (!std) return 0;
    say("GetTypeInfoOfGuid", ITypeLib_GetTypeInfoOfGuid(std, iid, &info));
    say("AddRefTypeInfo", ICreateTypeInfo2_AddRefTypeInfo(t, info, &h));
    ITypeInfo_Release(info);
    ITypeLib_Release(std);
    return h;
}

static void constant(ICreateTypeInfo2 *t, UINT i, const WCHAR *name, VARTYPE vt, VARIANT *v, WORD flags) {
    VARDESC d;
    memset(&d, 0, sizeof d);
    d.memid = 0x40000000 + i;
    d.varkind = VAR_CONST;
    d.lpvarValue = v;
    d.elemdescVar.tdesc.vt = vt;
    d.wVarFlags = flags;
    say("AddVarDesc", ICreateTypeInfo2_AddVarDesc(t, i, &d));
    say("SetVarName", ICreateTypeInfo2_SetVarName(t, i, (LPOLESTR)name));
}

static void integer(ICreateTypeInfo2 *t, UINT i, const WCHAR *name, LONG n) {
    VARIANT v;
    V_VT(&v) = VT_I4;
    V_I4(&v) = n;
    constant(t, i, name, VT_INT, &v, 0);
}

static void field(ICreateTypeInfo2 *t, UINT i, const WCHAR *name, const TYPEDESC *type) {
    VARDESC d;
    memset(&d, 0, sizeof d);
    d.memid = 0x40000000 + i;
    d.varkind = VAR_PERINSTANCE;
    d.elemdescVar.tdesc = *type;
    say("AddVarDesc", ICreateTypeInfo2_AddVarDesc(t, i, &d));
    say("SetVarName", ICreateTypeInfo2_SetVarName(t, i, (LPOLESTR)name));
}

static VARIANT text(const WCHAR *s) {
    VARIANT v;
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocString(s);
    return v;
}

static TYPEDESC plain(VARTYPE vt) {
    TYPEDESC d;
    memset(&d, 0, sizeof d);
    d.vt = vt;
    return d;
}

static TYPEDESC over(VARTYPE vt, TYPEDESC *inner) {
    TYPEDESC d;
    d.lptdesc = inner;
    d.vt = vt;
    return d;
}

static TYPEDESC user(HREFTYPE h) {
    TYPEDESC d;
    memset(&d, 0, sizeof d);
    d.hreftype = h;
    d.vt = VT_USERDEFINED;
    return d;
}

typedef struct {
    TYPEDESC type;
    USHORT flags;
    VARIANT *value;
} Param;

static void function(ICreateTypeInfo2 *t, UINT i, MEMBERID id, FUNCKIND kind, INVOKEKIND invoke, WORD flags, TYPEDESC ret, const Param *p,
                     int n, SHORT optional, const WCHAR *names) {
    FUNCDESC f;
    ELEMDESC e[8];
    PARAMDESCEX x[8];
    LPOLESTR list[9];
    WCHAR buffer[200];
    int count = 0;
    memset(&f, 0, sizeof f);
    memset(e, 0, sizeof e);
    memset(x, 0, sizeof x);
    f.memid = id;
    f.funckind = kind;
    f.invkind = invoke;
    f.callconv = CC_STDCALL;
    f.cParams = (SHORT)n;
    f.cParamsOpt = optional;
    f.wFuncFlags = flags;
    f.elemdescFunc.tdesc = ret;
    f.lprgelemdescParam = e;
    for (int k = 0; k < n; k++) {
        e[k].tdesc = p[k].type;
        e[k].paramdesc.wParamFlags = p[k].flags;
        if (p[k].value) {
            x[k].cBytes = sizeof x[k];
            x[k].varDefaultValue = *p[k].value;
            e[k].paramdesc.pparamdescex = &x[k];
            e[k].paramdesc.wParamFlags |= PARAMFLAG_FHASDEFAULT | PARAMFLAG_FOPT;
        }
    }
    say("AddFuncDesc", ICreateTypeInfo2_AddFuncDesc(t, i, &f));
    wcscpy(buffer, names);
    for (WCHAR *w = buffer; w;) {
        WCHAR *next = wcschr(w, L' ');
        if (next) *next++ = 0;
        list[count++] = w;
        w = next;
    }
    say("SetFuncAndParamNames", ICreateTypeInfo2_SetFuncAndParamNames(t, i, list, count));
}

static void lay_out(const char *what, ICreateTypeInfo2 *t) {
    printf("layout %s: %lx\n", what, (unsigned long)ICreateTypeInfo2_LayOut(t));
}

static void build(void) {
    VARIANT v, w;
    TYPEDESC i4 = plain(VT_I4), i2 = plain(VT_I2), bstr = plain(VT_BSTR), r8 = plain(VT_R8), hr = plain(VT_HRESULT), none = plain(VT_VOID),
             var = plain(VT_VARIANT), lcid = plain(VT_I4);
    DO(ICreateTypeLib2_SetName(lib, (LPOLESTR)L"TestLibrary"));
    DO(ICreateTypeLib2_SetGuid(lib, &LIB));
    DO(ICreateTypeLib2_SetVersion(lib, 3, 14));
    DO(ICreateTypeLib2_SetLcid(lib, 0x409));
    DO(ICreateTypeLib2_SetDocString(lib, (LPOLESTR)L"A library to look at"));
    DO(ICreateTypeLib2_SetHelpContext(lib, 0x1234));
    DO(ICreateTypeLib2_SetLibFlags(lib, LIBFLAG_FHIDDEN));
    v = text(L"about the library");
    DO(ICreateTypeLib2_SetCustData(lib, &CUSTOM, &v));
    VariantClear(&v);

    ICreateTypeInfo2 *e = new_type(L"Colours", TKIND_ENUM, &ENUM);
    integer(e, 0, L"Red", 1);
    integer(e, 1, L"Green", -5);
    integer(e, 2, L"Blue", 0x12345678);
    DO(ICreateTypeInfo2_SetVarDocString(e, 1, (LPOLESTR)L"not blue"));
    DO(ICreateTypeInfo2_SetVarHelpContext(e, 1, 0x77));
    V_VT(&v) = VT_I4;
    V_I4(&v) = 99;
    DO(ICreateTypeInfo2_SetVarCustData(e, 2, &CUSTOM, &v));
    DO(ICreateTypeInfo2_SetDocString(e, (LPOLESTR)L"some colours"));
    DO(ICreateTypeInfo2_SetHelpContext(e, 0x55));
    DO(ICreateTypeInfo2_SetVersion(e, 1, 2));
    lay_out("enum", e);

    ICreateTypeInfo2 *r = new_type(L"Record", TKIND_RECORD, &REC);
    TYPEDESC colour = user(ref(r, e)), to_i4 = over(VT_PTR, &i4), to_ptr = over(VT_PTR, &to_i4), array = over(VT_SAFEARRAY, &bstr), ui1 = plain(VT_UI1);
    struct {
        ARRAYDESC a;
        SAFEARRAYBOUND more;
    } grid;
    grid.a.tdescElem = i2;
    grid.a.cDims = 2;
    grid.a.rgbounds[0].cElements = 3;
    grid.a.rgbounds[0].lLbound = 0;
    grid.a.rgbounds[1].cElements = 5;
    grid.a.rgbounds[1].lLbound = 0;
    TYPEDESC c_array;
    c_array.lpadesc = &grid.a;
    c_array.vt = VT_CARRAY;
    field(r, 0, L"Small", &ui1);
    field(r, 1, L"Real", &r8);
    field(r, 2, L"Grid", &c_array);
    field(r, 3, L"Pointer", &to_ptr);
    field(r, 4, L"Colour", &colour);
    field(r, 5, L"Names", &array);
    lay_out("record", r);

    ICreateTypeInfo2 *u = new_type(L"Either", TKIND_UNION, &UNION);
    field(u, 0, L"Whole", &i4);
    field(u, 1, L"Part", &ui1);
    field(u, 2, L"Broken", &r8);
    lay_out("union", u);

    ICreateTypeInfo2 *a = new_type(L"Hue", TKIND_ALIAS, &ALIAS);
    TYPEDESC hue = user(ref(a, e));
    DO(ICreateTypeInfo2_SetTypeDescAlias(a, &hue));
    DO(ICreateTypeInfo2_SetTypeFlags(a, TYPEFLAG_FRESTRICTED));
    lay_out("alias", a);

    ICreateTypeInfo2 *f = new_type(L"IFace", TKIND_INTERFACE, &FACE);
    DO(ICreateTypeInfo2_AddImplType(f, 0, std_ref(f, &IID_IUnknown)));
    TYPEDESC record = user(ref(f, r)), to_record = over(VT_PTR, &record), to_bstr = over(VT_PTR, &bstr), shade = user(ref(f, a));
    Param first[] = {{i4, PARAMFLAG_FIN, NULL}, {to_record, PARAMFLAG_FIN | PARAMFLAG_FOUT, NULL}, {shade, PARAMFLAG_FIN, NULL}};
    function(f, 0, 0x60010000, FUNC_PUREVIRTUAL, INVOKE_FUNC, 0, hr, first, 3, 0, L"First Count Place Shade");
    Param second[] = {{to_bstr, PARAMFLAG_FOUT | PARAMFLAG_FRETVAL, NULL}};
    function(f, 1, 0x60010001, FUNC_PUREVIRTUAL, INVOKE_FUNC, FUNCFLAG_FHIDDEN, hr, second, 1, 0, L"Second Text");
    function(f, 2, 0x60010002, FUNC_PUREVIRTUAL, INVOKE_FUNC, 0, none, NULL, 0, 0, L"Third");
    DO(ICreateTypeInfo2_SetFuncDocString(f, 1, (LPOLESTR)L"the second one"));
    DO(ICreateTypeInfo2_SetFuncHelpContext(f, 1, 0x22));
    v = text(L"on a function");
    DO(ICreateTypeInfo2_SetFuncCustData(f, 0, &CUSTOM2, &v));
    VariantClear(&v);
    V_VT(&v) = VT_R8;
    V_R8(&v) = 2.5;
    DO(ICreateTypeInfo2_SetParamCustData(f, 0, 1, &CUSTOM, &v));
    DO(ICreateTypeInfo2_SetTypeFlags(f, TYPEFLAG_FOLEAUTOMATION));
    V_VT(&v) = VT_I4;
    V_I4(&v) = 7;
    DO(ICreateTypeInfo2_SetCustData(f, &CUSTOM, &v));
    lay_out("interface", f);

    ICreateTypeInfo2 *c = new_type(L"IChild", TKIND_INTERFACE, &CHILD);
    DO(ICreateTypeInfo2_AddImplType(c, 0, ref(c, f)));
    Param only[] = {{r8, PARAMFLAG_FIN, NULL}};
    function(c, 0, 0x60020000, FUNC_PUREVIRTUAL, INVOKE_FUNC, 0, hr, only, 1, 0, L"Fourth Value");
    lay_out("child", c);

    ICreateTypeInfo2 *d = new_type(L"IDual", TKIND_DISPATCH, &DUAL);
    DO(ICreateTypeInfo2_SetTypeFlags(d, TYPEFLAG_FDUAL | TYPEFLAG_FDISPATCHABLE | TYPEFLAG_FOLEAUTOMATION));
    DO(ICreateTypeInfo2_AddImplType(d, 0, std_ref(d, &IID_IDispatch)));
    Param get[] = {{i4, PARAMFLAG_FIN, NULL}, {to_bstr, PARAMFLAG_FOUT | PARAMFLAG_FRETVAL, NULL}};
    function(d, 0, 5, FUNC_PUREVIRTUAL, INVOKE_PROPERTYGET, FUNCFLAG_FBINDABLE, hr, get, 2, 0, L"Item Index Value");
    Param put[] = {{i4, PARAMFLAG_FIN, NULL}, {bstr, PARAMFLAG_FIN, NULL}};
    function(d, 1, 5, FUNC_PUREVIRTUAL, INVOKE_PROPERTYPUT, FUNCFLAG_FBINDABLE, hr, put, 2, 0, L"Item Index");
    V_VT(&v) = VT_I4;
    V_I4(&v) = -3;
    w = text(L"by default");
    Param call[] = {{i4, PARAMFLAG_FIN, NULL}, {i4, PARAMFLAG_FIN, &v}, {bstr, PARAMFLAG_FIN, &w}, {var, PARAMFLAG_FIN | PARAMFLAG_FOPT, NULL}};
    function(d, 2, 6, FUNC_PUREVIRTUAL, INVOKE_FUNC, 0, hr, call, 4, 1, L"Call Needed Number Text Any");
    VariantClear(&w);
    Param local[] = {{i2, PARAMFLAG_FIN, NULL}, {lcid, PARAMFLAG_FIN | PARAMFLAG_FLCID, NULL}, {to_i4, PARAMFLAG_FOUT | PARAMFLAG_FRETVAL, NULL}};
    function(d, 3, 7, FUNC_PUREVIRTUAL, INVOKE_FUNC, 0, hr, local, 3, 0, L"Local Short Locale Result");
    lay_out("dual", d);

    ICreateTypeInfo2 *p = new_type(L"DEvents", TKIND_DISPATCH, &DISP);
    DO(ICreateTypeInfo2_AddImplType(p, 0, std_ref(p, &IID_IDispatch)));
    Param event[] = {{i4, PARAMFLAG_FIN, NULL}, {bstr, PARAMFLAG_FIN, NULL}};
    function(p, 0, 1, FUNC_DISPATCH, INVOKE_FUNC, 0, none, event, 2, 0, L"OnChange Which What");
    VARDESC property;
    memset(&property, 0, sizeof property);
    property.memid = 2;
    property.varkind = VAR_DISPATCH;
    property.elemdescVar.tdesc = bstr;
    property.wVarFlags = VARFLAG_FREADONLY;
    DO(ICreateTypeInfo2_AddVarDesc(p, 0, &property));
    DO(ICreateTypeInfo2_SetVarName(p, 0, (LPOLESTR)L"Title"));
    lay_out("dispinterface", p);

    ICreateTypeInfo2 *m = new_type(L"Module", TKIND_MODULE, &MOD);
    function(m, 0, 0x60000000, FUNC_STATIC, INVOKE_FUNC, 0, i4, only, 1, 0, L"ByName Value");
    DO(ICreateTypeInfo2_DefineFuncAsDllEntry(m, 0, (LPOLESTR)L"some.dll", (LPOLESTR)L"_ByName@8"));
    function(m, 1, 0x60000001, FUNC_STATIC, INVOKE_FUNC, 0, none, NULL, 0, 0, L"ByNumber");
    DO(ICreateTypeInfo2_DefineFuncAsDllEntry(m, 1, (LPOLESTR)L"some.dll", (LPOLESTR)MAKEINTRESOURCEW(17)));
    v = text(L"constant text");
    constant(m, 0, L"Words", VT_BSTR, &v, 0);
    VariantClear(&v);
    lay_out("module", m);

    ICreateTypeInfo2 *o = new_type(L"Thing", TKIND_COCLASS, &CO);
    DO(ICreateTypeInfo2_AddImplType(o, 0, ref(o, d)));
    DO(ICreateTypeInfo2_AddImplType(o, 1, ref(o, p)));
    DO(ICreateTypeInfo2_AddImplType(o, 2, ref(o, f)));
    DO(ICreateTypeInfo2_SetImplTypeFlags(o, 0, IMPLTYPEFLAG_FDEFAULT));
    DO(ICreateTypeInfo2_SetImplTypeFlags(o, 1, IMPLTYPEFLAG_FDEFAULT | IMPLTYPEFLAG_FSOURCE));
    DO(ICreateTypeInfo2_SetTypeFlags(o, TYPEFLAG_FCANCREATE));
    V_VT(&v) = VT_BOOL;
    V_BOOL(&v) = VARIANT_TRUE;
    DO(ICreateTypeInfo2_SetImplTypeCustData(o, 2, &CUSTOM, &v));
    lay_out("coclass", o);

    ICreateTypeInfo2 *all[] = {e, r, u, a, f, c, d, p, m, o};
    for (unsigned i = 0; i < ARRAYSIZE(all); i++) ICreateTypeInfo2_Release(all[i]);
}

static void entries(ITypeLib *l) {
    ITypeInfo *t = NULL;
    say("GetTypeInfoOfGuid", ITypeLib_GetTypeInfoOfGuid(l, &MOD, &t));
    if (!t) return;
    for (int i = 0; i < 3; i++) {
        BSTR dll = NULL, name = NULL;
        WORD ordinal = 0;
        HRESULT hr = ITypeInfo_GetDllEntry(t, 0x60000000 + i, INVOKE_FUNC, &dll, &name, &ordinal);
        printf("entry %d: %lx %ls %ls %u\n", i, (unsigned long)hr, dll ? dll : L"-", name ? name : L"-", ordinal);
        SysFreeString(dll);
        SysFreeString(name);
    }
    ITypeInfo_Release(t);
}

int main(void) {
    WCHAR path[MAX_PATH];
    ITypeLib *l = NULL;
    CoInitialize(NULL);
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_typelib.tlb");
    HRESULT hr = CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, path, &lib);
    printf("create: %lx\n", (unsigned long)hr);
    build();
    printf("save: %lx\n", (unsigned long)ICreateTypeLib2_SaveAllChanges(lib));
    ICreateTypeLib2_QueryInterface(lib, &IID_ITypeLib, (void **)&l);
    printf("## as made\n");
    dump_lib(l);
    entries(l);
    ITypeLib_Release(l);
    ICreateTypeLib2_Release(lib);
    l = NULL;
    printf("## loaded: %lx\n", (unsigned long)LoadTypeLibEx(path, REGKIND_NONE, &l));
    if (l) {
        dump_lib(l);
        entries(l);
        ITypeLib_Release(l);
    }
#ifndef KEEP
    DeleteFileW(path);
#endif
    CoUninitialize();
    return 0;
}
