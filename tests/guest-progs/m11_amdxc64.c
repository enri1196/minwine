// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, The Last of Us Part I (D857): AMD's D3D12 user-mode driver as AMD
// GPU Services 6.1 finds it. AGS opens the adapter of its DXGI adapter's
// LUID, asks D3DKMTQueryAdapterInfo for the D3D12 user-mode driver's name
// (KMTQAITYPE_UMDRIVERNAME, D3DKMT_UMDFILENAMEINFO with Version
// KMTUMDVERSION_DX12), LoadLibraryW's that path and looks up
// AmdExtD3DCreateInterface (docs/m11-evidence/tlou-ags/
// ags-dx12-createdevice.txt). This program does the same for each adapter
// D3DKMTEnumAdapters2 lists, then calls AmdExtD3DCreateInterface with a
// NULL device and AGS's two interface ids, and with bad arguments.
//
// Modes (the first argument):
//   injected  tests/conformance/m11_amdxc64 (MINWINE_TEST_GPUS: two AMD
//             cards and an NVIDIA card under driver 565.77): each AMD
//             adapter names System32\amdxc64.dll, the NVIDIA one none.
//   absent    m11_amdxc64_absent (an Intel card and an NVIDIA card under
//             nouveau): no adapter is listed and amdxc64.dll is not in
//             System32.
//
// Self-checking (D49, oracle = no): Wine has no AMD driver identity, and no
// native AMD run exists (GitHub's Windows runners have no GPU). The
// expected values are d3dkmthk.h's layouts, AmdExtD3D.h's signature and
// interface id (GPUOpen-Tools/common_src_amddxext, MIT) and D857's choices.
// Prints "FAIL <what>" for each difference and exits with the failure
// count. Prints no address or host path.

#include "k32.h"

static int failures;

