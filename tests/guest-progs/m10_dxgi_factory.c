// level: crt
// link: user32
//
// M10 slice 4 (D762): DXGI's factory, adapters and outputs, against what
// user32 says about the same displays. minwine's dxgi.dll is DXVK 3.2.1's
// (`cargo xtask dxvk-stage`), loaded at run time.
//
//   check G-factory  CreateDXGIFactory1 and CreateDXGIFactory2 make factories;
//                    IDXGIFactory1::IsCurrent is TRUE
//   check G-adapter  EnumAdapters1 lists at least one adapter and ends with
//                    DXGI_ERROR_NOT_FOUND; each adapter's LUID is not zero
//                    and EnumAdapterByLuid (IDXGIFactory4) finds it again
//   check G-output   each output of the first adapter is a monitor of
//                    EnumDisplayMonitors: its HMONITOR, its DeviceName the
//                    monitor's szDevice and its DesktopCoordinates the
//                    monitor's rectangle
//   check G-modes    GetDisplayModeList for R8G8B8A8_UNORM lists the
//                    monitor's current EnumDisplaySettingsW size;
//                    FindClosestMatchingMode for that size finds it
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code; "observe" lines print what depends on the driver.
#define COBJMACROS
#define INITGUID
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <dxgi1_4.h>

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

typedef HRESULT(WINAPI *CreateFactory1)(REFIID, void **);
typedef HRESULT(WINAPI *CreateFactory2)(UINT, REFIID, void **);

static void modes(IDXGIOutput *o, const wchar_t *device) {
    DEVMODEW dm = {.dmSize = sizeof dm};
    if (!EnumDisplaySettingsW(device, ENUM_CURRENT_SETTINGS, &dm)) {
        FAIL("G-modes: EnumDisplaySettingsW %ls", device);
        return;
    }
    UINT n = 0;
    HRESULT hr = IDXGIOutput_GetDisplayModeList(o, DXGI_FORMAT_R8G8B8A8_UNORM, 0, &n, NULL);
    DXGI_MODE_DESC list[512];
    if (SUCCEEDED(hr) && n > 512)
        n = 512;
    if (SUCCEEDED(hr))
        hr = IDXGIOutput_GetDisplayModeList(o, DXGI_FORMAT_R8G8B8A8_UNORM, 0, &n, list);
    int found = 0;
    for (UINT i = 0; SUCCEEDED(hr) && i < n; i++)
        if (list[i].Width == dm.dmPelsWidth && list[i].Height == dm.dmPelsHeight)
            found = 1;
    DXGI_MODE_DESC want = {0}, got = {0};
    want.Width = dm.dmPelsWidth;
    want.Height = dm.dmPelsHeight;
    want.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    HRESULT hc = IDXGIOutput_FindClosestMatchingMode(o, &want, &got, NULL);
    printf("observe G-modes: %ls: %u mode(s); current %lux%lu at %lu Hz; closest %ux%u at %u/%u\n", device, n,
           dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency, got.Width, got.Height, got.RefreshRate.Numerator,
           got.RefreshRate.Denominator);
    if (FAILED(hr) || !found || FAILED(hc) || got.Width != want.Width || got.Height != want.Height)
        FAIL("G-modes: %ls: list 0x%08lx (current size listed %d), closest 0x%08lx %ux%u", device, hr, found, hc,
             got.Width, got.Height);
    else
        printf("check G-modes: %ls: the current size listed and matched\n", device);
}

