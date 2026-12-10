// level: crt
// link: user32
//
// M10 slice 4 (D762): a triangle drawn with Direct3D 9's fixed-function
// pipeline on a window (pre-transformed XYZRHW | DIFFUSE vertices, so no
// shader), read back with GetRenderTargetData and compared with the frame
// it should be (m10_frame.h, Direct3D 9's integer pixel centres). minwine's
// d3d9.dll is DXVK 3.2.1's (`cargo xtask dxvk-stage`), loaded at run time.
//
//   check N-load     d3d9.dll loads and exports Direct3DCreate9
//   check N-adapter  at least one adapter (DXVK makes one per display device
//                    attached to the desktop, through EnumDisplayDevicesA);
//                    its identifier and display mode
//   check N-device   CreateDevice, windowed, HAL, on a 128 x 128 window
//   check N-frame    Clear, the triangle with DrawPrimitiveUP, then
//                    GetRenderTargetData into a system-memory surface: every
//                    pixel off the triangle's edges is the expected colour
//                    within 3 of 255
//   check N-present  five frames presented
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code; "observe" lines print what depends on the driver.
#define COBJMACROS
#define INITGUID
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <d3d9.h>

#include "m10_frame.h"

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

typedef IDirect3D9 *(WINAPI *Create9)(UINT);

typedef struct {
    float x, y, z, rhw;
    DWORD color;
} Vertex;

static D3DCOLOR color_of(const float rgb[3]) {
    return D3DCOLOR_ARGB(255, frame_byte(rgb[0]), frame_byte(rgb[1]), frame_byte(rgb[2]));
}

static int draw(IDirect3DDevice9 *dev, int w, int h) {
    Vertex v[3];
    for (int i = 0; i < 3; i++) {
        double x, y;
        frame_corner(w, h, i, &x, &y);
        v[i].x = (float)x;
        v[i].y = (float)y;
        v[i].z = 0.5f;
        v[i].rhw = 1.0f;
        v[i].color = color_of(frame_corner_rgb[i]);
    }
    HRESULT hr = IDirect3DDevice9_Clear(dev, 0, NULL, D3DCLEAR_TARGET, color_of(frame_clear), 1.0f, 0);
    if (SUCCEEDED(hr))
        hr = IDirect3DDevice9_BeginScene(dev);
    if (SUCCEEDED(hr)) {
        IDirect3DDevice9_SetRenderState(dev, D3DRS_LIGHTING, FALSE);
        IDirect3DDevice9_SetRenderState(dev, D3DRS_CULLMODE, D3DCULL_NONE);
        IDirect3DDevice9_SetRenderState(dev, D3DRS_ZENABLE, D3DZB_FALSE);
        IDirect3DDevice9_SetFVF(dev, D3DFVF_XYZRHW | D3DFVF_DIFFUSE);
        hr = IDirect3DDevice9_DrawPrimitiveUP(dev, D3DPT_TRIANGLELIST, 1, v, sizeof(Vertex));
        HRESULT end = IDirect3DDevice9_EndScene(dev);
        if (SUCCEEDED(hr))
            hr = end;
    }
    if (FAILED(hr)) {
        FAIL("N-frame: drawing 0x%08lx", hr);
        return 0;
    }
    return 1;
}

static void read_back(IDirect3DDevice9 *dev, int w, int h) {
    IDirect3DSurface9 *rt = NULL, *sys = NULL;
    HRESULT hr = IDirect3DDevice9_GetRenderTarget(dev, 0, &rt);
    if (SUCCEEDED(hr))
        hr = IDirect3DDevice9_CreateOffscreenPlainSurface(dev, w, h, D3DFMT_X8R8G8B8, D3DPOOL_SYSTEMMEM, &sys, NULL);
    if (SUCCEEDED(hr))
        hr = IDirect3DDevice9_GetRenderTargetData(dev, rt, sys);
    D3DLOCKED_RECT lr;
    if (SUCCEEDED(hr))
        hr = IDirect3DSurface9_LockRect(sys, &lr, NULL, D3DLOCK_READONLY);
    if (FAILED(hr)) {
        FAIL("N-frame: reading the render target 0x%08lx", hr);
    } else {
        // X8R8G8B8 in memory: blue, green, red, unused.
        failures += frame_check("N-frame", lr.pBits, lr.Pitch, w, h, 0.0, 2, 1, 0);
        IDirect3DSurface9_UnlockRect(sys);
    }
    if (sys)
        IDirect3DSurface9_Release(sys);
    if (rt)
        IDirect3DSurface9_Release(rt);
}

