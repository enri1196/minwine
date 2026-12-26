// level: crt
// link: ntdll
//
// M11, D1326, self-checking (D49, oracle = no): the debug object calls of ntdll
// and DbgUi*, called directly: their refusals, a debuggee attached to with
// NtDebugActiveProcess, and one driven through DbgUi*. The prototypes and
// structures are phnt's; the calls are undocumented, so the statuses are
// inferred from their names and the parameters, not observed on Windows.
#include "m11_b_p18.h"

typedef struct {
    HANDLE process, thread;
} IDS;

/// `DBGUI_WAIT_STATE_CHANGE`, as far as it is looked at here.
typedef struct {
    ULONG state;
    IDS id;
    union {
        struct { HANDLE thread; ULONG key; void *start; } create_thread;
        struct { HANDLE process, thread; ULONG key; HANDLE file; void *base; } create_process;
        struct { EXCEPTION_RECORD record; ULONG first; } exception;
        struct { HANDLE file; void *base; } load;
        ULONG status;
    } u;
    ULONG_PTR room[4];
} CHANGE;

enum { CREATE_THREAD = 2, CREATE_PROCESS, EXIT_THREAD, EXIT_PROCESS, EXCEPTION, BREAKPOINT, SINGLE_STEP, LOAD, UNLOAD };

NTSTATUS NTAPI NtCreateDebugObject(HANDLE *debug, ACCESS_MASK access, OBJECT_ATTRIBUTES *oa, ULONG flags);
NTSTATUS NTAPI NtDebugActiveProcess(HANDLE process, HANDLE debug);
NTSTATUS NTAPI NtDebugContinue(HANDLE debug, IDS *id, NTSTATUS status);
NTSTATUS NTAPI NtRemoveProcessDebug(HANDLE process, HANDLE debug);
NTSTATUS NTAPI NtSetInformationDebugObject(HANDLE debug, ULONG class, void *info, ULONG length, ULONG *returned);
NTSTATUS NTAPI NtWaitForDebugEvent(HANDLE debug, BOOLEAN alertable, LARGE_INTEGER *timeout, CHANGE *change);
NTSTATUS NTAPI DbgUiConnectToDbg(void);
HANDLE NTAPI DbgUiGetThreadDebugObject(void);
void NTAPI DbgUiSetThreadDebugObject(HANDLE debug);
NTSTATUS NTAPI DbgUiWaitStateChange(CHANGE *change, LARGE_INTEGER *timeout);
NTSTATUS NTAPI DbgUiContinue(IDS *id, NTSTATUS status);
NTSTATUS NTAPI DbgUiStopDebugging(HANDLE process);
NTSTATUS NTAPI DbgUiDebugActiveProcess(HANDLE process);
NTSTATUS NTAPI DbgUiConvertStateChangeStructure(CHANGE *change, DEBUG_EVENT *event);
NTSTATUS NTAPI DbgUiConvertStateChangeStructureEx(CHANGE *change, DEBUG_EVENT *event);

#define ALL 0x1F000F
#define READ_EVENT 1
#define ASSIGN 2

static void refusals(void) {
    HANDLE debug = NULL, weak = NULL, event = CreateEventW(NULL, TRUE, FALSE, NULL), none = (HANDLE)0x7F0;
    LARGE_INTEGER now = {.QuadPart = 0}, soon = {.QuadPart = -200000};
    CHANGE c;
    ULONG flags = 1, returned = 0;
    is("create-flags", (DWORD)NtCreateDebugObject(&debug, ALL, NULL, 2), 0xC000000D);
    is("create-null", (DWORD)NtCreateDebugObject(NULL, ALL, NULL, 0), 0xC0000005);
    is("create", (DWORD)NtCreateDebugObject(&debug, ALL, NULL, 0), 0);
    is("create-weak", (DWORD)NtCreateDebugObject(&weak, READ_EVENT, NULL, 1), 0);
    is("wait-poll", (DWORD)NtWaitForDebugEvent(debug, FALSE, &now, &c), STATUS_TIMEOUT);
    is("wait-soon", (DWORD)NtWaitForDebugEvent(debug, TRUE, &soon, &c), STATUS_TIMEOUT);
    is("wait-type", (DWORD)NtWaitForDebugEvent(event, FALSE, &now, &c), 0xC0000024);
    is("wait-handle", (DWORD)NtWaitForDebugEvent(none, FALSE, &now, &c), 0xC0000008);
    is("wait-null", (DWORD)NtWaitForDebugEvent(debug, FALSE, &now, NULL), 0xC0000005);
    is("object-not-ready", WaitForSingleObject(debug, 0), WAIT_TIMEOUT);

    IDS id = {(HANDLE)4, (HANDLE)8};
    is("continue-none", (DWORD)NtDebugContinue(debug, &id, DBG_CONTINUE), 0xC000000D);
    is("continue-status", (DWORD)NtDebugContinue(debug, &id, 0x12345), 0xC000000D);
    is("continue-type", (DWORD)NtDebugContinue(event, &id, DBG_CONTINUE), 0xC0000024);
    is("continue-null", (DWORD)NtDebugContinue(debug, NULL, DBG_CONTINUE), 0xC0000005);

    is("set", (DWORD)NtSetInformationDebugObject(debug, 1, &flags, sizeof flags, NULL), 0);
    is("set-class", (DWORD)NtSetInformationDebugObject(debug, 9, &flags, sizeof flags, NULL), 0xC000000D);
    is("set-length", (DWORD)NtSetInformationDebugObject(debug, 1, &flags, 2, &returned), 0xC0000004);
    is("set-returned", returned, sizeof flags);
    flags = 6;
    is("set-flags", (DWORD)NtSetInformationDebugObject(debug, 1, &flags, sizeof flags, NULL), 0xC000000D);
    flags = 0;
    is("set-right", (DWORD)NtSetInformationDebugObject(weak, 1, &flags, sizeof flags, NULL), 0xC0000022);

    is("attach-self", (DWORD)NtDebugActiveProcess(GetCurrentProcess(), debug), 0xC0000022);
    is("attach-handle", (DWORD)NtDebugActiveProcess(none, debug), 0xC0000008);
    is("remove-self", (DWORD)NtRemoveProcessDebug(GetCurrentProcess(), debug), 0xC0000353);
    check("close", CloseHandle(debug) && CloseHandle(weak) && CloseHandle(event));
}

