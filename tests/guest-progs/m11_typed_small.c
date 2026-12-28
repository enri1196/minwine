// level: crt
// link: usp10 msacm32 gdi32 ole32 uuid user32
//
// M11, D1506: what the typing of the small DLLs found: d3dcompiler_47 (a
// container that claims more than it has), usp10 (a cache nobody gets) and
// msacm32 (fields of a header that are the program's), and atiadlxx's contexts,
// which only a host with an AMD card has (`amd`). Without arguments it is what a
// native run answers.
#define main reflect_main
#include "m11_d3dreflect.c"
#undef main
#include "m11_typed.h"
#include <mmreg.h>
#include <msacm.h>
#include <usp10.h>

/// The process heap's blocks in use.
static UNUSED int blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    HANDLE heap = GetProcessHeap();
    int n = 0;
    HeapLock(heap);
    while (HeapWalk(heap, &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    HeapUnlock(heap);
    return n;
}
/// Whether `f` raises. It is asked often, so it says nothing.
static void *raise_back[5];
static volatile int raise_armed;
static void raise_leave(void) { __builtin_longjmp(raise_back, 1); }
static LONG WINAPI raise_seen(EXCEPTION_POINTERS *e) {
    if (!raise_armed || e->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION) return EXCEPTION_CONTINUE_SEARCH;
#ifdef _WIN64
    e->ContextRecord->Rip = (DWORD64)(ULONG_PTR)raise_leave;
    e->ContextRecord->Rsp = (e->ContextRecord->Rsp & ~15ull) - 0x28;
#else
    e->ContextRecord->Eip = (DWORD)(ULONG_PTR)raise_leave;
    e->ContextRecord->Esp = (e->ContextRecord->Esp & ~15ul) - 4;
#endif
    return EXCEPTION_CONTINUE_EXECUTION;
}
static __attribute__((noinline)) int raises(void (*f)(void)) {
    raise_armed = 1;
    if (__builtin_setjmp(raise_back)) {
        raise_armed = 0;
        return 1;
    }
    f();
    raise_armed = 0;
    return 0;
}
static void raises_ready(void) { AddVectoredExceptionHandler(1, raise_seen); }

// ------------------------------------------------------------ d3dcompiler_47

static Reflect reflect;
static uint32_t shader_size;
static HRESULT answered;
static void *object;

/// Where `rdef` puts the chunk's parts.
enum { CB = 60, VAR = CB + 24 + 64, FLOAT4 = VAR + 80, STRUCT = FLOAT4 + 36, MEMBER = STRUCT + 36 };

static DWORD WINAPI reflects(void *u) {
    (void)u;
    object = (void *)1, answered = 0;
    answered = reflect(vs, shader_size, &iid_reflection, &object);
    return 0;
}
/// The vertex shader with `value` at `at` of its RDEF.
static void changed_shader(uint32_t at, uint32_t value) {
    shader_size = build_vs();
    uint32_t *w = (uint32_t *)vs;
    memcpy(vs + w[8] + 8 + at, &value, 4);
    dxbc_hash(vs + 20, shader_size - 20, w + 1);
}
/// Reflected soon; whether a reflection came of it.
static int reflected(const char *what) {
    char line[64];
    HANDLE t = start(reflects, NULL);
    snprintf(line, sizeof line, "%s ends", what);
    if (WaitForSingleObject(t, 300) != WAIT_OBJECT_0) {
        // It would take all the memory there is.
        expect(line, 0);
        TerminateProcess(GetCurrentProcess(), 1);
    }
    CloseHandle(t);
    printf("observe %s: %08lx, object %s\n", what, (unsigned long)answered,
           !object ? "null" : object == (void *)1 ? "as it was" : "there");
    fflush(stdout);
    snprintf(line, sizeof line, "%s: the place stays", what);
    if (FAILED(answered)) expect(line, object == (void *)1), object = NULL;
    return object != NULL;
}
static int load_reflect(void) {
    HMODULE m = LoadLibraryA("d3dcompiler_47.dll");
    reflect = m ? (Reflect)(void *)GetProcAddress(m, "D3DReflect") : NULL;
    if (!reflect) expect("D3DReflect", 0);
    return reflect != NULL;
}
static void drop_object(void) {
    if (object) IUnknown_Release((IUnknown *)object);
    object = NULL;
}

/// A buffer that says it has four thousand million variables: with the buffer
/// itself the count goes past 32 bits.
static void reflect_many(void) {
    if (!load_reflect()) return;
    changed_shader(CB + 4, 0xFFFFFFFF);
    reflected("variables ffffffff");
    expect("many: refused", answered == E_INVALIDARG);
    drop_object();
}
/// Other counts and places that are not true.
static void reflect_claims(void) {
    static const struct {
        const char *what;
        uint32_t at, value;
    } claims[] = {
        {"nothing changed", 28, 0x31314452}, {"variables 1000", CB + 4, 1000}, {"variables 70000", CB + 4, 70000},
        {"variables' place", CB + 8, 0xFFFFFF00}, {"buffers 3", 0, 3}, {"buffers 70000", 0, 70000},
        {"buffers ffffffff", 0, 0xFFFFFFFF}, {"buffers' place", 4, 0xFFFFFFF0}, {"bindings 1000", 8, 1000},
        {"bindings' place", 12, 0xFFFFF0}, {"creator's place", 24, 0xFFFFFF}, {"buffer's name", CB, 0xFFFFFF},
        {"variable's name", VAR, 0xFFFFFF}, {"variable's type", VAR + 16, 0xFFFFFF}, {"no type", VAR + 16, 0},
        {"variable's default", VAR + 20, 0xFFFFFF}, {"members 1000", STRUCT + 8, 1000u << 16},
        {"members' place", STRUCT + 12, 0xFFFFFF},
        {"member's type", MEMBER + 4, 0xFFFFFF}, {"stride 0", 28 + 16, 0}, {"stride ffffffff", 28 + 16, 0xFFFFFFFF},
    };
    if (!load_reflect()) return;
    for (size_t i = 0; i < sizeof claims / sizeof *claims; i++) {
        changed_shader(claims[i].at, claims[i].value);
        const int there = reflected(claims[i].what);
        if (i) expect(claims[i].what, answered == E_INVALIDARG);
        if (!there) continue;
        ID3D11ShaderReflection *r = object;
        D3D11_SHADER_DESC d = {0};
        D3D11_SHADER_BUFFER_DESC bd = {0};
        D3D11_SHADER_VARIABLE_DESC vd = {0};
        D3D11_SHADER_TYPE_DESC td = {0};
        HRESULT hd = r->lpVtbl->GetDesc(r, &d);
        ID3D11ShaderReflectionConstantBuffer *cb = r->lpVtbl->GetConstantBufferByIndex(r, 0);
        HRESULT hb = cb->lpVtbl->GetDesc(cb, &bd);
        ID3D11ShaderReflectionVariable *v = cb->lpVtbl->GetVariableByIndex(cb, 0);
        HRESULT hv = v->lpVtbl->GetDesc(v, &vd);
        ID3D11ShaderReflectionType *t = v->lpVtbl->GetType(v);
        HRESULT ht = t ? t->lpVtbl->GetDesc(t, &td) : 1;
        printf("  %08lx %u %u, %08lx %s %u, %08lx %s, %08lx %u\n", (unsigned long)hd, d.ConstantBuffers, d.BoundResources,
               (unsigned long)hb, bd.Name ? "name" : "-", bd.Variables, (unsigned long)hv, vd.Name ? "name" : "-",
               (unsigned long)ht, td.Members);
        fflush(stdout);
        drop_object();
    }
}
/// A structure that is a member of itself: Windows runs out of stack.
static void reflect_itself(void) {
    if (!load_reflect()) return;
    changed_shader(MEMBER + 4, STRUCT);
    ours("itself: a reflection", reflected("a type in itself"));
    drop_object();
}
/// Arguments that are none, which the SDK says nothing of.
static ID3D11ShaderReflection *whole;
static void null_iid(void) { observe("reflect without an iid", (unsigned long)reflect(vs, shader_size, NULL, &object)); }
static void null_query(void) {
    observe("query without a place", (unsigned long)whole->lpVtbl->QueryInterface(whole, &IID_IUnknown, NULL));
}
static void null_query_iid(void) {
    observe("query without an iid", (unsigned long)whole->lpVtbl->QueryInterface(whole, NULL, &object));
}
static void null_desc(void) { observe("desc nowhere", (unsigned long)whole->lpVtbl->GetDesc(whole, NULL)); }
static void null_binding(void) {
    observe("binding nowhere", (unsigned long)whole->lpVtbl->GetResourceBindingDesc(whole, 0, NULL));
}
static void null_parameter(void) {
    observe("parameter nowhere", (unsigned long)whole->lpVtbl->GetInputParameterDesc(whole, 0, NULL));
}
static void null_level(void) { observe("level nowhere", (unsigned long)whole->lpVtbl->GetMinFeatureLevel(whole, NULL)); }
static void null_group(void) {
    observe("group nowhere", whole->lpVtbl->GetThreadGroupSize(whole, NULL, NULL, NULL));
}
static void null_names(void) {
    ID3D11ShaderReflectionConstantBuffer *cb = whole->lpVtbl->GetConstantBufferByName(whole, NULL);
    observe("buffer without a name is the invalid one", cb == whole->lpVtbl->GetConstantBufferByIndex(whole, 9));
}
static void reflect_arguments(void) {
    if (!load_reflect()) return;
    raises_ready();
    shader_size = build_vs();
    object = (void *)1;
    const HRESULT ill = (HRESULT)0x8876086C;
    expect("reflect nothing", reflect(NULL, shader_size, &iid_reflection, &object) == ill);
    expect("reflect as IUnknown", reflect(vs, shader_size, &IID_IUnknown, &object) == E_INVALIDARG);
    expect("reflect no bytes", reflect(vs, 0, &iid_reflection, &object) == ill);
    expect("reflect a part", reflect(vs, shader_size - 1, &iid_reflection, &object) == ill);
    expect("reflect more", reflect(vs, sizeof vs, &iid_reflection, &object) == ill);
    expect("reflect: the place stays", object == (void *)1);
    vs[4] ^= 1; // Not looked at by minwine.
    observe("reflect a wrong checksum", (unsigned long)reflect(vs, shader_size, &iid_reflection, &object));
    if (object && object != (void *)1) drop_object();
    vs[4] ^= 1;
    if (raises(null_iid)) printf("observe reflect without an iid: raises\n");
    if (reflect(vs, shader_size, &iid_reflection, (void **)&whole)) return expect("a reflection", 0);
    static void (*const calls[])(void) = {null_query, null_query_iid, null_desc, null_binding,
                                          null_parameter, null_level, null_group, null_names};
    for (size_t i = 0; i < sizeof calls / sizeof *calls; i++)
        if (raises(calls[i])) printf("observe call %u: raises\n", (unsigned)i);
    ID3D11ShaderReflectionVariable *v = whole->lpVtbl->GetVariableByName(whole, "world");
    ID3D11ShaderReflectionType *t = v->lpVtbl->GetType(v);
    observe("type is itself", (unsigned long)t->lpVtbl->IsEqual(t, t));
    ID3D11ShaderReflectionType *m = t->lpVtbl->GetMemberTypeByIndex(t, 0);
    observe("type is its member", (unsigned long)t->lpVtbl->IsEqual(t, m));
    observe("member past the last is one", t->lpVtbl->GetMemberTypeByIndex(t, 9) != NULL);
    observe("name past the last is one", t->lpVtbl->GetMemberTypeName(t, 9) != NULL);
    observe("interface slot", v->lpVtbl->GetInterfaceSlot(v, 0));
    observe("required", (unsigned long)whole->lpVtbl->GetRequiresFlags(whole));
    observe("bitwise", whole->lpVtbl->GetBitwiseInstructionCount(whole));
    observe("references", refs(whole));
}

// ------------------------------------------------------------ usp10

static HDC dc;
static SCRIPT_CACHE *cache_place;
static SCRIPT_ANALYSIS analysis;

static HRESULT shape_with(SCRIPT_CACHE *cache) {
    WORD glyphs[16], clusters[4];
    SCRIPT_VISATTR visible[16];
    SCRIPT_ANALYSIS a = analysis;
    int n;
    return ScriptShape(dc, cache, L"abc", 3, 16, &a, glyphs, clusters, visible, &n);
}
static void shape_once(void) { shape_with(cache_place); }
static void analyse(void) {
    SCRIPT_ITEM items[4];
    int n;
    dc = CreateCompatibleDC(NULL);
    observe("itemize", (unsigned long)ScriptItemize(L"abc", 3, 3, NULL, NULL, items, &n));
    analysis = items[0].a;
}
/// The place for the cache cannot be written: the call raises, and what it made
/// is not left over.
static void cache_read_only(void) {
    DWORD was;
    analyse();
    raises_ready();
    cache_place = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    VirtualProtect(cache_place, 4096, PAGE_READONLY, &was);
    observe("shape raises", raises(shape_once));
    const int before = blocks();
    for (int i = 0; i < 500; i++) raises(shape_once);
    const int more = blocks() - before;
    expect("read-only: no cache is left over", more < 100);
}
static SCRIPT_CACHE shared_cache;
static volatile LONG shaped_ill;
static void shape_shared(int r) {
    (void)r;
    if (shape_with(&shared_cache) != S_OK) InterlockedIncrement(&shaped_ill);
}
static void free_shared(int r) {
    (void)r;
    ScriptFreeCache(&shared_cache);
}
/// Two threads that shape with one cache, which is not made yet.
static void cache_two(void) {
    analyse();
    const int before = blocks();
    together(2000, shape_shared, shape_shared, NULL, free_shared);
    const int more = blocks() - before;
    expect("two: both shape", shaped_ill == 0);
    ours("two: no cache is left over", more < 100);
}

// ------------------------------------------------------------ msacm32

static WAVEFORMATEX pcm(WORD channels, DWORD rate, WORD bits) {
    WAVEFORMATEX f = {WAVE_FORMAT_PCM, channels, rate, 0, 0, bits, 0};
    f.nBlockAlign = channels * bits / 8;
    f.nAvgBytesPerSec = rate * f.nBlockAlign;
    return f;
}
static ACMSTREAMHEADER head;
static volatile LONG adding;
static DWORD WINAPI adds(void *u) {
    LONG n = 0;
    (void)u;
    while (adding) InterlockedIncrement((volatile LONG *)&head.dwUser), n++;
    return (DWORD)n;
}
/// `dwUser` is the program's: a call that converts gives nothing back to it that
/// was there before.
static void header_fields(void) {
    static short in[4096], out[16384];
    const WAVEFORMATEX from = pcm(1, 22050, 16), to = pcm(2, 44100, 16);
    HACMSTREAM s = NULL;
    if (acmStreamOpen(&s, NULL, (WAVEFORMATEX *)&from, (WAVEFORMATEX *)&to, NULL, 0, 0, ACM_STREAMOPENF_NONREALTIME))
        return expect("open", 0);
    head = (ACMSTREAMHEADER){.cbStruct = sizeof head, .pbSrc = (BYTE *)in, .cbSrcLength = sizeof in,
                             .pbDst = (BYTE *)out, .cbDstLength = sizeof out};
    // Which fields each call writes.
    ACMSTREAMHEADER was = head;
    static MMRESULT(WINAPI *const calls[])(HACMSTREAM, LPACMSTREAMHEADER, DWORD) = {
        acmStreamPrepareHeader, acmStreamConvert, acmStreamUnprepareHeader};
    static const char *const names[] = {"prepare", "convert", "unprepare"};
    for (int i = 0; i < 3; i++) {
        const MMRESULT r = calls[i](s, &head, 0);
        printf("observe %s %u: status %lx, used %lx %lx, reserved %s\n", names[i], r, (unsigned long)head.fdwStatus,
               (unsigned long)head.cbSrcLengthUsed, (unsigned long)head.cbDstLengthUsed,
               memcmp(was.dwReservedDriver, head.dwReservedDriver, sizeof head.dwReservedDriver) ? "changed" : "as it was");
        was = head;
    }
    if (acmStreamPrepareHeader(s, &head, 0)) return expect("prepare", 0);
    adding = 1;
    head.dwUser = 0;
    HANDLE t = start(adds, NULL);
    for (int i = 0; i < 400; i++) acmStreamConvert(s, &head, 0);
    adding = 0;
    DWORD added;
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &added);
    expect("convert: dwUser stays the program's", (DWORD)head.dwUser == added);
    adding = 1;
    head.dwUser = 0;
    t = start(adds, NULL);
    for (int i = 0; i < 20000; i++) acmStreamUnprepareHeader(s, &head, 0), acmStreamPrepareHeader(s, &head, 0);
    adding = 0;
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &added);
    expect("prepare: dwUser stays the program's", (DWORD)head.dwUser == added);
    acmStreamUnprepareHeader(s, &head, 0);
    observe("close", acmStreamClose(s, 0));
}
static HACMSTREAM *stream_place;
static void open_there(void) {
    const WAVEFORMATEX from = pcm(1, 22050, 16), to = pcm(2, 44100, 16);
    observe("open", acmStreamOpen(stream_place, NULL, (WAVEFORMATEX *)&from, (WAVEFORMATEX *)&to, NULL, 0, 0, 0));
}
static void open_nowhere(void) {
    raises_ready();
    observe("open without a place raises", raises(open_there));
    stream_place = (HACMSTREAM *)(ULONG_PTR)16;
    observe("open at a wrong place raises", raises(open_there));
}

