/* PulseAudio as the driver of gab_sound.c; PipeWire answers the same calls. The library is loaded when the first sound is
 * needed, so the program starts without it. Everything here but the callbacks runs on the device thread. */
#include "gab_pulse.h"
#include "gab_sound.h"
#include <dlfcn.h>
#include <sched.h>

#define RATE 48000
gab_pulse_calls gab_pa;

bool gab_pulse_load(void) {
    static bool tried, ok; if (tried) return ok;
    tried = true; void *lib = dlopen("libpulse.so.0", RTLD_NOW | RTLD_LOCAL); if (!lib) return false;
#define GET(name) if (!(gab_pa.name = (__typeof__(gab_pa.name))dlsym(lib, "pa_" #name))) return false;
    GAB_PULSE_CALLS(GET)
#undef GET
    return ok = true;
}

/* ---- a connection: its own thread calls back, and whoever holds the lock may wait for that ---- */
static void on_context(pa_context *c, void *p) { (void)c; gab_pa.threaded_mainloop_signal(((gab_pulse *)p)->loop, 0); }
static int32_t why(int code) { return code == PA_ERR_ACCESS || code == PA_ERR_AUTHKEY ? GAB_DENIED : code == PA_ERR_CONNECTIONREFUSED || code == PA_ERR_NOENTITY || code == PA_ERR_INVALIDSERVER ? GAB_NO_DEVICE : GAB_NOT_SUPPORTED; }
int32_t gab_pulse_open(gab_pulse *p, int32_t *system_error) {
    *system_error = 0; if (!gab_pulse_load()) return GAB_NOT_SUPPORTED;
    p->loop = gab_pa.threaded_mainloop_new(); if (!p->loop) return GAB_NO_MEMORY;
    pa_proplist *about = gab_pa.proplist_new(); gab_pa.proplist_sets(about, "application.name", "Gelabber"); gab_pa.proplist_sets(about, "application.icon_name", "gelabber-blood");
    p->context = gab_pa.context_new_with_proplist(gab_pa.threaded_mainloop_get_api(p->loop), "Gelabber", about); gab_pa.proplist_free(about);
    if (!p->context) { gab_pulse_close(p); return GAB_NO_MEMORY; }
    gab_pa.context_set_state_callback(p->context, on_context, p);
    if (gab_pa.context_connect(p->context, NULL, PA_CONTEXT_NOAUTOSPAWN, NULL) < 0 || gab_pa.threaded_mainloop_start(p->loop) < 0) { *system_error = gab_pa.context_errno(p->context); int32_t e = why(*system_error); gab_pulse_close(p); return e; }
    gab_pa.threaded_mainloop_lock(p->loop); pa_context_state_t st;
    while ((st = gab_pa.context_get_state(p->context)) != PA_CONTEXT_READY && st != PA_CONTEXT_FAILED && st != PA_CONTEXT_TERMINATED) gab_pa.threaded_mainloop_wait(p->loop);
    if (st != PA_CONTEXT_READY) *system_error = gab_pa.context_errno(p->context);
    gab_pa.threaded_mainloop_unlock(p->loop);
    if (st == PA_CONTEXT_READY) return GAB_OK;
    int32_t e = why(*system_error); gab_pulse_close(p); return e;
}
void gab_pulse_close(gab_pulse *p) {
    if (p->context) { if (p->loop) gab_pa.threaded_mainloop_lock(p->loop); gab_pa.context_disconnect(p->context); gab_pa.context_unref(p->context); if (p->loop) gab_pa.threaded_mainloop_unlock(p->loop); p->context = NULL; }
    if (p->loop) { gab_pa.threaded_mainloop_stop(p->loop); gab_pa.threaded_mainloop_free(p->loop); p->loop = NULL; }
}
/* Under the lock: waits until the server has answered. */
bool gab_pulse_done(gab_pulse *p, pa_operation *o) {
    if (!o) return false;
    pa_operation_state_t st; while ((st = gab_pa.operation_get_state(o)) == PA_OPERATION_RUNNING && gab_pa.context_get_state(p->context) == PA_CONTEXT_READY) gab_pa.threaded_mainloop_wait(p->loop);
    gab_pa.operation_unref(o); return st == PA_OPERATION_DONE;
}

