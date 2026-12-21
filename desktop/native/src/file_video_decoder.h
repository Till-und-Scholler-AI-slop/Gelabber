// The video of a file, outside any call (gm_video_decoder): access units in,
// pictures out through the engine's decoder factory (video_codec_factory.h),
// so a file plays with the same decoders as a call, H264 only through the
// system's.
#ifndef GELABBER_FILE_VIDEO_DECODER_H
#define GELABBER_FILE_VIDEO_DECODER_H

#include "frame_counter.h"
#include "gelabber_media.h"

#include <api/environment/environment.h>
#include <api/video/encoded_image.h>
#include <api/video/video_frame.h>
#include <api/video_codecs/video_decoder.h>

#include <condition_variable>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <memory>
#include <mutex>
#include <string>

namespace gelabber
{
	class FileVideoDecoder : private webrtc::DecodedImageCallback
	{
	public:
		// codec: "VP8", "VP9", "H264" or "AV1". Throws when the system has no
		// decoder for it.
		FileVideoDecoder(const std::string& codec, const gm_video_sink_limits* limits, gm_video_frame_fn fn, void* user);
		// fn is not called again once this returns.
		~FileVideoDecoder() override;

		// Throws when the decoder refuses the unit.
		void Decode(const uint8_t* data, size_t size, int64_t timestampUs, bool keyframe);

	private:
		struct Submitted
		{
			uint32_t rtpTimestamp;
			int64_t timestampUs;
		};

		// The decoder's result for one unit.
		int32_t Submit(webrtc::EncodedImage& image, int64_t timestampUs);
		void Restart();
		int32_t Decoded(webrtc::VideoFrame& frame) override;

		const webrtc::Environment env;
		webrtc::VideoDecoder::Settings settings;
		FrameCounter sink;
		// The first unit, and the next one after a refused one, must be a
		// keyframe.
		bool awaitingKeyframe{ true };
		std::mutex mutex;
		std::condition_variable output;
		// The units on their way through the decoder by the RTP timestamp
		// each got, a counter, which the decoders hand back with its picture.
		std::deque<Submitted> submitted;
		uint32_t count{ 0 };
		// Units decoded since the last picture came out.
		int sinceOutput{ 0 };
		// Last, so that it goes first: a decoder with a thread of its own
		// (GStreamer) ends it before what Decoded() uses goes.
		std::unique_ptr<webrtc::VideoDecoder> decoder;
	};
} // namespace gelabber

#endif
