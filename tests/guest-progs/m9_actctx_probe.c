// level: kernel32-only
// link: ntdll
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 20: an observation-only probe of manifests and activation
// contexts on native Windows. No verdict and no golden: every line is
// "observe <name> <value...>", the program exits 0. A Win32 call's value is
// its result and last error, an Nt/Rtl call's its NTSTATUS in hex.
//
// The parent (no arguments) copies itself into a fresh temporary directory
// once per manifest variant, gives each copy its manifest (an external
// <exe>.manifest file, or an RT_MANIFEST resource added with
// UpdateResource), starts it with "child <variant>" on a pipe and prints
// what it observes: the version functions, the code pages, the PEB and TEB
// activation fields, the process default context's information classes,
// QueryActCtxSettingsW, DPI awareness and comctl32's redirection. A variant
// whose manifest Windows refuses shows CreateProcess's error instead.
// Then, in the parent itself (no manifest), families of in-process calls:
// - create: CreateActCtxW/A from files and resources, argument errors;
// - query: QueryActCtxW classes, sizes and errors;
// - stack: activation cookies, nesting, GetCurrentActCtx, out-of-order and
//   bogus deactivation (caught with __try), the Rtl functions' statuses;
// - lifetime: AddRef/Release/Zombify, a released context still active;
// - find: FindActCtxSectionString/Guid on DLL and window-class sections;
// - threads: a new thread's context, a thread-pool callback's, an APC's;
//   the new thread's stack before it activates anything, the context its
//   DLL_THREAD_ATTACH sees (m9_actctx_dll.dll next to the exe), and whether
//   its inherited frame keeps the context alive once the creator releases it
//   (D685).
// Each family runs in its own thread, at most 60 s (regprobe.h's rule).

#pragma clang diagnostic ignored "-Wunused-function"

#include "k32.h"
#include <winternl.h>

// ------------------------------------------------------------ output

static char pfx[48]; // "<variant>." in a child, empty in the parent

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((char *)p)[i] = 0;
}

static unsigned slen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static void head(const char *a, const char *b) {
    out("observe ");
    out(pfx);
    out(a);
    if (b && *b) {
        out("-");
        out(b);
    }
    out(" ");
}

static void obs(const char *a, const char *b, long long v) {
    head(a, b);
    dec(v);
    out("\n");
}

static void obs_hex(const char *a, const char *b, unsigned long long v) {
    head(a, b);
    hex(v);
    out("\n");
}

/// A Win32 result as "<value> err=<last error>".
static void obs_r(const char *a, const char *b, long long v, DWORD e) {
    head(a, b);
    dec(v);
    out(" err=");
    dec(e);
    out("\n");
}

static void put_w(const WCHAR *s, unsigned n) {
    static const char d[] = "0123456789abcdef";
    if (n == 0)
        out("(empty)");
    for (unsigned i = 0; i < n; i++) {
        WCHAR c = s[i];
        if (c > 0x20 && c < 0x7f && c != '\\') {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            char t[6] = {'\\', 'u', d[(c >> 12) & 15], d[(c >> 8) & 15], d[(c >> 4) & 15], d[c & 15]};
            out_n(t, 6);
        }
    }
}

