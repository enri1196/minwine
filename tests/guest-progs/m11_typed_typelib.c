// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1493: what the typing of oleaut32's type libraries found. Each part
// runs in a process of its own, which has twenty seconds (m11_typed.h).
//
// The answers of Windows are those of native runs D12 (52181547404), D26
// (52313319036) and D27 (52317025655). `ours` is what we do and Windows does not, or has not shown.
#include "m11_typed_typelib.h"

static void *const nowhere = (void *)16;

// ------------------------------------------------------------ libraries

/// The names of two files that differ in a letter's width are two files, and the
/// case of a name makes no other one. Windows saves to the ANSI name that is most
/// like the one it got, and loads every one (native run D27).
static void wide_names(void) {
    WCHAR other[MAX_PATH];
    const WCHAR *a = temp_name(L"minwine typed A.tlb"), *plain = temp_name(L"minwine typed other.tlb"), *b = temp_name(L"minwine typed \xFF21.tlb");
    ICreateTypeLib2 *la = new_library(a, L"Narrow", NULL), *lb = new_library(plain, L"Wide", NULL);
    result("save-one", ICreateTypeLib2_SaveAllChanges(la), S_OK);
    result("save-other", ICreateTypeLib2_SaveAllChanges(lb), S_OK);
    DROP(la);
    DROP(lb);
    CopyFileW(plain, b, FALSE);
    ITypeLib *x = load(a), *y = load(b), *z;
    BSTR n = NULL, w = NULL;
    ITypeLib_GetDocumentation(x, -1, &n, NULL, NULL, NULL);
    if (y) ITypeLib_GetDocumentation(y, -1, &w, NULL, NULL, NULL);
    expect("the-first-file", n && !wcscmp(n, L"Narrow"));
    expect("not-the-first-file", y != x);
    expect("the-other-file", w && !wcscmp(w, L"Wide"));
    wcscpy(other, a);
    CharUpperW(other);
    z = load(other);
    expect("case-is-nothing", z == x);
    DROP(x);
    DROP(y);
    DROP(z);
    DeleteFileW(a), DeleteFileW(b), DeleteFileW(plain);
}
/// One file as 32-bit and 64-bit programs see it, and as it is itself.
static void as_others_see_it(void) {
    enum { HERE, AS_32, AS_64, AS_IT_IS };
    static const struct { const char *name; UINT how; ULONG word, record; } all[] = {
        {"here", 0, sizeof(void *), sizeof(Mixed)}, {"as-32", 0x20, 4, 40}, {"as-64", 0x40, 8, 64}, {"as-it-is", 0x60, sizeof(void *), sizeof(Mixed)}};
    const int same = sizeof(void *) == 8 ? AS_64 : AS_32, foreign = AS_32 + AS_64 - same;
    const WCHAR *file = save_library(L"minwine typed widths.tlb");
    ITypeLib *l[4] = {NULL}, *again = NULL;
    for (int i = 0; i < 4; i++) {
        TLIBATTR *la = NULL;
        TYPEATTR *ta = NULL;
        FUNCDESC *f = NULL;
        printf("%s:\n", all[i].name);
        result("  load", LoadTypeLibEx(file, (REGKIND)(REGKIND_NONE | all[i].how), &l[i]), S_OK);
        if (!l[i]) continue;
        LoadTypeLibEx(file, (REGKIND)(REGKIND_NONE | all[i].how), &again), expect("  the-same-again", again == l[i]);
        DROP(again);
        ITypeLib_GetLibAttr(l[i], &la);
        expect("  the-file's-system", la->syskind == (sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32));
        expect("  a-file", la->wLibFlags & LIBFLAG_FHASDISKIMAGE);
        ITypeInfo *r = type_of(l[i], &GUID_Mixed), *d = type_of(l[i], &GUID_Thing);
        ITypeInfo_GetTypeAttr(r, &ta), expect("  the-record", ta->cbSizeInstance == all[i].record);
        // The vtable is as large as here, whatever the library is loaded for (native run D28).
        ITypeInfo_GetTypeAttr(d, &ta), expect("  the-interface", ta->cbSizeInstance == all[i].word && ta->cbSizeVft == 7 * sizeof(void *));
        ITypeInfo_GetFuncDesc(d, 0, &f);
        IRecordInfo *info = NULL;
        const HRESULT hr = GetRecordInfoFromTypeInfo(r, &info);
        if (i == foreign) ours("  no-record-here", hr == TYPE_E_UNSUPFORMAT);
        else result("  a-record-here", hr, S_OK);
    }
    expect("this-width-is-the-usual-one", l[same] == l[HERE]);
    expect("the-others-are-their-own", l[foreign] != l[HERE] && l[AS_IT_IS] != l[HERE] && l[AS_IT_IS] != l[foreign]);
    static const UINT wrong[] = {3, 0x10, 0x23, 0x80};
    for (int i = 0; i < 4; i++) result("no-such-flag", LoadTypeLibEx(file, (REGKIND)wrong[i], &again), E_INVALIDARG);
    result("the-standard-one", LoadTypeLibEx(L"stdole2.tlb", (REGKIND)(REGKIND_NONE | all[foreign].how), &again), S_OK);
}

static const WCHAR *library_file;
static ITypeLib *loads[2];
static LONG differ, load_fails;
static void loads_it(int k) {
    if (LoadTypeLibEx(library_file, REGKIND_NONE, &loads[k]) != S_OK) InterlockedIncrement(&load_fails);
}
static void loads_0(int r UNUSED) { loads_it(0); }
static void loads_1(int r UNUSED) { loads_it(1); }
static void compares(int r UNUSED) {
    differ += loads[0] != loads[1];
    for (int k = 0; k < 2; k++) DROP(loads[k]);
}
/// Two threads that load one file have one library. Windows makes two at times
/// (native run D12).
static void load_race(void) {
    library_file = save_library(L"minwine typed race.tlb");
    together(1000, loads_0, loads_1, NULL, compares);
    expect("none-failed", !load_fails);
    ours("one-library", !differ);
    DeleteFileW(library_file);
}

// ------------------------------------------------------------ a library that is being made

