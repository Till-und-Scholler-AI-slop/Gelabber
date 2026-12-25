// The surface that a person draws on. It tells what the pointer does as the text that `view/pen.blood`
// reads, in pixels of the canvas. What is drawn is told by patches like everything else.
const PEN = 22
const WRITES = 'textarea,input,button:not([data-spot])'

export function canvases({ root, act }) {
  /** The space bar turns every press into moving the view, on the whole page. */
  let space = false
  const typing = el => el.matches?.('textarea,input')
  addEventListener('keydown', e => { if (e.key === ' ' && !typing(e.target) && root.querySelector('[data-canvas]')) { if (!e.target.matches('button:not([data-spot])')) e.preventDefault(); space = true } })
  addEventListener('keyup', e => { if (e.key === ' ') space = false })
  addEventListener('blur', () => { space = false })

  return function canvas(el) {
    el.dataset.canvas = ''
    el.tabIndex = -1
    const fingers = new Map()
    let held = null // the pointer that is pressed
    let way = [], frame = 0, last = null
    const tell = s => act(el, PEN, s)
    const at = e => { const b = el.getBoundingClientRect(); return [Math.round(e.clientX - b.left), Math.round(e.clientY - b.top)] }
    const name = e => document.elementFromPoint(e.clientX, e.clientY)?.closest?.('[data-spot]')?.dataset.spot ?? ''
    /** A pointer moves more often than anybody can see, so its places are told once per picture. */
    function flush() {
      cancelAnimationFrame(frame); frame = 0
      if (!last) return
      const e = last
      last = null
      if (held === null) tell(`over ${at(e).join(' ')}`)
      else if (way.length) tell(`move ${way.join(' ')} ${name(e)}`)
      way = []
    }
    const later = e => { last = e; frame ||= requestAnimationFrame(flush) }

    new ResizeObserver(() => { const w = el.clientWidth, h = el.clientHeight; if (w && h) tell(`size ${w} ${h}`) }).observe(el)

    // The middle of all fingers, and how far they are apart.
    const spread = () => {
      const all = [...fingers.values()], x = all.reduce((n, p) => n + p[0], 0) / all.length, y = all.reduce((n, p) => n + p[1], 0) / all.length
      return [x, y, Math.hypot(all[0][0] - x, all[0][1] - y)]
    }
    let pinch = null

    el.addEventListener('mousedown', e => {
      if (e.target.closest(WRITES)) return
      // Otherwise the press would select text, or take the focus away from the page.
      e.preventDefault()
      // The same press may have opened a note already, which waits for its words.
      if (typing(document.activeElement) && el.contains(document.activeElement)) return
      ;(e.target.closest('[data-spot]') ?? el).focus({ preventScroll: true })
    })
    el.addEventListener('pointerdown', e => {
      if (e.button > 1 || e.target.closest(WRITES)) return
      if (e.pointerType === 'touch') {
        fingers.set(e.pointerId, at(e))
        if (fingers.size > 1) {
          if (held !== null) { last = null; way = []; held = null; tell('stop') }
          pinch = spread()
          return
        }
      }
      flush()
      const spot = name(e)
      held = e.pointerId
      el.setPointerCapture(e.pointerId)
      tell(`down ${at(e).join(' ')} ${e.button === 1 || space ? 1 : 0} ${spot}`)
    })
    el.addEventListener('pointermove', e => {
      if (e.pointerType === 'touch' && fingers.has(e.pointerId)) {
        fingers.set(e.pointerId, at(e))
        if (pinch) {
          const now = spread(), [x, y, far] = pinch
          if (far && now[2]) tell(`zoom ${Math.round(x)} ${Math.round(y)} ${Math.round(1000 * now[2] / far)}`)
          tell(`drift ${Math.round(now[0]) - Math.round(x)} ${Math.round(now[1]) - Math.round(y)}`)
          pinch = now
          return
        }
      }
      if (held === e.pointerId) { for (const p of e.getCoalescedEvents?.() ?? []) way.push(...at(p)); if (!way.length) way.push(...at(e)) } else if (held !== null || e.pointerType === 'touch') return
      later(e)
    })
    const end = done => e => {
      fingers.delete(e.pointerId)
      if (pinch) pinch = fingers.size > 1 ? spread() : fingers.size ? pinch : null
      if (held !== e.pointerId) return
      if (done) flush(); else { last = null; way = [] }
      held = null
      tell(done ? 'up' : 'stop')
      if (e.pointerType === 'touch') tell('out')
    }
    el.addEventListener('pointerup', end(true))
    el.addEventListener('pointercancel', end(false))
    el.addEventListener('pointerleave', e => { if (held === null && e.pointerType !== 'touch') { last = null; tell('out') } })
    el.addEventListener('wheel', e => {
      if (e.target.closest('textarea')) return
      e.preventDefault()
      const lines = e.deltaMode ? 20 : 1, [x, y] = at(e)
      if (e.ctrlKey || e.metaKey) tell(`zoom ${x} ${y} ${Math.round(1000 * Math.exp(-Math.max(-50, Math.min(50, e.deltaY * lines)) / 200))}`)
      else if (e.shiftKey && !e.deltaX) tell(`wheel ${x} ${y} ${-Math.round(e.deltaY * lines)} 0`)
      else tell(`wheel ${x} ${y} ${-Math.round(e.deltaX * lines)} ${-Math.round(e.deltaY * lines)}`)
    }, { passive: false })
  }
}
