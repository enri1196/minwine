// level: crt
// link: user32 gdi32 advapi32 version setupapi
// rc: m10_dxvk_imports.rc
//
// M10 slice 4 (D764): the functions DXVK 3.2.1 imports that minwine
// gained, each through its documented contract, and the values D764 calls
// inferred printed as "observe" lines for the native run
// (.github/workflows/m10-dxvk-windows.yml) to settle. I-wchar and I-version
// check what native run 48496565596 showed (D767); I-version's W size what
// native run 48503769901 showed (D768).
//
//   check I-wchar    fputwc, putwc, getwc and ungetwc on a binary stream
//                    from _wfopen_s, in the "C" locale: each wchar_t written
//                    as its two UTF-16LE bytes, U+263A included, and read
//                    back two bytes at a time, a pushed-back Q first
//   check I-mbs      mbsrtowcs: counting with a NULL destination, a short
//                    destination leaving *src after the last character, the
//                    terminator setting *src to NULL
//   check I-coll     strcoll's sign is strcmp's in the "C" locale; strxfrm
//                    gives the length and, with room, the string
//   check I-wcsftime wcsftime gives strftime's text, widened
//   check I-session  ProcessIdToSessionId of this process succeeds; a process
//                    that does not exist fails (observe the error)
//   check I-affinity SetProcessAffinityMask: the system mask succeeds, 0 and
//                    a mask beyond the system's fail with
//                    ERROR_INVALID_PARAMETER
//   check I-luid     AllocateLocallyUniqueId: two LUIDs, not zero, different
//   check I-version  the ANSI version functions on this program (its
//                    m10_dxvk_imports.rc): the size, the block, its
//                    VS_FIXEDFILEINFO (FILEVERSION 10.0.1.2) and translation
//                    through VerQueryValueA; the A size is 2 * the RT_VERSION
//                    resource's size + 4, and FileDescription comes back in
//                    ANSI; GetFileVersionInfoSizeW's size equals the A size
//                    and GetFileVersionInfoW takes it; whether its block is
//                    A's and what it leaves in the room after it are observed
//   check I-display  EnumDisplayDevicesA names what EnumDisplayDevicesW does;
//                    GetDisplayConfigBufferSizes and QueryDisplayConfig give
//                    one active path per attached display, its source mode
//                    the display's EnumDisplaySettingsW size and position,
//                    and DisplayConfigGetDeviceInfo's source name its GDI
//                    name; bad flags are ERROR_INVALID_PARAMETER and a short
//                    array ERROR_INSUFFICIENT_BUFFER (Learn)
//   check I-kmt      D3DKMTOpenAdapterFromLuid of the path's adapter LUID,
//                    D3DKMTCreateDevice on it, D3DKMTDestroyDevice and
//                    D3DKMTCloseAdapter; D3DKMT_OPENADAPTERFROMLUID is 12
//                    bytes, so nothing after them is touched; the other
//                    statuses are observed
//   check I-setupapi SetupDiGetClassDevsW for monitor interfaces gives a set
//                    and SetupDiDestroyDeviceInfoList frees it; what the set
//                    holds is observed
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. NTSTATUS values print as their names, or an unknown one
// as its fields (statusname.h).
#define INITGUID
#include <locale.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <wchar.h>
#include <windows.h>
#include <setupapi.h>

#include "statusname.h"

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

// ---------------------------------------------------------------- ucrtbase

static void wchar_io(void) {
    FILE *f = NULL;
    errno_t e = _wfopen_s(&f, L"m10_wchar.txt", L"w+b");
    if (e || !f) {
        FAIL("I-wchar: _wfopen_s %d", e);
        return;
    }
    wint_t a = fputwc(L'A', f), b = putwc(L'z', f), c = fputwc(0x263A, f);
    rewind(f);
    unsigned char bytes[8] = {0};
    size_t n = fread(bytes, 1, sizeof bytes, f);
    rewind(f);
    wint_t r1 = getwc(f), u = ungetwc(L'Q', f), r2 = getwc(f), r3 = getwc(f), r4 = getwc(f), r5 = getwc(f);
    fclose(f);
    DeleteFileW(L"m10_wchar.txt");
    static const unsigned char want[6] = {0x41, 0x00, 0x7a, 0x00, 0x3a, 0x26};
    int ok = a == L'A' && b == L'z' && c == 0x263A && n == 6 && !memcmp(bytes, want, 6) && r1 == L'A' && u == L'Q' &&
             r2 == L'Q' && r3 == L'z' && r4 == 0x263A && r5 == WEOF;
    if (!ok)
        FAIL("I-wchar: fputwc %x putwc %x U+263A %x, %zu bytes %02x %02x %02x %02x %02x %02x; getwc %x ungetwc %x then "
             "%x %x %x %x",
             a, b, c, n, bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], r1, u, r2, r3, r4, r5);
    else
        printf("check I-wchar: A, z and U+263A written as UTF-16LE (41 00 7a 00 3a 26); read back two bytes each with "
               "a pushed-back Q, then WEOF\n");
}

