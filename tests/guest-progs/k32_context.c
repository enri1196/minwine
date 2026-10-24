// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: thread contexts and the stack walk. GetThreadContext and
// RtlCaptureContext on the calling thread, RtlLookupFunctionEntry and
// RtlVirtualUnwind from a function to its caller, and the extended
// context's legacy part (D83): InitializeContext, CopyContext and the
// XState feature functions. Addresses are compared, never printed.

#include "k32.h"

static DWORD64 captured_rip, found_base;
static DWORD captured_flags;
static PRUNTIME_FUNCTION found;
static int unwound_to_return, frame_is_rsp;

/// Capture, then walk from here to the caller while this frame is live.
__attribute__((noinline)) static void callee(void) {
    CONTEXT c;
    RtlCaptureContext(&c);
    captured_rip = c.Rip;
    captured_flags = c.ContextFlags;
    found = RtlLookupFunctionEntry(c.Rip, &found_base, 0);
    if (!found)
        return;
    void *data = 0;
    DWORD64 frame = 0;
    DWORD64 rsp = c.Rsp;
    RtlVirtualUnwind(UNW_FLAG_NHANDLER, found_base, c.Rip, found, &c, &data, &frame, 0);
    unwound_to_return = c.Rip == (DWORD64)__builtin_return_address(0);
    frame_is_rsp = frame == rsp;
}

int entry(void) {
    int local;
    CONTEXT c;
    for (unsigned i = 0; i < sizeof c; i++)
        ((char *)&c)[i] = 0;
    c.ContextFlags = CONTEXT_FULL;
    result("GetThreadContext", GetThreadContext(GetCurrentThread(), &c));
    check("  rsp on this stack", c.Rsp < (DWORD64)&local + 0x10000 && c.Rsp > (DWORD64)&local - 0x10000);
    // Where the call returns, in a system DLL.
    check("  rip outside the exe", c.Rip < (DWORD64)GetModuleHandleW(0) || c.Rip > (DWORD64)GetModuleHandleW(0) + 0x100000);

    out("stack walk:\n");
    callee();
    check("  captured rip in callee", captured_rip >= (DWORD64)callee && captured_rip < (DWORD64)callee + 0x200);
    show("  captured flags", captured_flags & CONTEXT_FULL);
    check("  function entry found", found != 0);
    check("  image base is the exe", found_base == (DWORD64)GetModuleHandleW(0));
    check("  entry covers callee", found && found_base + found->BeginAddress == (DWORD64)callee);
    check("  unwound to the return address", unwound_to_return);
    check("  establisher frame is the callee's rsp", frame_is_rsp);
    DWORD64 base = 0;
    check("  no entry for a non-image address", RtlLookupFunctionEntry(0x1000, &base, 0) == 0);

    out("extended context:\n");
    DWORD len = 0;
    PCONTEXT ctx = 0;
    result("  InitializeContext without a buffer", InitializeContext(0, CONTEXT_ALL, &ctx, &len));
    show("  length", len);
    static char buf[0x800];
    DWORD small = 16;
    result("  InitializeContext too small", InitializeContext(buf, CONTEXT_ALL, &ctx, &small));
    show("  length", small);
    result("  InitializeContext", InitializeContext(buf, CONTEXT_ALL, &ctx, &len));
    check("  context aligned in the buffer", ((DWORD64)ctx & 15) == 0 && (char *)ctx >= buf && (char *)ctx < buf + 16);
    show("  flags", ctx->ContextFlags);
    static char buf2[0x800];
    DWORD len2 = sizeof buf2;
    PCONTEXT ctx2 = 0;
    result("  InitializeContext control only", InitializeContext(buf2, CONTEXT_CONTROL, &ctx2, &len2));
    show("  length", len2);

    static CONTEXT src, dst;
    src.ContextFlags = CONTEXT_FULL;
    src.Rax = 1;
    src.Rip = 2;
    src.Rsp = 3;
    dst.ContextFlags = CONTEXT_CONTROL;
    result("  CopyContext integer", CopyContext(&dst, CONTEXT_INTEGER, &src));
    show("  copied rax", dst.Rax);
    show("  copied rip", dst.Rip);
    show("  flags", dst.ContextFlags);
    result("  CopyContext without CONTEXT_AMD64", CopyContext(&dst, 1, &src));

    show("GetEnabledXStateFeatures legacy", GetEnabledXStateFeatures() & 3);
    DWORD64 mask = 99;
    c.ContextFlags = CONTEXT_FULL;
    result("GetXStateFeaturesMask full", GetXStateFeaturesMask(&c, &mask));
    show("  mask", mask);
    c.ContextFlags = CONTEXT_CONTROL;
    result("GetXStateFeaturesMask control", GetXStateFeaturesMask(&c, &mask));
    show("  mask", mask);
    result("SetXStateFeaturesMask legacy", SetXStateFeaturesMask(&c, 3));
    show("  flags", c.ContextFlags);
    DWORD flen = 0;
    void *x87 = LocateXStateFeature(&c, 0, &flen);
    check("LocateXStateFeature x87 is FltSave", x87 == &c.FltSave);
    show("  length", flen);
    void *sse = LocateXStateFeature(&c, 1, &flen);
    check("LocateXStateFeature SSE is Xmm0", sse == &c.Xmm0);
    show("  length", flen);
    c.ContextFlags = 0;
    check("LocateXStateFeature without CONTEXT_AMD64", LocateXStateFeature(&c, 0, &flen) == 0);
    return 0;
}
