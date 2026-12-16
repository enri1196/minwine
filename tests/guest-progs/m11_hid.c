// level: crt
// link: setupapi hid
//
// M11, D940 to D944: HID collections, minwine only (case m11_hid_scripted).
// With MINWINE_TEST_HID naming the case's hid.txt, the NT layer lists the
// script's three devices instead of the host's hidraw nodes (D944): a USB
// game pad with one collection, a USB keyboard whose second collection is
// vendor-defined (interface 2), and a Bluetooth joystick without report IDs.
// MINWINE_TEST_GAMEPADS attaches an SDL virtual pad with the game pad's
// vendor and product, its XInput twin (D943).
//
//   check H-guid      HidD_GetHidGuid is GUID_DEVINTERFACE_HID (doc)
//   check H-list      setupapi lists the four collections as HID interfaces,
//                     as HIDClass devices and among all classes; device
//                     paths, instance ids (SetupDiGetDeviceInstanceIdW and
//                     CM_Get_Device_IDW), descriptions, hardware ids, class,
//                     class GUID, manufacturer; no compatible ids (the
//                     forms are inferred from published device listings,
//                     D942; the instance hash is masked)
//   check H-open      the game pad opened by its path, in another case too:
//                     attributes, strings, input buffer counts
//   check H-caps      its preparsed data: HidP_GetCaps, the button and value
//                     caps, the link collection nodes
//   check H-read      ReadFile gives one input report, the HidP_ functions
//                     read its buttons and values (scaled to the physical
//                     range); a buffer shorter than the report is refused
//   check H-report    feature reports got and set, an output report written
//                     with WriteFile and HidD_SetOutputReport
//   check H-cancel    an overlapped read with no report waits; CancelIoEx
//                     ends it with ERROR_OPERATION_ABORTED
//   check H-system    the keyboard collection refuses a read open
//                     (ERROR_ACCESS_DENIED) but opens with access 0
//   check H-bt        the Bluetooth collection's path, and its reports
//                     without IDs read with a 0 first byte
//   check H-twin      the XInput pad reads disconnected while the game pad's
//                     collection is open for reading (not while open with
//                     access 0) and returns after the handle closes (D943)
//   check H-file      a file's handle keeps D778's ERROR_INVALID_PARAMETER
//   check H-child     a child process (this program with "child") lists the
//                     same four collections: its NT layer has the HID
//                     backend too, as a game started by the steam.exe
//                     helper needs
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. Statuses Learn does not document are minwine's
// (D942, inferred). No native run: the devices are the script's.
#include <windows.h>
#include <setupapi.h>
#include <cfgmgr32.h>
#include <hidsdi.h>
#include <hidpi.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static int failures;

static void fail(const char *what) {
    printf("FAIL %s (error %lu)\n", what, GetLastError());
    failures++;
}

#define CHECK(cond, what)                                                                          \
    do {                                                                                           \
        if (!(cond)) fail(what);                                                                   \
    } while (0)

static const GUID hid_interface = {0x4D1E55B2, 0xF16F, 0x11CF, {0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30}};
static const GUID hid_class = {0x745a17a0, 0x74d3, 0x11d0, {0xb6, 0xfe, 0x00, 0xa0, 0xc9, 0x0f, 0x57, 0xda}};

/// `s` with the 8 hex digits after the first "#7&", "#9&", "\7&" or "\9&"
/// replaced by HASH, as UTF-8 into `out`.
static void masked(const wchar_t *s, char *out, size_t n) {
    size_t o = 0;
    int done = 0;
    for (size_t i = 0; s[i] && o + 5 < n; i++) {
        out[o++] = (char)s[i];
        if (!done && (s[i] == L'#' || s[i] == L'\\') && (s[i + 1] == L'7' || s[i + 1] == L'9') && s[i + 2] == L'&') {
            out[o++] = (char)s[i + 1];
            out[o++] = '&';
            memcpy(out + o, "HASH", 4);
            o += 4;
            i += 2 + 8;
            done = 1;
        }
    }
    out[o] = 0;
}

