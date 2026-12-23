// An output device's sound as the echo canceller wants it: a block every
// 10 ms, without a gap (../tests/system_echo_test.cc).
//
// Windows hands out what a device plays only while something plays. The echo
// canceller counts blocks: with none for a pause, everything after it would
// seem to come earlier than it does. So a pause is filled with silence, and
// sound after it starts where its time stamp says. While packets follow each
// other, the device's own clock sets the pace; the time stamps only decide at
// a break, so a device clock that is slightly off moves nothing.
#ifndef GELABBER_LOOPBACK_TIMELINE_H
#define GELABBER_LOOPBACK_TIMELINE_H

#include "sound_capture.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <vector>

namespace gelabber
{
	class LoopbackTimeline
	{
	public:
		static constexpr size_t kChannels = 2;
		// Closer than this, a packet follows the one before.
		static constexpr double kBreak = 0.005;
		// Without a packet for longer, nothing plays; the silence stays this
		// far behind the time, for a packet that is only late.
		static constexpr double kPause = 0.040;
		static constexpr double kBehind = 0.020;

		void Reset()
		{
			left.clear();
			right.clear();
			started = false;
		}

		// `block(channels, sampleRate)` takes each full block: planar samples of
		// kChannels channels.
		template<typename Block>
		void Add(const SoundPacket& packet, Block&& block)
		{
			if (packet.frames == 0 || packet.channels == 0 || packet.sampleRate < 8000)
				return;
			if (packet.sampleRate != rate)
			{
				Reset();
				rate = packet.sampleRate;
			}
			const double length = static_cast<double>(packet.frames) / rate;
			double start        = packet.start;
			// Some drivers' time stamps are of another clock, or nothing.
			if (start > packet.now + 0.1 || start < packet.now - 0.3)
				start = packet.now - length;
			size_t skip      = 0;
			double packetEnd = start + length;
			if (started)
			{
				const double gap = start - end;
				if (gap >= kBreak)
					Silence(gap);
				else if (gap <= -kBreak)
				{
					// The silence was too soon: what it covers is over.
					skip      = std::min(packet.frames, Frames(-gap));
					packetEnd = std::max(packetEnd, end);
				}
			}
			started = true;
			end     = packetEnd;
			for (size_t i = skip; i < packet.frames; ++i)
				Push(packet.samples + i * packet.channels, packet.channels);
			Take(block);
		}

		// The time goes on, with a packet or without.
		template<typename Block>
		void Tick(double now, Block&& block)
		{
			if (!started)
			{
				if (rate == 0)
					rate = 48000;
				started = true;
				end     = now;
				return;
			}
			if (now - end < kPause)
				return;
			const double until = now - kBehind;
			Silence(until - end);
			end = until;
			Take(block);
		}

	private:
		size_t Frames(double seconds) const
		{
			// A clock that jumped is no pause of an hour.
			return static_cast<size_t>(std::lround(std::clamp(seconds, 0.0, 1.0) * rate));
		}

		void Silence(double seconds)
		{
			const size_t frames = Frames(seconds);
			left.insert(left.end(), frames, 0.0f);
			right.insert(right.end(), frames, 0.0f);
		}

		// Surround sound as the two sides it reaches the microphone from:
		// front left and right, the centre on both, no deep bass channel,
		// then the pairs behind.
		void Push(const float* frame, size_t channels)
		{
			float l = frame[0];
			float r = channels > 1 ? frame[1] : frame[0];
			if (channels > 2)
			{
				l += 0.7071f * frame[2];
				r += 0.7071f * frame[2];
			}
			for (size_t c = 4; c < channels; ++c)
				(c % 2 == 0 ? l : r) += 0.7071f * frame[c];
			left.push_back(std::clamp(l, -1.0f, 1.0f));
			right.push_back(std::clamp(r, -1.0f, 1.0f));
		}

		template<typename Block>
		void Take(Block&& block)
		{
			const size_t frames = static_cast<size_t>(rate / 100);
			size_t taken        = 0;
			for (; left.size() - taken >= frames; taken += frames)
			{
				const float* const channels[kChannels] = { left.data() + taken, right.data() + taken };
				block(channels, rate);
			}
			left.erase(left.begin(), left.begin() + static_cast<std::ptrdiff_t>(taken));
			right.erase(right.begin(), right.begin() + static_cast<std::ptrdiff_t>(taken));
		}

		int rate{ 0 };
		bool started{ false };
		// When what was added so far ends.
		double end{ 0 };
		// Less than a block between two calls.
		std::vector<float> left;
		std::vector<float> right;
	};
} // namespace gelabber

#endif
