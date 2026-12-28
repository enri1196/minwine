// level: crt
//
// M11 (D807): D3DReflect over containers this program assembles, read back
// through ID3D11ShaderReflection and its constant buffer, variable and type
// interfaces. God of War (2018) imports D3DReflect alone from
// d3dcompiler_47.dll. The DLL is loaded at run time, so a System32 without
// it is a FAIL line, not a loader error.
//
// The RDEF and STAT chunks are assembled with the layouts minwine infers
// (nt_types::abi d3dcompiler.rs): on Windows, the lines below are its
// d3dcompiler_47's reading of them, which is the point of a native run.
//
//   check R-load     d3dcompiler_47.dll loads and exports D3DReflect
//   check R-vs       vs_5_0 with RDEF: GetDesc's version, creator and
//                    counts; the constant buffer "cb0" by index and name,
//                    its variables "world" (a struct of two float4s) and
//                    "tint", their types, members and offsets; the bindings
//                    "cb0" and "tex" by index and name; the input and output
//                    parameters; the min feature level
//   check R-cs       cs_5_0 without RDEF: GetThreadGroupSize 8 x 4 x 2,
//                    no constant buffers or bindings
//   check R-invalid  an index or name that matches nothing: the invalid
//                    objects' GetDesc is E_FAIL; a bad container, a NULL
//                    out pointer and another interface are refused
//
// Each check prints "observe" lines with the values and "FAIL <what>" where
// they differ from minwine's expectation.
#define COBJMACROS
#include <windows.h>
#include <d3d11shader.h>
#include <stdio.h>
#include <string.h>

#pragma clang diagnostic ignored "-Wunused-function" // m10_dxbc.h's triangle
#include "m10_dxbc.h"

typedef HRESULT(WINAPI *Reflect)(const void *, SIZE_T, REFIID, void **);

static const GUID iid_reflection = {0x8d536ca1, 0x0cca, 0x4956, {0xa8, 0x37, 0x78, 0x69, 0x63, 0x75, 0x55, 0x84}};
static const GUID iid_unknown = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};

static int failures;

static void fail(const char *what) {
    printf("FAIL %s\n", what);
    failures++;
}

static void expect_u(const char *what, unsigned got, unsigned want) {
    printf("observe %s %u\n", what, got);
    if (got != want)
        fail(what);
}

static void expect_s(const char *what, const char *got, const char *want) {
    printf("observe %s %s\n", what, got ? got : "(null)");
    if (!got || strcmp(got, want) != 0)
        fail(what);
}

static void expect_hr(const char *what, HRESULT got, HRESULT want) {
    printf("observe %s 0x%08lx\n", what, (unsigned long)got);
    if (got != want)
        fail(what);
}

// A little-endian word writer over a byte buffer.
typedef struct {
    uint8_t *b;
    uint32_t at;
} W;

static void w32(W *w, uint32_t v) {
    memcpy(w->b + w->at, &v, 4);
    w->at += 4;
}

static void w16(W *w, uint16_t v) {
    memcpy(w->b + w->at, &v, 2);
    w->at += 2;
}

static uint32_t wstr(W *w, const char *s) {
    uint32_t at = w->at;
    size_t n = strlen(s) + 1;
    memcpy(w->b + w->at, s, n);
    w->at += (uint32_t)n;
    return at;
}

