/* The calls of libpulse that the host uses, found at run time. */
#ifndef GAB_PULSE_H
#define GAB_PULSE_H
#include <pulse/pulseaudio.h>
#include <stdbool.h>
#include <stdint.h>

/* One per line, without `pa_`. */
#define GAB_PULSE_CALLS(X) \
    X(threaded_mainloop_new) \
    X(threaded_mainloop_free) \
    X(threaded_mainloop_start) \
    X(threaded_mainloop_stop) \
    X(threaded_mainloop_lock) \
    X(threaded_mainloop_unlock) \
    X(threaded_mainloop_wait) \
    X(threaded_mainloop_signal) \
    X(threaded_mainloop_get_api) \
    X(proplist_new) \
    X(proplist_free) \
    X(proplist_sets) \
    X(proplist_gets) \
    X(context_new_with_proplist) \
    X(context_set_state_callback) \
    X(context_connect) \
    X(context_disconnect) \
    X(context_unref) \
    X(context_errno) \
    X(context_get_state) \
    X(context_get_server_info) \
    X(context_get_sink_info_list) \
    X(context_get_sink_info_by_index) \
    X(context_get_sink_info_by_name) \
    X(context_get_source_info_list) \
    X(context_get_source_info_by_index) \
    X(context_get_source_info_by_name) \
    X(context_get_sink_input_info_list) \
    X(context_get_sink_input_info) \
    X(context_set_sink_input_volume) \
    X(context_set_subscribe_callback) \
    X(context_subscribe) \
    X(operation_get_state) \
    X(operation_unref) \
    X(stream_new) \
    X(stream_unref) \
    X(stream_get_state) \
    X(stream_get_sample_spec) \
    X(stream_get_buffer_attr) \
    X(stream_set_state_callback) \
    X(stream_set_write_callback) \
    X(stream_set_read_callback) \
    X(stream_set_monitor_stream) \
    X(stream_connect_playback) \
    X(stream_connect_record) \
    X(stream_disconnect) \
    X(stream_cork) \
    X(stream_write) \
    X(stream_peek) \
    X(stream_drop)
typedef struct {
#define HOLD(name) __typeof__(&pa_##name) name;
    GAB_PULSE_CALLS(HOLD)
#undef HOLD
} gab_pulse_calls;
extern gab_pulse_calls gab_pa;

typedef struct { pa_threaded_mainloop *loop; pa_context *context; } gab_pulse;
bool gab_pulse_load(void);
/* On the device thread: this may take as long as the server likes. */
int32_t gab_pulse_open(gab_pulse *p, int32_t *system_error);
void gab_pulse_close(gab_pulse *p);
bool gab_pulse_done(gab_pulse *p, pa_operation *o);
#endif
