// level: crt
//
// M11 native observation (D1002): the mfplat rules D1002 took without
// evidence. NieR Replicant (1113560) looks up ten mfplat functions; this
// probe prints what Windows' mfplat does with each rule D1002 inferred.
//
//   startup.*   MFStartup's accepted versions and flags, MFShutdown balance
//   muldiv.*    MFllMulDiv: rounding, signs, overflow, division by zero
//   stride.*    MFGetStrideForBitmapInfoHeader: D3DFORMATs and FOURCCs at
//               several widths, a NULL out pointer
//   compressed.* IMFMediaType::IsCompressedFormat with MF_MT_COMPRESSED and
//               MF_MT_ALL_SAMPLES_INDEPENDENT set and unset
//   isequal.*   IMFMediaType::IsEqual's status and flags, one difference at a
//               time
//   compare.*   IMFAttributes::Compare, each match type on pairs of stores
//   dm.*        IMFDXGIDeviceManager: before ResetDevice, the interfaces
//               ResetDevice asks a non-device object for, with a Direct3D 11
//               device (when one can be made): handles, their reuse, the
//               lock from two threads, stale handles after a second
//               ResetDevice
//   invoke.*    MFInvokeCallback: which thread runs Invoke, whether it ran
//               before MFInvokeCallback returned, MFASYNCRESULT.hEvent
//
// Windows ends a process that asks IsCompressedFormat to write through NULL
// (runs 50537807182 and 51756426351), so the calls with a NULL argument from
// there on are guarded: one that is an access violation says so and the probe
// goes on (D1267). A section that faults elsewhere is left the same way.
//
// Observation only: statuses, flags, comparisons and Windows' own
// constants; never an address, a handle value or a pid.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d11.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <stdio.h>
#include <string.h>

typedef HRESULT(WINAPI *StartupFn)(ULONG, DWORD);
typedef HRESULT(WINAPI *ShutdownFn)(void);
typedef HRESULT(WINAPI *CreateAttrsFn)(IMFAttributes **, UINT32);
typedef HRESULT(WINAPI *CreateTypeFn)(IMFMediaType **);
typedef HRESULT(WINAPI *CreateDmFn)(UINT *, IMFDXGIDeviceManager **);
typedef HRESULT(WINAPI *CreateArFn)(IUnknown *, IMFAsyncCallback *, IUnknown *, IMFAsyncResult **);
typedef HRESULT(WINAPI *InvokeFn)(IMFAsyncResult *);
typedef LONGLONG(WINAPI *MulDivFn)(LONGLONG, LONGLONG, LONGLONG, LONGLONG);
typedef HRESULT(WINAPI *StrideFn)(DWORD, DWORD, LONG *);
typedef HRESULT(WINAPI *D3dFn)(void *, UINT, HMODULE, UINT, const void *, UINT, UINT, ID3D11Device **, void *,
                               void *);

static StartupFn pStartup;
static ShutdownFn pShutdown;
static CreateAttrsFn pCreateAttrs;
static CreateTypeFn pCreateType;
static CreateDmFn pCreateDm;
static CreateArFn pCreateAr;
static InvokeFn pInvoke;
static MulDivFn pMulDiv;
static StrideFn pStride;

static void guid(const GUID *g) {
    printf("{%08lX-%04X-%04X-%02X%02X-%02X%02X%02X%02X%02X%02X}", (unsigned long)g->Data1, g->Data2, g->Data3,
           g->Data4[0], g->Data4[1], g->Data4[2], g->Data4[3], g->Data4[4], g->Data4[5], g->Data4[6], g->Data4[7]);
}

// ---------------------------------------------------------------- guards

// Where the innermost guard resumes, and the thread it guards.
static void *resume_at[5];
static DWORD guarded_tid;

static void resume(void) {
    __builtin_longjmp(resume_at, 1);
}

// The fault's thread goes on in `resume`, outside the exception's dispatch.
static LONG CALLBACK on_fault(EXCEPTION_POINTERS *p) {
    if (p->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || GetCurrentThreadId() != guarded_tid)
        return EXCEPTION_CONTINUE_SEARCH;
#ifdef _WIN64
    p->ContextRecord->Rsp = (p->ContextRecord->Rsp & ~(DWORD64)15) - 8;
    p->ContextRecord->Rip = (DWORD64)resume;
#else
    p->ContextRecord->Esp = (p->ContextRecord->Esp & ~15u) - 4;
    p->ContextRecord->Eip = (DWORD)resume;
#endif
    return EXCEPTION_CONTINUE_EXECUTION;
}

// Runs `f(arg)`; whether it ended without an access violation.
static __attribute__((noinline)) int guarded(void (*f)(void *), void *arg) {
    void *outer[5];
    DWORD outer_tid = guarded_tid;
    memcpy(outer, resume_at, sizeof outer);
    volatile int whole = 0;
    if (__builtin_setjmp(resume_at) == 0) {
        guarded_tid = GetCurrentThreadId();
        f(arg);
        whole = 1;
    }
    memcpy(resume_at, outer, sizeof outer);
    guarded_tid = outer_tid;
    return whole;
}