static void mbs(void) {
    const char *text = "hello", *src = text;
    mbstate_t st;
    memset(&st, 0, sizeof st);
    size_t all = mbsrtowcs(NULL, &src, 0, &st);
    wchar_t buf[8] = {0};
    src = text;
    size_t part = mbsrtowcs(buf, &src, 3, &st);
    const char *after = src;
    size_t rest = mbsrtowcs(buf + 3, &src, 8, &st);
    if (all != 5 || part != 3 || after != text + 3 || rest != 2 || src != NULL || wcscmp(buf, L"hello"))
        FAIL("I-mbs: %zu, %zu then *src+%d, %zu then *src %p, \"%ls\"", all, part, (int)(after - text), rest,
             (const void *)src, buf);
    else
        printf("check I-mbs: counted 5; 3 stored with *src after them; the rest and *src NULL\n");
}

static int sign(int v) {
    return (v > 0) - (v < 0);
}

static void coll(void) {
    static const char *pairs[][2] = {{"abc", "abd"}, {"b", "a"}, {"same", "same"}, {"Z", "a"}, {"", "x"}};
    int ok = 1;
    for (size_t i = 0; i < sizeof pairs / sizeof pairs[0]; i++)
        if (sign(strcoll(pairs[i][0], pairs[i][1])) != sign(strcmp(pairs[i][0], pairs[i][1])))
            ok = 0;
    char out[16];
    memset(out, '#', sizeof out);
    size_t n = strxfrm(out, "minwine", sizeof out);
    size_t need = strxfrm(NULL, "minwine", 0);
    if (!ok || n != 7 || strcmp(out, "minwine") || need != 7)
        FAIL("I-coll: strcoll agrees %d, strxfrm %zu \"%.8s\", length %zu", ok, n, out, need);
    else
        printf("check I-coll: strcoll orders as strcmp; strxfrm 7 and the string\n");
}

static void ftime_wide(void) {
    struct tm t = {0};
    t.tm_year = 126;
    t.tm_mon = 11;
    t.tm_mday = 9;
    t.tm_hour = 21;
    t.tm_min = 5;
    t.tm_sec = 7;
    t.tm_wday = 3;
    t.tm_yday = 342;
    char narrow[128];
    wchar_t wide[128];
    size_t n = strftime(narrow, sizeof narrow, "%Y-%m-%d %H:%M:%S %a %b %j %% %c", &t);
    size_t w = wcsftime(wide, 128, L"%Y-%m-%d %H:%M:%S %a %b %j %% %c", &t);
    wchar_t widened[128];
    for (size_t i = 0; i <= n; i++)
        widened[i] = (unsigned char)narrow[i];
    wchar_t tiny[4];
    size_t none = wcsftime(tiny, 4, L"%Y-%m", &t);
    if (!n || w != n || wcscmp(wide, widened) || none != 0)
        FAIL("I-wcsftime: strftime %zu \"%s\", wcsftime %zu \"%ls\", short buffer %zu", n, narrow, w, wide, none);
    else
        printf("check I-wcsftime: \"%ls\"; 0 when it does not fit\n", wide);
}

// ---------------------------------------------------------------- kernel32, advapi32

static void session(void) {
    DWORD s = 0xFFFF, s2 = 0xFFFF;
    BOOL ok = ProcessIdToSessionId(GetCurrentProcessId(), &s);
    SetLastError(0);
    BOOL bad = ProcessIdToSessionId(0xFFFFFFF0, &s2);
    DWORD e = GetLastError();
    printf("observe I-session: this process in session %lu; a process that does not exist: %d, error %lu\n", s, bad,
           e);
    if (!ok || bad)
        FAIL("I-session: this process %d, one that does not exist %d", ok, bad);
    else
        printf("check I-session: this process's session; none for a process that does not exist\n");
}

