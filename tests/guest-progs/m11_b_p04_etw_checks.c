// level: crt
// link: ntdll
//
// M11, D1277: ntdll's event tracing calls without a session, and the thread's
// activity id, checked by the program itself: Wine's do nothing (D49). The
// rules are Learn's (EventActivityIdControl, EventWriteEx, EventWriteString,
// RegisterTraceGuidsW, GetTraceLoggerHandle, TraceMessage); the checks marked
// "inferred" are minwine's. "Run r1" is native run 51923981536 (D1400).

#include "m11_b_p04.h"
#include <evntprov.h>
#include <evntrace.h>
#include <wmistr.h>

NTP(EtwEventRegister, const GUID *, void *, void *, REGHANDLE *);
NTP(EtwEventUnregister, REGHANDLE);
NTP(EtwEventSetInformation, REGHANDLE, EVENT_INFO_CLASS, void *, ULONG);
NTP(EtwEventActivityIdControl, ULONG, GUID *);
NTP(EtwEventWriteEx, REGHANDLE, const EVENT_DESCRIPTOR *, ULONG64, ULONG, const GUID *, const GUID *, ULONG,
    EVENT_DATA_DESCRIPTOR *);
NTP(EtwEventWriteFull, REGHANDLE, const EVENT_DESCRIPTOR *, USHORT, const GUID *, const GUID *, ULONG,
    EVENT_DATA_DESCRIPTOR *);
NTP(EtwEventWriteString, REGHANDLE, UCHAR, ULONGLONG, const WCHAR *);
NTP(EtwRegisterTraceGuidsW, void *, void *, const GUID *, ULONG, TRACE_GUID_REGISTRATION *, const WCHAR *,
    const WCHAR *, TRACEHANDLE *);
NTP(EtwUnregisterTraceGuids, TRACEHANDLE);
static TRACEHANDLE(NTAPI *EtwGetTraceLoggerHandle)(void *);
NTP(EtwGetTraceEnableFlags, TRACEHANDLE);
static UCHAR(NTAPI *EtwGetTraceEnableLevel)(TRACEHANDLE);
NTP(EtwTraceMessageVa, TRACEHANDLE, ULONG, const GUID *, USHORT, va_list);
static ULONG(__cdecl *EtwTraceMessage)(TRACEHANDLE, ULONG, const GUID *, USHORT, ...);

#define SET_TRAITS (EVENT_INFO_CLASS)2 // EventProviderSetTraits, which mingw-w64 lacks
static const GUID provider = {0x04040404, 1, 1, {1}}, zero;

static ULONG va(TRACEHANDLE h, ULONG flags, ...) {
    va_list args;
    va_start(args, flags);
    ULONG s = EtwTraceMessageVa(h, flags, &provider, 1, args);
    va_end(args);
    return s;
}
static int same(const GUID *a, const GUID *b) {
    return !memcmp(a, b, sizeof *a);
}
static DWORD WINAPI other_thread(void *id) {
    return EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, id);
}

static void activities(void) {
    GUID id = provider, first, second;
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, &id), 0);
    CHECK(same(&id, &zero)); // a new thread's
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_CREATE_ID, &first), 0);
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_CREATE_ID, &second), 0);
    CHECK(!same(&first, &second) && !same(&first, &zero));
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, &id), 0);
    CHECK(same(&id, &zero));
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_SET_ID, &first), 0);
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, &id), 0);
    CHECK(same(&id, &first));
    id = second;
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_SET_ID, &id), 0);
    CHECK(same(&id, &first));
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_CREATE_SET_ID, &id), 0);
    CHECK(same(&id, &second));
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, &id), 0);
    CHECK(!same(&id, &first) && !same(&id, &second) && !same(&id, &zero));
    HANDLE thread = CreateThread(NULL, 0, other_thread, &id, 0, NULL);
    WaitForSingleObject(thread, INFINITE);
    CHECK(same(&id, &zero));
    EQUAL(EtwEventActivityIdControl(6, &id), ERROR_INVALID_PARAMETER);                          // inferred
    EQUAL(EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, NULL), ERROR_INVALID_PARAMETER); // inferred
}

static void writes(void) {
    REGHANDLE h;
    EVENT_DESCRIPTOR event = {1, 0, 0, 4, 0, 0, 1};
    EQUAL(EtwEventRegister(&provider, NULL, NULL, &h), 0);
    EQUAL(EtwEventWriteEx(h, &event, 0, 0, NULL, NULL, 0, NULL), 0);
    EQUAL(EtwEventWriteEx(h, NULL, 0, 0, NULL, NULL, 0, NULL), ERROR_INVALID_PARAMETER);
    EQUAL(EtwEventWriteFull(h, &event, 0, &provider, NULL, 0, NULL), 0);
    EQUAL(EtwEventWriteString(h, 4, 1, L"text"), 0);
    EQUAL(EtwEventWriteString(h, 4, 1, NULL), ERROR_INVALID_PARAMETER);
    // Size, name and NUL, and in the last one a trait: 5 bytes of type 1, the
    // provider's group, which has to be a GUID. Run r1 refuses the byte too
    // much, run 52106714478 the group (D1416).
    BYTE traits[4] = {4}, plain[4] = {4, 0, 'P'}, one[9] = {9, 0, 'P', 0, 5, 0, 1};
    EQUAL(EtwEventSetInformation(h, SET_TRAITS, traits, sizeof traits), 0x570); // ERROR_FILE_CORRUPT
    EQUAL(EtwEventSetInformation(h, SET_TRAITS, plain, sizeof plain), 0);
    EQUAL(EtwEventSetInformation(h, SET_TRAITS, one, sizeof one), ERROR_GEN_FAILURE);
    EQUAL(EtwEventUnregister(h), 0);
    EQUAL(EtwEventSetInformation(h, SET_TRAITS, traits, sizeof traits), ERROR_INVALID_HANDLE);
    EQUAL(EtwEventWriteEx(h, &event, 0, 0, NULL, NULL, 0, NULL), ERROR_INVALID_HANDLE);
    EQUAL(EtwEventWriteFull(h, &event, 0, NULL, NULL, 0, NULL), ERROR_INVALID_HANDLE);
    EQUAL(EtwEventWriteString(h, 4, 1, L"text"), ERROR_INVALID_HANDLE);
}

