// The browser's side of the client: loads the Wasm module, turns its patches into elements, its
// effects into requests, and what a person does into events. It knows the vocabulary of
// `view/node.blood` and nothing about the app. What fingers and pointers do beyond a click is in `hands.js`.
import { hands } from './hands.js'
import { sounds } from './sound.js'
import { canvases } from './canvas.js'
import { passkey } from './passkey.js'
import { scan, scans } from './scan.js'
import * as past from './steps.js'
import { dropShare, takeShare, told as toldBy } from './share.js'

import { apart, windows } from './apart.js'
import { calls } from './call.js'
import { media } from './media.js'
import { notices } from './notices.js'
import { touches, watches } from './touch.js'

// By `Kind.code`.
const TAGS = [
  '', '', 'div', 'div', 'nav', 'main', 'aside', 'section',
  'div', 'article', 'h2', 'ul', 'li', 'p', 'pre', 'blockquote',
  'strong', 'em', 's', 'code', 'a', 'button', 'button', 'img', 'time',
  'svg', 'button', 'img', 'video', 'form', 'input', 'textarea', 'label',
  'dialog', 'dialog', 'div', 'div',
  'button', 'button', 'div', 'button', 'div', 'button', 'input', 'div', 'div', 'dialog', 'div', 'u', 'span',
  'div', 'svg', 'div', 'div', 'iframe', 'div',
]
const FEED = 8, ITEM = 12, LINK = 20, MENTION = 21, SPOILER = 22, EMOJI = 23, TIME = 24, ICON = 25, BUTTON = 26, IMAGE = 27,
  VIDEO = 28, FORM = 29, FIELD = 30, AREA = 31, PICK = 32, DIALOG = 33, MENU = 34, STATUS = 35, ALERT = 36,
  SWITCH = 37, CHECK = 38, GROUP = 39, RADIO = 40, TABS = 41, TAB = 42, SLIDER = 43, PROGRESS = 44, GRIP = 45, POPOVER = 46, STREAM = 47, SPAN = 49,
  CANVAS = 50, INK = 51, CUTTER = 53, FRAME = 54, ART = 55
const ROLES = { [FEED]: 'feed', [MENU]: 'menu', [STATUS]: 'status', [ALERT]: 'alert', [SWITCH]: 'switch', [CHECK]: 'checkbox', [GROUP]: 'group',
  [RADIO]: 'radio', [TABS]: 'tablist', [TAB]: 'tab', [PROGRESS]: 'progressbar', [GRIP]: 'separator', [CUTTER]: 'application' }
// By the place in `EVENTS`.
const PRESS = 0, INPUT = 1, SUBMIT = 2, CONTEXT = 3, FILES = 4, DISMISS = 5, OLDER = 6, NEWER = 7, CANCEL = 8, SETTLE = 9,
  NUDGE = 11, TWICE = 15, HOLD = 16, WALK = 18, TAKE = 19, KEY = 20, CARET = 21, STAY = 23, AGAIN = 24, ZOOM = 25, PAN = 26, CORNER = 27, SWIPE_LEFT = 12, SWIPE_RIGHT = 13
// The least height in which what a button opens can still be used.
const LEAST = 200
const DISABLED = 1, SELECTED = 2, EXPANDED = 4, SECRET = 8, AUTOFOCUS = 16, SENDS = 32, INVALID = 64, BUSY = 128,
  SHOWN = 256, STICKY = 512, QUIET = 1024, CHECKED = 2048, MIXED = 4096, ASIDE = 8192, FIXED = 16384, FOREIGN = 32768, BREAKS = 65536, ENDLESS = 131072, SHUT = 262144

// The answer to an input that the client cannot read: `UNKNOWN` in web.blood.
const UNKNOWN = 0xffffffff
const SVG = 'http://www.w3.org/2000/svg'
const FOCUSABLE = 'button:not(:disabled),a[href],input:not(:disabled),textarea:not(:disabled),[tabindex]'
const PRESSED = [BUTTON, MENTION, SPOILER, SWITCH, CHECK, RADIO, TAB]
const LAYERS = 'dialog'
const PARTS = 'main,nav,aside,dialog'
/** Whether a control takes no presses. One with a reason in its tooltip still takes the focus. */
export const off = el => el.disabled || el.getAttribute('aria-disabled') === 'true'
const text = new TextDecoder(), bytes = new TextEncoder()

/** The emoji of a list, set apart by spaces, that the fonts here have no picture for. None that is known without
 * a canvas or a font for emoji. The browser remembers the answer if it `keeps` anything, because measuring takes a while. */
async function undrawn(list, keeps) {
  const key = `${list.length} ${navigator.userAgent}`
  try { const [k, v] = JSON.parse(localStorage.getItem('undrawn')); if (k === key) return v } catch {}
  const size = 24, c = Object.assign(document.createElement('canvas'), { width: size * 2, height: size }).getContext('2d', { willReadFrequently: true })
  if (!c) return null
  c.font = `${size - 4}px sans-serif`; c.textBaseline = 'top'
  const pixels = (s, fill) => { c.clearRect(0, 0, size * 2, size); c.fillStyle = fill; c.fillText(s, 0, 0); return c.getImageData(0, 0, size, size).data }
  const single = c.measureText('\u{1F600}').width
  // A picture keeps its colours whatever the ink. A joined one that the font lacks falls apart and gets wide.
  const draws = s => {
    if (c.measureText(s).width >= single * 1.5) return false
    const a = pixels(s, '#f00'), b = pixels(s, '#00f')
    return a.some(v => v) && a.every((v, i) => v === b[i])
  }
  if (!draws('\u{1F600}')) return null
  const none = []
  let since = performance.now()
  for (const s of list.split(' ')) {
    if (!draws(s)) none.push(s)
    if (performance.now() - since > 8) { await new Promise(r => setTimeout(r)); since = performance.now() }
  }
  if (keeps) try { localStorage.setItem('undrawn', JSON.stringify([key, none.join(' ')])) } catch {}
  return none.join(' ')
}

