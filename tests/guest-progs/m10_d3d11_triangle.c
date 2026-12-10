// level: crt
// link: user32
//
// M10 slice 4 (D762): a triangle drawn with Direct3D 11, read back and
// compared with the frame it should be (m10_frame.h). minwine's Direct3D is
// DXVK 3.2.1 in System32 (`cargo xtask dxvk-stage`); on Windows it is the
// system's own. The DLLs are loaded at run time, so a System32 without them
// is a FAIL line, not a loader error.
//
//   check D-load     d3d11.dll and dxgi.dll load and export D3D11CreateDevice
//                    and CreateDXGIFactory1
//   check D-adapter  the factory lists an adapter with an output; its LUID is
//                    not zero
//   check D-device   D3D11CreateDevice gives a device of feature level 10_0
//                    or above (a hardware driver, else WARP, which the
//                    "observe" line names)
//   check D-shaders  the vertex and pixel shaders and the input layout are
//                    made from SM 4.0 bytecode this program assembles, in a
//                    DXBC container with its checksum (the MD5 variant of
//                    DXC's DxilHash, ComputeHashRetail)
//   check D-frame    no window: a 64 x 64 R8G8B8A8_UNORM render target,
//                    cleared and drawn, copied to a staging texture and
//                    mapped: every pixel off the triangle's edges is the
//                    expected colour within 3 of 255
//   check D-window   (argument "window") the same into a 128 x 128 flip-model
//                    swap chain's back buffer on a window, read back before
//                    Present; then five frames presented
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. "observe" lines print what depends on the driver; a
// changed checksum's result is one (Windows' runtime checks it, DXVK does
// not). HRESULTs print as their names (statusname.h).
#define COBJMACROS
#define INITGUID
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <d3d11.h>
#include <dxgi.h>

#include "m10_frame.h"
#include "statusname.h"

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

// ---------------------------------------------------------------- DXBC

// MD5's rounds over one 64-byte block.
static void md5_block(uint32_t s[4], const uint32_t x[16]) {
    static const uint32_t k[64] = {
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391};
    static const int r[64] = {7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9,  14, 20, 5, 9,
                              14, 20, 5, 9,  14, 20, 5, 9,  14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
                              4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21};
    uint32_t a = s[0], b = s[1], c = s[2], d = s[3];
    for (int i = 0; i < 64; i++) {
        uint32_t f;
        int g;
        if (i < 16) {
            f = (b & c) | (~b & d);
            g = i;
        } else if (i < 32) {
            f = (d & b) | (~d & c);
            g = (5 * i + 1) % 16;
        } else if (i < 48) {
            f = b ^ c ^ d;
            g = (3 * i + 5) % 16;
        } else {
            f = c ^ (b | ~d);
            g = (7 * i) % 16;
        }
        uint32_t t = d;
        d = c;
        c = b;
        uint32_t v = a + f + k[i] + x[g];
        b = b + ((v << r[i]) | (v >> (32 - r[i])));
        a = t;
    }
    s[0] += a;
    s[1] += b;
    s[2] += c;
    s[3] += d;
}

// The DXBC checksum of `n` bytes: MD5 with the length in bits as the first
// word of the last block and (n << 1) | 1 as its last word (DxilHash's
// ComputeHashRetail).
static void dxbc_hash(const uint8_t *data, uint32_t n, uint32_t out[4]) {
    uint32_t s[4] = {0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476};
    uint32_t full = n & ~63u, left = n - full;
    uint32_t x[16];
    for (uint32_t at = 0; at < full; at += 64) {
        memcpy(x, data + at, 64);
        md5_block(s, x);
    }
    uint8_t pad[128] = {0};
    if (left < 56) {
        x[0] = n << 3;
        memcpy((uint8_t *)x + 4, data + full, left);
        memset((uint8_t *)x + 4 + left, 0, 56 - left);
        ((uint8_t *)x)[4 + left] = 0x80;
        x[15] = (n << 1) | 1;
        md5_block(s, x);
    } else {
        memcpy(pad, data + full, left);
        pad[left] = 0x80;
        memcpy(x, pad, 64);
        md5_block(s, x);
        memset(x, 0, 64);
        x[0] = n << 3;
        x[15] = (n << 1) | 1;
        md5_block(s, x);
    }
    memcpy(out, s, 16);
}

