// level: crt
// link: mfplat ole32 oleaut32
// cflags: -Wno-c23-extensions
//
// M11, D1661: textures shared between Direct3D 12 and Direct3D 11, and between
// two Direct3D 11 devices.
//
//   d3d12     a texture of a Direct3D 12 device, shared by an NT handle and
//             opened in Direct3D 11: its description, a colour from 11 read in
//             12, and a colour from 12 read in 11
//   video     IMFMediaEngine::TransferVideoFrame into the texture that 11
//             opened, read in 12
//   fence     a Direct3D 12 fence that 11 signals
//   named     a texture of one Direct3D 11 device, shared with a name, opened by
//             its handle on another; the name is taken while there is a handle.
//             (OpenSharedResourceByName is not written in DXVK 3.2.1, nor
//             OpenSharedHandleByName in vkd3d-proton 3.2)
//   mutex     its keyed mutex: one holder, the key it is released with, a wait
//             that times out, and one that a release ends
//   global    the older handle of IDXGIResource::GetSharedHandle
//   child     a texture whose handle a child process inherits: it opens it, sees
//             what is in it and paints over it
//   bad       an event's handle, a closed one, none
//   kmt       the D3DKMT functions behind it: a description and too little room
//             for it, bad handles, handles of other objects
//
// Direct3D 12 is skipped, with a line, in a System32 without it.
// Self-checking: "<check>: ok" or "<check>: FAIL (got, wanted)"; exits with the
// failures. What Direct3D's documentation says is checked; the D3DKMT statuses
// are minwine's (inferred), on Windows those lines may differ.
#define COBJMACROS
#define INITGUID
#define CINTERFACE
#include <windows.h>
#include <d3d11_4.h>
#include <d3d12.h>
#include <dxgi1_4.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mfmediaengine.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "m11_media_clip.h"
enum { WIDTH = 64, HEIGHT = 48 };

static int failures;

static void check(const char *what, long long got, long long want) {
    if (got == want) {
        printf("%s: ok\n", what);
        return;
    }
    printf("%s: FAIL (%lld, %lld)\n", what, got, want);
    failures++;
}
static void hr(const char *what, HRESULT got, HRESULT want) {
    if (got == want) {
        printf("%s: ok\n", what);
        return;
    }
    printf("%s: FAIL (%08lx, %08lx)\n", what, (unsigned long)got, (unsigned long)want);
    failures++;
}
/// Is the pixel `got` the colour `want`, each byte within 12?
static void pixel(const char *what, DWORD got, DWORD want) {
    int near_ = 1;
    for (int i = 0; i < 32; i += 8)
        near_ &= abs((int)(got >> i & 0xFF) - (int)(want >> i & 0xFF)) <= 12;
    if (near_) {
        printf("%s: ok\n", what);
        return;
    }
    printf("%s: FAIL (%08lx, %08lx)\n", what, got, want);
    failures++;
}

// ---------------------------------------------------------------- Direct3D 11

typedef struct {
    ID3D11Device5 *device;
    ID3D11DeviceContext4 *context;
} Eleven;

static IDXGIAdapter1 *adapter;

static int eleven(Eleven *e) {
    static PFN_D3D11_CREATE_DEVICE create;
    if (!create) {
        HMODULE m = LoadLibraryA("d3d11.dll");
        create = m ? (PFN_D3D11_CREATE_DEVICE)(void *)GetProcAddress(m, "D3D11CreateDevice") : NULL;
    }
    check("d3d11.load", create != NULL, 1);
    if (!create)
        return 0;
    ID3D11Device *d = NULL;
    ID3D11DeviceContext *c = NULL;
    HRESULT h = create((IDXGIAdapter *)adapter, D3D_DRIVER_TYPE_UNKNOWN, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0,
                       D3D11_SDK_VERSION, &d, NULL, &c);
    hr("d3d11.device", h, S_OK);
    if (FAILED(h))
        return 0;
    hr("d3d11.device5", ID3D11Device_QueryInterface(d, &IID_ID3D11Device5, (void **)&e->device), S_OK);
    hr("d3d11.context4", ID3D11DeviceContext_QueryInterface(c, &IID_ID3D11DeviceContext4, (void **)&e->context), S_OK);
    ID3D11Device_Release(d);
    ID3D11DeviceContext_Release(c);
    return e->device && e->context;
}

static void finish(Eleven *e) {
    D3D11_QUERY_DESC d = {D3D11_QUERY_EVENT, 0};
    ID3D11Query *q = NULL;
    if (FAILED(ID3D11Device5_CreateQuery(e->device, &d, &q)))
        return;
    ID3D11DeviceContext4_End(e->context, (ID3D11Asynchronous *)q);
    ID3D11DeviceContext4_Flush(e->context);
    while (ID3D11DeviceContext4_GetData(e->context, (ID3D11Asynchronous *)q, NULL, 0, 0) == S_FALSE)
        Sleep(1);
    ID3D11Query_Release(q);
}

