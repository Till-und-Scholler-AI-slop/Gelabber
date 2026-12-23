// "Echo-Unterdrückung für den ganzen Systemton" (GEL-263): which sound the
// echo canceller compares the microphone with. Normally the call's own
// playout; with the switch on, everything the call's output device plays, so
// that a game on the speakers is known to it as well. One replaces the other:
// the device's sound has the call in it already.
//
// The device's sound is read only while it has a use (the switch, echo
// cancellation and a running microphone) and goes nowhere but into the echo
// canceller. While it cannot be read, the playout is the reference as without
// the switch.
//
// The system's default output may change during a call. The device module
// chooses its endpoint when the playout opens and stays on it, so while it
// plays, the sound is read from that endpoint: the call's voices are there.
//
// Free of libwebrtc (../tests/system_echo_test.cc); echo_reference.h puts it
// in front of the audio processing.
#ifndef GELABBER_SYSTEM_ECHO_H
#define GELABBER_SYSTEM_ECHO_H

#include "loopback_timeline.h"
#include "sound_capture.h"

#include <atomic>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <utility>

namespace gelabber
{
	class SystemEcho
	{
	public:
		using Open = std::function<std::unique_ptr<SoundCapture>(const std::string& output, SoundCapture::Events)>;
		struct System
		{
			// Null where the system cannot do it.
			Open open;
			// The endpoint that is the default now; "" when unknown.
			std::function<std::string()> defaultOutput;
		};
		// 10 ms of planar samples, LoopbackTimeline::kChannels, for the echo
		// canceller.
		using Feed = std::function<void(const float* const* channels, int sampleRate)>;

		SystemEcho(System system, Feed feed) : system(std::move(system)), feed(std::move(feed))
		{
		}

		void SetWanted(bool on)
		{
			std::lock_guard lock(mutex);
			wanted = on;
			Update();
		}
		void SetEchoCancellation(bool on)
		{
			std::lock_guard lock(mutex);
			echoCancellation = on;
			Update();
		}
		void SetCapturing(bool on)
		{
			std::lock_guard lock(mutex);
			capturing = on;
			Update();
		}
		// The output the call plays on, by its id; "" is the default.
		void SetOutput(const std::string& id)
		{
			std::lock_guard lock(mutex);
			output = id;
			Update();
		}
		// The playout opened its endpoint, or closed it.
		void SetPlaying(bool on)
		{
			std::string endpoint;
			if (on && system.defaultOutput)
				endpoint = system.defaultOutput();
			std::lock_guard lock(mutex);
			playingOn = std::move(endpoint);
			Update();
		}

		// Whether the call's own playout must stay out of the echo canceller.
		bool ReplacesPlayout() const
		{
			return delivers;
		}

		// "playout", "system", or "unavailable": wanted, but the playout has
		// to do.
		const char* State() const
		{
			return delivers ? "system" : failed ? "unavailable" : "playout";
		}

	private:
		// With the mutex held. The capture's events never take it, so ending
		// the capture, which waits for them, may happen here.
		void Update()
		{
			const bool needed        = wanted && echoCancellation && capturing;
			const std::string& source = output.empty() ? playingOn : output;
			if (capture && (!needed || opened != source))
			{
				capture.reset();
				delivers = false;
			}
			if (!needed)
			{
				failed = false;
				return;
			}
			if (capture)
				return;
			if (!system.open)
			{
				failed = true;
				return;
			}
			failed  = false;
			opened  = source;
			capture = system.open(
			  source,
			  { [this](bool on) {
				   timeline.Reset();
				   delivers = on;
				   failed   = !on;
			   },
			    [this](const SoundPacket& packet) { timeline.Add(packet, feed); },
			    [this](double now) { timeline.Tick(now, feed); } });
		}

		const System system;
		const Feed feed;
		std::mutex mutex;
		bool wanted{ false };
		bool echoCancellation{ false };
		bool capturing{ false };
		std::string output;
		// The default endpoint when the playout opened, while it is open.
		std::string playingOn;
		// The output `capture` was opened for.
		std::string opened;
		std::atomic<bool> delivers{ false };
		std::atomic<bool> failed{ false };
		// The capture's thread only.
		LoopbackTimeline timeline;
		std::unique_ptr<SoundCapture> capture;
	};
} // namespace gelabber

#endif
