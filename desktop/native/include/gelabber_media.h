/*
 * Gelabber native media core: C ABI over libmediasoupclient + libwebrtc.
 *
 * Only this C surface leaves the shared library. libwebrtc, libmediasoupclient
 * and Chromium's libc++ stay hidden inside it so they cannot clash with a
 * libstdc++ that the app or a driver loads into the same process. On Windows the
 * DLL links its own static C/C++ runtime for the same reason.
 *
 * Conventions
 * - All JSON is UTF-8 and uses mediasoup's own parameter shapes, the same the
 *   server speaks in media/src/protocol.rs (RtpCapabilities, RtpParameters,
 *   DtlsParameters, IceParameters, IceCandidate).
 * - Strings returned by gm_* must be released with gm_string_free.
 * - A NULL/negative result means failure; gm_last_error() then describes it
 *   for the calling thread until the next gm_* call on that thread.
 * - gm_transport_produce and gm_transport_consume block the calling thread
 *   until the matching events (CONNECT, PRODUCE) were answered with
 *   gm_transport_respond. Never call them from the thread that answers.
 * - CONNECT and PRODUCE are delivered on the thread that called
 *   gm_transport_produce or gm_transport_consume, before it blocks;
 *   CONNECTION_STATE on libwebrtc's signaling thread. The callback must not
 *   block and must not call back into gm_* synchronously.
 */
#ifndef GELABBER_MEDIA_H
#define GELABBER_MEDIA_H

#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32)
#  if defined(GM_BUILDING)
#    define GM_API __declspec(dllexport)
#  else
#    define GM_API __declspec(dllimport)
#  endif
#else
#  define GM_API __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define GM_ABI_VERSION 18

typedef struct gm_engine gm_engine;
typedef struct gm_device gm_device;
typedef struct gm_transport gm_transport;
typedef struct gm_source gm_source;
typedef struct gm_producer gm_producer;
typedef struct gm_consumer gm_consumer;
typedef struct gm_sound gm_sound;
typedef struct gm_programs gm_programs;
typedef struct gm_opus_encoder gm_opus_encoder;
typedef struct gm_opus_decoder gm_opus_decoder;
typedef struct gm_video_decoder gm_video_decoder;

typedef enum gm_direction {
  GM_SEND = 0,
  GM_RECV = 1,
} gm_direction;

typedef enum gm_event_kind {
  /* Transport needs `connect` on the server. json: DtlsParameters.
   * Answer with gm_transport_respond(request, "{}", NULL) or an error. */
  GM_EVENT_CONNECT = 1,
  /* Transport needs `produce` on the server.
   * json: {"kind":"audio|video","rtpParameters":{...},"appData":{...}}.
   * Answer with gm_transport_respond(request, "{\"id\":\"<producerId>\"}", NULL). */
  GM_EVENT_PRODUCE = 2,
  /* json: {"state":"new|checking|connected|completed|failed|disconnected|closed"} */
  GM_EVENT_CONNECTION_STATE = 3,
} gm_event_kind;

/* json is never null: a NUL-terminated string valid for the call. */
typedef void (*gm_event_fn)(void* user, gm_event_kind kind, uint64_t request, const char* json);

/* Library */
GM_API uint32_t gm_abi_version(void);
GM_API const char* gm_last_error(void);
GM_API void gm_string_free(char* s);
/* The "strong" microphone filter (processingMode "strong", GEL-28):
 * DeepFilterNet3, which the embedder brings (desktop/core builds it with
 * libDF and tract). Engines created afterwards use these functions; NULL, or
 * a filter missing one of them, leaves "strong" without a filter (RNNoise's
 * output, levels "strongFilter.state" "unavailable"). The functions must not
 * unwind into the core.
 * - create: builds a filter, on a thread of the core's own, never the audio
 *   thread; may take a second. NULL on failure, with a NUL-terminated reason
 *   in error (error_size bytes).
 * - reset: forgets the history, at the start of a new capture stream.
 * - process: one 10 ms mono block at 48 kHz, count (480) samples in -1..1,
 *   filtered in place; on the audio thread. 0, or negative on failure (the
 *   core then falls back to RNNoise's output).
 * - destroy: on any thread but the audio thread.
 * reset and process are never called at the same time for one filter. */
