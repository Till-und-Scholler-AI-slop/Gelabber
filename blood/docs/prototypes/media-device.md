# media-device: sound and pictures of a native Blood client without libwebrtc

Measured on 2026-12-23 on a Mac mini (Apple M5 Pro, 18 cores, 64 GB, Darwin 27.2, Xcode 27.3) that
other work loaded at 16 to 37 the whole time. This Mac has no microphone, its session was locked and
its display asleep. **0.0.20** or **0.0.19** behind a number is the Blood version it was measured
with. "Read" means from documentation, headers or the old app; "guess" means neither.

## 1. Verdict

**Go, with changes.** On macOS one Blood service over 661 lines of C and Objective-C carries sound,
hardware video and screen capture, while noise removal, jitter buffer, stretching, mixer and the whole
call engine are pure Blood, as fast as the C original where there is one, and run in seeded tests against
a fake machine. The changes: every call into the system's sound must move to a device thread with a
deadline (a hung `coreaudiod` blocks today's host for good), the protocol needs a "voice ends" mark, and
**echo cancellation is not proven on any platform**, so it has to be tried on a Mac with a microphone, and
a fallback chosen for Windows, before the build relies on it.

### Not proven

| What | Why | What is there instead |
|---|---|---|
| Real microphone, echo cancellation, `SoundMode.Voice` running | no input device, no permission | the unit exists and takes our formats; the refusal is tested; the same ring and callback path runs in loopback mode |
| Pictures from ScreenCaptureKit | no permission for other programs, session locked | the list of our own windows and the sound of our own process, 0.0.19 only: on 0.0.20 the program met the hung sound service (section 7) |
| Windows and Linux hosts | no such machine | C for Windows compiles and links, never ran; pure Blood and libopus build for both, and the pure Blood part ran on Linux |
| Camera | not tried | read: `AVCaptureSession` gives the same `CVPixelBuffer`s, so it is one more source |
| A Blood function as the real-time callback | not tried, on purpose | C callback and C ring (section 4.3) |
| x86-64 speed | only under qemu | same result, no usable time |

## 2. What works

All from `D=/private/tmp/claude-502/-Users-rafi-Projects-Gelabber/49a7bef0-89b0-4e7b-80f7-2ac6c155a033/scratchpad/spikes/media-device`.
Setup from a clean checkout, tried in a fresh copy at 18:16 (0.0.20). Everything built; the model file
and the lock file came out byte for byte the same:

```sh
sh vendor-opus.sh            # libopus 1.6.1, hash checked       15 s with download
sh build-rnnoise-ref.sh      # RNNoise model and C references    9 s
blood pkg lock
BLOOD_JOBS=4 blood test dsp call noise media opus   # opens no device
sh build.sh                  # all programs into out/            33 s
```

`blood test` without names also runs `media_mac`, which **opens the sound device**.

### Tests

```
$ blood test                                  (0.0.20, 17:52, with the devices)
picked=37 executed=37 passed=37 failed=0
$ blood test dsp call noise media opus        (0.0.20, 18:16, clean copy)
ok listed=0 picked=26 executed=26 passed=26 failed=0 skipped=0 refused=0
```

- More seeds (0.0.19): jitter buffer 7 tests x 300 seeds, all of `dsp` x 100, `call` x 300: all pass.
  The jitter run covers about 84,000 s of virtual sound in about 70 s.
- `sh mutate.sh` breaks ten lines one at a time in a copy; a test notices each (0.0.19). The first runs missed
  some of them, so I sharpened those tests until none got through.
- `blood check` passes on 0.0.20; `blood lint` leaves advice and warnings, no errors.

### Opus (`opus/`, C library, static)

Encode and decode of 20 ms at 48 kHz, FEC, DTX, concealment, bitrate change and broken packets have
one test each. Values printed by the tests (0.0.19): voice at 32 kbit/s keeps 15.2 dB; a lost frame comes
back from the FEC copy with error 2.55 against 12.2 from concealment; 86 of 100 silent frames are 2 bytes
or less; a broken packet answers `Err(-4)`.

```
$ out/sound                                   (0.0.20)
Opus encode, 20 ms: median 153.042 us, mean 148.9 us, p95 190.916 us
Opus decode, 20 ms: median 16.625 us, mean 17.5 us, p95 21.833 us
```

**The same library in the browser**, in one Blood Wasm module with no imports at all (0.0.20, Node 26.15):

```
$ node opus_web/run.mjs out/opus.wasm
imports: 0 exports: memory __wasm_call_ctors blood_alloc blood_free ... web_roundtrip
500 frames: 36839 bytes (29.5 kbit/s), 247 us per frame encode+decode, peak 0.377
```

**Recommendation for the web: Opus in Wasm, video through WebCodecs.** Read in the W3C texts, not
tried: `OpusEncoderConfig` has `useinbandfec`, `usedtx` and `packetlossperc`, but `AudioDecoder` only takes
whole packets: no call for "decode the FEC copy" or "conceal 20 ms", which the jitter buffer asks for. With Wasm both clients run the same engine and tests.

**AudioToolbox as second choice** (`out/at_opus`, measured before the hang): encodes and decodes 48 kHz
20 ms Opus in 118 to 184 us per packet, but sends no DTX (0 of 80 silent packets were 2 bytes or less), and
its headers have no switch for FEC, loss rate or concealment. Not worth a second path.

**Opus in pure Blood: not now.** libopus has about 66,000 lines (celt 28,913, silk 24,457, src 12,783), of
which about 9,000 are tables and 5,100 SIMD. The decoder alone is moderate work with the official test
vectors as referee (guess: several times the RNNoise port). The encoder's quality is years of tuning
(about 15,000 lines). The C library compiled for every target tried, decodes in 17 us and costs 178 KB
gzipped in the browser, so a port buys no speed and no feature. If it is ever done: decoder first.

### Sound device (CoreAudio)

The call engine on the real device clock, speaker silent, 10 s (0.0.20, 18:04:39 to 18:04:49):

```
$ out/call
came back: 9980 ms of sound; 98 of 99 pieces of 100 ms hold the tone at its level
tick us: median 101, p95 243, max 526, ticks 999
device: SoundStats { callbacks: 1000, played: 479040, captured: 479040, underrun: 960, overrun: 0, busiest_ns: 7166, device_rate: 48000, device_frames: 480, latency_frames: 108, realtime: true }
```

The underrun is the first 20 ms, before the first packet. Same
result on 0.0.19 (median 116 us, busiest callback 12.4 us). This run fell into the two minutes in which
another client of `coreaudiod` was already stuck, see section 7. Independent of it, the test "sound goes
through CoreAudio's real-time thread and comes back bit for bit" passed on 0.0.20 at 17:52.

Voice processing unit (`out/voice_unit`, about 17:42): it can be created and accepts 48 kHz float, mono from
the microphone and stereo to the speaker. Every voice switch (bypass, gain control, ducking) answers
-10863 here, where there is no microphone. It was never started.

### Video (VideoToolbox, 1080p60, paced, 300 pictures, 8 Mbit/s and from picture 150 on 2 Mbit/s; 0.0.20)

`out/video 300`, full output in `evidence/video-0.0.20.txt`:

| Codec, format, mode | encode p50 / p95 us | decode p50 / p95 us | push to picture p50 / p95 us | kbit/s at 8000, 2000 | left out |
|---|---|---|---|---|---|
| H.264 NV12 low latency | 4977 / 5107 | 1294 / 3403 | 6382 / 12389 | 7986, 1972 | 63 |
| H.264 BGRA low latency | 4997 / 5130 | 2040 / 4758 | 7229 / 14741 | 7957, 1946 | 70 |
| H.264 NV12 normal | 5301 / 8034 | 1291 / 3959 | 6730 / 15430 | 7852, 1997 | 0 |
| HEVC NV12 low latency | 5193 / 5376 | 857 / 2439 | 6117 / 11786 | 6868, 1825 | 0 |
| HEVC BGRA low latency | 4952 / 5128 | 1512 / 1638 | 6501 / 6787 | 6869, 1927 | 65 |

- Two key frames each: the first, and the one asked for. No picture left alive at the end.
- "Left out": low latency mode drops pictures rather than exceed the bitrate, here only at 2 Mbit/s. For
  a shared screen at a low bitrate the normal mode with `RealTime` is the better start.
- AV1: this Mac decodes in hardware only, encoding is refused (tested).
- Without a copy: a Metal compute pass over the decoded frame's IOSurface gives the same sum as the CPU
  (test "a renderer reads a decoded frame without a copy", 0.0.20). `pkg/ui` takes such a frame through
  `blood_mac_set_external_texture`, but only single-plane BGRA or RGBA (read), so decode to BGRA for display.
- A damaged packet is an error; the next key frame repairs the picture (tested).

### Screen capture (ScreenCaptureKit, 0.0.19)

Without permission it answers `Denied` and opens no prompt. The windows of our own process can be listed, and
the process's own sound came back as 48 kHz stereo (about 3.2 s of a 440 Hz tone). **Pictures: 0**, with the
session locked and the display asleep. Has to be repeated on an unlocked Mac with the permission given.

### Processing in pure Blood

**RNNoise** (984 lines with FFT and pitch search; same model as the C program; 1366 frames of speech in noise):

```
$ out/noise dsp/rnnoise.weights out/noisy.f32 out/ref_int8.f32       (0.0.20)
frames 1366, mean voice 0.6788, against the reference 57.2 dB
us per 10 ms: mean 78.0, median 75.4, p95 90
```

- Agreement: 57.2 dB with the C int8 build, 53.9 dB with the C float build the old app ships. The two C builds
  agree with each other to 54.0 dB, so the port is as close to either as they are to each other.
- Speed, side by side in one loaded run on 0.0.20: Blood 84 us, C int8 85 us, C float 279 us per 10 ms.
- In Wasm the same 57.2 dB at 153 us per 10 ms.
- Linux (`sh linux-run.sh aarch64`, static musl binary built here, run in a container): 55.5 dB on the
  1.5 s fixture, the same as on macOS, median 93 us (0.0.20). `x86_64` under qemu: the same 55.5 dB.
- DeepFilterNet3 is not ported. The old app ships it for the web as a 12 MB Wasm and an 8 MB model. RNNoise first;
  the C or Rust version can sit behind the same call later.

**Jitter buffer** (`dsp/jitter.blood`, no clock, thread or decoder inside), values from the tests (0.0.19):

| Line | Delay | Made up |
|---|---|---|
| quiet | 25 to 30 ms | 0 |
| sender's clock 300 ppm off, 300 s | stays | 0 |
| 80 ms of jitter | 85 to 92 ms | 0 to 1 packets |
| 300 ms standstill | 5 packets, then about 283 ms taken out again without a step | 5 |
| 5 % single losses | +20 ms | 92 to 95 % come back from FEC copies |

**Mixer** (gain ramps, 5 ms look-ahead limiter): 11 us per 10 ms for 25 speakers. Complete receiving side
for 25 speakers (jitter buffers, Opus, mixer): median 448 us per 20 ms, **2.2 % of one core** (0.0.20).

**Resampler**: `pkg/audio`'s `MonoResampler` is enough: 44.1/48/16 kHz in 23 to 39 us per 10 ms, 75 to 173 dB
clean, 32 to 144 samples of delay (0.0.20, `out/resample`). No own one needed; clock drift is handled by stretching.

**Whole call against the fake machine** (`blood test call`): three members hear the others and not themselves
at 3 % loss with jitter; a voice is heard within 100 ms of virtual time over a 20 ms line; an unplugged headset
ends in `NoDevice` with nothing left open; a shared screen recovers from loss with one key frame.

## 3. What does not work

| Gap | Smallest reproduction | Way around |
|---|---|---|
| **A hung `coreaudiod` hangs our host for good.** `gab_sound_open` and `gab_sound_close` call the system on the caller's thread; `gab_table_take` waits without a limit | seen with `out/screen` at 18:04:53 (section 7) | section 8, tried with a stand-in device |
| The system's echo cancellation is out of reach without a microphone | `out/voice_unit` | none here; needs a Mac with a microphone |
| Without a mark that the voice ends, the jitter buffer makes up 5 packets at every pause | `pauses let the delay change ...` test without the DTX packet | the 2-byte DTX packet is the mark today; if it is lost, 5 packets are made up. Put an explicit mark into the protocol and repeat it |
| `std.simd.f32x4.fma` on Wasm becomes scalar software calls (0.0.19) | RNNoise in Wasm 270 us | `a * b + c` (`dsp.madd`): 152 us, and native got faster too, 91 to about 60 us |
| `blood build --target *-linux-gnu` and Windows need a sysroot and a linker that are not here | `blood build noise.main --target x86_64-unknown-linux-gnu` | static musl with Alpine's files (`linux-run.sh`); for Windows see section 6 |
| `zig cc`'s Windows headers have no `windows.graphics.capture.h` and no `IAcousticEchoCancellationControl` | `#include` them in `probe/win_host.c` | the real Windows SDK, on a Windows machine or fetched with `xwin` (not tried) |

## 4. How to do it

### 4.1 Libopus in a package

`opus/package.blood` (the 144 `c_sources` are listed one by one; `vendor-opus.sh` checks the list):

```
Package {
    name: "opus"
    caps: []
    ffi: Ffi {
        symbols: ["opus_*"]
        common: Link {
            include_dirs: ["port", "wasm", "c", "c/include", "c/celt", "c/silk", "c/silk/float", "c/src"]
            c_flags: ["-std=c11", "-O3", "-DHAVE_CONFIG_H"]
            c_sources: [ "wasm/libc.c", "c/src/opus.c", ... ]
        }
    }
}
```

- `port/config.h` picks NEON or SSE from the compiler's macros; each NEON file sits in a wrapper that is empty
  elsewhere. So one source list serves every target.
- Whoever uses it writes `Dep { name: "opus", allow_ffi: true }`. A package that only provides `opus.Native` in
  its tests needs `ffi: Ffi { symbols: [] }` for `blood check` (0.0.20).
- `Encoder` and `Decoder` are `linear struct`: the compiler refuses a path that forgets `close`. It found a
  leak in one of my tests.

For Wasm: headers and a few libc functions in `opus/wasm/`, the maths from Blood itself, so no import remains:

```
@export("cos") pub fn c_cos(x: f64) -> f64 { std.f64.cos(x) }      // and acos, exp, exp2, log, log10
```

```sh
BLOOD_CC=/opt/homebrew/opt/llvm@22/bin/clang BLOOD_WASM_LD=/opt/homebrew/opt/lld@22/bin/wasm-ld \
  blood build opus_web --target wasm32-unknown-unknown --emit cdylib -o out/opus.wasm
```

JavaScript calls `e.__wasm_call_ctors()` once, gets memory with `e.blood_alloc(bytes, 16)`, and passes
`(pointer, length)` for each slice.

### 4.2 The platform host

`media_mac/package.blood`:

```
ffi: Ffi {
    symbols: ["gab_*"]
    macos: Link {
        include_dirs: ["c"]
        c_flags: ["-std=gnu11", "-Wall", "-Wextra", "-O2", "-fno-objc-arc"]
        c_sources: ["c/gab_sound_mac.m", "c/gab_video_mac.m", "c/gab_screen_mac.m"]
        frameworks: ["AVFoundation", "AppKit", "AudioToolbox", "CoreAudio", "CoreGraphics", "CoreMedia", "CoreVideo",
                     "Foundation", "IOSurface", "Metal", "QuartzCore", "ScreenCaptureKit", "VideoToolbox"]
    }
}
```

The C header `media_mac/c/gab_host.h` is the same for every platform. Its rules:

1. Every object is an integer handle: generation (20 bits), kind (4), slot (8). 0 is never valid, a stale
   handle answers an error, a picture never passes for a sound.
2. No callback enters Blood. System threads fill rings and queues in C; Blood takes data out with calls that
   wait for at most `timeout_ms`.
3. Permissions are only reported (`Denied`), never asked for: the prompt belongs to the interface.

In Blood it is an `extern service` with `@repr(C)` structs; slices pass as pointer and length:

```
pub shareable extern service Native {
    priv fn sound_read(id: u32, mut pcm: [f32]) -> i32 = "gab_sound_read"
    priv fn encoder_next(id: u32, mut out: [u8], mut p: RawPacket, timeout_ms: u32) -> i32 = "gab_encoder_next"
}
pub layer Mac: media.Host needs { Native } {
    fn sound_read(sound: u32, mut pcm: [f32]) -> u64 fails { media.Trouble } { count(Native.sound_read(sound, mut pcm))? }
}
```

I wrote the Mac host in Objective-C, not with `pkg/objc`: its callbacks come from real-time and dispatch
threads, where C is the short and checkable way.

### 4.3 Samples between the real-time thread and Blood

- `gab_common.h`: a ring for one producer and one consumer, head and tail in separate cache lines, acquire and
  release, no lock, no allocation. The callback touches the rings, atomics and one semaphore signal.
- Blood's rules (read in `docs` and `std/sys/pal/watch/darwin.blood:261`): a `@c_fn` may run on a foreign thread
  only if it touches pinned memory, allocates nothing, takes no lock and cannot unwind; `signal_safe: true` also
  forbids `provide` and scopes and turns traps into SIGTRAP; the raw atomics such a ring needs are only
  open to `std`. So the callback stays in C, about 25 lines per platform.
- The Blood side is an ordinary thread:

```
let _ = media.Host.sound_wait(v.sound(), 480, 0, 20)?      // until 10 ms are captured, at most 20 ms
let packets = v.tick(now_us)?                              // encode, decode, mix, refill the speaker
```

### 4.4 Test pattern

One service, two providers, and the same contract as code for both:

```
test "the fake machine keeps the contract" { ... media.check_loopback()? ... }
test "macOS keeps the contract for sound" { provide { Native, Mac } { assert media.check_loopback()? == .None } }
```

The contract found two real faults in the Mac host: it counted samples where frames were promised (a call
ran at double speed), and it took a picture's handle for a sound's.

The fake adds the test's side of the machine, `media.World`, with virtual time:

```
provide { media.Fake, opus.Native } {
    let v = Voice.open(.Voice, 1)?
    media.World.speak(v.sound(), 300.0, 0.2)     // what the microphone hears
    media.World.pass_blocks(1)                   // 10 ms pass
    let packets = v.tick(media.World.now_us())?
    media.World.unplug(v.sound())                // the headset is pulled out
    let heard = media.World.heard(v.sound())     // what came out of the speaker
    assert media.World.left_open() == 0          // after the close
}
```

`seed: u64` as a test parameter plus `std.rand.seeded(seed)` gives loss and jitter; `blood test call --seeds 300`.

### 4.5 VideoToolbox settings that gave these numbers

`EnableLowLatencyRateControl` (low latency only), `RealTime` true, `AllowFrameReordering` false, `ExpectedFrameRate`,
`MaxKeyFrameInterval` 2^20 (key frames only on request), `AverageBitRate` set again at run time,
`kVTEncodeFrameOptionKey_ForceKeyFrame` per picture. Frames are `CVPixelBuffer`s with `IOSurfaceProperties` and Metal
compatibility. Packets leave as Annex B with parameter sets before each key frame.

## 5. Costs

| What | Value | How |
|---|---|---|
| Cold build of all programs | 33 s wall, 49 s CPU (clean copy, load 37); 43.7 s in another run | `time sh build.sh`, `BLOOD_JOBS=4`, 0.0.20 |
| Tests without devices, cold | 17.0 s wall, 24.9 s CPU | clean copy, 0.0.20 |
| All 37 tests | 16.6 s | 0.0.20 |
| One program, warm | 2.5 to 5 s | 0.0.20 |
| `opus` tests, cold / `media_mac`, cold | 10.5 s / 31 s | 0.0.19 |
| `call`, `video`, `noise` binaries | 671,761 / 395,778 / 318,146 bytes | `ls -l`, 0.0.20 |
| `noise` for Linux, static | 308,864 (arm64), 327,504 (x86-64) bytes | 0.0.20 |
| `opus.wasm` | 416,485 bytes, 177,711 gzipped | `gzip -9`, 0.0.20 |
| `dsp.wasm` (RNNoise) | 88,384 bytes, 31,013 gzipped, plus 1.4 MB model (1.18 MB gzipped) | 0.0.20 |
| Voice of one member with 25 speakers | about 3.8 % of one core | sum of the medians: 2.2 receive + 0.8 encode + 0.8 noise |

Percentiles and maxima include other people's work on this machine; the medians were stable to about 30 %
between runs. An old laptop is slower by a factor I did not measure.

**Size of the code:** pure Blood `dsp` 1,443, `call` 191 without tests, `media` 566 with the fake; Mac host 661
lines of C and 240 of Blood.

## 6. Windows and Linux, by reading

| | Windows | Linux |
|---|---|---|
| Sound | WASAPI: `IMMDeviceEnumerator`, `IAudioClient2` with `AudioCategory_Communications`, `IAudioCaptureClient`, `IAudioRenderClient`, event driven, `AvSetMmThreadCharacteristics` | PipeWire: `pw_thread_loop`, `pw_stream` |
| Echo cancellation | only if the capture endpoint supports it; `IAcousticEchoCancellationControl` (from build 22621) then names the speaker to compare with, and answers `E_NOINTERFACE` otherwise. **Then we need our own** | PipeWire's `echo-cancel` module; the only method it supports is `aec/libspa-aec-webrtc`, WebRTC's canceller, which has to be installed |
| Video | Media Foundation: `IMFTransform`, `ICodecAPI`, `IMFDXGIDeviceManager`, D3D11 textures. It also offers NVENC, AMD and Intel, and a software encoder, so no direct NVENC at first | GStreamer first, as in the old app: VA-API, NVENC and software behind one interface. libva directly only if that proves too heavy |
| Screen | Windows Graphics Capture: `IGraphicsCaptureItemInterop`, a free-threaded frame pool | `org.freedesktop.portal.ScreenCast` over D-Bus, pictures through PipeWire |
| Sound of one program | `ActivateAudioInterfaceAsync` with process loopback | a capture stream per playback stream |
| Old app, lines | 367 capture, 948 program sound, 1537 video, 709 screen | 1143 program sound, 252 screen (plus libwebrtc's), 682 + 465 video |
| New host (guess) | 1,200 to 1,800 lines of C | 1,000 to 1,500 lines of C |

The rows on echo cancellation come from Microsoft's and PipeWire's documentation; the rest from the old app's
sources and from headers.

**From this Mac:**
- *Compiled* (measured): `probe/win_host.c`, WASAPI capture in the communications category and a hardware H.264
  encoder with low latency, bitrate and key frame control, links to a Windows program of 237,568 bytes:
  `zig cc -target x86_64-windows-gnu -O2 -Wall probe/win_host.c -lole32 -lksuser -lavrt -lmfplat -lmfuuid -lstrmiids -loleaut32 -luuid -o out/win_host.exe`.
  **It has never run.** All 143 libopus files compile for Windows x86-64, Linux arm64 and Linux x86-64.
- *Tested here*: everything above `media.Host`, on Linux in a container too.
- *Linux host in a container* (read, not tried): PipeWire with a null sink for sound; the old app has
  `fake_screencast_portal.py`, `fake_screen.c` and `fake-desktop-session.sh` for the screen, and software encoders replace the GPU.
- *Windows host*: Wine at most for a smoke test of sound. Media Foundation, Graphics Capture and echo
  cancellation need a real Windows machine or runner, with the contract tests as the job.

**Echo cancellation is the one part of libwebrtc without a sure replacement.** The old app also has a switch to
compare with everything the output device plays, not only the call. Ways, in the order I would try them:
the system's canceller where it exists; WebRTC's canceller alone as a C++ library behind a C function;
SpeexDSP (small, C, weaker); one in Blood later. This deserves a small prototype of its own, which can run
on recorded far-end and near-end files and needs no device.

## 7. What `call` did before CoreAudio hung

From `log show`; excerpts in `evidence/ca2.log` and `evidence/coreaudiod.log`.

| Time | What |
|---|---|
| about 17:42 | `probe/voice_unit` creates one voice processing unit, reads its switches, disposes it. Never initialised or started. **The only time a voice processing unit existed in any of my programs** |
| 18:02:18 | A `chrome-headless-shell` (pid 31260, not mine) opens a private tap device (33736, IO context 33739). From here its requests to `coreaudiod` time out: reported at 18:02:48 and every 30 s after that. None earlier, back to 16:30 |
| 18:04:39.66 | `call` (pid 47444) starts its **one** unit: `DefaultOutput`, built-in speaker, IO context 33756. Mode `Loopback`: no microphone, no voice processing, silence to the speaker |
| 18:04:49.70 | The unit stops: "IO Stopped Context 33756 after 480960 frames", "stopping with error 0"; the listeners and the IO proc are removed; the process ends normally |
| 18:04:53 | `screen` (pid 47663) connects and never gets an answer, inside `SCStream init` and `CMAudioDeviceClockCreate`. I ended it later |
| 18:05:19 | The system's own services time out too |
| 18:05:40 | The Chrome process dies, its tap is removed, `coreaudiod` does not recover |
| from 18:06 | `audiomxd` crashes about every 30 s |

- **Units open:** one plain output unit, for ten seconds. No voice processing unit.
- **Teardown:** `Voice.close` calls `sound_close`: the handle is taken out of the table, then `AudioOutputUnitStop`,
  `AudioUnitUninitialize`, `AudioComponentInstanceDispose`, and only then are the rings freed.
- **Left running?** No. The log shows the IO context stopped and the IO proc removed, and the process is gone.
  All 168 IO contexts that anybody started between 17:20 and 18:06 were stopped.
- **Cause:** the first time-out is 2 min 21 s older than `call` and belongs to the Chrome process. What
  blocked the daemon there is unknown. `call` ran on the already sick daemon without an error. I cannot rule out
  that it, or the other programs that used sound that afternoon (mine among them), added to it.
- My first message to you blamed my programs because of the order in time; the log corrected that.

The weakness it did show is ours: `gab_sound_open` and `gab_sound_close` run on the caller's thread and would have
hung a real client together with the daemon.

## 8. Closing devices safely (proposal, tried on a stand-in)

**Tried** in `probe/safe_close.c`: the open and close logic against a stand-in device that hangs, answers late and calls
back after its stop. It links no sound framework. All 12 checks pass, 21 of 21 runs each under the address and
the thread sanitizer; without the `live` flag the address sanitizer stops it. **Not yet built into `media_mac`,
and never run on CoreAudio.**

```
$ clang -std=gnu11 -O1 -g -fsanitize=thread probe/safe_close.c -o out/safe_close && out/safe_close   (excerpt; limit 100 ms)
ok   close, and the device calls back once more                               3.6 ms, units 0, running 0
ok   open while the daemon hangs gives up at the limit                      101.4 ms, units 0, running 0
ok   50 more tries answer at once and ask the daemon nothing                 12.0 ms, units 0, running 0
ok   the daemon returns: the unit that came too late is disposed              0.0 ms, units 0, running 0
ok   close while the daemon hangs gives up at the limit                     101.4 ms, units 1, running 1
ok   the device still runs, but silent and off our memory                     0.0 ms, units 1, running 1
ok   the daemon returns: stopped and disposed                                 0.1 ms, units 0, running 0
ok   300 times open and close                                               716.0 ms, units 0, running 0
```

Tried there:
1. **One device thread makes every call into CoreAudio**, one after the other. The interface and the call engine only
   say what they want (`wanted`) and wait with a deadline (about 3 s in the app).
2. **A stuck request is the only one.** While it is stuck, further tries answer "not responding" at once and ask the daemon
   nothing. The call goes on without sound, and the interface says so.
3. **Close order:** clear `live`; wait until no callback is inside; free the ring; stop; dispose. From the first
   step on the callback only writes silence, also while the daemon hangs.
4. **The callback's state is never freed**, so a callback that comes late finds the flag and not freed memory.
5. **An open that answers too late is undone** by the device thread: the unit is disposed, not forgotten.

Designed, not tried:

6. One unit per process, and never a second before the first is disposed. Muting does not close the device. No private
   aggregate or tap devices of our own. The voice processing unit exists only during a call.
7. Property listeners go before the stop. On `kAudioHardwarePropertyServiceRestarted`, a change of the default device
   and wake from sleep: discard everything and open once more, with growing pauses.
8. On quit: close, wait at most 2 s, then exit. A crash is left to the daemon, which removes a dead client's
   devices itself (seen for Chrome at 18:05:40). Blood's `defer` does not run on a trap, so nothing may depend on it.
9. In the tests: `media.World` gets "the system does not answer", and the contract gets "every call answers within its
   deadline". Tests on real devices run one at a time, never beside parallel browser tests.

**Limit:** no program can keep another one from blocking `coreaudiod`. This keeps our app usable, makes sure it leaves
nothing running that it could stop, and stops it from piling requests onto a sick daemon.

## 9. Recommended modules

```
dsp          pure Blood    RNNoise, FFT, jitter buffer, stretching, mixer        every target
opus         C + Blood     libopus, linear Encoder and Decoder                   every target, Wasm too
media        pure Blood    service Host, contract, layer Fake, service World     every target
call         pure Blood    Voice, Show, Watch: no thread, clock or socket        every target
media_mac    C/ObjC        layer Mac: media.Host
media_win    C (COM)       layer Windows: media.Host
media_linux  C             layer Linux: media.Host
web          Blood, JS     dsp + opus + call's logic in Wasm; WebCodecs for video, AudioWorklet for sound
```

- **Shared:** everything that decides something. A platform host only moves samples and pictures and reports trouble.
- **One header, one contract:** `gab_host.h` and `media.check_*` are the specification of a new platform. A host is done
  when the contract passes on a real machine.
- **The network stays outside.** `Voice.tick` returns packets, `Voice.receive` takes them. The transport prototype connects
  here, and a test can play several members and the line between them in one process.
- **Still missing in `media.Host`:** choice and list of devices, camera, sound of one chosen program (exists only as
  part of the screen), a stereo input in the mixer for shared sound (it is mono today), automatic gain control, input
  gate, the switch between system and own echo cancellation, and "not responding" from section 8.

## 10. Traps

Blood:
- `recur` is a keyword. `type X = Y` does not exist. Enum variants on one line need commas.
- `slice_mut(from, to)` takes the end, not the length.
- A `return` of a view from inside `while` is refused (`view_escapes`): return the offset.
- `@derive(Copy)` stands before `struct`; a `linear` value must be consumed on every path, error paths too (`errdefer`).
- In the closure of `with_mutex { mut m => ... }` a `?` already leaves the outer function: no second `?` after it.
- Closures cannot write to a captured `mut` parameter: return the data.
- `Map` has no mutable access in place: use a `Vec` of slots.
- An external `Dep` such as `pkg/audio` needs `caps: [.Fs]` and `blood pkg lock`.
- `f32x4.fma` is slow on Wasm and not faster on arm64: write `a * b + c`.
- 0.0.20 refuses nothing in this code that 0.0.19 took, except the missing `ffi: Ffi { symbols: [] }` in `call`.

Sound and video:
- Count in frames, never in samples, or stereo runs at double speed.
- A tone measured over a whole second cancels itself after one concealed packet: measure pieces of 100 ms.
- With 20 ms packets every second 10 ms round decodes nothing: measure per 20 ms, or the median lies.
- `VTCompressionSession` may leave a picture out: a packet of length 0 is an answer, not an error.
- `codecapi.h` names its GUIDs only for C++; in C write `static const GUID x = { STATIC_CODECAPI_... }`.
- Blood builds for x86-64-v3; qemu's plain CPU has no AVX2 and traps: `QEMU_CPU=max`.

## Files

`media_mac/c/` Mac host, `media/` service, fake and contract, `call/` engine, `dsp/`, `opus/`, `opus_web/`, `dsp_web/`,
`noise/`, `bench/` programs, `probe/` single tries in C, `mutate.sh`, `linux-run.sh`, `evidence/` logs. `out/` and `dl/` can be made again,
except `out/noisy.f32` (speech from `say` plus noise from `rnnoise_c/make_input.py`); the tests use the 1.5 s in `noise/fixtures/`.
