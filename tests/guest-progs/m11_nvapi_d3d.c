// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 (D1080): NVAPI over a Direct3D 11 and a Direct3D 12 device, and the
// process's end after it. nvapi64.dll is DXVK-NVAPI 0.9.3 in System32
// (`cargo xtask nvapi-stage`) over DXVK and vkd3d-proton (`dxvk-stage`,
// `vkd3d-stage`); on Windows it would be NVIDIA's.
//
// It runs itself four times, one process per use, and takes each process's
// exit code: that is where a crash after `main` shows (D1079).
//   d3d11         a device is used and left as it is: nothing is released or
//                 unloaded before the process ends
//   d3d11-unload  the same, released, then NvAPI_Unload
//   d3d12, d3d12-unload  the same two ends for a Direct3D 12 device
// A 32-bit build (m11_wow64_nvapi_d3d.c) takes nvapi.dll and has the first two
// uses only: minwine has no 32-bit Direct3D 12 (D1155).
//
//   check N-init   NvAPI_Initialize is NVAPI_OK, and a physical GPU is listed
//   check N-11     NvAPI_D3D11_SetDepthBoundsTest on the context is NVAPI_OK
//   check N-sizes  NvAPI_D3D12_GetRaytracingAccelerationStructurePrebuildInfoEx
//                  gives the three sizes ID3D12Device5's own function gives,
//                  for a bottom-level and a top-level structure
//   check N-build  NvAPI_D3D12_BuildRaytracingAccelerationStructureEx builds
//                  the bottom-level structure on the GPU: the compacted size
//                  it writes is above 0 and not above the maximum
//   check N-exit   the process ends with 0
//
// A test on a card that is not NVIDIA's: the parent sets DXVK-NVAPI's and
// DXVK's own test overrides for its children, DXVK_NVAPI_ALLOW_OTHER_DRIVERS=1
// and DXVK_CONFIG=dxgi.customVendorId=10de. minwine sets neither for a game.
// It says nothing about an NVIDIA card. It needs a Vulkan driver with ray
// tracing.
//
// The declarations below are written from NVIDIA's public NVAPI reference
// (https://docs.nvidia.com/nvapi/, "DirectX Interface": the functions'
// parameters and the structures' fields, read on 2026-12-23); the interface
// ids are those of nvapi_interface.h in https://github.com/NVIDIA/nvapi (MIT).
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code.
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <d3d11.h>
#include <d3d12.h>

#include "statusname.h"

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

// ------------------------------------------------------------ NVAPI

// NvAPI_Status: 0 is NVAPI_OK.
typedef void *(__cdecl *QueryInterface)(unsigned id);
typedef int(__cdecl *NoArguments)(void);
typedef int(__cdecl *EnumPhysicalGpus)(void *handles[64], uint32_t *count);
typedef int(__cdecl *SetDepthBoundsTest)(IUnknown *device_or_context, uint32_t enable, float min, float max);

// NVAPI_D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_EX. Its geometry
// descriptions begin as D3D12_RAYTRACING_GEOMETRY_DESC does (type, flags, a
// union whose first members are Direct3D's), and the stride says how far
// apart they are.
typedef struct {
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE type;
    int flags;
    uint32_t count;
    D3D12_ELEMENTS_LAYOUT layout;
    uint32_t geometry_stride;
    union {
        D3D12_GPU_VIRTUAL_ADDRESS instances;
        const D3D12_RAYTRACING_GEOMETRY_DESC *geometry;
    };
} InputsEx;

// NVAPI_GET_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO_EX_PARAMS_V1.
typedef struct {
    uint32_t version;
    const InputsEx *desc;
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO *info;
} PrebuildParams;

// NVAPI_D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC_EX.
typedef struct {
    D3D12_GPU_VIRTUAL_ADDRESS dest;
    InputsEx inputs;
    D3D12_GPU_VIRTUAL_ADDRESS source;
    D3D12_GPU_VIRTUAL_ADDRESS scratch;
} BuildDescEx;

