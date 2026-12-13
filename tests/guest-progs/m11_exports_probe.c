// level: kernel32-only
// link: ntdll advapi32 user32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 Hogwarts Legacy (run r7-dlls: the game's protected code walks
// kernel32's export table by name hash and calls kernel32!CreateFileW at its
// export RVA, which in minwine is a forwarder string): an observation-only
// probe of three things. No verdict and no golden; the program exits 0.
//
//   exports  The export tables of the loaded kernel32.dll, kernelbase.dll
//            and ntdll.dll, read from the modules in memory (GetModuleHandle
//            and the PE headers). One line per named export,
//              <dll> <name> code [jmp-import <module> same|other|unknown]
//              <dll> <name> forward <target string>
//            and one per export with no name, "<dll> #<ordinal> ...". "code"
//            is an RVA outside the export directory, "forward" one inside
//            it. A code entry whose first instruction is `jmp qword ptr
//            [rip+disp32]` (FF 25 or 48 FF 25, a jump through an import
//            slot) also names the module the slot points into and whether
//            the target is that module's export of the same name ("same").
//            Then "observe exports-<dll>-named <n>", "-unnamed <n>",
//            "-forwards <n>", "-stubs <n>".
//   wts      wtsapi32's WTSRegisterSessionNotification and
//            WTSUnRegisterSessionNotification with a NULL HWND, a destroyed
//            HWND, bad flags, a window that never registered, and the good
//            cases (D858's inferred answers): "<result> <last error>", the
//            last error preset to 12345.
//   uia      uiautomationcore's UiaClientsAreListening,
//            UiaHostProviderFromHwnd (NULL, not a window, destroyed, NULL out
//            pointer, a window), UiaRaiseAutomationEvent and
//            UiaRaiseAutomationPropertyChangedEvent with a NULL provider,
//            UiaReturnRawElementProvider(hwnd, 0, 0, NULL): HRESULTs in hex.
//   mitig    GetProcessMitigationPolicy for the current process and policies
//            0 to 19 (DEP, ASLR, dynamic code, strict handle checks, system
//            call disable, the options mask, extension points, CFG,
//            signature, fonts, image load, system call filter, payload
//            restriction, child process, side channel, user shadow stack,
//            redirection trust, user pointer auth, SEHOP), each at its
//            structure's size, 4 bytes more and 2 bytes: "<result> <last
//            error>" and the buffer's first 16 bytes (filled with 0xAA
//            before the call), and the errors for a NULL buffer, a NULL
//            process handle and policies out of range.
//
// wtsapi32 and uiautomationcore are loaded with LoadLibraryW and every
// function under study is resolved with GetProcAddress, so the probe builds
// without their import libraries and runs where they are missing ("observe
// missing <name>"). No addresses, RVAs, pids or paths are printed: ordinals
// and module names only.

#include "m11probe.h"

// ------------------------------------------------------------ buffered output

static char ob_[1 << 16];
static unsigned on_;

static void bflush(void) {
    if (on_)
        out_n(ob_, on_);
    on_ = 0;
}

static void bput(const char *s) {
    while (*s) {
        if (on_ >= sizeof ob_)
            bflush();
        ob_[on_++] = *s++;
    }
}

static void bput_c(char c) {
    if (on_ >= sizeof ob_)
        bflush();
    ob_[on_++] = c;
}

