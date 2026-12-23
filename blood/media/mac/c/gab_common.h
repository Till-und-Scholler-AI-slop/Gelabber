/* Handle table and single-producer single-consumer sample ring, shared by the host's files. */
#ifndef GAB_COMMON_H
#define GAB_COMMON_H
#include "gab_host.h"
#include <os/lock.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define GAB_SLOTS 256
/* A slot counts its users, so close waits for a call on another
 * thread instead of freeing under it. */
typedef struct { os_unfair_lock lock; struct { void *obj; uint32_t generation; uint32_t users; } slot[GAB_SLOTS]; uint32_t alive, kind; } gab_table;
/* A handle is generation (20 bits), kind (4) and slot (8), so that a frame never passes for a sound. */
#define GAB_TABLE_INIT(k) { .lock = OS_UNFAIR_LOCK_INIT, .kind = (k) }

static inline uint32_t gab_table_put(gab_table *t, void *obj) {
    uint32_t id = 0;
    os_unfair_lock_lock(&t->lock);
    for (uint32_t i = 1; i < GAB_SLOTS; i++) if (!t->slot[i].obj && !t->slot[i].users) {
        t->slot[i].obj = obj; t->slot[i].generation = (t->slot[i].generation + 1) & 0xfffff;
        if (!t->slot[i].generation) t->slot[i].generation = 1;
        t->alive++; id = t->slot[i].generation << 12 | t->kind << 8 | i; break;
    }
    os_unfair_lock_unlock(&t->lock);
    return id;
}
static inline void *gab_table_use(gab_table *t, uint32_t id) {
    uint32_t i = id & 0xff; void *obj = NULL;
    os_unfair_lock_lock(&t->lock);
    if (id && (id >> 8 & 15) == t->kind && t->slot[i].generation == id >> 12 && t->slot[i].obj) { obj = t->slot[i].obj; t->slot[i].users++; }
    os_unfair_lock_unlock(&t->lock);
    return obj;
}
static inline void gab_table_done(gab_table *t, uint32_t id) {
    os_unfair_lock_lock(&t->lock); t->slot[id & 0xff].users--; os_unfair_lock_unlock(&t->lock);
}
/* Takes the object out and waits until no other call uses it. */
static inline void *gab_table_take(gab_table *t, uint32_t id) {
    uint32_t i = id & 0xff; void *obj = NULL;
    os_unfair_lock_lock(&t->lock);
    if (id && (id >> 8 & 15) == t->kind && t->slot[i].generation == id >> 12 && t->slot[i].obj) { obj = t->slot[i].obj; t->slot[i].obj = NULL; t->alive--; }
    os_unfair_lock_unlock(&t->lock);
    if (!obj) return NULL;
    for (;;) {
        os_unfair_lock_lock(&t->lock); uint32_t users = t->slot[i].users; os_unfair_lock_unlock(&t->lock);
        if (!users) return obj;
        struct timespec ts = {0, 1000000}; nanosleep(&ts, NULL);
    }
}

/* One producer thread, one consumer thread, no lock, no allocation after init. */
typedef struct { float *data; uint32_t mask; _Alignas(128) _Atomic uint64_t head; _Alignas(128) _Atomic uint64_t tail; } gab_ring;
static inline bool gab_ring_init(gab_ring *r, uint32_t min) {
    uint32_t n = 1; while (n < min) n <<= 1;
    r->data = calloc(n, sizeof(float)); r->mask = n - 1; atomic_init(&r->head, 0); atomic_init(&r->tail, 0);
    return r->data != NULL;
}
static inline uint32_t gab_ring_readable(gab_ring *r) {
    return (uint32_t)(atomic_load_explicit(&r->tail, memory_order_acquire) - atomic_load_explicit(&r->head, memory_order_acquire));
}
static inline uint32_t gab_ring_writable(gab_ring *r) { return r->mask + 1 - gab_ring_readable(r); }
static inline uint32_t gab_ring_push(gab_ring *r, const float *src, uint32_t n) {
    uint64_t tail = atomic_load_explicit(&r->tail, memory_order_relaxed), head = atomic_load_explicit(&r->head, memory_order_acquire);
    uint32_t space = r->mask + 1 - (uint32_t)(tail - head); if (n > space) n = space;
    uint32_t at = (uint32_t)tail & r->mask, first = r->mask + 1 - at; if (first > n) first = n;
    memcpy(r->data + at, src, first * sizeof(float)); memcpy(r->data, src + first, (n - first) * sizeof(float));
    atomic_store_explicit(&r->tail, tail + n, memory_order_release);
    return n;
}
static inline uint32_t gab_ring_pop(gab_ring *r, float *dst, uint32_t n) {
    uint64_t head = atomic_load_explicit(&r->head, memory_order_relaxed), tail = atomic_load_explicit(&r->tail, memory_order_acquire);
    uint32_t have = (uint32_t)(tail - head); if (n > have) n = have;
    uint32_t at = (uint32_t)head & r->mask, first = r->mask + 1 - at; if (first > n) first = n;
    memcpy(dst, r->data + at, first * sizeof(float)); memcpy(dst + first, r->data, (n - first) * sizeof(float));
    atomic_store_explicit(&r->head, head + n, memory_order_release);
    return n;
}
#endif
