// usage: node live.mjs SERVER : two people, each in a Chromium of their own, at the real server program, which runs on
// a free port with an empty folder. Leaves nothing behind; OUT=folder keeps pictures.
import assert from 'node:assert/strict'
import { launch, control, brittle } from './site.mjs'
import { serve } from './program.mjs'

const { url, numbers, start, stop } = await serve(process.argv[2], port => ({ GELABBER_CALLS: `[::1]:${port}`, GELABBER_CALLS_PUBLIC: `calls.localhost:${port}` }))
setTimeout(() => { console.error('FAILED: not done within three minutes'); process.exit(1) }, 180_000)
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
async function person(name, language, before = () => {}) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: language, colorScheme: 'dark', permissions: ['clipboard-read', 'clipboard-write'], serviceWorkers: 'block' })
  const page = await context.newPage()
  // A voice out of numbers: no test opens a microphone or a loudspeaker.
  await page.addInitScript(how => { globalThis.gelabberSynthetic = how }, { voice: VOICES[name], hears: Object.values(VOICES), camera: { width: 640, height: 360, fps: 15 }, live: { width: 1280, height: 720, fps: 10 } })
  await page.addInitScript(before)
  await brittle(page)
  page.setDefaultTimeout(8000)
  page.on('pageerror', e => problems.push(`${name}: ${e}`))
  // Workers fetch files too, and go on without them.
  page.on('response', r => { if (r.status() === 404 && new URL(r.url()).pathname.startsWith('/_')) problems.push(`${name}: ${r.url()} is not there`) })
  page.on('console', m => { if (m.type() === 'error' && !/ERR_CONNECTION_REFUSED|ERR_QUIC_PROTOCOL_ERROR|QUIC_TLS_CERTIFICATE_UNKNOWN|WebSocket connection|status of (409|502)/.test(m.text())) problems.push(`${name}: ${m.text()}`) })
  await page.goto(url)
  return page
}
const press = (page, name) => control(page, name).click()
/** The conversation; the list of members beside it is a feed as well. */
const feed = page => page.getByRole('feed', { name: /^(Nachrichten|Messages)$/ })
const says = (page, text) => feed(page).getByText(text, { exact: true })
const write = async (page, text) => { await page.locator('main textarea').last().fill(text); await page.keyboard.press('Enter') }

