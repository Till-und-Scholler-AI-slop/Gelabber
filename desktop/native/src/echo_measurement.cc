// The room is made up: the speakers reach the microphone 12 dB down after
// 60 ms, with 40 ms of reverberation, over a noise floor of -78 dB. Nobody
// speaks into the microphone, so whatever is sent is echo or noise. The audio
// processing is libwebrtc's own behind EchoReferenceProcessing, as the engine
// has it, without what comes after it (RNNoise, gain, gate) and without the
// automatic gain, which would lift what is left. The system's sound comes as
// Windows hands it out: packets with time stamps, none while nothing plays.

#include "echo_measurement.h"
#include "echo_reference.h"

#include <api/audio/builtin_audio_processing_builder.h>
#include <api/environment/environment_factory.h>
#include <api/make_ref_counted.h>

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <random>
#include <stdexcept>
#include <vector>

namespace gelabber
{
	namespace
	{
		constexpr int kRate      = 48000;
		constexpr size_t kBlock  = kRate / 100;
		constexpr double kPi     = 3.14159265358979323846;
		// The echo canceller learns first; the last half is measured.
		constexpr int kSeconds   = 20;

		// Noise in syllables, dull like a voice: `seed` is who speaks.
		std::vector<float> Speech(size_t samples, uint32_t seed)
		{
			std::mt19937 random(seed);
			std::normal_distribution<float> noise;
			std::vector<float> out(samples);
			float low = 0.0f;
			for (size_t i = 0; i < samples; ++i)
			{
				const double t = static_cast<double>(i) / kRate;
				low += 0.12f * (noise(random) - low);
				const double syllable = std::max(0.0, std::sin(2 * kPi * 3.7 * t + seed));
				// A breath every three seconds.
				const double breath = std::fmod(t + seed, 3.0) < 2.2 ? 1.0 : 0.0;
				out[i]              = static_cast<float>(low * syllable * breath);
			}
			return out;
		}

		// A game: a chord that changes every half a second, and shots.
		std::vector<float> Game(size_t samples)
		{
			std::mt19937 random(7);
			std::normal_distribution<float> noise;
			std::array<double, 3> notes{};
			std::array<double, 3> phases{};
			std::vector<float> out(samples);
			double shot = 0;
			for (size_t i = 0; i < samples; ++i)
			{
				if (i % (kRate / 2) == 0)
					for (auto& note : notes)
						note = 110.0 * std::pow(2.0, static_cast<double>(random() % 36) / 12.0);
				if (i % (kRate * 7 / 10) == 0)
					shot = 1.0;
				double sample = 0;
				for (size_t n = 0; n < notes.size(); ++n)
				{
					phases[n] += 2 * kPi * notes[n] / kRate;
					sample += 0.25 * std::sin(phases[n]) + 0.08 * std::sin(3 * phases[n]);
				}
				shot *= 0.9997;
				out[i] = static_cast<float>(sample + shot * noise(random));
			}
			return out;
		}

		void ToLevel(std::vector<float>& signal, double db)
		{
			double sum = 0;
			for (const float sample : signal)
				sum += static_cast<double>(sample) * sample;
			const double rms = std::sqrt(sum / static_cast<double>(signal.size()));
			const auto gain  = static_cast<float>(std::pow(10.0, db / 20.0) / rms);
			for (float& sample : signal)
				sample = std::clamp(sample * gain, -1.0f, 1.0f);
		}

		// What of `speakers` arrives at the microphone.
		std::vector<float> Room(const std::vector<float>& speakers)
		{
			std::mt19937 random(11);
			std::normal_distribution<float> noise;
			// The way: straight, and thirty reflections.
			std::vector<std::pair<size_t, float>> ways{ { kRate * 60 / 1000, 1.0f } };
			for (int i = 0; i < 30; ++i)
			{
				const double late = static_cast<double>(random() % 4000) / 100000.0;
				ways.emplace_back(
				  static_cast<size_t>((0.060 + late) * kRate),
				  0.35f * noise(random) * static_cast<float>(std::exp(-late * 60.0)));
			}
			double energy = 0;
			for (const auto& [delay, gain] : ways)
				energy += static_cast<double>(gain) * gain;
			const auto down = static_cast<float>(std::pow(10.0, -12.0 / 20.0) / std::sqrt(energy));
			std::vector<float> out(speakers.size(), 0.0f);
			for (const auto& [delay, gain] : ways)
				for (size_t i = delay; i < out.size(); ++i)
					out[i] += gain * down * speakers[i - delay];
			return out;
		}

		struct Level
		{
			double sum{ 0 };
			size_t count{ 0 };

