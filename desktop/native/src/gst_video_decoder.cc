#include "gst_video_decoder.h"

#include "decoder_restart.h"
#include "gst_common.h"

#include <api/video/encoded_image.h>
#include <api/video/i420_buffer.h>
#include <api/video/video_frame.h>
#include <api/video_codecs/video_decoder.h>
#include <modules/video_coding/include/video_error_codes.h>
#include <rtc_base/logging.h>

#include <algorithm>
#include <atomic>
#include <chrono>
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
			return element == "avdec_h264" || element == "openh264dec" || element == "av1dec" ||
			       element == "dav1ddec";
		}

		// Inputs without a decoded frame after which a decoder counts as
		// stuck (two seconds at 30 fps): the decoders hold back a frame or
		// two, not dozens.
		constexpr int kStuckAfter = 60;

		// No frame delay: a call shows each frame as soon as it is decoded.
		void ConfigureDecoder(GstElement* decoder, const std::string& element)
		{
			if (element == "nvh264dec" || element == "nvav1dec")
				SetArg(decoder, "max-display-delay", "0");
			else if (element == "vaapih264dec")
				SetArg(decoder, "low-latency", "true");
			else if (element == "avdec_h264")
			{
				// Frame threads hold back as many frames as there are threads.
				SetArg(decoder, "thread-type", "slice");
				SetArg(decoder, "output-corrupt", "false");
			}
		}

		// From the appsrc on to the decoder. H264: h264parse turns
		// libwebrtc's access units (Annex B) into what the decoders take. AV1:
		// libwebrtc hands over temporal units of OBUs with size fields and
		// without a temporal delimiter, which av1parse completes.
		const char* HeadOf(SystemCodec codec)
		{
			return codec == SystemCodec::kH264 ? "video/x-h264,stream-format=byte-stream,alignment=au ! h264parse"
			                                   : "video/x-av1,stream-format=obu-stream,alignment=tu ! av1parse";
		}

		const char* ParserOf(SystemCodec codec)
		{
			return codec == SystemCodec::kH264 ? "h264parse" : "av1parse";
		}

		// The decoder runs in a GStreamer pipeline and hands frames back from
		// its own thread, as asynchronous hardware decoders do; libwebrtc
		// matches them to their input by RTP timestamp.
		class GstDecoder : public webrtc::VideoDecoder
		{
		public:
			GstDecoder(SystemCodec codec, std::string element, bool behindFallback, bool everyPicture)
			  : codec(codec), element(std::move(element)), behindFallback(behindFallback), everyPicture(everyPicture)
			{
			}

			~GstDecoder() override
			{
				Release();
			}

			bool Configure(const Settings& settings) override
			{
				Release();
				this->settings = settings;
				// videoconvert brings frames from GPU memory to I420 in system
				// memory.
				const std::string description =
				  "appsrc name=src is-live=true format=time block=false max-buffers=8 caps=" +
				  std::string(HeadOf(codec)) + " ! " + element +
				  " name=dec ! videoconvert ! video/x-raw,format=I420 ! "
				  "appsink name=sink sync=false max-buffers=4 drop=" +
				  (everyPicture ? "false" : "true");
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
					return false;
				}
				src     = gst.bin_get_by_name(pipeline, "src");
				decoder = gst.bin_get_by_name(pipeline, "dec");
				sink    = gst.bin_get_by_name(pipeline, "sink");
				bus     = gst.element_get_bus(pipeline);
				if (!src || !decoder || !sink || !bus)
				{
					Release();
					return false;
				}
				ConfigureDecoder(decoder, element);
				if (gst.element_set_state(pipeline, kStatePlaying) == kStateChangeFailure || PopErrors(bus, element))
				{
					RTC_LOG(LS_WARNING) << "GStreamer " << element << " did not start";
					Release();
					return false;
				}
				restart.Started();
				failed  = false;
				running = true;
				puller  = std::thread([this] { Pull(); });
				RTC_LOG(LS_INFO) << "GStreamer " << CodecName(codec) << " decoder " << element;
				return true;
			}

			int32_t Decode(const webrtc::EncodedImage& input, int64_t renderTimeMs) override
			{
				if (failed)
				{
					// Behind a fallback wrapper the pipeline starts afresh once,
					// after it has put out frames (decoder_restart.h); else the
					// wrapper moves to the software decoder and asks for a key
					// frame. Alone, the pipeline starts afresh at most once a
					// second.
					if (behindFallback && !restart.AfterFailure())
						return WEBRTC_VIDEO_CODEC_FALLBACK_SOFTWARE;
					const auto now = std::chrono::steady_clock::now();
					if (now - lastRestart < std::chrono::seconds(1))
						return WEBRTC_VIDEO_CODEC_ERROR;
					lastRestart = now;
					if (!Configure(settings))
						return WEBRTC_VIDEO_CODEC_ERROR;
					RTC_LOG(LS_WARNING) << "GStreamer " << element << " restarted";
					awaitingKey = true;
				}
				if (!pipeline)
					return WEBRTC_VIDEO_CODEC_UNINITIALIZED;
				// A fresh pipeline cannot decode a delta frame; the error makes
				// libwebrtc ask the sender for a key frame.
				if (awaitingKey)
				{
					if (input.FrameType() != webrtc::VideoFrameType::kVideoFrameKey)
						return WEBRTC_VIDEO_CODEC_ERROR;
					awaitingKey = false;
				}
				if (!input.data() || input.size() == 0)
					return WEBRTC_VIDEO_CODEC_ERR_PARAMETER;
				const auto& gst   = Gst();
				GstBuffer* buffer = gst.buffer_new_allocate(nullptr, input.size(), nullptr);
				GstMapInfo map{};
				if (!buffer || !gst.buffer_map(buffer, &map, kMapWrite))
				{
					if (buffer)
						gst.mini_object_unref(buffer);
					return WEBRTC_VIDEO_CODEC_ERROR;
				}
				std::memcpy(map.data, input.data(), input.size());
				gst.buffer_unmap(buffer, &map);

				GstClockTime pts;
				{
					std::lock_guard lock(mutex);
					// Only the order counts: one millisecond per frame.
					pts = kPtsBase + (++count) * (kSecond / 1000);
					const auto* colorSpace = input.ColorSpace();
					pending.push_back({ pts,
					                    input.RtpTimestamp(),
					                    input.NtpTimeMs(),
					                    renderTimeMs,
					                    input.rotation(),
					                    colorSpace ? std::optional(*colorSpace) : std::nullopt });
					// Bounded: the decoder drops what it cannot decode.
					while (pending.size() > 64)
						pending.pop_front();
					// A decoder that stops putting out frames without an error
					// on the bus hands over (or restarts) like a failed one.
					if (++sinceOutput > kStuckAfter)
					{
						RTC_LOG(LS_WARNING) << "GStreamer " << element << " puts out no frames";
						failed = true;
					}
				}
				buffer->pts      = pts;
				buffer->dts      = pts;
				buffer->duration = kClockTimeNone;
				// Takes the buffer.
				if (gst.app_src_push_buffer(src, buffer) != 0)
					return WEBRTC_VIDEO_CODEC_ERROR;
				return WEBRTC_VIDEO_CODEC_OK;
			}

			int32_t RegisterDecodeCompleteCallback(webrtc::DecodedImageCallback* callback) override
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
				for (GstElement** element : { &src, &decoder, &sink })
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
				sinceOutput = 0;
				return WEBRTC_VIDEO_CODEC_OK;
			}

			DecoderInfo GetDecoderInfo() const override
			{
				DecoderInfo info;
				info.implementation_name     = "GStreamer " + element;
				info.is_hardware_accelerated = !IsSoftware(element);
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

			void Pull()
			{
				const auto& gst = Gst();
				while (running)
				{
					if (PopErrors(bus, element))
					{
						// Decode() starts the pipeline afresh or hands over to
						// the software decoder.
						failed = true;
						return;
					}
					GstSample* sample = gst.app_sink_try_pull_sample(sink, kSecond / 20);
					if (!sample)
						continue;
					Deliver(sample);
					gst.mini_object_unref(sample);
				}
			}

			void Deliver(GstSample* sample)
			{
				const auto& gst = Gst();
				GstBuffer* buffer = gst.sample_get_buffer(sample);
				GstCaps* caps     = gst.sample_get_caps(sample);
				const GstStructure* structure = caps ? gst.caps_get_structure(caps, 0) : nullptr;
				gint width = 0, height = 0;
				if (!buffer || !structure || !gst.structure_get_int(structure, "width", &width) ||
				    !gst.structure_get_int(structure, "height", &height) || width < 1 || height < 1)
					return;
				// The planes as the decoder laid them out, else GStreamer's
				// default I420 layout (rows of four bytes, even heights).
				const auto round4 = [](int value) { return (value + 3) & ~3; };
				const int chromaHeight = (height + 1) / 2;
				gsize offset[3]        = { 0, 0, 0 };
				gint stride[3]         = { round4(width), round4((width + 1) / 2), round4((width + 1) / 2) };
				offset[1]              = static_cast<gsize>(stride[0]) * ((height + 1) & ~1);
				offset[2]              = offset[1] + static_cast<gsize>(stride[1]) * chromaHeight;
				if (const GstVideoMeta* meta = gst.buffer_get_video_meta(buffer); meta && meta->n_planes >= 3)
					for (int plane = 0; plane < 3; ++plane)
					{
						offset[plane] = meta->offset[plane];
						stride[plane] = meta->stride[plane];
					}
				GstMapInfo map{};
				if (!gst.buffer_map(buffer, &map, kMapRead))
					return;
				const gsize needed = std::max({ offset[0] + static_cast<gsize>(stride[0]) * height,
				                                offset[1] + static_cast<gsize>(stride[1]) * chromaHeight,
				                                offset[2] + static_cast<gsize>(stride[2]) * chromaHeight });
				if (map.size < needed || stride[0] < width || stride[1] < (width + 1) / 2)
				{
					gst.buffer_unmap(buffer, &map);
					return;
				}
				auto i420 = webrtc::I420Buffer::Copy(
				  width,
				  height,
				  map.data + offset[0],
				  stride[0],
				  map.data + offset[1],
				  stride[1],
				  map.data + offset[2],
				  stride[2]);
				const GstClockTime pts = buffer->pts;
				gst.buffer_unmap(buffer, &map);

				Pending meta;
				webrtc::DecodedImageCallback* target;
				{
					std::lock_guard lock(mutex);
					// Frames come out in display order. With B-frames (a file's
					// H264) an earlier input comes after a later one, and
					// GstVideoDecoder gives that one the previous frame's time
					// ("decreasing timestamp"): it is the oldest input before.
					// From then on it hands out the oldest time in flight.
					auto entry = std::find_if(
					  pending.begin(), pending.end(), [pts](const Pending& entry) { return entry.pts == pts; });
					if (entry == pending.end() && !pending.empty() && pending.front().pts < pts)
						entry = pending.begin();
					if (entry == pending.end() || !callback)
						return;
					meta = *entry;
					pending.erase(entry);
					sinceOutput = 0;
					target      = callback;
					restart.PutOut();
				}
				// Outside the lock: Decode() on libwebrtc's decoder thread
				// does not wait for the renderer.
				auto frame = webrtc::VideoFrame::Builder()
				               .set_video_frame_buffer(i420)
				               .set_rtp_timestamp(meta.rtpTimestamp)
				               .set_timestamp_ms(meta.renderMs)
				               .set_ntp_time_ms(meta.ntpMs)
				               .set_rotation(meta.rotation)
				               .set_color_space(meta.colorSpace)
				               .build();
				target->Decoded(frame, std::nullopt, std::nullopt);
			}

			const SystemCodec codec;
			const std::string element;
			const bool behindFallback;
			const bool everyPicture;
			std::chrono::steady_clock::time_point lastRestart{};
			bool awaitingKey{ false };
			DecoderRestart restart;
			Settings settings;
			GstElement* pipeline{ nullptr };
			GstElement* src{ nullptr };
			GstElement* decoder{ nullptr };
			GstElement* sink{ nullptr };
			GstBus* bus{ nullptr };
			uint64_t count{ 0 };
			int sinceOutput{ 0 };
			std::atomic<bool> running{ false };
			std::atomic<bool> failed{ false };
			std::thread puller;
			std::mutex mutex;
			webrtc::DecodedImageCallback* callback{ nullptr };
			std::deque<Pending> pending;
		};
	} // namespace

	namespace
	{
		bool CanDecode(SystemCodec codec)
		{
			if (!Gst().ok)
				return false;
			const char* parser = ParserOf(codec);
			if (!HasElement("appsrc") || !HasElement("appsink") || !HasElement(parser) || !HasElement("videoconvert"))
			{
				RTC_LOG(LS_INFO) << "GStreamer lacks appsrc/appsink/" << parser << "/videoconvert; no "
				                 << CodecName(codec) << " decoder";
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
			return std::getenv(codec == SystemCodec::kH264 ? "GELABBER_H264_DECODER" : "GELABBER_AV1_DECODER");
		}
	} // namespace

	std::string FindGstDecoder(SystemCodec codec)
	{
		const char* forced = Override(codec);
		if (forced && std::strcmp(forced, "none") == 0)
			return {};
		if (!CanDecode(codec))
			return {};
		if (forced && *forced)
		{
			if (HasElement(forced))
				return forced;
			RTC_LOG(LS_WARNING) << (codec == SystemCodec::kH264 ? "GELABBER_H264_DECODER=" : "GELABBER_AV1_DECODER=")
			                    << forced << " not found";
			return {};
		}
		const auto hardware = codec == SystemCodec::kH264
		                        ? FirstElement({ "nvh264dec", "vah264dec", "vaapih264dec" })
		                        : FirstElement({ "nvav1dec", "vaav1dec", "vaapiav1dec" });
		if (!hardware.empty())
			return hardware;
		RTC_LOG(LS_INFO) << "no hardware " << CodecName(codec) << " decoder in GStreamer";
		return FindGstSoftwareDecoder(codec);
	}

	std::string FindGstSoftwareDecoder(SystemCodec codec)
	{
		// AV1 on the CPU is dav1d's.
		if (codec != SystemCodec::kH264)
			return {};
		const char* forced = Override(codec);
		if (forced && std::strcmp(forced, "none") == 0)
			return {};
		if (!CanDecode(codec))
			return {};
		return FirstElement({ "avdec_h264", "openh264dec" });
	}

	bool IsHardwareDecoder(const std::string& element)
	{
		return !element.empty() && !IsSoftware(element);
	}

	std::unique_ptr<webrtc::VideoDecoder> CreateGstDecoder(
	  SystemCodec codec, const std::string& element, bool behindFallback, bool everyPicture)
	{
		return std::make_unique<GstDecoder>(codec, element, behindFallback, everyPicture);
	}
} // namespace gelabber
