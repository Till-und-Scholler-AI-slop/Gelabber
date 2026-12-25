// What a hand does beyond a click: rest on a control, drag, resize, move the page aside, hold down.
import { off } from './dom.js'
import { alone, ios } from './install.js'

const INPUT = 1, CANCEL = 8, SETTLE = 9, DROP = 10, EDGE = 14, HOLD = 16, FREE = 17, KEY = 20, ZOOM = 25, PAN = 26, CORNER = 27
const GRIP = 45, AWAY = 40

export function hands({ root, act, wants, opened, slides, tell }) {
  // ---- tooltips ----------------------------------------------------------------------------
  const tip = Object.assign(document.createElement('div'), { id: 'tip', popover: 'manual' })
  tip.setAttribute('aria-hidden', 'true')
  document.body.append(tip)
  let shown = null, timer = 0, left = 0
  // Whether the last thing done was a key: focus that the page moves after a tap or a click asks for no words.
  let keyed = false
  /** The control or the cut text around `el` that has something to say, and what. */
  function told(el) {
    for (; el && el !== root; el = el.parentElement) {
      const name = el.getAttribute('aria-label'), silent = name && !el.textContent.trim()
      const [text, keys] = el._tip ?? ['', '']
      // A crown or a bar is no control, and has something to say all the same.
      if (text || el.matches('button,a,label,[role=separator]') && (keys || silent)) return [el, silent && name !== text ? name : '', text, keys]
      if (el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).textOverflow === 'ellipsis' && el.textContent) return [el, '', el.textContent, '']
      if (el.matches('button,a')) return null
    }
    return null
  }
  function hide() {
    clearTimeout(timer); timer = 0
    if (shown) { shown = null; left = Date.now(); tip.hidePopover() }
  }
  function show([el, name, text, keys]) {
    if (!el.isConnected || opened() && !el.closest('dialog')) return
    shown = el
    const line = (cls, s) => { const p = document.createElement('p'); p.className = cls; p.textContent = s; return p }
    const lines = text ? text.split('\n') : []
    if (!name && lines.length > 1) name = lines.shift()
    tip.replaceChildren(...(name ? [line('tip-name', name)] : []), ...lines.map(s => line(name ? 'tip-more' : 'tip-name', s)))
    if (keys) { const k = document.createElement('kbd'); k.textContent = keys; (tip.firstChild ?? tip).append(k) }
    tip.hidePopover(); tip.showPopover()
    const at = el.getBoundingClientRect(), box = tip.getBoundingClientRect(), rail = el.closest('.rail')
    let x = rail ? at.right + 8 : at.left + at.width / 2 - box.width / 2, y = rail ? at.top + at.height / 2 - box.height / 2 : at.bottom + 6
    if (y + box.height > innerHeight - 4) y = at.top - 6 - box.height
    tip.style.left = `${Math.max(4, Math.min(x, innerWidth - 4 - box.width))}px`
    tip.style.top = `${Math.max(4, y)}px`
  }
  root.addEventListener('pointerover', e => {
    if (e.pointerType !== 'mouse' || e.buttons) return
    const found = told(e.target)
    if (found?.[0] === shown) return
    hide()
    if (found) timer = setTimeout(show, Date.now() - left < 400 ? 0 : found[0].closest('.rail') ? 200 : 500, found)
  })
  root.addEventListener('pointerleave', hide)
  addEventListener('pointerdown', () => { keyed = false; hide() }, true)
  addEventListener('scroll', hide, true)
  addEventListener('keydown', () => { keyed = true; hide() }, true)
  root.addEventListener('focusout', hide)
  root.addEventListener('focusin', e => { if (keyed && e.target.matches(':focus-visible')) { const found = told(e.target); if (found?.[0] === e.target) { hide(); show(found) } } })

  // ---- a picture under a frame ---------------------------------------------------------------
  const cutter = e => e.target.closest?.('[role=application]')
  const fingers = new Map()
  const apart = () => { const [a, b] = [...fingers.values()]; return Math.hypot(a.x - b.x, a.y - b.y) }
  root.addEventListener('pointerdown', e => {
    const el = cutter(e)
    if (!el || e.button) return
    fingers.set(e.pointerId, { el, x: e.clientX, y: e.clientY })
    el.setPointerCapture(e.pointerId)
  })
  root.addEventListener('pointermove', e => {
    const f = fingers.get(e.pointerId)
    if (!f) return
    const before = fingers.size > 1 ? apart() : 0, dx = Math.trunc(e.clientX - f.x), dy = Math.trunc(e.clientY - f.y)
    if (!dx && !dy) return
    f.x += dx; f.y += dy
    // Two fingers zoom, and each of them moves half of the way.
    const half = fingers.size > 1 ? 2 : 1
    act(f.el, INPUT, `move ${Math.round(dx / half)} ${Math.round(dy / half)}`)
    if (before) act(f.el, INPUT, `zoom ${Math.round(1000 * apart() / before)}`)
  })
  const lift = e => fingers.delete(e.pointerId)
  root.addEventListener('pointerup', lift)
  root.addEventListener('pointercancel', lift)
  root.addEventListener('wheel', e => {
    const el = cutter(e)
    if (!el) return
    e.preventDefault()
    act(el, INPUT, `zoom ${Math.round(1000 * Math.exp(-e.deltaY / 400))}`)
  }, { passive: false })

  // ---- dragging ----------------------------------------------------------------------------
  const line = Object.assign(document.createElement('div'), { id: 'drop' })
  line.hidden = true
  document.body.append(line)
  let drag = null
  const eat = e => { e.preventDefault(); e.stopPropagation() }
  function goal(x, y) {
    const kind = drag.name.split(':')[0]
    let el = document.elementFromPoint(x, y)
    for (; el && el !== root; el = el.parentElement) if (el._takes?.[0].includes(kind) && el !== drag.el && el._on >> DROP & 1) break
    if (!el || el === root) return null
    const b = el.getBoundingClientRect(), part = (y - b.top) / (b.height || 1)
    return { el, b, at: el._takes[1] && part > .25 && part < .75 ? 'into' : part < .5 ? 'before' : 'after' }
  }
  function move(e) {
    if (!drag) return
    const { x, y } = drag
    if (drag.grip) {
      const { most, step } = drag.el._range
      return act(drag.el, INPUT, String(Math.round(Math.min(most, drag.value + Math.sign(step) * (e.clientX - x) * 16 / parseFloat(getComputedStyle(document.documentElement).fontSize)))))
    }
    if (!drag.ghost) {
      if (Math.hypot(e.clientX - x, e.clientY - y) < 5) return
      const b = drag.el.getBoundingClientRect(), g = drag.ghost = drag.el.cloneNode(true)
      g.id = 'ghost'; g.style.width = `${b.width}px`; g.style.height = `${b.height}px`
      g.setAttribute('aria-hidden', 'true')
      drag.dx = x - b.left; drag.dy = y - b.top
      document.body.append(g)
      document.documentElement.dataset.dragging = ''
    }
    drag.ghost.style.translate = `${e.clientX - drag.dx}px ${e.clientY - drag.dy}px`
    drag.goal?.el.removeAttribute('data-into')
    const g = drag.goal = goal(e.clientX, e.clientY)
    line.hidden = !g || g.at === 'into'
    if (g?.at === 'into') g.el.setAttribute('data-into', '')
    else if (g) Object.assign(line.style, { left: `${g.b.left}px`, width: `${g.b.width}px`, top: `${(g.at === 'before' ? g.b.top : g.b.bottom) - 1}px` })
    let pane = document.elementFromPoint(e.clientX, e.clientY)
    while (pane && !(pane.scrollHeight > pane.clientHeight && getComputedStyle(pane).overflowY === 'auto')) pane = pane.parentElement
    if (pane) { const b = pane.getBoundingClientRect(); if (e.clientY < b.top + 24) pane.scrollTop -= 12; else if (e.clientY > b.bottom - 24) pane.scrollTop += 12 }
  }
  function drop(done) {
    const d = drag
    drag = null
    if (!d) return
    delete document.documentElement.dataset.resizing
    if (d.grip && d.el.isConnected) act(d.el, SETTLE, String(d.el._range.value))
    if (!d.ghost) return
    d.ghost.remove(); line.hidden = true
    d.goal?.el.removeAttribute('data-into')
    delete document.documentElement.dataset.dragging
    // The release would press what was dragged.
    addEventListener('click', eat, { capture: true, once: true })
    setTimeout(() => removeEventListener('click', eat, true))
    if (done && d.goal) act(d.goal.el, DROP, `${d.name} ${d.goal.at}`)
  }
  root.addEventListener('pointerdown', e => {
    if (e.button || e.pointerType === 'touch') return
    const grip = e.target.closest('[role=separator]')
    if (grip?._kind === GRIP) {
      drag = { grip: true, el: grip, x: e.clientX, y: e.clientY, value: grip._range.value }
      document.documentElement.dataset.resizing = ''
      grip.setPointerCapture(e.pointerId)
      return
    }
    const el = e.target.closest('[data-drag]')
    if (el && !e.target.closest('input,textarea')) drag = { el, name: el._drag, x: e.clientX, y: e.clientY }
  })
  addEventListener('pointermove', move)
  addEventListener('pointerup', () => drop(true))
  addEventListener('pointercancel', () => drop(false))
  addEventListener('keydown', e => { if (drag?.ghost && e.key === 'Escape') { eat(e); drop(false) } }, true)
  root.addEventListener('dragstart', e => { if (e.target.closest?.('[data-drag]')) e.preventDefault() })

  // ---- swiping the page --------------------------------------------------------------------
  // With touch events: the browser takes the pointer away as soon as a finger could scroll. A row that
  // follows the finger is in dom.js. In a tab of Safari on iOS the edge belongs to the browser.
  const START = 20, FAR = 60
  let slide = null
  if (!ios || alone()) {
    addEventListener('touchstart', e => {
      const t = e.touches[0]
      // Fingers on a canvas draw.
      slide = e.touches.length === 1 && !opened() && !e.target.closest?.('[data-canvas]') && !(visualViewport?.scale > 1.01) ? { x: t.clientX, y: t.clientY, target: e.target } : null
    }, { passive: true })
    addEventListener('touchend', e => {
      const from = slide, t = e.changedTouches[0]
      slide = null
      if (!from || e.touches.length) return
      const x = t.clientX - from.x, y = t.clientY - from.y
      if (Math.abs(x) <= FAR || Math.abs(x) <= Math.abs(y) || x > 0 && from.x > START) return
      const page = wants(from.target, EDGE)
      if (page && (x > 0 || !slides(from.target, page))) act(page, EDGE, x > 0 ? '1' : '-1')
    }, { passive: true })
    addEventListener('touchcancel', () => { slide = null })
  }

  // ---- holding down ------------------------------------------------------------------------
  let down = null
  // A finger that lets go elsewhere has thought better of it.
  const free = e => {
    const el = down, b = el?.getBoundingClientRect()
    down = null
    if (el) act(el, FREE, e?.type === 'pointercancel' || e?.type === 'pointerup' && (e.clientX < b.left - AWAY || e.clientX > b.right + AWAY || e.clientY < b.top - AWAY || e.clientY > b.bottom + AWAY) ? 'away' : '')
  }
  const hold = el => { if (el && !off(el) && !down) { down = el; act(el, HOLD) } }
  root.addEventListener('pointerdown', e => { if (!e.button) hold(wants(e.target, HOLD)) })
  addEventListener('pointerup', free)
  addEventListener('pointercancel', free)
  addEventListener('blur', free)
  root.addEventListener('keydown', e => { if (!e.repeat && (e.key === ' ' || e.key === 'Enter')) hold(wants(e.target, HOLD)) })
  root.addEventListener('keyup', e => { if (e.key === ' ' || e.key === 'Enter') free() })

  // ---- the keys of a call ------------------------------------------------------------------
  const MOUSE = { 3: 'Mouse4', 4: 'Mouse5' }, ALONE = /^(Control|Shift|Alt|Meta)(Left|Right)$/
  let watched = [], held = '', single = ''
  const press = (e, code) => ({ key: e.key ?? code, code: e.key === 'AltGraph' || e.getModifierState('AltGraph') ? 'AltGraph' : code, ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, meta: e.metaKey })
  const combo = k => [k.ctrl && 'Ctrl', k.alt && 'Alt', k.shift && 'Shift', k.meta && 'Meta', k.code].filter(Boolean).join('+')
  /** The button that takes the next key as its own. A thing on a canvas hears keys as well, but only its own few. */
  const recorder = () => { const el = document.activeElement; return el?.tagName === 'BUTTON' && el._on >> KEY & 1 && !el.dataset.spot ? el : null }
  const letGo = () => { if (held) { const key = held; held = ''; tell({ Held: { key, down: false } }) } }
  function goDown(key, e) {
    if (held || opened() || !watched.includes(key)) return false
    held = key
    if (!ALONE.test(key)) eat(e)
    tell({ Held: { key, down: true } })
    return true
  }
  addEventListener('keydown', e => {
    const el = recorder()
    if (el) {
      if (e.code === 'Tab' && !e.ctrlKey && !e.altKey && !e.metaKey) return
      eat(e)
      single = ALONE.test(e.code) ? e.code : ''
      if (!e.repeat && !single) act(el, KEY, JSON.stringify(press(e, e.code)))
      return
    }
    if (!watched.length) return
    // Held down it repeats, and must not write or scroll meanwhile.
    if (e.repeat) { if (held && held.split('+').at(-1) === e.code) eat(e); return }
    const writes = e.target.matches?.('textarea,input:not([type=range],[type=checkbox])') && !(e.ctrlKey || e.altKey || e.metaKey) && e.key.length === 1
    if (!writes) goDown(ALONE.test(e.code) ? e.code : combo(press(e, e.code)), e)
  }, true)
  addEventListener('keyup', e => {
    const el = recorder()
    if (el && single === e.code) act(el, KEY, JSON.stringify({ key: e.code, code: e.key === 'AltGraph' ? 'AltGraph' : e.code }))
    single = ''
    // Of a combination the first key that goes up ends it. A Mac tells nothing of the others while ⌘ is down.
    if (held && (held.split('+').at(-1) === e.code || held.includes('+') && ALONE.test(e.code))) letGo()
  }, true)
  addEventListener('mousedown', e => {
    const code = MOUSE[e.button], el = recorder()
    if (!code) return
    const k = press(e, code)
    if (el) { eat(e); act(el, KEY, JSON.stringify(k)) } else goDown(combo(k), e)
  }, true)
  // Without this the browser goes back a page.
  for (const name of ['mouseup', 'auxclick']) addEventListener(name, e => {
    const code = MOUSE[e.button]
    if (!code || !watched.some(k => k.endsWith(code)) && !recorder()) return
    eat(e)
    if (held.endsWith(code)) letGo()
  }, true)
  addEventListener('blur', letGo)
  root.addEventListener('focusout', e => { if (e.target._on >> KEY & 1 && e.target.tagName === 'BUTTON' && document.hasFocus()) act(e.target, CANCEL) })

  // ---- an enlarged picture -----------------------------------------------------------------
  const STEP = 25
  let rest = 0 // of a pinch, which moves by less than a percent
  const zoom = (el, percent, x, y) => {
    const b = el.getBoundingClientRect(), whole = Math.round(rest += percent)
    if (!whole) return
    rest -= whole
    act(el, ZOOM, `${whole} ${Math.round((x - b.left) / b.width * 10000)} ${Math.round((y - b.top) / b.height * 10000)}`)
  }
  const pan = (el, dx, dy) => act(el, PAN, `${Math.round(dx / el.clientWidth * 10000)} ${Math.round(dy / el.clientHeight * 10000)}`)
  root.addEventListener('wheel', e => {
    if (!e.ctrlKey && !e.metaKey) return
    const el = wants(e.target, ZOOM)
    if (!el) return
    e.preventDefault()
    // Fingers on a trackpad send many small turns, a wheel few large ones.
    const wheel = e.deltaMode || Math.abs(e.deltaY) >= 40
    zoom(el, wheel ? -Math.sign(e.deltaY) * STEP : el._zoom[0] * (Math.exp(-e.deltaY / 100) - 1), e.clientX, e.clientY)
  }, { passive: false })
  const touches = new Map()
  let pulled = null
  root.addEventListener('pointerdown', e => {
    const el = !e.button && wants(e.target, PAN)
    if (!el) return
    if (e.pointerType === 'touch') touches.set(e.pointerId, { x: e.clientX, y: e.clientY })
    pulled = el
    if (e.pointerType !== 'touch') touches.clear()
  })
  addEventListener('pointermove', e => {
    if (!pulled?.isConnected) return
    if (e.pointerType !== 'touch') { if (e.buttons & 1 && pulled._zoom?.[0] > 100) pan(pulled, e.movementX, e.movementY); return }
    const was = touches.get(e.pointerId)
    if (!was) return
    const other = [...touches].find(([id]) => id !== e.pointerId)?.[1], now = { x: e.clientX, y: e.clientY }
    touches.set(e.pointerId, now)
    if (!other) { if (pulled._zoom?.[0] > 100 && pulled.closest('main[class^=cover]')) pan(pulled, now.x - was.x, now.y - was.y); return }
    const far = p => Math.hypot(p.x - other.x, p.y - other.y)
    zoom(pulled, pulled._zoom[0] * (far(now) / (far(was) || 1) - 1), (now.x + other.x) / 2, (now.y + other.y) / 2)
    // Each of the two fingers moves the middle between them by half of its own way.
    pan(pulled, (now.x - was.x) / 2, (now.y - was.y) / 2)
  })
  const loose = e => { touches.delete(e.pointerId); if (!touches.size) pulled = null }
  addEventListener('pointerup', loose)
  addEventListener('pointercancel', loose)

  // ---- a view that sticks to a corner ------------------------------------------------------
  const GLIDE = 180
  let flown = null, stood = null
  root.addEventListener('pointerdown', e => {
    const el = !e.button && wants(e.target, CORNER)
    if (el && !e.target.closest('button,a,input,dialog')) flown = { el, x: e.clientX, y: e.clientY }
  })
  addEventListener('pointermove', e => {
    if (!flown) return
    const dx = e.clientX - flown.x, dy = e.clientY - flown.y
    if (!flown.goes && Math.hypot(dx, dy) < 4) return
    // What still moves by itself would win over the hand.
    if (!flown.goes) for (const a of flown.el.getAnimations()) a.cancel()
    flown.goes = true
    flown.el.style.translate = `${dx}px ${dy}px`
  })
  const land = done => {
    const f = flown
    flown = null
    if (!f?.goes) return
    addEventListener('click', eat, { capture: true, once: true })
    setTimeout(() => removeEventListener('click', eat, true))
    const b = f.el.getBoundingClientRect(), pane = f.el.parentElement.getBoundingClientRect()
    f.el.style.translate = ''
    const home = f.el.offsetParent.getBoundingClientRect()
    stood = { el: f.el, x: b.left - home.left, y: b.top - home.top }
    const at = `${b.top + b.height / 2 < pane.top + pane.height / 2 ? 'Top' : 'Bottom'}${b.left + b.width / 2 < pane.left + pane.width / 2 ? 'Left' : 'Right'}`
    if (done) act(f.el, CORNER, at)
    glide()
  }
  addEventListener('pointerup', () => land(true))
  addEventListener('pointercancel', () => land(false))
  /** From where the view stood to where it stands now. Its place is the one in the layout: while it glides it is
   * seen somewhere else, and that must not count as one. */
  function glide() {
    const el = root.querySelector('[data-corner]')
    if (!el || flown?.goes) return
    const was = stood, x = el.offsetLeft, y = el.offsetTop
    stood = { el, x, y }
    if (was?.el !== el || document.documentElement.hasAttribute('data-still')) return
    const dx = was.x - x, dy = was.y - y
    if (Math.hypot(dx, dy) > 1) el.animate([{ translate: `${dx}px ${dy}px` }, { translate: '0px' }], { duration: GLIDE, easing: 'ease-out' })
  }

  // ---- resting -----------------------------------------------------------------------------
  // Controls over a large picture go when nobody moves, and the pointer with them.
  const REST = 3000
  let covered = false, idle = 0, spot = ''
  function wake() {
    clearTimeout(idle)
    document.documentElement.removeAttribute('data-rests')
    if (covered) idle = setTimeout(() => document.documentElement.setAttribute('data-rests', ''), REST)
  }
  // A browser also sends a move when something else comes to lie under a pointer that stands still.
  addEventListener('pointermove', e => { const at = `${e.clientX} ${e.clientY}`; if (at !== spot) { spot = at; wake() } }, true)
  for (const name of ['pointerdown', 'keydown', 'focusin']) addEventListener(name, wake, true)

  return {
    /** The keys of a call that count now. */
    watch(keys) { letGo(); watched = keys },
    /** After every change of the page. */
    look() {
      glide()
      const now = !!root.querySelector('main[class^=cover]')
      if (now !== covered) { covered = now; wake() }
    },
  }
}
