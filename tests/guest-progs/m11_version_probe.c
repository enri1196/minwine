// level: kernel32-only
// link: ntdll
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 slice 6: an observation-only probe of the version a program sees,
// for God of War (2018), whose exe has MajorOperatingSystemVersion and
// MajorSubsystemVersion 10.0 and no compatibility manifest, and which shows
// "You need at least Windows 10." when VerifyVersionInfoW(10.0.0, GE on
// major, minor and service-pack major) fails (D791; IsWindows10OrGreater
// inlined from versionhelpers.h).
//
// The parent (no arguments) copies itself into a fresh temporary directory
// once per variant, sets the copy's optional-header versions (and, for the
// manifest variants, an RT_MANIFEST resource with the Windows 10
// supportedOS GUID), starts it with "child <variant>" on a pipe and
// forwards what it prints:
//
//   os6-sub6        OS 6.0, subsystem 6.0, no manifest (D595's r1/r2 case)
//   os6-sub10       OS 6.0, subsystem 10.0, no manifest
//   os10-sub6       OS 10.0, subsystem 6.0, no manifest
//   os10-sub10      OS 10.0, subsystem 10.0, no manifest (God of War's)
//   os6-sub6-win10  OS 6.0, subsystem 6.0, the Windows 10 manifest
//   os10-sub6.2     OS 10.0, subsystem 6.2, no manifest
//   os10-sub6.3     OS 10.0, subsystem 6.3, no manifest
//   os10-sub10-gui  OS 10.0, subsystem 10.0, IMAGE_SUBSYSTEM_WINDOWS_GUI
//
// Native run 48656215886 (D799) saw os6-sub10 and os10-sub10 exit with
// 0xC000007B before printing anything. The later variants look for why:
// the subsystem version from which Windows refuses this image, and whether
// a GUI program (as God of War is) is refused too. Native run 48735496584
// (D806) saw subsystem 6.3 and 10.0 refused for console and GUI alike, while
// God of War (subsystem 10.0) runs. The "-loadconfig", "-loadconfig-min",
// "-swaprun", "-linker14.16", "-reserve4m" and "-checksum" variants each
// change one field of os10-sub10 toward God of War's headers: a load config
// directory of 0x100 or 0x70 bytes (zero but its Size), the
// NET_RUN_FROM_SWAP file characteristic, linker version 14.16, a 4 MiB stack
// reserve, a computed CheckSum. m11_version_probe_pdata
// is this probe built with unwind tables (.pdata, as God of War has): it
// runs the subsystem-10 variants only, named "pdata-<variant>".
//
// Each child prints GetVersionExW, RtlGetVersion, the PEB's OS version
// fields, VerifyVersionInfoW(10.0) as IsWindows10OrGreater calls it, and
// VerifyVersionInfoW(6.2) and (6.3). Every line is "observe <variant>.<name>
// <values>"; the build number is printed only as whether it is at least
// 10240, so no machine-specific value appears. Exit code 0.

#include "k32.h"
#include <winternl.h>

NTSTATUS NTAPI RtlGetVersion(PRTL_OSVERSIONINFOW);

#ifndef PROBE_PDATA
static const char *variant_name = "parent";
#else
static const char *variant_name = "pdata-parent";
#endif

static void obs_num(const char *name, long long v) {
    out("observe ");
    out(variant_name);
    out(".");
    out(name);
    out(" ");
    dec(v);
    out("\n");
}

static void obs_ver(const char *name, DWORD major, DWORD minor, DWORD build) {
    out("observe ");
    out(variant_name);
    out(".");
    out(name);
    out(" ");
    dec(major);
    out(".");
    dec(minor);
    out(build >= 10240 ? " build>=10240\n" : " build<10240\n");
}

/// versionhelpers.h's IsWindowsVersionOrGreater, as God of War inlines it.
static void verify(const char *name, WORD major, WORD minor) {
    OSVERSIONINFOEXW v;
    BYTE *b = (BYTE *)&v;
    for (unsigned i = 0; i < sizeof v; i++)
        b[i] = 0;
    v.dwOSVersionInfoSize = sizeof v;
    v.dwMajorVersion = major;
    v.dwMinorVersion = minor;
    DWORDLONG mask = VerSetConditionMask(
        VerSetConditionMask(VerSetConditionMask(0, VER_MAJORVERSION, VER_GREATER_EQUAL), VER_MINORVERSION,
                            VER_GREATER_EQUAL),
        VER_SERVICEPACKMAJOR, VER_GREATER_EQUAL);
    SetLastError(0);
    BOOL ok = VerifyVersionInfoW(&v, VER_MAJORVERSION | VER_MINORVERSION | VER_SERVICEPACKMAJOR, mask);
    DWORD e = GetLastError();
    out("observe ");
    out(variant_name);
    out(".");
    out(name);
    out(ok ? " TRUE err=" : " FALSE err=");
    dec(e);
    out("\n");
}

