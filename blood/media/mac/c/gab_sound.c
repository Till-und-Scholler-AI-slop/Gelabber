/* Sound without the system in it: rings, counters, and the order in which a device is opened and
 * closed. Closing silences the callback first, waits until it has left, and only then frees. */
#include "gab_sound.h"
#include <mach/mach.h>
#include <mach/thread_policy.h>
#include <pthread.h>
#include <sched.h>

gab_worker gab_sound_worker = GAB_WORKER_INIT;
_Atomic(const gab_sound_driver *) gab_driver = &gab_core_audio;
static gab_table sounds = GAB_TABLE_INIT(2);

/* ---- gates: a callback that comes late finds a closed gate and not freed memory ---- */
#define GATES 64
static struct { _Atomic uint32_t open; _Atomic uint32_t inside; uint32_t generation; gab_sound *sound; } gates[GATES];
static os_unfair_lock gates_lock = OS_UNFAIR_LOCK_INIT;

static bool gate_open(gab_sound *s) {
    os_unfair_lock_lock(&gates_lock);
    for (uint32_t i = 0; i < GATES; i++) if (!gates[i].sound) {
        gates[i].sound = s; gates[i].generation = gates[i].generation % 0xffffff + 1; s->gate = gates[i].generation << 6 | i;
        atomic_store(&gates[i].open, s->gate); break;
    }
    os_unfair_lock_unlock(&gates_lock); return s->gate != 0;
}
gab_sound *gab_sound_enter(uint32_t gate) {
    /* Sequentially consistent on both sides: either this sees the gate closed, or the closer sees us inside. */
    uint32_t i = gate % GATES; atomic_fetch_add(&gates[i].inside, 1);
    if (atomic_load(&gates[i].open) == gate) return gates[i].sound;
    atomic_fetch_sub(&gates[i].inside, 1); return NULL;
}
void gab_sound_leave(uint32_t gate) { atomic_fetch_sub(&gates[gate % GATES].inside, 1); }
static void gate_silence(gab_sound *s) { if (s->gate) atomic_store(&gates[s->gate % GATES].open, 0); }
static void gate_free(gab_sound *s) {
    if (!s->gate) return;
    uint32_t i = s->gate % GATES; gate_silence(s); while (atomic_load(&gates[i].inside)) sched_yield();
    os_unfair_lock_lock(&gates_lock); gates[i].sound = NULL; os_unfair_lock_unlock(&gates_lock); s->gate = 0;
}

/* ---- on the real-time thread: only the rings, atomics and a semaphore signal ---- */
static uint32_t thread_is_realtime(void) {
    thread_time_constraint_policy_data_t p; mach_msg_type_number_t n = THREAD_TIME_CONSTRAINT_POLICY_COUNT; boolean_t def = FALSE;
    kern_return_t rc = thread_policy_get(pthread_mach_thread_np(pthread_self()), THREAD_TIME_CONSTRAINT_POLICY, (thread_policy_t)&p, &n, &def);
    return rc == KERN_SUCCESS && !def && p.computation > 0;
}
#define ADD(what, n) atomic_fetch_add_explicit(&s->what, n, memory_order_relaxed)
void gab_sound_ticked(gab_sound *s, uint64_t began_ns) {
    uint64_t ns = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - began_ns;
    if (ns > atomic_load_explicit(&s->busiest_ns, memory_order_relaxed)) atomic_store_explicit(&s->busiest_ns, ns, memory_order_relaxed);
    if (!ADD(callbacks, 1)) atomic_store_explicit(&s->realtime, thread_is_realtime(), memory_order_relaxed);
    dispatch_semaphore_signal(s->ticked);
}
void gab_sound_captured(gab_sound *s, const float *pcm, uint32_t frames) {
    uint32_t put = gab_ring_push(&s->capture, pcm, frames); ADD(captured, put); ADD(overrun, frames - put);
}
void gab_sound_render(gab_sound *s, float *out, uint32_t frames, bool *silent) {
    uint32_t channels = s->config.out_channels, want = frames * channels, got = gab_ring_pop(&s->play, out, want);
    if (got < want) { memset(out + got, 0, (want - got) * sizeof(float)); ADD(underrun, (want - got) / channels); }
    got /= channels; ADD(played, got); *silent = false;
    if (s->config.mode == GAB_SOUND_LOOPBACK) {
        for (uint32_t i = 1; i < got; i++) out[i] = out[i * channels];
        gab_sound_captured(s, out, got); memset(out, 0, want * sizeof(float)); *silent = true;
    }
}

/* ---- on the device thread ---- */
static void let_go(gab_sound *s) {
    gate_free(s); free(s->play.data); free(s->capture.data); free(s->scratch); if (s->ticked) dispatch_release(s->ticked); free(s);
}
static void close_now(gab_sound *s, const gab_sound_driver *d) {
    gate_silence(s); if (s->unit) { d->stop(s); d->dispose(s); s->unit = NULL; } let_go(s);
}
typedef struct { gab_job job; const gab_sound_driver *driver; gab_device *out; size_t n; } sound_job;
static void run_open(gab_job *j) {
    sound_job *k = (sound_job *)j; gab_sound *s = j->object;
    j->error = k->driver->open(s, &j->system_error); if (j->error) return;
    /* Nobody waits any more: do not even start the microphone. */
    if (atomic_load(&j->alone)) return;
    int32_t rc = k->driver->start(s); if (!rc) return;
    j->error = GAB_NOT_SUPPORTED; j->system_error = rc; gate_silence(s); k->driver->dispose(s); s->unit = NULL;
}
static void undo_open(gab_job *j) { close_now(j->object, ((sound_job *)j)->driver); free(j); }
static void run_close(gab_job *j) { close_now(j->object, ((sound_job *)j)->driver); }
static void run_list(gab_job *j) { sound_job *k = (sound_job *)j; j->error = k->driver->list(k->out, k->n); }
static void undo_list(gab_job *j) { free(((sound_job *)j)->out); free(j); }

