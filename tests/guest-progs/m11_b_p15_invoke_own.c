// level: crt
// link: oleaut32 ole32 uuid
//
// M11, P15 (D1321): calls through type information, where the oracle does not
// do what Learn has, or where Learn has nothing and the decision marks the rule
// inferred: which argument is wrong, how many there may be, arguments with
// names, functions that take any number, declared dispinterfaces, results that
// need room, and the refusals. As with m11_b_p15_invoke, run 52106714478 says
// nothing of it.
#include "m11_b_p15_check.h"

#include "m11_b_p15_calc.h"

static Calc *calc;
static ITypeInfo *info;
static VARIANT result;
static EXCEPINFO x;
static UINT wrong;

// Call member `id` with `args`: what is returned, what the object said, and
// which argument is wrong (99 for none).
static void invoke(const char *what, DISPID id, WORD flags, HRESULT want, const char *says, UINT at) {
    VariantClear(&result);
    memset(&x, 0, sizeof x);
    wrong = 99;
    said[0] = 0;
    HRESULT hr = DispInvoke(calc, info, id, flags, &params, &result, &x, &wrong);
    done_with_args();
    int ok = hr == want && !strcmp(said, says) && wrong == at;
    if (!ok) printf("%lx, argument %u, said: %s", (unsigned long)hr, wrong, said);
    check(what, ok);
}

static void name(DISPID id) { named[params.cNamedArgs++] = id; }

static void counts(void) {
    for (int i = 5; i > 0; i--) arg_i4(i);
    invoke("five arguments for four", 6, DISPATCH_METHOD, DISP_E_BADPARAMCOUNT, "", 99);
    invoke("none for one that is needed", 6, DISPATCH_METHOD, DISP_E_BADPARAMCOUNT, "", 99);
    arg_missing();
    invoke("one that is needed is left out", 6, DISPATCH_METHOD, DISP_E_PARAMNOTOPTIONAL, "", 0);
    arg_text(L"3");
    V_R8(arg(VT_R8)) = 0.5;
    arg_i4(1);
    invoke("any number", 8, DISPATCH_METHOD, S_OK, "  Sum(1, 1 dims, 0 0, 0..1: R8 0.5 BSTR '3')\n", 99);
    check("  its sum", V_VT(&result) == VT_R8 && V_R8(&result) == 4.5);
    invoke("any number, without the first", 8, DISPATCH_METHOD, DISP_E_BADPARAMCOUNT, "", 99);
}

// By native run D30, as which argument is wrong everywhere here.
static void names(void) {
    arg_i4(1);
    name(9);
    invoke("a name that no parameter has", 6, DISPATCH_METHOD, DISP_E_BADPARAMCOUNT, "", 99);
    arg_i4(1);
    arg_i4(2);
    name(0);
    name(-20);
    invoke("the second name is wrong", 6, DISPATCH_METHOD, DISP_E_PARAMNOTFOUND, "", 99);
    arg_i4(1);
    arg_i4(2);
    name(0);
    invoke("a parameter given twice", 6, DISPATCH_METHOD, DISP_E_PARAMNOTFOUND, "", 99);
    arg_text(L"x");
    arg_i4(3);
    invoke("an assignment whose value has no name", 5, DISPATCH_PROPERTYPUT, DISP_E_PARAMNOTFOUND, "", 99);
    arg_text(L"x");
    arg_i4(3);
    name(DISPID_PROPERTYPUT);
    name(0);
    invoke("an assignment, all by names", 5, DISPATCH_PROPERTYPUT, S_OK, "  put Item(3, 'x')\n", 99);
    arg_text(L"x");
    name(DISPID_PROPERTYPUT);
    invoke("an assignment without its index", 5, DISPATCH_PROPERTYPUT, DISP_E_BADPARAMCOUNT, "", 99);
    arg_text(L"x");
    arg_i4(4);
    arg_i4(3);
    name(DISPID_PROPERTYPUT);
    invoke("an assignment with an index too many", 5, DISPATCH_PROPERTYPUT, DISP_E_BADPARAMCOUNT, "", 99);
}

