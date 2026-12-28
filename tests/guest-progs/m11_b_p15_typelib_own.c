// level: crt
// link: oleaut32 ole32 uuid advapi32
//
// M11, P15 (D1321): what the oracle cannot say. A type library made with
// ICreateTypeLib2 and ICreateTypeInfo2 says the same of itself as the file
// that it saves; what Learn has of them and of ITypeLib2, ITypeInfo2 and
// ITypeComp where the oracle does otherwise; registration for a user. Each
// check exits the program with 1 when it fails.
//
// On Windows (run 52106714478) an older program stopped after the first
// `made_types`: only what that function checks of a library that is being made
// is confirmed there. What `windows` checks is from m11_b_p15_typelib of that run.
#include "m11_b_p15_check.h"
#include "m11_b_p15_tldump.h"
#include "m11_b_p15_sampler.h"
#include <io.h>
#include <stdlib.h>

// llvm-mingw's oleauto.h has these for Windows Vista and later only.
HRESULT WINAPI RegisterTypeLibForUser(ITypeLib *, OLECHAR *, OLECHAR *);
HRESULT WINAPI UnRegisterTypeLibForUser(REFGUID, WORD, WORD, LCID, SYSKIND);

static const GUID LIB = {0x5B1C0001, 0x7A11, 0x4F00, {1, 2, 3, 4, 5, 6, 7, 8}};
#define ID(n) {0x5B1C0000 + (n), 0x7A11, 0x4F01, {1, 2, 3, 4, 5, 6, 7, 8}}
static const GUID ENUM = ID(1), REC = ID(2), ALIAS = ID(3), FACE = ID(4), DUAL = ID(5), DISP = ID(6), MOD = ID(7), CO = ID(8), CUSTOM = ID(9), CUSTOM2 = ID(10),
                  UNION = ID(11), CHILD = ID(12);

static ICreateTypeLib2 *lib;

static void say(const char *what, HRESULT hr) {
    if (hr) check_hr(what, hr, S_OK);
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
    check_hr(what, ICreateTypeInfo2_LayOut(t), S_OK);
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
    lay_out("layout of enum", e);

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
    lay_out("layout of record", r);

    ICreateTypeInfo2 *u = new_type(L"Either", TKIND_UNION, &UNION);
    field(u, 0, L"Whole", &i4);
    field(u, 1, L"Part", &ui1);
    field(u, 2, L"Broken", &r8);
    lay_out("layout of union", u);

    ICreateTypeInfo2 *a = new_type(L"Hue", TKIND_ALIAS, &ALIAS);
    TYPEDESC hue = user(ref(a, e));
    DO(ICreateTypeInfo2_SetTypeDescAlias(a, &hue));
    DO(ICreateTypeInfo2_SetTypeFlags(a, TYPEFLAG_FRESTRICTED));
    lay_out("layout of alias", a);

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
    lay_out("layout of interface", f);

    ICreateTypeInfo2 *c = new_type(L"IChild", TKIND_INTERFACE, &CHILD);
    DO(ICreateTypeInfo2_AddImplType(c, 0, ref(c, f)));
    Param only[] = {{r8, PARAMFLAG_FIN, NULL}};
    function(c, 0, 0x60020000, FUNC_PUREVIRTUAL, INVOKE_FUNC, 0, hr, only, 1, 0, L"Fourth Value");
    lay_out("layout of child", c);

    ICreateTypeInfo2 *d = new_type(L"IDual", TKIND_INTERFACE, &DUAL);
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
    lay_out("layout of dual", d);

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
    lay_out("layout of dispinterface", p);

    ICreateTypeInfo2 *m = new_type(L"Module", TKIND_MODULE, &MOD);
    function(m, 0, 0x60000000, FUNC_STATIC, INVOKE_FUNC, 0, i4, only, 1, 0, L"ByName Value");
    DO(ICreateTypeInfo2_DefineFuncAsDllEntry(m, 0, (LPOLESTR)L"some.dll", (LPOLESTR)L"_ByName@8"));
    function(m, 1, 0x60000001, FUNC_STATIC, INVOKE_FUNC, 0, none, NULL, 0, 0, L"ByNumber");
    DO(ICreateTypeInfo2_DefineFuncAsDllEntry(m, 1, (LPOLESTR)L"some.dll", (LPOLESTR)MAKEINTRESOURCEW(17)));
    v = text(L"constant text");
    constant(m, 0, L"Words", VT_BSTR, &v, 0);
    VariantClear(&v);
    lay_out("layout of module", m);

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
    lay_out("layout of coclass", o);

    ICreateTypeInfo2 *all[] = {e, r, u, a, f, c, d, p, m, o};
    for (unsigned i = 0; i < ARRAYSIZE(all); i++) ICreateTypeInfo2_Release(all[i]);
}