static const char *paths[4] = {
    "\\\\?\\hid#vid_054c&pid_0ce6#7&HASH&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    "\\\\?\\hid#vid_046d&pid_c52b&mi_02&col01#7&HASH&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    "\\\\?\\hid#vid_046d&pid_c52b&mi_02&col02#7&HASH&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}",
    "\\\\?\\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&05c4#9&HASH&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}",
};
static const char *instances[4] = {
    "HID\\VID_054C&PID_0CE6\\7&HASH&0&0000",
    "HID\\VID_046D&PID_C52B&MI_02&COL01\\7&HASH&0&0000",
    "HID\\VID_046D&PID_C52B&MI_02&COL02\\7&HASH&0&0001",
    "HID\\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002054C_PID&05C4\\9&HASH&0&0000",
};
static const char *descriptions[4] = {
    "HID-compliant game controller",
    "HID Keyboard Device",
    "HID-compliant vendor-defined device",
    "HID-compliant game controller",
};
/// The hardware ids, ';'-joined.
static const char *hardware[4] = {
    "HID\\VID_054C&PID_0CE6&REV_0100;HID\\VID_054C&PID_0CE6;HID\\VID_054C&UP:0001_U:0005;"
    "HID_DEVICE_SYSTEM_GAME;HID_DEVICE_UP:0001_U:0005;HID_DEVICE",
    "HID\\VID_046D&PID_C52B&REV_1201&MI_02&Col01;HID\\VID_046D&PID_C52B&MI_02&Col01;"
    "HID\\VID_046D&UP:0001_U:0006;HID_DEVICE_SYSTEM_KEYBOARD;HID_DEVICE_UP:0001_U:0006;HID_DEVICE",
    "HID\\VID_046D&PID_C52B&REV_1201&MI_02&Col02;HID\\VID_046D&PID_C52B&MI_02&Col02;"
    "HID\\VID_046D&UP:FF00_U:0001;HID_DEVICE_UP:FF00_U:0001;HID_DEVICE",
    "HID\\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002054C_PID&05C4&REV_0100;"
    "HID\\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002054C_PID&05C4;HID\\VID_054C&UP:0001_U:0004;"
    "HID_DEVICE_SYSTEM_GAME;HID_DEVICE_UP:0001_U:0004;HID_DEVICE",
};

static wchar_t found_paths[4][200];

static void property(HDEVINFO set, SP_DEVINFO_DATA *dev, DWORD prop, char *out, size_t n, DWORD *type) {
    wchar_t buf[600];
    DWORD need = 0;
    out[0] = 0;
    *type = 0;
    if (!SetupDiGetDeviceRegistryPropertyW(set, dev, prop, type, (BYTE *)buf, sizeof buf, &need)) {
        snprintf(out, n, "error %lu", GetLastError());
        return;
    }
    // A MULTI_SZ joined with ';'.
    size_t o = 0;
    for (size_t i = 0; i < need / 2 && o + 1 < n; i++) {
        if (buf[i] == 0) {
            if (i + 1 >= need / 2 || buf[i + 1] == 0) break;
            out[o++] = ';';
        } else {
            out[o++] = (char)buf[i];
        }
    }
    out[o] = 0;
}

