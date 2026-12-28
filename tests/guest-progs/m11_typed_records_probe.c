// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1493, observation only: what m11_typed_typelib.c infers of oleaut32's type
// libraries and record descriptions: the order in which a field's old and new
// values are released and kept, a record whose array is locked, a VARIANT that is
// a reference, a method that fails after it filled its result, the default
// property of a field, one library for a file that was replaced, a constant
// without a text. The parts of that test which Windows does not pass run here
// too, for what Windows does instead. It prints names, numbers and answers; its
// files are in the temporary folder.
#define main own_main
#define parts own_parts
#include "m11_typed_typelib.c"
#undef main
#undef parts

#define HR(call) ((unsigned long)(call))
static void line(const char *what, HRESULT hr) {
    printf("%s: %08lx, calls: %s\n", what, HR(hr), *calls ? calls : "none");
    *calls = 0;
    fflush(stdout);
}
static const char *which(IUnknown *u) { return !u ? "none" : u == UNK(one) ? "one" : u == UNK(two) ? "two" : "another"; }
/// What the record holds.
static void holds(const char *what) {
    printf("  %s: object %s, v of type %x, text %s, array %s, inner %d %s\n", what, which(mixed->object), mixed->v.vt, mixed->text ? "there" : "NULL",
           mixed->array ? "there" : "NULL", mixed->inner.n, which(mixed->inner.object));
    fflush(stdout);
}
static void tells(void) {
    char b[60];
    snprintf(b, sizeof b, "(the field: %s)", which(mixed->object)), said(b);
}

// ------------------------------------------------------------ fields

