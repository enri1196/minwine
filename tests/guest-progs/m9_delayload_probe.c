// level: kernel32-only
// link: m9_delay_present m9_delay_absent
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00 -Wl,-delayload=m9_delay_present.dll -Wl,-delayload=m9_delay_absent.dll
//
// M9 Task 41 slice 1 (D666 item 7): an observation-only probe of delay-load
// resolution on native Windows. No verdict and no golden: every line is
// "observe <family>-<key> <values...>" and the program exits 0. NTSTATUS
// values, flags and protections print in hex, counts in decimal. No pointer
// or handle value prints: an address prints as what it is (see <where>).
//
// The setup. The program is linked with -Wl,-delayload of two DLLs:
// m9_delay_present.dll (dp_add and dp_value by name, dp_ordinal by ordinal
// 7 only), which the workflow's `dlls` input ships next to the exe, and
// m9_delay_absent.dll (da_fn), which is linked against but never shipped:
// the build writes it to target/guest-progs/ and only the `dlls` named are
// copied. The probe defines its own __delayLoadHelper2, the routine lld's
// delay thunks call, as Windows' own delay-load helper does: it calls
// ResolveDelayLoadedAPI(&__ImageBase, descriptor, <the thunk family's
// hook>, NULL, IAT slot, 0); without ResolveDelayLoadedAPI it returns a
// stub that returns 0x0BAD (the "thunk" lines then say so). A synthetic
// descriptor, built in the probe's own data with RVAs relative to its
// image, names m9_delay_present.dll with two imports the DLL lacks: the
// name dp_nosuch and ordinal 999.
//
// Before each case every IAT slot is restored to its link-time content and
// every descriptor's module-handle slot to 0, and both DLLs are unloaded.
// After the case, the target DLL's references are counted by calling
// FreeLibrary until GetModuleHandleA no longer finds it ("refs", at most 32:
// "32" means it stays loaded, pinned); the next case starts unloaded.
//
// <where> of an address: null, stub (the DLL hook's), stub2 (the system
// hook's), own (inside the probe's image: an unbound thunk), else
// <module file name>!<export name>|#<ordinal>|? (the export whose RVA it
// is). <hooks>: none (NULL, NULL), stub (a DLL failure hook returning a
// stub), null (a DLL failure hook returning NULL), null-sys (that, with a
// system failure hook returning stub2). Targets: present-name (dp_add),
// present-ordinal (#7), present-noname (dp_nosuch, synthetic),
// present-noordinal (#999, synthetic), absent-dll (da_fn).
//
// Lines:
//   observe delay-api <name> <0|1>            (kernel32/ntdll presence; missing ones print "observe missing <name>")
//   observe delay-image dir-section=<section of the descriptor table> descriptors=<n>
//   observe delay-desc-<i> dll=[name] attrs=<hex> imports=<n> timestamp=<hex> iat-section=<name> iat-chars=<hex> iat-prot=<hex> modslot-section=<name>
//   observe delay-desc-<i>-slot-<j> import=<name>|#<ordinal> initial=<where>
//   observe delay-<api>-<target>-<hooks> ret=<where>|exc:<code> slot=<where> loaded=<before>/<after> modslot=zero|target|other prot=<before>/<after> e=<last error>
//   observe delay-<api>-<target>-<hooks>-dllhook calls=<n> reason=<n> size=<n> desc=same|other thunk=same|other dll=[name] byname=<0|1> proc=[name]|#<ord> base=null|target|other lasterror=<n>
//   observe delay-<api>-<target>-<hooks>-syshook calls=<n> dll=[name] proc=[name]|#<ord>
//   observe delay-<fromdll api>-<dll key>-<flags> st=<hex>|exc:<code> bound=<k>/<n> loaded=<before>/<after> modslot=zero|target|other e=<last error>
//   observe delay-<fromdll api>-<dll key>-<flags> slot-<j>=<where>   (each slot the call bound)
//   observe delay-thunk-<import>-<hooks> ret=<decimal>|exc:<code> slot=<where> helper-calls=<n>
//     (a call through lld's delay thunk; the helper's stub returns 0x0BAD, 2989)
//   observe <any case key above> refs=<n>     (after the case's lines: the FreeLibrary count)
//   observe delay-dllmain <reason>             (printed by m9_delay_present.dll's DllMain: 1 attach, 0 detach)
//   observe done
// <api> is ResolveDelayLoadedAPI (kernel32) or LdrResolveDelayLoadedAPI
// (ntdll); <fromdll api> is ResolveDelayLoadsFromDll (kernel32) or
// LdrResolveDelayLoadsFromDll (ntdll); <dll key>: present, present-loaded
// (LoadLibraryA first), present-upper (the name in upper case), absent;
// <flags>: 0, 1, 2.
//
// Declarations: ResolveDelayLoadedAPI and ResolveDelayLoadsFromDll are
// Microsoft's documented functions (libloaderapi2.h, learn.microsoft.com
// "ResolveDelayLoadedAPI", "ResolveDelayLoadsFromDll"); DELAYLOAD_INFO is
// documented in delayloadhandler.h. The ntdll counterparts use phnt's ntldr.h
// (github.com/winsiderss/phnt, master of 2026-12-02):
//   PVOID LdrResolveDelayLoadedAPI(PVOID ParentModuleBase, PCIMAGE_DELAYLOAD_DESCRIPTOR DelayloadDescriptor,
//       PDELAYLOAD_FAILURE_DLL_CALLBACK FailureDllHook, PDELAYLOAD_FAILURE_SYSTEM_ROUTINE FailureSystemHook,
//       PIMAGE_THUNK_DATA ThunkAddress, ULONG Flags)
//   NTSTATUS LdrResolveDelayLoadsFromDll(PVOID ParentModuleBase, PCSTR TargetDllName, ULONG Flags)
//   PVOID DELAYLOAD_FAILURE_SYSTEM_ROUTINE(PCSTR DllName, PCSTR ProcedureName)
// Each call runs under __try ("exc:<code>"). Nothing comes from Wine.

