// arch: x86
// level: crt
// link: user32
//
// M11 WoW64: SendInput, keybd_event and mouse_event (D1208),
// `m11_sendinput` built for x86: INPUT is 28 bytes there, and the low-level
// hooks' structures have their 32-bit layouts.
#include "m11_sendinput.c"
