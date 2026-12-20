// Which of the system's H264 encoders a new encoder takes (GEL-190), kept free
// of libwebrtc so that it also runs in a plain test
// (../tests/h264_encoder_choice_test.cc).
//
// libwebrtc creates the encoder of a running video anew whenever another
// video starts or ends (RecreateWebRtcStream). A video that began as H264 on
// the GPU therefore comes by here again after the switch to software: on a
// system without a software H264 encoder it has to keep the GPU's, as without
// an encoder its picture would stop.
#ifndef GELABBER_H264_ENCODER_CHOICE_H
#define GELABBER_H264_ENCODER_CHOICE_H

namespace gelabber
{
	enum class H264Encoder
	{
		kNone,
		// The best one the system has, on the GPU where it can.
		kSystem,
		kSoftware,
	};

	inline H264Encoder ChooseH264Encoder(bool softwareOnly, bool hasSystem, bool hasSoftware)
	{
		if (!hasSystem)
			return H264Encoder::kNone;
		return softwareOnly && hasSoftware ? H264Encoder::kSoftware : H264Encoder::kSystem;
	}
} // namespace gelabber

#endif