#include "m9probe.h"

#pragma clang diagnostic ignored "-Wcast-function-type-mismatch"
#pragma clang diagnostic ignored "-Wcast-function-type"

__declspec(dllimport) int dp_add(int, int);
__declspec(dllimport) int dp_value(void);
__declspec(dllimport) int dp_ordinal(void);
__declspec(dllimport) int da_fn(void);

extern IMAGE_DOS_HEADER __ImageBase;

// DELAYLOAD_INFO as documented (delayloadhandler.h).
typedef struct {
    ULONG ImportDescribedByName;
    union {
        LPCSTR Name;
        ULONG Ordinal;
    } Description;
} dl_proc;

typedef struct {
    ULONG Size;
    const IMAGE_DELAYLOAD_DESCRIPTOR *DelayloadDescriptor;
    PIMAGE_THUNK_DATA ThunkAddress;
    LPCSTR TargetDllName;
    dl_proc TargetApiDescriptor;
    PVOID TargetModuleBase;
    PVOID Unused;
    ULONG LastError;
} dl_info;

typedef PVOID(WINAPI *dll_hook_fn)(ULONG, dl_info *);
typedef PVOID(WINAPI *sys_hook_fn)(LPCSTR, LPCSTR);
typedef PVOID(WINAPI *resolve_fn)(PVOID, const IMAGE_DELAYLOAD_DESCRIPTOR *, dll_hook_fn, sys_hook_fn,
                                  PIMAGE_THUNK_DATA, ULONG);
typedef LONG(WINAPI *fromdll_fn)(PVOID, LPCSTR, ULONG);

static unsigned char *base;
static ULONG_PTR image_end;
static HMODULE k32_, nt_;
static resolve_fn r_k32, r_nt;
static fromdll_fn f_k32, f_nt;

#define SENT_ 0xCCCCCCCCu

static const char PRESENT[] = "m9_delay_present.dll";
static const char ABSENT[] = "m9_delay_absent.dll";

// ------------------------------------------------------------ hooks and stubs

static int stub_fn(void) {
    return 0x5157;
}
static int stub2_fn(void) {
    return 0x5152;
}
static int no_resolver_fn(void) {
    return 0x0BAD;
}