static void conversions(void) {
    arg_i4(1);
    arg_text(L"no number");
    arg_i4(1);
    invoke("the second of three is wrong", 6, DISPATCH_METHOD, DISP_E_TYPEMISMATCH, "", 1);
    arg_i4(70000);
    invoke("too large", 7, DISPATCH_METHOD, DISP_E_OVERFLOW, "", 0);
    arg(0x4D);
    invoke("no type of a VARIANT", 7, DISPATCH_METHOD, DISP_E_BADVARTYPE, "", 0);
    arg_i4(1);
    arg_i4(1);
    invoke("numbers for objects", 15, DISPATCH_METHOD, DISP_E_TYPEMISMATCH, "", 1);

    arg_i4(3);
    arg_i4(2);
    arg_text(L"1");
    invoke("values for pointers", 10, DISPATCH_METHOD, S_OK, "  Change(1, '2', I4 3)\n", 99);
    // A VARIANT that refers to another gives what is there.
    VARIANT v;
    V_VT(&v) = VT_I4;
    V_I4(&v) = 8;
    V_VARIANTREF(arg(VT_VARIANT | VT_BYREF)) = &v;
    invoke("a reference to a VARIANT", 7, DISPATCH_METHOD, S_OK, "  Local(8, 409)\n", 99);
    check("  its result", V_VT(&result) == VT_I4 && V_I4(&result) == 16);
    SHORT n = 9;
    V_I2REF(arg(VT_I2 | VT_BYREF)) = &n;
    invoke("a reference to a number", 7, DISPATCH_METHOD, S_OK, "  Local(9, 409)\n", 99);
    n = 0;
    V_I2REF(arg(VT_I2 | VT_BYREF)) = &n;
    invoke("a reference of another type", 5, DISPATCH_PROPERTYGET, S_OK, "  get Item(0)\n", 99);
    check("  its result", V_VT(&result) == VT_BSTR && !wcscmp(V_BSTR(&result), L"item 0"));
}

// Change(LONG *, BSTR *, VARIANT *) with references. One of another type is
// refused, for a VARIANT with the right type too: Microsoft's KB 244012, and
// "In, Out, In-Out, Make Up Your Mind Already" on Learn.
static void references(void) {
    VARIANT v, any;
    LONG n = 1;
    SHORT small = 1;
    BSTR s = SysAllocString(L"mine");
    V_VT(&any) = VT_I4;
    V_I4(&any) = 5;
    V_VARIANTREF(arg(VT_VARIANT | VT_BYREF)) = &any;
    V_BSTRREF(arg(VT_BSTR | VT_BYREF)) = &s;
    V_I2REF(arg(VT_I2 | VT_BYREF)) = &small;
    invoke("a SHORT's address for a LONG's", 10, DISPATCH_METHOD, DISP_E_TYPEMISMATCH, "", 2);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = s;
    V_VARIANTREF(arg(VT_VARIANT | VT_BYREF)) = &any;
    V_VARIANTREF(arg(VT_VARIANT | VT_BYREF)) = &v;
    V_I4REF(arg(VT_I4 | VT_BYREF)) = &n;
    invoke("a VARIANT's address for its string's", 10, DISPATCH_METHOD, DISP_E_TYPEMISMATCH, "", 1);
    check("  nothing is changed", n == 1 && small == 1 && !wcscmp(s, L"mine") && V_VT(&any) == VT_I4 && V_I4(&any) == 5);
    V_VARIANTREF(arg(VT_VARIANT | VT_BYREF)) = &any;
    V_BSTRREF(arg(VT_BSTR | VT_BYREF)) = &s;
    V_INTREF(arg(VT_INT | VT_BYREF)) = (INT *)&n;
    // Native run D30.
    invoke("an INT's address for a LONG's", 10, DISPATCH_METHOD, DISP_E_TYPEMISMATCH, "", 2);
    V_VARIANTREF(arg(VT_VARIANT | VT_BYREF)) = &any;
    V_BSTRREF(arg(VT_BSTR | VT_BYREF)) = &s;
    V_I4REF(arg(VT_I4 | VT_BYREF)) = &n;
    invoke("addresses", 10, DISPATCH_METHOD, S_OK, "  Change(1, 'mine', I4 5)\n", 99);
    check("  all are changed", n == 2 && !wcscmp(s, L"changed") && V_VT(&any) == VT_BOOL);
    V_VT(&any) = VT_I4;
    V_I4(&any) = 5;
    // Without a reference the function changes what nobody sees.
    V_VARIANTREF(arg(VT_VARIANT | VT_BYREF)) = &any;
    arg_text(L"a copy");
    arg_i4(7);
    invoke("values, and a reference to a VARIANT", 10, DISPATCH_METHOD, S_OK, "  Change(7, 'a copy', I4 5)\n", 99);
    check("  the VARIANT is changed", V_VT(&any) == VT_BOOL && V_BOOL(&any) == VARIANT_TRUE);
    SysFreeString(s);
}

