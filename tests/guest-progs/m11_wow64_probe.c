// level: crt
// arch: x86
// link: advapi32
//
// M11 WoW64 (D875, D876, D1124 to D1126): an observation-only probe of what
// Windows' WoW64 shows a 32-bit program, run natively by
// .github/workflows/m11-wow64-windows.yml. No verdict and no golden: every
// line is "<family>.<name>: <value>", and the program exits 0. The same
// source is built a second time as m11_wow64_probe_laa.exe with
// IMAGE_FILE_LARGE_ADDRESS_AWARE; "image.laa" says which one ran.
//
// It prints no address, pid, path, SID, user or machine name: addresses are
// compared with fixed limits ("below_2gib: yes"), paths are reduced to their
// last component or compared, and only Windows' own constants are printed
// as values.
//
// Families:
//   image    the probe's own LARGE_ADDRESS_AWARE flag
//   wow      IsWow64Process, IsWow64Process2, ProcessWow64Information
//   sysinfo  GetSystemInfo against GetNativeSystemInfo, SystemBasicInformation
//   kusd     KUSER_SHARED_DATA read at 0x7FFE0000 from 32-bit code
//   va       where the image, stack, heap and allocations land; fixed bases
//            above 2 GiB and 4 GiB; MEM_TOP_DOWN; VirtualQuery past the end
//   teb      fs:[0x18], fs:[0x30], WowTebOffset, WOW32Reserved against
//            ntdll!Wow64Transition, the PEB32's fields
//   seg      the segment selectors 32-bit code runs with
//   fs       System32 to SysWOW64 redirection, its exempt folders, Sysnative,
//            Wow64DisableWow64FsRedirection
//   reg      WOW6432Node redirection under HKLM\SOFTWARE and HKCU\Software,
//            KEY_WOW64_32KEY and KEY_WOW64_64KEY
//   env      the processor and program-files variables
//   align    STATUS_DATATYPE_MISALIGNMENT for 32-bit callers
//   seh      a fault through a VEH and through an fs:[0] frame: the record
//            and CONTEXT a 32-bit handler gets
//   raw      int 0x2e, int 0x80, sysenter and syscall, each in a child
//            process of this program ("raw <n>" on its command line)

#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

typedef LONG NTSTATUS;
typedef NTSTATUS(WINAPI *NtQueryInformationProcess_t)(HANDLE, ULONG, PVOID, ULONG, PULONG);
typedef NTSTATUS(WINAPI *NtQuerySystemInformation_t)(ULONG, PVOID, ULONG, PULONG);
typedef NTSTATUS(WINAPI *NtQueryInformationFile_t)(HANDLE, PVOID, PVOID, ULONG, ULONG);
typedef NTSTATUS(WINAPI *NtAllocateVirtualMemory_t)(HANDLE, PVOID *, ULONG_PTR, PSIZE_T, ULONG, ULONG);
typedef NTSTATUS(WINAPI *NtQueryKey_t)(HANDLE, ULONG, PVOID, ULONG, PULONG);
typedef BOOL(WINAPI *IsWow64Process2_t)(HANDLE, USHORT *, USHORT *);
typedef UINT(WINAPI *GetSystemWow64Directory2W_t)(LPWSTR, UINT, WORD);

static HMODULE ntdll_, k32_;

static void *nt(const char *name) {
    return (void *)GetProcAddress(ntdll_, name);
}

static const char *yn(int b) {
    return b ? "yes" : "no";
}

static int below(const void *p, unsigned long long limit) {
    return (unsigned long long)(ULONG_PTR)p < limit;
}

#define TWO_GIB 0x80000000ull
#define FOUR_GIB 0x100000000ull

// The last component of a path: a folder or file name, never the full path.
static const WCHAR *last_component(const WCHAR *p) {
    const WCHAR *s = wcsrchr(p, L'\\');
    return s ? s + 1 : p;
}

// ---------------------------------------------------------------- image