static ICreateTypeInfo *made;
static ITypeInfo *made_info;
static ITypeComp *made_comp;
static void make(void) {
    new_library(temp_name(L"minwine typed made.tlb"), L"Made", &made);
    ICreateTypeInfo_QueryInterface(made, &IID_ITypeInfo, (void **)&made_info);
    ITypeInfo_GetTypeComp(made_info, &made_comp);
}
static LONG odd_answers;
static void reads_functions(int r UNUSED) {
    for (int i = 0; i < 2000; i++) {
        FUNCDESC *f = NULL;
        BSTR names[4] = {NULL};
        UINT n = 0;
        ITypeInfo *t = NULL;
        DESCKIND kind = DESCKIND_NONE;
        BINDPTR p = {NULL};
        HRESULT hr = ITypeInfo_GetFuncDesc(made_info, 0, &f);
        if (hr == S_OK) ITypeInfo_ReleaseFuncDesc(made_info, f);
        else if (hr != TYPE_E_ELEMENTNOTFOUND) InterlockedIncrement(&odd_answers);
        hr = ITypeInfo_GetNames(made_info, 1, names, 4, &n);
        if (hr != S_OK && hr != TYPE_E_ELEMENTNOTFOUND) InterlockedIncrement(&odd_answers);
        for (UINT k = 0; k < n; k++) SysFreeString(names[k]);
        hr = ITypeComp_Bind(made_comp, (WCHAR *)L"DoIt", 0, 0, &t, &kind, &p);
        if (hr != S_OK) InterlockedIncrement(&odd_answers);
        if (kind == DESCKIND_FUNCDESC) ITypeInfo_ReleaseFuncDesc(t, p.lpfuncdesc);
        DROP(t);
    }
}
static void changes_functions(int r UNUSED) {
    for (int i = 0; i < 2000; i++) ICreateTypeInfo2_DeleteFuncDesc((ICreateTypeInfo2 *)made, 0), add_do_it(made);
}
/// A function that goes while another thread asks for it is not found.
static void function_race(void) {
    make();
    together(5, reads_functions, changes_functions, NULL, NULL);
    expect("found-or-not", !odd_answers);
}

static DISPID *page;
static volatile LONG stop;
static LONG crashes_seen;
static LONG WINAPI quiet(EXCEPTION_POINTERS *e) {
    if (GetCurrentThreadId() != part_thread) return EXCEPTION_CONTINUE_SEARCH;
    crashes_seen++;
#ifdef _WIN64
    e->ContextRecord->Rip = (DWORD64)(ULONG_PTR)part_leave;
    e->ContextRecord->Rsp = (e->ContextRecord->Rsp & ~15ull) - 0x28;
#else
    e->ContextRecord->Eip = (DWORD)(ULONG_PTR)part_leave;
    e->ContextRecord->Esp = (e->ContextRecord->Esp & ~15ul) - 4;
#endif
    return EXCEPTION_CONTINUE_EXECUTION;
}
static DWORD WINAPI protects(void *data UNUSED) {
    DWORD old;
    while (!stop) VirtualProtect(page, 4096, PAGE_NOACCESS, &old), VirtualProtect(page, 4096, PAGE_READWRITE, &old);
    return 0;
}
static __attribute__((noinline)) void one_try(void) {
    if (!__builtin_setjmp(part_back)) ITypeInfo_GetIDsOfNames(made_info, do_names, 1 + PARAMS, page);
    // No tail call: the frame must be there when a crash comes back to it.
    __asm__ volatile("");
}
/// The program's memory goes while the numbers are written to it: the library
/// can be used after that crash.
static void crash_in_ids(void) {
    make();
    page = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    HANDLE t = start(protects, NULL);
    SetUnhandledExceptionFilter(quiet);
    for (int i = 0; i < 20000; i++) one_try();
    stop = 1;
    expect("ended", ends(t));
    expect("some-crashed", crashes_seen != 0);
    DWORD old;
    VirtualProtect(page, 4096, PAGE_READWRITE, &old);
    result("after", ITypeInfo_GetIDsOfNames(made_info, do_names, 1 + PARAMS, page), S_OK);
    expect("numbers", page[0] == 1 && page[1] == 0 && page[PARAMS] == PARAMS - 1);
}

// ------------------------------------------------------------ bad addresses

static ITypeLib *lib;
static ITypeInfo *thing;
static BSTR name;
static void documents(void) { ITypeLib_GetDocumentation(lib, -1, &name, nowhere, NULL, NULL); }
static void documents_file(void) { ITypeLib_GetDocumentation(lib, -1, NULL, NULL, NULL, nowhere); }
static void documents_member(void) { ITypeInfo_GetDocumentation(thing, 1, &name, nowhere, NULL, NULL); }
static BSTR some_names[4];
static void names_count(void) { ITypeInfo_GetNames(thing, 1, some_names, 4, nowhere); }
static UINT given;
static void names_place(void) { ITypeInfo_GetNames(thing, 1, nowhere, 4, &given); }
static ITypeInfo *found[2];
static USHORT n_found;
static void finds(void) {
    WCHAR text[] = L"DoIt";
    n_found = 2;
    ITypeLib_FindName(lib, text, 0, found, nowhere, &n_found);
}
static void containing(void) { ITypeInfo_GetContainingTypeLib(thing, &lib, nowhere); }
static ULONG n_fields;
static void field_names(void) { n_fields = 3, IRecordInfo_GetFieldNames(mixed_info, &n_fields, nowhere); }
static void crashes(void) { *(volatile int *)16 = 1; }
/// `f` crashes, and nothing is lost by it.
static void loses_nothing(const char *what, void (*f)(void)) {
    static char line[100];
    const ULONG l = refs(lib), t = refs(thing), r = refs(mixed_info);
    ITypeLib *const same = lib;
    const int before = heap_blocks();
    name = NULL, memset(some_names, 0, sizeof some_names), memset(found, 0, sizeof found);
    caught(what, f);
    snprintf(line, sizeof line, "%s-no-text-lost", what);
    ours(line, heap_blocks() == before && !name && !some_names[0]);
    snprintf(line, sizeof line, "%s-no-reference-lost", what);
    ours(line, lib == same && !found[0] && refs(lib) == l && refs(thing) == t && refs(mixed_info) == r);
}
static void nowhere_to_go(void) {
    open_record();
    lib = load(library_file = save_library(L"minwine typed nowhere.tlb")), thing = type_of(lib, &GUID_Thing);
    // What a first crash allocates.
    caught("a first crash", crashes);
    loses_nothing("documentation", documents);
    loses_nothing("help-file", documents_file);
    loses_nothing("member", documents_member);
    loses_nothing("names-count", names_count);
    loses_nothing("names", names_place);
    loses_nothing("find", finds);
    loses_nothing("containing", containing);
    loses_nothing("field-names", field_names);
}

