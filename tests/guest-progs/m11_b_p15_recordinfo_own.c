// level: crt
// link: oleaut32 ole32 uuid
//
// M11, P15 (D1321): IRecordInfo where the oracle does not do what Windows has:
// PutField and PutFieldNoCopy, fields of every type, copies of records that own
// something, GetRecordInfoFromGuids, records as arguments and results of
// DispInvoke, and the refusals. Run 52106714478 had an older program, which put
// everything but objects with INVOKE_PROPERTYPUTREF. From it are: that this is
// E_INVALIDARG, that types that are no record or have no GUID are too, and
// TYPE_E_INVALIDSTATE. Inferred are what it did not reach: the values and errors
// of INVOKE_PROPERTYPUT but for a text and an object, the order of an array's
// dimensions, `data` of GetFieldNoCopy, and the record's own fields in a call.
#include "m11_b_p15_check.h"

#include "m11_b_p15_calc.h"

static ITypeLib *lib;
static Calc *calc;
static IRecordInfo *rec, *point;
static Rec d;
static VARIANT got;

static IRecordInfo *record(const GUID *g) {
    ITypeInfo *t = type_of(lib, g);
    IRecordInfo *r = NULL;
    check_hr("GetRecordInfoFromTypeInfo", GetRecordInfoFromTypeInfo(t, &r), S_OK);
    ITypeInfo_Release(t);
    return r;
}

static HRESULT put(ULONG flags, const WCHAR *field, VARTYPE t, LONG_PTR value) {
    VARIANT v;
    memset(&v, 0, sizeof v);
    V_VT(&v) = t;
    if (t == VT_BSTR) V_BSTR(&v) = SysAllocString((WCHAR *)value);
    else V_BYREF(&v) = (void *)value;
    HRESULT hr = IRecordInfo_PutField(rec, flags, &d, field, &v);
    if (t == VT_BSTR) VariantClear(&v);
    return hr;
}

static HRESULT get(const WCHAR *field) { return IRecordInfo_GetField(rec, &d, field, &got); }

static void names(void) {
    ULONG n = 0;
    BSTR all[12] = {0};
    check_hr("how many fields", IRecordInfo_GetFieldNames(rec, &n, NULL), S_OK);
    check("  nine", n == 9);
    n = 12;
    check_hr("their names", IRecordInfo_GetFieldNames(rec, &n, all), S_OK);
    check("  the last", n == 9 && !wcscmp(all[8], L"Where"));
    for (int i = 0; i < 9; i++) SysFreeString(all[i]);
}