static unsigned dll_calls, sys_calls;
static ULONG h_reason, h_size, h_byname, h_ord, h_lasterr;
static const void *h_desc, *h_thunk, *h_base;
static char h_dll[64], h_proc[64];
static char s_dll[64], s_proc[64];
static ULONG s_ord;

static void copy_name(char *d, const char *s) {
    unsigned i = 0;
    if (s)
        for (; s[i] && i < 63; i++)
            d[i] = s[i];
    d[i] = 0;
}

static PVOID WINAPI record_dll(ULONG reason, dl_info *info) {
    dll_calls++;
    h_reason = reason;
    h_size = info ? info->Size : SENT_;
    if (info) {
        h_desc = info->DelayloadDescriptor;
        h_thunk = info->ThunkAddress;
        copy_name(h_dll, info->TargetDllName);
        h_byname = info->TargetApiDescriptor.ImportDescribedByName;
        if (h_byname)
            copy_name(h_proc, info->TargetApiDescriptor.Description.Name);
        else
            h_ord = info->TargetApiDescriptor.Description.Ordinal;
        h_base = info->TargetModuleBase;
        h_lasterr = info->LastError;
    }
    return 0;
}

static PVOID WINAPI hook_stub(ULONG reason, dl_info *info) {
    record_dll(reason, info);
    return (PVOID)stub_fn;
}

static PVOID WINAPI hook_null(ULONG reason, dl_info *info) {
    return record_dll(reason, info);
}

static PVOID WINAPI sys_stub(LPCSTR dll, LPCSTR proc) {
    sys_calls++;
    copy_name(s_dll, dll);
    if ((ULONG_PTR)proc < 0x10000) {
        s_proc[0] = 0;
        s_ord = (ULONG)(ULONG_PTR)proc;
    } else
        copy_name(s_proc, proc);
    return (PVOID)stub2_fn;
}

// The delay helper lld's thunks call (see the header).
static dll_hook_fn helper_hook;
static unsigned helper_calls;

FARPROC WINAPI __delayLoadHelper2(const IMAGE_DELAYLOAD_DESCRIPTOR *d, FARPROC *slot) {
    helper_calls++;
    if (!r_k32)
        return (FARPROC)(void *)no_resolver_fn;
    return (FARPROC)r_k32(&__ImageBase, d, helper_hook, 0, (PIMAGE_THUNK_DATA)slot, 0);
}

// ------------------------------------------------------------ image

static int same_name(const char *a, const char *b) {
    for (;; a++, b++) {
        char x = *a >= 'A' && *a <= 'Z' ? (char)(*a + 32) : *a;
        char y = *b >= 'A' && *b <= 'Z' ? (char)(*b + 32) : *b;
        if (x != y)
            return 0;
        if (!x)
            return 1;
    }
}

static IMAGE_NT_HEADERS64 *nt_headers(const void *m) {
    const unsigned char *b = (const unsigned char *)m;
    return (IMAGE_NT_HEADERS64 *)(b + ((const IMAGE_DOS_HEADER *)b)->e_lfanew);
}

/// The section of the probe's image holding `rva`, or 0.
static IMAGE_SECTION_HEADER *section_of(ULONG_PTR rva) {
    IMAGE_NT_HEADERS64 *nt = nt_headers(base);
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++)
        if (rva >= s[i].VirtualAddress && rva < s[i].VirtualAddress + s[i].Misc.VirtualSize)
            return &s[i];
    return 0;
}

static void put_section(ULONG_PTR rva) {
    IMAGE_SECTION_HEADER *s = section_of(rva);
    if (!s) {
        out("none");
        return;
    }
    for (unsigned i = 0; i < 8 && s->Name[i]; i++)
        out_n((const char *)&s->Name[i], 1);
}

static void put_lower_name(const char *s) {
    for (; *s; s++) {
        char c = *s >= 'A' && *s <= 'Z' ? (char)(*s + 32) : *s;
        out_n(&c, 1);
    }
}