/* ---- for Blood ---- */
uint32_t gab_sound_open(gab_sound_config *c, int32_t *error, int32_t *system_error) {
    *error = GAB_OK; *system_error = 0;
    if (c->mode > GAB_SOUND_LOOPBACK || c->out_channels < 1 || c->out_channels > 2 || !c->callback_frames || c->callback_frames > GAB_SOUND_SLICE || !c->ring_frames || c->ring_frames > 1 << 20) { *error = GAB_BAD_ARGUMENT; return 0; }
    gab_sound *s = aligned_alloc(128, (sizeof *s + 127) & ~127ul); sound_job *k = calloc(1, sizeof *k); if (!s || !k) { free(s); free(k); *error = GAB_NO_MEMORY; return 0; }
    memset(s, 0, sizeof *s); s->config = *c; s->ticked = dispatch_semaphore_create(0); s->scratch = calloc(GAB_SOUND_SLICE, sizeof(float));
    if (!s->scratch || !gab_ring_init(&s->play, c->ring_frames * c->out_channels) || !gab_ring_init(&s->capture, c->ring_frames) || !gate_open(s)) { let_go(s); free(k); *error = GAB_NO_MEMORY; return 0; }
    const gab_sound_driver *d = atomic_load(&gab_driver); *k = (sound_job){ .job = { .run = run_open, .undo = undo_open, .object = s }, .driver = d };
    int32_t rc = gab_ask(&gab_sound_worker, &k->job); if (rc) { *error = rc; return 0; }
    *error = k->job.error; *system_error = k->job.system_error;
    if (*error) { let_go(s); free(k); return 0; }
    uint32_t id = gab_table_put(&sounds, s);
    if (id) { free(k); return id; }
    *k = (sound_job){ .job = { .run = run_close, .object = s }, .driver = d }; if (!gab_ask(&gab_sound_worker, &k->job)) free(k);
    *error = GAB_NO_MEMORY; return 0;
}
int32_t gab_sound_close(uint32_t id) {
    /* Whoever waits for this sound on another thread has to leave before the table lets go of it. */
    gab_sound *s = gab_table_use(&sounds, id); if (!s) return GAB_BAD_HANDLE;
    atomic_store(&s->closing, true); dispatch_semaphore_signal(s->ticked); gab_table_done(&sounds, id);
    s = gab_table_take(&sounds, id); if (!s) return GAB_BAD_HANDLE;
    gate_silence(s); sound_job *k = calloc(1, sizeof *k); if (!k) abort();
    *k = (sound_job){ .job = { .run = run_close, .object = s }, .driver = atomic_load(&gab_driver) };
    int32_t rc = gab_ask(&gab_sound_worker, &k->job); if (!rc) free(k);
    return rc;
}
static int32_t answer(gab_sound *s, uint32_t id, int32_t n) { bool gone = atomic_load(&s->gone); gab_table_done(&sounds, id); return gone ? GAB_NO_DEVICE : n; }
int32_t gab_sound_write(uint32_t id, const float *pcm, size_t n) {
    gab_sound *s = gab_table_use(&sounds, id); if (!s) return GAB_BAD_HANDLE;
    return answer(s, id, (int32_t)gab_ring_push(&s->play, pcm, (uint32_t)n));
}
int32_t gab_sound_read(uint32_t id, float *pcm, size_t n) {
    gab_sound *s = gab_table_use(&sounds, id); if (!s) return GAB_BAD_HANDLE;
    return answer(s, id, (int32_t)gab_ring_pop(&s->capture, pcm, (uint32_t)n));
}
int32_t gab_sound_wait(uint32_t id, uint32_t readable, uint32_t writable, uint32_t timeout_ms) {
    gab_sound *s = gab_table_use(&sounds, id); if (!s) return GAB_BAD_HANDLE;
    dispatch_time_t end = dispatch_time(DISPATCH_TIME_NOW, (int64_t)timeout_ms * 1000000); int32_t rc = GAB_OK;
    while (!atomic_load(&s->closing) && !atomic_load(&s->gone) && (gab_ring_readable(&s->capture) < readable || gab_ring_writable(&s->play) < writable * s->config.out_channels))
        if (dispatch_semaphore_wait(s->ticked, end)) { rc = GAB_TIMEOUT; break; }
    if (atomic_load(&s->closing)) rc = GAB_BAD_HANDLE;
    return answer(s, id, rc);
}
int32_t gab_sound_get_stats(uint32_t id, gab_sound_stats *o) {
    gab_sound *s = gab_table_use(&sounds, id); if (!s) return GAB_BAD_HANDLE;
    *o = (gab_sound_stats){ s->callbacks, s->played, s->captured, s->underrun, s->overrun, s->busiest_ns, s->device_rate, s->device_frames, s->latency_frames, s->realtime };
    gab_table_done(&sounds, id); return GAB_OK;
}
int32_t gab_sound_devices(gab_device *out, size_t n) {
    sound_job *k = calloc(1, sizeof *k); gab_device *room = calloc(n, sizeof *room); if (!k || !room) { free(k); free(room); return GAB_NO_MEMORY; }
    *k = (sound_job){ .job = { .run = run_list, .undo = undo_list }, .driver = atomic_load(&gab_driver), .out = room, .n = n };
    int32_t rc = gab_ask(&gab_sound_worker, &k->job); if (rc) return rc;
    rc = k->job.error; if (rc > 0) memcpy(out, room, (size_t)rc * sizeof *out);
    free(room); free(k); return rc;
}