static int image_laa(void) {
    BYTE *base = (BYTE *)GetModuleHandleW(NULL);
    IMAGE_NT_HEADERS32 *nt_headers = (IMAGE_NT_HEADERS32 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    return (nt_headers->FileHeader.Characteristics & IMAGE_FILE_LARGE_ADDRESS_AWARE) != 0;
}

static void family_image(void) {
    BYTE *base = (BYTE *)GetModuleHandleW(NULL);
    IMAGE_NT_HEADERS32 *h = (IMAGE_NT_HEADERS32 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    printf("image.machine: 0x%04x\n", h->FileHeader.Machine);
    printf("image.magic: 0x%03x\n", h->OptionalHeader.Magic);
    printf("image.laa: %s\n", yn(image_laa()));
}

// ---------------------------------------------------------------- wow

static void family_wow(void) {
    BOOL w = FALSE;
    BOOL ok = IsWow64Process(GetCurrentProcess(), &w);
    printf("wow.is_wow64_process: ok=%s value=%d\n", yn(ok), (int)w);
    IsWow64Process2_t f = (IsWow64Process2_t)GetProcAddress(k32_, "IsWow64Process2");
    if (!f) {
        printf("wow.is_wow64_process2: missing\n");
    } else {
        USHORT pm = 0xFFFF, nm = 0xFFFF;
        ok = f(GetCurrentProcess(), &pm, &nm);
        printf("wow.is_wow64_process2: ok=%s process_machine=0x%04x native_machine=0x%04x\n", yn(ok), pm, nm);
    }
    NtQueryInformationProcess_t q = (NtQueryInformationProcess_t)nt("NtQueryInformationProcess");
    ULONG_PTR info = 0;
    ULONG len = 0xFFFFFFFF;
    NTSTATUS s = q(GetCurrentProcess(), 26 /* ProcessWow64Information */, &info, sizeof info, &len);
    BYTE *teb = (BYTE *)NtCurrentTeb();
    void *peb = *(void **)(teb + 0x30);
    printf("wow.process_wow64_information: status=0x%08lx return_length=%lu nonzero=%s equals_peb32=%s\n",
           (unsigned long)s, len, yn(info != 0), yn((void *)info == peb));
    s = q(GetCurrentProcess(), 26, &info, 8, &len);
    printf("wow.process_wow64_information_len8: status=0x%08lx\n", (unsigned long)s);
}

// ---------------------------------------------------------------- sysinfo

static void print_sysinfo(const char *name, SYSTEM_INFO *si) {
    printf("sysinfo.%s: arch=%u page=0x%lx granularity=0x%lx min=0x%08lx max=0x%08lx level=%u\n", name,
           si->wProcessorArchitecture, si->dwPageSize, si->dwAllocationGranularity,
           (unsigned long)(ULONG_PTR)si->lpMinimumApplicationAddress,
           (unsigned long)(ULONG_PTR)si->lpMaximumApplicationAddress, si->wProcessorLevel);
}

static void family_sysinfo(void) {
    SYSTEM_INFO a, b;
    GetSystemInfo(&a);
    GetNativeSystemInfo(&b);
    print_sysinfo("get_system_info", &a);
    print_sysinfo("get_native_system_info", &b);
    printf("sysinfo.processors_equal: %s\n", yn(a.dwNumberOfProcessors == b.dwNumberOfProcessors));
    printf("sysinfo.active_mask_equal: %s\n", yn(a.dwActiveProcessorMask == b.dwActiveProcessorMask));

    // SYSTEM_BASIC_INFORMATION (x86 layout, 44 bytes).
    ULONG sbi[11];
    memset(sbi, 0xCC, sizeof sbi);
    ULONG len = 0;
    NtQuerySystemInformation_t q = (NtQuerySystemInformation_t)nt("NtQuerySystemInformation");
    NTSTATUS s = q(0, sbi, sizeof sbi, &len);
    printf("sysinfo.basic: status=0x%08lx length=%lu page=0x%lx granularity=0x%lx min=0x%08lx max=0x%08lx\n",
           (unsigned long)s, len, sbi[2], sbi[7], sbi[8], sbi[9]);

    WCHAR dir[MAX_PATH];
    UINT n = GetSystemWow64DirectoryW(dir, MAX_PATH);
    printf("sysinfo.system_wow64_directory: length_nonzero=%s last=%ls\n", yn(n != 0), n ? last_component(dir) : L"-");
    n = GetSystemDirectoryW(dir, MAX_PATH);
    printf("sysinfo.system_directory: last=%ls\n", n ? last_component(dir) : L"-");
    GetSystemWow64Directory2W_t f = (GetSystemWow64Directory2W_t)GetProcAddress(k32_, "GetSystemWow64Directory2W");
    if (!f) {
        f = (GetSystemWow64Directory2W_t)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"),
                                                          "GetSystemWow64Directory2W");
    }
    if (f) {
        n = f(dir, MAX_PATH, IMAGE_FILE_MACHINE_I386);
        printf("sysinfo.system_wow64_directory2_i386: last=%ls\n", n ? last_component(dir) : L"-");
        n = f(dir, MAX_PATH, IMAGE_FILE_MACHINE_AMD64);
        printf("sysinfo.system_wow64_directory2_amd64: result=%u error=%lu\n", n, n ? 0 : GetLastError());
    } else {
        printf("sysinfo.system_wow64_directory2: missing\n");
    }
}

// ---------------------------------------------------------------- kusd

static void family_kusd(void) {
    volatile BYTE *k = (volatile BYTE *)0x7FFE0000;
    printf("kusd.nt_major: %lu\n", *(volatile ULONG *)(k + 0x26C));
    printf("kusd.nt_minor: %lu\n", *(volatile ULONG *)(k + 0x270));
    printf("kusd.native_processor_architecture: %u\n", *(volatile USHORT *)(k + 0x26A));
    printf("kusd.image_number_low_high: 0x%04x 0x%04x\n", *(volatile USHORT *)(k + 0x2C),
           *(volatile USHORT *)(k + 0x2E));
    MEMORY_BASIC_INFORMATION m;
    SIZE_T r = VirtualQuery((void *)k, &m, sizeof m);
    printf("kusd.query: ok=%s state=0x%lx protect=0x%lx type=0x%lx region_is_page=%s\n", yn(r != 0), m.State,
           m.Protect, m.Type, yn(m.RegionSize == 0x1000));
}

// ---------------------------------------------------------------- va

static void query_at(const char *name, unsigned long addr) {
    MEMORY_BASIC_INFORMATION m;
    memset(&m, 0, sizeof m);
    SetLastError(0);
    SIZE_T r = VirtualQuery((void *)(ULONG_PTR)addr, &m, sizeof m);
    printf("va.query_%s: result=%lu error=%lu state=0x%lx\n", name, (unsigned long)r, r ? 0 : GetLastError(),
           r ? m.State : 0);
}

static void alloc_at(const char *name, unsigned long addr) {
    SetLastError(0);
    void *p = VirtualAlloc((void *)(ULONG_PTR)addr, 0x10000, MEM_RESERVE, PAGE_READWRITE);
    printf("va.alloc_at_%s: ok=%s error=%lu at_requested=%s\n", name, yn(p != NULL), p ? 0 : GetLastError(),
           yn(p == (void *)(ULONG_PTR)addr));
    if (p) {
        VirtualFree(p, 0, MEM_RELEASE);
    }
}

static void family_va(void) {
    int local = 0;
    printf("va.image_below_2gib: %s\n", yn(below(GetModuleHandleW(NULL), TWO_GIB)));
    printf("va.stack_below_2gib: %s\n", yn(below(&local, TWO_GIB)));
    printf("va.heap_below_2gib: %s\n", yn(below(GetProcessHeap(), TWO_GIB)));
    printf("va.ntdll_below_2gib: %s\n", yn(below(ntdll_, TWO_GIB)));
    printf("va.kernel32_below_2gib: %s\n", yn(below(k32_, TWO_GIB)));
    BYTE *teb = (BYTE *)NtCurrentTeb();
    printf("va.teb_below_2gib: %s\n", yn(below(teb, TWO_GIB)));

    void *p = VirtualAlloc(NULL, 0x10000, MEM_RESERVE, PAGE_READWRITE);
    printf("va.reserve_below_2gib: %s\n", yn(p && below(p, TWO_GIB)));
    VirtualFree(p, 0, MEM_RELEASE);
    p = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_TOP_DOWN, PAGE_READWRITE);
    printf("va.top_down: ok=%s below_2gib=%s above_0x7f000000=%s\n", yn(p != NULL), yn(p && below(p, TWO_GIB)),
           yn(p && !below(p, 0x7F000000ull)));
    VirtualFree(p, 0, MEM_RELEASE);

    // As many 64 MiB reservations as fit: does any land above 2 GiB, and
    // where does the space end? Released afterwards.
    void *blocks[128];
    int n = 0, above2 = 0;
    unsigned long long highest_end = 0;
    while (n < 128) {
        void *b = VirtualAlloc(NULL, 0x4000000, MEM_RESERVE, PAGE_NOACCESS);
        if (!b) {
            break;
        }
        blocks[n++] = b;
        if (!below(b, TWO_GIB)) {
            above2 = 1;
        }
        unsigned long long end = (unsigned long long)(ULONG_PTR)b + 0x4000000ull;
        if (end > highest_end) {
            highest_end = end;
        }
    }
    printf("va.fill_64mib: any_above_2gib=%s highest_end_at_most_2gib=%s highest_end_at_most_4gib=%s\n",
           yn(above2), yn(highest_end <= TWO_GIB), yn(highest_end <= FOUR_GIB));
    for (int i = 0; i < n; i++) {
        VirtualFree(blocks[i], 0, MEM_RELEASE);
    }

    alloc_at("0x7ffd0000", 0x7FFD0000);
    alloc_at("0x80000000", 0x80000000);
    alloc_at("0xc0000000", 0xC0000000);
    alloc_at("0xfffd0000", 0xFFFD0000);
    query_at("0x7ffe0000", 0x7FFE0000);
    query_at("0x7ffef000", 0x7FFEF000);
    query_at("0x7fff0000", 0x7FFF0000);
    query_at("0x80000000", 0x80000000);
    query_at("0xfffe0000", 0xFFFE0000);
    query_at("0xffff0000", 0xFFFF0000);

    NtAllocateVirtualMemory_t a = (NtAllocateVirtualMemory_t)nt("NtAllocateVirtualMemory");
    PVOID base = NULL;
    SIZE_T size = 0x10000;
    NTSTATUS s = a(GetCurrentProcess(), &base, 0, &size, MEM_RESERVE, PAGE_READWRITE);
    printf("va.nt_allocate_zero_bits_0: status=0x%08lx below_2gib=%s\n", (unsigned long)s, yn(below(base, TWO_GIB)));
    if (s == 0) {
        VirtualFree(base, 0, MEM_RELEASE);
    }
    base = NULL;
    size = 0x10000;
    s = a(GetCurrentProcess(), &base, 2, &size, MEM_RESERVE, PAGE_READWRITE);
    printf("va.nt_allocate_zero_bits_2: status=0x%08lx below_1gib=%s\n", (unsigned long)s,
           yn(below(base, 0x40000000ull)));
    if (s == 0) {
        VirtualFree(base, 0, MEM_RELEASE);
    }
}