static void bput_dec(unsigned long long v) {
    char t[24];
    int n = 0;
    do {
        t[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        bput_c(t[--n]);
}

/// An ASCII string, bytes outside 0x21..0x7e (and '\\') as \xNN.
static void bput_a(const char *s, unsigned max) {
    static const char d[] = "0123456789abcdef";
    for (unsigned i = 0; i < max && s[i]; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c > 0x20 && c < 0x7f && c != '\\') {
            bput_c((char)c);
        } else {
            bput_c('\\');
            bput_c('x');
            bput_c(d[c >> 4]);
            bput_c(d[c & 15]);
        }
    }
}

// ------------------------------------------------------------ exports

/// The lower-case base name of module `m` ("kernelbase.dll"); empty when
/// unknown.
static void module_name(HMODULE m, char *outp, unsigned cap) {
    static WCHAR path[MAX_PATH];
    DWORD n = GetModuleFileNameW(m, path, MAX_PATH);
    DWORD s = n;
    while (s && path[s - 1] != '\\' && path[s - 1] != '/')
        s--;
    unsigned k = 0;
    for (DWORD i = s; i < n && k + 1 < cap; i++) {
        WCHAR c = path[i];
        if (c >= 'A' && c <= 'Z')
            c = (WCHAR)(c + 32);
        outp[k++] = c < 0x80 ? (char)c : '?';
    }
    outp[k] = 0;
}

/// For a code entry at `p`: 1 and " jmp-import <module> same|other" when
/// its first instruction jumps through a pointer slot, else 0.
static int stub(const unsigned char *p, const char *name) {
    const unsigned char *next;
    int disp;
    if (p[0] == 0x48 && p[1] == 0xFF && p[2] == 0x25) {
        disp = *(const int *)(p + 3);
        next = p + 7;
    } else if (p[0] == 0xFF && p[1] == 0x25) {
        disp = *(const int *)(p + 2);
        next = p + 6;
    } else {
        return 0;
    }
    const void *t = *(void *const *)(next + disp);
    HMODULE hm = 0;
    bput(" jmp-import ");
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)t, &hm) ||
        !hm) {
        bput("unknown");
        return 1;
    }
    char mn[64];
    module_name(hm, mn, sizeof mn);
    bput(mn[0] ? mn : "unnamed");
    if (name)
        bput((const void *)GetProcAddress(hm, name) == t ? " same" : " other");
    return 1;
}

static unsigned char named_[65536];

static void dump(const char *dll, HMODULE m) {
    if (!m) {
        obs_s("exports", dll, "not-loaded");
        return;
    }
    const unsigned char *base = (const unsigned char *)m;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + ((const IMAGE_DOS_HEADER *)base)->e_lfanew);
    const IMAGE_DATA_DIRECTORY *dd = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    const IMAGE_EXPORT_DIRECTORY *ed = (const IMAGE_EXPORT_DIRECTORY *)(base + dd->VirtualAddress);
    const DWORD *names = (const DWORD *)(base + ed->AddressOfNames);
    const WORD *ords = (const WORD *)(base + ed->AddressOfNameOrdinals);
    const DWORD *funcs = (const DWORD *)(base + ed->AddressOfFunctions);
    unsigned nnamed = 0, nunnamed = 0, nfwd = 0, nstub = 0;
    for (unsigned i = 0; i < sizeof named_; i++)
        named_[i] = 0;
    for (DWORD pass = 0; pass < 2; pass++) {
        DWORD count = pass ? ed->NumberOfFunctions : ed->NumberOfNames;
        for (DWORD i = 0; i < count; i++) {
            DWORD idx = pass ? i : ords[i];
            const char *n = pass ? 0 : (const char *)(base + names[i]);
            if (pass) {
                if (i < sizeof named_ && named_[i])
                    continue;
                if (funcs[i] == 0)
                    continue;
                nunnamed++;
            } else {
                if (idx < sizeof named_)
                    named_[idx] = 1;
                nnamed++;
            }
            DWORD rva = funcs[idx];
            bput(dll);
            bput_c(' ');
            if (n) {
                bput_a(n, 256);
            } else {
                bput_c('#');
                bput_dec(ed->Base + i);
            }
            if (rva >= dd->VirtualAddress && rva < dd->VirtualAddress + dd->Size) {
                bput(" forward ");
                bput_a((const char *)(base + rva), 256);
                nfwd++;
            } else {
                bput(" code");
                __try {
                    nstub += (unsigned)stub(base + rva, n);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    bput(" unreadable");
                }
            }
            bput_c('\n');
        }
    }
    bflush();
    head("exports", dll);
    out("named ");
    dec(nnamed);
    out(" unnamed ");
    dec(nunnamed);
    out(" forwards ");
    dec(nfwd);
    out(" stubs ");
    dec(nstub);
    out("\n");
}

static void exports(void) {
    dump("kernel32", GetModuleHandleW(L"kernel32.dll"));
    dump("kernelbase", GetModuleHandleW(L"kernelbase.dll"));
    dump("ntdll", GetModuleHandleW(L"ntdll.dll"));
}

// ------------------------------------------------------------ windows

static HWND live_window(void) {
    static ATOM cls;
    if (!cls) {
        WNDCLASSW wc;
        zero(&wc, sizeof wc);
        wc.lpfnWndProc = DefWindowProcW;
        wc.hInstance = GetModuleHandleW(0);
        wc.lpszClassName = L"m11ExportsProbe";
        cls = RegisterClassW(&wc);
    }
    return CreateWindowExW(0, L"m11ExportsProbe", L"", WS_OVERLAPPEDWINDOW, 0, 0, 64, 64, 0, 0, GetModuleHandleW(0),
                           0);
}

