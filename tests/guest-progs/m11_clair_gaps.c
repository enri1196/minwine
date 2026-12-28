// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
// link: ole32 oleaut32 ws2_32
//
// M11, Clair Obscur's imports from kernel32, ole32, shell32, ws2_32,
// vcruntime140, setupapi and iphlpapi (D907), each through its documented
// contract. Self-checking (D49, oracle = no): several have no Wine
// counterpart, and what D907 calls inferred is printed as "observe" lines,
// which never fail, for a native run to settle. The functions are looked
// up with GetProcAddress, so a missing export is a FAIL line, not a load
// error. Relations only: no handles, addresses, times or pids.
//
//   jobs        IsProcessInJob of this process and a job it is not in is
//               FALSE (Learn); with a NULL job the answer is observed; a
//               bad process handle fails
//   thread times GetThreadTimes of this thread: a creation time before now,
//               exit time 0, user time after a busy loop; of an ended
//               thread: an exit time not before its creation; a bad handle
//               fails
//   group affinity SetThreadGroupAffinity to group 0 with this thread's
//               mask succeeds and gives back group 0 and a mask; group 1
//               and reserved words are observed
//   memory notifications CreateMemoryResourceNotification of both kinds
//               gives handles whose QueryMemoryResourceNotification state
//               is a wait's; never both signaled (Learn: there is a range
//               where neither is); type 2 observed
//   WER         WerRegisterRuntimeExceptionModule: if the first 16 succeed,
//               the 17th is HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)
//               (Learn); the first answer is observed
//   PropVariantCopy  strings, a BSTR with an embedded NUL, a CLSID, a
//               blob, a vector of strings are copied to new memory, an
//               interface gets a reference; an unknown type fails
//   ShellExecuteExW  of a file nobody can open fails; the error, hInstApp
//               and a bad cbSize are observed
//   InetNtopW   IPv4 and IPv6 text, a short buffer WSAEINVAL (native run B9,
//               docs/m11-evidence/typed/B9, "asks: InetNtopW, short: error
//               10022"; Learn has WSA_INVALID_PARAMETER, D1441), a bad family
//               WSAEAFNOSUPPORT (Learn)
//   __RTtypeid  of an object whose complete object locator is built here:
//               its type descriptor
//   setupapi    SetupDiGetClassDevsExW of the monitor interfaces on this
//               computer: each device's DEVPKEY_Device_InstanceId and
//               CM_Get_Device_IDW agree with SetupDiGetDeviceInstanceIdW;
//               an unknown key ERROR_NOT_FOUND (Learn); flags, a machine
//               name, Reserved and a bad DEVINST are observed
//   ICMP        IcmpCreateFile gives a handle IcmpCloseHandle closes; a
//               short reply buffer and a loopback echo are observed
#include <stdio.h>
#include <string.h>
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <objbase.h>
#include <propidl.h>
#include <shellapi.h>
#include <setupapi.h>
#include <cfgmgr32.h>
#include <devpropdef.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void observe(const char *what, long long value, DWORD error) {
    printf("observe %s: %lld %lu\n", what, value, (unsigned long)error);
}

static FARPROC proc_of(const char *dll, const char *name) {
    HMODULE m = LoadLibraryA(dll);
    FARPROC p = m ? GetProcAddress(m, name) : NULL;
    char what[96];
    snprintf(what, sizeof what, "export %s!%s", dll, name);
    check(what, p != NULL);
    return p;
}

#define LOOKUP(type, var, dll, name) type var = (type)(void *)proc_of(dll, name)

static ULONGLONG ft(FILETIME f) { return ((ULONGLONG)f.dwHighDateTime << 32) | f.dwLowDateTime; }

// ------------------------------------------------------------ kernel32

typedef BOOL(WINAPI *is_in_job_t)(HANDLE, HANDLE, PBOOL);
typedef BOOL(WINAPI *thread_times_t)(HANDLE, LPFILETIME, LPFILETIME, LPFILETIME, LPFILETIME);
typedef BOOL(WINAPI *group_affinity_t)(HANDLE, const GROUP_AFFINITY *, PGROUP_AFFINITY);
typedef HANDLE(WINAPI *create_notification_t)(int);
typedef BOOL(WINAPI *query_notification_t)(HANDLE, PBOOL);
typedef HRESULT(WINAPI *wer_register_t)(PCWSTR, PVOID);