static void clear(Eleven *e, ID3D11Texture2D *t, const float *colour) {
    ID3D11RenderTargetView *v = NULL;
    hr("d3d11.view", ID3D11Device5_CreateRenderTargetView(e->device, (ID3D11Resource *)t, NULL, &v), S_OK);
    if (!v)
        return;
    ID3D11DeviceContext4_ClearRenderTargetView(e->context, v, colour);
    ID3D11RenderTargetView_Release(v);
    finish(e);
}

/// The pixel in the middle of `t`.
static DWORD middle(Eleven *e, ID3D11Texture2D *t) {
    D3D11_TEXTURE2D_DESC d;
    ID3D11Texture2D_GetDesc(t, &d);
    d.Usage = D3D11_USAGE_STAGING;
    d.BindFlags = d.MiscFlags = 0;
    d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ID3D11Texture2D *s = NULL;
    if (FAILED(ID3D11Device5_CreateTexture2D(e->device, &d, NULL, &s)))
        return 0xBADBAD01;
    ID3D11DeviceContext4_CopyResource(e->context, (ID3D11Resource *)s, (ID3D11Resource *)t);
    D3D11_MAPPED_SUBRESOURCE m;
    DWORD v = 0xBADBAD02;
    if (SUCCEEDED(ID3D11DeviceContext4_Map(e->context, (ID3D11Resource *)s, 0, D3D11_MAP_READ, 0, &m))) {
        memcpy(&v, (const char *)m.pData + d.Height / 2 * m.RowPitch + d.Width / 2 * 4, 4);
        ID3D11DeviceContext4_Unmap(e->context, (ID3D11Resource *)s, 0);
    }
    ID3D11Texture2D_Release(s);
    return v;
}

// ---------------------------------------------------------------- Direct3D 12

typedef struct {
    ID3D12Device *device;
    ID3D12CommandQueue *queue;
    ID3D12CommandAllocator *allocator;
    ID3D12GraphicsCommandList *list;
    ID3D12DescriptorHeap *views;
    ID3D12Fence *fence;
    UINT64 value;
} Twelve;

static int twelve(Twelve *t) {
    HMODULE m = LoadLibraryA("d3d12.dll");
    PFN_D3D12_CREATE_DEVICE create = m ? (PFN_D3D12_CREATE_DEVICE)(void *)GetProcAddress(m, "D3D12CreateDevice") : NULL;
    if (!create) {
        printf("d3d12: none here\n");
        return 0;
    }
    HRESULT h = create((IUnknown *)adapter, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&t->device);
    hr("d3d12.device", h, S_OK);
    if (FAILED(h))
        return 0;
    ID3D12Device *d = t->device;
    D3D12_COMMAND_QUEUE_DESC q = {.Type = D3D12_COMMAND_LIST_TYPE_DIRECT};
    D3D12_DESCRIPTOR_HEAP_DESC v = {.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV, .NumDescriptors = 1};
    h = ID3D12Device_CreateCommandQueue(d, &q, &IID_ID3D12CommandQueue, (void **)&t->queue);
    if (SUCCEEDED(h))
        h = ID3D12Device_CreateCommandAllocator(d, q.Type, &IID_ID3D12CommandAllocator, (void **)&t->allocator);
    if (SUCCEEDED(h))
        h = ID3D12Device_CreateCommandList(d, 0, q.Type, t->allocator, NULL, &IID_ID3D12GraphicsCommandList,
                                           (void **)&t->list);
    if (SUCCEEDED(h))
        h = ID3D12Device_CreateDescriptorHeap(d, &v, &IID_ID3D12DescriptorHeap, (void **)&t->views);
    if (SUCCEEDED(h))
        h = ID3D12Device_CreateFence(d, 0, D3D12_FENCE_FLAG_NONE, &IID_ID3D12Fence, (void **)&t->fence);
    hr("d3d12.objects", h, S_OK);
    return SUCCEEDED(h);
}

/// The list runs, and is ready for more.
static void run(Twelve *t) {
    ID3D12GraphicsCommandList_Close(t->list);
    ID3D12CommandList *l = (ID3D12CommandList *)t->list;
    ID3D12CommandQueue_ExecuteCommandLists(t->queue, 1, &l);
    ID3D12CommandQueue_Signal(t->queue, t->fence, ++t->value);
    HANDLE done = CreateEventA(NULL, FALSE, FALSE, NULL);
    ID3D12Fence_SetEventOnCompletion(t->fence, t->value, done);
    check("d3d12.ran", WaitForSingleObject(done, 20000), WAIT_OBJECT_0);
    CloseHandle(done);
    ID3D12CommandAllocator_Reset(t->allocator);
    ID3D12GraphicsCommandList_Reset(t->list, t->allocator, NULL);
}

