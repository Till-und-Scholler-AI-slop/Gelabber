#include "file_video_decoder.h"

#include "video_codec_factory.h"

#include <api/environment/environment_factory.h>
#include <api/video/encoded_image.h>
#include <api/video/video_codec_type.h>
#include <api/video_codecs/sdp_video_format.h>
#include <modules/video_coding/include/video_error_codes.h>

#include <algorithm>
#include <chrono>
#include <optional>
#include <stdexcept>
#include <thread>

namespace gelabber
{
	namespace
	{
		// Units kept for the picture they may still bring: one that yields
		// none (a VP8 alt-ref frame, a unit the decoder dropped) leaves.
		constexpr size_t kKept = 64;

		// Units decoded without a picture coming out, after which Decode()
		// waits for one. A decoder on a thread of its own (GStreamer) takes a
		// burst, as a seek decodes from the keyframe on, faster than it puts
		// out pictures, and counts as stuck after 60 units without one. H264
		// holds back at most 16.
		constexpr int kAhead = 17;

		// How long Decode() waits for that picture before it goes on: the
		// decoder dropped units.
		constexpr auto kStall = std::chrono::seconds(1);

		webrtc::VideoCodecType CodecType(const std::string& codec)
		{
			if (codec == "VP8")
				return webrtc::kVideoCodecVP8;
			if (codec == "VP9")
				return webrtc::kVideoCodecVP9;
			if (codec == "H264")
				return webrtc::kVideoCodecH264;
			if (codec == "AV1")
				return webrtc::kVideoCodecAV1;
			throw std::invalid_argument("codec must be VP8, VP9, H264 or AV1");
		}
	} // namespace

	FileVideoDecoder::FileVideoDecoder(
	  const std::string& codec, const gm_video_sink_limits* limits, gm_video_frame_fn fn, void* user)
	  : env(webrtc::CreateEnvironment())
	{
		const auto type = CodecType(codec);
		if (!fn)
			throw std::invalid_argument("a video decoder needs a sink");
		sink.SetLimits(limits);
		sink.SetSink(fn, user);
		// The factory lists H264 only where the system has a decoder.
		auto factory       = CreateFileVideoDecoderFactory();
		const auto formats = factory->GetSupportedFormats();
		const auto format  = std::find_if(formats.begin(), formats.end(), [&](const webrtc::SdpVideoFormat& format) {
			return format.name == codec;
		});
		if (format == formats.end() || !(decoder = factory->Create(env, *format)))
			throw std::runtime_error("no " + codec + " decoder on this system");
		settings.set_codec_type(type);
		settings.set_number_of_cores(static_cast<int>(std::max(1u, std::thread::hardware_concurrency())));
		if (!decoder->Configure(settings))
			throw std::runtime_error("the " + codec + " decoder did not start");
		decoder->RegisterDecodeCompleteCallback(this);
	}

	FileVideoDecoder::~FileVideoDecoder()
	{
		// Waits for a picture the sink is busy with; none follows. The decoder
		// goes next, as the last member.
		sink.SetSink(nullptr, nullptr);
	}

	void FileVideoDecoder::Decode(const uint8_t* data, size_t size, int64_t timestampUs, bool keyframe)
	{
		if (!data || size == 0)
			throw std::invalid_argument("a video unit must not be empty");
		if (awaitingKeyframe && !keyframe)
			throw std::runtime_error("the decoder waits for a keyframe");
		webrtc::EncodedImage image;
		image.SetEncodedData(webrtc::EncodedImageBuffer::Create(data, size));
		image.SetFrameType(keyframe ? webrtc::VideoFrameType::kVideoFrameKey : webrtc::VideoFrameType::kVideoFrameDelta);
		int32_t result = Submit(image, timestampUs);
		if (result < 0)
		{
			// A decoder may refuse every unit after one it refused or could
			// not finish (dav1d keeps the rest of a broken unit): a fresh one
			// goes on at a keyframe, this one if it is.
			awaitingKeyframe = true;
			Restart();
			if (keyframe)
				result = Submit(image, timestampUs);
		}
		awaitingKeyframe = result < 0;
		if (awaitingKeyframe)
			throw std::runtime_error("the decoder refused the unit (" + std::to_string(result) + ")");
	}

	int32_t FileVideoDecoder::Submit(webrtc::EncodedImage& image, int64_t timestampUs)
	{
		uint32_t rtpTimestamp;
		{
			std::unique_lock lock(mutex);
			if (!output.wait_for(lock, kStall, [this] { return sinceOutput < kAhead; }))
				sinceOutput = 0;
			rtpTimestamp = ++count;
			submitted.push_back({ rtpTimestamp, timestampUs });
			while (submitted.size() > kKept)
				submitted.pop_front();
			++sinceOutput;
		}
		image.SetRtpTimestamp(rtpTimestamp);
		// Outside the lock: the software decoders hand out the picture from
		// within.
		const int32_t result = decoder->Decode(image, 0);
		if (result < 0)
		{
			std::lock_guard lock(mutex);
			std::erase_if(submitted, [&](const Submitted& unit) { return unit.rtpTimestamp == rtpTimestamp; });
		}
		return result;
	}

	void FileVideoDecoder::Restart()
	{
		// Ends the thread a decoder may have; pictures on their way are lost.
		decoder->Release();
		{
			std::lock_guard lock(mutex);
			submitted.clear();
			sinceOutput = 0;
		}
		if (!decoder->Configure(settings))
			throw std::runtime_error("the decoder did not start again");
		decoder->RegisterDecodeCompleteCallback(this);
	}

	int32_t FileVideoDecoder::Decoded(webrtc::VideoFrame& frame)
	{
		std::optional<int64_t> timestampUs;
		{
			std::lock_guard lock(mutex);
			sinceOutput = 0;
			const auto unit = std::find_if(submitted.begin(), submitted.end(), [&](const Submitted& unit) {
				return unit.rtpTimestamp == frame.rtp_timestamp();
			});
			if (unit != submitted.end())
			{
				timestampUs = unit->timestampUs;
				submitted.erase(unit);
			}
		}
		output.notify_all();
		if (timestampUs)
		{
			frame.set_timestamp_us(*timestampUs);
			sink.OnFrame(frame);
		}
		return WEBRTC_VIDEO_CODEC_OK;
	}
} // namespace gelabber