static void check_list(void) {
    HDEVINFO set = SetupDiGetClassDevsW(&hid_interface, NULL, NULL, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    CHECK(set != INVALID_HANDLE_VALUE, "H-list interface set");
    int count = 0;
    for (DWORD i = 0;; i++) {
        SP_DEVICE_INTERFACE_DATA ifd = {sizeof ifd};
        if (!SetupDiEnumDeviceInterfaces(set, NULL, &hid_interface, i, &ifd)) {
            CHECK(GetLastError() == ERROR_NO_MORE_ITEMS, "H-list end ERROR_NO_MORE_ITEMS");
            break;
        }
        CHECK(IsEqualGUID(&ifd.InterfaceClassGuid, &hid_interface) && ifd.Flags == SPINT_ACTIVE, "H-list interface data");
        DWORD need = 0;
        CHECK(!SetupDiGetDeviceInterfaceDetailW(set, &ifd, NULL, 0, &need, NULL) &&
                  GetLastError() == ERROR_INSUFFICIENT_BUFFER && need > 8,
              "H-list detail size");
        union {
            SP_DEVICE_INTERFACE_DETAIL_DATA_W d;
            char raw[600];
        } detail;
        detail.d.cbSize = sizeof detail.d;
        SP_DEVINFO_DATA dev = {sizeof dev};
        if (!SetupDiGetDeviceInterfaceDetailW(set, &ifd, &detail.d, sizeof detail, NULL, &dev)) {
            fail("H-list detail");
            continue;
        }
        char text[700];
        masked(detail.d.DevicePath, text, sizeof text);
        printf("path %lu %s\n", i, text);
        if (i < 4) {
            wcsncpy(found_paths[i], detail.d.DevicePath, 199);
            CHECK(strcmp(text, paths[i]) == 0, "H-list path");
        }
        CHECK(IsEqualGUID(&dev.ClassGuid, &hid_class), "H-list device class GUID");
        wchar_t id[200];
        CHECK(SetupDiGetDeviceInstanceIdW(set, &dev, id, 200, NULL), "H-list instance id");
        masked(id, text, sizeof text);
        printf("instance %lu %s\n", i, text);
        if (i < 4) CHECK(strcmp(text, instances[i]) == 0, "H-list instance id form");
        wchar_t cm[200];
        CHECK(CM_Get_Device_IDW(dev.DevInst, cm, 200, 0) == CR_SUCCESS && wcscmp(cm, id) == 0, "H-list CM_Get_Device_IDW");
        DWORD type;
        property(set, &dev, SPDRP_DEVICEDESC, text, sizeof text, &type);
        printf("description %lu %s\n", i, text);
        if (i < 4) CHECK(type == REG_SZ && strcmp(text, descriptions[i]) == 0, "H-list description");
        property(set, &dev, SPDRP_HARDWAREID, text, sizeof text, &type);
        printf("hardware %lu %s\n", i, text);
        if (i < 4) CHECK(type == REG_MULTI_SZ && strcmp(text, hardware[i]) == 0, "H-list hardware ids");
        property(set, &dev, SPDRP_CLASS, text, sizeof text, &type);
        CHECK(strcmp(text, "HIDClass") == 0, "H-list class");
        property(set, &dev, SPDRP_CLASSGUID, text, sizeof text, &type);
        CHECK(strcmp(text, "{745a17a0-74d3-11d0-b6fe-00a0c90f57da}") == 0, "H-list class GUID");
        property(set, &dev, SPDRP_MFG, text, sizeof text, &type);
        CHECK(strcmp(text, "(Standard system devices)") == 0, "H-list manufacturer");
        property(set, &dev, SPDRP_COMPATIBLEIDS, text, sizeof text, &type);
        CHECK(strcmp(text, "error 13") == 0, "H-list no compatible ids (ERROR_INVALID_DATA)");
        count++;
    }
    printf("interfaces %d\n", count);
    CHECK(count == 4, "H-list four interfaces");
    SetupDiDestroyDeviceInfoList(set);

    // The HIDClass setup class, and all classes (the monitors first).
    set = SetupDiGetClassDevsW(&hid_class, NULL, NULL, DIGCF_PRESENT);
    int n = 0;
    SP_DEVINFO_DATA dev = {sizeof dev};
    while (SetupDiEnumDeviceInfo(set, n, &dev)) n++;
    printf("class-devices %d\n", n);
    CHECK(n == 4, "H-list HIDClass devices");
    SetupDiDestroyDeviceInfoList(set);
    set = SetupDiGetClassDevsW(NULL, NULL, NULL, DIGCF_PRESENT | DIGCF_ALLCLASSES);
    int hids = 0;
    for (DWORD i = 0; SetupDiEnumDeviceInfo(set, i, &dev); i++) {
        if (IsEqualGUID(&dev.ClassGuid, &hid_class)) hids++;
    }
    printf("all-classes-hid %d\n", hids);
    CHECK(hids == 4, "H-list all classes hold the HID devices");
    SetupDiDestroyDeviceInfoList(set);
}

static HANDLE open_path(const wchar_t *p, DWORD access, DWORD flags) {
    return CreateFileW(p, access, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, flags, NULL);
}

static int wide_is(const wchar_t *w, const char *s) {
    for (; *s; s++, w++)
        if (*w != (wchar_t)*s) return 0;
    return *w == 0;
}

static void check_pad(void) {
    // Upper case: names compare without case (D942, inferred).
    wchar_t upper[200];
    wcscpy(upper, found_paths[0]);
    for (wchar_t *c = upper; *c; c++)
        if (*c >= L'a' && *c <= L'z') *c -= 32;
    HANDLE h = open_path(upper, GENERIC_READ | GENERIC_WRITE, 0);
    CHECK(h != INVALID_HANDLE_VALUE, "H-open upper-case path");
    if (h == INVALID_HANDLE_VALUE) return;
    HIDD_ATTRIBUTES a = {0};
    CHECK(HidD_GetAttributes(h, &a) && a.Size == sizeof a && a.VendorID == 0x054C && a.ProductID == 0x0CE6 &&
              a.VersionNumber == 0x0100,
          "H-open attributes");
    wchar_t s[64];
    CHECK(HidD_GetManufacturerString(h, s, sizeof s) && wide_is(s, "Scripted Maker"), "H-open manufacturer");
    CHECK(HidD_GetProductString(h, s, sizeof s) && wide_is(s, "Scripted Pad"), "H-open product");
    CHECK(HidD_GetSerialNumberString(h, s, sizeof s) && wide_is(s, "AB12"), "H-open serial");
    CHECK(HidD_GetIndexedString(h, 7, s, sizeof s) && wide_is(s, "Seven"), "H-open indexed string");
    CHECK(!HidD_GetIndexedString(h, 9, s, sizeof s), "H-open missing indexed string");
    ULONG nb = 0;
    CHECK(HidD_GetNumInputBuffers(h, &nb) && nb == 32, "H-open input buffers default 32");
    CHECK(!HidD_SetNumInputBuffers(h, 1) && GetLastError() == ERROR_INVALID_PARAMETER, "H-open 1 buffer refused");
    CHECK(HidD_SetNumInputBuffers(h, 64) && HidD_GetNumInputBuffers(h, &nb) && nb == 64, "H-open 64 buffers");

    PHIDP_PREPARSED_DATA pp = NULL;
    CHECK(HidD_GetPreparsedData(h, &pp) && pp, "H-caps preparsed data");
    if (!pp) {
        CloseHandle(h);
        return;
    }
    HIDP_CAPS caps;
    CHECK(HidP_GetCaps(pp, &caps) == HIDP_STATUS_SUCCESS, "H-caps HidP_GetCaps");
    printf("caps page %04x usage %04x lengths %u %u %u nodes %u input %u/%u output %u/%u feature %u/%u\n",
           caps.UsagePage, caps.Usage, caps.InputReportByteLength, caps.OutputReportByteLength,
           caps.FeatureReportByteLength, caps.NumberLinkCollectionNodes, caps.NumberInputButtonCaps,
           caps.NumberInputValueCaps, caps.NumberOutputButtonCaps, caps.NumberOutputValueCaps,
           caps.NumberFeatureButtonCaps, caps.NumberFeatureValueCaps);
    CHECK(caps.UsagePage == 1 && caps.Usage == 5 && caps.InputReportByteLength == 4 &&
              caps.OutputReportByteLength == 4 && caps.FeatureReportByteLength == 5 &&
              caps.NumberLinkCollectionNodes == 1 && caps.NumberInputButtonCaps == 1 &&
              caps.NumberInputValueCaps == 2 && caps.NumberOutputValueCaps == 1 && caps.NumberFeatureValueCaps == 1,
          "H-caps numbers");
    HIDP_BUTTON_CAPS bc[2];
    USHORT n = 2;
    CHECK(HidP_GetButtonCaps(HidP_Input, bc, &n, pp) == HIDP_STATUS_SUCCESS && n == 1 && bc[0].UsagePage == 9 &&
              bc[0].IsRange && bc[0].Range.UsageMin == 1 && bc[0].Range.UsageMax == 8 && bc[0].ReportID == 1,
          "H-caps button caps");
    HIDP_VALUE_CAPS vc[4];
    n = 4;
    CHECK(HidP_GetValueCaps(HidP_Input, vc, &n, pp) == HIDP_STATUS_SUCCESS && n == 2, "H-caps value caps");
    if (n == 2) {
        printf("value-cap usage %04x bits %u logical %ld %ld physical %ld %ld\n", vc[0].NotRange.Usage, vc[0].BitSize,
               vc[0].LogicalMin, vc[0].LogicalMax, vc[0].PhysicalMin, vc[0].PhysicalMax);
        CHECK(vc[0].NotRange.Usage == 0x30 && vc[1].NotRange.Usage == 0x31 && vc[0].BitSize == 8 &&
                  vc[0].LogicalMax == 255 && vc[0].PhysicalMin == -128 && vc[0].PhysicalMax == 127,
              "H-caps value cap fields");
    }
    n = 1;
    CHECK(HidP_GetSpecificValueCaps(HidP_Input, 1, 0, 0x31, vc, &n, pp) == HIDP_STATUS_SUCCESS && n == 1 &&
              vc[0].NotRange.Usage == 0x31,
          "H-caps specific value cap");
    n = 4;
    CHECK(HidP_GetSpecificValueCaps(HidP_Input, 1, 0, 0x32, vc, &n, pp) == HIDP_STATUS_USAGE_NOT_FOUND,
          "H-caps missing value cap");
    HIDP_LINK_COLLECTION_NODE node[2];
    ULONG nn = 0;
    CHECK(HidP_GetLinkCollectionNodes(node, &nn, pp) == HIDP_STATUS_BUFFER_TOO_SMALL && nn == 1, "H-caps nodes size");
    nn = 2;
    CHECK(HidP_GetLinkCollectionNodes(node, &nn, pp) == HIDP_STATUS_SUCCESS && nn == 1 && node[0].LinkUsagePage == 1 &&
              node[0].LinkUsage == 5,
          "H-caps nodes");
    CHECK(HidP_MaxUsageListLength(HidP_Input, 9, pp) == 8, "H-caps max usage list length");

    // Reads: the script's two input reports.
    BYTE r[8];
    DWORD got = 0;
    CHECK(!ReadFile(h, r, 3, &got, NULL) && GetLastError() == ERROR_INVALID_USER_BUFFER, "H-read short buffer refused");
    CHECK(ReadFile(h, r, sizeof r, &got, NULL) && got == 4 && r[0] == 1 && r[1] == 0x10 && r[2] == 0x20 && r[3] == 5,
          "H-read first report");
    USAGE u[8];
    ULONG un = 8;
    CHECK(HidP_GetUsages(HidP_Input, 9, 0, u, &un, pp, (PCHAR)r, 4) == HIDP_STATUS_SUCCESS && un == 2 && u[0] == 1 &&
              u[1] == 3,
          "H-read buttons 1 and 3");
    un = 1;
    CHECK(HidP_GetUsages(HidP_Input, 9, 0, u, &un, pp, (PCHAR)r, 4) == HIDP_STATUS_BUFFER_TOO_SMALL && un == 2,
          "H-read usage list too small");
    ULONG v = 0;
    CHECK(HidP_GetUsageValue(HidP_Input, 1, 0, 0x30, &v, pp, (PCHAR)r, 4) == HIDP_STATUS_SUCCESS && v == 0x10,
          "H-read X");
    LONG sv = 0;
    CHECK(HidP_GetScaledUsageValue(HidP_Input, 1, 0, 0x31, &sv, pp, (PCHAR)r, 4) == HIDP_STATUS_SUCCESS && sv == -96,
          "H-read scaled Y");
    CHECK(HidP_GetUsageValue(HidP_Input, 1, 0, 0x30, &v, pp, (PCHAR)r, 3) == HIDP_STATUS_INVALID_REPORT_LENGTH,
          "H-read report length checked");
    CHECK(HidP_GetCaps((PHIDP_PREPARSED_DATA)r, &caps) == HIDP_STATUS_INVALID_PREPARSED_DATA, "H-caps bad data");
    CHECK(ReadFile(h, r, sizeof r, &got, NULL) && got == 4 && r[1] == 0x30, "H-read second report");
    un = 8;
    CHECK(HidP_GetUsages(HidP_Input, 9, 0, u, &un, pp, (PCHAR)r, 4) == HIDP_STATUS_SUCCESS && un == 0,
          "H-read no buttons");

    // Feature and output reports.
    BYTE f[5] = {3};
    CHECK(HidD_GetFeature(h, f, 5) && f[1] == 0x0a && f[4] == 0x0d, "H-report get feature");
    BYTE nf[5] = {3, 1, 2, 3, 4};
    CHECK(HidD_SetFeature(h, nf, 5), "H-report set feature");
    memset(f, 0, sizeof f);
    f[0] = 3;
    CHECK(HidD_GetFeature(h, f, 5) && f[1] == 1 && f[4] == 4, "H-report feature kept");
    f[0] = 9;
    CHECK(!HidD_GetFeature(h, f, 5), "H-report unknown feature refused");
    printf("unknown-feature error %lu\n", GetLastError());
    BYTE o[4] = {2, 0xaa, 0xbb, 0xcc};
    DWORD wrote = 0;
    CHECK(WriteFile(h, o, 4, &wrote, NULL) && wrote == 4, "H-report WriteFile output");
    CHECK(HidD_SetOutputReport(h, o, 4), "H-report HidD_SetOutputReport");
    CHECK(HidD_FreePreparsedData(pp), "H-caps free preparsed data");
    CloseHandle(h);

    // An overlapped read waits for a report; CancelIoEx ends it.
    h = open_path(found_paths[0], GENERIC_READ, FILE_FLAG_OVERLAPPED);
    CHECK(h != INVALID_HANDLE_VALUE, "H-cancel overlapped open");
    OVERLAPPED ov = {0};
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 2; i++) {
        ResetEvent(ov.hEvent);
        BOOL ok = ReadFile(h, r, sizeof r, NULL, &ov);
        CHECK(ok || GetLastError() == ERROR_IO_PENDING, "H-cancel queued reports read");
        CHECK(GetOverlappedResult(h, &ov, &got, TRUE) && got == 4, "H-cancel queued report");
    }
    ResetEvent(ov.hEvent);
    CHECK(!ReadFile(h, r, sizeof r, NULL, &ov) && GetLastError() == ERROR_IO_PENDING, "H-cancel read pending");
    CHECK(WaitForSingleObject(ov.hEvent, 100) == WAIT_TIMEOUT, "H-cancel read waits");
    CHECK(CancelIoEx(h, &ov), "H-cancel CancelIoEx");
    CHECK(!GetOverlappedResult(h, &ov, &got, TRUE) && GetLastError() == ERROR_OPERATION_ABORTED,
          "H-cancel ERROR_OPERATION_ABORTED");
    CloseHandle(ov.hEvent);
    CloseHandle(h);
}

