// level: kernel32-only
// link: ole32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 21 (D320): combase's private pump hook, minwine_com_set_pump,
// through which Task 23 will give single-threaded apartments a message
// pump. Windows has no such export: this case runs under minwine only
// (oracle = no, no-display). Checks, with an injected pump:
// - an STA's CoWaitForMultipleHandles calls the pump while it waits and
//   still times out with RPC_S_CALLPENDING, the index untouched;
// - the hook's event wakes the wait, the pump runs, and the wait goes on
//   until its own handle is signalled;
// - an MTA's wait never calls the pump;
// - a call into the STA (a cross-apartment QueryInterface from the MTA)
//   is served while the STA waits;
// - NULL removes the pump.
// Self-checking: "FAIL <name> <got> <want>", "m9 com pump: pass|fail",
// exit = failures.

#define COBJMACROS
#define CINTERFACE
#include "k32.h"
#include <objbase.h>

typedef HANDLE(WINAPI *set_pump_fn)(void (*)(void));

static int failures;
static volatile LONG pumps;
static set_pump_fn set_pump;

static void expect(const char *name, long long got, long long want) {
    if (got == want)
        return;
    failures++;
    out("FAIL ");
    out(name);
    out(" ");
    hex((unsigned long long)got);
    out(" ");
    hex((unsigned long long)want);
    out("\n");
}

static void pump(void) {
    InterlockedIncrement(&pumps);
}

static const GUID IID_IUnknown_ = {0x00000000, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID IID_IStream_ = {0x0000000c, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};

// A local object answering IUnknown only, recording the thread of its
// QueryInterface calls.
typedef struct {
    const void *vtbl;
    LONG refs;
    DWORD qi_tid;
} obj;

static HRESULT STDMETHODCALLTYPE o_qi(obj *o, REFIID riid, void **out) {
    o->qi_tid = GetCurrentThreadId();
    const unsigned char *a = (const unsigned char *)riid, *b = (const unsigned char *)&IID_IUnknown_;
    int same = 1;
    for (int i = 0; i < 16; i++)
        same &= a[i] == b[i];
    if (!same) {
        *out = 0;
        return E_NOINTERFACE;
    }
    *out = o;
    InterlockedIncrement(&o->refs);
    return S_OK;
}
static ULONG STDMETHODCALLTYPE o_addref(obj *o) {
    return (ULONG)InterlockedIncrement(&o->refs);
}
static ULONG STDMETHODCALLTYPE o_release(obj *o) {
    return (ULONG)InterlockedDecrement(&o->refs);
}
static const void *const VT[] = {(void *)o_qi, (void *)o_addref, (void *)o_release};

static HANDLE kick, sta_go, sta_done;
static HANDLE hook_event;
static IStream *stream;
static obj sta_obj;
static DWORD sta_tid;

static DWORD WINAPI kicker(void *p) {
    (void)p;
    Sleep(50);
    SetEvent(hook_event);
    Sleep(50);
    SetEvent(kick);
    return 0;
}

static DWORD WINAPI mta_caller(void *p) {
    (void)p;
    CoInitializeEx(0, COINIT_MULTITHREADED);
    IUnknown *u = 0;
    HRESULT hr = CoGetInterfaceAndReleaseStream(stream, &IID_IUnknown_, (void **)&u);
    expect("pump-unmarshal", hr, S_OK);
    if (u) {
        IUnknown *q = 0;
        hr = IUnknown_QueryInterface(u, &IID_IStream_, (void **)&q);
        expect("pump-remote-qi", hr, E_NOINTERFACE);
        expect("pump-remote-qi-thread", sta_obj.qi_tid == sta_tid, 1);
        IUnknown_Release(u);
    }
    CoUninitialize();
    SetEvent(sta_done);
    return 0;
}

static DWORD WINAPI sta_thread(void *p) {
    (void)p;
    sta_tid = GetCurrentThreadId();
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    HANDLE never = CreateEventW(0, TRUE, FALSE, 0);
    DWORD idx = 0xAAAA;
    // A timeout: the pump runs, the index stays.
    pumps = 0;
    HRESULT hr = CoWaitForMultipleHandles(0, 100, 1, &never, &idx);
    expect("pump-timeout", hr, RPC_S_CALLPENDING);
    expect("pump-timeout-index", idx, 0xAAAA);
    expect("pump-called", pumps > 0, 1);
    // The hook's event wakes the wait; its own handle ends it.
    pumps = 0;
    kick = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, kicker, 0, 0, 0);
    idx = 0xAAAA;
    hr = CoWaitForMultipleHandles(0, 5000, 1, &kick, &idx);
    expect("pump-kick", hr, S_OK);
    expect("pump-kick-index", idx, 0);
    expect("pump-woken", pumps >= 2, 1);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    // A call served while this STA waits.
    sta_obj.vtbl = VT;
    sta_obj.refs = 1;
    hr = CoMarshalInterThreadInterfaceInStream(&IID_IUnknown_, (IUnknown *)&sta_obj, &stream);
    expect("pump-marshal", hr, S_OK);
    HANDLE m = CreateThread(0, 0, mta_caller, 0, 0, 0);
    idx = 0xAAAA;
    hr = CoWaitForMultipleHandles(0, 5000, 1, &sta_done, &idx);
    expect("pump-served", hr, S_OK);
    WaitForSingleObject(m, 5000);
    CloseHandle(m);
    // NULL removes the pump.
    set_pump(0);
    pumps = 0;
    hr = CoWaitForMultipleHandles(0, 50, 1, &never, &idx);
    expect("pump-removed", pumps, 0);
    CoUninitialize();
    SetEvent(sta_go);
    return 0;
}

void entry(void) {
    LoadLibraryW(L"ole32.dll");
    HMODULE cb = GetModuleHandleW(L"combase.dll");
    set_pump = cb ? (set_pump_fn)(void *)GetProcAddress(cb, "minwine_com_set_pump") : 0;
    if (!set_pump) {
        out("FAIL pump-export\nm9 com pump: fail\n");
        ExitProcess(1);
    }
    hook_event = set_pump(pump);
    expect("pump-event", hook_event != 0, 1);
    // The MTA never pumps.
    CoInitializeEx(0, COINIT_MULTITHREADED);
    HANDLE never = CreateEventW(0, TRUE, FALSE, 0);
    DWORD idx = 0;
    pumps = 0;
    HRESULT hr = CoWaitForMultipleHandles(0, 50, 1, &never, &idx);
    expect("pump-mta-timeout", hr, RPC_S_CALLPENDING);
    expect("pump-mta-not-called", pumps, 0);
    CoUninitialize();
    sta_done = CreateEventW(0, TRUE, FALSE, 0);
    sta_go = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE s = CreateThread(0, 0, sta_thread, 0, 0, 0);
    if (WaitForSingleObject(s, 30000) != WAIT_OBJECT_0)
        expect("pump-sta-finished", 0, 1);
    out(failures ? "m9 com pump: fail\n" : "m9 com pump: pass\n");
    ExitProcess((UINT)failures);
}
