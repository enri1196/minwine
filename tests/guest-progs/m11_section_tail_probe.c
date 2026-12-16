// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 (Clair Obscur's SteamStub, "Application load error D:0000065432"):
// an observation-only probe of what an image section holds past a
// section's VirtualSize when its SizeOfRawData is larger. minwine's
// pe::layout copies min(SizeOfRawData, VirtualSize) bytes (M0, D445) and
// zeroes the rest; the game's wrapper decrypts its `.text` up to
// SizeOfRawData (0x11400 against a VirtualSize of 0x112e0), so the bytes
// past VirtualSize must hold the file's on Windows. Not observed yet. No
// verdict and no golden: every line is "observe <case>-<name> <values>"
// and the program exits 0.
//
// Each case writes a DLL (no imports, no entry point, not relocatable,
// base 0x2_0000_0000) into an m11st-<pid> directory beside this program.
// Section A sits at RVA 0x1000 and is filled from the file with a
// nonzero pattern; section B (all 0xEE) follows it. Then, for
// LoadLibraryExW(0) ("load") and NtCreateSection(SEC_IMAGE) plus
// NtMapViewOfSection ("view"):
//   <how>          loads (yes/no) or the error / status
//   <how>-head     A's bytes [0, min(VirtualSize, SizeOfRawData)): file,
//                  zero, other@<offset> or unreadable@<offset>
//   <how>-tail     A's bytes [VirtualSize, min(SizeOfRawData, VirtualSize
//                  rounded up to the page)), the case in question
//   <how>-over     A's raw bytes past VirtualSize rounded up to the page
//   <how>-region   VirtualQuery at A: RegionSize and Protect
//   <how>-b        B's bytes against B's file data
// The cases (VirtualSize / SizeOfRawData of A, B's RVA):
//   control      0x400 / 0x400, B at 0x2000
//   in-page      0x100 / 0x400, B at 0x2000
//   game         0x112e0 / 0x11400 (code, as the game's .text), B at 0x13000
//   next-page    0x1100 / 0x1400, B at 0x3000
//   past-page    0x100 / 0x1400, B at 0x3000 (raw runs a page past)
//   into-next    0x100 / 0x1400, B at 0x2000 (raw would run into B)
//   vs-zero      0 / 0x400, B at 0x2000
// The files are removed.

#include "m11probe.h"

typedef LONG(NTAPI *create_section_fn)(HANDLE *, ACCESS_MASK, void *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
typedef LONG(NTAPI *map_view_fn)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, int, ULONG,
                                 ULONG);
typedef LONG(NTAPI *unmap_view_fn)(HANDLE, void *);
typedef LONG(NTAPI *close_fn)(HANDLE);

static create_section_fn create_section_;
static map_view_fn map_view_;
static unmap_view_fn unmap_view_;
static close_fn close_;

static WCHAR dir_[MAX_PATH], work_[MAX_PATH], dll_[MAX_PATH + 32];

struct tcase {
    const char *label;
    unsigned vs, raw, chars, b_rva;
};

static const struct tcase cases_[] = {
    {"control", 0x400, 0x400, 0x40000040, 0x2000},   {"in-page", 0x100, 0x400, 0x40000040, 0x2000},
    {"game", 0x112e0, 0x11400, 0x60000020, 0x13000}, {"next-page", 0x1100, 0x1400, 0x40000040, 0x3000},
    {"past-page", 0x100, 0x1400, 0x40000040, 0x3000}, {"into-next", 0x100, 0x1400, 0x40000040, 0x2000},
    {"vs-zero", 0, 0x400, 0x40000040, 0x2000},
};

#define A_RVA 0x1000u
#define A_RAW 0x400u
#define B_SIZE 0x200u

static unsigned char file_[0x14000];
static unsigned file_len_, soi_;
static const struct tcase *c_;

static void p16(unsigned char *b, unsigned o, unsigned short v) {
    b[o] = (unsigned char)v;
    b[o + 1] = (unsigned char)(v >> 8);
}
static void p32(unsigned char *b, unsigned o, unsigned v) {
    for (int i = 0; i < 4; i++)
        b[o + i] = (unsigned char)(v >> (8 * i));
}

static unsigned page_up(unsigned v) {
    return (v + 0xfff) & ~0xfffu;
}