typedef struct {
    int which;
    void *a, *b;
    HRESULT h;
} call;

enum { COMPRESSED_NO_OUT, EQUAL, EQUAL_NO_FLAGS, COMPARE_NO_OTHER, COMPARE_NO_OUT, MANAGER_NO_TOKEN };

static void ask(void *p) {
    call *c = p;
    DWORD flags = 0xA5A5A5A5;
    BOOL r = 7;
    switch (c->which) {
    case COMPRESSED_NO_OUT:
        c->h = IMFMediaType_IsCompressedFormat((IMFMediaType *)c->a, NULL);
        break;
    case EQUAL:
        c->h = IMFMediaType_IsEqual((IMFMediaType *)c->a, NULL, &flags);
        *(DWORD *)c->b = flags;
        break;
    case EQUAL_NO_FLAGS:
        c->h = IMFMediaType_IsEqual((IMFMediaType *)c->a, (IMFMediaType *)c->a, NULL);
        break;
    case COMPARE_NO_OTHER:
        c->h = IMFAttributes_Compare((IMFAttributes *)c->a, NULL, MF_ATTRIBUTES_MATCH_ALL_ITEMS, &r);
        break;
    case COMPARE_NO_OUT:
        c->h = IMFAttributes_Compare((IMFAttributes *)c->a, (IMFAttributes *)c->a, MF_ATTRIBUTES_MATCH_ALL_ITEMS, NULL);
        break;
    default:
        c->h = pCreateDm(NULL, (IMFDXGIDeviceManager **)c->b);
    }
}

// Prints the status of a call that may fault; whether it did not.
static int null_call(const char *name, int which, void *a, void *b) {
    call c = {which, a, b, 0};
    if (!guarded(ask, &c)) {
        printf("%s: access violation\n", name);
        return 0;
    }
    printf("%s: %08lX", name, (unsigned long)c.h);
    return 1;
}

static void section(void *f) {
    ((void (*)(void))f)();
}

static void run(const char *name, void (*f)(void)) {
    if (!guarded(section, (void *)f))
        printf("%s.stopped: access violation\n", name);
}

// ---------------------------------------------------------------- startup.*

static void startup(void) {
    static const ULONG versions[] = {0, 0x10070, 0x20070, 0x20071, 0x2006F, 0x20000, 0x10000, 0x30070, 0x10071,
                                     0x70, 0x20170, 0xFFFFFFFF};
    for (unsigned i = 0; i < sizeof versions / sizeof versions[0]; i++) {
        HRESULT h = pStartup(versions[i], 0);
        printf("startup.version.%08lX: %08lX\n", versions[i], (unsigned long)h);
        if (SUCCEEDED(h))
            printf("startup.version.%08lX.shutdown: %08lX\n", versions[i], (unsigned long)pShutdown());
    }
    static const DWORD flags[] = {1, 2, 3, 0x10, 0x12345};
    for (unsigned i = 0; i < sizeof flags / sizeof flags[0]; i++) {
        HRESULT h = pStartup(0x20070, flags[i]);
        printf("startup.flags.%lX: %08lX\n", flags[i], (unsigned long)h);
        if (SUCCEEDED(h))
            pShutdown();
    }
    printf("startup.shutdown_without_startup: %08lX\n", (unsigned long)pShutdown());
    printf("startup.twice.1: %08lX\n", (unsigned long)pStartup(0x20070, 0));
    printf("startup.twice.2: %08lX\n", (unsigned long)pStartup(0x20070, 0));
    printf("startup.twice.shutdown.1: %08lX\n", (unsigned long)pShutdown());
    printf("startup.twice.shutdown.2: %08lX\n", (unsigned long)pShutdown());
    printf("startup.twice.shutdown.3: %08lX\n", (unsigned long)pShutdown());
}

// ---------------------------------------------------------------- muldiv.*

