// usage: node live.mjs SERVER : two people, each in a Chromium of their own, at the real server program, which runs on
// a free port with an empty folder. Leaves nothing behind; OUT=folder keeps pictures.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { launch, control } from './site.mjs'

const [program] = process.argv.slice(2)
const folder = mkdtempSync(`${tmpdir()}/gelabber-live-`)
const port = await new Promise(ok => { const s = createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)) }) })
const url = `http://localhost:${port}`
let server
async function start() {
  const env = { ...process.env, GELABBER_ADDRESS: `127.0.0.1:${port}`, GELABBER_DATA: `${folder}/data`, GELABBER_WEB: new URL('../../../.out/web', import.meta.url).pathname }
  server = spawn(program, { env, stdio: ['ignore', 'ignore', 'inherit'] })
  for (let i = 0; i < 100; i++) try { await fetch(url); return } catch { await new Promise(ok => setTimeout(ok, 50)) }
  throw Error('the server does not start')
}
const stop = () => new Promise(ok => { server.once('exit', ok); server.kill('SIGKILL') })
process.on('exit', () => { server?.kill('SIGKILL'); rmSync(folder, { recursive: true, force: true }) })
await start()
setTimeout(() => { console.error('FAILED: not done within 50 seconds'); process.exit(1) }, 50_000)
const browser = await launch('chromium')
const problems = []
const picture = async (page, name) => { if (process.env.OUT) await page.screenshot({ path: `${process.env.OUT}/${name}.png` }) }
const step = async (what, run) => {
  const t = performance.now()
  try { await run() } catch (e) {
    console.error(`FAILED: ${what}: ${String(e).split('\n').slice(0, 14).join(' ')}`, problems)
    for (const [name, page] of [['till', till], ['rafi', rafi]]) await picture(page, `failed-${name}`)
    process.exit(1)
  }
  console.log(`ok: ${what} (${Math.round(performance.now() - t)} ms)`)
}

const VOICES = { till: 440, rafi: 620 }
async function person(name, language) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: language, colorScheme: 'dark', permissions: ['clipboard-read', 'clipboard-write'], serviceWorkers: 'block' })
  const page = await context.newPage()
  // A voice out of numbers: no test opens a microphone or a loudspeaker.
  await page.addInitScript(how => { globalThis.gelabberSynthetic = how }, { voice: VOICES[name], hears: Object.values(VOICES), camera: { width: 640, height: 360, fps: 15 }, live: { width: 1280, height: 720, fps: 10 } })
  page.setDefaultTimeout(8000)
  page.on('pageerror', e => problems.push(`${name}: ${e}`))
  page.on('console', m => { if (m.type() === 'error' && !/ERR_CONNECTION_REFUSED|ERR_QUIC_PROTOCOL_ERROR|QUIC_TLS_CERTIFICATE_UNKNOWN|WebSocket connection|status of 409/.test(m.text())) problems.push(`${name}: ${m.text()}`) })
  await page.goto(url)
  return page
}
const press = (page, name) => control(page, name).click()
const says = (page, text) => page.getByRole('feed').getByText(text, { exact: true })
const write = async (page, text) => { await page.locator('main textarea').last().fill(text); await page.keyboard.press('Enter') }

