//! Raw bindings for desktop/native/include/gelabber_media.h.
#![allow(non_camel_case_types)]

use std::os::raw::{c_char, c_int, c_void};

pub const GM_ABI_VERSION: u32 = 18;

/// `GM_ERROR_NO_AUDIO_DEVICE`: gm_last_error() after gm_engine_new when the
/// platform's audio device module cannot start.
pub const GM_ERROR_NO_AUDIO_DEVICE: &str = "no audio device could be opened";

#[repr(C)]
pub struct gm_video_frame {
    pub width: c_int,
    pub height: c_int,
    pub y: *const u8,
    pub u: *const u8,
    pub v: *const u8,
    pub stride_y: c_int,
    pub stride_u: c_int,
    pub stride_v: c_int,
    pub rotation: c_int,
    pub timestamp_us: i64,
    pub source_width: c_int,
    pub source_height: c_int,
}
pub type gm_video_frame_fn =
    Option<unsafe extern "C" fn(user: *mut c_void, frame: *const gm_video_frame)>;

#[repr(C)]
pub struct gm_video_sink_limits {
    pub max_width: c_int,
    pub max_height: c_int,
    pub max_fps: c_int,
}

#[repr(C)]
pub struct gm_engine {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_device {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_transport {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_source {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_producer {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_consumer {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_sound {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_programs {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_opus_encoder {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_opus_decoder {
    _private: [u8; 0],
}
#[repr(C)]
pub struct gm_video_decoder {
    _private: [u8; 0],
}

pub type gm_direction = c_int;
pub const GM_SEND: gm_direction = 0;
pub const GM_RECV: gm_direction = 1;

pub type gm_event_kind = c_int;
pub const GM_EVENT_CONNECT: gm_event_kind = 1;
pub const GM_EVENT_PRODUCE: gm_event_kind = 2;
pub const GM_EVENT_CONNECTION_STATE: gm_event_kind = 3;

pub type gm_capture_fn =
    Option<unsafe extern "C" fn(user: *mut c_void, samples: *const f32, count: usize)>;

pub type gm_test_fn = Option<
    unsafe extern "C" fn(user: *mut c_void, raw: *const f32, processed: *const f32, count: usize),
>;

pub type gm_event_fn =
    unsafe extern "C" fn(user: *mut c_void, kind: gm_event_kind, request: u64, json: *const c_char);

#[repr(C)]
pub struct gm_strong_filter {
    pub create: Option<unsafe extern "C" fn(error: *mut c_char, error_size: usize) -> *mut c_void>,
    pub reset: Option<unsafe extern "C" fn(filter: *mut c_void)>,
    pub process:
        Option<unsafe extern "C" fn(filter: *mut c_void, samples: *mut f32, count: usize) -> c_int>,
    pub destroy: Option<unsafe extern "C" fn(filter: *mut c_void)>,
}

#[repr(C)]
pub struct gm_background_filter {
    pub create: Option<
        unsafe extern "C" fn(
            effect: *const c_char,
            error: *mut c_char,
            error_size: usize,
        ) -> *mut c_void,
    >,
    pub process: Option<
        unsafe extern "C" fn(
            filter: *mut c_void,
            width: c_int,
            height: c_int,
            input: *const *const u8,
            input_stride: *const c_int,
            output: *const *mut u8,
            output_stride: *const c_int,
        ) -> c_int,
    >,
    pub destroy: Option<unsafe extern "C" fn(filter: *mut c_void)>,
}

#[link(name = "gelabber_media")]
unsafe extern "C" {
    pub fn gm_abi_version() -> u32;
    pub fn gm_last_error() -> *const c_char;
    pub fn gm_string_free(s: *mut c_char);
    pub fn gm_set_log_level(level: c_int);
    pub fn gm_set_software_video_encoding(on: c_int);
    pub fn gm_set_strong_filter(filter: *const gm_strong_filter);
    pub fn gm_set_background_filter(filter: *const gm_background_filter);
    pub fn gm_video_codecs() -> *mut c_char;

    pub fn gm_engine_new(options_json: *const c_char) -> *mut gm_engine;
    pub fn gm_engine_free(engine: *mut gm_engine);
    pub fn gm_audio_devices(engine: *mut gm_engine) -> *mut c_char;
    pub fn gm_audio_configure(engine: *mut gm_engine, options: *const c_char) -> c_int;
    pub fn gm_audio_monitor(engine: *mut gm_engine, options: *const c_char) -> c_int;
    pub fn gm_audio_levels(engine: *mut gm_engine) -> *mut c_char;
    pub fn gm_audio_set_capture_sink(
        engine: *mut gm_engine,
        sink: gm_capture_fn,
        user: *mut c_void,
    ) -> c_int;
    pub fn gm_audio_set_test_sink(
        engine: *mut gm_engine,
        sink: gm_test_fn,
        user: *mut c_void,
    ) -> c_int;

    pub fn gm_sound_play(
        engine: *mut gm_engine,
        samples: *const f32,
        count: usize,
        rate: c_int,
    ) -> *mut gm_sound;
    pub fn gm_sound_position(sound: *mut gm_sound) -> u64;
    pub fn gm_sound_free(sound: *mut gm_sound);

    pub fn gm_opus_encoder_new(bitrate: c_int) -> *mut gm_opus_encoder;
    pub fn gm_opus_encoder_free(encoder: *mut gm_opus_encoder);
    pub fn gm_opus_encoder_lookahead(encoder: *mut gm_opus_encoder) -> c_int;
    pub fn gm_opus_encode(
        encoder: *mut gm_opus_encoder,
        samples: *const f32,
        count: c_int,
        packet: *mut u8,
        packet_size: c_int,
    ) -> c_int;
    pub fn gm_opus_decoder_new(channels: c_int) -> *mut gm_opus_decoder;
    pub fn gm_opus_decoder_free(decoder: *mut gm_opus_decoder);
    pub fn gm_opus_decode(
        decoder: *mut gm_opus_decoder,
        packet: *const u8,
        packet_size: c_int,
        samples: *mut f32,
        max_count: c_int,
    ) -> c_int;
    pub fn gm_opus_decoder_reset(decoder: *mut gm_opus_decoder) -> c_int;

    pub fn gm_video_decoder_new(
        codec: *const c_char,
        limits: *const gm_video_sink_limits,
        sink: gm_video_frame_fn,
        user: *mut c_void,
    ) -> *mut gm_video_decoder;
    pub fn gm_video_decoder_decode(
        decoder: *mut gm_video_decoder,
        data: *const u8,
        size: usize,
        timestamp_us: i64,
        keyframe: c_int,
    ) -> c_int;
    pub fn gm_video_decoder_free(decoder: *mut gm_video_decoder);

    pub fn gm_device_new(engine: *mut gm_engine) -> *mut gm_device;
    pub fn gm_device_free(device: *mut gm_device);
    pub fn gm_device_load(device: *mut gm_device, caps: *const c_char) -> c_int;
    pub fn gm_device_rtp_capabilities(device: *mut gm_device) -> *mut c_char;
    pub fn gm_device_can_produce(device: *mut gm_device, kind: *const c_char) -> c_int;

    pub fn gm_device_create_transport(
        device: *mut gm_device,
        direction: gm_direction,
        transport_json: *const c_char,
        on_event: gm_event_fn,
        user: *mut c_void,
    ) -> *mut gm_transport;
    pub fn gm_transport_free(transport: *mut gm_transport);
    pub fn gm_transport_id(transport: *mut gm_transport) -> *const c_char;
    pub fn gm_transport_respond(
        transport: *mut gm_transport,
        request: u64,
        result_json: *const c_char,
        error: *const c_char,
    ) -> c_int;
    pub fn gm_transport_restart_ice(transport: *mut gm_transport, ice: *const c_char) -> c_int;
    pub fn gm_transport_stats(transport: *mut gm_transport) -> *mut c_char;

    pub fn gm_source_new_microphone(
        engine: *mut gm_engine,
        options: *const c_char,
    ) -> *mut gm_source;
    pub fn gm_source_new_test_pattern(
        engine: *mut gm_engine,
        width: c_int,
        height: c_int,
        fps: c_int,
    ) -> *mut gm_source;
    pub fn gm_source_new_screen(engine: *mut gm_engine, options: *const c_char) -> *mut gm_source;
    pub fn gm_echo_measure(options: *const c_char) -> *mut c_char;
    pub fn gm_audio_apps(engine: *mut gm_engine) -> *mut c_char;
    pub fn gm_programs_open() -> *mut gm_programs;
    pub fn gm_programs_free(programs: *mut gm_programs);
    pub fn gm_programs_list(programs: *mut gm_programs) -> *mut c_char;
    pub fn gm_programs_volumes(
        programs: *mut gm_programs,
        id: *const c_char,
        volumes: *mut f32,
        size: c_int,
    ) -> c_int;
    pub fn gm_programs_set(
        programs: *mut gm_programs,
        id: *const c_char,
        volumes: *const f32,
        count: c_int,
    ) -> c_int;
    pub fn gm_source_new_app_audio(
        engine: *mut gm_engine,
        options: *const c_char,
    ) -> *mut gm_source;
    pub fn gm_video_devices(engine: *mut gm_engine) -> *mut c_char;
    pub fn gm_source_new_camera(engine: *mut gm_engine, options: *const c_char) -> *mut gm_source;
    pub fn gm_source_state(source: *mut gm_source) -> *mut c_char;
    pub fn gm_source_free(source: *mut gm_source);
    pub fn gm_source_set_enabled(source: *mut gm_source, enabled: c_int) -> c_int;
    pub fn gm_source_set_fps(source: *mut gm_source, fps: c_int) -> c_int;
    pub fn gm_source_set_video_sink(
        source: *mut gm_source,
        sink: gm_video_frame_fn,
        user: *mut c_void,
    ) -> c_int;
    pub fn gm_source_set_video_sink_limits(
        source: *mut gm_source,
        limits: *const gm_video_sink_limits,
    ) -> c_int;

    pub fn gm_transport_produce(
        transport: *mut gm_transport,
        source: *mut gm_source,
        options_json: *const c_char,
    ) -> *mut gm_producer;
    pub fn gm_producer_free(producer: *mut gm_producer);
    pub fn gm_producer_free_released(producer: *mut gm_producer) -> c_int;
    pub fn gm_producer_id(producer: *mut gm_producer) -> *const c_char;
    pub fn gm_producer_rtp_parameters(producer: *mut gm_producer) -> *mut c_char;
    pub fn gm_producer_pause(producer: *mut gm_producer, paused: c_int) -> c_int;
    pub fn gm_producer_stats(producer: *mut gm_producer) -> *mut c_char;
    pub fn gm_producer_replace_source(producer: *mut gm_producer, source: *mut gm_source) -> c_int;
    pub fn gm_producer_get_parameters(producer: *mut gm_producer) -> *mut c_char;
    pub fn gm_producer_set_parameters(
        producer: *mut gm_producer,
        parameters_json: *const c_char,
    ) -> c_int;

    pub fn gm_transport_consume(
        transport: *mut gm_transport,
        consumer_json: *const c_char,
    ) -> *mut gm_consumer;
    pub fn gm_consumer_free(consumer: *mut gm_consumer);
    pub fn gm_consumer_free_released(consumer: *mut gm_consumer) -> c_int;
    pub fn gm_consumer_id(consumer: *mut gm_consumer) -> *const c_char;
    pub fn gm_consumer_pause(consumer: *mut gm_consumer, paused: c_int) -> c_int;
    pub fn gm_consumer_set_volume(consumer: *mut gm_consumer, volume: f64) -> c_int;
    pub fn gm_consumer_set_pan(consumer: *mut gm_consumer, pan: f64) -> c_int;
    pub fn gm_consumer_set_fade(consumer: *mut gm_consumer, gain: f64) -> c_int;
    pub fn gm_consumer_stats(consumer: *mut gm_consumer) -> *mut c_char;
    pub fn gm_consumer_set_video_sink(
        consumer: *mut gm_consumer,
        sink: gm_video_frame_fn,
        user: *mut c_void,
    ) -> c_int;
    pub fn gm_consumer_set_video_sink_limits(
        consumer: *mut gm_consumer,
        limits: *const gm_video_sink_limits,
    ) -> c_int;
}
