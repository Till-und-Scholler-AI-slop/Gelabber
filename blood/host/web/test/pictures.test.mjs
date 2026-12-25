// What only a browser does with the pictures of a call: the wheel, dragging, resting, the whole screen.
import assert from 'node:assert/strict'
import { control, everywhere, focused, scene } from './site.mjs'

const live = page => page.locator('main [data-stream$=Live]')
const zoom = async page => (await page.locator('[data-zoom]').count()) ? Number(await page.locator('[data-zoom]').getAttribute('data-zoom')) : 100
const wheel = (page, deltaY, x, y, held = {}) => live(page).evaluate((el, [deltaY, x, y, held]) => {
  const b = el.getBoundingClientRect()
  return !el.dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, deltaY, clientX: b.x + b.width * x, clientY: b.y + b.height * y, ...held }))
}, [deltaY, x, y, held])

/** `own()` is the window of a picture. Where the browser has no such windows a frame stands in for it. */
const ownWindow = page => page.addInitScript(() => {
  window.own = () => documentPictureInPicture.window
  if ('documentPictureInPicture' in window) return
  let frame = null
  window.documentPictureInPicture = {
    get window() { return frame?.contentWindow ?? null },
    async requestWindow(size) {
      const f = Object.assign(document.createElement('iframe'), { ...size, style: 'position: fixed; border: 0' })
      // Firefox puts another empty page into the frame once it is loaded.
      const loaded = new Promise(done => { f.onload = done })
      document.body.append(f)
      await loaded
      frame = f
      f.contentWindow.close = () => { frame = null; f.contentWindow.dispatchEvent(new Event('pagehide')); f.remove() }
      return f.contentWindow
    },
  }
})