// What `dump_lib` prints, without the line that says whether there is a file.
static char *dumped(ITypeLib *l, char *to, size_t max) {
    WCHAR path[MAX_PATH];
    fflush(stdout);
    int out = _dup(1);
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_typelib_own.txt");
    _wfreopen(path, L"w+", stdout);
    dump_lib(l);
    fflush(stdout);
    FILE *f = _wfopen(path, L"r");
    size_t n = fread(to, 1, max - 1, f);
    to[n] = 0;
    fclose(f);
    _dup2(out, 1);
    DeleteFileW(path);
    char *line = strchr(to, '\n');
    return line ? line : to;
}

static ITypeInfo2 *type(ITypeLib *l, const GUID *g) {
    ITypeInfo *t = NULL;
    ITypeInfo2 *t2 = NULL;
    check_hr("GetTypeInfoOfGuid", ITypeLib_GetTypeInfoOfGuid(l, g, &t), S_OK);
    if (!t) exit(finish());
    ITypeInfo_QueryInterface(t, &IID_ITypeInfo2, (void **)&t2);
    ITypeInfo_Release(t);
    return t2;
}

static void made_types(ITypeLib *l) {
    const int P = sizeof(void *);
    ITypeInfo2 *t = type(l, &REC);
    TYPEATTR *a;
    VARDESC *v;
    FUNCDESC *f;
    VARIANT x;
    ITypeInfo2_GetTypeAttr(t, &a);
    // The packing of a library that says none is 4.
    check("the record's size", a->cbSizeInstance == (P == 8 ? 64 : 56) && a->cbAlignment == 4);
    ITypeInfo2_ReleaseTypeAttr(t, a);
    ITypeInfo2_GetVarDesc(t, 5, &v);
    check("where its last field is", v->oInst == (P == 8 ? 56 : 52));
    ITypeInfo2_ReleaseVarDesc(t, v);
    ITypeInfo2_Release(t);

    t = type(l, &ENUM);
    VariantInit(&x);
    check_hr("custom data of a variable", ITypeInfo2_GetVarCustData(t, 2, &CUSTOM, &x), S_OK);
    check("is what was set", V_VT(&x) == VT_I4 && V_I4(&x) == 99);
    ITypeInfo2_Release(t);

    t = type(l, &CHILD);
    ITypeInfo2_GetTypeAttr(t, &a);
    check("an interface's vtable", a->cbSizeVft == 7 * P && a->cFuncs == 1);
    ITypeInfo2_ReleaseTypeAttr(t, a);
    ITypeInfo2_GetFuncDesc(t, 0, &f);
    check("its own function comes last", f->oVft == 6 * P);
    ITypeInfo2_ReleaseFuncDesc(t, f);
    ITypeInfo2_Release(t);

    t = type(l, &FACE);
    check_hr("custom data of a function", ITypeInfo2_GetFuncCustData(t, 0, &CUSTOM2, &x), S_OK);
    check("is what was set", V_VT(&x) == VT_BSTR && !wcscmp(V_BSTR(&x), L"on a function"));
    VariantClear(&x);
    check_hr("custom data of a parameter", ITypeInfo2_GetParamCustData(t, 0, 1, &CUSTOM, &x), S_OK);
    check("is what was set", V_VT(&x) == VT_R8 && V_R8(&x) == 2.5);
    ITypeInfo2_Release(t);

    // The dispatch side of a dual interface (inferred).
    t = type(l, &DUAL);
    HREFTYPE h = 0;
    ITypeInfo *base = NULL;
    check_hr("what a dual interface implements", ITypeInfo2_GetRefTypeOfImplType(t, 0, &h), S_OK);
    check_hr("its type", ITypeInfo2_GetRefTypeInfo(t, h, &base), S_OK);
    if (base) {
        ITypeInfo_GetTypeAttr(base, &a);
        check("is IDispatch", IsEqualGUID(&a->guid, &IID_IDispatch));
        ITypeInfo_ReleaseTypeAttr(base, a);
        ITypeInfo_Release(base);
    }
    ITypeInfo2_Release(t);

    t = type(l, &CO);
    check_hr("custom data of an interface of a class", ITypeInfo2_GetImplTypeCustData(t, 2, &CUSTOM, &x), S_OK);
    check("is what was set", V_VT(&x) == VT_BOOL && V_BOOL(&x) == VARIANT_TRUE);
    ITypeInfo2_Release(t);

    t = type(l, &MOD);
    BSTR dll = NULL, name = NULL;
    WORD ordinal = 0;
    check_hr("an entry by name", ITypeInfo2_GetDllEntry(t, 0x60000000, INVOKE_FUNC, &dll, &name, &ordinal), S_OK);
    check("is what was defined", dll && name && !wcscmp(dll, L"some.dll") && !wcscmp(name, L"_ByName@8") && !ordinal);
    SysFreeString(dll);
    SysFreeString(name);
    check_hr("an entry by number", ITypeInfo2_GetDllEntry(t, 0x60000001, INVOKE_FUNC, &dll, &name, &ordinal), S_OK);
    check("is what was defined", dll && !name && ordinal == 17);
    SysFreeString(dll);
    ITypeInfo2_Release(t);

    // A dispinterface has its own methods and not those of IDispatch
    // ([MS-OAUT] 2.2.44).
    t = type(l, &DISP);
    ITypeInfo2_GetTypeAttr(t, &a);
    check("a dispinterface's functions", a->cFuncs == 1 && a->cVars == 1 && a->cImplTypes == 1);
    check("it can be asked for names", a->wTypeFlags & TYPEFLAG_FDISPATCHABLE);
    ITypeInfo2_ReleaseTypeAttr(t, a);
    check_hr("its method", ITypeInfo2_GetFuncDesc(t, 0, &f), S_OK);
    check("is a method", f->memid == 1 && f->funckind == FUNC_DISPATCH);
    ITypeInfo2_ReleaseFuncDesc(t, f);
    check_hr("no other", ITypeInfo2_GetFuncDesc(t, 1, &f), TYPE_E_ELEMENTNOTFOUND);
    ITypeInfo2_Release(t);
}

