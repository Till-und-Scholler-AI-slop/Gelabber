/* CoreAudio as the driver of gab_sound.c: one AudioUnit. GAB_SOUND_VOICE is Apple's voice processing
 * unit, which holds the microphone, the speaker and the echo canceller; the other modes only play.
 * Everything here but the callbacks and the listener runs on the device thread. */
#include "gab_sound.h"
#include <AVFoundation/AVFoundation.h>
#include <AudioToolbox/AudioToolbox.h>
#include <CoreAudio/CoreAudio.h>
#include <mach/mach.h>
#include <mach/thread_policy.h>
#include <pthread.h>

#define RATE 48000
static uint64_t now_ns(void) { return gab_now_ns(); }
static void *gate_ref(gab_sound *s) { return (void *)(uintptr_t)s->gate; }
static AudioObjectPropertyAddress at(AudioObjectPropertySelector sel, AudioObjectPropertyScope scope) { return (AudioObjectPropertyAddress){ sel, scope, kAudioObjectPropertyElementMain }; }

/* ---- callbacks ---- */
static OSStatus on_render(void *ref, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *ts, UInt32 bus, UInt32 frames, AudioBufferList *io) {
    (void)ts; (void)bus; uint32_t gate = (uint32_t)(uintptr_t)ref; uint64_t began = now_ns(); bool silent = true;
    gab_sound *s = gab_sound_enter(gate);
    if (s) { gab_sound_render(s, io->mBuffers[0].mData, frames, &silent); gab_sound_ticked(s, began); gab_sound_leave(gate); }
    else memset(io->mBuffers[0].mData, 0, io->mBuffers[0].mDataByteSize);
    if (silent) *flags |= kAudioUnitRenderAction_OutputIsSilence;
    return noErr;
}
static OSStatus on_input(void *ref, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *ts, UInt32 bus, UInt32 frames, AudioBufferList *io) {
    (void)io; uint32_t gate = (uint32_t)(uintptr_t)ref; uint64_t began = now_ns(); OSStatus rc = kAudioUnitErr_TooManyFramesToProcess;
    gab_sound *s = gab_sound_enter(gate); if (!s) return noErr;
    if (frames <= GAB_SOUND_SLICE) {
        AudioBufferList list = { .mNumberBuffers = 1, .mBuffers = {{ .mNumberChannels = 1, .mDataByteSize = frames * 4, .mData = s->scratch }} };
        rc = AudioUnitRender(s->unit, flags, ts, bus, frames, &list);
        if (rc == noErr) gab_sound_captured(s, s->scratch, frames);
        gab_sound_ticked(s, began);
    }
    gab_sound_leave(gate); return rc;
}
/* The device went away, another one became the preferred one, or the service started anew. */
static OSStatus on_change(AudioObjectID o, UInt32 n, const AudioObjectPropertyAddress *a, void *ref) {
    (void)o; (void)n; (void)a; uint32_t gate = (uint32_t)(uintptr_t)ref; gab_sound *s = gab_sound_enter(gate); if (!s) return noErr;
    atomic_store(&s->gone, true); gab_signal_give(&s->ticked); gab_sound_leave(gate); return noErr;
}

