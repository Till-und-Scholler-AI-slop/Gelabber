# ui-native: a full desktop client on `pkg/ui`

Measured on 2026-12-23 on an Apple M5 Pro (18 cores, macOS 27.2) with a load average between 16 and
40 from other work. Numbers come from Blood **0.0.20** unless a line says 0.0.19. "Read" means seen
in the source and not run. "Guess" means neither.

The Mac's screen was locked during all runs. "On screen" therefore means a real window with real
presents behind the lock screen, and nobody has looked at that window live.

## 1 Verdict

**Go with changes.** On macOS one Blood code base carries the whole chat window today, with smooth
scrolling, 60 fps video and tests that read the scene as text; Linux draws and works from the same
code. The changes: ship our own copy of `pkg/ui` with three small patches, our own emoji pictures,
and one native file per system for tray, file drop and right click. Windows is the open risk: the
program cross-builds from this Mac and starts under Wine, but no picture from it has been seen, so
the next step is one run on a real Windows PC.

| | macOS | Linux | Windows |
|---|---|---|---|
| Builds | yes | yes, in Docker, only with a vendored `pkg/ui` | yes, from the Linux container, without Visual Studio |
| Draws the chat | yes | yes (software renderer) | **not seen** |
| Live window clicked and typed in | through posted events | yes, X11; Wayland only opened | no |
| Video | shared texture, 0.1 ms per frame | pixel upload, patch 01 | pixel upload exists, waits for the GPU (read) |
| Tray, file drop, right click | own native code, works | to write | to write |
| Screen reader | works, patch 03 for the composer | off in `pkg/ui` (read) | UI Automation is there (read) |

## 2 What works

All macOS lines below come from one run of `tools/prove_mac.sh`; its output is `out/proof-mac.txt`.
Pictures are in `shots/`; `shots/overview.png` shows macOS and Linux side by side.

### Text

| Point | Result | Proof |
|---|---|---|
| Bold, italic, strike, code, links, mentions, spoilers in one wrapped paragraph | works | `out/chat-release shot top shots/top.png` |
| Clickable link inside a wrapped line, spoiler that opens | works | tests "a link inside a wrapped paragraph…", "a spoiler is hidden…" |
| Select across several messages and copy with authors | works; the list scrolls along at the edges (that part has no test) | test "a drag selects across messages…" |
| Colour emoji in text | macOS: system font through `v.icon`. Linux and Windows: our own pictures | `shots/emoji.png`, `shots/linux-emoji.png` |
| Custom emoji inside text, animated too | works, any `ImageId` | `shots/end.png` |
| Arabic, Japanese | works; Linux needs a named font per script | `shots/linux-end.png` |
| Input method (preedit, commit) | works through events; no real input method was tried | test "text of an input method…" |
| Multi-line composer: caret, words, undo, whole-emoji delete | works, our own code (159 lines) | test "typing, line breaks…" |

### List of 10,000 messages with mixed heights

Tests prove: 50 older messages arrive above and nothing moves; the list sticks to its end only when
it was at its end; a jump lands on a message that was never laid out.

```
$ out/chat-release scroll memory 600          600 frames of 120 points each
wall per frame: p50 2.99 ms, p95 4.944 ms, p99 8.265 ms, worst 13.731 ms
cpu per frame:  p50 0.761 ms, p95 1.123 ms, p99 1.67 ms, worst 6.024 ms
$ out/chat-release scroll screen 600
wall per frame: p50 8.337 ms, p95 9.873 ms, p99 12.304 ms, worst 14.226 ms
cpu per frame:  p50 1.165 ms, p95 1.595 ms, p99 1.858 ms, worst 7.0 ms
$ out/chat-release idle 10
idle: 1 turns in 10 s, 0.01363287438148787 % of one core
```

On screen 8.3 ms is the 120 Hz display itself. Memory (peak) was 68 MiB off screen, 129 MiB on screen.
0.0.19 and 0.0.20 are equally fast: run in turns three times each, CPU p50 was 0.77–0.79 and
0.75–0.85 ms.

### Moving pictures: 1920x1080 at 60 fps for 5 s

`pkg/ui` already has a way on Metal: an external texture slot. No patch was needed there.

| Way | Shown | CPU of one core | Handing over one frame |
|---|---|---|---|
| IOSurface, off screen | 298 of 300 | 5.9 % | 0.10 ms |
| IOSurface, on screen | 299 of 300 | 7.4 % | 0.09 ms |
| BGRA bytes, off screen | 300 of 300 | 13.4 % | 1.48 ms |
| BGRA bytes, on screen | 300 of 300 | 15.1 % | 1.33 ms |
| same window, video stands still | – | 3.9 % | – |
| NV12 surface | refused, all 299 | – | – |

