// level: freestanding
//
// M2 exit criterion (plan §5): the TEB and PEB as a program sees them
// through GS. No imports at all, so the result is the exit code: a bitmask
// of failed checks, 0 when everything holds.
//
//   1   gs:[0x30] is the TEB, and the TEB's Self field points to itself
//   2   the PEB at gs:[0x60] has ImageBaseAddress == __ImageBase
//   4   gs:[0x58] equals the value stored at TEB+0x58 (ThreadLocalStoragePointer;
//       not compared with 0, so the golden does not depend on Wine's value)
//   8   LastError written through gs:[0x68] reads back, through GS and the TEB
//   16  a local variable lies within StackLimit..StackBase
//   32  PEB.TlsBitmap (0x78) and PEB.TlsExpansionBitmap (0x238) are
//       RTL_BITMAPs of 64 and 1024 bits over the PEB's own TlsBitmapBits
//       (0x80) and TlsExpansionBitmapBits (0x240), as ntdll sets them up;
//       the layout and sizes are phnt's and Wine's loader's, not observed
//       on a native run (step 7, ntdll unit 5)

typedef unsigned long long u64;
typedef unsigned int u32;

extern char __ImageBase[];

static u64 gs_read64(u32 off) {
    u64 v;
    __asm__ volatile("movq %%gs:(%1), %0" : "=r"(v) : "r"((u64)off));
    return v;
}

static u32 gs_read32(u32 off) {
    u32 v;
    __asm__ volatile("movl %%gs:(%1), %0" : "=r"(v) : "r"((u64)off));
    return v;
}

static void gs_write32(u32 off, u32 v) {
    __asm__ volatile("movl %0, %%gs:(%1)" : : "r"(v), "r"((u64)off) : "memory");
}

int entry(void) {
    int failed = 0;
    volatile int local = 0;

    char *teb = (char *)gs_read64(0x30);
    if (*(char **)(teb + 0x30) != teb)
        failed |= 1;

    char *peb = (char *)gs_read64(0x60);
    if (*(char **)(peb + 0x10) != __ImageBase)
        failed |= 2;

    if (gs_read64(0x58) != *(u64 *)(teb + 0x58))
        failed |= 4;

    gs_write32(0x68, 0x12345678);
    if (gs_read32(0x68) != 0x12345678 || *(volatile u32 *)(teb + 0x68) != 0x12345678)
        failed |= 8;
    gs_write32(0x68, 0);

    char *stack_base = *(char **)(teb + 0x08);
    char *stack_limit = *(char **)(teb + 0x10);
    char *p = (char *)&local;
    if (!(p >= stack_limit && p < stack_base))
        failed |= 16;

    char *tls = *(char **)(peb + 0x78);
    char *expansion = *(char **)(peb + 0x238);
    if (!tls || *(u32 *)tls != 64 || *(char **)(tls + 8) != peb + 0x80 || !expansion ||
        *(u32 *)expansion != 1024 || *(char **)(expansion + 8) != peb + 0x240)
        failed |= 32;

    return failed;
}
