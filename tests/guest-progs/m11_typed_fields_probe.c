// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1493, observation only: what native run D27 left open of oleaut32's type
// libraries: which types a record's field may have for IRecordInfo and what
// GetField says of each, records and names of a library that is loaded for the
// other kind of process or is still being made for another system, whether a
// library that was saved and is there yet is the one that is loaded, the order in
// a field that is an array, and which locale of a registered library is taken. It
// prints names, numbers and answers; its files are in the temporary folder, and
// what it registers for the user is removed.
#define ANOTHER_WIDTHS_PROBE
#include "m11_typed_widths_probe.c"

static HRESULT made_library(SYSKIND system, const WCHAR *file, ICreateTypeLib2 **l) {
    HRESULT hr = CreateTypeLib2(system, file, l);
    if (hr == S_OK) hr = ICreateTypeLib2_SetGuid(*l, &LIBID_Mine);
    if (hr == S_OK) hr = ICreateTypeLib2_SetName(*l, (WCHAR *)L"Fields");
    return hr;
}
static GUID numbered(int n) {
    GUID id = GUID_Sized;
    return id.Data3 = (USHORT)(1000 + n), id;
}
static ICreateTypeInfo *made_type(ICreateTypeLib2 *l, const WCHAR *form, int n, TYPEKIND kind) {
    ICreateTypeInfo *t = NULL;
    WCHAR name[24];
    const GUID id = numbered(n);
    swprintf(name, COUNT(name), form, n);
    HRESULT hr = new_type(l, name, kind, &id, &t);
    if (hr != S_OK) printf("type %d: %08lx\n", n, HR(hr));
    return t;
}

HRESULT WINAPI RegisterTypeLibForUser(ITypeLib *, OLECHAR *, OLECHAR *);
HRESULT WINAPI UnRegisterTypeLibForUser(REFGUID, WORD, WORD, LCID, SYSKIND);

// ------------------------------------------------------------ one field

static const GUID nobody;
static void without_x(ICreateTypeInfo *t) {
    ICreateTypeInfo2 *two_ = NULL;
    ICreateTypeInfo_QueryInterface(t, &IID_ICreateTypeInfo2, (void **)&two_);
    ICreateTypeInfo2_DeleteVarDesc(two_, 1), ICreateTypeInfo_LayOut(t);
    DROP(two_);
}

