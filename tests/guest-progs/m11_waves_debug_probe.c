// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: advapi32
//
// Observation only (M11): what a debugger sees and may do (D1326, D1411), which
// no native run has shown. The program debugs copies of itself, which it starts
// without a console and which are in the job of their section: they end with it.
// It checks nothing. m11_wow64_waves_debug_probe.exe beside it is its 32-bit
// program to debug, and the other way round.
//
//   start       the events of a process debugged from its creation
//   attach      those of one that runs or is suspended; letting go; once more
//   wide        the same between programs of both widths
//   second      another debugger, another thread, processes that cannot be had
//   handles     when the handles that the events give are closed
//   answers     what ContinueDebugEvent's statuses do to a thread that faults
//   killed      what comes after the end of a process that is ended at a fault
//   dies        the exit code of a debuggee whose debugger ends
//   buffers     a wait whose answer cannot be written: is the event lost?
//   hidden      the events of a program that clears PEB.BeingDebugged
//   alone       OutputDebugString and DbgPrint without a debugger
//   memory      ReadProcessMemory and WriteProcessMemory at bad addresses
//   print       DbgPrint's longest text, its filters and its components
//   snapshots   PssCaptureSnapshot's flags, free regions, NtPssCaptureVaSpaceBulk
//   restricted  CreateRestrictedToken with lists that cannot be read
#include "m11_waves.h"
#include <processsnapshot.h>
#include <stddef.h>

#define SELF GetCurrentProcess()
#define ONLY DEBUG_ONLY_THIS_PROCESS
#define BAD_POINTER ((void *)0x10)

// ---------------------------------------------------------------- the debuggee

static PROCESS_INFORMATION it;

static HANDLE named(const char *what) {
    char name[60];
    sprintf(name, "m11_waves_debug_%s", what);
    return CreateEventA(NULL, FALSE, FALSE, name);
}

/// The same for a section, before it starts what sets it.
static HANDLE fresh(const char *what) {
    HANDLE h = named(what);
    ResetEvent(h);
    return h;
}

/// The path of this program, or of the one of the other width beside it.
static void program(char *path, BOOL other) {
    GetModuleFileNameA(NULL, path, MAX_PATH);
    if (other) strcpy(strrchr(path, '\\') + 1, sizeof(void *) == 8 ? "m11_wow64_waves_debug_probe.exe" : "m11_waves_debug_probe.exe");
}

static BOOL start_(BOOL other, const char *role, DWORD number, DWORD flags) {
    char exe[MAX_PATH], line[MAX_PATH + 80];
    STARTUPINFOA si = {.cb = sizeof si};
    program(exe, other);
    sprintf(line, "\"%s\" %s %lu", exe, role, number);
    if (CreateProcessA(NULL, line, NULL, NULL, FALSE, flags | CREATE_NO_WINDOW, NULL, NULL, &si, &it)) return TRUE;
    printf("not started, error %lu\n", GetLastError());
    return FALSE;
}
static BOOL start(const char *role, DWORD number, DWORD flags) { return start_(FALSE, role, number, flags); }

/// How the debuggee ended; one that still runs after `ms` is ended here.
static void put_end(DWORD ms) {
    DWORD code = 0;
    if (WaitForSingleObject(it.hProcess, ms)) {
        printf("it still runs\n");
        TerminateProcess(it.hProcess, 0x7FFD);
        WaitForSingleObject(it.hProcess, 3000);
    }
    GetExitCodeProcess(it.hProcess, &code);
    printf("its exit code %lx\n", code);
}

// ---------------------------------------------------------------- events

static struct {
    char *base;
    char name[40];
} images[128];
static int image_count, dll_run, processes;
static DWORD threads[64], first_process;
static int thread_count;

/// The last part of a file's name.
static void put_file(char *to, HANDLE file) {
    char path[600] = "?";
    if (!file || !GetFinalPathNameByHandleA(file, path, sizeof path, 0)) strcpy(path, file ? "?" : "no file");
    char *end = strrchr(path, '\\');
    sprintf(to, "%.38s", end ? end + 1 : path);
}
static void add_image(void *base, HANDLE file) {
    if (image_count == COUNT(images)) return;
    images[image_count].base = base;
    put_file(images[image_count++].name, file);
}
/// The image an address is in, as far as the events told.
static const char *image_of(void *address) {
    int best = -1;
    if (!address) return "none";
    if (address == (void *)GetProcAddress(nt, "DbgUiRemoteBreakin")) return "DbgUiRemoteBreakin";
    for (int i = 0; i < image_count; i++)
        if (images[i].base <= (char *)address && (char *)address < images[i].base + 0x2000000 && (best < 0 || images[i].base > images[best].base)) best = i;
    return best < 0 ? "elsewhere" : images[best].name;
}
/// 1 for the first thread that an event named, 2 for the next.
static int thread_number(DWORD id) {
    for (int i = 0; i < thread_count; i++)
        if (threads[i] == id) return i + 1;
    if (thread_count < COUNT(threads)) threads[thread_count++] = id;
    return thread_count;
}

static void end_run(void) {
    if (dll_run > 1) printf("  and %d more DLLs, the last %s\n", dll_run - 1, images[image_count - 1].name);
    dll_run = 0;
}

