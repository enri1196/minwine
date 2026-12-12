// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M11 (D834): GetFileVersionInfoSizeW/A and GetFileVersionInfoW/A on image
// files over 256 MiB. Hogwarts Legacy's exe is 385,649,152 bytes; minwine
// read the whole file for its version resource and refused any file over
// 256 MiB with ERROR_NOT_ENOUGH_MEMORY (D197). Native run 48995863837
// (docs/m11-evidence/three-games/run-48995863837/, m11_large_image_probe)
// answered every case below on Windows: the version of images whose
// resource section lies before or after 256 MiB + 64 KiB of section data,
// or ahead of an overlay that takes the file past 256 MiB or past 4 GiB;
// and ERROR_RESOURCE_TYPE_NOT_FOUND (1813) with the handle zeroed for an
// image of that size with no resource directory. This program writes the
// images into C:\work with holes (only the headers, the resource section
// and the markers are written) and checks those answers, the A forms the
// same, and that the block's FileVersion string reads back.
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. It removes what it writes.

#include "k32.h"

#define BIG 0x10010000u /* 256 MiB + 64 KiB */

typedef DWORD(WINAPI *size_w_fn)(LPCWSTR, LPDWORD);
typedef DWORD(WINAPI *size_a_fn)(LPCSTR, LPDWORD);
typedef BOOL(WINAPI *info_w_fn)(LPCWSTR, DWORD, DWORD, LPVOID);
typedef BOOL(WINAPI *info_a_fn)(LPCSTR, DWORD, DWORD, LPVOID);
typedef BOOL(WINAPI *query_w_fn)(LPCVOID, LPCWSTR, LPVOID *, PUINT);

static size_w_fn size_w;
static size_a_fn size_a;
static info_w_fn info_w;
static info_a_fn info_a;
static query_w_fn query_w;
static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

enum layout { NO_RESOURCE, BEFORE, AFTER, OVERLAY_256M, OVERLAY_4G };

static unsigned char head[0x600];
static unsigned char rsrc[0x200];
static unsigned rsrc_len;

static void p16(unsigned char *b, unsigned o, unsigned short v) {
    b[o] = (unsigned char)v;
    b[o + 1] = (unsigned char)(v >> 8);
}
static void p32(unsigned char *b, unsigned o, unsigned v) {
    for (int i = 0; i < 4; i++)
        b[o + i] = (unsigned char)(v >> (8 * i));
}

// A VS_VERSIONINFO tree in rsrc from offset 0x60 (m11_large_image_probe's).
static unsigned vn;
static void v16(unsigned short v) {
    p16(rsrc, vn, v);
    vn += 2;
}
static void valign(void) {
    while (vn & 3)
        rsrc[vn++] = 0;
}
static unsigned vbegin(const WCHAR *key, unsigned short vlen, unsigned short type) {
    valign();
    unsigned start = vn;
    v16(0), v16(vlen), v16(type);
    do
        v16(*key);
    while (*key++);
    valign();
    return start;
}
static void vend(unsigned start) {
    p16(rsrc, start, (unsigned short)(vn - start));
}

/// RT_VERSION / 1 / 0x0409 for a section at `rva`: VS_FIXEDFILEINFO
/// 1.2.3.4 and FileVersion "1.2.3.4".
static void build_rsrc(unsigned rva) {
    for (unsigned i = 0; i < sizeof rsrc; i++)
        rsrc[i] = 0;
    p16(rsrc, 0x0e, 1), p32(rsrc, 0x10, 16), p32(rsrc, 0x14, 0x80000018);
    p16(rsrc, 0x18 + 0x0e, 1), p32(rsrc, 0x28, 1), p32(rsrc, 0x2c, 0x80000030);
    p16(rsrc, 0x30 + 0x0e, 1), p32(rsrc, 0x40, 0x0409), p32(rsrc, 0x44, 0x48);
    vn = 0x60;
    unsigned a = vbegin(L"VS_VERSION_INFO", 52, 0);
    static const unsigned fixed[13] = {0xFEEF04BD, 0x00010000, 0x00010002, 0x00030004, 0x00010002,
                                       0x00030004, 0x3f,       0,          0x00040004, 2,
                                       0,          0,          0};
    for (unsigned i = 0; i < 13; i++)
        p32(rsrc, vn, fixed[i]), vn += 4;
    unsigned b = vbegin(L"StringFileInfo", 0, 1);
    unsigned c = vbegin(L"040904b0", 0, 1);
    unsigned d = vbegin(L"FileVersion", 8, 1);
    for (const WCHAR *s = L"1.2.3.4";; s++) {
        v16(*s);
        if (!*s)
            break;
    }
    vend(d), vend(c), vend(b);
    unsigned e = vbegin(L"VarFileInfo", 0, 1);
    unsigned f = vbegin(L"Translation", 4, 0);
    v16(0x0409), v16(0x04b0);
    vend(f), vend(e), vend(a);
    p32(rsrc, 0x48, rva + 0x60), p32(rsrc, 0x4c, vn - 0x60);
    rsrc_len = vn;
}