/// <where> of an address (see the header).
static void put_where(ULONG_PTR v) {
    if (!v) {
        out("null");
        return;
    }
    if (v == (ULONG_PTR)stub_fn) {
        out("stub");
        return;
    }
    if (v == (ULONG_PTR)stub2_fn) {
        out("stub2");
        return;
    }
    if (v >= (ULONG_PTR)base && v < image_end) {
        out("own");
        return;
    }
    HMODULE m = 0;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)v, &m)) {
        out("unknown");
        return;
    }
    char n[MAX_PATH];
    DWORD k = GetModuleFileNameA(m, n, MAX_PATH);
    n[k < MAX_PATH ? k : MAX_PATH - 1] = 0;
    unsigned s = k;
    while (s && n[s - 1] != '\\' && n[s - 1] != '/')
        s--;
    put_lower_name(n + s);
    out("!");
    unsigned char *b = (unsigned char *)m;
    IMAGE_DATA_DIRECTORY dd = nt_headers(b)->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!dd.VirtualAddress) {
        out("?");
        return;
    }
    IMAGE_EXPORT_DIRECTORY *ed = (IMAGE_EXPORT_DIRECTORY *)(b + dd.VirtualAddress);
    DWORD *funcs = (DWORD *)(b + ed->AddressOfFunctions);
    DWORD *names = (DWORD *)(b + ed->AddressOfNames);
    WORD *ords = (WORD *)(b + ed->AddressOfNameOrdinals);
    ULONG_PTR rva = v - (ULONG_PTR)b;
    for (DWORD i = 0; i < ed->NumberOfFunctions; i++) {
        if (funcs[i] != rva)
            continue;
        for (DWORD j = 0; j < ed->NumberOfNames; j++)
            if (ords[j] == i) {
                out((const char *)(b + names[j]));
                return;
            }
        out("#");
        dec(i + ed->Base);
        return;
    }
    out("?");
}

// ------------------------------------------------------------ descriptors

#define MAXSLOTS 8

struct desc {
    const IMAGE_DELAYLOAD_DESCRIPTOR *d;
    const char *dll;
    ULONGLONG *iat;
    const ULONGLONG *names;
    HMODULE *modslot;
    unsigned n;
    ULONGLONG saved[MAXSLOTS];
};

static struct desc descs[4];
static unsigned ndescs;

// The synthetic descriptor: m9_delay_present.dll's dp_nosuch and #999.
static IMAGE_DELAYLOAD_DESCRIPTOR syn;
static ULONGLONG syn_iat[3], syn_int[3];
static HMODULE syn_mod;
static struct {
    WORD hint;
    char name[16];
} syn_byname = {0, "dp_nosuch"};

static ULONG rva_of(const void *p) {
    return (ULONG)((const unsigned char *)p - base);
}

