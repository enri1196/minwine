// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1489: what the typing of oleaut32 found. Each part runs in a process
// of its own, which has twenty seconds (m11_typed.h).
//
// What the values do while an object of the program's is added to or released
// is as native runs D11 (52180115920) and D12 (52181547404) have it, and all of
// it was asked again in D15 (52184841496).
#include "m11_typed.h"
#include <oleauto.h>

#define COUNT(a) (sizeof(a) / sizeof *(a))

// ------------------------------------------------------------ an object and a record's description

/// What was called.
static char calls[600];
static void said(const char *what) {
    if (strlen(calls) + strlen(what) + 2 < sizeof calls) strcat(strcat(calls, *calls ? " " : ""), what);
}
/// The program's code was called like this since the last time.
static void called(const char *what, const char *want) {
    printf("%s: %s", what, strcmp(calls, want) ? "FAIL" : "ok\n");
    if (strcmp(calls, want)) printf(" (%s, not %s)\n", *calls ? calls : "nothing", want), fails++;
    fflush(stdout);
    *calls = 0;
}

/// What Windows loses we do not.
static void called_or_lost(const char *what, const char *want, int lost) {
    char ours_too[60];
    snprintf(ours_too, sizeof ours_too, "%s two-", want);
    if (lost && !strcmp(calls, ours_too)) printf("%s: released\n", what), *calls = 0;
    else called(what, want);
}

typedef struct {
    const void *vtbl;
    const char *name;
    LONG count;
    void (*released)(void);
} Obj;
static HRESULT STDMETHODCALLTYPE obj_qi(Obj *o, REFIID iid, void **out) {
    const int known = IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, &IID_IDispatch);
    *out = known ? o : NULL;
    if (known) InterlockedIncrement(&o->count);
    return known ? S_OK : E_NOINTERFACE;
}
static void says(const Obj *o, const char *what) {
    char b[20];
    snprintf(b, sizeof b, "%s%s", o->name, what), said(b);
}
static ULONG STDMETHODCALLTYPE obj_addref(Obj *o) { return says(o, "+"), InterlockedIncrement(&o->count); }
static ULONG STDMETHODCALLTYPE obj_release(Obj *o) {
    says(o, "-");
    ULONG n = InterlockedDecrement(&o->count);
    once(&o->released);
    return n;
}
static HRESULT STDMETHODCALLTYPE obj_no(void) { return E_NOTIMPL; }
static const void *const obj_vtbl[] = {obj_qi, obj_addref, obj_release, obj_no, obj_no, obj_no, obj_no};
static Obj one = {obj_vtbl, "one", 1, NULL}, two = {obj_vtbl, "two", 1, NULL};
#define UNK(o) ((IUnknown *)&(o))

typedef struct {
    int a, b;
} Rec;
static HRESULT STDMETHODCALLTYPE rec_clear(void *o UNUSED, Rec *r) { return said("clear"), *r = (Rec){0, 0}, S_OK; }
static HRESULT STDMETHODCALLTYPE rec_copy(void *o UNUSED, Rec *from, Rec *to) {
    return said(to->a || to->b ? "copy-over" : "copy"), *to = *from, S_OK;
}
static HRESULT STDMETHODCALLTYPE rec_size(void *o UNUSED, ULONG *n) { return *n = sizeof(Rec), S_OK; }
static HRESULT STDMETHODCALLTYPE rec_no(void) { return said("other"), E_NOTIMPL; }
static const void *const rec_vtbl[] = {obj_qi, obj_addref, obj_release, rec_no, rec_clear, rec_copy, rec_no, rec_no, rec_size, rec_no,
                                       rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no, rec_no};
static Obj info = {rec_vtbl, "info", 1, NULL};
#define INFO ((IRecordInfo *)&info)

static VARIANT var(VARTYPE t, void *p) {
    VARIANT v;
    VariantInit(&v);
    v.vt = t, v.byref = p;
    return v;
}
static VARIANT record(void *r) {
    VARIANT v = var(VT_RECORD, r);
    // The description is the union's second pointer.
    ((void **)&v.llVal)[1] = INFO;
    return v;
}
static SAFEARRAY *of_type(VARTYPE t, ULONG n) {
    SAFEARRAYBOUND b = {n, 0};
    return SafeArrayCreateEx(t, 1, &b, t == VT_RECORD ? INFO : NULL);
}
static void crashes(void) { *(volatile int *)16 = 1; }
static void *const nowhere = (void *)16;

// ------------------------------------------------------------ VARIANTs