static void assign(void) {
    const ULONG ref = INVOKE_PROPERTYPUTREF, value = INVOKE_PROPERTYPUT;
    check_hr("a number", put(value, L"Small", VT_I4, 200), S_OK);
    check_hr("a number that is too large", put(value, L"Small", VT_I4, 300), DISP_E_OVERFLOW);
    check_hr("a text for a number", put(value, L"Shade", VT_BSTR, (LONG_PTR)L"12"), S_OK);
    check_hr("the case of a name", put(value, L"REAL", VT_BSTR, (LONG_PTR)L"0.5"), S_OK);
    check_hr("a text", put(value, L"Text", VT_BSTR, (LONG_PTR)L"first"), S_OK);
    check_hr("another text", put(value, L"Text", VT_BSTR, (LONG_PTR)L"second"), S_OK);
    check_hr("a VARIANT", put(value, L"Any", VT_I4, 5), S_OK);
    // Only objects are put as references.
    check_hr("a reference to a number", put(ref, L"Small", VT_I4, 200), E_INVALIDARG);
    check_hr("to one that is too large", put(ref, L"Small", VT_I4, 300), E_INVALIDARG);
    check_hr("to a text for a number", put(ref, L"Shade", VT_BSTR, (LONG_PTR)L"12"), E_INVALIDARG);
    check_hr("to a text", put(ref, L"Text", VT_BSTR, (LONG_PTR)L"first"), E_INVALIDARG);
    check_hr("to a number in a VARIANT", put(ref, L"Any", VT_I4, 5), E_INVALIDARG);
    check_hr("an object", put(ref, L"Object", VT_UNKNOWN, (LONG_PTR)calc), S_OK);
    check("  is referred to", calc->refs == 2 && d.Object == (IDispatch *)calc);
    check("  the record", d.Small == 200 && d.Shade == 12 && d.Real == 0.5 && !wcscmp(d.Text, L"second") && V_VT(&d.Any) == VT_I4 && V_I4(&d.Any) == 5);
    check_hr("a number for an object", put(ref, L"Object", VT_I4, 1), DISP_E_TYPEMISMATCH);
    check("  leaves the object", d.Object == (IDispatch *)calc);

    // With INVOKE_PROPERTYPUT an object's default property gets the value.
    said[0] = 0;
    check_hr("a value for an object", put(value, L"Object", VT_I4, 1), S_OK);
    check("  is given to it", !strcmp(said, "  Invoke(0, no iid, flags 4, 1 and 1 arguments)\n") && d.Object == (IDispatch *)calc);
    check_hr("an object's value for a VARIANT", put(value, L"Any", VT_DISPATCH, (LONG_PTR)calc), S_OK);
    check("  is what it answers", V_VT(&d.Any) == VT_I4 && V_I4(&d.Any) == 1000);
    check_hr("the object itself", put(ref, L"Any", VT_DISPATCH, (LONG_PTR)calc), S_OK);
    check("  is referred to", V_VT(&d.Any) == VT_DISPATCH && calc->refs == 3);
    check_hr("nothing for the object", put(ref, L"Object", VT_DISPATCH, 0), S_OK);
    check("  releases it", !d.Object && calc->refs == 2);
    check_hr("a value for no object", put(value, L"Object", VT_I4, 1), TYPE_E_INVALIDSTATE);

    check_hr("no such field", put(ref, L"Smaller", VT_I4, 1), TYPE_E_FIELDNOTFOUND);
    check_hr("other flags", put(0, L"Small", VT_I4, 1), E_INVALIDARG);
    check_hr("both flags", put(ref | value, L"Small", VT_I4, 1), E_INVALIDARG);
    check_hr("no name", put(ref, NULL, VT_I4, 1), E_INVALIDARG);
    check_hr("no value", IRecordInfo_PutField(rec, ref, &d, L"Small", NULL), E_INVALIDARG);
    check_hr("no record", IRecordInfo_PutField(rec, ref, NULL, L"Small", &got), E_INVALIDARG);

    VARIANT v;
    V_VT(&v) = VT_BSTR;
    BSTR s = V_BSTR(&v) = SysAllocString(L"handed over");
    check_hr("PutFieldNoCopy of a reference", IRecordInfo_PutFieldNoCopy(rec, ref, &d, L"Text", &v), E_INVALIDARG);
    check_hr("PutFieldNoCopy", IRecordInfo_PutFieldNoCopy(rec, value, &d, L"Text", &v), S_OK);
    check("  the field has the same text", d.Text == s);
    V_VT(&v) = VT_I4;
    check_hr("  no other type", IRecordInfo_PutFieldNoCopy(rec, value, &d, L"Text", &v), DISP_E_TYPEMISMATCH);
}

