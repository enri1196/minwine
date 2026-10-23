// level: freestanding
//
// M2 exit criterion (plan §5): a read through NULL is an unhandled access
// violation, so the process exits with 0xC0000005. The pointer goes through
// an empty asm statement so the compiler cannot see it is NULL and turn the
// load into a trap.

int entry(void) {
    volatile int *p;
    __asm__ volatile("" : "=r"(p) : "0"(0));
    return *p;
}