static ULONG WINAPI control(WMIDPREQUESTCODE code, void *context, ULONG *size, void *buffer) {
    (void)code;
    (void)context;
    (void)size;
    (void)buffer;
    CHECK(!"no session enables the provider");
    return 0;
}

static void classic(void) {
    TRACEHANDLE h = 0, other;
    TRACE_GUID_REGISTRATION classes[2] = {{&provider, NULL}, {&provider, NULL}};
    EVENT_DESCRIPTOR event = {0};
    EQUAL(EtwRegisterTraceGuidsW((void *)control, NULL, &provider, 2, classes, NULL, NULL, &h), 0);
    CHECK(h && classes[0].RegHandle && classes[1].RegHandle && classes[0].RegHandle != classes[1].RegHandle);
    EQUAL(EtwRegisterTraceGuidsW((void *)control, NULL, &provider, 0, NULL, NULL, NULL, &other), 0);
    CHECK(other != h);
    EQUAL(EtwRegisterTraceGuidsW(NULL, NULL, &provider, 0, NULL, NULL, NULL, &other), ERROR_INVALID_PARAMETER);
    EQUAL(EtwRegisterTraceGuidsW((void *)control, NULL, NULL, 0, NULL, NULL, NULL, &other), ERROR_INVALID_PARAMETER);
    EQUAL(EtwRegisterTraceGuidsW((void *)control, NULL, &provider, 0, NULL, NULL, NULL, NULL), ERROR_INVALID_PARAMETER);
    // Run r1: the two kinds of registration are one.
    EQUAL(EtwEventWriteEx(h, &event, 0, 0, NULL, NULL, 0, NULL), 0);
    EQUAL(EtwEventUnregister(h), 0);
    BYTE traits[4] = {4};
    EQUAL(EtwEventSetInformation(h, SET_TRAITS, traits, sizeof traits), ERROR_INVALID_HANDLE);
    EQUAL(EtwUnregisterTraceGuids(h), ERROR_INVALID_HANDLE);
    EQUAL(EtwUnregisterTraceGuids(0), ERROR_INVALID_HANDLE);
    EQUAL(EtwRegisterTraceGuidsW((void *)control, NULL, &provider, 0, NULL, NULL, NULL, &h), 0);
    EQUAL(EtwUnregisterTraceGuids(h), 0);
    EQUAL(EtwUnregisterTraceGuids(h), ERROR_INVALID_HANDLE);

    WNODE_HEADER node = {sizeof node, 0, {.HistoricalContext = 0x500040003}, {0}, {0}, 0, WNODE_FLAG_TRACED_GUID};
    EQUAL(EtwGetTraceLoggerHandle(&node), 0x500040003);
    SetLastError(0);
    EQUAL(EtwGetTraceLoggerHandle(NULL), (ULONG_PTR)-1);
    EQUAL(GetLastError(), ERROR_INVALID_PARAMETER);
    // Run r1: flags and level are the handle's own, whether or not a session
    // has it.
    SetLastError(0);
    EQUAL(EtwGetTraceEnableFlags(node.HistoricalContext), 5);
    EQUAL(EtwGetTraceEnableLevel(node.HistoricalContext), 4);
    EQUAL(GetLastError(), 0);
    EQUAL(EtwTraceMessage(0, TRACE_MESSAGE_GUID, &provider, 1, L"a", (SIZE_T)4, NULL), ERROR_INVALID_HANDLE);
    EQUAL(EtwTraceMessage(1, 0x10000, &provider, 1, NULL), ERROR_INVALID_HANDLE);
    EQUAL(va(0, TRACE_MESSAGE_GUID, L"a", (SIZE_T)4, NULL), ERROR_INVALID_HANDLE);
    EQUAL(va(1, 0x10000, NULL), ERROR_INVALID_HANDLE);
}

int main(void) {
    CHECK(IMPORT(EtwEventRegister) && IMPORT(EtwEventUnregister) && IMPORT(EtwEventSetInformation) && IMPORT(EtwEventActivityIdControl) &&
          IMPORT(EtwEventWriteEx) && IMPORT(EtwEventWriteFull) && IMPORT(EtwEventWriteString) &&
          IMPORT(EtwRegisterTraceGuidsW) && IMPORT(EtwUnregisterTraceGuids) && IMPORT(EtwGetTraceLoggerHandle) &&
          IMPORT(EtwGetTraceEnableFlags) && IMPORT(EtwGetTraceEnableLevel) && IMPORT(EtwTraceMessageVa) &&
          IMPORT(EtwTraceMessage));
    if (failures)
        return checked();
    activities();
    writes();
    classic();
    return checked();
}