static HWND dead_window(void) {
    HWND h = live_window();
    DestroyWindow(h);
    return h;
}

// ------------------------------------------------------------ wts

static void wts(void) {
    HMODULE m = LoadLibraryW(L"wtsapi32.dll");
    obs_yn("wts", "loaded", m != 0);
    typedef BOOL(WINAPI * reg_fn)(HWND, DWORD);
    typedef BOOL(WINAPI * unreg_fn)(HWND);
    reg_fn reg = OPT(reg_fn, m, "WTSRegisterSessionNotification");
    unreg_fn unreg = OPT(unreg_fn, m, "WTSUnRegisterSessionNotification");
    if (!reg || !unreg)
        return;
    HWND a = live_window(), b = live_window(), c = live_window(), dead = dead_window();
    obs_yn("wts", "windows-made", a && b && c && dead);
    GRE("wts", "register-null-hwnd", reg(0, 0));
    GRE("wts", "register-null-hwnd-all", reg(0, 1));
    GRE("wts", "register-destroyed", reg(dead, 0));
    GRE("wts", "register-not-window", reg((HWND)(ULONG_PTR)0x1234, 0));
    GRE("wts", "register-bad-flags-2", reg(a, 2));
    GRE("wts", "register-bad-flags-ffffffff", reg(a, 0xFFFFFFFF));
    GRE("wts", "register-null-hwnd-bad-flags", reg(0, 2));
    GRE("wts", "unregister-null-hwnd", unreg(0));
    GRE("wts", "unregister-destroyed", unreg(dead));
    GRE("wts", "unregister-not-window", unreg((HWND)(ULONG_PTR)0x1234));
    GRE("wts", "unregister-never-registered", unreg(b));
    GRE("wts", "register-this-session", reg(a, 0));
    GRE("wts", "register-again-all-sessions", reg(a, 1));
    GRE("wts", "unregister", unreg(a));
    GRE("wts", "unregister-again", unreg(a));
    GRE("wts", "unregister-third", unreg(a));
    GRE("wts", "register-all-sessions", reg(c, 1));
    DestroyWindow(c);
    GRE("wts", "unregister-registered-then-destroyed", unreg(c));
    DestroyWindow(a);
    DestroyWindow(b);
}

// ------------------------------------------------------------ uia

/// A VARIANT's 24 bytes (VT_EMPTY when zero); passed by value, which Win64
/// passes as a pointer to the caller's copy.
typedef struct {
    unsigned short vt, r1, r2, r3;
    unsigned long long a, b;
} variant_;

static void uia(void) {
    HMODULE m = LoadLibraryW(L"uiautomationcore.dll");
    obs_yn("uia", "loaded", m != 0);
    typedef BOOL(WINAPI * listen_fn)(void);
    typedef HRESULT(WINAPI * host_fn)(HWND, void **);
    typedef HRESULT(WINAPI * event_fn)(void *, int);
    typedef HRESULT(WINAPI * prop_fn)(void *, int, variant_, variant_);
    typedef LRESULT(WINAPI * ret_fn)(HWND, WPARAM, LPARAM, void *);
    listen_fn listen = OPT(listen_fn, m, "UiaClientsAreListening");
    host_fn host = OPT(host_fn, m, "UiaHostProviderFromHwnd");
    event_fn ev = OPT(event_fn, m, "UiaRaiseAutomationEvent");
    prop_fn prop = OPT(prop_fn, m, "UiaRaiseAutomationPropertyChangedEvent");
    ret_fn ret = OPT(ret_fn, m, "UiaReturnRawElementProvider");
    HWND w = live_window(), dead = dead_window();
    if (listen)
        GRE("uia", "clients-listening", listen());
    if (host) {
        void *p = (void *)1;
        GREX("uia", "host-null-hwnd", (ULONG)host(0, &p));
        obs_yn("uia", "host-null-hwnd-out-null", p == 0);
        p = (void *)1;
        GREX("uia", "host-not-window", (ULONG)host((HWND)(ULONG_PTR)0x1234, &p));
        obs_yn("uia", "host-not-window-out-null", p == 0);
        p = (void *)1;
        GREX("uia", "host-destroyed", (ULONG)host(dead, &p));
        obs_yn("uia", "host-destroyed-out-null", p == 0);
        GREX("uia", "host-null-out", (ULONG)host(w, 0));
        p = (void *)1;
        GREX("uia", "host-window", (ULONG)host(w, &p));
        obs_s("uia", "host-window-out", p == 0 ? "null" : p == (void *)1 ? "untouched" : "object");
        if (p && p != (void *)1) {
            typedef ULONG(WINAPI * release_fn)(void *);
            GRE("uia", "host-window-release", ((release_fn)(*(void ***)p)[2])(p));
        }
    }
    if (ev) {
        GREX("uia", "raise-event-null-provider", (ULONG)ev(0, 20000));
        GREX("uia", "raise-event-null-provider-id-0", (ULONG)ev(0, 0));
    }
    if (prop) {
        variant_ e1, e2;
        zero(&e1, sizeof e1);
        zero(&e2, sizeof e2);
        GREX("uia", "raise-property-null-provider", (ULONG)prop(0, 30005, e1, e2));
        GREX("uia", "raise-property-null-provider-id-0", (ULONG)prop(0, 0, e1, e2));
    }
    if (ret)
        GREX("uia", "return-raw-null-provider", ret(w, 0, 0, 0));
    DestroyWindow(w);
}