static void show(const DEBUG_EVENT *e) {
    int t = thread_number(e->dwThreadId);
    if (e->dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) {
        add_image(e->u.LoadDll.lpBaseOfDll, e->u.LoadDll.hFile);
        // One after the other: the first and the last.
        if (dll_run++) return;
    } else {
        end_run();
    }
    printf("  thread %d%s: ", t, e->dwProcessId == first_process ? "" : " of another process");
    switch (e->dwDebugEventCode) {
    case EXCEPTION_DEBUG_EVENT: {
        const EXCEPTION_RECORD *r = &e->u.Exception.ExceptionRecord;
        printf("exception %lx, first chance %lu, flags %lx, %lu parameters, in %s\n", r->ExceptionCode, e->u.Exception.dwFirstChance, r->ExceptionFlags, r->NumberParameters, image_of(r->ExceptionAddress));
        break;
    }
    case CREATE_THREAD_DEBUG_EVENT: printf("create-thread, starts in %s, a handle %d, a TEB %d\n", image_of((void *)e->u.CreateThread.lpStartAddress), e->u.CreateThread.hThread != NULL, e->u.CreateThread.lpThreadLocalBase != NULL); break;
    case CREATE_PROCESS_DEBUG_EVENT: {
        const CREATE_PROCESS_DEBUG_INFO *p = &e->u.CreateProcessInfo;
        void *name = NULL;
        SIZE_T got = 0;
        add_image(p->lpBaseOfImage, p->hFile);
        printf("create-process, a file %d, a start %d, a TEB %d, debug info %lu at %lu, unicode %u, a pointer to its name %d", p->hFile != NULL, p->lpStartAddress != NULL, p->lpThreadLocalBase != NULL, p->nDebugInfoSize, p->dwDebugInfoFileOffset, p->fUnicode, p->lpImageName != NULL);
        if (p->lpImageName) ReadProcessMemory(p->hProcess, p->lpImageName, &name, sizeof name, &got), printf(", which reads %s", !got ? "nothing" : name ? "a name" : "NULL");
        printf("\n");
        break;
    }
    case EXIT_THREAD_DEBUG_EVENT: printf("exit-thread %lx\n", e->u.ExitThread.dwExitCode); break;
    case EXIT_PROCESS_DEBUG_EVENT: printf("exit-process %lx\n", e->u.ExitProcess.dwExitCode); break;
    case LOAD_DLL_DEBUG_EVENT: {
        const LOAD_DLL_DEBUG_INFO *d = &e->u.LoadDll;
        void *name = NULL;
        SIZE_T got = 0;
        printf("load-dll %s, a pointer to its name %d", images[image_count - 1].name, d->lpImageName != NULL);
        if (d->lpImageName) ReadProcessMemory(it.hProcess, d->lpImageName, &name, sizeof name, &got), printf(", which reads %s", !got ? "nothing" : name ? "a name" : "NULL");
        printf("\n");
        break;
    }
    case UNLOAD_DLL_DEBUG_EVENT: printf("unload-dll %s\n", image_of(e->u.UnloadDll.lpBaseOfDll)); break;
    case OUTPUT_DEBUG_STRING_EVENT: {
        const OUTPUT_DEBUG_STRING_INFO *s = &e->u.DebugString;
        char text[40] = {0}, tail[4] = {0};
        DWORD n = s->nDebugStringLength;
        ReadProcessMemory(it.hProcess, s->lpDebugStringData, text, n < 39 ? n : 39, NULL);
        printf("string, unicode %d, length %lu, ", s->fUnicode, n), put_a(text, -1);
        if (n > 39) ReadProcessMemory(it.hProcess, s->lpDebugStringData + n - 4, tail, 4, NULL), printf(", its last 4 bytes "), put_bytes(tail, 4);
        printf("\n");
        break;
    }
    case RIP_EVENT: printf("rip, error %lu, type %lu\n", e->u.RipInfo.dwError, e->u.RipInfo.dwType); break;
    default: printf("event %lu\n", e->dwDebugEventCode);
    }
}

/// The next event, shown. FALSE: there is none in `ms`.
static BOOL event(DEBUG_EVENT *e, DWORD ms) {
    memset(e, 0, sizeof *e);
    if (!WaitForDebugEvent(e, ms)) {
        DWORD last = GetLastError();
        end_run();
        printf("  no event, error %lu\n", last);
        return FALSE;
    }
    if (!first_process) first_process = e->dwProcessId;
    if (e->dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) processes++;
    if (e->dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) processes--;
    show(e);
    return TRUE;
}
static void go_on(const DEBUG_EVENT *e, DWORD status) {
    if (e->dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) CloseHandle(e->u.CreateProcessInfo.hFile);
    if (e->dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) CloseHandle(e->u.LoadDll.hFile);
    if (!ContinueDebugEvent(e->dwProcessId, e->dwThreadId, status)) {
        DWORD last = GetLastError();
        end_run();
        printf("  not continued, error %lu\n", last);
    }
}
static BOOL is_break(const DEBUG_EVENT *e) {
    DWORD code = e->u.Exception.ExceptionRecord.ExceptionCode;
    return e->dwDebugEventCode == EXCEPTION_DEBUG_EVENT && (code == 0x80000003 || code == 0x4000001F || code == 0x80000004);
}
/// Goes on up to the event `stop`, which is left pending (TRUE), or to the end of
/// the last process, or until nothing comes for `ms`. An exception that is
/// no breakpoint is left to the program.
static BOOL until(DEBUG_EVENT *e, DWORD stop, DWORD ms) {
    for (int k = 0; k < 400 && event(e, ms); k++) {
        if (e->dwDebugEventCode == stop) return TRUE;
        go_on(e, e->dwDebugEventCode != EXCEPTION_DEBUG_EVENT || is_break(e) ? DBG_CONTINUE : DBG_EXCEPTION_NOT_HANDLED);
        if (!processes && e->dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) {
            end_run();
            return FALSE;
        }
    }
    return FALSE;
}
/// From its creation past the initial breakpoint.
static BOOL past_break(DEBUG_EVENT *e) {
    if (!until(e, EXCEPTION_DEBUG_EVENT, 5000)) return FALSE;
    go_on(e, DBG_CONTINUE);
    return TRUE;
}
static void put_nothing_more(void) {
    DEBUG_EVENT e;
    printf("after the end:\n");
    until(&e, 0, 300);
}

// ---------------------------------------------------------------- roles

static DWORD WINAPI returns(void *p) { return (DWORD)(ULONG_PTR)p; }
static DWORD WINAPI waits(void *p) {
    SetEvent(p);
    Sleep(INFINITE);
    return 0;
}
static DWORD WINAPI faults(void *p) {
    (void)p;
    *(volatile int *)0x10 = 1;
    return 0x33;
}

// In functions of their own, as GUARD only sees what a call raises.
static __attribute__((noinline)) void fault_now(void) { *(volatile int *)0x10 = 1; }
static __attribute__((noinline)) void int3_now(void) { __asm__ volatile("int3"); }

static void small_role(void) { ExitProcess(6); }
static void parent_role(void) {
    OutputDebugStringA("a string");
    CloseHandle(CreateThread(NULL, 0, returns, (void *)0x55, 0, NULL));
    Sleep(100);
    FreeLibrary(LoadLibraryA("version.dll"));
    if (start("-small", 0, 0)) WaitForSingleObject(it.hProcess, 8000);
    ExitProcess(7);
}
/// Runs until it is told to go on. The exit code says whether it is debugged.
static void wait_role(void) {
    HANDLE started = CreateEventA(NULL, FALSE, FALSE, NULL);
    CreateThread(NULL, 0, waits, started, 0, NULL);
    WaitForSingleObject(started, 5000);
    SetEvent(named("ready"));
    BOOL told = !WaitForSingleObject(named("go"), 12000);
    ExitProcess((told ? 0x60 : 0x50) | (IsDebuggerPresent() != 0));
}
/// `which` threads that fault, while the first one sleeps.
static void fault_role(void) {
    for (int i = 0; i < which; i++) CloseHandle(CreateThread(NULL, 0, faults, NULL, 0, NULL));
    Sleep(1500);
    ExitProcess(5);
}