static void jobs(void) {
    LOOKUP(is_in_job_t, in_job, "kernel32.dll", "IsProcessInJob");
    if (!in_job)
        return;
    BOOL r = 7;
    BOOL ok = in_job(GetCurrentProcess(), NULL, &r);
    check("job-any-succeeds", ok && (r == TRUE || r == FALSE));
    observe("job-any", r, 0);
    HANDLE job = CreateJobObjectW(NULL, NULL);
    r = 7;
    check("job-other", job && in_job(GetCurrentProcess(), job, &r) && r == FALSE);
    SetLastError(0);
    ok = in_job((HANDLE)(ULONG_PTR)0x1230, NULL, &r);
    check("job-bad-process", !ok);
    observe("job-bad-process-error", ok, GetLastError());
    SetLastError(0);
    ok = in_job(GetCurrentProcess(), CreateEventW(NULL, TRUE, FALSE, NULL), &r);
    observe("job-event-handle", ok, GetLastError());
    CloseHandle(job);
}

static DWORD WINAPI quick(LPVOID p) {
    (void)p;
    return 0;
}

static void thread_times(void) {
    LOOKUP(thread_times_t, times, "kernel32.dll", "GetThreadTimes");
    if (!times)
        return;
    FILETIME c, e, k, u, now;
    volatile unsigned long long x = 0;
    ULONGLONG start = GetTickCount64();
    while (GetTickCount64() - start < 300)
        x += start;
    GetSystemTimeAsFileTime(&now);
    BOOL ok = times(GetCurrentThread(), &c, &e, &k, &u);
    check("times-self", ok && ft(c) != 0 && ft(c) <= ft(now) && ft(e) == 0);
    check("times-self-user", ok && ft(u) + ft(k) > 0);
    HANDLE t = CreateThread(NULL, 0, quick, NULL, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    ok = times(t, &c, &e, &k, &u);
    check("times-ended", ok && ft(c) != 0 && ft(e) >= ft(c));
    CloseHandle(t);
    SetLastError(0);
    ok = times((HANDLE)(ULONG_PTR)0x1230, &c, &e, &k, &u);
    check("times-bad-handle", !ok && GetLastError() == ERROR_INVALID_HANDLE);
}

static void group_affinity(void) {
    LOOKUP(group_affinity_t, set, "kernel32.dll", "SetThreadGroupAffinity");
    if (!set)
        return;
    GROUP_AFFINITY prev, g;
    memset(&prev, 0xCC, sizeof prev);
    memset(&g, 0, sizeof g);
    DWORD_PTR process = 0, system = 0;
    GetProcessAffinityMask(GetCurrentProcess(), &process, &system);
    g.Mask = process;
    BOOL ok = set(GetCurrentThread(), &g, &prev);
    check("group-0", ok && prev.Group == 0 && prev.Mask != 0 && !prev.Reserved[0] && !prev.Reserved[2]);
    if (ok)
        set(GetCurrentThread(), &prev, NULL);
    g.Group = 1;
    SetLastError(0);
    ok = set(GetCurrentThread(), &g, NULL);
    observe("group-1", ok, GetLastError());
    g.Group = 0;
    g.Reserved[1] = 1;
    SetLastError(0);
    ok = set(GetCurrentThread(), &g, NULL);
    observe("group-reserved", ok, GetLastError());
}

static void memory_notifications(void) {
    LOOKUP(create_notification_t, create, "kernel32.dll", "CreateMemoryResourceNotification");
    LOOKUP(query_notification_t, query, "kernel32.dll", "QueryMemoryResourceNotification");
    if (!create || !query)
        return;
    HANDLE low = create(0), high = create(1);
    check("notify-handles", low != NULL && high != NULL);
    BOOL sl = 7, sh = 7;
    check("notify-query", query(low, &sl) && query(high, &sh) && sl <= 1 && sh <= 1);
    check("notify-not-both", !(sl && sh));
    check("notify-wait-low", (WaitForSingleObject(low, 0) == WAIT_OBJECT_0) == sl);
    check("notify-wait-high", (WaitForSingleObject(high, 0) == WAIT_OBJECT_0) == sh);
    observe("notify-low-state", sl, 0);
    observe("notify-high-state", sh, 0);
    SetLastError(0);
    HANDLE bad = create(2);
    observe("notify-type-2", bad != NULL, GetLastError());
    check("notify-close", CloseHandle(low) && CloseHandle(high));
}

static void wer(void) {
    LOOKUP(wer_register_t, reg, "kernel32.dll", "WerRegisterRuntimeExceptionModule");
    if (!reg)
        return;
    HRESULT first = reg(L"C:\\nowhere\\clairwer.dll", NULL);
    observe("wer-first", first, 0);
    int all = first == S_OK;
    for (int i = 1; i < 16; i++)
        all &= reg(L"C:\\nowhere\\clairwer.dll", (PVOID)(ULONG_PTR)i) == S_OK;
    if (all)
        // One that is there already is not registered again (native run 52289337856).
        check("wer-17th", reg(L"C:\\nowhere\\clairwer.dll", (PVOID)16) == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER));
}