// One signature element: name, semantic index, system value, register,
// mask and read-write mask.
typedef struct {
    const char *name;
    uint32_t index, sysval, reg;
    uint8_t mask, rw;
} Elem;

// An ISGN or OSGN chunk's data into `out`; its size.
static uint32_t signature(uint8_t *out, const Elem *e, uint32_t n) {
    uint32_t *w = (uint32_t *)out;
    w[0] = n;
    w[1] = 8;
    uint32_t strings = 8 + 24 * n;
    uint32_t at = strings;
    for (uint32_t i = 0; i < n; i++) {
        uint32_t *el = w + 2 + 6 * i;
        el[0] = at;
        el[1] = e[i].index;
        el[2] = e[i].sysval;
        el[3] = 3; // D3D_REGISTER_COMPONENT_FLOAT32
        el[4] = e[i].reg;
        el[5] = (uint32_t)e[i].mask | (uint32_t)e[i].rw << 8;
        size_t len = strlen(e[i].name) + 1;
        memcpy(out + at, e[i].name, len);
        at += (uint32_t)len;
    }
    while (at % 4)
        out[at++] = 0xAB;
    return at;
}

// A DXBC container of three chunks: ISGN, OSGN and SHDR. Returns its size.
static uint32_t container(uint8_t *out, const Elem *in, uint32_t nin, const Elem *outs, uint32_t nout,
                          const uint32_t *code, uint32_t ncode) {
    uint8_t chunk[3][512];
    uint32_t size[3];
    const char *tag[3] = {"ISGN", "OSGN", "SHDR"};
    size[0] = signature(chunk[0], in, nin);
    size[1] = signature(chunk[1], outs, nout);
    memcpy(chunk[2], code, 4 * ncode);
    size[2] = 4 * ncode;
    uint32_t header = 32 + 4 * 3, at = header;
    uint32_t *w = (uint32_t *)out;
    memcpy(out, "DXBC", 4);
    w[5] = 1;
    w[7] = 3;
    for (int i = 0; i < 3; i++) {
        w[8 + i] = at;
        memcpy(out + at, tag[i], 4);
        memcpy(out + at + 4, &size[i], 4);
        memcpy(out + at + 8, chunk[i], size[i]);
        at += 8 + size[i];
    }
    w[6] = at;
    dxbc_hash(out + 20, at - 20, w + 1);
    return at;
}

// SM 4.0 tokens (d3d10tokenizedprogramformat.hpp).
#define OP(code, len) ((uint32_t)(code) | (uint32_t)(len) << 24)
#define MOV 54
#define RET 62
#define DCL_INPUT 95
#define DCL_INPUT_PS 98
#define DCL_OUTPUT 101
#define DCL_OUTPUT_SIV 103
#define INTERP_LINEAR (2u << 11)
#define DST_O 0x001020F2u  // o#.xyzw
#define DCL_V 0x001010F2u  // v#.xyzw
#define SRC_V 0x00101E46u  // v#.xyzw

static uint8_t vs_blob[1024], ps_blob[1024];
static uint32_t vs_size, ps_size;

static void assemble(void) {
    static const uint32_t vs[] = {
        0x00010040, 26,                               // vs_4_0
        OP(DCL_INPUT, 3),      DCL_V, 0,              // dcl_input v0.xyzw
        OP(DCL_INPUT, 3),      DCL_V, 1,              // dcl_input v1.xyzw
        OP(DCL_OUTPUT_SIV, 4), DST_O, 0, 1,           // dcl_output_siv o0.xyzw, position
        OP(DCL_OUTPUT, 3),     DST_O, 1,              // dcl_output o1.xyzw
        OP(MOV, 5),            DST_O, 0, SRC_V, 0,    // mov o0, v0
        OP(MOV, 5),            DST_O, 1, SRC_V, 1,    // mov o1, v1
        OP(RET, 1),
    };
    static const uint32_t ps[] = {
        0x00000040, 14,                                      // ps_4_0
        OP(DCL_INPUT_PS, 3) | INTERP_LINEAR, DCL_V, 1,       // dcl_input_ps linear v1.xyzw
        OP(DCL_OUTPUT, 3),                   DST_O, 0,       // dcl_output o0.xyzw
        OP(MOV, 5),                          DST_O, 0, SRC_V, 1, // mov o0, v1
        OP(RET, 1),
    };
    static const Elem vs_in[] = {{"POSITION", 0, 0, 0, 0xF, 0xF}, {"COLOR", 0, 0, 1, 0xF, 0xF}};
    static const Elem vs_out[] = {{"SV_Position", 0, 1, 0, 0xF, 0}, {"COLOR", 0, 0, 1, 0xF, 0}};
    static const Elem ps_in[] = {{"SV_Position", 0, 1, 0, 0xF, 0}, {"COLOR", 0, 0, 1, 0xF, 0xF}};
    static const Elem ps_out[] = {{"SV_Target", 0, 0, 0, 0xF, 0}};
    vs_size = container(vs_blob, vs_in, 2, vs_out, 2, vs, sizeof vs / 4);
    ps_size = container(ps_blob, ps_in, 2, ps_out, 1, ps, sizeof ps / 4);
}

