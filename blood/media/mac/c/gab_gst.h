/* GStreamer: what the Linux systems have in common for codecs, cameras and the pictures of the desktop. It is loaded when
 * the first picture is needed, so the program starts without it. A chain of its parts is written as text. */
#ifndef GAB_GST_H
#define GAB_GST_H
#include "gab_picture.h"
#include <gst/app/gstappsink.h>
#include <gst/app/gstappsrc.h>
#include <gst/gst.h>

#define GAB_GST_CALLS(X) X(gst_init_check) X(gst_parse_launch) X(gst_bin_get_by_name) X(gst_element_set_state) X(gst_element_get_bus) \
    X(gst_element_send_event) X(gst_bus_timed_pop_filtered) X(gst_object_unref) X(gst_mini_object_unref) X(gst_buffer_new_allocate) X(gst_buffer_fill) \
    X(gst_buffer_map) X(gst_buffer_unmap) X(gst_sample_get_buffer) X(gst_sample_get_caps) X(gst_caps_get_structure) X(gst_caps_from_string) X(gst_structure_get_int) \
    X(gst_structure_new_empty) X(gst_event_new_custom) X(gst_element_factory_find) X(gst_sample_get_segment) X(gst_segment_to_running_time) \
    X(gst_segment_to_stream_time) X(gst_element_query_duration) X(gst_element_seek_simple) X(gst_message_parse_error) X(gst_core_error_quark) \
    X(gst_message_get_structure) X(gst_structure_to_string)
#define GAB_APP_CALLS(X) X(gst_app_src_push_buffer) X(gst_app_src_set_caps) X(gst_app_sink_try_pull_sample) X(gst_app_sink_is_eos)
#define GAB_GLIB_CALLS(X) X(g_object_set) X(g_clear_error) X(g_free)
typedef struct {
#define DECLARE(name) __typeof__(&name) name;
    GAB_GST_CALLS(DECLARE) GAB_APP_CALLS(DECLARE) GAB_GLIB_CALLS(DECLARE)
#undef DECLARE
} gab_gst_calls;
extern gab_gst_calls gab_gst;
bool gab_gst_load(void);
/* The first of these parts that is installed and has a device to work on, or NULL. The list ends with NULL. */
const char *gab_gst_first(const char *const *parts);

/* A chain that runs. `in` takes pictures or packets, `out` gives them; either may be missing. */
typedef struct { GstElement *all, *in, *out, *coder; } gab_chain;
bool gab_chain_open(gab_chain *c, const char *text);
/* The same in two steps, for a chain whose parts have to be told something first. */
bool gab_chain_make(gab_chain *c, const char *text);
bool gab_chain_run(gab_chain *c);
void gab_chain_close(gab_chain *c);
/* Whether something in it broke or came to its end. */
bool gab_chain_broke(gab_chain *c);
/* When what is in a sample went in. */
int64_t gab_chain_pts(GstSample *s);
/* The picture in a sample: BGRA, or NV12. */
gab_picture_data *gab_chain_picture(GstSample *s, uint32_t format);
#endif
