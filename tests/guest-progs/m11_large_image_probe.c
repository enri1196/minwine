// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 three games (target/game-analysis/report.md; D831): an
// observation-only probe of the size limits D831 took from the loader,
// with m11_large_image.c's image writer. D831 lets an image file be up to
// 4 GiB and keeps SizeOfImage at 2 GiB; neither limit has been observed on
// Windows. No verdict and no golden: every line is "observe <case>-<name>
// <values>" and the program exits 0.
//
// Each case writes a DLL and an EXE (no imports; the EXE is
// `mov eax, 42; ret`) into its own m11li-<pid> directory beside this
// program, then:
//   load          LoadLibraryExW(0): loads or the error; then whether the
//                 last page of SizeOfImage is reserved, committed or free
//                 (VirtualQuery), and the `.big` marker where there is one
//   datafile      LoadLibraryExW(AS_DATAFILE | AS_IMAGE_RESOURCE)
//   section       NtCreateSection(SEC_IMAGE) on the DLL: its status, the
//                 section's size and the image's file size against the
//                 file's, NtMapViewOfSection's status and view size
//   process       CreateProcessW of the EXE: starts or the error; exit 42
//   version       GetFileVersionInfoSizeW, GetFileVersionInfoW and
//                 VerQueryValueW (\ and FileVersion) on the DLL
// The cases:
//   gap-<size>    only `.text`; SizeOfImage 0x7FFFF000, 0x80000000,
//                 0x80001000, 0xF0000000 with no section covering the rest
//   bss-<size>    the same sizes covered by a read-only uninitialised
//                 section (no raw data, no commit charge)
//   big           a `.big` section of 256 MiB + 64 KiB of raw data
//                 (m11_large_image.c's image)
//   ver-small     a version resource (1.2.3.4) in a small image: control
//   ver-before    the version resource before a 256 MiB + 64 KiB `.big`
//   ver-after     the version resource after it (past 256 MiB in the file)
//   overlay-256m  ver-small with an overlay taking the file just past
//                 256 MiB
//   overlay-4g    ver-small with an overlay taking the file to 4 GiB +
//                 64 KiB; skipped, with the reason printed, when the file
//                 cannot be sparse and the volume has under 6 GiB free
// Big files are made sparse (FSCTL_SET_SPARSE) and written only at their
// markers, so they take little disk; every file is removed.

#include "m11probe.h"
#include <winioctl.h>

#define BIG 0x10010000u /* 256 MiB + 64 KiB */

typedef LONG(NTAPI *create_section_fn)(HANDLE *, ACCESS_MASK, void *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
typedef LONG(NTAPI *query_section_fn)(HANDLE, int, void *, SIZE_T, SIZE_T *);
typedef LONG(NTAPI *map_view_fn)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, int, ULONG,
                                 ULONG);
typedef LONG(NTAPI *unmap_view_fn)(HANDLE, void *);
typedef LONG(NTAPI *close_fn)(HANDLE);
typedef DWORD(WINAPI *ver_size_fn)(LPCWSTR, LPDWORD);
typedef BOOL(WINAPI *ver_info_fn)(LPCWSTR, DWORD, DWORD, LPVOID);
typedef BOOL(WINAPI *ver_query_fn)(LPCVOID, LPCWSTR, LPVOID *, PUINT);

static create_section_fn create_section_;
static query_section_fn query_section_;
static map_view_fn map_view_;
static unmap_view_fn unmap_view_;
static close_fn close_;
static ver_size_fn ver_size_;
static ver_info_fn ver_info_;
static ver_query_fn ver_query_;

static WCHAR dir_[MAX_PATH], work_[MAX_PATH], dll_[MAX_PATH + 32], exe_[MAX_PATH + 32];

// ------------------------------------------------------------ the writer

enum layout { GAP, BSS, BIGL, VER_SMALL, VER_BEFORE, VER_AFTER, OVERLAY };

struct sec {
    char name[8];
    unsigned vsize, rva, raw_size, raw, chars;
};

static unsigned char head_[0x600];
static unsigned char rsrc_[0x200];
static unsigned rsrc_len_;

