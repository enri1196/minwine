// level: crt
// link: ntdll
//
// M11, D1167: RtlCreateUserProcess and its Ex form, RtlCreateUserStack, and
// an activation context stack of a program's own, checked by the program
// itself (D49): minwine commits a stack whole, and Wine lacks half of them.
// The stack sizes are Learn's ("Thread Stack Size"); the checks marked
// "inferred" are minwine's.

#include "m11_b_p04.h"

typedef struct {
    ULONG Length;
    HANDLE Process, Thread, Pid, Tid;
    struct {
        void *TransferAddress;
        ULONG ZeroBits;
        SIZE_T MaximumStackSize, CommittedStackSize;
        ULONG SubSystemType, SubSystemVersion, OperatingSystemVersion;
        USHORT ImageCharacteristics, DllCharacteristics, Machine;
        BOOLEAN ImageContainsCode;
        UCHAR ImageFlags;
        ULONG LoaderFlags, ImageFileSize, CheckSum;
    } Image;
} Created;
typedef struct {
    USHORT Version, NodeNumber;
    void *ProcessDescriptor, *ThreadDescriptor;
    HANDLE Parent, DebugPort, Token, Job;
} Extended;
typedef struct {
    void *OldBase, *OldLimit, *Base, *Limit, *Allocation;
} Stack;

NTP(RtlCreateUserProcess, const Unicode *, ULONG, void *, void *, void *, HANDLE, BOOLEAN, HANDLE, HANDLE, Created *);
NTP(RtlCreateUserProcessEx, const Unicode *, void *, BOOLEAN, const Extended *, Created *);
NTP(RtlCreateProcessParameters, void **, const Unicode *, void *, void *, const Unicode *, void *, void *, void *, void *,
    void *);
NTP(RtlDestroyProcessParameters, void *);
NTP(RtlCreateUserStack, SIZE_T, SIZE_T, ULONG_PTR, SIZE_T, ULONG_PTR, Stack *);
NTP(RtlFreeUserStack, void *);
NTP(RtlAllocateActivationContextStack, void **);
NTP(RtlFreeActivationContextStack, void *);
NT(IMAGE_NT_HEADERS *) RtlImageNtHeader(void *);

#define ST_NOT_SUPPORTED 0xC00000BBu
#define ST_NOT_IMPLEMENTED 0xC0000002u
#define ST_NAME_NOT_FOUND 0xC0000034u

// Calls `f(argument)` on the stack `base`, as a switch of fibers would: the
// thread block says which stack it is, and the old one comes back.
ULONG_PTR __cdecl on_stack(void *base, void *limit, void *allocation, ULONG_PTR(__cdecl *f)(ULONG_PTR),
                           ULONG_PTR argument);
#ifdef _WIN64
__asm__(".globl on_stack\n"
        "on_stack:\n"
        "  pushq %rbp\n"
        "  movq %rsp, %rbp\n"
        "  pushq %gs:0x08\n"
        "  pushq %gs:0x10\n"
        "  pushq %gs:0x1478\n"
        "  movq 0x30(%rbp), %rax\n"
        "  movq %rcx, %gs:0x08\n"
        "  movq %rdx, %gs:0x10\n"
        "  movq %r8, %gs:0x1478\n"
        "  leaq -0x20(%rcx), %rsp\n"
        "  movq %rax, %rcx\n"
        "  callq *%r9\n"
        "  leaq -0x18(%rbp), %rsp\n"
        "  popq %gs:0x1478\n"
        "  popq %gs:0x10\n"
        "  popq %gs:0x08\n"
        "  popq %rbp\n"
        "  retq\n");
