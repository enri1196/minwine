// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1493, observation only: what native run D26 left open of oleaut32's type
// libraries: the sizes and offsets that a library has when it is loaded for the
// other kind of process, which names of files can be saved and loaded, what
// PutFieldNoCopy does with references and with a pointer's field, what Invoke
// leaves in the result when it does not get to the method, and what combase does
// with a record that lacks its description or its value (D1494). It prints names,
// numbers and answers; its files are in the temporary folder.
#define ANOTHER_RECORDS_PROBE
#include "m11_typed_records_probe.c"

// ------------------------------------------------------------ the other width

DEFINE_GUID(GUID_Alias, 0x5a1c0def, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Sized, 0x5a1c0df0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Face, 0x5a1c0df1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
/// Records of all kinds of fields, and an interface with a vtable.
static const WCHAR *sized_library(SYSKIND system, const WCHAR *file_name) {
    const WCHAR *file = temp_name(file_name);
    static const VARTYPE fields[] = {VT_I2, VT_BSTR, VT_UI1, VT_VARIANT, VT_I2, VT_I8, VT_UI1, VT_DECIMAL, VT_DATE, VT_UI1, VT_INT, VT_CY, VT_BOOL, VT_DISPATCH};
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *t = NULL, *face = NULL;
    TYPEDESC far_long = of_vt(VT_PTR), number = of_vt(VT_I4);
    far_long.lptdesc = &number;
    HRESULT hr = CreateTypeLib2(system, file, &l);
    for (int pack = 0; pack < 3 && hr == S_OK; pack++) {
        GUID id = GUID_Sized;
        WCHAR n[16];
        id.Data2 = (USHORT)(100 + pack), swprintf(n, COUNT(n), L"Sized%d", pack);
        hr = new_type(l, n, TKIND_RECORD, &id, &t);
        if (hr == S_OK) hr = ICreateTypeInfo_SetAlignment(t, (WORD)(2 << pack));
        for (UINT i = 0; i < COUNT(fields) && hr == S_OK; i++) swprintf(n, COUNT(n), L"f%u", i), hr = add_field(t, i, n, of_vt(fields[i]));
        if (hr == S_OK) hr = add_field(t, COUNT(fields), L"far", far_long);
        if (hr == S_OK) hr = ICreateTypeInfo_LayOut(t);
    }
    if (hr == S_OK) hr = new_type(l, L"Alias", TKIND_ALIAS, &GUID_Alias, &t);
    if (hr == S_OK) hr = ICreateTypeInfo_SetTypeDescAlias(t, &far_long);
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(t);
    if (hr == S_OK) hr = new_type(l, L"Face", TKIND_INTERFACE, &GUID_Face, &face);
    for (int i = 0; i < 5 && hr == S_OK; i++) {
        ELEMDESC param[3];
        FUNCDESC f;
        static WCHAR names[5][4] = {L"A", L"B", L"C", L"D", L"E"}, args[3][4] = {L"x", L"y", L"z"};
        LPOLESTR all[4] = {names[i], args[0], args[1], args[2]};
        memset(&f, 0, sizeof f), memset(param, 0, sizeof param);
        param[0].tdesc.vt = VT_I2, param[1].tdesc.vt = VT_VARIANT, param[2].tdesc = far_long;
        f.memid = 1 + i, f.funckind = FUNC_PUREVIRTUAL, f.invkind = INVOKE_FUNC, f.callconv = CC_STDCALL, f.cParams = 3, f.lprgelemdescParam = param;
        f.elemdescFunc.tdesc.vt = VT_HRESULT;
        hr = ICreateTypeInfo_AddFuncDesc(face, i, &f);
        if (hr == S_OK) hr = ICreateTypeInfo_SetFuncAndParamNames(face, i, all, 4);
    }
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(face);
    if (hr == S_OK) hr = ICreateTypeLib2_SaveAllChanges(l);
    printf("a library of system %d: %08lx\n", system, HR(hr));
    DROP(l);
    return file;
}
static void describes(ITypeInfo *t) {
    TYPEATTR *a = NULL;
    BSTR n = NULL;
    IRecordInfo *r = NULL;
    ITypeInfo_GetDocumentation(t, -1, &n, NULL, NULL, NULL);
    if (ITypeInfo_GetTypeAttr(t, &a) != S_OK) return (void)puts("  no attributes");
    printf("  %ls: kind %d, size %lu, alignment %d, vtable %d", n, a->typekind, a->cbSizeInstance, a->cbAlignment, a->cbSizeVft);
    if (a->cVars) printf(", fields at");
    for (UINT i = 0; i < a->cVars; i++) {
        VARDESC *d = NULL;
        if (ITypeInfo_GetVarDesc(t, i, &d) == S_OK) printf(" %lu", d->oInst), ITypeInfo_ReleaseVarDesc(t, d);
    }
    if (a->cFuncs) printf(", functions at");
    for (UINT i = 0; i < a->cFuncs; i++) {
        FUNCDESC *f = NULL;
        if (ITypeInfo_GetFuncDesc(t, i, &f) == S_OK) printf(" %d", f->oVft), ITypeInfo_ReleaseFuncDesc(t, f);
    }
    if (a->typekind == TKIND_RECORD) {
        ULONG size = 0;
        HRESULT hr = GetRecordInfoFromTypeInfo(t, &r);
        if (hr == S_OK) IRecordInfo_GetSize(r, &size);
        printf(", described: %08lx, %lu bytes", HR(hr), size);
    }
    puts(""), ITypeInfo_ReleaseTypeAttr(t, a), SysFreeString(n), fflush(stdout);
}
static void other_widths(void) {
    static const int flags[] = {0, 0x20, 0x40, 0x60, 0x20, 0x40, 0x60, 0};
    static const SYSKIND systems[] = {SYS_WIN32, SYS_WIN64, SYS_WIN16};
    for (size_t s = 0; s < COUNT(systems); s++) {
        ITypeLib *all[COUNT(flags)];
        const WCHAR *file = sized_library(systems[s], s == 0 ? L"minwine sized 32.tlb" : s == 1 ? L"minwine sized 64.tlb" : L"minwine sized 16.tlb");
        for (size_t i = 0; i < COUNT(flags); i++) {
            TLIBATTR *a = NULL;
            all[i] = NULL;
            HRESULT hr = LoadTypeLibEx(file, (REGKIND)(REGKIND_NONE | flags[i]), &all[i]);
            printf("with %x: %08lx", flags[i], HR(hr));
            if (!all[i]) { puts(""); continue; }
            ITypeLib_GetLibAttr(all[i], &a), printf(", system %d, flags %x, same as", a->syskind, a->wLibFlags);
            for (size_t k = 0; k < i; k++) if (all[k] == all[i]) printf(" %zu", k);
            puts("");
            if (i < 4) for (UINT k = 0; k < ITypeLib_GetTypeInfoCount(all[i]); k++) {
                ITypeInfo *t = NULL;
                if (ITypeLib_GetTypeInfo(all[i], k, &t) == S_OK) describes(t), ITypeInfo_Release(t);
            }
        }
    }
    // The standard library, and one by its number in a DLL.
    static const WCHAR *const names[] = {L"stdole2.tlb", L"stdole32.tlb"};
    for (size_t k = 0; k < COUNT(names); k++)
        for (size_t i = 0; i < 4; i++) {
            ITypeLib *l = NULL;
            TLIBATTR *a = NULL;
            ITypeInfo *t = NULL;
            HRESULT hr = LoadTypeLibEx(names[k], (REGKIND)(REGKIND_NONE | flags[i]), &l);
            printf("%ls with %x: %08lx", names[k], flags[i], HR(hr));
            if (l) ITypeLib_GetLibAttr(l, &a), printf(", system %d\n", a->syskind);
            else puts("");
            if (l && ITypeLib_GetTypeInfoOfGuid(l, &IID_IDispatch, &t) == S_OK) describes(t);
            if (l && ITypeLib_GetTypeInfoOfGuid(l, &IID_IUnknown, &t) == S_OK) describes(t);
        }
    // Registered and default, with a flag.
    const WCHAR *file = temp_name(L"minwine sized 64.tlb");
    for (size_t i = 1; i < 4; i++) {
        ITypeLib *l = NULL;
        printf("default with %x: %08lx\n", flags[i], HR(LoadTypeLibEx(file, (REGKIND)(REGKIND_DEFAULT | flags[i]), &l)));
    }
    ITypeLib *l = (ITypeLib *)16;
    printf("no such file with 20: %08lx %s\n", HR(LoadTypeLibEx(L"C:\\no such file.tlb", (REGKIND)0x22, &l)), !l ? "NULL" : l == (ITypeLib *)16 ? "as it was" : "there");
}

// ------------------------------------------------------------ names of files

static void file_names(void) {
    static const WCHAR *const all[] = {L"minwine n plain.tlb", L"minwine n \x00E9.tlb", L"minwine n \x03A9.tlb", L"minwine n \xFF21.tlb", L"minwine n \x65E5.tlb", L"minwine n \x0141.tlb"};
    printf("code page %u\n", GetACP());
    for (size_t i = 0; i < COUNT(all); i++) {
        const WCHAR *file = temp_name(all[i]);
        WCHAR pattern[MAX_PATH];
        ICreateTypeLib2 *l = new_library(file, L"Named", NULL);
        printf("%zu: saved %08lx", i, HR(ICreateTypeLib2_SaveAllChanges(l)));
        DROP(l);
        printf(", the file is there %d", GetFileAttributesW(file) != INVALID_FILE_ATTRIBUTES);
        ITypeLib *a = NULL, *b = NULL;
        printf(", loads %08lx", HR(LoadTypeLibEx(file, REGKIND_NONE, &a)));
        // The same bytes under a plain name.
        const WCHAR *plain = temp_name(L"minwine n copy.tlb");
        CopyFileW(file, plain, FALSE), printf(", a copy of it %08lx\n", HR(LoadTypeLibEx(plain, REGKIND_NONE, &b)));
        DROP(a);
        DROP(b);
        DeleteFileW(plain), DeleteFileW(file);
        // A good file under that name.
        const WCHAR *good = save_library(L"minwine good.tlb");
        CopyFileW(good, file, FALSE);
        printf("  a good file of that name: %08lx\n", HR(LoadTypeLibEx(file, REGKIND_NONE, &a)));
        DROP(a);
        DeleteFileW(file), DeleteFileW(good);
        wcscpy(pattern, temp_name(L"minwine n *"));
        WIN32_FIND_DATAW d;
        HANDLE f = FindFirstFileW(pattern, &d);
        if (f != INVALID_HANDLE_VALUE) {
            do {
                printf("  left:");
                for (const WCHAR *c = d.cFileName; *c; c++) printf(" %x", *c);
                puts(""), DeleteFileW(temp_name(d.cFileName));
            } while (FindNextFileW(f, &d));
            FindClose(f);
        }
        fflush(stdout);
    }
}

// ------------------------------------------------------------ fields

typedef struct { const char *what; VARTYPE t; const void *at; } Given;
static void odd_puts(void) {
    IRecordInfo *r = NULL;
    static LONG n = 42;
    static VARIANT there;
    static IDispatch *object = (IDispatch *)&valued;
    static VARIANT *to_there = &there;
    there = var(VT_I4, (void *)43);
    SAFEARRAY *a = SafeArrayCreateVector(VT_DISPATCH, 0, 1), *numbers = SafeArrayCreateVector(VT_I4, 0, 1);
    const Given far_ones[] = {{"a VARIANT by reference", VT_BYREF | VT_VARIANT, &there}, {"a number", VT_I4, (void *)5}, {"a number by reference", VT_BYREF | VT_I4, &n},
                              {"nothing", VT_EMPTY, NULL}, {"an address", sizeof(void *) == 8 ? VT_I8 : VT_I4, &there}, {"a pointer by reference", VT_BYREF | (sizeof(void *) == 8 ? VT_I8 : VT_I4), &to_there}};
    const Given objects_ones[] = {{"an array of objects", VT_ARRAY | VT_DISPATCH, a}, {"an array of numbers", VT_ARRAY | VT_I4, numbers}, {"an array by reference", VT_ARRAY | VT_BYREF | VT_DISPATCH, &a},
                                  {"an object", VT_DISPATCH, &valued}, {"nothing", VT_EMPTY, NULL}};
    const Given n_ones[] = {{"a number", VT_I4, (void *)5}, {"a number by reference", VT_BYREF | VT_I4, &n}, {"a VARIANT by reference", VT_BYREF | VT_VARIANT, &there},
                            {"a short", VT_I2, (void *)5}, {"a text", VT_BSTR, SysAllocString(L"6")}, {"an object by reference", VT_BYREF | VT_DISPATCH, &object}, {"an UINT", VT_UI4, (void *)5}, {"an INT", VT_INT, (void *)5}};
    const struct { const WCHAR *name; const Given *all; size_t n; } fields[] = {{L"far_one", far_ones, COUNT(far_ones)}, {L"objects", objects_ones, COUNT(objects_ones)}, {L"n", n_ones, COUNT(n_ones)}};
    printf("described: %08lx\n", HR(GetRecordInfoFromTypeInfo(type_of(odd_library(), &GUID_Odd), &r)));
    for (size_t f = 0; f < COUNT(fields); f++)
        for (size_t i = 0; i < fields[f].n; i++)
            for (int how = 0; how < 4; how++) {
                const Given *g = &fields[f].all[i];
                Odd odd = {NULL, NULL, 7};
                VARIANT v = var(g->t, g->at);
                const ULONG flag = how & 2 ? INVOKE_PROPERTYPUTREF : INVOKE_PROPERTYPUT;
                HRESULT hr = how & 1 ? IRecordInfo_PutFieldNoCopy(r, flag, &odd, fields[f].name, &v) : IRecordInfo_PutField(r, flag, &odd, fields[f].name, &v);
                printf("%ls, %s, %s%s: %08lx, now %s, %s, %ld; the VARIANT %s\n", fields[f].name, g->what, how & 2 ? "by reference" : "a value", how & 1 ? ", itself" : "", HR(hr),
                       !odd.far_one ? "NULL" : odd.far_one == &there ? "that address" : "something", !odd.objects ? "NULL" : odd.objects == a ? "that array" : odd.objects == numbers ? "that of numbers" : "another array",
                       odd.n, v.vt == g->t && v.byref == g->at ? "as it was" : "another");
                fflush(stdout);
            }
}
static void typed_references(void) {
    static LONG n = 42;
    static BSTR text;
    static IUnknown *object = UNK(two);
    static VARIANT in;
    text = SysAllocString(L"far"), in = var(VT_BSTR, text);
    const Given texts[] = {{"a text by reference", VT_BYREF | VT_BSTR, &text}, {"a VARIANT by reference", VT_BYREF | VT_VARIANT, &in}, {"a number by reference", VT_BYREF | VT_I4, &n}};
    const Given things[] = {{"an object by reference", VT_BYREF | VT_UNKNOWN, &object}, {"a number by reference", VT_BYREF | VT_I4, &n}};
    for (int f = 0; f < 2; f++)
        for (size_t i = 0; i < (f ? COUNT(things) : COUNT(texts)); i++)
            for (int how = 0; how < 2; how++) {
                const Given *g = f ? &things[i] : &texts[i];
                open_record();
                VARIANT v = var(g->t, g->at);
                two.count = 1;
                HRESULT hr = how ? IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, f ? L"object" : L"text", &v) : IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, f ? L"object" : L"text", &v);
                printf("%s%s: %08lx, text %s, object %s, %ld references\n", g->what, how ? ", itself" : "", HR(hr), !mixed->text ? "NULL" : mixed->text == text ? "that one" : "another", which(mixed->object), two.count);
                fflush(stdout);
            }
}