// ---------------------------------------------------------------- D3D11

typedef HRESULT(WINAPI *CreateDevice)(IDXGIAdapter *, D3D_DRIVER_TYPE, HMODULE, UINT, const D3D_FEATURE_LEVEL *, UINT,
                                      UINT, ID3D11Device **, D3D_FEATURE_LEVEL *, ID3D11DeviceContext **);
typedef HRESULT(WINAPI *CreateFactory)(REFIID, void **);

typedef struct {
    float pos[4], color[4];
} Vertex;

static ID3D11Device *dev;
static ID3D11DeviceContext *ctx;
static ID3D11VertexShader *vs;
static ID3D11PixelShader *ps;
static ID3D11InputLayout *layout;

static int setup_pipeline(void) {
    assemble();
    HRESULT hr = ID3D11Device_CreateVertexShader(dev, vs_blob, vs_size, NULL, &vs);
    if (FAILED(hr)) {
        FAIL("D-shaders: CreateVertexShader %s", hresult_name(hr));
        return 0;
    }
    hr = ID3D11Device_CreatePixelShader(dev, ps_blob, ps_size, NULL, &ps);
    if (FAILED(hr)) {
        FAIL("D-shaders: CreatePixelShader %s", hresult_name(hr));
        return 0;
    }
    D3D11_INPUT_ELEMENT_DESC el[2] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 0, D3D11_INPUT_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 16, D3D11_INPUT_PER_VERTEX_DATA, 0},
    };
    hr = ID3D11Device_CreateInputLayout(dev, el, 2, vs_blob, vs_size, &layout);
    if (FAILED(hr)) {
        FAIL("D-shaders: CreateInputLayout %s", hresult_name(hr));
        return 0;
    }
    // A changed checksum: Windows' runtime refuses the shader (observe).
    uint8_t bad[1024];
    memcpy(bad, ps_blob, ps_size);
    bad[4] ^= 1;
    ID3D11PixelShader *p2 = NULL;
    hr = ID3D11Device_CreatePixelShader(dev, bad, ps_size, NULL, &p2);
    printf("observe D-shaders: a changed checksum gives %s\n", hresult_name(hr));
    if (p2)
        ID3D11PixelShader_Release(p2);
    printf("check D-shaders: vertex shader %u bytes, pixel shader %u bytes, input layout\n", vs_size, ps_size);
    return 1;
}