static void affinity(void) {
    DWORD_PTR proc = 0, sys = 0;
    if (!GetProcessAffinityMask(GetCurrentProcess(), &proc, &sys) || !sys) {
        FAIL("I-affinity: GetProcessAffinityMask");
        return;
    }
    BOOL same = SetProcessAffinityMask(GetCurrentProcess(), sys);
    SetLastError(0);
    BOOL zero = SetProcessAffinityMask(GetCurrentProcess(), 0);
    DWORD ez = GetLastError();
    DWORD_PTR beyond = ~sys;
    SetLastError(0);
    BOOL over = beyond ? SetProcessAffinityMask(GetCurrentProcess(), beyond) : FALSE;
    DWORD eo = beyond ? GetLastError() : ERROR_INVALID_PARAMETER;
    if (!same || zero || ez != ERROR_INVALID_PARAMETER || over || eo != ERROR_INVALID_PARAMETER)
        FAIL("I-affinity: system mask %d, 0 %d (%lu), beyond %d (%lu)", same, zero, ez, over, eo);
    else
        printf("check I-affinity: the system mask set; 0 and a mask beyond it ERROR_INVALID_PARAMETER\n");
}

static void luid(void) {
    LUID a = {0}, b = {0};
    BOOL ra = AllocateLocallyUniqueId(&a), rb = AllocateLocallyUniqueId(&b);
    int zero = (!a.LowPart && !a.HighPart) || (!b.LowPart && !b.HighPart);
    int same = a.LowPart == b.LowPart && a.HighPart == b.HighPart;
    if (!ra || !rb || zero || same)
        FAIL("I-luid: %d %d, %08lx:%08lx and %08lx:%08lx", ra, rb, a.HighPart, a.LowPart, b.HighPart, b.LowPart);
    else
        printf("check I-luid: two LUIDs, not zero, different\n");
}

// ---------------------------------------------------------------- version

// "W size equals A size", or how far it is from it.
static void relation(char *out, size_t cap, const char *what, DWORD x, const char *to, DWORD y) {
    if (x == y)
        snprintf(out, cap, "%s equals %s", what, to);
    else if (x < y)
        snprintf(out, cap, "%s is %s minus %lu", what, to, y - x);
    else
        snprintf(out, cap, "%s is %s plus %lu", what, to, x - y);
}