/** Starts the client in `root`. `carry` replaces effects by name, for tests and pictures. */
export async function start(root, wasm, { carry = {}, begin = {}, again = null, machine } = {}) {
  const module = await WebAssembly.compileStreaming(fetch(wasm))
  const awake = async () => {
    const { exports } = await WebAssembly.instantiate(module, {})
    exports.__wasm_call_ctors?.()
    return exports
  }
  let x = await awake(), handle = 0, born = 0

  // ---- memory ------------------------------------------------------------------------------
  // One block for what crosses the boundary. It grows and is never given back.
  let pad = 0, room = 0
  const block = n => {
    if (n > room) {
      if (pad) x.blood_free(pad, room)
      room = Math.max(n, room * 2, 65536)
      pad = x.blood_alloc(room, 16) >>> 0
      if (!pad) throw Error('out of memory')
    }
    return pad
  }
  const put = s => {
    const p = block(s.length * 3 + 1)
    return [p, bytes.encodeInto(s, new Uint8Array(x.memory.buffer, p, room)).written]
  }
  const take = read => {
    const n = read(0, 0) >>> 0, p = block(n)
    return new Uint8Array(x.memory.buffer, p, read(p, n) >>> 0)
  }

  // ---- patches -----------------------------------------------------------------------------
  const nodes = [null, root]
  root._id = 1
  let opener = null // what was used last, so that a menu knows where to stand
  let stood = null // where that was then
  let point = null // where the pointer asked for a menu
  let pressed = false // whether the opener is a button that also closes its menu

  function create(kind, id) {
    if (kind === ICON || kind === INK) {
      const el = document.createElementNS(SVG, 'svg')
      el.append(document.createElementNS(SVG, kind === ICON ? 'use' : 'polyline'))
      if (kind === INK) el.dataset.ink = ''
      el.setAttribute('aria-hidden', 'true')
      return Object.assign(el, { _id: id, _kind: kind })
    }
    const el = Object.assign(document.createElement(TAGS[kind]), { _id: id, _kind: kind, _on: 0 })
    if (ROLES[kind]) el.role = ROLES[kind]
    if (kind === GROUP) el.dataset.group = ''
    if (PRESSED.includes(kind)) el.type = 'button'
    switch (kind) {
      case FEED:
        el.tabIndex = 0
        el.addEventListener('scroll', () => scrolled(el), { passive: true })
        rows.observe(el)
        break
      case 9: el.tabIndex = -1; break
      case LINK: el.rel = 'noopener noreferrer'; break
      case IMAGE: el.decoding = 'async'; break
      case VIDEO: el.playsInline = true; el.autoplay = el.muted = true; break
      case FORM: el.noValidate = true; break
      case AREA: el.rows = 1; break
      case PICK: {
        const input = el._input = document.createElement('input')
        input.type = 'file'; input.multiple = true
        el.append(input)
        break
      }
      case MENU: case POPOVER: el.popover = 'manual'; el.tabIndex = -1; el.dataset.over = ''; break
      case SLIDER: el.type = 'range'; break
      // Off has to be said too, and only what is not off comes as a flag.
      case SWITCH: case CHECK: case RADIO: el.setAttribute('aria-checked', 'false'); break
      case PROGRESS: el.append(el._bar = document.createElement('i')); break
      case CANVAS: el.role = 'group'; canvas(el); break
      // The site has to learn where it is shown, or it plays nothing. It learns no more than our address.
      case FRAME: el.allow = 'autoplay; encrypted-media; picture-in-picture; fullscreen'; el.referrerPolicy = 'strict-origin-when-cross-origin'; break
      case CUTTER: el.tabIndex = 0; el.append(el._img = new Image()); el._img.alt = ''; el._img.draggable = false; break
      case GRIP: el.tabIndex = 0; el.setAttribute('aria-orientation', 'vertical'); break
    }
    return el
  }

  // Addresses under `/api/` are files, everything else that starts with `/` is a place in the app.
  const ours = href => href.startsWith('/') && !href.startsWith('/api/')
  const attr = (el, name, on, value = 'true') => { on ? el.setAttribute(name, value) : el.removeAttribute(name) }
  /** What a finger may do on `el` besides pressing. One that holds it down may wander: that neither scrolls nor marks words. */
  const touched = el => {
    const holds = el._on >> HOLD & 1
    el.style.touchAction = holds ? 'none' : el._on >> SWIPE_LEFT & 3 ? 'pan-y pinch-zoom' : ''
    el.style.webkitUserSelect = holds ? 'none' : ''
  }

  function flags(el, f, fresh) {
    const target = el._input ?? el
    el._flags = f
    if ('disabled' in target) disable(el, target)
    attr(el, 'aria-hidden', f & QUIET || el._kind === ICON)
    // A second way to the same place: the pointer can take it, and the keyboard has the first.
    if (el._kind === LINK && f & QUIET) el.tabIndex = -1
    attr(el, 'aria-busy', f & BUSY)
    switch (el._kind) {
      case BUTTON:
        attr(el, 'aria-current', f & SELECTED)
        attr(el, 'aria-expanded', f & (EXPANDED | SHUT), String(!(f & SHUT)))
        el.type = f & SENDS ? 'submit' : 'button'
        break
      case SPOILER: attr(el, 'data-shown', f & SHOWN); break
      case FIELD: el._secret = !!(f & SECRET); type(el); break
      case FEED: if (f & STICKY && fresh) el._stay = true; break
      case SWITCH: case CHECK: case RADIO: el.setAttribute('aria-checked', f & MIXED ? 'mixed' : String(!!(f & CHECKED))); break
      case TAB: el.setAttribute('aria-selected', String(!!(f & CHECKED))); break
    }
    if (el._kind === FIELD || el._kind === AREA) {
      if (f & INVALID && !fresh && !el.hasAttribute('aria-invalid')) blamed.push(el)
      attr(el, 'aria-invalid', f & INVALID)
      el.readOnly = !!(f & FIXED)
    }
    // What has to be typed comes before the button that does nothing.
    if (f & AUTOFOCUS && fresh && !(wanted?.matches('input,textarea') && el.matches('button'))) wanted = el
  }
  function disable(el, target = el._input ?? el) {
    const no = !!(el._flags & DISABLED), why = no && el._tip?.[0]
    target.disabled = no && !why
    attr(target, 'aria-disabled', why)
  }
  // What a phone keyboard and the browser should know about a field.
  function type(el) {
    const kind = el._typing
    el.type = el._secret ? 'password' : kind === 'date' || kind === 'time' ? kind : 'text'
    if (kind === 'number' || kind === 'code') el.inputMode = 'numeric'
    if (kind === 'url') el.inputMode = 'url'
    if (kind === 'code') el.autocomplete = 'one-time-code'
    if (kind === 'search') { el.role = 'searchbox'; el.enterKeyHint = 'search'; hinted(el) }
  }
  // In a box without a label the hint stands where the text will be; elsewhere it explains.
  function hinted(el) { if (el._kind === AREA || el._typing === 'search') el.placeholder = el._hint ?? ''; else attr(el, 'aria-description', el._hint, el._hint) }

  // Everything of `More`, anew each time.
  function more(el, u8, i32, u32, str) {
    const tip = el._tip, had = el._typing
    let inks
    if (el._tinted) el.style.background = el.style.color = ''
    el._tip = el._drag = el._takes = el._range = el._typing = el._tinted = el._zoom = undefined
    delete el.dataset.calls
    for (let n = u8(); n; n--) switch (u8()) {
      case 0: el._tip = [str(), str()]; break
      case 1: ranged(el, [i32(), i32(), i32(), i32(), i32()]); break
      case 2: el._drag = str(); break
      case 3: el._takes = [str().split(' '), !!u8()]; break
      case 4: break
      case 5: el._typing = str(); break
      case 6: {
        const [fill, ink, to, angle] = [u32(), u32(), u32(), u32()], hex = n => `#${n.toString(16).padStart(6, '0')}`
        // A drawing has its own rules for what to do with them.
        if (el._kind === ART) { el.style.setProperty('--art-a', hex(fill)); if (to !== 0xffffffff) el.style.setProperty('--art-b', hex(to)); break }
        el._tinted = true
        if (fill !== 0xffffffff) el.style.background = to === 0xffffffff ? hex(fill) : `linear-gradient(${angle}deg, ${hex(fill)}, ${hex(to)})`
        if (ink !== 0xffffffff) el.style.color = hex(ink)
        break
      }
      case 7: el._caret = [i32(), i32()]; break
      case 14: el._zoom = [i32(), i32(), i32()]; break
      case 8: inks = Array.from({ length: i32() }, () => [i32(), i32()]); break
      case 9: wave(el, str()); break
      case 10: sound.film(el, i32(), !!u8()); break
      case 11: el.style.transform = `translate(${i32()}px, ${i32()}px) scale(${i32() / 1000})`; break
      case 12: {
        el.style.translate = `${i32()}px ${i32()}px`
        const name = str()
        attr(el, 'data-spot', name, name)
        el.dataset.stands = ''
        break
      }
      case 13: under(el, [i32(), i32(), i32(), i32(), i32()]); break
      case 17: el.role = 'article'; el.ariaPosInSet = String(u32()); el.ariaSetSize = String(u32()); break
      case 15: el.dataset.calls = u32(); break
      // The arrow keys reach the row itself, so this is no stop of its own.
      case 16: el._edge = [!!u8(), u32()]; el.dataset.edge = ''; el.tabIndex = -1; break
    }
    if (tip || el._tip) {
      attr(el, 'aria-description', el._tip?.[0], el._tip?.[0].replaceAll('\n', '. '))
      attr(el, 'aria-keyshortcuts', el._tip?.[1], el._tip?.[1])
      if ('disabled' in el) disable(el)
    }
    if (had !== el._typing) type(el)
    attr(el, 'data-drag', el._drag)
    if (el._kind === STREAM) zoomed(el)
    if (el._kind === AREA) colour(el, inks)
  }

  // The enlarged picture stands so that the middle of the visible part is the middle of the box.
  function zoomed(el) {
    const [percent, x, y] = el._zoom ?? [100, 5000, 5000]
    attr(el, 'data-zoom', percent > 100, String(percent))
    for (const [name, v] of [['--zoom', percent / 100], ['--zoom-x', `${(5000 - x) * percent / 10000}%`], ['--zoom-y', `${(5000 - y) * percent / 10000}%`]]) percent > 100 ? el.style.setProperty(name, v) : el.style.removeProperty(name)
  }

  // A text area draws all its text alike, so a copy of the text in colour lies on it: behind it, a field
  // with a background would cover the copy. Nothing in the copy may be wider than in the field, or the
  // cursor would stand beside its letter.
  const INKS = ['strong', 'em', 'under', 'strike', 'spoiler', 'code', 'mark', 'unit']
  function colour(el, inks) {
    if (!inks) { el._copy?.remove(); el._copy = undefined; attr(el, 'data-inked', false); return }
    el._copy ??= Object.assign(document.createElement('div'), { className: 'inks', ariaHidden: 'true' })
    el._inks = inks
    puts.add(el)
  }
  function repaint(el) {
    if (!el._copy) return
    let at = 0
    el._copy.replaceChildren(...el._inks.map(([count, look]) => {
      const piece = document.createElement('span')
      piece.textContent = el.value.slice(at, at += count)
      piece.className = INKS.filter((_, i) => look >> i & 1).map(x => `ink-${x}`).join(' ')
      return piece
    }), '\u200b')
    if (el.nextSibling !== el._copy) el.after(el._copy)
    attr(el, 'data-inked', true)
    follow(el)
  }
  function follow(el) {
    const s = el._copy.style
    s.left = `${el.offsetLeft}px`; s.top = `${el.offsetTop}px`; s.width = `${el.clientWidth}px`; s.height = `${el.clientHeight}px`
    s.padding = getComputedStyle(el).padding
    el._copy.scrollTop = el.scrollTop
  }
  root.addEventListener('scroll', e => { if (e.target._copy) follow(e.target) }, true)
  addEventListener('resize', () => { for (const el of root.querySelectorAll('[data-inked]')) follow(el) })
  function ranged(el, [least, most, value, step, leap]) {
    el._range = { least, most, value, step, leap }
    if (el._kind === SLIDER) {
      el.min = least; el.max = most; el.step = Math.abs(step)
      // The finger is ahead of the app while it moves.
      if (!el.matches(':active')) el.value = value
      return fill(el)
    }
    el.setAttribute('aria-valuemin', least); el.setAttribute('aria-valuemax', most); el.setAttribute('aria-valuenow', value)
    if (el._bar) el._bar.style.width = `${most > least ? 100 * Math.min(1, Math.max(0, (value - least) / (most - least))) : 0}%`
  }
  // The bars are a mask over the track, so that its two colours show how far the sound is.
  function wave(el, bars) {
    if (el._bars === bars) return
    el._bars = bars
    const high = [...bars].map((c, i) => { const h = 2 + parseInt(c, 16) * 2; return `M${i * 3 + 1} ${16 - h / 2}v${h}` })
    const svg = `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 ${bars.length * 3} 32' preserveAspectRatio='none'><path stroke='black' stroke-width='2' d='${high.join('')}'/></svg>`
    el.dataset.wave = ''
    el.style.setProperty('--wave', `url("data:image/svg+xml,${encodeURIComponent(svg)}")`)
  }
  // The part of a picture that starts at `x`, `y` and is `w` wide fills the frame.
  function under(el, [width, height, x, y, w]) {
    const by = el._w / w
    const rem = n => `${n * by / 16}rem`
    Object.assign(el._img.style, { width: rem(width), height: rem(height), transform: `translate(${rem(-x)}, ${rem(-y)})` })
  }
  const fill = el => el.style.setProperty('--at', `${100 * (el.value - el.min) / (el.max - el.min || 1)}%`)

  function label(el, s) {
    if (el._kind === IMAGE || el._kind === EMOJI) { el.alt = s; return }
    if (el._kind === TIME || el._kind === SPAN) { el.title = s; return }
    const target = el._input ?? el
    attr(target, 'aria-label', s, s)
  }

  const puts = new Set() // fields whose text or look this patch changed
  let wanted = null // takes the focus after this patch
  let blamed = [] // the fields that this patch calls wrong
  // Whether somebody pressed a button or Enter and did nothing since. Whoever types on keeps the focus.
  let sent = false
  root.addEventListener('click', e => { sent = !!e.target.closest('button') }, true)
  root.addEventListener('keydown', e => { sent = e.key === 'Enter' && !e.isComposing }, true)
  root.addEventListener('input', () => { sent = false }, true)
  function apply(patch) {
    const data = new DataView(patch.buffer, patch.byteOffset, patch.byteLength)
    const open = [], layers = []
    let at = 0
    const u32 = () => { const v = data.getUint32(at, true); at += 4; return v }
    const u8 = () => patch[at++], i32 = () => { const v = data.getInt32(at, true); at += 4; return v }
    const str = () => { const n = u32(), s = text.decode(patch.subarray(at, at + n)); at += n; return s }
    for (;;) {
      const op = patch[at++]
      if (op === 0) break
      const id = u32(), el = nodes[id]
      switch (op) {
        case 1: {
          const kind = patch[at++], look = str(), made = nodes[id] = create(kind, id)
          if (look) made.setAttribute('class', look)
          if (kind === DIALOG || kind === MENU || kind === POPOVER) layers.push(made)
          made._fresh = true
          open.push(made)
          break
        }
        case 2: { const made = nodes[id] = document.createTextNode(str()); made._id = id; open.at(-1)?.append(made); break }
        case 3: { const made = open.pop(); made._fresh = false; open.at(-1)?.append(made); break }
        case 4: { const up = nodes[u32()], before = u32(); up.insertBefore(el, before ? nodes[before] : null); break }
        case 5: forget(el); el.remove(); break
        case 6: {
          const s = str()
          if (el.nodeType === 3) el.nodeValue = s
          else if (el._kind === SLIDER || el._kind === PROGRESS) attr(el, 'aria-valuetext', s, s)
          else if (el._kind === INK) el.firstChild.setAttribute('points', s)
          else if (el._kind === ICON) el.firstChild.setAttribute('href', `#i-${s}`)
          // Writing the same value again would move the cursor and break input methods.
          else if (el.value !== s) { el.value = s; grow(el); puts.add(el); el._put = true }
          break
        }
        case 7: attr(el, 'class', 1, str()); break
        case 8: flags(el, u32(), el._fresh); break
        case 9: { const s = str(); if (el._kind === LINK) { attr(el, 'href', s, s); attr(el, 'target', !ours(s) && !s.startsWith('gelabber:'), '_blank') } else if (el._kind === STREAM) el.dataset.stream = s; else if (el._kind === ITEM) el.dataset.voice = s; else (el._img ?? el).src = s; break }
        case 10: label(el, str()); break
        case 11: el._hint = str(); hinted(el); break
        case 12: {
          const s = str()
          if (el._kind === PICK) { const [types, camera] = s.split(';'); attr(el._input, 'accept', types, types); attr(el._input, 'capture', camera, camera); break }
          el.autocomplete = el.name = s
          if (s === 'email') { el.inputMode = 'email'; el.autocomplete = 'username' }
          if (s === 'email' || s === 'nickname') { el.autocapitalize = 'none'; el.spellcheck = false }
          break
        }
        case 13: el._on = u32(); touched(el); attr(el, 'data-zooms', el._on >> ZOOM & 1); attr(el, 'data-corner', el._on >> CORNER & 1); break
        case 14: size(el, u32(), u32()); break
        case 15: more(el, u8, i32, u32, str); break
        default: throw Error(`unknown patch operation ${op}`)
      }
    }
    for (const el of puts) {
      if (!el.isConnected) continue
      if (el._put && el._caret && document.activeElement === el) el.setSelectionRange(...el._caret)
      el._put = false
      repaint(el)
    }
    puts.clear()
    for (const el of layers) if (el.isConnected) show(el)
    stops()
  }

  function size(el, w, h) {
    if (el._kind === INK) { el.style.strokeWidth = w; return }
    if (el._kind === ART) { el.style.setProperty('--art-w', `${w}px`); return }
    if (el._kind === FEED) { el._more = [w, h]; return }
    if (el._kind === IMAGE || el._kind === VIDEO || el._kind === ICON || el._kind === EMOJI) { attr(el, 'width', 1, w); attr(el, 'height', 1, h) }
    // A picture keeps its own size, everything else follows the size that the person chose, and without one its look.
    // Only what is as large as a picture can lack room, and then keeps its shape.
    const rem = n => n ? `${n / 16}rem` : ''
    el._w = w
    if (el._kind !== IMAGE && el._kind !== VIDEO) {
      const tight = !h || w < 96 || el._kind === CUTTER
      el.style.width = rem(w)
      el.style.minWidth = tight ? rem(w) : ''
      el.style.height = el.style.minHeight = tight ? rem(h) : ''
      el.style.aspectRatio = tight ? '' : `${w} / ${h}`
    }
  }

  function forget(el) {
    if (el._id) nodes[el._id] = undefined
    for (let kid = el.firstChild; kid; kid = kid.nextSibling) forget(kid)
  }

  // Browsers without `field-sizing` need help with the height of a text area.
  const grow = el => { if (el._kind === AREA && !CSS.supports('field-sizing', 'content')) { el.style.height = 'auto'; el.style.height = `${el.scrollHeight}px` } }

  // ---- tiles -------------------------------------------------------------------------------
  // The browser's half of `kit.tile_fit`: columns and width of boxes of 16 to 9 that fill `el` best.
  function fit(el) {
    const s = getComputedStyle(el), gap = parseFloat(s.columnGap) || 0, n = el.childElementCount
    const w = el.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight), h = el.clientHeight - parseFloat(s.paddingTop) - parseFloat(s.paddingBottom)
    // Without a height of its own: as many in a row as stay readable.
    const free = s.getPropertyValue('--by-width')
    let best = 0
    for (let cols = 1; cols <= Math.min(5, n); cols++) {
      const rows = Math.ceil(n / cols)
      const across = (w - (cols - 1) * gap) / cols
      if (free) { if (cols === 1 || across >= 160) best = across; continue }
      best = Math.max(best, Math.min((w - (cols - 1) * gap) / cols, (h - (rows - 1) * gap) / rows * 16 / 9))
    }
    el.style.setProperty('--tile', `${Math.floor(best * 100) / 100}px`)
  }
  const boxes = new ResizeObserver(all => { for (const { target } of all) if (isRound(target)) sit(target, false); else fit(target) })

  // The browser's half of `kit.seat_fit`: a table and the seats around it, clockwise from the top.
  const isRound = el => el.className.endsWith('-places')
  const INNER = [[3, -1, 2], [4, -1, 2], [5, -1, 2], [6, 0, 3], [5, 1, 2], [4, 1, 2], [3, 1, 2], [2, 1, 2], [1, 1, 2], [0, 0, 3], [1, -1, 2], [2, -1, 2]]
  const OUTER = [[3.5, -2, 2.5], [4.5, -2, 2.5], [5.5, -2, 2.5], [5.5, 2, 2.5], [4.5, 2, 2.5], [3.5, 2, 2.5], [2.5, 2, 2.5], [1.5, 2, 2.5], [0.5, 2, 2.5], [0.5, -2, 2.5], [1.5, -2, 2.5], [2.5, -2, 2.5]]
  function sit(el, glides) {
    const [table, ...seats] = el.children
    if (!table) return
    const point = parseFloat(getComputedStyle(document.documentElement).fontSize) / 16, gap = 8 * point
    const rows = seats.length > INNER.length ? 5 : 3, W = el.clientWidth, H = el.clientHeight
    const cell = (all, n) => Math.min(148 * point, Math.max(84 * point, (all - (n - 1) * gap) / n))
    const w = cell(W, 7), h = cell(H, rows), middle = (rows - 1) / 2, bow = h * 0.16
    const left = Math.max(0, (W - 7 * w - 6 * gap) / 2), top = Math.max(0, (H - rows * h - (rows - 1) * gap) / 2)
    const put = (kid, x, y, w, h) => {
      const was = kid._spot
      kid._spot = [x, y]
      for (const [name, v] of [['--x', x], ['--y', y], ['--w', w], ['--h', h]]) kid.style.setProperty(name, `${Math.round(v * 100) / 100}px`)
      if (glides && was && Math.hypot(was[0] - x, was[1] - y) > 1 && !document.documentElement.hasAttribute('data-still')) kid.animate([{ translate: `${was[0] - x}px ${was[1] - y}px` }, { translate: '0px' }], { duration: 240, easing: 'ease-out' })
    }
    put(table, left + w * 1.25 + gap, top + middle * (h + gap) + bow, w * 4.5 + 4 * gap, h - 2 * bow)
    seats.forEach((kid, i) => {
      const [column, row, reach] = INNER[i] ?? OUTER[i - INNER.length] ?? OUTER[0]
      put(kid, left + column * (w + gap), top + (middle + row) * (h + gap) - Math.sign(row) * bow * ((column - 3) / reach) ** 2, w, h)
    })
  }
  function tiles() {
    for (const el of root.querySelectorAll('[class$="-tiles"]')) {
      if (!el._fits) { el._fits = true; boxes.observe(el) }
      if (el._count !== el.childElementCount) { el._count = el.childElementCount; fit(el) }
    }
    for (const el of root.querySelectorAll('[class$="-places"]')) {
      if (!el._fits) { el._fits = true; boxes.observe(el) }
      const now = [...el.children]
      if (now.length !== el._sat?.length || now.some((kid, i) => kid !== el._sat[i])) { el._sat = now; sit(el, true) }
    }
  }

  // ---- layers ------------------------------------------------------------------------------
  function show(el) {
    // A menu that closes over what its button opens stands no more; then its own button counts.
    const used = opener
    while (opener && opener !== root && !usable(opener)) opener = opener.closest(LAYERS)?._opener
    el._opener = opener
    el._button = pressed ? opener : null
    // A key opens it without a button, and then the focus goes back to where it was.
    el._from = document.activeElement
    if (el._kind === DIALOG) { el.removeAttribute('popover'); el.showModal(); return }
    const writing = document.activeElement ?? document.body
    const aside = el._flags & ASIDE, by = aside ? writing.closest('form') ?? writing : opener
    if (el._kind === MENU) for (const b of el.querySelectorAll('button,a')) if (b.role !== 'radio') b.role = b.role === 'checkbox' || b.role === 'switch' ? 'menuitemcheckbox' : 'menuitem'; else b.role = 'menuitemradio'
    const sheet = document.documentElement.clientWidth / (parseFloat(getComputedStyle(document.documentElement).fontSize) / 16) < 720 && !aside
    if (sheet) el.dataset.sheet = ''
    // Everything outside of a modal dialog is dead, so what opens over one has to be modal as well.
    if (root.querySelector('dialog:modal')) { el.removeAttribute('popover'); el.showModal() } else el.showPopover()
    // A dialog takes the focus when it opens, but whoever reads suggestions goes on typing.
    if (aside) { writing.focus({ preventScroll: true }); holdTo(el, by) }
    if (!sheet) stand(el, aside || by === used ? by : null, aside)
    point = null
    if (!aside) wanted = el.querySelector('input,textarea') ?? el.querySelector('[aria-checked=true]') ?? el.querySelector(FOCUSABLE) ?? el
  }
  // Suggestions get fewer while somebody types, the field gets higher, and the keyboard of a phone takes half the window.
  let followed = null
  const settle = () => { if (followed?.el.isConnected) stand(followed.el, followed.by, true) }
  const moves = new ResizeObserver(settle)
  addEventListener('resize', settle)
  function holdTo(el, by) {
    moves.disconnect()
    followed = { el, by }
    moves.observe(el)
    moves.observe(by)
  }

  // Below its button, or at the pointer, and inside the window. A field's suggestions stand above it.
  // What opens from a menu that closes stands where its row was.
  function openedBy(el) { opener = el; stood = el.getBoundingClientRect() }

  // Where neither side has room for all of it, it scrolls on the greater one: what stands on its button hides the row
  // around it too, such as the one that mutes the microphone.
  function stand(el, by, above) {
    const box = el.getBoundingClientRect(), at = by?.isConnected ? by.getBoundingClientRect() : stood ?? { left: 8, right: 8, top: 8, bottom: 8 }
    // A list over its field leaves the label in sight, and beside it that the last choice was saved.
    const label = by?.isConnected && by.closest('.field')?.getBoundingClientRect().top, higher = (label >= 12 + box.height ? label : at.top) - 4 - box.height
    let left = point ? point[0] : at.left, top = point ? point[1] : above ? higher : at.bottom + 4
    if (!point && left + box.width > innerWidth - 8) left = at.right - box.width
    const over = at.top - 12, under = innerHeight - 12 - at.bottom, most = above ? over : Math.max(over, under)
    if (!point && box.height > most && most >= LEAST) { el.style.maxHeight = `${most}px`; top = most === over ? 8 : at.bottom + 4 }
    else if (top + box.height > innerHeight - 8) top = point || higher < 8 ? innerHeight - 8 - box.height : higher
    el.style.left = `${Math.max(8, Math.min(left, innerWidth - 8 - box.width))}px`
    el.style.top = `${Math.max(8, top)}px`
    el._foot = above ? at.top - 4 : null
    grown.observe(el)
  }
  // What it shows may come later or change. It stays inside the window, and suggestions stay above their field.
  const grown = new ResizeObserver(all => {
    for (const { target: el } of all) {
      if (!el.offsetHeight) continue
      const top = el._foot === null ? Math.min(parseFloat(el.style.top), innerHeight - 8 - el.offsetHeight) : el._foot - el.offsetHeight
      el.style.top = `${Math.max(8, top)}px`
    }
  })

  // ---- focus -------------------------------------------------------------------------------
  // A patch may remove or move the element that has the focus. `before` remembers where it was.
  function before() {
    const el = document.activeElement
    if (!el || el === document.body || !root.contains(el)) return null
    // Only what lies in the same part of the page is near. A page itself is not: it may show something else now.
    const near = [], part = el.closest(PARTS)
    for (let up = el; up && up !== part && up !== root; up = up.parentNode) {
      near.push(up.nextElementSibling, up.previousElementSibling)
      if (!up.parentNode.matches('main')) near.push(up.parentNode)
    }
    const range = el.selectionStart === undefined || el.selectionStart === null ? null : [el.selectionStart, el.selectionEnd]
    return { el, near, range, layer: el.closest(LAYERS) }
  }
  const usable = el => el?.isConnected && !el.disabled && el.getClientRects().length > 0
  // Nobody asked for the focus to move, and the next press may be Enter: not to a button that ends or deletes something,
  // and to one in a notice only from another notice.
  const inNotice = el => !!el.closest('[role=status],[role=alert]')
  // The link past the lists shows while it has the focus, and nobody asked for it.
  const harmless = (el, was) => !el.matches('[class^=danger],.skip') && (!inNotice(el) || inNotice(was))
  const nameOf = el => el.ariaLabel ?? el.textContent
  /** The one button that is called as `el` was: the bar of a call is built anew when the cinema opens or closes. */
  function sameAs(el) {
    if (!el.matches('button') || !nameOf(el)) return null
    const all = [...root.querySelectorAll('button')].filter(b => nameOf(b) === nameOf(el) && usable(b))
    return all.length === 1 ? all[0] : null
  }

  // Lists and groups are one stop of the Tab key; the arrow keys walk inside.
  const GROUPS = '[data-group],[role=tablist]'
  const entries = nav => [...nav.querySelectorAll('button,a[href]')].filter(b => (b.closest('li')?.querySelector('button,a[href]') ?? b) === b && !b.previousElementSibling?.matches?.('button,a[href]') && usable(b))
  function stops() {
    for (const g of root.querySelectorAll(GROUPS)) {
      if (g.dataset.group === '') g.role = g.querySelector('[role=radio]') ? 'radiogroup' : 'group'
      const all = [...g.querySelectorAll('button')], on = all.find(b => b.ariaChecked === 'true' || b.ariaSelected === 'true') ?? all[0]
      for (const b of all) b.tabIndex = b === on ? 0 : -1
    }
    for (const nav of root.querySelectorAll('nav')) {
      const all = [...nav.querySelectorAll('button,a[href]')], on = all.find(b => b === document.activeElement) ?? all.find(b => b.ariaCurrent) ?? entries(nav)[0]
      for (const b of all) b.tabIndex = b === on ? 0 : -1
    }
    // Only a part of a long list is here. What a screen reader counts is the whole one.
    for (const f of feeds()) {
      const [before, after] = f._more ?? [0, 0], size = f._flags & ENDLESS ? -1 : before + f.childElementCount + after
      let at = before
      for (const row of f.children) {
        at += 1
        const a = row.matches('article') ? row : row.querySelector('article')
        if (a?.ariaPosInSet !== String(at)) a?.setAttribute('aria-posinset', at)
        if (a?.ariaSetSize !== String(size)) a?.setAttribute('aria-setsize', size)
      }
    }
  }

  function refocus(was) {
    const wrong = sent ? blamed.filter(usable) : []
    const goal = wanted ?? wrong.find(el => wrong.every(o => o === el || el.compareDocumentPosition(o) & Node.DOCUMENT_POSITION_FOLLOWING))
    wanted = null
    blamed = []
    if (goal && wrong.includes(goal)) { sent = false; goal.focus(); return }
    if (usable(goal)) { goal.focus({ preventScroll: goal._kind !== AREA }); if (goal._kind === AREA) goal.setSelectionRange(...goal._caret ?? [goal.value.length, goal.value.length]); return }
    if (!was || document.activeElement !== document.body && document.activeElement !== null && document.activeElement !== was.layer) return
    if (usable(was.el)) {
      was.el.focus({ preventScroll: true })
      if (was.range) was.el.setSelectionRange(...was.range)
      return
    }
    const back = was.layer && !was.layer.isConnected && [was.layer._from, was.layer._opener].find(el => usable(el) && el.matches(FOCUSABLE))
    if (back) { back.focus({ preventScroll: true }); return }
    const same = !was.el.isConnected && sameAs(was.el)
    if (same) { same.focus({ preventScroll: true }); return }
    for (const el of was.near) {
      if (!usable(el)) continue
      const hit = el.matches(FOCUSABLE) ? el : el.querySelector(FOCUSABLE)
      if (usable(hit) && harmless(hit, was.el)) { hit.focus({ preventScroll: true }); return }
    }
    // The place is gone, for example with its page. Reading goes on with the title of the new one.
    const page = [root.querySelector('main h2'), root.querySelector('main')].find(usable)
    if (page) { page.tabIndex = -1; page.focus({ preventScroll: true }) }
  }

  // ---- what calls from out of sight --------------------------------------------------------
  /** The rows beyond the end of the box where the button `edge` lies, the nearest first, and the most urgent rank among them. */
  function beyond(edge) {
    const [up] = edge._edge, frame = edge.parentNode, box = frame.getBoundingClientRect()
    const out = []
    for (const el of frame.querySelectorAll('[data-calls]')) {
      if (!usable(el)) continue
      const b = el.getBoundingClientRect(), middle = (b.top + b.bottom) / 2
      if (up ? middle < box.top : middle > box.bottom) out.push([el, up ? box.top - middle : middle - box.bottom])
    }
    const rank = Math.max(0, ...out.map(([el]) => +el.dataset.calls))
    return [rank, out.filter(([el]) => +el.dataset.calls === rank).sort((a, b) => a[1] - b[1]).map(([el]) => el)]
  }
  function edges() { for (const el of root.querySelectorAll('[data-edge]')) attr(el, 'data-out', beyond(el)[0] === el._edge[1]) }
  function fetchNearest(edge) {
    const [row] = beyond(edge)[1]
    if (!row) return
    row.scrollIntoView({ block: 'center' })
    ;(row.matches(FOCUSABLE) ? row : row.querySelector(FOCUSABLE))?.focus({ preventScroll: true })
    edges()
  }
  root.addEventListener('scroll', e => { if (e.target.querySelector?.('[data-calls]')) edges() }, { capture: true, passive: true })
  addEventListener('resize', edges)

  // ---- the feeds ---------------------------------------------------------------------------
  // `_stay` marks a feed that is scrolled to its end.
  const NEAR = 800
  // A request without an answer after this time gets none.
  const PATIENCE = 30000
  const IDLE_WITHIN = 5000
  const feeds = () => [...root.querySelectorAll('[role=feed]')]
  const atEnd = el => el.scrollHeight - el.scrollTop - el.clientHeight < 40
  const sticky = el => el._flags & STICKY
  const away = el => { if (sticky(el)) el.parentNode?.toggleAttribute('data-away', !el._stay) }
  // The browser tells of a scroll only with the next frame. Who left the end since then stays there.
  function follows(f) {
    if (f.scrollTop < f._at - 1 && f.scrollHeight >= f._tall && !atEnd(f)) return scrolled(f)
    f.scrollTop = f.scrollHeight
    f._at = f.scrollTop; f._tall = f.scrollHeight
  }
  // A font that arrives late or a wider window changes the height of rows without any patch.
  const rows = new ResizeObserver(() => { for (const f of feeds()) if (f._stay) follows(f) })

  function scrolled(el) {
    el._stay = sticky(el) && atEnd(el) && !el._more?.[1]
    away(el)
    ask(el)
    sight()
  }
  // Whether the person has the newest message in front of them. Told only when it changes.
  const seen = { front: true, newest: true }
  function sight() {
    const now = { front: !document.hidden && document.hasFocus(), newest: feeds().some(f => sticky(f) && f._stay) }
    // First where the conversation stands: a window that comes back scrolled up has read nothing.
    for (const [key, input] of [['newest', 'Newest'], ['front', 'Front']]) if (now[key] !== seen[key]) {
      seen[key] = now[key]
      if (key === 'front') theNotices.front(now.front)
      queueMicrotask(() => tell({ [input]: { [key]: now[key] } }))
    }
  }
  // Asks for more rows near an end, once per state of the list.
  function ask(el) {
    const side = el.scrollTop < NEAR ? OLDER : el.scrollHeight - el.scrollTop - el.clientHeight < NEAR ? NEWER : 0
    // Rows that the module holds back come without the app; it only has to listen for those that it lacks itself.
    if (!side || !(el._on >> side & 1) && !el._more?.[side === OLDER ? 0 : 1]) return
    const state = `${side} ${el.firstChild?._id} ${el.lastChild?._id} ${el.childElementCount} ${el.firstChild?.textContent.length} ${el._more}`
    if (el._asked === state) return
    el._asked = state
    queueMicrotask(() => { if (el.isConnected) act(el, side) })
  }
  // The rows in sight, so that at least one of them can hold its place after the patch. The
  // first one is the last choice: it may be the row at the start of the list, or lose its day line,
  // when older rows arrive. A list that starts at its top stays there, and what is new above comes into sight.
  function anchor(el) {
    if (el._stay || !sticky(el) && el.scrollTop < 1) return null
    const top = el.getBoundingClientRect().top, rows = el.children, held = []
    let lo = 0, hi = rows.length
    while (lo < hi) { const mid = lo + hi >> 1; if (rows[mid].getBoundingClientRect().bottom <= top) lo = mid + 1; else hi = mid }
    if (!lo && rows.length > 1) lo = 1
    for (let i = lo; i < rows.length && held.length < 12; i++) held.push([rows[i], rows[i].getBoundingClientRect().top])
    if (held[1]?.[1] < el.getBoundingClientRect().bottom) held.push(held.shift())
    held.top = top
    return held
  }
  function hold(el, held) {
    for (const row of el.children) if (!row._seen) { row._seen = true; rows.observe(row) }
    if (el._stay) follows(el)
    else if (held && !sticky(el)) {
      // One of the rows may have gone to another place itself, so the middle one of all moves counts.
      const by = el.getBoundingClientRect().top - held.top
      const moves = held.filter(([row]) => row.isConnected).map(([row, top]) => row.getBoundingClientRect().top - top - by).sort((a, b) => a - b)
      if (moves.length) el.scrollTop += moves[moves.length >> 1]
    } else for (const [row, top] of held ?? []) if (row.isConnected) { el.scrollTop += row.getBoundingClientRect().top - top; break }
  }

  // ---- turns -------------------------------------------------------------------------------
  let busy = false
  let told = false // whether the last turn changed or asked for anything
  const queue = []
  let dead = false
  /** Runs one call into the module, then its patch and its effects. */
  function turn(call) {
    if (dead) return
    queue.push(call)
    if (busy) return
    busy = true
    try { while (queue.length) once(queue.shift()) } catch (error) { stop(error) } finally { busy = false }
  }
  function once(call) {
    const n = call() >>> 0
    told = n > 1
    if (!n) return
    const held = new Map(feeds().map(f => [f, anchor(f)])), was = before()
    if (n > 1) apply(take((p, size) => x.app_patch(handle, p, size)))
    tiles()
    look()
    for (const f of feeds()) { hold(f, held.get(f)); away(f); ask(f) }
    edges()
    refocus(was)
    theHands.look()
    const fx = JSON.parse(text.decode(take((p, size) => x.app_effects(handle, p, size))))
    told ||= fx.length > 0
    for (const f of fx) { const [name] = typeof f === 'string' ? [f] : Object.keys(f); effects[name](f[name] ?? {}) }
    // Only now the lists stand where the client wants them.
    sight()
  }
  const here = past.here
  const tell = message => turn(() => { const [p, n] = put(JSON.stringify(message)); const len = x.app_input(handle, Date.now(), p, n) >>> 0; if (len !== UNKNOWN) return len; console.error('no such input', Object.keys(message)[0]); return 0 })
  const act = (el, event, s = '') => turn(() => { const [p, n] = put(s); return el._id && nodes[el._id] === el ? x.app_act(handle, Date.now(), el._id, event, p, n) : 0 })
  // After a trap the module's memory is not to be trusted any more.
  function stop(error) {
    if (dead) return
    dead = true
    console.error(error)
    const card = () => { if (globalThis.broken) broken(true, theCall.runs() && theCall.unguard); else location.reload() }
    // One that breaks at once would break again. A call goes on without its client, and the new one takes it over.
    if (Date.now() - born < 5000) card(); else revive().catch(why => { console.error(why); card() })
  }

  const canvas = canvases({ root, act })

  // ---- effects -----------------------------------------------------------------------------
  let socket = null
  let whole = false // the client wants the whole screen
  // The screen stays on while `bright`, by a lock that the browser may refuse, as on a battery that runs low.
  let bright = false, lamp = null
  async function light() {
    const mine = await navigator.wakeLock?.request('screen').catch(() => null)
    if (!mine) return
    if (bright && (!lamp || lamp.released)) lamp = mine; else mine.release().catch(() => {})
  }
  const timers = new Map(), files = new Map(), sending = new Map()
  const asks = { dark: matchMedia('(prefers-color-scheme: dark)'), strong: matchMedia('(prefers-contrast: more)'), still: matchMedia('(prefers-reduced-motion: reduce)'), coarse: matchMedia('(pointer: coarse)') }
  const wishes = () => Object.fromEntries(Object.entries(asks).map(([name, m]) => [name, m.matches]))
  const hang = () => { if (socket) { socket.onopen = socket.onclose = socket.onmessage = null; socket.close(); socket = null } }
  let named = 0
  // The worker says so in the address when it could not keep a share.
  const asked = location.search
  const keep = f => { const file = `f${++named}`; files.set(file, f); return { file, name: f.name, size: f.size, mime: f.type } }
  const sound = sounds({ root, tell, keep, machine })
  const theCall = calls(tell)
  // What belongs to this page alone is in the storage of its tab.
  const shelf = key => key.startsWith('tab.') ? sessionStorage : localStorage
  const look = () => theCall.look([...root.querySelectorAll('[data-stream]'), ...theApart.boxes()])
  const theApart = apart({ gone: (key, failed) => tell({ Apart: { gone: key, failed } }), again: look })
  const theNotices = notices(tell, percent => theCall.order({ 0: { Chime: { cue: 'Message', percent } } }))
  const effects = {
    Player: sound.Player,
    Recorder: sound.Recorder,
    Open() {
      hang()
      const mine = socket = new WebSocket(new URL('/api/socket', location.href.replace(/^http/, 'ws')))
      mine.onopen = () => tell('Opened')
      mine.onmessage = e => tell({ Text: { text: e.data } })
      mine.onclose = () => { if (socket === mine) socket = null; tell('Closed') }
    },
    Say({ text }) { if (socket?.readyState === 1) socket.send(text) },
    Hang: hang,
    async Http({ tag, method, path, body }) {
      let status = 0, answer = '', begun = false
      try {
        const r = await fetch(path, { method, body: body || undefined, headers: body ? { 'content-type': 'application/json' } : {}, signal: AbortSignal.timeout(PATIENCE) })
        begun = true
        answer = await r.text(); status = r.status
      } catch (e) {
        // A browser says no more than this, for a bad certificate too.
        tell({ Failed: { why: e.name === 'TimeoutError' ? 'Late' : begun ? 'Cut' : 'Unreached' } })
      }
      tell({ Http: { tag, status, body: answer } })
    },
    After({ tag, ms }) {
      clearTimeout(timers.get(tag))
      timers.set(tag, setTimeout(() => { timers.delete(tag); tell({ Timer: { tag } }) }, ms))
    },
    Upload({ tag, file, path }) {
      // `fetch` cannot say how far an upload is.
      const r = new XMLHttpRequest(), f = files.get(file)
      sending.set(file, r)
      const done = status => { sending.delete(file); tell({ Http: { tag, status, body: status ? r.responseText : '' } }) }
      let said = 0, begun = false
      r.upload.onprogress = e => { begun = true; if (e.timeStamp - said > 200) { said = e.timeStamp; tell({ Progress: { tag, sent: e.loaded } }) } }
      r.onload = () => done(r.status)
      r.onerror = () => { tell({ Failed: { why: begun ? 'Cut' : 'Unreached' } }); done(0) }
      r.open('POST', path)
      r.setRequestHeader('content-type', f.type || 'application/octet-stream')
      r.send(f)
    },
    Note({ file, name, text }) { files.set(file, new File([text], name, { type: 'text/plain' })) },
    Forget({ file }) { const r = sending.get(file); if (r) { r.onload = r.onerror = null; r.abort(); sending.delete(file) } files.delete(file) },
    Keep({ name, mime, text }) {
      const a = Object.assign(document.createElement('a'), { href: URL.createObjectURL(new Blob([text], { type: mime })), download: name })
      a.click()
      setTimeout(() => URL.revokeObjectURL(a.href), 60000)
    },
    async Read({ tag, file }) {
      const f = files.get(file)
      files.delete(file)
      let body = '', status = 0
      try { body = await f.text(); status = 200 } catch {}
      tell({ Http: { tag, status, body } })
    },
    async Dropper({ tag }) {
      let body = '', status = 0
      try { body = (await new EyeDropper().open()).sRGBHex; status = 200 } catch {}
      tell({ Http: { tag, status, body } })
    },
    Save({ key, value }) { try { value ? shelf(key).setItem(`g.${key}`, value) : shelf(key).removeItem(`g.${key}`) } catch {} },
    async Copy({ text }) {
      let ok = true
      try { await navigator.clipboard.writeText(text) } catch {
        // Without HTTPS there is no clipboard object. What lies over the page must hold the field, or it
        // could not be selected.
        const t = Object.assign(document.createElement('textarea'), { value: text }), was = document.activeElement
        ;(was?.closest('dialog') ?? document.body).append(t); t.select(); ok = document.execCommand('copy'); t.remove(); was?.focus()
      }
      tell({ Copied: { ok } })
    },
    async CopyPicture({ tag, path }) {
      let status = 0
      try {
        // Other programs only take PNG from the clipboard. Safari wants the promise inside the press.
        const png = async () => {
          const picture = await createImageBitmap(await (await fetch(path)).blob())
          const c = Object.assign(document.createElement('canvas'), { width: picture.width, height: picture.height })
          c.getContext('2d').drawImage(picture, 0, 0)
          return await new Promise((ok, no) => c.toBlob(b => b ? ok(b) : no(), 'image/png'))
        }
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': png() })])
        status = 200
      } catch {}
      tell({ Http: { tag, status, body: '' } })
    },
    async Share({ path, name, mime }) {
      try {
        const file = new File([await (await fetch(path)).blob()], name, { type: mime })
        await navigator.share(navigator.canShare?.({ files: [file] }) ? { files: [file] } : { url: new URL(path, location.href).href })
      } catch {}
    },
    ShareLink({ href }) { navigator.share?.({ url: href }).catch(() => {}) },
    async TakeShare({ tag, owner }) {
      let body = '', status = new URLSearchParams(asked).has('failed') ? 507 : 404
      try {
        const had = await takeShare(owner)
        if (had) { status = 200; body = JSON.stringify({ at_ms: had.at, text: toldBy(had), files: had.files.map(keep) }) }
      } catch (e) { console.warn('nothing shared can be read', e) }
      tell({ Http: { tag, status, body } })
    },
    DropShare({ at_ms }) { dropShare(at_ms).catch(() => {}) },
    Title({ text }) { document.title = text },
    Look({ dress, language, pair }) { wear(dress, language, true, pair) },
    Light({ on }) {
      bright = on
      if (on) light(); else { lamp?.release().catch(() => {}); lamp = null }
    },
    Whole({ on }) {
      whole = on
      // A browser that refuses leaves the picture over the page, which is as large as it gets there.
      if (on && !document.fullscreenElement) document.documentElement.requestFullscreen?.().catch(() => {})
      else if (!on && document.fullscreenElement) document.exitFullscreen().catch(() => {})
    },
    Apart({ windows }) { theApart.want(windows) },
    async Undrawn({ tag, emoji }) { const none = await undrawn(emoji, !begin.saved); tell({ Http: { tag, status: none === null ? 0 : 200, body: none ?? '' } }) },
    Newest() { for (const f of feeds()) if (sticky(f)) { f._stay = true; f._at = 0; follows(f); away(f) } },
    Focus({ node }) { const el = nodes[node]; if (usable(el)) { if (!el.matches(FOCUSABLE)) el.tabIndex = -1; el.focus(); el.scrollIntoView({ block: 'nearest' }) } },
    Choose({ node }) { nodes[node]?._input?.click() },
    async Shrink({ tag, file, side, quality }) {
      try {
        const old = files.get(file), small = await smaller(old, side, quality / 100)
        if (small && small.size < old.size) files.set(file, small)
      } catch {}
      const f = files.get(file)
      tell({ Http: { tag, status: 200, body: JSON.stringify({ file, name: f.name, size: f.size, mime: f.type }) } })
    },
    Near({ node }) { nodes[node]?.scrollIntoView({ block: 'nearest' }) },
    Sight({ node, still }) {
      const el = nodes[node]
      if (!el?.isConnected) return
      const f = el.closest('[role=feed]')
      if (f) f._stay = false
      el.scrollIntoView({ block: f ? 'center' : 'start' })
      // What the client believes about the end of the list is open again.
      if (f) { seen.newest = undefined; scrolled(f) }
      if (still) return
      const goal = el.matches(FOCUSABLE) ? el : el.querySelector('article') ?? el.querySelector('h2')
      if (goal) { goal.tabIndex = goal.tabIndex < 0 ? -1 : 0; goal.focus({ preventScroll: true }) }
      el.removeAttribute('data-seen'); void el.offsetWidth; el.setAttribute('data-seen', '')
    },
    Watch({ keys }) { theHands.watch(keys) },
    Announce({ text, now }) {
      const line = document.createElement('p')
      line.textContent = text
      // A line of its own each time, so that two in a row are both spoken.
      document.getElementById(now ? 'say-now' : 'say')?.append(line)
      setTimeout(() => line.remove(), 3000)
    },
    Go({ path, replace }) { if (path !== here()) (replace ? past.turn : past.step)(path) },
    Leave({ to }) { past.back(to) },
    Visit({ href }) { open(href, '_blank', 'noopener,noreferrer') },
    Write() { root.querySelector('main textarea')?.focus({ preventScroll: true }) },
    Reload() { theCall.unguard(); location.reload() },
    Depart({ href }) { location.assign(href) },
    async Passkey({ tag, ask }) {
      let status = 0, body = ''
      try { body = JSON.stringify(await passkey(ask)); status = 200 } catch {}
      tell({ Http: { tag, status, body } })
    },
    async Scan({ tag, title, shut }) {
      let status = 0, body = ''
      try { body = await scan(title, shut); if (body) status = 200 } catch { status = 403 }
      tell({ Http: { tag, status, body } })
    },
    Call: theCall.order,
    ...theNotices.orders,
    ...touches(tell),
    ...media(tell).orders,
    ...carry,
  }

  // ---- events ------------------------------------------------------------------------------
  const wants = (target, event) => { for (let el = target; el && el !== root.parentNode; el = el.parentNode) if (el._on >> event & 1) return el; return null }
  const use = (target, event, s) => { const el = wants(target, event); if (el) act(el, event, s); return !!el }

  let shifted = false
  for (const type of ['keydown', 'keyup']) addEventListener(type, e => { shifted = e.shiftKey }, true)
  root.addEventListener('click', e => {
    const link = e.target.closest('a')
    if (link && !(e.ctrlKey || e.metaKey || e.shiftKey || e.altKey)) {
      const href = link.getAttribute('href') ?? ''
      if (link._flags & FOREIGN || ours(href)) { e.preventDefault(); openedBy(link); tell({ Follow: { href } }) }
      // A link in a menu closes it as well.
      if (link._on >> PRESS & 1) act(link, PRESS)
      return
    }
    const edge = e.target.closest('[data-edge]')
    if (edge) { fetchNearest(edge); return }
    const el = wants(e.target, PRESS)
    if (e.target.matches('dialog:modal') && !el) {
      const b = e.target.getBoundingClientRect()
      if (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom) act(e.target, DISMISS)
      return
    }
    // A button that sends its form speaks through `submit`.
    // Letting go of the edge of a pane is no press, and what a pointer does on a canvas is told there. Enter is a press.
    if (!el || off(el) || el.type === 'submit' || (el._kind === GRIP || el.dataset.spot) && e.detail) return
    // Firefox leaves Shift out of the click that a key makes.
    if ((e.shiftKey || !e.detail && shifted) && el._on >> AGAIN & 1) { act(el, AGAIN); return }
    openedBy(el); pressed = true
    act(el, PRESS)
  })
  root.addEventListener('submit', e => {
    e.preventDefault()
    if (e.submitter && off(e.submitter)) return
    use(e.target, SUBMIT)
    // Whoever sends the same mistake again is led to it too.
    const wrong = [...e.target.querySelectorAll('[aria-invalid=true]')].find(usable)
    if (wrong && sent) wrong.focus()
  })
  // The cursor moved by itself. After typing the client knows already where it is.
  document.addEventListener('selectionchange', () => {
    const el = document.activeElement
    if (el?._kind !== AREA || !(el._on >> CARET & 1) || !root.contains(el)) return
    const [from, to] = el._caret ?? [-1, -1]
    if (el.selectionStart !== from || el.selectionEnd !== to) { el._caret = [el.selectionStart, el.selectionEnd]; act(el, CARET, el._caret.join(' ')) }
  })
  root.addEventListener('error', e => { if (e.target._kind === IMAGE) tell({ Lost: { path: e.target.getAttribute('src') } }) }, true)
  root.addEventListener('input', e => { const el = e.target; if (el.type === 'file') return; if (el._kind === SLIDER) fill(el); grow(el); use(el, INPUT, el.value) })

  function give(target, list) {
    if (!list?.length || !wants(target, FILES)) return false
    use(target, FILES, JSON.stringify([...list].map(keep)))
    return true
  }
  // Whatever is dropped or pasted anywhere on the page belongs to the form that takes files.
  const taker = () => [...root.querySelectorAll('form')].find(f => f._on >> FILES & 1)
  root.addEventListener('change', e => {
    if (e.target.type === 'file') { give(e.target, e.target.files); e.target.value = '' } else if (e.target._on >> SETTLE & 1) act(e.target, SETTLE, e.target.value)
  })
  // A finger's own double tap is told below, with less patience than a browser has.
  root.addEventListener('dblclick', e => { if (Date.now() - tapped.at > 1000) use(e.target, TWICE) })
  // Something that goes away by itself stays while the pointer or the focus is on it.
  let stays = null
  const stay = target => {
    const on = target && wants(target, STAY)
    if (on === stays) return
    const was = stays
    stays = on
    if (was?.isConnected) act(was, STAY, '0')
    if (on) act(on, STAY, '1')
  }
  root.addEventListener('pointerover', e => { if (e.pointerType !== 'touch') stay(e.target) })
  root.addEventListener('pointerleave', () => stay(null))
  root.addEventListener('focusin', e => stay(e.target))
  root.addEventListener('focusout', e => { if (!e.relatedTarget) stay(null) })
  // A copied picture is always called `image.png`. Without a name the client gives it one.
  const unnamed = f => f.type.startsWith('image/') && /^(image\.\w+)?$/.test(f.name) ? new File([f], '', { type: f.type }) : f
  root.addEventListener('paste', e => { if (e.clipboardData.files.length && give(taker(), [...e.clipboardData.files].map(unnamed))) e.preventDefault() })
  // A picture dragged from the page itself carries a file too, but nobody means to attach it.
  let inside = false, over = false
  const drags = on => { if (on !== over) { over = on; tell({ Drag: { over } }) } }
  addEventListener('dragstart', () => { inside = true })
  addEventListener('dragend', () => { inside = false })
  addEventListener('dragover', e => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); if (!inside) drags(true) } })
  addEventListener('dragleave', e => { if (!e.relatedTarget) drags(false) })
  addEventListener('drop', e => {
    if (!e.dataTransfer.files.length) return
    e.preventDefault()
    drags(false)
    if (!inside && !give(taker(), e.dataTransfer.files)) tell('Stray')
  })

  // Menus of a message. The browser's own menu stays for selected text, fields and links without a menu of ours.
  const LISTS = 'nav,.bar,.head,.lists,.lists-phone,.people-list'
  let held = false, press = null, late = 0, tapped = { at: 0, x: 0, y: 0 }
  const context = (target, at) => {
    const el = wants(target, CONTEXT)
    if (!el) return false
    // A row takes no focus itself. It goes back to the entry in it that had it.
    openedBy(!at && el.contains(document.activeElement) ? document.activeElement : el); point = at; pressed = false
    act(el, CONTEXT)
    return true
  }
  // Whether the press began on marked text. Safari marks the word under a right click by itself, and nobody chose that.
  let marked = false
  const isMarked = (x, y) => {
    const chosen = getSelection()
    return !chosen.isCollapsed && [...chosen.getRangeAt(0).getClientRects()].some(r => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
  }
  addEventListener('pointerdown', e => {
    held = true
    marked = isMarked(e.clientX, e.clientY)
    const menu = [...root.querySelectorAll('dialog:popover-open')].at(-1)
    if (menu && !menu.contains(e.target) && !menu._button?.contains(e.target) && !(menu._flags & ASIDE && document.activeElement?.contains(e.target))) act(menu, DISMISS)
    if (e.pointerType !== 'touch') return
    const { target, clientX, clientY } = e
    // iOS sends no `contextmenu` for a long press.
    press = { clientX, clientY, timer: setTimeout(() => { press = null; if (context(target, null)) late = Date.now() }, 450) }
  }, true)
  const letGo = () => { held = false; clearTimeout(press?.timer); press = null }
  addEventListener('pointermove', e => { if (press && Math.hypot(e.clientX - press.clientX, e.clientY - press.clientY) > 10) { clearTimeout(press.timer); press = null } }, true)
  addEventListener('pointerup', e => {
    if (e.pointerType === 'touch' && press) {
      const now = Date.now(), again = now - tapped.at <= 300 && Math.hypot(e.clientX - tapped.x, e.clientY - tapped.y) <= 30
      // What the double tap brings can stand under the finger before its click arrives.
      if (again && !e.target.closest('a,button,input,textarea') && use(e.target, TWICE, 'touch')) late = now
      tapped = { at: again ? now - 301 : now, x: e.clientX, y: e.clientY }
    }
    letGo()
  }, true)
  addEventListener('pointercancel', letGo, true)
  // A row follows a finger that moves it sideways, and tells when it is let go far enough.
  const EDGE = 24, TRAVEL = 60, FOLLOWS = 96
  let swipe = null
  const slides = (el, row) => {
    for (; el && el !== row; el = el.parentElement) if (el.matches('audio,video,input,textarea,[role=slider],dialog') || el.scrollWidth > el.clientWidth + 1 && /auto|scroll/.test(getComputedStyle(el).overflowX)) return true
    return false
  }
  const goBack = () => {
    const row = swipe?.row
    swipe = null
    if (!row) return
    const from = row.style.translate
    row.style.translate = ''
    delete row.dataset.far
    if (!document.documentElement.hasAttribute('data-still')) row.animate([{ translate: from }, { translate: '0px' }], { duration: 150, easing: 'ease-out' })
  }
  addEventListener('pointerdown', e => {
    goBack()
    if (e.pointerType !== 'touch' || !e.isPrimary || e.clientX <= EDGE || visualViewport?.scale > 1.01) return
    swipe = { x: e.clientX, y: e.clientY, at: Date.now(), target: e.target, by: 0 }
  }, true)
  addEventListener('pointermove', e => {
    if (!swipe || !e.isPrimary) return
    const x = e.clientX - swipe.x, y = e.clientY - swipe.y
    if (!swipe.row) {
      if (Math.hypot(x, y) < 10) return
      const by = Math.sign(x), row = Math.abs(x) > Math.abs(y) * 1.5 && Date.now() - swipe.at < 450 && wants(swipe.target, by < 0 ? SWIPE_LEFT : SWIPE_RIGHT)
      if (!row || slides(swipe.target, row)) { swipe = null; return }
      Object.assign(swipe, { row, by })
    }
    const far = Math.max(0, x * swipe.by)
    swipe.row.style.translate = `${swipe.by * Math.min(far, FOLLOWS)}px`
    if (far >= TRAVEL && !('far' in swipe.row.dataset)) { swipe.row.dataset.far = ''; navigator.vibrate?.(10) } else if (far < TRAVEL) delete swipe.row.dataset.far
  }, true)
  addEventListener('pointerup', e => {
    const now = swipe
    goBack()
    if (!now?.row || !e.isPrimary) return
    // What comes with the answer can stand under the finger before its click arrives.
    late = Date.now()
    if ((e.clientX - now.x) * now.by >= TRAVEL) act(now.row, now.by < 0 ? SWIPE_LEFT : SWIPE_RIGHT)
  }, true)
  addEventListener('pointercancel', goBack, true)
  // The finger that opened a menu must not press what is now under it, and a busy page gets both clicks of a double tap late.
  addEventListener('click', e => { if (Date.now() - late < 400) { e.preventDefault(); e.stopPropagation() } }, true)
  root.addEventListener('contextmenu', e => {
    if (late && Date.now() - late < 1000) { e.preventDefault(); return }
    const finger = e.pointerType === 'touch', own = e.target.closest('a:not([class^=mention]),input,textarea')
    // On bars and lists a finger that stays means our menu or none, also on a link.
    if (finger && !e.target.closest('input,textarea') && e.target.closest(LISTS)) { e.preventDefault(); if (!wants(e.target, CONTEXT)) return }
    else if (own && !(own._on >> CONTEXT & 1) || (held || finger ? marked : !getSelection().isCollapsed) || !wants(e.target, CONTEXT)) return
    e.preventDefault()
    if (held && !marked && !getSelection().isCollapsed) getSelection().removeAllRanges()
    if (finger) { clearTimeout(press?.timer); press = null }
    const keyboard = e.button !== 2 && !finger, at = keyboard || finger ? null : [e.clientX, e.clientY]
    // The button is still down here, and its release would press the item under it.
    if (held && !keyboard && !finger) addEventListener('pointerup', () => setTimeout(() => context(e.target, at)), { once: true })
    else { context(e.target, at); if (finger) late = Date.now() }
  })

  root.addEventListener('cancel', e => { if (e.target.matches('dialog')) { e.preventDefault(); act(e.target, DISMISS) } }, true)

  // ---- keys --------------------------------------------------------------------------------
  const mac = /Mac|iPhone|iPad/.test(navigator.platform)
  const system = mac ? 'mac' : /Win/.test(navigator.platform) ? 'windows' : /Android/.test(navigator.userAgent) ? 'android' : /CrOS|aarch64|armv/.test(navigator.userAgent) ? 'other' : 'linux'
  const step = (list, from, by) => list[Math.max(0, Math.min(list.length - 1, from + by))]?.focus()
  const writes = el => el.matches?.('textarea,input:not([type=range],[type=file],[type=checkbox])')
  /** The app's own shortcuts come first. It answers whether it used the key. In a dialog without a field
   * every key may be one: the large view of a picture has some. */
  function shortcut(e, any) {
    if (!any && !(e.ctrlKey || e.metaKey || e.altKey)) {
      const el = e.target
      if (/^(Control|Shift|Alt|Meta|Tab|Enter)$/.test(e.key)) return false
      // A key alone belongs to what has the focus: a field, a message, a list, a button that Space presses.
      if (e.key.length === 1 && (writes(el) || el.closest?.('article') || e.key === ' ' && el.closest?.('button,a,input'))) return false
      if (e.key.startsWith('Arrow') && (!root.querySelector('[data-zoom]') || el.closest?.('input,textarea,nav,[role=separator]'))) return false
    }
    // With Alt a Mac types other letters, so the key itself counts there.
    // A German one has Y where others have Z, and only what it writes tells.
    const key = e.metaKey && e.altKey && /^Key[A-Z]$/.test(e.code) && !/^[a-z]$/i.test(e.key) ? e.key === '\u00a5' ? 'y' : e.code[3].toLowerCase() : e.key.length === 1 ? e.key.toLowerCase() : e.key
    let used = false
    turn(() => { const [p, n] = put(JSON.stringify({ key, code: e.code, ctrl: e.ctrlKey, meta: e.metaKey, alt: e.altKey, shift: e.shiftKey, repeat: e.repeat, typing: writes(e.target) })); const len = x.app_key(handle, Date.now(), p, n); used = len > 0; return len })
    return used
  }
  let caps = false
  const lock = e => {
    if (!e.target._secret || !e.getModifierState) return
    // The key itself changes the state only after its event on some systems.
    const on = e.getModifierState('CapsLock')
    if (e.key !== 'CapsLock' && on !== caps) tell({ Caps: { on: caps = on } })
  }
  addEventListener('keydown', lock); addEventListener('keyup', lock)
  addEventListener('keydown', e => {
    if (e.isComposing || e.keyCode === 229 || e.defaultPrevented) return
    const el = e.target, layer = el.closest?.(LAYERS), top = [...root.querySelectorAll('dialog:popover-open')].at(-1)
    const suggests = writes(el) && el._on >> WALK & 1
    if (suggests && !(e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) && ['ArrowUp', 'ArrowDown', 'Enter', 'Tab', 'Escape'].includes(e.key)) {
      // The browser closes the dialog around a field that does not care.
      if (e.key === 'Escape' && !top && layer && !(el._on >> CANCEL & 1)) return
      if (e.key === 'Escape') act(top ?? el, top ? DISMISS : CANCEL)
      else if (e.key.startsWith('Arrow')) act(el, WALK, e.key === 'ArrowUp' ? '-1' : '1')
      else act(el, TAKE)
      e.preventDefault()
      return
    }
    if (e.key === 'Escape' && top) { act(top, DISMISS); e.preventDefault(); return }
    if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown') && !writes(el) && use(el, NUDGE, e.key === 'ArrowUp' ? '-1' : '1')) { e.preventDefault(); return }
    if (el.role === 'menu' || layer?.role === 'menu') { if (inMenu(e, layer, el)) e.preventDefault(); return }
    if (el.tagName === 'TEXTAREA' && !(e.ctrlKey || e.metaKey || e.altKey)) {
      // On a phone Enter breaks the line and the button sends.
      if (e.key === 'ArrowUp' && !el.value && el._on >> KEY & 1) { e.preventDefault(); act(el, KEY, e.key); return }
      if (e.key === 'Enter' && !e.shiftKey && !(el._flags & BREAKS) && !asks.coarse.matches) { e.preventDefault(); el.form?.requestSubmit(); return }
      if (e.key === 'Escape' && use(el, CANCEL)) { e.preventDefault(); return }
    }
    if (el.dataset?.spot && !(e.ctrlKey || e.metaKey || e.altKey) && el._on >> KEY & 1 && /^(Arrow.*|Delete|Backspace)$/.test(e.key)) { act(el, KEY, e.shiftKey ? `Shift+${e.key}` : e.key); e.preventDefault(); return }
    if (shortcut(e, (layer || root.querySelector('[data-canvas]')) && !writes(el))) { e.preventDefault(); return }
    if (el.tagName === 'ARTICLE' && e.altKey && e.key === 'Enter' && el._on >> KEY & 1) { e.preventDefault(); act(el, KEY, 'Alt+Enter'); return }
    if (writes(el) && e.key === 'Enter' && !(e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) && use(el, TAKE)) { e.preventDefault(); return }
    if (writes(el) && e.key === 'ArrowDown' && layer) {
      const first = layer.querySelector('.emoji-list button')
      if (first) { e.preventDefault(); first.focus(); return }
    }
    // Also out of the message, where one is most of the time. A dialog keeps the focus.
    if (e.key === 'F6' && !(e.ctrlKey || e.metaKey || e.altKey) && !root.querySelector('dialog:modal')) { e.preventDefault(); nextPane(el, e.shiftKey ? -1 : 1); return }
    if (writes(el) || e.ctrlKey || e.metaKey || e.altKey) return
    if (inList(e, el)) { e.preventDefault(); return }
    // Whoever starts to type means the message.
    if (e.key.length === 1 && e.key !== ' ' && !layer && !asks.coarse.matches) effects.Write()
  })
  function nextPane(el, by) {
    const panes = [...root.querySelectorAll('nav,main,aside,[role=region]')], from = panes.findIndex(p => p.contains(el))
    for (let i = 1; i <= panes.length; i++) {
      const next = panes.at((Math.max(from, by < 0 ? 0 : from) + by * i) % panes.length)
      const goal = [next.querySelector('[tabindex="0"]'), ...next.querySelectorAll(FOCUSABLE)].find(usable)
      if (goal) { goal.focus(); return }
    }
  }
  function inMenu(e, menu, el) {
    const items = [...menu.querySelectorAll('button:not(:disabled)')], at = items.indexOf(el)
    if (e.key === 'ArrowDown') step(items, at, at === items.length - 1 ? -at : 1)
    else if (e.key === 'ArrowUp') step(items, at, at <= 0 ? items.length : -1)
    else if (e.key === 'Escape' || e.key === 'Tab') act(menu, DISMISS)
    else if (writes(el)) { if (e.key !== 'Enter') return false; items[0]?.click() }
    else if (e.key === 'Home') step(items, 0, 0)
    else if (e.key === 'End') step(items, items.length, 0)
    else if (e.key.length === 1 && e.key !== ' ') items.slice(at + 1).concat(items).find(b => b.textContent.trim().toLowerCase().startsWith(e.key.toLowerCase()))?.focus()
    else return false
    return true
  }
  function inList(e, el) {
    const group = el.closest?.(GROUPS)
    if (group) {
      const all = [...group.querySelectorAll('button:not(:disabled)')], at = all.indexOf(el), n = all.length
      const to = { ArrowRight: (at + 1) % n, ArrowDown: (at + 1) % n, ArrowLeft: (at + n - 1) % n, ArrowUp: (at + n - 1) % n, Home: 0, End: n - 1 }[e.key]
      if (to === undefined) return false
      all[to].focus()
      // An arrow chooses among choices and tabs. A button that does something waits for Enter.
      if (all[to]._kind === RADIO || all[to]._kind === TAB) all[to].click()
      return true
    }
    if (el._kind === SLIDER) {
      const { least, most, step, leap } = el._range, by = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[e.key]
      if (!by) return false
      el.value = Math.max(least, Math.min(most, Number(el.value) + by * (leap || step)))
      fill(el)
      act(el, INPUT, el.value)
      // A key is let go at once, so what is kept is kept now.
      if (el._on >> SETTLE & 1) act(el, SETTLE, el.value)
      return true
    }
    if (el._kind === GRIP) {
      const { least, most, value, step } = el._range, way = Math.sign(step)
      const to = { ArrowRight: value + 16 * way, ArrowLeft: value - 16 * way, Home: least, End: most }[e.key]
      if (e.key === 'Enter') act(el, PRESS); else if (to === undefined) return false; else act(el, INPUT, String(Math.max(least, Math.min(most, to))))
      return true
    }
    if (el._kind === CUTTER) {
      const to = { ArrowRight: 'move -16 0', ArrowLeft: 'move 16 0', ArrowDown: 'move 0 -16', ArrowUp: 'move 0 16', '+': 'zoom 1100', '-': 'zoom 909' }[e.key]
      if (to) act(el, INPUT, to)
      return !!to
    }
    if (el.tagName === 'ARTICLE' && e.key === 'Enter') return context(el, null)
    const near = el.closest?.('article')
    if (e.key === 'Escape' && near) { if (el === near) effects.Write(); else near.focus(); return true }
    const erases = e.key === 'Delete' || e.key === 'Backspace'
    if (el === near && (e.key.length === 1 && e.key !== ' ' || erases) && near._on >> KEY & 1) {
      openedBy(near)
      act(near, KEY, erases ? e.shiftKey ? 'Shift+Delete' : 'Delete' : e.key)
      if (told || erases) return true
    }
    // In a grid of buttons, such as that of the emoji, the arrows go to the nearest one in their direction.
    const grid = el.closest?.('.emoji-list')
    if (grid && el.tagName === 'BUTTON' && e.key.startsWith('Arrow') && !e.shiftKey) {
      const cells = [...grid.querySelectorAll('button')], at = el.getBoundingClientRect(), way = e.key === 'ArrowUp' ? -1 : 1
      if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { step(cells, cells.indexOf(el), e.key === 'ArrowLeft' ? -1 : 1); return true }
      const rows = cells.map(b => [b, b.getBoundingClientRect()]).filter(([, r]) => (r.top - at.top) * way > at.height / 2)
      const next = Math.min(...rows.map(([, r]) => Math.abs(r.top - at.top)))
      const goal = rows.filter(([, r]) => Math.abs(Math.abs(r.top - at.top) - next) < 1).sort((a, b) => Math.abs(a[1].left - at.left) - Math.abs(b[1].left - at.left))[0]
      if (goal) goal[0].focus()
      else if (way < 0) layer?.querySelector('input')?.focus()
      return true
    }
    const feed = el.closest?.('[role=feed]'), nav = el.closest?.('nav,ul[aria-label]')
    const list = feed ?? nav
    if (!list || e.shiftKey && e.key !== 'F10') return false
    if (e.key === 'F10' && e.shiftKey || e.key === 'ContextMenu') return context(el, null)
    // An entry that holds others opens to the right and shuts to the left.
    if (nav && (e.key === 'ArrowRight' || e.key === 'ArrowLeft') && el.ariaExpanded === String(e.key === 'ArrowLeft') && !el.getAttribute('aria-haspopup')) { el.click(); return true }
    // Beside an entry stand its own buttons.
    const row = el.closest('li,article') ?? el.parentElement
    if ((e.key === 'ArrowRight' || e.key === 'ArrowLeft') && el !== list) {
      const inside = [el.tagName === 'ARTICLE' ? el : null, ...row.querySelectorAll('button,a[href]')].filter(Boolean)
      step(inside, inside.indexOf(el), e.key === 'ArrowRight' ? 1 : -1)
      return true
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End', 'PageUp', 'PageDown'].includes(e.key)) return false
    const articles = feed ? [...feed.querySelectorAll('article')] : [], all = articles.length ? articles : entries(list)
    if (e.key.startsWith('Page')) {
      if (el.tagName !== 'ARTICLE') return false
      // The farthest message that is no more than a page away.
      const way = e.key === 'PageUp' ? -1 : 1, from = el.getBoundingClientRect().top, at = all.indexOf(el)
      let by = way
      while (all[at + by + way] && Math.abs(all[at + by + way].getBoundingClientRect().top - from) < feed.clientHeight * 0.9) by += way
      step(all, at, by)
      return true
    }
    if (e.key === 'Home' || e.key === 'End') { if (feed && el === feed) return false; step(all, e.key === 'Home' ? 0 : all.length, 0); return true }
    const up = e.key === 'ArrowUp', on = all.findIndex(b => b === el || b.parentElement === el.parentElement || b.contains(el))
    step(all, on < 0 ? (up ? all.length : -1) : on, up ? -1 : 1)
    return true
  }

  // Not `innerWidth`: a phone zooms out when something is wider than the page, for a moment also after a turn, and then
  // that one counts the points of the small picture.
  const across = () => document.documentElement.clientWidth
  let width = across()
  // A person who chose larger text in the browser has fewer points across, as if the window were smaller.
  const own = parseFloat(getComputedStyle(document.documentElement).fontSize) / 16 / (parseFloat(document.documentElement.style.fontSize || '100') / 100)
  // A phone held sideways is wide, but far too low for the layout with the lists beside the page.
  const phone = () => asks.coarse.matches && Math.min(screen.width, screen.height) < 500
  const wide = () => Math.min(Math.round(across() / own), phone() ? 719 : Infinity)
  const sized = () => tell({ Sized: { width: wide(), ...wishes() } })
  addEventListener('resize', () => { if (across() !== width) { width = across(); sized() } })
  for (const m of Object.values(asks)) m.addEventListener('change', sized)
  past.steps({
    covered: () => !!root.querySelector(LAYERS),
    close: () => { const top = [...root.querySelectorAll(LAYERS)].at(-1); if (top) act(top, DISMISS) },
    went: path => tell({ Went: { path } }),
  })
  addEventListener('storage', e => { if (e.key?.startsWith('g.')) tell({ Kept: { key: e.key.slice(2), value: e.newValue ?? '' } }) })
  addEventListener('offline', () => tell({ Network: { up: false } }))
  addEventListener('online', () => tell({ Network: { up: true } }))
  addEventListener('focus', sight)
  // The person or the browser took the screen back.
  // The browser takes the lock away with the page.
  document.addEventListener('visibilitychange', () => { if (bright && !document.hidden) light() })
  document.addEventListener('fullscreenchange', () => { if (whole && !document.fullscreenElement) { whole = false; tell({ Whole: { on: false } }) } })
  addEventListener('blur', sight)
  document.addEventListener('visibilitychange', () => { sight(); if (!document.hidden) tell({ Network: { up: navigator.onLine } }) })

  // ---- start -------------------------------------------------------------------------------
  try {
    // A tab that was duplicated has a copy, while the page that wrote it is still open.
    const gone = sessionStorage.getItem('gone')
    sessionStorage.removeItem('gone')
    if (!gone) for (const key of Object.keys(sessionStorage)) if (key.startsWith('g.')) sessionStorage.removeItem(key)
    addEventListener('pagehide', () => sessionStorage.setItem('gone', 'yes'))
    // Back and forward can bring a page to life again.
    addEventListener('pageshow', e => { if (e.persisted) sessionStorage.removeItem('gone') })
  } catch {}
  function saved() {
    const all = []
    try { for (const shelf of [localStorage, sessionStorage]) for (const [key, value] of Object.entries(shelf)) if (key.startsWith('g.')) all.push({ key: key.slice(2), value }) } catch {}
    return all
  }
  // How far this clock is ahead of UTC, and every time it was or will be put forward or back.
  function clock() {
    const ahead = ms => -new Date(ms).getTimezoneOffset(), month = 30 * 86_400_000, end = Date.now() + 36 * month
    let at = Date.UTC(2015, 0), now = ahead(at)
    const zone_min = now, turns = []
    for (; at < end; at += month) {
      if (ahead(at + month) === now) continue
      let old = at, next = at + month
      while (next - old > 60_000) { const mid = old + Math.floor((next - old) / 120_000) * 60_000; if (ahead(mid) === now) old = mid; else next = mid }
      now = ahead(next)
      turns.push({ from_ms: next, min: now })
    }
    return { zone_min, turns }
  }
  function birth(crashed) {
    const [p, n] = put(JSON.stringify({
      // As far as a number goes in JSON.
      seed: Number(crypto.getRandomValues(new BigUint64Array(1))[0] >> 11n),
      now_ms: Date.now(),
      ...clock(),
      width: wide(),
      ...wishes(),
      language: navigator.languages.find(l => /^(de|en)(-|$)/i.test(l)) ?? 'en',
      saved: saved(),
      path: here(),
      home: location.origin,
      system,
      browser: true,
      passkeys: !!globalThis.PublicKeyCredential,
      shares: !!navigator.share,
      scans: scans(),
      watches: watches(),
      dropper: 'EyeDropper' in window, bright: matchMedia('(dynamic-range: high)').matches && CSS.supports('dynamic-range-limit', 'standard'),
      screens: !!navigator.mediaDevices?.getDisplayMedia,
      fills: !!document.fullscreenEnabled,
      apart: windows(),
      may: theNotices.may(),
      crashed,
      in_call: theCall.runs(),
      ...begin,
    }))
    handle = x.app_begin(p, n)
    if (!handle) throw Error('the client did not start')
    born = Date.now()
    dead = false
    turn(() => 2)
    if (!navigator.onLine) tell({ Network: { up: false } })
    theNotices.front(!document.hidden && document.hasFocus())
  }
  /** A new client in the same page. It shows an error where the old one broke, and everything else. */
  async function revive() {
    hang()
    for (const timer of timers.values()) clearTimeout(timer)
    timers.clear()
    queue.length = pad = room = 0
    x = await awake()
    nodes.length = 2
    opener = null
    root.replaceChildren()
    theHands.watch([])
    birth(true)
    again?.(tell)
  }
  const theHands = hands({ root, act, wants, slides, tell, context: (target, at) => context(target, at), opened: () => !!root.querySelector(LAYERS) })
  birth(false)
  document.getElementById('splash')?.remove()
  // The server may have another version by the time somebody joins a call.
  if (globalThis.requestIdleCallback) requestIdleCallback(theCall.prepare, { timeout: IDLE_WITHIN }); else setTimeout(theCall.prepare, IDLE_WITHIN / 2)
  return {
    tell, act, nodes, get memory() { return x.memory },
    /** For modules with more exports than the client: read a text, or write one and paint. */
    read: name => text.decode(take((p, n) => x[name](handle, p, n))),
    write: (name, s) => turn(() => { const [p, n] = put(s); return x[name](handle, p, n) }),
  }
}

/** The picture at most `side` wide and high, upright. Fails with one that the browser cannot read. */
async function smaller(file, side, quality) {
  const picture = await createImageBitmap(file), scale = Math.min(1, side / Math.max(picture.width, picture.height))
  const c = Object.assign(document.createElement('canvas'), { width: Math.round(picture.width * scale), height: Math.round(picture.height * scale) })
  c.getContext('2d').drawImage(picture, 0, 0, c.width, c.height)
  // Only a PNG can be clear in places, which JPEG shows black.
  const blob = await new Promise(ok => c.toBlob(ok, file.type === 'image/png' ? 'image/webp' : 'image/jpeg', quality))
  return blob && new File([blob], `${file.name.replace(/\.\w+$/, '')}.${blob.type.slice(6).replace('jpeg', 'jpg')}`, { type: blob.type })
}
