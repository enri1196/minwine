// The object behind ICalc and IDeep of m11_b_p15_sampler.h, for the programs
// that call it through type information (P15, D1321). Each method prints what
// it was given.
#pragma once
// Not every program uses all of it.
#pragma clang diagnostic ignored "-Wunused-function"
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include "m11_b_p15_sampler.h"

// What was printed since it was last emptied.
static char said[1024];

static void say(const char *form, ...) {
    char s[512];
    va_list a;
    va_start(a, form);
    vsnprintf(s, sizeof s, form, a);
    va_end(a);
    printf("%s", s);
    strncat(said, s, sizeof said - strlen(said) - 1);
}

typedef struct {
    LONG X, Y;
} Point;

typedef struct {
    BYTE Small;
    double Real;
    SHORT Grid[15];
    LONG Shade;
    BSTR Text;
    VARIANT Any;
    SAFEARRAY *Names;
    IDispatch *Object;
    Point Where;
} Rec;

#define SAMPLE(n) {0x03020100 | (n), 0x0504, 0x0706, {8, 9, 10, 11, 12, 13, 14, 15}}
static const GUID S_LIB = SAMPLE(0x60), S_REC = SAMPLE(0x71), S_POINT = SAMPLE(0x72), S_FACE = SAMPLE(0x75), S_CALC = SAMPLE(0x77),
                  S_DEEP = SAMPLE(0x78), S_EVENTS = SAMPLE(0x79), S_THING = SAMPLE(0x7B);

typedef struct CalcVtbl CalcVtbl;
typedef struct {
    const CalcVtbl *v;
    LONG refs;
    // What an object that is no `IDispatch` of ours answers.
    int silent;
} Calc;

static void show_variant(const VARIANT *v) {
    VARTYPE t = V_VT(v);
    if (t & VT_BYREF) {
        say("byref %x", t & ~VT_BYREF);
        return;
    }
    if (t & VT_ARRAY) {
        LONG l = 0, u = -1;
        SafeArrayGetLBound(V_ARRAY(v), 1, &l);
        SafeArrayGetUBound(V_ARRAY(v), 1, &u);
        say("array %x [%ld..%ld]", t & ~VT_ARRAY, l, u);
        return;
    }
    switch (t) {
    case VT_EMPTY: say("empty"); break;
    case VT_NULL: say("null"); break;
    case VT_I2: say("I2 %d", V_I2(v)); break;
    case VT_I4: say("I4 %ld", (long)V_I4(v)); break;
    case VT_I8: say("I8 %lld", V_I8(v)); break;
    case VT_UI1: say("UI1 %d", V_UI1(v)); break;
    case VT_UI2: say("UI2 %d", V_UI2(v)); break;
    case VT_UI4: say("UI4 %lu", (unsigned long)V_UI4(v)); break;
    case VT_R4: say("R4 %g", V_R4(v)); break;
    case VT_R8: say("R8 %g", V_R8(v)); break;
    case VT_CY: say("CY %lld", V_CY(v).int64); break;
    case VT_DATE: say("DATE %g", V_DATE(v)); break;
    case VT_BOOL: say("BOOL %d", V_BOOL(v)); break;
    case VT_ERROR: say("ERROR %lx", (unsigned long)V_ERROR(v)); break;
    case VT_BSTR:
        if (V_BSTR(v)) say("BSTR '%ls'", V_BSTR(v));
        else say("BSTR none");
        break;
    case VT_DECIMAL: say("DECIMAL %lu %lu scale %d sign %x", (unsigned long)V_DECIMAL(v).Hi32, (unsigned long)V_DECIMAL(v).Lo32, V_DECIMAL(v).scale, V_DECIMAL(v).sign); break;
    case VT_DISPATCH: say("DISPATCH %s", V_DISPATCH(v) ? "one" : "none"); break;
    case VT_UNKNOWN: say("UNKNOWN %s", V_UNKNOWN(v) ? "one" : "none"); break;
    case VT_RECORD: say("RECORD"); break;
    default: say("type %x", t);
    }
}

static const WCHAR *or_none(BSTR b) { return b ? b : L"(none)"; }

static HRESULT STDMETHODCALLTYPE calc_query(Calc *t, REFIID iid, void **out) {
    if (IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IDispatch) || IsEqualGUID(iid, &S_CALC) || IsEqualGUID(iid, &S_DEEP) || IsEqualGUID(iid, &S_FACE)) {
        *out = t;
        InterlockedIncrement(&t->refs);
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}

