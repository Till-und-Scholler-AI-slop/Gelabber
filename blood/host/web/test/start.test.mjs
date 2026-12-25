// What a person sees before the client runs, when it cannot, and without a network; and the page as an app.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { extname } from 'node:path'
import { brittle, control, enter, everywhere, open, ORIGIN, serve } from './site.mjs'

const OUT = new URL('../../../.out/web', import.meta.url)
const root = page => page.evaluate(() => ({ lang: document.documentElement.lang, theme: document.documentElement.dataset.theme ?? 'dark', icon: document.querySelector('link[rel=icon]').getAttribute('href') }))
const card = page => page.getByRole('alertdialog')

/** Signed in, and the first channel is there. */
async function begin(page) {
  await enter(page)
  await control(page, 'Nachricht an #allgemein').waitFor()
}

/** The site over a real connection, because a page without a network is the matter of the browser's own worker. */
async function site(change = (path, body) => body) {
  const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.woff2': 'font/woff2', '.webmanifest': 'application/manifest+json', '.png': 'image/png' }
  const server = createServer(async (q, r) => {
    const path = new URL(q.url, 'http://x').pathname, file = extname(path) ? path : '/index.html'
    if (path.startsWith('/api/')) return r.writeHead(503).end()
    try { r.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'text/plain', 'cache-control': 'no-cache' }).end(change(path, await readFile(OUT.pathname + file))) } catch { r.writeHead(404).end() }
  })
  const listen = port => new Promise(done => server.listen(port, '127.0.0.1', done))
  await listen(0)
  const { port } = server.address()
  return { at: `http://127.0.0.1:${port}`, on: () => listen(port), off: () => new Promise(done => { server.close(done); server.closeAllConnections() }) }
}

/** A window that may have a worker. */
async function free(page) {
  const context = await page.context().browser().newContext({ locale: 'de-DE' })
  const mine = await context.newPage()
  mine.setDefaultTimeout(8000)
  return [mine, () => context.close()]
}

