// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, D1021, D1022: FSR through AMD's driver provider override. The
// FidelityFX API loader asks amdxc64.dll's AmdExtD3DCreateInterface for
// IAmdExtFfxApi and calls its UpdateFfxApiProvider; minwine's amdxc64.dll
// passes that call to AMD's provider, System32\amdxcffx64.dll, which the
// user installs and minwine never ships. This program plays the loader's
// part against a stand-in provider (m11_fsr_provider.dll, staged in the
// app directory), and asks D3DKMTQueryAdapterInfo for AMD's
// KMTQAITYPE_UMDRIVERPRIVATE record.
//
// Modes (the first argument):
//   on   tests/conformance/m11_amdxc64_fsr (MINWINE_TEST_GPUS: an AMD card
//        with amdgpu's family 0x98 and revision 0x51, and an NVIDIA card):
//        without the provider IAmdExtFfxApi is E_NOINTERFACE; with the
//        stand-in copied into System32 it is an object whose
//        UpdateFfxApiProvider is the provider's; IAmdExtAntiLagApi
//        without a device is E_NOINTERFACE; the AMD adapter's private
//        record has the family at 0xa04 and the revision at 0xa08, the
//        NVIDIA one has none.
//   off  m11_amdxc64_fsr_off (the same cards, MINWINE_FSR_UPGRADE=0): the
//        provider's name is hidden in System32, so the copy is denied and
//        IAmdExtFfxApi stays E_NOINTERFACE.
//
// Self-checking (D49, oracle = no): Wine has no AMD driver identity and no
// native AMD run exists. The interface ids, the record's size and offsets
// are inferred (D1021). Prints "FAIL <what>" for each difference and exits
// with the failure count. Prints no address or host path.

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

static void show_hex(const char *label, unsigned v) {
    out(label);
    out(" ");
    hex(v);
    out("\n");
}

static void yes_no(const char *label, int v) {
    out(label);
    out(v ? " yes\n" : " no\n");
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
    UINT physical_adapter_index;
    UINT vendor, device, sub_vendor, sub_system, revision, bus_type;
} QueryDeviceIds; // D3DKMT_QUERY_DEVICE_IDS

typedef LONG(WINAPI *Kmt)(void *);
typedef HRESULT(WINAPI *CreateInterface)(void *outer, const GUID *riid, void **object);

typedef struct FfxApi FfxApi;
typedef struct {
    HRESULT(WINAPI *QueryInterface)(FfxApi *, const GUID *, void **);
    ULONG(WINAPI *AddRef)(FfxApi *);
    ULONG(WINAPI *Release)(FfxApi *);
    HRESULT(WINAPI *UpdateFfxApiProvider)(FfxApi *, void *, UINT);
} FfxApiVtbl;
struct FfxApi {
    const FfxApiVtbl *vtbl;
};

#define KMT_INVALID_PARAMETER ((LONG)0xC000000D)
#define KMT_NOT_SUPPORTED ((LONG)0xC00000BB)
#define KMTQAITYPE_UMDRIVERPRIVATE 0
#define KMTQAITYPE_PHYSICALADAPTERDEVICEIDS 31
#define AMD_PRIVATE_SIZE 0x4360

// IAmdExtFfxApi (the FidelityFX API loader's ffx_provider.cpp).
static const GUID FFX_API = {0xB58D6601, 0x7401, 0x4234, {0x81, 0x80, 0x6F, 0xEB, 0xFC, 0x0E, 0x48, 0x4C}};
// IAmdExtAntiLagApi (inferred, D1021).
static const GUID ANTI_LAG = {0x44085FBE, 0xE839, 0x40C5, {0xBF, 0x38, 0x0E, 0xBC, 0x5A, 0xB4, 0xD0, 0xA6}};
static const GUID UNKNOWN = {0x00000000, 0x0000, 0x0000, {0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}};
// IAmdExtD3DFactory (AmdExtD3D.h): still none.
static const GUID FACTORY = {0x014937EC, 0x9288, 0x446F, {0xA9, 0xAC, 0xD7, 0x5A, 0x8E, 0x3A, 0x98, 0x4F}};

static unsigned char record[AMD_PRIVATE_SIZE + 16];