// Till's browser is one that has only the window for videos.
const till = await person('till', 'de-DE', () => { delete window.documentPictureInPicture }), rafi = await person('rafi', 'en-GB')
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
  await press(till, 'Link kopieren')
  await press(till, 'Schließen')
  const link = await till.evaluate(() => navigator.clipboard.readText())
  await press(rafi, 'Add a server')
  await press(rafi, 'Join')
  await control(rafi, 'Invite link or code').fill(link)
  await rafi.keyboard.press('Enter')
  await rafi.getByText('Till invites you.').waitFor()
  await press(rafi, 'Join')
  await feed(rafi).waitFor()
  await till.getByText('2 Mitglieder').waitFor()
})
await step('create a channel', async () => {
  await press(till, 'Kanal in „Textkanäle“ erstellen')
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
const plays = (page, source, where = 'page') => page.waitForFunction(([source, where]) => {
  const from = where === 'video' ? document.pictureInPictureElement : (where === 'own' ? documentPictureInPicture.window?.document : document)?.querySelector(`[data-stream$=${source}] canvas`)
  if (!(from?.videoWidth ?? from?.width)) return false
  const pen = new OffscreenCanvas(32, 18).getContext('2d')
  pen.drawImage(from, 0, 0, 32, 18)
  return new Set(pen.getImageData(0, 0, 32, 18).data).size > 8
}, [source, where])
await step('OPS-080 OPS-276 a call at an address of its own: join, hear, count, mute, leave', async () => {
  await press(till, 'Kanal in „Sprachkanäle“ erstellen')
  await press(till, 'Sprache')
  await control(till, 'Name des Kanals').fill('Küche')
  await press(till, 'Erstellen')
  await press(till, 'Küche')
  await press(till, 'Beitreten')
  await rafi.getByRole('listitem', { name: 'Till' }).first().waitFor()
  await press(rafi, 'Küche')
  await press(rafi, 'Join')
  const { links } = await hears(rafi, 'till')
  await hears(till, 'rafi')
  assert.equal(links.Main, process.env.GELABBER_LINK ?? 'webtransport')
  // The thread of the calls tells its numbers every two seconds.
  const counted = async () => { const text = await (await fetch(numbers)).text(); return /^gelabber_call_people 2$/m.test(text) && /^gelabber_call_sent_bytes_total [1-9]/m.test(text) }
  while (!await counted()) await new Promise(ok => setTimeout(ok, 200))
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
  // Till lets the members see a picture of it, which goes over the server.
  await press(till, 'Dein Live: 1 schaut zu')
  await press(till, 'Vorschaubild zeigen')
  // Over another page the Live goes on in a small view, and the camera is not fetched any more.
  await press(rafi, 'neue-fotos')
  await rafi.locator('[data-corner] [data-stream$=Live]').waitFor()
  await rafi.waitForFunction(() => !document.querySelector('[data-stream$=Camera]'))
  await plays(rafi, 'Live')
  await rafi.waitForFunction(() => { const i = document.querySelector('img[src^="/api/stills/"]'); return i?.complete && i.naturalWidth === 640 })
  await press(rafi, 'Küche')
  await plays(rafi, 'Live')
  // VOX-116: it moves into a window of its own and back, in the browser that has pages for that and in the other one.
  await press(rafi, 'More: Live of Till')
  await press(rafi, 'Own window')
  await plays(rafi, 'Live', 'own')
  await picture(rafi, 'apart')
  await rafi.evaluate(() => documentPictureInPicture.window.document.querySelector('.apart-back').click())
  await plays(rafi, 'Live')
  await press(rafi, 'Turn camera on')
  await rafi.getByRole('dialog').getByRole('button', { name: 'Turn camera on' }).click()
  await plays(till, 'Camera')
  await press(till, 'Mehr: Kamera von Rafi')
  await press(till, 'Eigenes Fenster')
  await plays(till, '', 'video')
  assert.equal(await till.evaluate(() => document.pictureInPictureElement.srcObject.getAudioTracks().length), 0)
  await till.evaluate(() => document.exitPictureInPicture())
  await till.waitForFunction(() => !document.querySelector('.apart-room'))
  await press(rafi, 'Turn camera off')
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
await step('APP-015 a client that breaks in a call says so in its place, and the call goes on with camera and Live', async () => {
  await press(till, 'Küche')
  await press(till, 'Beitreten')
  await press(till, 'Kamera einschalten')
  await till.getByRole('dialog').getByRole('button', { name: 'Kamera einschalten' }).click()
  await press(till, 'Live gehen')
  await press(rafi, 'Küche')
  await press(rafi, 'Join')
  await press(rafi, 'Turn microphone on')
  await press(rafi, 'Watch: Live of Till')
  await plays(rafi, 'Live')
  await plays(rafi, 'Camera')
  await hears(till, 'rafi')
  // Whoever breaks within five seconds of their start gets the card of the whole page.
  for (const page of [till, rafi]) await page.waitForFunction(() => performance.now() > 5500)
  // The numbers of the seats are in the names of the pictures. Whoever came anew would have another one.
  const boxes = () => rafi.evaluate(() => [...document.querySelectorAll('[data-stream]')].map(el => el.dataset.stream).sort())
  const before = await boxes()
  await rafi.evaluate(() => { for (const el of document.querySelectorAll('[data-stream]')) el.stays = true })
  const crash = async (page, said) => {
    await page.evaluate(() => { gelabberCall.stays = true; globalThis.breaks = true; dispatchEvent(new Event('online')) })
    await page.getByText(said).waitFor()
    assert.ok(await page.evaluate(() => gelabberCall.stays))
  }
  await crash(till, 'Der Rest von Gelabber und dein Anruf laufen weiter.')
  await control(till, 'Dein Live: 1 schaut zu').waitFor()
  await picture(till, 'broken-in-call')
  await hears(till, 'rafi')
  await hears(rafi, 'till')
  await plays(rafi, 'Live')
  assert.deepEqual(await boxes(), before)
  assert.ok(await rafi.evaluate(() => [...document.querySelectorAll('[data-stream]')].every(el => el.stays)))
  // The one who watches goes on watching, without another press.
  await press(rafi, 'neue-fotos')
  await rafi.locator('[data-corner] [data-stream$=Live]').waitFor()
  await crash(rafi, 'The rest of Gelabber and your call keep going.')
  await press(rafi, 'Küche')
  await plays(rafi, 'Live')
  await plays(rafi, 'Camera')
  assert.deepEqual(await boxes(), before)
  await hears(rafi, 'till')
  await picture(rafi, 'after-a-crash')
  // The new client has the whole call in its hands.
  await press(till, 'Erneut versuchen')
  await till.locator('main [data-stream="0 Live"]').waitFor()
  await press(till, 'Dein Live: 1 schaut zu')
  await press(till, 'Beenden')
  await press(till, 'Kamera ausschalten')
  await rafi.waitForFunction(() => !document.querySelector('[data-stream]'))
  await press(rafi, 'Turn microphone off')
  await hears(till, 'rafi', false)
  await press(rafi, 'Leave')
  await press(till, 'Verlassen')
  await till.getByText('Noch niemand hier').waitFor()
  // The new client sends a picture of the Live at once, which may be too soon after the last one. It tries again.
  problems.splice(0, problems.length, ...problems.filter(p => !/RuntimeError: unreachable|status of 429/.test(p)))
  await press(till, 'neue-fotos')
  // Without a call a reload costs nothing, and it is the way back to the page that broke.
  await press(rafi, 'neue-fotos')
  await press(rafi, 'Reload')
  await rafi.locator('main textarea').waitFor()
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
await step('VOX-208 VOX-209 VOX-210 VOX-213 a call in a conversation: ring, answer, hear, hang up, and a call that nobody took', async () => {
  await press(till, 'Direktnachrichten')
  // Whoever is no friend yet can only be asked for a conversation, and not be called.
  await press(rafi, 'Direct messages')
  await press(rafi, 'Friends')
  await press(rafi, 'Add')
  await control(rafi, 'Username or friend code').fill('till')
  await press(rafi, 'Send request')
  await press(till, 'Freunde, 1 wartet')
  await press(till, 'Ausstehend, 1')
  await press(till, 'Annehmen: Rafi')
  await press(till, 'Alle')
  await press(till, 'Nachricht: Rafi')
  await press(till, 'Anrufen')
  // It rings on whatever page the other one is.
  await rafi.getByRole('region', { name: 'Till is calling' }).waitFor()
  await picture(rafi, 'rung')
  await press(rafi, 'Accept')
  await hears(rafi, 'till')
  await hears(till, 'rafi')
  assert.equal(await rafi.getByRole('region', { name: 'Till is calling' }).count(), 0)
  await picture(till, 'direct-call')
  await press(rafi, 'Leave')
  await press(till, 'Verlassen')
  await rafi.getByText('Till called, less than a minute.').first().waitFor()
  // The second one within two minutes does not ring, and the caller is told.
  await press(till, 'Anrufen')
  await till.getByText('Gerade erst angerufen').waitFor()
  assert.equal(await rafi.getByRole('region', { name: 'Till is calling' }).count(), 0)
  await press(till, 'Verlassen')
  await rafi.getByText('Till called, less than a minute.').first().waitFor()
  // The next step wants a page that has not loaded the program for calls.
  await till.reload()
  for (const page of [till, rafi]) { await page.getByRole('button', { name: /^Sofa/ }).first().click(); await press(page, 'neue-fotos') }
})
await step('VOX-166 a call whose program does not load says so', async () => {
  // Each of its parts, as after an update that took the old ones away.
  for (const part of ['calls.js', 'calls.wasm', 'worker.js']) {
    const gone = `**/calls/${part}`
    await till.route(gone, r => part === 'calls.wasm' ? r.fulfill({ status: 404, body: '' }) : r.abort())
    // It was loaded soon after the start.
    await till.reload()
    await press(till, 'Küche')
    await press(till, 'Beitreten')
    await till.getByText('Der Teil für Anrufe ließ sich nicht laden', { exact: false }).waitFor()
    if (part === 'calls.js') await picture(till, 'call-not-loaded')
    await till.unroute(gone)
  }
  problems.splice(0, problems.length, ...problems.filter(p => !/ERR_FAILED|404|calls\.wasm is not there/.test(p)))
  await press(till, 'Neu laden')
  await press(till, 'Beitreten')
  await till.waitForFunction(() => globalThis.gelabberCall)
  await press(till, 'Verlassen')
  await press(till, 'neue-fotos')
})
// `force`, because on a Mac the menu opens with the press and then lies under the pointer when it is let go.
await step('messages, edited and deleted', async () => {
  await write(till, 'Hallo **zusammen**')
  await says(rafi, 'zusammen').waitFor()
  await write(till, 'Zweite')
  // A message has no menu before the server knows it, and Rafi reads it no earlier.
  await says(rafi, 'Zweite').waitFor()
  await control(till.locator('article', { hasText: 'Zweite' }), 'Bearbeiten').waitFor({ state: 'attached' })
  await says(till, 'Zweite').click({ button: 'right', force: true })
  // The tools of the message have a button of the same name.
  await till.getByRole('menuitem', { name: 'Bearbeiten' }).click()
  await feed(till).locator('textarea').fill('Zweite, besser')
  await till.keyboard.press('Enter')
  await says(rafi, 'Zweite, besser').waitFor()
  await says(till, 'Zweite, besser').click({ button: 'right', force: true })
  await till.getByRole('menuitem', { name: 'Löschen' }).click()
  await press(till, 'Löschen')
  await says(till, 'Zweite, besser').waitFor({ state: 'detached' })
})
await step('MSG-182 MSG-185 MSG-189 a forum: a post with a picture, an answer that comes in live, and its end', async () => {
  await press(till, 'Kanal in „Textkanäle“ erstellen')
  await press(till, 'Forum')
  await control(till, 'Name des Kanals').fill('Fragen')
  await press(till, 'Erstellen')
  await till.getByText('Noch kein Beitrag').waitFor()
  await press(rafi, 'fragen')
  await rafi.getByText('No posts yet').waitFor()
  await press(till, 'Neuer Beitrag')
  await control(till, 'Titel').fill('Wer bringt den Grill?')
  await control(till, 'Text').fill('Meiner ist **kaputt**.')
  await till.locator('input[type=file]').setInputFiles({ name: 'grill.png', mimeType: 'image/png', buffer: await rafi.screenshot() })
  await till.getByText('grill.png').waitFor()
  await picture(till, 'forum-new')
  await press(till, 'Veröffentlichen')
  await says(till, 'kaputt').waitFor()
  await picture(rafi, 'forum')
  await rafi.getByRole('button', { name: /^Wer bringt den Grill/ }).click()
  await control(rafi, 'Message Wer bringt den Grill?').waitFor()
  await write(rafi, 'Ich.')
  await says(till, 'Ich.').waitFor()
  await picture(till, 'post')
  await press(till, 'Aktionen für den Beitrag')
  await press(till, 'Beitrag schließen')
  await rafi.getByText('This post is closed.').waitFor()
  for (const page of [till, rafi]) await press(page, 'neue-fotos')
})
await step('MSG-142 an answer, a reaction and a pin arrive, and messages of a blocked person fold until they are unblocked', async () => {
  await write(till, 'Wer kommt mit?')
  const author = rafi.getByRole('feed').getByRole('link', { name: 'Till', exact: true }).first()
  await says(rafi, 'Wer kommt mit?').click({ button: 'right' })
  await press(rafi, 'Reply')
  await write(rafi, 'Me')
  // Whoever answered goes on writing without a click.
  await says(rafi, 'Me').waitFor()
  assert.equal(await rafi.evaluate(() => document.activeElement.tagName), 'TEXTAREA')
  // "zusammen" has the same two letters.
  await says(till, 'Me').waitFor()
  const answer = till.getByRole('article').filter({ hasText: 'Me' }).last()
  await answer.hover()
  await answer.getByRole('button', { name: /^Reaktion: / }).first().click()
  await rafi.getByRole('button', { name: /1 reaction$/ }).click()
  await till.getByRole('button', { name: /2 Reaktionen$/ }).waitFor()
  await answer.getByText('Me', { exact: true }).click({ button: 'right' })
  await press(till, 'Anheften')
  await till.getByRole('dialog').getByRole('button', { name: 'Anheften', exact: true }).click()
  await rafi.getByRole('feed').getByText('Pinned', { exact: true }).waitFor()
  await author.click({ button: 'right' })
  await press(rafi, 'Block')
  await rafi.getByRole('dialog').getByRole('button', { name: 'Block', exact: true }).click()
  await rafi.getByText('Reply to a blocked message').waitFor()
  assert.equal(await says(rafi, 'Wer kommt mit?').count(), 0)
  await picture(rafi, 'folded')
  await rafi.getByRole('button', { name: /blocked messages?: Show$/ }).last().click()
  await author.click({ button: 'right' })
  await press(rafi, 'Unblock')
  await rafi.getByText('Reply to a blocked message').waitFor({ state: 'detached' })
})
await step('MSG-071 OPS-151 a picture, which only the people of its channel can load, also in parts', async () => {
  const png = await rafi.screenshot()
  await till.locator('input[type=file]').setInputFiles({ name: 'bild.png', mimeType: 'image/png', buffer: png })
  await till.getByText('bild.png').waitFor()
  await control(till, 'Senden').and(till.locator(':enabled')).waitFor()
  await write(till, 'Mit Bild')
  // A conversation loads the small version, not the original.
  const img = feed(till).locator('img')
  await img.waitFor()
  await till.waitForFunction(() => [...document.querySelectorAll('[role=feed] img')].every(i => i.complete && i.naturalWidth === 800))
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
  for (let i = 0; i < 40 && !await says(till, 'Nummer 1').count(); i++) { await feed(till).evaluate(f => { f.scrollTop -= 700 }); await till.waitForTimeout(40) }
  await says(till, 'Nummer 1').waitFor()
})
await step('the server goes away and comes back, and a message written meanwhile arrives once', async () => {
  await stop()
  await write(till, 'Von unterwegs')
  await till.getByText('Keine Verbindung.', { exact: false }).waitFor()
  await picture(till, 'gone')
  await start()
  // It also comes back by itself, so the button may be gone before anybody presses it.
  const back = till.getByText('Keine Verbindung.', { exact: false }).waitFor({ state: 'detached' })
  await Promise.any([press(till, 'Erneut verbinden'), back])
  await back
  await write(till, 'Wieder da')
  await says(rafi, 'Wieder da').waitFor()
  await till.reload()
  await press(till, 'neue-fotos')
  await says(till, 'Von unterwegs').waitFor()
  assert.equal(await says(till, 'Von unterwegs').count(), 1)
})
// As docs/BOTS.md and docs/WEBHOOKS.md tell it to people who write programs, without any of our own code.
await step('SRV-220 SRV-223 SRV-228 SRV-239 a bot and a service take part from outside', async () => {
  const copied = () => till.evaluate(() => navigator.clipboard.readText())
  const [, server] = /\/s\/(\d+)/.exec(till.url())
  await till.goto(`${url}/s/${server}/settings/bots`)
  await press(till, 'Bot erstellen')
  await control(till, 'Name').fill('Wetterfrosch')
  await press(till, 'Erstellen')
  await press(till, 'Token kopieren')
  const headers = { authorization: `Bot ${await copied()}`, 'content-type': 'application/json' }
  const ask = async (path, body) => (await fetch(url + path, { headers, method: body ? 'POST' : 'GET', body: body && JSON.stringify(body) })).json()
  const [home] = await ask('/api/servers')
  const room = (await ask(`/api/servers/${home.id}`)).channels.find(c => c.name === 'neue-fotos')
  const line = new WebSocket(`${url.replace('http', 'ws')}/ws`, { headers }), heard = []
  line.onmessage = m => heard.push(JSON.parse(m.data))
  const hears = async what => { while (!heard.some(what)) await new Promise(ok => setTimeout(ok, 20)) }
  await new Promise(ok => { line.onopen = ok })
  line.send(JSON.stringify({ op: 's', s: home.id, c: room.id }))
  await hears(x => x.op === 'ok')
  await ask(`/api/channels/${room.id}/messages`, { content: 'Morgen wird es sonnig.' })
  await says(rafi, 'Morgen wird es sonnig.').waitFor()
  await write(rafi, 'Danke')
  await hears(x => x.op === 'e' && x.d?.content === 'Danke' && x.d.author.name === 'Rafi')
  line.close()
  await till.goto(`${url}/s/${server}/settings/integrations`)
  await press(till, 'Webhook erstellen')
  await press(till, 'Kanal: #allgemein')
  await press(till, '#neue-fotos')
  await control(till, 'Name').fill('Baustelle')
  await press(till, 'Erstellen')
  await press(till, 'Adresse kopieren')
  const posted = await fetch(await copied(), { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ content: 'Fertig um 14 Uhr.', username: 'Kran 3' }) })
  assert.equal(posted.status, 201)
  await says(rafi, 'Fertig um 14 Uhr.').waitFor()
  await picture(rafi, 'programs')
  await till.goto(`${url}/s/${server}/c/${room.id}`)
  await says(till, 'Fertig um 14 Uhr.').waitFor()
})
await step('SRV-206 MSG-097 an emoji of the server: add it and write it', async () => {
  const [, server] = /\/s\/(\d+)/.exec(till.url()), back = till.url()
  const png = await rafi.screenshot({ clip: { x: 0, y: 0, width: 300, height: 200 } })
  await till.goto(`${url}/s/${server}/settings/emoji`)
  await till.locator('input[type=file]').setInputFiles({ name: 'Welle.png', mimeType: 'image/png', buffer: png })
  await control(till, 'Name von :Welle:').waitFor()
  await picture(till, 'own-emoji')
  await till.goto(back)
  await write(till, 'Hallo :Welle:')
  const theirs = feed(rafi).getByRole('img', { name: ':Welle:' }).first()
  await theirs.waitFor()
  await rafi.waitForFunction(() => [...document.querySelectorAll('[role=feed] img')].some(i => i.alt === ':Welle:' && i.complete && i.naturalWidth > 0))
  await picture(rafi, 'own-emoji-written')
})
await step('VOX-039 VOX-083 VOX-125 with real capture: the filter loads, and a background, no background and another Live source go on at the other side', async () => {
  // Numbers instead of devices switch the filter off and never change their source. Chromium brings a camera and a
  // microphone of its own that open nothing of this computer.
  const other = await launch('chromium', ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream'])
  const context = await other.newContext({ viewport: { width: 1280, height: 800 }, locale: 'de-DE', colorScheme: 'dark', storageState: await till.context().storageState(), permissions: ['microphone', 'camera'], serviceWorkers: 'block' })
  const real = await context.newPage(), came = []
  real.setDefaultTimeout(8000)
  real.on('pageerror', e => problems.push(`real: ${e}`))
  real.on('response', r => { if (r.url().endsWith('.weights')) came.push(`${r.status()} ${r.url().split('/').at(-1)}`) })
  // A screen that is a page of its own: red the first time, blue the second, and never still.
  await real.addInitScript(() => {
    let k = 0
    navigator.mediaDevices.getDisplayMedia = async () => {
      const film = Object.assign(document.createElement('canvas'), { width: 1280, height: 720 }), pen = film.getContext('2d'), paint = k++ ? '#2828c8' : '#c82828'
      setInterval(() => { pen.fillStyle = paint; pen.fillRect(0, 0, 1280, 720); pen.fillStyle = '#fff'; pen.fillRect(performance.now() / 5 % 1200, 300, 80, 80) }, 60)
      return film.captureStream(15)
    }
  })
  /** Until the middle colour of what Rafi sees fits. A picture that stands still never gets there. */
  const shows = (source, fits) => rafi.waitForFunction(([source, fits]) => {
    const from = document.querySelector(`[data-stream$=${source}] canvas`)
    if (!from?.width) return false
    const pen = new OffscreenCanvas(1, 1).getContext('2d')
    pen.imageSmoothingQuality = 'high'
    pen.drawImage(from, 0, 0, 1, 1)
    const [r, g, b] = pen.getImageData(0, 0, 1, 1).data
    return { red: r > g + 60 && r > b + 60, blue: b > r + 60 && b > g + 60, green: g > r + 30 && g > b + 30, sea: b > g }[fits]
  }, [source, fits])
  await real.goto(url)
  await real.getByRole('button', { name: /^Sofa/ }).first().click()
  await press(real, 'Küche')
  await press(real, 'Beitreten')
  await press(rafi, 'Küche')
  await press(rafi, 'Join')
  await press(real, 'Kamera einschalten')
  await real.getByRole('dialog').getByRole('button', { name: 'Kamera einschalten' }).click()
  await shows('Camera', 'green')
  await press(real, 'Live gehen')
  await press(rafi, 'Watch: Live of Till')
  await shows('Live', 'red')
  await press(real, 'Dein Live: 1 schaut zu')
  await press(real, 'Etwas anderes zeigen')
  await shows('Live', 'blue')
  await real.evaluate(() => { history.pushState(null, '', '/settings/video'); dispatchEvent(new PopStateEvent('popstate')) })
  await real.getByRole('radio', { name: 'Meer', exact: true }).first().click()
  await shows('Camera', 'sea')
  await real.getByRole('radio', { name: 'Aus', exact: true }).first().click()
  await shows('Camera', 'green')
  assert.deepEqual([...new Set(came)].sort(), ['200 person.weights', '200 standard.weights'])
  await picture(rafi, 'real-capture')
  await other.close()
  await press(rafi, 'Leave')
  await press(rafi, 'neue-fotos')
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
