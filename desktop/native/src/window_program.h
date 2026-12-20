// Which program the window picked for a Live belongs to (GEL-230). Windows'
// picker hands over the picked window's title and no handle, so the title is
// compared with those of the open windows. Plain C++, so that the decision is
// tested without windows (../tests/window_program_test.cc).
#ifndef GELABBER_WINDOW_PROGRAM_H
#define GELABBER_WINDOW_PROGRAM_H

#include <cstdint>
#include <functional>
#include <string>
#include <vector>

namespace gelabber
{
	struct OpenWindow
	{
		std::string title;
		uint32_t process{ 0 };
	};

	// Whether the windows of `program` (a lowercased binary) belong to other
	// programs: Store apps are drawn in windows of a process they share.
	inline bool HostsOtherPrograms(const std::string& program)
	{
		return program == "applicationframehost.exe" || program == "wwahost.exe";
	}

	// The program of the window titled `picked`, as `programOf` names a
	// process ("" where Windows does not say). Empty unless every window of
	// that title belongs to the same, known program: what is picked may be a
	// screen, and a guess would send the sound of something else.
	inline std::string ProgramOfWindow(
	  const std::string& picked,
	  const std::vector<OpenWindow>& windows,
	  const std::function<std::string(uint32_t)>& programOf)
	{
		if (picked.empty())
			return {};
		std::string found;
		for (const auto& window : windows)
		{
			if (window.title != picked)
				continue;
			const std::string program = programOf(window.process);
			if (program.empty() || HostsOtherPrograms(program) || (!found.empty() && program != found))
				return {};
			found = program;
		}
		return found;
	}
} // namespace gelabber

#endif
