// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1493, observation only: what native run D28 left open of oleaut32's type
// libraries: what GetFieldNoCopy gives of a field that is an array, how the array
// is that GetField makes of none, what each put does with values of other types in
// a field that owns something, whether descriptions of records are kept by their
// GUIDs, records of a library that is loaded for the other kind of process (each
// in a process of its own), what a dispinterface has that was made without a base,
// which library version FFFF.FFFF is, and what Invoke and DispCallFunc pass for a
// result that is a record and for a parameter that is an array. It prints names,
// numbers and answers; its files are in the temporary folder, and what it registers
// for the user is removed.
#define ANOTHER_FIELDS_PROBE
#include "m11_typed_fields_probe.c"

static HREFTYPE to_type(ICreateTypeInfo *from, ITypeInfo *to) {
    HREFTYPE h = 0;
    ICreateTypeInfo_AddRefTypeInfo(from, to, &h);
    return h;
}
static IRecordInfo *record_of(ITypeLib *l, int n) {
    const GUID id = numbered(n);
    IRecordInfo *r = NULL;
    ITypeInfo *t = type_of(l, &id);
    HRESULT hr = t ? GetRecordInfoFromTypeInfo(t, &r) : 0xDEAD;
    if (hr != S_OK) printf("record %d: %08lx\n", n, HR(hr));
    return r;
}

typedef struct { int a, b; } Small;
typedef struct {
    int numbers[3];
    IUnknown *objects[2];
    BSTR texts[2];
    Small small[2];
    VARIANT any[2];
    SAFEARRAY *no_numbers, *no_objects, *no_texts, *no_small, *no_any;
    int grid[2][3];
    BSTR text;
    VARIANT v;
    IUnknown *object;
    IDispatch *disp;
    Small in;
    int whole;
} Wide;
static const WCHAR *const names_of[] = {L"numbers", L"objects", L"texts", L"small", L"any", L"no_numbers", L"no_objects", L"no_texts", L"no_small", L"no_any",
                                          L"grid", L"text", L"v", L"object", L"disp", L"in", L"whole"};
