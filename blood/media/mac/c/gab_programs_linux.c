/* PulseAudio, or PipeWire in its place: every sound of a program is a "sink input" there. */
#include "gab_programs.h"
#include "gab_pulse.h"
#include <math.h>
#include <stdio.h>
#include <unistd.h>

static bool is_ours(const pa_sink_input_info *i) {
    const char *pid = gab_pa.proplist_gets(i->proplist, "application.process.id"), *name = gab_pa.proplist_gets(i->proplist, "application.name");
    return pid && strtol(pid, NULL, 10) == (long)getpid() && name && !strcmp(name, "Gelabber");   /* in a sandbox others have the same number */
}
static void put(char *out, size_t n, const char *text) { snprintf(out, n, "%s", text ? text : ""); }
static const char *text_of(const pa_sink_input_info *i, const char *key) { const char *t = gab_pa.proplist_gets(i->proplist, key); return t && t[0] ? t : NULL; }
/* The file it runs from is a better name than what it calls itself: a browser calls itself by its page. */
static const char *app_of(const pa_sink_input_info *i) { const char *t = text_of(i, "application.process.binary"); if (!t) t = text_of(i, "application.id"); if (!t) t = text_of(i, "application.name"); return t ? t : i->name; }

/* ---- volumes. One thread asks, one connection stays open between its questions ---- */
static gab_mutex lock = GAB_MUTEX_INIT; static gab_pulse line; static bool open;
typedef struct { gab_program *out; size_t n, k; float *volumes; int32_t channels; } job;
static float linear(pa_volume_t v) { float x = (float)v / (float)PA_VOLUME_NORM; return x * x * x; }
static void on_program(pa_context *c, const pa_sink_input_info *i, int end, void *v) {
    (void)c; job *j = v; if (end) { gab_pa.threaded_mainloop_signal(line.loop, 0); return; }
    if (j->volumes) { j->channels = i->volume.channels; for (int k = 0; k < i->volume.channels && k < GAB_PROGRAM_CHANNELS; k++) j->volumes[k] = linear(i->volume.values[k]); return; }
    if (j->k == j->n || is_ours(i) || !i->has_volume || !i->volume_writable || i->volume.channels > GAB_PROGRAM_CHANNELS) return;
    gab_program *p = &j->out[j->k++]; *p = (gab_program){ .id = i->index + 1, .channels = i->volume.channels }; for (int k = 0; k < i->volume.channels; k++) p->volumes[k] = linear(i->volume.values[k]);
    const char *name = text_of(i, "application.name"), *kept = text_of(i, "module-stream-restore.id"), *app = app_of(i);
    put(p->app, sizeof p->app, app); put(p->name, sizeof p->name, name ? name : app); put(p->kept, sizeof p->kept, kept ? kept : app);
}
static bool ready(void) {
    if (open && gab_pa.context_get_state(line.context) == PA_CONTEXT_READY) return true;
    if (open) gab_pulse_close(&line);
    int32_t why; open = !gab_pulse_open(&line, &why); return open;
}
int32_t gab_programs_list(gab_program *out, size_t n) {
    gab_mutex_take(&lock); job j = { .out = out, .n = n }; int32_t rc = GAB_NOT_SUPPORTED;
    if (ready()) { gab_pa.threaded_mainloop_lock(line.loop); if (gab_pulse_done(&line, gab_pa.context_get_sink_input_info_list(line.context, on_program, &j))) rc = (int32_t)j.k; gab_pa.threaded_mainloop_unlock(line.loop); }
    gab_mutex_give(&lock); return rc;
}
int32_t gab_programs_volume(uint32_t id, float *volumes, size_t n) {
    gab_mutex_take(&lock); float all[GAB_PROGRAM_CHANNELS]; job j = { .volumes = all };
    if (open && id) { gab_pa.threaded_mainloop_lock(line.loop); gab_pulse_done(&line, gab_pa.context_get_sink_input_info(line.context, id - 1, on_program, &j)); gab_pa.threaded_mainloop_unlock(line.loop); }
    int32_t rc = j.channels && (size_t)j.channels <= n ? j.channels : GAB_NO_DEVICE; if (rc > 0) memcpy(volumes, all, (size_t)rc * sizeof *volumes);
    gab_mutex_give(&lock); return rc;
}
static void on_set(pa_context *c, int ok, void *v) { (void)c; *(bool *)v = ok; gab_pa.threaded_mainloop_signal(line.loop, 0); }
int32_t gab_programs_set(uint32_t id, const float *volumes, size_t n) {
    if (!id || !n || n > GAB_PROGRAM_CHANNELS) return GAB_BAD_ARGUMENT;
    pa_cvolume v = { .channels = (uint8_t)n }; for (size_t k = 0; k < n; k++) v.values[k] = (pa_volume_t)lroundf(cbrtf(volumes[k]) * (float)PA_VOLUME_NORM);
    gab_mutex_take(&lock); bool ok = false;
    if (open) { gab_pa.threaded_mainloop_lock(line.loop); gab_pulse_done(&line, gab_pa.context_set_sink_input_volume(line.context, id - 1, &v, on_set, &ok)); gab_pa.threaded_mainloop_unlock(line.loop); }
    gab_mutex_give(&lock); return ok ? GAB_OK : GAB_NO_DEVICE;
}
void gab_programs_rest(void) { gab_mutex_take(&lock); if (open) gab_pulse_close(&line); open = false; gab_mutex_give(&lock); }