// Clear `rtv`, draw the triangle into its w x h target.
static int draw(ID3D11RenderTargetView *rtv, int w, int h) {
    Vertex v[3];
    for (int i = 0; i < 3; i++) {
        double x, y;
        frame_corner(w, h, i, &x, &y);
        v[i].pos[0] = (float)(2.0 * x / w - 1.0);
        v[i].pos[1] = (float)(1.0 - 2.0 * y / h);
        v[i].pos[2] = 0.5f;
        v[i].pos[3] = 1.0f;
        for (int c = 0; c < 3; c++)
            v[i].color[c] = frame_corner_rgb[i][c];
        v[i].color[3] = 1.0f;
    }
    D3D11_BUFFER_DESC bd = {sizeof v, D3D11_USAGE_IMMUTABLE, D3D11_BIND_VERTEX_BUFFER, 0, 0, 0};
    D3D11_SUBRESOURCE_DATA init = {v, 0, 0};
    ID3D11Buffer *vb = NULL;
    HRESULT hr = ID3D11Device_CreateBuffer(dev, &bd, &init, &vb);
    if (FAILED(hr)) {
        FAIL("D-frame: CreateBuffer %s", hresult_name(hr));
        return 0;
    }
    UINT stride = sizeof(Vertex), offset = 0;
    D3D11_VIEWPORT vp = {0, 0, (float)w, (float)h, 0, 1};
    ID3D11DeviceContext_ClearRenderTargetView(ctx, rtv, frame_clear);
    ID3D11DeviceContext_OMSetRenderTargets(ctx, 1, &rtv, NULL);
    ID3D11DeviceContext_RSSetViewports(ctx, 1, &vp);
    ID3D11DeviceContext_IASetInputLayout(ctx, layout);
    ID3D11DeviceContext_IASetPrimitiveTopology(ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ID3D11DeviceContext_IASetVertexBuffers(ctx, 0, 1, &vb, &stride, &offset);
    ID3D11DeviceContext_VSSetShader(ctx, vs, NULL, 0);
    ID3D11DeviceContext_PSSetShader(ctx, ps, NULL, 0);
    ID3D11DeviceContext_Draw(ctx, 3, 0);
    ID3D11Buffer_Release(vb);
    return 1;
}

// Copy `tex` (w x h, 32-bit RGBA or BGRA) to a staging texture, map it and
// compare.
static void read_back(const char *what, ID3D11Texture2D *tex, int w, int h, int bgra) {
    D3D11_TEXTURE2D_DESC td;
    ID3D11Texture2D_GetDesc(tex, &td);
    td.Usage = D3D11_USAGE_STAGING;
    td.BindFlags = 0;
    td.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    td.MiscFlags = 0;
    ID3D11Texture2D *staging = NULL;
    HRESULT hr = ID3D11Device_CreateTexture2D(dev, &td, NULL, &staging);
    if (FAILED(hr)) {
        FAIL("%s: staging CreateTexture2D %s", what, hresult_name(hr));
        return;
    }
    ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)staging, (ID3D11Resource *)tex);
    D3D11_MAPPED_SUBRESOURCE m;
    hr = ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)staging, 0, D3D11_MAP_READ, 0, &m);
    if (FAILED(hr)) {
        FAIL("%s: Map %s", what, hresult_name(hr));
    } else {
        failures += frame_check(what, m.pData, (int)m.RowPitch, w, h, 0.5, bgra ? 2 : 0, 1, bgra ? 0 : 2);
        ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)staging, 0);
    }
    ID3D11Texture2D_Release(staging);
}

static void headless(void) {
    const int w = 64, h = 64;
    D3D11_TEXTURE2D_DESC td = {w, h, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT,
                               D3D11_BIND_RENDER_TARGET, 0, 0};
    ID3D11Texture2D *rt = NULL;
    ID3D11RenderTargetView *rtv = NULL;
    HRESULT hr = ID3D11Device_CreateTexture2D(dev, &td, NULL, &rt);
    if (SUCCEEDED(hr))
        hr = ID3D11Device_CreateRenderTargetView(dev, (ID3D11Resource *)rt, NULL, &rtv);
    if (FAILED(hr)) {
        FAIL("D-frame: render target %s", hresult_name(hr));
        return;
    }
    if (draw(rtv, w, h))
        read_back("D-frame", rt, w, h, 0);
    ID3D11RenderTargetView_Release(rtv);
    ID3D11Texture2D_Release(rt);
}

static void windowed(IDXGIFactory1 *factory) {
    const int w = 128, h = 128;
    HWND hwnd = frame_window(L"m10_d3d11_triangle", w, h);
    if (!hwnd) {
        FAIL("D-window: CreateWindowExW %lu", GetLastError());
        return;
    }
    frame_pump();
    DXGI_SWAP_CHAIN_DESC sd = {0};
    sd.BufferDesc.Width = w;
    sd.BufferDesc.Height = h;
    sd.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.SampleDesc.Count = 1;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.BufferCount = 2;
    sd.OutputWindow = hwnd;
    sd.Windowed = TRUE;
    sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    IDXGISwapChain *sc = NULL;
    HRESULT hr = IDXGIFactory1_CreateSwapChain(factory, (IUnknown *)dev, &sd, &sc);
    if (FAILED(hr)) {
        FAIL("D-window: CreateSwapChain %s", hresult_name(hr));
        DestroyWindow(hwnd);
        return;
    }
    ID3D11Texture2D *back = NULL;
    ID3D11RenderTargetView *rtv = NULL;
    hr = IDXGISwapChain_GetBuffer(sc, 0, &IID_ID3D11Texture2D, (void **)&back);
    if (SUCCEEDED(hr))
        hr = ID3D11Device_CreateRenderTargetView(dev, (ID3D11Resource *)back, NULL, &rtv);
    if (FAILED(hr)) {
        FAIL("D-window: back buffer %s", hresult_name(hr));
    } else if (draw(rtv, w, h)) {
        read_back("D-window", back, w, h, 0);
        int presented = 0;
        for (int i = 0; i < 5; i++) {
            if (i)
                draw(rtv, w, h);
            hr = IDXGISwapChain_Present(sc, 1, 0);
            if (FAILED(hr)) {
                FAIL("D-window: Present %d %s", i, hresult_name(hr));
                break;
            }
            presented++;
            frame_pump();
        }
        if (presented == 5)
            printf("check D-window: five frames presented\n");
    }
    if (rtv)
        ID3D11RenderTargetView_Release(rtv);
    if (back)
        ID3D11Texture2D_Release(back);
    ID3D11DeviceContext_ClearState(ctx);
    IDXGISwapChain_Release(sc);
    DestroyWindow(hwnd);
}

