// level: crt
// link: mfplat ole32 oleaut32
// cflags: -Wno-c23-extensions
//
// M11, D1660: Media Foundation's Media Engine (mfmediaengine.dll) in its
// frame-server mode: a clip from the program's own IMFByteStream, its pictures
// copied into Direct3D 11 textures and read back. The clip is
// tests/fixtures/media/halves-h264-aac.mp4 (one second, 64x48, 30 pictures a
// second, H.264 and AAC), compiled into the program: its left half is red for
// half a second and then blue, its right half white above and black below.
//
//   class    CoCreateInstance, and what CreateInstance needs
//   load     the events of a source in their order, and what is known of it
//   first    the first picture, before Play
//   scaled   the same picture in the middle of a larger R8G8B8A8 texture, with
//            the border colour around it
//   play     the pictures' times rise, the clip takes its second and ends
//   seek     a place in the middle, and the picture that is there
//   loop     the clip starts again and again, until the loop is switched off
//   file     a source that an address names
//   bad      a source that is no medium
//   end      Shutdown lets go of everything
//
// Self-checking: "<check>: ok" or "<check>: FAIL (got, wanted)"; exits with the
// failures. The interfaces and the events are Microsoft's documentation's; no
// native run is filed. The sound is muted before it plays; the checks are the same
// without a device. Direct3D is loaded at
// run time: a System32 without it is a FAIL line.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d11.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mfmediaengine.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "m11_media_clip.h"

enum { WIDTH = 64, HEIGHT = 48, FRAMES = 30 };

static int failures;

static void check(const char *what, long long got, long long want) {
    if (got == want) {
        printf("%s: ok\n", what);
        return;
    }
    printf("%s: FAIL (%lld, %lld)\n", what, got, want);
    failures++;
}
#define HR(what, got, want) check(what, (long long)(unsigned)(got), (long long)(unsigned)(want))

static int close_to(double a, double b, double by) {
    return fabs(a - b) <= by;
}

// ---------------------------------------------------------------- the events

enum { MOST = 512 };
static struct {
    DWORD event;
    DWORD_PTR first;
    DWORD second;
} events[MOST];
static volatile LONG event_count, notify_refs = 1, foreign;
static HANDLE news;
static DWORD main_thread;