static void private_records(void) {
    HMODULE gdi = LoadLibraryA("gdi32.dll");
    Kmt enum2 = gdi ? (Kmt)GetProcAddress(gdi, "D3DKMTEnumAdapters2") : 0;
    Kmt query = gdi ? (Kmt)GetProcAddress(gdi, "D3DKMTQueryAdapterInfo") : 0;
    Kmt close = gdi ? (Kmt)GetProcAddress(gdi, "D3DKMTCloseAdapter") : 0;
    fail_if(!enum2 || !query || !close, "gdi32's D3DKMT functions");
    if (!enum2 || !query || !close)
        return;
    AdapterInfo list[16];
    EnumAdapters2 e = {16, list};
    fail_if(enum2(&e) != 0, "D3DKMTEnumAdapters2");
    int amd = 0, other = 0;
    for (ULONG i = 0; i < e.count; i++) {
        QueryDeviceIds ids = {0};
        QueryAdapterInfo q = {list[i].hAdapter, KMTQAITYPE_PHYSICALADAPTERDEVICEIDS, &ids, sizeof ids};
        fail_if(query(&q) != 0, "device ids");
        for (unsigned k = 0; k < sizeof record; k++)
            record[k] = 0xAA;
        QueryAdapterInfo p = {list[i].hAdapter, KMTQAITYPE_UMDRIVERPRIVATE, record, AMD_PRIVATE_SIZE};
        LONG st = query(&p);
        out("adapter ");
        dec(i);
        out(" vendor ");
        hex(ids.vendor);
        out(" umd-private ");
        hex((unsigned)st);
        out("\n");
        int rest_zero = 1, untouched = 1;
        for (unsigned k = 0; k < AMD_PRIVATE_SIZE; k++) {
            if (k >= 0xA04 && k < 0xA0C)
                continue;
            rest_zero &= record[k] == 0;
            untouched &= record[k] == 0xAA;
        }
        for (unsigned k = AMD_PRIVATE_SIZE; k < sizeof record; k++)
            fail_if(record[k] != 0xAA, "nothing written past the record");
        if (ids.vendor == 0x1002) {
            amd++;
            UINT family = *(UINT *)(record + 0xA04), revision = *(UINT *)(record + 0xA08);
            show_hex("family", family);
            show_hex("revision", revision);
            fail_if(st != 0, "an AMD adapter's private record");
            fail_if(family != 0x98 || revision != 0x51, "amdgpu's family and revision at 0xa04 and 0xa08");
            fail_if(!rest_zero, "the rest of the record zero");
            QueryAdapterInfo s = {list[i].hAdapter, KMTQAITYPE_UMDRIVERPRIVATE, record, AMD_PRIVATE_SIZE - 4};
            fail_if(query(&s) != KMT_INVALID_PARAMETER, "a short private record: STATUS_INVALID_PARAMETER");
        } else {
            other++;
            fail_if(st != KMT_NOT_SUPPORTED || !untouched, "another vendor's private record: STATUS_NOT_SUPPORTED, untouched");
            QueryAdapterInfo s = {list[i].hAdapter, KMTQAITYPE_UMDRIVERPRIVATE, record, 4};
            fail_if(query(&s) != KMT_NOT_SUPPORTED, "another vendor, any size: STATUS_NOT_SUPPORTED");
        }
        UINT h = list[i].hAdapter;
        close(&h);
    }
    fail_if(amd != 1 || other != 1, "one AMD adapter and the NVIDIA one");
}

// System32\<name>.
static void system32_path(WCHAR *path, const WCHAR *name) {
    UINT n = GetSystemDirectoryW(path, MAX_PATH - 32);
    path[n++] = '\\';
    for (unsigned i = 0;; i++) {
        path[n + i] = name[i];
        if (!name[i])
            break;
    }
}

// The app directory's m11_fsr_provider.dll.
static void stand_in_path(WCHAR *path) {
    DWORD n = GetModuleFileNameW(0, path, MAX_PATH - 32);
    while (n && path[n - 1] != '\\')
        n--;
    const WCHAR tail[] = L"m11_fsr_provider.dll";
    for (unsigned i = 0; i < sizeof tail / sizeof *tail; i++)
        path[n + i] = tail[i];
}