static void get_occupied(void) {
    open_record();
    VARIANT v = var(VT_UNKNOWN, &one);
    mixed->object = UNK(two);
    line("get into one that has an object", IRecordInfo_GetField(mixed_info, mixed, L"object", &v));
    printf("  it has %s\n", which(v.punkVal));
    v = var(VT_UNKNOWN, &one);
    line("get no such field", IRecordInfo_GetField(mixed_info, mixed, L"nothing", &v));
    printf("  type %x, %s\n", v.vt, which(v.punkVal));
    v = var(VT_UNKNOWN, &one);
    line("get a NULL text", IRecordInfo_GetField(mixed_info, mixed, L"text", &v));
    printf("  type %x, %s\n", v.vt, v.punkVal ? "there" : "NULL");
    void *array = nowhere;
    v = var(VT_UNKNOWN, &one);
    line("get without a copy", IRecordInfo_GetFieldNoCopy(mixed_info, mixed, L"object", &v, &array));
    printf("  type %x, the field itself: %d, array %s\n", v.vt, v.byref == &mixed->object, !array ? "NULL" : array == nowhere ? "as it was" : "there");
}
static void put_flags(void) {
    static const ULONG flags[] = {INVOKE_PROPERTYPUT, INVOKE_PROPERTYPUTREF, 0, INVOKE_FUNC, INVOKE_PROPERTYPUT | INVOKE_PROPERTYPUTREF};
    for (size_t i = 0; i < COUNT(flags); i++)
        for (int copy = 0; copy < 2; copy++) {
            open_record();
            VARIANT v = var(VT_UNKNOWN, &two);
            char what[60];
            mixed->object = UNK(one), one.released = tells;
            snprintf(what, sizeof what, "put with %lu, %s", flags[i], copy ? "a copy" : "itself");
            line(what, copy ? IRecordInfo_PutField(mixed_info, flags[i], mixed, L"object", &v) : IRecordInfo_PutFieldNoCopy(mixed_info, flags[i], mixed, L"object", &v));
            holds("then"), one.released = NULL;
            printf("  the VARIANT: %x %s\n", v.vt, which(v.punkVal));
        }
    open_record();
    VARIANT v = var(VT_BSTR, SysAllocString(L"no object"));
    mixed->object = UNK(one);
    line("put a text into an object", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"object", &v)), holds("then");
    v = var(VT_EMPTY, NULL);
    line("put nothing into an object", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"object", &v)), holds("then");
}
static void fills(void) {
    memset(mixed, 0, sizeof *mixed);
    SAFEARRAYBOUND b = {3, 0};
    mixed->object = UNK(one), mixed->v = var(VT_UNKNOWN, &two), mixed->text = SysAllocString(L"text"), mixed->array = SafeArrayCreate(VT_I4, 1, &b);
    mixed->inner.n = 7, mixed->inner.object = UNK(two);
    SafeArrayLock(mixed->array);
}
/// An array that is locked is in the way.
static void locked(void) {
    open_record(), fills();
    line("clear", IRecordInfo_RecordClear(mixed_info, mixed)), holds("then");
    open_record(), fills();
    Mixed *other = IRecordInfo_RecordCreate(mixed_info);
    line("copy over it", IRecordInfo_RecordCopy(mixed_info, other, mixed)), holds("then");
    open_record(), fills();
    memset(other, 0, sizeof *other);
    line("copy of it", IRecordInfo_RecordCopy(mixed_info, mixed, other)), holds("then");
    printf("  the copy: array %s, locks %lu\n", other->array ? "there" : "NULL", other->array ? other->array->cLocks : 0ul);
    open_record(), fills();
    SAFEARRAYBOUND b = {1, 0};
    VARIANT v = var(VT_ARRAY | VT_I4, SafeArrayCreate(VT_I4, 1, &b));
    SAFEARRAY *was = mixed->array;
    line("put another array", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"array", &v));
    printf("  the array: %s\n", mixed->array == was ? "as it was" : mixed->array ? "another" : "NULL");
    line("put another array itself", IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"array", &v));
    printf("  the array: %s\n", mixed->array == was ? "as it was" : mixed->array == v.parray ? "that" : mixed->array ? "another" : "NULL");
    open_record(), fills();
    line("destroy", IRecordInfo_RecordDestroy(mixed_info, mixed));
}
static void references(void) {
    LONG n = 42;
    IUnknown *p = UNK(two);
    BSTR text = SysAllocString(L"far");
    VARIANT in = var(VT_I4, NULL);
    const struct { const char *what; VARTYPE t; void *at; } all[] = {
        {"a number", VT_I4, &n}, {"an object", VT_UNKNOWN, &p}, {"a text", VT_BSTR, &text}, {"a VARIANT", VT_VARIANT, &in}};
    for (size_t i = 0; i < COUNT(all); i++) {
        open_record();
        Mixed *other = IRecordInfo_RecordCreate(mixed_info);
        VARIANT v = var(VT_EMPTY, NULL);
        printf("a reference to %s\n", all[i].what);
        mixed->v = var(VT_BYREF | all[i].t, all[i].at);
        line("  get", IRecordInfo_GetField(mixed_info, mixed, L"v", &v)), printf("    type %x, the same address %d\n", v.vt, v.byref == all[i].at);
        line("  copy", IRecordInfo_RecordCopy(mixed_info, mixed, other)), printf("    type %x, the same address %d\n", other->v.vt, other->v.byref == all[i].at);
        VARIANT from = var(VT_BYREF | all[i].t, all[i].at);
        line("  put", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, other, L"v", &from)), printf("    type %x, the same address %d\n", other->v.vt, other->v.byref == all[i].at);
        line("  put itself", IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"v", &from)), printf("    type %x, the same address %d\n", mixed->v.vt, mixed->v.byref == all[i].at);
    }
}
static void changing(void) {
    for (int k = 0; k < 2; k++) {
        open_record();
        Inner *r = CoTaskMemAlloc(sizeof *r);
        *r = (Inner){5, NULL};
        moving = var(VT_RECORD, r), ((void **)&moving.llVal)[1] = &info;
        line(k ? "put itself, and it changes" : "put, and it changes",
             k ? IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"inner", &moving) : IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"inner", &moving));
        holds("then");
    }
}
static HRESULT STDMETHODCALLTYPE no_guid(void *o UNUSED, GUID *g UNUSED) { return E_ACCESSDENIED; }
static void matching(void) {
    const void *vtbl[COUNT(rec_vtbl)];
    memcpy(vtbl, rec_vtbl, sizeof vtbl), vtbl[6] = no_guid;
    Obj other = {vtbl, "other", 1, NULL};
    open_record();
    printf("itself: %d\n", (int)IRecordInfo_IsMatchingType(mixed_info, mixed_info));
    printf("another: %d\n", (int)IRecordInfo_IsMatchingType(mixed_info, (IRecordInfo *)&info));
    printf("one that says no GUID: %08lx\n", HR(IRecordInfo_IsMatchingType(mixed_info, (IRecordInfo *)&other)));
}

