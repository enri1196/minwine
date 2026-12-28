// level: crt
//
// M11, D1305: what a program gives to Windows Error Reporting, its recovery
// callback, and the callbacks for bad and for secured memory. The limits and
// codes are Learn's, werapi.h's and native run 52106714478's (D1416). That run
// ended at WerRegisterAppLocalDump(NULL), so the lines after it are still by
// inference (D1305), but for the 512 entries, which its probe asked about.
#include "m11_b_p07.h"

// werapi.h's; by name, as an import library may lack some.
#define NOT_FOUND ((HRESULT)0x80070490)
#define FULL ((HRESULT)0x8007007A)
#define INVALID_STATE ((HRESULT)0x8007139F)

static DWORD CALLBACK recover(void *p) {
    (void)p;
    return 0;
}
static DWORD CALLBACK recover_too(void *p) {
    (void)p;
    return 1;
}

static void recovery(void) {
    APPLICATION_RECOVERY_CALLBACK f = NULL;
    void *with = NULL;
    DWORD ping = 0, flags = 9;
    BOOL cancelled = 7;
    HANDLE me = GetCurrentProcess();
    // Learn has S_FALSE here.
    SAME(GetApplicationRecoveryCallback(me, &f, &with, &ping, &flags), NOT_FOUND);
    SAME(RegisterApplicationRecoveryCallback(recover, &ping, 0, 0), S_OK);
    SAME(GetApplicationRecoveryCallback(me, &f, &with, &ping, &flags), S_OK);
    check("recovery: the callback and its parameter", f == recover && with == &ping);
    // In milliseconds, where Learn has 100-nanosecond units.
    SAME(ping, RECOVERY_DEFAULT_PING_INTERVAL);
    SAME(flags, 0);
    SAME(RegisterApplicationRecoveryCallback(recover_too, NULL, RECOVERY_MAX_PING_INTERVAL, 0), S_OK);
    SAME(RegisterApplicationRecoveryCallback(recover, NULL, RECOVERY_MAX_PING_INTERVAL + 1, 0), E_INVALIDARG);
    SAME(GetApplicationRecoveryCallback(me, &f, &with, &ping, &flags), S_OK);
    check("recovery: the second replaces the first", f == recover_too && !with && ping == RECOVERY_MAX_PING_INTERVAL);
    SAME(GetApplicationRecoveryCallback(me, NULL, &with, &ping, &flags), E_INVALIDARG);
    // Only within the callback.
    SAME(ApplicationRecoveryInProgress(&cancelled), E_FAIL);
    SAME(ApplicationRecoveryInProgress(NULL), E_INVALIDARG);
    SAME(UnregisterApplicationRecoveryCallback(), S_OK);
    SAME(GetApplicationRecoveryCallback(me, &f, &with, &ping, &flags), S_OK);
    observe("the callback that was taken back", f != NULL);
    SAME(UnregisterApplicationRecoveryCallback(), S_OK);
}

// The command line for a restart: the run's probe asked for this.
static void restart(void) {
    static wchar_t line[1025], got[1025];
    DWORD size = 7, flags = 9;
    HANDLE me = GetCurrentProcess();
    SAME(GetApplicationRestartSettings(me, NULL, &size, &flags), NOT_FOUND);
    // As it was (native run 52289337856).
    SAME(size, 7);
    wmemset(line, L'l', 1024);
    SAME(RegisterApplicationRestart(line, 0), E_INVALIDARG);
    line[1023] = 0;
    SAME(RegisterApplicationRestart(line, 0), S_OK);
    size = 1025;
    SAME(GetApplicationRestartSettings(me, got, &size, &flags), S_OK);
    check("restart: the longest line", size == 1024 && !wcscmp(got, line));
    SAME(RegisterApplicationRestart(L"again", 0x80), S_OK);
    for (DWORD room = 0; room < 6; room++) {
        size = room, flags = 9, got[0] = L'?';
        SAME(GetApplicationRestartSettings(me, got, &size, &flags), HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER));
        check("restart: a short buffer", size == 6 && flags == 0x80 && !got[0]);
    }
    size = 0;
    SAME(GetApplicationRestartSettings(me, NULL, &size, &flags), S_OK);
    SAME(size, 6);
    SAME(GetApplicationRestartSettings(NULL, got, &size, &flags), E_INVALIDARG);
    SAME(UnregisterApplicationRestart(), S_OK);
    SAME(UnregisterApplicationRestart(), S_OK);
}