// ------------------------------------------------------------ Invoke

static HRESULT STDMETHODCALLTYPE gives_one(void *o UNUSED, BSTR *p) { return *p = SysAllocString(L"given"), fail_answer; }
static const void *const given_vtbl[] = {obj_qi, obj_addref, obj_release, gives_one};
static void other_errors(void) {
    ITypeInfo *t = type_of(odd_library(), &GUID_Fails);
    Obj object = {given_vtbl, "gives", 1, NULL};
    VARIANT args[2] = {var(VT_I4, (void *)1), var(VT_I4, (void *)2)};
    DISPID named = 77;
    DISPPARAMS none = {NULL, NULL, 0, 0}, many = {args, NULL, 2, 0}, one_named = {args, &named, 1, 1};
    const struct { const char *what; MEMBERID id; WORD flags; DISPPARAMS *p; HRESULT answer; } all[] = {
        {"no such member", 99, DISPATCH_METHOD, &none, S_OK}, {"too many arguments", 4, DISPATCH_METHOD, &many, S_OK}, {"a name it has not", 4, DISPATCH_METHOD, &one_named, S_OK},
        {"a property", 4, DISPATCH_PROPERTYPUT, &none, S_OK}, {"a property got", 4, DISPATCH_PROPERTYGET, &none, S_OK}, {"it answers S_FALSE", 4, DISPATCH_METHOD, &none, S_FALSE}, {"it fails", 4, DISPATCH_METHOD, &none, E_ACCESSDENIED},
        {"its own error", 4, DISPATCH_METHOD, &none, DISP_E_TYPEMISMATCH}};
    for (size_t i = 0; i < COUNT(all); i++)
        for (int has = 0; has < 2; has++) {
            VARIANT v = var(VT_I4, (void *)43);
            EXCEPINFO e;
            UINT wrong = 77;
            memset(&e, 0xCC, sizeof e), fail_answer = all[i].answer;
            HRESULT hr = ITypeInfo_Invoke(t, &object, all[i].id, all[i].flags, all[i].p, &v, has ? &e : NULL, has ? &wrong : NULL);
            printf("%s%s: %08lx, the result %x, argument %u", all[i].what, has ? ", with places" : "", HR(hr), v.vt, wrong);
            if (has) printf(", code %x, scode %08lx", e.wCode, HR(e.scode));
            puts(""), fflush(stdout);
        }
}

