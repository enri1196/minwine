// level: crt
// link: user32 gdi32
//
// M11, D1205: a program that sets a smaller display mode than the desktop's,
// with a Direct3D 9 fullscreen device and by itself. What it sees is the
// mode: its window, the metrics, the back buffer, and the Vulkan surface
// under the window (`currentExtent` is the client's size on Windows, the
// Vulkan specification's "Win32 Platform"). The compositor shows the picture
// scaled to the output, which the program cannot see: `hold` keeps every
// state on the screen for a picture of it.
//
//   check desktop     a window of 320 x 240 in the desktop's mode
//   check device WxH  CreateDevice, then Reset, in a mode of that size, and
//                     in the desktop's own mode
//   check windowed    Reset to a window: the desktop's mode is back
//   check alone WxH   ChangeDisplaySettings and a window, without a device,
//                     the window made before the mode was set
//   check back        the desktop's mode again, the window 320 x 240
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. Needs DXVK's d3d9.dll (`cargo xtask dxvk-stage`), a
// Wayland display larger than the modes and a Vulkan driver that presents
// there. `hold <ms>`: each state stays, a red box at its top left and a blue
// one at its bottom right, and the pointer's place is printed at its end.
#define COBJMACROS
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#include <d3d9.h>

// The part of Vulkan used here, written from the specification.
typedef uintptr_t VkDispatchable;
typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    const void *pApplicationInfo;
    uint32_t enabledLayerCount;
    const char *const *ppEnabledLayerNames;
    uint32_t enabledExtensionCount;
    const char *const *ppEnabledExtensionNames;
} VkInstanceCreateInfo;
typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    HINSTANCE hinstance;
    HWND hwnd;
} VkWin32SurfaceCreateInfoKHR;
typedef struct {
    uint32_t minImageCount, maxImageCount;
    uint32_t current[2], min[2], max[2];
    uint32_t rest[5];
} VkSurfaceCapabilitiesKHR;

static int failures;
static DWORD hold;
static HWND window;
static int desktop_w, desktop_h;
static VkDispatchable instance, physical;
static int(__stdcall *create_surface)(VkDispatchable, const void *, const void *, uint64_t *);
static void(__stdcall *destroy_surface)(VkDispatchable, uint64_t, const void *);
static int(__stdcall *surface_capabilities)(VkDispatchable, uint64_t, VkSurfaceCapabilitiesKHR *);

static void fail(const char *state, const char *what, long got, long want) {
    printf("FAIL %s: %s is %ld, not %ld\n", state, what, got, want);
    failures++;
}

static void same(const char *state, const char *what, long got, long want) {
    if (got != want)
        fail(state, what, got, want);
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(h, &ps);
        RECT rc;
        GetClientRect(h, &rc);
        HBRUSH green = CreateSolidBrush(RGB(0, 192, 0)), red = CreateSolidBrush(RGB(255, 0, 0)),
               blue = CreateSolidBrush(RGB(0, 0, 255));
        RECT at = {0, 0, rc.right / 8, rc.bottom / 8}, to = {rc.right - rc.right / 8, rc.bottom - rc.bottom / 8,
                                                              rc.right, rc.bottom};
        FillRect(dc, &rc, green);
        FillRect(dc, &at, red);
        FillRect(dc, &to, blue);
        DeleteObject(green);
        DeleteObject(red);
        DeleteObject(blue);
        EndPaint(h, &ps);
        return 0;
    }
    return DefWindowProcA(h, m, w, l);
}

static void pump(void) {
    MSG m;
    while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) {
        TranslateMessage(&m);
        DispatchMessageA(&m);
    }
}

