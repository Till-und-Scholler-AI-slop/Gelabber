// Which H264 encoder "Video nur in Software kodieren" leaves a video with
// (../src/h264_encoder_choice.h). No libwebrtc, no system codecs.
//
// desktop/core/tests/mediasoup_loopback.rs builds and runs this with the
// host's C++ compiler. By hand, in desktop/native:
//   c++ -std=c++20 -O2 -I src -o h264_encoder_choice_test tests/h264_encoder_choice_test.cc && ./h264_encoder_choice_test
#include "h264_encoder_choice.h"

#include <cstdio>

using gelabber::ChooseH264Encoder;
using gelabber::H264Encoder;

namespace
{
	int failures = 0;

	void Expect(H264Encoder chosen, H264Encoder expected, const char* what)
	{
		if (chosen == expected)
			return;
		++failures;
		std::printf("FAILED: %s\n", what);
	}
} // namespace

int main()
{
	Expect(ChooseH264Encoder(false, true, true), H264Encoder::kSystem, "switched off, the system's best encoder");
	Expect(ChooseH264Encoder(true, true, true), H264Encoder::kSoftware, "switched on, the software encoder");
	// A video that already runs gets its encoder anew when another one starts.
	Expect(
	  ChooseH264Encoder(true, true, false),
	  H264Encoder::kSystem,
	  "switched on without a software encoder, a running video keeps its picture");
	Expect(ChooseH264Encoder(false, false, false), H264Encoder::kNone, "no H264 encoder at all");
	if (failures > 0)
	{
		std::printf("%d check(s) failed\n", failures);
		return 1;
	}
	std::printf("H264 encoder choice: all checks passed\n");
	return 0;
}
