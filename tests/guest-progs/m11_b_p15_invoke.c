// level: crt
// link: oleaut32 ole32 uuid
//
// M11, P15 (D1321): calls through type information. DispInvoke and
// DispGetIDsOfNames over a dual interface whose object prints what it gets:
// defaults, named arguments, conversions, addresses, arrays of the rest,
// failures; and DispCallFunc, DispGetParam, CreateDispTypeInfo and
// CreateStdDispatch. What Learn has and the oracle does not do is in
// m11_b_p15_invoke_own.
//
// On Windows (run 52106714478) neither program ended nor printed anything: its
// type library was then not one that Windows can look names up in. Nothing here
// is confirmed there.
#include "m11_b_p15_calc.h"

static Calc *calc;
static ITypeInfo *info;

static void invoke(const char *what, DISPID id, WORD flags) {
    VARIANT r;
    EXCEPINFO x;
    UINT wrong = 99;
    VariantInit(&r);
    memset(&x, 0, sizeof x);
    printf("%s\n", what);
    HRESULT hr = DispInvoke(calc, info, id, flags, &params, &r, &x, &wrong);
    printf("  = %lx ", (unsigned long)hr);
    show_variant(&r);
    if (x.scode) printf(" scode %lx '%ls' '%ls' '%ls' %lu", (unsigned long)x.scode, or_none(x.bstrSource), or_none(x.bstrDescription), or_none(x.bstrHelpFile), (unsigned long)x.dwHelpContext);
    printf("\n");
    SysFreeString(x.bstrSource);
    SysFreeString(x.bstrDescription);
    SysFreeString(x.bstrHelpFile);
    VariantClear(&r);
    done_with_args();
}

static void put(void) {
    named[0] = DISPID_PROPERTYPUT;
    params.cNamedArgs = 1;
}

static void members(void) {
    invoke("the value", DISPID_VALUE, DISPATCH_PROPERTYGET);
    invoke("the value, as a method too", DISPID_VALUE, DISPATCH_METHOD | DISPATCH_PROPERTYGET);
    arg_i4(4);
    invoke("Item(4)", 5, DISPATCH_PROPERTYGET);
    arg_text(L" 12 ");
    invoke("Item(' 12 ')", 5, DISPATCH_PROPERTYGET);
    arg_text(L"twelve");
    invoke("Item('twelve')", 5, DISPATCH_PROPERTYGET);
    arg_text(L"new");
    arg_i4(3);
    put();
    invoke("Item(3) = 'new'", 5, DISPATCH_PROPERTYPUT);
    V_R8(arg(VT_R8)) = 2.5;
    arg_i4(3);
    put();
    invoke("Item(3) = 2.5", 5, DISPATCH_PROPERTYPUT);
    invoke("Item()", 5, DISPATCH_PROPERTYGET);
    invoke("no such member", 1234, DISPATCH_METHOD);
    invoke("a method that is a property", 5, DISPATCH_METHOD);
    arg_i4(1);
    invoke("a property that is a method", 6, DISPATCH_PROPERTYGET);

    arg_i4(1);
    invoke("Call(1)", 6, DISPATCH_METHOD);
    arg_text(L"text");
    arg_i4(2);
    arg_i4(1);
    invoke("Call(1, 2, 'text')", 6, DISPATCH_METHOD);
    V_R8(arg(VT_R8)) = 0.25;
    arg_missing();
    arg_missing();
    arg_i4(1);
    invoke("Call(1, , , 0.25)", 6, DISPATCH_METHOD);
    invoke("Call()", 6, DISPATCH_METHOD);
    // The names come first, then the others from the last to the first.
    arg_text(L"by name");
    arg_i4(1);
    named[0] = 2;
    params.cNamedArgs = 1;
    invoke("Call(1, Text := 'by name')", 6, DISPATCH_METHOD);
    arg_i4(10);
    arg_i4(20);
    named[0] = 1;
    named[1] = 0;
    params.cNamedArgs = 2;
    invoke("Call(Number := 10, Needed := 20)", 6, DISPATCH_METHOD);

    arg_i4(7);
    invoke("Local(7)", 7, DISPATCH_METHOD);
    arg_i4(70000);
    invoke("Local(70000)", 7, DISPATCH_METHOD);
    V_BOOL(arg(VT_BOOL)) = VARIANT_TRUE;
    invoke("Local(True)", 7, DISPATCH_METHOD);

    arg_i4(1);
    invoke("Sum(1)", 8, DISPATCH_METHOD);

    arg_i4(0);
    invoke("Fail with success", 9, DISPATCH_METHOD);
    arg_i4(E_ACCESSDENIED & ~1);
    invoke("Fail alone", 9, DISPATCH_METHOD);
    arg_i4(E_ACCESSDENIED | 1);
    invoke("Fail with an error object", 9, DISPATCH_METHOD);

    invoke("Parent", 11, DISPATCH_PROPERTYGET);
    V_DISPATCH(arg(VT_DISPATCH)) = (IDispatch *)calc;
    calc_add(calc);
    put();
    invoke("Set Parent", 11, DISPATCH_PROPERTYPUTREF);
    invoke("Shade", 12, DISPATCH_PROPERTYGET);
    V_I2(arg(VT_I2)) = 6;
    put();
    invoke("Shade = 6", 12, DISPATCH_PROPERTYPUT);
    printf("references: %ld\n", (long)calc->refs);
}

