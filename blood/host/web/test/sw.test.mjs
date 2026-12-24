// The service worker on its own: what a push shows, and what a press on a notice does.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import vm from 'node:vm'

const SCRIPT = readFileSync(new URL('../site/sw.js', import.meta.url), 'utf8')

function worker(pages = []) {
  const w = { shown: [], asked: [], opened: [] }, hears = {}
  const close = n => { w.shown = w.shown.filter(x => x !== n) }
  const self = {
    location: { origin: 'https://chat.example.org' },
    addEventListener: (name, run) => { hears[name] = run },
    clients: { matchAll: async () => pages, openWindow: async path => { w.opened.push(path) } },
    registration: {
      showNotification: async (title, o) => { w.shown = w.shown.filter(n => n.tag !== o.tag); const n = { title, ...o, close: () => close(n) }; w.shown.push(n) },
      getNotifications: async ({ tag }) => w.shown.filter(n => n.tag === tag),
    },
  }
  const fetch = async (path, o) => {
    if (path.startsWith('/api/files/')) return { ok: true, headers: new Headers({ 'content-type': 'image/png' }), arrayBuffer: async () => new Uint8Array([1, 2, 3]).buffer }
    w.asked.push([path, JSON.parse(o.body)])
    return { ok: true }
  }
  vm.runInNewContext(SCRIPT, { self, fetch, navigator: { language: 'de' }, setTimeout, URL, URLSearchParams, Uint8Array, btoa, String })
  const fire = async (name, event) => { let work; hears[name]({ waitUntil: p => { work = p }, ...event }); await work }
  w.push = what => fire('push', { data: { json: () => what } })
  w.click = (n, action = '') => fire('notificationclick', { notification: n, action })
  w.renew = event => fire('pushsubscriptionchange', event)
  return w
}
const show = (message, body, more) => ({ Show: { tag: 'room.4', title: 'Mira', body, path: `/d/4?m=${message}`, picture: '', message, room: 4, many: '{count} neue Nachrichten', read: 'Als gelesen markieren', ...more } })

test('MSG-212 several messages of a conversation are one notice with a count and the picture of the sender', async () => {
  const w = worker()
  await w.push(show(7, 'Hallo', { picture: '/api/files/9' }))
  assert.equal(w.shown[0].icon, 'data:image/png;base64,AQID')
  await w.push(show(8, 'Noch da?'))
  await w.push(show(9, 'Schade'))
  assert.equal(w.shown.length, 1)
  assert.equal(w.shown[0].body, 'Schade\n3 neue Nachrichten')
  // An older one that comes late changes nothing and makes no noise.
  await w.push(show(8, 'Noch da?'))
  assert.equal(w.shown[0].body, 'Schade\n3 neue Nachrichten')
  assert.equal(w.shown[0].silent, true)
  await w.push({ Show: { tag: 'last-call', title: 'Bald', body: 'x', path: '/', message: 0, many: '', read: '' } })
  assert.equal(w.shown.length, 2)
  await w.push({ Unknown: {} })
  assert.equal(w.shown.length, 2)
})

test('MSG-213 the button marks the conversation as read without a window, and a press opens it in the running one', async () => {
  const told = []
  const page = { url: 'https://chat.example.org/s/1', visibilityState: 'visible', postMessage: m => told.push({ ...m }), focus: async () => told.push('focus') }
  for (const [pages, opened, says] of [[[], ['/d/4?m=7'], []], [[page], [], [{ visit: '/d/4?m=7' }, 'focus']]]) {
    const w = worker(pages)
    await w.push(show(7, 'Hallo'))
    await w.click(w.shown[0], 'read')
    assert.deepEqual(w.asked, [['/api/push', { Seen: { room: 4, upto: 7 } }]])
    assert.deepEqual([w.shown, w.opened, told], [[], [], []])
    await w.push(show(7, 'Hallo'))
    await w.click(w.shown[0])
    assert.deepEqual([w.shown, w.opened, told], [[], opened, says])
  }
})

test('MSG-214 a notice goes when its message was read elsewhere, and says so when it was deleted', async () => {
  const w = worker()
  await w.push(show(7, 'Hallo'))
  await w.push({ Read: { tag: 'room.4', upto: 6 } })
  await w.push({ Gone: { tag: 'room.4', message: 6, title: 'Nachricht gelöscht' } })
  assert.equal(w.shown[0].body, 'Hallo')
  await w.push({ Gone: { tag: 'room.4', message: 7, title: 'Nachricht gelöscht' } })
  assert.deepEqual([w.shown[0].title, w.shown[0].silent], ['Nachricht gelöscht', true])
  await w.push(show(8, 'Neu'))
  assert.equal(w.shown[0].body, 'Neu')
  await w.push({ Read: { tag: 'room.4', upto: 8 } })
  assert.deepEqual(w.shown, [])
})

test('VOX-205 VOX-216 MSG-216 somebody who rings is a notice that takes the call when it is pressed, and goes when it is answered or over', async () => {
  const ring = { Show: { tag: 'ring.4', title: 'Mira ruft an', body: '', path: '/d/4?answer=1', picture: '', message: 0, room: 0, many: '', read: '' } }
  const told = [], page = { url: 'https://chat.example.org/s/1', visibilityState: 'hidden', postMessage: m => told.push(m.visit), focus: async () => {} }
  for (const pages of [[], [page]]) {
    const w = worker(pages)
    await w.push(show(7, 'Hallo'))
    await w.push(ring)
    assert.equal(w.shown.length, 2)
    await w.push({ Read: { tag: 'ring.4', upto: 0 } })
    assert.deepEqual(w.shown.map(n => n.title), ['Mira'])
    await w.push(ring)
    await w.click(w.shown[1])
    assert.deepEqual([...w.opened, ...told], ['/d/4?answer=1'])
    assert.equal(w.shown.length, 1)
  }
})

test('a browser that gives the device another address tells the server', async () => {
  const w = worker()
  await w.renew({ newSubscription: { toJSON: () => ({ endpoint: 'https://push.example.org/2', keys: { p256dh: 'p', auth: 'a' } }) } })
  assert.deepEqual(w.asked, [['/api/push', { Follow: { 0: { endpoint: 'https://push.example.org/2', p256dh: 'p', auth: 'a', language: 'German' } } }]])
})

test('MSG-212 a time in a push is the time where the device is, in the language of the notice', async () => {
  const w = worker(), at = Date.UTC(2026, 10, 15, 17, 30) / 1000
  const zone = process.env.TZ
  try {
    for (const [tz, language, day, clock] of [['Europe/Berlin', 'German', '15. November 2026, 18:30 Uhr', '18:30'], ['America/New_York', 'English', '15 November 2026, 12:30', '12:30'], ['Asia/Tokyo', 'German', '16. November 2026, 02:30 Uhr', '02:30']]) {
      process.env.TZ = tz
      await w.push(show(0, `Am \ufffc${at}d; oder um \ufffc${at}c;?`, { language, many: '' }))
      assert.equal(w.shown[0].body, `Am ${day} oder um ${clock}?`)
    }
    // The text was too long, and its end is in the middle of a time.
    await w.push(show(0, 'Bis \ufffc17947…', { language: 'German', many: '' }))
    assert.equal(w.shown[0].body, 'Bis …')
  } finally { if (zone === undefined) delete process.env.TZ; else process.env.TZ = zone }
})
