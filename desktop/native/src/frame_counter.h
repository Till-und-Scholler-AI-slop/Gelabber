// The sink behind gm_video_frame_fn: a video track's frames as I420 within
// the sink's limits (gm_video_sink_limits), for a consumer, a local source
// and a file's decoder alike.
#ifndef GELABBER_FRAME_COUNTER_H
#define GELABBER_FRAME_COUNTER_H

#include "gelabber_media.h"

#include <api/scoped_refptr.h>
#include <api/video/i420_buffer.h>
#include <api/video/video_frame.h>
#include <api/video/video_sink_interface.h>
#include <rtc_base/time_utils.h>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <mutex>
#include <optional>
#include <stdexcept>

namespace gelabber
{
	// Counts the frames of a video track and hands them, as I420 within the
	// sink's limits, to the sink the app set (its views of the stream).
	class FrameCounter : public webrtc::VideoSinkInterface<webrtc::VideoFrame>
	{
	public:
		void OnFrame(const webrtc::VideoFrame& frame) override
		{
			frames.fetch_add(1, std::memory_order_relaxed);
			width.store(frame.width(), std::memory_order_relaxed);
			height.store(frame.height(), std::memory_order_relaxed);

			std::lock_guard lock(sinkMutex);
			if (!sink || !Due(webrtc::TimeMicros()))
				return;
			auto i420 = frame.video_frame_buffer()->ToI420();
			if (!i420)
				return;
			const int sourceWidth  = i420->width();
			const int sourceHeight = i420->height();
			// The limits are for the picture as displayed.
			const bool sideways =
			  frame.rotation() == webrtc::kVideoRotation_90 || frame.rotation() == webrtc::kVideoRotation_270;
			int outWidth  = sourceWidth;
			int outHeight = sourceHeight;
			if (Fit(
			      sideways ? limits.max_height : limits.max_width,
			      sideways ? limits.max_width : limits.max_height,
			      outWidth,
			      outHeight))
			{
				// libyuv's box filter divides by a rounded-down reciprocal of
				// the box area: exact enough up to 16x16 source pixels per
				// pixel, visibly dark far beyond. Quarter the picture first.
				while (int64_t{ i420->width() } * i420->height() > int64_t{ 256 } * outWidth * outHeight)
				{
					auto quarter = webrtc::I420Buffer::Create((i420->width() + 3) / 4, (i420->height() + 3) / 4);
					quarter->ScaleFrom(*i420);
					i420 = quarter;
				}
				// One buffer for every frame: the sink reads it during the call only.
				if (!scaled || scaled->width() != outWidth || scaled->height() != outHeight)
					scaled = webrtc::I420Buffer::Create(outWidth, outHeight);
				scaled->ScaleFrom(*i420);
				i420 = scaled;
			}
			const gm_video_frame out{
				i420->width(),
				i420->height(),
				i420->DataY(),
				i420->DataU(),
				i420->DataV(),
				i420->StrideY(),
				i420->StrideU(),
				i420->StrideV(),
				static_cast<int>(frame.rotation()),
				frame.timestamp_us(),
				sourceWidth,
				sourceHeight,
			};
			sink(sinkUser, &out);
		}

		// Returns once no call to the previous sink runs any more.
		void SetSink(gm_video_frame_fn fn, void* user)
		{
			std::lock_guard lock(sinkMutex);
			sink     = fn;
			sinkUser = user;
		}

		void SetLimits(const gm_video_sink_limits* wanted)
		{
			const gm_video_sink_limits next = wanted ? *wanted : gm_video_sink_limits{ 0, 0, 0 };
			if (next.max_width < 0 || next.max_height < 0 || next.max_fps < 0)
				throw std::invalid_argument("video sink limits must not be negative");
			std::lock_guard lock(sinkMutex);
			limits = next;
			nextDue.reset();
			scaled = nullptr;
		}

		std::atomic<uint64_t> frames{ 0 };
		std::atomic<int> width{ 0 };
		std::atomic<int> height{ 0 };

	private:
		// Shrinks width x height to fit the limits (0: none), aspect kept, to
		// even dimensions. False when the picture fits as it is.
		static bool Fit(int maxWidth, int maxHeight, int& width, int& height)
		{
			const bool wide = maxWidth > 0 && width > maxWidth;
			const bool tall = maxHeight > 0 && height > maxHeight;
			if (!wide && !tall)
				return false;
			const int64_t w = width;
			const int64_t h = height;
			// The side that has to shrink more decides.
			if (wide && (!tall || int64_t{ maxWidth } * h <= int64_t{ maxHeight } * w))
			{
				height = static_cast<int>(h * maxWidth / w);
				width  = maxWidth;
			}
			else
			{
				width  = static_cast<int>(w * maxHeight / h);
				height = maxHeight;
			}
			width  = std::max(2, width & ~1);
			height = std::max(2, height & ~1);
			return true;
		}

		// Drops frames above max_fps the way libwebrtc's FramerateController
		// does: evenly, and half an interval lenient, so a stream at about the
		// limit loses nothing to jitter.
		bool Due(int64_t nowUs)
		{
			if (limits.max_fps <= 0)
				return true;
			const int64_t interval = 1'000'000 / limits.max_fps;
			if (nextDue)
			{
				const int64_t ahead = *nextDue - nowUs;
				if (ahead > -2 * interval && ahead < 2 * interval)
				{
					if (ahead > 0)
						return false;
					*nextDue += interval;
					return true;
				}
			}
			// The first frame, or one far off the schedule: start over.
			nextDue = nowUs + interval / 2;
			return true;
		}

		std::mutex sinkMutex;
		gm_video_frame_fn sink{ nullptr };
		void* sinkUser{ nullptr };
		gm_video_sink_limits limits{ 0, 0, 0 };
		std::optional<int64_t> nextDue;
		webrtc::scoped_refptr<webrtc::I420Buffer> scaled;
	};
} // namespace gelabber

#endif
