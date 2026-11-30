// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 51 (D587, slice 1): an observation-only probe of everything the
// re-baseline to Windows 11 24H2 (build 26100) needs from a real
// windows-2025 machine (Windows Server 2025, build 26100): the version
// fields minwine reports, the API set schema the loader resolves through
// and ntdll's system call stubs. No verdict and no golden: every line is
// "observe <family>-<key> <values...>" (or "observe apiset ..." and
// "observe syscall ...", whose lines are data for `cargo xtask api-ref`),
// and the program exits 0. It need not run under minwine.
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught), in this order:
// - peb: the PEB's version fields (OSMajorVersion, OSMinorVersion,
//   OSBuildNumber, OSCSDVersion, OSPlatformId, CSDVersion), NtGlobalFlag,
//   the ApiSetMap schema version and the last nonzero byte of the PEB page.
// - rtl: RtlGetVersion (OSVERSIONINFOW and OSVERSIONINFOEXW, every field),
//   RtlGetNtVersionNumbers, RtlGetNtProductType, RtlGetProductInfo,
//   RtlGetSuiteMask, RtlGetDeviceFamilyInfoEnum and its strings,
//   RtlVerifyVersionInfo against the real version.
// - win32: GetVersion, GetVersionExW/A and VerifyVersionInfoW without a
//   manifest (D59: 6.2.9200), GetProductInfo.
// - kusd: KUSER_SHARED_DATA at 0x7FFE0000 by offset (phnt's layout): the
//   version and product fields D31 lists and the static fields around them.
//   Machine-dependent fields print with a "machine-" key.
// - sysinfo: NtQuerySystemInformation's SystemBasicInformation and
//   SystemProcessorInformation (the classes minwine answers) and
//   SystemBuildVersionInformation (0xDE: the build lab strings).
// - registry: HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion: every
//   value's name, type and size, then the data of the version values only
//   (never ProductId, DigitalProductId, InstallDate, owner or organisation);
//   HKLM\SYSTEM\CurrentControlSet\Control\ProductOptions.
// - images: file version, TimeDateStamp, SizeOfImage and Microsoft symbol
//   server key of ntdll.dll, kernelbase.dll, kernel32.dll and
//   apisetschema.dll.
// - apiset: PEB->ApiSetMap (schema version 6 only; another version prints
//   one "apiset-unsupported" line), its size and SHA-256, then one line per
//   contract, sorted by name: "observe apiset <contract> <host|->
//   [importer=host ...]", the columns of api/apiset.txt (D18). Then
//   System32\apisetschema.dll: size, SHA-256, the .apiset section's SHA-256
//   and whether it equals the in-memory schema byte for byte; if not, the
//   section's contracts as "observe apiset-file ..." lines.
// - syscalls: every ntdll export named Nt* whose body is a system call stub
//   (4C 8B D1 B8 <imm32>), in export-table order: "observe syscall <name>
//   <number>"; Nt* exports without a stub as "observe syscall-nonstub".
//   Evidence of the build's call list only: minwine's numbers stay in
//   nt-types.
// - classes: the information class bounds of NtQuerySystemInformation,
//   NtQueryInformationProcess, NtQueryInformationThread,
//   NtQueryInformationToken, NtQueryInformationFile, NtSetInformationFile,
//   NtQueryVolumeInformationFile, NtQueryKey, NtQueryValueKey and
//   NtQueryObject (each class with a zero-length buffer, runs of equal
//   statuses folded as "lo-hi:status"); minwine's bounds name 10.0.19045.
// - comctl: comctl32's DllGetVersion without and with a Common-Controls 6.0
//   activation context, and the encoded identities of the context's
//   assemblies (D316, D398: 6.0.19041.1 and 5.82.19041.1 today).
// - dwm: DwmIsCompositionEnabled, DwmGetColorizationColor and, on a hidden
//   window, DwmGetWindowAttribute (4- and 16-byte buffers) and
//   DwmSetWindowAttribute (a 4-byte zero) for attributes 0 to 48 (D437).
//
// kernel32 and advapi32 (the registry functions) are the only imports; every
// other function is resolved at run time, so a family whose function is
// missing prints "observe missing <name>".
// Nothing prints an address, a handle, a pid or a path.
//
// Run: m9-iocp-windows with programs=m9_version_probe (runner windows-2025,
// the default). The output is filed unedited as
// docs/m9-evidence/task51-version-r<N>-windows/.

#include "m9probe.h"

#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wunused-variable"

void *memset(void *dst, int v, size_t n) {
    volatile unsigned char *d = dst;
    for (size_t i = 0; i < n; i++)
        d[i] = (unsigned char)v;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    volatile unsigned char *d = dst;
    const volatile unsigned char *s = src;
    for (size_t i = 0; i < n; i++)
        d[i] = s[i];
    return dst;
}

#define N(a) (sizeof(a) / sizeof((a)[0]))

// ------------------------------------------------------------ declarations

typedef LONG(NTAPI *rtl_get_version_fn)(OSVERSIONINFOEXW *);
typedef VOID(NTAPI *rtl_numbers_fn)(ULONG *, ULONG *, ULONG *);
typedef BOOLEAN(NTAPI *rtl_product_type_fn)(ULONG *);
typedef BOOLEAN(NTAPI *rtl_product_info_fn)(ULONG, ULONG, ULONG, ULONG, ULONG *);
typedef ULONG(NTAPI *rtl_suite_mask_fn)(void);
typedef VOID(NTAPI *rtl_family_fn)(ULONGLONG *, ULONG *, ULONG *);
typedef ULONG(NTAPI *rtl_family_string_fn)(ULONG *, ULONG *, WCHAR *, WCHAR *);
typedef LONG(NTAPI *rtl_verify_fn)(OSVERSIONINFOEXW *, ULONG, ULONGLONG);
typedef LONG(NTAPI *qsi_fn)(ULONG, PVOID, ULONG, PULONG);
typedef LONG(NTAPI *qsiex_fn)(ULONG, PVOID, ULONG, PVOID, ULONG, PULONG);
typedef LONG(NTAPI *qhandle_fn)(HANDLE, ULONG, PVOID, ULONG, PULONG);
typedef LONG(NTAPI *qfile_fn)(HANDLE, IO_STATUS_BLOCK *, PVOID, ULONG, ULONG);
typedef LONG(NTAPI *qvalue_fn)(HANDLE, UNICODE_STRING *, ULONG, PVOID, ULONG, PULONG);
typedef BOOLEAN(WINAPI *product_info_fn)(DWORD, DWORD, DWORD, DWORD, DWORD *);
typedef DWORD(WINAPI *ver_size_fn)(LPCWSTR, LPDWORD);
typedef BOOL(WINAPI *ver_info_fn)(LPCWSTR, DWORD, DWORD, LPVOID);
typedef BOOL(WINAPI *ver_query_fn)(LPCVOID, LPCWSTR, LPVOID *, PUINT);
typedef LONG(WINAPI *bhash_fn)(void *, void *, ULONG, void *, ULONG, void *, ULONG);

static HMODULE nt;
static unsigned char *page;  // 64 KiB scratch, VirtualAlloc'd in entry

