// Shows a page of its own when a page of the app cannot be loaded without a network, and nothing else:
// the app itself always comes from the server, so two versions never mix. The server writes the build
// into these addresses, so every build has a cache of its own.
const PARTS = ['/offline.html', '/offline.js', '/dress.js', '/look.css', '/base.css', '/inter.woff2']
const NAME = `offline ${PARTS.join(' ')}`

// A new version waits until every window of the old one is closed or reloaded: nothing here reloads one,
// and a call in it goes on.
self.addEventListener('install', e => e.waitUntil(caches.open(NAME).then(cache => cache.addAll(PARTS.map(path => new Request(path, { cache: 'reload' }))))))
self.addEventListener('activate', e => e.waitUntil((async () => {
  for (const name of await caches.keys()) if (name.startsWith('offline ') && name !== NAME) await caches.delete(name)
  await self.clients.claim()
})()))

// Another app shares something to the installed one. It waits in the browser until the page has asked for the
// conversation (share.js reads it, under the same names).
async function keepShare(request) {
  const form = await request.formData(), text = name => typeof form.get(name) === 'string' ? form.get(name) : ''
  // A private window of Safari keeps bytes, but no files.
  const files = await Promise.all(form.getAll('files').filter(f => typeof f !== 'string').map(async f => ({ name: f.name, type: f.type, bytes: await f.arrayBuffer() })))
  const share = { at: Date.now(), text: text('text'), url: text('url'), files }
  const db = await new Promise((ok, no) => {
    const open = indexedDB.open('gelabber-share', 1)
    open.onupgradeneeded = () => open.result.createObjectStore('shares')
    open.onsuccess = () => ok(open.result)
    open.onerror = () => no(open.error)
  })
  try {
    await new Promise((ok, no) => {
      const all = db.transaction('shares', 'readwrite')
      all.oncomplete = ok
      all.onabort = () => no(all.error)
      all.objectStore('shares').put(share, 'waiting')
    })
  } finally { db.close() }
}

self.addEventListener('fetch', e => {
  const url = new URL(e.request.url)
  if (e.request.mode === 'navigate' && e.request.method === 'POST' && url.origin === self.location.origin && url.pathname === '/share') {
    const to = path => Response.redirect(new URL(path, url).href, 303)
    return e.respondWith(keepShare(e.request).then(() => to('/share'), () => to('/share?failed=1')))
  }
  if (e.request.mode === 'navigate' && e.request.method === 'GET' && !url.pathname.startsWith('/api/')) {
    e.respondWith(fetch(e.request).catch(async error => await caches.match('/offline.html') ?? Promise.reject(error)))
  } else if (e.request.method === 'GET' && PARTS.includes(url.pathname)) {
    e.respondWith(fetch(e.request).catch(async error => await caches.match(url.pathname) ?? Promise.reject(error)))
  }
})

// Only an address of this server is opened.
function target(path) {
  try {
    const url = new URL(path, self.location.origin)
    return url.origin === self.location.origin ? url.pathname + url.search : '/'
  } catch { return '/' }
}

self.addEventListener('notificationclick', e => {
  e.notification.close()
  const { room, message } = e.notification.data ?? {}
  if (e.action === READ) return e.waitUntil(ask({ Seen: { room, upto: message } }).catch(() => {}))
  const visit = target(e.notification.data?.path)
  e.waitUntil((async () => {
    const pages = (await self.clients.matchAll({ type: 'window' })).filter(c => new URL(c.url).pathname !== '/demo/')
    const page = pages.find(c => c.focused) ?? pages.find(c => c.visibilityState === 'visible') ?? pages[0]
    if (!page) return self.clients.openWindow(visit)
    page.postMessage({ visit })
    await page.focus()
  })())
})

// ---- what the server pushes while no window is open -------------------------------------------------
const PICTURE_WAITS = 400, PICTURE_MOST = 256 * 1024
const READ = 'read'

