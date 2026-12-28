// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1493: what the typing of oleaut32's type libraries found. Each part
// runs in a process of its own, which has twenty seconds (m11_typed.h).
#include "m11_typed_typelib.h"

static void *const nowhere = (void *)16;

// ------------------------------------------------------------ libraries

/// The names of two files that differ in a letter's width are two files, and the
/// case of a name makes no other one.
static void wide_names(void) {
    WCHAR other[MAX_PATH];
    const WCHAR *a = temp_name(L"minwine typed A.tlb"), *b = temp_name(L"minwine typed \xFF21.tlb");
    ICreateTypeLib2 *la = new_library(a, L"Narrow", NULL), *lb = new_library(b, L"Wide", NULL);
    result("save-one", ICreateTypeLib2_SaveAllChanges(la), S_OK);
    result("save-other", ICreateTypeLib2_SaveAllChanges(lb), S_OK);
    DROP(la);
    DROP(lb);
    ITypeLib *x = load(a), *y = load(b), *z;
    BSTR n = NULL, w = NULL;
    ITypeLib_GetDocumentation(x, -1, &n, NULL, NULL, NULL);
    ITypeLib_GetDocumentation(y, -1, &w, NULL, NULL, NULL);
    expect("the-first-file", n && !wcscmp(n, L"Narrow"));
    expect("the-other-file", w && !wcscmp(w, L"Wide"));
    wcscpy(other, a);
    CharUpperW(other);
    z = load(other);
    expect("case-is-nothing", z == x);
    DROP(x);
    DROP(y);
    DROP(z);
    DeleteFileW(a), DeleteFileW(b);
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

static const Part parts[] = {
    {"wide-names", wide_names, 0},
    {"load-race", load_race, 0},
    {"function-race", function_race, 1},
    {"crash-in-ids", crash_in_ids, 1},
    {"nowhere-to-go", nowhere_to_go, 0},
    {"clear-again", clear_again, 1},
    {"put-order", put_order, 0},
    {"put-crash", put_crash, 1},
    {"put-changing", put_changing, 1},
    {"text-twice", text_twice, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
