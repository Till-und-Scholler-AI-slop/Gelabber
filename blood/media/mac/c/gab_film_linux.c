/* Films and sound files on Linux, read by whatever decoders GStreamer finds installed. */
#include "gab_gst.h"

static gab_table films = GAB_TABLE_INIT(8);
typedef struct { gab_chain chain; uint32_t part; bool lacks; GstSample *waits; float *pcm; size_t have, at; } film;
#define SOUND "filesrc name=in ! decodebin expose-all-streams=false caps=audio/x-raw(ANY) ! audioconvert ! audioresample ! audio/x-raw,format=F32LE,rate=48000,channels=2,layout=interleaved ! appsink name=out sync=false max-buffers=8"
/* Upright, in the colours that `gab_frame_read` knows, and not larger than a window shows. */
#define PICTURES "filesrc name=in ! decodebin expose-all-streams=false caps=video/x-raw(ANY) ! videoconvert ! videoflip video-direction=auto ! videoscale ! videoconvert ! " \
    "video/x-raw,format=NV12,colorimetry=bt709,width=[2,1920],height=[2,1920],pixel-aspect-ratio=1/1 ! appsink name=out sync=false max-buffers=3"

static void drop(film *f) { if (f->waits) gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(f->waits)); f->waits = NULL; f->have = f->at = 0; }
static void film_free(film *f) { drop(f); gab_chain_close(&f->chain); free(f->pcm); free(f); }
/* What broke. GStreamer says about a stream that is not there that a part for it is missing, and names the part only where
 * the file has a stream that nothing installed can decode. */
