// Whether somebody is at the computer. A page sees only its own input, and that of the other pages of the
// app in this browser. With the leave of the person an `IdleDetector` sees the whole computer.
const EVERY = 30_000

export const watches = () => isSecureContext && 'IdleDetector' in window

export function touches(tell) {
  let last = -Infinity, stop = null
  const pages = 'BroadcastChannel' in window ? new BroadcastChannel('gelabber-used') : null
  const heard = () => { last = performance.now(); tell('Used') }
  const used = () => {
    if (performance.now() - last < EVERY) return
    heard()
    pages?.postMessage(0)
  }
  if (pages) pages.onmessage = heard
  for (const kind of ['pointerdown', 'pointermove', 'keydown', 'wheel', 'touchstart']) addEventListener(kind, used, { capture: true, passive: true })

  async function start(signal) {
    const eye = new IdleDetector()
    await eye.start({ threshold: 60_000, signal })
    return eye
  }
  return {
    async Sense({ on }) {
      stop?.abort()
      stop = null
      if (!on) return
      const mine = stop = new AbortController()
      let eye
      try {
        // The browser asks only after a click, and a page that was let in before needs none.
        eye = await start(mine.signal).catch(async () => {
          await IdleDetector.requestPermission()
          return start(mine.signal)
        })
      } catch {
        if (stop === mine) { stop = null; tell({ Watching: { on: false } }) }
        return
      }
      if (mine.signal.aborted) return
      const look = () => { if (!mine.signal.aborted && eye.userState === 'active') used() }
      const clock = setInterval(look, EVERY)
      mine.signal.addEventListener('abort', () => clearInterval(clock))
      eye.addEventListener('change', look)
      tell({ Watching: { on: true } })
      look()
    },
  }
}