// NVAPI_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_EX_PARAMS_V1.
typedef struct {
    uint32_t version;
    const BuildDescEx *desc;
    uint32_t postbuild_count;
    const D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC *postbuild;
} BuildParams;

typedef int(__cdecl *GetPrebuildInfoEx)(ID3D12Device5 *device, PrebuildParams *params);
typedef int(__cdecl *BuildEx)(ID3D12GraphicsCommandList4 *list, const BuildParams *params);

// MAKE_NVAPI_VERSION(type, version).
#define VERSION(type, version) ((uint32_t)(sizeof(type) | (version) << 16))

#ifdef _WIN64
#define NVAPI_DLL "nvapi64.dll"
#else
#define NVAPI_DLL "nvapi.dll"
#endif

static QueryInterface query;

static int nvapi_init(void) {
    HMODULE m = LoadLibraryA(NVAPI_DLL);
    query = m ? (QueryInterface)(void *)GetProcAddress(m, "nvapi_QueryInterface") : NULL;
    if (!query) {
        FAIL("N-init: no " NVAPI_DLL " (minwine: run cargo xtask nvapi-stage)");
        return 0;
    }
    NoArguments init = (NoArguments)query(0x0150e828);
    EnumPhysicalGpus gpus = (EnumPhysicalGpus)query(0xe5ac921f);
    int status = init ? init() : -1;
    void *handles[64];
    uint32_t count = 0;
    int listed = status == 0 && gpus ? gpus(handles, &count) : -1;
    if (status != 0 || listed != 0 || count == 0) {
        FAIL("N-init: NvAPI_Initialize %d, NvAPI_EnumPhysicalGPUs %d, %u GPU(s)", status, listed, (unsigned)count);
        return 0;
    }
    printf("check N-init: NVAPI_OK, a physical GPU\n");
    return 1;
}

static void nvapi_unload(void) {
    NoArguments unload = (NoArguments)query(0xd22bdd7e);
    int status = unload ? unload() : -1;
    if (status != 0)
        FAIL("NvAPI_Unload %d", status);
}

// ------------------------------------------------------------ Direct3D 11

static void d3d11(int unload) {
    HMODULE m = LoadLibraryW(L"d3d11.dll");
    PFN_D3D11_CREATE_DEVICE create = m ? (PFN_D3D11_CREATE_DEVICE)(void *)GetProcAddress(m, "D3D11CreateDevice") : NULL;
    ID3D11Device *device = NULL;
    ID3D11DeviceContext *context = NULL;
    HRESULT hr = create ? create(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &context) : E_FAIL;
    if (FAILED(hr)) {
        FAIL("N-11: D3D11CreateDevice %s", hresult_name(hr));
        return;
    }
    SetDepthBoundsTest depth_bounds = (SetDepthBoundsTest)query(0x7aaf7a04);
    int status = depth_bounds ? depth_bounds((IUnknown *)context, 1, 0.25f, 0.75f) : -1;
    if (status != 0)
        FAIL("N-11: NvAPI_D3D11_SetDepthBoundsTest %d", status);
    else
        printf("check N-11: NvAPI_D3D11_SetDepthBoundsTest is NVAPI_OK\n");
    if (unload) {
        ID3D11DeviceContext_Release(context);
        ID3D11Device_Release(device);
        nvapi_unload();
    }
}

// ------------------------------------------------------------ Direct3D 12

static ID3D12Resource *buffer(ID3D12Device *d, UINT64 size, D3D12_HEAP_TYPE heap, D3D12_RESOURCE_STATES state) {
    D3D12_HEAP_PROPERTIES h = {0};
    h.Type = heap;
    D3D12_RESOURCE_DESC r = {0};
    r.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    r.Width = size;
    r.Height = 1;
    r.DepthOrArraySize = 1;
    r.MipLevels = 1;
    r.SampleDesc.Count = 1;
    r.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    r.Flags = heap == D3D12_HEAP_TYPE_DEFAULT ? D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS : D3D12_RESOURCE_FLAG_NONE;
    ID3D12Resource *o = NULL;
    HRESULT hr = ID3D12Device_CreateCommittedResource(d, &h, D3D12_HEAP_FLAG_NONE, &r, state, NULL, &IID_ID3D12Resource, (void **)&o);
    if (FAILED(hr))
        FAIL("a buffer of %llu bytes: %s", (unsigned long long)size, hresult_name(hr));
    return o;
}

