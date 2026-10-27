// level: kernel32-only
// link: namespace_dll
// cflags: -ffreestanding -fno-builtin
// D97: namespace, loader names, cwd, sharing and persistent file checks.
// The harness supplies disposable host fixtures; never prints host paths.
#include "k32.h"
__declspec(dllimport) int namespace_value(void);
static char image[1024], path[1024], other[1024], value[1024];
static int failed;
static void expect(const char *label, int yes) {
    check(label, yes);
    if (!yes) failed = 1;
}
static int equal(const char *a, const char *b) {
    while (*a && *a == *b) { a++; b++; }
    return *a == *b;
}
static int wide_equal(const char *a, const WCHAR *b, unsigned n) {
    unsigned i = 0;
    for (; a[i] && i < n; i++) if ((unsigned char)a[i] != b[i]) return 0;
    return !a[i] && i == n;
}
static int read_host(const char *name) {
    HANDLE h = CreateFileA(name, GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0);
    DWORD n = 0;
    char b[4];
    int ok = h != INVALID_HANDLE_VALUE && ReadFile(h, b, 4, &n, 0) && n == 4 && b[0] == 'h' && b[3] == 't';
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    return ok;
}
void entry(void) {
    DWORD n = GetModuleFileNameA(0, image, sizeof image);
    expect("absolute image name", n > 3 && image[1] == ':' && image[2] == '\\');
    char *peb;
    __asm__ volatile("movq %%gs:0x60, %0" : "=r"(peb));
    char *params = *(char **)(peb + 0x20);
    expect("PEB image matches module", wide_equal(image, *(WCHAR **)(params + 0x68), *(unsigned short *)(params + 0x60) / 2));
    // The exe is the first entry in InLoadOrderModuleList.
    char *ldr = *(char **)(peb + 0x18);
    char *exe = *(char **)(ldr + 0x10);
    // Wine can place ntdll first, so locate our base explicitly.
    char *head = ldr + 0x10;
    for (int i = 0; exe != head && i < 128; i++, exe = *(char **)exe)
        if (*(void **)(exe + 0x30) == GetModuleHandleA(0)) break;
    expect("LDR image matches module", exe != head && wide_equal(image, *(WCHAR **)(exe + 0x50), *(unsigned short *)(exe + 0x48) / 2));
    const char *cl = GetCommandLineA();
    if (*cl == '"') cl++;
    unsigned i = 0;
    while (image[i] && image[i] == cl[i]) i++;
    expect("command line names image", !image[i] && (!cl[i] || cl[i] == '"' || cl[i] == ' '));
    GetCurrentDirectoryA(sizeof path, path);
    expect("cwd handle and path usable", GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES);
    GetFullPathNameA("relative.txt", sizeof other, other, 0);
    unsigned len = 0;
    while (path[len]) len++;
    expect("relative DOS path uses cwd", len > 2 && other[0] == path[0] && other[len] == '\\');
    expect("application DLL selected", namespace_value() == 97);
    HMODULE dll = LoadLibraryA("namespace_dll.dll");
    GetModuleFileNameA(dll, other, sizeof other);
    for (i = 0; image[i]; i++) if (image[i] == '\\') len = i + 1;
    int same_dir = 1;
    for (i = 0; i < len; i++) if (image[i] != other[i]) same_dir = 0;
    expect("DLL full name uses app directory", dll != 0 && same_dir);
    FreeLibrary(dll);
    GetModuleFileNameA(GetModuleHandleA("ntdll.dll"), other, sizeof other);
    expect("system DLL full name", lstrcmpiA(other, "C:\\Windows\\System32\\ntdll.dll") == 0);
    GetEnvironmentVariableA("MW_NAMESPACE_HOST", path, sizeof path);
    expect("Z host file", path[0] == 'Z' && read_host(path));
    expect("logical drives include C and Z", (GetLogicalDrives() & ((1u << 2) | (1u << 25))) == ((1u << 2) | (1u << 25)));
    char drives[16];
    WCHAR wide_drives[16];
    expect("drive string sizes", GetLogicalDriveStringsA(0, 0) >= 9 && GetLogicalDriveStringsW(0, 0) >= 9);
    DWORD dn = GetLogicalDriveStringsA(sizeof drives, drives);
    DWORD wn = GetLogicalDriveStringsW(16, wide_drives);
    int has_z = 0, wide_z = 0;
    for (DWORD j = 0; j + 3 < dn && j + 3 < sizeof drives; j++) if (drives[j] == 'Z' && drives[j + 1] == ':') has_z = 1;
    for (DWORD j = 0; j + 3 < wn && j + 3 < 16; j++) if (wide_drives[j] == 'Z' && wide_drives[j + 1] == ':') wide_z = 1;
    expect("drive strings include Z", dn < sizeof drives && wn < 16 && has_z && wide_z);
    expect("Z drive type", GetDriveTypeA("Z:\\") == DRIVE_FIXED && GetDriveTypeW(L"Z:\\") == DRIVE_FIXED);
    expect("Z volume paths", GetVolumePathNameA("Z:\\", other, sizeof other) && equal(other, "Z:\\") && GetVolumePathNameW(L"Z:\\", wide_drives, 16) && wide_drives[0] == 'Z');
    ULARGE_INTEGER available, total, free_bytes;
    expect("Z volume can be queried", GetDiskFreeSpaceExA("Z:\\", &available, &total, &free_bytes) && total.QuadPart > 0);
    HANDLE zh = CreateFileA(path, GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0);
    DWORD fn = GetFinalPathNameByHandleA(zh, other, sizeof other, 0);
    expect("Z final DOS path", fn > 4 && other[0] == '\\' && other[2] == '?' && equal(other + 4, path));
    WCHAR final_wide[1024];
    expect("Z final wide path", GetFinalPathNameByHandleW(zh, final_wide, 1024, 0) == fn && final_wide[4] == 'Z' && GetFinalPathNameByHandleW(zh, 0, 0, 0) == fn + 1);
    DWORD relative_len = GetFinalPathNameByHandleA(zh, other, sizeof other, VOLUME_NAME_NONE);
    expect("Z final path without volume", relative_len >= 8 && other[0] == '\\' && lstrcmpiA(other + lstrlenA(other) - 8, "Host.txt") == 0);
    CloseHandle(zh);
    expect("symlink outside prefix", read_host("C:\\namespace-link\\HOST.TXT"));
    HANDLE h = CreateFileA("C:\\namespace-link\\Host.txt", GENERIC_READ, 0, 0, OPEN_EXISTING, 0, 0);
    HANDLE alias = CreateFileA(path, GENERIC_WRITE, 7, 0, OPEN_EXISTING, 0, 0);
    expect("sharing follows Z and symlink aliases", h != INVALID_HANDLE_VALUE && alias == INVALID_HANDLE_VALUE && GetLastError() == ERROR_SHARING_VIOLATION);
    if (alias != INVALID_HANDLE_VALUE) CloseHandle(alias);
    CloseHandle(h);
    HANDLE f = CreateFileA("C:\\ProgramData\\namespace-persist.bin", GENERIC_READ | GENERIC_WRITE, 7, 0, OPEN_ALWAYS, 0, 0);
    DWORD got = 0;
    char b = 0;
    ReadFile(f, &b, 1, &got, 0);
    DWORD stage = GetEnvironmentVariableA("MW_NAMESPACE_STAGE", value, sizeof value);
    expect("persistent state", !stage || value[0] != '2' || (got == 1 && b == 'P'));
    SetFilePointer(f, 0, 0, FILE_BEGIN);
    DWORD written = 0;
    expect("C drive write", f != INVALID_HANDLE_VALUE && WriteFile(f, "P", 1, &written, 0) && written == 1);
    CloseHandle(f);
    if (GetEnvironmentVariableA("MW_EXPECT_USER", value, sizeof value)) {
        GetEnvironmentVariableA("MW_EXPECT_IMAGE", value, sizeof value);
        expect("translated image path", equal(image, value));
        GetEnvironmentVariableA("MW_EXPECT_CWD", value, sizeof value);
        GetCurrentDirectoryA(sizeof other, other);
        expect("default cwd is application directory", equal(other, value));
        GetEnvironmentVariableA("MW_EXPECT_USER", value, sizeof value);
        GetEnvironmentVariableA("USERNAME", other, sizeof other);
        expect("prefix username", equal(other, value));
        GetEnvironmentVariableA("USERPROFILE", other, sizeof other);
        expect("prefix profile", equal(other, "C:\\Users\\fixture"));
        GetEnvironmentVariableA("TEMP", other, sizeof other);
        if (!GetEnvironmentVariableA("MW_EXPECT_TEMP", value, sizeof value)) {
            const char *def = "C:\\Users\\fixture\\AppData\\Local\\Temp";
            unsigned j = 0;
            do { value[j] = def[j]; } while (def[j++]);
        }
        expect("prefix temp", equal(other, value) && GetFileAttributesA(other) != INVALID_FILE_ATTRIBUTES);
        expect("host environment stays host only", !GetEnvironmentVariableA("DISPLAY", other, sizeof other) && !GetEnvironmentVariableA("WAYLAND_DISPLAY", other, sizeof other));
    }
    ExitProcess(failed);
}