// ---------------------------------------------------------------- start, attach

static void started(void) {
    static const struct {
        DWORD flags;
        const char *name;
    } kinds[] = {{DEBUG_PROCESS, "DEBUG_PROCESS"}, {ONLY, "DEBUG_ONLY_THIS_PROCESS"}, {DEBUG_PROCESS | ONLY, "both"}, {CREATE_SUSPENDED | DEBUG_PROCESS, "CREATE_SUSPENDED and DEBUG_PROCESS"}};
    DEBUG_EVENT e;
    printf("%s\n", kinds[which].name);
    if (!start("-parent", 0, kinds[which].flags)) return;
    if (kinds[which].flags & CREATE_SUSPENDED) {
        until(&e, 0, 700);
        P("ResumeThread", ResumeThread(it.hThread)), printf("\n");
    }
    until(&e, 0, 4000);
    put_end(2000);
    put_nothing_more();
}

static void attach(void) { P("DebugActiveProcess", DebugActiveProcess(it.dwProcessId)), printf("\n"); }
static void put_present(void) {
    BOOL present = 7;
    P("CheckRemoteDebuggerPresent", CheckRemoteDebuggerPresent(it.hProcess, &present)), printf(", %d\n", present);
}
static void let_go(void) {
    PL("DebugActiveProcessStop", DebugActiveProcessStop(it.dwProcessId));
    PL("once more", DebugActiveProcessStop(it.dwProcessId));
    put_present();
}
static BOOL running(BOOL other, DWORD flags) {
    HANDLE ready = fresh("ready");
    if (!start_(other, "-wait", 0, flags)) return FALSE;
    if (!(flags & CREATE_SUSPENDED) && WaitForSingleObject(ready, 8000)) printf("it is not ready\n");
    return TRUE;
}

static void attached(void) {
    static const char *const kinds[] = {"to a running process", "to a suspended one, resumed later", "to a suspended one, resumed at once", "let go and attached to again", "let go with the first event pending", "let go before the first event is asked for",
        "DebugBreakProcess", "to a suspended one, let go before it is resumed"};
    BOOL suspended = which == 1 || which == 2 || which == 7;
    DEBUG_EVENT e;
    HANDLE go = fresh("go");
    printf("%s\n", kinds[which]);
    if (!running(FALSE, suspended ? CREATE_SUSPENDED : 0)) return;
    attach();
    put_present();
    if (which == 0) PL("the same thread attaches once more", DebugActiveProcess(it.dwProcessId));
    if (which == 2) PL("ResumeThread", ResumeThread(it.hThread));
    if (which == 4) event(&e, 3000);
    else if (which != 5) until(&e, 0, 700);
    if (which == 1) {
        PL("ResumeThread", ResumeThread(it.hThread));
        until(&e, 0, 700);
    }
    if (which == 6) {
        PL("DebugBreakProcess", DebugBreakProcess(it.hProcess));
        until(&e, 0, 700);
    }
    let_go();
    if (which == 3) {
        attach();
        until(&e, 0, 700);
        let_go();
    }
    if (which == 7) PL("ResumeThread", ResumeThread(it.hThread));
    SetEvent(go);
    put_end(5000);
    put_nothing_more();
}

static void wide(void) {
    static const char *const kinds[] = {"started by a debugger", "attached to", "attached to while suspended", "a breakpoint of its own"};
    DEBUG_EVENT e;
    HANDLE go = fresh("go");
    BOOL wow = 7;
    printf("a program of %d bits, %s\n", sizeof(void *) == 8 ? 32 : 64, kinds[which]);
    if (which == 0 || which == 3) {
        if (!start_(TRUE, which ? "-break" : "-small", 0, ONLY)) return;
        until(&e, 0, 3000);
        put_end(2000);
        return;
    }
    if (!running(TRUE, which == 2 ? CREATE_SUSPENDED : 0)) return;
    P("IsWow64Process", IsWow64Process(it.hProcess, &wow)), printf(", %d\n", wow);
    attach();
    until(&e, 0, 700);
    if (which == 2) {
        PL("ResumeThread", ResumeThread(it.hThread));
        until(&e, 0, 700);
    }
    PL("DebugBreakProcess", DebugBreakProcess(it.hProcess));
    until(&e, 0, 700);
    let_go();
    SetEvent(go);
    put_end(5000);
}
static void break_role(void) {
    GUARD(DebugBreak());
    GUARD(int3_now());
    GUARD(RaiseException(0xE0001234, 0, 0, NULL));
    ExitProcess(8);
}

// ---------------------------------------------------------------- others

static DWORD other_errors[4];
static DWORD WINAPI other_thread(void *p) {
    DEBUG_EVENT e;
    (void)p;
    SetLastError(0);
    other_errors[0] = WaitForDebugEvent(&e, 0) ? 0xFFFF : GetLastError();
    SetLastError(0);
    other_errors[1] = DebugActiveProcess(it.dwProcessId) ? 0xFFFF : GetLastError();
    SetLastError(0);
    other_errors[2] = DebugActiveProcessStop(it.dwProcessId) ? 0xFFFF : GetLastError();
    SetLastError(0);
    other_errors[3] = DebugSetProcessKillOnExit(TRUE) ? 0xFFFF : GetLastError();
    return 0;
}
/// Attaches to the process `which`: the exit code is the error.
static void second_role(void) {
    SetLastError(0);
    ExitProcess(DebugActiveProcess(which) ? 0xFFFF : GetLastError());
}
static void second(void) {
    DEBUG_EVENT e;
    HANDLE go = fresh("go");
    PL("WaitForDebugEvent without a debuggee", WaitForDebugEvent(&e, 0));
    PL("ContinueDebugEvent without one", ContinueDebugEvent(4, 8, DBG_CONTINUE));
    PL("DebugSetProcessKillOnExit without one", DebugSetProcessKillOnExit(FALSE));
    PL("attach to itself", DebugActiveProcess(GetCurrentProcessId()));
    PL("attach to none", DebugActiveProcess(0x7FFFFFF0));
    PL("attach to 0", DebugActiveProcess(0));
    PL("attach to the system", DebugActiveProcess(4));
    if (!start("-small", 0, 0)) return;
    WaitForSingleObject(it.hProcess, 5000);
    PL("attach to one that has ended", DebugActiveProcess(it.dwProcessId));
    PL("DebugBreakProcess of it", DebugBreakProcess(it.hProcess));
    PL("let go of one that is not debugged", DebugActiveProcessStop(GetCurrentProcessId()));
    if (!running(FALSE, 0)) return;
    attach();
    until(&e, 0, 700);
    PROCESS_INFORMATION first = it;
    if (start("-second", first.dwProcessId, 0)) printf("another process attaches: "), put_end(5000);
    it = first;
    CloseHandle(CreateThread(NULL, 0, other_thread, NULL, 0, NULL));
    Sleep(500);
    printf("another thread: wait %lu, attach %lu, stop %lu, kill on exit %lu\n", other_errors[0], other_errors[1], other_errors[2], other_errors[3]);
    let_go();
    if (start("-second", first.dwProcessId, 0)) printf("another process attaches when it is let go: "), put_end(5000);
    it = first;
    SetEvent(go);
    put_end(5000);
}