static void refusals(void) {
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *t = NULL, *u = NULL;
    FUNCDESC f;
    VARDESC v;
    memset(&f, 0, sizeof f);
    memset(&v, 0, sizeof v);
    f.elemdescFunc.tdesc.vt = VT_HRESULT;
    f.funckind = FUNC_PUREVIRTUAL;
    f.invkind = INVOKE_FUNC;
    f.callconv = CC_STDCALL;
    v.elemdescVar.tdesc.vt = VT_I4;
    check_hr("a library", CreateTypeLib2(SYS_WIN32, L"x.tlb", &l), S_OK);
    check_hr("a type", ICreateTypeLib2_CreateTypeInfo(l, (LPOLESTR)L"One", TKIND_INTERFACE, &t), S_OK);
    check_hr("its name again", ICreateTypeLib2_CreateTypeInfo(l, (LPOLESTR)L"One", TKIND_ENUM, &u), TYPE_E_NAMECONFLICT);
    check_hr("a function beyond the end", ICreateTypeInfo_AddFuncDesc(t, 3, &f), TYPE_E_ELEMENTNOTFOUND);
    check_hr("a function", ICreateTypeInfo_AddFuncDesc(t, 0, &f), S_OK);
    check_hr("text of no function", ICreateTypeInfo_SetFuncDocString(t, 1, (LPOLESTR)L"x"), TYPE_E_ELEMENTNOTFOUND);
    check_hr("a schema", ICreateTypeInfo_SetSchema(t, (LPOLESTR)L"x"), E_NOTIMPL);
    ICreateTypeInfo_Release(t);
    ICreateTypeLib2_Release(l);
}