const till = await person('till', 'de-DE'), rafi = await person('rafi', 'en-GB')
await step('register, in German and in English', async () => {
  await press(till, 'Konto erstellen')
  await control(till, 'E-Mail-Adresse').fill('till@example.org')
  await control(till, 'Anzeigename').fill('Till')
  await control(till, 'Benutzername').fill('till')
  await control(till, 'Passwort').fill('right horse')
  await press(till, 'Konto erstellen')
  await till.getByText('Du bist noch auf keinem Server').waitFor()
  await press(rafi, 'Create account')
  await control(rafi, 'Email address').fill('rafi@example.org')
  await control(rafi, 'Display name').fill('Rafi')
  await control(rafi, 'Username').fill('till')
  await control(rafi, 'Password').fill('right horse')
  await press(rafi, 'Create account')
  await rafi.getByText('taken', { exact: false }).waitFor()
  await control(rafi, 'Username').fill('rafi')
  await press(rafi, 'Create account')
  await rafi.getByText('You are not on a server yet').waitFor()
})
await step('create a server and join it', async () => {
  await till.locator('button', { hasText: 'Server erstellen' }).click()
  await control(till, 'Name des Servers').fill('Sofa')
  await press(till, 'Erstellen')
  await till.getByRole('feed').waitFor()
  await press(till, 'Servermenü')
  await press(till, 'Leute einladen')
  await press(till, 'Link kopieren')
  await press(till, 'Schließen')
  const link = await till.evaluate(() => navigator.clipboard.readText())
  await press(rafi, 'Add a server')
  await press(rafi, 'Join')
  await control(rafi, 'Invite link or code').fill(link)
  await rafi.keyboard.press('Enter')
  await rafi.getByText('Till invites you.').waitFor()
  await press(rafi, 'Join')
  await rafi.getByRole('feed').waitFor()
  await till.getByText('@rafi').waitFor()
})
await step('create a channel', async () => {
  await press(till, 'Textkanal erstellen')
  await control(till, 'Name des Kanals').fill('Neue Fotos')
  await press(till, 'Erstellen')
  await control(till, 'Nachricht an #neue-fotos').waitFor()
  await press(rafi, 'neue-fotos')
})
/** Until `page` has heard the voice of `whom`, or for half a second has not. */
const hears = async (page, whom, on = true) => {
  for (let i = 0; i < 40; i++) {
    const s = await page.evaluate(() => globalThis.gelabberCall?.state()), level = s?.seen.tones[VOICES[whom]] ?? []
    if (on ? level.some(l => l > 0.15) : level.length > 1 && level.every(l => l < 0.02)) return s
    await page.waitForTimeout(250)
  }
  throw Error(`${on ? 'does not hear' : 'still hears'} ${whom}`)
}
/** Waits until a box shows a picture and not one colour. */
const plays = (page, source) => page.waitForFunction(source => {
  const from = document.querySelector(`[data-stream$=${source}] canvas`)
  if (!from?.width) return false
  const pen = new OffscreenCanvas(32, 18).getContext('2d')
  pen.drawImage(from, 0, 0, 32, 18)
  return new Set(pen.getImageData(0, 0, 32, 18).data).size > 8
}, source)
await step('a call: join, hear, mute, leave', async () => {
  await press(till, 'Sprachkanal erstellen')
  await control(till, 'Name des Kanals').fill('Küche')
  await press(till, 'Erstellen')
  await press(till, 'Küche')
  await press(till, 'Beitreten')
  await rafi.getByRole('listitem', { name: 'Till' }).first().waitFor()
  await press(rafi, 'Küche')
  await press(rafi, 'Join')
  const { links } = await hears(rafi, 'till')
  await hears(till, 'rafi')
  assert.equal(links.Main, 'webtransport')
  assert.equal(await till.getByRole('listitem', { name: 'Rafi, spricht' }).count(), 2)
  // Both ends measure, over the same connection.
  for (const [page, word] of [[till, /^Verbindung: gut · \d+ ms · /], [rafi, /^Connection: good · \d+ ms · /]]) await page.getByRole('button', { name: word }).first().waitFor()
  await picture(till, 'call')
  // Till shows himself and goes live; Rafi sees the camera at once and the Live after a press.
  await press(till, 'Kamera einschalten')
  await till.getByRole('dialog').waitFor()
  assert.equal(await rafi.locator('[data-stream]').count(), 0)
  await till.getByRole('dialog').getByRole('button', { name: 'Kamera einschalten' }).click()
  await plays(rafi, 'Camera')
  await press(till, 'Live gehen')
  await rafi.getByRole('button', { name: 'Watch: Live of Till' }).waitFor()
  assert.equal(await rafi.locator('[data-stream$=Live]').count(), 0)
  await press(rafi, 'Watch: Live of Till')
  await plays(rafi, 'Live')
  await picture(rafi, 'watching')
  // Under another page its sound goes on, and the camera is not fetched any more.
  await press(rafi, 'neue-fotos')
  await rafi.waitForFunction(() => !document.querySelector('[data-stream]'))
  await press(rafi, 'Küche')
  await plays(rafi, 'Live')
  await press(till, 'Live beenden')
  await rafi.locator('[data-stream$=Live]').waitFor({ state: 'detached' })
  // The server starts anew while both talk. Nobody presses anything.
  await stop()
  await till.getByText('Verbindung unterbrochen, wird wiederhergestellt …').first().waitFor()
  await start()
  await till.getByText('Verbindung unterbrochen, wird wiederhergestellt …').first().waitFor({ state: 'detached' })
  await hears(rafi, 'till')
  await hears(till, 'rafi')
  await press(rafi, 'Turn microphone off')
  await till.getByRole('listitem', { name: 'Rafi, stumm' }).first().waitFor()
  await hears(till, 'rafi', false)
  await press(rafi, 'Leave')
  await till.getByRole('listitem', { name: 'Rafi, stumm' }).first().waitFor({ state: 'detached' })
  await press(till, 'Verlassen')
  await till.getByText('Noch niemand hier').waitFor()
  await press(till, 'neue-fotos')
  await press(rafi, 'neue-fotos')
})
await step('VOX-159 VOX-164 the browser asks before a call is closed, and a reload comes back into the call', async () => {
  const asked = []
  till.on('dialog', d => { asked.push(d.type()); d.accept() })
  await press(till, 'Küche')
  await press(till, 'Beitreten')
  await press(rafi, 'Küche')
  await press(rafi, 'Join')
  // It stayed off since the last call.
  await press(rafi, 'Turn microphone on')
  await hears(till, 'rafi')
  await press(rafi, 'neue-fotos')
  // Whoever duplicates the tab now takes this along, and must not come into the call by it.
  assert.deepEqual(await till.evaluate(() => [sessionStorage.getItem('g.tab.call') !== null, sessionStorage.getItem('gone')]), [true, null])
  await till.reload()
  await till.getByText('Wieder im Anruf in „Küche“').waitFor()
  await hears(rafi, 'till')
  await hears(till, 'rafi')
  assert.deepEqual(asked, ['beforeunload'])
  await press(rafi, 'Leave')
  await control(till, 'Verlassen').first().click()
  await till.getByText('Noch niemand hier').waitFor()
  await till.reload()
  await press(till, 'neue-fotos')
  assert.equal(asked.length, 1)
})
await step('VOX-166 a call whose program does not load says so', async () => {
  await till.route('**/calls/calls.js', r => r.abort())
  await press(till, 'Küche')
  await press(till, 'Beitreten')
  await till.getByText('Der Teil für Anrufe ließ sich nicht laden', { exact: false }).waitFor()
  await picture(till, 'call-not-loaded')
  await till.unroute('**/calls/calls.js')
  problems.splice(0, problems.length, ...problems.filter(p => !/ERR_FAILED/.test(p)))
  await press(till, 'Neu laden')
  await press(till, 'Beitreten')
  await till.waitForFunction(() => globalThis.gelabberCall)
  await press(till, 'Verlassen')
  await press(till, 'neue-fotos')
})
await step('messages, edited and deleted', async () => {
  await write(till, 'Hallo **zusammen**')
  await says(rafi, 'zusammen').waitFor()
  await write(till, 'Zweite')
  await says(till, 'Zweite').click({ button: 'right' })
  await press(till, 'Bearbeiten')
  await till.getByRole('feed').locator('textarea').fill('Zweite, besser')
  await till.keyboard.press('Enter')
  await says(till, 'Zweite, besser').click({ button: 'right' })
  await press(till, 'Löschen')
  await press(till, 'Löschen')
  await says(till, 'Zweite, besser').waitFor({ state: 'detached' })
})
await step('MSG-071 OPS-151 a picture, which only the people of its channel can load, also in parts', async () => {
  const png = await rafi.screenshot()
  await till.locator('input[type=file]').setInputFiles({ name: 'bild.png', mimeType: 'image/png', buffer: png })
  await till.getByText('bild.png').waitFor()
  await control(till, 'Senden').and(till.locator(':enabled')).waitFor()
  await write(till, 'Mit Bild')
  const img = till.getByRole('feed').locator('img')
  await img.waitFor()
  await till.waitForFunction(() => [...document.querySelectorAll('[role=feed] img')].every(i => i.complete && i.naturalWidth === 1280))
  await picture(till, 'picture')
  const theirs = rafi.getByRole('feed').locator('img')
  await theirs.waitFor()
  const src = new URL(await theirs.getAttribute('src'), url).href
  const [whole, part] = await rafi.evaluate(async src => {
    const all = await fetch(src), some = await fetch(src, { headers: { range: 'bytes=2-9' } })
    return [[all.status, [...new Uint8Array(await all.arrayBuffer())]], [some.status, some.headers.get('content-range'), [...new Uint8Array(await some.arrayBuffer())]]]
  }, src)
  assert.equal(whole[0], 200)
  assert.deepEqual(part, [206, `bytes 2-9/${whole[1].length}`, whole[1].slice(2, 10)])
  // This request carries no session.
  assert.equal((await fetch(src)).status, 401)
})
await step('110 messages and back up to the first', async () => {
  // Nobody may send more than 60 in a minute.
  for (let i = 1; i <= 110; i++) await write(i <= 52 ? till : rafi, `Nummer ${i}`)
  await says(till, 'Nummer 110').waitFor()
  await till.reload()
  await press(till, 'neue-fotos')
  await says(till, 'Nummer 110').waitFor()
  assert.equal(await says(till, 'Nummer 1').count(), 0)
  for (let i = 0; i < 40 && !await says(till, 'Nummer 1').count(); i++) { await till.getByRole('feed').evaluate(f => { f.scrollTop -= 700 }); await till.waitForTimeout(40) }
  await says(till, 'Nummer 1').waitFor()
})
await step('the server goes away and comes back, and a message written meanwhile arrives once', async () => {
  await stop()
  await write(till, 'Von unterwegs')
  await till.getByText('Keine Verbindung.', { exact: false }).waitFor()
  await picture(till, 'gone')
  await start()
  await press(till, 'Erneut verbinden')
  await till.getByText('Keine Verbindung.', { exact: false }).waitFor({ state: 'detached' })
  await write(till, 'Wieder da')
  await says(rafi, 'Wieder da').waitFor()
  await till.reload()
  await press(till, 'neue-fotos')
  await says(till, 'Von unterwegs').waitFor()
  assert.equal(await says(till, 'Von unterwegs').count(), 1)
})
await step('sign out', async () => {
  await press(till, 'Dein Konto')
  await press(till, 'Abmelden')
  await till.getByRole('dialog').getByRole('button', { name: 'Abmelden', exact: true }).click()
  await control(till, 'Anmelden').waitFor()
})
assert.deepEqual(problems, [])
await browser.close()
process.exit(0)
