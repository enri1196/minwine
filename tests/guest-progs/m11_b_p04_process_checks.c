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

static void stacks(void) {
    static const struct {
        SIZE_T commit, reserve;
        ULONG_PTR alignment;
        SIZE_T size;
    } cases[] = {
        {0x2800, 0x51000, 0x10000, 0x60000}, // to the granularity
        {0x90000, 0x50000, 0x10000, 0x100000}, // to 1 MB for a larger commit
        {0x3000, 0x50000, 0x200000, 0x200000},
        {0x3000, 0x50000, 1, 0x50000},
    };
    Stack s;
    for (int i = 0; i < (int)COUNT(cases); i++) {
        memset(&s, 0xCC, sizeof s);
        EQUAL(RtlCreateUserStack(cases[i].commit, cases[i].reserve, 0, 0x1000, cases[i].alignment, &s), 0);
        EQUAL((char *)s.Base - (char *)s.Allocation, cases[i].size);
        CHECK(!s.OldBase && !s.OldLimit && s.Limit > s.Allocation && s.Limit < s.Base);
        ((volatile char *)s.Base)[-1] = 1;
        *(volatile char *)s.Limit = 1;
        MEMORY_BASIC_INFORMATION lowest;
        VirtualQuery(s.Allocation, &lowest, sizeof lowest);
        EQUAL(lowest.State, MEM_RESERVE);
        EQUAL(RtlFreeUserStack(s.Allocation), 0);
        VirtualQuery(s.Allocation, &lowest, sizeof lowest);
        EQUAL(lowest.State, MEM_FREE);
    }
    // The program's own sizes.
    IMAGE_NT_HEADERS *nt = RtlImageNtHeader(GetModuleHandleW(NULL));
    EQUAL(RtlCreateUserStack(0, 0, 0, 0x1000, 0x10000, &s), 0);
    EQUAL((char *)s.Base - (char *)s.Allocation, nt->OptionalHeader.SizeOfStackReserve);
    EQUAL(RtlFreeUserStack(s.Allocation), 0);
    EQUAL(RtlCreateUserStack(0, 0, 0, 0, 0x10000, &s), ST_INVALID_PARAMETER);
    EQUAL(RtlCreateUserStack(0, 0, 0, 0x1000, 0, &s), ST_INVALID_PARAMETER);
    CHECK((LONG)RtlFreeUserStack(s.Allocation) < 0);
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
