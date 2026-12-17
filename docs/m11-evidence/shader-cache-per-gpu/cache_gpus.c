// Scratch observation (D948 verification, not a test): a D3D12 device on
// adapter 0, adapter 1, adapter 0 again (Clair Obscur's order), each with a
// graphics pipeline, so vkd3d-proton writes its disk cache.
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include "statusname.h"
#include "m10_dxbc.h"

typedef HRESULT(WINAPI *CreateDevice)(IUnknown *, D3D_FEATURE_LEVEL, REFIID, void **);
typedef HRESULT(WINAPI *Serialize)(const D3D12_ROOT_SIGNATURE_DESC *, D3D_ROOT_SIGNATURE_VERSION, ID3DBlob **, ID3DBlob **);
typedef HRESULT(WINAPI *CreateFactory)(REFIID, void **);

static uint8_t vs_blob[2048], ps_blob[2048];
static uint32_t vs_size, ps_size;

static void one(CreateDevice create, Serialize serialize, IDXGIFactory4 *f, UINT i) {
    IDXGIAdapter1 *a = NULL;
    if (IDXGIFactory4_EnumAdapters1(f, i, &a) != S_OK) { printf("adapter %u: none\n", i); return; }
    DXGI_ADAPTER_DESC1 d;
    IDXGIAdapter1_GetDesc1(a, &d);
    ID3D12Device *dev = NULL;
    HRESULT hr = create((IUnknown *)a, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&dev);
    wchar_t v[300] = L"";
    GetEnvironmentVariableW(L"VKD3D_SHADER_CACHE_PATH", v, 300);
    printf("adapter %u: \"%ls\" %04x:%04x device %s; VKD3D_SHADER_CACHE_PATH=%ls\n", i, d.Description, d.VendorId, d.DeviceId, hresult_name(hr), v);
    if (FAILED(hr)) { IDXGIAdapter1_Release(a); return; }
    D3D12_ROOT_SIGNATURE_DESC rs = {0, NULL, 0, NULL, D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT};
    ID3DBlob *blob = NULL, *err = NULL;
    ID3D12RootSignature *root = NULL;
    ID3D12PipelineState *pso = NULL;
    serialize(&rs, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &err);
    hr = ID3D12Device_CreateRootSignature(dev, 0, ID3D10Blob_GetBufferPointer(blob), ID3D10Blob_GetBufferSize(blob), &IID_ID3D12RootSignature, (void **)&root);
    D3D12_INPUT_ELEMENT_DESC el[2] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 16, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0},
    };
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pd;
    memset(&pd, 0, sizeof pd);
    pd.pRootSignature = root;
    pd.VS.pShaderBytecode = vs_blob; pd.VS.BytecodeLength = vs_size;
    pd.PS.pShaderBytecode = ps_blob; pd.PS.BytecodeLength = ps_size;
    pd.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pd.SampleMask = UINT_MAX;
    pd.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pd.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pd.RasterizerState.DepthClipEnable = TRUE;
    pd.InputLayout.pInputElementDescs = el; pd.InputLayout.NumElements = 2;
    pd.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pd.NumRenderTargets = 1; pd.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM; pd.SampleDesc.Count = 1;
    hr = ID3D12Device_CreateGraphicsPipelineState(dev, &pd, &IID_ID3D12PipelineState, (void **)&pso);
    printf("adapter %u: pipeline %s\n", i, hresult_name(hr));
    if (pso) ID3D12PipelineState_Release(pso);
    if (root) ID3D12RootSignature_Release(root);
    if (blob) ID3D10Blob_Release(blob);
    if (err) ID3D10Blob_Release(err);
    ID3D12Device_Release(dev);
    IDXGIAdapter1_Release(a);
}

int main(void) {
    HMODULE d3d12 = LoadLibraryW(L"d3d12.dll"), dxgi = LoadLibraryW(L"dxgi.dll");
    CreateDevice create = (CreateDevice)(void *)GetProcAddress(d3d12, "D3D12CreateDevice");
    Serialize serialize = (Serialize)(void *)GetProcAddress(d3d12, "D3D12SerializeRootSignature");
    CreateFactory cf = (CreateFactory)(void *)GetProcAddress(dxgi, "CreateDXGIFactory1");
    if (!create || !serialize || !cf) { printf("no d3d12/dxgi\n"); return 1; }
    dxbc_triangle(vs_blob, &vs_size, ps_blob, &ps_size);
    IDXGIFactory4 *f = NULL;
    cf(&IID_IDXGIFactory4, (void **)&f);
    one(create, serialize, f, 0);
    one(create, serialize, f, 1);
    one(create, serialize, f, 0);
    IDXGIFactory4_Release(f);
    printf("done\n");
    return 0;
}
