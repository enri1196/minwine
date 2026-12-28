// level: crt
//
// M11, D1506: D3DReflect over shaders that Microsoft's compiler made. The other
// tests assemble their containers with the layouts minwine infers; these are what games
// have. The program reflects the containers of m11_d3dreflect_shaders.h and compares what
// the reflection says with what Windows' says; `all` prints each line that differs. Where
// there is a compiler, on Windows, it then compiles the sources below and prints each
// container and all that its reflection says: the header is that output.
#define COBJMACROS
#define D3D_COMPILER_VERSION 47
#include <windows.h>
#include <d3d11shader.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

typedef HRESULT(WINAPI *Reflect)(const void *, SIZE_T, REFIID, void **);
typedef HRESULT(WINAPI *Compile)(const void *, SIZE_T, const char *, const void *, void *, const char *, const char *,
                                 UINT, UINT, ID3DBlob **, ID3DBlob **);
typedef HRESULT(WINAPI *Strip)(const void *, SIZE_T, UINT, ID3DBlob **);
static const GUID iid_reflection = {0x8d536ca1, 0x0cca, 0x4956, {0xa8, 0x37, 0x78, 0x69, 0x63, 0x75, 0x55, 0x84}};
static Reflect reflect;
static int failures;

#include "m11_d3dreflect_shaders.h"

static char text[1 << 18];
static size_t used;
static __attribute__((format(printf, 1, 2))) void say(const char *f, ...) {
    va_list a;
    va_start(a, f);
    used += (size_t)vsnprintf(text + used, sizeof text - used, f, a);
    va_end(a);
}
static const char *name_of(const char *s) { return s ? s : "(null)"; }

