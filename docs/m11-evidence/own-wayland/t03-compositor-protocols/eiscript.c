// eiscript <socket> : reads "move dx dy | abs x y | key code 0/1 | button code 0/1 | sleep ms"
#include <libei.h>
#include <linux/input-event-codes.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
int main(int c, char **v) {
    struct ei *ei = ei_new_sender(0); ei_configure_name(ei, "script");
    if (ei_setup_backend_socket(ei, v[1])) return puts("no connection"), 1;
    struct ei_device *d[4] = {0}; struct ei_event *e; char line[99]; int idle = 0;
    enum { P, A, B, K }; enum ei_device_capability caps[] = {EI_DEVICE_CAP_POINTER, EI_DEVICE_CAP_POINTER_ABSOLUTE, EI_DEVICE_CAP_BUTTON, EI_DEVICE_CAP_KEYBOARD};
    while (idle < 10) {
        struct pollfd p = {ei_get_fd(ei), POLLIN, 0}; if (!poll(&p, 1, 100)) idle++;
        ei_dispatch(ei);
        while ((e = ei_get_event(ei))) {
            int t = ei_event_get_type(e);
            if (t == EI_EVENT_SEAT_ADDED) ei_seat_bind_capabilities(ei_event_get_seat(e), caps[0], caps[1], caps[2], caps[3], EI_DEVICE_CAP_SCROLL, NULL);
            if (t == EI_EVENT_DEVICE_RESUMED) { struct ei_device *x = ei_device_ref(ei_event_get_device(e)); ei_device_start_emulating(x, 1); printf("device %s:", ei_device_get_name(x)); for (int i = 0; i < 4; i++) if (ei_device_has_capability(x, caps[i])) { printf(" %d", i); if (!d[i]) d[i] = x; } puts(""); }
            if (t == EI_EVENT_DISCONNECT) return puts("disconnected"), 1;
            ei_event_unref(e);
        }
    }
    fflush(stdout);
    while (fgets(line, 99, stdin)) {
        char w[20]; double a = 0, b = 0; sscanf(line, "%19s %lf %lf", w, &a, &b); struct ei_device *x = 0;
        if (!strcmp(w, "sleep")) usleep(a * 1000);
        else if (!strcmp(w, "move") && d[P]) ei_device_pointer_motion(x = d[P], a, b);
        else if (!strcmp(w, "abs") && d[A]) ei_device_pointer_motion_absolute(x = d[A], a, b);
        else if (!strcmp(w, "key") && d[K]) ei_device_keyboard_key(x = d[K], a, b);
        else if (!strcmp(w, "button") && d[B]) ei_device_button_button(x = d[B], a, b);
        else printf("no device for %s", line);
        if (x) ei_device_frame(x, ei_now(ei));
        ei_dispatch(ei); while ((e = ei_get_event(ei))) ei_event_unref(e);
        usleep(60000);
    }
    return 0;
}
