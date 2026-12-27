// level: crt
//
// M11, D1326, self-checking (D49, oracle = no): a debugger that attaches to a
// running copy of this program, lets it go, and ends. What
// DebugActiveProcess, DebugActiveProcessStop, DebugBreakProcess,
// DebugSetProcessKillOnExit and DBG_REPLY_LATER do is Learn's; that a
// running process's threads are reported behind the process, that a suspended
// one is reported before it is resumed, that a debugger's end gives
// STATUS_DEBUGGER_INACTIVE and that DebugActiveProcessStop closes the handles
// the events gave is what native run 52106714478 shows (D1417).
#include "m11_b_p18.h"

#define EVENT_NAME "m11_b_p18_attach"

static HANDLE event_of(const char *what) {
    char name[80];
    snprintf(name, sizeof name, EVENT_NAME "_%d_%s", (int)sizeof(void *), what);
    return CreateEventA(NULL, FALSE, FALSE, name);
}

static HANDLE ready_, go_, seen_;

static DWORD WINAPI second(void *p) {
    SetEvent(p);
    Sleep(INFINITE);
    return 0;
}

/// The debuggee: runs, says whether it is debugged each time it is asked.
static int target(void) {
    HANDLE started = CreateEventA(NULL, FALSE, FALSE, NULL);
    CreateThread(NULL, 0, second, started, 0, NULL);
    WaitForSingleObject(started, WAIT_MS);
    SetEvent(ready_);
    for (;;) {
        if (WaitForSingleObject(go_, WAIT_MS) != WAIT_OBJECT_0) return 1;
        BOOL remote = FALSE;
        CheckRemoteDebuggerPresent(GetCurrentProcess(), &remote);
        if (!IsDebuggerPresent() && !remote) return 0x77;
        SetEvent(seen_);
    }
}

static void attach(void) {
    DEBUG_EVENT e;
    BOOL present = TRUE;
    check("target", start("target", 0));
    check("target-runs", WaitForSingleObject(ready_, WAIT_MS) == WAIT_OBJECT_0);
    check("not-present", CheckRemoteDebuggerPresent(child_.hProcess, &present) && !present);
    is("attach", DebugActiveProcess(child_.dwProcessId), TRUE);
    check("present", CheckRemoteDebuggerPresent(child_.hProcess, &present) && present);
    SetLastError(0);
    check("attach-twice", !DebugActiveProcess(child_.dwProcessId) && GetLastError() == ERROR_INVALID_PARAMETER);
    if (!next(&e)) return;
    is("process-first", e.dwDebugEventCode, CREATE_PROCESS_DEBUG_EVENT);
    is("process-id", e.dwProcessId, child_.dwProcessId);
    CloseHandle(e.u.CreateProcessInfo.hFile);
    HANDLE given[] = {e.u.CreateProcessInfo.hProcess, e.u.CreateProcessInfo.hThread};
    go_on(&e, DBG_CONTINUE);
    int threads = 0, dlls = 0;
    while (next(&e) && e.dwDebugEventCode != EXCEPTION_DEBUG_EVENT) {
        if (e.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) threads++;
        else if (e.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) dlls++, CloseHandle(e.u.LoadDll.hFile);
        else {
            printf("exit code 0x%lx\n", e.u.ExitThread.dwExitCode);
            check(event_name(e.dwDebugEventCode), FALSE);
            if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) return;
        }
        go_on(&e, DBG_CONTINUE);
    }
    check("threads", threads >= 2); // the second and the one that breaks
    check("dlls", dlls >= 3);
    check("break-in", exception_is(&e, STATUS_BREAKPOINT, 1));
    check("break-in-thread", e.dwThreadId != child_.dwThreadId);

    // Replied to later, the event comes again while others may run.
    DWORD tid = e.dwThreadId;
    is("later", go_on(&e, DBG_REPLY_LATER), TRUE);
    check("again", next(&e) && exception_is(&e, STATUS_BREAKPOINT, 1) && e.dwThreadId == tid);
    go_on(&e, DBG_CONTINUE);
    check("break-in-ends", next(&e) && e.dwDebugEventCode == EXIT_THREAD_DEBUG_EVENT && e.dwThreadId == tid);
    go_on(&e, DBG_CONTINUE);
    SetEvent(go_);
    check("debugged", WaitForSingleObject(seen_, WAIT_MS) == WAIT_OBJECT_0);

    // DebugBreakProcess does it again.
    is("break", DebugBreakProcess(child_.hProcess), TRUE);
    check("break-event", until(&e, EXCEPTION_DEBUG_EVENT) && exception_is(&e, STATUS_BREAKPOINT, 1));
    go_on(&e, DBG_CONTINUE);
    check("break-ends", next(&e) && e.dwDebugEventCode == EXIT_THREAD_DEBUG_EVENT);

    // The process goes on without its debugger, whose event was pending.
    is("stop", DebugActiveProcessStop(child_.dwProcessId), TRUE);
    check("absent", CheckRemoteDebuggerPresent(child_.hProcess, &present) && !present);
    DWORD flags;
    check("handles-closed", !GetHandleInformation(given[0], &flags) && !GetHandleInformation(given[1], &flags));
    SetLastError(0);
    check("stop-twice", !DebugActiveProcessStop(child_.dwProcessId) && GetLastError() == ERROR_ACCESS_DENIED);
    SetEvent(go_);
    is("target-exit", finish(), 0x77);
}