static void say_type(ID3D11ShaderReflectionType *t, const char *member, int depth) {
    D3D11_SHADER_TYPE_DESC d = {0};
    const HRESULT hr = t->lpVtbl->GetDesc(t, &d);
    if (FAILED(hr)) return say("%*stype %s %08lx\n", depth * 2, "", member, (unsigned long)hr);
    say("%*stype %s: %d %d %ux%u elements %u members %u at %u %s, interfaces %u\n", depth * 2, "", member, d.Class, d.Type,
        d.Rows, d.Columns, d.Elements, d.Members, d.Offset, name_of(d.Name), t->lpVtbl->GetNumInterfaces(t));
    D3D11_SHADER_TYPE_DESC of = {0};
    ID3D11ShaderReflectionType *base = t->lpVtbl->GetBaseClass(t), *sub = t->lpVtbl->GetSubType(t);
    if (base && SUCCEEDED(base->lpVtbl->GetDesc(base, &of))) say("%*sbase %s\n", depth * 2, "", name_of(of.Name));
    if (sub && SUCCEEDED(sub->lpVtbl->GetDesc(sub, &of))) say("%*ssub %s\n", depth * 2, "", name_of(of.Name));
    for (UINT i = 0; i < t->lpVtbl->GetNumInterfaces(t); i++) {
        ID3D11ShaderReflectionType *one = t->lpVtbl->GetInterfaceByIndex(t, i);
        if (one && SUCCEEDED(one->lpVtbl->GetDesc(one, &of))) say("%*sinterface %u %s\n", depth * 2, "", i, name_of(of.Name));
    }
    if (depth < 6)
        for (UINT i = 0; i < d.Members; i++)
            say_type(t->lpVtbl->GetMemberTypeByIndex(t, i), name_of(t->lpVtbl->GetMemberTypeName(t, i)), depth + 1);
}
static void say_buffer(ID3D11ShaderReflectionConstantBuffer *b) {
    D3D11_SHADER_BUFFER_DESC d = {0};
    const HRESULT hr = b->lpVtbl->GetDesc(b, &d);
    if (FAILED(hr)) return say("buffer %08lx\n", (unsigned long)hr);
    say("buffer %s: type %d variables %u size %u flags %x\n", name_of(d.Name), d.Type, d.Variables, d.Size, d.uFlags);
    for (UINT i = 0; i < d.Variables; i++) {
        ID3D11ShaderReflectionVariable *v = b->lpVtbl->GetVariableByIndex(b, i);
        D3D11_SHADER_VARIABLE_DESC w = {0};
        if (FAILED(v->lpVtbl->GetDesc(v, &w))) {
            say(" variable fails\n");
            continue;
        }
        say(" variable %s: at %u size %u flags %x texture %x %x sampler %x %x slots %x %x %x default", name_of(w.Name),
            w.StartOffset, w.Size, w.uFlags, w.StartTexture, w.TextureSize, w.StartSampler, w.SamplerSize,
            v->lpVtbl->GetInterfaceSlot(v, 0), v->lpVtbl->GetInterfaceSlot(v, 1), v->lpVtbl->GetInterfaceSlot(v, 2));
        if (!w.DefaultValue) say(" none");
        for (UINT k = 0; w.DefaultValue && k < w.Size; k++) say("%s%02x", k % 4 ? "" : " ", ((BYTE *)w.DefaultValue)[k]);
        say("\n");
        say_type(v->lpVtbl->GetType(v), "it", 1);
    }
}
/// How the types of the variables are to each other, for a shader with classes.
static void say_relations(ID3D11ShaderReflection *r, UINT buffers) {
    ID3D11ShaderReflectionType *types[12];
    UINT n = 0;
    for (UINT i = 0; i < buffers; i++) {
        D3D11_SHADER_BUFFER_DESC d = {0};
        ID3D11ShaderReflectionConstantBuffer *b = r->lpVtbl->GetConstantBufferByIndex(r, i);
        b->lpVtbl->GetDesc(b, &d);
        for (UINT k = 0; k < d.Variables && n < 10; k++) {
            ID3D11ShaderReflectionVariable *v = b->lpVtbl->GetVariableByIndex(b, k);
            types[n++] = v->lpVtbl->GetType(v);
        }
    }
    if (n) types[n] = types[n - 1]->lpVtbl->GetMemberTypeByIndex(types[n - 1], 0), n++;
    for (UINT i = 0; i < n; i++)
        for (UINT k = 0; k < n; k++) {
            ID3D11ShaderReflectionType *a = types[i], *b = types[k];
            say("%s%x/%x/%x", k ? " " : "types", (unsigned)a->lpVtbl->IsEqual(a, b), (unsigned)a->lpVtbl->IsOfType(a, b),
                (unsigned)a->lpVtbl->ImplementsInterface(a, b));
            if (k + 1 == n) say("\n");
        }
}
typedef HRESULT(STDMETHODCALLTYPE *Parameter)(ID3D11ShaderReflection *, UINT, D3D11_SIGNATURE_PARAMETER_DESC *);
static void say_parameters(ID3D11ShaderReflection *r, const char *which, Parameter get, UINT n) {
    for (UINT i = 0; i < n; i++) {
        D3D11_SIGNATURE_PARAMETER_DESC p = {0};
        const HRESULT hr = get(r, i, &p);
        say("%s %08lx %s%u: register %x value %d type %d mask %x %x stream %u precision %d\n", which, (unsigned long)hr,
            name_of(p.SemanticName), p.SemanticIndex, p.Register, p.SystemValueType, p.ComponentType, p.Mask,
            p.ReadWriteMask, p.Stream, p.MinPrecision);
    }
}
/// All that the reflection of `code` says, in `text`.
static void describe(const void *code, SIZE_T size) {
    ID3D11ShaderReflection *r = NULL;
    D3D11_SHADER_DESC d = {0};
    used = 0, text[0] = 0;
    const HRESULT hr = reflect(code, size, &iid_reflection, (void **)&r);
    say("reflect %08lx\n", (unsigned long)hr);
    if (FAILED(hr)) return;
    say("desc %08lx\n", (unsigned long)r->lpVtbl->GetDesc(r, &d));
    say("version %x flags %x creator %s\n", d.Version, d.Flags, d.Creator ? "there" : "none");
    say("buffers %u bindings %u in %u out %u patch %u\n", d.ConstantBuffers, d.BoundResources, d.InputParameters,
        d.OutputParameters, d.PatchConstantParameters);
    say("instructions %u temps %u arrays %u defs %u dcls %u\n", d.InstructionCount, d.TempRegisterCount, d.TempArrayCount,
        d.DefCount, d.DclCount);
    say("texture normal %u load %u comp %u bias %u gradient %u store %u\n", d.TextureNormalInstructions,
        d.TextureLoadInstructions, d.TextureCompInstructions, d.TextureBiasInstructions, d.TextureGradientInstructions,
        d.cTextureStoreInstructions);
    say("float %u int %u uint %u static %u dynamic %u macro %u array %u cut %u emit %u\n", d.FloatInstructionCount,
        d.IntInstructionCount, d.UintInstructionCount, d.StaticFlowControlCount, d.DynamicFlowControlCount,
        d.MacroInstructionCount, d.ArrayInstructionCount, d.CutInstructionCount, d.EmitInstructionCount);
    say("gs topology %d most %u primitive %d instances %u\n", d.GSOutputTopology, d.GSMaxOutputVertexCount,
        d.InputPrimitive, d.cGSInstanceCount);
    say("points %u hs %d %d domain %d barriers %u interlocked %u\n", d.cControlPoints, d.HSOutputPrimitive,
        d.HSPartitioning, d.TessellatorDomain, d.cBarrierInstructions, d.cInterlockedInstructions);
    enum D3D_FEATURE_LEVEL level = 0;
    UINT x = 9, y = 9, z = 9;
    const HRESULT hl = r->lpVtbl->GetMinFeatureLevel(r, &level);
    say("mov %u movc %u conversion %u bitwise %u gs-in %d per-sample %d slots %u\n", r->lpVtbl->GetMovInstructionCount(r),
        r->lpVtbl->GetMovcInstructionCount(r), r->lpVtbl->GetConversionInstructionCount(r),
        r->lpVtbl->GetBitwiseInstructionCount(r), r->lpVtbl->GetGSInputPrimitive(r), r->lpVtbl->IsSampleFrequencyShader(r),
        r->lpVtbl->GetNumInterfaceSlots(r));
    const UINT product = r->lpVtbl->GetThreadGroupSize(r, &x, &y, &z);
    say("level %08lx %x group %u: %u %u %u requires %llx\n", (unsigned long)hl, level, product, x, y, z,
        (unsigned long long)r->lpVtbl->GetRequiresFlags(r));
    for (UINT i = 0; i < d.BoundResources; i++) {
        D3D11_SHADER_INPUT_BIND_DESC b = {0};
        const HRESULT hb = r->lpVtbl->GetResourceBindingDesc(r, i, &b);
        say("binding %08lx %s: type %d at %u count %u flags %x returns %d dimension %d samples %x\n", (unsigned long)hb,
            name_of(b.Name), b.Type, b.BindPoint, b.BindCount, b.uFlags, b.ReturnType, b.Dimension, b.NumSamples);
    }
    say_parameters(r, "in", r->lpVtbl->GetInputParameterDesc, d.InputParameters);
    say_parameters(r, "out", r->lpVtbl->GetOutputParameterDesc, d.OutputParameters);
    say_parameters(r, "patch", r->lpVtbl->GetPatchConstantParameterDesc, d.PatchConstantParameters);
    for (UINT i = 0; i < d.ConstantBuffers; i++) say_buffer(r->lpVtbl->GetConstantBufferByIndex(r, i));
    if (r->lpVtbl->GetNumInterfaceSlots(r)) say_relations(r, d.ConstantBuffers);
    r->lpVtbl->Release(r);
}