static void muldiv(void) {
    static const LONGLONG c[][4] = {
        {10, 3, 4, 0},
        {10, 3, 4, 2},
        {10, 3, 4, 3},
        {10, 3, 4, -2},
        {-10, 3, 4, 0},
        {-10, 3, 4, 2},
        {-10, 3, 4, -2},
        {10, -3, 4, 0},
        {10, 3, -4, 0},
        {10, 3, -4, 2},
        {1, 1, 0, 0},
        {-1, 1, 0, 0},
        {0, 0, 0, 0},
        {0, 5, 0, 0},
        {5, 7, 0, 3},
        {0x7FFFFFFFFFFFFFFFLL, 2, 1, 0},
        {-0x7FFFFFFFFFFFFFFFLL - 1, 2, 1, 0},
        {0x7FFFFFFFFFFFFFFFLL, -2, 1, 0},
        {0x7FFFFFFFFFFFFFFFLL, 0x7FFFFFFFFFFFFFFFLL, 0x7FFFFFFFFFFFFFFFLL, 0},
        {0x7FFFFFFFFFFFFFFFLL, 3, 2, 0},
        {0x4000000000000000LL, 4, 3, 0},
        {0x7FFFFFFFFFFFFFFFLL, 1, 1, 1},
        {0x7FFFFFFFFFFFFFFFLL, 1, 1, 0x7FFFFFFFFFFFFFFFLL},
        {-0x7FFFFFFFFFFFFFFFLL - 1, 1, -1, 0},
        {-0x7FFFFFFFFFFFFFFFLL - 1, -1, 1, 0},
        {10000000, 1001, 30000, 0},
        {10000000, 1001, 30000, 15000},
        {123456789012LL, 10000000, 48000, 24000},
    };
    for (unsigned i = 0; i < sizeof c / sizeof c[0]; i++)
        printf("muldiv.%u(%llx,%llx,%llx,%llx): %llx\n", i, (unsigned long long)c[i][0], (unsigned long long)c[i][1],
               (unsigned long long)c[i][2], (unsigned long long)c[i][3],
               (unsigned long long)pMulDiv(c[i][0], c[i][1], c[i][2], c[i][3]));
}

// ---------------------------------------------------------------- stride.*

static void stride(void) {
    static const DWORD fmts[] = {20, 21, 22, 23, 24, 25, 26, 28, 31, 32, 35, 36, 41, 50, 51, 80, 81, 0,
                                 MAKEFOURCC('N', 'V', '1', '2'), MAKEFOURCC('Y', 'V', '1', '2'),
                                 MAKEFOURCC('I', '4', '2', '0'), MAKEFOURCC('I', 'Y', 'U', 'V'),
                                 MAKEFOURCC('Y', 'U', 'Y', '2'), MAKEFOURCC('U', 'Y', 'V', 'Y'),
                                 MAKEFOURCC('Y', 'V', 'Y', 'U'), MAKEFOURCC('A', 'Y', 'U', 'V'),
                                 MAKEFOURCC('P', '0', '1', '0'), MAKEFOURCC('P', '0', '1', '6'),
                                 MAKEFOURCC('Y', '2', '1', '0'), MAKEFOURCC('Y', '4', '1', '0'),
                                 MAKEFOURCC('N', 'V', '1', '1'), MAKEFOURCC('Y', '4', '1', 'P'),
                                 MAKEFOURCC('Y', '8', '0', '0'), MAKEFOURCC('M', 'J', 'P', 'G'),
                                 MAKEFOURCC('H', '2', '6', '4'), MAKEFOURCC('W', 'M', 'V', '2'), 0x12345678};
    static const DWORD widths[] = {0, 1, 2, 3, 5, 7, 1920, 0x40000000};
    for (unsigned i = 0; i < sizeof fmts / sizeof fmts[0]; i++)
        for (unsigned j = 0; j < sizeof widths / sizeof widths[0]; j++) {
            LONG s = 0x5A5A5A5A;
            HRESULT h = pStride(fmts[i], widths[j], &s);
            printf("stride.%08lX.%lu: %08lX %ld\n", fmts[i], widths[j], (unsigned long)h, s);
        }
    printf("stride.null_out: %08lX\n", (unsigned long)pStride(22, 4, NULL));
}

// ---------------------------------------------------------------- compressed.*

static IMFMediaType *video_type(void) {
    IMFMediaType *t = NULL;
    pCreateType(&t);
    IMFMediaType_SetGUID(t, &MF_MT_MAJOR_TYPE, &MFMediaType_Video);
    IMFMediaType_SetGUID(t, &MF_MT_SUBTYPE, &MFVideoFormat_NV12);
    IMFMediaType_SetUINT64(t, &MF_MT_FRAME_SIZE, ((UINT64)1920 << 32) | 1080);
    static const UINT8 ud[4] = {1, 2, 3, 4};
    IMFMediaType_SetBlob(t, &MF_MT_USER_DATA, ud, 4);
    return t;
}

