# media-transport: which transport carries voice, camera and screen sharing?

Everything ran on one Mac (Apple M5 Pro, 18 cores, macOS 27.2) that other work also used: load average 10 to 35.
"Measured" names the command; its output is in `logs/`. "Read" has a link. "Guessed" says so.
Numbers are from Blood 0.0.20 unless a line says 0.0.19. Load, codec and certificate runs do not depend on a sound device.

## 1. Verdict

**Go with changes, for candidate A: Media over QUIC**, that is WebTransport in browsers, plain QUIC in our native client and WebSocket where UDP is blocked.
A Blood server forwards audio datagrams and one stream per video frame between Chromium, Firefox and WebKit in both directions, adds 0.02 ms (p50), needs 0.2 to 0.3 % of a core per forwarded 2.5 Mbit/s stream, and runs whole under a simulated bad network that repeats exactly under its seed.
The changes are: audio on a QUIC connection of its own, BBR on both sides, a delivery report per frame that drives the sender's bitrate, and a check of echo cancellation with real speakers **before** the rest of the web client is built on this, because that is the one open question that could still turn the decision.

### A or B

| | A: Media over QUIC | B: WebRTC server of our own |
|---|---|---|
| Proved here | the whole way, three engines, fallback, loss, simulation | Chromium only: ICE-lite, DTLS 1.3, SRTP and echo of all packets |
| Left to write on the server | layers, tickets, limits (a few hundred lines, guessed) | NACK and RTX cache per receiver, bandwidth estimate, sender and receiver reports, layer switching with RTP rewriting, SDP |
| Left to write in our native client | jitter buffer, lip sync, rate control | the same, **plus** packetizers, FEC or RTX, ICE, DTLS, SRTP and congestion control: a WebRTC client without libwebrtc |
| Left to write in the web client | jitter buffer, lip sync, rate control | almost nothing: the browser does it, echo cancellation included |
| UDP blocked | the same frames over WebSocket, tested | a TURN server, or RTP over TCP |
| Bad network | very good Chromium → anyone; weak when Firefox or Safari **send** at 1 % loss or more | good in every browser (read, not measured) |
| Tests | server, protocol and client logic in one simulated world | the browser's half stays outside the simulation |
| Echo cancellation | **not proven** | works, it is what browsers build it for (read) |

B stays the fallback. Its deciding risk, the DTLS handshake, is solved in `rtc/` (401 lines). If echo cancellation fails, the second-best way is a hybrid: B only for voice in browsers, A for everything else.

## 2. What works

Commands run in this directory, after section 4 "Build".

**Two Chromium pages through the Blood server.** `cd e2e && node call.mjs --synthetic --seconds 6` (`logs/call-silent.txt`):
```
page 1 (chromium, webtransport) member 1 connect 15.3ms join 19.2ms max datagram 1203 error null
  sent: audio 303, video 181 (1 key, avc1.42E028, no-preference, drawn, 2.00 Mbit/s), key requests 0
  received: audio 303 (gaps 0), decoded 303, peak level 1.01; video 181, decoded 181 at 1280,720, decode errors 0
  audio send->receive n=303 p50=0.36ms p95=5.55ms p99=9.18ms max=19.48ms
  video send->receive n=181 p50=0.71ms p95=3.67ms p99=10.06ms max=12.87ms
```
With Chromium's fake microphone and camera instead of `--synthetic` (`logs/call.txt`, 17:51): 399 of 399 audio packets and all 160 frames, audio p50 0.28 ms, video p50 0.51 ms, capture → decoded p50 2.6 ms. In that log the rows headed `--ws` and `--ws2` really ran WebTransport; the WebSocket results are in `call-ws.txt` and `call-silent.txt`.

**Firefox 159 and WebKit 27.2 with Chromium, both directions** (`logs/call.txt`): audio without gaps, all frames decoded. Firefox sent VP8, WebKit sent H.264 from a drawn picture, because headless WebKit has no fake camera. Largest datagram: 1203 bytes in Chromium, 1024 in Firefox and WebKit.