/// Whether the handles are still those of the debuggee.
static void put_handles(const char *when, HANDLE process, HANDLE thread, HANDLE file, HANDLE dll) {
    DWORD flags;
    printf("%s: the process %d, the thread %d, its file %d, a DLL's %d\n", when, GetProcessId(process) == it.dwProcessId, GetProcessIdOfThread(thread) == it.dwProcessId, GetHandleInformation(file, &flags) != 0, GetHandleInformation(dll, &flags) != 0);
}
static void handles(void) {
    DEBUG_EVENT e;
    HANDLE process = NULL, thread = NULL, file = NULL, dll = NULL, made = NULL, go = fresh("go");
    DWORD made_id = 0;
    printf("%s\n", which ? "let go" : "to the end");
    if (which ? !running(FALSE, 0) : !start("-parent", 0, ONLY)) return;
    if (which) attach();
    // Nothing is closed here.
    for (int k = 0; k < 400 && WaitForDebugEvent(&e, which ? 700 : 4000); k++) {
        if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) process = e.u.CreateProcessInfo.hProcess, thread = e.u.CreateProcessInfo.hThread, file = e.u.CreateProcessInfo.hFile, printf("the handles are CreateProcess's: %d %d\n", process == it.hProcess, thread == it.hThread);
        if (e.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) dll = e.u.LoadDll.hFile;
        if (e.dwDebugEventCode == CREATE_THREAD_DEBUG_EVENT) made = e.u.CreateThread.hThread, made_id = e.dwThreadId;
        BOOL gone = e.dwDebugEventCode == EXIT_THREAD_DEBUG_EVENT && e.dwThreadId == made_id;
        if (gone) printf("a thread's handle at its exit %d", GetThreadId(made) == made_id);
        if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) put_handles("at the exit", process, thread, file, dll);
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
        if (gone) printf(", continued %d\n", GetThreadId(made) == made_id);
        if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) break;
    }
    put_handles(which ? "before" : "continued", process, thread, file, dll);
    if (which) {
        PL("DebugActiveProcessStop", DebugActiveProcessStop(it.dwProcessId));
        put_handles("let go", process, thread, file, dll);
        SetEvent(go);
    }
    put_end(5000);
}

// ---------------------------------------------------------------- answers

static void answers(void) {
    static const struct {
        DWORD status;
        const char *name;
    } kinds[] = {{DBG_TERMINATE_THREAD, "DBG_TERMINATE_THREAD"}, {DBG_TERMINATE_PROCESS, "DBG_TERMINATE_PROCESS"}, {DBG_EXCEPTION_NOT_HANDLED, "DBG_EXCEPTION_NOT_HANDLED"}, {DBG_EXCEPTION_HANDLED, "DBG_EXCEPTION_HANDLED"}, {DBG_CONTINUE, "DBG_CONTINUE"},
        {0x40010001, "DBG_REPLY_LATER"}, {DBG_CONTROL_C, "DBG_CONTROL_C"}, {0x12345, "12345"}, {0, "0"}};
    DEBUG_EVENT e;
    DWORD status = kinds[which].status;
    printf("%s\n", kinds[which].name);
    if (!start("-fault", 1, ONLY) || !past_break(&e) || !until(&e, EXCEPTION_DEBUG_EVENT, 4000)) return;
    PL("another thread's identifier", ContinueDebugEvent(e.dwProcessId, e.dwThreadId + 4, DBG_CONTINUE));
    for (int k = 0; k < 3; k++) {
        P("ContinueDebugEvent", ContinueDebugEvent(e.dwProcessId, e.dwThreadId, status)), printf("\n");
        if (!event(&e, 4000) || e.dwDebugEventCode != EXCEPTION_DEBUG_EVENT) break;
    }
    if (e.dwProcessId) {
        go_on(&e, e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT ? DBG_EXCEPTION_NOT_HANDLED : DBG_CONTINUE);
        if (processes) until(&e, 0, 2500);
    }
    put_end(1000);
}

static void killed(void) {
    static const char *const kinds[] = {"one thread faults, DBG_CONTINUE", "one thread faults, DBG_EXCEPTION_NOT_HANDLED", "four threads fault, DBG_CONTINUE", "four threads fault, DBG_EXCEPTION_NOT_HANDLED", "no event is pending"};
    DEBUG_EVENT e;
    printf("%s\n", kinds[which]);
    if (!start("-fault", which == 4 ? 0 : which < 2 ? 1 : 4, ONLY) || !past_break(&e)) return;
    if (which == 4) until(&e, 0, 300);
    else if (!until(&e, EXCEPTION_DEBUG_EVENT, 4000)) return;
    PL("TerminateProcess", TerminateProcess(it.hProcess, 0x4322));
    if (which < 4) {
        PL("does it end before it is continued", WaitForSingleObject(it.hProcess, 300));
        go_on(&e, which & 1 ? DBG_EXCEPTION_NOT_HANDLED : DBG_CONTINUE);
    }
    until(&e, 0, 1500);
    PL("TerminateProcess again", TerminateProcess(it.hProcess, 0x4323));
    put_end(2000);
    put_nothing_more();
}

// ---------------------------------------------------------------- the debugger ends