// A type that another needs stays (inferred).
static void deletes(void) {
    TYPEDESC i4 = plain(VT_I4);
    DO(CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, L"x.tlb", &lib));
    ICreateTypeInfo2 *r = new_type(L"Needed", TKIND_RECORD, NULL), *a = new_type(L"Needs", TKIND_ALIAS, NULL);
    field(r, 0, L"Number", &i4);
    TYPEDESC it = user(ref(a, r));
    DO(ICreateTypeInfo2_SetTypeDescAlias(a, &it));
    ICreateTypeInfo2_Release(r);
    ICreateTypeInfo2_Release(a);
    check_hr("delete a type that another needs", ICreateTypeLib2_DeleteTypeInfo(lib, (LPOLESTR)L"Needed"), TYPE_E_INVALIDSTATE);
    check_hr("delete the other", ICreateTypeLib2_DeleteTypeInfo(lib, (LPOLESTR)L"Needs"), S_OK);
    check_hr("and now the first", ICreateTypeLib2_DeleteTypeInfo(lib, (LPOLESTR)L"Needed"), S_OK);
    check_hr("it is gone", ICreateTypeLib2_DeleteTypeInfo(lib, (LPOLESTR)L"Needed"), TYPE_E_ELEMENTNOTFOUND);
    ICreateTypeLib2_Release(lib);
}

static void older(void) {
    WCHAR path[MAX_PATH];
    ICreateTypeLib *l = NULL;
    ITypeLib *read = NULL;
    TLIBATTR *a;
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_typelib_old.tlb");
    check_hr("CreateTypeLib", CreateTypeLib(SYS_WIN32, path, &l), S_OK);
    if (!l) return;
    check_hr("its version", ICreateTypeLib_SetVersion(l, 6, 7), S_OK);
    check_hr("its GUID", ICreateTypeLib_SetGuid(l, &LIB), S_OK);
    check_hr("save", ICreateTypeLib_SaveAllChanges(l), S_OK);
    ICreateTypeLib_Release(l);
    check_hr("load", LoadTypeLibEx(path, REGKIND_NONE, &read), S_OK);
    if (read) {
        ITypeLib_GetLibAttr(read, &a);
        check("what was made", a->wMajorVerNum == 6 && a->wMinorVerNum == 7 && a->syskind == SYS_WIN32 && IsEqualGUID(&a->guid, &LIB));
        ITypeLib_ReleaseTLibAttr(read, a);
        ITypeLib_Release(read);
    }
    DeleteFileW(path);
}

// What Windows has and the oracle has not (run 52106714478); `folder` is that of
// the library's file, with its last backslash.
static void windows(ITypeLib *l, const WCHAR *folder) {
    static const GUID CALC = {0x03020177, 0x0504, 0x0706, {8, 9, 10, 11, 12, 13, 14, 15}};
    ITypeInfo2 *t = type(l, &CALC);
    BSTR file = NULL, names[5] = {0};
    WCHAR want[MAX_PATH];
    FUNCDESC *f = NULL;
    CUSTDATA c = {0, NULL};
    UINT n = 0, i = 0;
    wcscpy(want, folder);
    wcscat(want, L"sampler.hlp");
    check_hr("the library's help file", ITypeLib_GetDocumentation(l, -1, NULL, NULL, NULL, &file), S_OK);
    check("is beside its file", file && !_wcsicmp(file, want));
    SysFreeString(file);
    file = NULL;
    check_hr("a type's", ITypeInfo2_GetDocumentation(t, MEMBERID_NIL, NULL, NULL, NULL, &file), S_OK);
    check("is the same", file && !_wcsicmp(file, want));
    SysFreeString(file);
    // `Local`: the locale is counted and named. How it is described is
    // inferred: Windows gave what was left there.
    check_hr("a method with a locale", ITypeInfo2_GetNames(t, 7, names, 5, &n), S_OK);
    check("names it", n == 3 && !wcscmp(names[1], L"Short") && !wcscmp(names[2], L"Locale"));
    while (n) SysFreeString(names[--n]);
    ITypeInfo2_GetFuncIndexOfMemId(t, 7, INVOKE_FUNC, &i);
    check_hr("its description", ITypeInfo2_GetFuncDesc(t, i, &f), S_OK);
    check("counts it", f && f->cParams == 2 && f->lprgelemdescParam[0].tdesc.vt == VT_I2);
    check("describes it", f && f->lprgelemdescParam[1].tdesc.vt == VT_I4 && f->lprgelemdescParam[1].paramdesc.wParamFlags == (PARAMFLAG_FIN | PARAMFLAG_FLCID));
    if (f) ITypeInfo2_ReleaseFuncDesc(t, f);
    check_hr("custom data of an interface's base", ITypeInfo2_GetAllImplTypeCustData(t, 0, &c), TYPE_E_ELEMENTNOTFOUND);
    ITypeInfo2_Release(t);
}