static int32_t broken(film *f) {
    GstBus *b = gab_gst.gst_element_get_bus(f->chain.all); int32_t rc = GAB_OK;
    for (GstMessage *m; !rc && (m = gab_gst.gst_bus_timed_pop_filtered(b, 0, GST_MESSAGE_ERROR | GST_MESSAGE_ELEMENT)); gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(m))) {
        const GstStructure *about = gab_gst.gst_message_get_structure(m);
        if (GST_MESSAGE_TYPE(m) == GST_MESSAGE_ELEMENT) { char *text = about ? gab_gst.gst_structure_to_string(about) : NULL; if (text && !strncmp(text, "missing-plugin", 14) && strstr(text, f->part == GAB_FILM_SOUND ? "\"audio/" : "\"video/")) f->lacks = true; gab_gst.g_free(text); continue; }
        GError *e = NULL; gab_gst.gst_message_parse_error(m, &e, NULL); rc = !f->lacks && e && e->domain == gab_gst.gst_core_error_quark() && e->code == GST_CORE_ERROR_MISSING_PLUGIN ? GAB_NO_DEVICE : GAB_NOT_SUPPORTED; gab_gst.g_clear_error(&e);
    }
    gab_gst.gst_object_unref(b); return rc;
}
/* The next sample. NULL with `*rc` 0 at the end. */
static GstSample *next(film *f, int32_t *rc) {
    *rc = GAB_OK; GstSample *s = f->waits; f->waits = NULL; if (s) return s;
    for (int i = 0; i < 100; i++) {
        if ((s = gab_gst.gst_app_sink_try_pull_sample(GST_APP_SINK(f->chain.out), 100 * GST_MSECOND))) return s;
        if ((*rc = broken(f)) || gab_gst.gst_app_sink_is_eos(GST_APP_SINK(f->chain.out))) return NULL;
    }
    *rc = GAB_TIMEOUT; return NULL;
}
uint32_t gab_film_open(const char *path, size_t n, uint32_t part, gab_film_info *info, int32_t *error) {
    *info = (gab_film_info){ 0 }; *error = GAB_NO_MEMORY; char *name = malloc(n + 1); film *f = calloc(1, sizeof *f); if (!name || !f) { free(name); free(f); return 0; }
    memcpy(name, path, n); name[n] = 0; f->part = part; *error = GAB_NOT_SUPPORTED;
    bool made = gab_chain_make(&f->chain, part == GAB_FILM_SOUND ? SOUND : PICTURES); if (made) gab_gst.g_object_set(f->chain.in, "location", name, NULL);
    free(name); if (!made || !gab_chain_run(&f->chain)) { film_free(f); return 0; }
    f->waits = next(f, error); if (!f->waits) { if (!*error) *error = GAB_NO_DEVICE; film_free(f); return 0; }
    gint64 length = 0; if (gab_gst.gst_element_query_duration(f->chain.all, GST_FORMAT_TIME, &length)) info->length_us = length / 1000;
    if (part == GAB_FILM_PICTURES) { int w = 0, h = 0; const GstStructure *about = gab_gst.gst_caps_get_structure(gab_gst.gst_sample_get_caps(f->waits), 0); gab_gst.gst_structure_get_int(about, "width", &w); gab_gst.gst_structure_get_int(about, "height", &h); info->width = (uint32_t)w; info->height = (uint32_t)h; }
    uint32_t id = gab_table_put(&films, f); if (!id) { *error = GAB_NO_MEMORY; film_free(f); } return id;
}
static film *use(uint32_t id, uint32_t part) { film *f = gab_table_use(&films, id); if (f && f->part != part) { gab_table_done(&films, id); return NULL; } return f; }
int32_t gab_film_sound(uint32_t id, float *stereo, size_t n) {
    film *f = use(id, GAB_FILM_SOUND); if (!f) return GAB_BAD_HANDLE; size_t got = 0; int32_t rc = GAB_OK;
    while (got < n) {
        if (f->at == f->have) {
            f->at = f->have = 0; GstSample *s = next(f, &rc); if (!s) break;
            GstBuffer *b = gab_gst.gst_sample_get_buffer(s); GstMapInfo m;
            if (b && gab_gst.gst_buffer_map(b, &m, GST_MAP_READ)) { float *room = m.size ? realloc(f->pcm, m.size) : NULL; if (room) { f->pcm = room; memcpy(room, m.data, m.size); f->have = m.size / sizeof(float); } gab_gst.gst_buffer_unmap(b, &m); }
            gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(s)); continue;
        }
        size_t k = f->have - f->at; if (k > n - got) k = n - got;
        memcpy(stereo + got, f->pcm + f->at, k * sizeof(float)); f->at += k; got += k;
    }
    gab_table_done(&films, id); return got ? (int32_t)got : rc;
}
int32_t gab_film_picture(uint32_t id, gab_picture *p) {
    film *f = use(id, GAB_FILM_PICTURES); if (!f) return GAB_BAD_HANDLE; int32_t rc; *p = (gab_picture){ 0 }; GstSample *s = next(f, &rc);
    if (s) {
        /* A jump begins its own count, so the place in the film is not the time since the start. */
        p->pts_us = (int64_t)(gab_gst.gst_segment_to_stream_time(gab_gst.gst_sample_get_segment(s), GST_FORMAT_TIME, GST_BUFFER_PTS(gab_gst.gst_sample_get_buffer(s))) / 1000);
        gab_picture_data *d = gab_chain_picture(s, GAB_NV12); if (!d || !(p->frame = gab_frame_wrap(d))) rc = GAB_NO_MEMORY;
        gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(s));
    }
    gab_table_done(&films, id); return rc;
}
int32_t gab_film_seek(uint32_t id, int64_t at_us) {
    film *f = gab_table_use(&films, id); if (!f) return GAB_BAD_HANDLE; drop(f);
    bool ok = gab_gst.gst_element_seek_simple(f->chain.all, GST_FORMAT_TIME, GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE, (at_us < 0 ? 0 : at_us) * 1000); gab_table_done(&films, id); return ok ? GAB_OK : GAB_NOT_SUPPORTED;
}
int32_t gab_film_close(uint32_t id) { film *f = gab_table_take(&films, id); if (!f) return GAB_BAD_HANDLE; film_free(f); return GAB_OK; }