static void become(Twelve *t, ID3D12Resource *r, D3D12_RESOURCE_STATES from, D3D12_RESOURCE_STATES to) {
    D3D12_RESOURCE_BARRIER b = {.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION};
    b.Transition.pResource = r;
    b.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    b.Transition.StateBefore = from;
    b.Transition.StateAfter = to;
    ID3D12GraphicsCommandList_ResourceBarrier(t->list, 1, &b);
}

static ID3D12Resource *texture12(Twelve *t, D3D12_RESOURCE_FLAGS flags) {
    D3D12_HEAP_PROPERTIES heap = {.Type = D3D12_HEAP_TYPE_DEFAULT};
    D3D12_RESOURCE_DESC d = {.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                             .Width = WIDTH,
                             .Height = HEIGHT,
                             .DepthOrArraySize = 1,
                             .MipLevels = 1,
                             .Format = DXGI_FORMAT_B8G8R8A8_UNORM,
                             .SampleDesc = {1, 0},
                             .Flags = flags};
    ID3D12Resource *r = NULL;
    hr("d3d12.texture",
       ID3D12Device_CreateCommittedResource(t->device, &heap, D3D12_HEAP_FLAG_SHARED, &d, D3D12_RESOURCE_STATE_COMMON, NULL,
                                            &IID_ID3D12Resource, (void **)&r),
       S_OK);
    return r;
}

static DWORD pixels[WIDTH * HEIGHT];

static void read12(Twelve *t, ID3D12Resource *r) {
    enum { PITCH = 256 };
    D3D12_HEAP_PROPERTIES heap = {.Type = D3D12_HEAP_TYPE_READBACK};
    D3D12_RESOURCE_DESC d = {.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER,
                             .Width = PITCH * HEIGHT,
                             .Height = 1,
                             .DepthOrArraySize = 1,
                             .MipLevels = 1,
                             .SampleDesc = {1, 0},
                             .Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR};
    ID3D12Resource *b = NULL;
    memset(pixels, 0x77, sizeof pixels);
    ID3D12Device_CreateCommittedResource(t->device, &heap, D3D12_HEAP_FLAG_NONE, &d, D3D12_RESOURCE_STATE_COPY_DEST, NULL,
                                         &IID_ID3D12Resource, (void **)&b);
    if (!b)
        return;
    D3D12_TEXTURE_COPY_LOCATION to = {.pResource = b, .Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT};
    to.PlacedFootprint.Footprint.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    to.PlacedFootprint.Footprint.Width = WIDTH;
    to.PlacedFootprint.Footprint.Height = HEIGHT;
    to.PlacedFootprint.Footprint.Depth = 1;
    to.PlacedFootprint.Footprint.RowPitch = PITCH;
    D3D12_TEXTURE_COPY_LOCATION from = {.pResource = r, .Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX};
    become(t, r, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE);
    ID3D12GraphicsCommandList_CopyTextureRegion(t->list, &to, 0, 0, 0, &from, NULL);
    become(t, r, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON);
    run(t);
    const char *p = NULL;
    if (SUCCEEDED(ID3D12Resource_Map(b, 0, NULL, (void **)&p)))
        for (int y = 0; y < HEIGHT; y++)
            memcpy(pixels + y * WIDTH, p + y * PITCH, WIDTH * 4);
    ID3D12Resource_Release(b);
}

static void clear12(Twelve *t, ID3D12Resource *r, const float *colour) {
    D3D12_CPU_DESCRIPTOR_HANDLE at;
    t->views->lpVtbl->GetCPUDescriptorHandleForHeapStart(t->views, &at);
    ID3D12Device_CreateRenderTargetView(t->device, r, NULL, at);
    become(t, r, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_RENDER_TARGET);
    ID3D12GraphicsCommandList_ClearRenderTargetView(t->list, at, colour, 0, NULL);
    become(t, r, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COMMON);
    run(t);
}

// ---------------------------------------------------------------- the video

static HANDLE ready;

static HRESULT WINAPI n_qi(IMFMediaEngineNotify *n, REFIID iid, void **out) {
    *out = IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IMFMediaEngineNotify) ? n : NULL;
    return *out ? S_OK : E_NOINTERFACE;
}
static ULONG WINAPI n_ref(IMFMediaEngineNotify *n) {
    return 1;
}
static HRESULT WINAPI n_event(IMFMediaEngineNotify *n, DWORD event, DWORD_PTR first, DWORD second) {
    if (event == MF_MEDIA_ENGINE_EVENT_LOADEDDATA || event == MF_MEDIA_ENGINE_EVENT_ERROR)
        SetEvent(ready);
    return S_OK;
}
static IMFMediaEngineNotifyVtbl n_vtbl = {n_qi, n_ref, n_ref, n_event};
static IMFMediaEngineNotify notify = {&n_vtbl};