static unsigned wlen(const WCHAR *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static WCHAR *wput(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static WCHAR *wput_a(WCHAR *d, const char *s) {
    while (*s)
        *d++ = (WCHAR)(unsigned char)*s++;
    *d = 0;
    return d;
}

static WCHAR *wnum(WCHAR *d, unsigned long long v) {
    WCHAR t[24];
    int n = 0;
    do {
        t[n++] = (WCHAR)(L'0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        *d++ = t[--n];
    *d = 0;
    return d;
}

static int wends_ci(const WCHAR *s, const WCHAR *tail) {
    unsigned a = wlen(s), b = wlen(tail);
    if (b > a)
        return 0;
    for (unsigned i = 0; i < b; i++) {
        WCHAR x = s[a - b + i], y = tail[i];
        if (x >= 'A' && x <= 'Z')
            x += 32;
        if (y >= 'A' && y <= 'Z')
            y += 32;
        if (x != y)
            return 0;
    }
    return 1;
}

static int wcontains_ci(const WCHAR *s, const WCHAR *part) {
    unsigned a = wlen(s), b = wlen(part);
    for (unsigned i = 0; i + b <= a; i++) {
        unsigned j = 0;
        for (; j < b; j++) {
            WCHAR x = s[i + j], y = part[j];
            if (x >= 'A' && x <= 'Z')
                x += 32;
            if (y >= 'A' && y <= 'Z')
                y += 32;
            if (x != y)
                break;
        }
        if (j == b)
            return 1;
    }
    return 0;
}

// ------------------------------------------------------------ declarations

typedef struct {
    DWORD ElementCount;
} COMPAT_INFO;
typedef struct {
    GUID Id;
    DWORD Type;
    DWORD pad;
    ULONGLONG MaxVersionTested;
} COMPAT_ELEMENT; // the 10.0.18362+ layout: 32 bytes

typedef BOOL(WINAPI *settings_fn)(DWORD, HANDLE, PCWSTR, PCWSTR, PWSTR, SIZE_T, SIZE_T *);
typedef NTSTATUS(NTAPI *rtl_get_active_fn)(HANDLE *);
typedef NTSTATUS(NTAPI *rtl_activate_fn)(ULONG, HANDLE, ULONG_PTR *);
typedef void(NTAPI *rtl_deactivate_fn)(ULONG, ULONG_PTR);
typedef NTSTATUS(NTAPI *rtl_query_fn)(ULONG, HANDLE, PVOID, ULONG, PVOID, SIZE_T, SIZE_T *);
typedef void(NTAPI *rtl_handle_fn)(HANDLE);
typedef NTSTATUS(NTAPI *rtl_zombify_fn)(HANDLE);
typedef NTSTATUS(NTAPI *rtl_create_fn)(ULONG, PVOID, ULONG, PVOID, PVOID, HANDLE *);
typedef NTSTATUS(NTAPI *rtl_find_string_fn)(ULONG, const GUID *, ULONG, const UNICODE_STRING *, PVOID);
typedef NTSTATUS(NTAPI *rtl_get_version_fn)(RTL_OSVERSIONINFOW *);
typedef NTSTATUS(NTAPI *rtl_mb2u_fn)(PWCH, ULONG, PULONG, const CHAR *, ULONG);
typedef BOOL(WINAPI *bool_fn)(void);
typedef HANDLE(WINAPI *handle_fn)(void);
typedef int(WINAPI *awareness_fn)(HANDLE);
typedef UINT(WINAPI *uint_fn)(void);

static settings_fn QueryActCtxSettingsW_;
static rtl_get_active_fn RtlGetActiveActivationContext_;
static rtl_activate_fn RtlActivateActivationContext_;
static rtl_deactivate_fn RtlDeactivateActivationContext_;
static rtl_query_fn RtlQueryInformationActivationContext_;
static rtl_handle_fn RtlAddRefActivationContext_, RtlReleaseActivationContext_;
static rtl_zombify_fn RtlZombifyActivationContext_;
static rtl_create_fn RtlCreateActivationContext_;
static rtl_find_string_fn RtlFindActivationContextSectionString_;
static rtl_get_version_fn RtlGetVersion_;
static rtl_mb2u_fn RtlMultiByteToUnicodeN_;

static void resolve(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    QueryActCtxSettingsW_ = (settings_fn)GetProcAddress(k32, "QueryActCtxSettingsW");
    RtlGetActiveActivationContext_ = (rtl_get_active_fn)GetProcAddress(nt, "RtlGetActiveActivationContext");
    RtlActivateActivationContext_ = (rtl_activate_fn)GetProcAddress(nt, "RtlActivateActivationContext");
    RtlDeactivateActivationContext_ = (rtl_deactivate_fn)GetProcAddress(nt, "RtlDeactivateActivationContext");
    RtlQueryInformationActivationContext_ =
        (rtl_query_fn)GetProcAddress(nt, "RtlQueryInformationActivationContext");
    RtlAddRefActivationContext_ = (rtl_handle_fn)GetProcAddress(nt, "RtlAddRefActivationContext");
    RtlReleaseActivationContext_ = (rtl_handle_fn)GetProcAddress(nt, "RtlReleaseActivationContext");
    RtlZombifyActivationContext_ = (rtl_zombify_fn)GetProcAddress(nt, "RtlZombifyActivationContext");
    RtlCreateActivationContext_ = (rtl_create_fn)GetProcAddress(nt, "RtlCreateActivationContext");
    RtlFindActivationContextSectionString_ =
        (rtl_find_string_fn)GetProcAddress(nt, "RtlFindActivationContextSectionString");
    RtlGetVersion_ = (rtl_get_version_fn)GetProcAddress(nt, "RtlGetVersion");
    RtlMultiByteToUnicodeN_ = (rtl_mb2u_fn)GetProcAddress(nt, "RtlMultiByteToUnicodeN");
}

// x64 offsets (10.0.19045 and 26100 alike).
#define PEB_ACTIVATION_CONTEXT_DATA 0x2F8
#define PEB_PROCESS_ASSEMBLY_STORAGE_MAP 0x300
#define PEB_SYSTEM_DEFAULT_ACTIVATION_CONTEXT_DATA 0x308
#define PEB_SYSTEM_ASSEMBLY_STORAGE_MAP 0x310
#define TEB_ACTIVATION_CONTEXT_STACK_POINTER 0x2C8

static unsigned char *peb(void) {
    return (unsigned char *)__readgsqword(0x60);
}
static unsigned char *teb(void) {
    return (unsigned char *)__readgsqword(0x30);
}

static unsigned char big[1 << 16];
static WCHAR wbuf[4096];
static WCHAR self_path[MAX_PATH];
static WCHAR dir[MAX_PATH];

// ------------------------------------------------------------ child

/// ACTIVATION_CONTEXT_DATA's header: magic, header size, format, total.
static void obs_ctx_data(const char *name, unsigned char *p) {
    head(name, 0);
    if (!p) {
        out("null\n");
        return;
    }
    hex(*(DWORD *)p);
    out(" ");
    dec(*(DWORD *)(p + 4));
    out(" ");
    dec(*(DWORD *)(p + 8));
    out(" ");
    dec(*(DWORD *)(p + 12));
    out("\n");
}

static void query_compat(const char *name, HANDLE h, DWORD flags) {
    SIZE_T need = 0;
    SetLastError(0);
    BOOL ok = QueryActCtxW(flags, h, 0, 6, big, sizeof big, &need);
    DWORD e = GetLastError();
    head(name, 0);
    dec(ok);
    out(" err=");
    dec(e);
    out(" size=");
    dec(need);
    if (ok) {
        DWORD n = ((COMPAT_INFO *)big)->ElementCount;
        out(" count=");
        dec(n);
        COMPAT_ELEMENT *el = (COMPAT_ELEMENT *)(big + 8);
        for (DWORD i = 0; i < n && 8 + (i + 1) * sizeof *el <= need; i++) {
            out(" [");
            hex(el[i].Id.Data1);
            out(" type=");
            dec(el[i].Type);
            out(" mvt=");
            hex(el[i].MaxVersionTested);
            out("]");
        }
    }
    out("\n");
}

static void query_detailed(const char *name, HANDLE h, DWORD flags) {
    SIZE_T need = 0;
    SetLastError(0);
    BOOL ok = QueryActCtxW(flags, h, 0, ActivationContextDetailedInformation, big, sizeof big, &need);
    DWORD e = GetLastError();
    head(name, 0);
    dec(ok);
    out(" err=");
    dec(e);
    out(" size=");
    dec(need);
    if (ok) {
        ACTIVATION_CONTEXT_DETAILED_INFORMATION *d = (ACTIVATION_CONTEXT_DETAILED_INFORMATION *)big;
        out(" flags=");
        hex(d->dwFlags);
        out(" format=");
        dec(d->ulFormatVersion);
        out(" assemblies=");
        dec(d->ulAssemblyCount);
        out(" root-type=");
        dec(d->ulRootManifestPathType);
        out(" root-chars=");
        dec(d->ulRootManifestPathChars > 0);
        out(" config-type=");
        dec(d->ulRootConfigurationPathType);
        out(" appdir-type=");
        dec(d->ulAppDirPathType);
        if (d->lpRootManifestPath) {
            out(" root-ext=");
            const WCHAR *p = d->lpRootManifestPath;
            out(wends_ci(p, L".manifest") ? "manifest" : wends_ci(p, L".exe") ? "exe" : "other");
        }
    }
    out("\n");
}

static void query_basic(const char *name, HANDLE h, DWORD flags) {
    SIZE_T need = 0;
    ACTIVATION_CONTEXT_BASIC_INFORMATION b;
    zero(&b, sizeof b);
    SetLastError(0);
    BOOL ok = QueryActCtxW(flags, h, 0, ActivationContextBasicInformation, &b, sizeof b, &need);
    DWORD e = GetLastError();
    head(name, 0);
    dec(ok);
    out(" err=");
    dec(e);
    out(" size=");
    dec(need);
    out(" handle-null=");
    dec(b.hActCtx == 0);
    out(" flags=");
    hex(b.dwFlags);
    out("\n");
    if (ok && b.hActCtx && b.hActCtx != INVALID_HANDLE_VALUE && !(flags & 0x80000000))
        ReleaseActCtx(b.hActCtx);
}

static void setting(const char *name, const WCHAR *ns, const WCHAR *key) {
    if (!QueryActCtxSettingsW_) {
        obs(name, "missing", 0);
        return;
    }
    SIZE_T n = 0;
    zero(wbuf, 256);
    SetLastError(0);
    BOOL ok = QueryActCtxSettingsW_(0, 0, ns, key, wbuf, 200, &n);
    DWORD e = GetLastError();
    head(name, 0);
    dec(ok);
    out(" err=");
    dec(e);
    out(" n=");
    dec(n);
    out(" value=");
    put_w(wbuf, ok ? wlen(wbuf) : 0);
    out("\n");
}

static void child_version(void) {
    obs_hex("GetVersion", 0, GetVersion());
    OSVERSIONINFOEXW v;
    zero(&v, sizeof v);
    v.dwOSVersionInfoSize = sizeof v;
    BOOL ok = GetVersionExW((OSVERSIONINFOW *)&v);
    head("GetVersionExW", 0);
    dec(ok);
    out(" ");
    dec(v.dwMajorVersion);
    out(".");
    dec(v.dwMinorVersion);
    out(".");
    dec(v.dwBuildNumber);
    out(" sp=");
    dec(v.wServicePackMajor);
    out(" suite=");
    hex(v.wSuiteMask);
    out(" type=");
    dec(v.wProductType);
    out("\n");
    static const struct {
        const char *name;
        DWORD major, minor;
    } want[] = {{"6.2", 6, 2}, {"6.3", 6, 3}, {"10.0", 10, 0}};
    for (int i = 0; i < 3; i++) {
        OSVERSIONINFOEXW w;
        zero(&w, sizeof w);
        w.dwOSVersionInfoSize = sizeof w;
        w.dwMajorVersion = want[i].major;
        w.dwMinorVersion = want[i].minor;
        ULONGLONG m = VerSetConditionMask(VerSetConditionMask(0, VER_MAJORVERSION, VER_GREATER_EQUAL),
                                          VER_MINORVERSION, VER_GREATER_EQUAL);
        SetLastError(0);
        BOOL r = VerifyVersionInfoW(&w, VER_MAJORVERSION | VER_MINORVERSION, m);
        obs_r("VerifyVersionInfoW-ge", want[i].name, r, GetLastError());
    }
    RTL_OSVERSIONINFOW rv;
    zero(&rv, sizeof rv);
    rv.dwOSVersionInfoSize = sizeof rv;
    NTSTATUS s = RtlGetVersion_ ? RtlGetVersion_(&rv) : (NTSTATUS)0xC0000002;
    head("RtlGetVersion", 0);
    hex((unsigned)s);
    out(" ");
    dec(rv.dwMajorVersion);
    out(".");
    dec(rv.dwMinorVersion);
    out(".");
    dec(rv.dwBuildNumber);
    out("\n");
    obs("peb-os-major", 0, *(DWORD *)(peb() + 0x118));
}

static void child_codepage(void) {
    obs("GetACP", 0, GetACP());
    obs("GetOEMCP", 0, GetOEMCP());
    CPINFO ci;
    zero(&ci, sizeof ci);
    obs("GetCPInfo-acp-max", 0, GetCPInfo(CP_ACP, &ci) ? (long long)ci.MaxCharSize : -1);
    WCHAR w[4] = {0};
    int n = MultiByteToWideChar(CP_ACP, 0, "\xc3\xa9", 2, w, 4);
    head("MultiByteToWideChar-acp-c3a9", 0);
    dec(n);
    out(" ");
    hex(w[0]);
    out("\n");
    char a[8] = {0};
    WCHAR euro[1] = {0x20AC};
    n = WideCharToMultiByte(CP_ACP, 0, euro, 1, a, 8, 0, 0);
    head("WideCharToMultiByte-acp-20ac", 0);
    dec(n);
    out(" ");
    hex((unsigned char)a[0]);
    out("\n");
    if (RtlMultiByteToUnicodeN_) {
        WCHAR r[4] = {0};
        ULONG got = 0;
        NTSTATUS s = RtlMultiByteToUnicodeN_(r, sizeof r, &got, "\xc3\xa9", 2);
        head("RtlMultiByteToUnicodeN-c3a9", 0);
        hex((unsigned)s);
        out(" ");
        dec(got);
        out(" ");
        hex(r[0]);
        out("\n");
    }
    unsigned char *pb = peb();
    // PEB.AnsiCodePageData (0xA0) and OemCodePageData (0xA8): the NLS
    // tables' first word is the header size, the second the code page.
    unsigned short *ansi = *(unsigned short **)(pb + 0xA0);
    unsigned short *oem = *(unsigned short **)(pb + 0xA8);
    obs("peb-ansi-table-cp", 0, ansi ? ansi[1] : -1);
    obs("peb-oem-table-cp", 0, oem ? oem[1] : -1);
}

static void child_activation(void) {
    unsigned char *pb = peb();
    obs_ctx_data("peb-ActivationContextData", *(unsigned char **)(pb + PEB_ACTIVATION_CONTEXT_DATA));
    obs("peb-ProcessAssemblyStorageMap-set", 0, *(void **)(pb + PEB_PROCESS_ASSEMBLY_STORAGE_MAP) != 0);
    obs_ctx_data("peb-SystemDefaultActivationContextData",
                 *(unsigned char **)(pb + PEB_SYSTEM_DEFAULT_ACTIVATION_CONTEXT_DATA));
    obs("peb-SystemAssemblyStorageMap-set", 0, *(void **)(pb + PEB_SYSTEM_ASSEMBLY_STORAGE_MAP) != 0);
    unsigned char *st = *(unsigned char **)(teb() + TEB_ACTIVATION_CONTEXT_STACK_POINTER);
    head("teb-stack", 0);
    if (!st) {
        out("null\n");
    } else {
        out("active-frame-null=");
        dec(*(void **)st == 0);
        out(" flags=");
        hex(*(DWORD *)(st + 0x18));
        out(" next-cookie-seq=");
        dec(*(DWORD *)(st + 0x1C));
        out("\n");
    }
    HANDLE h = (HANDLE)1;
    SetLastError(0);
    BOOL ok = GetCurrentActCtx(&h);
    head("GetCurrentActCtx", 0);
    dec(ok);
    out(" err=");
    dec(GetLastError());
    out(" null=");
    dec(h == 0);
    out("\n");
    if (ok && h)
        ReleaseActCtx(h);
    query_basic("query-basic-active", 0, QUERY_ACTCTX_FLAG_USE_ACTIVE_ACTCTX);
    query_basic("query-basic-null", 0, 0);
    query_detailed("query-detailed-active", 0, QUERY_ACTCTX_FLAG_USE_ACTIVE_ACTCTX);
    query_detailed("query-detailed-null", 0, 0);
    query_compat("query-compat-active", 0, QUERY_ACTCTX_FLAG_USE_ACTIVE_ACTCTX);
    struct {
        DWORD flags, level, ui;
    } rl;
    zero(&rl, sizeof rl);
    SIZE_T need = 0;
    SetLastError(0);
    ok = QueryActCtxW(QUERY_ACTCTX_FLAG_USE_ACTIVE_ACTCTX, 0, 0, 5, &rl, sizeof rl, &need);
    head("query-runlevel-active", 0);
    dec(ok);
    out(" err=");
    dec(GetLastError());
    out(" level=");
    dec(rl.level);
    out(" ui=");
    dec(rl.ui);
    out("\n");
    setting("settings-dpiAware", 0, L"dpiAware");
    setting("settings-dpiAwareness", L"http://schemas.microsoft.com/SMI/2016/WindowsSettings", L"dpiAwareness");
    setting("settings-activeCodePage", L"http://schemas.microsoft.com/SMI/2019/WindowsSettings",
            L"activeCodePage");
    setting("settings-activeCodePage-nons", 0, L"activeCodePage");
}

static void child_dpi(void) {
    HMODULE u = LoadLibraryW(L"user32.dll");
    if (!u) {
        obs_r("user32", 0, 0, GetLastError());
        return;
    }
    bool_fn aware = (bool_fn)GetProcAddress(u, "IsProcessDPIAware");
    handle_fn thread_ctx = (handle_fn)GetProcAddress(u, "GetThreadDpiAwarenessContext");
    awareness_fn from = (awareness_fn)GetProcAddress(u, "GetAwarenessFromDpiAwarenessContext");
    uint_fn sys = (uint_fn)GetProcAddress(u, "GetDpiForSystem");
    obs("IsProcessDPIAware", 0, aware ? aware() : -1);
    obs("thread-awareness", 0, thread_ctx && from ? from(thread_ctx()) : -9);
    obs("GetDpiForSystem", 0, sys ? (long long)sys() : -1);
}

static void child_sxs(void) {
    ACTCTX_SECTION_KEYED_DATA d;
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    SetLastError(0);
    BOOL ok = FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", &d);
    head("find-dll-comctl32", 0);
    dec(ok);
    out(" err=");
    dec(GetLastError());
    if (ok) {
        out(" format=");
        dec(d.ulDataFormatVersion);
        out(" len=");
        dec(d.ulLength);
        out(" roster=");
        dec(d.ulAssemblyRosterIndex);
    }
    out("\n");
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    SetLastError(0);
    ok = FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_WINDOW_CLASS_REDIRECTION, L"Button", &d);
    head("find-class-Button", 0);
    dec(ok);
    out(" err=");
    dec(GetLastError());
    if (ok && d.lpData && d.ulLength >= 16) {
        // ACTIVATION_CONTEXT_DATA_WINDOW_CLASS_REDIRECTION: size, flags,
        // versioned name length and offset (from the entry).
        DWORD *e = (DWORD *)d.lpData;
        out(" versioned=");
        put_w((const WCHAR *)((char *)d.lpData + e[3]), e[2] / 2);
    }
    out("\n");
    HMODULE m = LoadLibraryW(L"comctl32.dll");
    head("LoadLibrary-comctl32", 0);
    if (!m) {
        out("0 err=");
        dec(GetLastError());
    } else {
        GetModuleFileNameW(m, wbuf, 1024);
        out("1 winsxs=");
        dec(wcontains_ci(wbuf, L"\\winsxs\\"));
        out(" system32=");
        dec(wcontains_ci(wbuf, L"\\system32\\"));
        out(" TaskDialog=");
        dec(GetProcAddress(m, "TaskDialog") != 0);
    }
    out("\n");
}

static int child(const WCHAR *name) {
    unsigned i = 0;
    for (; name[i] && i < 40; i++)
        pfx[i] = (char)name[i];
    pfx[i] = '.';
    pfx[i + 1] = 0;
    child_version();
    child_codepage();
    child_activation();
    child_dpi();
    child_sxs();
    obs("child-done", 0, 1);
    return 0;
}

// ------------------------------------------------------------ manifests

static char mbuf[1 << 21];
static unsigned mlen;

static void m_reset(void) {
    mlen = 0;
}
static void m_add(const char *s) {
    unsigned n = slen(s);
    for (unsigned i = 0; i < n && mlen < sizeof mbuf; i++)
        mbuf[mlen++] = s[i];
}

#define XMLDECL "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
#define ASM_OPEN "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"
#define ASM_CLOSE "</assembly>\r\n"
#define IDENTITY \
    "<assemblyIdentity type=\"win32\" name=\"minwine.probe.actctx\" version=\"1.0.0.0\" processorArchitecture=\"amd64\"/>\r\n"
#define COMPAT_OPEN "<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application>\r\n"
#define COMPAT_CLOSE "</application></compatibility>\r\n"
#define OS_VISTA "<supportedOS Id=\"{e2011457-1546-43c5-a5fe-008deee3d3f0}\"/>\r\n"
#define OS_WIN7 "<supportedOS Id=\"{35138b9a-5d96-4fbd-8e2d-a2440225f93a}\"/>\r\n"
#define OS_WIN8 "<supportedOS Id=\"{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}\"/>\r\n"
#define OS_WIN81 "<supportedOS Id=\"{1f676c76-80e1-4239-95bb-83d0f6d0da78}\"/>\r\n"
#define OS_WIN10 "<supportedOS Id=\"{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}\"/>\r\n"
#define SETTINGS_OPEN "<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings>\r\n"
#define SETTINGS_CLOSE "</windowsSettings></application>\r\n"
#define ACP(v) "<activeCodePage xmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">" v "</activeCodePage>\r\n"
#define DPIAWARE(v) "<dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">" v "</dpiAware>\r\n"
#define DPIAWARENESS(v) \
    "<dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">" v "</dpiAwareness>\r\n"
#define COMCTL6 \
    "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" " \
    "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"      \
    "</dependentAssembly></dependency>\r\n"
#define TRUSTINFO                                                                                          \
    "<trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\"><security><requestedPrivileges>"                \
    "<requestedExecutionLevel level=\"asInvoker\" uiAccess=\"false\"/></requestedPrivileges></security>" \
    "</trustInfo>\r\n"

#define APP(body) XMLDECL ASM_OPEN IDENTITY body ASM_CLOSE
#define OS(list) APP(COMPAT_OPEN list COMPAT_CLOSE)
#define WS(list) APP(SETTINGS_OPEN list SETTINGS_CLOSE)

enum { NONE, EXT, EMB, BOTH, GEN };

typedef struct {
    const char *name;
    int mode;
    const char *ext;     // the external manifest
    const char *emb;     // the embedded one
    int id;              // its resource ID
    int lang;            // its language
    const char *emb2;    // a second resource, ID 2 (0: none)
    int gen;             // GEN: a generated manifest
} variant;

static const variant variants[] = {
    {"none", NONE},
    {"ext-identity", EXT, APP("")},
    {"ext-noidentity", EXT, XMLDECL ASM_OPEN COMPAT_OPEN OS_WIN10 COMPAT_CLOSE ASM_CLOSE},
    {"ext-vista", EXT, OS(OS_VISTA)},
    {"ext-win7", EXT, OS(OS_WIN7)},
    {"ext-win8", EXT, OS(OS_WIN8)},
    {"ext-win81", EXT, OS(OS_WIN81)},
    {"ext-win10", EXT, OS(OS_WIN10)},
    {"ext-all", EXT, OS(OS_VISTA OS_WIN7 OS_WIN8 OS_WIN81 OS_WIN10)},
    {"ext-win10-mvt", EXT, OS(OS_WIN10 "<maxversiontested Id=\"10.0.18362.1\"/>\r\n")},
    {"ext-unknown-guid", EXT, OS("<supportedOS Id=\"{00000000-1111-2222-3333-444444444444}\"/>\r\n")},
    {"ext-bad-guid", EXT, OS("<supportedOS Id=\"not-a-guid\"/>\r\n")},
    {"ext-acp-utf8", EXT, WS(ACP("UTF-8"))},
    {"ext-acp-utf8-lower", EXT, WS(ACP("utf-8"))},
    {"ext-acp-legacy", EXT, WS(ACP("Legacy"))},
    {"ext-acp-en-us", EXT, WS(ACP("en-US"))},
    {"ext-acp-1253", EXT, WS(ACP("windows-1253"))},
    {"ext-acp-bad", EXT, WS(ACP("foo"))},
    {"ext-acp-utf8-win10", EXT,
     APP(COMPAT_OPEN OS_WIN10 COMPAT_CLOSE SETTINGS_OPEN ACP("UTF-8") SETTINGS_CLOSE)},
    {"ext-dpi-true", EXT, WS(DPIAWARE("true"))},
    {"ext-dpi-truepm", EXT, WS(DPIAWARE("true/pm"))},
    {"ext-dpiawareness-pmv2", EXT, WS(DPIAWARENESS("PerMonitorV2"))},
    {"ext-dpi-both", EXT, WS(DPIAWARE("true") DPIAWARENESS("PerMonitorV2, PerMonitor"))},
    {"ext-dpi-bad", EXT, WS(DPIAWARE("maybe"))},
    {"ext-comctl6", EXT, APP(COMCTL6)},
    {"ext-dep-missing", EXT,
     APP("<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"minwine.nonexistent\" "
         "version=\"1.0.0.0\" processorArchitecture=\"amd64\" publicKeyToken=\"0000000000000000\"/>"
         "</dependentAssembly></dependency>\r\n")},
    {"ext-comctl5", EXT,
     APP("<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" "
         "version=\"5.82.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"
         "</dependentAssembly></dependency>\r\n")},
    {"ext-typical", EXT, APP(TRUSTINFO COMPAT_OPEN OS_VISTA OS_WIN7 OS_WIN8 OS_WIN81 OS_WIN10 COMPAT_CLOSE COMCTL6
                                 SETTINGS_OPEN DPIAWARE("true/pm") DPIAWARENESS("PerMonitorV2") SETTINGS_CLOSE)},
    {"ext-malformed", EXT, XMLDECL ASM_OPEN IDENTITY "<compatibility>"},
    {"ext-no-manifestversion", EXT,
     XMLDECL "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\">" IDENTITY ASM_CLOSE},
    {"ext-manifestversion-2", EXT,
     XMLDECL "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"2.0\">" IDENTITY ASM_CLOSE},
    {"ext-wrong-ns", EXT, XMLDECL "<assembly xmlns=\"urn:foo\" manifestVersion=\"1.0\">" IDENTITY ASM_CLOSE},
    {"ext-no-ns", EXT, XMLDECL "<assembly manifestVersion=\"1.0\">" IDENTITY ASM_CLOSE},
    {"ext-prefixed", EXT,
     XMLDECL "<asmv1:assembly xmlns:asmv1=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
             "<asmv1:assemblyIdentity type=\"win32\" name=\"minwine.probe.actctx\" version=\"1.0.0.0\" "
             "processorArchitecture=\"amd64\"/>" COMPAT_OPEN OS_WIN10 COMPAT_CLOSE "</asmv1:assembly>"},
    {"ext-dtd", EXT,
     XMLDECL "<!DOCTYPE assembly [<!ENTITY x \"y\">]>\r\n" ASM_OPEN IDENTITY COMPAT_OPEN OS_WIN10 COMPAT_CLOSE
         ASM_CLOSE},
    {"ext-entity-undefined", EXT, APP("<description>&x;</description>\r\n")},
    {"ext-entity-amp", EXT, APP("<description>a &amp; b &#x41;</description>\r\n" COMPAT_OPEN OS_WIN10 COMPAT_CLOSE)},
    {"ext-unknown-asmv1", EXT, APP("<foo/>\r\n" COMPAT_OPEN OS_WIN10 COMPAT_CLOSE)},
    {"ext-unknown-foreign", EXT,
     APP("<x:foo xmlns:x=\"urn:minwine-probe\"><x:bar a=\"1\"/></x:foo>\r\n" COMPAT_OPEN OS_WIN10 COMPAT_CLOSE)},
    {"ext-bad-arch", EXT,
     XMLDECL ASM_OPEN "<assemblyIdentity type=\"win32\" name=\"minwine.probe.actctx\" version=\"1.0.0.0\" "
                      "processorArchitecture=\"x86\"/>" COMPAT_OPEN OS_WIN10 COMPAT_CLOSE ASM_CLOSE},
    {"ext-no-xmldecl", EXT, ASM_OPEN IDENTITY COMPAT_OPEN OS_WIN10 COMPAT_CLOSE ASM_CLOSE},
    {"ext-bom-utf8", EXT, "\xef\xbb\xbf" OS(OS_WIN10)},
    {"ext-utf16", GEN, 0, 0, 0, 0, 0, 1},
    {"ext-deep-100", GEN, 0, 0, 0, 0, 0, 2},
    {"ext-deep-3000", GEN, 0, 0, 0, 0, 0, 3},
    {"ext-deep-200", GEN, 0, 0, 0, 0, 0, 200},
    {"ext-deep-255", GEN, 0, 0, 0, 0, 0, 255},
    {"ext-deep-256", GEN, 0, 0, 0, 0, 0, 256},
    {"ext-deep-500", GEN, 0, 0, 0, 0, 0, 500},
    {"ext-deep-1000", GEN, 0, 0, 0, 0, 0, 1000},
    {"ext-deep-2000", GEN, 0, 0, 0, 0, 0, 2000},
    {"ext-big-1m", GEN, 0, 0, 0, 0, 0, 4},
    {"ext-empty", EXT, ""},
    {"ext-two-roots", EXT, APP("") ASM_OPEN ASM_CLOSE},
    {"ext-dup-compat", EXT,
     APP(COMPAT_OPEN OS_WIN81 COMPAT_CLOSE COMPAT_OPEN OS_WIN10 COMPAT_CLOSE)},
    {"emb1-win10", EMB, 0, OS(OS_WIN10), 1, 0},
    {"emb1-lang409-win10", EMB, 0, OS(OS_WIN10), 1, 0x409},
    {"emb2-win10", EMB, 0, OS(OS_WIN10), 2, 0},
    {"emb3-win10", EMB, 0, OS(OS_WIN10), 3, 0},
    {"emb4-win10", EMB, 0, OS(OS_WIN10), 4, 0},
    {"emb1-win81-emb2-win10", EMB, 0, OS(OS_WIN81), 1, 0, OS(OS_WIN10)},
    {"emb1-malformed", EMB, 0, XMLDECL ASM_OPEN "<compatibility>", 1, 0},
    {"emb1-win10-ext-identity", BOTH, APP(""), OS(OS_WIN10), 1, 0},
    {"emb1-identity-ext-win10", BOTH, OS(OS_WIN10), APP(""), 1, 0},
    {"emb1-win10-ext-malformed", BOTH, XMLDECL ASM_OPEN "<x", OS(OS_WIN10), 1, 0},
};

static int write_file(const WCHAR *path, const void *p, unsigned n) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return (int)GetLastError();
    DWORD w = 0;
    BOOL ok = WriteFile(f, p, n, &w, 0);
    CloseHandle(f);
    return ok && w == n ? 0 : (int)GetLastError();
}

/// The text of a generated manifest into mbuf/mlen.
static void generate(int which) {
    m_reset();
    if (which == 1) {
        // UTF-16LE with a BOM.
        static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-16\"?>" ASM_OPEN IDENTITY COMPAT_OPEN OS_WIN10
            COMPAT_CLOSE ASM_CLOSE;
        mbuf[0] = (char)0xFF;
        mbuf[1] = (char)0xFE;
        mlen = 2;
        for (unsigned i = 0; text[i]; i++) {
            mbuf[mlen++] = text[i];
            mbuf[mlen++] = 0;
        }
        return;
    }
    m_add(XMLDECL ASM_OPEN IDENTITY);
    if (which == 2 || which == 3 || which >= 100) {
        int depth = which == 2 ? 100 : which == 3 ? 3000 : which;
        m_add("<x:d xmlns:x=\"urn:minwine-probe\">");
        for (int i = 1; i < depth; i++)
            m_add("<x:d>");
        for (int i = 0; i < depth; i++)
            m_add("</x:d>");
        m_add("\r\n");
    } else if (which == 4) {
        m_add("<!--");
        while (mlen < (1u << 20))
            m_add("padding padding padding padding padding padding padding padding\r\n");
        m_add("-->\r\n");
    }
    m_add(COMPAT_OPEN OS_WIN10 COMPAT_CLOSE ASM_CLOSE);
}

static WCHAR exe_path[MAX_PATH], man_path[MAX_PATH], cmd[MAX_PATH * 2];

static void variant_path(const char *name) {
    WCHAR *p = wput(exe_path, dir);
    p = wput(p, L"\\v-");
    p = wput_a(p, name);
    wput(p, L".exe");
    wput(wput(man_path, exe_path), L".manifest");
}

/// Add RT_MANIFEST resources to the copy at exe_path.
static int embed(const char *text, int id, int lang, const char *second) {
    HANDLE u = BeginUpdateResourceW(exe_path, FALSE);
    if (!u)
        return (int)GetLastError();
    BOOL ok = UpdateResourceW(u, MAKEINTRESOURCEW(24), MAKEINTRESOURCEW(id), (WORD)lang, (void *)text, slen(text));
    if (ok && second)
        ok = UpdateResourceW(u, MAKEINTRESOURCEW(24), MAKEINTRESOURCEW(2), 0, (void *)second, slen(second));
    if (!ok) {
        int e = (int)GetLastError();
        EndUpdateResourceW(u, TRUE);
        return e;
    }
    return EndUpdateResourceW(u, FALSE) ? 0 : (int)GetLastError();
}

static char pipe_buf[4096];

/// Start the copy as "child <name>" and forward its output.
static void run_child(const char *name) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0)) {
        obs_r("variant-pipe", name, 0, GetLastError());
        return;
    }
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    WCHAR *p = wput(cmd, L"\"");
    p = wput(p, exe_path);
    p = wput(p, L"\" child ");
    wput_a(p, name);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    SetLastError(0);
    BOOL ok = CreateProcessW(exe_path, cmd, 0, 0, TRUE, 0, 0, dir, &si, &pi);
    DWORD e = GetLastError();
    CloseHandle(wr);
    obs_r("variant-start", name, ok, ok ? 0 : e);
    if (!ok) {
        CloseHandle(rd);
        return;
    }
    DWORD start = GetTickCount();
    for (;;) {
        DWORD w = WaitForSingleObject(pi.hProcess, 20);
        DWORD avail = 0;
        while (PeekNamedPipe(rd, 0, 0, 0, &avail, 0) && avail) {
            DWORD got = 0;
            if (!ReadFile(rd, pipe_buf, avail < sizeof pipe_buf ? avail : sizeof pipe_buf, &got, 0) || !got)
                break;
            out_n(pipe_buf, got);
        }
        if (w == WAIT_OBJECT_0)
            break;
        if (GetTickCount() - start > 20000) {
            TerminateProcess(pi.hProcess, 0xDEAD);
            obs("variant-timeout", name, 1);
            break;
        }
    }
    DWORD avail = 0, got = 0;
    while (PeekNamedPipe(rd, 0, 0, 0, &avail, 0) && avail && ReadFile(rd, pipe_buf, sizeof pipe_buf, &got, 0) && got)
        out_n(pipe_buf, got);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    obs_hex("variant-exit", name, code);
    CloseHandle(rd);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
}