// A shader model 5 RDEF: constant buffer "cb0" (48 bytes) with "world" (a
// struct S { float4 a; float4 b; }, offset 0) and "tint" (float4, offset
// 32); bindings "cb0" (constant buffer, slot 0) and "tex" (Texture2D of
// float4, slot 3); creator "minwine probe". Its size.
static uint32_t rdef(uint8_t *out) {
    // Layout: header 28, RD11 32, cb 24, 2 bindings of 32, 2 variables of
    // 40, 2 types of 36, 2 members of 12, then the strings.
    const uint32_t cb_at = 60, bind_at = cb_at + 24, var_at = bind_at + 64, float4_at = var_at + 80;
    const uint32_t struct_at = float4_at + 36, member_at = struct_at + 36, str_at = member_at + 24;
    W s = {out, str_at};
    uint32_t creator = wstr(&s, "minwine probe"), cb0 = wstr(&s, "cb0"), tex = wstr(&s, "tex");
    uint32_t world = wstr(&s, "world"), tint = wstr(&s, "tint"), float4 = wstr(&s, "float4"), sname = wstr(&s, "S");
    uint32_t ma = wstr(&s, "a"), mb = wstr(&s, "b");
    while (s.at % 4)
        out[s.at++] = 0xAB;
    W w = {out, 0};
    w32(&w, 1), w32(&w, cb_at), w32(&w, 2), w32(&w, bind_at);
    w16(&w, 0x0500), w16(&w, 0xFFFE); // 5.0, vertex
    w32(&w, 0x100), w32(&w, creator);
    memcpy(out + w.at, "RD11", 4), w.at += 4;
    w32(&w, 60), w32(&w, 24), w32(&w, 32), w32(&w, 40), w32(&w, 36), w32(&w, 12), w32(&w, 0);
    // cb0: name, 2 variables, at var_at, 48 bytes, flags 0, D3D_CT_CBUFFER.
    w32(&w, cb0), w32(&w, 2), w32(&w, var_at), w32(&w, 48), w32(&w, 0), w32(&w, 0);
    // Bindings: name, type, return type, dimension, samples, point, count,
    // flags.
    w32(&w, cb0), w32(&w, 0 /* D3D_SIT_CBUFFER */), w32(&w, 0), w32(&w, 0), w32(&w, 0), w32(&w, 0), w32(&w, 1),
        w32(&w, 1 /* D3D_SIF_USERPACKED */);
    w32(&w, tex), w32(&w, 2 /* D3D_SIT_TEXTURE */), w32(&w, 5 /* D3D_RETURN_TYPE_FLOAT */),
        w32(&w, 4 /* D3D_SRV_DIMENSION_TEXTURE2D */), w32(&w, 0xFFFFFFFF), w32(&w, 3), w32(&w, 1),
        w32(&w, 0xC /* D3D_SIF_TEXTURE_COMPONENTS */);
    // Variables: name, offset, size, flags (D3D_SVF_USED), type, default;
    // start texture, texture size, start sampler, sampler size.
    w32(&w, world), w32(&w, 0), w32(&w, 32), w32(&w, 2), w32(&w, struct_at), w32(&w, 0);
    w32(&w, 0xFFFFFFFF), w32(&w, 0), w32(&w, 0xFFFFFFFF), w32(&w, 0);
    w32(&w, tint), w32(&w, 32), w32(&w, 16), w32(&w, 2), w32(&w, float4_at), w32(&w, 0);
    w32(&w, 0xFFFFFFFF), w32(&w, 0), w32(&w, 0xFFFFFFFF), w32(&w, 0);
    // Types: class, type, rows, columns, elements, members, member offset;
    // four unknown words; name.
    w16(&w, 1 /* D3D_SVC_VECTOR */), w16(&w, 3 /* D3D_SVT_FLOAT */), w16(&w, 1), w16(&w, 4), w16(&w, 0), w16(&w, 0);
    w32(&w, 0), w32(&w, 0), w32(&w, 0), w32(&w, 0), w32(&w, 0), w32(&w, float4);
    w16(&w, 5 /* D3D_SVC_STRUCT */), w16(&w, 0 /* D3D_SVT_VOID */), w16(&w, 1), w16(&w, 8), w16(&w, 0), w16(&w, 2);
    w32(&w, member_at), w32(&w, 0), w32(&w, 0), w32(&w, 0), w32(&w, 0), w32(&w, sname);
    // Members: name, type, offset.
    w32(&w, ma), w32(&w, float4_at), w32(&w, 0);
    w32(&w, mb), w32(&w, float4_at), w32(&w, 16);
    return s.at;
}