static FARPROC ntp(const char *n) {
    return resolve(nt, n);
}

static unsigned u16_at(const unsigned char *p, unsigned off) {
    return (unsigned)p[off] | (unsigned)p[off + 1] << 8;
}
static unsigned u32_at(const unsigned char *p, unsigned off) {
    return u16_at(p, off) | u16_at(p, off + 2) << 16;
}
static unsigned long long u64_at(const unsigned char *p, unsigned off) {
    return (unsigned long long)u32_at(p, off) | (unsigned long long)u32_at(p, off + 4) << 32;
}

static unsigned char *peb_base(void) {
    return (unsigned char *)__readgsqword(0x60);
}

/// "observe <a>-<b>" with no trailing space: the k* pieces below add their
/// own leading space.
static void hd(const char *a, const char *b) {
    out("observe ");
    out(a);
    if (b && *b) {
        out("-");
        out(b);
    }
}

/// " key=value" pieces of one line.
static void kd(const char *k, long long v) {
    out(" ");
    out(k);
    out("=");
    dec(v);
}
static void kx(const char *k, unsigned long long v) {
    out(" ");
    out(k);
    out("=");
    hex(v);
}
static void kw(const char *k, const WCHAR *s, unsigned n) {
    out(" ");
    out(k);
    out("=");
    put_name(s, n);
}
static void nl(void) {
    out("\n");
}

/// Eight uppercase hex digits, then the rest in lowercase without leading
/// zeros: the Microsoft symbol server's key for an image.
static void put_symkey(unsigned tds, unsigned size) {
    static const char U[] = "0123456789ABCDEF", L[] = "0123456789abcdef";
    char b[24];
    int n = 0;
    for (int i = 7; i >= 0; i--)
        b[n++] = U[(tds >> (4 * i)) & 15];
    int started = 0;
    for (int i = 7; i >= 0; i--) {
        int d = (size >> (4 * i)) & 15;
        if (d || started || i == 0) {
            b[n++] = L[d];
            started = 1;
        }
    }
    out_n(b, (DWORD)n);
}

// ------------------------------------------------------------ SHA-256

static bhash_fn bcrypt_hash;

/// SHA-256 of `n` bytes in hex through bcrypt's SHA-256 pseudo-handle, or
/// "unavailable".
static void put_sha256(const void *p, unsigned n) {
    if (!bcrypt_hash) {
        HMODULE b = LoadLibraryW(L"bcrypt.dll");
        bcrypt_hash = b ? (bhash_fn)(void *)GetProcAddress(b, "BCryptHash") : 0;
    }
    unsigned char h[32];
    LONG st = bcrypt_hash ? bcrypt_hash((void *)0x41, 0, 0, (void *)p, n, h, 32) : -1;
    if (st != 0) {
        out("unavailable");
        return;
    }
    put_hexbytes(h, 32);
}

// ------------------------------------------------------------ peb

static void fam_peb(void) {
    unsigned char *p = peb_base();
    hd("peb", "version");
    kd("major", u32_at(p, 0x118));
    kd("minor", u32_at(p, 0x11C));
    kd("build", u16_at(p, 0x120));
    kx("csd", u16_at(p, 0x122));
    kd("platform", u32_at(p, 0x124));
    nl();
    // UNICODE_STRING CSDVersion at 0x2E8.
    hd("peb", "csd-version");
    unsigned len = u16_at(p, 0x2E8), max = u16_at(p, 0x2EA);
    const WCHAR *s = (const WCHAR *)u64_at(p, 0x2F0);
    kd("length", len);
    kd("maximum", max);
    out(" buffer=");
    out(s ? "set" : "null");
    if (s)
        kw("text", s, len / 2);
    nl();
    obs_hex("peb", "nt-global-flag", u32_at(p, 0xBC));
    const unsigned char *map = (const unsigned char *)u64_at(p, 0x68);
    head("peb", "api-set-map");
    out(map ? "set" : "null");
    if (map)
        kd("version", u32_at(map, 0));
    nl();
    // The PEB is page-aligned; the rest of its page is zero on Windows, so
    // the last nonzero byte bounds the fields in use.
    head("peb", "page-last-nonzero");
    if (((ULONG_PTR)p & 0xFFF) != 0) {
        out("not-page-aligned");
    } else {
        int last = -1;
        for (int i = 0; i < 0x1000; i++)
            if (p[i])
                last = i;
        hex((unsigned long long)last);
    }
    nl();
}

// ------------------------------------------------------------ rtl

static void put_versionex(const OSVERSIONINFOEXW *v, int ex) {
    kd("major", v->dwMajorVersion);
    kd("minor", v->dwMinorVersion);
    kd("build", v->dwBuildNumber);
    kd("platform", v->dwPlatformId);
    kw("csd", v->szCSDVersion, wlen(v->szCSDVersion));
    if (ex) {
        kd("sp-major", v->wServicePackMajor);
        kd("sp-minor", v->wServicePackMinor);
        kx("suite", v->wSuiteMask);
        kd("product", v->wProductType);
        kd("reserved", v->wReserved);
    }
}

static void verify_line(const char *name, rtl_verify_fn rtl, DWORD type, DWORD cond, DWORD major, DWORD minor,
                        DWORD build, DWORD platform, WORD suite, BYTE product) {
    OSVERSIONINFOEXW w;
    zero(&w, sizeof w);
    w.dwOSVersionInfoSize = sizeof w;
    w.dwMajorVersion = major;
    w.dwMinorVersion = minor;
    w.dwBuildNumber = build;
    w.dwPlatformId = platform;
    w.wSuiteMask = suite;
    w.wProductType = product;
    ULONGLONG mask = 0;
    for (DWORD bit = 1; bit <= 0x80; bit <<= 1)
        if (type & bit)
            mask = VerSetConditionMask(mask, bit, (BYTE)cond);
    if (rtl) {
        obs_hex("rtl-verify", name, (unsigned)rtl(&w, type, mask));
    } else {
        SetLastError(0);
        BOOL ok = VerifyVersionInfoW(&w, type, mask);
        obs2("win32-verify", name, ok, GetLastError());
    }
}

