// level: crt
// link: ntdll
//
// M11, D1277: ntdll's times, time zone and questions about the system, the
// session and the caller, checked by the program itself: Wine lacks most of
// them (D49). The declarations are phnt's; the rules are Learn's
// (TIME_ZONE_INFORMATION, GetProductInfo, RtlConvertDeviceFamilyInfoToString,
// RtlRaiseCustomSystemEventTrigger) and phnt's comments. The checks marked
// "inferred" are minwine's.

#include "m11_b_p04.h"
#include <ntstatus.h>

typedef struct {
    SHORT Year, Month, Day, Hour, Minute, Second, Milliseconds, Weekday;
} FIELDS;

NTP(RtlTimeToElapsedTimeFields, LARGE_INTEGER *, FIELDS *);
NTP(RtlTimeFieldsToTime, const FIELDS *, LARGE_INTEGER *);
static BOOLEAN(NTAPI *RtlCutoverTimeToSystemTime)(const FIELDS *, LARGE_INTEGER *, LARGE_INTEGER *, BOOLEAN);
static ULONGLONG(NTAPI *RtlGetSystemTimeAndBias)(LARGE_INTEGER *, LARGE_INTEGER *, LARGE_INTEGER *);
NTP(RtlGetMultiTimePrecise, ULONGLONG *, ULONG, ULONG *);
static BOOLEAN(NTAPI *RtlQueryUnbiasedInterruptTime)(ULONGLONG *);
NTP(RtlQueryTimeZoneInformation, TIME_ZONE_INFORMATION *);
NTP(RtlQueryDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION *);
NTP(RtlSetTimeZoneInformation, TIME_ZONE_INFORMATION *);
NTP(RtlSetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION *);
NTP(RtlGetSuiteMask, void);
static BOOLEAN(NTAPI *RtlIsMultiSessionSku)(void);
static BOOLEAN(NTAPI *RtlIsMultiUsersInSessionSku)(void);
NTP(RtlQueryElevationFlags, ULONG *);
NTP(RtlGetDeviceFamilyInfoEnum, ULONGLONG *, DWORD *, DWORD *);
NTP(RtlConvertDeviceFamilyInfoToString, DWORD *, DWORD *, WCHAR *, WCHAR *);
NTP(RtlRaiseCustomSystemEventTrigger, void *);
NTP(RtlGetActiveConsoleId, void);
NTP(RtlGetCurrentServiceSessionId, void);
static LONGLONG(NTAPI *RtlGetConsoleSessionForegroundProcessId)(void);
NTP(RtlGetSessionProperties, ULONG, ULONG *);
static BOOLEAN(NTAPI *RtlIsCurrentProcess)(HANDLE);
static BOOLEAN(NTAPI *RtlIsCurrentThread)(HANDLE);
NTP(RtlEncodeRemotePointer, HANDLE, void *, void **);
NTP(RtlDecodeRemotePointer, HANDLE, void *, void **);
static BOOLEAN(NTAPI *RtlValidProcessProtection)(UCHAR);
NTP(RtlSetProxiedProcessId, ULONG);
static void *(NTAPI *RtlSetThreadSubProcessTag)(void *);
static LONG(__cdecl *RtlSetProcessIsCritical)(BOOLEAN, BOOLEAN *, BOOLEAN);
static LONG(__cdecl *RtlSetThreadIsCritical)(BOOLEAN, BOOLEAN *, BOOLEAN);
NTP(RtlCheckPortableOperatingSystem, BOOLEAN *);
NTP(RtlSetPortableOperatingSystem, BOOLEAN);

static LARGE_INTEGER at(SHORT year, SHORT month, SHORT day, SHORT hour) {
    FIELDS f = {year, month, day, hour};
    LARGE_INTEGER t;
    RtlTimeFieldsToTime(&f, &t);
    return t;
}