typedef struct gm_strong_filter {
  void* (*create)(char* error, size_t error_size);
  void (*reset)(void* filter);
  int (*process)(void* filter, float* samples, size_t count);
  void (*destroy)(void* filter);
} gm_strong_filter;
GM_API void gm_set_strong_filter(const gm_strong_filter* filter);
/* The camera's background effects (GEL-184), which the embedder brings
 * (desktop/background). Cameras opened afterwards use these functions; NULL,
 * or a filter missing one of them, makes gm_source_new_camera refuse a
 * "background". All three run on a thread of the camera's own, one at a time
 * for one filter, and must not unwind into the core.
 * - create: builds the effect of that name; may take a moment. NULL on
 *   failure, with a NUL-terminated reason in error (error_size bytes).
 * - process: one I420 picture from in to out, which do not overlap; three
 *   planes each, both chroma planes half the size, rounded up. 0, or anything
 *   else on failure (the camera then delivers no more pictures). */
typedef struct gm_background_filter {
  void* (*create)(const char* effect, char* error, size_t error_size);
  int (*process)(void* filter, int width, int height, const uint8_t* const in[3], const int in_stride[3],
                 uint8_t* const out[3], const int out_stride[3]);
  void (*destroy)(void* filter);
} gm_background_filter;
GM_API void gm_set_background_filter(const gm_background_filter* filter);
/* Route libwebrtc logs to stderr: 0 none, 1 error, 2 warning, 3 info, 4 verbose. */
GM_API void gm_set_log_level(int level);
/* With `on` not 0, encoders created from now on leave out the hardware ones:
 * H264 takes the system's software encoder, AV1 libaom. Without a software
 * H264 encoder H264 stays on the hardware. A running video follows when
 * another video starts or ends, as libwebrtc then creates its encoder anew.
 * Off by default; for every engine. */
GM_API void gm_set_software_video_encoding(int on);
/* The system's video codecs beside libwebrtc's own, as an engine would use
 * them: {"h264":{"encoder","hardwareEncoder","softwareEncoder","decoder",
 * "hardwareDecoder"},"av1":{...the same}}, the encoders and the decoder being
 * the GStreamer element (Linux) or the Media Foundation MFT's name (Windows),
 * or null; a codec is null on other platforms. Needs no engine; the first
 * call may take a while (GStreamer scans its plugins). */
GM_API char* gm_video_codecs(void);

/* gm_last_error() of gm_engine_new when the platform's audio device module
 * cannot start (no sound server or card). */
#define GM_ERROR_NO_AUDIO_DEVICE "no audio device could be opened"

/* Engine: libwebrtc threads, PeerConnectionFactory, audio device module and
 * codec factories. One per process is enough.
 * options_json: {"audio":"default|dummy"} (dummy = no audio devices, for tests).
 * Null with GM_ERROR_NO_AUDIO_DEVICE when no audio device can be opened. */
GM_API gm_engine* gm_engine_new(const char* options_json);
GM_API void gm_engine_free(gm_engine* engine);

/* Audio devices of the engine's audio device module (Linux: PulseAudio API,
 * which PipeWire serves; Windows: Core Audio).
 * {"inputs":[{"id","name"}],"outputs":[{"id","name"}],
 * "input":"<id>","output":"<id>","rawInputs"?:["<id>"]}. "rawInputs" are the
 * inputs that can be opened raw (gm_audio_configure), only on Windows.
 * The id "" is the system default; other ids
 * are the platform's device GUID where it reports one (Windows endpoint ids),
 * else the display name (PulseAudio). Monitor sources are not listed.
 * On Windows "" is the default device, not the default communications device:
 * streams on the latter make Windows turn other applications down. It is
 * looked up when capture or playout starts. */
