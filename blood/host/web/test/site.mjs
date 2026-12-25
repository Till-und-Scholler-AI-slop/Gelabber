// Opens the built client in a real browser without a server or a port: every request is answered
// from `.out`. Build first with `tools/web.sh demo`.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { extname } from 'node:path'
import { after, before, describe, test } from 'node:test'
import { chromium, firefox, webkit } from 'playwright-core'

export const engines = { chromium, firefox, webkit }
export const ORIGIN = 'https://gelabber.test'
const OUT = new URL('../../../.out/', import.meta.url)
const HERE = new URL('./', import.meta.url)
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.woff2': 'font/woff2', '.svg': 'image/svg+xml' }
// What the server sends too: nothing inline, nothing from elsewhere.
const CSP = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' blob: data:; media-src 'self' https: blob: data:; frame-src https://www.youtube-nocookie.com; font-src 'self'; connect-src 'self' wss://gelabber.test; manifest-src 'self'; base-uri 'none'; form-action 'self'"

export const launch = (name, more = []) => engines[name].launch({ headless: true, args: name === 'chromium' ? ['--mute-audio', ...(process.env.GELABBER_AT ? ['--ignore-certificate-errors'] : []), ...more] : [] })

/** A page in a context of its own. `problems` collects everything the browser complains about. */
export async function open(browser, { width = 1280, height = 800, dark = true, touch = false, language = 'de-DE', scale = 1 } = {}) {
  const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: scale, colorScheme: dark ? 'dark' : 'light', locale: language, hasTouch: touch, ...(touch && browser.browserType() !== firefox ? { isMobile: true } : {}), timezoneId: 'Europe/Berlin', serviceWorkers: 'block' })
  const page = await context.newPage()
  page.problems = []
  // No test opens a microphone or a loudspeaker.
  await page.addInitScript(() => { globalThis.gelabberSynthetic = { voice: 440, hears: [440] } })
  // Even a silent file opens the loudspeaker of a Mac. In the container there is none.
  if (process.platform === 'darwin') await page.addInitScript(() => { HTMLMediaElement.prototype.play = async function () { this.dispatchEvent(new Event('play')) } })
  page.on('pageerror', e => page.problems.push(String(e)))
  // WebKit reports the hint that keeps the composer above the keyboard in the other two as an error.
  // Without a screen it has no pictures for its own buttons of a film.
  const unknownHint = 'Viewport argument key "interactive-widget" not recognized and ignored.'
  page.on('console', m => { if (m.type() === 'error' && m.text() !== unknownHint && !m.text().startsWith('Button failed to load')) page.problems.push(m.text()) })
  page.setDefaultTimeout(15_000)
  await page.route('**/*', async route => {
    const { pathname, hostname } = new URL(route.request().url())
    if (hostname === 'www.youtube-nocookie.com') return route.fulfill({ contentType: 'text/html', body: '<!doctype html><title>video</title>' })
    if (hostname.endsWith('.example')) return route.fulfill({ contentType: 'video/webm', body: await readFile(new URL('film.webm', HERE)) })
    // What the scenes play, without a sound in it.
    const plays = pathname === '/api/files/9131' ? 'film' : /^\/api\/files\/913\d/.test(pathname) ? 'voice' : ''
    if (plays) return route.fulfill({ contentType: plays === 'film' ? 'video/webm' : 'audio/webm', body: await readFile(new URL(`${plays}.webm`, HERE)) })
    if (/^\/api\/(files|gifs|stills|invites\/\w+\/files)\//.test(pathname)) return route.fulfill({ contentType: 'image/svg+xml', body: await readFile(new URL('see.svg', HERE)) })
    const file = !extname(pathname) ? 'web/index.html' : pathname === '/demo.html' || pathname === '/demo.js' ? null : pathname === '/demo.wasm' ? 'demo.wasm' : `web${pathname}`
    try {
      const body = await readFile(file ? new URL(file, OUT) : new URL(`.${pathname}`, HERE))
      await route.fulfill({ body, headers: { 'content-type': TYPES[extname(pathname)] ?? 'text/html', 'content-security-policy': CSP, 'cache-control': 'no-store' } })
    } catch { await route.fulfill({ status: 404, body: '' }) }
  })
  return page
}

/**
 * Puts the fake server of `app/fake` behind the real page: its requests, its uploads and its
 * WebSocket. Answers a function that cuts the connection.
 */
