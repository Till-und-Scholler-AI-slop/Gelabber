/* Cameras through Video4Linux, screens and windows through the portal of the desktop and PipeWire, and with them the sound of
 * the other programs. GStreamer brings the pictures into the size and rate that was asked for. */
#include "gab_gst.h"
#include "gab_portal.h"
#include "gab_programs.h"
#include <stdio.h>
#include <unistd.h>

static gab_table captures = GAB_TABLE_INIT(6);
static _Atomic bool numbers;
void gab_stand_in_pictures(uint32_t on) { atomic_store(&numbers, on); }

/* ---- cameras ---- */
#define CAMERA 0x10000                /* the handle of /dev/video0 */
static bool line(const char *path, char *out, size_t cap) {
    FILE *f = fopen(path, "r"); if (!f) return false;
    bool ok = fgets(out, (int)cap, f) != NULL; fclose(f); if (ok) out[strcspn(out, "\n")] = 0;
    return ok;
}
static size_t cameras(gab_device *out, size_t n) {
    size_t k = 0;
    for (uint32_t i = 0; i < 64 && k < n; i++) {
        /* A camera has several devices, and the first gives the pictures. */
        char path[96], at[8], link[256]; snprintf(path, sizeof path, "/sys/class/video4linux/video%u/index", i); if (!line(path, at, sizeof at) || strcmp(at, "0")) continue;
        gab_device *d = &out[k]; *d = (gab_device){ .id = CAMERA + i, .kind = GAB_CAMERA, .preferred = !k };
        snprintf(path, sizeof path, "/sys/class/video4linux/video%u/name", i); if (!line(path, d->name, sizeof d->name)) snprintf(d->name, sizeof d->name, "Camera %u", i + 1);
        /* The place on the bus stays the same after a restart, the number does not. */
        snprintf(path, sizeof path, "/sys/class/video4linux/video%u/device", i); ssize_t len = readlink(path, link, sizeof link - 1); link[len > 0 ? len : 0] = 0; const char *last = strrchr(link, '/');
        snprintf(d->key, sizeof d->key, "%.60s %.60s", last ? last + 1 : "", d->name); k++;
    }
    return k;
}
int32_t gab_sound_devices(gab_device *out, size_t n);
int32_t gab_device_list(gab_device *out, size_t n) { int32_t sounds = gab_sound_devices(out, n); if (sounds < 0) sounds = 0; return sounds + (int32_t)cameras(out + sounds, n - (size_t)sounds); }

static bool has_pipewire(void) { static const char *const part[] = { "pipewiresrc", NULL }; return gab_gst_first(part) != NULL; }

/* ---- what the person chose in the dialog ---- */
/* It stays as long as a capture shows it, so that another one can take it over in another size. The desktop says that
 * something is shared until the last one lets go. */
typedef struct { uint32_t id, holders; bool waits; gab_shared *shared; } choice;
static struct { gab_mutex lock; choice of[8]; uint32_t last; } chosen = { .lock = GAB_MUTEX_INIT };
static void let_choice_go(choice *c) { if (--c->holders) return; if (c->shared) gab_shared_close(c->shared); *c = (choice){ 0 }; }
static void forget_waiting(void) { for (int i = 0; i < 8; i++) if (chosen.of[i].waits) { chosen.of[i].waits = false; let_choice_go(&chosen.of[i]); } }
static choice *take_choice(uint32_t id) {
    choice *found = NULL; gab_mutex_take(&chosen.lock);
    for (int i = 0; i < 8; i++) if (chosen.of[i].id == id && chosen.of[i].holders) { found = &chosen.of[i]; if (found->waits) found->waits = false; else found->holders++; }
    gab_mutex_give(&chosen.lock); return found;
}
static void give_choice(choice *c) { gab_mutex_take(&chosen.lock); let_choice_go(c); gab_mutex_give(&chosen.lock); }
int32_t gab_screen_allowed(void) { return 1; }
int32_t gab_ask_for(uint32_t what) { (void)what; return 0; }
int32_t gab_screen_list(uint32_t which, gab_source *out, size_t n) { (void)which; (void)out; (void)n; return GAB_NOT_SUPPORTED; }
int32_t gab_screen_pick(gab_source *out) {
    gab_shared *s = NULL; bool window = false; *out = (gab_source){ 0 };
    int32_t rc = atomic_load(&numbers) ? GAB_OK : has_pipewire() ? gab_portal_ask(&s, &out->width, &out->height, &window) : GAB_NOT_SUPPORTED; if (rc) return rc;
    if (!s) { out->width = 1280; out->height = 720; }
    gab_mutex_take(&chosen.lock); forget_waiting(); choice *free_one = NULL; for (int i = 0; i < 8; i++) if (!chosen.of[i].holders) free_one = &chosen.of[i];
    if (free_one) *free_one = (choice){ .id = out->id = ++chosen.last, .holders = 1, .waits = true, .shared = s };
    gab_mutex_give(&chosen.lock); out->kind = window; if (!free_one && s) gab_shared_close(s);
    return free_one ? GAB_OK : GAB_NO_MEMORY;
}

void gab_screen_pick_end(void) { gab_portal_stop(); gab_mutex_take(&chosen.lock); forget_waiting(); gab_mutex_give(&chosen.lock); }