#else
__asm__(".globl _on_stack\n"
        "_on_stack:\n"
        "  pushl %ebp\n"
        "  movl %esp, %ebp\n"
        "  pushl %fs:0x4\n"
        "  pushl %fs:0x8\n"
        "  pushl %fs:0xE0C\n"
        "  movl 8(%ebp), %eax\n"
        "  movl %eax, %fs:0x4\n"
        "  movl 12(%ebp), %ecx\n"
        "  movl %ecx, %fs:0x8\n"
        "  movl 16(%ebp), %ecx\n"
        "  movl %ecx, %fs:0xE0C\n"
        "  movl 20(%ebp), %ecx\n"
        "  movl 24(%ebp), %edx\n"
        "  leal -16(%eax), %esp\n"
        "  movl %edx, (%esp)\n"
        "  calll *%ecx\n"
        "  leal -12(%ebp), %esp\n"
        "  popl %fs:0xE0C\n"
        "  popl %fs:0x8\n"
        "  popl %fs:0x4\n"
        "  popl %ebp\n"
        "  retl\n");
#endif

// Where the innermost `down` was, and what the thread block and the memory
// manager said of the stack there.
static struct {
    char *at;
    ULONG_PTR low, high;
    MEMORY_BASIC_INFORMATION memory;
} deepest;

// `left` frames of half a page and more below its caller's.
static __attribute__((noinline)) ULONG_PTR __cdecl down(ULONG_PTR left) {
    volatile char frame[0x900];
    frame[0] = (char)left;
    if (!left) {
        deepest.at = (char *)frame;
        NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
        deepest.low = (ULONG_PTR)tib->StackLimit, deepest.high = (ULONG_PTR)tib->StackBase;
        VirtualQuery((void *)frame, &deepest.memory, sizeof deepest.memory);
        return 0;
    }
    ULONG_PTR deeper = down(left - 1);
    return deeper + (frame[0] == (char)left);
}

static Stack inner;
static ULONG_PTR __cdecl to_the_inner(ULONG_PTR frames) {
    ULONG_PTR here = down(3);
    char *mine = deepest.at;
    ULONG_PTR there = on_stack(inner.Base, inner.Limit, inner.Allocation, down, frames);
    CHECK(deepest.at < (char *)inner.Base && deepest.at > (char *)inner.Allocation);
    return here == 3 && there == frames && down(3) == 3 && deepest.at == mine;
}

