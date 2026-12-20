#include "gst_video_encoder.h"

#include "av1_obu.h"
#include "gst_common.h"

#include <api/environment/environment.h>
#include <api/video/encoded_image.h>
#include <api/video/i420_buffer.h>
#include <api/video/video_frame.h>
#include <api/video_codecs/scalability_mode.h>
#include <api/video_codecs/video_codec.h>
#include <api/video_codecs/video_encoder.h>
#include <common_video/h264/h264_bitstream_parser.h>
#include <modules/video_coding/include/video_codec_interface.h>
#include <modules/video_coding/include/video_error_codes.h>
#include <rtc_base/logging.h>

#include <glib-object.h>
#include <libyuv/convert_from.h>
#include <libyuv/planar_functions.h>

#include <algorithm>
#include <atomic>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <initializer_list>
#include <mutex>
#include <optional>
#include <thread>

namespace gelabber
{
	namespace
	{
		using namespace gst;

		bool IsSoftware(const std::string& element)
		{
			return element == "x264enc" || element == "openh264enc" || element == "av1enc";
		}

		// av1enc never passes AOM_EFLAG_FORCE_KF to libaom (GStreamer 1.24's
		// gstav1enc.c), so it drops the force-key-unit event. A new libaom
		// starts with a key frame, so Encode() restarts its pipeline instead.
		bool IgnoresKeyRequests(const std::string& element)
		{
			return element == "av1enc";
		}

		// openh264enc and av1enc take only I420; the others take NV12.
		bool TakesI420(const std::string& element)
		{
			return element == "openh264enc" || element == "av1enc";
		}

		// Bitrate property and unit per element (kbit/s except openh264enc).
		void SetBitrate(GstElement* encoder, const std::string& element, uint32_t bps)
		{
			const uint32_t value = element == "openh264enc" ? bps : std::max<uint32_t>(1, bps / 1000);
			SetArg(encoder, element == "av1enc" ? "target-bitrate" : "bitrate", std::to_string(value).c_str());
		}

		// Low-latency, IDR-on-request, no B-frames, CBR.
		void ConfigureEncoder(GstElement* encoder, const std::string& element)
		{
			if (element == "nvh264enc")
			{
				SetFirst(encoder, "preset", { "p3", "low-latency-hq" });
				SetArg(encoder, "tune", "ultra-low-latency");
				SetFirst(encoder, "rc-mode", { "cbr", "cbr-ld-hq" });
				SetArg(encoder, "bframes", "0");
				SetArg(encoder, "zerolatency", "true");
				SetArg(encoder, "gop-size", "-1");
				SetArg(encoder, "aud", "false");
			}
			else if (element == "vah264enc" || element == "vah264lpenc")
			{
				SetArg(encoder, "rate-control", "cbr");
				SetArg(encoder, "b-frames", "0");
				SetArg(encoder, "ref-frames", "1");
				SetArg(encoder, "key-int-max", "1024");
				SetArg(encoder, "target-usage", "6");
				SetArg(encoder, "aud", "false");
			}
			else if (element == "vaapih264enc")
			{
				SetArg(encoder, "rate-control", "cbr");
				SetArg(encoder, "max-bframes", "0");
				SetArg(encoder, "keyframe-period", "1024");
				SetArg(encoder, "aud", "false");
			}
			else if (element == "x264enc")
			{
				SetArg(encoder, "tune", "zerolatency");
				SetArg(encoder, "speed-preset", "ultrafast");
				SetArg(encoder, "bframes", "0");
				SetArg(encoder, "key-int-max", "1024");
				SetArg(encoder, "pass", "cbr");
			}
			else if (element == "openh264enc")
			{
				SetArg(encoder, "rate-control", "bitrate");
				SetArg(encoder, "gop-size", "1024");
				SetArg(encoder, "complexity", "low");
			}
			else if (element == "nvav1enc")
			{
				SetFirst(encoder, "preset", { "p3", "low-latency-hq" });
				SetArg(encoder, "tune", "ultra-low-latency");
				SetFirst(encoder, "rc-mode", { "cbr", "cbr-ld-hq" });
				SetArg(encoder, "b-frames", "0");
				SetArg(encoder, "zero-reorder-delay", "true");
				SetArg(encoder, "gop-size", "-1");
			}
			else if (element == "vaav1enc" || element == "vaav1lpenc")
			{
				SetArg(encoder, "rate-control", "cbr");
				// One frame per group and one reference: no frames held back
				// for later ones.
				SetArg(encoder, "gf-group-size", "1");
				SetArg(encoder, "ref-frames", "1");
				SetArg(encoder, "key-int-max", "1024");
				SetArg(encoder, "target-usage", "6");
			}
			else if (element == "av1enc")
			{
				// libaom as a GStreamer element, for tests. Requested key frames
				// come from a restart (see IgnoresKeyRequests); this distance in
				// encoded frames is only a backstop.
				SetArg(encoder, "usage-profile", "realtime");
				SetArg(encoder, "cpu-used", "10");
				SetArg(encoder, "end-usage", "cbr");
				SetArg(encoder, "lag-in-frames", "0");
				SetArg(encoder, "keyframe-max-dist", "60");
				SetArg(encoder, "row-mt", "true");
			}
		}

