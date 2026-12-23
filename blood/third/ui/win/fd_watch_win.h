// Read readiness for blood_ui_watch_fd on Windows, where the descriptor is a socket: one thread polls every
// armed one and posts one event for each that became readable, which disarms it until blood_ui_rearm_fd.
// The caller keeps the socket open for as long as it is watched.
#pragma once

#define FD_WATCH_CAP 64u

typedef struct {
    uint64_t host;
    int32_t fd;
    uint32_t kind, gen;
    bool used, armed;
} FdWatch;

static FdWatch g_fd_watch[FD_WATCH_CAP];
static SRWLOCK g_fd_watch_mu = SRWLOCK_INIT;
// A datagram socket that is connected to itself, to end a poll early.
static SOCKET g_fd_watch_wake = INVALID_SOCKET;

static void fd_watch_poke(void) { (void)send(g_fd_watch_wake, "!", 1, 0); }

static DWORD WINAPI fd_watch_loop(void *arg) {
    (void)arg;
    for (;;) {
        WSAPOLLFD p[FD_WATCH_CAP + 1u];
        uint32_t slot[FD_WATCH_CAP + 1u], gen[FD_WATCH_CAP + 1u];
        ULONG n = 1;
        p[0] = (WSAPOLLFD){ .fd = g_fd_watch_wake, .events = POLLRDNORM };
        AcquireSRWLockShared(&g_fd_watch_mu);
        for (uint32_t i = 0u; i < FD_WATCH_CAP; i++) {
            if (!g_fd_watch[i].used || !g_fd_watch[i].armed) continue;
            p[n] = (WSAPOLLFD){ .fd = (SOCKET)g_fd_watch[i].fd, .events = POLLRDNORM };
            slot[n] = i;
            gen[n++] = g_fd_watch[i].gen;
        }
        ReleaseSRWLockShared(&g_fd_watch_mu);
        if (WSAPoll(p, n, -1) <= 0) {
            Sleep(10);
            continue;
        }
        if (p[0].revents) {
            char buf[64];
            while (recv(g_fd_watch_wake, buf, sizeof buf, 0) > 0) {}
        }
        for (ULONG i = 1; i < n; i++) {
            if (!p[i].revents) continue;
            FdWatch w = { 0 };
            AcquireSRWLockExclusive(&g_fd_watch_mu);
            FdWatch *live = &g_fd_watch[slot[i]];
            if (live->used && live->armed && live->gen == gen[i]) {
                live->armed = false;
                w = *live;
            }
            ReleaseSRWLockExclusive(&g_fd_watch_mu);
            if (w.used) (void)blood_ui_post_event(w.host, w.kind, 0u, w.fd, 0);
        }
    }
}

// Caller holds g_fd_watch_mu.
static bool fd_watch_start_locked(void) {
    if (g_fd_watch_wake != INVALID_SOCKET) return true;
    WSADATA data;
    if (WSAStartup(MAKEWORD(2, 2), &data) != 0) return false;
    SOCKET s = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (s == INVALID_SOCKET) return false;
    struct sockaddr_in at = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    int len = sizeof at;
    u_long on = 1;
    if (bind(s, (struct sockaddr *)&at, len) != 0 || getsockname(s, (struct sockaddr *)&at, &len) != 0 ||
        connect(s, (struct sockaddr *)&at, len) != 0 || ioctlsocket(s, FIONBIO, &on) != 0) {
        closesocket(s);
        return false;
    }
    g_fd_watch_wake = s;
    HANDLE t = CreateThread(NULL, 0, fd_watch_loop, NULL, 0, NULL);
    if (!t) {
        g_fd_watch_wake = INVALID_SOCKET;
        closesocket(s);
        return false;
    }
    CloseHandle(t);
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
    uint64_t watch = 0u;
    AcquireSRWLockExclusive(&g_fd_watch_mu);
    if (fd_watch_start_locked()) {
        for (uint32_t i = 0u; i < FD_WATCH_CAP && watch == 0u; i++) {
            FdWatch *w = &g_fd_watch[i];
            if (w->used) continue;
            *w = (FdWatch){ .host = host, .fd = fd, .kind = kind, .gen = w->gen + 1u, .used = true, .armed = true };
            watch = ((uint64_t)w->gen << 16u) | (i + 1u);
        }
    }
    ReleaseSRWLockExclusive(&g_fd_watch_mu);
    if (watch != 0u) fd_watch_poke();
    return watch;
}

static uint64_t fd_watch_change(uint64_t watch, bool used) {
    AcquireSRWLockExclusive(&g_fd_watch_mu);
    FdWatch *w = fd_watch_at_locked(watch);
    if (w) w->used = w->armed = used;
    ReleaseSRWLockExclusive(&g_fd_watch_mu);
    if (w) fd_watch_poke();
    return w ? 1u : 0u;
}

static uint64_t fd_watch_rearm(uint64_t watch) { return fd_watch_change(watch, true); }
static uint64_t fd_watch_remove(uint64_t watch) { return fd_watch_change(watch, false); }
