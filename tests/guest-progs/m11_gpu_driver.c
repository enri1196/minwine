// level: kernel32-only
// link: advapi32 user32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, The Last of Us Part I (D845 to D848): the display driver identity
// as a game sees it. It reads the display adapters' class keys
// (HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-...}\NNNN), then
// loads atiadlxx.dll as AMD GPU Services 6.1 does (atiadlxx.dll, else
// atiadlxy.dll; GetProcAddress of the 34 names AGS looks up;
// ADL2_Main_Control_Create with a malloc callback; the adapters, their
// UDID's VEN_/DEV_/REV_, the primary display, the versions and memory) and
// nvapi64.dll as an NVAPI client does (nvapi_QueryInterface by interface
// id). Each answer is compared with the class key it comes from. D849
// adds gdi32's D3DKMTEnumAdapters, D3DKMTEnumAdapters2 and
// D3DKMTQueryAdapterInfo (each answer against its class key, and the bad
// arguments), and CallNtPowerInformation's processor clock records.
//
// Modes (the first argument):
//   host      print what the host's identity gives; no verdict, exit 0.
//   injected  the conformance identity of tests/conformance/m11_gpu_driver
//             (MINWINE_TEST_GPUS: an invented AMD card, an AMD iGPU, an
//             NVIDIA card under driver 565.77): every value is checked.
//   absent    m11_gpu_driver_absent's identity (an Intel card and an NVIDIA
//             card under nouveau): neither DLL is in System32.
//   amd       m11_gpu_driver_amd's identity (one invented AMD card):
//             atiadlxx.dll only.
//
// D856: DXVK_ENABLE_NVAPI is 1 in the environment exactly when nvapi64.dll
// is in System32 (injected), and absent otherwise (absent, amd).
//
// Self-checking (D49, oracle = no): Wine has neither DLL's identity, and no
// native AMD or NVIDIA run exists (GitHub's Windows runners have no GPU).
// The expected values are the ADL SDK's and NVAPI's headers' (structures,
// return codes, interface ids), D846's chosen Adrenalin release, and D847's
// version mapping. Prints "FAIL <what>" for each difference and exits with
// the failure count. Prints no address or host path.

#include "k32.h"

static int failures;
static int checking;