		// What a codec's pipeline and RTP need beside the element.
		struct Format
		{
			webrtc::VideoCodecType type;
			// From the encoder on to the appsink. H264: h264parse re-sends
			// SPS/PPS with every IDR and splits access units, and the caps keep
			// the stream decodable as constrained baseline (the router's
			// preferred H264 profile). AV1: av1parse puts out temporal units
			// of OBUs with size fields, which libwebrtc's packetizer takes,
			// and marks the key frames.
			const char* tail;
			const char* parser;
		};

		const Format& FormatOf(SystemCodec codec)
		{
			static const Format h264{ webrtc::kVideoCodecH264,
				                      "video/x-h264,profile=(string){constrained-baseline,baseline} ! "
				                      "h264parse config-interval=-1 ! "
				                      "video/x-h264,stream-format=byte-stream,alignment=au",
				                      "h264parse" };
			static const Format av1{ webrtc::kVideoCodecAV1,
				                     "av1parse ! video/x-av1,stream-format=obu-stream,alignment=tu",
				                     "av1parse" };
			return codec == SystemCodec::kH264 ? h264 : av1;
		}

		bool IsIdr(const uint8_t* data, size_t size)
		{
			// Annex B: 00 00 01 or 00 00 00 01 start codes.
			for (size_t i = 0; i + 3 < size; ++i)
			{
				if (data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1)
				{
					if ((data[i + 3] & 0x1f) == 5)
						return true;
					i += 2;
				}
			}
			return false;
		}

		class GstEncoder : public webrtc::VideoEncoder
		{
		public:
			GstEncoder(SystemCodec codec, std::string element)
			  : codec(codec), format(FormatOf(codec)), element(std::move(element))
			{
			}

			~GstEncoder() override
			{
				Release();
			}

			int InitEncode(const webrtc::VideoCodec* settings, const Settings&) override
			{
				Release();
				if (!settings || settings->codecType != format.type || settings->width < 2 ||
				    settings->height < 2 || settings->numberOfSimulcastStreams > 1)
					return WEBRTC_VIDEO_CODEC_ERR_PARAMETER;
				// AV1 in one spatial and one temporal layer; libaom does the others.
				if (codec == SystemCodec::kAv1 &&
				    settings->GetScalabilityMode().value_or(webrtc::ScalabilityMode::kL1T1) != webrtc::ScalabilityMode::kL1T1)
					return WEBRTC_VIDEO_CODEC_FALLBACK_SOFTWARE;
				width  = settings->width & ~1;
				height = settings->height & ~1;
				fps    = std::max<int>(1, settings->maxFramerate);
				bitrate.store(std::max<uint32_t>(settings->startBitrate, 100) * 1000);
				return Start();
			}

			int32_t RegisterEncodeCompleteCallback(webrtc::EncodedImageCallback* callback) override
			{
				std::lock_guard lock(mutex);
				this->callback = callback;
				return WEBRTC_VIDEO_CODEC_OK;
			}