static void compressed(void) {
    static const struct {
        const char *name;
        int comp, indep;  // -1 unset
    } c[] = {{"none", -1, -1},          {"comp0", 0, -1},         {"comp1", 1, -1}, {"indep0", -1, 0},
             {"indep1", -1, 1},         {"comp0.indep0", 0, 0},   {"comp1.indep1", 1, 1},
             {"comp0.indep1", 0, 1},    {"comp1.indep0", 1, 0},   {"comp2", 2, -1}};
    for (unsigned i = 0; i < sizeof c / sizeof c[0]; i++) {
        IMFMediaType *t = NULL;
        pCreateType(&t);
        if (c[i].comp >= 0)
            IMFMediaType_SetUINT32(t, &MF_MT_COMPRESSED, c[i].comp);
        if (c[i].indep >= 0)
            IMFMediaType_SetUINT32(t, &MF_MT_ALL_SAMPLES_INDEPENDENT, c[i].indep);
        BOOL b = 7;
        HRESULT h = IMFMediaType_IsCompressedFormat(t, &b);
        printf("compressed.%s: %08lX %d\n", c[i].name, (unsigned long)h, b);
        IMFMediaType_Release(t);
    }
    IMFMediaType *t = video_type();
    BOOL b = 7;
    HRESULT h = IMFMediaType_IsCompressedFormat(t, &b);
    printf("compressed.nv12_full: %08lX %d\n", (unsigned long)h, b);
    if (null_call("compressed.null_out", COMPRESSED_NO_OUT, t, NULL))
        printf("\n");
    IMFMediaType_Release(t);
}

// ---------------------------------------------------------------- isequal.*

static void eq(const char *name, IMFMediaType *a, IMFMediaType *b) {
    DWORD f = 0xA5A5A5A5;
    HRESULT h = IMFMediaType_IsEqual(a, b, &f);
    printf("isequal.%s: %08lX %08lX\n", name, (unsigned long)h, f);
}

