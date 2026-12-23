// The volumes other programs play at (GEL-263): PipeWire's playback streams
// (app_audio_pipewire.cc), Windows' audio sessions (app_audio_win.cc). Only
// reads and sets them; what goes down when and what is undone after a crash
// is the call's (desktop/call/src/program_volumes.rs).
#ifndef GELABBER_PROGRAM_VOLUMES_H
#define GELABBER_PROGRAM_VOLUMES_H

#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace gelabber
{
	struct ProgramStream
	{
		// One stream of one run of the program.
		std::string id;
		// The program's id as ListAudioApps has it, then the other ids that
		// make a Live capture this stream.
		std::vector<std::string> apps;
		// What the system keeps the volume under for the next stream: not the
		// program. Programs on one binary may differ in it, and different
		// programs share it.
		std::string keptAs;
		// Linear, per channel. Windows has one for all of them.
		std::vector<float> volumes;
	};

	class ProgramVolumes
	{
	public:
		// Throws where the platform's sound server is not there to ask.
		static std::unique_ptr<ProgramVolumes> Open();

		virtual ~ProgramVolumes() = default;
		// The streams playing or ready to, without this process and those it
		// started, virtual devices, and streams that may not be changed.
		// Throws once the sound server is gone.
		virtual std::vector<ProgramStream> List() = 0;
		// Of a stream in the last list; none once it is gone.
		virtual std::optional<std::vector<float>> Volumes(const std::string& id) = 0;
		// False when the stream is not there to change. One that left between
		// the last two lists may still take it, for the program's next one.
		virtual bool Set(const std::string& id, const std::vector<float>& volumes) = 0;
	};
} // namespace gelabber

#endif