static void fail_if(int bad, const char *what) {
    if (checking && bad) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static int len(const char *s) {
    int n = 0;
    while (s[n])
        n++;
    return n;
}

static int eq(const char *a, const char *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

static int starts(const char *s, const char *p) {
    while (*p && *s == *p) {
        s++;
        p++;
    }
    return *p == 0;
}

static unsigned hexval(const char *s, int max) {
    unsigned v = 0;
    for (int i = 0; i < max; i++) {
        char c = s[i];
        int d = c >= '0' && c <= '9' ? c - '0' : c >= 'A' && c <= 'F' ? c - 'A' + 10 : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
        if (d < 0)
            break;
        v = v * 16 + d;
    }
    return v;
}

// The hex digits after `tag` in `s` (AGS's parse of the UDID).
static unsigned after(const char *s, const char *tag, int max) {
    for (; *s; s++)
        if (starts(s, tag))
            return hexval(s + len(tag), max);
    return 0xFFFFFFFF;
}

static void line(const char *label, const char *value) {
    out(label);
    out(" ");
    out(value);
    out("\n");
}

static void num(const char *label, long long v) {
    out(label);
    out(" ");
    dec(v);
    out("\n");
}

// ------------------------------------------------------------ class keys

typedef struct {
    char desc[128], version[64], hwid[512], location[64];
    unsigned long long memory;
    int has_memory;
} ClassKey;

static int class_key(int index, ClassKey *k) {
    char path[128];
    lstrcpyA(path, "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}\\0000");
    int n = len(path);
    path[n - 2] = '0' + index / 10 % 10;
    path[n - 1] = '0' + index % 10;
    HKEY h;
    if (RegOpenKeyExA(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &h) != 0)
        return 0;
    DWORD ty, size;
    size = sizeof k->desc;
    k->desc[0] = 0;
    RegQueryValueExA(h, "DriverDesc", 0, &ty, (BYTE *)k->desc, &size);
    size = sizeof k->version;
    k->version[0] = 0;
    RegQueryValueExA(h, "DriverVersion", 0, &ty, (BYTE *)k->version, &size);
    size = sizeof k->hwid;
    k->hwid[0] = 0;
    RegQueryValueExA(h, "HardwareID", 0, &ty, (BYTE *)k->hwid, &size);
    size = sizeof k->location;
    k->location[0] = 0;
    RegQueryValueExA(h, "LocationInformation", 0, &ty, (BYTE *)k->location, &size);
    size = sizeof k->memory;
    k->has_memory = RegQueryValueExA(h, "HardwareInformation.qwMemorySize", 0, &ty, (BYTE *)&k->memory, &size) == 0 && ty == REG_QWORD;
    // The key is read-only (D845).
    DWORD one = 1;
    LONG w = RegSetValueExA(h, "minwine-probe", 0, REG_DWORD, (BYTE *)&one, 4);
    fail_if(w != ERROR_ACCESS_DENIED, "class key writable");
    RegCloseKey(h);
    return 1;
}

static ClassKey keys[8];
static int nkeys, amd_keys, nvidia_keys;

static void read_class_keys(void) {
    while (nkeys < 8 && class_key(nkeys, &keys[nkeys])) {
        ClassKey *k = &keys[nkeys];
        out("class ");
        dec(nkeys);
        out(" \"");
        out(k->desc);
        out("\" version ");
        out(k->version);
        out(" id ");
        out(k->hwid);
        out(" location \"");
        out(k->location);
        out("\" memory-MiB ");
        if (k->has_memory)
            dec((long long)(k->memory >> 20));
        else
            out("-");
        out("\n");
        if (starts(k->hwid, "PCI\\VEN_1002"))
            amd_keys++;
        if (starts(k->hwid, "PCI\\VEN_10DE"))
            nvidia_keys++;
        nkeys++;
    }
    num("class-keys", nkeys);
}

// ------------------------------------------------------------ System32

static int in_system32(const char *name) {
    char path[MAX_PATH];
    UINT n = GetSystemDirectoryA(path, MAX_PATH);
    if (n == 0 || n > MAX_PATH - 20)
        return -1;
    path[n++] = '\\';
    for (const char *s = name; *s; s++)
        path[n++] = *s;
    path[n] = 0;
    WIN32_FIND_DATAA fd;
    HANDLE f = FindFirstFileA(path, &fd);
    int found = f != INVALID_HANDLE_VALUE;
    if (found)
        FindClose(f);
    // The directory's listing agrees with the lookup.
    path[n - len(name)] = '*';
    path[n - len(name) + 1] = 0;
    int listed = 0;
    f = FindFirstFileA(path, &fd);
    if (f != INVALID_HANDLE_VALUE) {
        do {
            if (lstrcmpiA(fd.cFileName, name) == 0)
                listed = 1;
        } while (FindNextFileA(f, &fd));
        FindClose(f);
    }
    fail_if(found != listed, "System32 listing and lookup disagree");
    return found;
}

// ------------------------------------------------------------ ADL

typedef void *(__stdcall *Malloc)(int);
typedef int (*Create)(Malloc, int, void **);
typedef int (*Destroy)(void *);
typedef int (*Count)(void *, int *);
typedef int (*InfoX2)(void *, void **);
typedef int (*InfoX4)(void *, int, int *, void **);
typedef int (*Memory)(void *, int, void *);
typedef int (*Versions)(void *, void *);
typedef int (*Any)(void);

static const char *const ADL_NAMES[] = {
    "ADL2_Main_Control_Create", "ADL2_Main_Control_Destroy", "ADL2_Adapter_NumberOfAdapters_Get",
    "ADL2_Adapter_AdapterInfoX2_Get", "ADL2_Adapter_AdapterInfoX4_Get", "ADL2_Adapter_MemoryInfo_Get",
    "ADL2_Adapter_MemoryInfo2_Get", "ADL2_Adapter_Graphic_Core_Info_Get", "ADL2_GcnAsicInfo_Get",
    "ADL2_Adapter_ASICFamilyType_Get", "ADL_Adapter_ObservedGameClockInfo_Get", "ADL2_Overdrive_Caps",
    "ADL2_Overdrive6_Capabilities_Get", "ADL2_Overdrive6_StateInfo_Get", "ADL2_OverdriveN_Capabilities_Get",
    "ADL2_OverdriveN_SystemClocks_Get", "ADL2_OverdriveN_MemoryClocks_Get", "ADL2_OverdriveN_PowerLimit_Get",
    "ADL2_OverdriveN_CapabilitiesX2_Get", "ADL2_OverdriveN_SystemClocksX2_Get", "ADL2_OverdriveN_MemoryClocksX2_Get",
    "ADL2_Overdrive8_Init_Setting_Get", "ADL2_Graphics_Versions_Get", "ADL2_Graphics_VersionsX2_Get",
    "ADL2_Display_DisplayMapConfig_Get", "ADL2_Display_SLSMapIndex_Get", "ADL2_Display_SLSMapConfig_Get",
    "ADL2_Display_Modes_Get", "ADL2_Display_SourceContentAttribute_Get", "ADL2_Display_SourceContentAttribute_Set",
    "ADL2_Display_DDCInfo2_Get", "ADL2_Display_DisplayInfo_Get", "ADL2_Display_FreeSync_Cap",
};

static int allocations;

static void *__stdcall adl_malloc(int size) {
    allocations++;
    return HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size);
}

#define INFO 0x624
static int i32at(const unsigned char *b, int at) {
    return b[at] | b[at + 1] << 8 | b[at + 2] << 16 | b[at + 3] << 24;
}

// AGS_MAKE_VERSION.
static unsigned ags_version(unsigned major, unsigned minor, unsigned patch) {
    return major << 22 | minor << 12 | patch;
}

// "26.11.2" as AGS_MAKE_VERSION.
static unsigned parse_version(const char *s) {
    unsigned part[3] = {0, 0, 0};
    for (int i = 0; i < 3 && *s; i++) {
        while (*s >= '0' && *s <= '9')
            part[i] = part[i] * 10 + (*s++ - '0');
        if (*s == '.')
            s++;
    }
    return ags_version(part[0], part[1], part[2]);
}

static void primary_display(char *name) {
    name[0] = 0;
    for (DWORD i = 0; i < 16; i++) {
        DISPLAY_DEVICEA dd;
        for (unsigned b = 0; b < sizeof dd; b++)
            ((volatile char *)&dd)[b] = 0;
        dd.cb = sizeof dd;
        if (!EnumDisplayDevicesA(0, i, &dd, 0))
            break;
        if (dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE) {
            lstrcpyA(name, dd.DeviceName);
            return;
        }
    }
}

static void adl(void) {
    HMODULE m = LoadLibraryA("atiadlxx.dll");
    if (!m)
        m = LoadLibraryA("atiadlxy.dll");
    DWORD e = GetLastError();
    check("adl-loaded", m != 0);
    fail_if((m != 0) != (amd_keys > 0), "atiadlxx.dll presence and the AMD class keys disagree");
    if (!m) {
        num("adl-load-error", e);
        fail_if(e != ERROR_MOD_NOT_FOUND, "LoadLibrary error");
        return;
    }
    FARPROC f[sizeof ADL_NAMES / sizeof *ADL_NAMES];
    int found = 0;
    for (unsigned i = 0; i < sizeof ADL_NAMES / sizeof *ADL_NAMES; i++)
        found += (f[i] = GetProcAddress(m, ADL_NAMES[i])) != 0;
    num("adl-names-found", found);
    fail_if(found != 33, "ADL names");
    fail_if(GetProcAddress(m, "ADL2_Adapter_Active_Get") != 0, "an unexported name found");
    Create create = (Create)f[0];
    Destroy destroy = (Destroy)f[1];
    void *ctx = 0;
    num("create-null-callback", create(0, 1, &ctx));
    fail_if(create(0, 1, &ctx) != -3, "create with no callback: ADL_ERR_INVALID_PARAM");
    fail_if(create(adl_malloc, 1, 0) != -9, "create with no context: ADL_ERR_NULL_POINTER");
    int r = create(adl_malloc, 1, &ctx);
    num("create", r);
    fail_if(r != 0 || !ctx, "create");
    int count = -1;
    fail_if(((Count)f[2])((void *)8, &count) != -2, "count on a bad context: ADL_ERR_NOT_INIT");
    fail_if(((Count)f[2])(ctx, 0) != -9, "count to NULL: ADL_ERR_NULL_POINTER");
    r = ((Count)f[2])(ctx, &count);
    num("adapters", count);
    fail_if(r != 0 || count != amd_keys, "adapter count is the AMD class keys'");
    unsigned char *info = 0;
    fail_if(((InfoX2)f[3])(ctx, 0) != -9, "AdapterInfoX2 to NULL");
    allocations = 0;
    r = ((InfoX2)f[3])(ctx, (void **)&info);
    fail_if(r != 0 || !info || allocations != 1, "AdapterInfoX2: one allocation by the callback");
    char primary[32];
    primary_display(primary);
    int amd = 0;
    for (int i = 0; r == 0 && i < count; i++) {
        unsigned char *a = info + i * INFO;
        const char *udid = (const char *)a + 8;
        unsigned ven = after(udid, "VEN_", 4), dev = after(udid, "DEV_", 4), rev = after(udid, "REV_", 2);
        out("adapter ");
        dec(i);
        out(" size ");
        hex(i32at(a, 0));
        out(" index ");
        dec(i32at(a, 4));
        out(" ven ");
        hex(ven);
        out(" dev ");
        hex(dev);
        out(" rev ");
        hex(rev);
        out(" bus ");
        dec(i32at(a, 0x108));
        out(" device ");
        dec(i32at(a, 0x10C));
        out(" function ");
        dec(i32at(a, 0x110));
        out(" vendor ");
        dec(i32at(a, 0x114));
        out(" present ");
        dec(i32at(a, 0x318));
        out(" exist ");
        dec(i32at(a, 0x31C));
        out(" name \"");
        out((const char *)a + 0x118);
        out("\" primary-display ");
        out(primary[0] && eq((const char *)a + 0x218, primary) ? "yes" : "no");
        out("\n");
        // The same adapter as the class key of its driver path.
        const char *path = (const char *)a + 0x320;
        int k = -1;
        if (starts(path, "\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}\\"))
            k = (int)hexval(path + len(path) - 4, 4);
        k = k >= 0 ? (k / 4096) * 1000 + (k / 256 % 16) * 100 + (k / 16 % 16) * 10 + k % 16 : -1;
        int matches = k >= 0 && k < nkeys && eq((const char *)a + 0x118, keys[k].desc) && starts(keys[k].hwid, "PCI\\VEN_1002") &&
                      after(keys[k].hwid, "DEV_", 4) == dev && after(keys[k].hwid, "REV_", 2) == rev;
        check("adapter-matches-its-class-key", matches);
        fail_if(!matches, "adapter and class key");
        fail_if(i32at(a, 0) != INFO || i32at(a, 4) != i || ven != 0x1002 || i32at(a, 0x114) != 1002, "adapter fields");
        fail_if(i32at(a, 0x318) != 1 || i32at(a, 0x31C) != 1, "present and exist");
        fail_if(!eq((const char *)a + 0x218, k == 0 ? primary : ""), "the display adapter names the primary display, the others none");
        amd++;
    }
    if (info)
        HeapFree(GetProcessHeap(), 0, info);
    int n4 = 0;
    void *x4 = 0;
    r = ((InfoX4)f[4])(ctx, -1, &n4, &x4);
    num("adapter-info-x4", r);
    num("adapter-info-x4-count", n4);
    fail_if(r != 0 || n4 != count || !x4, "AdapterInfoX4 of every adapter");
    if (x4)
        HeapFree(GetProcessHeap(), 0, x4);
    fail_if(((InfoX4)f[4])(ctx, count, &n4, &x4) != -5, "AdapterInfoX4 of a bad index: ADL_ERR_INVALID_ADL_IDX");
    // ADLVersionsInfoX2: strDriverVer, strCatalystVersion, strCrimsonVersion, strCatalystWebLink.
    char versions[4 * 256];
    r = ((Versions)f[23])(ctx, versions);
    num("versions-x2", r);
    line("driver-version", versions);
    line("crimson-version", versions + 512);
    check("catalyst-version-empty", versions[256] == 0);
    unsigned v = parse_version(versions + 512);
    check("ags-driver-check-22.40.51", v >= ags_version(22, 40, 51));
    fail_if(r != 0 || !eq(versions, "26.20.29.02") || !eq(versions + 512, "26.11.2"), "the chosen release (D846)");
    fail_if(v < ags_version(22, 40, 51), "AGS's minimum");
    fail_if(((Versions)f[22])(ctx, 0) != -9, "Versions to NULL");
    // ADLMemoryInfo2 of adapter 0: iMemorySize, strMemoryType, iMemoryBandwidth, hyper, invisible, visible.
    unsigned char mem[8 + 256 + 32];
    r = ((Memory)f[6])(ctx, 0, mem);
    num("memory-info2", r);
    if (r == 0) {
        unsigned long long size = 0, visible = 0;
        for (int i = 7; i >= 0; i--) {
            size = size << 8 | mem[i];
            visible = visible << 8 | mem[8 + 256 + 24 + i];
        }
        num("memory-MiB", (long long)(size >> 20));
        fail_if(size != visible, "all memory visible");
        fail_if(nkeys && keys[0].has_memory && starts(keys[0].hwid, "PCI\\VEN_1002") && size != keys[0].memory, "memory is the class key's");
    }
    fail_if(((Memory)f[5])(ctx, count, mem) != -5, "MemoryInfo of a bad index");
    fail_if(((Memory)f[5])(ctx, 0, 0) != -9, "MemoryInfo to NULL");
    num("asic-family-type", ((Any)f[9])());
    num("display-map-config", ((Any)f[24])());
    fail_if(((Any)f[9])() != -8 || ((Any)f[24])() != -8 || ((Any)f[11])() != -8, "ADL_ERR_NOT_SUPPORTED");
    r = destroy(ctx);
    num("destroy", r);
    fail_if(r != 0 || destroy(ctx) != -2, "destroy, then a destroyed context");
    (void)amd;
}

// ------------------------------------------------------------ NVAPI

typedef void *(*QueryInterface)(unsigned);
typedef int (*Nv0)(void);
typedef int (*Nv1)(void *);
typedef int (*Nv2)(void *, void *);
typedef int (*Nv4Caps)(void *, unsigned, void *, unsigned long long);
typedef int (*Nv5)(void *, void *, void *, void *, void *);

// Mock D3D12 raytracing interfaces to test NVAPI's D3D12 raytracing
// pass-through without requiring a real GPU/vkd3d-proton device.
typedef struct {
    unsigned type;
    unsigned flags;
    unsigned num_descs;
    unsigned descs_layout;
    unsigned long long descs;
} D3d12AsInputs;

typedef struct {
    unsigned long long dest;
    D3d12AsInputs inputs;
    unsigned long long source;
    unsigned long long scratch;
} D3d12AsBuildDesc;

typedef struct {
    unsigned long long result_size;
    unsigned long long scratch_size;
    unsigned long long update_scratch_size;
} D3d12AsPrebuildInfo;

typedef struct {
    unsigned type;
    unsigned flags;
    unsigned num_descs;
    unsigned descs_layout;
    unsigned geom_stride;
    unsigned pad;
    unsigned long long descs;
} NvAsInputsEx;

typedef struct {
    unsigned version;
    unsigned pad;
    const NvAsInputsEx *desc;
    D3d12AsPrebuildInfo *info;
} NvPrebuildExParams;

typedef struct {
    unsigned long long dest;
    NvAsInputsEx inputs;
    unsigned long long source;
    unsigned long long scratch;
} NvAsBuildDescEx;

typedef struct {
    unsigned version;
    unsigned pad;
    const NvAsBuildDescEx *desc;
    unsigned num_postbuild;
    unsigned pad2;
    const void *postbuild;
} NvBuildExParams;

typedef struct {
    unsigned type;
    unsigned flags;
    unsigned char payload[0x60]; // total 0x68 bytes (NVAPI_D3D12_RAYTRACING_GEOMETRY_DESC_EX)
} NvGeomDescEx;

static const unsigned char IID_DEV5[16] = {0x3b, 0x17, 0x4f, 0x8b, 0xea, 0x2f, 0x80, 0x4b, 0x8f, 0x58, 0x43, 0x07, 0x19, 0x1a, 0xb9, 0x5d};
static const unsigned char IID_CL4[16] = {0x8e, 0x31, 0x54, 0x87, 0xa9, 0xd3, 0x41, 0x45, 0x98, 0xcf, 0x64, 0x5b, 0x50, 0xdc, 0x48, 0x74};

typedef struct {
    void **vtbl;
    const unsigned char *iid;
    int refs;
    int calls;
    D3d12AsInputs last_inputs;
    D3d12AsBuildDesc last_build;
    unsigned last_num_postbuild;
    const void *last_postbuild;
    unsigned long long last_first_ptr;
    unsigned long long last_last_ptr;
} MockD3dObj;

static int guid_eq(const void *a, const unsigned char *b) {
    const unsigned char *pa = (const unsigned char *)a;
    for (int i = 0; i < 16; i++)
        if (pa[i] != b[i])
            return 0;
    return 1;
}

static long __stdcall mock_qi(MockD3dObj *self, const void *riid, void **out) {
    if (self->iid && guid_eq(riid, self->iid)) {
        self->refs++;
        *out = self;
        return 0;
    }
    *out = 0;
    return (long)0x80004002u; // E_NOINTERFACE
}

static unsigned long __stdcall mock_addref(MockD3dObj *self) {
    return (unsigned long)++self->refs;
}

static unsigned long __stdcall mock_release(MockD3dObj *self) {
    return (unsigned long)--self->refs;
}

static void __stdcall mock_prebuild(MockD3dObj *self, const D3d12AsInputs *in, D3d12AsPrebuildInfo *out) {
    self->calls++;
    self->last_inputs = *in;
    self->last_first_ptr = 0;
    self->last_last_ptr = 0;
    if (in->type == 1 && in->descs_layout == 1 && in->num_descs > 0 && in->descs) {
        const unsigned long long *ptrs = (const unsigned long long *)in->descs;
        self->last_first_ptr = ptrs[0];
        self->last_last_ptr = ptrs[in->num_descs - 1];
    }
    out->result_size = 0x1000 + in->num_descs;
    out->scratch_size = 0x2000;
    out->update_scratch_size = 0x400;
}

static void __stdcall mock_build(MockD3dObj *self, const D3d12AsBuildDesc *desc, unsigned num_pb, const void *pb) {
    self->calls++;
    self->last_build = *desc;
    self->last_num_postbuild = num_pb;
    self->last_postbuild = pb;
    self->last_first_ptr = 0;
    self->last_last_ptr = 0;
    if (desc->inputs.type == 1 && desc->inputs.descs_layout == 1 && desc->inputs.num_descs > 0 && desc->inputs.descs) {
        const unsigned long long *ptrs = (const unsigned long long *)desc->inputs.descs;
        self->last_first_ptr = ptrs[0];
        self->last_last_ptr = ptrs[desc->inputs.num_descs - 1];
    }
}

static void nvapi_d3d12_rt(QueryInterface q) {
    Nv4Caps rt_caps = (Nv4Caps)q(0x85a6c2a0);
    Nv2 prebuild_ex = (Nv2)q(0x8d025b77);
    Nv2 build_ex = (Nv2)q(0xe24ead45);
    fail_if(!rt_caps || !prebuild_ex || !build_ex, "D3D12 raytracing NVAPI ids");
    if (!rt_caps || !prebuild_ex || !build_ex)
        return;

    static void *dev_vtbl[65];
    static void *cl_vtbl[77];
    dev_vtbl[0] = (void *)mock_qi;
    dev_vtbl[1] = (void *)mock_addref;
    dev_vtbl[2] = (void *)mock_release;
    dev_vtbl[63] = (void *)mock_prebuild;
    cl_vtbl[0] = (void *)mock_qi;
    cl_vtbl[1] = (void *)mock_addref;
    cl_vtbl[2] = (void *)mock_release;
    cl_vtbl[72] = (void *)mock_build;

    MockD3dObj dev = {dev_vtbl, IID_DEV5, 1, 0, {0, 0, 0, 0, 0}, {0, {0, 0, 0, 0, 0}, 0, 0}, 0, 0, 0, 0};
    MockD3dObj cl = {cl_vtbl, IID_CL4, 1, 0, {0, 0, 0, 0, 0}, {0, {0, 0, 0, 0, 0}, 0, 0}, 0, 0, 0, 0};
    MockD3dObj no_iface = {dev_vtbl, 0, 1, 0, {0, 0, 0, 0, 0}, {0, {0, 0, 0, 0, 0}, 0, 0}, 0, 0, 0, 0};

    // GetRaytracingCaps: SER (0), OMM (1), DMM (2) report 0 (NONE).
    unsigned cap = 0xdeadbeefu;
    fail_if(rt_caps(&dev, 0, &cap, 4) != 0 || cap != 0, "GetRaytracingCaps(SER)");
    cap = 0xdeadbeefu;
    fail_if(rt_caps(&dev, 1, &cap, 4) != 0 || cap != 0, "GetRaytracingCaps(OMM)");
    cap = 0xdeadbeefu;
    fail_if(rt_caps(&dev, 2, &cap, 4) != 0 || cap != 0, "GetRaytracingCaps(DMM)");
    fail_if(rt_caps(&dev, 0, &cap, 8) != -5 || rt_caps(0, 0, &cap, 4) != -5, "GetRaytracingCaps invalid arg");
    fail_if(rt_caps(&dev, 99, &cap, 4) != -104, "GetRaytracingCaps unknown cap");

    // PrebuildInfoEx: top-level pass-through (GPU VA not dereferenced).
    NvAsInputsEx tl = {0, 0x04, 12, 0, 0, 0, 0xfeedface0000ULL};
    D3d12AsPrebuildInfo info = {0, 0, 0};
    NvPrebuildExParams p = {0x00010018, 0, &tl, &info};
    fail_if(prebuild_ex(&dev, &p) != 0 || dev.refs != 1 || dev.calls != 1, "PrebuildInfoEx TLAS");
    fail_if(dev.last_inputs.type != 0 || dev.last_inputs.flags != 0x04 || dev.last_inputs.num_descs != 12 || dev.last_inputs.descs != 0xfeedface0000ULL,
            "PrebuildInfoEx TLAS fields");
    fail_if(info.result_size != 0x100c || info.scratch_size != 0x2000 || info.update_scratch_size != 0x400, "PrebuildInfoEx TLAS output");

    // PrebuildInfoEx: BLAS with ARRAY_OF_POINTERS (Cyberpunk 2077 path).
    static NvGeomDescEx geoms[80];
    for (int i = 0; i < 80; i++) {
        geoms[i].type = (unsigned)(i & 1);
        geoms[i].flags = 1;
    }
    const NvGeomDescEx *geom_ptrs[2] = {&geoms[0], &geoms[1]};
    NvAsInputsEx bl_ptrs = {1, 0x05, 2, 1, sizeof(NvGeomDescEx), 0, (unsigned long long)geom_ptrs};
    p.desc = &bl_ptrs;
    fail_if(prebuild_ex(&dev, &p) != 0 || dev.refs != 1 || dev.calls != 2, "PrebuildInfoEx BLAS ptrs");
    fail_if(dev.last_inputs.descs_layout != 1 || dev.last_inputs.descs != (unsigned long long)geom_ptrs, "PrebuildInfoEx BLAS ptrs zero-copy");

    // PrebuildInfoEx: BLAS with strided ARRAY (stack path <= 64 and heap path > 64).
    NvAsInputsEx bl_arr = {1, 0x01, 2, 0, sizeof(NvGeomDescEx), 0, (unsigned long long)geoms};
    p.desc = &bl_arr;
    fail_if(prebuild_ex(&dev, &p) != 0 || dev.refs != 1 || dev.calls != 3, "PrebuildInfoEx BLAS array stack");
    fail_if(dev.last_inputs.descs_layout != 1 || dev.last_first_ptr != (unsigned long long)&geoms[0] ||
                dev.last_last_ptr != (unsigned long long)&geoms[1],
            "PrebuildInfoEx BLAS array stack pointers");
    bl_arr.num_descs = 80;
    fail_if(prebuild_ex(&dev, &p) != 0 || dev.refs != 1 || dev.calls != 4, "PrebuildInfoEx BLAS array heap");
    fail_if(dev.last_first_ptr != (unsigned long long)&geoms[0] || dev.last_last_ptr != (unsigned long long)&geoms[79],
            "PrebuildInfoEx BLAS array heap pointers");

    // PrebuildInfoEx error handling: bad version, extended geometry, extended flags,
    // invalid stride/overflow, empty BLAS, and unsupported interface.
    p.version = 0x00020018;
    fail_if(prebuild_ex(&dev, &p) != -9, "PrebuildInfoEx bad version");
    p.version = 0x00010018;
    geoms[1].type = 2; // OMM_TRIANGLES
    bl_arr.num_descs = 2;
    fail_if(prebuild_ex(&dev, &p) != -104 || dev.calls != 4, "PrebuildInfoEx rejects OMM geometry");
    geoms[1].type = 1;
    bl_arr.flags = 0x40;
    fail_if(prebuild_ex(&dev, &p) != -104 || dev.calls != 4, "PrebuildInfoEx rejects extended build flags");
    bl_arr.flags = 0x01;
    bl_arr.geom_stride = 48;
    fail_if(prebuild_ex(&dev, &p) != -5 || dev.calls != 4, "PrebuildInfoEx rejects short stride");
    bl_arr.geom_stride = sizeof(NvGeomDescEx);
    NvAsInputsEx bl_overflow = {1, 0x01, 4, 1, sizeof(NvGeomDescEx), 0, 0xfffffffffffffff0ULL};
    p.desc = &bl_overflow;
    fail_if(prebuild_ex(&dev, &p) != -5 || dev.calls != 4, "PrebuildInfoEx rejects pointer table overflow");
    NvAsInputsEx bl_empty = {1, 0x01, 0, 0, 0, 0, 0};
    p.desc = &bl_empty;
    fail_if(prebuild_ex(&dev, &p) != 0 || dev.calls != 5 || dev.last_inputs.num_descs != 0, "PrebuildInfoEx empty BLAS");
    p.desc = &bl_arr;
    fail_if(prebuild_ex(&no_iface, &p) != -104 || no_iface.refs != 1, "PrebuildInfoEx missing ID3D12Device5");

    // BuildRaytracingAccelerationStructureEx: strided ARRAY + postbuild info.
    NvAsBuildDescEx bdesc = {0x11110000ULL, bl_arr, 0x22220000ULL, 0x33330000ULL};
    unsigned pb_dummy = 0;
    NvBuildExParams bp = {0x00010020, 0, &bdesc, 1, 0, &pb_dummy};
    fail_if(build_ex(&cl, &bp) != 0 || cl.refs != 1 || cl.calls != 1, "BuildASEx BLAS");
    fail_if(cl.last_build.dest != 0x11110000ULL || cl.last_build.source != 0x22220000ULL || cl.last_build.scratch != 0x33330000ULL ||
                cl.last_num_postbuild != 1 || cl.last_postbuild != &pb_dummy || cl.last_first_ptr != (unsigned long long)&geoms[0] ||
                cl.last_last_ptr != (unsigned long long)&geoms[1],
            "BuildASEx fields");
    bp.version = 0x00010018;
    fail_if(build_ex(&cl, &bp) != -9, "BuildASEx bad version");
    bp.version = 0x00010020;
    fail_if(build_ex(&no_iface, &bp) != -104 || no_iface.refs != 1, "BuildASEx missing ID3D12GraphicsCommandList4");
}

static void nvapi(void) {
    HMODULE m = LoadLibraryA("nvapi64.dll");
    DWORD e = GetLastError();
    check("nvapi-loaded", m != 0);
    fail_if((m != 0) != (nvidia_keys > 0), "nvapi64.dll presence and the NVIDIA class keys disagree");
    if (!m) {
        num("nvapi-load-error", e);
        fail_if(e != ERROR_MOD_NOT_FOUND, "LoadLibrary error");
        return;
    }
    QueryInterface q = (QueryInterface)GetProcAddress(m, "nvapi_QueryInterface");
    fail_if(!q, "nvapi_QueryInterface");
    if (!q)
        return;
    check("unknown-id-null", q(0x12345678) == 0);
    fail_if(q(0x12345678) != 0 || q(0xd8265d24) != 0, "an unknown id is NULL");
    Nv0 init = (Nv0)q(0x0150e828), unload = (Nv0)q(0xd22bdd7e);
    Nv2 branch_fn = (Nv2)q(0x2926aaad), physical = (Nv2)q(0xe5ac921f), logical = (Nv2)q(0x48b3ea59);
    Nv2 full_name = (Nv2)q(0xceee8e9f), fb = (Nv2)q(0x46fbeb03);
    Nv5 pci = (Nv5)q(0x2ddfb66e);
    Nv1 iface = (Nv1)q(0x01053fa5);
    fail_if(!init || !unload || !branch_fn || !physical || !logical || !full_name || !fb || !pci || !iface, "a listed id");
    if (!init || !unload || !branch_fn || !physical || !logical || !full_name || !fb || !pci || !iface)
        return;
    unsigned version = 0;
    char text[64];
    num("version-before-init", branch_fn(&version, text));
    fail_if(branch_fn(&version, text) != -4, "NVAPI_API_NOT_INITIALIZED");
    int r = init();
    num("initialize", r);
    fail_if(r != 0, "initialize");
    fail_if(branch_fn(0, text) != -5, "NVAPI_INVALID_ARGUMENT");
    r = branch_fn(&version, text);
    num("driver-version", version);
    line("branch", text);
    fail_if(r != 0, "driver version");
    iface(text);
    line("interface-version", text);
    void *handles[64];
    unsigned count = 0;
    r = physical(handles, &count);
    num("physical-gpus", count);
    fail_if(r != 0 || (int)count != nvidia_keys, "physical GPUs are the NVIDIA class keys");
    unsigned lcount = 0;
    void *lhandles[64];
    fail_if(logical(lhandles, &lcount) != 0 || lcount != count, "logical GPUs");
    for (unsigned i = 0; r == 0 && i < count; i++) {
        full_name(handles[i], text);
        unsigned id = 0, sub = 0, rev = 0, ext = 0, kb = 0;
        int rp = pci(handles[i], &id, &sub, &rev, &ext);
        int rf = fb(handles[i], &kb);
        out("gpu ");
        dec(i);
        out(" name \"");
        out(text);
        out("\" device-id ");
        hex(id);
        out(" subsystem ");
        hex(sub);
        out(" revision ");
        hex(rev);
        out(" ext ");
        hex(ext);
        out(" frame-buffer ");
        dec(rf);
        out(" KB ");
        dec(kb);
        out("\n");
        fail_if(rp != 0 || (id & 0xFFFF) != 0x10DE || ext != id >> 16, "PCI identifiers");
    }
    fail_if(full_name(lhandles[0], text) != -101 || full_name((void *)8, text) != -101, "NVAPI_EXPECTED_PHYSICAL_GPU_HANDLE");
    nvapi_d3d12_rt(q);
    num("unload", unload());
    fail_if(unload() != -4, "a second unload");
}

// ------------------------------------------------------------ D3DKMT (D849)

typedef LONG(WINAPI *Kmt)(void *);
typedef struct {
    UINT handle;
    DWORD luid_low;
    LONG luid_high;
    ULONG sources;
    BOOL precise;
} AdapterInfo;
typedef struct {
    ULONG count;
    AdapterInfo *adapters;
} EnumAdapters2;
typedef struct {
    ULONG count;
    AdapterInfo adapters[16];
} EnumAdapters1;
typedef struct {
    UINT handle;
    UINT type;
    void *data;
    UINT size;
} QueryInfo;

#define STATUS_INVALID_PARAMETER_ ((LONG)0xC000000D)
#define STATUS_NOT_SUPPORTED_ ((LONG)0xC00000BB)
#define STATUS_BUFFER_TOO_SMALL_ ((LONG)0xC0000023)

static Kmt kmt_enum2, kmt_enum1, kmt_query, kmt_close, kmt_open;

static LONG qai(UINT handle, UINT type, void *data, UINT size) {
    QueryInfo q = {handle, type, data, size};
    return kmt_query(&q);
}

// The number after "VEN_" etc. in a class key's HardwareID.
static unsigned id_field(const char *hwid, const char *tag, int digits) {
    return after(hwid, tag, digits);
}

// "32.0.32029.2010" as a 64-bit file version.
static unsigned long long quad(const char *s) {
    unsigned long long v = 0;
    for (int i = 0; i < 4; i++) {
        unsigned p = 0;
        while (*s >= '0' && *s <= '9')
            p = p * 10 + (*s++ - '0');
        if (*s == '.')
            s++;
        v = v << 16 | p;
    }
    return v;
}

static unsigned char registry_info[2080];

// One listed adapter's answers, checked against class key `k`.
static void kmt_adapter(int i, const AdapterInfo *a) {
    const ClassKey *k = i < nkeys ? &keys[i] : 0;
    unsigned addr[3] = {0, 0, 0}, type = 0, wddm = 0, count = 0;
    unsigned ids[7] = {0, 0, 0, 0, 0, 0, 0};
    unsigned long long seg[3] = {0, 0, 0}, umd = 0;
    LONG st_addr = qai(a->handle, 6, addr, sizeof addr);
    LONG s_type = qai(a->handle, 15, &type, 4);
    LONG s_wddm = qai(a->handle, 13, &wddm, 4);
    LONG s_count = qai(a->handle, 30, &count, 4);
    LONG s_ids = qai(a->handle, 31, ids, 28);
    LONG s_seg = qai(a->handle, 3, seg, sizeof seg);
    LONG s_umd = qai(a->handle, 18, &umd, 8);
    LONG s_reg = qai(a->handle, 8, registry_info, sizeof registry_info);
    char name[128];
    int n = 0;
    for (; n < 127 && registry_info[2 * n]; n++)
        name[n] = (char)registry_info[2 * n];
    name[n] = 0;
    out("kmt-adapter ");
    dec(i);
    out(" luid ");
    hex(((unsigned long long)(unsigned)a->luid_high << 32) | a->luid_low);
    out(" sources ");
    dec(a->sources);
    out(" address ");
    dec(addr[0]);
    out(".");
    dec(addr[1]);
    out(".");
    dec(addr[2]);
    out(" type ");
    hex(type);
    out(" wddm ");
    dec(wddm);
    out(" ids ");
    hex(ids[1]);
    out(":");
    hex(ids[2]);
    out(" sub ");
    hex(ids[3]);
    out(":");
    hex(ids[4]);
    out(" rev ");
    hex(ids[5]);
    out(" dedicated-MiB ");
    dec((long long)(seg[0] >> 20));
    out(" shared-nonzero ");
    out(seg[2] ? "yes" : "no");
    out(" umd ");
    hex(umd);
    out(" name \"");
    out(name);
    out("\"\n");
    fail_if(st_addr || s_type || s_wddm || s_count || s_ids || s_seg || s_umd || s_reg, "a listed adapter's answers");
    fail_if(a->handle == 0 || a->precise != 0, "the record's handle and flag");
    fail_if(a->luid_high != 0 || a->luid_low != 0x1000u + (unsigned)i, "the LUIDs in order from ADAPTER_LUID (D825)");
    fail_if(count != 1 || wddm != 3200 || !(type & 1), "one physical adapter, WDDM 3.2, renders");
    if (!k)
        return;
    // "PCI bus B, device D, function F", compared field by field.
    unsigned bus = 0, dev = 0, fn = 0;
    const char *p = k->location + 8;
    while (*p >= '0' && *p <= '9')
        bus = bus * 10 + (*p++ - '0');
    while (*p && (*p < '0' || *p > '9'))
        p++;
    while (*p >= '0' && *p <= '9')
        dev = dev * 10 + (*p++ - '0');
    while (*p && (*p < '0' || *p > '9'))
        p++;
    while (*p >= '0' && *p <= '9')
        fn = fn * 10 + (*p++ - '0');
    int same_ids = ids[1] == id_field(k->hwid, "VEN_", 4) && ids[2] == id_field(k->hwid, "DEV_", 4) &&
                   (ids[4] << 16 | ids[3]) == id_field(k->hwid, "SUBSYS_", 8) && ids[5] == id_field(k->hwid, "REV_", 2);
    check("kmt-matches-its-class-key", same_ids && addr[0] == bus && addr[1] == dev && addr[2] == fn && eq(name, k->desc));
    fail_if(!same_ids, "device ids are the class key's");
    fail_if(addr[0] != bus || addr[1] != dev || addr[2] != fn, "address is the class key's location");
    fail_if(!eq(name, k->desc), "AdapterString is DriverDesc");
    fail_if(umd != quad(k->version), "UMD version is DriverVersion");
    fail_if(seg[0] != (k->has_memory ? k->memory : 0) || seg[1] != 0, "segment sizes");
}

static void kmt(void) {
    HMODULE g = LoadLibraryA("gdi32.dll");
    kmt_enum2 = (Kmt)GetProcAddress(g, "D3DKMTEnumAdapters2");
    kmt_enum1 = (Kmt)GetProcAddress(g, "D3DKMTEnumAdapters");
    kmt_query = (Kmt)GetProcAddress(g, "D3DKMTQueryAdapterInfo");
    kmt_close = (Kmt)GetProcAddress(g, "D3DKMTCloseAdapter");
    kmt_open = (Kmt)GetProcAddress(g, "D3DKMTOpenAdapterFromLuid");
    check("kmt-exports", kmt_enum2 && kmt_enum1 && kmt_query && kmt_close && kmt_open);
    fail_if(!kmt_enum2 || !kmt_enum1 || !kmt_query || !kmt_close || !kmt_open, "the D3DKMT exports");
    if (!kmt_enum2 || !kmt_enum1 || !kmt_query || !kmt_close || !kmt_open)
        return;
    fail_if(kmt_enum2(0) != STATUS_INVALID_PARAMETER_, "EnumAdapters2(NULL)");
    fail_if(kmt_enum1(0) != STATUS_INVALID_PARAMETER_, "EnumAdapters(NULL)");
    fail_if(kmt_query(0) != STATUS_INVALID_PARAMETER_, "QueryAdapterInfo(NULL)");
    EnumAdapters2 e = {0, 0};
    LONG s = kmt_enum2(&e);
    num("kmt-enum2-count-status", s);
    num("kmt-adapters", e.count);
    fail_if(s != 0 || (int)e.count != nkeys, "the adapters are the class keys");
    static AdapterInfo list[16];
    if (e.count > 1) {
        EnumAdapters2 small = {1, list};
        fail_if(kmt_enum2(&small) != STATUS_BUFFER_TOO_SMALL_ || small.count != e.count, "a short array");
    }
    e.adapters = list;
    s = kmt_enum2(&e);
    fail_if(s != 0, "EnumAdapters2");
    for (ULONG i = 0; s == 0 && i < e.count && i < 16; i++)
        kmt_adapter((int)i, &list[i]);
    static EnumAdapters1 e1;
    s = kmt_enum1(&e1);
    fail_if(s != 0 || e1.count != e.count, "EnumAdapters lists the same count");
    for (ULONG i = 0; s == 0 && i < e1.count && i < e.count; i++) {
        fail_if(e1.adapters[i].luid_low != list[i].luid_low || e1.adapters[i].handle == list[i].handle, "EnumAdapters: same LUIDs, new handles");
        UINT h = e1.adapters[i].handle;
        kmt_close(&h);
    }
    if (e.count) {
        UINT h = list[0].handle;
        unsigned v = 0;
        static unsigned char big[64];
        num("kmt-null-data", qai(h, 13, 0, 4));
        num("kmt-short-size", qai(h, 6, big, 11));
        num("kmt-umdrivername", qai(h, 1, big, 64));
        fail_if(qai(h, 13, 0, 4) != STATUS_INVALID_PARAMETER_, "a NULL buffer");
        fail_if(qai(h, 6, big, 11) != STATUS_INVALID_PARAMETER_ || qai(h, 6, big, 13) != STATUS_INVALID_PARAMETER_, "a wrong size");
        // UMDRIVERNAME is answered (D857, m11_amdxc64), in a
        // D3DKMT_UMDFILENAMEINFO of 524 bytes only.
        fail_if(qai(h, 1, big, 64) != STATUS_INVALID_PARAMETER_, "UMDRIVERNAME in a buffer of another size");
        fail_if(qai(h, 24, &v, 4) != STATUS_NOT_SUPPORTED_ || qai(h, 999, &v, 4) != STATUS_NOT_SUPPORTED_,
                "the WDDM 2.0 caps and an unknown type are not supported");
        unsigned ids[7] = {1, 0, 0, 0, 0, 0, 0};
        fail_if(qai(h, 31, ids, 28) != STATUS_INVALID_PARAMETER_, "physical adapter 1");
        fail_if(qai(0x12345, 13, &v, 4) != STATUS_INVALID_PARAMETER_, "a handle that is no adapter's");
        // An adapter opened by its LUID answers as the listed one.
        struct {
            DWORD low;
            LONG high;
            UINT handle;
        } open = {list[0].luid_low, list[0].luid_high, 0};
        unsigned a1[3] = {0, 0, 0}, a2[3] = {1, 1, 1};
        fail_if(kmt_open(&open) != 0 || qai(open.handle, 6, a1, 12) != 0 || qai(h, 6, a2, 12) != 0 || a1[0] != a2[0] || a1[1] != a2[1] || a1[2] != a2[2],
                "an adapter opened by LUID");
        kmt_close(&open.handle);
    }
    for (ULONG i = 0; i < e.count && i < 16; i++) {
        UINT h = list[i].handle;
        fail_if(kmt_close(&h) != 0, "closing a listed adapter");
        if (i == 0) {
            unsigned v = 0;
            num("kmt-stale-handle", qai(h, 13, &v, 4));
            fail_if(qai(h, 13, &v, 4) != STATUS_INVALID_PARAMETER_ || kmt_close(&h) != STATUS_INVALID_PARAMETER_, "a closed handle");
        }
    }
}

// ------------------------------------------------------------ CPU clock (D850)

typedef LONG(WINAPI *PowerInformation)(int, void *, ULONG, void *, ULONG);
typedef struct {
    ULONG number, max_mhz, current_mhz, mhz_limit, max_idle, current_idle;
} ProcessorPower;

static void power(void) {
    HMODULE p = LoadLibraryA("powrprof.dll");
    PowerInformation f = p ? (PowerInformation)GetProcAddress(p, "CallNtPowerInformation") : 0;
    check("power-loaded", f != 0);
    if (!f)
        return;
    static ProcessorPower records[256];
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    ULONG n = si.dwNumberOfProcessors > 256 ? 256 : si.dwNumberOfProcessors;
    LONG s = f(11, 0, 0, records, n * sizeof *records);
    num("power-status", s);
    int nonzero = s == 0 && records[0].max_mhz != 0;
    int bounded = s == 0 && records[0].current_mhz <= records[0].mhz_limit && records[0].mhz_limit <= records[0].max_mhz;
    check("power-max-mhz-nonzero", nonzero);
    check("power-current-within-limit", bounded);
    fail_if(s != 0 || !bounded, "ProcessorInformation (D778)");
}

static void expect_injected(void) {
    // tests/conformance/m11_gpu_driver/gpus.txt.
    fail_if(nkeys != 3, "three class keys");
    if (nkeys != 3)
        return;
    fail_if(!eq(keys[0].desc, "AMD Radeon Test GPU") || !eq(keys[0].version, "32.0.32029.2010"), "key 0000: the display card");
    fail_if(!eq(keys[0].hwid, "PCI\\VEN_1002&DEV_7A11&SUBSYS_0B361002&REV_C1") || !eq(keys[0].location, "PCI bus 10, device 0, function 0"), "key 0000 ids");
    fail_if(!keys[0].has_memory || keys[0].memory != 12868124672ull, "key 0000 memory");
    fail_if(!eq(keys[1].desc, "AMD Radeon(TM) Graphics") || keys[1].has_memory != 0, "key 0001: the iGPU, unnamed, no memory size");
    fail_if(!eq(keys[2].desc, "NVIDIA GeForce RTX 4080") || !eq(keys[2].version, "32.0.15.6577"), "key 0002: NVIDIA 565.77 (D847)");
}

// The mode word on the command line, "host" without one.
static const char *mode_word(void) {
    static const char *const modes[] = {"injected", "absent", "amd"};
    const WCHAR *cl = GetCommandLineW();
    for (unsigned m = 0; m < 3; m++)
        for (unsigned i = 1; cl[i]; i++) {
            unsigned j = 0;
            while (modes[m][j] && cl[i + j] == (WCHAR)modes[m][j])
                j++;
            if (!modes[m][j] && (cl[i + j] == ' ' || cl[i + j] == 0) && cl[i - 1] == ' ')
                return modes[m];
        }
    return "host";
}

void entry(void) {
    const char *mode = mode_word();
    checking = !eq(mode, "host");
    line("mode", mode);
    read_class_keys();
    int ati = in_system32("atiadlxx.dll"), nv = in_system32("nvapi64.dll"), aty = in_system32("atiadlxy.dll");
    check("system32-atiadlxx", ati == 1);
    check("system32-nvapi64", nv == 1);
    check("system32-atiadlxy", aty == 1);
    fail_if(aty == 1, "atiadlxy.dll (the 32-bit name) is not provided");
    adl();
    nvapi();
    kmt();
    power();
    if (eq(mode, "injected")) {
        expect_injected();
        fail_if(ati != 1 || nv != 1, "both DLLs present");
    }
    if (eq(mode, "absent"))
        fail_if(ati != 0 || nv != 0 || nkeys != 0, "no DLL and no class key");
    if (eq(mode, "amd"))
        fail_if(ati != 1 || nv != 0 || nkeys != 1 || amd_keys != 1, "atiadlxx.dll and one AMD class key, no nvapi64.dll");
    // DXVK reports an NVIDIA card as NVIDIA when nvapi64.dll is there (D856).
    char nvapi_env[16];
    DWORD n = GetEnvironmentVariableA("DXVK_ENABLE_NVAPI", nvapi_env, sizeof nvapi_env);
    line("env-dxvk-enable-nvapi", n == 0 ? "absent" : n < sizeof nvapi_env ? nvapi_env : "long");
    fail_if((nv == 1) != (n == 1 && eq(nvapi_env, "1")), "DXVK_ENABLE_NVAPI=1 exactly when nvapi64.dll is present (D856)");
    num("failures", failures);
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