// A container of `n` chunks.
static uint32_t container(uint8_t *out, const char *const *tags, uint8_t *const *data, const uint32_t *sizes,
                          uint32_t n) {
    uint32_t at = 32 + 4 * n;
    uint32_t *w = (uint32_t *)out;
    memset(out, 0, at);
    memcpy(out, "DXBC", 4);
    w[5] = 1;
    w[7] = n;
    for (uint32_t i = 0; i < n; i++) {
        w[8 + i] = at;
        memcpy(out + at, tags[i], 4);
        memcpy(out + at + 4, &sizes[i], 4);
        memcpy(out + at + 8, data[i], sizes[i]);
        at += 8 + sizes[i];
    }
    w[6] = at;
    dxbc_hash(out + 20, at - 20, w + 1);
    return at;
}

static uint8_t vs[4096], cs[1024], chunks[4][1024];

static uint32_t build_vs(void) {
    static const uint32_t code[] = {
        0x00010050, 14,                                              // vs_5_0
        DXBC_OP(DXBC_DCL_INPUT, 3),      DXBC_DCL_V, 0,              // dcl_input v0.xyzw
        DXBC_OP(DXBC_DCL_OUTPUT_SIV, 4), DXBC_DST_O, 0, 1,           // dcl_output_siv o0, position
        DXBC_OP(DXBC_MOV, 5),            DXBC_DST_O, 0, DXBC_SRC_V, 0, // mov o0, v0
    };
    static const DxbcElem in[] = {{"POSITION", 0, 0, 0, 0xF, 0xF}, {"TEXCOORD", 1, 0, 1, 0x3, 0x3}};
    static const DxbcElem out[] = {{"SV_Position", 0, 1, 0, 0xF, 0}};
    uint32_t sizes[4];
    sizes[0] = rdef(chunks[0]);
    sizes[1] = dxbc_signature(chunks[1], in, 2);
    sizes[2] = dxbc_signature(chunks[2], out, 1);
    memcpy(chunks[3], code, sizeof code);
    sizes[3] = sizeof code;
    static const char *const tags[] = {"RDEF", "ISGN", "OSGN", "SHEX"};
    uint8_t *data[] = {chunks[0], chunks[1], chunks[2], chunks[3]};
    return container(vs, tags, data, sizes, 4);
}

static uint32_t build_cs(void) {
    static const uint32_t code[] = {
        0x00050050, 7,                    // cs_5_0
        DXBC_OP(155, 4), 8, 4, 2,         // dcl_thread_group 8, 4, 2
        DXBC_OP(DXBC_RET, 1),             // ret
    };
    uint32_t sizes[3] = {8, 8, sizeof code};
    memset(chunks[0], 0, 8);
    memset(chunks[1], 0, 8);
    chunks[0][4] = 8, chunks[1][4] = 8; // empty ISGN and OSGN: count 0, offset 8
    memcpy(chunks[2], code, sizeof code);
    static const char *const tags[] = {"ISGN", "OSGN", "SHEX"};
    uint8_t *data[] = {chunks[0], chunks[1], chunks[2]};
    return container(cs, tags, data, sizes, 3);
}