/* ---- what they play ---- */
#define RATE 48000
#define ROOM 16384                    /* samples of one program that wait, a sixth of a second */
#define LEAD (RATE / 50 * 2)          /* so many wait before it is heard, or every small delay would be a gap */
#define MOST 32
typedef struct { gab_programs_sound *all; pa_stream *st; uint32_t input; gab_ring ring; _Atomic bool used; bool runs, there; } heard;
struct gab_programs_sound { gab_pulse p; char app[128]; heard programs[MOST]; uint64_t since, given; bool looking; };
static void on_heard(pa_stream *st, size_t bytes, void *v) {
    (void)bytes; heard *h = v; const void *pcm; size_t n;
    while (!gab_pa.stream_peek(st, &pcm, &n) && n) { if (pcm) gab_ring_push(&h->ring, pcm, (uint32_t)(n / sizeof(float))); gab_pa.stream_drop(st); }
}
static void let_go(heard *h) {
    gab_pa.stream_set_read_callback(h->st, NULL, NULL); gab_pa.stream_disconnect(h->st); gab_pa.stream_unref(h->st); h->st = NULL; h->input = 0;
}
static void on_input(pa_context *c, const pa_sink_input_info *i, int end, void *v) {
    gab_programs_sound *s = v;
    if (end) { for (int k = 0; k < MOST; k++) if (s->programs[k].st && !s->programs[k].there) let_go(&s->programs[k]); s->looking = false; return; }
    if (is_ours(i) || (s->app[0] && strcmp(s->app, app_of(i)))) return;
    heard *free_one = NULL;
    for (int k = 0; k < MOST; k++) { heard *h = &s->programs[k]; if (h->st && h->input == i->index + 1) { h->there = true; return; } if (!h->st && !free_one) free_one = h; }
    if (!free_one || (!free_one->ring.data && !gab_ring_init(&free_one->ring, ROOM))) return;
    pa_sample_spec f = { PA_SAMPLE_FLOAT32NE, RATE, 2 }; pa_buffer_attr a = { .maxlength = (uint32_t)-1, .tlength = (uint32_t)-1, .prebuf = (uint32_t)-1, .minreq = (uint32_t)-1, .fragsize = RATE / 100 * 2 * sizeof(float) };
    pa_stream *st = gab_pa.stream_new(c, "Live", &f, NULL); if (!st) return;
    gab_pa.stream_set_read_callback(st, on_heard, free_one);
    if (gab_pa.stream_set_monitor_stream(st, i->index) || gab_pa.stream_connect_record(st, NULL, &a, PA_STREAM_ADJUST_LATENCY | PA_STREAM_DONT_MOVE)) { gab_pa.stream_unref(st); return; }
    free_one->all = s; free_one->st = st; free_one->input = i->index + 1; free_one->there = true; atomic_store(&free_one->used, true);
}
static void look(pa_context *c, gab_programs_sound *s) {
    if (s->looking) return;
    s->looking = true; for (int k = 0; k < MOST; k++) s->programs[k].there = false;
    pa_operation *o = gab_pa.context_get_sink_input_info_list(c, on_input, s); if (o) gab_pa.operation_unref(o); else s->looking = false;
}
static void on_event(pa_context *c, pa_subscription_event_type_t t, uint32_t index, void *v) {
    (void)index; pa_subscription_event_type_t what = t & PA_SUBSCRIPTION_EVENT_TYPE_MASK; if (what == PA_SUBSCRIPTION_EVENT_NEW || what == PA_SUBSCRIPTION_EVENT_REMOVE) look(c, v);
}
gab_programs_sound *gab_programs_listen(const char *app) {
    gab_programs_sound *s = calloc(1, sizeof *s); int32_t why; if (!s) return NULL;
    if (gab_pulse_open(&s->p, &why)) { free(s); return NULL; }
    put(s->app, sizeof s->app, app); s->since = gab_now_ns(); gab_pa.threaded_mainloop_lock(s->p.loop);
    gab_pa.context_set_subscribe_callback(s->p.context, on_event, s);
    pa_operation *o = gab_pa.context_subscribe(s->p.context, PA_SUBSCRIPTION_MASK_SINK_INPUT, NULL, NULL); if (o) gab_pa.operation_unref(o);
    look(s->p.context, s); gab_pa.threaded_mainloop_unlock(s->p.loop); return s;
}
int32_t gab_programs_read(gab_programs_sound *s, float *out, size_t n) {
    if (!s) return 0;
    uint64_t due = (gab_now_ns() - s->since) / 1000 * RATE / 1000000 * 2; if (due - s->given > ROOM) s->given = due - ROOM / 2 / 2 * 2;   /* nobody took it for a while */
    size_t k = due - s->given; if (k > n) k = n;
    k &= ~(size_t)1; memset(out, 0, k * sizeof *out); s->given += k;
    for (int i = 0; i < MOST; i++) {
        heard *h = &s->programs[i]; if (!atomic_load(&h->used)) continue;
        if (!h->runs) h->runs = gab_ring_readable(&h->ring) >= LEAD;
        float part[512]; if (!h->runs) continue;
        for (size_t at = 0; at < k;) { uint32_t want = k - at > 512 ? 512 : (uint32_t)(k - at), got = gab_ring_pop(&h->ring, part, want); for (uint32_t x = 0; x < got; x++) out[at + x] += part[x]; at += got; if (got < want) { h->runs = false; break; } }
    }
    return (int32_t)k;
}
void gab_programs_close(gab_programs_sound *s) {
    if (!s) return;
    gab_pa.threaded_mainloop_lock(s->p.loop); gab_pa.context_set_subscribe_callback(s->p.context, NULL, NULL); for (int i = 0; i < MOST; i++) if (s->programs[i].st) let_go(&s->programs[i]);
    gab_pa.threaded_mainloop_unlock(s->p.loop); gab_pulse_close(&s->p); for (int i = 0; i < MOST; i++) free(s->programs[i].ring.data);
    free(s);
}
