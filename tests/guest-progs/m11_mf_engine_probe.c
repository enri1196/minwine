// level: crt
// link: mfplat ole32 oleaut32 advapi32
// cflags: -Wno-c23-extensions
//
// M11, D1660 and D1661, an observation for a native run that has not been made:
// what Microsoft's documentation leaves open of the Media Engine, and of the
// D3DKMT functions behind a shared texture. It checks nothing.
//
//   class    the class's registry values; CreateInstance without a callback,
//            with a window, with flags
//   load     the events of a source in their order
//   play     those of playing to the end; runs of TIMEUPDATE are one line
//   seek     those of a seek while paused
//   loop     those of two passes
//   replace  those of a second source
//   bad      those of a source that is no medium, and the error
//   stats    GetStatistics' types
//   end      what the methods answer after Shutdown
//   kmt      the status of each mistake in D3DKMT's queries, on a texture of a
//            Direct3D 11 device
//
// Statuses, names of events and constants only: no address, handle or pid. The
// sound is muted.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d11_1.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mfmediaengine.h>
#include <stdio.h>
#include <string.h>

#include "m11_media_clip.h"

static CRITICAL_SECTION lock;
static DWORD events[1024];
static DWORD_PTR params[1024];
static int count, shown;

static HRESULT WINAPI n_qi(IMFMediaEngineNotify *n, REFIID iid, void **out) {
    BOOL known = IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IMFMediaEngineNotify);
    *out = known ? n : NULL;
    return known ? S_OK : E_NOINTERFACE;
}
static ULONG WINAPI n_ref(IMFMediaEngineNotify *n) {
    return 2;
}
static HRESULT WINAPI n_event(IMFMediaEngineNotify *n, DWORD event, DWORD_PTR first, DWORD second) {
    EnterCriticalSection(&lock);
    if (count < 1024) {
        events[count] = event;
        params[count++] = first;
    }
    LeaveCriticalSection(&lock);
    return S_OK;
}
static IMFMediaEngineNotifyVtbl n_vtbl = {n_qi, n_ref, n_ref, n_event};
static IMFMediaEngineNotify notify = {&n_vtbl};

static const char *name_of(DWORD e) {
    static char other[32];
    static const char *const html[] = {
        "?",         "loadstart", "progress", "suspend",    "abort",        "error",   "emptied",        "stalled",
        "play",      "pause",     "loadedmetadata", "loadeddata", "waiting", "playing", "canplay",       "canplaythrough",
        "seeking",   "seeked",    "timeupdate", "ended",    "ratechange",   "durationchange", "volumechange"};
    if (e < sizeof html / sizeof *html)
        return html[e];
    snprintf(other, sizeof other, "%lu", e);
    return other;
}

// Wait for `event`, or `ms`, and a little longer for what follows it; then
// print what came.
static void tell(const char *section, IMFMediaEngine *e, DWORD event, DWORD ms) {
    ULONGLONG end = GetTickCount64() + ms;
    for (int found = 0; !found && GetTickCount64() < end;) {
        LONGLONG at;
        IMFMediaEngine_OnVideoStreamTick(e, &at);
        Sleep(5);
        EnterCriticalSection(&lock);
        for (int i = shown; i < count; i++)
            found |= events[i] == event;
        LeaveCriticalSection(&lock);
    }
    Sleep(300);
    EnterCriticalSection(&lock);
    printf("%s.events:", section);
    for (int i = shown; i < count; i++) {
        if (i > shown && events[i] == MF_MEDIA_ENGINE_EVENT_TIMEUPDATE && events[i - 1] == events[i])
            continue;
        printf(" %s", name_of(events[i]));
        if (events[i] == MF_MEDIA_ENGINE_EVENT_ERROR)
            printf("(%lu)", (DWORD)params[i]);
    }
    printf("\n");
    shown = count;
    LeaveCriticalSection(&lock);
    printf("%s.state: ready %u network %u paused %d ended %d seeking %d\n", section, IMFMediaEngine_GetReadyState(e),
           IMFMediaEngine_GetNetworkState(e), IMFMediaEngine_IsPaused(e), IMFMediaEngine_IsEnded(e),
           IMFMediaEngine_IsSeeking(e));
}

static void value(HKEY k, const char *name) {
    char text[MAX_PATH] = "";
    DWORD n = sizeof text - 1, type = 0;
    LONG r = RegQueryValueExA(k, name, NULL, &type, (BYTE *)text, &n);
    printf("class.reg[%s]: %ld type %lu \"%s\"\n", *name ? name : "default", r, type, r ? "" : text);
}