static void check_vs(Reflect reflect) {
    uint32_t size = build_vs();
    ID3D11ShaderReflection *r = NULL;
    HRESULT hr = reflect(vs, size, &iid_reflection, (void **)&r);
    expect_hr("vs.reflect", hr, S_OK);
    if (FAILED(hr) || !r)
        return;
    D3D11_SHADER_DESC d;
    memset(&d, 0xCC, sizeof d);
    expect_hr("vs.desc", r->lpVtbl->GetDesc(r, &d), S_OK);
    expect_u("vs.desc.version", d.Version, 0x00010050);
    expect_s("vs.desc.creator", d.Creator, "minwine probe");
    expect_u("vs.desc.flags", d.Flags, 0x100);
    expect_u("vs.desc.constant-buffers", d.ConstantBuffers, 1);
    expect_u("vs.desc.bound-resources", d.BoundResources, 2);
    expect_u("vs.desc.input-parameters", d.InputParameters, 2);
    expect_u("vs.desc.output-parameters", d.OutputParameters, 1);
    expect_u("vs.desc.instruction-count", d.InstructionCount, 0);

    ID3D11ShaderReflectionConstantBuffer *cb = r->lpVtbl->GetConstantBufferByIndex(r, 0);
    D3D11_SHADER_BUFFER_DESC bd;
    expect_hr("vs.cb0.desc", cb->lpVtbl->GetDesc(cb, &bd), S_OK);
    expect_s("vs.cb0.name", bd.Name, "cb0");
    expect_u("vs.cb0.variables", bd.Variables, 2);
    expect_u("vs.cb0.size", bd.Size, 48);
    expect_u("vs.cb0.by-name-same", r->lpVtbl->GetConstantBufferByName(r, "cb0") == cb, 1);

    ID3D11ShaderReflectionVariable *world = cb->lpVtbl->GetVariableByIndex(cb, 0);
    D3D11_SHADER_VARIABLE_DESC vd;
    expect_hr("vs.world.desc", world->lpVtbl->GetDesc(world, &vd), S_OK);
    expect_s("vs.world.name", vd.Name, "world");
    expect_u("vs.world.offset", vd.StartOffset, 0);
    expect_u("vs.world.size", vd.Size, 32);
    expect_u("vs.world.flags", vd.uFlags, 2);
    expect_u("vs.world.default-null", vd.DefaultValue == NULL, 1);
    expect_u("vs.world.start-texture", vd.StartTexture, 0xFFFFFFFF);
    expect_u("vs.world.buffer-same", world->lpVtbl->GetBuffer(world) == cb, 1);
    expect_u("vs.world.by-name-same", r->lpVtbl->GetVariableByName(r, "world") == world, 1);
    expect_u("vs.tint.by-cb-name-same",
             cb->lpVtbl->GetVariableByName(cb, "tint") == cb->lpVtbl->GetVariableByIndex(cb, 1), 1);

    ID3D11ShaderReflectionType *st = world->lpVtbl->GetType(world);
    D3D11_SHADER_TYPE_DESC td;
    expect_hr("vs.world.type.desc", st->lpVtbl->GetDesc(st, &td), S_OK);
    expect_u("vs.world.type.class", td.Class, D3D_SVC_STRUCT);
    expect_u("vs.world.type.members", td.Members, 2);
    expect_u("vs.world.type.columns", td.Columns, 8);
    expect_s("vs.world.type.name", td.Name, "S");
    expect_s("vs.world.type.member1-name", st->lpVtbl->GetMemberTypeName(st, 1), "b");
    ID3D11ShaderReflectionType *mb = st->lpVtbl->GetMemberTypeByIndex(st, 1);
    expect_hr("vs.world.type.member1.desc", mb->lpVtbl->GetDesc(mb, &td), S_OK);
    expect_u("vs.world.type.member1.class", td.Class, D3D_SVC_VECTOR);
    expect_u("vs.world.type.member1.type", td.Type, D3D_SVT_FLOAT);
    expect_u("vs.world.type.member1.columns", td.Columns, 4);
    expect_u("vs.world.type.member1.offset", td.Offset, 16);
    expect_s("vs.world.type.member1.name", td.Name, "float4");
    expect_u("vs.world.type.member-by-name-same", st->lpVtbl->GetMemberTypeByName(st, "b") == mb, 1);

    D3D11_SHADER_INPUT_BIND_DESC b;
    expect_hr("vs.binding1.desc", r->lpVtbl->GetResourceBindingDesc(r, 1, &b), S_OK);
    expect_s("vs.binding1.name", b.Name, "tex");
    expect_u("vs.binding1.type", b.Type, D3D_SIT_TEXTURE);
    expect_u("vs.binding1.point", b.BindPoint, 3);
    expect_u("vs.binding1.return-type", b.ReturnType, D3D_RETURN_TYPE_FLOAT);
    expect_u("vs.binding1.dimension", b.Dimension, D3D_SRV_DIMENSION_TEXTURE2D);
    expect_u("vs.binding1.flags", b.uFlags, 0xC);
    expect_hr("vs.binding.by-name", r->lpVtbl->GetResourceBindingDescByName(r, "cb0", &b), S_OK);
    expect_u("vs.binding.by-name.type", b.Type, D3D_SIT_CBUFFER);

    D3D11_SIGNATURE_PARAMETER_DESC p;
    expect_hr("vs.input1.desc", r->lpVtbl->GetInputParameterDesc(r, 1, &p), S_OK);
    expect_s("vs.input1.name", p.SemanticName, "TEXCOORD");
    expect_u("vs.input1.index", p.SemanticIndex, 1);
    expect_u("vs.input1.register", p.Register, 1);
    expect_u("vs.input1.mask", p.Mask, 3);
    expect_hr("vs.output0.desc", r->lpVtbl->GetOutputParameterDesc(r, 0, &p), S_OK);
    expect_s("vs.output0.name", p.SemanticName, "SV_Position");
    expect_u("vs.output0.system-value", p.SystemValueType, D3D_NAME_POSITION);

    D3D_FEATURE_LEVEL level = 0;
    expect_hr("vs.min-level", r->lpVtbl->GetMinFeatureLevel(r, &level), S_OK);
    printf("observe vs.min-level.value 0x%x\n", (unsigned)level);
    if (level != D3D_FEATURE_LEVEL_11_0)
        fail("vs.min-level.value");

    // R-invalid on this object.
    ID3D11ShaderReflectionConstantBuffer *none = r->lpVtbl->GetConstantBufferByIndex(r, 5);
    expect_u("invalid.cb-not-null", none != NULL, 1);
    if (none)
        expect_hr("invalid.cb.desc", none->lpVtbl->GetDesc(none, &bd), E_FAIL);
    ID3D11ShaderReflectionVariable *nv = r->lpVtbl->GetVariableByName(r, "nothing");
    expect_u("invalid.variable-not-null", nv != NULL, 1);
    if (nv)
        expect_hr("invalid.variable.desc", nv->lpVtbl->GetDesc(nv, &vd), E_FAIL);
    expect_hr("invalid.binding.index", r->lpVtbl->GetResourceBindingDesc(r, 9, &b), E_INVALIDARG);
    expect_hr("invalid.input.index", r->lpVtbl->GetInputParameterDesc(r, 9, &p), E_INVALIDARG);
    expect_u("vs.release", r->lpVtbl->Release(r), 0);
}