// ------------------------------------------------------------ records

static HRESULT inner;
static IUnknown *object_then;
static VARTYPE type_then;
static void clears_again(void) {
    object_then = mixed->object, type_then = mixed->v.vt;
    inner = IRecordInfo_RecordClear(mixed_info, mixed);
}
/// What a field had is the field's no longer when it is released: its code can
/// clear the record once more. On Windows it is released twice (native run D12).
static void clear_again(void) {
    open_record();
    mixed->object = UNK(one), mixed->inner.object = UNK(two), one.released = clears_again, inner = E_PENDING;
    result("clear", IRecordInfo_RecordClear(mixed_info, mixed), S_OK);
    result("clear-meanwhile", inner, S_OK);
    expect("not-there-meanwhile", !object_then);
    expect("released-once", one.count == 0 && two.count == 0);
    expect("empty", !mixed->object && !mixed->inner.object);
}
static void looks(void) { object_then = mixed->object, type_then = mixed->v.vt; }
static void put_order(void) {
    open_record();
    VARIANT v = var(VT_UNKNOWN, &two);
    mixed->object = UNK(one), one.released = looks, object_then = nowhere;
    result("put", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUTREF, mixed, L"object", &v), S_OK);
    ours("not-there-meanwhile", object_then != UNK(one));
    expect("put-there", mixed->object == UNK(two) && one.count == 0 && two.count == 2);
}
static void puts_two(void) {
    VARIANT v = var(VT_UNKNOWN, &two);
    IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUTREF, mixed, L"object", &v);
}
/// What was put is there, or it is not kept, when the old object's Release
/// crashes.
static void put_crash(void) {
    open_record();
    const ULONG r = refs(mixed_info);
    mixed->object = UNK(one), one.released = crashes;
    caught("a crash in Release", puts_two);
    expect("put-or-not", mixed->object == UNK(two) ? two.count == 2 : two.count == 1);
    expect("not-the-old-one", mixed->object != UNK(one));
    printf("references of the description: %s\n", refs(mixed_info) == r ? "as many" : "more");
}

// A record's description of the program's own, which has the same GUID.
static VARIANT moving;
static HRESULT STDMETHODCALLTYPE rec_guid(void *o UNUSED, GUID *g) {
    // The VARIANT is another one from now on.
    moving = var(VT_I4, NULL);
    return *g = GUID_Inner, S_OK;
}
static HRESULT STDMETHODCALLTYPE rec_size(void *o UNUSED, ULONG *n) { return *n = sizeof(Inner), S_OK; }
static HRESULT STDMETHODCALLTYPE rec_copy(void *o UNUSED, Inner *from, Inner *to) { return *to = *from, S_OK; }
static HRESULT STDMETHODCALLTYPE rec_clear(void *o UNUSED, Inner *r) { return memset(r, 0, sizeof *r), S_OK; }
static HRESULT STDMETHODCALLTYPE rec_no(void) { return E_NOTIMPL; }
static HRESULT STDMETHODCALLTYPE rec_qi(Obj *o, REFIID iid, void **out) {
    const int known = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IRecordInfo);
    *out = known ? o : NULL;
    if (known) InterlockedIncrement(&o->count);
    return known ? S_OK : E_NOINTERFACE;
}
static const void *const rec_vtbl[] = {rec_qi, obj_addref, obj_release, rec_no, rec_clear, rec_copy, rec_guid, rec_no, rec_size, rec_no,
                                       rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no};
static Obj info = {rec_vtbl, "info", 1, NULL};
/// A VARIANT that the program changes while its description is asked is put as it
/// was before.
static void put_changing(void) {
    open_record();
    Inner *r = CoTaskMemAlloc(sizeof *r);
    *r = (Inner){5, NULL};
    moving = var(VT_RECORD, r), ((void **)&moving.llVal)[1] = &info;
    result("put", IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"inner", &moving), S_OK);
    expect("put-there", mixed->inner.n == 5);
}
static void text_twice(void) {
    open_record();
    VARIANT v = var(VT_BSTR, SysAllocString(L"first")), out = var(VT_EMPTY, NULL);
    result("put", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"text", &v), S_OK);
    expect("a-copy", mixed->text != v.bstrVal && !wcscmp(mixed->text, L"first"));
    VariantClear(&v);
    v = var(VT_BSTR, SysAllocString(L"second"));
    result("put-as-it-is", IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"text", &v), S_OK);
    expect("itself", mixed->text == v.bstrVal);
    result("get", IRecordInfo_GetField(mixed_info, mixed, L"text", &out), S_OK);
    expect("get-a-copy", out.vt == VT_BSTR && out.bstrVal != mixed->text && !wcscmp(out.bstrVal, L"second"));
    VariantClear(&out);
    result("clear", IRecordInfo_RecordClear(mixed_info, mixed), S_OK);
    expect("gone", !mixed->text);
    result("destroy", IRecordInfo_RecordDestroy(mixed_info, mixed), S_OK);
}

