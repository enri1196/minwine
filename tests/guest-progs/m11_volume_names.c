// level: crt
//
// M11 (D882): GetVolumeNameForVolumeMountPointW and
// GetVolumePathNamesForVolumeNameW over minwine's C: and Z: volumes. Both
// are found by name in kernel32, so a missing export is a FAIL line, not a
// load failure.
//
//   vn.*   GetVolumeNameForVolumeMountPointW
//   pn.*   GetVolumePathNamesForVolumeNameW
//   rt.*   each drive GetLogicalDriveStringsW lists maps to a volume GUID
//          path that maps back to the drive
//
// "check" lines are Learn's rules or D882's choices; "observe" lines print
// what D882 marks inferred (Windows not observed) without failing. The
// GUID itself is minwine's (D882), so it is printed only as an observe line.
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

typedef BOOL(WINAPI *VolumeName)(LPCWSTR, LPWSTR, DWORD);
typedef BOOL(WINAPI *PathNames)(LPCWSTR, LPWCH, DWORD, PDWORD);

static VolumeName volume_name;
static PathNames path_names;

// Learn's form: \\?\Volume{8-4-4-4-12}\ (49 units).
static int guid_path_form(const WCHAR *p) {
    if (wcslen(p) != 49 || wcsncmp(p, L"\\\\?\\Volume{", 11) != 0 || wcscmp(p + 47, L"}\\") != 0)
        return 0;
    for (int i = 0; i < 36; i++) {
        WCHAR c = p[11 + i];
        int dash = i == 8 || i == 13 || i == 18 || i == 23;
        if (dash ? c != L'-' : !iswxdigit(c))
            return 0;
    }
    return 1;
}

static void observe_volume_name(const char *what, const WCHAR *mount, DWORD size) {
    WCHAR buf[64];
    SetLastError(0xdeadbeef);
    BOOL ok = volume_name(mount, mount ? buf : NULL, size);
    printf("observe %s ret=%d error=%lu\n", what, ok, ok ? 0 : GetLastError());
}

static void observe_path_names(const char *what, const WCHAR *name) {
    WCHAR buf[64];
    DWORD n = 77;
    SetLastError(0xdeadbeef);
    BOOL ok = path_names(name, buf, 64, &n);
    printf("observe %s ret=%d error=%lu n=%lu\n", what, ok, ok ? 0 : GetLastError(), n);
}

static void volume_names(WCHAR *c_guid, WCHAR *z_guid) {
    WCHAR buf[64], again[64];
    check(volume_name(L"C:\\", c_guid, 50) && guid_path_form(c_guid), "vn.c-root");
    printf("observe vn.c-guid %ls\n", c_guid);
    check(volume_name(L"C:\\", again, 50) && wcscmp(again, c_guid) == 0, "vn.c-stable");
    check(volume_name(L"c:\\", buf, 50) && wcscmp(buf, c_guid) == 0, "vn.c-lowercase");
    check(volume_name(L"\\\\?\\C:\\", buf, 64) && wcscmp(buf, c_guid) == 0, "vn.c-extended");
    // Learn: a volume GUID path is itself a volume mount point.
    check(volume_name(c_guid, buf, 50) && wcscmp(buf, c_guid) == 0, "vn.guid-self");
    check(volume_name(L"Z:\\", z_guid, 50) && guid_path_form(z_guid), "vn.z-root");
    check(wcscmp(c_guid, z_guid) != 0, "vn.c-z-distinct");

    observe_volume_name("vn.no-backslash", L"C:", 50);
    observe_volume_name("vn.size-49", L"C:\\", 49);
    observe_volume_name("vn.folder", L"C:\\Windows\\", 50);
    observe_volume_name("vn.unmapped-drive", L"Q:\\", 50);
    observe_volume_name("vn.null", NULL, 50);
}

static void volume_paths(const WCHAR *c_guid, const WCHAR *z_guid) {
    WCHAR buf[64];
    DWORD n = 0;
    memset(buf, 0xAA, sizeof buf);
    check(path_names(c_guid, buf, 64, &n) && memcmp(buf, L"C:\\\0", 5 * sizeof(WCHAR)) == 0, "pn.c-list");
    // Learn: on success, the WCHARs copied, both NULs included.
    check(n == 5, "pn.c-copied");
    check(path_names(z_guid, buf, 64, &n) && memcmp(buf, L"Z:\\\0", 5 * sizeof(WCHAR)) == 0 && n == 5, "pn.z-list");

    // Learn: a short buffer fails with ERROR_MORE_DATA and the size needed.
    n = 0;
    SetLastError(0);
    check(!path_names(c_guid, NULL, 0, &n) && GetLastError() == ERROR_MORE_DATA && n == 5, "pn.more-data-empty");
    n = 0;
    memset(buf, 0xAA, sizeof buf);
    SetLastError(0);
    check(!path_names(c_guid, buf, 4, &n) && GetLastError() == ERROR_MORE_DATA && n == 5, "pn.more-data-4");
    printf("observe pn.short-4-kept %s\n", memcmp(buf, L"C:\\", 4 * sizeof(WCHAR)) == 0 ? "path" : "other");

    observe_path_names("pn.unknown-guid", L"\\\\?\\Volume{00000000-0000-0000-0000-000000000000}\\");
    observe_path_names("pn.drive-root", L"C:\\");
    WCHAR cut[64];
    wcscpy(cut, c_guid);
    cut[wcslen(cut) - 1] = 0;
    observe_path_names("pn.no-backslash", cut);
    observe_path_names("pn.null", NULL);
}

static void round_trips(void) {
    WCHAR drives[64], guid[64], list[64];
    DWORD len = GetLogicalDriveStringsW(64, drives);
    check(len > 0 && len < 64, "rt.drives");
    for (WCHAR *d = drives; *d; d += wcslen(d) + 1) {
        DWORD n = 0;
        char what[32];
        snprintf(what, sizeof what, "rt.%c", (char)d[0]);
        check(volume_name(d, guid, 50) && path_names(guid, list, 64, &n) && wcscmp(list, d) == 0 &&
                  list[wcslen(list) + 1] == 0,
              what);
    }
}

int main(void) {
    HMODULE k32 = GetModuleHandleA("kernel32.dll");
    volume_name = (VolumeName)(void *)GetProcAddress(k32, "GetVolumeNameForVolumeMountPointW");
    path_names = (PathNames)(void *)GetProcAddress(k32, "GetVolumePathNamesForVolumeNameW");
    check(volume_name != NULL, "export.GetVolumeNameForVolumeMountPointW");
    check(path_names != NULL, "export.GetVolumePathNamesForVolumeNameW");
    if (volume_name && path_names) {
        WCHAR c_guid[64] = {0}, z_guid[64] = {0};
        volume_names(c_guid, z_guid);
        volume_paths(c_guid, z_guid);
        round_trips();
    }
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