static void report(void) {
    static BYTE block[600];
    wchar_t name[8], key[70], value[140];
    PROC(HRESULT(WINAPI *)(void *, DWORD), WerRegisterMemoryBlock);
    PROC(HRESULT(WINAPI *)(void *), WerUnregisterMemoryBlock);
    PROC(HRESULT(WINAPI *)(const void *, DWORD), WerRegisterExcludedMemoryBlock);
    PROC(HRESULT(WINAPI *)(const void *), WerUnregisterExcludedMemoryBlock);
    PROC(HRESULT(WINAPI *)(PCWSTR, int, DWORD), WerRegisterFile);
    PROC(HRESULT(WINAPI *)(PCWSTR), WerUnregisterFile);
    PROC(HRESULT(WINAPI *)(PCWSTR, PCWSTR), WerRegisterCustomMetadata);
    PROC(HRESULT(WINAPI *)(PCWSTR), WerUnregisterCustomMetadata);
    PROC(HRESULT(WINAPI *)(DWORD, DWORD), WerRegisterAdditionalProcess);
    PROC(HRESULT(WINAPI *)(DWORD), WerUnregisterAdditionalProcess);
    PROC(HRESULT(WINAPI *)(PCWSTR), WerRegisterAppLocalDump);
    PROC(HRESULT(WINAPI *)(void), WerUnregisterAppLocalDump);

    SAME(p_WerRegisterMemoryBlock(block, 1), S_OK);
    SAME(p_WerUnregisterMemoryBlock(block), S_OK);
    SAME(p_WerUnregisterMemoryBlock(block), NOT_FOUND);
    SAME(p_WerRegisterMemoryBlock(block, 65537), E_INVALIDARG);
    SAME(p_WerRegisterMemoryBlock(block, 0), E_INVALIDARG);
    SAME(p_WerRegisterMemoryBlock(NULL, 1), E_INVALIDARG);
    SAME(p_WerRegisterMemoryBlock(block, 1), S_OK);
    SAME(p_WerRegisterMemoryBlock(block, 1), S_OK);
    SAME(p_WerUnregisterMemoryBlock(block), S_OK);
    SAME(p_WerUnregisterMemoryBlock(block), NOT_FOUND);

    SAME(p_WerRegisterExcludedMemoryBlock(block, sizeof block), S_OK);
    SAME(p_WerUnregisterExcludedMemoryBlock(block), S_OK);
    SAME(p_WerRegisterExcludedMemoryBlock(NULL, 1), E_INVALIDARG);
    SAME(p_WerRegisterExcludedMemoryBlock(block, 0), E_INVALIDARG);
    SAME(p_WerUnregisterExcludedMemoryBlock(block), NOT_FOUND);

    // Before the program has registered any.
    SAME(p_WerUnregisterFile(L"C:\\p07\\a.log"), E_FAIL);
    SAME(p_WerRegisterFile(L"C:\\p07\\a.log", 2, 2), S_OK);
    SAME(p_WerUnregisterFile(L"C:\\p07\\a.log"), S_OK);
    SAME(p_WerUnregisterFile(L"C:\\p07\\a.log"), NOT_FOUND);
    SAME(p_WerRegisterFile(L"C:\\p07\\a.log", 3, 0), E_INVALIDARG);
    SAME(p_WerRegisterFile(L"C:\\p07\\a.log", 0, 0), E_INVALIDARG);
    SAME(p_WerRegisterFile(L"C:\\p07\\a.log", 2, 4), E_INVALIDARG);
    SAME(p_WerRegisterFile(NULL, 2, 0), E_INVALIDARG);
    static wchar_t deep[MAX_PATH + 1] = L"C:\\";
    wmemset(deep + 3, L'p', MAX_PATH - 3);
    SAME(p_WerRegisterFile(deep, 2, 0), HRESULT_FROM_WIN32(ERROR_FILENAME_EXCED_RANGE));
    SAME(p_WerUnregisterFile(deep), NOT_FOUND);
    deep[MAX_PATH - 1] = 0;
    SAME(p_WerRegisterFile(deep, 2, 0), S_OK);
    SAME(p_WerUnregisterFile(deep), S_OK);

    SAME(p_WerRegisterCustomMetadata(L"Build", L"1.2 beta"), S_OK);
    SAME(p_WerUnregisterCustomMetadata(L"Build"), S_OK);
    SAME(p_WerUnregisterCustomMetadata(L"Build"), NOT_FOUND);
    SAME(p_WerRegisterCustomMetadata(NULL, L"x"), E_INVALIDARG);
    SAME(p_WerRegisterCustomMetadata(L"Build", NULL), E_INVALIDARG);
    SAME(p_WerRegisterCustomMetadata(L"1 Build", L"x"), E_INVALIDARG);
    SAME(p_WerRegisterCustomMetadata(L"Build", L"caf\u00E9"), E_INVALIDARG);
    wmemset(key, L'k', 70);
    wmemset(value, L'v', 140);
    // 64 characters and 128, werapi.h's limits, are too many; which of the two
    // is refused, and that one less is taken, is inferred.
    key[64] = value[128] = 0;
    SAME(p_WerRegisterCustomMetadata(key, value), E_INVALIDARG);
    SAME(p_WerUnregisterCustomMetadata(key), NOT_FOUND);
    key[63] = value[127] = 0;
    SAME(p_WerRegisterCustomMetadata(key, value), S_OK);
    SAME(p_WerUnregisterCustomMetadata(key), S_OK);
    // At most WER_MAX_REGISTERED_METADATA.
    int kept = 0;
    for (int i = 0; i < 8; i++) {
        swprintf(name, 8, L"k%d", i);
        kept += p_WerRegisterCustomMetadata(name, L"x") == S_OK;
    }
    SAME(kept, 8);
    SAME(p_WerRegisterCustomMetadata(L"k8", L"x"), FULL);
    for (int i = 0; i < 8; i++) {
        swprintf(name, 8, L"k%d", i);
        p_WerUnregisterCustomMetadata(name);
    }

    DWORD me = GetCurrentProcessId();
    SAME(p_WerRegisterAdditionalProcess(0, 0), E_INVALIDARG);
    SAME(p_WerRegisterAdditionalProcess(me, GetCurrentThreadId()), S_OK);
    SAME(p_WerUnregisterAdditionalProcess(me), S_OK);
    SAME(p_WerUnregisterAdditionalProcess(me), NOT_FOUND);

    // Windows raises an exception for NULL.
    key[63] = L'k', key[64] = 0;
    SAME(p_WerRegisterAppLocalDump(key), E_INVALIDARG); // 65 with the NUL
    observe("a dump of a program without a package", (DWORD)p_WerRegisterAppLocalDump(L"dumps"));
    observe("no dump to cancel", (DWORD)p_WerUnregisterAppLocalDump());

    // At most WER_MAX_REGISTERED_ENTRIES of all together.
    for (kept = 0; kept < 600 && p_WerRegisterMemoryBlock(block + kept, 1) == S_OK;) kept++;
    SAME(kept, 512);
    SAME(p_WerRegisterMemoryBlock(block + kept, 1), FULL);
    SAME(p_WerRegisterFile(L"C:\\p07\\a.log", 2, 0), FULL);
    int gone = 0;
    for (int i = 0; i < kept; i++) gone += p_WerUnregisterMemoryBlock(block + i) == S_OK;
    SAME(gone, kept);
}