/// A process that has not run yet is told of as the debugger comes, and its
/// break-in thread before that thread's exception, resumed or not.
static void suspended(BOOL resume) {
    DEBUG_EVENT e;
    printf("suspended, %s\n", resume ? "resumed at once" : "resumed later");
    check("start-suspended", start("wait", CREATE_SUSPENDED));
    is("attach-suspended", DebugActiveProcess(child_.dwProcessId), TRUE);
    if (resume) ResumeThread(child_.hThread);
    if (!WaitForDebugEvent(&e, 0)) {
        check("event-at-once", FALSE);
        TerminateProcess(child_.hProcess, 1);
        finish();
        return;
    }
    is("suspended-process-first", e.dwDebugEventCode, CREATE_PROCESS_DEBUG_EVENT);
    is("suspended-thread", e.dwThreadId, child_.dwThreadId);
    CloseHandle(e.u.CreateProcessInfo.hFile);
    go_on(&e, DBG_CONTINUE);
    // Windows' loader has threads of its own there, before or after the one
    // that breaks in.
    DWORD made[16] = {0}, n = 0, breaks = 0;
    while (!breaks && next(&e)) {
        if (e.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) made[n++ % 16] = e.dwThreadId;
        if (e.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) CloseHandle(e.u.LoadDll.hFile);
        // The program's own initial breakpoint may come before.
        breaks = e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT && e.dwThreadId != child_.dwThreadId;
        BOOL known = FALSE;
        for (int i = 0; i < 16; i++) known |= made[i] == e.dwThreadId;
        if (breaks) check("suspended-break-in", exception_is(&e, STATUS_BREAKPOINT, 1) && known);
        go_on(&e, DBG_CONTINUE);
    }
    is("suspended-stop", DebugActiveProcessStop(child_.dwProcessId), TRUE);
    if (!resume) is("resume-suspended", ResumeThread(child_.hThread), 1);
    SetEvent(go_);
    is("suspended-exit", finish(), 0x66);
}

/// A process debugged while the debugger's thread, or the debugger, ends.
static DWORD WINAPI debugger(void *p) {
    DEBUG_EVENT e;
    if (!start("wait", DEBUG_ONLY_THIS_PROCESS) || !to_breakpoint(&e)) return 1;
    if (!DebugSetProcessKillOnExit(p != NULL)) return 2;
    go_on(&e, DBG_CONTINUE);
    return 0;
}

