// The browser's side of the client: loads the Wasm module, turns its patches into elements, its
// effects into requests, and what a person does into events. It knows the vocabulary of
// `view/node.blood` and nothing about the app.

import { calls } from './call.js'

// By `Kind.code`.
const TAGS = [
  '', '', 'div', 'div', 'nav', 'main', 'aside', 'section',
  'div', 'article', 'h2', 'ul', 'li', 'p', 'pre', 'blockquote',
  'strong', 'em', 's', 'code', 'a', 'button', 'button', 'img', 'time',
  'svg', 'button', 'img', 'video', 'form', 'input', 'textarea', 'label',
  'dialog', 'div', 'div', 'div',
]
const FEED = 8, LINK = 20, MENTION = 21, SPOILER = 22, EMOJI = 23, TIME = 24, ICON = 25, BUTTON = 26, IMAGE = 27,
  VIDEO = 28, FORM = 29, FIELD = 30, AREA = 31, PICK = 32, DIALOG = 33, MENU = 34, STATUS = 35, ALERT = 36
// By the place in `EVENTS`.
const PRESS = 0, INPUT = 1, SUBMIT = 2, CONTEXT = 3, FILES = 4, DISMISS = 5, OLDER = 6, NEWER = 7, CANCEL = 8
const DISABLED = 1, SELECTED = 2, EXPANDED = 4, SECRET = 8, AUTOFOCUS = 16, SENDS = 32, INVALID = 64, BUSY = 128,
  SHOWN = 256, STICKY = 512, QUIET = 1024

const SVG = 'http://www.w3.org/2000/svg'
const FOCUSABLE = 'button:not(:disabled),a[href],input:not(:disabled),textarea:not(:disabled),[tabindex]'
const text = new TextDecoder(), bytes = new TextEncoder()