static void version(void) {
    char path[MAX_PATH];
    GetModuleFileNameA(NULL, path, MAX_PATH);
    HRSRC res = FindResourceW(NULL, MAKEINTRESOURCEW(1), (LPCWSTR)RT_VERSION);
    DWORD rsize = res ? SizeofResource(NULL, res) : 0;
    DWORD handle = 1;
    DWORD size = GetFileVersionInfoSizeA(path, &handle);
    WCHAR wpath[MAX_PATH];
    GetModuleFileNameW(NULL, wpath, MAX_PATH);
    DWORD wsize = GetFileVersionInfoSizeW(wpath, NULL);
    static BYTE block[65536];
    VS_FIXEDFILEINFO *fixed = NULL;
    WORD *lang = NULL;
    UINT len = 0, tlen = 0;
    BOOL got = size && size <= sizeof block && GetFileVersionInfoA(path, 0, size, block);
    BOOL root = got && VerQueryValueA(block, "\\", (void **)&fixed, &len);
    BOOL tr = got && VerQueryValueA(block, "\\VarFileInfo\\Translation", (void **)&lang, &tlen);
    if (!got || !root || len != sizeof *fixed || fixed->dwSignature != 0xFEEF04BD || fixed->dwFileVersionMS != 0xA0000 ||
        fixed->dwFileVersionLS != 0x10002 || !tr || tlen != 4 || lang[0] != 0x409 || lang[1] != 1200)
        FAIL("I-version: size %lu, GetFileVersionInfoA %d, root %d (%u bytes), translation %d (%u bytes)", size, got,
             root, len, tr, tlen);
    else
        printf("check I-version: the block, FILEVERSION 10.0.1.2 and translation 0409 04b0 (handle out %lu)\n",
               handle);
    char *text = NULL;
    UINT slen = 0;
    BOOL str = got && VerQueryValueA(block, "\\StringFileInfo\\040904b0\\FileDescription", (void **)&text, &slen);
    char a_rel[96];
    relation(a_rel, sizeof a_rel, "A size", size, "2 * resource size + 4", 2 * rsize + 4);
    if (!rsize || size != 2 * rsize + 4 || !str || !text || slen != 17 || strcmp(text, "m10 DXVK imports"))
        FAIL("I-version: %s (resource found %d); FileDescription %d, %u chars, \"%s\"", a_rel, rsize != 0, str, slen,
             str && text ? text : "");
    else
        printf("check I-version: %s; FileDescription in ANSI, 17 chars, \"%s\"\n", a_rel, text);
    // The W size equals the A size (native run 48503769901, D768), and
    // GetFileVersionInfoW takes a buffer of that size. Whether its block is
    // A's and what it leaves in the room after the block are observed: the
    // buffer is filled with 0xA5 first.
    static BYTE wblock[65536];
    memset(wblock, 0xA5, sizeof wblock);
    BOOL wgot = wsize && wsize <= sizeof wblock && GetFileVersionInfoW(wpath, 0, wsize, wblock);
    char w_rel[96];
    relation(w_rel, sizeof w_rel, "W size", wsize, "A size", size);
    if (wsize != size || !wgot)
        FAIL("I-version: %s; GetFileVersionInfoW with it %d", w_rel, wgot);
    else
        printf("check I-version: %s; GetFileVersionInfoW takes it\n", w_rel);
    DWORD n = wgot ? *(WORD *)wblock : 0;
    if (wgot && n && n < wsize) {
        DWORD left = 0, zero = 0;
        for (DWORD i = n; i < wsize; i++) {
            left += wblock[i] == 0xA5;
            zero += wblock[i] == 0;
        }
        printf("observe I-version: W block same as A's %s; room after it %lu bytes, %lu left as filled, %lu zero, "
               "first 4 %02x %02x %02x %02x\n",
               got && !memcmp(wblock, block, n) ? "yes" : "no", wsize - n, left, zero, wblock[n],
               n + 1 < wsize ? wblock[n + 1] : 0, n + 2 < wsize ? wblock[n + 2] : 0,
               n + 3 < wsize ? wblock[n + 3] : 0);
    }
}

// ---------------------------------------------------------------- user32