static void loaded(void) {
    WCHAR path[MAX_PATH], folder[MAX_PATH], name[32];
    ITypeLib *l = NULL, *again = NULL;
    ITypeInfo *t = NULL;
    ITypeComp *c = NULL;
    MEMBERID id;
    USHORT n = 1;
    DWORD done, context = 0;
    BOOL is = FALSE;
    TLIBATTR *a;
    DESCKIND kind;
    BINDPTR p;
    static const GUID SAMPLER_ID = {0x03020160, 0x0504, 0x0706, {8, 9, 10, 11, 12, 13, 14, 15}};
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_sampler.tlb");
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, SAMPLER, sizeof SAMPLER, &done, NULL);
    CloseHandle(file);
    check_hr("load", LoadTypeLibEx(path, REGKIND_NONE, &l), S_OK);
    if (!l) return;
    ITypeLib_GetLibAttr(l, &a);
    check("a loaded library has a file", a->wLibFlags == LIBFLAG_FHASDISKIMAGE);
    ITypeLib_ReleaseTLibAttr(l, a);
    ITypeLib_GetDocumentation(l, -1, NULL, NULL, &context, NULL);
    check("the library's help context", context == 0x1234);
    wcscpy(folder, path);
    wcsrchr(folder, L'\\')[1] = 0;
    windows(l, folder);
    // "szNameBuf is modified to match the case found in the type library."
    wcscpy(name, L"icalc");
    check_hr("a name in another case", ITypeLib_IsName(l, name, 0, &is), S_OK);
    check("is there, and is corrected", is && !wcscmp(name, L"ICalc"));
    wcscpy(name, L"ICALC");
    check_hr("the same", ITypeLib_FindName(l, name, 0, &t, &id, &n), S_OK);
    check("of FindName", n == 1 && t && id == MEMBERID_NIL && !wcscmp(name, L"ICalc"));
    if (t) ITypeInfo_Release(t);
    // "When binding to a variable, specify the flag INVOKE_PROPERTYGET."
    n = 1;
    wcscpy(name, L"Colour");
    ITypeLib_FindName(l, name, 0, &t, &id, &n);
    ITypeInfo_GetTypeComp(t, &c);
    ITypeInfo_Release(t);
    wcscpy(name, L"Red");
    check_hr("a variable is no method", ITypeComp_Bind(c, name, 0, INVOKE_FUNC, &t, &kind, &p), TYPE_E_TYPEMISMATCH);
    check_hr("it is a property", ITypeComp_Bind(c, name, 0, INVOKE_PROPERTYGET, &t, &kind, &p), S_OK);
    check("with a description", kind == DESCKIND_VARDESC);
    if (kind == DESCKIND_VARDESC) {
        ITypeInfo_ReleaseVarDesc(t, p.lpvardesc);
        ITypeInfo_Release(t);
    }
    ITypeComp_Release(c);

    const SYSKIND system = sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32;
    HKEY k;
    check_hr("what is not registered", UnRegisterTypeLib(&SAMPLER_ID, 1, 18, 0x409, system), TYPE_E_REGISTRYACCESS);
    check_hr("for the user", RegisterTypeLibForUser(l, path, NULL), S_OK);
    LONG e = RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\TypeLib\\{03020160-0504-0706-0809-0A0B0C0D0E0F}\\1.12", 0, KEY_READ, &k);
    check("it is in the user's keys", !e);
    if (!e) RegCloseKey(k);
    check_hr("it is found", LoadRegTypeLib(&SAMPLER_ID, 1, 18, 0x409, &again), S_OK);
    check("the same object", again == l);
    if (again) ITypeLib_Release(again);
    // The locale asked for, its language or none: it is there in English only (native
    // run D28).
    check_hr("in another locale", LoadRegTypeLib(&SAMPLER_ID, 1, 18, 0x411, &again), TYPE_E_LIBNOTREGISTERED);
    if (again) ITypeLib_Release(again);
    check_hr("not for the user any more", UnRegisterTypeLibForUser(&SAMPLER_ID, 1, 18, 0x409, system), S_OK);
    check_hr("it is not found", LoadRegTypeLib(&SAMPLER_ID, 1, 18, 0x409, &again), TYPE_E_LIBNOTREGISTERED);
    check("the last reference", ITypeLib_Release(l) == 0);

    // Files that are damaged, at every place.
    unsigned char bad[sizeof SAMPLER];
    int alive = 0;
    static char text[200000];
    for (unsigned i = 0; i < sizeof SAMPLER; i += 37) {
        memcpy(bad, SAMPLER, sizeof bad);
        bad[i] ^= 0x5A;
        bad[(i * 7 + 3) % sizeof bad] = 0xFF;
        file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
        WriteFile(file, bad, sizeof bad, &done, NULL);
        CloseHandle(file);
        l = NULL;
        if (SUCCEEDED(LoadTypeLibEx(path, REGKIND_NONE, &l)) && l) {
            if (i % 5 == 0) dumped(l, text, sizeof text);
            ITypeLib_Release(l);
        }
        alive++;
    }
    check("damaged files", alive != 0);
    DeleteFileW(path);
}

