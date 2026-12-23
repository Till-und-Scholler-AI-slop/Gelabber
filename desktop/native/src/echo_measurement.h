// For tests: how much of the speakers' sound the engine's echo canceller
// leaves in the microphone, on generated signals (gm_echo_measure).
#ifndef GELABBER_ECHO_MEASUREMENT_H
#define GELABBER_ECHO_MEASUREMENT_H

namespace gelabber
{
	struct EchoScene
	{
		// "Echo-Unterdrückung für den ganzen Systemton".
		bool systemEcho{ false };
		// What the speakers play: the call's voices, another program.
		bool voices{ true };
		bool program{ true };
		// How much faster the speakers' clock runs than the microphone's.
		double driftPpm{ 0 };
		// The echo canceller learns first; the last half is measured.
		int seconds{ 20 };
	};

	// In dB of full scale: what of the speakers the microphone hears, and
	// what is sent.
	struct EchoLevels
	{
		double heardDb{ 0 };
		double sentDb{ 0 };
	};

	EchoLevels MeasureEcho(const EchoScene& scene);
} // namespace gelabber

#endif