// ------------------------------------------------------------ ole32

typedef HRESULT(WINAPI *pv_copy_t)(PROPVARIANT *, const PROPVARIANT *);

static void propvariant_copy(void) {
    LOOKUP(pv_copy_t, copy, "ole32.dll", "PropVariantCopy");
    if (!copy)
        return;
    PROPVARIANT s, d;
    // VT_LPWSTR
    PropVariantInit(&s);
    s.vt = VT_LPWSTR;
    s.pwszVal = CoTaskMemAlloc(12);
    memcpy(s.pwszVal, L"clair", 12);
    memset(&d, 0xCC, sizeof d);
    check("pv-lpwstr", copy(&d, &s) == S_OK && d.vt == VT_LPWSTR && d.pwszVal != s.pwszVal &&
                           wcscmp(d.pwszVal, L"clair") == 0);
    PropVariantClear(&d);
    PropVariantClear(&s);
    // VT_BSTR with an embedded NUL: Windows copies up to it (native runs B18,
    // 52176390013, and D9, 52177297165; D1487)
    s.vt = VT_BSTR;
    s.bstrVal = SysAllocStringLen(L"a\0b", 3);
    check("pv-bstr", copy(&d, &s) == S_OK && d.vt == VT_BSTR && d.bstrVal != s.bstrVal &&
                         SysStringLen(d.bstrVal) == 1 && memcmp(d.bstrVal, L"a", 4) == 0);
    PropVariantClear(&d);
    PropVariantClear(&s);
    // VT_CLSID
    s.vt = VT_CLSID;
    s.puuid = CoTaskMemAlloc(sizeof(CLSID));
    memset(s.puuid, 0x5A, sizeof(CLSID));
    check("pv-clsid",
          copy(&d, &s) == S_OK && d.puuid != s.puuid && memcmp(d.puuid, s.puuid, sizeof(CLSID)) == 0);
    PropVariantClear(&d);
    PropVariantClear(&s);
    // VT_BLOB
    s.vt = VT_BLOB;
    s.blob.cbSize = 5;
    s.blob.pBlobData = CoTaskMemAlloc(5);
    memcpy(s.blob.pBlobData, "blob!", 5);
    check("pv-blob", copy(&d, &s) == S_OK && d.blob.cbSize == 5 && d.blob.pBlobData != s.blob.pBlobData &&
                         memcmp(d.blob.pBlobData, "blob!", 5) == 0);
    PropVariantClear(&d);
    PropVariantClear(&s);
    // VT_VECTOR | VT_LPSTR
    s.vt = VT_VECTOR | VT_LPSTR;
    s.calpstr.cElems = 2;
    s.calpstr.pElems = CoTaskMemAlloc(2 * sizeof(LPSTR));
    s.calpstr.pElems[0] = CoTaskMemAlloc(3);
    memcpy(s.calpstr.pElems[0], "e1", 3);
    s.calpstr.pElems[1] = CoTaskMemAlloc(3);
    memcpy(s.calpstr.pElems[1], "e2", 3);
    check("pv-vector", copy(&d, &s) == S_OK && d.calpstr.cElems == 2 && d.calpstr.pElems != s.calpstr.pElems &&
                           d.calpstr.pElems[1] != s.calpstr.pElems[1] && strcmp(d.calpstr.pElems[1], "e2") == 0);
    PropVariantClear(&d);
    PropVariantClear(&s);
    // VT_UNKNOWN: a reference
    IStream *stream = NULL;
    CreateStreamOnHGlobal(NULL, TRUE, &stream);
    s.vt = VT_UNKNOWN;
    s.punkVal = (IUnknown *)stream;
    HRESULT hr = copy(&d, &s);
    ULONG refs = stream ? stream->lpVtbl->AddRef(stream) : 0;
    check("pv-unknown", stream && hr == S_OK && d.punkVal == s.punkVal && refs == 3);
    if (stream) {
        stream->lpVtbl->Release(stream);
        PropVariantClear(&d);
        stream->lpVtbl->Release(stream);
    }
    // VT_I4 and an unknown type
    s.vt = VT_I4;
    s.lVal = -5;
    check("pv-i4", copy(&d, &s) == S_OK && d.vt == VT_I4 && d.lVal == -5);
    s.vt = 0x7FFF;
    hr = copy(&d, &s);
    check("pv-unknown-type", hr == DISP_E_BADVARTYPE && d.vt == VT_I4 && d.lVal == -5);
}

