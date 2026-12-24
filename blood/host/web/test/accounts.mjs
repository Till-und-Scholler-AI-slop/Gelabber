// usage: node accounts.mjs SERVER : one person's account in a real Chromium at the real server program: a mail over SMTP,
// a passkey from the browser's own authenticator, a code that a camera reads, and the archive. OUT=folder keeps pictures.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createServer } from 'node:net'
import { launch, control } from './site.mjs'
import { serve } from './program.mjs'

// An office that takes every mail and keeps it.
const mails = []
const office = createServer(s => {
  let left = '', data = null
  const say = line => s.write(`${line}\r\n`)
  say('220 office')
  s.on('error', () => {})
  s.on('data', bytes => {
    left += bytes
    for (let i; (i = left.indexOf('\r\n')) >= 0;) {
      const line = left.slice(0, i); left = left.slice(i + 2)
      if (data) { if (line === '.') { mails.push(data.join('\r\n')); data = null; say('250 taken') } else data.push(line) }
      else if (line === 'DATA') { data = []; say('354 go on') }
      else if (line === 'QUIT') { say('221 bye'); s.end() }
      else say(line.startsWith('EHLO') ? '250 office' : '250 ok')
    }
  })
})
await new Promise(ok => office.listen(0, '127.0.0.1', ok))
/** The link in the next mail. */
async function link() {
  for (let i = 0; i < 100 && !mails.length; i++) await new Promise(ok => setTimeout(ok, 50))
  const mail = mails.shift(), text = Buffer.from(mail.slice(mail.indexOf('\r\n\r\n')), 'base64').toString()
  return text.match(/http:\S+/)[0]
}

const { url } = await serve(process.argv[2], () => ({ GELABBER_MAIL: `smtp+plain://127.0.0.1:${office.address().port}` }))
setTimeout(() => { console.error('FAILED: not done within three minutes'); process.exit(1) }, 180_000)
const browser = await launch('chromium')
const problems = [], pages = []
async function device() {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: 'de-DE', colorScheme: 'dark', serviceWorkers: 'block' })
  const page = await context.newPage()
  // No test opens a camera: the picture is a canvas, and the reader finds what the test puts there.
  await page.addInitScript(() => {
    navigator.mediaDevices.getUserMedia = async () => { const c = document.createElement('canvas'); c.getContext('2d').fillRect(0, 0, 9, 9); return c.captureStream(5) }
    globalThis.BarcodeDetector = class { async detect() { return globalThis.inFront ? [{ rawValue: globalThis.inFront }] : [] } }
  })
  page.setDefaultTimeout(8000)
  page.on('pageerror', e => problems.push(String(e)))
  page.on('console', m => { if (m.type() === 'error' && !/status of 4\d\d|WebSocket connection/.test(m.text())) problems.push(m.text()) })
  pages.push(page)
  return page
}
const step = async (what, run) => {
  const t = performance.now()
  try { await run(); assert.deepEqual(problems, []) } catch (e) {
    console.error(`FAILED: ${what}: ${String(e).split('\n').slice(0, 4).join(' ')}`, problems)
    for (const [i, page] of pages.entries()) if (process.env.OUT) await page.screenshot({ path: `${process.env.OUT}/failed-account-${i}.png` })
    process.exit(1)
  }
  console.log(`ok: ${what} (${Math.round(performance.now() - t)} ms)`)
}
const press = (page, name) => control(page, name).click()
const sees = (page, text) => page.getByText(text, { exact: false }).first().waitFor()

const here = await device()
await step('register, and confirm the address with the link of a mail', async () => {
  await here.goto(`${url}/register`)
  await control(here, 'Anzeigename').fill('Anna')
  await control(here, 'E-Mail-Adresse').fill('anna@example.org')
  await control(here, 'Passwort').fill('right horse')
  await press(here, 'Konto erstellen')
  await here.goto(await link())
  await control(here, 'Passwort').fill('right horse')
  await press(here, 'Bestätigen')
  await sees(here, 'Du bist noch auf keinem Server')
})
await step('add a passkey, and sign in with nothing but it', async () => {
  const cdp = await here.context().newCDPSession(here)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } })
  await here.goto(`${url}/settings/security`)
  await press(here, 'Passkey hinzufügen')
  await control(here, 'Name').fill('Laptop')
  await control(here, 'Aktuelles Passwort').fill('right horse')
  await here.keyboard.press('Enter')
  await sees(here, 'Der Passkey ist hinzugefügt.')
  await here.goto(url)
  await press(here, 'Dein Konto')
  await press(here, 'Abmelden')
  await here.getByRole('dialog').getByRole('button', { name: 'Abmelden' }).click()
  await press(here, 'Mit Passkey anmelden')
  await sees(here, 'Du bist noch auf keinem Server')
})
await step('let a new device in by its code before the camera', async () => {
  const there = await device()
  await there.goto(`${url}/login`)
  // Until the server has said that there are passkeys, their button is missing above this one.
  await control(there, 'Mit Passkey anmelden').waitFor()
  await press(there, 'Mit einem anderen Gerät anmelden')
  const code = (await there.getByText(/^[A-Z0-9]{4}-[A-Z0-9]{4}$/).textContent()).replace('-', '')
  await here.goto(`${url}/settings/security`)
  await press(here, 'Neues Gerät anmelden')
  await press(here, 'QR-Code scannen')
  await here.evaluate(c => { globalThis.inFront = c }, `${url}/approve-device#${code}`)
  await sees(here, 'Ist das dein Gerät?')
  await press(here, 'Anmelden')
  await sees(there, 'Du bist noch auf keinem Server')
})
await step('download an archive that another program can open', async () => {
  mails.length = 0
  await press(here, 'Export anfordern')
  await here.getByRole('dialog').getByRole('button', { name: 'Export anfordern' }).click()
  await sees(here, 'Bereit bis')
  assert.equal(await link(), `${url}/settings/security`)
  const [file] = await Promise.all([here.waitForEvent('download'), press(here, 'Herunterladen')])
  assert.match(file.suggestedFilename(), /^gelabber-export-\d{4}-\d\d-\d\d\.zip$/)
  const path = await file.path()
  execFileSync('unzip', ['-t', path])
  const account = JSON.parse(execFileSync('unzip', ['-p', path, 'account.json']))
  assert.match(JSON.stringify(account), /anna@example\.org/)
})
await browser.close()
office.close()
process.exit(0)