static void find_descs(void) {
    IMAGE_NT_HEADERS64 *nt = nt_headers(base);
    IMAGE_DATA_DIRECTORY dd = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT];
    out("observe delay-image dir-section=");
    put_section(dd.VirtualAddress);
    const IMAGE_DELAYLOAD_DESCRIPTOR *d = (const IMAGE_DELAYLOAD_DESCRIPTOR *)(base + dd.VirtualAddress);
    unsigned count = 0;
    while (dd.VirtualAddress && d[count].DllNameRVA && count < 3)
        count++;
    out(" descriptors=");
    dec(count);
    out("\n");
    for (unsigned i = 0; i < count; i++) {
        struct desc *x = &descs[ndescs++];
        x->d = &d[i];
        x->dll = (const char *)(base + d[i].DllNameRVA);
        x->iat = (ULONGLONG *)(base + d[i].ImportAddressTableRVA);
        x->names = (const ULONGLONG *)(base + d[i].ImportNameTableRVA);
        x->modslot = (HMODULE *)(base + d[i].ModuleHandleRVA);
        while (x->n < MAXSLOTS && x->names[x->n])
            x->n++;
        for (unsigned j = 0; j < x->n; j++)
            x->saved[j] = x->iat[j];
        MEMORY_BASIC_INFORMATION mi;
        zero(&mi, sizeof mi);
        VirtualQuery(x->iat, &mi, sizeof mi);
        IMAGE_SECTION_HEADER *s = section_of(d[i].ImportAddressTableRVA);
        head("delay-desc", num(i));
        out("dll=[");
        out(x->dll);
        out("] attrs=");
        hex(d[i].Attributes.AllAttributes);
        out(" imports=");
        dec(x->n);
        out(" timestamp=");
        hex(d[i].TimeDateStamp);
        out(" iat-section=");
        put_section(d[i].ImportAddressTableRVA);
        out(" iat-chars=");
        hex(s ? s->Characteristics : 0);
        out(" iat-prot=");
        hex(mi.Protect);
        out(" modslot-section=");
        put_section(d[i].ModuleHandleRVA);
        out("\n");
        for (unsigned j = 0; j < x->n; j++) {
            char k[32];
            const char *a = num(i), *b = num(j);
            unsigned n = 0;
            while (*a)
                k[n++] = *a++;
            const char *mid = "-slot-";
            while (*mid)
                k[n++] = *mid++;
            while (*b)
                k[n++] = *b++;
            k[n] = 0;
            head("delay-desc", k);
            out("import=");
            if (x->names[j] & IMAGE_ORDINAL_FLAG64) {
                out("#");
                dec(x->names[j] & 0xFFFF);
            } else
                out((const char *)(base + (ULONG)x->names[j] + 2));
            out(" initial=");
            put_where((ULONG_PTR)x->iat[j]);
            out("\n");
        }
    }
    // The synthetic one, last.
    syn.Attributes.AllAttributes = 1;
    syn.DllNameRVA = rva_of(PRESENT);
    syn.ModuleHandleRVA = rva_of(&syn_mod);
    syn.ImportAddressTableRVA = rva_of(syn_iat);
    syn.ImportNameTableRVA = rva_of(syn_int);
    syn_int[0] = rva_of(&syn_byname);
    syn_int[1] = IMAGE_ORDINAL_FLAG64 | 999;
    syn_int[2] = 0;
    struct desc *x = &descs[ndescs++];
    x->d = &syn;
    x->dll = PRESENT;
    x->iat = syn_iat;
    x->names = syn_int;
    x->modslot = &syn_mod;
    x->n = 2;
    x->saved[0] = x->saved[1] = (ULONGLONG)(ULONG_PTR)no_resolver_fn;
}

static struct desc *desc_named(const char *dll, int synthetic) {
    for (unsigned i = 0; i < ndescs; i++)
        if ((descs[i].d == &syn) == synthetic && same_name(descs[i].dll, dll))
            return &descs[i];
    return 0;
}

/// The slot of `desc` importing `name` (or ordinal `ord` when name is 0).
static int slot_of(struct desc *x, const char *name, unsigned ord) {
    for (unsigned j = 0; x && j < x->n; j++) {
        ULONGLONG e = x->names[j];
        if (name && !(e & IMAGE_ORDINAL_FLAG64) && same_name((const char *)(base + (ULONG)e + 2), name))
            return (int)j;
        if (!name && (e & IMAGE_ORDINAL_FLAG64) && (e & 0xFFFF) == ord)
            return (int)j;
    }
    return -1;
}

// ------------------------------------------------------------ state

static DWORD prot_of(const void *p) {
    MEMORY_BASIC_INFORMATION mi;
    zero(&mi, sizeof mi);
    VirtualQuery(p, &mi, sizeof mi);
    return mi.Protect;
}

static void write_slot(ULONGLONG *p, ULONGLONG v) {
    DWORD old = 0;
    if (*p == v)
        return;
    if (VirtualProtect(p, 8, PAGE_READWRITE, &old)) {
        *(volatile ULONGLONG *)p = v;
        VirtualProtect(p, 8, old, &old);
    } else
        *(volatile ULONGLONG *)p = v;
}

/// FreeLibrary until `dll` is no longer loaded: the number of calls.
static unsigned unload(const char *dll) {
    unsigned n = 0;
    HMODULE h;
    while (n < 32 && (h = GetModuleHandleA(dll))) {
        FreeLibrary(h);
        n++;
    }
    return n;
}