GM_API char* gm_audio_devices(gm_engine* engine);
/* Live audio settings; every key is optional:
 * {"input"?: "<id>", "output"?: "<id>", "inputGain"?: 0..2,
 *  "gate"?: {"mode": "off|auto|manual", "thresholdDb": -80..0},
 *  "spatial"?: bool, "systemEcho"?: bool, "rawInput"?: bool}.
 * "spatial" (off at first) is for voices with a pan (gm_consumer_set_pan):
 * the echo canceller then knows both sides of the output.
 * "systemEcho" (off at first; Windows): the echo canceller compares the
 * microphone with everything the output plays, of every program, instead of
 * with this engine's playout. That sound goes nowhere else. While it cannot
 * be read, the playout is the reference as without it.
 * "rawInput" (off at first; Windows): the microphone without the processing
 * of Windows and its driver; opened as usual where the device has no raw
 * mode. Both take effect at once; gm_audio_levels tells how it went.
 * Switching a device restarts capture/playout if it runs. */
GM_API int gm_audio_configure(gm_engine* engine, const char* options_json);
/* Microphone test: with options ({"processingMode","inputGain","gate"} as for
 * gm_source_new_microphone) capture runs and the meters below move without
 * a call; NULL ends the test. Capture a call needs keeps running either way.
 * The mode and gain apply engine-wide, also to a microphone sending.
 * "echoCancellation", "noiseSuppression" and "autoGainControl" are optional
 * here: with any of them, libwebrtc's own processing is set as
 * gm_source_new_microphone sets it (a recording); without, it stays as the
 * last microphone left it. */
GM_API int gm_audio_monitor(gm_engine* engine, const char* options_json);
/* Microphone meters while capture runs, 0..100 like the web client's:
 * {"input": before RNNoise and gain, and after libwebrtc's own processing
 *  (echo cancellation and AGC as configured, in the mode "browser" its noise
 *  suppression), "inputDb": the same window in dB of full scale around its
 *  mean (-100 = nothing at all; "input" rounds a quiet room to 0 too),
 *  "processed": as sent, "clipping": bool,
 *  "denoised": bool (RNNoise ran; also in "strong", for the gate),
 *  "filter": "off|standard|strong" (whose output the last block carries:
 *  RNNoise's is "standard", also in "strong" until DeepFilterNet3 is ready or
 *  after it fell back),
 *  "strongFilter": {"state": "off|unavailable|loading|active|failed|slow"
 *  (off: another mode; failed: it could not be built or failed on a block;
 *  slow: it took more than half the real time over a second; choosing
 *  "strong" again tries again), "error": why it failed or "",
 *  "msPerBlock": its mean time per 10 ms block over the last second,
 *  "maxMs": its slowest block in that second},
 *  "echoReference": "playout|system|unavailable" (unavailable: "systemEcho"
 *  is wanted, but the playout has to do), "rawInput": "off|on|unavailable",
 *  "blocks": 10 ms blocks processed so far
 *  (stops growing while capture is idle), "channels": of the last block,
 *  "playout": {"gain": master gain of volumes above 1 (1..4), "peak": loudest
 *  sample played in the last 100 ms (fraction of full scale), "reduction":
 *  the limiter's smallest gain in it (1 = untouched), "windows": 100 ms
 *  windows played so far},
 *  "gate": {"mode": "off|auto|manual", "levelDb": the last block's level
 *  after the gain, "thresholdDb": the threshold it was held against,
 *  "open": bool}}. */
GM_API char* gm_audio_levels(gm_engine* engine);
/* For tests: how much of the speakers' sound the echo canceller leaves in the
 * microphone, on generated signals, without devices and faster than they
 * would play (echo_measurement.cc has the scene). {"systemEcho"?: as in
 * gm_audio_configure, "voices"?: true (the call's), "program"?: true (another
 * program's sound), "driftPpm"?: 0}; returns {"heardDb","sentDb"}, both in dB
 * of full scale. */
GM_API char* gm_echo_measure(const char* options_json);
/* The microphone as it would be sent, after all processing: 10 ms at a time,
 * mono, 48 kHz, -1..1. */
typedef void (*gm_capture_fn)(void* user, const float* samples, size_t count);
/* Hands each processed block to fn on the audio thread while capture runs
 * (gm_audio_monitor), so fn has to return quickly and must not call the
 * engine; fn NULL removes the sink. Once this returns, the previous sink is
 * not running and is not called again. gm_engine_free ends it too. */
