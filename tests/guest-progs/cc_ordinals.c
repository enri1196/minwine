// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// Launcher for cc_ordinals_v6.exe (D434): it writes the child an external
// manifest that depends on Common-Controls 6.0, as Notepad++'s and
// SumatraPDF's do, runs it with this program's argument (the mode:
// `oracle`, the default, `selfcheck` or `taskdialog`), copies its output
// and exits with its exit code. The child imports TaskDialog,
// TaskDialogIndirect and LoadIconWithScaleDown by ordinal, which only
// comctl32 version 6 exports on Windows, so it needs the manifest to load.

#include "k32.h"

#define MANIFEST                                                                                                     \
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"                                             \
    "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n"                             \
    "<assemblyIdentity type=\"win32\" name=\"minwine.fixture.ccordinals\" version=\"1.0.0.0\" "                     \
    "processorArchitecture=\"amd64\"/>\r\n"                                                                          \
    "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" "   \
    "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"         \
    "</dependentAssembly></dependency>\r\n"                                                                          \
    "</assembly>\r\n"

static WCHAR self[MAX_PATH], child[MAX_PATH], manifest[MAX_PATH], cmd[MAX_PATH * 2];
static char buf[4096];

static WCHAR *put(WCHAR *d, const WCHAR *s) {
    while (*s)
        *d++ = *s++;
    *d = 0;
    return d;
}

static void fail(const char *what) {
    out("cc_ordinals: ");
    out(what);
    out(" failed, error ");
    dec(GetLastError());
    out("\n");
    ExitProcess(100);
}

/// The first argument of this program's command line, or `oracle`.
static const WCHAR *mode(void) {
    const WCHAR *c = GetCommandLineW();
    if (*c == L'"') {
        c++;
        while (*c && *c != L'"')
            c++;
        if (*c)
            c++;
    } else {
        while (*c && *c != L' ')
            c++;
    }
    while (*c == L' ')
        c++;
    return *c ? c : L"oracle";
}

void entry(void) {
    DWORD n = GetModuleFileNameW(0, self, MAX_PATH);
    while (n && self[n - 1] != L'\\')
        n--;
    self[n] = 0;
    put(put(child, self), L"cc_ordinals_v6.exe");
    put(put(manifest, child), L".manifest");
    HANDLE f = CreateFileW(manifest, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        fail("writing the manifest");
    DWORD w;
    WriteFile(f, MANIFEST, sizeof MANIFEST - 1, &w, 0);
    CloseHandle(f);

    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd, wr;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        fail("CreatePipe");
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    put(put(put(put(cmd, L"\""), child), L"\" "), mode());
    STARTUPINFOW si;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(child, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi))
        fail("CreateProcessW");
    CloseHandle(wr);
    for (;;) {
        DWORD got = 0;
        if (!ReadFile(rd, buf, sizeof buf, &got, 0) || !got)
            break;
        out_n(buf, got);
    }
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 1;
    GetExitCodeProcess(pi.hProcess, &code);
    ExitProcess(code);
}