static void failures(void) {
    DISPPARAMS none = {NULL, NULL, 0, 0}, bad = {NULL, NULL, 1, 0}, more = {args, named, 0, 1};
    check_hr("no object", DispInvoke(NULL, info, 0, DISPATCH_PROPERTYGET, &none, NULL, NULL, NULL), E_INVALIDARG);
    check_hr("no type", DispInvoke(calc, NULL, 0, DISPATCH_PROPERTYGET, &none, NULL, NULL, NULL), E_INVALIDARG);
    check_hr("no parameters", DispInvoke(calc, info, 0, DISPATCH_PROPERTYGET, NULL, NULL, NULL, NULL), E_INVALIDARG);
    check_hr("arguments that are not there", DispInvoke(calc, info, 5, DISPATCH_PROPERTYGET, &bad, NULL, NULL, NULL), E_INVALIDARG);
    check_hr("more names than arguments", DispInvoke(calc, info, 5, DISPATCH_PROPERTYGET, &more, NULL, NULL, NULL), E_INVALIDARG);
    check_hr("nothing for a result", DispInvoke(calc, info, 0, DISPATCH_PROPERTYGET, &none, NULL, NULL, NULL), S_OK);
    check_hr("no flags", DispInvoke(calc, info, 0, 0, &none, NULL, NULL, NULL), DISP_E_MEMBERNOTFOUND);
    arg_i4(E_ACCESSDENIED);
    check_hr("a failure without EXCEPINFO", DispInvoke(calc, info, 9, DISPATCH_METHOD, &params, NULL, NULL, NULL), DISP_E_EXCEPTION);
    done_with_args();
    // An error object of before is not this call's.
    ICreateErrorInfo *c;
    IErrorInfo *e = NULL;
    CreateErrorInfo(&c);
    ICreateErrorInfo_SetSource(c, (LPOLESTR)L"old");
    ICreateErrorInfo_QueryInterface(c, &IID_IErrorInfo, (void **)&e);
    ICreateErrorInfo_Release(c);
    SetErrorInfo(0, e);
    IErrorInfo_Release(e);
    arg_i4(E_ACCESSDENIED & ~1);
    invoke("a failure without an error object", 9, DISPATCH_METHOD, DISP_E_EXCEPTION, "  Fail(80070004)\n", 99);
    check("  says nothing more", x.scode == (E_ACCESSDENIED & ~1) && !x.bstrSource && !x.bstrDescription);
}

// Which functions are called, and what of their answers is passed on
// (inferred): one that is restricted is not there, and every success is S_OK.
static void restricted(void) {
    static const GUID MORE = {0x5B1C0031, 0x7A11, 0x4F01, {1, 2, 3, 4, 5, 6, 7, 8}};
    ICreateTypeLib2 *made = NULL;
    ICreateTypeInfo *t = NULL;
    ITypeInfo *base = NULL, *own = info;
    HREFTYPE h = 0;
    TYPEDESC bstr = {.vt = VT_BSTR};
    ELEMDESC p[2] = {{.tdesc.vt = VT_I4, .paramdesc.wParamFlags = PARAMFLAG_FIN}, {.tdesc = {.lptdesc = &bstr, .vt = VT_PTR}, .paramdesc.wParamFlags = PARAMFLAG_FOUT | PARAMFLAG_FRETVAL}};

    arg_i4(2);
    invoke("a success that is not S_OK", 9, DISPATCH_METHOD, S_OK, "  Fail(2)\n", 99);

    ITypeInfo_GetRefTypeOfImplType(own, 0, &h);
    ITypeInfo_GetRefTypeInfo(own, h, &base);
    check_hr("a library", CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, L"x.tlb", &made), S_OK);
    ICreateTypeLib2_CreateTypeInfo(made, (LPOLESTR)L"IMore", TKIND_INTERFACE, &t);
    ICreateTypeInfo_SetGuid(t, &MORE);
    ICreateTypeInfo_SetTypeFlags(t, TYPEFLAG_FDUAL | TYPEFLAG_FOLEAUTOMATION);
    ICreateTypeInfo_AddRefTypeInfo(t, base, &h);
    check_hr("  with an interface", ICreateTypeInfo_AddImplType(t, 0, h), S_OK);
    // Both are get_Item.
    for (int i = 0; i < 2; i++) {
        FUNCDESC f = {.memid = i + 1, .lprgelemdescParam = p, .funckind = FUNC_PUREVIRTUAL, .invkind = INVOKE_FUNC, .callconv = CC_STDCALL, .cParams = 2, .oVft = 8 * sizeof(void *),
                      .elemdescFunc.tdesc.vt = VT_HRESULT, .wFuncFlags = i ? 0 : FUNCFLAG_FRESTRICTED};
        check_hr("  and a function", ICreateTypeInfo_AddFuncDesc(t, i, &f), S_OK);
        ICreateTypeInfo_SetFuncAndParamNames(t, i, (LPOLESTR[]){(LPOLESTR)(i ? L"Free" : L"Bound")}, 1);
    }
    check_hr("  and its layout", ICreateTypeInfo_LayOut(t), S_OK);
    ITypeInfo_Release(base);
    ICreateTypeInfo_QueryInterface(t, &IID_ITypeInfo, (void **)&info);
    ICreateTypeInfo_Release(t);
    arg_i4(3);
    invoke("a restricted function", 1, DISPATCH_METHOD, DISP_E_MEMBERNOTFOUND, "", 99);
    arg_i4(4);
    invoke("one that is not", 2, DISPATCH_METHOD, S_OK, "  get Item(4)\n", 99);
    ITypeInfo_Release(info);
    ICreateTypeLib2_Release(made);
    info = own;
}

