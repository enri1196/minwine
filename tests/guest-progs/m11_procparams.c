// level: crt
//
// M11 (D986): process parameter blocks. RtlCreateProcessParametersEx,
// RtlCreateProcessParameters, RtlNormalizeProcessParams,
// RtlDeNormalizeProcessParams and RtlDestroyProcessParameters, which the
// PS PC SDK packer (God of War Ragnarok's helpers) finds by walking ntdll's
// exports. Each check line names a rule and ends in ok or FAIL; the exit
// code counts the failures. No native run has observed these functions yet:
// the rules are D986's inferred ones (phnt's prototypes, ReactOS read for
// behaviour), so the case is self-checking.
//
//   ex.*      RtlCreateProcessParametersEx with RTL_USER_PROC_PARAMS_NORMALIZED:
//             the strings given, and the defaults for NULL (CommandLine the
//             image path, CurrentDirectory and Environment the process's,
//             the title empty)
//   plain.*   RtlCreateProcessParameters: the block with offsets
//   norm.*    normalizing and denormalizing, both ways and twice
//   destroy   RtlDestroyProcessParameters
//   info.*    what minwine does where D986 infers: printed as yes/no, not
//             checked, so a native run of this program (the probe D986
//             proposes) shows Windows' answer beside them
//
// Observation only: statuses and comparisons, never an address.
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

// RTL_USER_PROCESS_PARAMETERS (x64), the members used here, at phnt's
// offsets.
typedef struct {
    ULONG MaximumLength;              // 0x00
    ULONG Length;                     // 0x04
    ULONG Flags;                      // 0x08
    ULONG DebugFlags;                 // 0x0C
    HANDLE ConsoleHandle;             // 0x10
    ULONG ConsoleFlags;               // 0x18
    HANDLE StandardInput;             // 0x20
    HANDLE StandardOutput;            // 0x28
    HANDLE StandardError;             // 0x30
    UNICODE_STRING CurrentDirectory;  // 0x38
    HANDLE CurrentDirectoryHandle;    // 0x48
    UNICODE_STRING DllPath;           // 0x50
    UNICODE_STRING ImagePathName;     // 0x60
    UNICODE_STRING CommandLine;       // 0x70
    WCHAR *Environment;               // 0x80
    ULONG Startup[9];                 // 0x88
    ULONG Pad;                        // 0xAC
    UNICODE_STRING WindowTitle;       // 0xB0
    UNICODE_STRING DesktopInfo;       // 0xC0
    UNICODE_STRING ShellInfo;         // 0xD0
    UNICODE_STRING RuntimeData;       // 0xE0
    BYTE CurrentDirectories[0x300];   // 0xF0
    ULONG_PTR EnvironmentSize;        // 0x3F0
} Params;

typedef NTSTATUS(NTAPI *CreateExFn)(Params **, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *,
                                    UNICODE_STRING *, void *, UNICODE_STRING *, UNICODE_STRING *,
                                    UNICODE_STRING *, UNICODE_STRING *, ULONG);
typedef NTSTATUS(NTAPI *CreateFn)(Params **, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *,
                                  UNICODE_STRING *, void *, UNICODE_STRING *, UNICODE_STRING *,
                                  UNICODE_STRING *, UNICODE_STRING *);
typedef NTSTATUS(NTAPI *DestroyFn)(Params *);
typedef Params *(NTAPI *ConvertFn)(Params *);

static int failures;

static void check(const char *name, int good) {
    printf("%s: %s\n", name, good ? "ok" : "FAIL");
    if (!good)
        failures++;
}

static void info(const char *name, int yes) {
    printf("info.%s: %s\n", name, yes ? "yes" : "no");
}

static void us(UNICODE_STRING *s, const wchar_t *text) {
    s->Buffer = (PWSTR)text;
    s->Length = (USHORT)(wcslen(text) * 2);
    s->MaximumLength = s->Length + 2;
}

// The string at `s`, with buffers as addresses (`base` 0) or offsets from
// the block at `base`, equals `want`'s.
static int same(const Params *base, const UNICODE_STRING *s, const UNICODE_STRING *want) {
    const BYTE *buf = (const BYTE *)s->Buffer;
    if (base)
        buf = (const BYTE *)base + (ULONG_PTR)s->Buffer;
    return s->Length == want->Length && (s->Length == 0 || !memcmp(buf, want->Buffer, s->Length));
}

static size_t env_bytes(const WCHAR *env) {
    const WCHAR *p = env;
    while (*p)
        p += wcslen(p) + 1;
    return (size_t)(p + 1 - env) * 2;
}

static const Params *own(void) {
    return (const Params *)NtCurrentTeb()->ProcessEnvironmentBlock->ProcessParameters;
}

