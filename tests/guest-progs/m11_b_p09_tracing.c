// level: crt
// link: advapi32
//
// M11, D1308, self-checking (D49, oracle = no): event tracing by Learn's
// contracts on a system with no trace session of this program's: classic
// providers, the controllers' and consumers' checks of their arguments, and
// sessions that do not run. Starting a session is an "observe" line, as
// Windows can do it. "observe" lines are rules for a native run.
#include "m11_b_p09.h"
#include <initguid.h>
#include <wmistr.h>
#include <evntrace.h>
#include <evntprov.h>
#include <evntcons.h>

#define SESSION L"minwine-p09-no-such-session"

DEFINE_GUID(CONTROL, 0x6d2f8b1a, 0x4c3e, 0x4f57, 0x9a, 0x01, 0x5b, 0x7e, 0x2c, 0x90, 0x11, 0x01);
DEFINE_GUID(CLASS, 0x6d2f8b1a, 0x4c3e, 0x4f57, 0x9a, 0x01, 0x5b, 0x7e, 0x2c, 0x90, 0x11, 0x02);
DEFINE_GUID(KERNEL, 0x9e814aad, 0x3204, 0x11d2, 0x9a, 0x82, 0x00, 0x60, 0x08, 0xa8, 0x69, 0x39);

static union {
    EVENT_TRACE_PROPERTIES p;
    BYTE bytes[sizeof(EVENT_TRACE_PROPERTIES) + 4096];
} props;

/// Fresh properties for a real-time session.
static EVENT_TRACE_PROPERTIES *fresh(void) {
    memset(&props, 0, sizeof props);
    props.p.Wnode.BufferSize = sizeof props;
    props.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    props.p.Wnode.Guid = CONTROL;
    props.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    props.p.LoggerNameOffset = sizeof(EVENT_TRACE_PROPERTIES);
    return &props.p;
}

static int called;

static ULONG WINAPI request(WMIDPREQUESTCODE code, PVOID context, ULONG *reserved, PVOID buffer) {
    (void)code, (void)context, (void)reserved, (void)buffer;
    called++;
    return ERROR_SUCCESS;
}

static VOID WINAPI event(PEVENT_TRACE e) {
    (void)e;
    called++;
}

static VOID WINAPI record(PEVENT_RECORD e) {
    (void)e;
    called++;
}

/// `TraceMessageVa` by its name: the SDK declares it without a calling
/// convention, and x86's import libraries know the standard one.
static ULONG message(TRACEHANDLE h, ULONG flags, LPCGUID guid, int number, ...) {
    typedef ULONG(WINAPI * with_list)(TRACEHANDLE, ULONG, LPCGUID, USHORT, va_list);
    with_list f = (with_list)(void *)GetProcAddress(GetModuleHandleA("advapi32.dll"), "TraceMessageVa");
    if (!f)
        return ~0u;
    va_list args;
    va_start(args, number);
    ULONG r = f(h, flags, guid, (USHORT)number, args);
    va_end(args);
    return r;
}

/// Did the call return one of two errors?
static int either(ULONG have, ULONG a, ULONG b) {
    return have == b || returned(have, a);
}