typedef struct {
    DWORD process, error;
} Shared;
static Shared *shared(void) {
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, "m11_waves_debug_map");
    return MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 4096);
}
static const char *const ends[] = {"by ExitProcess", "by TerminateProcess", "after DebugSetProcessKillOnExit(FALSE)", "with an event pending", "with an event pending, after DebugSetProcessKillOnExit(FALSE)", "when the debuggee was terminated and its end not reported",
    "with the debuggee's end pending", "with the debuggee's end pending, after DebugSetProcessKillOnExit(FALSE)", "its thread alone"};
static DWORD WINAPI debugger(void *p) {
    DEBUG_EVENT e;
    Shared *s = p;
    BOOL leave = which == 2 || which == 4 || which == 7, own_end = which == 6 || which == 7;
    // Not `until`: nothing is printed here.
    if (!start(own_end ? "-small" : "-wait", 0, ONLY)) return 1;
    while (WaitForDebugEvent(&e, 5000)) {
        if (own_end ? e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT : is_break(&e)) break;
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
    }
    if (leave && !DebugSetProcessKillOnExit(FALSE)) s->error = GetLastError();
    if (which == 5) TerminateProcess(it.hProcess, 0x4321);
    if (which < 3 || which == 8) ContinueDebugEvent(e.dwProcessId, e.dwThreadId, DBG_CONTINUE);
    s->process = it.dwProcessId;
    SetEvent(named("here"));
    WaitForSingleObject(named("end"), 8000);
    return 0;
}
static void middle_role(void) {
    Shared *s = shared();
    if (which == 8) {
        WaitForSingleObject(CreateThread(NULL, 0, debugger, s, 0, NULL), 12000);
        SetEvent(named("thread"));
        WaitForSingleObject(named("last"), 8000);
    } else {
        debugger(s);
        if (which == 1) TerminateProcess(SELF, 0x22);
    }
    ExitProcess(0x21);
}
static void dies(void) {
    Shared *s = shared();
    HANDLE here = fresh("here"), end = fresh("end"), go = fresh("go"), thread = fresh("thread"), last = fresh("last");
    printf("%s\n", ends[which]);
    if (!start("-middle", which, 0)) return;
    if (WaitForSingleObject(here, 8000)) printf("no debuggee\n");
    HANDLE debuggee = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_INFORMATION | PROCESS_TERMINATE, FALSE, s->process);
    printf("opened %d, kill on exit's error %lu\n", debuggee != NULL, s->error);
    SetEvent(end);
    if (which == 8) {
        WaitForSingleObject(thread, 5000);
        PL("the debuggee once the thread is gone", WaitForSingleObject(debuggee, 1000));
        SetEvent(last);
    }
    printf("the debugger: "), put_end(5000);
    P("the debuggee", WaitForSingleObject(debuggee, 1000)), printf("\n");
    SetEvent(go);
    it.hProcess = debuggee;
    printf("the debuggee: "), put_end(5000);
}

// ---------------------------------------------------------------- buffers