static void reset_all(void) {
    for (unsigned i = 0; i < ndescs; i++) {
        struct desc *x = &descs[i];
        for (unsigned j = 0; j < x->n; j++)
            write_slot(&x->iat[j], x->saved[j]);
        if (*x->modslot)
            write_slot((ULONGLONG *)x->modslot, 0);
    }
    unload(PRESENT);
    unload(ABSENT);
    dll_calls = sys_calls = 0;
    h_reason = h_size = h_byname = h_ord = h_lasterr = SENT_;
    h_desc = h_thunk = h_base = 0;
    h_dll[0] = h_proc[0] = s_dll[0] = s_proc[0] = 0;
    s_ord = SENT_;
}

static void put_modslot(HMODULE m, const char *dll) {
    HMODULE t = GetModuleHandleA(dll);
    out(!m ? " modslot=zero" : m == t ? " modslot=target" : " modslot=other");
}

/// "observe <a>-<b> refs=<n>": the references, counted by unloading
/// (DllMain's detach line, if any, comes before it).
static void put_refs(const char *a, const char *b, const char *dll) {
    unsigned n = unload(dll);
    head(a, b);
    out("refs=");
    dec(n);
    out("\n");
}

static const char *const HOOKS[] = {"none", "stub", "null", "null-sys"};

static void hook_lines(const char *api, const char *target, const char *hk, const struct desc *x, const void *slot,
                       HMODULE t) {
    char k[160];
    unsigned n = 0;
    const char *parts[4] = {api, target, hk, 0};
    for (int i = 0; parts[i]; i++) {
        if (i)
            k[n++] = '-';
        for (const char *p = parts[i]; *p && n < 140; p++)
            k[n++] = *p;
    }
    k[n] = 0;
    if (dll_calls) {
        head(k, "dllhook");
        out("calls=");
        dec(dll_calls);
        out(" reason=");
        dec(h_reason);
        out(" size=");
        dec(h_size);
        out(h_desc == x->d ? " desc=same" : " desc=other");
        out(h_thunk == slot ? " thunk=same" : " thunk=other");
        out(" dll=[");
        out(h_dll);
        out("] byname=");
        dec(h_byname);
        if (h_byname == 1) {
            out(" proc=[");
            out(h_proc);
            out("]");
        } else {
            out(" proc=#");
            dec(h_ord);
        }
        out(!h_base ? " base=null" : h_base == (void *)t ? " base=target" : " base=other");
        out(" lasterror=");
        dec(h_lasterr);
        out("\n");
    }
    if (sys_calls) {
        head(k, "syshook");
        out("calls=");
        dec(sys_calls);
        out(" dll=[");
        out(s_dll);
        out("] proc=");
        if (s_proc[0]) {
            out("[");
            out(s_proc);
            out("]");
        } else {
            out("#");
            dec(s_ord);
        }
        out("\n");
    }
}

// ------------------------------------------------------------ resolve cases

static void resolve_case(const char *api, resolve_fn f, const char *target, struct desc *x, int j, int hook) {
    reset_all();
    char k[96];
    unsigned n = 0;
    for (const char *p = target; *p; p++)
        k[n++] = *p;
    k[n++] = '-';
    for (const char *p = HOOKS[hook]; *p; p++)
        k[n++] = *p;
    k[n] = 0;
    if (!x || j < 0) {
        head(api, k);
        out("noslot\n");
        return;
    }
    ULONGLONG *slot = &x->iat[j];
    int before = GetModuleHandleA(x->dll) != 0;
    DWORD pb = prot_of(slot);
    dll_hook_fn dh = hook == 0 ? 0 : hook == 1 ? hook_stub : hook_null;
    sys_hook_fn sh = hook == 3 ? sys_stub : 0;
    PVOID r = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        r = f(base, x->d, dh, sh, (PIMAGE_THUNK_DATA)slot, 0);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    ULONG_PTR now = (ULONG_PTR)*slot;
    DWORD pa = prot_of(slot);
    HMODULE t = GetModuleHandleA(x->dll);
    HMODULE ms = *x->modslot;
    head(api, k);
    if (exc) {
        out("exc:");
        hex(exc);
    } else {
        out("ret=");
        put_where((ULONG_PTR)r);
    }
    out(" slot=");
    put_where(now);
    out(" loaded=");
    dec(before);
    out("/");
    dec(t != 0);
    out(!ms ? " modslot=zero" : ms == t ? " modslot=target" : " modslot=other");
    out(" prot=");
    hex(pb);
    out("/");
    hex(pa);
    out(" e=");
    dec(e);
    out("\n");
    hook_lines(api, target, HOOKS[hook], x, slot, t);
    put_refs(api, k, x->dll);
}