static VARIANT again;
static HRESULT inner;
static void clears_again(void) { inner = VariantClear(&again); }
static void clears(void) { VariantClear(&again); }
/// The object of a VARIANT that is cleared clears it too: it is empty by then.
static void clear_again(void) {
    again = var(VT_UNKNOWN, &one), one.released = clears_again, inner = E_PENDING;
    result("clear", VariantClear(&again), S_OK);
    result("clear-meanwhile", inner, S_OK);
    expect("released-once", one.count == 0);

    SAFEARRAY *a = of_type(VT_UNKNOWN, 2);
    LONG i = 0;
    one.count = 1, SafeArrayPutElement(a, &i, UNK(one));
    again = var(VT_ARRAY | VT_UNKNOWN, a), one.released = clears_again, inner = E_PENDING;
    result("clear-array", VariantClear(&again), S_OK);
    result("clear-array-meanwhile", inner, S_OK);
    expect("element-released-once", one.count == 1);
}
/// A VARIANT is empty when its object's Release crashes, and the pointer stays.
static void clear_crash(void) {
    again = var(VT_UNKNOWN, &one), one.released = crashes;
    caught("a crash in Release", clears);
    expect("empty-after", again.vt == VT_EMPTY && again.punkVal == UNK(one));
    result("clear-again", VariantClear(&again), S_OK);
    expect("released-once", one.count == 0);
}
/// A record is cleared by its description, and its block is oleaut32's.
static void records(void) {
    Rec *r = CoTaskMemAlloc(sizeof *r);
    *r = (Rec){5, 5};
    VARIANT v = record(r), c = var(VT_EMPTY, NULL);
    result("copy", VariantCopy(&c, &v), S_OK);
    called("copy-calls", "copy info+");
    expect("another-block", c.byref != v.byref && ((Rec *)c.byref)->a == 5);
    again = c, info.released = clears_again;
    result("clear", VariantClear(&again), S_OK);
    called("clear-calls", "clear info-");
    v.vt = VT_RECORD, info.released = NULL;
    result("clear-first", VariantClear(&v), S_OK);
    called("clear-first-calls", "clear info-");
    v = record(NULL);
    result("clear-none", VariantClear(&v), S_OK);
    called("clear-none-calls", "info-");
}
/// A destination that cannot be cleared: the source is not touched.
static void refused(void) {
    static const VARTYPE unknown[] = {0x7FFF, 15, VT_BYREF, VT_VECTOR | VT_I4};
    VARIANT s = var(VT_UNKNOWN, &one);
    for (size_t i = 0; i < COUNT(unknown); i++) {
        VARIANT d = var(unknown[i], &two);
        result("copy", VariantCopy(&d, &s), DISP_E_BADVARTYPE);
        result("copy-ind", VariantCopyInd(&d, &s), DISP_E_BADVARTYPE);
        expect("as-it-was", d.vt == unknown[i] && d.byref == &two);
    }
    SAFEARRAY *a = of_type(VT_I4, 1);
    SafeArrayLock(a);
    VARIANT d = var(VT_ARRAY | VT_I4, a);
    result("copy-over-locked", VariantCopy(&d, &s), DISP_E_ARRAYISLOCKED);
    called("nothing-called", "");
}
static void copies_nowhere(void) {
    VARIANT s = var(VT_UNKNOWN, &one);
    VariantCopy(nowhere, &s);
}
static void copy_nowhere(void) {
    caught("no destination", copies_nowhere);
    expect("no-reference-lost", one.count == 1);
}

static int is_empty(BSTR b) { return b && !SysStringByteLen(b); }
/// NULL is the empty string, and a copy of a VARIANT has one that is not NULL.
static void null_texts(void) {
    BSTR none = NULL, out = NULL;
    VARIANT in = var(VT_BSTR, NULL), d, by[] = {in, var(VT_BSTR | VT_BYREF, &none), var(VT_VARIANT | VT_BYREF, &in)};
    for (size_t i = 0; i < COUNT(by); i++) {
        VariantInit(&d);
        result("copy-ind", VariantCopyInd(&d, &by[i]), S_OK);
        expect("copy-ind-empty", d.vt == VT_BSTR && is_empty(d.bstrVal));
        VariantClear(&d);
        if (i == 2) break;
        result("change", VariantChangeType(&d, &by[i], 0, VT_BSTR), S_OK);
        expect("change-empty", d.vt == VT_BSTR && is_empty(d.bstrVal));
        VariantClear(&d);
    }
    result("copy", VariantCopy(&d, &in), S_OK);
    expect("copy-empty", d.vt == VT_BSTR && is_empty(d.bstrVal));

    LONG i = 1;
    SAFEARRAY *a = of_type(VT_BSTR, 2), *c = NULL, *v = of_type(VT_VARIANT, 2);
    result("put-null", SafeArrayPutElement(a, &i, NULL), S_OK);
    expect("put-stays-null", !((BSTR *)a->pvData)[1]);
    result("get-null", SafeArrayGetElement(a, &i, &out), S_OK);
    expect("get-empty", is_empty(out));
    result("array-copy", SafeArrayCopy(a, &c), S_OK);
    expect("array-copy-stays-null", !((BSTR *)c->pvData)[1]);
    result("put-variant", SafeArrayPutElement(v, &i, &in), S_OK);
    expect("put-variant-empty", is_empty(((VARIANT *)v->pvData)[1].bstrVal));
    ((VARIANT *)v->pvData)[0] = in;
    result("array-of-variants", SafeArrayCopy(v, &c), S_OK);
    expect("array-of-variants-empty", is_empty(((VARIANT *)c->pvData)[0].bstrVal));
}
static void odd_texts(void) {
    BSTR odd = SysAllocStringByteLen("a\0b", 3), even = SysAllocStringLen(L"a", 1), same = SysAllocStringByteLen("a\0b", 3);
    BSTR byte = SysAllocStringByteLen("a", 1);
    result("odd-greater", VarBstrCmp(odd, even, 0, 0), VARCMP_GT);
    result("even-less", VarBstrCmp(even, odd, 0, 0), VARCMP_LT);
    result("odd-same", VarBstrCmp(odd, same, 0, 0), VARCMP_EQ);
    result("one-byte-none", VarBstrCmp(byte, NULL, 0, 0), VARCMP_GT);
    result("one-byte-one-unit", VarBstrCmp(byte, even, 0, 0), VARCMP_LT);
    result("odd-in-english", VarBstrCmp(odd, even, 0x409, 0), VARCMP_EQ);
}

// ------------------------------------------------------------ arrays

