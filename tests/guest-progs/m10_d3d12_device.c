// level: crt
//
// M10 (D765): a Direct3D 12 device and what it reports, through the
// documented contracts of D3D12CreateDevice, ID3D12Device::CheckFeatureSupport
// and D3D12GetInterface. minwine's Direct3D 12 is vkd3d-proton 3.2 in
// System32 (`cargo xtask vkd3d-stage`) over DXVK's DXGI (`cargo xtask
// dxvk-stage`); on Windows it is the system's own. The DLLs are loaded at
// run time, so a System32 without them is a FAIL line.
//
//   check F-load      d3d12.dll exports D3D12CreateDevice, D3D12GetInterface
//                     and D3D12GetDebugInterface; dxgi.dll CreateDXGIFactory1
//   check F-test      D3D12CreateDevice with ppDevice NULL tests creation:
//                     S_FALSE, and no device
//   check F-device    a device at feature level 11_0 on the first adapter (else
//                     WARP), one node, the adapter's LUID
//   check F-levels    D3D12_FEATURE_FEATURE_LEVELS: the highest of 11_0 to 12_2
//                     is 11_0 or above, and a device is made at that level
//   check F-model     D3D12_FEATURE_SHADER_MODEL, asked from 6_7 down until
//                     the runtime knows the value: 5_1 or above
//   check F-root      D3D12_FEATURE_ROOT_SIGNATURE: 1_0 or above
//   check F-options   D3D12_FEATURE_D3D12_OPTIONS: a resource binding tier;
//                     a wrong size is E_INVALIDARG
//   check F-arch      D3D12_FEATURE_ARCHITECTURE for node 0; node 1 is
//                     E_INVALIDARG
//   check F-sdk       D3D12GetInterface(CLSID_D3D12SDKConfiguration) gives an
//                     ID3D12SDKConfiguration (the Agility SDK's entry)
//
// "observe" lines print what the driver decides (levels, tiers, the shader
// model) and what is inferred: where d3d12core.dll was loaded from (System32
// on Windows 11 and Server 2022 on), D3D12GetDebugInterface without the
// Graphics Tools, and a minimum feature level below 11_0.
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code.
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <d3d12.h>
#include <d3d12sdklayers.h>
#include <dxgi1_6.h>

#include "statusname.h"

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

typedef HRESULT(WINAPI *CreateDevice)(IUnknown *, D3D_FEATURE_LEVEL, REFIID, void **);
typedef HRESULT(WINAPI *GetInterface)(REFCLSID, REFIID, void **);
typedef HRESULT(WINAPI *GetDebugInterface)(REFIID, void **);
typedef HRESULT(WINAPI *CreateFactory)(REFIID, void **);

static const char *level_name(D3D_FEATURE_LEVEL l) {
    switch (l) {
    case D3D_FEATURE_LEVEL_11_0: return "11_0";
    case D3D_FEATURE_LEVEL_11_1: return "11_1";
    case D3D_FEATURE_LEVEL_12_0: return "12_0";
    case D3D_FEATURE_LEVEL_12_1: return "12_1";
    case D3D_FEATURE_LEVEL_12_2: return "12_2";
    default: return "other";
    }
}