/* ---- devices. A handle is the number of the server and one, because 0 stands for the preferred device ---- */
typedef struct { gab_pulse *p; gab_device *out; size_t n, k; char sink[256], source[256]; } list_job;
static void copy(char *to, size_t cap, const char *from) {
    size_t n = from ? strlen(from) : 0; if (n >= cap) { n = cap - 1; while (n && ((uint8_t)from[n] & 0xc0) == 0x80) n--; }
    memcpy(to, from ? from : "", n); to[n] = 0;
}
static void on_server(pa_context *c, const pa_server_info *i, void *v) { (void)c; list_job *j = v; if (i) { copy(j->sink, sizeof j->sink, i->default_sink_name); copy(j->source, sizeof j->source, i->default_source_name); } gab_pa.threaded_mainloop_signal(j->p->loop, 0); }
static void add(list_job *j, uint32_t kind, uint32_t index, const char *name, const char *text, const char *preferred) {
    if (j->k == j->n) return;
    gab_device *d = &j->out[j->k++]; *d = (gab_device){ .id = index + 1, .kind = kind, .preferred = !strcmp(name, preferred) }; copy(d->name, sizeof d->name, text ? text : name); copy(d->key, sizeof d->key, name);
}
static void on_sink(pa_context *c, const pa_sink_info *i, int end, void *v) { (void)c; list_job *j = v; if (!end && i) add(j, GAB_SPEAKER, i->index, i->name, i->description, j->sink); if (end) gab_pa.threaded_mainloop_signal(j->p->loop, 0); }
/* What a speaker plays is a source too, and no microphone. */
static void on_source(pa_context *c, const pa_source_info *i, int end, void *v) { (void)c; list_job *j = v; if (!end && i && i->monitor_of_sink == PA_INVALID_INDEX) add(j, GAB_MICROPHONE, i->index, i->name, i->description, j->source); if (end) gab_pa.threaded_mainloop_signal(j->p->loop, 0); }
static int32_t p_list(gab_device *out, size_t n) {
    gab_pulse p = { 0 }; int32_t system_error, rc = gab_pulse_open(&p, &system_error); if (rc) return rc == GAB_NO_DEVICE ? 0 : rc;
    list_job j = { .p = &p, .out = out, .n = n };
    gab_pa.threaded_mainloop_lock(p.loop);
    bool ok = gab_pulse_done(&p, gab_pa.context_get_server_info(p.context, on_server, &j)) && gab_pulse_done(&p, gab_pa.context_get_source_info_list(p.context, on_source, &j)) && gab_pulse_done(&p, gab_pa.context_get_sink_info_list(p.context, on_sink, &j));
    gab_pa.threaded_mainloop_unlock(p.loop); gab_pulse_close(&p); return ok ? (int32_t)j.k : GAB_NOT_SUPPORTED;
}

