# Findings for the Blood project

Not reported yet. Each has a reproduction on 0.0.20.

| Where | What | Our way around |
|---|---|---|
| `pkg/quic` | one datagram that is too large blocks all later ones | fixed in our copy |
| `pkg/http.h3` | no WebTransport (extended CONNECT) | added in our copy |
| `pkg/quic` | the first retransmission of a handshake waits ngtcp2's default of 1 s, and `TransportConfig` could not change it: on our simulated bad network, connecting took over 3 s in 1 of 65 runs | `TransportConfig.initial_rtt_ms` in our copy |
| `pkg/quic` | a time before the last one (`on_time(now - 1)`) aborts the process inside ngtcp2, without a Blood error | callers keep their clock steady |
| compiler | `assert a == b` for two long `Vec` prints both whole, without the place where they differ | join the differences to a text and compare that with `""` |
| `pkg/ui` | does not compile on Linux as a normal dependency ("GNU-style inline assembly is disabled") | workspace member |
| `pkg/ui` | colour emoji are grey in text runs; 256 pictures per window; no text role for a custom editor | own pictures; patches |
| compiler | a generic struct that contains itself passes `blood check` and does not link | no such type |