static void registered(void) {
    static const char *const keys[] = {"CLSID\\{B44392DA-499B-446B-A4CB-005FEAD0E6D5}",
                                       "CLSID\\{B44392DA-499B-446B-A4CB-005FEAD0E6D5}\\InprocServer32"};
    for (int i = 0; i < 2; i++) {
        HKEY k;
        LONG r = RegOpenKeyExA(HKEY_CLASSES_ROOT, keys[i], 0, KEY_READ, &k);
        printf("class.key%d: %ld\n", i, r);
        if (r)
            continue;
        value(k, "");
        value(k, "ThreadingModel");
        RegCloseKey(k);
    }
}

static IMFMediaEngine *make(IMFMediaEngineClassFactory *f, const char *what, int callback, UINT64 window, DWORD flags) {
    IMFAttributes *a = NULL;
    IMFMediaEngine *e = NULL;
    MFCreateAttributes(&a, 3);
    if (callback)
        IMFAttributes_SetUnknown(a, &MF_MEDIA_ENGINE_CALLBACK, (IUnknown *)&notify);
    if (window)
        IMFAttributes_SetUINT64(a, &MF_MEDIA_ENGINE_PLAYBACK_HWND, window);
    IMFAttributes_SetUINT32(a, &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM);
    HRESULT h = IMFMediaEngineClassFactory_CreateInstance(f, flags, a, &e);
    printf("class.%s: %08lx object %d\n", what, h, e != NULL);
    IMFAttributes_Release(a);
    return e;
}

static void drop(IMFMediaEngine *e) {
    if (!e)
        return;
    IMFMediaEngine_Shutdown(e);
    IMFMediaEngine_Release(e);
}

static void engine(IMFMediaEngineClassFactory *f) {
    drop(make(f, "no_callback", 0, 0, 0));
    drop(make(f, "window_of_nothing", 1, 0x7FFF0, 0));
    drop(make(f, "audio_only", 1, 0, MF_MEDIA_ENGINE_AUDIOONLY));
    drop(make(f, "flags_of_nothing", 1, 0, 0x8000));
    drop(make(f, "force_mute", 1, 0, MF_MEDIA_ENGINE_FORCEMUTE));
    IMFMediaEngine *e = make(f, "create", 1, 0, 0);
    IMFMediaEngineEx *ex = NULL;
    if (!e || FAILED(IMFMediaEngine_QueryInterface(e, &IID_IMFMediaEngineEx, (void **)&ex)))
        return;
    printf("none.load: %08lx\n", IMFMediaEngine_Load(e));
    printf("none.play: %08lx\n", IMFMediaEngine_Play(e));
    printf("none.pause: %08lx\n", IMFMediaEngine_Pause(e));
    printf("none.seek: %08lx\n", IMFMediaEngine_SetCurrentTime(e, 1));
    DWORD w = 7, h = 7;
    printf("none.size: %08lx", IMFMediaEngine_GetNativeVideoSize(e, &w, &h));
    printf(" %lu %lu\n", w, h);
    printf("none.duration: %f\n", IMFMediaEngine_GetDuration(e));
    tell("none", e, 0, 200);

    Stream s, second, third;
    stream_init(&s, clip_, sizeof clip_);
    stream_init(&second, clip_, sizeof clip_);
    stream_init(&third, (const unsigned char *)"this is no medium", 17);
    BSTR url = SysAllocString(L"clip.mp4"), text = SysAllocString(L"text.mp4");
    printf("mute: %08lx\n", IMFMediaEngine_SetMuted(e, TRUE));
    printf("load: %08lx\n", IMFMediaEngineEx_SetSourceFromByteStream(ex, &s.iface, url));
    tell("load", e, MF_MEDIA_ENGINE_EVENT_CANPLAYTHROUGH, 10000);
    LONGLONG at = -1;
    HRESULT r = IMFMediaEngine_OnVideoStreamTick(e, &at);
    printf("load.tick: %08lx %lld\n", r, at);
    printf("play: %08lx\n", IMFMediaEngine_Play(e));
    tell("play", e, MF_MEDIA_ENGINE_EVENT_ENDED, 10000);
    printf("play.end: %.3f\n", IMFMediaEngine_GetCurrentTime(e));
    for (int i = 0; i <= 5; i++) {
        PROPVARIANT v;
        PropVariantInit(&v);
        r = IMFMediaEngineEx_GetStatistics(ex, (MF_MEDIA_ENGINE_STATISTIC)i, &v);
        printf("stats.%d: %08lx type %u\n", i, r, v.vt);
        PropVariantClear(&v);
    }
    printf("seek: %08lx\n", IMFMediaEngine_SetCurrentTime(e, 0.6));
    tell("seek", e, MF_MEDIA_ENGINE_EVENT_SEEKED, 10000);
    printf("seek.past: %08lx\n", IMFMediaEngine_SetCurrentTime(e, 9));
    tell("seek.past", e, MF_MEDIA_ENGINE_EVENT_SEEKED, 3000);
    IMFMediaEngine_SetCurrentTime(e, 0);
    tell("rewind", e, MF_MEDIA_ENGINE_EVENT_SEEKED, 3000);
    printf("loop: %08lx\n", IMFMediaEngine_SetLoop(e, TRUE));
    IMFMediaEngine_Play(e);
    Sleep(2300);
    IMFMediaEngine_SetLoop(e, FALSE);
    tell("loop", e, MF_MEDIA_ENGINE_EVENT_ENDED, 10000);
    IMFMediaEngine_Play(e);
    tell("again", e, MF_MEDIA_ENGINE_EVENT_TIMEUPDATE, 3000);
    printf("replace: %08lx\n", IMFMediaEngineEx_SetSourceFromByteStream(ex, &second.iface, url));
    tell("replace", e, MF_MEDIA_ENGINE_EVENT_CANPLAYTHROUGH, 10000);
    printf("bad: %08lx\n", IMFMediaEngineEx_SetSourceFromByteStream(ex, &third.iface, text));
    tell("bad", e, MF_MEDIA_ENGINE_EVENT_ERROR, 10000);
    IMFMediaError *error = NULL;
    r = IMFMediaEngine_GetError(e, &error);
    printf("bad.error: %08lx object %d\n", r, error != NULL);
    if (error) {
        printf("bad.error.code: %u %08lx\n", IMFMediaError_GetErrorCode(error), IMFMediaError_GetExtendedErrorCode(error));
        IMFMediaError_Release(error);
    }
    printf("end.shutdown: %08lx\n", IMFMediaEngine_Shutdown(e));
    printf("end.again: %08lx\n", IMFMediaEngine_Shutdown(e));
    printf("end.play: %08lx\n", IMFMediaEngine_Play(e));
    printf("end.load: %08lx\n", IMFMediaEngine_Load(e));
    printf("end.tick: %08lx\n", IMFMediaEngine_OnVideoStreamTick(e, &at));
    printf("end.ready: %u duration %f\n", IMFMediaEngine_GetReadyState(e), IMFMediaEngine_GetDuration(e));
    SysFreeString(url);
    SysFreeString(text);
    IMFMediaEngineEx_Release(ex);
    IMFMediaEngine_Release(e);
}