// What a declared dispinterface has, the object's own Invoke does.
static void events(ITypeLib *l) {
    ITypeInfo *own = info;
    info = type_of(l, &S_EVENTS);
    arg_text(L"b");
    arg_i4(1);
    invoke("a method of a dispinterface", 1, DISPATCH_METHOD, S_OK, "  Invoke(1, no iid, flags 1, 2 and 0 arguments)\n", 99);
    check("  its result", V_VT(&result) == VT_I4 && V_I4(&result) == 1001);
    invoke("a value of a dispinterface", 2, DISPATCH_PROPERTYGET, S_OK, "  Invoke(2, no iid, flags 2, 0 and 0 arguments)\n", 99);
    invoke("what it does not have", 3, DISPATCH_METHOD, DISP_E_MEMBERNOTFOUND, "", 99);
    invoke("a method that is no value", 1, DISPATCH_PROPERTYGET, DISP_E_MEMBERNOTFOUND, "", 99);
    ITypeInfo_Release(info);
    info = own;
}

static VARIANT WINAPI gives_variant(LONG n) {
    VARIANT v;
    VariantInit(&v);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = SysAllocStringLen(NULL, n);
    return v;
}
static float WINAPI half(float a) { return a / 2; }
static CY WINAPI money(CY a, CY b) {
    a.int64 -= b.int64;
    return a;
}
static double WINAPI many(BYTE a, double b, DECIMAL c, VARIANT d, float e, SHORT f) {
    double v = 0;
    VarR8FromDec(&c, &v);
    return a + b + v + V_I4(&d) + e + f;
}
static LONG __cdecl last(LONG a, ...) { return a; }

