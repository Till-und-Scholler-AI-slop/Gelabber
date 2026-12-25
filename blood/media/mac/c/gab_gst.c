#include "gab_gst.h"
#include <dlfcn.h>

gab_gst_calls gab_gst;
static pthread_once_t once = PTHREAD_ONCE_INIT; static bool loaded;
static void load(void) {
    void *gst = dlopen("libgstreamer-1.0.so.0", RTLD_NOW | RTLD_LOCAL), *app = dlopen("libgstapp-1.0.so.0", RTLD_NOW | RTLD_LOCAL), *glib = dlopen("libgobject-2.0.so.0", RTLD_NOW | RTLD_LOCAL); if (!gst || !app || !glib) return;
#define FROM(lib, name) if (!(gab_gst.name = (__typeof__(gab_gst.name))dlsym(lib, #name))) return;
#define GST(name) FROM(gst, name)
#define APP(name) FROM(app, name)
#define GLIB(name) FROM(glib, name)
    GAB_GST_CALLS(GST) GAB_APP_CALLS(APP) GAB_GLIB_CALLS(GLIB)
    loaded = gab_gst.gst_init_check(NULL, NULL, NULL);
}
bool gab_gst_load(void) { pthread_once(&once, load); return loaded; }
const char *gab_gst_first(const char *const *parts) {
    if (!gab_gst_load()) return NULL;
    /* The parts for a graphics card are only there when the card is. */
    for (; *parts; parts++) { GstElementFactory *f = gab_gst.gst_element_factory_find(*parts); if (f) { gab_gst.gst_object_unref(f); return *parts; } }
    return NULL;
}

void gab_chain_close(gab_chain *c) {
    if (c->all) gab_gst.gst_element_set_state(c->all, GST_STATE_NULL);
    GstElement *parts[4] = { c->in, c->out, c->coder, c->all }; for (int i = 0; i < 4; i++) if (parts[i]) gab_gst.gst_object_unref(parts[i]);
    *c = (gab_chain){ 0 };
}
bool gab_chain_make(gab_chain *c, const char *text) {
    *c = (gab_chain){ 0 }; if (!gab_gst_load()) return false;
    /* With a text that is half right it still answers with what it understood, and then a named part is missing. */
    c->all = gab_gst.gst_parse_launch(text, NULL); if (!c->all) return false;
    c->in = gab_gst.gst_bin_get_by_name(GST_BIN(c->all), "in"); c->out = gab_gst.gst_bin_get_by_name(GST_BIN(c->all), "out"); c->coder = gab_gst.gst_bin_get_by_name(GST_BIN(c->all), "coder");
    if (!c->out) gab_chain_close(c);
    return c->out != NULL;
}
bool gab_chain_run(gab_chain *c) {
    if (gab_gst.gst_element_set_state(c->all, GST_STATE_PLAYING) != GST_STATE_CHANGE_FAILURE) return true;
    gab_chain_close(c); return false;
}
bool gab_chain_open(gab_chain *c, const char *text) { return gab_chain_make(c, text) && gab_chain_run(c); }
bool gab_chain_broke(gab_chain *c) {
    GstBus *b = gab_gst.gst_element_get_bus(c->all); GstMessage *m = gab_gst.gst_bus_timed_pop_filtered(b, 0, GST_MESSAGE_ERROR | GST_MESSAGE_EOS);
    if (m) gab_gst.gst_mini_object_unref(GST_MINI_OBJECT_CAST(m));
    gab_gst.gst_object_unref(b); return m != NULL;
}
/* Some encoders count from a thousand hours on, so that nothing gets below zero; the segment says so. */
int64_t gab_chain_pts(GstSample *s) { return (int64_t)((gab_gst.gst_segment_to_running_time(gab_gst.gst_sample_get_segment(s), GST_FORMAT_TIME, GST_BUFFER_PTS(gab_gst.gst_sample_get_buffer(s))) + 500) / 1000); }
gab_picture_data *gab_chain_picture(GstSample *s, uint32_t format) {
    GstCaps *caps = gab_gst.gst_sample_get_caps(s); GstBuffer *b = gab_gst.gst_sample_get_buffer(s); int w = 0, h = 0; GstMapInfo m; if (!caps || !b) return NULL;
    const GstStructure *about = gab_gst.gst_caps_get_structure(caps, 0); if (!gab_gst.gst_structure_get_int(about, "width", &w) || !gab_gst.gst_structure_get_int(about, "height", &h)) return NULL;
    gab_picture_data *p = gab_picture_new((uint32_t)w, (uint32_t)h, format); if (!p) return NULL;
    if (!gab_gst.gst_buffer_map(b, &m, GST_MAP_READ)) { gab_picture_drop(p); return NULL; }
    /* GStreamer fills the rows of NV12 up to four bytes. */
    size_t from = format == GAB_NV12 ? (p->row + 3) & ~(size_t)3 : p->row, rows = p->size / p->row; bool fits = m.size >= from * rows;
    for (size_t y = 0; fits && y < rows; y++) memcpy(p->data + y * p->row, m.data + y * from, p->row);
    gab_gst.gst_buffer_unmap(b, &m); if (!fits) { gab_picture_drop(p); return NULL; }
    return p;
}
