// level: crt
// link: user32
//
// M10 (D765): a triangle drawn with Direct3D 12, read back and compared
// with the frame it should be (m10_frame.h). minwine's Direct3D 12 is
// vkd3d-proton 3.2 in System32 (`cargo xtask vkd3d-stage`), over DXVK's
// DXGI (`cargo xtask dxvk-stage`); on Windows it is the system's own. The
// DLLs are loaded at run time, so a System32 without them is a FAIL line,
// not a loader error.
//
//   check E-load     d3d12.dll and dxgi.dll load and export D3D12CreateDevice,
//                    D3D12SerializeRootSignature and CreateDXGIFactory1
//   check E-device   D3D12CreateDevice at feature level 11_0 on the first
//                    adapter (else WARP, which the "observe" line names), and
//                    the device's adapter LUID is that adapter's
//   check E-shaders  a root signature serialized and created; a graphics
//                    pipeline state from SM 5.0 bytecode this program
//                    assembles in a DXBC container with its checksum
//                    (m10_dxbc.h)
//   check E-frame    no window: a 64 x 64 R8G8B8A8_UNORM render target,
//                    cleared and drawn on a direct queue, copied to a
//                    readback buffer and mapped: every pixel off the
//                    triangle's edges is the expected colour within 3 of 255
//   check E-window   (argument "window") the same into a 128 x 128
//                    flip-model swap chain's back buffer on a window, read
//                    back before Present; then five frames presented, each on
//                    the back buffer IDXGISwapChain3 names
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. "observe" lines print what depends on the driver and
// what Windows' runtime checks that vkd3d-proton may not (a changed
// checksum).
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>

#include "m10_dxbc.h"
#include "m10_frame.h"
#include "statusname.h"

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

typedef HRESULT(WINAPI *CreateDevice)(IUnknown *, D3D_FEATURE_LEVEL, REFIID, void **);
typedef HRESULT(WINAPI *Serialize)(const D3D12_ROOT_SIGNATURE_DESC *, D3D_ROOT_SIGNATURE_VERSION, ID3DBlob **,
                                   ID3DBlob **);
typedef HRESULT(WINAPI *CreateFactory)(REFIID, void **);

typedef struct {
    float pos[4], color[4];
} Vertex;

static ID3D12Device *dev;
static ID3D12CommandQueue *queue;
static ID3D12CommandAllocator *alloc;
static ID3D12GraphicsCommandList *list;
static ID3D12Fence *fence;
static UINT64 fence_value;
static HANDLE fence_event;
static ID3D12RootSignature *root;
static ID3D12PipelineState *pso;
static ID3D12Resource *vbuf;
static uint8_t vs_blob[1024], ps_blob[1024];
static uint32_t vs_size, ps_size;

// Signal the queue and wait for the GPU to reach it.
static int wait_idle(const char *what) {
    fence_value++;
    HRESULT hr = ID3D12CommandQueue_Signal(queue, fence, fence_value);
    if (FAILED(hr)) {
        FAIL("%s: Signal %s", what, hresult_name(hr));
        return 0;
    }
    if (ID3D12Fence_GetCompletedValue(fence) < fence_value) {
        hr = ID3D12Fence_SetEventOnCompletion(fence, fence_value, fence_event);
        if (FAILED(hr) || WaitForSingleObject(fence_event, 10000) != WAIT_OBJECT_0) {
            FAIL("%s: the fence did not reach %llu (%s)", what, (unsigned long long)fence_value, hresult_name(hr));
            return 0;
        }
    }
    return 1;
}

static ID3D12Resource *buffer(D3D12_HEAP_TYPE heap, UINT64 size, D3D12_RESOURCE_STATES state) {
    D3D12_HEAP_PROPERTIES hp = {heap, D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_MEMORY_POOL_UNKNOWN, 1, 1};
    D3D12_RESOURCE_DESC rd = {D3D12_RESOURCE_DIMENSION_BUFFER, 0, size, 1, 1, 1, DXGI_FORMAT_UNKNOWN, {1, 0},
                              D3D12_TEXTURE_LAYOUT_ROW_MAJOR, D3D12_RESOURCE_FLAG_NONE};
    ID3D12Resource *r = NULL;
    HRESULT hr = ID3D12Device_CreateCommittedResource(dev, &hp, D3D12_HEAP_FLAG_NONE, &rd, state, NULL,
                                                      &IID_ID3D12Resource, (void **)&r);
    return SUCCEEDED(hr) ? r : NULL;
}

