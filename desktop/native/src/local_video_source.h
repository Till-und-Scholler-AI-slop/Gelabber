// Video sources the core drives itself (test pattern, screen, camera).
#ifndef GELABBER_LOCAL_VIDEO_SOURCE_H
#define GELABBER_LOCAL_VIDEO_SOURCE_H

#include "background_filter.h"

#include <api/scoped_refptr.h>
#include <api/video/i420_buffer.h>
#include <api/video/video_frame_buffer.h>
#include <media/base/adapted_video_track_source.h>

#include <atomic>
#include <chrono>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace gelabber
{
	class LocalVideoSource : public webrtc::AdaptedVideoTrackSource
	{
	public:
		// Both sides of every frame are a multiple of this: up to three
		// columns and rows are cropped away. A simulcast layer is the frame
		// divided by its scaleResolutionDownBy, and libvpx (VP8) encodes a
		// producer's layers only when each has exactly the top
		// layer's aspect; a 1366x768 screen over layers of 4 and 1 would be
		// 342x192 below 1366x768, which they refuse, and nothing is sent. 4
		// is the largest factor the web client asks for
		// (web/src/voice/mediasoupConnection.ts), so its layers fit from the
		// first frame on. Other factors reach the source as an encoder's
		// wants a frame later (SimulcastAlignedEncoder in video_codec_factory.cc).
		static constexpr int kResolutionAlignment = 4;

		// `fps`: the rate the source's own loop runs at; 0 where the device
		// paces the source (a camera).
		explicit LocalVideoSource(int fps = 0) : webrtc::AdaptedVideoTrackSource(kResolutionAlignment), fps(fps)
		{
		}

		// The running source's rate from its next frame on, without opening
		// the picker again. False where the device paces it.
		bool SetFps(int next)
		{
			if (fps == 0)
				return false;
			fps = next;
			return true;
		}

		// Stops producing frames; idempotent, safe before destruction.
		virtual void Stop() = 0;
		// JSON object with at least {"state": "..."}; see gm_source_state.
		virtual std::string StateJson() const = 0;

		SourceState state() const override
		{
			return kLive;
		}
		bool remote() const override
		{
			return false;
		}
		std::optional<bool> needs_denoising() const override
		{
			return false;
		}

	protected:
		// Until the next frame of a source that runs at `fps`.
		std::chrono::microseconds FrameInterval() const
		{
			return std::chrono::microseconds(1'000'000 / fps);
		}

		// What the track's consumers want of a frame: its size, and the part
		// of the source it shows.
		struct Adapted
		{
			int width;
			int height;
			int cropWidth;
			int cropHeight;
			int cropX;
			int cropY;
		};

		// None where nobody wants the frame, and as well where the alignment
		// leaves nothing of it: a window a few pixels high comes out with no
		// rows at all.
		std::optional<Adapted> Adapt(int width, int height, int64_t timeUs)
		{
			Adapted to{};
			if (
			  !AdaptFrame(
			    width,
			    height,
			    timeUs,
			    &to.width,
			    &to.height,
			    &to.cropWidth,
			    &to.cropHeight,
			    &to.cropX,
			    &to.cropY) ||
			  to.width <= 0 || to.height <= 0)
				return std::nullopt;
			return to;
		}

		static webrtc::scoped_refptr<webrtc::VideoFrameBuffer> Scaled(
		  webrtc::scoped_refptr<webrtc::VideoFrameBuffer> buffer, const Adapted& to)
		{
			if (to.width == buffer->width() && to.height == buffer->height())
				return buffer;
			auto scaled = webrtc::I420Buffer::Create(to.width, to.height);
			scaled->CropAndScaleFrom(*buffer->ToI420(), to.cropX, to.cropY, to.cropWidth, to.cropHeight);
			return scaled;
		}

	private:
		std::atomic<int> fps;
	};

	struct ScreenOptions
	{
		enum class Type
		{
			Any,
			Screen,
			Window,
		};
		Type type{ Type::Any };
		int fps{ 30 };
		bool cursor{ true };
	};

	struct CameraInfo
	{
		std::string id;
		std::string name;
	};

	struct CameraOptions
	{
		// Empty: the first camera.
		std::string device;
		int width{ 1280 };
		int height{ 720 };
		int fps{ 30 };
		// Empty: none. Else an effect's name for `backgroundFilter`.
		std::string background;
		std::optional<BackgroundFilterApi> backgroundFilter;
	};

	// Cameras the platform's capture module sees.
	std::vector<CameraInfo> ListCameras();
	// Starts capturing from a camera at the closest supported format.
	// Throws when the camera is missing or busy.
	webrtc::scoped_refptr<LocalVideoSource> CreateCameraSource(const CameraOptions& options);

	// Screen or window chosen in the desktop's own picker. Starts capturing
	// right away; the picker opens asynchronously. Throws when the platform
	// has no supported capture path.
	webrtc::scoped_refptr<LocalVideoSource> CreateScreenSource(const ScreenOptions& options);
} // namespace gelabber

#endif