**WebSocket with the same frames** (`--ws` both, `--ws2` mixed with WebTransport, `--blocked` closes UDP; `logs/call-silent.txt`, `logs/call-ws.txt`): all pass. Chromium and WebKit fall back at once when the port refuses; where nothing answers our own 2.5 s limit decides (Firefox needed it). So **no TURN server**. Under loss WebSocket has head-of-line blocking; that was not measured.

**Certificates** (`node certs.mjs`, `logs/certs.txt`):

| Certificate | Chromium | Firefox | WebKit |
|---|---|---|---|
| self-signed, 13 days, ECDSA P-256, with `serverCertificateHashes` | accepted | accepted | accepted |
| the same without hash; or with a wrong one (Chromium, WebKit) | refused | refused | refused |
| private CA, 80 days | refused | refused | refused |
| the same in Chromium with `--webtransport-developer-mode` or `--origin-to-force-quic-on`, plus a pinned key | accepted | – | – |

A certificate from a public CA behind a real domain was **not tested** (it needs a public name); it is the ordinary case of the standard (read).

**Bad network in real browsers.** `node loss.mjs --loss 5 --delay 50` puts a UDP proxy inside the test. Loss and delay apply to each direction of *each* of the two hops, so 100 ms is the floor and 5 % per hop is 9.75 % end to end.

| Sender → Chromium | Loss, delay per hop | Frames decoded | Video p50 / p95 | Audio p50 / p95 | Log |
|---|---|---|---|---|---|
| Chromium, `low-latency` | 0 %, 50 ms | 356 of 361 | 109 / 126 ms | 102 / 117 ms | loss-silent |
| Chromium, `low-latency` | 5 %, 50 ms | 344 of 360 at 1.9 Mbit/s | 208 / 335 ms | 101 / 104 ms | loss-silent |
| Chromium, `default` | 1 %, 50 ms | 352 of 361 | 157 / 336 ms | 105 / 114 ms | loss-silent |
| Chromium, `default` | 5 %, 50 ms | 168 of 190 at 1.1 Mbit/s | 493 / 1050 ms | 107 / 126 ms | loss-silent |
| WebKit | 0.5 %, 15 ms | 301 of 300 | 32 / 67 ms | 31 / 43 ms | loss |
| WebKit | 1 %, 50 ms | 239 of 253 at 1.2 Mbit/s | 137 / 729 ms | 109 / 168 ms | loss |
| Firefox, one connection | 1 %, 50 ms | 117 of 128 at 1.4 Mbit/s | 568 / 1481 ms | **1556 / 3033 ms** | loss-firefox-split |
| Firefox, audio on its own connection | 1 %, 50 ms | 95 of 111 at 1.2 Mbit/s | 1041 / 2633 ms | **103 / 112 ms** | loss-firefox-split |
| Firefox, audio on its own connection | 5 %, 50 ms | 41 of 65 | 2461 / 6251 ms | 102 / 115 ms | loss-firefox-split |

(Received can exceed sent by a frame or two, because the counters stop at different moments.) Voice therefore survives everywhere once it has its own connection; video sent *from* Firefox or Safari degrades early.

**The whole server under a simulated network.** `blood test app --seeds 200:200` (`logs/seeds.txt`): 4 seeded tests × 200 seeds, 800 pass in 2 min 22 s. `bin/media sim 20` (`logs/sim.txt`, three people, real QUIC and TLS, 23 s of call in about 1.3 s):
```
5 % loss, 50 ms per link, bbr, audio repeated
  audio: 98.42 % arrived (1126 by repetition) n=11814 p50=102.14 p95=122.01 p99=123.44 max=175.29 ms
  video: 98.83 % decoded, n=3558 p50=217.40 p95=335.27 p99=445.33 max=789.06 ms, ...
5 % loss, 50 ms per link, cubic, audio repeated
  video: 0.02 % decoded, n=1 p50=9939.90 ...
```
The simulation says 217 / 335 ms for the case where real Chromium measured 208 / 335 ms, so its numbers can be trusted for design work. Without repetition 89.4 % of the audio arrives, with it 98.4 %.
It has already paid off: its first run found a relay bug that froze receivers (section 6), and undoing that fix on purpose (`let missed = false` in `app/relay.blood`, then `blood test app --seeds 200:40`) fails the healing test at seed 218 and the in-sync test at seed 205, each with a `--replay` token.

