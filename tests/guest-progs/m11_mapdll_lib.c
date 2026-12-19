// level: crt
// output: dll
//
// The DLL m11_mapdll_probe maps (D978): a leaf with no unwind entry that
// faults, called from a function whose own unwind entry names a
// language-specific handler, as runtime.dll in the PS PC SDK's packer has
// them (runtime.dll+0x1733e0 called from +0x109190). The handler resumes
// the caller after the call with RAX = 1, so `mapdll_outer` returns 1 when
// the handler ran. All three are position independent and use no import,
// so a view mapped at any base runs them without the loader.
#include <windows.h>

__asm__(".intel_syntax noprefix\n"
        ".text\n"
        ".globl mapdll_leaf\n"
        "mapdll_leaf:\n"
        "  xor eax, eax\n"
        "  mov eax, [rax]\n"
        "  ret\n"
        ".globl mapdll_handler\n"
        ".def mapdll_handler; .scl 2; .type 32; .endef\n"
        "mapdll_handler:\n"
        // CONTEXT: Rax at 0x78, Rsp at 0x98, Rip at 0xF8. The fault is in
        // the leaf, whose return address is at [Rsp]: drop it and resume
        // after the call with RAX = 1.
        "  lea rax, [rip + mapdll_resume]\n"
        "  mov [r8 + 0xF8], rax\n"
        "  add qword ptr [r8 + 0x98], 8\n"
        "  mov qword ptr [r8 + 0x78], 1\n"
        "  xor eax, eax\n"
        "  ret\n"
        ".globl mapdll_outer\n"
        ".def mapdll_outer; .scl 2; .type 32; .endef\n"
        ".seh_proc mapdll_outer\n"
        "mapdll_outer:\n"
        "  push rbp\n"
        "  .seh_pushreg rbp\n"
        "  sub rsp, 0x30\n"
        "  .seh_stackalloc 0x30\n"
        "  .seh_endprologue\n"
        "  .seh_handler mapdll_handler, @except\n"
        "  call mapdll_leaf\n"
        "  xor eax, eax\n"
        "  jmp 1f\n"
        "mapdll_resume:\n"
        "1:\n"
        "  add rsp, 0x30\n"
        "  pop rbp\n"
        "  ret\n"
        ".seh_endproc\n"
        ".section .drectve\n"
        ".ascii \" -export:mapdll_outer\"\n"
        ".text\n"
        ".att_syntax\n");

int mapdll_outer(void);
__declspec(dllexport) int mapdll_entry(void) {
    return mapdll_outer();
}

BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, LPVOID r) {
    (void)h;
    (void)reason;
    (void)r;
    return TRUE;
}