// ---------------------------------------------------------------- teb

static ULONG fs_read(ULONG offset) {
    ULONG v;
    __asm__ volatile("movl %%fs:(%1), %0" : "=r"(v) : "r"(offset));
    return v;
}

static void family_teb(void) {
    BYTE *teb = (BYTE *)NtCurrentTeb();
    printf("teb.fs_0x18_is_teb: %s\n", yn(fs_read(0x18) == (ULONG)(ULONG_PTR)teb));
    BYTE *peb = (BYTE *)(ULONG_PTR)fs_read(0x30);
    printf("teb.fs_0x30_is_peb: %s\n", yn(peb == *(BYTE **)(teb + 0x30)));
    printf("teb.fs_0x24_is_tid: %s\n", yn(fs_read(0x24) == GetCurrentThreadId()));
    printf("teb.fs_0x20_is_pid: %s\n", yn(fs_read(0x20) == GetCurrentProcessId()));
    printf("teb.wow_teb_offset: %ld\n", *(LONG *)(teb + 0xFDC));
    ULONG wow32 = fs_read(0xC0);
    ULONG *transition = (ULONG *)GetProcAddress(ntdll_, "Wow64Transition");
    printf("teb.wow32reserved_nonzero: %s\n", yn(wow32 != 0));
    printf("teb.wow64transition_export: %s\n", yn(transition != NULL));
    if (transition) {
        printf("teb.wow32reserved_equals_wow64transition: %s\n", yn(*transition == wow32));
    }
    if (wow32) {
        BYTE *code = (BYTE *)(ULONG_PTR)wow32;
        printf("teb.transition_first_byte: 0x%02x\n", code[0]);
        if (code[0] == 0xEA) {
            printf("teb.transition_far_jump_selector: 0x%04x\n", *(USHORT *)(code + 5));
        }
    }
    // The TEB64 sits below the TEB32 (WowTebOffset): its NtTib.Self.
    LONG off = *(LONG *)(teb + 0xFDC);
    if (off < 0) {
        BYTE *teb64 = teb + off;
        unsigned long long self64 = *(unsigned long long *)(teb64 + 0x30);
        printf("teb.teb64_self_matches: %s\n", yn(self64 == (unsigned long long)(ULONG_PTR)teb64));
        printf("teb.teb64_wow_teb_offset: %ld\n", *(LONG *)(teb64 + 0x180C));
    }
    printf("peb.image_base_is_module: %s\n", yn(*(void **)(peb + 0x08) == GetModuleHandleW(NULL)));
    printf("peb.ldr_below_2gib: %s\n", yn(below(*(void **)(peb + 0x0C), TWO_GIB)));
    printf("peb.process_parameters_below_2gib: %s\n", yn(below(*(void **)(peb + 0x10), TWO_GIB)));
    printf("peb.process_heap_is_heap: %s\n", yn(*(HANDLE *)(peb + 0x18) == GetProcessHeap()));
    printf("peb.os_version: %lu.%lu.%u\n", *(ULONG *)(peb + 0xA4), *(ULONG *)(peb + 0xA8), *(USHORT *)(peb + 0xAC));
    printf("peb.number_of_processors_matches: %s\n", yn(*(ULONG *)(peb + 0x64) == (ULONG)GetActiveProcessorCount(0xFFFF)));
    printf("peb.being_debugged: %u\n", *(BYTE *)(peb + 0x02));
}