int main(void) {
    HMODULE d3d12 = LoadLibraryW(L"d3d12.dll"), dxgi = LoadLibraryW(L"dxgi.dll");
    CreateDevice create_device = d3d12 ? (CreateDevice)(void *)GetProcAddress(d3d12, "D3D12CreateDevice") : NULL;
    GetInterface get_interface = d3d12 ? (GetInterface)(void *)GetProcAddress(d3d12, "D3D12GetInterface") : NULL;
    GetDebugInterface get_debug =
        d3d12 ? (GetDebugInterface)(void *)GetProcAddress(d3d12, "D3D12GetDebugInterface") : NULL;
    CreateFactory create_factory = dxgi ? (CreateFactory)(void *)GetProcAddress(dxgi, "CreateDXGIFactory1") : NULL;
    if (!create_device || !get_interface || !get_debug || !create_factory) {
        FAIL("F-load: d3d12.dll or dxgi.dll missing (minwine: run cargo xtask dxvk-stage and vkd3d-stage)");
        return failures;
    }
    printf("check F-load: D3D12CreateDevice, D3D12GetInterface, D3D12GetDebugInterface, CreateDXGIFactory1\n");

    // The Agility SDK's entry, before any device: d3d12.dll answers it.
    ID3D12SDKConfiguration *sdk = NULL;
    HRESULT hr = get_interface(&CLSID_D3D12SDKConfiguration, &IID_ID3D12SDKConfiguration, (void **)&sdk);
    if (FAILED(hr) || !sdk) {
        FAIL("F-sdk: D3D12GetInterface(CLSID_D3D12SDKConfiguration) %s", hresult_name(hr));
    } else {
        printf("check F-sdk: an ID3D12SDKConfiguration\n");
        ID3D12SDKConfiguration_Release(sdk);
    }

    ID3D12Debug *debug = NULL;
    hr = get_debug(&IID_ID3D12Debug, (void **)&debug);
    printf("observe F-debug: D3D12GetDebugInterface %s\n", hresult_name(hr));
    if (debug)
        ID3D12Debug_Release(debug);

    IDXGIFactory4 *factory = NULL;
    hr = create_factory(&IID_IDXGIFactory4, (void **)&factory);
    if (FAILED(hr)) {
        FAIL("F-device: CreateDXGIFactory1 (IDXGIFactory4) %s", hresult_name(hr));
        return failures;
    }
    IDXGIAdapter1 *adapter = NULL;
    if (IDXGIFactory4_EnumAdapters1(factory, 0, &adapter) != S_OK) {
        FAIL("F-device: no adapter");
        return failures;
    }

    // ppDevice NULL: a test of creation, S_FALSE when it would succeed.
    hr = create_device((IUnknown *)adapter, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, NULL);
    const char *driver = "the first adapter";
    if (hr != S_FALSE) {
        IDXGIAdapter1_Release(adapter);
        adapter = NULL;
        if (SUCCEEDED(IDXGIFactory4_EnumWarpAdapter(factory, &IID_IDXGIAdapter1, (void **)&adapter)))
            hr = create_device((IUnknown *)adapter, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, NULL);
        driver = "WARP";
    }
    if (hr != S_FALSE)
        FAIL("F-test: D3D12CreateDevice with ppDevice NULL %s, not S_FALSE", hresult_name(hr));
    else
        printf("check F-test: S_FALSE\n");
    if (!adapter)
        return failures;

    ID3D12Device *dev = NULL;
    hr = create_device((IUnknown *)adapter, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&dev);
    if (FAILED(hr) || !dev) {
        FAIL("F-device: D3D12CreateDevice %s", hresult_name(hr));
        return failures;
    }
    DXGI_ADAPTER_DESC1 ad;
    IDXGIAdapter1_GetDesc1(adapter, &ad);
    LUID luid = ID3D12Device_GetAdapterLuid(dev);
    UINT nodes = ID3D12Device_GetNodeCount(dev);
    printf("observe F-device: %s, \"%ls\", vendor 0x%04x\n", driver, ad.Description, ad.VendorId);
    if (nodes != 1)
        FAIL("F-device: %u nodes", nodes);
    else if (luid.LowPart != ad.AdapterLuid.LowPart || luid.HighPart != ad.AdapterLuid.HighPart)
        FAIL("F-device: the device's LUID is not the adapter's");
    else
        printf("check F-device: one node, the adapter's LUID\n");

    // Where the core came from (inferred: System32 on Windows).
    wchar_t core[MAX_PATH] = L"", sys[MAX_PATH] = L"";
    HMODULE mod = GetModuleHandleW(L"d3d12core.dll");
    if (mod)
        GetModuleFileNameW(mod, core, MAX_PATH);
    UINT n = GetSystemDirectoryW(sys, MAX_PATH);
    wchar_t *slash = wcsrchr(core, L'\\');
    int in_system = mod && slash && (UINT)(slash - core) == n && !_wcsnicmp(core, sys, n);
    printf("observe F-core: d3d12core.dll loaded %s, from the system directory %s\n", mod ? "yes" : "no",
           in_system ? "yes" : "no");
    // The core's own SDK version, the export an Agility SDK program's
    // D3D12SDKVersion is compared with.
    const UINT *version = mod ? (const UINT *)(void *)GetProcAddress(mod, "D3D12SDKVersion") : NULL;
    if (version)
        printf("observe F-core: its D3D12SDKVersion is %u\n", *version);
    else
        printf("observe F-core: no D3D12SDKVersion export\n");

    // Below 11_0 (inferred: refused, the documented minimum is 11_0).
    ID3D12Device *low = NULL;
    hr = create_device((IUnknown *)adapter, D3D_FEATURE_LEVEL_10_0, &IID_ID3D12Device, (void **)&low);
    printf("observe F-low: minimum feature level 10_0 gives %s\n", hresult_name(hr));
    if (low)
        ID3D12Device_Release(low);

    static const D3D_FEATURE_LEVEL asked[] = {D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_12_0,
                                              D3D_FEATURE_LEVEL_12_1, D3D_FEATURE_LEVEL_12_2};
    D3D12_FEATURE_DATA_FEATURE_LEVELS fl = {5, asked, 0};
    hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_FEATURE_LEVELS, &fl, sizeof fl);
    if (FAILED(hr) || fl.MaxSupportedFeatureLevel < D3D_FEATURE_LEVEL_11_0) {
        FAIL("F-levels: %s, highest 0x%x", hresult_name(hr), fl.MaxSupportedFeatureLevel);
    } else {
        ID3D12Device *at = NULL;
        hr = create_device((IUnknown *)adapter, fl.MaxSupportedFeatureLevel, &IID_ID3D12Device, (void **)&at);
        printf("observe F-levels: highest %s\n", level_name(fl.MaxSupportedFeatureLevel));
        if (FAILED(hr))
            FAIL("F-levels: no device at the highest level %s", hresult_name(hr));
        else
            printf("check F-levels: a device at the highest level\n");
        if (at)
            ID3D12Device_Release(at);
    }

    D3D12_FEATURE_DATA_SHADER_MODEL sm = {0};
    hr = E_INVALIDARG;
    for (int m = D3D_SHADER_MODEL_6_7; m >= D3D_SHADER_MODEL_5_1 && hr == E_INVALIDARG; m--) {
        if (m == 0x5F)
            m = D3D_SHADER_MODEL_5_1;
        sm.HighestShaderModel = (D3D_SHADER_MODEL)m;
        hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_SHADER_MODEL, &sm, sizeof sm);
    }
    if (FAILED(hr) || sm.HighestShaderModel < D3D_SHADER_MODEL_5_1) {
        FAIL("F-model: %s, model 0x%x", hresult_name(hr), sm.HighestShaderModel);
    } else {
        printf("observe F-model: shader model %x.%x\n", sm.HighestShaderModel >> 4, sm.HighestShaderModel & 0xF);
        printf("check F-model: 5_1 or above\n");
    }

    D3D12_FEATURE_DATA_ROOT_SIGNATURE rs = {D3D_ROOT_SIGNATURE_VERSION_1_1};
    hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_ROOT_SIGNATURE, &rs, sizeof rs);
    if (FAILED(hr) || rs.HighestVersion < D3D_ROOT_SIGNATURE_VERSION_1_0) {
        FAIL("F-root: %s, version 0x%x", hresult_name(hr), rs.HighestVersion);
    } else {
        printf("observe F-root: version 0x%x\n", rs.HighestVersion);
        printf("check F-root: 1_0 or above\n");
    }

    D3D12_FEATURE_DATA_D3D12_OPTIONS o;
    memset(&o, 0, sizeof o);
    hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_D3D12_OPTIONS, &o, sizeof o);
    HRESULT wrong = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_D3D12_OPTIONS, &o, sizeof o - 4);
    if (FAILED(hr) || o.ResourceBindingTier < D3D12_RESOURCE_BINDING_TIER_1) {
        FAIL("F-options: %s, binding tier %d", hresult_name(hr), o.ResourceBindingTier);
    } else if (wrong != E_INVALIDARG) {
        FAIL("F-options: a wrong size gives %s, not E_INVALIDARG", hresult_name(wrong));
    } else {
        printf("observe F-options: binding tier %d, tiled tier %d, conservative tier %d, typed UAV loads %d\n",
               o.ResourceBindingTier, o.TiledResourcesTier, o.ConservativeRasterizationTier,
               o.TypedUAVLoadAdditionalFormats);
        printf("check F-options: a binding tier; a wrong size is E_INVALIDARG\n");
    }

    D3D12_FEATURE_DATA_ARCHITECTURE arch = {0};
    hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_ARCHITECTURE, &arch, sizeof arch);
    D3D12_FEATURE_DATA_ARCHITECTURE arch1 = {1};
    HRESULT node1 = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_ARCHITECTURE, &arch1, sizeof arch1);
    if (FAILED(hr)) {
        FAIL("F-arch: %s", hresult_name(hr));
    } else if (node1 != E_INVALIDARG) {
        FAIL("F-arch: node 1 gives %s, not E_INVALIDARG", hresult_name(node1));
    } else {
        printf("observe F-arch: UMA %d, cache-coherent UMA %d\n", arch.UMA, arch.CacheCoherentUMA);
        printf("check F-arch: node 0; node 1 is E_INVALIDARG\n");
    }

    ID3D12Device_Release(dev);
    IDXGIAdapter1_Release(adapter);
    IDXGIFactory4_Release(factory);
    printf("%d failure(s)\n", failures);
    return failures;
}
