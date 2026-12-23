# Findings for the Blood project

Not reported yet. Each has a reproduction on 0.0.20.

| Where | What | Our way around |
|---|---|---|
| `pkg/quic` | one datagram that is too large blocks all later ones | fixed in our copy |
| `pkg/http.h3` | no WebTransport (extended CONNECT) | added in our copy |
| `pkg/ui` | does not compile on Linux as a normal dependency ("GNU-style inline assembly is disabled") | workspace member |
| `pkg/ui` | colour emoji are grey in text runs; 256 pictures per window; no text role for a custom editor | own pictures; patches |
| compiler | a generic struct that contains itself passes `blood check` and does not link | no such type |
