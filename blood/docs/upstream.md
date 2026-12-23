# Findings for the Blood project

Not reported yet. Each has a reproduction on 0.0.20.

| Where | What | Our way around |
|---|---|---|
| `pkg/quic` | one datagram that is too large blocks all later ones | fixed in our copy |
| `pkg/http.h3` | no WebTransport (extended CONNECT) | added in our copy |
| `pkg/ui` | does not compile on Linux as a normal dependency ("GNU-style inline assembly is disabled") | workspace member |
| `pkg/ui` | colour emoji are grey in text runs; 256 pictures per window; no text role for a custom editor | own pictures; patches |
| compiler | a generic struct that contains itself passes `blood check` and does not link | no such type |
| packages | a workspace member named `http.h3` together with the first-party `http` is refused, although the two share no name | the member is called `h3` |
| `blood map --deps --json` | gives the 25 largest uses only, and neither `skipped` nor anything else says so | `--limit 1000000` in `tools/deps.py` |
