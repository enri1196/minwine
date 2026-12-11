// level: kernel32-only
// link: setupapi
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D800): the setupapi calls God of War Ragnarok makes to list monitor
// devices (GUID_DEVINTERFACE_MONITOR, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
// through the ANSI SetupDiGetClassDevsA), over minwine's empty device tree
// (D764): no host hardware ids reach the guest.
//
//   check class-devs-a   SetupDiGetClassDevsA gives a set
//   check enum-info      SetupDiEnumDeviceInfo(0) is FALSE, ERROR_NO_MORE_ITEMS
//   check enum-info-size a wrong cbSize is ERROR_INVALID_USER_BUFFER (inferred)
//   check property-a/w   SetupDiGetDeviceRegistryPropertyA/W: FALSE,
//                        ERROR_INVALID_PARAMETER (no device; inferred)
//   check instance-id    SetupDiGetDeviceInstanceIdW: the same
//   check bad-handle     another handle is ERROR_INVALID_HANDLE (inferred)
//   check destroy        SetupDiDestroyDeviceInfoList frees the set
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. Run under minwine only (oracle = no): a native machine
// has monitors.

#include "k32.h"
#include <setupapi.h>

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static const GUID MONITOR = {0xe6f07b5f, 0xee97, 0x4a90, {0xb0, 0x76, 0x33, 0xf5, 0x7b, 0xf4, 0xea, 0xa7}};
static const GUID MONITOR_INTERFACE = {0xe6327cad, 0xdcec, 0x4949, {0xae, 0x8a, 0x99, 0x1e, 0x97, 0x6a, 0x79, 0xd2}};
static SP_DEVINFO_DATA info;
static BYTE buffer[256];
static WCHAR id[256];

void entry(void) {
    HDEVINFO set = SetupDiGetClassDevsA(&MONITOR_INTERFACE, 0, 0, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    verify("class-devs-a", set != INVALID_HANDLE_VALUE);
    if (set == INVALID_HANDLE_VALUE)
        ExitProcess(failures);
    info.cbSize = sizeof info;
    SetLastError(0);
    verify("enum-info", !SetupDiEnumDeviceInfo(set, 0, &info) && GetLastError() == ERROR_NO_MORE_ITEMS);
    info.cbSize = 4;
    SetLastError(0);
    verify("enum-info-size", !SetupDiEnumDeviceInfo(set, 0, &info) && GetLastError() == ERROR_INVALID_USER_BUFFER);
    info.cbSize = sizeof info;
    info.ClassGuid = MONITOR;
    DWORD type = 0, need = 0;
    SetLastError(0);
    verify("property-a", !SetupDiGetDeviceRegistryPropertyA(set, &info, SPDRP_HARDWAREID, &type, buffer, sizeof buffer,
                                                            &need) &&
                             GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    verify("property-w", !SetupDiGetDeviceRegistryPropertyW(set, &info, SPDRP_FRIENDLYNAME, &type, buffer,
                                                            sizeof buffer, &need) &&
                             GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    verify("instance-id", !SetupDiGetDeviceInstanceIdW(set, &info, id, 256, &need) &&
                              GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    verify("bad-handle", !SetupDiEnumDeviceInfo((HDEVINFO)(ULONG_PTR)0x1234, 0, &info) &&
                             GetLastError() == ERROR_INVALID_HANDLE);
    verify("destroy", SetupDiDestroyDeviceInfoList(set));
    SetLastError(0);
    verify("destroyed", !SetupDiEnumDeviceInfo(set, 0, &info) && GetLastError() == ERROR_INVALID_HANDLE);
    ExitProcess(failures);
}