// ------------------------------------------------------------ shell32

typedef BOOL(WINAPI *execute_ex_t)(SHELLEXECUTEINFOW *);

static void shell_execute(void) {
    LOOKUP(execute_ex_t, ex, "shell32.dll", "ShellExecuteExW");
    if (!ex)
        return;
    SHELLEXECUTEINFOW i;
    memset(&i, 0, sizeof i);
    i.cbSize = sizeof i;
    i.fMask = SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS;
    i.lpFile = L"C:\\nowhere\\clair-no-such-file.zzz";
    i.nShow = SW_HIDE;
    SetLastError(0);
    BOOL ok = ex(&i);
    check("execute-missing", !ok && i.hProcess == NULL);
    observe("execute-missing-error", (LONG_PTR)i.hInstApp, GetLastError());
    i.cbSize = 4;
    SetLastError(0);
    ok = ex(&i);
    observe("execute-bad-size", ok, GetLastError());
}

// ------------------------------------------------------------ ws2_32

typedef PCWSTR(WSAAPI *ntop_w_t)(INT, const VOID *, PWSTR, size_t);

static void inet_ntop_w(void) {
    LOOKUP(ntop_w_t, ntop, "ws2_32.dll", "InetNtopW");
    if (!ntop)
        return;
    WCHAR buf[64];
    BYTE v4[4] = {127, 0, 0, 1};
    BYTE v6[16] = {0};
    v6[15] = 1;
    check("ntop-v4", ntop(AF_INET, v4, buf, 64) == buf && wcscmp(buf, L"127.0.0.1") == 0);
    check("ntop-v6", ntop(AF_INET6, v6, buf, 64) == buf && wcscmp(buf, L"::1") == 0);
    WSASetLastError(0);
    check("ntop-short", ntop(AF_INET, v4, buf, 9) == NULL && WSAGetLastError() == WSAEINVAL);
    WSASetLastError(0);
    check("ntop-family", ntop(7, v4, buf, 64) == NULL && WSAGetLastError() == WSAEAFNOSUPPORT);
}

// ------------------------------------------------------------ vcruntime140

typedef void *(__cdecl *typeid_t)(void *);

/// An image-relative RTTI layout (x64, COL_SIG_REV1) in one block: the
/// "image" starts at the block.
static struct {
    unsigned char image[0x200];
    void *vftable[2];
} rtti;

