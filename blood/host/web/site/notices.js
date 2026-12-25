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
      const pause = () => new Promise(done => setTimeout(done, HOLD))
      // A browser may never say that the notice stands, and the other windows must not wait for that.
      await Promise.race([work(), pause()])
      await pause()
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

  // The icon of the tab gets a red dot in its corner.
  let unread = false, plain = '', watch = null
  async function drawn(href) {
    const picture = new Image()
    picture.src = href
    await picture.decode()
    const size = 64, paper = document.createElement('canvas'), pen = paper.getContext('2d')
    paper.width = paper.height = size
    pen.drawImage(picture, 0, 0, size, size)
    const r = size * .24, at = size - r - 2
    const spot = (r, how) => { pen.globalCompositeOperation = how; pen.beginPath(); pen.arc(at, at, r, 0, 7); pen.fill() }
    // A clear ring sets it off from the icon.
    spot(r + 3, 'destination-out')
    pen.fillStyle = '#e5484d'
    spot(r, 'source-over')
    return paper.toDataURL('image/png')
  }
  async function dot() {
    const link = document.querySelector('link[rel="icon"]')
    if (!link) return
    const ours = () => link.href.startsWith('data:')
    if (!watch) {
      // `dress.js` puts another icon there when the person chooses one.
      watch = new MutationObserver(() => { if (!ours()) dot() })
      watch.observe(link, { attributeFilter: ['href'] })
    }
    if (!ours()) plain = link.href
    const of = plain, next = unread ? await drawn(of).catch(() => of) : of
    // It may have been read, or another icon chosen, while the picture loaded.
    if (of === plain && unread === (next !== of) && link.href !== next) link.href = next
  }

  return {
    may,
    front,
    orders: {
      Mark({ 0: m }) {
        const n = m.Count?.n ?? 0
        unread = m !== 'None'
        dot()
        // Only an installed app has such a number.
        const done = n > 0 ? navigator.setAppBadge?.(n) : navigator.clearAppBadge?.()
        done?.catch(() => {})
      },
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