static int setup_pipeline(Serialize serialize) {
    D3D12_ROOT_SIGNATURE_DESC rs = {0, NULL, 0, NULL, D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT};
    ID3DBlob *blob = NULL, *err = NULL;
    HRESULT hr = serialize(&rs, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &err);
    if (FAILED(hr)) {
        FAIL("E-shaders: D3D12SerializeRootSignature %s", hresult_name(hr));
        return 0;
    }
    hr = ID3D12Device_CreateRootSignature(dev, 0, ID3D10Blob_GetBufferPointer(blob), ID3D10Blob_GetBufferSize(blob),
                                          &IID_ID3D12RootSignature, (void **)&root);
    ID3D10Blob_Release(blob);
    if (err)
        ID3D10Blob_Release(err);
    if (FAILED(hr)) {
        FAIL("E-shaders: CreateRootSignature %s", hresult_name(hr));
        return 0;
    }
    dxbc_triangle(vs_blob, &vs_size, ps_blob, &ps_size);
    D3D12_INPUT_ELEMENT_DESC el[2] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 16, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pd;
    memset(&pd, 0, sizeof pd);
    pd.pRootSignature = root;
    pd.VS.pShaderBytecode = vs_blob;
    pd.VS.BytecodeLength = vs_size;
    pd.PS.pShaderBytecode = ps_blob;
    pd.PS.BytecodeLength = ps_size;
    pd.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pd.SampleMask = UINT_MAX;
    pd.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pd.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pd.RasterizerState.DepthClipEnable = TRUE;
    pd.InputLayout.pInputElementDescs = el;
    pd.InputLayout.NumElements = 2;
    pd.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pd.NumRenderTargets = 1;
    pd.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    pd.SampleDesc.Count = 1;
    hr = ID3D12Device_CreateGraphicsPipelineState(dev, &pd, &IID_ID3D12PipelineState, (void **)&pso);
    if (FAILED(hr)) {
        FAIL("E-shaders: CreateGraphicsPipelineState %s", hresult_name(hr));
        return 0;
    }
    // A changed checksum: Windows' runtime refuses the shader (observe).
    uint8_t bad[1024];
    memcpy(bad, ps_blob, ps_size);
    bad[4] ^= 1;
    pd.PS.pShaderBytecode = bad;
    ID3D12PipelineState *p2 = NULL;
    hr = ID3D12Device_CreateGraphicsPipelineState(dev, &pd, &IID_ID3D12PipelineState, (void **)&p2);
    printf("observe E-shaders: a changed checksum gives %s\n", hresult_name(hr));
    if (p2)
        ID3D12PipelineState_Release(p2);
    printf("check E-shaders: root signature, pipeline state from a %u-byte vertex and a %u-byte pixel shader\n",
           vs_size, ps_size);
    return 1;
}

// The triangle's vertices for a w x h target, in an upload buffer.
static int vertices(int w, int h) {
    Vertex v[3];
    for (int i = 0; i < 3; i++) {
        double x, y;
        frame_corner(w, h, i, &x, &y);
        v[i].pos[0] = (float)(2.0 * x / w - 1.0);
        v[i].pos[1] = (float)(1.0 - 2.0 * y / h);
        v[i].pos[2] = 0.5f;
        v[i].pos[3] = 1.0f;
        for (int c = 0; c < 3; c++)
            v[i].color[c] = frame_corner_rgb[i][c];
        v[i].color[3] = 1.0f;
    }
    if (vbuf)
        ID3D12Resource_Release(vbuf);
    vbuf = buffer(D3D12_HEAP_TYPE_UPLOAD, sizeof v, D3D12_RESOURCE_STATE_GENERIC_READ);
    void *p = NULL;
    D3D12_RANGE none = {0, 0};
    if (!vbuf || FAILED(ID3D12Resource_Map(vbuf, 0, &none, &p))) {
        FAIL("E-frame: vertex buffer");
        return 0;
    }
    memcpy(p, v, sizeof v);
    ID3D12Resource_Unmap(vbuf, 0, NULL);
    return 1;
}