static void display(LUID *adapter, int *have_adapter) {
    DISPLAY_DEVICEW dw = {sizeof dw};
    DISPLAY_DEVICEA da = {sizeof da};
    int attached = 0, agree = 1;
    for (DWORD i = 0; EnumDisplayDevicesW(NULL, i, &dw, 0); i++) {
        if (!EnumDisplayDevicesA(NULL, i, &da, 0)) {
            agree = 0;
            break;
        }
        char want[32];
        WideCharToMultiByte(CP_ACP, 0, dw.DeviceName, -1, want, sizeof want, NULL, NULL);
        if (strcmp(want, da.DeviceName) || da.StateFlags != dw.StateFlags)
            agree = 0;
        if (dw.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP)
            attached++;
    }
    if (!agree)
        FAIL("I-display: EnumDisplayDevicesA differs from EnumDisplayDevicesW");

    UINT32 np = 0, nm = 0;
    LONG r = GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &np, &nm);
    LONG bad = GetDisplayConfigBufferSizes(0, &np, &nm);
    if (r != ERROR_SUCCESS || bad != ERROR_INVALID_PARAMETER || np < (UINT32)attached) {
        FAIL("I-display: GetDisplayConfigBufferSizes %ld (%u paths, %u modes, %d attached), flags 0 %ld", r, np, nm,
             attached, bad);
        return;
    }
    DISPLAYCONFIG_PATH_INFO paths[16];
    DISPLAYCONFIG_MODE_INFO modes[32];
    UINT32 sp = 0, sm = nm;
    LONG shortr = np ? QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &sp, paths, &sm, modes, NULL) : ERROR_INSUFFICIENT_BUFFER;
    sp = np < 16 ? np : 16;
    sm = nm < 32 ? nm : 32;
    r = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &sp, paths, &sm, modes, NULL);
    if (r != ERROR_SUCCESS || shortr != ERROR_INSUFFICIENT_BUFFER) {
        FAIL("I-display: QueryDisplayConfig %ld, with no room %ld", r, shortr);
        return;
    }
    int matched = 0;
    for (UINT32 i = 0; i < sp; i++) {
        DISPLAYCONFIG_PATH_INFO *p = &paths[i];
        if (!(p->flags & DISPLAYCONFIG_PATH_ACTIVE))
            continue;
        DISPLAYCONFIG_SOURCE_DEVICE_NAME sn = {{DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, sizeof sn,
                                                p->sourceInfo.adapterId, p->sourceInfo.id}};
        if (DisplayConfigGetDeviceInfo(&sn.header) != ERROR_SUCCESS) {
            FAIL("I-display: path %u: no source name", i);
            continue;
        }
        DEVMODEW dm = {.dmSize = sizeof dm};
        UINT32 mi = p->sourceInfo.modeInfoIdx;
        if (!EnumDisplaySettingsW(sn.viewGdiDeviceName, ENUM_CURRENT_SETTINGS, &dm) || mi >= sm ||
            modes[mi].infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
            FAIL("I-display: path %u (%ls): no current mode or source mode %u", i, sn.viewGdiDeviceName, mi);
            continue;
        }
        DISPLAYCONFIG_SOURCE_MODE *s = &modes[mi].sourceMode;
        if (s->width != dm.dmPelsWidth || s->height != dm.dmPelsHeight || s->position.x != dm.dmPosition.x ||
            s->position.y != dm.dmPosition.y) {
            FAIL("I-display: %ls: source mode %ux%u at %ld,%ld, settings %lux%lu at %ld,%ld", sn.viewGdiDeviceName,
                 s->width, s->height, s->position.x, s->position.y, dm.dmPelsWidth, dm.dmPelsHeight, dm.dmPosition.x,
                 dm.dmPosition.y);
            continue;
        }
        DISPLAYCONFIG_TARGET_DEVICE_NAME tn = {{DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, sizeof tn,
                                                p->targetInfo.adapterId, p->targetInfo.id}};
        LONG tr = DisplayConfigGetDeviceInfo(&tn.header);
        printf("observe I-display: target name %ld, flags 0x%x, technology %d, \"%ls\", path \"%ls\"\n", tr,
               tn.flags.value, tn.outputTechnology, tn.monitorFriendlyDeviceName, tn.monitorDevicePath);
        if (!matched) {
            *adapter = p->sourceInfo.adapterId;
            *have_adapter = 1;
        }
        matched++;
    }
    if (!matched) {
        FAIL("I-display: no active path");
        return;
    }
    // What D764 infers: another adapter, a short packet, another type.
    DISPLAYCONFIG_SOURCE_DEVICE_NAME sn = {{DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, sizeof sn, *adapter, 0}};
    sn.header.adapterId.LowPart ^= 0x5A5A;
    LONG other = DisplayConfigGetDeviceInfo(&sn.header);
    sn.header.adapterId = *adapter;
    sn.header.size = 20;
    LONG small = DisplayConfigGetDeviceInfo(&sn.header);
    sn.header.size = sizeof sn;
    sn.header.id = 0x7777;
    LONG unknown = DisplayConfigGetDeviceInfo(&sn.header);
    UINT32 tp = 16, tm = 32;
    DISPLAYCONFIG_TOPOLOGY_ID topo = 0;
    LONG db = QueryDisplayConfig(QDC_DATABASE_CURRENT, &tp, paths, &tm, modes, &topo);
    LONG notopo = QueryDisplayConfig(QDC_DATABASE_CURRENT, &tp, paths, &tm, modes, NULL);
    printf("observe I-display: source name of another adapter %ld, a 20-byte packet %ld, id 0x7777 %ld; "
           "QDC_DATABASE_CURRENT %ld (topology %d), without a topology pointer %ld; modes per path %u\n",
           other, small, unknown, db, topo, notopo, sp ? sm / sp : 0);
    printf("check I-display: A and W devices agree; %d active path(s) with their source names and modes\n", matched);
}

// ---------------------------------------------------------------- gdi32