			void Add(const int16_t* samples, size_t size)
			{
				for (size_t i = 0; i < size; ++i)
					sum += static_cast<double>(samples[i]) * samples[i];
				count += size;
			}
			double Db() const
			{
				const double rms = std::sqrt(sum / static_cast<double>(std::max<size_t>(count, 1))) / 32768.0;
				return 20.0 * std::log10(std::max(rms, 1e-6));
			}
		};

		int16_t Pcm(float sample)
		{
			return static_cast<int16_t>(std::lrint(std::clamp(sample, -1.0f, 1.0f) * 32767.0f));
		}

		struct NoDevice : SoundCapture
		{
		};
	} // namespace

	EchoLevels MeasureEcho(const EchoScene& scene)
	{
		SoundCapture::Events system;
		auto inner = webrtc::BuiltinAudioProcessingBuilder().Build(webrtc::CreateEnvironment());
		if (!inner)
			throw std::runtime_error("failed to create audio processing");
		auto processing = webrtc::make_ref_counted<EchoReferenceProcessing>(
		  inner,
		  SystemEcho::System{ [&system](const std::string&, SoundCapture::Events events) {
			                     system = std::move(events);
			                     return std::make_unique<NoDevice>();
		                     },
		                      {} });
		auto config                      = processing->GetConfig();
		config.echo_canceller.enabled    = true;
		config.high_pass_filter.enabled  = true;
		processing->ApplyConfig(config);
		processing->Echo().SetCapturing(true);
		processing->Echo().SetWanted(scene.systemEcho);
		if (scene.systemEcho)
			system.running(true);

		// As the speakers' clock counts, a second more than is heard.
		const size_t samples = static_cast<size_t>(kSeconds + 1) * kRate;
		std::vector<float> voices(samples, 0.0f);
		std::vector<float> speakers(samples, 0.0f);
		if (scene.voices)
		{
			voices = Speech(samples, 3);
			ToLevel(voices, -26.0);
		}
		if (scene.program)
		{
			speakers = Game(samples);
			ToLevel(speakers, -26.0);
		}
		for (size_t i = 0; i < samples; ++i)
			speakers[i] = std::clamp(speakers[i] + voices[i], -1.0f, 1.0f);
		const auto echo = Room(speakers);

		std::mt19937 random(23);
		std::normal_distribution<float> floor(0.0f, static_cast<float>(std::pow(10.0, -78.0 / 20.0)));
		const webrtc::StreamConfig mono(kRate, 1);
		const webrtc::StreamConfig stereo(kRate, 2);
		const double faster = 1.0 + scene.driftPpm * 1e-6;
		std::array<int16_t, kBlock * 2> playout{};
		std::array<float, kBlock * 2> packet{};
		std::array<int16_t, kBlock> microphone{};
		Level heard, sent;
		size_t played      = 0;
		const int blocks   = kSeconds * 100;
		for (int block = 0; block < blocks; ++block)
		{
			// The microphone's time, and the speakers' sample at it.
			const double now   = block * 0.010;
			const double until = (now + 0.010) * faster * kRate;
			// Windows mixes ahead of what is heard: the reference comes first.
			while (static_cast<double>(played) < until)
			{
				for (size_t i = 0; i < kBlock; ++i)
				{
					playout[2 * i] = playout[2 * i + 1] = Pcm(voices[played + i]);
					packet[2 * i] = packet[2 * i + 1] = speakers[played + i];
				}
				processing->ProcessReverseStream(playout.data(), stereo, stereo, playout.data());
				if (scene.systemEcho)
				{
					const double start = static_cast<double>(played) / (faster * kRate);
					if (scene.voices || scene.program)
						system.packet({ packet.data(), kBlock, 2, kRate, start, start + 0.010 });
					system.tick(start + 0.010);
				}
				played += kBlock;
			}
			for (size_t i = 0; i < kBlock; ++i)
			{
				const double at     = (static_cast<double>(block) * kBlock + static_cast<double>(i)) * faster;
				const auto whole    = static_cast<size_t>(at);
				const auto part     = static_cast<float>(at - static_cast<double>(whole));
				const float arrives = echo[whole] * (1.0f - part) + echo[whole + 1] * part;
				microphone[i]       = Pcm(arrives + floor(random));
			}
			const bool counts = block >= blocks / 2;
			if (counts)
				heard.Add(microphone.data(), kBlock);
			processing->set_stream_delay_ms(60);
			processing->ProcessStream(microphone.data(), mono, mono, microphone.data());
			if (counts)
				sent.Add(microphone.data(), kBlock);
		}
		return { heard.Db(), sent.Db() };
	}
} // namespace gelabber