Command: `out/chat-release video surface|upload|nv12|still memory|screen 5`. NV12 is refused because
a slot holds one plane. Ask VideoToolbox for `kCVPixelFormatType_32BGRA`.

On Linux nothing existed, so patch 01 (57 changed lines) adds `upload_external` to the wgpu
renderer. It reuses its texture. Result in the container: no frame refused, 0.31–0.41 ms per
handover. Only 92 to 167 of 302 frames were shown, because the software renderer used all four cores.

### Pictures

Decoded from bytes at run time with `pkg/image`, CPU time, median of 5 (`out/chat-release pictures`):

| File | Time |
|---|---|
| 800x450 PNG / JPEG | 0.7 / 1.0 ms |
| 512x512 WebP lossy, 800x450 lossless | 0.8, 0.2 ms |
| 160x160 GIF, open and first frame | 0.07 ms |
| 3840x2160 JPEG with noise, 1.7 MB | 12.2 ms |
| 3840x2160 PNG with noise, 14 MB | 39.4 ms |

4K decoding belongs on a worker thread. Releasing works: a 4K picture uploaded and released 100
times left the memory peak at 156 MiB. Animated GIFs play into one texture and leave the rest of
the window alone. Rounded masks: `Style.radius` and `ui.kit.avatar_image(…, .Circle)`.

### Windows and desktop (macOS, `out/chat-release desktop`)

Second window at a given place and size, always on top on and off, close, hide to the tray and come
back from the tray menu, tray icon, file drop with name and place, right click with a context menu,
clipboard with text, files and a PNG (342 bytes out, 342 back), window position and state, file
dialog (opened, then cancelled by the check).

### Screen reader and focus (macOS, `out/chat-ws a11y`, output in `out/a11y.txt`)

The real AX tree has 201 lines: buttons, the list, one row per message with its text.
Pressing `#  voice-lab` through the accessibility API switched the channel (`channel 1 -> 2`). Tab
order, Enter, Escape, focus back after a popover and the modal dialog are covered by headless tests.

### Linux

```
$ tools/to_linux.sh                                              builds in the container
$ docker cp tools/live_linux.sh blood-spike-ui20:/tmp/
$ docker exec blood-spike-ui20 sh /tmp/live_linux.sh             Xvfb and xdotool
```

xdotool clicked a channel, typed "hello from xdotool", sent it with Enter and turned the wheel; the
pictures show each step (`shots/linux-live.png`). The first run typed "hellofromxdotool": a bug in our
composer that no test had seen, fixed and now covered (see 4).
Under Wayland (headless Weston) the window opened, was configured and committed 7 times in 6 s;
no input was tried there.

### Windows

`tools/to_windows.sh` gives `out/win/chat.exe`, 6.3 MB. Under Wine 10 in an x86-64 container a build
with `BLOOD_CPU=generic` started, and `chat.exe assets` ended with exit code 0. Drawing got this far:

1. Wine's own Direct3D 12 (vkd3d 1.2) refused every shader: `Invalid shader`.
2. With vkd3d-proton 3.2 the device came up and no pipeline was refused any more. Then the process
   ended with a segmentation fault, with or without driver threads. The cause was not found; it may
   be the emulated CPU, Mesa's software driver or our program.

## 3 What does not work

| Gap | Smallest proof | Way around |
|---|---|---|
| `pkg/ui` as a normal dependency does not compile on Linux | `blood build` there: "GNU-style inline assembly is disabled" (`UI_LINUX_DEP_LIB`) | make it a workspace member: `tools/make_workspace.py` |
| Colour emoji in a text run | glyphs go through a one-channel atlas (read); macOS draws them grey, Linux as boxes | emoji as pictures over the text, see 4 |
| Linux finds no font by itself for other scripts | `⚙` and `↩` in buttons are boxes in `shots/linux-top.png` | register a face per script; use pictures for icons |
| Right and middle click, file drop, tray | no shell sends them (read) | `native/native_mac.m` posts events with `blood_ui_post_event`; the same to be written for Win32, X11 and Wayland |
| Composer is no text field for a screen reader | AX tree without `AXTextField` | patch 03, `View.describe_field` |
| 256 pictures per window | 257th `upload_image` refused | patch 02 raises it to 2048 (measured on macOS; Linux on 0.0.20 too) |
| D3D12 pixel upload | read: makes a new texture and waits twice for the GPU per call | not written, see below |
| Shared GPU textures on Windows and Linux | read: no DXGI handle and no dmabuf import | not written, see below |
| Notifications | "notifications require a bundled app with a bundle identifier"; title, body and subtitle only, no buttons (read); Linux and Windows unsupported (read) | bundle on macOS; own native code elsewhere |
| Input methods on X11 | read: only Wayland's `text-input-v3` is there | none found; Wayland |
| Linux screen reader | read: `UI_LINUX_A11Y_ENABLED 0` | none found |
| File dialog | blocks the window while open (read) | run calls and media on their own threads |