static void times(void) {
    FIELDS f = {1, 1, 1, 1, 1, 1, 1, 5};
    LARGE_INTEGER t = {.QuadPart = (((25LL * 60 + 1) * 60 + 2) * 1000 + 3) * 10000};
    RtlTimeToElapsedTimeFields(&t, &f);
    CHECK(f.Year == 0 && f.Month == 0 && f.Day == 1 && f.Hour == 1 && f.Minute == 1 && f.Second == 2 &&
          f.Milliseconds == 3);
    // Minus a second, as run r1 has it: the milliseconds are 32 bits without
    // a sign.
    t.QuadPart = -10000000;
    RtlTimeToElapsedTimeFields(&t, &f);
    CHECK(f.Day == 0 && f.Hour == 1193 && f.Minute == 2 && f.Second == 46 && f.Milliseconds == 296);
    EQUAL(f.Weekday, 5); // left as it was (Wine too)

    // The last Sunday of October 2026 is the 25th, 2027's the 31st.
    FIELDS last_sunday = {0, 10, 5, 2};
    LARGE_INTEGER now = at(2026, 12, 1, 0), out, want = at(2026, 10, 25, 2);
    CHECK(RtlCutoverTimeToSystemTime(&last_sunday, &out, &now, TRUE));
    EQUAL(out.QuadPart, want.QuadPart);
    CHECK(RtlCutoverTimeToSystemTime(&last_sunday, &out, &now, FALSE)); // inferred: the next
    want = at(2027, 10, 31, 2);
    EQUAL(out.QuadPart, want.QuadPart);
    FIELDS sixth = {0, 10, 6, 2};
    CHECK(!RtlCutoverTimeToSystemTime(&sixth, &out, &now, TRUE));

    LARGE_INTEGER bias, start, end, zero = {0};
    FILETIME file;
    ULONGLONG shared = RtlGetSystemTimeAndBias(&bias, &start, &end), counters[3] = {7, 7, 7}, interrupt, later;
    GetSystemTimeAsFileTime(&file);
    ULONGLONG then = (ULONGLONG)file.dwHighDateTime << 32 | file.dwLowDateTime;
    CHECK(shared <= then && then - shared < 600000000);
    CHECK(bias.QuadPart == zero.QuadPart && start.QuadPart == 0 && end.QuadPart == 0);
    CHECK(RtlGetSystemTimeAndBias(&bias, NULL, NULL) >= shared);
    ULONG given = 99;
    EQUAL(RtlGetMultiTimePrecise(counters, 0, &given), 0);
    CHECK(given == 0 && counters[0] == 7 && counters[1] == 7 && counters[2] == 7);
    EQUAL(RtlGetMultiTimePrecise(counters, 0xF5, &given), 0);
    LARGE_INTEGER count;
    QueryPerformanceCounter(&count);
    CHECK(given == 5 && counters[1] == 7 && counters[0] <= (ULONGLONG)count.QuadPart && counters[2] >= shared);
    CHECK(RtlQueryUnbiasedInterruptTime(&interrupt) && RtlQueryUnbiasedInterruptTime(&later) && later >= interrupt);
    CHECK(!RtlQueryUnbiasedInterruptTime(NULL)); // inferred
}

static void zone(void) {
    TIME_ZONE_INFORMATION rtl, win;
    DYNAMIC_TIME_ZONE_INFORMATION dynamic, base;
    memset(&rtl, 0x55, sizeof rtl);
    memset(&win, 0xAA, sizeof win);
    EQUAL(RtlQueryTimeZoneInformation(&rtl), 0);
    EQUAL(GetTimeZoneInformation(&win), TIME_ZONE_ID_UNKNOWN);
    CHECK(!memcmp(&rtl, &win, sizeof rtl));
    CHECK(rtl.Bias == 0 && rtl.StandardDate.wMonth == 0 && rtl.StandardName[0]);
    memset(&dynamic, 0x55, sizeof dynamic);
    memset(&base, 0xAA, sizeof base);
    EQUAL(RtlQueryDynamicTimeZoneInformation(&dynamic), 0);
    GetDynamicTimeZoneInformation(&base);
    CHECK(!memcmp(&dynamic, &base, sizeof base) && !lstrcmpW(dynamic.TimeZoneKeyName, L"UTC"));
    EQUAL(RtlSetTimeZoneInformation(&rtl), (ULONG)STATUS_PRIVILEGE_NOT_HELD);
    EQUAL(RtlSetDynamicTimeZoneInformation(&dynamic), (ULONG)STATUS_PRIVILEGE_NOT_HELD);
}