static void p16(unsigned char *b, unsigned o, unsigned short v) {
    b[o] = (unsigned char)v;
    b[o + 1] = (unsigned char)(v >> 8);
}
static void p32(unsigned char *b, unsigned o, unsigned v) {
    for (int i = 0; i < 4; i++)
        b[o + i] = (unsigned char)(v >> (8 * i));
}

// A VS_VERSIONINFO tree, built in rsrc_ from offset 0x60.
static unsigned vn_;
static void v16(unsigned short v) {
    p16(rsrc_, vn_, v);
    vn_ += 2;
}
static void valign(void) {
    while (vn_ & 3)
        rsrc_[vn_++] = 0;
}
static unsigned vbegin(const WCHAR *key, unsigned short vlen, unsigned short type) {
    valign();
    unsigned start = vn_;
    v16(0), v16(vlen), v16(type);
    do
        v16(*key);
    while (*key++);
    valign();
    return start;
}
static void vend(unsigned start) {
    p16(rsrc_, start, (unsigned short)(vn_ - start));
}

/// The resource section for RVA `rva`: RT_VERSION / 1 / 0x0409, the data
/// at +0x60 (VS_FIXEDFILEINFO 1.2.3.4 and FileVersion "1.2.3.4").
static void build_rsrc(unsigned rva, int dll) {
    zero(rsrc_, sizeof rsrc_);
    p16(rsrc_, 0x0e, 1), p32(rsrc_, 0x10, 16), p32(rsrc_, 0x14, 0x80000018);
    p16(rsrc_, 0x18 + 0x0e, 1), p32(rsrc_, 0x28, 1), p32(rsrc_, 0x2c, 0x80000030);
    p16(rsrc_, 0x30 + 0x0e, 1), p32(rsrc_, 0x40, 0x0409), p32(rsrc_, 0x44, 0x48);
    vn_ = 0x60;
    unsigned a = vbegin(L"VS_VERSION_INFO", 52, 0);
    static const unsigned fixed[13] = {0xFEEF04BD, 0x00010000, 0x00010002, 0x00030004, 0x00010002, 0x00030004, 0x3f, 0,
                                       0x00040004, 1, 0, 0, 0};
    for (unsigned i = 0; i < 13; i++)
        p32(rsrc_, vn_, i == 9 ? (dll ? 2u : 1u) : fixed[i]), vn_ += 4;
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
    p32(rsrc_, 0x48, rva + 0x60), p32(rsrc_, 0x4c, vn_ - 0x60);
    rsrc_len_ = vn_;
}

static unsigned sizeof_image_;
static int sparse_ok_;
static long long free_;

static int write_at(HANDLE f, unsigned long long at, const void *b, DWORD n) {
    LARGE_INTEGER li;
    li.QuadPart = (LONGLONG)at;
    DWORD w = 0;
    return SetFilePointerEx(f, li, 0, FILE_BEGIN) && WriteFile(f, b, n, &w, 0) && w == n;
}

