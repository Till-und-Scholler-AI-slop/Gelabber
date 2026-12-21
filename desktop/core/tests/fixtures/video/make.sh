#!/bin/sh
# Writes the video fixtures of core/tests/video_decoder.rs into the folder
# given (default: next to this script): 16 frames of FFmpeg's testsrc2 at
# 192x108 and 10 fps, a keyframe every 8 frames. The top left 32x32 pixels
# are flat and name the frame's number n in display order: their luma is
# 16 + 14 * (7n mod 16), so that the next frame's differs a lot, and n is
# 7 * (luma - 16) / 14 mod 16.
#
# - vp8.ivf, vp9.ivf, av1.ivf: IVF, one frame (VP9: superframe, AV1:
#   temporal unit) per IVF frame. VP8 without alt-ref frames, which decode
#   to no picture; VP9 and AV1 keep their hidden frames inside the
#   superframe or temporal unit.
# - h264.264: Annex B, an access unit delimiter in front of each access
#   unit, SPS and PPS in front of each keyframe, two B-frames between the
#   P-frames (decode order differs from display order).
#
# Needs ffmpeg with libvpx, libaom and libx264, e.g. Debian's:
#   docker run --rm -v "$PWD/desktop/core/tests/fixtures/video":/out debian:trixie \
#     sh -c 'apt-get update -qq && apt-get install -y -qq ffmpeg >/dev/null && sh /out/make.sh /out'
set -eu
out=${1:-$(dirname "$0")}
stamp="geq=lum='if(lt(X,32)*lt(Y,32),16+14*mod(7*N\,16),lum(X,Y))':cb='cb(X,Y)':cr='cr(X,Y)'"
source="-f lavfi -i testsrc2=size=192x108:rate=10 -vf $stamp -frames:v 16 -pix_fmt yuv420p -g 8 -keyint_min 8"
run() { ffmpeg -hide_banner -loglevel error -y "$@"; }

# shellcheck disable=SC2086
run $source -c:v libvpx -b:v 30k -auto-alt-ref 0 "$out/vp8.ivf"
# shellcheck disable=SC2086
run $source -c:v libvpx-vp9 -b:v 30k "$out/vp9.ivf"
# shellcheck disable=SC2086
run $source -c:v libaom-av1 -b:v 30k -cpu-used 8 "$out/av1.ivf"
# shellcheck disable=SC2086
run $source -c:v libx264 -bf 2 -sc_threshold 0 -crf 32 \
  -x264-params b-adapt=0:aud=1:repeat-headers=1 -f h264 "$out/h264.264"
ffmpeg -version | head -1