static void edition(void) {
    ULONG type = 5, win = 6, flags = ~0u;
    CHECK(RtlGetProductInfo(10, 0, 0, 0, &type) && GetProductInfo(10, 0, 0, 0, &win) && type == win && type);
    CHECK(!RtlGetProductInfo(5, 2, 0, 0, &type) && type == PRODUCT_UNDEFINED);
    CHECK(!RtlGetProductInfo(10, 0, 0, 0, NULL));
    CHECK(RtlGetSuiteMask() & VER_SUITE_SINGLEUSERTS); // a client (D604)
    CHECK(RtlIsMultiSessionSku() == TRUE && RtlIsMultiUsersInSessionSku() == FALSE);
    EQUAL(RtlQueryElevationFlags(&flags), 0);
    EQUAL(flags, 0); // no elevation, virtualization or installer detection (D604)

    ULONGLONG version = 0;
    DWORD family = 0, form = 9, family_size = 0, form_size = 0;
    RtlGetDeviceFamilyInfoEnum(&version, &family, &form);
    CHECK(family == 3 && form == 0);
    EQUAL(version >> 48, 10); // the packing is inferred
    RtlGetDeviceFamilyInfoEnum(NULL, NULL, NULL);
    WCHAR family_name[32] = L"-", form_name[32] = L"-";
    EQUAL(RtlConvertDeviceFamilyInfoToString(&family_size, &form_size, NULL, NULL), (ULONG)STATUS_BUFFER_TOO_SMALL);
    EQUAL(family_size, sizeof L"Windows.Desktop");
    form_size--;
    EQUAL(RtlConvertDeviceFamilyInfoToString(&family_size, &form_size, family_name, form_name),
          (ULONG)STATUS_BUFFER_TOO_SMALL);
    CHECK(family_name[0] == '-' && form_name[0] == '-');
    EQUAL(RtlConvertDeviceFamilyInfoToString(&family_size, &form_size, family_name, form_name), 0);
    CHECK(!lstrcmpW(family_name, L"Windows.Desktop") && form_size == 2 * (lstrlenW(form_name) + 1u));

    ULONG trigger[2] = {sizeof trigger, 0};
    EQUAL(RtlRaiseCustomSystemEventTrigger(trigger), (ULONG)STATUS_INSTANCE_NOT_AVAILABLE);
    EQUAL(RtlRaiseCustomSystemEventTrigger(NULL), (ULONG)STATUS_INVALID_PARAMETER); // inferred

    BOOLEAN portable = 9;
    EQUAL(RtlCheckPortableOperatingSystem(&portable), 0);
    EQUAL(portable, FALSE);
    EQUAL(RtlSetPortableOperatingSystem(TRUE), 0);
    EQUAL(RtlCheckPortableOperatingSystem(&portable), 0);
    EQUAL(portable, TRUE);
    EQUAL(RtlSetPortableOperatingSystem(FALSE), 0);
    EQUAL(RtlCheckPortableOperatingSystem(&portable), 0);
    EQUAL(portable, FALSE);
}

static void session(void) {
    DWORD own = 99;
    ULONG current = 9;
    ProcessIdToSessionId(GetCurrentProcessId(), &own);
    EQUAL(RtlGetActiveConsoleId(), own);
    EQUAL(RtlGetActiveConsoleId(), WTSGetActiveConsoleSessionId());
    EQUAL(RtlGetCurrentServiceSessionId(), 0);
    EQUAL(RtlGetConsoleSessionForegroundProcessId(), 0); // none is known
    EQUAL(RtlGetSessionProperties(own, &current), 0);
    EQUAL(current, 1);
    EQUAL(RtlGetSessionProperties(own + 1, &current), 0);
    EQUAL(current, 0);
}

static DWORD WINAPI tags(void *out) {
    *(ULONG *)out = RtlSetProxiedProcessId(8);
    return RtlSetThreadSubProcessTag(NULL) != NULL;
}

