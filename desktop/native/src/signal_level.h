#pragma once

// The level of a window of samples as the notice of a microphone that
// sends no sound needs it (GEL-169): the RMS around the mean, in dB of full
// scale. The 0..100 meters round a quiet room down to 0; this tells it from
// a device that delivers nothing. A constant offset, which a muted
// converter may deliver, is no signal.

#include <algorithm>
#include <cmath>
#include <cstdint>

namespace gelabber
{
	constexpr float kSignalSilenceDb = -100.0f;

	// `sum` and `sumSquares` over `count` samples of full scale `fullScale`.
	inline float SignalDb(double sum, double sumSquares, uint64_t count, double fullScale)
	{
		if (count == 0 || fullScale <= 0)
			return kSignalSilenceDb;
		const double n        = static_cast<double>(count);
		const double mean     = sum / n;
		const double variance = (sumSquares / n - mean * mean) / (fullScale * fullScale);
		if (!(variance > 0))
			return kSignalSilenceDb;
		return std::max(kSignalSilenceDb, static_cast<float>(10.0 * std::log10(variance)));
	}
} // namespace gelabber