enum { ENUM = 200, RECORD, UNION, ALIAS_NUMBER, ALIAS_TEXT, ALIAS_FAR, FACE, DISPFACE, CLASS, NO_ID, USERS };
static HREFTYPE to_user(ICreateTypeInfo *from, ICreateTypeInfo *to) {
    ITypeInfo *i = NULL;
    HREFTYPE h = 0;
    ICreateTypeInfo_QueryInterface(to, &IID_ITypeInfo, (void **)&i);
    HRESULT hr = ICreateTypeInfo_AddRefTypeInfo(from, i, &h);
    if (hr != S_OK) printf("a reference: %08lx\n", HR(hr));
    DROP(i);
    return h;
}
static IRecordInfo *asked;
static BYTE *data;
static void gets_it(void) {
    VARIANT v = var(VT_EMPTY, NULL);
    PVOID at = (void *)3;
    HRESULT hr = IRecordInfo_GetField(asked, data, L"x", &v);
    printf("; get %08lx %x", HR(hr), V_VT(&v)), fflush(stdout);
    if (V_VT(&v) & VT_ARRAY && V_ARRAY(&v)) printf(" of %u", SafeArrayGetDim(V_ARRAY(&v)));
    v = var(VT_EMPTY, NULL);
    hr = IRecordInfo_GetFieldNoCopy(asked, data, L"x", &v, &at);
    printf("; as it is %08lx %x %s", HR(hr), V_VT(&v), at == (void *)3 ? "not written" : at ? "somewhere" : "NULL"), fflush(stdout);
}
static void one_field(void) {
    static const VARTYPE leaves[] = {VT_I1, VT_UI1, VT_I2, VT_UI2, VT_I4, VT_UI4, VT_I8, VT_UI8, VT_INT, VT_UINT, VT_R4, VT_R8, VT_CY, VT_DATE, VT_BOOL, VT_ERROR,
                                     VT_HRESULT, VT_DECIMAL, VT_VARIANT, VT_BSTR, VT_UNKNOWN, VT_DISPATCH, VT_LPSTR, VT_LPWSTR, VT_VOID, VT_EMPTY, VT_NULL, VT_FILETIME, VT_CLSID,
                                     VT_INT_PTR, VT_UINT_PTR, ENUM, RECORD, UNION, ALIAS_NUMBER, ALIAS_TEXT, ALIAS_FAR, FACE, DISPFACE, CLASS, NO_ID};
    static const char *const users[] = {"an enum", "a record", "a union", "a name of a number", "a name of a text", "a name of a pointer", "an interface", "a dispinterface", "a class", "a record without a GUID"};
    static const char *const forms[] = {"", "pointer to ", "pointer to a pointer to ", "SAFEARRAY of ", "pointer to a SAFEARRAY of ", "array of 2 ", "SAFEARRAY of pointers to ", "array of 2 pointers to "};
    const WCHAR *file = temp_name(L"minwine fields.tlb");
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *user[USERS - ENUM] = {NULL};
    HRESULT hr = made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    TYPEDESC number = of_vt(VT_I4), text = of_vt(VT_BSTR), far_number = of_vt(VT_PTR);
    far_number.lptdesc = &number;
    static const TYPEKIND kinds[] = {TKIND_ENUM, TKIND_RECORD, TKIND_UNION, TKIND_ALIAS, TKIND_ALIAS, TKIND_ALIAS, TKIND_INTERFACE, TKIND_DISPATCH, TKIND_COCLASS, TKIND_RECORD};
    for (int i = 0; i < USERS - ENUM; i++) {
        ICreateTypeInfo *t = user[i] = made_type(l, L"User%d", i, kinds[i]);
        if (ENUM + i == NO_ID) ICreateTypeInfo_SetGuid(t, &nobody);
        if (kinds[i] == TKIND_RECORD || kinds[i] == TKIND_UNION) add_field(t, 0, L"a", number), add_field(t, 1, L"b", number);
        if (kinds[i] == TKIND_ALIAS) ICreateTypeInfo_SetTypeDescAlias(t, ENUM + i == ALIAS_NUMBER ? &number : ENUM + i == ALIAS_TEXT ? &text : &far_number);
        if (kinds[i] == TKIND_INTERFACE || kinds[i] == TKIND_DISPATCH || kinds[i] == TKIND_COCLASS) continue;
        hr = ICreateTypeInfo_LayOut(t);
        if (hr != S_OK) printf("user %d: %08lx\n", i, HR(hr));
    }
    const int n = (int)(COUNT(leaves) * COUNT(forms));
    static HRESULT added[400], laid[400];
    for (int k = 0; k < n; k++) {
        const VARTYPE leaf = leaves[k % COUNT(leaves)];
        const int form = k / (int)COUNT(leaves);
        ICreateTypeInfo *t = made_type(l, L"R%d", 100 + k, TKIND_RECORD);
        TYPEDESC of = of_vt(leaf), ptr = of_vt(VT_PTR), more = of_vt(VT_PTR), arr = of_vt(VT_SAFEARRAY);
        ARRAYDESC two;
        memset(&two, 0, sizeof two), two.cDims = 1, two.rgbounds[0].cElements = 2;
        if (leaf >= ENUM) of.vt = VT_USERDEFINED, of.hreftype = to_user(t, user[leaf - ENUM]);
        ptr.lptdesc = &of, more.lptdesc = &ptr, arr.lptdesc = &of;
        TYPEDESC is = form == 0 ? of : form == 1 ? ptr : form == 2 ? more : arr;
        if (form == 4) more.lptdesc = &arr, is = more;
        if (form == 5) two.tdescElem = of, is = of_vt(VT_CARRAY), is.lpadesc = &two;
        if (form == 6) arr.lptdesc = &ptr, is = arr;
        if (form == 7) two.tdescElem = ptr, is = of_vt(VT_CARRAY), is.lpadesc = &two;
        hr = add_field(t, 0, L"before", number);
        added[k] = add_field(t, 1, L"x", is);
        if (added[k] == S_OK) hr = add_field(t, 2, L"after", number);
        laid[k] = ICreateTypeInfo_LayOut(t);
        // One that has no layout is not saved, nor is any other then.
        if (laid[k] != S_OK) without_x(t);
        DROP(t);
    }
    hr = ICreateTypeLib2_SaveAllChanges(l);
    printf("saved: %08lx\n", HR(hr));
    ITypeLib *in = load(file);
    if (!in) return;
    for (int k = 0; k < n; k++) {
        const VARTYPE leaf = leaves[k % COUNT(leaves)];
        const int form = k / (int)COUNT(leaves);
        const GUID id = numbered(100 + k);
        if (leaf < ENUM) printf("%s%x: ", forms[form], leaf);
        else printf("%s%s: ", forms[form], users[leaf - ENUM]);
        if (added[k] != S_OK || laid[k] != S_OK) {
            printf("add %08lx, lay out %08lx\n", HR(added[k]), HR(laid[k]));
            continue;
        }
        ITypeInfo *t = type_of(in, &id);
        ULONG size = 0;
        asked = NULL;
        hr = t ? GetRecordInfoFromTypeInfo(t, &asked) : 0xDEAD;
        printf("%08lx", HR(hr));
        if (hr == S_OK) {
            IRecordInfo_GetSize(asked, &size), printf(", %lu bytes", size);
            data = calloc(1, 256), part("(it crashes)", gets_it), fails = 0;
        }
        puts(""), fflush(stdout);
        DROP(t);
    }
}