/// An object field takes objects, and is not asked what its object's default
/// property is when it has none.
static void put_objects(void) {
    open_record();
    VARIANT v = var(VT_UNKNOWN, &two);
    mixed->object = UNK(one);
    result("put", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"object", &v), S_OK);
    expect("put-there", mixed->object == UNK(two) && one.count == 0 && two.count == 2);
    v = var(VT_BSTR, SysAllocString(L"no object"));
    result("put-a-text", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"object", &v), DISP_E_TYPEMISMATCH);
    v = var(VT_EMPTY, NULL);
    result("put-nothing", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, mixed, L"object", &v), DISP_E_TYPEMISMATCH);
    expect("it-stays", mixed->object == UNK(two) && two.count == 2);
}
/// A VARIANT in a record that is a reference is read and copied as one. What is put
/// there is what a reference refers to.
static void refers(void) {
    LONG n = 42;
    IUnknown *p = UNK(two);
    VARIANT in = var(VT_I4, (void *)43);
    const struct { const char *what; VARTYPE t; void *at; } all[] = {{"a-number", VT_I4, &n}, {"an-object", VT_UNKNOWN, &p}, {"a-VARIANT", VT_VARIANT, &in}};
    for (size_t i = 0; i < COUNT(all); i++) {
        const VARTYPE t = VT_BYREF | all[i].t;
        VARIANT out = var(VT_EMPTY, NULL), from = var(t, all[i].at);
        open_record();
        Mixed *other = IRecordInfo_RecordCreate(mixed_info);
        mixed->v = from, two.count = 1;
        result(all[i].what, IRecordInfo_GetField(mixed_info, mixed, L"v", &out), S_OK);
        expect("  it-is-read", out.vt == t && out.byref == all[i].at);
        result("  copy", IRecordInfo_RecordCopy(mixed_info, mixed, other), S_OK);
        expect("  it-is-copied", other->v.vt == t && other->v.byref == all[i].at && two.count == 1);
        result("  put", IRecordInfo_PutField(mixed_info, INVOKE_PROPERTYPUT, other, L"v", &from), S_OK);
        expect("  a-value", other->v.vt == (i == 1 ? VT_UNKNOWN : VT_I4) && two.count == 1 + (i == 1));
        result("  put-itself", IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"v", &from), S_OK);
        expect("  the-value", mixed->v.vt == (i == 1 ? VT_UNKNOWN : VT_I4) && two.count == 1 + (i == 1));
    }
}

/// What is put as it is into a text or an object is what a reference refers to, of
/// that type and no other.
static void puts_references(void) {
    open_record();
    BSTR text = SysAllocString(L"theirs");
    IUnknown *p = UNK(two);
    LONG n = 42;
    VARIANT v = var(VT_BYREF | VT_BSTR, &text);
    result("a-text", IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"text", &v), S_OK);
    expect("that-one", mixed->text == text);
    two.count = 1, v = var(VT_BYREF | VT_UNKNOWN, &p);
    result("an-object", IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"object", &v), S_OK);
    expect("that-object", mixed->object == UNK(two) && two.count == 1);
    v = var(VT_BYREF | VT_I4, &n);
    result("a-number", IRecordInfo_PutFieldNoCopy(mixed_info, INVOKE_PROPERTYPUT, mixed, L"text", &v), DISP_E_TYPEMISMATCH);
}