static ULONG STDMETHODCALLTYPE calc_add(Calc *t) { return InterlockedIncrement(&t->refs); }
static ULONG STDMETHODCALLTYPE calc_release(Calc *t) { return InterlockedDecrement(&t->refs); }

static HRESULT STDMETHODCALLTYPE calc_count(Calc *t, UINT *n) {
    *n = 0;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE calc_info(Calc *t, UINT i, LCID l, ITypeInfo **out) {
    *out = NULL;
    return DISP_E_BADINDEX;
}

static HRESULT STDMETHODCALLTYPE calc_ids(Calc *t, REFIID iid, LPOLESTR *names, UINT n, LCID l, DISPID *ids) { return DISP_E_UNKNOWNNAME; }

static HRESULT STDMETHODCALLTYPE calc_invoke(Calc *t, DISPID id, REFIID iid, LCID l, WORD flags, DISPPARAMS *p, VARIANT *r, EXCEPINFO *x, UINT *e) {
    say("  Invoke(%ld, %s, flags %x, %u and %u arguments)\n", (long)id, IsEqualGUID(iid, &IID_NULL) ? "no iid" : "an iid", flags, p->cArgs, p->cNamedArgs);
    if (r) {
        V_VT(r) = VT_I4;
        V_I4(r) = 1000 + id;
    }
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE get_Value(Calc *t, VARIANT *r) {
    say("  get Value\n");
    V_VT(r) = VT_BSTR;
    V_BSTR(r) = SysAllocString(L"the value");
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE get_Item(Calc *t, LONG i, BSTR *r) {
    WCHAR s[32];
    say("  get Item(%ld)\n", (long)i);
    swprintf(s, 32, L"item %ld", (long)i);
    *r = SysAllocString(s);
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE put_Item(Calc *t, LONG i, BSTR s) {
    say("  put Item(%ld, '%ls')\n", (long)i, or_none(s));
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE Call(Calc *t, LONG needed, LONG number, BSTR text, VARIANT any) {
    say("  Call(%ld, %ld, '%ls', ", (long)needed, (long)number, or_none(text));
    show_variant(&any);
    say(")\n");
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE Local(Calc *t, SHORT s, LONG l, LONG *r) {
    say("  Local(%d, %lx)\n", s, (unsigned long)l);
    *r = s * 2;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE Sum(Calc *t, LONG start, SAFEARRAY *more, double *r) {
    LONG l = 0, u = -1;
    double all = start;
    HRESULT a = SafeArrayGetLBound(more, 1, &l), b = SafeArrayGetUBound(more, 1, &u);
    say("  Sum(%ld, %u dims, %lx %lx, %ld..%ld:", (long)start, SafeArrayGetDim(more), (unsigned long)a, (unsigned long)b, (long)l, (long)u);
    for (LONG i = l; i <= u; i++) {
        VARIANT v, d;
        VariantInit(&v);
        VariantInit(&d);
        SafeArrayGetElement(more, &i, &v);
        say(" ");
        show_variant(&v);
        if (!VariantChangeType(&d, &v, 0, VT_R8)) all += V_R8(&d);
        VariantClear(&v);
    }
    say(")\n");
    *r = all;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE Fail(Calc *t, LONG with) {
    say("  Fail(%lx)\n", (unsigned long)with);
    if (with & 1) {
        ICreateErrorInfo *c;
        IErrorInfo *e;
        CreateErrorInfo(&c);
        ICreateErrorInfo_SetSource(c, (LPOLESTR)L"the calculator");
        ICreateErrorInfo_SetDescription(c, (LPOLESTR)L"it fails when asked");
        ICreateErrorInfo_SetHelpFile(c, (LPOLESTR)L"calc.hlp");
        ICreateErrorInfo_SetHelpContext(c, 77);
        ICreateErrorInfo_QueryInterface(c, &IID_IErrorInfo, (void **)&e);
        SetErrorInfo(0, e);
        IErrorInfo_Release(e);
        ICreateErrorInfo_Release(c);
    }
    return with;
}

static HRESULT STDMETHODCALLTYPE Change(Calc *t, LONG *n, BSTR *s, VARIANT *v) {
    say("  Change(%ld, '%ls', ", (long)*n, or_none(*s));
    show_variant(v);
    say(")\n");
    *n += 1;
    SysReAllocString(s, L"changed");
    VariantClear(v);
    V_VT(v) = VT_BOOL;
    V_BOOL(v) = VARIANT_TRUE;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE get_Parent(Calc *t, IDispatch **r) {
    say("  get Parent\n");
    *r = (IDispatch *)t;
    calc_add(t);
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE putref_Parent(Calc *t, IDispatch *p) {
    say("  putref Parent(%s)\n", !p ? "none" : p == (IDispatch *)t ? "itself" : "another");
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE get_Shade(Calc *t, LONG *r) {
    say("  get Shade\n");
    *r = -5;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE put_Shade(Calc *t, LONG v) {
    say("  put Shade(%ld)\n", (long)v);
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE Turn(Calc *t, Rec *from, Point *r) {
    say("  Turn(%d, %ld, %ld)\n", from ? from->Small : -1, from ? (long)from->Where.X : -1, from ? (long)from->Where.Y : -1);
    r->X = from ? from->Where.Y : 0;
    r->Y = from ? -from->Where.X : 0;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE Mixed(Calc *t, BYTE b, float s, double d, CY m, DATE day, VARIANT_BOOL f, DECIMAL x, VARIANT any, float *r) {
    say("  Mixed(%d, %g, %g, %lld, %g, %d, %lu %lu/%d/%x, ", b, s, d, m.int64, day, f, (unsigned long)x.Hi32, (unsigned long)x.Lo32, x.scale, x.sign);
    show_variant(&any);
    say(")\n");
    *r = 0.5f;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE Meet(Calc *t, IUnknown *face, IUnknown *thing) {
    say("  Meet(%s, %s)\n", face ? "a face" : "none", thing ? "a thing" : "none");
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE Extra(Calc *t, LONG n, LONG *r) {
    say("  Extra(%ld)\n", (long)n);
    *r = n + 1;
    return S_OK;
}

struct CalcVtbl {
    void *query, *add, *release, *count, *info, *ids, *invoke;
    void *own[16];
    void *extra;
};

static const CalcVtbl calc_vtbl = {
    (void *)calc_query, (void *)calc_add, (void *)calc_release, (void *)calc_count, (void *)calc_info, (void *)calc_ids, (void *)calc_invoke,
    {(void *)get_Value, (void *)get_Item, (void *)put_Item, (void *)Call, (void *)Local, (void *)Sum, (void *)Fail, (void *)Change, (void *)get_Parent,
     (void *)putref_Parent, (void *)get_Shade, (void *)put_Shade, (void *)Turn, (void *)Mixed, (void *)Meet, NULL},
    NULL};
static CalcVtbl calc_table;
static Calc the_calc = {&calc_table, 1, 0};

// The object, with IDeep's method right after ICalc's.
static Calc *new_calc(void) {
    calc_table = calc_vtbl;
    calc_table.own[15] = (void *)Extra;
    return &the_calc;
}

// The library of m11_b_p15_sampler.h from a file of its own.
static ITypeLib *sampler(void) {
    WCHAR path[MAX_PATH];
    DWORD done;
    ITypeLib *l = NULL;
    GetTempPathW(MAX_PATH, path);
    swprintf(path + wcslen(path), 40, L"m11_b_p15_%lu.tlb", (unsigned long)GetCurrentProcessId());
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, SAMPLER, sizeof SAMPLER, &done, NULL);
    CloseHandle(file);
    HRESULT hr = LoadTypeLibEx(path, REGKIND_NONE, &l);
    if (hr) say("load: %lx\n", (unsigned long)hr);
    DeleteFileW(path);
    return l;
}

static ITypeInfo *type_of(ITypeLib *l, const GUID *g) {
    ITypeInfo *t = NULL;
    HRESULT hr = ITypeLib_GetTypeInfoOfGuid(l, g, &t);
    if (hr) say("type: %lx\n", (unsigned long)hr);
    return t;
}

// The arguments of a call. `arg` takes them from the last to the first, as
// DISPPARAMS has them.
static VARIANT args[8];
static DISPID named[8];
static DISPPARAMS params = {args, named, 0, 0};

static VARIANT *arg(VARTYPE t) {
    VARIANT *v = &args[params.cArgs++];
    memset(v, 0, sizeof *v);
    V_VT(v) = t;
    return v;
}

static void arg_i4(LONG n) { V_I4(arg(VT_I4)) = n; }
static void arg_text(const WCHAR *s) { V_BSTR(arg(VT_BSTR)) = SysAllocString(s); }
static void arg_missing(void) { V_ERROR(arg(VT_ERROR)) = DISP_E_PARAMNOTFOUND; }

static void done_with_args(void) {
    for (UINT i = 0; i < params.cArgs; i++) VariantClear(&args[i]);
    params.cArgs = params.cNamedArgs = 0;
}