GM_API int gm_audio_set_capture_sink(gm_engine* engine, gm_capture_fn fn, void* user);
/* The same 10 ms of the microphone twice, count samples each, mono, 48 kHz,
 * -1..1: raw as the device delivered it, before any processing, and
 * processed as gm_capture_fn gets it. */
typedef void (*gm_test_fn)(void* user, const float* raw, const float* processed, size_t count);
/* Hands both to fn for the microphone test's recording, beside the capture
 * sink and under its rules. */
GM_API int gm_audio_set_test_sink(gm_engine* engine, gm_test_fn fn, void* user);

/* A sound of the app's own in the output that plays the consumers: on its
 * device, and known to the echo canceller like a voice. samples: count mono
 * samples in -1..1 at rate (8000..48000, whole blocks of 10 ms), copied. They
 * play at that level whatever volumes above 1 the consumers have
 * (gm_consumer_set_volume). Sounds mix with each other.
 * NULL while the output does not run: no consumer plays, or dummy audio. Once
 * it plays, the output keeps running until gm_sound_free, also when the last
 * consumer goes. Free every sound before its engine. */
GM_API gm_sound* gm_sound_play(gm_engine* engine, const float* samples, size_t count, int rate);
/* Samples the output has taken so far, counting on in silence past the last
 * one. What it took last still has the device's buffer ahead of it. A count
 * that stands still means an output that stopped. */
GM_API uint64_t gm_sound_position(gm_sound* sound);
/* Cuts the sound if it still plays. */
GM_API void gm_sound_free(gm_sound* sound);

/* Opus, with the libopus inside libwebrtc: 48 kHz, float samples. One thread
 * at a time per handle. Both need no engine.
 *
 * The encoder is mono, for speech. bitrate in bits per second. */
GM_API gm_opus_encoder* gm_opus_encoder_new(int bitrate);
GM_API void gm_opus_encoder_free(gm_opus_encoder* encoder);
/* Samples the decoder has to drop at the start (the pre-skip of a file). */
GM_API int gm_opus_encoder_lookahead(gm_opus_encoder* encoder);
/* Encodes one frame; count is a frame length Opus has (960 = 20 ms). Returns
 * the packet's length, -1 on failure. */
GM_API int gm_opus_encode(gm_opus_encoder* encoder, const float* samples, int count,
                          uint8_t* packet, int packet_size);
/* channels: 1 or 2, whatever the packets hold. */
GM_API gm_opus_decoder* gm_opus_decoder_new(int channels);
GM_API void gm_opus_decoder_free(gm_opus_decoder* decoder);
/* Decodes one packet into interleaved samples; max_count is the room per
 * channel (5760 = 120 ms holds every packet). Returns the samples per
 * channel, -1 on failure. */
GM_API int gm_opus_decode(gm_opus_decoder* decoder, const uint8_t* packet, int packet_size,
                          float* samples, int max_count);
/* Forgets the packets decoded so far, for a jump to another place. */
GM_API int gm_opus_decoder_reset(gm_opus_decoder* decoder);

/* Device: loads router RTP capabilities (server `capabilities` frame). */
GM_API gm_device* gm_device_new(gm_engine* engine);
GM_API void gm_device_free(gm_device* device);
GM_API int gm_device_load(gm_device* device, const char* router_rtp_capabilities_json);
/* Receive capabilities to announce with the `capabilities` request. */
GM_API char* gm_device_rtp_capabilities(gm_device* device);
/* 1 if the device can produce kind ("audio"|"video"), 0 if not, -1 on error. */
GM_API int gm_device_can_produce(gm_device* device, const char* kind);

/* Transport from the server `transport` result:
 * {"id","iceParameters","iceCandidates","dtlsParameters","iceServers"?:[{urls,username?,credential?}],
 *  "iceTransportPolicy"?:"all|relay"} */
GM_API gm_transport* gm_device_create_transport(gm_device* device, gm_direction direction,
                                                const char* transport_json, gm_event_fn on_event,
                                                void* user);
