// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables
//
// M8b Tasks 12 and 14 (D164, D168): our vcruntime140.dll as an image, minwine's ABI
// (docs/abi.md), checked by the program itself (D49). Microsoft's
// vcruntime140.dll has another base and its own `__C_specific_handler`, so
// this case is not meant to pass on Windows; vcruntime140_mem checks the
// documented behaviour.
// - Loaded with LoadLibrary while its preferred base 0x3FF8_0400_0000 is
//   free, it is mapped there. Its headers: that ImageBase, a relocatable
//   DLL (DYNAMIC_BASE, relocations not stripped, a base relocation
//   directory), imports from ntdll.dll, ucrtbase.dll (D166) and
//   kernelbase.dll (D1640) only.
// - Its export directory names exactly the 40 names of `exports[]` below
//   (D772 added `__RTDynamicCast`, the type_info functions and the wide
//   string forwarders; D794–D796 the setjmp/longjmp forwarders, the
//   uncaught-exception counts and the purecall handlers; D904 and D913
//   `__RTtypeid` and the telemetry triggers; D1178 `__AdjustPointer`;
//   D1640 `__C_specific_handler_noexcept` and the `__vcrt_` functions),
//   in that order; __C_specific_handler is a forwarder to
//   "ntdll.__C_specific_handler", strchr and strstr to ucrtbase's, and
//   GetProcAddress returns those DLLs' exports; the others are code in an
//   executable section. guest-common's other symbols (strlen, bcmp,
//   ___chkstk_ms, rust_eh_personality, _Unwind_Resume), the entry point,
//   the internal assembly and the C++ names left out (D165) are not
//   exported.
// - FreeLibrary unloads it. With its preferred base reserved, LoadLibrary
//   maps it elsewhere at a 64 KiB boundary: every DIR64 base relocation
//   site holds an address inside the new mapping, the exports are inside
//   it and work, the forwarder still resolves to ntdll, and an access
//   violation in the relocated memset unwinds through its frame to this
//   program's __except.
// It prints "FAIL <check>" for each check that does not hold and exits with
// the number of failures.

#include "k32.h"

typedef unsigned long long u64;
typedef unsigned char u8;