/// A PROPVARIANT with a record, whose description or value is missing (D1494).
static void bare_records(void) {
    // The likeliest crash comes last.
    for (int about = 1; about >= 0; about--)
        for (int value = 1; value >= 0; value--) {
            PROPVARIANT v, d;
            memset(&v, 0, sizeof v), memset(&d, 0xCC, sizeof d);
            // "info" counts, and copies and clears an `Inner`.
            Inner *r = CoTaskMemAlloc(sizeof *r);
            *r = (Inner){5, NULL};
            v.vt = VT_RECORD, v.pszVal = value ? (char *)r : NULL, ((void **)&v.pszVal)[1] = about ? &info : NULL;
            info.count = 1;
            printf("%s, %s", value ? "a value" : "no value", about ? "a description" : "no description"), fflush(stdout);
            HRESULT hr = PropVariantCopy(&d, &v);
            printf(": copy %08lx, type %x, value %s, %ld references", HR(hr), d.vt, !d.pszVal ? "NULL" : d.pszVal == v.pszVal ? "the same" : "another", info.count);
            if (hr == S_OK) PropVariantClear(&d);
            const int before = heap_blocks();
            hr = PropVariantClear(&v);
            const int after = heap_blocks();
            printf("; clear %08lx, type %x, %d blocks fewer, %ld references\n", HR(hr), v.vt, before - after, info.count), fflush(stdout);
        }
}

static const Part width_parts[] = {{"other-widths", other_widths, 0}, {"file-names", file_names, 0}, {"odd-puts", odd_puts, 0}, {"typed-references", typed_references, 0}, {"other-errors", other_errors, 0}, {"bare-records", bare_records, 0}};
int main(int argc, char **argv) {
    (void)parts, (void)own_parts, (void)own_main;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(width_parts, COUNT(width_parts), argc, argv);
}