export async function serve(page) {
  const { instance: { exports: x } } = await WebAssembly.instantiate(await readFile(new URL('demo.wasm', OUT)))
  x.__wasm_call_ctors?.()
  const fake = x.fake_begin(Date.now())
  const ask = fx => {
    const s = Buffer.from(JSON.stringify([fx])), p = x.blood_alloc(s.length, 16) >>> 0
    new Uint8Array(x.memory.buffer, p, s.length).set(s)
    const n = x.fake_serve(fake, p, s.length) >>> 0, q = x.blood_alloc(n + 1, 16) >>> 0
    x.fake_answer(fake, q, n)
    return JSON.parse(Buffer.from(x.memory.buffer, q, n).toString())
  }
  let socket = null
  // What the server says goes to the socket, whatever caused it.
  const pass = inputs => inputs.filter(i => i.Text ? (socket?.send(i.Text.text), false) : true)
  await page.routeWebSocket('wss://gelabber.test/api/socket', ws => {
    if (pass(ask('Open'))[0] !== 'Opened') return ws.close()
    socket = ws
    ws.onMessage(text => pass(ask({ Say: { text } })))
  })
  const answer = async route => {
    const r = route.request(), url = new URL(r.url()), path = url.pathname + url.search
    if (r.method() === 'GET' && /^\/api\/(files|gifs|stills)\//.test(path)) return route.fallback()
    const [{ Http }] = pass(ask(path.startsWith('/api/files?') ? { Upload: { tag: '', file: '', path } } : { Http: { tag: '', method: r.method(), path, body: r.postData() ?? '' } }))
    await route.fulfill({ status: Http.status, contentType: 'application/json', body: Http.body })
  }
  await page.route('**/api/**', answer)
  await page.route('**/emoji.txt', answer)
  return () => { x.fake_cut(fake); socket.close(); socket = null }
}

/** Leaves in the browser what another app shared, as the service worker does it. */
async function share(page) {
  await page.goto(`${ORIGIN}/base.css`)
  await page.evaluate(() => new Promise((ok, no) => {
    const open = indexedDB.open('gelabber-share', 1), file = (name, type, size) => ({ name, type, bytes: new ArrayBuffer(size) })
    open.onupgradeneeded = () => open.result.createObjectStore('shares')
    open.onerror = () => no(open.error)
    open.onsuccess = () => {
      const all = open.result.transaction('shares', 'readwrite')
      all.oncomplete = () => { open.result.close(); ok() }
      all.objectStore('shares').put({ at: Date.now(), text: 'Hier ist die Stelle am Wasser:', url: 'https://karte.example/see', files: [file('steg.jpg', 'image/jpeg', 2_410_000), file('Anfahrt mit allen Umwegen über die Dörfer am Wasser.mp4', 'video/mp4', 9_100_000)] }, 'waiting')
    }
  }))
}

/** The app at `at`, signed in as rafi. Answers what `serve` does. */
export async function enter(page, at = '/') {
  const cut = await serve(page)
  await page.goto(ORIGIN + at)
  await control(page, 'E-Mail-Adresse').fill('rafi@example.test')
  await control(page, 'Passwort').fill('correct horse')
  await page.keyboard.press('Enter')
  page.problems = []
  return cut
}

/** Opens a scene of `app/play/scenes.blood` and does its steps with the real mouse and keyboard. */
export async function scene(page, name, coarse = false) {
  if (name === 'share') await share(page)
  await page.goto(`${ORIGIN}/demo.html?scene=${name}${coarse ? '&coarse' : ''}`)
  // On a busy computer several pages at once need long to compile the client.
  await page.waitForFunction(() => window.demo, null, { timeout: 30_000 })
  for (const step of await page.evaluate(() => window.demo.steps)) {
    const [kind, s] = Object.entries(step)[0]
    if (kind === 'Press') await control(page, s.name).click()
    if (kind === 'Type') await control(page, s.into).fill(s.text)
    if (kind === 'Pick') await page.getByLabel(s.with, { exact: true }).setInputFiles({ name: s.name, mimeType: s.name.endsWith('.png') ? 'image/png' : 'text/plain', buffer: Buffer.alloc(48_200) })
    if (step === 'Up') await page.getByRole('feed').first().evaluate(el => { el.scrollTop -= 2000 })
    if (kind === 'Context') await page.getByRole('button', { name: s.on, exact: true }).or(page.getByRole('link', { name: s.on, exact: true })).first().click({ button: 'right' })
    if (kind === 'Menu') await page.locator('article', { hasText: s.on }).last().click({ button: 'right', position: { x: 200, y: 12 } })
  }
}

/** Runs `body` once per engine. Its `it` gives each test a page, and fails it with whatever the browser complains about. */
export function everywhere(body) {
  for (const name of process.env.BROWSERS?.split(',') ?? Object.keys(engines)) describe(name, { concurrency: name === 'webkit' ? 1 : 4 }, () => { // WebKit paints one page at a time
    let browser
    before(async () => { browser = await launch(name) })
    after(() => browser.close())
    body((title, options, run = options) => test(title, { timeout: 60_000 }, async () => {
      const page = await open(browser, options)
      try { await run(page); assert.deepEqual(page.problems, []) } finally { await page.context().close() }
    }), name)
  })
}

/** What has the focus, by its name. */
export const focused = page => page.evaluate(() => { const e = document.activeElement; if (e === document.body) return 'BODY'; return e.getAttribute('aria-label') ?? (e.textContent.trim() || e.tagName) })

/** The topmost control with this name. The tools of a message count only while the pointer is over it. */
export const control = (page, name) => page.locator('button:not(article:not(:hover, :focus-within) .message-tools > *),a,input,textarea').and(page.getByRole('button', { name, exact: true })
  .or(page.getByRole('menuitem', { name, exact: true })).or(page.getByRole('menuitemcheckbox', { name, exact: true })).or(page.getByRole('menuitemradio', { name, exact: true })).or(page.getByRole('menuitemradio', { name, exact: true })).or(page.getByRole('textbox', { name, exact: true })).or(page.getByRole('link', { name, exact: true }))
  .or(page.getByRole('tab', { name, exact: true })).or(page.getByRole('switch', { name, exact: true })).or(page.getByRole('checkbox', { name, exact: true })).or(page.getByRole('radio', { name, exact: true }))
  .or(page.getByLabel(name, { exact: true }))).filter({ visible: true }).last()

/** The client of this page stops at the next input once `breaks` is set. */
export const brittle = page => page.addInitScript(() => {
  const instantiate = WebAssembly.instantiate
  WebAssembly.instantiate = async (...of) => {
    const made = await instantiate(...of), { exports } = made
    // The module of the calls is not the client.
    if (!exports?.app_input) return made
    return { exports: { ...exports, app_input: (...with_) => { if (globalThis.breaks) { breaks = false; throw new WebAssembly.RuntimeError('unreachable') } return exports.app_input(...with_) } } }
  }
})
