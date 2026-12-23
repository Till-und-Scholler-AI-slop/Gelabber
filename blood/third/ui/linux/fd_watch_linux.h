// Read readiness for blood_ui_watch_fd: one thread polls every armed descriptor and posts one event
// for each that became readable, which disarms it until blood_ui_rearm_fd.
#pragma once
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <unistd.h>

#define FD_WATCH_CAP 64u

typedef struct {
    uint64_t host;
    int fd;
    int32_t orig;
    uint32_t kind, gen;
    bool used, armed;
} FdWatch;

static FdWatch g_fd_watch[FD_WATCH_CAP];
static pthread_mutex_t g_fd_watch_mu = PTHREAD_MUTEX_INITIALIZER;
static int g_fd_watch_wake[2] = { -1, -1 };

static void fd_watch_poke(void) {
    ssize_t n;
    do n = write(g_fd_watch_wake[1], "!", 1); while (n < 0 && errno == EINTR);
}

static void *fd_watch_loop(void *arg) {
    (void)arg;
    for (;;) {
        struct pollfd p[FD_WATCH_CAP + 1u];
        uint32_t slot[FD_WATCH_CAP + 1u], gen[FD_WATCH_CAP + 1u];
        nfds_t n = 1;
        p[0] = (struct pollfd){ .fd = g_fd_watch_wake[0], .events = POLLIN };
        pthread_mutex_lock(&g_fd_watch_mu);
        for (uint32_t i = 0u; i < FD_WATCH_CAP; i++) {
            if (!g_fd_watch[i].used || !g_fd_watch[i].armed) continue;
            p[n] = (struct pollfd){ .fd = g_fd_watch[i].fd, .events = POLLIN };
            slot[n] = i;
            gen[n++] = g_fd_watch[i].gen;
        }
        pthread_mutex_unlock(&g_fd_watch_mu);
        if (poll(p, n, -1) <= 0) continue;
        if (p[0].revents) {
            char buf[64];
            while (read(g_fd_watch_wake[0], buf, sizeof buf) > 0) {}
        }
        for (nfds_t i = 1; i < n; i++) {
            if (!p[i].revents) continue;
            FdWatch w = { 0 };
            pthread_mutex_lock(&g_fd_watch_mu);
            FdWatch *live = &g_fd_watch[slot[i]];
            if (live->used && live->armed && live->gen == gen[i]) {
                live->armed = false;
                w = *live;
            }
            pthread_mutex_unlock(&g_fd_watch_mu);
            if (w.used) (void)blood_linux_post_event(w.host, w.kind, 0u, w.orig, 0);
        }
    }
    return NULL;
}

// Caller holds g_fd_watch_mu.
static bool fd_watch_start_locked(void) {
    if (g_fd_watch_wake[0] >= 0) return true;
    int fds[2];
    if (pipe(fds) != 0) return false;
    for (int i = 0; i < 2; i++) {
        (void)fcntl(fds[i], F_SETFL, fcntl(fds[i], F_GETFL, 0) | O_NONBLOCK);
        (void)fcntl(fds[i], F_SETFD, FD_CLOEXEC);
    }
    g_fd_watch_wake[0] = fds[0];
    g_fd_watch_wake[1] = fds[1];
    pthread_t t;
    if (pthread_create(&t, NULL, fd_watch_loop, NULL) != 0) {
        close(fds[0]);
        close(fds[1]);
        g_fd_watch_wake[0] = g_fd_watch_wake[1] = -1;
        return false;
    }
    (void)pthread_detach(t);
    return true;
}

// Caller holds g_fd_watch_mu.
static FdWatch *fd_watch_at_locked(uint64_t watch) {
    uint32_t i = (uint32_t)(watch & 0xffffu);
    if (i == 0u || i > FD_WATCH_CAP) return NULL;
    FdWatch *w = &g_fd_watch[i - 1u];
    return w->used && w->gen == (uint32_t)(watch >> 16u) ? w : NULL;
}

static uint64_t fd_watch_add(uint64_t host, int32_t fd, uint32_t kind) {
    if (host == 0u || fd < 0) return 0u;
    int own = fcntl(fd, F_DUPFD_CLOEXEC, 0);
    if (own < 0) return 0u;
    uint64_t watch = 0u;
    pthread_mutex_lock(&g_fd_watch_mu);
    if (fd_watch_start_locked()) {
        for (uint32_t i = 0u; i < FD_WATCH_CAP && watch == 0u; i++) {
            FdWatch *w = &g_fd_watch[i];
            if (w->used) continue;
            *w = (FdWatch){ .host = host, .fd = own, .orig = fd, .kind = kind, .gen = w->gen + 1u, .used = true, .armed = true };
            watch = ((uint64_t)w->gen << 16u) | (i + 1u);
        }
    }
    pthread_mutex_unlock(&g_fd_watch_mu);
    if (watch == 0u) close(own);
    else fd_watch_poke();
    return watch;
}

static uint64_t fd_watch_rearm(uint64_t watch) {
    pthread_mutex_lock(&g_fd_watch_mu);
    FdWatch *w = fd_watch_at_locked(watch);
    if (w) w->armed = true;
    pthread_mutex_unlock(&g_fd_watch_mu);
    if (w) fd_watch_poke();
    return w ? 1u : 0u;
}

static uint64_t fd_watch_remove(uint64_t watch) {
    int fd = -1;
    pthread_mutex_lock(&g_fd_watch_mu);
    FdWatch *w = fd_watch_at_locked(watch);
    if (w) {
        fd = w->fd;
        w->used = w->armed = false;
    }
    pthread_mutex_unlock(&g_fd_watch_mu);
    if (fd < 0) return 0u;
    // A poll that still has it wakes up and finds the slot empty.
    fd_watch_poke();
    close(fd);
    return 1u;
}