/// The next event of `debug`, or of the thread's debug object.
static BOOL take(HANDLE debug, CHANGE *c) {
    LARGE_INTEGER limit = {.QuadPart = -10000LL * WAIT_MS};
    NTSTATUS s;
    memset(c, 0xCC, sizeof *c);
    s = debug ? NtWaitForDebugEvent(debug, FALSE, &limit, c) : DbgUiWaitStateChange(c, &limit);
    if (s) is("event", (DWORD)s, 0);
    return s == 0;
}

static void close_all(const CHANGE *c) {
    if (c->state == CREATE_THREAD) CloseHandle(c->u.create_thread.thread);
    if (c->state == LOAD) CloseHandle(c->u.load.file);
    if (c->state != CREATE_PROCESS) return;
    CloseHandle(c->u.create_process.process);
    CloseHandle(c->u.create_process.thread);
    CloseHandle(c->u.create_process.file);
}

/// Without a thread that breaks: the calls below DbgUi*.
static void plain_attach(HANDLE ready, HANDLE go) {
    HANDLE debug = NULL;
    CHANGE c;
    int dlls = 0;
    check("target", start("wait", 0) && WaitForSingleObject(ready, WAIT_MS) == WAIT_OBJECT_0);
    is("debug", (DWORD)NtCreateDebugObject(&debug, ALL, NULL, 0), 0);
    is("not-attached", (DWORD)NtRemoveProcessDebug(child_.hProcess, debug), 0xC0000353);
    is("attach", (DWORD)NtDebugActiveProcess(child_.hProcess, debug), 0);
    if (!take(debug, &c)) return;
    is("process-state", c.state, CREATE_PROCESS);
    is("process-id", (ULONG_PTR)c.id.process, child_.dwProcessId);
    is("process-handle", GetProcessId(c.u.create_process.process), child_.dwProcessId);
    is("thread-handle", GetThreadId(c.u.create_process.thread), (ULONG_PTR)c.id.thread);
    check("process-file", GetFileType(c.u.create_process.file) == FILE_TYPE_DISK);
    IDS other = {c.id.process, (HANDLE)((ULONG_PTR)c.id.thread + 4)};
    is("continue-other", (DWORD)NtDebugContinue(debug, &other, DBG_CONTINUE), 0xC000000D);
    // Nothing more while an event of the only debuggee is to be continued.
    LARGE_INTEGER soon = {.QuadPart = -500000};
    CHANGE more;
    is("one-at-a-time", (DWORD)NtWaitForDebugEvent(debug, FALSE, &soon, &more), STATUS_TIMEOUT);
    for (;;) {
        close_all(&c);
        is("continue", (DWORD)NtDebugContinue(debug, &c.id, DBG_CONTINUE), 0);
        soon.QuadPart = -5000000;
        if (NtWaitForDebugEvent(debug, FALSE, &soon, &c)) break;
        dlls += c.state == LOAD;
        if (c.state != LOAD && c.state != CREATE_THREAD) is("state", c.state, LOAD);
    }
    check("dlls", dlls >= 3);
    SetEvent(go);
    // Its end is an event as well, which the object is set for.
    is("object-ready", WaitForSingleObject(debug, WAIT_MS), WAIT_OBJECT_0);
    while (take(debug, &c) && c.state != EXIT_PROCESS) {
        close_all(&c);
        NtDebugContinue(debug, &c.id, DBG_CONTINUE);
    }
    is("exit-state", c.state, EXIT_PROCESS);
    is("exit-status", c.u.status, 0x66);
    is("exit-continue", (DWORD)NtDebugContinue(debug, &c.id, DBG_CONTINUE), 0);
    is("exit", finish(), 0x66);
    CloseHandle(debug);
}

