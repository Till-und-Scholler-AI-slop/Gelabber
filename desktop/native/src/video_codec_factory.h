// The engine's video codecs: libwebrtc's software VP8, VP9 and AV1, H264
// through the system where it has an encoder or decoder (GStreamer on
// Linux, Media Foundation on Windows), and AV1 through the system's GPU
// codecs in front of libaom and dav1d. The core carries no H264 of its own.
#ifndef GELABBER_VIDEO_CODEC_FACTORY_H
#define GELABBER_VIDEO_CODEC_FACTORY_H

#include <api/video_codecs/video_decoder_factory.h>
#include <api/video_codecs/video_encoder_factory.h>

#include <memory>

namespace gelabber
{
	std::unique_ptr<webrtc::VideoEncoderFactory> CreateVideoEncoderFactory();
	std::unique_ptr<webrtc::VideoDecoderFactory> CreateVideoDecoderFactory();
	// The same decoders for a file's video (gm_video_decoder), which put out
	// every picture: one that piles up behind a slow receiver waits for it.
	std::unique_ptr<webrtc::VideoDecoderFactory> CreateFileVideoDecoderFactory();

	// Whether the encoders created from now on, by every encoder factory,
	// leave out the hardware ones; see gm_set_software_video_encoding.
	void SetSoftwareVideoEncoding(bool on);
} // namespace gelabber

#endif
