/* What a system without a host for calls answers. `media.host.Absent` stands before it, so nobody hears it; the program
 * only has to link there. */
#if !defined(__APPLE__)
#include "gab_host.h"
#define NO { return GAB_NOT_SUPPORTED; }
#define NONE { *error = GAB_NOT_SUPPORTED; return 0; }
int32_t gab_device_list(gab_device *out, size_t n) { (void)out; (void)n; return 0; }
uint32_t gab_sound_open(gab_sound_config *c, int32_t *error, int32_t *system_error) { (void)c; *system_error = 0; NONE }
int32_t gab_sound_write(uint32_t id, const float *pcm, size_t n) { (void)id; (void)pcm; (void)n; NO }
int32_t gab_sound_read(uint32_t id, float *pcm, size_t n) { (void)id; (void)pcm; (void)n; NO }
int32_t gab_sound_wait(uint32_t id, uint32_t readable, uint32_t writable, uint32_t timeout_ms) { (void)id; (void)readable; (void)writable; (void)timeout_ms; NO }
int32_t gab_sound_get_stats(uint32_t id, gab_sound_stats *s) { (void)id; (void)s; NO }
int32_t gab_sound_close(uint32_t id) { (void)id; NO }
uint32_t gab_frame_new(uint32_t width, uint32_t height, uint32_t format, int32_t *error) { (void)width; (void)height; (void)format; NONE }
int32_t gab_frame_pattern(uint32_t id, uint32_t step) { (void)id; (void)step; NO }
int32_t gab_frame_pixel(uint32_t id, uint32_t x, uint32_t y, uint32_t *bgra) { (void)id; (void)x; (void)y; (void)bgra; NO }
int32_t gab_frame_size(uint32_t id, uint32_t *width, uint32_t *height, uint32_t *format) { (void)id; (void)width; (void)height; (void)format; NO }
uint64_t gab_frame_native(uint32_t id) { (void)id; return 0; }
int32_t gab_frame_drop(uint32_t id) { (void)id; NO }
uint32_t gab_frames_alive(void) { return 0; }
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
uint64_t gab_clock_us(void) { return 0; }
int32_t gab_screen_allowed(void) { return 0; }
int32_t gab_screen_list(uint32_t which, gab_source *out, size_t n) { (void)which; (void)out; (void)n; NO }
uint32_t gab_capture_open(gab_capture_config *c, int32_t *error, int32_t *system_error) { (void)c; *system_error = 0; NONE }
int32_t gab_capture_next(uint32_t id, gab_picture *p, uint32_t timeout_ms) { (void)id; (void)p; (void)timeout_ms; NO }
int32_t gab_capture_sound(uint32_t id, float *stereo, size_t n) { (void)id; (void)stereo; (void)n; NO }
int32_t gab_capture_get_stats(uint32_t id, gab_capture_stats *s) { (void)id; (void)s; NO }
int32_t gab_capture_close(uint32_t id) { (void)id; NO }
#endif