/// The clip's first picture into `t` of `e`.
static void video(Eleven *e, ID3D11Texture2D *t) {
    ready = CreateEventA(NULL, FALSE, FALSE, NULL);
    hr("video.startup", MFStartup(MF_VERSION, MFSTARTUP_FULL), S_OK);
    UINT token;
    IMFDXGIDeviceManager *manager = NULL;
    IMFMediaEngineClassFactory *factory = NULL;
    IMFAttributes *a = NULL;
    IMFMediaEngine *m = NULL;
    IMFMediaEngineEx *ex = NULL;
    Stream s;
    stream_init(&s, clip_, sizeof clip_);
    hr("video.manager", MFCreateDXGIDeviceManager(&token, &manager), S_OK);
    hr("video.reset", IMFDXGIDeviceManager_ResetDevice(manager, (IUnknown *)e->device, token), S_OK);
    hr("video.factory",
       CoCreateInstance(&CLSID_MFMediaEngineClassFactory, NULL, CLSCTX_ALL, &IID_IMFMediaEngineClassFactory,
                        (void **)&factory),
       S_OK);
    if (!factory)
        return;
    MFCreateAttributes(&a, 3);
    IMFAttributes_SetUnknown(a, &MF_MEDIA_ENGINE_CALLBACK, (IUnknown *)&notify);
    IMFAttributes_SetUnknown(a, &MF_MEDIA_ENGINE_DXGI_MANAGER, (IUnknown *)manager);
    IMFAttributes_SetUINT32(a, &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM);
    hr("video.engine", IMFMediaEngineClassFactory_CreateInstance(factory, 0, a, &m), S_OK);
    if (!m)
        return;
    hr("video.ex", IMFMediaEngine_QueryInterface(m, &IID_IMFMediaEngineEx, (void **)&ex), S_OK);
    BSTR url = SysAllocString(L"clip.mp4");
    hr("video.source", IMFMediaEngineEx_SetSourceFromByteStream(ex, &s.iface, url), S_OK);
    check("video.ready", WaitForSingleObject(ready, 20000), WAIT_OBJECT_0);
    RECT all = {0, 0, WIDTH, HEIGHT};
    hr("video.transfer", IMFMediaEngineEx_TransferVideoFrame(ex, (IUnknown *)t, NULL, &all, NULL), S_OK);
    finish(e);
    IMFMediaEngineEx_Shutdown(ex);
    IMFMediaEngineEx_Release(ex);
    IMFMediaEngine_Release(m);
    IMFAttributes_Release(a);
    IMFMediaEngineClassFactory_Release(factory);
    IMFDXGIDeviceManager_Release(manager);
    SysFreeString(url);
    MFShutdown();
}

// ---------------------------------------------------------------- the checks

static const float RED[4] = {1, 0, 0, 1}, GREEN[4] = {0, 1, 0, 1}, BLUE[4] = {0, 0, 1, 1};
enum { RED_PIXEL = (int)0xFFFF0000, GREEN_PIXEL = (int)0xFF00FF00, BLUE_PIXEL = (int)0xFF0000FF };

static void between_12_and_11(Twelve *t, Eleven *e, D3D12_RESOURCE_FLAGS flags, int with_video) {
    ID3D12Resource *r = texture12(t, flags);
    if (!r)
        return;
    HANDLE h = NULL;
    hr("d3d12.share", ID3D12Device_CreateSharedHandle(t->device, (ID3D12DeviceChild *)r, NULL, GENERIC_ALL, NULL, &h), S_OK);
    ID3D11Texture2D *in11 = NULL;
    hr("d3d12.open_in_11", ID3D11Device5_OpenSharedResource1(e->device, h, &IID_ID3D11Texture2D, (void **)&in11), S_OK);
    check("d3d12.close", CloseHandle(h), TRUE);
    if (in11) {
        D3D11_TEXTURE2D_DESC d;
        ID3D11Texture2D_GetDesc(in11, &d);
        check("d3d12.size", d.Width == WIDTH && d.Height == HEIGHT && d.MipLevels == 1 && d.ArraySize == 1, 1);
        check("d3d12.format", d.Format, DXGI_FORMAT_B8G8R8A8_UNORM);
        check("d3d12.render_target", !!(d.BindFlags & D3D11_BIND_RENDER_TARGET), 1);
        clear(e, in11, RED);
        read12(t, r);
        pixel("d3d12.sees_11", pixels[HEIGHT / 2 * WIDTH + WIDTH / 2], RED_PIXEL);
        clear12(t, r, GREEN);
        pixel("d3d11.sees_12", middle(e, in11), GREEN_PIXEL);
        if (with_video) {
            video(e, in11);
            read12(t, r);
            pixel("video.left", pixels[HEIGHT / 2 * WIDTH + WIDTH / 4], RED_PIXEL);
            pixel("video.above", pixels[HEIGHT / 4 * WIDTH + WIDTH * 3 / 4], 0xFFFFFFFF);
            pixel("video.below", pixels[HEIGHT * 3 / 4 * WIDTH + WIDTH * 3 / 4], 0xFF000000);
        }
        // The texture stays 11's when 12 has let it go.
        ID3D12Resource_Release(r);
        r = NULL;
        clear(e, in11, BLUE);
        pixel("d3d12.outlived", middle(e, in11), BLUE_PIXEL);
        ID3D11Texture2D_Release(in11);
    }
    if (r)
        ID3D12Resource_Release(r);
}