// ---------------------------------------------------------------- seg

static void family_seg(void) {
    unsigned short cs, ds, es, ss, fs, gs;
    __asm__ volatile("mov %%cs, %0" : "=r"(cs));
    __asm__ volatile("mov %%ds, %0" : "=r"(ds));
    __asm__ volatile("mov %%es, %0" : "=r"(es));
    __asm__ volatile("mov %%ss, %0" : "=r"(ss));
    __asm__ volatile("mov %%fs, %0" : "=r"(fs));
    __asm__ volatile("mov %%gs, %0" : "=r"(gs));
    printf("seg.cs: 0x%02x\nseg.ds: 0x%02x\nseg.es: 0x%02x\nseg.ss: 0x%02x\nseg.fs: 0x%02x\nseg.gs: 0x%02x\n", cs,
           ds, es, ss, fs, gs);
}

// ---------------------------------------------------------------- fs

// The machine of the PE file at `path`, 0 if it cannot be read.
static unsigned machine_of(const WCHAR *path) {
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        return 0;
    }
    BYTE buf[1024];
    DWORD got = 0;
    unsigned m = 0;
    if (ReadFile(h, buf, sizeof buf, &got, NULL) && got >= 0x40) {
        DWORD e = *(DWORD *)(buf + 0x3C);
        if (e + 6 <= got) {
            m = *(USHORT *)(buf + e + 4);
        }
    }
    CloseHandle(h);
    return m;
}