GM_API void gm_transport_free(gm_transport* transport);
GM_API const char* gm_transport_id(gm_transport* transport);
/* Answer a CONNECT/PRODUCE event. Exactly one of result_json/error is non-NULL. */
GM_API int gm_transport_respond(gm_transport* transport, uint64_t request, const char* result_json,
                                const char* error);
GM_API int gm_transport_restart_ice(gm_transport* transport, const char* ice_parameters_json);
GM_API char* gm_transport_stats(gm_transport* transport);

/* Local sources. */
/* Microphone through the engine's audio device module and its processing,
 * matching the web client's modes. options_json (all optional):
 * {"processingMode": "enhanced|strong|browser|original" (default enhanced),
 *  "echoCancellation": true, "noiseSuppression": true, "autoGainControl": true,
 *  "inputGain": 1.0, "gate": {"mode": "off|auto|manual", "thresholdDb": -50}}
 * gate: input sensitivity after RNNoise and the gain (input_gate.h), off
 * without the key and always off in original;
 * enhanced: RNNoise instead of WebRTC noise suppression, AGC as configured;
 * strong: as enhanced, with DeepFilterNet3 (gm_set_strong_filter) in place of
 * RNNoise's output on the APM's mono block and 10 ms more delay; RNNoise
 * keeps running beside it for the gate's speech probability (one block
 * earlier, matching the delay) and its output is sent while the filter
 * loads (about half a second) or after it fell back (gm_audio_levels);
 * browser: WebRTC noise suppression and AGC as configured; original: neither,
 * stereo when echo cancellation is off. Echo cancellation is as configured in
 * every mode. Processing is per engine (one capture path): the newest
 * microphone source sets it. */
GM_API gm_source* gm_source_new_microphone(gm_engine* engine, const char* options_json);
/* Synthetic moving test pattern (I420) for build/pipeline checks. */
GM_API gm_source* gm_source_new_test_pattern(gm_engine* engine, int width, int height, int fps);
/* Screen or window picked in the desktop's own dialog (Linux: xdg-desktop-portal
 * ScreenCast + PipeWire; Windows: the system's capture picker over a visible
 * window of this process + Windows.Graphics.Capture). Returns at once; the
 * dialog opens asynchronously and frames flow after the user picked a source.
 * Poll gm_source_state. Fails where the system cannot capture (Windows before
 * 10 1903) and on Windows when the process has no visible window. Windows'
 * picker offers screens and windows whatever "type" says.
 * options_json: {"type"?: "any|screen|window", "fps"?: 30, "cursor"?: true,
 *                "contentHint"?: "detail|text|motion"} */
GM_API gm_source* gm_source_new_screen(gm_engine* engine, const char* options_json);
/* Applications playing sound, without this process:
 * [{"id","name","streams"}] (Linux: PipeWire playback streams; Windows: the
 * audio sessions of the active playback devices, by binary, "streams" being
 * sessions, without this process's tree). What a virtual output device plays on to
 * the next (an echo canceller, an equaliser, a combined sink, a loopback) is
 * no application's sound and not listed. "name" is for showing and differs
 * between any two entries: applications that call themselves the same are
 * "name (id)", next to an entry whose id is that name and chooses them all. */
GM_API char* gm_audio_apps(gm_engine* engine);
/* The volumes other programs play at. Needs no engine; one thread at a time,
 * on Windows one without a COM apartment of its own. Null where the sound
 * server is not there to ask (Linux: PipeWire). */
GM_API gm_programs* gm_programs_open(void);
GM_API void gm_programs_free(gm_programs* programs);
/* [{"id","apps","keptAs","volumes"}]: every stream of another program (Linux: PipeWire
 * playback streams; Windows: audio sessions) but those that may not be
 * changed. "apps" are the ids that make gm_source_new_app_audio capture it,
 * the program's own first; "keptAs" is what the system keeps the volume under
 * for the next stream; "volumes" are linear, one per channel (Windows: one).
 * Null once the sound server is gone. */
GM_API char* gm_programs_list(gm_programs* programs);
/* The volumes of a listed stream now, up to `size` of them; returns how many,
 * 0 once it is gone. */