F(NTSTATUS NTAPI, NtWaitForDebugEvent, (HANDLE, BOOLEAN, LARGE_INTEGER *, void *));
F(HANDLE NTAPI, DbgUiGetThreadDebugObject, (void));
static void buffers(void) {
    static const char *const kinds[] = {"NtWaitForDebugEvent into a page to read", "NtWaitForDebugEvent into nothing", "NtWaitForDebugEvent across into a page to read", "WaitForDebugEvent into a page to read", "WaitForDebugEvent into nothing", "NtWaitForDebugEvent with a time that cannot be read"};
    DEBUG_EVENT e;
    BYTE *page = VirtualAlloc(NULL, 0x2000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    LARGE_INTEGER limit = {.QuadPart = -20000000};
    DWORD old;
    if (!HAS(nt, NtWaitForDebugEvent) || !HAS(nt, DbgUiGetThreadDebugObject)) return;
    printf("%s\n", kinds[which]);
    VirtualProtect(page + 0x1000, 0x1000, PAGE_READONLY, &old);
    if (!start("-small", 0, ONLY)) return;
    HANDLE object = pDbgUiGetThreadDebugObject();
    if (which == 3) PL("the wait", WaitForDebugEvent((DEBUG_EVENT *)(page + 0x1000), 2000));
    else if (which == 4) PL("the wait", WaitForDebugEvent(NULL, 2000));
    else XL("the wait", pNtWaitForDebugEvent(object, FALSE, which == 5 ? BAD_POINTER : (void *)&limit, which == 0 ? page + 0x1000 : which == 1 ? NULL : which == 2 ? page + 0x1000 - 8 : page));
    // An event that was taken has to be continued before the next one comes.
    BOOL first = event(&e, 700);
    if (!first) {
        PL("the first event is continued unseen", ContinueDebugEvent(it.dwProcessId, it.dwThreadId, DBG_CONTINUE));
        first = event(&e, 700);
    }
    if (first) go_on(&e, DBG_CONTINUE), until(&e, 0, 1500);
    put_end(1000);
}

// ---------------------------------------------------------------- strings

static BYTE *being_debugged(void) { return (BYTE *)NtCurrentTeb()->ProcessEnvironmentBlock + 2; }
static void hidden_role(void) {
    DWORD seen = 0;
    if (which) *being_debugged() = 0;
    if (IsDebuggerPresent()) seen |= 1;
    GUARD(RaiseException(0xE0001234, 0, 0, NULL));
    if (raised) seen |= 2;
    OutputDebugStringA("after the exception");
    GUARD(fault_now());
    if (raised) seen |= 4;
    GUARD(DebugBreak());
    if (raised) seen |= 8;
    GUARD(int3_now());
    if (raised) seen |= 0x10;
    *being_debugged() = 1;
    GUARD(RaiseException(0xE0001235, 0, 0, NULL));
    if (raised) seen |= 0x20;
    ExitProcess(seen);
}
static void hidden(void) {
    DEBUG_EVENT e;
    printf("BeingDebugged %s\n", which ? "cleared by the program" : "left alone");
    if (!start("-hidden", which, ONLY) || !past_break(&e)) return;
    until(&e, 0, 3000);
    put_end(1000);
}

static DWORD codes[16];
static int code_count;
static LONG CALLBACK note(EXCEPTION_POINTERS *p) {
    if (code_count < COUNT(codes)) codes[code_count++] = p->ExceptionRecord->ExceptionCode;
    return EXCEPTION_CONTINUE_SEARCH;
}
static void put_codes(void) {
    printf(", exceptions seen");
    for (int i = 0; i < code_count; i++) printf(" %lx", codes[i]);
    printf(code_count ? "\n" : " none\n");
    code_count = 0;
}
F(ULONG __cdecl, DbgPrint, (const char *, ...));
F(ULONG __cdecl, DbgPrintEx, (ULONG, ULONG, const char *, ...));
F(NTSTATUS NTAPI, NtQueryDebugFilterState, (ULONG, ULONG));
F(NTSTATUS NTAPI, NtSetDebugFilterState, (ULONG, ULONG, BOOLEAN));
static void alone(void) {
    if (!HAS(nt, DbgPrint) || !HAS(nt, DbgPrintEx)) return;
    AddVectoredExceptionHandler(1, note);
    P("OutputDebugStringA", (OutputDebugStringA("nobody hears"), 0)), put_codes();
    P("OutputDebugStringW", (OutputDebugStringW(L"nobody hears"), 0)), put_codes();
    P("OutputDebugStringA of NULL", (OutputDebugStringA(NULL), 0)), put_codes();
    P("OutputDebugStringW of NULL", (OutputDebugStringW(NULL), 0)), put_codes();
    P("OutputDebugStringA of nothing", (OutputDebugStringA(""), 0)), put_codes();
    X("DbgPrint", pDbgPrint("nobody hears\n")), put_codes();
    X("DbgPrintEx", pDbgPrintEx(77, 0, "nobody hears\n")), put_codes();
    *being_debugged() = 1;
    printf("BeingDebugged set by the program:\n");
    P("OutputDebugStringA", (OutputDebugStringA("nobody hears"), 0)), put_codes();
    X("DbgPrint", pDbgPrint("nobody hears\n")), put_codes();
    *being_debugged() = 0;
}

static const int lengths[] = {0, 1, 255, 256, 257, 509, 510, 511, 512, 513, 514, 1000, 4000};
static void print_role(void) {
    static char text[70001];
    ULONG all = 0;
    HAS(nt, DbgPrint), HAS(nt, DbgPrintEx);
    memset(text, 'x', 70000);
    if (which == 0) {
        for (int i = 0; i < COUNT(lengths); i++) text[lengths[i]] = 0, all |= pDbgPrint("%s", text), text[lengths[i]] = 'x';
        text[600] = 0;
        all |= pDbgPrint(text);
        text[600] = 'x', text[599] = '\n', text[600] = 0;
        all |= pDbgPrint("%s", text);
    } else if (which == 1) {
        static const int sizes[] = {0, 511, 512, 4094, 4095, 4096, 32766, 32767, 32768, 65533, 65534, 65535, 65536, 65537, 70000};
        for (int i = 0; i < COUNT(sizes); i++) text[sizes[i]] = 0, OutputDebugStringA(text), text[sizes[i]] = 'x';
    } else {
        static const ULONG components[] = {0, 77, 101, 5, 1000, 0xFFFFFFFF};
        static const ULONG levels[] = {0, 1, 2, 3, 31, 1u << 5, 0x80000001, 0x80000008, 0xFFFFFFFF};
        for (int i = 0; i < COUNT(components); i++)
            for (int k = 0; k < COUNT(levels); k++) {
                ULONG r = pDbgPrintEx(components[i], levels[k], "component %lx, level %lx", components[i], levels[k]);
                if (r) sprintf(text, "component %lx, level %lx: result %lx", components[i], levels[k], r), OutputDebugStringA(text);
            }
    }
    ExitProcess(all);
}
static void print(void) {
    DEBUG_EVENT e;
    if (which < 3) {
        printf("%s\n", which == 0 ? "DbgPrint of 0, 1, 255 to 257, 509 to 514, 1000, 4000, and 600 as the format, and with a line's end" : which == 1 ? "OutputDebugStringA of 0, 511, 512, 4094 to 4096, 32766 to 32768, 65533 to 65537, 70000" : "DbgPrintEx: what is shown, and results that are not 0");
        if (!start("-print", which, ONLY) || !past_break(&e)) return;
        until(&e, 0, 3000);
        put_end(1000);
        return;
    }
    // Runs of components with the same answers: errors, warnings, traces,
    // information, level 31, and a mask of bit 0.
    static const ULONG levels[] = {0, 1, 2, 3, 31, 0x80000001, 0xFFFFFFFF};
    ULONG before[7], now[7];
    int from = 0;
    if (!HAS(nt, NtQueryDebugFilterState) || !HAS(nt, NtSetDebugFilterState)) return;
    for (int c = 0; c <= 2000; c++) {
        for (int k = 0; k < 7; k++) now[k] = (ULONG)pNtQueryDebugFilterState(c, levels[k]);
        if (c && (c == 2000 || memcmp(before, now, sizeof now))) {
            printf("components %d to %d:", from, c - 1);
            for (int k = 0; k < 7; k++) printf(" %lx", before[k]);
            printf("\n");
            from = c;
        }
        memcpy(before, now, sizeof now);
    }
    printf("component ffffffff:");
    for (int k = 0; k < 7; k++) printf(" %lx", (ULONG)pNtQueryDebugFilterState(0xFFFFFFFF, levels[k]));
    // To what it is already.
    X("\na filter set as it is", pNtSetDebugFilterState(77, 0, pNtQueryDebugFilterState(77, 0) == 1));
    XL("; of a component there is not", pNtSetDebugFilterState(100000, 0, TRUE));
}

// ---------------------------------------------------------------- memory

static void put_copy(const char *what, HANDLE p, char *there, char *here, SIZE_T size) {
    SIZE_T read = 0x77, written = 0x77;
    printf("%s, %llx bytes", what, (unsigned long long)size);
    P(": read", ReadProcessMemory(p, there, here, size, &read)), printf(", %llx;", (unsigned long long)read);
    P(" write", WriteProcessMemory(p, there, here, size, &written)), printf(", %llx\n", (unsigned long long)written);
}
static void memory(void) {
    // Three pages: to write, to read, and none.
    DWORD old;
    DEBUG_EVENT e;
    // The other process stands at its first event.
    if (!start("-small", 0, ONLY) || !event(&e, 5000)) return;
    for (int own = 1; own >= 0; own--) {
        HANDLE p = own ? SELF : it.hProcess;
        char *far_ = VirtualAllocEx(p, NULL, 0x3000, MEM_RESERVE, PAGE_READWRITE);
        VirtualAllocEx(p, far_, 0x2000, MEM_COMMIT, PAGE_READWRITE);
        VirtualProtectEx(p, far_ + 0x1000, 0x1000, PAGE_READONLY, &old);
        char *near_ = VirtualAlloc(NULL, 0x3000, MEM_RESERVE, PAGE_READWRITE);
        VirtualAlloc(near_, 0x2000, MEM_COMMIT, PAGE_READWRITE);
        VirtualProtect(near_ + 0x1000, 0x1000, PAGE_READONLY, &old);
        char *end = VirtualAlloc(NULL, 0x20000, MEM_RESERVE, PAGE_READWRITE);
        VirtualAlloc(end, 0x10000, MEM_COMMIT, PAGE_READWRITE);
        printf("%s\n", own ? "its own memory" : "another process's");
        put_copy("good", p, far_, near_, 16);
        put_copy("none", p, far_, near_, 0);
        put_copy("none at a bad address", p, BAD_POINTER, near_, 0);
        put_copy("a bad address there", p, BAD_POINTER, near_, 16);
        put_copy("NULL there", p, NULL, near_, 16);
        put_copy("a reserved page there", p, far_ + 0x2000, near_, 16);
        put_copy("a page to read there", p, far_ + 0x1000, near_, 16);
        put_copy("across into a page to read there", p, far_ + 0xFF0, near_, 32);
        put_copy("across into a reserved page there", p, far_ + 0x1FF0, near_, 32);
        put_copy("a bad address here", p, far_, BAD_POINTER, 16);
        put_copy("NULL here", p, far_, NULL, 16);
        put_copy("a page to read here", p, far_, near_ + 0x1000, 16);
        put_copy("across into a page to read here", p, far_, near_ + 0xFF0, 32);
        put_copy("across into a reserved page here", p, far_, near_ + 0x1FF0, 32);
        put_copy("both bad", p, BAD_POINTER, BAD_POINTER, 16);
        put_copy("a long one across the end here", p, far_, end + 0xF800, 0x1800);
        put_copy("more than there can be", p, far_, near_, (SIZE_T)-1);
        put_copy("an address past the user's", p, (char *)(ULONG_PTR)0xFFFFFFFFFFFF0000, near_, 16);
        VirtualProtectEx(p, far_, 0x1000, PAGE_EXECUTE_READ, &old);
        PL("write to code", WriteProcessMemory(p, far_, near_, 16, NULL));
        MEMORY_BASIC_INFORMATION m = {0};
        VirtualQueryEx(p, far_, &m, sizeof m), printf("its protection then %lx\n", m.Protect);
        VirtualProtectEx(p, far_, 0x1000, PAGE_NOACCESS, &old);
        put_copy("a page without access there", p, far_, near_, 16);
        VirtualProtectEx(p, far_, 0x1000, PAGE_READWRITE | PAGE_GUARD, &old);
        put_copy("a guard page there", p, far_, near_, 16);
        VirtualQueryEx(p, far_, &m, sizeof m), printf("its protection then %lx\n", m.Protect);
    }
    put_copy("no process", NULL, BAD_POINTER, BAD_POINTER, 16);
    HANDLE weak = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, it.dwProcessId);
    put_copy("without the right", weak, BAD_POINTER, BAD_POINTER, 16);
    TerminateProcess(it.hProcess, 0);
}

