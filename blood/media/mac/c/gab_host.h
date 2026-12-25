/* The C ABI between Blood and a platform media host. Same functions on every platform.
 *
 * Rules: every object is a generation-tagged integer handle, 0 is never valid, and a stale handle
 * answers GAB_BAD_HANDLE. No callback ever enters Blood: system threads put data into rings and
 * queues owned here, and Blood takes it out with calls that may block for at most `timeout_ms`. */
#ifndef GAB_HOST_H
#define GAB_HOST_H
#include <stddef.h>
#include <stdint.h>

enum { GAB_OK = 0, GAB_BAD_HANDLE = -1, GAB_NO_MEMORY = -2, GAB_NOT_SUPPORTED = -3, GAB_NO_DEVICE = -4,
       GAB_DENIED = -5, GAB_TOO_SMALL = -6, GAB_TIMEOUT = -7, GAB_BAD_ARGUMENT = -8, GAB_NOT_RESPONDING = -9 };

/* ---- devices ---- */
enum { GAB_MICROPHONE = 0, GAB_SPEAKER = 1, GAB_CAMERA = 2 };
typedef struct { uint32_t id, kind, preferred, bare; char name[112], key[128]; } gab_device;
int32_t  gab_device_list(gab_device *out, size_t n);

/* ---- sound ---- */
enum { GAB_CAN_BARE = 1, GAB_CAN_ALL_ECHO = 2 };
uint32_t gab_sound_can(void);             /* bits of the above; `gab_device.bare` says which microphone */
enum { GAB_SOUND_VOICE = 0,     /* microphone and speaker through the system's echo cancellation, or past it with `raw` */
       GAB_SOUND_OUTPUT = 1,    /* speaker only */
       GAB_SOUND_LOOPBACK = 2 };/* speaker clock; what is played comes back as captured, speaker silent */
typedef struct { uint32_t mode, microphone, speaker, out_channels, callback_frames, ring_frames, raw;
                 uint32_t bare,   /* the microphone without the effects of Windows and its driver, where it can */
                 all_echo;        /* takes out what every program plays, where the system tells it (Windows) */
} gab_sound_config;
typedef struct { uint64_t callbacks, played, captured, underrun, overrun, busiest_ns;
                 uint32_t device_rate, device_frames, latency_frames, realtime;
                 uint32_t bare, all_echo; } gab_sound_stats;   /* what of the two the device agreed to */
uint32_t gab_sound_open(gab_sound_config *c, int32_t *error, int32_t *system_error);
int32_t  gab_sound_write(uint32_t id, const float *pcm, size_t n);      /* samples taken */
int32_t  gab_sound_read(uint32_t id, float *pcm, size_t n);             /* samples given */
int32_t  gab_sound_heard(uint32_t id, float *mono, size_t n);            /* what was played meanwhile, or GAB_NOT_SUPPORTED where the system takes the echo out */
int32_t  gab_sound_wait(uint32_t id, uint32_t readable, uint32_t writable, uint32_t timeout_ms);
int32_t  gab_sound_get_stats(uint32_t id, gab_sound_stats *s);
int32_t  gab_sound_close(uint32_t id);

/* ---- pictures ---- */
enum { GAB_BGRA = 0, GAB_NV12 = 1 };
uint32_t gab_frame_new(uint32_t width, uint32_t height, uint32_t format, int32_t *error);
int32_t  gab_frame_pattern(uint32_t id, uint32_t step);
int32_t  gab_frame_pixel(uint32_t id, uint32_t x, uint32_t y, uint32_t *bgra);  /* NV12: y | u<<8 | v<<16 */
int32_t  gab_frame_size(uint32_t id, uint32_t *width, uint32_t *height, uint32_t *format);
uint64_t gab_frame_native(uint32_t id);   /* CVPixelBufferRef, borrowed: valid until gab_frame_drop */
int32_t  gab_frame_drop(uint32_t id);
uint32_t gab_frame_share(uint32_t id);    /* another handle to the same picture, 0 when there is none */
int32_t  gab_frame_read(uint32_t id, uint32_t mirrored, uint8_t *bgra, size_t n);
/* Fills a BGRA picture from rows without a gap. */
int32_t gab_frame_write(uint32_t id, const uint8_t *in, size_t n);
enum { GAB_ASK_MICROPHONE = 0, GAB_ASK_CAMERA = 1, GAB_ASK_SCREEN = 2 };
int32_t  gab_ask_for(uint32_t what);      /* 1 while the system waits for the person's answer */
uint32_t gab_frames_alive(void);