static void check_system_and_bt(void) {
    HANDLE h = open_path(found_paths[1], GENERIC_READ, 0);
    CHECK(h == INVALID_HANDLE_VALUE && GetLastError() == ERROR_ACCESS_DENIED, "H-system keyboard read open refused");
    h = open_path(found_paths[1], 0, 0);
    CHECK(h != INVALID_HANDLE_VALUE, "H-system keyboard access-0 open");
    HIDD_ATTRIBUTES a = {sizeof a};
    CHECK(HidD_GetAttributes(h, &a) && a.VendorID == 0x046D && a.ProductID == 0xC52B && a.VersionNumber == 0x1201,
          "H-system keyboard attributes");
    CloseHandle(h);

    h = open_path(found_paths[3], GENERIC_READ, 0);
    CHECK(h != INVALID_HANDLE_VALUE, "H-bt open");
    BYTE r[8];
    DWORD got = 0;
    CHECK(ReadFile(h, r, sizeof r, &got, NULL) && got == 3 && r[0] == 0 && r[1] == 0x33 && r[2] == 0x44,
          "H-bt report without ID");
    CloseHandle(h);
}

typedef DWORD(WINAPI *get_state_fn)(DWORD, void *);
typedef void(WINAPI *enable_fn)(BOOL);

static void check_twin(void) {
    HMODULE x = LoadLibraryW(L"xinput1_4.dll");
    get_state_fn get_state = x ? (get_state_fn)(void *)GetProcAddress(x, "XInputGetState") : NULL;
    enable_fn enable = x ? (enable_fn)(void *)GetProcAddress(x, "XInputEnable") : NULL;
    if (!get_state || !enable) {
        fail("H-twin xinput1_4");
        return;
    }
    BYTE state[16];
    enable(TRUE);
    DWORD e = get_state(0, state);
    printf("twin before %lu\n", e);
    CHECK(e == ERROR_SUCCESS, "H-twin pad connected");
    HANDLE z = open_path(found_paths[0], 0, 0);
    CHECK(get_state(0, state) == ERROR_SUCCESS, "H-twin access-0 open keeps the pad");
    HANDLE h = open_path(found_paths[0], GENERIC_READ, 0);
    HANDLE h2 = open_path(found_paths[0], GENERIC_READ, 0);
    e = get_state(0, state);
    printf("twin open %lu\n", e);
    CHECK(e == ERROR_DEVICE_NOT_CONNECTED, "H-twin hidden while open for reading");
    CloseHandle(h);
    CHECK(get_state(0, state) == ERROR_DEVICE_NOT_CONNECTED, "H-twin hidden until the last reader closes");
    CloseHandle(h2);
    e = get_state(0, state);
    printf("twin closed %lu\n", e);
    CHECK(e == ERROR_SUCCESS, "H-twin returned");
    CloseHandle(z);
}