/* ---- devices ---- */
static AudioDeviceID default_device(bool input) {
    AudioObjectPropertyAddress a = at(input ? kAudioHardwarePropertyDefaultInputDevice : kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal);
    AudioDeviceID d = 0; UInt32 n = sizeof d; AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, NULL, &n, &d); return d;
}
static uint32_t device_u32(AudioDeviceID d, AudioObjectPropertySelector sel, AudioObjectPropertyScope scope) {
    AudioObjectPropertyAddress a = at(sel, scope); UInt32 v = 0, n = sizeof v; AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &v); return v;
}
static void device_text(AudioDeviceID d, AudioObjectPropertySelector sel, char *out, size_t cap) {
    AudioObjectPropertyAddress a = at(sel, kAudioObjectPropertyScopeGlobal); CFStringRef text = NULL; UInt32 n = sizeof text; out[0] = 0;
    if (AudioObjectGetPropertyData(d, &a, 0, NULL, &n, &text) || !text) return;
    CFIndex used = 0; CFStringGetBytes(text, CFRangeMake(0, CFStringGetLength(text)), kCFStringEncodingUTF8, '?', false, (UInt8 *)out, (CFIndex)cap - 1, &used); out[used] = 0; CFRelease(text);
}
static bool has_streams(AudioDeviceID d, AudioObjectPropertyScope scope) {
    AudioObjectPropertyAddress a = at(kAudioDevicePropertyStreams, scope); UInt32 n = 0; return !AudioObjectGetPropertyDataSize(d, &a, 0, NULL, &n) && n > 0;
}
static int32_t mac_list(gab_device *out, size_t n) {
    AudioObjectPropertyAddress a = at(kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal); UInt32 bytes = 0; AudioDeviceID ids[128]; size_t k = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &a, 0, NULL, &bytes)) return GAB_NOT_SUPPORTED;
    if (bytes > sizeof ids) bytes = sizeof ids;
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, NULL, &bytes, ids)) return GAB_NOT_SUPPORTED;
    for (uint32_t kind = GAB_MICROPHONE; kind <= GAB_SPEAKER; kind++) {
        AudioObjectPropertyScope scope = kind == GAB_MICROPHONE ? kAudioObjectPropertyScopeInput : kAudioObjectPropertyScopeOutput; AudioDeviceID preferred = default_device(kind == GAB_MICROPHONE);
        for (size_t i = 0; i < bytes / sizeof *ids && k < n; i++) {
            /* The system hides devices that programs make for themselves. */
            if (!has_streams(ids[i], scope) || device_u32(ids[i], kAudioDevicePropertyIsHidden, kAudioObjectPropertyScopeGlobal)) continue;
            gab_device *d = &out[k++]; *d = (gab_device){ .id = ids[i], .kind = kind, .preferred = ids[i] == preferred };
            device_text(ids[i], kAudioObjectPropertyName, d->name, sizeof d->name); device_text(ids[i], kAudioDevicePropertyDeviceUID, d->key, sizeof d->key);
        }
    }
    return (int32_t)k;
}

