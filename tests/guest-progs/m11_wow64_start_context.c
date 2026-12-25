// arch: x86
// level: crt
//
// M11 WoW64 (D1191): the registers of a 32-bit thread created suspended,
// before it has run, with GetThreadContext, SetThreadContext and their
// Wow64 names; what the thread then starts with. The 32-bit form of
// m11_start_context.c. Self-checking (oracle = no): "FAIL" and the exit code.
// "observe" lines print what D1191 infers. In native run 51756426351 a thread
// did not start with all that was set, without saying with what: the lines
// "starts with ..." ask again, one by one. No addresses.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

#define PARTS (CONTEXT_FULL | CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS)

// The registers a thread's routine is entered with.
static volatile struct {
    DWORD edi, esi, esp, param, mxcsr; // 0, 4, 8, 12, 16
    WORD cw;                           // 20
    WORD data;                         // 22
    LONG runs; // 24
} seen;

DWORD WINAPI routine(void *);
void landed(void);
__asm__(".text\n"
        ".globl _routine@4\n"
        "_routine@4:\n"
        "    mov 4(%esp), %eax\n"
        "    mov %eax, _seen+12\n"
        "    mov %edi, _seen\n"
        "    mov %esi, _seen+4\n"
        "    mov %esp, _seen+8\n"
        "    stmxcsr _seen+16\n"
        "    fnstcw _seen+20\n"
        // The 64 bytes at EDI, if it is not 0: the count of right ones.
        "    xor %ecx, %ecx\n"
        "    test %edi, %edi\n"
        "    jz 2f\n"
        "1:  lea 0xA0(%ecx), %edx\n"
        "    cmp %dl, (%edi,%ecx)\n"
        "    jne 2f\n"
        "    inc %ecx\n"
        "    cmp $64, %ecx\n"
        "    jne 1b\n"
        "2:  mov %cx, _seen+22\n"
        "    lock incl _seen+24\n"
        "    mov $7, %eax\n"
        "    ret $4\n"
        // Not a routine: entered by its EIP alone, with nothing below.
        ".globl _landed\n"
        "_landed:\n"
        "    mov %edi, _seen\n"
        "    mov %esp, _seen+8\n"
        "    push $9\n"
        "    call _ExitThread@4\n");

static DWORD WINAPI other(void *arg) {
    return (DWORD)arg + 1;
}

static int ended(HANDLE t, DWORD code) {
    DWORD got = 0;
    int ok = WaitForSingleObject(t, 20000) == WAIT_OBJECT_0 && GetExitCodeThread(t, &got) && got == code;
    CloseHandle(t);
    return ok;
}

static HANDLE suspended(CONTEXT *c) {
    HANDLE t = CreateThread(NULL, 0, routine, (void *)0x1234, CREATE_SUSPENDED, NULL);
    memset(c, 0, sizeof *c);
    c->ContextFlags = PARTS;
    if (!t || !GetThreadContext(t, c))
        check("a suspended thread has a context", 0);
    return t;
}

