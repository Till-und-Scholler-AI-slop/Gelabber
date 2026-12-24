// The service worker of the browser client. It keeps nothing: the client always comes from the server.
self.addEventListener('install', () => self.skipWaiting())
self.addEventListener('activate', e => e.waitUntil(self.clients.claim()))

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