			int32_t Release() override
			{
				running = false;
				if (puller.joinable())
					puller.join();
				const auto& gst = Gst();
				if (pipeline)
					gst.element_set_state(pipeline, kStateNull);
				for (GstElement** element : { &src, &encoder, &sink })
				{
					if (*element)
						gst.object_unref(*element);
					*element = nullptr;
				}
				if (bus)
					gst.object_unref(bus);
				bus = nullptr;
				if (pipeline)
					gst.object_unref(pipeline);
				pipeline = nullptr;
				std::lock_guard lock(mutex);
				pending.clear();
				firstUs.reset();
				sequenceHeader.clear();
				return WEBRTC_VIDEO_CODEC_OK;
			}

			int32_t Encode(
			  const webrtc::VideoFrame& frame, const std::vector<webrtc::VideoFrameType>* types) override
			{
				if (!pipeline)
					return WEBRTC_VIDEO_CODEC_UNINITIALIZED;
				if (failed)
					return WEBRTC_VIDEO_CODEC_FALLBACK_SOFTWARE;
				if (bitrate.load() == 0)
					return WEBRTC_VIDEO_CODEC_OK;
				const auto& gst = Gst();

				const uint32_t target = bitrate.load();
				if (target != appliedBitrate)
				{
					SetBitrate(encoder, element, target);
					appliedBitrate = target;
				}

				const bool key = types && std::any_of(types->begin(), types->end(), [](auto type) {
					                 return type == webrtc::VideoFrameType::kVideoFrameKey;
				                 });
				if (key && IgnoresKeyRequests(element))
				{
					if (const int32_t result = RestartForKeyFrame(); result != WEBRTC_VIDEO_CODEC_OK)
						return result;
				}
				else if (key)
					gst.element_send_event(
					  encoder, gst.video_event_new_upstream_force_key_unit(kClockTimeNone, TRUE, ++keyCount));

				auto i420 = frame.video_frame_buffer()->ToI420();
				if (!i420)
					return WEBRTC_VIDEO_CODEC_ERROR;
				if (i420->width() != width || i420->height() != height)
				{
					auto scaled = webrtc::I420Buffer::Create(width, height);
					scaled->ScaleFrom(*i420);
					i420 = scaled;
				}
				// GStreamer's default layout for the caps, which the elements map the
				// buffer with (no GstVideoMeta): rows padded to four bytes, planes back to back.
				const auto round4  = [](int value) { return (value + 3) & ~3; };
				const int strideY  = round4(width);
				const int strideC  = TakesI420(element) ? round4(width / 2) : strideY;
				const size_t ySize = static_cast<size_t>(strideY) * height;
				const size_t cSize = static_cast<size_t>(strideC) * (height / 2);
				GstBuffer* buffer  = gst.buffer_new_allocate(
				  nullptr, ySize + (TakesI420(element) ? 2 * cSize : cSize), nullptr);
				GstMapInfo map{};
				if (!buffer || !gst.buffer_map(buffer, &map, kMapWrite))
				{
					if (buffer)
						gst.mini_object_unref(buffer);
					return WEBRTC_VIDEO_CODEC_ERROR;
				}
				if (TakesI420(element))
					libyuv::I420Copy(
					  i420->DataY(),
					  i420->StrideY(),
					  i420->DataU(),
					  i420->StrideU(),
					  i420->DataV(),
					  i420->StrideV(),
					  map.data,
					  strideY,
					  map.data + ySize,
					  strideC,
					  map.data + ySize + cSize,
					  strideC,
					  width,
					  height);
				else
					libyuv::I420ToNV12(
					  i420->DataY(),
					  i420->StrideY(),
					  i420->DataU(),
					  i420->StrideU(),
					  i420->DataV(),
					  i420->StrideV(),
					  map.data,
					  strideY,
					  map.data + ySize,
					  strideC,
					  width,
					  height);
				gst.buffer_unmap(buffer, &map);

				const int64_t nowUs = frame.timestamp_us();
				GstClockTime pts;
				{
					std::lock_guard lock(mutex);
					if (!firstUs)
						firstUs = nowUs;
					pts = kPtsBase + static_cast<GstClockTime>(std::max<int64_t>(0, nowUs - *firstUs)) * 1000;
					if (!pending.empty() && pts <= pending.back().pts)
						pts = pending.back().pts + 1;
					pending.push_back({ pts,
					                    frame.rtp_timestamp(),
					                    frame.ntp_time_ms(),
					                    frame.render_time_ms(),
					                    frame.rotation(),
					                    frame.color_space() });
					// Bounded: the encoder may drop frames.
					while (pending.size() > 64)
						pending.pop_front();
				}
				buffer->pts      = pts;
				buffer->dts      = kClockTimeNone;
				buffer->duration = kSecond / fps;
				// Takes the buffer.
				if (gst.app_src_push_buffer(src, buffer) != 0)
					return WEBRTC_VIDEO_CODEC_ERROR;
				return WEBRTC_VIDEO_CODEC_OK;
			}

