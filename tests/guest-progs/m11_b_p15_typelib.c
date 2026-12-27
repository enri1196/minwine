// level: crt
// link: oleaut32 ole32 uuid
//
// M11, P15 (D1321): a type library is read from a file, and ITypeLib2,
// ITypeInfo2 and ITypeComp say what is in it. The file is ours: its bytes
// come from crates/automation, which checks that they are what it writes.
#include "m11_b_p15_tldump.h"
#include "m11_b_p15_sampler.h"

static ITypeLib *lib;

static ITypeInfo *type(const WCHAR *name) {
    WCHAR buffer[64];
    ITypeInfo *t = NULL;
    MEMBERID id;
    USHORT n = 1;
    wcscpy(buffer, name);
    ITypeLib_FindName(lib, buffer, 0, &t, &id, &n);
    return n ? t : NULL;
}

static void name_of(ITypeInfo *t) {
    BSTR name = NULL;
    if (!t) {
        printf(" none");
        return;
    }
    ITypeInfo_GetDocumentation(t, MEMBERID_NIL, &name, NULL, NULL, NULL);
    printf(" %ls", name);
    SysFreeString(name);
}

static void find(const WCHAR *name, USHORT n) {
    WCHAR buffer[64];
    ITypeInfo *all[8] = {0};
    MEMBERID ids[8] = {0};
    BOOL is = -1;
    wcscpy(buffer, name);
    HRESULT hr = ITypeLib_IsName(lib, buffer, 0, &is);
    printf("is %ls: %lx %d\n", name, (unsigned long)hr, is);
    wcscpy(buffer, name);
    hr = ITypeLib_FindName(lib, buffer, 0, all, ids, &n);
    printf("find %ls: %lx %u", name, (unsigned long)hr, n);
    for (int i = 0; i < n; i++) {
        name_of(all[i]);
        printf(" %lx", (unsigned long)ids[i]);
        ITypeInfo_Release(all[i]);
    }
    printf("\n");
}

static void tie(const char *of, ITypeComp *c, const WCHAR *name, WORD flags) {
    WCHAR buffer[64];
    ITypeInfo *t = NULL;
    DESCKIND kind = 77;
    BINDPTR p;
    p.lpfuncdesc = NULL;
    wcscpy(buffer, name);
    HRESULT hr = ITypeComp_Bind(c, buffer, 0, flags, &t, &kind, &p);
    printf("bind %s %ls %x: %lx %d", of, name, flags, (unsigned long)hr, kind);
    if (SUCCEEDED(hr) && kind != DESCKIND_NONE) {
        name_of(t);
        if (kind == DESCKIND_FUNCDESC) {
            printf(" id %lx invoke %d", (unsigned long)p.lpfuncdesc->memid, p.lpfuncdesc->invkind);
            ITypeInfo_ReleaseFuncDesc(t, p.lpfuncdesc);
        } else if (kind == DESCKIND_VARDESC || kind == DESCKIND_IMPLICITAPPOBJ) {
            printf(" id %lx kind %d", (unsigned long)p.lpvardesc->memid, p.lpvardesc->varkind);
            ITypeInfo_ReleaseVarDesc(t, p.lpvardesc);
        } else ITypeComp_Release(p.lptcomp);
        if (t) ITypeInfo_Release(t);
    }
    printf("\n");
}

static void ids_of(const WCHAR *of, int n, const WCHAR *a, const WCHAR *b, const WCHAR *c) {
    ITypeInfo *t = type(of);
    LPOLESTR names[] = {(LPOLESTR)a, (LPOLESTR)b, (LPOLESTR)c};
    MEMBERID ids[] = {77, 77, 77};
    HRESULT hr = ITypeInfo_GetIDsOfNames(t, names, n, ids);
    printf("ids %ls %ls: %lx", of, a, (unsigned long)hr);
    for (int i = 0; i < n; i++) printf(" %ld", (long)ids[i]);
    printf("\n");
    ITypeInfo_Release(t);
}

static void entries(void) {
    ITypeInfo *t = type(L"Module");
    TYPEATTR *a = NULL;
    ITypeInfo_GetTypeAttr(t, &a);
    for (UINT i = 0; i < a->cFuncs; i++) {
        FUNCDESC *f = NULL;
        BSTR dll = NULL, name = NULL;
        WORD ordinal = 0;
        ITypeInfo_GetFuncDesc(t, i, &f);
        HRESULT hr = ITypeInfo_GetDllEntry(t, f->memid, INVOKE_FUNC, &dll, &name, &ordinal);
        printf("entry %u: %lx %ls %ls %u\n", i, (unsigned long)hr, dll ? dll : L"-", name ? name : L"-", name ? 0 : ordinal);
        SysFreeString(dll);
        SysFreeString(name);
        ITypeInfo_ReleaseFuncDesc(t, f);
    }
    ITypeInfo_ReleaseTypeAttr(t, a);
    ITypeInfo_Release(t);
}

