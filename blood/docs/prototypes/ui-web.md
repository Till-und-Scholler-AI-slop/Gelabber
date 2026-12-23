# ui-web: how to build the web client in Blood

Blood 0.0.19, macOS arm64, Chromium 160 (Playwright 1.66). Every number below was measured here on
2026-12-23 unless it says "read" (seen in the source) or "guess".

- **A** is `pkg/ui` drawn through `ui.web` on a canvas.
- **B** is Blood compiled to Wasm with its own small DOM back end.

Both run the same `chat.draw` function over the same state with 5,000 messages.

## 1 Verdict

**Go with B for the web, no-go for A.** The shared variant works: one Blood view function
(`app/chat/view.blood`) draws the browser DOM, a native macOS window and the canvas page, so state,
update logic, texts, Markdown and the views can all be shared.
Only layout and styling are written twice (80 lines of CSS against 429 lines of `native`), and the
desktop needs hand-made text layout that the browser gives for free.

Screenshots, all from the same view function:
`test/out/B-wide.png` (DOM), `test/out/n-chat.png` (native window, drawn off screen),
`test/out/A-wide.png` (canvas), `test/out/phones.png` (phone: A, A after a swipe, A after the wheel,
B before the back-arrow fix, native), `test/out/pair.png` (A with WebGPU next to B).

## 2 What works

### The comparison (`node compare.mjs`, `node slow.mjs`, `node touch.mjs`)

| Question | A canvas | B DOM |
|---|---|---|
| Text quality | squeezed code, gaps inside a line, early wraps | the browser's own |
| Select over several messages, Cmd+C | 0 characters, clipboard untouched | 496 characters, clipboard filled |
| Find in page (`window.find`) | not found | found, also in rows far outside the window |
| Links (`a[href]`) | 0 | 768, native menu, new tab with Cmd+click |
| Screen reader tree on the chat | 20 buttons, 1 text box, **no message text** | articles, headings, lists, times, links, text |
| Sign-in fields | both `type=text`, `autocomplete=off`, no form | `username` and `current-password` in a form |
| Finger scrolling | **does nothing** | native |
| User's font size at 200 % | ignored | layout follows (`test/out/font.png`) |
| Browser zoom at 200 % | follows | follows |
| Pictures in messages | not drawn (read: `render.js` has no image code) | `<img loading=lazy>` |
| Input method, one line | works | works |
| Input method, several lines | not possible (read: `host.js` skips multi-line editors) | works |
| Wasm, raw / gzip | 1,459 KB / 514 KB | 738 KB / 248 KB |
| JavaScript, gzip | 42 KB with shader | 4.7 KB (`dom.js`) |

### The browser plumbing (B)

`cd test && node plumbing.mjs` ends with `all passed` (31 checks). It drives the page like a user:

- fetch, a refused sign-in, no network
- WebSocket send and receive, a timer, localStorage
- clipboard write, image paste, file picker, drag and drop
- notification, push through the service worker, offline start
- popover and dialog, with Escape and a click outside reported back to Blood
- Return inside an input-method composition does not send, and a message that arrives meanwhile does
  not disturb it; a selection survives a new message
- `<video>` plays a MediaStream at 31 frames a second (a canvas stream stood in for WebRTC)

`node others.mjs` walks sign-in, sending, menu and dialog in Firefox 162 and WebKit 27.2: both `ok`.

### Tests without a browser

`blood test view chat native` gives `picked=14 executed=14 passed=14`. They cover sign-in, sending,
delete, "a keystroke in a list of 5,000 messages patches one value", "Markdown never becomes HTML",
"everything you can press or fill in has a name", the JSON boundary, and the same view in a headless
`ui.Scene` ("pressing a channel in the window reaches the shared state").

### Blood and JavaScript

- **Exports only (used in B).** The module has 0 imports. JavaScript calls `app_event` or
  `app_host`, then reads patch bytes and a JSON list of effects. Blood never waits for the browser.