/// A's file byte at section offset `k`: never zero.
static unsigned char a_byte(unsigned k) {
    return (unsigned char)(((k * 13u + 0x5bu) & 0xff) | 1);
}

static int write_image(void) {
    const struct tcase *c = c_;
    unsigned b_raw = A_RAW + c->raw;
    file_len_ = b_raw + B_SIZE;
    soi_ = c->b_rva + 0x1000;
    zero(file_, sizeof file_);
    unsigned char *h = file_;
    h[0] = 'M', h[1] = 'Z';
    p32(h, 0x3C, 0x40);
    h[0x40] = 'P', h[0x41] = 'E';
    p16(h, 0x44, 0x8664);
    p16(h, 0x46, 2);
    p16(h, 0x54, 240);
    p16(h, 0x56, 0x2022);
    unsigned o = 0x58;
    p16(h, o, 0x20b);
    p32(h, o + 28, 2);  // ImageBase 0x2_0000_0000
    p32(h, o + 32, 0x1000);
    p32(h, o + 36, 0x200);
    p16(h, o + 40, 6);
    p16(h, o + 48, 6);
    p32(h, o + 56, soi_);
    p32(h, o + 60, 0x400);
    p16(h, o + 68, 3);
    p16(h, o + 70, 0x100);  // NX compatible; not relocatable
    p32(h, o + 72, 0x100000);
    p32(h, o + 80, 0x1000);
    p32(h, o + 88, 0x100000);
    p32(h, o + 96, 0x1000);
    p32(h, o + 108, 16);
    unsigned s = o + 240;
    const char *an = ".a", *bn = ".b";
    for (int k = 0; an[k]; k++)
        h[s + k] = (unsigned char)an[k];
    p32(h, s + 8, c->vs), p32(h, s + 12, A_RVA), p32(h, s + 16, c->raw), p32(h, s + 20, A_RAW);
    p32(h, s + 36, c->chars);
    s += 40;
    for (int k = 0; bn[k]; k++)
        h[s + k] = (unsigned char)bn[k];
    p32(h, s + 8, B_SIZE), p32(h, s + 12, c->b_rva), p32(h, s + 16, B_SIZE), p32(h, s + 20, b_raw);
    p32(h, s + 36, 0x40000040);
    for (unsigned k = 0; k < c->raw; k++)
        file_[A_RAW + k] = a_byte(k);
    for (unsigned k = 0; k < B_SIZE; k++)
        file_[b_raw + k] = 0xEE;
    HANDLE f = CreateFileW(dll_, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return 0;
    DWORD w = 0;
    BOOL ok = WriteFile(f, file_, file_len_, &w, 0) && w == file_len_;
    CloseHandle(f);
    return ok;
}

/// "file", "zero", "other@<off>" or "unreadable@<off>" for `n` mapped bytes
/// at `p` against `want`; "empty" for none.
static void classify(const unsigned char *p, const unsigned char *want, unsigned n) {
    if (!n) {
        out("empty");
        return;
    }
    int is_file = 1, is_zero = 1;
    unsigned first_other = 0;
    int seen_other = 0;
    for (unsigned i = 0; i < n; i++) {
        if (i == 0 || (((ULONG_PTR)(p + i)) & 0xfff) == 0) {
            MEMORY_BASIC_INFORMATION mb;
            zero(&mb, sizeof mb);
            if (!VirtualQuery(p + i, &mb, sizeof mb) || mb.State != MEM_COMMIT ||
                (mb.Protect & (PAGE_NOACCESS | PAGE_GUARD)) || !mb.Protect) {
                out("unreadable@"), out(numx(i));
                if (VirtualQuery(p + i, &mb, sizeof mb))
                    out(" state="), out(numx(mb.State)), out(" protect="), out(numx(mb.Protect));
                return;
            }
        }
        unsigned char v = p[i];
        if (v != want[i])
            is_file = 0;
        if (v)
            is_zero = 0;
        if (v != want[i] && !seen_other)
            seen_other = 1, first_other = i;
    }
    if (is_file)
        out("file");
    else if (is_zero)
        out("zero");
    else
        out("other@"), out(numx(first_other));
}

/// "<how>-<what>" in a static buffer, for head().
static const char *nm(const char *how, const char *what) {
    static char b[32];
    unsigned k = 0;
    for (const char *s = how; *s; s++)
        b[k++] = *s;
    b[k++] = '-';
    for (const char *s = what; *s; s++)
        b[k++] = *s;
    b[k] = 0;
    return b;
}

static void inspect(const char *how, const unsigned char *base) {
    const struct tcase *c = c_;
    const unsigned char *a = base + A_RVA, *fa = file_ + A_RAW;
    unsigned head_n = c->vs ? (c->vs < c->raw ? c->vs : c->raw) : c->raw;
    unsigned aligned = page_up(c->vs ? c->vs : c->raw);
    head(c->label, nm(how, "head")), classify(a, fa, head_n), out("\n");
    if (c->vs && c->raw > c->vs) {
        unsigned end = c->raw < aligned ? c->raw : aligned;
        head(c->label, nm(how, "tail")), classify(a + c->vs, fa + c->vs, end - c->vs), out("\n");
    }
    if (c->raw > aligned) {
        head(c->label, nm(how, "over")), classify(a + aligned, fa + aligned, c->raw - aligned), out("\n");
    }
    MEMORY_BASIC_INFORMATION mb;
    zero(&mb, sizeof mb);
    if (VirtualQuery(a, &mb, sizeof mb)) {
        head(c->label, nm(how, "region")), out("size="), out(numx(mb.RegionSize)), out(" protect="),
            out(numx(mb.Protect)), out(" type-image="), out(yn(mb.Type == MEM_IMAGE)), out("\n");
    }
    head(c->label, nm(how, "b")), classify(base + c->b_rva, file_ + A_RAW + c->raw, B_SIZE), out("\n");
}

static void load_check(void) {
    SetLastError(12345);
    HMODULE m = LoadLibraryExW(dll_, 0, 0);
    DWORD e = GetLastError();
    head(c_->label, "load"), out(yn(m != 0)), out(" "), dec(m ? 0 : (long long)e), out("\n");
    if (!m)
        return;
    inspect("load", (const unsigned char *)m);
    FreeLibrary(m);
}

static void view_check(void) {
    if (!create_section_ || !map_view_)
        return;
    HANDLE f = CreateFileW(dll_, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ | FILE_SHARE_DELETE, 0,
                           OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE) {
        obs(c_->label, "view-open-error", GetLastError());
        return;
    }
    HANDLE s = 0;
    LONG st = create_section_(&s, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, 0, 0, PAGE_READONLY,
                              SEC_IMAGE, f);
    CloseHandle(f);
    head(c_->label, "view"), out(numx((unsigned)st));
    void *base = 0;
    if (st >= 0) {
        SIZE_T vs = 0;
        LONG m = map_view_(s, GetCurrentProcess(), &base, 0, 0, 0, &vs, 2, 0, PAGE_READONLY);
        out(" map="), out(numx((unsigned)m));
        if (m < 0)
            base = 0;
    }
    out("\n");
    if (base) {
        inspect("view", (const unsigned char *)base);
        if (unmap_view_)
            unmap_view_(GetCurrentProcess(), base);
    }
    if (st >= 0 && close_)
        close_(s);
}

static void run_case(void) {
    int w = write_image();
    obs_yn(c_->label, "written", w);
    if (w) {
        load_check();
        view_check();
    }
    obs_yn(c_->label, "removed", DeleteFileW(dll_) != 0);
}

void entry(void) {
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    create_section_ = OPT(create_section_fn, nt, "NtCreateSection");
    map_view_ = OPT(map_view_fn, nt, "NtMapViewOfSection");
    unmap_view_ = OPT(unmap_view_fn, nt, "NtUnmapViewOfSection");
    close_ = OPT(close_fn, nt, "NtClose");
    own_dir(dir_, MAX_PATH);
    WCHAR *e = wput(work_, dir_);
    e = wput(e, L"m11st-");
    e = wnum(e, GetCurrentProcessId());
    wput(e, L"\\");
    obs_yn("probe", "work-directory", CreateDirectoryW(work_, 0) != 0);
    join_w(dll_, work_, L"tail.dll");
    for (unsigned i = 0; i < sizeof cases_ / sizeof cases_[0]; i++) {
        c_ = &cases_[i];
        if (!fam(c_->label, run_case))
            break;
    }
    DeleteFileW(dll_);
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(work_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