int main(void) {
    HMODULE dxgi = LoadLibraryW(L"dxgi.dll");
    CreateFactory1 create1 = dxgi ? (CreateFactory1)(void *)GetProcAddress(dxgi, "CreateDXGIFactory1") : NULL;
    CreateFactory2 create2 = dxgi ? (CreateFactory2)(void *)GetProcAddress(dxgi, "CreateDXGIFactory2") : NULL;
    if (!create1 || !create2) {
        FAIL("G-factory: dxgi.dll missing (minwine: run cargo xtask dxvk-stage)");
        return failures;
    }
    IDXGIFactory1 *f1 = NULL;
    IDXGIFactory4 *f4 = NULL;
    HRESULT h1 = create1(&IID_IDXGIFactory1, (void **)&f1);
    HRESULT h2 = create2(0, &IID_IDXGIFactory4, (void **)&f4);
    if (FAILED(h1) || FAILED(h2) || !IDXGIFactory1_IsCurrent(f1)) {
        FAIL("G-factory: CreateDXGIFactory1 0x%08lx, CreateDXGIFactory2 0x%08lx", h1, h2);
        return failures;
    }
    printf("check G-factory: two factories, the first current\n");

    IDXGIAdapter1 *a = NULL;
    UINT count = 0;
    HRESULT end;
    int luids = 1;
    while ((end = IDXGIFactory1_EnumAdapters1(f1, count, &a)) == S_OK) {
        DXGI_ADAPTER_DESC1 d;
        IDXGIAdapter1_GetDesc1(a, &d);
        IDXGIAdapter *again = NULL;
        HRESULT hl = IDXGIFactory4_EnumAdapterByLuid(f4, d.AdapterLuid, &IID_IDXGIAdapter, (void **)&again);
        DXGI_ADAPTER_DESC d2 = {0};
        if (SUCCEEDED(hl))
            IDXGIAdapter_GetDesc(again, &d2);
        printf("observe G-adapter: %u: \"%ls\", vendor 0x%04x, flags 0x%x\n", count, d.Description, d.VendorId,
               d.Flags);
        if ((!d.AdapterLuid.LowPart && !d.AdapterLuid.HighPart) || FAILED(hl) ||
            d2.AdapterLuid.LowPart != d.AdapterLuid.LowPart || d2.AdapterLuid.HighPart != d.AdapterLuid.HighPart)
            luids = 0;
        if (again)
            IDXGIAdapter_Release(again);
        IDXGIAdapter1_Release(a);
        count++;
    }
    if (!count || end != DXGI_ERROR_NOT_FOUND || !luids)
        FAIL("G-adapter: %u adapter(s), then 0x%08lx; LUIDs found again %d", count, end, luids);
    else
        printf("check G-adapter: %s, each found again by its LUID\n", count == 1 ? "one adapter" : "adapters");

    if (IDXGIFactory1_EnumAdapters1(f1, 0, &a) == S_OK) {
        IDXGIOutput *o = NULL;
        UINT n = 0;
        while (IDXGIAdapter1_EnumOutputs(a, n, &o) == S_OK) {
            DXGI_OUTPUT_DESC od;
            IDXGIOutput_GetDesc(o, &od);
            MONITORINFOEXW mi = {.cbSize = sizeof mi};
            if (!od.Monitor || !GetMonitorInfoW(od.Monitor, (MONITORINFO *)&mi) || wcscmp(mi.szDevice, od.DeviceName) ||
                memcmp(&mi.rcMonitor, &od.DesktopCoordinates, sizeof(RECT)) || !od.AttachedToDesktop) {
                FAIL("G-output: %u: %ls at %ld,%ld-%ld,%ld, monitor %ls at %ld,%ld-%ld,%ld", n, od.DeviceName,
                     od.DesktopCoordinates.left, od.DesktopCoordinates.top, od.DesktopCoordinates.right,
                     od.DesktopCoordinates.bottom, mi.szDevice, mi.rcMonitor.left, mi.rcMonitor.top,
                     mi.rcMonitor.right, mi.rcMonitor.bottom);
            } else {
                printf("check G-output: %u: %ls is its monitor, at its rectangle\n", n, od.DeviceName);
                modes(o, od.DeviceName);
            }
            IDXGIOutput_Release(o);
            n++;
        }
        if (!n)
            FAIL("G-output: the first adapter has no output");
        IDXGIAdapter1_Release(a);
    }
    IDXGIFactory4_Release(f4);
    IDXGIFactory1_Release(f1);
    printf("%d failure(s)\n", failures);
    return failures;
}