static SAFEARRAY *hurt;
static LONG at_zero;
static void destroys(void) { SafeArrayDestroy(hurt); }
static ULONG locks_then;
static void looks_at_locks(void) { locks_then = hurt->cLocks; }
/// An array is not locked while its elements are let go: after a crash in one's
/// Release the program can destroy it still.
static void destroy_unlocked(void) {
    hurt = of_type(VT_UNKNOWN, 2);
    SafeArrayPutElement(hurt, &at_zero, UNK(one));
    one.released = looks_at_locks, locks_then = 99;
    SAFEARRAYBOUND none = {0, 0}, some = {2, 0};
    result("redim", SafeArrayRedim(hurt, &none), S_OK);
    expect("redim-unlocked", locks_then == 0);
    SafeArrayRedim(hurt, &some);
    SafeArrayPutElement(hurt, &at_zero, UNK(one));
    one.released = crashes;
    caught("a crash in Release", destroys);
    expect("no-lock-stays", hurt->cLocks == 0);
    result("destroy-then", SafeArrayDestroy(hurt), S_OK);
}
/// The description of the records is held while one of them is put or got: the
/// array may lose it meanwhile.
static void record_elements(void) {
    Rec r = {5, 5};
    SAFEARRAY *a = of_type(VT_RECORD, 2);
    called("create", "info+");
    result("put", SafeArrayPutElement(a, &at_zero, &r), S_OK);
    called("put-calls", "info+ copy info-");
    result("get", SafeArrayGetElement(a, &at_zero, &r), S_OK);
    called("get-calls", "info+ copy-over info-");
    result("destroy", SafeArrayDestroy(a), S_OK);
    called("destroy-calls", "clear clear info-");
}
static void lock_limit(void) {
    SAFEARRAY *a = of_type(VT_I4, 1);
    static const ULONG most[] = {0xFFFF, 0xFFFFFFFF};
    void *p = NULL;
    for (size_t i = 0; i < COUNT(most); i++) {
        a->cLocks = most[i];
        result("lock", SafeArrayLock(a), E_UNEXPECTED);
        result("access", SafeArrayAccessData(a, &p), E_UNEXPECTED);
        expect("as-many", a->cLocks == most[i]);
    }
    a->cLocks = 0xFFFE;
    result("the-last", SafeArrayLock(a), S_OK);
    a->cLocks = 0;
    result("unlock-none", SafeArrayUnlock(a), E_UNEXPECTED);
}
static SAFEARRAY *no_data;
static void without_data(void) {
    LONG n = 77;
    void *p = nowhere;
    SafeArrayAllocDescriptorEx(VT_I4, 1, &no_data);
    no_data->rgsabound[0] = (SAFEARRAYBOUND){3, 0}, no_data->cbElements = 4;
    result("address", SafeArrayPtrOfIndex(no_data, &at_zero, &p), E_INVALIDARG);
    expect("address-not-written", p == nowhere);
    result("get", SafeArrayGetElement(no_data, &at_zero, &n), E_INVALIDARG);
    expect("get-not-written", n == 77);
    n = 5;
    result("put", SafeArrayPutElement(no_data, &at_zero, &n), E_INVALIDARG);
    result("access", SafeArrayAccessData(no_data, &p), S_OK);
    expect("access-null", !p && no_data->cLocks == 1);
}
static SAFEARRAY *shared;
static void locks_many(int r UNUSED) {
    for (int i = 0; i < 20000; i++) SafeArrayLock(shared), SafeArrayUnlock(shared);
}
static int locks_lost;
static void counts_locks(int r UNUSED) { locks_lost += shared->cLocks != 100, shared->cLocks = 100; }
/// Windows loses some (native run D12).
static void lock_race(void) {
    shared = of_type(VT_I4, 1), shared->cLocks = 100;
    together(20, locks_many, locks_many, NULL, counts_locks);
    ours("no-lock-lost", !locks_lost);
}

// ------------------------------------------------------------ out-parameters

static volatile LONGLONG number;
static volatile LONG writing;
static int halves;
static void writes_numbers(int r UNUSED) {
    writing = 1;
    for (int i = 0; i < 200000; i++) VarI8FromR8(i & 1 ? -1.0 : 0.0, (LONGLONG *)&number);
    writing = 0;
}
static void reads_numbers(int r UNUSED) {
    while (!writing) YieldProcessor();
    while (writing) {
        const LONGLONG n = InterlockedCompareExchange64(&number, 7, 7);
        halves += n != 0 && n != -1;
    }
}
/// A number is written whole: another thread that reads it sees no half of one.
static void number_whole(void) {
    together(3, writes_numbers, reads_numbers, NULL, NULL);
#ifdef _WIN64
    expect("never-half", !halves);
#else
    observe("half-a-number", halves != 0);
#endif
}