static HRESULT WINAPI n_qi(IMFMediaEngineNotify *n, REFIID iid, void **out) {
    if (IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IMFMediaEngineNotify)) {
        InterlockedIncrement(&notify_refs);
        *out = n;
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI n_addref(IMFMediaEngineNotify *n) {
    return InterlockedIncrement(&notify_refs);
}
static ULONG WINAPI n_release(IMFMediaEngineNotify *n) {
    return InterlockedDecrement(&notify_refs);
}
static HRESULT WINAPI n_event(IMFMediaEngineNotify *n, DWORD event, DWORD_PTR first, DWORD second) {
    LONG i = event_count;
    if (i < MOST) {
        events[i].event = event;
        events[i].first = first;
        events[i].second = second;
        InterlockedIncrement(&event_count);
    }
    if (GetCurrentThreadId() == main_thread)
        InterlockedIncrement(&foreign);
    SetEvent(news);
    return S_OK;
}
static IMFMediaEngineNotifyVtbl n_vtbl = {n_qi, n_addref, n_release, n_event};
static IMFMediaEngineNotify notify = {&n_vtbl};

/// The place of `event` from `from` on, or -1.
static int find(int from, DWORD event) {
    for (int i = from; i < event_count; i++)
        if (events[i].event == event)
            return i;
    return -1;
}
/// The same, after waiting for it up to `ms`.
static int wait_for(int from, DWORD event, DWORD ms) {
    ULONGLONG end = GetTickCount64() + ms;
    for (;;) {
        int i = find(from, event);
        ULONGLONG now = GetTickCount64();
        if (i >= 0 || now >= end)
            return i;
        WaitForSingleObject(news, (DWORD)(end - now));
    }
}
/// Do these events come one after the other?
static int in_order(int from, const DWORD *want, int n) {
    for (int i = 0; i < n; i++) {
        int at = find(from, want[i]);
        if (at < 0)
            return 0;
        from = at + 1;
    }
    return 1;
}

// ---------------------------------------------------------------- Direct3D

static ID3D11Device *device;
static ID3D11DeviceContext *context;

static int direct3d(void) {
    HMODULE m = LoadLibraryA("d3d11.dll");
    PFN_D3D11_CREATE_DEVICE create = m ? (PFN_D3D11_CREATE_DEVICE)(void *)GetProcAddress(m, "D3D11CreateDevice") : NULL;
    check("d3d11.load", create != NULL, 1);
    if (!create)
        return 0;
    UINT flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    HRESULT h = create(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, flags, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &context);
    if (FAILED(h))
        h = create(NULL, D3D_DRIVER_TYPE_WARP, NULL, flags, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &context);
    HR("d3d11.device", h, S_OK);
    return SUCCEEDED(h);
}

static ID3D11Texture2D *texture(UINT w, UINT h, DXGI_FORMAT format, int staging) {
    D3D11_TEXTURE2D_DESC d = {w, h, 1, 1, format, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0, 0};
    if (staging) {
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    }
    ID3D11Texture2D *t = NULL;
    HR("d3d11.texture", ID3D11Device_CreateTexture2D(device, &d, NULL, &t), S_OK);
    return t;
}

static DWORD pixels[128 * 128];

/// The pixels of `t`, four bytes each as they are in it.
static void read_back(ID3D11Texture2D *t, UINT w, UINT h, DXGI_FORMAT format) {
    memset(pixels, 0x77, sizeof pixels);
    ID3D11Texture2D *s = texture(w, h, format, 1);
    if (!s)
        return;
    ID3D11DeviceContext_CopyResource(context, (ID3D11Resource *)s, (ID3D11Resource *)t);
    D3D11_MAPPED_SUBRESOURCE m;
    HRESULT r = ID3D11DeviceContext_Map(context, (ID3D11Resource *)s, 0, D3D11_MAP_READ, 0, &m);
    HR("d3d11.map", r, S_OK);
    if (SUCCEEDED(r)) {
        for (UINT y = 0; y < h; y++)
            memcpy(pixels + y * w, (const char *)m.pData + y * m.RowPitch, w * 4);
        ID3D11DeviceContext_Unmap(context, (ID3D11Resource *)s, 0);
    }
    ID3D11Texture2D_Release(s);
}

/// Is the pixel `v` the colour `want`, each byte within `by`?
static int colour(DWORD v, DWORD want, int by) {
    for (int i = 0; i < 32; i += 8)
        if (abs((int)(v >> i & 0xFF) - (int)(want >> i & 0xFF)) > by)
            return 0;
    return 1;
}
static void pixel(const char *what, DWORD got, DWORD want) {
    if (colour(got, want, 12))
        printf("%s: ok\n", what);
    else {
        printf("%s: FAIL (%08lx, %08lx)\n", what, got, want);
        failures++;
    }
}

// ---------------------------------------------------------------- the checks

static IMFMediaEngineClassFactory *factory;
static IMFDXGIDeviceManager *manager;

/// The newer interfaces of the same factory.
static void newer(void) {
    IMFMediaEngineClassFactoryEx *ex = NULL;
    IUnknown *a = NULL, *b = NULL, *none = (IUnknown *)1;
    HR("class.factory_ex",
       IMFMediaEngineClassFactory_QueryInterface(factory, &IID_IMFMediaEngineClassFactoryEx, (void **)&ex), S_OK);
    if (!ex)
        return;
    IMFMediaEngineClassFactory_QueryInterface(factory, &IID_IUnknown, (void **)&a);
    IMFMediaEngineClassFactoryEx_QueryInterface(ex, &IID_IUnknown, (void **)&b);
    check("class.one_object", a == b, 1);
    IUnknown_Release(a);
    IUnknown_Release(b);
    static const struct {
        const char *what;
        const WCHAR *type, *keys;
        BOOL want;
    } types[] = {
        {"type.mp4", L"video/mp4", NULL, TRUE},
        {"type.h264_aac", L"video/mp4; codecs=\"avc1.42E01E, mp4a.40.2\"", NULL, TRUE},
        {"type.unknown", L"video/x-nothing", NULL, FALSE},
        {"type.unknown_keys", L"video/mp4", L"org.example.keys", FALSE},
    };
    for (size_t i = 0; i < sizeof types / sizeof *types; i++) {
        BOOL yes = 7;
        BSTR type = SysAllocString(types[i].type), keys = types[i].keys ? SysAllocString(types[i].keys) : NULL;
        HR(types[i].what, IMFMediaEngineClassFactoryEx_IsTypeSupported(ex, type, keys, &yes), S_OK);
        check(types[i].what, yes, types[i].want);
        SysFreeString(type);
        SysFreeString(keys);
    }
    BSTR keys = SysAllocString(L"org.example.keys");
    HRESULT h = IMFMediaEngineClassFactoryEx_CreateMediaKeys(ex, keys, NULL, (IMFMediaKeys **)&none);
    check("class.unknown_media_keys", FAILED(h) && !none, 1);
    SysFreeString(keys);
    IMFMediaEngineClassFactoryEx_Release(ex);
}

static IMFMediaEngineEx *engine_of(void) {
    IMFAttributes *a = NULL;
    IMFMediaEngine *e = NULL;
    IMFMediaEngineEx *ex = NULL;
    MFCreateAttributes(&a, 3);
    IMFAttributes_SetUnknown(a, &MF_MEDIA_ENGINE_DXGI_MANAGER, (IUnknown *)manager);
    IMFAttributes_SetUINT32(a, &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM);
    HRESULT h = IMFMediaEngineClassFactory_CreateInstance(factory, 0, a, &e);
    check("class.needs_a_callback", FAILED(h) && !e, 1);
    IMFAttributes_SetUnknown(a, &MF_MEDIA_ENGINE_CALLBACK, (IUnknown *)&notify);
    HR("class.create", IMFMediaEngineClassFactory_CreateInstance(factory, 0, a, &e), S_OK);
    IMFAttributes_Release(a);
    if (!e)
        return NULL;
    HR("class.ex", IMFMediaEngine_QueryInterface(e, &IID_IMFMediaEngineEx, (void **)&ex), S_OK);
    IMFMediaEngine_Release(e);
    return ex;
}

/// Tick until `event` comes after the events from `from` on, or `ms` are over;
/// the pictures that there were. `rising` is whether their times rose, and
/// `back` how often they went back.
static int pump(IMFMediaEngineEx *e, int from, DWORD event, DWORD ms, LONGLONG *last, int *back) {
    ULONGLONG end = GetTickCount64() + ms;
    int n = 0;
    *back = 0;
    *last = -1;
    while (find(from, event) < 0 && GetTickCount64() < end) {
        LONGLONG t = -1;
        if (IMFMediaEngineEx_OnVideoStreamTick(e, &t) == S_OK) {
            n++;
            *back += t <= *last;
            *last = t;
        }
        Sleep(4);
    }
    return n;
}

static void known(IMFMediaEngineEx *e) {
    DWORD w = 0, h = 0, x = 0, y = 0;
    check("load.ready", IMFMediaEngineEx_GetReadyState(e), MF_MEDIA_ENGINE_READY_HAVE_ENOUGH_DATA);
    check("load.network", IMFMediaEngineEx_GetNetworkState(e), MF_MEDIA_ENGINE_NETWORK_IDLE);
    check("load.has_video", IMFMediaEngineEx_HasVideo(e), TRUE);
    check("load.has_audio", IMFMediaEngineEx_HasAudio(e), TRUE);
    HR("load.size", IMFMediaEngineEx_GetNativeVideoSize(e, &w, &h), S_OK);
    check("load.size.width", w, WIDTH);
    check("load.size.height", h, HEIGHT);
    HR("load.shape", IMFMediaEngineEx_GetVideoAspectRatio(e, &x, &y), S_OK);
    check("load.shape.is_4_to_3", x * 3 == y * 4 && x > 0, 1);
    check("load.duration", close_to(IMFMediaEngineEx_GetDuration(e), 1.0, 0.1), 1);
    check("load.paused", IMFMediaEngineEx_IsPaused(e), TRUE);
    check("load.ended", IMFMediaEngineEx_IsEnded(e), FALSE);
    check("load.time", close_to(IMFMediaEngineEx_GetCurrentTime(e), 0, 0), 1);
    IMFMediaError *error = (IMFMediaError *)&notify;
    HR("load.error", IMFMediaEngineEx_GetError(e, &error), S_OK);
    check("load.error.is_none", error == NULL, 1);
}

static const DWORD RED = 0xFFFF0000, BLUE = 0xFF0000FF, WHITE = 0xFFFFFFFF, BLACK = 0xFF000000;

static void shown(const char *name, IMFMediaEngineEx *e, ID3D11Texture2D *t, DWORD left) {
    char what[64];
    sprintf(what, "%s.transfer", name);
    RECT all = {0, 0, WIDTH, HEIGHT};
    HR(what, IMFMediaEngineEx_TransferVideoFrame(e, (IUnknown *)t, NULL, &all, NULL), S_OK);
    read_back(t, WIDTH, HEIGHT, DXGI_FORMAT_B8G8R8A8_UNORM);
    sprintf(what, "%s.left", name);
    pixel(what, pixels[24 * WIDTH + 10], left);
    sprintf(what, "%s.right_above", name);
    pixel(what, pixels[10 * WIDTH + 50], WHITE);
    sprintf(what, "%s.right_below", name);
    pixel(what, pixels[38 * WIDTH + 50], BLACK);
}

static void scaled(IMFMediaEngineEx *e) {
    // 64x48 in 128x128 is 128x96, 16 rows under the top.
    ID3D11Texture2D *t = texture(128, 128, DXGI_FORMAT_R8G8B8A8_UNORM, 0);
    if (!t)
        return;
    RECT all = {0, 0, 128, 128};
    MFARGB green = {0, 255, 0, 255};
    HR("scaled.transfer", IMFMediaEngineEx_TransferVideoFrame(e, (IUnknown *)t, NULL, &all, &green), S_OK);
    read_back(t, 128, 128, DXGI_FORMAT_R8G8B8A8_UNORM);
    pixel("scaled.border_above", pixels[8 * 128 + 64], 0xFF00FF00);
    pixel("scaled.border_below", pixels[120 * 128 + 64], 0xFF00FF00);
    pixel("scaled.left", pixels[64 * 128 + 20], 0xFF0000FF);
    pixel("scaled.right_above", pixels[24 * 128 + 100], WHITE);
    pixel("scaled.right_below", pixels[104 * 128 + 100], BLACK);
    // The right half alone, above, in a part of the texture.
    MFVideoNormalizedRect part = {0.5f, 0, 1, 0.5f};
    RECT corner = {0, 0, 32, 24};
    HR("part.transfer", IMFMediaEngineEx_TransferVideoFrame(e, (IUnknown *)t, &part, &corner, NULL), S_OK);
    read_back(t, 128, 128, DXGI_FORMAT_R8G8B8A8_UNORM);
    pixel("part.inside", pixels[12 * 128 + 16], WHITE);
    pixel("part.outside", pixels[8 * 128 + 64], 0xFF00FF00);
    RECT beyond = {0, 0, 129, 24};
    check("part.beyond_the_texture",
          FAILED(IMFMediaEngineEx_TransferVideoFrame(e, (IUnknown *)t, NULL, &beyond, NULL)), 1);
    ID3D11Texture2D_Release(t);
}

static void played(IMFMediaEngineEx *e, ID3D11Texture2D *t) {
    int from = event_count, back;
    LONGLONG last;
    ULONGLONG start = GetTickCount64();
    // Nobody should hear the test.
    HR("play.mute", IMFMediaEngineEx_SetMuted(e, TRUE), S_OK);
    check("play.muted", IMFMediaEngineEx_GetMuted(e), TRUE);
    HR("play", IMFMediaEngineEx_Play(e), S_OK);
    check("play.paused", IMFMediaEngineEx_IsPaused(e), FALSE);
    int n = pump(e, from, MF_MEDIA_ENGINE_EVENT_ENDED, 10000, &last, &back);
    ULONGLONG took = GetTickCount64() - start;
    static const DWORD order[] = {MF_MEDIA_ENGINE_EVENT_PLAY, MF_MEDIA_ENGINE_EVENT_PLAYING,
                                  MF_MEDIA_ENGINE_EVENT_TIMEUPDATE, MF_MEDIA_ENGINE_EVENT_ENDED};
    check("play.events", in_order(from, order, 4), 1);
    // The first picture was shown before.
    check("play.pictures", n >= FRAMES / 2 && n < FRAMES, 1);
    check("play.times_rise", back, 0);
    check("play.last_time", last >= 9000000 && last < 10500000, 1);
    check("play.takes_its_second", took >= 900 && took < 2500, 1);
    check("play.ended", IMFMediaEngineEx_IsEnded(e), TRUE);
    check("play.time", close_to(IMFMediaEngineEx_GetCurrentTime(e), IMFMediaEngineEx_GetDuration(e), 0.06), 1);
    shown("play", e, t, BLUE);
}

static void sought(IMFMediaEngineEx *e, ID3D11Texture2D *t) {
    int from = event_count;
    HR("seek.pause", IMFMediaEngineEx_Pause(e), S_OK);
    HR("seek", IMFMediaEngineEx_SetCurrentTime(e, 0.25), S_OK);
    check("seek.sought", wait_for(from, MF_MEDIA_ENGINE_EVENT_SEEKED, 5000) >= 0, 1);
    static const DWORD order[] = {MF_MEDIA_ENGINE_EVENT_PAUSE, MF_MEDIA_ENGINE_EVENT_SEEKING,
                                  MF_MEDIA_ENGINE_EVENT_SEEKED};
    check("seek.events", in_order(from, order, 3), 1);
    check("seek.seeking", IMFMediaEngineEx_IsSeeking(e), FALSE);
    check("seek.ended", IMFMediaEngineEx_IsEnded(e), FALSE);
    check("seek.time", close_to(IMFMediaEngineEx_GetCurrentTime(e), 0.25, 0.001), 1);
    LONGLONG at = -1;
    HR("seek.tick", IMFMediaEngineEx_OnVideoStreamTick(e, &at), S_OK);
    check("seek.picture", at > 2100000 && at <= 2510000, 1);
    shown("seek", e, t, RED);
    HR("seek.second_tick", IMFMediaEngineEx_OnVideoStreamTick(e, &at), S_FALSE);
}

static void looped(IMFMediaEngineEx *e) {
    int from = event_count, back;
    LONGLONG last;
    HR("loop.on", IMFMediaEngineEx_SetLoop(e, TRUE), S_OK);
    check("loop.is_on", IMFMediaEngineEx_GetLoop(e), TRUE);
    HR("loop.play", IMFMediaEngineEx_Play(e), S_OK);
    // From 0.25 s on, two and a half seconds are two starts at least.
    int n = pump(e, from, MF_MEDIA_ENGINE_EVENT_ENDED, 2500, &last, &back);
    check("loop.does_not_end", find(from, MF_MEDIA_ENGINE_EVENT_ENDED), -1);
    check("loop.pictures", n >= 40 && n <= 80, 1);
    check("loop.starts_again", back >= 2 && back <= 3, 1);
    check("loop.time", IMFMediaEngineEx_GetCurrentTime(e) <= 1.1, 1);
    HR("loop.off", IMFMediaEngineEx_SetLoop(e, FALSE), S_OK);
    check("loop.then_ends", wait_for(from, MF_MEDIA_ENGINE_EVENT_ENDED, 5000) >= 0, 1);
}

static void file(IMFMediaEngineEx *e) {
    WCHAR path[MAX_PATH + 32];
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11_media_engine.mp4");
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD n = 0;
    WriteFile(f, clip_, sizeof clip_, &n, NULL);
    CloseHandle(f);
    int from = event_count;
    HR("file.auto_play", IMFMediaEngineEx_SetAutoPlay(e, TRUE), S_OK);
    HR("file.source", IMFMediaEngineEx_SetSource(e, path), S_OK);
    check("file.plays", wait_for(from, MF_MEDIA_ENGINE_EVENT_PLAYING, 5000) >= 0, 1);
    static const DWORD order[] = {MF_MEDIA_ENGINE_EVENT_EMPTIED, MF_MEDIA_ENGINE_EVENT_LOADSTART,
                                  MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA, MF_MEDIA_ENGINE_EVENT_PLAY,
                                  MF_MEDIA_ENGINE_EVENT_PLAYING};
    check("file.events", in_order(from, order, 5), 1);
    BSTR url = NULL;
    HR("file.address", IMFMediaEngineEx_GetCurrentSource(e, &url), S_OK);
    check("file.address.is_it", url && !wcscmp(url, path), 1);
    SysFreeString(url);
    check("file.ends", wait_for(from, MF_MEDIA_ENGINE_EVENT_ENDED, 5000) >= 0, 1);
    HR("file.auto_play_off", IMFMediaEngineEx_SetAutoPlay(e, FALSE), S_OK);
}

static void bad(IMFMediaEngineEx *e) {
    static const unsigned char nothing[4096] = "This is no medium.";
    Stream s;
    stream_init(&s, nothing, sizeof nothing);
    int from = event_count;
    HR("bad.source", IMFMediaEngineEx_SetSourceFromByteStream(e, &s.iface, (BSTR)L"none.mp4"), S_OK);
    int at = wait_for(from, MF_MEDIA_ENGINE_EVENT_ERROR, 5000);
    check("bad.error", at >= 0, 1);
    if (at >= 0) {
        check("bad.error.code", events[at].first, MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED);
        check("bad.error.why", FAILED(events[at].second), 1);
    }
    IMFMediaError *error = NULL;
    HR("bad.get_error", IMFMediaEngineEx_GetError(e, &error), S_OK);
    if (error) {
        check("bad.get_error.code", IMFMediaError_GetErrorCode(error), MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED);
        IMFMediaError_Release(error);
    }
    check("bad.has_video", IMFMediaEngineEx_HasVideo(e), FALSE);
    // The next source lets go of the stream.
    Stream again;
    stream_init(&again, clip_, sizeof clip_);
    from = event_count;
    IMFMediaEngineEx_SetSourceFromByteStream(e, &again.iface, NULL);
    check("bad.then_a_good_one", wait_for(from, MF_MEDIA_ENGINE_EVENT_CANPLAYTHROUGH, 5000) >= 0, 1);
    check("bad.stream_refs", s.refs, 1);
    HR("end.shutdown", IMFMediaEngineEx_Shutdown(e), S_OK);
    HR("end.play", IMFMediaEngineEx_Play(e), MF_E_SHUTDOWN);
    check("end.engine_refs", IMFMediaEngineEx_Release(e), 0);
    check("end.stream_refs", again.refs, 1);
    check("end.callback_refs", notify_refs, 1);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    main_thread = GetCurrentThreadId();
    news = CreateEventA(NULL, FALSE, FALSE, NULL);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HR("mf.startup", MFStartup(MF_VERSION, MFSTARTUP_FULL), S_OK);
    HR("class.factory",
       CoCreateInstance(&CLSID_MFMediaEngineClassFactory, NULL, CLSCTX_ALL, &IID_IMFMediaEngineClassFactory,
                        (void **)&factory),
       S_OK);
    if (!factory || !direct3d())
        return failures + 1;
    newer();
    UINT token = 0;
    HR("dxgi.manager", MFCreateDXGIDeviceManager(&token, &manager), S_OK);
    HR("dxgi.device", IMFDXGIDeviceManager_ResetDevice(manager, (IUnknown *)device, token), S_OK);

    IMFMediaEngineEx *e = engine_of();
    if (!e)
        return failures + 1;
    Stream s;
    stream_init(&s, clip_, sizeof clip_);
    BSTR url = SysAllocString(L"clip.mp4");
    HR("load.source", IMFMediaEngineEx_SetSourceFromByteStream(e, &s.iface, url), S_OK);
    SysFreeString(url);
    check("load.can_play", wait_for(0, MF_MEDIA_ENGINE_EVENT_CANPLAYTHROUGH, 10000) >= 0, 1);
    static const DWORD order[] = {MF_MEDIA_ENGINE_EVENT_LOADSTART, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
                                  MF_MEDIA_ENGINE_EVENT_LOADEDDATA, MF_MEDIA_ENGINE_EVENT_CANPLAY,
                                  MF_MEDIA_ENGINE_EVENT_CANPLAYTHROUGH};
    check("load.events", in_order(0, order, 5), 1);
    check("load.first_picture", find(0, MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY) >= 0, 1);
    check("load.does_not_play", find(0, MF_MEDIA_ENGINE_EVENT_PLAYING), -1);
    known(e);

    ID3D11Texture2D *t = texture(WIDTH, HEIGHT, DXGI_FORMAT_B8G8R8A8_UNORM, 0);
    LONGLONG at = -1;
    HR("first.tick", IMFMediaEngineEx_OnVideoStreamTick(e, &at), S_OK);
    check("first.time", at, 0);
    HR("first.second_tick", IMFMediaEngineEx_OnVideoStreamTick(e, &at), S_FALSE);
    shown("first", e, t, RED);
    scaled(e);
    played(e, t);
    sought(e, t);
    looped(e);
    file(e);
    bad(e);
    check("events.not_on_the_programs_thread", foreign, 0);

    ID3D11Texture2D_Release(t);
    IMFDXGIDeviceManager_Release(manager);
    IMFMediaEngineClassFactory_Release(factory);
    ID3D11DeviceContext_Release(context);
    ID3D11Device_Release(device);
    MFShutdown();
    printf("failures: %d\n", failures);
    return failures;
}
