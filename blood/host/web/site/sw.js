// Shows a page of its own when a page of the app cannot be loaded without a network, and nothing else:
// the app itself always comes from the server, so two versions never mix. The server writes the build
// into these addresses, so every build has a cache of its own.
const PARTS = ['/offline.html', '/offline.js', '/dress.js', '/look.css', '/base.css', '/inter.woff2']
const NAME = `offline ${PARTS.join(' ')}`

// A new version waits until every window of the old one is closed or reloaded: nothing here reloads one,
// and a call in it goes on.
addEventListener('install', e => e.waitUntil(caches.open(NAME).then(cache => cache.addAll(PARTS.map(path => new Request(path, { cache: 'reload' }))))))
addEventListener('activate', e => e.waitUntil((async () => {
  for (const name of await caches.keys()) if (name.startsWith('offline ') && name !== NAME) await caches.delete(name)
  await clients.claim()
})()))

// Another app shares something to the installed one. It waits in the browser until the page has asked for the
// conversation (share.js reads it, under the same names).
async function keepShare(request) {
  const form = await request.formData(), text = name => typeof form.get(name) === 'string' ? form.get(name) : ''
  const share = { at: Date.now(), text: text('text'), url: text('url'), files: form.getAll('files').filter(f => typeof f !== 'string') }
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

addEventListener('fetch', e => {
  const url = new URL(e.request.url)
  if (e.request.mode === 'navigate' && e.request.method === 'POST' && url.origin === location.origin && url.pathname === '/share') {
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
  const visit = target(e.notification.data?.path)
  e.waitUntil((async () => {
    const pages = (await self.clients.matchAll({ type: 'window' })).filter(c => new URL(c.url).pathname !== '/demo/')
    const page = pages.find(c => c.focused) ?? pages.find(c => c.visibilityState === 'visible') ?? pages[0]
    if (!page) return self.clients.openWindow(visit)
    page.postMessage({ visit })
    await page.focus()
  })())
})