#define PREFERRED 0x3FF804000000ull

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static IMAGE_NT_HEADERS64 *headers(u8 *base) {
    return (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
}

/// The section of `base` holding `rva`, or NULL.
static IMAGE_SECTION_HEADER *section_of(u8 *base, DWORD rva) {
    IMAGE_NT_HEADERS64 *nt = headers(base);
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    for (int i = 0; i < nt->FileHeader.NumberOfSections; i++)
        if (rva >= s[i].VirtualAddress && rva < s[i].VirtualAddress + s[i].Misc.VirtualSize)
            return &s[i];
    return 0;
}

#define N_EXPORTS 40

/// The exports in name order, with each forwarder's target.
static const struct {
    const char *name, *forward;
} names[N_EXPORTS] = {
    {"_CxxThrowException", 0},
    {"__AdjustPointer", 0},
    {"__C_specific_handler", "ntdll.__C_specific_handler"},
    {"__C_specific_handler_noexcept", 0},
    {"__CxxFrameHandler3", 0},
    {"__RTDynamicCast", 0},
    {"__RTtypeid", 0},
    {"__current_exception", 0},
    {"__current_exception_context", 0},
    {"__intrinsic_setjmp", "ntdll._setjmp"},
    {"__std_exception_copy", 0},
    {"__std_exception_destroy", 0},
    {"__std_terminate", 0},
    {"__std_type_info_compare", 0},
    {"__std_type_info_destroy_list", 0},
    {"__std_type_info_hash", 0},
    {"__std_type_info_name", 0},
    {"__telemetry_main_invoke_trigger", 0},
    {"__telemetry_main_return_trigger", 0},
    {"__uncaught_exception", 0},
    {"__uncaught_exceptions", 0},
    {"__vcrt_GetModuleFileNameW", 0},
    {"__vcrt_InitializeCriticalSectionEx", 0},
    {"__vcrt_LoadLibraryExW", 0},
    {"_get_purecall_handler", 0},
    {"_purecall", 0},
    {"_set_purecall_handler", 0},
    {"longjmp", "ntdll.longjmp"},
    {"memchr", 0},
    {"memcmp", 0},
    {"memcpy", 0},
    {"memmove", 0},
    {"memset", 0},
    {"set_unexpected", 0},
    {"strchr", "ucrtbase.strchr"},
    {"strrchr", "ucrtbase.strrchr"},
    {"strstr", "ucrtbase.strstr"},
    {"wcschr", "ucrtbase.wcschr"},
    {"wcsrchr", "ucrtbase.wcsrchr"},
    {"wcsstr", "ucrtbase.wcsstr"},
};

static void exports(u8 *base) {
    IMAGE_NT_HEADERS64 *nt = headers(base);
    IMAGE_DATA_DIRECTORY *dir = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    expect("an export directory", dir->VirtualAddress != 0 && dir->Size != 0);
    IMAGE_EXPORT_DIRECTORY *e = (IMAGE_EXPORT_DIRECTORY *)(base + dir->VirtualAddress);
    expect("forty named exports", e->NumberOfNames == N_EXPORTS && e->NumberOfFunctions == N_EXPORTS);
    expect("the export directory names vcruntime140.dll", same((const char *)(base + e->Name), "vcruntime140.dll"));
    if (e->NumberOfNames != N_EXPORTS)
        return;
    DWORD *name_rvas = (DWORD *)(base + e->AddressOfNames);
    WORD *ordinals = (WORD *)(base + e->AddressOfNameOrdinals);
    DWORD *functions = (DWORD *)(base + e->AddressOfFunctions);
    for (int i = 0; i < N_EXPORTS; i++) {
        const char *n = (const char *)(base + name_rvas[i]);
        expect(names[i].name, same(n, names[i].name));
        DWORD rva = functions[ordinals[i]];
        int forwarder = rva >= dir->VirtualAddress && rva < dir->VirtualAddress + dir->Size;
        if (names[i].forward) {
            expect(n, forwarder && same((const char *)(base + rva), names[i].forward));
        } else {
            IMAGE_SECTION_HEADER *s = section_of(base, rva);
            expect(n, !forwarder && s && (s->Characteristics & IMAGE_SCN_MEM_EXECUTE));
        }
    }
}

static void not_exported(HMODULE h) {
    static const char *const internal[] = {"strlen", "bcmp", "___chkstk_ms", "rust_eh_personality", "_Unwind_Resume",
                                           "DllMainCRTStartup", "memcpy_s", "minwine_vcr_catch",
                                           "minwine_vcr_guarded_call", "__CxxFrameHandler4", "__CxxFrameHandler",
                                           "_set_se_translator"};
    for (int i = 0; i < (int)(sizeof internal / sizeof internal[0]); i++) {
        SetLastError(0);
        int absent = GetProcAddress(h, internal[i]) == 0 && GetLastError() == ERROR_PROC_NOT_FOUND;
        if (!absent) {
            out("FAIL not exported: ");
            out(internal[i]);
            out("\n");
            failures++;
        }
    }
}

typedef void *(*copy_fn)(void *, const void *, size_t);
typedef void *(*set_fn)(void *, int, size_t);
typedef int (*cmp_fn)(const void *, const void *, size_t);
typedef void *(*chr_fn)(const void *, int, size_t);

static u8 a[64], b[64];

/// Each mem export of `h` works and lies inside [h, h + size).
static void works(HMODULE h, u64 size) {
    copy_fn cpy = (copy_fn)GetProcAddress(h, "memcpy");
    copy_fn mov = (copy_fn)GetProcAddress(h, "memmove");
    set_fn set = (set_fn)GetProcAddress(h, "memset");
    cmp_fn cmp = (cmp_fn)GetProcAddress(h, "memcmp");
    chr_fn chr = (chr_fn)GetProcAddress(h, "memchr");
    void *fns[5] = {(void *)cpy, (void *)mov, (void *)set, (void *)cmp, (void *)chr};
    for (int i = 0; i < 5; i++)
        expect("a mem export inside the mapping", (u8 *)fns[i] >= (u8 *)h && (u8 *)fns[i] < (u8 *)h + size);
    if (!cpy || !mov || !set || !cmp || !chr)
        return;
    for (int i = 0; i < 64; i++)
        a[i] = (u8)(i + 1);
    expect("memcpy works", cpy(b, a, 64) == b && b[0] == 1 && b[63] == 64);
    expect("memmove works", mov(b + 1, b, 63) == b + 1 && b[1] == 1 && b[63] == 63);
    expect("memset works", set(b, 0x1FE, 8) == b && b[0] == 0xFE && b[7] == 0xFE && b[8] == 8);
    expect("memcmp works", cmp(a, b, 64) < 0 && cmp(a + 9, b + 9, 16) > 0 && cmp(a, a, 64) == 0);
    expect("memchr works", chr(a, 40, 64) == a + 39 && chr(a, 0, 64) == 0);
}

static void forwarder_resolves(HMODULE h) {
    FARPROC ntdll = GetProcAddress(GetModuleHandleA("ntdll.dll"), "__C_specific_handler");
    expect("ntdll exports __C_specific_handler", ntdll != 0);
    expect("vcruntime140's __C_specific_handler is ntdll's", GetProcAddress(h, "__C_specific_handler") == ntdll);
    HMODULE ucrt = GetModuleHandleA("ucrtbase.dll");
    expect("ucrtbase loaded with it", ucrt != 0);
    expect("vcruntime140's strchr is ucrtbase's", ucrt && GetProcAddress(h, "strchr") == GetProcAddress(ucrt, "strchr"));
    expect("vcruntime140's strstr is ucrtbase's", ucrt && GetProcAddress(h, "strstr") == GetProcAddress(ucrt, "strstr"));
}

/// The import directory names exactly ntdll.dll, ucrtbase.dll (D166) and kernelbase.dll
/// (D1640).
static void imports_ok(u8 *base) {
    IMAGE_DATA_DIRECTORY *d = &headers(base)->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    expect("  an import directory", d->Size != 0);
    if (!d->Size)
        return;
    IMAGE_IMPORT_DESCRIPTOR *i = (IMAGE_IMPORT_DESCRIPTOR *)(base + d->VirtualAddress);
    int n = 0, known = 0;
    for (; i->Name; i++, n++) {
        const char *dll = (const char *)(base + i->Name);
        known += same(dll, "ntdll.dll") || same(dll, "ucrtbase.dll") || same(dll, "kernelbase.dll");
    }
    expect("  imports from ntdll.dll, ucrtbase.dll and kernelbase.dll only", n == 3 && known == 3);
}

static volatile DWORD seen_code;
static volatile void *seen_address;

static int filter(EXCEPTION_POINTERS *ep) {
    seen_code = ep->ExceptionRecord->ExceptionCode;
    seen_address = ep->ExceptionRecord->ExceptionAddress;
    return EXCEPTION_EXECUTE_HANDLER;
}

__attribute__((noinline)) static int fault_in(set_fn set, void *where) {
    int caught = 0;
    __try {
        set(where, 0, 16);
    } __except (filter(GetExceptionInformation())) {
        caught = 1;
    }
    return caught;
}

static void relocated(void) {
    void *reserved = VirtualAlloc((void *)PREFERRED, 0x10000, MEM_RESERVE, PAGE_NOACCESS);
    expect("the preferred base reserved", reserved == (void *)PREFERRED);
    if (reserved != (void *)PREFERRED)
        return;
    HMODULE h = LoadLibraryA("vcruntime140.dll");
    expect("loaded with its base taken", h != 0);
    if (!h) {
        VirtualFree(reserved, 0, MEM_RELEASE);
        return;
    }
    u8 *base = (u8 *)h;
    expect("mapped elsewhere", base != (u8 *)PREFERRED);
    expect("  at a 64 KiB boundary", ((u64)base & 0xFFFF) == 0);
    IMAGE_NT_HEADERS64 *nt = headers(base);
    u64 size = nt->OptionalHeader.SizeOfImage;
    expect("  not over the reservation", base + size <= (u8 *)PREFERRED || base >= (u8 *)PREFERRED + 0x10000);

    // Every DIR64 site now holds an address inside the new mapping.
    IMAGE_DATA_DIRECTORY *rd = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_BASERELOC];
    u8 *p = base + rd->VirtualAddress, *end = p + rd->Size;
    int sites = 0, outside = 0;
    while (p < end) {
        IMAGE_BASE_RELOCATION *blk = (IMAGE_BASE_RELOCATION *)p;
        if (blk->SizeOfBlock < sizeof *blk)
            break;
        WORD *entries = (WORD *)(blk + 1);
        int n = (int)((blk->SizeOfBlock - sizeof *blk) / 2);
        for (int i = 0; i < n; i++) {
            if (entries[i] >> 12 != IMAGE_REL_BASED_DIR64)
                continue;
            u64 v = *(u64 *)(base + blk->VirtualAddress + (entries[i] & 0xFFF));
            sites++;
            outside += v < (u64)base || v >= (u64)base + size;
        }
        p += blk->SizeOfBlock;
    }
    expect("  base relocations applied", sites > 0 && outside == 0);

    works(h, size);
    forwarder_resolves(h);
    exports(base);

    u8 *page = VirtualAlloc(0, 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_NOACCESS);
    seen_code = 0;
    expect("a fault in the relocated memset is caught", page && fault_in((set_fn)GetProcAddress(h, "memset"), page));
    expect("  an access violation", seen_code == EXCEPTION_ACCESS_VIOLATION);
    expect("  raised inside the relocated image", (u8 *)seen_address >= base && (u8 *)seen_address < base + size);
    if (page)
        VirtualFree(page, 0, MEM_RELEASE);

    expect("FreeLibrary of the relocated DLL", FreeLibrary(h));
    expect("  unloaded", GetModuleHandleA("vcruntime140.dll") == 0);
    expect("the reservation released", VirtualFree(reserved, 0, MEM_RELEASE));
}