// ------------------------------------------------------------ what the others answer to bad arguments

/// What the last call answered: a `BOOL`, a code or an `HRESULT`.
static DWORD answer;
/// The 32-bit minwine has no uiautomationcore.
enum { ABSENT = 0x0AB5E417 };
static void answers(const char *what, DWORD wanted) {
    if (answer != ABSENT) expect(what, answer == wanted);
}
#define CALL(dll, name, types, ...)                                                                                   \
    do {                                                                                                               \
        DWORD(WINAPI * f) types = (void *)GetProcAddress(LoadLibraryA(dll), name);                                     \
        SetLastError(1234);                                                                                            \
        answer = ABSENT;                                                                                               \
        if (!f) printf("observe %s: absent\n", name);                                                                  \
        else {                                                                                                         \
            answer = f(__VA_ARGS__);                                                                                   \
            printf("observe %s(%s): %lx, error %lu\n", name, #__VA_ARGS__, (unsigned long)answer, GetLastError());     \
        }                                                                                                              \
        fflush(stdout);                                                                                                \
    } while (0)
static DWORD first, second;
static BYTE timing[296];
static GUID render_guid, capture_guid;
static void *provider;
static HWND own_window;
static void composition_null(void) { CALL("dwmapi", "DwmIsCompositionEnabled", (void *), NULL); }
static void timing_null(void) { CALL("dwmapi", "DwmGetCompositionTimingInfo", (HWND, void *), NULL, NULL); }
static void color_null(void) { CALL("dwmapi", "DwmGetColorizationColor", (void *, void *), &first, NULL); }
static void color_null2(void) { CALL("dwmapi", "DwmGetColorizationColor", (void *, void *), NULL, &first); }
static void margins_null(void) {
    CALL("dwmapi", "DwmExtendFrameIntoClientArea", (HWND, void *), own_window, NULL);
}
static void printers_null(void) {
    CALL("winspool.drv", "EnumPrintersW", (DWORD, void *, DWORD, void *, DWORD, void *, void *), 2, NULL, 4, NULL, 0,
         NULL, &second);
}
static void printers_null2(void) {
    CALL("winspool.drv", "EnumPrintersW", (DWORD, void *, DWORD, void *, DWORD, void *, void *), 2, NULL, 4, NULL, 0,
         &first, NULL);
}
static void default_null(void) { CALL("winspool.drv", "GetDefaultPrinterW", (void *, void *), NULL, NULL); }
static void open_null(void) { CALL("winspool.drv", "OpenPrinterW", (void *, void *, void *), L"none", NULL, NULL); }
static void guids_null(void) {
    CALL("xinput9_1_0", "XInputGetDSoundAudioDeviceGuids", (DWORD, void *, void *), 0, NULL, &capture_guid);
}
static void guids_null2(void) {
    CALL("xinput9_1_0", "XInputGetDSoundAudioDeviceGuids", (DWORD, void *, void *), 0, &render_guid, NULL);
}
static void host_null(void) { CALL("uiautomationcore", "UiaHostProviderFromHwnd", (HWND, void *), own_window, NULL); }
static void raise_null(void) { CALL("uiautomationcore", "UiaRaiseAutomationEvent", (void *, int), NULL, 20005); }
static void free_cache_null(void) { CALL("usp10", "ScriptFreeCache", (void *), NULL); }
static void format_null(void) {
    CALL("msacm32", "acmFormatSuggest", (void *, void *, void *, DWORD, DWORD), NULL, NULL, NULL, 0, 0);
}
static void convert_null(void) { CALL("msacm32", "acmStreamConvert", (void *, void *, DWORD), NULL, NULL, 0); }
static void bad_arguments(void) {
    enum { ANY = 0xFFFFFFFF, ILL = E_INVALIDARG };
    // Where Windows raises, and with ANY alone, minwine answers with an error.
    static const struct {
        void (*call)(void);
        DWORD wanted;
    } calls[] = {
        {composition_null, ILL}, {timing_null, ILL},  {color_null, ILL},       {color_null2, ILL},
        {margins_null, ANY},     {printers_null, 0},  {printers_null2, 0},     {default_null, 0},
        {open_null, ANY},        {guids_null, 0xA0},  {guids_null2, 0xA0},     {host_null, ILL},
        {raise_null, ILL},       {free_cache_null, 0}, {format_null, ANY},     {convert_null, MMSYSERR_INVALHANDLE},
    };
    own_window = CreateWindowExW(0, L"static", L"", WS_POPUP, 0, 0, 50, 50, NULL, NULL, NULL, NULL);
    raises_ready();
    for (size_t i = 0; i < sizeof calls / sizeof *calls; i++)
        if (raises(calls[i].call)) printf("observe call %u: raises\n", (unsigned)i);
        else if (calls[i].wanted != ANY) {
            char line[32];
            snprintf(line, sizeof line, "call %u", (unsigned)i);
            answers(line, calls[i].wanted);
        }
    *(DWORD *)timing = 292;
    CALL("dwmapi", "DwmGetCompositionTimingInfo", (HWND, void *), own_window, timing);
    if (own_window) answers("timing of a window", E_INVALIDARG);
    *(DWORD *)timing = 288;
    CALL("dwmapi", "DwmGetCompositionTimingInfo", (HWND, void *), NULL, timing);
    answers("timing of another size", 0x88980090);
    CALL("winspool.drv", "EnumPrintersW", (DWORD, void *, DWORD, void *, DWORD, void *, void *), 2, NULL, 3, NULL, 0,
         &first, &second);
    CALL("winspool.drv", "EnumPrintersW", (DWORD, void *, DWORD, void *, DWORD, void *, void *), 2, NULL, 9, NULL, 0,
         &first, &second);
    CALL("winspool.drv", "OpenPrinterW", (void *, void *, void *), NULL, &provider, NULL);
    CALL("winspool.drv", "OpenPrinterW", (void *, void *, void *), L"none", &provider, NULL);
    CALL("winspool.drv", "ClosePrinter", (void *), NULL);
    CALL("xinput9_1_0", "XInputGetDSoundAudioDeviceGuids", (DWORD, void *, void *), 4, &render_guid, &capture_guid);
    CALL("xinput9_1_0", "XInputGetDSoundAudioDeviceGuids", (DWORD, void *, void *), 0, &render_guid, &capture_guid);
    CALL("uiautomationcore", "UiaHostProviderFromHwnd", (HWND, void *), NULL, &provider);
    observe("  a provider", provider != NULL);
    CALL("uiautomationcore", "UiaHostProviderFromHwnd", (HWND, void *), (HWND)8, &provider);
    answers("host provider of no window", 0x80040201);
    observe("  a provider", provider != NULL);
    CALL("uiautomationcore", "UiaHostProviderFromHwnd", (HWND, void *), own_window, &provider);
    observe("  a provider", provider != NULL);
    CALL("uiautomationcore", "UiaReturnRawElementProvider", (HWND, WPARAM, LPARAM, void *), own_window, 0, 0, NULL);
    DestroyWindow(own_window);
}

// ------------------------------------------------------------ atiadlxx

static int(WINAPI *adl_create)(void *(WINAPI *)(int), int, void **);
static int(WINAPI *adl_destroy)(void *);
static void *adl;
static void **adl_place;
static volatile LONG destroyed;
static void *WINAPI adl_memory(int n) { return malloc((size_t)n); }
static int load_adl(void) {
    HMODULE m = LoadLibraryA("atiadlxx.dll");
    if (m) adl_create = (void *)GetProcAddress(m, "ADL2_Main_Control_Create");
    if (m) adl_destroy = (void *)GetProcAddress(m, "ADL2_Main_Control_Destroy");
    if (!adl_create || !adl_destroy) expect("atiadlxx", 0);
    return adl_create && adl_destroy;
}
static void adl_make(int r) {
    (void)r;
    destroyed = 0;
    if (adl_create(adl_memory, 0, &adl)) expect("context", 0);
}
static void adl_end(int r) {
    (void)r;
    if (adl_destroy(adl) == 0) InterlockedIncrement(&destroyed);
}
static LONG twice;
static void adl_ended(int r) {
    (void)r;
    twice += destroyed != 1;
}
/// Two threads that destroy one context: one of them does.
static void adl_two(void) {
    if (!load_adl()) return;
    together(20000, adl_end, adl_end, adl_make, adl_ended);
    expect("adl: a context goes once", twice == 0);
}
static void adl_nowhere(void) { adl_create(adl_memory, 0, adl_place); }
/// A place that cannot be written takes no context.
static void adl_read_only(void) {
    if (!load_adl()) return;
    raises_ready();
    adl_place = (void **)(ULONG_PTR)16;
    for (int i = 0; i < 40; i++)
        if (!raises(adl_nowhere)) return expect("adl: a wrong place raises", 0);
    expect("adl: there still is a context", adl_create(adl_memory, 0, &adl) == 0);
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"reflect-many", reflect_many, 0},       {"reflect-claims", reflect_claims, 0},
        {"reflect-itself", reflect_itself, 1},   {"reflect-arguments", reflect_arguments, 0}, {"cache-read-only", cache_read_only, 0},
        {"cache-two", cache_two, 0},             {"header-fields", header_fields, 0},
        {"open-nowhere", open_nowhere, 0},       {"bad-arguments", bad_arguments, 0},
    };
    static const Part amd[] = {{"adl-two", adl_two, 1}, {"adl-read-only", adl_read_only, 1}};
    if (argc > 1 && !strncmp(argv[1], "adl", 3)) return run_parts(amd, 2, argc, argv);
    if (argc > 1 && !strcmp(argv[1], "amd")) {
        apart("adl-two");
        apart("adl-read-only");
        return finish();
    }
    return run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
}