			void SetRates(const RateControlParameters& parameters) override
			{
				bitrate.store(parameters.bitrate.get_sum_bps());
			}

			EncoderInfo GetEncoderInfo() const override
			{
				EncoderInfo info;
				info.supports_native_handle         = false;
				info.implementation_name            = "GStreamer " + element;
				info.is_hardware_accelerated        = !IsSoftware(element);
				info.supports_simulcast             = false;
				info.requested_resolution_alignment = 2;
				// libwebrtc reads no QP from AV1 (see Deliver).
				info.scaling_settings =
				  codec == SystemCodec::kH264 ? ScalingSettings(24, 37) : ScalingSettings(ScalingSettings::kOff);
				info.preferred_pixel_formats        = { webrtc::VideoFrameBuffer::Type::kI420,
					                                    webrtc::VideoFrameBuffer::Type::kNV12 };
				return info;
			}

		private:
			struct Pending
			{
				GstClockTime pts;
				uint32_t rtpTimestamp;
				int64_t ntpMs;
				int64_t renderMs;
				webrtc::VideoRotation rotation;
				std::optional<webrtc::ColorSpace> colorSpace;
			};

			// The pipeline for the size, rate and bitrate InitEncode set.
			int32_t Start()
			{
				const std::string description =
				  "appsrc name=src is-live=true format=time block=false max-buffers=3 "
				  "caps=video/x-raw,format=" +
				  std::string(TakesI420(element) ? "I420" : "NV12") + ",width=" +
				  std::to_string(width) + ",height=" + std::to_string(height) + ",framerate=" +
				  std::to_string(fps) + "/1 ! queue max-size-buffers=2 leaky=downstream ! " + element +
				  " name=enc ! " + format.tail + " ! appsink name=sink sync=false max-buffers=8 drop=false";
				const auto& gst = Gst();
				GError* error   = nullptr;
				pipeline        = gst.parse_launch(description.c_str(), &error);
				if (!pipeline || error)
				{
					RTC_LOG(LS_WARNING) << "GStreamer " << element
					                    << " pipeline: " << (error ? error->message : "?");
					if (error)
						g_error_free(error);
					Release();
					return WEBRTC_VIDEO_CODEC_FALLBACK_SOFTWARE;
				}
				src     = gst.bin_get_by_name(pipeline, "src");
				encoder = gst.bin_get_by_name(pipeline, "enc");
				sink    = gst.bin_get_by_name(pipeline, "sink");
				bus     = gst.element_get_bus(pipeline);
				if (!src || !encoder || !sink || !bus)
				{
					Release();
					return WEBRTC_VIDEO_CODEC_FALLBACK_SOFTWARE;
				}
				ConfigureEncoder(encoder, element);
				SetBitrate(encoder, element, bitrate.load());
				appliedBitrate = bitrate.load();
				if (gst.element_set_state(pipeline, kStatePlaying) == kStateChangeFailure || CheckBus())
				{
					RTC_LOG(LS_WARNING) << "GStreamer " << element << " did not start";
					Release();
					return WEBRTC_VIDEO_CODEC_FALLBACK_SOFTWARE;
				}
				failed       = false;
				firstPending = true;
				running      = true;
				puller       = std::thread([this] { Pull(); });
				RTC_LOG(LS_INFO) << "GStreamer " << CodecName(codec) << " " << element << " " << width << "x"
				                 << height << "@" << fps;
				return WEBRTC_VIDEO_CODEC_OK;
			}

			// For an encoder that ignores key frame requests: a new pipeline,
			// whose first frame is a key frame. Requests until that frame is
			// out are already answered, so they restart nothing.
			int32_t RestartForKeyFrame()
			{
				if (firstPending)
					return WEBRTC_VIDEO_CODEC_OK;
				RTC_LOG(LS_INFO) << "GStreamer " << element << " restarts for a key frame";
				Release();
				return Start();
			}

