// level: crt
//
// M11, D1326, self-checking (D49, oracle = no): a debugger and its debuggee, a
// copy of this program. The events of a process from its creation to its end:
// their order, what they say, the initial breakpoint, exceptions of the first
// and the second chance, strings, threads and DLLs, and the debuggee standing
// still while one is pending. What the events hold is Learn's (Debugging
// Events, DEBUG_EVENT and its members); the order of the first ones and the
// first breakpoint are those of native run 52106714478 (D1417), where the
// loader's own threads come before the breakpoint too.
#include "m11_b_p18.h"

static volatile LONG handled_;

static LONG CALLBACK on_exception(EXCEPTION_POINTERS *p) {
    if (p->ExceptionRecord->ExceptionCode != 0xE0001234) return EXCEPTION_CONTINUE_SEARCH;
    handled_++;
    return EXCEPTION_CONTINUE_EXECUTION;
}

static DWORD WINAPI worker(void *p) { return 0x55 + (DWORD)(ULONG_PTR)p; }

/// The debuggee: its exit code counts what went as it should.
static int debuggee(void) {
    int good = 0;
    good += IsDebuggerPresent() != 0;
    BOOL remote = FALSE;
    good += CheckRemoteDebuggerPresent(GetCurrentProcess(), &remote) && remote;
    OutputDebugStringA("ansi text");
    OutputDebugStringW(L"wide text");
    HANDLE t = CreateThread(NULL, 0, worker, (void *)1, 0, NULL);
    good += WaitForSingleObject(t, WAIT_MS) == WAIT_OBJECT_0;
    CloseHandle(t);
    HMODULE dll = LoadLibraryA("version.dll");
    good += dll != NULL;
    FreeLibrary(dll);
    AddVectoredExceptionHandler(1, on_exception);
    ULONG_PTR arguments[2] = {7, 8};
    // The debugger takes the first and leaves the second to the program.
    RaiseException(0xE0001234, 0, 2, arguments);
    good += handled_ == 0;
    RaiseException(0xE0001234, 0, 2, arguments);
    good += handled_ == 1;
    DebugBreak();
    good++;
    return 0x100 + good;
}

static void creation(void) {
    DEBUG_EVENT e;
    if (!next(&e)) return;
    is("first-is-process", e.dwDebugEventCode, CREATE_PROCESS_DEBUG_EVENT);
    CREATE_PROCESS_DEBUG_INFO *p = &e.u.CreateProcessInfo;
    is("process-id", e.dwProcessId, child_.dwProcessId);
    is("thread-id", e.dwThreadId, child_.dwThreadId);
    is("process-handle", GetProcessId(p->hProcess), child_.dwProcessId);
    is("thread-handle", GetThreadId(p->hThread), child_.dwThreadId);
    check("process-file", GetFileType(p->hFile) == FILE_TYPE_DISK);
    check("process-base", p->lpBaseOfImage != NULL);
    check("process-start", (ULONG_PTR)p->lpStartAddress > (ULONG_PTR)p->lpBaseOfImage);
    check("process-teb", p->lpThreadLocalBase != NULL);
    WORD magic = 0;
    SIZE_T got = 0;
    BOOL read = ReadProcessMemory(p->hProcess, p->lpBaseOfImage, &magic, 2, &got);
    check("image-read", read && got == 2 && magic == IMAGE_DOS_SIGNATURE);
    CloseHandle(p->hFile);
    // Nothing moves while the event is pending.
    DEBUG_EVENT other;
    SetLastError(0);
    check("none-while-pending", !WaitForDebugEvent(&other, 50) && GetLastError() == ERROR_SEM_TIMEOUT);
    is("process-goes-on", go_on(&e, DBG_CONTINUE), TRUE);
    SetLastError(0);
    check("continue-once", !go_on(&e, DBG_CONTINUE) && GetLastError() == ERROR_INVALID_PARAMETER);

    int dlls = 0, good = 0;
    while (next(&e) && (e.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT || e.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT)) {
        if (e.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) {
            go_on(&e, DBG_CONTINUE);
            continue;
        }
        LOAD_DLL_DEBUG_INFO *d = &e.u.LoadDll;
        void *name = NULL;
        WCHAR text[MAX_PATH] = {0};
        magic = 0;
        BOOL ok = ReadProcessMemory(child_.hProcess, d->lpBaseOfDll, &magic, 2, NULL) && magic == IMAGE_DOS_SIGNATURE;
        ok = ok && d->fUnicode && GetFileType(d->hFile) == FILE_TYPE_DISK;
        // Learn: there may be no name. The 32-bit ntdll of the run had none.
        if (sizeof name == 8 || dlls) {
            ok = ok && ReadProcessMemory(child_.hProcess, d->lpImageName, &name, sizeof name, NULL);
            ok = ok && (ReadProcessMemory(child_.hProcess, name, text, sizeof text - 2, NULL) || text[0]);
        }
        if (dlls++ == 0) {
            GetFinalPathNameByHandleW(d->hFile, text, MAX_PATH, 0);
            check("ntdll-first", ok && wcsstr(_wcslwr(text), L"ntdll.dll") != NULL);
        }
        good += ok;
        CloseHandle(d->hFile);
        go_on(&e, DBG_CONTINUE);
    }
    check("dlls-loaded", dlls >= 3);
    is("dll-events", good, dlls);
    check("initial-breakpoint", exception_is(&e, STATUS_BREAKPOINT, 1));
    is("breakpoint-thread", e.dwThreadId, child_.dwThreadId);
    CONTEXT c = {.ContextFlags = CONTEXT_CONTROL};
    check("breakpoint-context", GetThreadContext(child_.hThread, &c));
    // The debugger finds the thread past the instruction.
    is("breakpoint-pc", PC(c), (ULONG_PTR)e.u.Exception.ExceptionRecord.ExceptionAddress + 1);
    is("breakpoint-goes-on", go_on(&e, DBG_CONTINUE), TRUE);
}