/// The image for `lay` (SizeOfImage `soi` for GAP and BSS, the file
/// `file_size` long for OVERLAY) at `path`.
static int write_image(const WCHAR *path, int dll, enum layout lay, unsigned soi, unsigned long long file_size) {
    struct sec s[3];
    unsigned n = 0, rsrc = 99;
    zero(s, sizeof s);
    s[n++] = (struct sec){".text", 0x10, 0x1000, 0x200, 0x400, 0x60000020};
    unsigned long long end = 0x600;
    if (lay == GAP) {
        sizeof_image_ = soi;
    } else if (lay == BSS) {
        s[n++] = (struct sec){".bss", soi - 0x2000, 0x2000, 0, 0, 0x40000080};
        sizeof_image_ = soi;
    } else if (lay == BIGL) {
        s[n++] = (struct sec){".big", BIG, 0x2000, BIG, 0x600, 0xC0000040};
        sizeof_image_ = 0x2000 + BIG, end = 0x600 + (unsigned long long)BIG;
    } else if (lay == VER_BEFORE) {
        rsrc = n;
        s[n++] = (struct sec){".rsrc", 0x1000, 0x2000, 0x200, 0x600, 0x40000040};
        s[n++] = (struct sec){".big", BIG, 0x3000, BIG, 0x800, 0xC0000040};
        sizeof_image_ = 0x3000 + BIG, end = 0x800 + (unsigned long long)BIG;
    } else if (lay == VER_AFTER) {
        s[n++] = (struct sec){".big", BIG, 0x2000, BIG, 0x600, 0xC0000040};
        rsrc = n;
        s[n++] = (struct sec){".rsrc", 0x1000, 0x2000 + BIG, 0x200, 0x600 + BIG, 0x40000040};
        sizeof_image_ = 0x3000 + BIG, end = 0x800 + (unsigned long long)BIG;
    } else {  // VER_SMALL, OVERLAY
        rsrc = n;
        s[n++] = (struct sec){".rsrc", 0x1000, 0x2000, 0x200, 0x600, 0x40000040};
        sizeof_image_ = 0x3000, end = 0x800;
    }
    if (lay == OVERLAY)
        end = file_size;
    zero(head_, sizeof head_);
    head_[0] = 'M', head_[1] = 'Z';
    p32(head_, 0x3C, 0x40);
    head_[0x40] = 'P', head_[0x41] = 'E';
    p16(head_, 0x44, 0x8664);
    p16(head_, 0x46, (unsigned short)n);
    p16(head_, 0x54, 240);
    p16(head_, 0x56, dll ? 0x2022 : 0x22);
    unsigned o = 0x58;
    p16(head_, o, 0x20b);
    p32(head_, o + 16, dll ? 0 : 0x1000);
    p32(head_, o + 28, dll ? 2 : 1);  // 0x2_0000_0000, 0x1_0000_0000
    p32(head_, o + 32, 0x1000);
    p32(head_, o + 36, 0x200);
    p16(head_, o + 40, 6);
    p16(head_, o + 48, 6);
    p32(head_, o + 56, sizeof_image_);
    p32(head_, o + 60, 0x400);
    p16(head_, o + 68, 3);
    p16(head_, o + 70, 0x100);  // NX compatible; not relocatable
    p32(head_, o + 72, 0x100000);
    p32(head_, o + 80, 0x1000);
    p32(head_, o + 88, 0x100000);
    p32(head_, o + 96, 0x1000);
    p32(head_, o + 108, 16);
    if (rsrc != 99) {
        build_rsrc(s[rsrc].rva, dll);
        p32(head_, o + 112 + 2 * 8, s[rsrc].rva);
        p32(head_, o + 112 + 2 * 8 + 4, rsrc_len_);
    }
    for (unsigned i = 0; i < n; i++) {
        unsigned h = o + 240 + 40 * i;
        for (int k = 0; k < 8; k++)
            head_[h + k] = (unsigned char)s[i].name[k];
        p32(head_, h + 8, s[i].vsize);
        p32(head_, h + 12, s[i].rva);
        p32(head_, h + 16, s[i].raw_size);
        p32(head_, h + 20, s[i].raw);
        p32(head_, h + 36, s[i].chars);
    }
    static const unsigned char code[] = {0xB8, 0x2A, 0, 0, 0, 0xC3};
    for (unsigned i = 0; i < sizeof code; i++)
        head_[0x400 + i] = code[i];

    HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    DWORD br = 0;
    sparse_ok_ = end > 0x10000 ? DeviceIoControl(f, FSCTL_SET_SPARSE, 0, 0, 0, 0, &br, 0) != 0 : 1;
    int ok = write_at(f, 0, head_, sizeof head_);
    if (rsrc != 99)
        ok = ok && write_at(f, s[rsrc].raw, rsrc_, sizeof rsrc_);
    for (unsigned i = 0; i < n; i++)
        if (s[i].name[1] == 'b' && s[i].name[2] == 'i' && s[i].raw_size)
            ok = ok && write_at(f, s[i].raw + (unsigned long long)s[i].raw_size - 8, "BIGIMAGE", 8);
    if (lay == OVERLAY)
        ok = ok && write_at(f, end - 8, "OVERLAY!", 8);
    LARGE_INTEGER li;
    li.QuadPart = (LONGLONG)end;
    ok = ok && SetFilePointerEx(f, li, 0, FILE_BEGIN) && SetEndOfFile(f);
    CloseHandle(f);
    return ok;
}