// A browser loads a notice's picture without the session, so the worker loads it and hands it over whole.
async function picture(path) {
  if (!path?.startsWith('/api/files/')) return
  const got = await fetch(path, { credentials: 'same-origin' })
  const kind = got.headers.get('content-type') ?? ''
  if (!got.ok || !/^image\/(png|jpeg|webp|avif)$/.test(kind)) return
  const bytes = new Uint8Array(await got.arrayBuffer())
  if (bytes.length > PICTURE_MOST) return
  let text = ''
  for (let at = 0; at < bytes.length; at += 0x8000) text += String.fromCharCode(...bytes.subarray(at, at + 0x8000))
  return `data:${kind};base64,${btoa(text)}`
}
const soon = path => Promise.race([picture(path).catch(() => {}), new Promise(done => setTimeout(done, PICTURE_WAITS))])

// The newest message that a notice stands for. Those of an open window have it in their address.
const newest = n => n.data?.message || Number(new URLSearchParams(n.data?.path?.split('?')[1]).get('m'))

// The server marks a time in a text and leaves the words to the device, which knows its time zone. What
// was cut off in the middle of a mark goes.
function timed(text, language) {
  const locale = language === 'English' ? 'en-GB' : 'de'
  return text.replace(/\ufffc(\d*)([cd]?);?/g, (_, at, kind) => {
    const time = new Date(at * 1000)
    if (!at || !kind || isNaN(time)) return ''
    const clock = time.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
    if (kind === 'c') return clock
    return `${time.toLocaleDateString(locale, { day: 'numeric', month: 'long', year: 'numeric' })}, ${clock}${locale === 'de' ? ' Uhr' : ''}`
  })
}

const pushed = {
  // Every push shows something: a browser ends the subscription of one that does not.
  async Show({ tag, title, body: raw, language, path, picture: face, message, room, many, read }) {
    const body = timed(raw, language)
    const icon = await soon(face)
    const there = await self.registration.getNotifications({ tag })
    const newer = message && there.find(n => newest(n) >= message)
    if (newer) return self.registration.showNotification(newer.title, { body: newer.body, tag, icon: newer.icon || undefined, silent: true, actions: newer.actions, data: newer.data })
    const count = many ? 1 + Math.max(0, ...there.map(n => n.data?.count ?? 1)) : 1
    const text = count > 1 ? [body, many.replace('{count}', count)].filter(Boolean).join('\n') : body
    await self.registration.showNotification(title, { body: text, tag, icon, renotify: true, actions: read ? [{ action: READ, title: read }] : [], data: { path, message, room, count } })
  },
  async Gone({ tag, message, title }) {
    const there = await self.registration.getNotifications({ tag })
    if (there.some(n => newest(n) === message)) await self.registration.showNotification(title, { tag, silent: true, data: { path: there[0].data.path, count: there[0].data.count - 1 } })
  },
  async Read({ tag, upto }) { for (const n of await self.registration.getNotifications({ tag })) if (!(newest(n) > upto)) n.close() },
}

self.addEventListener('push', e => {
  let what
  try { what = Object.entries(e.data.json())[0] } catch { return }
  if (Object.hasOwn(pushed, what?.[0])) e.waitUntil(pushed[what[0]](what[1]))
})

const ask = command => fetch('/api/push', { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: JSON.stringify(command) })

// The browser gave this device another address.
self.addEventListener('pushsubscriptionchange', e => e.waitUntil((async () => {
  const key = e.oldSubscription?.options.applicationServerKey
  const now = e.newSubscription ?? (key && await self.registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key }))
  if (!now) return
  const { endpoint, keys } = now.toJSON()
  await ask({ Follow: { 0: { endpoint, p256dh: keys.p256dh, auth: keys.auth, language: /^de(-|$)/i.test(navigator.language) ? 'German' : 'English' } } })
})()))