			// True when the pipeline reported an error.
			bool CheckBus()
			{
				return PopErrors(bus, element);
			}

			void Pull()
			{
				const auto& gst = Gst();
				webrtc::H264BitstreamParser parser;
				while (running)
				{
					if (CheckBus())
					{
						// Encode() hands over to the software encoder.
						failed = true;
						return;
					}
					GstSample* sample = gst.app_sink_try_pull_sample(sink, kSecond / 20);
					if (!sample)
						continue;
					GstBuffer* buffer = gst.sample_get_buffer(sample);
					GstMapInfo map{};
					if (buffer && gst.buffer_map(buffer, &map, kMapRead))
					{
						const bool delta = buffer->mini_object.flags & kBufferFlagDeltaUnit;
						Deliver(parser, buffer->pts, delta, map.data, map.size);
						gst.buffer_unmap(buffer, &map);
					}
					gst.mini_object_unref(sample);
					// The encoder's first frame is out (delivered or not): the
					// next key frame request needs a restart again.
					firstPending = false;
				}
			}

			void Deliver(
			  webrtc::H264BitstreamParser& parser, GstClockTime pts, bool delta, const uint8_t* data, size_t size)
			{
				std::lock_guard lock(mutex);
				// Frames the encoder dropped stay in front of the match.
				while (!pending.empty() && pending.front().pts < pts)
					pending.pop_front();
				if (pending.empty() || pending.front().pts != pts || !callback || size == 0)
					return;
				const Pending meta = pending.front();
				pending.pop_front();

				webrtc::EncodedImage image;
				webrtc::CodecSpecificInfo info;
				info.codecType = format.type;
				bool key;
				if (codec == SystemCodec::kH264)
				{
					image.SetEncodedData(webrtc::EncodedImageBuffer::Create(data, size));
					key = IsIdr(data, size);
					parser.ParseBitstream(image);
					image.qp_ = parser.GetLastSliceQp().value_or(-1);
					info.codecSpecific.H264.packetization_mode = webrtc::H264PacketizationMode::NonInterleaved;
					info.codecSpecific.H264.temporal_idx       = webrtc::kNoTemporalIdx;
					info.codecSpecific.H264.idr_frame          = key;
					info.codecSpecific.H264.base_layer_sync    = false;
				}
				else
				{
					// av1parse marks every temporal unit but a key frame's.
					key = !delta;
					if (auto header = av1::SequenceHeader(data, size); !header.empty())
						sequenceHeader = std::move(header);
					if (key)
					{
						const auto unit = av1::WithSequenceHeader(data, size, sequenceHeader);
						image.SetEncodedData(webrtc::EncodedImageBuffer::Create(unit.data(), unit.size()));
					}
					else
						image.SetEncodedData(webrtc::EncodedImageBuffer::Create(data, size));
				}
				image._encodedWidth  = width;
				image._encodedHeight = height;
				image.SetRtpTimestamp(meta.rtpTimestamp);
				image.ntp_time_ms_     = meta.ntpMs;
				image.capture_time_ms_ = meta.renderMs;
				image.rotation_        = meta.rotation;
				image.SetColorSpace(meta.colorSpace);
				image._frameType = key ? webrtc::VideoFrameType::kVideoFrameKey : webrtc::VideoFrameType::kVideoFrameDelta;
				callback->OnEncodedImage(image, &info);
			}

			const SystemCodec codec;
			const Format& format;
			const std::string element;
			GstElement* pipeline{ nullptr };
			GstElement* src{ nullptr };
			GstElement* encoder{ nullptr };
			GstElement* sink{ nullptr };
			GstBus* bus{ nullptr };
			int width{ 0 };
			int height{ 0 };
			int fps{ 30 };
			std::atomic<uint32_t> bitrate{ 0 };
			uint32_t appliedBitrate{ 0 };
			guint keyCount{ 0 };
			std::atomic<bool> running{ false };
			std::atomic<bool> failed{ false };
			// From Start() until the pipeline puts out its first frame.
			std::atomic<bool> firstPending{ false };
			std::thread puller;
			std::mutex mutex;
			webrtc::EncodedImageCallback* callback{ nullptr };
			std::deque<Pending> pending;
			std::optional<int64_t> firstUs;
			// AV1: the last sequence header, for key frames without one.
			std::vector<uint8_t> sequenceHeader;
		};

