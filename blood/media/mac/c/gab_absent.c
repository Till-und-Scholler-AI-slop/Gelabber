/* What is missing on Windows still: cameras, the capture of a screen, and the codecs for pictures. */
#if defined(_WIN32)
#include "gab_host.h"
#define NO { return GAB_NOT_SUPPORTED; }
#define NONE { *error = GAB_NOT_SUPPORTED; return 0; }
int32_t gab_sound_devices(gab_device *out, size_t n);
int32_t gab_device_list(gab_device *out, size_t n) { return gab_sound_devices(out, n); }
int32_t gab_ask_for(uint32_t what) { (void)what; return 0; }
uint32_t gab_video_can(uint32_t codec) { (void)codec; return 0; }
uint32_t gab_encoder_open(gab_video_config *c, int32_t *error, int32_t *system_error) { (void)c; *system_error = 0; NONE }
int32_t gab_encoder_push(uint32_t id, uint32_t frame, int64_t pts_us, uint32_t key) { (void)id; (void)frame; (void)pts_us; (void)key; NO }
int32_t gab_encoder_next(uint32_t id, uint8_t *out, size_t cap, gab_packet *p, uint32_t timeout_ms) { (void)id; (void)out; (void)cap; (void)p; (void)timeout_ms; NO }
int32_t gab_encoder_bitrate(uint32_t id, uint32_t bits_per_second) { (void)id; (void)bits_per_second; NO }
int32_t gab_encoder_close(uint32_t id) { (void)id; NO }
uint32_t gab_decoder_open(uint32_t codec, uint32_t format, int32_t *error) { (void)codec; (void)format; NONE }
int32_t gab_decoder_push(uint32_t id, const uint8_t *data, size_t n, int64_t pts_us) { (void)id; (void)data; (void)n; (void)pts_us; NO }
int32_t gab_decoder_next(uint32_t id, gab_picture *p, uint32_t timeout_ms) { (void)id; (void)p; (void)timeout_ms; NO }
int32_t gab_decoder_close(uint32_t id) { (void)id; NO }
int32_t gab_screen_allowed(void) { return 0; }
int32_t gab_screen_list(uint32_t which, gab_source *out, size_t n) { (void)which; (void)out; (void)n; NO }
int32_t gab_screen_pick(gab_source *out) { (void)out; NO }
void gab_screen_pick_end(void) {}
int32_t gab_capture_hear(uint32_t id, const char *app, size_t n) { (void)id; (void)app; (void)n; NO }
uint32_t gab_capture_open(gab_capture_config *c, int32_t *error, int32_t *system_error) { *system_error = 0; *error = c->fps && c->width && c->height ? GAB_NOT_SUPPORTED : GAB_BAD_ARGUMENT; return 0; }
int32_t gab_capture_next(uint32_t id, gab_picture *p, uint32_t timeout_ms) { (void)id; (void)p; (void)timeout_ms; NO }
int32_t gab_capture_sound(uint32_t id, float *stereo, size_t n) { (void)id; (void)stereo; (void)n; NO }
int32_t gab_capture_get_stats(uint32_t id, gab_capture_stats *s) { (void)id; (void)s; NO }
int32_t gab_capture_close(uint32_t id) { (void)id; NO }
#endif
