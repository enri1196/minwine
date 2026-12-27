// level: crt
// link: setupapi hid
//
// M11, D1361: the HidP_ functions over reports that were read wrongly, and
// what hid.dll refuses; minwine only (case m11_hid_edges). MINWINE_TEST_HID
// names the case's hid.txt: a device of media keys and a joystick (D944).
//
//   check E-listed    a field that names a listed usage by its number gives that
//                     usage alone (HID 1.11, 6.2.2.5)
//   check E-high      a key code over 127 in a field of 8 bits is given
//   check E-root      HIDP_LINK_COLLECTION_ROOT finds the caps that are in no
//                     inner collection, as it does for a report's usages
//                     (inferred)
//   check E-scaled    a value of 32 bits is scaled to a range of 32 bits
//   check E-fields    of a range with more usages than fields only the usages
//                     with a field have a value (inferred)
//   check E-free      preparsed data is freed once; what is no such data is
//                     refused (inferred)
//   check E-refused   bad types, lengths, data and pointers; nothing is stored
//                     then
//   check E-threads   four threads that use one overlapped handle at once, while
//                     a read waits on it
//
// Self-checking (D49). No native run: the devices are the script's.
#include <windows.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>
#include <stdio.h>
#include <string.h>

static int ok, failures;

static void check(int cond, const char *what) {
    if (cond) {
        ok++;
    } else {
        failures++;
        printf("FAIL %s (error %lu)\n", what, GetLastError());
    }
}