static void wrong(void) {
    ITypeInfo *t = NULL, *calc = type(L"ICalc");
    ITypeInfo2 *t2 = NULL;
    FUNCDESC *f;
    VARDESC *v;
    HREFTYPE h;
    BSTR s;
    UINT n;
    VARIANT x;
    GUID none = {0x12345678, 0, 0, {0}};
#define SHOW(call) printf(#call ": %lx\n", (unsigned long)call)
    SHOW(ITypeLib_GetTypeInfo(lib, 99, &t));
    SHOW(ITypeLib_GetTypeInfo(lib, 0, NULL));
    SHOW(ITypeLib_GetTypeInfoOfGuid(lib, &none, &t));
    SHOW(ITypeInfo_GetFuncDesc(calc, 99, &f));
    SHOW(ITypeInfo_GetVarDesc(calc, 99, &v));
    SHOW(ITypeInfo_GetRefTypeOfImplType(calc, 5, &h));
    SHOW(ITypeInfo_GetNames(calc, 4711, &s, 1, &n));
    SHOW(ITypeInfo_GetDocumentation(calc, 4711, &s, NULL, NULL, NULL));
    SHOW(ITypeInfo_GetDllEntry(calc, 5, INVOKE_FUNC, NULL, NULL, NULL));
    ITypeInfo_QueryInterface(calc, &IID_ITypeInfo2, (void **)&t2);
    VariantInit(&x);
    SHOW(ITypeInfo2_GetCustData(t2, &none, &x));
    printf("no custom data: %d\n", V_VT(&x));
    SHOW(ITypeInfo2_GetFuncIndexOfMemId(t2, 4711, INVOKE_FUNC, &n));
    SHOW(ITypeInfo2_GetVarIndexOfMemId(t2, 4711, &n));
    ITypeInfo2_Release(t2);
    ITypeInfo_Release(calc);
}

static void containing(void) {
    for (UINT i = 0; i < 12; i++) {
        ITypeInfo *t = NULL;
        ITypeLib *of = NULL;
        TYPEKIND kind = -1;
        UINT at = 77;
        ITypeLib_GetTypeInfo(lib, i, &t);
        HRESULT hr = ITypeInfo_GetContainingTypeLib(t, &of, &at);
        ITypeLib_GetTypeInfoType(lib, i, &kind);
        printf("type %u: %lx %s %u kind %d\n", i, (unsigned long)hr, of == lib ? "the same" : "another", at, kind);
        ITypeLib_Release(of);
        ITypeInfo_Release(t);
    }
}

int main(void) {
    WCHAR path[MAX_PATH];
    DWORD n;
    CoInitialize(NULL);
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_b_p15_typelib.tlb");
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(file, SAMPLER, sizeof SAMPLER, &n, NULL);
    CloseHandle(file);
    HRESULT hr = LoadTypeLibEx(path, REGKIND_NONE, &lib);
    printf("load: %lx\n", (unsigned long)hr);
    if (hr) return 1;
    ITypeLib *again = NULL;
    hr = LoadTypeLib(path, &again);
    printf("again: %lx %s\n", (unsigned long)hr, again == lib ? "the same" : "another");
    if (again) ITypeLib_Release(again);
    dump_lib(lib);

    find(L"ICalc", 8);
    find(L"Item", 8);
    find(L"Nothing", 8);
    find(L"Red", 1);

    ITypeComp *c = NULL;
    ITypeLib_GetTypeComp(lib, &c);
    tie("library", c, L"Green", 0);
    tie("library", c, L"Colour", 0);
    tie("library", c, L"Module", 0);
    tie("library", c, L"ByName", 0);
    tie("library", c, L"Words", 0);
    tie("library", c, L"Nothing", 0);
    ITypeComp_Release(c);
    static const WCHAR *const types[] = {L"ICalc", L"IChild", L"Rec", L"Colour", L"DEvents"};
    static const WCHAR *const names[] = {L"Call", L"First", L"Real", L"red", L"OnChange"};
    for (int i = 0; i < 5; i++) {
        ITypeInfo *t = type(types[i]);
        ITypeInfo_GetTypeComp(t, &c);
        tie("type", c, names[i], 0);
        if (i < 2) tie("type", c, names[i], INVOKE_FUNC);
        if (!i) {
            tie("type", c, L"Item", INVOKE_PROPERTYPUT);
            tie("type", c, L"Item", INVOKE_PROPERTYGET);
            tie("type", c, L"Item", INVOKE_FUNC);
        }
        tie("type", c, L"Nothing", 0);
        ITypeComp_Release(c);
        ITypeInfo_Release(t);
    }

    ids_of(L"ICalc", 1, L"Item", NULL, NULL);
    ids_of(L"ICalc", 3, L"CALL", L"text", L"Needed");
    ids_of(L"ICalc", 2, L"Call", L"Unknown", NULL);
    ids_of(L"ICalc", 1, L"Unknown", NULL, NULL);
    ids_of(L"IChild", 2, L"First", L"Place", NULL);
    ids_of(L"IDeep", 1, L"Item", NULL, NULL);
    ids_of(L"DEvents", 1, L"Title", NULL, NULL);
    entries();
    wrong();
    containing();
    ULONG left = ITypeLib_Release(lib);
    printf("left: %lu\n", (unsigned long)left);
    DeleteFileW(path);
    CoUninitialize();
    return 0;
}
