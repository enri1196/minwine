// arch: x86
// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: two processes that create one named object at once (D1257),
// `m11_name_race` built for x86.

#include "m11_name_race.c"