**Smallest patch for Windows video (guess, not written).** Open the shared handle with
`ID3D12Device_OpenSharedHandle`, store the texture in `g->externals[slot-1]`, write its view with
`write_tex_srv`, and keep one entry per handle. For bytes: keep the texture and use a ring of upload
buffers instead of waiting for the GPU. Patch 01 shows the same change for Linux.

**Not proven here:**

- Fullscreen: macOS reported `NSWindowWillEnterFullScreen`, but the change never finished behind the
  lock screen.
- Opening the browser: `open_url("file://…")` was refused as it should be. A real web address was not
  opened, because that would have put a tab on someone's screen.
- Any GPU other than Apple's, and scrolling or video speed on Linux and Windows hardware.

## 4 How to do it

### Build

```sh
export BLOOD_JOBS=4 PATH=$HOME/.blood/bin:$PATH
# macOS, plain pkg/ui
blood pkg fetch && blood build --release -o out/chat-release && blood test
# macOS, patched pkg/ui
python3 tools/make_workspace.py ws && cd ws && blood pkg lock && blood build chatui.main --release -o ../out/chat-ws && cd ..
# Linux: put the two archives named in linux/Dockerfile into linux/dl first
docker build -t blood-spike-ui20 linux
docker run -d --name blood-spike-ui20 --cpus 4 --pull never blood-spike-ui20 sleep 86400
tools/to_linux.sh
tools/in_linux.sh './chat shot top /tmp/top.png' && docker cp blood-spike-ui20:/tmp/top.png shots/linux-top.png
# Windows, after tools/to_linux.sh
tools/to_windows.sh
```

The first block was run in a fresh copy without `.blood` and `out`.

Building for Windows straight from the Mac fails at the C part: headers and `lld` are missing
(0.0.19). `windows/cc` stands in for Clang and uses the free mingw-w64 headers instead of
Microsoft's SDK. A release build for real PCs should be repeated with Microsoft's tools.

### Manifest

```
deps: [
    Dep { name: "ui", source: .Blood, allow_ffi: true, allow_callbacks: ["blood_ui_live_relayout_cb"] },
    Dep { name: "ui.app", source: .Blood, allow_ffi: true },
    Dep { name: "ui.desktop", source: .Blood, allow_ffi: true },
    Dep { name: "ui.tokens", source: .Blood },
    Dep { name: "image", source: .Blood },
]
toolchain: "0.0.20"
```

As a workspace member write `.Path { path: "../pkg/ui" }`, drop `allow_callbacks`, and move
`toolchain` to `workspace.blood`.

### Tests: click, type, scroll and read the window as text

This is the pattern for every UI test. No window, no GPU; 16 tests take 1.7 s after an edit. The full
file is `src/chat_tests.blood`.

```
struct Stage { w: ui.Scene<Msg>, s: App, sh: ui.FakeShell }

fn step(mut t: Stage) { let _ = t.w.step_with(t.s, mut t.sh, ui.OutlineText {}, { s, mut v => draw(s, mut v) }) }

/// Feeds one input event through hit testing, focus and key routing.
fn feed(mut t: Stage, ev: ui.Input) {
    t.w.input_with(mut t.s, ev, { s, mut v => draw(s, mut v) }, { mut s, move m, move c => { provide { TextHost.Fixed } { on(mut s, move m, mut c) }; c } })
    step(mut t)
}

/// Feeds what the operating system's part of pkg/ui would send, one step before `feed`.
fn host(mut t: Stage, kind: u32, a: i32, b: i32) {
    let ev = ui.engine.HostEvent { kind, mods: 0u32, a, b, t_ns: 0u64 }
    let _ = ui.engine.dispatch_host_event_with(ev, mut t.w, mut t.s, { s, mut v => draw(s, mut v) }, { mut s, move m, move c => { provide { TextHost.Fixed } { on(mut s, move m, mut c) }; c } })
    step(mut t)
}

test "a drag selects across messages and copies them with their authors" {
    let t = sample()
    let .Some(from) = find(t, "item", LINES[12]) else { assert false; return }
    let .Some(to) = find(t, "item", "ok") else { assert false; return }
    feed(mut t, .Move { x: from.x + 200.0, y: from.y + 50.0 })
    feed(mut t, .Down { x: from.x + 72.0, y: from.y + 48.0 })
    feed(mut t, .Move { x: to.x + 200.0, y: to.y + 12.0 })
    feed(mut t, .Up { x: to.x + 200.0, y: to.y + 12.0 })
    press_with(mut t, .Char { ch: 'c' }, ui.Mods { cmd: true })
    assert t.s.asks == [Ask.Copy { text: "Omar Haddad, 00:12\n${LINES[12]}\nok" }]
}
```