void entry(void) {
    expect("not loaded at start", GetModuleHandleA("vcruntime140.dll") == 0);
    HMODULE h = LoadLibraryA("vcruntime140.dll");
    expect("LoadLibrary", h != 0);
    if (!h)
        ExitProcess(1);
    u8 *base = (u8 *)h;
    IMAGE_NT_HEADERS64 *nt = headers(base);
    expect("mapped at its preferred base", base == (u8 *)PREFERRED);
    expect("  which the headers name", nt->OptionalHeader.ImageBase == PREFERRED);
    expect("  a DLL", (nt->FileHeader.Characteristics & IMAGE_FILE_DLL) != 0);
    expect("  relocations not stripped", (nt->FileHeader.Characteristics & IMAGE_FILE_RELOCS_STRIPPED) == 0);
    expect("  DYNAMIC_BASE", (nt->OptionalHeader.DllCharacteristics & IMAGE_DLLCHARACTERISTICS_DYNAMIC_BASE) != 0);
    expect("  a base relocation directory",
           nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_BASERELOC].Size != 0);
    imports_ok(base);
    exports(base);
    not_exported(h);
    forwarder_resolves(h);
    works(h, nt->OptionalHeader.SizeOfImage);
    expect("FreeLibrary", FreeLibrary(h));
    expect("  unloaded", GetModuleHandleA("vcruntime140.dll") == 0);

    relocated();

    out(failures ? "failures\n" : "all checks passed\n");
    ExitProcess(failures);
}