static void fail_if(int bad, const char *what) {
    if (bad) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static void num(const char *label, long long v) {
    out(label);
    out(" ");
    dec(v);
    out("\n");
}

typedef struct {
    UINT hAdapter;
    DWORD luid_low;
    LONG luid_high;
    ULONG sources;
    BOOL precise;
} AdapterInfo; // D3DKMT_ADAPTERINFO

typedef struct {
    ULONG count;
    AdapterInfo *adapters;
} EnumAdapters2; // D3DKMT_ENUMADAPTERS2

typedef struct {
    UINT hAdapter;
    UINT type;
    void *data;
    UINT size;
} QueryAdapterInfo; // D3DKMT_QUERYADAPTERINFO

typedef struct {
    UINT version;
    WCHAR name[MAX_PATH];
} UmdFileNameInfo; // D3DKMT_UMDFILENAMEINFO

typedef struct {
    UINT physical_adapter_index;
    UINT vendor, device, sub_vendor, sub_system, revision, bus_type;
} QueryDeviceIds; // D3DKMT_QUERY_DEVICE_IDS

typedef LONG(WINAPI *Kmt)(void *);
typedef HRESULT(WINAPI *CreateInterface)(void *outer, const GUID *riid, void **object);

#define KMT_INVALID_PARAMETER ((LONG)0xC000000D)
#define KMT_NOT_SUPPORTED ((LONG)0xC00000BB)
#define KMTQAITYPE_UMDRIVERNAME 1
#define KMTQAITYPE_PHYSICALADAPTERDEVICEIDS 31
#define KMTUMDVERSION_DX12 3

// IAmdExtD3DFactory (AmdExtD3D.h).
static const GUID FACTORY = {0x014937EC, 0x9288, 0x446F, {0xA9, 0xAC, 0xD7, 0x5A, 0x8E, 0x3A, 0x98, 0x4F}};
// The interface AGS 6.1's DX12_CreateDevice asks for with a NULL device
// (its .rdata; not in AMD's public headers).
static const GUID CREATE = {0xC4200955, 0xFD57, 0x481A, {0xBD, 0x22, 0x94, 0x71, 0x74, 0xC6, 0xC6, 0x98}};

static Kmt kmt(HMODULE gdi, const char *name) {
    Kmt f = (Kmt)GetProcAddress(gdi, name);
    fail_if(!f, name);
    return f;
}

// System32\amdxc64.dll, as GetSystemDirectoryW gives System32.
static void system32_umd(WCHAR *path) {
    UINT n = GetSystemDirectoryW(path, MAX_PATH - 16);
    const WCHAR tail[] = L"\\amdxc64.dll";
    for (unsigned i = 0; i < sizeof tail / sizeof *tail; i++)
        path[n + i] = tail[i];
}

static int in_system32(void) {
    WCHAR path[MAX_PATH];
    system32_umd(path);
    int found = GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES;
    // The listing agrees with the lookup.
    UINT n = GetSystemDirectoryW(path, MAX_PATH - 4);
    path[n] = '\\';
    path[n + 1] = '*';
    path[n + 2] = 0;
    WIN32_FIND_DATAW fd;
    int listed = 0;
    HANDLE f = FindFirstFileW(path, &fd);
    if (f != INVALID_HANDLE_VALUE) {
        do {
            if (lstrcmpiW(fd.cFileName, L"amdxc64.dll") == 0)
                listed = 1;
        } while (FindNextFileW(f, &fd));
        FindClose(f);
    }
    fail_if(found != listed, "System32 listing and lookup disagree");
    return found;
}

static LONG umd_name(Kmt query, UINT h, UINT version, UINT size, UmdFileNameInfo *info) {
    for (unsigned i = 0; i < MAX_PATH; i++)
        info->name[i] = 0xAAAA;
    info->version = version;
    QueryAdapterInfo q = {h, KMTQAITYPE_UMDRIVERNAME, info, size};
    return query(&q);
}

static HMODULE driver;
static int amd_adapters, other_adapters;

static void adapters(HMODULE gdi) {
    Kmt enum2 = kmt(gdi, "D3DKMTEnumAdapters2"), query = kmt(gdi, "D3DKMTQueryAdapterInfo"), close = kmt(gdi, "D3DKMTCloseAdapter");
    if (!enum2 || !query || !close)
        return;
    AdapterInfo list[16];
    EnumAdapters2 e = {16, list};
    LONG s = enum2(&e);
    num("adapters", e.count);
    fail_if(s != 0, "D3DKMTEnumAdapters2");
    WCHAR system32[MAX_PATH];
    system32_umd(system32);
    for (ULONG i = 0; s == 0 && i < e.count; i++) {
        QueryDeviceIds ids = {0};
        QueryAdapterInfo q = {list[i].hAdapter, KMTQAITYPE_PHYSICALADAPTERDEVICEIDS, &ids, sizeof ids};
        fail_if(query(&q) != 0, "device ids");
        UmdFileNameInfo info;
        LONG st = umd_name(query, list[i].hAdapter, KMTUMDVERSION_DX12, sizeof info, &info);
        out("adapter ");
        dec(i);
        out(" vendor ");
        hex(ids.vendor);
        out(" umd-dx12 ");
        hex((unsigned)st);
        int same = st == 0 && lstrcmpiW(info.name, system32) == 0;
        out(" system32-amdxc64 ");
        out(same ? "yes" : "no");
        out("\n");
        if (ids.vendor == 0x1002) {
            amd_adapters++;
            fail_if(!same, "an AMD adapter's D3D12 UMD is System32\\amdxc64.dll");
            fail_if(info.version != KMTUMDVERSION_DX12, "Version kept");
            int zero = 1;
            for (int k = lstrlenW(info.name) + 1; k < MAX_PATH; k++)
                zero &= info.name[k] == 0;
            fail_if(!zero, "the rest of UmdFileName zeroed");
            // AGS LoadLibraryW's the path (docs/m11-evidence/tlou-ags).
            HMODULE m = LoadLibraryW(info.name);
            fail_if(!m, "LoadLibraryW of the UMD path");
            fail_if(driver && m != driver, "every AMD adapter names the same DLL");
            if (m)
                driver = m;
            // DX9 to DX11 and an undefined version: minwine has no such UMD.
            for (UINT v = 0; v <= 4; v++) {
                if (v == KMTUMDVERSION_DX12)
                    continue;
                LONG r = umd_name(query, list[i].hAdapter, v, sizeof info, &info);
                fail_if(r != KMT_NOT_SUPPORTED || info.name[0] != 0xAAAA, "another UMD version: STATUS_NOT_SUPPORTED, buffer untouched");
            }
        } else {
            other_adapters++;
            fail_if(st != KMT_NOT_SUPPORTED, "another vendor's D3D12 UMD: STATUS_NOT_SUPPORTED");
        }
        // A buffer of another size: STATUS_INVALID_PARAMETER (D849).
        fail_if(umd_name(query, list[i].hAdapter, KMTUMDVERSION_DX12, sizeof info - 2, &info) != KMT_INVALID_PARAMETER, "a short buffer");
        UINT h = list[i].hAdapter;
        close(&h);
    }
}

static void create_interface(void) {
    HMODULE byname = LoadLibraryA("amdxc64.dll");
    check("load-by-name-is-the-umd", byname == driver);
    fail_if(byname != driver, "LoadLibrary by name finds the loaded UMD");
    if (byname)
        FreeLibrary(byname);
    CreateInterface create = (CreateInterface)GetProcAddress(driver, "AmdExtD3DCreateInterface");
    check("create-interface-found", create != 0);
    fail_if(!create, "AmdExtD3DCreateInterface exported");
    if (!create)
        return;
    void *object = (void *)1;
    HRESULT hr = create(0, &CREATE, &object);
    show("create-device-interface", (unsigned)hr);
    check("create-device-interface-null", object == 0);
    fail_if(hr != E_NOINTERFACE || object, "the device creation interface: E_NOINTERFACE, NULL");
    object = (void *)1;
    hr = create(0, &FACTORY, &object);
    show("factory", (unsigned)hr);
    check("factory-null", object == 0);
    fail_if(hr != E_NOINTERFACE || object, "IAmdExtD3DFactory: E_NOINTERFACE, NULL");
    object = (void *)1;
    hr = create(0, 0, &object);
    show("null-riid", (unsigned)hr);
    fail_if(hr != E_INVALIDARG || object, "a NULL riid: E_INVALIDARG, NULL");
    hr = create(0, &FACTORY, 0);
    show("null-object", (unsigned)hr);
    fail_if(hr != E_POINTER, "a NULL ppvObject: E_POINTER");
}

// The mode word on the command line, "" without one.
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
    return "";
}

void entry(void) {
    const char *mode = mode_word();
    int injected = same(mode, "injected");
    out("mode ");
    out(mode);
    out("\n");
    fail_if(!injected && !same(mode, "absent"), "a mode: injected or absent");
    int present = in_system32();
    check("system32-amdxc64", present);
    HMODULE gdi = LoadLibraryA("gdi32.dll");
    fail_if(!gdi, "gdi32.dll");
    if (gdi)
        adapters(gdi);
    if (injected) {
        fail_if(!present, "amdxc64.dll in System32 with an AMD card");
        fail_if(amd_adapters != 2 || other_adapters != 1, "two AMD adapters and the NVIDIA one");
        if (driver)
            create_interface();
    } else {
        fail_if(present, "no amdxc64.dll without an AMD card");
        fail_if(amd_adapters + other_adapters != 0, "no adapter listed");
        SetLastError(0);
        HMODULE m = LoadLibraryA("amdxc64.dll");
        DWORD e = m ? 0 : GetLastError();
        num("load-error", e);
        fail_if(m || e != ERROR_MOD_NOT_FOUND, "LoadLibrary fails with ERROR_MOD_NOT_FOUND");
    }
    num("failures", failures);
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