static int asked;
static BOOLEAN CALLBACK secured(PVOID at, SIZE_T size) {
    (void)at, (void)size;
    asked++;
    return FALSE;
}
static void WINAPI bad_page(void) {}

static void callbacks(void) {
    DOES(AddSecureMemoryCacheCallback(secured));
    BOOLEAN(NTAPI * flush)(PVOID, SIZE_T) = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlFlushSecureMemoryCache");
    int local;
    flush(&local, sizeof local);
    SAME(asked, 1);
    DOES(RemoveSecureMemoryCacheCallback(secured));
    flush(&local, sizeof local);
    SAME(asked, 1);
    SetLastError(0);
    check("a callback that is not there cannot be removed", !RemoveSecureMemoryCacheCallback(secured));
    observe("its error", GetLastError());

    PROC(PVOID(WINAPI *)(void(WINAPI *)(void)), RegisterBadMemoryNotification);
    PROC(BOOL(WINAPI *)(PVOID), UnregisterBadMemoryNotification);
    PVOID h = p_RegisterBadMemoryNotification(bad_page);
    check("bad memory: a handle", h != NULL);
    DOES(p_UnregisterBadMemoryNotification(h));
    SetLastError(0);
    check("bad memory: no handle", !p_UnregisterBadMemoryNotification(NULL));
    observe("its error", GetLastError());

    PROC(FARPROC(WINAPI *)(LPCSTR, LPCSTR), DelayLoadFailureHook);
    observe("a hook for a DLL that is not Windows'", p_DelayLoadFailureHook("p07-none.dll", "Nothing") != NULL);
}

int main(void) {
    guard();
    recovery();
    restart();
    report();
    callbacks();
    return leave();
}