static void check_file(void) {
    wchar_t dir[MAX_PATH], name[MAX_PATH];
    GetTempPathW(MAX_PATH, dir);
    GetTempFileNameW(dir, L"hid", 0, name);
    HANDLE f = CreateFileW(name, GENERIC_READ, 0, NULL, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    HIDD_ATTRIBUTES a = {sizeof a};
    PHIDP_PREPARSED_DATA pp = NULL;
    CHECK(!HidD_GetAttributes(f, &a) && GetLastError() == ERROR_INVALID_PARAMETER, "H-file attributes");
    CHECK(!HidD_GetPreparsedData(f, &pp) && GetLastError() == ERROR_INVALID_PARAMETER, "H-file preparsed data");
    CloseHandle(f);
}

// The number of HID interfaces setupapi lists here.
static int interface_count(void) {
    HDEVINFO set = SetupDiGetClassDevsW(&hid_interface, NULL, NULL, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (set == INVALID_HANDLE_VALUE)
        return -1;
    SP_DEVICE_INTERFACE_DATA d = {sizeof d};
    int n = 0;
    while (SetupDiEnumDeviceInterfaces(set, NULL, &hid_interface, (DWORD)n, &d))
        n++;
    SetupDiDestroyDeviceInfoList(set);
    return n;
}

static void check_child(void) {
    wchar_t cmd[MAX_PATH + 16];
    DWORD len = GetModuleFileNameW(NULL, cmd + 1, MAX_PATH);
    CHECK(len > 0 && len < MAX_PATH, "H-child module name");
    if (len == 0 || len >= MAX_PATH)
        return;
    cmd[0] = L'"';
    wcscpy(cmd + 1 + len, L"\" child");
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    BOOL ok = CreateProcessW(NULL, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi);
    CHECK(ok, "H-child CreateProcessW");
    if (!ok)
        return;
    DWORD code = 99;
    CHECK(WaitForSingleObject(pi.hProcess, 60000) == WAIT_OBJECT_0, "H-child wait");
    GetExitCodeProcess(pi.hProcess, &code);
    printf("child lists %lu collections\n", code);
    CHECK(code == 4, "H-child count");
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "child") == 0)
        return interface_count();
    GUID g;
    HidD_GetHidGuid(&g);
    CHECK(IsEqualGUID(&g, &hid_interface), "H-guid");
    check_list();
    if (found_paths[3][0]) {
        check_pad();
        check_system_and_bt();
        check_twin();
    }
    check_file();
    check_child();
    printf("failures %d\n", failures);
    return failures;
}
