#define _GNU_SOURCE
#include "xdg.h"
#include <string.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <unistd.h>
static struct wl_compositor *co; static struct wl_shm *sh; static struct xdg_wm_base *wm;
static void g(void *d, struct wl_registry *r, uint32_t n, const char *i, uint32_t v) {
  if (!strcmp(i, "wl_compositor")) co = wl_registry_bind(r, n, &wl_compositor_interface, 4);
  if (!strcmp(i, "wl_shm")) sh = wl_registry_bind(r, n, &wl_shm_interface, 1);
  if (!strcmp(i, "xdg_wm_base")) wm = wl_registry_bind(r, n, &xdg_wm_base_interface, 1); }
static void gr(void *d, struct wl_registry *r, uint32_t n) {}
static void cf(void *d, struct xdg_surface *s, uint32_t n) { xdg_surface_ack_configure(s, n); }
static void tc(void *d, struct xdg_toplevel *t, int w, int h, struct wl_array *a) {} static void tx(void *d, struct xdg_toplevel *t) {}
int main(int c, char **v) {
  struct wl_display *d = wl_display_connect(0); struct wl_registry *r = wl_display_get_registry(d);
  static const struct wl_registry_listener rl = {g, gr}; wl_registry_add_listener(r, &rl, 0); wl_display_roundtrip(d);
  struct wl_surface *s = wl_compositor_create_surface(co); struct xdg_surface *x = xdg_wm_base_get_xdg_surface(wm, s);
  static const struct xdg_surface_listener xl = {cf}; xdg_surface_add_listener(x, &xl, 0);
  struct xdg_toplevel *t = xdg_surface_get_toplevel(x); static const struct xdg_toplevel_listener tl = {tc, tx}; xdg_toplevel_add_listener(t, &tl, 0);
  wl_surface_commit(s); wl_display_roundtrip(d);
  int n = 640 * 480 * 4, f = memfd_create("b", 0); ftruncate(f, n); unsigned *p = mmap(0, n, 3, MAP_SHARED, f, 0);
  for (int i = 0; i < n / 4; i++) p[i] = strtoul(v[1], 0, 16);
  struct wl_shm_pool *po = wl_shm_create_pool(sh, f, n); struct wl_buffer *b = 0;
  static const unsigned col[] = {0xff0000, 0x00ff00, 0x0000ff};
  for (int k = 0;; k++) { for (int i = 0; i < n / 4; i++) p[i] = col[k / 20 % 3];
    if (!b || v[1][0] == 'n') { if (b) wl_buffer_destroy(b); b = wl_shm_pool_create_buffer(po, 0, 640, 480, 2560, WL_SHM_FORMAT_XRGB8888); }
    wl_surface_attach(s, b, 0, 0); wl_surface_damage(s, 0, 0, 640, 480); wl_surface_commit(s); wl_display_roundtrip(d); usleep(50000); } }