// ------------------------------------------------------------ on Windows: compile

static const struct {
    const char *name, *target, *source;
} sources[] = {
    {"vs_5_0", "vs_5_0",
     "struct Light { float3 at; float power; float4 color[2]; }; struct Scene { Light lights[3]; int count; };\n"
     "cbuffer Frame : register(b1) { row_major float4x4 world; float4x3 view = {1,2,3,4,5,6,7,8,9,10,11,12}; Scene scene;\n"
     "  bool on = true; float2 unused; uint3 many[2]; };\n"
     "cbuffer Object { float4 tint = float4(0.5, 0.25, 0.125, 1); float scale; };\n"
     "struct Out { float4 p : SV_Position; float2 t : TEXCOORD0; nointerpolation uint i : BLEND2; float c : SV_ClipDistance1; };\n"
     "Out main(float3 p : POSITION, float2 t : TEXCOORD, uint id : SV_VertexID, int4 b : BLENDINDICES3) { Out o;\n"
     "  o.p = mul(float4(p, 1), world); if (on) o.p.xyz += mul(o.p, view); for (int i = 0; i < scene.count; i++)\n"
     "    o.p += scene.lights[i].color[1] * scene.lights[i].power; o.p = o.p * tint * scale; o.t = t; o.i = id ^ many[1].y ^ b.w;\n"
     "  o.c = p.x; return o; }"},
    {"ps_5_0", "ps_5_0",
     "Texture2D<float4> a : register(t2); Texture2DMS<int2, 4> ms; TextureCubeArray<unorm float> cube; SamplerState s;\n"
     "SamplerComparisonState cmp : register(s3); Texture2DArray<float> shadow; Buffer<uint> typed; ByteAddressBuffer raw;\n"
     "struct Item { float4 a; uint b; }; StructuredBuffer<Item> items : register(t9); tbuffer Tb { float4 fromTb[4]; };\n"
     "RWTexture2D<float4> target : register(u2);\n"
     "float4 main(float4 p : SV_Position, float2 t : TEXCOORD0, sample float w : W, bool f : SV_IsFrontFace) : SV_Target1 {\n"
     "  float4 c = a.Sample(s, t) + a.SampleBias(s, t, 1) + a.SampleGrad(s, t, 1, 2) + a.Load(int3(1, 2, 0));\n"
     "  c += shadow.SampleCmp(cmp, float3(t, 1), w) + cube.Sample(s, float4(1, 2, 3, 4)) + ms.Load(int2(1, 2), 3).xyxy;\n"
     "  c += typed[3] + raw.Load(4) + items[2].b + fromTb[(uint)w]; target[uint2(1, 2)] = c; if (f) discard; return c; }"},
    {"ps_5_0 classes", "ps_5_0",
     "interface Base { float4 color(float2 t); }; class One : Base { float4 k; float4 color(float2 t) { return k * t.xyxy; } };\n"
     "class Two : One { float m; Texture2D tex; float4 color(float2 t) { return m + k; } };\n"
     "interface Other { float4 more(); }; class Three : Two, Other { float4 last; float4 more() { return last; } };\n"
     "cbuffer C { One one; Two two; Three three; One another; float4 k4; }; Base what; Base more[2]; Other other;\n"
     "float4 main(float2 t : T) : SV_Target { return what.color(t) + more[1].color(t) + other.more() + another.k + k4 + three.last; }"},
    {"cs_5_0", "cs_5_0",
     "struct S { float a; int b[3]; }; RWStructuredBuffer<S> rw; AppendStructuredBuffer<uint> app; ConsumeStructuredBuffer<uint> con;\n"
     "RWByteAddressBuffer raw : register(u5); groupshared uint shared_one[4]; RWStructuredBuffer<uint> counted;\n"
     "[numthreads(8, 4, 2)] void main(uint3 id : SV_DispatchThreadID, uint g : SV_GroupIndex) { uint was;\n"
     "  InterlockedAdd(shared_one[g & 3], 1); GroupMemoryBarrierWithGroupSync(); raw.InterlockedOr(4, id.x, was);\n"
     "  rw[id.x].b[1] = was; app.Append(con.Consume()); counted[counted.IncrementCounter()] = 1; double d = id.x; rw[id.x].a = (float)(d * 2); }"},
    {"gs_5_0", "gs_5_0",
     "struct V { float4 p : SV_Position; uint l : SV_RenderTargetArrayIndex; };\n"
     "struct W { float2 u : EXTRA; }; [maxvertexcount(6)] [instance(3)]\n"
     "void main(triangle float4 p[3] : P, uint id : SV_GSInstanceID, inout PointStream<V> a, inout PointStream<W> b) {\n"
     "  V v; W w; for (uint i = 0; i < 3; i++) { v.p = p[i]; v.l = id; a.Append(v); w.u = p[i].xy; b.Append(w); } a.RestartStrip(); }"},
    {"hs_5_0", "hs_5_0",
     "struct C { float e[3] : SV_TessFactor; float i : SV_InsideTessFactor; float3 n : NORMAL; }; struct P { float3 p : POS; };\n"
     "C patch(InputPatch<P, 4> p) { C c; c.e[0] = c.e[1] = c.e[2] = p[3].p.x; c.i = 2; c.n = p[0].p; return c; }\n"
     "[domain(\"tri\")] [partitioning(\"fractional_odd\")] [outputtopology(\"triangle_cw\")] [outputcontrolpoints(3)]\n"
     "[patchconstantfunc(\"patch\")] P main(InputPatch<P, 4> p, uint i : SV_OutputControlPointID) { P o; o.p = p[i].p * 2; return o; }"},
    {"ds_5_0", "ds_5_0",
     "struct C { float e[3] : SV_TessFactor; float i : SV_InsideTessFactor; float3 n : NORMAL; }; struct P { float3 p : POS; };\n"
     "[domain(\"tri\")] float4 main(C c, float3 w : SV_DomainLocation, const OutputPatch<P, 3> p) : SV_Position {\n"
     "  return float4(p[0].p * w.x + p[1].p * w.y + p[2].p * w.z + c.n, 1); }"},
    {"vs_4_0", "vs_4_0",
     "struct In { float4 a; float2x2 m; }; cbuffer Four { In in4[2]; float4 k = 3; float last; };\n"
     "float4 main(float4 p : POSITION, uint i : SV_InstanceID) : SV_Position { return p * in4[i].a + mul(p.xy, in4[1].m).xyxy + k; }"},
    {"ps_4_0", "ps_4_0",
     "Texture2D a; Texture2D b[3]; SamplerState s; min16float4 tone; float4 main(float2 t : T, centroid min16float c : C) : SV_Target {\n"
     "  return a.Sample(s, t) * b[2].Sample(s, t) * c * tone; }"},
    {"ps_4_1", "ps_4_1",
     "TextureCubeArray a; SamplerState s; float4 main(float4 t : T, uint n : SV_SampleIndex) : SV_Target { return a.Sample(s, t) * n; }"},
    {"vs_4_0_level_9_1", "vs_4_0_level_9_1",
     "float4x4 world; float4 main(float4 p : POSITION) : SV_Position { return mul(p, world); }"},
    {"ps_5_0 outputs", "ps_5_0",
     "float4 main(linear noperspective centroid float4 p : SV_Position, uint c : SV_Coverage, out float d : SV_DepthGreaterEqual, out uint o : SV_Coverage,\n"
     "  out float4 two : SV_Target3) : sv_target0 { d = p.z; o = c; two = 2; return p; }"},
    {"ps_4_0 depth", "ps_4_0", "float main(float4 p : SV_Position) : SV_Depth { return p.z * 2; }"},
    {"ps_5_0 less", "ps_5_0",
     "RWBuffer<float> b : register(u1); [earlydepthstencil] void main(linear noperspective centroid float4 p : SV_Position, out float d : SV_DepthLessEqual) {\n"
     "  b[1] = p.x; d = p.z; }"},
    {"vs_5_0 uav", "vs_5_0",
     "RWTexture1D<float4> u : register(u9); float4 main(uint4 i : I, out float2 c : SV_CullDistance) : SV_Position {\n"
     "  double2 d = asdouble(i.xz, i.yw); u[3] = 1; c = 1; return float4((float2)(d / 3), 0, 1); }"},
    {"cs_5_0 load", "cs_5_0",
     "RWTexture2D<unorm float4> u; cbuffer Named { float3x4 m[2]; row_major float2x3 n; float h = 2; int2 i = {4, 5}; };\n"
     "[numthreads(1, 1, 1)] void main(uint3 i : SV_GroupID) { uint s; u[i.xy] = u[i.yx + 1] * m[1][2] + n[1].xyzz + h; u.GetDimensions(s, s); }"},
    {"vs_4_0_level_9_3", "vs_4_0_level_9_3", "float4 main(float4 p : POSITION) : SV_Position { return p; }"},
    {"ps_4_0_level_9_1", "ps_4_0_level_9_1",
     "Texture2D a; SamplerState s; float4 k; float4 main(float2 t : T) : SV_Target { return a.Sample(s, t) + k; }"},
    {"ps_4_0_level_9_3", "ps_4_0_level_9_3",
     "Texture2D a; SamplerState s; float4 main(float2 t : T) : SV_Target { return a.Sample(s, t); }"},
    {"vs_5_0 nothing", "vs_5_0", "float4 main(uint i : SV_VertexID) : SV_Position { return i; }"},
    {"vs_5_1", "vs_5_1",
     "struct K { float4 a; float3 b; }; cbuffer Five : register(b3, space2) { float4x4 world; K k; float4 end = 7; };\n"
     "ConstantBuffer<K> whole[4] : register(b8); float4 main(float4 p : POSITION, uint i : I) : SV_Position {\n"
     "  return mul(p, world) + k.b.xyzz + end + whole[2].a; }"},
    {"ps_5_1", "ps_5_1",
     "Texture2D all[] : register(t0, space1); SamplerState s : register(s1); RasterizerOrderedTexture2D<float4> o;\n"
     "float4 main(float2 t : T, nointerpolation uint i : I) : SV_Target { o[uint2(1, 1)] = 1; return all[NonUniformResourceIndex(i)].Sample(s, t); }"},
};
static void put_hex(const BYTE *b, SIZE_T n) {
    for (SIZE_T i = 0; i < n; i++) printf("%s%02x", i && i % 60 == 0 ? "\n" : "", b[i]);
    printf("\n");
}
static void one_shader(const char *name, const char *how, const BYTE *code, SIZE_T size) {
    describe(code, size);
    printf("== shader %s%s\n", name, how);
    put_hex(code, size);
    printf("== says\n%s", text);
    fflush(stdout);
}
/// D3DCOMPILE_ENABLE_UNBOUNDED_DESCRIPTOR_TABLES
enum { UNBOUNDED = 1 << 20 };
static int compile_all(HMODULE m) {
    Compile compile = (Compile)(void *)GetProcAddress(m, "D3DCompile");
    Strip strip = (Strip)(void *)GetProcAddress(m, "D3DStripShader");
    if (!compile || !strip) return 0; // minwine's has none.
    for (size_t i = 0; i < sizeof sources / sizeof *sources; i++) {
        ID3DBlob *code = NULL, *errors = NULL, *bare = NULL;
        const HRESULT hr = compile(sources[i].source, strlen(sources[i].source), NULL, NULL, NULL, "main", sources[i].target, UNBOUNDED,
                                   0, &code, &errors);
        if (FAILED(hr)) {
            printf("== fails %s %08lx\n%s\n", sources[i].name, (unsigned long)hr,
                   errors ? (char *)errors->lpVtbl->GetBufferPointer(errors) : "");
            continue;
        }
        const BYTE *at = code->lpVtbl->GetBufferPointer(code);
        const SIZE_T size = code->lpVtbl->GetBufferSize(code);
        one_shader(sources[i].name, "", at, size);
        // Without its reflection data, and without all that can go.
        for (UINT flags = 1; flags < 16; flags += 14) {
            const HRESULT hs = strip(at, size, flags, &bare);
            if (FAILED(hs)) printf("== strip %s %u: %08lx\n", sources[i].name, flags, (unsigned long)hs);
            else if (i < 2)
                one_shader(sources[i].name, flags == 1 ? " stripped" : " bare", bare->lpVtbl->GetBufferPointer(bare),
                           bare->lpVtbl->GetBufferSize(bare));
        }
    }
    printf("== end\n");
    fflush(stdout);
    return 0;
}