static int write_at(HANDLE f, unsigned long long at, const void *b, DWORD n) {
    LARGE_INTEGER li;
    li.QuadPart = (LONGLONG)at;
    DWORD w = 0;
    return SetFilePointerEx(f, li, 0, FILE_BEGIN) && WriteFile(f, b, n, &w, 0) && w == n;
}

/// The DLL for `lay` at `name`: `.text`, and a `.big` section of BIG bytes
/// and/or a `.rsrc`; the overlays end the file at `file_size`.
static int write_image(const char *name, enum layout lay, unsigned long long file_size) {
    struct {
        char name[8];
        unsigned vsize, rva, raw_size, raw, chars;
    } s[3] = {{".text", 0x10, 0x1000, 0x200, 0x400, 0x60000020}};
    unsigned n = 1, r = 99, soi;
    unsigned long long end;
    // The sections in RVA order, as m11_large_image_probe wrote them.
    if (lay == NO_RESOURCE) {
        s[n++] = (typeof(s[0])){".big", BIG, 0x2000, BIG, 0x600, 0xC0000040};
        soi = 0x2000 + BIG, end = 0x600 + (unsigned long long)BIG;
    } else if (lay == BEFORE) {
        r = n;
        s[n++] = (typeof(s[0])){".rsrc", 0x1000, 0x2000, 0x200, 0x600, 0x40000040};
        s[n++] = (typeof(s[0])){".big", BIG, 0x3000, BIG, 0x800, 0xC0000040};
        soi = 0x3000 + BIG, end = 0x800 + (unsigned long long)BIG;
    } else if (lay == AFTER) {
        s[n++] = (typeof(s[0])){".big", BIG, 0x2000, BIG, 0x600, 0xC0000040};
        r = n;
        s[n++] = (typeof(s[0])){".rsrc", 0x1000, 0x2000 + BIG, 0x200, 0x600 + BIG, 0x40000040};
        soi = 0x3000 + BIG, end = 0x800 + (unsigned long long)BIG;
    } else {
        r = n;
        s[n++] = (typeof(s[0])){".rsrc", 0x1000, 0x2000, 0x200, 0x600, 0x40000040};
        soi = 0x3000, end = file_size;
    }
    for (unsigned i = 0; i < sizeof head; i++)
        head[i] = 0;
    head[0] = 'M', head[1] = 'Z';
    p32(head, 0x3C, 0x40);
    head[0x40] = 'P', head[0x41] = 'E';
    p16(head, 0x44, 0x8664);
    p16(head, 0x46, (unsigned short)n);
    p16(head, 0x54, 240);
    p16(head, 0x56, 0x2022);
    unsigned o = 0x58;
    p16(head, o, 0x20b);
    p32(head, o + 28, 2);
    p32(head, o + 32, 0x1000);
    p32(head, o + 36, 0x200);
    p16(head, o + 40, 6);
    p16(head, o + 48, 6);
    p32(head, o + 56, soi);
    p32(head, o + 60, 0x400);
    p16(head, o + 68, 3);
    p16(head, o + 70, 0x100);
    p32(head, o + 108, 16);
    if (r != 99) {
        build_rsrc(s[r].rva);
        p32(head, o + 112 + 2 * 8, s[r].rva);
        p32(head, o + 112 + 2 * 8 + 4, rsrc_len);
    }
    for (unsigned i = 0; i < n; i++) {
        unsigned h = o + 240 + 40 * i;
        for (int k = 0; k < 8; k++)
            head[h + k] = (unsigned char)s[i].name[k];
        p32(head, h + 8, s[i].vsize);
        p32(head, h + 12, s[i].rva);
        p32(head, h + 16, s[i].raw_size);
        p32(head, h + 20, s[i].raw);
        p32(head, h + 36, s[i].chars);
    }
    head[0x400] = 0xC3;
    HANDLE f = CreateFileA(name, GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    int ok = write_at(f, 0, head, sizeof head);
    if (r != 99)
        ok = ok && write_at(f, s[r].raw, rsrc, sizeof rsrc);
    if (lay != OVERLAY_256M && lay != OVERLAY_4G)
        ok = ok && write_at(f, end - 8, "BIGIMAGE", 8);
    else
        ok = ok && write_at(f, end - 8, "OVERLAY!", 8);
    CloseHandle(f);
    return ok;
}

static unsigned char block[4096];

static int wide_is(const WCHAR *s, const char *want) {
    for (; *want; s++, want++)
        if (*s != (WCHAR)*want)
            return 0;
    return *s == 0;
}

static void one(const char *label, enum layout lay, unsigned long long file_size) {
    out(label), out("\n");
    verify("  written", write_image("large.dll", lay, file_size));
    DWORD handle = 7;
    SetLastError(12345);
    DWORD n = size_w(L"C:\\work\\large.dll", &handle);
    DWORD e = GetLastError();
    verify("  handle zeroed", handle == 0);
    if (lay == NO_RESOURCE) {
        verify("  size W fails with ERROR_RESOURCE_TYPE_NOT_FOUND", n == 0 && e == 1813);
        handle = 7;
        SetLastError(12345);
        verify("  size A the same", size_a("C:\\work\\large.dll", &handle) == 0 && GetLastError() == 1813 &&
                                        handle == 0);
        SetLastError(12345);
        verify("  info W fails the same", !info_w(L"C:\\work\\large.dll", 0, sizeof block, block) &&
                                              GetLastError() == 1813);
    } else {
        verify("  size W", n > 0 && n <= sizeof block);
        verify("  size A the same", size_a("C:\\work\\large.dll", 0) == n);
        if (n && n <= sizeof block) {
            verify("  info W", info_w(L"C:\\work\\large.dll", 0, n, block) != 0);
            VS_FIXEDFILEINFO *fi = 0;
            UINT len = 0;
            verify("  fixed info 1.2.3.4", query_w(block, L"\\", (void **)&fi, &len) && fi &&
                                               fi->dwSignature == 0xFEEF04BD && fi->dwFileVersionMS == 0x00010002 &&
                                               fi->dwFileVersionLS == 0x00030004);
            WCHAR *str = 0;
            len = 0;
            verify("  FileVersion string",
                   query_w(block, L"\\StringFileInfo\\040904b0\\FileVersion", (void **)&str, &len) && str &&
                       len == 8 && wide_is(str, "1.2.3.4"));
            verify("  info A", info_a("C:\\work\\large.dll", 0, n, block) != 0 && *(WORD *)block == n / 2 - 2);
        }
    }
    verify("  removed", DeleteFileA("large.dll") != 0);
}

void entry(void) {
    HMODULE v = LoadLibraryA("version.dll");
    verify("version.dll", v != 0);
    if (!v)
        ExitProcess(1);
    size_w = (size_w_fn)(void *)GetProcAddress(v, "GetFileVersionInfoSizeW");
    size_a = (size_a_fn)(void *)GetProcAddress(v, "GetFileVersionInfoSizeA");
    info_w = (info_w_fn)(void *)GetProcAddress(v, "GetFileVersionInfoW");
    info_a = (info_a_fn)(void *)GetProcAddress(v, "GetFileVersionInfoA");
    query_w = (query_w_fn)(void *)GetProcAddress(v, "VerQueryValueW");
    verify("functions", size_w && size_a && info_w && info_a && query_w);
    if (!size_w || !size_a || !info_w || !info_a || !query_w)
        ExitProcess(1);
    one("no resource directory, 256 MiB + 64 KiB of section data", NO_RESOURCE, 0);
    one("resource before 256 MiB + 64 KiB of section data", BEFORE, 0);
    one("resource after 256 MiB + 64 KiB of section data", AFTER, 0);
    one("overlay past 256 MiB", OVERLAY_256M, 0x10010800ull);
    one("overlay past 4 GiB", OVERLAY_4G, 0x100010000ull);
    ExitProcess(failures);
}
