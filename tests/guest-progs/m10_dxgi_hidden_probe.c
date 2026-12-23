// level: crt
// cflags: -fms-extensions
// link: user32 gdi32
//
// M10 native observation (docs/zink-plan.md, slice 7; D1090): what
// IDXGISwapChain::Present answers, and how long it waits, while the window is
// not to be seen. One process per swap chain:
//
//   flip_discard.1, flip_sequential.1, discard.1, sequential.1   Direct3D 11 at
//                    a sync interval of 1, by swap effect (the last two copy)
//   flip_discard.0   the same at 0
//   d3d12.1          Direct3D 12, flip-discard at 1
//
// The device is WARP; where there is none (minwine) the default one, and
// `device` says which. For 0.7 s each: the window never shown yet, shown,
// hidden, shown again, covered by an opaque topmost window of the screen's
// size, uncovered, minimized, restored, and moved off the screen. Each line has
// the number of presents, their mean and longest time, the count of each
// HRESULT, the WM_TIMER messages of a 10 ms timer, and what DXGI_PRESENT_TEST
// answers at the end.
//
// Observation only (m10_probe.h).
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <string.h>
#include <windows.h>
#include <d3d11.h>
#include <d3d12.h>
#include <dxgi1_4.h>

#include "m10_probe.h"

typedef HRESULT(WINAPI *CreateFactory)(REFIID, void **);

static IDXGISwapChain1 *swapchain;
static HWND window;
static UINT interval;
static int timers;

static const char *name_of(HRESULT hr) {
    return hr == DXGI_STATUS_OCCLUDED ? "DXGI_STATUS_OCCLUDED" : hresult_name(hr);
}

static double now(void) {
    LARGE_INTEGER t, f;
    QueryPerformanceCounter(&t);
    QueryPerformanceFrequency(&f);
    return t.QuadPart * 1000.0 / f.QuadPart;
}

static void pump(void) {
    MSG m;
    while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) {
        timers += m.message == WM_TIMER;
        DispatchMessageA(&m);
    }
}

static void settle(double ms) {
    for (double start = now(); now() - start < ms; Sleep(1))
        pump();
}

static void phase(const char *what) {
    struct {
        HRESULT hr;
        int n;
    } seen[6] = {{0}};
    int n = 0, kinds = 0;
    double longest = 0, waited = 0, start = now();
    settle(100);
    timers = 0;
    for (start = now(); now() - start < 700; n++) {
        pump();
        double t = now();
        HRESULT hr = IDXGISwapChain1_Present(swapchain, interval, 0);
        t = now() - t;
        waited += t;
        longest = t > longest ? t : longest;
        int k = 0;
        while (k < kinds && seen[k].hr != hr)
            k++;
        if (k == kinds && kinds < 6)
            seen[kinds++].hr = hr;
        if (k < kinds)
            seen[k].n++;
    }
    double took = now() - start;
    char results[256] = "";
    for (int k = 0; k < kinds; k++)
        snprintf(results + strlen(results), sizeof results - strlen(results), " %s*%d", name_of(seen[k].hr), seen[k].n);
    HRESULT test = IDXGISwapChain1_Present(swapchain, 0, DXGI_PRESENT_TEST);
    SAY("%s: %d presents in %.0f ms, mean %.1f ms, longest %.0f ms,%s, %d timers, test %s", what, n, took, waited / n,
        longest, results, timers, name_of(test));
}

static int ok(const char *what, HRESULT hr) {
    SAY("%s: %s", what, name_of(hr));
    return SUCCEEDED(hr);
}

/// What the swap chain is made on: the Direct3D 11 device or 12's queue.
static IUnknown *presenter(int twelve, IDXGIFactory2 *factory) {
    if (twelve) {
        PFN_D3D12_CREATE_DEVICE create =
            (PFN_D3D12_CREATE_DEVICE)(void *)GetProcAddress(LoadLibraryA("d3d12.dll"), "D3D12CreateDevice");
        IDXGIFactory4 *four = NULL;
        IUnknown *warp = NULL;
        ID3D12Device *d = NULL;
        ID3D12CommandQueue *queue = NULL;
        D3D12_COMMAND_QUEUE_DESC desc = {0};
        if (SUCCEEDED(IDXGIFactory2_QueryInterface(factory, &IID_IDXGIFactory4, (void **)&four)))
            IDXGIFactory4_EnumWarpAdapter(four, &IID_IUnknown, (void **)&warp);
        if (warp && create && SUCCEEDED(create(warp, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&d)))
            SAY("device: WARP");
        else if (create &&
                 ok("D3D12CreateDevice", create(NULL, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&d)))
            SAY("device: the default");
        if (d)
            ok("CreateCommandQueue",
               ID3D12Device_CreateCommandQueue(d, &desc, &IID_ID3D12CommandQueue, (void **)&queue));
        return (IUnknown *)queue;
    }
    PFN_D3D11_CREATE_DEVICE create =
        (PFN_D3D11_CREATE_DEVICE)(void *)GetProcAddress(LoadLibraryA("d3d11.dll"), "D3D11CreateDevice");
    ID3D11Device *d = NULL;
    if (!create)
        return NULL;
    if (SUCCEEDED(create(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &d, NULL, NULL)))
        SAY("device: WARP");
    else if (ok("D3D11CreateDevice",
                create(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &d, NULL, NULL)))
        SAY("device: the default");
    return (IUnknown *)d;
}