// ------------------------------------------------------------ mitig

static const struct {
    const char *name;
    int policy;
    unsigned size;
} policies_[] = {
    {"dep", 0, 8},
    {"aslr", 1, 4},
    {"dynamic-code", 2, 4},
    {"strict-handle", 3, 4},
    {"system-call-disable", 4, 4},
    {"options-mask", 5, 16},
    {"extension-point", 6, 4},
    {"cfg", 7, 4},
    {"signature", 8, 4},
    {"font", 9, 4},
    {"image-load", 10, 4},
    {"system-call-filter", 11, 4},
    {"payload-restriction", 12, 4},
    {"child-process", 13, 4},
    {"side-channel", 14, 4},
    {"user-shadow-stack", 15, 4},
    {"redirection-trust", 16, 4},
    {"user-pointer-auth", 17, 4},
    {"sehop", 18, 4},
    {"policy-19", 19, 4},
};

static unsigned char mbuf_[64];

static void mitig(void) {
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll"), kb = GetModuleHandleW(L"kernelbase.dll");
    typedef BOOL(WINAPI * gpmp_fn)(HANDLE, int, void *, SIZE_T);
    obs_yn("mitig", "kernel32-exports", has_export(k32, "GetProcessMitigationPolicy"));
    obs_yn("mitig", "kernelbase-exports", has_export(kb, "GetProcessMitigationPolicy"));
    gpmp_fn f = (gpmp_fn)(void *)GetProcAddress(k32, "GetProcessMitigationPolicy");
    if (!f)
        f = OPT(gpmp_fn, kb, "GetProcessMitigationPolicy");
    if (!f)
        return;
    HANDLE self = GetCurrentProcess();
    char label[64];
    for (unsigned i = 0; i < sizeof policies_ / sizeof policies_[0]; i++) {
        unsigned sizes[3] = {policies_[i].size, policies_[i].size + 4, 2};
        const char *tag[3] = {"", "-plus4", "-short"};
        for (int s = 0; s < 3; s++) {
            unsigned k = 0;
            for (const char *t = policies_[i].name; *t; t++)
                label[k++] = *t;
            for (const char *t = tag[s]; *t; t++)
                label[k++] = *t;
            label[k] = 0;
            fill(mbuf_, sizeof mbuf_, 0xAA);
            GRE("mitig", label, f(self, policies_[i].policy, mbuf_, sizes[s]));
            head("mitig", label);
            out("bytes ");
            put_hexbytes(mbuf_, 16);
            out("\n");
        }
    }
    fill(mbuf_, sizeof mbuf_, 0xAA);
    GRE("mitig", "dep-null-buffer", f(self, 0, 0, 8));
    GRE("mitig", "aslr-null-buffer", f(self, 1, 0, 4));
    GRE("mitig", "aslr-null-process", f(0, 1, mbuf_, 4));
    GRE("mitig", "aslr-bad-handle", f((HANDLE)(ULONG_PTR)0x1234, 1, mbuf_, 4));
    GRE("mitig", "policy-20", f(self, 20, mbuf_, 4));
    GRE("mitig", "policy-100", f(self, 100, mbuf_, 4));
    GRE("mitig", "policy-minus-1", f(self, -1, mbuf_, 4));
}

void entry(void) {
    if (!fam("exports", exports))
        goto end;
    if (!fam("wts", wts))
        goto end;
    if (!fam("uia", uia))
        goto end;
    fam("mitig", mitig);
end:
    out("observe done 1\n");
    ExitProcess(0);
}