static DWORD WINAPI default_size(void *out) {
    ULONG_PTR low = 0, high = 0;
    void(WINAPI * limits)(ULONG_PTR *, ULONG_PTR *) =
        (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetCurrentThreadStackLimits");
    limits(&low, &high);
    *(SIZE_T *)out = high - low;
    return 0;
}

static SIZE_T size_of(const Stack *s) {
    return (char *)s->Base - (char *)s->Allocation;
}

static void stacks(void) {
    Stack outer;
    MEMORY_BASIC_INFORMATION m;
    EQUAL(RtlCreateUserStack(0x2000, 0x70000, 0, 0x1000, 0x10000, &outer), 0);
    EQUAL(RtlCreateUserStack(0x5000, 0x30000, 0, 0x1000, 0x10000, &inner), 0);
    CHECK(size_of(&outer) >= 0x70000 && size_of(&inner) >= 0x30000);
    // No old kind of stack: all of it is one reservation, which ends at the
    // base; what is committed starts at the limit.
    CHECK(!outer.OldBase && !outer.OldLimit);
    CHECK(VirtualQuery((char *)outer.Base - 1, &m, sizeof m) && m.AllocationBase == outer.Allocation);
    CHECK(VirtualQuery(outer.Base, &m, sizeof m) && m.AllocationBase != outer.Allocation);
    CHECK((char *)outer.Base - (char *)outer.Limit >= 0x2000);
    CHECK(VirtualQuery(outer.Limit, &m, sizeof m) && m.State == MEM_COMMIT && m.Protect == PAGE_READWRITE);
    CHECK(VirtualQuery((char *)outer.Limit - 1, &m, sizeof m) && m.AllocationBase == outer.Allocation);
    CHECK(m.State != MEM_COMMIT || m.Protect & PAGE_GUARD);

    // 100 frames, far below the two pages asked to be committed.
    EQUAL(on_stack(outer.Base, outer.Limit, outer.Allocation, down, 100), 100);
    CHECK((char *)outer.Base - deepest.at > 100 * 0x900 && deepest.at > (char *)outer.Allocation);
    CHECK(deepest.high == (ULONG_PTR)outer.Base && deepest.low <= (ULONG_PTR)deepest.at);
    CHECK(deepest.memory.AllocationBase == outer.Allocation && deepest.memory.State == MEM_COMMIT);
    // From one to the other and back.
    EQUAL(on_stack(outer.Base, outer.Limit, outer.Allocation, to_the_inner, 40), 1);

    // It goes by its allocation base, once (phnt).
    CHECK((LONG)RtlFreeUserStack(outer.Limit) < 0);
    EQUAL(on_stack(outer.Base, outer.Limit, outer.Allocation, down, 5), 5);
    EQUAL(RtlFreeUserStack(outer.Allocation), 0);
    CHECK(VirtualQuery(outer.Allocation, &m, sizeof m) && m.State == MEM_FREE);
    CHECK((LONG)RtlFreeUserStack(outer.Allocation) < 0);
    EQUAL(on_stack(inner.Base, inner.Limit, inner.Allocation, down, 9), 9);
    EQUAL(RtlFreeUserStack(inner.Allocation), 0);

    // More committed than reserved: the reservation grows to whole megabytes
    // (Learn, "Thread Stack Size"), and what was asked for is there at once.
    EQUAL(RtlCreateUserStack(0x134000, 0x20000, 0, 0x1000, 0x10000, &outer), 0);
    EQUAL(size_of(&outer), 0x200000);
    CHECK((char *)outer.Limit <= (char *)outer.Base - 0x134000);
    memset((char *)outer.Base - 0x134000, 1, 0x134000);
    EQUAL(RtlFreeUserStack(outer.Allocation), 0);

    // Without sizes, a new thread's.
    SIZE_T usual = 0;
    HANDLE thread = CreateThread(NULL, 0, default_size, &usual, 0, NULL);
    WaitForSingleObject(thread, 20000);
    CloseHandle(thread);
    EQUAL(RtlCreateUserStack(0, 0, 0, 0x1000, 0x10000, &outer), 0);
    EQUAL(size_of(&outer), usual);
    EQUAL(RtlFreeUserStack(outer.Allocation), 0);
#ifdef _WIN64
    // One high bit of a 32-bit address that must be zero, and those above it.
    EQUAL(RtlCreateUserStack(0x2000, 0x40000, 1, 0x1000, 0x10000, &outer), 0);
    CHECK((ULONG_PTR)outer.Base <= 0x80000000);
    EQUAL(RtlFreeUserStack(outer.Allocation), 0);
#endif
}

static void *parameters(const WCHAR *image, const WCHAR *line) {
    void *p = NULL;
    Unicode i = us(image), l = us(line);
    EQUAL(RtlCreateProcessParameters(&p, &i, NULL, NULL, &l, NULL, NULL, NULL, NULL, NULL), 0);
    return p;
}

static void processes(void) {
    WCHAR self[MAX_PATH], nt[MAX_PATH + 4];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(nt, L"\\??\\%s", self);
    Unicode image = us(nt), missing = us(L"\\??\\C:\\nosuch\\p04.exe");
    void *p = parameters(self, L"p04 child");
    Created c = {0};
#ifdef _WIN64
    for (int ex = 0; ex < 2; ex++) {
        Extended e = {1};
        memset(&c, 0, sizeof c);
        EQUAL(ex ? RtlCreateUserProcessEx(&image, p, FALSE, &e, &c)
                 : RtlCreateUserProcess(&image, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, &c),
              0);
        EQUAL(c.Length, sizeof c);
        EQUAL((ULONG_PTR)c.Pid, GetProcessId(c.Process));
        EQUAL((ULONG_PTR)c.Tid, GetThreadId(c.Thread));
        IMAGE_NT_HEADERS *own = RtlImageNtHeader(GetModuleHandleW(NULL));
        EQUAL(c.Image.Machine, own->FileHeader.Machine);
        EQUAL(c.Image.SubSystemType, own->OptionalHeader.Subsystem);
        EQUAL(c.Image.MaximumStackSize, own->OptionalHeader.SizeOfStackReserve);
        // Suspended until it is resumed.
        EQUAL(WaitForSingleObject(c.Process, 100), WAIT_TIMEOUT);
        EQUAL(ResumeThread(c.Thread), 1);
        EQUAL(WaitForSingleObject(c.Process, 20000), 0);
        DWORD code = 0;
        CHECK(GetExitCodeProcess(c.Process, &code));
        EQUAL(code, 77);
        CloseHandle(c.Process);
        CloseHandle(c.Thread);
    }
    EQUAL(RtlCreateUserProcess(&missing, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, &c), 0xC000003Au);
    // What NtCreateUserProcess does not do (D991).
    EQUAL(RtlCreateUserProcess(&image, 0, p, NULL, NULL, NULL, FALSE, NULL, (HANDLE)(LONG_PTR)-4, &c),
          ST_NOT_SUPPORTED);
    Extended wrong = {7}, job = {1, 0, NULL, NULL, NULL, NULL, NULL, GetCurrentProcess()};
    EQUAL(RtlCreateUserProcessEx(&image, p, FALSE, &wrong, &c), ST_INVALID_PARAMETER);
    EQUAL(RtlCreateUserProcessEx(&image, p, FALSE, &job, &c), ST_NOT_SUPPORTED);
#else
    // Not for 32-bit programs (D1132).
    EQUAL(RtlCreateUserProcess(&image, 0, p, NULL, NULL, NULL, FALSE, NULL, NULL, &c), ST_NOT_IMPLEMENTED);
    EQUAL(RtlCreateUserProcessEx(&image, p, FALSE, NULL, &c), ST_NOT_IMPLEMENTED);
    (void)missing;
#endif
    RtlDestroyProcessParameters(p);
}

// RTL_CALLER_ALLOCATED_ACTIVATION_CONTEXT_STACK_FRAME_EXTENDED.
typedef struct {
    SIZE_T Size;
    ULONG Format;
    void *Previous, *Context;
    ULONG Flags;
    void *Extra[4];
} Own;
__declspec(dllimport) void __fastcall RtlActivateActivationContextUnsafeFast(Own *, void *);

// Its own frame, above one of the heap's, is still there when the thread ends.
static DWORD WINAPI leaves(void *unused) {
    (void)unused;
    Own own = {.Size = sizeof own, .Format = 1};
    ULONG_PTR cookie;
    CHECK(ActivateActCtx(NULL, &cookie));
    RtlActivateActivationContextUnsafeFast(&own, NULL);
    return 5;
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child"))
        return 77;
    CHECK(IMPORT(RtlCreateUserProcess) && IMPORT(RtlCreateUserProcessEx) && IMPORT(RtlCreateProcessParameters) &&
          IMPORT(RtlDestroyProcessParameters) && IMPORT(RtlCreateUserStack) && IMPORT(RtlFreeUserStack) &&
          IMPORT(RtlAllocateActivationContextStack) && IMPORT(RtlFreeActivationContextStack));
    stacks();
    processes();

    void *stack = NULL, *same;
    EQUAL(RtlAllocateActivationContextStack(&stack), 0);
    CHECK(stack && !*(void **)stack);
    // One that is there stays (inferred).
    same = stack;
    EQUAL(RtlAllocateActivationContextStack(&same), 0);
    CHECK(same == stack);
    RtlFreeActivationContextStack(stack);
    RtlFreeActivationContextStack(NULL);
    HANDLE thread = CreateThread(NULL, 0, leaves, NULL, 0, NULL);
    EQUAL(WaitForSingleObject(thread, 20000), 0);
    DWORD code = 0;
    CHECK(GetExitCodeThread(thread, &code));
    EQUAL(code, 5);
    CHECK(HeapValidate(GetProcessHeap(), 0, NULL));
    return checked();
}