static ITypeLib *wide_in;
static IRecordInfo *wide_record(void) {
    const WCHAR *file = temp_name(L"minwine wide.tlb");
    ICreateTypeLib2 *l = NULL;
    made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    ICreateTypeInfo *small = made_type(l, L"Small%d", 1, TKIND_RECORD), *t = made_type(l, L"Wide%d", 2, TKIND_RECORD);
    add_field(small, 0, L"a", of_vt(VT_I4)), add_field(small, 1, L"b", of_vt(VT_I4)), ICreateTypeInfo_LayOut(small);
    ICreateTypeInfo_SetAlignment(t, 8);
    TYPEDESC of[5] = {of_vt(VT_I4), of_vt(VT_UNKNOWN), of_vt(VT_BSTR), of_vt(VT_USERDEFINED), of_vt(VT_VARIANT)};
    of[3].hreftype = to_user(t, small);
    static struct { ARRAYDESC a; SAFEARRAYBOUND more; } arrays[6];
    UINT i = 0;
    for (; i < 5; i++) {
        TYPEDESC is = of_vt(VT_CARRAY);
        arrays[i].a.cDims = 1, arrays[i].a.tdescElem = of[i], arrays[i].a.rgbounds[0].cElements = i ? 2 : 3, arrays[i].a.rgbounds[0].lLbound = i == 0 ? 4 : 0;
        is.lpadesc = &arrays[i].a, add_field(t, i, names_of[i], is);
    }
    for (; i < 10; i++) {
        TYPEDESC is = of_vt(VT_SAFEARRAY);
        is.lptdesc = &of[i - 5], add_field(t, i, names_of[i], is);
    }
    TYPEDESC grid = of_vt(VT_CARRAY);
    arrays[5].a.cDims = 2, arrays[5].a.tdescElem = of[0], arrays[5].a.rgbounds[0].cElements = 2, arrays[5].a.rgbounds[1].cElements = 3;
    grid.lpadesc = &arrays[5].a, add_field(t, i, names_of[i], grid), i++;
    add_field(t, i, names_of[i], of[2]), i++, add_field(t, i, names_of[i], of[4]), i++, add_field(t, i, names_of[i], of[1]), i++;
    add_field(t, i, names_of[i], of_vt(VT_DISPATCH)), i++, add_field(t, i, names_of[i], of[3]), i++, add_field(t, i, names_of[i], of[0]);
    printf("lay out: %08lx", HR(ICreateTypeInfo_LayOut(t))), printf(", save: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
    IRecordInfo *r = record_of(wide_in = load(file), 2);
    ULONG size = 0;
    if (r) IRecordInfo_GetSize(r, &size);
    printf("described: %lu bytes, as here %d\n", size, size == sizeof(Wide));
    return r;
}
static void tell_array(SAFEARRAY *a, const void *field) {
    if (!a) return (void)puts("    none");
    printf("    dimensions %u, features %x, elements of %lu, locks %lu, data %s", a->cDims, a->fFeatures, a->cbElements, a->cLocks,
           !a->pvData ? "NULL" : field && a->pvData == field ? "the field" : "another");
    for (UINT i = 0; i < a->cDims; i++) {
        LONG low = 0, high = 0;
        SafeArrayGetLBound(a, i + 1, &low), SafeArrayGetUBound(a, i + 1, &high), printf(", %ld to %ld", low, high);
    }
    IRecordInfo *r = NULL;
    IID iid = {0};
    VARTYPE t = 0;
    HRESULT hr = SafeArrayGetVartype(a, &t);
    printf(", type %08lx %x", HR(hr), t);
    if (a->fFeatures & FADF_RECORD) hr = SafeArrayGetRecordInfo(a, &r), printf(", record %08lx %d", HR(hr), r != NULL);
    if (a->fFeatures & FADF_HAVEIID) hr = SafeArrayGetIID(a, &iid), printf(", IID %08lx %s", HR(hr), IsEqualIID(&iid, &IID_IUnknown) ? "IUnknown" : IsEqualIID(&iid, &IID_IDispatch) ? "IDispatch" : "another");
    puts(""), fflush(stdout);
}
static IRecordInfo *wide;
static Wide full;
static size_t field_at;
static const size_t offsets[] = {offsetof(Wide, numbers), offsetof(Wide, objects), offsetof(Wide, texts), offsetof(Wide, small), offsetof(Wide, any), offsetof(Wide, no_numbers), offsetof(Wide, no_objects),
                                 offsetof(Wide, no_texts), offsetof(Wide, no_small), offsetof(Wide, no_any), offsetof(Wide, grid), offsetof(Wide, text), offsetof(Wide, v)};
/// What the two pointers are that there are of an array.
static void as_it_is(void) {
    VARIANT v = var(VT_EMPTY, NULL), again = var(VT_EMPTY, NULL);
    PVOID at = (void *)3, at2 = (void *)3;
    BYTE *field = (BYTE *)&full + offsets[field_at];
    HRESULT hr = IRecordInfo_GetFieldNoCopy(wide, &full, names_of[field_at], &v, &at);
    printf("%ls: %08lx, type %x", names_of[field_at], HR(hr), V_VT(&v)), fflush(stdout);
    printf(", the VARIANT has %s", v.byref == field ? "the field" : v.byref == &at ? "the place of the other" : v.byref == at ? "the other" : !v.byref ? "NULL" : "another");
    printf(", the other is %s\n", at == field ? "the field" : at == (void *)3 ? "not written" : at ? "another" : "NULL"), fflush(stdout);
    if (hr != S_OK) return;
    IRecordInfo_GetFieldNoCopy(wide, &full, names_of[field_at], &again, &at2);
    printf("  again: the VARIANT has %s, the other is %s\n", again.byref == v.byref ? "the same" : "another", at2 == at ? "the same" : "another"), fflush(stdout);
    if (V_VT(&v) & VT_ARRAY && v.byref) puts("  what the VARIANT refers to:"), tell_array(*V_ARRAYREF(&v), field);
    if (at && at != field && at != (void *)3) puts("  the other, as an array:"), tell_array(at, field);
}
static void as_they_are(void) {
    wide = wide_record();
    if (!wide) return;
    for (field_at = 0; field_at < COUNT(offsets); field_at++) part("(it crashes)", as_it_is), fails = 0;
}
/// What GetField makes of a SAFEARRAY that is none, and of one with nothing in it.
static void of_none(void) {
    wide = wide_record();
    if (!wide) return;
    for (int empty = 0; empty < 2; empty++) {
        if (empty) full.no_numbers = SafeArrayCreateVector(VT_I4, 3, 0), full.no_texts = SafeArrayCreateVector(VT_BSTR, 3, 0);
        for (size_t i = 5; i < 11; i++) {
            VARIANT v = var(VT_EMPTY, NULL);
            HRESULT hr = IRecordInfo_GetField(wide, &full, names_of[i], &v);
            printf("%ls: %08lx, type %x\n", names_of[i], HR(hr), V_VT(&v));
            if (hr == S_OK) tell_array(V_ARRAY(&v), NULL), printf("    cleared: %08lx\n", HR(VariantClear(&v)));
        }
    }
    // A copy of the record.
    void *copy = NULL;
    memset(&full, 0, sizeof full);
    printf("a copy: %08lx", HR(IRecordInfo_RecordCreateCopy(wide, &full, &copy))), printf(", its arrays: %s\n", copy && !((Wide *)copy)->no_numbers && !((Wide *)copy)->no_objects ? "none" : "some");
}

static void tell_value(const VARIANT *v) {
    printf("%x", V_VT(v));
    if (V_VT(v) == VT_BSTR) printf(" %ls", V_BSTR(v) ? V_BSTR(v) : L"NULL");
    else if (V_VT(v) == VT_I4 || V_VT(v) == VT_I2) printf(" %d", V_VT(v) == VT_I4 ? (int)V_I4(v) : V_I2(v));
    else if (V_VT(v) == VT_UNKNOWN || V_VT(v) == VT_DISPATCH) printf(" %s", V_UNKNOWN(v) == UNK(one) ? "one" : V_UNKNOWN(v) == UNK(two) ? "two" : V_UNKNOWN(v) == (IUnknown *)&valued ? "valued" : V_UNKNOWN(v) ? "another" : "NULL");
}
/// Every kind of value into every field that owns something, in both ways.
static IRecordInfo *puts_to;
static size_t put_field, put_first;
static int progress;
static void puts_of_a_field(void) {
    IRecordInfo *r = puts_to;
    static LONG n = 42;
    static Small small = {8, 9};
    static IUnknown *object = UNK(one);
    static VARIANT in;
    in = var(VT_I4, (void *)43);
    VARIANT record = var(VT_RECORD, NULL), mine = var(VT_RECORD, NULL), nobodys = var(VT_RECORD, NULL);
    V_RECORD(&record) = &small, V_RECORDINFO(&record) = record_of(wide_in, 1);
    V_RECORD(&mine) = &full, V_RECORDINFO(&mine) = r;
    V_RECORD(&nobodys) = &small;
    SAFEARRAY *numbers = SafeArrayCreateVector(VT_I4, 0, 1), *shorts = SafeArrayCreateVector(VT_I2, 0, 1);
    const struct { const char *what; VARIANT v; } all[] = {
        {"a number", var(VT_I4, (void *)5)}, {"a short", var(VT_I2, (void *)5)}, {"a text", var(VT_BSTR, SysAllocString(L"6"))}, {"no text", var(VT_BSTR, NULL)}, {"nothing", var(VT_EMPTY, NULL)}, {"null", var(VT_NULL, NULL)},
        {"an error", var(VT_ERROR, (void *)(LONG_PTR)DISP_E_PARAMNOTFOUND)}, {"an object", var(VT_UNKNOWN, UNK(one))}, {"a dispatch", var(VT_DISPATCH, &valued)}, {"no object", var(VT_UNKNOWN, NULL)}, {"no dispatch", var(VT_DISPATCH, NULL)},
        {"a record", record}, {"another record", mine}, {"a record without a description", nobodys}, {"an array", var(VT_ARRAY | VT_I4, numbers)}, {"no array", var(VT_ARRAY | VT_I4, NULL)}, {"another array", var(VT_ARRAY | VT_I2, shorts)},
        {"a number by reference", var(VT_BYREF | VT_I4, &n)}, {"an object by reference", var(VT_BYREF | VT_UNKNOWN, &object)}, {"a VARIANT by reference", var(VT_BYREF | VT_VARIANT, &in)}, {"no such type", var(0x77, NULL)}};
    for (; put_first < 4 * COUNT(all);) {
        const size_t i = put_first / 4;
        progress++;
        const int how = (int)(put_first++ % 4);
        static Wide w;
        memset(&w, 0, sizeof w), w.whole = 7;
        VARIANT v = all[i].v, now = var(VT_EMPTY, NULL);
        const ULONG flag = how & 2 ? INVOKE_PROPERTYPUTREF : INVOKE_PROPERTYPUT;
        const WCHAR *name = names_of[put_field];
        printf("%ls, %s, %s%s: ", name, all[i].what, how & 2 ? "by reference" : "a value", how & 1 ? ", itself" : ""), fflush(stdout);
        HRESULT hr = how & 1 ? IRecordInfo_PutFieldNoCopy(r, flag, &w, name, &v) : IRecordInfo_PutField(r, flag, &w, name, &v);
        printf("%08lx, ", HR(hr));
        switch (put_field) {
        case 5: printf("%s", !w.no_numbers ? "NULL" : w.no_numbers == numbers ? "that array" : "another array"); break;
        case 11: printf("%ls%s", w.text ? w.text : L"NULL", w.text && w.text == V_BSTR(&all[i].v) ? ", itself" : ""); break;
        case 12: tell_value(&w.v); break;
        case 13: now = var(VT_UNKNOWN, w.object), tell_value(&now); break;
        case 14: now = var(VT_DISPATCH, w.disp), tell_value(&now); break;
        case 15: printf("%d %d", w.in.a, w.in.b); break;
        case 16: printf("%d", w.whole); break;
        default: printf("%d", w.numbers[0]);
        }
        printf("%s\n", memcmp(&v, &all[i].v, sizeof v) ? "; the VARIANT is another" : ""), fflush(stdout);
    }
    put_first = (size_t)-1;
}
static void other_types(void) {
    static const size_t fields[] = {5, 11, 12, 13, 14, 15, 16, 0};
    puts_to = wide_record();
    if (!puts_to) return;
    // What crashes is left out, and the next one is done.
    for (size_t f = 0; f < COUNT(fields); f++)
        for (put_field = fields[f], put_first = 0; put_first != (size_t)-1;) {
            progress = 0, part("(it crashes)", puts_of_a_field), fails = 0;
            if (!progress) break;
        }
}

/// Two records with one GUID in two libraries, and one that is asked for twice.
static void by_guid(void) {
    ITypeLib *libs[2];
    for (int k = 0; k < 2; k++) {
        const WCHAR *file = temp_name(k ? L"minwine twin b.tlb" : L"minwine twin a.tlb");
        ICreateTypeLib2 *l = NULL;
        made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
        for (int n = 1; n < 3; n++) {
            ICreateTypeInfo *t = made_type(l, k ? L"Second%d" : L"First%d", n, TKIND_RECORD);
            for (int i = 0; i <= k; i++) add_field(t, i, i ? L"b" : L"a", of_vt(VT_I4));
            ICreateTypeInfo_LayOut(t);
            DROP(t);
        }
        ICreateTypeLib2_SaveAllChanges(l);
        DROP(l);
        libs[k] = load(file);
    }
    for (int k = 0; k < 2; k++) {
        IRecordInfo *a = record_of(libs[k], 1), *b = record_of(libs[k], 1);
        ULONG size = 0;
        BSTR name = NULL;
        ITypeInfo *t = NULL;
        const GUID id = numbered(1);
        ITypeInfo *asked_of = type_of(libs[k], &id);
        IRecordInfo_GetSize(a, &size), IRecordInfo_GetName(a, &name), IRecordInfo_GetTypeInfo(a, &t);
        printf("library %d: %ls, %lu bytes, the same twice %d, its type is the one that was asked %d\n", k, name, size, a == b, t == asked_of);
        printf("  let go: %lu", IRecordInfo_Release(b)), printf(" %lu\n", IRecordInfo_Release(a));
    }
    // The other way round, while the first is held.
    IRecordInfo *a = record_of(libs[1], 2), *b = record_of(libs[0], 2);
    ULONG x = 0, y = 0;
    IRecordInfo_GetSize(a, &x), IRecordInfo_GetSize(b, &y), printf("held: %lu and %lu bytes, the same %d, match %d\n", x, y, a == b, IRecordInfo_IsMatchingType(a, b));
}

static void packed_library(SYSKIND s, int flag) {
    static const WORD packs[] = {0, 1, 2, 4, 8, 16};
    const WCHAR *file = temp_name(s == SYS_WIN32 ? L"minwine packs 32.tlb" : L"minwine packs 64.tlb");
    ICreateTypeLib2 *l = NULL;
    made_library(s, file, &l);
    const TYPEDESC number = of_vt(VT_I4), text = of_vt(VT_BSTR), large = of_vt(VT_I8), byte = of_vt(VT_UI1);
    for (int i = 0; i < (int)COUNT(packs); i++) {
        ICreateTypeInfo *t = made_type(l, L"Pack%d", i, TKIND_RECORD);
        if (packs[i]) ICreateTypeInfo_SetAlignment(t, packs[i]);
        add_field(t, 0, L"a", number), add_field(t, 1, L"b", large), add_field(t, 2, L"c", byte), add_field(t, 3, L"d", text), add_field(t, 4, L"e", number);
        ICreateTypeInfo_LayOut(t);
        DROP(t);
    }
    ICreateTypeLib2_SaveAllChanges(l);
    DROP(l);
    ITypeLib *in = NULL;
    printf("system %d with %x: %08lx\n", s, flag, HR(LoadTypeLibEx(file, (REGKIND)(REGKIND_NONE | flag), &in)));
    for (int i = 0; in && i < (int)COUNT(packs); i++) {
        const GUID id = numbered(i);
        ITypeInfo *t = type_of(in, &id);
        printf("pack %d", packs[i]), describes(t);
        IRecordInfo *r = NULL;
        if (GetRecordInfoFromTypeInfo(t, &r) != S_OK) continue;
        // Where each field is: the only byte that is not 0.
        static const WCHAR *const names[] = {L"a", L"b", L"c", L"e"};
        printf("  its fields are at");
        for (size_t f = 0; f < COUNT(names); f++)
            for (int at = 0; at < 64; at++) {
                BYTE b[80] = {0};
                VARIANT v = var(VT_EMPTY, NULL);
                b[at] = 1;
                IRecordInfo_GetField(r, b, names[f], &v);
                if (v.bVal == 1) { printf(" %d", at); break; }
            }
        puts("");
    }
}
static void own_width(void) { packed_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, 0); }
static void other_width(void) { packed_library(sizeof(void *) == 8 ? SYS_WIN32 : SYS_WIN64, 0); }
static void other_as_other(void) { packed_library(sizeof(void *) == 8 ? SYS_WIN32 : SYS_WIN64, sizeof(void *) == 8 ? 0x20 : 0x40); }
static void own_as_other(void) { packed_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, sizeof(void *) == 8 ? 0x20 : 0x40); }
static void other_as_it_is(void) { packed_library(sizeof(void *) == 8 ? SYS_WIN32 : SYS_WIN64, 0x60); }