// ------------------------------------------------------------ libraries of another width

static const WCHAR *small_library(SYSKIND system, const WCHAR *name, ICreateTypeLib2 **out, ITypeInfo *types[4]) {
    const WCHAR *file = temp_name(name);
    ICreateTypeLib2 *l = NULL;
    HRESULT hr = made_library(system, file, &l);
    ICreateTypeInfo *t[4];
    const TYPEDESC number = of_vt(VT_I4), text = of_vt(VT_BSTR), large = of_vt(VT_I8);
    t[0] = made_type(l, L"Plain%d", 1, TKIND_RECORD), add_field(t[0], 0, L"a", number), add_field(t[0], 1, L"b", large);
    t[1] = made_type(l, L"Text%d", 2, TKIND_RECORD), add_field(t[1], 0, L"a", number), add_field(t[1], 1, L"x", text);
    t[2] = made_type(l, L"Face%d", 3, TKIND_INTERFACE), t[3] = made_type(l, L"Disp%d", 4, TKIND_DISPATCH);
    ITypeLib *standard = NULL;
    ITypeInfo *base = NULL;
    HREFTYPE h = 0;
    LoadTypeLibEx(L"stdole2.tlb", REGKIND_NONE, &standard);
    ITypeLib_GetTypeInfoOfGuid(standard, &IID_IDispatch, &base);
    hr = ICreateTypeInfo_AddRefTypeInfo(t[2], base, &h);
    if (hr == S_OK) hr = ICreateTypeInfo_AddImplType(t[2], 0, h);
    FUNCDESC f;
    memset(&f, 0, sizeof f), f.memid = 1, f.funckind = FUNC_PUREVIRTUAL, f.invkind = INVOKE_FUNC, f.callconv = CC_STDCALL, f.elemdescFunc.tdesc.vt = VT_HRESULT;
    if (hr == S_OK) hr = ICreateTypeInfo_AddFuncDesc(t[2], 0, &f);
    f.funckind = FUNC_DISPATCH, f.elemdescFunc.tdesc.vt = VT_VOID;
    if (hr == S_OK) hr = ICreateTypeInfo_AddFuncDesc(t[3], 0, &f);
    WCHAR *one[] = {L"DoIt"};
    ICreateTypeInfo_SetFuncAndParamNames(t[2], 0, one, 1), ICreateTypeInfo_SetFuncAndParamNames(t[3], 0, one, 1);
    for (int i = 0; i < 4; i++) {
        const HRESULT laid = ICreateTypeInfo_LayOut(t[i]);
        if (laid != S_OK) hr = laid;
        if (types) ICreateTypeInfo_QueryInterface(t[i], &IID_ITypeInfo, (void **)&types[i]);
        DROP(t[i]);
    }
    DROP(base);
    DROP(standard);
    printf("a library of system %d: %08lx\n", system, HR(hr));
    if (out) *out = l;
    else printf("  saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l))), printf("  its maker goes: %lu\n", ICreateTypeLib2_Release(l));
    return file;
}
static ITypeInfo *described_type;
static void describe_it(void) {
    describes(described_type);
    IRecordInfo *r = NULL;
    if (GetRecordInfoFromTypeInfo(described_type, &r) == S_OK) {
        VARIANT v = var(VT_EMPTY, NULL);
        BYTE b[64] = {0};
        *(int *)b = 5;
        printf("    a field: %08lx", HR(IRecordInfo_GetField(r, b, L"a", &v))), printf(" %x %ld\n", V_VT(&v), V_I4(&v));
        b[4] = 6, b[8] = 7, v = var(VT_EMPTY, NULL);
        printf("    another: %08lx", HR(IRecordInfo_GetField(r, b, L"b", &v))), printf(" %x %lld\n", V_VT(&v), V_I8(&v));
    }
}
static void with_bases(ITypeInfo *t) {
    HREFTYPE h = 0;
    ITypeInfo *b = NULL;
    ITypeLib *in = NULL;
    TYPEATTR *a = NULL;
    described_type = t, part("(it crashes)", describe_it), fails = 0;
    ITypeInfo_GetTypeAttr(t, &a);
    if (a->typekind != TKIND_INTERFACE && a->typekind != TKIND_DISPATCH) return;
    HRESULT hr = ITypeInfo_GetRefTypeOfImplType(t, 0, &h);
    if (hr == S_OK) hr = ITypeInfo_GetRefTypeInfo(t, h, &b);
    printf("    its base: %08lx\n", HR(hr));
    if (hr != S_OK) return;
    printf("  "), describes(b);
    UINT at = 0;
    hr = ITypeInfo_GetContainingTypeLib(b, &in, &at);
    static const int flags[] = {0, 0x20, 0x40, 0x60};
    printf("    its library: %08lx, the same as stdole2.tlb with", HR(hr));
    for (size_t i = 0; i < COUNT(flags); i++) {
        ITypeLib *s = NULL;
        LoadTypeLibEx(L"stdole2.tlb", (REGKIND)(REGKIND_NONE | flags[i]), &s);
        if (s == in) printf(" %x", flags[i]);
    }
    puts(""), fflush(stdout);
}
static void seen_from_afar(void) {
    static const int flags[] = {0, 0x20, 0x40, 0x60};
    for (SYSKIND s = SYS_WIN32; s <= SYS_WIN64; s = (SYSKIND)(s + 2)) {
        const WCHAR *file = small_library(s, s == SYS_WIN32 ? L"minwine small 32.tlb" : L"minwine small 64.tlb", NULL, NULL);
        for (size_t i = 0; i < COUNT(flags); i++) {
            ITypeLib *l = NULL;
            printf("with %x: %08lx\n", flags[i], HR(LoadTypeLibEx(file, (REGKIND)(REGKIND_NONE | flags[i]), &l)));
            for (int n = 1; l && n < 5; n++) {
                const GUID id = numbered(n);
                ITypeInfo *t = type_of(l, &id);
                if (t) with_bases(t);
            }
        }
    }
}
/// Not saved: what its maker says of itself.
static void being_made(void) {
    for (int s = SYS_WIN16; s <= SYS_WIN64; s++) {
        ICreateTypeLib2 *l = NULL;
        ITypeLib *as = NULL;
        ITypeInfo *types[4] = {NULL};
        TLIBATTR *a = NULL;
        small_library((SYSKIND)s, L"minwine being made.tlb", &l, types);
        ICreateTypeLib2_QueryInterface(l, &IID_ITypeLib, (void **)&as);
        ITypeLib_GetLibAttr(as, &a), printf("  system %d, flags %x\n", a->syskind, a->wLibFlags);
        for (int i = 0; i < 4; i++) if (types[i]) with_bases(types[i]);
    }
}
/// Whether what was saved and what is loaded are one, while the maker is there and
/// when it is gone.
static void same_library(void) {
    static const int flags[] = {0, 0x20, 0x40, 0x60};
    const SYSKIND here = sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32;
    ICreateTypeLib2 *l = NULL;
    ITypeLib *as = NULL, *in = NULL;
    TLIBATTR *a = NULL;
    const WCHAR *file = small_library(here, L"minwine same.tlb", &l, NULL), *copy = temp_name(L"minwine same copy.tlb");
    ICreateTypeLib2_QueryInterface(l, &IID_ITypeLib, (void **)&as);
    ITypeLib_GetLibAttr(as, &a), printf("before it is saved: flags %x\n", a->wLibFlags);
    printf("saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
    ITypeLib_GetLibAttr(as, &a), printf("after: flags %x\n", a->wLibFlags);
    CopyFileW(file, copy, FALSE);
    for (int gone = 0; gone < 2; gone++) {
        for (size_t i = 0; i < COUNT(flags); i++)
            for (int k = 0; k < 2; k++) {
                HRESULT hr = LoadTypeLibEx(k ? copy : file, (REGKIND)(REGKIND_NONE | flags[i]), &in);
                printf("%s, %s with %x: %08lx", gone ? "the maker is gone" : "the maker is there", k ? "a copy" : "the file", flags[i], HR(hr));
                if (hr != S_OK) { puts(""); continue; }
                ITypeLib_GetLibAttr(in, &a), printf(", flags %x, the maker's %d", a->wLibFlags, !gone && in == as);
                ITypeLib_ReleaseTLibAttr(in, a);
                ICreateTypeLib2 *c = NULL;
                printf(", can be changed %d", ITypeLib_QueryInterface(in, &IID_ICreateTypeLib2, (void **)&c) == S_OK);
                DROP(c);
                printf(", %lu references are left\n", ITypeLib_Release(in)), fflush(stdout);
            }
        if (gone) break;
        ITypeLib_GetLibAttr(as, &a), ITypeLib_ReleaseTLibAttr(as, a);
        // The first two were not given back; nor is what they are asked for.
        printf("the maker goes: %lu,", ITypeLib_Release(as)), printf(" %lu\n", ICreateTypeLib2_Release(l));
    }
}

// ------------------------------------------------------------ an array, and locales

static void as_an_array(void) {
    const WCHAR *file = temp_name(L"minwine grid.tlb");
    ICreateTypeLib2 *l = NULL;
    made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    ICreateTypeInfo *t = made_type(l, L"Grid%d", 1, TKIND_RECORD);
    struct { ARRAYDESC a; SAFEARRAYBOUND more[2]; } d;
    memset(&d, 0, sizeof d);
    d.a.tdescElem.vt = VT_I4, d.a.cDims = 3;
    SAFEARRAYBOUND *b = d.a.rgbounds;
    b[0] = (SAFEARRAYBOUND){2, 0}, b[1] = (SAFEARRAYBOUND){3, 5}, b[2] = (SAFEARRAYBOUND){4, -1};
    TYPEDESC is = of_vt(VT_CARRAY);
    is.lpadesc = &d.a;
    printf("add: %08lx", HR(add_field(t, 0, L"x", is))), printf(", lay out: %08lx\n", HR(ICreateTypeInfo_LayOut(t)));
    DROP(t);
    printf("save: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
    const GUID id = numbered(1);
    IRecordInfo *r = NULL;
    printf("describe: %08lx\n", HR(GetRecordInfoFromTypeInfo(type_of(load(file), &id), &r)));
    int data_[24], *at = NULL;
    for (int i = 0; i < 24; i++) data_[i] = i;
    VARIANT v = var(VT_EMPTY, NULL);
    HRESULT hr = IRecordInfo_GetField(r, data_, L"x", &v);
    printf("get: %08lx %x\n", HR(hr), V_VT(&v));
    if (hr != S_OK) return;
    SAFEARRAY *a = V_ARRAY(&v);
    const UINT dims = SafeArrayGetDim(a);
    for (UINT i = 1; i <= dims; i++) {
        LONG low = 0, high = 0;
        SafeArrayGetLBound(a, i, &low), SafeArrayGetUBound(a, i, &high), printf("dimension %u: %ld to %ld\n", i, low, high);
    }
    SafeArrayAccessData(a, (void **)&at);
    for (int i = 0; i < 24; i++) printf(" %d", at[i]);
    puts("");
    SafeArrayUnaccessData(a);
}
static void locales(void) {
    static const LCID has[] = {0x410, 0x810, 0x0C, 0};
    static const LCID asks[] = {0, 0x9, 0x10, 0x410, 0x810, 0x1410, 0x40C, 0x80C, 0xC, 0x409, 0x400, 0x800};
    const WCHAR *files[COUNT(has)];
    ITypeLib *libs[COUNT(has)];
    for (size_t i = 0; i < COUNT(has); i++) {
        ICreateTypeLib2 *l = NULL;
        WCHAR name[40];
        swprintf(name, COUNT(name), L"minwine locale %x.tlb", (unsigned)has[i]);
        files[i] = temp_name(name);
        made_library(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, files[i], &l);
        ICreateTypeLib2_SetVersion(l, 7, 3), ICreateTypeLib2_SetLcid(l, has[i]);
        HRESULT hr = ICreateTypeLib2_SaveAllChanges(l);
        DROP(l);
        printf("locale %lx: %08lx\n", has[i], HR(hr)), libs[i] = load(files[i]);
    }
    // With the first of them, with the first two, and so on.
    for (size_t n = 0; n < COUNT(has); n++) {
        printf("and %lx: %08lx\n", has[n], HR(RegisterTypeLibForUser(libs[n], (WCHAR *)files[n], NULL)));
        for (size_t i = 0; i < COUNT(asks); i++) {
            ITypeLib *l = NULL;
            BSTR path = NULL;
            HRESULT hr = LoadRegTypeLib(&LIBID_Mine, 7, 3, asks[i], &l);
            TLIBATTR *a = NULL;
            printf("  %lx: %08lx", asks[i], HR(hr));
            if (hr == S_OK) ITypeLib_GetLibAttr(l, &a), printf(" of %lx", a->lcid);
            hr = QueryPathOfRegTypeLib(&LIBID_Mine, 7, 3, asks[i], &path);
            const WCHAR *file = path ? wcsrchr(path, L'\\') : NULL;
            printf(", path %08lx %ls\n", HR(hr), file ? file + 1 : L""), fflush(stdout);
        }
    }
    // Versions: a smaller, a larger and another first number.
    static const WORD versions[][2] = {{7, 0}, {7, 2}, {7, 4}, {8, 0}, {6, 0}, {0xFFFF, 0xFFFF}, {7, 0xFFFF}};
    for (size_t i = 0; i < COUNT(versions); i++) {
        ITypeLib *l = NULL;
        printf("version %x.%x: %08lx\n", versions[i][0], versions[i][1], HR(LoadRegTypeLib(&LIBID_Mine, versions[i][0], versions[i][1], 0, &l)));
    }
    for (size_t n = 0; n < COUNT(has); n++) printf("without %lx: %08lx\n", has[n], HR(UnRegisterTypeLibForUser(&LIBID_Mine, 7, 3, has[n], sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32)));
}

static const Part field_parts[] = {{"one-field", one_field, 0}, {"seen-from-afar", seen_from_afar, 0}, {"being-made", being_made, 0}, {"same-library", same_library, 0},
                                   {"as-an-array", as_an_array, 0}, {"locales", locales, 0}, {"odd-puts", odd_puts, 0}};
#ifndef ANOTHER_FIELDS_PROBE
int main(int argc, char **argv) {
    (void)parts, (void)own_parts, (void)own_main, (void)width_parts;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(field_parts, COUNT(field_parts), argc, argv);
}
#endif