/* ---- captures ---- */
typedef struct { gab_chain chain; choice *of; gab_mutex hearing; gab_programs_sound *sound; _Atomic uint64_t delivered, idle; } capture;
static void capture_free(capture *c) { gab_programs_close(c->sound); gab_chain_close(&c->chain); if (c->of) give_choice(c->of); free(c); }
uint32_t gab_capture_open(gab_capture_config *c, int32_t *error, int32_t *system_error) {
    *system_error = 0; *error = GAB_BAD_ARGUMENT; if (!c->fps || !c->width || !c->height || (c->width | c->height) & 1) return 0;
    capture *k = calloc(1, sizeof *k); if (!k) { *error = GAB_NO_MEMORY; return 0; }
    k->hearing = (gab_mutex)GAB_MUTEX_INIT;
    char from[512], text[1024]; bool camera = c->from == GAB_FROM_CAMERA; *error = GAB_NO_DEVICE;
    if (atomic_load(&numbers)) snprintf(from, sizeof from, "videotestsrc is-live=true pattern=ball ! video/x-raw,width=1280,height=720,framerate=60/1");
    else if (camera) {
        gab_device all[16]; size_t n = cameras(all, 16); uint32_t id = c->source; if (!id && n) id = all[0].id;
        bool there = false; for (size_t i = 0; i < n; i++) there |= all[i].id == id;
        if (!there) { capture_free(k); return 0; }
        /* Up to this size, and first of all as fast as asked for; else whatever it has. */
        snprintf(from, sizeof from, "v4l2src device=/dev/video%u ! capsfilter caps=\"video/x-raw,width=[1,%u],height=[1,%u],framerate=[%u/1,240/1];image/jpeg,width=[1,%u],height=[1,%u],framerate=[%u/1,240/1];video/x-raw;image/jpeg\" ! decodebin",
                 id - CAMERA, c->width, c->height, c->fps, c->width, c->height, c->fps);
    } else {
        k->of = take_choice(c->source); if (!k->of || !k->of->shared) { capture_free(k); return 0; }
        /* A screen on which nothing moves gives no pictures; the last one again shows that it is still there. */
        snprintf(from, sizeof from, "pipewiresrc fd=%d path=%u do-timestamp=true keepalive-time=1000 resend-last=true", gab_shared_fd(k->of->shared), gab_shared_node(k->of->shared));
    }
    snprintf(text, sizeof text, "%s ! videorate drop-only=true max-rate=%u ! videoconvert ! videoscale add-borders=true ! video/x-raw,format=NV12,width=%u,height=%u,pixel-aspect-ratio=1/1,colorimetry=bt709 ! appsink name=out sync=false max-buffers=1 drop=true",
             from, c->fps, c->width, c->height);
    *error = GAB_NOT_SUPPORTED; if (!gab_chain_open(&k->chain, text)) { capture_free(k); return 0; }
    /* Without sound the pictures go on. */
    if (c->sound == GAB_HEAR_ALL && !camera) k->sound = gab_programs_listen(NULL);
    uint32_t id = gab_table_put(&captures, k); *error = id ? GAB_OK : GAB_NO_MEMORY; if (!id) capture_free(k);
    return id;
}
int32_t gab_capture_next(uint32_t id, gab_picture *p, uint32_t timeout_ms) {
    capture *c = gab_table_use(&captures, id); if (!c) return GAB_BAD_HANDLE; int32_t rc = GAB_TIMEOUT;
    /* The bar of the desktop has a button to stop it. */
    if (c->of && gab_shared_over(c->of->shared)) { gab_table_done(&captures, id); return GAB_NO_DEVICE; }
    GstSample *s = gab_gst.gst_app_sink_try_pull_sample(GST_APP_SINK(c->chain.out), (GstClockTime)timeout_ms * 1000000);
    if (s) {
        gab_picture_data *f = gab_chain_picture(s, GAB_NV12); uint32_t frame = f ? gab_frame_wrap(f) : 0; gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(s));
        if (frame) { *p = (gab_picture){ .pts_us = (int64_t)gab_clock_us(), .frame = frame }; atomic_fetch_add(&c->delivered, 1); }
        rc = frame ? GAB_OK : GAB_NO_MEMORY;
    } else if (gab_chain_broke(&c->chain)) rc = GAB_NO_DEVICE;   /* unplugged, or the window was closed */
    else atomic_fetch_add(&c->idle, 1);
    gab_table_done(&captures, id); return rc;
}
int32_t gab_capture_sound(uint32_t id, float *stereo, size_t n) {
    capture *c = gab_table_use(&captures, id); if (!c) return GAB_BAD_HANDLE;
    gab_mutex_take(&c->hearing); int32_t got = c->sound ? gab_programs_read(c->sound, stereo, n) : 0; gab_mutex_give(&c->hearing); gab_table_done(&captures, id); return got;
}
int32_t gab_capture_hear(uint32_t id, const char *app, size_t n) {
    capture *c = gab_table_use(&captures, id); if (!c) return GAB_BAD_HANDLE;
    char name[128] = ""; if (n < sizeof name) memcpy(name, app, n); gab_programs_sound *new = gab_programs_listen(name[0] ? name : NULL);
    gab_mutex_take(&c->hearing); gab_programs_sound *old = c->sound; c->sound = new; gab_mutex_give(&c->hearing); gab_programs_close(old); gab_table_done(&captures, id); return !new ? GAB_NOT_SUPPORTED : GAB_OK;
}
int32_t gab_capture_get_stats(uint32_t id, gab_capture_stats *s) {
    capture *c = gab_table_use(&captures, id); if (!c) return GAB_BAD_HANDLE;
    *s = (gab_capture_stats){ .delivered = c->delivered, .idle = c->idle }; gab_table_done(&captures, id); return GAB_OK;
}
int32_t gab_capture_close(uint32_t id) { capture *c = gab_table_take(&captures, id); if (!c) return GAB_BAD_HANDLE; capture_free(c); return GAB_OK; }