static int child(void) {
    OSVERSIONINFOEXW v;
    BYTE *b = (BYTE *)&v;
    for (unsigned i = 0; i < sizeof v; i++)
        b[i] = 0;
    v.dwOSVersionInfoSize = sizeof v;
    if (GetVersionExW((OSVERSIONINFOW *)&v))
        obs_ver("GetVersionExW", v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber);
    else
        obs_num("GetVersionExW-failed", GetLastError());
    RTL_OSVERSIONINFOW r;
    b = (BYTE *)&r;
    for (unsigned i = 0; i < sizeof r; i++)
        b[i] = 0;
    r.dwOSVersionInfoSize = sizeof r;
    LONG s = RtlGetVersion(&r);
    if (s == 0)
        obs_ver("RtlGetVersion", r.dwMajorVersion, r.dwMinorVersion, r.dwBuildNumber);
    else
        obs_num("RtlGetVersion-status", s);
    BYTE *peb = (BYTE *)__readgsqword(0x60);
    obs_ver("PEB.OSVersion", *(DWORD *)(peb + 0x118), *(DWORD *)(peb + 0x11C), *(WORD *)(peb + 0x120));
    obs_num("PEB.ImageSubsystemMajorVersion", *(DWORD *)(peb + 0x12C));
    obs_num("PEB.ImageSubsystemMinorVersion", *(DWORD *)(peb + 0x130));
    verify("IsWindows10OrGreater", 10, 0);
    verify("IsWindows8Point1OrGreater", 6, 3);
    verify("IsWindows8OrGreater", 6, 2);
    return 0;
}

// ------------------------------------------------------------ the parent

static WCHAR self_path[MAX_PATH], dir[MAX_PATH], exe_path[MAX_PATH], cmd[MAX_PATH * 2];
static BYTE image[1 << 20];
static char pipe_buf[4096];

static WCHAR *wput(WCHAR *p, const WCHAR *s) {
    while (*s)
        *p++ = *s++;
    *p = 0;
    return p;
}

static WCHAR *wput_a(WCHAR *p, const char *s) {
    while (*s)
        *p++ = (WCHAR)*s++;
    *p = 0;
    return p;
}

static WCHAR *wnum(WCHAR *p, DWORD n) {
    WCHAR t[12];
    int k = 0;
    do {
        t[k++] = (WCHAR)('0' + n % 10);
        n /= 10;
    } while (n);
    while (k)
        *p++ = t[--k];
    *p = 0;
    return p;
}

static const char manifest[] =
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
    "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"
    "<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application>\r\n"
    "<supportedOS Id=\"{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}\"/>\r\n"
    "</application></compatibility>\r\n"
    "</assembly>\r\n";

/// One field of an OS 10.0 / subsystem 10.0 copy changed toward God of
/// War (2018)'s headers (D806's proposed set): which.
enum {
    T_NONE,
    T_LOADCONFIG,     // a load config directory of 0x100 bytes, as God of War's
    T_LOADCONFIG_MIN, // a minimal load config directory of 0x70 bytes
    T_SWAPRUN,        // IMAGE_FILE_NET_RUN_FROM_SWAP in the file characteristics
    T_LINKER,         // linker version 14.16
    T_RESERVE,        // SizeOfStackReserve 4 MiB
    T_CHECKSUM,       // the optional header's CheckSum computed
};

typedef struct {
    const char *name;
    WORD os, sub, sub_minor;
    int manifest, gui, tweak;
} variant;

/// The load config directories a T_LOADCONFIG copy points at: zero but for
/// their Size field (IMAGE_LOAD_CONFIG_DIRECTORY64's first DWORD), so no
/// security cookie, guard or SEH data is claimed.
__attribute__((used, aligned(16))) static const DWORD load_config_full[0x100 / 4] = {0x100};
__attribute__((used, aligned(16))) static const DWORD load_config_min[0x70 / 4] = {0x70};