/* ---- opening and closing ---- */
typedef struct { gab_pulse p; uint32_t gate; pa_stream *play, *record; char name[256]; uint32_t rate; float scratch[2 * GAB_SOUND_SLICE]; } unit;
static void on_write(pa_stream *st, size_t bytes, void *v) {
    unit *u = v; uint64_t began = gab_now_ns(); gab_sound *s = gab_sound_enter(u->gate); size_t frame = gab_pa.stream_get_sample_spec(st)->channels * sizeof(float); bool silent;
    while (bytes >= frame) {
        size_t n = bytes / frame; if (n > GAB_SOUND_SLICE) n = GAB_SOUND_SLICE;
        if (s) gab_sound_render(s, u->scratch, (uint32_t)n, &silent); else memset(u->scratch, 0, n * frame);
        if (gab_pa.stream_write(st, u->scratch, n * frame, NULL, 0, PA_SEEK_RELATIVE)) break;
        bytes -= n * frame;
    }
    if (s) { gab_sound_ticked(s, began); gab_sound_leave(u->gate); }
}
static void on_read(pa_stream *st, size_t bytes, void *v) {
    (void)bytes; unit *u = v; uint64_t began = gab_now_ns(); gab_sound *s = gab_sound_enter(u->gate); const void *pcm; size_t n;
    while (!gab_pa.stream_peek(st, &pcm, &n) && n) {
        /* Without data it is a hole: the server had nothing for this time. */
        if (s && pcm) gab_sound_captured(s, pcm, (uint32_t)(n / sizeof(float)));
        else if (s) { memset(u->scratch, 0, sizeof u->scratch); for (size_t left = n / sizeof(float); left;) { uint32_t k = left > GAB_SOUND_SLICE ? GAB_SOUND_SLICE : (uint32_t)left; gab_sound_captured(s, u->scratch, k); left -= k; } }
        gab_pa.stream_drop(st);
    }
    if (s) { gab_sound_ticked(s, began); gab_sound_leave(u->gate); }
}
/* The device was pulled out, or the server ended. */
static void on_stream(pa_stream *st, void *v) {
    unit *u = v; pa_stream_state_t is = gab_pa.stream_get_state(st);
    if (is == PA_STREAM_FAILED || is == PA_STREAM_TERMINATED) { gab_sound *s = gab_sound_enter(u->gate); if (s) { atomic_store(&s->gone, true); gab_signal_give(&s->ticked); gab_sound_leave(u->gate); } }
    gab_pa.threaded_mainloop_signal(u->p.loop, 0);
}
static void name_sink(pa_context *c, const pa_sink_info *i, int end, void *v) { (void)c; unit *u = v; if (!end && i) { copy(u->name, sizeof u->name, i->name); u->rate = i->sample_spec.rate; } if (end) gab_pa.threaded_mainloop_signal(u->p.loop, 0); }
static void name_source(pa_context *c, const pa_source_info *i, int end, void *v) { (void)c; unit *u = v; if (!end && i) copy(u->name, sizeof u->name, i->name); if (end) gab_pa.threaded_mainloop_signal(u->p.loop, 0); }
static bool stream_ready(unit *u, pa_stream *st) {
    pa_stream_state_t is; while ((is = gab_pa.stream_get_state(st)) != PA_STREAM_READY) { if (is == PA_STREAM_FAILED || is == PA_STREAM_TERMINATED) return false; gab_pa.threaded_mainloop_wait(u->p.loop); }
    return true;
}
static void p_dispose(gab_sound *s) {
    unit *u = s->unit; gab_pa.threaded_mainloop_lock(u->p.loop); pa_stream *all[2] = { u->play, u->record };
    for (int i = 0; i < 2; i++) if (all[i]) { gab_pa.stream_set_state_callback(all[i], NULL, NULL); gab_pa.stream_set_write_callback(all[i], NULL, NULL); gab_pa.stream_set_read_callback(all[i], NULL, NULL); gab_pa.stream_disconnect(all[i]); gab_pa.stream_unref(all[i]); }
    gab_pa.threaded_mainloop_unlock(u->p.loop); gab_pulse_close(&u->p); free(u); s->unit = NULL;
}
static void cork(gab_sound *s, int on) {
    unit *u = s->unit; gab_pa.threaded_mainloop_lock(u->p.loop); pa_stream *all[2] = { u->play, u->record };
    for (int i = 0; i < 2; i++) if (all[i]) { pa_operation *o = gab_pa.stream_cork(all[i], on, NULL, NULL); if (o) gab_pa.operation_unref(o); }
    gab_pa.threaded_mainloop_unlock(u->p.loop);
}
static void p_stop(gab_sound *s) { cork(s, 1); }
static int32_t p_start(gab_sound *s) { cork(s, 0); return 0; }
static int32_t p_open(gab_sound *s, int32_t *system_error) {
    const gab_sound_config *c = &s->config; bool voice = c->mode == GAB_SOUND_VOICE; unit *u = calloc(1, sizeof *u); if (!u) return GAB_NO_MEMORY;
    u->gate = s->gate; int32_t rc = gab_pulse_open(&u->p, system_error); if (rc) { free(u); return rc; }
    s->unit = u; gab_pa.threaded_mainloop_lock(u->p.loop);
    pa_sample_spec out = { PA_SAMPLE_FLOAT32NE, RATE, (uint8_t)c->out_channels }, in = { PA_SAMPLE_FLOAT32NE, RATE, 1 }; rc = GAB_NO_DEVICE;
    /* A chosen device that goes away ends the stream, so that the call can say so and take the preferred one. Without a choice the
     * server moves the stream by itself. */
    pa_stream_flags_t flags = PA_STREAM_START_CORKED | PA_STREAM_ADJUST_LATENCY;
    pa_buffer_attr play = { .maxlength = (uint32_t)-1, .tlength = (uint32_t)(2 * c->callback_frames * c->out_channels * sizeof(float)), .prebuf = 0, .minreq = (uint32_t)(c->callback_frames * c->out_channels * sizeof(float)), .fragsize = (uint32_t)-1 };
    pa_buffer_attr record = { .maxlength = (uint32_t)-1, .tlength = (uint32_t)-1, .prebuf = (uint32_t)-1, .minreq = (uint32_t)-1, .fragsize = (uint32_t)(c->callback_frames * sizeof(float)) };
    if (gab_pulse_done(&u->p, c->speaker ? gab_pa.context_get_sink_info_by_index(u->p.context, c->speaker - 1, name_sink, u) : gab_pa.context_get_sink_info_by_name(u->p.context, "@DEFAULT_SINK@", name_sink, u)) && u->name[0]) {
        s->device_rate = u->rate; u->play = gab_pa.stream_new(u->p.context, "Call", &out, NULL);
        if (u->play) {
            gab_pa.stream_set_state_callback(u->play, on_stream, u); gab_pa.stream_set_write_callback(u->play, on_write, u);
            if (!gab_pa.stream_connect_playback(u->play, c->speaker ? u->name : NULL, &play, flags | (c->speaker ? PA_STREAM_DONT_MOVE : 0), NULL, NULL) && stream_ready(u, u->play)) rc = GAB_OK;
        }
    }
    if (!rc && voice) {
        rc = GAB_NO_DEVICE; u->name[0] = 0;
        if (gab_pulse_done(&u->p, c->microphone ? gab_pa.context_get_source_info_by_index(u->p.context, c->microphone - 1, name_source, u) : gab_pa.context_get_source_info_by_name(u->p.context, "@DEFAULT_SOURCE@", name_source, u)) && u->name[0] && (u->record = gab_pa.stream_new(u->p.context, "Microphone", &in, NULL))) {
            gab_pa.stream_set_state_callback(u->record, on_stream, u); gab_pa.stream_set_read_callback(u->record, on_read, u);
            if (!gab_pa.stream_connect_record(u->record, c->microphone ? u->name : NULL, &record, flags | (c->microphone ? PA_STREAM_DONT_MOVE : 0)) && stream_ready(u, u->record)) rc = GAB_OK;
        }
    }
    if (!rc) { const pa_buffer_attr *is = gab_pa.stream_get_buffer_attr(u->play); s->device_frames = is->minreq / (uint32_t)(c->out_channels * sizeof(float)); s->latency_frames = is->tlength / (uint32_t)(c->out_channels * sizeof(float)); }
    else { *system_error = gab_pa.context_errno(u->p.context); if (*system_error == PA_ERR_ACCESS) rc = GAB_DENIED; }
    gab_pa.threaded_mainloop_unlock(u->p.loop);
    if (rc) p_dispose(s);
    return rc;
}
const gab_sound_driver gab_system_sound = { p_open, p_start, p_stop, p_dispose, p_list, false };
bool gab_is_realtime(void) { int how = sched_getscheduler(0) & ~SCHED_RESET_ON_FORK; return how == SCHED_FIFO || how == SCHED_RR; }
uint32_t gab_sound_can(void) { return 0; }