static void values(void) {
    DECIMAL d;
    VarDecFromR8(-12.5, &d);
    arg_text(L"any");
    V_DECIMAL(arg(VT_DECIMAL)) = d;
    V_VT(&args[params.cArgs - 1]) = VT_DECIMAL;
    V_BOOL(arg(VT_BOOL)) = VARIANT_TRUE;
    V_DATE(arg(VT_DATE)) = 30000.5;
    V_CY(arg(VT_CY)).int64 = 123456;
    V_R8(arg(VT_R8)) = 1e100;
    V_R4(arg(VT_R4)) = 1.5f;
    V_UI1(arg(VT_UI1)) = 200;
    invoke("Mixed, of the right types", 14, DISPATCH_METHOD);
    arg(VT_NULL);
    arg_i4(8);
    arg_i4(1);
    arg_i4(2);
    arg_text(L"3.25");
    arg_i4(4);
    arg_i4(5);
    arg_i4(6);
    invoke("Mixed, of others", 14, DISPATCH_METHOD);
    arg(VT_NULL);
    arg_i4(8);
    arg_i4(1);
    arg_i4(2);
    arg_text(L"3.25");
    arg_i4(4);
    arg_i4(5);
    arg_i4(300);
    invoke("Mixed, a byte of 300", 14, DISPATCH_METHOD);

    LONG n = 41;
    BSTR s = SysAllocString(L"mine");
    VARIANT v;
    V_VT(&v) = VT_I4;
    V_I4(&v) = 5;
    V_VARIANTREF(arg(VT_VARIANT | VT_BYREF)) = &v;
    V_BSTRREF(arg(VT_BSTR | VT_BYREF)) = &s;
    V_I4REF(arg(VT_I4 | VT_BYREF)) = &n;
    invoke("Change(n, s, v)", 10, DISPATCH_METHOD);
    printf("  n %ld s '%ls' v ", (long)n, s);
    show_variant(&v);
    printf("\n");
    SysFreeString(s);

    V_UNKNOWN(arg(VT_UNKNOWN)) = NULL;
    V_UNKNOWN(arg(VT_UNKNOWN)) = (IUnknown *)calc;
    calc_add(calc);
    invoke("Meet(it, nothing)", 15, DISPATCH_METHOD);
    arg_i4(1);
    arg_i4(1);
    invoke("Meet(1, 1)", 15, DISPATCH_METHOD);
    printf("references: %ld\n", (long)calc->refs);
}