static void rt_typeid(void) {
    LOOKUP(typeid_t, type_id, "vcruntime140.dll", "__RTtypeid");
    if (!type_id)
        return;
    unsigned char *img = rtti.image;
    // The type descriptor at 0x40: pVFTable, spare, ".?AVClair@@".
    memcpy(img + 0x50, ".?AVClair@@", 12);
    // The class hierarchy at 0x80: one base, its array at 0xA0, the base
    // class descriptor at 0xC0 naming the type descriptor.
    DWORD v;
    v = 1;
    memcpy(img + 0x88, &v, 4);
    v = 0xA0;
    memcpy(img + 0x8C, &v, 4);
    v = 0xC0;
    memcpy(img + 0xA0, &v, 4);
    v = 0x40;
    memcpy(img + 0xC0, &v, 4);
    // The locator at 0x100: signature 1, offset 0, cdOffset 0, the type
    // descriptor, the hierarchy, pSelf.
    DWORD col[6] = {1, 0, 0, 0x40, 0x80, 0x100};
    memcpy(img + 0x100, col, sizeof col);
    rtti.vftable[0] = img + 0x100;
    void *object = &rtti.vftable[1];
    check("rttypeid", type_id(&object) == img + 0x40);
}

// ------------------------------------------------------------ setupapi

typedef HDEVINFO(WINAPI *class_devs_ex_t)(const GUID *, PCWSTR, HWND, DWORD, HDEVINFO, PCWSTR, PVOID);
typedef BOOL(WINAPI *enum_info_t)(HDEVINFO, DWORD, PSP_DEVINFO_DATA);
typedef BOOL(WINAPI *instance_id_t)(HDEVINFO, PSP_DEVINFO_DATA, PWSTR, DWORD, PDWORD);
typedef BOOL(WINAPI *device_property_t)(HDEVINFO, PSP_DEVINFO_DATA, const DEVPROPKEY *, DEVPROPTYPE *, PBYTE, DWORD,
                                        PDWORD, DWORD);
typedef BOOL(WINAPI *destroy_t)(HDEVINFO);
typedef DWORD(WINAPI *device_id_t)(DWORD, PWSTR, ULONG, ULONG);

static const GUID monitor_interface = {0xe6f07b5f, 0xee97, 0x4a90, {0xb0, 0x76, 0x33, 0xf5, 0x7b, 0xf4, 0xea, 0xa7}};
static const DEVPROPKEY key_instance = {
    {0x78c34fc8, 0x104a, 0x4aca, {0x9e, 0xa4, 0x52, 0x4d, 0x52, 0x99, 0x6e, 0x57}}, 256};
static const DEVPROPKEY key_unknown = {
    {0x12345678, 0x1234, 0x1234, {0x12, 0x34, 0x12, 0x34, 0x12, 0x34, 0x12, 0x34}}, 77};