static void providers(void) {
    TRACE_GUID_REGISTRATION classes[] = {{&CLASS, NULL}};
    TRACEHANDLE a = 0, w = 0;
    check("register.w", returned(RegisterTraceGuidsW(request, NULL, &CONTROL, 1, classes, NULL, NULL, &w), 0) && w);
    check("register.w.class", classes[0].RegHandle != NULL);
    HANDLE class = classes[0].RegHandle;
    classes[0].RegHandle = NULL;
    check("register.a", returned(RegisterTraceGuidsA(request, NULL, &CONTROL, 1, classes, "image", "resource", &a), 0) && a && a != w);
    check("register.a.class", classes[0].RegHandle != NULL);
    check("register.a.null", returned(RegisterTraceGuidsA(NULL, NULL, &CONTROL, 1, classes, NULL, NULL, &a), 87) &&
                                 returned(RegisterTraceGuidsA(request, NULL, NULL, 1, classes, NULL, NULL, &a), 87) &&
                                 returned(RegisterTraceGuidsA(request, NULL, &CONTROL, 1, classes, NULL, NULL, NULL), 87));

    EVENT_INSTANCE_INFO one = {0}, two = {0};
    check("instance", returned(CreateTraceInstanceId(class, &one), 0) && returned(CreateTraceInstanceId(class, &two), 0));
    check("instance.handle", one.RegHandle == class && two.RegHandle == class);
    check("instance.unique", one.InstanceId != two.InstanceId);
    check("instance.null", returned(CreateTraceInstanceId(NULL, &one), 87) && returned(CreateTraceInstanceId(class, NULL), 87));

    EVENT_TRACE_HEADER e = {0};
    e.Size = sizeof e;
    e.Flags = WNODE_FLAG_TRACED_GUID;
    e.Guid = CLASS;
    // The session's handle comes before the event's fields (native run
    // 52106714478, D1417).
    check("event.null", returned(TraceEvent(0, &e), ERROR_INVALID_HANDLE) && returned(TraceEvent(1234, NULL), 87));
    observe("event-bad-handle", TraceEvent(0x7777, &e));
    e.Size = sizeof e - 1;
    check("event.size", returned(TraceEvent(1234, &e), ERROR_INVALID_HANDLE));
    e.Size = sizeof e, e.Flags = 0;
    check("event.flags", returned(TraceEvent(1234, &e), ERROR_INVALID_HANDLE));

    EVENT_INSTANCE_HEADER i = {0};
    i.Size = sizeof i;
    i.Flags = WNODE_FLAG_TRACED_GUID;
    check("event-instance.null", returned(TraceEventInstance(0, &i, &one, NULL), ERROR_INVALID_HANDLE) &&
                                     returned(TraceEventInstance(1234, NULL, &one, NULL), 87) &&
                                     returned(TraceEventInstance(1234, &i, NULL, NULL), 87));
    observe("event-instance-bad-handle", TraceEventInstance(0x7777, &i, &one, &two));
    i.Size = sizeof i - 1;
    check("event-instance.size", returned(TraceEventInstance(1234, &i, &one, NULL), 87));
    i.Size = sizeof i, i.Flags = 0;
    check("event-instance.flags", returned(TraceEventInstance(1234, &i, &one, NULL), ERROR_INVALID_HANDLE));

    check("message", returned(message(0, TRACE_MESSAGE_SEQUENCE, &CLASS, 1, 0), ERROR_INVALID_HANDLE));
    SetLastError(0);
    check("logger.null", GetTraceLoggerHandle(NULL) == (TRACEHANDLE)INVALID_HANDLE_VALUE || GetTraceLoggerHandle(NULL) == ~0ull);
    WNODE_HEADER wnode = {0};
    // Without the flag Windows gives something else (native run 52106714478).
    wnode.BufferSize = sizeof wnode;
    wnode.Flags = WNODE_FLAG_TRACED_GUID;
    wnode.HistoricalContext = 0x1234;
    check("logger", GetTraceLoggerHandle(&wnode) == 0x1234);
    // The flags and the level are read out of the handle, whatever session it
    // names (native run 51923981536, m11_b_p04_etw_checks, D1400).
    check("enable-flags", GetTraceEnableFlags(0) == 0 && GetTraceEnableFlags(0x500040000ull) == 5);
    check("enable-level", GetTraceEnableLevel(0) == 0 && GetTraceEnableLevel(0x500040000ull) == 4);

    check("unregister", returned(UnregisterTraceGuids(a), 0) && returned(UnregisterTraceGuids(w), 0));
    check("unregister.twice", returned(UnregisterTraceGuids(w), ERROR_INVALID_HANDLE) &&
                                  returned(UnregisterTraceGuids(0), ERROR_INVALID_HANDLE));
}