/// The bytes that the process' heap has given out.
static SIZE_T heap_used(void) {
    PROCESS_HEAP_ENTRY e = {.lpData = NULL};
    SIZE_T n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e))
        if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) n += e.cbData;
    HeapUnlock(GetProcessHeap());
    return n;
}
/// What the object's default property does.
static HRESULT answer;
static int number_property;
static HRESULT STDMETHODCALLTYPE obj_invoke(Obj *o, DISPID id UNUSED, REFIID iid UNUSED, LCID lcid UNUSED, WORD flags UNUSED, DISPPARAMS *p UNUSED, VARIANT *result, EXCEPINFO *x UNUSED, UINT *arg UNUSED) {
    says(o, "?");
    *result = number_property ? var(VT_I4, (void *)5) : var(VT_UNKNOWN, &two);
    if (number_property == 2) {
        const DECIMAL five = {.Lo32 = 5};
        result->decVal = five, result->vt = VT_DECIMAL;
    }
    return answer;
}
static const void *const asked_vtbl[] = {obj_qi, obj_addref, obj_release, obj_no, obj_no, obj_no, obj_invoke};
static Obj asks = {asked_vtbl, "asks", 1, NULL};
/// A default property that fails and has put an object in its result. By native run
/// D16: VariantChangeType clears that and has one answer for all; VarAdd and VarCmp
/// leave it alone, as COM's rule for out-parameters has it, and say what Invoke
/// said, for which they do not hold the object.
static void failed_invoke(void) {
    static const HRESULT how[] = {E_FAIL, DISP_E_EXCEPTION, DISP_E_MEMBERNOTFOUND, E_NOTIMPL};
    VARIANT s = var(VT_DISPATCH, &asks), n = var(VT_I4, NULL), d;
    for (size_t i = 0; i < COUNT(how); i++) {
        answer = how[i], VariantInit(&d);
        result("change", VariantChangeType(&d, &s, 0, VT_I4), DISP_E_TYPEMISMATCH);
        expect("change-empty", d.vt == VT_EMPTY);
        called("change-calls", "asks? two-");
        result("add", VarAdd(&s, &n, &d), how[i]);
        expect("add-empty", d.vt == VT_EMPTY);
        called("add-calls", "asks?");
        result("compare", VarCmp(&s, &n, 0x409, 0), how[i]);
        called("compare-calls", "asks?");
    }
}
/// The same of the other functions, and what they do with a property that is an
/// object: by native run D17, where VarNeg, VarCat and VarFormat lose it.
static void more_invokes(void) {
    VARIANT s = var(VT_DISPATCH, &asks), n = var(VT_I4, NULL), none = var(VT_DISPATCH, NULL), d;
    for (int i = 0; i < 2; i++) {
        const HRESULT mismatch = DISP_E_TYPEMISMATCH, own = i ? DISP_E_TYPEMISMATCH : DISP_E_MEMBERNOTFOUND;
        const HRESULT two_values = i ? DISP_E_BADVARTYPE : own;
        const char *left = i ? "asks? two-" : "asks?";
        LONG l = 7;
        BSTR b = NULL;
        answer = i ? S_OK : DISP_E_MEMBERNOTFOUND, VariantInit(&d);
        result("negate", VarNeg(&s, &d), own), called_or_lost("negate-calls", "asks?", i);
        result("join", VarCat(&n, &s, &d), own), called_or_lost("join-calls", "asks?", i);
        result("format", VarFormat(&s, NULL, 0, 0, 0, &b), own), called_or_lost("format-calls", "asks?", i);
        result("number", VarI4FromDisp((IDispatch *)&asks, 0x409, &l), mismatch), called("number-calls", "asks? two-");
        result("text", VarBstrFromDisp((IDispatch *)&asks, 0x409, 0, &b), mismatch), called("text-calls", "asks? two-");
        result("no-value", VariantChangeType(&d, &s, VARIANT_NOVALUEPROP, VT_I4), mismatch), called("no-value-calls", "");
        result("change", VariantChangeType(&d, &s, 0, VT_BSTR), mismatch), called("change-calls", "asks? two-");
        result("add", VarAdd(&s, &n, &d), two_values), called("add-calls", left);
        result("compare", VarCmp(&n, &s, 0x409, 0), two_values), called("compare-calls", left);
    }
    LONG l = 7;
    result("change-none", VariantChangeType(&d, &none, 0, VT_I4), DISP_E_TYPEMISMATCH);
    result("add-none", VarAdd(&none, &n, &d), DISP_E_TYPEMISMATCH);
    result("compare-none", VarCmp(&none, &n, 0x409, 0), DISP_E_TYPEMISMATCH);
    result("number-none", VarI4FromDisp(NULL, 0x409, &l), DISP_E_TYPEMISMATCH);
}
/// What each function answers to a value that is none for it, on either side of
/// 0, Null, Empty and "x", by native run D18: a digit is the end of a DISP_E.
static void operands(void) {
    typedef HRESULT(STDAPICALLTYPE * Two)(LPVARIANT, LPVARIANT, LPVARIANT);
    typedef HRESULT(STDAPICALLTYPE * One)(LPVARIANT, LPVARIANT);
    static const Two joins[] = {VarAdd, VarSub, VarMul, VarDiv, VarIdiv, VarMod, VarPow, VarAnd, VarOr, VarXor, VarEqv, VarImp, VarCat};
    static const One changes[] = {VarAbs, VarFix, VarInt, VarNeg, VarNot};
    static const struct {
        const char *name, *want[8];
    } cases[] = {
        {"an object",
         {"88885555555558", "88885555555558", "88885555555558", "88885555555558", "88885555555558", "88885555555558", "88885555555558",
         "88885555555558"}},
        {"an array",
         {"55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555",
         "55555555555555"}},
        {"a record",
         {"55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555",
         "55555555555555"}},
        {"a property that is an object",
         {"88885555555558", "88885555555558", "00005555555558", "00005555555558", "88885555555558", "88885555555558", "88885555555558",
         "85555555555558"}},
        {"no object",
         {"55555555555555", "55555555555555", "00005555555555", "00005555555555", "55555555555555", "55555555555555", "55555555555555",
         "55555555555555"}},
        {"an array by reference",
         {"55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555", "55555555555555",
         "55555555555555"}},
    };
    SAFEARRAY *a = of_type(VT_I4, 1);
    VARIANT v[] = {var(VT_UNKNOWN, &two), var(VT_ARRAY | VT_I4, a), var(VT_RECORD, NULL), var(VT_DISPATCH, &asks), var(VT_DISPATCH, NULL), var(VT_ARRAY | VT_BYREF | VT_I4, &a)};
    VARIANT others[] = {var(VT_I4, NULL), var(VT_NULL, NULL), var(VT_EMPTY, NULL), var(VT_BSTR, SysAllocString(L"x"))}, d;
    answer = S_OK;
    for (size_t i = 0; i < COUNT(v); i++) {
        BSTR b = NULL;
        int same = 1;
        for (size_t k = 0; k < COUNT(changes); k++) same &= changes[k](&v[i], &d) == DISP_E_TYPEMISMATCH;
        same &= VarRound(&v[i], 1, &d) == DISP_E_TYPEMISMATCH && VarFormat(&v[i], NULL, 0, 0, 0, &b) == DISP_E_TYPEMISMATCH;
        for (int o = 0; o < 8; o++) {
            VARIANT *l = o % 2 ? &others[o / 2] : &v[i], *r = o % 2 ? &v[i] : &others[o / 2];
            for (size_t k = 0; k <= COUNT(joins); k++) {
                HRESULT hr = k < COUNT(joins) ? joins[k](l, r, &d) : VarCmp(l, r, 0x409, 0);
                int digit = cases[i].want[o][k] - '0';
                if (hr == (digit ? DISP_E_UNKNOWNINTERFACE - 1 + digit : S_OK)) continue;
                printf("  function %d, other %d: %08lx, not %d\n", (int)k, o, hr, digit), same = 0;
            }
        }
        expect(cases[i].name, same);
    }
    *calls = 0;
}

