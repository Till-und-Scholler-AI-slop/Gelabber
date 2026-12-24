// Notices of the system. They go through the service worker, because phones show none that a page made.
// Several windows of a browser hear of the same message: locks see to it that one of them tells it.
const FRONT = 'gelabber-front'
// The clocks of windows in the background go in steps of a second.
const HOLD = 3000

const base64 = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes ?? []))).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')

export function notices(tell, chime) {
  const installed = matchMedia('(display-mode: standalone)').matches || navigator.standalone === true
  const apple = /iPhone|iPad/.test(navigator.userAgent) || /Mac/.test(navigator.platform) && navigator.maxTouchPoints > 1
  const works = 'Notification' in window && 'serviceWorker' in navigator
  const may = () => {
    if (!isSecureContext) return 'Insecure'
    if (!works) return apple && !installed ? 'Install' : 'No'
    return { granted: 'Yes', denied: 'Blocked', default: 'Ask' }[Notification.permission]
  }
  let known = may(), worker = null
  const ready = () => (worker ??= navigator.serviceWorker.register('/sw.js', { updateViaCache: 'none' }).then(() => navigator.serviceWorker.ready))
  const say = () => { known = may(); tell({ Notices: { may: known } }) }

  async function alone(tag, work) {
    if (!navigator.locks) return work()
    if ((await navigator.locks.query()).held.some(l => l.name === FRONT)) return
    await navigator.locks.request(`gelabber-notice ${tag}`, { ifAvailable: true }, async lock => {
      if (!lock) return
      await work()
      await new Promise(done => setTimeout(done, HOLD))
    })
  }

  // While a window is in front its cards tell everything.
  let letGo = null
  function front(on) {
    if (!navigator.locks || on === !!letGo) return
    if (!on) { letGo(); letGo = null; return }
    let end
    const over = new Promise(done => { end = done })
    letGo = end
    navigator.locks.request(FRONT, { mode: 'shared' }, () => over).catch(() => {})
  }

  if (works) navigator.serviceWorker.addEventListener('message', e => { if (typeof e.data?.visit === 'string') tell({ Visit: { path: e.data.visit } }) })
  // The settings of a page change without a word to it.
  addEventListener('focus', () => { if (may() !== known) say() })

  return {
    may,
    front,
    orders: {
      async Show({ 0: b }) {
        if (may() !== 'Yes') return
        const r = await ready()
        await alone(b.tag, async () => {
          // A push was faster.
          const id = Number(new URLSearchParams(b.path.split('?')[1]).get('m'))
          if ((await r.getNotifications({ tag: b.tag })).some(n => n.data?.message >= id)) return
          await r.showNotification(b.title, { body: b.text, tag: b.tag, icon: b.picture || undefined, silent: b.quiet, data: { path: b.path } })
          if (b.percent > 0) chime(b.percent)
        })
      },
      async Hide({ tag }) {
        if (!works || Notification.permission !== 'granted') return
        for (const n of await (await ready()).getNotifications(tag ? { tag } : {})) n.close()
      },
      async Follow({ key }) {
        try {
          const { pushManager } = await ready()
          let now = await pushManager.getSubscription()
          // The browser takes no second key.
          if (now && base64(now.options.applicationServerKey) !== key) { await now.unsubscribe(); now = null }
          now ??= await pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key })
          const { endpoint, keys } = now.toJSON()
          tell({ Following: { endpoint, p256dh: keys.p256dh, auth: keys.auth } })
        } catch { tell({ Following: { endpoint: '', p256dh: '', auth: '' } }) }
      },
      async Unfollow() {
        const now = await (await ready()).pushManager?.getSubscription()
        if (!now) return
        await now.unsubscribe()
        tell({ Unfollowed: { endpoint: now.endpoint } })
      },
      async AskNotices() {
        try { await Notification.requestPermission() } catch {}
        say()
      },
    },
  }
}
