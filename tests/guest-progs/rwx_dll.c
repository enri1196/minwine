// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin -Wl,--image-base=0x140000000
// D98: a DLL with a writable and executable section. Its preferred base is
// k32_rwx.exe's fixed base, so the loader always relocates it. The W+X
// section holds code, an absolute pointer to it (a base relocation) and
// code calling an import through the IAT.
#include <windows.h>

// `.section name, "xw"`: code, readable, writable and executable.
__asm__(".section .rwx,\"xw\"\n"
        ".globl rwx_dll_code\n"
        "rwx_dll_code:\n"
        "    movl $1, %eax\n" // B8 imm32: the immediate is at +1
        "    ret\n"
        ".globl rwx_dll_pid\n"
        "rwx_dll_pid:\n"
        "    subq $40, %rsp\n"
        "    callq *__imp_GetCurrentProcessId(%rip)\n"
        "    addq $40, %rsp\n"
        "    ret\n"
        ".p2align 3\n"
        ".globl rwx_dll_ptr\n"
        "rwx_dll_ptr:\n"
        "    .quad rwx_dll_code\n"
        ".text\n");

int rwx_dll_code(void);
DWORD rwx_dll_pid(void);
extern int (*rwx_dll_ptr)(void);

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance; (void)reason; (void)reserved;
    return TRUE;
}

/// Calls the W+X code through the relocated pointer.
__declspec(dllexport) int rwx_dll_call(void) { return rwx_dll_ptr(); }

/// Does the relocated pointer point at the code?
__declspec(dllexport) int rwx_dll_ptr_ok(void) { return rwx_dll_ptr == rwx_dll_code; }

__declspec(dllexport) void *rwx_dll_code_address(void) { return (void *)rwx_dll_code; }

/// Calls GetCurrentProcessId from the W+X section.
__declspec(dllexport) DWORD rwx_dll_call_import(void) { return rwx_dll_pid(); }

/// Rewrites the code's immediate in place.
__declspec(dllexport) BOOL rwx_dll_patch(int v) {
    volatile unsigned char *imm = (unsigned char *)rwx_dll_code + 1;
    for (int i = 0; i < 4; i++)
        imm[i] = (unsigned char)(v >> (8 * i));
    return FlushInstructionCache(GetCurrentProcess(), (void *)rwx_dll_code, 6);
}