static void fence(Twelve *t, Eleven *e) {
    ID3D12Fence *f = NULL;
    ID3D11Fence *in11 = NULL;
    HANDLE h = NULL;
    hr("fence.create", ID3D12Device_CreateFence(t->device, 3, D3D12_FENCE_FLAG_SHARED, &IID_ID3D12Fence, (void **)&f), S_OK);
    if (!f)
        return;
    hr("fence.share", ID3D12Device_CreateSharedHandle(t->device, (ID3D12DeviceChild *)f, NULL, GENERIC_ALL, NULL, &h), S_OK);
    hr("fence.open", ID3D11Device5_OpenSharedFence(e->device, h, &IID_ID3D11Fence, (void **)&in11), S_OK);
    CloseHandle(h);
    if (in11) {
        check("fence.value", ID3D11Fence_GetCompletedValue(in11), 3);
        HANDLE done = CreateEventA(NULL, FALSE, FALSE, NULL);
        ID3D12Fence_SetEventOnCompletion(f, 7, done);
        hr("fence.signal", ID3D11DeviceContext4_Signal(e->context, in11, 7), S_OK);
        ID3D11DeviceContext4_Flush(e->context);
        check("fence.reached", WaitForSingleObject(done, 20000), WAIT_OBJECT_0);
        CloseHandle(done);
        ID3D11Fence_Release(in11);
    }
    ID3D12Fence_Release(f);
}

static ID3D11Texture2D *texture11(Eleven *e, UINT misc) {
    D3D11_TEXTURE2D_DESC d = {WIDTH,
                              HEIGHT,
                              1,
                              1,
                              DXGI_FORMAT_B8G8R8A8_UNORM,
                              {1, 0},
                              D3D11_USAGE_DEFAULT,
                              D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
                              0,
                              misc};
    ID3D11Texture2D *t = NULL;
    hr("d3d11.texture", ID3D11Device5_CreateTexture2D(e->device, &d, NULL, &t), S_OK);
    return t;
}

static IDXGIKeyedMutex *mutex_of(ID3D11Texture2D *t) {
    IDXGIKeyedMutex *m = NULL;
    hr("mutex.interface", ID3D11Texture2D_QueryInterface(t, &IID_IDXGIKeyedMutex, (void **)&m), S_OK);
    return m;
}

static DWORD WINAPI release_later(void *m) {
    Sleep(200);
    return IDXGIKeyedMutex_ReleaseSync((IDXGIKeyedMutex *)m, 5);
}