static void functions(void) {
    VARIANT v[6], r;
    VARIANTARG *which[] = {&v[0], &v[1], &v[2], &v[3], &v[4], &v[5]};
    VARTYPE types[] = {VT_UI1, VT_R8, VT_DECIMAL, VT_VARIANT, VT_R4, VT_I2};
    VariantInit(&r);
    memset(v, 0, sizeof v);
    V_UI1(&v[0]) = 1;
    V_R8(&v[1]) = 0.25;
    VarDecFromI4(300, &V_DECIMAL(&v[2]));
    V_VT(&v[3]) = VT_I4;
    V_I4(&v[3]) = 5000;
    V_R4(&v[4]) = 0.5f;
    V_I2(&v[5]) = -1;
    check_hr("arguments of every size", DispCallFunc(NULL, (ULONG_PTR)many, CC_STDCALL, VT_R8, 6, types, which, &r), S_OK);
    check("  their sum", V_VT(&r) == VT_R8 && V_R8(&r) == 5300.75);

    VARTYPE i4 = VT_I4, r4 = VT_R4, cy[] = {VT_CY, VT_CY}, odd = 0x4D;
    V_VT(&v[0]) = VT_I4;
    V_I4(&v[0]) = 3;
    check_hr("a VARIANT is returned", DispCallFunc(NULL, (ULONG_PTR)gives_variant, CC_STDCALL, VT_VARIANT, 1, &i4, which, &r), S_OK);
    check("  the text", V_VT(&r) == VT_BSTR && SysStringLen(V_BSTR(&r)) == 3);
    VariantClear(&r);
    V_VT(&v[0]) = VT_R4;
    V_R4(&v[0]) = 5;
    check_hr("a float is returned", DispCallFunc(NULL, (ULONG_PTR)half, CC_STDCALL, VT_R4, 1, &r4, which, &r), S_OK);
    check("  its value", V_VT(&r) == VT_R4 && V_R4(&r) == 2.5f);
    V_VT(&v[0]) = V_VT(&v[1]) = VT_CY;
    V_CY(&v[0]).int64 = 1;
    V_CY(&v[1]).int64 = 0x100000003;
    check_hr("a CY is returned", DispCallFunc(NULL, (ULONG_PTR)money, CC_STDCALL, VT_CY, 2, cy, which, &r), S_OK);
    check("  its value", V_VT(&r) == VT_CY && V_CY(&r).int64 == -0x100000002LL);

    // More arguments than a page of the stack holds.
    static VARIANT one;
    static VARIANTARG *all[3000];
    static VARTYPE same[3000];
    V_VT(&one) = VT_I4;
    V_I4(&one) = 77;
    for (int i = 0; i < 3000; i++) all[i] = &one, same[i] = VT_I4;
    check_hr("3000 arguments", DispCallFunc(NULL, (ULONG_PTR)last, CC_CDECL, VT_I4, 3000, same, all, &r), S_OK);
    check("  the first", V_VT(&r) == VT_I4 && V_I4(&r) == 77);

    check_hr("a convention that is not called", DispCallFunc(NULL, (ULONG_PTR)half, CC_PASCAL, VT_R4, 1, &r4, which, &r), E_INVALIDARG);
    check_hr("no function", DispCallFunc(NULL, 0, CC_STDCALL, VT_R4, 1, &r4, which, &r), E_INVALIDARG);
    check_hr("arguments without types", DispCallFunc(NULL, (ULONG_PTR)half, CC_STDCALL, VT_R4, 1, NULL, which, &r), E_INVALIDARG);
    check_hr("no type of an argument", DispCallFunc(NULL, (ULONG_PTR)half, CC_STDCALL, VT_R4, 1, &odd, which, &r), E_INVALIDARG);
}

static void parameters(void) {
    VARIANT r;
    VariantInit(&r);
    arg_i4(300);
    arg_i4(200);
    arg_i4(100);
    name(5);
    check_hr("the named one", DispGetParam(&params, 5, VT_I4, &r, &wrong), S_OK);
    check("  is found by its name", V_I4(&r) == 300);
    wrong = 99;
    check_hr("its place", DispGetParam(&params, 2, VT_I4, &r, &wrong), DISP_E_PARAMNOTFOUND);
    wrong = 99;
    check_hr("a small number", DispGetParam(&params, 0, VT_I1, &r, &wrong), S_OK);
    check("  its value", V_VT(&r) == VT_I1 && V_I1(&r) == 100);
    check_hr("too large", DispGetParam(&params, 5, VT_UI1, &r, &wrong), DISP_E_OVERFLOW);
    check("  names no argument", wrong == 99);
    check_hr("no type", DispGetParam(&params, 0, 0x4D, &r, &wrong), DISP_E_BADVARTYPE);
    check_hr("no parameters", DispGetParam(NULL, 0, VT_I4, &r, &wrong), E_INVALIDARG);
    check_hr("no result", DispGetParam(&params, 0, VT_I4, NULL, &wrong), E_INVALIDARG);
    V_VT(&r) = VT_BSTR;
    V_BSTR(&r) = SysAllocString(L"released first");
    check_hr("into a VARIANT that has something", DispGetParam(&params, 0, VT_BSTR, &r, NULL), S_OK);
    check("  has the new text", V_VT(&r) == VT_BSTR && !wcscmp(V_BSTR(&r), L"100"));
    VariantClear(&r);
    done_with_args();
}

static LONG STDMETHODCALLTYPE twice(void *this, LONG n) { return 2 * n; }

