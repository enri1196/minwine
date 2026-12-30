// arch: x86
// level: crt
//
// M11 WoW64 (D1642): who calls a 32-bit thread's start routine: kernel32, and
// ntdll above it. The 32-bit form of m11_thread_entry.c's thread. Self-checking
// (oracle = no): "FAIL" and the exit code. No addresses.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

static int is_in(const void *address, const char *module) {
    HMODULE in;
    DWORD how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    return GetModuleHandleExA(how, address, &in) && in == GetModuleHandleA(module);
}

// The routine's return address, its parameter and the frame of its caller.
__attribute__((used)) static void __cdecl body(void *back, void *parameter, void **ebp) {
    check("the caller is in kernel32", is_in(back, "kernel32.dll"));
    check("its caller is in ntdll", is_in(ebp[1], "ntdll.dll"));
    check("the parameter is the one given", parameter == (void *)&fails);
}

__attribute__((naked)) static DWORD WINAPI thread(void *parameter) {
    __asm__("pushl %ebp\n"
            "pushl 8(%esp)\n"
            "pushl 8(%esp)\n"
            "call _body\n"
            "addl $12, %esp\n"
            "movl $7, %eax\n"
            "ret $4\n");
}

int main(void) {
    DWORD code = 0;
    HANDLE t = CreateThread(NULL, 0, thread, &fails, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    check("the thread's exit code is the routine's result", code == 7);
    return fails;
}
