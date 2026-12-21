#!/bin/sh
# Makes the video fixtures of desktop/call/src/video_file.rs. ffmpeg is not
# installed on every machine, so this runs in Debian's container; from the
# repository root:
#
#   docker run --rm -v "$PWD/desktop/call/tests/fixtures/video:/out" \
#     debian:trixie sh /out/generate.sh
#
# (add --platform linux/arm64 on an ARM Mac to skip the emulation)
#
# Every file is 2 s of ffmpeg's test picture at 128x96 and 15 frames a
# second, so 30 frames, with a keyframe every 10 frames: at 0, 666.667 and
# 1333.333 ms. The sound, where there is one, is a 440 Hz tone.
#
# - h264-aac.mp4: H.264 High with two B-frames between the reference frames
#   (decode order differs from presentation order), AAC, the moov atom in
#   front (faststart).
# - h264-silent.mp4: H.264 High with B-frames, no sound, faststart.
# - moov-at-end.mp4: as h264-aac.mp4, with the moov atom behind the frames,
#   as ffmpeg writes by default.
# - vp8-vorbis.webm: VP8 and Vorbis, written to a pipe as a browser records:
#   no Cues, no length in the header. Its frames start at 3 ms, so the
#   keyframes are at 3, 670 and 1336 ms.
# - vp9-opus.webm: VP9 with hidden alternate reference frames (superframes)
#   and Opus, with Cues; keyframes at 0, 667 and 1333 ms.
# - av1-opus.webm: AV1 and Opus, with Cues; keyframes at 0, 667 and 1333 ms.
set -eu
out=${1:-/out}
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq >/dev/null
apt-get install -y -qq ffmpeg >/dev/null

video="testsrc2=size=128x96:rate=15:duration=2"
tone="sine=frequency=440:sample_rate=48000:duration=2"
quiet="-hide_banner -loglevel error -y"
exact="-fflags +bitexact -map_metadata -1"
x264="-c:v libx264 -profile:v high -pix_fmt yuv420p -crf 35 -bf 2 \
  -x264-params keyint=10:min-keyint=10:scenecut=0:b-adapt=0:open-gop=0"
aac="-c:a aac -b:a 24k -ac 1"

ffmpeg $quiet -f lavfi -i "$video" -f lavfi -i "$tone" $x264 $aac $exact \
  -movflags +faststart "$out/h264-aac.mp4"
ffmpeg $quiet -f lavfi -i "$video" $x264 $exact -movflags +faststart \
  "$out/h264-silent.mp4"
ffmpeg $quiet -f lavfi -i "$video" -f lavfi -i "$tone" $x264 $aac $exact \
  "$out/moov-at-end.mp4"
ffmpeg $quiet -f lavfi -i "$video" -f lavfi -i "$tone" \
  -c:v libvpx -b:v 60k -g 10 -keyint_min 10 -auto-alt-ref 0 \
  -c:a libvorbis -ac 1 -q:a 0 $exact -f webm - >"$out/vp8-vorbis.webm"
# libvpx makes hidden alternate reference frames only in two passes.
vp9="-c:v libvpx-vp9 -b:v 60k -g 10 -keyint_min 10 -auto-alt-ref 1 \
  -lag-in-frames 25 -passlogfile /tmp/vp9"
ffmpeg $quiet -f lavfi -i "$video" $vp9 -pass 1 -f null /dev/null
ffmpeg $quiet -f lavfi -i "$video" -f lavfi -i "$tone" $vp9 -pass 2 \
  -c:a libopus -b:a 24k -ac 1 $exact "$out/vp9-opus.webm"
ffmpeg $quiet -f lavfi -i "$video" -f lavfi -i "$tone" \
  -c:v libaom-av1 -cpu-used 8 -crf 50 -g 10 -keyint_min 10 \
  -c:a libopus -b:a 24k -ac 1 $exact "$out/av1-opus.webm"

# What the files hold, to check against the comment above.
for file in "$out"/*.mp4 "$out"/*.webm; do
  frames=$(ffprobe -v error -select_streams v -count_packets \
    -show_entries stream=nb_read_packets -of csv=p=0 "$file")
  keys=$(ffprobe -v error -select_streams v -show_entries packet=pts_time,flags \
    -of csv=p=0 "$file" | grep K | cut -d, -f1 | tr '\n' ' ')
  echo "$(basename "$file"): $frames packets, keyframes at $keys"
done