// The sizes of one structure, from NVAPI and from Direct3D 12.
static int same_sizes(ID3D12Device5 *d, const char *what, const InputsEx *in, D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO *own) {
    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS plain = {0};
    plain.Type = in->type;
    plain.Flags = (D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAGS)in->flags;
    plain.NumDescs = in->count;
    plain.DescsLayout = in->layout;
    if (in->type == D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL)
        plain.InstanceDescs = in->instances;
    else
        plain.pGeometryDescs = in->geometry;
    memset(own, 0, sizeof *own);
    ID3D12Device5_GetRaytracingAccelerationStructurePrebuildInfo(d, &plain, own);
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO nv = {0};
    PrebuildParams p = {VERSION(PrebuildParams, 1), in, &nv};
    GetPrebuildInfoEx get = (GetPrebuildInfoEx)query(0x8d025b77);
    int status = get ? get(d, &p) : -1;
    if (status != 0 || own->ResultDataMaxSizeInBytes == 0 || nv.ResultDataMaxSizeInBytes != own->ResultDataMaxSizeInBytes ||
        nv.ScratchDataSizeInBytes != own->ScratchDataSizeInBytes || nv.UpdateScratchDataSizeInBytes != own->UpdateScratchDataSizeInBytes) {
        FAIL("N-sizes: %s: status %d, NVAPI %llu %llu %llu, Direct3D 12 %llu %llu %llu", what, status,
             (unsigned long long)nv.ResultDataMaxSizeInBytes, (unsigned long long)nv.ScratchDataSizeInBytes,
             (unsigned long long)nv.UpdateScratchDataSizeInBytes, (unsigned long long)own->ResultDataMaxSizeInBytes,
             (unsigned long long)own->ScratchDataSizeInBytes, (unsigned long long)own->UpdateScratchDataSizeInBytes);
        return 0;
    }
    printf("observe N-sizes: %s: result %llu, scratch %llu, update %llu\n", what, (unsigned long long)own->ResultDataMaxSizeInBytes,
           (unsigned long long)own->ScratchDataSizeInBytes, (unsigned long long)own->UpdateScratchDataSizeInBytes);
    return 1;
}

static void barrier(ID3D12GraphicsCommandList4 *list, ID3D12Resource *r, D3D12_RESOURCE_STATES to) {
    D3D12_RESOURCE_BARRIER b = {0};
    b.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    b.Transition.pResource = r;
    b.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    b.Transition.StateBefore = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    b.Transition.StateAfter = to;
    ID3D12GraphicsCommandList4_ResourceBarrier(list, 1, &b);
}