// Two libraries, each with an interface and an alias of a pointer to the
// other's interface.
static const GUID ROUND[2] = {ID(0x21), ID(0x22)}, ROUND_FACE[2] = {ID(0x23), ID(0x24)}, ROUND_ALIAS[2] = {ID(0x25), ID(0x26)};

static ICreateTypeLib2 *round_library(const WCHAR *path, int n) {
    DO(CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, path, &lib));
    DO(ICreateTypeLib2_SetName(lib, (LPOLESTR)(n ? L"Second" : L"First")));
    DO(ICreateTypeLib2_SetGuid(lib, &ROUND[n]));
    DO(ICreateTypeLib2_SetVersion(lib, 1, 0));
    ICreateTypeInfo2 *t = new_type(L"IOne", TKIND_INTERFACE, &ROUND_FACE[n]);
    DO(ICreateTypeInfo2_AddImplType(t, 0, std_ref(t, &IID_IUnknown)));
    lay_out("layout of its interface", t);
    ICreateTypeInfo2_Release(t);
    return lib;
}

static void round_alias(ICreateTypeLib2 *l, int n, ITypeLib *other) {
    ITypeInfo *face = NULL;
    HREFTYPE h = 0;
    lib = l;
    ICreateTypeInfo2 *t = new_type(L"Other", TKIND_ALIAS, &ROUND_ALIAS[n]);
    DO(ITypeLib_GetTypeInfoOfGuid(other, &ROUND_FACE[!n], &face));
    DO(ICreateTypeInfo2_AddRefTypeInfo(t, face, &h));
    TYPEDESC of = user(h), ptr = over(VT_PTR, &of);
    DO(ICreateTypeInfo2_SetTypeDescAlias(t, &ptr));
    lay_out("layout of its alias", t);
    ITypeInfo_Release(face);
    ICreateTypeInfo2_Release(t);
}

// The library of the interface that library `l`'s alias points to.
static ITypeLib *across(ITypeLib *l, int n) {
    ITypeInfo *t = NULL, *face = NULL;
    ITypeLib *to = NULL;
    TYPEATTR *a = NULL;
    UINT i;
    check_hr("the alias", ITypeLib_GetTypeInfoOfGuid(l, &ROUND_ALIAS[n], &t), S_OK);
    if (!t) return NULL;
    ITypeInfo_GetTypeAttr(t, &a);
    check_hr("the other library's interface", ITypeInfo_GetRefTypeInfo(t, a->tdescAlias.lptdesc->hreftype, &face), S_OK);
    ITypeInfo_ReleaseTypeAttr(t, a);
    ITypeInfo_Release(t);
    if (!face) return NULL;
    ITypeInfo_GetTypeAttr(face, &a);
    check("is that one", IsEqualGUID(&a->guid, &ROUND_FACE[!n]));
    ITypeInfo_ReleaseTypeAttr(face, a);
    ITypeInfo_GetContainingTypeLib(face, &to, &i);
    ITypeInfo_Release(face);
    return to;
}