/// The VerifyVersionInfo cases D59 and the k32 cases care about, through
/// `rtl` (the real version) or, when null, kernel32 (the manifest answer).
static void verify_cases(rtl_verify_fn rtl) {
    verify_line("major-ge-6", rtl, VER_MAJORVERSION, VER_GREATER_EQUAL, 6, 0, 0, 0, 0, 0);
    verify_line("major-eq-5", rtl, VER_MAJORVERSION, VER_EQUAL, 5, 0, 0, 0, 0, 0);
    verify_line("major-ge-10", rtl, VER_MAJORVERSION, VER_GREATER_EQUAL, 10, 0, 0, 0, 0, 0);
    verify_line("major-minor-ge-6.3", rtl, VER_MAJORVERSION | VER_MINORVERSION, VER_GREATER_EQUAL, 6, 3, 0, 0, 0, 0);
    verify_line("no-type", rtl, 0, VER_EQUAL, 6, 0, 0, 0, 0, 0);
    verify_line("build-ge-9200", rtl, VER_BUILDNUMBER, VER_GREATER_EQUAL, 0, 0, 9200, 0, 0, 0);
    verify_line("build-eq-9200", rtl, VER_BUILDNUMBER, VER_EQUAL, 0, 0, 9200, 0, 0, 0);
    verify_line("build-ge-19045", rtl, VER_BUILDNUMBER, VER_GREATER_EQUAL, 0, 0, 19045, 0, 0, 0);
    verify_line("build-ge-22000", rtl, VER_BUILDNUMBER, VER_GREATER_EQUAL, 0, 0, 22000, 0, 0, 0);
    verify_line("build-eq-26100", rtl, VER_BUILDNUMBER, VER_EQUAL, 0, 0, 26100, 0, 0, 0);
    verify_line("build-gt-26100", rtl, VER_BUILDNUMBER, VER_GREATER, 0, 0, 26100, 0, 0, 0);
    verify_line("platform-eq-2", rtl, VER_PLATFORMID, VER_EQUAL, 0, 0, 0, 2, 0, 0);
    verify_line("product-eq-workstation", rtl, VER_PRODUCT_TYPE, VER_EQUAL, 0, 0, 0, 0, 0, VER_NT_WORKSTATION);
    verify_line("product-eq-server", rtl, VER_PRODUCT_TYPE, VER_EQUAL, 0, 0, 0, 0, 0, VER_NT_SERVER);
    verify_line("product-eq-dc", rtl, VER_PRODUCT_TYPE, VER_EQUAL, 0, 0, 0, 0, 0, VER_NT_DOMAIN_CONTROLLER);
    static const struct {
        const char *name;
        WORD bit;
    } suites[] = {{"suite-and-singleuserts", VER_SUITE_SINGLEUSERTS},
                  {"suite-and-terminal", VER_SUITE_TERMINAL},
                  {"suite-and-personal", VER_SUITE_PERSONAL},
                  {"suite-and-enterprise", VER_SUITE_ENTERPRISE},
                  {"suite-and-datacenter", VER_SUITE_DATACENTER},
                  {"suite-and-blade", VER_SUITE_BLADE},
                  {"suite-and-small-business", VER_SUITE_SMALLBUSINESS}};
    for (unsigned i = 0; i < N(suites); i++)
        verify_line(suites[i].name, rtl, VER_SUITENAME, VER_AND, 0, 0, 0, 0, suites[i].bit, 0);
}

static void fam_rtl(void) {
    rtl_get_version_fn get = (rtl_get_version_fn)(void *)ntp("RtlGetVersion");
    OSVERSIONINFOEXW v;
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = sizeof(OSVERSIONINFOW);
    LONG st = get(&v);
    hd("rtl", "get-version-w");
    kx("st", (unsigned)st);
    put_versionex(&v, 0);
    nl();
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = sizeof v;
    st = get(&v);
    hd("rtl", "get-version-exw");
    kx("st", (unsigned)st);
    put_versionex(&v, 1);
    nl();
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = 100;
    obs_hex("rtl", "get-version-bad-size", (unsigned)get(&v));

    ULONG major = 0, minor = 0, build = 0;
    ((rtl_numbers_fn)(void *)ntp("RtlGetNtVersionNumbers"))(&major, &minor, &build);
    hd("rtl", "nt-version-numbers");
    kd("major", major);
    kd("minor", minor);
    kx("build", build);
    kd("build-low", build & 0xFFFF);
    nl();

    ULONG type = 0x55;
    BOOLEAN b = ((rtl_product_type_fn)(void *)ntp("RtlGetNtProductType"))(&type);
    hd("rtl", "nt-product-type");
    kd("result", b);
    kd("type", type);
    nl();

    rtl_product_info_fn pi = (rtl_product_info_fn)(void *)ntp("RtlGetProductInfo");
    static const ULONG asks[][4] = {{10, 0, 0, 0}, {6, 2, 0, 0}, {6, 1, 0, 0}, {5, 1, 0, 0}};
    for (unsigned i = 0; i < N(asks); i++) {
        ULONG t = 0x55;
        b = pi(asks[i][0], asks[i][1], asks[i][2], asks[i][3], &t);
        hd("rtl", "product-info");
        kd("ask-major", asks[i][0]);
        kd("ask-minor", asks[i][1]);
        kd("result", b);
        kx("type", t);
        nl();
    }

    obs_hex("rtl", "suite-mask", ((rtl_suite_mask_fn)(void *)ntp("RtlGetSuiteMask"))());

    ULONGLONG uap = 0;
    ULONG family = 0, form = 0;
    ((rtl_family_fn)(void *)ntp("RtlGetDeviceFamilyInfoEnum"))(&uap, &family, &form);
    hd("rtl", "device-family");
    kx("uap", uap);
    kd("uap-major", (long long)(uap >> 48));
    kd("uap-minor", (long long)(uap >> 32 & 0xFFFF));
    kd("uap-build", (long long)(uap >> 16 & 0xFFFF));
    kd("uap-revision", (long long)(uap & 0xFFFF));
    kd("family", family);
    kd("form", form);
    nl();
    WCHAR fam_s[128], form_s[128];
    zero(fam_s, sizeof fam_s);
    zero(form_s, sizeof form_s);
    ULONG fs = sizeof fam_s, ms = sizeof form_s;
    ULONG r = ((rtl_family_string_fn)(void *)ntp("RtlConvertDeviceFamilyInfoToString"))(&fs, &ms, fam_s, form_s);
    hd("rtl", "device-family-strings");
    kx("result", r);
    kd("family-size", fs);
    kd("form-size", ms);
    kw("family", fam_s, wlen(fam_s));
    kw("form", form_s, wlen(form_s));
    nl();

    verify_cases((rtl_verify_fn)(void *)ntp("RtlVerifyVersionInfo"));
}

// ------------------------------------------------------------ win32

static void fam_win32(void) {
    DWORD gv = GetVersion();
    head("win32", "get-version");
    hex(gv);
    kd("major", gv & 0xFF);
    kd("minor", gv >> 8 & 0xFF);
    kd("build", gv >> 16);
    nl();
    OSVERSIONINFOEXW v;
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = sizeof(OSVERSIONINFOW);
    SetLastError(0);
    BOOL ok = GetVersionExW((OSVERSIONINFOW *)&v);
    hd("win32", "get-version-exw-w");
    kd("result", ok);
    kd("error", GetLastError());
    put_versionex(&v, 0);
    nl();
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = sizeof v;
    SetLastError(0);
    ok = GetVersionExW((OSVERSIONINFOW *)&v);
    hd("win32", "get-version-exw-ex");
    kd("result", ok);
    kd("error", GetLastError());
    put_versionex(&v, 1);
    nl();
    OSVERSIONINFOEXA a;
    zero(&a, sizeof a);
    a.dwOSVersionInfoSize = sizeof a;
    SetLastError(0);
    ok = GetVersionExA((OSVERSIONINFOA *)&a);
    hd("win32", "get-version-exa-ex");
    kd("result", ok);
    kd("error", GetLastError());
    kd("major", a.dwMajorVersion);
    kd("minor", a.dwMinorVersion);
    kd("build", a.dwBuildNumber);
    kd("platform", a.dwPlatformId);
    kx("suite", a.wSuiteMask);
    kd("product", a.wProductType);
    nl();
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = 100;
    SetLastError(0);
    ok = GetVersionExW((OSVERSIONINFOW *)&v);
    obs2("win32", "get-version-exw-bad-size", ok, GetLastError());

    product_info_fn gpi = (product_info_fn)(void *)resolve(GetModuleHandleW(L"kernel32.dll"), "GetProductInfo");
    DWORD t = 0x55;
    SetLastError(0);
    ok = gpi(10, 0, 0, 0, &t);
    hd("win32", "product-info");
    kd("result", ok);
    kd("error", GetLastError());
    kx("type", t);
    nl();

    verify_cases(0);
}