static void d3d12(int unload) {
    HMODULE m = LoadLibraryW(L"d3d12.dll");
    PFN_D3D12_CREATE_DEVICE create = m ? (PFN_D3D12_CREATE_DEVICE)(void *)GetProcAddress(m, "D3D12CreateDevice") : NULL;
    ID3D12Device *device = NULL;
    ID3D12Device5 *d = NULL;
    HRESULT hr = create ? create(NULL, D3D_FEATURE_LEVEL_12_0, &IID_ID3D12Device, (void **)&device) : E_FAIL;
    if (SUCCEEDED(hr))
        hr = ID3D12Device_QueryInterface(device, &IID_ID3D12Device5, (void **)&d);
    D3D12_FEATURE_DATA_D3D12_OPTIONS5 options = {0};
    if (SUCCEEDED(hr))
        hr = ID3D12Device_CheckFeatureSupport(device, D3D12_FEATURE_D3D12_OPTIONS5, &options, sizeof options);
    if (FAILED(hr) || options.RaytracingTier < D3D12_RAYTRACING_TIER_1_0) {
        FAIL("N-sizes: no Direct3D 12 device with ray tracing: %s, tier %d", hresult_name(hr), options.RaytracingTier);
        return;
    }

    // One triangle, and one instance for the top level (its sizes only).
    ID3D12Resource *vertices = buffer(device, 65536, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource *size = buffer(device, 256, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    ID3D12Resource *readback = buffer(device, 256, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
    if (!vertices || !size || !readback)
        return;
    static const float triangle[9] = {0, 0, 0, 1, 0, 0, 0, 1, 0};
    void *p = NULL;
    if (FAILED(ID3D12Resource_Map(vertices, 0, NULL, &p))) {
        FAIL("the vertex buffer does not map");
        return;
    }
    memcpy(p, triangle, sizeof triangle);
    ID3D12Resource_Unmap(vertices, 0, NULL);
    D3D12_RAYTRACING_GEOMETRY_DESC geometry = {0};
    geometry.Type = D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES;
    geometry.Flags = D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE;
    geometry.Triangles.VertexFormat = DXGI_FORMAT_R32G32B32_FLOAT;
    geometry.Triangles.VertexCount = 3;
    geometry.Triangles.VertexBuffer.StartAddress = ID3D12Resource_GetGPUVirtualAddress(vertices);
    geometry.Triangles.VertexBuffer.StrideInBytes = 12;

    InputsEx bottom = {0}, top = {0};
    bottom.type = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL;
    bottom.flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_COMPACTION | D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE;
    bottom.count = 1;
    bottom.layout = D3D12_ELEMENTS_LAYOUT_ARRAY;
    bottom.geometry_stride = sizeof geometry;
    bottom.geometry = &geometry;
    top.type = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL;
    top.flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE;
    top.count = 1;
    top.layout = D3D12_ELEMENTS_LAYOUT_ARRAY;
    top.instances = ID3D12Resource_GetGPUVirtualAddress(vertices) + 4096;
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO sizes, top_sizes;
    int same = same_sizes(d, "bottom level", &bottom, &sizes);
    same &= same_sizes(d, "top level", &top, &top_sizes);
    if (!same)
        return;
    printf("check N-sizes: NVAPI's sizes are Direct3D 12's\n");

    ID3D12CommandQueue *queue = NULL;
    ID3D12CommandAllocator *allocator = NULL;
    ID3D12GraphicsCommandList4 *list = NULL;
    ID3D12Fence *fence = NULL;
    D3D12_COMMAND_QUEUE_DESC qd = {0};
    if (FAILED(hr = ID3D12Device_CreateCommandQueue(device, &qd, &IID_ID3D12CommandQueue, (void **)&queue)) ||
        FAILED(hr = ID3D12Device_CreateCommandAllocator(device, D3D12_COMMAND_LIST_TYPE_DIRECT, &IID_ID3D12CommandAllocator, (void **)&allocator)) ||
        FAILED(hr = ID3D12Device_CreateCommandList(device, 0, D3D12_COMMAND_LIST_TYPE_DIRECT, allocator, NULL, &IID_ID3D12GraphicsCommandList4, (void **)&list)) ||
        FAILED(hr = ID3D12Device_CreateFence(device, 0, D3D12_FENCE_FLAG_NONE, &IID_ID3D12Fence, (void **)&fence))) {
        FAIL("N-build: a queue, a list and a fence: %s", hresult_name(hr));
        return;
    }
    ID3D12Resource *result = buffer(device, sizes.ResultDataMaxSizeInBytes, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE);
    ID3D12Resource *scratch = buffer(device, sizes.ScratchDataSizeInBytes, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    if (!result || !scratch)
        return;
    BuildDescEx desc = {ID3D12Resource_GetGPUVirtualAddress(result), bottom, 0, ID3D12Resource_GetGPUVirtualAddress(scratch)};
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC postbuild = {
        ID3D12Resource_GetGPUVirtualAddress(size), D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_COMPACTED_SIZE};
    BuildParams params = {VERSION(BuildParams, 1), &desc, 1, &postbuild};
    BuildEx build = (BuildEx)query(0xe24ead45);
    int status = build ? build(list, &params) : -1;
    barrier(list, size, D3D12_RESOURCE_STATE_COPY_SOURCE);
    ID3D12GraphicsCommandList4_CopyBufferRegion(list, readback, 0, size, 0, 8);
    hr = ID3D12GraphicsCommandList4_Close(list);
    DWORD wait = WAIT_FAILED;
    if (SUCCEEDED(hr)) {
        ID3D12CommandList *lists[] = {(ID3D12CommandList *)list};
        ID3D12CommandQueue_ExecuteCommandLists(queue, 1, lists);
        HANDLE done = CreateEventW(NULL, FALSE, FALSE, NULL);
        ID3D12CommandQueue_Signal(queue, fence, 1);
        ID3D12Fence_SetEventOnCompletion(fence, 1, done);
        wait = WaitForSingleObject(done, 20000);
        CloseHandle(done);
    }
    HRESULT removed = ID3D12Device_GetDeviceRemovedReason(device);
    UINT64 compacted = 0;
    if (wait == WAIT_OBJECT_0 && SUCCEEDED(ID3D12Resource_Map(readback, 0, NULL, &p))) {
        memcpy(&compacted, p, sizeof compacted);
        ID3D12Resource_Unmap(readback, 0, NULL);
    }
    if (status != 0 || FAILED(hr) || wait != WAIT_OBJECT_0 || removed != S_OK || compacted == 0 || compacted > sizes.ResultDataMaxSizeInBytes)
        FAIL("N-build: status %d, list %s, wait %lu, device %s, compacted size %llu of %llu", status, hresult_name(hr), wait,
             hresult_name(removed), (unsigned long long)compacted, (unsigned long long)sizes.ResultDataMaxSizeInBytes);
    else
        printf("check N-build: built on the GPU, compacted size within the maximum\n");
    if (!unload)
        return;
    ID3D12Resource_Release(scratch);
    ID3D12Resource_Release(result);
    ID3D12Fence_Release(fence);
    ID3D12GraphicsCommandList4_Release(list);
    ID3D12CommandAllocator_Release(allocator);
    ID3D12CommandQueue_Release(queue);
    ID3D12Resource_Release(readback);
    ID3D12Resource_Release(size);
    ID3D12Resource_Release(vertices);
    ID3D12Device5_Release(d);
    ID3D12Device_Release(device);
    nvapi_unload();
}

// ------------------------------------------------------------ the parent

static void child(const char *mode) {
    char exe[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameA(NULL, exe, sizeof exe);
    snprintf(line, sizeof line, "\"%s\" %s", exe, mode);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    printf("run %s\n", mode);
    fflush(stdout);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        FAIL("N-exit: %s: CreateProcess error %lu", mode, GetLastError());
        return;
    }
    DWORD code = STILL_ACTIVE;
    if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0)
        TerminateProcess(pi.hProcess, 0xDEAD);
    WaitForSingleObject(pi.hProcess, INFINITE);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    if (code != 0)
        FAIL("N-exit: %s ended with 0x%lx", mode, code);
    else
        printf("check N-exit: %s ended with 0\n", mode);
}

int main(int argc, char **argv) {
    if (argc > 1) {
        int unload = strstr(argv[1], "-unload") != NULL;
        if (nvapi_init()) {
            if (strncmp(argv[1], "d3d11", 5) == 0)
                d3d11(unload);
            else
                d3d12(unload);
        }
        fflush(stdout);
        return failures;
    }
    SetEnvironmentVariableA("DXVK_NVAPI_ALLOW_OTHER_DRIVERS", "1");
    SetEnvironmentVariableA("DXVK_CONFIG", "dxgi.customVendorId=10de");
    child("d3d11");
    child("d3d11-unload");
#ifdef _WIN64
    child("d3d12");
    child("d3d12-unload");
#endif
    printf("%d failure(s)\n", failures);
    return failures;
}