GM_API int gm_programs_volumes(gm_programs* programs, const char* id, float* volumes, int size);
/* 1 when the system took the volumes, 0 when the stream is gone. PipeWire
 * applies them a moment later. Windows and WirePlumber keep them for the
 * program's next stream, also of one that left between the last two lists
 * (Windows only). */
GM_API int gm_programs_set(gm_programs* programs, const char* id, const float* volumes, int count);
/* Sound of other applications as an audio track for source audio, 48 kHz
 * stereo, separate from the microphone: {"app"?: id from gm_audio_apps;
 * default "" = every application but this one}. Applications that start
 * playing later are included. This process's own sound stays out also where
 * it plays through a virtual output device: each application is captured
 * where it plays, never where such a device plays it on.
 * gm_source_state adds "streams", and "underruns" and "overruns": how often
 * a stream that was playing ran dry or was cut back for being too far ahead.
 * Windows: WASAPI process loopback (Windows 10 2004 on), one client for ""
 * (all but this process's tree) or one per process tree of the chosen
 * binary; "streams" counts the clients. "state" is "interrupted" while ""
 * has no client: Windows took it away, and it is opened again as soon as
 * Windows lets it. */
GM_API gm_source* gm_source_new_app_audio(gm_engine* engine, const char* options_json);
/* Cameras: [{"id","name"}] (Linux: V4L2 devices; Windows: DirectShow; ids
 * are the module's unique ids). */
GM_API char* gm_video_devices(gm_engine* engine);
/* Camera at the closest format it supports:
 * {"device"?: id (default: first camera), "width"?: 1280, "height"?: 720,
 *  "fps"?: 30, "background"?: an effect for gm_set_background_filter (default:
 *  none)}. Fails when the camera is missing or busy. With an effect nothing is
 * delivered before its first finished picture, and nothing any more once it
 * failed or took more than 40 ms per picture over five seconds; gm_source_state
 * has it as "background": {"state": "off|loading|active|slow|failed",
 * "msPerPicture"}. */
GM_API gm_source* gm_source_new_camera(gm_engine* engine, const char* options_json);
/* {"state":"pending|live|cancelled|ended|failed","width"?,"height"?,"frames"?}.
 * Microphone and test pattern are always live. A window shared on Windows adds
 * "app": {"id","name"}, the id as in gm_audio_apps, where its title leaves no
 * doubt whose window it is; Linux' portal does not say. */
GM_API char* gm_source_state(gm_source* source);
GM_API void gm_source_free(gm_source* source);
/* Disabled tracks keep their producer and send silence (audio) or black
 * frames (video), like MediaStreamTrack.enabled. This is the same flag that
 * gm_producer_pause sets: whichever call came last decides. */
GM_API int gm_source_set_enabled(gm_source* source, int enabled);
/* The frame rate (1..120) of a running screen or test pattern, from its next
 * frame on; the picker stays closed. Fails for sources the device paces (a
 * camera) and for audio. */
GM_API int gm_source_set_fps(gm_source* source, int fps);

/* Produce a source. options_json:
 * {"codec"?: "video/H264"|"video/VP8"|..., "encodings"?: [{"scaleResolutionDownBy":4},{...}],
 *  "codecOptions"?: {...}, "appData"?: {...}}
 * Without "codec", video prefers H264 and falls back to VP8. On Windows the
 * core has H264 only where Media Foundation has an H264 codec.
 * Simulcast layers ("encodings") are a picture divided by their
 * scaleResolutionDownBy, to the pixel: a video source crops its picture to
 * what divides. That is up to 3 columns and rows for factors of 1, 2 and 4,
 * which every picture is ready for, and more for others once they are asked
 * for. */
GM_API gm_producer* gm_transport_produce(gm_transport* transport, gm_source* source,
                                         const char* options_json);
GM_API void gm_producer_free(gm_producer* producer);
/* For tests: gm_producer_free, then 1 if that released the RTP sender, 0 if
 * something still holds it (a leak until the transport closes), -1 on error. */