static void between_11_and_11(Eleven *a, Eleven *b) {
    static const WCHAR name[] = L"Local\\m11_shared_texture";
    const DWORD access = DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE;
    ID3D11Texture2D *t = texture11(a, D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX);
    if (!t)
        return;
    IDXGIResource1 *r = NULL;
    HANDLE h = NULL;
    hr("named.resource", ID3D11Texture2D_QueryInterface(t, &IID_IDXGIResource1, (void **)&r), S_OK);
    hr("named.share", IDXGIResource1_CreateSharedHandle(r, NULL, access, name, &h), S_OK);
    ID3D11Texture2D *by_handle = NULL;
    hr("named.open", ID3D11Device5_OpenSharedResource1(b->device, h, &IID_ID3D11Texture2D, (void **)&by_handle), S_OK);
    if (by_handle) {
        D3D11_TEXTURE2D_DESC d;
        ID3D11Texture2D_GetDesc(by_handle, &d);
        check("named.size", d.Width == WIDTH && d.Height == HEIGHT, 1);
        check("named.misc", !!(d.MiscFlags & D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX), 1);
        IDXGIKeyedMutex *ma = mutex_of(t), *mb = mutex_of(by_handle);
        if (ma && mb) {
            hr("mutex.first", IDXGIKeyedMutex_AcquireSync(ma, 0, 1000), S_OK);
            hr("mutex.held", IDXGIKeyedMutex_AcquireSync(mb, 0, 20), WAIT_TIMEOUT);
            clear(a, t, GREEN);
            hr("mutex.release", IDXGIKeyedMutex_ReleaseSync(ma, 1), S_OK);
            hr("mutex.other_key", IDXGIKeyedMutex_AcquireSync(mb, 0, 20), WAIT_TIMEOUT);
            hr("mutex.second", IDXGIKeyedMutex_AcquireSync(mb, 1, 1000), S_OK);
            pixel("named.sees_it", middle(b, by_handle), GREEN_PIXEL);
            clear(b, by_handle, BLUE);
            HANDLE later = CreateThread(NULL, 0, release_later, mb, 0, NULL);
            ULONGLONG from = GetTickCount64();
            hr("mutex.waits", IDXGIKeyedMutex_AcquireSync(ma, 5, 10000), S_OK);
            check("mutex.waited", GetTickCount64() - from < 5000, 1);
            pixel("named.back", middle(a, t), BLUE_PIXEL);
            hr("mutex.release_last", IDXGIKeyedMutex_ReleaseSync(ma, 0), S_OK);
            check("mutex.not_held", FAILED(IDXGIKeyedMutex_ReleaseSync(ma, 0)), 1);
            WaitForSingleObject(later, INFINITE);
            CloseHandle(later);
        }
        if (ma)
            IDXGIKeyedMutex_Release(ma);
        if (mb)
            IDXGIKeyedMutex_Release(mb);
    }
    if (by_handle)
        ID3D11Texture2D_Release(by_handle);
    CloseHandle(h);
    hr("named.free", IDXGIResource1_CreateSharedHandle(r, NULL, access, name, &h), S_OK);
    CloseHandle(h);
    IDXGIResource1_Release(r);
    ID3D11Texture2D_Release(t);
}

static void global(Eleven *a, Eleven *b) {
    ID3D11Texture2D *t = texture11(a, D3D11_RESOURCE_MISC_SHARED), *in_b = NULL;
    if (!t)
        return;
    IDXGIResource *r = NULL;
    HANDLE h = NULL;
    ID3D11Texture2D_QueryInterface(t, &IID_IDXGIResource, (void **)&r);
    hr("global.handle", IDXGIResource_GetSharedHandle(r, &h), S_OK);
    hr("global.open", ID3D11Device5_OpenSharedResource(b->device, h, &IID_ID3D11Texture2D, (void **)&in_b), S_OK);
    if (in_b) {
        clear(a, t, RED);
        pixel("global.sees_it", middle(b, in_b), RED_PIXEL);
        ID3D11Texture2D_Release(in_b);
    }
    IDXGIResource_Release(r);
    ID3D11Texture2D_Release(t);
}

// The child process: exits with its failures.
static int child(Eleven *e, HANDLE h) {
    ID3D11Texture2D *t = NULL;
    hr("child.open", ID3D11Device5_OpenSharedResource1(e->device, h, &IID_ID3D11Texture2D, (void **)&t), S_OK);
    if (t) {
        pixel("child.sees_it", middle(e, t), GREEN_PIXEL);
        clear(e, t, BLUE);
        finish(e);
        ID3D11Texture2D_Release(t);
    }
    return failures;
}

static void other_process(Eleven *e) {
    ID3D11Texture2D *t = texture11(e, D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE);
    if (!t)
        return;
    IDXGIResource1 *r = NULL;
    HANDLE h = NULL;
    hr("child.resource", ID3D11Texture2D_QueryInterface(t, &IID_IDXGIResource1, (void **)&r), S_OK);
    hr("child.share", IDXGIResource1_CreateSharedHandle(r, NULL, GENERIC_ALL, NULL, &h), S_OK);
    check("child.inheritable", SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT), TRUE);
    clear(e, t, GREEN);
    finish(e);
    char line[2 * MAX_PATH], path[MAX_PATH];
    GetModuleFileNameA(NULL, path, sizeof path);
    snprintf(line, sizeof line, "\"%s\" child %u", path, (unsigned)(ULONG_PTR)h);
    fflush(stdout);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi = {0};
    check("child.start", CreateProcessA(path, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi), TRUE);
    if (pi.hProcess) {
        DWORD code = ~0u;
        check("child.end", WaitForSingleObject(pi.hProcess, 60000), WAIT_OBJECT_0);
        GetExitCodeProcess(pi.hProcess, &code);
        check("child.failures", code, 0);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        pixel("child.painted", middle(e, t), BLUE_PIXEL);
    }
    CloseHandle(h);
    IDXGIResource1_Release(r);
    ID3D11Texture2D_Release(t);
}