static void events(void) {
    REGHANDLE h = 0;
    EVENT_DESCRIPTOR d = {1, 0, 0, 4, 0, 0, 1};
    check("event-register", returned(EventRegister(&CONTROL, NULL, NULL, &h), 0) && h);
    check("event-write-ex", returned(EventWriteEx(h, &d, 0, 0, NULL, NULL, 0, NULL), 0));
    check("event-write-string", returned(EventWriteString(h, 4, 1, L"text"), 0));
    GUID was = {0}, is = {0}, swap = CLASS;
    check("activity.create", returned(EventActivityIdControl(EVENT_ACTIVITY_CTRL_CREATE_ID, &was), 0) &&
                                 memcmp(&was, &is, sizeof is) != 0);
    check("activity.set", returned(EventActivityIdControl(EVENT_ACTIVITY_CTRL_SET_ID, &was), 0) &&
                              returned(EventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_SET_ID, &swap), 0) &&
                              IsEqualGUID(&swap, &was));
    check("activity.get", returned(EventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, &is), 0) && IsEqualGUID(&is, &CLASS));
    check("activity.bad-code", returned(EventActivityIdControl(99, &is), 87));
    check("event-unregister", returned(EventUnregister(h), 0));
}

static void controllers(void) {
    typedef ULONG(WINAPI * by_name_w)(TRACEHANDLE, LPCWSTR, PEVENT_TRACE_PROPERTIES);
    typedef ULONG(WINAPI * by_name_a)(TRACEHANDLE, LPCSTR, PEVENT_TRACE_PROPERTIES);
    static const char *const names[] = {"StopTrace", "QueryTrace", "UpdateTrace", "FlushTrace"};
    HMODULE advapi32 = GetModuleHandleA("advapi32.dll");
    check("control.none", returned(ControlTraceW(0, SESSION, fresh(), EVENT_TRACE_CONTROL_QUERY), ERROR_WMI_INSTANCE_NOT_FOUND) &&
                              returned(ControlTraceA(0, "minwine-p09-none", fresh(), EVENT_TRACE_CONTROL_STOP), ERROR_WMI_INSTANCE_NOT_FOUND));
    check("control.null", returned(ControlTraceW(0, SESSION, NULL, EVENT_TRACE_CONTROL_QUERY), 87) &&
                              returned(ControlTraceW(0, NULL, fresh(), EVENT_TRACE_CONTROL_QUERY), 87));
    fresh()->Wnode.BufferSize = sizeof(EVENT_TRACE_PROPERTIES) - 1;
    check("control.size", returned(ControlTraceW(0, SESSION, &props.p, EVENT_TRACE_CONTROL_QUERY), ERROR_BAD_LENGTH));
    fresh()->LoggerNameOffset = 0x10000;
    check("control.offset", returned(ControlTraceW(0, SESSION, &props.p, EVENT_TRACE_CONTROL_QUERY), 87));
    fresh()->Wnode.Guid = KERNEL;
    check("control.kernel-name", returned(ControlTraceW(0, SESSION, &props.p, EVENT_TRACE_CONTROL_QUERY), 87));
    observe("control-bad-code", ControlTraceW(0, SESSION, fresh(), 99));
    check("control.bad-id", returned(ControlTraceW(0x7777, NULL, fresh(), EVENT_TRACE_CONTROL_QUERY), ERROR_INVALID_HANDLE));
    for (int i = 0; i < 4; i++) {
        char name[32], what[40];
        snprintf(name, sizeof name, "%sW", names[i]);
        by_name_w w = (by_name_w)(void *)GetProcAddress(advapi32, name);
        snprintf(name, sizeof name, "%sA", names[i]);
        by_name_a a = (by_name_a)(void *)GetProcAddress(advapi32, name);
        snprintf(what, sizeof what, "%s", names[i]);
        check(what, w && a && returned(w(0, SESSION, fresh()), ERROR_WMI_INSTANCE_NOT_FOUND) &&
                        returned(a(0, "minwine-p09-none", fresh()), ERROR_WMI_INSTANCE_NOT_FOUND) &&
                        returned(w(0, SESSION, NULL), 87) && returned(a(0, NULL, fresh()), 87));
    }

    TRACEHANDLE h = 1;
    check("start.null", returned(StartTraceW(NULL, SESSION, fresh()), 87) && returned(StartTraceW(&h, SESSION, NULL), 87));
    fresh()->Wnode.BufferSize = 8;
    check("start.size", returned(StartTraceW(&h, SESSION, &props.p), ERROR_BAD_LENGTH));
    fresh()->Wnode.BufferSize = sizeof(EVENT_TRACE_PROPERTIES) + 4;
    check("start.no-room", returned(StartTraceW(&h, SESSION, &props.p), ERROR_BAD_LENGTH));
    fresh()->LogFileMode = 0;
    check("start.no-file", returned(StartTraceW(&h, SESSION, &props.p), ERROR_BAD_PATHNAME));
    fresh()->Wnode.Guid = KERNEL;
    check("start.kernel-name", returned(StartTraceW(&h, SESSION, &props.p), 87));
    // What Windows starts is stopped again.
    ULONG r = StartTraceW(&h, SESSION, fresh());
    observe("start", r);
    if (r == 0)
        ControlTraceW(h, NULL, fresh(), EVENT_TRACE_CONTROL_STOP);
    r = StartTraceA(&h, "minwine-p09-ansi", fresh());
    observe("start-ansi", r);
    if (r == 0)
        ControlTraceW(h, NULL, fresh(), EVENT_TRACE_CONTROL_STOP);

    static union {
        EVENT_TRACE_PROPERTIES p;
        BYTE bytes[sizeof(EVENT_TRACE_PROPERTIES) + 4096];
    } all[64];
    EVENT_TRACE_PROPERTIES *array[64];
    for (int i = 0; i < 64; i++) {
        array[i] = &all[i].p;
        array[i]->Wnode.BufferSize = sizeof all[i];
        array[i]->LoggerNameOffset = sizeof(EVENT_TRACE_PROPERTIES);
        array[i]->LogFileNameOffset = sizeof(EVENT_TRACE_PROPERTIES) + 2048;
    }
    ULONG count = 999;
    check("query-all", returned(QueryAllTracesW(array, 64, &count), 0) && count <= 64);
    count = 999;
    check("query-all.a", returned(QueryAllTracesA(array, 64, &count), 0) && count <= 64);
    // Windows, which always has sessions, says that there are more (native
    // run 52106714478); which of the two calls gave its 234 is not known.
    check("query-all.null", either(QueryAllTracesW(NULL, 64, &count), 87, ERROR_MORE_DATA) && either(QueryAllTracesW(array, 0, &count), 0, ERROR_MORE_DATA));

    check("enable.zero", returned(EnableTrace(TRUE, 0, 4, &CONTROL, 0), 87) &&
                             returned(EnableTraceEx(&CONTROL, NULL, 0, TRUE, 4, 0, 0, 0, NULL), 87) &&
                             returned(EnableTraceEx2(0, &CONTROL, EVENT_CONTROL_CODE_ENABLE_PROVIDER, 4, 0, 0, 0, NULL), 87));
    observe("enable-bad-id", EnableTraceEx2(0x7777, &CONTROL, EVENT_CONTROL_CODE_ENABLE_PROVIDER, 4, 0, 0, 0, NULL));

    TRACE_GUID_PROPERTIES guid, *guids[] = {&guid};
    check("guids.null", either(EnumerateTraceGuids(NULL, 1, &count), 87, ERROR_MORE_DATA) && either(EnumerateTraceGuids(guids, 0, &count), ERROR_NOT_SUPPORTED, ERROR_MORE_DATA));
    observe("guids", EnumerateTraceGuids(guids, 1, &count));
    observe("guids-ex", EnumerateTraceGuidsEx(TraceGuidQueryList, NULL, 0, NULL, 0, &count));
    check("guids-ex.null", returned(EnumerateTraceGuidsEx(TraceGuidQueryList, NULL, 0, NULL, 0, NULL), 87));

    DWORD size = 0;
    observe("access-query", EventAccessQuery((GUID *)&CONTROL, NULL, &size));
    observe("access-query-null", EventAccessQuery(NULL, NULL, &size));
    observe("access-remove-null", EventAccessRemove(NULL));
    observe("access-control-null", EventAccessControl(NULL, EventSecuritySetDACL, NULL, 0, TRUE));
    check("access-remove", returned(EventAccessRemove((GUID *)&CONTROL), ERROR_FILE_NOT_FOUND));
}