static void file_line(const char *name, const WCHAR *windir, const WCHAR *rel) {
    WCHAR path[MAX_PATH * 2];
    swprintf(path, MAX_PATH * 2, L"%ls\\%ls", windir, rel);
    DWORD a = GetFileAttributesW(path);
    printf("fs.%s: exists=%s machine=0x%04x\n", name, yn(a != INVALID_FILE_ATTRIBUTES), machine_of(path));
}

static void family_fs(void) {
    WCHAR windir[MAX_PATH];
    GetWindowsDirectoryW(windir, MAX_PATH);
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(k32_, path, MAX_PATH);
    WCHAR *slash = wcsrchr(path, L'\\');
    if (slash) {
        *slash = 0;
    }
    printf("fs.kernel32_loaded_from: %ls\n", last_component(path));
    file_line("system32_kernel32", windir, L"System32\\kernel32.dll");
    file_line("syswow64_kernel32", windir, L"SysWOW64\\kernel32.dll");
    file_line("sysnative_kernel32", windir, L"Sysnative\\kernel32.dll");
    file_line("system32_drivers_etc_hosts", windir, L"System32\\drivers\\etc\\hosts");
    file_line("syswow64_drivers_etc_hosts", windir, L"SysWOW64\\drivers\\etc\\hosts");
    file_line("system32_catroot", windir, L"System32\\catroot");
    file_line("system32_spool", windir, L"System32\\spool");
    file_line("system32_driverstore", windir, L"System32\\DriverStore");
    file_line("system32_wow64cpu", windir, L"System32\\wow64cpu.dll");
    file_line("syswow64_wow64cpu", windir, L"SysWOW64\\wow64cpu.dll");
    PVOID old = NULL;
    BOOL ok = Wow64DisableWow64FsRedirection(&old);
    printf("fs.disable_redirection: ok=%s\n", yn(ok));
    file_line("disabled_system32_kernel32", windir, L"System32\\kernel32.dll");
    file_line("disabled_sysnative_kernel32", windir, L"Sysnative\\kernel32.dll");
    file_line("disabled_system32_wow64cpu", windir, L"System32\\wow64cpu.dll");
    ok = Wow64RevertWow64FsRedirection(old);
    printf("fs.revert_redirection: ok=%s\n", yn(ok));
    file_line("reverted_system32_kernel32", windir, L"System32\\kernel32.dll");
    // A FindFirstFile walk sees the redirected folder.
    WCHAR pattern[MAX_PATH * 2];
    swprintf(pattern, MAX_PATH * 2, L"%ls\\System32\\wow64cpu.dll", windir);
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW(pattern, &fd);
    printf("fs.find_system32_wow64cpu: found=%s\n", yn(h != INVALID_HANDLE_VALUE));
    if (h != INVALID_HANDLE_VALUE) {
        FindClose(h);
    }
}

// ---------------------------------------------------------------- reg

static void key_name(const char *name, HKEY k) {
    NtQueryKey_t q = (NtQueryKey_t)nt("NtQueryKey");
    BYTE buf[1024];
    ULONG len = 0;
    NTSTATUS s = q(k, 3 /* KeyNameInformation */, buf, sizeof buf - 2, &len);
    if (s != 0) {
        printf("reg.%s_name: status=0x%08lx\n", name, (unsigned long)s);
        return;
    }
    ULONG bytes = *(ULONG *)buf;
    WCHAR *w = (WCHAR *)(buf + 4);
    w[bytes / 2] = 0;
    // Only the HKLM tree is printed: HKCU's carries the user's SID.
    if (wcsncmp(w, L"\\REGISTRY\\MACHINE\\", 18) == 0) {
        printf("reg.%s_name: %ls\n", name, w);
    } else {
        // \REGISTRY\USER\<sid>\rest: the part after the SID.
        WCHAR *tail = wcsncmp(w, L"\\REGISTRY\\USER\\", 15) == 0 ? wcschr(w + 15, L'\\') : NULL;
        printf("reg.%s_name: \\REGISTRY\\USER\\<user>%ls\n", name, tail ? tail : L"?");
    }
}