/// The lines of `got` that are not those of `want`: the first, or `all`.
static void differs(const char *got, const char *want, int all) {
    while (*got || *want) {
        const size_t g = strcspn(got, "\n"), w = strcspn(want, "\n");
        if (g != w || memcmp(got, want, g)) {
            printf("  got    %.*s\n  wanted %.*s\n", (int)g, got, (int)w, want);
            if (!all) return;
        }
        got += g + (got[g] != 0), want += w + (want[w] != 0);
    }
}

/// Types that are none. Windows does not survive NULL, nor an interface that a type does
/// not have.
static void nothing(void) {
    ID3D11ShaderReflection *r = NULL;
    for (size_t i = 0; i < sizeof shaders / sizeof *shaders; i++)
        if (!strcmp(shaders[i].name, "vs_5_0")) reflect(shaders[i].code, shaders[i].size, &iid_reflection, (void **)&r);
    if (!r) return;
    ID3D11ShaderReflectionVariable *v = r->lpVtbl->GetVariableByName(r, "world");
    ID3D11ShaderReflectionType *t = v->lpVtbl->GetType(v), *none = t->lpVtbl->GetMemberTypeByIndex(t, 999);
#define ASK(call, wanted)                                                                                              \
    do {                                                                                                               \
        const DWORD got = (DWORD)(call);                                                                               \
        printf("%s: %s\n", #call, got == (DWORD)(wanted) ? "ok" : "FAIL"), failures += got != (DWORD)(wanted);         \
    } while (0)
    ASK(t->lpVtbl->IsEqual(t, none), S_FALSE);
    ASK(none->lpVtbl->IsEqual(none, none), E_FAIL);
    ASK(none->lpVtbl->IsEqual(none, t), E_FAIL);
    ASK(none->lpVtbl->IsOfType(none, t), E_FAIL);
    ASK(none->lpVtbl->GetNumInterfaces(none), 0);
    ASK(none->lpVtbl->GetSubType(none) == none, 1);
    ASK(none->lpVtbl->GetBaseClass(none) == none, 1);
    ASK(none->lpVtbl->GetInterfaceByIndex(none, 0) == none, 1);
    ASK(t->lpVtbl->GetSubType(t) == none, 0);
    ASK(t->lpVtbl->GetSubType(t) == NULL, 1);
    ASK(t->lpVtbl->GetBaseClass(t) == none, 0);
    ASK(t->lpVtbl->GetBaseClass(t) == NULL, 1);
    ASK(t->lpVtbl->IsOfType(t, none), S_FALSE);
    ASK(t->lpVtbl->ImplementsInterface(t, none), S_FALSE);
    r->lpVtbl->Release(r);
}

int main(int argc, char **argv) {
    const int all = argc > 1 && !strcmp(argv[1], "all");
    HMODULE m = LoadLibraryA("d3dcompiler_47.dll");
    reflect = m ? (Reflect)(void *)GetProcAddress(m, "D3DReflect") : NULL;
    if (!reflect) return printf("FAIL no D3DReflect\n"), 1;
    for (size_t i = 0; i < sizeof shaders / sizeof *shaders; i++) {
        describe(shaders[i].code, shaders[i].size);
        const int ok = !strcmp(text, shaders[i].says);
        printf("%s: %s\n", shaders[i].name, ok ? "ok" : "FAIL");
        failures += !ok;
        if (!ok) differs(text, shaders[i].says, all);
    }
    nothing();
    printf("d3dreflect shaders: %s\n", failures ? "fail" : "pass");
    compile_all(m);
    return failures != 0;
}
