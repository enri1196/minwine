// Test aid: stands in for /dev/udmabuf (absent in this container) with the
// memfd itself, which the processor can map just as well.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <linux/udmabuf.h>
#include <linux/dma-buf.h>
static int fake = -1;
static int op(const char *name, const char *p, int f, int m) {
    if (!strcmp(p, "/dev/udmabuf")) return fake = memfd_create("udmabuf", MFD_CLOEXEC);
    int (*real)(const char *, int, ...) = dlsym(RTLD_NEXT, name);
    return real(p, f, m);
}
#define OPEN(n) int n(const char *p, int f, ...) { va_list a; va_start(a, f); int m = va_arg(a, int); va_end(a); return op(#n, p, f, m); }
OPEN(open)
OPEN(open64)
int ioctl(int fd, unsigned long rq, ...) {
    va_list a; va_start(a, rq); void *arg = va_arg(a, void *); va_end(a);
    if (rq == UDMABUF_CREATE) return fcntl(((struct udmabuf_create *)arg)->memfd, F_DUPFD_CLOEXEC, 3);
    if (rq == DMA_BUF_IOCTL_SYNC) return 0;
    int (*real)(int, unsigned long, ...) = dlsym(RTLD_NEXT, "ioctl");
    return real(fd, rq, arg);
}
// A dmabuf can be waited on, a memfd cannot: a readable eventfd in its place.
#include <errno.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <unistd.h>
static int stand_in[4096];
int epoll_ctl(int ep, int op, int fd, struct epoll_event *e) {
    int (*real)(int, int, int, struct epoll_event *) = dlsym(RTLD_NEXT, "epoll_ctl");
    int in = fd >= 0 && fd < 4096;
    if (in && stand_in[fd] && op != EPOLL_CTL_ADD) {
        int r = real(ep, op, stand_in[fd], e);
        if (op == EPOLL_CTL_DEL) close(stand_in[fd]), stand_in[fd] = 0;
        return r;
    }
    int r = real(ep, op, fd, e);
    if (r < 0 && errno == EPERM && in && op == EPOLL_CTL_ADD) {
        if (stand_in[fd]) close(stand_in[fd]);
        stand_in[fd] = eventfd(1, EFD_CLOEXEC | EFD_NONBLOCK);
        return real(ep, op, stand_in[fd], e);
    }
    return r;
}