static void names(const char *what, const WCHAR *a, const WCHAR *b, const WCHAR *c) {
    LPOLESTR all[] = {(LPOLESTR)a, (LPOLESTR)b, (LPOLESTR)c};
    DISPID ids[3] = {-7, -7, -7};
    HRESULT hr = DispGetIDsOfNames(info, all, c ? 3 : b ? 2 : 1, ids);
    printf("%s: %lx %ld", what, (unsigned long)hr, (long)ids[0]);
    if (b) printf(" %ld", (long)ids[1]);
    if (c) printf(" %ld", (long)ids[2]);
    printf("\n");
}

static void get_param(const char *what, UINT position, VARTYPE t) {
    VARIANT r;
    UINT wrong = 99;
    VariantInit(&r);
    HRESULT hr = DispGetParam(&params, position, t, &r, &wrong);
    printf("%s: %lx ", what, (unsigned long)hr);
    show_variant(&r);
    if (wrong != 99) printf(" argument %u", wrong);
    printf("\n");
    VariantClear(&r);
}

static LONG WINAPI plain_sum(LONG a, SHORT b, LONGLONG c) { return a + b + (LONG)c; }
static double __cdecl cdecl_product(double a, float b) { return a * b; }

static void call_func(const char *what, void *this, ULONG_PTR at, CALLCONV cc, VARTYPE result, UINT n, VARTYPE *types, VARIANTARG **which) {
    VARIANT r;
    VariantInit(&r);
    printf("%s\n", what);
    HRESULT hr = DispCallFunc(this, at, cc, result, n, types, which, &r);
    printf("  = %lx ", (unsigned long)hr);
    show_variant(&r);
    printf("\n");
    VariantClear(&r);
}

static void functions(void) {
    const ULONG_PTR slot = sizeof(void *);
    VARIANT a, b, c, r;
    VARIANTARG *which[] = {&a, &b, &c};
    VARTYPE types[] = {VT_I4, VT_BSTR | VT_BYREF, VT_I8};
    BSTR s = NULL;
    V_VT(&a) = VT_I4;
    V_I4(&a) = 40;
    V_VT(&b) = VT_BSTR | VT_BYREF;
    V_BSTRREF(&b) = &s;
    call_func("Item by its slot", calc, 8 * slot, CC_STDCALL, VT_ERROR, 2, types, which);
    printf("  '%ls'\n", or_none(s));
    SysFreeString(s);
    types[1] = VT_VARIANT | VT_BYREF;
    VariantInit(&r);
    V_VT(&b) = VT_VARIANT | VT_BYREF;
    V_VARIANTREF(&b) = &r;
    call_func("Value by its slot", calc, 7 * slot, CC_STDCALL, VT_UI4, 1, types + 1, which + 1);
    printf("  ");
    show_variant(&r);
    printf("\n");
    VariantClear(&r);
    call_func("AddRef", calc, 1 * slot, CC_STDCALL, VT_UI4, 0, NULL, NULL);
    call_func("Release", calc, 2 * slot, CC_STDCALL, VT_I4, 0, NULL, NULL);
    call_func("Release and AddRef without a result", calc, 1 * slot, CC_STDCALL, VT_EMPTY, 0, NULL, NULL);
    calc_release(calc);
    V_VT(&b) = types[1] = VT_I2;
    V_I2(&b) = -2;
    V_VT(&c) = VT_I8;
    V_I8(&c) = 3;
    call_func("a function", NULL, (ULONG_PTR)plain_sum, CC_STDCALL, VT_I4, 3, types, which);
    V_VT(&a) = types[0] = VT_R8;
    V_R8(&a) = 2.5;
    V_VT(&b) = types[1] = VT_R4;
    V_R4(&b) = 4;
    call_func("a function of C", NULL, (ULONG_PTR)cdecl_product, CC_CDECL, VT_R8, 2, types, which);
}

