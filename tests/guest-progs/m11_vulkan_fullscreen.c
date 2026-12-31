// level: crt
// link: user32 gdi32
//
// M11: a window that a Vulkan swapchain draws goes fullscreen and comes back,
// as games ask for it: a borderless window over the whole monitor (D824) and a
// topmost one that keeps its frame (D1019), on each monitor in turn. One
// thread presents all the time, whatever the window's thread does.
//
//   check F-full    over a monitor, the surface has the monitor's size: the
//                   window is fullscreen at the compositor
//   check F-back    back, the client and the surface have the size they had
//   check F-monitor the window is on the monitor it covers
//   check F-other   from one monitor straight to the next (D1020), where there
//                   are two
//   check F-hurried 100 times there and back, a few of them without a wait in
//                   between, and the program still draws
//
// The drawing is m10_vulkan_fifo_hidden.c's, and so are its V- checks.
// Self-checking (D49): "FAIL <what>" for each difference and the failure count
// as the exit code. "observe" lines are numbers. It needs a Wayland display
// whose compositor does not tile, and a Vulkan driver that presents there.
#define phases hidden_phases
#include "m10_hidden.h"
#undef phases

static void phases(const char *name);

#include "m10_vulkan_fifo_hidden.c"

#define ROUNDS 100
#define NORMAL WS_OVERLAPPEDWINDOW

static RECT monitors[8];
static int monitor_count;
static volatile LONG stop, frames_drawn, frames_failed;
static VkResult (VKAPI *surface_caps)(VkDispatchable, VkHandle, VkSurfaceCapabilitiesKHR *);

static BOOL CALLBACK add_monitor(HMONITOR m, HDC dc, LPRECT r, LPARAM unused) {
    (void)m, (void)dc, (void)unused;
    if (monitor_count < 8)
        monitors[monitor_count++] = *r;
    return TRUE;
}

static VkExtent2D extent(void) {
    VkSurfaceCapabilitiesKHR caps = {0};
    surface_caps(physical, surface, &caps);
    return caps.currentExtent;
}

static DWORD WINAPI draw(void *unused) {
    (void)unused;
    while (!stop) {
        info.imageExtent = extent();
        if (present())
            InterlockedIncrement(&frames_drawn);
        else
            InterlockedIncrement(&frames_failed);
    }
    return 0;
}

static void pump(double ms) {
    double start = now();
    do {
        dispatch();
        Sleep(1);
    } while (now() - start < ms);
}

/// Wait until the surface has the size `w` x `h`, and 50 ms more; whether it
/// has it then.
static int comes_to(int w, int h) {
    VkExtent2D e = {0, 0};
    for (double start = now(); now() - start < 2000;) {
        pump(10);
        e = extent();
        if (e.width == (uint32_t)w && e.height == (uint32_t)h)
            break;
    }
    pump(50);
    e = extent();
    if (e.width == (uint32_t)w && e.height == (uint32_t)h)
        return 1;
    printf("observe the surface is %ux%u, not %dx%d\n", e.width, e.height, w, h);
    return 0;
}

static int on_monitor(const RECT *want) {
    MONITORINFO mi = {.cbSize = sizeof mi};
    GetMonitorInfoA(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mi);
    return EqualRect(&mi.rcMonitor, want);
}

/// Fullscreen on monitor `r`, as a borderless window or a topmost one.
static void cover(const RECT *r, int topmost) {
    if (!topmost)
        SetWindowLongA(window, GWL_STYLE, WS_POPUP | WS_VISIBLE);
    SetWindowPos(window, topmost ? HWND_TOPMOST : HWND_TOP, r->left, r->top, r->right - r->left, r->bottom - r->top,
                 SWP_FRAMECHANGED);
}

static void back(const RECT *normal) {
    SetWindowLongA(window, GWL_STYLE, NORMAL | WS_VISIBLE);
    SetWindowPos(window, HWND_NOTOPMOST, normal->left, normal->top, normal->right - normal->left,
                 normal->bottom - normal->top, SWP_FRAMECHANGED);
}

static void phases(const char *name) {
    (void)name, (void)hidden_phases;
    most_made = ROUNDS * 8;
    surface_caps = INSTANCE("vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    EnumDisplayMonitors(NULL, NULL, add_monitor, 0);
    printf("observe %d monitors\n", monitor_count);
    RECT normal = {60, 60, 560, 460}, client;
    SetWindowLongA(window, GWL_STYLE, NORMAL);
    SetWindowPos(window, NULL, normal.left, normal.top, normal.right - normal.left, normal.bottom - normal.top,
                 SWP_FRAMECHANGED | SWP_NOZORDER);
    ShowWindow(window, SW_SHOW);
    GetClientRect(window, &client);
    HANDLE thread = CreateThread(NULL, 0, draw, NULL, 0, NULL);
    check("F-back at first", comes_to(client.right, client.bottom));

    int full = 0, returned = 0, right = 0, looked = 0;
    for (int i = 0; i < ROUNDS; i++) {
        const RECT *r = &monitors[i / 2 % monitor_count];
        int topmost = i & 1, look = i % 5 != 4;
        int w = r->right - r->left, h = r->bottom - r->top;
        cover(r, topmost);
        if (look) {
            // The topmost window's client is smaller than the monitor by its
            // frame, which nobody draws.
            RECT c;
            GetClientRect(window, &c);
            looked++;
            full += comes_to(w, h);
            right += on_monitor(r);
        } else {
            pump(i % 7);
        }
        back(&normal);
        if (look)
            returned += comes_to(client.right, client.bottom);
        else
            pump(i % 11);
    }
    printf("observe %d looked at: %d full, %d back, %d on the monitor\n", looked, full, returned, right);
    check("F-full", full == looked);
    check("F-back", returned == looked);
    check("F-monitor", right == looked);
    int other = 0;
    for (int i = 0; i < 2 * monitor_count; i++) {
        const RECT *r = &monitors[i % monitor_count];
        cover(r, 0);
        other += comes_to(r->right - r->left, r->bottom - r->top) && on_monitor(r);
    }
    check("F-other", other == 2 * monitor_count);
    back(&normal);
    check("F-hurried at the end", comes_to(client.right, client.bottom));
    LONG before = frames_drawn;
    pump(500);
    printf("observe %ld frames in the last half second, %ld in all\n", (long)(frames_drawn - before),
           (long)frames_drawn);
    check("F-hurried it draws", frames_drawn - before >= 3);
    check("F-hurried no frame failed", frames_failed == 0);
    stop = 1;
    WaitForSingleObject(thread, 5000);
    CloseHandle(thread);
    DestroyWindow(window);
    present();
}