// ------------------------------------------------------------ kusd

static void fam_kusd(void) {
    const unsigned char *k = (const unsigned char *)0x7FFE0000;
    static const struct {
        const char *name;
        unsigned off, size;
    } f[] = {
        {"tick-count-multiplier", 0x004, 4},
        {"image-number-low", 0x02C, 2},
        {"image-number-high", 0x02E, 2},
        {"max-stack-trace-depth", 0x238, 4},
        {"crypto-exponent", 0x23C, 4},
        {"nt-build-number", 0x260, 4},
        {"nt-product-type", 0x264, 4},
        {"product-type-is-valid", 0x268, 1},
        {"native-processor-architecture", 0x26A, 2},
        {"nt-major-version", 0x26C, 4},
        {"nt-minor-version", 0x270, 4},
        {"alternative-architecture", 0x2C0, 4},
        {"suite-mask", 0x2D0, 4},
        {"kd-debugger-enabled", 0x2D4, 1},
        {"mitigation-policies", 0x2D5, 1},
        {"cycles-per-yield", 0x2D6, 2},
        {"safe-boot-mode", 0x2EC, 1},
        {"virtualization-flags", 0x2ED, 1},
        {"shared-data-flags", 0x2F0, 4},
        {"test-ret-instruction", 0x2F8, 8},
        {"qpc-frequency", 0x300, 8},
        {"system-call", 0x308, 4},
        {"active-group-count", 0x3C4, 1},
        {"qpc-data", 0x3C6, 2},
        {"machine-number-of-physical-pages", 0x2E8, 4},
        {"machine-active-processor-count", 0x3C0, 4},
        {"machine-large-page-minimum", 0x244, 4},
        {"machine-time-zone-id", 0x240, 4},
        {"machine-active-console-id", 0x2D8, 4},
    };
    for (unsigned i = 0; i < N(f); i++) {
        unsigned long long v = f[i].size == 1   ? k[f[i].off]
                               : f[i].size == 2 ? u16_at(k, f[i].off)
                               : f[i].size == 4 ? u32_at(k, f[i].off)
                                                : u64_at(k, f[i].off);
        head("kusd", f[i].name);
        hex(v);
        if (f[i].size >= 4)
            kd("dec", (long long)v);
        nl();
    }
    const WCHAR *root = (const WCHAR *)(k + 0x30);
    unsigned n = 0;
    while (n < 260 && root[n])
        n++;
    obs_name("kusd", "nt-system-root", root, n);
    int last = -1;
    for (int i = 0; i < 0x1000; i++)
        if (k[i])
            last = i;
    obs_hex("kusd", "page-last-nonzero", (unsigned long long)last);
}

// ------------------------------------------------------------ sysinfo

/// Printable ASCII runs of at least 4 bytes in `p[0..n)`, separated by " | ".
static void put_ascii_runs(const unsigned char *p, unsigned n) {
    unsigned i = 0;
    int first = 1;
    while (i < n) {
        unsigned j = i;
        while (j < n && p[j] >= 0x20 && p[j] < 0x7f)
            j++;
        if (j - i >= 4) {
            out(first ? " " : " | ");
            out_n((const char *)p + i, j - i);
            first = 0;
        }
        i = j + 1;
    }
}

static void fam_sysinfo(void) {
    qsi_fn q = (qsi_fn)(void *)ntp("NtQuerySystemInformation");
    unsigned char *b = page;
    ULONG len = 0;
    zero(b, 0x1000);
    LONG st = q(0, b, 64, &len);
    hd("sysinfo", "basic");
    kx("st", (unsigned)st);
    kd("len", len);
    kd("reserved", u32_at(b, 0));
    kd("timer-resolution", u32_at(b, 4));
    kd("page-size", u32_at(b, 8));
    kd("lowest-physical-page", u32_at(b, 16));
    kd("allocation-granularity", u32_at(b, 24));
    kx("minimum-user-address", u64_at(b, 32));
    kx("maximum-user-address", u64_at(b, 40));
    kd("machine-number-of-processors", b[56]);
    nl();
    obs_hex("sysinfo", "basic-short", (unsigned)q(0, b, 63, &len));
    zero(b, 0x1000);
    len = 0;
    st = q(1, b, 12, &len);
    hd("sysinfo", "processor");
    kx("st", (unsigned)st);
    kd("len", len);
    kd("architecture", u16_at(b, 0));
    kd("machine-level", u16_at(b, 2));
    kx("machine-revision", u16_at(b, 4));
    kd("maximum-processors", u16_at(b, 6));
    kx("machine-feature-bits", u32_at(b, 8));
    nl();
    // SystemBuildVersionInformation (0xDE): LayerNumber, LayerCount,
    // OsMajorVersion, OsMinorVersion, NtBuildNumber, NtBuildQfe, then the
    // layer name and the build branch, lab, lab-ex, stamp and architecture
    // strings (phnt; printed as found).
    for (int ex = 0; ex < 2; ex++) {
        zero(b, 0x2000);
        len = 0;
        ULONG layer = 0;
        if (ex) {
            qsiex_fn qe = (qsiex_fn)(void *)ntp("NtQuerySystemInformationEx");
            st = qe(0xDE, &layer, sizeof layer, b, 0x2000, &len);
        } else {
            st = q(0xDE, b, 0x2000, &len);
        }
        hd("sysinfo", ex ? "build-version-ex" : "build-version");
        kx("st", (unsigned)st);
        kd("len", len);
        if (st == 0) {
            for (unsigned i = 0; i < 6; i++) {
                out(i ? "," : " head=");
                dec(u32_at(b, 4 * i));
            }
            out(" strings:");
            put_ascii_runs(b + 24, len > 24 && len <= 0x2000 ? len - 24 : 0);
        }
        nl();
    }
}

// ------------------------------------------------------------ registry

/// One value's data: text for the string types, decimal and hex for
/// DWORD, hex for QWORD, bytes otherwise.
static void put_value(DWORD t, const unsigned char *d, DWORD sz) {
    switch (t) {
    case REG_SZ:
    case REG_EXPAND_SZ:
    case REG_MULTI_SZ:
        put_name((const WCHAR *)d, sz / 2);
        break;
    case REG_DWORD:
        if (sz == 4) {
            dec(u32_at(d, 0));
            out("/");
            hex(u32_at(d, 0));
            break;
        }
        put_bytes(d, sz);
        break;
    case REG_QWORD:
        if (sz == 8) {
            hex(u64_at(d, 0));
            break;
        }
        put_bytes(d, sz);
        break;
    default:
        put_bytes(d, sz);
    }
}