static void open_line(const char *name, HKEY root, const WCHAR *path, REGSAM extra) {
    HKEY k;
    LONG r = RegOpenKeyExW(root, path, 0, KEY_READ | extra, &k);
    printf("reg.%s: result=%ld\n", name, r);
    if (r == 0) {
        RegCloseKey(k);
    }
}

static void family_reg(void) {
    HKEY k;
    DWORD disp = 0;
    LONG r = RegCreateKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineWow64Probe", 0, NULL, REG_OPTION_VOLATILE,
                             KEY_ALL_ACCESS, NULL, &k, &disp);
    printf("reg.hklm_create: result=%ld\n", r);
    if (r == 0) {
        key_name("hklm_created", k);
        RegCloseKey(k);
        open_line("hklm_open_default", HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineWow64Probe", 0);
        open_line("hklm_open_32key", HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineWow64Probe", KEY_WOW64_32KEY);
        open_line("hklm_open_64key", HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineWow64Probe", KEY_WOW64_64KEY);
        open_line("hklm_open_wow6432node_64key", HKEY_LOCAL_MACHINE, L"SOFTWARE\\WOW6432Node\\MinwineWow64Probe",
                  KEY_WOW64_64KEY);
        open_line("hklm_open_wow6432node_default", HKEY_LOCAL_MACHINE,
                  L"SOFTWARE\\WOW6432Node\\MinwineWow64Probe", 0);
        r = RegDeleteKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineWow64Probe", KEY_WOW64_32KEY, 0);
        printf("reg.hklm_delete: result=%ld\n", r);
    }
    r = RegCreateKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineWow64Probe64", 0, NULL, REG_OPTION_VOLATILE,
                        KEY_ALL_ACCESS | KEY_WOW64_64KEY, NULL, &k, &disp);
    printf("reg.hklm_create_64key: result=%ld\n", r);
    if (r == 0) {
        key_name("hklm_created_64key", k);
        RegCloseKey(k);
        open_line("hklm64_open_default", HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineWow64Probe64", 0);
        r = RegDeleteKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\MinwineWow64Probe64", KEY_WOW64_64KEY, 0);
        printf("reg.hklm_delete_64key: result=%ld\n", r);
    }
    r = RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\MinwineWow64Probe", 0, NULL, REG_OPTION_VOLATILE,
                        KEY_ALL_ACCESS, NULL, &k, &disp);
    printf("reg.hkcu_create: result=%ld\n", r);
    if (r == 0) {
        key_name("hkcu_created", k);
        RegCloseKey(k);
        open_line("hkcu_open_64key", HKEY_CURRENT_USER, L"Software\\MinwineWow64Probe", KEY_WOW64_64KEY);
        r = RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\MinwineWow64Probe");
        printf("reg.hkcu_delete: result=%ld\n", r);
    }
    r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Classes", 0, KEY_READ, &k);
    if (r == 0) {
        key_name("hklm_software_classes", k);
        RegCloseKey(k);
    }
    r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion", 0, KEY_READ, &k);
    if (r == 0) {
        key_name("hklm_currentversion", k);
        WCHAR v[MAX_PATH];
        DWORD cb = sizeof v;
        if (RegQueryValueExW(k, L"ProgramFilesDir", NULL, NULL, (BYTE *)v, &cb) == 0) {
            printf("reg.program_files_dir: last=%ls\n", last_component(v));
        }
        RegCloseKey(k);
    }
}

// ---------------------------------------------------------------- env

static void env_line(const char *name, int last_only) {
    char v[1024];
    DWORD n = GetEnvironmentVariableA(name, v, sizeof v);
    if (!n) {
        printf("env.%s: <unset>\n", name);
        return;
    }
    const char *s = last_only ? strrchr(v, '\\') : NULL;
    printf("env.%s: %s\n", name, s ? s + 1 : v);
}

static void family_env(void) {
    env_line("PROCESSOR_ARCHITECTURE", 0);
    env_line("PROCESSOR_ARCHITEW6432", 0);
    env_line("ProgramFiles", 1);
    env_line("ProgramFiles(x86)", 1);
    env_line("ProgramW6432", 1);
    env_line("CommonProgramFiles", 1);
    env_line("CommonProgramFiles(x86)", 1);
    env_line("CommonProgramW6432", 1);
}

// ---------------------------------------------------------------- align

static void family_align(void) {
    NtQueryInformationProcess_t q = (NtQueryInformationProcess_t)nt("NtQueryInformationProcess");
    BYTE buf[64] __attribute__((aligned(16)));
    ULONG len;
    // PROCESS_BASIC_INFORMATION (24 bytes on x86) at offsets 0, 2 and 4.
    for (int off = 0; off <= 4; off += 2) {
        NTSTATUS s = q(GetCurrentProcess(), 0, buf + off, 24, &len);
        printf("align.process_basic_information_offset_%d: status=0x%08lx\n", off, (unsigned long)s);
    }
    NtQueryInformationFile_t f = (NtQueryInformationFile_t)nt("NtQueryInformationFile");
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    HANDLE h = CreateFileW(self, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    BYTE iosb[32] __attribute__((aligned(16)));
    BYTE out[64] __attribute__((aligned(16)));
    // IO_STATUS_BLOCK (8 bytes on x86) at offsets 0, 2 and 4;
    // FILE_POSITION_INFORMATION (class 14, a LARGE_INTEGER) at 0, 4.
    for (int off = 0; off <= 4; off += 2) {
        NTSTATUS s = f(h, iosb + off, out, 8, 14);
        printf("align.io_status_block_offset_%d: status=0x%08lx\n", off, (unsigned long)s);
    }
    NTSTATUS s = f(h, iosb, out + 4, 8, 14);
    printf("align.file_position_offset_4: status=0x%08lx\n", (unsigned long)s);
    s = f(h, iosb, out + 2, 8, 14);
    printf("align.file_position_offset_2: status=0x%08lx\n", (unsigned long)s);
    CloseHandle(h);
}

// ---------------------------------------------------------------- seh

static volatile LONG veh_code;
static volatile ULONG veh_params, veh_info0, veh_flags, veh_cs, veh_fs, veh_ds, veh_ss, veh_eip_is_address;
static volatile ULONG veh_info1_is_ffff;

static LONG CALLBACK veh(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != (DWORD)STATUS_ACCESS_VIOLATION) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    veh_code = e->ExceptionRecord->ExceptionCode;
    veh_params = e->ExceptionRecord->NumberParameters;
    veh_info0 = (ULONG)e->ExceptionRecord->ExceptionInformation[0];
    veh_info1_is_ffff = e->ExceptionRecord->ExceptionInformation[1] == 0xFFFFFFFF;
    veh_flags = e->ContextRecord->ContextFlags;
    veh_cs = e->ContextRecord->SegCs;
    veh_fs = e->ContextRecord->SegFs;
    veh_ds = e->ContextRecord->SegDs;
    veh_ss = e->ContextRecord->SegSs;
    veh_eip_is_address = e->ContextRecord->Eip == (ULONG)(ULONG_PTR)e->ExceptionRecord->ExceptionAddress;
    // The faulting instruction below is `movl %eax, (%ecx)`: two bytes.
    e->ContextRecord->Eip += 2;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void store_to(volatile ULONG *p) {
    __asm__ volatile(".byte 0x89, 0x01" ::"a"(1), "c"(p) : "memory");
}

typedef struct Frame {
    struct Frame *next;
    void *handler;
} Frame;

static volatile ULONG seh_called, seh_code, seh_flags, seh_frame_ok, seh_cs, seh_fs;

static EXCEPTION_DISPOSITION __cdecl seh_handler(EXCEPTION_RECORD *rec, void *frame, CONTEXT *ctx, void *dc) {
    (void)dc;
    seh_called++;
    seh_code = rec->ExceptionCode;
    seh_flags = rec->ExceptionFlags;
    seh_frame_ok = frame != NULL;
    seh_cs = ctx->SegCs;
    seh_fs = ctx->SegFs;
    ctx->Eip += 2;
    return ExceptionContinueExecution;
}

static void family_seh(void) {
    void *h = AddVectoredExceptionHandler(1, veh);
    store_to(NULL);
    RemoveVectoredExceptionHandler(h);
    printf("seh.veh: code=0x%08lx params=%lu info0=%lu info1_is_ffffffff=%s context_flags=0x%08lx\n",
           (unsigned long)veh_code, veh_params, veh_info0, yn(veh_info1_is_ffff), veh_flags);
    printf("seh.veh_segments: cs=0x%02lx fs=0x%02lx ds=0x%02lx ss=0x%02lx eip_is_address=%s\n", veh_cs, veh_fs,
           veh_ds, veh_ss, yn(veh_eip_is_address));
    printf("seh.fs0_nonzero: %s\n", yn(fs_read(0) != 0 && fs_read(0) != 0xFFFFFFFF));

    // A frame of our own at the head of the fs:[0] chain, on the stack:
    // the dispatcher refuses frames outside the thread's stack limits. The
    // image has no SafeSEH table (lld writes none for mingw), so the
    // handler is allowed. (Run 49922160311 had the frame in .data and the
    // fault was unhandled.)
    Frame frame;
    frame.next = (Frame *)(ULONG_PTR)fs_read(0);
    frame.handler = (void *)seh_handler;
    __asm__ volatile("movl %0, %%fs:0" ::"r"(&frame) : "memory");
    store_to(NULL);
    __asm__ volatile("movl %0, %%fs:0" ::"r"(frame.next) : "memory");
    printf("seh.frame: called=%lu code=0x%08lx flags=0x%lx frame_ok=%s cs=0x%02lx fs=0x%02lx\n", seh_called,
           (unsigned long)seh_code, seh_flags, yn(seh_frame_ok), seh_cs, seh_fs);
    IMAGE_LOAD_CONFIG_DIRECTORY32 *lc = NULL;
    BYTE *base = (BYTE *)GetModuleHandleW(NULL);
    IMAGE_NT_HEADERS32 *nh = (IMAGE_NT_HEADERS32 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_DATA_DIRECTORY d = nh->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_LOAD_CONFIG];
    if (d.VirtualAddress) {
        lc = (IMAGE_LOAD_CONFIG_DIRECTORY32 *)(base + d.VirtualAddress);
    }
    printf("seh.image_safeseh_table: %s\n", yn(lc && lc->SEHandlerTable != 0));
    printf("seh.image_no_seh_flag: %s\n", yn(nh->OptionalHeader.DllCharacteristics & IMAGE_DLLCHARACTERISTICS_NO_SEH));
}

// ---------------------------------------------------------------- raw

static LONG CALLBACK raw_veh(EXCEPTION_POINTERS *e) {
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    printf("raw.child: code=0x%08lx params=%lu info0=0x%lx info1=0x%lx eip_at_instruction=%s\n",
           (unsigned long)r->ExceptionCode, r->NumberParameters,
           r->NumberParameters > 0 ? (unsigned long)r->ExceptionInformation[0] : 0,
           r->NumberParameters > 1 ? (unsigned long)r->ExceptionInformation[1] : 0,
           yn(e->ContextRecord->Eip == (ULONG)(ULONG_PTR)r->ExceptionAddress));
    fflush(stdout);
    ExitProcess(0x77);
    return EXCEPTION_CONTINUE_SEARCH;
}

static int raw_child(int n) {
    AddVectoredExceptionHandler(1, raw_veh);
    ULONG eax = 0x20;
    switch (n) {
    case 0:
        __asm__ volatile("int $0x2e" : "+a"(eax)::"ecx", "edx", "memory");
        break;
    case 1:
        __asm__ volatile("int $0x80" : "+a"(eax)::"ecx", "edx", "memory");
        break;
    case 2:
        __asm__ volatile("sysenter" : "+a"(eax)::"ecx", "edx", "memory");
        break;
    case 3:
        __asm__ volatile("syscall" : "+a"(eax)::"ecx", "edx", "memory");
        break;
    }
    printf("raw.child: returned eax=0x%08lx\n", eax);
    return 0x55;
}

static void family_raw(void) {
    static const char *names[] = {"int_0x2e", "int_0x80", "sysenter", "syscall"};
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    for (int i = 0; i < 4; i++) {
        WCHAR cmd[MAX_PATH + 32];
        swprintf(cmd, MAX_PATH + 32, L"\"%ls\" raw %d", self, i);
        STARTUPINFOW si;
        PROCESS_INFORMATION pi;
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        printf("raw.%s:\n", names[i]);
        fflush(stdout);
        if (!CreateProcessW(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            printf("raw.%s_spawn: error=%lu\n", names[i], GetLastError());
            continue;
        }
        DWORD w = WaitForSingleObject(pi.hProcess, 30000);
        DWORD code = 0;
        if (w != WAIT_OBJECT_0) {
            TerminateProcess(pi.hProcess, 1);
            WaitForSingleObject(pi.hProcess, 5000);
        }
        GetExitCodeProcess(pi.hProcess, &code);
        printf("raw.%s_exit: waited=%s code=0x%08lx\n", names[i], yn(w == WAIT_OBJECT_0), code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    ntdll_ = GetModuleHandleW(L"ntdll.dll");
    k32_ = GetModuleHandleW(L"kernel32.dll");
    if (argc == 3 && strcmp(argv[1], "raw") == 0) {
        return raw_child(argv[2][0] - '0');
    }
    printf("probe: m11_wow64_probe\n");
    family_image();
    family_wow();
    family_sysinfo();
    family_kusd();
    family_va();
    family_teb();
    family_seg();
    family_fs();
    family_reg();
    family_env();
    family_align();
    family_seh();
    family_raw();
    printf("probe: done\n");
    return 0;
}
