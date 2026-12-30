// The check the tests beside this file make: it says what does not hold and
// counts it. A test's main() fails when any did not.
#pragma once

#include <cstdio>
#include <string>

inline int failures = 0;

inline void Expect(bool holds, const std::string& what)
{
	if (holds)
		return;
	std::printf("FAILED: %s\n", what.c_str());
	++failures;
}