int main(int argc, char **argv) {
    int window = argc > 1 && !strcmp(argv[1], "window");
    HMODULE d3d11 = LoadLibraryW(L"d3d11.dll"), dxgi = LoadLibraryW(L"dxgi.dll");
    CreateDevice create_device = d3d11 ? (CreateDevice)(void *)GetProcAddress(d3d11, "D3D11CreateDevice") : NULL;
    CreateFactory create_factory = dxgi ? (CreateFactory)(void *)GetProcAddress(dxgi, "CreateDXGIFactory1") : NULL;
    if (!create_device || !create_factory) {
        FAIL("D-load: d3d11.dll or dxgi.dll missing (minwine: run cargo xtask dxvk-stage)");
        return failures;
    }
    printf("check D-load: D3D11CreateDevice and CreateDXGIFactory1\n");

    IDXGIFactory1 *factory = NULL;
    HRESULT hr = create_factory(&IID_IDXGIFactory1, (void **)&factory);
    if (FAILED(hr)) {
        FAIL("D-adapter: CreateDXGIFactory1 %s", hresult_name(hr));
        return failures;
    }
    IDXGIAdapter1 *adapter = NULL;
    if (IDXGIFactory1_EnumAdapters1(factory, 0, &adapter) != S_OK) {
        FAIL("D-adapter: no adapter");
        return failures;
    }
    DXGI_ADAPTER_DESC1 ad;
    IDXGIAdapter1_GetDesc1(adapter, &ad);
    IDXGIOutput *output = NULL;
    int outputs = 0;
    while (IDXGIAdapter1_EnumOutputs(adapter, outputs, &output) == S_OK) {
        IDXGIOutput_Release(output);
        outputs++;
    }
    printf("observe D-adapter: \"%ls\", vendor 0x%04x, %d output(s)\n", ad.Description, ad.VendorId, outputs);
    if (!ad.AdapterLuid.LowPart && !ad.AdapterLuid.HighPart)
        FAIL("D-adapter: the adapter's LUID is zero");
    else if (!outputs)
        FAIL("D-adapter: no output");
    else
        printf("check D-adapter: an adapter with a LUID and an output\n");

    D3D_FEATURE_LEVEL fl = 0;
    hr = create_device(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &dev, &fl, &ctx);
    const char *driver = "hardware";
    if (FAILED(hr)) {
        hr = create_device(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &dev, &fl, &ctx);
        driver = "WARP";
    }
    if (FAILED(hr) || fl < D3D_FEATURE_LEVEL_10_0) {
        FAIL("D-device: D3D11CreateDevice %s, feature level 0x%x", hresult_name(hr), fl);
        return failures;
    }
    printf("observe D-device: %s driver, feature level 0x%x\n", driver, fl);
    printf("check D-device: feature level 10_0 or above\n");

    if (setup_pipeline()) {
        if (window)
            windowed(factory);
        else
            headless();
    }

    if (layout)
        ID3D11InputLayout_Release(layout);
    if (ps)
        ID3D11PixelShader_Release(ps);
    if (vs)
        ID3D11VertexShader_Release(vs);
    ID3D11DeviceContext_Release(ctx);
    ID3D11Device_Release(dev);
    IDXGIAdapter1_Release(adapter);
    IDXGIFactory1_Release(factory);
    printf("%d failure(s)\n", failures);
    return failures;
}
