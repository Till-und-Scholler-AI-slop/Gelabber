// Which program a picked window belongs to (../src/window_program.h), on made-up
// windows and processes.
//
// desktop/core/tests/voice.rs builds and runs this with the host's C++
// compiler. By hand, in desktop/native:
//   c++ -std=c++20 -I src -o window_test tests/window_program_test.cc && ./window_test
#include "window_program.h"

#include <cstdio>
#include <map>
#include <string>
#include <vector>

namespace
{
	int failures = 0;

	const std::map<uint32_t, std::string> kPrograms{
		{ 1, "game.exe" },
		{ 2, "firefox.exe" },
		{ 3, "firefox.exe" },
		{ 4, "applicationframehost.exe" },
		{ 5, "notepad.exe" },
	};

	void Expect(
	  const char* what,
	  const std::string& picked,
	  const std::vector<gelabber::OpenWindow>& windows,
	  const std::string& program)
	{
		const auto found = gelabber::ProgramOfWindow(picked, windows, [](uint32_t process) {
			const auto known = kPrograms.find(process);
			return known == kPrograms.end() ? std::string() : known->second;
		});
		if (found == program)
			return;
		std::printf("FAILED: %s: \"%s\" instead of \"%s\"\n", what, found.c_str(), program.c_str());
		++failures;
	}
} // namespace

int main()
{
	Expect("the only window of its title", "Spiel", { { "Spiel", 1 }, { "Editor", 5 } }, "game.exe");
	Expect("two windows, two processes, one program", "Neuer Tab", { { "Neuer Tab", 2 }, { "Neuer Tab", 3 } }, "firefox.exe");
	Expect("one title in two programs", "Musik", { { "Musik", 1 }, { "Musik", 2 } }, "");
	Expect("a screen", "Display 1", { { "Spiel", 1 }, { "Editor", 5 } }, "");
	Expect("a title that only begins alike", "Spiel", { { "Spiel 2", 1 } }, "");
	Expect("nothing without a title", "", { { "", 1 } }, "");
	Expect("a Store app in its shared host", "Rechner", { { "Rechner", 4 } }, "");
	Expect("a Store app's own process beside its host", "Rechner", { { "Rechner", 5 }, { "Rechner", 4 } }, "");
	Expect("a process Windows does not name", "Spiel", { { "Spiel", 9 } }, "");
	Expect("a known one beside one it does not name", "Spiel", { { "Spiel", 1 }, { "Spiel", 9 } }, "");
	if (failures == 0)
		std::printf("ok\n");
	return failures == 0 ? 0 : 1;
}