- **Imports (`hello/`).** `extern service` with `--allow-undefined` calls JavaScript directly:
  `node run.mjs hello.wasm` prints `LOG hi Zoë 🎉, call 1`. Good for a clock or a log, not needed otherwise.

## 3 What does not work

| Gap | Smallest reproduction | Way around |
|---|---|---|
| `ui.web` measures with fixed letter widths (`OutlineText` is hardcoded in `Surface.step_with`, read) | `test/out/A-phone.png`, the code line | none without changing `pkg/ui` |
| `ui.web` does not scroll by touch | `node touch.mjs`, `out/A-touch.png` still shows the last row | none without changing `host.js` |
| `ui.web` never places `View.surface` slots (read: `host.js` only hashes them) | – | read `frame.surfaces` in own JavaScript and place `<video>`; not tried |
| `pkg/ui` has no password field, italic face or strikethrough slot, one style per text node (read) | – | own word layout: `native/lower.blood`, `flow` |
| A generic struct that holds itself checks but does not link | `repro/rec`: `blood test` says `unsupported link: generic_in_concrete` | plain `Node`; messages in a list, named by number |
| Service worker in Blood | – | 17 lines of JavaScript (`site/sw.js`) |
| Large mounted lists make modal dialogs slow | `node mounted.mjs`: 118 ms in WebKit with 5,000 messages, 24 ms with 1,000 | keep about 500 messages mounted |

Seen in the native window and not chased: emoji are grey in the off-screen shot, the placeholder sits
at the top of a field, quotes have no bar, and the unread badge is plain text ("games4"). The last two
are missing lines in my `native` code. `native` draws grey boxes for pictures and has no attach button.

Not tested: a real phone, a real screen reader, a real password manager, real WebRTC, push from a push
service (the test delivers it through DevTools), Linux and Windows windows. The live window
(`dist/desk` without arguments) was built but not opened, because the Mac is in use.

## 4 How to do it

### Build from a clean copy

Tests, all three builds, `npm ci`, `plumbing.mjs` and `hello` ran in a fresh copy without `.blood`,
`dist` and `node_modules`. The other scripts ran only in this directory.

```sh
export BLOOD_JOBS=4 BLOOD_WASM_LD=/opt/homebrew/opt/lld@22/bin/wasm-ld PATH=$HOME/.blood/bin:$PATH
mkdir -p dist test/out && cd app
blood test view chat native
blood build web    --target wasm32-unknown-unknown --emit cdylib -o ../dist/app.wasm
blood build uiweb  --target wasm32-unknown-unknown --emit cdylib -o ../dist/surface.wasm   # variant A
cp ../dist/surface.wasm ../site/canvas/
blood build desk.main -o ../dist/desk && ../dist/desk shot chat ../test/out/n-chat.png     # login|chat|dialog[-phone]
cd ../test && PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 npm ci
cd .. && bun serve.ts 24310 &      # then: cd test && node plumbing.mjs
```

`others.mjs` and `mounted.mjs` start the cached WebKit build 2388 by its path.

### Packages

| Package | Lines | Holds |
|---|---|---|
| `view` | 484 | node vocabulary, builder with `memo`, differ, headless queries |
| `chat` | 530 | state, `update`, effects, texts, Markdown, views; `caps: []`, no platform calls |
| `web` + `site` | 102 Blood, 280 JS, 80 CSS | exports, DOM patches, effects, styling |
| `native` | 429 | the same tree as `pkg/ui` calls, list window, word layout |
| `desk` | 54 | the macOS window |

For the real app, put the protocol client next to `chat`: it only needs `HostMsg` in and `Fx` out.

### Manifest of the web shell

```
Package {
    name: "web"
    deps: [
        Dep { name: "view", source: .Path { path: "../view" } }
        Dep { name: "chat", source: .Path { path: "../chat" } }
    ]
    caps: []
    ffi: Ffi { symbols: ["app_*"] }
}
```