int main(void) {
    HMODULE d3d9 = LoadLibraryW(L"d3d9.dll");
    Create9 create = d3d9 ? (Create9)(void *)GetProcAddress(d3d9, "Direct3DCreate9") : NULL;
    if (!create) {
        FAIL("N-load: d3d9.dll missing (minwine: run cargo xtask dxvk-stage)");
        return failures;
    }
    printf("check N-load: Direct3DCreate9\n");
    IDirect3D9 *d3d = create(D3D_SDK_VERSION);
    if (!d3d) {
        FAIL("N-adapter: Direct3DCreate9 returned NULL");
        return failures;
    }
    UINT adapters = IDirect3D9_GetAdapterCount(d3d);
    D3DADAPTER_IDENTIFIER9 id;
    D3DDISPLAYMODE mode;
    if (!adapters || FAILED(IDirect3D9_GetAdapterIdentifier(d3d, 0, 0, &id)) ||
        FAILED(IDirect3D9_GetAdapterDisplayMode(d3d, 0, &mode))) {
        FAIL("N-adapter: %u adapters, no identifier or mode for the first", adapters);
        IDirect3D9_Release(d3d);
        return failures;
    }
    printf("observe N-adapter: %u adapter(s); \"%s\" on %s, vendor 0x%04lx, %ux%u format %u\n", adapters,
           id.Description, id.DeviceName, id.VendorId, mode.Width, mode.Height, mode.Format);
    printf("check N-adapter: an adapter, its identifier and display mode\n");

    const int w = 128, h = 128;
    HWND hwnd = frame_window(L"m10_d3d9_triangle", w, h);
    if (!hwnd) {
        FAIL("N-device: CreateWindowExW %lu", GetLastError());
        IDirect3D9_Release(d3d);
        return failures;
    }
    frame_pump();
    D3DPRESENT_PARAMETERS pp = {0};
    pp.BackBufferWidth = w;
    pp.BackBufferHeight = h;
    pp.BackBufferFormat = D3DFMT_X8R8G8B8;
    pp.BackBufferCount = 1;
    pp.SwapEffect = D3DSWAPEFFECT_DISCARD;
    pp.hDeviceWindow = hwnd;
    pp.Windowed = TRUE;
    pp.PresentationInterval = D3DPRESENT_INTERVAL_ONE;
    IDirect3DDevice9 *dev = NULL;
    HRESULT hr = IDirect3D9_CreateDevice(d3d, D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, hwnd,
                                         D3DCREATE_SOFTWARE_VERTEXPROCESSING, &pp, &dev);
    if (FAILED(hr)) {
        FAIL("N-device: CreateDevice 0x%08lx", hr);
    } else {
        printf("check N-device: a windowed HAL device\n");
        if (draw(dev, w, h)) {
            read_back(dev, w, h);
            int presented = 0;
            for (int i = 0; i < 5; i++) {
                if (i && !draw(dev, w, h))
                    break;
                hr = IDirect3DDevice9_Present(dev, NULL, NULL, NULL, NULL);
                if (FAILED(hr)) {
                    FAIL("N-present: Present %d 0x%08lx", i, hr);
                    break;
                }
                presented++;
                frame_pump();
            }
            if (presented == 5)
                printf("check N-present: five frames presented\n");
        }
        IDirect3DDevice9_Release(dev);
    }
    DestroyWindow(hwnd);
    IDirect3D9_Release(d3d);
    printf("%d failure(s)\n", failures);
    return failures;
}