static void reg_value(const char *label, HKEY k, const WCHAR *name) {
    DWORD t = 0, sz = sizeof big;
    LONG r = RegQueryValueExW(k, name, 0, &t, big, &sz);
    head("registry", label);
    put_name(name, wlen(name));
    kd("r", r);
    if (r == 0) {
        kd("type", t);
        kd("size", sz);
        out(" data=");
        put_value(t, big, sz);
    }
    nl();
}

static void fam_registry(void) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", 0,
                           KEY_READ | KEY_WOW64_64KEY, &k);
    obs("registry", "cv-open", r);
    if (r == 0) {
        // Names, types and sizes of every value, in enumeration order.
        obs_values("registry", "cv-values", k, 0);
        // Data of the version values only; machine identity values
        // (ProductId, DigitalProductId, InstallDate, InstallTime,
        // RegisteredOwner, RegisteredOrganization, BuildGUID) never print.
        static const WCHAR *names[] = {
            L"BaseBuildRevisionNumber",
            L"BuildBranch",
            L"BuildLab",
            L"BuildLabEx",
            L"CompositionEditionID",
            L"CurrentBuild",
            L"CurrentBuildNumber",
            L"CurrentMajorVersionNumber",
            L"CurrentMinorVersionNumber",
            L"CurrentType",
            L"CurrentVersion",
            L"DisplayVersion",
            L"EditionID",
            L"EditionSubManufacturer",
            L"EditionSubstring",
            L"EditionSubVersion",
            L"InstallationType",
            L"LCUVer",
            L"PathName",
            L"ProductName",
            L"ReleaseId",
            L"SoftwareType",
            L"SystemRoot",
            L"UBR",
        };
        for (unsigned i = 0; i < N(names); i++)
            reg_value("cv", k, names[i]);
        RegCloseKey(k);
    }
    r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control\\ProductOptions", 0,
                      KEY_READ | KEY_WOW64_64KEY, &k);
    obs("registry", "product-options-open", r);
    if (r == 0) {
        obs_values("registry", "product-options-values", k, 0);
        reg_value("product-options", k, L"ProductType");
        reg_value("product-options", k, L"ProductSuite");
        RegCloseKey(k);
    }
}

// ------------------------------------------------------------ images

static ver_size_fn ver_size;
static ver_info_fn ver_info;
static ver_query_fn ver_query;

/// " file-version=a.b.c.d" of `path`, or the failure.
static void put_file_version(const WCHAR *path) {
    if (!ver_size) {
        HMODULE v = LoadLibraryW(L"version.dll");
        ver_size = (ver_size_fn)(void *)resolve(v, "GetFileVersionInfoSizeW");
        ver_info = (ver_info_fn)(void *)resolve(v, "GetFileVersionInfoW");
        ver_query = (ver_query_fn)(void *)resolve(v, "VerQueryValueW");
    }
    DWORD h = 0, n = ver_size(path, &h);
    out(" file-version=");
    if (n == 0 || n > sizeof buf2 || !ver_info(path, 0, n, buf2)) {
        out("unavailable");
        return;
    }
    VS_FIXEDFILEINFO *fi = 0;
    UINT fl = 0;
    if (!ver_query(buf2, L"\\", (void **)&fi, &fl) || !fi || fl < sizeof *fi) {
        out("unavailable");
        return;
    }
    dec(fi->dwFileVersionMS >> 16);
    out(".");
    dec(fi->dwFileVersionMS & 0xFFFF);
    out(".");
    dec(fi->dwFileVersionLS >> 16);
    out(".");
    dec(fi->dwFileVersionLS & 0xFFFF);
}

/// The NT headers of a PE image at `b` (`n` bytes), or null.
static const unsigned char *nt_headers(const unsigned char *b, unsigned n) {
    if (n < 0x40 || u16_at(b, 0) != 0x5A4D)
        return 0;
    unsigned off = u32_at(b, 0x3C);
    if (off > n - 24 - 112 || u32_at(b, off) != 0x4550)
        return 0;
    return b + off;
}

static WCHAR syspath[MAX_PATH + 64];

/// System32\<name> in syspath.
static void system_path(const WCHAR *name) {
    UINT n = GetSystemDirectoryW(syspath, MAX_PATH);
    if (n == 0 || n >= MAX_PATH)
        n = 0;
    syspath[n] = 0;
    WCHAR *e = wput(syspath + n, L"\\");
    wput(e, name);
}

static void image_line(const char *label, const WCHAR *dll) {
    system_path(dll);
    hd("image", label);
    HMODULE m = GetModuleHandleW(dll);
    const unsigned char *h = m ? nt_headers((const unsigned char *)m, 0x1000) : 0;
    if (h) {
        unsigned tds = u32_at(h, 8), size = u32_at(h, 24 + 56);
        kx("time-date-stamp", tds);
        kx("size-of-image", size);
        out(" symbol-key=");
        put_symkey(tds, size);
    } else {
        out(" not-loaded");
    }
    put_file_version(syspath);
    nl();
}

static void fam_images(void) {
    image_line("ntdll", L"ntdll.dll");
    image_line("kernelbase", L"kernelbase.dll");
    image_line("kernel32", L"kernel32.dll");
    system_path(L"apisetschema.dll");
    hd("image", "apisetschema");
    put_file_version(syspath);
    nl();
}

// ------------------------------------------------------------ apiset

static unsigned order[8192];

static int wcmp_n(const WCHAR *a, unsigned an, const WCHAR *b, unsigned bn) {
    for (unsigned i = 0; i < an && i < bn; i++)
        if (a[i] != b[i])
            return a[i] < b[i] ? -1 : 1;
    return an < bn ? -1 : an > bn ? 1 : 0;
}

/// Is [off, off+len) inside a namespace of `size` bytes?
static int inside(unsigned size, unsigned off, unsigned len) {
    return off <= size && len <= size - off;
}