static void resolve_family(const char *api, resolve_fn f) {
    struct desc *pd = desc_named(PRESENT, 0), *ad = desc_named(ABSENT, 0), *sd = desc_named(PRESENT, 1);
    for (int h = 0; h < 4; h++) {
        resolve_case(api, f, "present-name", pd, slot_of(pd, "dp_add", 0), h);
        resolve_case(api, f, "present-ordinal", pd, slot_of(pd, 0, 7), h);
        resolve_case(api, f, "present-noname", sd, 0, h);
        resolve_case(api, f, "present-noordinal", sd, 1, h);
        resolve_case(api, f, "absent-dll", ad, slot_of(ad, "da_fn", 0), h);
    }
}

static void fromdll_case(const char *api, fromdll_fn f, const char *key, const char *name, const char *dll,
                         int preload, ULONG flags) {
    reset_all();
    struct desc *x = desc_named(dll, 0);
    if (preload)
        LoadLibraryA(dll);
    int before = GetModuleHandleA(dll) != 0;
    LONG st = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        st = f(base, name, flags);
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    char k[64];
    unsigned n = 0;
    for (const char *p = key; *p; p++)
        k[n++] = *p;
    k[n++] = '-';
    for (const char *p = num(flags); *p; p++)
        k[n++] = *p;
    k[n] = 0;
    head(api, k);
    if (exc) {
        out("exc:");
        hex(exc);
    } else {
        out("st=");
        hex((unsigned)st);
    }
    unsigned bound = 0;
    for (unsigned j = 0; x && j < x->n; j++)
        if (x->iat[j] != x->saved[j])
            bound++;
    out(" bound=");
    dec(bound);
    out("/");
    dec(x ? x->n : 0);
    out(" loaded=");
    dec(before);
    out("/");
    dec(GetModuleHandleA(dll) != 0);
    if (x)
        put_modslot(*x->modslot, dll);
    out(" e=");
    dec(e);
    out("\n");
    for (unsigned j = 0; x && j < x->n; j++)
        if (x->iat[j] != x->saved[j]) {
            head(api, k);
            out("slot-");
            dec(j);
            out("=");
            put_where((ULONG_PTR)x->iat[j]);
            out("\n");
        }
    put_refs(api, k, dll);
}

static void fromdll_family(const char *api, fromdll_fn f) {
    for (ULONG flags = 0; flags < 3; flags++) {
        fromdll_case(api, f, "present", PRESENT, PRESENT, 0, flags);
        fromdll_case(api, f, "present-loaded", PRESENT, PRESENT, 1, flags);
        fromdll_case(api, f, "present-upper", "M9_DELAY_PRESENT.DLL", PRESENT, 1, flags);
        fromdll_case(api, f, "absent", ABSENT, ABSENT, 0, flags);
    }
}

// ------------------------------------------------------------ thunks