/// The PE checksum of `n` bytes of `img` (the CheckSum field itself left
/// out): 16-bit words summed with the carries folded in, plus the length.
static DWORD pe_checksum(const BYTE *img, DWORD n, DWORD checksum_at) {
    DWORD sum = 0;
    for (DWORD i = 0; i + 1 < n; i += 2) {
        if (i == checksum_at || i == checksum_at + 2)
            continue;
        sum += (DWORD)img[i] | (DWORD)img[i + 1] << 8;
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    if (n & 1) {
        sum += img[n - 1];
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    sum = (sum & 0xFFFF) + (sum >> 16);
    return sum + n;
}

#ifndef PROBE_PDATA
static const variant variants[] = {
    {"os6-sub6", 6, 6, 0, 0, 0, T_NONE},
    {"os6-sub10", 6, 10, 0, 0, 0, T_NONE},
    {"os10-sub6", 10, 6, 0, 0, 0, T_NONE},
    {"os10-sub10", 10, 10, 0, 0, 0, T_NONE},
    {"os6-sub6-win10", 6, 6, 0, 1, 0, T_NONE},
    {"os10-sub6.2", 10, 6, 2, 0, 0, T_NONE},
    {"os10-sub6.3", 10, 6, 3, 0, 0, T_NONE},
    {"os10-sub10-gui", 10, 10, 0, 0, 1, T_NONE},
    {"os10-sub10-loadconfig", 10, 10, 0, 0, 0, T_LOADCONFIG},
    {"os10-sub10-loadconfig-min", 10, 10, 0, 0, 0, T_LOADCONFIG_MIN},
    {"os10-sub10-swaprun", 10, 10, 0, 0, 0, T_SWAPRUN},
    {"os10-sub10-linker14.16", 10, 10, 0, 0, 0, T_LINKER},
    {"os10-sub10-reserve4m", 10, 10, 0, 0, 0, T_RESERVE},
    {"os10-sub10-checksum", 10, 10, 0, 0, 0, T_CHECKSUM},
};
#else
static const variant variants[] = {
    {"pdata-os6-sub6", 6, 6, 0, 0, 0, T_NONE},
    {"pdata-os10-sub10", 10, 10, 0, 0, 0, T_NONE},
    {"pdata-os10-sub10-gui", 10, 10, 0, 0, 1, T_NONE},
    {"pdata-os10-sub10-loadconfig", 10, 10, 0, 0, 0, T_LOADCONFIG},
    {"pdata-os10-sub10-loadconfig-min", 10, 10, 0, 0, 0, T_LOADCONFIG_MIN},
    {"pdata-os10-sub10-swaprun", 10, 10, 0, 0, 0, T_SWAPRUN},
    {"pdata-os10-sub10-linker14.16", 10, 10, 0, 0, 0, T_LINKER},
    {"pdata-os10-sub10-reserve4m", 10, 10, 0, 0, 0, T_RESERVE},
    {"pdata-os10-sub10-checksum", 10, 10, 0, 0, 0, T_CHECKSUM},
};
#endif

/// The copy at exe_path, with the optional header's OS and subsystem
/// versions set (the OS minor 0), and for a GUI variant the subsystem.
static int write_copy(const variant *v) {
    HANDLE f = CreateFileW(self_path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return (int)GetLastError();
    DWORD n = 0;
    BOOL ok = ReadFile(f, image, sizeof image, &n, 0);
    CloseHandle(f);
    if (!ok || n < 0x400 || n == sizeof image)
        return -1;
    DWORD pe = *(DWORD *)(image + 0x3C);
    BYTE *opt = image + pe + 24;
    *(WORD *)(opt + 40) = v->os; // MajorOperatingSystemVersion
    *(WORD *)(opt + 42) = 0;
    *(WORD *)(opt + 48) = v->sub; // MajorSubsystemVersion
    *(WORD *)(opt + 50) = v->sub_minor;
    if (v->gui)
        *(WORD *)(opt + 68) = IMAGE_SUBSYSTEM_WINDOWS_GUI; // Subsystem
    BYTE *base = (BYTE *)GetModuleHandleW(0);
    switch (v->tweak) {
    case T_LOADCONFIG: // DataDirectory[IMAGE_DIRECTORY_ENTRY_LOAD_CONFIG]
        *(DWORD *)(opt + 192) = (DWORD)((const BYTE *)load_config_full - base);
        *(DWORD *)(opt + 196) = sizeof load_config_full;
        break;
    case T_LOADCONFIG_MIN:
        *(DWORD *)(opt + 192) = (DWORD)((const BYTE *)load_config_min - base);
        *(DWORD *)(opt + 196) = sizeof load_config_min;
        break;
    case T_SWAPRUN: // FileHeader.Characteristics
        *(WORD *)(image + pe + 22) |= IMAGE_FILE_NET_RUN_FROM_SWAP;
        break;
    case T_LINKER: // MajorLinkerVersion, MinorLinkerVersion
        opt[2] = 14;
        opt[3] = 16;
        break;
    case T_RESERVE: // SizeOfStackReserve
        *(ULONGLONG *)(opt + 72) = 4 << 20;
        break;
    }
    // The checksum last, over the copy as written.
    *(DWORD *)(opt + 64) = 0;
    if (v->tweak == T_CHECKSUM)
        *(DWORD *)(opt + 64) = pe_checksum(image, n, (DWORD)(opt + 64 - image));
    f = CreateFileW(exe_path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return (int)GetLastError();
    DWORD w = 0;
    ok = WriteFile(f, image, n, &w, 0);
    CloseHandle(f);
    if (!ok || w != n)
        return (int)GetLastError();
    if (!v->manifest)
        return 0;
    HANDLE u = BeginUpdateResourceW(exe_path, FALSE);
    if (!u)
        return (int)GetLastError();
    if (!UpdateResourceW(u, MAKEINTRESOURCEW(24), MAKEINTRESOURCEW(1), 0, (void *)manifest, sizeof manifest - 1)) {
        int e = (int)GetLastError();
        EndUpdateResourceW(u, TRUE);
        return e;
    }
    return EndUpdateResourceW(u, FALSE) ? 0 : (int)GetLastError();
}

static void run_child(const variant *v) {
    WCHAR *p = wput(exe_path, dir);
    p = wput(p, L"\\v-");
    p = wput_a(p, v->name);
    wput(p, L".exe");
    variant_name = v->name;
    int r = write_copy(v);
    if (r) {
        obs_num("copy-failed", r);
        return;
    }
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        return;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    p = wput(cmd, L"\"");
    p = wput(p, exe_path);
    p = wput(p, L"\" child ");
    wput_a(p, v->name);
    STARTUPINFOW si;
    BYTE *b = (BYTE *)&si;
    for (unsigned i = 0; i < sizeof si; i++)
        b[i] = 0;
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    BOOL ok = CreateProcessW(exe_path, cmd, 0, 0, TRUE, 0, 0, dir, &si, &pi);
    DWORD e = GetLastError();
    CloseHandle(wr);
    if (!ok) {
        obs_num("start-failed", e);
        CloseHandle(rd);
        return;
    }
    DWORD got = 0;
    while (ReadFile(rd, pipe_buf, sizeof pipe_buf, &got, 0) && got)
        out_n(pipe_buf, got);
    WaitForSingleObject(pi.hProcess, 20000);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    obs_num("exit", code);
    CloseHandle(rd);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    DeleteFileW(exe_path);
}

void entry(void) {
    const WCHAR *cl = GetCommandLineW();
    for (unsigned i = 0; cl[i]; i++) {
        if (cl[i] == ' ' && cl[i + 1] == 'c' && cl[i + 2] == 'h' && cl[i + 3] == 'i' && cl[i + 4] == 'l' &&
            cl[i + 5] == 'd' && cl[i + 6] == ' ') {
            static char name[32];
            unsigned k = 0;
            for (const WCHAR *s = cl + i + 7; *s && k < sizeof name - 1; s++)
                name[k++] = (char)*s;
            variant_name = name;
            ExitProcess((UINT)child());
        }
    }
    child(); // the parent as built
    GetModuleFileNameW(0, self_path, MAX_PATH);
    WCHAR *p = dir + GetTempPathW(MAX_PATH - 40, dir);
    p = wput(p, L"mwversion-");
    wnum(p, GetCurrentProcessId());
    CreateDirectoryW(dir, 0);
    for (unsigned i = 0; i < sizeof variants / sizeof variants[0]; i++)
        run_child(&variants[i]);
    RemoveDirectoryW(dir);
    out("observe done 1\n");
    ExitProcess(0);
}