/// Print a schema version 6 namespace (`size` bytes at `ns`) as `tag`
/// lines, one per contract sorted by name: "<contract> <host|->
/// [importer=host ...]" (api/apiset.txt's columns, xtask's parse_apiset
/// rules: the first value with no importer and a host is the default host).
static void print_schema(const char *tag, const unsigned char *ns, unsigned size) {
    char t[64];
    unsigned k = 0;
    while (tag[k] && k < 40) {
        t[k] = tag[k];
        k++;
    }
    t[k] = 0;
    if (size < 28 || u32_at(ns, 0) != 6) {
        hd(t, "unsupported");
        kd("size", size);
        kd("version", size >= 4 ? u32_at(ns, 0) : 0);
        nl();
        return;
    }
    unsigned count = u32_at(ns, 12), entries = u32_at(ns, 16);
    hd(t, "header");
    kd("version", u32_at(ns, 0));
    kd("size", u32_at(ns, 4));
    kx("flags", u32_at(ns, 8));
    kd("count", count);
    nl();
    if (count > N(order) || !inside(size, entries, count * 24)) {
        head(t, "error");
        out("entries out of bounds\n");
        return;
    }
    for (unsigned i = 0; i < count; i++)
        order[i] = i;
    // Insertion sort by name (UTF-16 code units, as Rust's String order for
    // these ASCII names).
    for (unsigned i = 1; i < count; i++) {
        unsigned x = order[i];
        const unsigned char *ex = ns + entries + 24 * x;
        unsigned xo = u32_at(ex, 4), xl = u32_at(ex, 8);
        if (!inside(size, xo, xl))
            xl = 0;
        unsigned j = i;
        while (j > 0) {
            const unsigned char *ey = ns + entries + 24 * order[j - 1];
            unsigned yo = u32_at(ey, 4), yl = u32_at(ey, 8);
            if (!inside(size, yo, yl))
                yl = 0;
            if (wcmp_n((const WCHAR *)(ns + yo), yl / 2, (const WCHAR *)(ns + xo), xl / 2) <= 0)
                break;
            order[j] = order[j - 1];
            j--;
        }
        order[j] = x;
    }
    unsigned hosted = 0, exceptions = 0, sealed = 0, bad = 0;
    for (unsigned i = 0; i < count; i++) {
        const unsigned char *e = ns + entries + 24 * order[i];
        unsigned flags = u32_at(e, 0), no = u32_at(e, 4), nlen = u32_at(e, 8), hashed = u32_at(e, 12);
        unsigned vo = u32_at(e, 16), vc = u32_at(e, 20);
        sealed += flags & 1;
        if (!inside(size, no, nlen) || (nlen & 1) || !inside(size, vo, vc * 20)) {
            bad++;
            continue;
        }
        const WCHAR *name = (const WCHAR *)(ns + no);
        // The hashed part must be the name minus its last "-N".
        unsigned hl = hashed / 2, nn = nlen / 2;
        int hash_ok = hashed <= nlen && hl + 1 < nn && name[hl] == '-';
        for (unsigned c = hl + 1; hash_ok && c < nn; c++)
            hash_ok = name[c] >= '0' && name[c] <= '9';
        head(t, 0);
        put_name(name, nn);
        int have_host = 0;
        for (unsigned j = 0; j < vc; j++) {
            const unsigned char *v = ns + vo + 20 * j;
            unsigned il = u32_at(v, 8), hl2 = u32_at(v, 16);
            if (il == 0 && hl2 != 0 && !have_host && inside(size, u32_at(v, 12), hl2)) {
                out(" ");
                put_name((const WCHAR *)(ns + u32_at(v, 12)), hl2 / 2);
                have_host = 1;
            }
        }
        if (!have_host)
            out(" -");
        hosted += have_host;
        for (unsigned j = 0; j < vc; j++) {
            const unsigned char *v = ns + vo + 20 * j;
            unsigned io = u32_at(v, 4), il = u32_at(v, 8), ho = u32_at(v, 12), hl2 = u32_at(v, 16);
            if (il == 0 || !inside(size, io, il) || !inside(size, ho, hl2))
                continue;
            out(" ");
            put_name((const WCHAR *)(ns + io), il / 2);
            out("=");
            if (hl2 == 0)
                out("(empty)");
            else
                put_name((const WCHAR *)(ns + ho), hl2 / 2);
            exceptions++;
        }
        if (!hash_ok)
            out(" hashed-length-mismatch");
        nl();
    }
    hd(t, "summary");
    kd("contracts", count);
    kd("hosted", hosted);
    kd("exceptions", exceptions);
    kd("sealed", sealed);
    kd("malformed", bad);
    nl();
}

