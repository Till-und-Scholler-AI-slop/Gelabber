// Sound read from a device by the core itself, past libwebrtc's device
// module: what an output device plays (the echo canceller's reference,
// system_echo.h) and a microphone in raw mode (audio_pipeline.h). Windows
// only (sound_capture_win.cc); the interface has no Windows types, so that
// its users run in a plain test.
#ifndef GELABBER_SOUND_CAPTURE_H
#define GELABBER_SOUND_CAPTURE_H

#include <cstddef>
#include <functional>
#include <memory>
#include <set>
#include <string>

namespace gelabber
{
	// Interleaved samples, -1..1, as the device has them.
	struct SoundPacket
	{
		const float* samples{ nullptr };
		size_t frames{ 0 };
		size_t channels{ 0 };
		int sampleRate{ 0 };
		// When the first frame was recorded and what the time is, in seconds
		// of one clock.
		double start{ 0 };
		double now{ 0 };
	};

	class SoundCapture
	{
	public:
		// Called on the capture's own thread, one after the other.
		struct Events
		{
			// The device delivers, or does not any more. It is tried again
			// until the capture ends. A raw microphone says false also while
			// the one that took its place delivers without raw mode.
			std::function<void(bool)> running;
			std::function<void(const SoundPacket&)> packet;
			// About every 10 ms after the packets there were, if any.
			std::function<void(double now)> tick;
		};

		// No event runs any more once this returns.
		virtual ~SoundCapture() = default;
	};

	// Everything the output device `id` plays ("" = the system's default, also
	// after it changes), of every program. Returns at once; Events::running
	// tells how it went.
	std::unique_ptr<SoundCapture> CaptureSystemSound(const std::string& id, SoundCapture::Events events);

	// The id of the system's default output now, "" when there is none.
	std::string DefaultOutput();

	// The microphone `id` without the processing of Windows and its driver.
	// Null when the device has no raw mode or does not open in it.
	std::unique_ptr<SoundCapture> CaptureRawMicrophone(const std::string& id, SoundCapture::Events events);

	// The microphones with a raw mode, by id, "" for the system's default.
	std::set<std::string> RawMicrophones();
} // namespace gelabber

#endif