everywhere(it => {
  it('VOX-115 the wheel with Ctrl enlarges a Live where the pointer is, and dragging moves it', {}, async page => {
    await scene(page, 'call-watch')
    assert.equal(await wheel(page, -100, 0.5, 0.5), false)
    assert.equal(await zoom(page), 100)
    // Without this the browser would enlarge the whole page.
    for (let i = 0; i < 4; i++) assert.equal(await wheel(page, -100, 1, 0.5, { ctrlKey: true }), true)
    assert.equal(await zoom(page), 200)
    const shift = () => live(page).evaluate(el => [el.style.getPropertyValue('--zoom-x'), el.style.getPropertyValue('--zoom-y')])
    const [x, y] = (await shift()).map(parseFloat)
    assert.ok(Math.abs(x + 50) < 1 && Math.abs(y) < 1, String(await shift()))
    const b = await live(page).boundingBox()
    await page.mouse.move(b.x + 100, b.y + 200)
    await page.mouse.down()
    await page.mouse.move(b.x + 100 + b.width / 4, b.y + 200, { steps: 5 })
    await page.mouse.up()
    assert.ok(Math.abs(parseFloat((await shift())[0]) + 25) < 1, String(await shift()))
    await page.keyboard.press('0')
    assert.equal(await zoom(page), 100)
    // Two fingers on a trackpad send many small turns.
    for (let i = 0; i < 40; i++) await wheel(page, -1, 0.5, 0.5, { ctrlKey: true })
    assert.ok(await zoom(page) > 130 && await zoom(page) < 160, String(await zoom(page)))
  })

  it('VOX-119 the small view follows the hand and stays in the corner that is nearest', {}, async page => {
    await scene(page, 'call-float')
    const view = page.locator('[data-corner]'), pane = await page.locator('main').boundingBox()
    const b = await view.boundingBox()
    const middle = b => [b.x + b.width / 2, b.y + b.height / 2]
    assert.ok(middle(b)[0] > middle(pane)[0] && middle(b)[1] < middle(pane)[1])
    // Under the header of the page and over nothing that somebody writes in.
    const field = await page.getByRole('textbox').last().boundingBox()
    await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2)
    await page.mouse.down()
    await page.mouse.move(pane.x + 200, pane.y + pane.height - 150, { steps: 6 })
    const held = await view.boundingBox()
    assert.ok(held.x < pane.x + 100, String(held.x))
    await page.evaluate(() => {
      window.path = []
      const look = () => { const r = document.querySelector('[data-corner]')?.getBoundingClientRect(); if (r) window.path.push([r.x, r.y]); requestAnimationFrame(look) }
      addEventListener('pointerup', look, { once: true })
    })
    await page.mouse.up()
    // It rests when it stood at one place for 20 frames, which is longer than it glides.
    await page.waitForFunction(() => window.path.length > 20 && window.path.slice(-20).every(at => String(at) === String(window.path.at(-1))))
    const now = await view.boundingBox()
    // It went there once and straight: no frame is farther away than the one before.
    const left = (await page.evaluate(() => window.path)).map(([x, y]) => Math.hypot(x - now.x, y - now.y))
    assert.ok(left.every((d, i) => !i || d <= left[i - 1] + 1), left.map(Math.round).join(' '))
    assert.ok(now.x < pane.x + 40 && now.y > pane.y + pane.height / 2 && now.y + now.height <= field.y, JSON.stringify([now, field]))
    // It was dragged and not pressed, so the page is still this one.
    await view.locator('[data-stream]').click()
    await view.waitFor({ state: 'detached' })
  })

  it('VOX-130 the controls of the cinema go after three seconds without a move, and come back with one', {}, async page => {
    await page.clock.install()
    await scene(page, 'call-cinema')
    const leave = control(page, 'Kino verlassen')
    const seen = () => page.evaluate(() => getComputedStyle(document.querySelector('.cover-head')).opacity)
    await page.mouse.move(640, 300)
    await page.clock.runFor(2000)
    assert.equal(await page.evaluate(() => document.documentElement.hasAttribute('data-rests')), false)
    await page.clock.runFor(1100)
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.cover-head')).opacity === '0')
    assert.equal(await live(page).evaluate(el => getComputedStyle(el).cursor), 'none')
    await page.mouse.move(650, 310)
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.cover-head')).opacity === '1')
    // Under the pointer they stay.
    await leave.hover()
    await page.clock.runFor(4000)
    assert.equal(await seen(), '1')
    // The bar of the call belongs to the window and not to the picture.
    assert.equal(await control(page, 'Verlassen').isVisible(), true)
  })

  it('the focus stays on its button in the bar of the call when the cinema closes and opens, and never moves by itself to one that ends the call', {}, async page => {
    await scene(page, 'call-cinema')
    for (const key of ['k', 'k', 'Escape']) {
      await control(page, 'Ton einstellen').focus()
      const old = await page.evaluateHandle(() => document.activeElement)
      await page.keyboard.press(key)
      await page.waitForFunction(el => !el.isConnected, old)
      assert.equal(await focused(page), 'Ton einstellen')
    }
    // A button that is gone afterwards, beside a notice that offers to leave.
    await page.evaluate(() => {
      const bar = document.activeElement.closest('body > * > *') ?? document.activeElement.parentNode
      bar.parentNode.insertAdjacentHTML('afterbegin', '<div role="status"><button type="button">Verlassen</button></div>')
      document.activeElement.ariaLabel = 'Gibt es nur hier'
    })
    const old = await page.evaluateHandle(() => document.activeElement)
    await page.keyboard.press('k')
    await page.waitForFunction(el => !el.isConnected, old)
    assert.notEqual(await focused(page), 'Verlassen')
  })

  it('the keys for pictures leave a button and a field their own', {}, async page => {
    await scene(page, 'call-whole')
    await page.locator('main[class^=cover]').waitFor()
    const muted = () => control(page, 'Mikrofon einschalten').count()
    assert.equal(await muted(), 0)
    await page.evaluate(() => document.activeElement.blur())
    await page.keyboard.press('m')
    assert.equal(await muted(), 1)
    await page.keyboard.press(' ')
    assert.equal(await muted(), 0)
    // Space presses the button that has the focus, once.
    await control(page, 'Vollbild beenden').focus()
    await page.keyboard.press(' ')
    await page.locator('main[class^=cover]').waitFor({ state: 'detached' })
    assert.equal(await muted(), 0)
    await scene(page, 'call-float')
    await page.getByRole('textbox').last().click()
    await page.keyboard.type('km + 0')
    assert.equal(await page.getByRole('textbox').last().inputValue(), 'km + 0')
  })

  it('VOX-144 a held key talks over the pictures and does nothing else, and by voice it is free for them', { width: 1440 }, async page => {
    await scene(page, 'call-watch')
    const press = name => control(page, name).click()
    const by = async way => {
      await press('Mikrofon einstellen')
      await page.getByRole('radio', { name: way, exact: true }).click()
      await page.keyboard.press('Escape')
    }
    await by('Push-to-Talk')
    await press('Dein Konto')
    await press('Einstellungen')
    await press('Tastenkürzel')
    await press('Belegen: Push-to-Talk')
    await page.waitForFunction(() => document.activeElement.textContent.startsWith('Drücke die Tasten'))
    await page.keyboard.press('k')
    await press('Zurück')
    const cinema = page.locator('main[class^=cover]'), talks = control(page, 'Du sprichst').or(page.getByText('Du sprichst', { exact: true }))
    await live(page).waitFor()
    await page.keyboard.down('k')
    await talks.first().waitFor()
    assert.equal(await cinema.count(), 0)
    await page.keyboard.up('k')
    await talks.first().waitFor({ state: 'detached' })
    await press('Vollbild: Live von Mira Lang')
    await cinema.waitFor()
    await page.keyboard.down('k')
    await page.keyboard.up('k')
    await press('Vollbild beenden')
    await by('Sprachaktivierung')
    await page.evaluate(() => document.activeElement.blur())
    await page.keyboard.press('k')
    await cinema.waitFor()
  })

  it('VOX-121 a phone keeps its screen on for the whole call, also after the page was away', { width: 390, touch: true }, async page => {
    await page.addInitScript(() => {
      window.lamps = []
      const request = async kind => { const lamp = { kind, released: false, async release() { this.released = true } }; window.lamps.push(lamp); return lamp }
      Object.defineProperty(Navigator.prototype, 'wakeLock', { configurable: true, value: { request } })
    })
    const lit = () => page.evaluate(() => window.lamps.map(l => l.kind + (l.released ? ' off' : ' on')))
    await scene(page, 'call-watch', true)
    assert.deepEqual(await lit(), ['screen on'])
    // The browser takes it when the page goes, and the page asks again when it comes back.
    await page.evaluate(() => { window.lamps[0].released = true; document.dispatchEvent(new Event('visibilitychange')) })
    await page.waitForFunction(() => window.lamps.length === 2)
    await control(page, 'Verlassen').click()
    assert.deepEqual(await lit(), ['screen off', 'screen on'])
    // In the example the time stands still, so its five seconds end here.
    await page.evaluate(() => window.demo.tell({ Timer: { tag: 'call-light' } }))
    assert.deepEqual(await lit(), ['screen off', 'screen off'])
  })

  it('VOX-104 the browser makes a still picture of the Live, at most 640 wide and 100 KiB', {}, async page => {
    await scene(page, 'talk')
    const still = await page.evaluate(async () => {
      const { pictures } = await import('/pictures.js')
      return new Promise(done => {
        const mine = pictures(t => { if ('Still' in t) done(t.Still.jpeg) }, {})
        mine.orders.Live({ want: { sound: false, lines: 1080, rate: 30 }, pick: true }).then(() => mine.orders.Still())
      })
    })
    const jpeg = Buffer.from(still, 'base64')
    assert.ok(jpeg.length > 500 && jpeg.length <= 102_400, String(jpeg.length))
    const size = await page.evaluate(async text => { const img = new Image(); img.src = `data:image/jpeg;base64,${text}`; await img.decode(); return [img.naturalWidth, img.naturalHeight] }, still)
    assert.deepEqual(size, [640, 360])
  })

  it('VOX-135 VOX-136 the seats stand around the table without touching, and whoever moves glides there', {}, async page => {
    await scene(page, 'call-table')
    const places = page.locator('[class$=-places]')
    const boxes = () => places.evaluate(el => [...el.children].map(kid => { const b = kid.getBoundingClientRect(); return [b.left, b.top, b.right, b.bottom].map(Math.round) }))
    await page.waitForFunction(() => !document.querySelector('[class$=-places]').getAnimations({ subtree: true }).length)
    for (const width of [1280, 1500]) {
      await page.setViewportSize({ width, height: 800 })
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
      const [table, ...seats] = await boxes()
      assert.equal(seats.length, 12)
      const all = [table, ...seats]
      for (const [i, a] of all.entries()) for (const b of all.slice(i + 1)) assert.ok(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1], JSON.stringify([a, b]))
      assert.ok(seats[0][3] <= table[1] && seats[6][1] >= table[3] && seats[3][0] >= table[2] && seats[9][2] <= table[0], JSON.stringify(all))
    }
    // On a busy computer the click comes back after the glide is over, so each one is noted when it begins.
    await places.evaluate(el => {
      window.glides = []
      const animate = Element.prototype.animate
      Element.prototype.animate = function (...how) {
        const a = animate.apply(this, how)
        if (el.contains(this)) window.glides.push(a.effect.getTiming().duration)
        return a
      }
    })
    await control(page, 'Platz 10 nehmen').click()
    await control(page, 'Platz 7 nehmen').waitFor()
    assert.deepEqual(await page.evaluate(() => window.glides), [240])
  })

  it('VOX-123 a browser that plays nothing before a press is told of, and the press starts the pictures', {}, async page => {
    await scene(page, 'talk')
    const told = await page.evaluate(async () => {
      // Firefox stands still at a real stream of a canvas here, and the test needs none.
      const told = [], track = { getSettings: () => ({ width: 640, height: 480, frameRate: 30 }), stop() {} }
      const stream = { getTracks: () => [track], getVideoTracks: () => [track], getAudioTracks: () => [] }
      window.MediaStream = function () { return stream }
      Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', { configurable: true, writable: true, value: null })
      Object.defineProperty(Navigator.prototype, 'mediaDevices', { configurable: true, value: { getUserMedia: async () => stream, enumerateDevices: async () => [], getSupportedConstraints: () => ({}) } })
      let pressed = false
      HTMLMediaElement.prototype.play = async () => { if (!pressed) throw new DOMException('no', 'NotAllowedError') }
      const { pictures } = await import('/pictures.js')
      const mine = pictures(t => { if ('Standing' in t) told.push(t.Standing.on) })
      const box = document.body.appendChild(document.createElement('div'))
      box.dataset.stream = '0 Camera'
      mine.look([box])
      await mine.orders.Camera({ want: { device: '', lines: null, rate: null }, air: false })
      const until = async n => { while (told.length < n) await new Promise(requestAnimationFrame) }
      await until(1)
      pressed = true
      mine.orders.StartPictures()
      await until(2)
      return told
    })
    assert.deepEqual(told, [true, false])
  })

  it('a long name is cut at the end of its tile, and the next tile stays free', {}, async page => {
    await scene(page, 'call')
    const over = await page.evaluate(() => {
      const names = [...document.querySelectorAll('.call-label-name')]
      for (const n of names) (n.querySelector('span') ?? n).textContent = 'Prinzessin Wilhelmina von und zu Hohenlohe'
      return names.map(n => {
        const label = n.closest('.call-label'), tile = label.parentElement
        tile.style.width = '150px'
        return label.getBoundingClientRect().right - tile.getBoundingClientRect().right
      })
    })
    assert.ok(over.length > 1 && over.every(x => x <= 0.5), `${over}`)
  })

  it('VOX-065 each voice stands where its person has a tile, from left to right', {}, async page => {
    const stands = () => page.evaluate(async () => {
      const { places } = await import('/call.js'), at = new Map(places().map(p => [p.seat, p.x]))
      const all = [...document.querySelectorAll('main [data-voice^="voice "]')].map(el => [el.getBoundingClientRect(), at.get(Number(el.dataset.voice.split(' ')[1]))])
      return all.sort(([a], [b]) => a.left + a.width / 2 - b.left - b.width / 2).map(([, x]) => x)
    })
    for (const name of ['call', 'call-table']) {
      await scene(page, name)
      const xs = await stands()
      assert.ok(xs.length > 1 && xs.every(x => typeof x === 'number' && Math.abs(x) <= 0.6), `${name}: ${xs}`)
      assert.deepEqual(xs, [...xs].sort((a, b) => a - b), name)
      assert.ok(xs.at(-1) - xs[0] > 0.2, `${name}: ${xs}`)
    }
  })

  it('VOX-116 VOX-117 a Live moves into a window of its own, stays there on other pages, and comes back', {}, async page => {
    await ownWindow(page)
    const out = async () => {
      await control(page, 'Mehr: Live von Mira Lang').click()
      await control(page, 'Eigenes Fenster').click()
      await page.waitForFunction(() => own()?.document.querySelector('[data-stream$=Live]'))
    }
    await scene(page, 'call-watch')
    await out()
    assert.deepEqual(await page.evaluate(() => [own().document.title, own().document.body.innerText.trim().split(/\s*\n\s*/)]), ['Mira Lang – Live – Gelabber', ['Mira Lang – Live', 'Zurückholen']])
    assert.equal(await live(page).count(), 0)
    await control(page, 'allgemein').click()
    assert.equal(await page.locator('[data-corner]').count(), 0)
    await page.evaluate(() => own().document.querySelector('.apart-back').click())
    await page.waitForFunction(() => !own())
    // Its place is the small view again.
    await page.locator('[data-corner] [data-stream$=Live]').waitFor()
    await scene(page, 'call-watch')
    await out()
    // The person closes the window itself.
    await page.evaluate(() => own().close())
    await live(page).waitFor()
  })

  it('VOX-116 a browser that refuses the window says so, and the picture stays where it is', {}, async page => {
    await ownWindow(page)
    await scene(page, 'call-watch')
    await page.evaluate(() => { documentPictureInPicture.requestWindow = async () => { throw new DOMException('no', 'NotAllowedError') } })
    await control(page, 'Mehr: Live von Mira Lang').click()
    await control(page, 'Eigenes Fenster').click()
    await page.getByText('Das Videofenster konnte nicht geöffnet werden.').first().waitFor()
    await live(page).waitFor()
  })
})