GM_API int gm_producer_free_released(gm_producer* producer);
GM_API const char* gm_producer_id(gm_producer* producer);
/* RtpParameters the server accepted (as sent in PRODUCE). */
GM_API char* gm_producer_rtp_parameters(gm_producer* producer);
/* libmediasoupclient pauses by disabling the track it sends, the flag
 * gm_source_set_enabled sets: a resume enables a source that was disabled,
 * and enabling the source undoes a pause. Nothing is said to the server. */
GM_API int gm_producer_pause(gm_producer* producer, int paused);
GM_API char* gm_producer_stats(gm_producer* producer);
/* Swap the source keeping the producer (mediasoup replaceTrack). The source
 * must be of the producer's kind; the caller keeps the old one alive until
 * this returns. */
GM_API int gm_producer_replace_source(gm_producer* producer, gm_source* source);
/* The RTP sender's encodings, shaped like RTCRtpSendParameters:
 * {"encodings":[{"active","maxBitrate"?,"maxFramerate"?,"scaleResolutionDownBy"?,
 *  "priority"?,"networkPriority"?: "very-low|low|medium|high"}]} */
GM_API char* gm_producer_get_parameters(gm_producer* producer);
/* Update encodings by index with the same keys; null clears maxBitrate or
 * maxFramerate. scaleResolutionDownBy (1 or more) changes the sent size from
 * the next frame on. Keys left out stay unchanged. priority and networkPriority
 * are per sender: set on any encoding, they apply to all. */
GM_API int gm_producer_set_parameters(gm_producer* producer, const char* parameters_json);

/* Consume a server `consumer` announcement:
 * {"id","producerId","kind":"audio|video","rtpParameters":{...},"appData"?:{...}} */
GM_API gm_consumer* gm_transport_consume(gm_transport* transport, const char* consumer_json);
GM_API void gm_consumer_free(gm_consumer* consumer);
/* For tests: gm_consumer_free, then 1 if that released the RTP receiver, 0
 * if something still holds it, -1 on error. */
GM_API int gm_consumer_free_released(gm_consumer* consumer);
GM_API const char* gm_consumer_id(gm_consumer* consumer);
GM_API int gm_consumer_pause(gm_consumer* consumer, int paused);
/* Playback volume of an audio consumer, 0..4 (1 = as received; 0 = silent).
 * Above 1 the stream itself plays at 1 at most: the largest volume above 1
 * applies to the whole playout after the mix, through a limiter (see
 * gm_audio_levels), so a loud speaker is limited instead of clipped. */
GM_API int gm_consumer_set_volume(gm_consumer* consumer, double volume);
/* Where an audio consumer plays between left (-1) and right (1); 0, the centre,
 * at first. The nearer side keeps the consumer's volume and the other one is
 * quieter; a new place is reached over 200 ms. Nothing changes on an output
 * with one channel. */
GM_API int gm_consumer_set_pan(gm_consumer* consumer, double pan);
/* Turns an audio consumer down on top of its volume, 0..1 (1 = not at all, as
 * at first), without touching the others: unlike a volume above 1 it never
 * moves the gain after the mix. Reached over 10 ms. */
GM_API int gm_consumer_set_fade(gm_consumer* consumer, double gain);
/* A video frame in I420, valid only during the sink call. rotation is 0, 90,
 * 180 or 270 degrees clockwise to apply for display. source_width and
 * source_height are the size of the picture before the sink's limits scaled
 * it down (width and height when they did not). A plane is width x height
 * bytes for y and (width + 1) / 2 x (height + 1) / 2 for u and v, its rows
 * at a stride of at least its width. It holds at least
 * stride * (rows - 1) + width bytes: the last row need not be padded. */
typedef struct gm_video_frame
{
  int width;
  int height;
  const uint8_t* y;
  const uint8_t* u;
  const uint8_t* v;
  int stride_y;
  int stride_u;
  int stride_v;
  int rotation;
  int64_t timestamp_us;
  int source_width;
  int source_height;
} gm_video_frame;
typedef void (*gm_video_frame_fn)(void* user, const gm_video_frame* frame);
/* What a video sink gets at most; 0 leaves a value unlimited. A picture
 * larger than max_width x max_height (as displayed, i.e. after rotation) is
 * scaled down to fit, aspect kept, to even dimensions; it is never scaled up.
 * Frames that arrive faster than max_fps are dropped. */