static void check_cs(Reflect reflect) {
    uint32_t size = build_cs();
    ID3D11ShaderReflection *r = NULL;
    HRESULT hr = reflect(cs, size, &iid_reflection, (void **)&r);
    expect_hr("cs.reflect", hr, S_OK);
    if (FAILED(hr) || !r)
        return;
    UINT x = 0, y = 0, z = 0;
    expect_u("cs.thread-group.total", r->lpVtbl->GetThreadGroupSize(r, &x, &y, &z), 64);
    expect_u("cs.thread-group.x", x, 8);
    expect_u("cs.thread-group.y", y, 4);
    expect_u("cs.thread-group.z", z, 2);
    D3D11_SHADER_DESC d;
    expect_hr("cs.desc", r->lpVtbl->GetDesc(r, &d), S_OK);
    expect_u("cs.desc.version", d.Version, 0x00050050);
    expect_u("cs.desc.constant-buffers", d.ConstantBuffers, 0);
    expect_u("cs.desc.bound-resources", d.BoundResources, 0);
    expect_u("cs.desc.creator-null", d.Creator == NULL, 1);
    r->lpVtbl->Release(r);
}

int main(void) {
    HMODULE m = LoadLibraryA("d3dcompiler_47.dll");
    Reflect reflect = m ? (Reflect)(void *)GetProcAddress(m, "D3DReflect") : NULL;
    printf("observe load %s\n", reflect ? "yes" : "no");
    if (!reflect) {
        fail("R-load");
        return 1;
    }
    check_vs(reflect);
    check_cs(reflect);
    void *out = (void *)1;
    uint8_t junk[64] = {0};
    // What Windows answers (native run D39, D1506): D3DERR_INVALIDCALL, and the place is
    // left as it is.
    expect_hr("invalid.container", reflect(junk, sizeof junk, &iid_reflection, &out), (HRESULT)0x8876086C);
    expect_u("invalid.container.out-kept", out == (void *)1, 1);
    uint32_t size = build_vs();
    expect_hr("invalid.null-out", reflect(vs, size, &iid_reflection, NULL), E_FAIL);
    expect_hr("invalid.interface", reflect(vs, size, &iid_unknown, &out), E_INVALIDARG);
    expect_u("invalid.interface.out-kept", out == (void *)1, 1);
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
