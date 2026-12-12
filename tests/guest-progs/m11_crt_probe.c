// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 three games (target/game-analysis/report.md, item 4): an
// observation-only probe of the CRT functions Hogwarts Legacy imports and
// minwine lacks, where Learn and the C++ standard leave the answer open.
// No verdict and no golden: every line is "observe <family>-<name>
// <values>" and the program exits 0. ucrtbase, vcruntime140 and msvcp140
// are loaded by name and every function is resolved at run time ("observe
// missing <name>" where it is absent); the C++ functions are called through
// the Microsoft x64 convention (`this` first), as a program built against
// Microsoft's STL calls them, with no Microsoft header or code.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
//   ucrt      _wtoi64 (overflow, signs, spaces, non-ASCII digits, errno);
//             _stat64i32, _stat32i64 and _fstat64i32 against _stat64 (mode,
//             nlink, dev/rdev, size, times) for a file, a directory, a
//             read-only file, a pipe and a file past 4 GiB (sparse; its
//             32-bit size field and errno); errors through the invalid-
//             parameter handler; rename onto an existing file, a missing
//             source, directories; _heapchk; _time32 against _time64
//   rtti      vcruntime140's __RTtypeid on a hand-built object with
//             Microsoft x64 RTTI (signature 1 and 0), NULL and a NULL
//             vtable (the exception codes); __std_type_info_name on
//             decorated names (the undecorated text, the cache)
//   msvcp     msvcp140's _Mtx_init types and results, trylock on a held
//             mutex, _Cnd_init, _Thrd_start's handle, id and exit code;
//             codecvt<wchar_t, char, _Mbstatet>::in in the "C" locale
//             (bytes past 0x7f, a short output buffer, empty input);
//             facet _Incref/_Decref results; locale::_Init, _Locimp::
//             _New_Locimp and _Locimp_Addfac; _Yarn<char>::operator=
//
// It works in a directory it makes beside itself and removes it.

#include "m11probe.h"

static HMODULE ucrt_, vcr_, msvcp_;
static WCHAR dirw_[MAX_PATH];
static char dira_[MAX_PATH * 2];
static char pa_[MAX_PATH * 2 + 64], pb_[MAX_PATH * 2 + 64];

static char *pathA(char *o, const char *name) {
    char *e = o;
    for (const char *s = dira_; *s;)
        *e++ = *s++;
    while (*name)
        *e++ = *name++;
    *e = 0;
    return o;
}

// ------------------------------------------------------------ ucrt

typedef int *(__cdecl *errno_fn)(void);
typedef void(__cdecl *iph_t)(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, uintptr_t);
typedef iph_t(__cdecl *set_iph_fn)(iph_t);
static errno_fn errno_;
static volatile LONG iph_calls_;

static void __cdecl iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&iph_calls_);
}

static int err(void) {
    return errno_ ? *errno_() : -1;
}

static void set_err(int v) {
    if (errno_)
        *errno_() = v;
}

/// "<ret> errno=<e> handler=<0|1>"
#define CRT(label, expr)                                                                                               \
    do {                                                                                                               \
        set_err(0);                                                                                                    \
        iph_calls_ = 0;                                                                                                \
        long long r_ = 0;                                                                                              \
        DWORD x_ = 0;                                                                                                  \
        __try {                                                                                                        \
            r_ = (long long)(expr);                                                                                    \
        } __except (x_ = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                              \
        }                                                                                                              \
        head("ucrt", label);                                                                                           \
        if (x_)                                                                                                        \
            out("exception "), hex(x_);                                                                                \
        else                                                                                                           \
            dec(r_), out(" errno="), dec(err()), out(" handler="), dec(iph_calls_);                                    \
        out("\n");                                                                                                     \
    } while (0)

typedef long long(__cdecl *wtoi64_fn)(const wchar_t *);
typedef int(__cdecl *stat_fn)(const char *, void *);
typedef int(__cdecl *fstat_fn)(int, void *);
typedef int(__cdecl *rename_fn)(const char *, const char *);
typedef int(__cdecl *heapchk_fn)(void);
typedef long(__cdecl *time32_fn)(long *);
typedef long long(__cdecl *time64_fn)(long long *);
typedef int(__cdecl *osf_fn)(intptr_t, int);
typedef int(__cdecl *close_fn)(int);