static void isequal(void) {
    IMFMediaType *a = video_type(), *b;
    b = video_type();
    eq("same", a, b);
    IMFMediaType_Release(b);
    b = video_type();
    IMFMediaType_SetGUID(b, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    eq("major", a, b);
    IMFMediaType_Release(b);
    b = video_type();
    IMFMediaType_SetGUID(b, &MF_MT_SUBTYPE, &MFVideoFormat_YUY2);
    eq("subtype", a, b);
    IMFMediaType_Release(b);
    b = video_type();
    IMFMediaType_SetUINT64(b, &MF_MT_FRAME_SIZE, ((UINT64)1280 << 32) | 720);
    eq("frame_size", a, b);
    IMFMediaType_Release(b);
    b = video_type();
    static const UINT8 ud[4] = {9, 9, 9, 9};
    IMFMediaType_SetBlob(b, &MF_MT_USER_DATA, ud, 4);
    eq("user_data", a, b);
    IMFMediaType_Release(b);
    b = video_type();
    IMFMediaType_DeleteItem(b, &MF_MT_USER_DATA);
    eq("user_data_missing", a, b);
    IMFMediaType_Release(b);
    b = video_type();
    IMFMediaType_SetUINT32(b, &MF_MT_INTERLACE_MODE, 2);
    eq("extra_item", a, b);
    eq("extra_item_reversed", b, a);
    IMFMediaType_Release(b);
    b = video_type();
    IMFMediaType_SetUINT32(b, &MF_MT_FRAME_SIZE, 5);
    eq("frame_size_type", a, b);
    IMFMediaType_Release(b);
    b = video_type();
    IMFMediaType_DeleteItem(b, &MF_MT_SUBTYPE);
    eq("subtype_missing", a, b);
    IMFMediaType_SetGUID(b, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    eq("major_differs_subtype_missing", a, b);
    IMFMediaType_Release(b);
    b = video_type();
    IMFMediaType_SetUINT32(b, &MF_MT_USER_DATA, 1);
    eq("user_data_type", a, b);
    IMFMediaType_Release(b);
    IMFMediaType *e1 = NULL, *e2 = NULL;
    pCreateType(&e1);
    pCreateType(&e2);
    eq("empty_empty", e1, e2);
    eq("full_empty", a, e1);
    eq("empty_full", e1, a);
    IMFMediaType_SetGUID(e1, &MF_MT_MAJOR_TYPE, &MFMediaType_Video);
    eq("major_only_vs_full", e1, a);
    DWORD flags = 0;
    if (null_call("isequal.null", EQUAL, a, &flags))
        printf(" %08lX\n", flags);
    if (null_call("isequal.null_flags", EQUAL_NO_FLAGS, a, NULL))
        printf("\n");
    IMFMediaType_Release(e1);
    IMFMediaType_Release(e2);
    IMFMediaType_Release(a);
}

// ---------------------------------------------------------------- compare.*

static IMFAttributes *store(int k1, int k2) {  // -1 = absent
    IMFAttributes *s = NULL;
    pCreateAttrs(&s, 2);
    if (k1 >= 0)
        IMFAttributes_SetUINT32(s, &MF_MT_AVG_BITRATE, k1);
    if (k2 >= 0)
        IMFAttributes_SetUINT32(s, &MF_MT_INTERLACE_MODE, k2);
    return s;
}

static void compare(void) {
    static const struct {
        const char *name;
        int a1, a2, b1, b2;
    } p[] = {{"same", 1, 2, 1, 2},      {"subset", 1, -1, 1, 2}, {"superset", 1, 2, 1, -1},
             {"differ", 1, 2, 1, 3},    {"disjoint", 1, -1, -1, 2}, {"empty_full", -1, -1, 1, 2},
             {"full_empty", 1, 2, -1, -1}, {"empty_empty", -1, -1, -1, -1},
             {"subset_differ", 1, -1, 5, 2}, {"superset_differ", 1, 2, 5, -1}};
    static const char *types[] = {"our", "their", "all", "intersection", "smaller", "five"};
    for (unsigned i = 0; i < sizeof p / sizeof p[0]; i++) {
        IMFAttributes *a = store(p[i].a1, p[i].a2), *b = store(p[i].b1, p[i].b2);
        for (unsigned t = 0; t < 6; t++) {
            BOOL r = 7;
            HRESULT h = IMFAttributes_Compare(a, b, (MF_ATTRIBUTES_MATCH_TYPE)t, &r);
            printf("compare.%s.%s: %08lX %d\n", p[i].name, types[t], (unsigned long)h, r);
        }
        IMFAttributes_Release(a);
        IMFAttributes_Release(b);
    }
    IMFAttributes *a = store(1, 2);
    if (null_call("compare.null_other", COMPARE_NO_OTHER, a, NULL))
        printf("\n");
    if (null_call("compare.null_out", COMPARE_NO_OUT, a, NULL))
        printf("\n");
    IMFAttributes_Release(a);
}

// ---------------------------------------------------------------- dm.*

// A non-device object that records the interfaces asked of it.
static GUID asked[16];
static unsigned nasked;
static HRESULT WINAPI fake_qi(IUnknown *This, REFIID iid, void **out) {
    if (nasked < 16)
        asked[nasked++] = *iid;
    if (out)
        *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI fake_ref(IUnknown *This) {
    return 2;
}
static IUnknownVtbl fake_vtbl = {fake_qi, fake_ref, fake_ref};
static IUnknown fake = {&fake_vtbl};

static IMFDXGIDeviceManager *lock_dm;
static HRESULT lock_hr_nonblock;
static DWORD WINAPI lock_thread(void *p) {
    ID3D11Device *d = NULL;
    HANDLE h = NULL;
    IMFDXGIDeviceManager_OpenDeviceHandle(lock_dm, &h);
    lock_hr_nonblock = IMFDXGIDeviceManager_LockDevice(lock_dm, h, &IID_ID3D11Device, (void **)&d, FALSE);
    if (SUCCEEDED(lock_hr_nonblock)) {
        IMFDXGIDeviceManager_UnlockDevice(lock_dm, h, FALSE);
        ID3D11Device_Release(d);
    }
    // Blocking: waits until the main thread unlocks.
    HRESULT b = IMFDXGIDeviceManager_LockDevice(lock_dm, h, &IID_ID3D11Device, (void **)&d, TRUE);
    if (SUCCEEDED(b)) {
        IMFDXGIDeviceManager_UnlockDevice(lock_dm, h, FALSE);
        ID3D11Device_Release(d);
    }
    IMFDXGIDeviceManager_CloseDeviceHandle(lock_dm, h);
    return (DWORD)b;
}

static ID3D11Device *make_device(void) {
    HMODULE m = LoadLibraryA("d3d11.dll");
    D3dFn create = m ? (D3dFn)GetProcAddress(m, "D3D11CreateDevice") : NULL;
    ID3D11Device *d = NULL;
    if (!create)
        return NULL;
    // Hardware first, then WARP; with video support, then without.
    static const UINT drivers[] = {1, 5};  // D3D_DRIVER_TYPE_HARDWARE, _WARP
    static const UINT flags[] = {0x800, 0};  // D3D11_CREATE_DEVICE_VIDEO_SUPPORT
    for (unsigned f = 0; f < 2; f++)
        for (unsigned i = 0; i < 2; i++)
            if (SUCCEEDED(create(NULL, drivers[i], NULL, flags[f], NULL, 0, 7, &d, NULL, NULL)))
                return d;
    return NULL;
}

static void dm(void) {
    UINT token = 0, token2 = 0;
    IMFDXGIDeviceManager *m = NULL, *m2 = NULL;
    printf("dm.create: %08lX\n", (unsigned long)pCreateDm(&token, &m));
    printf("dm.create_second: %08lX\n", (unsigned long)pCreateDm(&token2, &m2));
    printf("dm.tokens_differ: %s\n", token != token2 ? "yes" : "no");
    if (null_call("dm.create_null_token", MANAGER_NO_TOKEN, NULL, &m2))
        printf("\n");
    HANDLE h = (HANDLE)1;
    printf("dm.open_before_reset: %08lX handle_zero=%s\n", (unsigned long)IMFDXGIDeviceManager_OpenDeviceHandle(m, &h),
           h ? "no" : "yes");
    printf("dm.test_before_reset: %08lX\n", (unsigned long)IMFDXGIDeviceManager_TestDevice(m, (HANDLE)1));
    printf("dm.close_before_reset: %08lX\n", (unsigned long)IMFDXGIDeviceManager_CloseDeviceHandle(m, (HANDLE)1));
    printf("dm.reset_null: %08lX\n", (unsigned long)IMFDXGIDeviceManager_ResetDevice(m, NULL, token));
    nasked = 0;
    printf("dm.reset_fake: %08lX\n", (unsigned long)IMFDXGIDeviceManager_ResetDevice(m, &fake, token));
    for (unsigned i = 0; i < nasked; i++) {
        printf("dm.reset_fake.asked.%u: ", i);
        guid(&asked[i]);
        printf("\n");
    }
    nasked = 0;
    printf("dm.reset_fake_bad_token: %08lX\n", (unsigned long)IMFDXGIDeviceManager_ResetDevice(m, &fake, token + 1));
    printf("dm.reset_fake_bad_token.asked: %u\n", nasked);

    ID3D11Device *d = make_device();
    printf("dm.d3d11_device: %s\n", d ? "yes" : "no");
    if (d) {
        printf("dm.reset_bad_token: %08lX\n", (unsigned long)IMFDXGIDeviceManager_ResetDevice(m, (IUnknown *)d, token + 1));
        printf("dm.reset: %08lX\n", (unsigned long)IMFDXGIDeviceManager_ResetDevice(m, (IUnknown *)d, token));
        HANDLE hs[70];
        unsigned n = 0;
        HRESULT last = S_OK;
        for (; n < 70; n++) {
            hs[n] = NULL;
            last = IMFDXGIDeviceManager_OpenDeviceHandle(m, &hs[n]);
            if (FAILED(last))
                break;
        }
        printf("dm.open_count: %u last=%08lX\n", n, (unsigned long)last);
        int distinct = 1;
        for (unsigned i = 0; i < n; i++)
            for (unsigned j = i + 1; j < n; j++)
                if (hs[i] == hs[j])
                    distinct = 0;
        printf("dm.handles_distinct: %s\n", distinct ? "yes" : "no");
        printf("dm.handles_nonzero: %s\n", n && hs[0] ? "yes" : "no");
        HANDLE first = hs[0];
        printf("dm.close: %08lX\n", (unsigned long)IMFDXGIDeviceManager_CloseDeviceHandle(m, first));
        printf("dm.close_again: %08lX\n", (unsigned long)IMFDXGIDeviceManager_CloseDeviceHandle(m, first));
        printf("dm.test_closed: %08lX\n", (unsigned long)IMFDXGIDeviceManager_TestDevice(m, first));
        ID3D11Device *o = NULL;
        printf("dm.lock_closed: %08lX\n",
               (unsigned long)IMFDXGIDeviceManager_LockDevice(m, first, &IID_ID3D11Device, (void **)&o, FALSE));
        HANDLE again = NULL;
        IMFDXGIDeviceManager_OpenDeviceHandle(m, &again);
        printf("dm.reopen_same_value: %s\n", again == first ? "yes" : "no");
        for (unsigned i = 1; i < n; i++)
            IMFDXGIDeviceManager_CloseDeviceHandle(m, hs[i]);
        printf("dm.test_null: %08lX\n", (unsigned long)IMFDXGIDeviceManager_TestDevice(m, NULL));
        printf("dm.test_bogus: %08lX\n", (unsigned long)IMFDXGIDeviceManager_TestDevice(m, (HANDLE)0x12345));
        printf("dm.test_open: %08lX\n", (unsigned long)IMFDXGIDeviceManager_TestDevice(m, again));
        void *svc = NULL;
        HRESULT hs1 = IMFDXGIDeviceManager_GetVideoService(m, again, &IID_ID3D11Device, &svc);
        printf("dm.service_device: %08lX same=%s\n", (unsigned long)hs1, svc == (void *)d ? "yes" : "no");
        if (svc)
            IUnknown_Release((IUnknown *)svc);
        svc = NULL;
        printf("dm.service_video_device: %08lX\n",
               (unsigned long)IMFDXGIDeviceManager_GetVideoService(m, again, &IID_ID3D11VideoDevice, &svc));
        if (svc)
            IUnknown_Release((IUnknown *)svc);
        svc = NULL;
        printf("dm.service_unknown_iid: %08lX\n",
               (unsigned long)IMFDXGIDeviceManager_GetVideoService(m, again, &IID_IMFMediaType, &svc));
        printf("dm.lock: %08lX\n",
               (unsigned long)IMFDXGIDeviceManager_LockDevice(m, again, &IID_ID3D11Device, (void **)&o, FALSE));
        ID3D11Device *o2 = NULL;
        printf("dm.lock_twice_same_handle: %08lX\n",
               (unsigned long)IMFDXGIDeviceManager_LockDevice(m, again, &IID_ID3D11Device, (void **)&o2, FALSE));
        HANDLE other = NULL;
        IMFDXGIDeviceManager_OpenDeviceHandle(m, &other);
        ID3D11Device *o3 = NULL;
        printf("dm.lock_other_handle_same_thread: %08lX\n",
               (unsigned long)IMFDXGIDeviceManager_LockDevice(m, other, &IID_ID3D11Device, (void **)&o3, FALSE));
        if (o3) {
            ID3D11Device_Release(o3);
            IMFDXGIDeviceManager_UnlockDevice(m, other, FALSE);
        }
        printf("dm.unlock_other: %08lX\n", (unsigned long)IMFDXGIDeviceManager_UnlockDevice(m, other, FALSE));
        if (o2) {
            ID3D11Device_Release(o2);
            printf("dm.unlock_1: %08lX\n", (unsigned long)IMFDXGIDeviceManager_UnlockDevice(m, again, FALSE));
        }
        // Another thread: a non-blocking lock while we hold it, then a blocking one.
        lock_dm = m;
        HANDLE t = CreateThread(NULL, 0, lock_thread, NULL, 0, NULL);
        DWORD w = WaitForSingleObject(t, 500);
        printf("dm.thread_nonblock_while_locked: %08lX\n", (unsigned long)lock_hr_nonblock);
        printf("dm.thread_blocks_while_locked: %s\n", w == WAIT_TIMEOUT ? "yes" : "no");
        printf("dm.unlock_2: %08lX\n", (unsigned long)IMFDXGIDeviceManager_UnlockDevice(m, again, FALSE));
        printf("dm.unlock_extra: %08lX\n", (unsigned long)IMFDXGIDeviceManager_UnlockDevice(m, again, FALSE));
        w = WaitForSingleObject(t, 5000);
        DWORD code = 0;
        GetExitCodeThread(t, &code);
        printf("dm.thread_blocking_lock: %s %08lX\n", w == WAIT_OBJECT_0 ? "done" : "stuck", (unsigned long)code);
        CloseHandle(t);
        if (o)
            ID3D11Device_Release(o);
        // A second ResetDevice: what the old handles answer.
        printf("dm.reset_same_device: %08lX\n", (unsigned long)IMFDXGIDeviceManager_ResetDevice(m, (IUnknown *)d, token));
        printf("dm.test_after_reset_same: %08lX\n", (unsigned long)IMFDXGIDeviceManager_TestDevice(m, again));
        ID3D11Device *d2 = make_device();
        if (d2) {
            printf("dm.reset_new_device: %08lX\n",
                   (unsigned long)IMFDXGIDeviceManager_ResetDevice(m, (IUnknown *)d2, token));
            printf("dm.test_after_reset_new: %08lX\n", (unsigned long)IMFDXGIDeviceManager_TestDevice(m, again));
            o = NULL;
            printf("dm.lock_after_reset_new: %08lX\n",
                   (unsigned long)IMFDXGIDeviceManager_LockDevice(m, again, &IID_ID3D11Device, (void **)&o, FALSE));
            printf("dm.close_after_reset_new: %08lX\n",
                   (unsigned long)IMFDXGIDeviceManager_CloseDeviceHandle(m, again));
            printf("dm.close_after_reset_new_again: %08lX\n",
                   (unsigned long)IMFDXGIDeviceManager_CloseDeviceHandle(m, again));
            ID3D11Device_Release(d2);
        }
        ID3D11Device_Release(d);
    }
    IMFDXGIDeviceManager_Release(m);
}

// ---------------------------------------------------------------- invoke.*

static DWORD main_tid;
static volatile LONG invoked;
static HANDLE gate;
static volatile LONG event_at_invoke = -1, hr_status_at_invoke;
static DWORD invoke_tid;

static HRESULT WINAPI cb_qi(IMFAsyncCallback *This, REFIID iid, void **out) {
    if (IsEqualGUID(iid, &IID_IUnknown) || IsEqualGUID(iid, &IID_IMFAsyncCallback)) {
        *out = This;
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI cb_ref(IMFAsyncCallback *This) {
    return 2;
}
static HRESULT WINAPI cb_params(IMFAsyncCallback *This, DWORD *flags, DWORD *queue) {
    return E_NOTIMPL;
}
static HRESULT WINAPI cb_invoke(IMFAsyncCallback *This, IMFAsyncResult *r) {
    invoke_tid = GetCurrentThreadId();
    MFASYNCRESULT *ar = (MFASYNCRESULT *)r;
    event_at_invoke = ar->hEvent ? (WaitForSingleObject(ar->hEvent, 0) == WAIT_OBJECT_0) : 2;
    hr_status_at_invoke = IMFAsyncResult_GetStatus(r);
    InterlockedExchange(&invoked, 1);
    WaitForSingleObject(gate, 2000);  // never deadlocks if Invoke runs on the caller
    return S_OK;
}
static IMFAsyncCallbackVtbl cb_vtbl = {cb_qi, cb_ref, cb_ref, cb_params, cb_invoke};
static IMFAsyncCallback cb = {&cb_vtbl};

static void invoke_one(const char *name, int with_event) {
    IMFAsyncResult *r = NULL;
    invoked = 0;
    event_at_invoke = -1;
    gate = CreateEventA(NULL, TRUE, FALSE, NULL);
    HRESULT h = pCreateAr(NULL, &cb, NULL, &r);
    printf("invoke.%s.create: %08lX\n", name, (unsigned long)h);
    if (FAILED(h))
        return;
    HANDLE ev = NULL;
    if (with_event) {
        ev = CreateEventA(NULL, TRUE, FALSE, NULL);
        ((MFASYNCRESULT *)r)->hEvent = ev;
    }
    IMFAsyncResult_SetStatus(r, 0x80004005);
    h = pInvoke(r);
    LONG before = invoked;
    printf("invoke.%s.hr: %08lX\n", name, (unsigned long)h);
    printf("invoke.%s.ran_before_return: %s\n", name, before ? "yes" : "no");
    SetEvent(gate);
    for (int i = 0; i < 300 && !invoked; i++)
        Sleep(10);
    printf("invoke.%s.ran: %s\n", name, invoked ? "yes" : "no");
    if (invoked) {
        printf("invoke.%s.caller_thread: %s\n", name, invoke_tid == main_tid ? "yes" : "no");
        printf("invoke.%s.status_seen: %08lX\n", name, (unsigned long)hr_status_at_invoke);
        printf("invoke.%s.event_signalled_at_invoke: %s\n", name,
               event_at_invoke == 2 ? "no event" : event_at_invoke ? "yes" : "no");
    }
    if (ev) {
        DWORD w = WaitForSingleObject(ev, 3000);
        printf("invoke.%s.event_signalled_after: %s\n", name, w == WAIT_OBJECT_0 ? "yes" : "no");
        printf("invoke.%s.event_still_set_in_result: %s\n", name,
               ((MFASYNCRESULT *)r)->hEvent == ev ? "yes" : "no");
        Sleep(100);
    }
    IMFAsyncResult_Release(r);
    CloseHandle(gate);
}

static void invoke(void) {
    main_tid = GetCurrentThreadId();
    invoke_one("no_startup", 0);
    printf("invoke.null: %08lX\n", (unsigned long)pInvoke(NULL));
    printf("invoke.startup: %08lX\n", (unsigned long)pStartup(0x20070, 0));
    invoke_one("plain", 0);
    invoke_one("event", 1);
    IMFAsyncResult *r = NULL;
    printf("invoke.create_null_callback: %08lX\n", (unsigned long)pCreateAr(NULL, NULL, NULL, &r));
    /* Invoking a result without a callback ends the process with an
       access violation on Windows (run 50536350875): not invoked here. */
    if (r) IMFAsyncResult_Release(r);
    printf("invoke.create_null_out: %08lX\n", (unsigned long)pCreateAr(NULL, &cb, NULL, NULL));
    pShutdown();
}

int main(void) {
    HMODULE m = LoadLibraryA("mfplat.dll");
    printf("mfplat: %s\n", m ? "loaded" : "absent");
    if (!m)
        return 1;
    pStartup = (StartupFn)GetProcAddress(m, "MFStartup");
    pShutdown = (ShutdownFn)GetProcAddress(m, "MFShutdown");
    pCreateAttrs = (CreateAttrsFn)GetProcAddress(m, "MFCreateAttributes");
    pCreateType = (CreateTypeFn)GetProcAddress(m, "MFCreateMediaType");
    pCreateDm = (CreateDmFn)GetProcAddress(m, "MFCreateDXGIDeviceManager");
    pCreateAr = (CreateArFn)GetProcAddress(m, "MFCreateAsyncResult");
    pInvoke = (InvokeFn)GetProcAddress(m, "MFInvokeCallback");
    pMulDiv = (MulDivFn)GetProcAddress(m, "MFllMulDiv");
    pStride = (StrideFn)GetProcAddress(m, "MFGetStrideForBitmapInfoHeader");
    if (!pStartup || !pShutdown || !pCreateAttrs || !pCreateType || !pCreateDm || !pCreateAr || !pInvoke ||
        !pMulDiv || !pStride) {
        printf("mfplat: missing export\n");
        return 1;
    }
    setvbuf(stdout, NULL, _IONBF, 0);
    startup();
    muldiv();
    stride();
    invoke();
    pStartup(0x20070, 0);
    AddVectoredExceptionHandler(1, on_fault);
    run("compressed", compressed);
    run("isequal", isequal);
    run("compare", compare);
    run("dm", dm);
    pShutdown();
    printf("done\n");
    return 0;
}