		class GstEncoderFactory : public webrtc::VideoEncoderFactory
		{
		public:
			GstEncoderFactory(SystemCodec codec, std::string element, std::vector<webrtc::SdpVideoFormat> formats)
			  : codec(codec), element(std::move(element)), formats(std::move(formats))
			{
			}

			std::vector<webrtc::SdpVideoFormat> GetSupportedFormats() const override
			{
				return formats;
			}

			std::unique_ptr<webrtc::VideoEncoder> Create(
			  const webrtc::Environment&, const webrtc::SdpVideoFormat&) override
			{
				return std::make_unique<GstEncoder>(codec, element);
			}

		private:
			const SystemCodec codec;
			const std::string element;
			const std::vector<webrtc::SdpVideoFormat> formats;
		};
	} // namespace

	namespace
	{
		// What every encoder pipeline needs; h264parse and av1parse
		// (gst-plugins-bad) split the encoder output into access units or
		// temporal units.
		bool CanEncode(SystemCodec codec)
		{
			if (!Gst().ok)
				return false;
			const char* parser = FormatOf(codec).parser;
			if (!HasElement("appsrc") || !HasElement("appsink") || !HasElement(parser))
			{
				RTC_LOG(LS_INFO) << "GStreamer lacks appsrc/appsink/" << parser << "; no " << CodecName(codec)
				                 << " encoder";
				return false;
			}
			return true;
		}

		std::string FirstElement(std::initializer_list<const char*> candidates)
		{
			for (const char* candidate : candidates)
				if (HasElement(candidate))
					return candidate;
			return {};
		}

		const char* Override(SystemCodec codec)
		{
			return std::getenv(codec == SystemCodec::kH264 ? "GELABBER_H264_ENCODER" : "GELABBER_AV1_ENCODER");
		}
	} // namespace

	std::string FindGstEncoder(SystemCodec codec)
	{
		const char* forced = Override(codec);
		if (forced && std::strcmp(forced, "none") == 0)
			return {};
		if (!CanEncode(codec))
			return {};
		if (forced && *forced)
		{
			if (HasElement(forced))
				return forced;
			RTC_LOG(LS_WARNING) << (codec == SystemCodec::kH264 ? "GELABBER_H264_ENCODER=" : "GELABBER_AV1_ENCODER=")
			                    << forced << " not found";
			return {};
		}
		const auto hardware = codec == SystemCodec::kH264
		                        ? FirstElement({ "nvh264enc", "vah264enc", "vah264lpenc", "vaapih264enc" })
		                        : FirstElement({ "nvav1enc", "vaav1enc", "vaav1lpenc" });
		if (!hardware.empty())
			return hardware;
		RTC_LOG(LS_INFO) << "no hardware " << CodecName(codec) << " encoder in GStreamer";
		return FindGstSoftwareEncoder(codec);
	}

	std::string FindGstSoftwareEncoder(SystemCodec codec)
	{
		// AV1 on the CPU is libaom's.
		if (codec != SystemCodec::kH264)
			return {};
		const char* forced = Override(codec);
		if (forced && std::strcmp(forced, "none") == 0)
			return {};
		if (!CanEncode(codec))
			return {};
		if (forced && IsSoftware(forced))
			return HasElement(forced) ? forced : "";
		return FirstElement({ "openh264enc", "x264enc" });
	}

	bool IsHardwareEncoder(const std::string& element)
	{
		return !element.empty() && !IsSoftware(element);
	}

	std::unique_ptr<webrtc::VideoEncoder> CreateGstEncoder(SystemCodec codec, const std::string& element)
	{
		return std::make_unique<GstEncoder>(codec, element);
	}

	std::unique_ptr<webrtc::VideoEncoderFactory> CreateGstEncoderFactory(
	  SystemCodec codec, const std::string& element, std::vector<webrtc::SdpVideoFormat> formats)
	{
		return std::make_unique<GstEncoderFactory>(codec, element, std::move(formats));
	}
} // namespace gelabber
