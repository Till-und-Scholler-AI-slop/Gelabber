// The audio processing as the engine sees it: libwebrtc's own, with the echo
// canceller's reference chosen by SystemEcho (system_echo.h). Everything else
// is passed through. Header-only, included by gelabber_media.cc.
#ifndef GELABBER_ECHO_REFERENCE_H
#define GELABBER_ECHO_REFERENCE_H

#include "system_echo.h"

#include <api/audio/audio_processing.h>
#include <api/scoped_refptr.h>
#include <modules/audio_processing/include/aec_dump.h>

#include <array>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <utility>

namespace gelabber
{
	class EchoReferenceProcessing : public webrtc::AudioProcessing
	{
	public:
		EchoReferenceProcessing(webrtc::scoped_refptr<webrtc::AudioProcessing> inner, SystemEcho::System system)
		  : inner(std::move(inner)),
		    echo(std::move(system), [this](const float* const* channels, int sampleRate) {
			    this->inner->AnalyzeReverseStream(
			      channels, webrtc::StreamConfig(sampleRate, LoopbackTimeline::kChannels));
		    })
		{
		}

		SystemEcho& Echo()
		{
			return echo;
		}

		void ApplyConfig(const Config& config) override
		{
			inner->ApplyConfig(config);
			echo.SetEchoCancellation(config.echo_canceller.enabled);
		}

		// The playout on its way to the speakers.
		int ProcessReverseStream(
		  const int16_t* const src,
		  const webrtc::StreamConfig& input,
		  const webrtc::StreamConfig& output,
		  int16_t* const dest) override
		{
			if (!echo.ReplacesPlayout())
				return inner->ProcessReverseStream(src, input, output, dest);
			if (src != dest)
				std::memcpy(dest, src, output.num_samples() * sizeof *dest);
			return kNoError;
		}
		int ProcessReverseStream(
		  const float* const* src,
		  const webrtc::StreamConfig& input,
		  const webrtc::StreamConfig& output,
		  float* const* dest) override
		{
			if (!echo.ReplacesPlayout())
				return inner->ProcessReverseStream(src, input, output, dest);
			for (size_t c = 0; c < output.num_channels(); ++c)
				if (src[c] != dest[c])
					std::memcpy(dest[c], src[c], output.num_frames() * sizeof *dest[c]);
			return kNoError;
		}
		int AnalyzeReverseStream(const float* const* data, const webrtc::StreamConfig& config) override
		{
			return echo.ReplacesPlayout() ? kNoError : inner->AnalyzeReverseStream(data, config);
		}

		int Initialize() override
		{
			return inner->Initialize();
		}
		int Initialize(const webrtc::ProcessingConfig& config) override
		{
			return inner->Initialize(config);
		}
		int proc_sample_rate_hz() const override
		{
			return inner->proc_sample_rate_hz();
		}
		int proc_split_sample_rate_hz() const override
		{
			return inner->proc_split_sample_rate_hz();
		}
		size_t num_input_channels() const override
		{
			return inner->num_input_channels();
		}
		size_t num_proc_channels() const override
		{
			return inner->num_proc_channels();
		}
		size_t num_output_channels() const override
		{
			return inner->num_output_channels();
		}
		size_t num_reverse_channels() const override
		{
			return inner->num_reverse_channels();
		}
		void set_output_will_be_muted(bool muted) override
		{
			inner->set_output_will_be_muted(muted);
		}
		void SetRuntimeSetting(RuntimeSetting setting) override
		{
			inner->SetRuntimeSetting(setting);
		}
		bool PostRuntimeSetting(RuntimeSetting setting) override
		{
			return inner->PostRuntimeSetting(setting);
		}
		int ProcessStream(
		  const int16_t* const src,
		  const webrtc::StreamConfig& input,
		  const webrtc::StreamConfig& output,
		  int16_t* const dest) override
		{
			return inner->ProcessStream(src, input, output, dest);
		}
		int ProcessStream(
		  const float* const* src,
		  const webrtc::StreamConfig& input,
		  const webrtc::StreamConfig& output,
		  float* const* dest) override
		{
			return inner->ProcessStream(src, input, output, dest);
		}
		bool GetLinearAecOutput(webrtc::ArrayView<std::array<float, 160>> output) const override
		{
			return inner->GetLinearAecOutput(output);
		}
		void set_stream_analog_level(int level) override
		{
			inner->set_stream_analog_level(level);
		}
		int recommended_stream_analog_level() const override
		{
			return inner->recommended_stream_analog_level();
		}
		int set_stream_delay_ms(int delay) override
		{
			return inner->set_stream_delay_ms(delay);
		}
		int stream_delay_ms() const override
		{
			return inner->stream_delay_ms();
		}
		void set_stream_key_pressed(bool pressed) override
		{
			inner->set_stream_key_pressed(pressed);
		}
		bool CreateAndAttachAecDump(
		  absl::string_view name, int64_t maxBytes, webrtc::TaskQueueBase* queue) override
		{
			return inner->CreateAndAttachAecDump(name, maxBytes, queue);
		}
		bool CreateAndAttachAecDump(FILE* handle, int64_t maxBytes, webrtc::TaskQueueBase* queue) override
		{
			return inner->CreateAndAttachAecDump(handle, maxBytes, queue);
		}
		void AttachAecDump(std::unique_ptr<webrtc::AecDump> dump) override
		{
			inner->AttachAecDump(std::move(dump));
		}
		void DetachAecDump() override
		{
			inner->DetachAecDump();
		}
		webrtc::AudioProcessingStats GetStatistics() override
		{
			return inner->GetStatistics();
		}
		webrtc::AudioProcessingStats GetStatistics(bool hasRemoteTracks) override
		{
			return inner->GetStatistics(hasRemoteTracks);
		}
		Config GetConfig() const override
		{
			return inner->GetConfig();
		}

	private:
		const webrtc::scoped_refptr<webrtc::AudioProcessing> inner;
		// Goes first: its capture feeds `inner`.
		SystemEcho echo;
	};
} // namespace gelabber

#endif