static void bad(Eleven *e) {
    HANDLE event = CreateEventA(NULL, FALSE, FALSE, NULL);
    ID3D11Texture2D *t = (void *)1;
    check("bad.event", FAILED(ID3D11Device5_OpenSharedResource1(e->device, event, &IID_ID3D11Texture2D, (void **)&t)), 1);
    CloseHandle(event);
    check("bad.closed", FAILED(ID3D11Device5_OpenSharedResource1(e->device, event, &IID_ID3D11Texture2D, (void **)&t)), 1);
    check("bad.none", FAILED(ID3D11Device5_OpenSharedResource1(e->device, NULL, &IID_ID3D11Texture2D, (void **)&t)), 1);
}

// ---------------------------------------------------------------- D3DKMT

typedef struct {
    LUID luid;
    UINT adapter;
} OpenAdapter;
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
    UINT64 initial;
    UINT global, local;
    void *data;
    UINT size, flags;
} CreateMutex2;
typedef struct {
    UINT mutex;
    UINT64 key;
    LARGE_INTEGER *timeout;
    UINT64 fence;
} Acquire;
typedef struct {
    UINT mutex;
    UINT64 key, fence;
} Release;
typedef struct {
    UINT global, local;
} OpenGlobal;
typedef struct {
    HANDLE handle;
    UINT local;
} OpenSync;

typedef struct {
    USHORT bytes, room;
    WCHAR *text;
} Name;
typedef struct {
    ULONG length;
    HANDLE root;
    Name *name;
    ULONG flags;
    void *descriptor, *quality;
} Attributes;
typedef LONG (WINAPI *ShareObjects)(UINT, const UINT *, Attributes *, DWORD, HANDLE *);

static LONG (WINAPI *kmt(const char *name))(void *) {
    LONG (WINAPI *f)(void *) = (LONG (WINAPI *)(void *))(void *)GetProcAddress(GetModuleHandleA("gdi32.dll"), name);
    if (!f) {
        printf("kmt.%s: FAIL (0, 1)\n", name);
        failures++;
        exit(failures);
    }
    return f;
}