static void inside(void) {
    Point p = {30, 40};
    VARIANT v;
    VariantInit(&got);
    check_hr("Shade", get(L"Shade"), S_OK);
    check("  a number", V_VT(&got) == VT_I4 && V_I4(&got) == 12);
    check_hr("Any", get(L"Any"), S_OK);
    check("  what is in it", V_VT(&got) == VT_DISPATCH && calc->refs == 3);
    // GetField clears the VARIANT that it is given.
    check_hr("Object", get(L"Object"), S_OK);
    check("  none", V_VT(&got) == VT_DISPATCH && !V_DISPATCH(&got) && calc->refs == 2);

    V_VT(&v) = VT_RECORD;
    V_RECORD(&v) = &p;
    V_RECORDINFO(&v) = point;
    check_hr("a reference to a record", IRecordInfo_PutField(rec, INVOKE_PROPERTYPUTREF, &d, L"Where", &v), E_INVALIDARG);
    check_hr("a record for a record", IRecordInfo_PutField(rec, INVOKE_PROPERTYPUT, &d, L"Where", &v), S_OK);
    check("  is copied", d.Where.X == 30 && d.Where.Y == 40);
    V_RECORD(&v) = &d;
    V_RECORDINFO(&v) = rec;
    // Native run D29.
    check_hr("another record", IRecordInfo_PutField(rec, INVOKE_PROPERTYPUT, &d, L"Where", &v), E_INVALIDARG);
    check_hr("another record, not copied", IRecordInfo_PutFieldNoCopy(rec, INVOKE_PROPERTYPUT, &d, L"Where", &v), E_INVALIDARG);
    check("  leaves the field", d.Where.X == 30 && d.Where.Y == 40);
    check_hr("Where", get(L"Where"), S_OK);
    Point *q = V_RECORD(&got);
    check("  a copy", V_VT(&got) == VT_RECORD && q != &d.Where && q->X == 30 && q->Y == 40);
    check("  of the same type", IRecordInfo_IsMatchingType(V_RECORDINFO(&got), point));
    VariantClear(&got);

    for (int i = 0; i < 15; i++) d.Grid[i] = 100 + i;
    check_hr("Grid", get(L"Grid"), S_OK);
    // The elements lie as in the record: the first dimension is C's last.
    LONG at[] = {4, 2}, u = 0;
    SHORT n = 0;
    check("  an array", V_VT(&got) == (VT_ARRAY | VT_I2) && SafeArrayGetDim(V_ARRAY(&got)) == 2);
    SafeArrayGetUBound(V_ARRAY(&got), 1, &u);
    check("  the first dimension", u == 4);
    SafeArrayGetElement(V_ARRAY(&got), at, &n);
    check("  the last element", n == 114);
    at[0] = 0, at[1] = 1;
    SafeArrayGetElement(V_ARRAY(&got), at, &n);
    check("  the second row", n == 105);

    SAFEARRAY *a = SafeArrayCreateVector(VT_BSTR, 0, 2);
    V_VT(&v) = VT_ARRAY | VT_BSTR;
    V_ARRAY(&v) = a;
    check_hr("a reference to Names", IRecordInfo_PutField(rec, INVOKE_PROPERTYPUTREF, &d, L"Names", &v), E_INVALIDARG);
    check_hr("Names", IRecordInfo_PutField(rec, INVOKE_PROPERTYPUT, &d, L"Names", &v), S_OK);
    check("  a copy", d.Names && d.Names != a);
    SafeArrayDestroy(a);
    check_hr("Names, read", get(L"Names"), S_OK);
    check("  another copy", V_VT(&got) == (VT_ARRAY | VT_BSTR) && V_ARRAY(&got) != d.Names);

    void *data = NULL;
    check_hr("GetFieldNoCopy", IRecordInfo_GetFieldNoCopy(rec, &d, L"Shade", &got, &data), S_OK);
    check("  refers to the record", V_VT(&got) == (VT_BYREF | VT_I4) && V_I4REF(&got) == &d.Shade && !data);
    check_hr("  a record", IRecordInfo_GetFieldNoCopy(rec, &d, L"Where", &got, &data), S_OK);
    check("  refers to it", V_VT(&got) == (VT_BYREF | VT_RECORD) && V_RECORD(&got) == &d.Where && !data);
    VariantInit(&got);
    check_hr("  an array", IRecordInfo_GetFieldNoCopy(rec, &d, L"Grid", &got, &data), S_OK);
    check("  has its address", data == d.Grid);
    VariantInit(&got);
    check_hr("  no such field", IRecordInfo_GetFieldNoCopy(rec, &d, L"There", &got, &data), TYPE_E_FIELDNOTFOUND);
    check_hr("no such field to read", get(L"There"), TYPE_E_FIELDNOTFOUND);
    check_hr("no record to read", IRecordInfo_GetField(rec, NULL, L"Small", &got), E_INVALIDARG);
    check_hr("no VARIANT", IRecordInfo_GetField(rec, &d, L"Small", NULL), E_INVALIDARG);
}

