// Scratch check (not part of minwine): does SDL 3.4.20 alone hold a
// DualSense rumble? Pumps events every 4 ms, like minwine's main loop.
#include <SDL3/SDL.h>
#include <stdio.h>
static void pump_for(Uint64 ms) {
    Uint64 end = SDL_GetTicks() + ms;
    while (SDL_GetTicks() < end) { SDL_Event e; while (SDL_PollEvent(&e)) {} SDL_Delay(4); }
}
int main(void) {
    SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, "1");
    if (!SDL_Init(SDL_INIT_GAMEPAD)) { printf("init: %s\n", SDL_GetError()); return 1; }
    pump_for(500);
    int n = 0; SDL_JoystickID *ids = SDL_GetGamepads(&n);
    SDL_Gamepad *ds = NULL, *sc = NULL;
    for (int i = 0; i < n; i++) {
        SDL_Gamepad *g = SDL_OpenGamepad(ids[i]);
        printf("pad %d: %s vendor %04x product %04x\n", i, SDL_GetGamepadName(g), SDL_GetGamepadVendor(g), SDL_GetGamepadProduct(g));
        if (SDL_GetGamepadVendor(g) == 0x054c) ds = g; else sc = g;
    }
    SDL_free(ids);
    fflush(stdout);
    if (ds) {
        printf("T1: DualSense, left motor, 0xFFFF ms, held 5 s\n"); fflush(stdout);
        SDL_RumbleGamepad(ds, 0xFFFF, 0, 0xFFFF); pump_for(5000); SDL_RumbleGamepad(ds, 0, 0, 0); pump_for(2000);
        printf("T2: DualSense, left motor, re-sent every 100 ms, 5 s\n"); fflush(stdout);
        for (int i = 0; i < 50; i++) { SDL_RumbleGamepad(ds, i & 1 ? 0xFFFE : 0xFFFF, 0, 1000); pump_for(100); }
        SDL_RumbleGamepad(ds, 0, 0, 0); pump_for(2000);
    }
    if (sc) {
        printf("T3: Steam Controller, left motor, 0xFFFF ms, held 5 s\n"); fflush(stdout);
        SDL_RumbleGamepad(sc, 0xFFFF, 0, 0xFFFF); pump_for(5000); SDL_RumbleGamepad(sc, 0, 0, 0); pump_for(1000);
    }
    printf("done\n");
    SDL_Quit();
    return 0;
}
