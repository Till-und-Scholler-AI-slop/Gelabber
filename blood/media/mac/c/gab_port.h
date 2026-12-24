/* What the files of the host that belong to no system need of it: a clock, locks, a signal with a deadline, threads. */
#ifndef GAB_PORT_H
#define GAB_PORT_H
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

/* On its own cache lines, zero or not. */
static inline void *gab_aligned(size_t n) {
#ifdef _WIN32
    return _aligned_malloc(n, 128);
#else
    return aligned_alloc(128, (n + 127) & ~(size_t)127);
#endif
}
static inline void gab_aligned_free(void *p) {
#ifdef _WIN32
    _aligned_free(p);
#else
    free(p);
#endif
}
/* Whether the system runs this thread before all others. */
bool gab_is_realtime(void);

#if defined(__APPLE__)
#include <dispatch/dispatch.h>
#include <os/lock.h>
#include <time.h>
typedef os_unfair_lock gab_lock;
#define GAB_LOCK_INIT OS_UNFAIR_LOCK_INIT
static inline void gab_lock_take(gab_lock *l) { os_unfair_lock_lock(l); }
static inline void gab_lock_give(gab_lock *l) { os_unfair_lock_unlock(l); }
static inline uint64_t gab_now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
typedef struct { dispatch_semaphore_t s; } gab_signal;
static inline bool gab_signal_init(gab_signal *g) { g->s = dispatch_semaphore_create(0); return g->s != NULL; }
static inline void gab_signal_free(gab_signal *g) { if (g->s) dispatch_release(g->s); }
static inline void gab_signal_give(gab_signal *g) { dispatch_semaphore_signal(g->s); }
/* False when the time came first. */
static inline bool gab_signal_wait(gab_signal *g, uint64_t end_ns) {
    uint64_t now = gab_now_ns(); return !dispatch_semaphore_wait(g->s, dispatch_time(DISPATCH_TIME_NOW, end_ns > now ? (int64_t)(end_ns - now) : 0));
}

#elif defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#include <windows.h>
typedef SRWLOCK gab_lock;
#define GAB_LOCK_INIT SRWLOCK_INIT
static inline void gab_lock_take(gab_lock *l) { AcquireSRWLockExclusive(l); }
static inline void gab_lock_give(gab_lock *l) { ReleaseSRWLockExclusive(l); }
static inline uint64_t gab_now_ns(void) {
    LARGE_INTEGER n, f; QueryPerformanceCounter(&n); QueryPerformanceFrequency(&f);
    uint64_t q = (uint64_t)n.QuadPart, hz = (uint64_t)f.QuadPart; return q / hz * 1000000000 + q % hz * 1000000000 / hz;
}
typedef struct { HANDLE s; } gab_signal;
static inline bool gab_signal_init(gab_signal *g) { g->s = CreateSemaphoreW(NULL, 0, 0x7fffffff, NULL); return g->s != NULL; }
static inline void gab_signal_free(gab_signal *g) { if (g->s) CloseHandle(g->s); }
static inline void gab_signal_give(gab_signal *g) { ReleaseSemaphore(g->s, 1, NULL); }
static inline bool gab_signal_wait(gab_signal *g, uint64_t end_ns) {
    uint64_t now = gab_now_ns(), left = end_ns > now ? (end_ns - now + 999999) / 1000000 : 0; return WaitForSingleObject(g->s, (DWORD)left) == WAIT_OBJECT_0;
}