static void one_variant(const variant *v) {
    variant_path(v->name);
    if (!CopyFileW(self_path, exe_path, FALSE)) {
        obs_r("variant-copy", v->name, 0, GetLastError());
        return;
    }
    int r = 0;
    if (v->mode == EXT || v->mode == BOTH)
        r = write_file(man_path, v->ext, slen(v->ext));
    if (!r && v->mode == GEN) {
        generate(v->gen);
        r = write_file(man_path, mbuf, mlen);
    }
    if (!r && (v->mode == EMB || v->mode == BOTH))
        r = embed(v->emb, v->id, v->lang, v->emb2);
    if (r) {
        obs("variant-prepare-error", v->name, r);
        return;
    }
    run_child(v->name);
}

static void variants_family(void) {
    for (unsigned i = 0; i < sizeof variants / sizeof variants[0]; i++)
        one_variant(&variants[i]);
}

// ------------------------------------------------------------ in-process

static WCHAR ok_path[MAX_PATH], bad_path[MAX_PATH], acp_path[MAX_PATH], emb_path[MAX_PATH];
static HANDLE ctx_a, ctx_b; // two contexts from ok_path

static HANDLE create_w(const char *name, DWORD size, DWORD flags, const WCHAR *src, const WCHAR *res,
                       HMODULE mod) {
    static ACTCTXW c;
    zero(&c, sizeof c);
    c.cbSize = size;
    c.dwFlags = flags;
    c.lpSource = src;
    c.lpResourceName = res;
    c.hModule = mod;
    c.lpApplicationName = L"minwine-probe";
    c.lpAssemblyDirectory = dir;
    HANDLE h;
    DWORD e;
    __try {
        SetLastError(0);
        h = CreateActCtxW(&c);
        e = GetLastError();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex(name, "exception", GetExceptionCode());
        return INVALID_HANDLE_VALUE;
    }
    head(name, 0);
    out(h == INVALID_HANDLE_VALUE ? "invalid" : h == 0 ? "null" : "handle");
    out(" err=");
    dec(e);
    out("\n");
    return h;
}