/// Two values beside each other: what is asked, and in what order. An outcome is
/// the HRESULT, the type of the result and the calls, by native run D19. Windows
/// loses the object that a property is in VarCat; ours releases it.
static void pairs(void) {
    static Obj other = {asked_vtbl, "other", 1, NULL};
    static const char letters[] = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    static const char *const outcomes[] = {
        "0000 3 asks? asks?", "0000 3 asks? other?", "0000 1 ", "0000 3 asks?", "0005 0 asks?", "0000 5 asks?", "0008 0 ", "0005 0 ",
        "0000 3 other? asks?", "0000 3 other? other?", "0000 3 other?", "0005 0 other?", "0000 5 other?", "0000 2 ", "0000 8 ", "0000 3 ", "0000 5 ",
        "0000 1 asks?", "0012 0 asks?", "0000 1 other?", "0012 0 other?", "0012 0 ", "0000 8 asks? asks?", "0000 8 asks? other?", "0000 8 asks?",
        "0000 8 other? asks?", "0000 8 other? other?", "0000 8 other?", "00000001 asks? asks?", "00000001 asks? other?", "00000003 asks?",
        "00000002 asks?", "00000000 asks?", "80020008 ", "80020005 ", "80020005 asks?", "00000001 other? asks?", "00000001 other? other?",
        "00000003 other?", "00000002 other?", "00000000 other?", "80020005 other?", "00000003 ", "00000001 ", "00000000 ", "00000002 ",
        "0008 0 asks? two-", "0008 0 other? two-", "0005 0 asks? two-", "0005 0 other? two-", "80020008 asks? two-", "80020008 other? two-",
        "0003 0 asks?", "0003 0 other?", "80020003 asks?", "80020003 other?",
    };
    static const char *const how[] = {"5", "object", "failure"};
    static const char *const names[] = {"asks", "other", "null", "empty", "x", "3", "object", "array", "record", "number", "none"};
    static const char *const ops[] = {"+", "-", "\\", "and", "&", "cmp"};
    static const char *const want[COUNT(how)][COUNT(ops)] = {
        {
            "abcdefghhdeijcklmghhklccccccghhccdkcnooghhphelcoooghhhhfmcoooghhqhggggggghhgghhhhhhhhhhhhhhhhhhhhhhdkcphqghhphhhchhhghhhh",
            "abcdefghhdeijcklmghhklcccchcghhccdkcnhqghhphhhhhhhghhhhfmcqhqghhqhggggggghhgghhhhhhhhhhhhhhhhhhhhhhdkcphqghhphhhchhhghhhh",
            "abrsedeeedeijtulklllklrtcchchhhchdkcvhphhhphhhhhhhhhhhhdkcvhphhhphhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhdkcvhphhhphhhhhhhhhhhh",
            "abrdedeeedeijtklklllklrtcnhchhhchdknnhphhhphhhhhhhhhhhhdkcphphhhphhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhdkcphphhhphhhhhhhhhhhh",
            "wxyyyyeeeyezABBBBlllBlyBcooohhhohyBoooohhhohyBoooohhhohyBoooohhhohhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhyBoooohhhohhhhhhhhhhhh",
            "CDEFGGHIIGJKLMNOOHIIOPEMQQQQHIIQIGOQRSSHIISIFNQTRTHIITIFNQTSRHIITIHHHHHHHIIHHIIIIIIIIIIIIIIIIIIIIIIFNQTSSHIIRIIIIIIIHIIII",
        },
        {
            "UUcUUUghhUUVVcVVVghhVVccUVUVUVgghhhhUVhh",
            "UUcUUUghhUUVVcVVVghhVVccUVhhUVgghhhhUVhh",
            "WWWWWWWWWWWXXXXXXXXXXXWXWXhhWXhhhhhhWXhh",
            "WWWWWWWWWWWXXXXXXXXXXXWXWXhhWXhhhhhhWXhh",
            "eeeeeeeeeeelllllllllllelelelelhhhhhhelhh",
            "YYYYYYHIIYYZZZZZZHIIZZYZYZYZYZHHIIIIYZII",
        },
        {
            "00c000ghh0011c111ghh11cc010101gghhhh01hh",
            "00c000ghh0011c111ghh11cc01hh01gghhhh01hh",
            "00000000000111111111110101hh01hhhhhh01hh",
            "00000000000111111111110101hh01hhhhhh01hh",
            "000000000001111111111101010101hhhhhh01hh",
            "222222HII22333333HII3323232323HHIIII23II",
        },
    };
    HRESULT(STDAPICALLTYPE *const f[])(LPVARIANT, LPVARIANT, LPVARIANT) = {VarAdd, VarSub, VarIdiv, VarAnd, VarCat};
    SAFEARRAY *a = of_type(VT_I4, 1);
    VARIANT v[] = {var(VT_DISPATCH, &asks), var(VT_DISPATCH, &other), var(VT_NULL, NULL), var(VT_EMPTY, NULL), var(VT_BSTR, SysAllocString(L"x")), var(VT_BSTR, SysAllocString(L"3")),
                   var(VT_UNKNOWN, &two), var(VT_ARRAY | VT_I4, a), var(VT_RECORD, NULL), var(VT_I4, (void *)7), var(VT_DISPATCH, NULL)};
    for (size_t h = 0; h < COUNT(how); h++) {
        number_property = h == 0, answer = h == 2 ? DISP_E_MEMBERNOTFOUND : S_OK;
        for (size_t k = 0; k < COUNT(ops); k++) {
            const char *at = want[h][k];
            int same = 1;
            for (size_t l = 0; l < COUNT(v); l++) {
                for (size_t r = 0; r < COUNT(v); r++) {
                    // Without an object there is no property.
                    if (h && l > 1 && r > 1) continue;
                    VARIANT d = var(VT_EMPTY, NULL);
                    char got[700];
                    *calls = 0;
                    if (k < COUNT(f)) {
                        HRESULT hr = f[k](&v[l], &v[r], &d);
                        char *lost = k == 4 ? strstr(calls, " two-") : NULL;
                        if (lost) *lost = 0;
                        snprintf(got, sizeof got, "%04lx %d %s", hr & 0xFFFF, d.vt, calls);
                    } else {
                        HRESULT hr = VarCmp(&v[l], &v[r], 0x409, 0);
                        snprintf(got, sizeof got, "%08lx %s", hr, calls);
                    }
                    const char *wanted = outcomes[strchr(letters, *at++) - letters];
                    if (strcmp(got, wanted)) printf("  %s %s %s: %s, not %s\n", names[l], ops[k], names[r], got, wanted), same = 0;
                    if (d.vt == VT_BSTR) VariantClear(&d);
                }
            }
            char what[40];
            snprintf(what, sizeof what, "%s-%s", how[h], ops[k]);
            expect(what, same && !*at);
        }
    }
    number_property = 0, *calls = 0;
}