static void parameters(void) {
    arg_text(L"17");
    V_R8(arg(VT_R8)) = 2.5;
    arg_i4(1);
    get_param("0 as I4", 0, VT_I4);
    get_param("1 as I2", 1, VT_I2);
    get_param("2 as R8", 2, VT_R8);
    get_param("1 as BSTR", 1, VT_BSTR);
    get_param("3", 3, VT_I4);
    done_with_args();
    arg_text(L"none");
    arg_i4(1);
    get_param("text as I4", 1, VT_I4);
    get_param("text as DISPATCH", 1, VT_DISPATCH);
    done_with_args();
    arg_i4(30);
    arg_i4(20);
    arg_i4(10);
    named[0] = 5;
    named[1] = 1;
    params.cNamedArgs = 2;
    get_param("0 before the named", 0, VT_I4);
    get_param("5 by its name", 5, VT_I4);
    get_param("1 by its name", 1, VT_I4);
    done_with_args();
    arg_i4(30);
    arg_i4(10);
    put();
    get_param("the value", DISPID_PROPERTYPUT, VT_I4);
    get_param("the index", 0, VT_I4);
    done_with_args();
}

// An object without IDispatch, described by a table.
typedef struct Lamp Lamp;
typedef struct {
    LONG(STDMETHODCALLTYPE *get_Watts)(Lamp *);
    void(STDMETHODCALLTYPE *put_Watts)(Lamp *, LONG);
    double(STDMETHODCALLTYPE *Burn)(Lamp *, double, SHORT);
    BSTR(STDMETHODCALLTYPE *Name)(Lamp *, BSTR);
} LampVtbl;
struct Lamp {
    const LampVtbl *v;
    LONG watts;
};

static LONG STDMETHODCALLTYPE get_Watts(Lamp *l) { return l->watts; }
static void STDMETHODCALLTYPE put_Watts(Lamp *l, LONG n) { l->watts = n; }
static double STDMETHODCALLTYPE Burn(Lamp *l, double hours, SHORT days) { return l->watts * hours * days; }
static BSTR STDMETHODCALLTYPE Name(Lamp *l, BSTR s) {
    printf("  Name('%ls')\n", or_none(s));
    return SysAllocString(L"a lamp");
}
static const LampVtbl lamp_vtbl = {get_Watts, put_Watts, Burn, Name};