typedef struct {
    LUID AdapterLuid;
    UINT hAdapter;
} OpenFromLuid;
typedef struct {
    UINT hAdapter; // a union with a pointer
#ifdef _WIN64
    UINT pad;
#endif
    UINT Flags;
    UINT hDevice;
    void *pCommandBuffer;
    UINT CommandBufferSize;
    void *pAllocationList;
    UINT AllocationListSize;
    void *pPatchLocationList;
    UINT PatchLocationListSize;
} CreateDeviceDesc;

LONG WINAPI D3DKMTOpenAdapterFromLuid(OpenFromLuid *);
LONG WINAPI D3DKMTCloseAdapter(const UINT *);
LONG WINAPI D3DKMTCreateDevice(CreateDeviceDesc *);
LONG WINAPI D3DKMTDestroyDevice(const UINT *);
LONG WINAPI D3DKMTEscape(const void *);
LONG WINAPI D3DKMTOpenResource2(void *);
LONG WINAPI D3DKMTOpenResourceFromNtHandle(void *);
LONG WINAPI D3DKMTQueryResourceInfo(void *);
LONG WINAPI D3DKMTQueryResourceInfoFromNtHandle(void *);
LONG WINAPI D3DKMTCreateKeyedMutex2(void *);
LONG WINAPI D3DKMTOpenKeyedMutex(void *);
LONG WINAPI D3DKMTDestroyKeyedMutex(const void *);
LONG WINAPI D3DKMTOpenSynchronizationObject(void *);
LONG WINAPI D3DKMTOpenSyncObjectFromNtHandle(void *);
LONG WINAPI D3DKMTDestroySynchronizationObject(const void *);
LONG WINAPI D3DKMTDestroyAllocation(const void *);
LONG WINAPI D3DKMTCreateDCFromMemory(void *);
LONG WINAPI D3DKMTDestroyDCFromMemory(const void *);
LONG WINAPI D3DKMTShareObjects(UINT, const UINT *, void *, DWORD, HANDLE *);

