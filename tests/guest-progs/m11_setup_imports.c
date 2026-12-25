// level: crt
// link: setupapi cfgmgr32 shlwapi advapi32
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 (D1230): small functions the games' copy protection and the setups of
// their redistributables import: setupapi's SetupDiGetDeviceInterfaceDetailA,
// CM_Get_Device_IDA and CM_Get_Parent, shlwapi's PathRemoveBlanksA/W, and
// advapi32's InitiateSystemShutdown*. m11_wow64_setup_imports builds it for
// x86.
//
// Self-checking (D49, oracle = no): the A forms against the W forms over the
// monitors there are, the rest against Learn. NOT for a native run: a Windows
// that lets it would shut down.

#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <setupapi.h>
#include <cfgmgr32.h>
#include <shlwapi.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

// GUID_DEVINTERFACE_MONITOR.
static const GUID monitors = {0xe6f07b5f, 0xee97, 0x4a90, {0xb0, 0x76, 0x33, 0xf5, 0x7b, 0xf4, 0xea, 0xa7}};

static int same_text(const char *a, const WCHAR *w) {
    while (*w && (unsigned char)*a == *w)
        a++, w++;
    return !*a && !*w;
}

static void devices(void) {
    HDEVINFO set = SetupDiGetClassDevsA(&monitors, NULL, NULL, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    SP_DEVICE_INTERFACE_DATA i = {sizeof i};
    DEVINST root = 0;
    int n = 0, sizes = 1, paths = 1, ids = 1, shorter = 1, parents = 1;

    check("the root", CM_Locate_DevNodeW(&root, NULL, 0) == CR_SUCCESS);
    for (; SetupDiEnumDeviceInterfaces(set, NULL, &monitors, n, &i); n++) {
        union {
            SP_DEVICE_INTERFACE_DETAIL_DATA_A a;
            SP_DEVICE_INTERFACE_DETAIL_DATA_W w;
            BYTE room[1024];
        } a, w;
        SP_DEVINFO_DATA d = {sizeof d};
        DWORD need_a = 0, need_w = 0;
        char id_a[200];
        WCHAR id_w[200];
        DEVINST parent = 0;
        size_t len;

        SetLastError(0);
        sizes &= !SetupDiGetDeviceInterfaceDetailA(set, &i, NULL, 0, &need_a, NULL) &&
                 GetLastError() == ERROR_INSUFFICIENT_BUFFER;
        SetupDiGetDeviceInterfaceDetailW(set, &i, NULL, 0, &need_w, NULL);
        sizes &= need_a > 4 && need_w - 4 == 2 * (need_a - 4);
        memset(a.room, 0xCC, sizeof a);
        a.a.cbSize = sizeof a.a;
        w.w.cbSize = sizeof w.w;
        paths &= SetupDiGetDeviceInterfaceDetailA(set, &i, &a.a, need_a, NULL, &d) &&
                 SetupDiGetDeviceInterfaceDetailW(set, &i, &w.w, need_w, NULL, NULL) &&
                 same_text(a.a.DevicePath, w.w.DevicePath) && a.room[need_a] == 0xCC;
        a.a.cbSize = sizeof a.a + 1;
        sizes &= !SetupDiGetDeviceInterfaceDetailA(set, &i, &a.a, need_a, NULL, NULL) &&
                 GetLastError() == ERROR_INVALID_USER_BUFFER;
        ids &= CM_Get_Device_IDA(d.DevInst, id_a, 200, 0) == CR_SUCCESS &&
               CM_Get_Device_IDW(d.DevInst, id_w, 200, 0) == CR_SUCCESS && same_text(id_a, id_w);
        len = strlen(id_a);
        shorter &= CM_Get_Device_IDA(d.DevInst, id_a, (ULONG)len - 1, 0) == CR_BUFFER_SMALL;
        parents &= CM_Get_Parent(&parent, d.DevInst, 0) == CR_SUCCESS && parent != d.DevInst && parent != 0 &&
                   CM_Get_Device_IDA(parent, id_a, 200, 0) == CR_SUCCESS;
    }
    printf("monitors: %s\n", n ? "some" : "none");
    check("SetupDiGetDeviceInterfaceDetailA, sizes", sizes);
    check("SetupDiGetDeviceInterfaceDetailA, paths", paths);
    check("CM_Get_Device_IDA", ids);
    check("CM_Get_Device_IDA, a short buffer", shorter);
    check("CM_Get_Parent", parents);
    check("CM_Get_Parent of the root", CM_Get_Parent(&(DEVINST){0}, root, 0) == CR_NO_SUCH_DEVNODE);
    check("CM_Get_Parent to NULL", CM_Get_Parent(NULL, root, 0) == CR_INVALID_POINTER);
    SetLastError(0);
    check("no such interface", !SetupDiGetDeviceInterfaceDetailA(INVALID_HANDLE_VALUE, &i, NULL, 0, NULL, NULL) &&
                                   GetLastError() == ERROR_INVALID_HANDLE);
    SetupDiDestroyDeviceInfoList(set);
}

static void blanks(void) {
    WCHAR w[] = L"   C:\\a dir   ", all[] = L"   ";
    char a[] = "  \tx y ";

    PathRemoveBlanksW(w);
    PathRemoveBlanksW(all);
    PathRemoveBlanksA(a);
    check("PathRemoveBlanksW", !lstrcmpW(w, L"C:\\a dir") && !all[0]);
    check("PathRemoveBlanksA", !strcmp(a, "\tx y"));
}

static void shutdown_refused(void) {
    char message[] = "none";
    WCHAR message_w[] = L"none";
    int ok = 1;

    SetLastError(0);
    ok &= !InitiateSystemShutdownA(NULL, message, 600, FALSE, FALSE) && GetLastError() == ERROR_ACCESS_DENIED;
    SetLastError(0);
    ok &= !InitiateSystemShutdownW(NULL, message_w, 600, FALSE, FALSE) && GetLastError() == ERROR_ACCESS_DENIED;
    SetLastError(0);
    ok &= !InitiateSystemShutdownExA(NULL, message, 600, FALSE, FALSE, 0) && GetLastError() == ERROR_ACCESS_DENIED;
    SetLastError(0);
    ok &= !InitiateSystemShutdownExW(NULL, message_w, 600, FALSE, FALSE, 0) && GetLastError() == ERROR_ACCESS_DENIED;
    check("InitiateSystemShutdown", ok);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    devices();
    blanks();
    shutdown_refused();
    return fails;
}