static void setupapi(void) {
    LOOKUP(class_devs_ex_t, devs_ex, "setupapi.dll", "SetupDiGetClassDevsExW");
    LOOKUP(enum_info_t, enum_info, "setupapi.dll", "SetupDiEnumDeviceInfo");
    LOOKUP(instance_id_t, instance_id, "setupapi.dll", "SetupDiGetDeviceInstanceIdW");
    LOOKUP(device_property_t, property, "setupapi.dll", "SetupDiGetDevicePropertyW");
    LOOKUP(destroy_t, destroy, "setupapi.dll", "SetupDiDestroyDeviceInfoList");
    LOOKUP(device_id_t, device_id, "setupapi.dll", "CM_Get_Device_IDW");
    if (!devs_ex || !enum_info || !instance_id || !property || !destroy || !device_id)
        return;
    HDEVINFO set = devs_ex(&monitor_interface, NULL, NULL, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE, NULL, NULL, NULL);
    check("devs-ex", set != INVALID_HANDLE_VALUE);
    if (set == INVALID_HANDLE_VALUE)
        return;
    int agree = 1, n = 0;
    SP_DEVINFO_DATA d;
    d.cbSize = sizeof d;
    for (; enum_info(set, n, &d); n++) {
        WCHAR a[200], b[200], c[200];
        DEVPROPTYPE ty = 0;
        DWORD need = 0;
        BOOL ok = instance_id(set, &d, a, 200, NULL) &&
                  property(set, &d, &key_instance, &ty, (PBYTE)b, sizeof b, &need, 0) &&
                  device_id(d.DevInst, c, 200, 0) == CR_SUCCESS;
        agree &= ok && ty == DEVPROP_TYPE_STRING && need == 2 * (wcslen(a) + 1) && wcscmp(a, b) == 0 &&
                 wcscmp(a, c) == 0;
        SetLastError(0);
        ok = property(set, &d, &key_unknown, &ty, (PBYTE)b, sizeof b, &need, 0);
        agree &= !ok && GetLastError() == ERROR_NOT_FOUND;
        SetLastError(0);
        ok = property(set, &d, &key_instance, &ty, (PBYTE)b, sizeof b, &need, 1);
        if (n == 0)
            observe("devprop-flags", ok, GetLastError());
    }
    check("devs-ex-ids-agree", agree);
    printf("monitors listed: %s\n", n > 0 ? "some" : "none");
    // Into the same set: its own handle back.
    HDEVINFO again = devs_ex(&monitor_interface, NULL, NULL, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE, set, NULL, NULL);
    check("devs-ex-into", again == set);
    check("devs-destroy", destroy(set));
    SetLastError(0);
    set = devs_ex(&monitor_interface, NULL, NULL, DIGCF_DEVICEINTERFACE, NULL, L"\\\\nowhere-host", NULL);
    observe("devs-ex-machine", set != INVALID_HANDLE_VALUE, GetLastError());
    if (set != INVALID_HANDLE_VALUE)
        destroy(set);
    SetLastError(0);
    set = devs_ex(&monitor_interface, NULL, NULL, DIGCF_DEVICEINTERFACE, NULL, NULL, (PVOID)1);
    observe("devs-ex-reserved", set != INVALID_HANDLE_VALUE, GetLastError());
    if (set != INVALID_HANDLE_VALUE)
        destroy(set);
    WCHAR buf[8];
    observe("cm-devinst-0", device_id(0, buf, 8, 0), 0);
    check("cm-null-buffer", device_id(1, NULL, 8, 0) == CR_INVALID_POINTER);
}

// ------------------------------------------------------------ iphlpapi

typedef HANDLE(WINAPI *icmp_create_t)(void);
typedef BOOL(WINAPI *icmp_close_t)(HANDLE);
typedef DWORD(WINAPI *icmp_send_t)(HANDLE, ULONG, LPVOID, WORD, PVOID, LPVOID, DWORD, DWORD);

static void icmp(void) {
    LOOKUP(icmp_create_t, create, "iphlpapi.dll", "IcmpCreateFile");
    LOOKUP(icmp_close_t, close_, "iphlpapi.dll", "IcmpCloseHandle");
    LOOKUP(icmp_send_t, send, "iphlpapi.dll", "IcmpSendEcho");
    if (!create || !close_ || !send)
        return;
    HANDLE h = create();
    check("icmp-create", h != INVALID_HANDLE_VALUE && h != NULL);
    char data[8] = "clair33";
    char reply[256];
    SetLastError(0);
    DWORD n = send(h, htonl(INADDR_LOOPBACK), data, sizeof data, NULL, reply, 16, 500);
    check("icmp-short-reply", n == 0);
    observe("icmp-short-reply-error", n, GetLastError());
    SetLastError(0);
    n = send(h, htonl(INADDR_LOOPBACK), data, sizeof data, NULL, reply, sizeof reply, 500);
    observe("icmp-loopback", n, GetLastError());
    check("icmp-close", close_(h));
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    (void)argc;
    (void)argv;
    jobs();
    thread_times();
    group_affinity();
    memory_notifications();
    wer();
    propvariant_copy();
    shell_execute();
    inet_ntop_w();
    rt_typeid();
    setupapi();
    icmp();
    printf("fails: %d\n", fails);
    return fails != 0;
}