typedef SRWLOCK gab_mutex;
typedef CONDITION_VARIABLE gab_change;
#define GAB_MUTEX_INIT SRWLOCK_INIT
#define GAB_CHANGE_INIT CONDITION_VARIABLE_INIT
static inline void gab_mutex_take(gab_mutex *l) { AcquireSRWLockExclusive(l); }
static inline void gab_mutex_give(gab_mutex *l) { ReleaseSRWLockExclusive(l); }
static inline void gab_changed(gab_change *c) { WakeAllConditionVariable(c); }
static inline void gab_await(gab_change *c, gab_mutex *l, uint64_t end_ns) {
    uint64_t now = end_ns ? gab_now_ns() : 0; SleepConditionVariableSRW(c, l, !end_ns ? INFINITE : end_ns > now ? (DWORD)((end_ns - now + 999999) / 1000000) : 0, 0);
}
#define GAB_THREAD DWORD WINAPI
static inline bool gab_thread(DWORD (WINAPI *run)(void *), void *of) { HANDLE t = CreateThread(NULL, 0, run, of, 0, NULL); if (t) CloseHandle(t); return t != NULL; }
static inline void gab_nap(void) { Sleep(1); }

#else
#include <errno.h>
#include <pthread.h>
#include <semaphore.h>
#include <time.h>
typedef pthread_mutex_t gab_lock;
#define GAB_LOCK_INIT PTHREAD_MUTEX_INITIALIZER
static inline void gab_lock_take(gab_lock *l) { pthread_mutex_lock(l); }
static inline void gab_lock_give(gab_lock *l) { pthread_mutex_unlock(l); }
static inline uint64_t gab_now_ns(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (uint64_t)t.tv_sec * 1000000000 + (uint64_t)t.tv_nsec; }
typedef struct { sem_t s; bool made; } gab_signal;
static inline bool gab_signal_init(gab_signal *g) { return g->made = sem_init(&g->s, 0, 0) == 0; }
static inline void gab_signal_free(gab_signal *g) { if (g->made) sem_destroy(&g->s); }
static inline void gab_signal_give(gab_signal *g) { sem_post(&g->s); }
static inline bool gab_signal_wait(gab_signal *g, uint64_t end_ns) {
    struct timespec t = { (time_t)(end_ns / 1000000000), (long)(end_ns % 1000000000) }; int rc;
    while ((rc = sem_clockwait(&g->s, CLOCK_MONOTONIC, &t)) && errno == EINTR) {}
    return !rc;
}
#endif

#ifndef _WIN32
#include <pthread.h>
typedef pthread_mutex_t gab_mutex;
typedef pthread_cond_t gab_change;
#define GAB_MUTEX_INIT PTHREAD_MUTEX_INITIALIZER
#define GAB_CHANGE_INIT PTHREAD_COND_INITIALIZER
static inline void gab_mutex_take(gab_mutex *l) { pthread_mutex_lock(l); }
static inline void gab_mutex_give(gab_mutex *l) { pthread_mutex_unlock(l); }
static inline void gab_changed(gab_change *c) { pthread_cond_broadcast(c); }
/* Until something changed or the time came, 0 for no end. It may also come back for nothing. */
static inline void gab_await(gab_change *c, gab_mutex *l, uint64_t end_ns) {
    if (!end_ns) { pthread_cond_wait(c, l); return; }
#ifdef __APPLE__
    uint64_t now = gab_now_ns(), left = end_ns > now ? end_ns - now : 0; struct timespec t = { (time_t)(left / 1000000000), (long)(left % 1000000000) };
    pthread_cond_timedwait_relative_np(c, l, &t);
#else
    struct timespec t = { (time_t)(end_ns / 1000000000), (long)(end_ns % 1000000000) }; pthread_cond_clockwait(c, l, CLOCK_MONOTONIC, &t);
#endif
}
#define GAB_THREAD void *
static inline bool gab_thread(void *(*run)(void *), void *of) {
    pthread_t t; pthread_attr_t a; pthread_attr_init(&a); pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
#ifdef __APPLE__
    pthread_attr_set_qos_class_np(&a, QOS_CLASS_USER_INITIATED, 0);
#endif
    bool ok = pthread_create(&t, &a, run, of) == 0; pthread_attr_destroy(&a); return ok;
}
static inline void gab_nap(void) { struct timespec t = { 0, 1000000 }; nanosleep(&t, NULL); }
#endif
#endif