// The ucrt layouts (x64), by offset: st_dev 0 (u32), st_ino 4 (u16),
// st_mode 6 (u16), st_nlink 8, st_uid 10, st_gid 12 (i16), st_rdev 16 (u32);
// then size and times differ per variant.
static unsigned char s64_[64], s64i32_[64], s32i64_[64];

static unsigned u16(const unsigned char *p, unsigned o) {
    return p[o] | p[o + 1] << 8;
}
static unsigned u32(const unsigned char *p, unsigned o) {
    return p[o] | p[o + 1] << 8 | p[o + 2] << 16 | (unsigned)p[o + 3] << 24;
}
static long long s64(const unsigned char *p, unsigned o) {
    return (long long)((unsigned long long)u32(p, o) | (unsigned long long)u32(p, o + 4) << 32);
}

static void stat_compare(const char *label, stat_fn st64, stat_fn s6432, stat_fn s3264, const char *p) {
    fill(s64_, sizeof s64_, 0xcc), fill(s64i32_, sizeof s64i32_, 0xcc), fill(s32i64_, sizeof s32i64_, 0xcc);
    set_err(0);
    int r0 = st64 ? st64(p, s64_) : -99;
    int e0 = err();
    set_err(0);
    int r1 = s6432 ? s6432(p, s64i32_) : -99;
    int e1 = err();
    set_err(0);
    int r2 = s3264 ? s3264(p, s32i64_) : -99;
    int e2 = err();
    head("ucrt", label);
    out("stat64="), dec(r0), out("/"), dec(e0), out(" stat64i32="), dec(r1), out("/"), dec(e1), out(" stat32i64=");
    dec(r2), out("/"), dec(e2);
    if (r0 == 0) {
        out(" mode="), out(numx(u16(s64_, 6))), out(" nlink="), dec((short)u16(s64_, 8)), out(" ino="), dec(u16(s64_, 4));
        out(" uid="), dec((short)u16(s64_, 10)), out(" gid="), dec((short)u16(s64_, 12));
        out(" dev-is-rdev="), out(yn(u32(s64_, 0) == u32(s64_, 16))), out(" dev-is-drive-c=");
        out(yn(u32(s64_, 0) == 2)), out(" size64="), out(numx((unsigned long long)s64(s64_, 24)));
        out(" mtime-after-2020="), out(yn(s64(s64_, 40) > 1577836800ll));
    }
    if (r1 == 0 || r1 == -1) {
        out(" i32-head-same="), out(yn(r0 == 0 && u16(s64i32_, 6) == u16(s64_, 6) && u32(s64i32_, 0) == u32(s64_, 0)));
        out(" i32-size-field="), out(numx(u32(s64i32_, 20))), out(" i32-times-same=");
        out(yn(s64(s64i32_, 24) == s64(s64_, 32) && s64(s64i32_, 32) == s64(s64_, 40) && s64(s64i32_, 40) == s64(s64_, 48)));
        out(" i32-untouched="), out(yn(s64i32_[6] == 0xcc && s64i32_[7] == 0xcc));
    }
    if (r2 == 0 || r2 == -1) {
        out(" 32i64-size-same="), out(yn(s64(s32i64_, 24) == s64(s64_, 24))), out(" 32i64-mtime-same=");
        out(yn((long long)(int)u32(s32i64_, 36) == s64(s64_, 40)));
        out(" 32i64-untouched="), out(yn(s32i64_[6] == 0xcc && s32i64_[7] == 0xcc));
    }
    out("\n");
}