/// Values that are none for some functions beside an object whose property is the
/// DECIMAL 5, by native run D20: whether it is asked, and what the result is.
static void beside_decimal(void) {
    HRESULT(STDAPICALLTYPE *const f[])(LPVARIANT, LPVARIANT, LPVARIANT) = {VarAdd, VarSub, VarMul, VarDiv, VarIdiv, VarPow, VarAnd, VarCat};
    static const char *const names[] = {"object", "3.5", "an error", "an I1", "a UI4", "null", "a date"};
    static const char *const outcomes[] = {
        "00000000 14 asks? asks?", "00000000 3 asks? asks?", "00000000 5 asks? asks?", "00000000 8 asks? asks?", "00000001 0 asks? asks?",
        "00000000 14 asks?", "00000000 3 asks?", "00000000 5 asks?", "00000000 8 asks?", "00000002 0 asks?", "00000000 0 asks?", "80020005 0 ",
        "80020005 0 asks?", "80020008 0 ", "00000000 1 ", "00000000 1 asks?", "00000003 0 asks?", "80020012 0 asks?",
    };
    static const char *const want[] = {
        "aaaabcbde", "aaaabcbde", "ffffghgij", "ffffghgik", "llllllllm", "llllmmmmm", "nnnnghgin", "nnnnghgin", "nnnnghgin", "nnnnghgin",
        "oooopppiq", "oooopppiq", "ffffghgik", "fffrrhgij",
    };
    VARIANT v[] = {var(VT_DISPATCH, &asks), var(VT_BSTR, SysAllocString(L"3.5")), var(VT_ERROR, (void *)5), var(VT_I1, (void *)5), var(VT_UI4, (void *)5), var(VT_NULL, NULL), var(VT_DATE, NULL)};
    number_property = 2, answer = S_OK;
    for (size_t o = 0; o < COUNT(want); o++) {
        int same = 1;
        for (size_t k = 0; k <= COUNT(f); k++) {
            VARIANT d = var(VT_EMPTY, NULL), *l = &v[o % 2 ? 0 : o / 2], *r = &v[o % 2 ? o / 2 : 0];
            char got[700];
            *calls = 0;
            HRESULT hr = k < COUNT(f) ? f[k](l, r, &d) : VarCmp(l, r, 0x409, 0);
            snprintf(got, sizeof got, "%08lx %d %s", hr, d.vt, calls);
            const char *wanted = outcomes[want[o][k] - 'a'];
            if (strcmp(got, wanted)) printf("  function %d: %s, not %s\n", (int)k, got, wanted), same = 0;
        }
        char what[40];
        snprintf(what, sizeof what, "%s %s", names[o / 2], o % 2 ? "right" : "left");
        expect(what, same);
    }
    number_property = 0, *calls = 0;
}

