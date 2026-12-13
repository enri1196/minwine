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
// id). Each answer is compared with the class key it comes from.
//
// Modes (the first argument):
//   host      print what the host's identity gives; no verdict, exit 0.
//   injected  the conformance identity of tests/conformance/m11_gpu_driver
//             (MINWINE_TEST_GPUS: an AMD RX 9070 XT, an AMD iGPU, an
//             NVIDIA card under driver 565.77): every value is checked.
//   absent    m11_gpu_driver_absent's identity (an Intel card and an NVIDIA
//             card under nouveau): neither DLL is in System32.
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
typedef int (*Nv5)(void *, void *, void *, void *, void *);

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
    num("unload", unload());
    fail_if(unload() != -4, "a second unload");
}

static void expect_injected(void) {
    // tests/conformance/m11_gpu_driver/gpus.txt.
    fail_if(nkeys != 3, "three class keys");
    if (nkeys != 3)
        return;
    fail_if(!eq(keys[0].desc, "AMD Radeon RX 9070 XT") || !eq(keys[0].version, "32.0.32029.2010"), "key 0000: the display card");
    fail_if(!eq(keys[0].hwid, "PCI\\VEN_1002&DEV_7550&SUBSYS_24241458&REV_C0") || !eq(keys[0].location, "PCI bus 3, device 0, function 0"), "key 0000 ids");
    fail_if(!keys[0].has_memory || keys[0].memory != 17095983104ull, "key 0000 memory");
    fail_if(!eq(keys[1].desc, "AMD Radeon(TM) Graphics") || keys[1].has_memory != 0, "key 0001: the iGPU, unnamed, no memory size");
    fail_if(!eq(keys[2].desc, "NVIDIA GeForce RTX 4080") || !eq(keys[2].version, "32.0.15.6577"), "key 0002: NVIDIA 565.77 (D847)");
}

// The mode word on the command line, "host" without one.
static const char *mode_word(void) {
    static const char *const modes[] = {"injected", "absent"};
    const WCHAR *cl = GetCommandLineW();
    for (unsigned m = 0; m < 2; m++)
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
    if (eq(mode, "injected")) {
        expect_injected();
        fail_if(ati != 1 || nv != 1, "both DLLs present");
    }
    if (eq(mode, "absent"))
        fail_if(ati != 0 || nv != 0 || nkeys != 0, "no DLL and no class key");
    num("failures", failures);
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