// A record with a pointer, one with an array of objects, and an interface that fails.
typedef struct {
    SAFEARRAY *objects;
    LONG n;
} Odd;
DEFINE_GUID(GUID_Far, 0x5a1c0def, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Odd, 0x5a1c0ded, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Fails, 0x5a1c0dee, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
static ITypeLib *odd_library(void) {
    const WCHAR *file = temp_name(L"minwine typed odd.tlb");
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *r = NULL, *t = NULL;
    TYPEDESC of_variant = of_vt(VT_VARIANT), of_object = of_vt(VT_DISPATCH), of_text = of_vt(VT_BSTR), far_one = of_vt(VT_PTR), objects = of_vt(VT_SAFEARRAY);
    static WCHAR names[4][2][4] = {{L"A", L"out"}, {L"B", L"out"}, {L"C", L"out"}, {L"D", L"out"}};
    far_one.lptdesc = &of_variant, objects.lptdesc = &of_object;
    HRESULT hr = CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    if (hr == S_OK) hr = new_type(l, L"Odd", TKIND_RECORD, &GUID_Odd, &r);
    if (hr == S_OK) hr = ICreateTypeInfo_SetAlignment(r, 8);
    if (hr == S_OK) hr = add_field(r, 0, L"objects", objects);
    if (hr == S_OK) hr = add_field(r, 1, L"n", of_vt(VT_I4));
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(r);
    if (hr == S_OK) hr = new_type(l, L"Far", TKIND_RECORD, &GUID_Far, &r);
    if (hr == S_OK) hr = add_field(r, 0, L"far_one", far_one);
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(r);
    if (hr == S_OK) hr = new_type(l, L"Fails", TKIND_INTERFACE, &GUID_Fails, &t);
    // The first three stand for IUnknown's.
    for (int i = 0; i < 4 && hr == S_OK; i++) {
        ELEMDESC param;
        FUNCDESC f;
        LPOLESTR two_names[2] = {names[i][0], names[i][1]};
        memset(&f, 0, sizeof f), memset(&param, 0, sizeof param);
        param.tdesc.vt = VT_PTR, param.tdesc.lptdesc = &of_text, param.paramdesc.wParamFlags = PARAMFLAG_FOUT | PARAMFLAG_FRETVAL;
        f.memid = 1 + i, f.funckind = FUNC_PUREVIRTUAL, f.invkind = INVOKE_FUNC, f.callconv = CC_STDCALL, f.cParams = 1, f.lprgelemdescParam = &param;
        f.elemdescFunc.tdesc.vt = VT_HRESULT;
        hr = ICreateTypeInfo_AddFuncDesc(t, i, &f);
        if (hr == S_OK) hr = ICreateTypeInfo_SetFuncAndParamNames(t, i, two_names, 2);
    }
    if (hr == S_OK) hr = ICreateTypeInfo_LayOut(t);
    if (hr == S_OK) hr = ICreateTypeLib2_SaveAllChanges(l);
    if (hr != S_OK) printf("the odd library: %08lx\n", (unsigned long)hr), ExitProcess(3);
    DROP(l);
    return load(file);
}
/// A record with an address has no description, and an array of objects is none.
static void odd_fields(void) {
    IRecordInfo *r = NULL;
    ULONG size = 0;
    VARIANT v;
    result("an-address", GetRecordInfoFromTypeInfo(type_of(odd_library(), &GUID_Far), &r), TYPE_E_UNSUPFORMAT);
    result("describe", GetRecordInfoFromTypeInfo(type_of(odd_library(), &GUID_Odd), &r), S_OK);
    IRecordInfo_GetSize(r, &size), expect("size", size == sizeof(Odd));
    Odd *odd = IRecordInfo_RecordCreate(r);
    odd->n = 7;
    for (int i = 0; i < 2; i++) {
        SAFEARRAY *a = SafeArrayCreateVector(VT_DISPATCH, 0, 1);
        v = var(VT_ARRAY | VT_DISPATCH, a);
        result("put-an-array", IRecordInfo_PutField(r, INVOKE_PROPERTYPUT, odd, L"objects", &v), S_OK);
        expect("a-copy", odd->objects && odd->objects != a);
        SafeArrayDestroy(a);
    }
    expect("nothing-beside-it", odd->n == 7);
    result("destroy", IRecordInfo_RecordDestroy(r, odd), S_OK);
}
static HRESULT fail_answer;
static HRESULT STDMETHODCALLTYPE fails_it(void *o UNUSED, BSTR *p) { return *p = NULL, fail_answer; }
static const void *const fails_vtbl[] = {obj_qi, obj_addref, obj_release, fails_it};
/// The result of a method that fails is empty.
static void failed_invoke(void) {
    ITypeInfo *t = type_of(odd_library(), &GUID_Fails);
    Obj object = {fails_vtbl, "fails", 1, NULL};
    VARIANT v = var(VT_I4, (void *)43);
    DISPPARAMS none = {NULL, NULL, 0, 0};
    fail_answer = E_ACCESSDENIED;
    result("it-fails", ITypeInfo_Invoke(t, &object, 4, DISPATCH_METHOD, &none, &v, NULL, NULL), DISP_E_EXCEPTION);
    expect("nothing", v.vt == VT_EMPTY);
    fail_answer = S_OK;
    result("it-works", ITypeInfo_Invoke(t, &object, 4, DISPATCH_METHOD, &none, &v, NULL, NULL), S_OK);
    expect("a-text", v.vt == VT_BSTR && !v.bstrVal);
}
static void has_constants(const char *what, ITypeInfo *t) {
    char line[60];
    for (int i = 0; i < 2; i++) {
        VARDESC *d = NULL;
        ITypeInfo_GetVarDesc(t, i, &d);
        snprintf(line, sizeof line, "%s-%s", what, i ? "an-empty-text" : "no-text");
        expect(line, d && d->lpvarValue->vt == VT_BSTR && !d->lpvarValue->bstrVal == !i);
        if (d) ITypeInfo_ReleaseVarDesc(t, d);
    }
}
/// A constant without a text has none, and one of no letters has that.
static void no_texts(void) {
    const WCHAR *file = temp_name(L"minwine typed constants.tlb");
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *t = NULL;
    ITypeInfo *seen = NULL;
    CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    new_type(l, L"Constants", TKIND_MODULE, &GUID_Thing, &t);
    for (int i = 0; i < 2; i++) {
        VARDESC d;
        VARIANT v = var(VT_BSTR, i ? SysAllocString(L"") : NULL);
        memset(&d, 0, sizeof d);
        d.memid = 20 + i, d.varkind = VAR_CONST, d.elemdescVar.tdesc.vt = VT_BSTR, d.lpvarValue = &v;
        result("add", ICreateTypeInfo_AddVarDesc(t, i, &d), S_OK);
        ICreateTypeInfo_SetVarName(t, i, i ? (WCHAR *)L"empty" : (WCHAR *)L"none");
    }
    result("lay-out", ICreateTypeInfo_LayOut(t), S_OK);
    ICreateTypeInfo_QueryInterface(t, &IID_ITypeInfo, (void **)&seen);
    has_constants("made", seen);
    result("save", ICreateTypeLib2_SaveAllChanges(l), S_OK);
    has_constants("loaded", type_of(load(file), &GUID_Thing));
}

// Functions with a record or a C array as a value, which `ITypeInfo::Invoke` does not
// call (native run D29).
enum { GIVES_SMALL = 3, GIVES_LARGE, TAKES_SMALL, TAKES_LARGE, TAKES_ARRAY, TAKES_TO_ARRAY, GIVES_ARRAY, GIVES_WRONG, VALUED };
static int times_called;
static ULONGLONG __cdecl value_method(void *o UNUSED, void *a UNUSED, void *b UNUSED) { return times_called++, 0; }
static const void *const value_vtbl[] = {obj_qi, obj_addref, obj_release, value_method, value_method, value_method, value_method, value_method, value_method, value_method, value_method};
static Obj value_object = {value_vtbl, "valued", 1, NULL};
static ITypeInfo *values_type;
static IRecordInfo *small_info, *large_info;
DEFINE_GUID(GUID_Small, 0x5a1c0df0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Large, 0x5a1c0df1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Values, 0x5a1c0df2, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
typedef struct {
    LONG n[6];
} Numbers;
static TYPEDESC record_in(ICreateTypeInfo *t, ICreateTypeInfo *r) {
    TYPEDESC d = of_vt(VT_USERDEFINED);
    ITypeInfo *seen = NULL;
    ICreateTypeInfo_QueryInterface(r, &IID_ITypeInfo, (void **)&seen), ICreateTypeInfo_AddRefTypeInfo(t, seen, &d.hreftype);
    DROP(seen);
    return d;
}
/// A record of one number, one of a C array of six, and the interface.
static void values_library(void) {
    static ARRAYDESC three = {.cDims = 1, .rgbounds = {{3, 0}}}, six = {.cDims = 1, .rgbounds = {{6, 4}}};
    const WCHAR *file = temp_name(L"minwine typed values.tlb");
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *one_of = NULL, *six_of = NULL, *t = NULL;
    TYPEDESC array = of_vt(VT_CARRAY), to_array = of_vt(VT_PTR), number = of_vt(VT_I4);
    three.tdescElem = six.tdescElem = number, array.lpadesc = &six;
    CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    new_type(l, L"Small", TKIND_RECORD, &GUID_Small, &one_of), add_field(one_of, 0, L"n", number), ICreateTypeInfo_LayOut(one_of);
    new_type(l, L"Large", TKIND_RECORD, &GUID_Large, &six_of), add_field(six_of, 0, L"n", array), ICreateTypeInfo_LayOut(six_of);
    new_type(l, L"Values", TKIND_INTERFACE, &GUID_Values, &t);
    array.lpadesc = &three, to_array.lptdesc = &array;
    const TYPEDESC one_number = record_in(t, one_of), six_numbers = record_in(t, six_of);
    for (int i = 0; i < VALUED; i++) {
        const TYPEDESC given = i == GIVES_SMALL ? one_number : i == GIVES_LARGE ? six_numbers : i == GIVES_ARRAY || i == GIVES_WRONG ? array : number;
        const TYPEDESC taken = i == TAKES_SMALL ? one_number : i == TAKES_LARGE ? six_numbers : i == TAKES_ARRAY ? array : i == TAKES_TO_ARRAY ? to_array : number;
        ELEMDESC param = {.tdesc = taken};
        FUNCDESC f = {.memid = 20 + i, .funckind = FUNC_PUREVIRTUAL, .invkind = INVOKE_FUNC, .callconv = CC_CDECL, .cParams = 1, .lprgelemdescParam = &param, .elemdescFunc.tdesc = given};
        WCHAR name[8], *all[] = {name, (WCHAR *)L"x"};
        swprintf(name, 8, L"M%d", i);
        if (ICreateTypeInfo_AddFuncDesc(t, i, &f) != S_OK || ICreateTypeInfo_SetFuncAndParamNames(t, i, all, 2) != S_OK) expect("a-function", 0);
    }
    result("the-library", ICreateTypeLib2_SaveAllChanges(l), S_OK);
    ITypeLib *in = load(file);
    values_type = type_of(in, &GUID_Values);
    result("one-number", GetRecordInfoFromTypeInfo(type_of(in, &GUID_Small), &small_info), S_OK);
    result("six-numbers", GetRecordInfoFromTypeInfo(type_of(in, &GUID_Large), &large_info), S_OK);
}
static void refused(const char *what, int method, VARIANT arg, HRESULT want, UINT argument) {
    char line[80];
    VARIANT v = var(VT_I4, (void *)77);
    DISPPARAMS p = {&arg, NULL, 1, 0};
    EXCEPINFO e;
    UINT wrong = 77;
    memset(&e, 0, sizeof e), times_called = 0;
    result(what, ITypeInfo_Invoke(values_type, &value_object, 20 + method, DISPATCH_METHOD, &p, &v, &e, &wrong), want);
    snprintf(line, sizeof line, "%s:-not-called", what), expect(line, !times_called);
    snprintf(line, sizeof line, "%s:-the-result", what), expect(line, v.vt == VT_I4 && v.lVal == 77);
    snprintf(line, sizeof line, "%s:-argument-%u", what, wrong), expect(line, wrong == argument);
}
static VARIANT a_record(IRecordInfo *info, void *r) {
    VARIANT v = var(VT_RECORD, r);
    V_RECORDINFO(&v) = info;
    return v;
}
static void records_by_value(void) {
    LONG one_number = 5;
    Numbers numbers = {{1, 2, 3, 4, 5, 6}};
    const VARIANT n = var(VT_I4, (void *)7);
    values_library();
    refused("gives-one-number", GIVES_SMALL, n, E_INVALIDARG, 77), refused("gives-six", GIVES_LARGE, n, E_INVALIDARG, 77);
    refused("takes-one-number", TAKES_SMALL, a_record(small_info, &one_number), DISP_E_BADVARTYPE, 0);
    refused("takes-six", TAKES_LARGE, a_record(large_info, &numbers), DISP_E_BADVARTYPE, 0);
    refused("takes-no-number", TAKES_SMALL, n, DISP_E_BADVARTYPE, 0);
    VARIANT arg = n, v = var(VT_I4, (void *)77), *args[] = {&arg};
    VARTYPE type = VT_I4;
    times_called = 0;
    result("DispCallFunc", DispCallFunc(&value_object, GIVES_LARGE * sizeof(void *), CC_CDECL, VT_RECORD, 1, &type, args, &v), E_INVALIDARG);
    expect("does-not-call", !times_called && v.vt == VT_I4 && v.lVal == 77);
}
static void arrays_by_value(void) {
    LONG numbers[] = {1, 2, 3};
    const VARIANT n = var(VT_I4, (void *)7), by_reference = var(VT_BYREF | VT_I4, numbers);
    values_library();
    refused("takes-numbers", TAKES_ARRAY, n, DISP_E_BADVARTYPE, 77), refused("takes-numbers-by-reference", TAKES_ARRAY, by_reference, DISP_E_BADVARTYPE, 77);
    refused("takes-a-pointer-to-numbers", TAKES_TO_ARRAY, by_reference, DISP_E_BADVARTYPE, 77);
    refused("gives-numbers", GIVES_ARRAY, n, DISP_E_BADVARTYPE, 77);
    // What is wrong with an argument is said first.
    refused("gives-numbers-for-an-array", GIVES_WRONG, var(VT_ARRAY | VT_I4, SafeArrayCreateVector(VT_I4, 0, 1)), DISP_E_TYPEMISMATCH, 0);
}
/// A C array in a record as it is: how its elements lie, and where.
static void array_as_it_is(void) {
    Numbers numbers = {{1, 2, 3, 4, 5, 6}};
    VARIANT v = var(VT_EMPTY, NULL), again = v, n = var(VT_I4, (void *)7);
    void *at = NULL;
    LONG low = 0, high = 0;
    values_library();
    const ULONG r = refs(large_info);
    result("get", IRecordInfo_GetFieldNoCopy(large_info, &numbers, L"n", &v, &at), S_OK);
    expect("where", at == &numbers), expect("an-array", v.vt == (VT_BYREF | VT_ARRAY | VT_I4));
    if (v.vt != (VT_BYREF | VT_ARRAY | VT_I4)) return;
    const SAFEARRAY *a = *v.pparray;
    expect("without-elements", a->cDims == 1 && !a->pvData && !a->cLocks && a->cbElements == 4 && !a->fFeatures);
    SafeArrayGetLBound(*v.pparray, 1, &low), SafeArrayGetUBound(*v.pparray, 1, &high), expect("its-bounds", low == 4 && high == 9);
    IRecordInfo_GetFieldNoCopy(large_info, &numbers, L"n", &again, &at), expect("the-same", again.pparray == v.pparray && refs(large_info) == r);
    result("put", IRecordInfo_PutField(large_info, INVOKE_PROPERTYPUT, &numbers, L"n", &n), E_INVALIDARG);
    result("put-itself", IRecordInfo_PutFieldNoCopy(large_info, INVOKE_PROPERTYPUT, &numbers, L"n", &n), E_INVALIDARG);
    // What a program puts in the descriptor stays the program's.
    a = NULL, (*v.pparray)->pvData = &numbers;
    IRecordInfo_Release(large_info), expect("untouched", numbers.n[0] == 1 && numbers.n[5] == 6);
}

// Functions that are given an address, and one that returns a CY as a method of a
// COM object does: in a place that comes after `this`.
enum { TO_LONG, TO_INT, TO_TEXT, TO_ANY, GIVES_CY, PLACED };
static const void *place;
static HRESULT STDMETHODCALLTYPE sets_number(Obj *o, LONG *p) {
    (void)o, place = p;
    return *p += 1, S_OK;
}
static HRESULT STDMETHODCALLTYPE sets_text(Obj *o, BSTR *p) {
    (void)o, place = p;
    return SysReAllocString(p, L"another") ? S_OK : E_OUTOFMEMORY;
}
static HRESULT STDMETHODCALLTYPE sets_any(Obj *o, VARIANT *p) {
    (void)o, place = p;
    VariantClear(p);
    return p->vt = VT_I4, p->lVal = 8, S_OK;
}
static CY *STDMETHODCALLTYPE gives_cy(Obj *o, CY *p) {
    (void)o;
    return p->int64 = 12345, p;
}
static const void *const placed_vtbl[] = {obj_qi, obj_addref, obj_release, sets_number, sets_number, sets_text, sets_any, gives_cy};
static Obj placed_object = {placed_vtbl, "placed", 1, NULL};
static ITypeInfo *placed_type;
DEFINE_GUID(GUID_Placed, 0x5a1c0df3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
static HREFTYPE standard_base(ICreateTypeInfo *t, REFIID iid) {
    static ITypeLib *standard;
    ITypeInfo *base = NULL;
    HREFTYPE h = 0;
    if (!standard) LoadTypeLibEx(L"stdole2.tlb", REGKIND_NONE, &standard);
    if (ITypeLib_GetTypeInfoOfGuid(standard, iid, &base) == S_OK) ICreateTypeInfo_AddRefTypeInfo(t, base, &h);
    DROP(base);
    return h;
}
static void placed_library(void) {
    static const VARTYPE to[] = {VT_I4, VT_INT, VT_BSTR, VT_VARIANT};
    const WCHAR *file = temp_name(L"minwine typed places.tlb");
    ICreateTypeLib2 *l = NULL;
    ICreateTypeInfo *t = NULL;
    CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, file, &l);
    new_type(l, L"Placed", TKIND_INTERFACE, &GUID_Placed, &t), ICreateTypeInfo_AddImplType(t, 0, standard_base(t, &IID_IUnknown));
    for (int i = 0; i < PLACED; i++) {
        TYPEDESC of = of_vt(i < GIVES_CY ? to[i] : VT_I4);
        ELEMDESC param = {.tdesc = {.lptdesc = &of, .vt = VT_PTR}};
        FUNCDESC f = {.memid = 20 + i, .funckind = FUNC_PUREVIRTUAL, .invkind = INVOKE_FUNC, .callconv = CC_STDCALL, .cParams = i < GIVES_CY, .lprgelemdescParam = &param, .elemdescFunc.tdesc = of_vt(i < GIVES_CY ? VT_HRESULT : VT_CY)};
        WCHAR name[8], *all[] = {name, (WCHAR *)L"x"};
        swprintf(name, 8, L"P%d", i);
        if (ICreateTypeInfo_AddFuncDesc(t, i, &f) != S_OK || ICreateTypeInfo_SetFuncAndParamNames(t, i, all, 1 + f.cParams) != S_OK) expect("a-function", 0);
    }
    result("the-library", ICreateTypeLib2_SaveAllChanges(l), S_OK);
    placed_type = type_of(load(file), &GUID_Placed);
}
static HRESULT give_a_place(int method, VARIANT *arg, UINT *wrong) {
    DISPPARAMS p = {arg, NULL, 1, 0};
    place = NULL, *wrong = 77;
    return ITypeInfo_Invoke(placed_type, &placed_object, 20 + method, DISPATCH_METHOD, &p, NULL, NULL, wrong);
}
/// A pointer to a number is the address of a VT_I4 only, an INT's as well
/// (native run D32).
static void which_references(void) {
    LONG n = 5;
    UINT wrong;
    VARIANT as_int = var(VT_BYREF | VT_INT, &n), as_long = var(VT_BYREF | VT_I4, &n);
    placed_library();
    for (int i = TO_LONG; i <= TO_INT; i++) {
        result(i ? "a-VT_INT-for-an-INT" : "a-VT_INT-for-a-LONG", give_a_place(i, &as_int, &wrong), DISP_E_TYPEMISMATCH);
        expect("not-called", !place && n == 5 + i && wrong == 0);
        result(i ? "a-VT_I4-for-an-INT" : "a-VT_I4-for-a-LONG", give_a_place(i, &as_long, &wrong), S_OK);
        expect("the-place", place == &n && n == 6 + i);
    }
}
/// What a function writes where a value was given does not reach the program's
/// VARIANT (native runs D32 and D33).
static void values_for_pointers(void) {
    UINT wrong;
    VARIANT n = var(VT_I4, (void *)5), text = var(VT_BSTR, SysAllocString(L"mine"));
    const BSTR mine = text.bstrVal;
    placed_library();
    result("a-number", give_a_place(TO_LONG, &n, &wrong), S_OK), expect("a-copy", place && place != &n.lVal && n.lVal == 5);
    result("a-text", give_a_place(TO_TEXT, &text, &wrong), S_OK), expect("a-copy-of-it", place && place != &text.bstrVal && text.bstrVal == mine && !wcscmp(mine, L"mine"));
    result("a-VARIANT", give_a_place(TO_ANY, &text, &wrong), S_OK), expect("a-copy-of-that", place && place != &text && text.vt == VT_BSTR && text.bstrVal == mine && !wcscmp(mine, L"mine"));
    VARIANT reference = var(VT_BYREF | VT_VARIANT, &n);
    result("a-reference", give_a_place(TO_ANY, &reference, &wrong), S_OK), expect("the-VARIANT-itself", place == &n && n.vt == VT_I4 && n.lVal == 8);
}
static void given_from_nowhere(void) {
    DISPPARAMS p = {(VARIANT *)nowhere, NULL, 1, 0};
    ITypeInfo_Invoke(placed_type, &placed_object, 20 + TO_LONG, DISPATCH_METHOD, &p, NULL, NULL, NULL);
}
/// Arguments that are not there: the crash comes before there is something to lose.
static void arguments_nowhere(void) {
    placed_library();
    caught("a first crash", crashes);
    const int before = heap_blocks();
    const ULONG r = refs(placed_type);
    caught("its-argument", given_from_nowhere);
    ours("nothing-lost", heap_blocks() == before && refs(placed_type) == r);
}
/// A method's CY comes in a place, as every structure does (native run D33).
static void a_cy_result(void) {
    VARIANT v = var(VT_EMPTY, NULL);
    DISPPARAMS none = {NULL, NULL, 0, 0};
    placed_library();
    result("it-gives", ITypeInfo_Invoke(placed_type, &placed_object, 20 + GIVES_CY, DISPATCH_METHOD, &none, &v, NULL, NULL), S_OK);
    expect("the-amount", v.vt == VT_CY && v.cyVal.int64 == 12345);
}
DEFINE_GUID(GUID_Stood, 0x5a1c0df4, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
DEFINE_GUID(GUID_Stands, 0x5a1c0df5, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
/// A dispinterface stands for an interface, which is no base of it, or it has
/// functions of its own (native run D32).
static void interface_beside(void) {
    WCHAR *one_name[] = {(WCHAR *)L"DoIt"};
    for (int own = 0; own < 2; own++) {
        ICreateTypeLib2 *l = NULL;
        ICreateTypeInfo *face = NULL, *d = NULL;
        ITypeInfo *seen = NULL;
        TYPEATTR *a = NULL;
        HREFTYPE h = 0;
        INT flags = 77;
        MEMBERID id = 77;
        FUNCDESC f = {.memid = 1, .funckind = FUNC_PUREVIRTUAL, .invkind = INVOKE_FUNC, .callconv = CC_STDCALL, .elemdescFunc.tdesc = of_vt(VT_HRESULT)};
        CreateTypeLib2(sizeof(void *) == 8 ? SYS_WIN64 : SYS_WIN32, temp_name(L"minwine typed stands.tlb"), &l);
        new_type(l, L"Face", TKIND_INTERFACE, &GUID_Stood, &face), ICreateTypeInfo_AddImplType(face, 0, standard_base(face, &IID_IDispatch));
        ICreateTypeInfo_AddFuncDesc(face, 0, &f), ICreateTypeInfo_SetFuncAndParamNames(face, 0, one_name, 1);
        new_type(l, L"Stands", TKIND_DISPATCH, &GUID_Stands, &d), ICreateTypeInfo_AddImplType(d, 0, standard_base(d, &IID_IDispatch));
        ICreateTypeInfo_AddImplType(d, 1, record_in(d, face).hreftype);
        f.funckind = FUNC_DISPATCH, f.memid = 2, f.elemdescFunc.tdesc = of_vt(VT_VOID);
        if (own) result("its-own", ICreateTypeInfo_AddFuncDesc(d, 0, &f), S_OK);
        result(own ? "both" : "stands", ICreateTypeInfo_LayOut(d), own ? TYPE_E_BADMODULEKIND : S_OK);
        if (own) return;
        ICreateTypeInfo_QueryInterface(d, &IID_ITypeInfo, (void **)&seen);
        result("attributes", ITypeInfo_GetTypeAttr(seen, &a), S_OK), expect("one-base", a && a->cImplTypes == 1);
        result("the-first", ITypeInfo_GetRefTypeOfImplType(seen, 0, &h), S_OK), result("the-second", ITypeInfo_GetRefTypeOfImplType(seen, 1, &h), TYPE_E_ELEMENTNOTFOUND);
        result("its-flags", ITypeInfo_GetImplTypeFlags(seen, 1, &flags), TYPE_E_ELEMENTNOTFOUND);
        result("the-interface's-name", ITypeInfo_GetIDsOfNames(seen, one_name, 1, &id), S_OK), expect("its-number", id == 1);
    }
}

static const Part parts[] = {
    {"wide-names", wide_names, 0},
    {"widths", as_others_see_it, 0},
    {"load-race", load_race, 0},
    {"function-race", function_race, 1},
    {"crash-in-ids", crash_in_ids, 1},
    {"nowhere-to-go", nowhere_to_go, 0},
    {"clear-again", clear_again, 1},
    {"put-order", put_order, 0},
    {"put-crash", put_crash, 1},
    {"put-changing", put_changing, 1},
    {"text-twice", text_twice, 0},
    {"put-objects", put_objects, 0},
    {"references", refers, 0},
    {"puts-references", puts_references, 0},
    {"odd-fields", odd_fields, 0},
    {"failed-invoke", failed_invoke, 0},
    {"no-texts", no_texts, 0},
    {"records-by-value", records_by_value, 0},
    {"arrays-by-value", arrays_by_value, 0},
    {"array-as-it-is", array_as_it_is, 0},
    {"which-references", which_references, 0},
    {"values-for-pointers", values_for_pointers, 0},
    {"arguments-nowhere", arguments_nowhere, 0},
    {"a-cy", a_cy_result, 0},
    {"stands-for", interface_beside, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