static void tables(void) {
    static PARAMDATA n[] = {{(OLECHAR *)L"Number", VT_I4}}, odd[] = {{(OLECHAR *)L"Odd", 0x4D}};
    METHODDATA m = {(OLECHAR *)L"Twice", n, 6, 0, CC_STDCALL, 1, DISPATCH_METHOD, VT_I4};
    INTERFACEDATA data = {&m, 1};
    void *table[] = {(void *)twice}, *object = table;
    ITypeInfo *t = NULL;
    FUNCDESC *f = NULL;
    TYPEATTR *a = NULL;
    IUnknown *u = NULL;
    IDispatch *d = NULL;
    VARIANT r;
    VariantInit(&r);

    check_hr("no table", CreateDispTypeInfo(NULL, 0, &t), E_INVALIDARG);
    check_hr("no room", CreateDispTypeInfo(&data, 0, NULL), E_INVALIDARG);
    check_hr("no locale", CreateDispTypeInfo(&data, 0xABCD, &t), E_INVALIDARG);
    m.ppdata = odd;
    check_hr("no type", CreateDispTypeInfo(&data, 0, &t), E_INVALIDARG);
    m.ppdata = n;
    check_hr("a table", CreateDispTypeInfo(&data, 0, &t), S_OK);
    if (!t) return;
    check_hr("its attributes", ITypeInfo_GetTypeAttr(t, &a), S_OK);
    if (a) {
        check("  one function", a->cFuncs == 1 && a->cVars == 0);
        ITypeInfo_ReleaseTypeAttr(t, a);
    }
    check_hr("its function", ITypeInfo_GetFuncDesc(t, 0, &f), S_OK);
    if (f) {
        check("  is described", f->memid == 6 && f->invkind == INVOKE_FUNC && f->cParams == 1 && f->oVft == 0 && f->elemdescFunc.tdesc.vt == VT_I4 && f->lprgelemdescParam[0].tdesc.vt == VT_I4);
        ITypeInfo_ReleaseFuncDesc(t, f);
    }
    check_hr("no second one", ITypeInfo_GetFuncDesc(t, 1, &f), TYPE_E_ELEMENTNOTFOUND);

    check_hr("no outer object", CreateStdDispatch(NULL, &object, t, &u), E_INVALIDARG);
    check_hr("no object", CreateStdDispatch((IUnknown *)calc, NULL, t, &u), E_INVALIDARG);
    check_hr("no type", CreateStdDispatch((IUnknown *)calc, &object, NULL, &u), E_INVALIDARG);
    check_hr("an IDispatch", CreateStdDispatch((IUnknown *)calc, &object, t, &u), S_OK);
    ITypeInfo_Release(t);
    if (!u) return;
    IUnknown_QueryInterface(u, &IID_IDispatch, (void **)&d);
    check_hr("its type", IDispatch_GetTypeInfo(d, 0, 0, &t), S_OK);
    if (t) ITypeInfo_Release(t);
    check_hr("no second type", IDispatch_GetTypeInfo(d, 1, 0, &t), DISP_E_BADINDEX);
    arg_i4(21);
    check_hr("with an interface", IDispatch_Invoke(d, 6, &IID_IDispatch, 0, DISPATCH_METHOD, &params, &r, NULL, NULL), DISP_E_UNKNOWNINTERFACE);
    check_hr("a call", IDispatch_Invoke(d, 6, &IID_NULL, 0, DISPATCH_METHOD, &params, &r, NULL, NULL), S_OK);
    check("  its result", V_VT(&r) == VT_I4 && V_I4(&r) == 42);
    done_with_args();
    IDispatch_Release(d);
    IUnknown_Release(u);
}

// After a name that nobody has the others are not looked for. Native run D34,
// where m11_b_p15_invoke asked it; Wine gives the place of the last one.
static void unknown_name(void) {
    WCHAR *all[] = {(WCHAR *)L"Call", (WCHAR *)L"nothing", (WCHAR *)L"Any"};
    DISPID ids[3] = {77, 77, 77};
    check_hr("a name that is not there", DispGetIDsOfNames(info, all, 3, ids), DISP_E_UNKNOWNNAME);
    check("  what is found", ids[0] == 6 && ids[1] == DISPID_UNKNOWN && ids[2] == DISPID_UNKNOWN);
}

int main(void) {
    CoInitialize(NULL);
    calc = new_calc();
    ITypeLib *l = sampler();
    if (!l) return 1;
    info = type_of(l, &S_CALC);
    unknown_name();
    counts();
    names();
    conversions();
    references();
    failures();
    restricted();
    events(l);
    functions();
    parameters();
    tables();
    VariantClear(&result);
    check("no reference is left", calc->refs == 1);
    ITypeInfo_Release(info);
    ITypeLib_Release(l);
    CoUninitialize();
    return finish();
}