static void own(void) {
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    HANDLE thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentThreadId());
    CHECK(RtlIsCurrentProcess(GetCurrentProcess()) && RtlIsCurrentProcess(process));
    CHECK(!RtlIsCurrentProcess(NULL) && !RtlIsCurrentProcess(thread));
    CHECK(RtlIsCurrentThread(GetCurrentThread()) && RtlIsCurrentThread(thread));
    CHECK(!RtlIsCurrentThread(NULL) && !RtlIsCurrentThread(process));

    void *encoded = NULL, *decoded = NULL, *pointer = (void *)&failures;
    EQUAL(RtlEncodeRemotePointer(process, pointer, &encoded), S_OK);
    CHECK(encoded == EncodePointer(pointer));
    EQUAL(RtlDecodeRemotePointer(GetCurrentProcess(), encoded, &decoded), S_OK);
    CHECK(decoded == pointer);
    CHECK(FAILED(RtlEncodeRemotePointer(NULL, pointer, &encoded)));

    ULONG valid = 0;
    for (int b = 0; b < 256; b++)
        valid += RtlValidProcessProtection(b) != 0;
    CHECK(valid == 12 && RtlValidProcessProtection(0x61) && !RtlValidProcessProtection(1)); // phnt's list

    // Each thread keeps its own.
    ULONG before = 9;
    EQUAL(RtlSetProxiedProcessId(40), 0);
    EQUAL(RtlSetProxiedProcessId(44), 40);
    CHECK(RtlSetThreadSubProcessTag(&before) == NULL);
    HANDLE other = CreateThread(NULL, 0, tags, &before, 0, NULL);
    WaitForSingleObject(other, INFINITE);
    DWORD code = 9;
    GetExitCodeThread(other, &code);
    CHECK(before == 0 && code == 0);
    EQUAL(RtlSetProxiedProcessId(0), 44);
    CHECK(RtlSetThreadSubProcessTag(NULL) == &before);

    // It takes SeDebugPrivilege, which no process here has. On a machine where
    // this one has it, the end of a critical process would stop the machine:
    // what succeeded is undone at once.
    BOOLEAN old = 9;
    LONG critical_now = RtlSetProcessIsCritical(TRUE, &old, FALSE);
    if (critical_now >= 0)
        RtlSetProcessIsCritical(FALSE, NULL, FALSE);
    EQUAL((ULONG)critical_now, (ULONG)STATUS_PRIVILEGE_NOT_HELD);
    EQUAL(old, FALSE);
    critical_now = RtlSetProcessIsCritical(TRUE, NULL, TRUE);
    if (critical_now >= 0)
        RtlSetProcessIsCritical(FALSE, NULL, FALSE);
    EQUAL((ULONG)critical_now, (ULONG)STATUS_UNSUCCESSFUL); // inferred
    old = 9;
    critical_now = RtlSetThreadIsCritical(TRUE, &old, FALSE);
    if (critical_now >= 0)
        RtlSetThreadIsCritical(FALSE, NULL, FALSE);
    EQUAL((ULONG)critical_now, (ULONG)STATUS_PRIVILEGE_NOT_HELD);
    EQUAL(old, FALSE);
    BOOL critical = 9;
    BOOL(WINAPI * is_critical)(HANDLE, BOOL *) =
        (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "IsProcessCritical");
    CHECK(is_critical(GetCurrentProcess(), &critical) && !critical);
}

int main(void) {
    CHECK(IMPORT(RtlTimeToElapsedTimeFields) && IMPORT(RtlTimeFieldsToTime) && IMPORT(RtlCutoverTimeToSystemTime) &&
          IMPORT(RtlGetSystemTimeAndBias) && IMPORT(RtlGetMultiTimePrecise) &&
          IMPORT(RtlQueryUnbiasedInterruptTime) && IMPORT(RtlQueryTimeZoneInformation) &&
          IMPORT(RtlQueryDynamicTimeZoneInformation) && IMPORT(RtlSetTimeZoneInformation) &&
          IMPORT(RtlSetDynamicTimeZoneInformation) && IMPORT(RtlGetSuiteMask) &&
          IMPORT(RtlIsMultiSessionSku) && IMPORT(RtlIsMultiUsersInSessionSku) && IMPORT(RtlQueryElevationFlags) &&
          IMPORT(RtlGetDeviceFamilyInfoEnum) && IMPORT(RtlConvertDeviceFamilyInfoToString) &&
          IMPORT(RtlRaiseCustomSystemEventTrigger) && IMPORT(RtlGetActiveConsoleId) &&
          IMPORT(RtlGetCurrentServiceSessionId) && IMPORT(RtlGetConsoleSessionForegroundProcessId) &&
          IMPORT(RtlGetSessionProperties) && IMPORT(RtlIsCurrentProcess) && IMPORT(RtlIsCurrentThread) &&
          IMPORT(RtlEncodeRemotePointer) && IMPORT(RtlDecodeRemotePointer) && IMPORT(RtlValidProcessProtection) &&
          IMPORT(RtlSetProxiedProcessId) && IMPORT(RtlSetThreadSubProcessTag) && IMPORT(RtlSetProcessIsCritical) &&
          IMPORT(RtlSetThreadIsCritical) && IMPORT(RtlCheckPortableOperatingSystem) &&
          IMPORT(RtlSetPortableOperatingSystem));
    if (failures)
        return checked();
    times();
    zone();
    edition();
    session();
    own();
    return checked();
}