static void fam_apiset(void) {
    const unsigned char *map = (const unsigned char *)u64_at(peb_base(), 0x68);
    if (!map) {
        obs_s("apiset", "memory", "null");
        return;
    }
    unsigned version = u32_at(map, 0), size = u32_at(map, 4);
    if (version != 6) {
        hd("apiset", "unsupported");
        kd("version", version);
        out(" (only schema version 6 is read)\n");
        return;
    }
    hd("apiset", "memory");
    kd("size", size);
    out(" sha256=");
    put_sha256(map, size);
    nl();
    print_schema("apiset", map, size);

    // System32\apisetschema.dll: the file, its .apiset section, and the
    // section compared with the in-memory schema.
    system_path(L"apisetschema.dll");
    HANDLE f = CreateFileW(syspath, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE) {
        obs("apiset", "file-open-error", GetLastError());
        return;
    }
    DWORD hi = 0, n = GetFileSize(f, &hi);
    unsigned char *b = hi || n > (16u << 20) ? 0 : VirtualAlloc(0, n + 1, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD got = 0;
    BOOL ok = b && ReadFile(f, b, n, &got, 0) && got == n;
    CloseHandle(f);
    hd("apiset", "file");
    kd("size", n);
    if (!ok) {
        out(" read-failed\n");
        return;
    }
    out(" sha256=");
    put_sha256(b, n);
    const unsigned char *h = nt_headers(b, n);
    if (!h) {
        out(" not-pe\n");
        return;
    }
    unsigned sections = u16_at(h, 6), opt = u16_at(h, 20), tds = u32_at(h, 8), soi = u32_at(h, 24 + 56);
    kx("time-date-stamp", tds);
    kx("size-of-image", soi);
    out(" symbol-key=");
    put_symkey(tds, soi);
    nl();
    unsigned st = (unsigned)(h - b) + 24 + opt;
    for (unsigned i = 0; i < sections && st + 40 * (i + 1) <= n; i++) {
        const unsigned char *s = b + st + 40 * i;
        if (!(s[0] == '.' && s[1] == 'a' && s[2] == 'p' && s[3] == 'i' && s[4] == 's' && s[5] == 'e' && s[6] == 't' &&
              s[7] == 0))
            continue;
        unsigned raw = u32_at(s, 20), rsz = u32_at(s, 16);
        if (!inside(n, raw, rsz) || rsz < 8) {
            obs_s("apiset", "file-section", "out-of-bounds");
            return;
        }
        const unsigned char *ns = b + raw;
        unsigned nsize = u32_at(ns, 4);
        if (nsize > rsz)
            nsize = rsz;
        hd("apiset", "file-section");
        kd("raw-size", rsz);
        kd("version", u32_at(ns, 0));
        kd("size", nsize);
        out(" sha256=");
        put_sha256(ns, nsize);
        nl();
        int same = nsize == size;
        for (unsigned j = 0; same && j < size; j++)
            same = ns[j] == map[j];
        obs_s("apiset", "file-section-equals-memory", same ? "yes" : "no");
        if (!same)
            print_schema("apiset-file", ns, nsize);
        return;
    }
    obs_s("apiset", "file-section", "missing");
}

// ------------------------------------------------------------ syscalls

static void fam_syscalls(void) {
    const unsigned char *b = (const unsigned char *)GetModuleHandleW(L"ntdll.dll");
    const unsigned char *h = b ? nt_headers(b, 0x1000) : 0;
    if (!h) {
        obs_s("syscall", "ntdll", "no-headers");
        return;
    }
    const unsigned char *opt = h + 24;
    unsigned dir = u32_at(opt, 112), dsz = u32_at(opt, 116);
    const unsigned char *e = b + dir;
    unsigned names = u32_at(e, 24), af = u32_at(e, 28), an = u32_at(e, 32), ao = u32_at(e, 36);
    unsigned stubs = 0, nonstub = 0;
    for (unsigned i = 0; i < names; i++) {
        const char *name = (const char *)(b + u32_at(b + an, 4 * i));
        if (name[0] != 'N' || name[1] != 't')
            continue;
        unsigned ord = u16_at(b + ao, 2 * i);
        unsigned rva = u32_at(b + af, 4 * ord);
        if (rva >= dir && rva < dir + dsz) {
            head("syscall", "forwarder");
            out(name);
            nl();
            continue;
        }
        const unsigned char *p = b + rva;
        if (p[0] == 0x4C && p[1] == 0x8B && p[2] == 0xD1 && p[3] == 0xB8) {
            head("syscall", 0);
            out(name);
            out(" ");
            dec(u32_at(p, 4));
            nl();
            stubs++;
        } else {
            head("syscall", "nonstub");
            out(name);
            nl();
            nonstub++;
        }
    }
    hd("syscall", "summary");
    kd("stubs", stubs);
    kd("nonstub", nonstub);
    kd("exports", names);
    nl();
}

// ------------------------------------------------------------ classes

/// "lo-hi:status" runs of `st[0..n)`.
static void put_runs(const LONG *st, unsigned n) {
    unsigned i = 0;
    while (i < n) {
        unsigned j = i;
        while (j + 1 < n && st[j + 1] == st[i])
            j++;
        out(" ");
        dec(i);
        if (j > i) {
            out("-");
            dec(j);
        }
        out(":");
        out(numx((unsigned)st[i]) + 2);
        i = j + 1;
    }
}

static LONG cst[256];

static void classes_line(const char *name, unsigned n) {
    hd("classes", name);
    put_runs(cst, n);
    nl();
}

static void fam_classes(void) {
    qsi_fn qsi = (qsi_fn)(void *)ntp("NtQuerySystemInformation");
    qhandle_fn qip = (qhandle_fn)(void *)ntp("NtQueryInformationProcess");
    qhandle_fn qit = (qhandle_fn)(void *)ntp("NtQueryInformationThread");
    qhandle_fn qtok = (qhandle_fn)(void *)ntp("NtQueryInformationToken");
    qhandle_fn qkey = (qhandle_fn)(void *)ntp("NtQueryKey");
    qhandle_fn qobj = (qhandle_fn)(void *)ntp("NtQueryObject");
    qfile_fn qif = (qfile_fn)(void *)ntp("NtQueryInformationFile");
    qfile_fn sif = (qfile_fn)(void *)ntp("NtSetInformationFile");
    qfile_fn qvf = (qfile_fn)(void *)ntp("NtQueryVolumeInformationFile");
    qvalue_fn qvk = (qvalue_fn)(void *)ntp("NtQueryValueKey");
    ULONG len;
    IO_STATUS_BLOCK io;
    for (unsigned c = 0; c < 256; c++)
        cst[c] = qsi(c, 0, 0, &len);
    classes_line("system-query", 256);
    for (unsigned c = 0; c < 160; c++)
        cst[c] = qip(GetCurrentProcess(), c, 0, 0, &len);
    classes_line("process-query", 160);
    for (unsigned c = 0; c < 96; c++)
        cst[c] = qit(GetCurrentThread(), c, 0, 0, &len);
    classes_line("thread-query", 96);
    for (unsigned c = 0; c < 96; c++)
        cst[c] = qtok((HANDLE)(LONG_PTR)-4, c, 0, 0, &len);
    classes_line("token-query", 96);
    // A temporary file in the working directory, deleted on close.
    HANDLE f = CreateFileW(L"m9-version-probe.tmp", GENERIC_READ | GENERIC_WRITE | DELETE, 0, 0, CREATE_ALWAYS,
                           FILE_FLAG_DELETE_ON_CLOSE, 0);
    if (f == INVALID_HANDLE_VALUE) {
        obs("classes", "file-open-error", GetLastError());
    } else {
        for (unsigned c = 0; c < 128; c++)
            cst[c] = qif(f, &io, big, 0, c);
        classes_line("file-query", 128);
        for (unsigned c = 0; c < 128; c++)
            cst[c] = sif(f, &io, big, 0, c);
        classes_line("file-set", 128);
        for (unsigned c = 0; c < 48; c++)
            cst[c] = qvf(f, &io, big, 0, c);
        classes_line("volume-query", 48);
        for (unsigned c = 0; c < 24; c++)
            cst[c] = qobj(f, c, 0, 0, &len);
        classes_line("object-query", 24);
        CloseHandle(f);
    }
    HKEY k = 0;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", 0,
                      KEY_READ | KEY_WOW64_64KEY, &k) == 0) {
        for (unsigned c = 0; c < 24; c++)
            cst[c] = qkey((HANDLE)k, c, 0, 0, &len);
        classes_line("key-query", 24);
        UNICODE_STRING vn;
        us(&vn, L"CurrentBuild");
        for (unsigned c = 0; c < 16; c++)
            cst[c] = qvk((HANDLE)k, &vn, c, 0, 0, &len);
        classes_line("value-query", 16);
        RegCloseKey(k);
    }
}

// ------------------------------------------------------------ comctl

typedef struct {
    DWORD cbSize, dwMajorVersion, dwMinorVersion, dwBuildNumber, dwPlatformID;
} dllversion_t;
typedef HRESULT(WINAPI *dllgetversion_fn)(dllversion_t *);

static void comctl_version(const char *label) {
    HMODULE m = LoadLibraryW(L"comctl32.dll");
    dllgetversion_fn f = m ? (dllgetversion_fn)(void *)GetProcAddress(m, "DllGetVersion") : 0;
    hd("comctl", label);
    if (!f) {
        out(" unavailable\n");
        return;
    }
    dllversion_t v;
    zero(&v, sizeof v);
    v.cbSize = sizeof v;
    HRESULT hr = f(&v);
    kx("hr", (unsigned)hr);
    kd("major", v.dwMajorVersion);
    kd("minor", v.dwMinorVersion);
    kd("build", v.dwBuildNumber);
    kd("platform", v.dwPlatformID);
    nl();
}

/// The encoded identities of a context's assemblies (1-based indices).
static void comctl_identities(const char *label, HANDLE ctx, DWORD flags) {
    for (DWORD i = 1; i <= 4; i++) {
        SIZE_T need = 0;
        SetLastError(0);
        BOOL ok = QueryActCtxW(flags, ctx, &i, AssemblyDetailedInformationInActivationContext, big, sizeof big, &need);
        hd("comctl", label);
        kd("index", i);
        kd("result", ok);
        if (!ok) {
            kd("error", GetLastError());
            nl();
            break;
        }
        ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION *d = (ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION *)big;
        kd("manifest-version", d->ulManifestVersionMajor);
        out(".");
        dec(d->ulManifestVersionMinor);
        if (d->lpAssemblyEncodedAssemblyIdentity)
            kw("identity", d->lpAssemblyEncodedAssemblyIdentity, d->ulEncodedAssemblyIdentityLength / 2);
        nl();
    }
}