// ------------------------------------------------------------ the checks

static const char *case_;
static enum layout lay_;
static unsigned soi_;
static unsigned long long file_size_;

static void load_check(void) {
    SetLastError(12345);
    HMODULE m = LoadLibraryExW(dll_, 0, 0);
    DWORD e = GetLastError();
    head(case_, "load");
    out(yn(m != 0)), out(" "), dec(m ? 0 : (long long)e);
    if (m) {
        out(" at-preferred-base="), out(yn((ULONG_PTR)m == 0x200000000ull));
        MEMORY_BASIC_INFORMATION mb;
        zero(&mb, sizeof mb);
        SIZE_T q = VirtualQuery((char *)m + sizeof_image_ - 0x1000, &mb, sizeof mb);
        out(" last-page="), out(!q                          ? "query-failed"
                                : mb.State == MEM_COMMIT    ? "committed"
                                : mb.State == MEM_RESERVE   ? "reserved"
                                                            : "free");
        if (q && mb.State != MEM_FREE) {
            out(" last-page-protect="), out(numx(mb.Protect)), out(" image="), out(yn(mb.Type == MEM_IMAGE));
            out(" same-allocation="), out(yn(mb.AllocationBase == (void *)m));
        }
        zero(&mb, sizeof mb);
        q = VirtualQuery((char *)m + sizeof_image_, &mb, sizeof mb);
        out(" past-end-same-allocation="), out(yn(q && mb.State != MEM_FREE && mb.AllocationBase == (void *)m));
        if (lay_ == BIGL || lay_ == VER_BEFORE || lay_ == VER_AFTER) {
            const char *marker = (const char *)m + (lay_ == VER_BEFORE ? 0x3000 : 0x2000) + BIG - 8;
            int same = 1;
            for (int i = 0; i < 8; i++)
                same &= marker[i] == "BIGIMAGE"[i];
            out(" big-marker="), out(yn(same));
        }
        out(" free="), dec(FreeLibrary(m));
    }
    out("\n");
    SetLastError(12345);
    m = LoadLibraryExW(dll_, 0, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    e = GetLastError();
    head(case_, "datafile");
    out(yn(m != 0)), out(" "), dec(m ? 0 : (long long)e);
    if (m)
        out(" free="), dec(FreeLibrary(m));
    out("\n");
}

static void section_check(void) {
    if (!create_section_)
        return;
    HANDLE f = CreateFileW(dll_, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ | FILE_SHARE_DELETE, 0,
                           OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE) {
        obs(case_, "section-open-error", GetLastError());
        return;
    }
    HANDLE s = 0;
    LONG st = create_section_(&s, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, 0, 0, PAGE_READONLY,
                              SEC_IMAGE, f);
    CloseHandle(f);
    head(case_, "section");
    out(numx((unsigned)st));
    if (st >= 0 && query_section_) {
        struct {
            void *base;
            ULONG attributes;
            LARGE_INTEGER size;
        } basic;
        unsigned char image[64];
        zero(&basic, sizeof basic), zero(image, sizeof image);
        SIZE_T rl = 0;
        LONG q = query_section_(s, 0, &basic, sizeof basic, &rl);
        out(" basic="), out(numx((unsigned)q));
        if (q >= 0)
            out(" size-is-image="), out(yn(basic.size.QuadPart == (LONGLONG)sizeof_image_)), out(" sec-image="),
                out(yn((basic.attributes & SEC_IMAGE) != 0));
        q = query_section_(s, 1, image, sizeof image, &rl);
        out(" image-info="), out(numx((unsigned)q));
        if (q >= 0) {
            unsigned ifs = *(unsigned *)(image + 56);
            out(" image-file-size="), out(numx(ifs)), out(" is-file-size=");
            out(yn(ifs == file_size_)), out(" is-low-32="), out(yn(ifs == (unsigned)file_size_));
        }
    }
    if (st >= 0 && map_view_) {
        void *base = 0;
        SIZE_T vs = 0;
        LONG m = map_view_(s, GetCurrentProcess(), &base, 0, 0, 0, &vs, 2, 0, PAGE_READONLY);
        out(" map="), out(numx((unsigned)m));
        if (m >= 0) {
            out(" view-is-image="), out(yn(vs == sizeof_image_));
            if (unmap_view_)
                out(" unmap="), out(numx((unsigned)unmap_view_(GetCurrentProcess(), base)));
        }
    }
    if (st >= 0 && close_)
        close_(s);
    out("\n");
}

static void process_check(void) {
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    zero(&si, sizeof si), zero(&pi, sizeof pi);
    si.cb = sizeof si;
    WCHAR cmd[] = L"large.exe";
    SetLastError(12345);
    BOOL started = CreateProcessW(exe_, cmd, 0, 0, FALSE, CREATE_NO_WINDOW, 0, 0, &si, &pi);
    DWORD e = GetLastError();
    head(case_, "process");
    out(yn(started)), out(" "), dec(started ? 0 : (long long)e);
    if (started) {
        DWORD w = WaitForSingleObject(pi.hProcess, 30000);
        out(" ends="), out(yn(w == WAIT_OBJECT_0));
        if (w != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 1), WaitForSingleObject(pi.hProcess, 5000);
        DWORD code = 0;
        GetExitCodeProcess(pi.hProcess, &code);
        out(" exit="), out(code == 42 ? "42" : numx(code));
        CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
    }
    out("\n");
}

static unsigned char ver_[65536];

static void version_check(void) {
    if (!ver_size_ || !ver_info_ || !ver_query_)
        return;
    DWORD handle = 7;
    SetLastError(12345);
    DWORD n = ver_size_(dll_, &handle);
    DWORD e = GetLastError();
    head(case_, "version-size");
    out(yn(n > 0)), out(" "), dec(n ? 0 : (long long)e), out(" handle-zeroed="), out(yn(handle == 0)), out("\n");
    if (!n || n > sizeof ver_)
        return;
    SetLastError(12345);
    BOOL r = ver_info_(dll_, 0, n, ver_);
    e = GetLastError();
    head(case_, "version-info");
    dec(r), out(" "), dec(r ? 0 : (long long)e);
    if (r) {
        VS_FIXEDFILEINFO *fi = 0;
        UINT len = 0;
        BOOL q = ver_query_(ver_, L"\\", (void **)&fi, &len);
        out(" fixed="), dec(q);
        if (q && fi)
            out(" signature-ok="), out(yn(fi->dwSignature == 0xFEEF04BD)), out(" file-version="),
                out(yn(fi->dwFileVersionMS == 0x00010002 && fi->dwFileVersionLS == 0x00030004));
        WCHAR *str = 0;
        len = 0;
        q = ver_query_(ver_, L"\\StringFileInfo\\040904b0\\FileVersion", (void **)&str, &len);
        out(" string="), dec(q);
        if (q && str)
            out(" ["), put_w(str, 32), out("] length="), dec(len);
    }
    out("\n");
}

// ------------------------------------------------------------ the cases

static const struct {
    const char *label;
    enum layout lay;
    unsigned soi;
    unsigned long long file;
} cases_[] = {
    {"gap-7ffff000", GAP, 0x7FFFF000u, 0},
    {"gap-80000000", GAP, 0x80000000u, 0},
    {"gap-80001000", GAP, 0x80001000u, 0},
    {"gap-f0000000", GAP, 0xF0000000u, 0},
    {"bss-7ffff000", BSS, 0x7FFFF000u, 0},
    {"bss-80000000", BSS, 0x80000000u, 0},
    {"bss-80001000", BSS, 0x80001000u, 0},
    {"bss-f0000000", BSS, 0xF0000000u, 0},
    {"big", BIGL, 0, 0},
    {"ver-small", VER_SMALL, 0, 0},
    {"ver-before", VER_BEFORE, 0, 0},
    {"ver-after", VER_AFTER, 0, 0},
    {"overlay-256m", OVERLAY, 0, 0x10010800ull},
    {"overlay-4g", OVERLAY, 0, 0x100010000ull},
};
static unsigned case_index_;

static unsigned long long file_bytes(const WCHAR *path) {
    WIN32_FILE_ATTRIBUTE_DATA a;
    if (!GetFileAttributesExW(path, GetFileExInfoStandard, &a))
        return 0;
    return (unsigned long long)a.nFileSizeHigh << 32 | a.nFileSizeLow;
}

static void run_case(void) {
    case_ = cases_[case_index_].label;
    lay_ = cases_[case_index_].lay;
    soi_ = cases_[case_index_].soi;
    if (lay_ == OVERLAY && cases_[case_index_].file > 0x100000000ull && free_ < (6ll << 30)) {
        // Sparse files make the space need small; try, and skip only
        // when the volume refuses sparse files.
        HANDLE f = CreateFileW(dll_, GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
        DWORD br = 0;
        int sp = f != INVALID_HANDLE_VALUE && DeviceIoControl(f, FSCTL_SET_SPARSE, 0, 0, 0, 0, &br, 0);
        if (f != INVALID_HANDLE_VALUE)
            CloseHandle(f);
        DeleteFileW(dll_);
        if (!sp) {
            obs_s(case_, "skipped", "not-sparse-and-under-6-gib-free");
            return;
        }
    }
    int w = write_image(dll_, 1, lay_, soi_, cases_[case_index_].file);
    file_size_ = file_bytes(dll_);
    head(case_, "dll-written");
    out(yn(w)), out(" sparse="), out(yn(sparse_ok_)), out(" size-as-asked=");
    out(yn(file_size_ == (cases_[case_index_].file ? cases_[case_index_].file
                          : lay_ == GAP || lay_ == BSS ? 0x600ull
                          : lay_ == BIGL               ? 0x600ull + BIG
                          : lay_ == VER_SMALL          ? 0x800ull
                                                       : 0x800ull + BIG)));
    out("\n");
    if (w) {
        load_check();
        section_check();
        version_check();
    }
    obs_yn(case_, "dll-removed", DeleteFileW(dll_) != 0);
    w = write_image(exe_, 0, lay_, soi_, cases_[case_index_].file);
    obs_yn(case_, "exe-written", w);
    if (w)
        process_check();
    obs_yn(case_, "exe-removed", DeleteFileW(exe_) != 0);
}

void entry(void) {
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    create_section_ = OPT(create_section_fn, nt, "NtCreateSection");
    query_section_ = OPT(query_section_fn, nt, "NtQuerySection");
    map_view_ = OPT(map_view_fn, nt, "NtMapViewOfSection");
    unmap_view_ = OPT(unmap_view_fn, nt, "NtUnmapViewOfSection");
    close_ = OPT(close_fn, nt, "NtClose");
    HMODULE v = LoadLibraryA("version.dll");
    obs_yn("probe", "version-loaded", v != 0);
    ver_size_ = OPT(ver_size_fn, v, "GetFileVersionInfoSizeW");
    ver_info_ = OPT(ver_info_fn, v, "GetFileVersionInfoW");
    ver_query_ = OPT(ver_query_fn, v, "VerQueryValueW");
    own_dir(dir_, MAX_PATH);
    WCHAR *e = wput(work_, dir_);
    e = wput(e, L"m11li-");
    e = wnum(e, GetCurrentProcessId());
    wput(e, L"\\");
    obs_yn("probe", "work-directory", CreateDirectoryW(work_, 0) != 0);
    join_w(dll_, work_, L"large.dll");
    join_w(exe_, work_, L"large.exe");
    ULARGE_INTEGER avail, total, fr;
    free_ = GetDiskFreeSpaceExW(work_, &avail, &total, &fr) ? (long long)avail.QuadPart : 0;
    obs_yn("probe", "free-ge-6-gib", free_ >= (6ll << 30));
    for (case_index_ = 0; case_index_ < sizeof cases_ / sizeof cases_[0]; case_index_++)
        if (!fam(cases_[case_index_].label, run_case))
            break;
    DeleteFileW(dll_);
    DeleteFileW(exe_);
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(work_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