/** Starts the client in `root`. `carry` replaces effects by name, for tests and pictures. */
export async function start(root, wasm, { carry = {}, begin = {} } = {}) {
  const { instance } = await WebAssembly.instantiateStreaming(fetch(wasm), {})
  const x = instance.exports
  x.__wasm_call_ctors?.()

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
  let point = null // where the pointer asked for a menu

  function create(kind, id) {
    if (kind === ICON) {
      const el = document.createElementNS(SVG, 'svg')
      el.append(document.createElementNS(SVG, 'use'))
      el.setAttribute('aria-hidden', 'true')
      return Object.assign(el, { _id: id, _kind: kind })
    }
    const el = Object.assign(document.createElement(TAGS[kind]), { _id: id, _kind: kind })
    switch (kind) {
      case FEED:
        el.role = 'feed'; el.tabIndex = 0
        el.addEventListener('scroll', () => scrolled(el), { passive: true })
        rows.observe(el)
        break
      case 9: el.tabIndex = -1; break
      case BUTTON: case MENTION: case SPOILER: el.type = 'button'; break
      case LINK: el.target = '_blank'; el.rel = 'noopener noreferrer'; break
      case IMAGE: el.decoding = 'async'; break
      case VIDEO: el.autoplay = el.muted = el.playsInline = true; break
      case FORM: el.noValidate = true; break
      case AREA: el.rows = 1; break
      case PICK: {
        const input = el._input = document.createElement('input')
        input.type = 'file'; input.multiple = true
        el.append(input)
        break
      }
      case MENU: el.role = 'menu'; el.popover = 'manual'; el.tabIndex = -1; break
      case STATUS: el.role = 'status'; break
      case ALERT: el.role = 'alert'; break
    }
    return el
  }

  const attr = (el, name, on, value = 'true') => { on ? el.setAttribute(name, value) : el.removeAttribute(name) }

  function flags(el, f, fresh) {
    const target = el._input ?? el
    if ('disabled' in target) target.disabled = !!(f & DISABLED)
    attr(el, 'aria-hidden', f & QUIET || el._kind === ICON)
    attr(el, 'aria-busy', f & BUSY)
    if (el._kind === BUTTON) {
      attr(el, 'aria-current', f & SELECTED)
      attr(el, 'aria-expanded', f & EXPANDED)
      el.type = f & SENDS ? 'submit' : 'button'
    } else if (el._kind === SPOILER) attr(el, 'data-shown', f & SHOWN)
    else if (el._kind === FIELD) { el.type = f & SECRET ? 'password' : 'text' }
    else if (el._kind === FEED && f & STICKY && fresh) stay = el
    if (el._kind === FIELD || el._kind === AREA) attr(el, 'aria-invalid', f & INVALID)
    if (f & AUTOFOCUS && fresh) wanted = el
  }

  function label(el, s) {
    if (el._kind === IMAGE || el._kind === EMOJI) { el.alt = s; return }
    if (el._kind === TIME) { el.title = s; return }
    const target = el._input ?? el
    attr(target, 'aria-label', s, s)
    // A control without words shows its name on hover.
    if (el._kind === BUTTON || el._kind === PICK) el.title = s
  }

  let wanted = null // takes the focus after this patch
  function apply(patch) {
    const data = new DataView(patch.buffer, patch.byteOffset, patch.byteLength)
    const open = [], layers = []
    let at = 0
    const u32 = () => { const v = data.getUint32(at, true); at += 4; return v }
    const str = () => { const n = u32(), s = text.decode(patch.subarray(at, at + n)); at += n; return s }
    for (;;) {
      const op = patch[at++]
      if (op === 0) break
      const id = u32(), el = nodes[id]
      switch (op) {
        case 1: {
          const kind = patch[at++], look = str(), made = nodes[id] = create(kind, id)
          if (look) made.setAttribute('class', look)
          if (kind === DIALOG || kind === MENU) layers.push(made)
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
          else if (el._kind === ICON) el.firstChild.setAttribute('href', `#i-${s}`)
          // Writing the same value again would move the cursor and break input methods.
          else if (el.value !== s) { el.value = s; grow(el) }
          break
        }
        case 7: attr(el, 'class', 1, str()); break
        case 8: flags(el, u32(), el._fresh); break
        case 9: { const s = str(); if (el._kind === LINK) attr(el, 'href', s, s); else el.src = s; break }
        case 10: label(el, str()); break
        case 11: { const s = str(); if (el._kind === AREA) el.placeholder = s; else attr(el, 'aria-description', s, s); break }
        case 12: {
          const s = str()
          el.autocomplete = el.name = s
          if (s === 'email') { el.inputMode = 'email'; el.autocomplete = 'username' }
          if (s === 'email' || s === 'nickname') { el.autocapitalize = 'none'; el.spellcheck = false }
          break
        }
        case 13: el._on = u32(); break
        case 14: size(el, u32(), u32()); break
        default: throw Error(`unknown patch operation ${op}`)
      }
    }
    for (const el of layers) if (el.isConnected) show(el)
  }

  function size(el, w, h) {
    if (el._kind === FEED) { el._more = [w, h]; return }
    if (el._kind === IMAGE || el._kind === VIDEO || el._kind === ICON || el._kind === EMOJI) { attr(el, 'width', 1, w); attr(el, 'height', 1, h) }
    // Looks with a fixed size say it as the least size too.
    else { el.style.width = el.style.minWidth = `${w}px`; el.style.height = el.style.minHeight = `${h}px` }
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
    let best = 0
    for (let cols = 1; cols <= Math.min(5, n); cols++) {
      const rows = Math.ceil(n / cols)
      best = Math.max(best, Math.min((w - (cols - 1) * gap) / cols, (h - (rows - 1) * gap) / rows * 16 / 9))
    }
    el.style.setProperty('--tile', `${Math.floor(best * 100) / 100}px`)
  }
  const boxes = new ResizeObserver(all => { for (const { target } of all) fit(target) })
  function tiles() {
    for (const el of root.querySelectorAll('[class$="-tiles"]')) {
      if (!el._fits) { el._fits = true; boxes.observe(el) }
      if (el._count !== el.childElementCount) { el._count = el.childElementCount; fit(el) }
    }
  }

  // ---- layers ------------------------------------------------------------------------------
  function show(el) {
    el._opener = opener
    if (el._kind === DIALOG) {
      el.showModal()
      return
    }
    for (const b of el.querySelectorAll('button')) b.role = 'menuitem'
    if (innerWidth < 720) el.dataset.sheet = ''
    el.showPopover()
    if (innerWidth >= 720) {
      const box = el.getBoundingClientRect(), at = opener?.isConnected ? opener.getBoundingClientRect() : { left: 8, right: 8, top: 8, bottom: 8 }
      let left = point ? point[0] : at.left, top = point ? point[1] : at.bottom + 4
      if (!point && left + box.width > innerWidth - 8) left = at.right - box.width
      if (top + box.height > innerHeight - 8) top = point ? innerHeight - 8 - box.height : at.top - 4 - box.height
      el.style.left = `${Math.max(8, Math.min(left, innerWidth - 8 - box.width))}px`
      el.style.top = `${Math.max(8, top)}px`
    }
    point = null
    wanted = el.querySelector('button')
  }

  // ---- focus -------------------------------------------------------------------------------
  // A patch may remove or move the element that has the focus. `before` remembers where it was.
  function before() {
    const el = document.activeElement
    if (!el || el === document.body || !root.contains(el)) return null
    const near = []
    for (let up = el; up && up !== root; up = up.parentNode) near.push(up.nextElementSibling, up.previousElementSibling, up.parentNode)
    const range = el.selectionStart === undefined || el.selectionStart === null ? null : [el.selectionStart, el.selectionEnd]
    return { el, near, range, layer: el.closest('dialog,[role=menu]') }
  }
  const usable = el => el?.isConnected && !el.disabled && el.getClientRects().length > 0

  function refocus(was) {
    const goal = wanted
    wanted = null
    if (usable(goal)) { goal.focus({ preventScroll: goal._kind !== AREA }); if (goal._kind === AREA) goal.setSelectionRange(goal.value.length, goal.value.length); return }
    if (!was || document.activeElement !== document.body && document.activeElement !== null && document.activeElement !== was.layer) return
    if (usable(was.el)) {
      was.el.focus({ preventScroll: true })
      if (was.range) was.el.setSelectionRange(...was.range)
      return
    }
    if (was.layer && !was.layer.isConnected && usable(was.layer._opener)) { was.layer._opener.focus({ preventScroll: true }); return }
    for (const el of was.near) {
      if (!usable(el)) continue
      const hit = el.matches(FOCUSABLE) ? el : el.querySelector(FOCUSABLE)
      if (usable(hit)) { hit.focus({ preventScroll: true }); return }
    }
  }

  // ---- the feed ----------------------------------------------------------------------------
  const NEAR = 800
  let stay = null // the feed, while it is scrolled to its end
  const feed = () => root.querySelector('[role=feed]')
  const atEnd = el => el.scrollHeight - el.scrollTop - el.clientHeight < 40
  // A font that arrives late or a wider window changes the height of rows without any patch.
  const rows = new ResizeObserver(() => { if (stay?.isConnected) stay.scrollTop = stay.scrollHeight })

  function scrolled(el) {
    const end = atEnd(el) && !el._more?.[1]
    stay = end ? el : null
    el.parentNode?.toggleAttribute('data-away', !end)
    ask(el)
  }
  // Asks for more rows near an end, once per state of the list.
  function ask(el) {
    const side = el.scrollTop < NEAR ? OLDER : el.scrollHeight - el.scrollTop - el.clientHeight < NEAR ? NEWER : 0
    if (!side || !(el._on >> side & 1)) return
    const state = `${side} ${el.firstChild?._id} ${el.lastChild?._id} ${el.childElementCount} ${el.firstChild?.textContent.length} ${el._more}`
    if (el._asked === state) return
    el._asked = state
    queueMicrotask(() => { if (el.isConnected) act(el, side) })
  }
  // The rows in sight, so that at least one of them can hold its place after the patch. The
  // first one is the last choice: it may be the row at the start of the list, or lose its day line,
  // when older rows arrive.
  function anchor(el) {
    if (!el || stay === el) return null
    const top = el.getBoundingClientRect().top, rows = el.children, held = []
    let lo = 0, hi = rows.length
    while (lo < hi) { const mid = lo + hi >> 1; if (rows[mid].getBoundingClientRect().bottom <= top) lo = mid + 1; else hi = mid }
    if (!lo && rows.length > 1) lo = 1
    for (let i = lo; i < rows.length && held.length < 12; i++) held.push([rows[i], rows[i].getBoundingClientRect().top])
    if (held[1]?.[1] < el.getBoundingClientRect().bottom) held.push(held.shift())
    return held
  }
  function hold(el, held) {
    if (!el?.isConnected) return
    for (const row of el.children) if (!row._seen) { row._seen = true; rows.observe(row) }
    if (stay === el) el.scrollTop = el.scrollHeight
    else for (const [row, top] of held ?? []) if (row.isConnected) { el.scrollTop += row.getBoundingClientRect().top - top; break }
  }

  // ---- turns -------------------------------------------------------------------------------
  let busy = false
  const queue = []
  /** Runs one call into the module, then its patch and its effects. */
  function turn(call) {
    queue.push(call)
    if (busy) return
    busy = true
    try { while (queue.length) once(queue.shift()) } catch (error) { stop(error) } finally { busy = false }
  }
  function once(call) {
    const n = call() >>> 0
    if (!n) return
    const list = feed(), held = anchor(list), was = before()
    if (n > 1) apply(take((p, size) => x.app_patch(handle, p, size)))
    tiles()
    const now = feed()
    if (now) {
      hold(now, now === list ? held : null)
      now.parentNode.toggleAttribute('data-away', stay !== now)
      ask(now)
    }
    refocus(was)
    const fx = JSON.parse(text.decode(take((p, size) => x.app_effects(handle, p, size))))
    for (const f of fx) { const [name] = typeof f === 'string' ? [f] : Object.keys(f); effects[name](f[name] ?? {}) }
  }
  const tell = message => turn(() => { const [p, n] = put(JSON.stringify(message)); return x.app_input(handle, Date.now(), p, n) })
  const act = (el, event, s = '') => turn(() => { const [p, n] = put(s); return el._id && nodes[el._id] === el ? x.app_act(handle, Date.now(), el._id, event, p, n) : 0 })
  // After a trap the module's memory is not to be trusted any more.
  let dead = false
  function stop(error) {
    if (dead) return
    dead = true
    console.error(error)
    dispatchEvent(new CustomEvent('gelabber-stopped'))
    location.reload()
  }

  // ---- effects -----------------------------------------------------------------------------
  let socket = null
  const timers = new Map(), files = new Map(), sending = new Map()
  let system = matchMedia('(prefers-color-scheme: dark)'), chosen = null
  const paint = () => {
    const dark = chosen ?? system.matches
    document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    document.querySelector('meta[name=theme-color]')?.setAttribute('content', getComputedStyle(document.documentElement).getPropertyValue('--lr-bg'))
  }
  const hang = () => { if (socket) { socket.onopen = socket.onclose = socket.onmessage = null; socket.close(); socket = null } }
  const effects = {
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
      let status = 0, answer = ''
      try {
        const r = await fetch(path, { method, body: body || undefined, headers: body ? { 'content-type': 'application/json' } : {} })
        answer = await r.text(); status = r.status
      } catch {}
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
      let said = 0
      r.upload.onprogress = e => { if (e.timeStamp - said > 200) { said = e.timeStamp; tell({ Progress: { tag, sent: e.loaded } }) } }
      r.onload = () => done(r.status)
      r.onerror = () => done(0)
      r.open('POST', path)
      r.setRequestHeader('content-type', f.type || 'application/octet-stream')
      r.send(f)
    },
    Forget({ file }) { const r = sending.get(file); if (r) { r.onload = r.onerror = null; r.abort(); sending.delete(file) } files.delete(file) },
    Save({ key, value }) { try { localStorage.setItem(`g.${key}`, value) } catch {} },
    async Copy({ text }) {
      try { await navigator.clipboard.writeText(text) } catch {
        // Without HTTPS there is no clipboard object.
        const t = Object.assign(document.createElement('textarea'), { value: text })
        document.body.append(t); t.select(); document.execCommand('copy'); t.remove()
      }
    },
    Title({ text }) { document.title = text },
    Look({ dark, language }) { chosen = dark ?? null; document.documentElement.lang = language; paint() },
    Newest() { const f = feed(); if (f) { stay = f; f.scrollTop = f.scrollHeight; f.parentNode.removeAttribute('data-away') } },
    Write() { root.querySelector('main textarea')?.focus({ preventScroll: true }) },
    Reload() { location.reload() },
    Call: calls(tell),
    ...carry,
  }

  // ---- events ------------------------------------------------------------------------------
  const wants = (target, event) => { for (let el = target; el && el !== root.parentNode; el = el.parentNode) if (el._on >> event & 1) return el; return null }
  const use = (target, event, s) => { const el = wants(target, event); if (el) act(el, event, s); return !!el }

  root.addEventListener('click', e => {
    const el = wants(e.target, PRESS)
    if (e.target._kind === DIALOG && !el) {
      const b = e.target.getBoundingClientRect()
      if (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom) act(e.target, DISMISS)
      return
    }
    // A button that sends its form speaks through `submit`.
    if (!el || el.disabled || el.type === 'submit') return
    opener = el
    act(el, PRESS)
  })
  root.addEventListener('submit', e => { e.preventDefault(); if (!e.submitter?.disabled) use(e.target, SUBMIT) })
  root.addEventListener('input', e => { if (e.target.type !== 'file') { grow(e.target); use(e.target, INPUT, e.target.value) } })

  let named = 0
  function give(target, list) {
    if (!list?.length || !wants(target, FILES)) return false
    use(target, FILES, JSON.stringify([...list].map(f => {
      const file = `f${++named}`
      files.set(file, f)
      return { file, name: f.name, size: f.size, mime: f.type }
    })))
    return true
  }
  // Whatever is dropped or pasted anywhere on the page belongs to the form that takes files.
  const taker = () => [...root.querySelectorAll('form')].find(f => f._on >> FILES & 1)
  root.addEventListener('change', e => { if (e.target.type === 'file') { give(e.target, e.target.files); e.target.value = '' } })
  root.addEventListener('paste', e => { if (e.clipboardData.files.length && give(taker(), e.clipboardData.files)) e.preventDefault() })
  root.addEventListener('dragover', e => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); taker()?.setAttribute('data-drop', '') } })
  root.addEventListener('dragleave', e => { if (!e.relatedTarget) taker()?.removeAttribute('data-drop') })
  root.addEventListener('drop', e => { if (e.dataTransfer.files.length) { e.preventDefault(); taker()?.removeAttribute('data-drop'); give(taker(), e.dataTransfer.files) } })

  // Menus of a message. The browser's own menu stays for selected text, links and fields.
  let held = false, press = null, late = 0
  const context = (target, at) => {
    const el = wants(target, CONTEXT)
    if (!el) return false
    opener = el; point = at
    act(el, CONTEXT)
    return true
  }
  addEventListener('pointerdown', e => {
    held = true
    const menu = root.querySelector('[role=menu]')
    if (menu && !menu.contains(e.target) && !menu._opener?.contains(e.target)) act(menu, DISMISS)
    if (e.pointerType !== 'touch') return
    const { target, clientX, clientY } = e
    // iOS sends no `contextmenu` for a long press.
    press = { clientX, clientY, timer: setTimeout(() => { press = null; if (context(target, null)) late = Date.now() }, 500) }
  }, true)
  const letGo = () => { held = false; clearTimeout(press?.timer); press = null }
  addEventListener('pointermove', e => { if (press && Math.hypot(e.clientX - press.clientX, e.clientY - press.clientY) > 10) { clearTimeout(press.timer); press = null } }, true)
  addEventListener('pointerup', letGo, true)
  addEventListener('pointercancel', letGo, true)
  // The finger that opened a menu must not press what is now under it.
  addEventListener('click', e => { if (Date.now() - late < 400) { e.preventDefault(); e.stopPropagation(); late = 0 } }, true)
  root.addEventListener('contextmenu', e => {
    if (late && Date.now() - late < 1000) { e.preventDefault(); return }
    if (e.target.closest('a,input,textarea') || !getSelection().isCollapsed || !wants(e.target, CONTEXT)) return
    e.preventDefault()
    if (e.pointerType === 'touch') { clearTimeout(press?.timer); press = null }
    const keyboard = e.button !== 2 && e.pointerType !== 'touch', at = keyboard || e.pointerType === 'touch' ? null : [e.clientX, e.clientY]
    // The button is still down here, and its release would press the item under it.
    if (held && !keyboard && e.pointerType !== 'touch') addEventListener('pointerup', () => setTimeout(() => context(e.target, at)), { once: true })
    else { context(e.target, at); if (e.pointerType === 'touch') late = Date.now() }
  })

  root.addEventListener('cancel', e => { if (e.target._kind === DIALOG) { e.preventDefault(); act(e.target, DISMISS) } }, true)

  const step = (list, from, by) => list[Math.max(0, Math.min(list.length - 1, from + by))]?.focus()
  root.addEventListener('keydown', e => {
    if (e.isComposing || e.keyCode === 229) return
    const el = e.target, menu = el.closest?.('[role=menu]')
    if (menu) {
      const items = [...menu.querySelectorAll('button')], at = items.indexOf(document.activeElement)
      if (e.key === 'ArrowDown') step(items, at, at === items.length - 1 ? -at : 1)
      else if (e.key === 'ArrowUp') step(items, at, at <= 0 ? items.length : -1)
      else if (e.key === 'Home') step(items, 0, 0)
      else if (e.key === 'End') step(items, items.length, 0)
      else if (e.key === 'Escape' || e.key === 'Tab') act(menu, DISMISS)
      else if (e.key.length === 1 && e.key !== ' ') items.slice(at + 1).concat(items).find(b => b.textContent.trim().toLowerCase().startsWith(e.key.toLowerCase()))?.focus()
      else return
      e.preventDefault()
      return
    }
    if (el.tagName === 'TEXTAREA') {
      // On a phone Enter breaks the line and the button sends.
      if (e.key === 'Enter' && !e.shiftKey && !matchMedia('(pointer: coarse)').matches) { e.preventDefault(); el.form?.requestSubmit() }
      else if (e.key === 'Escape' && use(el, CANCEL)) e.preventDefault()
      return
    }
    const list = el.closest?.('[role=feed]')
    if (list && (e.key === 'ArrowDown' || e.key === 'ArrowUp') && (el === list || el.tagName === 'ARTICLE')) {
      const rows = [...list.querySelectorAll('article')]
      const at = el === list ? (e.key === 'ArrowUp' ? rows.length : -1) : rows.indexOf(el)
      step(rows, at, e.key === 'ArrowDown' ? 1 : -1)
      e.preventDefault()
    } else if (el.tagName === 'ARTICLE' && e.key === 'Enter') { context(el, null); e.preventDefault() }
    else if (e.key === 'F6') {
      const panes = [...root.querySelectorAll('nav,main,aside')], at = panes.findIndex(p => p.contains(el))
      const next = panes.at((at + (e.shiftKey ? -1 : 1) + panes.length) % panes.length)
      next?.querySelector(FOCUSABLE)?.focus()
      e.preventDefault()
    } else {
      const nav = el.closest?.('nav')
      if (nav && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
        const items = [...nav.querySelectorAll('button')]
        step(items, items.indexOf(el), e.key === 'ArrowDown' ? 1 : -1)
        e.preventDefault()
      }
    }
  })

  const coarse = matchMedia('(pointer: coarse)')
  let width = innerWidth
  const sized = () => tell({ Sized: { width: innerWidth, coarse: coarse.matches, dark: system.matches } })
  addEventListener('resize', () => { if (innerWidth !== width) { width = innerWidth; sized() } })
  coarse.addEventListener('change', sized)
  system.addEventListener('change', () => { paint(); sized() })
  addEventListener('online', () => tell({ Network: { up: true } }))
  document.addEventListener('visibilitychange', () => { if (!document.hidden) tell({ Network: { up: true } }) })

  // ---- start -------------------------------------------------------------------------------
  const saved = []
  try { for (const [key, value] of Object.entries(localStorage)) if (key.startsWith('g.')) saved.push({ key: key.slice(2), value }) } catch {}
  const [p, n] = put(JSON.stringify({
    // As far as a number goes in JSON.
    seed: Number(crypto.getRandomValues(new BigUint64Array(1))[0] >> 11n),
    now_ms: Date.now(), zone_min: -new Date().getTimezoneOffset(), width, coarse: coarse.matches,
    dark: system.matches, language: navigator.language, saved, ...begin,
  }))
  const handle = x.app_begin(p, n)
  if (!handle) throw Error('the client did not start')
  turn(() => 2)
  return {
    tell, act, nodes, memory: x.memory,
    /** For modules with more exports than the client: read a text, or write one and paint. */
    read: name => text.decode(take((p, n) => x[name](handle, p, n))),
    write: (name, s) => turn(() => { const [p, n] = put(s); return x[name](handle, p, n) }),
  }
}