static void functions(Eleven *e) {
    LoadLibraryA("gdi32.dll");
    DXGI_ADAPTER_DESC1 ad;
    IDXGIAdapter1_GetDesc1(adapter, &ad);
    OpenAdapter oa = {ad.AdapterLuid, 0};
    hr("kmt.adapter", kmt("D3DKMTOpenAdapterFromLuid")(&oa), 0);
    CreateKmtDevice cd = {.adapter = oa.adapter};
    hr("kmt.device", kmt("D3DKMTCreateDevice")(&cd), 0);

    ID3D11Texture2D *t = texture11(e, D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX);
    IDXGIResource1 *r = NULL;
    HANDLE h = NULL, event = CreateEventA(NULL, FALSE, FALSE, NULL);
    ID3D11Texture2D_QueryInterface(t, &IID_IDXGIResource1, (void **)&r);
    IDXGIResource1_CreateSharedHandle(r, NULL, GENERIC_ALL, NULL, &h);

    LONG (WINAPI *query)(void *) = kmt("D3DKMTQueryResourceInfoFromNtHandle");
    static unsigned char data[4096];
    QueryInfo q = {.device = cd.device, .handle = h};
    hr("kmt.size", query(&q), 0);
    check("kmt.described", q.size != 0 && q.size <= sizeof data && q.allocations == 1, 1);
    UINT whole = q.size;
    q.data = data;
    hr("kmt.description", query(&q), 0);
    q.size = whole - 1;
    hr("kmt.too_small", query(&q), (LONG)0xC0000023);
    check("kmt.size_again", q.size, whole);
    q = (QueryInfo){.device = cd.device, .handle = event};
    hr("kmt.event", query(&q), (LONG)0xC0000024);
    q = (QueryInfo){.device = cd.device, .handle = (HANDLE)0x7FFC};
    hr("kmt.no_handle", query(&q), (LONG)0xC0000008);
    q = (QueryInfo){.device = 0, .handle = h};
    hr("kmt.no_device", query(&q), (LONG)0xC000000D);
    q = (QueryInfo){.device = cd.device, .handle = h, .data = (void *)16, .size = 4096};
    hr("kmt.bad_pointer", query(&q), (LONG)0xC000000D);
    QueryGlobal g = {.device = cd.device, .global = 0x40000000};
    hr("kmt.no_global", kmt("D3DKMTQueryResourceInfo")(&g), (LONG)0xC000000D);
    OpenSync os = {h, 0};
    hr("kmt.not_a_sync_object", kmt("D3DKMTOpenSyncObjectFromNtHandle")(&os), (LONG)0xC0000024);

    CreateMutex2 m = {.initial = 7};
    hr("kmt.mutex", kmt("D3DKMTCreateKeyedMutex2")(&m), 0);
    OpenGlobal og = {m.global, 0};
    hr("kmt.mutex_open", kmt("D3DKMTOpenKeyedMutex")(&og), 0);
    LARGE_INTEGER now = {0};
    Acquire a = {.mutex = og.local, .key = 7, .timeout = &now};
    hr("kmt.acquire", kmt("D3DKMTAcquireKeyedMutex")(&a), 0);
    hr("kmt.acquire_held", kmt("D3DKMTAcquireKeyedMutex")(&a), 0x102);
    Release l = {m.local, 8, 42};
    hr("kmt.release", kmt("D3DKMTReleaseKeyedMutex")(&l), 0);
    hr("kmt.release_free", kmt("D3DKMTReleaseKeyedMutex")(&l), (LONG)0xC000000D);
    a.key = 8;
    hr("kmt.acquire_again", kmt("D3DKMTAcquireKeyedMutex")(&a), 0);
    check("kmt.fence_value", a.fence, 42);

    // A taken name, which DXVK 3.2.1 drops. It is there while a handle is.
    WCHAR text[] = L"\\BaseNamedObjects\\minwine-m11-shared-mutex";
    Name n = {sizeof text - 2, sizeof text, text};
    Attributes at = {.length = sizeof at, .name = &n};
    ShareObjects share = (ShareObjects)(void *)kmt("D3DKMTShareObjects");
    HANDLE first = NULL, second = NULL;
    hr("kmt.share", share(1, &m.local, &at, GENERIC_ALL, &first), 0);
    hr("kmt.name_taken", share(1, &m.local, &at, GENERIC_ALL, &second), (LONG)0xC0000035);
    CloseHandle(first);
    hr("kmt.name_free", share(1, &m.local, &at, GENERIC_ALL, &first), 0);
    CloseHandle(first);
    hr("kmt.share_none", share(0, &m.local, &at, GENERIC_ALL, &first), (LONG)0xC000000D);
    UINT pair[2] = {m.local, og.local};
    hr("kmt.share_pair", share(2, pair, &at, GENERIC_ALL, &first), (LONG)0xC000000D);

    hr("kmt.not_a_sync", kmt("D3DKMTDestroySynchronizationObject")(&m.local), (LONG)0xC000000D);
    hr("kmt.destroy", kmt("D3DKMTDestroyKeyedMutex")(&m.local), 0);
    hr("kmt.destroy_twice", kmt("D3DKMTDestroyKeyedMutex")(&m.local), (LONG)0xC000000D);
    hr("kmt.destroy_opened", kmt("D3DKMTDestroyKeyedMutex")(&og.local), 0);
    hr("kmt.mutex_gone", kmt("D3DKMTOpenKeyedMutex")(&og), (LONG)0xC000000D);

    kmt("D3DKMTDestroyDevice")(&cd.device);
    kmt("D3DKMTCloseAdapter")(&oa.adapter);
    CloseHandle(event);
    CloseHandle(h);
    IDXGIResource1_Release(r);
    ID3D11Texture2D_Release(t);
}

int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HMODULE m = LoadLibraryA("dxgi.dll");
    HRESULT(WINAPI * create)(REFIID, void **) =
        m ? (HRESULT(WINAPI *)(REFIID, void **))(void *)GetProcAddress(m, "CreateDXGIFactory1") : NULL;
    check("dxgi.load", create != NULL, 1);
    if (!create)
        return failures;
    IDXGIFactory1 *f = NULL;
    hr("dxgi.factory", create(&IID_IDXGIFactory1, (void **)&f), S_OK);
    hr("dxgi.adapter", IDXGIFactory1_EnumAdapters1(f, 0, &adapter), S_OK);
    Eleven a = {0}, b = {0};
    Twelve t = {0};
    if (!adapter || !eleven(&a))
        return failures + 1;
    if (argc == 3)
        return child(&a, (HANDLE)(ULONG_PTR)strtoul(argv[2], NULL, 10));
    if (!eleven(&b))
        return failures + 1;
    if (twelve(&t)) {
        between_12_and_11(&t, &a, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS, 1);
        between_12_and_11(&t, &a, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, 0);
        fence(&t, &a);
    }
    between_11_and_11(&a, &b);
    global(&a, &b);
    other_process(&a);
    bad(&a);
    functions(&a);
    printf("failures: %d\n", failures);
    return failures;
}