/* ---- video ---- */
enum { GAB_H264 = 0, GAB_HEVC = 1, GAB_AV1 = 2, GAB_VP9 = 3, GAB_VP8 = 4 };
/* spares: nothing builds on every second picture, where the encoder can do that. A packet says whether it is one. */
typedef struct { uint32_t codec, width, height, fps, bitrate, low_latency, software, spares; } gab_video_config;
typedef struct { int64_t pts_us; uint32_t len, key, encode_us, spare; } gab_packet;   /* len 0: the encoder left this frame out to keep the bitrate */
typedef struct { int64_t pts_us, age_us; uint32_t frame, decode_us; } gab_picture;   /* age: since a camera or screen saw it */
enum { GAB_SHOWS = 1, GAB_CODES = 2 /* on the processor */, GAB_CODES_IN_HARDWARE = 4 };
uint32_t gab_video_can(uint32_t codec);   /* bits of the above */
uint32_t gab_encoder_open(gab_video_config *c, int32_t *error, int32_t *system_error);
int32_t  gab_encoder_push(uint32_t id, uint32_t frame, int64_t pts_us, uint32_t key);
int32_t  gab_encoder_next(uint32_t id, uint8_t *out, size_t cap, gab_packet *p, uint32_t timeout_ms);
int32_t  gab_encoder_bitrate(uint32_t id, uint32_t bits_per_second);
int32_t  gab_encoder_close(uint32_t id);
uint32_t gab_decoder_open(uint32_t codec, uint32_t format, int32_t *error);
int32_t  gab_decoder_push(uint32_t id, const uint8_t *data, size_t n, int64_t pts_us);
int32_t  gab_decoder_next(uint32_t id, gab_picture *p, uint32_t timeout_ms);
int32_t  gab_decoder_close(uint32_t id);

/* ---- films and sound files, as far as the system reads them ---- */
/* One handle reads either the sound or the pictures of a file. All calls about it come from one thread and work there. */
enum { GAB_FILM_SOUND = 0, GAB_FILM_PICTURES = 1 };
typedef struct { int64_t length_us; uint32_t width, height; } gab_film_info;     /* upright; 0 for sound */
uint32_t gab_film_open(const char *path, size_t n, uint32_t part, gab_film_info *info, int32_t *error);   /* GAB_NO_DEVICE: the file has no such part; GAB_NOT_SUPPORTED: the system cannot read it */
int32_t  gab_film_sound(uint32_t id, float *stereo, size_t n);     /* samples given at 48 kHz, left and right in turn; 0 at the end */
int32_t  gab_film_picture(uint32_t id, gab_picture *p);            /* the next one, upright, with its place in the film; frame 0 at the end */
int32_t  gab_film_seek(uint32_t id, int64_t at_us);                /* what comes next begins there */
int32_t  gab_film_close(uint32_t id);

/* ---- screens, windows and cameras ---- */
enum { GAB_LIST_ALL = 0, GAB_LIST_OWN = 1 };
enum { GAB_FROM_DISPLAY = 0, GAB_FROM_WINDOW = 1, GAB_FROM_OWN_WINDOW = 2, GAB_FROM_CAMERA = 3 };
typedef struct { uint32_t id, kind, width, height; char title[112], app[128], program[112]; } gab_source;   /* kind: 0 display, 1 window. The program as in gab_program, where the system can give its sound alone */
enum { GAB_HEAR_NOTHING = 0, GAB_HEAR_ALL = 1 };
typedef struct { uint32_t source, from, width, height, fps, sound; } gab_capture_config;
typedef struct { uint64_t delivered, idle, replaced, sound_samples; int32_t stopped_with, reserved; } gab_capture_stats;
uint64_t gab_clock_us(void);
int32_t  gab_screen_allowed(void);                       /* never prompts */
int32_t  gab_screen_list(uint32_t which, gab_source *out, size_t n);
int32_t  gab_screen_pick(gab_source *out);               /* the system's own dialog, until it is answered: GAB_DENIED when closed; GAB_NOT_SUPPORTED: take the list */
void     gab_screen_pick_end(void);                     /* takes that dialog back, from any thread */
uint32_t gab_capture_open(gab_capture_config *c, int32_t *error, int32_t *system_error);
int32_t  gab_capture_next(uint32_t id, gab_picture *p, uint32_t timeout_ms);   /* newest only */
int32_t  gab_capture_sound(uint32_t id, float *stereo, size_t n);
int32_t  gab_capture_hear(uint32_t id, const char *app, size_t n);   /* from now on this program (as in gab_program), n 0 for all but ours */
int32_t  gab_capture_get_stats(uint32_t id, gab_capture_stats *s);
int32_t  gab_capture_close(uint32_t id);

/* ---- how loud the other programs are, where the system lets a program change it ---- */
#define GAB_PROGRAM_CHANNELS 8
typedef struct { uint32_t id, channels; float volumes[GAB_PROGRAM_CHANNELS];   /* linear */
                 char app[128], name[112], kept[128];   /* the program; what a person knows it as; what the system keeps the volume under */
} gab_program;
int32_t  gab_programs_list(gab_program *out, size_t n);
int32_t  gab_programs_volume(uint32_t id, float *volumes, size_t n);     /* channels */
int32_t  gab_programs_set(uint32_t id, const float *volumes, size_t n);
void     gab_programs_rest(void);                        /* nothing to do for a while */

/* ---- a stand-in for CoreAudio, so that tests open, hang and unplug without touching a device ---- */
typedef struct { uint32_t units, running, requests, late; } gab_stand_in_state;
void gab_stand_in(uint32_t deadline_ms);     /* from now on nothing in this process reaches CoreAudio */
void gab_stand_in_hang(uint32_t on);         /* the sound service answers nothing */
void gab_stand_in_rude(uint32_t on);         /* the device calls back once more after its stop */
void gab_stand_in_unplug(void);
void gab_stand_in_pictures(uint32_t on);     /* cameras and screens give a test picture */
int32_t gab_stand_in_settled(uint32_t timeout_ms);   /* waits until the device thread is idle */
void gab_stand_in_get(gab_stand_in_state *s);
#endif
