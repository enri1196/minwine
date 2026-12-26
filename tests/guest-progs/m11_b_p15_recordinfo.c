// level: crt
// link: oleaut32 ole32 uuid
//
// M11, P15 (D1321): IRecordInfo of a record that a type library describes: its
// name, size and fields, simple values out of the fields, copies, and records
// in arrays. What Learn has and the oracle does not do is in
// m11_b_p15_recordinfo_own.
#include "m11_b_p15_calc.h"

static ITypeLib *lib;

static IRecordInfo *record(const GUID *g) {
    ITypeInfo *t = type_of(lib, g);
    IRecordInfo *r = NULL;
    printf("GetRecordInfoFromTypeInfo: %lx\n", (unsigned long)GetRecordInfoFromTypeInfo(t, &r));
    ITypeInfo_Release(t);
    return r;
}

static void describe(const char *what, IRecordInfo *r, const GUID *g, ULONG size) {
    BSTR name = NULL, names[12] = {0};
    ULONG n = 0, bytes = 0;
    GUID got;
    ITypeInfo *t = NULL;
    printf("## %s\n", what);
    printf("name: %lx", (unsigned long)IRecordInfo_GetName(r, &name));
    printf(" '%ls'\n", or_none(name));
    SysFreeString(name);
    printf("guid: %lx", (unsigned long)IRecordInfo_GetGuid(r, &got));
    printf(" as described: %s\n", IsEqualGUID(&got, g) ? "yes" : "no");
    printf("size: %lx", (unsigned long)IRecordInfo_GetSize(r, &bytes));
    printf(" as in C: %s\n", bytes == size ? "yes" : "no");
    printf("type: %lx", (unsigned long)IRecordInfo_GetTypeInfo(r, &t));
    if (t) {
        TYPEATTR *a;
        ITypeInfo_GetTypeAttr(t, &a);
        printf(" kind %d, the same: %s", a->typekind, IsEqualGUID(&a->guid, g) ? "yes" : "no");
        ITypeInfo_ReleaseTypeAttr(t, a);
        ITypeInfo_Release(t);
    }
    n = 12;
    printf("\nnames: %lx", (unsigned long)IRecordInfo_GetFieldNames(r, &n, names));
    printf(" %lu", (unsigned long)n);
    for (ULONG i = 0; i < n; i++) {
        printf(" %ls", or_none(names[i]));
        SysFreeString(names[i]);
    }
    n = 1;
    printf("\none name: %lx", (unsigned long)IRecordInfo_GetFieldNames(r, &n, names));
    printf(" %lu %ls\n", (unsigned long)n, or_none(names[0]));
    SysFreeString(names[0]);
}

static void get(IRecordInfo *r, void *data, const WCHAR *field) {
    VARIANT v;
    VariantInit(&v);
    printf("%ls: %lx ", field, (unsigned long)IRecordInfo_GetField(r, data, field, &v));
    show_variant(&v);
    printf("\n");
    VariantClear(&v);
}

static void copies(IRecordInfo *r) {
    Point p = {-6, 7}, *made = IRecordInfo_RecordCreate(r), *other = NULL;
    printf("RecordCreate: %s, all 0: %s\n", made ? "one" : "none", made && !made->X && !made->Y ? "yes" : "no");
    printf("RecordCreateCopy: %lx", (unsigned long)IRecordInfo_RecordCreateCopy(r, &p, (void **)&other));
    printf(" %ld %ld\n", other ? (long)other->X : 0, other ? (long)other->Y : 0);
    printf("RecordCopy: %lx", (unsigned long)IRecordInfo_RecordCopy(r, &p, made));
    printf(" %ld %ld\n", (long)made->X, (long)made->Y);
    printf("RecordDestroy: %lx", (unsigned long)IRecordInfo_RecordDestroy(r, other));
    printf(" %lx\n", (unsigned long)IRecordInfo_RecordDestroy(r, made));
}

int main(void) {
    CoInitialize(NULL);
    lib = sampler();
    if (!lib) return 1;
    IRecordInfo *rec = record(&S_REC), *point = record(&S_POINT), *again = record(&S_POINT);
    if (!rec || !point) return 1;
    describe("Rec", rec, &S_REC, sizeof(Rec));
    describe("Point", point, &S_POINT, sizeof(Point));
    printf("matching: %d %d %d\n", IRecordInfo_IsMatchingType(rec, rec), IRecordInfo_IsMatchingType(point, again), IRecordInfo_IsMatchingType(rec, point));
    static Rec d;
    printf("## fields\n");
    printf("RecordInit: %lx\n", (unsigned long)IRecordInfo_RecordInit(rec, &d));
    d.Small = 200;
    d.Real = -7.5;
    d.Text = SysAllocString(L"some text");
    get(rec, &d, L"Small");
    get(rec, &d, L"Real");
    get(rec, &d, L"Text");
    VARIANT v;
    void *data = NULL;
    VariantInit(&v);
    printf("Real without a copy: %lx", (unsigned long)IRecordInfo_GetFieldNoCopy(rec, &d, L"Real", &v, &data));
    printf(" type %x, in the record: %s\n", V_VT(&v), V_BYREF(&v) == (void *)&d.Real ? "yes" : "no");
    printf("RecordClear: %lx", (unsigned long)IRecordInfo_RecordClear(rec, &d));
    printf(" text %s\n", d.Text ? "one" : "none");
    printf("## copies\n");
    copies(point);

    printf("## arrays\n");
    SAFEARRAYBOUND bound = {3, 1};
    SAFEARRAY *a = SafeArrayCreateEx(VT_RECORD, 1, &bound, point);
    Point p = {4, 5}, q = {0, 0};
    LONG at = 2;
    printf("put: %lx", (unsigned long)SafeArrayPutElement(a, &at, &p));
    printf(" get: %lx", (unsigned long)SafeArrayGetElement(a, &at, &q));
    printf(" %ld %ld\n", (long)q.X, (long)q.Y);
    SafeArrayDestroy(a);

    IRecordInfo_Release(again);
    IRecordInfo_Release(point);
    IRecordInfo_Release(rec);

    IRecordInfo *none = NULL;
    printf("of nothing: %lx\n", (unsigned long)GetRecordInfoFromTypeInfo(NULL, &none));
    ITypeLib_Release(lib);
    CoUninitialize();
    return 0;
}
