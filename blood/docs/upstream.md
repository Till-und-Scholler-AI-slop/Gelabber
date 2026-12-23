# Findings for the Blood project

Not reported yet. Each has a reproduction on 0.0.20.

| Where | What | Our way around |
|---|---|---|
| `pkg/quic` | one datagram that is too large blocks all later ones | fixed in our copy |
| `pkg/http.h3` | no WebTransport (extended CONNECT) | added in our copy |
| `pkg/ui` | does not compile on Linux as a normal dependency ("GNU-style inline assembly is disabled") | workspace member |
| `pkg/ui` | colour emoji are grey in text runs; 256 pictures per window; no text role for a custom editor | own pictures; patches |
| `pkg/ui/app` | in the turn that opens a window, `on_change` reaches the update before the window has a handle to measure text with | `host/window/run.blood` sends the size once more |
| compiler | a `linear struct` that holds only channels cannot be borrowed by a `fork` ("parallel callbacks can only read captures"), each channel alone can | the channels are single parameters |
| compiler | a closure with `needs { ui.WindowHost }` given to a function that forks is refused, also when it runs outside of the `fork` | the `scope` stands in the caller |
| packages | a package that depends on `tls` directly refuses the grants `via ["http", "tls"]` of the workspace: a member with both cannot be written | the grants are gone, each `Dep` names its `caps` |
| compiler | a generic struct that contains itself passes `blood check` and does not link | no such type |