/// Values that are none for some functions beside each other: which is refused
/// first, by native run D22. A digit is the end of a DISP_E, or VarCmp's answer.
static void two_refused(void) {
    HRESULT(STDAPICALLTYPE *const f[])(LPVARIANT, LPVARIANT, LPVARIANT) = {VarAdd, VarSub, VarMul, VarDiv, VarIdiv, VarPow, VarAnd, VarCat};
    static const char *const names[] = {"x", "1e400", "an error", "an I1", "an INT", "null", "no object"};
    static const char *const want[7][7] = {
        {"055555501", "055555502", "555555555", "888855508", "888855508", "055555503", "555555555"},
        {"0aaaaaa00", "0aaaaaa01", "5aaaaaa55", "8888aaa08", "8888aaa08", "0aaaaaa03", "5aaaaaa55"},
        {"555555555", "5aaa55555", "555555551", "888855558", "888855558", "555555555", "555555555"},
        {"888855508", "8888aaa08", "888855558", "888800008", "888800008", "888800008", "888855558"},
        {"888855500", "8888aaa00", "888855555", "888800008", "888800008", "888800003", "888855555"},
        {"055555503", "0aaaaaa03", "555555555", "888800008", "888800008", "000000003", "000055555"},
        {"555555555", "555555555", "555555555", "888855558", "888855558", "000055555", "555555555"},
    };
    VARIANT v[] = {var(VT_BSTR, SysAllocString(L"x")), var(VT_BSTR, SysAllocString(L"1e400")), var(VT_ERROR, (void *)5), var(VT_I1, (void *)5), var(VT_INT, (void *)5), var(VT_NULL, NULL), var(VT_DISPATCH, NULL)};
    for (size_t l = 0; l < COUNT(v); l++) {
        int same = 1;
        for (size_t r = 0; r < COUNT(v); r++) {
            char got[10] = "";
            for (size_t k = 0; k <= COUNT(f); k++) {
                VARIANT d = var(VT_EMPTY, NULL);
                HRESULT hr = k < COUNT(f) ? f[k](&v[l], &v[r], &d) : VarCmp(&v[l], &v[r], 0x409, 0);
                got[k] = "0123456789abcdef"[hr & 0xF];
            }
            if (strcmp(got, want[l][r])) printf("  beside %s: %s, not %s\n", names[r], got, want[l][r]), same = 0;
        }
        expect(names[l], same);
    }
}

static BSTR *read_only;
static VARIANT text_value;
static BSTR long_text(void) {
    BSTR b = SysAllocStringLen(NULL, 100000);
    for (int i = 0; i < 100000; i++) b[i] = L'x';
    return b;
}
static BSTR long_one;
static void joins_nowhere(void) { VarBstrCat(long_one, long_one, nowhere); }
static void joins_read_only(void) { VarBstrCat(long_one, long_one, read_only); }
static void changes_nowhere(void) { VariantChangeType(nowhere, &text_value, 0, VT_BSTR); }
static void reallocs(void) { SysReAllocString(read_only, L"new"); }
static void reallocs_len(void) { SysReAllocStringLen(read_only, L"new", 3); }
static void leaks(const char *what, void (*f)(void)) {
    caught(what, f);
    const SIZE_T before = heap_used();
    for (int i = 0; i < 5; i++) caught(what, f);
    ours("nothing-lost", heap_used() < before + 200000);
}
static void old_text_read_only(void) {
    DWORD old = 0;
    read_only = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_READWRITE);
    *read_only = SysAllocString(L"old");
    VirtualProtect(read_only, 4096, PAGE_READONLY, &old);
}
/// A text that has no place to go is not lost.
static void bad_places(void) {
    old_text_read_only(), long_one = long_text(), text_value = var(VT_BSTR, long_one);
    leaks("joined to nowhere", joins_nowhere);
    leaks("joined to a page that is read only", joins_read_only);
    leaks("changed to nowhere", changes_nowhere);
}
/// The old text is good when the new one has no place to go. On Windows the
/// process ends at the look at it (native run D15).
static void old_text(void) {
    old_text_read_only();
    void (*f[])(void) = {reallocs, reallocs_len};
    for (int i = 0; i < 2; i++) {
        caught("another text in a page that is read only", f[i]);
        // Freed, it would be somebody else's by now.
        BSTR next = SysAllocString(L"NEW");
        expect("old-text-good", next != *read_only && !wcscmp(*read_only, L"old"));
    }
}