int main(void) {
    CONTEXT c, d;
    DWORD entry = (DWORD)GetProcAddress(GetModuleHandleA("ntdll"), "RtlUserThreadStart");

    printf("-- as it is\n");
    HANDLE t = suspended(&c);
    check("EIP is RtlUserThreadStart", c.Eip == entry);
    check("EAX is the routine, EBX its argument", c.Eax == (DWORD)routine && c.Ebx == 0x1234);
    check("the x87 and SSE defaults", (c.FloatSave.ControlWord & 0xFFFF) == 0x27F && (c.FloatSave.TagWord & 0xFFFF) == 0xFFFF
                                          && *(DWORD *)&c.ExtendedRegisters[24] == 0x1F80);
    memset(&d, 0, sizeof d);
    d.ContextFlags = PARTS;
    check("Wow64GetThreadContext gives the same", Wow64GetThreadContext(t, (WOW64_CONTEXT *)&d) && !memcmp(&c, &d, sizeof c));
    typedef LONG(NTAPI * query_t)(HANDLE, ULONG, PVOID, ULONG, PULONG);
    struct {
        LONG status;
        NT_TIB *teb;
        DWORD rest[5];
    } basic = {0};
    query_t query = (query_t)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtQueryInformationThread");
    query(t, 0, &basic, sizeof basic, NULL);
    DWORD base = (DWORD)basic.teb->StackBase;
    check("ESP is on its stack", c.Esp < base && c.Esp > base - 0x1000);
    printf("observe stack-base-minus-esp %lu\n", base - c.Esp);
    printf("observe ebp %lu ecx %lu edx %lu esi %lu edi %lu\n", c.Ebp, c.Ecx, c.Edx, c.Esi, c.Edi);
    printf("observe eflags %#lx flags-after-get %#lx\n", c.EFlags, c.ContextFlags);
    ResumeThread(t);
    check("it starts so", ended(t, 7) && seen.runs == 1 && seen.param == 0x1234 && seen.mxcsr == 0x1F80 && seen.cw == 0x27F);
    printf("observe esp-below-start %lu\n", c.Esp - seen.esp);

    printf("-- changed\n");
    t = suspended(&c);
    DWORD top = (c.Esp - 0x200) & ~15u;
    for (int i = 0; i < 64; i++)
        ((BYTE *)top)[i] = (BYTE)(0xA0 + i);
    c.Esp = c.Edi = top;
    c.Esi = 0x5AFEC0DE;
    c.FloatSave.ControlWord = 0x37F;
    *(DWORD *)&c.ExtendedRegisters[24] = 0x9F80;
    check("sets", Wow64SetThreadContext(t, (WOW64_CONTEXT *)&c));
    memset(&d, 0, sizeof d);
    d.ContextFlags = PARTS;
    check("reads back", GetThreadContext(t, &d) && d.Esp == top && d.Edi == top && d.Esi == 0x5AFEC0DE && d.Eip == entry
                            && (d.FloatSave.ControlWord & 0xFFFF) == 0x37F);
    check("does not run", WaitForSingleObject(t, 20) == WAIT_TIMEOUT && seen.runs == 1);
    ResumeThread(t);
    check("ends as its routine says", ended(t, 7) && seen.runs == 2 && seen.param == 0x1234);
    printf("observe edi set %d 0 %d, esi set %d 0 %d, bytes-below-esp-kept %u, cw %#x, mxcsr %#lx\n", seen.edi == top, seen.edi == 0,
           seen.esi == 0x5AFEC0DE, seen.esi == 0, seen.data, seen.cw, seen.mxcsr);
    check("starts with the EDI and ESI set", seen.edi == top && seen.esi == 0x5AFEC0DE);
    check("starts with the stack as it was written", seen.data == 64);
    check("starts with the x87 and SSE control words set", seen.cw == 0x37F && seen.mxcsr == 0x9F80);
    check("below the new ESP", seen.esp < top && seen.esp > top - 0x1000);

    t = suspended(&c);
    c.Eax = (DWORD)other;
    c.Ebx = 40;
    c.ContextFlags = CONTEXT_INTEGER;
    int kept = SetThreadContext(t, &c);
    ResumeThread(t);
    check("another routine and argument", kept && ended(t, 41));

    t = suspended(&c);
    c.Eip = (DWORD)landed;
    c.Esp -= 0x80;
    c.Edi = 5;
    kept = SetThreadContext(t, &c);
    ResumeThread(t);
    check("another EIP, entered as it is", kept && ended(t, 9) && seen.edi == 5 && seen.esp == c.Esp);

    printf("-- refused\n");
    t = suspended(&c);
    HANDLE weak = NULL;
    DuplicateHandle(GetCurrentProcess(), t, GetCurrentProcess(), &weak, SYNCHRONIZE, FALSE, 0);
    SetLastError(0);
    check("a handle without THREAD_GET_CONTEXT", !GetThreadContext(weak, &c) && GetLastError() == ERROR_ACCESS_DENIED);
    SetLastError(0);
    check("a handle without THREAD_SET_CONTEXT", !Wow64SetThreadContext(weak, (WOW64_CONTEXT *)&c) && GetLastError() == ERROR_ACCESS_DENIED);
    CloseHandle(weak);
    SetLastError(0);
    check("a bad handle", !Wow64GetThreadContext((HANDLE)0x9998, (WOW64_CONTEXT *)&c) && GetLastError() == ERROR_INVALID_HANDLE);
    check("ends without having run", TerminateThread(t, 8) && WaitForSingleObject(t, 20000) == WAIT_OBJECT_0);
    check("and has no context then", !GetThreadContext(t, &c));
    CloseHandle(t);
    check("nothing ran twice", seen.runs == 2);
    printf("done: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