static void fam_comctl(void) {
    comctl_identities("default-context", 0, QUERY_ACTCTX_FLAG_USE_ACTIVE_ACTCTX);
    comctl_version("default-version");
    static const char manifest[] =
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"
        "<assemblyIdentity type=\"win32\" name=\"minwine.m9versionprobe\" version=\"1.0.0.0\" "
        "processorArchitecture=\"amd64\"/>\r\n"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" "
        "name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" "
        "publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency>\r\n"
        "</assembly>\r\n";
    HANDLE f = CreateFileW(L"m9-version-probe.manifest", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD w = 0;
    BOOL ok = f != INVALID_HANDLE_VALUE && WriteFile(f, manifest, sizeof manifest - 1, &w, 0);
    if (f != INVALID_HANDLE_VALUE)
        CloseHandle(f);
    if (!ok) {
        obs("comctl", "manifest-write-error", GetLastError());
        return;
    }
    ACTCTXW c;
    zero(&c, sizeof c);
    c.cbSize = sizeof c;
    c.lpSource = L"m9-version-probe.manifest";
    SetLastError(0);
    HANDLE ctx = CreateActCtxW(&c);
    if (ctx == INVALID_HANDLE_VALUE) {
        obs("comctl", "create-error", GetLastError());
        return;
    }
    comctl_identities("v6-context", ctx, 0);
    ULONG_PTR cookie = 0;
    if (ActivateActCtx(ctx, &cookie)) {
        comctl_version("v6-version");
        DeactivateActCtx(0, cookie);
    } else {
        obs("comctl", "activate-error", GetLastError());
    }
    ReleaseActCtx(ctx);
    DeleteFileW(L"m9-version-probe.manifest");
}

// ------------------------------------------------------------ dwm

typedef ATOM(WINAPI *register_class_fn)(const WNDCLASSEXW *);
typedef HWND(WINAPI *create_window_fn)(DWORD, LPCWSTR, LPCWSTR, DWORD, int, int, int, int, HWND, HMENU, HINSTANCE,
                                       LPVOID);
typedef BOOL(WINAPI *destroy_window_fn)(HWND);
typedef HRESULT(WINAPI *dwm_get_attr_fn)(HWND, DWORD, PVOID, DWORD);
typedef HRESULT(WINAPI *dwm_set_attr_fn)(HWND, DWORD, LPCVOID, DWORD);
typedef HRESULT(WINAPI *dwm_color_fn)(DWORD *, BOOL *);
typedef HRESULT(WINAPI *dwm_enabled_fn)(BOOL *);

static WNDPROC def_proc;

static LRESULT CALLBACK probe_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return def_proc(h, m, w, l);
}

static void fam_dwm(void) {
    HMODULE u = LoadLibraryW(L"user32.dll");
    HMODULE d = LoadLibraryW(L"dwmapi.dll");
    def_proc = (WNDPROC)(void *)resolve(u, "DefWindowProcW");
    register_class_fn reg = (register_class_fn)(void *)resolve(u, "RegisterClassExW");
    create_window_fn create = (create_window_fn)(void *)resolve(u, "CreateWindowExW");
    destroy_window_fn destroy = (destroy_window_fn)(void *)resolve(u, "DestroyWindow");
    dwm_get_attr_fn get = (dwm_get_attr_fn)(void *)resolve(d, "DwmGetWindowAttribute");
    dwm_set_attr_fn set = (dwm_set_attr_fn)(void *)resolve(d, "DwmSetWindowAttribute");
    dwm_color_fn color = (dwm_color_fn)(void *)resolve(d, "DwmGetColorizationColor");
    dwm_enabled_fn enabled = (dwm_enabled_fn)(void *)resolve(d, "DwmIsCompositionEnabled");
    if (!u || !d)
        return;
    BOOL on = 7;
    HRESULT hr = enabled(&on);
    hd("dwm", "composition-enabled");
    kx("hr", (unsigned)hr);
    kd("value", on);
    nl();
    DWORD col = 0x55;
    BOOL opaque = 7;
    hr = color(&col, &opaque);
    hd("dwm", "colorization-color");
    kx("hr", (unsigned)hr);
    kx("color", col);
    kd("opaque", opaque);
    nl();
    WNDCLASSEXW wc;
    zero(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = probe_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"m9VersionProbe";
    reg(&wc);
    HWND w = create(0, L"m9VersionProbe", L"m9 version probe", WS_OVERLAPPEDWINDOW, 0, 0, 320, 200, 0, 0,
                    wc.hInstance, 0);
    if (!w) {
        obs("dwm", "window-error", GetLastError());
        return;
    }
    for (DWORD a = 0; a <= 48; a++) {
        unsigned char v[16];
        zero(v, sizeof v);
        HRESULT g4 = get(w, a, v, 4);
        unsigned val = u32_at(v, 0);
        zero(v, sizeof v);
        HRESULT g16 = get(w, a, v, 16);
        DWORD z = 0;
        HRESULT s4 = set(w, a, &z, 4);
        head("dwm", "attribute");
        dec(a);
        kx("get4", (unsigned)g4);
        // Attribute 9 (extended frame bounds) and 5 (caption button
        // bounds) are rectangles: their values are coordinates.
        if (g4 == 0 && a != 5 && a != 9)
            kx("value", val);
        kx("get16", (unsigned)g16);
        kx("set4-zero", (unsigned)s4);
        nl();
    }
    destroy(w);
}

// ------------------------------------------------------------ main

void entry(void) {
    out("m9 version probe: start\n");
    nt = GetModuleHandleW(L"ntdll.dll");
    page = VirtualAlloc(0, 1 << 16, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    static const struct {
        const char *name;
        void (*fn)(void);
    } fams[] = {{"peb", fam_peb},           {"rtl", fam_rtl},           {"win32", fam_win32},
                {"kusd", fam_kusd},         {"sysinfo", fam_sysinfo},   {"registry", fam_registry},
                {"images", fam_images},     {"apiset", fam_apiset},     {"syscalls", fam_syscalls},
                {"classes", fam_classes},   {"comctl", fam_comctl},     {"dwm", fam_dwm}};
    // "--skip-<family>" on the command line leaves that family out. Output
    // is flushed around each family, so a run that ends abruptly (a client
    // machine run by hand; Task 51) keeps every line written before it.
    HANDLE so = GetStdHandle(STD_OUTPUT_HANDLE);
    for (unsigned i = 0; i < N(fams); i++) {
        char sw[32] = "--skip-";
        unsigned k = 7;
        for (const char *p = fams[i].name; *p && k < sizeof sw - 1; p++)
            sw[k++] = *p;
        sw[k] = 0;
        if (arg_at(sw)) {
            obs_s("family", "skipped", fams[i].name);
            continue;
        }
        FlushFileBuffers(so);
        int ok = fam(fams[i].name, fams[i].fn);
        FlushFileBuffers(so);
        if (!ok)
            break;
    }
    out("m9 version probe: done\n");
    ExitProcess(0);
}