static HANDLE device(DWORD index, DWORD access, DWORD flags) {
    GUID g;
    HidD_GetHidGuid(&g);
    HDEVINFO set = SetupDiGetClassDevsW(&g, NULL, NULL, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    SP_DEVICE_INTERFACE_DATA d = {sizeof d};
    union {
        SP_DEVICE_INTERFACE_DETAIL_DATA_W d;
        char raw[600];
    } detail;
    detail.d.cbSize = sizeof detail.d;
    HANDLE h = INVALID_HANDLE_VALUE;
    if (SetupDiEnumDeviceInterfaces(set, NULL, &g, index, &d) &&
        SetupDiGetDeviceInterfaceDetailW(set, &d, &detail.d, sizeof detail, NULL, NULL))
        h = CreateFileW(detail.d.DevicePath, access, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, flags, NULL);
    SetupDiDestroyDeviceInfoList(set);
    return h;
}

static PHIDP_PREPARSED_DATA data_of(HANDLE h) {
    PHIDP_PREPARSED_DATA d = NULL;
    return HidD_GetPreparsedData(h, &d) ? d : NULL;
}

// The usages on `page` that are on in `r`, as "cd b5"; or the status.
static const char *usages(PHIDP_PREPARSED_DATA d, USAGE page, USHORT link, BYTE *r, ULONG n) {
    static char text[200];
    USAGE u[32];
    ULONG count = 32;
    text[0] = 0;
    NTSTATUS s = HidP_GetUsages(HidP_Input, page, link, u, &count, d, (PCHAR)r, n);
    if (s != HIDP_STATUS_SUCCESS) {
        snprintf(text, sizeof text, "%08lx", (unsigned long)s);
        return text;
    }
    for (ULONG i = 0; i < count && i < 32; i++)
        snprintf(text + strlen(text), sizeof text - strlen(text), "%s%x", i ? " " : "", u[i]);
    return text;
}

static void keys(PHIDP_PREPARSED_DATA d) {
    BYTE second[6] = {0, 2, 0, 0, 0, 0}, two[6] = {0, 1, 3, 0, 0, 0}, none[6] = {0, 4, 0, 0, 0, 0};
    check(!strcmp(usages(d, 12, 0, second, 6), "b5"), "E-listed the second usage");
    check(!strcmp(usages(d, 12, 0, two, 6), "cd b6"), "E-listed the first and the third");
    check(!strcmp(usages(d, 12, 0, none, 6), ""), "E-listed no such number");
    USAGE_AND_PAGE up[8];
    ULONG n = 8;
    BYTE mixed[6] = {0, 3, 0, 4, 0, 1};
    check(HidP_GetUsagesEx(HidP_Input, 0, up, &n, d, (PCHAR)mixed, 6) == HIDP_STATUS_SUCCESS && n == 3 &&
              up[0].Usage == 0xB6 && up[0].UsagePage == 12 && up[1].Usage == 4 && up[1].UsagePage == 7 &&
              up[2].Usage == 1 && up[2].UsagePage == 9,
          "E-listed every page");

    BYTE high[6] = {0, 0, 0, 0x7F, 0x80, 0}, highest[6] = {0, 0, 0, 0xFF, 0xE8, 0};
    check(!strcmp(usages(d, 7, 0, high, 6), "7f 80"), "E-high 7f and 80");
    check(!strcmp(usages(d, 7, 0, highest, 6), "ff e8"), "E-high ff and e8");

    HIDP_BUTTON_CAPS c[8];
    USHORT count = 8;
    check(HidP_GetButtonCaps(HidP_Input, c, &count, d) == HIDP_STATUS_SUCCESS && count == 5, "E-root all five");
    count = 8;
    check(HidP_GetSpecificButtonCaps(HidP_Input, 0, 1, 0, c, &count, d) == HIDP_STATUS_SUCCESS && count == 1 &&
              c[0].UsagePage == 9,
          "E-root the inner collection's");
    count = 8;
    check(HidP_GetSpecificButtonCaps(HidP_Input, 0, HIDP_LINK_COLLECTION_ROOT, 0, c, &count, d) == HIDP_STATUS_SUCCESS &&
              count == 4 && c[0].UsagePage == 12 && c[3].UsagePage == 7,
          "E-root the root's");
    BYTE on[6] = {0, 0, 0, 0, 0, 0x81};
    check(!strcmp(usages(d, 9, 1, on, 6), "1 8"), "E-root the inner collection's buttons");
    char want[16];
    snprintf(want, sizeof want, "%08lx", (unsigned long)HIDP_STATUS_USAGE_NOT_FOUND);
    check(!strcmp(usages(d, 9, HIDP_LINK_COLLECTION_ROOT, on, 6), want), "E-root no buttons in the root");
}

static LONG scaled(PHIDP_PREPARSED_DATA d, LONG x) {
    BYTE r[8] = {0};
    LONG v = 0x5555;
    memcpy(r + 1, &x, 4);
    return HidP_GetScaledUsageValue(HidP_Input, 1, 0, 0x30, &v, d, (PCHAR)r, 8) == HIDP_STATUS_SUCCESS ? v : 0x7777;
}

static void axes(PHIDP_PREPARSED_DATA d) {
    static const LONG values[] = {(LONG)0x80000000, -1, 0, 1, 0x40000000, 0x7FFFFFFF};
    for (int i = 0; i < 6; i++) {
        char what[60];
        snprintf(what, sizeof what, "E-scaled %ld gives %ld", values[i], scaled(d, values[i]));
        check(scaled(d, values[i]) == values[i], what);
    }
    BYTE r[8] = {0, 0, 0, 0, 0, 0x11, 0x22, 0x33};
    ULONG v = 0;
    PCHAR p = (PCHAR)r;
    check(HidP_GetUsageValue(HidP_Input, 1, 0, 0x31, &v, d, p, 8) == HIDP_STATUS_SUCCESS && v == 0x11, "E-fields 31");
    check(HidP_GetUsageValue(HidP_Input, 1, 0, 0x32, &v, d, p, 8) == HIDP_STATUS_SUCCESS && v == 0x22, "E-fields 32");
    check(HidP_GetUsageValue(HidP_Input, 1, 0, 0x39, &v, d, p, 8) == HIDP_STATUS_SUCCESS && v == 0x33, "E-fields 39");
    v = 7;
    check(HidP_GetUsageValue(HidP_Input, 1, 0, 0x33, &v, d, p, 8) == HIDP_STATUS_USAGE_NOT_FOUND && v == 7,
          "E-fields 33 has none");
    check(HidP_GetUsageValue(HidP_Input, 1, 0, 0x36, &v, d, p, 8) == HIDP_STATUS_USAGE_NOT_FOUND && v == 7,
          "E-fields 36 has none");
}

static void refused(HANDLE h, PHIDP_PREPARSED_DATA d) {
    BYTE junk[256] = "not such data", r[6] = {0};
    PHIDP_PREPARSED_DATA bad = (PHIDP_PREPARSED_DATA)junk;
    HIDP_CAPS caps;
    HIDP_BUTTON_CAPS c[8];
    USHORT count = 8;
    ULONG n = 9, v = 7;
    USAGE u[8];
    PCHAR p = (PCHAR)r;
    check(HidP_GetCaps(NULL, &caps) == HIDP_STATUS_INVALID_PREPARSED_DATA, "E-refused no data");
    check(HidP_GetCaps(bad, &caps) == HIDP_STATUS_INVALID_PREPARSED_DATA, "E-refused other data");
    check(HidP_GetButtonCaps((HIDP_REPORT_TYPE)3, c, &count, d) == HIDP_STATUS_INVALID_REPORT_TYPE && count == 8,
          "E-refused caps of type 3");
    count = 2;
    check(HidP_GetButtonCaps(HidP_Input, c, &count, d) == HIDP_STATUS_BUFFER_TOO_SMALL && count == 2,
          "E-refused room for two caps");
    count = 8;
    check(HidP_GetButtonCaps(HidP_Feature, c, &count, d) == HIDP_STATUS_USAGE_NOT_FOUND && count == 0,
          "E-refused no feature caps");
    check(HidP_GetUsages((HIDP_REPORT_TYPE)3, 9, 0, u, &n, d, p, 6) == HIDP_STATUS_INVALID_REPORT_TYPE && n == 9,
          "E-refused usages of type 3");
    check(HidP_GetUsages(HidP_Output, 9, 0, u, &n, d, p, 6) == HIDP_STATUS_REPORT_DOES_NOT_EXIST && n == 9,
          "E-refused no output report");
    check(HidP_GetUsages(HidP_Input, 9, 0, u, &n, d, p, 5) == HIDP_STATUS_INVALID_REPORT_LENGTH && n == 9,
          "E-refused a short report");
    check(HidP_GetUsages(HidP_Input, 9, 0, u, &n, d, NULL, 6) == HIDP_STATUS_INVALID_REPORT_LENGTH, "E-refused no report");
    check(HidP_GetUsageValue(HidP_Input, 9, 0, 1, &v, d, p, 6) == HIDP_STATUS_USAGE_NOT_FOUND && v == 7,
          "E-refused a button's value");
    check(HidP_MaxUsageListLength(HidP_Input, 9, bad) == 0 && HidP_MaxUsageListLength((HIDP_REPORT_TYPE)3, 9, d) == 0,
          "E-refused no list length");
    SetLastError(0);
    check(!HidD_GetAttributes(h, NULL) && GetLastError() == ERROR_INVALID_PARAMETER, "E-refused no attributes");
    SetLastError(0);
    check(!HidD_GetPreparsedData(h, NULL) && GetLastError() == ERROR_INVALID_PARAMETER, "E-refused no place for data");
    SetLastError(0);
    check(!HidD_GetProductString(h, NULL, 20) && GetLastError() == ERROR_INVALID_PARAMETER, "E-refused no string");
    SetLastError(0);
    check(!HidD_GetAttributes(NULL, (PHIDD_ATTRIBUTES)r) && GetLastError() == ERROR_INVALID_HANDLE, "E-refused no handle");
    WCHAR s[5] = L"....";
    check(HidD_GetProductString(h, s, 8) && !wcsncmp(s, L"Edge", 4) && s[4] == 0, "E-refused a string is cut");
}

static void freed(HANDLE h) {
    BYTE junk[256] = "not such data";
    check(!HidD_FreePreparsedData(NULL), "E-free nothing");
    check(!HidD_FreePreparsedData((PHIDP_PREPARSED_DATA)junk), "E-free other data");
    int again = 0;
    for (int i = 0; i < 50; i++) {
        PHIDP_PREPARSED_DATA d = data_of(h);
        if (!d || !HidD_FreePreparsedData(d)) again += 100;
        again += HidD_FreePreparsedData(d) != 0;
    }
    if (again) printf("  freed again %d of 50 times\n", again);
    check(!again, "E-free once");
    check(HeapValidate(GetProcessHeap(), 0, NULL), "E-free the heap is whole");
}

static HANDLE shared;
static LONG wrong;

static DWORD WINAPI user(void *a) {
    (void)a;
    for (int i = 0; i < 300; i++) {
        HIDD_ATTRIBUTES at = {0};
        WCHAR s[32] = {0};
        HIDP_CAPS c = {0};
        PHIDP_PREPARSED_DATA d = data_of(shared);
        int good = HidD_GetAttributes(shared, &at) && at.VendorID == 0x1209 && at.ProductID == 2 &&
                   HidD_GetProductString(shared, s, sizeof s) && !lstrcmpW(s, L"Edge Axes") && d &&
                   HidP_GetCaps(d, &c) == HIDP_STATUS_SUCCESS && c.InputReportByteLength == 8 && HidD_FreePreparsedData(d);
        if (!good) InterlockedIncrement(&wrong);
    }
    return 0;
}

static void threads(void) {
    shared = device(1, GENERIC_READ, FILE_FLAG_OVERLAPPED);
    OVERLAPPED o = {0};
    BYTE r[8];
    DWORD got;
    HANDLE t[4];
    o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    check(!ReadFile(shared, r, sizeof r, NULL, &o) && GetLastError() == ERROR_IO_PENDING, "E-threads a read waits");
    for (int i = 0; i < 4; i++) t[i] = CreateThread(NULL, 0, user, NULL, 0, NULL);
    WaitForMultipleObjects(4, t, TRUE, INFINITE);
    for (int i = 0; i < 4; i++) CloseHandle(t[i]);
    if (wrong) printf("  %ld wrong of 1200\n", wrong);
    check(!wrong, "E-threads every answer");
    check(WaitForSingleObject(o.hEvent, 0) == WAIT_TIMEOUT, "E-threads the read still waits");
    CancelIoEx(shared, &o);
    check(!GetOverlappedResult(shared, &o, &got, TRUE) && GetLastError() == ERROR_OPERATION_ABORTED, "E-threads cancelled");
    CloseHandle(o.hEvent);
    CloseHandle(shared);
}

int main(void) {
    HANDLE k = device(0, 0, 0), a = device(1, 0, 0);
    PHIDP_PREPARSED_DATA kd = data_of(k), ad = data_of(a);
    check(kd && ad, "E the two devices");
    if (kd && ad) {
        keys(kd);
        axes(ad);
        refused(k, kd);
        threads();
        HidD_FreePreparsedData(kd);
        HidD_FreePreparsedData(ad);
        freed(k);
    }
    CloseHandle(k);
    CloseHandle(a);
    printf("m11 hid edges: %d ok, %d failures\n", ok, failures);
    return failures;
}
