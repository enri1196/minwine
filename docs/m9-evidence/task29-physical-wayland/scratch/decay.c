// Scratch (not part of minwine): R1 one request for 6 s; R2 re-sent every
// 100 ms with values alternating by 1, so each reaches the driver.
#include <SDL3/SDL.h>
#include <stdio.h>
static SDL_Gamepad *ds;
static void pump_for(Uint64 ms) {
    Uint64 end = SDL_GetTicks() + ms;
    while (SDL_GetTicks() < end) {
        SDL_Event e;
        while (SDL_PollEvent(&e))
            if (e.type == SDL_EVENT_GAMEPAD_ADDED) {
                SDL_Gamepad *g = SDL_OpenGamepad(e.gdevice.which);
                if (g && SDL_GetGamepadVendor(g) == 0x054c) ds = g;
            }
        SDL_Delay(4);
    }
}
int main(void) {
    SDL_Init(SDL_INIT_GAMEPAD);
    pump_for(500);
    if (!ds) { printf("no dualsense\n"); return 1; }
    SDL_Delay(2000);
    printf("R1: one request, 6 s\n"); fflush(stdout);
    SDL_RumbleGamepad(ds, 0xFFFF, 0, 0xFFFF); pump_for(6000); SDL_RumbleGamepad(ds, 0, 0, 0); pump_for(3000);
    printf("R2: re-sent every 100 ms, 6 s\n"); fflush(stdout);
    for (int i = 0; i < 60; i++) { SDL_RumbleGamepad(ds, i & 1 ? 0xFFFE : 0xFFFF, 0, 0xFFFF); pump_for(100); }
    SDL_RumbleGamepad(ds, 0, 0, 0); pump_for(300);
    printf("done\n");
    return 0;
}