static void ucrt(void) {
    errno_ = OPT(errno_fn, ucrt_, "_errno");
    set_iph_fn si = OPT(set_iph_fn, ucrt_, "_set_thread_local_invalid_parameter_handler");
    if (si)
        si(iph);
    wtoi64_fn wtoi64 = OPT(wtoi64_fn, ucrt_, "_wtoi64");
    if (wtoi64) {
        static const struct {
            const char *name;
            const wchar_t *s;
        } in[] = {{"123", L"123"},
                  {"min", L"-9223372036854775808"},
                  {"max", L"9223372036854775807"},
                  {"max-plus-1", L"9223372036854775808"},
                  {"min-minus-1", L"-9223372036854775809"},
                  {"huge", L"99999999999999999999999"},
                  {"spaces-plus-trailing", L"  +42x"},
                  {"tab-newline", L"\t\n-7"},
                  {"empty", L""},
                  {"hex", L"0x1A"},
                  {"arabic-indic-12", L"\x0661\x0662"},
                  {"fullwidth-34", L"\xff13\xff14"},
                  {"devanagari-5", L"\x096b"},
                  {"nbsp-5", L"\x00a0" L"5"},
                  {"ideographic-space-6", L"\x3000" L"6"},
                  {"double-sign", L"--5"}};
        for (unsigned i = 0; i < sizeof in / sizeof in[0]; i++) {
            set_err(0);
            long long v = wtoi64(in[i].s);
            head("ucrt", "wtoi64");
            out(in[i].name), out(" "), dec(v), out(" errno="), dec(err()), out("\n");
        }
        CRT("wtoi64-null", wtoi64(0));
    }
    stat_fn st64 = OPT(stat_fn, ucrt_, "_stat64");
    stat_fn s6432 = OPT(stat_fn, ucrt_, "_stat64i32");
    stat_fn s3264 = OPT(stat_fn, ucrt_, "_stat32i64");
    fstat_fn fs6432 = OPT(fstat_fn, ucrt_, "_fstat64i32");
    fstat_fn fs64 = OPT(fstat_fn, ucrt_, "_fstat64");
    osf_fn osf = OPT(osf_fn, ucrt_, "_open_osfhandle");
    close_fn cl = OPT(close_fn, ucrt_, "_close");
    // A small file, a read-only one, the directory, missing names.
    HANDLE h = CreateFileA(pathA(pa_, "f.txt"), GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD w;
    WriteFile(h, "0123456789", 10, &w, 0);
    CloseHandle(h);
    stat_compare("stat-file", st64, s6432, s3264, pa_);
    CopyFileA(pa_, pathA(pb_, "ro.txt"), FALSE);
    SetFileAttributesA(pb_, FILE_ATTRIBUTE_READONLY);
    stat_compare("stat-read-only", st64, s6432, s3264, pb_);
    SetFileAttributesA(pb_, FILE_ATTRIBUTE_NORMAL);
    DeleteFileA(pb_);
    pathA(pb_, "");
    pb_[slen_(pb_) - 1] = 0; // the directory, no trailing backslash
    stat_compare("stat-directory", st64, s6432, s3264, pb_);
    stat_compare("stat-directory-trailing-backslash", st64, s6432, s3264, pathA(pb_, ""));
    stat_compare("stat-file-trailing-backslash", st64, s6432, s3264, pathA(pb_, "f.txt\\"));
    stat_compare("stat-missing", st64, s6432, s3264, pathA(pb_, "missing.txt"));
    stat_compare("stat-root-c", st64, s6432, s3264, "C:\\");
    stat_compare("stat-drive-c-no-slash", st64, s6432, s3264, "C:");
    stat_compare("stat-wildcard", st64, s6432, s3264, pathA(pb_, "*.txt"));
    if (s6432)
        CRT("stat64i32-null-path", s6432(0, s64i32_));
    if (s6432)
        CRT("stat64i32-null-buffer", s6432(pa_, 0));
    // Past 4 GiB: a sparse file.
    h = CreateFileA(pathA(pb_, "big.bin"), GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD got = 0;
    BOOL sparse = DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &got, 0);
    LARGE_INTEGER at;
    at.QuadPart = 0x100000010ll; // 4 GiB + 16
    BOOL big = SetFilePointerEx(h, at, 0, FILE_BEGIN) && SetEndOfFile(h);
    CloseHandle(h);
    obs_yn("ucrt", "big-file-sparse", sparse);
    obs_yn("ucrt", "big-file-made", big);
    if (big)
        stat_compare("stat-past-4g", st64, s6432, s3264, pb_);
    // 2 GiB + 16: past a signed 32-bit size only.
    h = CreateFileA(pathA(pb_, "mid.bin"), GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DeviceIoControl(h, FSCTL_SET_SPARSE, 0, 0, 0, 0, &got, 0);
    at.QuadPart = 0x80000010ll;
    BOOL mid = SetFilePointerEx(h, at, 0, FILE_BEGIN) && SetEndOfFile(h);
    CloseHandle(h);
    if (mid)
        stat_compare("stat-past-2g", st64, s6432, s3264, pb_);
    // _fstat64i32 on descriptors.
    if (fs6432 && osf && cl) {
        static const char *const names[] = {"f.txt", "big.bin", "mid.bin"};
        static const char *const labels[] = {"fstat-file", "fstat-past-4g", "fstat-past-2g"};
        for (unsigned i = 0; i < 3; i++) {
            HANDLE f = CreateFileA(pathA(pb_, names[i]), GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
            int fd = osf((intptr_t)f, 0x8000 /* _O_BINARY */);
            fill(s64i32_, sizeof s64i32_, 0xcc), fill(s64_, sizeof s64_, 0xcc);
            set_err(0);
            int r1 = fs6432(fd, s64i32_);
            int e1 = err();
            int r0 = fs64 ? fs64(fd, s64_) : -99;
            head("ucrt", labels[i]);
            dec(r1), out(" errno="), dec(e1), out(" fstat64="), dec(r0), out(" mode="), out(numx(u16(s64i32_, 6)));
            out(" mode-same="), out(yn(u16(s64i32_, 6) == u16(s64_, 6))), out(" nlink="), dec((short)u16(s64i32_, 8));
            out(" size-field="), out(numx(u32(s64i32_, 20))), out(" dev="), dec(u32(s64i32_, 0)), out(" times-same=");
            out(yn(s64(s64i32_, 32) == s64(s64_, 40))), out("\n");
            cl(fd);
        }
        HANDLE pr = 0, pw = 0;
        CreatePipe(&pr, &pw, 0, 0);
        int fd = osf((intptr_t)pr, 0);
        fill(s64i32_, sizeof s64i32_, 0xcc);
        set_err(0);
        int r = fs6432(fd, s64i32_);
        head("ucrt", "fstat-pipe");
        dec(r), out(" errno="), dec(err()), out(" mode="), out(numx(u16(s64i32_, 6))), out(" nlink=");
        dec((short)u16(s64i32_, 8)), out(" dev="), dec(u32(s64i32_, 0)), out(" size-field=");
        out(numx(u32(s64i32_, 20))), out(" mtime-zero="), out(yn(s64(s64i32_, 32) == 0)), out("\n");
        cl(fd);
        CloseHandle(pw);
        CRT("fstat-bad-fd", fs6432(9999, s64i32_));
        CRT("fstat-fd-minus-1", fs6432(-1, s64i32_));
        CRT("fstat-null-buffer", fs6432(0, 0));
    }
    DeleteFileA(pathA(pb_, "big.bin"));
    DeleteFileA(pathA(pb_, "mid.bin"));
    // rename.
    rename_fn rn = OPT(rename_fn, ucrt_, "rename");
    if (rn) {
        CRT("rename-file", rn(pathA(pa_, "f.txt"), pathA(pb_, "g.txt")));
        h = CreateFileA(pathA(pa_, "h.txt"), GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
        CloseHandle(h);
        CRT("rename-onto-existing", rn(pathA(pa_, "h.txt"), pathA(pb_, "g.txt")));
        obs_yn("ucrt", "rename-onto-existing-source-kept", GetFileAttributesA(pa_) != INVALID_FILE_ATTRIBUTES);
        CRT("rename-missing-source", rn(pathA(pa_, "nope.txt"), pathA(pb_, "nope2.txt")));
        CRT("rename-into-missing-directory", rn(pathA(pa_, "h.txt"), pathA(pb_, "nodir\\h.txt")));
        CreateDirectoryA(pathA(pa_, "d1"), 0);
        CRT("rename-directory", rn(pathA(pa_, "d1"), pathA(pb_, "d2")));
        CreateDirectoryA(pathA(pa_, "d3"), 0);
        CRT("rename-directory-onto-existing-directory", rn(pathA(pa_, "d3"), pathA(pb_, "d2")));
        CRT("rename-file-onto-directory", rn(pathA(pa_, "h.txt"), pathA(pb_, "d2")));
        CRT("rename-to-same-name", rn(pathA(pa_, "h.txt"), pathA(pb_, "h.txt")));
        h = CreateFileA(pathA(pa_, "h.txt"), GENERIC_READ, 0, 0, OPEN_EXISTING, 0, 0);
        CRT("rename-open-file", rn(pathA(pa_, "h.txt"), pathA(pb_, "i.txt")));
        CloseHandle(h);
        CRT("rename-null-old", rn(0, pathA(pb_, "x.txt")));
        CRT("rename-null-new", rn(pathA(pa_, "h.txt"), 0));
        CRT("rename-empty-new", rn(pathA(pa_, "h.txt"), ""));
        RemoveDirectoryA(pathA(pa_, "d2"));
        RemoveDirectoryA(pathA(pa_, "d3"));
        RemoveDirectoryA(pathA(pa_, "d1"));
        DeleteFileA(pathA(pa_, "h.txt"));
        DeleteFileA(pathA(pa_, "i.txt"));
    }
    DeleteFileA(pathA(pa_, "g.txt"));
    DeleteFileA(pathA(pa_, "f.txt"));
    heapchk_fn hc = OPT(heapchk_fn, ucrt_, "_heapchk");
    if (hc)
        CRT("heapchk", hc());
    time32_fn t32 = OPT(time32_fn, ucrt_, "_time32");
    time64_fn t64 = OPT(time64_fn, ucrt_, "_time64");
    if (t32 && t64) {
        long a = 0;
        long long b = t64(0);
        long r = t32(&a);
        long long c = t64(0);
        obs_yn("ucrt", "time32-between-time64-calls", r >= b && r <= c);
        obs_yn("ucrt", "time32-stores-result", a == r);
        CRT("time32-null", t32(0) > 0);
    }
}

// ------------------------------------------------------------ rtti

typedef void *(__cdecl *rttid_fn)(void *);
typedef const char *(__cdecl *tiname_fn)(void *, void *);
typedef void(__cdecl *tidestroy_fn)(void *);

typedef struct {
    const void *vfptr;
    char *undecorated;
    char name[64];
} td_t;

typedef struct {
    DWORD signature, offset, cd_offset, type_rva, class_rva, self_rva;
} col_t;

static td_t td_, td0_;
static col_t col_, col0_;
static const void *vt_[2], *vt0_[2];
static struct {
    const void *vfptr;
} obj_, obj0_, objnull_;
static __attribute__((aligned(16))) unsigned char root_[16];

static DWORD rva(const void *p) {
    return (DWORD)((const char *)p - (const char *)GetModuleHandleW(0));
}

static void copy_name(char *d, const char *s) {
    while ((*d++ = *s++))
        ;
}

static void rtti(void) {
    rttid_fn rt = OPT(rttid_fn, vcr_, "__RTtypeid");
    tiname_fn tn = OPT(tiname_fn, vcr_, "__std_type_info_name");
    tidestroy_fn td = OPT(tidestroy_fn, vcr_, "__std_type_info_destroy_list");
    if (rt) {
        copy_name(td_.name, ".?AVProbe@@");
        col_.signature = 1;
        col_.type_rva = rva(&td_);
        col_.self_rva = rva(&col_);
        vt_[0] = &col_;
        vt_[1] = 0;
        obj_.vfptr = &vt_[1];
        GREX("rtti", "rttypeid-signature-1-is-descriptor", rt(&obj_) == &td_);
        copy_name(td0_.name, ".?AVProbe0@@");
        col0_.signature = 0;
        col0_.type_rva = rva(&td0_);
        vt0_[0] = &col0_;
        obj0_.vfptr = &vt0_[1];
        GREX("rtti", "rttypeid-signature-0-is-descriptor", rt(&obj0_) == &td0_);
        GREX("rtti", "rttypeid-null", rt(0) != 0);
        objnull_.vfptr = 0;
        GREX("rtti", "rttypeid-null-vtable", rt(&objnull_) != 0);
    }
    if (tn) {
        static const char *const names[] = {".?AVFoo@@",
                                            ".?AUBar@ns@@",
                                            ".H",
                                            ".PEAX",
                                            ".PEBD",
                                            ".?AV?$vector@HV?$allocator@H@std@@@std@@",
                                            ".?AW4Color@@",
                                            ".?AV<lambda_1>@?1??main@@YAHXZ@",
                                            ".N",
                                            ".?AVtype_info@@",
                                            ".?AUFoo@@",
                                            ".?AVFoo",
                                            "garbage",
                                            "",
                                            ".?AV?$basic_ostream@_WU?$char_traits@_W@std@@@std@@"};
        static td_t d[sizeof names / sizeof names[0]];
        for (unsigned i = 0; i < sizeof names / sizeof names[0]; i++) {
            zero(&d[i], sizeof d[i]);
            copy_name(d[i].name, names[i]);
            const char *r = 0;
            DWORD x = 0;
            __try {
                r = tn(&d[i].undecorated, root_);
            } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
            }
            head("rtti", "name");
            out("["), put_a(names[i], 80), out("] ");
            if (x) {
                out("exception "), hex(x), out("\n");
                continue;
            }
            out("["), put_a(r, 200), out("] cached="), out(yn(r && r == d[i].undecorated));
            const char *again = tn(&d[i].undecorated, root_);
            out(" second-call-same="), out(yn(again == r)), out("\n");
        }
        obs_yn("rtti", "root-list-non-empty", ((unsigned long long *)root_)[0] || ((unsigned long long *)root_)[1]);
        if (td) {
            td(root_);
            obs_yn("rtti", "destroy-list-empties-root", !((unsigned long long *)root_)[0]);
            obs_yn("rtti", "destroy-list-clears-cached-pointer", d[0].undecorated == 0);
        }
    }
}

// ------------------------------------------------------------ msvcp

typedef int(__cdecl *mtx_init_fn)(void **, int);
typedef void(__cdecl *mtx_destroy_fn)(void *);
typedef int(__cdecl *mtx_op_fn)(void *);
typedef int(__cdecl *cnd_init_fn)(void **);
typedef void(__cdecl *cnd_destroy_fn)(void *);
typedef unsigned(__stdcall *thrd_cb)(void *);
typedef struct {
    void *hnd;
    unsigned id;
} thrd_t_;
typedef int(__cdecl *thrd_start_fn)(thrd_t_ *, thrd_cb, void *);
typedef void *(__cdecl *ctor_fn)(void *, size_t);
typedef void(__cdecl *dtor_fn)(void *);
typedef int(__cdecl *in_fn)(void *, void *, const char *, const char *, const char **, wchar_t *, wchar_t *,
                            wchar_t **);
typedef void(__cdecl *incref_fn)(void *);
typedef void *(__cdecl *decref_fn)(void *);
typedef void *(__cdecl *init_fn)(int);
typedef void *(__cdecl *newloc_fn)(void *);
typedef void(__cdecl *addfac_fn)(void *, void *, size_t);
typedef size_t(__cdecl *idop_fn)(void *);
typedef void *(__cdecl *yarn_assign_fn)(void *, const char *);

static volatile LONG thr_arg_ok_;
static DWORD thr_seen_id_;

static unsigned __stdcall thr_fn(void *a) {
    thr_arg_ok_ = a == (void *)&thr_arg_ok_;
    thr_seen_id_ = GetCurrentThreadId();
    return 77;
}

static __attribute__((aligned(16))) unsigned char facet_[512], facet2_[512];

static void msvcp(void) {
    mtx_init_fn mi = OPT(mtx_init_fn, msvcp_, "_Mtx_init");
    mtx_destroy_fn md = OPT(mtx_destroy_fn, msvcp_, "_Mtx_destroy");
    mtx_op_fn ml = OPT(mtx_op_fn, msvcp_, "_Mtx_lock");
    mtx_op_fn mt = OPT(mtx_op_fn, msvcp_, "_Mtx_trylock");
    mtx_op_fn mu = OPT(mtx_op_fn, msvcp_, "_Mtx_unlock");
    if (mi && md) {
        static const int types[] = {1, 2, 4, 0x101, 0x102, 0x104, 0, 8, 0x200, 0x7fffffff};
        for (unsigned i = 0; i < sizeof types / sizeof types[0]; i++) {
            void *m = (void *)(ULONG_PTR)0xcccc;
            int r = mi(&m, types[i]);
            head("msvcp", "mtx-init");
            out(numx((unsigned)types[i])), out(" "), dec(r), out(" handle-set="), out(yn(m && m != (void *)(ULONG_PTR)0xcccc));
            if (r == 0 && ml && mt && mu && m) {
                int a = ml(m), b = mt(m);
                out(" lock="), dec(a), out(" trylock-while-held="), dec(b);
                if (b == 0)
                    mu(m);
                mu(m);
                md(m);
            }
            out("\n");
        }
    }
    cnd_init_fn ci = OPT(cnd_init_fn, msvcp_, "_Cnd_init");
    cnd_destroy_fn cd = OPT(cnd_destroy_fn, msvcp_, "_Cnd_destroy");
    mtx_op_fn cs = OPT(mtx_op_fn, msvcp_, "_Cnd_signal");
    mtx_op_fn cb = OPT(mtx_op_fn, msvcp_, "_Cnd_broadcast");
    if (ci && cd) {
        void *c = (void *)(ULONG_PTR)0xcccc;
        int r = ci(&c);
        head("msvcp", "cnd-init");
        dec(r), out(" handle-set="), out(yn(c && c != (void *)(ULONG_PTR)0xcccc));
        if (r == 0 && cs && cb)
            out(" signal="), dec(cs(c)), out(" broadcast="), dec(cb(c));
        out("\n");
        if (r == 0)
            cd(c);
    }
    thrd_start_fn ts = OPT(thrd_start_fn, msvcp_, "_Thrd_start");
    if (ts) {
        thrd_t_ t;
        t.hnd = (void *)(ULONG_PTR)0xcccc, t.id = 0xcccc;
        int r = ts(&t, thr_fn, (void *)&thr_arg_ok_);
        head("msvcp", "thrd-start");
        dec(r), out(" handle-set="), out(yn(t.hnd && t.hnd != (void *)(ULONG_PTR)0xcccc));
        if (r == 0 && t.hnd) {
            WaitForSingleObject(t.hnd, 10000);
            DWORD code = 0;
            GetExitCodeThread(t.hnd, &code);
            out(" id-is-thread-id="), out(yn(t.id == GetThreadId(t.hnd))), out(" id-is-callee-id=");
            out(yn(t.id == thr_seen_id_)), out(" exit-code="), dec(code), out(" arg-passed="), out(yn(thr_arg_ok_));
            CloseHandle(t.hnd);
        }
        out("\n");
    }
    // codecvt<wchar_t, char, _Mbstatet>.
    ctor_fn ctor = OPT(ctor_fn, msvcp_, "??0?$codecvt@_WDU_Mbstatet@@@std@@QEAA@_K@Z");
    dtor_fn dtor = OPT(dtor_fn, msvcp_, "??1?$codecvt@_WDU_Mbstatet@@@std@@MEAA@XZ");
    in_fn in = OPT(in_fn, msvcp_, "?in@?$codecvt@_WDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_W3AEAPEA_W@Z");
    size_t *id = (size_t *)(void *)OPT(FARPROC, msvcp_, "?id@?$codecvt@_WDU_Mbstatet@@@std@@2V0locale@2@A");
    incref_fn inc = OPT(incref_fn, msvcp_, "?_Incref@facet@locale@std@@UEAAXXZ");
    decref_fn decr = OPT(decref_fn, msvcp_, "?_Decref@facet@locale@std@@UEAAPEAV_Facet_base@3@XZ");
    init_fn linit = OPT(init_fn, msvcp_, "?_Init@locale@std@@CAPEAV_Locimp@12@_N@Z");
    newloc_fn newloc = OPT(newloc_fn, msvcp_, "?_New_Locimp@_Locimp@locale@std@@CAPEAV123@AEBV123@@Z");
    addfac_fn addfac = OPT(addfac_fn, msvcp_, "?_Locimp_Addfac@_Locimp@locale@std@@CAXPEAV123@PEAVfacet@23@_K@Z");
    idop_fn idop = OPT(idop_fn, msvcp_, "??Bid@locale@std@@QEAA_KXZ");
    yarn_assign_fn ya = OPT(yarn_assign_fn, msvcp_, "??4?$_Yarn@D@std@@QEAAAEAV01@PEBD@Z");
    if (id)
        obs_yn("msvcp", "codecvt-wchar-id-unstamped-at-start", *id == 0);
    if (ctor && in) {
        void *r = 0;
        DWORD x = 0;
        __try {
            r = ctor(facet_, 0);
        } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
        head("msvcp", "codecvt-ctor");
        if (x)
            out("exception "), hex(x);
        else
            out("returns-this="), out(yn(r == facet_)), out(" refs-field="), dec(*(int *)(facet_ + 8));
        out("\n");
        if (!x) {
            static const struct {
                const char *name;
                const char *s;
                int n, cap;
            } cases[] = {{"ascii", "abc", 3, 16},
                         {"high-bytes", "\x80\xa0\xe9\xff", 4, 16},
                         {"utf8-e-acute", "\xc3\xa9", 2, 16},
                         {"short-output", "abcdef", 6, 2},
                         {"empty", "", 0, 16},
                         {"nul-inside", "a\0b", 3, 16},
                         {"output-0", "abc", 3, 0}};
            for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
                unsigned char st[8];
                zero(st, sizeof st);
                static wchar_t o[32];
                for (unsigned k = 0; k < 32; k++)
                    o[k] = 0xcccc;
                const char *mid1 = 0;
                wchar_t *mid2 = 0;
                int rr = -1;
                x = 0;
                __try {
                    rr = in(facet_, st, cases[i].s, cases[i].s + cases[i].n, &mid1, o, o + cases[i].cap, &mid2);
                } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
                }
                head("msvcp", "codecvt-in");
                out(cases[i].name), out(" ");
                if (x) {
                    out("exception "), hex(x), out("\n");
                    continue;
                }
                dec(rr), out(" consumed="), dec(mid1 ? mid1 - cases[i].s : -1), out(" produced=");
                long long np = mid2 ? mid2 - o : -1;
                dec(np), out(" units=[");
                for (long long k = 0; k < np && k < 16; k++)
                    out(k ? "," : ""), out(numx(o[k]));
                out("] state-zero="), out(yn(!st[0] && !st[1] && !st[2] && !st[3] && !st[4] && !st[5]));
                out("\n");
            }
            if (inc && decr) {
                inc(facet_);
                inc(facet_);
                void *a = decr(facet_);
                void *b = decr(facet_);
                head("msvcp", "facet-refs");
                out("decref-to-1-null="), out(yn(a == 0)), out(" decref-to-0-is-this="), out(yn(b == facet_)), out("\n");
            }
            if (dtor) {
                x = 0;
                __try {
                    dtor(facet_);
                } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
                }
                obs_hex("msvcp", "codecvt-dtor-exception", x);
            }
        }
    }
    if (linit) {
        void *a = linit(0), *b = linit(0);
        obs_yn("msvcp", "locale-init-non-null", a != 0);
        obs_yn("msvcp", "locale-init-same-twice", a == b);
        if (newloc && a) {
            void *n = 0;
            DWORD x = 0;
            __try {
                n = newloc(a);
            } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
            }
            head("msvcp", "new-locimp");
            if (x)
                out("exception "), hex(x);
            else
                out("non-null="), out(yn(n != 0)), out(" differs-from-global="), out(yn(n != a)), out(" refs=");
            if (!x && n)
                dec(*(int *)((char *)n + 8));
            out("\n");
            if (n && ctor && addfac && idop && id) {
                size_t idx = idop(id);
                ctor(facet2_, 0);
                x = 0;
                __try {
                    addfac(n, facet2_, idx);
                } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
                }
                head("msvcp", "addfac");
                if (x) {
                    out("exception "), hex(x), out("\n");
                } else {
                    void **vec = *(void ***)((char *)n + 16);
                    size_t count = *(size_t *)((char *)n + 24);
                    out("id-positive="), out(yn(idx > 0)), out(" count-above-id="), out(yn(count > idx));
                    int at = 0;
                    __try {
                        at = vec && count > idx && vec[idx] == facet2_;
                    } __except (EXCEPTION_EXECUTE_HANDLER) {
                        at = -1;
                    }
                    out(" facet-at-id="), dec(at), out(" facet-refs="), dec(*(int *)(facet2_ + 8)), out("\n");
                }
            }
        }
    }
    if (ya) {
        struct {
            char *p;
            char nul;
        } y = {0, 0};
        static const char text[] = "abc";
        void *r = ya(&y, text);
        head("msvcp", "yarn-assign");
        out("returns-this="), out(yn(r == &y)), out(" copied="), out(yn(y.p && y.p != text && same(y.p, text)));
        ya(&y, 0);
        out(" null-clears="), out(yn(y.p == 0)), out("\n");
    }
}

void entry(void) {
    ucrt_ = LoadLibraryA("ucrtbase.dll");
    vcr_ = LoadLibraryA("vcruntime140.dll");
    msvcp_ = LoadLibraryA("msvcp140.dll");
    obs_yn("probe", "ucrtbase-loaded", ucrt_ != 0);
    obs_yn("probe", "vcruntime140-loaded", vcr_ != 0);
    obs_yn("probe", "msvcp140-loaded", msvcp_ != 0);
    own_dir(dirw_, MAX_PATH);
    WCHAR *e = dirw_ + wlen(dirw_);
    wput(e, L"m11crt-");
    wnum(e + 7, GetCurrentProcessId());
    wput(dirw_ + wlen(dirw_), L"\\");
    obs_yn("probe", "work-directory", CreateDirectoryW(dirw_, 0) != 0);
    // The probe's directory in the ANSI code page, for the narrow CRT calls.
    WideCharToMultiByte(CP_ACP, 0, dirw_, -1, dira_, sizeof dira_, 0, 0);
    if (!fam("ucrt", ucrt))
        goto end;
    if (!fam("rtti", rtti))
        goto end;
    fam("msvcp", msvcp);
end:
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(dirw_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
