/* What the sound of the host and the driver under it know of each other. The driver is the
 * one of the system (gab_sound_mac.m, gab_sound_linux.c, gab_sound_win.c) or a stand-in for tests (gab_stand_in.c). */
#ifndef GAB_SOUND_H
#define GAB_SOUND_H
#include "gab_common.h"
#include "gab_worker.h"

#define GAB_SOUND_SLICE 4096        /* most frames of one callback */
typedef struct {
    gab_ring play, capture, heard; gab_signal ticked; gab_sound_config config; float *scratch;
    _Atomic uint64_t callbacks, played, captured, underrun, overrun, busiest_ns; _Atomic uint32_t realtime;
    uint32_t device_rate, device_frames, latency_frames;
    /* The driver itself hands over what the loudspeaker plays, of all programs. */
    _Atomic bool hears_all; bool bare;
    /* `closing`: whoever waits leaves. `gone`: the device was pulled out or is no longer the preferred one. */
    _Atomic bool closing, gone;
    /* What the driver's callbacks get in place of a pointer, and what the driver keeps for itself. */
    uint32_t heard_reads, heard_least;   /* only for `gab_sound_heard` */
    uint32_t gate; void *unit; uint32_t microphone, speaker;
} gab_sound;

typedef struct {
    /* All of them run on the device thread. `open` prepares and leaves `unit` empty when it fails. */
    int32_t (*open)(gab_sound *s, int32_t *system_error);
    int32_t (*start)(gab_sound *s);
    void (*stop)(gab_sound *s);
    void (*dispose)(gab_sound *s);
    int32_t (*list)(gab_device *out, size_t n);
    /* The microphone comes without the echo of what we play. Where not, `gab_sound_heard` gives what it is made of. */
    bool cancels;
} gab_sound_driver;
extern const gab_sound_driver gab_system_sound;
extern _Atomic(const gab_sound_driver *) gab_driver;
extern gab_worker gab_sound_worker;

/* For the callbacks of a driver, on whatever thread they come: `NULL` when the sound was closed, and
 * then the callback plays silence and leaves. A pointer from `enter` is good until `leave`. */
gab_sound *gab_sound_enter(uint32_t gate);
void gab_sound_leave(uint32_t gate);
void gab_sound_render(gab_sound *s, float *out, uint32_t frames, bool *silent);
void gab_sound_captured(gab_sound *s, const float *pcm, uint32_t frames);
void gab_sound_plays(gab_sound *s, const float *mono, uint32_t frames);   /* with `hears_all` */
void gab_sound_ticked(gab_sound *s, uint64_t began_ns);
#endif
