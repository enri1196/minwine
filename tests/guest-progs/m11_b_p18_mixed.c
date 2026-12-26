// level: crt
//
// M11, D1326, self-checking (D49, oracle = no): a 64-bit debugger of a 32-bit
// debuggee, `m11_b_p18_wow64_control.exe` as its `target`. Its events, the
// WOW64 exception codes (STATUS_WX86_BREAKPOINT, STATUS_WX86_SINGLE_STEP),
// Wow64GetThreadContext and Wow64SetThreadContext, and its 32-bit PEB. The
// functions are Learn's, the codes ntstatus.h's; that such a debuggee has one
// initial breakpoint here, where Windows has two, is a limit of D1326.
#include "m11_b_p18.h"

#define WX86_BREAKPOINT 0x4000001F
#define WX86_SINGLE_STEP 0x4000001E

int main(void) {
    DEBUG_EVENT e;
    char exe[MAX_PATH];
    GetModuleFileNameA(NULL, exe, MAX_PATH);
    strcpy(strrchr(exe, '\\') + 1, "m11_b_p18_wow64_control.exe");
    check("start", start_exe(exe, "target", DEBUG_ONLY_THIS_PROCESS));
    if (!until(&e, CREATE_PROCESS_DEBUG_EVENT)) return 1;
    BOOL wow = FALSE;
    check("is-wow64", IsWow64Process(e.u.CreateProcessInfo.hProcess, &wow) && wow);
    char *image = e.u.CreateProcessInfo.lpBaseOfImage;
    DWORD entry = (DWORD)(ULONG_PTR)e.u.CreateProcessInfo.lpStartAddress;
    check("low", (ULONG_PTR)image < 0x100000000 && entry > (DWORD)(ULONG_PTR)image);
    IMAGE_DOS_HEADER dos;
    IMAGE_NT_HEADERS32 nt;
    check("headers", ReadProcessMemory(child_.hProcess, image, &dos, sizeof dos, NULL) &&
                         ReadProcessMemory(child_.hProcess, image + dos.e_lfanew, &nt, sizeof nt, NULL) &&
                         nt.FileHeader.Machine == IMAGE_FILE_MACHINE_I386);
    CloseHandle(e.u.CreateProcessInfo.hFile);

    // A breakpoint at the entry point, which runs after the initial one.
    BYTE was = 0, int3 = 0xCC;
    char *at = (char *)(ULONG_PTR)entry;
    check("patch", ReadProcessMemory(child_.hProcess, at, &was, 1, NULL) &&
                       WriteProcessMemory(child_.hProcess, at, &int3, 1, NULL));
    go_on(&e, DBG_CONTINUE);
    if (!until(&e, EXCEPTION_DEBUG_EVENT)) return 1;
    check("initial", exception_is(&e, WX86_BREAKPOINT, 1));
    go_on(&e, DBG_CONTINUE);
    if (!until(&e, EXCEPTION_DEBUG_EVENT)) return 1;
    check("entry", exception_is(&e, WX86_BREAKPOINT, 1) && e.u.Exception.ExceptionRecord.ExceptionAddress == at);

    WOW64_CONTEXT c = {.ContextFlags = WOW64_CONTEXT_FULL};
    check("wow64-context", Wow64GetThreadContext(child_.hThread, &c));
    is("eip", c.Eip, entry + 1);
    is("cs", c.SegCs, 0x23);
    CONTEXT wide = {.ContextFlags = CONTEXT_CONTROL};
    SetLastError(0);
    check("wide-context", GetThreadContext(child_.hThread, &wide));
    c.Eip = entry;
    c.EFlags |= 0x100;
    WriteProcessMemory(child_.hProcess, at, &was, 1, NULL);
    check("wow64-set", Wow64SetThreadContext(child_.hThread, &c));
    go_on(&e, DBG_CONTINUE);
    check("step", next(&e) && exception_is(&e, WX86_SINGLE_STEP, 1) &&
                      (char *)e.u.Exception.ExceptionRecord.ExceptionAddress > at);
    WOW64_CONTEXT own = {.ContextFlags = WOW64_CONTEXT_FULL};
    check("own-has-none", !Wow64GetThreadContext(GetCurrentThread(), &own));
    check("terminate", TerminateProcess(child_.hProcess, 0x1234));
    go_on(&e, DBG_CONTINUE);
    if (!until(&e, EXIT_PROCESS_DEBUG_EVENT)) return 1;
    is("exit-event", e.u.ExitProcess.dwExitCode, 0x1234);
    go_on(&e, DBG_CONTINUE);
    is("exit", finish(), 0x1234);
    printf("failures: %d\n", failures);
    return failures != 0;
}
