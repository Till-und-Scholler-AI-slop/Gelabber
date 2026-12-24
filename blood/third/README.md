# Third-party packages with our changes

Copies from the Blood repository at v0.0.20 (MIT, see `LICENSE`), changed because the project needs
something they do not do yet. Everything else comes from the Blood distribution itself.

| Folder | From | Our change |
|---|---|---|
| `quic` | `pkg/quic` | `patches/quic.patch`: media streams and datagrams, a datagram that is too large is refused. The native library comes from `tools/native.sh` |
| `h3` | `pkg/http/h3` | `patches/h3.patch`: WebTransport. Then `sed 's/http\.h3/h3/g'` over all files: Blood refuses a workspace that has a member `http.h3` and uses its own `http` |
| `ui`, `abi` | `pkg/ui`, `pkg/abi` | `patches/ui-*.patch`: outside pictures on Linux, more pictures, our own text field role, quitting is not closing, on Linux waiting for a descriptor, the right mouse button and the X11 window, the first two on Windows too, the name of the launcher entry and a title bar in the colour of the theme. Tests and the iOS host are left out |

Change a file here only for something the app cannot do without it. Update the patch in the same
commit, and take the change out when a Blood release has it.