// ---------------------------------------------------------------- snapshots

typedef struct {
    ULONG flags, count;
    void *next;
    MEMORY_BASIC_INFORMATION entries[8];
} Bulk;
F(NTSTATUS NTAPI, NtPssCaptureVaSpaceBulk, (HANDLE, void *, Bulk *, SIZE_T, SIZE_T *));

static void put_capture(const char *what, HANDLE p, DWORD flags) {
    HPSS s = NULL;
    printf("%s %08lx", what, flags);
    X("", PssCaptureSnapshot(p, (PSS_CAPTURE_FLAGS)flags, CONTEXT_FULL, &s));
    if (s) {
        printf(", made");
        X(", freed", PssFreeSnapshot(SELF, s));
    }
    printf("\n");
}
static void snapshots(void) {
    if (which == 0) {
        for (int bit = 0; bit < 32; bit++) put_capture("self, the flag", SELF, 1ul << bit);
        put_capture("self, the flags", SELF, 0);
        put_capture("self, handles and names", SELF, 0x4 | 0x8);
        put_capture("self, all of handles", SELF, 0x4 | 0x8 | 0x10 | 0x20 | 0x40);
        put_capture("self, threads and contexts", SELF, 0x80 | 0x100);
        put_capture("self, extended contexts", SELF, 0x80 | 0x100 | 0x200);
        put_capture("self, regions and sections", SELF, 0x800 | 0x1000);
        put_capture("self, a clone and threads", SELF, 0x1 | 0x80);
        put_capture("no process", NULL, 0);
        XL("no place for it", PssCaptureSnapshot(SELF, PSS_CAPTURE_NONE, 0, NULL));
    } else if (which == 1) {
        if (!running(FALSE, 0)) return;
        for (int bit = 0; bit < 32; bit++) put_capture("another, the flag", it.hProcess, 1ul << bit);
        HPSS s = NULL;
        X("another", PssCaptureSnapshot(it.hProcess, PSS_CAPTURE_THREADS, 0, &s));
        X(", freed through it", PssFreeSnapshot(it.hProcess, s)), XL(", freed", PssFreeSnapshot(SELF, s));
        TerminateProcess(it.hProcess, 0);
    } else if (which == 2) {
        HPSS s = NULL;
        HPSSWALK w = NULL;
        PSS_VA_SPACE_ENTRY v;
        PSS_VA_SPACE_INFORMATION info = {0};
        int n = 0, free_ = 0, reserved = 0, gaps = 0;
        DWORD r;
        char *end = NULL;
        VirtualAlloc(NULL, 0x10000, MEM_RESERVE, PAGE_READWRITE);
        XL("the regions", PssCaptureSnapshot(SELF, PSS_CAPTURE_VA_SPACE, 0, &s));
        XL("a marker", PssWalkMarkerCreate(NULL, &w));
        while (!(r = PssWalkSnapshot(s, PSS_WALK_VA_SPACE, w, &v, sizeof v)) && ++n < 100000) {
            free_ += v.State == MEM_FREE, reserved += v.State == MEM_RESERVE, gaps += v.BaseAddress != end;
            if (v.State == MEM_FREE && free_ == 1) printf("the first free one: protection %lx, type %lx, an allocation base %d\n", v.Protect, v.Type, v.AllocationBase != NULL);
            end = (char *)v.BaseAddress + v.RegionSize;
        }
        X("the information", PssQuerySnapshot(s, PSS_QUERY_VA_SPACE_INFORMATION, &info, sizeof info));
        printf(", as many as were walked %d, free ones %d, reserved ones %d, without gaps %d, the walk's end %lu\n", info.RegionCount == (DWORD)n, free_ != 0, reserved != 0, !gaps, r);
        PssWalkMarkerFree(w), PssFreeSnapshot(SELF, s);
    } else {
        Bulk b;
        SIZE_T got;
        if (!HAS(nt, NtPssCaptureVaSpaceBulk)) return;
        static const ULONG flags[] = {0, 1, 2, 3, 4, 0x80000000};
        static const SIZE_T sizes[] = {0, 8, offsetof(Bulk, entries), offsetof(Bulk, entries) + 8, offsetof(Bulk, entries) + sizeof(MEMORY_BASIC_INFORMATION), offsetof(Bulk, entries) + sizeof(MEMORY_BASIC_INFORMATION) + 8, sizeof b};
        for (int i = 0; i < COUNT(flags) + COUNT(sizes); i++) {
            BOOL by_size = i >= COUNT(flags);
            SIZE_T size = by_size ? sizes[i - COUNT(flags)] : sizeof b;
            memset(&b, 0, sizeof b);
            b.flags = by_size ? 1 : flags[i], got = 0x7777;
            printf("flags %lx, room for the head and %lld bytes", b.flags, (long long)size - (long long)offsetof(Bulk, entries));
            X("", pNtPssCaptureVaSpaceBulk(SELF, NULL, &b, size, &got));
            printf(", count %lu, flags %lx, a next address %d, the length %s\n", b.count, b.flags, b.next != NULL, got == 0x7777 ? "left alone" : got == offsetof(Bulk, entries) + b.count * sizeof *b.entries ? "of the entries" : got == size ? "of the buffer" : "another");
        }
        b.flags = 1;
        XL("no buffer", pNtPssCaptureVaSpaceBulk(SELF, NULL, NULL, sizeof b, &got));
        XL("a buffer that is none", pNtPssCaptureVaSpaceBulk(SELF, NULL, BAD_POINTER, sizeof b, &got));
        XL("no length", pNtPssCaptureVaSpaceBulk(SELF, NULL, &b, sizeof b, NULL));
        XL("no process", pNtPssCaptureVaSpaceBulk(NULL, NULL, &b, sizeof b, &got));
        // The whole address space, piece by piece.
        void *at = NULL;
        int n = 0, free_ = 0;
        NTSTATUS s;
        do {
            memset(&b, 0, sizeof b), b.flags = 1;
            s = pNtPssCaptureVaSpaceBulk(SELF, at, &b, sizeof b, &got);
            for (ULONG i = 0; i < b.count && i < 8; i++) free_ += b.entries[i].State == MEM_FREE;
            at = b.next, n++;
        } while (s >= 0 && at && n < 10000);
        printf("to the end: more than one piece %d, free ones %d, the last status %lx\n", n > 1, free_ != 0, (ULONG)s);
        b.flags = 1, b.count = 77;
        X("past the user's addresses", pNtPssCaptureVaSpaceBulk(SELF, (void *)(ULONG_PTR)0xFFFFFFFFFFFF0000, &b, sizeof b, &got)), printf(", count %lu\n", b.count);
    }
}