typedef struct gm_video_sink_limits
{
  int max_width;
  int max_height;
  int max_fps;
} gm_video_sink_limits;
/* Hands each decoded frame of a video consumer to fn on a decoder thread;
 * fn NULL removes the sink. Once this returns, the previous sink is not
 * running and is not called again. Free the consumer only after removing
 * a sink whose user data dies first. */
GM_API int gm_consumer_set_video_sink(gm_consumer* consumer, gm_video_frame_fn fn, void* user);
/* Limits for the consumer's sink, kept across sinks; NULL lifts them. */
GM_API int gm_consumer_set_video_sink_limits(gm_consumer* consumer,
                                             const gm_video_sink_limits* limits);
/* The same for a local video source (camera, screen, test pattern): each
 * frame as it goes to the encoders, black while the source is disabled, on
 * the source's capture thread, so fn has to return quickly. That is the
 * picture after the encoders' adaptation: while an encoder has the source
 * step down (a weak uplink, the first seconds of a producer) the sink gets
 * the smaller picture or lower rate too, and source_width/source_height are
 * that size, not the capture's. A sink keeps the source delivering without a
 * producer. gm_source_free removes a sink that is still set. Setting a sink
 * or limits on an audio source fails; removing a sink is fine for any
 * source. Calls for one source must not overlap. */
GM_API int gm_source_set_video_sink(gm_source* source, gm_video_frame_fn fn, void* user);
GM_API int gm_source_set_video_sink_limits(gm_source* source, const gm_video_sink_limits* limits);
/* The video of a file, outside any call: the engine's decoders (VP8, VP9 and
 * AV1 of the core, AV1 on the GPU where the system decodes it there, H264
 * only through the system: GStreamer on Linux, Media Foundation on Windows).
 * Needs no engine. One thread at a time per handle; on Windows not the UI
 * thread, which Media Foundation would join to COM's multithreaded apartment.
 *
 * codec: "VP8", "VP9", "H264" or "AV1". NULL when the system has no decoder
 * for it. Each picture goes to fn as I420 within limits (NULL: none), as for
 * a consumer's sink: on the thread that called gm_video_decoder_decode, or
 * on a thread of the decoder's own (GStreamer), so fn has to return quickly. */
GM_API gm_video_decoder* gm_video_decoder_new(const char* codec, const gm_video_sink_limits* limits,
                                              gm_video_frame_fn fn, void* user);
/* One access unit: H264 in Annex B with SPS and PPS in front of each
 * keyframe, a VP8 frame, a VP9 frame or superframe, an AV1 temporal unit.
 * keyframe not 0 marks a unit that decodes on its own. Pictures come out in
 * display order, now or after later units (a decoder's delay, H264's
 * B-frames); nothing pushes the last ones out at the end of a stream. Each
 * carries the timestamp_us of a unit: every unit's comes back once, except
 * for a unit that is never shown (a VP8 alt-ref frame), but not always with
 * that unit's picture (GStreamer hands out the oldest one in flight). Waits
 * up to a second while 17 units have yielded no picture. -1 when the decoder
 * refuses the unit: it then starts afresh and refuses every unit up to the
 * next keyframe, as before the first one. A broken unit may also pass and
 * yield a broken picture. */
GM_API int gm_video_decoder_decode(gm_video_decoder* decoder, const uint8_t* data, size_t size,
                                   int64_t timestamp_us, int keyframe);
/* Once it returns, fn is not called again. */
GM_API void gm_video_decoder_free(gm_video_decoder* decoder);
/* {"framesReceived","width","height"} for video, {"audioLevel" 0..100,
 * "samplesPlayed"} for audio, plus libwebrtc stats under "rtc". Audio is only
 * decoded while playout runs. */
GM_API char* gm_consumer_stats(gm_consumer* consumer);

#ifdef __cplusplus
}
#endif

#endif