static void copies(void) {
    LONG refs = calc->refs;
    Rec *c = NULL, *made = IRecordInfo_RecordCreate(rec);
    static Rec zero;
    check("RecordCreate", made && !memcmp(made, &zero, sizeof zero));
    check_hr("RecordCreateCopy", IRecordInfo_RecordCreateCopy(rec, &d, (void **)&c), S_OK);
    check("  the text is its own", c->Text != d.Text && !wcscmp(c->Text, d.Text));
    check("  so is the array", c->Names && c->Names != d.Names);
    check("  the object is shared", V_DISPATCH(&c->Any) == (IDispatch *)calc && calc->refs == refs + 1);
    check("  the rest", c->Small == d.Small && c->Real == d.Real && c->Shade == d.Shade && c->Where.Y == 40 && c->Grid[14] == 114);
    check_hr("RecordCopy", IRecordInfo_RecordCopy(rec, &d, made), S_OK);
    check("  one more", calc->refs == refs + 2);
    // What was there is released first.
    check_hr("RecordCopy over it", IRecordInfo_RecordCopy(rec, &d, made), S_OK);
    check("  no more", calc->refs == refs + 2);
    check_hr("RecordClear", IRecordInfo_RecordClear(rec, made), S_OK);
    check("  releases", calc->refs == refs + 1 && !made->Text && !made->Names && V_VT(&made->Any) == VT_EMPTY);
    check_hr("RecordDestroy", IRecordInfo_RecordDestroy(rec, made), S_OK);
    check_hr("RecordDestroy with what it has", IRecordInfo_RecordDestroy(rec, c), S_OK);
    check("  releases", calc->refs == refs);
    check_hr("no record", IRecordInfo_RecordCopy(rec, NULL, &d), E_INVALIDARG);
    check_hr("no copy", IRecordInfo_RecordCreateCopy(rec, &d, NULL), E_INVALIDARG);
    check_hr("nothing to destroy", IRecordInfo_RecordDestroy(rec, NULL), E_INVALIDARG);
    check_hr("nothing to clear", IRecordInfo_RecordClear(rec, NULL), E_INVALIDARG);

    // A VARIANT with a record copies and releases it.
    VARIANT v, w;
    VariantInit(&w);
    V_VT(&v) = VT_RECORD;
    V_RECORD(&v) = &d;
    V_RECORDINFO(&v) = rec;
    check_hr("VariantCopy", VariantCopy(&w, &v), S_OK);
    check("  has a copy", V_VT(&w) == VT_RECORD && V_RECORD(&w) != &d && calc->refs == refs + 1);
    check_hr("VariantClear", VariantClear(&w), S_OK);
    check("  releases it", calc->refs == refs);
}

static void calls(void) {
    ITypeInfo *t = type_of(lib, &S_CALC);
    UINT wrong = 99;
    Point p = {1, 2};
    VARIANT *v = arg(VT_RECORD | VT_BYREF);
    V_RECORD(v) = &d;
    V_RECORDINFO(v) = rec;
    said[0] = 0;
    check_hr("a record as an argument", DispInvoke(calc, t, 13, DISPATCH_METHOD, &params, &got, NULL, &wrong), S_OK);
    check("  arrives", !strcmp(said, "  Turn(200, 30, 40)\n"));
    Point *q = V_RECORD(&got);
    check("  and one is returned", V_VT(&got) == VT_RECORD && q && q->X == 40 && q->Y == -30);
    VariantClear(&got);
    V_VT(v) = VT_RECORD;
    check_hr("not by reference", DispInvoke(calc, t, 13, DISPATCH_METHOD, &params, NULL, NULL, &wrong), S_OK);
    said[0] = 0;
    V_VT(v) = VT_RECORD | VT_BYREF;
    V_RECORD(v) = &p;
    V_RECORDINFO(v) = point;
    check_hr("another record", DispInvoke(calc, t, 13, DISPATCH_METHOD, &params, &got, NULL, &wrong), DISP_E_TYPEMISMATCH);
    check("  is not given", !said[0] && wrong == 0);
    params.cArgs = 0;
    ITypeInfo_Release(t);
}

