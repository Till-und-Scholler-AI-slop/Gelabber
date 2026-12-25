// Pictures, films, sound and the recorder. No device of the machine is opened: the parts of the browser
// that would do so are played by a few lines here.
import assert from 'node:assert/strict'
import { control, everywhere, ORIGIN, scene, serve } from './site.mjs'

everywhere(it => {
  it('the wheel goes on through the messages when the pointer comes to lie over the lines of a file', {}, async page => {
    await scene(page, 'files')
    const lines = page.locator('[role=feed] .files-code').first(), feed = page.locator('[role=feed]').first()
    await lines.scrollIntoViewIfNeeded()
    // There is more above, and nothing to scroll in the lines themselves.
    await feed.evaluate((f, el) => { f.scrollTop = Math.max(f.scrollTop, 40); el.scrollTop = 0 }, await lines.elementHandle())
    const from = await feed.evaluate(f => f.scrollTop), b = await lines.boundingBox()
    assert.ok(from > 0)
    await page.mouse.move(b.x + 60, Math.max(b.y + 20, 120))
    // Within 40 points of its end the list goes back there by itself.
    await page.mouse.wheel(0, -200)
    await page.waitForFunction(from => document.querySelector('[role=feed]').scrollTop < from, from)
  })

  it('the edges of a cut follow the arrow keys, and Escape leaves the cutting', {}, async page => {
    await scene(page, 'file-cut')
    const box = page.locator('.cut-box'), at = () => box.evaluate(e => e.style.translate.split(' ').map(parseFloat))
    await page.locator('.cut-grip-nw').focus()
    const [left, top] = await at()
    await page.keyboard.press('ArrowRight')
    await page.keyboard.press('Shift+ArrowDown')
    const [x, y] = await at()
    assert.ok(x > left && y > top, `${left} ${top} to ${x} ${y}`)
    await page.keyboard.press('Escape')
    await box.waitFor({ state: 'detached' })
  })

  it('MSG-063 the right button on a file in a message opens the menu of the file', {}, async page => {
    await scene(page, 'files')
    await page.getByText('900 B').click({ button: 'right' })
    await page.getByRole('menu', { name: 'Aktionen zur Datei' }).getByText('Link kopieren').waitFor()
  })

  it('the large view of a picture listens to plain keys', {}, async page => {
    await scene(page, 'viewer')
    await page.getByText('2/5').waitFor()
    await page.keyboard.press('ArrowRight')
    await page.getByText('3/5').waitFor()
    await page.keyboard.press('+')
    await page.getByText('150 %').waitFor()
    await page.keyboard.press('Escape')
    await page.waitForFunction(() => !document.querySelector('dialog[open]'))
  })

  it('the wheel makes the picture larger under the pointer, which then moves it, and a pull goes to the next one', {}, async page => {
    await scene(page, 'viewer')
    const picture = page.locator('dialog [data-stands]')
    await picture.waitFor()
    const was = await picture.boundingBox(), x = was.x + was.width / 4, y = was.y + was.height / 2
    await page.mouse.move(x, y)
    await page.mouse.wheel(0, -200)
    await page.waitForFunction(w => document.querySelector('dialog [data-stands]').getBoundingClientRect().width > w * 1.2, was.width)
    const larger = await picture.boundingBox()
    assert.ok(Math.abs((x - larger.x) / larger.width - .25) < .01, JSON.stringify([was, larger]))
    const pull = async by => { await page.mouse.move(x, y); await page.mouse.down(); await page.mouse.move(x + by / 2, y); await page.mouse.move(x + by, y); await page.mouse.up() }
    await pull(-90)
    await page.waitForFunction(at => Math.abs(document.querySelector('dialog [data-stands]').getBoundingClientRect().x - at) < 2, larger.x - 90)
    await page.keyboard.press('0')
    await page.getByText('100 %').waitFor()
    await pull(-90)
    await page.getByText('3/5').waitFor()
  })

  it('a film of another site loads only after a press, and then in its card', {}, async page => {
    const asked = []
    page.on('request', r => { const { hostname } = new URL(r.url()); if (hostname && hostname !== 'gelabber.test') asked.push(hostname) })
    await scene(page, 'link-cards')
    const play = control(page, 'Abspielen (lädt von YouTube)')
    await play.scrollIntoViewIfNeeded()
    assert.deepEqual(asked, [])
    // The browser asks some time after the player stands there, on a busy computer much later.
    const loads = host => page.waitForRequest(r => new URL(r.url()).hostname === host)
    const frame = page.locator('iframe')
    await Promise.all([loads('www.youtube-nocookie.com'), play.click()])
    await frame.waitFor()
    const box = await frame.boundingBox()
    assert.ok(Math.abs(box.width / box.height - 16 / 9) < .02, JSON.stringify(box))
    await Promise.all([loads('lieder.example'), control(page, 'Abspielen (lädt von lieder.example)').click()])
    const film = page.locator('video')
    await film.waitFor()
    assert.deepEqual(await film.evaluate(v => [v.autoplay, v.controls]), [true, true])
    assert.equal(await frame.count(), 0)
    assert.deepEqual([...new Set(asked)].sort(), ['lieder.example', 'www.youtube-nocookie.com'])
  })

  it('a picture that does not come says so in its place, and a press loads it again', {}, async page => {
    let broken = true
    await page.route('**/api/files/*', r => broken ? r.fulfill({ status: 500, body: '' }) : r.fallback())
    await scene(page, 'talk')
    const gone = page.getByText('Bild nicht geladen').first()
    await gone.waitFor()
    const was = await gone.locator('..').boundingBox()
    broken = false
    await page.getByRole('button', { name: 'Neu laden' }).first().click()
    await gone.waitFor({ state: 'detached' })
    const img = page.locator('[role=feed] img[src^="/api/files/"]').first()
    await page.waitForFunction(() => { const i = document.querySelector('[role=feed] img[src^="/api/files/"]'); return i?.complete && i.naturalWidth })
    const now = await img.boundingBox()
    assert.ok(Math.abs(now.width - was.width) <= 1 && Math.abs(now.height - was.height) <= 1, JSON.stringify([was, now]))
    page.problems = page.problems.filter(p => !/500|Internal Server Error/.test(p))
  })

  it('the waveform of a voice message is a slider with steps of five seconds', {}, async page => {
    await scene(page, 'sounds')
    const slider = control(page, 'Stelle: Sprachnachricht, 0:14')
    await slider.focus()
    // The client answers every key with the place it knows, which on a busy computer comes a little later.
    const stands = async at => page.waitForFunction(([el, at]) => el.value === at, [await slider.elementHandle(), `${at}`])
    const was = Number(await slider.inputValue())
    await page.keyboard.press('ArrowRight')
    await stands(was + 5)
    await page.keyboard.press('Home')
    await stands(0)
  })

  it('a film starts only by hand, at the chosen speed, and with the volume of the last one', {}, async page => {
    await scene(page, 'sounds')
    const film = page.locator('video')
    assert.deepEqual(await film.evaluate(v => [v.autoplay, v.controls, v.paused, v.playbackRate]), [false, true, true, 1])
    await page.getByRole('button', { name: 'Geschwindigkeit 1-fach' }).click()
    await page.getByRole('menuitemradio', { name: '1,5-fach' }).click()
    await page.waitForFunction(() => document.querySelector('video').playbackRate === 1.5)
    await film.evaluate(v => { v.volume = .25 })
    await page.waitForFunction(() => JSON.parse(localStorage.getItem('g.film'))?.volume === .25)
  })

  for (const [width, height, touch] of [[1280, 800, false], [390, 844, true]]) it(`the recording and its buttons stand in one row, ${width} wide`, { width, height, touch }, async page => {
    await page.addInitScript(() => {
      const none = () => {}, part = { connect: none, disconnect: none, getFloatTimeDomainData: none }
      globalThis.AudioContext = class { createAnalyser() { return { ...part } } createMediaStreamSource() { return part } close() {} }
      globalThis.MediaRecorder = class { static isTypeSupported = () => true; state = 'inactive'; start() { this.state = 'recording' } stop() { this.state = 'inactive' } }
      Object.defineProperty(Navigator.prototype, 'mediaDevices', { configurable: true, value: { getUserMedia: async () => ({ getTracks: () => [{ stop: none }] }), enumerateDevices: async () => [], addEventListener: none } })
    })
    await scene(page, 'recorder', touch)
    if (touch) {
      const { x, y, width: w, height: h } = await control(page, 'Sprachnachricht aufnehmen').boundingBox()
      await page.mouse.move(x + w / 2, y + h / 2)
      await page.mouse.down()
    }
    await page.locator('.recorder-words').waitFor()
    const [strip, button, words] = await page.locator('.composer-row').evaluate(e => [e.firstElementChild, e.lastElementChild, e.querySelector('.recorder-words')].map(x => ({ ...x.getBoundingClientRect().toJSON(), cut: x.scrollWidth > x.clientWidth })))
    assert.ok(strip.right <= button.left && button.top < strip.bottom, JSON.stringify([strip, button]))
    assert.ok(!words.cut, 'the words are cut')
  })

  it('the recorder asks for the microphone of calls, never for all echo, and closes it', {}, async page => {
    await serve(page)
    await page.goto(ORIGIN)
    const seen = await page.evaluate(async () => {
      const { sounds, level } = await import('/sound.js')
      const told = [], asked = [], stopped = []
      const track = { stop: () => stopped.push('track') }
      class Tape extends EventTarget {
        static isTypeSupported = t => t.startsWith('audio/ogg')
        state = 'inactive'
        constructor(stream, options) { super(); this.mimeType = options.mimeType }
        start() { this.state = 'recording' }
        stop() { this.state = 'inactive'; this.ondataavailable?.({ data: new Blob(['x']) }); this.onstop?.() }
      }
      let refuse = null
      const s = sounds({
        root: document.createElement('div'), tell: x => told.push(x), keep: f => ({ file: 'f1', name: f.name, size: f.size, mime: f.type }),
        machine: { Recorder: Tape, open: async c => { asked.push(c); if (refuse) throw Object.assign(Error(), { name: refuse }); return { getTracks: () => [track] } }, listen: (_, hear) => { hear(40); return () => stopped.push('level') } },
      })
      await s.Recorder({ order: { Start: { microphone: 'Tisch' } } })
      s.Recorder({ order: 'Stop' })
      refuse = 'NotAllowedError'
      await s.Recorder({ order: { Start: { microphone: '' } } })
      refuse = null
      const late = s.Recorder({ order: { Start: { microphone: '' } } })
      s.Recorder({ order: 'Drop' })
      await late
      const loud = [level(new Float32Array(8)), level(new Float32Array(8).fill(1))]
      return { told: told.map(t => t.Recorder.told), asked, stopped, loud }
    })
    assert.equal(seen.asked[0].audio.deviceId.ideal, 'Tisch')
    assert.ok(seen.asked.every(a => a.audio.echoCancellation === true && !('video' in a)))
    const [runs, loud, done, no] = [seen.told.find(t => t === 'Runs'), seen.told.find(t => t.Loud), seen.told.find(t => t.Done), seen.told.find(t => t.No)]
    assert.equal(runs, 'Runs'); assert.equal(loud.Loud.level, 40)
    assert.deepEqual({ ...done.Done.file }, { file: 'f1', name: 'voice.ogg', size: 1, mime: 'audio/ogg' })
    assert.equal(no.No.why, 'Blocked')
    // The first recording and the one that was dropped while the browser still asked.
    assert.deepEqual(seen.stopped, ['level', 'track', 'track'])
    assert.deepEqual(seen.loud, [0, 100])
  })

  it('one sound plays at a time, and the client hears where it is', {}, async page => {
    await serve(page)
    await page.goto(ORIGIN)
    const told = await page.evaluate(async () => {
      const { sounds } = await import('/sound.js')
      const told = [], root = document.createElement('div')
      let el
      class Player extends EventTarget {
        paused = true; currentTime = 0; duration = 42
        constructor() { super(); el = this }
        play() { this.paused = false; return Promise.resolve() }
        pause() { this.paused = true }
        setSinkId(id) { told.push(`speaker ${id}`); return Promise.resolve() }
        removeAttribute() {} load() {}
      }
      const s = sounds({ root, tell: x => told.push(x.Player.told), keep: () => {}, machine: { Player } })
      s.Player({ order: { Play: { path: '/api/files/1', at_ms: 3000, speaker: 'Kopf' } } })
      told.push(el.currentTime)
      el.dispatchEvent(new Event('timeupdate'))
      const film = Object.assign(document.createElement('video'), { controls: true })
      root.append(film)
      film.dispatchEvent(new Event('play'))
      told.push(el.paused)
      s.Player({ order: { Play: { path: '/api/files/2', at_ms: 0, speaker: '' } } })
      el.dispatchEvent(new Event('ended'))
      return told
    })
    assert.deepEqual(told, ['speaker Kopf', 3, { At: { path: '/api/files/1', ms: 3000, of_ms: 42000 } }, { Paused: { path: '/api/files/1' } }, true, 'speaker ', { Ended: { path: '/api/files/2' } }])
  })
})
