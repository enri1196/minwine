// level: crt
// link: user32 gdi32
//
// M10, D1090: a Direct3D program that presents at a sync interval of 1 goes on
// while its window is hidden or covered (m10_hidden.h has the checks), and can
// release everything and end while it is hidden. Argument "d3d11" or "d3d12": a
// flip-model swap chain of DXVK's DXGI on that API's device or queue. Nothing
// is drawn into it.
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure count
// as the exit code. "observe" lines are numbers. It needs a Wayland display.
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <string.h>
#include <windows.h>
#include <d3d11.h>
#include <d3d12.h>
#include <dxgi1_4.h>

#include "m10_hidden.h"
#include "statusname.h"

typedef HRESULT(WINAPI *CreateFactory)(REFIID, void **);
typedef HRESULT(WINAPI *CreateDevice12)(IUnknown *, D3D_FEATURE_LEVEL, REFIID, void **);

static IDXGISwapChain1 *swapchain;

static int present(void) {
    static HRESULT last;
    HRESULT hr = IDXGISwapChain1_Present(swapchain, 1, 0);
    if (hr != last)
        printf("observe Present gives %s\n", hresult_name(hr));
    last = hr;
    return SUCCEEDED(hr);
}

static int ok(const char *what, HRESULT hr) {
    if (FAILED(hr)) {
        printf("FAIL %s: %s\n", what, hresult_name(hr));
        fails++;
    }
    return SUCCEEDED(hr);
}

int main(int argc, char **argv) {
    int twelve = argc > 1 && strcmp(argv[1], "d3d12") == 0;
    make_window("m10_present_hidden");
    CreateFactory create_factory =
        (CreateFactory)(void *)GetProcAddress(LoadLibraryA("dxgi.dll"), "CreateDXGIFactory1");
    HMODULE dll = LoadLibraryA(twelve ? "d3d12.dll" : "d3d11.dll");
    void *create = (void *)GetProcAddress(dll, twelve ? "D3D12CreateDevice" : "D3D11CreateDevice");
    check("dxgi.dll and the Direct3D DLL load", create_factory != NULL && create != NULL);
    if (fails)
        return fails;

    IDXGIFactory2 *factory = NULL;
    IUnknown *device = NULL, *presenter = NULL;
    ok("CreateDXGIFactory1", create_factory(&IID_IDXGIFactory2, (void **)&factory));
    if (twelve) {
        ID3D12Device *d = NULL;
        ID3D12CommandQueue *queue = NULL;
        D3D12_COMMAND_QUEUE_DESC desc = {0};
        HRESULT hr = ((CreateDevice12)create)(NULL, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&d);
        if (ok("D3D12CreateDevice", hr)) {
            hr = ID3D12Device_CreateCommandQueue(d, &desc, &IID_ID3D12CommandQueue, (void **)&queue);
            ok("CreateCommandQueue", hr);
        }
        device = (IUnknown *)d;
        presenter = (IUnknown *)queue;
    } else {
        ID3D11Device *d = NULL;
        ok("D3D11CreateDevice", ((PFN_D3D11_CREATE_DEVICE)create)(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
                                                                  D3D11_SDK_VERSION, &d, NULL, NULL));
        device = presenter = (IUnknown *)d;
        if (d)
            IUnknown_AddRef(presenter);
    }
    if (fails)
        return fails;
    DXGI_SWAP_CHAIN_DESC1 desc = {0};
    desc.Width = 320;
    desc.Height = 240;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 3;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    if (!ok("CreateSwapChainForHwnd",
            IDXGIFactory2_CreateSwapChainForHwnd(factory, presenter, window, &desc, NULL, NULL, &swapchain)))
        return fails;

    phases("m10_present_hidden");

    IDXGISwapChain1_Release(swapchain);
    IUnknown_Release(presenter);
    IUnknown_Release(device);
    IDXGIFactory2_Release(factory);
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
