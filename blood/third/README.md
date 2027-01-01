# Third-party packages with our changes

Copies from the Blood repository at v0.0.30 (MIT, see `LICENSE`), changed because the project needs
something they do not do yet. Everything else comes from the Blood distribution itself.

| Folder | From | Our change |
|---|---|---|
| `quic` | `pkg/quic` | `patches/quic.patch`: media streams and datagrams, a datagram that is too large is refused. The native library comes from `tools/native.sh` |
| `h3` | `pkg/http/h3` | `patches/h3.patch`: WebTransport. The name is `h3` and not `http.h3`, because Blood refuses a workspace that has a member `http.h3` and uses its own `http` |
| `ui`, `abi` | `pkg/ui`, `pkg/abi` | `patches/ui.patch`: outside pictures on Linux, more pictures, our own text field role, the side buttons of the mouse on Linux, the app sets the shape of the pointer, the X11 window, waiting for a descriptor on Windows, the name of the launcher entry, a title bar in the colour of the theme on Linux and a hook that sees every key by its place on the keyboard (Mac, Linux), headings and the place of a row in a list that the app lays out itself (`describe_seat`), and on Linux a font per missing character and text from right to left (`linux/ui_text_runs.h`). Tests and the hosts we do not use are left out |

Change a file here only for something the app cannot do without it. Then `tools/third.sh SOURCE SOURCE` writes the
patches again. `tools/third.sh OLD NEW` carries our changes to a new Blood release; take a change out when the release has it.