everywhere(it => {
  it('APP-001 the mark and the name are there before the client, and say after a moment that it connects', {}, async page => {
    await serve(page)
    let go
    const held = new Promise(done => { go = done })
    await page.route('**/app.wasm', async route => { await held; await route.fallback() })
    await page.goto(ORIGIN, { waitUntil: 'domcontentloaded' })
    await page.locator('#splash .start-name', { hasText: 'Gelabber' }).waitFor()
    assert.deepEqual(await root(page), { lang: 'de', theme: 'dark', icon: '/icons/icon-192.png' })
    // Somebody who waits no longer than usual reads nothing of it.
    assert.equal(await page.locator('#splash .start-word').evaluate(el => getComputedStyle(el).animationDelay), '0.6s')
    await page.waitForFunction(() => getComputedStyle(document.querySelector('#splash .start-word')).opacity === '1')
    assert.equal(await page.locator('#splash .start-word').innerText(), 'Verbinde …')
    go()
    await control(page, 'E-Mail-Adresse').waitFor()
    assert.equal(await page.locator('#splash').count(), 0)
  })

  it('APP-001 the next visit begins as the last one ended, before the client runs', {}, async page => {
    await begin(page)
    await page.goto(`${ORIGIN}/settings/appearance`)
    for (const group of ['Farbschema', 'App-Symbol']) await page.getByRole('radiogroup', { name: group }).or(page.getByRole('group', { name: group })).getByRole('radio', { name: 'Hell', exact: true }).click()
    await page.waitForFunction(() => { const [d] = JSON.parse(localStorage.dress); return !d.dark && d.icon === 'light' })
    await page.route('**/app.wasm', () => {})
    await page.reload({ waitUntil: 'domcontentloaded' })
    await page.locator('#splash .start-name').waitFor()
    assert.deepEqual(await root(page), { lang: 'de', theme: 'light', icon: '/icons/icon-light-192.png' })
    // Android opens a page from the home screen without the bar of the browser only with this one.
    assert.equal(await page.locator('meta[name=mobile-web-app-capable]').getAttribute('content'), 'yes')
    assert.deepEqual(await page.locator('#splash use:visible').evaluateAll(all => all.map(u => u.getAttribute('href'))), ['#i-logo-light'])
  })

  it('APP-162 whoever chose System begins in the theme that fits the device now, before the client runs', {}, async page => {
    await page.emulateMedia({ colorScheme: 'dark' })
    await begin(page)
    await page.goto(`${ORIGIN}/settings/appearance`)
    await page.getByRole('radiogroup', { name: 'Farbschema' }).or(page.getByRole('group', { name: 'Farbschema' })).getByRole('radio', { name: 'Wie das System', exact: true }).click()
    await page.waitForFunction(() => JSON.parse(localStorage.dress)[2]?.length === 2)
    await page.emulateMedia({ colorScheme: 'light' })
    await page.waitForFunction(() => document.documentElement.dataset.theme === 'light')
    await page.route('**/app.wasm', () => {})
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme })
      await page.reload({ waitUntil: 'domcontentloaded' })
      assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), theme)
    }
    // A reload breaks off the client that is still on its way, and some browsers report that.
    page.problems = []
  })

  it('APP-002 when a file of the client is missing, the page says so and loads itself again', {}, async page => {
    for (const file of ['app.wasm', 'dom.js', 'main.js']) {
      // A browser of its own for each, because WebKit keeps the files of a page in memory.
      const mine = await open(page.context().browser())
      try {
        await serve(mine)
        const lose = route => route.abort()
        await mine.route(`**/${file}`, lose)
        await mine.goto(ORIGIN)
        await card(mine).getByText('Gelabber konnte nicht geladen werden.').waitFor()
        assert.equal(await mine.locator('#splash').count(), 0)
        await mine.unroute(`**/${file}`, lose)
        await card(mine).getByRole('button', { name: 'Neu laden' }).click()
        await control(mine, 'E-Mail-Adresse').waitFor()
      } finally { await mine.context().close() }
    }
  })

  it('a client that stops says so in place of its last picture, and a new one goes on at the same place', {}, async page => {
    // Only a client that breaks within its first 5 s is not replaced at once, and a busy computer needs longer to get there.
    await page.clock.setFixedTime(Date.now())
    await brittle(page)
    await begin(page)
    await page.getByRole('button', { name: 'pläne', exact: true }).click()
    await control(page, 'Nachricht an #pläne').waitFor()
    const at = page.url()
    // Soon after its start, however long the way here took: later only the page would be replaced.
    await page.evaluate(() => { const now = Date.now; Date.now = () => now() - performance.now(); globalThis.breaks = true; dispatchEvent(new Event('online')) })
    await card(page).getByText('Gelabber ist auf einen Fehler gestoßen.').waitFor()
    assert.ok(await card(page).getByRole('button', { name: 'Neu laden' }).evaluate(el => el === document.activeElement))
    await page.keyboard.press('Enter')
    await control(page, 'Nachricht an #pläne').waitFor()
    assert.equal(page.url(), at)
    page.problems = []
  })

  it('the card over a client that stopped says that a call still runs, and its button asks nothing more', {}, async page => {
    await begin(page)
    await page.evaluate(() => broken(true, () => sessionStorage.setItem('hung-up', 'yes')))
    await card(page).getByText('Dein Anruf läuft noch. Neu laden beendet ihn.').waitFor()
    // The old page has the field too.
    const loaded = page.waitForEvent('load')
    await card(page).getByRole('button', { name: 'Neu laden' }).click()
    await loaded
    await control(page, 'Nachricht an #allgemein').waitFor()
    assert.equal(await page.evaluate(() => sessionStorage.getItem('hung-up')), 'yes')
  })

  it('a page that breaks shows an error in its place, and the lists beside it still lead everywhere', {}, async page => {
    await brittle(page)
    await begin(page)
    await page.evaluate(() => { const now = Date.now; Date.now = () => now() + 5100 })
    page.problems = []
    await page.evaluate(() => { globalThis.breaks = true; dispatchEvent(new Event('online')) })
    await page.getByText('Diese Seite ist auf einen Fehler gestoßen.').waitFor()
    assert.equal(await card(page).count(), 0)
    await control(page, 'pläne').click()
    await control(page, 'Nachricht an #pläne').waitFor()
    await page.goBack()
    await page.getByRole('button', { name: 'Neu laden' }).click()
    await control(page, 'Nachricht an #allgemein').waitFor()
    page.problems = []
  })

  it('APP-016 the part for calls is there a few seconds after the start, and nothing happens when it cannot be loaded', {}, async page => {
    const loaded = page.waitForResponse('**/calls/calls.wasm')
    await begin(page)
    await loaded
    let asked = 0
    await page.route('**/calls/calls.js', route => { asked++; return route.abort() })
    await page.reload()
    await control(page, 'Nachricht an #allgemein').waitFor()
    await page.evaluate(() => { window.stays = true })
    for (const end = Date.now() + 8000; !asked && Date.now() < end;) await page.waitForTimeout(50)
    assert.ok(asked)
    assert.ok(await page.evaluate(() => window.stays))
    assert.equal(await card(page).count(), 0)
    page.problems = []
  })

  it('APP-250 a link that the system hands to the running app opens there, without loading the page again', {}, async page => {
    const manifest = JSON.parse(await readFile(`${OUT.pathname}/manifest.webmanifest`))
    assert.equal(manifest.handle_links, 'preferred')
    assert.equal(manifest.launch_handler.client_mode[0], 'focus-existing')
    await page.addInitScript(() => Object.defineProperty(window, 'launchQueue', { value: { setConsumer: f => { window.launch = f } } }))
    await begin(page)
    await page.evaluate(() => { window.stays = true; launch({ targetURL: `${location.origin}/settings/language` }) })
    await page.getByRole('heading', { name: 'Sprache und Zeit' }).first().waitFor()
    assert.equal(await page.evaluate(() => window.stays && location.pathname), '/settings/language')
    await page.goBack()
    await control(page, 'Nachricht an #allgemein').waitFor()
    // Elsewhere is not ours to open.
    await page.evaluate(() => launch({ targetURL: 'https://example.org/settings' }))
    assert.notEqual(await page.evaluate(() => location.pathname), '/settings')
  })

  it('APP-255 without a network the page says so in the clothes of the app, and goes on at the same address', {}, async page => {
    const web = await site(), [mine, close] = await free(page)
    try {
      await mine.goto(`${web.at}/s/7/c/9`)
      await mine.evaluate(async () => { await navigator.serviceWorker.ready; wear({ ...JSON.parse(localStorage.dress)[0], dark: false }, 'en') })
      await web.off()
      await mine.reload()
      await mine.getByRole('heading', { name: 'No connection right now' }).waitFor()
      assert.equal(mine.url(), `${web.at}/s/7/c/9`)
      assert.equal(await mine.title(), 'No connection right now')
      assert.equal(await mine.evaluate(() => document.documentElement.dataset.theme), 'light')
      // Whoever leaves the choice to the device sees it follow.
      await mine.evaluate(() => { const [d, l] = JSON.parse(localStorage.dress); localStorage.dress = JSON.stringify([d, l, [{ ...d, dark: false }, { ...d, dark: true }]]) })
      for (const theme of ['dark', 'light']) {
        await mine.emulateMedia({ colorScheme: theme })
        await mine.waitForFunction(t => document.documentElement.dataset.theme === t, theme)
      }
      // A press before the network is back shows the same page.
      await Promise.all([mine.waitForEvent('domcontentloaded'), mine.getByRole('button', { name: 'Reconnect' }).click()])
      await mine.getByRole('heading', { name: 'No connection right now' }).waitFor()
      await web.on()
      await mine.evaluate(() => { dispatchEvent(new Event('online')) })
      await mine.waitForFunction(() => window.gelabber)
      assert.equal(mine.url(), `${web.at}/s/7/c/9`)
    } finally { await close(); await web.off() }
  })

  it('APP-257 a new version of the page waits until the window loads again', {}, async page => {
    let build = 1
    const web = await site((path, body) => path === '/sw.js' ? `${body}\n// ${build}` : body), [mine, close] = await free(page)
    try {
      await mine.goto(web.at)
      await mine.evaluate(() => navigator.serviceWorker.ready)
      build = 2
      const waits = await mine.evaluate(async () => {
        window.stays = true
        const worker = await navigator.serviceWorker.ready
        await worker.update()
        const fresh = worker.installing ?? worker.waiting
        if (fresh.state !== 'installed') await new Promise(done => { fresh.onstatechange = () => fresh.state === 'installed' && done() })
        return !!worker.waiting && worker.active !== worker.waiting
      })
      assert.ok(waits)
      assert.ok(await mine.evaluate(() => window.stays))
    } finally { await close(); await web.off() }
  })

  it('APP-251 what another app shares waits in the browser, for its person and until it is taken', {}, async page => {
    const web = await site(), [mine, close] = await free(page)
    try {
      await mine.goto(web.at)
      await mine.evaluate(async () => {
        await navigator.serviceWorker.ready
        if (!navigator.serviceWorker.controller) await new Promise(done => { navigator.serviceWorker.oncontrollerchange = done })
      }).catch(() => {})
      await mine.reload()
      // As the system does it: a form is sent to the address that the manifest names.
      const { share_target: to } = JSON.parse(await readFile(`${OUT.pathname}/manifest.webmanifest`))
      await Promise.all([mine.waitForURL('**/share'), mine.evaluate(({ action, method, enctype, params }) => {
        const form = Object.assign(document.createElement('form'), { action, method, enctype })
        const field = (name, value) => form.append(Object.assign(document.createElement('textarea'), { name, value }))
        field(params.text, 'Schau mal'); field(params.url, 'https://example.org/a')
        const files = Object.assign(document.createElement('input'), { type: 'file', name: params.files[0].name }), all = new DataTransfer()
        all.items.add(new File(['abc'], 'see.png', { type: 'image/png' }))
        files.files = all.files
        form.append(files)
        document.body.append(form)
        form.submit()
      }, to)])
      const seen = owner => mine.evaluate(async owner => {
        const { takeShare, told } = await import('/share.js')
        const had = await takeShare(owner)
        return had && [told(had), ...await Promise.all(had.files.map(async f => `${f.name} ${f.type} ${await f.text()}`))]
      }, owner)
      const all = ['Schau mal\nhttps://example.org/a', 'see.png image/png abc']
      assert.deepEqual(await seen('1'), all)
      // A second look, as after loading the page again.
      assert.deepEqual(await seen('1'), all)
      assert.equal(await seen('2'), null)
      assert.equal(await seen('1'), null)
    } finally { await close(); await web.off() }
  })

  it('APP-020 the page that stands in for a server that does not answer asks again by itself and says when', {}, async page => {
    await serve(page)
    let down = true
    await page.route(`${ORIGIN}/`, route => down ? route.abort() : route.fallback())
    await page.clock.install()
    // The device has a network. In a container without one the browsers say otherwise.
    await page.addInitScript(() => Object.defineProperty(navigator, 'onLine', { value: true }))
    await page.goto(`${ORIGIN}/offline.html`)
    await page.getByText('Nächster Versuch in 2 s').waitFor()
    await page.clock.runFor(2000)
    await page.getByText('Nächster Versuch in 5 s').waitFor()
    down = false
    await page.clock.runFor(5000)
    await control(page, 'Passwort').waitFor()
    page.problems = page.problems.filter(p => !p.includes('Failed to load resource') && !p.includes('NetworkError') && !p.includes('access control') && !p.includes('Load failed'))
  })

  it('APP-003 the page speaks the first German or English of the list that the browser has, else English, and then what was shown last', {}, async page => {
    await serve(page)
    await page.addInitScript({ content: 'window.name && Object.defineProperty(navigator, "languages", { value: JSON.parse(window.name), configurable: true })' })
    const speaks = async (list, word, lang) => {
      await page.evaluate(l => { window.name = JSON.stringify(l) }, list)
      await page.goto(ORIGIN)
      await control(page, word).waitFor()
      assert.equal(await page.evaluate(() => document.documentElement.lang), lang)
      await page.evaluate(() => localStorage.clear())
    }
    await page.goto(ORIGIN)
    await control(page, 'Passwort').waitFor()
    await speaks(['fr', 'de-AT', 'en'], 'Passwort', 'de')
    await speaks(['fr-FR', 'en-US', 'de'], 'Password', 'en')
    await speaks(['da', 'den'], 'Password', 'en')
    // Whoever chose another one keeps it, whatever the browser says.
    await page.evaluate(() => { window.name = JSON.stringify(['de']) })
    await page.goto(ORIGIN)
    await control(page, 'Passwort').waitFor()
    await page.getByRole('button', { name: 'English' }).click()
    await control(page, 'Password').waitFor()
    await page.reload()
    await control(page, 'Password').waitFor()
  })
})