static void through_dbgui(HANDLE ready, HANDLE go) {
    CHANGE c;
    DEBUG_EVENT e, wide;
    check("no-object", DbgUiGetThreadDebugObject() == NULL);
    is("connect", (DWORD)DbgUiConnectToDbg(), 0);
    HANDLE debug = DbgUiGetThreadDebugObject();
    check("object", debug != NULL);
    is("connect-again", (DWORD)DbgUiConnectToDbg(), 0);
    check("same-object", DbgUiGetThreadDebugObject() == debug);
    DbgUiSetThreadDebugObject(NULL);
    check("set-object", DbgUiGetThreadDebugObject() == NULL);
    DbgUiSetThreadDebugObject(debug);

    check("ui-target", start("wait", 0) && WaitForSingleObject(ready, WAIT_MS) == WAIT_OBJECT_0);
    is("ui-attach", (DWORD)DbgUiDebugActiveProcess(child_.hProcess), 0);
    while (take(NULL, &c) && c.state != BREAKPOINT) {
        is("convert", (DWORD)DbgUiConvertStateChangeStructure(&c, &e), 0);
        if (c.state == CREATE_PROCESS) {
            is("converted", e.dwDebugEventCode, CREATE_PROCESS_DEBUG_EVENT);
            check("converted-process", e.u.CreateProcessInfo.hProcess == c.u.create_process.process &&
                                           e.u.CreateProcessInfo.hFile == c.u.create_process.file &&
                                           e.u.CreateProcessInfo.lpBaseOfImage == c.u.create_process.base);
        }
        if (c.state == LOAD) check("converted-dll", e.u.LoadDll.lpBaseOfDll == c.u.load.base);
        close_all(&c);
        is("ui-continue", (DWORD)DbgUiContinue(&c.id, DBG_CONTINUE), 0);
    }
    is("convert-break", (DWORD)DbgUiConvertStateChangeStructure(&c, &e), 0);
    is("convert-break-ex", (DWORD)DbgUiConvertStateChangeStructureEx(&c, &wide), 0);
    check("break", exception_is(&e, STATUS_BREAKPOINT, 1) && exception_is(&wide, STATUS_BREAKPOINT, 1));
    is("break-code", c.u.exception.record.ExceptionCode, STATUS_BREAKPOINT);
    is("break-ids", e.dwThreadId, (ULONG_PTR)c.id.thread);
    is("ui-stop", (DWORD)DbgUiStopDebugging(child_.hProcess), 0);
    is("ui-stop-twice", (DWORD)DbgUiStopDebugging(child_.hProcess), 0xC0000353);
    SetEvent(go);
    is("ui-exit", finish(), 0x66);

    // The strings of OutputDebugStringW are converted for the one, not the other.
    memset(&c, 0, sizeof c);
    static const char narrow[] = "abc";
    static const WCHAR text[] = L"abcd";
    c.state = EXCEPTION;
    c.u.exception.record.ExceptionCode = 0x4001000A;
    c.u.exception.record.NumberParameters = 4;
    c.u.exception.record.ExceptionInformation[0] = 5;
    c.u.exception.record.ExceptionInformation[1] = (ULONG_PTR)text;
    c.u.exception.record.ExceptionInformation[2] = 4;
    c.u.exception.record.ExceptionInformation[3] = (ULONG_PTR)narrow;
    is("string", (DWORD)DbgUiConvertStateChangeStructure(&c, &e), 0);
    check("string-ansi", e.dwDebugEventCode == OUTPUT_DEBUG_STRING_EVENT && !e.u.DebugString.fUnicode &&
                             e.u.DebugString.lpDebugStringData == narrow && e.u.DebugString.nDebugStringLength == 4);
    is("string-ex", (DWORD)DbgUiConvertStateChangeStructureEx(&c, &e), 0);
    check("string-unicode", e.dwDebugEventCode == OUTPUT_DEBUG_STRING_EVENT && e.u.DebugString.fUnicode &&
                                e.u.DebugString.lpDebugStringData == (char *)text &&
                                e.u.DebugString.nDebugStringLength == 5);
    c.state = 77;
    is("no-state", (DWORD)DbgUiConvertStateChangeStructure(&c, &e), 0xC0000001);
}

int main(int argc, char **argv) {
    char name[80];
    snprintf(name, sizeof name, "m11_b_p18_calls_%d_ready", (int)sizeof(void *));
    HANDLE ready = CreateEventA(NULL, FALSE, FALSE, name);
    snprintf(name, sizeof name, "m11_b_p18_calls_%d_go", (int)sizeof(void *));
    HANDLE go = CreateEventA(NULL, FALSE, FALSE, name);
    if (argc > 1) {
        SetEvent(ready);
        return WaitForSingleObject(go, WAIT_MS) ? 1 : 0x66;
    }
    refusals();
    plain_attach(ready, go);
    through_dbgui(ready, go);
    printf("failures: %d\n", failures);
    return failures != 0;
}