static void by_guids(void) {
    WCHAR path[MAX_PATH];
    DWORD done;
    ITypeLib *l = NULL;
    IRecordInfo *r = NULL;
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_recordinfo.tlb");
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, SAMPLER, sizeof SAMPLER, &done, NULL);
    CloseHandle(file);
    // Another program may have registered the sampler's own GUID.
    check("not registered", FAILED(GetRecordInfoFromGuids(&S_POINT, 1, 18, 0x409, &S_POINT, &r)) && !r);
    check_hr("register", LoadTypeLibEx(path, REGKIND_REGISTER, &l), S_OK);
    check_hr("GetRecordInfoFromGuids", GetRecordInfoFromGuids(&S_LIB, 1, 18, 0x409, &S_POINT, &r), S_OK);
    if (r) {
        check("  the same record", IRecordInfo_IsMatchingType(r, point));
        IRecordInfo_Release(r);
        r = NULL;
    }
    check_hr("no such type", GetRecordInfoFromGuids(&S_LIB, 1, 18, 0x409, &IID_IUnknown, &r), TYPE_E_ELEMENTNOTFOUND);
    check_hr("no record", GetRecordInfoFromGuids(&S_LIB, 1, 18, 0x409, &S_FACE, &r), E_INVALIDARG);
    check_hr("no room", GetRecordInfoFromGuids(&S_LIB, 1, 18, 0x409, &S_POINT, NULL), E_INVALIDARG);
    if (l) ITypeLib_Release(l);
    check_hr("unregister", UnRegisterTypeLib(&S_LIB, 1, 18, 0x409, sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32), S_OK);
    DeleteFileW(path);
}

static void refusals(void) {
    ITypeInfo *t = NULL;
    IRecordInfo *r = (IRecordInfo *)1;
    ITypeLib_GetTypeInfo(lib, 0, &t);
    check_hr("of an enumeration", GetRecordInfoFromTypeInfo(t, &r), E_INVALIDARG);
    check("  gives nothing", !r);
    ITypeInfo_Release(t);
    ITypeLib_GetTypeInfo(lib, 3, &t);
    check_hr("of a union", GetRecordInfoFromTypeInfo(t, &r), E_INVALIDARG);
    check_hr("no room", GetRecordInfoFromTypeInfo(t, NULL), E_INVALIDARG);
    ITypeInfo_Release(t);
    t = type_of(lib, &S_FACE);
    check_hr("of an interface", GetRecordInfoFromTypeInfo(t, &r), E_INVALIDARG);
    ITypeInfo_Release(t);
}

// A record without a GUID, in a library of its own, is none for programs.
static void nameless(void) {
    WCHAR path[MAX_PATH];
    ICreateTypeLib2 *made = NULL;
    ICreateTypeInfo *t = NULL;
    ITypeLib *l = NULL;
    ITypeInfo *i = NULL;
    IRecordInfo *r = NULL;
    VARDESC v = {.memid = 0x40000000, .varkind = VAR_PERINSTANCE, .elemdescVar.tdesc.vt = VT_I4};
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_nameless.tlb");
    CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, path, &made);
    ICreateTypeLib2_CreateTypeInfo(made, (LPOLESTR)L"Single", TKIND_RECORD, &t);
    ICreateTypeInfo_AddVarDesc(t, 0, &v);
    ICreateTypeInfo_SetVarName(t, 0, (LPOLESTR)L"One");
    ICreateTypeInfo_LayOut(t);
    ICreateTypeInfo_Release(t);
    check_hr("a library with a record", ICreateTypeLib2_SaveAllChanges(made), S_OK);
    ICreateTypeLib2_Release(made);
    check_hr("  loaded", LoadTypeLibEx(path, REGKIND_NONE, &l), S_OK);
    if (l) {
        ITypeLib_GetTypeInfo(l, 0, &i);
        check_hr("a record without a GUID", GetRecordInfoFromTypeInfo(i, &r), E_INVALIDARG);
        ITypeInfo_Release(i);
        ITypeLib_Release(l);
    }
    DeleteFileW(path);
}

int main(void) {
    CoInitialize(NULL);
    calc = new_calc();
    lib = sampler();
    if (!lib) return 1;
    rec = record(&S_REC);
    point = record(&S_POINT);
    if (!rec || !point) return 1;
    check_hr("RecordInit", IRecordInfo_RecordInit(rec, &d), S_OK);
    names();
    assign();
    inside();
    copies();
    calls();
    by_guids();
    refusals();
    nameless();
    VariantClear(&got);
    IRecordInfo_RecordClear(rec, &d);
    check("no reference is left", calc->refs == 1);
    IRecordInfo_Release(point);
    IRecordInfo_Release(rec);
    ITypeLib_Release(lib);
    CoUninitialize();
    return finish();
}