**All tests:** `blood test vendor/quic vendor/h3 app` → `ok listed=0 picked=87 executed=87 passed=87 failed=0`.

**Candidate B's risk.** `node rtc.mjs chromium` (`logs/rtc.txt`): an `RTCPeerConnection` against STUN, DTLS and SRTP in Blood and OpenSSL. DTLS **1.3** (`"tls":"FEFC"`), `SRTP_AEAD_AES_128_GCM`, connected in 110 ms, 239 of 239 frames and 400 audio packets back, 0 lost, drawn → presented p50 17 ms. The browser's jitter buffer adds 8 ms for video and 32 ms for audio; that is the bar for our own.

**Codecs on this Mac** (`node codecs.mjs`, `logs/codecs.txt`, 1080p, encoded and decoded): Google Chrome 159 has hardware H.264 and HEVC, and only software VP8, VP9 and AV1. WebKit has H.264, HEVC, VP9 and AV1. Firefox: VP8, VP9, AV1 in software. Opus in both directions everywhere.

## 3. What does not work

1. **Echo cancellation is unproven, and asking for it wrongly is harmful.** With A, playback runs through Web Audio, not through a peer connection. What the browsers do with that is described inconsistently:
   - `echoCancellation: true` must remove at least WebRTC tracks and *should* remove as much as `"all"` ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/MediaTrackConstraints/echoCancellation)).
   - Chrome's software canceller uses its own playout as the reference ([Chrome](https://developer.chrome.com/blog/more-native-echo-cancellation)), which would include Web Audio.
   - Firefox uses one output device ([bug 1879180](https://bugzilla.mozilla.org/show_bug.cgi?id=1879180)).

   Needs a test with speakers and a microphone. Workaround if it fails: play the mix through a local loopback pair of `RTCPeerConnection`s (known trick, not tried), or the hybrid from section 1.

   **Never ask for `echoCancellation: "all"`.** On this Mac, `getUserMedia({ audio: { echoCancellation: { exact: "all" } } })` in headless Chromium, with a *fake* microphone and no `AudioContext`, was my page's only sound call at 18:02:18. The system log shows coreaudiod asking synchronously for `kTCCServiceAudioCapture` (msgID 558.16658), `AUTHREQ_PROMPTING` in the name of the app that had started the browser, and no reply afterwards. That page hung at once; from 18:04:53 on, programs all over the Mac did (reported by the coordinator), including my three engines from 18:05:51. That the unanswered prompt blocks the service is an inference from the log. Whether an ordinary visible Chrome does the same is unknown. `true` and `"remote-only"` ran only after the hang, so nothing is known about them. All earlier runs used `false` and caused no trouble.

2. **`pkg/http.h3` had no WebTransport.** Missing: the settings, extended CONNECT with `:protocol`, stream types 0x54 and 0x41, session IDs, error mapping, a second ALPN. Added in `vendor/h3` (329 lines added, 19 removed; `webtransport.blood` is the core). It speaks draft-02, which all three engines accept; the IETF draft is at [17](https://www.ietf.org/archive/id/draft-ietf-webtrans-http3-17.html), so expect one update.

3. **`pkg/quic` blocks datagrams behind one that is too large.** `send_datagram` accepts it, ngtcp2 never sends it, and all later ones wait for good. Still in 0.0.20: `cd upstream-bug && blood test quic -k "larger than the path"` →
   `quic/conn_tests.blood:793: Option.None … assert failed`. Fixed in `vendor/quic` by refusing it. Worth reporting upstream.
   Also changed there (210 lines added, 18 removed): several datagrams per packet, a queue that drops the oldest when full instead of failing, streams in order instead of round robin, no 64 KiB of zeroing per receive, a batch UDP socket, a seed for OpenSSL's randomness.

4. **Browsers' congestion control.** `congestionControl: "low-latency"` gives BBR in Chromium. Firefox and WebKit take the hint but behave like loss-based control (measured above; their source was not read). No engine tells the page its send rate, so the server's REPORT is the only signal that works everywhere. No workaround for video uplinks from Firefox and Safari on lossy lines except a lower bitrate; our native client does not have the problem.

5. **Firefox lets datagrams starve behind stream data** (audio p50 1.6 s at 1 % loss; [W3C issue 388](https://github.com/w3c/webtransport/issues/388)). Workaround, measured: a second connection for audio.

6. **Firefox on Android has no WebCodecs**, so no calls there ([caniuse](https://caniuse.com/mdn-api_videoencoder)). No workaround found short of a WASM codec.

7. **`isConfigSupported` is not to be trusted.** Playwright's Firefox claims H.264 and fails, WebKit claims VP8 and times out. Workaround: take the next configuration on error (`web/call.js`).

8. **A slow line gets no picture.** 600 kbit/s wanting 2.5 Mbit/s: voice stays at p50 43 ms, but p95 is 892 ms for BBR's first seconds, and video is off. Needs layers (simulcast) and a server that starts with the small one.

9. **Overload is not graceful.** Up to 288 forwarded streams (720 Mbit/s) one thread kept up in every run (98 to 100 % whole). At 336 to 480 streams results swung between 100 % and 54 % whole for the same build and command (`logs/load-saturate.txt`), often with the thread at only 50 % of a core. Unexplained; I suspect (guessed) that the busy Mac paused the thread long enough to overflow the socket buffer, after which retransmissions keep it behind. Cap the calls per thread well below that.

10. **Not built or not tested:** Linux (only macOS was built), IPv6, public addresses, changing network during a call (`Node` keeps the first address of a link), `Origin` check, tickets in HELLO, playback with a jitter buffer, lip sync, screen capture, phones.

### Browser support, December 2026 (read)

| | Chrome, Edge | Firefox | Safari |
|---|---|---|---|
| [WebTransport](https://caniuse.com/mdn-api_webtransport) | 97, Android yes | 114, Android yes | 26.4, iOS too |
| [`serverCertificateHashes`](https://caniuse.com/mdn-api_webtransport_webtransport_options_servercertificatehashes_parameter) | 100 | 125 | 26.4 |
| [`VideoEncoder`](https://caniuse.com/mdn-api_videoencoder) | 94, Android yes | 130 desktop, **Android no** | 16.4 |
| [`AudioEncoder`](https://caniuse.com/mdn-api_audioencoder) | 94 | 130 desktop | 26 |
| [`MediaStreamTrackProcessor`](https://caniuse.com/mdn-api_mediastreamtrackprocessor) | in the window | no | 18, worker and video only |

WebTransport reaches 92 % of users, WebCodecs video 96 %. Share of real sessions that can encode / decode ([data set](https://webcodecsfundamentals.org/datasets/codec-support-table/)): H.264 64 / 98 %, HEVC 43 / 77 %, VP8 about 100 / 100 %, VP9 24 / 90 %, AV1 20 / 86 %, Opus 97 / 97 %. So: **offer H.264 first, VP8 when that fails**, HEVC and AV1 only between clients that announce them. Chrome 158 brought hardware encoding through D3D12 on Windows ([Chrome](https://developer.chrome.com/blog/d3d12-video-encoding)). Hashes need a validity below two weeks and ECDSA P-256 ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/WebTransport/WebTransport)).

## 4. How to do it

### Build from a clean checkout

Needs Blood 0.0.20, cmake, and OpenSSL 3.5 or later with headers (default `/opt/homebrew/opt/openssl@4`, else `OPENSSL_ROOT`).
```sh
export BLOOD_JOBS=4 PATH=$HOME/.blood/bin:$PATH
./build-native.sh                       # ngtcp2 1.25.0, checksum verified, static, into vendor/quic/native
./make-certs.sh                         # test certificates; the short one is valid for 13 days
blood build media.main -o bin/media     # server, `media load`, `media sim`
blood build rtc.main -o bin/rtc         # candidate B
blood check vendor/quic vendor/h3 app rtc && blood test vendor/quic vendor/h3 app
cd e2e && PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 npm ci
node call.mjs --synthetic --seconds 6   # also --ws, --ws2, --blocked, --sender firefox
```
Browser runs on a shared machine: always `--synthetic`. It makes its samples in JavaScript, calls neither `getUserMedia` nor `AudioContext`, and passed while this Mac's sound service hung. Firefox and WebKit start only with `REAL_SOUND_OUTPUT=1`. `rtc.mjs` opens an `AudioContext`: run it only where that is fine. `certs.mjs` and `codecs.mjs` need the variable too, for their Firefox and WebKit rows.

### Manifest
```
Package {
    name: "media"
    entry: "media.main"
    caps: [.Net, .Clock, .Fs, .Env, .Stdio, .Random]
    ffi: Ffi {}
    deps: [
        Dep { name: "quic", allow_ffi: true, caps: [.Net, .Clock] }
        Dep { name: "http.h3", allow_ffi: true, caps: [.Net, .Clock] }
    ]
}
```
`vendor/quic/package.blood` links the static library from inside the package: `include_dirs: ["native/include"]`, `lib_dirs: ["native/lib"]`, `libs: ["ngtcp2_crypto_ossl", "ngtcp2", "ssl", "crypto"]`.

### Wire format (`app/wire.blood`, `web/link.js`)

One object = one QUIC datagram, one unidirectional stream, or one binary WebSocket message. Big endian.
```
 0      1       2         4            8                      16            20
 kind | flags | track   | sequence   | capture time in µs   | video only  | payload
 u8   | u8    | u16     | u32        | u64                  | 4 bytes     |
```
- `track = member << 5 | slot`: 2047 members of 32 tracks. The server assigns the member number and checks it, so one header serves every receiver unchanged and forwarding copies nothing but bytes.
- Video adds `codec u8 | layer u8 | encode delay u16` (100 µs units).
- Kinds: `AUDIO 1` (datagram), `VIDEO 2` (one stream per frame), `HELLO 0x10` (first object; becomes a signed ticket), `WELCOME 0x11`, `KEY_REQUEST 0x12`, `REPORT 0x13`.
- `FLAG_KEY 1`. `FLAG_REPEAT 2` on audio: `u16` length and the previous Opus frame come first. Switch it on when loss shows; it costs about 40 kbit/s per stream.
- `REPORT` goes back to the sender, **reliably**, when a frame has arrived whole. The age of the oldest unreported frame is the uplink queue; `pacing()` in `web/call.js` turns it into a bitrate, starting at 800 kbit/s.
- Add before real use: a version byte in HELLO, and resolution and codec description in a reliable TRACK object instead of guessing the codec from a fixed list.

### Transport rules
- Browser: `new WebTransport(url, { congestionControl: "low-latency", requireUnreliable: true, serverCertificateHashes })`, `datagrams.outgoingMaxAge = 200`, one `createUnidirectionalStream({ sendOrder: -seq })` per frame (oldest first).
- Two connections per member: audio, and everything else. The spike joins the second as another member; the real server ties both together through the ticket.
- Native client: the same `Connection` with ALPN `gelabber-media/1`, no HTTP/3 (`app/client.blood`).
- Server: `congestion_control: .Bbr`. Cubic decodes 0 to 6 % of the video at 5 % loss in the simulation.
- A receiver whose oldest unsent frame is older than 300 ms gets no more video until a key frame, and is retried after 1, 2, 4 … 32 s (`app/relay.blood`).

### Certificates for self-hosters
Recommended: the server makes its own 13-day ECDSA P-256 certificate, renews it weekly, keeps the old one valid meanwhile, and hands out the current hashes with the join ticket over the normal HTTPS API. Then the operator configures nothing except one open UDP port, and the media server never needs the reverse proxy's certificate. It needs renewal of the listening certificate without dropping calls. Creating certificates from Blood is not built: `openssl` as in `make-certs.sh`, or about 60 lines in the C shim (guessed). A configured certificate from a public CA should stay possible.

### The server as a state machine

`Node` (`app/node.blood`) holds every connection, WebSocket and room. It has no socket, no clock and no thread:
```
pub fn Node.on_udp(mut n: Node, packet: [u8], from: std.sys.SocketAddr, now_ns: u64) needs { quic.Native }
pub fn Node.on_time(mut n: Node, now_ns: u64) needs { quic.Native }
pub fn Node.next_deadline(n: Node) -> Option<u64> needs { quic.Native }
pub fn Node.write_udp(mut n: Node, now_ns: u64) -> Option<UdpBatch> needs { quic.Native }
pub fn Node.ws_received(mut n: Node, id: u64, data: [u8], now_ns: u64) needs { quic.Native }
pub fn Node.ws_flush(mut n: Node, id: u64, now_ns: u64, send: |std.bytes.Bytes, u64| -> u64)
```
The type system proves it: `needs { quic.Native }` is all it may use (`Node.new` also needs `Random`). `main.blood` is the only file with sockets, and its loop is short: receive everything, `on_time`, serve TCP, write everything, wait until `next_deadline`.

Forwarding decisions sit one level deeper in `Relay` (`app/relay.blood`), which needs nothing at all: values in, receivers and orders out.

`World` (`app/sim.blood`) puts `Node` and real `Client`s around a simulated network. Events are ordered by time, then by number; every link has delay, jitter, loss, rate and queue; time jumps to the next event. What it takes to repeat exactly: `std.rand.seeded(seed)`, `std.sys.Random.Fixed`, and `quic.seed_randomness` for OpenSSL. Test pattern, as it ran:
```
test "a run repeats exactly under its seed" (seed: u64) {
    provide { quic.Native, std.sys.Random = std.sys.Random.Fixed } {
        let first = world(seed, some_call(seed, SIM_START_NS))?
        first.run(SIM_START_NS + 2u64 * SECOND)
        let trace = first.trace
        let packets = first.packets
        first.close()
        let again = world(seed, some_call(seed, SIM_START_NS))?
        again.run(SIM_START_NS + 2u64 * SECOND)
        let same = again.trace == trace && again.packets == packets
        again.close()
        assert packets > 100u64
        assert same
    }
}
```
The other three check properties, not numbers: after a bad network heals everybody sees and hears everybody; one slow member delays nobody else; whoever counts as in sync was given every frame since its key frame. Next: members that join and leave, a changing address, two connections per member, and the jitter buffer and rate control written in Blood so that they run in the same world (and as WASM in the browser, if that works).

### Files to copy
`vendor/quic`, `vendor/h3` (both rebased onto v0.0.20), `app/{wire,relay,node,ws,client,sim}.blood` with their tests, `web/link.js`, `e2e/lib.mjs`, `e2e/loss.mjs`. The server and simulation are 2,197 lines in all.

## 5. Costs

| What | Number | How |
|---|---|---|
| Latency added by the server | p50 0.02 ms, p95 0.3 to 1.5 ms, p99 up to 3.2 ms | time from receive to sent, printed by the server during load runs (`logs/load.txt`) |
| Whole way over loopback, native client | audio p50 0.30 ms | the same log |
| Per forwarded 2.5 Mbit/s stream | 0.32 % of a core for 24 receivers; 0.21 to 0.26 % at 288 streams | `SECS=8 e2e/load.sh "--rooms 1 --people 25 --senders 1 --bps 2500000 --rtt 20 --audio 0" 12`. The load generator sends frames of 1080p size at 30 per second; the server never looks at pixels |
| Per 25 forwarded voices | 1.5 % of a core with 20 ms round trip, 2.3 % with none | 25 people all talking = 600 forwarded voices: 35.8 % and 54.3 % |
| 25 people, 3 talking | 3.3 % of a core | the same log |
| 8 people, 8 cameras, 8 voices | 15 % of a core, 140 Mbit/s of video out | the same log |
| Packets out per thread | 67,000 to 78,000 a second at 60 to 74 % of a core; best run 102,000 a second at 83 %, all 384 streams whole | `logs/load.txt`, `logs/load-saturate.txt`; unstable above 288 streams, see 3.9 |
| Overload | 16 rooms of 25 people who all talk: one thread sends 440,000 to 520,000 voice frames a second and drops the video | `logs/load-overload-all-talking.txt` |
| Memory | 6.6 MB idle, 18 MB with 25 members and 2 cameras | `ps -o rss` |
| Where the time goes (0.0.19) | about 80 % in the kernel's UDP calls | `sample` |
| Binary | server 1.29 MB, candidate B 0.49 MB; OpenSSL is linked dynamically | `ls -l bin` |
| Compile, first build | 14 s (0.0.19, empty cache), 7.6 s (first after the switch to 0.0.20) | `time blood build media.main` |
| Compile, one real change | 2 to 4 s; `blood check app` 1.3 s | the same |
| All 87 tests | 18.5 s, 32 s of CPU | `time blood test vendor/quic vendor/h3 app` |
| ngtcp2, once | 9 s with download | `logs/clean.sh` |

One thread is enough for the target. What a self-hoster runs out of is upload: one 2.5 Mbit/s screen to 24 people is 60 Mbit/s.

## 6. Traps

Blood
- Loops that read and write peer by peer add latency: read all, then write all. It cost 12 ms per WebSocket hop before.
- `blood test` compiles only what tests reach; `main` stayed broken while tests passed. Run `blood check` too.
- Only the package's `entry` may `provide { quic.Native }`: make tools subcommands of one binary.
- A package that provides `Native` needs `ffi: Ffi {}` even without C code of its own.
- `include_dirs` must lie inside the package.
- `priv fn Type.method` is private to the file, not to the package.
- Linear values must be consumed before `?`, or closed with `defer`.
- `for x in <view Vec>` and indexing `Bytes` need `.view_of()`; since 0.0.20 generics that expect `[T]` do too.
- `@derive(Clone)` is refused (it is automatic); `loop` without `break` is refused.
- 0.0.20's `http.h3` depends on all of `http` for two small functions; with a local copy its capabilities stay at `[.Net, .Clock]`.
- Comment-only edits do not rebuild, so do not measure compile time with them.

QUIC
- `tx_queued_bytes` in `pkg/quic` means *not acknowledged*, not *not sent*. Use `tx_fin_queued && !tx_fin_sent` (`send_progress`). With the wrong one real Chromium decoded 79 of 361 frames at 5 % loss, with the right one all 360.
- Measure "too far behind" in time, not bytes: 256 KiB is 3.5 s at 600 kbit/s.
- Streams overtake each other: a frame can arrive before its key frame, and the relay has to expect that.
- On loopback ngtcp2 acknowledges every packet, which inflates CPU; `media load --rtt 20` avoids it.
- ngtcp2 links against a macOS 27 OpenSSL while the target is 15: a linker warning, harmless here.

Browsers
- `localhost` is `::1` first in Chromium; the server listens on IPv4. Use `127.0.0.1`.
- `sendOrder: seq` sends the newest frame first and starves the one everybody waits for.
- In Firefox `close()` on a stream settles at once, so it says nothing about the queue.
- A REPORT sent as a datagram gets lost, and the sender then waits for ever.
- Audio tests must not touch the sound service: see 3.1.
- Do not judge by one load run on this Mac: the same binary gave 100 % and 54 % within a minute.