/* ---- opening and closing ---- */
static void watch(gab_sound *s, bool on) {
    struct { AudioObjectID object; AudioObjectPropertySelector what; bool wanted; } all[] = {
        { s->speaker, kAudioDevicePropertyDeviceIsAlive, true },
        { s->microphone, kAudioDevicePropertyDeviceIsAlive, s->microphone != 0 },
        { kAudioObjectSystemObject, kAudioHardwarePropertyServiceRestarted, true },
        { kAudioObjectSystemObject, kAudioHardwarePropertyDefaultOutputDevice, s->config.mode == GAB_SOUND_VOICE && !s->config.speaker },
        { kAudioObjectSystemObject, kAudioHardwarePropertyDefaultInputDevice, s->config.mode == GAB_SOUND_VOICE && !s->config.microphone },
    };
    for (size_t i = 0; i < sizeof all / sizeof *all; i++) {
        if (!all[i].wanted) continue;
        AudioObjectPropertyAddress a = at(all[i].what, kAudioObjectPropertyScopeGlobal);
        if (on) AudioObjectAddPropertyListener(all[i].object, &a, on_change, gate_ref(s)); else AudioObjectRemovePropertyListener(all[i].object, &a, on_change, gate_ref(s));
    }
}
static void mac_dispose(gab_sound *s) { watch(s, false); AudioUnitUninitialize(s->unit); AudioComponentInstanceDispose(s->unit); s->unit = NULL; }
static void mac_stop(gab_sound *s) { AudioOutputUnitStop(s->unit); }
static int32_t mac_start(gab_sound *s) { return AudioOutputUnitStart(s->unit); }
static int32_t mac_open(gab_sound *s, int32_t *system_error) {
    const gab_sound_config *c = &s->config; bool voice = c->mode == GAB_SOUND_VOICE; *system_error = 0;
    s->speaker = c->speaker ? c->speaker : default_device(false); s->microphone = !voice ? 0 : c->microphone ? c->microphone : default_device(true);
    if (!s->speaker || (voice && !s->microphone)) return GAB_NO_DEVICE;
    /* Asking for the permission is the interface's job, with its own text; the host only reports it. */
    if (voice && [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] != AVAuthorizationStatusAuthorized) return GAB_DENIED;
    OSType kind = voice ? kAudioUnitSubType_VoiceProcessingIO : c->speaker ? kAudioUnitSubType_HALOutput : kAudioUnitSubType_DefaultOutput;
    AudioComponentDescription d = { kAudioUnitType_Output, kind, kAudioUnitManufacturer_Apple, 0, 0 }; AudioUnit u = NULL;
    AudioComponent comp = AudioComponentFindNext(NULL, &d); OSStatus rc = comp ? AudioComponentInstanceNew(comp, &u) : -1; if (rc) { *system_error = rc; return GAB_NOT_SUPPORTED; }
    AudioStreamBasicDescription f = { RATE, kAudioFormatLinearPCM, kAudioFormatFlagsNativeFloatPacked, 4 * c->out_channels, 1, 4 * c->out_channels, c->out_channels, 32, 0 };
    AURenderCallbackStruct render = { on_render, gate_ref(s) }; UInt32 one = 1, slice = GAB_SOUND_SLICE, frames = c->callback_frames;
    /* Element 0 of a unit is what it plays, element 1 what it records. */
    if (c->speaker) rc = AudioUnitSetProperty(u, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &s->speaker, sizeof s->speaker);
    if (!rc) rc = AudioUnitSetProperty(u, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &f, sizeof f);
    if (!rc) rc = AudioUnitSetProperty(u, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &render, sizeof render);
    if (!rc) rc = AudioUnitSetProperty(u, kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, 0, &slice, sizeof slice);
    if (!rc && voice) {
        AudioStreamBasicDescription m = { RATE, kAudioFormatLinearPCM, kAudioFormatFlagsNativeFloatPacked, 4, 1, 4, 1, 32, 0 };
        AURenderCallbackStruct input = { on_input, gate_ref(s) };
        AUVoiceIOOtherAudioDuckingConfiguration duck = { .mEnableAdvancedDucking = false, .mDuckingLevel = kAUVoiceIOOtherAudioDuckingLevelMin };
        /* The engine evens out the level itself. */
        UInt32 raw = c->raw, no = 0;
        rc = AudioUnitSetProperty(u, kAUVoiceIOProperty_BypassVoiceProcessing, kAudioUnitScope_Global, 0, &raw, sizeof raw);
        if (!rc) rc = AudioUnitSetProperty(u, kAUVoiceIOProperty_VoiceProcessingEnableAGC, kAudioUnitScope_Global, 0, &no, sizeof no);
        if (!rc) rc = AudioUnitSetProperty(u, kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Input, 1, &one, sizeof one);
        if (!rc && c->microphone) rc = AudioUnitSetProperty(u, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 1, &s->microphone, sizeof s->microphone);
        if (!rc) rc = AudioUnitSetProperty(u, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 1, &m, sizeof m);
        if (!rc) rc = AudioUnitSetProperty(u, kAudioOutputUnitProperty_SetInputCallback, kAudioUnitScope_Global, 1, &input, sizeof input);
        if (!rc) rc = AudioUnitSetProperty(u, kAUVoiceIOProperty_OtherAudioDuckingConfiguration, kAudioUnitScope_Global, 0, &duck, sizeof duck);
    } else if (!rc) {
        /* The buffer size is kept per process by the HAL: other programs keep theirs. */
        AudioObjectPropertyAddress a = at(kAudioDevicePropertyBufferFrameSize, kAudioObjectPropertyScopeOutput);
        AudioObjectSetPropertyData(s->speaker, &a, 0, NULL, sizeof frames, &frames);
    }
    if (!rc) rc = AudioUnitInitialize(u);
    if (rc) { AudioComponentInstanceDispose(u); *system_error = rc; return GAB_NOT_SUPPORTED; }
    AudioObjectPropertyAddress a = at(kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal); Float64 r = 0; UInt32 n = sizeof r;
    AudioObjectGetPropertyData(s->speaker, &a, 0, NULL, &n, &r); s->device_rate = (uint32_t)r;
    s->device_frames = device_u32(s->speaker, kAudioDevicePropertyBufferFrameSize, kAudioObjectPropertyScopeOutput);
    s->latency_frames = device_u32(s->speaker, kAudioDevicePropertyLatency, kAudioObjectPropertyScopeOutput) + device_u32(s->speaker, kAudioDevicePropertySafetyOffset, kAudioObjectPropertyScopeOutput);
    s->unit = u; watch(s, true); return GAB_OK;
}
const gab_sound_driver gab_system_sound = { mac_open, mac_start, mac_stop, mac_dispose, mac_list, true };
bool gab_is_realtime(void) {
    thread_time_constraint_policy_data_t p; mach_msg_type_number_t n = THREAD_TIME_CONSTRAINT_POLICY_COUNT; boolean_t def = FALSE;
    kern_return_t rc = thread_policy_get(pthread_mach_thread_np(pthread_self()), THREAD_TIME_CONSTRAINT_POLICY, (thread_policy_t)&p, &n, &def);
    return rc == KERN_SUCCESS && !def && p.computation > 0;
}
/* The system has no such modes: its echo cancellation is told what is played, and gives the microphone without effects. */
uint32_t gab_sound_can(void) { return 0; }