static void thunk_case(const char *import, int which, int hook) {
    reset_all();
    helper_calls = 0;
    helper_hook = hook == 0 ? 0 : hook == 1 ? hook_stub : hook_null;
    struct desc *x = which == 3 ? desc_named(ABSENT, 0) : desc_named(PRESENT, 0);
    int j = which == 0 ? slot_of(x, "dp_add", 0)
            : which == 1 ? slot_of(x, "dp_value", 0)
            : which == 2 ? slot_of(x, 0, 7)
                         : slot_of(x, "da_fn", 0);
    long long r = 0;
    DWORD exc = 0;
    __try {
        r = which == 0 ? dp_add(2, 3) : which == 1 ? dp_value() : which == 2 ? dp_ordinal() : da_fn();
    } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    char k[64];
    unsigned n = 0;
    for (const char *p = import; *p; p++)
        k[n++] = *p;
    k[n++] = '-';
    for (const char *p = HOOKS[hook]; *p; p++)
        k[n++] = *p;
    k[n] = 0;
    head("delay-thunk", k);
    if (exc) {
        out("exc:");
        hex(exc);
    } else {
        out("ret=");
        dec(r);
    }
    out(" slot=");
    if (x && j >= 0)
        put_where((ULONG_PTR)x->iat[j]);
    else
        out("noslot");
    out(" helper-calls=");
    dec(helper_calls);
    HMODULE t = GetModuleHandleA(x ? x->dll : PRESENT);
    out("\n");
    hook_lines("delay-thunk", import, HOOKS[hook], x, x && j >= 0 ? &x->iat[j] : 0, t);
    put_refs("delay-thunk", k, x ? x->dll : PRESENT);
    helper_hook = 0;
}

// ------------------------------------------------------------ families

static void family_delay(void) {
    if (r_k32)
        resolve_family("delay-ResolveDelayLoadedAPI", r_k32);
    if (r_nt)
        resolve_family("delay-LdrResolveDelayLoadedAPI", r_nt);
    if (f_k32)
        fromdll_family("delay-ResolveDelayLoadsFromDll", f_k32);
    if (f_nt)
        fromdll_family("delay-LdrResolveDelayLoadsFromDll", f_nt);
}

static void family_thunk(void) {
    thunk_case("dp_add", 0, 0);
    thunk_case("dp_value", 1, 0);
    thunk_case("dp_ordinal", 2, 0);
    for (int h = 0; h < 3; h++)
        thunk_case("da_fn", 3, h);
}

void entry(void) {
    tr_init();
    base = (unsigned char *)&__ImageBase;
    image_end = (ULONG_PTR)base + nt_headers(base)->OptionalHeader.SizeOfImage;
    k32_ = GetModuleHandleW(L"kernel32.dll");
    nt_ = GetModuleHandleW(L"ntdll.dll");
    static const char *const apis[] = {"ResolveDelayLoadedAPI", "ResolveDelayLoadsFromDll", "DelayLoadFailureHook",
                                       "QueryOptionalDelayLoadedAPI", 0};
    for (unsigned i = 0; apis[i]; i++) {
        head("delay-api", apis[i]);
        dec(has_export(k32_, apis[i]));
        out("\n");
    }
    static const char *const ldr[] = {"LdrResolveDelayLoadedAPI", "LdrResolveDelayLoadsFromDll",
                                      "LdrQueryOptionalDelayLoadedAPI", 0};
    for (unsigned i = 0; ldr[i]; i++) {
        head("delay-api", ldr[i]);
        dec(has_export(nt_, ldr[i]));
        out("\n");
    }
    if (has_export(k32_, "ResolveDelayLoadedAPI"))
        r_k32 = (resolve_fn)(void *)resolve(k32_, "ResolveDelayLoadedAPI");
    else
        resolve(k32_, "ResolveDelayLoadedAPI");
    if (has_export(nt_, "LdrResolveDelayLoadedAPI"))
        r_nt = (resolve_fn)(void *)resolve(nt_, "LdrResolveDelayLoadedAPI");
    else
        resolve(nt_, "LdrResolveDelayLoadedAPI");
    if (has_export(k32_, "ResolveDelayLoadsFromDll"))
        f_k32 = (fromdll_fn)(void *)resolve(k32_, "ResolveDelayLoadsFromDll");
    else
        resolve(k32_, "ResolveDelayLoadsFromDll");
    if (has_export(nt_, "LdrResolveDelayLoadsFromDll"))
        f_nt = (fromdll_fn)(void *)resolve(nt_, "LdrResolveDelayLoadsFromDll");
    else
        resolve(nt_, "LdrResolveDelayLoadsFromDll");
    find_descs();
    if (fam("delay", family_delay) && fam("thunk", family_thunk))
        out("observe done\n");
    ExitProcess(0);
}