/// What there is of a dispinterface's and an interface's bases.
static void tell_bases(ITypeInfo *t) {
    TYPEATTR *a = NULL;
    BSTR name = NULL;
    ITypeInfo_GetTypeAttr(t, &a), ITypeInfo_GetDocumentation(t, -1, &name, NULL, NULL, NULL);
    if (!a) return (void)printf("  %ls: no attributes\n", name);
    printf("  %ls: kind %d, flags %x, bases %u, functions %u, variables %u, vtable %d words\n", name, a->typekind, a->wTypeFlags, a->cImplTypes, a->cFuncs, a->cVars, (int)(a->cbSizeVft / sizeof(void *)));
    for (int i = -1; i < 3; i++) {
        HREFTYPE h = 0x7777;
        INT flags = 0x7777;
        ITypeInfo *b = NULL;
        HRESULT hr = ITypeInfo_GetRefTypeOfImplType(t, (UINT)i, &h);
        printf("    %d: %08lx", i, HR(hr)), printf(", flags %08lx", HR(ITypeInfo_GetImplTypeFlags(t, (UINT)i, &flags))), printf(" %x", flags);
        if (hr != S_OK) { puts(""); continue; }
        hr = ITypeInfo_GetRefTypeInfo(t, h, &b), printf(", type %08lx", HR(hr));
        if (hr == S_OK) ITypeInfo_GetDocumentation(b, -1, &name, NULL, NULL, NULL), printf(" %ls", name);
        puts("");
    }
    static const WCHAR *const names[] = {L"DoIt", L"GetTypeInfoCount", L"QueryInterface", L"Invoke"};
    ITypeComp *c = NULL;
    ITypeInfo_GetTypeComp(t, &c);
    for (size_t i = 0; i < COUNT(names); i++) {
        ITypeInfo *in = NULL;
        DESCKIND kind = 77;
        BINDPTR to = {0};
        DISPID id = 77;
        LPOLESTR n = (LPOLESTR)names[i];
        printf("    %ls: %08lx", n, HR(ITypeInfo_GetIDsOfNames(t, &n, 1, &id))), printf(" %lx", id);
        printf(", bound %08lx", HR(ITypeComp_Bind(c, n, 0, 0, &in, &kind, &to))), printf(" %d\n", kind), fflush(stdout);
    }
}
static void bases(void) {
    const WCHAR *file = temp_name(L"minwine bases.tlb");
    ICreateTypeLib2 *l = NULL;
    ITypeLib *standard = NULL;
    ITypeInfo *dispatch = NULL, *unknown = NULL, *seen[7] = {NULL};
    made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    LoadTypeLibEx(L"stdole2.tlb", REGKIND_NONE, &standard), ITypeLib_GetTypeInfoOfGuid(standard, &IID_IDispatch, &dispatch), ITypeLib_GetTypeInfoOfGuid(standard, &IID_IUnknown, &unknown);
    // A dispinterface alone, one that names IDispatch, one that names an interface
    // too, a dual one without a base and one with it, interfaces of either base.
    ICreateTypeInfo *t[7];
    for (int i = 0; i < 7; i++) {
        t[i] = made_type(l, L"Based%d", i, i < 3 ? TKIND_DISPATCH : TKIND_INTERFACE);
        if (i == 3 || i == 4) printf("dual: %08lx\n", HR(ICreateTypeInfo_SetTypeFlags(t[i], TYPEFLAG_FDUAL | TYPEFLAG_FOLEAUTOMATION)));
        if (i == 1 || i == 2 || i == 4 || i == 5) printf("%d on IDispatch: %08lx\n", i, HR(ICreateTypeInfo_AddImplType(t[i], 0, to_type(t[i], dispatch))));
        if (i == 6) printf("%d on IUnknown: %08lx\n", i, HR(ICreateTypeInfo_AddImplType(t[i], 0, to_type(t[i], unknown))));
        if (i == 2) printf("%d on another: %08lx\n", i, HR(ICreateTypeInfo_AddImplType(t[i], 1, to_type(t[i], unknown))));
        FUNCDESC f;
        memset(&f, 0, sizeof f), f.memid = 1, f.funckind = i < 3 ? FUNC_DISPATCH : FUNC_PUREVIRTUAL, f.invkind = INVOKE_FUNC, f.callconv = CC_STDCALL, f.elemdescFunc.tdesc.vt = i < 3 ? VT_VOID : VT_HRESULT;
        WCHAR *one_name[] = {L"DoIt"};
        printf("%d: function %08lx", i, HR(ICreateTypeInfo_AddFuncDesc(t[i], 0, &f))), printf(", named %08lx", HR(ICreateTypeInfo_SetFuncAndParamNames(t[i], 0, one_name, 1)));
        printf(", laid out %08lx\n", HR(ICreateTypeInfo_LayOut(t[i])));
        ICreateTypeInfo_QueryInterface(t[i], &IID_ITypeInfo, (void **)&seen[i]);
    }
    puts("being made:");
    for (int i = 0; i < 7; i++)
        if (seen[i]) tell_bases(seen[i]);
        else printf("  Based%d: none\n", i);
    printf("saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
    ITypeLib *in = load(file);
    for (int i = 0; in && i < 7; i++) {
        const GUID id = numbered(i);
        ITypeInfo *r = type_of(in, &id);
        if (r) tell_bases(r);
    }
    puts("the standard library's FontEvents:");
    static const GUID font_events = {0x4EF6100A, 0xAF88, 0x11D0, {0x98, 0x46, 0x00, 0xC0, 0x4F, 0xC2, 0x99, 0x93}};
    ITypeInfo *s = NULL;
    if (ITypeLib_GetTypeInfoOfGuid(standard, &font_events, &s) == S_OK) tell_bases(s);
}

static void versions(void) {
    static const WORD has[][2] = {{1, 2}, {3, 1}, {2, 9}, {3, 0}};
    static const WORD asks[][2] = {{0xFFFF, 0xFFFF}, {0xFFFF, 0}, {3, 0xFFFF}, {0, 0xFFFF}, {0, 0}, {2, 0}, {3, 0}, {3, 1}};
    const SYSKIND here = sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32;
    for (size_t i = 0; i < COUNT(has); i++) {
        ICreateTypeLib2 *l = NULL;
        WCHAR name[40];
        swprintf(name, COUNT(name), L"minwine version %d.%d.tlb", has[i][0], has[i][1]);
        const WCHAR *file = temp_name(name);
        made_library(here, file, &l);
        ICreateTypeInfo *t = made_type(l, L"Of%d", 1, TKIND_RECORD);
        for (size_t k = 0; k <= i; k++) swprintf(name, COUNT(name), L"f%zu", k), add_field(t, (UINT)k, name, of_vt(VT_I4));
        ICreateTypeInfo_LayOut(t);
        DROP(t);
        // The last is only there in Italian.
        ICreateTypeLib2_SetVersion(l, has[i][0], has[i][1]), ICreateTypeLib2_SetLcid(l, i == 3 ? 0x410 : 0), ICreateTypeLib2_SaveAllChanges(l);
        DROP(l);
        printf("%d.%d registered: %08lx\n", has[i][0], has[i][1], HR(RegisterTypeLibForUser(load(file), (WCHAR *)file, NULL)));
        for (size_t k = 0; k < COUNT(asks); k++) {
            static const LCID in[] = {0, 0x409, 0x410};
            for (size_t n = 0; n < COUNT(in); n++) {
                ITypeLib *got = NULL;
                TLIBATTR *a = NULL;
                BSTR path = NULL;
                printf("  %x.%x in %lx: %08lx", asks[k][0], asks[k][1], in[n], HR(LoadRegTypeLib(&LIBID_Mine, asks[k][0], asks[k][1], in[n], &got)));
                if (got) ITypeLib_GetLibAttr(got, &a), printf(" %d.%d", a->wMajorVerNum, a->wMinorVerNum);
                printf(", path %08lx", HR(QueryPathOfRegTypeLib(&LIBID_Mine, asks[k][0], asks[k][1], in[n], &path)));
                const WCHAR *f = path ? wcsrchr(path, L'\\') : NULL;
                printf(" %ls\n", f ? f + 1 : L"");
            }
        }
    }
    const GUID id = numbered(1);
    IRecordInfo *r = NULL;
    ULONG size = 0;
    HRESULT hr = GetRecordInfoFromGuids(&LIBID_Mine, 0xFFFF, 0xFFFF, 0, &id, &r);
    if (r) IRecordInfo_GetSize(r, &size);
    printf("a record of any version: %08lx, %lu bytes\n", HR(hr), size);
    for (size_t i = 0; i < COUNT(has); i++) UnRegisterTypeLibForUser(&LIBID_Mine, has[i][0], has[i][1], i == 3 ? 0x410 : 0, here);
}

// ------------------------------------------------------------ what a function gets

/// The words after the object, by which each function says what it got. All are
/// __cdecl: whoever calls takes the words away, however many there are.
enum { HAS_RECORD = 3, HAS_ARRAY = 6, METHODS = 14 };
typedef struct { int n[6]; } Large;
static int writable(const void *p) {
    MEMORY_BASIC_INFORMATION m;
    return p && VirtualQuery(p, &m, sizeof m) && m.State == MEM_COMMIT && m.Protect & (PAGE_READWRITE | PAGE_EXECUTE_READWRITE);
}
static int got_longs[3] = {21, 22, 23};
static SAFEARRAY *got_array;
static BSTR got_text;
static const int sizes_of[] = {4, 8, 24};
static const void *result_at;
static void a_word(const void *w) {
    if (w == (void *)0x55) printf(" the argument;");
    else if (w == got_longs) printf(" the program's numbers;");
    else if (w == got_array) printf(" the SAFEARRAY;");
    else if (got_array && w == got_array->pvData) printf(" the SAFEARRAY's data;");
    else if (got_text && w == got_text) printf(" the text;");
    else if (w == result_at) printf(" the result;");
    else if ((ULONG_PTR)w < 0x100) printf(" %d;", (int)(ULONG_PTR)w);
    else if (writable(w)) printf(" a place with %d;", *(const unsigned *)w < 1000 ? *(const int *)w : -1);
    else printf(" something;");
}
static ULONGLONG got(int which_one, void *a, void *b) {
    printf("  function %d gets", which_one), a_word(a), a_word(b), puts(""), fflush(stdout);
    const int is_record = which_one >= HAS_RECORD && which_one < HAS_RECORD + 3;
    if (is_record && a != (void *)0x55 && writable(a)) {
        for (int i = 0; i < sizes_of[which_one - HAS_RECORD] / 4; i++) ((int *)a)[i] = 31 + i;
        return (ULONG_PTR)a;
    }
    return is_record ? 0x200000001FULL : 0;
}
#define FUNCTION(n) static ULONGLONG __cdecl f##n(void *o UNUSED, void *a, void *b) { return got(n, a, b); }
FUNCTION(3) FUNCTION(4) FUNCTION(5) FUNCTION(6) FUNCTION(7) FUNCTION(8) FUNCTION(9) FUNCTION(10) FUNCTION(11) FUNCTION(12) FUNCTION(13)
static const void *const words_vtbl[] = {obj_qi, obj_addref, obj_release, f3, f4, f5, f6, f7, f8, f9, f10, f11, f12, f13};
static const char *const words_names[METHODS] = {"", "", "", "gives a record of 4", "gives a record of 8", "gives a record of 24", "takes long[3]", "takes a pointer to long[3]", "takes BSTR[2]",
                                                 "gives long[3]", "takes a record of 4", "takes a record of 8", "takes a record of 24", "takes long[1]"};
static ITypeInfo *words_type(ITypeLib **in) {
    const WCHAR *file = temp_name(L"minwine words.tlb");
    ICreateTypeLib2 *l = NULL;
    made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    ICreateTypeInfo *records[3], *t;
    for (int i = 0; i < 3; i++) {
        records[i] = made_type(l, L"Rec%d", 1 + i, TKIND_RECORD);
        for (int k = 0; k < sizes_of[i] / 4; k++) { WCHAR n[4] = {L'n', (WCHAR)(L'0' + k)}; add_field(records[i], k, n, of_vt(VT_I4)); }
        ICreateTypeInfo_LayOut(records[i]);
    }
    t = made_type(l, L"Words%d", 7, TKIND_INTERFACE);
    static ARRAYDESC longs = {.cDims = 1, .rgbounds = {{3, 0}}}, texts = {.cDims = 1, .rgbounds = {{2, 0}}}, single = {.cDims = 1, .rgbounds = {{1, 0}}};
    static TYPEDESC of_longs;
    longs.tdescElem.vt = VT_I4, single.tdescElem.vt = VT_I4, texts.tdescElem.vt = VT_BSTR, of_longs = of_vt(VT_CARRAY), of_longs.lpadesc = &longs;
    for (int i = 0; i < METHODS; i++) {
        FUNCDESC f;
        ELEMDESC param[1];
        WCHAR name[8];
        LPOLESTR all[2] = {name, (WCHAR *)L"x"};
        swprintf(name, 8, L"M%d", i), memset(&f, 0, sizeof f), memset(param, 0, sizeof param);
        f.memid = 20 + i, f.funckind = FUNC_PUREVIRTUAL, f.invkind = INVOKE_FUNC, f.callconv = i < 3 ? CC_STDCALL : CC_CDECL, f.cParams = 1, f.lprgelemdescParam = param;
        f.elemdescFunc.tdesc.vt = VT_I4, param[0].tdesc.vt = VT_I4;
        if (i >= HAS_RECORD && i < HAS_RECORD + 3) f.elemdescFunc.tdesc.vt = VT_USERDEFINED, f.elemdescFunc.tdesc.hreftype = to_user(t, records[i - HAS_RECORD]);
        if (i == 6) param[0].tdesc = of_longs;
        if (i == 7) param[0].tdesc.vt = VT_PTR, param[0].tdesc.lptdesc = &of_longs;
        if (i == 8) param[0].tdesc.vt = VT_CARRAY, param[0].tdesc.lpadesc = &texts;
        if (i == 9) f.elemdescFunc.tdesc = of_longs;
        if (i >= 10 && i < 13) param[0].tdesc.vt = VT_USERDEFINED, param[0].tdesc.hreftype = to_user(t, records[i - 10]);
        if (i == 13) param[0].tdesc.vt = VT_CARRAY, param[0].tdesc.lpadesc = &single;
        HRESULT hr = ICreateTypeInfo_AddFuncDesc(t, i, &f);
        if (hr != S_OK) printf("function %d: %08lx\n", i, HR(hr));
        ICreateTypeInfo_SetFuncAndParamNames(t, i, all, 2);
    }
    printf("laid out: %08lx", HR(ICreateTypeInfo_LayOut(t))), printf(", saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
    const GUID id = numbered(7);
    return type_of(*in = load(file), &id);
}
static void a_result(const VARIANT *v, ULONG size) {
    printf(", type %x", V_VT(v));
    if (V_VT(v) != VT_RECORD) return (void)printf(" %s\n", V_VT(v) == VT_I4 && V_I4(v) == 0 ? "0" : "");
    const void *r = V_RECORD(v);
    printf(", a description %d, ", V_RECORDINFO(v) != NULL);
    if (r == result_at) printf("the program's place, ");
    if (r == (void *)(ULONG_PTR)0x200000001FULL) printf("what was returned");
    else if (!writable(r)) printf("%s", r ? "something" : "NULL");
    else for (ULONG i = 0; i < size / 4; i++) printf(" %d", ((const int *)r)[i]);
    puts(""), fflush(stdout);
}
static ITypeInfo *words;
static ITypeLib *words_in;
static Obj words_object = {words_vtbl, "words", 1, NULL};
static int words_i, words_k;
static VARIANT words_arg(int k) {
    static Large large = {{41, 42, 43, 44, 45, 46}};
    static LONG number = 7;
    VARIANT v = var(VT_I4, (void *)0x55);
    if (k == 1) v = var(VT_BYREF | VT_I4, got_longs);
    if (k == 2) v = var(VT_ARRAY | VT_I4, got_array);
    if (k == 3) v = var(VT_BYREF | VT_ARRAY | VT_I4, &got_array);
    if (k == 4) v = var(VT_BSTR, got_text);
    if (k == 5) v = var(VT_BYREF | VT_BSTR, &got_text);
    if (k >= 6) V_VT(&v) = VT_RECORD, V_RECORD(&v) = &large, V_RECORDINFO(&v) = record_of(words_in, k - 5);
    (void)number;
    return v;
}
static const char *const word_args[] = {"a number", "numbers by reference", "an array", "an array by reference", "a text", "a text by reference", "a record of 4", "a record of 8", "a record of 24"};
static void one_call(void) {
    VARIANT arg = words_arg(words_k), v = var(VT_I4, (void *)77);
    DISPPARAMS p = {&arg, NULL, 1, 0};
    EXCEPINFO e;
    UINT wrong = 77;
    memset(&e, 0, sizeof e);
    printf("%s, given %s\n", words_names[words_i], word_args[words_k]), fflush(stdout);
    HRESULT hr = ITypeInfo_Invoke(words, &words_object, 20 + words_i, DISPATCH_METHOD, &p, &v, &e, &wrong);
    printf("  %08lx, argument %u", HR(hr), wrong), a_result(&v, words_i < HAS_ARRAY ? sizes_of[words_i - HAS_RECORD] : 0);
    if (words_i >= HAS_ARRAY || words_k) return;
    hr = ITypeInfo_Invoke(words, &words_object, 20 + words_i, DISPATCH_METHOD, &p, NULL, NULL, NULL), printf("  without a place: %08lx\n", HR(hr)), fflush(stdout);
}
/// DispCallFunc, whose caller can say what the record is.
static void one_direct_call(void) {
    static Large room;
    const int size = sizes_of[words_i];
    VARIANT arg = var(VT_I4, (void *)0x55), v = var(VT_EMPTY, NULL);
    VARIANTARG *args[1] = {&arg};
    VARTYPE types[1] = {VT_I4};
    memset(&room, 0, sizeof room), result_at = &room;
    if (words_k) V_VT(&v) = words_k == 2 ? VT_RECORD : VT_EMPTY, V_RECORD(&v) = &room, V_RECORDINFO(&v) = record_of(words_in, 1 + words_i);
    printf("DispCallFunc, a record of %d, the result %s\n", size, !words_k ? "empty" : words_k == 1 ? "empty with a place" : "a record"), fflush(stdout);
    HRESULT hr = DispCallFunc(&words_object, (HAS_RECORD + words_i) * sizeof(void *), CC_CDECL, VT_RECORD, 1, types, args, &v);
    printf("  %08lx", HR(hr)), a_result(&v, size);
}
static void by_value(void) {
    const SAFEARRAYBOUND three = {3, 0};
    got_array = SafeArrayCreate(VT_I4, 1, &(SAFEARRAYBOUND){three.cElements, 0}), got_text = SysAllocString(L"a text");
    for (LONG i = 0; i < 3; i++) { int n = 61 + i; SafeArrayPutElement(got_array, &i, &n); }
    words = words_type(&words_in);
    if (!words) return;
    for (words_i = HAS_RECORD; words_i < METHODS; words_i++)
        for (words_k = 0; words_k < (int)COUNT(word_args); words_k++) {
            if (words_i < HAS_ARRAY && words_k) break;
            part("(it crashes)", one_call), fails = 0;
        }
    for (words_i = 0; words_i < 3; words_i++)
        for (words_k = 0; words_k < 3; words_k++) part("(it crashes)", one_direct_call), fails = 0;
}

/// Which is said first of two wrong things, what becomes of a record that is left
/// out, and what DispCallFunc does with types that are none.
static void left_out(void) {
    DISPPARAMS p = {NULL, NULL, 0, 0};
    VARIANT v = var(VT_I4, (void *)77);
    UINT wrong = 77;
    HRESULT hr = ITypeInfo_Invoke(words, &words_object, 20 + words_i, DISPATCH_METHOD, &p, &v, NULL, &wrong);
    printf("nothing given to %s: %08lx, argument %u\n", words_names[words_i], HR(hr), wrong);
    if (words_i >= HAS_ARRAY) return;
    VARIANT array = var(VT_ARRAY | VT_I4, got_array);
    p.rgvarg = &array, p.cArgs = 1, wrong = 77;
    hr = ITypeInfo_Invoke(words, &words_object, 20 + words_i, DISPATCH_METHOD, &p, &v, NULL, &wrong);
    printf("an array given to %s: %08lx, argument %u\n", words_names[words_i], HR(hr), wrong);
    array = var(0x77, NULL), wrong = 77;
    hr = ITypeInfo_Invoke(words, &words_object, 20 + words_i, DISPATCH_METHOD, &p, &v, NULL, &wrong);
    printf("no type given to %s: %08lx, argument %u\n", words_names[words_i], HR(hr), wrong);
}
static VARTYPE odd_type;
static void odd_direct(void) {
    VARIANT arg = var(VT_I4, (void *)0x55), v = var(VT_I4, (void *)77);
    VARIANTARG *args[1] = {&arg};
    VARTYPE type = VT_I4;
    HRESULT hr = DispCallFunc(&words_object, 6 * sizeof(void *), CC_CDECL, odd_type, 1, &type, args, &v);
    printf("DispCallFunc giving %x: %08lx, type %x\n", odd_type, HR(hr), V_VT(&v)), fflush(stdout);
    type = odd_type, V_VT(&v) = VT_I4, V_VT(&arg) = odd_type;
    if ((odd_type & ~VT_BYREF) == VT_RECORD) arg = words_arg(7), V_VT(&arg) = odd_type;
    hr = DispCallFunc(&words_object, 6 * sizeof(void *), CC_CDECL, VT_I4, 1, &type, args, &v);
    printf("DispCallFunc taking %x: %08lx, type %x\n", odd_type, HR(hr), V_VT(&v)), fflush(stdout);
}
static void odd_calls(void) {
    static const VARTYPE odd[] = {VT_VOID, VT_NULL, VT_EMPTY, 15, 0x77, VT_PTR, VT_SAFEARRAY, VT_CARRAY, VT_USERDEFINED, VT_LPSTR, VT_FILETIME, VT_HRESULT, VT_INT_PTR, VT_RECORD, VT_BYREF | VT_RECORD, VT_ARRAY | VT_RECORD,
                                  VT_ARRAY | VT_I4, VT_BYREF | VT_I4, VT_VECTOR | VT_I4, VT_BYREF | 0x77, VT_ARRAY | 0x77, VT_ARRAY | VT_BYREF | VT_I4};
    got_array = SafeArrayCreate(VT_I4, 1, &(SAFEARRAYBOUND){3, 0}), got_text = SysAllocString(L"a text");
    words = words_type(&words_in);
    if (!words) return;
    for (words_i = HAS_RECORD; words_i < METHODS; words_i++) part("(it crashes)", left_out), fails = 0;
    for (size_t i = 0; i < COUNT(odd); i++) odd_type = odd[i], part("(it crashes)", odd_direct), fails = 0;
}

/// Which references a parameter that is a pointer takes, and of which type the
/// value is that a function returns or writes.
#define TYPES 15
static const VARTYPE simple[TYPES] = {VT_INT, VT_I4, VT_UINT, VT_UI4, VT_I2, VT_UI2, VT_BOOL, VT_I1, VT_UI1, VT_R4, VT_DATE, VT_CY, VT_ERROR, VT_I8, VT_USERDEFINED};
static const void *taken;
static HRESULT STDMETHODCALLTYPE takes(Obj *o, const void *p) { (void)o; return taken = p, S_OK; }
static LONG STDMETHODCALLTYPE gives(Obj *o) { (void)o; return 5; }
static HRESULT STDMETHODCALLTYPE writes(Obj *o, LONG *p) { (void)o; return *p = 6, S_OK; }
static ITypeInfo *address_type(void) {
    static const void *vtbl[3 + 3 * TYPES] = {obj_qi, obj_addref, obj_release};
    const WCHAR *file = temp_name(L"minwine addresses.tlb");
    ICreateTypeLib2 *l = NULL;
    made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    ICreateTypeInfo *e = made_type(l, L"Enum%d", 1, TKIND_ENUM), *t = made_type(l, L"Takes%d", 2, TKIND_INTERFACE);
    ICreateTypeInfo_LayOut(e);
    ITypeLib *standard = NULL, *in;
    ITypeInfo *unknown = NULL;
    LoadTypeLibEx(L"stdole2.tlb", REGKIND_NONE, &standard), ITypeLib_GetTypeInfoOfGuid(standard, &IID_IUnknown, &unknown);
    ICreateTypeInfo_AddImplType(t, 0, to_type(t, unknown));
    for (int i = 0; i < 3 * TYPES; i++) {
        const int way = i / TYPES;
        TYPEDESC is = of_vt(simple[i % TYPES]);
        if (is.vt == VT_USERDEFINED) is.hreftype = to_user(t, e);
        FUNCDESC f;
        ELEMDESC param;
        WCHAR name[8];
        LPOLESTR all[2] = {name, (WCHAR *)L"x"};
        swprintf(name, 8, L"T%d", i), memset(&f, 0, sizeof f), memset(&param, 0, sizeof param);
        f.memid = 100 + i, f.funckind = FUNC_PUREVIRTUAL, f.invkind = INVOKE_FUNC, f.callconv = CC_STDCALL, f.cParams = way != 1, f.lprgelemdescParam = &param;
        f.elemdescFunc.tdesc = way == 1 ? is : of_vt(VT_HRESULT);
        param.tdesc.vt = VT_PTR, param.tdesc.lptdesc = &is;
        if (way == 2) param.paramdesc.wParamFlags = PARAMFLAG_FOUT | PARAMFLAG_FRETVAL;
        HRESULT hr = ICreateTypeInfo_AddFuncDesc(t, i, &f);
        if (hr != S_OK) printf("function %d: %08lx\n", i, HR(hr));
        ICreateTypeInfo_SetFuncAndParamNames(t, i, all, 1 + f.cParams);
        vtbl[3 + i] = way == 0 ? (const void *)takes : way == 1 ? (const void *)gives : (const void *)writes;
    }
    printf("laid out: %08lx", HR(ICreateTypeInfo_LayOut(t))), printf(", saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
    words_object.vtbl = vtbl;
    const GUID id = numbered(2);
    return type_of(in = load(file), &id);
}
static void addresses(void) {
    ITypeInfo *t = address_type();
    if (!t) return;
    for (int i = 0; i < TYPES; i++) {
        for (int by = 0; by < 2; by++) {
            printf("a pointer to %d, given %s:", simple[i], by ? "a reference to" : "a value of");
            for (int k = 0; k < TYPES - 1; k++) {
                LONGLONG place[2] = {5, 0};
                VARIANT arg = by ? var(VT_BYREF | simple[k], place) : var(simple[k], (void *)5);
                DISPPARAMS p = {&arg, NULL, 1, 0};
                UINT wrong = 77;
                taken = NULL;
                HRESULT hr = ITypeInfo_Invoke(t, &words_object, 100 + i, DISPATCH_METHOD, &p, NULL, NULL, &wrong);
                printf(" %d ", simple[k]);
                if (hr != S_OK) printf("%08lx", HR(hr));
                else printf("%s", taken == place || taken == &V_I4(&arg) ? "its own" : "another");
            }
            puts("");
        }
        for (int way = 1; way < 3; way++) {
            VARIANT v = var(VT_EMPTY, NULL);
            DISPPARAMS p = {NULL, NULL, 0, 0};
            HRESULT hr = ITypeInfo_Invoke(t, &words_object, 100 + way * TYPES + i, DISPATCH_METHOD, &p, &v, NULL, NULL);
            printf("%s %d: %08lx, type %d\n", way == 1 ? "returning" : "writing", simple[i], HR(hr), V_VT(&v));
        }
    }
}
/// What a function gets of a value that the caller owns: the caller's place, the
/// caller's text, object or array in a place of the call's, or copies of both.
static const void *taken_word;
static HRESULT STDMETHODCALLTYPE takes_place(Obj *o, void *const *p) { (void)o; return taken = p, taken_word = writable(p) ? *p : NULL, S_OK; }
static HRESULT STDMETHODCALLTYPE takes_variant(Obj *o, VARIANT v) { (void)o; return taken = NULL, taken_word = V_VT(&v) & VT_BYREF ? (void *)1 : V_BSTR(&v), S_OK; }
static HRESULT STDMETHODCALLTYPE takes_a_place_of_variant(Obj *o, const VARIANT *v) { (void)o; return taken = v, taken_word = V_VT(v) & VT_BYREF ? (void *)1 : V_BSTR(v), S_OK; }
#define OWNED 6
static void copies(void) {
    static const char *const names[OWNED] = {"a text", "an object", "a dispatch object", "an array", "a decimal", "a record"};
    static const void *vtbl[3 + 2 * OWNED + 2] = {obj_qi, obj_addref, obj_release};
    ICreateTypeLib2 *l = NULL;
    const WCHAR *file = temp_name(L"minwine copies.tlb");
    made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    ICreateTypeInfo *small = made_type(l, L"Pair%d", 1, TKIND_RECORD), *t = made_type(l, L"Copies%d", 2, TKIND_INTERFACE);
    add_field(small, 0, L"a", of_vt(VT_I4)), add_field(small, 1, L"b", of_vt(VT_I4)), ICreateTypeInfo_LayOut(small);
    ITypeLib *standard = NULL;
    ITypeInfo *unknown = NULL;
    LoadTypeLibEx(L"stdole2.tlb", REGKIND_NONE, &standard), ITypeLib_GetTypeInfoOfGuid(standard, &IID_IUnknown, &unknown);
    ICreateTypeInfo_AddImplType(t, 0, to_type(t, unknown));
    for (int i = 0; i < 2 * OWNED + 2; i++) {
        TYPEDESC longs = of_vt(VT_I4), array = of_vt(VT_SAFEARRAY), is[OWNED] = {of_vt(VT_BSTR), of_vt(VT_UNKNOWN), of_vt(VT_DISPATCH), array, of_vt(VT_DECIMAL), of_vt(VT_USERDEFINED)};
        is[3].lptdesc = &longs, is[5].hreftype = to_user(t, small);
        TYPEDESC any = of_vt(VT_VARIANT), want = i < 2 * OWNED ? is[i % OWNED] : any, place = of_vt(VT_PTR);
        place.lptdesc = &want;
        const int by = i < 2 * OWNED ? i < OWNED : i == 2 * OWNED;
        FUNCDESC f;
        ELEMDESC param;
        WCHAR name[8];
        LPOLESTR all[2] = {name, (WCHAR *)L"x"};
        swprintf(name, 8, L"C%d", i), memset(&f, 0, sizeof f), memset(&param, 0, sizeof param);
        f.memid = 200 + i, f.funckind = FUNC_PUREVIRTUAL, f.invkind = INVOKE_FUNC, f.callconv = CC_STDCALL, f.cParams = 1, f.lprgelemdescParam = &param;
        f.elemdescFunc.tdesc.vt = VT_HRESULT, param.tdesc = by ? place : want;
        ICreateTypeInfo_AddFuncDesc(t, i, &f), ICreateTypeInfo_SetFuncAndParamNames(t, i, all, 2);
        // By value a function of one word; a DECIMAL and a record are not passed here.
        vtbl[3 + i] = i == 2 * OWNED ? (const void *)takes_a_place_of_variant : i > 2 * OWNED ? (const void *)takes_variant : i < OWNED ? (const void *)takes_place : (const void *)takes;
    }
    printf("laid out: %08lx", HR(ICreateTypeInfo_LayOut(t))), printf(", saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
    const GUID id = numbered(2);
    ITypeLib *in = load(file);
    ITypeInfo *info = type_of(in, &id);
    if (!info) return;
    words_object.vtbl = vtbl;
    static Small pair = {1, 2};
    SAFEARRAY *array = SafeArrayCreate(VT_I4, 1, &(SAFEARRAYBOUND){3, 0});
    BSTR text = SysAllocString(L"a text");
    Obj *object = &words_object;
    for (int m = 0; m < 2 * OWNED + 2; m++)
        for (int k = 0; k < OWNED + 1; k++) {
            const int to = m < 2 * OWNED ? m % OWNED : -1;
            if (to >= 0 && k != to) continue;
            if (m >= OWNED && m < 2 * OWNED && to >= 4) continue;
            VARIANT v = var(VT_BSTR, text), before;
            if (k == 1) v = var(VT_UNKNOWN, object);
            if (k == 2) v = var(VT_DISPATCH, object);
            if (k == 3) v = var(VT_ARRAY | VT_I4, array);
            if (k == 4) memset(&v, 0, sizeof v), V_VT(&v) = VT_DECIMAL, V_DECIMAL(&v).Lo64 = 7;
            if (k == 5) V_VT(&v) = VT_RECORD, V_RECORD(&v) = &pair, V_RECORDINFO(&v) = record_of(in, 1);
            if (k == 6) v = var(VT_I4, (void *)5);
            before = v;
            DISPPARAMS p = {&v, NULL, 1, 0};
            UINT wrong = 77;
            taken = taken_word = NULL;
            HRESULT hr = ITypeInfo_Invoke(info, &words_object, 200 + m, DISPATCH_METHOD, &p, NULL, NULL, &wrong);
            printf("%s takes %s%s: %08lx", k < OWNED ? names[k] : "a number", m < OWNED || m == 2 * OWNED ? "a pointer to " : "", m < 2 * OWNED ? "it" : "a VARIANT", HR(hr));
            if (hr == S_OK && m >= OWNED && m < 2 * OWNED) printf(", %s", taken == V_BSTR(&before) ? "the caller's" : "another");
            else if (hr == S_OK) {
                if (m != 2 * OWNED + 1) printf(", the place is %s", taken == &V_BSTR(&v) || taken == &v ? "the caller's" : taken == &pair ? "the record" : "another");
                if (k < 4) printf(", what is there is %s", taken_word == V_BSTR(&before) ? "the caller's" : "another");
            }
            printf(", the VARIANT is %s\n", memcmp(&v, &before, sizeof v) ? "changed" : "as before"), fflush(stdout);
        }
}
/// What is said of a function that takes more or less from the stack than its
/// description says, and how a CY comes back.
static HRESULT __stdcall stdcall_of_two(int a, int b) { return a * 10 + b; }
static HRESULT __cdecl cdecl_of_two(int a, int b) { return a * 10 + b; }
static HRESULT __stdcall stdcall_of_three(int a, int b, int c) { return a * 10 + b + 0 * c; }
static HRESULT __stdcall stdcall_of_one(int a) { return a * 10; }
static CY STDMETHODCALLTYPE a_cy(void *o) { CY c; (void)o; return c.int64 = 12345, c; }
static void *STDMETHODCALLTYPE a_cy_in_a_place(CY *place, void *o) { (void)o; return writable(place) ? (void)(place->int64 = 12345) : (void)0, place; }
static const void *callee_fn;
static ULONG callee_convention, callee_n;
static VARTYPE callee_result;
static void one_callee(void) {
    VARIANT arg[2] = {var(VT_I4, (void *)4), var(VT_I4, (void *)2)}, v = var(VT_EMPTY, NULL);
    VARIANTARG *args[2] = {&arg[0], &arg[1]};
    VARTYPE types[2] = {VT_I4, VT_I4};
    HRESULT hr = DispCallFunc(NULL, (ULONG_PTR)callee_fn, callee_convention, callee_result, callee_n, types, args, &v);
    printf(": %08lx, type %d, %d\n", HR(hr), V_VT(&v), V_VT(&v) == VT_I4 || V_VT(&v) == VT_CY ? (int)V_I4(&v) : 0);
}
static void callees(void) {
    static const struct { const char *name; const void *f; ULONG convention, n; VARTYPE result; } all[] = {
        {"stdcall as such", stdcall_of_two, CC_STDCALL, 2, VT_I4}, {"stdcall as cdecl", stdcall_of_two, CC_CDECL, 2, VT_I4}, {"cdecl as such", cdecl_of_two, CC_CDECL, 2, VT_I4},
        {"cdecl as stdcall", cdecl_of_two, CC_STDCALL, 2, VT_I4}, {"one that takes three", stdcall_of_three, CC_STDCALL, 2, VT_I4}, {"one that takes one", stdcall_of_one, CC_STDCALL, 2, VT_I4},
        {"a CY as C returns it", a_cy, CC_STDCALL, 1, VT_CY}, {"a CY in a place", a_cy_in_a_place, CC_STDCALL, 1, VT_CY}};
    for (size_t i = 0; i < COUNT(all); i++) {
        printf("%s", all[i].name), fflush(stdout);
        callee_fn = all[i].f, callee_convention = all[i].convention, callee_n = all[i].n, callee_result = all[i].result;
        part("(it crashes)", one_callee), fails = 0;
    }
    // The same through a description, which has to be of an object.
    ITypeInfo *t = address_type();
    static const void *vtbl[3 + 3 * TYPES];
    if (!t) return;
    memcpy(vtbl, words_object.vtbl, sizeof vtbl), words_object.vtbl = vtbl;
    for (int way = 0; way < 2; way++) {
        for (int i = 0; i < TYPES; i++) if (simple[i] == VT_CY) vtbl[3 + TYPES + i] = way ? (const void *)a_cy_in_a_place : (const void *)a_cy;
        for (int i = 0; i < TYPES; i++) {
            if (simple[i] != VT_CY) continue;
            VARIANT v = var(VT_EMPTY, NULL);
            DISPPARAMS p = {NULL, NULL, 0, 0};
            HRESULT hr = ITypeInfo_Invoke(t, &words_object, 100 + TYPES + i, DISPATCH_METHOD, &p, &v, NULL, NULL);
            printf("a CY %s, described: %08lx, type %d, %d\n", way ? "in a place" : "as C returns it", HR(hr), V_VT(&v), V_VT(&v) == VT_CY ? (int)V_CY(&v).int64 : 0), fflush(stdout);
        }
    }
}
/// A dispinterface that names an interface beside IDispatch: one of its own library,
/// which derives from either.
static void stands_for(void) {
    ICreateTypeLib2 *l = NULL;
    ITypeLib *standard = NULL;
    ITypeInfo *base[2] = {NULL};
    made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, temp_name(L"minwine stands for.tlb"), &l);
    LoadTypeLibEx(L"stdole2.tlb", REGKIND_NONE, &standard), ITypeLib_GetTypeInfoOfGuid(standard, &IID_IUnknown, &base[0]), ITypeLib_GetTypeInfoOfGuid(standard, &IID_IDispatch, &base[1]);
    for (int i = 0; i < 6; i++) {
        const int derives = i & 1, with_functions = i >= 2, dual = i >= 4;
        ICreateTypeInfo *f = made_type(l, L"For%d", 2 * i, TKIND_INTERFACE), *d = made_type(l, L"Stands%d", 2 * i + 1, TKIND_DISPATCH);
        ICreateTypeInfo_SetTypeFlags(f, TYPEFLAG_FOLEAUTOMATION);
        ICreateTypeInfo_AddImplType(f, 0, to_type(f, base[derives]));
        FUNCDESC m;
        memset(&m, 0, sizeof m), m.memid = 1, m.funckind = FUNC_PUREVIRTUAL, m.invkind = INVOKE_FUNC, m.callconv = CC_STDCALL, m.elemdescFunc.tdesc.vt = VT_HRESULT;
        WCHAR *one_name[] = {L"DoIt"};
        ICreateTypeInfo_AddFuncDesc(f, 0, &m), ICreateTypeInfo_SetFuncAndParamNames(f, 0, one_name, 1);
        printf("%d: the interface %08lx", i, HR(ICreateTypeInfo_LayOut(f)));
        if (dual) printf(", flags %08lx", HR(ICreateTypeInfo_SetTypeFlags(d, TYPEFLAG_FDUAL)));
        printf(", IDispatch %08lx", HR(ICreateTypeInfo_AddImplType(d, 0, to_type(d, base[1]))));
        printf(", the other %08lx", HR(ICreateTypeInfo_AddImplType(d, 1, to_user(d, f))));
        m.funckind = FUNC_DISPATCH, m.elemdescFunc.tdesc.vt = VT_VOID, m.memid = 2;
        if (with_functions) printf(", a function %08lx", HR(ICreateTypeInfo_AddFuncDesc(d, 0, &m)));
        printf(", laid out %08lx\n", HR(ICreateTypeInfo_LayOut(d)));
        ITypeInfo *seen = NULL;
        ICreateTypeInfo_QueryInterface(d, &IID_ITypeInfo, (void **)&seen);
        if (seen) tell_bases(seen);
    }
    printf("saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
}

static const Part ends_parts[] = {{"as-they-are", as_they_are, 0}, {"of-none", of_none, 0}, {"other-types", other_types, 0}, {"by-guid", by_guid, 0}, {"own-width", own_width, 0}, {"other-width", other_width, 0},
                                  {"other-as-other", other_as_other, 0}, {"own-as-other", own_as_other, 0}, {"other-as-it-is", other_as_it_is, 0}, {"bases", bases, 0}, {"versions", versions, 0},
                                  {"by-value", by_value, 0}, {"odd-calls", odd_calls, 0}, {"addresses", addresses, 0}, {"stands-for", stands_for, 0}, {"copies", copies, 0}, {"callees", callees, 0}};
int main(int argc, char **argv) {
    (void)parts, (void)own_parts, (void)own_main, (void)width_parts, (void)field_parts;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(ends_parts, COUNT(ends_parts), argc, argv);
}
