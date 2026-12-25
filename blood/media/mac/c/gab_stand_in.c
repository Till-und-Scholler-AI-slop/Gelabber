/* A sound device that is only a thread. It calls back twenty times faster than a real one, and its
 * "service" can stop answering, so that tests see what a hung sound service does to the host. */
#include "gab_sound.h"
#include <pthread.h>
#include <unistd.h>

static struct { pthread_mutex_t lock; pthread_cond_t change; bool hangs; } service = { PTHREAD_MUTEX_INITIALIZER, PTHREAD_COND_INITIALIZER, false };
static _Atomic uint32_t units, running, requests, late, lost, plugged_in = 1; static _Atomic bool rude;
typedef struct { uint32_t gate, voice; pthread_t io; _Atomic bool stop; } unit;
static const gab_sound_driver plain;

static void ask(void) {
    atomic_fetch_add(&requests, 1); pthread_mutex_lock(&service.lock);
    while (service.hangs) pthread_cond_wait(&service.change, &service.lock);
    pthread_mutex_unlock(&service.lock);
}
/* The microphone counts its blocks. Where the echo stays in, it hears the block before, half as loud, and the device
 * waits for something to play: how fast the computer is must not change what is heard. */
static bool call_back(uint32_t gate, bool voice, uint32_t *tick, float *before) {
    float out[2 * 480]; bool silent; gab_sound *s = gab_sound_enter(gate); if (!s) return false;
    if (before && gab_ring_readable(&s->play) < 480 * s->config.out_channels) { gab_sound_leave(gate); return true; }
    uint64_t began = gab_now_ns();
    if (!atomic_load(&plugged_in)) atomic_store(&s->gone, true);
    if (voice && atomic_load(&lost)) atomic_fetch_sub(&lost, 1);
    else if (voice) { for (uint32_t i = 0; i < 480; i++) s->scratch[i] = before ? before[i] : (float)(*tick % 100) / 100; gab_sound_captured(s, s->scratch, 480); ++*tick; }
    gab_sound_render(s, out, 480, &silent); if (before) for (uint32_t i = 0; i < 480; i++) before[i] = 0.5f * out[i * s->config.out_channels];
    gab_sound_ticked(s, began); gab_sound_leave(gate); return true;
}
static void *io(void *p) {
    unit *u = p; uint32_t tick = 0; float before[480] = { 0 }; bool echoes = atomic_load(&gab_driver) == &plain;
    while (!atomic_load(&u->stop)) { call_back(u->gate, u->voice, &tick, echoes ? before : NULL); usleep(500); }
    return NULL;
}
static void *once_more(void *p) { uint32_t tick = 0; usleep(2000); if (!call_back((uint32_t)(uintptr_t)p, false, &tick, NULL)) atomic_fetch_add(&late, 1); return NULL; }

static int32_t s_open(gab_sound *s, int32_t *system_error) {
    ask(); *system_error = 0; if (!atomic_load(&plugged_in)) return GAB_NO_DEVICE;
    unit *u = calloc(1, sizeof *u); if (!u) return GAB_NO_MEMORY;
    u->gate = s->gate; u->voice = s->config.mode == GAB_SOUND_VOICE; s->unit = u; s->device_rate = 48000; s->device_frames = 480; atomic_fetch_add(&units, 1); return GAB_OK;
}
static int32_t s_start(gab_sound *s) { ask(); unit *u = s->unit; int rc = pthread_create(&u->io, NULL, io, u); if (!rc) atomic_fetch_add(&running, 1); return rc; }
static void s_stop(gab_sound *s) {
    ask(); unit *u = s->unit; if (!u->io) return;
    atomic_store(&u->stop, true); pthread_join(u->io, NULL); atomic_fetch_sub(&running, 1);
    if (atomic_load(&rude)) { pthread_t t; if (!pthread_create(&t, NULL, once_more, (void *)(uintptr_t)u->gate)) pthread_detach(t); }
}
static void s_dispose(gab_sound *s) { ask(); free(s->unit); atomic_fetch_sub(&units, 1); }
static int32_t s_list(gab_device *out, size_t n) {
    ask(); if (n < 2) return GAB_TOO_SMALL;
    out[0] = (gab_device){ 1, GAB_MICROPHONE, 1, 0, "Stand-in microphone", "stand-in-microphone" }; out[1] = (gab_device){ 2, GAB_SPEAKER, 1, 0, "Stand-in speaker", "stand-in-speaker" }; return 2;
}
static const gab_sound_driver stand_in = { s_open, s_start, s_stop, s_dispose, s_list, true };
static const gab_sound_driver plain = { s_open, s_start, s_stop, s_dispose, s_list, false };

void gab_stand_in(uint32_t deadline_ms) { atomic_store(&gab_driver, &stand_in); atomic_store(&gab_deadline_ms, deadline_ms); atomic_store(&plugged_in, 1); }
/* From now on it does not take the echo out itself. */
void gab_stand_in_echoes(void) { atomic_store(&gab_driver, &plain); }
/* The next blocks of the microphone get lost, while the loudspeaker plays on. */
void gab_stand_in_lose(uint32_t blocks) { atomic_store(&lost, blocks); }
void gab_stand_in_hang(uint32_t on) { pthread_mutex_lock(&service.lock); service.hangs = on; pthread_cond_broadcast(&service.change); pthread_mutex_unlock(&service.lock); }
void gab_stand_in_rude(uint32_t on) { atomic_store(&rude, on); }
void gab_stand_in_unplug(void) { atomic_store(&plugged_in, 0); }
int32_t gab_stand_in_settled(uint32_t timeout_ms) { return gab_settled(&gab_sound_worker, timeout_ms); }
void gab_stand_in_get(gab_stand_in_state *s) { *s = (gab_stand_in_state){ units, running, requests, late }; }
