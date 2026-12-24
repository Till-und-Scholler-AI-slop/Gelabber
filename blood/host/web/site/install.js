// The page as an app of the system: how this browser installs one, its question, and the links that the
// system hands to a window of the app that runs already.
const agent = navigator.userAgent
export const ios = /iPad|iPhone|iPod/.test(agent) || navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1
// Opera has no icon for it in its address bar, and other browsers on iOS hide behind the name of Safari.
const engine = /OPR\/|Opera|CriOS|FxiOS|EdgiOS/.test(agent) ? 'Other' : /Chrom(e|ium)\/|Edg\//.test(agent) ? 'Chromium' : /Firefox\//.test(agent) ? 'Firefox' : /Version\/[\d.]+.*Safari\//.test(agent) ? 'Safari' : 'Other'
const display = matchMedia('(display-mode: standalone)')
export const alone = () => display.matches || navigator.standalone === true

let question = null, asked = 'Not', installed = false, tell = () => {}
const say = () => tell({ Web: { 0: { engine, ios, secure: isSecureContext, installed: installed || alone(), alone: alone(), can_ask: !!question, asked } } })

// The browser may ask before the client runs, and only once.
addEventListener('beforeinstallprompt', e => {
  if (alone()) return
  e.preventDefault()
  question = e; asked = 'Not'
  say()
})
addEventListener('appinstalled', () => { installed = true; question = null; asked = 'Not'; say() })
display.addEventListener('change', say)

/** Tells the client from now on. */
export function tells(to) {
  tell = to
  say()
  if (isSecureContext) navigator.serviceWorker?.register('/sw.js', { updateViaCache: 'none' }).catch(error => console.warn('no page for a missing network', error))
  // The window that runs already takes the link, and a call in it goes on.
  window.launchQueue?.setConsumer(({ targetURL }) => {
    const url = targetURL && new URL(targetURL), from = location.pathname + location.search + location.hash
    if (!url || url.origin !== location.origin) return
    const path = url.pathname + url.search + url.hash
    if (path === from) return
    history.pushState({ from }, '', path)
    tell({ Went: { path } })
  })
}

/** Opens the browser's question. It needs the press of a button, and works once. */
export async function ToSystem() {
  const e = question
  if (!e) return
  question = null; asked = 'Open'
  say()
  try {
    await e.prompt()
    asked = (await e.userChoice).outcome === 'accepted' ? 'Yes' : 'No'
  } catch { asked = 'Failed' }
  if (!installed) say()
}