// Libraries that import each other go when the program has no reference to
// either (inferred).
static void round(void) {
    WCHAR path[2][MAX_PATH];
    ICreateTypeLib2 *made[2];
    ITypeLib *l[2] = {NULL, NULL};
    for (int i = 0; i < 2; i++) {
        GetTempPathW(MAX_PATH, path[i]);
        wcscat(path[i], i ? L"m11_b_p15_second.tlb" : L"m11_b_p15_first.tlb");
        made[i] = round_library(path[i], i);
        ICreateTypeLib2_QueryInterface(made[i], &IID_ITypeLib, (void **)&l[i]);
    }
    for (int i = 0; i < 2; i++) round_alias(made[i], i, l[!i]);
    for (int i = 0; i < 2; i++) {
        ITypeLib *to = across(l[i], i);
        check("  of the library that is being made", to == l[!i]);
        if (to) ITypeLib_Release(to);
        check_hr("save", ICreateTypeLib2_SaveAllChanges(made[i]), S_OK);
    }
    for (int i = 0; i < 2; i++) ITypeLib_Release(l[i]);
    check("the last reference to the first", ICreateTypeLib2_Release(made[0]) == 0);
    check("the last reference to the second", ICreateTypeLib2_Release(made[1]) == 0);

    // From their files, beginning with either.
    for (int i = 0; i < 2; i++) {
        l[0] = NULL;
        check_hr("load one", LoadTypeLibEx(path[i], REGKIND_NONE, &l[0]), S_OK);
        if (!l[0]) return;
        l[1] = across(l[0], i);
        ITypeLib *back = l[1] ? across(l[1], !i) : NULL, *again = back ? across(back, i) : NULL;
        check("there and back is the same library", back == l[0]);
        check("and there again", again && again == l[1]);
        if (again) ITypeLib_Release(again);
        if (back) ITypeLib_Release(back);
        // Only the second is held: the first can come back from its file.
        check("the last reference to it", ITypeLib_Release(l[0]) == 0);
        if (!l[1]) return;
        back = across(l[1], !i);
        check("it is there again", back != NULL);
        if (back) ITypeLib_Release(back);
        check("the last reference to the other", ITypeLib_Release(l[1]) == 0);
    }
    for (int i = 0; i < 2; i++) DeleteFileW(path[i]);
}

// Records of a library that was made for pointers of the other size have the
// layout of this process, and the packing 4 of one for 32-bit systems is 8 where
// pointers have 8 bytes (run 52106714478, `reading` of m11_waves_tlb_probe). That
// another packing stays what it is is inferred.
static void other_pointers(void) {
    const int P = sizeof(void *);
    WCHAR path[MAX_PATH];
    TYPEDESC i4 = plain(VT_I4), r8 = plain(VT_R8), bstr = plain(VT_BSTR);
    ITypeLib *l = NULL;
    TYPEATTR *a;
    VARDESC *v;
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_other.tlb");
    DO(CreateTypeLib2(P == 8 ? SYS_WIN32 : SYS_WIN64, path, &lib));
    DO(ICreateTypeLib2_SetGuid(lib, &ROUND[0]));
    for (int packed = 0; packed < 2; packed++) {
        ICreateTypeInfo2 *t = new_type(packed ? L"Packed" : L"Plain", TKIND_RECORD, packed ? &REC : &UNION);
        if (packed) DO(ICreateTypeInfo2_SetAlignment(t, 2));
        field(t, 0, L"Number", &i4);
        field(t, 1, L"Text", &bstr);
        field(t, 2, L"Real", &r8);
        lay_out("layout of a record", t);
        ICreateTypeInfo2_Release(t);
    }
    check_hr("save", ICreateTypeLib2_SaveAllChanges(lib), S_OK);
    ICreateTypeLib2_Release(lib);
    check_hr("load a library for other pointers", LoadTypeLibEx(path, REGKIND_NONE, &l), S_OK);
    if (!l) return;
    for (int packed = 0; packed < 2; packed++) {
        ITypeInfo2 *t = type(l, packed ? &REC : &UNION);
        ITypeInfo2_GetTypeAttr(t, &a);
        check(packed ? "a packed record's size" : "a record's size", packed ? a->cbSizeInstance == 12 + P && a->cbAlignment == 2 : a->cbSizeInstance == 8 + 2 * P && a->cbAlignment == P);
        ITypeInfo2_ReleaseTypeAttr(t, a);
        ITypeInfo2_GetVarDesc(t, 2, &v);
        check("where its last field is", v->oInst == (packed ? 4 + P : 2 * P));
        ITypeInfo2_ReleaseVarDesc(t, v);
        ITypeInfo2_Release(t);
    }
    ITypeLib_Release(l);
    DeleteFileW(path);
}