static int load_vulkan(void) {
    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    void *(__stdcall *proc_of)(VkDispatchable, const char *) =
        dll ? (void *)GetProcAddress(dll, "vkGetInstanceProcAddr") : NULL;
    if (!proc_of)
        return 0;
    static const char *const names[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    VkInstanceCreateInfo info = {1, NULL, 0, NULL, 0, NULL, 2, names};
    int(__stdcall *create)(const void *, const void *, VkDispatchable *) = proc_of(0, "vkCreateInstance");
    if (!create || create(&info, NULL, &instance))
        return 0;
    int(__stdcall *devices)(VkDispatchable, uint32_t *, VkDispatchable *) =
        proc_of(instance, "vkEnumeratePhysicalDevices");
    uint32_t n = 1;
    devices(instance, &n, &physical);
    create_surface = proc_of(instance, "vkCreateWin32SurfaceKHR");
    destroy_surface = proc_of(instance, "vkDestroySurfaceKHR");
    surface_capabilities = proc_of(instance, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    return physical && create_surface && destroy_surface && surface_capabilities;
}

// The window's client, the screen and the surface under the window. A size
// the compositor has to answer first may take a moment.
static void sizes(const char *state, int w, int h, int screen_w, int screen_h) {
    RECT rc;
    GetClientRect(window, &rc);
    same(state, "the client's width", rc.right, w);
    same(state, "the client's height", rc.bottom, h);
    same(state, "SM_CXSCREEN", GetSystemMetrics(SM_CXSCREEN), screen_w);
    same(state, "SM_CYSCREEN", GetSystemMetrics(SM_CYSCREEN), screen_h);
    VkWin32SurfaceCreateInfoKHR info = {1000009000, NULL, 0, GetModuleHandleA(NULL), window};
    uint64_t surface = 0;
    int r = create_surface(instance, &info, NULL, &surface);
    if (r) {
        fail(state, "vkCreateWin32SurfaceKHR", r, 0);
        return;
    }
    VkSurfaceCapabilitiesKHR caps = {0};
    for (int i = 0; i < 100; i++) {
        r = surface_capabilities(physical, surface, &caps);
        if (!r && (int)caps.current[0] == w && (int)caps.current[1] == h)
            break;
        pump();
        Sleep(20);
    }
    same(state, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR", r, 0);
    same(state, "currentExtent.width", caps.current[0], w);
    same(state, "currentExtent.height", caps.current[1], h);
    destroy_surface(instance, surface, NULL);
}

static void report(const char *state) {
    if (hold) {
        POINT p = {-1, -1};
        GetCursorPos(&p);
        printf("pointer in %s: %ld,%ld\n", state, p.x, p.y);
    }
    printf("check %s\n", state);
    fflush(stdout);
}

// GDI's window on the screen for a while.
static void show(const char *state) {
    InvalidateRect(window, NULL, TRUE);
    DWORD start = GetTickCount();
    do {
        pump();
        Sleep(10);
    } while (GetTickCount() - start < hold);
    report(state);
}

static void draw(const char *state, IDirect3DDevice9 *dev, int w, int h) {
    DWORD start = GetTickCount();
    for (int i = 0; i < 5 || GetTickCount() - start < hold; i++) {
        pump();
        D3DRECT at = {0, 0, w / 8, h / 8}, to = {w - w / 8, h - h / 8, w, h};
        IDirect3DDevice9_Clear(dev, 0, NULL, D3DCLEAR_TARGET, D3DCOLOR_XRGB(0, 192, 0), 1.0f, 0);
        IDirect3DDevice9_Clear(dev, 1, &at, D3DCLEAR_TARGET, D3DCOLOR_XRGB(255, 0, 0), 1.0f, 0);
        IDirect3DDevice9_Clear(dev, 1, &to, D3DCLEAR_TARGET, D3DCOLOR_XRGB(0, 0, 255), 1.0f, 0);
        HRESULT hr = IDirect3DDevice9_Present(dev, NULL, NULL, NULL, NULL);
        if (FAILED(hr)) {
            fail(state, "Present", hr, 0);
            return;
        }
    }
}

static int has_mode(int w, int h) {
    DEVMODEA dm = {.dmSize = sizeof dm};
    for (DWORD i = 0; EnumDisplaySettingsA(NULL, i, &dm); i++)
        if ((int)dm.dmPelsWidth == w && (int)dm.dmPelsHeight == h)
            return (w < desktop_w && h <= desktop_h) || (w == desktop_w && h < desktop_h);
    return 0;
}

static const int modes[][2] = {{1280, 720}, {800, 600}, {1366, 768}};

static void device(void) {
    HMODULE dll = LoadLibraryA("d3d9.dll");
    IDirect3D9 *(__stdcall *create)(UINT) = dll ? (void *)GetProcAddress(dll, "Direct3DCreate9") : NULL;
    IDirect3D9 *d3d = create ? create(D3D_SDK_VERSION) : NULL;
    if (!d3d) {
        printf("FAIL Direct3DCreate9 (minwine: run cargo xtask dxvk-stage)\n");
        failures++;
        return;
    }
    IDirect3DDevice9 *dev = NULL;
    D3DPRESENT_PARAMETERS pp;
    char state[40];
    const unsigned count = sizeof modes / sizeof modes[0];
    for (unsigned i = 0; i <= count + 1; i++) {
        // The smaller modes, the desktop's own, a window.
        int fullscreen = i <= count;
        int w = fullscreen ? (i < count ? modes[i][0] : desktop_w) : 320;
        int h = fullscreen ? (i < count ? modes[i][1] : desktop_h) : 240;
        if (i < count && !has_mode(w, h)) {
            printf("no mode of %d x %d below the desktop's\n", w, h);
            continue;
        }
        if (i < count)
            snprintf(state, sizeof state, "device %dx%d", w, h);
        else if (fullscreen)
            strcpy(state, "device in the desktop's mode");
        else
            strcpy(state, "windowed");
        memset(&pp, 0, sizeof pp);
        pp.BackBufferWidth = w;
        pp.BackBufferHeight = h;
        pp.BackBufferFormat = D3DFMT_X8R8G8B8;
        pp.BackBufferCount = 1;
        pp.SwapEffect = D3DSWAPEFFECT_DISCARD;
        pp.hDeviceWindow = window;
        pp.Windowed = !fullscreen;
        pp.PresentationInterval = D3DPRESENT_INTERVAL_ONE;
        HRESULT hr = dev ? IDirect3DDevice9_Reset(dev, &pp)
                         : IDirect3D9_CreateDevice(d3d, 0, D3DDEVTYPE_HAL, window, D3DCREATE_HARDWARE_VERTEXPROCESSING,
                                                   &pp, &dev);
        if (FAILED(hr)) {
            fail(state, dev ? "Reset" : "CreateDevice", hr, 0);
            break;
        }
        // As games do after a Reset to a window.
        if (!fullscreen)
            SetWindowPos(window, HWND_NOTOPMOST, 40, 40, w, h, SWP_SHOWWINDOW | SWP_FRAMECHANGED);
        draw(state, dev, w, h);
        D3DDISPLAYMODE mode = {0};
        IDirect3DDevice9_GetDisplayMode(dev, 0, &mode);
        same(state, "GetDisplayMode's width", mode.Width, fullscreen ? w : desktop_w);
        same(state, "GetDisplayMode's height", mode.Height, fullscreen ? h : desktop_h);
        IDirect3DSurface9 *back = NULL;
        D3DSURFACE_DESC desc = {0};
        if (SUCCEEDED(IDirect3DDevice9_GetBackBuffer(dev, 0, 0, D3DBACKBUFFER_TYPE_MONO, &back))) {
            IDirect3DSurface9_GetDesc(back, &desc);
            IDirect3DSurface9_Release(back);
        }
        same(state, "the back buffer's width", desc.Width, w);
        same(state, "the back buffer's height", desc.Height, h);
        sizes(state, w, h, fullscreen ? w : desktop_w, fullscreen ? h : desktop_h);
        report(state);
    }
    if (dev)
        IDirect3DDevice9_Release(dev);
    IDirect3D9_Release(d3d);
}

static void alone(void) {
    char state[40];
    for (unsigned i = 0; i < sizeof modes / sizeof modes[0]; i++) {
        int w = modes[i][0], h = modes[i][1];
        if (!has_mode(w, h))
            continue;
        snprintf(state, sizeof state, "alone %dx%d", w, h);
        SetWindowPos(window, HWND_TOP, 0, 0, w, h, SWP_SHOWWINDOW);
        pump();
        DEVMODEA dm = {.dmSize = sizeof dm, .dmFields = DM_PELSWIDTH | DM_PELSHEIGHT};
        dm.dmPelsWidth = w;
        dm.dmPelsHeight = h;
        same(state, "ChangeDisplaySettings", ChangeDisplaySettingsA(&dm, CDS_FULLSCREEN), DISP_CHANGE_SUCCESSFUL);
        show(state);
        sizes(state, w, h, w, h);
    }
    same("back", "ChangeDisplaySettings", ChangeDisplaySettingsA(NULL, 0), DISP_CHANGE_SUCCESSFUL);
    SetWindowPos(window, HWND_TOP, 40, 40, 320, 240, SWP_SHOWWINDOW);
    show("back");
    sizes("back", 320, 240, desktop_w, desktop_h);
}

int main(int argc, char **argv) {
    if (argc > 2 && !strcmp(argv[1], "hold"))
        hold = strtoul(argv[2], NULL, 10);
    WNDCLASSA wc = {.lpfnWndProc = proc, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "m11_d3d9_fullscreen"};
    RegisterClassA(&wc);
    desktop_w = GetSystemMetrics(SM_CXSCREEN);
    desktop_h = GetSystemMetrics(SM_CYSCREEN);
    window = CreateWindowExA(0, wc.lpszClassName, "m11_d3d9_fullscreen", WS_POPUP | WS_VISIBLE, 40, 40, 320, 240, NULL,
                             NULL, wc.hInstance, NULL);
    if (!window || !load_vulkan()) {
        printf("FAIL no window or no Vulkan\n");
        return 1;
    }
    show("desktop");
    sizes("desktop", 320, 240, desktop_w, desktop_h);
    device();
    alone();
    DestroyWindow(window);
    printf("%d failure(s)\n", failures);
    return failures;
}