/// Two bad strings: no address, and one whose text goes on past its page.
static BSTR bad_text(int i) {
    if (!i) return nowhere;
    BYTE *page = VirtualAlloc(NULL, 1 << 16, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(page, 4096, MEM_COMMIT, PAGE_READWRITE);
    *(DWORD *)(page + 4080) = 1 << 17;
    return (BSTR)(page + 4084);
}
static void *given;
static void puts_given(void) { SafeArrayPutElement(hurt, &at_zero, given); }
/// A bad string, object or VARIANT leaves the array unlocked, and its element as
/// it was. Windows leaves a lock (native run D24).
static void bad_values(void) {
    for (int i = 0; i < 2; i++) {
        BSTR bad = bad_text(i), old = SysAllocString(L"old");
        VARIANT v = var(VT_BSTR, bad), o = var(VT_UNKNOWN, nowhere);
        hurt = of_type(VT_BSTR, 1), SafeArrayPutElement(hurt, &at_zero, old);
        given = bad, caught("put a string", puts_given);
        ours("string-unlocked", !hurt->cLocks);
        expect("string-stays", !wcscmp(*(BSTR *)hurt->pvData, L"old"));
        hurt = of_type(VT_VARIANT, 1);
        given = &v, caught("put a VARIANT with one", puts_given);
        ours("variant-unlocked", !hurt->cLocks);
        given = &o, caught("put a VARIANT with an object", puts_given);
        ours("variant-object-unlocked", !hurt->cLocks);
        hurt = of_type(VT_UNKNOWN, 1);
        given = nowhere, caught("put an object", puts_given);
        ours("object-unlocked", !hurt->cLocks);
        given = nowhere, hurt = of_type(VT_VARIANT, 1), caught("put a VARIANT from nowhere", puts_given);
        ours("nowhere-unlocked", !hurt->cLocks);
    }
}
static BSTR bad_one, given_text;
static void copies_text(void) { SysAllocStringLen(bad_one, 1 << 16); }
static void copies_bytes(void) { SysAllocStringByteLen((LPCSTR)bad_one, 1 << 17); }
static void copies_value(void) {
    VARIANT v = var(VT_BSTR, bad_one), d = var(VT_EMPTY, NULL);
    VariantCopy(&d, &v);
}
static void joins_second(void) { VarBstrCat(long_one, bad_one, &given_text); }
/// A text that cannot be read costs nothing.
static void bad_sources(void) {
    long_one = long_text();
    for (int i = 0; i < 2; i++) {
        bad_one = bad_text(i);
        leaks("a copy", copies_text);
        leaks("a copy of bytes", copies_bytes);
        leaks("a VARIANT's copy", copies_value);
        leaks("joined with one", joins_second);
    }
}
/// What each type of a VARIANT is to the functions that copy and change it, by
/// native run D24: a reference to it with VariantCopyInd, changed to a text and to
/// its own type, and it alone with VariantCopy and VariantCopyInd. A digit is the
/// end of a DISP_E, or 7 for E_INVALIDARG.
static void types(void) {
    static BYTE space[64];
    static const struct {
        const char *want;
        VARTYPE t[12];
    } all[] = {
        {"00000", {VT_EMPTY, VT_I2, VT_DECIMAL, VT_I1, VT_UINT}},
        {"05000", {VT_NULL}},
        {"05500", {VT_VARIANT, 0x400D, 0x6002, 0x600C, 0x6024}},
        {"88888", {15, 24, 31, 35, 38, 64, 72, 0xFFF, 0x1003, 0x2018, 0x8003}},
        {"75777", {VT_RECORD}},
        {"75577", {VT_RECORD | VT_BYREF}},
        {"08880", {0x7FFF, 0xFFFF, 0x600F, 0x6000, 0x6001, 0x6018, 0x6048, 0x7003, 0xE003}},
        {"78887", {0x4000, 0x4001, 0x400F, 0x4018, 0x4026, 0x4048, 0x4FFF, 0x5003, 0xC003}},
        {"00500", {0x4002, 0x400E, 0x4010, 0x4017}},
        {"77500", {VT_VARIANT | VT_BYREF}},
    };
    for (size_t i = 0; i < COUNT(all); i++) {
        int same = 1;
        for (size_t k = 0; k < COUNT(all[i].t) && (!k || all[i].t[k]); k++) {
            const VARTYPE t = all[i].t[k], base = t & ~VT_BYREF;
            VARIANT in = var(t, space), s = var(VT_BYREF | VT_VARIANT, &in), d[5];
            HRESULT hr[5];
            for (int f = 0; f < 5; f++) VariantInit(&d[f]);
            hr[0] = VariantCopyInd(&d[0], &s), hr[1] = VariantChangeType(&d[1], &s, 0, VT_BSTR), hr[2] = VariantChangeType(&d[2], &s, 0, t);
            hr[3] = VariantCopy(&d[3], &in), hr[4] = VariantCopyInd(&d[4], &in);
            // `space` is an empty VARIANT.
            const VARTYPE types[] = {base, VT_BSTR, t, t, t == (VT_VARIANT | VT_BYREF) ? VT_EMPTY : base};
            for (int f = 0; f < 5; f++) {
                const int n = all[i].want[f] - '0';
                const HRESULT want = !n ? S_OK : n == 7 ? E_INVALIDARG : DISP_E_UNKNOWNINTERFACE - 1 + n;
                if (hr[f] == want && d[f].vt == (n ? VT_EMPTY : types[f])) continue;
                printf("  %x, function %d: %08lx type %x\n", t, f, (unsigned long)hr[f], d[f].vt), same = 0;
            }
        }
        expect(all[i].want, same);
    }
}

static const Part parts[] = {
    {"clear-again", clear_again, 0},
    {"clear-crash", clear_crash, 0},
    {"records", records, 0},
    {"refused", refused, 0},
    {"copy-nowhere", copy_nowhere, 0},
    {"null-texts", null_texts, 0},
    {"odd-texts", odd_texts, 0},
    {"destroy-unlocked", destroy_unlocked, 0},
    {"record-elements", record_elements, 0},
    {"lock-limit", lock_limit, 0},
    {"without-data", without_data, 0},
    {"lock-race", lock_race, 0},
    {"number-whole", number_whole, 0},
    {"failed-invoke", failed_invoke, 0},
    {"more-invokes", more_invokes, 0},
    {"operands", operands, 0},
    {"beside-decimal", beside_decimal, 0},
    {"two-refused", two_refused, 0},
    {"pairs", pairs, 0},
    {"bad-places", bad_places, 0},
    {"old-text", old_text, 1},
    {"bad-values", bad_values, 0},
    {"bad-sources", bad_sources, 0},
    {"types", types, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, COUNT(parts), argc, argv);
}