static void strings(void) {
    DEBUG_EVENT e;
    char text[32] = {0};
    if (!until(&e, OUTPUT_DEBUG_STRING_EVENT)) return;
    is("ansi-length", e.u.DebugString.nDebugStringLength, sizeof "ansi text");
    is("ansi-form", e.u.DebugString.fUnicode, 0);
    ReadProcessMemory(child_.hProcess, e.u.DebugString.lpDebugStringData, text, sizeof "ansi text", NULL);
    check("ansi-text", !strcmp(text, "ansi text"));
    go_on(&e, DBG_CONTINUE);
    // WaitForDebugEventEx has the wide string as it is.
    memset(&e, 0, sizeof e);
    if (!WaitForDebugEventEx(&e, WAIT_MS)) return;
    is("wide-event", e.dwDebugEventCode, OUTPUT_DEBUG_STRING_EVENT);
    is("wide-form", e.u.DebugString.fUnicode, 1);
    is("wide-length", e.u.DebugString.nDebugStringLength, 20); // in bytes, in that run
    WCHAR wide[16] = {0};
    ReadProcessMemory(child_.hProcess, e.u.DebugString.lpDebugStringData, wide, sizeof L"wide text", NULL);
    check("wide-text", !wcscmp(wide, L"wide text"));
    go_on(&e, DBG_CONTINUE);
}

static void threads(void) {
    DEBUG_EVENT e;
    if (!next(&e)) return;
    is("thread-event", e.dwDebugEventCode, CREATE_THREAD_DEBUG_EVENT);
    DWORD tid = e.dwThreadId;
    check("thread-new", tid != child_.dwThreadId);
    is("thread-own-handle", GetThreadId(e.u.CreateThread.hThread), tid);
    check("thread-start", e.u.CreateThread.lpStartAddress != NULL);
    check("thread-teb", e.u.CreateThread.lpThreadLocalBase != NULL);
    HANDLE thread = e.u.CreateThread.hThread;
    go_on(&e, DBG_CONTINUE);
    if (!next(&e)) return;
    is("thread-exit-event", e.dwDebugEventCode, EXIT_THREAD_DEBUG_EVENT);
    is("thread-exit-id", e.dwThreadId, tid);
    is("thread-exit-code", e.u.ExitThread.dwExitCode, 0x56);
    go_on(&e, DBG_CONTINUE);
    // The system's handle is closed with that.
    DWORD flags;
    check("thread-handle-closed", !GetHandleInformation(thread, &flags));
}