The desktop needs `Dep { name: "ui", source: .Blood, allow_ffi: true, allow_callbacks: ["blood_ui_live_relayout_cb"] }`.

### A shared view

```
fn composer(s: State, mut b: view.Build<Msg>) {
    let send = b.on(.Submit, .Send)
    b.node(view.Node { kind: .Form, look: COMPOSER, label: SEND, on: [send] }) { mut b =>
        let files = b.on(.Files, .Attach(""))
        b.leaf(view.Node { kind: .FilePick, label: ATTACH, on: [files] })
        let draft = b.on(.Input, .Draft(""))
        let pasted = b.on(.Files, .Attach(""))
        b.leaf(view.Node { kind: .Area, label: MESSAGES, text: s.draft.clone(), on: [draft, pasted] })
        submit(mut b, SEND)
    }
}
```

Rules that made it work in both back ends:

- A node says what it **is** (`Form`, `Article`, `Popover`), never how it is laid out. `look` is a
  number that CSS maps to a class and `native/look.blood` to a `ui.Style`.
- Messages are plain data. `Typed.with_text` puts the typed text in, so no view holds a closure.
- Each back end keeps what it is good at. The web mounts rows in pages of 50 with
  `content-visibility: auto`; the desktop draws only the rows in sight (`ui.VList`).

### Events in, patches and effects out

```
@export("app_event")
pub fn event(h: u64, id: u32, event: u32, text: [u8]) -> u32 {
    let .Some(a) = std.hot.try_box_take<App>(h) else { return 0 }
    let n: u32 = 0
    if event < 6 {
        let t = std.text.from_utf8_lossy(text)
        if a.screen.message(id, EVENTS[event.to_u64()], t) is .Some(m) {
            chat.update(mut a.s, move m, mut a.fx)
            n = a.paint()
        }
    }
    std.hot.box_put<App>(h, move a)
    n
}
```

```js
const { instance } = await WebAssembly.instantiateStreaming(fetch(wasmUrl), {})
x.__wasm_call_ctors?.()
const app = x.app_open(rows)                           // a BigInt handle
const p = x.blood_alloc(size, 16) >>> 0                // memory for strings; make a new view after every call
effects.Call = async ({ call, method, path, body }) => { …; tell({ Answer: { call, status, body } }) }
```

`@derive(std.Json)` gives this JSON: `"SocketOpen"`, `{"Timer":{"0":4}}`, `{"Answer":{"call":1,"status":200,"body":""}}`.

**Live video:** the page keeps the `MediaStream` in a map and tells Blood only its name. The view
draws `Node { kind: .Video, href: "stream:screen" }`, and `dom.js` sets `srcObject`. Frames never enter Wasm.

### Tests

1. Most tests: `blood test`. Build a state, call `draw`, find a node by its accessible name, send its
   event, read words, patch size and effects (`chat/app_tests.blood`).
2. The same view in a headless window: `native/desk_tests.blood` with `ui.Scene`, `ui.FakeShell`
   and `ui.OutlineText`, controls found by `scene.a11y.speak(id)`.
3. Few tests in a browser: only what `dom.js` does (`test/plumbing.mjs`). Run them in WebKit and Firefox too.
4. `desk shot` writes a PNG of the native window without showing it.

## 5 Costs

The Mac had a load average of 17 to 48 during the runs, so treat times as upper bounds.

**Compile** (`/usr/bin/time -p`, clean copy, `BLOOD_JOBS=4`, one run each):

| Step | Cold | After a one-line change in a view |
|---|---|---|
| `blood test` | 16.7 s (three packages) | 0.7 s (`chat`) |
| Web release Wasm | 4.8 s | 5.0 s |
| Web `--dev` Wasm | – | 0.3 to 2.7 s |
| macOS app | 39.6 s | 8.2 s |

**Size:** B 738 KB raw, 248 KB gzip; with `--opt z` 642 KB and 227 KB. `--dev` 1,262 KB raw. A 1,459 KB
and 514 KB. macOS app 2.3 MB.