static void run(DXGI_SWAP_EFFECT effect, int twelve) {
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = DefWindowProcA;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "m10_dxgi_hidden";
    RegisterClassA(&wc);
    window = CreateWindowExA(0, "m10_dxgi_hidden", "m10", WS_OVERLAPPEDWINDOW, 40, 40, 360, 280, NULL, NULL,
                             wc.hInstance, NULL);
    CreateFactory create_factory =
        (CreateFactory)(void *)GetProcAddress(LoadLibraryA("dxgi.dll"), "CreateDXGIFactory1");
    IDXGIFactory2 *factory = NULL;
    if (!create_factory || !ok("CreateDXGIFactory1", create_factory(&IID_IDXGIFactory2, (void **)&factory)))
        return;
    IUnknown *on = presenter(twelve, factory);
    if (!on)
        return;
    int flips = effect == DXGI_SWAP_EFFECT_FLIP_DISCARD || effect == DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
    DXGI_SWAP_CHAIN_DESC1 desc = {0};
    desc.Width = 320;
    desc.Height = 240;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = flips ? 3 : 1;
    desc.SwapEffect = effect;
    if (!ok("CreateSwapChainForHwnd",
            IDXGIFactory2_CreateSwapChainForHwnd(factory, on, window, &desc, NULL, NULL, &swapchain)))
        return;
    SetTimer(window, 1, 10, NULL);

    phase("never_shown");
    ShowWindow(window, SW_SHOWNOACTIVATE);
    phase("shown");
    ShowWindow(window, SW_HIDE);
    phase("hidden");
    ShowWindow(window, SW_SHOWNOACTIVATE);
    phase("shown_again");
    HWND cover = CreateWindowExA(WS_EX_TOPMOST, "STATIC", "cover", WS_POPUP | WS_VISIBLE, 0, 0,
                                 GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), NULL, NULL, NULL, NULL);
    UpdateWindow(cover);
    phase("covered");
    DestroyWindow(cover);
    phase("uncovered");
    ShowWindow(window, SW_MINIMIZE);
    SAY("iconic: %d", IsIconic(window));
    phase("minimized");
    ShowWindow(window, SW_RESTORE);
    phase("restored");
    SetWindowPos(window, NULL, -5000, -5000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    phase("off_the_screen");
    DestroyWindow(window);
    phase("destroyed");
}

static const struct {
    const char *name;
    DXGI_SWAP_EFFECT effect;
    UINT interval;
    int twelve;
} groups[] = {
    {"flip_discard.1", DXGI_SWAP_EFFECT_FLIP_DISCARD, 1, 0},
    {"flip_sequential.1", DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, 1, 0},
    {"discard.1", DXGI_SWAP_EFFECT_DISCARD, 1, 0},
    {"sequential.1", DXGI_SWAP_EFFECT_SEQUENTIAL, 1, 0},
    {"flip_discard.0", DXGI_SWAP_EFFECT_FLIP_DISCARD, 0, 0},
    {"d3d12.1", DXGI_SWAP_EFFECT_FLIP_DISCARD, 1, 1},
};

int main(int argc, char **argv) {
    char self[MAX_PATH], label[64];
    setvbuf(stdout, NULL, _IONBF, 0);
    GetModuleFileNameA(NULL, self, sizeof self);
    for (unsigned i = 0; i < sizeof groups / sizeof groups[0]; i++) {
        if (argc > 1 && strcmp(argv[1], groups[i].name) == 0) {
            snprintf(prefix_, sizeof prefix_, "%s", groups[i].name);
            interval = groups[i].interval;
            run(groups[i].effect, groups[i].twelve);
            return 0;
        }
        if (argc > 1)
            continue;
        snprintf(label, sizeof label, "%s.end", groups[i].name);
        child(self, groups[i].name, NULL, label);
    }
    return 0;
}