// ---------------------------------------------------------------- tokens

static void restricted(void) {
    static BYTE all[16];
    SID_IDENTIFIER_AUTHORITY world = SECURITY_WORLD_SID_AUTHORITY;
    HANDLE own = NULL, made;
    PSID everyone = NULL;
    void *const lists[] = {NULL, BAD_POINTER, VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_READWRITE), (void *)(ULONG_PTR)0xFFFFFFFFFFFF0000, all};
    static const char *const names[] = {"NULL", "a bad pointer", "a reserved page", "past the user's addresses", "zeros"};
    PL("the token", OpenProcessToken(SELF, TOKEN_ALL_ACCESS, &own));
    for (int count = 0; count < 2; count++)
        for (int i = 0; i < COUNT(lists); i++) {
            printf("%d from %s", count, names[i]);
            made = NULL;
            P(": SIDs to deny", CreateRestrictedToken(own, 0, count, lists[i], 0, NULL, 0, NULL, &made)), printf(", made %d;", made != NULL);
            made = NULL;
            P(" privileges", CreateRestrictedToken(own, 0, 0, NULL, count, lists[i], 0, NULL, &made)), printf(", made %d;", made != NULL);
            made = NULL;
            P(" SIDs to restrict", CreateRestrictedToken(own, 0, 0, NULL, 0, NULL, count, lists[i], &made)), printf(", made %d\n", made != NULL);
        }
    AllocateAndInitializeSid(&world, 1, SECURITY_WORLD_RID, 0, 0, 0, 0, 0, 0, 0, &everyone);
    SID_AND_ATTRIBUTES one[2] = {{everyone, 0}, {BAD_POINTER, 0}};
    made = NULL;
    P("a good SID and a bad one", CreateRestrictedToken(own, 0, 2, one, 0, NULL, 0, NULL, &made)), printf(", made %d\n", made != NULL);
    P("more than there can be", CreateRestrictedToken(own, 0, 0x10000000, one, 0, NULL, 0, NULL, &made)), printf("\n");
    P("a good one, no place for the token", CreateRestrictedToken(own, 0, 1, one, 0, NULL, 0, NULL, NULL)), printf("\n");
    P("a good one, a bad place for the token", CreateRestrictedToken(own, 0, 1, one, 0, NULL, 0, NULL, BAD_POINTER)), printf("\n");
}

int main(int argc, char **argv) {
    static const Section s[] = {{"start", started, 4, 20}, {"attach", attached, 8, 20}, {"wide", wide, 4, 20}, {"second", second, 0, 30}, {"handles", handles, 2, 20}, {"answers", answers, 9, 20}, {"killed", killed, 5, 20}, {"dies", dies, 9, 25},
        {"buffers", buffers, 6, 20}, {"hidden", hidden, 2, 20}, {"alone", alone, 0, 20}, {"memory", memory, 0, 20}, {"print", print, 4, 20}, {"snapshots", snapshots, 4, 25}, {"restricted", restricted, 0, 20},
        // What the sections start.
        {"-small", small_role}, {"-parent", parent_role}, {"-wait", wait_role}, {"-fault", fault_role}, {"-break", break_role}, {"-second", second_role}, {"-middle", middle_role}, {"-hidden", hidden_role}, {"-print", print_role}};
    return main_of("m11_waves_debug_probe", s, COUNT(s), argc, argv);
}