static void release(HANDLE h) {
    if (h && h != INVALID_HANDLE_VALUE)
        ReleaseActCtx(h);
}

static void prepare_files(void) {
    wput(wput(ok_path, dir), L"\\ok.manifest");
    wput(wput(bad_path, dir), L"\\bad.manifest");
    wput(wput(acp_path, dir), L"\\acp.manifest");
    static const char ok_text[] = APP(COMPAT_OPEN OS_WIN10 COMPAT_CLOSE COMCTL6);
    static const char bad_text[] = XMLDECL ASM_OPEN "<compat";
    static const char acp_text[] = WS(ACP("UTF-8") DPIAWARE("true"));
    obs("prepare-ok", 0, write_file(ok_path, ok_text, slen(ok_text)));
    obs("prepare-bad", 0, write_file(bad_path, bad_text, slen(bad_text)));
    obs("prepare-acp", 0, write_file(acp_path, acp_text, slen(acp_text)));
    // A copy with an embedded manifest, for the resource forms.
    variant_path("res");
    wput(emb_path, exe_path);
    CopyFileW(self_path, emb_path, FALSE);
    obs("prepare-res", 0, embed(OS(OS_WIN10), 1, 0, APP(COMCTL6)));
}

static void create_family(void) {
    release(create_w("create-ok", sizeof(ACTCTXW), 0, ok_path, 0, 0));
    release(create_w("create-size0", 0, 0, ok_path, 0, 0));
    release(create_w("create-size-small", sizeof(ACTCTXW) - 4, 0, ok_path, 0, 0));
    release(create_w("create-size-big", sizeof(ACTCTXW) + 8, 0, ok_path, 0, 0));
    release(create_w("create-size-v1", 32, 0, ok_path, 0, 0));
    release(create_w("create-null-source", sizeof(ACTCTXW), 0, 0, 0, 0));
    release(create_w("create-missing-file", sizeof(ACTCTXW), 0, L"C:\\nonexistent-mw\\x.manifest", 0, 0));
    release(create_w("create-malformed", sizeof(ACTCTXW), 0, bad_path, 0, 0));
    release(create_w("create-acp", sizeof(ACTCTXW), 0, acp_path, 0, 0));
    release(create_w("create-res-1", sizeof(ACTCTXW), ACTCTX_FLAG_RESOURCE_NAME_VALID, emb_path,
                     MAKEINTRESOURCEW(1), 0));
    release(create_w("create-res-2", sizeof(ACTCTXW), ACTCTX_FLAG_RESOURCE_NAME_VALID, emb_path,
                     MAKEINTRESOURCEW(2), 0));
    release(create_w("create-res-7", sizeof(ACTCTXW), ACTCTX_FLAG_RESOURCE_NAME_VALID, emb_path,
                     MAKEINTRESOURCEW(7), 0));
    release(create_w("create-exe-nores-flag", sizeof(ACTCTXW), 0, emb_path, 0, 0));
    HMODULE m = LoadLibraryExW(emb_path, 0, LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    obs_r("create-hmodule-load", 0, m != 0, GetLastError());
    if (m) {
        release(create_w("create-hmodule-1", sizeof(ACTCTXW),
                         ACTCTX_FLAG_HMODULE_VALID | ACTCTX_FLAG_RESOURCE_NAME_VALID, emb_path, MAKEINTRESOURCEW(1),
                         m));
        release(create_w("create-hmodule-nosource", sizeof(ACTCTXW),
                         ACTCTX_FLAG_HMODULE_VALID | ACTCTX_FLAG_RESOURCE_NAME_VALID, 0, MAKEINTRESOURCEW(1), m));
        FreeLibrary(m);
    }
    release(create_w("create-set-process-default", sizeof(ACTCTXW), ACTCTX_FLAG_SET_PROCESS_DEFAULT, ok_path, 0, 0));
    release(create_w("create-bad-flags", sizeof(ACTCTXW), 0x80000000, ok_path, 0, 0));
    release(create_w("create-appname", sizeof(ACTCTXW), ACTCTX_FLAG_APPLICATION_NAME_VALID, ok_path, 0, 0));
    release(create_w("create-asmdir", sizeof(ACTCTXW), ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID, ok_path, 0, 0));
    ACTCTXA ca;
    zero(&ca, sizeof ca);
    ca.cbSize = sizeof ca;
    char ap[MAX_PATH];
    unsigned i = 0;
    for (; ok_path[i] && i < MAX_PATH - 1; i++)
        ap[i] = (char)ok_path[i];
    ap[i] = 0;
    ca.lpSource = ap;
    SetLastError(0);
    HANDLE h = CreateActCtxA(&ca);
    obs_r("create-a", 0, h != INVALID_HANDLE_VALUE && h != 0, GetLastError());
    release(h);
    __try {
        SetLastError(0);
        h = CreateActCtxW(0);
        obs_r("create-null-struct", 0, h == INVALID_HANDLE_VALUE ? -1 : h == 0 ? 0 : 1, GetLastError());
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("create-null-struct-exception", 0, GetExceptionCode());
    }
    if (RtlCreateActivationContext_) {
        HANDLE r = 0;
        NTSTATUS s = RtlCreateActivationContext_(0, 0, 0, 0, 0, &r);
        obs_hex("RtlCreateActivationContext-null", 0, (unsigned)s);
    }
}

static void query_family(void) {
    HANDLE h = create_w("query-create", sizeof(ACTCTXW), 0, ok_path, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return;
    query_basic("query-basic-handle", h, 0);
    query_detailed("query-detailed-handle", h, 0);
    query_compat("query-compat-handle", h, 0);
    SIZE_T need = 0;
    SetLastError(0);
    BOOL ok = QueryActCtxW(0, h, 0, ActivationContextDetailedInformation, big, 8, &need);
    head("query-detailed-small", 0);
    dec(ok);
    out(" err=");
    dec(GetLastError());
    out(" need=");
    dec(need);
    out("\n");
    need = 0;
    SetLastError(0);
    ok = QueryActCtxW(0, h, 0, ActivationContextDetailedInformation, 0, 0, &need);
    head("query-detailed-null", 0);
    dec(ok);
    out(" err=");
    dec(GetLastError());
    out(" need=");
    dec(need);
    out("\n");
    SetLastError(0);
    ok = QueryActCtxW(0, h, 0, 99, big, sizeof big, &need);
    obs_r("query-class-99", 0, ok, GetLastError());
    SetLastError(0);
    ok = QueryActCtxW(0x40000000, h, 0, ActivationContextBasicInformation, big, sizeof big, &need);
    obs_r("query-bad-flags", 0, ok, GetLastError());
    // AssemblyDetailedInformationInActivationContext (3) for assembly 1
    // (the root) and 2 (the dependency).
    for (DWORD idx = 1; idx <= 3; idx++) {
        need = 0;
        SetLastError(0);
        ok = QueryActCtxW(0, h, &idx, 3, big, sizeof big, &need);
        head("query-assembly", idx == 1 ? "1" : idx == 2 ? "2" : "3");
        dec(ok);
        out(" err=");
        dec(GetLastError());
        if (ok) {
            ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION *a =
                (ACTIVATION_CONTEXT_ASSEMBLY_DETAILED_INFORMATION *)big;
            out(" flags=");
            hex(a->ulFlags);
            out(" files=");
            dec(a->ulFileCount);
            out(" id=");
            if (a->lpAssemblyEncodedAssemblyIdentity)
                put_w(a->lpAssemblyEncodedAssemblyIdentity, a->ulEncodedAssemblyIdentityLength / 2);
            out(" dir-set=");
            dec(a->lpAssemblyDirectoryName != 0);
            out(" manifest-type=");
            dec(a->ulManifestPathType);
        }
        out("\n");
    }
    if (RtlQueryInformationActivationContext_) {
        SIZE_T n = 0;
        NTSTATUS s = RtlQueryInformationActivationContext_(0, h, 0, ActivationContextDetailedInformation, big, 8, &n);
        head("RtlQueryInformationActivationContext-small", 0);
        hex((unsigned)s);
        out(" need=");
        dec(n);
        out("\n");
        s = RtlQueryInformationActivationContext_(0, h, 0, 99, big, sizeof big, &n);
        obs_hex("RtlQueryInformationActivationContext-class-99", 0, (unsigned)s);
    }
    release(h);
}

static HANDLE current(void) {
    HANDLE h = (HANDLE)1;
    if (!GetCurrentActCtx(&h))
        return (HANDLE)2;
    if (h)
        ReleaseActCtx(h);
    return h;
}

static const char *which(HANDLE h) {
    return h == 0 ? "none" : h == ctx_a ? "a" : h == ctx_b ? "b" : h == (HANDLE)2 ? "error" : "other";
}

static void obs_current(const char *name) {
    head(name, 0);
    out(which(current()));
    out("\n");
}

static DWORD deact_code;

static int deactivate_caught(DWORD flags, ULONG_PTR cookie) {
    deact_code = 0;
    __try {
        SetLastError(0);
        BOOL ok = DeactivateActCtx(flags, cookie);
        deact_code = GetLastError();
        return ok ? 1 : 0;
    } __except (deact_code = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        return -1;
    }
}

static void obs_deact(const char *name, DWORD flags, ULONG_PTR cookie) {
    int r = deactivate_caught(flags, cookie);
    head(name, 0);
    out(r < 0 ? "exception " : r ? "ok " : "fail ");
    hex(deact_code);
    out("\n");
}

/// One activation stack frame: its Flags, whether ActivationContext is the
/// handle activated, whether Previous is NULL, and whether the word after
/// the frame (0x18) holds the cookie ActivateActCtx returned for it.
static void obs_frame(const char *name, unsigned char *f, HANDLE ctx, ULONG_PTR cookie) {
    head(name, 0);
    if (!f) {
        out("null\n");
        return;
    }
    out("flags=");
    hex(*(DWORD *)(f + 0x10));
    out(" ctx-is-handle=");
    dec(*(HANDLE *)(f + 8) == ctx);
    out(" prev-null=");
    dec(*(void **)f == 0);
    out(" word-0x18-is-cookie=");
    dec(*(ULONG_PTR *)(f + 0x18) == cookie);
    out("\n");
}

static void stack_family(void) {
    ctx_a = create_w("stack-create-a", sizeof(ACTCTXW), 0, ok_path, 0, 0);
    ctx_b = create_w("stack-create-b", sizeof(ACTCTXW), 0, acp_path, 0, 0);
    if (ctx_a == INVALID_HANDLE_VALUE || ctx_b == INVALID_HANDLE_VALUE)
        return;
    obs_current("stack-current-start");
    ULONG_PTR c1 = 0, c2 = 0, c3 = 0;
    SetLastError(0);
    BOOL ok = ActivateActCtx(ctx_a, &c1);
    obs_r("stack-activate-a", 0, ok, GetLastError());
    obs_hex("stack-cookie-1", 0, c1);
    obs_current("stack-current-a");
    ok = ActivateActCtx(ctx_b, &c2);
    obs_r("stack-activate-b", 0, ok, GetLastError());
    obs_hex("stack-cookie-2", 0, c2);
    obs_current("stack-current-b");
    unsigned char *st = *(unsigned char **)(teb() + TEB_ACTIVATION_CONTEXT_STACK_POINTER);
    if (st) {
        obs("stack-next-cookie-seq", 0, *(DWORD *)(st + 0x1C));
        // The frames ActivateActCtx pushed (b on top of a), as
        // RTL_ACTIVATION_CONTEXT_STACK_FRAME: Previous 0x0,
        // ActivationContext 0x8, ULONG Flags 0x10 (D683).
        unsigned char *fb = *(unsigned char **)st;
        unsigned char *fa = fb ? *(unsigned char **)fb : 0;
        obs_frame("stack-frame-b", fb, ctx_b, c2);
        obs_frame("stack-frame-a", fa, ctx_a, c1);
    }
    obs_deact("stack-deactivate-b", 0, c2);
    obs_current("stack-current-after-b");
    obs_deact("stack-deactivate-a", 0, c1);
    obs_current("stack-current-after-a");
    obs_deact("stack-deactivate-a-again", 0, c1);
    obs_current("stack-current-after-again");
    obs_deact("stack-deactivate-bogus", 0, 0x12345678);
    obs_deact("stack-deactivate-zero", 0, 0);
    // Out of order: a then b, deactivate a.
    ActivateActCtx(ctx_a, &c1);
    ActivateActCtx(ctx_b, &c2);
    obs_deact("stack-early-a", 0, c1);
    obs_current("stack-current-after-early");
    obs_deact("stack-early-then-b", 0, c2);
    obs_current("stack-current-after-early-b");
    // The same with DEACTIVATE_ACTCTX_FLAG_FORCE_EARLY_DEACTIVATION.
    ActivateActCtx(ctx_a, &c1);
    ActivateActCtx(ctx_b, &c2);
    obs_deact("stack-force-early-a", DEACTIVATE_ACTCTX_FLAG_FORCE_EARLY_DEACTIVATION, c1);
    obs_current("stack-current-after-force");
    obs_deact("stack-force-then-b", 0, c2);
    obs_current("stack-current-after-force-b");
    ActivateActCtx(ctx_a, &c1);
    obs_deact("stack-bad-flags", 2, c1);
    obs_deact("stack-cleanup-a", 0, c1);
    obs_current("stack-current-after-cleanup");
    // The same context twice; NULL; INVALID_HANDLE_VALUE; no cookie pointer.
    ActivateActCtx(ctx_a, &c1);
    ok = ActivateActCtx(ctx_a, &c2);
    obs_r("stack-activate-a-twice", 0, ok, GetLastError());
    obs("stack-twice-cookies-differ", 0, c1 != c2);
    obs_deact("stack-twice-2", 0, c2);
    obs_current("stack-current-twice-1");
    obs_deact("stack-twice-1", 0, c1);
    SetLastError(0);
    ok = ActivateActCtx(ctx_a, &c1);
    ULONG_PTR cn = 0;
    BOOL okn = ActivateActCtx(0, &cn);
    obs_r("stack-activate-null", 0, okn, GetLastError());
    obs_current("stack-current-null");
    {
        ACTCTX_SECTION_KEYED_DATA d;
        zero(&d, sizeof d);
        d.cbSize = sizeof d;
        SetLastError(0);
        BOOL f = FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", &d);
        obs_r("stack-null-find-comctl32", 0, f, GetLastError());
    }
    obs_deact("stack-null-deactivate", 0, cn);
    obs_current("stack-current-after-null");
    obs_deact("stack-null-a", 0, c1);
    __try {
        SetLastError(0);
        ok = ActivateActCtx(INVALID_HANDLE_VALUE, &c3);
        obs_r("stack-activate-invalid", 0, ok, GetLastError());
        if (ok)
            obs_deact("stack-activate-invalid-deact", 0, c3);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("stack-activate-invalid-exception", 0, GetExceptionCode());
    }
    __try {
        SetLastError(0);
        ok = ActivateActCtx(ctx_a, 0);
        obs_r("stack-activate-nocookie", 0, ok, GetLastError());
        obs_current("stack-current-nocookie");
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("stack-activate-nocookie-exception", 0, GetExceptionCode());
    }
    __try {
        SetLastError(0);
        ok = GetCurrentActCtx(0);
        obs_r("stack-getcurrent-null", 0, ok, GetLastError());
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("stack-getcurrent-null-exception", 0, GetExceptionCode());
    }
    // The Rtl forms.
    if (RtlActivateActivationContext_ && RtlGetActiveActivationContext_ && RtlDeactivateActivationContext_) {
        HANDLE g = (HANDLE)1;
        NTSTATUS s = RtlGetActiveActivationContext_(&g);
        head("rtl-get-active", 0);
        hex((unsigned)s);
        out(" ");
        out(which(g));
        out("\n");
        if (s == 0 && g)
            RtlReleaseActivationContext_(g);
        ULONG_PTR c = 0;
        s = RtlActivateActivationContext_(0, ctx_b, &c);
        obs_hex("rtl-activate-b", 0, (unsigned)s);
        obs_current("rtl-current-b");
        s = RtlActivateActivationContext_(0x80, ctx_b, &cn);
        obs_hex("rtl-activate-bad-flags", 0, (unsigned)s);
        __try {
            RtlDeactivateActivationContext_(0, c);
            obs("rtl-deactivate-b", 0, 1);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("rtl-deactivate-b-exception", 0, GetExceptionCode());
        }
        __try {
            RtlDeactivateActivationContext_(0, 0x77);
            obs("rtl-deactivate-bogus", 0, 1);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            obs_hex("rtl-deactivate-bogus-exception", 0, GetExceptionCode());
        }
    }
    obs_current("stack-current-end");
}

static void lifetime_family(void) {
    HANDLE h = create_w("life-create", sizeof(ACTCTXW), 0, ok_path, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return;
    AddRefActCtx(h);
    ReleaseActCtx(h);
    query_basic("life-after-addref-release", h, 0);
    // Run r1: releasing the last reference while the context was active
    // freed it (the next query faulted), so the activation holds none.
    // Here GetCurrentActCtx's reference keeps it while the creator's goes.
    ULONG_PTR c = 0;
    ActivateActCtx(h, &c);
    HANDLE cur = (HANDLE)1;
    GetCurrentActCtx(&cur);
    ReleaseActCtx(h);
    obs("life-current-after-creator-release", 0, cur == h);
    query_compat("life-current-ref-query", cur, 0);
    obs_deact("life-current-ref-deactivate", 0, c);
    if (cur)
        ReleaseActCtx(cur);
    h = create_w("life-create-2", sizeof(ACTCTXW), 0, ok_path, 0, 0);
    SetLastError(0);
    BOOL ok = ZombifyActCtx(h);
    obs_r("life-zombify", 0, ok, GetLastError());
    query_basic("life-zombie-query-basic", h, 0);
    query_detailed("life-zombie-query-detailed", h, 0);
    ok = ActivateActCtx(h, &c);
    obs_r("life-zombie-activate", 0, ok, GetLastError());
    if (ok) {
        ACTCTX_SECTION_KEYED_DATA d;
        zero(&d, sizeof d);
        d.cbSize = sizeof d;
        SetLastError(0);
        BOOL f = FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", &d);
        obs_r("life-zombie-find", 0, f, GetLastError());
        obs_deact("life-zombie-deactivate", 0, c);
    }
    SetLastError(0);
    ok = ZombifyActCtx(h);
    obs_r("life-zombify-again", 0, ok, GetLastError());
    ReleaseActCtx(h);
    SetLastError(0);
    ok = ZombifyActCtx(0);
    obs_r("life-zombify-null", 0, ok, GetLastError());
    SetLastError(0);
    ok = ZombifyActCtx(INVALID_HANDLE_VALUE);
    obs_r("life-zombify-invalid", 0, ok, GetLastError());
    __try {
        AddRefActCtx(0);
        ReleaseActCtx(0);
        AddRefActCtx(INVALID_HANDLE_VALUE);
        ReleaseActCtx(INVALID_HANDLE_VALUE);
        obs("life-null-invalid-refs", 0, 1);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("life-null-invalid-refs-exception", 0, GetExceptionCode());
    }
    if (RtlZombifyActivationContext_) {
        obs_hex("rtl-zombify-null", 0, (unsigned)RtlZombifyActivationContext_(0));
    }
    if (RtlAddRefActivationContext_ && RtlReleaseActivationContext_) {
        h = create_w("life-create-3", sizeof(ACTCTXW), 0, ok_path, 0, 0);
        if (h != INVALID_HANDLE_VALUE) {
            RtlAddRefActivationContext_(h);
            RtlReleaseActivationContext_(h);
            query_basic("life-after-rtl-addref-release", h, 0);
            release(h);
        }
    }
}

static void find_one(const char *name, DWORD flags, ULONG section, const WCHAR *key, DWORD size) {
    ACTCTX_SECTION_KEYED_DATA d;
    zero(&d, sizeof d);
    d.cbSize = size;
    SetLastError(0);
    BOOL ok = FindActCtxSectionStringW(flags, 0, section, key, &d);
    DWORD e = GetLastError();
    head(name, 0);
    dec(ok);
    out(" err=");
    dec(e);
    if (ok) {
        out(" format=");
        dec(d.ulDataFormatVersion);
        out(" len=");
        dec(d.ulLength);
        out(" section-len=");
        dec(d.ulSectionTotalLength);
        out(" roster=");
        dec(d.ulAssemblyRosterIndex);
        out(" hactctx=");
        out(which(d.hActCtx));
        out(" flags=");
        hex(d.ulFlags);
        if (d.hActCtx && (flags & FIND_ACTCTX_SECTION_KEY_RETURN_HACTCTX))
            ReleaseActCtx(d.hActCtx);
    }
    out("\n");
}

static void find_family(void) {
    if (ctx_a == INVALID_HANDLE_VALUE || !ctx_a)
        return;
    obs_current("find-current-at-start");
    find_one("find-nothing-active-comctl32-hactctx", FIND_ACTCTX_SECTION_KEY_RETURN_HACTCTX,
             ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-nothing-active-comctl32", 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll",
             sizeof(ACTCTX_SECTION_KEYED_DATA));
    ULONG_PTR c = 0;
    ActivateActCtx(ctx_a, &c);
    find_one("find-comctl32", 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll",
             sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-comctl32-upper", 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"COMCTL32.DLL",
             sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-comctl32-noext", 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32",
             sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-comctl32-hactctx", FIND_ACTCTX_SECTION_KEY_RETURN_HACTCTX,
             ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-missing", 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"nonexistent-mw.dll",
             sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-class-Button", 0, ACTIVATION_CONTEXT_SECTION_WINDOW_CLASS_REDIRECTION, L"Button",
             sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-class-SysListView32", 0, ACTIVATION_CONTEXT_SECTION_WINDOW_CLASS_REDIRECTION, L"SysListView32",
             sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-size-small", 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", 16);
    find_one("find-size-v1", 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", 0x40);
    find_one("find-bad-flags", 0x100, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll",
             sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-section-99", 0, 99, L"comctl32.dll", sizeof(ACTCTX_SECTION_KEYED_DATA));
    find_one("find-section-0", 0, 0, L"comctl32.dll", sizeof(ACTCTX_SECTION_KEYED_DATA));
    SetLastError(0);
    BOOL ok = FindActCtxSectionStringW(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, L"comctl32.dll", 0);
    obs_r("find-null-data", 0, ok, GetLastError());
    ACTCTX_SECTION_KEYED_DATA d;
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    SetLastError(0);
    ok = FindActCtxSectionStringA(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, "comctl32.dll", &d);
    obs_r("find-a-comctl32", 0, ok, GetLastError());
    GUID g = {0x12345678, 0x1234, 0x5678, {1, 2, 3, 4, 5, 6, 7, 8}};
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    SetLastError(0);
    ok = FindActCtxSectionGuid(0, 0, ACTIVATION_CONTEXT_SECTION_COM_SERVER_REDIRECTION, &g, &d);
    obs_r("find-guid-com-missing", 0, ok, GetLastError());
    zero(&d, sizeof d);
    d.cbSize = 8;
    SetLastError(0);
    ok = FindActCtxSectionGuid(0, 0, ACTIVATION_CONTEXT_SECTION_COM_SERVER_REDIRECTION, &g, &d);
    obs_r("find-guid-size-small", 0, ok, GetLastError());
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    SetLastError(0);
    ok = FindActCtxSectionGuid(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, &g, &d);
    obs_r("find-guid-string-section", 0, ok, GetLastError());
    zero(&d, sizeof d);
    d.cbSize = sizeof d;
    SetLastError(0);
    ok = FindActCtxSectionGuid(0, 0, ACTIVATION_CONTEXT_SECTION_COM_SERVER_REDIRECTION, 0, &d);
    obs_r("find-guid-null", 0, ok, GetLastError());
    if (RtlFindActivationContextSectionString_) {
        UNICODE_STRING u;
        u.Buffer = (PWSTR)L"comctl32.dll";
        u.Length = 24;
        u.MaximumLength = 26;
        zero(&d, sizeof d);
        d.cbSize = sizeof d;
        NTSTATUS s = RtlFindActivationContextSectionString_(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, &u, &d);
        obs_hex("rtl-find-comctl32", 0, (unsigned)s);
        u.Buffer = (PWSTR)L"nonexistent-mw.dll";
        u.Length = 36;
        u.MaximumLength = 38;
        s = RtlFindActivationContextSectionString_(0, 0, ACTIVATION_CONTEXT_SECTION_DLL_REDIRECTION, &u, &d);
        obs_hex("rtl-find-missing", 0, (unsigned)s);
    }
    HMODULE m = LoadLibraryW(L"comctl32.dll");
    head("find-loadlibrary-comctl32", 0);
    if (m) {
        GetModuleFileNameW(m, wbuf, 1024);
        out("1 winsxs=");
        dec(wcontains_ci(wbuf, L"\\winsxs\\"));
        out(" TaskDialog=");
        dec(GetProcAddress(m, "TaskDialog") != 0);
    } else {
        out("0 err=");
        dec(GetLastError());
    }
    out("\n");
    obs_deact("find-deactivate", 0, c);
}

static volatile LONG seen_thread, seen_pool, seen_apc;
static HANDLE pool_done;

// D685: what a thread created under a sees on its activation stack before
// it activates anything, read in thread_seen and printed by threads_family.
static volatile LONG inh_stack_null = -1, inh_frame_null = -1, inh_ctx_is_a = -1, inh_prev_null = -1;
static volatile DWORD inh_flags, inh_stack_flags, inh_next_seq;

static void read_inherited(void) {
    unsigned char *st = *(unsigned char **)(teb() + TEB_ACTIVATION_CONTEXT_STACK_POINTER);
    inh_stack_null = st == 0;
    if (!st)
        return;
    inh_stack_flags = *(DWORD *)(st + 0x18);
    inh_next_seq = *(DWORD *)(st + 0x1C);
    unsigned char *f = *(unsigned char **)st;
    inh_frame_null = f == 0;
    if (!f)
        return;
    inh_ctx_is_a = *(HANDLE *)(f + 8) == ctx_a;
    inh_prev_null = *(void **)f == 0;
    inh_flags = *(DWORD *)(f + 0x10);
}

static DWORD WINAPI thread_seen(void *p) {
    (void)p;
    read_inherited();
    HANDLE h = current();
    seen_thread = h == 0 ? 0 : h == ctx_a ? 1 : h == ctx_b ? 2 : 3;
    // Exit with a context still active.
    ULONG_PTR c = 0;
    ActivateActCtx(ctx_b, &c);
    return 0;
}

static void CALLBACK pool_seen(PTP_CALLBACK_INSTANCE i, void *p) {
    (void)i;
    (void)p;
    HANDLE h = current();
    seen_pool = h == 0 ? 0 : h == ctx_a ? 1 : h == ctx_b ? 2 : 3;
    SetEvent(pool_done);
}

static void CALLBACK apc_seen(ULONG_PTR p) {
    (void)p;
    HANDLE h = current();
    seen_apc = h == 0 ? 0 : h == ctx_a ? 1 : h == ctx_b ? 2 : 3;
}

static HANDLE apc_ready, apc_go;

static DWORD WINAPI apc_target(void *p) {
    (void)p;
    SetEvent(apc_ready);
    WaitForSingleObjectEx(apc_go, 10000, TRUE);
    return 0;
}

// D685: does the new thread's inherited frame keep its context alive? The
// creator deactivates and releases its only reference while the thread is
// suspended; the thread then asks for and queries its context.
static volatile LONG ref_state = -1, ref_get = -1, ref_is_ctx = -1, ref_query = -1;
static volatile DWORD ref_query_err, ref_code;

static DWORD WINAPI thread_ref(void *p) {
    __try {
        HANDLE cur = (HANDLE)1;
        BOOL ok = GetCurrentActCtx(&cur);
        ref_get = ok;
        ref_is_ctx = cur == (HANDLE)p;
        ACTIVATION_CONTEXT_BASIC_INFORMATION b;
        zero(&b, sizeof b);
        SIZE_T need = 0;
        SetLastError(0);
        ref_query = QueryActCtxW(0, cur, 0, ActivationContextBasicInformation, &b, sizeof b, &need);
        ref_query_err = GetLastError();
        if (ok && cur)
            ReleaseActCtx(cur);
        ref_state = 1;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        ref_code = GetExceptionCode();
        ref_state = 2;
    }
    return 0;
}

typedef BOOL (*dll_seen_fn)(DWORD, HANDLE *, BOOL *, DWORD *);
typedef BOOL (*dll_stack_fn)(DWORD, LONG *, HANDLE *);

static void threads_family(void) {
    if (ctx_a == INVALID_HANDLE_VALUE || !ctx_a)
        return;
    // D685: the observer of DLL_THREAD_ATTACH, loaded before any thread.
    HMODULE dll = LoadLibraryW(L"m9_actctx_dll.dll");
    dll_seen_fn dll_seen = dll ? (dll_seen_fn)(void *)GetProcAddress(dll, "actctx_dll_seen") : 0;
    dll_stack_fn dll_stack = dll ? (dll_stack_fn)(void *)GetProcAddress(dll, "actctx_dll_stack") : 0;
    ULONG_PTR c = 0;
    ActivateActCtx(ctx_a, &c);
    seen_thread = -1;
    DWORD new_tid = 0;
    HANDLE t = CreateThread(0, 0, thread_seen, 0, 0, &new_tid);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    obs("thread-new-sees", 0, seen_thread);
    obs_current("thread-main-after");
    seen_pool = -1;
    pool_done = CreateEventW(0, TRUE, FALSE, 0);
    SetLastError(0);
    BOOL ok = TrySubmitThreadpoolCallback(pool_seen, 0, 0);
    obs_r("pool-submit", 0, ok, GetLastError());
    WaitForSingleObject(pool_done, 10000);
    obs("pool-callback-sees", 0, seen_pool);
    // A work object created while a is active, submitted while none is.
    PTP_WORK w = CreateThreadpoolWork((PTP_WORK_CALLBACK)(void *)pool_seen, 0, 0);
    obs_deact("pool-deactivate-before-submit", 0, c);
    ResetEvent(pool_done);
    seen_pool = -1;
    if (w) {
        SubmitThreadpoolWork(w);
        WaitForSingleObject(pool_done, 10000);
        WaitForThreadpoolWorkCallbacks(w, FALSE);
        CloseThreadpoolWork(w);
    }
    obs("pool-work-created-under-a-sees", 0, seen_pool);
    // An APC queued while a is active, to a thread with none.
    apc_ready = CreateEventW(0, TRUE, FALSE, 0);
    apc_go = CreateEventW(0, TRUE, FALSE, 0);
    seen_apc = -1;
    t = CreateThread(0, 0, apc_target, 0, 0, 0);
    WaitForSingleObject(apc_ready, 10000);
    ActivateActCtx(ctx_a, &c);
    QueueUserAPC(apc_seen, t, 0);
    obs_deact("apc-deactivate-after-queue", 0, c);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    obs("apc-sees", 0, seen_apc);
    // An APC this thread queues to itself while b is active.
    ActivateActCtx(ctx_b, &c);
    seen_apc = -1;
    QueueUserAPC(apc_seen, GetCurrentThread(), 0);
    SleepEx(0, TRUE);
    obs("apc-self-queued-under-b-sees", 0, seen_apc);
    obs_deact("apc-deactivate-b", 0, c);
    CloseHandle(apc_ready);
    CloseHandle(apc_go);
    CloseHandle(pool_done);
    // D685: the new thread's stack as it started (thread_seen, under a).
    head("thread-inherited-frame", 0);
    out("stack-null=");
    dec(inh_stack_null);
    out(" frame-null=");
    dec(inh_frame_null);
    out(" ctx-is-a=");
    dec(inh_ctx_is_a);
    out(" prev-null=");
    dec(inh_prev_null);
    out(" flags=");
    hex(inh_flags);
    out(" stack-flags=");
    hex(inh_stack_flags);
    out(" next-cookie-seq=");
    dec(inh_next_seq);
    out("\n");
    // D685: the context DLL_THREAD_ATTACH saw on that thread.
    head("thread-dll-attach", 0);
    if (!dll_seen) {
        out("no-dll\n");
    } else {
        HANDLE dh = 0;
        BOOL dok = 0;
        DWORD derr = 0;
        if (!dll_seen(new_tid, &dh, &dok, &derr)) {
            out("not-called\n");
        } else {
            out(which(dh));
            out(" ok=");
            dec(dok);
            out(" err=");
            dec(derr);
            out("\n");
        }
    }
    // D686: that thread's activation stack inside DLL_THREAD_ATTACH.
    head("thread-dll-attach-stack", 0);
    LONG sv[6] = {0, 0, 0, 0, 0, 0};
    HANDLE sctx = 0;
    if (!dll_stack) {
        out("no-dll\n");
    } else if (!dll_stack(new_tid, sv, &sctx)) {
        out("not-called\n");
    } else {
        out("stack-null=");
        dec(sv[0]);
        out(" frame-null=");
        dec(sv[1]);
        out(" depth=");
        dec(sv[2]);
        out(" ctx=");
        out(sv[1] ? "-" : which(sctx));
        out(" flags=");
        hex((DWORD)sv[3]);
        out(" stack-flags=");
        hex((DWORD)sv[4]);
        out(" next-cookie-seq=");
        dec(sv[5]);
        out("\n");
    }
    // D685: the creator's last reference released while its thread is
    // suspended under the context.
    HANDLE r = create_w("thread-ref-create", sizeof(ACTCTXW), 0, ok_path, 0, 0);
    if (r != INVALID_HANDLE_VALUE) {
        ULONG_PTR rc = 0;
        ActivateActCtx(r, &rc);
        t = CreateThread(0, 0, thread_ref, r, CREATE_SUSPENDED, 0);
        obs_deact("thread-ref-deactivate", 0, rc);
        ReleaseActCtx(r);
        if (t) {
            ResumeThread(t);
            WaitForSingleObject(t, 10000);
            CloseHandle(t);
        }
        head("thread-ref-after-creator-release", 0);
        out("state=");
        dec(ref_state);
        out(" get=");
        dec(ref_get);
        out(" is-ctx=");
        dec(ref_is_ctx);
        out(" query=");
        dec(ref_query);
        out(" err=");
        dec(ref_query_err);
        out(" exception=");
        hex(ref_code);
        out("\n");
    }
}

// ------------------------------------------------------------ limits

static WCHAR lim_path[MAX_PATH];

static int create_ok(const WCHAR *path) {
    ACTCTXW c;
    zero(&c, sizeof c);
    c.cbSize = sizeof c;
    c.lpSource = path;
    HANDLE h = CreateActCtxW(&c);
    if (h == INVALID_HANDLE_VALUE)
        return -(int)GetLastError();
    ReleaseActCtx(h);
    return 1;
}

static int depth_ok(int depth) {
    generate(depth < 100 ? 100 : depth);
    if (depth < 100) {
        m_reset();
        m_add(XMLDECL ASM_OPEN IDENTITY "<x:d xmlns:x=\"urn:minwine-probe\">");
        for (int i = 1; i < depth; i++)
            m_add("<x:d>");
        for (int i = 0; i < depth; i++)
            m_add("</x:d>");
        m_add(COMPAT_OPEN OS_WIN10 COMPAT_CLOSE ASM_CLOSE);
    }
    write_file(lim_path, mbuf, mlen);
    return create_ok(lim_path);
}

/// A manifest of exactly `total` bytes: a comment pads it.
static int size_ok(unsigned total) {
    static const char pre[] = XMLDECL ASM_OPEN IDENTITY COMPAT_OPEN OS_WIN10 COMPAT_CLOSE "<!--";
    static const char post[] = "-->" ASM_CLOSE;
    unsigned fixed = slen(pre) + slen(post);
    if (total < fixed)
        return 0;
    HANDLE f = CreateFileW(lim_path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return -(int)GetLastError();
    DWORD w;
    WriteFile(f, pre, slen(pre), &w, 0);
    unsigned left = total - fixed;
    for (unsigned i = 0; i < sizeof mbuf; i++)
        mbuf[i] = 'p';
    while (left) {
        unsigned n = left < sizeof mbuf ? left : sizeof mbuf;
        WriteFile(f, mbuf, n, &w, 0);
        left -= n;
    }
    WriteFile(f, post, slen(post), &w, 0);
    CloseHandle(f);
    return create_ok(lim_path);
}

static void limits_family(void) {
    wput(wput(lim_path, dir), L"\\limit.manifest");
    // Nesting depth of foreign elements inside <assembly>: 1000 passed and
    // 2000 failed at process start in run r2.
    obs("limit-depth-1", 0, depth_ok(1));
    obs("limit-depth-1000", 0, depth_ok(1000));
    obs("limit-depth-2000", 0, depth_ok(2000));
    int lo = 1000, hi = 2000;
    while (hi - lo > 1) {
        int mid = (lo + hi) / 2;
        if (depth_ok(mid) == 1)
            lo = mid;
        else
            hi = mid;
    }
    obs("limit-depth-max-ok", 0, lo);
    obs("limit-depth-first-fail", 0, depth_ok(hi));
    // File size: 1 MiB passed at process start in run r1.
    unsigned sizes[] = {1u << 20, 4u << 20, 16u << 20, 64u << 20};
    unsigned last_ok = 0, first_fail = 0;
    for (int i = 0; i < 4; i++) {
        int r = size_ok(sizes[i]);
        head("limit-size", 0);
        dec(sizes[i]);
        out(" ");
        dec(r);
        out("\n");
        if (r == 1)
            last_ok = sizes[i];
        else if (!first_fail)
            first_fail = sizes[i];
    }
    if (first_fail && last_ok && first_fail > last_ok) {
        unsigned a = last_ok, b = first_fail;
        // To 64 KiB: each step writes and parses a file of up to 64 MiB.
        while (b - a > (64u << 10)) {
            unsigned mid = a + (b - a) / 2;
            if (size_ok(mid) == 1)
                a = mid;
            else
                b = mid;
        }
        obs("limit-size-max-ok", 0, a);
        obs("limit-size-first-fail", 0, size_ok(b));
    }
    DeleteFileW(lim_path);
}

// ------------------------------------------------------------ runner

static DWORD WINAPI family_thread(void *f) {
    __try {
        ((void (*)(void))f)();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("family-exception", 0, GetExceptionCode());
    }
    return 0;
}

static int family(const char *name, void (*f)(void)) {
    head("begin", name);
    out("\n");
    HANDLE th = CreateThread(0, 0, family_thread, (void *)f, 0, 0);
    if (!th) {
        obs("family-thread-error", name, GetLastError());
        return 1;
    }
    DWORD w = WaitForSingleObject(th, name[0] == 'v' ? 280000 : name[0] == 'l' ? 150000 : 60000);
    CloseHandle(th);
    if (w != WAIT_OBJECT_0) {
        obs("family-timeout", name, w);
        return 0;
    }
    return 1;
}

static void cleanup(void) {
    WIN32_FIND_DATAW fd;
    WCHAR pattern[MAX_PATH];
    wput(wput(pattern, dir), L"\\*");
    HANDLE f = FindFirstFileW(pattern, &fd);
    int left = 0;
    if (f != INVALID_HANDLE_VALUE) {
        do {
            if (fd.cFileName[0] == '.')
                continue;
            WCHAR p[MAX_PATH];
            wput(wput(wput(p, dir), L"\\"), fd.cFileName);
            if (!DeleteFileW(p))
                left++;
        } while (FindNextFileW(f, &fd));
        FindClose(f);
    }
    obs("cleanup-left", 0, left + !RemoveDirectoryW(dir));
}

void entry(void) {
    resolve();
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++) {
        if (cl[i] == ' ' && cl[i + 1] == 'c' && cl[i + 2] == 'h' && cl[i + 3] == 'i' && cl[i + 4] == 'l' &&
            cl[i + 5] == 'd' && cl[i + 6] == ' ')
            ExitProcess((UINT)child(cl + i + 7));
    }
    GetModuleFileNameW(0, self_path, MAX_PATH);
    WCHAR *p = dir + GetTempPathW(MAX_PATH - 40, dir);
    p = wput(p, L"mwactctx-");
    wnum(p, GetCurrentProcessId());
    CreateDirectoryW(dir, 0);
    obs("env-temp-dir-created", 0, GetFileAttributesW(dir) != INVALID_FILE_ATTRIBUTES);
    child_activation(); // the parent: no manifest
    prepare_files();
    int go = family("variants", variants_family);
    go = go && family("create", create_family);
    go = go && family("query", query_family);
    go = go && family("stack", stack_family);
    go = go && family("lifetime", lifetime_family);
    go = go && family("find", find_family);
    go = go && family("threads", threads_family);
    go = go && family("limits", limits_family);
    release(ctx_a);
    release(ctx_b);
    cleanup();
    obs("done", 0, go);
    ExitProcess(0);
}