static void dlls(void) {
    DEBUG_EVENT e;
    void *base = NULL;
    BOOL unloaded = FALSE;
    while (next(&e) && e.dwDebugEventCode != EXCEPTION_DEBUG_EVENT) {
        if (e.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) {
            if (!base) base = e.u.LoadDll.lpBaseOfDll;
            CloseHandle(e.u.LoadDll.hFile);
        } else if (e.dwDebugEventCode == UNLOAD_DLL_DEBUG_EVENT) {
            unloaded |= e.u.UnloadDll.lpBaseOfDll == base;
        }
        go_on(&e, DBG_CONTINUE);
    }
    check("dll-loaded", base != NULL);
    check("dll-unloaded", unloaded);
    // The first exception: the debugger takes it.
    check("exception-first", exception_is(&e, 0xE0001234, 1));
    EXCEPTION_RECORD *r = &e.u.Exception.ExceptionRecord;
    check("exception-arguments",
          r->NumberParameters == 2 && r->ExceptionInformation[0] == 7 && r->ExceptionInformation[1] == 8);
    go_on(&e, DBG_CONTINUE);
    // The second: the program's handler does.
    check("exception-again", next(&e) && exception_is(&e, 0xE0001234, 1));
    go_on(&e, DBG_EXCEPTION_NOT_HANDLED);
    check("debug-break", next(&e) && exception_is(&e, STATUS_BREAKPOINT, 1));
    go_on(&e, DBG_CONTINUE);
}

static void end(void) {
    DEBUG_EVENT e;
    if (!until(&e, EXIT_PROCESS_DEBUG_EVENT)) return;
    is("exit-code-event", e.u.ExitProcess.dwExitCode, 0x100 + 7);
    go_on(&e, DBG_CONTINUE);
    is("exit-code", finish(), 0x100 + 7);
    SetLastError(0);
    check("nothing-after", !WaitForDebugEvent(&e, 50) && GetLastError() == ERROR_SEM_TIMEOUT);
}

/// An exception nothing handles comes twice, and then the process ends.
static void second_chance(void) {
    DEBUG_EVENT e;
    check("crash-start", start("crash", DEBUG_ONLY_THIS_PROCESS));
    if (!to_breakpoint(&e)) return;
    go_on(&e, DBG_CONTINUE);
    if (!until(&e, EXCEPTION_DEBUG_EVENT)) return;
    check("crash-first", exception_is(&e, STATUS_ACCESS_VIOLATION, 1));
    is("crash-address", e.u.Exception.ExceptionRecord.ExceptionInformation[1], 0x10);
    is("crash-write", e.u.Exception.ExceptionRecord.ExceptionInformation[0], 1);
    go_on(&e, DBG_EXCEPTION_NOT_HANDLED);
    check("crash-second", next(&e) && exception_is(&e, STATUS_ACCESS_VIOLATION, 0));
    go_on(&e, DBG_EXCEPTION_NOT_HANDLED);
    if (!until(&e, EXIT_PROCESS_DEBUG_EVENT)) return;
    is("crash-exit-event", e.u.ExitProcess.dwExitCode, STATUS_ACCESS_VIOLATION);
    go_on(&e, DBG_CONTINUE);
    is("crash-exit", finish(), STATUS_ACCESS_VIOLATION);
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "debuggee")) return debuggee();
    if (argc > 1 && !strcmp(argv[1], "crash")) {
        *(volatile int *)0x10 = 1;
        return 1;
    }
    DEBUG_EVENT e;
    SetLastError(0);
    check("no-object", !WaitForDebugEvent(&e, 0) && GetLastError() == ERROR_INVALID_HANDLE);
    check("not-debugged", !IsDebuggerPresent());
    check("start", start("debuggee", DEBUG_PROCESS));
    creation();
    strings();
    threads();
    dlls();
    end();
    second_chance();
    printf("failures: %d\n", failures);
    return failures != 0;
}