int main(void) {
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    CreateExFn CreateEx = (CreateExFn)GetProcAddress(ntdll, "RtlCreateProcessParametersEx");
    CreateFn Create = (CreateFn)GetProcAddress(ntdll, "RtlCreateProcessParameters");
    DestroyFn Destroy = (DestroyFn)GetProcAddress(ntdll, "RtlDestroyProcessParameters");
    ConvertFn Normalize = (ConvertFn)GetProcAddress(ntdll, "RtlNormalizeProcessParams");
    ConvertFn DeNormalize = (ConvertFn)GetProcAddress(ntdll, "RtlDeNormalizeProcessParams");
    check("exports", CreateEx && Create && Destroy && Normalize && DeNormalize);
    if (!(CreateEx && Create && Destroy && Normalize && DeNormalize))
        return failures;

    UNICODE_STRING image, cmd, dir, title;
    us(&image, L"\\??\\C:\\ProgramData\\probe\\runtime.dll");
    us(&cmd, L"probe.exe --flag");
    us(&dir, L"C:\\Windows");
    us(&title, L"probe title");
    // Two strings and the empty one that ends the block (the literal's own
    // NUL after it is not part of the block).
    static const WCHAR env[] = L"A=1\0BB=22\0";
    const size_t env_size = env_bytes(env);

    // Every string given.
    Params *p = NULL;
    NTSTATUS s = CreateEx(&p, &image, NULL, &dir, &cmd, (void *)env, &title, NULL, NULL, NULL, 1);
    check("ex.status", s == 0 && p != NULL);
    if (s != 0 || !p)
        return failures;
    check("ex.flags-normalized", (p->Flags & 1) != 0);
    check("ex.length", p->Length >= sizeof(Params) && p->Length <= p->MaximumLength);
    check("ex.image", same(NULL, &p->ImagePathName, &image));
    check("ex.command-line", same(NULL, &p->CommandLine, &cmd));
    check("ex.title", same(NULL, &p->WindowTitle, &title));
    check("ex.desktop-empty", p->DesktopInfo.Length == 0);
    check("ex.shell-empty", p->ShellInfo.Length == 0);
    check("ex.runtime-data-empty", p->RuntimeData.Length == 0);
    check("ex.current-directory-prefix",
          p->CurrentDirectory.Length >= dir.Length && !memcmp(p->CurrentDirectory.Buffer, dir.Buffer, dir.Length));
    check("ex.environment", p->Environment && env_bytes(p->Environment) == env_size &&
                                !memcmp(p->Environment, env, env_size));
    check("ex.image-terminated", p->ImagePathName.Buffer[p->ImagePathName.Length / 2] == 0);
    info("ex.current-directory-backslash-added",
         p->CurrentDirectory.Length == dir.Length + 2 && p->CurrentDirectory.Buffer[dir.Length / 2] == L'\\');
    info("ex.current-directory-max-path", p->CurrentDirectory.MaximumLength == MAX_PATH * 2);
    info("ex.environment-copied", p->Environment != env);
    info("ex.environment-in-block", (BYTE *)p->Environment >= (BYTE *)p &&
                                        (BYTE *)p->Environment < (BYTE *)p + p->Length + env_size + 8);
    info("ex.environment-size-set", p->EnvironmentSize == env_size);
    info("ex.length-equals-maximum", p->Length == p->MaximumLength);
    info("ex.strings-after-structure", (BYTE *)p->ImagePathName.Buffer > (BYTE *)p &&
                                           (BYTE *)p->ImagePathName.Buffer < (BYTE *)p + p->Length);
    MEMORY_BASIC_INFORMATION mbi;
    info("ex.own-page-allocation", VirtualQuery(p, &mbi, sizeof mbi) == sizeof mbi && mbi.AllocationBase == p);
    info("ex.console-handle-inherited", p->ConsoleHandle == own()->ConsoleHandle);
    check("destroy", Destroy(p) == 0);

    // The defaults.
    p = NULL;
    s = CreateEx(&p, &image, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 1);
    check("ex.defaults.status", s == 0 && p != NULL);
    if (s != 0 || !p)
        return failures;
    check("ex.defaults.command-line-is-image", same(NULL, &p->CommandLine, &image));
    check("ex.defaults.current-directory-is-own", same(NULL, &p->CurrentDirectory, &own()->CurrentDirectory));
    check("ex.defaults.dll-path-is-own", same(NULL, &p->DllPath, &own()->DllPath));
    size_t own_env = env_bytes(own()->Environment);
    check("ex.defaults.environment-is-own", p->Environment && env_bytes(p->Environment) == own_env &&
                                                !memcmp(p->Environment, own()->Environment, own_env));
    check("ex.defaults.title-empty", p->WindowTitle.Length == 0);
    check("destroy.defaults", Destroy(p) == 0);

    // Without the flag, and RtlCreateProcessParameters: offsets.
    p = NULL;
    s = CreateEx(&p, &image, NULL, &dir, &cmd, (void *)env, NULL, NULL, NULL, NULL, 0);
    check("ex.offsets.status", s == 0 && p != NULL);
    if (s != 0 || !p)
        return failures;
    check("ex.offsets.flag-clear", (p->Flags & 1) == 0);
    check("ex.offsets.image", (ULONG_PTR)p->ImagePathName.Buffer < p->Length && same(p, &p->ImagePathName, &image));
    check("norm.returns-block", Normalize(p) == p);
    check("norm.flag-set", (p->Flags & 1) != 0);
    check("norm.image", same(NULL, &p->ImagePathName, &image));
    check("norm.command-line", same(NULL, &p->CommandLine, &cmd));
    Normalize(p);
    check("norm.twice-unchanged", same(NULL, &p->ImagePathName, &image));
    check("denorm.returns-block", DeNormalize(p) == p);
    check("denorm.flag-clear", (p->Flags & 1) == 0);
    check("denorm.image", same(p, &p->ImagePathName, &image));
    DeNormalize(p);
    check("denorm.twice-unchanged", same(p, &p->ImagePathName, &image));
    check("norm.null", Normalize(NULL) == NULL && DeNormalize(NULL) == NULL);
    check("destroy.offsets", Destroy(p) == 0);

    p = NULL;
    s = Create(&p, &image, NULL, NULL, &cmd, NULL, NULL, NULL, NULL, NULL);
    check("plain.status", s == 0 && p != NULL);
    if (s != 0 || !p)
        return failures;
    check("plain.flag-clear", (p->Flags & 1) == 0);
    check("plain.command-line", same(p, &p->CommandLine, &cmd));
    check("destroy.plain", Destroy(p) == 0);

    printf("failures: %d\n", failures);
    return failures;
}
