// The events of m11_typed_unload_server.c and of the program that made them.
#ifndef M11_TYPED_UNLOAD_SERVER_H
#define M11_TYPED_UNLOAD_SERVER_H
enum { IN_CREATE, CAN_COUNT, IS_MADE, SERVER_EVENTS };
static HANDLE server_event(int which) {
    WCHAR name[60];
    swprintf(name, 60, L"minwine unload server %lu %d", GetCurrentProcessId(), which);
    return CreateEventW(NULL, TRUE, FALSE, name);
}
static void server_set(int which) {
    HANDLE e = server_event(which);
    SetEvent(e), CloseHandle(e);
}
/// In vain after some seconds: what a test waits for may never come.
static __attribute__((unused)) int server_wait(int which) {
    HANDLE e = server_event(which);
    const DWORD r = WaitForSingleObject(e, 4000);
    return CloseHandle(e), r == WAIT_OBJECT_0;
}
#endif
