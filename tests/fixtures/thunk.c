// The fail-closed thunk fixture of crates/cli/tests/run.rs (D54, D55). It
// imports user32.dll!MessageBoxA (a known DLL minwine does not provide, so
// a synthesized module) and ntdll.dll!MinwineNoSuchExport (missing from a
// DLL that exists). Both bind to thunks and the program starts; calling
// MessageBoxA ends it with STATUS_NOT_IMPLEMENTED.

__declspec(dllimport) int __stdcall MessageBoxA(void *owner, const char *text, const char *caption, unsigned type);
__declspec(dllimport) int __stdcall MinwineNoSuchExport(void);

int (*volatile keep)(void) = MinwineNoSuchExport;

int entry(void) {
    MessageBoxA(0, "minwine", "fixture", 0);
    return 7; // not reached
}