static void barrier(ID3D12Resource *r, D3D12_RESOURCE_STATES from, D3D12_RESOURCE_STATES to) {
    D3D12_RESOURCE_BARRIER b;
    memset(&b, 0, sizeof b);
    b.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    b.Transition.pResource = r;
    b.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    b.Transition.StateBefore = from;
    b.Transition.StateAfter = to;
    ID3D12GraphicsCommandList_ResourceBarrier(list, 1, &b);
}

// Record the clear and the draw into `rt` (in RENDER_TARGET state) through
// `rtv`; the list is open.
static void record_draw(D3D12_CPU_DESCRIPTOR_HANDLE rtv, int w, int h) {
    D3D12_VIEWPORT vp = {0, 0, (float)w, (float)h, 0, 1};
    D3D12_RECT sc = {0, 0, w, h};
    D3D12_VERTEX_BUFFER_VIEW vbv = {ID3D12Resource_GetGPUVirtualAddress(vbuf), 3 * sizeof(Vertex), sizeof(Vertex)};
    ID3D12GraphicsCommandList_ClearRenderTargetView(list, rtv, frame_clear, 0, NULL);
    ID3D12GraphicsCommandList_OMSetRenderTargets(list, 1, &rtv, FALSE, NULL);
    ID3D12GraphicsCommandList_SetGraphicsRootSignature(list, root);
    ID3D12GraphicsCommandList_SetPipelineState(list, pso);
    ID3D12GraphicsCommandList_RSSetViewports(list, 1, &vp);
    ID3D12GraphicsCommandList_RSSetScissorRects(list, 1, &sc);
    ID3D12GraphicsCommandList_IASetPrimitiveTopology(list, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ID3D12GraphicsCommandList_IASetVertexBuffers(list, 0, 1, &vbv);
    ID3D12GraphicsCommandList_DrawInstanced(list, 3, 1, 0, 0);
}

// Record the copy of `rt` (w x h, 32-bit, now in COPY_SOURCE) into
// `readback`, whose rows are `pitch` bytes.
static void record_copy(ID3D12Resource *rt, ID3D12Resource *readback, DXGI_FORMAT format, int w, int h, UINT pitch) {
    D3D12_TEXTURE_COPY_LOCATION dst, src;
    memset(&dst, 0, sizeof dst);
    memset(&src, 0, sizeof src);
    dst.pResource = readback;
    dst.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    dst.PlacedFootprint.Footprint.Format = format;
    dst.PlacedFootprint.Footprint.Width = w;
    dst.PlacedFootprint.Footprint.Height = h;
    dst.PlacedFootprint.Footprint.Depth = 1;
    dst.PlacedFootprint.Footprint.RowPitch = pitch;
    src.pResource = rt;
    src.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    src.SubresourceIndex = 0;
    ID3D12GraphicsCommandList_CopyTextureRegion(list, &dst, 0, 0, 0, &src, NULL);
}

// Close the list, run it and wait.
static int submit(const char *what) {
    HRESULT hr = ID3D12GraphicsCommandList_Close(list);
    if (FAILED(hr)) {
        FAIL("%s: Close %s", what, hresult_name(hr));
        return 0;
    }
    ID3D12CommandList *lists[1] = {(ID3D12CommandList *)list};
    ID3D12CommandQueue_ExecuteCommandLists(queue, 1, lists);
    return wait_idle(what);
}

static int reopen(const char *what) {
    HRESULT hr = ID3D12CommandAllocator_Reset(alloc);
    if (SUCCEEDED(hr))
        hr = ID3D12GraphicsCommandList_Reset(list, alloc, NULL);
    if (FAILED(hr)) {
        FAIL("%s: Reset %s", what, hresult_name(hr));
        return 0;
    }
    return 1;
}

// Map the readback buffer and compare.
static void compare(const char *what, ID3D12Resource *readback, int w, int h, UINT pitch, int bgra) {
    void *p = NULL;
    D3D12_RANGE all = {0, (SIZE_T)pitch * h};
    HRESULT hr = ID3D12Resource_Map(readback, 0, &all, &p);
    if (FAILED(hr)) {
        FAIL("%s: Map %s", what, hresult_name(hr));
        return;
    }
    failures += frame_check(what, p, (int)pitch, w, h, 0.5, bgra ? 2 : 0, 1, bgra ? 0 : 2);
    D3D12_RANGE none = {0, 0};
    ID3D12Resource_Unmap(readback, 0, &none);
}

static ID3D12DescriptorHeap *rtv_heap(UINT n) {
    D3D12_DESCRIPTOR_HEAP_DESC hd = {D3D12_DESCRIPTOR_HEAP_TYPE_RTV, n, D3D12_DESCRIPTOR_HEAP_FLAG_NONE, 0};
    ID3D12DescriptorHeap *heap = NULL;
    HRESULT hr = ID3D12Device_CreateDescriptorHeap(dev, &hd, &IID_ID3D12DescriptorHeap, (void **)&heap);
    return SUCCEEDED(hr) ? heap : NULL;
}

static void headless(void) {
    const int w = 64, h = 64;
    const UINT pitch = 256; // w * 4, a multiple of D3D12_TEXTURE_DATA_PITCH_ALIGNMENT
    D3D12_HEAP_PROPERTIES hp = {D3D12_HEAP_TYPE_DEFAULT, D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_MEMORY_POOL_UNKNOWN, 1,
                                1};
    D3D12_RESOURCE_DESC rd = {D3D12_RESOURCE_DIMENSION_TEXTURE2D, 0, w, h, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0},
                              D3D12_TEXTURE_LAYOUT_UNKNOWN, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET};
    D3D12_CLEAR_VALUE cv = {DXGI_FORMAT_R8G8B8A8_UNORM, {{0}}};
    memcpy(cv.Color, frame_clear, sizeof cv.Color);
    ID3D12Resource *rt = NULL;
    HRESULT hr = ID3D12Device_CreateCommittedResource(dev, &hp, D3D12_HEAP_FLAG_NONE, &rd,
                                                      D3D12_RESOURCE_STATE_RENDER_TARGET, &cv, &IID_ID3D12Resource,
                                                      (void **)&rt);
    ID3D12DescriptorHeap *heap = rtv_heap(1);
    ID3D12Resource *readback = buffer(D3D12_HEAP_TYPE_READBACK, (UINT64)pitch * h, D3D12_RESOURCE_STATE_COPY_DEST);
    if (FAILED(hr) || !heap || !readback) {
        FAIL("E-frame: render target %s, heap %d, readback %d", hresult_name(hr), !!heap, !!readback);
        return;
    }
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(heap);
    ID3D12Device_CreateRenderTargetView(dev, rt, NULL, rtv);
    if (vertices(w, h) && reopen("E-frame")) {
        record_draw(rtv, w, h);
        barrier(rt, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
        record_copy(rt, readback, DXGI_FORMAT_R8G8B8A8_UNORM, w, h, pitch);
        if (submit("E-frame"))
            compare("E-frame", readback, w, h, pitch, 0);
    }
    ID3D12Resource_Release(readback);
    ID3D12DescriptorHeap_Release(heap);
    ID3D12Resource_Release(rt);
}

static void windowed(IDXGIFactory2 *factory) {
    const int w = 128, h = 128;
    const UINT pitch = 512;
    HWND hwnd = frame_window(L"m10_d3d12_triangle", w, h);
    if (!hwnd) {
        FAIL("E-window: CreateWindowExW %lu", GetLastError());
        return;
    }
    frame_pump();
    DXGI_SWAP_CHAIN_DESC1 sd;
    memset(&sd, 0, sizeof sd);
    sd.Width = w;
    sd.Height = h;
    sd.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.SampleDesc.Count = 1;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.BufferCount = 2;
    sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    IDXGISwapChain1 *sc1 = NULL;
    IDXGISwapChain3 *sc = NULL;
    HRESULT hr = IDXGIFactory2_CreateSwapChainForHwnd(factory, (IUnknown *)queue, hwnd, &sd, NULL, NULL, &sc1);
    if (SUCCEEDED(hr)) {
        hr = IDXGISwapChain1_QueryInterface(sc1, &IID_IDXGISwapChain3, (void **)&sc);
        IDXGISwapChain1_Release(sc1);
    }
    if (FAILED(hr)) {
        FAIL("E-window: CreateSwapChainForHwnd on the queue %s", hresult_name(hr));
        DestroyWindow(hwnd);
        return;
    }
    ID3D12Resource *back[2] = {NULL, NULL};
    ID3D12DescriptorHeap *heap = rtv_heap(2);
    ID3D12Resource *readback = buffer(D3D12_HEAP_TYPE_READBACK, (UINT64)pitch * h, D3D12_RESOURCE_STATE_COPY_DEST);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv[2];
    UINT inc = ID3D12Device_GetDescriptorHandleIncrementSize(dev, D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
    for (UINT i = 0; i < 2 && heap && SUCCEEDED(hr); i++) {
        hr = IDXGISwapChain3_GetBuffer(sc, i, &IID_ID3D12Resource, (void **)&back[i]);
        if (SUCCEEDED(hr)) {
            rtv[i] = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(heap);
            rtv[i].ptr += (SIZE_T)i * inc;
            ID3D12Device_CreateRenderTargetView(dev, back[i], NULL, rtv[i]);
        }
    }
    if (FAILED(hr) || !heap || !readback) {
        FAIL("E-window: back buffers %s, heap %d, readback %d", hresult_name(hr), !!heap, !!readback);
    } else if (vertices(w, h)) {
        int presented = 0;
        for (int f = 0; f < 5; f++) {
            UINT i = IDXGISwapChain3_GetCurrentBackBufferIndex(sc);
            if (i > 1) {
                FAIL("E-window: back buffer index %u", i);
                break;
            }
            if (!reopen("E-window"))
                break;
            barrier(back[i], D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET);
            record_draw(rtv[i], w, h);
            if (f == 0) {
                barrier(back[i], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE);
                record_copy(back[i], readback, DXGI_FORMAT_R8G8B8A8_UNORM, w, h, pitch);
                barrier(back[i], D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_PRESENT);
            } else {
                barrier(back[i], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT);
            }
            if (!submit("E-window"))
                break;
            if (f == 0)
                compare("E-window", readback, w, h, pitch, 0);
            hr = IDXGISwapChain3_Present(sc, 1, 0);
            if (FAILED(hr)) {
                FAIL("E-window: Present %d %s", f, hresult_name(hr));
                break;
            }
            presented++;
            frame_pump();
        }
        wait_idle("E-window");
        if (presented == 5)
            printf("check E-window: five frames presented\n");
    }
    for (int i = 0; i < 2; i++)
        if (back[i])
            ID3D12Resource_Release(back[i]);
    if (readback)
        ID3D12Resource_Release(readback);
    if (heap)
        ID3D12DescriptorHeap_Release(heap);
    IDXGISwapChain3_Release(sc);
    DestroyWindow(hwnd);
}

int main(int argc, char **argv) {
    int window = argc > 1 && !strcmp(argv[1], "window");
    HMODULE d3d12 = LoadLibraryW(L"d3d12.dll"), dxgi = LoadLibraryW(L"dxgi.dll");
    CreateDevice create_device = d3d12 ? (CreateDevice)(void *)GetProcAddress(d3d12, "D3D12CreateDevice") : NULL;
    Serialize serialize = d3d12 ? (Serialize)(void *)GetProcAddress(d3d12, "D3D12SerializeRootSignature") : NULL;
    CreateFactory create_factory = dxgi ? (CreateFactory)(void *)GetProcAddress(dxgi, "CreateDXGIFactory1") : NULL;
    if (!create_device || !serialize || !create_factory) {
        FAIL("E-load: d3d12.dll or dxgi.dll missing (minwine: run cargo xtask dxvk-stage and vkd3d-stage)");
        return failures;
    }
    printf("check E-load: D3D12CreateDevice, D3D12SerializeRootSignature and CreateDXGIFactory1\n");

    IDXGIFactory4 *factory = NULL;
    HRESULT hr = create_factory(&IID_IDXGIFactory4, (void **)&factory);
    if (FAILED(hr)) {
        FAIL("E-device: CreateDXGIFactory1 (IDXGIFactory4) %s", hresult_name(hr));
        return failures;
    }
    IDXGIAdapter1 *adapter = NULL;
    if (IDXGIFactory4_EnumAdapters1(factory, 0, &adapter) != S_OK) {
        FAIL("E-device: no adapter");
        return failures;
    }
    const char *driver = "the first adapter";
    hr = create_device((IUnknown *)adapter, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&dev);
    if (FAILED(hr)) {
        IDXGIAdapter1_Release(adapter);
        adapter = NULL;
        hr = IDXGIFactory4_EnumWarpAdapter(factory, &IID_IDXGIAdapter1, (void **)&adapter);
        if (SUCCEEDED(hr))
            hr = create_device((IUnknown *)adapter, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&dev);
        driver = "WARP";
    }
    if (FAILED(hr)) {
        FAIL("E-device: D3D12CreateDevice %s", hresult_name(hr));
        return failures;
    }
    DXGI_ADAPTER_DESC1 ad;
    IDXGIAdapter1_GetDesc1(adapter, &ad);
    LUID luid = ID3D12Device_GetAdapterLuid(dev);
    printf("observe E-device: %s, \"%ls\", vendor 0x%04x\n", driver, ad.Description, ad.VendorId);
    if (luid.LowPart != ad.AdapterLuid.LowPart || luid.HighPart != ad.AdapterLuid.HighPart)
        FAIL("E-device: the device's adapter LUID is not the adapter's");
    else
        printf("check E-device: a device at feature level 11_0 on the adapter of its LUID\n");

    D3D12_COMMAND_QUEUE_DESC qd = {D3D12_COMMAND_LIST_TYPE_DIRECT, 0, D3D12_COMMAND_QUEUE_FLAG_NONE, 0};
    hr = ID3D12Device_CreateCommandQueue(dev, &qd, &IID_ID3D12CommandQueue, (void **)&queue);
    if (SUCCEEDED(hr))
        hr = ID3D12Device_CreateCommandAllocator(dev, D3D12_COMMAND_LIST_TYPE_DIRECT, &IID_ID3D12CommandAllocator,
                                                 (void **)&alloc);
    if (SUCCEEDED(hr))
        hr = ID3D12Device_CreateCommandList(dev, 0, D3D12_COMMAND_LIST_TYPE_DIRECT, alloc, NULL,
                                            &IID_ID3D12GraphicsCommandList, (void **)&list);
    if (SUCCEEDED(hr))
        hr = ID3D12GraphicsCommandList_Close(list);
    if (SUCCEEDED(hr))
        hr = ID3D12Device_CreateFence(dev, 0, D3D12_FENCE_FLAG_NONE, &IID_ID3D12Fence, (void **)&fence);
    fence_event = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (FAILED(hr) || !fence_event) {
        FAIL("E-device: queue, allocator, list or fence %s", hresult_name(hr));
        return failures;
    }

    if (setup_pipeline(serialize)) {
        if (window) {
            IDXGIFactory2 *f2 = NULL;
            if (SUCCEEDED(IDXGIFactory4_QueryInterface(factory, &IID_IDXGIFactory2, (void **)&f2))) {
                windowed(f2);
                IDXGIFactory2_Release(f2);
            } else {
                FAIL("E-window: no IDXGIFactory2");
            }
        } else {
            headless();
        }
    }

    if (vbuf)
        ID3D12Resource_Release(vbuf);
    if (pso)
        ID3D12PipelineState_Release(pso);
    if (root)
        ID3D12RootSignature_Release(root);
    ID3D12Fence_Release(fence);
    CloseHandle(fence_event);
    ID3D12GraphicsCommandList_Release(list);
    ID3D12CommandAllocator_Release(alloc);
    ID3D12CommandQueue_Release(queue);
    ID3D12Device_Release(dev);
    IDXGIAdapter1_Release(adapter);
    IDXGIFactory4_Release(factory);
    printf("%d failure(s)\n", failures);
    return failures;
}