- `seen(t)` reads `t.w.a11y.pack_full(…)`: role, label, value, flags and rectangle of every node.
  `outline(t)` prints it, `find` and `click` use it. So tests see what a screen reader sees.
- Text is measured by the service `TextHost`. Tests provide `TextHost.Fixed` (half an em per
  letter), so numbers are exact and the same on every machine.
- Side effects (copy, open a link) are values in `App.asks`. Tests compare them, `serve()` runs them.
- **Type through `host`, not only through `feed`.** `.Commit` skipped the step where the space bar
  was lost; `host` (new in 0.0.20) showed exactly the bug of the live window.

### Pictures without a window

```
let r = ui.app.Runner.open_headless<Win, Msg>()
defer r.close()
faces(mut r)
...
for _i in 0..4 { let _ = turn(mut r, mut s, true); animate(mut r, mut s, mut plays) }
let _ = r.with_window(.Main) { mut sh => { ok = sh.screenshot(path) } }
```

`out/chat-release shot top|end|emoji|dialog|typing|long FILE.png` writes 2560x1600 with the real
fonts and the real GPU path. On Linux it needs no X server. An agent can judge a UI change from this
file. `shot()` in `src/main.blood` is the whole recipe; bring a state in with messages, turn four
times, take the picture.

### Text with several styles

`ui.tokens.layout_rich(doc, width, book, mut out)` breaks one paragraph with many styles into runs.
`src/rich.blood` wraps it: `parse`, `Rich.layout`, `hit`, `caret`, `marks`, `copy_text`. The layout
is pure and may only look widths up, so misses are written down, measured, and the layout runs
again until nothing is missing (`BookRef.fill`). Links are own nodes over the text, so hit testing,
focus and the screen reader know them.

**Emoji:** the run keeps its place in the line with a fixed width (1.35 em, `emoji_width`), and
`emoji_face` draws the picture there. `tools/emoji_png.py` cuts pictures out of Noto Color Emoji (SIL
Open Font License). On macOS `CHAT_OWN_EMOJI=1` shows them too. Recommendation: use our own on all
systems, then the same message has the same height and look everywhere.

**Theme:** the dark theme is a set of named colours in `src/app.blood` (`C_RAIL`, `C_RAISED`, …). A real
client should hold them in one value that can change at run time; that was not tried.

### List

`ui.VList` keeps heights and the anchor. `App.settle` lays out only the rows in sight, gives the
list their true heights, and repeats until nothing changes. Unknown rows start with
`guess_height`. `prepend` keeps the anchor by itself.

### Video

```
let .Some(slot) = ui.ExternalSlot.new(1) else { return false }
say(mut r, mut s, .Video { slot: .Some(ui.ImageId.external(slot)) })      // v.image shows it
sh.bind_external(slot, .PixelBuffer, object, premul)                      // macOS, every frame
sh.upload_external(slot, bytes, 1920, 1080, .Bgra8)                       // everywhere (Linux: patch 01)
r.invalidate(.Main)
```

The decoder's thread wakes the window with `blood_ui_post_event`. Guard `ui.MacUnsafeHost` with
`if std.os.target() is .MacOs { … }`, or Linux does not link.

### Under the shared view vocabulary of `ui-web`

Read from `ui-web/app/view/node.blood` and `native/lower.blood`; a design, not built. The vocabulary
can stay. These are the additions:

| Part | What the vocabulary needs | What stays in the native shell |
|---|---|---|
| Rich text | A rule: `Para`, `Heading`, `Quote`, `Item` and `Pre` hold only inline kinds. New inline kinds `Mention`, `Spoiler` (Press opens it) and `Emoji` (picture plus the text to copy) | Fold such a block into one `Rich` instead of `flow`; keep the layout by key, `memo` stamp and width |
| Selection | A mark "selectable" on `Feed`, and a copy text per `Article` ("author, time") | From and to as (article key, block, byte), marks, Cmd+C. The browser does this alone |
| List | `Feed` as count, `key(i)`, `stamp(i)`, `draw(i)` instead of a finished list of children; events `NearTop` and `AtBottom`; effects `ScrollTo(key)` and `StickBottom` | `VList`, heights by (key, stamp, width), the anchor |
| Video | Keep `href: "stream:…"`; `w` and `h` as the picture's shape, and contain or cover | Stream name to `ExternalSlot`; show the node only after its first frame |
| Input | `Context` with the pointer's place; effects "focus node" and "insert text at the caret of node" for the emoji picker | `Area` becomes our composer; caret, undo and input method stay there |

The list is the only change to how views are written: `ui-web` builds all children first and native
must not, or 10,000 messages are laid out at once.

## 5 Costs

| What | Value | How |
|---|---|---|
| First release build, clean copy | 14.5 s wall, 35 s CPU | `time blood build --release`, load 20 |
| Release build after an edit | 2.4 s | one number changed in `draw.blood` |
| Dev build after an edit | 1.9 s | same |
| `blood check` after an edit | 2.5 s | same |
| `blood test` first / after an edit | 5.6 s / 1.7 s | 16 tests |
| Patched workspace, release | 11.7 s; 60 s in an earlier first build at load 40 | `time blood build` in `ws` |
| Linux build in the container | 12–16 s first, 2–8 s after an edit | 4 cores |
| Windows build in the container | 14 s first, 7 s after an edit | 4 cores |
| Program size | macOS 3.2 MB (dev 6.7), Linux 2.6 MB, Windows 6.3 MB | `ls -l`; without wgpu-native, fonts and emoji |
| Our code | 2,517 lines of Blood with tests and checks, 435 lines of C and Objective-C | `wc -l` |
| Patches | 57, 6 and 11 changed lines | `patches/` |
| 40 emoji pictures | 188 KB | 136x128 PNG |

Keeping our own copy of `pkg/ui` costs a rebase per Blood release. The three
patches moved from 0.0.19 to 0.0.20 within this task.

## 6 Traps

**Input**
- The space bar arrives as `KeyIn.Space`, never as text, even in a text field. Handle `.Space` and `.Char`.
- `describe` speaks for the node declared last, so call it before the first child.
- An id is the path of keys. `v.shared(tag)` is for morphing and is not an id.

**Pictures and video**
- An external slot with nothing bound makes the window draw without pause (57–90 % CPU, 0.0.19). Show the node after the first frame.
- Nothing is made smaller for you: no mipmaps. Scale pictures down before uploading.
- On Linux a released texture goes away only with the next drawn frame: 3.4 GB instead of 395 MB after 100 4K pictures. Call `invalidate` after releasing.

**Windows and loop**
- `r.next` sleeps until something happens. Timers and other threads must wake it.
- The first `on_change` can come before the window handle is known; do not measure text then.
- Button background is dark by default. Set `bg` to `ui.Color.clear()` and `pad` to zero.

**Linux**
- Debian 13: `/usr/include/asm` links leave the folder and Blood refuses them. Copy them as files (`linux/Dockerfile`).
- Ship fonts by file path. There is one fallback font, and it does not join Arabic letters.
- `tar` on a Mac adds `._name` files, which then look like pictures. Set `COPYFILE_DISABLE=1`.

**Windows**
- Default builds need a CPU with AVX2. `BLOOD_CPU=generic` drops that.
- `file` calls the mingw build a console program, so it probably opens a black window too (guess). Link it with the windows subsystem.

**Blood**
- `blood check` can pass while `blood build` refuses deeply nested closures. Build before you say it works.
- A closure two levels deep cannot hold a `view`. Move the inner part into a named function, as `draw.blood` does.
- `aliased_call_arguments`: take the value out with `std.mem.replace`, change it, put it back.
- `str` lends itself to `[u8]`, but `Vec<T>` to a generic `[T]` needs `.view_of()` (0.0.20).
- Test functions share the namespace with the program: names must differ.
- `batches`, `test_deps` and `test_caps` in a copied `package.blood` break the workspace. The script strips them.
- After making the workspace, run `blood pkg lock`.
- The target's name is `.MacOs`.