static void consumers(void) {
    const TRACEHANDLE bad = (TRACEHANDLE)(ULONG_PTR)-1;
    EVENT_TRACE_LOGFILEW w = {0};
    EVENT_TRACE_LOGFILEA a = {0};
    SetLastError(0);
    check("open.null", OpenTraceW(NULL) == bad && failed_with(87));
    SetLastError(0);
    check("open.nothing", OpenTraceW(&w) == bad && failed_with(ERROR_PATH_NOT_FOUND));
    w.LogFileName = L"C:\\no-such-folder\\p09.etl";
    observe("open-no-file", OpenTraceW(&w) == bad ? GetLastError() : 0);
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    w.LogFileName = self;
    SetLastError(0);
    check("open.no-trace-file", OpenTraceW(&w) == bad && failed_with(ERROR_FILE_CORRUPT));

    w.LogFileName = NULL;
    w.LoggerName = (WCHAR *)SESSION;
    w.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    w.EventRecordCallback = record;
    a.LoggerName = (char *)"minwine-p09-none";
    a.ProcessTraceMode = w.ProcessTraceMode;
    a.EventRecordCallback = record;
    // Which of the two calls fails for a session that does not run is
    // Learn's `ProcessTrace`.
    TRACEHANDLE both[2] = {OpenTraceW(&w), OpenTraceA(&a)};
    check("open.w", both[0] != bad);
    check("open.a", both[1] != bad && both[1] != both[0]);
    check("process.none", returned(ProcessTrace(both, 1, NULL, NULL), ERROR_WMI_INSTANCE_NOT_FOUND));
    check("process.two", returned(ProcessTrace(both, 2, NULL, NULL), ERROR_WMI_INSTANCE_NOT_FOUND));
    check("process.null", returned(ProcessTrace(NULL, 1, NULL, NULL), 87));
    // Learn: ERROR_BAD_LENGTH. Native run 52106714478 gave 6 for one of them.
    TRACEHANDLE many[65];
    for (int i = 0; i < 65; i++)
        many[i] = both[0];
    observe("process-count-0", ProcessTrace(both, 0, NULL, NULL));
    observe("process-count-65", ProcessTrace(many, 65, NULL, NULL));
    FILETIME late = {0, 2}, early = {0, 1};
    check("process.times", returned(ProcessTrace(both, 1, &late, &early), ERROR_INVALID_TIME));
    TRACEHANDLE none = bad;
    check("process.handle", returned(ProcessTrace(&none, 1, NULL, NULL), ERROR_INVALID_HANDLE));
    check("close", returned(CloseTrace(both[0]), 0) && returned(CloseTrace(both[1]), 0));
    check("close.twice", returned(CloseTrace(both[0]), ERROR_INVALID_HANDLE));
    check("close.bad", returned(CloseTrace(0), ERROR_INVALID_HANDLE) && returned(CloseTrace(bad), ERROR_INVALID_HANDLE));

    check("callback.null", returned(SetTraceCallback(NULL, event), 87) && returned(SetTraceCallback(&CLASS, NULL), 87) &&
                               returned(RemoveTraceCallback(NULL), 87));
    check("callback.none", returned(RemoveTraceCallback(&CLASS), ERROR_WMI_GUID_NOT_FOUND));
    check("callback", returned(SetTraceCallback(&CLASS, event), 0) && returned(RemoveTraceCallback(&CLASS), 0));
    check("callback.gone", returned(RemoveTraceCallback(&CLASS), ERROR_WMI_GUID_NOT_FOUND));
}

int main(void) {
    providers();
    events();
    controllers();
    consumers();
    check("nothing called", called == 0);
    return finish();
}