static void ends(BOOL kill) {
    HANDLE t = CreateThread(NULL, 0, debugger, kill ? (void *)1 : NULL, 0, NULL);
    DWORD code = 9;
    WaitForSingleObject(t, WAIT_MS);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    is(kill ? "kill-debugger" : "leave-debugger", code, 0);
    if (sizeof(void *) == 4) {
        // The end of a 32-bit thread leaves its debug object open, and the
        // debuggee with a debugger that takes no event any more (the run).
        SetEvent(go_);
        is("still-debugged", WaitForSingleObject(child_.hProcess, 300), WAIT_TIMEOUT);
        TerminateProcess(child_.hProcess, 1);
        CloseHandle(child_.hThread);
        CloseHandle(child_.hProcess);
        ResetEvent(go_);
        return;
    }
    if (kill) {
        is("kill-on-exit", finish(), 0xC0000354);
        return;
    }
    is("still-runs", WaitForSingleObject(child_.hProcess, 200), WAIT_TIMEOUT);
    SetEvent(go_);
    is("left-exit", finish(), 0x66);
}

/// The end of the whole debugger takes its debuggee along.
static void debugger_dies(void) {
    // Its own: the debuggee waits for `go_`.
    HANDLE pid = event_of("pid"), end = event_of("end");
    check("middle", start("middle", 0));
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, EVENT_NAME "_map");
    volatile DWORD *view = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 4096);
    check("middle-pid", WaitForSingleObject(pid, WAIT_MS) == WAIT_OBJECT_0);
    HANDLE inner = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_INFORMATION, FALSE, *view);
    check("inner", inner != NULL);
    SetEvent(end);
    is("middle-exit", finish(), 0);
    DWORD code = 0;
    check("inner-ends", WaitForSingleObject(inner, WAIT_MS) == WAIT_OBJECT_0 && GetExitCodeProcess(inner, &code));
    is("inner-exit", code, 0xC0000354);
    CloseHandle(inner);
}

static int middle(void) {
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, EVENT_NAME "_map");
    volatile DWORD *view = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 4096);
    if (debugger((void *)1)) return 1;
    *view = child_.dwProcessId;
    HANDLE end = event_of("end");
    SetEvent(event_of("pid"));
    return WaitForSingleObject(end, WAIT_MS) != WAIT_OBJECT_0;
}

static void refusals(void) {
    SetLastError(0);
    check("attach-none", !DebugActiveProcess(0x7FFFFFF0) && GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    check("attach-self", !DebugActiveProcess(GetCurrentProcessId()) && GetLastError() == ERROR_ACCESS_DENIED);
    SetLastError(0);
    check("continue-status", !ContinueDebugEvent(1, 2, 0x12345) && GetLastError() == ERROR_INVALID_PARAMETER);
}

static DWORD WINAPI no_object(void *p) {
    SetLastError(0);
    return !DebugSetProcessKillOnExit(TRUE) && GetLastError() == ERROR_INVALID_HANDLE;
}

int main(int argc, char **argv) {
    const char *role = argc > 1 ? argv[1] : "";
    ready_ = event_of("ready"), go_ = event_of("go"), seen_ = event_of("seen");
    if (!strcmp(role, "target")) return target();
    if (!strcmp(role, "wait")) return WaitForSingleObject(go_, WAIT_MS) ? 1 : 0x66;
    if (!strcmp(role, "middle")) return middle();
    DWORD code = 0;
    HANDLE t = CreateThread(NULL, 0, no_object, NULL, 0, NULL);
    WaitForSingleObject(t, WAIT_MS);
    check("kill-without-object", GetExitCodeThread(t, &code) && code);
    attach();
    refusals();
    suspended(FALSE);
    suspended(TRUE);
    ends(TRUE);
    ends(FALSE);
    debugger_dies();
    printf("failures: %d\n", failures);
    return failures != 0;
}