// ------------------------------------------------------------ Invoke

static HRESULT STDMETHODCALLTYPE has_value(Obj *o, DISPID id, REFIID iid UNUSED, LCID l UNUSED, WORD flags, DISPPARAMS *p, VARIANT *r UNUSED, EXCEPINFO *e UNUSED, UINT *w UNUSED) {
    char b[80];
    snprintf(b, sizeof b, "%s.invoke(%ld, %u, %u arguments, type %x, %ld references)", o->name, id, flags, p->cArgs, p->cArgs ? p->rgvarg[0].vt : 0, o->count), said(b);
    return S_OK;
}
static const void *const disp_vtbl[] = {obj_qi, obj_addref, obj_release, obj_no, obj_no, obj_no, has_value};
static Obj valued = {disp_vtbl, "valued", 1, NULL};
typedef struct { IDispatch *d; } Pair;
DEFINE_GUID(GUID_Pair, 0x5a1c0deb, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Gives, 0x5a1c0dec, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
/// An interface whose first three methods stand for IUnknown's, and whose others
/// are `HRESULT Give([out, retval] T *)`, saved with a record.
static ITypeLib *with_gives(void) {
    const WCHAR *file = temp_name(L"minwine typed gives.tlb");
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *pair = NULL, *t = NULL;
    ITypeInfo *seen = NULL;
    HREFTYPE ref = 0;
    ELEMDESC param[1];
    TYPEDESC to;
    FUNCDESC f;
    LPOLESTR names[5][2] = {{(WCHAR *)L"Ask", (WCHAR *)L"out"}, {(WCHAR *)L"Keep", (WCHAR *)L"out"}, {(WCHAR *)L"Drop", (WCHAR *)L"out"},
                            {(WCHAR *)L"Give", (WCHAR *)L"out"}, {(WCHAR *)L"GiveText", (WCHAR *)L"out"}};
    HRESULT hr = CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    if (hr == S_OK) hr = new_type(l, L"Pair", TKIND_RECORD, &GUID_Pair, &pair);
    if (hr == S_OK) hr = ICreateTypeInfo_SetAlignment(pair, 8);
    if (hr == S_OK) hr = add_field(pair, 0, L"d", of_vt(VT_DISPATCH));
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(pair);
    if (hr == S_OK) hr = ICreateTypeInfo_QueryInterface(pair, &IID_ITypeInfo, (void **)&seen);
    if (hr == S_OK) hr = new_type(l, L"Gives", TKIND_INTERFACE, &GUID_Gives, &t);
    if (hr == S_OK) hr = ICreateTypeInfo_AddRefTypeInfo(t, seen, &ref);
    for (int i = 0; i < 5 && hr == S_OK; i++) {
        memset(&f, 0, sizeof f), memset(param, 0, sizeof param), memset(&to, 0, sizeof to);
        if (i != 3) to.vt = VT_BSTR;
        else to.vt = VT_USERDEFINED, to.hreftype = ref;
        param[0].tdesc.vt = VT_PTR, param[0].tdesc.lptdesc = &to, param[0].paramdesc.wParamFlags = PARAMFLAG_FOUT | PARAMFLAG_FRETVAL;
        f.memid = 7 + i, f.funckind = FUNC_PUREVIRTUAL, f.invkind = INVOKE_FUNC, f.callconv = CC_STDCALL, f.cParams = 1, f.lprgelemdescParam = param;
        f.elemdescFunc.tdesc.vt = VT_HRESULT;
        hr = ICreateTypeInfo_AddFuncDesc(t, i, &f);
        if (hr == S_OK) hr = ICreateTypeInfo_SetFuncAndParamNames(t, i, names[i], 2);
    }
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(t);
    if (hr == S_OK) hr = ICreateTypeLib2_SaveAllChanges(l);
    printf("made: %08lx\n", HR(hr)), fflush(stdout);
    DROP(l);
    return load(file);
}
static HRESULT give_answer;
static BSTR gave;
static HRESULT STDMETHODCALLTYPE gives_pair(void *o UNUSED, Pair *p) {
    printf("  what is there before: %s\n", p->d ? "something" : "nothing");
    IDispatch_AddRef(p->d = (IDispatch *)&valued);
    return give_answer;
}
static HRESULT STDMETHODCALLTYPE gives_text(void *o UNUSED, BSTR *p) {
    printf("  what is there before: %s\n", *p ? "something" : "nothing");
    *p = gave = SysAllocString(L"a text of some length, which is given");
    return give_answer;
}
static const void *const gives_vtbl[] = {obj_qi, obj_addref, obj_release, gives_pair, gives_text};
static void retvals(void) {
    ITypeInfo *t = type_of(with_gives(), &GUID_Gives);
    static Obj object = {gives_vtbl, "gives", 1, NULL};
    static const HRESULT all[] = {S_OK, S_FALSE, E_ACCESSDENIED, DISP_E_EXCEPTION};
    for (int member = 10; member < 12; member++)
        for (size_t i = 0; i < COUNT(all); i++) {
            VARIANT v = var(VT_I4, NULL);
            DISPPARAMS none = {NULL, NULL, 0, 0};
            EXCEPINFO e;
            UINT wrong = 77;
            char what[60];
            memset(&e, 0, sizeof e);
            give_answer = all[i], gave = NULL, valued.count = 1;
            HRESULT hr = ITypeInfo_Invoke(t, &object, member, DISPATCH_METHOD, &none, &v, &e, &wrong);
            snprintf(what, sizeof what, "%s that answers %08lx", member == 10 ? "a record" : "a text", HR(all[i]));
            line(what, hr);
            printf("  the result: type %x, argument %u, %ld references, scode %08lx\n", v.vt, wrong, valued.count, HR(e.scode));
            // A text that was freed is the next one of its size.
            if (gave) printf("  the text's block is given again: %d\n", SysAllocString(L"a text of some length, which is new..") == gave);
        }
    IRecordInfo *r = NULL;
    ITypeInfo *p = NULL;
    ITypeLib *l = NULL;
    UINT n;
    ITypeInfo_GetContainingTypeLib(t, &l, &n), p = type_of(l, &GUID_Pair);
    printf("the pair: %08lx\n", HR(GetRecordInfoFromTypeInfo(p, &r)));
    static const ULONG flags[] = {INVOKE_PROPERTYPUT, INVOKE_PROPERTYPUTREF};
    for (int i = 0; i < 2; i++) {
        Pair pair = {(IDispatch *)&valued};
        VARIANT v = var(VT_I4, (void *)(LONG_PTR)5), o = var(VT_DISPATCH, &two);
        valued.count = 1;
        line(i ? "a number put by reference" : "a number put", IRecordInfo_PutField(r, flags[i], &pair, L"d", &v));
        printf("  the field: %s\n", pair.d == (IDispatch *)&valued ? "as it was" : "another");
        pair.d = (IDispatch *)&valued;
        line(i ? "an object put by reference" : "an object put", IRecordInfo_PutField(r, flags[i], &pair, L"d", &o));
        printf("  the field: %s\n", pair.d == (IDispatch *)&valued ? "as it was" : "another");
        pair.d = NULL;
        line(i ? "a number put by reference where there is none" : "a number put where there is none", IRecordInfo_PutField(r, flags[i], &pair, L"d", &v));
    }
}

// ------------------------------------------------------------ libraries

static void name_of(const char *what, ITypeLib *l) {
    BSTR n = NULL;
    HRESULT hr = l ? ITypeLib_GetDocumentation(l, -1, &n, NULL, NULL, NULL) : E_POINTER;
    printf("%s: %08lx %ls\n", what, HR(hr), n ? n : L"NULL"), fflush(stdout);
    SysFreeString(n);
}
static void saved_as(const WCHAR *file, const WCHAR *name) {
    ICreateTypeLib2 *l = new_library(file, name, NULL);
    printf("saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
    DROP(l);
}
static void replaced(void) {
    const WCHAR *file = temp_name(L"minwine typed replaced.tlb"), *moved = temp_name(L"minwine typed moved.tlb");
    saved_as(file, L"First");
    ITypeLib *a = load(file), *b;
    name_of("the first", a);
    printf("delete: %d %lu\n", DeleteFileW(file), GetLastError());
    printf("move: %d %lu\n", MoveFileW(file, moved), GetLastError());
    saved_as(file, L"Second");
    b = load(file);
    name_of("loaded while the first is there", b), printf("  the same: %d\n", a == b);
    b = load(moved);
    name_of("the file that was moved", b), printf("  the same: %d\n", a == b);
}
static void widths(void) {
    const WCHAR *file = temp_name(L"minwine typed width.tlb");
    saved_as(file, L"Width");
    static const int flags[] = {REGKIND_NONE, REGKIND_NONE | 0x20, REGKIND_NONE | 0x40, REGKIND_NONE | 0x60, REGKIND_NONE | 0x80, 3, REGKIND_NONE | 0x10};
    ITypeLib *first = NULL;
    for (size_t i = 0; i < COUNT(flags); i++) {
        ITypeLib *l = NULL;
        TLIBATTR *a = NULL;
        HRESULT hr = LoadTypeLibEx(file, (REGKIND)flags[i], &l);
        printf("with %x: %08lx", flags[i], HR(hr));
        if (l) ITypeLib_GetLibAttr(l, &a), printf(", system %d, the first one %d", a->syskind, l == first);
        puts(""), fflush(stdout);
        if (!i) first = l;
    }
}
static void no_text(void) {
    const WCHAR *file = temp_name(L"minwine typed constant.tlb");
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *t = NULL;
    VARIANT v = var(VT_BSTR, NULL), w = var(VT_BSTR, SysAllocString(L""));
    CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    new_type(l, L"Constants", TKIND_MODULE, &GUID_Thing, &t);
    for (int i = 0; i < 2; i++) {
        VARDESC d;
        memset(&d, 0, sizeof d);
        d.memid = 20 + i, d.varkind = VAR_CONST, d.elemdescVar.tdesc.vt = VT_BSTR, d.lpvarValue = i ? &w : &v;
        HRESULT hr = ICreateTypeInfo_AddVarDesc(t, i, &d);
        printf("%s: %08lx, name %08lx\n", i ? "an empty text" : "no text", HR(hr), HR(ICreateTypeInfo_SetVarName(t, i, i ? (WCHAR *)L"empty" : (WCHAR *)L"none")));
    }
    printf("laid out: %08lx\n", HR(ICreateTypeInfo_LayOut(t)));
    ITypeInfo *seen = NULL;
    ICreateTypeInfo_QueryInterface(t, &IID_ITypeInfo, (void **)&seen);
    for (int k = 0; k < 2; k++) {
        for (int i = 0; i < 2; i++) {
            VARDESC *d = NULL;
            HRESULT hr = ITypeInfo_GetVarDesc(seen, i, &d);
            printf("%s, %s: %08lx", k ? "loaded" : "made", i ? "an empty text" : "no text", HR(hr));
            if (d) printf(", type %x, %s", d->lpvarValue->vt, d->lpvarValue->bstrVal ? "there" : "NULL");
            puts(""), fflush(stdout);
        }
        if (k) break;
        printf("saved: %08lx\n", HR(ICreateTypeLib2_SaveAllChanges(l)));
        seen = type_of(load(file), &GUID_Thing);
    }
}
static void spelling(void) {
    ITypeLib *l = load(save_library(L"minwine typed spelling.tlb"));
    DWORD old;
    WCHAR *text = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    WCHAR other[] = L"dOiT";
    BOOL is = 9;
    wcscpy(text, L"DoIt");
    printf("another spelling: %08lx %d", HR(ITypeLib_IsName(l, other, 0, &is)), is), printf(" %ls\n", other);
    VirtualProtect(text, 4096, PAGE_READONLY, &old);
    is = 9, printf("the spelling it has, in a text that is read only: "), fflush(stdout);
    HRESULT hr = ITypeLib_IsName(l, text, 0, &is);
    printf("%08lx %d\n", HR(hr), is);
}

static const Part parts[] = {
    {"get-occupied", get_occupied, 0}, {"put-flags", put_flags, 0}, {"locked", locked, 0}, {"references", references, 0}, {"changing", changing, 0},
    {"matching", matching, 0}, {"retvals", retvals, 0}, {"replaced", replaced, 0}, {"widths", widths, 0}, {"no-text", no_text, 0}, {"spelling", spelling, 0},
    {"own-function-race", function_race, 0}, {"own-crash-in-ids", crash_in_ids, 0}, {"own-clear-again", clear_again, 0}, {"own-put-crash", put_crash, 0},
    {"own-put-changing", put_changing, 0},
};
#ifndef ANOTHER_RECORDS_PROBE
int main(int argc, char **argv) {
    (void)own_parts, (void)own_main;
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
#endif