**Speed** (Chromium; "slow phone" is 390x844 with touch and CPU throttling of 6, medians of three runs):

| | A | B |
|---|---|---|
| Page ready, normal / slow phone | 52 / 362 ms | 20 / 175 ms |
| First chat screen with 5,000 messages, normal / slow | 60 / 436 ms | 77 / 672 ms |
| Key to next frame, slow phone, p50 / p95 | 33.7 / 40.5 ms | 11.2 / 23.4 ms |
| Scroll frames, slow phone, p50 / p95 / max | 33.3 / 33.4 / 50 ms (wheel) | 16.7 / 16.8 / 50 ms (touch) |
| Scroll frames, normal, p50 / p95 | 16.7 / 16.7 ms | 16.7 / 16.7 ms |

- A mounts only the rows in sight, B all 5,000, and still A wins only the first screen.
- A ran on its Canvas 2D fallback, because the headless shell has no WebGPU. Full Chromium has it
  (`node gpu.mjs`), but the frame times there were not measured.
- B's first mount is 28 ms in Blood and 32 ms in the DOM for 121,406 patch operations and 1.37 MB.
- One keystroke with 5,000 messages costs 0.1 ms and one patch operation.

**One step by mounted messages** (`node mounted.mjs`, medians of 9, script plus layout, ms):

| | first mount | new message | open a dialog |
|---|---|---|---|
| Chromium 200 / 1,000 / 5,000 | 22 / 24 / 63 | 0.5 / 0.5 / 0.6 | 1 / 1 / 2 |
| Firefox 200 / 1,000 / 5,000 | 9 / 28 / 112 | 1 / 1 / 1 | 3 / 10 / 34 |
| WebKit 200 / 1,000 / 5,000 | 22 / 51 / 207 | 1 / 1 / 2 | 6 / 24 / 118 |

**Memory** (`node memory.mjs`): Wasm memory is 1.7 MB with 50 messages, 5.6 MB with 500 and 43.8 MB
with 5,000. The page's process takes 145, 176 and 229 MB. Wasm memory did not grow by more than 0.1 MB
over 20,000 keystrokes. The process did grow (145 to 234 MB with 50 messages); the cause was not looked for.
In the larger comparison run the process took 351 MB for B and 521 MB for A.

## 6 Traps

- Set `BLOOD_WASM_LD`, or the Wasm link has no linker. Build with `--emit cdylib`.
- `blood lint` without names lints the dependencies too. Name your packages.
- Every workspace member needs a `package.blood`, or all commands stop.
- `ui` needs `allow_callbacks: ["blood_ui_live_relayout_cb"]` before `blood pkg lock` works.
- Generic functions over `Build<Msg>` need `<Msg: std.Storable>`; without it: `view_escapes`.
- A `fn` pointer in a struct field makes the struct not storable, so `std.mem.take` is refused.
- `pkg/md` closes the last item and its list with one `EndList { count }`; `EndItem` comes only between items.
- `memory.buffer` is a new object after memory grows. Make the `Uint8Array` after each call, not before.
- On macOS the `contextmenu` event comes while the button is down. Firefox and WebKit then close a
  popover on release, Chromium does not. Open it after `pointerup`.
- Return with `isComposing` or `keyCode` 229 belongs to the input method.
- Write a field's value only if it differs from the page's, or the caret jumps.
- `ui.web` adds a `<style>` element. A strict CSP breaks it, and the canvas then grows without end. B runs
  with `script-src 'self' 'wasm-unsafe-eval'` and no inline styles.
- The headless shell denies notifications. Use `channel: 'chromium'` for notification and push tests.
- Rows skipped by `content-visibility: auto` are missing from Chromium's accessibility tree until they
  come near the window (`node ax.mjs`: 50 articles, 5,000 without it). Check this with a real screen reader.
- `u32` results and pointers reach JavaScript as signed numbers: use `>>> 0`. A `u64` handle is a BigInt.