static void kmt(const LUID *adapter, int have_adapter) {
    OpenFromLuid none = {{0x5A5A, 0x5A5A}, 0};
    LONG s_none = D3DKMTOpenAdapterFromLuid(&none);
    printf("observe I-kmt: an unknown LUID %s\n", nt_status_name(s_none));
    if (!have_adapter) {
        FAIL("I-kmt: no adapter LUID from QueryDisplayConfig");
        return;
    }
    // 12 bytes in both widths, at the end of a page before one without access:
    // a read or a write past them faults. A value after them would not show a
    // structure that is read and written back whole.
    BYTE *page = VirtualAlloc(NULL, 0x2000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    if (!page || !VirtualProtect(page + 0x1000, 0x1000, PAGE_NOACCESS, &old)) {
        FAIL("I-kmt: a page before one without access");
        return;
    }
    OpenFromLuid *at_end = (OpenFromLuid *)(page + 0x1000) - 1;
    at_end->AdapterLuid = *adapter;
    LONG s = D3DKMTOpenAdapterFromLuid(at_end);
    const OpenFromLuid o = *at_end;
    VirtualFree(page, 0, MEM_RELEASE);
    if (s) {
        FAIL("I-kmt: D3DKMTOpenAdapterFromLuid %s", nt_status_name(s));
        return;
    }
    CreateDeviceDesc cd;
    memset(&cd, 0, sizeof cd);
    cd.hAdapter = o.hAdapter;
    LONG sc = D3DKMTCreateDevice(&cd);
    LONG sd = sc ? -1 : D3DKMTDestroyDevice(&cd.hDevice);
    // Every escape and object call with zeroed descriptions (no handle).
    static uint64_t zero[64];
    struct {
        UINT hAdapter, hDevice, Type, Flags;
        void *data;
        UINT size, hContext;
    } esc = {o.hAdapter, 0, 0, 0, zero, 8, 0};
    LONG se = D3DKMTEscape(&esc);
    LONG obj[13] = {
        D3DKMTOpenResource2(zero),
        D3DKMTOpenResourceFromNtHandle(zero),
        D3DKMTQueryResourceInfo(zero),
        D3DKMTQueryResourceInfoFromNtHandle(zero),
        D3DKMTCreateKeyedMutex2(zero),
        D3DKMTOpenKeyedMutex(zero),
        D3DKMTDestroyKeyedMutex(zero),
        D3DKMTOpenSynchronizationObject(zero),
        D3DKMTOpenSyncObjectFromNtHandle(zero),
        D3DKMTDestroySynchronizationObject(zero),
        D3DKMTDestroyAllocation(zero),
        D3DKMTCreateDCFromMemory(zero),
        D3DKMTDestroyDCFromMemory(zero),
    };
    HANDLE shared = NULL;
    LONG ss = D3DKMTShareObjects(0, NULL, NULL, 0, &shared);
    LONG sa = D3DKMTCloseAdapter(&o.hAdapter);
    LONG sa2 = D3DKMTCloseAdapter(&o.hAdapter);
    printf("observe I-kmt: escape type 0 %s; a closed adapter %s; ShareObjects %s\n", nt_status_name(se),
           nt_status_name(sa2), nt_status_name(ss));
    printf("observe I-kmt: OpenResource2 %s, OpenResourceFromNtHandle %s, QueryResourceInfo %s, "
           "QueryResourceInfoFromNtHandle %s, CreateKeyedMutex2 %s, OpenKeyedMutex %s, "
           "DestroyKeyedMutex %s\n",
           nt_status_name(obj[0]), nt_status_name(obj[1]), nt_status_name(obj[2]), nt_status_name(obj[3]),
           nt_status_name(obj[4]), nt_status_name(obj[5]), nt_status_name(obj[6]));
    printf("observe I-kmt: OpenSynchronizationObject %s, OpenSyncObjectFromNtHandle %s, "
           "DestroySynchronizationObject %s, DestroyAllocation %s, CreateDCFromMemory %s, "
           "DestroyDCFromMemory %s\n",
           nt_status_name(obj[7]), nt_status_name(obj[8]), nt_status_name(obj[9]), nt_status_name(obj[10]),
           nt_status_name(obj[11]), nt_status_name(obj[12]));
    if (sc || sd || sa)
        FAIL("I-kmt: CreateDevice %s, DestroyDevice %s, CloseAdapter %s", nt_status_name(sc),
             sc ? "not called" : nt_status_name(sd), nt_status_name(sa));
    else
        printf("check I-kmt: the adapter opened by its LUID, a device made and destroyed, the adapter closed\n");
}

// ---------------------------------------------------------------- setupapi

DEFINE_GUID(MONITOR_INTERFACE, 0xe6f07b5f, 0xee97, 0x4a90, 0xb0, 0x76, 0x33, 0xf5, 0x7b, 0xf4, 0xea, 0xa7);

static void setupapi(void) {
    HDEVINFO set = SetupDiGetClassDevsW(&MONITOR_INTERFACE, NULL, NULL, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (set == INVALID_HANDLE_VALUE) {
        FAIL("I-setupapi: SetupDiGetClassDevsW %lu", GetLastError());
        return;
    }
    SP_DEVICE_INTERFACE_DATA data = {sizeof data};
    int n = 0;
    while (SetupDiEnumDeviceInterfaces(set, NULL, &MONITOR_INTERFACE, n, &data))
        n++;
    DWORD end = GetLastError();
    SP_DEVICE_INTERFACE_DATA wrong = {sizeof wrong + 4};
    SetLastError(0);
    BOOL w = SetupDiEnumDeviceInterfaces(set, NULL, &MONITOR_INTERFACE, 0, &wrong);
    DWORD ew = GetLastError();
    printf("observe I-setupapi: %d monitor interface(s), then error %lu; a wrong cbSize %d, error %lu\n", n, end, w, ew);
    BOOL freed = SetupDiDestroyDeviceInfoList(set);
    if (end != ERROR_NO_MORE_ITEMS || !freed)
        FAIL("I-setupapi: the enumeration ended with %lu, freed %d", end, freed);
    else
        printf("check I-setupapi: a set of monitor interfaces enumerated to ERROR_NO_MORE_ITEMS and freed\n");
}

int main(void) {
    setlocale(LC_ALL, "C");
    wchar_io();
    mbs();
    coll();
    ftime_wide();
    session();
    affinity();
    luid();
    version();
    LUID adapter = {0};
    int have = 0;
    display(&adapter, &have);
    kmt(&adapter, have);
    setupapi();
    printf("%d failure(s)\n", failures);
    return failures;
}