// Type libraries in the resources of a file, which is a copy of this program.
static void resources(void) {
    static WCHAR path[MAX_PATH], name[MAX_PATH + 8];
    ITypeLib *l = NULL;
    GetModuleFileNameW(NULL, name, MAX_PATH);
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_resources.dll");
    check("a copy of the program", CopyFileW(name, path, FALSE));
    for (int step = 0; step < 2; step++) {
        const int id = step ? 1 : 2;
        HANDLE h = BeginUpdateResourceW(path, FALSE);
        check("a library as a resource", UpdateResourceW(h, L"TYPELIB", MAKEINTRESOURCEW(id), 0x409, (void *)SAMPLER, sizeof SAMPLER) && EndUpdateResourceW(h, FALSE));
        // Learn: "By default, the type library is extracted from the first
        // resource of type ITypeLib." That this is number 1 is inferred.
        HRESULT hr = LoadTypeLibEx(path, REGKIND_NONE, &l);
        check_hr(step ? "the first library, with a resource 1" : "the first library, without a resource 1", hr, step ? S_OK : TYPE_E_CANTLOADLIBRARY);
        if (l) ITypeLib_Release(l), l = NULL;
        for (int n = 1; n < 4; n++) {
            char what[40];
            swprintf(name, MAX_PATH + 8, L"%ls\\%d", path, n);
            snprintf(what, sizeof what, "resource %d", n);
            check_hr(what, LoadTypeLibEx(name, REGKIND_NONE, &l), n == 2 || (n == 1 && step) ? S_OK : TYPE_E_CANTLOADLIBRARY);
            if (l) ITypeLib_Release(l), l = NULL;
        }
    }
    DeleteFileW(path);
}

int main(void) {
    static char first[200000], second[200000];
    WCHAR path[MAX_PATH];
    ITypeLib *l = NULL;
    CoInitialize(NULL);
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_typelib_own.tlb");
    check_hr("CreateTypeLib2", CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, path, &lib), S_OK);
    build();
    check_hr("save", ICreateTypeLib2_SaveAllChanges(lib), S_OK);
    ICreateTypeLib2_QueryInterface(lib, &IID_ITypeLib, (void **)&l);
    made_types(l);
    char *a = dumped(l, first, sizeof first);
    ITypeLib_Release(l);
    ICreateTypeLib2_Release(lib);
    l = NULL;
    check_hr("load what was saved", LoadTypeLibEx(path, REGKIND_NONE, &l), S_OK);
    if (!l) return finish();
    made_types(l);
    char *b = dumped(l, second, sizeof second);
    check("the file says the same as the library that was made", strlen(a) > 5000 && !strcmp(a, b));
    for (char *x = a, *y = b; *x && *y && strcmp(a, b);) {
        size_t n = strcspn(x, "\n"), m = strcspn(y, "\n");
        if (n != m || memcmp(x, y, n)) {
            printf("made:   %.*s\nloaded: %.*s\n", (int)n, x, (int)m, y);
            break;
        }
        x += n + 1;
        y += m + 1;
    }
    ITypeLib_Release(l);
    DeleteFileW(path);
    refusals();
    deletes();
    older();
    resources();
    round();
    other_pointers();
    loaded();
    CoUninitialize();
    return finish();
}
