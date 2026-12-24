// level: kernel32-only
// arch: x86
// link: m11_wow64_delay_dll
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00 -Wl,-delayload=m11_wow64_delay_dll.dll
//
// M11 WoW64 (D1151): kernel32's delay-load resolver in a 32-bit program,
// whose import thunks and module-handle slot are 4 bytes. The program's
// __delayLoadHelper2 calls ResolveDelayLoadedAPI, as Windows' own does, for
// imports by name and by ordinal; ResolveDelayLoadsFromDll then binds the
// whole table. A synthetic descriptor names an export and a DLL that do not
// exist, for the failure hook's DELAYLOAD_INFO (36 bytes in 32-bit code).

#include "k32.h"
#include <delayloadhandler.h>

extern IMAGE_DOS_HEADER __ImageBase;

__declspec(dllimport) int dp_add(int a, int b);
__declspec(dllimport) int dp_value(void);
__declspec(dllimport) int dp_ordinal(void);

typedef PVOID(WINAPI *resolve_fn)(PVOID, PCIMAGE_DELAYLOAD_DESCRIPTOR, PDELAYLOAD_FAILURE_DLL_CALLBACK,
                                  PVOID, PIMAGE_THUNK_DATA, ULONG);
typedef LONG(WINAPI *resolve_dll_fn)(PVOID, LPCSTR, ULONG);

static resolve_fn resolve;
static int helper_calls;
static const IMAGE_DELAYLOAD_DESCRIPTOR *descriptor;

FARPROC WINAPI __delayLoadHelper2(const IMAGE_DELAYLOAD_DESCRIPTOR *d, FARPROC *slot) {
    helper_calls++;
    descriptor = d;
    return (FARPROC)resolve(&__ImageBase, d, 0, 0, (PIMAGE_THUNK_DATA)slot, 0);
}

// ------------------------------------------------ a synthetic descriptor

static struct {
    IMAGE_THUNK_DATA iat[3], names[3];
    HMODULE module;
    char dll[32];
    struct {
        WORD hint;
        char name[16];
    } import;
} synthetic = {.dll = "m11_wow64_delay_dll.dll", .import = {0, "dp_nosuch"}};
static IMAGE_DELAYLOAD_DESCRIPTOR synthetic_descriptor;

static DWORD rva(const void *p) {
    return (DWORD)((const BYTE *)p - (const BYTE *)&__ImageBase);
}

static DELAYLOAD_INFO seen;
static ULONG seen_reason;
static int hook_calls;
static const char *seen_name;

static int hooked(void) {
    return 55;
}

static PVOID WINAPI hook(ULONG reason, PDELAYLOAD_INFO info) {
    hook_calls++;
    seen_reason = reason;
    seen = *info;
    seen_name = info->TargetApiDescriptor.ImportDescribedByName ? info->TargetApiDescriptor.Description.Name : 0;
    return (PVOID)hooked;
}

static int equal(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static int failures;

static void line(const char *label, int ok) {
    failures += !ok;
    check(label, ok);
}

void entry(void) {
    HMODULE k32 = GetModuleHandleA("kernel32.dll");
    resolve = (resolve_fn)(void *)GetProcAddress(k32, "ResolveDelayLoadedAPI");
    resolve_dll_fn resolve_dll = (resolve_dll_fn)(void *)GetProcAddress(k32, "ResolveDelayLoadsFromDll");
    line("resolver exports", resolve != 0 && resolve_dll != 0);
    if (!resolve || !resolve_dll)
        ExitProcess(1);
    line("not loaded at start", GetModuleHandleA("m11_wow64_delay_dll.dll") == 0);
    line("by name", dp_add(2, 3) == 1005);
    line("loaded by the first call", GetModuleHandleA("m11_wow64_delay_dll.dll") != 0);
    line("by ordinal", dp_ordinal() == 77);
    line("bound after the first call", dp_add(20, 30) == 1050 && dp_ordinal() == 77 && helper_calls == 2);

    const IMAGE_DELAYLOAD_DESCRIPTOR *d = descriptor;
    BYTE *base = (BYTE *)&__ImageBase;
    IMAGE_THUNK_DATA *iat = (IMAGE_THUNK_DATA *)(base + d->ImportAddressTableRVA);
    HMODULE m = GetModuleHandleA("m11_wow64_delay_dll.dll");
    line("module slot", *(HMODULE *)(base + d->ModuleHandleRVA) == m);
    line("whole table", resolve_dll(&__ImageBase, "m11_wow64_delay_dll.dll", 0) == 0);
    int in_dll = 1, n = 0;
    for (const IMAGE_THUNK_DATA *t = (const IMAGE_THUNK_DATA *)(base + d->ImportNameTableRVA); t[n].u1.AddressOfData; n++)
        in_dll &= iat[n].u1.Function >= (DWORD)m && iat[n].u1.Function < (DWORD)m + 0x100000;
    line("three imports in the DLL", n == 3 && in_dll);
    line("no helper call for the third", dp_value() == 4242 && helper_calls == 2);
    line("an unknown DLL", resolve_dll(&__ImageBase, "absent.dll", 0) != 0);

    synthetic_descriptor.Attributes.AllAttributes = 1;
    synthetic_descriptor.DllNameRVA = rva(synthetic.dll);
    synthetic_descriptor.ModuleHandleRVA = rva(&synthetic.module);
    synthetic_descriptor.ImportAddressTableRVA = rva(synthetic.iat);
    synthetic_descriptor.ImportNameTableRVA = rva(synthetic.names);
    synthetic.names[0].u1.AddressOfData = rva(&synthetic.import);
    synthetic.names[1].u1.Ordinal = IMAGE_ORDINAL_FLAG32 | 999;
    int (*f)(void) = (int (*)(void))resolve(&__ImageBase, &synthetic_descriptor, hook, 0, &synthetic.iat[0], 0);
    line("a missing name goes to the hook", hook_calls == 1 && f && f() == 55);
    line("its information", seen_reason == DELAYLOAD_GPA_FAILURE && seen.Size == 36 && seen.Size == sizeof seen &&
                                  seen.DelayloadDescriptor == &synthetic_descriptor &&
                                  seen.ThunkAddress == &synthetic.iat[0] && equal(seen.TargetDllName, synthetic.dll) &&
                                  seen_name && equal(seen_name, "dp_nosuch") && seen.TargetModuleBase == m &&
                                  seen.LastError == ERROR_PROC_NOT_FOUND);
    f = (int (*)(void))resolve(&__ImageBase, &synthetic_descriptor, hook, 0, &synthetic.iat[1], 0);
    line("a missing ordinal too", hook_calls == 2 && f && f() == 55 &&
                                        !seen.TargetApiDescriptor.ImportDescribedByName &&
                                        seen.TargetApiDescriptor.Description.Ordinal == 999);
    out(failures ? "m11 wow64 delayload: fail\n" : "m11 wow64 delayload: pass\n");
    ExitProcess(failures != 0);
}
