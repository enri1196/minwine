// level: crt
// link: user32 gdi32
//
// M10, D1101: a window's client is as big as its surface once it is shown,
// also when the compositor gives it another size than the program asked, as a
// tiling one does. The steps are those of a game that found the fault: a
// window that is made to look at the driver and destroyed unshown, then the
// game's own, made hidden, worked on, and shown with SW_SHOWNORMAL.
//
//   check S-shown    GetClientRect is the Vulkan surface's currentExtent
//                    ("Win32 Platform" in the specification) and the size of
//                    the last WM_SIZE
//   check S-later    the same after each change the compositor makes while
//                    the program runs: with `m10_shown_size <seconds>` it goes
//                    on looking for that long
//
// The two sizes may differ while a change is under way, so the program waits
// for them to agree. Self-checking (D49). Under a compositor that floats its
// windows the sizes agree without D1101: the case is to be run in a tiling
// one (sway) as well. Without a Vulkan driver that presents it prints so and
// checks WM_SIZE alone.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

typedef void (*Proc)(void);
typedef Proc (*GetProc)(uint64_t, const char *);
typedef struct {
    uint32_t type;
    const void *next;
    uint32_t flags;
    const void *app;
    uint32_t layer_count;
    const char *const *layers;
    uint32_t extension_count;
    const char *const *extensions;
} InstanceInfo; // VkInstanceCreateInfo
typedef struct {
    uint32_t type;
    const void *next;
    uint32_t flags;
    HINSTANCE instance;
    HWND window;
} SurfaceInfo; // VkWin32SurfaceCreateInfoKHR
typedef struct {
    uint32_t min_images, max_images;
    uint32_t width, height; // currentExtent
    uint32_t rest[9];
} Caps; // VkSurfaceCapabilitiesKHR

static int fails;
static int last_w = -1, last_h = -1;
static uint64_t physical, surface;
static int (*surface_caps)(uint64_t, uint64_t, Caps *);

static LRESULT CALLBACK window_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_SIZE) {
        last_w = LOWORD(lp);
        last_h = HIWORD(lp);
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static void pump(DWORD ms) {
    DWORD start = GetTickCount();
    do {
        MSG msg;
        while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
        Sleep(5);
    } while (GetTickCount() - start < ms);
}

/// The surface of the window, for its real size; 0 without a driver.
static void open_surface(HWND hwnd) {
    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    GetProc gipa = dll ? (GetProc)(void *)GetProcAddress(dll, "vkGetInstanceProcAddr") : NULL;
    int (*create_instance)(const InstanceInfo *, const void *, uint64_t *) =
        gipa ? (void *)gipa(0, "vkCreateInstance") : NULL;
    const char *extensions[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    InstanceInfo info = {1, NULL, 0, NULL, 0, NULL, 2, extensions};
    uint64_t instance = 0;
    if (!create_instance || create_instance(&info, NULL, &instance) != 0) {
        return;
    }
    int (*devices)(uint64_t, uint32_t *, uint64_t *) = (void *)gipa(instance, "vkEnumeratePhysicalDevices");
    int (*create_surface)(uint64_t, const SurfaceInfo *, const void *, uint64_t *) =
        (void *)gipa(instance, "vkCreateWin32SurfaceKHR");
    surface_caps = (void *)gipa(instance, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    uint32_t n = 1;
    SurfaceInfo si = {1000009000, NULL, 0, GetModuleHandleA(NULL), hwnd};
    if (devices(instance, &n, &physical) < 0 || n == 0 || create_surface(instance, &si, NULL, &surface) != 0) {
        surface = 0;
    }
}

/// Waits up to two seconds for the client, the last WM_SIZE and the surface
/// to be of one size.
static int agree(HWND hwnd, RECT *client, Caps *caps) {
    for (int i = 0; i < 40; i++) {
        GetClientRect(hwnd, client);
        caps->width = (uint32_t)client->right;
        caps->height = (uint32_t)client->bottom;
        if (surface && surface_caps(physical, surface, caps) != 0) {
            return 0;
        }
        if (client->right == last_w && client->bottom == last_h && caps->width == (uint32_t)client->right &&
            caps->height == (uint32_t)client->bottom) {
            return 1;
        }
        pump(50);
    }
    return 0;
}

static void check(HWND hwnd, const char *what) {
    RECT client;
    Caps caps = {0};
    if (!agree(hwnd, &client, &caps)) {
        printf("FAIL %s: client %ldx%ld, last WM_SIZE %dx%d, surface %ux%u\n", what, client.right, client.bottom,
               last_w, last_h, caps.width, caps.height);
        fails++;
    }
}

int main(int argc, char **argv) {
    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: client units are pixels.
    BOOL(WINAPI * set_context)(HANDLE) =
        (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "SetProcessDpiAwarenessContext");
    set_context((HANDLE)-4);
    WNDCLASSA wc = {0};
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = window_proc;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "m10_shown_size";
    RegisterClassA(&wc);

    HWND probe = CreateWindowExA(0, "m10_shown_size", "probe", WS_OVERLAPPEDWINDOW, 0, 0, 0, 0, NULL, NULL,
                                 wc.hInstance, NULL);
    ReleaseDC(probe, GetDC(probe));
    DestroyWindow(probe);

    RECT r = {0, 0, 960, 600};
    AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
    HWND hwnd = CreateWindowExA(0, "m10_shown_size", "m10_shown_size", WS_OVERLAPPEDWINDOW, 0, 0, r.right - r.left,
                                r.bottom - r.top, NULL, NULL, wc.hInstance, NULL);
    // The game makes its OpenGL context here; the messages of the creation
    // are long gone when the window is shown.
    pump(200);
    ShowWindow(hwnd, SW_SHOWNORMAL);
    pump(300);
    open_surface(hwnd);
    if (!surface) {
        printf("observe no Vulkan surface: WM_SIZE alone\n");
    }
    check(hwnd, "S-shown");

    DWORD start = GetTickCount();
    DWORD wait = argc > 1 ? (DWORD)atoi(argv[1]) * 1000 : 0;
    int w = last_w, h = last_h;
    printf("observe client %dx%d\n", w, h);
    while (GetTickCount() - start < wait) {
        pump(200);
        check(hwnd, "S-later");
        if (w != last_w || h != last_h) {
            w = last_w;
            h = last_h;
            printf("observe client %dx%d\n", w, h);
        }
        fflush(stdout);
    }
    DestroyWindow(hwnd);
    printf("failures: %d\n", fails);
    return fails != 0;
}