static HRESULT ask(CreateInterface create, const GUID *iid, void **object) {
    *object = (void *)1;
    return create(0, iid, object);
}

static int mode_is(const char *word) {
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 1; cl[i]; i++) {
        unsigned j = 0;
        while (word[j] && cl[i + j] == (WCHAR)word[j])
            j++;
        if (!word[j] && (cl[i + j] == ' ' || cl[i + j] == 0) && cl[i - 1] == ' ')
            return 1;
    }
    return 0;
}

void entry(void) {
    int on = mode_is("on"), off = mode_is("off");
    out(on ? "mode on\n" : off ? "mode off\n" : "mode none\n");
    fail_if(on == off, "a mode: on or off");
    WCHAR provider[MAX_PATH], stand_in[MAX_PATH];
    system32_path(provider, L"amdxcffx64.dll");
    stand_in_path(stand_in);
    // A copy left by an earlier run goes first.
    DeleteFileW(provider);
    HMODULE umd = LoadLibraryA("amdxc64.dll");
    fail_if(!umd, "amdxc64.dll with an AMD card");
    CreateInterface create = umd ? (CreateInterface)GetProcAddress(umd, "AmdExtD3DCreateInterface") : 0;
    fail_if(!create, "AmdExtD3DCreateInterface");
    if (!create) {
        ExitProcess(255);
    }
    void *object;
    HRESULT hr = ask(create, &FFX_API, &object);
    show_hex("ffx-api-without-provider", (unsigned)hr);
    fail_if(hr != E_NOINTERFACE || object, "IAmdExtFfxApi without the provider: E_NOINTERFACE, NULL");
    hr = ask(create, &ANTI_LAG, &object);
    show_hex("anti-lag-without-device", (unsigned)hr);
    fail_if(hr != E_NOINTERFACE || object, "IAmdExtAntiLagApi without a device: E_NOINTERFACE, NULL");
    hr = ask(create, &FACTORY, &object);
    show_hex("factory", (unsigned)hr);
    fail_if(hr != E_NOINTERFACE || object, "IAmdExtD3DFactory: E_NOINTERFACE, NULL");

    BOOL copied = CopyFileW(stand_in, provider, FALSE);
    DWORD copy_error = copied ? 0 : GetLastError();
    yes_no("provider-copied", copied);
    hr = ask(create, &FFX_API, &object);
    show_hex("ffx-api-with-provider", (unsigned)hr);
    if (on) {
        fail_if(!copied, "the stand-in copied into System32");
        fail_if(hr != S_OK || !object, "IAmdExtFfxApi with the provider: S_OK, an object");
        if (hr == S_OK && object) {
            FfxApi *api = (FfxApi *)object;
            void *again = 0;
            fail_if(api->vtbl->QueryInterface(api, &UNKNOWN, &again) != S_OK || again != object, "QueryInterface(IUnknown) is the object");
            again = 0;
            fail_if(api->vtbl->QueryInterface(api, &FFX_API, &again) != S_OK || again != object, "QueryInterface(IAmdExtFfxApi) is the object");
            again = (void *)1;
            fail_if(api->vtbl->QueryInterface(api, &FACTORY, &again) != E_NOINTERFACE || again, "QueryInterface of another id: E_NOINTERFACE");
            UINT data[24] = {1};
            HRESULT u = api->vtbl->UpdateFfxApiProvider(api, data, sizeof data);
            show_hex("update-provider", (unsigned)u);
            show_hex("provider-saw-size", data[1]);
            fail_if(u != 0x00F5A401 || data[1] != sizeof data || data[2] != 0x46535234, "UpdateFfxApiProvider is the provider's");
            api->vtbl->AddRef(api);
            api->vtbl->Release(api);
            api->vtbl->Release(api);
        }
        private_records();
    } else {
        show_hex("copy-error", copy_error);
        fail_if(copied || copy_error != ERROR_ACCESS_DENIED, "the hidden provider's name: the copy is denied");
        fail_if(hr != E_NOINTERFACE || object, "IAmdExtFfxApi with the upgrade off: E_NOINTERFACE, NULL");
    }
    DeleteFileW(provider);
    out("failures ");
    dec(failures);
    out("\n");
    ExitProcess((UINT)(failures > 255 ? 255 : failures));
}