// ---------------------------------------------------------------- D3DKMT

typedef struct {
    union {
        UINT adapter;
        void *pointer;
    };
    UINT flags, device;
    void *commands;
    UINT commands_size;
    void *allocations;
    UINT allocations_size;
    void *patches;
    UINT patches_size;
} CreateKmtDevice;
typedef struct {
    LUID luid;
    UINT adapter;
} OpenAdapter;
typedef struct {
    UINT device;
    HANDLE handle;
    void *data;
    UINT size, total, resource, allocations;
} QueryInfo;
typedef struct {
    UINT device, global;
    void *data;
    UINT size, total, resource, allocations;
} QueryGlobal;
typedef struct {
    HANDLE handle;
    UINT local;
} OpenSync;
typedef struct {
    UINT global, local;
} OpenGlobal;

typedef LONG (WINAPI *Kmt)(void *);

static Kmt kmt(const char *name) {
    Kmt f = (Kmt)(void *)GetProcAddress(LoadLibraryA("gdi32.dll"), name);
    if (!f)
        printf("kmt.%s: absent\n", name);
    return f;
}

static void functions(ID3D11Device *d) {
    IDXGIDevice *dx = NULL;
    IDXGIAdapter *ad = NULL;
    DXGI_ADAPTER_DESC desc = {0};
    ID3D11Device_QueryInterface(d, &IID_IDXGIDevice, (void **)&dx);
    IDXGIDevice_GetAdapter(dx, &ad);
    IDXGIAdapter_GetDesc(ad, &desc);
    Kmt open = kmt("D3DKMTOpenAdapterFromLuid"), create = kmt("D3DKMTCreateDevice"),
        query = kmt("D3DKMTQueryResourceInfoFromNtHandle"), query2 = kmt("D3DKMTQueryResourceInfo"),
        sync = kmt("D3DKMTOpenSyncObjectFromNtHandle"), mutex = kmt("D3DKMTOpenKeyedMutex"),
        destroy = kmt("D3DKMTDestroyKeyedMutex");
    if (!open || !create || !query || !query2 || !sync || !mutex || !destroy)
        return;
    OpenAdapter oa = {desc.AdapterLuid, 0};
    printf("kmt.adapter: %08lx\n", open(&oa));
    CreateKmtDevice cd = {.adapter = oa.adapter};
    printf("kmt.device: %08lx\n", create(&cd));

    D3D11_TEXTURE2D_DESC td = {64, 48, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT,
                               D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, 0,
                               D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX};
    ID3D11Texture2D *t = NULL;
    IDXGIResource1 *r = NULL;
    HANDLE h = NULL, again = NULL, event = CreateEventA(NULL, FALSE, FALSE, NULL);
    printf("kmt.texture: %08lx\n", ID3D11Device_CreateTexture2D(d, &td, NULL, &t));
    if (!t || FAILED(ID3D11Texture2D_QueryInterface(t, &IID_IDXGIResource1, (void **)&r)))
        return;
    const DWORD access = DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE;
    printf("kmt.share: %08lx\n", IDXGIResource1_CreateSharedHandle(r, NULL, access, L"Local\\m11_probe", &h));
    printf("kmt.name_taken: %08lx\n", IDXGIResource1_CreateSharedHandle(r, NULL, access, L"Local\\m11_probe", &again));

    static unsigned char data[65536];
    QueryInfo q = {.device = cd.device, .handle = h};
    printf("kmt.size: %08lx", query(&q));
    printf(" room asked %d allocations %u\n", q.size != 0, q.allocations);
    UINT whole = q.size;
    q.data = data;
    printf("kmt.description: %08lx\n", query(&q));
    if (whole) {
        q.size = whole - 1;
        printf("kmt.too_small: %08lx", query(&q));
        printf(" size again %d\n", q.size == whole);
    }
    q = (QueryInfo){.device = cd.device, .handle = event};
    printf("kmt.event: %08lx\n", query(&q));
    q = (QueryInfo){.device = cd.device, .handle = (HANDLE)0x7FFC};
    printf("kmt.no_handle: %08lx\n", query(&q));
    q = (QueryInfo){.device = 0, .handle = h};
    printf("kmt.no_device: %08lx\n", query(&q));
    q = (QueryInfo){.device = cd.device, .handle = h, .data = (void *)16, .size = 4096};
    printf("kmt.bad_pointer: %08lx\n", query(&q));
    QueryGlobal g = {.device = cd.device, .global = 0x40000000};
    printf("kmt.no_global: %08lx\n", query2(&g));
    OpenSync os = {h, 0};
    printf("kmt.not_a_sync_object: %08lx\n", sync(&os));
    os.handle = (HANDLE)0x7FFC;
    printf("kmt.sync_no_handle: %08lx\n", sync(&os));
    OpenGlobal og = {0x40000000, 0};
    printf("kmt.mutex_no_global: %08lx\n", mutex(&og));
    UINT none = 0;
    printf("kmt.destroy_nothing: %08lx\n", destroy(&none));
    CloseHandle(event);
    CloseHandle(h);
    IDXGIResource1_Release(r);
    ID3D11Texture2D_Release(t);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    InitializeCriticalSection(&lock);
    printf("com: %08lx\n", CoInitializeEx(NULL, COINIT_MULTITHREADED));
    printf("mfstartup: %08lx\n", MFStartup(MF_VERSION, MFSTARTUP_FULL));
    registered();
    IMFMediaEngineClassFactory *f = NULL;
    HRESULT h = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, NULL, CLSCTX_ALL, &IID_IMFMediaEngineClassFactory,
                                 (void **)&f);
    printf("class.factory: %08lx\n", h);
    if (f) {
        engine(f);
        IMFMediaEngineClassFactory_Release(f);
    }
    HMODULE m = LoadLibraryA("d3d11.dll");
    PFN_D3D11_CREATE_DEVICE create = m ? (PFN_D3D11_CREATE_DEVICE)(void *)GetProcAddress(m, "D3D11CreateDevice") : NULL;
    ID3D11Device *d = NULL;
    if (create) {
        h = create(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &d, NULL, NULL);
        printf("d3d11.hardware: %08lx\n", h);
        if (FAILED(h))
            printf("d3d11.warp: %08lx\n", create(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &d, NULL, NULL));
    }
    if (d)
        functions(d);
    printf("end\n");
    return 0;
}