static void tables(void) {
    static PARAMDATA watts[] = {{(OLECHAR *)L"New", VT_I4}}, burn[] = {{(OLECHAR *)L"Hours", VT_R8}, {(OLECHAR *)L"Days", VT_I2}}, name[] = {{(OLECHAR *)L"Prefix", VT_BSTR}};
    static METHODDATA methods[] = {
        {(OLECHAR *)L"Watts", NULL, 1, 0, CC_STDCALL, 0, DISPATCH_PROPERTYGET, VT_I4},
        {(OLECHAR *)L"Watts", watts, 1, 1, CC_STDCALL, 1, DISPATCH_PROPERTYPUT, VT_EMPTY},
        {(OLECHAR *)L"Burn", burn, 2, 2, CC_STDCALL, 2, DISPATCH_METHOD, VT_R8},
        {(OLECHAR *)L"Name", name, 3, 3, CC_STDCALL, 1, DISPATCH_METHOD | DISPATCH_PROPERTYGET, VT_BSTR},
    };
    INTERFACEDATA data = {methods, 4};
    Lamp lamp = {&lamp_vtbl, 60};
    ITypeInfo *t = NULL;
    IUnknown *u = NULL;
    IDispatch *d = NULL;
    VARIANT r;
    LPOLESTR all[] = {(LPOLESTR)L"BURN", (LPOLESTR)L"days"};
    DISPID ids[2] = {-7, -7};
    UINT n = 9;

    printf("CreateDispTypeInfo: %lx\n", (unsigned long)CreateDispTypeInfo(&data, LOCALE_SYSTEM_DEFAULT, &t));
    printf("ids: %lx", (unsigned long)DispGetIDsOfNames(t, all, 2, ids));
    printf(" %ld %ld\n", (long)ids[0], (long)ids[1]);
    VariantInit(&r);
    V_I2(arg(VT_I2)) = 2;
    V_R8(arg(VT_R8)) = 1.5;
    printf("Burn: %lx ", (unsigned long)DispInvoke(&lamp, t, 2, DISPATCH_METHOD, &params, &r, NULL, NULL));
    show_variant(&r);
    printf("\n");
    done_with_args();

    // The outer object is the calculator, which has its own IDispatch.
    printf("CreateStdDispatch: %lx\n", (unsigned long)CreateStdDispatch((IUnknown *)calc, &lamp, t, &u));
    ITypeInfo_Release(t);
    if (!u) return;
    printf("IDispatch: %lx\n", (unsigned long)IUnknown_QueryInterface(u, &IID_IDispatch, (void **)&d));
    if (d) {
        IUnknown *outer = NULL;
        IDispatch_QueryInterface(d, &IID_IUnknown, (void **)&outer);
        printf("the outer object: %s\n", outer == (IUnknown *)calc ? "yes" : "no");
        if (outer) IUnknown_Release(outer);
        printf("infos: %lx", (unsigned long)IDispatch_GetTypeInfoCount(d, &n));
        printf(" %u\n", n);
        printf("ids: %lx", (unsigned long)IDispatch_GetIDsOfNames(d, &IID_NULL, all, 1, LOCALE_USER_DEFAULT, ids));
        printf(" %ld\n", (long)ids[0]);
        arg_i4(100);
        put();
        printf("Watts = 100: %lx\n", (unsigned long)IDispatch_Invoke(d, 1, &IID_NULL, 0, DISPATCH_PROPERTYPUT, &params, NULL, NULL, NULL));
        done_with_args();
        printf("Watts: %lx ", (unsigned long)IDispatch_Invoke(d, 1, &IID_NULL, 0, DISPATCH_PROPERTYGET, &params, &r, NULL, NULL));
        show_variant(&r);
        printf("\n");
        arg_text(L"x");
        printf("Name: %lx ", (unsigned long)IDispatch_Invoke(d, 3, &IID_NULL, 0, DISPATCH_METHOD, &params, &r, NULL, NULL));
        show_variant(&r);
        printf("\n");
        VariantClear(&r);
        done_with_args();
        IDispatch_Release(d);
    }
    IUnknown_Release(u);
    printf("references: %ld\n", (long)calc->refs);
}

int main(void) {
    CoInitialize(NULL);
    calc = new_calc();
    ITypeLib *l = sampler();
    if (!l) return 1;
    info = type_of(l, &S_CALC);
    printf("## names\n");
    names("Call", L"Call", NULL, NULL);
    names("CALL with names", L"CALL", L"text", L"Needed");
    names("one that is not there", L"Call", L"nothing", L"Any");
    names("no such member", L"Nothing", NULL, NULL);
    names("a value's name", L"Item", L"Index", NULL);
    printf("## members\n");
    members();
    printf("## values\n");
    values();
    printf("## a deeper interface\n");
    ITypeInfo_Release(info);
    info = type_of(l, &S_DEEP);
    names("inherited", L"Local", L"Short", NULL);
    arg_i4(5);
    invoke("Extra(5)", 100, DISPATCH_METHOD);
    arg_i4(5);
    invoke("Local(5)", 7, DISPATCH_METHOD);
    printf("## DispCallFunc\n");
    functions();
    printf("## DispGetParam\n");
    parameters();
    printf("## CreateDispTypeInfo\n");
    tables();
    ITypeInfo_Release(info);
    ITypeLib_Release(l);
    CoUninitialize();
    return 0;
}
